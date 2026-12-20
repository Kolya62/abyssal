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

//! Convex polygon shape (Box2D `b2PolygonShape`) with the original's vertex
//! ordering.
//!
//! Rules: docs/specs/physics.md §3.1 (rectangles), §4.3 D11 (hull for four or
//! more vertices including rectangles, triangles only made counter-clockwise,
//! no welding).

use super::{MassData, ShapeError};
use crate::collision::{Aabb, RayCastInput, RayCastOutput};
use crate::math::{Transform, Vec2, cross, cross_vs, dot, max_v, min_v};
use crate::settings::{MAX_POLYGON_VERTICES, POLYGON_RADIUS};

/// A convex polygon with counter-clockwise vertices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolygonShape {
    /// Skin radius ([`POLYGON_RADIUS`]).
    pub radius: f32,
    /// Area centroid.
    pub centroid: Vec2,
    /// Vertices; only the first `count` are valid.
    pub vertices: [Vec2; MAX_POLYGON_VERTICES],
    /// Outward edge normals; normal `i` belongs to the edge from vertex `i` to `i + 1`.
    pub normals: [Vec2; MAX_POLYGON_VERTICES],
    /// Number of vertices.
    pub count: usize,
}

impl PolygonShape {
    /// Builds a polygon from 3–8 points.
    ///
    /// Matches original behaviour (D11): with four or more points the convex hull
    /// is taken (gift wrap starting at the greatest x, lowest y on ties, going
    /// counter-clockwise, keeping the farther of collinear points); a triangle is
    /// only reversed when it is clockwise. Points are never welded.
    pub fn new(points: &[Vec2]) -> Result<Self, ShapeError> {
        let count = points.len();
        if !(3..=MAX_POLYGON_VERTICES).contains(&count) {
            return Err(ShapeError::PolygonVertexCount {
                count,
                max: MAX_POLYGON_VERTICES,
            });
        }
        if points.iter().any(|p| !p.is_valid()) {
            return Err(ShapeError::NotFinite);
        }

        let mut vertices = [Vec2::ZERO; MAX_POLYGON_VERTICES];
        let m;
        if count == 3 {
            vertices[..3].copy_from_slice(points);
            // Matches original behaviour (D11): signed area accumulated vertex
            // by vertex (+ xᵢ·yᵢ₊₁, then − yᵢ·xᵢ₊₁), halved; a triangle whose
            // area is not positive (clockwise or degenerate) is reversed as a
            // whole list.
            let mut area = 0.0f32;
            for i in 0..3 {
                let j = (i + 1) % 3;
                area += points[i].x * points[j].y;
                area -= points[i].y * points[j].x;
            }
            area /= 2.0;
            if area.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                vertices[..3].reverse();
            }
            m = 3;
        } else {
            let hull = gift_wrap(points)?;
            m = hull.len();
            for (i, &index) in hull.iter().enumerate() {
                vertices[i] = points[index];
            }
        }

        let mut normals = [Vec2::ZERO; MAX_POLYGON_VERTICES];
        for i in 0..m {
            let i2 = if i + 1 < m { i + 1 } else { 0 };
            let edge = vertices[i2] - vertices[i];
            if edge.length_squared() <= f32::EPSILON * f32::EPSILON {
                return Err(ShapeError::ZeroAreaPolygon);
            }
            let mut n = cross_vs(edge, 1.0);
            n.normalize_unguarded();
            normals[i] = n;
        }

