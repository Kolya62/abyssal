// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A character's physical body: limbs, limb joints, colliders, and the
//! operations that move or reconfigure them.
//!
//! Rules: docs/specs/ragdoll.md §1 (data model), §2.4 (collider switch),
//! §2.6 (main limb), §2.8 (mass, centre of mass), §2.9 (categories), §3.2
//! (pull joints), §4 (flipping), §6.4 (collider bottom), §9.2 (the ragdoll
//! controls movement), §9.4 (frozen, at rest), §9.5 (severing), §9.6
//! (death), §10 (simple physics), §11 (previous transforms), §12.2
//! (teleport), §12.4 (placing).
//!
//! Every body lives in its character's space: the hidden space of the
//! submarine it is in, or world space outside (`physics.md` §6.5). Sim
//! units throughout (metres, seconds).

use abyssal_content::characters::{CanEnterSubmarine, LimbType, RagdollParams};
use abyssal_core::random::{GameRng, vector};
use abyssal_physics::{BodyHandle, FixtureHandle, JointHandle, NoListener, Vec2, World as Solver};
use bevy_ecs::prelude::{Component, Entity};

use crate::physics::category;

use super::math::{len, mul, normalize, rotate};

/// A body transform (position and angle).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pose {
    /// Body origin (m).
    pub position: Vec2,
    /// Angle (rad, counter-clockwise).
    pub angle: f32,
}

/// One limb.
#[derive(Debug, Clone)]
pub struct Limb {
    /// Limb id (= index in [`Ragdoll::limbs`]).
    pub id: usize,
    /// Role.
    pub limb_type: LimbType,
    /// The body.
    pub body: BodyHandle,
    /// The pull joint (single-body mouse joint).
    pub pull_joint: Option<JointHandle>,
    /// Body mass (kg).
    pub mass: f32,
    /// Body width (m).
    pub width: f32,
    /// Body height (m).
    pub height: f32,
    /// Body radius (m).
    pub radius: f32,
    /// `scale` × ragdoll `limbscale`.
    pub scale: f32,
    /// Pull anchor in body coordinates (mirrored with the limb).
    pub pull_anchor: Vec2,
    /// Facing: +1 right, −1 left.
    pub dir: f32,
    /// Mirrors when the character turns (§4).
    pub mirrors: bool,
    /// Its own `flip` (legs mirror without it).
    pub flips: bool,
    /// `secondarytype`: what it stands for on a ladder.
    pub secondary_type: LimbType,
    /// Severed from the main limb.
    pub severed: bool,
    /// Own `severedfadeouttime`.
    pub own_fade_time: f32,
    /// Fade time chosen on severing (§3.4).
    pub fade_time: f32,
    /// Time since severing.
    pub fade_timer: f32,
    /// `hide`.
    pub hidden: bool,
    /// Hidden and switched off by a status effect.
    pub concealed: Option<super::limbs::Concealed>,
    /// `ignorecollisions`.
    pub ignore_collisions: bool,
    /// Limb `canentersubmarine` (only used by `Partial` ragdolls).
    pub can_enter_submarine: bool,
    /// In water after this tick's limb loop (§7.3).
    pub in_water: bool,
    /// The hull the limb was in after the last limb loop.
    pub hull: Option<Entity>,
    /// Previous transform (§11).
    pub prev: Pose,
    /// The drawn body's distance from the body after a gliding placement.
    pub glide: Glide,
    /// Its blink (`blinkfrequency`).
    pub blink: super::blink::Blink,
}

/// The drawn body's offset, which shrinks tick by tick after a placement
/// that must not be seen as a jump (`ragdoll.md` §11).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glide {
    /// Position offset (m).
    pub offset: Vec2,
    /// Angle offset (rad).
    pub angle: f32,
    /// A fixed factor per tick while the offset is over 0.1 m.
    pub factor: Option<f32>,
}

impl Glide {
    /// The body goes from `from` to `to`; the drawing follows later.
    pub(crate) fn start(&mut self, from: Pose, to: Pose) {
        let d = to.position - from.position;
        self.offset = if d.length_squared() < 100.0 {
            from.position + self.offset - to.position
        } else {
            Vec2::ZERO
        };
        self.angle = -super::anim::shortest(from.angle + self.angle, to.angle);
    }

