// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shipyard: which submarines are for sale here, what they cost,
//! buying one, choosing the one for the next journey, and moving into it
//! when the campaign is saved.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §8, §9;
//! `docs/specs/save-format.md` §8.2 step 4.

use abyssal_core::collections::HashMap;
use std::path::Path;

use abyssal_content::campaign_map::CampaignMapContent;
use abyssal_content::prefabs::upgrades::{
    ModifierResult, PropValue, apply_modifier, parse_percentage,
};
use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session::OwnedSub;
use abyssal_formats::save::write::gzip;
use abyssal_formats::sub_info::{SubClass, SubInfo};
use abyssal_sim::sim::campaign::ItemSave;
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::sim::level::DEFAULT_CRUSH_DEPTH;
use abyssal_sim::sim::trade::TradeItem;
use abyssal_sim::upgrades::SubContext;
use abyssal_sim::{EntityId, SimOptions, Simulation, Submarine, World};
use abyssal_xml::lossless::RawNode;
use abyssal_xml::{RawDocument, RawElement};

use crate::campaign::asks::{CampaignAsk, SubDeal};
use crate::campaign::capture::{self, ItemIndex, RegeneratedSub};
use crate::campaign::reputation;
use crate::campaign::round_state::CampaignRole;
use crate::round::{BuiltRound, RoundContent, RoundView};

/// The submarine the crew changes to when the campaign is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Switch {
    /// Its name.
    pub name: String,
    /// The items of the old one move along.
    pub transfer: bool,
    /// What its walls withstand.
    pub walls: Walls,
}

/// What a submarine's file says about its walls (`01-campaign-map.md`
/// §6.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Walls {
    /// Crush depth (m).
    pub depth: f32,
    /// The file has crush depths, with the upgrades it had then.
    pub saved: bool,
    /// Tier and class.
    pub context: SubContext,
}

/// What the shipyard remembers (not saved: the switch is carried out by
/// the save).
#[derive(Debug, Clone, Default)]
pub struct Shipyard {
    /// The chosen submarine.
    pub pending: Option<Switch>,
}

/// The chosen submarine for the next journey.
pub fn pending_switch<'a>(view: &'a RoundView<'_>) -> Option<&'a Switch> {
    view.session.as_deref()?.services.shipyard.pending.as_ref()
}

/// The name of the current submarine, or the one chosen for the next
/// journey.
pub fn current_or_pending(view: &RoundView<'_>) -> String {
    match pending_switch(view) {
        Some(p) => p.name.clone(),
        None => current(view),
    }
}

/// The name of the current submarine.
pub fn current(view: &RoundView<'_>) -> String {
    view.session
        .as_deref()
        .map_or_else(String::new, |s| s.archive.session.submarine.clone())
}

/// The crew owns a submarine of this name.
pub fn is_owned(view: &RoundView<'_>, name: &str) -> bool {
    current(view) == name
        || view.session.as_deref().is_some_and(|s| {
            s.archive
                .session
                .owned_submarines
                .iter()
                .any(|o| o.name == name)
        })
}

/// The headers of the submarines the crew owns, by price and name.
pub fn owned(view: &RoundView<'_>) -> Vec<SubInfo> {
    let mut out: Vec<SubInfo> = view
        .session
        .as_deref()
        .into_iter()
        .flat_map(|s| &s.archive.subs)
        .filter(|e| is_owned(view, &e.name))
        .filter_map(header)
        .collect();
    sort(&mut out);
    out
}

/// The header of a submarine in the save.
pub fn header(entry: &SubEntry) -> Option<SubInfo> {
    let path = Path::new(&entry.entry_name);
    match abyssal_formats::sub_file::parse_submarine_bytes(path, &entry.data, true) {
        Ok(doc) => {
            let mut info = SubInfo::from_root(path, &doc.root);
            info.name.clone_from(&entry.name);
            Some(info)
        }
        Err(e) => {
            tracing::error!("the submarine \"{}\" in the save: {e}", entry.name);
            None
        }
    }
}

/// By price, then by name (§8.2).
pub fn sort(list: &mut [SubInfo]) {
    list.sort_by(|a, b| a.price.cmp(&b.price).then_with(|| a.name.cmp(&b.name)));
}

