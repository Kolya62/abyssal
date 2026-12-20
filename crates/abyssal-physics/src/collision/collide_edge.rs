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

//! Edge–circle and edge–polygon manifolds (Box2D `b2CollideEdge`), with
//! ghost-vertex handling for chains.
//!
//! Rules: docs/specs/physics.md §4.3 D15 — the Box2D 2.2/2.3 "EP collider"
//! with its 0.98/0.001 tolerances; normals normalised without a guard.

use super::{
    ClipVertex, ContactFeature, FEATURE_FACE, FEATURE_VERTEX, Manifold, ManifoldType,
    clip_segment_to_line,
};
use crate::math::{Transform, Vec2, cross, dot, min};
use crate::settings::{ANGULAR_SLOP, MAX_MANIFOLD_POINTS, MAX_POLYGON_VERTICES, POLYGON_RADIUS};
use crate::shapes::{CircleShape, EdgeShape, PolygonShape};

/// Manifold of an edge (A) and a circle (B), accounting for edge connectivity.
pub fn collide_edge_and_circle(
    edge_a: &EdgeShape,
    xf_a: &Transform,
    circle_b: &CircleShape,
    xf_b: &Transform,
) -> Manifold {
    let mut manifold = Manifold::default();

    // Circle in the frame of the edge.
    let q = xf_a.mul_t_vec(xf_b.mul_vec(circle_b.position));

    let a = edge_a.vertex1;
    let b = edge_a.vertex2;
    let e = b - a;

    // Barycentric coordinates.
    let u = dot(e, b - q);
    let v = dot(e, q - a);

    let radius = edge_a.radius + circle_b.radius;

    let mut cf = ContactFeature {
        index_b: 0,
        type_b: FEATURE_VERTEX,
        ..ContactFeature::default()
    };

    // Region A
    if v <= 0.0 {
        let p = a;
        let d = q - p;
        if dot(d, d) > radius * radius {
            return manifold;
        }
        // Is there an edge connected to A?
        if edge_a.has_vertex0 {
            let a1 = edge_a.vertex0;
            let b1 = a;
            let e1 = b1 - a1;
            let u1 = dot(e1, b1 - q);
            // Is the circle in region AB of the previous edge?
            if u1 > 0.0 {
                return manifold;
            }
        }
        cf.index_a = 0;
        cf.type_a = FEATURE_VERTEX;
        manifold.point_count = 1;
        manifold.kind = ManifoldType::Circles;
        manifold.local_normal = Vec2::ZERO;
        manifold.local_point = p;
        manifold.points[0].id = cf;
        manifold.points[0].local_point = circle_b.position;
        return manifold;
    }

    // Region B
    if u <= 0.0 {
        let p = b;
        let d = q - p;
        if dot(d, d) > radius * radius {
            return manifold;
        }
        // Is there an edge connected to B?
        if edge_a.has_vertex3 {
            let b2 = edge_a.vertex3;
            let a2 = b;
            let e2 = b2 - a2;
            let v2 = dot(e2, q - a2);
            // Is the circle in region AB of the next edge?
            if v2 > 0.0 {
                return manifold;
            }
        }
        cf.index_a = 1;
        cf.type_a = FEATURE_VERTEX;
        manifold.point_count = 1;
        manifold.kind = ManifoldType::Circles;
        manifold.local_normal = Vec2::ZERO;
        manifold.local_point = p;
        manifold.points[0].id = cf;
        manifold.points[0].local_point = circle_b.position;
        return manifold;
    }

    // Region AB
    let den = dot(e, e);
    if den <= 0.0 {
        return manifold;
    }
    let p = (1.0 / den) * (u * a + v * b);
    let d = q - p;
    if dot(d, d) > radius * radius {
        return manifold;
    }

    let mut n = Vec2::new(-e.y, e.x);
    if dot(n, q - a) < 0.0 {
        n = Vec2::new(-n.x, -n.y);
    }
    // Matches original behaviour: unguarded normalisation (D15).
    n.normalize_unguarded();

    cf.index_a = 0;
    cf.type_a = FEATURE_FACE;
    manifold.point_count = 1;
    manifold.kind = ManifoldType::FaceA;
    manifold.local_normal = n;
    manifold.local_point = a;
    manifold.points[0].id = cf;
    manifold.points[0].local_point = circle_b.position;
    manifold
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AxisType {
    Unknown,
    EdgeA,
    EdgeB,
}

#[derive(Clone, Copy, Debug)]
struct EpAxis {
    kind: AxisType,
    index: usize,
    separation: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct ReferenceFace {
    i1: usize,
    i2: usize,
    v1: Vec2,
    v2: Vec2,
    normal: Vec2,
    side_normal1: Vec2,
    side_offset1: f32,
    side_normal2: Vec2,
    side_offset2: f32,
}

/// Edge–polygon collider state: polygon B expressed in the edge's frame.
struct EpCollider {
    vertices_b: [Vec2; MAX_POLYGON_VERTICES],
    normals_b: [Vec2; MAX_POLYGON_VERTICES],
    count_b: usize,
    xf: Transform,
    v1: Vec2,
    v2: Vec2,
    normal: Vec2,
    lower_limit: Vec2,
    upper_limit: Vec2,
    radius: f32,
    front: bool,
}

/// Manifold of an edge (A) and a polygon (B).
pub fn collide_edge_and_polygon(
    edge_a: &EdgeShape,
    xf_a: &Transform,
    polygon_b: &PolygonShape,
    xf_b: &Transform,
) -> Manifold {
    let mut manifold = Manifold::default();

    let xf = xf_a.mul_t(xf_b);
    let centroid_b = xf.mul_vec(polygon_b.centroid);

    let v0 = edge_a.vertex0;
    let v1 = edge_a.vertex1;
    let v2 = edge_a.vertex2;
    let v3 = edge_a.vertex3;

    let has_vertex0 = edge_a.has_vertex0;
    let has_vertex3 = edge_a.has_vertex3;

    let mut edge1 = v2 - v1;
    edge1.normalize_unguarded();
    let normal1 = Vec2::new(edge1.y, -edge1.x);
    let offset1 = dot(normal1, centroid_b - v1);
    let mut offset0 = 0.0;
    let mut offset2 = 0.0;
    let mut convex1 = false;
    let mut convex2 = false;
    let mut normal0 = Vec2::ZERO;
    let mut normal2 = Vec2::ZERO;

    // Is there a preceding edge?
    if has_vertex0 {
        let mut edge0 = v1 - v0;
        edge0.normalize_unguarded();
        normal0 = Vec2::new(edge0.y, -edge0.x);
        convex1 = cross(edge0, edge1) >= 0.0;
        offset0 = dot(normal0, centroid_b - v0);
    }

    // Is there a following edge?
    if has_vertex3 {
        let mut edge2 = v3 - v2;
        edge2.normalize_unguarded();
        normal2 = Vec2::new(edge2.y, -edge2.x);
        convex2 = cross(edge1, edge2) > 0.0;
        offset2 = dot(normal2, centroid_b - v2);
    }

    // Front or back collision, and the collision normal limits.
    let front;
    let normal;
    let lower_limit;
    let upper_limit;
    if has_vertex0 && has_vertex3 {
        if convex1 && convex2 {
            front = offset0 >= 0.0 || offset1 >= 0.0 || offset2 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = normal0;
                upper_limit = normal2;
            } else {
                normal = -normal1;
                lower_limit = -normal1;
                upper_limit = -normal1;
            }
        } else if convex1 {
            front = offset0 >= 0.0 || (offset1 >= 0.0 && offset2 >= 0.0);
            if front {
                normal = normal1;
                lower_limit = normal0;
                upper_limit = normal1;
            } else {
                normal = -normal1;
                lower_limit = -normal2;
                upper_limit = -normal1;
            }
        } else if convex2 {
            front = offset2 >= 0.0 || (offset0 >= 0.0 && offset1 >= 0.0);
            if front {
                normal = normal1;
                lower_limit = normal1;
                upper_limit = normal2;
            } else {
                normal = -normal1;
                lower_limit = -normal1;
                upper_limit = -normal0;
            }
        } else {
            front = offset0 >= 0.0 && offset1 >= 0.0 && offset2 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = normal1;
                upper_limit = normal1;
            } else {
                normal = -normal1;
                lower_limit = -normal2;
                upper_limit = -normal0;
            }
        }
    } else if has_vertex0 {
        if convex1 {
            front = offset0 >= 0.0 || offset1 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = normal0;
                upper_limit = -normal1;
            } else {
                normal = -normal1;
                lower_limit = normal1;
                upper_limit = -normal1;
            }
        } else {
            front = offset0 >= 0.0 && offset1 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = normal1;
                upper_limit = -normal1;
            } else {
                normal = -normal1;
                lower_limit = normal1;
                upper_limit = -normal0;
            }
        }
    } else if has_vertex3 {
        if convex2 {
            front = offset1 >= 0.0 || offset2 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = -normal1;
                upper_limit = normal2;
            } else {
                normal = -normal1;
                lower_limit = -normal1;
                upper_limit = normal1;
            }
        } else {
            front = offset1 >= 0.0 && offset2 >= 0.0;
            if front {
                normal = normal1;
                lower_limit = -normal1;
                upper_limit = normal1;
            } else {
                normal = -normal1;
                lower_limit = -normal2;
                upper_limit = normal1;
            }
        }
    } else {
        front = offset1 >= 0.0;
        if front {
            normal = normal1;
            lower_limit = -normal1;
            upper_limit = -normal1;
        } else {
            normal = -normal1;
            lower_limit = normal1;
            upper_limit = normal1;
        }
    }

    // Polygon B in frame A.
    let mut collider = EpCollider {
        vertices_b: [Vec2::ZERO; MAX_POLYGON_VERTICES],
        normals_b: [Vec2::ZERO; MAX_POLYGON_VERTICES],
        count_b: polygon_b.count,
        xf,
        v1,
        v2,
        normal,
        lower_limit,
        upper_limit,
        radius: 2.0 * POLYGON_RADIUS,
        front,
    };
    for i in 0..polygon_b.count {
        collider.vertices_b[i] = xf.mul_vec(polygon_b.vertices[i]);
        collider.normals_b[i] = xf.q.mul_vec(polygon_b.normals[i]);
    }

    let edge_axis = collider.compute_edge_separation();

    // Without a valid normal this edge must not collide.
    if edge_axis.kind == AxisType::Unknown {
        return manifold;
    }
    if edge_axis.separation > collider.radius {
        return manifold;
    }

    let polygon_axis = collider.compute_polygon_separation();
    if polygon_axis.kind != AxisType::Unknown && polygon_axis.separation > collider.radius {
        return manifold;
    }

    // Hysteresis for jitter reduction.
    let k_relative_tol = 0.98f32;
    let k_absolute_tol = 0.001f32;

    let primary_axis = if polygon_axis.kind == AxisType::Unknown {
        edge_axis
    } else if polygon_axis.separation > k_relative_tol * edge_axis.separation + k_absolute_tol {
        polygon_axis
    } else {
        edge_axis
    };

    let c = &collider;
    let mut ie = [ClipVertex::default(); 2];
    let mut rf = ReferenceFace::default();
    if primary_axis.kind == AxisType::EdgeA {
        manifold.kind = ManifoldType::FaceA;

        // The polygon normal most anti-parallel to the edge normal.
        let mut best_index = 0;
        let mut best_value = dot(c.normal, c.normals_b[0]);
        for i in 1..c.count_b {
            let value = dot(c.normal, c.normals_b[i]);
            if value < best_value {
                best_value = value;
                best_index = i;
            }
        }

        let i1 = best_index;
        let i2 = if i1 + 1 < c.count_b { i1 + 1 } else { 0 };

        ie[0] = ClipVertex {
            v: c.vertices_b[i1],
            id: ContactFeature {
                index_a: 0,
                index_b: i1 as u8,
                type_a: FEATURE_FACE,
                type_b: FEATURE_VERTEX,
            },
        };
        ie[1] = ClipVertex {
            v: c.vertices_b[i2],
            id: ContactFeature {
                index_a: 0,
                index_b: i2 as u8,
                type_a: FEATURE_FACE,
                type_b: FEATURE_VERTEX,
            },
        };

        if c.front {
            rf.i1 = 0;
            rf.i2 = 1;
            rf.v1 = c.v1;
            rf.v2 = c.v2;
            rf.normal = normal1;
        } else {
            rf.i1 = 1;
            rf.i2 = 0;
            rf.v1 = c.v2;
            rf.v2 = c.v1;
            rf.normal = -normal1;
        }
    } else {
        manifold.kind = ManifoldType::FaceB;

        ie[0] = ClipVertex {
            v: c.v1,
            id: ContactFeature {
                index_a: 0,
                index_b: primary_axis.index as u8,
                type_a: FEATURE_VERTEX,
                type_b: FEATURE_FACE,
            },
        };
        ie[1] = ClipVertex {
            v: c.v2,
            id: ContactFeature {
                index_a: 0,
                index_b: primary_axis.index as u8,
                type_a: FEATURE_VERTEX,
                type_b: FEATURE_FACE,
            },
        };

        rf.i1 = primary_axis.index;
        rf.i2 = if rf.i1 + 1 < c.count_b { rf.i1 + 1 } else { 0 };
        rf.v1 = c.vertices_b[rf.i1];
        rf.v2 = c.vertices_b[rf.i2];
        rf.normal = c.normals_b[rf.i1];
    }

    rf.side_normal1 = Vec2::new(rf.normal.y, -rf.normal.x);
    rf.side_normal2 = -rf.side_normal1;
    rf.side_offset1 = dot(rf.side_normal1, rf.v1);
    rf.side_offset2 = dot(rf.side_normal2, rf.v2);

    // Clip the incident edge against the extruded reference side edges.
    let mut clip_points1 = [ClipVertex::default(); 2];
    let mut clip_points2 = [ClipVertex::default(); 2];

    let np = clip_segment_to_line(
        &mut clip_points1,
        &ie,
        rf.side_normal1,
        rf.side_offset1,
        rf.i1,
    );
    if np < MAX_MANIFOLD_POINTS {
        return manifold;
    }

    let np = clip_segment_to_line(
        &mut clip_points2,
        &clip_points1,
        rf.side_normal2,
        rf.side_offset2,
        rf.i2,
    );
    if np < MAX_MANIFOLD_POINTS {
        return manifold;
    }

    if primary_axis.kind == AxisType::EdgeA {
        manifold.local_normal = rf.normal;
        manifold.local_point = rf.v1;
    } else {
        manifold.local_normal = polygon_b.normals[rf.i1];
        manifold.local_point = polygon_b.vertices[rf.i1];
    }

    let mut point_count = 0;
    for cp in clip_points2.iter().take(MAX_MANIFOLD_POINTS) {
        let separation = dot(rf.normal, cp.v - rf.v1);
        if separation <= c.radius {
            let mp = &mut manifold.points[point_count];
            if primary_axis.kind == AxisType::EdgeA {
                mp.local_point = c.xf.mul_t_vec(cp.v);
                mp.id = cp.id;
            } else {
                mp.local_point = cp.v;
                mp.id = cp.id.swapped();
            }
            point_count += 1;
        }
    }
    manifold.point_count = point_count;
    manifold
}

