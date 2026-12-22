// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The worked examples of `docs/specs/holdable.md` §14 on the placement
//! geometry.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, FRAC_PI_6, PI};

use abyssal_physics::Vec2;

use super::HoldQueue;
use super::place::{
    HandFrame, HoldRequest, PlaceInput, equip_offset, place, smooth_rotation, swing_offset,
};
use crate::sim::characters::anim::arm_ik_angles;

const SR: Vec2 = Vec2::new(-0.05197, 0.21503);
const SL: Vec2 = Vec2::new(-0.05186, 0.21640);
const UPPER: f32 = 0.2839;
const FORE: f32 = 0.2884;

fn mirror(v: Vec2) -> Vec2 {
    Vec2::new(-v.x, v.y)
}

fn close(a: f32, b: f32, tol: f32) {
    assert!((a - b).abs() < tol, "{a} vs {b}");
}

fn close_v(a: Vec2, b: (f32, f32), tol: f32) {
    assert!(
        (a.x - b.0).abs() < tol && (a.y - b.1).abs() < tol,
        "({}, {}) vs {b:?}",
        a.x,
        a.y
    );
}

fn hand(anchor: Vec2, angle: f32) -> HandFrame {
    HandFrame {
        anchor,
        angle,
        sprite_orientation: PI,
    }
}

fn input(dir: f32, right: bool, left: bool, item_angle: f32) -> PlaceInput {
    let (sr, sl) = if dir < 0.0 {
        (mirror(SR), mirror(SL))
    } else {
        (SR, SL)
    };
    PlaceInput {
        dir,
        torso_angle: 0.0,
        aim_source: Vec2::new(0.0, 0.5),
        cursor: None,
        right_shoulder: Some(sr),
        left_shoulder: Some(sl),
        right_hand: right.then(|| hand(Vec2::new(0.3, 0.0), 0.0)),
        left_hand: left.then(|| hand(Vec2::new(0.35, 0.0), 0.0)),
        stunned: false,
        incapacitated: false,
        climbing: false,
        using_controller: false,
        item_angle,
        aimable: true,
        use_hand_rotation: false,
        wobble: 0.0,
    }
}

fn req(handles: [Vec2; 2], position: Vec2, aim: bool, hold_angle: f32, rel: f32) -> HoldRequest {
    HoldRequest {
        dt: 1.0 / 60.0,
        handles,
        position,
        aim,
        hold_angle,
        relative_angle: rel,
        melee_aim: false,
        target: None,
    }
}

