// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The humanoid animation controller (first pass of
//! [`crate::sim::TickSet::Animation`]).
//!
//! Rules: docs/specs/animation.md §5 (update order), §6 (standing and
//! walking), §8 (simple standing), §9 (swimming), §11 (falling prone), §12.3
//! (looking at the cursor), §15 (flipping). Ladders are in [`super::ladder`].
//!
//! Dragging and CPR: [`super::drag`], [`super::cpr`]
//! (`cpr-and-dragging.md` §3, §4).
//!
//! Hooks (no code yet behind them): items (use, hold, aim,
//! pose-controlling controllers), ropes, the editor test
//! pose. Injuries and temporary animations: [`super::slowdown`].

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use abyssal_content::characters::{
    AnimationDetail, AnimationType, GroundedAnimation, HumanoidGrounded, LimbType,
};
use abyssal_physics::{NoListener, Vec2};

use super::anim::{
    Animator, LEFT, NEARLY_ZERO, PRONE_ALL, PRONE_LEGS, RIGHT, Side, constant_torque, enable_pull,
    fall_prone, foot_ik, glue_limbs, hand_ik, inverse_lerp, lerp, lerp_v, limb_any, mass,
    move_limb, omega, place_limb, placement_mask, pull, rotate, rotate_v, set_pull_target,
    shortest, smooth, smooth_v, step_event, torque, up, wrap_pi,
};
use super::drag::{Held, PassResult};
use super::math::{dot, len, mul, normalize};
use super::ragdoll::{Ragdoll, enabled, pose, reset_dynamics, set_pose, velocity, warn_err};
use super::update::{Cx, sign};
use super::{Character, DISPLAY_TO_SIM};
use bevy_ecs::prelude::Entity;

/// One humanoid controller update (§5). `held`: the character this one
/// holds, lent for the drag step and CPR (`cpr-and-dragging.md` §3, §4).
pub(crate) fn update(
    cx: &mut Cx<'_>,
    me: Entity,
    ch: &mut Character,
    rd: &mut Ragdoll,
    held: Option<&mut Held<'_>>,
    out: &mut PassResult,
) {
    // 1.
    if !ch.enabled || ch.removed || rd.frozen || rd.main_limb().is_none() {
        return;
    }
    let mut anim = std::mem::take(&mut rd.anim);
    if anim.disabled.len() != rd.limbs.len() {
        anim.clear_disabled(rd.limbs.len());
    }
    run(cx, me, ch, rd, &mut anim, held, out);
    rd.anim = anim;
}

/// Head and torso heights from the current grounded parameters (§3.4).
pub(crate) fn refresh_heights(anim: &Animator, humanoid: bool, rd: &mut Ragdoll) {
    let js = rd.params.joint_scale;
    let g = anim
        .params(anim.grounded_type(humanoid, rd))
        .and_then(|p| p.grounded());
    let set = |v: f32| (!v.is_nan()).then_some(v * js);
    rd.head_height = g.and_then(|g| set(g.head_position));
    rd.torso_height = g.and_then(|g| set(g.torso_position));
}

fn run(
    cx: &mut Cx<'_>,
    me: Entity,
    ch: &mut Character,
    rd: &mut Ragdoll,
    anim: &mut Animator,
    mut held: Option<&mut Held<'_>>,
    out: &mut PassResult,
) {
    let dt = cx.dt;
    refresh_heights(anim, true, rd);
    // 2.
    constant_torque(cx.solver, ch, rd, anim);
    super::blink::animate(cx.solver, rd, dt);
    rd.levitating = true;
    // 3.
    let can_move = ch.can_move(rd);
    if rd.on_ground && can_move {
        let forced_other = anim.forced.is_some_and(|t| t != AnimationType::Crouch);
        if anim.state.climbing() || forced_other {
            anim.crouching = false;
        }
        let want = usize::from(anim.crouching && !anim.swimming);
        if want != rd.active_collider && want < rd.colliders.len() {
            super::switch_collider(cx, rd, want);
        }
    }
    // 4. Impact stun.
    if ch.strongest_impact > 0.0 {
        let stun = (0.5 * ch.strongest_impact).min(5.0);
        ch.strongest_impact = 0.0;
        if ch.set_stun(stun, false, dt) {
            rd.reset_pull_joints(cx.solver);
        }
        return;
    }
    // 5. Dead.
    if ch.alive {
        anim.death_timer = 0.0;
    } else if anim.death_timer < 5.0 {
        anim.death_timer += dt;
        let s = 1.0 - anim.death_timer / 5.0;
        fall_prone(cx.solver, rd, anim, s, PRONE_ALL);
    }
    // 6. Cannot move.
    if !can_move {
        if rd.on_ground && anim.fall_timer < 1.0 {
            anim.fall_timer += dt;
            fall_prone(cx.solver, rd, anim, 1.0, PRONE_ALL);
        }
        rd.controls_movement(cx.solver);
        return;
    }
    anim.fall_timer = 0.0;
    // 7.
    reenable_collider(cx, rd);
    // 8.
    collider_rotation(cx, rd, anim.swimming);
    // 9. A held character keeps the joints its holder pulls.
    if !rd.dragged {
        if rd.hands_locked() {
            hands_behind_back(cx, rd, anim);
        }
        match anim.state {
            s if !s.using_item() => rd.reset_pull_joints(cx.solver),
            super::anim::AnimState::UsingItemWhileClimbing => reset_lower_body(cx, rd),
            _ => {}
        }
    }
    // 10. Simple physics.
    if rd.simple_physics {
        if anim.state.climbing() {
            super::ladder::climb(cx, ch, rd, anim);
        } else {
            simple_stand(cx, rd);
        }
        if cx.time > anim.flip_lock_until && anim.target_dir != rd.dir {
            flip(cx, rd, anim);
        }
        glue_limbs(cx.solver, rd);
        return;
    }
    // 11. Dragging (`cpr-and-dragging.md` §3); CPR timers.
    if let Some(h) = held.as_deref_mut()
        && !super::drag::humanoid_step(cx, me, rd, anim, h, out)
    {
        held = None;
    }
    if anim.state != super::anim::AnimState::Cpr {
        anim.cpr_timer = 0.0;
        anim.cpr_pump_timer = 0.0;
    }
    // 12. The hands reach for what is being picked up, or hold on to an
    // opened cabinet.
    if let Some(r) = anim.reach
        && (r.picking || !(anim.state.climbing() || anim.state == super::anim::AnimState::Cpr))
    {
        std::mem::swap(&mut rd.anim, anim);
        super::use_item::use_pose(cx.solver, ch, rd, r.allow_movement, r.target, r.motion);
        std::mem::swap(&mut rd.anim, anim);
    }
    // 13.
    if anim.state.climbing() {
        rd.levitating = false;
        super::ladder::climb(cx, ch, rd, anim);
        anim.use_item_timer -= dt;
    } else if anim.state == super::anim::AnimState::Cpr {
        super::cpr::animate(cx, me, ch, rd, anim, held, out);
    } else {
        anim.use_item_timer -= dt;
        if anim.use_item_timer <= 0.0 && anim.state == super::anim::AnimState::UsingItem {
            anim.state = super::anim::AnimState::None;
        }
        anim.swim_lock -= dt;
        if rd.force_standing {
            anim.swimming = false;
        } else if anim.swimming != rd.in_water && anim.swim_lock <= 0.0 {
            anim.swimming = rd.in_water;
            anim.swim_lock = 0.5;
        }
        if anim.swimming {
            swim(cx, ch, rd, anim);
        } else if !anim.hand.seated {
            stand(cx, ch, rd, anim);
        }
    }
    // 14. Nothing is ever stuck in this version (`ragdoll.md` §9.7).
    if cx.time > anim.flip_lock_until && anim.target_dir != rd.dir {
        flip(cx, rd, anim);
    }
    // 15. The placement flags are copied ("is aiming") and cleared
    // (`holdable.md` §6.7).
    anim.clear_disabled(rd.limbs.len());
    anim.was_aiming = anim.aiming;
    anim.was_melee_aiming = anim.melee_aiming;
    anim.aiming = false;
    anim.melee_aiming = false;
}

