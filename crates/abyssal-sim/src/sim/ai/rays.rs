// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rays of the navigation: the visibility ray over level, walls and
//! submarines, and the steering that keeps swimmers off obstacles.
//!
//! Rules: docs/specs/ai-pathfinding.md §6.4 (avoidance, visibility ray),
//! §7.1 step 3.1 (shoulders).

use abyssal_physics::{Aabb, BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use abyssal_content::characters::ragdoll::LimbType;

use super::body::Body;
use super::steering::Steering;
use crate::EntityId;
use crate::physics::category;
use crate::sim::characters::{CharacterStatics, Ragdoll};
use crate::sim::interaction::reach::Spaces;
use crate::sim::{Physics, STEP};

// Matches original behaviour: avoidance constants (§6.4).
const RAY_INTERVAL: f64 = 0.5;
/// Sideways offset of the two shoulder rays (m).
pub const SHOULDER: f32 = 0.5;
const HEADING_WEIGHT: f32 = 2.0;
const NORMAL_SHARE: f32 = 0.5;
const JITTER: f32 = 0.2;
const FADE: f32 = 0.25;
const TURN: f32 = 2.5;
const REACH: f32 = 1.25;
/// What stops a visibility ray.
const SOLID: u32 = category::WALL | category::REPAIRABLE_WALL | category::LEVEL;

/// The closest hit of a visibility ray (solver space).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// Body hit.
    pub body: BodyHandle,
    /// Hit point (m).
    pub point: Vec2,
    /// Surface normal.
    pub normal: Vec2,
    /// It is the outer body of this submarine.
    pub sub: Option<usize>,
}

/// Which outer bodies of submarines (in world space) stop a ray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hulls {
    /// None.
    Ignored,
    /// All.
    Solid,
    /// All but this submarine's.
    Except(usize),
}

/// The visibility ray (`CheckVisibility`) between two solver points: level,
/// walls (doors included) and damaged walls stop it; sensors, hull
/// fixtures, platforms and stairs do not; submarines' outer bodies only
/// with `subs`.
pub fn visibility(world: &World, from: Vec2, to: Vec2, subs: bool) -> Option<Hit> {
    let hulls = if subs { Hulls::Solid } else { Hulls::Ignored };
    cast(world, from, to, SOLID, hulls, None)
}

/// The closest hit of a ray against `categories`, as [`visibility`].
/// Fixtures and bodies of the entity `except` do not count.
pub fn cast(
    world: &World,
    from: Vec2,
    to: Vec2,
    categories: u32,
    hulls: Hulls,
    except: Option<EntityId>,
) -> Option<Hit> {
    cast_past(world, from, to, categories, hulls, except, &|_, _| false)
}

/// As [`cast`]; bodies for which `past` holds (with the point hit) do not
/// count either.
fn cast_past(
    world: &World,
    from: Vec2,
    to: Vec2,
    categories: u32,
    hulls: Hulls,
    except: Option<EntityId>,
    past: &dyn Fn(BodyHandle, Vec2) -> bool,
) -> Option<Hit> {
    if (from - to).length_squared() < 0.01 {
        return None;
    }
    let physics = world.get_resource::<Physics>()?;
    let statics = world.get_resource::<CharacterStatics>();
    let outer: Vec<BodyHandle> = (0..physics.0.submarine_count())
        .filter_map(|i| physics.0.submarine_body(i))
        .collect();
    let solver = physics.0.solver();
    let mut best: Option<(f32, Hit)> = None;
    solver.ray_cast_filtered(from, to, categories, |fh, point, normal, fraction| {
        let Some(f) = solver.fixture(fh) else {
            return -1.0;
        };
        let hull = statics.is_some_and(|s| {
            u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&EntityId(u)))
        });
        if f.is_sensor() || hull {
            return -1.0;
        }
        let body = f.body();
        if let Some(id) = except
            && (f.user_data == u64::from(id.0) || physics.0.body(id) == Some(body))
        {
            return -1.0;
        }
        let sub = outer.iter().position(|b| *b == body);
        let passes = match hulls {
            Hulls::Ignored => sub.is_some(),
            Hulls::Solid => false,
            Hulls::Except(s) => sub == Some(s),
        };
        if passes || past(body, point) {
            return -1.0;
        }
        if best.is_none_or(|(b, _)| fraction < b) {
            best = Some((
                fraction,
                Hit {
                    body,
                    point,
                    normal,
                    sub,
                },
            ));
        }
        fraction
    });
    best.map(|(_, h)| h)
}

