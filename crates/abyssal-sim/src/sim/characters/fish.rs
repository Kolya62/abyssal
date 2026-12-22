// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The fish animation controller used by every non-humanoid (first pass of
//! [`crate::sim::TickSet::Animation`]).
//!
//! Rules: docs/specs/animation.md §16 (update, swimming, walking, flip and
//! mirror, death wiggle, leg penalty), §10 (ladders, shared).
//!
//! Hooks: AI (reverse flag, flip permission, aiming), dragging and eating
//! (§16.8), the editor test pose, health penalties and status-effect speed
//! multipliers.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use abyssal_content::characters::{AnimationDetail, LimbType};
use abyssal_core::perlin::noise_map;
use abyssal_physics::{BodyType, NoListener, Vec2};

use super::Character;
use super::anim::{
    AnimState, Animator, angle_of, constant_torque, enable_pull, glue_limbs, inverse_lerp, lerp,
    lerp_v, mass, move_limb, near, place_limb, placement_mask, pull_target, reachable, rotate,
    set_pull_target, shortest, smooth, smooth_v, step_event, torque, wrap_pi, wrap_two_pi,
};
use super::humanoid::{refresh_heights, step_lift};
use super::math::{dot, len, mul, normalize};
use super::ragdoll::{Ragdoll, apply_capped_force, enabled, pose, set_pose, velocity, warn_err};
use super::update::{Cx, sign};

/// `rotateNoWrap` (§16.1): shift by whole turns to within 2π of the
/// reference angle, then rotate without wrapping.
fn rotate_no_wrap(
    cx: &mut Cx<'_>,
    body: abyssal_physics::BodyHandle,
    target: f32,
    reference: f32,
    k: f32,
) {
    let mut t = target;
    for _ in 0..64 {
        if reference - t > TAU {
            t += TAU;
        } else if reference - t < -TAU {
            t -= TAU;
        } else {
            break;
        }
    }
    rotate(cx.solver, body, t, k, false);
}

/// One fish controller update (§16.2).
/// `holding`: it drags or eats somebody, which the caller does next.
pub(crate) fn update(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll, holding: bool) {
    if !ch.enabled || ch.removed {
        return;
    }
    // 1. Settle delay.
    if cx.time - rd.anim.created_at < 0.1 {
        return;
    }
    // 2.
    if rd.frozen {
        return;
    }
    if rd.main_limb().is_none() {
        rd.anim.aiming = false;
        return;
    }
    let mut anim = std::mem::take(&mut rd.anim);
    if anim.disabled.len() != rd.limbs.len() {
        anim.clear_disabled(rd.limbs.len());
    }
    run(cx, ch, rd, &mut anim, holding);
    rd.anim = anim;
}

