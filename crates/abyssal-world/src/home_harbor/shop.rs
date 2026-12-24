// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Buying for the player's outpost: modules, and other devices in the place
//! of those that are there.
//!
//! Rules: `docs/specs/home-harbor/05-building.md` §5–§7.

use abyssal_content::home_harbor::modules::{Module, ModulePlan};
use abyssal_content::prefabs::ItemPrefab;
use abyssal_sim::outpost::PlacedModuleInfo;
use abyssal_sim::{EntityId, EntityKind};

use super::Outpost;
use super::orders::{self, MOST_MODULES, Order, Place};
use crate::map::Location;
use crate::round::{RoundContent, RoundView};
use crate::services::{self, refit};

/// Matches original behaviour: the longest name of a location.
const LONGEST_NAME: usize = 32;

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The location of the player's outpost the round is at.
fn here<'a>(view: &'a RoundView<'_>) -> Option<&'a Location> {
    let map = &view.session.as_deref()?.map;
    map.locations.get(view.campaign.level.start?)
}

/// The outpost of the round, if it is the player's.
pub fn outpost<'a>(view: &'a RoundView<'_>) -> Option<&'a Outpost> {
    let o = here(view)?.outpost.as_deref();
    o.filter(|o| o.player_owned)
}

pub(super) fn outpost_mut<'a>(view: &'a mut RoundView<'_>) -> Option<&'a mut Outpost> {
    let at = view.campaign.level.start?;
    let map = &mut view.session.as_deref_mut()?.map;
    let o = map.locations.get_mut(at)?.outpost.as_deref_mut();
    o.filter(|o| o.player_owned)
}

/// The modules that stand there.
pub fn placed<'a>(view: &'a RoundView<'_>) -> &'a [PlacedModuleInfo] {
    let record = view.level.start_outpost_record();
    record.map_or(&[], |r| &r.modules)
}

/// Why something cannot be bought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It is not for sale, or does not fit there.
    NotOffered,
    /// There are as many modules as can be.
    Full,
    /// There are as many of its category as can be.
    CategoryFull,
    /// A technology is missing.
    Research,
    /// Not enough money.
    Money,
    /// Not enough materials.
    Materials,
}

/// What a module costs.
pub fn price(content: &RoundContent, m: &Module) -> i32 {
    if m.price != 0 {
        return m.price;
    }
    let file = orders::file_of(content, m).map(|(_, f)| f.root());
    let of_file = file.and_then(|f| f.attr("price")?.trim().parse().ok());
    of_file.unwrap_or(0)
}

/// The category of a module that stands there.
pub fn category<'a>(content: &'a RoundContent, m: &'a PlacedModuleInfo) -> &'a str {
    if m.category.is_empty() {
        orders::definition(content, &m.file).map_or("", |d| &d.category)
    } else {
        &m.category
    }
}

/// How many modules there are or are ordered; of one category or all.
pub fn count(view: &RoundView<'_>, content: &RoundContent, of: Option<&str>) -> usize {
    let data = &content.map.home_harbor;
    let ordered = outpost(view).map_or(&[][..], |o| &o.orders.modules);
    let Some(of) = of else {
        return placed(view).len() + ordered.len();
    };
    let is = |o: &&Order| {
        let m = data.modules.iter().find(|m| same(&m.identifier, &o.module));
        m.is_some_and(|m| same(&m.category, of))
    };
    let standing = placed(view).iter();
    standing.filter(|m| same(category(content, m), of)).count() + ordered.iter().filter(is).count()
}

/// Whether a technology is known; none is needed for an empty name.
pub fn knows(view: &RoundView<'_>, content: &RoundContent, technology: &str) -> bool {
    let progress = view.session.as_deref().and_then(|s| s.home_harbor.as_ref());
    technology.is_empty()
        || progress.is_none_or(|p| p.has_finished(&content.map.home_harbor, technology))
}

