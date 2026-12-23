// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// Ported from Box2D 2.3.1 (https://box2d.org), which carries this notice:
//
// Copyright (c) 2006-2013 Erin Catto http://www.gphysics.com
//
// This software is provided 'as-is', without any express or implied
// warranty.  In no event will the authors be held liable for any damages
// arising from the use of this software.
//
// Permission is granted to anyone to use this software for any purpose,
// including commercial applications, and to alter it and redistribute it
// freely, subject to the following restrictions:
//
// 1. The origin of this software must not be misrepresented; you must not
// claim that you wrote the original software. If you use this software
// in a product, an acknowledgment in the product documentation would be
// appreciated but is not required.
// 2. Altered source versions must be plainly marked as such, and must not be
// misrepresented as being the original software.
// 3. This notice may not be removed or altered from any source distribution.
//
// Altered: ported to Rust and changed as described in docs/specs/physics.md §4 (Abyssal).

//! The physics world (Box2D `b2World` plus the body and fixture operations
//! of `b2Body`/`b2Fixture` that touch other objects).
//!
//! Rules: docs/specs/physics.md §1.2–§1.5 (world, step order), §2.2
//! (filtering), §3.1 (factory behaviour), §4.2 D8/D9, §4.3 D12/D13 (mass),
//! §4.6 D27–D29 (body API), §4.7 (joint setters and wake rules), §4.8 D34
//! (creation-order lists) and D35 (deferred adds/removes).

use super::arena::{Arena, BodyHandle, ContactHandle, FixtureHandle, JointHandle};
use super::body::{Body, BodyDef, BodyType};
use super::contact::Contact;
use super::contact_manager::remove_edge;
use super::fixture::{Filter, Fixture, FixtureDef, FixtureProxy};
use super::joints::{
    DistanceJoint, Joint, JointDef, JointKind, JointKindDef, MouseJoint, PrismaticJoint,
    RevoluteJoint, RopeJoint, WeldJoint,
};
use super::listener::ContactListener;
use super::time_step::TimeStep;
use crate::collision::broad_phase::BroadPhase;
use crate::collision::{Aabb, RayCastInput, WorldManifold};
use crate::math::{Transform, Vec2, cross, cross_sv, dot};
use crate::settings::{GAME_GRAVITY, GAME_POSITION_ITERATIONS, GAME_VELOCITY_ITERATIONS};
use crate::shapes::{MassData, ShapeError};

/// Errors of world operations.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PhysicsError {
    /// The body handle is stale or invalid.
    #[error("invalid body handle")]
    InvalidBody,
    /// The fixture handle is stale or invalid.
    #[error("invalid fixture handle")]
    InvalidFixture,
    /// The joint handle is stale or invalid.
    #[error("invalid joint handle")]
    InvalidJoint,
    /// A value that must be finite is NaN or infinite.
    #[error("{0} is not finite")]
    NotFinite(&'static str),
    /// A value that must not be negative is negative.
    #[error("{0} is negative")]
    Negative(&'static str),
    /// A two-body joint was given the same body twice.
    #[error("a joint needs two different bodies")]
    SameBody,
    /// A two-body joint was given no second body.
    #[error("this joint type needs a second body")]
    MissingBodyB,
    /// A mouse joint was given a second body.
    #[error("a mouse joint takes a single body")]
    UnexpectedBodyB,
    /// The operation does not apply to this joint type.
    #[error("the operation does not apply to this joint type")]
    WrongJointType,
    /// A shape could not be built.
    #[error(transparent)]
    Shape(#[from] ShapeError),
}

/// Result of world operations.
pub type PhysicsResult<T> = Result<T, PhysicsError>;

/// Broad-phase user data of a fixture child.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProxyData {
    pub fixture: FixtureHandle,
    pub child_index: usize,
    pub body: BodyHandle,
}

/// World settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldDef {
    /// Gravity (the game uses (0, −9.82)).
    pub gravity: Vec2,
    /// Velocity iterations per step (the game uses 1).
    pub velocity_iterations: u32,
    /// Position iterations per step (the game uses 1).
    pub position_iterations: u32,
    /// May bodies sleep?
    pub allow_sleep: bool,
    /// Warm-start the solvers with the previous step's impulses.
    pub warm_starting: bool,
    /// Stored only: continuous collision is not ported (the game turns it off).
    pub continuous_physics: bool,
    /// Clear forces after every step.
    pub auto_clear_forces: bool,
}

impl Default for WorldDef {
    /// The game's settings (physics.md §1.2, §1.3).
    fn default() -> Self {
        WorldDef {
            gravity: GAME_GRAVITY,
            velocity_iterations: GAME_VELOCITY_ITERATIONS,
            position_iterations: GAME_POSITION_ITERATIONS,
            allow_sleep: true,
            warm_starting: true,
            continuous_physics: false,
            auto_clear_forces: true,
        }
    }
}

/// The physics world: owns bodies, fixtures, contacts and joints.
pub struct World {
    pub(crate) bodies: Arena<Body, BodyHandle>,
    pub(crate) fixtures: Arena<Fixture, FixtureHandle>,
    pub(crate) contacts: Arena<Contact, ContactHandle>,
    pub(crate) joints: Arena<Joint, JointHandle>,

    /// Bodies in creation order (D34).
    pub(crate) body_list: Vec<BodyHandle>,
    /// Joints in creation order (D34).
    pub(crate) joint_list: Vec<JointHandle>,
    /// Head (newest) of the world contact list.
    pub(crate) contact_list: Option<ContactHandle>,
    pub(crate) contact_count: usize,

    pub(crate) broad_phase: BroadPhase<ProxyData>,

    pub(crate) gravity: Vec2,
    pub(crate) velocity_iterations: u32,
    pub(crate) position_iterations: u32,
    pub(crate) allow_sleep: bool,
    pub(crate) warm_starting: bool,
    pub(crate) continuous_physics: bool,
    pub(crate) auto_clear_forces: bool,

    pub(crate) new_fixture: bool,
    pub(crate) inv_dt0: f32,
    next_body_serial: u64,

    pending_body_adds: Vec<BodyHandle>,
    pending_joint_adds: Vec<JointHandle>,
    pending_body_removals: Vec<BodyHandle>,
    pending_joint_removals: Vec<JointHandle>,
}

impl Default for World {
    fn default() -> Self {
        World::new(WorldDef::default())
    }
}

fn check_finite(v: f32, what: &'static str) -> PhysicsResult<()> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(PhysicsError::NotFinite(what))
    }
}

fn check_finite_v(v: Vec2, what: &'static str) -> PhysicsResult<()> {
    if v.is_valid() {
        Ok(())
    } else {
        Err(PhysicsError::NotFinite(what))
    }
}

impl World {
    /// An empty world.
    pub fn new(def: WorldDef) -> World {
        World {
            bodies: Arena::default(),
            fixtures: Arena::default(),
            contacts: Arena::default(),
            joints: Arena::default(),
            body_list: Vec::new(),
            joint_list: Vec::new(),
            contact_list: None,
            contact_count: 0,
            broad_phase: BroadPhase::new(),
            gravity: def.gravity,
            velocity_iterations: def.velocity_iterations,
            position_iterations: def.position_iterations,
            allow_sleep: def.allow_sleep,
            warm_starting: def.warm_starting,
            continuous_physics: def.continuous_physics,
            auto_clear_forces: def.auto_clear_forces,
            new_fixture: false,
            inv_dt0: 0.0,
            next_body_serial: 0,
            pending_body_adds: Vec::new(),
            pending_joint_adds: Vec::new(),
            pending_body_removals: Vec::new(),
            pending_joint_removals: Vec::new(),
        }
    }

    // ----------------------------------------------------------------------
    // Settings

    /// Gravity.
    pub fn gravity(&self) -> Vec2 {
        self.gravity
    }

    /// Sets gravity.
    pub fn set_gravity(&mut self, gravity: Vec2) {
        self.gravity = gravity;
    }

    /// Velocity and position iterations per step.
    pub fn iterations(&self) -> (u32, u32) {
        (self.velocity_iterations, self.position_iterations)
    }

