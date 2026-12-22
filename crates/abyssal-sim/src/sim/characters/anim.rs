// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shared animation controller state and helpers.
//!
//! Rules: docs/specs/animation.md §1 (smooth step, pulling, rotating, pull
//! joints, small math), §3 (controller state, parameter selection, speeds,
//! constant torque), §4 (input → target movement), §7 (foot and hand IK,
//! limb lengths), §11 (falling prone), §15 step 4 and §16.6 (ray-checked
//! limb placement), §18 (step events).
//!
//! Most of this is per tick and ignores dt on purpose (§1.1): the original
//! runs at a fixed 60 Hz and a dt-scaled rewrite would change results.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use abyssal_content::characters::{
    AnimationDetail, AnimationParams, AnimationType, CharacterPrefabs, LimbType,
};
use abyssal_physics::{BodyHandle, BodyType, Vec2, World as Solver};

use crate::physics::category;

use super::math::{len, mul, normalize};
use super::ragdoll::{Limb, Ragdoll, apply_impulse, pose, set_pose, velocity, warn_err};
use super::update::{Cx, sign};
use super::{Character, CharacterEvent};

/// The constant time step the rotation helper predicts with (§1.4).
const PREDICT: f32 = 1.0 / 60.0;
/// `pull` refuses targets farther than this from the pull point (m, §1.3).
const PULL_RANGE: f32 = 100.0;
/// A pull joint target farther than this from its anchor is refused (m,
/// §1.5).
const PULL_JOINT_RANGE: f32 = 50.0;
/// "Nearly zero" for input-like values (see the implementation status of
/// `animation.md`: the exact epsilon is an assumption).
pub(crate) const NEARLY_ZERO: f32 = 1e-4;

/// Movement keys of a controlled character (§4.1), set through
/// [`crate::Simulation::set_character_input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MovementInput {
    /// Left held.
    pub left: bool,
    /// Right held.
    pub right: bool,
    /// Up held.
    pub up: bool,
    /// Down held.
    pub down: bool,
    /// Run held.
    pub run: bool,
    /// Crouch held.
    pub crouch: bool,
    /// The Ragdoll input held (`ragdoll.md` §9.3, controlled character).
    pub ragdoll: bool,
}

/// The controller's animation state (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimState {
    /// Nothing special.
    #[default]
    None,
    /// Climbing a ladder.
    Climbing,
    /// Using an item.
    UsingItem,
    /// Struggling.
    Struggle,
    /// Doing CPR.
    Cpr,
    /// Using an item while climbing.
    UsingItemWhileClimbing,
}

impl AnimState {
    /// Climbing or using an item while climbing.
    pub fn climbing(self) -> bool {
        matches!(self, Self::Climbing | Self::UsingItemWhileClimbing)
    }

    /// Using an item (on foot or while climbing).
    pub fn using_item(self) -> bool {
        matches!(self, Self::UsingItem | Self::UsingItemWhileClimbing)
    }
}

/// A ladder the character holds (§10 inputs), in world px: the selected
/// ladder item's grip (`interaction.md` §8.4, set by the interaction stage
/// every tick) or a debug grip from
/// [`crate::Simulation::set_character_ladder`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LadderGrip {
    /// Left edge (world px).
    pub left: f32,
    /// Top edge (world px).
    pub top: f32,
    /// Width (px).
    pub width: f32,
    /// Height (px), already extended over a stacked ladder (§10 step 4).
    pub height: f32,
    /// The ladder's submarine.
    pub sub: Option<usize>,
}

/// What the controllers need of the items a character holds and uses,
/// written before the controllers pass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct InHand {
    /// Aim is held.
    pub aim: bool,
    /// The right and the left hand hold something.
    pub full: [bool; 2],
    /// What they hold controls the pose (`controlpose`).
    pub controls_pose: [bool; 2],
    /// Where the selected item is (world px).
    pub used: Option<[f32; 2]>,
    /// A bunk or chair keeps the pose while an item is selected: no
    /// standing (§5 step 13).
    pub seated: bool,
    /// It holds on to a rope: no running.
    pub rope: bool,
}

/// Limb lengths for the IK (§7.3), metres.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LimbLengths {
    /// Upper arm.
    pub upper_arm: f32,
    /// Forearm plus hand to its pull position.
    pub forearm: f32,
    /// Thigh.
    pub thigh: f32,
    /// Shin plus foot to its pull position.
    pub shin: f32,
}