#[test]
fn revolver_aimed_both_facings() {
    // §14.1.
    let h = Vec2::new(-0.125, -0.035);
    let mut i = input(1.0, true, false, FRAC_PI_4);
    i.cursor = Some(i.aim_source + Vec2::new(1.0, 1.0));
    let p = place(&i, &req([h, h], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    close(p.theta, FRAC_PI_4, 1e-5);
    close_v(p.base, (0.40765, 0.74536), 1e-4);
    close_v(p.handles[0], (-0.06364, -0.11314), 1e-4);
    close_v(p.ik[0].unwrap(), (0.34401, 0.63223), 1e-4);
    assert!(p.ik[1].is_none() && p.hold_pose && p.aim_branch);
    close(p.target_rotation, FRAC_PI_4, 1e-4);
    close_v(p.centre, (0.3 + 0.06364, 0.11314), 1e-4);
    // Facing left, cursor mirrored, handles flipped.
    let hf = mirror(h);
    let mut i = input(-1.0, true, false, 7.0 * FRAC_PI_4);
    i.cursor = Some(i.aim_source + Vec2::new(-1.0, 1.0));
    let p = place(&i, &req([hf, hf], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    close(p.theta, -FRAC_PI_4, 1e-5);
    close_v(p.base, (-0.40765, 0.74536), 1e-4);
    close_v(p.handles[0], (0.06364, -0.11314), 1e-4);
    close_v(p.ik[0].unwrap(), (-0.34401, 0.63223), 1e-4);
    close(p.target_rotation, 5.49779, 1e-4);
}

#[test]
fn revolver_idle_hangs_from_the_hand() {
    // §14.2: no hold position → hanging pose, no IK, hands free.
    let h = Vec2::new(-0.125, -0.035);
    let i = input(1.0, true, false, 3.0 * FRAC_PI_2);
    let p = place(&i, &req([h, h], Vec2::ZERO, false, 0.0, 0.0)).unwrap();
    assert!(!p.hold_pose && p.ik == [None, None] && !p.aim_branch);
    close(p.theta, -FRAC_PI_2, 1e-5);
    close(p.target_rotation, 4.71239, 1e-4);
    close_v(p.centre, (0.3 + 0.035, -0.125), 1e-4);
    let hf = mirror(h);
    let i = input(-1.0, true, false, FRAC_PI_2);
    let p = place(&i, &req([hf, hf], Vec2::ZERO, false, 0.0, 0.0)).unwrap();
    close(p.target_rotation, FRAC_PI_2, 1e-4);
    // Aim held but no hold position: still hanging (the aim branch needs
    // p ≠ 0).
    let p = place(&i, &req([hf, hf], Vec2::ZERO, true, 0.0, 0.0)).unwrap();
    assert!(!p.aim_branch && p.ik == [None, None]);
}

#[test]
fn flashlight_idle_and_aimed() {
    // §14.3.
    let h = Vec2::new(-0.10, 0.0);
    let i = input(1.0, true, false, 0.0);
    let p = place(&i, &req([h, h], Vec2::new(0.30, -0.50), false, 0.0, 0.0)).unwrap();
    close(p.theta, 0.0, 1e-6);
    close_v(p.base, (0.24803, -0.28497), 1e-4);
    close_v(p.ik[0].unwrap(), (0.14803, -0.28497), 1e-4);
    assert!(p.hold_pose);
    close(p.target_rotation, 0.0, 1e-6);
    let i = input(-1.0, true, false, 0.0);
    let hf = mirror(h);
    let p = place(&i, &req([hf, hf], Vec2::new(0.30, -0.50), false, 0.0, 0.0)).unwrap();
    close_v(p.base, (-0.24803, -0.28497), 1e-4);
    close_v(p.ik[0].unwrap(), (-0.14803, -0.28497), 1e-4);
    close(p.target_rotation, 0.0, 1e-6);
    let mut i = input(1.0, true, false, 0.0);
    i.cursor = Some(i.aim_source + Vec2::new(5.0, 0.0));
    let p = place(&i, &req([h, h], Vec2::new(0.60, 0.0), true, 0.0, 0.0)).unwrap();
    close_v(p.base, (0.54803, 0.21503), 1e-4);
    close_v(p.ik[0].unwrap(), (0.44803, 0.21503), 1e-4);
}

#[test]
fn wrench_idle_and_wind_up() {
    // §14.4: unscaled handle, hold angle 60°.
    let h = Vec2::new(-0.08, 0.0);
    let i = input(1.0, true, false, 0.0);
    let p = place(&i, &req([h, h], Vec2::ZERO, false, FRAC_PI_3, 0.0)).unwrap();
    close(p.target_rotation, 5.75959, 1e-4);
    close(p.theta, -FRAC_PI_6, 1e-5);
    let i = input(-1.0, true, false, 0.0);
    let hf = mirror(h);
    let p = place(&i, &req([hf, hf], Vec2::ZERO, false, FRAC_PI_3, 0.0)).unwrap();
    close(p.target_rotation, FRAC_PI_6, 1e-4);
    // Wind-up complete: aim flag off, melee aim on.
    let i = input(1.0, true, false, 5.0 * PI / 6.0);
    let mut r = req(
        [h, h],
        Vec2::new(0.40, 0.05),
        false,
        FRAC_PI_4,
        FRAC_PI_3 + FRAC_PI_4,
    );
    r.melee_aim = true;
    let p = place(&i, &r).unwrap();
    close(p.theta, FRAC_PI_4, 1e-5);
    close_v(p.base, (0.19552, 0.53323), 1e-4);
    close(p.target_rotation, 2.61799, 1e-4);
    close_v(p.ik[0].unwrap(), (0.26480, 0.49323), 1e-4);
}

#[test]
fn two_handed_smg_uses_the_left_shoulder() {
    // §14.5.
    let h = [Vec2::new(-0.15, -0.075), Vec2::new(0.13, 0.025)];
    let a = (-35f32).to_radians();
    let i = input(1.0, true, true, a);
    let p = place(&i, &req(h, Vec2::new(0.40, -0.10), false, a, 0.0)).unwrap();
    close_v(p.base, (0.21844, -0.09495), 1e-4);
    close_v(p.handles[0], (-0.16589, 0.02460), 1e-4);
    close_v(p.handles[1], (0.12083, -0.05409), 1e-4);
    close_v(p.ik[0].unwrap(), (0.05255, -0.07035), 1e-4);
    close_v(p.ik[1].unwrap(), (0.33927, -0.14904), 1e-4);
    close(p.target_rotation, 5.67232, 1e-4);
    assert!(p.hold_pose);
    // The item centre follows the right hand.
    close_v(p.centre, (0.3 + 0.16589, -0.02460), 1e-4);
    // Aimed level.
    let mut i = input(1.0, true, true, 0.0);
    i.cursor = Some(i.aim_source + Vec2::new(5.0, 0.0));
    let p = place(&i, &req(h, Vec2::new(0.45, -0.10), true, a, 0.0)).unwrap();
    close_v(p.base, (0.39814, 0.11640), 1e-4);
    close_v(p.ik[0].unwrap(), (0.24814, 0.04140), 1e-4);
    close_v(p.ik[1].unwrap(), (0.52814, 0.14140), 1e-4);
}

#[test]
fn stun_and_climbing_gate_the_pose() {
    let h = Vec2::new(-0.125, -0.035);
    let mut i = input(1.0, true, false, 0.0);
    i.cursor = Some(i.aim_source + Vec2::new(1.0, 1.0));
    i.stunned = true;
    let p = place(&i, &req([h, h], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    assert!(!p.aim_branch, "stun turns aiming off");
    assert!(p.ik[0].is_some(), "the hold pose still pulls the hand");
    i.stunned = false;
    i.climbing = true;
    let p = place(&i, &req([h, h], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    assert!(!p.hold_pose && p.ik == [None, None]);
    // Neither hand → nothing.
    let i = input(1.0, false, false, 0.0);
    assert!(place(&i, &req([h, h], Vec2::new(0.7, 0.0), false, 0.0, 0.0)).is_none());
    // No shoulder → nothing.
    let mut i = input(1.0, true, false, 0.0);
    i.right_shoulder = None;
    i.left_shoulder = None;
    assert!(place(&i, &req([h, h], Vec2::new(0.7, 0.0), false, 0.0, 0.0)).is_none());
}

#[test]
fn rotation_smoothing_and_equip_rotation() {
    // §14.6: 37.6 % of the gap per tick at 60 Hz.
    close(
        smooth_rotation(0.0, 2.18166, 1.0 / 60.0, false),
        0.82066,
        1e-4,
    );
    // Snap on a facing change, on a gap above π, and with dt ≥ 0.04.
    close(smooth_rotation(0.0, 2.0, 1.0 / 60.0, true), 2.0, 1e-6);
    close(smooth_rotation(0.1, 6.2, 1.0 / 60.0, false), 6.2, 1e-6);
    close(smooth_rotation(0.0, 2.0, 1.0, false), 2.0, 1e-6);
    // §5.5: 80°, 70°, … after 1, 2, … ticks; 0 after 9 ticks.
    let dt = 1.0 / 60.0;
    close(equip_offset(90.0, 0.15, dt), 80f32.to_radians(), 1e-4);
    close(equip_offset(90.0, 0.15, 2.0 * dt), 70f32.to_radians(), 1e-4);
    close(equip_offset(90.0, 0.15, 9.0 * dt), 0.0, 1e-4);
    close(equip_offset(0.0, 0.15, 0.0), 0.0, 1e-6);
}

#[test]
fn queue_keeps_order_and_latest_values() {
    // §16 test 6.
    let mut w = bevy_ecs::world::World::new();
    let (c, a, b) = (
        w.spawn_empty().id(),
        w.spawn_empty().id(),
        w.spawn_empty().id(),
    );
    let mut q = HoldQueue::default();
    let r1 = req([Vec2::ZERO; 2], Vec2::ZERO, false, 0.0, 0.0);
    let r2 = req([Vec2::ZERO; 2], Vec2::new(1.0, 0.0), true, 0.0, 0.0);
    q.push(c, a, r1);
    q.push(c, b, r1);
    q.push(c, a, r2);
    assert_eq!(q.0.len(), 1);
    let list = &q.0[0].1;
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].0, a);
    assert_eq!(list[0].1, r2);
    assert_eq!(list[1].0, b);
}

#[test]
fn swing_noise_is_bounded() {
    // §5.4: amount ⊙ (P − 0.5) stays within half the amount.
    for k in 0..20 {
        let o = swing_offset(Vec2::new(0.0, 0.03), 0.5, k as f32 / 20.0);
        assert!(o.x == 0.0 && o.y.abs() <= 0.015 + 1e-6);
    }
}

/// The vanilla-shaped standing human of §14.8 facing right.
fn body_input(dir: f32, right: bool, left: bool, item_angle: f32) -> PlaceInput {
    let tau = -5f32.to_radians() * dir;
    let t = Vec2::new(0.0, 1.25);
    let m = |v: Vec2| if dir < 0.0 { mirror(v) } else { v };
    PlaceInput {
        dir,
        torso_angle: tau,
        aim_source: Vec2::new(0.0, 1.40),
        cursor: Some(Vec2::new(5.0 * dir, 1.40)),
        right_shoulder: Some(t + super::rotate(m(SR), tau)),
        left_shoulder: Some(t + super::rotate(m(SL), tau)),
        right_hand: right.then(|| hand(Vec2::new(0.5, 1.48), 0.0)),
        left_hand: left.then(|| hand(Vec2::new(0.5, 1.39), 0.0)),
        stunned: false,
        incapacitated: false,
        climbing: false,
        using_controller: false,
        item_angle,
        aimable: true,
        use_hand_rotation: false,
        wobble: 0.0,
    }
}

#[test]
fn full_body_revolver_aimed() {
    // §14.8 (1).
    let i = body_input(1.0, true, false, 0.0);
    close_v(i.right_shoulder.unwrap(), (-0.03303, 1.46874), 1e-4);
    let h = Vec2::new(-0.125, -0.035);
    let p = place(&i, &req([h, h], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    close(p.theta, 0.0, 1e-5);
    let target = p.ik[0].unwrap();
    close_v(target, (0.54197, 1.48374), 1e-4);
    let a = arm_ik_angles(i.right_shoulder.unwrap(), target, UPPER, FORE, PI, 1.0, 1.4);
    close(a.arm, 1.59688, 1e-4);
    close(a.upper, 1.40817, 1e-4);
    close(a.forearm, 1.78261, 1e-4);
    // Facing left: the exact mirror.
    let i = body_input(-1.0, true, false, 0.0);
    let hf = mirror(h);
    let p = place(&i, &req([hf, hf], Vec2::new(0.70, 0.05), true, 0.0, 0.0)).unwrap();
    close(p.theta, 0.0, 1e-5);
    close(p.target_rotation, 0.0, 1e-5);
    let target = p.ik[0].unwrap();
    close_v(target, (-0.54197, 1.48374), 1e-4);
    let a = arm_ik_angles(
        i.right_shoulder.unwrap(),
        target,
        UPPER,
        FORE,
        PI,
        -1.0,
        -1.4,
    );
    close(a.upper, -1.40817, 1e-4);
    close(a.forearm, -1.78261, 1e-4);
}

#[test]
fn full_body_smg_aimed() {
    // §14.8 (2).
    let i = body_input(1.0, true, true, 0.0);
    let h = [Vec2::new(-0.15, -0.075), Vec2::new(0.13, 0.025)];
    let p = place(&i, &req(h, Vec2::new(0.45, -0.10), true, 0.0, 0.0)).unwrap();
    close_v(p.base, (0.41720, 1.37010), 1e-4);
    let (rt, lt) = (p.ik[0].unwrap(), p.ik[1].unwrap());
    close_v(rt, (0.26720, 1.29510), 1e-4);
    close_v(lt, (0.54720, 1.39510), 1e-4);
    let r = arm_ik_angles(i.right_shoulder.unwrap(), rt, UPPER, FORE, PI, 1.0, 0.5);
    close(r.upper, 0.11634, 2e-4);
    close(r.forearm, 1.95591, 2e-4);
    let l = arm_ik_angles(i.left_shoulder.unwrap(), lt, UPPER, FORE, PI, 1.0, 1.3);
    close(l.upper, 1.25349, 2e-4);
    close(l.forearm, 1.62793, 2e-4);
}

#[test]
fn full_body_pipe_follows_the_torso() {
    // §14.8 (3): a non-aimable holdable aimed.
    let tau = -5f32.to_radians();
    let mut i = body_input(1.0, true, false, tau);
    i.aimable = false;
    let h = Vec2::new(0.05, -0.025);
    let p = place(&i, &req([h, h], Vec2::new(0.28, 0.10), true, 0.0, 0.0)).unwrap();
    close(p.theta, tau, 1e-5);
    close_v(p.base, (0.25462, 1.54396), 1e-4);
    let t = p.ik[0].unwrap();
    close_v(t, (0.30225, 1.51470), 1e-4);
    let a = arm_ik_angles(i.right_shoulder.unwrap(), t, UPPER, FORE, PI, 1.0, 0.7);
    close(a.upper, 0.75817, 2e-4);
    close(a.forearm, 2.63444, 2e-4);
}

#[test]
fn full_body_revolver_idle() {
    // §14.8 (4): hanging; item angle = hand angle − π/2 × Dir.
    let h = Vec2::new(-0.125, -0.035);
    for hand_angle in [0.0f32, 0.09] {
        let mut i = body_input(1.0, true, false, hand_angle - FRAC_PI_2);
        i.right_hand = Some(hand(Vec2::new(-0.03, 0.91), hand_angle));
        let p = place(&i, &req([h, h], Vec2::ZERO, false, 0.0, 0.0)).unwrap();
        close(p.theta, hand_angle - FRAC_PI_2, 1e-5);
        assert!(p.ik == [None, None] && !p.hold_pose);
        // The gun hangs below the hand.
        assert!(p.centre.y < 0.91 - 0.1);
    }
}

/// `holdable.md` §6.6 (audit M16): hurt hands shake the aim, up to the
/// strength 1; below 0.1 nothing shows.
#[test]
fn hurt_hands_wobble() {
    use super::place::wobble;
    assert_eq!(wobble(0.0, 12.0), 0.0);
    assert_eq!(wobble(0.1, 12.0), 0.0);
    let most = |s: f32| {
        (0..2000)
            .map(|i| wobble(s, i as f32 * 0.5).abs())
            .fold(0.0, f32::max)
    };
    let (half, full) = (most(0.5), most(1.0));
    assert!(full > 0.05 && full <= 0.625, "{full}");
    assert!((half / full - 0.5).abs() < 1e-3);
    assert_eq!(most(3.0), full);
}