/// The name of a class in the biomes' tier rules.
fn class_name(c: SubClass) -> Option<&'static str> {
    match c {
        SubClass::Undefined | SubClass::Other(_) => None,
        SubClass::Scout => Some("Scout"),
        SubClass::Attack => Some("Attack"),
        SubClass::Transport => Some("Transport"),
    }
}

/// Whether the current location sells a submarine (§8.2 "Shipyard").
pub fn is_for_sale(
    view: &RoundView<'_>,
    content: &RoundContent,
    looks: &CampaignMapContent,
    sub: &SubInfo,
) -> bool {
    if !sub.campaign_compatible() || sub.class == SubClass::Undefined || is_owned(view, &sub.name) {
        return false;
    }
    let Some(l) = super::location(view) else {
        return false;
    };
    let ty = content.map.location_type(&l.location_type);
    let sold = if sub.sold_by.is_empty() {
        ty.is_none_or(|t| t.sells_common_subs)
    } else {
        l.faction
            .as_deref()
            .is_some_and(|f| sub.sold_by.iter().any(|s| s.eq_ignore_ascii_case(f)))
    };
    sold && l.biome.as_deref().is_none_or(|b| {
        let most = looks.highest_tier(Some(b), &l.location_type, class_name(sub.class));
        sub.tier <= most
    })
}

/// The price of a submarine here (§8.3).
pub fn price(view: &RoundView<'_>, content: &RoundContent, sub: &SubInfo) -> i32 {
    let Some(l) = super::location(view) else {
        return sub.price;
    };
    let here = content
        .map
        .location_type(&l.location_type)
        .map_or(1.0, |t| t.store.shipyard_price_multiplier);
    let setting = view
        .session
        .as_deref()
        .map_or(1.0, |s| s.settings().shipyard_price_multiplier);
    super::refit::after_talents(view, content, sub.price as f32 * setting * here) as i32
}

/// The location's faction would sell it to the crew.
pub fn enough_reputation(view: &RoundView<'_>, content: &RoundContent, sub: &SubInfo) -> bool {
    if sub.min_reputation <= 0.0 {
        return true;
    }
    let value = super::location(view)
        .and_then(|l| l.faction.as_deref())
        .and_then(|f| content.map.faction(f))
        .zip(view.session.as_deref().and_then(|s| s.campaign()))
        .map_or(0.0, |(f, c)| reputation::value(c, f));
    value >= sub.min_reputation
}

/// A client's player wants something done with a submarine: the others vote
/// about it. False if this is not a client.
fn ask(view: &mut RoundView<'_>, deal: SubDeal, name: &str, move_items: bool) -> bool {
    let is_client = view.campaign.role == CampaignRole::Client;
    if is_client {
        view.campaign.asks.push(CampaignAsk::Submarine {
            deal,
            name: name.to_owned(),
            move_items,
        });
    }
    is_client
}

/// Buys a submarine and chooses it for the next journey.
pub fn buy_and_switch(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    sub: &SubInfo,
    transfer: bool,
) -> bool {
    if ask(view, SubDeal::BuyAndSwitch, &sub.name, transfer) {
        return false;
    }
    buy(view, content, sub) && switch(view, content, &sub.name, transfer)
}

/// Takes over what the server has done after a vote. The file of a new
/// submarine comes with the next save.
pub fn follow(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    deal: SubDeal,
    name: &str,
    transfer: bool,
) {
    if deal != SubDeal::Switch
        && !is_owned(view, name)
        && let Some(s) = view.session.as_deref_mut()
    {
        s.archive.session.owned_submarines.push(OwnedSub {
            name: name.to_owned(),
            ..OwnedSub::default()
        });
    }
    if deal != SubDeal::Buy {
        choose(view, content, name, transfer);
    }
}

/// Buys a submarine from its file; false when nothing was bought. A client
/// asks the others.
pub fn buy(view: &mut RoundView<'_>, content: &RoundContent, sub: &SubInfo) -> bool {
    if is_owned(view, &sub.name)
        || !enough_reputation(view, content, sub)
        || ask(view, SubDeal::Buy, &sub.name, false)
    {
        return false;
    }
    let bytes = match std::fs::read(&sub.path) {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("reading \"{}\" failed: {e}", sub.path.display());
            return false;
        }
    };
    let cost = price(view, content, sub);
    if !super::pay(view, content, cost) {
        return false;
    }
    let packed = bytes.starts_with(&[0x1f, 0x8b]);
    if let Some(s) = view.session.as_deref_mut() {
        s.archive.subs.push(SubEntry {
            name: sub.name.clone(),
            entry_name: format!("{}.sub", sub.name),
            data: if packed { bytes } else { gzip(&bytes) },
        });
        s.archive.session.owned_submarines.push(OwnedSub {
            name: sub.name.clone(),
            ..OwnedSub::default()
        });
    }
    tracing::info!("bought the submarine \"{}\" for {cost}", sub.name);
    true
}