    /// One tick.
    // Matches original behaviour: the draw smoothing of `ragdoll.md` §11.
    pub(crate) fn tick(&mut self) {
        let l = self.offset.length_squared();
        if l < 0.01 {
            self.factor = None;
        }
        self.offset = if l > 100.0 {
            Vec2::ZERO
        } else {
            let k = self
                .factor
                .unwrap_or_else(|| super::anim::lerp(0.95, 0.8, l.clamp(0.0, 1.0)));
            mul(self.offset, k)
        };
        self.angle = if self.angle > std::f32::consts::TAU {
            0.0
        } else {
            self.angle * super::anim::lerp(0.95, 0.8, self.angle.abs().min(1.0))
        };
    }
}

impl Limb {
    /// Full height of the body (box height plus both caps), the "limb
    /// height" of the in→out gap margin (§12.1 step 7).
    pub fn extent(&self) -> [f32; 2] {
        [
            self.width + 2.0 * self.radius,
            self.height + 2.0 * self.radius,
        ]
    }
}

/// One limb joint.
#[derive(Debug, Clone)]
pub struct LimbJoint {
    /// The solver joint.
    pub handle: JointHandle,
    /// Limb id of body A.
    pub limb_a: usize,
    /// Limb id of body B.
    pub limb_b: usize,
    /// Weld instead of revolute.
    pub weld: bool,
    /// Disabled by severing.
    pub severed: bool,
    /// `canbesevered`.
    pub can_be_severed: bool,
    /// Facing (+1 / −1).
    pub dir: f32,
    /// Current lower limit (rad).
    pub lower: f32,
    /// Current upper limit (rad).
    pub upper: f32,
    /// Local anchor on A (m).
    pub anchor_a: Vec2,
    /// Local anchor on B (m).
    pub anchor_b: Vec2,
}

/// One collider.
#[derive(Debug, Clone)]
pub struct Collider {
    /// The body.
    pub body: BodyHandle,
    /// Width (m).
    pub width: f32,
    /// Height (m).
    pub height: f32,
    /// Radius (m).
    pub radius: f32,
    /// Previous transform (§11).
    pub prev: Pose,
}

impl Collider {
    /// max(radius, width, height): the size of the distance check (§5
    /// step 5).
    pub fn max_size(&self) -> f32 {
        self.radius.max(self.width).max(self.height)
    }
}

/// Which body of a ragdoll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Collider with this index.
    Collider(usize),
    /// Limb with this id.
    Limb(usize),
}

/// An impact queued by a collision handler during the step (§8.2), applied
/// in the next tick's ragdoll update (§8.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueuedImpact {
    /// The character's body that was hit.
    pub own: Part,
    /// The other fixture.
    pub other: FixtureHandle,
    /// The other body is an item with a non-static body.
    pub other_dynamic_item: bool,
    /// Manifold local normal.
    pub local_normal: Vec2,
    /// World normal (from fixture A to fixture B).
    pub normal: Vec2,
    /// First world contact point.
    pub point: Vec2,
    /// The collider's velocity (relative to the sub when hitting one from
    /// outside).
    pub velocity: Vec2,
}

