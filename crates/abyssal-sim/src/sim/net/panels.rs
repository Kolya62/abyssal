// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Panels and wires as the network reads them, as a server tells them, and as a client asks for
//! them to be changed.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Item components"),
//! `docs/specs/net-entity-events.md` §13.

use bevy_ecs::prelude::{Entity, Resource, World};

use super::deeds::What;
use super::machines::{character, entity, entity_of};
use crate::EntityId;
use crate::sim::ai::items;
use crate::sim::effects::{Target, Value, props};
use crate::sim::interaction::{Interactor, ItemInteract, reach};
use crate::sim::inventory::Inventories;
use crate::sim::items::RuntimePrefabs;
use crate::sim::power::{ConnId, PowerNet};
use crate::sim::signals::logic::{self, Logic, LogicParts};
use crate::sim::signals::panels::ElementKind;
use crate::sim::signals::{Signal, interface_effects};
use crate::sim::wiring::{self, WireState, WiringEvent, WiringEvents};
use crate::sim::{
    Character, EntityOrder, GameId, ItemRef, Simulation, SubIndex, item_bodies, weapons,
};

/// Matches original behaviour: a wire has at most so many nodes.
const MOST_NODES: usize = 255;

/// The wires of a connection panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PanelWires {
    /// Per connection, in the order of the panel.
    pub connections: Vec<Vec<EntityId>>,
    /// Those that hang loose from it.
    pub hanging: Vec<EntityId>,
}

/// Wires whose new place a server told before it told that they left the old one.
#[derive(Resource, Debug, Default)]
struct LateWires(Vec<(EntityId, EntityId, usize)>);

/// A change of one element of a custom interface.
#[derive(Debug, Clone, PartialEq)]
pub enum ElementChange {
    /// The text of a field.
    Text(String),
    /// A tick box.
    TickBox(bool),
    /// Its button is pressed, by this character.
    Press(Option<EntityId>),
}

fn logic(world: &World, e: Entity, component: usize) -> Option<&Logic> {
    let slot = { world.get::<LogicParts>(e)?.0.iter() }.find(|s| s.component == component)?;
    Some(&slot.kind)
}

impl Simulation {
    /// The signal component `component` of an item.
    #[must_use]
    pub fn net_logic(&self, item: Entity, component: usize) -> Option<&Logic> {
        logic(self.world(), item, component)
    }

    /// Changes a signal component.
    pub fn net_change_logic<R>(
        &mut self,
        item: EntityId,
        component: usize,
        change: impl FnOnce(&mut Logic) -> R,
    ) -> Option<R> {
        let world = self.world_mut();
        let e = entity(world, item)?;
        let mut parts = world.get_mut::<LogicParts>(e)?;
        let slot = parts.0.iter_mut().find(|s| s.component == component)?;
        Some(change(&mut slot.kind))
    }

    /// Runs what a panel component sends, as if its button had been pressed or a line typed.
    fn send_from(
        &mut self,
        item: EntityId,
        component: usize,
        act: impl FnOnce(&mut Logic) -> Option<logic::Outs>,
    ) -> bool {
        let Some(outs) = self.net_change_logic(item, component, act).flatten() else {
            return false;
        };
        let world = self.world_mut();
        if let Some(index) = world.resource::<PowerNet>().item_index(item) {
            logic::send_outs(world, index, outs);
        }
        true
    }

    /// Somebody entered a line on a terminal: it is shown and sent.
    pub fn net_enter_text(&mut self, item: EntityId, component: usize, text: &str) -> bool {
        self.send_from(item, component, |k| match k {
            Logic::Terminal(t) => Some(t.enter(text)),
            _ => None,
        })
    }

    /// Whether players may type on a terminal.
    #[must_use]
    pub fn net_terminal_readonly(&self, item: Entity, component: usize) -> bool {
        match self.net_logic(item, component) {
            Some(Logic::Terminal(t)) => t.readonly,
            _ => true,
        }
    }