/// Whether a module can be bought now.
pub fn can_buy(view: &RoundView<'_>, content: &RoundContent, m: &Module) -> Result<(), Refusal> {
    let most = usize::try_from(m.max_per_category).unwrap_or(0);
    if !m.sold || outpost(view).is_none() {
        Err(Refusal::NotOffered)
    } else if count(view, content, Some(&m.category)) >= most {
        Err(Refusal::CategoryFull)
    } else if count(view, content, None) >= MOST_MODULES {
        Err(Refusal::Full)
    } else if !knows(view, content, &m.technology) {
        Err(Refusal::Research)
    } else if services::balance(view) < price(content, m) {
        Err(Refusal::Money)
    } else if materials(view, content, m).is_none() {
        Err(Refusal::Materials)
    } else {
        Ok(())
    }
}

/// What the crew would hand over for a module.
fn materials(view: &RoundView<'_>, content: &RoundContent, m: &Module) -> Option<Vec<EntityId>> {
    if m.costs.is_empty() {
        return Some(Vec::new());
    }
    view.sim.controlled()?;
    refit::payment_for(&content.prefabs, m.costs.iter(), &refit::materials(view))
}

/// Orders a module for a place: it is paid for now and stands there when
/// its time is up and the outpost is loaded again.
pub fn buy(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    m: &Module,
    place: &Place,
    opening: usize,
    hallway: f32,
) -> Result<(), Refusal> {
    can_buy(view, content, m)?;
    let gap = i64::from(place.gap.0);
    let taken = outpost(view).is_none_or(|o| o.orders.modules.iter().any(|x| x.gap == gap));
    let plan = orders::file_of(content, m).and_then(|(_, f)| ModulePlan::read(&f.root()));
    let fits = plan.is_some_and(|p| {
        let o = p.openings.get(opening);
        o.is_some_and(|o| orders::sides(o.side) == place.side.opposite())
    });
    if taken || !fits {
        tracing::error!("\"{}\" cannot be joined there", m.identifier);
        return Err(Refusal::NotOffered);
    }
    let parts = materials(view, content, m).ok_or(Refusal::Materials)?;
    if !services::pay(view, content, price(content, m)) {
        return Err(Refusal::Money);
    }
    let names: Vec<String> = { view.sim.trade_items().into_iter() }
        .filter(|t| parts.contains(&t.id))
        .map(|t| t.prefab)
        .collect();
    for id in parts {
        view.sim.remove_item(id);
    }
    let order = Order {
        gap,
        module: m.identifier.clone(),
        opening: i32::try_from(opening).unwrap_or(-1),
        hallway: hallway.clamp(-orders::LONGEST_HALLWAY, orders::LONGEST_HALLWAY),
        steps: m.steps_to_build,
        taken: names,
    };
    if let Some(o) = outpost_mut(view) {
        o.orders.modules.push(order);
    }
    Ok(())
}

/// Gives up an ordered module: the money and the things come back.
pub fn cancel(view: &mut RoundView<'_>, content: &RoundContent, index: usize) -> bool {
    let Some(o) = outpost_mut(view).filter(|o| index < o.orders.modules.len()) else {
        return false;
    };
    let order = o.orders.modules.remove(index);
    let modules = &content.map.home_harbor.modules;
    let Some(m) = modules.iter().find(|m| same(&m.identifier, &order.module)) else {
        return true;
    };
    let back = price(content, m);
    if let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        c.wallet.set_balance(c.wallet.balance.saturating_add(back));
    }
    let me = view.sim.controlled();
    let at = me.and_then(|me| view.sim.npc_position(me));
    let sub = view.level.start_outpost_record().map(|r| r.submarine);
    let spot = at.or_else(|| view.sim.physics().submarine_world_position(sub?));
    for item in &order.taken {
        let held = me.and_then(|me| view.sim.spawn_item_in_inventory(me, item));
        if held.is_none() && spot.is_none_or(|p| view.sim.spawn_item_at(item, p, None).is_none()) {
            tracing::error!("\"{item}\" cannot be given back");
        }
    }
    true
}

/// Why a module has to stay (or its removal cannot be called off).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// It is the first one.
    First,
    /// There is no door between it and the module before.
    NoDoor,
    /// Others hang on it.
    Others,
}

