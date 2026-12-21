// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Read-only extraction for the client's debug drawing (console
//! `debugdraw`, `debug-console.md` §10.5): physics body outlines
//! (`physics-body-net.md` §9, look not prescribed), AI targets with their
//! ranges (`ai-core.md` §4.7.5), the waypoint graph and the current AI
//! paths (`ai-pathfinding.md`). Everything is in simulation world pixels
//! (Y up). Nothing here changes the simulation.

use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::physics::to_display;
use crate::sim::Physics;
use crate::sim::ai::enemy::EnemyAis;
use crate::sim::ai::enemy::perception::{self, Kind};
use crate::sim::ai::pathfinder::SteeringPath;
use crate::sim::ai::targets::AiTarget;
use crate::sim::ai::{HumanAis, WaypointGraph};
use crate::sim::water::GapState;

/// How a body is drawn (`physics-body-net.md` §9: disabled black, asleep
/// blue; the rest is Abyssal's choice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyState {
    /// Disabled in the solver.
    Disabled,
    /// Asleep.
    Asleep,
    /// A static body (structures, the submarine shell).
    Static,
    /// Awake dynamic or kinematic body.
    Awake,
}

/// One fixture outline in world pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum DebugShape {
    /// A circle.
    Circle {
        /// Centre.
        centre: [f32; 2],
        /// Radius.
        radius: f32,
    },
    /// A closed polygon.
    Polygon(Vec<[f32; 2]>),
    /// An open polyline (edges, chains).
    Polyline(Vec<[f32; 2]>),
}

/// One body with its fixtures.
#[derive(Debug, Clone, PartialEq)]
pub struct DebugBody {
    /// State.
    pub state: BodyState,
    /// Fixture outlines.
    pub shapes: Vec<DebugShape>,
}

/// What an AI target belongs to (`ai-core.md` §4.7.5 colours).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// A character.
    Character,
    /// An item.
    Item,
    /// Anything else (hulls, walls, gaps).
    Other,
}

/// One AI target for the debug draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DebugAiTarget {
    /// Kind.
    pub kind: TargetKind,
    /// World position (px).
    pub position: [f32; 2],
    /// Sight range (px).
    pub sight: f32,
    /// Sound range (px).
    pub sound: f32,
    /// The sight range is drawn (not for contained items, hulls and
    /// walls, §4.7.5).
    pub draw_sight: bool,
    /// Sector width (rad); `TAU` = a full circle.
    pub sector: f32,
    /// Sector direction (rad, counter-clockwise).
    pub sector_dir: f32,
}

/// One waypoint of the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct DebugWaypoint {
    /// World position (px).
    pub position: [f32; 2],
    /// Connected waypoints (indices into the same list).
    pub connections: Vec<usize>,
    /// Outside every hull.
    pub outdoor: bool,
    /// At a door.
    pub door: bool,
    /// On a ladder.
    pub ladder: bool,
}

/// The current path of an AI character.
#[derive(Debug, Clone, PartialEq)]
pub struct DebugPath {
    /// The character.
    pub character: Option<EntityId>,
    /// The character's position, then the nodes still ahead (px).
    pub points: Vec<[f32; 2]>,
    /// The path is unreachable.
    pub unreachable: bool,
}

/// Submarine frames: world origin and hidden position (px) of each sub.
fn sub_frames(world: &World) -> Vec<([f32; 2], [f32; 2])> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let p = &physics.0;
    (0..p.submarine_count())
        .map(|i| {
            let at = p.submarine_world_position(i).unwrap_or([0.0; 2]);
            (at, p.hidden_position(i).unwrap_or(at))
        })
        .collect()
}

/// The offset from a body's solver position (px) to the world: bodies
/// inside a submarine live at the sub's hidden position, so a body nearer
/// a hidden position than to any submarine's world position is moved by
/// that sub's world − hidden offset. Debug-only heuristic: the hidden
/// positions lie tens of thousands of pixels away from the world.
fn body_offset(p: [f32; 2], frames: &[([f32; 2], [f32; 2])]) -> [f32; 2] {
    let d2 = |a: [f32; 2]| (a[0] - p[0]).powi(2) + (a[1] - p[1]).powi(2);
    let mut best = (f32::INFINITY, [0.0; 2]);
    for &(at, hidden) in frames {
        if d2(at) < best.0 {
            best = (d2(at), [0.0; 2]);
        }
        if d2(hidden) < best.0 {
            best = (d2(hidden), [at[0] - hidden[0], at[1] - hidden[1]]);
        }
    }
    best.1
}

