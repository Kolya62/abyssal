// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Refitting the submarine at an outpost: upgrades and their materials,
//! exchanged items, repairs. Upgrades and exchanges are carried out when
//! the next journey begins, repairs at the next round start.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §1, §3–§5;
//! `docs/specs/upgrades.md` §13; `docs/specs/round-flow.md` §5.4.

pub mod document;
pub mod swaps;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::upgrades::{ResourceCost, UpgradeCategory, UpgradeModule};
use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session::{Campaign, MetaValue, PendingUpgrade};
use abyssal_formats::save::write::gzip;
use abyssal_sim::sim::trade::TradeItem;
use abyssal_sim::upgrades::{SubContext, category_accepts, item_admits};
use abyssal_sim::{EntityId, EntityKind, Submarine};
use abyssal_xml::RawDocument;

use crate::campaign::money;
use crate::campaign::round_state::CampaignRole;
use crate::round::{RoundContent, RoundView};
use crate::session::GameSession;
use crate::store::CrewStats;
use abyssal_content::talents::stats::StatType;
use document::{Level, Supplies, Supply};

// Matches original behaviour: `03-upgrades-shipyard.md` §1, §5.1.
/// Largest discount of a friendly faction on work and parts.
const MOST_DISCOUNT: f32 = 0.5;
const HULL_COST_PER_DAMAGE: f32 = 0.1;
const HULL_COST_MOST: f32 = 600.0;
const ITEM_COST_PER_SECOND: f32 = 1.0;
const ITEM_COST_MOST: f32 = 2000.0;
const SHUTTLE_COST: i32 = 1000;

/// The marks of exchanged items (not saved: the document is).
#[derive(Debug, Clone, Default)]
pub struct Refit {
    /// The submarine the marks belong to.
    sub: String,
    /// What the ids of its items begin with in the running round.
    id_offset: u16,
    /// Levels a client has bought that the server does not know of yet.
    pub ordered: Vec<Offer>,
    /// The server has yet to say what became of them.
    pub awaits: bool,
    /// Items with something to exchange, by their id in the document.
    pub slots: BTreeMap<i64, swaps::Slot>,
}

/// An upgrade module in one of its categories (indices into the content).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Offer {
    /// Category.
    pub category: usize,
    /// Module.
    pub module: usize,
}

impl Offer {
    fn of<'a>(&self, prefabs: &'a MapPrefabs) -> Option<(&'a UpgradeCategory, &'a UpgradeModule)> {
        let u = &prefabs.upgrades;
        Some((
            u.categories.get(self.category)?,
            u.modules.get(self.module)?,
        ))
    }
}

fn key(c: &UpgradeCategory, m: &UpgradeModule) -> String {
    format!("upgrade.{}.{}", c.identifier, m.identifier)
}

fn stored(campaign: &Campaign, key: &str) -> Option<i32> {
    campaign.metadata.get(key).map(|v| match v {
        MetaValue::Int(v) => *v,
        MetaValue::Float(v) => *v as i32,
        _ => 0,
    })
}

fn pending(campaign: &Campaign, c: &UpgradeCategory, m: &UpgradeModule) -> i32 {
    campaign
        .upgrades
        .pending
        .iter()
        .find(|p| is_for(p, c, m))
        .map_or(0, |p| p.level)
}

fn is_for(p: &PendingUpgrade, c: &UpgradeCategory, m: &UpgradeModule) -> bool {
    p.category.eq_ignore_ascii_case(&c.identifier) && p.prefab.eq_ignore_ascii_case(&m.identifier)
}

/// The tier changes talents made (`upgrades.md` §4.3): for one module and
/// for all.
fn tier_changes(campaign: &Campaign, m: &UpgradeModule) -> (i32, i32) {
    let int = |k: &str| stored(campaign, k).unwrap_or(0);
    (
        int(&format!("tiermodifiers.{}", m.identifier)),
        int("tiermodifieroverride"),
    )
}