    /// A button of a button terminal is pressed. `anyway`: whether it is active is not asked.
    /// Returns whether it sent its signal.
    pub fn net_press_terminal(
        &mut self,
        item: EntityId,
        component: usize,
        button: usize,
        user: Option<EntityId>,
        anyway: bool,
    ) -> bool {
        let sender = entity_of(self.world(), user);
        let sent = self.send_from(item, component, |k| match k {
            Logic::ButtonTerminal(t) if anyway || t.activated() => {
                let signal = t.signals.get(button)?.clone();
                Some(vec![logic::Out {
                    connection: format!("signal_out{}", button + 1).into(),
                    signal: Signal::from_sender(signal, sender),
                }])
            }
            _ => None,
        });
        if let Some(e) = entity(self.world(), item).filter(|_| sent) {
            crate::sim::feats::terminal_pressed(self.world_mut(), e, sender);
        }
        sent
    }

    /// Changes one element of a custom interface as a player would.
    pub fn net_change_element(
        &mut self,
        item: EntityId,
        component: usize,
        element: usize,
        change: &ElementChange,
    ) {
        let world = self.world();
        let Some(e) = entity(world, item) else {
            return;
        };
        let Some(Logic::CustomInterface(ui)) = logic(world, e, component) else {
            return;
        };
        let Some(el) = ui.elements.get(element) else {
            return;
        };
        let continuous = el.continuous;
        let value = match change {
            ElementChange::Press(user) => {
                let sender = character(world, *user);
                let pressed = self.send_from(item, component, |k| match k {
                    Logic::CustomInterface(c) => Some(c.press(element, sender)),
                    _ => None,
                });
                if pressed {
                    interface_effects::pressed(self.world_mut(), e, element);
                }
                return;
            }
            ElementChange::TickBox(on) => {
                if el.state == *on || el.kind != ElementKind::TickBox {
                    return;
                }
                (if *on { "True" } else { "False" }).to_owned()
            }
            ElementChange::Text(text) => {
                let field = matches!(el.kind, ElementKind::TextBox | ElementKind::NumberInput);
                if el.signal == *text || !field {
                    return;
                }
                text.clone()
            }
        };
        let property = el.property.clone();
        self.net_change_logic(item, component, |k| {
            if let Logic::CustomInterface(c) = k {
                match change {
                    ElementChange::TickBox(on) => c.set_tick_box(element, *on),
                    _ => c.elements[element].signal.clone_from(&value),
                }
            }
        });
        let writes = !matches!(change, ElementChange::TickBox(_)) || !continuous;
        if let Some(name) = property.filter(|_| writes) {
            write_property(self.world_mut(), e, &name, &value);
        }
    }

    /// Whether a character may use the elements of a custom interface at all.
    #[must_use]
    pub fn net_interface_enabled(&self, item: Entity, component: usize) -> bool {
        match self.net_logic(item, component) {
            Some(Logic::CustomInterface(c)) => c.enabled,
            _ => false,
        }
    }

    /// Whether a character has an item in an inventory of its own and in use.
    #[must_use]
    pub fn net_carries(&self, who: EntityId, item: EntityId) -> bool {
        let store = self.world().get_resource::<Inventories>();
        let inventory = store.and_then(|s| s.get(s.parent(item)?));
        inventory.and_then(|i| i.owner_character()) == Some(who)
    }

    /// Whether a character carries what a component of an item asks for.
    #[must_use]
    pub fn net_has_tools(&self, who: EntityId, item: EntityId, component: usize) -> bool {
        let world = self.world();
        let (Some(c), Some(e)) = (entity(world, who), entity(world, item)) else {
            return false;
        };
        reach::has_required_items(world, c, e, component).0
    }

