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

//! Prismatic joint (Box2D `b2PrismaticJoint`, 2.3 family): relative
//! translation along an axis fixed in body A, no relative rotation, with an
//! optional translation limit and motor.
//!
//! Rules: docs/specs/physics.md §3.8 (stick joints), §4.7 (UNVERIFIED in
//! detail against the original; Box2D 2.3.1 is ported as is).

use super::{LimitState, SolverBody};
use crate::dynamics::time_step::SolverData;
use crate::math::{Mat22, Mat33, Rot, Vec2, Vec3, abs, clamp, cross, cross_sv, dot, max, min};
use crate::settings::{ANGULAR_SLOP, LINEAR_SLOP, MAX_LINEAR_CORRECTION};

/// Prismatic joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrismaticJointDef {
    /// Anchor in body A's coordinates.
    pub local_anchor_a: Vec2,
    /// Anchor in body B's coordinates.
    pub local_anchor_b: Vec2,
    /// Translation axis in body A's coordinates (normalised on creation).
    pub local_axis_a: Vec2,
    /// Body B angle minus body A angle in the reference state.
    pub reference_angle: f32,
    /// Enable the translation limit.
    pub enable_limit: bool,
    /// Lower translation limit.
    pub lower_translation: f32,
    /// Upper translation limit.
    pub upper_translation: f32,
    /// Enable the motor.
    pub enable_motor: bool,
    /// Largest motor force.
    pub max_motor_force: f32,
    /// Target translation speed.
    pub motor_speed: f32,
}

impl Default for PrismaticJointDef {
    fn default() -> Self {
        PrismaticJointDef {
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::ZERO,
            local_axis_a: Vec2::new(1.0, 0.0),
            reference_angle: 0.0,
            enable_limit: false,
            lower_translation: 0.0,
            upper_translation: 0.0,
            enable_motor: false,
            max_motor_force: 0.0,
            motor_speed: 0.0,
        }
    }
}

/// Prismatic joint state.
#[derive(Clone, Debug)]
pub struct PrismaticJoint {
    pub(crate) local_anchor_a: Vec2,
    pub(crate) local_anchor_b: Vec2,
    pub(crate) local_x_axis_a: Vec2,
    pub(crate) local_y_axis_a: Vec2,
    pub(crate) reference_angle: f32,
    pub(crate) impulse: Vec3,
    pub(crate) motor_impulse: f32,
    pub(crate) lower_translation: f32,
    pub(crate) upper_translation: f32,
    pub(crate) max_motor_force: f32,
    pub(crate) motor_speed: f32,
    pub(crate) enable_limit: bool,
    pub(crate) enable_motor: bool,
    pub(crate) limit_state: LimitState,

    index_a: usize,
    index_b: usize,
    local_center_a: Vec2,
    local_center_b: Vec2,
    inv_mass_a: f32,
    inv_mass_b: f32,
    inv_i_a: f32,
    inv_i_b: f32,
    axis: Vec2,
    perp: Vec2,
    s1: f32,
    s2: f32,
    a1: f32,
    a2: f32,
    k: Mat33,
    motor_mass: f32,
}