/// Chooses the submarine for the next journey. A client asks the others.
pub fn switch(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    name: &str,
    transfer: bool,
) -> bool {
    if ask(view, SubDeal::Switch, name, transfer) {
        return false;
    }
    choose(view, content, name, transfer)
}

fn choose(view: &mut RoundView<'_>, content: &RoundContent, name: &str, transfer: bool) -> bool {
    if !is_owned(view, name) {
        return false;
    }
    let walls = view
        .session
        .as_deref()
        .filter(|_| name != current(view))
        .and_then(|s| s.archive.subs.iter().find(|e| e.name == name))
        .and_then(|e| walls_of(Path::new(&e.entry_name), &e.data, true, content))
        .unwrap_or_else(|| main_walls(view));
    if let Some(s) = view.session.as_deref_mut() {
        s.services.shipyard.pending = Some(Switch {
            name: name.to_owned(),
            transfer,
            walls,
        });
    }
    tracing::info!("the crew changes to \"{name}\", items move: {transfer}");
    true
}

// ---- crush depth -----------------------------------------------------------------------------

/// The module that makes walls withstand more.
const WALL_MODULE: &str = "increasewallhealth";

/// Reads what the walls of a submarine withstand from its file.
fn walls_of(path: &Path, data: &[u8], packed: bool, content: &RoundContent) -> Option<Walls> {
    let doc = match abyssal_formats::sub_file::parse_submarine_bytes(path, data, packed) {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("{}: {e}", path.display());
            return None;
        }
    };
    let depth = doc
        .root
        .children
        .iter()
        .filter(|c| c.is("Structure"))
        .filter(|c| {
            c.attr("identifier")
                .and_then(|id| content.prefabs.structure(id))
                .and_then(|i| content.prefabs.structures.get(i))
                .is_some_and(|p| p.body)
        })
        .filter_map(|c| abyssal_xml::values::parse_f32(c.attr("crushdepth")?).ok())
        .min_by(f32::total_cmp);
    Some(Walls {
        depth: depth.unwrap_or(DEFAULT_CRUSH_DEPTH),
        saved: depth.is_some(),
        context: SubContext::from_root(&doc.root),
    })
}

/// The crush depth of a submarine of the crew or for sale, with the wall
/// upgrades it has or gets (`01-campaign-map.md` §6.4).
pub fn crush_depth(view: &RoundView<'_>, content: &RoundContent, sub: &SubInfo) -> f32 {
    if sub.name == current(view) {
        return upgraded(view, content, main_walls(view));
    }
    let entry = view
        .session
        .as_deref()
        .and_then(|s| s.archive.subs.iter().find(|e| e.name == sub.name));
    let walls = match entry {
        Some(e) => walls_of(Path::new(&e.entry_name), &e.data, true, content),
        None => std::fs::read(&sub.path)
            .ok()
            .and_then(|b| walls_of(&sub.path, &b, b.starts_with(&[0x1f, 0x8b]), content)),
    };
    walls.map_or(DEFAULT_CRUSH_DEPTH, |w| upgraded(view, content, w))
}

/// The crush depth of the submarine of the next journey.
pub fn next_crush_depth(view: &RoundView<'_>, content: &RoundContent) -> f32 {
    let walls = match pending_switch(view) {
        Some(p) if p.name != current(view) => p.walls,
        _ => main_walls(view),
    };
    upgraded(view, content, walls)
}

fn main_walls(view: &RoundView<'_>) -> Walls {
    Walls {
        depth: crate::campaign::leave::crush_depth(view),
        saved: true,
        context: super::refit::sub_context(view),
    }
}

fn upgraded(view: &RoundView<'_>, content: &RoundContent, walls: Walls) -> f32 {
    let u = &content.prefabs.upgrades;
    let Some(m) = u.module(WALL_MODULE) else {
        return walls.depth;
    };
    let modifier = m
        .targets
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case("structure"))
        .and_then(|t| {
            let mut all = t.properties.iter();
            all.find(|(n, _)| n.eq_ignore_ascii_case("crushdepth"))
        });
    let (Some((_, modifier)), Some(levels)) = (
        modifier,
        super::refit::levels_on(view, content, WALL_MODULE, walls.context),
    ) else {
        return walls.depth;
    };
    with_levels(walls, modifier, levels)
}