fn run(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll, anim: &mut Animator, holding: bool) {
    let dt = cx.dt;
    refresh_heights(anim, false, rd);
    // 3.
    constant_torque(cx.solver, ch, rd, anim);
    super::blink::animate(cx.solver, rd, dt);
    // 4. No ropes yet.
    rd.levitating = !anim.state.climbing();
    // 5. Cannot move.
    let can_walk = rd.params.can_walk;
    if (!rd.in_water && !can_walk) || !ch.input_allowed() {
        rd.controls_movement(cx.solver);
        if !ch.alive && anim.death_timer < 5.0 {
            anim.death_timer += dt;
            death_wiggle(cx, rd, anim);
        } else if !rd.in_water && !can_walk && ch.input_allowed() {
            death_wiggle(cx, rd, anim);
        }
        anim.aiming = false;
        return;
    }
    anim.death_timer = 0.0;
    // 6.
    reenable_collider(cx, rd);
    // 7. Timed picking is an item hook. 8.
    if anim.state != AnimState::UsingItem {
        rd.reset_pull_joints(cx.solver);
    }
    // 9. Impact stun (no return).
    if ch.strongest_impact > 0.0 {
        let impact = ch.strongest_impact;
        ch.strongest_impact = 0.0;
        let stun = if ch.stun > 5.0 {
            ch.stun
        } else {
            (0.5 * impact).clamp(ch.stun, 5.0)
        };
        if ch.set_stun(stun, false, dt) {
            rd.reset_pull_joints(cx.solver);
        }
    }
    // 10. Aiming is an AI hook. 11.
    if anim.state.climbing() {
        super::ladder::climb(cx, ch, rd, anim);
    }
    // 12. Locomotion.
    let collider = rd.collider().map(|c| c.body);
    if rd.in_water && !rd.force_standing {
        if let Some(c) = collider {
            warn_err("rotation", cx.solver.set_fixed_rotation(c, false));
        }
        swim(cx, rd, anim);
    } else if can_walk && (rd.hull.is_some() || rd.force_standing) {
        let stand_angle = anim.current(false, rd).and_then(|p| match &p.detail {
            AnimationDetail::FishGrounded(_, fg) => Some(fg.collider_stand_angle),
            _ => None,
        });
        if let (Some(a), Some(c)) = (stand_angle, collider) {
            let target = a * rd.dir;
            let e = shortest(pose(cx.solver, c).angle, target);
            if e.abs() > 0.001 {
                warn_err("rotation", cx.solver.set_fixed_rotation(c, false));
                warn_err("rotation", cx.solver.set_angular_velocity(c, e * 60.0));
            } else {
                warn_err("rotation", cx.solver.set_fixed_rotation(c, true));
            }
            if !anim.state.climbing() {
                walk(cx, ch, rd, anim);
            }
        }
    }
    // 13. While it holds somebody it does not turn.
    if holding {
        anim.aiming = false;
        anim.clear_disabled(rd.limbs.len());
        return;
    }
    // 15. Simple physics.
    if rd.simple_physics {
        glue_limbs(cx.solver, rd);
        return;
    }
    // 16. Target direction (the AI allows flipping; aiming is a hook).
    if !anim.aiming {
        target_direction(cx, rd, anim);
    }
    // 17.
    flip_state(cx, rd, anim);
    // 18.
    anim.aiming = false;
    anim.clear_disabled(rd.limbs.len());
}

/// §16.2 step 6.
fn reenable_collider(cx: &mut Cx<'_>, rd: &mut Ragdoll) {
    let Some(c) = rd.collider().cloned() else {
        return;
    };
    if enabled(cx.solver, c.body) {
        return;
    }
    let Some(main) = rd.main_limb() else {
        return;
    };
    let cp = pose(cx.solver, c.body).position;
    let y = if rd.in_water {
        pose(cx.solver, rd.limbs[main].body).position.y
    } else {
        let (low, high) = rd
            .limbs
            .iter()
            .filter(|l| !l.severed)
            .map(|l| pose(cx.solver, l.body).position.y)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), y| {
                (lo.min(y), hi.max(y))
            });
        if low.is_finite() {
            (low + c.radius + c.height / 2.0).max(cp.y).min(high)
        } else {
            cp.y
        }
    };
    let active = rd.active_collider;
    if let Some(col) = rd.colliders.get_mut(active) {
        set_pose(cx.solver, col.body, &mut col.prev, Vec2::new(cp.x, y), 0.0);
        warn_err(
            "collider",
            cx.solver.set_enabled(col.body, true, &mut NoListener),
        );
    }
}

/// The main limb's target angle of the current params × Dir (§16.3 step 6).
fn main_angle(rd: &Ragdoll, main: usize, head_angle: f32, torso_angle: f32) -> f32 {
    let a = match rd.limbs[main].limb_type {
        LimbType::Torso if !torso_angle.is_nan() => torso_angle,
        LimbType::Head if !head_angle.is_nan() => head_angle,
        _ => 0.0,
    };
    a * rd.dir
}