    /// Sets the velocity and position iterations per step.
    pub fn set_iterations(&mut self, velocity: u32, position: u32) {
        self.velocity_iterations = velocity;
        self.position_iterations = position;
    }

    /// May bodies sleep?
    pub fn allow_sleep(&self) -> bool {
        self.allow_sleep
    }

    /// Allows or forbids sleeping; forbidding wakes every body.
    pub fn set_allow_sleep(&mut self, flag: bool) {
        if flag == self.allow_sleep {
            return;
        }
        self.allow_sleep = flag;
        if !flag {
            for &b in &self.body_list {
                self.bodies[b].set_awake_flag(true);
            }
        }
    }

    /// Warm starting enabled?
    pub fn warm_starting(&self) -> bool {
        self.warm_starting
    }

    /// Enables or disables warm starting.
    pub fn set_warm_starting(&mut self, flag: bool) {
        self.warm_starting = flag;
    }

    /// The stored continuous-physics flag (continuous collision is not ported).
    pub fn continuous_physics(&self) -> bool {
        self.continuous_physics
    }

    /// Stores the continuous-physics flag (no effect, see the crate docs).
    pub fn set_continuous_physics(&mut self, flag: bool) {
        self.continuous_physics = flag;
    }

    /// Are forces cleared after every step?
    pub fn auto_clear_forces(&self) -> bool {
        self.auto_clear_forces
    }

    /// Sets whether forces are cleared after every step.
    pub fn set_auto_clear_forces(&mut self, flag: bool) {
        self.auto_clear_forces = flag;
    }

    // ----------------------------------------------------------------------
    // Stepping

    /// Advances the world by `dt` seconds (physics.md §1.5): deferred changes,
    /// pending pair search, collide, solve, clear forces. A negative or
    /// non-finite `dt` does nothing.
    pub fn step<L: ContactListener + ?Sized>(&mut self, dt: f32, listener: &mut L) {
        if !(dt.is_finite() && dt >= 0.0) {
            return;
        }

        self.apply_pending(listener);

        // New fixtures: find their contacts first.
        if self.new_fixture {
            self.find_new_contacts();
            self.new_fixture = false;
        }

        let step = TimeStep {
            dt,
            inv_dt: if dt > 0.0 { 1.0 / dt } else { 0.0 },
            dt_ratio: self.inv_dt0 * dt,
            velocity_iterations: self.velocity_iterations,
            position_iterations: self.position_iterations,
            warm_starting: self.warm_starting,
        };

        // Update contacts; some are destroyed here.
        self.collide(listener);

        // Integrate velocities, solve constraints, integrate positions.
        if step.dt > 0.0 {
            self.solve(&step, listener);
        }

        // Continuous collision (TOI) is not ported; the game keeps it off.

        if self.auto_clear_forces {
            self.clear_forces();
        }

        if step.dt > 0.0 {
            self.inv_dt0 = step.inv_dt;
        }
    }

    /// Clears the force and torque of every body.
    pub fn clear_forces(&mut self) {
        for &b in &self.body_list {
            let body = &mut self.bodies[b];
            body.force = Vec2::ZERO;
            body.torque = 0.0;
        }
    }

    /// Applies the deferred changes (D35): added bodies (each followed by a
    /// pair search), added joints, removed bodies, removed joints.
    fn apply_pending<L: ContactListener + ?Sized>(&mut self, listener: &mut L) {
        for b in std::mem::take(&mut self.pending_body_adds) {
            let Some(body) = self.bodies.get_mut(b) else {
                continue;
            };
            if body.in_world {
                continue;
            }
            body.in_world = true;
            let enabled = body.enabled;
            self.body_list.push(b);
            if enabled {
                self.create_body_proxies(b);
            }
            self.find_new_contacts();
        }
        for j in std::mem::take(&mut self.pending_joint_adds) {
            let Some(joint) = self.joints.get(j) else {
                continue;
            };
            if joint.linked {
                continue;
            }
            let bodies_ok = self.bodies.contains(joint.body_a)
                && joint.body_b.is_none_or(|b| self.bodies.contains(b));
            if bodies_ok {
                self.link_joint(j);
            } else {
                self.joints.remove(j);
            }
        }
        for b in std::mem::take(&mut self.pending_body_removals) {
            let _ = self.destroy_body(b, listener);
        }
        for j in std::mem::take(&mut self.pending_joint_removals) {
            let _ = self.destroy_joint(j);
        }
    }

    // ----------------------------------------------------------------------
    // Bodies

    fn validate_body_def(def: &BodyDef) -> PhysicsResult<()> {
        check_finite_v(def.position, "body position")?;
        check_finite(def.angle, "body angle")?;
        check_finite_v(def.linear_velocity, "linear velocity")?;
        check_finite(def.angular_velocity, "angular velocity")?;
        check_finite(def.linear_damping, "linear damping")?;
        check_finite(def.angular_damping, "angular damping")?;
        check_finite(def.gravity_scale, "gravity scale")?;
        if def.linear_damping < 0.0 {
            return Err(PhysicsError::Negative("linear damping"));
        }
        if def.angular_damping < 0.0 {
            return Err(PhysicsError::Negative("angular damping"));
        }
        Ok(())
    }

    fn new_body(&mut self, def: &BodyDef) -> BodyHandle {
        let serial = self.next_body_serial;
        self.next_body_serial += 1;
        self.bodies.insert(Body::new(def, serial))
    }

    /// Creates a body and adds it to the world. With `def.find_new_contacts`
    /// (the original's default) a new-pair search runs right away, flushing
    /// the move buffer (D28).
    pub fn create_body(&mut self, def: &BodyDef) -> PhysicsResult<BodyHandle> {
        Self::validate_body_def(def)?;
        let h = self.new_body(def);
        self.bodies[h].in_world = true;
        self.body_list.push(h);
        if def.find_new_contacts {
            self.find_new_contacts();
        }
        Ok(h)
    }

    /// Creates a body that joins the world at the start of the next step
    /// (D35). Fixtures may be added meanwhile; they get proxies when the body
    /// joins, followed by a pair search.
    pub fn create_body_deferred(&mut self, def: &BodyDef) -> PhysicsResult<BodyHandle> {
        Self::validate_body_def(def)?;
        let h = self.new_body(def);
        self.pending_body_adds.push(h);
        Ok(h)
    }

    /// Destroys a body with its joints, contacts (separation events, D24) and
    /// fixtures.
    pub fn destroy_body<L: ContactListener + ?Sized>(
        &mut self,
        b: BodyHandle,
        listener: &mut L,
    ) -> PhysicsResult<()> {
        if !self.bodies.contains(b) {
            return Err(PhysicsError::InvalidBody);
        }

        // Joints, newest first.
        while let Some(&j) = self.bodies[b].joint_edges.last() {
            if self.destroy_joint(j).is_err() {
                self.bodies[b].joint_edges.pop();
            }
        }
        // Joints still waiting to be linked that use this body.
        let pending: Vec<JointHandle> = self
            .pending_joint_adds
            .iter()
            .copied()
            .filter(|&j| {
                self.joints
                    .get(j)
                    .is_some_and(|jt| jt.body_a == b || jt.body_b == Some(b))
            })
            .collect();
        for j in pending {
            self.joints.remove(j);
        }

        // Contacts, newest first.
        while let Some(&c) = self.bodies[b].contact_edges.last() {
            self.destroy_contact(c, listener);
        }

        // Fixtures (creation order).
        let fixtures = std::mem::take(&mut self.bodies[b].fixtures);
        for fh in fixtures {
            self.destroy_fixture_proxies(fh);
            self.fixtures.remove(fh);
        }

        if self.bodies[b].in_world {
            remove_edge(&mut self.body_list, b);
        }
        self.bodies.remove(b);
        Ok(())
    }

    /// Destroys a body at the start of the next step (D35).
    pub fn destroy_body_deferred(&mut self, b: BodyHandle) -> PhysicsResult<()> {
        if !self.bodies.contains(b) {
            return Err(PhysicsError::InvalidBody);
        }
        self.pending_body_removals.push(b);
        Ok(())
    }

