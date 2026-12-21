// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store purchases delivered to a submarine at round start: the cargo room,
//! reusable crates, new crates on cargo shelves.
//!
//! Rules: docs/specs/store.md §5.6 (steps 1–6); crates and cargo positions
//! as docs/specs/initial-supplies.md §5.3.

use abyssal_core::random::range_i32;
use bevy_ecs::prelude::{Entity, World};

use super::placement::{create, item_loaded, item_world_position, make_loose};
use super::start_items::{CargoPoints, SpawnPoint, cargo_crate, cargo_position};
use super::{SupplyLibrary, gid};
use crate::EntityId;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{Inventories, PutOptions, with_world_inventories};
use crate::sim::{EntityOrder, GameId, Simulation, SubIndex, Unsynced};

/// What a cargo delivery did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CargoDelivery {
    /// The cargo room (hull id), when the delivery happened.
    pub room: Option<EntityId>,
    /// Created items and crates in creation order.
    pub created: Vec<EntityId>,
    /// Some line was delivered with a quantity > 0 (the notification,
    /// §5.6 step 4).
    pub notify: bool,
    /// Problems (also logged).
    pub issues: Vec<String>,
}

fn origin(world: &World, sub: usize) -> [f32; 2] {
    crate::sim::weapons::sub_origin(world, sub)
}

/// Step 2: a random cargo waypoint of the sub, else a random human spawn
/// waypoint (world positions).
fn waypoint(world: &mut World, sub: usize, issues: &mut Vec<String>) -> Option<[f32; 2]> {
    let cargo: Vec<[f32; 2]> = world
        .get_resource::<CargoPoints>()
        .map(|c| {
            c.0.iter()
                .filter(|(s, _)| *s == sub)
                .map(|(_, p)| *p)
                .collect()
        })
        .unwrap_or_default();
    let points = if cargo.is_empty() {
        let m = format!("submarine {sub} has no cargo waypoint; using a human spawn point");
        tracing::warn!("{m}");
        issues.push(m);
        world
            .get_resource::<crate::sim::info::crew::WayPoints>()
            .map(|w| {
                w.0.iter()
                    .filter(|p| p.sub == sub && p.human)
                    .map(|p| p.local)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    } else {
        cargo
    };
    if points.is_empty() {
        return None;
    }
    let k = range_i32(
        &mut world.resource_mut::<Unsynced>().0,
        0,
        points.len() as i32,
    );
    let local = points[(k.max(0) as usize).min(points.len() - 1)];
    let o = origin(world, sub);
    Some([o[0] + local[0], o[1] + local[1]])
}

/// Hulls of the sub's cargo waypoints.
fn cargo_rooms(world: &World, sub: usize) -> Vec<Entity> {
    let o = origin(world, sub);
    let points: Vec<[f32; 2]> = world
        .get_resource::<CargoPoints>()
        .map(|c| {
            c.0.iter()
                .filter(|(s, _)| *s == sub)
                .map(|(_, p)| [o[0] + p[0], o[1] + p[1]])
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for p in points {
        if let Some(h) = crate::sim::effects::target::hull_at(world, p)
            && !out.contains(&h)
        {
            out.push(h);
        }
    }
    out
}

/// Step 5: reusable crates in the cargo rooms.
fn reusable_crates(world: &World, sub: usize, rooms: &[Entity]) -> Vec<EntityId> {
    let tag = |e: Entity, t: &str| crate::sim::ai::items::has_tag(world, e, t);
    let store = world.resource::<Inventories>();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| world.get::<SubIndex>(e).map(|s| s.0) == Some(sub))
        .filter(|&e| tag(e, "crate") && !tag(e, "cargomission"))
        .filter(|&e| {
            !world
                .get::<ItemInteract>(e)
                .is_some_and(|i| i.non_interactable || i.hidden)
        })
        .filter_map(|e| {
            let id = world.get::<GameId>(e)?.0;
            if store.parent(id).is_some() {
                return None;
            }
            let h = crate::sim::effects::target::hull_at(world, item_world_position(world, e))?;
            rooms.contains(&h).then_some(id)
        })
        .collect()
}

/// Delivers purchased lines (prefab identifier, quantity) to `sub`
/// (§5.6).
pub(super) fn deliver(world: &mut World, sub: usize, lines: &[(String, i32)]) -> CargoDelivery {
    let mut out = CargoDelivery::default();
    if lines.is_empty() {
        return out;
    }
    let Some(point) = waypoint(world, sub, &mut out.issues) else {
        let m = format!("no cargo or human spawn waypoint in submarine {sub}; cargo not delivered");
        tracing::error!("{m}");
        out.issues.push(m);
        return out;
    };
    let Some(room) = crate::sim::effects::target::hull_at(world, point) else {
        let m =
            format!("the cargo waypoint of submarine {sub} is not in a hull; cargo not delivered");
        tracing::error!("{m}");
        out.issues.push(m);
        return out;
    };
    out.room = world.get::<GameId>(room).map(|g| g.0);
    out.notify = lines.iter().any(|(_, q)| *q > 0);
    let mut rooms = cargo_rooms(world, sub);
    if !rooms.contains(&room) {
        rooms.push(room);
    }
    let mut crates = reusable_crates(world, sub, &rooms);
    let spawn = SpawnPoint::Hull(room, point);
    for (identifier, quantity) in lines {
        let Some(prefab) = world.resource::<SupplyLibrary>().find(identifier) else {
            let m = format!("cargo: unknown item \"{identifier}\"");
            tracing::warn!("{m}");
            out.issues.push(m);
            continue;
        };
        let Some(position) = cargo_position(world, room, prefab, sub) else {
            continue;
        };
        for _ in 0..(*quantity).max(0) {
            let Some(e) = create(world, prefab, Some(sub), position) else {
                continue;
            };
            let Some(id) = gid(world, e) else { continue };
            out.created.push(id);
            item_loaded(world, id);
            let target = cargo_crate(world, id, sub, spawn, &mut crates, &mut out.created);
            let put = target.is_some_and(|inv| {
                with_world_inventories(world, |s, f| {
                    s.put_auto(f, id, inv, None, None, PutOptions::default())
                })
                .unwrap_or(false)
            });
            if !put {
                make_loose(world, id);
            }
        }
    }
    out
}

impl Simulation {
    /// Delivers store purchases to a submarine's cargo room
    /// (`store.md` §5.6). The `Cargo` interaction icon and the ID card
    /// initialisation of buyers are hooks.
    pub fn deliver_cargo(&mut self, sub: usize, lines: &[(String, i32)]) -> CargoDelivery {
        deliver(self.world_mut(), sub, lines)
    }
}