/// A solver point lies inside a solid fixture of `categories`.
pub fn inside(world: &World, p: Vec2, categories: u32) -> bool {
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let solver = physics.0.solver();
    let half = Vec2::new(0.001, 0.001);
    let around = Aabb {
        lower_bound: p - half,
        upper_bound: p + half,
    };
    let mut inside = false;
    solver.query_aabb(&around, |fh| {
        inside |= solver.fixture(fh).is_some_and(|f| {
            !f.is_sensor()
                && f.filter().categories & categories != 0
                && solver
                    .body(f.body())
                    .is_some_and(|b| f.shape().test_point(b.transform(), p))
        });
        !inside
    });
    inside
}

/// A clear line between two world points (px) that belong to submarines
/// (or to none). When these differ the line is checked in both spaces.
/// `target` = the entity at the far end, which never hides itself.
pub fn clear(
    world: &World,
    from: ([f32; 2], Option<usize>),
    to: ([f32; 2], Option<usize>),
    target: Option<EntityId>,
) -> bool {
    clear_past(world, from, to, target, false)
}

/// As [`clear`]; `windows` = door windows and walls without a shadow
/// (glass) do not block (`doors.md` §11).
fn clear_past(
    world: &World,
    from: ([f32; 2], Option<usize>),
    to: ([f32; 2], Option<usize>),
    target: Option<EntityId>,
    windows: bool,
) -> bool {
    let spaces = Spaces::capture(world);
    let open = |space: Option<usize>, a: [f32; 2], b: [f32; 2]| {
        let (a, b) = (spaces.to_solver(a, space), spaces.to_solver(b, space));
        let past = |body: BodyHandle, p: Vec2| {
            windows && see_through(world, &spaces, space, body, spaces.to_world(p, space))
        };
        cast_past(world, a, b, SOLID, Hulls::Solid, target, &past).is_none()
    };
    open(from.1, from.0, to.0) && (from.1 == to.1 || open(to.1, to.0, from.0))
}

/// One can look through this body at a point (world px).
fn see_through(
    world: &World,
    spaces: &Spaces,
    space: Option<usize>,
    body: BodyHandle,
    p: [f32; 2],
) -> bool {
    if space.is_none() {
        return false;
    }
    let owner = world
        .get_resource::<Physics>()
        .and_then(|w| w.0.solver().body(body))
        .and_then(|b| u16::try_from(b.user_data).ok())
        .and_then(|id| super::items::entity_of(world, EntityId(id)));
    let Some(e) = owner else {
        return false;
    };
    if let Some(w) = world.get::<crate::sim::WallState>(e) {
        return !w.casts_shadow;
    }
    world.get::<crate::sim::DoorState>(e).is_some_and(|d| {
        crate::sim::interaction::reach::item_geo(world, e, spaces)
            .is_some_and(|g| d.on_window([g.rect.left, g.rect.top], g.rect.width, p))
    })
}

/// The point a character sees from (its head, else its torso, else its
/// collider), world px, with its body space.
pub fn eye(world: &World, e: Entity) -> Option<([f32; 2], Option<usize>)> {
    let rd = world.get::<Ragdoll>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let limb = |t: LimbType| {
        rd.limbs
            .iter()
            .find(|l| l.limb_type == t && !l.severed)
            .and_then(|l| solver.body(l.body))
            .map(|b| b.position())
    };
    let p = if rd.simple_physics {
        None
    } else {
        limb(LimbType::Head).or_else(|| limb(LimbType::Torso))
    }
    .or_else(|| rd.collider_pose(solver).map(|c| c.position))?;
    Some((Spaces::capture(world).to_world(p, rd.sub), rd.sub))
}