/// Everything the animation controllers keep between ticks (the
/// controller part of the original's ragdoll).
#[derive(Debug, Clone)]
pub struct Animator {
    /// Parameter sets by type (`None`: the species does not use the type).
    pub walk: Option<AnimationParams>,
    /// Run.
    pub run: Option<AnimationParams>,
    /// Crouch (humanoids).
    pub crouch: Option<AnimationParams>,
    /// SwimSlow.
    pub swim_slow: Option<AnimationParams>,
    /// SwimFast.
    pub swim_fast: Option<AnimationParams>,
    /// A forced animation type (editor, status effects; hook).
    pub forced: Option<AnimationType>,
    /// Animation state (§3.2).
    pub state: AnimState,
    /// Wanted facing (+1 right, −1 left).
    pub target_dir: f32,
    /// Walk-cycle phase (rad, unbounded).
    pub walk_pos: f32,
    /// Swim leg cycle.
    pub leg_cycle: f32,
    /// Swim hand cycle.
    pub hand_cycle: f32,
    /// Crouching (humanoids).
    pub crouching: bool,
    /// Swimming state with hysteresis (humanoids, §5 step 13).
    pub swimming: bool,
    /// Swim-state lock timer (s).
    pub swim_lock: f32,
    /// Death animation timer (s).
    pub death_timer: f32,
    /// Falling-prone timer while unable to move (s).
    pub fall_timer: f32,
    /// Use-item timer (s).
    pub use_item_timer: f32,
    /// `forceslowclimbing`: it climbs at walking speed only.
    pub slow_climber: bool,
    /// What the hands reach for this tick (§12.1).
    pub reach: Option<super::use_item::Reach>,
    /// Flipping is locked until this game time (s, §3.5).
    pub flip_lock_until: f64,
    /// Fish flip timer (§16.6).
    pub flip_timer: f32,
    /// Fish flip cooldown (§16.6).
    pub flip_cooldown: f32,
    /// Game time the character was created (fish settle delay, §16.2).
    pub created_at: f64,
    /// Speed multiplier of the last control update.
    pub speed_multiplier: f32,
    /// What effects stacked for it: the greatest above and the smallest
    /// below 1; the health update adds afflictions and stats.
    pub speed_stack: [f32; 2],
    /// Movement penalties of injuries.
    pub penalties: super::slowdown::Penalties,
    /// An `invertcontrols` affliction swaps the directions (§4.1).
    pub inverted: bool,
    /// Running is banned for this long (s, the `DisableRunning` property).
    pub no_running: f32,
    /// Temporary animations (§3.9).
    pub swaps: super::slowdown::Swaps,
    /// Per-limb "disabled" flags of this tick (§1.7).
    pub disabled: Vec<bool>,
    /// Aiming this tick: set by the held-item placement of the previous
    /// tick (`holdable.md` §6.7), cleared at the end of the controller.
    pub aiming: bool,
    /// Melee aiming this tick (`holdable.md` §6.2 step 1, §6.7).
    pub melee_aiming: bool,
    /// The aiming flag copied before it was cleared ("is aiming", §6.7).
    pub was_aiming: bool,
    /// The melee-aiming flag copied before it was cleared.
    pub was_melee_aiming: bool,
    /// The facing the held-item placement saw last (one per character,
    /// `holdable.md` §6.4); 0 before the first placement.
    pub hold_prev_dir: f32,
    /// The ladder held, if any (§10 hook).
    pub ladder: Option<LadderGrip>,
    /// Snapped climbing foot heights of the last tick (left, right).
    pub climb_feet: [Option<f32>; 2],
    /// Limb lengths (§7.3), measured at spawn.
    pub lengths: LimbLengths,
    /// The upper arm's sprite orientation (rad, §7.2).
    pub upper_arm_orientation: f32,
    /// CPR animation timer (s, `cpr-and-dragging.md` §4.2), f32 like the
    /// original so the tick counts match (§4.3).
    pub cpr_timer: f32,
    /// CPR pump timer (s).
    pub cpr_pump_timer: f32,
    /// Game time of the last CPR revive that gave skill (s, §4.2 step 12).
    pub last_revive_time: f64,
    /// `CanRunWhileDragging` of this tick (`cpr-and-dragging.md` §1), set by
    /// the interaction stage before the control step reads it.
    pub run_while_dragging: bool,
    /// Held and used items.
    pub hand: InHand,
    /// Eating timer of a non-humanoid holder (`animation.md` §16.8).
    pub eat_timer: f32,
    /// The enemy AI's reverse flag (`animation.md` §16.2 step 6,
    /// `ai-enemy.md` §8.4): the fish swims backwards.
    pub ai_reverse: bool,
    /// The enemy AI forbids flipping (`ai-enemy.md` §7.7).
    pub ai_no_flip: bool,
}

impl Default for Animator {
    fn default() -> Self {
        Self {
            walk: None,
            run: None,
            crouch: None,
            swim_slow: None,
            swim_fast: None,
            forced: None,
            state: AnimState::None,
            target_dir: 1.0,
            walk_pos: 0.0,
            leg_cycle: 0.0,
            hand_cycle: 0.0,
            crouching: false,
            swimming: false,
            swim_lock: 0.0,
            death_timer: 0.0,
            fall_timer: 0.0,
            use_item_timer: 0.0,
            slow_climber: false,
            reach: None,
            flip_lock_until: 0.0,
            flip_timer: 0.0,
            flip_cooldown: 0.0,
            created_at: 0.0,
            speed_multiplier: 1.0,
            speed_stack: [1.0; 2],
            penalties: Default::default(),
            inverted: false,
            no_running: 0.0,
            swaps: Default::default(),
            disabled: Vec::new(),
            aiming: false,
            melee_aiming: false,
            was_aiming: false,
            was_melee_aiming: false,
            hold_prev_dir: 0.0,
            ladder: None,
            climb_feet: [None; 2],
            lengths: LimbLengths::default(),
            upper_arm_orientation: PI,
            cpr_timer: 0.0,
            cpr_pump_timer: 0.0,
            last_revive_time: 0.0,
            run_while_dragging: true,
            hand: InHand::default(),
            eat_timer: 0.0,
            ai_reverse: false,
            ai_no_flip: false,
        }
    }
}

impl Animator {
    /// The animator of a freshly spawned character: parameter sets from the
    /// species, limb lengths from the built ragdoll.
    pub fn new(prefabs: &CharacterPrefabs, species: &str, rd: &Ragdoll, time: f64) -> Self {
        let get = |t| prefabs.animation(species, t).cloned();
        Self {
            walk: get(AnimationType::Walk),
            run: get(AnimationType::Run),
            crouch: get(AnimationType::Crouch),
            swim_slow: get(AnimationType::SwimSlow),
            swim_fast: get(AnimationType::SwimFast),
            swaps: super::slowdown::Swaps::new(prefabs.animation_variants(species)),
            created_at: time,
            disabled: vec![false; rd.limbs.len()],
            lengths: measure_lengths(rd),
            upper_arm_orientation: upper_arm_orientation(rd),
            ..Self::default()
        }
    }

    /// The parameter set of a type.
    pub fn params(&self, t: AnimationType) -> Option<&AnimationParams> {
        match t {
            AnimationType::Walk => self.walk.as_ref(),
            AnimationType::Run => self.run.as_ref(),
            AnimationType::Crouch => self.crouch.as_ref(),
            AnimationType::SwimSlow => self.swim_slow.as_ref(),
            AnimationType::SwimFast => self.swim_fast.as_ref(),
            AnimationType::NotDefined => None,
        }
    }

    /// `movementspeed` of a type (0 when the type is missing).
    fn speed(&self, t: AnimationType) -> f32 {
        self.params(t).map_or(0.0, |p| p.common.movement_speed)
    }

    /// Whether limb `i` is disabled this tick.
    pub fn is_disabled(&self, i: usize) -> bool {
        self.disabled.get(i).copied().unwrap_or(false)
    }

    /// Clears the per-tick limb flags (§5 step 15, §16.2).
    pub fn clear_disabled(&mut self, limbs: usize) {
        self.disabled.clear();
        self.disabled.resize(limbs, false);
    }

    /// "Moving fast" (§3.3).
    pub fn moving_fast(&self, rd: &Ragdoll) -> bool {
        let tm = rd.target_movement;
        if rd.in_water || !rd.params.can_walk {
            let avg =
                (self.speed(AnimationType::SwimSlow) + self.speed(AnimationType::SwimFast)) / 2.0;
            len(tm) > avg + 0.0001
        } else if self.state.climbing() {
            let climb = |t| {
                self.params(t)
                    .and_then(|p| p.grounded())
                    .map_or(0.0, |g| g.climb_speed)
            };
            tm.y.abs() > (climb(AnimationType::Walk) + climb(AnimationType::Run)) / 2.0
        } else {
            let avg = (self.speed(AnimationType::Walk) + self.speed(AnimationType::Run)) / 2.0;
            tm.x.abs() > avg
        }
    }