/// `levels`: what is carried out, and what will be.
fn with_levels(walls: Walls, modifier: &str, (now, next): (i32, i32)) -> f32 {
    let now = if walls.saved { now } else { 0 };
    if next <= now {
        return walls.depth;
    }
    let mut depth = walls.depth;
    if now > 0 {
        depth /= 1.0 + parse_percentage(modifier) as f32 / 100.0 * now as f32;
    }
    match apply_modifier(modifier, &PropValue::Number(depth), next) {
        ModifierResult::Number(k) => k,
        _ => depth,
    }
}

// ---- moving ----------------------------------------------------------------------------------

/// An item on the move, with what is in it.
#[derive(Debug, Clone)]
struct Luggage {
    item: ItemSave,
    element: Option<RawElement>,
    /// Per container and slot.
    inside: Vec<Vec<Vec<Luggage>>>,
}

/// The items that go along (§8.9): what lies in the player's submarines
/// and is not part of them.
pub fn movable(view: &RoundView<'_>, content: &RoundContent) -> Vec<EntityId> {
    let subs = super::refit::repaired_subs(view);
    let trade: HashMap<EntityId, TradeItem> = view
        .sim
        .trade_items()
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let has = |id: &str, names: &[&str]| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .is_some_and(|p| {
                p.components
                    .iter()
                    .any(|c| names.iter().any(|n| c.name.eq_ignore_ascii_case(n)))
            })
    };
    let pickable = |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .is_some_and(|p| p.inventory.is_pickable())
    };
    let stays = |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .is_some_and(|p| {
                p.attributes.iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case("donttransferbetweensubs")
                        && abyssal_xml::values::parse_bool(v).unwrap_or(false)
                })
            })
    };
    let mut out: Vec<EntityId> = trade
        .values()
        .filter(|t| {
            t.character.is_none()
                && t.sub.is_some_and(|s| subs.contains(&s))
                && t.interactable
                && !t.attached
                && !t.connected_wire
                && t.containers.last().is_none_or(|c| c.interactable)
                && !stays(&t.prefab)
                && pickable(&t.prefab)
                && !has(&t.prefab, &["Door"])
                && t.containers.iter().all(|c| {
                    trade
                        .get(&c.item)
                        .is_none_or(|c| !has(&c.prefab, &["CircuitBox", "Planter"]))
                })
        })
        .map(|t| t.id)
        .collect();
    out.sort_unstable_by_key(|i| i.0);
    out
}

fn pack(
    items: &ItemIndex,
    elements: &HashMap<EntityId, RawElement>,
    go: &[EntityId],
    id: EntityId,
) -> Option<Luggage> {
    let item = items.get(id)?.clone();
    let inside = item
        .containers
        .iter()
        .map(|slots| {
            slots
                .iter()
                .map(|slot| {
                    slot.iter()
                        .filter(|i| go.contains(i))
                        .filter_map(|i| pack(items, elements, go, *i))
                        .collect()
                })
                .collect()
        })
        .collect();
    Some(Luggage {
        element: elements.get(&id).cloned(),
        item,
        inside,
    })
}

/// What leaves the old submarine, and what is on the way to the new one.
#[derive(Debug, Default)]
pub struct Move {
    /// Everything that goes.
    pub items: Vec<EntityId>,
    luggage: Vec<Luggage>,
}

impl Move {
    /// Nothing moves.
    pub fn is_empty(&self) -> bool {
        self.luggage.is_empty()
    }

    /// Takes the items of a saved submarine for the way; `elements` are
    /// theirs in its document.
    pub fn pack(&mut self, items: &ItemIndex, elements: &HashMap<EntityId, RawElement>) {
        let roots = self.items.iter().filter(|id| {
            !items.get(**id).is_some_and(|i| {
                matches!(i.place, ItemPlace::Container { container, .. }
                    if self.items.contains(&container))
            })
        });
        self.luggage = roots
            .filter_map(|id| pack(items, elements, &self.items, *id))
            .collect();
    }
}