/// A character sees another one: its centre, or one of the two limbs that
/// stick out farthest to the sides of the line of sight
/// (`interaction.md` §3.5).
pub fn sees_character(world: &World, seer: Entity, target: Entity, windows: bool) -> bool {
    eye(world, seer).is_some_and(|from| character_seen_from(world, from, target, windows))
}

/// As [`sees_character`] from a point (world px) in a submarine's space;
/// `windows` = also through glass.
pub fn character_seen_from(
    world: &World,
    from: ([f32; 2], Option<usize>),
    target: Entity,
    windows: bool,
) -> bool {
    let Some(rd) = world.get::<Ragdoll>(target) else {
        return false;
    };
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let solver = physics.0.solver();
    let Some(pose) = rd.collider_pose(solver) else {
        return false;
    };
    let spaces = Spaces::capture(world);
    let centre = spaces.to_world(pose.position, rd.sub);
    if clear_past(world, from, (centre, rd.sub), None, windows) {
        return true;
    }
    if rd.simple_physics {
        return false;
    }
    let dir = [centre[0] - from.0[0], centre[1] - from.0[1]];
    let mut far: [(f32, Option<[f32; 2]>); 2] = [(0.0, None); 2];
    for l in rd.limbs.iter().filter(|l| !l.severed && !l.hidden) {
        let Some(p) = solver.body(l.body).map(|b| b.position()) else {
            continue;
        };
        let p = spaces.to_world(p, rd.sub);
        let side = (p[0] - from.0[0]) * dir[1] - (p[1] - from.0[1]) * dir[0];
        let k = usize::from(side < 0.0);
        if side.abs() > far[k].0 {
            far[k] = (side.abs(), Some(p));
        }
    }
    far.iter()
        .filter_map(|(_, p)| *p)
        .any(|p| clear_past(world, from, (p, rd.sub), None, windows))
}

/// The body is a door's.
pub fn is_door(world: &World, body: BodyHandle) -> bool {
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    physics
        .0
        .solver()
        .body(body)
        .and_then(|b| u16::try_from(b.user_data).ok())
        .and_then(|id| super::items::entity_of(world, EntityId(id)))
        .is_some_and(|e| world.get::<crate::sim::DoorState>(e).is_some())
}

/// Characters whose bodies lie on the line between two world points (px)
/// in the space of `sub`, nearest first.
pub fn characters_between(
    world: &World,
    from: [f32; 2],
    to: [f32; 2],
    sub: Option<usize>,
) -> Vec<Entity> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let spaces = Spaces::capture(world);
    let (a, b) = (spaces.to_solver(from, sub), spaces.to_solver(to, sub));
    if (a - b).length_squared() < 0.0001 {
        return Vec::new();
    }
    let solver = physics.0.solver();
    let mut hit: Vec<(f32, BodyHandle)> = Vec::new();
    solver.ray_cast_filtered(a, b, category::CHARACTER, |fh, _, _, fraction| {
        if let Some(f) = solver.fixture(fh)
            && !f.is_sensor()
        {
            hit.push((fraction, f.body()));
        }
        -1.0
    });
    if hit.is_empty() {
        return Vec::new();
    }
    hit.sort_by(|x, y| x.0.total_cmp(&y.0));
    let chars = &world.resource::<crate::sim::EntityOrder>().characters;
    let owner = |body: BodyHandle| {
        chars.iter().copied().find(|&c| {
            world.get::<Ragdoll>(c).is_some_and(|rd| {
                rd.limbs.iter().any(|l| l.body == body)
                    || rd.collider().is_some_and(|c| c.body == body)
            })
        })
    };
    let mut out: Vec<Entity> = Vec::new();
    for (_, body) in hit {
        if let Some(c) = owner(body)
            && !out.contains(&c)
        {
            out.push(c);
        }
    }
    out
}