/// §5 step 9: locked hands are held together behind the waist.
fn hands_behind_back(cx: &mut Cx<'_>, rd: &Ragdoll, anim: &mut Animator) {
    let Some(waist) = rd
        .limb_of_type(LimbType::Waist)
        .or_else(|| rd.limb_of_type(LimbType::Torso))
    else {
        return;
    };
    let p = pose(cx.solver, rd.limbs[waist].body);
    // Matches original behaviour: the offset from the waist (m).
    let target = p.position + rotate_v(Vec2::new(-0.3 * rd.dir, -0.2), p.angle);
    let (arm_k, hand_k) = anim.current(true, rd).map_or((1.0, 1.0), |a| {
        (a.common.arm_ik_strength, a.common.hand_ik_strength)
    });
    for t in [LimbType::RightHand, LimbType::LeftHand] {
        let Some(hand) = rd.limb_of_type(t) else {
            continue;
        };
        if let Some(d) = anim.disabled.get_mut(hand) {
            *d = true;
        }
        hand_ik(
            cx.solver,
            rd,
            anim,
            hand,
            target,
            arm_k,
            hand_k,
            f32::INFINITY,
        );
    }
}

/// §5 step 7: re-enables a disabled collider above the limbs.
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
    let cp = pose(cx.solver, c.body);
    let (low, high) = rd
        .limbs
        .iter()
        .filter(|l| !l.severed)
        .map(|l| pose(cx.solver, l.body).position.y)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), y| {
            (lo.min(y), hi.max(y))
        });
    let y = if low.is_finite() {
        (low + c.radius + c.height / 2.0)
            .max(cp.position.y)
            .min(high)
    } else {
        cp.position.y
    };
    let v = velocity(cx.solver, rd.limbs[main].body);
    let active = rd.active_collider;
    if let Some(col) = rd.colliders.get_mut(active) {
        let target = Vec2::new(cp.position.x, y);
        set_pose(cx.solver, col.body, &mut col.prev, target, cp.angle);
        reset_dynamics(cx.solver, col.body);
        warn_err("velocity", cx.solver.set_linear_velocity(col.body, v));
        warn_err(
            "collider",
            cx.solver.set_enabled(col.body, true, &mut NoListener),
        );
    }
}

/// §5 step 8: the collider's rotation.
fn collider_rotation(cx: &mut Cx<'_>, rd: &mut Ragdoll, swimming: bool) {
    let active = rd.active_collider;
    let Some(c) = rd.colliders.get_mut(active) else {
        return;
    };
    let Some(b) = cx.solver.body(c.body) else {
        return;
    };
    let fixed = b.is_fixed_rotation();
    let p = pose(cx.solver, c.body);
    if swimming {
        warn_err("rotation", cx.solver.set_fixed_rotation(c.body, false));
        return;
    }
    let e = shortest(p.angle, 0.0);
    if !fixed {
        if e.abs() > 0.001 {
            warn_err("rotation", cx.solver.set_angular_velocity(c.body, e * 10.0));
        } else {
            warn_err("rotation", cx.solver.set_fixed_rotation(c.body, true));
        }
    } else if e.abs() > 0.001 {
        set_pose(cx.solver, c.body, &mut c.prev, p.position, 0.0);
    }
}

/// §5 step 9 while using an item on a ladder: only the lower body's pull
/// joints are reset.
fn reset_lower_body(cx: &mut Cx<'_>, rd: &Ragdoll) {
    for l in &rd.limbs {
        if !(l.limb_type.is_leg_part() || l.limb_type == LimbType::Waist) {
            continue;
        }
        let Some(j) = l.pull_joint else { continue };
        warn_err("pull joint", cx.solver.set_joint_enabled(j, false));
    }
}

/// §8: simple standing.
fn simple_stand(cx: &mut Cx<'_>, rd: &mut Ragdoll) {
    if rd.movement.x.abs() < 0.005 {
        rd.movement.x = 0.0;
    }
    rd.movement = smooth_v(rd.movement, rd.target_movement, rd.params.movement_lerp);
    let Some(c) = rd.collider().map(|c| c.body) else {
        return;
    };
    let v = velocity(cx.solver, c);
    let new = if rd.in_water {
        rd.movement
    } else if rd.on_ground {
        Vec2::new(rd.movement.x, if v.y > 0.0 { v.y * 0.5 } else { v.y })
    } else {
        return;
    };
    warn_err("velocity", cx.solver.set_linear_velocity(c, new));
}

