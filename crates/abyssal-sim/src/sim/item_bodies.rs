// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Free item bodies created and destroyed at runtime: items spawned in the
//! world (fabricator outputs, status-effect spawns, debug spawns), items
//! dropped that were loaded without a body (inside a container, attached to
//! a wall), projectiles that came to rest (their weapon-owned body is
//! handed over so they can be picked up again), and attached items (which
//! lose their body).
//!
//! Rules: `docs/specs/physics.md` §3.2 (item bodies: shape, density,
//! filter), §6.5 (items live in their submarine's hidden space);
//! `docs/specs/holdable.md` §8.3 (attaching removes the body), §8.6, §10
//! (dropping gives the original body back); `docs/specs/inventory.md` §8.3.
//!
//! Items outside every submarine have their body in world space.
//! [`update`] moves loose items between the spaces and applies the water's
//! forces and the rooms' currents (`docs/specs/physics.md` §6.5 "Items",
//! §6.6 "Item water model", §6.9), also to flying shots and thrown items,
//! whose bodies the weapons own; [`follow_flights`] keeps the rectangles of
//! those at their bodies.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::item::BodyDef;
use abyssal_physics::{BodyHandle, BodyType, Vec2};
use bevy_ecs::prelude::{Component, Entity, World};

use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, item_body_filter, item_density, limit_force};
use crate::sim::effects::target::{HullRects, item_local_position, item_world_position};
use crate::sim::level::{LevelState, MAX_ENTITY_DEPTH};
use crate::sim::machines::hulls::{HullRect, find_item_hull};
use crate::sim::water::{GapState, HullState};
use crate::sim::weapons::{DT, Weapon, WeaponBodies, WeaponLibrary};
use crate::sim::{
    EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Physics, SubIndex,
};

// Matches original behaviour: the item water model (`physics.md` §6.6).
/// Faster than this on an axis (m/s) an item looks up its hull again.
const MOVING: f32 = 0.01;
/// |v|² above which water drags.
const DRAGGED: f32 = 0.001;
/// Density of water.
const WATER_DENSITY: f32 = 10.0;
/// Where the drag acts: this part of the front point, at the back.
const DRAG_POINT: f32 = -0.01;
/// Angular drag per volume.
const ANGULAR_DRAG: f32 = -0.1;
/// Largest speed per axis (m/s), and of the capped forces.
const MAX_SPEED: f32 = 64.0;
/// Falling faster than this into a hull's water (m/s) slows an item down...
const PLUNGE_SPEED: f32 = -1.0;
/// ...to this part of its velocity.
const PLUNGE_FACTOR: f32 = 0.2;
/// Largest change of a wave's speed by one item.
const WAVE_LIMIT: f32 = 5.0;

/// Force of a room's current: 1 ÷ (distance² ÷ this).
const CURRENT_FALLOFF: f32 = 1000.0;

// Abyssal: nothing gets lost through a floor (`physics.md` §6.9.3).
/// So far beyond its hull (px) an item is pushed back by the floor alone.
const IN_THE_FLOOR: f32 = 12.0;
/// So far beyond its hull (px) it was moved by something else.
const MOVED_AWAY: f32 = 64.0;

/// What a loose item remembers from its last update.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Loose {
    /// It was in water at the end of it.
    in_water: bool,
    /// The hull it is in.
    hull: Option<Entity>,
    /// Its place was looked up since it became loose.
    placed: bool,
}

/// Gives the item a free body at its rect centre (or `at`, sub-local
/// display units) when its prefab has a `<Body>` and it has none. Returns
/// whether the item has a free body afterwards.
pub fn ensure_body(world: &mut World, id: EntityId, at: Option<[f32; 2]>, angle: f32) -> bool {
    if world
        .get_resource::<Physics>()
        .is_some_and(|p| p.0.body(id).is_some())
    {
        return true;
    }
    let Some(e) = world.get_resource::<EntityIndex>().and_then(|i| i.get(id)) else {
        return false;
    };
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
        return false;
    };
    let Some(facts) = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.facts.get(prefab).cloned())
    else {
        return false;
    };
    let Some(spec) = facts.body else {
        return false;
    };
    let scale = crate::sim::weapons::item_scale(world, e);
    let condition = world.get::<ItemCondition>(e).map_or(100.0, |c| c.value);
    let d = &facts.durability;
    let damageable =
        d.damaged_by_projectiles || d.damaged_by_melee_weapons || d.damaged_by_repair_tools;
    let filter = item_body_filter(&spec, damageable, condition);
    let centre = match at {
        Some(p) => p,
        None => match world.get::<LocalRect>(e) {
            Some(r) => r.0.center(),
            None => return false,
        },
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return false;
    };
    match physics
        .0
        .add_item_body(id, sub, &spec, scale, filter, centre, angle)
    {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!("item {}: runtime body: {err}", id.0);
            false
        }
    }
}

