// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the client's equipped-item interfaces read: the items a character
//! has equipped (non-`Any` slots), whether those interfaces may show, and
//! where a handheld item is (its sonar centre and hull).
//!
//! Rules: `docs/specs/character-hud.md` §13.8 (equipped = a non-`Any` slot,
//! gates), `docs/specs/sonar.md` §13.5 (handheld centre and hull),
//! `docs/specs/machine-interfaces.md` §7.1 (centre rule).

use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::World;

use super::inventory::Inventories;
use super::{EntityIndex, Simulation};
use crate::EntityId;

/// The items in the character's non-`Any` slots, each once, in slot order
/// (`character-hud.md` §13.8 "equipped").
pub(crate) fn of(world: &World, character: EntityId) -> Vec<EntityId> {
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let Some(inv) = store
        .character_inventory(character)
        .and_then(|i| store.get(i))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, s) in inv.slots.iter().enumerate() {
        if inv.slot_type(k).is_none_or(|t| t == slot::ANY) {
            continue;
        }
        if let Some(&item) = s.first()
            && !out.contains(&item)
        {
            out.push(item);
        }
    }
    out
}

impl Simulation {
    /// The items in the character's non-`Any` slots, each once, in slot
    /// order (`character-hud.md` §13.8 "equipped").
    pub fn equipped_items(&self, character: EntityId) -> Vec<EntityId> {
        of(self.world(), character)
    }

    /// The interfaces of equipped items may show for this character: alive,
    /// not incapacitated, not stunned (`character-hud.md` §13.8 part 2).
    pub fn equipped_huds_allowed(&self, character: EntityId) -> bool {
        let world = self.world();
        world
            .resource::<EntityIndex>()
            .get(character)
            .and_then(|e| world.get::<super::characters::Character>(e))
            .is_some_and(|c| c.alive && !c.incapacitated && c.stun <= 0.0)
    }

    /// An item's world position (its body, its holder's pose, its
    /// container's position or its rect).
    pub fn item_world_position(&self, id: EntityId) -> Option<[f32; 2]> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        Some(super::weapons::item_world_position(world, e))
    }

    /// The world rectangle (left, top, width, height; Y up) of the hull an
    /// item is in, by its position (`sonar.md` §13.5: a handheld sonar
    /// inside a hull shows only that room).
    pub fn item_hull_rect(&self, id: EntityId) -> Option<[f32; 4]> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        let h = super::ai::objectives::item_hull(world, e)?;
        let state = world.get::<super::water::HullState>(h)?;
        let o = super::weapons::sub_origin(world, state.sub);
        let r = state.rect;
        Some([r.x as f32 + o[0], r.y as f32 + o[1], r.w as f32, r.h as f32])
    }
}

/// A wire as the debug wiring view draws it (`wiring.md` §7.10).
#[derive(Debug, Clone, PartialEq)]
pub struct WireDebug {
    /// The wire item.
    pub item: EntityId,
    /// The power voltage it carries (0 = none).
    pub voltage: f32,
    /// The last signal: seconds since it was sent, value, and whether it
    /// ran from the first node towards the last.
    pub signal: Option<(f32, String, bool)>,
}

impl Simulation {
    /// The debug wiring state of every wire with both ends connected
    /// (`wiring.md` §7.10): voltage = the larger of, for each end, "an
    /// output whose grid has power > 0.01 feeding an item that draws power
    /// on the other end (or passes power on)", the grid voltage; and the
    /// last signal.
    pub fn wire_debug(&self) -> Vec<WireDebug> {
        let world = self.world();
        let net = self.power();
        let bus = world.get_resource::<super::signals::SignalBus>();
        let now = bus.map_or(0.0, |b| b.time);
        let conns = net.connections();
        let draws_on = |c: super::power::ConnId| -> bool {
            let Some(conn) = conns.get(c.0 as usize) else {
                return false;
            };
            let Some(item) = net.items().get(conn.item) else {
                return false;
            };
            item.devices
                .iter()
                .filter_map(|&d| net.devices().get(d))
                .any(|d| d.is_transfer() || (d.power_in == Some(c) && d.curr_consumption > 0.0))
        };
        let voltage = |from: super::power::ConnId, to: super::power::ConnId| -> f32 {
            let out = conns.get(from.0 as usize).is_some_and(|c| c.is_output);
            match net.connection_grid(from) {
                Some((power, _, v)) if out && power > 0.01 && draws_on(to) => v,
                _ => 0.0,
            }
        };
        net.wires()
            .iter()
            .filter_map(|w| {
                let [Some(a), Some(b)] = w.ends else {
                    return None;
                };
                let signal = bus
                    .and_then(|bus| bus.wire_signals.get(&w.id))
                    .map(|s| ((now - s.time) as f32, s.value.clone(), s.from_first_end));
                Some(WireDebug {
                    item: w.id,
                    voltage: voltage(a, b).max(voltage(b, a)),
                    signal,
                })
            })
            .collect()
    }
}
