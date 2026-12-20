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

//! Single-body mouse joint (Box2D `b2MouseJoint` without the ground body):
//! a soft spring pulling a point of one body toward a world target.
//!
//! C = p − target, Cdot = v + cross(w, r), J = [I r_skew].
//!
//! Rules: docs/specs/physics.md §3.7 (limb pull joints), §4.7 D33.

use super::SolverBody;
use crate::dynamics::time_step::SolverData;
use crate::math::{Mat22, Rot, Vec2, cross, cross_sv};

/// Mouse joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseJointDef {
    /// World target; the anchor on the body is where the target is at creation.
    pub target: Vec2,
    /// Largest constraint force (typically a multiple of the body weight).
    pub max_force: f32,
    /// Spring frequency in Hz.
    pub frequency_hz: f32,
    /// Spring damping ratio.
    pub damping_ratio: f32,
}

impl Default for MouseJointDef {
    fn default() -> Self {
        MouseJointDef {
            target: Vec2::ZERO,
            max_force: 0.0,
            frequency_hz: 5.0,
            damping_ratio: 0.7,
        }
    }
}

/// Mouse joint state.
#[derive(Clone, Debug)]
pub struct MouseJoint {
    pub(crate) local_anchor: Vec2,
    pub(crate) target: Vec2,
    pub(crate) frequency_hz: f32,
    pub(crate) damping_ratio: f32,
    pub(crate) beta: f32,
    pub(crate) impulse: Vec2,
    pub(crate) max_force: f32,
    pub(crate) gamma: f32,

    index: usize,
    r: Vec2,
    local_center: Vec2,
    inv_mass: f32,
    inv_i: f32,
    mass: Mat22,
    c: Vec2,
}

impl MouseJoint {
    /// `local_anchor` is the target expressed in the body frame at creation.
    pub(crate) fn new(def: &MouseJointDef, local_anchor: Vec2) -> Self {
        MouseJoint {
            local_anchor,
            target: def.target,
            frequency_hz: def.frequency_hz,
            damping_ratio: def.damping_ratio,
            beta: 0.0,
            impulse: Vec2::ZERO,
            max_force: def.max_force,
            gamma: 0.0,
            index: 0,
            r: Vec2::ZERO,
            local_center: Vec2::ZERO,
            inv_mass: 0.0,
            inv_i: 0.0,
            mass: Mat22::ZERO,
            c: Vec2::ZERO,
        }
    }

    /// The world target.
    pub fn target(&self) -> Vec2 {
        self.target
    }

    /// The anchor in body coordinates.
    pub fn local_anchor(&self) -> Vec2 {
        self.local_anchor
    }

    /// Moves the anchor on the body.
    pub fn set_local_anchor(&mut self, anchor: Vec2) {
        self.local_anchor = anchor;
    }

    /// Largest force.
    pub fn max_force(&self) -> f32 {
        self.max_force
    }

    /// Sets the largest force.
    pub fn set_max_force(&mut self, force: f32) {
        self.max_force = force;
    }

    /// Spring frequency.
    pub fn frequency(&self) -> f32 {
        self.frequency_hz
    }

    /// Sets the spring frequency.
    pub fn set_frequency(&mut self, hz: f32) {
        self.frequency_hz = hz;
    }

    /// Damping ratio.
    pub fn damping_ratio(&self) -> f32 {
        self.damping_ratio
    }

    /// Sets the damping ratio.
    pub fn set_damping_ratio(&mut self, ratio: f32) {
        self.damping_ratio = ratio;
    }

    pub(crate) fn reaction_force(&self, inv_dt: f32) -> Vec2 {
        inv_dt * self.impulse
    }

    pub(crate) fn init_velocity_constraints(&mut self, a: &SolverBody, data: &mut SolverData<'_>) {
        self.index = a.index;
        self.local_center = a.local_center;
        self.inv_mass = a.inv_mass;
        self.inv_i = a.inv_i;

        let c_b = data.positions[self.index].c;
        let a_b = data.positions[self.index].a;
        let mut v_b = data.velocities[self.index].v;
        let mut w_b = data.velocities[self.index].w;

        let q_b = Rot::new(a_b);

        let mass = a.mass;

        // Frequency.
        let omega = 2.0 * std::f32::consts::PI * self.frequency_hz;
        // Damping coefficient.
        let d = 2.0 * mass * self.damping_ratio * omega;
        // Spring stiffness.
        let k = mass * (omega * omega);

        // gamma has units of inverse mass, beta of inverse time.
        let h = data.step.dt;
        self.gamma = h * (d + h * k);
        if self.gamma != 0.0 {
            self.gamma = 1.0 / self.gamma;
        }
        self.beta = h * k * self.gamma;

        // Effective mass matrix.
        self.r = q_b.mul_vec(self.local_anchor - self.local_center);

        let mut km = Mat22::ZERO;
        km.ex.x = self.inv_mass + self.inv_i * self.r.y * self.r.y + self.gamma;
        km.ex.y = -self.inv_i * self.r.x * self.r.y;
        km.ey.x = km.ex.y;
        km.ey.y = self.inv_mass + self.inv_i * self.r.x * self.r.x + self.gamma;

        self.mass = km.inverse();

        self.c = c_b + self.r - self.target;
        self.c *= self.beta;

        // Cheat with some damping.
        w_b *= 0.98;

        if data.step.warm_starting {
            self.impulse *= data.step.dt_ratio;
            v_b += self.inv_mass * self.impulse;
            w_b += self.inv_i * cross(self.r, self.impulse);
        } else {
            self.impulse = Vec2::ZERO;
        }

        data.velocities[self.index].v = v_b;
        data.velocities[self.index].w = w_b;
    }

    pub(crate) fn solve_velocity_constraints(&mut self, data: &mut SolverData<'_>) {
        let mut v_b = data.velocities[self.index].v;
        let mut w_b = data.velocities[self.index].w;

        // Cdot = v + cross(w, r)
        let cdot = v_b + cross_sv(w_b, self.r);
        let mut impulse = self
            .mass
            .mul_vec(-(cdot + self.c + self.gamma * self.impulse));

        let old_impulse = self.impulse;
        self.impulse += impulse;
        let max_impulse = data.step.dt * self.max_force;
        if self.impulse.length_squared() > max_impulse * max_impulse {
            self.impulse *= max_impulse / self.impulse.length();
        }
        impulse = self.impulse - old_impulse;

        v_b += self.inv_mass * impulse;
        w_b += self.inv_i * cross(self.r, impulse);

        data.velocities[self.index].v = v_b;
        data.velocities[self.index].w = w_b;
    }
}