/// The physical body of a character (one per character entity).
#[derive(Component, Debug, Clone)]
pub struct Ragdoll {
    /// Parameters it was built from (variant scale applied).
    pub params: std::sync::Arc<RagdollParams>,
    /// Limbs by id.
    pub limbs: Vec<Limb>,
    /// Joints in XML order; `None` for skipped ones.
    pub joints: Vec<Option<LimbJoint>>,
    /// Colliders in XML order.
    pub colliders: Vec<Collider>,
    /// Index of the active collider.
    pub active_collider: usize,
    /// Sum of limb masses at creation (§2.8).
    pub mass: f32,
    /// Facing: +1 right, −1 left.
    pub dir: f32,
    /// Flipped flag.
    pub flipped: bool,
    /// Current hull of the ragdoll (§12.1).
    pub hull: Option<Entity>,
    /// Submarine whose hidden space the bodies are in (`None`: world).
    pub sub: Option<usize>,
    /// On the ground (§6.3).
    pub on_ground: bool,
    /// In water (§6.1, §7.1).
    pub in_water: bool,
    /// Head in water.
    pub head_in_water: bool,
    /// Surface of the hull the last wet limb was in (px, character space).
    pub surface_y: f32,
    /// Floor height returned by the last floor refresh (m).
    pub floor_y: f32,
    /// Height of the floor the character stands on (m).
    pub stand_on_floor_y: f32,
    /// Floor normal.
    pub floor_normal: Vec2,
    /// The fixture stood on.
    pub floor_fixture: Option<FixtureHandle>,
    /// The stairs stood on (structure id).
    pub stairs: Option<crate::EntityId>,
    /// Ignore platforms.
    pub ignore_platforms: bool,
    /// Force standing.
    pub force_standing: bool,
    /// Force not standing (cleared at the end of every update).
    pub force_not_standing: bool,
    /// The ragdoll pass may float the collider (§6.5).
    pub levitating: bool,
    /// Frozen (§9.4).
    pub frozen: bool,
    /// Invalid: too many invalid ticks (§5 step 3).
    pub invalid: bool,
    /// Simple physics (§10).
    pub simple_physics: bool,
    /// Wanted movement (m/s), written by control and AI.
    pub target_movement: Vec2,
    /// Smoothed movement (m/s), written by the animation controller.
    pub movement: Vec2,
    /// Impacts queued during the last step.
    pub impacts: Vec<QueuedImpact>,
    /// Flow tolerance (§7.4).
    pub flow_tolerance: f32,
    /// Flow stun tolerance (§7.4).
    pub stun_tolerance: f32,
    /// Remembered category set (§2.9); 0 = none.
    pub categories: u32,
    /// Limb collisions switched off by the distance check (§5 step 5).
    pub collisions_off: bool,
    /// Game time of the last obstacle hit of the distance check.
    pub last_obstacle_hit: f64,
    /// Lifetime count of invalid ticks.
    pub invalid_ticks: u32,
    /// Body-at-rest timer (§9.4).
    pub rest_timer: f32,
    /// Contacts touching the limbs are disabled for the next step (§12.2).
    pub skip_contacts: bool,
    /// Floor refresh throttle (§6.1).
    pub floor_timer: f32,
    /// Collider position at the last floor refresh.
    pub floor_check_position: Vec2,
    /// Ignore-stairs flag at the last floor refresh.
    pub floor_check_ignore_stairs: bool,
    /// Ignore-platforms flag at the last floor refresh.
    pub floor_check_ignore_platforms: bool,
    /// Head height from the grounded animation (m), when set.
    pub head_height: Option<f32>,
    /// Torso height from the grounded animation (m), when set.
    pub torso_height: Option<f32>,
    /// The animation controller's state (`animation.md`).
    pub anim: super::anim::Animator,
    /// Someone holds this character this tick (`cpr-and-dragging.md` §2.3):
    /// the controllers then keep its pull joints, which the holder sets
    /// (`ragdoll.md` §9.2, `animation.md` §5 step 9).
    pub dragged: bool,
    /// The "hands locked" counter, 0–10 (handcuffs; `cpr-and-dragging.md`
    /// §2.6).
    pub lock_hands: f32,
}

/// Logs a rejected solver call; the ragdoll keeps going (the original's
/// body wrappers log and ignore invalid values too).
pub(crate) fn warn_err<T>(what: &str, r: Result<T, abyssal_physics::PhysicsError>) {
    if let Err(e) = r {
        tracing::warn!("ragdoll: {what}: {e}");
    }
}

/// The pose of a body (origin at zero for unknown handles).
pub(crate) fn pose(solver: &Solver, body: BodyHandle) -> Pose {
    solver.body(body).map_or_else(Pose::default, |b| Pose {
        position: b.position(),
        angle: b.angle(),
    })
}

/// Linear velocity of a body.
pub(crate) fn velocity(solver: &Solver, body: BodyHandle) -> Vec2 {
    solver
        .body(body)
        .map_or(Vec2::ZERO, |b| b.linear_velocity())
}

/// Whether a body is enabled.
pub(crate) fn enabled(solver: &Solver, body: BodyHandle) -> bool {
    solver.body(body).is_some_and(|b| b.is_enabled())
}

/// Sets a transform ignoring contacts; resets the previous transform so the
/// jump is not interpolated (§11).
pub(crate) fn set_pose(
    solver: &mut Solver,
    body: BodyHandle,
    prev: &mut Pose,
    position: Vec2,
    angle: f32,
) {
    if !position.is_valid() || !angle.is_finite() {
        tracing::warn!("ragdoll: refused a non-finite transform");
        return;
    }
    warn_err(
        "set transform",
        solver.set_transform_ignore_contacts(body, position, angle),
    );
    *prev = Pose { position, angle };
}

/// Resets a body's velocities.
pub(crate) fn reset_dynamics(solver: &mut Solver, body: BodyHandle) {
    warn_err("velocity", solver.set_linear_velocity(body, Vec2::ZERO));
    warn_err("angular velocity", solver.set_angular_velocity(body, 0.0));
}

