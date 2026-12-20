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

//! Contact constraint solver (Box2D `b2ContactSolver`): velocity constraints
//! with warm starting and the two-point block solver, and the position
//! correction.
//!
//! Rules: docs/specs/physics.md §4.4 D18 (as Box2D 2.3.1) and D19 (circle
//! normal normalised only when not exactly zero).

use super::arena::{Arena, BodyHandle, ContactHandle, FixtureHandle};
use super::body::Body;
use super::contact::Contact;
use super::fixture::Fixture;
use super::time_step::{Position, TimeStep, Velocity};
use crate::collision::{Manifold, ManifoldType, WorldManifold};
use crate::math::{Mat22, Rot, Transform, Vec2, clamp, cross, cross_sv, cross_vs, dot, max, min};
use crate::settings::{
    BAUMGARTE, LINEAR_SLOP, MAX_LINEAR_CORRECTION, MAX_MANIFOLD_POINTS, VELOCITY_THRESHOLD,
};

#[derive(Clone, Copy, Debug, Default)]
struct VelocityConstraintPoint {
    r_a: Vec2,
    r_b: Vec2,
    normal_impulse: f32,
    tangent_impulse: f32,
    normal_mass: f32,
    tangent_mass: f32,
    velocity_bias: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ContactVelocityConstraint {
    points: [VelocityConstraintPoint; MAX_MANIFOLD_POINTS],
    normal: Vec2,
    normal_mass: Mat22,
    k: Mat22,
    index_a: usize,
    index_b: usize,
    inv_mass_a: f32,
    inv_mass_b: f32,
    inv_i_a: f32,
    inv_i_b: f32,
    friction: f32,
    restitution: f32,
    tangent_speed: f32,
    point_count: usize,
}

impl ContactVelocityConstraint {
    /// Normal and tangent impulses of the solved points (for post-solve reports).
    pub(crate) fn impulses(&self) -> ContactImpulse {
        let mut out = ContactImpulse {
            count: self.point_count,
            ..ContactImpulse::default()
        };
        for j in 0..self.point_count {
            out.normal_impulses[j] = self.points[j].normal_impulse;
            out.tangent_impulses[j] = self.points[j].tangent_impulse;
        }
        out
    }
}

/// Impulses applied by the solver to one contact in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactImpulse {
    /// Normal impulse per point.
    pub normal_impulses: [f32; MAX_MANIFOLD_POINTS],
    /// Tangent impulse per point.
    pub tangent_impulses: [f32; MAX_MANIFOLD_POINTS],
    /// Number of valid points.
    pub count: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct ContactPositionConstraint {
    local_points: [Vec2; MAX_MANIFOLD_POINTS],
    local_normal: Vec2,
    local_point: Vec2,
    index_a: usize,
    index_b: usize,
    inv_mass_a: f32,
    inv_mass_b: f32,
    local_center_a: Vec2,
    local_center_b: Vec2,
    inv_i_a: f32,
    inv_i_b: f32,
    kind: ManifoldType,
    radius_a: f32,
    radius_b: f32,
    point_count: usize,
}

pub(crate) struct ContactSolver {
    pub(crate) velocity_constraints: Vec<ContactVelocityConstraint>,
    position_constraints: Vec<ContactPositionConstraint>,
}

impl ContactSolver {
    /// Sets up the position-independent parts of the constraints.
    pub(crate) fn new(
        step: TimeStep,
        island_contacts: &[ContactHandle],
        contacts: &Arena<Contact, ContactHandle>,
        fixtures: &Arena<Fixture, FixtureHandle>,
        bodies: &Arena<Body, BodyHandle>,
    ) -> ContactSolver {
        let mut velocity_constraints = Vec::with_capacity(island_contacts.len());
        let mut position_constraints = Vec::with_capacity(island_contacts.len());
        for &ch in island_contacts {
            let contact = &contacts[ch];
            let radius_a = fixtures[contact.fixture_a].shape.radius();
            let radius_b = fixtures[contact.fixture_b].shape.radius();
            let body_a = &bodies[contact.body_a];
            let body_b = &bodies[contact.body_b];
            let manifold = &contact.manifold;
            let point_count = manifold.point_count;

            let mut vc = ContactVelocityConstraint {
                friction: contact.friction,
                restitution: contact.restitution,
                tangent_speed: contact.tangent_speed,
                index_a: body_a.island_index,
                index_b: body_b.island_index,
                inv_mass_a: body_a.inv_mass,
                inv_mass_b: body_b.inv_mass,
                inv_i_a: body_a.inv_i,
                inv_i_b: body_b.inv_i,
                point_count,
                k: Mat22::ZERO,
                normal_mass: Mat22::ZERO,
                ..ContactVelocityConstraint::default()
            };

            let mut pc = ContactPositionConstraint {
                index_a: body_a.island_index,
                index_b: body_b.island_index,
                inv_mass_a: body_a.inv_mass,
                inv_mass_b: body_b.inv_mass,
                local_center_a: body_a.sweep.local_center,
                local_center_b: body_b.sweep.local_center,
                inv_i_a: body_a.inv_i,
                inv_i_b: body_b.inv_i,
                local_normal: manifold.local_normal,
                local_point: manifold.local_point,
                point_count,
                radius_a,
                radius_b,
                kind: manifold.kind,
                ..ContactPositionConstraint::default()
            };

            for j in 0..point_count {
                let cp = &manifold.points[j];
                let vcp = &mut vc.points[j];
                if step.warm_starting {
                    vcp.normal_impulse = step.dt_ratio * cp.normal_impulse;
                    vcp.tangent_impulse = step.dt_ratio * cp.tangent_impulse;
                } else {
                    vcp.normal_impulse = 0.0;
                    vcp.tangent_impulse = 0.0;
                }
                pc.local_points[j] = cp.local_point;
            }

            velocity_constraints.push(vc);
            position_constraints.push(pc);
        }
        ContactSolver {
            velocity_constraints,
            position_constraints,
        }
    }