/// Destroys the item's free body (if any).
pub fn remove_body(world: &mut World, id: EntityId) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        physics.0.remove_item_body(id);
    }
}

/// Moves the item's rect so its centre is at `centre` (sub-local px).
pub fn center_rect(world: &mut World, e: Entity, centre: [f32; 2]) {
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        let (w, h) = (r.0.w, r.0.h);
        r.0.x = (centre[0] - w as f32 / 2.0).round() as i32;
        r.0.y = (centre[1] + h as f32 / 2.0).round() as i32;
    }
}

/// Hands a weapon-owned body (a projectile or thrown item that came to
/// rest) over to the item's free body at the same transform and velocity,
/// so the item can be picked up again.
pub fn adopt_weapon_body(world: &mut World, e: Entity) -> bool {
    let Some(own) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return false;
    };
    let sub = own.space;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return false;
    };
    let Some((p, a, v, w, hidden)) = world.get_resource::<Physics>().and_then(|ph| {
        let b = ph.0.solver().body(own.handle)?;
        Some((
            b.position(),
            b.angle(),
            b.linear_velocity(),
            b.angular_velocity(),
            match sub {
                Some(s) => ph.0.hidden_position(s)?,
                None => [0.0; 2],
            },
        ))
    }) else {
        return false;
    };
    let centre = [
        p.x * crate::physics::SIM_TO_DISPLAY - hidden[0],
        p.y * crate::physics::SIM_TO_DISPLAY - hidden[1],
    ];
    crate::sim::weapons::spawn::destroy_body(world, own.handle);
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.body = None;
    }
    set_sub(world, e, sub);
    center_rect(world, e, centre);
    if !ensure_body(world, id, Some(centre), a) {
        return false;
    }
    if let Some(mut ph) = world.get_resource_mut::<Physics>()
        && let Some(b) = ph.0.body(id)
    {
        let s = ph.0.solver_mut();
        let _ = s.set_linear_velocity(b, v);
        let _ = s.set_angular_velocity(b, w);
    }
    true
}

/// Puts an item into a submarine's frame or outside all of them.
pub fn set_sub(world: &mut World, e: Entity, sub: Option<usize>) {
    match sub {
        Some(s) => {
            world.entity_mut(e).insert(SubIndex(s));
        }
        None => {
            world.entity_mut(e).remove::<SubIndex>();
        }
    }
}

/// The item was just let go: its next update looks up where it is, moving
/// or not (`physics.md` §6.9.5).
pub(crate) fn let_go(world: &mut World, e: Entity) {
    world.entity_mut(e).insert(Loose::default());
}

/// Puts a loose item's body, which it kept while it was carried, into the
/// submarine `sub` (or the open water).
pub(crate) fn change_space(world: &mut World, e: Entity, id: EntityId, sub: Option<usize>) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>()
        && physics.0.has_item_body(id)
    {
        physics.0.set_item_space(id, sub);
    }
    set_sub(world, e, sub);
    contents_follow(world, id, sub, 0);
}

/// The loose item is in a hull (as of its last update).
pub(crate) fn in_a_hull(world: &World, e: Entity) -> bool {
    match world.get::<Loose>(e).filter(|l| l.placed) {
        Some(l) => l.hull.is_some(),
        None => {
            crate::sim::effects::target::hull_at(world, item_world_position(world, e)).is_some()
        }
    }
}

/// Where the hulls are during one update: they do not move in it.
struct Rooms {
    rects: Vec<HullRect>,
    /// Around the hulls of each submarine (world px: left, bottom, right,
    /// top), a little too wide.
    bounds: Vec<[f32; 4]>,
    /// World position of each submarine's origin.
    origins: Vec<[f32; 2]>,
    /// The currents of each hull's open gaps.
    currents: HashMap<Entity, Vec<Current>>,
}

/// The current of an open gap.
struct Current {
    /// The gap's submarine.
    sub: usize,
    /// Its centre (sub-local px).
    at: [f32; 2],
    /// Its smoothed flow force.
    force: [f32; 2],
}

