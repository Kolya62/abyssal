// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The way out of a submarine through a gap: monsters that flee and bots
//! that return to their own submarine.
//!
//! Rules: docs/specs/ai-core.md §3.8.

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::body::{Body, origin};
use super::nav::{Nav, SeekOptions};
use super::objectives::gap_world;
use super::steering::Steering;
use crate::sim::doors::DoorState;
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityOrder, STEP};

const EXIT_RETRY: f32 = 2.0;
const EXIT_CLOSE: f32 = 100.0;
const EXIT_PASSING: f32 = 250.0;

/// The state of the search (`ai-core.md` §3.8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EscapeState {
    /// Target gap.
    pub gap: Option<Entity>,
    /// All gaps searched.
    pub searched: bool,
    /// Retry timer.
    pub timer: f32,
    /// Unreachable gaps.
    pub unreachable: Vec<Entity>,
}

/// The exit search and steering (`ai-core.md` §3.8); returns "passing".
/// `body` carries the character's door rules.
pub fn step(
    world: &mut World,
    body: &Body,
    steering: &mut Steering,
    state: &mut EscapeState,
    visible: &[Entity],
) -> bool {
    let dt = STEP as f32;
    if state.searched {
        state.timer -= dt;
        if state.timer <= 0.0 {
            state.searched = false;
        }
    }
    if body.hull.is_some() && steering.indoor {
        if !state.searched {
            let gaps = world.resource::<EntityOrder>().gaps.clone();
            let mut best: Option<(f32, Entity)> = None;
            for g in gaps {
                if Some(g) == state.gap || state.unreachable.contains(&g) {
                    continue;
                }
                let Some(gs) = world.get::<GapState>(g) else {
                    continue;
                };
                if Some(gs.sub) != body.sub || gs.is_room_to_room() {
                    continue;
                }
                let door = world
                    .resource::<EntityOrder>()
                    .items
                    .iter()
                    .copied()
                    .find(|&i| world.get::<DoorState>(i).is_some_and(|d| d.gap == Some(g)));
                let ok = match door {
                    Some(d) => super::nav::can_access_door(world, body, d),
                    None => gs.open >= 1.0 && gs.size() >= body.min_gap(),
                };
                if !ok {
                    continue;
                }
                if gs.flow_target == body.hull {
                    best = Some((0.0, g));
                    break;
                }
                let d2 = {
                    let p = gap_world(world, g).unwrap_or(body.world);
                    (p[0] - body.world[0]).powi(2) + (p[1] - body.world[1]).powi(2)
                };
                if state.gap.is_none() && best.is_none_or(|(bd, _)| d2 < bd) {
                    best = Some((d2, g));
                }
            }
            if let Some((_, g)) = best {
                state.gap = Some(g);
            }
            state.searched = true;
            state.timer = EXIT_RETRY;
        } else if let Some(g) = state.gap
            && world
                .get::<GapState>(g)
                .is_some_and(|gs| gs.flow_target != body.hull)
            && steering.path_unreachable()
        {
            state.unreachable.push(g);
            state.gap = None;
            state.searched = false;
        }
    }
    let Some(g) = state.gap else {
        *state = EscapeState::default();
        return false;
    };
    let Some(gs) = world.get::<GapState>(g).cloned() else {
        state.gap = None;
        return false;
    };
    let gp = gap_world(world, g).unwrap_or(body.world);
    let d = [gp[0] - body.world[0], gp[1] - body.world[1]];
    let len = d[0].hypot(d[1]);
    let close = len < EXIT_CLOSE;
    let closed_door = world.resource::<EntityOrder>().items.iter().any(|&i| {
        world
            .get::<DoorState>(i)
            .is_some_and(|ds| ds.gap == Some(g) && !ds.open && !ds.broken)
    });
    if body.hull.is_none()
        || (close && !closed_door)
        || !steering.indoor
        || steering.path_unreachable()
        || steering.path_finished()
    {
        super::nav::stop_climbing(world, body.e);
        steering.reset();
        steering.reset_path();
        let v = if body.hull.is_none() || close {
            match gs.flow_target.and_then(|h| world.get::<HullState>(h)) {
                Some(h) => {
                    let c = h.rect.center();
                    let o = origin(world, Some(h.sub));
                    Vec2::new(gp[0] - (c[0] + o[0]), gp[1] - (c[1] + o[1]))
                }
                None => Vec2::new(-d[0], -d[1]),
            }
        } else {
            Vec2::new(d[0], d[1])
        };
        let mut v = v;
        if v.length_squared() > 0.0 {
            v.normalize();
            steering.manual(v);
        }
        return len < EXIT_PASSING;
    }
    let o = origin(world, body.sub);
    let target = Vec2::new((gp[0] - o[0]) * 0.01, (gp[1] - o[1]) * 0.01);
    let Some(graph) = world
        .get_resource::<super::WaypointGraph>()
        .map(|g| g.0.clone())
    else {
        return false;
    };
    let opts = SeekOptions {
        check_visibility: true,
        ..SeekOptions::default()
    };
    Nav {
        world,
        body,
        steering,
        graph: &graph,
        visible,
        priority: 1.0,
    }
    .seek(target, 1.0, &opts);
    false
}
