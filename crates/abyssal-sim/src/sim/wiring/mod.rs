// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wiring: connection panels (locks, the panel user, hanging wires, the
//! rewiring rules and the shock roll) and wire items (ends, nodes, the held
//! wire, the length limit), plus circuit boxes ([`circuit_box`]).
//! Rules: `docs/specs/wiring.md`, `docs/specs/circuit-box.md`.
//!
//! The ends of every wire live in the [`PowerNet`] (the wiring graph that
//! signals and power walk); this module owns the rest of a wire's state
//! ([`WireState`] on the wire item) and of a panel ([`PanelState`] on the
//! panel item), and changes ends only through the net's connect and
//! disconnect, which do the grid and recipient bookkeeping of §8.

mod api;
pub mod circuit_box;
mod held;
pub mod nodes;
mod panel;
mod rules;
pub mod save;

use std::sync::Arc;

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

pub use api::{ConnectionView, HangingView, PanelView, PanelWireView, WireView};
pub(crate) use held::refresh_active;
pub use panel::{ReleaseOutcome, wire_locked};
pub(crate) use panel::{panel_locked, rewiring_allowed, shock_roll, wire_disabled};
pub use save::{ConnectionSave, PanelSave, WireSave};

use super::power::{ConnId, PowerNet};
use super::{EntityIndex, TickSet};
use crate::{EntityId, EntityKind};

/// Matches original behaviour: wiring constants (`wiring.md` §12).
pub mod limits {
    /// Default `MaxLength` (px).
    pub const MAX_LENGTH: f32 = 5000.0;
    /// The wire snaps off beyond this factor of `MaxLength`.
    pub const SNAP_FACTOR: f32 = 1.5;
    /// Pull-back force per unit of the user's mass.
    pub const PULL_FORCE: f32 = 50.0;
    /// The arm reaches out when the overshoot exceeds this (px).
    pub const ARM_THRESHOLD: f32 = 50.0;
    /// Arm reach (px).
    pub const ARM_REACH: f32 = 150.0;
    /// Node attach distance from the character (px).
    pub const ATTACH_DISTANCE: f32 = 150.0;
    /// Minimum distance between a new node and the last one (px).
    pub const MIN_NODE_DISTANCE: f32 = 7.0;
    /// Maximum node count.
    pub const MAX_NODES: usize = 255;
    /// Edit delay after a use (s).
    pub const EDIT_DELAY: f32 = 0.1;
    /// Edit delay while the user has an item selected (s).
    pub const SELECTED_EDIT_DELAY: f32 = 0.5;
    /// Default wire width factor.
    pub const WIDTH: f32 = 0.3;
    /// Shock roll: uniform draw upper bound.
    pub const SHOCK_DRAW: f32 = 0.5;
    /// No shock below this voltage.
    pub const SHOCK_FREE_VOLTAGE: f32 = 0.1;
}

/// A wire item's state besides its ends (`wiring.md` §2.3).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct WireState {
    /// Prefab index.
    pub prefab: usize,
    /// Sub-local path points.
    pub nodes: Vec<[f32; 2]>,
    /// `Width`.
    pub width: f32,
    /// `MaxLength`.
    pub max_length: f32,
    /// `HiddenInGame`.
    pub hidden_in_game: bool,
    /// `NoAutoLock`.
    pub no_auto_lock: bool,
    /// `UseSpriteDepth`.
    pub use_sprite_depth: bool,
    /// `DropOnConnect`.
    pub drop_on_connect: bool,
    /// Runtime hidden flag (docking-port wires).
    pub hidden: bool,
    /// Own lock ("lock all default wires").
    pub locked: bool,
    /// Active (held with one end connected).
    pub active: bool,
    /// Node edit delay (s).
    pub edit_delay: f32,
    /// The next node while held (sub-local), if it can be placed.
    pub next_node: Option<[f32; 2]>,
    /// The submarine the next node is relative to.
    pub next_sub: Option<usize>,
    /// Item sprite colour (the wire colour).
    pub color: [u8; 4],
}

impl WireState {
    /// Length of the sections (§7.9).
    pub fn length(&self) -> f32 {
        nodes::length(&self.nodes)
    }
}