impl Rooms {
    fn new(world: &World) -> Self {
        let rects = world
            .get_resource::<HullRects>()
            .map(|r| r.0.clone())
            .unwrap_or_default();
        let subs = world
            .get_resource::<Physics>()
            .map_or(0, |p| p.0.submarine_count());
        let mut currents: HashMap<Entity, Vec<Current>> = HashMap::default();
        let gaps = world.get_resource::<EntityOrder>().map(|o| &o.gaps[..]);
        for g in gaps
            .unwrap_or_default()
            .iter()
            .filter_map(|&g| world.get::<GapState>(g))
        {
            let f = g.smoothed_force;
            if g.open_value() <= 0.0 || f == [0.0; 2] {
                continue;
            }
            for (n, &hull) in g.links.iter().enumerate() {
                if !g.links[..n].contains(&hull) {
                    currents.entry(hull).or_default().push(Current {
                        sub: g.sub,
                        at: g.rect.center(),
                        force: f,
                    });
                }
            }
        }
        let origins: Vec<[f32; 2]> = (0..subs)
            .map(|s| crate::sim::weapons::sub_origin(world, s))
            .collect();
        let mut bounds = vec![[f32::MAX, f32::MAX, f32::MIN, f32::MIN]; subs];
        for h in &rects {
            let (Some(b), Some(o)) = (bounds.get_mut(h.sub), origins.get(h.sub)) else {
                continue;
            };
            let r = h.rect;
            b[0] = b[0].min(o[0] + r.x as f32 - 1.0);
            b[1] = b[1].min(o[1] + (r.y - r.h) as f32 - 1.0);
            b[2] = b[2].max(o[0] + (r.x + r.w) as f32 + 1.0);
            b[3] = b[3].max(o[1] + r.y as f32 + 1.0);
        }
        Self {
            rects,
            bounds,
            origins,
            currents,
        }
    }

    fn origin(&self, sub: usize) -> [f32; 2] {
        self.origins.get(sub).copied().unwrap_or([0.0; 2])
    }

    fn contains(&self, h: &HullRect, p: [f32; 2]) -> bool {
        let o = self.origin(h.sub);
        let local = [p[0] - o[0], p[1] - o[1]];
        find_item_hull(std::slice::from_ref(h), h.sub, local).is_some()
    }

    /// The hull at a world point: the one the item was in, else the first.
    fn at(&self, p: [f32; 2], known: Option<Entity>) -> Option<Entity> {
        known
            .and_then(|k| self.rects.iter().find(|h| h.entity == k))
            .filter(|h| self.contains(h, p))
            .or_else(|| {
                let near: Vec<bool> = self
                    .bounds
                    .iter()
                    .map(|b| b[0] <= p[0] && p[0] <= b[2] && b[1] <= p[1] && p[1] <= b[3])
                    .collect();
                if !near.contains(&true) {
                    return None;
                }
                self.rects
                    .iter()
                    .filter(|h| near.get(h.sub).copied().unwrap_or(true))
                    .find(|h| self.contains(h, p))
            })
            .map(|h| h.entity)
    }
}

/// One tick of every loose item (`physics.md` §6.9.1): the submarine it is
/// in, its rectangle, the water's forces.
pub fn update(world: &mut World) {
    let Some(physics) = world.get_resource::<Physics>() else {
        return;
    };
    let solver = physics.0.solver();
    let loose: Vec<(EntityId, BodyHandle)> = physics
        .0
        .dynamic_items()
        .filter_map(|id| {
            let b = physics.0.body(id)?;
            let body = solver.body(b)?;
            (body.is_enabled() && body.body_type() == BodyType::Dynamic).then_some((id, b))
        })
        .collect();
    // Those that move on their own go wherever they like: through walls and
    // floors, and water does not hold them up.
    let free: Vec<(EntityId, BodyHandle)> = physics
        .0
        .kinematic_items()
        .filter_map(|id| Some((id, physics.0.body(id)?)))
        .collect();
    let flights = flights(world);
    if loose.is_empty() && flights.is_empty() && free.is_empty() {
        return;
    }
    let rooms = Rooms::new(world);
    for (id, body) in free {
        if let Some(e) = world.resource::<EntityIndex>().get(id)
            && let Some(state) = follow(world, &rooms, e, id, body, true)
            && world.get::<Loose>(e) != Some(&state)
        {
            world.entity_mut(e).insert(state);
        }
    }
    for (id, body) in loose {
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            continue;
        };
        let Some(state) = follow(world, &rooms, e, id, body, false) else {
            continue;
        };
        water(world, &rooms, (e, id, body), state, None);
    }
    for (e, id, body) in flights {
        let known = world.get::<Loose>(e).copied().unwrap_or_default();
        let state = Loose {
            hull: rooms.at(item_world_position(world, e), known.hull),
            placed: true,
            ..known
        };
        let drag = flight_drag(world, e);
        water(world, &rooms, (e, id, body), state, drag);
    }
}