/// Applies an impulse at a point through the game's impulse helper
/// (`physics.md` §6.6): rejected when the resulting speed would exceed
/// 1000 m/s.
pub(crate) fn apply_impulse(solver: &mut Solver, body: BodyHandle, impulse: Vec2, point: Vec2) {
    let Some(b) = solver.body(body) else {
        return;
    };
    let mass = b.mass();
    if mass <= 0.0 || !impulse.is_valid() {
        return;
    }
    let next = b.linear_velocity() + mul(impulse, 1.0 / mass);
    if next.x.abs() > 1000.0 || next.y.abs() > 1000.0 {
        tracing::warn!("ragdoll: refused an impulse beyond 1000 m/s");
        return;
    }
    warn_err("impulse", solver.apply_linear_impulse(body, impulse, point));
}

/// Applies a force at the body origin through the capped force helper
/// (`physics.md` §6.6).
pub(crate) fn apply_capped_force(solver: &mut Solver, body: BodyHandle, force: Vec2, cap: f32) {
    let Some(b) = solver.body(body) else {
        return;
    };
    if let Some(f) = crate::physics::limit_force(force, b.linear_velocity(), b.mass(), cap) {
        warn_err("force", solver.apply_force_at_origin(body, f));
    }
}

impl Ragdoll {
    /// The active collider, if any.
    pub fn collider(&self) -> Option<&Collider> {
        self.colliders.get(self.active_collider)
    }

    /// The pose of the active collider.
    pub fn collider_pose(&self, solver: &Solver) -> Option<Pose> {
        self.collider().map(|c| pose(solver, c.body))
    }

    /// Makes the next floor check recompute (§6.1: a forced refresh resets
    /// the last checked position to the origin).
    pub fn force_floor_refresh(&mut self) {
        self.floor_check_position = Vec2::ZERO;
    }

    /// Whether a limb is valid as the main limb (§2.6).
    fn valid_main(&self, i: usize) -> bool {
        self.limbs
            .get(i)
            .is_some_and(|l| !l.severed && !l.ignore_collisions && !l.hidden)
    }

    /// The first non-severed limb of a type.
    pub fn limb_of_type(&self, t: LimbType) -> Option<usize> {
        self.limbs
            .iter()
            .position(|l| l.limb_type == t && !l.severed)
    }

    /// The main limb (§2.6), evaluated on every access. `None` only for a
    /// ragdoll without limbs.
    pub fn main_limb(&self) -> Option<usize> {
        if self.limbs.is_empty() {
            return None;
        }
        for t in [self.params.main_limb, LimbType::Torso, LimbType::Head] {
            if let Some(i) = self.limb_of_type(t).filter(|&i| self.valid_main(i)) {
                return Some(i);
            }
        }
        if let Some(i) = (0..self.limbs.len()).find(|&i| self.valid_main(i)) {
            return Some(i);
        }
        tracing::warn!("ragdoll: no valid main limb, using limb 0");
        Some(0)
    }

    /// `canentersubmarine` of the ragdoll.
    pub fn can_enter(&self) -> CanEnterSubmarine {
        self.params.can_enter_submarine
    }

    /// Collision categories (§2.9): refreshes the masks when the set
    /// changed. `in_sub`: the current hull belongs to a submarine.
    pub fn refresh_categories(&mut self, solver: &mut Solver, in_sub: bool) {
        let wall = if in_sub {
            category::WALL
        } else {
            category::WALL | category::LEVEL
        };
        let mut set = wall | category::PROJECTILE | category::STAIRS;
        if !self.ignore_platforms {
            set |= category::PLATFORM;
        }
        if set == self.categories {
            return;
        }
        self.categories = set;
        for c in &self.colliders {
            warn_err(
                "collider mask",
                solver.set_collides_with(c.body, set | category::ITEM_BLOCKING),
            );
        }
        for l in &self.limbs {
            if !l.ignore_collisions && !l.severed {
                warn_err("limb mask", solver.set_collides_with(l.body, set));
            }
        }
    }

    /// Centre of mass (§2.8).
    pub fn center_of_mass(&self, solver: &Solver) -> Vec2 {
        let fallback = self
            .collider_pose(solver)
            .map_or(Vec2::ZERO, |p| p.position);
        let mut sum = Vec2::ZERO;
        let mut total = 0.0f32;
        for l in &self.limbs {
            if l.severed || !enabled(solver, l.body) {
                continue;
            }
            sum += mul(pose(solver, l.body).position, l.mass);
            total += l.mass;
        }
        if total <= 0.0 {
            return fallback;
        }
        let c = mul(sum, 1.0 / total);
        if c.is_valid() {
            c
        } else {
            tracing::warn!("ragdoll: centre of mass is not finite");
            fallback
        }
    }

