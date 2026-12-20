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

//! Rope joint (Box2D `b2RopeJoint`): an upper limit on the distance between
//! two anchors. The game does not use it (physics.md §3.9).
//!
//! C = norm(pB − pA) − L, with a predictive velocity constraint below the limit.

use super::{LimitState, SolverBody};
use crate::dynamics::time_step::SolverData;
use crate::math::{Rot, Vec2, clamp, cross, cross_sv, dot, min};
use crate::settings::{LINEAR_SLOP, MAX_LINEAR_CORRECTION};

/// Rope joint settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RopeJointDef {
    /// Anchor in body A's coordinates.
    pub local_anchor_a: Vec2,
    /// Anchor in body B's coordinates.
    pub local_anchor_b: Vec2,
    /// Largest distance between the anchors.
    pub max_length: f32,
}

impl Default for RopeJointDef {
    fn default() -> Self {
        RopeJointDef {
            local_anchor_a: Vec2::new(-1.0, 0.0),
            local_anchor_b: Vec2::new(1.0, 0.0),
            max_length: 0.0,
        }
    }
}

/// Rope joint state.
#[derive(Clone, Debug)]
pub struct RopeJoint {
    pub(crate) local_anchor_a: Vec2,
    pub(crate) local_anchor_b: Vec2,
    pub(crate) max_length: f32,
    pub(crate) length: f32,
    pub(crate) impulse: f32,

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
    pub(crate) state: LimitState,
}

impl RopeJoint {
    pub(crate) fn new(def: &RopeJointDef) -> Self {
        RopeJoint {
            local_anchor_a: def.local_anchor_a,
            local_anchor_b: def.local_anchor_b,
            max_length: def.max_length,
            mass: 0.0,
            impulse: 0.0,
            state: LimitState::Inactive,
            length: 0.0,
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
        }
    }

    /// Largest length.
    pub fn max_length(&self) -> f32 {
        self.max_length
    }

    /// Limit state.
    pub fn limit_state(&self) -> LimitState {
        self.state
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

        self.length = self.u.length();

        let c = self.length - self.max_length;
        self.state = if c > 0.0 {
            LimitState::AtUpper
        } else {
            LimitState::Inactive
        };

        if self.length > LINEAR_SLOP {
            self.u *= 1.0 / self.length;
        } else {
            self.u = Vec2::ZERO;
            self.mass = 0.0;
            self.impulse = 0.0;
            return;
        }

        // Effective mass.
        let cr_a = cross(self.r_a, self.u);
        let cr_b = cross(self.r_b, self.u);
        let inv_mass = self.inv_mass_a
            + self.inv_i_a * cr_a * cr_a
            + self.inv_mass_b
            + self.inv_i_b * cr_b * cr_b;

        self.mass = if inv_mass != 0.0 { 1.0 / inv_mass } else { 0.0 };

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
        let c = self.length - self.max_length;
        let mut cdot = dot(self.u, vp_b - vp_a);

        // Predictive constraint.
        if c < 0.0 {
            cdot += data.step.inv_dt * c;
        }

        let mut impulse = -self.mass * cdot;
        let old_impulse = self.impulse;
        self.impulse = min(0.0, self.impulse + impulse);
        impulse = self.impulse - old_impulse;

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
        let mut c = length - self.max_length;

        c = clamp(c, 0.0, MAX_LINEAR_CORRECTION);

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

        length - self.max_length < LINEAR_SLOP
    }
}