/// Display data of one connection (`wiring.md` §2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionDisplay {
    /// Display order.
    pub order: i32,
    /// Display name text tag (may carry `~` variables).
    pub tag: Option<String>,
    /// Fallback text tag.
    pub fallback: Option<String>,
    /// `maxplayerconnectablewires`.
    pub max_player_wires: usize,
    /// Circuit-box pin label (replaces the display name).
    pub label_override: Option<String>,
}

/// A connection panel's state (`wiring.md` §2.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct PanelState {
    /// Index of the `ConnectionPanel` among the prefab's components.
    pub component: usize,
    /// `Locked`.
    pub locked: bool,
    /// Temporarily locked (outposts, [`crate::sim::outpost_rules`]).
    pub temp_locked: bool,
    /// The character with the panel open.
    pub user: Option<Entity>,
    /// Hanging wires (insertion order).
    pub hanging: Vec<EntityId>,
    /// Required skills (identifier, level) of the shock roll.
    pub skills: Vec<(String, f32)>,
    /// Display data aligned with the item's connections.
    pub connections: Vec<ConnectionDisplay>,
}

impl PanelState {
    /// Effectively locked (§3.1).
    pub fn effectively_locked(&self) -> bool {
        self.locked || self.temp_locked
    }
}

/// Session settings of rewiring (`wiring.md` §3.2).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct WiringSettings {
    /// A multiplayer session (single player otherwise).
    pub multiplayer: bool,
    /// Server setting `AllowRewiring`.
    pub allow_rewiring: bool,
    /// The sub editor.
    pub editor: bool,
}

impl Default for WiringSettings {
    fn default() -> Self {
        Self {
            multiplayer: false,
            allow_rewiring: true,
            editor: false,
        }
    }
}

/// What wiring did, for the client's sounds and logs.
#[derive(Debug, Clone, PartialEq)]
pub enum WiringEvent {
    /// A panel's wiring changed (restarts the rewiring sound, §5.10).
    Rewired {
        /// The panel item.
        item: EntityId,
    },
    /// The shock roll failed (`OnFailure` effects ran, §6.7).
    Shock {
        /// The panel item.
        item: EntityId,
        /// The character.
        character: EntityId,
    },
    /// A wire snapped off beyond 1.5 × its maximum length (§7.4).
    Snapped {
        /// The wire item.
        wire: EntityId,
    },
}

/// Events since the client last took them.
#[derive(Resource, Debug, Default)]
pub struct WiringEvents(pub Vec<WiringEvent>);

/// Prefab data wiring needs at runtime: wire prefabs (the picker list) and
/// circuit-box component prefabs, by prefab index.
#[derive(Resource, Debug, Default, Clone)]
pub struct WiringLibrary {
    /// Prefabs by index: wires, circuit-box components and every prefab
    /// with a wire or a connection panel (items created at runtime join
    /// the power net through them).
    pub prefabs: abyssal_core::collections::HashMap<usize, Arc<ItemPrefab>>,
    /// Lower-case identifier → prefab index (those above).
    pub by_identifier: abyssal_core::collections::HashMap<String, usize>,
    /// The wire picker list (`wiring.md` §9): wire prefabs in order.
    pub wire_list: Vec<usize>,
    /// Circuit-box component prefabs (`circuit-box.md` §8.4), by name.
    pub components: Vec<usize>,
}

/// Wires being released from an inventory by `DropOnConnect`: their
/// inventory events must not clear them (§7.2 step 7).
#[derive(Resource, Debug, Default)]
pub(crate) struct ReleaseGuard(pub Vec<EntityId>);

fn bool_attr(el: Option<&Element>, prefab: &Element, name: &str, default: bool) -> bool {
    el.and_then(|e| e.attr(name))
        .or_else(|| prefab.attr(name))
        .map_or(default, parse_serialized_bool)
}

fn f32_attr(el: Option<&Element>, prefab: &Element, name: &str, default: f32) -> f32 {
    el.and_then(|e| e.attr(name))
        .or_else(|| prefab.attr(name))
        .and_then(super::power::math::parse_serialized_f32)
        .unwrap_or(default)
}