/// The tier and class of the main submarine.
pub fn sub_context(view: &RoundView<'_>) -> SubContext {
    main_sub(view).map_or_else(SubContext::default, |s| s.context)
}

fn main_sub<'a>(view: &'a RoundView<'_>) -> Option<&'a Submarine> {
    view.records.submarines.get(view.info.main_sub)
}

fn campaign<'a>(view: &'a RoundView<'_>) -> Option<&'a Campaign> {
    view.session.as_deref().and_then(|s| s.campaign())
}

/// The highest level of a module on the main submarine.
pub fn max_level(view: &RoundView<'_>, content: &RoundContent, offer: Offer) -> i32 {
    let Some(((_, m), c)) = offer.of(&content.prefabs).zip(campaign(view)) else {
        return 0;
    };
    let sub = sub_context(view);
    let (own, all) = tier_changes(c, m);
    m.max_level_for(sub.tier, sub.class, own, all)
}

/// The level the store shows: installed and bought (§1 "Displayed level").
pub fn level(view: &RoundView<'_>, content: &RoundContent, offer: Offer) -> i32 {
    let Some(((c, m), campaign)) = offer.of(&content.prefabs).zip(campaign(view)) else {
        return 0;
    };
    let bought = pending(campaign, c, m);
    match stored(campaign, &key(c, m)) {
        Some(v) => (v + bought).min(max_level(view, content, offer)),
        None => bought,
    }
}

/// The levels of a module in its first category for a submarine of this
/// tier and class: carried out, and with what is bought.
pub(super) fn levels_on(
    view: &RoundView<'_>,
    content: &RoundContent,
    module: &str,
    sub: SubContext,
) -> Option<(i32, i32)> {
    let u = &content.prefabs.upgrades;
    let m = u.module(module)?;
    let c = u.resolved_categories(m).next()?;
    let campaign = campaign(view)?;
    let (own, all) = tier_changes(campaign, m);
    let most = m.max_level_for(sub.tier, sub.class, own, all);
    let now = stored(campaign, &key(c, m)).unwrap_or(0);
    let next = now + pending(campaign, c, m);
    Some((now.min(most), next.min(most)))
}

/// What work and parts cost at the current location (§1 "Mechanical cost").
pub fn mechanical_cost(view: &RoundView<'_>, content: &RoundContent, amount: i32) -> i32 {
    match super::location(view) {
        Some(l) => adjusted(
            amount,
            super::discount(view, content, MOST_DISCOUNT),
            l.mechanical_price_multiplier,
        ),
        None => amount,
    }
}

fn adjusted(amount: i32, discount: f32, multiplier: f32) -> i32 {
    f64::from((1.0 - discount) * amount as f32 * multiplier).ceil() as i32
}

/// The setting of the campaign for shipyards.
fn shipyard_multiplier(view: &RoundView<'_>) -> f32 {
    view.session
        .as_deref()
        .map_or(1.0, |s| s.settings().shipyard_price_multiplier)
}

/// What the crew's talents make of a shipyard price (§3.4, §8.3): the best
/// for a faction that likes the crew most, then the best for all.
pub(super) fn after_talents(view: &RoundView<'_>, content: &RoundContent, price: f32) -> f32 {
    let crew = CrewStats::of(view.sim);
    let mut out = price;
    let faction = super::location(view).and_then(|l| l.faction.as_deref());
    let standings = crate::store::campaign::factions(campaign(view), &content.map);
    if faction.is_some_and(|f| crate::store::liked_most(&standings, f)) {
        out *= 1.0 - crew.best(StatType::ShipyardBuyMultiplierAffiliated);
    }
    out * (1.0 - crew.best(StatType::ShipyardBuyMultiplier))
}

/// The price before the location's share (§3.4).
fn raw_price(m: &UpgradeModule, level: i32) -> i32 {
    let Some(price) = &m.price else { return 0 };
    let base = price.base_price as f32;
    let t = if m.max_level == 0 {
        level as f32
    } else {
        level as f32 / m.max_level as f32
    };
    let (low, high) = (price.increase_low as f32, price.increase_high as f32);
    (base + base * (low + (high - low) * t) / 100.0) as i32
}

