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

//! Polygon–polygon manifold (Box2D `b2CollidePolygon`).
//!
//! Rules: docs/specs/physics.md §4.3 D14 — the separating edge of each polygon
//! is found by a local search starting from the edge facing the other
//! polygon's centroid (Box2D 2.2 style), and polygon B becomes the reference
//! when `sepB > 0.98·sepA + 0.001`. Incident edge, clipping, points and feature
//! ids are Box2D 2.3.1's.

use super::{
    ClipVertex, ContactFeature, FEATURE_FACE, FEATURE_VERTEX, Manifold, ManifoldType,
    clip_segment_to_line,
};
use crate::math::{Transform, cross_vs, dot};
use crate::settings::MAX_MANIFOLD_POINTS;
use crate::shapes::PolygonShape;

/// Separation of `poly2` from edge `edge1` of `poly1`, evaluated in poly2's
/// frame through the relative transform `xf = MulT(xf2, xf1)` (poly1 → poly2).
fn edge_separation(
    poly1: &PolygonShape,
    xf: &Transform,
    edge1: usize,
    poly2: &PolygonShape,
) -> f32 {
    let normal1 = xf.q.mul_vec(poly1.normals[edge1]);
    let v1 = xf.mul_vec(poly1.vertices[edge1]);

    // Support vertex of poly2 for -normal1 (first minimum wins).
    let mut index = 0;
    let mut min_dot = f32::MAX;
    for i in 0..poly2.count {
        let d = dot(poly2.vertices[i], normal1);
        if d < min_dot {
            min_dot = d;
            index = i;
        }
    }

    dot(poly2.vertices[index] - v1, normal1)
}

/// Matches original behaviour (D14): local search for the edge of maximum
/// separation instead of Box2D 2.3's brute force over all edges.
fn find_max_separation(
    poly1: &PolygonShape,
    xf1: &Transform,
    poly2: &PolygonShape,
    xf2: &Transform,
) -> (usize, f32) {
    let count1 = poly1.count;

    // Relative transform poly1 → poly2.
    let xf = xf2.mul_t(xf1);

    // Matches original behaviour (D14): the direction from poly1's centroid to
    // poly2's, in poly1's frame, goes through the relative transform: poly2's
    // centroid is mapped back with MulT(xf, c2), then poly1's centroid is
    // subtracted.
    let d_local1 = xf.mul_t_vec(poly2.centroid) - poly1.centroid;

    // The edge normal of poly1 with the largest projection onto d (first wins).
    let mut edge = 0;
    let mut max_dot = -f32::MAX;
    for i in 0..count1 {
        let dt = dot(poly1.normals[i], d_local1);
        if dt > max_dot {
            max_dot = dt;
            edge = i;
        }
    }

    let s = edge_separation(poly1, &xf, edge, poly2);

    let prev_edge = if edge >= 1 { edge - 1 } else { count1 - 1 };
    let s_prev = edge_separation(poly1, &xf, prev_edge, poly2);

    let next_edge = if edge + 1 < count1 { edge + 1 } else { 0 };
    let s_next = edge_separation(poly1, &xf, next_edge, poly2);

    // Pick the search direction.
    let forward;
    let mut best_edge;
    let mut best_separation;
    if s_prev > s && s_prev > s_next {
        forward = false;
        best_edge = prev_edge;
        best_separation = s_prev;
    } else if s_next > s {
        forward = true;
        best_edge = next_edge;
        best_separation = s_next;
    } else {
        return (edge, s);
    }

    // Walk while the separation keeps increasing.
    loop {
        let edge = if forward {
            if best_edge + 1 < count1 {
                best_edge + 1
            } else {
                0
            }
        } else if best_edge >= 1 {
            best_edge - 1
        } else {
            count1 - 1
        };
        let s = edge_separation(poly1, &xf, edge, poly2);
        if s > best_separation {
            best_edge = edge;
            best_separation = s;
        } else {
            break;
        }
    }
    (best_edge, best_separation)
}