/// The cursor in the character's space (m).
pub(crate) fn cursor_sim(cx: &Cx<'_>, ch: &Character, rd: &Ragdoll) -> Option<Vec2> {
    let c = ch.cursor?;
    let o = cx.env.sub_position(rd.sub);
    Some(Vec2::new(
        (c[0] - o[0]) * DISPLAY_TO_SIM,
        (c[1] - o[1]) * DISPLAY_TO_SIM,
    ))
}

/// §12.3: turns the head toward the cursor within the neck's limits.
pub(super) fn look_at_cursor(cx: &mut Cx<'_>, ch: &Character, rd: &Ragdoll, head_torque: f32) {
    let Some(cursor) = cursor_sim(cx, ch, rd) else {
        return;
    };
    let Some(head) = rd.limb_of_type(LimbType::Head) else {
        return;
    };
    let hp = pose(cx.solver, rd.limbs[head].body).position;
    let mut target = wrap_pi(super::anim::angle_of(mul(cursor - hp, rd.dir)));
    if let Some(torso) = rd.limb_of_type(LimbType::Torso)
        && let Some((joint, _)) = super::anim::joint_anchor(rd, torso, head, head)
        && let Some(Some(j)) = rd.joints.get(joint)
    {
        let torso = pose(cx.solver, rd.limbs[torso].body).angle;
        target = within_neck(target, torso, [j.lower, j.upper]);
    }
    rotate(cx.solver, rd.limbs[head].body, target, head_torque, true);
}

/// The head's angle within the limits of the neck; only the torso's angle
/// is wrapped, not the limits.
fn within_neck(target: f32, torso: f32, limits: [f32; 2]) -> f32 {
    let [a, b] = limits.map(|l| wrap_pi(torso) + l);
    target.clamp(a.min(b), a.max(b))
}

/// Severed state of a side pair (any left or right limb of the types).
fn any_severed(rd: &Ragdoll, types: [LimbType; 2]) -> bool {
    types
        .iter()
        .any(|&t| limb_any(rd, t).is_some_and(|i| rd.limbs[i].severed))
}

/// The step lift (§6.5): 0 without horizontal target movement.
pub(crate) fn step_lift(g: &GroundedAnimation, walk_pos: f32, dir: f32, target_x: f32) -> f32 {
    if target_x == 0.0 {
        return 0.0;
    }
    let mut offset = PI * g.step_lift_offset;
    if dir < 0.0 {
        offset += PI * g.step_lift_frequency;
    }
    (walk_pos * dir * g.step_lift_frequency + offset).sin() * g.step_lift_amount / 100.0
}

/// The phase advance of one walking tick (§6.8).
pub(crate) fn walk_advance(cycle_speed: f32, multiplier: f32, movement_x: f32) -> f32 {
    -cycle_speed.to_radians() * multiplier * movement_x
}

/// A walking foot's offset from the feet level (§6.8 steps 1–6): `i` is −1
/// for the left foot, +1 for the right; `xd` the foot's signed distance
/// ahead of the waist (`None` without a foot); `waist_above` the waist's
/// height above the feet level; `damage` the damage strength of the foot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_foot_offset(
    h: &HumanoidGrounded,
    js: f32,
    step: Vec2,
    i: f32,
    movement_x: f32,
    xd: Option<f32>,
    uphill_not_stairs: bool,
    waist_above: f32,
    damage: f32,
) -> Vec2 {
    let off = Vec2::new(h.foot_move_offset[0] * js, h.foot_move_offset[1] * js);
    let mut f = Vec2::new(-i * step.x + sign(movement_x) * off.x, -i * step.y + off.y);
    if f.y < 0.0 {
        f.y = -0.15;
    }
    // An injured foot takes shorter steps.
    f.x *= lerp(1.0, 0.75, (damage / 50.0).clamp(0.0, 1.0));
    let hf = h.foot_lift_horizontal_factor;
    if hf > 0.0
        && let Some(xd) = xd
    {
        f.y *= lerp(1.0 - hf, 1.0 + hf, inverse_lerp(js, -js, xd));
    }
    if uphill_not_stairs {
        f.y *= 2.0;
    }
    f.y = f.y.min(waist_above - 0.4);
    f
}

/// Hand swing targets relative to the torso (§6.8): (right, left).
pub(crate) fn swing_hands(
    h: &HumanoidGrounded,
    js: f32,
    old_pos: f32,
    new_pos: f32,
    movement_x: f32,
    dir: f32,
) -> (Vec2, Vec2) {
    let wx = old_pos.cos();
    let hx = -wx * h.hand_move_amount[0];
    let low = h.hand_clamp_y;
    let hy = low + ((new_pos - 1.5 * PI).sin() * h.hand_move_amount[1]).abs();
    let add = Vec2::new(
        sign(movement_x) * h.hand_move_offset[0] * js,
        h.hand_move_offset[1] * js,
    );
    let right = add + Vec2::new(-hx, if sign(wx) == dir { hy } else { low });
    let left = add + Vec2::new(hx, if sign(wx) == -dir { hy } else { low });
    (right, left)
}

