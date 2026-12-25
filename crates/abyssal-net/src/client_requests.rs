// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player's hands do on a client, turned into requests to the server.
//!
//! Rules: `docs/specs/net-client-simulation.md` §2, `docs/specs/net-entity-events.md` §13.
//!
//! The player acts in the client's own simulation, which does harmless things at once. What is
//! different from the server's last word afterwards is what the player has asked for. For a second
//! after a change the server's word for the same thing waits: it is older than the change.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_sim::sim::net::NetAction;
use abyssal_sim::{EntityId, Simulation};

use crate::bitstream::BitWriter;
use crate::bridge::circuit_box::wishes;
use crate::bridge::components::{
    CORRECTION_DELAY, ComponentRequest, action_request, component_parts, component_request,
    holds_back, request_against, request_differs, settable,
};
use crate::event_dispatch::{Layout, Layouts};
use crate::event_queue::ClientEvents;
use crate::item_events::{ComponentKind, ComponentState, InventorySlots, ItemLayout, SlotItems};
use crate::map_events::{HullEvent, SECTIONS_PER_EVENT, paint_event};
use crate::orders::NetOrder;
use crate::property_change::{PropertyChange, is_meant};
use crate::replication::EntityEvent;

/// Seconds between two requests about the same component.
const COMPONENT_INTERVAL: f64 = 0.1;
/// Seconds between two messages about painted walls.
const STAIN_INTERVAL: f64 = 0.5;
/// The wire numbers of the events a client sends.
mod number {
    pub const ITEM_COMPONENT: i32 = 0;
    pub const ITEM_SLOTS: i32 = 1;
    pub const ITEM_TREATMENT: i32 = 2;
    pub const ITEM_PROPERTY: i32 = 3;
    pub const CHARACTER_SLOTS: i32 = 0;
    pub const CHARACTER_GIVE_IN: i32 = 2;
    pub const CHARACTER_CPR: i32 = 3;
    pub const CHARACTER_TALENTS: i32 = 11;
    pub const CHARACTER_RESET_TALENTS: i32 = 18;
    pub const HULL_DECAL: i32 = 1;
}
/// "No limb" on the wire.
const NO_LIMB: u8 = 255;

/// What a request is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ask {
    /// The contents of an inventory shall be as they are here: owner, component.
    Slots(u16, usize),
    /// The settings of a component shall be as they are here: item, component.
    Component(u16, usize),
    /// The paint on a sector of a room's wall shall be as it is here: room, sector.
    Paint(u16, usize),
    /// A decal of a room shall be as faded as here: room, place in the list.
    Decal(u16, usize),
    /// Something done once: the entity and the body.
    Once(u16, Arc<[u8]>),
}

/// What the player says: it travels with the chat.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// A line.
    Line {
        /// The words.
        text: String,
        /// Over the radio.
        radio: bool,
    },
    /// An order.
    Order(NetOrder),
}

type Slots = Vec<Vec<EntityId>>;

/// Notices what the player does.
#[derive(Debug, Default)]
pub struct Requests {
    /// The contents the server knows of: owner, component.
    slots: HashMap<(u16, usize), Slots>,
    /// What the server has, or was asked for last: item, component.
    known: HashMap<(u16, usize), ComponentRequest>,
    asked_at: HashMap<(u16, usize), f64>,
    /// Walls the player has painted or cleaned since the last message about them.
    stains: HashSet<Ask>,
    next_stains: f64,
    /// When the player last changed the inventory or the component.
    changed: HashMap<(u16, usize), f64>,
    /// What the player has said.
    pub said: Vec<Said>,
    /// The server's word that waits.
    held: HashMap<(u16, usize), ComponentState>,
}

impl Requests {
    /// Whether the server's word for this has to wait.
    #[must_use]
    pub fn holds(&self, id: u16, component: usize, now: f64) -> bool {
        self.changed
            .get(&(id, component))
            .is_some_and(|at| now - at < CORRECTION_DELAY)
    }

    /// The server tells the state of a component. Returns false if it has to wait.
    pub fn told(
        &mut self,
        item: u16,
        index: usize,
        kind: &ComponentKind,
        state: &ComponentState,
        now: f64,
    ) -> bool {
        if holds_back(kind) && self.holds(item, index, now) {
            self.held.insert((item, index), state.clone());
            return false;
        }
        if let Some(request) = settable(state.clone()) {
            self.known.insert((item, index), request);
        }
        true
    }