    /// A body.
    pub fn body(&self, b: BodyHandle) -> Option<&Body> {
        self.bodies.get(b)
    }

    /// Mutable access to a body's user data and read access to the rest.
    pub fn body_mut(&mut self, b: BodyHandle) -> Option<&mut Body> {
        self.bodies.get_mut(b)
    }

    fn body_ref(&self, b: BodyHandle) -> PhysicsResult<&Body> {
        self.bodies.get(b).ok_or(PhysicsError::InvalidBody)
    }

    fn body_mut_ref(&mut self, b: BodyHandle) -> PhysicsResult<&mut Body> {
        self.bodies.get_mut(b).ok_or(PhysicsError::InvalidBody)
    }

    /// Bodies in creation order (D34).
    pub fn bodies(&self) -> impl Iterator<Item = BodyHandle> + '_ {
        self.body_list.iter().copied()
    }

    /// Number of bodies in the world (deferred adds not counted).
    pub fn body_count(&self) -> usize {
        self.body_list.len()
    }

    /// Sets the transform and immediately runs a new-pair search (D28).
    pub fn set_transform(
        &mut self,
        b: BodyHandle,
        position: Vec2,
        angle: f32,
    ) -> PhysicsResult<()> {
        self.set_transform_ignore_contacts(b, position, angle)?;
        self.find_new_contacts();
        Ok(())
    }

    /// Sets the transform without a pair search (Box2D 2.3's set-transform);
    /// moved proxies are buffered for the next search.
    pub fn set_transform_ignore_contacts(
        &mut self,
        b: BodyHandle,
        position: Vec2,
        angle: f32,
    ) -> PhysicsResult<()> {
        check_finite_v(position, "position")?;
        check_finite(angle, "angle")?;
        let body = self.body_mut_ref(b)?;
        body.xf = Transform::from_angle(position, angle);
        body.sweep.c = body.xf.mul_vec(body.sweep.local_center);
        body.sweep.a = angle;
        body.sweep.c0 = body.sweep.c;
        body.sweep.a0 = angle;
        let xf = body.xf;
        let n = body.fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            self.synchronize_fixture(fh, &xf, &xf);
        }
        Ok(())
    }

    /// Changes the body type: mass reset, a static body loses its velocity,
    /// the body wakes, its contacts are destroyed (separation events) and its
    /// proxies are re-buffered.
    pub fn set_body_type<L: ContactListener + ?Sized>(
        &mut self,
        b: BodyHandle,
        body_type: BodyType,
        listener: &mut L,
    ) -> PhysicsResult<()> {
        if self.body_ref(b)?.body_type == body_type {
            return Ok(());
        }
        self.bodies[b].body_type = body_type;
        self.reset_mass_data(b)?;

        if body_type == BodyType::Static {
            let body = &mut self.bodies[b];
            body.linear_velocity = Vec2::ZERO;
            body.angular_velocity = 0.0;
            body.sweep.a0 = body.sweep.a;
            body.sweep.c0 = body.sweep.c;
            self.synchronize_fixtures(b);
        }

        let body = &mut self.bodies[b];
        body.set_awake_flag(true);
        body.force = Vec2::ZERO;
        body.torque = 0.0;

        // Destroy the attached contacts, newest first.
        while let Some(&c) = self.bodies[b].contact_edges.last() {
            self.destroy_contact(c, listener);
        }

        // Touch the proxies so that new contacts are created when appropriate.
        self.touch_body_proxies(b);
        Ok(())
    }

    /// Enables or disables a body. Disabling destroys its proxies and contacts
    /// (separation events); enabling recreates the proxies in fixture order,
    /// contacts appear at the next pair search.
    pub fn set_enabled<L: ContactListener + ?Sized>(
        &mut self,
        b: BodyHandle,
        flag: bool,
        listener: &mut L,
    ) -> PhysicsResult<()> {
        let body = self.body_mut_ref(b)?;
        if body.enabled == flag {
            return Ok(());
        }
        body.enabled = flag;
        let in_world = body.in_world;
        if flag {
            if in_world {
                self.create_body_proxies(b);
            }
        } else {
            let n = self.bodies[b].fixtures.len();
            for k in 0..n {
                let fh = self.bodies[b].fixtures[k];
                self.destroy_fixture_proxies(fh);
            }
            while let Some(&c) = self.bodies[b].contact_edges.last() {
                self.destroy_contact(c, listener);
            }
        }
        Ok(())
    }

    /// Wakes the body or puts it to sleep (sleeping zeroes velocity and force).
    pub fn set_awake(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        self.body_mut_ref(b)?.set_awake_flag(flag);
        Ok(())
    }

    /// Allows or forbids sleeping for one body; forbidding wakes it.
    pub fn set_sleeping_allowed(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        let body = self.body_mut_ref(b)?;
        body.auto_sleep = flag;
        if !flag {
            body.set_awake_flag(true);
        }
        Ok(())
    }

    /// Sets fixed rotation: zeroes the angular velocity and resets the mass.
    pub fn set_fixed_rotation(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        let body = self.body_mut_ref(b)?;
        if body.fixed_rotation == flag {
            return Ok(());
        }
        body.fixed_rotation = flag;
        body.angular_velocity = 0.0;
        self.reset_mass_data(b)
    }

    /// Sets the bullet flag (stored; no continuous collision is run).
    pub fn set_bullet(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        self.body_mut_ref(b)?.bullet = flag;
        Ok(())
    }

    /// Makes the body skip gravity (D27).
    pub fn set_ignore_gravity(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        self.body_mut_ref(b)?.ignore_gravity = flag;
        Ok(())
    }

    /// Sets the gravity scale; non-finite values are rejected (D27).
    pub fn set_gravity_scale(&mut self, b: BodyHandle, scale: f32) -> PhysicsResult<()> {
        check_finite(scale, "gravity scale")?;
        self.body_mut_ref(b)?.gravity_scale = scale;
        Ok(())
    }

    /// Stores the "ignore CCD" flag (D27).
    pub fn set_ignore_ccd(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        self.body_mut_ref(b)?.ignore_ccd = flag;
        Ok(())
    }

    /// Enables the body-level listener handlers.
    pub fn set_body_events(&mut self, b: BodyHandle, flag: bool) -> PhysicsResult<()> {
        self.body_mut_ref(b)?.events = flag;
        Ok(())
    }

    /// Sets the linear velocity (ignored for static bodies; wakes on non-zero).
    pub fn set_linear_velocity(&mut self, b: BodyHandle, v: Vec2) -> PhysicsResult<()> {
        check_finite_v(v, "linear velocity")?;
        let body = self.body_mut_ref(b)?;
        if body.body_type == BodyType::Static {
            return Ok(());
        }
        if dot(v, v) > 0.0 {
            body.set_awake_flag(true);
        }
        body.linear_velocity = v;
        Ok(())
    }

    /// Sets the angular velocity (ignored for static bodies; wakes on non-zero).
    pub fn set_angular_velocity(&mut self, b: BodyHandle, w: f32) -> PhysicsResult<()> {
        check_finite(w, "angular velocity")?;
        let body = self.body_mut_ref(b)?;
        if body.body_type == BodyType::Static {
            return Ok(());
        }
        if w * w > 0.0 {
            body.set_awake_flag(true);
        }
        body.angular_velocity = w;
        Ok(())
    }

    /// Sets the linear damping.
    pub fn set_linear_damping(&mut self, b: BodyHandle, damping: f32) -> PhysicsResult<()> {
        check_finite(damping, "linear damping")?;
        self.body_mut_ref(b)?.linear_damping = damping;
        Ok(())
    }

    /// Sets the angular damping.
    pub fn set_angular_damping(&mut self, b: BodyHandle, damping: f32) -> PhysicsResult<()> {
        check_finite(damping, "angular damping")?;
        self.body_mut_ref(b)?.angular_damping = damping;
        Ok(())
    }

    fn dynamic_awake(&mut self, b: BodyHandle) -> PhysicsResult<Option<&mut Body>> {
        let body = self.body_mut_ref(b)?;
        if body.body_type != BodyType::Dynamic {
            return Ok(None);
        }
        body.set_awake_flag(true);
        Ok(Some(body))
    }

    /// Applies a force at a world point (wakes the body).
    pub fn apply_force(&mut self, b: BodyHandle, force: Vec2, point: Vec2) -> PhysicsResult<()> {
        check_finite_v(force, "force")?;
        check_finite_v(point, "point")?;
        if let Some(body) = self.dynamic_awake(b)? {
            body.force += force;
            body.torque += cross(point - body.sweep.c, force);
        }
        Ok(())
    }

    /// Applies a force at the body origin, not the centre of mass, so it
    /// produces a torque when they differ (the original's point-less overload,
    /// D29).
    pub fn apply_force_at_origin(&mut self, b: BodyHandle, force: Vec2) -> PhysicsResult<()> {
        let origin = self.body_ref(b)?.xf.p;
        self.apply_force(b, force, origin)
    }

    /// Applies a torque (wakes the body).
    pub fn apply_torque(&mut self, b: BodyHandle, torque: f32) -> PhysicsResult<()> {
        check_finite(torque, "torque")?;
        if let Some(body) = self.dynamic_awake(b)? {
            body.torque += torque;
        }
        Ok(())
    }

    /// Applies an impulse at a world point (wakes the body).
    pub fn apply_linear_impulse(
        &mut self,
        b: BodyHandle,
        impulse: Vec2,
        point: Vec2,
    ) -> PhysicsResult<()> {
        check_finite_v(impulse, "impulse")?;
        check_finite_v(point, "point")?;
        if let Some(body) = self.dynamic_awake(b)? {
            body.linear_velocity += body.inv_mass * impulse;
            body.angular_velocity += body.inv_i * cross(point - body.sweep.c, impulse);
        }
        Ok(())
    }

    /// Applies an impulse at the centre of mass, without torque (the
    /// original's point-less overload, D29).
    pub fn apply_linear_impulse_to_center(
        &mut self,
        b: BodyHandle,
        impulse: Vec2,
    ) -> PhysicsResult<()> {
        check_finite_v(impulse, "impulse")?;
        if let Some(body) = self.dynamic_awake(b)? {
            body.linear_velocity += body.inv_mass * impulse;
        }
        Ok(())
    }

    /// Applies an angular impulse (wakes the body).
    pub fn apply_angular_impulse(&mut self, b: BodyHandle, impulse: f32) -> PhysicsResult<()> {
        check_finite(impulse, "angular impulse")?;
        if let Some(body) = self.dynamic_awake(b)? {
            body.angular_velocity += body.inv_i * impulse;
        }
        Ok(())
    }

    /// What [`Self::reset_mass_data`] gives after `fh`, the newest fixture of
    /// `b`, was added. The rock of a level is one static body per region
    /// with thousands of fixtures; adding them all up again for each one took
    /// most of the time of building a level.
    fn add_mass(&mut self, b: BodyHandle, fh: FixtureHandle) -> PhysicsResult<()> {
        let mass = self.fixtures[fh].mass_data().mass;
        let body = &mut self.bodies[b];
        if !(body.body_type == BodyType::Static && body.mass_is_sum) {
            return self.reset_mass_data(b);
        }
        // The next term of the same sum, so the same float.
        body.mass += mass;
        body.sweep.c0 = body.xf.p;
        body.sweep.c = body.xf.p;
        body.sweep.a0 = body.sweep.a;
        Ok(())
    }

    /// Recomputes mass, centre and inertia from the fixtures, summed in
    /// fixture creation order (D12). Static bodies keep the summed mass as
    /// their reported mass (D13); kinematic bodies report 0.
    pub fn reset_mass_data(&mut self, b: BodyHandle) -> PhysicsResult<()> {
        let body = self.bodies.get_mut(b).ok_or(PhysicsError::InvalidBody)?;
        body.mass = 0.0;
        body.inv_mass = 0.0;
        body.inertia = 0.0;
        body.inv_i = 0.0;
        body.sweep.local_center = Vec2::ZERO;
        body.mass_is_sum = body.body_type == BodyType::Static;

        if body.body_type != BodyType::Dynamic {
            body.sweep.c0 = body.xf.p;
            body.sweep.c = body.xf.p;
            body.sweep.a0 = body.sweep.a;
            if body.body_type == BodyType::Static {
                // Matches original behaviour (D13).
                let n = body.fixtures.len();
                for k in 0..n {
                    let fh = self.bodies[b].fixtures[k];
                    let f = &self.fixtures[fh];
                    if f.density == 0.0 {
                        continue;
                    }
                    let md = f.mass_data();
                    self.bodies[b].mass += md.mass;
                }
            }
            return Ok(());
        }

        // Accumulate mass over all fixtures, in creation order (D12).
        let mut local_center = Vec2::ZERO;
        let n = body.fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            let f = &self.fixtures[fh];
            if f.density == 0.0 {
                continue;
            }
            let md = f.mass_data();
            let body = &mut self.bodies[b];
            body.mass += md.mass;
            local_center += md.mass * md.center;
            body.inertia += md.inertia;
        }

        let body = &mut self.bodies[b];
        // Compute the centre of mass.
        if body.mass > 0.0 {
            body.inv_mass = 1.0 / body.mass;
            local_center *= body.inv_mass;
        } else {
            // Force all dynamic bodies to have a positive mass.
            body.mass = 1.0;
            body.inv_mass = 1.0;
        }

        if body.inertia > 0.0 && !body.fixed_rotation {
            // Centre the inertia about the centre of mass.
            body.inertia -= body.mass * dot(local_center, local_center);
            body.inv_i = 1.0 / body.inertia;
        } else {
            body.inertia = 0.0;
            body.inv_i = 0.0;
        }

        // Move the centre of mass.
        let old_center = body.sweep.c;
        body.sweep.local_center = local_center;
        body.sweep.c = body.xf.mul_vec(body.sweep.local_center);
        body.sweep.c0 = body.sweep.c;

        // Update the centre-of-mass velocity.
        body.linear_velocity += cross_sv(body.angular_velocity, body.sweep.c - old_center);
        Ok(())
    }

    /// Overrides the mass properties of a dynamic body (ignored for others).
    pub fn set_mass_data(&mut self, b: BodyHandle, data: &MassData) -> PhysicsResult<()> {
        check_finite(data.mass, "mass")?;
        check_finite(data.inertia, "inertia")?;
        check_finite_v(data.center, "centre of mass")?;
        let body = self.body_mut_ref(b)?;
        if body.body_type != BodyType::Dynamic {
            return Ok(());
        }
        body.inv_mass = 0.0;
        body.inertia = 0.0;
        body.inv_i = 0.0;

        body.mass = data.mass;
        if body.mass <= 0.0 {
            body.mass = 1.0;
        }
        body.inv_mass = 1.0 / body.mass;

        if data.inertia > 0.0 && !body.fixed_rotation {
            body.inertia = data.inertia - body.mass * dot(data.center, data.center);
            body.inv_i = 1.0 / body.inertia;
        }

        let old_center = body.sweep.c;
        body.sweep.local_center = data.center;
        body.sweep.c = body.xf.mul_vec(body.sweep.local_center);
        body.sweep.c0 = body.sweep.c;

        body.linear_velocity += cross_sv(body.angular_velocity, body.sweep.c - old_center);
        Ok(())
    }

    /// Sets the categories of every fixture of the body and the body-level
    /// cache (D8).
    pub fn set_collision_categories(
        &mut self,
        b: BodyHandle,
        categories: u32,
    ) -> PhysicsResult<()> {
        let n = self.body_ref(b)?.fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            self.fixtures[fh].filter.categories = categories;
            self.refilter(fh);
        }
        let body = &mut self.bodies[b];
        body.cached_categories = categories;
        body.categories_uniform = true;
        Ok(())
    }

    /// Sets the mask of every fixture of the body and the body-level cache (D8).
    pub fn set_collides_with(&mut self, b: BodyHandle, mask: u32) -> PhysicsResult<()> {
        let n = self.body_ref(b)?.fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            self.fixtures[fh].filter.mask = mask;
            self.refilter(fh);
        }
        let body = &mut self.bodies[b];
        body.cached_mask = mask;
        body.mask_uniform = true;
        Ok(())
    }

    /// What [`Self::update_body_filter_cache`] gives after `fh`, the newest
    /// fixture of `b`, was added.
    fn add_to_filter_cache(&mut self, b: BodyHandle, fh: FixtureHandle) {
        let filter = self.fixtures[fh].filter;
        let body = &mut self.bodies[b];
        if body.fixtures.len() == 1 {
            body.cached_categories = filter.categories;
            body.cached_mask = filter.mask;
            (body.categories_uniform, body.mask_uniform) = (true, true);
        } else {
            // A cached value of fixtures that agree is their value.
            body.categories_uniform &= body.cached_categories == filter.categories;
            body.mask_uniform &= body.cached_mask == filter.mask;
        }
    }

    /// Recomputes the body-level "all fixtures agree" flags and caches (D8):
    /// a field shared by all fixtures becomes the cached value (with one
    /// fixture its value); when they disagree, or there are no fixtures, the
    /// cached value is kept. `categories`/`mask` select which pair is updated.
    fn update_body_filter_cache(&mut self, b: BodyHandle, categories: bool, mask: bool) {
        let body = &self.bodies[b];
        let mut cats = None;
        let mut masks = None;
        let mut cat_uniform = true;
        let mut mask_uniform = true;
        for &fh in &body.fixtures {
            let f = &self.fixtures[fh].filter;
            match cats {
                None => cats = Some(f.categories),
                Some(c) if c != f.categories => cat_uniform = false,
                _ => {}
            }
            match masks {
                None => masks = Some(f.mask),
                Some(m) if m != f.mask => mask_uniform = false,
                _ => {}
            }
        }
        let body = &mut self.bodies[b];
        if categories {
            body.categories_uniform = cat_uniform;
            if cat_uniform && let Some(c) = cats {
                body.cached_categories = c;
            }
        }
        if mask {
            body.mask_uniform = mask_uniform;
            if mask_uniform && let Some(m) = masks {
                body.cached_mask = m;
            }
        }
    }

    // ----------------------------------------------------------------------
    // Fixtures

    /// Attaches a fixture. With density > 0 the body mass is recomputed; the
    /// new fixture's contacts are found at the start of the next step.
    pub fn create_fixture(
        &mut self,
        b: BodyHandle,
        def: FixtureDef,
    ) -> PhysicsResult<FixtureHandle> {
        check_finite(def.density, "density")?;
        check_finite(def.friction, "friction")?;
        check_finite(def.restitution, "restitution")?;
        if def.density < 0.0 {
            return Err(PhysicsError::Negative("density"));
        }
        let body = self.body_ref(b)?;
        let create_proxies = body.enabled && body.in_world;
        let xf = body.xf;
        let density = def.density;
        let fh = self.fixtures.insert(Fixture::new(b, def));
        if create_proxies {
            self.create_fixture_proxies(fh, &xf);
        }
        self.bodies[b].fixtures.push(fh);
        if density > 0.0 {
            self.add_mass(b, fh)?;
        }
        self.add_to_filter_cache(b, fh);
        self.new_fixture = true;
        Ok(fh)
    }

    /// Detaches and destroys a fixture with its contacts (separation events).
    pub fn destroy_fixture<L: ContactListener + ?Sized>(
        &mut self,
        fh: FixtureHandle,
        listener: &mut L,
    ) -> PhysicsResult<()> {
        let b = self
            .fixtures
            .get(fh)
            .ok_or(PhysicsError::InvalidFixture)?
            .body;
        remove_edge(&mut self.bodies[b].fixtures, fh);

        // Destroy the contacts of this fixture, newest first.
        let edges: Vec<ContactHandle> =
            self.bodies[b].contact_edges.iter().rev().copied().collect();
        for c in edges {
            let involves = self
                .contacts
                .get(c)
                .is_some_and(|ct| ct.fixture_a == fh || ct.fixture_b == fh);
            if involves {
                self.destroy_contact(c, listener);
            }
        }

        self.destroy_fixture_proxies(fh);
        self.fixtures.remove(fh);
        self.reset_mass_data(b)?;
        self.update_body_filter_cache(b, true, true);
        Ok(())
    }

    /// A fixture.
    pub fn fixture(&self, fh: FixtureHandle) -> Option<&Fixture> {
        self.fixtures.get(fh)
    }

    /// Mutable access to a fixture's user data and read access to the rest.
    pub fn fixture_mut(&mut self, fh: FixtureHandle) -> Option<&mut Fixture> {
        self.fixtures.get_mut(fh)
    }

    /// Sets a fixture's filter: its contacts are re-filtered at the next
    /// collide and its proxies are re-buffered.
    pub fn set_filter(&mut self, fh: FixtureHandle, filter: Filter) -> PhysicsResult<()> {
        let b = self
            .fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?
            .body;
        let old = self.fixtures[fh].filter;
        self.fixtures[fh].filter = filter;
        self.refilter(fh);
        // A changed mask recomputes the mask flag and cache (D8). The spec does
        // not say what a single fixture's category change does; the categories
        // flag and cache are recomputed the same way (UNVERIFIED).
        self.update_body_filter_cache(
            b,
            old.categories != filter.categories,
            old.mask != filter.mask,
        );
        Ok(())
    }

    /// Makes a fixture a sensor or not (wakes the body on change).
    pub fn set_sensor(&mut self, fh: FixtureHandle, sensor: bool) -> PhysicsResult<()> {
        let f = self
            .fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?;
        if f.is_sensor != sensor {
            f.is_sensor = sensor;
            let b = f.body;
            self.bodies[b].set_awake_flag(true);
        }
        Ok(())
    }

    /// Sets a fixture's density (call [`World::reset_mass_data`] afterwards).
    pub fn set_density(&mut self, fh: FixtureHandle, density: f32) -> PhysicsResult<()> {
        check_finite(density, "density")?;
        if density < 0.0 {
            return Err(PhysicsError::Negative("density"));
        }
        let fixture = self
            .fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?;
        fixture.density = density;
        let b = fixture.body;
        self.bodies[b].mass_is_sum = false;
        Ok(())
    }

    /// Sets a fixture's friction (existing contacts keep their mixed value).
    pub fn set_friction(&mut self, fh: FixtureHandle, friction: f32) -> PhysicsResult<()> {
        check_finite(friction, "friction")?;
        self.fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?
            .friction = friction;
        Ok(())
    }

    /// Sets a fixture's restitution (existing contacts keep their mixed value).
    pub fn set_restitution(&mut self, fh: FixtureHandle, restitution: f32) -> PhysicsResult<()> {
        check_finite(restitution, "restitution")?;
        self.fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?
            .restitution = restitution;
        Ok(())
    }

    /// Enables the fixture-level listener handlers.
    pub fn set_fixture_events(&mut self, fh: FixtureHandle, flag: bool) -> PhysicsResult<()> {
        self.fixtures
            .get_mut(fh)
            .ok_or(PhysicsError::InvalidFixture)?
            .events = flag;
        Ok(())
    }

    /// The AABB stored with a fixture child's proxy: computed when the proxy
    /// was created and never updated afterwards (D9).
    pub fn fixture_proxy_aabb(&self, fh: FixtureHandle, child: usize) -> Option<Aabb> {
        self.fixtures.get(fh)?.proxies.get(child).map(|p| p.aabb)
    }

    fn refilter(&mut self, fh: FixtureHandle) {
        let b = self.fixtures[fh].body;
        // Flag the fixture's contacts for filtering.
        for &c in &self.bodies[b].contact_edges {
            let contact = &mut self.contacts[c];
            if contact.fixture_a == fh || contact.fixture_b == fh {
                contact.filter_flag = true;
            }
        }
        // Touch each proxy so that new pairs may be created.
        for p in &self.fixtures[fh].proxies {
            self.broad_phase.touch_proxy(p.proxy_id);
        }
    }

    fn create_fixture_proxies(&mut self, fh: FixtureHandle, xf: &Transform) {
        let fixture = &self.fixtures[fh];
        let body = fixture.body;
        let owner = self.bodies[body].serial;
        let child_count = fixture.shape.child_count();
        let mut proxies = Vec::with_capacity(child_count);
        for i in 0..child_count {
            let aabb = self.fixtures[fh].shape.compute_aabb(xf, i);
            let proxy_id = self.broad_phase.create_proxy(
                &aabb,
                ProxyData {
                    fixture: fh,
                    child_index: i,
                    body,
                },
                owner,
            );
            proxies.push(FixtureProxy {
                aabb,
                proxy_id,
                child_index: i,
            });
        }
        self.fixtures[fh].proxies = proxies;
    }

    fn create_body_proxies(&mut self, b: BodyHandle) {
        let xf = self.bodies[b].xf;
        let n = self.bodies[b].fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            self.create_fixture_proxies(fh, &xf);
        }
    }

    fn destroy_fixture_proxies(&mut self, fh: FixtureHandle) {
        let proxies = std::mem::take(&mut self.fixtures[fh].proxies);
        for p in proxies {
            self.broad_phase.destroy_proxy(p.proxy_id);
        }
    }

    fn touch_body_proxies(&mut self, b: BodyHandle) {
        for &fh in &self.bodies[b].fixtures {
            for p in &self.fixtures[fh].proxies {
                self.broad_phase.touch_proxy(p.proxy_id);
            }
        }
    }

    pub(crate) fn synchronize_fixture(
        &mut self,
        fh: FixtureHandle,
        xf1: &Transform,
        xf2: &Transform,
    ) {
        let fixture = &self.fixtures[fh];
        for p in &fixture.proxies {
            // An AABB covering the swept shape (may miss some rotation).
            let aabb1 = fixture.shape.compute_aabb(xf1, p.child_index);
            let aabb2 = fixture.shape.compute_aabb(xf2, p.child_index);
            let aabb = Aabb::combine(&aabb1, &aabb2);
            let displacement = xf2.p - xf1.p;
            // Matches original behaviour (D9): the stored proxy AABB is not updated.
            self.broad_phase.move_proxy(p.proxy_id, &aabb, displacement);
        }
    }

    // ----------------------------------------------------------------------
    // Contacts

    /// A contact.
    pub fn contact(&self, c: ContactHandle) -> Option<&Contact> {
        self.contacts.get(c)
    }

    /// Contacts in world-list order (newest first, the order of the collide pass).
    pub fn contacts(&self) -> ContactIter<'_> {
        ContactIter {
            world: self,
            cursor: self.contact_list,
        }
    }

    /// Number of contacts.
    pub fn contact_count(&self) -> usize {
        self.contact_count
    }

    /// The contact's manifold in world coordinates.
    pub fn world_manifold(&self, c: ContactHandle) -> Option<WorldManifold> {
        let contact = self.contacts.get(c)?;
        let fa = self.fixtures.get(contact.fixture_a)?;
        let fb = self.fixtures.get(contact.fixture_b)?;
        let ba = self.bodies.get(contact.body_a)?;
        let bb = self.bodies.get(contact.body_b)?;
        Some(WorldManifold::new(
            &contact.manifold,
            &ba.xf,
            fa.shape.radius(),
            &bb.xf,
            fb.shape.radius(),
        ))
    }

    /// Sets a contact's tangent speed (conveyor belts).
    pub fn set_contact_tangent_speed(&mut self, c: ContactHandle, speed: f32) -> PhysicsResult<()> {
        check_finite(speed, "tangent speed")?;
        if let Some(contact) = self.contacts.get_mut(c) {
            contact.tangent_speed = speed;
        }
        Ok(())
    }

    // ----------------------------------------------------------------------
    // Joints

    fn build_joint(&self, def: &JointDef) -> PhysicsResult<Joint> {
        let body_a = self.body_ref(def.body_a)?;
        if def.breakpoint.is_nan() {
            return Err(PhysicsError::NotFinite("breakpoint"));
        }
        let kind = match &def.kind {
            JointKindDef::Mouse(m) => {
                if def.body_b.is_some() {
                    return Err(PhysicsError::UnexpectedBodyB);
                }
                check_finite_v(m.target, "mouse target")?;
                check_finite(m.max_force, "max force")?;
                check_finite(m.frequency_hz, "frequency")?;
                check_finite(m.damping_ratio, "damping ratio")?;
                let local_anchor = body_a.xf.mul_t_vec(m.target);
                JointKind::Mouse(MouseJoint::new(m, local_anchor))
            }
            other => {
                let Some(b) = def.body_b else {
                    return Err(PhysicsError::MissingBodyB);
                };
                self.body_ref(b)?;
                if b == def.body_a {
                    return Err(PhysicsError::SameBody);
                }
                match other {
                    JointKindDef::Revolute(d) => JointKind::Revolute(RevoluteJoint::new(d)),
                    JointKindDef::Weld(d) => JointKind::Weld(WeldJoint::new(d)),
                    JointKindDef::Prismatic(d) => JointKind::Prismatic(PrismaticJoint::new(d)),
                    JointKindDef::Distance(d) => JointKind::Distance(DistanceJoint::new(d)),
                    JointKindDef::Rope(d) => JointKind::Rope(RopeJoint::new(d)),
                    JointKindDef::Mouse(_) => return Err(PhysicsError::WrongJointType),
                }
            }
        };
        Ok(Joint {
            body_a: def.body_a,
            body_b: def.body_b,
            collide_connected: def.collide_connected,
            enabled: def.enabled,
            breakpoint: def.breakpoint,
            breakpoint_squared: def.breakpoint * def.breakpoint,
            island_flag: false,
            linked: false,
            kind,
            user_data: def.user_data,
        })
    }

    fn link_joint(&mut self, j: JointHandle) {
        let joint = &mut self.joints[j];
        joint.linked = true;
        let (a, b, collide_connected) = (joint.body_a, joint.body_b, joint.collide_connected);
        self.joint_list.push(j);
        self.bodies[a].joint_edges.push(j);
        if let Some(b) = b {
            self.bodies[b].joint_edges.push(j);
            // If the joint prevents collisions, flag the contacts for filtering.
            if !collide_connected {
                self.flag_contacts_between(b, a);
            }
        }
        // Creating a joint doesn't wake the bodies.
    }

    fn flag_contacts_between(&mut self, b: BodyHandle, a: BodyHandle) {
        for &c in &self.bodies[b].contact_edges {
            let contact = &mut self.contacts[c];
            let other = if contact.body_a == b {
                contact.body_b
            } else {
                contact.body_a
            };
            if other == a {
                contact.filter_flag = true;
            }
        }
    }

    /// Creates a joint (does not wake the bodies).
    pub fn create_joint(&mut self, def: &JointDef) -> PhysicsResult<JointHandle> {
        let joint = self.build_joint(def)?;
        let j = self.joints.insert(joint);
        self.link_joint(j);
        Ok(j)
    }

    /// Creates a joint that is linked at the start of the next step (D35).
    pub fn create_joint_deferred(&mut self, def: &JointDef) -> PhysicsResult<JointHandle> {
        let joint = self.build_joint(def)?;
        let j = self.joints.insert(joint);
        self.pending_joint_adds.push(j);
        Ok(j)
    }

    /// Destroys a joint; wakes both bodies.
    pub fn destroy_joint(&mut self, j: JointHandle) -> PhysicsResult<()> {
        let joint = self.joints.remove(j).ok_or(PhysicsError::InvalidJoint)?;
        if !joint.linked {
            return Ok(());
        }
        remove_edge(&mut self.joint_list, j);

        let a = joint.body_a;
        if let Some(body) = self.bodies.get_mut(a) {
            body.set_awake_flag(true);
            remove_edge(&mut body.joint_edges, j);
        }
        if let Some(b) = joint.body_b {
            if let Some(body) = self.bodies.get_mut(b) {
                body.set_awake_flag(true);
                remove_edge(&mut body.joint_edges, j);
            }
            if !joint.collide_connected && self.bodies.contains(b) && self.bodies.contains(a) {
                self.flag_contacts_between(b, a);
            }
        }
        Ok(())
    }

    /// Destroys a joint at the start of the next step (D35).
    pub fn destroy_joint_deferred(&mut self, j: JointHandle) -> PhysicsResult<()> {
        if !self.joints.contains(j) {
            return Err(PhysicsError::InvalidJoint);
        }
        self.pending_joint_removals.push(j);
        Ok(())
    }

    /// A joint.
    pub fn joint(&self, j: JointHandle) -> Option<&Joint> {
        self.joints.get(j)
    }

    /// Mutable access to a joint. Changes made here do not wake the bodies.
    pub fn joint_mut(&mut self, j: JointHandle) -> Option<&mut Joint> {
        self.joints.get_mut(j)
    }

    /// Joints in creation order (D34).
    pub fn joints(&self) -> impl Iterator<Item = JointHandle> + '_ {
        self.joint_list.iter().copied()
    }

    /// Number of linked joints.
    pub fn joint_count(&self) -> usize {
        self.joint_list.len()
    }

    fn joint_ref(&self, j: JointHandle) -> PhysicsResult<&Joint> {
        self.joints.get(j).ok_or(PhysicsError::InvalidJoint)
    }

    fn joint_mut_ref(&mut self, j: JointHandle) -> PhysicsResult<&mut Joint> {
        self.joints.get_mut(j).ok_or(PhysicsError::InvalidJoint)
    }

    fn wake_joint_bodies(&mut self, j: JointHandle) {
        let (a, b) = {
            let joint = &self.joints[j];
            (joint.body_a, joint.body_b)
        };
        if let Some(body) = self.bodies.get_mut(a) {
            body.set_awake_flag(true);
        }
        if let Some(b) = b
            && let Some(body) = self.bodies.get_mut(b)
        {
            body.set_awake_flag(true);
        }
    }

    /// Enables or disables a joint. A disabled joint is not solved but still
    /// links islands and blocks collision (D30).
    pub fn set_joint_enabled(&mut self, j: JointHandle, flag: bool) -> PhysicsResult<()> {
        self.joints
            .get_mut(j)
            .ok_or(PhysicsError::InvalidJoint)?
            .enabled = flag;
        Ok(())
    }

    /// Sets the break point (D31); `f32::MAX` never breaks.
    pub fn set_joint_breakpoint(&mut self, j: JointHandle, breakpoint: f32) -> PhysicsResult<()> {
        if breakpoint.is_nan() {
            return Err(PhysicsError::NotFinite("breakpoint"));
        }
        let joint = self.joints.get_mut(j).ok_or(PhysicsError::InvalidJoint)?;
        joint.breakpoint = breakpoint;
        joint.breakpoint_squared = breakpoint * breakpoint;
        Ok(())
    }

    /// Enables the motor of a revolute or prismatic joint (wakes every time).
    pub fn set_motor_enabled(&mut self, j: JointHandle, flag: bool) -> PhysicsResult<()> {
        self.joint_ref(j)?;
        self.wake_joint_bodies(j);
        match &mut self.joints[j].kind {
            JointKind::Revolute(r) => r.enable_motor = flag,
            JointKind::Prismatic(p) => p.enable_motor = flag,
            _ => return Err(PhysicsError::WrongJointType),
        }
        Ok(())
    }

    /// Sets the motor speed of a revolute or prismatic joint (wakes every time).
    pub fn set_motor_speed(&mut self, j: JointHandle, speed: f32) -> PhysicsResult<()> {
        check_finite(speed, "motor speed")?;
        self.joint_ref(j)?;
        self.wake_joint_bodies(j);
        match &mut self.joints[j].kind {
            JointKind::Revolute(r) => r.motor_speed = speed,
            JointKind::Prismatic(p) => p.motor_speed = speed,
            _ => return Err(PhysicsError::WrongJointType),
        }
        Ok(())
    }

    /// Sets the largest motor torque of a revolute joint or force of a
    /// prismatic joint (wakes every time).
    pub fn set_max_motor_torque(&mut self, j: JointHandle, torque: f32) -> PhysicsResult<()> {
        check_finite(torque, "max motor torque")?;
        self.joint_ref(j)?;
        self.wake_joint_bodies(j);
        match &mut self.joints[j].kind {
            JointKind::Revolute(r) => r.max_motor_torque = torque,
            JointKind::Prismatic(p) => p.max_motor_force = torque,
            _ => return Err(PhysicsError::WrongJointType),
        }
        Ok(())
    }

    /// Enables the limit of a revolute or prismatic joint (wakes on change).
    pub fn set_limit_enabled(&mut self, j: JointHandle, flag: bool) -> PhysicsResult<()> {
        let changed = match &self.joint_ref(j)?.kind {
            JointKind::Revolute(r) => r.enable_limit != flag,
            JointKind::Prismatic(p) => p.enable_limit != flag,
            _ => return Err(PhysicsError::WrongJointType),
        };
        if changed {
            self.wake_joint_bodies(j);
            match &mut self.joints[j].kind {
                JointKind::Revolute(r) => {
                    r.enable_limit = flag;
                    r.impulse.z = 0.0;
                }
                JointKind::Prismatic(p) => {
                    p.enable_limit = flag;
                    p.impulse.z = 0.0;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Sets the limits of a revolute (angles) or prismatic (translations)
    /// joint (wakes on change).
    pub fn set_limits(&mut self, j: JointHandle, lower: f32, upper: f32) -> PhysicsResult<()> {
        check_finite(lower, "lower limit")?;
        check_finite(upper, "upper limit")?;
        let changed = match &self.joint_ref(j)?.kind {
            JointKind::Revolute(r) => lower != r.lower_angle || upper != r.upper_angle,
            JointKind::Prismatic(p) => lower != p.lower_translation || upper != p.upper_translation,
            _ => return Err(PhysicsError::WrongJointType),
        };
        if changed {
            self.wake_joint_bodies(j);
            match &mut self.joints[j].kind {
                JointKind::Revolute(r) => {
                    r.impulse.z = 0.0;
                    r.lower_angle = lower;
                    r.upper_angle = upper;
                }
                JointKind::Prismatic(p) => {
                    p.lower_translation = lower;
                    p.upper_translation = upper;
                    p.impulse.z = 0.0;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Sets the local anchors of a revolute or weld joint (the game mirrors
    /// them when a character turns around). The bodies are not woken, as
    /// the original's anchor setters do not wake them either.
    pub fn set_joint_anchors(
        &mut self,
        j: JointHandle,
        anchor_a: Vec2,
        anchor_b: Vec2,
    ) -> PhysicsResult<()> {
        check_finite_v(anchor_a, "anchor")?;
        check_finite_v(anchor_b, "anchor")?;
        match &mut self.joint_mut_ref(j)?.kind {
            JointKind::Revolute(r) => {
                r.local_anchor_a = anchor_a;
                r.local_anchor_b = anchor_b;
            }
            JointKind::Weld(w) => {
                w.local_anchor_a = anchor_a;
                w.local_anchor_b = anchor_b;
            }
            _ => return Err(PhysicsError::WrongJointType),
        }
        Ok(())
    }

    /// Sets the body-local anchor of a mouse joint.
    pub fn set_mouse_anchor(&mut self, j: JointHandle, anchor: Vec2) -> PhysicsResult<()> {
        check_finite_v(anchor, "mouse anchor")?;
        match &mut self.joint_mut_ref(j)?.kind {
            JointKind::Mouse(m) => m.local_anchor = anchor,
            _ => return Err(PhysicsError::WrongJointType),
        }
        Ok(())
    }

    /// Moves a mouse joint's target (wakes the body if asleep).
    pub fn set_mouse_target(&mut self, j: JointHandle, target: Vec2) -> PhysicsResult<()> {
        check_finite_v(target, "mouse target")?;
        let joint = self.joint_ref(j)?;
        let a = joint.body_a;
        if !matches!(joint.kind, JointKind::Mouse(_)) {
            return Err(PhysicsError::WrongJointType);
        }
        if let Some(body) = self.bodies.get_mut(a) {
            body.set_awake_flag(true);
        }
        if let JointKind::Mouse(m) = &mut self.joints[j].kind {
            m.target = target;
        }
        Ok(())
    }

    /// World anchor on body A (the target for a mouse joint).
    pub fn joint_anchor_a(&self, j: JointHandle) -> Option<Vec2> {
        let joint = self.joints.get(j)?;
        let a = self.bodies.get(joint.body_a)?;
        Some(match &joint.kind {
            JointKind::Revolute(r) => a.world_point(r.local_anchor_a),
            JointKind::Weld(w) => a.world_point(w.local_anchor_a),
            JointKind::Prismatic(p) => a.world_point(p.local_anchor_a),
            JointKind::Distance(d) => a.world_point(d.local_anchor_a),
            JointKind::Rope(r) => a.world_point(r.local_anchor_a),
            JointKind::Mouse(m) => m.target,
        })
    }

    /// World anchor on body B (the attached point for a mouse joint).
    pub fn joint_anchor_b(&self, j: JointHandle) -> Option<Vec2> {
        let joint = self.joints.get(j)?;
        if let JointKind::Mouse(m) = &joint.kind {
            return Some(self.bodies.get(joint.body_a)?.world_point(m.local_anchor));
        }
        let b = self.bodies.get(joint.body_b?)?;
        Some(match &joint.kind {
            JointKind::Revolute(r) => b.world_point(r.local_anchor_b),
            JointKind::Weld(w) => b.world_point(w.local_anchor_b),
            JointKind::Prismatic(p) => b.world_point(p.local_anchor_b),
            JointKind::Distance(d) => b.world_point(d.local_anchor_b),
            JointKind::Rope(r) => b.world_point(r.local_anchor_b),
            JointKind::Mouse(_) => return None,
        })
    }

    /// Current angle of a revolute joint (B angle − A angle − reference).
    pub fn revolute_joint_angle(&self, j: JointHandle) -> Option<f32> {
        let joint = self.joints.get(j)?;
        let JointKind::Revolute(r) = &joint.kind else {
            return None;
        };
        let a = self.bodies.get(joint.body_a)?;
        let b = self.bodies.get(joint.body_b?)?;
        Some(b.sweep.a - a.sweep.a - r.reference_angle)
    }

    /// Current relative angular speed of a revolute joint.
    pub fn revolute_joint_speed(&self, j: JointHandle) -> Option<f32> {
        let joint = self.joints.get(j)?;
        if !matches!(joint.kind, JointKind::Revolute(_)) {
            return None;
        }
        let a = self.bodies.get(joint.body_a)?;
        let b = self.bodies.get(joint.body_b?)?;
        Some(b.angular_velocity - a.angular_velocity)
    }

    /// Current translation of a prismatic joint along its axis.
    pub fn prismatic_joint_translation(&self, j: JointHandle) -> Option<f32> {
        let joint = self.joints.get(j)?;
        let JointKind::Prismatic(p) = &joint.kind else {
            return None;
        };
        let a = self.bodies.get(joint.body_a)?;
        let b = self.bodies.get(joint.body_b?)?;
        let p_a = a.world_point(p.local_anchor_a);
        let p_b = b.world_point(p.local_anchor_b);
        let d = p_b - p_a;
        let axis = a.world_vector(p.local_x_axis_a);
        Some(dot(d, axis))
    }

    // ----------------------------------------------------------------------
    // Queries

    /// Calls `callback` for every fixture child whose fat AABB overlaps
    /// `aabb`; return false to stop.
    pub fn query_aabb(&self, aabb: &Aabb, mut callback: impl FnMut(FixtureHandle) -> bool) {
        self.broad_phase.query(aabb, |proxy_id| {
            callback(self.broad_phase.user_data(proxy_id).fixture)
        });
    }

    /// Ray cast from `p1` to `p2`. The callback gets the fixture, hit point,
    /// normal and fraction, and returns the new max fraction: −1 ignores the
    /// fixture, 0 stops, the fraction clips the ray, 1 continues unclipped.
    pub fn ray_cast(
        &self,
        p1: Vec2,
        p2: Vec2,
        callback: impl FnMut(FixtureHandle, Vec2, Vec2, f32) -> f32,
    ) {
        self.ray_cast_filtered(p1, p2, u32::MAX, callback);
    }

    /// Ray cast that skips fixtures whose categories do not intersect
    /// `categories` (D10).
    pub fn ray_cast_filtered(
        &self,
        p1: Vec2,
        p2: Vec2,
        categories: u32,
        mut callback: impl FnMut(FixtureHandle, Vec2, Vec2, f32) -> f32,
    ) {
        if !p1.is_valid() || !p2.is_valid() {
            return;
        }
        let input = RayCastInput {
            p1,
            p2,
            max_fraction: 1.0,
        };
        self.broad_phase.ray_cast(&input, |sub, proxy_id| {
            let pd = self.broad_phase.user_data(proxy_id);
            let fixture = &self.fixtures[pd.fixture];
            if fixture.filter.categories & categories == 0 {
                return sub.max_fraction;
            }
            let body = &self.bodies[fixture.body];
            match fixture.shape.ray_cast(sub, &body.xf, pd.child_index) {
                Some(out) => {
                    let fraction = out.fraction;
                    let point = (1.0 - fraction) * sub.p1 + fraction * sub.p2;
                    callback(pd.fixture, point, out.normal, fraction)
                }
                None => sub.max_fraction,
            }
        });
    }

    /// Number of broad-phase proxies.
    pub fn proxy_count(&self) -> usize {
        self.broad_phase.proxy_count()
    }

    /// The broad phase (read-only; for tests and debugging).
    pub fn broad_phase(&self) -> &BroadPhase<impl Copy + Default> {
        &self.broad_phase
    }
}

/// Iterator over the world contact list.
pub struct ContactIter<'a> {
    world: &'a World,
    cursor: Option<ContactHandle>,
}

impl Iterator for ContactIter<'_> {
    type Item = ContactHandle;

    fn next(&mut self) -> Option<ContactHandle> {
        let c = self.cursor?;
        self.cursor = self.world.contacts.get(c).and_then(|ct| ct.next);
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::PolygonShape;

    /// Mass and filter flags are kept up fixture by fixture; adding all of
    /// them up again gives the same bits.
    #[test]
    fn what_is_added_up_equals_the_sum() {
        for body_type in [BodyType::Static, BodyType::Kinematic, BodyType::Dynamic] {
            let mut w = World::new(WorldDef::default());
            let def = BodyDef {
                body_type,
                ..BodyDef::default()
            };
            let b = w.create_body(&def).unwrap();
            let mut first = None;
            for k in 0..60u32 {
                let size = 0.1 + (k * 37 % 11) as f32 * 0.313;
                let shape = PolygonShape::new_box(size, 1.0 / size).unwrap();
                let filter = Filter {
                    categories: 1 + u32::from(k > 40),
                    mask: 7 + u32::from(k == 25),
                    ..Filter::default()
                };
                let def = FixtureDef::new(shape)
                    .density((k % 4) as f32 * 1.7)
                    .filter(filter);
                let fh = w.create_fixture(b, def).unwrap();
                let fixture = *first.get_or_insert(fh);
                if k == 30 {
                    w.set_density(fixture, 5.5).unwrap();
                }
                if k == 50 {
                    w.destroy_fixture(fixture, &mut crate::NoListener).unwrap();
                }
                let state = |w: &World| {
                    let b = &w.bodies[b];
                    let filters = (b.cached_categories, b.cached_mask);
                    let flags = (b.categories_uniform, b.mask_uniform);
                    let numbers = [b.mass, b.inertia, b.sweep.c.x, b.sweep.c.y, b.sweep.c0.x];
                    (numbers.map(f32::to_bits), filters, flags)
                };
                let kept = state(&w);
                w.update_body_filter_cache(b, true, true);
                // A new density counts from the next fixture with mass on.
                if k != 30 {
                    w.reset_mass_data(b).unwrap();
                }
                assert_eq!(kept, state(&w), "{body_type:?} {k}");
            }
        }
    }
}