/// What the next level of a module costs (§3.4).
pub fn price(view: &RoundView<'_>, content: &RoundContent, offer: Offer) -> i32 {
    let Some((_, m)) = offer.of(&content.prefabs) else {
        return 0;
    };
    let raw = raw_price(m, level(view, content, offer));
    let here = mechanical_cost(view, content, raw);
    after_talents(view, content, here as f32 * shipyard_multiplier(view)) as i32
}

/// The materials a level needs.
pub fn costs(m: &UpgradeModule, level: i32) -> impl Iterator<Item = &ResourceCost> {
    m.resource_costs
        .iter()
        .filter(move |c| (c.levels.0..=c.levels.1).contains(&level))
}

/// An item counts for a material.
pub fn is_material(prefabs: &MapPrefabs, cost: &ResourceCost, item: &str) -> bool {
    let tags = prefabs
        .item(item)
        .and_then(|i| prefabs.items.get(i))
        .map_or(&[][..], |p| &p.tags);
    cost.items
        .iter()
        .any(|w| w.eq_ignore_ascii_case(item) || tags.iter().any(|t| t.eq_ignore_ascii_case(w)))
}

/// What the crew can pay materials with: what the player carries, and what
/// lies loose in the player's submarines and outpost.
pub fn materials(view: &RoundView<'_>) -> Vec<TradeItem> {
    let me = money::acting(view);
    let mut subs = view.sim.player_subs();
    subs.extend(view.sim.player_outposts());
    let (mut own, rest): (Vec<_>, Vec<_>) = view
        .sim
        .trade_items()
        .into_iter()
        .partition(|t| t.character.is_some() && t.character == me);
    own.extend(rest.into_iter().filter(|t| {
        t.character.is_none()
            && t.sub.is_some_and(|s| subs.contains(&s))
            && !t.attached
            && !t.connected_wire
            && t.interactable
            && t.containers.iter().all(|c| c.interactable && !c.dont_sell)
    }));
    own
}

/// The items to hand over for a level; `None`: not enough.
fn payment(
    prefabs: &MapPrefabs,
    m: &UpgradeModule,
    level: i32,
    have: &[TradeItem],
) -> Option<Vec<EntityId>> {
    payment_for(prefabs, costs(m, level), have)
}

/// The items to hand over for some materials; `None`: not enough.
pub(crate) fn payment_for<'a>(
    prefabs: &MapPrefabs,
    costs: impl Iterator<Item = &'a ResourceCost>,
    have: &[TradeItem],
) -> Option<Vec<EntityId>> {
    let mut out: Vec<EntityId> = Vec::new();
    for cost in costs {
        let mut missing = cost.amount;
        for t in have {
            if missing <= 0 {
                break;
            }
            if is_material(prefabs, cost, &t.prefab) {
                if !out.contains(&t.id) {
                    out.push(t.id);
                }
                missing -= 1;
            }
        }
        if missing > 0 {
            return None;
        }
    }
    Some(out)
}

/// The next level can be bought: money, materials, and there is one.
pub fn can_buy(
    view: &RoundView<'_>,
    content: &RoundContent,
    offer: Offer,
    have: &[TradeItem],
) -> bool {
    let Some((_, m)) = offer.of(&content.prefabs) else {
        return false;
    };
    let now = level(view, content, offer);
    let awaits = { view.session.as_deref() }.is_some_and(|s| s.services.refit.awaits);
    !awaits
        && can_refit(view)
        && now < max_level(view, content, offer)
        && super::balance(view) >= price(view, content, offer)
        && payment(&content.prefabs, m, now + 1, have).is_some()
}

