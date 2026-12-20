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

//! Revolute joint (Box2D `b2RevoluteJoint`): a shared anchor point with an
//! optional angle limit and motor.
//!
//! Point-to-point constraint: C = p2 − p1, J = [−I −r1_skew I r2_skew].
//! Motor constraint: Cdot = w2 − w1, K = invI1 + invI2.
//!
//! Rules: docs/specs/physics.md §3.7, §4.7 (as Box2D 2.3.1).

use super::{LimitState, SolverBody};
use crate::dynamics::time_step::SolverData;
use crate::math::{Mat22, Mat33, Rot, Vec2, Vec3, abs, clamp, cross, cross_sv};
use crate::settings::{ANGULAR_SLOP, LINEAR_SLOP, MAX_ANGULAR_CORRECTION};

/// Revolute joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevoluteJointDef {
    /// Anchor in body A's coordinates.
    pub local_anchor_a: Vec2,
    /// Anchor in body B's coordinates.
    pub local_anchor_b: Vec2,
    /// Body B angle minus body A angle in the reference state.
    pub reference_angle: f32,
    /// Enable the angle limit.
    pub enable_limit: bool,
    /// Lower angle limit (radians).
    pub lower_angle: f32,
    /// Upper angle limit (radians).
    pub upper_angle: f32,
    /// Enable the motor.
    pub enable_motor: bool,
    /// Target relative angular speed.
    pub motor_speed: f32,
    /// Largest motor torque.
    pub max_motor_torque: f32,
}

impl Default for RevoluteJointDef {
    fn default() -> Self {
        RevoluteJointDef {
            local_anchor_a: Vec2::ZERO,
            local_anchor_b: Vec2::ZERO,
            reference_angle: 0.0,
            enable_limit: false,
            lower_angle: 0.0,
            upper_angle: 0.0,
            enable_motor: false,
            motor_speed: 0.0,
            max_motor_torque: 0.0,
        }
    }
}

/// Revolute joint state.
#[derive(Clone, Debug)]
pub struct RevoluteJoint {
    pub(crate) local_anchor_a: Vec2,
    pub(crate) local_anchor_b: Vec2,
    pub(crate) reference_angle: f32,
    pub(crate) impulse: Vec3,
    pub(crate) motor_impulse: f32,
    pub(crate) enable_motor: bool,
    pub(crate) max_motor_torque: f32,
    pub(crate) motor_speed: f32,
    pub(crate) enable_limit: bool,
    pub(crate) lower_angle: f32,
    pub(crate) upper_angle: f32,

    // Solver temporaries.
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
    motor_mass: f32,
    pub(crate) limit_state: LimitState,
}