    /// The wires of a connection panel.
    #[must_use]
    pub fn net_panel(&self, item: EntityId) -> Option<PanelWires> {
        let world = self.world();
        let panel = world.get::<wiring::PanelState>(entity(world, item)?)?;
        let net = world.get_resource::<PowerNet>()?;
        let connections = match net.item_index(item) {
            Some(i) => { net.items()[i].connections.iter() }
                .map(|&c| net.connection_wire_ids(c))
                .collect(),
            None => Vec::new(),
        };
        Some(PanelWires {
            connections,
            hanging: panel.hanging.clone(),
        })
    }

    /// The wires of a connection panel are these now.
    pub fn told_panel(&mut self, item: EntityId, user: Option<EntityId>, wires: &PanelWires) {
        let own = self.controlled();
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let Some(before) = self.net_panel(item) else {
            return;
        };
        let world = self.world_mut();
        let who = character(world, user);
        let quiet = own.is_some()
            && world.get::<wiring::PanelState>(e).and_then(|p| p.user)
                == own.and_then(|o| entity(world, o));
        if let Some(mut p) = world.get_mut::<wiring::PanelState>(e) {
            p.user = who;
        }
        if !quiet {
            // The player's own work was heard already.
            world
                .get_resource_or_insert_with(WiringEvents::default)
                .0
                .push(WiringEvent::Rewired { item });
        }
        if before == *wires {
            return;
        }
        for (i, old) in before.connections.iter().enumerate() {
            let new = wires.connections.get(i);
            for &wire in old {
                if new.is_none_or(|n| !n.contains(&wire)) {
                    self.take_off(wire, item, i);
                }
            }
        }
        for (i, new) in wires.connections.iter().enumerate() {
            let old = before.connections.get(i);
            for &wire in new {
                if old.is_none_or(|o| !o.contains(&wire)) {
                    self.put_on_or_wait(wire, item, i);
                }
            }
        }
        self.connect_late();
        let world = self.world_mut();
        let known: Vec<EntityId> = { wires.hanging.iter().copied() }
            .filter(|&w| is_wire(world, w))
            .collect();
        if let Some(mut p) = world.get_mut::<wiring::PanelState>(e) {
            p.hanging = known;
        }
        let gone: Vec<EntityId> = { before.connections.iter().flatten() }
            .chain(&before.hanging)
            .copied()
            .collect();
        self.drop_loose(&gone, item);
    }

    /// The connection `index` of an item.
    fn connection(&self, item: EntityId, index: usize) -> Option<ConnId> {
        self.power().connection_id(item, index)
    }

    /// Takes a wire off one connection.
    fn take_off(&mut self, wire: EntityId, item: EntityId, index: usize) {
        let conn = self.connection(item, index);
        let ends = self.power().wire_ends(wire);
        let end = ends.and_then(|e| e.iter().position(|c| c.is_some() && *c == conn));
        if let Some(end) = end {
            let mut net = self.world_mut().resource_mut::<PowerNet>();
            if let Err(err) = net.disconnect_wire(wire, end) {
                tracing::debug!("wire {}: {err}", wire.0);
            }
        }
    }

    /// Puts a wire on a connection as soon as it has a free end.
    fn put_on_or_wait(&mut self, wire: EntityId, item: EntityId, index: usize) {
        if !is_wire(self.world(), wire) {
            return;
        }
        if !self.connect_wire_to(wire, item, index, false) {
            let mut late = self
                .world_mut()
                .get_resource_or_insert_with(LateWires::default);
            late.0.retain(|(w, ..)| *w != wire);
            late.0.push((wire, item, index));
        }
    }

    fn connect_late(&mut self) {
        let late = self.world_mut().get_resource_mut::<LateWires>();
        let late = late.map(|mut l| std::mem::take(&mut l.0));
        for (wire, item, index) in late.unwrap_or_default() {
            self.put_on_or_wait(wire, item, index);
        }
    }