/// §6: standing and walking.
pub(crate) fn stand(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, anim: &mut Animator) {
    // The stance keeps its own parameters while the water flag flickers.
    let aims = anim.aims(cx.time);
    let Some(params) = anim.params(anim.grounded_type(true, rd)).cloned() else {
        return;
    };
    let AnimationDetail::HumanoidGrounded(g, h) = &params.detail else {
        return;
    };
    let common = &params.common;
    let js = rd.params.joint_scale;
    let dir = rd.dir;
    // 6.1
    let shin_severed = any_severed(rd, [LimbType::LeftLeg, LimbType::RightLeg]);
    let foot_severed = any_severed(rd, [LimbType::LeftFoot, LimbType::RightFoot]);
    let move_down = if shin_severed {
        anim.lengths.shin
    } else if foot_severed {
        0.2 * anim.lengths.shin
    } else {
        0.0
    };
    let n = rd.floor_normal;
    let slowing = n.x.abs() > 0.5;
    let slowed = slowing && sign(n.x) == -sign(rd.target_movement.x);
    let too_steep = n.x.abs() > 0.819_152;
    let stairs = rd.stairs.is_some();
    let mut multiplier = 1.0;
    if stairs || slowed {
        rd.target_movement.x = rd.target_movement.x.clamp(-1.7, 1.7);
        multiplier *= 1.5;
    }
    if shin_severed {
        multiplier *= 1.5;
    }
    let mut get_up = h.get_up_force / js;
    let bottom = rd.collider_bottom(cx.solver, ch.upright());
    let feet = Vec2::new(bottom.x, bottom.y - move_down);
    let torso_h = g.torso_position * js;
    let head_h = g.head_position * js;
    // 6.2 Wading.
    if rd.target_movement.x.abs() > 1.0
        && let Some(hi) = rd.hull.and_then(|e| cx.env.hull(e))
    {
        let surface = cx.env.hull_surface_hidden(hi);
        rd.surface_y = surface;
        let floor = feet.y.max(cx.env.hull_hidden_rect(hi)[3] * DISPLAY_TO_SIM);
        let slowdown = ((surface * DISPLAY_TO_SIM - floor) / torso_h).clamp(0.0, 1.0) * 1.5;
        let tm = rd.target_movement;
        let l = len(tm);
        if l > 0.0 && slowdown.is_finite() {
            rd.target_movement = mul(tm, (l - slowdown).max(1.0) / l);
        }
    }
    // 6.3
    let (wy, wx) = anim.walk_pos.sin_cos();
    let step = Vec2::new(g.step_size[0] * js * wx, g.step_size[1] * js * wy);
    let mut foot_mid = feet.x;
    let limp = anim.penalties.limp * 1.1 + anim.penalties.herpes[1];
    if limp > 0.0 {
        foot_mid += wx.abs() * limp * rd.target_movement.x.abs().min(0.3) * dir;
    }
    // 6.4
    rd.movement = smooth_v(rd.movement, rd.target_movement, rd.params.movement_lerp);
    if rd.movement.x.abs() < 0.005 {
        rd.movement.x = 0.0;
    }
    rd.movement.y = 0.0;
    let (Some(head), Some(torso)) = (
        rd.limb_of_type(LimbType::Head),
        rd.limb_of_type(LimbType::Torso),
    ) else {
        return;
    };
    if rd.on_ground
        && let Some(c) = rd.collider().map(|c| c.body)
    {
        let v = velocity(cx.solver, c);
        let a = pose(cx.solver, c).angle;
        let new = Vec2::new(
            rd.movement.x * a.cos().abs(),
            if v.y > 0.0 { v.y * 0.5 } else { v.y },
        );
        warn_err("velocity", cx.solver.set_linear_velocity(c, new));
    }
    // 6.5
    let head_pos = pose(cx.solver, rd.limbs[head].body).position;
    let torso_pos = pose(cx.solver, rd.limbs[torso].body).position;
    get_up *= (head_pos.y - feet.y).max(0.5);
    let waist = rd.limb_of_type(LimbType::Waist);
    for i in [Some(torso), Some(head), waist].into_iter().flatten() {
        enable_pull(cx.solver, &rd.limbs[i]);
    }
    let mv = rd.movement;
    let uphill = mv.x.abs() > 0.01 && n.x.abs() > 0.1 && sign(n.x) != sign(mv.x);
    let moving = rd.target_movement.x.abs() > NEARLY_ZERO;
    if too_steep && !stairs && sign(rd.target_movement.x) != sign(n.x) {
        rd.target_movement.x = sign(n.x) * 1.7;
        rd.movement = rd.target_movement;
    }
    let crouch = h.crouch.as_ref();
    let still = anim.crouching && !moving;
    if stairs || uphill {
        let mv = rd.movement;
        let bob = (wx * 0.05).abs();
        if !anim.is_disabled(torso) {
            let t = Vec2::new(
                smooth(
                    torso_pos.x,
                    foot_mid + mv.x * h.torso_lean_amount,
                    get_up * 0.8,
                ),
                smooth(torso_pos.y, feet.y + torso_h - bob, get_up * 2.0),
            );
            set_pull_target(cx.solver, &rd.limbs[torso], t);
        }
        if !anim.is_disabled(head) {
            let t = Vec2::new(
                smooth(
                    head_pos.x,
                    foot_mid + mv.x * h.head_lean_amount,
                    get_up * 0.8,
                ),
                smooth(head_pos.y, feet.y + head_h - bob, get_up * 2.0),
            );
            set_pull_target(cx.solver, &rd.limbs[head], t);
        }
        if let Some(w) = waist.filter(|&w| !anim.is_disabled(w)) {
            let wp = pose(cx.solver, rd.limbs[w].body).position;
            set_pull_target(cx.solver, &rd.limbs[w], wp - mul(mv, 0.06));
        }
    } else {
        if !rd.on_ground {
            rd.movement = Vec2::ZERO;
        }
        let mv = rd.movement;
        let lift = step_lift(g, anim.walk_pos, dir, rd.target_movement.x);
        let drop = match crouch {
            Some(c) if still => c.move_down_amount_when_stationary,
            _ => 0.0,
        };
        if !anim.is_disabled(torso) {
            let target = Vec2::new(
                foot_mid + mv.x * h.torso_lean_amount,
                feet.y + lift + torso_h - drop,
            );
            let t = smooth_v(torso_pos, target, get_up);
            set_pull_target(cx.solver, &rd.limbs[torso], t);
        }
        if !anim.is_disabled(head) {
            let target = Vec2::new(
                foot_mid + mv.x * h.head_lean_amount,
                feet.y + lift * g.step_lift_head_multiplier + head_h - drop,
            );
            let t = smooth_v(head_pos, target, get_up * 1.2);
            set_pull_target(cx.solver, &rd.limbs[head], t);
        }
        if let Some(w) = waist.filter(|&w| !anim.is_disabled(w)) {
            let wp = pose(cx.solver, rd.limbs[w].body).position;
            set_pull_target(cx.solver, &rd.limbs[w], wp + mul(mv, 0.06));
        }
    }
    // 6.6 Angles. The crouch extras are used as radians as written.
    if !common.torso_angle.is_nan() && !anim.is_disabled(torso) {
        let extra = match crouch {
            Some(c) if still && !aims => c.extra_torso_angle_when_stationary,
            _ => 0.0,
        };
        let a = common.torso_angle - extra - anim.penalties.herpes[0] / 150.0;
        rotate(
            cx.solver,
            rd.limbs[torso].body,
            a * dir,
            common.torso_torque,
            true,
        );
    }
    if !anim.is_disabled(head) {
        if !aims && h.fixed_head_angle && !common.head_angle.is_nan() {
            let extra = match crouch {
                Some(c) if still => c.extra_head_angle_when_stationary,
                _ => 0.0,
            };
            let a = (common.head_angle - extra) * dir;
            rotate(cx.solver, rd.limbs[head].body, a, common.head_torque, true);
        } else {
            look_at_cursor(cx, ch, rd, common.head_torque);
        }
    }
    // 6.7 Airborne.
    if !rd.on_ground {
        if let Some(main) = rd.main_limb() {
            let mv = velocity(cx.solver, rd.limbs[main].body);
            let mismatch = [LimbType::LeftFoot, LimbType::RightFoot]
                .iter()
                .filter_map(|&t| rd.limb_of_type(t))
                .any(|f| len(velocity(cx.solver, rd.limbs[f].body) - mv) > 5.0);
            if mismatch {
                fall_prone(cx.solver, rd, anim, 10.0, PRONE_LEGS);
            }
        }
        return;
    }
    let frame = Frame {
        h,
        cycle: common.cycle_speed,
        common_foot_torque: common.foot_torque,
        js,
        feet,
        step,
        torso,
        uphill,
        stairs,
        slowing,
        multiplier,
    };
    if moving {
        walk(cx, ch, rd, anim, &frame);
    } else {
        stand_still(cx, rd, anim, &frame);
    }
}