    /// Collider bottom (§6.4): the lowest point of the active collider's
    /// fixtures, minus `ColliderHeightFromFloor` while `upright` (alive,
    /// not stunned, not incapacitated).
    pub fn collider_bottom(&self, solver: &Solver, upright: bool) -> Vec2 {
        let Some(c) = self.collider() else {
            return Vec2::ZERO;
        };
        let Some(body) = solver.body(c.body) else {
            return Vec2::ZERO;
        };
        let mut lowest = f32::INFINITY;
        for &fh in body.fixtures() {
            if let Some(f) = solver.fixture(fh) {
                let aabb = f.shape().compute_aabb(body.transform(), 0);
                lowest = lowest.min(aabb.lower_bound.y);
            }
        }
        if !lowest.is_finite() {
            lowest = body.position().y;
        }
        if upright {
            lowest -= self.params.collider_height_from_floor_sim();
        }
        Vec2::new(body.position().x, lowest)
    }

    /// The hands are locked (`cpr-and-dragging.md` §2.6).
    pub fn hands_locked(&self) -> bool {
        self.lock_hands > 0.0
    }

    /// One write of the `LockHands` property (§2.6): a step per call, not
    /// per second.
    pub fn write_lock_hands(&mut self, lock: bool) {
        // Matches original behaviour: +1 / −0.5 per write, at most 10.
        let step = if lock { 1.0 } else { -0.5 };
        self.lock_hands = (self.lock_hands + step).clamp(0.0, 10.0);
    }

    /// Switches the pull joints off (§3.2). Their targets stay: a joint
    /// switched on again goes on from where it was.
    pub fn reset_pull_joints(&self, solver: &mut Solver) {
        for l in &self.limbs {
            let Some(j) = l.pull_joint else { continue };
            warn_err("pull joint", solver.set_joint_enabled(j, false));
        }
    }

    /// Places the ragdoll (§12.4) at once.
    pub fn place(
        &mut self,
        solver: &mut Solver,
        target: Vec2,
        ignore_platforms: bool,
        main_limb_to_collider: bool,
    ) {
        self.put(
            solver,
            target,
            ignore_platforms,
            main_limb_to_collider,
            false,
        );
    }

    /// Places the ragdoll (§12.4) with lerp: the bodies jump, the drawn
    /// limbs glide after them (§11), and the pull joints stay.
    pub fn place_gliding(
        &mut self,
        solver: &mut Solver,
        target: Vec2,
        main_limb_to_collider: bool,
    ) {
        self.put(solver, target, true, main_limb_to_collider, true);
    }

    fn put(
        &mut self,
        solver: &mut Solver,
        target: Vec2,
        ignore_platforms: bool,
        main_limb_to_collider: bool,
        glide: bool,
    ) {
        if !target.is_valid() {
            tracing::warn!("ragdoll: refused to place at a non-finite position");
            return;
        }
        let Some(main) = self.main_limb() else {
            return;
        };
        let reference = if main_limb_to_collider {
            pose(solver, self.limbs[main].body).position
        } else {
            self.collider_pose(solver)
                .map_or(Vec2::ZERO, |p| p.position)
        };
        let mv = target - reference;
        let active = self.active_collider;
        if let Some(c) = self.colliders.get_mut(active) {
            let angle = pose(solver, c.body).angle;
            set_pose(solver, c.body, &mut c.prev, target, angle);
        }
        if mv.length_squared() < 1e-12 {
            return;
        }
        let mut mask = category::WALL | category::LEVEL;
        if !ignore_platforms {
            mask |= category::PLATFORM;
        }
        for l in &mut self.limbs {
            if l.severed {
                continue;
            }
            let p = pose(solver, l.body);
            let mut wanted = p.position + mv;
            if len(wanted - target) > 0.01 {
                let fraction = super::anim::clear_fraction(solver, target, wanted, mask);
                if fraction < 1.0 {
                    wanted = target + mul(wanted - target, 0.9 * fraction);
                }
            }
            set_pose(solver, l.body, &mut l.prev, wanted, p.angle);
            if glide {
                l.glide.start(p, l.prev);
                continue;
            }
            if let Some(j) = l.pull_joint {
                if let Some(anchor) = solver.joint_anchor_b(j) {
                    warn_err("pull target", solver.set_mouse_target(j, anchor));
                }
                warn_err("pull joint", solver.set_joint_enabled(j, false));
            }
        }
    }