    /// Wires that neither anybody holds nor anything is connected to fall to the floor at `near`.
    fn drop_loose(&mut self, wires: &[EntityId], near: EntityId) {
        for &wire in wires {
            let world = self.world();
            let ends = self.power().wire_ends(wire).unwrap_or_default();
            let held = world
                .get_resource::<Inventories>()
                .is_some_and(|s| s.parent(wire).is_some());
            if held || ends.iter().any(Option::is_some) || hangs(world, wire) {
                continue;
            }
            self.clear_wire(wire);
            let world = self.world_mut();
            let at = entity(world, near).and_then(|e| items::world_pos(world, e));
            let sub = entity(world, wire).and_then(|e| world.get::<SubIndex>(e).map(|s| s.0));
            let at = at.map(|p| {
                let o = sub.map_or([0.0; 2], |s| weapons::sub_origin(world, s));
                [p[0] - o[0], p[1] - o[1]]
            });
            item_bodies::ensure_body(world, wire, at, 0.0);
        }
    }

    /// Whether a client may change the wires of a panel at all.
    #[must_use]
    pub fn net_rewiring_allowed(&self, item: EntityId) -> bool {
        let world = self.world();
        wiring::rewiring_allowed(world, item) && !wiring::panel_locked(world, item)
    }

    /// The success roll of somebody who changes wires; a failure hurts them.
    pub fn net_wiring_roll(&mut self, who: EntityId, item: EntityId) -> bool {
        let world = self.world_mut();
        match entity(world, who) {
            Some(c) => wiring::shock_roll(world, c, item),
            None => false,
        }
    }

    /// Changes the wires of a panel to what a client asks for. Locked wires stay.
    pub fn net_rewire(&mut self, who: EntityId, item: EntityId, wanted: &PanelWires) {
        let Some(before) = self.net_panel(item) else {
            return;
        };
        let count = before.connections.len();
        let asked = |i: usize| wanted.connections.get(i).map_or(&[][..], Vec::as_slice);
        for (i, old) in before.connections.iter().enumerate() {
            for &wire in old {
                if asked(i).contains(&wire) {
                    continue;
                }
                let world = self.world();
                if wiring::wire_locked(world, wire) || wiring::wire_disabled(world, wire) {
                    tracing::warn!(
                        "client of character {}: tried to take the locked wire {} off item {}",
                        who.0,
                        wire.0,
                        item.0
                    );
                    continue;
                }
                self.disconnect_wire_from(wire, item);
                // Only moved within the panel is no harm done.
                if !wanted.connections.iter().any(|c| c.contains(&wire)) {
                    self.note_deed(who, What::Unwired(wire));
                }
                let held = { self.world().get_resource::<Inventories>() }
                    .is_some_and(|s| s.parent(wire).is_some());
                let free = !{ self.power().wire_ends(wire).unwrap_or_default() }
                    .iter()
                    .any(Option::is_some);
                if held && free {
                    // Held and connected to nothing: it cannot have nodes.
                    self.clear_wire(wire);
                } else if !held
                    && let Some(mut p) = self.panel_mut(item)
                    && !p.hanging.contains(&wire)
                {
                    p.hanging.push(wire);
                }
            }
        }
        for i in 0..count {
            for &wire in asked(i) {
                let there = self
                    .connection(item, i)
                    .is_some_and(|c| self.power().connection_wire_ids(c).contains(&wire));
                if !there && is_wire(self.world(), wire) {
                    self.connect_wire_to(wire, item, i, true);
                }
            }
        }
        // What the client let go of falls.
        let hanging = self.net_panel(item).map(|p| p.hanging).unwrap_or_default();
        let dropped: Vec<EntityId> = hanging
            .into_iter()
            .filter(|w| !wanted.hanging.contains(w))
            .filter(|&w| {
                !{ self.power().wire_ends(w).unwrap_or_default() }
                    .iter()
                    .any(Option::is_some)
            })
            .collect();
        if let Some(mut p) = self.panel_mut(item) {
            p.hanging.retain(|w| !dropped.contains(w));
        }
        self.drop_loose(&dropped, who);
    }