/// What the walking and standing parts share.
struct Frame<'a> {
    h: &'a HumanoidGrounded,
    cycle: f32,
    common_foot_torque: f32,
    js: f32,
    feet: Vec2,
    step: Vec2,
    torso: usize,
    uphill: bool,
    stairs: bool,
    slowing: bool,
    multiplier: f32,
}

/// §6.8: walking.
fn walk(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, anim: &mut Animator, f: &Frame<'_>) {
    let h = f.h;
    let mv = rd.movement;
    let dir = rd.dir;
    let old = anim.walk_pos;
    let new = old + walk_advance(f.cycle, f.multiplier, mv.x);
    anim.walk_pos = new;
    let waist = rd.limb_of_type(LimbType::Waist).unwrap_or(f.torso);
    let waist_pos = pose(cx.solver, rd.limbs[waist].body).position;
    let off_x = h.foot_move_offset[0] * f.js;
    for (i, side) in [(-1.0f32, LEFT), (1.0, RIGHT)] {
        let foot = rd.limb_of_type(side.foot);
        let xd = foot
            .map(|ft| (pose(cx.solver, rd.limbs[ft].body).position.x - waist_pos.x + off_x) * dir);
        let offset = walk_foot_offset(
            h,
            f.js,
            f.step,
            i,
            mv.x,
            xd,
            f.uphill && !f.stairs,
            waist_pos.y - f.feet.y,
            anim.penalties.feet[usize::from(i < 0.0)],
        );
        let (so, sn) = (old.sin(), new.sin());
        let crossed = if i > 0.0 {
            so < 0.0 && sn > 0.0
        } else {
            so > 0.0 && sn < 0.0
        };
        if crossed && let Some(ft) = foot {
            step_event(cx, ch, ft, false);
        }
        let target = f.feet + offset;
        match foot {
            Some(ft) if !anim.is_disabled(ft) => {
                move_limb(
                    cx.solver,
                    &rd.limbs[ft],
                    target,
                    h.foot_move_strength,
                    false,
                );
                foot_ik(
                    cx.solver,
                    rd,
                    anim.lengths,
                    ft,
                    target,
                    h.leg_bend_torque,
                    f.common_foot_torque,
                    h.foot_angle,
                );
            }
            Some(_) => {}
            None => {
                if let Some(ft) = limb_any(rd, side.foot) {
                    foot_ik(
                        cx.solver,
                        rd,
                        anim.lengths,
                        ft,
                        target,
                        h.leg_bend_torque,
                        f.common_foot_torque,
                        h.foot_angle,
                    );
                }
            }
        }
    }
    // Arm swing.
    let torso_pos = pose(cx.solver, rd.limbs[f.torso].body).position;
    let (right, left) = swing_hands(h, f.js, old, new, mv.x, dir);
    for (t, rel) in [(LimbType::RightHand, right), (LimbType::LeftHand, left)] {
        if let Some(hand) = rd.limb_of_type(t).filter(|&i| !anim.is_disabled(i)) {
            hand_ik(
                cx.solver,
                rd,
                anim,
                hand,
                torso_pos + rel,
                h.arm_move_strength,
                h.hand_move_strength,
                f32::INFINITY,
            );
        }
    }
}

/// §6.9: standing still.
fn stand_still(cx: &mut Cx<'_>, rd: &mut Ragdoll, anim: &Animator, f: &Frame<'_>) {
    let h = f.h;
    let dir = rd.dir;
    let sws = h.step_size_when_standing;
    // i = −1 is the right foot here.
    for (i, side) in [(-1.0f32, RIGHT), (1.0, LEFT)] {
        let Some(foot) = rd.limb_of_type(side.foot) else {
            continue;
        };
        let (x, mut y);
        if anim.crouching {
            let sx = sign(f.step.x * i) * 0.35;
            y = f.feet.y + if sign(sx) != dir { 0.15 } else { 0.0 };
            x = f.feet.x + sx;
        } else {
            let sx = if sws[0] != 0.0 || sws[1] != 0.0 {
                sign(f.step.x) * sws[0] * i
            } else {
                f.step.x * i * 0.2
            };
            x = f.feet.x + sx;
            y = f.feet.y - 0.1;
        }
        if !f.stairs && !f.slowing {
            y = y.max(rd.floor_y.min(y + 0.5));
        }
        if anim.is_disabled(foot) {
            continue;
        }
        let (mut force, mut leg) = (h.foot_move_strength, h.leg_bend_torque);
        if anim.crouching {
            leg = 100.0;
            force *= 2.0;
        }
        let target = Vec2::new(x, y);
        move_limb(cx.solver, &rd.limbs[foot], target, force, false);
        foot_ik(
            cx.solver,
            rd,
            anim.lengths,
            foot,
            target,
            leg,
            f.common_foot_torque,
            h.foot_angle,
        );
    }
    for side in [RIGHT, LEFT] {
        idle_arm(
            cx,
            rd,
            anim,
            side,
            h.arm_move_strength,
            h.hand_move_strength,
        );
    }
}