    /// Sets up the position-dependent parts of the velocity constraints.
    pub(crate) fn initialize_velocity_constraints(
        &mut self,
        island_contacts: &[ContactHandle],
        contacts: &Arena<Contact, ContactHandle>,
        positions: &[Position],
        velocities: &[Velocity],
    ) {
        for (i, vc) in self.velocity_constraints.iter_mut().enumerate() {
            let pc = &self.position_constraints[i];
            let manifold: &Manifold = &contacts[island_contacts[i]].manifold;

            let radius_a = pc.radius_a;
            let radius_b = pc.radius_b;

            let index_a = vc.index_a;
            let index_b = vc.index_b;

            let m_a = vc.inv_mass_a;
            let m_b = vc.inv_mass_b;
            let i_a = vc.inv_i_a;
            let i_b = vc.inv_i_b;
            let local_center_a = pc.local_center_a;
            let local_center_b = pc.local_center_b;

            let c_a = positions[index_a].c;
            let a_a = positions[index_a].a;
            let v_a = velocities[index_a].v;
            let w_a = velocities[index_a].w;

            let c_b = positions[index_b].c;
            let a_b = positions[index_b].a;
            let v_b = velocities[index_b].v;
            let w_b = velocities[index_b].w;

            let q_a = Rot::new(a_a);
            let q_b = Rot::new(a_b);
            let xf_a = Transform::new(c_a - q_a.mul_vec(local_center_a), q_a);
            let xf_b = Transform::new(c_b - q_b.mul_vec(local_center_b), q_b);

            let world_manifold = WorldManifold::new(manifold, &xf_a, radius_a, &xf_b, radius_b);

            vc.normal = world_manifold.normal;

            let point_count = vc.point_count;
            for j in 0..point_count {
                let vcp = &mut vc.points[j];

                vcp.r_a = world_manifold.points[j] - c_a;
                vcp.r_b = world_manifold.points[j] - c_b;

                let rn_a = cross(vcp.r_a, vc.normal);
                let rn_b = cross(vcp.r_b, vc.normal);

                let k_normal = m_a + m_b + i_a * rn_a * rn_a + i_b * rn_b * rn_b;
                vcp.normal_mass = if k_normal > 0.0 { 1.0 / k_normal } else { 0.0 };

                let tangent = cross_vs(vc.normal, 1.0);

                let rt_a = cross(vcp.r_a, tangent);
                let rt_b = cross(vcp.r_b, tangent);

                let k_tangent = m_a + m_b + i_a * rt_a * rt_a + i_b * rt_b * rt_b;
                vcp.tangent_mass = if k_tangent > 0.0 {
                    1.0 / k_tangent
                } else {
                    0.0
                };

                // Velocity bias for restitution.
                vcp.velocity_bias = 0.0;
                let v_rel = dot(
                    vc.normal,
                    v_b + cross_sv(w_b, vcp.r_b) - v_a - cross_sv(w_a, vcp.r_a),
                );
                if v_rel < -VELOCITY_THRESHOLD {
                    vcp.velocity_bias = -vc.restitution * v_rel;
                }
            }

            // With two points, prepare the block solver.
            if vc.point_count == 2 {
                let vcp1 = vc.points[0];
                let vcp2 = vc.points[1];

                let rn1_a = cross(vcp1.r_a, vc.normal);
                let rn1_b = cross(vcp1.r_b, vc.normal);
                let rn2_a = cross(vcp2.r_a, vc.normal);
                let rn2_b = cross(vcp2.r_b, vc.normal);

                let k11 = m_a + m_b + i_a * rn1_a * rn1_a + i_b * rn1_b * rn1_b;
                let k22 = m_a + m_b + i_a * rn2_a * rn2_a + i_b * rn2_b * rn2_b;
                let k12 = m_a + m_b + i_a * rn1_a * rn2_a + i_b * rn1_b * rn2_b;

                // Ensure a reasonable condition number.
                let k_max_condition_number = 1000.0f32;
                if k11 * k11 < k_max_condition_number * (k11 * k22 - k12 * k12) {
                    // K is safe to invert.
                    vc.k = Mat22::from_columns(Vec2::new(k11, k12), Vec2::new(k12, k22));
                    vc.normal_mass = vc.k.inverse();
                } else {
                    // The constraints are redundant, just use one.
                    vc.point_count = 1;
                }
            }
        }
    }