/// Limbs the tail angle applies to: those flagged `applytailangle` (all
/// types when `any_type`, else Tail limbs), or the first Tail limb.
fn tail_limbs(rd: &Ragdoll, any_type: bool) -> Vec<usize> {
    let flagged: Vec<usize> = rd
        .limbs
        .iter()
        .filter(|l| !l.severed && (any_type || l.limb_type == LimbType::Tail))
        .filter(|l| {
            rd.params
                .limbs
                .iter()
                .any(|p| p.id as usize == l.id && p.apply_tail_angle)
        })
        .map(|l| l.id)
        .collect();
    if flagged.is_empty() {
        rd.limb_of_type(LimbType::Tail).into_iter().collect()
    } else {
        flagged
    }
}

/// §16.3: swimming.
fn swim(cx: &mut Cx<'_>, rd: &mut Ragdoll, anim: &mut Animator) {
    let Some(params) = anim.current(false, rd).cloned() else {
        return;
    };
    let AnimationDetail::FishSwim(sw, fs) = &params.detail else {
        return;
    };
    let common = &params.common;
    let Some(c) = rd.collider().map(|c| c.body) else {
        return;
    };
    // 1.
    rd.movement = rd.target_movement;
    let movement = rd.movement;
    let moving = movement.length_squared() > 0.00001;
    // 2.
    let cp = pose(cx.solver, c);
    let mut t = 0.5;
    if moving && !rd.simple_physics && fs.rotate_towards_movement {
        let forward = Vec2::new(-cp.angle.sin(), cp.angle.cos());
        let d = dot(forward, normalize(movement));
        if d < 0.0 {
            t = ((1.0 + d) / 10.0).clamp(0.01, 0.1);
        }
    }
    if cx
        .solver
        .body(c)
        .is_some_and(|b| b.body_type() == BodyType::Dynamic)
    {
        let v = velocity(cx.solver, c);
        warn_err(
            "velocity",
            cx.solver.set_linear_velocity(c, lerp_v(v, movement, t)),
        );
    }
    // 3.
    if rd.simple_physics {
        return;
    }
    // 4.
    let Some(main) = rd.main_limb() else {
        return;
    };
    enable_pull(cx.solver, &rd.limbs[main]);
    // 5. Not moving (aiming is a hook).
    if !moving && !fs.update_animation_when_not_moving {
        anim.walk_pos = smooth(anim.walk_pos, FRAC_PI_2, 5.0 * cx.dt);
        set_pull_target(cx.solver, &rd.limbs[main], cp.position);
        return;
    }
    // 6. Moving; the AI's reverse flag swims backwards.
    let m = if anim.ai_reverse {
        Vec2::new(-movement.x, -movement.y)
    } else {
        movement
    };
    let dir = rd.dir;
    let sm = anim.speed_multiplier;
    let main_body_angle = pose(cx.solver, rd.limbs[main].body).angle;
    let main_target = main_angle(rd, main, common.head_angle, common.torso_angle);
    let mut mu = angle_of(m) - FRAC_PI_2;
    mu = near(mu + main_target, main_body_angle) - main_target;
    let torso = rd.limb_of_type(LimbType::Torso);
    let head = rd.limb_of_type(LimbType::Head);
    if fs.rotate_towards_movement {
        rotate(cx.solver, c, mu, sw.steer_torque * sm, true);
        if let Some(t) = torso
            && !common.torso_angle.is_nan()
        {
            let target = mu + common.torso_angle * dir;
            rotate_no_wrap(
                cx,
                rd.limbs[t].body,
                target,
                main_body_angle,
                common.torso_torque,
            );
        }
        if let Some(h) = head
            && !common.head_angle.is_nan()
        {
            let target = mu + common.head_angle * dir;
            rotate_no_wrap(
                cx,
                rd.limbs[h].body,
                target,
                main_body_angle,
                common.head_torque,
            );
        }
        if !fs.tail_angle.is_nan() {
            let main_is_target = match rd.limbs[main].limb_type {
                LimbType::Torso => !common.torso_angle.is_nan(),
                LimbType::Head => !common.head_angle.is_nan(),
                _ => false,
            };
            for i in tail_limbs(rd, true) {
                let mut k = fs.tail_torque;
                if main_is_target && fs.tail_torque_multiplier > 1.0 {
                    let tail_angle = pose(cx.solver, rd.limbs[i].body).angle;
                    let x = (main_body_angle - tail_angle).abs()
                        - (main_target * dir - fs.tail_angle).abs();
                    k *= lerp(
                        1.0,
                        fs.tail_torque_multiplier,
                        inverse_lerp(0.0, FRAC_PI_2, x),
                    );
                }
                let target = mu + fs.tail_angle * dir;
                rotate_no_wrap(cx, rd.limbs[i].body, target, main_body_angle, k);
            }
        }
    } else {
        mu = if dir > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 };
        if anim.ai_reverse {
            mu = wrap_two_pi(mu - PI);
        }
        let collider_target = match rd.limbs[main].limb_type {
            LimbType::Head if !common.head_angle.is_nan() => Some(common.head_angle * dir),
            LimbType::Torso if !common.torso_angle.is_nan() => Some(common.torso_angle * dir),
            _ => None,
        };
        if let Some(a) = collider_target {
            rotate(cx.solver, c, a, sw.steer_torque * sm, true);
        }
        if let Some(t) = torso
            && !common.torso_angle.is_nan()
        {
            let k = common.torso_torque;
            rotate(
                cx.solver,
                rd.limbs[t].body,
                common.torso_angle * dir,
                k,
                true,
            );
        }
        if let Some(h) = head
            && !common.head_angle.is_nan()
        {
            let k = common.head_torque;
            rotate(
                cx.solver,
                rd.limbs[h].body,
                common.head_angle * dir,
                k,
                true,
            );
        }
        if !fs.tail_angle.is_nan() {
            for i in tail_limbs(rd, false) {
                let k = fs.tail_torque;
                rotate(cx.solver, rd.limbs[i].body, fs.tail_angle * dir, k, true);
            }
        }
    }
    // Wave.
    let lw = (fs.wave_length * rd.params.joint_scale).abs();
    let amp = (fs.wave_amplitude * sm).abs();
    let waving = lw > 0.0 && amp > 0.0;
    if waving {
        anim.walk_pos = wrap_two_pi(anim.walk_pos - len(m) / lw);
    }
    let collider_on = enabled(cx.solver, c);
    for i in 0..rd.limbs.len() {
        let l = &rd.limbs[i];
        if l.severed {
            continue;
        }
        let Some(lp) = rd.params.limbs.iter().find(|p| p.id as usize == l.id) else {
            continue;
        };
        if matches!(l.limb_type, LimbType::LeftFoot | LimbType::RightFoot)
            && let Some(&(_, a)) = fs.foot_angles.iter().find(|(id, _)| *id as usize == l.id)
        {
            let target = mu + a * dir;
            rotate_no_wrap(cx, l.body, target, main_body_angle, common.foot_torque);
        }
        if (l.limb_type == LimbType::Tail || lp.apply_sine_movement) && waving {
            let t = (anim.walk_pos * lp.sine_frequency_multiplier).sin()
                * l.mass
                * amp
                * lp.sine_amplitude_multiplier;
            torque(cx.solver, l.body, t);
        }
        if lp.steer_force > 0.0 && collider_on {
            let f = mul(movement, lp.steer_force * l.mass * sm.max(1.0));
            let at = super::anim::pull_point(cx.solver, l);
            if f.is_valid() {
                warn_err("steer force", cx.solver.apply_force(l.body, f, at));
            }
        }
    }
    // Main limb pull target.
    let main_l = &rd.limbs[main];
    let b = pull_target(cx.solver, main_l).unwrap_or(cp.position);
    let diff = b - pose(cx.solver, main_l.body).position;
    let snap = diff.length_squared() > 10.0;
    let new_b = if fs.use_sine_movement {
        smooth_v(
            b,
            cp.position,
            if snap { 1.0 } else { anim.walk_pos.sin().abs() },
        )
    } else {
        lerp_v(b, cp.position, if snap { 1.0 } else { 0.5 })
    };
    set_pull_target(cx.solver, main_l, new_b);
    // 7.
    if let Some(l0) = rd.limbs.first() {
        rd.floor_y = pose(cx.solver, l0.body).position.y;
    }
}