    /// The server's words whose time has come.
    pub fn released(&mut self, now: f64) -> Vec<(u16, usize, ComponentState)> {
        let due: Vec<(u16, usize)> = self
            .held
            .keys()
            .copied()
            .filter(|&(item, index)| !self.holds(item, index, now))
            .collect();
        due.into_iter()
            .filter_map(|key| {
                let state = self.held.remove(&key)?;
                if let Some(request) = settable(state.clone()) {
                    self.known.insert(key, request);
                }
                Some((key.0, key.1, state))
            })
            .collect()
    }

    /// The server's contents of these inventories are in place.
    pub fn filled(&mut self, sim: &Simulation, inventories: &[(u16, usize)]) {
        for &(owner, component) in inventories {
            if let Some(inventory) = sim.net_inventory(EntityId(owner), component) {
                self.slots
                    .insert((owner, component), sim.net_slots(inventory));
            }
        }
    }

    /// Forgets an entity that is gone.
    pub fn forget(&mut self, id: u16) {
        self.slots.retain(|k, _| k.0 != id);
        self.known.retain(|k, _| k.0 != id);
        self.asked_at.retain(|k, _| k.0 != id);
        self.changed.retain(|k, _| k.0 != id);
        self.held.retain(|k, _| k.0 != id);
    }

    /// Takes what travels as a chat message; gives everything else back.
    pub fn hear(&mut self, sim: &Simulation, action: NetAction) -> Option<NetAction> {
        match action {
            NetAction::Say { text, radio } => self.said.push(Said::Line { text, radio }),
            NetAction::Order {
                recipient,
                order,
                is_new,
            } => {
                let order = NetOrder::of(&order, recipient, is_new, &sim.order_prefabs());
                self.said.push(Said::Order(order));
            }
            other => return Some(other),
        }
        None
    }

    /// The channel of a radio goes to the server by its name: it is not to go again with all that
    /// the radio is set to.
    fn named(&mut self, sim: &Simulation, action: &NetAction) {
        if let NetAction::Property {
            item,
            component: Some(component),
            property: "Channel",
        } = action
            && let Some(ComponentRequest::WifiComponent(known)) =
                self.known.get_mut(&(item.0, *component))
            && let Some(ComponentRequest::WifiComponent(now)) =
                component_request(sim, *item, *component, &ComponentKind::WifiComponent)
        {
            known.channel = now.channel;
        }
    }

    /// Finds what the player of `own` has done since the last call and queues it. `input` is the
    /// number of the newest input.
    pub fn collect(
        &mut self,
        sim: &mut Simulation,
        layouts: &Layouts,
        own: EntityId,
        input: u16,
        now: f64,
        events: &mut ClientEvents<Ask>,
    ) {
        for action in sim.take_net_actions() {
            let action = match self.hear(sim, action) {
                Some(other) => other,
                None => continue,
            };
            if let NetAction::Stained {
                hull,
                sections,
                decals,
            } = action
            {
                let sectors = sections
                    .iter()
                    .map(|s| Ask::Paint(hull.0, s / SECTIONS_PER_EVENT));
                self.stains.extend(sectors);
                self.stains
                    .extend(decals.iter().map(|&d| Ask::Decal(hull.0, d)));
                continue;
            }
            if let NetAction::CircuitBox {
                item,
                component,
                request,
            } = &action
            {
                let Some(Layout::Item(layout)) = layouts.get(item.0) else {
                    continue;
                };
                for wish in wishes(sim, own, request) {
                    let wish = ComponentRequest::CircuitBox(wish);
                    if let Some(body) = component_body(sim, layout, *item, *component, &wish) {
                        events.create(Ask::Once(item.0, Arc::from(body)), input, now);
                    }
                }
                continue;
            }
            self.named(sim, &action);
            if let Some((entity, body)) = once(sim, layouts, own, &action) {
                events.create(Ask::Once(entity, Arc::from(body)), input, now);
            }
        }
        if now >= self.next_stains && !self.stains.is_empty() {
            self.next_stains = now + STAIN_INTERVAL;
            for ask in std::mem::take(&mut self.stains) {
                events.create(ask, input, now);
            }
        }
        let (inventories, items) = within_reach(sim, own);
        for (owner, component) in inventories {
            let key = (owner.0, component);
            let Some(inventory) = sim.net_inventory(owner, component) else {
                continue;
            };
            let is = sim.net_slots(inventory);
            match self.slots.get_mut(&key) {
                Some(known) if *known != is => {
                    *known = is;
                    self.changed.insert(key, now);
                    events.create(Ask::Slots(key.0, key.1), input, now);
                }
                Some(_) => {}
                // Seen for the first time: this is what the server has.
                None => {
                    self.slots.insert(key, is);
                }
            }
        }
        for item in items {
            let Some(Layout::Item(layout)) = layouts.get(item.0) else {
                continue;
            };
            for (index, kind) in layout.components.iter().enumerate() {
                let Some(wanted) = component_request(sim, item, index, kind) else {
                    continue;
                };
                let key = (item.0, index);
                let Some(known) = self.known.get(&key) else {
                    self.known.insert(key, wanted);
                    continue;
                };
                if !request_differs(known, &wanted) {
                    continue;
                }
                self.changed.insert(key, now);
                let last = self.asked_at.get(&key);
                if last.is_none_or(|at| now - at >= COMPONENT_INTERVAL) {
                    self.asked_at.insert(key, now);
                    events.create(Ask::Component(key.0, key.1), input, now);
                }
            }
        }
    }