/// The offer of a module in a category, if both exist and belong together.
pub fn offer_named(content: &RoundContent, module: &str, category: &str) -> Option<Offer> {
    let u = &content.prefabs.upgrades;
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let m = { u.modules.iter() }.position(|m| same(&m.identifier, module))?;
    let c = { u.categories.iter() }.position(|c| same(&c.identifier, category))?;
    { u.resolved_categories(&u.modules[m]) }
        .any(|r| same(&r.identifier, category))
        .then_some(Offer {
            category: c,
            module: m,
        })
}

/// The identifiers of an offer: module and category.
pub fn names_of(content: &RoundContent, offer: Offer) -> Option<(String, String)> {
    let (c, m) = offer.of(&content.prefabs)?;
    Some((m.identifier.clone(), c.identifier.clone()))
}

/// Nothing can be fitted to a submarine the crew is about to leave.
pub fn can_refit(view: &RoundView<'_>) -> bool {
    let current = view
        .session
        .as_deref()
        .map(|s| s.archive.session.submarine.as_str());
    super::shipyard::pending_switch(view).is_none_or(|p| Some(p.name.as_str()) == current)
}

/// Buys the next level of a module (§3.8).
pub fn buy(view: &mut RoundView<'_>, content: &RoundContent, offer: Offer) -> bool {
    let Some((c, m)) = offer.of(&content.prefabs) else {
        return false;
    };
    if !can_refit(view) {
        tracing::error!("nothing is fitted while another submarine is chosen");
        return false;
    }
    let cost = price(view, content, offer);
    let next = level(view, content, offer) + 1;
    if next > max_level(view, content, offer) || money::acting(view).is_none() {
        tracing::error!("\"{}\" cannot reach level {next}", m.identifier);
        return false;
    }
    let have = materials(view);
    let Some(parts) = payment(&content.prefabs, m, next, &have) else {
        tracing::error!("the materials for \"{}\" are missing", m.identifier);
        return false;
    };
    if !super::pay(view, content, cost) {
        tracing::error!("not enough money for \"{}\"", m.identifier);
        return false;
    }
    if view.campaign.role == CampaignRole::Client {
        // The server takes the materials.
        if let Some(s) = view.session.as_deref_mut() {
            s.services.refit.ordered.push(offer);
            s.services.refit.awaits = true;
        }
    } else {
        for id in parts {
            view.sim.remove_item(id);
        }
    }
    if let Some(campaign) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        let list = &mut campaign.upgrades.pending;
        match list.iter_mut().find(|p| is_for(p, c, m)) {
            Some(p) => p.level += 1,
            None => list.push(PendingUpgrade {
                category: c.identifier.clone(),
                prefab: m.identifier.clone(),
                level: 1,
                ..PendingUpgrade::default()
            }),
        }
    }
    tracing::info!("bought \"{}\" level {next} for {cost}", m.identifier);
    true
}

/// Adds levels of a module for nothing (`talents/04-ability-catalogue.md`
/// A.47): they are fitted when the next journey begins.
pub(crate) fn add_free(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    module: &str,
    category: &str,
    levels: i32,
) {
    let u = &content.prefabs.upgrades;
    let found = u.module(module).and_then(|m| {
        let c = u
            .resolved_categories(m)
            .find(|c| c.identifier.eq_ignore_ascii_case(category))?;
        Some((c, m))
    });
    let Some(((c, m), campaign)) = found.zip(campaign(view)) else {
        tracing::error!("no upgrade \"{module}\" in \"{category}\"");
        return;
    };
    let sub = sub_context(view);
    let (own, all) = tier_changes(campaign, m);
    let now = stored(campaign, &key(c, m)).unwrap_or(0) + pending(campaign, c, m);
    if now + 1 > m.max_level_for(sub.tier, sub.class, own, all) {
        return;
    }
    let new = PendingUpgrade {
        category: c.identifier.clone(),
        prefab: m.identifier.clone(),
        level: levels,
        ..PendingUpgrade::default()
    };
    let (c, m) = (c.clone(), m.clone());
    if let Some(campaign) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        let list = &mut campaign.upgrades.pending;
        match list.iter_mut().find(|p| is_for(p, &c, &m)) {
            Some(p) => p.level += levels,
            None => list.push(new),
        }
    }
}