        let centroid = compute_centroid(&vertices[..m])?;
        Ok(PolygonShape {
            radius: POLYGON_RADIUS,
            centroid,
            vertices,
            normals,
            count: m,
        })
    }

    /// The rectangle with half-widths `hx`, `hy` centred on the body origin,
    /// built from the corners (−,−), (+,−), (+,+), (−,+) and passed through the
    /// hull step (physics.md §3.1), so it starts at the (+,−) corner.
    pub fn new_box(hx: f32, hy: f32) -> Result<Self, ShapeError> {
        Self::new(&[
            Vec2::new(-hx, -hy),
            Vec2::new(hx, -hy),
            Vec2::new(hx, hy),
            Vec2::new(-hx, hy),
        ])
    }

    /// A rectangle rotated by `angle` and moved to `center` before the hull step.
    ///
    /// UNVERIFIED: the corner transform uses Box2D's `b2Mul(xf, v)` expression;
    /// the original's helper may round differently in the last bit.
    pub fn new_oriented_box(
        hx: f32,
        hy: f32,
        center: Vec2,
        angle: f32,
    ) -> Result<Self, ShapeError> {
        let xf = Transform::from_angle(center, angle);
        Self::new(&[
            xf.mul_vec(Vec2::new(-hx, -hy)),
            xf.mul_vec(Vec2::new(hx, -hy)),
            xf.mul_vec(Vec2::new(hx, hy)),
            xf.mul_vec(Vec2::new(-hx, hy)),
        ])
    }

    /// The valid vertices.
    pub fn vertices(&self) -> &[Vec2] {
        &self.vertices[..self.count]
    }

    /// The valid normals.
    pub fn normals(&self) -> &[Vec2] {
        &self.normals[..self.count]
    }

    pub(crate) fn test_point(&self, xf: &Transform, p: Vec2) -> bool {
        let p_local = xf.q.mul_t_vec(p - xf.p);
        for i in 0..self.count {
            if dot(self.normals[i], p_local - self.vertices[i]) > 0.0 {
                return false;
            }
        }
        true
    }

    pub(crate) fn ray_cast(&self, input: &RayCastInput, xf: &Transform) -> Option<RayCastOutput> {
        // Put the ray into the polygon's frame of reference.
        let p1 = xf.q.mul_t_vec(input.p1 - xf.p);
        let p2 = xf.q.mul_t_vec(input.p2 - xf.p);
        let d = p2 - p1;

        let mut lower = 0.0f32;
        let mut upper = input.max_fraction;
        let mut index = None;

        for i in 0..self.count {
            let numerator = dot(self.normals[i], self.vertices[i] - p1);
            let denominator = dot(self.normals[i], d);
            if denominator == 0.0 {
                if numerator < 0.0 {
                    return None;
                }
            } else if denominator < 0.0 && numerator < lower * denominator {
                // The segment enters this half-space.
                lower = numerator / denominator;
                index = Some(i);
            } else if denominator > 0.0 && numerator < upper * denominator {
                // The segment exits this half-space.
                upper = numerator / denominator;
            }
            if upper < lower {
                return None;
            }
        }

        index.map(|i| RayCastOutput {
            normal: xf.q.mul_vec(self.normals[i]),
            fraction: lower,
        })
    }

    pub(crate) fn compute_aabb(&self, xf: &Transform) -> Aabb {
        let mut lower = xf.mul_vec(self.vertices[0]);
        let mut upper = lower;
        for i in 1..self.count {
            let v = xf.mul_vec(self.vertices[i]);
            lower = min_v(lower, v);
            upper = max_v(upper, v);
        }
        let r = Vec2::new(self.radius, self.radius);
        Aabb::new(lower - r, upper + r)
    }

    pub(crate) fn compute_mass(&self, density: f32) -> MassData {
        let mut center = Vec2::ZERO;
        let mut area = 0.0f32;
        let mut inertia = 0.0f32;

        // Reference point for the triangle fan: the vertex average.
        let mut s = Vec2::ZERO;
        for i in 0..self.count {
            s += self.vertices[i];
        }
        s *= 1.0 / self.count as f32;

        let k_inv3 = 1.0f32 / 3.0;

        for i in 0..self.count {
            let e1 = self.vertices[i] - s;
            let e2 = if i + 1 < self.count {
                self.vertices[i + 1] - s
            } else {
                self.vertices[0] - s
            };
            let d = cross(e1, e2);
            let triangle_area = 0.5 * d;
            area += triangle_area;

            center += triangle_area * k_inv3 * (e1 + e2);

            let (ex1, ey1) = (e1.x, e1.y);
            let (ex2, ey2) = (e2.x, e2.y);
            let intx2 = ex1 * ex1 + ex2 * ex1 + ex2 * ex2;
            let inty2 = ey1 * ey1 + ey2 * ey1 + ey2 * ey2;
            inertia += (0.25 * k_inv3 * d) * (intx2 + inty2);
        }

        let mass = density * area;
        center *= 1.0 / area;
        let mass_center = center + s;
        let mut i_origin = density * inertia;
        // Shift to the centre of mass, then to the body origin.
        i_origin += mass * (dot(mass_center, mass_center) - dot(center, center));
        MassData {
            mass,
            center: mass_center,
            inertia: i_origin,
        }
    }
}