impl EpCollider {
    fn compute_edge_separation(&self) -> EpAxis {
        let mut axis = EpAxis {
            kind: AxisType::EdgeA,
            index: if self.front { 0 } else { 1 },
            separation: f32::MAX,
        };
        for i in 0..self.count_b {
            let s = dot(self.normal, self.vertices_b[i] - self.v1);
            if s < axis.separation {
                axis.separation = s;
            }
        }
        axis
    }

    fn compute_polygon_separation(&self) -> EpAxis {
        let mut axis = EpAxis {
            kind: AxisType::Unknown,
            index: usize::MAX,
            separation: -f32::MAX,
        };

        let perp = Vec2::new(-self.normal.y, self.normal.x);

        for i in 0..self.count_b {
            let n = -self.normals_b[i];

            let s1 = dot(n, self.vertices_b[i] - self.v1);
            let s2 = dot(n, self.vertices_b[i] - self.v2);
            let s = min(s1, s2);

            if s > self.radius {
                // No collision.
                return EpAxis {
                    kind: AxisType::EdgeB,
                    index: i,
                    separation: s,
                };
            }

            // Adjacency.
            if dot(n, perp) >= 0.0 {
                if dot(n - self.upper_limit, self.normal) < -ANGULAR_SLOP {
                    continue;
                }
            } else if dot(n - self.lower_limit, self.normal) < -ANGULAR_SLOP {
                continue;
            }

            if s > axis.separation {
                axis = EpAxis {
                    kind: AxisType::EdgeB,
                    index: i,
                    separation: s,
                };
            }
        }
        axis
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_regions_on_edge() {
        let e = EdgeShape::new(Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0)).expect("valid");
        let c = CircleShape::new(0.5, Vec2::ZERO).expect("valid");
        let face = collide_edge_and_circle(
            &e,
            &Transform::IDENTITY,
            &c,
            &Transform::from_angle(Vec2::new(0.0, 0.4), 0.0),
        );
        assert_eq!(face.point_count, 1);
        assert_eq!(face.kind, ManifoldType::FaceA);
        assert_eq!(face.local_normal, Vec2::new(0.0, 1.0));
        let corner = collide_edge_and_circle(
            &e,
            &Transform::IDENTITY,
            &c,
            &Transform::from_angle(Vec2::new(1.3, 0.1), 0.0),
        );
        assert_eq!(corner.point_count, 1);
        assert_eq!(corner.kind, ManifoldType::Circles);
        assert_eq!(corner.points[0].id.index_a, 1);
    }

    #[test]
    fn box_on_edge() {
        let e = EdgeShape::new(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0)).expect("valid");
        let b = PolygonShape::new_box(0.5, 0.5).expect("valid");
        let m = collide_edge_and_polygon(
            &e,
            &Transform::IDENTITY,
            &b,
            &Transform::from_angle(Vec2::new(0.0, 0.5), 0.0),
        );
        assert_eq!(m.point_count, 2);
        assert_eq!(m.kind, ManifoldType::FaceA);
        assert_eq!(m.local_normal, Vec2::new(0.0, 1.0));
        let none = collide_edge_and_polygon(
            &e,
            &Transform::IDENTITY,
            &b,
            &Transform::from_angle(Vec2::new(0.0, 0.6), 0.0),
        );
        assert_eq!(none.point_count, 0);
    }
}
