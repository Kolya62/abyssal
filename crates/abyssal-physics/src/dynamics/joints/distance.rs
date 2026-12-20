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

//! Distance joint (Box2D `b2DistanceJoint`): keeps two anchor points at a
//! fixed distance, rigidly or as a spring.
//!
//! C = norm(p2 − p1) − L, u = (p2 − p1) / norm(p2 − p1).
//!
//! Rules: docs/specs/physics.md §3.3 (docking), §4.7 (UNVERIFIED in detail
//! against the original; Box2D 2.3.1 is ported as is).

use super::SolverBody;
use crate::dynamics::time_step::SolverData;
use crate::math::{Rot, Vec2, abs, clamp, cross, cross_sv, dot};
use crate::settings::{LINEAR_SLOP, MAX_LINEAR_CORRECTION};

/// Distance joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceJointDef {
    /// Anchor in body A's coordinates.
    pub local_anchor_a: Vec2,
    /// Anchor in body B's coordinates.
    pub local_anchor_b: Vec2,
    /// Rest length.
    pub length: f32,
    /// Spring frequency in Hz; 0 makes the joint rigid.
    pub frequency_hz: f32,
    /// Spring damping ratio.
    pub damping_ratio: f32,
}

impl Default for DistanceJointDef {
    fn default() -> Self {
        DistanceJointDef {
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::ZERO,
            length: 1.0,
            frequency_hz: 0.0,
            damping_ratio: 0.0,
        }
    }
}

/// Distance joint state.
#[derive(Clone, Debug)]
pub struct DistanceJoint {
    pub(crate) frequency_hz: f32,
    pub(crate) damping_ratio: f32,
    pub(crate) bias: f32,
    pub(crate) local_anchor_a: Vec2,
    pub(crate) local_anchor_b: Vec2,
    pub(crate) gamma: f32,
    pub(crate) impulse: f32,
    pub(crate) length: f32,

    index_a: usize,
    index_b: usize,
    u: Vec2,
    r_a: Vec2,
    r_b: Vec2,
    local_center_a: Vec2,
    local_center_b: Vec2,
    inv_mass_a: f32,
    inv_mass_b: f32,
    inv_i_a: f32,
    inv_i_b: f32,
    mass: f32,
}

impl DistanceJoint {
    pub(crate) fn new(def: &DistanceJointDef) -> Self {
        DistanceJoint {
            local_anchor_a: def.local_anchor_a,
            local_anchor_b: def.local_anchor_b,
            length: def.length,
            frequency_hz: def.frequency_hz,
            damping_ratio: def.damping_ratio,
            impulse: 0.0,
            gamma: 0.0,
            bias: 0.0,
            index_a: 0,
            index_b: 0,
            u: Vec2::ZERO,
            r_a: Vec2::ZERO,
            r_b: Vec2::ZERO,
            local_center_a: Vec2::ZERO,
            local_center_b: Vec2::ZERO,
            inv_mass_a: 0.0,
            inv_mass_b: 0.0,
            inv_i_a: 0.0,
            inv_i_b: 0.0,
            mass: 0.0,
        }
    }

    /// Rest length.
    pub fn length(&self) -> f32 {
        self.length
    }

    /// Sets the rest length.
    pub fn set_length(&mut self, length: f32) {
        self.length = length;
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
        (inv_dt * self.impulse) * self.u
    }

    pub(crate) fn init_velocity_constraints(
        &mut self,
        a: &SolverBody,
        b: &SolverBody,
        data: &mut SolverData<'_>,
    ) {
        self.index_a = a.index;
        self.index_b = b.index;
        self.local_center_a = a.local_center;
        self.local_center_b = b.local_center;
        self.inv_mass_a = a.inv_mass;
        self.inv_mass_b = b.inv_mass;
        self.inv_i_a = a.inv_i;
        self.inv_i_b = b.inv_i;

        let c_a = data.positions[self.index_a].c;
        let a_a = data.positions[self.index_a].a;
        let mut v_a = data.velocities[self.index_a].v;
        let mut w_a = data.velocities[self.index_a].w;

        let c_b = data.positions[self.index_b].c;
        let a_b = data.positions[self.index_b].a;
        let mut v_b = data.velocities[self.index_b].v;
        let mut w_b = data.velocities[self.index_b].w;

        let q_a = Rot::new(a_a);
        let q_b = Rot::new(a_b);

        self.r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        self.r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);
        self.u = c_b + self.r_b - c_a - self.r_a;