/// The items that will move when this round is saved; none when the crew
/// stays or leaves them behind.
pub fn plan(round: &mut BuiltRound, content: &RoundContent) -> Move {
    let view = round.view();
    let moves = pending_switch(&view).is_some_and(|p| p.transfer && p.name != current(&view));
    Move {
        items: if moves {
            movable(&view, content)
        } else {
            Vec::new()
        },
        luggage: Vec::new(),
    }
}

/// The crew changes to another submarine when this round is saved.
pub fn changes_submarine(view: &RoundView<'_>) -> bool {
    pending_switch(view).is_some_and(|p| p.name != current(view))
}

/// The old submarine's file without the moved items, those in its shuttles
/// included.
pub fn clear_out(
    regen: &RegeneratedSub,
    subs: &[Submarine],
    main: usize,
    moved: &[EntityId],
) -> Result<SubEntry, String> {
    let xml = abyssal_formats::save::inflate(&regen.entry.data).map_err(|e| e.to_string())?;
    let mut doc = RawDocument::parse_bytes(&xml).map_err(|e| e.to_string())?;
    capture::visit_docs(&mut doc.root, subs, main, &mut |root, sub| {
        let gone: Vec<i64> = moved
            .iter()
            .filter_map(|id| regen.written(sub, *id))
            .collect();
        remove_items(root, &gone);
    });
    doc.root.set_attr("noitems", "true");
    Ok(SubEntry {
        data: gzip(&doc.to_bytes()),
        ..regen.entry.clone()
    })
}

fn remove_items(root: &mut RawElement, moved: &[i64]) {
    let gone: Vec<usize> = root
        .elements()
        .filter(|(_, e)| {
            e.is("Item")
                && e.attr("ID")
                    .and_then(|v| v.trim().parse::<i64>().ok())
                    .is_some_and(|id| moved.contains(&id))
        })
        .map(|(i, _)| i)
        .collect();
    for i in gone.into_iter().rev() {
        root.take_element(i);
    }
    root.drop_holes();
    // Nor do the containers left behind name them any more.
    for child in root.children_mut() {
        let RawNode::Element(el) = &mut child.node else {
            continue;
        };
        for part in el.children_mut() {
            let RawNode::Element(c) = &mut part.node else {
                continue;
            };
            let Some(held) = c.attr("contained").filter(|_| c.is("ItemContainer")) else {
                continue;
            };
            let gone = |v: &str| v.trim().parse().is_ok_and(|id| moved.contains(&id));
            let left: Vec<String> = held
                .split(',')
                .map(|slot| {
                    let stay: Vec<&str> = slot.split(';').filter(|v| !gone(v)).collect();
                    stay.join(";")
                })
                .collect();
            let left = left.join(",");
            if left != held {
                c.set_attr("contained", left);
            }
        }
    }
}

/// Changes to the chosen submarine: the items are stowed in it, and it
/// becomes the current one.
pub fn carry_out(round: &mut BuiltRound, content: &RoundContent, luggage: &Move) {
    let Some(session) = round.session.as_mut() else {
        return;
    };
    let Some(to) = session.services.shipyard.pending.take() else {
        return;
    };
    let archive = &mut session.archive;
    if to.name == archive.session.submarine {
        return;
    }
    let Some(entry) = archive.subs.iter_mut().find(|s| s.name == to.name) else {
        tracing::error!("the submarine \"{}\" is not in the save", to.name);
        return;
    };
    if !luggage.is_empty() {
        match stow(entry, content, luggage) {
            Ok(data) => entry.data = data,
            Err(e) => tracing::error!("moving the items to \"{}\" failed: {e}", to.name),
        }
    }
    let old = std::mem::replace(&mut archive.session.submarine, to.name.clone());
    for name in [&old, &to.name] {
        if !archive
            .session
            .owned_submarines
            .iter()
            .any(|o| o.name == *name)
        {
            archive.session.owned_submarines.push(OwnedSub {
                name: name.clone(),
                ..OwnedSub::default()
            });
        }
    }
    session.services.refit = Default::default();
    tracing::info!("the crew moved from \"{old}\" to \"{}\"", to.name);
}

