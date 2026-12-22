// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Blows items take: what their bodies ran into in the last step, and
//! submarines that hit something. A blow above an item's tolerance costs it
//! condition and runs its `OnImpact` effects, also for what it contains.
//!
//! Rules: `docs/specs/repair.md` §5.6, `docs/specs/physics.md` §6.9.4 (what
//! is queued, when it is processed), §6.7.7 step 5 (submarine impacts).

use abyssal_core::collections::HashMap;

use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use abyssal_physics::{BodyType, Vec2};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::effects::{ApplyArgs, apply_item_effects};
use super::inventory::{Inventories, InventoryDefs};
use super::item_contacts::{ItemContact, push};
use super::repair::{self, Durability};
use super::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, Physics, SubIndex};
use super::{TickCount, Unsynced};
use crate::EntityId;

// Matches original behaviour: a submarine's blows reach an item 0.1 s apart
// at the closest, and push it no faster than 10 m/s.
const SUBMARINE_COOLDOWN: f64 = 0.1;
const PUSH_CAP: f32 = 10.0;
/// Containers inside containers deeper than this are left alone.
const MAX_DEPTH: usize = 16;

/// The blows of the last step per item, in the order they happened
/// (positive: the item ran into something).
#[derive(Resource, Debug, Default)]
pub(crate) struct ItemImpacts(HashMap<EntityId, Vec<f32>>);

impl ItemImpacts {
    /// Notes a blow.
    pub(crate) fn note(&mut self, item: EntityId, strength: f32) {
        self.0.entry(item).or_default().push(strength);
    }

    /// Nothing happened.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// When a submarine's blow last reached the item (seconds of the round).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
struct LastSubmarineImpact(f64);

/// Takes what the last step noted.
pub(crate) fn take(world: &mut World) -> ItemImpacts {
    world
        .get_resource_mut::<ItemImpacts>()
        .map(|mut i| std::mem::take(&mut *i))
        .unwrap_or_default()
}

/// The first step of an item's update: its blows, oldest first.
pub(crate) fn receive_queued(world: &mut World, impacts: &mut ItemImpacts, e: Entity) {
    let Some(blows) = world
        .get::<GameId>(e)
        .and_then(|id| impacts.0.remove(&id.0))
    else {
        return;
    };
    for strength in blows {
        // The one before may have removed it.
        if world.get::<GameId>(e).is_none() {
            return;
        }
        receive(world, e, strength, true, 0);
    }
}

/// One blow (`repair.md` §5.6).
fn receive(world: &mut World, e: Entity, strength: f32, contents: bool, depth: usize) {
    if registers(world, e, strength) {
        let damage = world
            .get::<Durability>(e)
            .map_or(0.0, |d| d.def.impact_damage);
        if damage != 0.0
            && let Some(c) = world.get::<ItemCondition>(e).map(|c| c.value)
        {
            repair::set_condition(world, e, c - strength * damage);
        }
        apply_item_effects(world, e, ActionType::OnImpact, &ApplyArgs::new(1.0));
    }
    if !contents || depth >= MAX_DEPTH {
        return;
    }
    for inner in contained(world, e) {
        receive(world, inner, strength, true, depth + 1);
    }
}

/// The blow is harder than the item tolerates, and luck lets it count. The
/// draw is made only for blows that are hard enough.
fn registers(world: &mut World, e: Entity, strength: f32) -> bool {
    let Some(d) = world.get::<Durability>(e).map(|d| d.def) else {
        return false;
    };
    if d.impact_tolerance <= 0.0 || strength.abs() <= d.impact_tolerance {
        return false;
    }
    let draw = world
        .get_resource_mut::<Unsynced>()
        .map_or(0.0, |mut rng| range_f32(&mut rng.0, 0.0, 1.0));
    draw < d.impact_damage_probability
}

/// What the item contains that has a body, in slot order.
fn contained(world: &World, e: Entity) -> Vec<Entity> {
    let (Some(store), Some(defs), Some(id)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<InventoryDefs>(),
        world.get::<GameId>(e),
    ) else {
        return Vec::new();
    };
    let index = world.resource::<EntityIndex>();
    store
        .owned_by(id.0)
        .iter()
        .filter_map(|&inv| store.get(inv))
        .flat_map(|inv| inv.all_items())
        .filter_map(|i| index.get(i))
        .filter(|&i| {
            world
                .get::<ItemRef>(i)
                .and_then(|r| defs.0.get(r.prefab))
                .is_some_and(|d| d.has_body)
        })
        .collect()
}

/// A submarine's blow reaches its items (`physics.md` §6.7.7 step 5): those
/// that hang on its walls and feel such blows receive it, light loose ones
/// in its rooms are thrown.
pub(crate) fn submarine_impact(world: &mut World, sub: usize, strength: f32, impulse: Vec2) {
    let now = world
        .get_resource::<TickCount>()
        .map_or(0.0, |t| t.0 as f64 * super::STEP);
    let push_limit = impulse.length();
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        let (Some(id), true) = (
            world.get::<GameId>(e).map(|g| g.0),
            world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub),
        ) else {
            continue;
        };
        if world
            .get::<LastSubmarineImpact>(e)
            .is_some_and(|l| now < l.0 + SUBMARINE_COOLDOWN)
        {
            continue;
        }
        let body = world.get_resource::<Physics>().and_then(|p| {
            let handle = p.0.body(id)?;
            let b = p.0.solver().body(handle)?;
            let dynamic = b.body_type() == BodyType::Dynamic;
            Some((handle, dynamic, b.is_enabled(), b.mass()))
        });
        let Some((handle, true, enabled, mass)) = body else {
            let feels = world
                .get::<Durability>(e)
                .is_some_and(|d| d.def.receives_submarine_impacts);
            // A carried item's body exists only while it is loose.
            if feels && !is_carried(world, id) {
                world.entity_mut(e).insert(LastSubmarineImpact(now));
                push(
                    world,
                    ItemContact::Impact {
                        item: id,
                        impact: strength,
                    },
                );
                receive(world, e, strength, false, 0);
            }
            continue;
        };
        if !enabled || mass > push_limit || mass <= 0.0 || !super::item_bodies::in_a_hull(world, e)
        {
            continue;
        }
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            let solver = physics.0.solver_mut();
            let v = solver
                .body(handle)
                .map_or(Vec2::ZERO, |b| b.linear_velocity());
            let mut next = v + (1.0 / mass) * impulse;
            let speed = next.length();
            if speed > PUSH_CAP {
                next = (PUSH_CAP / speed) * next;
            }
            let _ = solver.set_linear_velocity(handle, next);
            let _ = solver.set_awake(handle, true);
        }
        world.entity_mut(e).insert(LastSubmarineImpact(now));
    }
}

fn is_carried(world: &World, id: EntityId) -> bool {
    world
        .get_resource::<Inventories>()
        .is_some_and(|s| s.parent(id).is_some())
        && world
            .get_resource::<EntityIndex>()
            .and_then(|i| i.get(id))
            .and_then(|e| world.get::<ItemRef>(e))
            .zip(world.get_resource::<InventoryDefs>())
            .is_some_and(|(r, defs)| defs.0.get(r.prefab).is_some_and(|d| d.has_body))
}