    /// The current parameter type (§3.3).
    pub fn current_type(&self, humanoid: bool, rd: &Ragdoll) -> AnimationType {
        if let Some(t) = self.forced {
            return t;
        }
        if rd.in_water || !rd.params.can_walk {
            return if self.moving_fast(rd) {
                AnimationType::SwimFast
            } else {
                AnimationType::SwimSlow
            };
        }
        self.grounded_type(humanoid, rd)
    }

    /// The current grounded type, also while swimming (§3.4).
    pub fn grounded_type(&self, humanoid: bool, rd: &Ragdoll) -> AnimationType {
        if let Some(t) = self.forced {
            t
        } else if humanoid && self.crouching {
            AnimationType::Crouch
        } else if self.moving_fast(rd) {
            AnimationType::Run
        } else {
            AnimationType::Walk
        }
    }

    /// The current swimming type, also out of water (§3.4).
    pub fn swim_type(&self, rd: &Ragdoll) -> AnimationType {
        if let Some(t) = self.forced {
            t
        } else if self.moving_fast(rd) {
            AnimationType::SwimFast
        } else {
            AnimationType::SwimSlow
        }
    }

    /// How much lower a crouching body stands when it does not move (m).
    pub fn crouch_drop(&self) -> f32 {
        self.crouch
            .as_ref()
            .and_then(|p| match &p.detail {
                AnimationDetail::HumanoidGrounded(_, h) => h.crouch.as_ref(),
                _ => None,
            })
            .map_or(0.0, |c| c.move_down_amount_when_stationary)
    }

    /// Aiming for the controllers (§5): with a pose-controlling item, a
    /// readied melee weapon, or Aim held during a flip lock.
    pub fn aims(&self, time: f64) -> bool {
        self.aiming || self.melee_aiming || (self.flip_lock_until > time && self.hand.aim)
    }

    /// The current parameters (§3.3).
    pub fn current(&self, humanoid: bool, rd: &Ragdoll) -> Option<&AnimationParams> {
        self.params(self.current_type(humanoid, rd))
    }

    /// "Moving backwards" (§3.3).
    pub fn moving_backwards(&self, humanoid: bool, rd: &Ragdoll) -> bool {
        if rd.in_water || self.state.climbing() {
            return false;
        }
        if sign(rd.target_movement.x) != -rd.dir {
            return false;
        }
        let non_flipping_fish = self
            .current(humanoid, rd)
            .is_some_and(|p| matches!(&p.detail, AnimationDetail::FishGrounded(_, g) if !g.flip));
        !non_flipping_fish
    }

    /// The current speed (§3.6) for `run`.
    pub fn current_speed(&self, humanoid: bool, rd: &Ragdoll, run: bool) -> f32 {
        if rd.in_water || !rd.params.can_walk {
            return self.speed(if run {
                AnimationType::SwimFast
            } else {
                AnimationType::SwimSlow
            });
        }
        let t = if run {
            AnimationType::Run
        } else if humanoid && self.crouching {
            AnimationType::Crouch
        } else {
            AnimationType::Walk
        };
        let Some(p) = self.params(t) else {
            tracing::warn!("animation: no {} parameters for a walk speed", t.name());
            return 0.0;
        };
        let Some(g) = p.grounded() else {
            tracing::warn!("animation: {} parameters have no walk speed", t.name());
            return 0.0;
        };
        let mut speed = p.common.movement_speed;
        if self.moving_backwards(humanoid, rd) {
            speed *= g.backwards_movement_multiplier;
        }
        speed
    }
}

// ---------------------------------------------------------------------------
// §1 helpers.

/// `s(t) = 3t² − 2t³` with t clamped to [0, 1], in double (§1.2).
pub fn smooth_factor(t: f32) -> f64 {
    let t = if t.is_nan() {
        0.0
    } else {
        f64::from(t).clamp(0.0, 1.0)
    };
    t * t * (3.0 - 2.0 * t)
}

/// Smooths `from` toward `to` with factor `t` (§1.2).
pub fn smooth(from: f32, to: f32, t: f32) -> f32 {
    let s = smooth_factor(t);
    if s >= 1.0 {
        return to;
    }
    (f64::from(from) + (f64::from(to) - f64::from(from)) * s) as f32
}

/// [`smooth`] per component.
pub fn smooth_v(from: Vec2, to: Vec2, t: f32) -> Vec2 {
    Vec2::new(smooth(from.x, to.x, t), smooth(from.y, to.y, t))
}