/// Whether a module can do anything on the main submarine.
pub fn applies(view: &RoundView<'_>, content: &RoundContent, offer: Offer) -> bool {
    let Some((c, m)) = offer.of(&content.prefabs) else {
        return false;
    };
    if max_level(view, content, offer) <= 0 {
        return false;
    }
    c.wall
        || fitted_items(view).any(|(sub, i)| {
            content.prefabs.items.get(i).is_some_and(|p| {
                category_accepts(c, p)
                    && item_admits(&content.prefabs.upgrades, m, p, None, Some(sub))
            })
        })
}

/// The main submarine and those linked to it.
pub fn fitted_subs<'a>(view: &'a RoundView<'_>) -> impl Iterator<Item = (usize, &'a Submarine)> {
    let main = view.info.main_sub;
    view.records
        .submarines
        .iter()
        .enumerate()
        .filter(move |(i, s)| *i == main || s.parent == Some(main))
}

fn fitted_items<'a>(view: &'a RoundView<'_>) -> impl Iterator<Item = (SubContext, usize)> + 'a {
    fitted_subs(view).flat_map(|(_, s)| {
        s.entities.iter().filter_map(|e| match &e.kind {
            EntityKind::Item(i) => Some((s.context, i.prefab)),
            _ => None,
        })
    })
}

// ---- the start of a round --------------------------------------------------------------------

/// Carries out what was bought before the submarine is loaded
/// (`upgrades.md` §13.3): in an outpost the new things wait. Returns what
/// has to be put into exchanged items once the round is there
/// ([`Supplies::Later`]).
pub fn start_round(
    session: &mut GameSession,
    content: &RoundContent,
    outpost_level: bool,
    supplies: Supplies,
    issues: &mut Vec<String>,
) -> Vec<Supply> {
    let prefabs = &content.prefabs;
    let Some(campaign) = session.archive.session.campaign.as_mut() else {
        return Vec::new();
    };
    if !outpost_level {
        for p in std::mem::take(&mut campaign.upgrades.pending) {
            let u = &prefabs.upgrades;
            let found = u.category(&p.category).zip(u.module(&p.prefab));
            let Some((c, m)) = found else {
                issues.push(format!("unknown upgrade \"{}\"", p.prefab));
                continue;
            };
            let key = key(c, m);
            let level = stored(campaign, &key).unwrap_or(0) + p.level;
            campaign.metadata.set(&key, MetaValue::Int(level));
        }
    }
    let mut levels = Vec::new();
    for (i, c) in prefabs.upgrades.categories.iter().enumerate() {
        for (k, m) in prefabs.upgrades.modules.iter().enumerate() {
            match stored(campaign, &key(c, m)) {
                Some(level) if level != 0 => levels.push(Level {
                    category: i,
                    module: k,
                    level,
                    tiers: tier_changes(campaign, m),
                }),
                _ => {}
            }
        }
    }
    let name = session.archive.session.submarine.clone();
    let Some(entry) = session.archive.subs.iter_mut().find(|s| s.name == name) else {
        return Vec::new();
    };
    if !outpost_level {
        session.services.refit = Refit::default();
    }
    let leaving = (!outpost_level).then_some(supplies);
    refit_entry(entry, &levels, leaving, prefabs, issues).unwrap_or_else(|e| {
        issues.push(format!("refitting \"{name}\" failed: {e}"));
        Vec::new()
    })
}

