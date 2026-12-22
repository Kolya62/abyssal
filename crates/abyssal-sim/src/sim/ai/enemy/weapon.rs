// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons in the hands of monsters: a guardian's steam cannon, the tool
//! of the repair bot, whatever a husk still holds.
//!
//! Rules: docs/specs/ai-enemy.md §8.9 step 5, §8.10.

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::{Entity, World};

use super::perception::{Kind, kind_of, world_pos};
use super::{Enemy, dist};
use crate::physics::category;
use crate::sim::ai::body::Body;
use crate::sim::ai::hulls::friendly;
use crate::sim::ai::rays::{self, Hulls};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::interaction::reach::Spaces;
use crate::sim::interaction::{Interactor, ItemInteract, usage};
use crate::sim::{Physics, STEP};

// Matches original behaviour: constants of ai-enemy.md §8.10.
const AIM_TIME: f32 = 1.5;
/// Closer than this (px) it needs no aim.
const CLOSE: f32 = 300.0;
const FAR: f32 = 1000.0;
const ANGLE: f32 = std::f32::consts::FRAC_PI_4;

/// The weapon in the hand (or on the head) that attacks.
fn held(world: &World, e: Entity, limb: usize) -> Option<Entity> {
    let wanted = match world.get::<Ragdoll>(e)?.limbs.get(limb)?.limb_type {
        LimbType::RightHand => slot::RIGHT_HAND,
        LimbType::LeftHand => slot::LEFT_HAND,
        LimbType::Head => slot::HEAD,
        _ => return None,
    };
    let me = world.get::<Character>(e)?.id;
    let item = world
        .get_resource::<crate::sim::inventory::Inventories>()?
        .item_in_slot(me, wanted)?;
    crate::sim::ai::items::entity_of(world, item)
}

/// Seconds until the next shot.
pub(super) fn set_timer(world: &mut World, en: &mut Enemy, seconds: f32) {
    en.aim_timer = seconds * super::rand(world, 0.75, 1.25);
}

/// Uses the weapon of the attacking limb; false = it still aims.
pub(super) fn attack(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, t: Entity) -> bool {
    if !body.can_interact {
        return true;
    }
    let Some(item) = en.limb().and_then(|l| held(world, e, l.limb)) else {
        return true;
    };
    let Some((aim_first, shootable)) = world
        .get::<ItemInteract>(item)
        .map(|i| (i.def.require_aim_to_use, i.def.is_shootable))
    else {
        return true;
    };
    if aim_first && !aim(world, e, body, en, t, item) {
        return false;
    }
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        if shootable {
            st.input.shoot.held = true;
        } else {
            st.input.use_key.held = true;
        }
    }
    // Matches original behaviour: once here, and once more by the pressed
    // button in the control step.
    usage::use_item(world, e, item);
    true
}

/// Points the weapon at the target; true when a shot would hit.
fn aim(world: &mut World, e: Entity, body: &Body, en: &mut Enemy, t: Entity, item: Entity) -> bool {
    let Some((at, front)) = crate::sim::weapons::hold::pointing(world, e, item) else {
        return false;
    };
    let wall = en.wall_target.map(|w| w.wall);
    let target = wall.unwrap_or(t);
    let Some(to) = world_pos(world, target) else {
        return false;
    };
    let far = dist(at, to);
    let sway = en
        .limb()
        .map_or([0.0; 2], |l| [l.ai.sway_amount, l.ai.sway_frequency]);
    let mut cursor = to;
    if sway[0] > 0.0 {
        en.sway_time += STEP as f32 * sway[1];
        let a = front + en.sway_time.sin() / 2.0;
        let r = far / 2.0 * sway[0];
        cursor = [to[0] + a.cos() * r, to[1] + a.sin() * r];
    }
    if let Some(mut ch) = world.get_mut::<Character>(e) {
        ch.cursor = Some(cursor);
    }
    if !super::attack::line_of_sight(world, body, en, to) {
        set_timer(world, en, AIM_TIME);
        return false;
    }
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.input.aim.held = true;
    }
    if en.aim_timer > 0.0 {
        en.aim_timer -= STEP as f32;
        return false;
    }
    let narrow = 1.0 - 0.9 * ((far - CLOSE) / (FAR - CLOSE)).clamp(0.0, 1.0);
    let off = off_angle(front, [to[0] - at[0], to[1] - at[1]]);
    (off < ANGLE * narrow || far < CLOSE) && would_hit(world, e, body, target, at, to)
}

/// The angle between a direction (rad) and a vector.
fn off_angle(front: f32, to: [f32; 2]) -> f32 {
    let l = to[0].hypot(to[1]);
    if l <= 0.0 {
        return 0.0;
    }
    let cos = (front.cos() * to[0] + front.sin() * to[1]) / l;
    cos.clamp(-1.0, 1.0).acos()
}

/// What a shot from the weapon meets first is worth shooting at.
fn would_hit(
    world: &World,
    e: Entity,
    body: &Body,
    target: Entity,
    at: [f32; 2],
    to: [f32; 2],
) -> bool {
    let spaces = Spaces::capture(world);
    let (a, b) = (
        spaces.to_solver(at, body.sub),
        spaces.to_solver(to, body.sub),
    );
    let solid = rays::cast(
        world,
        a,
        b,
        category::WALL | category::LEVEL | category::ITEM_BLOCKING,
        Hulls::Solid,
        None,
    );
    let first = rays::characters_between(world, at, to, body.sub)
        .into_iter()
        .find(|&c| c != e);
    if let Some(c) = first {
        let near = |p: [f32; 2]| dist(at, p);
        let before_wall = solid.is_none_or(|h| {
            world_pos(world, c).is_some_and(|p| near(p) <= near(spaces.to_world(h.point, body.sub)))
        });
        if before_wall {
            return c == target || !friendly(world, e, c);
        }
    }
    let Some(hit) = solid else {
        return false;
    };
    if hit.sub.is_some() && hit.sub == super::perception::sub_of(world, target) {
        return kind_of(world, target) != Some(Kind::Character);
    }
    let owner = world
        .resource::<Physics>()
        .0
        .solver()
        .body(hit.body)
        .and_then(|b| u16::try_from(b.user_data).ok())
        .and_then(|id| crate::sim::ai::items::entity_of(world, crate::EntityId(id)));
    owner == Some(target)
        || owner.is_some_and(|i| {
            world
                .get::<crate::sim::ItemRef>(i)
                .and_then(|r| {
                    world
                        .get_resource::<crate::sim::weapons::WeaponLibrary>()?
                        .facts
                        .get(r.prefab)
                })
                .is_some_and(|f| f.durability.damaged_by_projectiles)
        })
}
