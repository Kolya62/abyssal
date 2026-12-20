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

//! Weld joint (Box2D `b2WeldJoint`): glues two bodies together, rigidly or
//! with a soft angular spring.
//!
//! Point-to-point: C = p2 − p1; angle: C = angle2 − angle1 − referenceAngle.
//!
//! Rules: docs/specs/physics.md §4.7 D32 — the "body B infinite mass" option
//! treats body B's inverse mass and inertia as 0 inside this joint only.

use super::SolverBody;
use crate::dynamics::time_step::SolverData;
use crate::math::{Mat33, Rot, Vec2, Vec3, abs, cross, cross_sv};
use crate::settings::{ANGULAR_SLOP, LINEAR_SLOP};

/// Weld joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeldJointDef {
    /// Anchor in body A's coordinates.
    pub local_anchor_a: Vec2,
    /// Anchor in body B's coordinates.
    pub local_anchor_b: Vec2,
    /// Body B angle minus body A angle in the reference state.
    pub reference_angle: f32,
    /// Angular spring frequency in Hz; 0 makes the joint rigid.
    pub frequency_hz: f32,
    /// Angular spring damping ratio.
    pub damping_ratio: f32,
    /// Treat body B as infinitely heavy inside this joint (D32).
    pub body_b_infinite_mass: bool,
}

impl Default for WeldJointDef {
    fn default() -> Self {
        WeldJointDef {
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::ZERO,
            reference_angle: 0.0,
            frequency_hz: 0.0,
            damping_ratio: 0.0,
            body_b_infinite_mass: false,
        }
    }
}

/// Weld joint state.
#[derive(Clone, Debug)]
pub struct WeldJoint {
    pub(crate) local_anchor_a: Vec2,
    pub(crate) local_anchor_b: Vec2,
    pub(crate) reference_angle: f32,
    pub(crate) frequency_hz: f32,
    pub(crate) damping_ratio: f32,
    pub(crate) body_b_infinite_mass: bool,
    pub(crate) bias: f32,
    pub(crate) gamma: f32,
    pub(crate) impulse: Vec3,

    index_a: usize,
    index_b: usize,
    r_a: Vec2,
    r_b: Vec2,
    local_center_a: Vec2,
    local_center_b: Vec2,
    inv_mass_a: f32,
    inv_mass_b: f32,
    inv_i_a: f32,
    inv_i_b: f32,
    mass: Mat33,
}

impl WeldJoint {
    pub(crate) fn new(def: &WeldJointDef) -> Self {
        WeldJoint {
            local_anchor_a: def.local_anchor_a,
            local_anchor_b: def.local_anchor_b,
            reference_angle: def.reference_angle,
            frequency_hz: def.frequency_hz,
            damping_ratio: def.damping_ratio,
            body_b_infinite_mass: def.body_b_infinite_mass,
            bias: 0.0,
            gamma: 0.0,
            impulse: Vec3::ZERO,
            index_a: 0,
            index_b: 0,
            r_a: Vec2::ZERO,
            r_b: Vec2::ZERO,
            local_center_a: Vec2::ZERO,
            local_center_b: Vec2::ZERO,
            inv_mass_a: 0.0,
            inv_mass_b: 0.0,
            inv_i_a: 0.0,
            inv_i_b: 0.0,
            mass: Mat33::ZERO,
        }
    }

    /// Anchor in body A's coordinates.
    pub fn local_anchor_a(&self) -> Vec2 {
        self.local_anchor_a
    }

    /// Anchor in body B's coordinates.
    pub fn local_anchor_b(&self) -> Vec2 {
        self.local_anchor_b
    }

    /// Reference angle.
    pub fn reference_angle(&self) -> f32 {
        self.reference_angle
    }

    /// Spring frequency.
    pub fn frequency(&self) -> f32 {
        self.frequency_hz
    }

    /// Sets the spring frequency (does not wake the bodies, as in Box2D).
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

    /// Is body B treated as infinitely heavy (D32)?
    pub fn body_b_infinite_mass(&self) -> bool {
        self.body_b_infinite_mass
    }

    /// Sets the infinite-mass option (D32).
    pub fn set_body_b_infinite_mass(&mut self, flag: bool) {
        self.body_b_infinite_mass = flag;
    }

