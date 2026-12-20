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

//! Edge (line segment) shape (Box2D `b2EdgeShape`).

use super::{MassData, ShapeError};
use crate::collision::{Aabb, RayCastInput, RayCastOutput};
use crate::math::{Transform, Vec2, dot, max_v, min_v};
use crate::settings::POLYGON_RADIUS;

/// A line segment. The optional ghost vertices `vertex0`/`vertex3` describe
/// the neighbouring edges for smooth collision along a chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeShape {
    /// Skin radius ([`POLYGON_RADIUS`]).
    pub radius: f32,
    /// First vertex.
    pub vertex1: Vec2,
    /// Second vertex.
    pub vertex2: Vec2,
    /// Ghost vertex before `vertex1`.
    pub vertex0: Vec2,
    /// Ghost vertex after `vertex2`.
    pub vertex3: Vec2,
    /// True when `vertex0` is used.
    pub has_vertex0: bool,
    /// True when `vertex3` is used.
    pub has_vertex3: bool,
}

impl EdgeShape {
    /// A segment from `v1` to `v2` without ghost vertices.
    pub fn new(v1: Vec2, v2: Vec2) -> Result<Self, ShapeError> {
        if !v1.is_valid() || !v2.is_valid() {
            return Err(ShapeError::NotFinite);
        }
        Ok(EdgeShape {
            radius: POLYGON_RADIUS,
            vertex1: v1,
            vertex2: v2,
            vertex0: Vec2::ZERO,
            vertex3: Vec2::ZERO,
            has_vertex0: false,
            has_vertex3: false,
        })
    }

    pub(crate) fn ray_cast(&self, input: &RayCastInput, xf: &Transform) -> Option<RayCastOutput> {
        // Put the ray into the edge's frame of reference.
        let p1 = xf.q.mul_t_vec(input.p1 - xf.p);
        let p2 = xf.q.mul_t_vec(input.p2 - xf.p);
        let d = p2 - p1;

        let v1 = self.vertex1;
        let v2 = self.vertex2;
        let e = v2 - v1;
        let mut normal = Vec2::new(e.y, -e.x);
        normal.normalize();

        let numerator = dot(normal, v1 - p1);
        let denominator = dot(normal, d);
        if denominator == 0.0 {
            return None;
        }
        let t = numerator / denominator;
        if t < 0.0 || input.max_fraction < t {
            return None;
        }
        let q = p1 + t * d;

        let r = v2 - v1;
        let rr = dot(r, r);
        if rr == 0.0 {
            return None;
        }
        let s = dot(q - v1, r) / rr;
        if !(0.0..=1.0).contains(&s) {
            return None;
        }

        let normal = if numerator > 0.0 {
            -xf.q.mul_vec(normal)
        } else {
            xf.q.mul_vec(normal)
        };
        Some(RayCastOutput {
            normal,
            fraction: t,
        })
    }

    pub(crate) fn compute_aabb(&self, xf: &Transform) -> Aabb {
        let v1 = xf.mul_vec(self.vertex1);
        let v2 = xf.mul_vec(self.vertex2);
        let lower = min_v(v1, v2);
        let upper = max_v(v1, v2);
        let r = Vec2::new(self.radius, self.radius);
        Aabb::new(lower - r, upper + r)
    }

    pub(crate) fn compute_mass(&self) -> MassData {
        MassData {
            mass: 0.0,
            center: 0.5 * (self.vertex1 + self.vertex2),
            inertia: 0.0,
        }
    }
}
