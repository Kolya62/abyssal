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

//! Collision shapes (Box2D `b2Shape` and its subclasses) as one enum.
//!
//! Rules: docs/specs/physics.md §3.1 (rectangles, capsules, mass), §4.3 D11
//! (polygon vertex order) and D12/D13 (mass sums, in `dynamics::body`).

mod chain;
mod circle;
mod edge;
mod polygon;

pub use chain::ChainShape;
pub use circle::CircleShape;
pub use edge::EdgeShape;
pub use polygon::PolygonShape;

use crate::collision::{Aabb, RayCastInput, RayCastOutput};
use crate::math::{Transform, Vec2};

/// Mass properties of a shape (or body).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MassData {
    /// Mass in kilograms.
    pub mass: f32,
    /// Centre of mass relative to the shape origin.
    pub center: Vec2,
    /// Rotational inertia about the shape origin.
    pub inertia: f32,
}

/// Shape type; the order (circle < edge < polygon < chain) decides which
/// fixture becomes contact fixture A (physics.md D26).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShapeType {
    /// [`CircleShape`].
    Circle = 0,
    /// [`EdgeShape`].
    Edge = 1,
    /// [`PolygonShape`].
    Polygon = 2,
    /// [`ChainShape`].
    Chain = 3,
}

/// Errors raised while building shapes from (possibly untrusted) data.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ShapeError {
    /// A polygon needs 3 to 8 vertices.
    #[error("a polygon needs 3 to {max} vertices, got {count}")]
    PolygonVertexCount {
        /// Vertices given.
        count: usize,
        /// The limit.
        max: usize,
    },
    /// The convex hull of the vertices has fewer than three points.
    #[error("the polygon is degenerate (its hull has fewer than 3 vertices)")]
    DegeneratePolygon,
    /// A polygon edge has (almost) zero length or the area is not positive.
    #[error("the polygon has a zero-length edge or no area")]
    ZeroAreaPolygon,
    /// A vertex coordinate or radius is NaN or infinite.
    #[error("a shape coordinate is not finite")]
    NotFinite,
    /// A chain needs at least two (open) or three (loop) vertices.
    #[error("a chain needs at least {min} vertices, got {count}")]
    ChainVertexCount {
        /// Vertices given.
        count: usize,
        /// The minimum.
        min: usize,
    },
    /// Two consecutive chain vertices are closer than the linear slop.
    #[error("chain vertices {index} and {next} are too close together")]
    ChainVerticesTooClose {
        /// First vertex index.
        index: usize,
        /// Second vertex index.
        next: usize,
    },
    /// A radius is negative.
    #[error("a shape radius is negative")]
    NegativeRadius,
}

/// A collision shape.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A solid circle.
    Circle(CircleShape),
    /// A line segment with optional ghost vertices.
    Edge(EdgeShape),
    /// A convex polygon.
    Polygon(PolygonShape),
    /// A chain of edges.
    Chain(ChainShape),
}

impl Shape {
    /// The shape type.
    pub fn shape_type(&self) -> ShapeType {
        match self {
            Shape::Circle(_) => ShapeType::Circle,
            Shape::Edge(_) => ShapeType::Edge,
            Shape::Polygon(_) => ShapeType::Polygon,
            Shape::Chain(_) => ShapeType::Chain,
        }
    }

    /// The skin radius (circle radius, or the polygon radius for the others).
    pub fn radius(&self) -> f32 {
        match self {
            Shape::Circle(s) => s.radius,
            Shape::Edge(s) => s.radius,
            Shape::Polygon(s) => s.radius,
            Shape::Chain(s) => s.radius,
        }
    }

    /// Number of children (broad-phase proxies): edges of a chain, else 1.
    pub fn child_count(&self) -> usize {
        match self {
            Shape::Chain(s) => s.child_count(),
            _ => 1,
        }
    }

    /// True when the world point is inside the shape.
    pub fn test_point(&self, xf: &Transform, p: Vec2) -> bool {
        match self {
            Shape::Circle(s) => s.test_point(xf, p),
            Shape::Polygon(s) => s.test_point(xf, p),
            Shape::Edge(_) | Shape::Chain(_) => false,
        }
    }

    /// Casts a ray against one child.
    pub fn ray_cast(
        &self,
        input: &RayCastInput,
        xf: &Transform,
        child_index: usize,
    ) -> Option<RayCastOutput> {
        match self {
            Shape::Circle(s) => s.ray_cast(input, xf),
            Shape::Edge(s) => s.ray_cast(input, xf),
            Shape::Polygon(s) => s.ray_cast(input, xf),
            Shape::Chain(s) => s.ray_cast(input, xf, child_index),
        }
    }

    /// The bounding box of one child.
    pub fn compute_aabb(&self, xf: &Transform, child_index: usize) -> Aabb {
        match self {
            Shape::Circle(s) => s.compute_aabb(xf),
            Shape::Edge(s) => s.compute_aabb(xf),
            Shape::Polygon(s) => s.compute_aabb(xf),
            Shape::Chain(s) => s.compute_aabb(xf, child_index),
        }
    }

    /// Mass properties for the given density.
    pub fn compute_mass(&self, density: f32) -> MassData {
        match self {
            Shape::Circle(s) => s.compute_mass(density),
            Shape::Edge(s) => s.compute_mass(),
            Shape::Polygon(s) => s.compute_mass(density),
            Shape::Chain(_) => MassData::default(),
        }
    }
}

impl From<CircleShape> for Shape {
    fn from(s: CircleShape) -> Self {
        Shape::Circle(s)
    }
}

impl From<EdgeShape> for Shape {
    fn from(s: EdgeShape) -> Self {
        Shape::Edge(s)
    }
}

impl From<PolygonShape> for Shape {
    fn from(s: PolygonShape) -> Self {
        Shape::Polygon(s)
    }
}

impl From<ChainShape> for Shape {
    fn from(s: ChainShape) -> Self {
        Shape::Chain(s)
    }
}