    pub(crate) fn reaction_force(&self, inv_dt: f32) -> Vec2 {
        inv_dt * Vec2::new(self.impulse.x, self.impulse.y)
    }

    pub(crate) fn reaction_torque(&self, inv_dt: f32) -> f32 {
        inv_dt * self.impulse.z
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
        self.inv_i_a = a.inv_i;
        if self.body_b_infinite_mass {
            // Matches original behaviour (D32).
            self.inv_mass_b = 0.0;
            self.inv_i_b = 0.0;
        } else {
            self.inv_mass_b = b.inv_mass;
            self.inv_i_b = b.inv_i;
        }

        let a_a = data.positions[self.index_a].a;
        let mut v_a = data.velocities[self.index_a].v;
        let mut w_a = data.velocities[self.index_a].w;

        let a_b = data.positions[self.index_b].a;
        let mut v_b = data.velocities[self.index_b].v;
        let mut w_b = data.velocities[self.index_b].w;

        let q_a = Rot::new(a_a);
        let q_b = Rot::new(a_b);

        self.r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        self.r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);

        let m_a = self.inv_mass_a;
        let m_b = self.inv_mass_b;
        let i_a = self.inv_i_a;
        let i_b = self.inv_i_b;
        let (r_a, r_b) = (self.r_a, self.r_b);

        let mut k = Mat33::ZERO;
        k.ex.x = m_a + m_b + r_a.y * r_a.y * i_a + r_b.y * r_b.y * i_b;
        k.ey.x = -r_a.y * r_a.x * i_a - r_b.y * r_b.x * i_b;
        k.ez.x = -r_a.y * i_a - r_b.y * i_b;
        k.ex.y = k.ey.x;
        k.ey.y = m_a + m_b + r_a.x * r_a.x * i_a + r_b.x * r_b.x * i_b;
        k.ez.y = r_a.x * i_a + r_b.x * i_b;
        k.ex.z = k.ez.x;
        k.ey.z = k.ez.y;
        k.ez.z = i_a + i_b;

        if self.frequency_hz > 0.0 {
            self.mass = k.inverse22();

            let mut inv_m = i_a + i_b;
            let m = if inv_m > 0.0 { 1.0 / inv_m } else { 0.0 };

            let c = a_b - a_a - self.reference_angle;

            // Frequency.
            let omega = 2.0 * std::f32::consts::PI * self.frequency_hz;
            // Damping coefficient.
            let d = 2.0 * m * self.damping_ratio * omega;
            // Spring stiffness.
            let k_spring = m * omega * omega;

            // Soft-constraint coefficients.
            let h = data.step.dt;
            self.gamma = h * (d + h * k_spring);
            self.gamma = if self.gamma != 0.0 {
                1.0 / self.gamma
            } else {
                0.0
            };
            self.bias = c * h * k_spring * self.gamma;

            inv_m += self.gamma;
            self.mass.ez.z = if inv_m != 0.0 { 1.0 / inv_m } else { 0.0 };
        } else if k.ez.z == 0.0 {
            self.mass = k.inverse22();
            self.gamma = 0.0;
            self.bias = 0.0;
        } else {
            self.mass = k.sym_inverse33();
            self.gamma = 0.0;
            self.bias = 0.0;
        }