    pub(crate) fn warm_start(&self, velocities: &mut [Velocity]) {
        for vc in &self.velocity_constraints {
            let index_a = vc.index_a;
            let index_b = vc.index_b;
            let m_a = vc.inv_mass_a;
            let i_a = vc.inv_i_a;
            let m_b = vc.inv_mass_b;
            let i_b = vc.inv_i_b;
            let point_count = vc.point_count;

            let mut v_a = velocities[index_a].v;
            let mut w_a = velocities[index_a].w;
            let mut v_b = velocities[index_b].v;
            let mut w_b = velocities[index_b].w;

            let normal = vc.normal;
            let tangent = cross_vs(normal, 1.0);

            for vcp in &vc.points[..point_count] {
                let p = vcp.normal_impulse * normal + vcp.tangent_impulse * tangent;
                w_a -= i_a * cross(vcp.r_a, p);
                v_a -= m_a * p;
                w_b += i_b * cross(vcp.r_b, p);
                v_b += m_b * p;
            }

            velocities[index_a].v = v_a;
            velocities[index_a].w = w_a;
            velocities[index_b].v = v_b;
            velocities[index_b].w = w_b;
        }
    }

    pub(crate) fn solve_velocity_constraints(&mut self, velocities: &mut [Velocity]) {
        for vc in &mut self.velocity_constraints {
            let index_a = vc.index_a;
            let index_b = vc.index_b;
            let m_a = vc.inv_mass_a;
            let i_a = vc.inv_i_a;
            let m_b = vc.inv_mass_b;
            let i_b = vc.inv_i_b;
            let point_count = vc.point_count;

            let mut v_a = velocities[index_a].v;
            let mut w_a = velocities[index_a].w;
            let mut v_b = velocities[index_b].v;
            let mut w_b = velocities[index_b].w;

            let normal = vc.normal;
            let tangent = cross_vs(normal, 1.0);
            let friction = vc.friction;

            // Tangent constraints first: non-penetration matters more than friction.
            for vcp in &mut vc.points[..point_count] {
                // Relative velocity at the contact.
                let dv = v_b + cross_sv(w_b, vcp.r_b) - v_a - cross_sv(w_a, vcp.r_a);

                // Tangent force.
                let vt = dot(dv, tangent) - vc.tangent_speed;
                let mut lambda = vcp.tangent_mass * (-vt);

                // Clamp the accumulated force.
                let max_friction = friction * vcp.normal_impulse;
                let new_impulse = clamp(vcp.tangent_impulse + lambda, -max_friction, max_friction);
                lambda = new_impulse - vcp.tangent_impulse;
                vcp.tangent_impulse = new_impulse;

                // Apply the contact impulse.
                let p = lambda * tangent;

                v_a -= m_a * p;
                w_a -= i_a * cross(vcp.r_a, p);

                v_b += m_b * p;
                w_b += i_b * cross(vcp.r_b, p);
            }

            // Normal constraints.
            if point_count == 1 {
                for vcp in &mut vc.points[..point_count] {
                    let dv = v_b + cross_sv(w_b, vcp.r_b) - v_a - cross_sv(w_a, vcp.r_a);

                    // Normal impulse.
                    let vn = dot(dv, normal);
                    let mut lambda = -vcp.normal_mass * (vn - vcp.velocity_bias);

                    // Clamp the accumulated impulse.
                    let new_impulse = max(vcp.normal_impulse + lambda, 0.0);
                    lambda = new_impulse - vcp.normal_impulse;
                    vcp.normal_impulse = new_impulse;

                    let p = lambda * normal;
                    v_a -= m_a * p;
                    w_a -= i_a * cross(vcp.r_a, p);

                    v_b += m_b * p;
                    w_b += i_b * cross(vcp.r_b, p);
                }
            } else {
                // Two-point block solver: a mini LCP solved by total enumeration
                // of the four complementarity cases, on the accumulated impulse
                // x = a + d (a: old total, d: increment), with b' = b − K·a.
                let (cp1, rest) = vc.points.split_at_mut(1);
                let cp1 = &mut cp1[0];
                let cp2 = &mut rest[0];

                let a = Vec2::new(cp1.normal_impulse, cp2.normal_impulse);

                // Relative velocity at the contacts.
                let dv1 = v_b + cross_sv(w_b, cp1.r_b) - v_a - cross_sv(w_a, cp1.r_a);
                let dv2 = v_b + cross_sv(w_b, cp2.r_b) - v_a - cross_sv(w_a, cp2.r_a);

                // Normal velocity.
                let vn1 = dot(dv1, normal);
                let vn2 = dot(dv2, normal);

                let mut b = Vec2::new(vn1 - cp1.velocity_bias, vn2 - cp2.velocity_bias);

                // b' = b − K·a
                b -= vc.k.mul_vec(a);

                // The four cases, the first valid one wins.
                let mut solved = None;

                // Case 1: vn = 0 → x = −inv(K)·b'.
                let x = -vc.normal_mass.mul_vec(b);
                if x.x >= 0.0 && x.y >= 0.0 {
                    solved = Some(x);
                }

                // Case 2: vn1 = 0 and x2 = 0.
                if solved.is_none() {
                    let x = Vec2::new(-cp1.normal_mass * b.x, 0.0);
                    let vn2 = vc.k.ex.y * x.x + b.y;
                    if x.x >= 0.0 && vn2 >= 0.0 {
                        solved = Some(x);
                    }
                }

                // Case 3: vn2 = 0 and x1 = 0.
                if solved.is_none() {
                    let x = Vec2::new(0.0, -cp2.normal_mass * b.y);
                    let vn1 = vc.k.ey.x * x.y + b.x;
                    if x.y >= 0.0 && vn1 >= 0.0 {
                        solved = Some(x);
                    }
                }

                // Case 4: x1 = 0 and x2 = 0.
                if solved.is_none() {
                    let x = Vec2::ZERO;
                    let vn1 = b.x;
                    let vn2 = b.y;
                    if vn1 >= 0.0 && vn2 >= 0.0 {
                        solved = Some(x);
                    }
                }

                // No solution: give up (rare and harmless).
                if let Some(x) = solved {
                    // Incremental impulse.
                    let d = x - a;

                    let p1 = d.x * normal;
                    let p2 = d.y * normal;
                    v_a -= m_a * (p1 + p2);
                    w_a -= i_a * (cross(cp1.r_a, p1) + cross(cp2.r_a, p2));

                    v_b += m_b * (p1 + p2);
                    w_b += i_b * (cross(cp1.r_b, p1) + cross(cp2.r_b, p2));

                    // Accumulate.
                    cp1.normal_impulse = x.x;
                    cp2.normal_impulse = x.y;
                }
            }

            velocities[index_a].v = v_a;
            velocities[index_a].w = w_a;
            velocities[index_b].v = v_b;
            velocities[index_b].w = w_b;
        }
    }