    /// Teleport between spaces (§12.2): contacts on the limbs skipped for
    /// the next step, `dv` added to every non-severed limb (not the
    /// collider), then placed at collider + `mv` without lerp. The caller
    /// sets the 0.25 s impact-damage lockout.
    pub fn teleport(&mut self, solver: &mut Solver, mv: Vec2, dv: Vec2) {
        self.skip_contacts = true;
        for l in &self.limbs {
            if !l.severed {
                let v = velocity(solver, l.body);
                warn_err("velocity", solver.set_linear_velocity(l.body, v + dv));
            }
        }
        let Some(c) = self.collider_pose(solver) else {
            return;
        };
        self.place(solver, c.position + mv, true, false);
        for l in &mut self.limbs {
            l.prev = pose(solver, l.body);
        }
        for c in &mut self.colliders {
            c.prev = pose(solver, c.body);
        }
    }

    /// Moves everything by `by` as it is, across a world that looks the same there: poses, speeds and what is
    /// drawn between two ticks stay.
    pub(super) fn shift(&mut self, solver: &mut Solver, by: Vec2) {
        let one = |solver: &mut Solver, body: BodyHandle, prev: &mut Pose| {
            let (old, now) = (*prev, pose(solver, body));
            set_pose(solver, body, prev, now.position + by, now.angle);
            *prev = Pose {
                position: old.position + by,
                angle: old.angle,
            };
        };
        for l in &mut self.limbs {
            one(solver, l.body, &mut l.prev);
            if let Some(j) = l.pull_joint
                && let Some(anchor) = solver.joint_anchor_b(j)
            {
                warn_err("pull target", solver.set_mouse_target(j, anchor));
            }
        }
        for c in &mut self.colliders {
            one(solver, c.body, &mut c.prev);
        }
        self.floor_timer = 0.0;
    }

    /// The ragdoll controls movement (§9.2): levitation off, collider
    /// rotation free, collider disabled and snapped to the main limb.
    pub fn controls_movement(&mut self, solver: &mut Solver) {
        self.levitating = false;
        let Some(main) = self.main_limb() else {
            return;
        };
        let main_body = self.limbs[main].body;
        let active = self.active_collider;
        let Some(c) = self.colliders.get_mut(active) else {
            return;
        };
        warn_err("fixed rotation", solver.set_fixed_rotation(c.body, false));
        if enabled(solver, c.body) {
            let v = velocity(solver, c.body);
            warn_err("velocity", solver.set_linear_velocity(main_body, v));
            warn_err(
                "collider",
                solver.set_enabled(c.body, false, &mut NoListener),
            );
        }
        let v = velocity(solver, main_body);
        warn_err("velocity", solver.set_linear_velocity(c.body, v));
        let p = pose(solver, main_body);
        set_pose(solver, c.body, &mut c.prev, p.position, p.angle);
        // A held, draggable ragdoll keeps the joints its holder pulls.
        if !(self.dragged && self.params.draggable) {
            self.reset_pull_joints(solver);
        }
    }

    /// Frozen on or off (§9.4).
    pub fn set_frozen(&mut self, solver: &mut Solver, frozen: bool, dt: f32) {
        if self.frozen == frozen {
            return;
        }
        self.frozen = frozen;
        let Some(c) = self.collider().map(|c| c.body) else {
            return;
        };
        if frozen {
            warn_err("damping", solver.set_linear_damping(c, 1.5 / dt));
            warn_err("damping", solver.set_angular_damping(c, 1.5 / dt));
            warn_err("gravity", solver.set_ignore_gravity(c, true));
            if let Some(main) = self.main_limb()
                && let Some(j) = self.limbs[main].pull_joint
            {
                let p = pose(solver, self.limbs[main].body).position;
                warn_err("pull target", solver.set_mouse_target(j, p));
            }
        } else {
            warn_err("damping", solver.set_linear_damping(c, 0.0));
            warn_err("damping", solver.set_angular_damping(c, 5.0));
            warn_err("gravity", solver.set_ignore_gravity(c, false));
        }
    }