impl RevoluteJoint {
    pub(crate) fn new(def: &RevoluteJointDef) -> Self {
        RevoluteJoint {
            local_anchor_a: def.local_anchor_a,
            local_anchor_b: def.local_anchor_b,
            reference_angle: def.reference_angle,
            impulse: Vec3::ZERO,
            motor_impulse: 0.0,
            lower_angle: def.lower_angle,
            upper_angle: def.upper_angle,
            max_motor_torque: def.max_motor_torque,
            motor_speed: def.motor_speed,
            enable_limit: def.enable_limit,
            enable_motor: def.enable_motor,
            limit_state: LimitState::Inactive,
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

    /// Reference angle.
    pub fn reference_angle(&self) -> f32 {
        self.reference_angle
    }

    /// Is the motor enabled?
    pub fn is_motor_enabled(&self) -> bool {
        self.enable_motor
    }

    /// Motor speed.
    pub fn motor_speed(&self) -> f32 {
        self.motor_speed
    }

    /// Largest motor torque.
    pub fn max_motor_torque(&self) -> f32 {
        self.max_motor_torque
    }

    /// Motor torque applied in the last step.
    pub fn motor_torque(&self, inv_dt: f32) -> f32 {
        inv_dt * self.motor_impulse
    }

    /// Is the limit enabled?
    pub fn is_limit_enabled(&self) -> bool {
        self.enable_limit
    }

    /// Lower limit.
    pub fn lower_limit(&self) -> f32 {
        self.lower_angle
    }

    /// Upper limit.
    pub fn upper_limit(&self) -> f32 {
        self.upper_angle
    }

    /// Current limit state.
    pub fn limit_state(&self) -> LimitState {
        self.limit_state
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
        self.inv_mass_b = b.inv_mass;
        self.inv_i_a = a.inv_i;
        self.inv_i_b = b.inv_i;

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

        // J = [-I -r1_skew I r2_skew]
        //     [ 0       -1 0       1]
        let m_a = self.inv_mass_a;
        let m_b = self.inv_mass_b;
        let i_a = self.inv_i_a;
        let i_b = self.inv_i_b;

        let fixed_rotation = i_a + i_b == 0.0;

        let (r_a, r_b) = (self.r_a, self.r_b);
        self.mass.ex.x = m_a + m_b + r_a.y * r_a.y * i_a + r_b.y * r_b.y * i_b;
        self.mass.ey.x = -r_a.y * r_a.x * i_a - r_b.y * r_b.x * i_b;
        self.mass.ez.x = -r_a.y * i_a - r_b.y * i_b;
        self.mass.ex.y = self.mass.ey.x;
        self.mass.ey.y = m_a + m_b + r_a.x * r_a.x * i_a + r_b.x * r_b.x * i_b;
        self.mass.ez.y = r_a.x * i_a + r_b.x * i_b;
        self.mass.ex.z = self.mass.ez.x;
        self.mass.ey.z = self.mass.ez.y;
        self.mass.ez.z = i_a + i_b;

        self.motor_mass = i_a + i_b;
        if self.motor_mass > 0.0 {
            self.motor_mass = 1.0 / self.motor_mass;
        }

        if !self.enable_motor || fixed_rotation {
            self.motor_impulse = 0.0;
        }

        if self.enable_limit && !fixed_rotation {
            let joint_angle = a_b - a_a - self.reference_angle;
            if abs(self.upper_angle - self.lower_angle) < 2.0 * ANGULAR_SLOP {
                self.limit_state = LimitState::Equal;
            } else if joint_angle <= self.lower_angle {
                if self.limit_state != LimitState::AtLower {
                    self.impulse.z = 0.0;
                }
                self.limit_state = LimitState::AtLower;
            } else if joint_angle >= self.upper_angle {
                if self.limit_state != LimitState::AtUpper {
                    self.impulse.z = 0.0;
                }
                self.limit_state = LimitState::AtUpper;
            } else {
                self.limit_state = LimitState::Inactive;
                self.impulse.z = 0.0;
            }
        } else {
            self.limit_state = LimitState::Inactive;
        }

        if data.step.warm_starting {
            // Scale impulses to support a variable time step.
            self.impulse *= data.step.dt_ratio;
            self.motor_impulse *= data.step.dt_ratio;

            let p = Vec2::new(self.impulse.x, self.impulse.y);

            v_a -= m_a * p;
            w_a -= i_a * (cross(self.r_a, p) + self.motor_impulse + self.impulse.z);

            v_b += m_b * p;
            w_b += i_b * (cross(self.r_b, p) + self.motor_impulse + self.impulse.z);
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

        let fixed_rotation = i_a + i_b == 0.0;

        // Motor constraint.
        if self.enable_motor && self.limit_state != LimitState::Equal && !fixed_rotation {
            let cdot = w_b - w_a - self.motor_speed;
            let mut impulse = -self.motor_mass * cdot;
            let old_impulse = self.motor_impulse;
            let max_impulse = data.step.dt * self.max_motor_torque;
            self.motor_impulse = clamp(self.motor_impulse + impulse, -max_impulse, max_impulse);
            impulse = self.motor_impulse - old_impulse;

            w_a -= i_a * impulse;
            w_b += i_b * impulse;
        }

        // Limit constraint.
        if self.enable_limit && self.limit_state != LimitState::Inactive && !fixed_rotation {
            let cdot1 = v_b + cross_sv(w_b, self.r_b) - v_a - cross_sv(w_a, self.r_a);
            let cdot2 = w_b - w_a;
            let cdot = Vec3::new(cdot1.x, cdot1.y, cdot2);

            let mut impulse = -self.mass.solve33(cdot);

            match self.limit_state {
                LimitState::Equal => {
                    self.impulse += impulse;
                }
                LimitState::AtLower => {
                    let new_impulse = self.impulse.z + impulse.z;
                    if new_impulse < 0.0 {
                        let rhs =
                            -cdot1 + self.impulse.z * Vec2::new(self.mass.ez.x, self.mass.ez.y);
                        let reduced = self.mass.solve22(rhs);
                        impulse.x = reduced.x;
                        impulse.y = reduced.y;
                        impulse.z = -self.impulse.z;
                        self.impulse.x += reduced.x;
                        self.impulse.y += reduced.y;
                        self.impulse.z = 0.0;
                    } else {
                        self.impulse += impulse;
                    }
                }
                LimitState::AtUpper => {
                    let new_impulse = self.impulse.z + impulse.z;
                    if new_impulse > 0.0 {
                        let rhs =
                            -cdot1 + self.impulse.z * Vec2::new(self.mass.ez.x, self.mass.ez.y);
                        let reduced = self.mass.solve22(rhs);
                        impulse.x = reduced.x;
                        impulse.y = reduced.y;
                        impulse.z = -self.impulse.z;
                        self.impulse.x += reduced.x;
                        self.impulse.y += reduced.y;
                        self.impulse.z = 0.0;
                    } else {
                        self.impulse += impulse;
                    }
                }
                LimitState::Inactive => {}
            }

            let p = Vec2::new(impulse.x, impulse.y);

            v_a -= m_a * p;
            w_a -= i_a * (cross(self.r_a, p) + impulse.z);

            v_b += m_b * p;
            w_b += i_b * (cross(self.r_b, p) + impulse.z);
        } else {
            // Point-to-point constraint.
            let cdot = v_b + cross_sv(w_b, self.r_b) - v_a - cross_sv(w_a, self.r_a);
            let impulse = self.mass.solve22(-cdot);

            self.impulse.x += impulse.x;
            self.impulse.y += impulse.y;

            v_a -= m_a * impulse;
            w_a -= i_a * cross(self.r_a, impulse);

            v_b += m_b * impulse;
            w_b += i_b * cross(self.r_b, impulse);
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

        let mut angular_error = 0.0f32;

        let fixed_rotation = self.inv_i_a + self.inv_i_b == 0.0;

        // Angular limit constraint.
        if self.enable_limit && self.limit_state != LimitState::Inactive && !fixed_rotation {
            let angle = a_b - a_a - self.reference_angle;
            let mut limit_impulse = 0.0f32;

            match self.limit_state {
                LimitState::Equal => {
                    // Prevent large angular corrections.
                    let c = clamp(
                        angle - self.lower_angle,
                        -MAX_ANGULAR_CORRECTION,
                        MAX_ANGULAR_CORRECTION,
                    );
                    limit_impulse = -self.motor_mass * c;
                    angular_error = abs(c);
                }
                LimitState::AtLower => {
                    let mut c = angle - self.lower_angle;
                    angular_error = -c;
                    // Prevent large angular corrections and allow some slop.
                    c = clamp(c + ANGULAR_SLOP, -MAX_ANGULAR_CORRECTION, 0.0);
                    limit_impulse = -self.motor_mass * c;
                }
                LimitState::AtUpper => {
                    let mut c = angle - self.upper_angle;
                    angular_error = c;
                    // Prevent large angular corrections and allow some slop.
                    c = clamp(c - ANGULAR_SLOP, 0.0, MAX_ANGULAR_CORRECTION);
                    limit_impulse = -self.motor_mass * c;
                }
                LimitState::Inactive => {}
            }

            a_a -= self.inv_i_a * limit_impulse;
            a_b += self.inv_i_b * limit_impulse;
        }

        // Point-to-point constraint.
        let position_error;
        {
            let q_a = Rot::new(a_a);
            let q_b = Rot::new(a_b);
            let r_a = q_a.mul_vec(self.local_anchor_a - self.local_center_a);
            let r_b = q_b.mul_vec(self.local_anchor_b - self.local_center_b);

            let c = c_b + r_b - c_a - r_a;
            position_error = c.length();

            let m_a = self.inv_mass_a;
            let m_b = self.inv_mass_b;
            let i_a = self.inv_i_a;
            let i_b = self.inv_i_b;

            let mut k = Mat22::ZERO;
            k.ex.x = m_a + m_b + i_a * r_a.y * r_a.y + i_b * r_b.y * r_b.y;
            k.ex.y = -i_a * r_a.x * r_a.y - i_b * r_b.x * r_b.y;
            k.ey.x = k.ex.y;
            k.ey.y = m_a + m_b + i_a * r_a.x * r_a.x + i_b * r_b.x * r_b.x;

            let impulse = -k.solve(c);

            c_a -= m_a * impulse;
            a_a -= i_a * cross(r_a, impulse);

            c_b += m_b * impulse;
            a_b += i_b * cross(r_b, impulse);
        }

        data.positions[self.index_a].c = c_a;
        data.positions[self.index_a].a = a_a;
        data.positions[self.index_b].c = c_b;
        data.positions[self.index_b].a = a_b;

        position_error <= LINEAR_SLOP && angular_error <= ANGULAR_SLOP
    }
}
