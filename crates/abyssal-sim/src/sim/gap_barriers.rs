// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Barriers outside openings that lead into rock or another vessel: only
//! characters feel them, so nobody steps out of a submarine into a wall.
//!
//! Rules: `docs/specs/hull-water.md` §5.4, `docs/specs/ragdoll.md` §5 step 8.
//!
//! A gap gets its body when its barrier is first needed, not when it is
//! made, so the order in which bodies are created stays as it is without
//! one. The refresh runs after all ragdolls instead of inside each one's
//! update; only the physics step that follows sees the difference.

use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::Ragdoll;
use super::characters::env::CharacterStatics;
use super::level::LevelState;
use super::water::{GapState, HullState};
use super::{EntityOrder, Physics};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, category};

// Matches original behaviour: the ray (m) and the seconds between two tests
// with the barrier on and off.
const REACH: f32 = 5.0;
const INTERVAL_ON: f32 = 0.1;
const INTERVAL_OFF: f32 = 1.5;

/// A gap's barrier.
#[derive(Component, Debug, Clone, Copy)]
struct Barrier {
    body: BodyHandle,
    on: bool,
}

/// The barriers' bodies with their gaps, to remove those of closed breaches.
#[derive(Resource, Debug, Default)]
struct Barriers(Vec<(Entity, BodyHandle)>);

/// What a test found.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Found {
    /// Open water.
    Nothing,
    /// The own submarine: the barrier stays as it is.
    Own,
    /// Something solid at a world point (m) with this normal.
    Wall(Vec2, Vec2),
}

/// Refreshes the barriers of the openings beside every character in a
/// submarine.
pub(crate) fn update(world: &mut World) {
    remove_orphans(world);
    let mut asked: Vec<Entity> = Vec::new();
    let characters = world.resource::<EntityOrder>().characters.clone();
    for c in characters {
        for g in openings_beside(world, c) {
            if !asked.contains(&g) {
                asked.push(g);
            }
        }
    }
    for &g in &asked {
        refresh(world, g);
    }
    // A gap that got a second room, or was shut, is no way out any more.
    let on: Vec<Entity> = world
        .get_resource::<Barriers>()
        .map(|b| b.0.iter().map(|x| x.0).collect())
        .unwrap_or_default();
    for g in on {
        if world.get::<GapState>(g).is_some_and(|s| !leads_outside(s)) {
            switch(world, g, None);
        }
    }
}

fn leads_outside(g: &GapState) -> bool {
    g.links.len() == 1 && g.open_value() > 0.0
}

/// Bodies of gaps that are gone.
fn remove_orphans(world: &mut World) {
    let Some(all) = world.get_resource::<Barriers>() else {
        return;
    };
    let gone: Vec<(Entity, BodyHandle)> = all
        .0
        .iter()
        .copied()
        .filter(|&(g, _)| world.get::<GapState>(g).is_none())
        .collect();
    for (g, body) in gone {
        if let Some(mut p) = world.get_resource_mut::<Physics>() {
            p.0.destroy_body(body);
        }
        if let Some(mut all) = world.get_resource_mut::<Barriers>() {
            all.0.retain(|x| x.0 != g);
        }
    }
}

fn sign(v: f32) -> i32 {
    i32::from(v > 0.0) - i32::from(v < 0.0)
}

/// The ways out of a character's hull that lie on its side.
fn openings_beside(world: &World, character: Entity) -> Vec<Entity> {
    let place = || {
        let rd = world.get::<Ragdoll>(character)?;
        let (sub, hull) = (rd.sub?, world.get::<HullState>(rd.hull?)?);
        let physics = &world.get_resource::<Physics>()?.0;
        let p = rd.collider_pose(physics.solver())?.position;
        let h = physics.hidden_position(sub)?;
        let px = crate::physics::to_display(p);
        Some((hull, [px[0] - h[0], px[1] - h[1]]))
    };
    let Some((hull, p)) = place() else {
        return Vec::new();
    };
    let middle = |r: &crate::Rect| [(r.x + r.w / 2) as f32, (r.y - r.h / 2) as f32];
    let room = middle(&hull.rect);
    hull.gaps
        .iter()
        .copied()
        .filter(|&g| {
            world
                .get::<GapState>(g)
                .filter(|s| !s.is_room_to_room())
                .is_some_and(|s| {
                    let r = &s.rect;
                    let (across, along) = if s.horizontal { (1, 0) } else { (0, 1) };
                    let span = if s.horizontal {
                        [(r.y - r.h) as f32, r.y as f32]
                    } else {
                        [r.x as f32, (r.x + r.w) as f32]
                    };
                    span[0] <= p[across]
                        && p[across] <= span[1]
                        && sign(middle(r)[along] - room[along]) == sign(p[along] - room[along])
                })
        })
        .collect()
}