/// Gift-wrapping hull; returns indices into `ps` in counter-clockwise order.
fn gift_wrap(ps: &[Vec2]) -> Result<Vec<usize>, ShapeError> {
    let n = ps.len();
    // Find the right-most point (lowest y on ties).
    let mut i0 = 0;
    let mut x0 = ps[0].x;
    for (i, p) in ps.iter().enumerate().skip(1) {
        let x = p.x;
        if x > x0 || (x == x0 && p.y < ps[i0].y) {
            i0 = i;
            x0 = x;
        }
    }

    let mut hull: Vec<usize> = Vec::with_capacity(n);
    let mut ih = i0;
    loop {
        // Duplicate points (never welded) could make the walk cycle; a hull
        // cannot have more vertices than input points.
        if hull.len() >= n {
            return Err(ShapeError::DegeneratePolygon);
        }
        hull.push(ih);
        let current = ps[ih];
        let mut ie = 0;
        for j in 1..n {
            if ie == ih {
                ie = j;
                continue;
            }
            let r = ps[ie] - current;
            let v = ps[j] - current;
            let c = cross(r, v);
            if c < 0.0 {
                ie = j;
            }
            // Collinearity check: keep the farther point.
            if c == 0.0 && v.length_squared() > r.length_squared() {
                ie = j;
            }
        }
        ih = ie;
        if ie == i0 {
            break;
        }
    }
    if hull.len() < 3 {
        return Err(ShapeError::DegeneratePolygon);
    }
    Ok(hull)
}

