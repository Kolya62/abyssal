// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wiring entry points of the simulation: read-only views for the panel
//! interface and the world drawing, the rewiring actions, settings, events
//! and the save records.
//! Rules: `docs/specs/wiring.md` §5–§7, §10.

use super::panel::{self, ReleaseOutcome};
use super::save::{ConnectionSave, PanelSave, WireSave};
use super::{
    PanelState, WireState, WiringEvent, WiringEvents, WiringLibrary, WiringSettings, rules,
};
use crate::EntityId;
use crate::sim::net::{NetAction, actions};
use crate::sim::power::{ConnId, PowerNet};
use crate::sim::{EntityIndex, EntityOrder, GameId, Simulation, SubIndex};

/// One wire as a panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelWireView {
    /// The wire item.
    pub wire: EntityId,
    /// Its prefab index.
    pub prefab: usize,
    /// Wire colour (item sprite colour).
    pub color: [u8; 4],
    /// The far end: (item, connection index), if connected there.
    pub far: Option<(EntityId, usize)>,
    /// Effectively locked (§3.3).
    pub locked: bool,
    /// The wire item is disabled (§3.5).
    pub disabled: bool,
    /// Hidden (never listed).
    pub hidden: bool,
    /// `HiddenInGame`.
    pub hidden_in_game: bool,
    /// May be dragged on this panel (§6.1).
    pub can_drag: bool,
    /// May leave the panel into the inventory (§6.4).
    pub can_take_off: bool,
}

/// A connection as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionView {
    /// Index in panel order.
    pub index: usize,
    /// Name.
    pub name: String,
    /// Display order.
    pub order: i32,
    /// Display name text tag.
    pub tag: Option<String>,
    /// Fallback text tag.
    pub fallback: Option<String>,
    /// Circuit-box pin label override.
    pub label_override: Option<String>,
    /// Output.
    pub output: bool,
    /// Power connection.
    pub power: bool,
    /// Wires in wire-set order.
    pub wires: Vec<PanelWireView>,
    /// Maximum wires.
    pub max_wires: usize,
    /// Maximum player-connectable wires.
    pub max_player_wires: usize,
    /// Power of the grid it is on and its load (debug tooltips).
    pub grid: Option<(f32, f32, f32)>,
}

/// A hanging wire on the panel (§5.7).
pub type HangingView = PanelWireView;

/// What the connection panel interface shows (§5).
#[derive(Debug, Clone, PartialEq)]
pub struct PanelView {
    /// The panel item.
    pub item: EntityId,
    /// Index of the `ConnectionPanel` component.
    pub component: usize,
    /// Effectively locked.
    pub locked: bool,
    /// Rewiring allowed (§3.2).
    pub rewiring_allowed: bool,
    /// Connections in panel order.
    pub connections: Vec<ConnectionView>,
    /// Hanging wires.
    pub hanging: Vec<HangingView>,
    /// The held wire the user offers (§5.5), when not connected here.
    pub held: Option<PanelWireView>,
    /// The held wire, connected here or not.
    pub held_any: Option<EntityId>,
}

/// A wire for the world drawing (`wiring.md` §7.10).
#[derive(Debug, Clone, PartialEq)]
pub struct WireView {
    /// The wire item.
    pub item: EntityId,
    /// Prefab index.
    pub prefab: usize,
    /// Submarine (the item's, else an end's).
    pub sub: Option<usize>,
    /// Sub-local nodes.
    pub nodes: Vec<[f32; 2]>,
    /// Width factor.
    pub width: f32,
    /// Colour.
    pub color: [u8; 4],
    /// Active (held with one end connected).
    pub active: bool,
    /// The next node while held (sub-local).
    pub next_node: Option<[f32; 2]>,
    /// Hidden.
    pub hidden: bool,
    /// `UseSpriteDepth`.
    pub use_sprite_depth: bool,
    /// Current length incl. the stretch to the holder (px).
    pub length: f32,
    /// `MaxLength`.
    pub max_length: f32,
    /// The character holding it.
    pub held_by: Option<EntityId>,
    /// The holder's sub-local position.
    pub holder_position: Option<[f32; 2]>,
    /// Ends: (item, connection index).
    pub ends: [Option<(EntityId, usize)>; 2],
}