/// Every body of the solver with its fixture outlines in world px.
pub fn bodies(world: &World) -> Vec<DebugBody> {
    use abyssal_physics::BodyType;
    use abyssal_physics::shapes::Shape;
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let frames = sub_frames(world);
    let scene = &physics.0;
    let solver = scene.solver();
    let sub_bodies: Vec<_> = (0..scene.submarine_count())
        .filter_map(|i| scene.submarine_body(i))
        .collect();
    let mut out = Vec::new();
    for handle in solver.bodies() {
        let Some(body) = solver.body(handle) else {
            continue;
        };
        let xf = *body.transform();
        let offset = if sub_bodies.contains(&handle) {
            [0.0; 2]
        } else {
            body_offset(to_display(xf.p), &frames)
        };
        let px = |v: abyssal_physics::Vec2| {
            let w = to_display(xf.mul_vec(v));
            [w[0] + offset[0], w[1] + offset[1]]
        };
        let shapes = body
            .fixtures()
            .iter()
            .filter_map(|&f| solver.fixture(f))
            .map(|f| match f.shape() {
                Shape::Circle(c) => DebugShape::Circle {
                    centre: px(c.position),
                    radius: c.radius * crate::physics::SIM_TO_DISPLAY,
                },
                Shape::Polygon(p) => {
                    DebugShape::Polygon(p.vertices[..p.count].iter().map(|&v| px(v)).collect())
                }
                Shape::Edge(e) => DebugShape::Polyline(vec![px(e.vertex1), px(e.vertex2)]),
                Shape::Chain(c) => {
                    DebugShape::Polyline(c.vertices.iter().map(|&v| px(v)).collect())
                }
            })
            .collect();
        let state = if !body.is_enabled() {
            BodyState::Disabled
        } else if body.body_type() == BodyType::Static {
            BodyState::Static
        } else if !body.is_awake() {
            BodyState::Asleep
        } else {
            BodyState::Awake
        };
        out.push(DebugBody { state, shapes });
    }
    out
}

/// Every AI target with its ranges (`ai-core.md` §4.7.5).
pub fn ai_targets(world: &World) -> Vec<DebugAiTarget> {
    let Some(mut query) = world.try_query::<(Entity, &AiTarget)>() else {
        return Vec::new();
    };
    let frames = sub_frames(world);
    let mut out = Vec::new();
    for (e, t) in query.iter(world) {
        let kind = perception::kind_of(world, e);
        let position = match kind {
            Some(_) => perception::world_pos(world, e),
            None => world.get::<GapState>(e).map(|g| {
                let c = g.rect.center();
                let o = frames.get(g.sub).map_or([0.0; 2], |f| f.0);
                [c[0] + o[0], c[1] + o[1]]
            }),
        };
        let Some(position) = position else { continue };
        let contained = kind == Some(Kind::Item) && crate::sim::ai::items::root_of(world, e) != e;
        out.push(DebugAiTarget {
            kind: match kind {
                Some(Kind::Character) => TargetKind::Character,
                Some(Kind::Item) => TargetKind::Item,
                _ => TargetKind::Other,
            },
            position,
            sight: t.sight,
            sound: t.sound,
            draw_sight: matches!(kind, Some(Kind::Character))
                || (kind == Some(Kind::Item) && !contained),
            sector: t.sector,
            sector_dir: t.sector_dir[1].atan2(t.sector_dir[0]),
        });
    }
    out
}

/// The waypoint graph in world px.
pub fn waypoints(world: &World) -> Vec<DebugWaypoint> {
    let Some(graph) = world.get_resource::<WaypointGraph>() else {
        return Vec::new();
    };
    let frames = sub_frames(world);
    graph
        .0
        .nodes
        .iter()
        .map(|n| {
            let o = n.sub.and_then(|s| frames.get(s)).map_or([0.0; 2], |f| f.0);
            DebugWaypoint {
                position: [n.pos[0] + o[0], n.pos[1] + o[1]],
                connections: n.connections.clone(),
                outdoor: n.outdoor(),
                door: n.door.is_some(),
                ladder: n.ladder.is_some(),
            }
        })
        .collect()
}

/// The current paths of every AI character (human and enemy).
pub fn paths(world: &World) -> Vec<DebugPath> {
    let nodes = waypoints(world);
    let mut out = Vec::new();
    let mut add = |e: Entity, path: &SteeringPath| {
        let start = perception::world_pos(world, e);
        let ahead = path
            .nodes
            .iter()
            .skip(path.index)
            .filter_map(|&i| nodes.get(i).map(|n| n.position));
        let points: Vec<[f32; 2]> = start.into_iter().chain(ahead).collect();
        if points.len() >= 2 || path.unreachable {
            out.push(DebugPath {
                character: perception::game_id(world, e),
                points,
                unreachable: path.unreachable,
            });
        }
    };
    if let Some(ais) = world.get_resource::<HumanAis>() {
        let mut list: Vec<_> = ais.0.iter().collect();
        list.sort_by_key(|(e, _)| *e);
        for (&e, c) in list {
            if let Some(p) = &c.brain.steering.path {
                add(e, p);
            }
        }
    }
    if let Some(ais) = world.get_resource::<EnemyAis>() {
        let mut list: Vec<_> = ais.0.iter().collect();
        list.sort_by_key(|(e, _)| *e);
        for (&e, c) in list {
            if let Some(p) = &c.steering.path {
                add(e, p);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies_near_a_hidden_position_move_to_their_sub() {
        let frames = [([100.0, 50.0], [50_000.0, 10_000.0])];
        assert_eq!(
            body_offset([50_010.0, 10_020.0], &frames),
            [-49_900.0, -9_950.0]
        );
        assert_eq!(body_offset([120.0, 40.0], &frames), [0.0, 0.0]);
        assert_eq!(body_offset([1.0, 1.0], &[]), [0.0, 0.0]);
    }
}