/// §6.9 hands: one arm hanging still.
fn idle_arm(cx: &mut Cx<'_>, rd: &Ragdoll, anim: &Animator, side: Side, arm_k: f32, hand_k: f32) {
    let Some(hand) = rd.limb_of_type(side.hand) else {
        return;
    };
    if anim.is_disabled(hand) {
        return;
    }
    let solver = &mut *cx.solver;
    let hand_body = rd.limbs[hand].body;
    let arm = rd.limb_of_type(side.arm);
    if let Some(a) = arm {
        let l = &rd.limbs[a];
        let w = omega(solver, l.body);
        if w.abs() < 10.0 {
            rotate(
                solver,
                l.body,
                (-w).clamp(-0.5, 0.5),
                l.mass * 50.0 * arm_k,
                true,
            );
        }
    }
    let forearm = rd.limb_of_type(side.forearm);
    if let Some(a) = arm
        && omega(solver, hand_body).abs() < 10.0
    {
        let lower = forearm.unwrap_or(hand);
        if let Some((ji, _)) = super::anim::joint_anchor(rd, a, lower, lower)
            && let Some(Some(j)) = rd.joints.get(ji)
            && let Some(angle) = solver.revolute_joint_angle(j.handle)
        {
            let limit = if rd.dir > 0.0 { j.lower } else { j.upper };
            let body = rd.limbs[lower].body;
            let t = (-(angle - limit)).clamp(-FRAC_PI_2, FRAC_PI_2)
                * mass(solver, body)
                * 100.0
                * arm_k;
            torque(solver, body, t);
        }
    }
    wrist_torque(cx, rd, hand, forearm, hand_k);
}

/// Wrist torque toward a straight wrist (§6.9, §9 step 11).
fn wrist_torque(cx: &mut Cx<'_>, rd: &Ragdoll, hand: usize, forearm: Option<usize>, k: f32) {
    let Some(f) = forearm else {
        return;
    };
    if let Some((ji, _)) = super::anim::joint_anchor(rd, f, hand, hand)
        && let Some(Some(j)) = rd.joints.get(ji)
        && let Some(angle) = cx.solver.revolute_joint_angle(j.handle)
    {
        let body = rd.limbs[hand].body;
        let t = (-angle).clamp(-FRAC_PI_2, FRAC_PI_2) * mass(cx.solver, body) * 100.0 * k;
        torque(cx.solver, body, t);
    }
}