/// The water's forces on one item, then whether it is in water now.
fn water(
    world: &mut World,
    rooms: &Rooms,
    item: (Entity, EntityId, BodyHandle),
    state: Loose,
    drag: Option<f32>,
) {
    let (e, id, body) = item;
    if state.in_water {
        water_forces(world, item, state.hull, drag);
        if let Some(hull) = state.hull {
            current(world, rooms, e, body, hull);
        }
    }
    let now = in_water(world, e, state.hull);
    if now
        && !state.in_water
        && let Some(hull) = state.hull
    {
        let shot = world
            .get::<Weapon>(e)
            .and_then(|w| w.projectile.as_ref())
            .is_some_and(|p| p.active);
        if shot {
            splash(world, e, id, body, hull);
        } else {
            plunge(world, e, id, body, hull);
        }
    }
    let state = Loose {
        in_water: now,
        ..state
    };
    if world.get::<Loose>(e) != Some(&state) {
        world.entity_mut(e).insert(state);
    }
}

/// The current of the hull's open gaps on an item in its water
/// (`physics.md` §6.9.2).
fn current(world: &mut World, rooms: &Rooms, e: Entity, body: BodyHandle, hull: Entity) {
    let Some(gaps) = rooms.currents.get(&hull) else {
        return;
    };
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let Some(p) = item_local_position(world, e) else {
        return;
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Some((v, mass)) = solver
        .body(body)
        .map(|b| (b.linear_velocity(), b.mass()))
        .filter(|(_, m)| *m > 0.0)
    else {
        return;
    };
    for g in gaps.iter().filter(|g| Some(g.sub) == sub) {
        let (at, force) = (g.at, g.force);
        let d = [p[0] - at[0], p[1] - at[1]];
        let k = DT / ((d[0] * d[0] + d[1] * d[1]) / CURRENT_FALLOFF).max(1.0);
        let force = Vec2::new(force[0] * k, force[1] * k);
        if let Some(f) = limit_force(force, v, mass, MAX_SPEED) {
            let _ = solver.apply_force_at_origin(body, f);
        }
    }
}

/// Items that fly or stick somewhere with an enabled dynamic body the
/// weapons own, in entity order.
fn flights(world: &World) -> Vec<(Entity, EntityId, BodyHandle)> {
    let (Some(bodies), Some(physics)) = (
        world.get_resource::<WeaponBodies>(),
        world.get_resource::<Physics>(),
    ) else {
        return Vec::new();
    };
    let solver = physics.0.solver();
    let mut out: Vec<(Entity, EntityId, BodyHandle)> = bodies
        .0
        .iter()
        .filter(|&(&b, &e)| {
            world.get::<Weapon>(e).is_some_and(|w| w.melee.is_none())
                && solver
                    .body(b)
                    .is_some_and(|b| b.is_enabled() && b.body_type() == BodyType::Dynamic)
        })
        .filter_map(|(&b, &e)| Some((e, world.get::<GameId>(e)?.0, b)))
        .collect();
    out.sort_by_key(|x| x.1);
    out
}

/// Water drag coefficient of a shot or a thrown item in flight.
// Matches original behaviour: projectiles 0.1, thrown items 0.5.
fn flight_drag(world: &World, e: Entity) -> Option<f32> {
    let w = world.get::<Weapon>(e)?;
    if w.projectile.is_some() {
        Some(0.1)
    } else {
        w.throwable
            .as_ref()
            .is_some_and(|t| t.in_flight)
            .then_some(0.5)
    }
}

/// `TickSet::PostPhysics`: the rectangle of every flying or stuck item
/// follows its body; one that fell out of the level is removed.
pub(crate) fn follow_flights(world: &mut World) {
    let with_level = world.contains_resource::<LevelState>();
    for (e, _, _) in flights(world) {
        follow_own_body(world, e);
        if with_level
            && world.get::<SubIndex>(e).is_none()
            && item_world_position(world, e)[1] < MAX_ENTITY_DEPTH
        {
            crate::sim::weapons::spawn::remove_item(world, e);
        }
    }
}

/// Moves the item's rectangle to the body the weapons own (truncated like
/// [`follow_rect`]).
pub(crate) fn follow_own_body(world: &mut World, e: Entity) {
    let Some((p, _)) = crate::sim::weapons::own_body_pose(world, e) else {
        return;
    };
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        r.0.x = (p[0] - r.0.w as f32 / 2.0) as i32;
        r.0.y = (p[1] + r.0.h as f32 / 2.0) as i32;
    }
}