impl PrismaticJoint {
    pub(crate) fn new(def: &PrismaticJointDef) -> Self {
        let mut local_x_axis_a = def.local_axis_a;
        local_x_axis_a.normalize();
        PrismaticJoint {
            local_anchor_a: def.local_anchor_a,
            local_anchor_b: def.local_anchor_b,
            local_x_axis_a,
            local_y_axis_a: cross_sv(1.0, local_x_axis_a),
            reference_angle: def.reference_angle,
            impulse: Vec3::ZERO,
            motor_impulse: 0.0,
            lower_translation: def.lower_translation,
            upper_translation: def.upper_translation,
            max_motor_force: def.max_motor_force,
            motor_speed: def.motor_speed,
            enable_limit: def.enable_limit,
            enable_motor: def.enable_motor,
            limit_state: LimitState::Inactive,
            index_a: 0,
            index_b: 0,
            local_center_a: Vec2::ZERO,
            local_center_b: Vec2::ZERO,
            inv_mass_a: 0.0,
            inv_mass_b: 0.0,
            inv_i_a: 0.0,
            inv_i_b: 0.0,
            axis: Vec2::ZERO,
            perp: Vec2::ZERO,
            s1: 0.0,
            s2: 0.0,
            a1: 0.0,
            a2: 0.0,
            k: Mat33::ZERO,
            motor_mass: 0.0,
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

    /// Normalised axis in body A's coordinates.
    pub fn local_axis_a(&self) -> Vec2 {
        self.local_x_axis_a
    }

    /// Is the limit enabled?
    pub fn is_limit_enabled(&self) -> bool {
        self.enable_limit
    }

    /// Lower limit.
    pub fn lower_limit(&self) -> f32 {
        self.lower_translation
    }

    /// Upper limit.
    pub fn upper_limit(&self) -> f32 {
        self.upper_translation
    }

    /// Is the motor enabled?
    pub fn is_motor_enabled(&self) -> bool {
        self.enable_motor
    }

    /// Motor speed.
    pub fn motor_speed(&self) -> f32 {
        self.motor_speed
    }

    /// Largest motor force.
    pub fn max_motor_force(&self) -> f32 {
        self.max_motor_force
    }

    /// Motor force applied in the last step.
    pub fn motor_force(&self, inv_dt: f32) -> f32 {
        inv_dt * self.motor_impulse
    }

    pub(crate) fn reaction_force(&self, inv_dt: f32) -> Vec2 {
        inv_dt * (self.impulse.x * self.perp + (self.motor_impulse + self.impulse.z) * self.axis)
    }

    pub(crate) fn reaction_torque(&self, inv_dt: f32) -> f32 {
        inv_dt * self.impulse.y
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

        // Effective masses.
        let r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        let r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);
        let d = (c_b - c_a) + r_b - r_a;

        let m_a = self.inv_mass_a;
        let m_b = self.inv_mass_b;
        let i_a = self.inv_i_a;
        let i_b = self.inv_i_b;

        // Motor Jacobian and effective mass.
        {
            self.axis = q_a.mul_vec(self.local_x_axis_a);
            self.a1 = cross(d + r_a, self.axis);
            self.a2 = cross(r_b, self.axis);

            self.motor_mass = m_a + m_b + i_a * self.a1 * self.a1 + i_b * self.a2 * self.a2;
            if self.motor_mass > 0.0 {
                self.motor_mass = 1.0 / self.motor_mass;
            }
        }

        // Prismatic constraint.
        {
            self.perp = q_a.mul_vec(self.local_y_axis_a);

            self.s1 = cross(d + r_a, self.perp);
            self.s2 = cross(r_b, self.perp);

            let k11 = m_a + m_b + i_a * self.s1 * self.s1 + i_b * self.s2 * self.s2;
            let k12 = i_a * self.s1 + i_b * self.s2;
            let k13 = i_a * self.s1 * self.a1 + i_b * self.s2 * self.a2;
            let mut k22 = i_a + i_b;
            if k22 == 0.0 {
                // For bodies with fixed rotation.
                k22 = 1.0;
            }
            let k23 = i_a * self.a1 + i_b * self.a2;
            let k33 = m_a + m_b + i_a * self.a1 * self.a1 + i_b * self.a2 * self.a2;

            self.k.ex = Vec3::new(k11, k12, k13);
            self.k.ey = Vec3::new(k12, k22, k23);
            self.k.ez = Vec3::new(k13, k23, k33);
        }

        // Motor and limit terms.
        if self.enable_limit {
            let joint_translation = dot(self.axis, d);
            if abs(self.upper_translation - self.lower_translation) < 2.0 * LINEAR_SLOP {
                self.limit_state = LimitState::Equal;
            } else if joint_translation <= self.lower_translation {
                if self.limit_state != LimitState::AtLower {
                    self.limit_state = LimitState::AtLower;
                    self.impulse.z = 0.0;
                }
            } else if joint_translation >= self.upper_translation {
                if self.limit_state != LimitState::AtUpper {
                    self.limit_state = LimitState::AtUpper;
                    self.impulse.z = 0.0;
                }
            } else {
                self.limit_state = LimitState::Inactive;
                self.impulse.z = 0.0;
            }
        } else {
            self.limit_state = LimitState::Inactive;
            self.impulse.z = 0.0;
        }

        if !self.enable_motor {
            self.motor_impulse = 0.0;
        }

        if data.step.warm_starting {
            // Account for a variable time step.
            self.impulse *= data.step.dt_ratio;
            self.motor_impulse *= data.step.dt_ratio;

            let p = self.impulse.x * self.perp + (self.motor_impulse + self.impulse.z) * self.axis;
            let l_a = self.impulse.x * self.s1
                + self.impulse.y
                + (self.motor_impulse + self.impulse.z) * self.a1;
            let l_b = self.impulse.x * self.s2
                + self.impulse.y
                + (self.motor_impulse + self.impulse.z) * self.a2;

            v_a -= m_a * p;
            w_a -= i_a * l_a;

            v_b += m_b * p;
            w_b += i_b * l_b;
        } else {
            self.impulse = Vec3::ZERO;
            self.motor_impulse = 0.0;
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

        // Linear motor constraint.
        if self.enable_motor && self.limit_state != LimitState::Equal {
            let cdot = dot(self.axis, v_b - v_a) + self.a2 * w_b - self.a1 * w_a;
            let mut impulse = self.motor_mass * (self.motor_speed - cdot);
            let old_impulse = self.motor_impulse;
            let max_impulse = data.step.dt * self.max_motor_force;
            self.motor_impulse = clamp(self.motor_impulse + impulse, -max_impulse, max_impulse);
            impulse = self.motor_impulse - old_impulse;

            let p = impulse * self.axis;
            let l_a = impulse * self.a1;
            let l_b = impulse * self.a2;

            v_a -= m_a * p;
            w_a -= i_a * l_a;

            v_b += m_b * p;
            w_b += i_b * l_b;
        }

        let cdot1 = Vec2::new(
            dot(self.perp, v_b - v_a) + self.s2 * w_b - self.s1 * w_a,
            w_b - w_a,
        );

        if self.enable_limit && self.limit_state != LimitState::Inactive {
            // Prismatic and limit constraint in block form.
            let cdot2 = dot(self.axis, v_b - v_a) + self.a2 * w_b - self.a1 * w_a;
            let cdot = Vec3::new(cdot1.x, cdot1.y, cdot2);

            let f1 = self.impulse;
            let df = self.k.solve33(-cdot);
            self.impulse += df;

            if self.limit_state == LimitState::AtLower {
                self.impulse.z = max(self.impulse.z, 0.0);
            } else if self.limit_state == LimitState::AtUpper {
                self.impulse.z = min(self.impulse.z, 0.0);
            }

            // f2(1:2) = invK(1:2,1:2) * (-Cdot(1:2) - K(1:2,3) * (f2(3) - f1(3))) + f1(1:2)
            let b = -cdot1 - (self.impulse.z - f1.z) * Vec2::new(self.k.ez.x, self.k.ez.y);
            let f2r = self.k.solve22(b) + Vec2::new(f1.x, f1.y);
            self.impulse.x = f2r.x;
            self.impulse.y = f2r.y;

            let df = self.impulse - f1;

            let p = df.x * self.perp + df.z * self.axis;
            let l_a = df.x * self.s1 + df.y + df.z * self.a1;
            let l_b = df.x * self.s2 + df.y + df.z * self.a2;

            v_a -= m_a * p;
            w_a -= i_a * l_a;

            v_b += m_b * p;
            w_b += i_b * l_b;
        } else {
            // Limit inactive: only the prismatic constraint in block form.
            let df = self.k.solve22(-cdot1);
            self.impulse.x += df.x;
            self.impulse.y += df.y;

            let p = df.x * self.perp;
            let l_a = df.x * self.s1 + df.y;
            let l_b = df.x * self.s2 + df.y;

            v_a -= m_a * p;
            w_a -= i_a * l_a;

            v_b += m_b * p;
            w_b += i_b * l_b;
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

        // Fresh Jacobians.
        let r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
        let r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);
        let d = c_b + r_b - c_a - r_a;

        let axis = q_a.mul_vec(self.local_x_axis_a);
        let a1 = cross(d + r_a, axis);
        let a2 = cross(r_b, axis);
        let perp = q_a.mul_vec(self.local_y_axis_a);

        let s1 = cross(d + r_a, perp);
        let s2 = cross(r_b, perp);

        let c1 = Vec2::new(dot(perp, d), a_b - a_a - self.reference_angle);

        let mut linear_error = abs(c1.x);
        let angular_error = abs(c1.y);

        let mut active = false;
        let mut c2 = 0.0f32;
        if self.enable_limit {
            let translation = dot(axis, d);
            if abs(self.upper_translation - self.lower_translation) < 2.0 * LINEAR_SLOP {
                // Prevent large angular corrections.
                c2 = clamp(translation, -MAX_LINEAR_CORRECTION, MAX_LINEAR_CORRECTION);
                linear_error = max(linear_error, abs(translation));
                active = true;
            } else if translation <= self.lower_translation {
                // Prevent large linear corrections and allow some slop.
                c2 = clamp(
                    translation - self.lower_translation + LINEAR_SLOP,
                    -MAX_LINEAR_CORRECTION,
                    0.0,
                );
                linear_error = max(linear_error, self.lower_translation - translation);
                active = true;
            } else if translation >= self.upper_translation {
                // Prevent large linear corrections and allow some slop.
                c2 = clamp(
                    translation - self.upper_translation - LINEAR_SLOP,
                    0.0,
                    MAX_LINEAR_CORRECTION,
                );
                linear_error = max(linear_error, translation - self.upper_translation);
                active = true;
            }
        }

        let impulse = if active {
            let k11 = m_a + m_b + i_a * s1 * s1 + i_b * s2 * s2;
            let k12 = i_a * s1 + i_b * s2;
            let k13 = i_a * s1 * a1 + i_b * s2 * a2;
            let mut k22 = i_a + i_b;
            if k22 == 0.0 {
                // For fixed rotation.
                k22 = 1.0;
            }
            let k23 = i_a * a1 + i_b * a2;
            let k33 = m_a + m_b + i_a * a1 * a1 + i_b * a2 * a2;

            let k = Mat33 {
                ex: Vec3::new(k11, k12, k13),
                ey: Vec3::new(k12, k22, k23),
                ez: Vec3::new(k13, k23, k33),
            };

            let c = Vec3::new(c1.x, c1.y, c2);
            k.solve33(-c)
        } else {
            let k11 = m_a + m_b + i_a * s1 * s1 + i_b * s2 * s2;
            let k12 = i_a * s1 + i_b * s2;
            let mut k22 = i_a + i_b;
            if k22 == 0.0 {
                k22 = 1.0;
            }

            let k = Mat22::from_columns(Vec2::new(k11, k12), Vec2::new(k12, k22));

            let impulse1 = k.solve(-c1);
            Vec3::new(impulse1.x, impulse1.y, 0.0)
        };

        let p = impulse.x * perp + impulse.z * axis;
        let l_a = impulse.x * s1 + impulse.y + impulse.z * a1;
        let l_b = impulse.x * s2 + impulse.y + impulse.z * a2;

        c_a -= m_a * p;
        a_a -= i_a * l_a;
        c_b += m_b * p;
        a_b += i_b * l_b;

        data.positions[self.index_a].c = c_a;
        data.positions[self.index_a].a = a_a;
        data.positions[self.index_b].c = c_b;
        data.positions[self.index_b].a = a_b;

        linear_error <= LINEAR_SLOP && angular_error <= ANGULAR_SLOP
    }
}