/// One refresh of a gap (§5.4).
fn refresh(world: &mut World, g: Entity) {
    let Some(state) = world.get::<GapState>(g) else {
        return;
    };
    if !leads_outside(state) {
        switch(world, g, None);
        return;
    }
    if state.barrier_timer > 0.0 {
        return;
    }
    match test(world, g) {
        Some(Found::Nothing) => switch(world, g, None),
        Some(Found::Wall(at, normal)) => switch(world, g, Some((at, normal))),
        Some(Found::Own) | None => {}
    }
    let on = world.get::<Barrier>(g).is_some_and(|b| b.on);
    if let Some(mut state) = world.get_mut::<GapState>(g) {
        state.barrier_timer = if on { INTERVAL_ON } else { INTERVAL_OFF };
    }
}

/// Looks out of the gap. `None` without a level.
fn test(world: &World, g: Entity) -> Option<Found> {
    let level = world.get_resource::<LevelState>()?;
    let gap = world.get::<GapState>(g)?;
    let hull = world.get::<HullState>(*gap.links.first()?)?;
    let physics = &world.get_resource::<Physics>()?.0;
    let origin = physics.submarine_world_position(gap.sub)?;
    let own = physics.submarine_body(gap.sub);
    let (c, h) = (gap.rect.center(), hull.rect.center());
    let out = if gap.horizontal {
        Vec2::new(sign(c[0] - h[0]) as f32, 0.0)
    } else {
        Vec2::new(0.0, sign(c[1] - h[1]) as f32)
    };
    let at = [origin[0] + c[0], origin[1] + c[1]];
    let from = crate::physics::to_sim(at);
    if level.runtime.as_ref().is_some_and(|r| r.inside_cell(at)) {
        return Some(Found::Wall(from, out));
    }
    if out == Vec2::ZERO {
        return Some(Found::Nothing);
    }
    let solver = physics.solver();
    let statics = world.get_resource::<CharacterStatics>();
    let is_hull = |data: u64| {
        statics
            .zip(u16::try_from(data).ok())
            .is_some_and(|(s, id)| s.hulls.contains(&EntityId(id)))
    };
    let mut best: Option<(f32, BodyHandle, Vec2)> = None;
    solver.ray_cast_filtered(
        from,
        from + REACH * out,
        category::LEVEL | category::WALL | category::REPAIRABLE_WALL,
        |fixture, _, normal, fraction| {
            let Some(f) = solver.fixture(fixture) else {
                return -1.0;
            };
            if f.is_sensor() || is_hull(f.user_data) {
                return -1.0;
            }
            if best.is_none_or(|b| fraction < b.0) {
                best = Some((fraction, f.body(), normal));
            }
            fraction
        },
    );
    Some(match best {
        None => Found::Nothing,
        Some((_, body, _)) if Some(body) == own => Found::Own,
        Some((fraction, _, normal)) => Found::Wall(from + (fraction * REACH) * out, normal),
    })
}

/// Puts the barrier up at a world point (m) across `normal`, or takes it
/// down.
fn switch(world: &mut World, g: Entity, wall: Option<(Vec2, Vec2)>) {
    let known = world.get::<Barrier>(g).copied();
    let Some((at, normal)) = wall else {
        if let Some(b) = known.filter(|b| b.on) {
            if let Some(mut p) = world.get_resource_mut::<Physics>() {
                p.0.set_body_enabled(b.body, false);
            }
            world.entity_mut(g).insert(Barrier { on: false, ..b });
        }
        return;
    };
    let Some((sub, length)) = world
        .get::<GapState>(g)
        .map(|s| (s.sub, s.rect.w.max(s.rect.h) as f32))
    else {
        return;
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let scene = &mut physics.0;
    let (Some(hidden), Some(origin)) = (
        scene.hidden_position(sub),
        scene.submarine_world_position(sub),
    ) else {
        return;
    };
    let body = match known {
        Some(b) => Some(b.body),
        None => scene.create_barrier(length * DISPLAY_TO_SIM / 2.0),
    };
    let Some(body) = body else {
        return;
    };
    let place = at + crate::physics::to_sim([hidden[0] - origin[0], hidden[1] - origin[1]]);
    let angle = normal.y.atan2(normal.x) - std::f32::consts::FRAC_PI_2;
    scene.set_body_enabled(body, true);
    if let Err(e) = scene
        .solver_mut()
        .set_transform_ignore_contacts(body, place, angle)
    {
        tracing::warn!("outside barrier: {e}");
    }
    world.entity_mut(g).insert(Barrier { body, on: true });
    if known.is_none() {
        world
            .get_resource_or_insert_with(Barriers::default)
            .0
            .push((g, body));
    }
}