/// What an item holds is where the item is.
fn contents_follow(world: &mut World, id: EntityId, sub: Option<usize>, depth: usize) {
    if depth > 16 {
        return;
    }
    let contents: Vec<EntityId> = world
        .get_resource::<crate::sim::inventory::Inventories>()
        .map(|s| {
            s.owned_by(id)
                .iter()
                .filter_map(|&inv| s.get(inv))
                .flat_map(|i| i.all_items())
                .collect()
        })
        .unwrap_or_default();
    for c in contents {
        if let Some(e) = world.resource::<EntityIndex>().get(c) {
            set_sub(world, e, sub);
        }
        contents_follow(world, c, sub, depth + 1);
    }
}

/// The body's velocity.
fn velocity(world: &World, body: BodyHandle) -> Option<Vec2> {
    let p = world.get_resource::<Physics>()?;
    Some(p.0.solver().body(body)?.linear_velocity())
}

/// A moving item's hull, submarine and rectangle follow its body, also those
/// of one just let go. `None` when it fell out of the level and was removed.
fn follow(
    world: &mut World,
    rooms: &Rooms,
    e: Entity,
    id: EntityId,
    body: BodyHandle,
    ghost: bool,
) -> Option<Loose> {
    let v = velocity(world, body)?;
    let known = world.get::<Loose>(e).copied().unwrap_or_default();
    if known.placed && v.x.abs() <= MOVING && v.y.abs() <= MOVING {
        return Some(known);
    }
    follow_rect(world, e, id);
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let p = item_world_position(world, e);
    let hull = rooms.at(p, known.hull).or_else(|| {
        if ghost {
            return None;
        }
        let aboard = kept_aboard(world, rooms, e, p, sub?, known.hull)?;
        if let Some(push) = aboard.push {
            push_back(world, body, push);
            follow_rect(world, e, id);
        }
        Some(aboard.hull)
    });
    let now = hull.and_then(|h| world.get::<HullState>(h)).map(|h| h.sub);
    if now != sub {
        change_space(world, e, id, now);
        follow_rect(world, e, id);
    }
    if v.x.abs() > MAX_SPEED || v.y.abs() > MAX_SPEED {
        let v = Vec2::new(
            v.x.clamp(-MAX_SPEED, MAX_SPEED),
            v.y.clamp(-MAX_SPEED, MAX_SPEED),
        );
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            let _ = physics.0.solver_mut().set_linear_velocity(body, v);
        }
    }
    if now.is_none() && p[1] < MAX_ENTITY_DEPTH && world.contains_resource::<LevelState>() {
        crate::sim::weapons::spawn::remove_item(world, e);
        return None;
    }
    Some(Loose {
        hull,
        placed: true,
        ..known
    })
}

/// An item beyond the edge of its hull that stays aboard.
struct Aboard {
    hull: Entity,
    /// The way back inside (px), when the floor is not left to do it.
    push: Option<[f32; 2]>,
}