/// §16.4: walking monsters.
fn walk(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, anim: &mut Animator) {
    let Some(params) = anim.current(false, rd).cloned() else {
        return;
    };
    let AnimationDetail::FishGrounded(g, fg) = &params.detail else {
        return;
    };
    let common = &params.common;
    let Some(c) = rd.collider().map(|c| c.body) else {
        return;
    };
    let Some(main) = rd.main_limb() else {
        return;
    };
    let js = rd.params.joint_scale;
    let dir = rd.dir;
    // 1.
    rd.movement = smooth_v(rd.movement, rd.target_movement, 0.2);
    // 2.
    if rd.on_ground
        && cx
            .solver
            .body(c)
            .is_some_and(|b| b.body_type() == BodyType::Dynamic)
    {
        let v = velocity(cx.solver, c);
        let new = Vec2::new(rd.movement.x, if v.y > 0.0 { v.y * 0.5 } else { v.y });
        warn_err("velocity", cx.solver.set_linear_velocity(c, new));
    }
    // 3.
    if rd.simple_physics {
        return;
    }
    // 4.
    let bottom = rd.collider_bottom(cx.solver, ch.upright());
    // 5.
    let main_pose = pose(cx.solver, rd.limbs[main].body);
    let main_target = main_angle(rd, main, common.head_angle, common.torso_angle);
    let mu = near(0.0, main_pose.angle - main_target);
    // 6.
    let tmx = rd.target_movement.x;
    let lift = step_lift(g, anim.walk_pos, dir, tmx);
    // 7. Limp.
    let p = anim.penalties.legs;
    let limp = if p > 0.0 {
        anim.walk_pos.cos().abs() * p * tmx.abs().min(0.3) * dir
    } else {
        0.0
    };
    // 8. Torso.
    let torso = rd.limb_of_type(LimbType::Torso);
    if let Some(t) = torso {
        if !common.torso_angle.is_nan() {
            let target = mu + common.torso_angle * dir;
            rotate_no_wrap(
                cx,
                rd.limbs[t].body,
                target,
                main_pose.angle,
                common.torso_torque,
            );
        }
        let h = g.torso_position * js;
        if !h.is_nan() && fg.torso_move_force > 0.0 {
            let tp = pose(cx.solver, rd.limbs[t].body).position;
            let x = if t == main { bottom.x + limp } else { tp.x };
            let target = Vec2::new(x, bottom.y + h + lift);
            move_limb(cx.solver, &rd.limbs[t], target, fg.torso_move_force, false);
            set_pull_target(cx.solver, &rd.limbs[t], target);
        }
    }
    // 9. Head.
    if let Some(hd) = rd.limb_of_type(LimbType::Head) {
        let turned = !common.head_angle.is_nan() && hd != main;
        if turned {
            let target = mu + common.head_angle * dir;
            rotate_no_wrap(
                cx,
                rd.limbs[hd].body,
                target,
                main_pose.angle,
                common.head_torque,
            );
        }
        let hp = pose(cx.solver, rd.limbs[hd].body).position;
        let backwards = turned && sign(hp.x - main_pose.position.x) != dir;
        let h = g.head_position * js;
        if !h.is_nan() && fg.head_move_force > 0.0 && !backwards {
            let x = if hd == main { bottom.x + limp } else { hp.x };
            let target = Vec2::new(x, bottom.y + h + lift * g.step_lift_head_multiplier);
            move_limb(cx.solver, &rd.limbs[hd], target, fg.head_move_force, false);
            set_pull_target(cx.solver, &rd.limbs[hd], target);
        }
    }
    // 10. Tail.
    if !fg.tail_angle.is_nan() {
        for i in tail_limbs(rd, false) {
            let target = mu + fg.tail_angle * dir;
            let k = fg.tail_torque;
            rotate_no_wrap(cx, rd.limbs[i].body, target, main_pose.angle, k);
        }
    }
    // 11. Cycle from the main limb's velocity.
    let previous = anim.walk_pos;
    let vx = velocity(cx.solver, rd.limbs[main].body).x;
    anim.walk_pos -= vx * common.cycle_speed / js / 100.0;
    // 12.
    let step = Vec2::new(g.step_size[0] * js, g.step_size[1] * js);
    let s = if tmx.abs() > 0.01 {
        Vec2::new(
            anim.walk_pos.cos() * step.x * 3.0,
            anim.walk_pos.sin() * step.y * 2.0,
        )
    } else {
        Vec2::ZERO
    };
    // 13.
    let mv = rd.movement;
    for i in 0..rd.limbs.len() {
        let l = &rd.limbs[i];
        if l.severed {
            continue;
        }
        let Some(lp) = rd.params.limbs.iter().find(|p| p.id as usize == l.id) else {
            continue;
        };
        match l.limb_type {
            LimbType::LeftFoot | LimbType::RightFoot => {
                let lpos = pose(cx.solver, l.body).position;
                let mut base = Vec2::new(lpos.x, bottom.y);
                if lp.ref_joint > -1 {
                    match rd
                        .joints
                        .get(lp.ref_joint as usize)
                        .and_then(|j| j.as_ref())
                        .and_then(|j| cx.solver.joint_anchor_a(j.handle))
                    {
                        Some(a) => base.x = a.x,
                        None => tracing::error!(
                            "animation: limb {} has an invalid refjoint {}",
                            l.id,
                            lp.ref_joint
                        ),
                    }
                }
                base += Vec2::new(
                    lp.step_offset[0] * 0.01 * js * dir,
                    lp.step_offset[1] * 0.01 * js,
                );
                let left = l.limb_type == LimbType::LeftFoot;
                let target = if left {
                    base + Vec2::new(s.x + 0.1 * mv.x, s.y.max(0.0))
                } else {
                    base + Vec2::new(-s.x + 0.1 * mv.x, (-s.y).max(0.0))
                };
                move_limb(cx.solver, l, target, fg.foot_move_force, false);
                let event = if left {
                    previous.sin() > 0.0 && s.y < 0.0
                } else {
                    previous.sin() < 0.0 && s.y > 0.0
                };
                let body = l.body;
                if let Some(&(_, a)) = fg.foot_angles.iter().find(|(id, _)| *id as usize == i) {
                    let target = mu + a * dir;
                    rotate_no_wrap(cx, body, target, main_pose.angle, common.foot_torque);
                }
                if event {
                    step_event(cx, ch, i, false);
                }
            }
            LimbType::LeftLeg | LimbType::RightLeg if fg.leg_torque != 0.0 => {
                torque(cx.solver, l.body, l.mass * fg.leg_torque * dir);
            }
            _ => {}
        }
    }
}

