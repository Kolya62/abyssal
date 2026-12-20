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

//! Circle–circle and polygon–circle manifolds (Box2D `b2CollideCircle`).
//!
//! Rules: docs/specs/physics.md §4.3 D15 (as Box2D 2.3, unguarded normalisation).

use super::{ContactFeature, Manifold, ManifoldType};
use crate::math::{Transform, Vec2, distance_squared, dot};
use crate::shapes::{CircleShape, PolygonShape};

/// Manifold of two circles.
pub fn collide_circles(
    circle_a: &CircleShape,
    xf_a: &Transform,
    circle_b: &CircleShape,
    xf_b: &Transform,
) -> Manifold {
    let mut manifold = Manifold::default();
    let p_a = xf_a.mul_vec(circle_a.position);
    let p_b = xf_b.mul_vec(circle_b.position);

    let d = p_b - p_a;
    let dist_sqr = dot(d, d);
    let radius = circle_a.radius + circle_b.radius;
    if dist_sqr > radius * radius {
        return manifold;
    }

    manifold.kind = ManifoldType::Circles;
    manifold.local_point = circle_a.position;
    manifold.local_normal = Vec2::ZERO;
    manifold.point_count = 1;
    manifold.points[0].local_point = circle_b.position;
    manifold.points[0].id = ContactFeature::default();
    manifold
}

/// Manifold of a polygon (A) and a circle (B).
pub fn collide_polygon_and_circle(
    polygon_a: &PolygonShape,
    xf_a: &Transform,
    circle_b: &CircleShape,
    xf_b: &Transform,
) -> Manifold {
    let mut manifold = Manifold::default();

    // Circle position in the frame of the polygon.
    let c = xf_b.mul_vec(circle_b.position);
    let c_local = xf_a.mul_t_vec(c);

    // Find the edge of minimum separation.
    let mut normal_index = 0;
    let mut separation = -f32::MAX;
    let radius = polygon_a.radius + circle_b.radius;
    let vertex_count = polygon_a.count;
    let vertices = &polygon_a.vertices;
    let normals = &polygon_a.normals;

    for i in 0..vertex_count {
        let s = dot(normals[i], c_local - vertices[i]);
        if s > radius {
            // Early out.
            return manifold;
        }
        if s > separation {
            separation = s;
            normal_index = i;
        }
    }

    // Vertices that subtend the incident face.
    let vert_index1 = normal_index;
    let vert_index2 = if vert_index1 + 1 < vertex_count {
        vert_index1 + 1
    } else {
        0
    };
    let v1 = vertices[vert_index1];
    let v2 = vertices[vert_index2];

    // The centre is inside the polygon.
    if separation < f32::EPSILON {
        manifold.point_count = 1;
        manifold.kind = ManifoldType::FaceA;
        manifold.local_normal = normals[normal_index];
        manifold.local_point = 0.5 * (v1 + v2);
        manifold.points[0].local_point = circle_b.position;
        manifold.points[0].id = ContactFeature::default();
        return manifold;
    }

    // Barycentric coordinates.
    let u1 = dot(c_local - v1, v2 - v1);
    let u2 = dot(c_local - v2, v1 - v2);
    if u1 <= 0.0 {
        if distance_squared(c_local, v1) > radius * radius {
            return manifold;
        }
        manifold.point_count = 1;
        manifold.kind = ManifoldType::FaceA;
        let mut n = c_local - v1;
        // Matches original behaviour: unguarded normalisation (D15).
        n.normalize_unguarded();
        manifold.local_normal = n;
        manifold.local_point = v1;
        manifold.points[0].local_point = circle_b.position;
        manifold.points[0].id = ContactFeature::default();
    } else if u2 <= 0.0 {
        if distance_squared(c_local, v2) > radius * radius {
            return manifold;
        }
        manifold.point_count = 1;
        manifold.kind = ManifoldType::FaceA;
        let mut n = c_local - v2;
        // Matches original behaviour: unguarded normalisation (D15).
        n.normalize_unguarded();
        manifold.local_normal = n;
        manifold.local_point = v2;
        manifold.points[0].local_point = circle_b.position;
        manifold.points[0].id = ContactFeature::default();
    } else {
        let face_center = 0.5 * (v1 + v2);
        let separation = dot(c_local - face_center, normals[vert_index1]);
        if separation > radius {
            return manifold;
        }
        manifold.point_count = 1;
        manifold.kind = ManifoldType::FaceA;
        manifold.local_normal = normals[vert_index1];
        manifold.local_point = face_center;
        manifold.points[0].local_point = circle_b.position;
        manifold.points[0].id = ContactFeature::default();
    }
    manifold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circles_touch_and_miss() {
        let a = CircleShape::new(0.5, Vec2::ZERO).expect("valid");
        let b = CircleShape::new(0.5, Vec2::ZERO).expect("valid");
        let m = collide_circles(
            &a,
            &Transform::IDENTITY,
            &b,
            &Transform::from_angle(Vec2::new(0.9, 0.0), 0.0),
        );
        assert_eq!(m.point_count, 1);
        assert_eq!(m.kind, ManifoldType::Circles);
        let m = collide_circles(
            &a,
            &Transform::IDENTITY,
            &b,
            &Transform::from_angle(Vec2::new(1.1, 0.0), 0.0),
        );
        assert_eq!(m.point_count, 0);
    }

    #[test]
    fn circle_on_box_face_and_corner() {
        let p = PolygonShape::new_box(1.0, 1.0).expect("valid");
        let c = CircleShape::new(0.5, Vec2::ZERO).expect("valid");
        let m = collide_polygon_and_circle(
            &p,
            &Transform::IDENTITY,
            &c,
            &Transform::from_angle(Vec2::new(0.0, 1.4), 0.0),
        );
        assert_eq!(m.point_count, 1);
        assert_eq!(m.local_normal, Vec2::new(0.0, 1.0));
        let m = collide_polygon_and_circle(
            &p,
            &Transform::IDENTITY,
            &c,
            &Transform::from_angle(Vec2::new(1.3, 1.3), 0.0),
        );
        assert_eq!(m.point_count, 1);
        assert!((m.local_normal.x - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        let m = collide_polygon_and_circle(
            &p,
            &Transform::IDENTITY,
            &c,
            &Transform::from_angle(Vec2::new(1.5, 1.5), 0.0),
        );
        assert_eq!(m.point_count, 0);
    }
}
