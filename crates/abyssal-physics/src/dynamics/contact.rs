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

//! Contacts between two fixture children (Box2D `b2Contact` and its
//! per-shape-pair subclasses).
//!
//! Rules: docs/specs/physics.md §4.5 D25 (re-enabled on every update), D26
//! (which fixture becomes A); the update with begin/separation events and
//! vetoes (D23, D24) is in [`crate::World`].

use super::arena::{BodyHandle, ContactHandle, FixtureHandle};
use crate::collision::Manifold;
use crate::collision::collide_circle::{collide_circles, collide_polygon_and_circle};
use crate::collision::collide_edge::{collide_edge_and_circle, collide_edge_and_polygon};
use crate::collision::collide_polygon::collide_polygons;
use crate::math::Transform;
use crate::shapes::{Shape, ShapeType};

/// Friction mixing: √(f₁·f₂).
#[inline]
pub fn mix_friction(friction1: f32, friction2: f32) -> f32 {
    (friction1 * friction2).sqrt()
}

/// Restitution mixing: max(r₁, r₂).
#[inline]
pub fn mix_restitution(restitution1: f32, restitution2: f32) -> f32 {
    if restitution1 > restitution2 {
        restitution1
    } else {
        restitution2
    }
}

/// Decides fixture order for a shape-type pair: `Some(false)` keeps the order,
/// `Some(true)` swaps it, `None` means the pair never collides (e.g. two edges).
///
/// The supported pairs are circle–circle, polygon–circle, polygon–polygon,
/// edge–circle, edge–polygon, chain–circle and chain–polygon, with the first
/// type as fixture A (D26).
pub(crate) fn pair_order(type_a: ShapeType, type_b: ShapeType) -> Option<bool> {
    fn primary(a: ShapeType, b: ShapeType) -> bool {
        use ShapeType::*;
        matches!(
            (a, b),
            (Circle, Circle)
                | (Polygon, Circle)
                | (Polygon, Polygon)
                | (Edge, Circle)
                | (Edge, Polygon)
                | (Chain, Circle)
                | (Chain, Polygon)
        )
    }
    if primary(type_a, type_b) {
        Some(false)
    } else if primary(type_b, type_a) {
        Some(true)
    } else {
        None
    }
}

/// A contact between two fixture children whose fat AABBs overlap.
#[derive(Clone, Debug)]
pub struct Contact {
    pub(crate) fixture_a: FixtureHandle,
    pub(crate) fixture_b: FixtureHandle,
    pub(crate) index_a: usize,
    pub(crate) index_b: usize,
    pub(crate) body_a: BodyHandle,
    pub(crate) body_b: BodyHandle,
    pub(crate) manifold: Manifold,
    pub(crate) island_flag: bool,
    pub(crate) touching: bool,
    pub(crate) enabled: bool,
    pub(crate) filter_flag: bool,
    pub(crate) friction: f32,
    pub(crate) restitution: f32,
    pub(crate) tangent_speed: f32,
    /// World contact list links (newest at the head).
    pub(crate) prev: Option<ContactHandle>,
    pub(crate) next: Option<ContactHandle>,
}

impl Contact {
    /// Fixture A.
    pub fn fixture_a(&self) -> FixtureHandle {
        self.fixture_a
    }

    /// Fixture B.
    pub fn fixture_b(&self) -> FixtureHandle {
        self.fixture_b
    }

    /// Child index on fixture A.
    pub fn child_index_a(&self) -> usize {
        self.index_a
    }

    /// Child index on fixture B.
    pub fn child_index_b(&self) -> usize {
        self.index_b
    }

    /// Body of fixture A.
    pub fn body_a(&self) -> BodyHandle {
        self.body_a
    }

    /// Body of fixture B.
    pub fn body_b(&self) -> BodyHandle {
        self.body_b
    }

    /// The local manifold.
    pub fn manifold(&self) -> &Manifold {
        &self.manifold
    }

    /// Touching (has manifold points, or sensor overlap) and not vetoed?
    pub fn is_touching(&self) -> bool {
        self.touching
    }

    /// Enabled for this step?
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Mixed friction.
    pub fn friction(&self) -> f32 {
        self.friction
    }

    /// Mixed restitution.
    pub fn restitution(&self) -> f32 {
        self.restitution
    }

    /// Tangent speed (conveyor belts); 0 unless set.
    pub fn tangent_speed(&self) -> f32 {
        self.tangent_speed
    }

    /// The next (older) contact in the world list.
    pub fn next(&self) -> Option<ContactHandle> {
        self.next
    }
}

/// Runs the narrow phase for a supported shape pair (fixture A first).
pub(crate) fn evaluate(
    shape_a: &Shape,
    index_a: usize,
    xf_a: &Transform,
    shape_b: &Shape,
    xf_b: &Transform,
) -> Manifold {
    match (shape_a, shape_b) {
        (Shape::Circle(a), Shape::Circle(b)) => collide_circles(a, xf_a, b, xf_b),
        (Shape::Polygon(a), Shape::Circle(b)) => collide_polygon_and_circle(a, xf_a, b, xf_b),
        (Shape::Polygon(a), Shape::Polygon(b)) => collide_polygons(a, xf_a, b, xf_b),
        (Shape::Edge(a), Shape::Circle(b)) => collide_edge_and_circle(a, xf_a, b, xf_b),
        (Shape::Edge(a), Shape::Polygon(b)) => collide_edge_and_polygon(a, xf_a, b, xf_b),
        (Shape::Chain(a), Shape::Circle(b)) => {
            let edge = a.child_edge(index_a);
            collide_edge_and_circle(&edge, xf_a, b, xf_b)
        }
        (Shape::Chain(a), Shape::Polygon(b)) => {
            let edge = a.child_edge(index_a);
            collide_edge_and_polygon(&edge, xf_a, b, xf_b)
        }
        _ => Manifold::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_type_becomes_fixture_a() {
        use ShapeType::*;
        assert_eq!(pair_order(Circle, Polygon), Some(true));
        assert_eq!(pair_order(Polygon, Circle), Some(false));
        assert_eq!(pair_order(Polygon, Edge), Some(true));
        assert_eq!(pair_order(Edge, Polygon), Some(false));
        assert_eq!(pair_order(Circle, Chain), Some(true));
        assert_eq!(pair_order(Edge, Edge), None);
        assert_eq!(pair_order(Chain, Edge), None);
    }

    #[test]
    fn mixing() {
        assert_eq!(mix_friction(0.25, 1.0), 0.5);
        assert_eq!(mix_restitution(0.1, 0.3), 0.3);
    }
}
