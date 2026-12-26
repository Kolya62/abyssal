// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Bodies that mods make: a shield around a submarine, a field that shots run into. They lie in the open
//! water, touch what their shapes are told to, and the mod says of everything that touches them whether it
//! is held up. Rules: `docs/specs/plugins.md` §7.3, §8.
//!
//! Mods cannot be called in the middle of a physics step. So what touches a shape for the first time passes
//! for one step; the mod is asked after it, and its answer counts from the next one.

use abyssal_core::collections::{HashMap, HashSet};
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, ContactHandle, ContactImpulse, ContactListener, Filter,
    FixtureDef, FixtureHandle, JointHandle, Manifold, PolygonShape, Vec2, World as Solver,
};
use bevy_ecs::prelude::{Resource, World};

use super::components::Physics;
use super::scripting::Mods;

/// A body of a mod.
#[derive(Debug, Clone)]
struct Own {
    body: BodyHandle,
    /// Its shapes by the numbers the mod gave them.
    shapes: HashMap<i32, FixtureHandle>,
}

/// Something has touched a shape of a mod, or has let go of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch {
    /// The body and its shape.
    pub body: u32,
    /// The shape.
    pub shape: i32,
    /// It touches; else it has let go.
    pub begins: bool,
    /// The other body.
    pub other: BodyHandle,
    /// Where (m).
    pub at: [f32; 2],
    /// Away from the shape.
    pub normal: [f32; 2],
}

/// All bodies of mods, and what has touched them.
#[derive(Resource, Debug, Default)]
pub struct ModBodies {
    last: u32,
    bodies: HashMap<u32, Own>,
    /// Which shape a fixture is.
    fixtures: HashMap<FixtureHandle, (u32, i32)>,
    /// What the mod has said of a shape and another one that touches it.
    said: HashMap<(FixtureHandle, FixtureHandle), bool>,
    /// Those that touch since the last step, and still wait for an answer.
    news: Vec<(Touch, Option<(FixtureHandle, FixtureHandle)>)>,
}

/// Makes a body: place (m), angle, and how it moves (static, kinematic, dynamic).
pub fn create(world: &mut World, at: [f32; 2], angle: f32, kind: u8) -> Option<u32> {
    let mut physics = world.get_resource_mut::<Physics>()?;
    let def = BodyDef {
        body_type: match kind {
            0 => BodyType::Static,
            1 => BodyType::Kinematic,
            _ => BodyType::Dynamic,
        },
        position: Vec2::new(at[0], at[1]),
        angle,
        // Nothing in the open water falls by the world's gravity.
        ignore_gravity: true,
        ..BodyDef::default()
    };
    let body = physics.0.solver_mut().create_body(&def);
    let body = body
        .inspect_err(|e| tracing::warn!("a mod's body: {e}"))
        .ok()?;
    let mut own = world.get_resource_or_init::<ModBodies>();
    own.last += 1;
    let number = own.last;
    let shapes = HashMap::default();
    own.bodies.insert(number, Own { body, shapes });
    Some(number)
}

/// Gives a body a convex shape: its corners (m), which kind of thing it is, and what it touches.
pub fn add_shape(
    world: &mut World,
    body: u32,
    shape: i32,
    corners: &[[f32; 2]],
    density: f32,
    (categories, mask): (u32, u32),
) -> bool {
    let Some(own) = { world.get_resource::<ModBodies>() }.and_then(|b| b.bodies.get(&body)) else {
        return false;
    };
    let handle = own.body;
    let corners: Vec<Vec2> = corners.iter().map(|c| Vec2::new(c[0], c[1])).collect();
    let made = PolygonShape::new(&corners).map_err(|e| e.to_string());
    let made = made.and_then(|polygon| {
        let filter = Filter {
            categories,
            mask,
            group: 0,
        };
        let def = FixtureDef::new(polygon).density(density).filter(filter);
        let mut physics = world.get_resource_mut::<Physics>().ok_or("no physics")?;
        let solver = physics.0.solver_mut();
        { solver.create_fixture(handle, def.events(true)) }.map_err(|e| e.to_string())
    });
    match made {
        Ok(fixture) => {
            let mut all = world.get_resource_or_init::<ModBodies>();
            all.fixtures.insert(fixture, (body, shape));
            if let Some(own) = all.bodies.get_mut(&body) {
                own.shapes.insert(shape, fixture);
            }
            true
        }
        Err(e) => {
            tracing::warn!("a shape of a mod's body: {e}");
            false
        }
    }
}

/// What a shape is, and what it touches from now on.
pub fn set_filter(world: &mut World, body: u32, shape: i32, (categories, mask): (u32, u32)) {
    let own = { world.get_resource::<ModBodies>() }.and_then(|b| b.bodies.get(&body));
    let Some(fixture) = own.and_then(|o| o.shapes.get(&shape).copied()) else {
        return;
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let filter = Filter {
            categories,
            mask,
            group: 0,
        };
        if let Err(e) = physics.0.solver_mut().set_filter(fixture, filter) {
            tracing::warn!("a shape of a mod's body: {e}");
        }
    }
}

