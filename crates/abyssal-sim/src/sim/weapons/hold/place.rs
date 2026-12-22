// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The geometry of placing one held item after physics, free of the ECS so
//! the worked examples can be checked numerically.
//!
//! Rules: `docs/specs/holdable.md` §6.2 (placing one item), §6.3 (what the
//! data means), §6.4 (rotation smoothing), §14 (worked examples).

use std::f32::consts::{FRAC_PI_2, PI};

use abyssal_physics::Vec2;

use super::super::rotate;
use crate::sim::characters::anim::{smooth, wrap_two_pi};

/// One queued hold request (`holdable.md` §6.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoldRequest {
    /// Seconds of the request (1.0 for the equip request: the rotation
    /// snaps).
    pub dt: f32,
    /// Handles h[0] (right hand) and h[1] (left hand) in sim units, item
    /// frame, flipped with the item.
    pub handles: [Vec2; 2],
    /// Hold position p (sim units, from the shoulder; (0,0) = hanging).
    pub position: Vec2,
    /// The aim flag.
    pub aim: bool,
    /// Hold angle argument α (rad).
    pub hold_angle: f32,
    /// Relative angle ρ (rad).
    pub relative_angle: f32,
    /// The melee-aim flag.
    pub melee_aim: bool,
    /// Aim target (sim, the holder's space); `None` = the cursor.
    pub target: Option<Vec2>,
}

/// A hand limb as placement reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandFrame {
    /// World pull anchor (as solved by this tick's physics).
    pub anchor: Vec2,
    /// Body angle (rad).
    pub angle: f32,
    /// Sprite orientation (rad): the limb's own, else the ragdoll's.
    pub sprite_orientation: f32,
}

/// What placement reads of the character and the item (`holdable.md`
/// §6.2 step 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaceInput {
    /// Facing (±1).
    pub dir: f32,
    /// Torso angle τ (rad).
    pub torso_angle: f32,
    /// Aim source (sim).
    pub aim_source: Vec2,
    /// The character's smoothed cursor (sim).
    pub cursor: Option<Vec2>,
    /// World anchor A of the right shoulder joint.
    pub right_shoulder: Option<Vec2>,
    /// World anchor A of the left shoulder joint.
    pub left_shoulder: Option<Vec2>,
    /// The right hand, when the item is the right hand's item and the hand
    /// exists and is not severed.
    pub right_hand: Option<HandFrame>,
    /// The left hand, likewise.
    pub left_hand: Option<HandFrame>,
    /// Stun > 0.
    pub stunned: bool,
    /// Incapacitated.
    pub incapacitated: bool,
    /// Climbing with |TargetMovement.y| > 0.01.
    pub climbing: bool,
    /// The selected item has a controller that does not allow aiming.
    pub using_controller: bool,
    /// The item body angle before this placement (rad).
    pub item_angle: f32,
    /// The holdable is aimable.
    pub aimable: bool,
    /// `usehandrotationforholdangle`.
    pub use_hand_rotation: bool,
    /// Aim wobble (rad, §6.6).
    pub wobble: f32,
}

/// The result of placing one item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Item angle θ (rad, before ρ).
    pub theta: f32,
    /// The hold base: where the item centre is asked to go.
    pub base: Vec2,
    /// Transformed handles H[i] (rotated with the item's previous angle).
    pub handles: [Vec2; 2],
    /// The aim branch ran (§6.2 step 4).
    pub aim_branch: bool,
    /// Hold pose: the holding hands are disabled for the stance code.
    pub hold_pose: bool,
    /// Item centre c = holding hand anchor − H.
    pub centre: Vec2,
    /// Unsmoothed target rotation wrap₀..₂π(θ + ρ × Dir).
    pub target_rotation: f32,
    /// Hand IK targets (right, left); `None` = no IK for that hand.
    pub ik: [Option<Vec2>; 2],
}

/// The aim branch's hold angle α (§6.2 step 4), without wobble.
pub fn aim_hold_angle(input: &PlaceInput, target: Vec2) -> f32 {
    let dir = input.dir;
    let tau = input.torso_angle;
    let d = if input.aimable {
        dir * (target - input.aim_source)
    } else {
        Vec2::new(tau.cos(), tau.sin())
    };
    (d.y * dir).atan2(d.x) - tau * dir
}

