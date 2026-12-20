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

//! GJK distance between two convex shapes (Box2D `b2Distance`).
//!
//! Rules: docs/specs/physics.md §4.3 D16 — every call starts from a fresh
//! single-vertex simplex (vertex 0 of each proxy); there is no simplex cache.

use crate::math::{Transform, Vec2, cross, cross_sv, cross_vs, distance as point_distance, dot};
use crate::settings::{MAX_GJK_ITERATIONS, MAX_POLYGON_VERTICES};
use crate::shapes::Shape;

/// The vertices and radius of one shape child, as seen by GJK.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceProxy {
    vertices: [Vec2; MAX_POLYGON_VERTICES],
    count: usize,
    /// Skin radius.
    pub radius: f32,
}

impl DistanceProxy {
    /// The proxy of child `index` of `shape`.
    pub fn new(shape: &Shape, index: usize) -> DistanceProxy {
        let mut vertices = [Vec2::ZERO; MAX_POLYGON_VERTICES];
        let (count, radius) = match shape {
            Shape::Circle(c) => {
                vertices[0] = c.position;
                (1, c.radius)
            }
            Shape::Polygon(p) => {
                vertices[..p.count].copy_from_slice(&p.vertices[..p.count]);
                (p.count, p.radius)
            }
            Shape::Chain(c) => {
                vertices[0] = c.vertices[index];
                vertices[1] = if index + 1 < c.vertices.len() {
                    c.vertices[index + 1]
                } else {
                    c.vertices[0]
                };
                (2, c.radius)
            }
            Shape::Edge(e) => {
                vertices[0] = e.vertex1;
                vertices[1] = e.vertex2;
                (2, e.radius)
            }
        };
        DistanceProxy {
            vertices,
            count,
            radius,
        }
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.count
    }

    /// Vertex `index`.
    pub fn vertex(&self, index: usize) -> Vec2 {
        self.vertices[index]
    }

    /// Index of the vertex farthest along `d`.
    pub fn support(&self, d: Vec2) -> usize {
        let mut best_index = 0;
        let mut best_value = dot(self.vertices[0], d);
        for i in 1..self.count {
            let value = dot(self.vertices[i], d);
            if value > best_value {
                best_index = i;
                best_value = value;
            }
        }
        best_index
    }
}

/// Input of [`distance`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceInput {
    /// First shape.
    pub proxy_a: DistanceProxy,
    /// Second shape.
    pub proxy_b: DistanceProxy,
    /// Transform of the first shape.
    pub transform_a: Transform,
    /// Transform of the second shape.
    pub transform_b: Transform,
    /// Account for the skin radii.
    pub use_radii: bool,
}