/// §9: swimming.
fn swim(cx: &mut Cx<'_>, ch: &Character, rd: &mut Ragdoll, anim: &mut Animator) {
    rd.ignore_platforms = true;
    let aims = anim.aims(cx.time);
    let Some(params) = anim.params(anim.swim_type(rd)).cloned() else {
        return;
    };
    let AnimationDetail::HumanoidSwim(sw, hs) = &params.detail else {
        return;
    };
    let common = &params.common;
    let (Some(head), Some(torso)) = (
        rd.limb_of_type(LimbType::Head),
        rd.limb_of_type(LimbType::Torso),
    ) else {
        return;
    };
    let Some(c) = rd.collider().map(|c| c.body) else {
        return;
    };
    let dir = rd.dir;
    let sm = anim.speed_multiplier;
    let cp = pose(cx.solver, c);
    // 1. Surface limiter (px).
    let mut limiter = 1.0f32;
    if let Some(hi) = rd.hull.and_then(|e| cx.env.hull(e)) {
        let (surface, _) =
            super::update::surface_walk(cx.env, hi, cp.position.x / DISPLAY_TO_SIM, cp.position.y);
        limiter = ((cp.position.y + 1.0) / DISPLAY_TO_SIM - surface).max(1.0);
    }
    // 2. Facing from roll.
    let tm = rd.target_movement;
    if len(tm) > 0.1 && !aims && !anim.state.using_item() {
        let r = super::anim::wrap_two_pi(cp.angle).to_degrees();
        if r > 20.0 && r < 170.0 {
            anim.target_dir = -1.0;
        } else if r > 190.0 && r < 340.0 {
            anim.target_dir = 1.0;
        }
    }
    // 3. Steering: to the cursor while aiming, else along the movement.
    if aims {
        let from = pose(cx.solver, rd.limbs[torso].body).position;
        if let Some(d) = cursor_sim(cx, ch, rd).map(|c| c - from)
            && d.length_squared() > 0.4 * 0.4
        {
            let target = wrap_pi(super::anim::angle_of(mul(d, dir)) - FRAC_PI_4 * dir);
            rotate(cx.solver, c, target, sw.steer_torque * sm, true);
        }
    } else if len(tm) > 0.1 {
        let target = super::anim::angle_of(tm) - FRAC_PI_2;
        rotate(cx.solver, c, target, sw.steer_torque * sm, true);
    }
    // 4.
    let anchor = cp.position + mul(up(cp.angle), 0.4);
    pull(cx.solver, rd.limbs[torso].body, anchor, 5.0, None);
    // 5.
    rd.movement = smooth_v(rd.movement, tm, 0.3);
    // 6.
    let torso_target = if common.torso_angle.is_nan() {
        cp.angle
    } else {
        cp.angle + common.torso_angle * dir
    };
    rotate(
        cx.solver,
        rd.limbs[torso].body,
        torso_target,
        common.torso_torque,
        true,
    );
    if !aims && hs.fixed_head_angle && !common.head_angle.is_nan() {
        let t = cp.angle + common.head_angle * dir;
        rotate(cx.solver, rd.limbs[head].body, t, common.head_torque, true);
    } else {
        look_at_cursor(cx, ch, rd, common.head_torque);
    }
    // 7. Surface.
    if limiter > 1.0 && tm.y > 0.0 {
        if tm.x.abs() < NEARLY_ZERO {
            rotate(cx.solver, rd.limbs[head].body, 0.0, 5.0, true);
            anim.walk_pos += 0.05;
        } else {
            let x = sign(tm.x) * (tm.length_squared() - tm.y * tm.y).max(0.0).sqrt();
            super::anim::write_target_movement(rd, Vec2::new(x, tm.y.max(0.2 * tm.y)));
            torque(cx.solver, rd.limbs[head].body, dir);
        }
        rd.movement.y *= (1.0 - (limiter - 1.0) / 50.0).max(0.0);
    }
    // 8. Collider velocity.
    let tm = rd.target_movement;
    let mut t = rd.params.movement_lerp;
    if len(tm) > 1e-5 && !rd.simple_physics {
        let a = cp.angle + FRAC_PI_2;
        let forward = Vec2::new(a.cos(), a.sin());
        let d = dot(forward, normalize(rd.movement));
        if d < 0.0 {
            t = ((1.0 + d) / 10.0).clamp(0.01, 0.1);
        }
    }
    let v = velocity(cx.solver, c);
    let mut target = rd.movement;
    if limiter > 50.0 {
        target.y = v.y.min(target.y);
    }
    warn_err(
        "velocity",
        cx.solver.set_linear_velocity(c, lerp_v(v, target, t)),
    );
    // 9. Cycles.
    let m = rd.movement;
    anim.walk_pos += len(m);
    anim.leg_cycle += (m.length_squared() + omega(cx.solver, c)).min(1.0);
    anim.hand_cycle += hs.hand_cycle_speed.to_radians() * sign(m.x);
    let mut leg_mult = 1.0;
    if m.length_squared() < 0.001 {
        leg_mult = 0.3;
        anim.leg_cycle += 0.4;
        anim.hand_cycle += 0.1;
    }
    // 10. Leg kick.
    let base_limb = rd.limb_of_type(LimbType::Waist).unwrap_or(torso);
    let base = pose(cx.solver, rd.limbs[base_limb].body).position
        - mul(up(cp.angle), anim.lengths.thigh + anim.lengths.shin);
    let kick = rotate_v(
        Vec2::new(
            (anim.leg_cycle / hs.leg_cycle_length).sin() * hs.leg_move_amount * leg_mult,
            0.0,
        ),
        cp.angle,
    );
    let leg_torque = sw.leg_torque * sm * (1.2 - anim.penalties.legs);
    for (t, target) in [
        (LimbType::RightFoot, base - kick),
        (LimbType::LeftFoot, base + kick),
    ] {
        if let Some(foot) = rd.limb_of_type(t) {
            foot_ik(
                cx.solver,
                rd,
                anim.lengths,
                foot,
                target,
                leg_torque,
                common.foot_torque,
                hs.foot_angle,
            );
        }
    }
    // 11. Hands.
    let head_body = rd.limbs[head].body;
    let tp = pose(cx.solver, rd.limbs[torso].body);
    let hand_pos = mul(tp.position + pose(cx.solver, head_body).position, 0.5);
    let hc = anim.hand_cycle;
    let idle = (!rd.head_in_water && tm.x.abs() < NEARLY_ZERO && tm.y > 0.0)
        || tm.length_squared() < 0.001;
    if idle {
        let hp = hand_pos + rotate_v(Vec2::new(dir * 0.2, 0.0), tp.angle);
        let right = hp + Vec2::new((hc / 1.5).sin() * 0.1, (hc / 3.5).sin() * 0.1 - 0.25);
        let left = hp + Vec2::new((hc / 2.0).sin() * 0.1, (hc / 3.0).sin() * 0.1 - 0.25);
        for (t, target) in [(LimbType::RightHand, right), (LimbType::LeftHand, left)] {
            if let Some(hand) = rd.limb_of_type(t).filter(|&i| !anim.is_disabled(i)) {
                move_limb(
                    cx.solver,
                    &rd.limbs[hand],
                    target,
                    hs.arm_move_strength,
                    false,
                );
            }
        }
        return;
    }
    let hv = velocity(cx.solver, head_body);
    let lead = if len(hv) > 1.0 { normalize(hv) } else { hv };
    let hp = hand_pos + mul(lead, 0.1);
    let amount = Vec2::new(hs.hand_move_amount[1], hs.hand_move_amount[0]);
    let offset = Vec2::new(hs.hand_move_offset[1], hs.hand_move_offset[0]);
    let hx = hc.cos() * amount.x * common.cycle_speed;
    let hy = hc.sin() * amount.y * common.cycle_speed;
    for (t, local) in [
        (LimbType::RightHand, Vec2::new(-hx, -hy) + offset),
        (LimbType::LeftHand, Vec2::new(hx, hy) + offset),
    ] {
        let Some(hand) = rd.limb_of_type(t).filter(|&i| !anim.is_disabled(i)) else {
            continue;
        };
        let mut local = local;
        local.x = if dir > 0.0 {
            local.x.max(0.3)
        } else {
            local.x.min(-0.3)
        };
        let target = hp + rotate_v(local, tp.angle);
        let side = usize::from(t == LimbType::LeftHand);
        let most = if anim.hand.full[side] { 0.1 } else { 1.0 };
        let k = (sm * (1.0 - anim.penalties.hands[side])).min(most);
        hand_ik(
            cx.solver,
            rd,
            anim,
            hand,
            target,
            hs.arm_move_strength * k,
            hs.hand_move_strength * k,
            f32::INFINITY,
        );
        let forearm = rd.limb_of_type(super::anim::side_of(t).forearm);
        wrist_torque(cx, rd, hand, forearm, hs.hand_move_strength);
    }
}