/// §16.2 step 16: the wanted facing.
fn target_direction(cx: &mut Cx<'_>, rd: &Ragdoll, anim: &mut Animator) {
    let tm = rd.target_movement;
    let mirror_swim = anim
        .current(false, rd)
        .is_some_and(|p| matches!(&p.detail, AnimationDetail::FishSwim(_, fs) if fs.mirror));
    if !rd.in_water || mirror_swim {
        if tm.x > 0.1 && tm.x > 0.2 * tm.y.abs() {
            anim.target_dir = 1.0;
        } else if tm.x < -0.1 && tm.x < -0.2 * tm.y.abs() {
            anim.target_dir = -1.0;
        }
    } else if let Some(c) = rd.collider_pose(cx.solver) {
        let mut r = wrap_pi(c.angle).to_degrees();
        if r < 0.0 {
            r += 360.0;
        }
        if r > 20.0 && r < 160.0 {
            anim.target_dir = -1.0;
        } else if r > 200.0 && r < 340.0 {
            anim.target_dir = 1.0;
        }
    }
}

/// Flip-relevant fields of the current params: (flip, delay, cooldown,
/// movement speed, is swim, mirror).
fn flip_params(anim: &Animator, rd: &Ragdoll) -> Option<(bool, f32, f32, f32, bool, bool)> {
    let p = anim.current(false, rd)?;
    let speed = p.common.movement_speed;
    match &p.detail {
        AnimationDetail::FishSwim(_, fs) => Some((
            fs.flip,
            fs.flip_delay,
            fs.flip_cooldown,
            speed,
            true,
            fs.mirror,
        )),
        AnimationDetail::FishGrounded(_, fg) => {
            Some((fg.flip, fg.flip_delay, fg.flip_cooldown, speed, false, true))
        }
        _ => None,
    }
}

