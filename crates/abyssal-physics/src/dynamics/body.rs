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

//! Rigid bodies (Box2D `b2Body`): definition, state and read access.
//! Operations that touch other objects (fixtures, contacts, the broad phase)
//! live on [`crate::World`].
//!
//! Rules: docs/specs/physics.md §3.1 (mass), §4.3 D12/D13, §4.6 D27–D29,
//! §4.2 D8 (cached body filters).

use super::arena::{ContactHandle, FixtureHandle, JointHandle};
use crate::math::{Sweep, Transform, Vec2, cross_sv, dot};

/// Body type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BodyType {
    /// Zero mass, zero velocity, moved only by the user.
    #[default]
    Static,
    /// Zero mass, velocity set by the user, moved by the solver.
    Kinematic,
    /// Positive mass, moved by forces and contacts.
    Dynamic,
}

/// Everything needed to create a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyDef {
    /// Body type.
    pub body_type: BodyType,
    /// World position of the body origin.
    pub position: Vec2,
    /// World angle in radians.
    pub angle: f32,
    /// Linear velocity of the body origin.
    pub linear_velocity: Vec2,
    /// Angular velocity.
    pub angular_velocity: f32,
    /// Linear damping (clamped linear factor, D17).
    pub linear_damping: f32,
    /// Angular damping.
    pub angular_damping: f32,
    /// May the body sleep?
    pub allow_sleep: bool,
    /// Initially awake?
    pub awake: bool,
    /// Prevent rotation.
    pub fixed_rotation: bool,
    /// Bullet flag (stored; continuous collision is not run, physics.md §3.8).
    pub bullet: bool,
    /// Initially enabled (in the broad phase and simulation)?
    pub enabled: bool,
    /// Scale of the world gravity for this body.
    pub gravity_scale: f32,
    /// Skip gravity entirely (D27).
    pub ignore_gravity: bool,
    /// The original's "ignore CCD" flag (stored only; D27).
    pub ignore_ccd: bool,
    /// Call the body-level collision/separation handlers of the listener (D23, D24).
    pub events: bool,
    /// Free user value (e.g. a game entity id).
    pub user_data: u64,
    /// Run a new-pair search right after adding the body (the original's
    /// default; D28).
    pub find_new_contacts: bool,
}

impl Default for BodyDef {
    fn default() -> Self {
        BodyDef {
            body_type: BodyType::Static,
            position: Vec2::ZERO,
            angle: 0.0,
            linear_velocity: Vec2::ZERO,
            angular_velocity: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            allow_sleep: true,
            awake: true,
            fixed_rotation: false,
            bullet: false,
            enabled: true,
            gravity_scale: 1.0,
            ignore_gravity: false,
            ignore_ccd: false,
            events: false,
            user_data: 0,
            find_new_contacts: true,
        }
    }
}

/// A rigid body.
#[derive(Clone, Debug)]
pub struct Body {
    pub(crate) body_type: BodyType,
    pub(crate) awake: bool,
    pub(crate) enabled: bool,
    pub(crate) fixed_rotation: bool,
    pub(crate) auto_sleep: bool,
    pub(crate) bullet: bool,
    pub(crate) island_flag: bool,
    pub(crate) ignore_gravity: bool,
    pub(crate) ignore_ccd: bool,
    pub(crate) events: bool,
    /// Added to the world's body list (false while a deferred add is pending, D35).
    pub(crate) in_world: bool,
    /// Unique id used as the broad-phase owner tag (D7); never reused.
    pub(crate) serial: u64,
    pub(crate) island_index: usize,
    /// `mass` is the sum over the fixtures of a static body, in their order.
    pub(crate) mass_is_sum: bool,

    pub(crate) xf: Transform,
    pub(crate) sweep: Sweep,

    pub(crate) linear_velocity: Vec2,
    pub(crate) angular_velocity: f32,

    pub(crate) force: Vec2,
    pub(crate) torque: f32,