    /// Simple physics on or off (§10).
    pub fn set_simple_physics(&mut self, solver: &mut Solver, on: bool) {
        if self.simple_physics == on {
            return;
        }
        self.simple_physics = on;
        if on {
            for l in &self.limbs {
                if !l.severed {
                    warn_err("limb", solver.set_enabled(l.body, false, &mut NoListener));
                }
            }
            for j in self.joints.iter().flatten() {
                warn_err("joint", solver.set_joint_enabled(j.handle, false));
            }
            return;
        }
        for l in &self.limbs {
            if !l.severed {
                warn_err("limb", solver.set_enabled(l.body, true, &mut NoListener));
            }
        }
        for j in self.joints.iter().flatten() {
            if !j.severed {
                warn_err("joint", solver.set_joint_enabled(j.handle, true));
            }
        }
        let Some(c) = self.collider_pose(solver) else {
            return;
        };
        for l in &mut self.limbs {
            if l.severed || !enabled(solver, l.body) {
                continue;
            }
            set_pose(solver, l.body, &mut l.prev, c.position, c.angle);
        }
        self.reset_pull_joints(solver);
    }

    /// Switches the active collider (§2.4); returns false when refused.
    /// `wall_hit` tells whether a Wall fixture that is not a submarine body
    /// lies on the upward ray (the caller knows the submarine bodies).
    pub fn switch_collider(
        &mut self,
        solver: &mut Solver,
        index: usize,
        wall_hit: impl Fn(&Solver, Vec2, Vec2) -> bool,
    ) -> bool {
        if index == self.active_collider || index >= self.colliders.len() {
            return false;
        }
        let Some(old) = self.collider().cloned() else {
            return false;
        };
        let new_h = self.colliders[index].height;
        let p = pose(solver, old.body);
        if new_h > old.height {
            // Matches original behaviour: the start offset multiplies the
            // current height by `ColliderHeightFromFloor` (§2.4).
            let chff = self.params.collider_height_from_floor_sim();
            let start = Vec2::new(p.position.x, p.position.y - old.height * chff);
            let end = Vec2::new(start.x, start.y + 1.1 * new_h);
            if wall_hit(solver, start, end) {
                return false;
            }
        }
        let offset = (new_h - old.height) / 2.0;
        let v = velocity(solver, old.body);
        let w = solver.body(old.body).map_or(0.0, |b| b.angular_velocity());
        let new = &mut self.colliders[index];
        let target = Vec2::new(p.position.x, p.position.y + offset);
        set_pose(solver, new.body, &mut new.prev, target, p.angle);
        warn_err("velocity", solver.set_linear_velocity(new.body, v));
        warn_err("angular velocity", solver.set_angular_velocity(new.body, w));
        let on = !self.frozen && !self.simple_physics;
        warn_err(
            "collider",
            solver.set_enabled(new.body, on, &mut NoListener),
        );
        warn_err(
            "collider",
            solver.set_enabled(old.body, false, &mut NoListener),
        );
        self.active_collider = index;
        true
    }

    /// Flips the ragdoll's part (§4): joints mirrored, mirroring limbs turn
    /// and mirror their pull anchors.
    pub fn flip(&mut self, solver: &mut Solver) {
        self.flipped = !self.flipped;
        self.dir = -self.dir;
        for j in self.joints.iter_mut().flatten() {
            let both_severed = self.limbs.get(j.limb_a).is_some_and(|l| l.severed)
                && self.limbs.get(j.limb_b).is_some_and(|l| l.severed);
            if j.severed || both_severed {
                continue;
            }
            j.dir = -j.dir;
            let (lower, upper) = (-j.upper, -j.lower);
            j.lower = lower;
            j.upper = upper;
            j.anchor_a.x = -j.anchor_a.x;
            j.anchor_b.x = -j.anchor_b.x;
            if !j.weld {
                warn_err("limits", solver.set_limits(j.handle, lower, upper));
            }
            warn_err(
                "anchors",
                solver.set_joint_anchors(j.handle, j.anchor_a, j.anchor_b),
            );
        }
        for l in &mut self.limbs {
            if l.severed || !l.mirrors {
                continue;
            }
            l.dir = -l.dir;
            l.pull_anchor.x = -l.pull_anchor.x;
            if let Some(j) = l.pull_joint {
                warn_err("pull anchor", solver.set_mouse_anchor(j, l.pull_anchor));
            }
        }
    }

    /// Death (§9.6, body part): every revolute joint motor off so the
    /// corpse goes limp; pull joints reset; movement cleared.
    pub fn on_death(&mut self, solver: &mut Solver, dt: f32) {
        self.set_frozen(solver, false, dt);
        self.movement = Vec2::ZERO;
        self.target_movement = Vec2::ZERO;
        self.reset_pull_joints(solver);
        for j in self.joints.iter().flatten() {
            if !j.weld {
                warn_err("motor", solver.set_motor_enabled(j.handle, false));
            }
        }
    }