/// Whether an item at `p` (world px), in none of the hulls, is still aboard
/// `sub`: it did not pass an opening (§6.9.3).
fn kept_aboard(
    world: &World,
    rooms: &Rooms,
    e: Entity,
    p: [f32; 2],
    sub: usize,
    known: Option<Entity>,
) -> Option<Aboard> {
    let o = rooms.origin(sub);
    let p = [p[0] - o[0], p[1] - o[1]];
    // How far beyond the edges of a hull, per axis with its sign.
    let beyond = |h: &HullRect| {
        let r = h.rect;
        let past = |v: f32, low: f32, high: f32| (v - high).max(0.0) + (v - low).min(0.0);
        [
            past(p[0], r.x as f32, (r.x + r.w) as f32),
            past(p[1], r.bottom() as f32, r.y as f32),
        ]
    };
    let far = |h: &HullRect| beyond(h).map(f32::abs).into_iter().fold(0.0, f32::max);
    let own = |h: &&HullRect| h.sub == sub;
    let hull = rooms
        .rects
        .iter()
        .find(|h| Some(h.entity) == known)
        .filter(own)
        .or_else(|| {
            let near = rooms.rects.iter().filter(own);
            near.min_by(|a, b| far(a).total_cmp(&far(b)))
        })?;
    if far(hull) > MOVED_AWAY {
        return None;
    }
    let past = beyond(hull);
    let half = world
        .get::<LocalRect>(e)
        .map_or(0.0, |r| r.0.w.min(r.0.h) as f32 / 2.0);
    let centre = hull.rect.center();
    let left = world
        .get::<HullState>(hull.entity)?
        .gaps
        .iter()
        .filter_map(|&g| world.get::<GapState>(g))
        .filter(|g| g.links.len() == 1 && g.open_value() > 0.0)
        .any(|g| {
            // The gap opens along one axis and spans the other.
            let (out, across) = if g.horizontal { (0, 1) } else { (1, 0) };
            let at = g.rect.center();
            let reach = half + if g.horizontal { g.rect.h } else { g.rect.w } as f32 / 2.0;
            past[out] != 0.0
                && (at[out] - centre[out]) * past[out] > 0.0
                && (p[across] - at[across]).abs() <= reach
        });
    if left {
        return None;
    }
    let inside = |k: usize, size: i32| {
        let edge = half.min(size as f32 / 2.0);
        if past[k] == 0.0 {
            0.0
        } else {
            -past[k] - edge.copysign(past[k])
        }
    };
    Some(Aboard {
        hull: hull.entity,
        push: (far(hull) > IN_THE_FLOOR).then(|| [inside(0, hull.rect.w), inside(1, hull.rect.h)]),
    })
}

/// Moves a body by `by` (px) and takes away its speed the other way.
fn push_back(world: &mut World, body: BodyHandle, by: [f32; 2]) {
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Some((at, angle, v)) = solver
        .body(body)
        .map(|b| (b.position(), b.angle(), b.linear_velocity()))
    else {
        return;
    };
    let to = at + Vec2::new(by[0] * DISPLAY_TO_SIM, by[1] * DISPLAY_TO_SIM);
    let against = |v: f32, by: f32| if v * by < 0.0 { 0.0 } else { v };
    let v = Vec2::new(against(v.x, by[0]), against(v.y, by[1]));
    let _ = solver.set_transform_ignore_contacts(body, to, angle);
    let _ = solver.set_linear_velocity(body, v);
}

/// The rectangle's corner from the body position (truncated).
fn follow_rect(world: &mut World, e: Entity, id: EntityId) {
    let Some(t) = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.item_transform(id))
    else {
        return;
    };
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        r.0.x = (t.position[0] - r.0.w as f32 / 2.0) as i32;
        r.0.y = (t.position[1] + r.0.h as f32 / 2.0) as i32;
    }
}

/// In water: outside every hull, or below the surface of a wet one.
fn in_water(world: &World, e: Entity, hull: Option<Entity>) -> bool {
    let Some(h) = hull.and_then(|h| world.get::<HullState>(h)) else {
        return true;
    };
    let y = item_world_position(world, e)[1] - crate::sim::weapons::sub_origin(world, h.sub)[1];
    h.water > 0.0 && y < h.surface
}

/// An item that falls into the water of a hull makes a wave and is reported
/// (`world-audio.md` §6.8). Returns its velocity.
fn splash(
    world: &mut World,
    e: Entity,
    id: EntityId,
    body: BodyHandle,
    hull: Entity,
) -> Option<Vec2> {
    use crate::sim::item_contacts::{ItemContact, push};
    let v = velocity(world, body).filter(|v| v.y < PLUNGE_SPEED)?;
    let mass = world
        .get_resource::<Physics>()?
        .0
        .solver()
        .body(body)?
        .mass();
    let p = item_world_position(world, e);
    let hull_id = world.get::<GameId>(hull)?.0;
    let h = world.get::<HullState>(hull)?;
    let (sub, left, surface) = (h.sub, h.rect.x as f32, h.surface);
    let origin = crate::sim::weapons::sub_origin(world, sub);
    // Matches original behaviour: heavier things (0.5…20) make more of it.
    let push_down = (v.y * mass.clamp(0.5, 20.0)).clamp(-WAVE_LIMIT, WAVE_LIMIT);
    let column = ((p[0] - origin[0] - left) / crate::sim::water::WAVE_SPACING as f32) as i32;
    if let Some(mut h) = world.get_mut::<HullState>(hull)
        && let Some(w) = usize::try_from(column)
            .ok()
            .and_then(|c| h.velocities.get_mut(c))
    {
        *w += push_down;
    }
    push(
        world,
        ItemContact::Splash {
            item: id,
            hull: hull_id,
            at: [p[0], origin[1] + surface],
            velocity: [v.x, v.y],
            mass,
        },
    );
    Some(v)
}