fn refit_entry(
    entry: &mut SubEntry,
    levels: &[Level],
    leaving: Option<Supplies>,
    prefabs: &MapPrefabs,
    issues: &mut Vec<String>,
) -> Result<Vec<Supply>, String> {
    let xml = abyssal_formats::save::inflate(&entry.data).map_err(|e| e.to_string())?;
    let waits = leaving.filter(|_| contains(&xml, b"pendingswap"));
    if levels.is_empty() && waits.is_none() {
        return Ok(Vec::new());
    }
    let mut doc = RawDocument::parse_bytes(&xml).map_err(|e| e.to_string())?;
    let swapped = waits
        .map(|supplies| document::swap_items(&mut doc.root, prefabs, supplies, issues))
        .unwrap_or_default();
    let changed = document::set_levels(&mut doc.root, levels, prefabs);
    if swapped.count + changed > 0 {
        let count = swapped.count;
        tracing::info!("refit: {count} items exchanged, {changed} entities upgraded");
        entry.data = gzip(&doc.to_bytes());
    }
    Ok(swapped.later)
}

fn contains(text: &[u8], word: &[u8]) -> bool {
    text.windows(word.len())
        .any(|w| w.eq_ignore_ascii_case(word))
}

// ---- repairs ---------------------------------------------------------------------------------

/// What can be repaired for money.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Repair {
    /// Every wall.
    Hull,
    /// Every device.
    Items,
    /// Shuttles left behind.
    Shuttles,
}

/// The player's submarines a repair covers: the main one and those docked
/// to it.
pub fn repaired_subs(view: &RoundView<'_>) -> Vec<usize> {
    let main = view.info.main_sub;
    let docked = view.sim.docked_to(main);
    view.records
        .submarines
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.sub_type.eq_ignore_ascii_case("player") && (*i == main || docked.contains(i))
        })
        .map(|(i, _)| i)
        .collect()
}

/// The price of a repair here (§5.1).
pub fn repair_price(view: &RoundView<'_>, content: &RoundContent, what: Repair) -> i32 {
    let subs = repaired_subs(view);
    let raw = match what {
        Repair::Hull => hull_cost(view.sim.wall_damage_of(&subs)),
        Repair::Items => item_cost(view.sim.repair_seconds_of(&subs)),
        Repair::Shuttles => SHUTTLE_COST,
    };
    mechanical_cost(view, content, raw)
}

fn hull_cost(damage: f32) -> i32 {
    (damage * HULL_COST_PER_DAMAGE).min(HULL_COST_MOST) as i32
}

fn item_cost(seconds: f32) -> i32 {
    (seconds * ITEM_COST_PER_SECOND).min(ITEM_COST_MOST) as i32
}

fn flag(c: &mut Campaign, what: Repair) -> &mut bool {
    match what {
        Repair::Hull => &mut c.purchased_hull_repairs,
        Repair::Items => &mut c.purchased_item_repairs,
        Repair::Shuttles => &mut c.purchased_lost_shuttles,
    }
}

/// The repair is paid already.
pub fn repair_bought(view: &RoundView<'_>, what: Repair) -> bool {
    campaign(view).is_some_and(|c| match what {
        Repair::Hull => c.purchased_hull_repairs,
        Repair::Items => c.purchased_item_repairs,
        Repair::Shuttles => c.purchased_lost_shuttles,
    })
}

/// Pays for a repair; it is done when the next round starts.
pub fn buy_repair(view: &mut RoundView<'_>, content: &RoundContent, what: Repair) -> bool {
    let cost = repair_price(view, content, what);
    if repair_bought(view, what) || cost <= 0 || !super::pay(view, content, cost) {
        return false;
    }
    if let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        *flag(c, what) = true;
    }
    tracing::info!("bought the repair of {what:?} for {cost}");
    true
}

/// Carries out the paid repairs at a round start (`round-flow.md` §5.4
/// step 2).
pub fn carry_out_repairs(
    session: &mut GameSession,
    sim: &mut abyssal_sim::Simulation,
    subs: &[usize],
) {
    let Some(c) = session.campaign_mut() else {
        return;
    };
    if std::mem::take(&mut c.purchased_hull_repairs) {
        sim.repair_walls_of(subs);
    }
    if std::mem::take(&mut c.purchased_item_repairs) {
        sim.repair_items_of(subs);
    }
    // The shuttle itself comes back with the submarine's file.
    c.purchased_lost_shuttles = false;
}