/// The flip state machine (§16.6).
fn flip_state(cx: &mut Cx<'_>, rd: &mut Ragdoll, anim: &mut Animator) {
    let Some((flip, delay, cooldown, speed, swim, mirror)) = flip_params(anim, rd) else {
        return;
    };
    if !flip || anim.ai_no_flip {
        return;
    }
    anim.flip_cooldown -= cx.dt;
    if anim.target_dir == rd.dir {
        anim.flip_timer = 0.0;
        return;
    }
    anim.flip_timer += cx.dt;
    let mut required = speed / 2.0;
    if rd.hull.is_some() {
        required /= 2.0;
    }
    let Some(main) = rd.main_limb() else {
        return;
    };
    let fast = velocity(cx.solver, rd.limbs[main].body).x.abs() > required;
    let tm = rd.target_movement;
    let horizontal = tm.x.abs() > tm.y.abs();
    let backwards = anim.moving_backwards(false, rd);
    if anim.flip_timer > delay && anim.flip_cooldown <= 0.0 && ((fast && horizontal) || backwards) {
        // Mirror on land, or with swim params that mirror.
        let lerp = anim.params(anim.swim_type(rd)).is_none_or(
            |p| !matches!(&p.detail, AnimationDetail::FishSwim(_, f) if !f.mirror_lerp),
        );
        let mirror = !swim || mirror;
        flip_fish(cx, rd, swim, mirror, lerp);
        anim.flip_timer = 0.0;
        anim.flip_cooldown = cooldown;
    }
}

