// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the tool is and where its ray goes: the tool's frame (held pose or
//! loose item), the environment check, the barrel point, the obstacle
//! check between shoulder and barrel, the hull correction, spread and the
//! limbs the ray ignores.
//!
//! Rules: `docs/specs/repair-tool.md` §4.3 step 5 (in water), §4.4 (ray
//! origin and direction).
//!
//! Spaces: Abyssal keeps a submarine's interior bodies in its hidden frame
//! (sub-local + hidden position), which plays the role of the original's
//! sub-local frame; `space` is `Some(sub)` there and `None` for world
//! space. Points in sim units are in a space; world points are px.

use abyssal_content::prefabs::repair_tool::RepairToolDef;
use abyssal_core::random::range_f32;
use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::pick::{self, PickFilter};
use crate::Rect;
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY, category};
use crate::sim::characters::Ragdoll;
use crate::sim::water::{GapState, HullState};
use crate::sim::weapons::{self, Weapon};
use crate::sim::{EntityOrder, Physics, SubIndex, Unsynced};

// Matches original behaviour: repair-tool.md §1.
const HULL_EXIT_NUDGE: f32 = 5.0;
const OBSTACLE_OFFSET: f32 = 0.1;

/// The tool's position and orientation for one use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Space of the points below.
    pub space: Option<usize>,
    /// Item position `P` (sim).
    pub position: Vec2,
    /// Aim source `S` (sim): the user's shoulder, else `P`.
    pub aim_source: Vec2,
    /// Body rotation (rad); `None` without a body.
    pub rotation: Option<f32>,
    /// Facing (±1).
    pub dir: f32,
    /// The muzzle (sim) and direction (rad) of the turret the tool is part
    /// of (`docs/specs/home-harbor/08-devices.md` §3).
    pub mount: Option<(Vec2, f32)>,
    /// The item's hull.
    pub hull: Option<Entity>,
    /// The item's submarine (`parentSub` falls back to it).
    pub sub: Option<usize>,
}

impl Frame {
    /// The item's world position (px).
    pub fn world_position(&self, world: &World) -> [f32; 2] {
        weapons::to_world(world, self.space, self.position)
    }
}

/// The frame of a tool: the user's held pose (rotation and facing of the
/// last placement, `repair-tool.md` §12), else the item where it lies.
pub fn tool_frame(world: &World, item: Entity, user: Option<Entity>) -> Frame {
    if let Some(u) = user
        && world
            .get::<Weapon>(item)
            .is_some_and(|w| w.hold.holder == Some(u))
        && let Some(pose) = weapons::hold::pose(world, u, item)
    {
        let rd = world.get::<Ragdoll>(u);
        return Frame {
            space: pose.space,
            position: pose.position,
            aim_source: pose.aim_source,
            rotation: Some(pose.angle),
            dir: if pose.dir < 0.0 { -1.0 } else { 1.0 },
            mount: None,
            hull: rd.and_then(|r| r.hull),
            sub: rd.and_then(|r| r.sub),
        };
    }
    let world_pos = weapons::item_world_position(world, item);
    let sub = world.get::<SubIndex>(item).map(|s| s.0);
    let physics = world.get_resource::<Physics>();
    let rotation = world
        .get::<crate::sim::GameId>(item)
        .and_then(|g| physics.and_then(|p| p.0.item_transform(g.0)))
        .map(|t| t.rotation);
    let position = weapons::to_space(world, sub, world_pos);
    let mount = weapons::turret::mount(world, item)
        .map(|m| (weapons::to_space(world, sub, m.muzzle), m.angle));
    Frame {
        space: sub,
        position,
        aim_source: position,
        rotation: mount.map(|(_, angle)| angle).or(rotation),
        dir: 1.0,
        mount,
        hull: hull_at_world(world, world_pos, None),
        sub,
    }
}

/// The hull containing a world point, trying `guess` first.
pub fn hull_at_world(world: &World, p: [f32; 2], guess: Option<Entity>) -> Option<Entity> {
    let contains = |e: Entity| {
        world.get::<HullState>(e).is_some_and(|h| {
            let o = weapons::sub_origin(world, h.sub);
            rect_contains(&h.rect, [p[0] - o[0], p[1] - o[1]])
        })
    };
    if let Some(g) = guess
        && contains(g)
    {
        return Some(g);
    }
    world
        .get_resource::<EntityOrder>()?
        .hulls
        .iter()
        .copied()
        .find(|&e| contains(e))
}

