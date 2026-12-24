// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store purchases delivered to a submarine at round start: the cargo room,
//! reusable crates, new crates on cargo shelves.
//!
//! Rules: docs/specs/store.md §5.6 (steps 1–6); crates and cargo positions
//! as docs/specs/initial-supplies.md §5.3.

use abyssal_core::random::range_i32;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::placement::{create, item_loaded, make_loose};
use super::start_items::{CargoPoints, SpawnPoint, cargo_crate, cargo_position};
use super::{SupplyLibrary, gid};
use crate::EntityId;
use crate::sim::characters::Ragdoll;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{Inventories, Owner, PutOptions, with_world_inventories};
use crate::sim::water::HullState;
use crate::sim::{EntityIndex, EntityOrder, GameId, Simulation, Unsynced};

/// What a cargo delivery did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CargoDelivery {
    /// The cargo room (hull id), when the delivery happened.
    pub room: Option<EntityId>,
    /// Created items and crates in creation order.
    pub created: Vec<EntityId>,
    /// The bought items: index of their line, item.
    pub bought: Vec<(usize, EntityId)>,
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

/// Step 5: reusable crates in the cargo rooms, those on shelves included:
/// an item is in the room its outermost container is in.
fn reusable_crates(world: &World, subs: &[usize], rooms: &[Entity]) -> Vec<EntityId> {
    let tag = |e: Entity, t: &str| crate::sim::ai::items::has_tag(world, e, t);
    let index = world.resource::<EntityIndex>();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| tag(e, "crate") && !tag(e, "cargomission"))
        .filter(|&e| {
            !world
                .get::<ItemInteract>(e)
                .is_some_and(|i| i.non_interactable || i.non_player_team_interactable || i.hidden)
        })
        .filter_map(|e| {
            let id = world.get::<GameId>(e)?.0;
            let root = index.get(outermost(world, id))?;
            let hull = if world.get::<Ragdoll>(root).is_some() {
                world.get::<Ragdoll>(root)?.hull?
            } else {
                crate::sim::effects::target::item_hull(world, root)?
            };
            let sub = world.get::<HullState>(hull)?.sub;
            (subs.contains(&sub) && rooms.contains(&hull)).then_some(id)
        })
        .collect()
}

/// The container or character that holds `item`, at the end of the chain;
/// `item` itself when it is in no inventory.
fn outermost(world: &World, item: EntityId) -> EntityId {
    let store = world.resource::<Inventories>();
    let mut current = item;
    for _ in 0..64 {
        match store.parent(current).and_then(|p| store.get(p)) {
            Some(inv) => match inv.owner {
                Owner::Item { item, .. } => current = item,
                Owner::Character(c) => return c,
            },
            None => break,
        }
    }
    current
}

/// The submarine and those of its type docked to it.
fn delivery_subs(world: &World, sub: usize) -> Vec<usize> {
    let connected = world
        .get_resource::<crate::sim::docking::DockedSubs>()
        .map_or_else(|| vec![sub], |d| d.connected(sub));
    let Some(subs) = world.get_resource::<super::SupplySubs>() else {
        return connected;
    };
    let kind = |s: usize| subs.0.get(s).map(|x| x.sub_type);
    let same = connected.into_iter().filter(|&s| kind(s) == kind(sub));
    same.collect()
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
    let subs = delivery_subs(world, sub);
    let mut rooms: Vec<Entity> = subs.iter().flat_map(|&s| cargo_rooms(world, s)).collect();
    if !rooms.contains(&room) {
        rooms.push(room);
    }
    let mut crates = reusable_crates(world, &subs, &rooms);
    let spawn = SpawnPoint::Hull(room, point);
    for (line, (identifier, quantity)) in lines.iter().enumerate() {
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
            out.bought.push((line, id));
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
            // The crate, or the thing itself without one.
            let shown = target
                .filter(|_| put)
                .and_then(|inv| world.resource::<Inventories>().get(inv)?.owner_item())
                .unwrap_or(id);
            let mut marks = world.get_resource_or_insert_with(CargoMarks::default);
            if !marks.0.contains(&shown) {
                marks.0.push(shown);
            }
        }
    }
    out
}

/// Delivered goods that show an icon until somebody takes them (`npc-
/// interactions.md` §6.6).
#[derive(Resource, Debug, Default)]
struct CargoMarks(Vec<EntityId>);

/// A delivered item shows no icon.
pub(super) fn unmark(world: &mut World, item: EntityId) {
    if let Some(mut m) = world.get_resource_mut::<CargoMarks>() {
        m.0.retain(|&i| i != item);
    }
}

/// Somebody has taken an item: it needs no icon any more.
pub(crate) fn taken(world: &mut World, item: EntityId) {
    if let Some(mut m) = world.get_resource_mut::<CargoMarks>()
        && m.0.contains(&item)
    {
        m.0.retain(|&i| i != item);
    }
}

impl Simulation {
    /// Delivered goods (their crates) nobody has picked up yet.
    pub fn waiting_cargo(&self) -> &[EntityId] {
        self.world()
            .get_resource::<CargoMarks>()
            .map_or(&[], |m| m.0.as_slice())
    }

    /// Delivers store purchases to a submarine's cargo room
    /// (`store.md` §5.6). Bought ID
    /// cards become their buyers' with
    /// [`Simulation::initialize_bought_card`].
    pub fn deliver_cargo(&mut self, sub: usize, lines: &[(String, i32)]) -> CargoDelivery {
        deliver(self.world_mut(), sub, lines)
    }
}