/// Whether the sprite sheet is horizontal (§16.6): (45°, 135°) or (255°,
/// 315°).
fn horizontal_sheet(orientation: f32) -> bool {
    (orientation > 45.0 && orientation < 135.0) || (orientation > 255.0 && orientation < 315.0)
}

/// The flip itself and the mirror (§16.6).
/// `glide`: the drawn body follows softly.
fn flip_fish(cx: &mut Cx<'_>, rd: &mut Ragdoll, swim: bool, mirror: bool, glide: bool) {
    rd.flip(cx.solver);
    let horizontal = horizontal_sheet(rd.params.spritesheet_orientation);
    let dir = rd.dir;
    if horizontal && swim {
        for l in &mut rd.limbs {
            // Legs mirror, but turn only with their own `flip`.
            if l.severed || !l.flips {
                continue;
            }
            let p = pose(cx.solver, l.body);
            set_pose(
                cx.solver,
                l.body,
                &mut l.prev,
                p.position,
                p.angle + PI * dir,
            );
        }
    }
    if !mirror {
        return;
    }
    // Mirror about the centre of mass.
    let centre = rd.center_of_mass(cx.solver);
    let mask = placement_mask(true);
    for i in 0..rd.limbs.len() {
        let l = &rd.limbs[i];
        if l.severed {
            continue;
        }
        let p = pose(cx.solver, l.body);
        let angle = if l.mirrors {
            if horizontal && swim {
                -(p.angle + PI)
            } else {
                -p.angle
            }
        } else {
            p.angle
        };
        let position = Vec2::new(2.0 * centre.x - p.position.x, p.position.y);
        let l = &mut rd.limbs[i];
        if glide {
            let target = reachable(cx.solver, centre, position, mask);
            set_pose(cx.solver, l.body, &mut l.prev, target, angle);
            l.glide.start(p, l.prev);
        } else {
            place_limb(cx.solver, l, centre, position, angle, mask);
        }
        l.glide.factor = Some(0.8);
    }
}