        if data.step.warm_starting {
            // Scale impulses to support a variable time step.
            self.impulse *= data.step.dt_ratio;

            let p = Vec2::new(self.impulse.x, self.impulse.y);

            v_a -= m_a * p;
            w_a -= i_a * (cross(self.r_a, p) + self.impulse.z);

            v_b += m_b * p;
            w_b += i_b * (cross(self.r_b, p) + self.impulse.z);
        } else {
            self.impulse = Vec3::ZERO;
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

        let m_a = self.inv_mass_a;
        let m_b = self.inv_mass_b;
        let i_a = self.inv_i_a;
        let i_b = self.inv_i_b;

        if self.frequency_hz > 0.0 {
            let cdot2 = w_b - w_a;

            let impulse2 = -self.mass.ez.z * (cdot2 + self.bias + self.gamma * self.impulse.z);
            self.impulse.z += impulse2;

            w_a -= i_a * impulse2;
            w_b += i_b * impulse2;

            let cdot1 = v_b + cross_sv(w_b, self.r_b) - v_a - cross_sv(w_a, self.r_a);

            let impulse1 = -self.mass.mul22(cdot1);
            self.impulse.x += impulse1.x;
            self.impulse.y += impulse1.y;

            let p = impulse1;

            v_a -= m_a * p;
            w_a -= i_a * cross(self.r_a, p);

            v_b += m_b * p;
            w_b += i_b * cross(self.r_b, p);
        } else {
            let cdot1 = v_b + cross_sv(w_b, self.r_b) - v_a - cross_sv(w_a, self.r_a);
            let cdot2 = w_b - w_a;
            let cdot = Vec3::new(cdot1.x, cdot1.y, cdot2);

            let impulse = -self.mass.mul_vec3(cdot);
            self.impulse += impulse;

            let p = Vec2::new(impulse.x, impulse.y);

            v_a -= m_a * p;
            w_a -= i_a * (cross(self.r_a, p) + impulse.z);

            v_b += m_b * p;
            w_b += i_b * (cross(self.r_b, p) + impulse.z);
        }

        data.velocities[self.index_a].v = v_a;
        data.velocities[self.index_a].w = w_a;
        data.velocities[self.index_b].v = v_b;
        data.velocities[self.index_b].w = w_b;
    }

    pub(crate) fn solve_position_constraints(&mut self, data: &mut SolverData<'_>) -> bool {
        let mut c_a = data.positions[self.index_a].c;
        let mut a_a = data.positions[self.index_a].a;
        let mut c_b = data.positions[self.index_b].c;
        let mut a_b = data.positions[self.index_b].a;

        let q_a = Rot::new(a_a);
        let q_b = Rot::new(a_b);

        let m_a = self.inv_mass_a;
        let m_b = self.inv_mass_b;
        let i_a = self.inv_i_a;
        let i_b = self.inv_i_b;

        let r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        let r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);

        let position_error;
        let angular_error;

        let mut k = Mat33::ZERO;
        k.ex.x = m_a + m_b + r_a.y * r_a.y * i_a + r_b.y * r_b.y * i_b;
        k.ey.x = -r_a.y * r_a.x * i_a - r_b.y * r_b.x * i_b;
        k.ez.x = -r_a.y * i_a - r_b.y * i_b;
        k.ex.y = k.ey.x;
        k.ey.y = m_a + m_b + r_a.x * r_a.x * i_a + r_b.x * r_b.x * i_b;
        k.ez.y = r_a.x * i_a + r_b.x * i_b;
        k.ex.z = k.ez.x;
        k.ey.z = k.ez.y;
        k.ez.z = i_a + i_b;

        if self.frequency_hz > 0.0 {
            let c1 = c_b + r_b - c_a - r_a;

            position_error = c1.length();
            angular_error = 0.0;

            let p = -k.solve22(c1);

            c_a -= m_a * p;
            a_a -= i_a * cross(r_a, p);

            c_b += m_b * p;
            a_b += i_b * cross(r_b, p);
        } else {
            let c1 = c_b + r_b - c_a - r_a;
            let c2 = a_b - a_a - self.reference_angle;

            position_error = c1.length();
            angular_error = abs(c2);

            let c = Vec3::new(c1.x, c1.y, c2);

            let impulse = if k.ez.z > 0.0 {
                -k.solve33(c)
            } else {
                let impulse2 = -k.solve22(c1);
                Vec3::new(impulse2.x, impulse2.y, 0.0)
            };

            let p = Vec2::new(impulse.x, impulse.y);

            c_a -= m_a * p;
            a_a -= i_a * (cross(r_a, p) + impulse.z);

            c_b += m_b * p;
            a_b += i_b * (cross(r_b, p) + impulse.z);
        }

        data.positions[self.index_a].c = c_a;
        data.positions[self.index_a].a = a_a;
        data.positions[self.index_b].c = c_b;
        data.positions[self.index_b].a = a_b;

        position_error <= LINEAR_SLOP && angular_error <= ANGULAR_SLOP
    }
}