/// Plain linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// [`lerp`] per component.
pub fn lerp_v(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

/// Clamped inverse lerp (§1.6).
pub fn inverse_lerp(lo: f32, hi: f32, v: f32) -> f32 {
    if lo == hi {
        return if v >= hi { 1.0 } else { 0.0 };
    }
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Clamp with the lower bound applied last (wins when `lo > hi`).
pub fn clamp_lo_wins(v: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi).max(lo)
}

/// Wraps an angle to (−π, π].
pub fn wrap_pi(a: f32) -> f32 {
    if !a.is_finite() {
        return a;
    }
    let mut r = a % TAU;
    if r <= -PI {
        r += TAU;
    } else if r > PI {
        r -= TAU;
    }
    r
}

/// Wraps an angle to [0, 2π).
pub fn wrap_two_pi(a: f32) -> f32 {
    if !a.is_finite() {
        return a;
    }
    let r = a % TAU;
    if r < 0.0 { r + TAU } else { r }
}

/// The shortest signed angle from `from` to `to`.
pub fn shortest(from: f32, to: f32) -> f32 {
    wrap_pi(to - from)
}

/// Shifts `a` by whole turns to within π of `reference`.
pub fn near(a: f32, reference: f32) -> f32 {
    reference + wrap_pi(a - reference)
}

/// `angle(v)` (§1.6).
pub fn angle_of(v: Vec2) -> f32 {
    v.y.atan2(v.x)
}

/// `up(θ)` (§1.6).
pub fn up(theta: f32) -> Vec2 {
    Vec2::new(-theta.sin(), theta.cos())
}

/// Rotates a vector counter-clockwise.
pub fn rotate_v(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(c * v.x - s * v.y, s * v.x + c * v.y)
}

/// Truncates toward zero to a multiple of `d` (§1.6).
pub fn round_to_step(v: f32, d: f32) -> f32 {
    if d == 0.0 {
        return v;
    }
    (v / d).trunc() * d
}

/// The angle opposite side `a` by the law of cosines; 1.0 rad when the
/// triangle is impossible (§1.6).
pub fn triangle_angle(a: f32, b: f32, c: f32) -> f32 {
    let r = ((b * b + c * c - a * a) / (2.0 * b * c)).acos();
    if r.is_nan() { 1.0 } else { r }
}

/// The torque `rotate` applies (§1.4).
pub fn rotate_torque(mass: f32, angle: f32, omega: f32, target: f32, k: f32, wrap: bool) -> f32 {
    mass * rotate_error(angle, omega, target, wrap) * 60.0 * k / 100.0
}

fn rotate_error(angle: f32, omega: f32, target: f32, wrap: bool) -> f32 {
    let predicted = angle + omega * PREDICT;
    if wrap {
        shortest(predicted, target)
    } else {
        (target - predicted).clamp(-PI, PI)
    }
}

/// Rotates a body toward an angle (§1.4).
pub fn rotate(solver: &mut Solver, body: BodyHandle, target: f32, k: f32, wrap: bool) {
    let Some(b) = solver.body(body) else {
        return;
    };
    if !target.is_finite() || !k.is_finite() {
        return;
    }
    let e = rotate_error(b.angle(), b.angular_velocity(), target, wrap);
    if b.body_type() == BodyType::Kinematic {
        warn_err(
            "angular velocity",
            solver.set_angular_velocity(body, e * 60.0 * k / 100.0),
        );
        return;
    }
    torque(solver, body, b.mass() * e * 60.0 * k / 100.0);
}

/// Applies a torque through the body helper's validity check.
pub fn torque(solver: &mut Solver, body: BodyHandle, t: f32) {
    if !t.is_finite() || t.abs() > 1e10 {
        tracing::warn!("animation: refused an invalid torque");
        return;
    }
    warn_err("torque", solver.apply_torque(body, t));
}

/// `pull` (§1.3): an impulse at `point` (the body centre when `None`).
pub fn pull(solver: &mut Solver, body: BodyHandle, target: Vec2, k: f32, point: Option<Vec2>) {
    let Some(b) = solver.body(body) else {
        return;
    };
    let p = point.unwrap_or(b.position());
    let d = target - p;
    if !d.is_valid() || !k.is_finite() || len(d) > PULL_RANGE {
        return;
    }
    let v = b.linear_velocity();
    let impulse = mul(mul(d, k) - mul(v, 0.5), b.mass());
    apply_impulse(solver, body, impulse, p);
}

/// The world position of a limb's pull anchor.
pub fn pull_point(solver: &Solver, limb: &Limb) -> Vec2 {
    solver
        .body(limb.body)
        .map_or(Vec2::ZERO, |b| b.world_point(limb.pull_anchor))
}

/// `MoveLimb` (§1.3).
pub fn move_limb(solver: &mut Solver, limb: &Limb, target: Vec2, k: f32, from_centre: bool) {
    let point = (!from_centre).then(|| pull_point(solver, limb));
    pull(solver, limb.body, target, k, point);
}

/// Sets a limb's pull-joint target and enables the joint (§1.5); refused
/// (logged) when invalid or farther than 50 m from the anchor.
pub fn set_pull_target(solver: &mut Solver, limb: &Limb, target: Vec2) {
    let Some(j) = limb.pull_joint else {
        return;
    };
    let anchor = pull_point(solver, limb);
    if !target.is_valid() || len(target - anchor) > PULL_JOINT_RANGE {
        tracing::warn!("animation: refused a pull target far from limb {}", limb.id);
        return;
    }
    warn_err("pull target", solver.set_mouse_target(j, target));
    warn_err("pull joint", solver.set_joint_enabled(j, true));
}

/// The current pull-joint target of a limb.
pub fn pull_target(solver: &Solver, limb: &Limb) -> Option<Vec2> {
    limb.pull_joint.and_then(|j| solver.joint_anchor_a(j))
}

/// Enables a limb's pull joint without moving its target.
pub fn enable_pull(solver: &mut Solver, limb: &Limb) {
    if let Some(j) = limb.pull_joint {
        warn_err("pull joint", solver.set_joint_enabled(j, true));
    }
}

/// Whether a limb's pull joint is enabled.
pub fn pull_enabled(solver: &Solver, limb: &Limb) -> bool {
    limb.pull_joint
        .and_then(|j| solver.joint(j))
        .is_some_and(|j| j.is_enabled())
}

/// Angular velocity of a body.
pub fn omega(solver: &Solver, body: BodyHandle) -> f32 {
    solver.body(body).map_or(0.0, |b| b.angular_velocity())
}

/// Mass of a body.
pub fn mass(solver: &Solver, body: BodyHandle) -> f32 {
    solver.body(body).map_or(0.0, |b| b.mass())
}

// ---------------------------------------------------------------------------
// Limbs and joints.

/// The first limb of a type, severed ones included.
pub fn limb_any(rd: &Ragdoll, t: LimbType) -> Option<usize> {
    rd.limbs.iter().position(|l| l.limb_type == t)
}

/// The joint between limbs `a` and `b` (either order): its index and the
/// local anchor on `on` (one of the two).
pub fn joint_anchor(rd: &Ragdoll, a: usize, b: usize, on: usize) -> Option<(usize, Vec2)> {
    rd.joints.iter().enumerate().find_map(|(i, j)| {
        let j = j.as_ref()?;
        let pair = (j.limb_a == a && j.limb_b == b) || (j.limb_a == b && j.limb_b == a);
        if !pair {
            return None;
        }
        if j.limb_a == on {
            Some((i, j.anchor_a))
        } else if j.limb_b == on {
            Some((i, j.anchor_b))
        } else {
            None
        }
    })
}

/// The joint linking limb `limb` to a limb of one of `parents` (first match
/// in joint order): joint index and the local anchor on `limb`.
fn parent_joint(rd: &Ragdoll, limb: usize, parents: &[LimbType]) -> Option<(usize, Vec2)> {
    rd.joints.iter().enumerate().find_map(|(i, j)| {
        let j = j.as_ref()?;
        let (other, own) = if j.limb_a == limb {
            (j.limb_b, j.anchor_a)
        } else if j.limb_b == limb {
            (j.limb_a, j.anchor_b)
        } else {
            return None;
        };
        let t = rd.limbs.get(other)?.limb_type;
        parents.contains(&t).then_some((i, own))
    })
}

/// Limb types of one side.
#[derive(Debug, Clone, Copy)]
pub struct Side {
    /// Hand.
    pub hand: LimbType,
    /// Forearm.
    pub forearm: LimbType,
    /// Upper arm.
    pub arm: LimbType,
    /// Foot.
    pub foot: LimbType,
    /// Shin (`…Leg`).
    pub shin: LimbType,
    /// Thigh.
    pub thigh: LimbType,
}

/// The left side.
pub const LEFT: Side = Side {
    hand: LimbType::LeftHand,
    forearm: LimbType::LeftForearm,
    arm: LimbType::LeftArm,
    foot: LimbType::LeftFoot,
    shin: LimbType::LeftLeg,
    thigh: LimbType::LeftThigh,
};

/// The right side.
pub const RIGHT: Side = Side {
    hand: LimbType::RightHand,
    forearm: LimbType::RightForearm,
    arm: LimbType::RightArm,
    foot: LimbType::RightFoot,
    shin: LimbType::RightLeg,
    thigh: LimbType::RightThigh,
};

/// The side a hand, arm, foot or leg part belongs to.
pub fn side_of(t: LimbType) -> Side {
    match t {
        LimbType::LeftHand
        | LimbType::LeftArm
        | LimbType::LeftForearm
        | LimbType::LeftFoot
        | LimbType::LeftLeg
        | LimbType::LeftThigh => LEFT,
        _ => RIGHT,
    }
}

/// Distance between two local anchors.
fn dist(a: Vec2, b: Vec2) -> f32 {
    len(a - b)
}

/// §7.3: one arm's lengths, `None` when the chain is incomplete.
fn arm_lengths(rd: &Ragdoll, side: Side) -> Option<(f32, f32)> {
    let arm = limb_any(rd, side.arm)?;
    let hand = limb_any(rd, side.hand)?;
    let (_, shoulder) = parent_joint(rd, arm, &[LimbType::Torso, LimbType::Waist])?;
    let forearm = limb_any(rd, side.forearm);
    let elbow_on_arm = forearm
        .and_then(|f| joint_anchor(rd, arm, f, arm))
        .or_else(|| joint_anchor(rd, arm, hand, arm))?
        .1;
    let upper = dist(shoulder, elbow_on_arm);
    let hand_pull = rd.limbs[hand].pull_anchor;
    let fore = match forearm {
        Some(f) => {
            let elbow = joint_anchor(rd, arm, f, f)?.1;
            let wrist = joint_anchor(rd, f, hand, f)?.1;
            let wrist_on_hand = joint_anchor(rd, f, hand, hand)?.1;
            dist(elbow, wrist) + dist(wrist_on_hand, hand_pull)
        }
        None => dist(joint_anchor(rd, arm, hand, hand)?.1, hand_pull),
    };
    Some((upper, fore))
}

/// §7.3: one leg's lengths.
fn leg_lengths(rd: &Ragdoll, side: Side) -> Option<(f32, f32)> {
    let thigh = limb_any(rd, side.thigh)?;
    let shin = limb_any(rd, side.shin)?;
    let foot = limb_any(rd, side.foot)?;
    let (_, hip) = parent_joint(rd, thigh, &[LimbType::Waist, LimbType::Torso])?;
    let knee_on_thigh = joint_anchor(rd, thigh, shin, thigh)?.1;
    let knee_on_shin = joint_anchor(rd, thigh, shin, shin)?.1;
    let ankle_on_shin = joint_anchor(rd, shin, foot, shin)?.1;
    let ankle_on_foot = joint_anchor(rd, shin, foot, foot)?.1;
    let upper = dist(hip, knee_on_thigh);
    let lower = dist(knee_on_shin, ankle_on_shin) + dist(ankle_on_foot, rd.limbs[foot].pull_anchor);
    Some((upper, lower))
}

/// Limb lengths (§7.3): the right arm is used for both arms; the legs are
/// measured on the right too (left as a fallback).
pub fn measure_lengths(rd: &Ragdoll) -> LimbLengths {
    let (upper_arm, forearm) = arm_lengths(rd, RIGHT)
        .or_else(|| arm_lengths(rd, LEFT))
        .unwrap_or((0.0, 0.0));
    let (thigh, shin) = leg_lengths(rd, RIGHT)
        .or_else(|| leg_lengths(rd, LEFT))
        .unwrap_or((0.0, 0.0));
    LimbLengths {
        upper_arm,
        forearm,
        thigh,
        shin,
    }
}

/// The upper arm's sprite orientation (rad): its own `spriteorientation`,
/// else the ragdoll's `spritesheetorientation` (assumption, see the
/// implementation status).
fn upper_arm_orientation(rd: &Ragdoll) -> f32 {
    let own = rd
        .params
        .limbs
        .iter()
        .find(|l| matches!(l.limb_type, LimbType::RightArm | LimbType::LeftArm))
        .and_then(|l| l.element.attr("spriteorientation"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite());
    own.unwrap_or(rd.params.spritesheet_orientation)
        .to_radians()
}

// ---------------------------------------------------------------------------
// §7 IK.

/// Foot IK (§7.1).
#[allow(clippy::too_many_arguments)]
pub fn foot_ik(
    solver: &mut Solver,
    rd: &Ragdoll,
    lengths: LimbLengths,
    foot: usize,
    target: Vec2,
    leg_torque: f32,
    foot_torque: f32,
    foot_angle: f32,
) {
    if !target.is_valid() {
        tracing::error!("animation: invalid foot target");
        return;
    }
    let Some(foot_limb) = rd.limbs.get(foot) else {
        return;
    };
    let side = side_of(foot_limb.limb_type);
    let Some(thigh) = limb_any(rd, side.thigh) else {
        return;
    };
    let shin = limb_any(rd, side.shin);
    let Some((joint, _)) = parent_joint(rd, thigh, &[LimbType::Waist, LimbType::Torso]) else {
        return;
    };
    let Some(Some(j)) = rd.joints.get(joint) else {
        return;
    };
    let hip = if j.limb_a == thigh {
        solver.joint_anchor_a(j.handle)
    } else {
        solver.joint_anchor_b(j.handle)
    };
    let Some(hip) = hip else {
        return;
    };
    let (upper, lower) = (lengths.thigh, lengths.shin);
    let c = len(target - hip).max((upper - lower).abs());
    let reference = rd
        .limb_of_type(LimbType::Torso)
        .or_else(|| rd.main_limb())
        .map_or(0.0, |t| pose(solver, rd.limbs[t].body).angle);
    let leg_angle = near(angle_of(target - hip) + FRAC_PI_2, reference);
    let (mut ub, mut lb) = if c >= upper + lower {
        (0.0, 0.0)
    } else {
        (
            triangle_angle(lower, upper, c),
            triangle_angle(upper, lower, c),
        )
    };
    let dir = rd.dir;
    let mut leg_torque = leg_torque;
    let shin_severed = shin.is_none_or(|s| rd.limbs[s].severed);
    if foot_limb.severed || shin_severed {
        leg_torque *= 10.0;
        ub = leg_angle * dir * 0.5;
        lb = ub;
    }
    let thigh_l = &rd.limbs[thigh];
    if !thigh_l.severed {
        let k = thigh_l.mass * leg_torque;
        rotate(solver, thigh_l.body, leg_angle + ub * dir, k, false);
    }
    if let Some(s) = shin.map(|s| &rd.limbs[s])
        && !s.severed
    {
        rotate(
            solver,
            s.body,
            leg_angle - lb * dir,
            s.mass * leg_torque,
            false,
        );
    }
    if !foot_limb.severed {
        let k = foot_limb.mass * foot_torque;
        rotate(
            solver,
            foot_limb.body,
            leg_angle - (lb + foot_angle) * dir,
            k,
            false,
        );
    }
}

/// The target angles of hand IK (§7.2): the arm direction and the upper
/// arm and forearm targets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArmIkAngles {
    /// The direction from the shoulder to the target as a limb angle,
    /// shifted to the same revolution as the upper arm.
    pub arm: f32,
    /// Upper arm target angle.
    pub upper: f32,
    /// Forearm target angle.
    pub forearm: f32,
}

/// Hand IK angles (§7.2): the target distance clamped to
/// [|u − f|, u + f − 0.01], the arm angle shifted to within π of
/// `reference` (the upper arm's current angle), the elbow bent by the law
/// of cosines towards the facing.
pub fn arm_ik_angles(
    shoulder: Vec2,
    target: Vec2,
    upper: f32,
    fore: f32,
    upper_arm_orientation: f32,
    dir: f32,
    reference: f32,
) -> ArmIkAngles {
    let c = len(target - shoulder).clamp((upper - fore).abs(), (upper + fore - 0.01).max(0.0));
    let arm = near(
        angle_of(target - shoulder) + upper_arm_orientation - FRAC_PI_2,
        reference,
    );
    let ub = triangle_angle(fore, upper, c) * dir;
    let lb = triangle_angle(upper, fore, c) * dir;
    ArmIkAngles {
        arm,
        upper: arm - ub,
        forearm: arm + lb,
    }
}

/// Hand IK (§7.2).
#[allow(clippy::too_many_arguments)]
pub fn hand_ik(
    solver: &mut Solver,
    rd: &Ragdoll,
    anim: &Animator,
    hand: usize,
    target: Vec2,
    arm_torque: f32,
    hand_torque: f32,
    max_omega: f32,
) {
    if !target.is_valid() {
        return;
    }
    let Some(hand_limb) = rd.limbs.get(hand) else {
        return;
    };
    let side = side_of(hand_limb.limb_type);
    let Some(arm) = rd.limb_of_type(side.arm) else {
        return;
    };
    let Some((joint, _)) = parent_joint(rd, arm, &[LimbType::Torso, LimbType::Waist]) else {
        return;
    };
    let Some(Some(j)) = rd.joints.get(joint) else {
        return;
    };
    let Some(shoulder) = solver.joint_anchor_a(j.handle) else {
        return;
    };
    let arm_l = &rd.limbs[arm];
    let arm_pose = pose(solver, arm_l.body);
    let angles = arm_ik_angles(
        shoulder,
        target,
        anim.lengths.upper_arm,
        anim.lengths.forearm,
        anim.upper_arm_orientation,
        rd.dir,
        arm_pose.angle,
    );
    if omega(solver, arm_l.body).abs() < max_omega {
        let k = 100.0 * arm_torque * arm_l.mass;
        rotate(solver, arm_l.body, angles.upper, k, false);
    }
    let forearm = rd.limb_of_type(side.forearm).map(|f| &rd.limbs[f]);
    let mut hand_target = angles.arm;
    if let Some(f) = forearm {
        if omega(solver, f.body).abs() < max_omega {
            let k = 100.0 * hand_torque * f.mass;
            rotate(solver, f.body, angles.forearm, k, false);
        }
        hand_target = angles.forearm;
    }
    if omega(solver, hand_limb.body).abs() < max_omega {
        let k = 10.0 * hand_torque * hand_limb.mass;
        rotate(solver, hand_limb.body, hand_target, k, false);
    }
}

// ---------------------------------------------------------------------------
// §11 falling prone.

/// Which parts [`fall_prone`] moves.
#[derive(Debug, Clone, Copy)]
pub struct ProneParts {
    /// Protect the head with the hands.
    pub hands: bool,
    /// Tip the torso over.
    pub torso: bool,
    /// Keep the legs in line.
    pub legs: bool,
}

/// All parts.
pub const PRONE_ALL: ProneParts = ProneParts {
    hands: true,
    torso: true,
    legs: true,
};

/// Legs only.
pub const PRONE_LEGS: ProneParts = ProneParts {
    hands: false,
    torso: false,
    legs: true,
};

/// Falling prone (§11).
pub fn fall_prone(solver: &mut Solver, rd: &Ragdoll, anim: &Animator, s: f32, parts: ProneParts) {
    if s <= 0.0 {
        return;
    }
    if parts.hands
        && let Some(head) = rd.limb_of_type(LimbType::Head)
    {
        let hb = rd.limbs[head].body;
        let v = velocity(solver, hb);
        if len(v) > 1.0 {
            let target = pose(solver, hb).position + normalize(v);
            for t in [LimbType::RightHand, LimbType::LeftHand] {
                if let Some(h) = rd.limb_of_type(t) {
                    hand_ik(solver, rd, anim, h, target, 0.1 * s, 1.0, f32::INFINITY);
                }
            }
        }
    }
    let torso = rd.limb_of_type(LimbType::Torso);
    if parts.torso
        && !rd.in_water
        && let Some(t) = torso
    {
        let body = rd.limbs[t].body;
        let p = pose(solver, body);
        let d = sign(omega(solver, body) - velocity(solver, body).x - rd.dir * 0.01);
        torque(solver, body, p.angle.cos() * d * 5.0 * s * rd.limbs[t].mass);
    }
    if parts.legs
        && let Some(t) = torso
    {
        let ta = pose(solver, rd.limbs[t].body).angle;
        for lt in [
            LimbType::LeftThigh,
            LimbType::LeftLeg,
            LimbType::RightThigh,
            LimbType::RightLeg,
        ] {
            if let Some(i) = rd.limb_of_type(lt) {
                let l = &rd.limbs[i];
                let a = pose(solver, l.body).angle;
                let tq = shortest(ta, a).abs() * l.mass * sign(ta - a) * 5.0 * s;
                torque(solver, l.body, tq);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// §3.8 constant torque.

/// Constant torque of limbs that have one (§3.8).
pub fn constant_torque(solver: &mut Solver, ch: &Character, rd: &Ragdoll, anim: &Animator) {
    if ch.incapacitated {
        return;
    }
    let Some(main) = rd.main_limb() else {
        return;
    };
    let tm = rd.target_movement;
    let movement = if rd.in_water || anim.state.climbing() {
        tm
    } else {
        Vec2::new(tm.x, 0.0)
    };
    let main_angle = pose(solver, rd.limbs[main].body).angle;
    let collider_speed = rd.collider().map_or(0.0, |c| len(velocity(solver, c.body)));
    let f = (collider_speed * 0.5).max(1.0);
    for l in &rd.limbs {
        if l.severed {
            continue;
        }
        let Some(p) = rd.params.limbs.iter().find(|p| p.id as usize == l.id) else {
            continue;
        };
        if p.constant_torque == 0.0 {
            continue;
        }
        if p.only_apply_constant_torque_when_moving && movement.length_squared() < 0.01 {
            continue;
        }
        if p.ignore_constant_angle {
            torque(solver, l.body, l.mass * p.constant_torque * rd.dir * f);
        } else {
            let target = main_angle + p.constant_angle_radians() * rd.dir;
            rotate(solver, l.body, target, l.mass * p.constant_torque * f, true);
        }
    }
}

// ---------------------------------------------------------------------------
// §4 input → target movement.

/// Writes `TargetMovement` (§3.1): invalid values ignored, components
/// clamped to ±20 m/s.
pub fn write_target_movement(rd: &mut Ragdoll, v: Vec2) {
    if v.is_valid() {
        rd.target_movement = Vec2::new(v.x.clamp(-20.0, 20.0), v.y.clamp(-20.0, 20.0));
    }
}

/// Movement limits (§4.2): normalised in water, × speed, the temporary
/// speed limit for reduction `r` with `max_reduction`, × the speed
/// multiplier.
pub fn movement_limits(
    raw: Vec2,
    speed: f32,
    in_water: bool,
    r: f32,
    max_reduction: f32,
    speed_multiplier: f32,
) -> Vec2 {
    let v = if in_water { normalize(raw) } else { raw };
    let mut v = mul(v, speed);
    let limit = speed * (1.0 - lerp(0.0, max_reduction, r.clamp(0.0, 1.0)));
    let l = len(v);
    if l > limit && l > 0.0 {
        v = mul(v, limit / l);
    }
    mul(v, speed_multiplier)
}

/// The controlled character's control step (§4.1, §4.3, §3.7) in the
/// character update.
pub fn player_control(
    ch: &Character,
    rd: &mut Ragdoll,
    input: MovementInput,
    cursor: Option<Vec2>,
    collider_x: f32,
) {
    let mut anim = std::mem::take(&mut rd.anim);
    let axis = |neg: bool, pos: bool| f32::from(u8::from(pos)) - f32::from(u8::from(neg));
    let mut raw = Vec2::new(axis(input.left, input.right), axis(input.down, input.up));
    if anim.inverted {
        raw = -raw;
    }
    // §4.3: the crouch flag follows the key, also in the air.
    if ch.humanoid {
        anim.crouching = input.crouch || anim.forced == Some(AnimationType::Crouch);
    }
    let can_run = anim.no_running <= 0.0
        && anim.run_while_dragging
        && !anim.hand.rope
        && !anim.penalties.must_walk
        && !anim.crouching
        && !anim.moving_backwards(ch.humanoid, rd);
    let run = input.run && anim.forced.is_none() && can_run;
    let speed = anim.current_speed(ch.humanoid, rd, run);
    let max_reduction = match (ch.humanoid, rd.in_water) {
        (true, false) => 0.8,
        (true, true) | (false, false) => 0.5,
        (false, true) => 0.9,
    };
    let tm = movement_limits(
        raw,
        speed,
        rd.in_water,
        anim.penalties.reduction,
        max_reduction,
        anim.speed_multiplier,
    );
    write_target_movement(rd, tm);
    // §3.7 facing.
    let facing_free = !anim.state.using_item()
        && anim.state != AnimState::Cpr
        && !rd.in_water
        && if anim.state.climbing() {
            anim.hand.aim
        } else {
            rd.on_ground
        };
    if facing_free && ch.humanoid {
        match cursor {
            Some(c) => {
                if c.x < collider_x - 0.4 {
                    anim.target_dir = -1.0;
                } else if c.x > collider_x + 0.4 {
                    anim.target_dir = 1.0;
                }
            }
            // Abyssal's debug control has no cursor: face the horizontal
            // input instead (not the original's rule).
            None => {
                if raw.x != 0.0 && !anim.state.climbing() {
                    anim.target_dir = sign(raw.x);
                }
            }
        }
    }
    // §10 step 11: sideways input without vertical input lets go of a
    // ladder.
    if anim.state.climbing() && raw.x != 0.0 && raw.y == 0.0 {
        stop_climbing(&mut anim);
        rd.ignore_platforms = false;
    }
    rd.anim = anim;
}

/// Leaves the climbing state (§3.2).
pub fn stop_climbing(anim: &mut Animator) {
    anim.ladder = None;
    anim.state = match anim.state {
        AnimState::UsingItemWhileClimbing => AnimState::UsingItem,
        AnimState::Climbing => AnimState::None,
        s => s,
    };
}

/// Enters the climbing state (§3.2).
pub fn start_climbing(anim: &mut Animator, ladder: LadderGrip) {
    anim.ladder = Some(ladder);
    anim.state = match anim.state {
        AnimState::UsingItem | AnimState::UsingItemWhileClimbing => {
            AnimState::UsingItemWhileClimbing
        }
        _ => AnimState::Climbing,
    };
}

// ---------------------------------------------------------------------------
// Placement and events.

/// Ray-checked limb placement (§15 step 4, §16.6): a ray from `from` to the
/// new position (when more than 1 cm away) stops at 90 % of the first hit
/// of `mask`; the body is teleported (contacts ignored) and its pull joint
/// reset.
pub fn place_limb(
    solver: &mut Solver,
    limb: &mut Limb,
    from: Vec2,
    position: Vec2,
    angle: f32,
    mask: u32,
) {
    let target = reachable(solver, from, position, mask);
    set_pose(solver, limb.body, &mut limb.prev, target, angle);
    if let Some(j) = limb.pull_joint {
        if let Some(anchor) = solver.joint_anchor_b(j) {
            warn_err("pull target", solver.set_mouse_target(j, anchor));
        }
        warn_err("pull joint", solver.set_joint_enabled(j, false));
    }
}

/// The place on the way from `from` to `position` a limb can be put at.
pub(crate) fn reachable(solver: &Solver, from: Vec2, position: Vec2, mask: u32) -> Vec2 {
    if len(position - from) > 0.01 {
        let fraction = clear_fraction(solver, from, position, mask);
        if fraction < 1.0 {
            return from + mul(position - from, 0.9 * fraction);
        }
    }
    position
}

/// How far (0–1) the way of a placed limb is free of solid bodies; sensors
/// such as level triggers do not count.
pub(crate) fn clear_fraction(solver: &Solver, from: Vec2, to: Vec2, mask: u32) -> f32 {
    let mut fraction = 1.0f32;
    solver.ray_cast_filtered(from, to, mask, |fh, _, _, f| {
        if solver.fixture(fh).is_some_and(|x| x.is_sensor()) {
            return -1.0;
        }
        fraction = fraction.min(f);
        f
    });
    fraction
}

/// The ray mask of the limb placement: walls and level, platforms unless
/// ignored.
pub fn placement_mask(ignore_platforms: bool) -> u32 {
    let mut mask = category::WALL | category::LEVEL;
    if !ignore_platforms {
        mask |= category::PLATFORM;
    }
    mask
}

/// Emits a step event (§18).
pub(crate) fn step_event(cx: &mut Cx<'_>, ch: &Character, limb: usize, climbing: bool) {
    cx.out.events.push(CharacterEvent::Step {
        character: ch.id,
        limb,
        climbing,
    });
}

/// Teleports every non-severed limb to the collider keeping its angle
/// (simple physics, §5 step 10, §16.2 step 15).
pub fn glue_limbs(solver: &mut Solver, rd: &mut Ragdoll) {
    let Some(c) = rd.collider_pose(solver) else {
        return;
    };
    for l in &mut rd.limbs {
        if !l.severed {
            let angle = pose(solver, l.body).angle;
            set_pose(solver, l.body, &mut l.prev, c.position, angle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn smooth_step_table() {
        assert!(close(smooth_factor(0.3) as f32, 0.216, 1e-6));
        assert!(close(smooth_factor(0.4) as f32, 0.352, 1e-6));
        assert!(close(smooth_factor(25.0 / 60.0) as f32, 0.37616, 1e-5));
        assert_eq!(smooth_factor(3.2), 1.0);
        assert_eq!(smooth(2.0, 7.0, 0.0), 2.0);
        assert_eq!(smooth(2.0, 7.0, 1.0), 7.0);
        // §20.1: movement from rest.
        assert!(close(smooth(0.0, 1.744_897_4, 0.4), 0.614_204, 1e-6));
        assert!(close(smooth(0.614_204, 1.744_897_4, 0.4), 1.012_208, 1e-5));
    }

    #[test]
    fn rotate_torque_predicts_and_wraps() {
        // §20.2: hammerhead collider, θ = −1.5, ω = 0 → −149.9 N·m.
        let t = rotate_torque(88.21, -1.5, 0.0, -FRAC_PI_2, 40.0, true);
        assert!(close(t, -149.9, 0.2), "{t}");
        // Prediction uses 1/60 of ω.
        let t = rotate_torque(1.0, 0.0, 6.0, 0.0, 100.0, true);
        assert!(close(t, -6.0, 1e-5), "{t}");
        // Wrap vs clamp.
        let wrapped = rotate_torque(1.0, 3.0, 0.0, -3.0, 100.0 / 60.0, true);
        assert!(close(wrapped, TAU - 6.0, 1e-5), "{wrapped}");
        let clamped = rotate_torque(1.0, 3.0, 0.0, -3.0, 100.0 / 60.0, false);
        assert!(close(clamped, -PI, 1e-6), "{clamped}");
        // Mass factor.
        assert!(close(
            rotate_torque(2.0, 0.0, 0.0, 0.5, 10.0, true),
            2.0 * rotate_torque(1.0, 0.0, 0.0, 0.5, 10.0, true),
            1e-6
        ));
    }

    #[test]
    fn small_helpers() {
        assert!(close(round_to_step(0.95, 0.3), 0.9, 1e-6));
        assert!(close(round_to_step(-0.95, 0.3), -0.9, 1e-6));
        assert_eq!(triangle_angle(10.0, 1.0, 1.0), 1.0);
        assert!(close(triangle_angle(1.0, 1.0, 1.0), PI / 3.0, 1e-6));
        assert_eq!(inverse_lerp(1.0, 1.0, 1.0), 1.0);
        assert_eq!(inverse_lerp(1.0, 1.0, 0.5), 0.0);
        assert!(close(inverse_lerp(0.5, -0.5, 0.270_151), 0.229_849, 1e-5));
        assert!(close(wrap_pi(3.0 * PI / 2.0), -FRAC_PI_2, 1e-6));
        assert!(close(near(0.1 + 4.0 * PI, 0.0), 0.1, 1e-5));
        let u = up(FRAC_PI_2);
        assert!(close(u.x, -1.0, 1e-6) && close(u.y, 0.0, 1e-6));
    }

    #[test]
    fn movement_limits_normalise_in_water_only() {
        let diag = Vec2::new(1.0, 1.0);
        // Not normalised on land, but the length is clamped to the speed.
        let land = movement_limits(diag, 1.7448974, false, 0.0, 0.8, 1.0);
        assert!(close(len(land), 1.7448974, 1e-5));
        assert!(close(land.x, land.y, 1e-6));
        let right = movement_limits(Vec2::new(1.0, 0.0), 1.7448974, false, 0.0, 0.8, 1.0);
        assert!(close(right.x, 1.7448974, 1e-6));
        let water = movement_limits(diag, 2.0, true, 0.0, 0.5, 1.0);
        assert!(close(len(water), 2.0, 1e-5));
        // A reduction of 0.5 with max 0.8 → 60 % of the speed.
        let slowed = movement_limits(Vec2::new(1.0, 0.0), 2.0, false, 0.5, 0.8, 1.0);
        assert!(close(slowed.x, 1.2, 1e-6));
        // Speed multiplier 0.8.
        let m = movement_limits(Vec2::new(1.0, 0.0), 2.0, false, 0.0, 0.8, 0.8);
        assert!(close(m.x, 1.6, 1e-6));
    }
}
