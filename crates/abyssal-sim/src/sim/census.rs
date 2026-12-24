// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What an outpost holds: its devices, and how its rooms are furnished and
//! lit. The Home & Harbor DLC counts it when the player comes and goes.
//!
//! Rules: `docs/specs/home-harbor/02-resources.md` §14.

use abyssal_core::collections::HashMap;
use bevy_ecs::prelude::{Entity, World};

use super::characters::Character;
use super::gardening::Plant;
use super::interaction::ItemInteract;
use super::inventory::InventoryDefs;
use super::item_view::ItemPlace;
use super::water::HullState;
use super::{EntityIndex, EntityOrder, Simulation};

/// A room people can stay in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Room {
    /// Its lights: range times opacity, summed.
    pub light: f32,
    /// Width plus height.
    pub extent: f32,
    /// The items in it (prefab indices), those in containers too.
    pub items: Vec<usize>,
}

/// What an outpost holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Census {
    /// Items by prefab index: all that works or could be used.
    pub devices: HashMap<usize, i32>,
    /// Its rooms, without wet rooms, airlocks and passages.
    pub rooms: Vec<Room>,
}

/// A plant counts alive in a planter only.
fn grows(world: &World, item: Entity) -> bool {
    world
        .get::<Plant>(item)
        .is_none_or(|p| p.active && !p.decayed)
}

/// Devices for walls count on a wall only.
fn installed(world: &World, item: &ItemInteract, prefab: usize) -> bool {
    let defs = world.get_resource::<InventoryDefs>();
    let def = defs.and_then(|d| d.0.get(prefab));
    item.attached || !def.is_some_and(|d| d.attachable_holdable())
}

impl Simulation {
    /// Counts what the outpost `sub` holds; `parts`: the submarines that
    /// belong to it (itself included), whose devices count as well.
    pub fn census(&self, sub: usize, parts: &[usize]) -> Census {
        let world = self.world();
        let index = world.resource::<EntityIndex>();
        let mut out = Census::default();
        let mut rooms: HashMap<Entity, Room> = HashMap::default();
        let hulls = &world.resource::<EntityOrder>().hulls;
        for &h in hulls {
            let Some(state) = world.get::<HullState>(h).filter(|s| s.sub == sub) else {
                continue;
            };
            if !state.is_passage() && !super::ai::hulls::is_airlock(world, h) {
                let room = Room {
                    extent: (state.rect.w + state.rect.h) as f32,
                    ..Room::default()
                };
                rooms.insert(h, room);
            }
        }
        // Only the first light of an item counts, and only when it stands
        // there by itself.
        let mut lit: HashMap<Entity, f32> = HashMap::default();
        for l in self.item_lights() {
            if let Some(e) = index.get(l.item) {
                let opacity = f32::from(l.color[3]) / 255.0;
                lit.entry(e).or_insert(l.range * opacity);
            }
        }
        for item in self.item_draw_states() {
            let Some(e) = index.get(item.id).filter(|_| parts.contains(&item.sub)) else {
                continue;
            };
            if item.sub == sub
                && let Some(h) = super::ai::objectives::item_hull(world, e)
                && let Some(room) = rooms.get_mut(&h)
            {
                room.items.push(item.prefab);
                if item.place == ItemPlace::Free {
                    room.light += lit.get(&e).copied().unwrap_or(0.0);
                }
            }
            let carried = world
                .get::<Character>(super::ai::items::root_of(world, e))
                .is_some();
            let usable = world.get::<ItemInteract>(e).is_none_or(|i| {
                !i.hidden && !i.non_interactable && installed(world, i, item.prefab)
            });
            if !carried && usable && grows(world, e) {
                *out.devices.entry(item.prefab).or_default() += 1;
            }
        }
        out.rooms = hulls.iter().filter_map(|h| rooms.remove(h)).collect();
        out
    }
}