    pub(crate) fn store_impulses(
        &self,
        island_contacts: &[ContactHandle],
        contacts: &mut Arena<Contact, ContactHandle>,
    ) {
        for (i, vc) in self.velocity_constraints.iter().enumerate() {
            let manifold = &mut contacts[island_contacts[i]].manifold;
            for j in 0..vc.point_count {
                manifold.points[j].normal_impulse = vc.points[j].normal_impulse;
                manifold.points[j].tangent_impulse = vc.points[j].tangent_impulse;
            }
        }
    }

    /// Sequential position solver. Returns true when the largest penetration
    /// is within 3 × linear slop.
    pub(crate) fn solve_position_constraints(&self, positions: &mut [Position]) -> bool {
        let mut min_separation = 0.0f32;

        for pc in &self.position_constraints {
            let index_a = pc.index_a;
            let index_b = pc.index_b;
            let local_center_a = pc.local_center_a;
            let m_a = pc.inv_mass_a;
            let i_a = pc.inv_i_a;
            let local_center_b = pc.local_center_b;
            let m_b = pc.inv_mass_b;
            let i_b = pc.inv_i_b;
            let point_count = pc.point_count;

            let mut c_a = positions[index_a].c;
            let mut a_a = positions[index_a].a;
            let mut c_b = positions[index_b].c;
            let mut a_b = positions[index_b].a;

            for j in 0..point_count {
                let q_a = Rot::new(a_a);
                let q_b = Rot::new(a_b);
                let xf_a = Transform::new(c_a - q_a.mul_vec(local_center_a), q_a);
                let xf_b = Transform::new(c_b - q_b.mul_vec(local_center_b), q_b);

                let (normal, point, separation) = position_manifold(pc, &xf_a, &xf_b, j);

                let r_a = point - c_a;
                let r_b = point - c_b;

                // Track the largest constraint error.
                min_separation = min(min_separation, separation);

                // Prevent large corrections and allow slop.
                let c = clamp(
                    BAUMGARTE * (separation + LINEAR_SLOP),
                    -MAX_LINEAR_CORRECTION,
                    0.0,
                );

                // Effective mass.
                let rn_a = cross(r_a, normal);
                let rn_b = cross(r_b, normal);
                let k = m_a + m_b + i_a * rn_a * rn_a + i_b * rn_b * rn_b;

                // Normal impulse.
                let impulse = if k > 0.0 { -c / k } else { 0.0 };

                let p = impulse * normal;

                c_a -= m_a * p;
                a_a -= i_a * cross(r_a, p);

                c_b += m_b * p;
                a_b += i_b * cross(r_b, p);
            }

            positions[index_a].c = c_a;
            positions[index_a].a = a_a;
            positions[index_b].c = c_b;
            positions[index_b].a = a_b;
        }

        // The separation is not pushed above −slop, so −3·slop is the exit test.
        min_separation >= -3.0 * LINEAR_SLOP
    }
}

/// Normal, point and separation of manifold point `index` at the current positions.
fn position_manifold(
    pc: &ContactPositionConstraint,
    xf_a: &Transform,
    xf_b: &Transform,
    index: usize,
) -> (Vec2, Vec2, f32) {
    match pc.kind {
        ManifoldType::Circles => {
            let point_a = xf_a.mul_vec(pc.local_point);
            let point_b = xf_b.mul_vec(pc.local_points[0]);
            let mut normal = point_b - point_a;
            // Matches original behaviour (D19): normalised only when not
            // exactly zero, without an epsilon guard.
            if normal.x != 0.0 || normal.y != 0.0 {
                normal.normalize_unguarded();
            }
            let point = 0.5 * (point_a + point_b);
            let separation = dot(point_b - point_a, normal) - pc.radius_a - pc.radius_b;
            (normal, point, separation)
        }
        ManifoldType::FaceA => {
            let normal = xf_a.q.mul_vec(pc.local_normal);
            let plane_point = xf_a.mul_vec(pc.local_point);
            let clip_point = xf_b.mul_vec(pc.local_points[index]);
            let separation = dot(clip_point - plane_point, normal) - pc.radius_a - pc.radius_b;
            (normal, clip_point, separation)
        }
        ManifoldType::FaceB => {
            let normal = xf_b.q.mul_vec(pc.local_normal);
            let plane_point = xf_b.mul_vec(pc.local_point);
            let clip_point = xf_a.mul_vec(pc.local_points[index]);
            let separation = dot(clip_point - plane_point, normal) - pc.radius_a - pc.radius_b;
            // Ensure the normal points from A to B.
            (-normal, clip_point, separation)
        }
    }
}