/// Places one item (`holdable.md` §6.2 steps 2–8 and 11). `None` when the
/// item is in neither hand, has no shoulder to hold from, or the centre is
/// invalid: the item is then not moved.
pub fn place(input: &PlaceInput, req: &HoldRequest) -> Option<Placement> {
    let dir = input.dir;
    // 2.
    let aim = req.aim && !input.stunned && !input.incapacitated;
    // 3.
    let handles = [
        rotate(req.handles[0], input.item_angle),
        rotate(req.handles[1], input.item_angle),
    ];
    let (in_right, in_left) = (input.right_hand.is_some(), input.left_hand.is_some());
    if !in_right && !in_left {
        return None;
    }
    let p = req.position;
    let p_set = p != Vec2::ZERO;
    let tau = input.torso_angle;
    // 4.
    let mut alpha = req.hold_angle;
    let aim_branch = aim
        && !input.climbing
        && !input.using_controller
        && !input.stunned
        && p_set
        && !input.incapacitated;
    let mut theta = if aim_branch {
        let target = req.target.or(input.cursor).unwrap_or(input.aim_source);
        alpha = aim_hold_angle(input, target) + input.wobble;
        tau + alpha * dir
    } else if input.use_hand_rotation {
        let hand = input
            .right_hand
            .or(input.left_hand)
            .map_or(tau, |h| h.angle);
        hand + alpha * dir
    } else {
        tau + alpha * dir
    };
    // 5.
    let shoulder = input.right_shoulder.or(input.left_shoulder)?;
    let hanging = !p_set || input.climbing || input.using_controller;
    let mut base;
    if hanging {
        // 6.
        let (hand, h) = match (input.right_hand, input.left_hand) {
            (Some(r), _) => (r, handles[0]),
            (None, Some(l)) => (l, handles[1]),
            (None, None) => return None,
        };
        base = hand.anchor - h;
        theta = hand.angle + (alpha - hand.sprite_orientation + FRAC_PI_2) * dir;
    } else {
        // 7. A two-handed item ends on the left shoulder.
        base = shoulder;
        if in_right && let Some(s) = input.right_shoulder {
            base = s;
        }
        if in_left && let Some(s) = input.left_shoulder {
            base = s;
        }
        base += rotate(Vec2::new(p.x * dir, p.y), theta);
    }
    // 8.
    let centre = match (input.right_hand, input.left_hand) {
        (Some(r), _) => r.anchor - handles[0],
        (None, Some(l)) => l.anchor - handles[1],
        (None, None) => return None,
    };
    if !centre.is_valid() {
        return None;
    }
    // 11.
    let ik_on =
        !input.climbing && !input.incapacitated && p_set && (aim || !input.use_hand_rotation);
    let ik = [
        (ik_on && in_right).then(|| base + handles[0]),
        (ik_on && in_left).then(|| base + handles[1]),
    ];
    Some(Placement {
        theta,
        base,
        handles,
        aim_branch,
        hold_pose: !hanging,
        centre,
        target_rotation: wrap_two_pi(theta + req.relative_angle * dir),
        ik,
    })
}

/// Rotation smoothing (`holdable.md` §6.4): from the current body angle
/// towards `target` (already wrapped to [0, 2π)) with factor 25 × dt; a
/// snap when `snap` (the facing changed since the last placement) or the
/// [0, 2π) difference exceeds π.
pub fn smooth_rotation(current: f32, target: f32, dt: f32, snap: bool) -> f32 {
    let current = wrap_two_pi(current);
    if snap || (target - current).abs() > PI {
        return target;
    }
    smooth(current, target, 25.0 * dt)
}

/// The equip rotation offset e (`holdable.md` §5.5, rad).
pub fn equip_offset(degrees: f32, duration: f32, timer: f32) -> f32 {
    if degrees.abs() < 1e-4 {
        return 0.0;
    }
    let t = if duration > 0.0 {
        (timer / duration).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (degrees + (0.0 - degrees) * t).to_radians()
}

/// The aim wobble for a strength (0–1 counts) at the time `t` (s): a slow
/// sway and a quarter of a fast tremble (`holdable.md` §6.6).
pub fn wobble(strength: f32, t: f32) -> f32 {
    if strength <= 0.1 {
        return 0.0;
    }
    let map = abyssal_core::perlin::noise_map();
    let slow = map.sample(t / 220.0, t / 240.0) - 0.5;
    let fast = map.sample(t / 20.0, t / 30.0) - 0.5;
    (slow + 0.25 * fast) * strength.min(1.0)
}

/// The swing noise offset (`holdable.md` §5.4) for a phase in [0, 1).
pub fn swing_offset(amount: Vec2, speed: f32, phase: f32) -> Vec2 {
    let map = abyssal_core::perlin::noise_map();
    let p = phase * speed * 0.1;
    Vec2::new(
        amount.x * (map.sample(p, p) - 0.5),
        amount.y * (map.sample(p + 0.5, p + 0.5) - 0.5),
    )
}