/// Whether the removal of a module can be ordered or called off.
pub fn can_remove(view: &RoundView<'_>, index: usize) -> Result<(), Kept> {
    let all = placed(view);
    let (Some(o), Some(m)) = (outpost(view), all.iter().find(|m| m.index == index)) else {
        return Err(Kept::First);
    };
    if all.first().is_some_and(|f| f.index == index) {
        return Err(Kept::First);
    }
    if m.previous_gap.is_some_and(|g| !orders::has_door(view, g)) {
        return Err(Kept::NoDoor);
    }
    let goes = |m: &PlacedModuleInfo| o.orders.goes(m.index);
    let after = all.iter().any(|x| x.previous == Some(index) && !goes(x));
    let before = all.iter().any(|x| m.previous == Some(x.index) && goes(x));
    let ordered = o.orders.modules.iter().any(|x| {
        let mut gaps = m.gaps.iter();
        gaps.any(|(g, _)| i64::from(g.0) == x.gap)
    });
    if after || before || ordered {
        return Err(Kept::Others);
    }
    Ok(())
}

/// Orders the removal of a module, or calls it off.
pub fn remove(view: &mut RoundView<'_>, index: usize, away: bool) -> Result<(), Kept> {
    can_remove(view, index)?;
    let Ok(id) = i32::try_from(index) else {
        return Err(Kept::First);
    };
    if let Some(o) = outpost_mut(view) {
        o.orders.removals.retain(|i| *i != id);
        if away {
            o.orders.removals.push(id);
        }
    }
    Ok(())
}

/// Gives the outpost a name of the player's.
pub fn rename(view: &mut RoundView<'_>, name: &str) {
    let name: String = name.trim().chars().take(LONGEST_NAME).collect();
    let at = view.campaign.level.start;
    let owned = outpost(view).is_some() && !name.is_empty();
    let map = view.session.as_deref_mut().map(|s| &mut s.map);
    if let Some(l) = map.and_then(|m| m.locations.get_mut(at?)).filter(|_| owned) {
        l.raw_name = Some(name.clone());
        l.name_identifier.clear();
        l.display_name = name;
    }
}

// ---- devices ---------------------------------------------------------------------------------

/// The devices of the outpost that can be exchanged, with the index of
/// their module.
pub fn devices(view: &RoundView<'_>, content: &RoundContent) -> Vec<(EntityId, usize)> {
    let Some(outpost) = view.level.start_outpost_record() else {
        return Vec::new();
    };
    let Some(record) = view.records.submarines.get(outpost.submarine) else {
        return Vec::new();
    };
    let saved = self::outpost(view).and_then(|o| o.building.as_ref()?.element());
    let forbidden = |id: EntityId| {
        // Only the element tells; a module's file or the saved outpost.
        let of = outpost.elements.get(&id);
        let flag = of.and_then(|&(module, child)| {
            let child = child as usize;
            if module == abyssal_sim::outpost::saved::OWN {
                let el = saved.as_ref()?.elements().nth(child)?.1;
                el.attr("allowswapping").map(str::to_owned)
            } else {
                let file = content.outposts.modules.get(module as usize)?.root();
                file.children
                    .get(child)?
                    .attr("allowswapping")
                    .map(str::to_owned)
            }
        });
        flag.is_some_and(|v| v.trim().eq_ignore_ascii_case("false"))
    };
    let mut out = Vec::new();
    for (m, ids) in outpost.modules.iter().zip(&outpost.record_entities) {
        for id in ids {
            let Some(e) = record.entity(*id).filter(|e| !e.disabled) else {
                continue;
            };
            let EntityKind::Item(it) = &e.kind else {
                continue;
            };
            let prefab = content.prefabs.items.get(it.prefab);
            if prefab.is_some_and(|p| !choices(view, content, p).is_empty())
                && view.sim.has_entity(*id)
                && !forbidden(*id)
            {
                out.push((*id, m.index));
            }
        }
    }
    out
}