/// Inclusive point-in-rect test (Y up, top edge at `rect.y`).
fn rect_contains(r: &Rect, p: [f32; 2]) -> bool {
    let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    p[0] >= x && p[0] <= x + w && p[1] <= y && p[1] >= y - h
}

/// The item is in water (§4.3 step 5): no hull, or the hull has water and
/// the item is below its surface.
pub fn in_water(world: &World, frame: &Frame) -> bool {
    let Some(h) = frame.hull.and_then(|h| world.get::<HullState>(h)) else {
        return true;
    };
    if h.water <= 0.0 {
        return false;
    }
    let p = frame.world_position(world);
    let o = weapons::sub_origin(world, h.sub);
    p[1] - o[1] < h.surface
}

/// The ray of one use.
#[derive(Debug, Clone, PartialEq)]
pub struct Ray {
    /// World ray start (px).
    pub world_start: [f32; 2],
    /// World ray end (px).
    pub world_end: [f32; 2],
    /// The barrel point (world px), start of the tracers.
    pub barrel_world: [f32; 2],
    /// Emission angle of the barrel emitters (rad, §10.1).
    pub emit_angle: f32,
    /// Bodies the passes ignore (§4.4 last item).
    pub ignored: Vec<BodyHandle>,
}

/// The transformed barrel offset `B` (px, §4.4): `barrelpos` with x
/// mirrored when facing left, rotated by the body rotation plus the barrel
/// rotation; unchanged without a body. Not scaled by the item scale.
pub fn barrel_offset(def: &RepairToolDef, rotation: Option<f32>, dir: f32) -> [f32; 2] {
    let Some(r) = rotation else {
        return def.barrel_pos;
    };
    let x = if dir < 0.0 {
        -def.barrel_pos[0]
    } else {
        def.barrel_pos[0]
    };
    let a = r + def.barrel_rotation.to_radians();
    let (s, c) = a.sin_cos();
    [x * c - def.barrel_pos[1] * s, x * s + def.barrel_pos[1] * c]
}

/// The first intersection of the segment `a → b` with the rect's edges in
/// the order top, bottom, left, right (§4.4 hull correction; local px, Y
/// up, top edge at `rect.y`).
pub fn segment_rect_intersection(a: [f32; 2], b: [f32; 2], r: &Rect) -> Option<[f32; 2]> {
    let (left, top) = (r.x as f32, r.y as f32);
    let (right, bottom) = (left + r.w as f32, top - r.h as f32);
    let sign = |v: f32| -> i32 {
        if v > 0.0 {
            1
        } else if v < 0.0 {
            -1
        } else {
            0
        }
    };
    for y in [top, bottom] {
        if sign(y - a[1]) != sign(y - b[1]) {
            let slope = (b[0] - a[0]) / (b[1] - a[1]);
            let x = a[0] + (y - a[1]) * slope;
            if x >= left && x <= right {
                return Some([x, y]);
            }
        }
    }
    for x in [left, right] {
        if sign(x - a[0]) != sign(x - b[0]) {
            let slope = (b[1] - a[1]) / (b[0] - a[0]);
            let y = a[1] + (x - a[0]) * slope;
            if y >= bottom && y <= top {
                return Some([x, y]);
            }
        }
    }
    None
}

/// Strict point-in-rect test of a gap (§4.4).
fn strictly_inside(r: &Rect, p: [f32; 2]) -> bool {
    let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    p[0] > x && p[0] < x + w && p[1] < y && p[1] > y - h
}