impl Simulation {
    fn wire_view_on(
        &self,
        item: EntityId,
        wire: EntityId,
        on: Option<ConnId>,
    ) -> Option<PanelWireView> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(wire)?;
        let w = world.get::<WireState>(e)?;
        let ends = rules::wire_ends(world, wire);
        let far = match on {
            Some(c) if ends[0] == Some(c) => ends[1],
            Some(_) => ends[0],
            None => ends[0].or(ends[1]),
        }
        .and_then(|c| super::connection_item(world, c));
        let index = on.and_then(|c| super::connection_item(world, c).map(|(_, i)| i));
        Some(PanelWireView {
            wire,
            prefab: w.prefab,
            color: w.color,
            far,
            locked: panel::wire_locked(world, wire),
            disabled: panel::wire_disabled(world, wire),
            hidden: w.hidden,
            hidden_in_game: w.hidden_in_game,
            can_drag: panel::can_drag(world, item, wire),
            can_take_off: panel::can_take_off(world, item, wire, index),
        })
    }

    /// The panel interface view of item `item` (`wiring.md` §5); the held
    /// wire is the panel user's.
    pub fn panel_view(&self, item: EntityId) -> Option<PanelView> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        let p = world.get::<PanelState>(e)?;
        let net = world.resource::<PowerNet>();
        let index = net.item_index(item)?;
        let mut connections = Vec::new();
        for (k, &c) in net.items()[index].connections.iter().enumerate() {
            let conn = &net.connections()[c.0 as usize];
            let d = p.connections.get(k);
            let wires = net
                .connection_wire_ids(c)
                .into_iter()
                .filter_map(|w| self.wire_view_on(item, w, Some(c)))
                .collect();
            connections.push(ConnectionView {
                index: k,
                name: conn.name.clone(),
                order: d.map_or(k as i32, |d| d.order),
                tag: d.and_then(|d| d.tag.clone()),
                fallback: d.and_then(|d| d.fallback.clone()),
                label_override: d.and_then(|d| d.label_override.clone()),
                output: conn.is_output,
                power: conn.is_power,
                wires,
                max_wires: conn.max_wires,
                max_player_wires: d.map_or(conn.max_wires, |d| d.max_player_wires),
                grid: net.connection_grid(c),
            });
        }
        let hanging = p
            .hanging
            .iter()
            .filter_map(|&w| self.wire_view_on(item, w, None))
            .collect();
        let held_any = p.user.and_then(|u| panel::held_wire(world, u, item));
        let held = held_any.filter(|&w| {
            !rules::wire_ends(world, w)
                .iter()
                .any(|c| rules::end_item_of(world, *c) == Some(item))
        });
        Some(PanelView {
            item,
            component: p.component,
            locked: p.effectively_locked(),
            rewiring_allowed: panel::rewiring_allowed(world, item),
            connections,
            hanging,
            held: held.and_then(|w| self.wire_view_on(item, w, None)),
            held_any,
        })
    }

    /// The panel item whose user is `character` and which the character has
    /// selected (the connection panel interface is open, §5).
    pub fn panel_in_use(&self, character: EntityId) -> Option<EntityId> {
        let world = self.world();
        let ce = world.resource::<EntityIndex>().get(character)?;
        let st = world.get::<crate::sim::interaction::Interactor>(ce)?;
        [st.selected, st.secondary]
            .into_iter()
            .flatten()
            .find_map(|e| {
                let p = world.get::<PanelState>(e)?;
                (p.user == Some(ce)).then(|| world.get::<GameId>(e).map(|g| g.0))?
            })
    }

    /// Releases a dragged wire on connector `index` of `item`'s panel
    /// (`wiring.md` §6.2).
    pub fn rewire_on_connector(
        &mut self,
        character: EntityId,
        item: EntityId,
        wire: EntityId,
        index: usize,
    ) -> ReleaseOutcome {
        let Some(ce) = self.world().resource::<EntityIndex>().get(character) else {
            return ReleaseOutcome::Unchanged;
        };
        if !self.can_drag_wire(item, wire) {
            return ReleaseOutcome::Unchanged;
        }
        let out = panel::release_on_connector(self.world_mut(), ce, item, wire, index);
        super::held::refresh_active(self.world_mut(), wire);
        self.tell_rewired(item, out);
        out
    }

    /// Releases a dragged wire anywhere else on or off `item`'s panel
    /// (`wiring.md` §6.3).
    pub fn rewire_elsewhere(
        &mut self,
        character: EntityId,
        item: EntityId,
        wire: EntityId,
    ) -> ReleaseOutcome {
        let Some(ce) = self.world().resource::<EntityIndex>().get(character) else {
            return ReleaseOutcome::Unchanged;
        };
        if !self.can_drag_wire(item, wire) {
            return ReleaseOutcome::Unchanged;
        }
        let out = panel::release_elsewhere(self.world_mut(), ce, item, wire);
        super::held::refresh_active(self.world_mut(), wire);
        self.tell_rewired(item, out);
        out
    }

    /// Takes a dragged wire off `item`'s panel into the character's
    /// inventory (`wiring.md` §6.4): the inventory takes it first (or it is
    /// dropped), then the panel's release runs. Refused unless the wire may
    /// leave the panel.
    pub fn rewire_take_off(
        &mut self,
        character: EntityId,
        item: EntityId,
        wire: EntityId,
        connection: Option<usize>,
    ) -> ReleaseOutcome {
        if !self.can_drag_wire(item, wire) || !self.can_take_off_wire(item, wire, connection) {
            return self.rewire_elsewhere(character, item, wire);
        }
        if !self.put_in_character(character, wire, None, Some(character)) {
            self.drop_item(wire, Some(character));
        }
        self.rewire_elsewhere(character, item, wire);
        ReleaseOutcome::Changed
    }

    /// A client tells the server what its player did to a panel.
    fn tell_rewired(&mut self, item: EntityId, out: ReleaseOutcome) {
        if out == ReleaseOutcome::Changed && actions::asks(self.world()) {
            actions::note(self.world_mut(), NetAction::Rewired { item });
        }
    }

    /// May `wire` be dragged on `item`'s panel (§6.1)?
    pub fn can_drag_wire(&self, item: EntityId, wire: EntityId) -> bool {
        panel::can_drag(self.world(), item, wire)
    }

    /// May a dragged wire leave `item`'s panel into the inventory (§6.4)?
    /// `connection` = the connection index it is drawn on.
    pub fn can_take_off_wire(
        &self,
        item: EntityId,
        wire: EntityId,
        connection: Option<usize>,
    ) -> bool {
        panel::can_take_off(self.world(), item, wire, connection)
    }

    /// Connects `wire`'s first free end to connection `index` of `item`
    /// (`wiring.md` §7.2), placing a node at the item when asked.
    pub fn connect_wire_to(
        &mut self,
        wire: EntityId,
        item: EntityId,
        index: usize,
        place_node: bool,
    ) -> bool {
        let Some(c) = self.power().connection_id(item, index) else {
            return false;
        };
        let ok = rules::try_connect(self.world_mut(), wire, c, place_node);
        super::held::refresh_active(self.world_mut(), wire);
        ok
    }

    /// Removes `wire` from `item` (`wiring.md` §7.6).
    pub fn disconnect_wire_from(&mut self, wire: EntityId, item: EntityId) {
        rules::remove_from_item(self.world_mut(), wire, item);
        super::held::refresh_active(self.world_mut(), wire);
    }

    /// Clears a wire (`wiring.md` §7.7).
    pub fn clear_wire(&mut self, wire: EntityId) {
        rules::clear(self.world_mut(), wire);
    }

    /// Sets a panel's `Locked`.
    pub fn set_panel_locked(&mut self, item: EntityId, locked: bool) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        match self.world_mut().get_mut::<PanelState>(e) {
            Some(mut p) => {
                p.locked = locked;
                true
            }
            None => false,
        }
    }

    /// Rewiring settings.
    pub fn wiring_settings(&self) -> WiringSettings {
        self.world()
            .get_resource::<WiringSettings>()
            .copied()
            .unwrap_or_default()
    }

    /// Changes the rewiring settings.
    pub fn set_wiring_settings(&mut self, s: WiringSettings) {
        self.world_mut().insert_resource(s);
    }

    /// Wiring events since the last call.
    pub fn take_wiring_events(&mut self) -> Vec<WiringEvent> {
        self.world_mut()
            .get_resource_mut::<WiringEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// The wire state of a wire item.
    pub fn wire_state(&self, wire: EntityId) -> Option<&WireState> {
        let e = self.world().resource::<EntityIndex>().get(wire)?;
        self.world().get::<WireState>(e)
    }

    /// Ends of a wire: (item, connection index).
    pub fn wire_end_items(&self, wire: EntityId) -> [Option<(EntityId, usize)>; 2] {
        let world = self.world();
        rules::wire_ends(world, wire).map(|c| c.and_then(|c| super::connection_item(world, c)))
    }

    /// Hanging wires of a panel.
    pub fn hanging_wires(&self, item: EntityId) -> Vec<EntityId> {
        let world = self.world();
        world
            .resource::<EntityIndex>()
            .get(item)
            .and_then(|e| world.get::<PanelState>(e))
            .map(|p| p.hanging.clone())
            .unwrap_or_default()
    }

    /// Every wire for the world drawing (item list order).
    pub fn wire_views(&self) -> Vec<WireView> {
        let world = self.world();
        let mut out = Vec::new();
        for e in
            crate::sim::having::having::<WireState>(world, &world.resource::<EntityOrder>().items)
        {
            let Some(w) = world.get::<WireState>(e) else {
                continue;
            };
            let Some(item) = world.get::<GameId>(e).map(|g| g.0) else {
                continue;
            };
            let ends = self.wire_end_items(item);
            let held_by = super::held::wire_holder(world, item);
            let holder_pos = held_by
                .and_then(|h| world.resource::<EntityIndex>().get(h))
                .and_then(|h| super::held::character_local(world, h));
            let length = w.length()
                + match (w.nodes.last(), holder_pos) {
                    (Some(&l), Some((p, _))) => super::nodes::dist(l, p),
                    _ => 0.0,
                };
            let sub = world.get::<SubIndex>(e).map(|s| s.0).or_else(|| {
                ends.iter()
                    .rev()
                    .flatten()
                    .find_map(|(i, _)| world.resource::<EntityIndex>().get(*i))
                    .and_then(|x| world.get::<SubIndex>(x).map(|s| s.0))
            });
            out.push(WireView {
                item,
                prefab: w.prefab,
                sub,
                nodes: w.nodes.clone(),
                width: w.width,
                color: w.color,
                active: w.active,
                next_node: w.next_node,
                hidden: w.hidden,
                use_sprite_depth: w.use_sprite_depth,
                length,
                max_length: w.max_length,
                held_by,
                holder_position: holder_pos.map(|(p, _)| p),
                ends,
            });
        }
        out
    }

    /// The identifier of a wire prefab of the picker list.
    pub fn wire_prefab_identifier(&self, prefab: usize) -> Option<String> {
        self.world()
            .get_resource::<WiringLibrary>()?
            .prefabs
            .get(&prefab)
            .map(|p| p.identifier.clone())
    }

    /// The wire picker list (`wiring.md` §9): prefab indices.
    pub fn wire_prefab_list(&self) -> Vec<usize> {
        self.world()
            .get_resource::<WiringLibrary>()
            .map(|l| l.wire_list.clone())
            .unwrap_or_default()
    }

    /// The wiring save records: every panel and every wire in item order.
    pub fn wiring_save(&self) -> (Vec<PanelSave>, Vec<WireSave>) {
        let world = self.world();
        let net = world.resource::<PowerNet>();
        let mut panels = Vec::new();
        let mut wires = Vec::new();
        for &e in &world.resource::<EntityOrder>().items {
            let Some(item) = world.get::<GameId>(e).map(|g| g.0) else {
                continue;
            };
            if let Some(w) = world.get::<WireState>(e) {
                wires.push(WireSave {
                    item,
                    nodes: w.nodes.clone(),
                    no_auto_lock: w.no_auto_lock,
                    use_sprite_depth: w.use_sprite_depth,
                    width: w.width,
                });
            }
            let Some(p) = world.get::<PanelState>(e) else {
                continue;
            };
            let Some(index) = net.item_index(item) else {
                continue;
            };
            let mut connections = Vec::new();
            for &c in &net.items()[index].connections {
                let conn = &net.connections()[c.0 as usize];
                let mut links: Vec<(EntityId, u8)> = net
                    .connection_wire_ids(c)
                    .into_iter()
                    .filter_map(|w| {
                        let ends = net.wire_ends(w)?;
                        let end = ends.iter().position(|x| *x == Some(c))?;
                        Some((w, end as u8))
                    })
                    .collect();
                links.sort_by_key(|(w, _)| w.0);
                connections.push(ConnectionSave {
                    name: conn.name.clone(),
                    output: conn.is_output,
                    links,
                });
            }
            let own: Vec<ConnId> = net.items()[index].connections.clone();
            let disconnected = p
                .hanging
                .iter()
                .copied()
                .filter(|&w| {
                    net.wire_ends(w)
                        .is_some_and(|ends| !ends.iter().flatten().any(|c| own.contains(c)))
                })
                .collect();
            panels.push(PanelSave {
                item,
                locked: p.locked,
                connections,
                disconnected,
            });
        }
        (panels, wires)
    }
}