        // Handle the singularity.
        let length = self.u.length();
        if length > LINEAR_SLOP {
            self.u *= 1.0 / length;
        } else {
            self.u = Vec2::ZERO;
        }

        let cr_au = cross(self.r_a, self.u);
        let cr_bu = cross(self.r_b, self.u);
        let mut inv_mass = self.inv_mass_a
            + self.inv_i_a * cr_au * cr_au
            + self.inv_mass_b
            + self.inv_i_b * cr_bu * cr_bu;

        // Effective mass.
        self.mass = if inv_mass != 0.0 { 1.0 / inv_mass } else { 0.0 };

        if self.frequency_hz > 0.0 {
            let c = length - self.length;

            // Frequency.
            let omega = 2.0 * std::f32::consts::PI * self.frequency_hz;
            // Damping coefficient.
            let d = 2.0 * self.mass * self.damping_ratio * omega;
            // Spring stiffness.
            let k = self.mass * omega * omega;

            // Soft-constraint coefficients.
            let h = data.step.dt;
            self.gamma = h * (d + h * k);
            self.gamma = if self.gamma != 0.0 {
                1.0 / self.gamma
            } else {
                0.0
            };
            self.bias = c * h * k * self.gamma;

            inv_mass += self.gamma;
            self.mass = if inv_mass != 0.0 { 1.0 / inv_mass } else { 0.0 };
        } else {
            self.gamma = 0.0;
            self.bias = 0.0;
        }

        if data.step.warm_starting {
            // Scale the impulse to support a variable time step.
            self.impulse *= data.step.dt_ratio;

            let p = self.impulse * self.u;
            v_a -= self.inv_mass_a * p;
            w_a -= self.inv_i_a * cross(self.r_a, p);
            v_b += self.inv_mass_b * p;
            w_b += self.inv_i_b * cross(self.r_b, p);
        } else {
            self.impulse = 0.0;
        }

        data.velocities[self.index_a].v = v_a;
        data.velocities[self.index_a].w = w_a;
        data.velocities[self.index_b].v = v_b;
        data.velocities[self.index_b].w = w_b;
    }

    pub(crate) fn solve_velocity_constraints(&mut self, data: &mut SolverData<'_>) {
        let mut v_a = data.velocities[self.index_a].v;
        let mut w_a = data.velocities[self.index_a].w;
        let mut v_b = data.velocities[self.index_b].v;
        let mut w_b = data.velocities[self.index_b].w;

        // Cdot = dot(u, v + cross(w, r))
        let vp_a = v_a + cross_sv(w_a, self.r_a);
        let vp_b = v_b + cross_sv(w_b, self.r_b);
        let cdot = dot(self.u, vp_b - vp_a);

        let impulse = -self.mass * (cdot + self.bias + self.gamma * self.impulse);
        self.impulse += impulse;

        let p = impulse * self.u;
        v_a -= self.inv_mass_a * p;
        w_a -= self.inv_i_a * cross(self.r_a, p);
        v_b += self.inv_mass_b * p;
        w_b += self.inv_i_b * cross(self.r_b, p);

        data.velocities[self.index_a].v = v_a;
        data.velocities[self.index_a].w = w_a;
        data.velocities[self.index_b].v = v_b;
        data.velocities[self.index_b].w = w_b;
    }

    pub(crate) fn solve_position_constraints(&mut self, data: &mut SolverData<'_>) -> bool {
        if self.frequency_hz > 0.0 {
            // No position correction for soft distance constraints.
            return true;
        }

        let mut c_a = data.positions[self.index_a].c;
        let mut a_a = data.positions[self.index_a].a;
        let mut c_b = data.positions[self.index_b].c;
        let mut a_b = data.positions[self.index_b].a;

        let q_a = Rot::new(a_a);
        let q_b = Rot::new(a_b);

        let r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        let r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);
        let mut u = c_b + r_b - c_a - r_a;

        let length = u.normalize();
        let mut c = length - self.length;
        c = clamp(c, -MAX_LINEAR_CORRECTION, MAX_LINEAR_CORRECTION);

        let impulse = -self.mass * c;
        let p = impulse * u;

        c_a -= self.inv_mass_a * p;
        a_a -= self.inv_i_a * cross(r_a, p);
        c_b += self.inv_mass_b * p;
        a_b += self.inv_i_b * cross(r_b, p);

        data.positions[self.index_a].c = c_a;
        data.positions[self.index_a].a = a_a;
        data.positions[self.index_b].c = c_b;
        data.positions[self.index_b].a = a_b;

        abs(c) < LINEAR_SLOP
    }
}
