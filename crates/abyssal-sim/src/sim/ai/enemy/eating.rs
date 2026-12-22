// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Eating an item: pulling it to the mouth and gnawing it up.
//!
//! Rules: docs/specs/ai-enemy.md §14 step 4, docs/specs/pets.md §7.

use abyssal_content::status_effects::ActionType;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::Enemy;
use crate::sim::ai::items::id_of;
use crate::sim::characters::Ragdoll;
use crate::sim::characters::ragdoll::{velocity, warn_err};
use crate::sim::effects::{ApplyArgs, apply_item_effects};
use crate::sim::interaction::Interactor;
use crate::sim::weapons::WeaponLibrary;
use crate::sim::weapons::attack::shape_extent;
use crate::sim::{ItemCondition, ItemRef, LocalRect, Physics, STEP};

// Matches original behaviour: constants of ai-enemy.md §20.
/// Condition a bite takes per point of `eatingspeed`, every tick.
const BITE: f32 = 0.02;
const PULL_DAMPING: f32 = 0.9;
const PULL: f32 = 0.25;
/// Force that brings the mouth to food out of reach, and its speed cap.
const REACH_SPEED: f32 = 5.0;

/// Heals what eating heals: `healthregenerationwheneating` damage per
/// second from every limb.
pub(crate) fn nourish(world: &mut World, e: Entity, regeneration: f32) {
    let dt = STEP as f32;
    if regeneration > 0.0 {
        crate::sim::effects::reduce_all_limbs(world, e, "damage", regeneration * dt, None);
    }
    crate::sim::effects::triggers::character_action(world, e, ActionType::OnEating, dt);
}

/// One tick at an item in reach: `to` is the way from the mouth to it (px),
/// `mouth` the limb with the mouth.
pub(super) fn gnaw(
    world: &mut World,
    e: Entity,
    en: &mut Enemy,
    item: Entity,
    mouth: usize,
    to: [f32; 2],
) {
    let to = Vec2::new(to[0] * 0.01, to[1] * 0.01);
    let body = id_of(world, item).and_then(|id| {
        let physics = &world.get_resource::<Physics>()?.0;
        let b = physics.body(id)?;
        physics.solver().body(b)?.is_enabled().then_some(b)
    });
    let half_diagonal = world
        .get::<LocalRect>(item)
        .map_or(0.0, |r| (r.0.w as f32).hypot(r.0.h as f32) * 0.01 / 2.0);
    let extent = body
        .map(|b| crate::sim::misc_items::trigger::body_extent(world, b))
        .unwrap_or(half_diagonal)
        * 2.0;
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let reach = rd
        .collider()
        .map_or(0.0, |c| shape_extent(c.width, c.height, c.radius))
        + rd.params.collider_height_from_floor_sim();
    let limb = rd.limbs.get(mouth).map(|l| (l.body, l.mass));
    if to.x.abs() >= extent || to.y.abs() >= reach {
        // Not at the mouth yet.
        if let (Some((b, mass)), Some(mut physics)) = (limb, world.get_resource_mut::<Physics>()) {
            let force = mass * to;
            crate::sim::characters::ragdoll::apply_capped_force(
                physics.0.solver_mut(),
                b,
                force,
                REACH_SPEED,
            );
        }
        return;
    }
    if let (Some(b), Some(mut physics)) = (body, world.get_resource_mut::<Physics>()) {
        let mut d = to;
        if d.length_squared() > 0.01 {
            d.normalize();
        }
        let solver = physics.0.solver_mut();
        let v = PULL_DAMPING * velocity(solver, b) - PULL * d;
        warn_err("velocity", solver.set_linear_velocity(b, v));
    }
    let Some(before) = world.get::<ItemCondition>(item).map(|c| c.value) else {
        return;
    };
    bite(world, e, item, before);
    nourish(world, e, en.regen_when_eating);
    let eaten = world
        .get::<ItemCondition>(item)
        .is_some_and(|c| c.value <= 0.0);
    if eaten && world.get::<crate::sim::repair::ItemRepair>(item).is_none() {
        if before > 0.0 {
            crate::sim::pets::ate_item(world, e, en, item);
        }
        crate::sim::weapons::queue_removal(world, item, 0.0);
    }
}

fn bite(world: &mut World, e: Entity, item: Entity, before: f32) {
    let speed = world.get::<Interactor>(e).map_or(10.0, |s| s.eating_speed);
    let facts = world.get::<ItemRef>(item).and_then(|r| {
        let lib = world.get_resource::<WeaponLibrary>()?;
        lib.facts.get(r.prefab).map(|f| f.durability)
    });
    let Some(d) = facts.filter(|d| !d.indestructible) else {
        return;
    };
    let amount = BITE * speed * d.item_damage_multiplier;
    crate::sim::repair::set_condition(world, item, before - amount);
    if amount > 0.0 && amount >= d.on_damaged_threshold {
        apply_item_effects(world, item, ActionType::OnDamaged, &ApplyArgs::new(1.0));
    }
}
