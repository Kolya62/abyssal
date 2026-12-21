// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Using an item with both hands at a world position (the hands reach for
//! it, optionally walking there first), and stopping that pose. Callers:
//! the repair fix animation (`repair.md` §3 step 7.1, §7.7).
//! Rules: `docs/specs/animation.md` §12.1.

use abyssal_content::characters::{AnimationDetail, LimbType};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::anim::{self, AnimState};
use super::{Character, Ragdoll};
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::Physics;
use crate::sim::interaction::reach::Spaces;

// Matches original behaviour: the use-item timer and the reach clamp
// (`animation.md` §12.1, §17).
const USE_ITEM_TIMER: f32 = 0.05;
const REACH: f32 = 0.9;

/// `UpdateUseItem` (§12.1): starts (or keeps) the UsingItem state, pulls
/// both hands to `hand_pos` (world display units) plus `hand_move` (px),
/// clamped to 0.9 × the arm length from the shoulder, and crouches to reach
/// low targets. Without `allow_movement` the character stops, faces the
/// target and walks toward it while it is out of reach.
pub(crate) fn update_use_item(
    world: &mut World,
    character: Entity,
    allow_movement: bool,
    hand_pos: [f32; 2],
    hand_move: [f32; 2],
) {
    let Some(ch) = world.get::<Character>(character).cloned() else {
        return;
    };
    let spaces = Spaces::capture(world);
    world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
        let Some(mut rd) = world.get_mut::<Ragdoll>(character) else {
            return;
        };
        let rd = &mut *rd;
        let solver = physics.0.solver_mut();
        rd.anim.use_item_timer = USE_ITEM_TIMER;
        rd.anim.state = match rd.anim.state {
            AnimState::Climbing | AnimState::UsingItemWhileClimbing => {
                AnimState::UsingItemWhileClimbing
            }
            _ => AnimState::UsingItem,
        };
        let offset = spaces.position(rd.sub);
        let target = Vec2::new(
            (hand_pos[0] - offset[0]) * DISPLAY_TO_SIM,
            (hand_pos[1] - offset[1]) * DISPLAY_TO_SIM,
        );
        let arm = rd.anim.lengths.upper_arm + rd.anim.lengths.forearm;
        let collider = rd.collider_pose(solver).map(|p| p.position);
        if !allow_movement && let Some(c) = collider {
            rd.target_movement = Vec2::ZERO;
            let dx = target.x - c.x;
            if dx != 0.0 {
                rd.anim.target_dir = dx.signum();
            }
            let far = if rd.in_water {
                (target - c).length()
            } else {
                dx.abs()
            };
            if far > arm {
                let speed = rd.anim.current_speed(ch.humanoid, rd, false)
                    * rd.anim.speed_multiplier.max(1.0);
                let v = if rd.in_water {
                    let d = target - c;
                    let l = d.length();
                    if l > 0.0 {
                        Vec2::new(d.x / l * speed, d.y / l * speed)
                    } else {
                        Vec2::ZERO
                    }
                } else {
                    Vec2::new(dx.signum() * speed, 0.0)
                };
                anim::write_target_movement(rd, v);
            }
        }
        if !ch.alive || ch.stun > 0.0 || ch.ragdolled || ch.incapacitated {
            return;
        }
        let shoulder = crate::sim::weapons::hold::shoulder(rd, solver, true)
            .or_else(|| crate::sim::weapons::hold::shoulder(rd, solver, false))
            .or_else(|| {
                rd.main_limb()
                    .and_then(|m| solver.body(rd.limbs[m].body).map(|b| b.position()))
            });
        let Some(shoulder) = shoulder else {
            return;
        };
        let reach = REACH * arm;
        let clamp = |p: Vec2| {
            let d = p - shoulder;
            let l = d.length();
            if l > reach && l > 0.0 {
                shoulder + Vec2::new(d.x / l * reach, d.y / l * reach)
            } else {
                p
            }
        };
        let hand = clamp(
            clamp(target) + Vec2::new(hand_move[0] * DISPLAY_TO_SIM, hand_move[1] * DISPLAY_TO_SIM),
        );
        if rd.anim.disabled.len() != rd.limbs.len() {
            rd.anim.clear_disabled(rd.limbs.len());
        }
        for t in [LimbType::RightHand, LimbType::LeftHand] {
            let Some(i) = rd.limb_of_type(t) else {
                continue;
            };
            rd.anim.disabled[i] = true;
            anim::set_pull_target(solver, &rd.limbs[i], hand);
        }
        // Reaching low: crouch when the hand is more than an arm below the
        // standing height (set directly, not through input).
        if !rd.in_water
            && let Some(c) = collider
        {
            let drop = if rd.anim.crouching {
                rd.anim
                    .crouch
                    .as_ref()
                    .and_then(|p| match &p.detail {
                        AnimationDetail::HumanoidGrounded(_, h) => h.crouch.as_ref(),
                        _ => None,
                    })
                    .map_or(0.0, |c| c.move_down_amount_when_stationary)
            } else {
                0.0
            };
            if c.y + drop - hand.y > arm {
                rd.anim.crouching = true;
            }
        }
    });
}

/// Stops the item-use pose (`repair.md` §7.7): the UsingItem state ends
/// and the hands are released to the stance code.
pub(crate) fn stop_use_item(world: &mut World, character: Entity) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(character) {
        rd.anim.use_item_timer = 0.0;
        rd.anim.state = match rd.anim.state {
            AnimState::UsingItemWhileClimbing => AnimState::Climbing,
            AnimState::UsingItem => AnimState::None,
            s => s,
        };
    }
}
