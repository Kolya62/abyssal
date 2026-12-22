// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Climbing ladders, shared by both controllers.
//!
//! Rules: docs/specs/animation.md §10.
//!
//! The ladder comes from [`super::anim::LadderGrip`]: the selected ladder
//! item's grip, refreshed every tick by the interaction stage with the
//! stacked-ladder height of step 4 (`interaction.md` §8.4), or a debug grip
//! set through [`crate::Simulation::set_character_ladder`]. The release of
//! ladders without triggers (step 11) is the interaction stage's; the
//! submarine-velocity term of step 9 is a hook.

use std::f32::consts::{FRAC_PI_4, PI};

use abyssal_content::characters::{AnimationType, LimbType};
use abyssal_physics::Vec2;

use crate::physics::category;

use super::anim::{
    AnimState, Animator, LEFT, RIGHT, clamp_lo_wins, limb_any, move_limb, pull, rotate,
    round_to_step, smooth_v, step_event, stop_climbing, torque,
};
use super::math::mul;
use super::ragdoll::{Ragdoll, apply_capped_force, pose};
use super::update::Cx;
use super::{Character, DISPLAY_TO_SIM};

/// Hand rung targets relative to the ladder top (§10 step 7): (right y,
/// left y).
pub(crate) fn hand_rungs(hy: f32, step: f32, slide: bool) -> (f32, f32) {
    if slide {
        (hy + step, hy + step)
    } else {
        (
            round_to_step(hy, 2.0 * step),
            round_to_step(hy - step, 2.0 * step) + step,
        )
    }
}

/// Foot rung targets relative to the ladder top (§10 step 8): (left y,
/// right y).
pub(crate) fn foot_rungs(fy: f32, step: f32, slide: bool) -> (f32, f32) {
    if slide {
        (fy, fy)
    } else {
        (
            round_to_step(fy + step, 2.0 * step) - step,
            round_to_step(fy, 2.0 * step),
        )
    }
}

/// The limb that serves as `t` on a ladder (§10): with several limbs of one
/// type, first the one whose secondary type says so, then one of the type
/// without a secondary use.
fn climbing_limb(rd: &Ragdoll, t: LimbType) -> Option<usize> {
    let doubled = rd
        .limbs
        .iter()
        .enumerate()
        .any(|(i, l)| rd.limbs[..i].iter().any(|o| o.limb_type == l.limb_type));
    if !doubled {
        return rd.limb_of_type(t);
    }
    let find = |f: &dyn Fn(&super::ragdoll::Limb) -> bool| {
        rd.limbs.iter().position(|l| !l.severed && f(l))
    };
    find(&|l| l.secondary_type == t)
        .or_else(|| find(&|l| l.limb_type == t && l.secondary_type == LimbType::None))
}