fn find_incident_edge(
    poly1: &PolygonShape,
    xf1: &Transform,
    edge1: usize,
    poly2: &PolygonShape,
    xf2: &Transform,
) -> [ClipVertex; 2] {
    let count2 = poly2.count;

    // The reference edge normal in poly2's frame.
    let normal1 = xf2.q.mul_t_vec(xf1.q.mul_vec(poly1.normals[edge1]));

    // Find the incident edge on poly2.
    let mut index = 0;
    let mut min_dot = f32::MAX;
    for i in 0..count2 {
        let d = dot(normal1, poly2.normals[i]);
        if d < min_dot {
            min_dot = d;
            index = i;
        }
    }

    let i1 = index;
    let i2 = if i1 + 1 < count2 { i1 + 1 } else { 0 };
    [
        ClipVertex {
            v: xf2.mul_vec(poly2.vertices[i1]),
            id: ContactFeature {
                index_a: edge1 as u8,
                index_b: i1 as u8,
                type_a: FEATURE_FACE,
                type_b: FEATURE_VERTEX,
            },
        },
        ClipVertex {
            v: xf2.mul_vec(poly2.vertices[i2]),
            id: ContactFeature {
                index_a: edge1 as u8,
                index_b: i2 as u8,
                type_a: FEATURE_FACE,
                type_b: FEATURE_VERTEX,
            },
        },
    ]
}