/// The ray of one use (§4.4). Draws the spread value and one value per
/// limb of the user from the unsynced stream.
pub fn setup(
    world: &mut World,
    def: &RepairToolDef,
    frame: &Frame,
    user: Option<Entity>,
    dos: f32,
) -> Ray {
    let space = frame.space;
    let b = barrel_offset(def, frame.rotation, frame.dir);
    let barrel = match frame.mount {
        Some((muzzle, _)) => muzzle,
        None => frame.position + DISPLAY_TO_SIM * Vec2::new(b[0], b[1]),
    };
    // Obstacle between the shoulder and the barrel.
    let not_sub_body = |solver: &Solver, fx| not_submarine_body(world, solver, fx, space);
    let filter = PickFilter {
        mask: Some(category::WALL | category::LEVEL | category::ITEM_BLOCKING),
        ignore_sensors: true,
        ignored: &[],
        custom: &not_sub_body,
        allow_inside: false,
    };
    let (hit, last) = match world.get_resource::<Physics>() {
        Some(p) if (barrel - frame.aim_source).length_squared() >= 0.0001 => {
            let (h, l) = pick::closest(p.0.solver(), frame.aim_source, barrel, &filter);
            (h, Some(l))
        }
        _ => (None, None),
    };
    if let Some(l) = last {
        world.insert_resource(l);
    }
    let start = match hit {
        Some(h) => h.point + OBSTACLE_OFFSET * h.normal,
        None => barrel,
    };
    let mut world_start = weapons::to_world(world, space, start);
    // Hull correction.
    if let Some(item_hull) = frame.hull
        && let Some(other) = hull_at_world(world, world_start, Some(item_hull))
        && other != item_hull
        && let Some(h) = world.get::<HullState>(item_hull)
    {
        let o = weapons::sub_origin(world, h.sub);
        let to_local = |p: Vec2| {
            let w = weapons::to_world(world, space, p);
            [w[0] - o[0], w[1] - o[1]]
        };
        let s = to_local(frame.aim_source);
        let e = to_local(start);
        if let Some(x) = segment_rect_intersection(s, e, &h.rect) {
            let in_open_gap = h.gaps.iter().any(|&g| {
                world
                    .get::<GapState>(g)
                    .is_some_and(|g| g.open > 0.0 && strictly_inside(&g.rect, x))
            });
            if !in_open_gap {
                let d = [e[0] - s[0], e[1] - s[1]];
                let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
                let u = if len > 0.0 {
                    [d[0] / len, d[1] / len]
                } else {
                    [0.0; 2]
                };
                world_start = [
                    x[0] - u[0] * HULL_EXIT_NUDGE + o[0],
                    x[1] - u[1] * HULL_EXIT_NUDGE + o[1],
                ];
            }
        }
    }
    // Direction.
    let spread = repair_lerp(def.unskilled_spread, def.spread, dos).to_radians();
    let draw = range_f32(&mut world.resource_mut::<Unsynced>().0, -0.5, 0.5);
    let a = def.barrel_rotation.to_radians() + spread * draw + frame.rotation.unwrap_or(0.0);
    let length = def.range * DISPLAY_TO_SIM;
    let ray = Vec2::new(a.cos() * length * frame.dir, a.sin() * length * frame.dir);
    let world_end = [
        world_start[0] + ray.x * SIM_TO_DISPLAY,
        world_start[1] + ray.y * SIM_TO_DISPLAY,
    ];
    // Ignored bodies: a limb whose draw is ≤ dos, every collider.
    let mut ignored = Vec::new();
    if let Some(u) = user {
        let (limbs, colliders): (Vec<BodyHandle>, Vec<BodyHandle>) = world
            .get::<Ragdoll>(u)
            .map(|rd| {
                (
                    rd.limbs.iter().map(|l| l.body).collect(),
                    rd.colliders.iter().map(|c| c.body).collect(),
                )
            })
            .unwrap_or_default();
        for body in limbs {
            let v = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 0.5);
            if v <= dos {
                ignored.push(body);
            }
        }
        ignored.extend(colliders);
    }
    let emit_angle = def.barrel_rotation.to_radians()
        + match frame.rotation {
            Some(r) if frame.dir < 0.0 => r + std::f32::consts::PI,
            Some(r) => r,
            None => 0.0,
        };
    Ray {
        world_start,
        world_end,
        barrel_world: weapons::to_world(world, space, barrel),
        emit_angle,
        ignored,
    }
}

/// Unclamped lerp (spread between unskilled and skilled).
fn repair_lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// False for fixtures of a submarine body seen from a submarine's hidden
/// space (the original keeps that body in world space only).
pub(crate) fn not_submarine_body(
    world: &World,
    solver: &Solver,
    fixture: abyssal_physics::FixtureHandle,
    space: Option<usize>,
) -> bool {
    if space.is_none() {
        return true;
    }
    let Some(f) = solver.fixture(fixture) else {
        return false;
    };
    let body = f.body();
    world
        .get_resource::<Physics>()
        .is_none_or(|p| (0..p.0.submarine_count()).all(|i| p.0.submarine_body(i) != Some(body)))
}