/// Both shoulder rays beside the straight line are clear (§7.1 step 3.1).
pub fn shoulders_clear(world: &World, from: Vec2, to: Vec2) -> bool {
    let mut d = to - from;
    if d.length_squared() < 0.0001 {
        return true;
    }
    d.normalize();
    let side = SHOULDER * Vec2::new(-d.y, d.x);
    visibility(world, from + side, to + side, true).is_none()
        && visibility(world, from - side, to - side, true).is_none()
}

/// Obstacle avoidance (§6.4): adds the way round an obstacle ahead to the
/// accumulator. `look_ahead` in metres.
pub fn avoid(
    world: &mut World,
    body: &Body,
    steering: &mut Steering,
    look_ahead: f32,
    weight: f32,
) {
    let host = world
        .get::<Ragdoll>(body.e)
        .map_or(Vec2::ZERO, |r| r.target_movement);
    if steering.acc == Vec2::ZERO || host == Vec2::ZERO {
        return;
    }
    let from = Spaces::capture(world).to_solver(body.world, body.sub);
    let now = crate::sim::minimap::total_time(world);
    if now >= steering.avoid.cast_at + RAY_INTERVAL {
        steering.avoid.hit = false;
        let mut heading = host;
        heading.normalize();
        steering.avoid.desired = match steering.last_seek {
            Some(seek) => {
                let a = desired(world, body, steering, from, seek, heading, look_ahead);
                let b = desired(
                    world,
                    body,
                    steering,
                    from,
                    heading,
                    heading,
                    look_ahead / 2.0,
                );
                a + HEADING_WEIGHT * b
            }
            None => desired(world, body, steering, from, heading, heading, look_ahead),
        };
        steering.avoid.cast_at = now;
    }
    let dt = STEP as f32;
    if steering.avoid.hit {
        // The seek direction stays set in this case (quirk).
        if steering.avoid.desired.length_squared() < 0.0001 {
            return;
        }
        let d = steering.avoid.desired - steering.avoid.dir;
        steering.avoid.dir += (TURN * dt) * d;
    } else {
        if steering.avoid.dir.length_squared() < 0.0001 {
            steering.avoid.dir = Vec2::ZERO;
            return;
        }
        let mut u = steering.avoid.dir;
        u.normalize();
        steering.avoid.dir -= (dt * FADE) * u;
    }
    let strength =
        (1.0 - (steering.avoid.point - from).length() / (look_ahead * REACH)).clamp(0.0, 1.0);
    steering.last_seek = None;
    let add = (weight * strength) * steering.avoid.dir;
    steering.acc += add;
}

/// One cast of the avoidance (§6.4 step 3): the direction along the
/// obstacle ahead, zero when the way is clear.
fn desired(
    world: &mut World,
    body: &Body,
    steering: &mut Steering,
    from: Vec2,
    dir: Vec2,
    heading: Vec2,
    length: f32,
) -> Vec2 {
    let to = from + length * dir;
    let mut hit = visibility(world, from, to, true);
    if hit.is_none() && body.in_water {
        let side = SHOULDER * Vec2::new(-heading.y, heading.x);
        hit = visibility(world, from + side, to + side, true)
            .or_else(|| visibility(world, from - side, to - side, true));
    }
    let Some(hit) = hit else {
        return Vec2::ZERO;
    };
    steering.avoid.hit = true;
    steering.avoid.point = hit.point;
    let n = hit.normal;
    let left = Vec2::new(n.y, -n.x);
    let right = Vec2::new(-n.y, n.x);
    let dot = |a: Vec2, b: Vec2| a.x * b.x + a.y * b.y;
    // Quirk: the two sides are compared with different directions.
    let along = if dot(dir, left) > dot(steering.avoid.dir, right) {
        left
    } else {
        right
    };
    let v = along + NORMAL_SHARE * n;
    let (s, c) = super::nav::rand(world, -JITTER, JITTER).sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}