/// Manifold of two polygons. The normal points from A to B.
pub fn collide_polygons(
    poly_a: &PolygonShape,
    xf_a: &Transform,
    poly_b: &PolygonShape,
    xf_b: &Transform,
) -> Manifold {
    let mut manifold = Manifold::default();
    let total_radius = poly_a.radius + poly_b.radius;

    let (edge_a, separation_a) = find_max_separation(poly_a, xf_a, poly_b, xf_b);
    if separation_a > total_radius {
        return manifold;
    }

    let (edge_b, separation_b) = find_max_separation(poly_b, xf_b, poly_a, xf_a);
    if separation_b > total_radius {
        return manifold;
    }

    // Matches original behaviour (D14): 2.2-era hysteresis.
    let k_relative_tol = 0.98f32;
    let k_absolute_tol = 0.001f32;

    let (poly1, poly2, xf1, xf2, edge1, flip);
    if separation_b > k_relative_tol * separation_a + k_absolute_tol {
        poly1 = poly_b;
        poly2 = poly_a;
        xf1 = *xf_b;
        xf2 = *xf_a;
        edge1 = edge_b;
        manifold.kind = ManifoldType::FaceB;
        flip = true;
    } else {
        poly1 = poly_a;
        poly2 = poly_b;
        xf1 = *xf_a;
        xf2 = *xf_b;
        edge1 = edge_a;
        manifold.kind = ManifoldType::FaceA;
        flip = false;
    }

    let incident_edge = find_incident_edge(poly1, &xf1, edge1, poly2, &xf2);

    let count1 = poly1.count;
    let iv1 = edge1;
    let iv2 = if edge1 + 1 < count1 { edge1 + 1 } else { 0 };

    let mut v11 = poly1.vertices[iv1];
    let mut v12 = poly1.vertices[iv2];

    let mut local_tangent = v12 - v11;
    // Matches original behaviour: unguarded normalisation (D15).
    local_tangent.normalize_unguarded();

    let local_normal = cross_vs(local_tangent, 1.0);
    let plane_point = 0.5 * (v11 + v12);

    let tangent = xf1.q.mul_vec(local_tangent);
    let normal = cross_vs(tangent, 1.0);

    v11 = xf1.mul_vec(v11);
    v12 = xf1.mul_vec(v12);

    // Face offset.
    let front_offset = dot(normal, v11);

    // Side offsets, extended by the skin thickness.
    let side_offset1 = -dot(tangent, v11) + total_radius;
    let side_offset2 = dot(tangent, v12) + total_radius;

    // Clip the incident edge against the extruded side edges of edge1.
    let mut clip_points1 = [ClipVertex::default(); 2];
    let mut clip_points2 = [ClipVertex::default(); 2];

    let np = clip_segment_to_line(
        &mut clip_points1,
        &incident_edge,
        -tangent,
        side_offset1,
        iv1,
    );
    if np < 2 {
        return manifold;
    }

    let np = clip_segment_to_line(&mut clip_points2, &clip_points1, tangent, side_offset2, iv2);
    if np < 2 {
        return manifold;
    }

    manifold.local_normal = local_normal;
    manifold.local_point = plane_point;

    let mut point_count = 0;
    for cp in clip_points2.iter().take(MAX_MANIFOLD_POINTS) {
        let separation = dot(normal, cp.v) - front_offset;
        if separation <= total_radius {
            let mp = &mut manifold.points[point_count];
            mp.local_point = xf2.mul_t_vec(cp.v);
            mp.id = if flip { cp.id.swapped() } else { cp.id };
            point_count += 1;
        }
    }
    manifold.point_count = point_count;
    manifold
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec2;

    fn boxed(hx: f32, hy: f32) -> PolygonShape {
        PolygonShape::new_box(hx, hy).expect("valid")
    }

    #[test]
    fn box_resting_on_box_gives_two_points() {
        let ground = boxed(5.0, 0.5);
        let b = boxed(0.5, 0.5);
        let m = collide_polygons(
            &ground,
            &Transform::IDENTITY,
            &b,
            &Transform::from_angle(Vec2::new(0.0, 0.995), 0.0),
        );
        assert_eq!(m.point_count, 2);
        assert_eq!(m.kind, ManifoldType::FaceA);
        assert_eq!(m.local_normal, Vec2::new(0.0, 1.0));
        let wm = super::super::WorldManifold::new(
            &m,
            &Transform::IDENTITY,
            ground.radius,
            &Transform::from_angle(Vec2::new(0.0, 0.995), 0.0),
            b.radius,
        );
        assert!((wm.separations[0] - (-0.005 - 0.02)).abs() < 1e-5);
    }

    #[test]
    fn separated_boxes_have_no_points() {
        let a = boxed(0.5, 0.5);
        let m = collide_polygons(
            &a,
            &Transform::IDENTITY,
            &a,
            &Transform::from_angle(Vec2::new(1.1, 0.0), 0.0),
        );
        assert_eq!(m.point_count, 0);
    }

    #[test]
    fn reference_face_hysteresis_on_near_tie() {
        // Equal boxes side by side, exactly overlapping by the same amount on
        // both sides: sepA == sepB, so the 0.98·sepA + 0.001 rule keeps A as
        // reference (Box2D 2.3 would also keep A here; with sepA < 0 the
        // relative term makes B win only when clearly deeper).
        let a = boxed(0.5, 0.5);
        let xf_b = Transform::from_angle(Vec2::new(0.99, 0.0), 0.0);
        let m = collide_polygons(&a, &Transform::IDENTITY, &a, &xf_b);
        assert_eq!(m.kind, ManifoldType::FaceA);
        // Feature ids are stable when the configuration repeats.
        let m2 = collide_polygons(&a, &Transform::IDENTITY, &a, &xf_b);
        assert_eq!(m.points[0].id, m2.points[0].id);
        assert_eq!(m.points[1].id, m2.points[1].id);
    }

    #[test]
    fn local_search_finds_the_separating_edge_of_a_rotated_box() {
        let a = boxed(0.5, 0.5);
        let xf_b = Transform::from_angle(Vec2::new(0.0, 1.1), 0.3);
        let m = collide_polygons(&a, &Transform::IDENTITY, &a, &xf_b);
        assert!(m.point_count >= 1);
        let far = Transform::from_angle(Vec2::new(0.0, 1.8), 0.3);
        assert_eq!(
            collide_polygons(&a, &Transform::IDENTITY, &a, &far).point_count,
            0
        );
    }
}