/// One climbing tick (§10).
pub(crate) fn climb(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, anim: &mut Animator) {
    if ch.incapacitated {
        anim.state = AnimState::None;
        anim.ladder = None;
        return;
    }
    let Some(ladder) = anim.ladder else {
        stop_climbing(anim);
        return;
    };
    rd.on_ground = false;
    rd.ignore_platforms = true;
    // 1.
    let fast = !anim.slow_climber && anim.moving_fast(rd);
    let t = if fast {
        AnimationType::Run
    } else {
        AnimationType::Walk
    };
    let Some(params) = anim.params(t).cloned() else {
        return;
    };
    let Some(g) = params.grounded() else {
        return;
    };
    let tm = rd.target_movement;
    let slide = g.slide_speed > g.climb_speed && tm.y < -0.1 && fast;
    // 2.
    let down = if slide { g.slide_speed } else { g.climb_speed };
    let ty = clamp_lo_wins(tm.y, -down, g.climb_speed);
    rd.movement = smooth_v(rd.movement, Vec2::new(tm.x, ty), 0.3);
    let Some(c) = rd.collider().cloned() else {
        return;
    };
    let cp = pose(cx.solver, c.body).position;
    // 4. The ladder in the character's space (m).
    let o = cx.env.sub_position(rd.sub);
    let left = (ladder.left - o[0]) * DISPLAY_TO_SIM;
    let top = (ladder.top - o[1]) * DISPLAY_TO_SIM;
    let width = ladder.width * DISPLAY_TO_SIM;
    let height = ladder.height * DISPLAY_TO_SIM;
    let lx = left + width / 2.0;
    // 5.
    let step = g.climb_step_height / 100.0;
    let chff = rd.params.collider_height_from_floor_sim();
    let bottom = cp.y - chff - c.radius - c.height / 2.0;
    let dir = rd.dir;
    let bm = g.climb_body_move_distance * dir;
    let k = g.climb_body_move_force;
    let torso_h = rd.torso_height.unwrap_or(0.0);
    let head_h = rd.head_height.unwrap_or(0.0);
    // 6.
    // Both feet lost (not: never had any): the torso hangs freely.
    let feet_lost = [LimbType::LeftFoot, LimbType::RightFoot]
        .iter()
        .all(|&t| climbing_limb(rd, t).is_none() && limb_any(rd, t).is_some());
    let head = climbing_limb(rd, LimbType::Head);
    if !feet_lost && let Some(torso) = climbing_limb(rd, LimbType::Torso) {
        let target = Vec2::new(lx - 0.35 * bm, bottom + torso_h);
        move_limb(cx.solver, &rd.limbs[torso], target, k, false);
    }
    if let Some(head) = head {
        let target = Vec2::new(lx - 0.2 * bm, bottom + head_h);
        move_limb(cx.solver, &rd.limbs[head], target, k, false);
    }
    pull(cx.solver, c.body, Vec2::new(lx - 0.1 * bm, cp.y), k, None);
    // 7. Hands: one that aims a pose-controlling item lets go of the rung
    // while the climber rests.
    let mv = rd.movement;
    let aims = anim.aims(cx.time);
    let mut hy = bottom + torso_h + 0.1 * mv.y - top;
    if fast {
        hy -= step;
    }
    hy = hy.min(-0.5);
    let (ry, ly) = hand_rungs(hy, step, slide);
    let right_x = lx + if slide { 0.75 * width } else { 0.0 };
    let left_x = lx - width * if slide { 1.0 } else { 0.5 };
    for (n, (side, target)) in [
        (RIGHT, Vec2::new(right_x, ry + top)),
        (LEFT, Vec2::new(left_x, ly + top)),
    ]
    .into_iter()
    .enumerate()
    {
        if aims && anim.hand.controls_pose[n] && mv.y.abs() <= 0.01 {
            continue;
        }
        let hand = climbing_limb(rd, side.hand).or_else(|| climbing_limb(rd, side.arm));
        if let Some(h) = hand {
            move_limb(
                cx.solver,
                &rd.limbs[h],
                target,
                g.climb_hand_move_force,
                false,
            );
            torque(cx.solver, rd.limbs[h].body, 2.0 * dir);
        }
    }
    // 8. Feet.
    let mut fy = bottom + chff - 2.7 * step - top;
    if fast {
        fy += step;
    }
    let fx = lx - 0.05 * dir;
    let legs_complete = [
        LimbType::LeftFoot,
        LimbType::RightFoot,
        LimbType::LeftLeg,
        LimbType::RightLeg,
    ]
    .iter()
    .all(|&t| climbing_limb(rd, t).is_some());
    if fy > -height - 0.2 && legs_complete {
        let (lfy, rfy) = foot_rungs(fy, step, slide);
        let left_target = Vec2::new(if slide { fx - 0.5 * width } else { fx }, lfy + top);
        let right_target = Vec2::new(fx, rfy + top);
        let hip_ref = climbing_limb(rd, LimbType::Waist)
            .or_else(|| climbing_limb(rd, LimbType::Torso))
            .or_else(|| rd.main_limb())
            .map(|i| pose(cx.solver, rd.limbs[i].body).angle);
        for (n, (side, target)) in [(LEFT, left_target), (RIGHT, right_target)]
            .into_iter()
            .enumerate()
        {
            let (Some(foot), Some(shin)) =
                (climbing_limb(rd, side.foot), climbing_limb(rd, side.shin))
            else {
                continue;
            };
            let leg_angle = pose(cx.solver, rd.limbs[shin].body).angle;
            if hip_ref.is_some_and(|r| (leg_angle - r).abs() > PI) {
                continue;
            }
            move_limb(
                cx.solver,
                &rd.limbs[foot],
                target,
                g.climb_foot_move_force,
                true,
            );
            if anim.climb_feet[n].is_some_and(|last| (last - target.y).abs() > step) {
                step_event(cx, ch, foot, true);
            }
            anim.climb_feet[n] = Some(target.y);
            torque(cx.solver, rd.limbs[shin].body, -8.0 * dir);
        }
    }
    // 9. Collider lift.
    let mf = 0.8 + (PI * hy / step).sin().abs();
    let mut f = Vec2::new(0.0, mv.y * mf);
    if !rd.in_water {
        f.y += 0.3 * mf;
    }
    if cp.y > top {
        f.y = f.y.min(0.0);
    }
    // Only over a stand floor found by the last floor recompute whose
    // category is neither Stairs nor Platform (`animation.md` §10 step 9):
    // without one, `stand_on_floor_y` belongs to a floor that is gone (a
    // hatch that opened under the climber) and would hold it in mid-air.
    let solid_floor = rd
        .floor_fixture
        .and_then(|fh| cx.solver.fixture(fh))
        .is_some_and(|fx| fx.filter().categories & (category::PLATFORM | category::STAIRS) == 0);
    if solid_floor {
        let min_h = chff / 2.0 + c.height;
        if cp.y < rd.stand_on_floor_y + min_h {
            f.y = clamp_lo_wins((rd.stand_on_floor_y + min_h - cp.y) * 5.0, f.y, 1.0);
        }
    }
    let m = super::anim::mass(cx.solver, c.body);
    // From outside the climber is carried along with the submarine.
    let carried = ladder
        .sub
        .filter(|_| rd.hull.is_none())
        .map_or(Vec2::ZERO, |s| cx.env.sub(s).velocity);
    apply_capped_force(
        cx.solver,
        c.body,
        mul(mul(f, 20.0) + mul(carried, 50.0), m),
        64.0,
    );
    // 10. Head (humanoids).
    if ch.humanoid
        && let Some(head) = head
    {
        if aims {
            super::humanoid::look_at_cursor(cx, ch, rd, params.common.head_torque);
            return;
        }
        let hp = pose(cx.solver, rd.limbs[head].body).position;
        let used = anim
            .hand
            .used
            .filter(|_| anim.state == AnimState::UsingItemWhileClimbing);
        let target = if let Some(u) = used {
            let d = Vec2::new(
                (u[0] - o[0]) * DISPLAY_TO_SIM - hp.x,
                (u[1] - o[1]) * DISPLAY_TO_SIM - hp.y,
            );
            super::anim::wrap_pi(super::anim::angle_of(mul(d, dir)) - FRAC_PI_4 * dir)
        } else if tm.y < 0.0 {
            0.0
        } else {
            FRAC_PI_4 * dir
        };
        rotate(
            cx.solver,
            rd.limbs[head].body,
            target,
            params.common.head_torque,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn rungs_alternate_and_truncate_toward_zero() {
        // Walk step 0.30 m: hands snap to multiples of 0.6, the left one
        // offset by a step.
        let (r, l) = hand_rungs(-0.95, 0.3, false);
        assert!(close(r, -0.6) && close(l, -0.9), "{r} {l}");
        let (r, l) = hand_rungs(-1.25, 0.3, false);
        assert!(close(r, -1.2) && close(l, -0.9), "{r} {l}");
        // Sliding: both one step above.
        let (r, l) = hand_rungs(-1.0, 0.3, true);
        assert!(close(r, -0.7) && close(l, -0.7));
        let (lf, rf) = foot_rungs(-1.9, 0.3, false);
        assert!(close(lf, -1.5) && close(rf, -1.8), "{lf} {rf}");
    }
}