/// The new submarine's file with the moved items in it.
fn stow(entry: &SubEntry, content: &RoundContent, luggage: &Move) -> Result<Vec<u8>, String> {
    let path = Path::new(&entry.entry_name);
    let doc = abyssal_formats::sub_file::parse_submarine_bytes(path, &entry.data, true)
        .map_err(|e| e.to_string())?;
    let mut world = World::new();
    let main = world
        .load_submarine(&doc.root, &content.prefabs, [0.0, 0.0])
        .map_err(|e| e.to_string())?;
    let mut sim = Simulation::new(&world, &content.prefabs, SimOptions::default());
    let mut sources = HashMap::default();
    let ids: Vec<EntityId> = luggage
        .luggage
        .iter()
        .filter_map(|l| unpack(&mut sim, content, main, l, &mut sources))
        .collect();
    if !sim.stow_items(main, &ids) {
        return Err("no hull to put them in".to_owned());
    }
    let items = ItemIndex::new(sim.item_saves());
    let live = crate::campaign::live::Live::new(&sim, &content.prefabs);
    let made = capture::regenerate_sub(
        entry,
        &world.submarines,
        main,
        &items,
        &sources,
        Some(&content.prefabs),
        &|id| live.prefab_tags(id),
        &mut |mut doc| live.write(&mut doc),
    )?;
    let xml = abyssal_formats::save::inflate(&made.entry.data).map_err(|e| e.to_string())?;
    let mut doc = RawDocument::parse_bytes(&xml).map_err(|e| e.to_string())?;
    doc.root.set_attr("noitems", "false");
    Ok(gzip(&doc.to_bytes()))
}

fn unpack(
    sim: &mut Simulation,
    content: &RoundContent,
    sub: usize,
    l: &Luggage,
    sources: &mut HashMap<EntityId, RawElement>,
) -> Option<EntityId> {
    let at = sim
        .physics()
        .submarine_world_position(sub)
        .unwrap_or_default();
    let plain = l.element.as_ref().map(RawElement::to_element);
    let id = match &plain {
        Some(e) => sim.spawn_saved_item(
            &content.prefabs,
            e,
            crate::campaign::target_version(),
            at,
            Some(sub),
        )?,
        None => {
            let id = sim.spawn_item_at(&l.item.identifier, at, Some(sub))?;
            let most = sim.item_draw_state(id).map_or(100.0, |d| d.condition.1);
            let (condition, full) = l.item.condition;
            let share = if full > 0.0 { condition / full } else { 1.0 };
            sim.set_item_condition(id, most * share);
            sim.apply_saved_item_state(id, Some(&l.item.tags.join(",")), None);
            id
        }
    };
    if let Some(e) = &l.element {
        sources.insert(id, e.clone());
    }
    for (k, slots) in l.inside.iter().enumerate() {
        for inner in slots.iter().flatten() {
            if let Some(child) = unpack(sim, content, sub, inner, sources)
                && !sim.put_in_container(id, k, child, None)
            {
                tracing::warn!("\"{}\" fell out on the way", inner.item.identifier);
            }
        }
    }
    if let Some(e) = &plain {
        sim.finish_saved_item(id, e);
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walls(depth: f32, saved: bool) -> Walls {
        Walls {
            depth,
            saved,
            context: SubContext::default(),
        }
    }

    #[test]
    fn wall_upgrades_count_once() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.5, "{a} {b}");
        // The worked example of §6.4: nothing in the file, two bought.
        near(with_levels(walls(3500.0, false), "+15%", (2, 2)), 4550.0);
        // One level is in the walls, one more comes.
        near(with_levels(walls(4025.0, true), "+15%", (1, 2)), 4550.0);
        near(with_levels(walls(4550.0, true), "+15%", (2, 2)), 4550.0);
    }

    #[test]
    fn moved_items_leave_the_file_and_their_containers() {
        let xml = r#"<Submarine>
          <Item identifier="cabinet" ID="1"><ItemContainer contained="2;3,4,"/></Item>
          <Item identifier="a" ID="2"/>
          <Item identifier="b" ID="3"/>
          <Item identifier="c" ID="4"/>
        </Submarine>"#;
        let mut doc = RawDocument::parse(xml).expect("fixture");
        remove_items(&mut doc.root, &[2, 4]);
        let left: Vec<_> = doc
            .root
            .elements()
            .filter_map(|(_, e)| e.attr("ID"))
            .collect();
        assert_eq!(left, ["1", "3"]);
        let held = doc
            .root
            .child("Item")
            .and_then(|i| i.child("ItemContainer"))
            .and_then(|c| c.attr("contained"));
        assert_eq!(held, Some("3,,"));
    }
}