fn compute_centroid(vs: &[Vec2]) -> Result<Vec2, ShapeError> {
    let count = vs.len();
    let mut c = Vec2::ZERO;
    let mut area = 0.0f32;

    let mut p_ref = Vec2::ZERO;
    for &v in vs {
        p_ref += v;
    }
    p_ref *= 1.0 / count as f32;

    let inv3 = 1.0f32 / 3.0;
    for i in 0..count {
        let p1 = p_ref;
        let p2 = vs[i];
        let p3 = if i + 1 < count { vs[i + 1] } else { vs[0] };
        let e1 = p2 - p1;
        let e2 = p3 - p1;
        let d = cross(e1, e2);
        let triangle_area = 0.5 * d;
        area += triangle_area;
        c += triangle_area * inv3 * (p1 + p2 + p3);
    }
    if area <= f32::EPSILON {
        return Err(ShapeError::ZeroAreaPolygon);
    }
    c *= 1.0 / area;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_vertex_order_after_hull() {
        let p = PolygonShape::new_box(1.0, 0.5).expect("valid");
        assert_eq!(p.count, 4);
        assert_eq!(
            p.vertices(),
            &[
                Vec2::new(1.0, -0.5),
                Vec2::new(1.0, 0.5),
                Vec2::new(-1.0, 0.5),
                Vec2::new(-1.0, -0.5),
            ]
        );
        assert_eq!(
            p.normals(),
            &[
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(-1.0, 0.0),
                Vec2::new(0.0, -1.0),
            ]
        );
        assert_eq!(p.centroid, Vec2::ZERO);
    }

    #[test]
    fn factory_rectangle_order_d11() {
        let p = PolygonShape::new(&[
            Vec2::new(-2.0, -1.0),
            Vec2::new(2.0, -1.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(-2.0, 1.0),
        ])
        .expect("valid");
        assert_eq!(
            p.vertices(),
            &[
                Vec2::new(2.0, -1.0),
                Vec2::new(2.0, 1.0),
                Vec2::new(-2.0, 1.0),
                Vec2::new(-2.0, -1.0),
            ]
        );
        // Start vertex: greatest x, then smaller y, then the earlier index.
        let p = PolygonShape::new(&[
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(0.5, 0.5),
        ])
        .expect("valid");
        assert_eq!(p.vertices()[0], Vec2::new(1.0, 0.0));
        assert_eq!(p.count, 4);
    }

    #[test]
    fn degenerate_triangle_is_reversed_then_rejected() {
        // Zero area: reversed (area not > 0), then refused by the centroid check.
        let flat = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
        ];
        assert_eq!(PolygonShape::new(&flat), Err(ShapeError::ZeroAreaPolygon));
    }

    #[test]
    fn triangle_is_made_counter_clockwise_without_hull() {
        // Counter-clockwise triangle starting at a vertex that is not the max-x one:
        // order kept.
        let ccw = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
        ];
        let p = PolygonShape::new(&ccw).expect("valid");
        assert_eq!(p.vertices(), &ccw);
        // Clockwise: reversed.
        let cw = [
            Vec2::new(0.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(1.0, 0.0),
        ];
        let p = PolygonShape::new(&cw).expect("valid");
        assert_eq!(
            p.vertices(),
            &[
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(0.0, 0.0)
            ]
        );
    }

    #[test]
    fn hull_drops_interior_and_collinear_points_without_welding() {
        let pts = [
            Vec2::new(-1.0, -1.0),
            Vec2::new(0.0, -1.0), // collinear on the bottom edge
            Vec2::new(1.0, -1.0),
            Vec2::new(0.0, 0.0), // interior
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ];
        let p = PolygonShape::new(&pts).expect("valid");
        assert_eq!(p.count, 4);
        assert_eq!(p.vertices()[0], Vec2::new(1.0, -1.0));
        // Points 0.001 apart are kept (Box2D would weld them).
        let close = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(0.999, 1.001),
            Vec2::new(0.0, 1.0),
        ];
        let p = PolygonShape::new(&close).expect("valid");
        assert_eq!(p.count, 5);
    }

    #[test]
    fn degenerate_polygons_are_errors() {
        assert!(PolygonShape::new(&[Vec2::ZERO, Vec2::new(1.0, 0.0)]).is_err());
        let line = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(3.0, 0.0),
        ];
        assert!(PolygonShape::new(&line).is_err());
        let dup = [
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(0.0, 0.0),
        ];
        // Must terminate (error or a valid hull), never loop forever.
        let _ = PolygonShape::new(&dup);
        assert!(PolygonShape::new(&[Vec2::ZERO; 9]).is_err());
        assert!(
            PolygonShape::new(&[Vec2::ZERO, Vec2::new(f32::NAN, 0.0), Vec2::new(0.0, 1.0)])
                .is_err()
        );
    }

    #[test]
    fn box_mass() {
        let p = PolygonShape::new_box(1.0, 0.5).expect("valid");
        let m = p.compute_mass(10.0);
        assert!((m.mass - 20.0).abs() < 1e-5);
        assert!(m.center.x.abs() < 1e-6 && m.center.y.abs() < 1e-6);
        // I = m (w² + h²) / 12 with w = 2, h = 1.
        assert!((m.inertia - 20.0 * 5.0 / 12.0).abs() < 1e-4);

        let off = PolygonShape::new_oriented_box(0.5, 0.5, Vec2::new(2.0, 0.0), 0.0).expect("ok");
        let m = off.compute_mass(1.0);
        assert!((m.center.x - 2.0).abs() < 1e-6);
        assert!((m.inertia - (1.0 / 6.0 + 4.0)).abs() < 1e-4);
    }

    #[test]
    fn test_point_and_ray() {
        let p = PolygonShape::new_box(1.0, 1.0).expect("valid");
        assert!(p.test_point(&Transform::IDENTITY, Vec2::new(0.5, 0.5)));
        assert!(!p.test_point(&Transform::IDENTITY, Vec2::new(1.5, 0.5)));
        let hit = p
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