    /// Limbs connected to `from` through unsevered joints (including it).
    pub(crate) fn connected(&self, from: usize) -> Vec<bool> {
        let mut seen = vec![false; self.limbs.len()];
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            if i >= seen.len() || seen[i] {
                continue;
            }
            seen[i] = true;
            for j in self.joints.iter().flatten() {
                if j.severed {
                    continue;
                }
                if j.limb_a == i {
                    stack.push(j.limb_b);
                } else if j.limb_b == i {
                    stack.push(j.limb_a);
                }
            }
        }
        seen
    }

    /// Severs a joint (§9.5 steps 1–4). Returns the newly severed limbs, or
    /// `None` when refused.
    pub fn sever(
        &mut self,
        solver: &mut Solver,
        joint: usize,
        rng: &mut impl GameRng,
    ) -> Option<Vec<usize>> {
        let j = self.joints.get_mut(joint)?.as_mut()?;
        if !j.can_be_severed || j.severed {
            tracing::info!("ragdoll: joint {joint} cannot be severed");
            return None;
        }
        j.severed = true;
        let (a, b, handle) = (j.limb_a, j.limb_b, j.handle);
        warn_err("sever", solver.set_joint_enabled(handle, false));
        let (la, lb) = (self.limbs.get(a)?, self.limbs.get(b)?);
        let pa = pose(solver, la.body).position;
        let pb = pose(solver, lb.body).position;
        let mid = mul(pa + pb, 0.5);
        let d = pa - pb;
        let dir = if d.length_squared() < 0.0001 {
            let r = vector(rng, 1.0);
            Vec2::new(r[0], r[1])
        } else {
            normalize(d)
        };
        let total = la.mass + lb.mass;
        let (ma, mb, ba, bb) = (la.mass, lb.mass, la.body, lb.body);
        apply_impulse(solver, ba, mul(dir, total.min(500.0 * ma)), mid);
        apply_impulse(solver, bb, mul(dir, -total.min(500.0 * mb)), mid);
        let attached = match self.main_limb() {
            Some(m) => self.connected(m),
            None => vec![false; self.limbs.len()],
        };
        let mut newly = Vec::new();
        for i in 0..self.limbs.len() {
            if !attached[i] && !self.limbs[i].severed {
                newly.push(i);
            }
        }
        for &i in &newly {
            let group = self.connected(i);
            let fade = self
                .limbs
                .iter()
                .enumerate()
                .filter(|(k, _)| group[*k])
                .map(|(_, l)| l.own_fade_time)
                .fold(self.limbs[i].own_fade_time, f32::max);
            let l = &mut self.limbs[i];
            l.fade_time = fade;
            l.fade_timer = 0.0;
        }
        for &i in &newly {
            self.limbs[i].severed = true;
        }
        Some(newly)
    }

    /// Captures the previous transform of every enabled body (§11).
    pub fn capture_previous(&mut self, solver: &Solver) {
        for l in &mut self.limbs {
            l.glide.tick();
            if enabled(solver, l.body) {
                l.prev = pose(solver, l.body);
            }
        }
        for c in &mut self.colliders {
            if enabled(solver, c.body) {
                c.prev = pose(solver, c.body);
            }
        }
    }

    /// Places limb B of a joint relative to body A as the rest pose does
    /// (§2.7): mid-limit angle, anchors coincident, computed in double.
    pub(crate) fn rest_pose_joint(&mut self, solver: &mut Solver, joint: usize) {
        let Some(Some(j)) = self.joints.get(joint) else {
            return;
        };
        let theta = if j.weld {
            0.0
        } else {
            (f64::from(j.lower) + f64::from(j.upper)) / 2.0
        };
        let (a, b, anchor_a, anchor_b) = (j.limb_a, j.limb_b, j.anchor_a, j.anchor_b);
        let Some(body_a) = self.limbs.get(a).map(|l| l.body) else {
            return;
        };
        let pa = pose(solver, body_a);
        let world_anchor = solver
            .body(body_a)
            .map_or(pa.position, |b| b.world_point(anchor_a));
        let angle = f64::from(pa.angle) + theta;
        let r = rotate(anchor_b, angle);
        let position = Vec2::new(
            (f64::from(world_anchor.x) - r[0]) as f32,
            (f64::from(world_anchor.y) - r[1]) as f32,
        );
        if let Some(l) = self.limbs.get_mut(b) {
            set_pose(solver, l.body, &mut l.prev, position, angle as f32);
        }
    }
}
