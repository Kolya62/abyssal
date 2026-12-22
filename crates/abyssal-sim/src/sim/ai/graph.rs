// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the waypoint graph from the loaded submarines and the
//! simulation world: path nodes, their hulls, stairs, ladders, gaps and
//! doors.
//!
//! Rules: docs/specs/ai-pathfinding.md §2.1–§2.3 (data, run-time state,
//! links), §3.1 (graph construction).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::pathfinder::{Graph, Node, RawWaypoint};
use crate::sim::doors::DoorState;
use crate::sim::interaction::reach::Spaces;
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityIndex, EntityOrder, Physics, SubFrames};
use crate::{EntityId, EntityKind};

// Matches original behaviour: the stairs probe below a waypoint (§2.2).
const STAIRS_PROBE: f32 = 1.2;

/// The waypoint graph shared by every character's path finder (§3.1: all
/// path nodes that exist when the AI is created; docking changes links and
/// hulls at run time, [`super::docking`]).
#[derive(Resource, Debug, Clone, Default)]
pub struct WaypointGraph(pub Arc<Graph>);

/// Spawn points (non-path waypoints) for idle and crew placement.
#[derive(Resource, Debug, Clone, Default)]
pub struct SpawnPoints(pub Vec<(EntityId, usize, [f32; 2])>);

/// A staircase (§7.2 step 11).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stairs {
    /// It rises to the right.
    pub right: bool,
    /// Centre height (sub-local px).
    pub y: f32,
}

/// The staircases of every submarine.
#[derive(Resource, Debug, Default)]
pub(crate) struct StairsIndex(pub HashMap<EntityId, Stairs>);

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
                    outer: hull.is_none(),
                    ..Node::default()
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
                outer: w.submarine.is_some(),
                cave: w.cave,
                ..Node::default()
            },
            links: w.links.clone(),
        });
    }
    let mut graph = Graph::build(raw);
    // Obstructed connections (§2.8, `level-generation.md` §21.5).
    if let Some(level) = level {
        let index: HashMap<EntityId, usize> = graph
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

/// A cave node inside a hull of some submarine, or inside a level wall that
/// still stands (§3.3; Abyssal asks the solver for a solid level fixture).
pub fn blocked_cave_node(world: &World, spaces: &Spaces, n: &Node) -> bool {
    let in_hull = world.resource::<EntityOrder>().hulls.iter().any(|&h| {
        world.get::<HullState>(h).is_some_and(|s| {
            let o = spaces.origin(s.sub);
            s.rect.contains([n.pos[0] - o[0], n.pos[1] - o[1]])
        })
    });
    in_hull
        || super::rays::inside(
            world,
            spaces.to_solver(n.pos, None),
            crate::physics::category::LEVEL,
        )
}

/// Which floor gaps were fully open at the last look (§2.2).
#[derive(Resource, Debug, Default)]
pub(crate) struct FloorGaps(HashMap<Entity, bool>);

/// Tells the waypoints above floor gaps without a door when these open
/// fully or stop being fully open (§2.2). A gap seen for the first time
/// tells nobody (quirk: openings that exist from the start).
pub(crate) fn track_floor_gaps(world: &mut World) {
    if !world.contains_resource::<WaypointGraph>() {
        return;
    }
    let mut known = world.remove_resource::<FloorGaps>().unwrap_or_default();
    let mut changes: Vec<(Entity, bool, GapState)> = Vec::new();
    for &g in &world.resource::<EntityOrder>().gaps {
        let Some(s) = world.get::<GapState>(g) else {
            continue;
        };
        if s.horizontal {
            continue;
        }
        let open = s.open >= 1.0;
        let before = *known.0.entry(g).or_insert(open);
        if before != open && !s.links.is_empty() {
            changes.push((g, open, s.clone()));
        }
        known.0.insert(g, open);
    }
    world.insert_resource(known);
    changes.retain(|(g, _, _)| door_of_gap(world, *g).is_none());
    if changes.is_empty() {
        return;
    }
    let Some(mut graph) = world.get_resource_mut::<WaypointGraph>() else {
        return;
    };
    let graph = Arc::make_mut(&mut graph.0);
    for (gap, open, s) in changes {
        let above = |n: &Node| {
            n.sub == Some(s.sub)
                && n.hull.is_some_and(|h| s.links.contains(&h))
                && n.pos[1] >= s.rect.y as f32
                && n.pos[0] >= s.rect.x as f32
                && n.pos[0] <= (s.rect.x + s.rect.w) as f32
        };
        for n in graph.nodes.iter_mut().filter(|n| above(n)) {
            n.open_gaps.retain(|&x| x != gap);
            if open {
                n.open_gaps.push(gap);
            }
        }
    }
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