/// What can stand in the place of a device, itself included; empty when
/// there is nothing else.
pub fn choices(view: &RoundView<'_>, content: &RoundContent, own: &ItemPrefab) -> Vec<usize> {
    let Some(swap) = &own.swappable else {
        return Vec::new();
    };
    let here = here(view);
    let factions = [
        here.and_then(|l| l.faction.as_deref()),
        here.and_then(|l| l.secondary_faction.as_deref()),
        here.and_then(|l| l.original_faction.as_deref()),
    ];
    let items = &content.prefabs.items;
    let mut out: Vec<usize> = content
        .prefabs
        .item(&swap.replacement_on_uninstall)
        .into_iter()
        .collect();
    let before = out.len();
    for (i, p) in items.iter().enumerate() {
        let fits = p.swappable.as_ref().is_some_and(|w| {
            same(&w.swap_identifier, &swap.swap_identifier) && w.sold_at(factions)
        });
        if fits && !out.contains(&i) {
            out.push(i);
        }
    }
    if out.len() == before {
        return Vec::new();
    }
    let me = items
        .iter()
        .position(|p| same(&p.identifier, &own.identifier));
    out.extend(me.filter(|i| !out.contains(i)));
    out
}

/// How many of a device wait in the store of those taken out.
pub fn stored(view: &RoundView<'_>, item: &ItemPrefab) -> u32 {
    let progress = view.session.as_deref().and_then(|s| s.home_harbor.as_ref());
    progress.map_or(0, |p| p.swaps.count(&item.identifier))
}

/// What a device costs.
pub fn swap_price(view: &RoundView<'_>, item: &ItemPrefab) -> i32 {
    // Matches original behaviour: a tenth of what submarines pay.
    match &item.swappable {
        Some(s) if stored(view, item) == 0 => s.price / 10,
        _ => 0,
    }
}

/// The technology a device still needs.
pub fn swap_needs<'a>(
    view: &RoundView<'_>,
    content: &'a RoundContent,
    item: &ItemPrefab,
) -> Option<&'a str> {
    let mut all = content.map.home_harbor.swappables.iter();
    let info = all.find(|s| same(&s.item, &item.identifier))?;
    let missing = stored(view, item) == 0 && !knows(view, content, &info.technology);
    missing.then_some(info.technology.as_str())
}

/// The device that stands there.
fn built(view: &RoundView<'_>, id: EntityId) -> Option<usize> {
    let outpost = view.level.start_outpost_record()?.submarine;
    match &view.records.submarines.get(outpost)?.entity(id)?.kind {
        EntityKind::Item(i) => Some(i.prefab),
        _ => None,
    }
}

/// The device a place has or is going to have.
pub fn device(view: &RoundView<'_>, content: &RoundContent, id: EntityId) -> Option<usize> {
    let ordered = outpost(view).and_then(|o| o.orders.exchange(id));
    match ordered {
        Some(new) => content.prefabs.item(new),
        None => built(view, id),
    }
}

/// Exchanges a device of the outpost: it is there when the outpost is
/// loaded again.
pub fn swap(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    id: EntityId,
    item: usize,
) -> Result<(), Refusal> {
    let items = &content.prefabs.items;
    let now = device(view, content, id).filter(|_| outpost(view).is_some());
    let (Some(now), Some(new)) = (now.and_then(|i| items.get(i)), items.get(item)) else {
        return Err(Refusal::NotOffered);
    };
    if same(&now.identifier, &new.identifier) || !choices(view, content, now).contains(&item) {
        return Err(Refusal::NotOffered);
    }
    if swap_needs(view, content, new).is_some() {
        return Err(Refusal::Research);
    }
    let cost = swap_price(view, new);
    if !services::pay(view, content, cost) {
        return Err(Refusal::Money);
    }
    let progress = view
        .session
        .as_deref_mut()
        .and_then(|s| s.home_harbor.as_mut());
    if let Some(p) = progress {
        p.swaps.take(&new.identifier);
        let worth = now.swappable.as_ref().map_or(0, |s| s.price);
        p.swaps.store(&now.identifier, worth);
    }
    let back = built(view, id).is_some_and(|i| i == item);
    if let Some(o) = outpost_mut(view) {
        o.orders.exchanges.retain(|(i, _)| *i != id);
        if !back {
            o.orders.exchanges.push((id, new.identifier.clone()));
        }
    }
    Ok(())
}