/// §15: flipping a humanoid.
pub(crate) fn flip(cx: &mut Cx<'_>, rd: &mut Ragdoll, anim: &mut Animator) {
    rd.flip(cx.solver);
    anim.walk_pos = -anim.walk_pos;
    // In water only the arms are mirrored: the body rolls with the collider.
    let wet = rd.in_water;
    let Some(torso) = rd.limb_of_type(LimbType::Torso).or_else(|| rd.main_limb()) else {
        return;
    };
    let tp = pose(cx.solver, rd.limbs[torso].body);
    let from = rd
        .collider_pose(cx.solver)
        .map_or(tp.position, |p| p.position);
    let mask = placement_mask(rd.ignore_platforms);
    let crouching = anim.crouching;
    for i in 0..rd.limbs.len() {
        let l = &rd.limbs[i];
        if l.severed {
            continue;
        }
        let p = pose(cx.solver, l.body);
        let t = l.limb_type;
        let arm_part = matches!(
            t,
            LimbType::LeftArm
                | LimbType::RightArm
                | LimbType::LeftForearm
                | LimbType::RightForearm
                | LimbType::LeftHand
                | LimbType::RightHand
        );
        // The arms keep their number of turns.
        let (position, angle) = if arm_part {
            (p.position, -p.angle)
        } else if wet {
            (p.position, p.angle)
        } else if t.is_leg_part() {
            let position = if crouching && !super::anim::pull_enabled(cx.solver, l) {
                Vec2::new(2.0 * tp.position.x - p.position.x, p.position.y)
            } else {
                p.position
            };
            let angle = if l.mirrors || crouching {
                -p.angle
            } else {
                p.angle
            };
            (position, angle)
        } else {
            (p.position, if l.mirrors { -p.angle } else { p.angle })
        };
        let angle = if arm_part || wet {
            angle
        } else {
            wrap_pi(angle)
        };
        place_limb(cx.solver, &mut rd.limbs[i], from, position, angle, mask);
    }
}

#[cfg(test)]
mod tests {
    use abyssal_content::characters::{AnimationParams, AnimationType};
    use abyssal_xml::Document;

    use super::*;

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    /// §12.3: with the body almost upside down one limit lies beyond half a
    /// turn; the head stays at the near one.
    #[test]
    fn the_head_does_not_flip_to_the_other_limit() {
        let limits = [-0.4, 0.8];
        assert!(close(within_neck(0.2, 0.0, limits), 0.2, 1e-6));
        assert!(close(within_neck(2.0, 0.0, limits), 0.8, 1e-6));
        assert!(close(within_neck(3.1, 3.0, limits), 3.1, 1e-6));
        assert!(close(within_neck(1.0, 3.0, limits), 2.6, 1e-6));
        assert!(close(
            within_neck(1.0, 3.0 + std::f32::consts::TAU, limits),
            2.6,
            1e-5
        ));
    }

    /// The §19.3 walk values that §20.1 uses (written here, not copied
    /// from the install).
    fn walk() -> AnimationParams {
        let doc = Document::parse(
            r#"<W animationtype="Walk" movementspeed="1.7448974" cyclespeed="3.1523502"
                stepsize="1,0.39" headposition="3.2" torsoposition="2.5" getupforce="1"
                headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6"
                footlifthorizontalfactor="0.3" footangle="5" legbendtorque="15"
                handmoveamount="0.42871723,0.0796659" handclampy="-1" handmoveoffset="0,0"
                stepliftamount="3" stepliftoffset="-0.5" stepliftfrequency="2"
                headangle="0" torsoangle="-5" headtorque="60" torsotorque="100" foottorque="70"/>"#,
        )
        .expect("xml");
        let mut errors = Vec::new();
        let p = AnimationParams::read(&doc.root, AnimationType::Walk, true, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        p
    }

    #[test]
    fn human_walk_tick_worked_example() {
        let p = walk();
        let AnimationDetail::HumanoidGrounded(g, h) = &p.detail else {
            panic!("grounded");
        };
        let js = 0.5;
        let w = -1.0f32;
        let (wy, wx) = w.sin_cos();
        let step = Vec2::new(g.step_size[0] * js * wx, g.step_size[1] * js * wy);
        assert!(close(step.x, 0.270_151, 1e-5) && close(step.y, -0.164_087, 1e-5));
        // Step lift.
        let lift = step_lift(g, w, 1.0, 1.744_897_4);
        assert!(close(lift, 0.012_484, 1e-5), "{lift}");
        // Torso and head targets (getUp ≥ 1 snaps).
        let movement = 1.744_897;
        assert!(close(movement * h.torso_lean_amount, 0.087_245, 1e-5));
        assert!(close(lift + g.torso_position * js, 1.262_484, 1e-5));
        assert!(close(lift + g.head_position * js, 1.612_484, 1e-5));
        assert!(close(p.common.torso_angle, -0.087_266_5, 1e-6));
        // Phase advance.
        let dw = walk_advance(p.common.cycle_speed, 1.0, movement);
        assert!(close(dw, -0.096_002_3, 1e-6), "{dw}");
        let new = w + dw;
        // Feet: the stance foot 0.270 m ahead, the swinging foot behind.
        let left = walk_foot_offset(
            h,
            js,
            step,
            -1.0,
            movement,
            Some(0.270_151),
            false,
            10.0,
            0.0,
        );
        assert!(close(left.x, 0.270_151, 1e-5));
        assert!(close(left.y, -0.1257, 1e-4), "{left:?}");
        let right = walk_foot_offset(
            h,
            js,
            step,
            1.0,
            movement,
            Some(-0.270_151),
            false,
            10.0,
            0.0,
        );
        assert!(close(right.y, 0.1907, 1e-4), "{right:?}");
        // No step event this tick.
        assert!(w.sin() < 0.0 && new.sin() < 0.0);
        // Hands: x from the old phase, y from the new one.
        let (r, l) = swing_hands(h, js, w, new, movement, 1.0);
        assert!(
            close(r.x, 0.231_637, 1e-5) && close(r.y, -0.963_580, 1e-5),
            "{r:?}"
        );
        assert!(
            close(l.x, -0.231_637, 1e-5) && close(l.y, -1.0, 1e-6),
            "{l:?}"
        );
        // A full cycle is 65.45 ticks.
        assert!(close(std::f32::consts::TAU / -dw, 65.45, 0.01));
    }

    #[test]
    fn an_injured_foot_takes_shorter_steps() {
        let p = walk();
        let AnimationDetail::HumanoidGrounded(_, h) = &p.detail else {
            panic!("grounded");
        };
        let step = Vec2::new(0.4, 0.2);
        let x = |damage| walk_foot_offset(h, 0.5, step, -1.0, 1.0, None, false, 10.0, damage).x;
        assert!(close(x(25.0) / x(0.0), 0.875, 1e-5));
        assert!(close(x(100.0) / x(0.0), 0.75, 1e-5));
    }
}
