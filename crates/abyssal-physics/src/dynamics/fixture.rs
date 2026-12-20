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

//! Fixtures (Box2D `b2Fixture`): a shape attached to a body, with material
//! and collision filter.
//!
//! Rules: docs/specs/physics.md §2.2 (filter rule, 32-bit categories), §4.2 D9
//! (proxy AABBs are creation-time copies).

use super::arena::BodyHandle;
use crate::collision::Aabb;
use crate::shapes::{MassData, Shape};

/// Category bits meaning "every category" (31 low bits, physics.md §2.1).
pub const CATEGORY_ALL: u32 = 0x7FFF_FFFF;

/// Collision filter of a fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Categories this fixture belongs to.
    pub categories: u32,
    /// Categories this fixture collides with.
    pub mask: u32,
    /// Collision group: fixtures with the same non-zero group always collide
    /// (positive) or never collide (negative).
    pub group: i16,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            categories: 0x0001,
            mask: CATEGORY_ALL,
            group: 0,
        }
    }
}

impl Filter {
    /// The group and category/mask rules of physics.md §2.2 (steps 3–4).
    pub fn should_collide(&self, other: &Filter) -> bool {
        if self.group == other.group && self.group != 0 {
            return self.group > 0;
        }
        (self.mask & other.categories) != 0 && (self.categories & other.mask) != 0
    }
}

/// Everything needed to create a fixture.
#[derive(Clone, Debug, PartialEq)]
pub struct FixtureDef {
    /// The shape (in body coordinates).
    pub shape: Shape,
    /// Friction coefficient.
    pub friction: f32,
    /// Restitution (bounciness).
    pub restitution: f32,
    /// Density in kg/m².
    pub density: f32,
    /// A sensor detects overlap but produces no collision response.
    pub is_sensor: bool,
    /// Collision filter.
    pub filter: Filter,
    /// Call the fixture-level collision/separation handlers of the listener
    /// (D23, D24).
    pub events: bool,
    /// Free user value.
    pub user_data: u64,
}

impl FixtureDef {
    /// A definition with Box2D's defaults (friction 0.2, no restitution, no
    /// density) for `shape`.
    pub fn new(shape: impl Into<Shape>) -> Self {
        FixtureDef {
            shape: shape.into(),
            friction: 0.2,
            restitution: 0.0,
            density: 0.0,
            is_sensor: false,
            filter: Filter::default(),
            events: false,
            user_data: 0,
        }
    }

    /// Sets the density.
    pub fn density(mut self, density: f32) -> Self {
        self.density = density;
        self
    }

    /// Sets the friction.
    pub fn friction(mut self, friction: f32) -> Self {
        self.friction = friction;
        self
    }

    /// Sets the restitution.
    pub fn restitution(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
        self
    }

    /// Sets the filter.
    pub fn filter(mut self, filter: Filter) -> Self {
        self.filter = filter;
        self
    }

    /// Makes it a sensor.
    pub fn sensor(mut self, is_sensor: bool) -> Self {
        self.is_sensor = is_sensor;
        self
    }

    /// Enables the fixture-level listener handlers.
    pub fn events(mut self, events: bool) -> Self {
        self.events = events;
        self
    }
}

/// One broad-phase proxy of a fixture child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FixtureProxy {
    /// Matches original behaviour (D9): the AABB computed when the proxy was
    /// created; it is not updated when the body moves.
    pub(crate) aabb: Aabb,
    pub(crate) proxy_id: i32,
    pub(crate) child_index: usize,
}

/// A fixture.
#[derive(Clone, Debug)]
pub struct Fixture {
    pub(crate) body: BodyHandle,
    pub(crate) shape: Shape,
    pub(crate) density: f32,
    pub(crate) friction: f32,
    pub(crate) restitution: f32,
    pub(crate) is_sensor: bool,
    pub(crate) filter: Filter,
    pub(crate) events: bool,
    pub(crate) proxies: Vec<FixtureProxy>,
    /// Free user value.
    pub user_data: u64,
}

impl Fixture {
    pub(crate) fn new(body: BodyHandle, def: FixtureDef) -> Fixture {
        Fixture {
            body,
            shape: def.shape,
            density: def.density,
            friction: def.friction,
            restitution: def.restitution,
            is_sensor: def.is_sensor,
            filter: def.filter,
            events: def.events,
            proxies: Vec::new(),
            user_data: def.user_data,
        }
    }

    /// The owning body.
    pub fn body(&self) -> BodyHandle {
        self.body
    }

    /// The shape.
    pub fn shape(&self) -> &Shape {
        &self.shape
    }

    /// Density.
    pub fn density(&self) -> f32 {
        self.density
    }

    /// Friction.
    pub fn friction(&self) -> f32 {
        self.friction
    }

    /// Restitution.
    pub fn restitution(&self) -> f32 {
        self.restitution
    }

    /// Sensor?
    pub fn is_sensor(&self) -> bool {
        self.is_sensor
    }

    /// Collision filter.
    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    /// Are the fixture-level listener handlers enabled?
    pub fn has_events(&self) -> bool {
        self.events
    }

    /// Mass properties from the shape and density.
    pub fn mass_data(&self) -> MassData {
        self.shape.compute_mass(self.density)
    }

    /// Number of live broad-phase proxies.
    pub fn proxy_count(&self) -> usize {
        self.proxies.len()
    }

    /// The broad-phase proxy id of child `child`, if the fixture has proxies.
    pub fn proxy_id(&self, child: usize) -> Option<i32> {
        self.proxies.get(child).map(|p| p.proxy_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_rule() {
        let wall = Filter {
            categories: 0x1,
            mask: CATEGORY_ALL,
            group: 0,
        };
        let collider = Filter {
            categories: 0x2,
            mask: 0x1 | 0x80,
            group: 0,
        };
        let item = Filter {
            categories: 0x10,
            mask: 0x1 | 0x80 | 0x4 | 0x100,
            group: 0,
        };
        assert!(wall.should_collide(&collider));
        assert!(collider.should_collide(&wall));
        assert!(!collider.should_collide(&item));
        // Same positive group always collides, same negative never.
        let a = Filter {
            categories: 0x1,
            mask: 0,
            group: 3,
        };
        assert!(a.should_collide(&a));
        let b = Filter { group: -3, ..a };
        let c = Filter {
            mask: CATEGORY_ALL,
            ..b
        };
        assert!(!c.should_collide(&c));
        // Different groups fall back to masks.
        let d = Filter { group: 4, ..c };
        assert!(c.should_collide(&d));
    }
}
