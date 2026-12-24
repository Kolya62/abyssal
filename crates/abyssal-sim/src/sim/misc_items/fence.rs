// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Barriers that let some characters through and stop the others
//! (`SelectiveColliderComponent`): the fences of a farm.
//!
//! Rules: `docs/specs/misc-item-components.md` §16.

use abyssal_core::collections::HashMap;
use abyssal_physics::{BodyDef, BodyHandle, BodyType, Filter, FixtureDef, PolygonShape, Vec2};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::{MiscKind, MiscParts, attr, bool_attr, gid};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::ai::items;
use crate::sim::characters::Character;
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::weapons;
use crate::sim::{EntityIndex, Physics, Simulation, SubIndex};

/// How far the waypoint may be that a barrier stands at (px).
const FAR: f32 = 300.0;

/// A barrier.
#[derive(Debug, Clone, PartialEq)]
pub struct Fence {
    /// Species that walk through.
    pub species: Vec<String>,
    /// Whoever is dragged by somebody passes.
    pub dragged_pass: bool,
    /// It stops nobody when it is broken.
    pub not_when_broken: bool,
    /// Nor when it is not fixed in its place.
    pub not_when_loose: bool,
    /// Its size (px).
    pub size: [f32; 2],
    body: Option<BodyHandle>,
    /// Where the body is, to notice that the item was moved.
    at: [f32; 2],
    /// It is in the way at the nearest waypoint, at most this far (px).
    in_the_way: Option<f32>,
    /// That waypoint.
    waypoint: Option<EntityId>,
}

/// The bodies of the barriers that stand now, and whose they are.
#[derive(Resource, Debug, Default)]
pub(crate) struct Fences(pub HashMap<BodyHandle, Entity>);

impl Fence {
    /// Instance attributes over the prefab's.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let names = attr(prefab, saved, "speciesallowedtopass").unwrap_or_default();
        let names = names.split([',', ';']).map(str::trim);
        let body = prefab.child("body");
        let px = |name: &str| {
            let v = body.and_then(|b| b.attr(name));
            v.and_then(crate::sim::power::math::parse_serialized_f32)
        };
        let yes = |name: &str, default: bool| bool_attr(prefab, saved, name, default);
        Self {
            species: names.filter(|n| !n.is_empty()).map(str::to_owned).collect(),
            dragged_pass: yes("allowpassingifselectedbyanothercharacter", false),
            not_when_broken: yes("disablecolliderifbroken", false),
            not_when_loose: yes("disablecolliderifnotattached", true),
            size: [px("width").unwrap_or(0.0), px("height").unwrap_or(0.0)],
            body: None,
            at: [f32::NAN; 2],
            in_the_way: yes("blockclosestwaypoint", false).then(|| {
                let far = attr(prefab, saved, "closestwaypointdistance");
                far.and_then(crate::sim::power::math::parse_serialized_f32)
                    .unwrap_or(FAR)
            }),
            waypoint: None,
        }
    }
}

/// The barrier that stands in the way at a waypoint, whole.
pub(crate) fn in_the_way(world: &World, waypoint: EntityId) -> Option<Entity> {
    let all = world.get_resource::<Fences>()?;
    let there = |e: &Entity| find(world, *e).is_some_and(|f| f.waypoint == Some(waypoint));
    let whole = |e: &Entity| !super::broken(world, *e);
    all.0.values().copied().find(|e| there(e) && whole(e))
}

/// The waypoint of the same submarine that a barrier at `at` is nearest to.
fn nearest(world: &World, sub: Option<usize>, at: [f32; 2], most: f32) -> Option<EntityId> {
    let graph = world.get_resource::<crate::sim::ai::WaypointGraph>()?;
    let origin = sub.map_or([0.0; 2], |s| weapons::sub_origin(world, s));
    let far = |p: [f32; 2]| (p[0] + origin[0] - at[0]).hypot(p[1] + origin[1] - at[1]);
    let nodes = graph.0.nodes.iter().filter(|n| n.sub == sub);
    let (d, id) = nodes
        .map(|n| (far(n.pos), n.id))
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    (d < most).then_some(id)
}

fn find(world: &World, e: Entity) -> Option<&Fence> {
    world
        .get::<MiscParts>(e)?
        .0
        .iter()
        .find_map(|s| match &s.kind {
            MiscKind::Fence(f) => Some(&**f),
            _ => None,
        })
}

fn with(world: &mut World, e: Entity, f: impl FnOnce(&mut Fence)) {
    let mut parts = world.get_mut::<MiscParts>(e);
    let all = parts.iter_mut().flat_map(|p| &mut p.0);
    for s in all {
        if let MiscKind::Fence(x) = &mut s.kind {
            f(x);
            return;
        }
    }
}