/// Takes a shape away.
pub fn remove_shape(world: &mut World, body: u32, shape: i32) {
    let Some(mut all) = world.get_resource_mut::<ModBodies>() else {
        return;
    };
    let own = all.bodies.get_mut(&body);
    let Some(fixture) = own.and_then(|o| o.shapes.remove(&shape)) else {
        return;
    };
    all.forget(fixture);
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        physics.0.remove_fixture(fixture);
    }
}

/// Takes a body away.
pub fn remove(world: &mut World, body: u32) {
    let Some(mut all) = world.get_resource_mut::<ModBodies>() else {
        return;
    };
    let Some(own) = all.bodies.remove(&body) else {
        return;
    };
    for &fixture in own.shapes.values() {
        all.forget(fixture);
    }
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        physics.0.destroy_body(own.body);
    }
}

/// The mods have ended: their bodies go with them.
pub fn clear(world: &mut World) {
    let all = { world.get_resource::<ModBodies>() }.map(|b| b.bodies.keys().copied());
    let mut all: Vec<u32> = all.into_iter().flatten().collect();
    all.sort_unstable();
    for body in all {
        remove(world, body);
    }
    world.remove_resource::<ModBodies>();
}

/// The body of a number.
#[must_use]
pub fn handle(world: &World, body: u32) -> Option<BodyHandle> {
    Some(world.get_resource::<ModBodies>()?.bodies.get(&body)?.body)
}

impl ModBodies {
    fn forget(&mut self, fixture: FixtureHandle) {
        self.fixtures.remove(&fixture);
        self.said.retain(|&(a, b), _| a != fixture && b != fixture);
    }

    fn touch(
        &self,
        solver: &Solver,
        contact: ContactHandle,
        (own, other): (FixtureHandle, FixtureHandle),
        begins: bool,
    ) -> Option<Touch> {
        let &(body, shape) = self.fixtures.get(&own)?;
        let manifold = solver.world_manifold(contact).unwrap_or_default();
        let first = solver
            .contact(contact)
            .is_some_and(|c| c.fixture_a() == own);
        let normal = if first {
            manifold.normal
        } else {
            -manifold.normal
        };
        let at = manifold.points[0];
        Some(Touch {
            body,
            shape,
            begins,
            other: solver.fixture(other)?.body(),
            at: [at.x, at.y],
            normal: [normal.x, normal.y],
        })
    }
}

/// Hears what touches the shapes of mods, around the listener of the game.
pub(crate) struct Touches<'a, L: ContactListener + ?Sized> {
    /// The others.
    pub inner: &'a mut L,
    /// `None`: no mod has made a body.
    pub own: Option<&'a mut ModBodies>,
}

impl<L: ContactListener + ?Sized> ContactListener for Touches<'_, L> {
    fn fixture_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        if let Some(own) = self.own.as_deref_mut() {
            if own.fixtures.contains_key(&fixture) {
                let pair = (fixture, other);
                let said = own.said.get(&pair).copied();
                if said == Some(true) {
                    return true;
                }
                if let Some(touch) = own.touch(world, contact, pair, true) {
                    own.news.push((touch, Some(pair)));
                }
                return false;
            }
            // Of the other one: only what the shape holds up is a blow for it.
            if own.fixtures.contains_key(&other) && own.said.get(&(other, fixture)) != Some(&true) {
                return true;
            }
        }
        self.inner.fixture_collision(world, contact, fixture, other)
    }

    fn body_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        self.inner
            .body_collision(world, contact, body, fixture, other)
    }

    fn fixture_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        if let Some(own) = self.own.as_deref_mut()
            && own.fixtures.contains_key(&fixture)
        {
            let pair = (fixture, other);
            own.said.remove(&pair);
            if let Some(touch) = own.touch(world, contact, pair, false) {
                own.news.push((touch, None));
            }
            return;
        }
        self.inner
            .fixture_separation(world, contact, fixture, other);
    }

    fn body_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.inner
            .body_separation(world, contact, body, fixture, other);
    }

    fn pre_solve(&mut self, world: &Solver, contact: ContactHandle, old: &Manifold) -> bool {
        self.inner.pre_solve(world, contact, old)
    }

    fn post_solve(&mut self, world: &Solver, contact: ContactHandle, impulse: &ContactImpulse) {
        self.inner.post_solve(world, contact, impulse);
    }

    fn joint_broke(&mut self, world: &Solver, joint: JointHandle, force: f32) {
        self.inner.joint_broke(world, joint, force);
    }
}

/// Asks the mods about what has touched their shapes in the last step.
pub(crate) fn ask(world: &mut World) {
    let Some(mut own) = world.get_resource_mut::<ModBodies>() else {
        return;
    };
    let news = std::mem::take(&mut own.news);
    let asked: HashSet<_> = news.iter().filter_map(|(_, pair)| *pair).collect();
    // What was let through and is not there any more is forgotten.
    own.said.retain(|pair, held| *held || asked.contains(pair));
    let Some(host) = { world.get_resource::<Mods>() }.map(|m| m.0.clone()) else {
        return;
    };
    for (touch, pair) in news {
        let held = host.touched(world, &touch);
        let Some(mut own) = world.get_resource_mut::<ModBodies>() else {
            return;
        };
        // The answer may have been to take the shape away.
        if let Some(pair) = pair.filter(|p| own.fixtures.contains_key(&p.0)) {
            own.said.insert(pair, held);
        }
    }
}