    /// The body of a request, as things are now.
    pub fn body(&mut self, sim: &Simulation, layouts: &Layouts, ask: &Ask) -> Option<EntityEvent> {
        let (entity_id, body) = match ask {
            Ask::Once(id, body) => (*id, body.to_vec()),
            Ask::Paint(hull, sector) => {
                let Some(Layout::Hull(count)) = layouts.get(*hull) else {
                    return None;
                };
                let event = paint_event(sim, *hull, *sector, *count)?;
                let mut w = BitWriter::new();
                event.write(*count, &mut w).ok()?;
                (*hull, w.finish())
            }
            Ask::Decal(hull, index) => {
                let decals = sim.net_decals(EntityId(*hull));
                let mut w = BitWriter::new();
                w.write_ranged_i32(number::HULL_DECAL, 0, HullEvent::LAST_KIND);
                w.write_byte(u8::try_from(*index).ok()?);
                w.write_ranged_f32(decals.get(*index)?.alpha, 0.0, 1.0, 8);
                (*hull, w.finish())
            }
            Ask::Slots(owner, component) => {
                let slots = self.slots.get(&(*owner, *component))?;
                (*owner, slots_body(layouts, *owner, *component, slots)?)
            }
            Ask::Component(item, index) => {
                let Some(Layout::Item(layout)) = layouts.get(*item) else {
                    return None;
                };
                let kind = layout.components.get(*index)?;
                let id = EntityId(*item);
                let wanted = component_request(sim, id, *index, kind)?;
                let request = match self.known.get(&(*item, *index)) {
                    Some(known) => request_against(known, wanted.clone()),
                    None => wanted.clone(),
                };
                self.known.insert((*item, *index), wanted);
                (*item, component_body(sim, layout, id, *index, &request)?)
            }
        };
        Some(EntityEvent {
            entity_id,
            type_hash: 0,
            body,
        })
    }
}

/// The inventories and the items the player's hands are in: the own ones, and what is selected.
fn within_reach(sim: &Simulation, own: EntityId) -> (Vec<(EntityId, usize)>, Vec<EntityId>) {
    let state = sim.character_net_state(own);
    let mut items: Vec<EntityId> = state
        .iter()
        .flat_map(|s| [s.selected_item, s.secondary_item])
        .flatten()
        .collect();
    let mut people = vec![own];
    people.extend(state.and_then(|s| s.selected_character));
    let mut inventories: Vec<(EntityId, usize)> = Vec::new();
    for person in people {
        inventories.push((person, 0));
        if let Some(inventory) = sim.net_inventory(person, 0) {
            items.extend(sim.net_slots(inventory).into_iter().flatten());
        }
    }
    // What lies in a carried or open container is within reach too, and what is in that.
    let mut k = 0;
    while k < items.len() {
        let item = items[k];
        k += 1;
        for component in sim.net_containers(item) {
            inventories.push((item, component));
            let inside = sim
                .net_inventory(item, component)
                .map(|i| sim.net_slots(i))
                .unwrap_or_default();
            for inner in inside.into_iter().flatten() {
                if !items.contains(&inner) {
                    items.push(inner);
                }
            }
        }
    }
    items.sort_unstable();
    items.dedup();
    inventories.sort_unstable();
    inventories.dedup();
    (inventories, items)
}