/// The wire state of a wire item (`wiring.md` §2.3).
pub(crate) fn wire_state(
    prefab_index: usize,
    prefab: &ItemPrefab,
    saved: &[Option<Element>],
    nodes: Vec<[f32; 2]>,
    color: [u8; 4],
) -> Option<WireState> {
    let k = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("wire"))?;
    let def = &prefab.components[k].element;
    let el = saved.get(k).and_then(Option::as_ref);
    Some(WireState {
        prefab: prefab_index,
        nodes,
        width: f32_attr(el, def, "width", limits::WIDTH),
        max_length: f32_attr(None, def, "maxlength", limits::MAX_LENGTH),
        hidden_in_game: bool_attr(None, def, "hiddeningame", false),
        no_auto_lock: bool_attr(el, def, "noautolock", false),
        use_sprite_depth: bool_attr(el, def, "usespritedepth", false),
        drop_on_connect: bool_attr(None, def, "droponconnect", true),
        hidden: false,
        locked: false,
        active: false,
        edit_delay: 0.0,
        next_node: None,
        next_sub: None,
        color,
    })
}

/// Display data of a prefab panel's connections (§2.2), aligned with the
/// prefab's `input`/`output` children.
pub(crate) fn connection_display(panel: &Element) -> Vec<ConnectionDisplay> {
    let conns: Vec<&Element> = panel
        .children
        .iter()
        .filter(|c| c.is("input") || c.is("output"))
        .collect();
    let mut out: Vec<ConnectionDisplay> = Vec::new();
    for (i, c) in conns.iter().enumerate() {
        let output = c.is("output");
        let name = c
            .attr("name")
            .unwrap_or(if output { "output" } else { "input" });
        let order = match c
            .attr("displayorderoverride")
            .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
        {
            Some(o) => o,
            None => conns[..i]
                .iter()
                .zip(&out)
                .filter(|(p, _)| p.is("output") == output)
                .map(|(_, d)| d.order + 1)
                .max()
                .unwrap_or(0),
        };
        // The last prefab connection with this name (or alias) gives the
        // display name.
        let source = conns
            .iter()
            .rev()
            .find(|p| {
                p.attr("name") == Some(name)
                    || p.attr("aliases").is_some_and(|a| {
                        abyssal_xml::values::string_list(a).any(|x| x.trim() == name)
                    })
            })
            .copied()
            .unwrap_or(c);
        let max_wires = c
            .attr("maxwires")
            .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
            .map_or(5, |n| usize::try_from(n).unwrap_or(0));
        out.push(ConnectionDisplay {
            order,
            tag: source.attr("displayname").map(str::to_owned),
            fallback: source.attr("fallbackdisplayname").map(str::to_owned),
            max_player_wires: c
                .attr("maxplayerconnectablewires")
                .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
                .map_or(max_wires, |n| usize::try_from(n).unwrap_or(0)),
            label_override: None,
        });
    }
    out
}

/// The panel state of an item with a connection panel.
pub(crate) fn panel_state(
    prefab: &ItemPrefab,
    saved: &[Option<Element>],
    hanging: Vec<EntityId>,
    connection_count: usize,
) -> Option<PanelState> {
    let k = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("connectionpanel"))?;
    let def = &prefab.components[k].element;
    let el = saved.get(k).and_then(Option::as_ref);
    let skills = def
        .children_named("requiredskill")
        .filter_map(|s| {
            let id = s.attr("identifier").or_else(|| s.attr("name"))?;
            let level = s
                .attr("level")
                .and_then(super::power::math::parse_serialized_f32)
                .unwrap_or(0.0);
            Some((id.to_lowercase(), level))
        })
        .collect();
    let mut connections = connection_display(def);
    connections.truncate(connection_count);
    Some(PanelState {
        component: k,
        locked: bool_attr(el, def, "locked", false),
        temp_locked: false,
        user: None,
        hanging,
        skills,
        connections,
    })
}