/// §16.7: the death wiggle.
fn death_wiggle(cx: &mut Cx<'_>, rd: &Ragdoll, anim: &mut Animator) {
    let s = 1.0 - anim.death_timer / 5.0;
    let w = anim.walk_pos;
    let noise = (noise_map().sample(w * 0.002, w * 0.003) - 0.5) * 5.0;
    let main = rd.main_limb();
    let head = super::anim::limb_any(rd, LimbType::Head);
    let count = |i: usize| rd.connected(i).iter().filter(|&&b| b).count();
    let base = match head {
        Some(h) => {
            let mut base = if main == Some(h) && count(h) == 1 {
                None
            } else {
                Some(h)
            };
            if let Some(t) = super::anim::limb_any(rd, LimbType::Torso)
                && count(t) > count(h)
            {
                base = Some(t);
            }
            base
        }
        None => match rd.limb_of_type(LimbType::Torso) {
            Some(t) => Some(t),
            None => return,
        },
    };
    let set = base.map_or_else(|| vec![false; rd.limbs.len()], |b| rd.connected(b));
    let tail = rd.limb_of_type(LimbType::Tail);
    let dir = rd.dir;
    if let Some(b) = base {
        let l = &rd.limbs[b];
        let t = l.mass.max(0.0).sqrt() * dir * (w.sin() + noise) * 30.0 * s;
        torque(cx.solver, l.body, t);
    }
    if let Some(t) = tail
        && set.get(t).copied().unwrap_or(false)
    {
        let l = &rd.limbs[t];
        let tq = l.mass.max(0.0).sqrt() * -dir * (w.sin() + noise) * 30.0 * s;
        torque(cx.solver, l.body, tq);
    }
    anim.walk_pos += cx.dt * 10.0 * s;
    let centre = rd.center_of_mass(cx.solver);
    let w = anim.walk_pos;
    for (i, l) in rd.limbs.iter().enumerate() {
        if !set.get(i).copied().unwrap_or(false)
            || Some(i) == tail
            || l.limb_type == LimbType::Head
            || l.severed
            || !enabled(cx.solver, l.body)
        {
            continue;
        }
        let m = mass(cx.solver, l.body);
        let offset = centre - pose(cx.solver, l.body).position;
        if m <= 0.0 || !offset.is_valid() {
            tracing::error!("animation: invalid limb {} in the death wiggle", l.id);
            anim.death_timer = 5.0;
            return;
        }
        let f = mul(offset, w.sin() * m.sqrt() * 30.0 * s);
        apply_capped_force(cx.solver, l.body, f, 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_sheets_use_255_not_225() {
        assert!(horizontal_sheet(90.0));
        assert!(!horizontal_sheet(240.0));
        assert!(horizontal_sheet(270.0));
        assert!(!horizontal_sheet(180.0));
    }

    #[test]
    fn hammerhead_wave_step() {
        // §20.2: 8 m/s over a 145 px wavelength at jointscale 1.
        let w = wrap_two_pi(0.0 - 8.0 / 145.0);
        assert!((TAU - w - 0.055_172).abs() < 1e-5);
        // Collider lerp with t = 0.5.
        let v = lerp_v(Vec2::new(6.0, 0.0), Vec2::new(8.0, 0.0), 0.5);
        assert_eq!(v, Vec2::new(7.0, 0.0));
    }
}