fn slots_body(
    layouts: &Layouts,
    owner: u16,
    component: usize,
    slots: &[Vec<EntityId>],
) -> Option<Vec<u8>> {
    let mut w = BitWriter::new();
    match layouts.get(owner)? {
        Layout::Item(layout) => {
            w.write_ranged_i32(number::ITEM_SLOTS, 0, crate::item_events::LAST_EVENT_TYPE);
            layout.write_component(component, &mut w).ok()?;
        }
        Layout::Character(_) => w.write_ranged_i32(
            number::CHARACTER_SLOTS,
            0,
            crate::character_events::LAST_EVENT_TYPE,
        ),
        _ => return None,
    }
    let slots = InventorySlots {
        start: 0,
        slots: slots
            .iter()
            .map(|s| SlotItems(s.iter().map(|i| i.0).collect()))
            .collect(),
    };
    slots.write(&mut w).ok()?;
    Some(w.finish())
}

fn component_body(
    sim: &Simulation,
    layout: &ItemLayout,
    item: EntityId,
    index: usize,
    request: &ComponentRequest,
) -> Option<Vec<u8>> {
    let kind = layout.components.get(index)?;
    let parts = i32::try_from(component_parts(sim, item, kind)).unwrap_or(1);
    let mut w = BitWriter::new();
    w.write_ranged_i32(
        number::ITEM_COMPONENT,
        0,
        crate::item_events::LAST_EVENT_TYPE,
    );
    layout.write_component(index, &mut w).ok()?;
    match request.write(kind, parts, &mut w) {
        Ok(()) => Some(w.finish()),
        Err(e) => {
            tracing::warn!("a request for {} cannot be written: {e}", item.0);
            None
        }
    }
}

/// The request for something the player has done once: the entity it is about and the body.
fn once(
    sim: &Simulation,
    layouts: &Layouts,
    own: EntityId,
    action: &NetAction,
) -> Option<(u16, Vec<u8>)> {
    let mut w = BitWriter::new();
    let mut character = |kind: i32| {
        w.write_ranged_i32(kind, 0, crate::character_events::LAST_EVENT_TYPE);
    };
    match action {
        NetAction::Treatment { item, target, limb } => {
            w.write_ranged_i32(
                number::ITEM_TREATMENT,
                0,
                crate::item_events::LAST_EVENT_TYPE,
            );
            w.write_u16(target.0);
            w.write_byte(limb.and_then(|l| u8::try_from(l).ok()).unwrap_or(NO_LIMB));
            Some((item.0, w.finish()))
        }
        NetAction::Property {
            item,
            component,
            property,
        } => {
            let Some(Layout::Item(layout)) = layouts.get(item.0) else {
                return None;
            };
            let place = sim.net_property_place(*item, *component, property)?;
            if !is_meant(layout, place, true) {
                tracing::debug!("{property} of {} would mean another component", item.0);
                return None;
            }
            let value = sim.net_property(*item, place)?;
            w.write_ranged_i32(
                number::ITEM_PROPERTY,
                0,
                crate::item_events::LAST_EVENT_TYPE,
            );
            let change = PropertyChange::Known { place, value };
            change.write_wish(layout, &mut w).ok()?;
            Some((item.0, w.finish()))
        }
        NetAction::Cpr { character: who, on } if *who == own => {
            character(number::CHARACTER_CPR);
            w.write_bool(*on);
            Some((own.0, w.finish()))
        }
        NetAction::Talents {
            character: who,
            talents,
        } => {
            character(number::CHARACTER_TALENTS);
            w.write_u16(u16::try_from(talents.len()).ok()?);
            for talent in talents {
                w.write_u32(identifier_hash(talent));
            }
            Some((who.0, w.finish()))
        }
        NetAction::ResetTalents { character: who } => {
            character(number::CHARACTER_RESET_TALENTS);
            Some((who.0, w.finish()))
        }
        NetAction::GiveIn { character: who } if *who == own => {
            character(number::CHARACTER_GIVE_IN);
            Some((own.0, w.finish()))
        }
        _ => {
            let (item, index, request) = action_request(sim, action)?;
            let Some(Layout::Item(layout)) = layouts.get(item.0) else {
                return None;
            };
            Some((item.0, component_body(sim, layout, item, index, &request)?))
        }
    }
}