/// An item that hits the water of a hull loses most of its speed.
fn plunge(world: &mut World, e: Entity, id: EntityId, body: BodyHandle, hull: Entity) {
    let Some(v) = splash(world, e, id, body, hull) else {
        return;
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let _ = physics
            .0
            .solver_mut()
            .set_linear_velocity(body, PLUNGE_FACTOR * v);
    }
}

/// The front of an item body in its own frame (sim units).
fn local_front(d: &BodyDef, scale: f32) -> Vec2 {
    let k = DISPLAY_TO_SIM * scale;
    let (w, h, r) = (d.width * k, d.height * k, d.radius * k);
    if r > 0.0 {
        if w <= 0.0 && h <= 0.0 {
            Vec2::new(0.0, r)
        } else if w > h {
            Vec2::new(w / 2.0 + r, 0.0)
        } else {
            Vec2::new(0.0, h / 2.0 + r)
        }
    } else if h > w {
        Vec2::new(0.0, h / 2.0)
    } else {
        Vec2::new(w / 2.0, 0.0)
    }
}

/// Buoyancy, drag and angular drag (`physics.md` §6.6); `drag` replaces the
/// prefab's coefficient.
fn water_forces(
    world: &mut World,
    (e, id, body): (Entity, EntityId, BodyHandle),
    hull: Option<Entity>,
    drag: Option<f32>,
) {
    let Some(def) = world
        .get::<ItemRef>(e)
        .and_then(|r| world.get_resource::<WeaponLibrary>()?.facts.get(r.prefab))
        .and_then(|f| f.body.clone())
    else {
        return;
    };
    let density = item_density(&def, id);
    let p = item_world_position(world, e);
    let factor = match hull.and_then(|h| world.get::<HullState>(h)) {
        Some(h) => {
            let y = p[1] - crate::sim::weapons::sub_origin(world, h.sub)[1];
            let level = h.rect.bottom() as f32 + h.water / (h.rect.w as f32).max(1.0);
            let height = world.get::<LocalRect>(e).map_or(1, |r| r.0.h).max(1);
            ((level - y) / height as f32).min(1.0)
        }
        None => 1.0,
    };
    if factor <= 0.0 {
        return;
    }
    let front = local_front(&def, crate::sim::weapons::item_scale(world, e));
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let gravity = solver.gravity();
    let Some(b) = solver.body(body) else {
        return;
    };
    let mass = b.mass();
    if mass <= 0.0 || density <= 0.0 {
        return;
    }
    let volume = mass / density;
    let v = b.linear_velocity();
    let spin = b.angular_velocity();
    let bullet = b.is_bullet();
    let moving = v.length_squared() > DRAGGED;
    let front_v = b.linear_velocity_from_world_point(b.world_point(front));
    let back = b.world_point(DRAG_POINT * front);
    let scale = b.gravity_scale();
    let speed = front_v.length();
    if moving && speed > 0.0 {
        let mut drag = speed * speed * drag.unwrap_or(def.water_drag) * volume * WATER_DENSITY;
        // Matches original behaviour: a tenth of the drag for bullets.
        if bullet {
            drag *= 0.1;
        }
        let _ = solver.apply_force(body, (-drag / speed) * front_v, back);
    }
    if moving || density <= WATER_DENSITY {
        let up = (-scale * factor * volume * WATER_DENSITY) * gravity;
        if let Some(f) = limit_force(up, v, mass, MAX_SPEED) {
            let _ = solver.apply_force_at_origin(body, f);
        }
    }
    if spin.abs() > 0.0001 {
        let _ = solver.apply_torque(body, spin * volume * ANGULAR_DRAG);
    }
}