/// Builds wire and panel states from the loaded records, the library and
/// the resources, then the circuit boxes.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let mut library = WiringLibrary::default();
    let mut list: Vec<(bool, u32, usize)> = Vec::new();
    for (i, p) in prefabs.items.iter().enumerate() {
        let tagged = |t: &str| p.tags.iter().any(|x| x.eq_ignore_ascii_case(t));
        let wire = tagged("wire");
        let component =
            tagged("circuitboxcomponent") || p.identifier.eq_ignore_ascii_case("fpgacircuit");
        let wired = p.components.iter().any(|c| {
            c.name.eq_ignore_ascii_case("wire") || c.name.eq_ignore_ascii_case("connectionpanel")
        });
        if !(wire || component || wired) {
            continue;
        }
        library.prefabs.insert(i, Arc::clone(p));
        library
            .by_identifier
            .entry(p.identifier.to_lowercase())
            .or_insert(i);
        if wire && !p.name.is_empty() && !tagged("thalamus") && !tagged("alien") {
            let cannot_buy = p.default_price.is_none();
            list.push((cannot_buy, p.uint_id, i));
        }
        if tagged("circuitboxcomponent") {
            library.components.push(i);
        }
    }
    list.sort_by_key(|&(c, id, _)| (c, id));
    library.wire_list = list.into_iter().map(|(_, _, i)| i).collect();
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(it) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(it.prefab) else {
                continue;
            };
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            if let Some(w) = wire_state(
                it.prefab,
                prefab,
                &it.components,
                it.wire_nodes.clone(),
                it.sprite_color,
            ) {
                world.entity_mut(entity).insert(w);
            }
            if let Some(p) = panel_state(
                prefab,
                &it.components,
                it.disconnected_wires.clone(),
                it.connections.len(),
            ) {
                world.entity_mut(entity).insert(p);
            }
        }
    }
    world.insert_resource(library);
    world.insert_resource(WiringSettings::default());
    world.insert_resource(WiringEvents::default());
    world.insert_resource(ReleaseGuard::default());
    circuit_box::build(world, records, prefabs);
}

/// Registers the panel and held-wire updates.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(held::update.in_set(TickSet::SpawnQueue));
}

/// Inventory hooks (`wiring.md` §7.1): equipping a wire makes it drop on
/// connect, clears it and activates it; unequipping or dropping clears it
/// and deactivates it. Called for every flushed inventory event.
pub(crate) fn inventory_events(world: &mut World, events: &[super::inventory::InventoryEvent]) {
    use super::inventory::InventoryEvent as Ev;
    if !world.contains_resource::<ReleaseGuard>() {
        return;
    }
    for ev in events {
        let (item, equip) = match *ev {
            Ev::Equipped { item, .. } => (item, true),
            Ev::Unequipped { item, .. } | Ev::Dropped { item, .. } => (item, false),
            _ => continue,
        };
        if world.resource::<ReleaseGuard>().0.contains(&item) {
            continue;
        }
        let Some(e) = world.resource::<EntityIndex>().get(item) else {
            continue;
        };
        if world.get::<WireState>(e).is_none() {
            continue;
        }
        rules::clear(world, item);
        if let Some(mut w) = world.get_mut::<WireState>(e) {
            if equip {
                w.drop_on_connect = true;
            }
            w.active = equip;
        }
    }
}

/// The item and the index (panel order) of a connection.
pub(crate) fn connection_item(world: &World, c: ConnId) -> Option<(EntityId, usize)> {
    let net = world.resource::<PowerNet>();
    let conn = net.connections().get(c.0 as usize)?;
    Some((net.items().get(conn.item)?.id, conn.index))
}

/// The entity of a game id.
pub(crate) fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.resource::<EntityIndex>().get(id)
}

/// Selecting a connection panel (`interaction.md` §6.3 hook).
pub(crate) fn select_panel(world: &mut World, character: Entity, item: Entity) -> bool {
    panel::select(world, character, item)
}

/// Use with a held wire (`interaction.md` §10.2 hook); false for items
/// without a wire.
pub(crate) fn use_wire(world: &mut World, character: Entity, item: Entity) -> bool {
    world.get::<WireState>(item).is_some() && held::use_wire(world, character, item)
}

/// Secondary use with a held wire.
pub(crate) fn secondary_use_wire(world: &mut World, item: Entity) -> bool {
    world.get::<WireState>(item).is_some() && held::secondary_use_wire(world, item)
}

/// Wiring registration of an item created after loading.
pub(crate) fn register_created(world: &mut World, e: Entity, prefab: usize) {
    circuit_box::register_created(world, e, prefab);
}
