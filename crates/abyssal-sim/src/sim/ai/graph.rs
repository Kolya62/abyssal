// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the waypoint graph from the loaded submarines and the
//! simulation world: path nodes, their hulls, stairs, ladders, gaps and
//! doors.
//!
//! Rules: docs/specs/ai-pathfinding.md §2.1–§2.3 (data, run-time state,
//! links), §3.1 (graph construction).

use std::sync::Arc;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::pathfinder::{Graph, Node, RawWaypoint};
use crate::sim::doors::DoorState;
use crate::sim::water::HullState;
use crate::sim::{EntityIndex, EntityOrder, Physics, SubFrames};
use crate::{EntityId, EntityKind};

// Matches original behaviour: the stairs probe below a waypoint (§2.2).
const STAIRS_PROBE: f32 = 1.2;

/// The waypoint graph shared by every character's path finder (§3.1: all
/// path nodes that exist when the AI is created; vanilla subs do not
/// change links at run time without docking).
#[derive(Resource, Debug, Clone, Default)]
pub struct WaypointGraph(pub Arc<Graph>);

/// Spawn points (non-path waypoints) for idle and crew placement.
#[derive(Resource, Debug, Clone, Default)]
pub struct SpawnPoints(pub Vec<(EntityId, usize, [f32; 2])>);

/// Builds the graph resource. Call after doors, gaps and physics exist.
pub fn build(world: &mut World, records: &crate::World) {
    let (graph, spawns) = collect(world, records);
    world.insert_resource(WaypointGraph(Arc::new(graph)));
    world.insert_resource(SpawnPoints(spawns));
}

type Spawns = Vec<(EntityId, usize, [f32; 2])>;

fn collect(world: &World, records: &crate::World) -> (Graph, Spawns) {
    let index = world.resource::<EntityIndex>();
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    let hidden = world
        .get_resource::<SubFrames>()
        .map(|f| f.hidden.clone())
        .unwrap_or_default();
    let mut raw = Vec::new();
    let mut spawns = Vec::new();
    for (sub, s) in records.submarines.iter().enumerate() {
        let ruin = s.sub_type.eq_ignore_ascii_case("ruin");
        for e in &s.entities {
            let EntityKind::WayPoint(w) = &e.kind else {
                continue;
            };
            // Loaded rects are 16 × 16 from (x, y): the position is the
            // centre (§2.1).
            let pos = [
                e.rect.x as f32 + e.rect.w as f32 / 2.0,
                e.rect.y as f32 - e.rect.h as f32 / 2.0,
            ];
            if !w.is_path() {
                spawns.push((e.id, sub, pos));
                continue;
            }
            let hull = hull_at(world, &hulls, sub, pos);
            let gap = w.gap.and_then(|g| index.get(g));
            let door = gap.and_then(|g| door_of_gap(world, g));
            let ladder = w.ladder.and_then(|l| index.get(l));
            let stairs = stairs_below(world, &hidden, sub, pos);
            raw.push(RawWaypoint {
                node: Node {
                    id: e.id,
                    sub: Some(sub),
                    pos,
                    hull,
                    ladder,
                    stairs,
                    gap,
                    door,
                    ruin,
                    disabled: e.disabled,
                    connections: Vec::new(),
                    obstructed: Vec::new(),
                },
                links: e.links.clone(),
            });
        }
    }
    // Level waypoints (§2.7) after the submarines' (Abyssal keeps the
    // loaded subs' nodes first; node order only breaks ties, §3.1).
    let level = world.get_resource::<crate::sim::level::LevelWaypoints>();
    let frames = world.get_resource::<SubFrames>();
    for w in level.map_or(&[][..], |l| l.0.as_slice()) {
        if !w.path {
            continue;
        }
        // Waypoints given to a submarine (outpost rings) live in its frame.
        let pos = match w.submarine {
            Some(s) => {
                let o = frames
                    .and_then(|f| f.world.get(s).copied())
                    .unwrap_or([0.0; 2]);
                [w.position[0] - o[0], w.position[1] - o[1]]
            }
            None => w.position,
        };
        raw.push(RawWaypoint {
            node: Node {
                id: w.id,
                sub: w.submarine,
                pos,
                hull: None,
                ladder: None,
                stairs: None,
                gap: None,
                door: None,
                ruin: false,
                disabled: false,
                connections: Vec::new(),
                obstructed: Vec::new(),
            },
            links: w.links.clone(),
        });
    }
    let mut graph = Graph::build(raw);
    // Obstructed connections (§2.8, `level-generation.md` §21.5).
    if let Some(level) = level {
        let index: std::collections::HashMap<EntityId, usize> = graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id, i))
            .collect();
        for w in &level.0 {
            let Some(&a) = index.get(&w.id) else {
                continue;
            };
            for o in &w.obstructed {
                let Some(&b) = index.get(o) else {
                    continue;
                };
                if !graph.nodes[a].obstructed.contains(&b) {
                    graph.nodes[a].obstructed.push(b);
                }
                if !graph.nodes[b].obstructed.contains(&a) {
                    graph.nodes[b].obstructed.push(a);
                }
            }
        }
    }
    (graph, spawns)
}

/// The hull containing a sub-local point (first in list order).
pub fn hull_at(world: &World, hulls: &[Entity], sub: usize, p: [f32; 2]) -> Option<Entity> {
    hulls.iter().copied().find(|&h| {
        world
            .get::<HullState>(h)
            .is_some_and(|s| s.sub == sub && s.rect.contains(p))
    })
}

/// The door whose gap is `gap`.
fn door_of_gap(world: &World, gap: Entity) -> Option<Entity> {
    let items = &world.get_resource::<EntityOrder>()?.items;
    items.iter().copied().find(|&i| {
        world
            .get::<DoorState>(i)
            .is_some_and(|d| d.gap == Some(gap))
    })
}

/// The stairs probe (§2.2): a ray 1.2 m straight down against the stairs
/// category; the hit structure is the waypoint's stairs.
fn stairs_below(world: &World, hidden: &[[f32; 2]], sub: usize, p: [f32; 2]) -> Option<EntityId> {
    let physics = world.get_resource::<Physics>()?;
    let h = hidden.get(sub).copied().unwrap_or([0.0; 2]);
    let from = Vec2::new((p[0] + h[0]) * 0.01, (p[1] + h[1]) * 0.01);
    let to = Vec2::new(from.x, from.y - STAIRS_PROBE);
    let solver = physics.0.solver();
    let mut best: Option<(f32, EntityId)> = None;
    solver.ray_cast_filtered(
        from,
        to,
        crate::physics::category::STAIRS,
        |fh, _, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            if f.is_sensor() {
                return -1.0;
            }
            let id = u16::try_from(f.user_data).ok().map(EntityId);
            if let Some(id) = id
                && best.is_none_or(|(b, _)| fraction < b)
            {
                best = Some((fraction, id));
            }
            fraction
        },
    );
    best.map(|(_, id)| id)
}