    fn panel_mut(
        &mut self,
        item: EntityId,
    ) -> Option<bevy_ecs::world::Mut<'_, wiring::PanelState>> {
        let world = self.world_mut();
        let e = entity(world, item)?;
        world.get_mut::<wiring::PanelState>(e)
    }

    /// The nodes `first`… of a wire are these, and the last of them is its last.
    pub fn told_nodes(&mut self, wire: EntityId, first: usize, nodes: &[[f32; 2]]) {
        let world = self.world_mut();
        let Some(e) = entity(world, wire) else {
            return;
        };
        let Some(mut w) = world.get_mut::<WireState>(e) else {
            return;
        };
        w.nodes.resize(first.min(MOST_NODES), [0.0; 2]);
        w.nodes.extend_from_slice(nodes);
        w.nodes.truncate(MOST_NODES);
        if w.nodes.iter().flatten().any(|v| !v.is_finite()) {
            w.nodes.clear();
        }
        wiring::refresh_active(world, wire);
    }

    /// A client's wire has so many nodes now, and this is the last one.
    pub fn net_set_nodes(&mut self, wire: EntityId, count: usize, last: [f32; 2]) {
        let world = self.world_mut();
        let Some(mut w) = entity(world, wire).and_then(|e| world.get_mut::<WireState>(e)) else {
            return;
        };
        if !last.iter().all(|v| v.is_finite()) || count > MOST_NODES {
            return;
        }
        w.nodes.truncate(count);
        if count > w.nodes.len() {
            w.nodes.push(last);
        } else if let Some(end) = w.nodes.last_mut() {
            *end = last;
        }
    }

    /// Whether an item's controller has another user than `who`, who has the item selected.
    #[must_use]
    pub fn net_operated_by_other(&self, item: Entity, who: Option<EntityId>) -> bool {
        let world = self.world();
        let who = who.and_then(|w| entity(world, w));
        world.get::<ItemInteract>(item).is_some_and(|i| {
            i.controllers.iter().filter_map(|c| c.user).any(|u| {
                Some(u) != who
                    && world.get::<Character>(u).is_some_and(|c| !c.removed)
                    && world
                        .get::<Interactor>(u)
                        .is_some_and(|s| s.is_selected(item))
            })
        })
    }
}

fn is_wire(world: &World, id: EntityId) -> bool {
    entity(world, id).is_some_and(|e| world.get::<WireState>(e).is_some())
}

/// Some panel has the wire hanging loose.
fn hangs(world: &World, wire: EntityId) -> bool {
    world.get_resource::<EntityOrder>().is_some_and(|o| {
        o.items.iter().any(|&e| {
            world
                .get::<wiring::PanelState>(e)
                .is_some_and(|p| p.hanging.contains(&wire))
        })
    })
}

/// Writes a value to the property of that name wherever the item has it.
fn write_property(world: &mut World, e: Entity, name: &str, value: &str) {
    let name = name.to_ascii_lowercase();
    let count = world
        .get::<ItemRef>(e)
        .and_then(|r| {
            let prefabs = world.get_resource::<RuntimePrefabs>()?;
            Some(prefabs.0.get(r.prefab)?.components.len())
        })
        .unwrap_or(0);
    let parts = (0..count).map(|k| Target::Component(e, k as u16));
    for target in std::iter::once(Target::Item(e)).chain(parts) {
        let Some((ty, _)) = props::read_typed(world, target, &name) else {
            continue;
        };
        let parsed: Option<Value> = props::parse_as(ty, value);
        if let Some(v) = parsed
            && props::write(world, target, &name, v).is_err()
        {
            let id = world.get::<GameId>(e).map_or(0, |g| g.0.0);
            tracing::debug!("item {id}: \"{name}\" cannot be set to \"{value}\"");
        }
    }
}