    /// Fixtures in creation order (D5, D12).
    pub(crate) fixtures: Vec<FixtureHandle>,
    /// Contact edges, oldest first; walked from the end (newest first) like
    /// the original's head-inserted list.
    pub(crate) contact_edges: Vec<ContactHandle>,
    /// Joint edges, oldest first; walked from the end (newest first).
    pub(crate) joint_edges: Vec<JointHandle>,

    pub(crate) mass: f32,
    pub(crate) inv_mass: f32,
    /// Rotational inertia about the centre of mass.
    pub(crate) inertia: f32,
    pub(crate) inv_i: f32,

    pub(crate) linear_damping: f32,
    pub(crate) angular_damping: f32,
    pub(crate) gravity_scale: f32,

    pub(crate) sleep_time: f32,

    /// Body-level filter cache for the broad-phase pre-filter (D8).
    pub(crate) cached_categories: u32,
    pub(crate) cached_mask: u32,
    pub(crate) categories_uniform: bool,
    pub(crate) mask_uniform: bool,

    /// Free user value.
    pub user_data: u64,
}

impl Body {
    pub(crate) fn new(def: &BodyDef, serial: u64) -> Body {
        let xf = Transform::from_angle(def.position, def.angle);
        let (mass, inv_mass) = if def.body_type == BodyType::Dynamic {
            (1.0, 1.0)
        } else {
            (0.0, 0.0)
        };
        Body {
            body_type: def.body_type,
            awake: def.awake,
            enabled: def.enabled,
            fixed_rotation: def.fixed_rotation,
            auto_sleep: def.allow_sleep,
            bullet: def.bullet,
            island_flag: false,
            ignore_gravity: def.ignore_gravity,
            ignore_ccd: def.ignore_ccd,
            events: def.events,
            in_world: false,
            serial,
            island_index: 0,
            mass_is_sum: false,
            xf,
            sweep: Sweep {
                local_center: Vec2::ZERO,
                c0: xf.p,
                c: xf.p,
                a0: def.angle,
                a: def.angle,
                alpha0: 0.0,
            },
            linear_velocity: def.linear_velocity,
            angular_velocity: def.angular_velocity,
            force: Vec2::ZERO,
            torque: 0.0,
            fixtures: Vec::new(),
            contact_edges: Vec::new(),
            joint_edges: Vec::new(),
            mass,
            inv_mass,
            inertia: 0.0,
            inv_i: 0.0,
            linear_damping: def.linear_damping,
            angular_damping: def.angular_damping,
            gravity_scale: def.gravity_scale,
            sleep_time: 0.0,
            cached_categories: super::fixture::Filter::default().categories,
            cached_mask: super::fixture::Filter::default().mask,
            categories_uniform: true,
            mask_uniform: true,
            user_data: def.user_data,
        }
    }

    /// Body type.
    pub fn body_type(&self) -> BodyType {
        self.body_type
    }

    /// The body transform (origin and rotation).
    pub fn transform(&self) -> &Transform {
        &self.xf
    }

    /// World position of the body origin.
    pub fn position(&self) -> Vec2 {
        self.xf.p
    }

    /// World angle.
    pub fn angle(&self) -> f32 {
        self.sweep.a
    }

    /// World position of the centre of mass.
    pub fn world_center(&self) -> Vec2 {
        self.sweep.c
    }

    /// Centre of mass in body coordinates.
    pub fn local_center(&self) -> Vec2 {
        self.sweep.local_center
    }

    /// The sweep (start-of-step and current centre and angle).
    pub fn sweep(&self) -> &Sweep {
        &self.sweep
    }

    /// Linear velocity of the centre of mass.
    pub fn linear_velocity(&self) -> Vec2 {
        self.linear_velocity
    }

    /// Angular velocity.
    pub fn angular_velocity(&self) -> f32 {
        self.angular_velocity
    }

    /// Accumulated force (cleared after each step).
    pub fn force(&self) -> Vec2 {
        self.force
    }

    /// Accumulated torque (cleared after each step).
    pub fn torque(&self) -> f32 {
        self.torque
    }

    /// Mass. Static bodies report the sum of their fixture masses (D13);
    /// kinematic bodies report 0.
    pub fn mass(&self) -> f32 {
        self.mass
    }

