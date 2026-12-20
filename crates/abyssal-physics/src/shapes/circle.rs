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

//! Circle shape (Box2D `b2CircleShape`).

use super::{MassData, ShapeError};
use crate::collision::{Aabb, RayCastInput, RayCastOutput};
use crate::math::{Transform, Vec2, dot};

/// A solid circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleShape {
    /// Radius.
    pub radius: f32,
    /// Centre in body coordinates.
    pub position: Vec2,
}

impl CircleShape {
    /// A circle of `radius` centred at `position` (body coordinates).
    pub fn new(radius: f32, position: Vec2) -> Result<Self, ShapeError> {
        if !radius.is_finite() || !position.is_valid() {
            return Err(ShapeError::NotFinite);
        }
        if radius < 0.0 {
            return Err(ShapeError::NegativeRadius);
        }
        Ok(CircleShape { radius, position })
    }

    pub(crate) fn test_point(&self, xf: &Transform, p: Vec2) -> bool {
        let center = xf.p + xf.q.mul_vec(self.position);
        let d = p - center;
        dot(d, d) <= self.radius * self.radius
    }

    pub(crate) fn ray_cast(&self, input: &RayCastInput, xf: &Transform) -> Option<RayCastOutput> {
        let position = xf.p + xf.q.mul_vec(self.position);
        let s = input.p1 - position;
        let b = dot(s, s) - self.radius * self.radius;

        // Solve the quadratic equation.
        let r = input.p2 - input.p1;
        let c = dot(s, r);
        let rr = dot(r, r);
        let sigma = c * c - rr * b;

        // Negative discriminant or a degenerate segment.
        if sigma < 0.0 || rr < f32::EPSILON {
            return None;
        }

        let mut a = -(c + sigma.sqrt());
        if 0.0 <= a && a <= input.max_fraction * rr {
            a /= rr;
            let mut normal = s + a * r;
            normal.normalize();
            return Some(RayCastOutput {
                normal,
                fraction: a,
            });
        }
        None
    }

    pub(crate) fn compute_aabb(&self, xf: &Transform) -> Aabb {
        let p = xf.p + xf.q.mul_vec(self.position);
        Aabb::new(
            Vec2::new(p.x - self.radius, p.y - self.radius),
            Vec2::new(p.x + self.radius, p.y + self.radius),
        )
    }

    pub(crate) fn compute_mass(&self, density: f32) -> MassData {
        let mass = density * std::f32::consts::PI * self.radius * self.radius;
        MassData {
            mass,
            center: self.position,
            // Inertia about the local origin.
            inertia: mass * (0.5 * self.radius * self.radius + dot(self.position, self.position)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mass_of_offset_circle() {
        let c = CircleShape::new(0.5, Vec2::new(1.0, 0.0)).expect("valid");
        let m = c.compute_mass(10.0);
        let expected = 10.0 * std::f32::consts::PI * 0.25;
        assert!((m.mass - expected).abs() < 1e-5);
        assert_eq!(m.center, Vec2::new(1.0, 0.0));
        assert!((m.inertia - expected * (0.125 + 1.0)).abs() < 1e-4);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(CircleShape::new(f32::NAN, Vec2::ZERO).is_err());
        assert!(CircleShape::new(-1.0, Vec2::ZERO).is_err());
    }

    #[test]
    fn ray_hits_circle() {
        let c = CircleShape::new(1.0, Vec2::ZERO).expect("valid");
        let hit = c
            .ray_cast(
                &RayCastInput {
                    p1: Vec2::new(-3.0, 0.0),
                    p2: Vec2::new(3.0, 0.0),
                    max_fraction: 1.0,
                },
                &Transform::IDENTITY,
            )
            .expect("hit");
        assert!((hit.fraction - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(hit.normal, Vec2::new(-1.0, 0.0));
    }
}
