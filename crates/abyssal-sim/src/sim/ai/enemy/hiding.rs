// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pose of a creature in its shelter: a guardian that has fled into a
//! pod, or lies in wait in one, folds up in it and tucks its tail in.
//!
//! Rules: docs/specs/ai-enemy.md §13.3.

use abyssal_content::characters::LimbType;
use abyssal_content::characters::ai::AiState;
use abyssal_content::characters::animation::AnimationDetail;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::Enemy;
use super::perception::{Kind, kind_of};
use crate::sim::ai::body::Body;
use crate::sim::characters::anim::{self, hand_ik, move_limb, rotate};
use crate::sim::characters::{Ragdoll, limbs};
use crate::sim::interaction::reach::Spaces;
use crate::sim::{Physics, STEP};

// Matches original behaviour: ai-enemy.md §13.3.
const SHELTER: &str = "guardianshelter";
/// Seconds in the shelter until the tail is gone.
const TAIL_DELAY: f32 = 1.0;
/// The pull into place, per kilogram of the collider.
const PULL: f32 = 0.1;

/// The states in which it is on its way into a shelter or in it.
fn sheltering(s: AiState) -> bool {
    matches!(s, AiState::HideTo | AiState::Hiding)
}

/// The state changes: the tail comes out again.
pub(super) fn leave(world: &mut World, e: Entity, en: &mut Enemy, to: AiState) {
    if en.tail_timer.is_some() && !(sheltering(en.state) && sheltering(to)) {
        en.tail_timer = None;
        limbs::show_hidden(world, e);
    }
}

/// One tick in the shelter `t` at `at` (world px, its offset included).
pub(super) fn settle(
    world: &mut World,
    e: Entity,
    body: &Body,
    en: &mut Enemy,
    t: Entity,
    at: [f32; 2],
) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        rd.target_movement = Vec2::ZERO;
    }
    if !body.in_water {
        return;
    }
    let item = kind_of(world, t) == Some(Kind::Item);
    if item && crate::sim::ai::items::has_tag(world, t, SHELTER) {
        let left = en.tail_timer.get_or_insert(TAIL_DELAY);
        if *left > 0.0 {
            *left -= STEP as f32;
            if *left <= 0.0 {
                limbs::hide_type(world, e, LimbType::Tail);
            }
        }
    }
    let to = Spaces::capture(world).to_solver(at, body.sub);
    world.resource_scope(|world, mut physics: bevy_ecs::prelude::Mut<Physics>| {
        if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
            pose(physics.0.solver_mut(), &mut rd, to, item);
        }
    });
}

/// Into the middle, upright (the shelters stand upright), limbs down.
fn pose(solver: &mut abyssal_physics::World, rd: &mut Ragdoll, to: Vec2, item: bool) {
    let Some(collider) = rd.collider().map(|c| c.body) else {
        return;
    };
    anim::pull(
        solver,
        collider,
        to,
        anim::mass(solver, collider) * PULL,
        None,
    );
    if item && let Some(p) = rd.anim.swim_fast.clone() {
        let steer = match &p.detail {
            AnimationDetail::HumanoidSwim(s, _) | AnimationDetail::FishSwim(s, _) => s.steer_torque,
            _ => 0.0,
        };
        rotate(solver, collider, 0.0, steer, true);
        if let Some(main) = rd.main_limb() {
            let l = &rd.limbs[main];
            let k = if l.limb_type == LimbType::Head {
                p.common.head_torque
            } else {
                p.common.torso_torque
            };
            rotate(solver, l.body, 0.0, k, true);
        }
    }
    let Some(waist) = rd
        .limb_of_type(LimbType::Waist)
        .or_else(|| rd.limb_of_type(LimbType::Torso))
        .and_then(|i| solver.body(rd.limbs[i].body))
        .map(|b| b.position())
    else {
        return;
    };
    let bottom = rd.collider_bottom(solver, true).y;
    for t in [LimbType::LeftHand, LimbType::RightHand] {
        if let Some(i) = rd.limb_of_type(t) {
            disable(rd, i);
            let down = waist + Vec2::new(0.0, -1.0);
            hand_ik(solver, rd, &rd.anim, i, down, 1.0, 1.0, f32::INFINITY);
        }
    }
    for t in [LimbType::LeftFoot, LimbType::RightFoot] {
        if let Some(i) = rd.limb_of_type(t) {
            disable(rd, i);
            let l = &rd.limbs[i];
            let to = Vec2::new(waist.x, bottom - 1.0);
            let x = solver.body(l.body).map_or(to.x, |b| b.position().x);
            let k = (x - to.x).abs() * anim::mass(solver, l.body);
            move_limb(solver, l, to, k, true);
        }
    }
}

fn disable(rd: &mut Ragdoll, i: usize) {
    if let Some(d) = rd.anim.disabled.get_mut(i) {
        *d = true;
    }
}
