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

//! Chain shape (Box2D `b2ChainShape`): a sequence of edges sharing vertices.
//! The game never creates one (physics.md §3.9); kept for completeness.

use super::{EdgeShape, ShapeError};
use crate::collision::{Aabb, RayCastInput, RayCastOutput};
use crate::math::{Transform, Vec2, distance_squared, max_v, min_v};
use crate::settings::{LINEAR_SLOP, POLYGON_RADIUS};

/// A chain of edges, open or closed (loop).
#[derive(Clone, Debug, PartialEq)]
pub struct ChainShape {
    /// Skin radius ([`POLYGON_RADIUS`]).
    pub radius: f32,
    /// The vertices; a loop repeats the first vertex at the end.
    pub vertices: Vec<Vec2>,
    /// Ghost vertex before the first one.
    pub prev_vertex: Vec2,
    /// Ghost vertex after the last one.
    pub next_vertex: Vec2,
    /// True when `prev_vertex` is used.
    pub has_prev_vertex: bool,
    /// True when `next_vertex` is used.
    pub has_next_vertex: bool,
}

impl ChainShape {
    fn check(vertices: &[Vec2], min: usize) -> Result<(), ShapeError> {
        if vertices.len() < min {
            return Err(ShapeError::ChainVertexCount {
                count: vertices.len(),
                min,
            });
        }
        if vertices.iter().any(|v| !v.is_valid()) {
            return Err(ShapeError::NotFinite);
        }
        for i in 1..vertices.len() {
            if distance_squared(vertices[i - 1], vertices[i]) <= LINEAR_SLOP * LINEAR_SLOP {
                return Err(ShapeError::ChainVerticesTooClose {
                    index: i - 1,
                    next: i,
                });
            }
        }
        Ok(())
    }

    /// A closed loop through at least three vertices.
    pub fn new_loop(vertices: &[Vec2]) -> Result<Self, ShapeError> {
        Self::check(vertices, 3)?;
        let mut vs = vertices.to_vec();
        vs.push(vertices[0]);
        let count = vs.len();
        Ok(ChainShape {
            radius: POLYGON_RADIUS,
            prev_vertex: vs[count - 2],
            next_vertex: vs[1],
            has_prev_vertex: true,
            has_next_vertex: true,
            vertices: vs,
        })
    }

    /// An open chain through at least two vertices.
    pub fn new_chain(vertices: &[Vec2]) -> Result<Self, ShapeError> {
        Self::check(vertices, 2)?;
        Ok(ChainShape {
            radius: POLYGON_RADIUS,
            vertices: vertices.to_vec(),
            prev_vertex: Vec2::ZERO,
            next_vertex: Vec2::ZERO,
            has_prev_vertex: false,
            has_next_vertex: false,
        })
    }

    /// Sets the ghost vertex before the first vertex.
    pub fn set_prev_vertex(&mut self, v: Vec2) {
        self.prev_vertex = v;
        self.has_prev_vertex = true;
    }

    /// Sets the ghost vertex after the last vertex.
    pub fn set_next_vertex(&mut self, v: Vec2) {
        self.next_vertex = v;
        self.has_next_vertex = true;
    }

    /// Number of edges.
    pub fn child_count(&self) -> usize {
        self.vertices.len().saturating_sub(1)
    }

    /// Edge `index` with its neighbours as ghost vertices.
    pub fn child_edge(&self, index: usize) -> EdgeShape {
        let count = self.vertices.len();
        let (vertex0, has_vertex0) = if index > 0 {
            (self.vertices[index - 1], true)
        } else {
            (self.prev_vertex, self.has_prev_vertex)
        };
        let (vertex3, has_vertex3) = if index + 2 < count {
            (self.vertices[index + 2], true)
        } else {
            (self.next_vertex, self.has_next_vertex)
        };
        EdgeShape {
            radius: self.radius,
            vertex1: self.vertices[index],
            vertex2: self.vertices[index + 1],
            vertex0,
            vertex3,
            has_vertex0,
            has_vertex3,
        }
    }

    fn child_vertices(&self, child_index: usize) -> (Vec2, Vec2) {
        let i1 = child_index;
        let i2 = if child_index + 1 == self.vertices.len() {
            0
        } else {
            child_index + 1
        };
        (self.vertices[i1], self.vertices[i2])
    }

    pub(crate) fn ray_cast(
        &self,
        input: &RayCastInput,
        xf: &Transform,
        child_index: usize,
    ) -> Option<RayCastOutput> {
        let (v1, v2) = self.child_vertices(child_index);
        let mut edge = EdgeShape::new(v1, v2).ok()?;
        edge.radius = self.radius;
        edge.ray_cast(input, xf)
    }

    pub(crate) fn compute_aabb(&self, xf: &Transform, child_index: usize) -> Aabb {
        let (v1, v2) = self.child_vertices(child_index);
        let v1 = xf.mul_vec(v1);
        let v2 = xf.mul_vec(v2);
        Aabb::new(min_v(v1, v2), max_v(v1, v2))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_children_and_ghosts() {
        let c = ChainShape::new_loop(&[
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 1.0),
        ])
        .expect("valid");
        assert_eq!(c.child_count(), 3);
        let e0 = c.child_edge(0);
        assert!(e0.has_vertex0 && e0.has_vertex3);
        assert_eq!(e0.vertex0, Vec2::new(1.0, 1.0));
        assert_eq!(e0.vertex3, Vec2::new(1.0, 1.0));
        let open = ChainShape::new_chain(&[Vec2::ZERO, Vec2::new(1.0, 0.0)]).expect("ok");
        let e = open.child_edge(0);
        assert!(!e.has_vertex0 && !e.has_vertex3);
        assert!(ChainShape::new_chain(&[Vec2::ZERO, Vec2::new(0.001, 0.0)]).is_err());
    }
}