    /// Inverse mass (0 for static and kinematic bodies).
    pub fn inv_mass(&self) -> f32 {
        self.inv_mass
    }

    /// Rotational inertia about the body origin.
    pub fn inertia(&self) -> f32 {
        self.inertia + self.mass * dot(self.sweep.local_center, self.sweep.local_center)
    }

    /// Inverse rotational inertia about the centre of mass.
    pub fn inv_inertia(&self) -> f32 {
        self.inv_i
    }

    /// Linear damping.
    pub fn linear_damping(&self) -> f32 {
        self.linear_damping
    }

    /// Angular damping.
    pub fn angular_damping(&self) -> f32 {
        self.angular_damping
    }

    /// Gravity scale.
    pub fn gravity_scale(&self) -> f32 {
        self.gravity_scale
    }

    /// True when gravity is skipped for this body (D27).
    pub fn ignores_gravity(&self) -> bool {
        self.ignore_gravity
    }

    /// The stored "ignore CCD" flag (D27).
    pub fn ignores_ccd(&self) -> bool {
        self.ignore_ccd
    }

    /// Awake?
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    /// Enabled (has broad-phase proxies and takes part in the simulation)?
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Fixed rotation?
    pub fn is_fixed_rotation(&self) -> bool {
        self.fixed_rotation
    }

    /// May the body sleep?
    pub fn is_sleeping_allowed(&self) -> bool {
        self.auto_sleep
    }

    /// Bullet flag.
    pub fn is_bullet(&self) -> bool {
        self.bullet
    }

    /// Time the body has been still, in seconds.
    pub fn sleep_time(&self) -> f32 {
        self.sleep_time
    }

    /// Fixtures in creation order.
    pub fn fixtures(&self) -> &[FixtureHandle] {
        &self.fixtures
    }

    /// Contacts touching this body's list, newest first.
    pub fn contacts(&self) -> impl Iterator<Item = ContactHandle> + '_ {
        self.contact_edges.iter().rev().copied()
    }

    /// Joints attached to this body, newest first.
    pub fn joints(&self) -> impl Iterator<Item = JointHandle> + '_ {
        self.joint_edges.iter().rev().copied()
    }

    /// The body-level cached categories and mask used by the broad-phase
    /// pre-filter (D8).
    pub fn cached_filter(&self) -> (u32, u32) {
        (self.cached_categories, self.cached_mask)
    }

    /// Converts a body-local point to world coordinates.
    pub fn world_point(&self, local_point: Vec2) -> Vec2 {
        self.xf.mul_vec(local_point)
    }

    /// Converts a body-local vector to world coordinates.
    pub fn world_vector(&self, local_vector: Vec2) -> Vec2 {
        self.xf.q.mul_vec(local_vector)
    }

    /// Converts a world point to body-local coordinates.
    pub fn local_point(&self, world_point: Vec2) -> Vec2 {
        self.xf.mul_t_vec(world_point)
    }

    /// Converts a world vector to body-local coordinates.
    pub fn local_vector(&self, world_vector: Vec2) -> Vec2 {
        self.xf.q.mul_t_vec(world_vector)
    }

    /// Velocity of a world point attached to the body.
    pub fn linear_velocity_from_world_point(&self, world_point: Vec2) -> Vec2 {
        self.linear_velocity + cross_sv(self.angular_velocity, world_point - self.sweep.c)
    }

    pub(crate) fn set_awake_flag(&mut self, flag: bool) {
        if flag {
            if !self.awake {
                self.awake = true;
                self.sleep_time = 0.0;
            }
        } else {
            self.awake = false;
            self.sleep_time = 0.0;
            self.linear_velocity = Vec2::ZERO;
            self.angular_velocity = 0.0;
            self.force = Vec2::ZERO;
            self.torque = 0.0;
        }
    }

    pub(crate) fn synchronize_transform(&mut self) {
        self.xf.q = crate::math::Rot::new(self.sweep.a);
        self.xf.p = self.sweep.c - self.xf.q.mul_vec(self.sweep.local_center);
    }
}