/// Output of [`distance`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DistanceOutput {
    /// Closest point on shape A.
    pub point_a: Vec2,
    /// Closest point on shape B.
    pub point_b: Vec2,
    /// Distance between the closest points.
    pub distance: f32,
    /// GJK iterations used.
    pub iterations: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct SimplexVertex {
    w_a: Vec2,
    w_b: Vec2,
    w: Vec2,
    a: f32,
    index_a: usize,
    index_b: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct Simplex {
    v: [SimplexVertex; 3],
    count: usize,
}

impl Simplex {
    /// Matches original behaviour (D16): always starts from vertex 0 of each proxy.
    fn start(
        proxy_a: &DistanceProxy,
        transform_a: &Transform,
        proxy_b: &DistanceProxy,
        transform_b: &Transform,
    ) -> Simplex {
        let mut s = Simplex::default();
        let w_a = transform_a.mul_vec(proxy_a.vertex(0));
        let w_b = transform_b.mul_vec(proxy_b.vertex(0));
        s.v[0] = SimplexVertex {
            w_a,
            w_b,
            w: w_b - w_a,
            a: 1.0,
            index_a: 0,
            index_b: 0,
        };
        s.count = 1;
        s
    }

    fn search_direction(&self) -> Vec2 {
        match self.count {
            1 => -self.v[0].w,
            2 => {
                let e12 = self.v[1].w - self.v[0].w;
                let sgn = cross(e12, -self.v[0].w);
                if sgn > 0.0 {
                    // Origin is left of e12.
                    cross_sv(1.0, e12)
                } else {
                    // Origin is right of e12.
                    cross_vs(e12, 1.0)
                }
            }
            _ => Vec2::ZERO,
        }
    }

    fn witness_points(&self) -> (Vec2, Vec2) {
        let [v1, v2, v3] = &self.v;
        match self.count {
            1 => (v1.w_a, v1.w_b),
            2 => (v1.a * v1.w_a + v2.a * v2.w_a, v1.a * v1.w_b + v2.a * v2.w_b),
            3 => {
                let p = v1.a * v1.w_a + v2.a * v2.w_a + v3.a * v3.w_a;
                (p, p)
            }
            _ => (Vec2::ZERO, Vec2::ZERO),
        }
    }

    /// Closest point on a segment, using barycentric coordinates.
    fn solve2(&mut self) {
        let w1 = self.v[0].w;
        let w2 = self.v[1].w;
        let e12 = w2 - w1;

        // w1 region
        let d12_2 = -dot(w1, e12);
        if d12_2 <= 0.0 {
            self.v[0].a = 1.0;
            self.count = 1;
            return;
        }

        // w2 region
        let d12_1 = dot(w2, e12);
        if d12_1 <= 0.0 {
            self.v[1].a = 1.0;
            self.count = 1;
            self.v[0] = self.v[1];
            return;
        }

        // Must be in the e12 region.
        let inv_d12 = 1.0 / (d12_1 + d12_2);
        self.v[0].a = d12_1 * inv_d12;
        self.v[1].a = d12_2 * inv_d12;
        self.count = 2;
    }

    /// Closest point on a triangle (vertex, edge or interior regions).
    fn solve3(&mut self) {
        let w1 = self.v[0].w;
        let w2 = self.v[1].w;
        let w3 = self.v[2].w;

        let e12 = w2 - w1;
        let w1e12 = dot(w1, e12);
        let w2e12 = dot(w2, e12);
        let d12_1 = w2e12;
        let d12_2 = -w1e12;

        let e13 = w3 - w1;
        let w1e13 = dot(w1, e13);
        let w3e13 = dot(w3, e13);
        let d13_1 = w3e13;
        let d13_2 = -w1e13;

        let e23 = w3 - w2;
        let w2e23 = dot(w2, e23);
        let w3e23 = dot(w3, e23);
        let d23_1 = w3e23;
        let d23_2 = -w2e23;

        let n123 = cross(e12, e13);
        let d123_1 = n123 * cross(w2, w3);
        let d123_2 = n123 * cross(w3, w1);
        let d123_3 = n123 * cross(w1, w2);

        // w1 region
        if d12_2 <= 0.0 && d13_2 <= 0.0 {
            self.v[0].a = 1.0;
            self.count = 1;
            return;
        }

        // e12
        if d12_1 > 0.0 && d12_2 > 0.0 && d123_3 <= 0.0 {
            let inv_d12 = 1.0 / (d12_1 + d12_2);
            self.v[0].a = d12_1 * inv_d12;
            self.v[1].a = d12_2 * inv_d12;
            self.count = 2;
            return;
        }

        // e13
        if d13_1 > 0.0 && d13_2 > 0.0 && d123_2 <= 0.0 {
            let inv_d13 = 1.0 / (d13_1 + d13_2);
            self.v[0].a = d13_1 * inv_d13;
            self.v[2].a = d13_2 * inv_d13;
            self.count = 2;
            self.v[1] = self.v[2];
            return;
        }

        // w2 region
        if d12_1 <= 0.0 && d23_2 <= 0.0 {
            self.v[1].a = 1.0;
            self.count = 1;
            self.v[0] = self.v[1];
            return;
        }

        // w3 region
        if d13_1 <= 0.0 && d23_1 <= 0.0 {
            self.v[2].a = 1.0;
            self.count = 1;
            self.v[0] = self.v[2];
            return;
        }

        // e23
        if d23_1 > 0.0 && d23_2 > 0.0 && d123_1 <= 0.0 {
            let inv_d23 = 1.0 / (d23_1 + d23_2);
            self.v[1].a = d23_1 * inv_d23;
            self.v[2].a = d23_2 * inv_d23;
            self.count = 2;
            self.v[0] = self.v[2];
            return;
        }

        // Must be in triangle123.
        let inv_d123 = 1.0 / (d123_1 + d123_2 + d123_3);
        self.v[0].a = d123_1 * inv_d123;
        self.v[1].a = d123_2 * inv_d123;
        self.v[2].a = d123_3 * inv_d123;
        self.count = 3;
    }
}

/// Closest points and distance between two convex shapes.
pub fn distance(input: &DistanceInput) -> DistanceOutput {
    let proxy_a = &input.proxy_a;
    let proxy_b = &input.proxy_b;
    let transform_a = input.transform_a;
    let transform_b = input.transform_b;

    let mut simplex = Simplex::start(proxy_a, &transform_a, proxy_b, &transform_b);

    // Vertices of the last simplex, to detect duplicates and prevent cycling.
    let mut save_a = [0usize; 3];
    let mut save_b = [0usize; 3];

    let mut iter = 0;
    while iter < MAX_GJK_ITERATIONS {
        let save_count = simplex.count;
        for i in 0..save_count {
            save_a[i] = simplex.v[i].index_a;
            save_b[i] = simplex.v[i].index_b;
        }

        match simplex.count {
            2 => simplex.solve2(),
            3 => simplex.solve3(),
            _ => {}
        }

        // With three points the origin is inside the triangle.
        if simplex.count == 3 {
            break;
        }

        let d = simplex.search_direction();

        // Ensure the search direction is numerically fit.
        if d.length_squared() < f32::EPSILON * f32::EPSILON {
            // The origin is probably on a segment or in a triangle: overlapped.
            break;
        }

        // Tentative new simplex vertex from the support points.
        let index_a = proxy_a.support(transform_a.q.mul_t_vec(-d));
        let w_a = transform_a.mul_vec(proxy_a.vertex(index_a));
        let index_b = proxy_b.support(transform_b.q.mul_t_vec(d));
        let w_b = transform_b.mul_vec(proxy_b.vertex(index_b));
        let vertex = SimplexVertex {
            w_a,
            w_b,
            w: w_b - w_a,
            a: 0.0,
            index_a,
            index_b,
        };

        iter += 1;

        // A repeated support point is the main termination criterion.
        let duplicate = (0..save_count).any(|i| index_a == save_a[i] && index_b == save_b[i]);
        if duplicate {
            break;
        }

        simplex.v[simplex.count] = vertex;
        simplex.count += 1;
    }

    let (point_a, point_b) = simplex.witness_points();
    let mut output = DistanceOutput {
        point_a,
        point_b,
        distance: point_distance(point_a, point_b),
        iterations: iter,
    };

    if input.use_radii {
        let r_a = proxy_a.radius;
        let r_b = proxy_b.radius;
        if output.distance > r_a + r_b && output.distance > f32::EPSILON {
            // Still apart: move the witness points to the surfaces.
            output.distance -= r_a + r_b;
            let mut normal = output.point_b - output.point_a;
            normal.normalize();
            output.point_a += r_a * normal;
            output.point_b -= r_b * normal;
        } else {
            // Overlapping once the radii count: meet in the middle.
            let p = 0.5 * (output.point_a + output.point_b);
            output.point_a = p;
            output.point_b = p;
            output.distance = 0.0;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{CircleShape, PolygonShape};

    #[test]
    fn distance_between_boxes() {
        let a = Shape::Polygon(PolygonShape::new_box(0.5, 0.5).expect("valid"));
        let b = Shape::Polygon(PolygonShape::new_box(0.5, 0.5).expect("valid"));
        let input = DistanceInput {
            proxy_a: DistanceProxy::new(&a, 0),
            proxy_b: DistanceProxy::new(&b, 0),
            transform_a: Transform::IDENTITY,
            transform_b: Transform::from_angle(Vec2::new(3.0, 0.0), 0.0),
            use_radii: false,
        };
        let out = distance(&input);
        assert!((out.distance - 2.0).abs() < 1e-5);
        let with_radii = distance(&DistanceInput {
            use_radii: true,
            ..input
        });
        assert!((with_radii.distance - (2.0 - 0.02)).abs() < 1e-5);
    }

    #[test]
    fn overlapping_circles_have_zero_distance() {
        let a = Shape::Circle(CircleShape::new(1.0, Vec2::ZERO).expect("valid"));
        let input = DistanceInput {
            proxy_a: DistanceProxy::new(&a, 0),
            proxy_b: DistanceProxy::new(&a, 0),
            transform_a: Transform::IDENTITY,
            transform_b: Transform::from_angle(Vec2::new(1.5, 0.0), 0.0),
            use_radii: true,
        };
        assert_eq!(distance(&input).distance, 0.0);
    }
}