/// The item is a barrier that stops somebody now.
pub(crate) fn stands(world: &World, e: Entity) -> bool {
    let Some(f) = find(world, e) else {
        return false;
    };
    let attached = || world.get::<ItemInteract>(e).is_some_and(|i| i.attached);
    !(f.not_when_broken && super::broken(world, e)) && (!f.not_when_loose || attached())
}

/// Whether the barrier lets a character through.
fn passes(world: &World, f: &Fence, who: Entity) -> bool {
    let species = world.get::<Character>(who).map_or("", |c| &c.species);
    let dragged = || {
        let i = world.get::<Interactor>(who);
        i.is_some_and(|i| i.selected_by.is_some())
    };
    f.species.iter().any(|s| s.eq_ignore_ascii_case(species)) || (f.dragged_pass && dragged())
}

/// Which of these characters each barrier lets through, by its body.
pub(crate) fn who_passes(world: &World, who: &[Entity]) -> HashMap<BodyHandle, Vec<bool>> {
    let Some(fences) = world.get_resource::<Fences>() else {
        return HashMap::default();
    };
    let of = |e: Entity| {
        let f = find(world, e)?;
        Some(who.iter().map(|&c| passes(world, f, c)).collect())
    };
    let all = fences.0.iter();
    all.filter_map(|(&b, &e)| Some((b, of(e)?))).collect()
}

/// One tick: the body is there while the barrier stands, where the item is.
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(f) = find(world, e) else { return };
    let (body, was, size) = (f.body, f.at, f.size);
    let now = stands(world, e);
    let at = items::world_pos(world, e).unwrap_or_default();
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    // In its submarine's own frame, which does not move with it.
    let place = weapons::to_space(world, sub, at);
    let here = [place.x, place.y];
    let moved = (here[0] - was[0]).hypot(here[1] - was[1]) > 1e-4 || was[0].is_nan();
    if body.is_some() && (!now || moved) {
        remove(world, e);
    }
    if !now || (body.is_some() && !moved) {
        return;
    }
    let made = make(world, e, place, size);
    let most = find(world, e).and_then(|f| f.in_the_way);
    let near = most.and_then(|m| nearest(world, sub, at, m));
    with(world, e, |f| {
        (f.body, f.at, f.waypoint) = (made, here, near)
    });
    if let Some(b) = made {
        world
            .get_resource_or_insert_with(Fences::default)
            .0
            .insert(b, e);
    }
}

fn make(world: &mut World, e: Entity, position: Vec2, size: [f32; 2]) -> Option<BodyHandle> {
    let id = gid(world, e)?;
    let half = size.map(|v| v / 2.0 * DISPLAY_TO_SIM);
    let shape = PolygonShape::new_box(half[0], half[1]).ok()?;
    let turned = world.get_resource::<crate::sim::inventory::Placements>();
    let turned = turned
        .and_then(|p| p.0.get(&id))
        .map_or(0.0, |p| p.rotation);
    let mut physics = world.get_resource_mut::<Physics>()?;
    let solver = physics.0.solver_mut();
    let made = solver.create_body(&BodyDef {
        body_type: BodyType::Kinematic,
        position,
        angle: -turned,
        user_data: u64::from(id.0),
        ..BodyDef::default()
    });
    let body = made.ok()?;
    let filter = Filter {
        categories: category::WALL,
        mask: category::CHARACTER | category::PROJECTILE,
        group: 0,
    };
    let fixture = FixtureDef::new(shape).density(1.0).filter(filter);
    if let Err(e) = solver.create_fixture(body, fixture) {
        tracing::warn!("fence: {e}");
    }
    Some(body)
}

/// The item is gone, or its barrier does not stand any more.
pub(crate) fn remove(world: &mut World, e: Entity) {
    let Some(body) = find(world, e).and_then(|f| f.body) else {
        return;
    };
    with(world, e, |f| f.body = None);
    if let Some(mut all) = world.get_resource_mut::<Fences>() {
        all.0.remove(&body);
    }
    if let Some(mut p) = world.get_resource_mut::<Physics>() {
        let _ = p.0.solver_mut().destroy_body_deferred(body);
    }
}

impl Simulation {
    /// The waypoint a barrier stands at, if it is in the way there.
    pub fn fence_waypoint(&self, item: EntityId) -> Option<EntityId> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        find(self.world(), e)?.waypoint
    }

    /// The item is a barrier that stops somebody now.
    pub fn fence_stands(&self, item: EntityId) -> bool {
        let e = self.world().resource::<EntityIndex>().get(item);
        e.is_some_and(|e| stands(self.world(), e))
    }
}
