// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine autopilot's path following: the submarine path finder
//! over the level's waypoints, node visibility, and the avoidance of
//! walls, ice and other submarines.
//!
//! Rules: `docs/specs/engine-steering.md` §9.2–§9.6;
//! `docs/specs/ai-pathfinding.md` §3.1, §4.
//!
//! Design: the geometry (avoidance) is pure and tested on hand-written
//! cells; [`follow`] reads the world and changes only the autopilot's own
//! state ([`Navigation`]), so the caller can hold it outside the world.

use abyssal_core::collections::HashSet;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Resource, World};

use super::steering::steering_velocity;
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::Physics;
use crate::sim::ai::graph::WaypointGraph;
use crate::sim::ai::pathfinder::{
    Graph, Node, RawWaypoint, Request, SearchEnv, SteeringPath, find_path,
};
use crate::sim::characters::anim::inverse_lerp;
use crate::sim::docking::DockedSubs;
use crate::sim::level::{LevelRoute, LevelState, LevelWaypoints, NearCells};

// Matches original behaviour: autopilot constants (§9.2–§9.6).
/// Ray-cast interval (s).
const RAY_INTERVAL: f32 = 0.5;
/// Path recalculation interval (s).
const PATH_INTERVAL: f32 = 5.0;
/// Refresh interval of the connected submarines (s).
const CONNECTED_INTERVAL: f32 = 1.0;
/// A node counts as reached within this distance (px).
const NODE_REACHED: f32 = 1000.0;
/// Farthest next node that is tested for visibility (m).
const VISIBLE_DISTANCE: f32 = 30.0;
/// Corner scale of the visibility rays.
const CORNER_SCALE: f32 = 1.1;
/// Slow-down while following the path.
const FOLLOW_SLOW_DOWN: f32 = 2.0;
/// Smoothing rate of the avoidance (1/s).
const AVOID_RATE: f32 = 10.0;
/// Step penalty of a side tunnel (m).
const SIDE_TUNNEL_PENALTY: f32 = 1000.0;
/// Level grid search depth of the avoidance.
const CELL_DEPTH: i32 = 4;
/// Avoid distance per m/s of speed (px).
const AVOID_PER_SPEED: f32 = 1000.0;
/// Avoid distance per border size.
const AVOID_PER_SIZE: f32 = 0.75;
/// Damaging walls: radius factor and limits (px).
const DAMAGING_RADIUS: (f32, f32, f32) = (1.5, 5000.0, 10_000.0);
/// Margin around two submarines' borders.
const SUB_MARGIN: f32 = 1.2;
/// Speed at which other submarines are avoided at full strength (m/s).
const SUB_FULL_SPEED: f32 = 3.0;
/// Strength of the avoidance of other submarines.
const SUB_STRENGTH: f32 = 100.0;

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: [f32; 2]) -> f32 {
    dot(a, a).sqrt()
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn scale(a: [f32; 2], k: f32) -> [f32; 2] {
    [a[0] * k, a[1] * k]
}

/// Position, velocity and size of the controlled submarine.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SubMotion {
    /// World position (px).
    pub position: [f32; 2],
    /// Velocity (m/s).
    pub velocity: [f32; 2],
    /// Border width and height (px).
    pub size: [f32; 2],
}

/// The closest point of segment a–b to `p`.
fn closest_on_segment(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> [f32; 2] {
    let d = sub(b, a);
    let l2 = dot(d, d);
    if l2 <= 0.0 {
        return a;
    }
    let t = (dot(sub(p, a), d) / l2).clamp(0.0, 1.0);
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

/// Where segment a1–a2 meets segment b1–b2 (none when parallel).
fn segment_intersection(
    a1: [f32; 2],
    a2: [f32; 2],
    b1: [f32; 2],
    b2: [f32; 2],
) -> Option<[f32; 2]> {
    let (a, b) = (sub(a2, a1), sub(b2, b1));
    let den = a[0] * b[1] - a[1] * b[0];
    if den == 0.0 {
        return None;
    }
    let c = sub(b1, a1);
    let t = (c[0] * b[1] - c[1] * b[0]) / den;
    let u = (c[0] * a[1] - c[1] * a[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
        .then(|| [a1[0] + a[0] * t, a1[1] + a[1] * t])
}

/// Avoidance of the level's cells (§9.4): the avoid strength and the ice
/// spire warning.
pub fn avoid_cells(near: &NearCells, m: &SubMotion) -> ([f32; 2], bool) {
    let (p, v) = (m.position, m.velocity);
    let reach = [
        (AVOID_PER_SPEED * v[0].abs()).max(AVOID_PER_SIZE * m.size[0]),
        (AVOID_PER_SPEED * v[1].abs()).max(AVOID_PER_SIZE * m.size[1]),
    ];
    let radius = length(reach);
    let (k, lo, hi) = DAMAGING_RADIUS;
    let damaging_radius = (radius * k).clamp(lo, hi);
    let half = m.size[0].max(m.size[1]) / 2.0;
    let mut w = [0.0f32; 2];
    let mut warning = false;
    for cell in &near.cells {
        let edges = near.edges.get(cell.edges.clone()).unwrap_or(&[]);
        if cell.damaging || cell.dynamic {
            for e in edges {
                let d = sub(closest_on_segment(e[0], e[1], p), p);
                let l = length(d);
                let distance = l - half;
                // No direction when the centre lies on the edge.
                if distance > damaging_radius || l <= 0.0 {
                    continue;
                }
                let n = scale(d, 1.0 / l);
                let towards = dot(n, v);
                let strength = (1.0 - (distance / damaging_radius - towards)).clamp(0.0, 1.0);
                w = sub(w, scale(n, strength));
                warning |= towards > 0.0 && cell.damaging;
            }
            continue;
        }
        for e in edges {
            let Some(at) = segment_intersection(e[0], e[1], p, cell.center) else {
                continue;
            };
            let mut d = sub(p, at);
            if d[0].abs() > reach[0] && d[1].abs() > reach[1] {
                continue;
            }
            if dot(d, d) < 1.0 {
                d = [0.0, 1.0];
            }
            let l = length(d);
            let n = scale(d, 1.0 / l);
            let towards = -dot(v, n);
            if towards < 1.0 {
                continue;
            }
            let change = scale(n, (radius - l).max(0.0) / radius);
            if dot(change, change) < 0.001 {
                continue;
            }
            w[0] += change[0] * (towards - 1.0);
            w[1] += change[1] * (towards - 1.0);
        }
    }
    (w, warning)
}

/// Avoidance of one other submarine at `position` with borders `size`
/// (§9.4).
pub fn avoid_sub(m: &SubMotion, position: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let min = [(m.size[0] + size[0]) / 2.0, (m.size[1] + size[1]) / 2.0];
    let mut d = sub(m.position, position);
    if d[0].abs() < 1e-4 && d[1].abs() < 1e-4 {
        d = [1.0, 1.0];
    }
    let (x, y) = (d[0].abs(), d[1].abs());
    let max = scale(min, SUB_MARGIN);
    if x > max[0] || y > max[1] {
        return [0.0; 2];
    }
    let n = scale(d, 1.0 / length(d));
    let speed = length(m.velocity);
    let towards = if speed > 0.0 {
        -dot(scale(m.velocity, 1.0 / speed), n)
    } else {
        0.0
    };
    if towards < 0.0 {
        return [0.0; 2];
    }
    let near = inverse_lerp(max[0] + max[1], min[0] + min[1], x + y);
    let fast = inverse_lerp(0.0, SUB_FULL_SPEED, speed);
    scale(n, SUB_STRENGTH * near * fast * towards)
}

/// The submarine path finder's graph (§9.6): one per level, shared by
/// every nav terminal.
#[derive(Resource, Debug, Clone, Default)]
pub struct SubmarineGraph {
    /// Nodes without a submarine, and nodes outside the hulls of
    /// submarines with a static body.
    pub graph: Graph,
    /// Nodes of tunnels other than the main path.
    side: HashSet<EntityId>,
}

/// Builds the submarine graph from the shared waypoint graph: `usable`
/// picks the submarines whose outside nodes count.
pub fn submarine_graph(
    all: &Graph,
    usable: impl Fn(usize) -> bool,
    side: HashSet<EntityId>,
) -> SubmarineGraph {
    let keep = |n: &Node| !n.disabled && n.sub.is_none_or(|s| n.hull.is_none() && usable(s));
    let ids = |l: &[usize]| -> Vec<EntityId> { ids_of(all, l) };
    let raw = all
        .nodes
        .iter()
        .filter(|n| keep(n))
        .map(|n| RawWaypoint {
            links: ids(&n.connections),
            node: Node {
                connections: Vec::new(),
                obstructed: Vec::new(),
                ..n.clone()
            },
        })
        .collect();
    let mut graph = Graph::build(raw);
    copy_obstructed(all, &mut graph);
    SubmarineGraph { graph, side }
}

fn ids_of(all: &Graph, l: &[usize]) -> Vec<EntityId> {
    l.iter()
        .filter_map(|&i| all.nodes.get(i))
        .map(|n| n.id)
        .collect()
}

/// Takes the obstructed links over from the shared graph.
fn copy_obstructed(all: &Graph, graph: &mut Graph) {
    let index: abyssal_core::collections::HashMap<EntityId, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i))
        .collect();
    for n in &all.nodes {
        if let Some(&i) = index.get(&n.id) {
            graph.nodes[i].obstructed = ids_of(all, &n.obstructed)
                .iter()
                .filter_map(|id| index.get(id).copied())
                .collect();
        }
    }
}

/// The shared graph's obstructed links changed (a docking,
/// `ai-pathfinding.md` §2.8).
pub(crate) fn refresh_obstructed(world: &mut World) {
    let Some(all) = world.get_resource::<WaypointGraph>().map(|g| g.0.clone()) else {
        return;
    };
    if let Some(mut g) = world.get_resource_mut::<SubmarineGraph>() {
        copy_obstructed(&all, &mut g.graph);
    }
}

/// Creates [`SubmarineGraph`] on first use.
pub(crate) fn ensure_graph(world: &mut World) {
    if world.contains_resource::<SubmarineGraph>() {
        return;
    }
    let side = world
        .get_resource::<LevelWaypoints>()
        .map(|l| l.0.iter().filter(|w| w.side_tunnel).map(|w| w.id).collect())
        .unwrap_or_default();
    let graph = match (
        world.get_resource::<WaypointGraph>(),
        world.get_resource::<Physics>(),
    ) {
        (Some(g), Some(p)) => submarine_graph(&g.0, |s| !p.0.submarine_dynamic(s), side),
        _ => SubmarineGraph::default(),
    };
    world.insert_resource(graph);
}

/// The search environment of the submarine path finder.
struct SubmarineEnv<'a> {
    side: &'a HashSet<EntityId>,
    /// World position of every submarine (px).
    origins: &'a [[f32; 2]],
}

fn world_position(origins: &[[f32; 2]], n: &Node) -> [f32; 2] {
    let o = n
        .sub
        .and_then(|s| origins.get(s).copied())
        .unwrap_or([0.0; 2]);
    [n.pos[0] + o[0], n.pos[1] + o[1]]
}

fn to_sim(p: [f32; 2]) -> Vec2 {
    Vec2::new(p[0] * DISPLAY_TO_SIM, p[1] * DISPLAY_TO_SIM)
}

impl SearchEnv for SubmarineEnv<'_> {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        to_sim(world_position(self.origins, n))
    }

    fn step_penalty(&self, a: &Node, _b: &Node) -> Option<f32> {
        Some(if self.side.contains(&a.id) {
            SIDE_TUNNEL_PENALTY
        } else {
            0.0
        })
    }

    fn other_sub(&self, n: &Node) -> bool {
        n.sub.is_some()
    }
}

/// A path between two world positions (px) over the submarine graph
/// (§9.6). `penalties`: side tunnels cost extra (the autopilot; the
/// sonar's distance search has none).
pub fn plan(
    g: &SubmarineGraph,
    origins: &[[f32; 2]],
    from: [f32; 2],
    to: [f32; 2],
    penalties: bool,
) -> SteeringPath {
    let none = HashSet::default();
    let env = SubmarineEnv {
        side: if penalties { &g.side } else { &none },
        origins,
    };
    let request = Request {
        start: to_sim(from),
        end: to_sim(to),
        inside_submarine: false,
        penalize_outdoor: false,
        check_end_visibility: false,
        check_start_visibility: false,
        outside_penalty: 0.0,
        current: None,
        start_hull: None,
    };
    find_path(&g.graph, &env, &request, None)
}

/// World position (px) of every submarine.
fn origins(world: &World) -> Vec<[f32; 2]> {
    let Some(p) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    (0..p.0.submarine_count())
        .map(|i| p.0.submarine_world_position(i).unwrap_or([0.0; 2]))
        .collect()
}

/// Length (px) of the waypoint path between two world positions, `None`
/// when there is none (`sonar-level-content.md` §8.8).
pub(crate) fn path_length(world: &mut World, from: [f32; 2], to: [f32; 2]) -> Option<f32> {
    ensure_graph(world);
    let g = world.get_resource::<SubmarineGraph>()?;
    let origins = origins(world);
    let path = plan(g, &origins, from, to, false);
    if path.unreachable {
        return None;
    }
    let at = |i: usize| g.graph.nodes.get(i).map(|n| world_position(&origins, n));
    Some(
        path.nodes
            .windows(2)
            .filter_map(|w| Some(length(sub(at(w[0])?, at(w[1])?))))
            .sum(),
    )
}

/// The points of the way between two places, empty without one.
pub(crate) fn way(world: &mut World, from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
    ensure_graph(world);
    let Some(g) = world.get_resource::<SubmarineGraph>() else {
        return Vec::new();
    };
    let path = plan(g, &origins(world), from, to, false);
    if path.unreachable {
        return Vec::new();
    }
    path_points(world, &path)
}

/// World positions (px) of a path's nodes.
pub(crate) fn path_points(world: &World, path: &SteeringPath) -> Vec<[f32; 2]> {
    let origins = origins(world);
    let Some(g) = world.get_resource::<SubmarineGraph>() else {
        return Vec::new();
    };
    path.nodes
        .iter()
        .filter_map(|&i| g.graph.nodes.get(i))
        .map(|n| world_position(&origins, n))
        .collect()
}

/// The path-following state of an autopilot (§7 runtime state).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Navigation {
    /// The path (indices into [`SubmarineGraph`]); kept while the
    /// autopilot does something else.
    pub path: Option<SteeringPath>,
    /// Recompute the path at the next opportunity (a new destination).
    pub recompute: bool,
    path_timer: f32,
    ray_timer: f32,
    connected_timer: f32,
    connected: Vec<usize>,
    /// Smoothed avoid strength A.
    pub avoid: [f32; 2],
    /// Moving towards an ice spire (§9.4).
    pub ice_spire_warning: bool,
}

/// One update's inputs of [`follow`].
#[derive(Debug, Clone, Copy)]
pub struct FollowInput {
    /// The controlled submarine.
    pub controlled: usize,
    /// The terminal's own submarine (its body does not block the rays).
    pub own: Option<usize>,
    /// Position and velocity of the controlled submarine.
    pub motion: SubMotion,
    /// The tactical target, while navigating to it.
    pub tactical: Option<[f32; 2]>,
    /// The level end is selected (else the start).
    pub to_end: bool,
    /// Seconds.
    pub dt: f32,
}

impl Navigation {
    /// The submarine is on the last node of its path, in the main tunnel of
    /// the level (`hints.md` §3).
    pub fn at_last_node(&self, world: &World) -> bool {
        let (Some(path), Some(g)) = (&self.path, world.get_resource::<SubmarineGraph>()) else {
            return false;
        };
        path.next().is_none()
            && path
                .current()
                .and_then(|n| g.graph.nodes.get(n))
                .is_some_and(|n| n.sub.is_none() && !g.side.contains(&n.id))
    }
}

/// The four corner rays of §9.3 towards a node at `node` (px): true when
/// none hits the level or a wall. `own`'s body is ignored.
pub fn node_visible(world: &World, m: &SubMotion, node: [f32; 2], own: Option<usize>) -> bool {
    const MASK: u32 = category::LEVEL | category::WALL;
    let Some(physics) = world.get_resource::<Physics>() else {
        return true;
    };
    let ignored = own.and_then(|s| physics.0.submarine_body(s));
    let solver = physics.0.solver();
    let d = to_sim(sub(node, m.position));
    for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
        let from = to_sim([
            m.position[0] + m.size[0] * x / 2.0 * CORNER_SCALE,
            m.position[1] + m.size[1] * y / 2.0 * CORNER_SCALE,
        ]);
        let mut hit = false;
        solver.ray_cast_filtered(from, from + d, MASK, |fh, _, _, _| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let c = f.filter().categories;
            let matches = c & MASK == MASK || c & !MASK == 0;
            if f.is_sensor() || !matches || Some(f.body()) == ignored {
                return -1.0;
            }
            hit = true;
            0.0
        });
        if hit {
            return false;
        }
    }
    true
}

/// One update of path following (§9.2): the wanted velocity N + 100 A, or
/// `None` without a path (the target velocity then stays). Needs
/// [`ensure_graph`].
pub fn follow(world: &World, nav: &mut Navigation, input: &FollowInput) -> Option<[f32; 2]> {
    let m = &input.motion;
    let origins = origins(world);
    // Step 1.
    nav.ray_timer -= input.dt;
    nav.path_timer -= input.dt;
    let due = nav.path_timer <= 0.0;
    if (due || nav.recompute)
        && let (Some(route), Some(g)) = (
            world.get_resource::<LevelRoute>(),
            world.get_resource::<SubmarineGraph>(),
        )
    {
        let target = input.tactical.unwrap_or(if input.to_end {
            route.end_exit
        } else {
            route.start_exit
        });
        nav.path = Some(plan(g, &origins, m.position, target, true));
    }
    nav.recompute = false;
    if due {
        nav.path_timer = PATH_INTERVAL;
    }
    // Step 2.
    let (Some(path), Some(g)) = (nav.path.as_mut(), world.get_resource::<SubmarineGraph>()) else {
        nav.ice_spire_warning = false;
        return None;
    };
    let node = |i: usize| g.graph.nodes.get(i);
    // Step 3.
    if let Some(n) = path.current().and_then(node)
        && length(sub(m.position, world_position(&origins, n))) < NODE_REACHED
    {
        path.skip_to_next();
    }
    // Step 4.
    nav.connected_timer -= input.dt;
    if nav.connected_timer <= 0.0 {
        nav.connected = world
            .get_resource::<DockedSubs>()
            .map_or_else(|| vec![input.controlled], |d| d.connected(input.controlled));
        nav.connected_timer = CONNECTED_INTERVAL;
    }
    // Step 5. Matches original behaviour: the stored position of the node
    // (sub-local for an outpost's ring), not its world position.
    if nav.ray_timer <= 0.0
        && let Some(n) = path.next().and_then(node)
    {
        let d = scale(sub(n.pos, m.position), DISPLAY_TO_SIM);
        let l2 = dot(d, d);
        if l2 > 0.001
            && l2 < VISIBLE_DISTANCE * VISIBLE_DISTANCE
            && node_visible(world, m, n.pos, input.own)
        {
            path.skip_to_next();
        }
        nav.ray_timer = RAY_INTERVAL;
    }
    // Step 6.
    let wanted = path.current().and_then(node).map_or([0.0; 2], |n| {
        steering_velocity(
            world_position(&origins, n),
            FOLLOW_SLOW_DOWN,
            m.position,
            m.velocity,
        )
    });
    // Step 7.
    let near = world
        .get_resource::<LevelState>()
        .and_then(|l| l.runtime.as_ref())
        .map(|r| r.cells_near(m.position, CELL_DEPTH))
        .unwrap_or_default();
    let (mut w, warning) = avoid_cells(&near, m);
    nav.ice_spire_warning = warning;
    if let Some(physics) = world.get_resource::<Physics>() {
        for (i, o) in origins.iter().enumerate() {
            if i == input.controlled || nav.connected.contains(&i) {
                continue;
            }
            let Some(b) = physics.0.submarine_borders(i) else {
                continue;
            };
            let a = avoid_sub(m, *o, [b.w as f32, b.h as f32]);
            w = [w[0] + a[0], w[1] + a[1]];
        }
    }
    // Step 8 (the caller lerps the velocity).
    let k = AVOID_RATE * input.dt;
    nav.avoid = [
        nav.avoid[0] + (w[0] - nav.avoid[0]) * k,
        nav.avoid[1] + (w[1] - nav.avoid[1]) * k,
    ];
    Some([
        wanted[0] + nav.avoid[0] * 100.0,
        wanted[1] + nav.avoid[1] * 100.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4000 × 2000 px, at rest unless a velocity is given.
    fn motion(position: [f32; 2], velocity: [f32; 2]) -> SubMotion {
        SubMotion {
            position,
            velocity,
            size: [4000.0, 2000.0],
        }
    }

    /// A square cell of half size `h` around `c`.
    fn square(near: &mut NearCells, c: [f32; 2], h: f32, damaging: bool, dynamic: bool) {
        let p = [
            [c[0] - h, c[1] - h],
            [c[0] + h, c[1] - h],
            [c[0] + h, c[1] + h],
            [c[0] - h, c[1] + h],
        ];
        near.push(c, damaging, dynamic, (0..4).map(|i| [p[i], p[(i + 1) % 4]]));
    }

    /// §9.4, ordinary cells: only the edge facing the sub counts, and only
    /// while the sub moves towards it faster than 1 m/s.
    #[test]
    fn walls_push_back_when_approached() {
        let mut near = NearCells::default();
        // The near face lies at x = 4000.
        square(&mut near, [5000.0, 0.0], 1000.0, false, false);
        assert_eq!(avoid_cells(&near, &motion([0.0; 2], [0.0; 2])).0, [0.0; 2]);
        assert_eq!(
            avoid_cells(&near, &motion([0.0; 2], [1.0, 0.0])).0,
            [0.0; 2]
        );
        // 5 m/s: D = (5000, 1500), R = 5220.15; change = −(R − 4000) ÷ R,
        // times (5 − 1).
        let (w, warning) = avoid_cells(&near, &motion([0.0; 2], [5.0, 0.0]));
        let r = 5000f32.hypot(1500.0);
        assert!((w[0] + (r - 4000.0) / r * 4.0).abs() < 1e-4, "{w:?}");
        assert!(w[1].abs() < 1e-5 && !warning);
        // Moving away: nothing.
        assert_eq!(
            avoid_cells(&near, &motion([0.0; 2], [-5.0, 0.0])).0,
            [0.0; 2]
        );
        // Farther than D on both axes: nothing, even beyond a slow sub.
        let mut far = NearCells::default();
        square(&mut far, [9000.0, 9000.0], 1000.0, false, false);
        assert_eq!(avoid_cells(&far, &motion([0.0; 2], [2.0, 2.0])).0, [0.0; 2]);
    }

    /// §9.4, damaging cells: every edge within the radius pushes, also at
    /// rest; the warning needs movement towards a **damaging** cell.
    #[test]
    fn ice_spires_push_and_warn() {
        // One edge 5000 px to the right: distance 5000 − 2000 = 3000;
        // radius 1.5 × |(3000, 1500)| = 5031.
        let rest = 1.0 - 3000.0 / (1.5 * 3000f32.hypot(1500.0));
        let edge = [[5000.0, -100.0], [5000.0, 100.0]];
        let mut spire = NearCells::default();
        spire.push([5200.0, 0.0], true, false, [edge]);
        let (w, warning) = avoid_cells(&spire, &motion([0.0; 2], [0.0; 2]));
        assert!((w[0] + rest).abs() < 1e-5 && !warning, "{w:?}");
        // Moving towards it at 0.2 m/s adds 0.2.
        let (w, warning) = avoid_cells(&spire, &motion([0.0; 2], [0.2, 0.0]));
        assert!((w[0] + rest + 0.2).abs() < 1e-5 && warning, "{w:?}");
        // Moving away fast: no push, no warning.
        let (w, warning) = avoid_cells(&spire, &motion([0.0; 2], [-1.0, 0.0]));
        assert!(w[0].abs() < 1e-6 && !warning);
        // Floating ice pushes the same way without a warning.
        let mut ice = NearCells::default();
        ice.push([5200.0, 0.0], false, true, [edge]);
        let (w, warning) = avoid_cells(&ice, &motion([0.0; 2], [0.2, 0.0]));
        assert!((w[0] + rest + 0.2).abs() < 1e-5 && !warning);
        // Beyond the radius: nothing.
        let mut far = NearCells::default();
        far.push(
            [9000.0, 0.0],
            true,
            false,
            [[[8500.0, -1.0], [8500.0, 1.0]]],
        );
        assert_eq!(
            avoid_cells(&far, &motion([0.0; 2], [0.2, 0.0])),
            ([0.0; 2], false)
        );
    }

    /// §9.4, other submarines.
    #[test]
    fn other_submarines_push_back() {
        let size = [2000.0, 2000.0];
        // M = (3000, 2000). Side by side at 3000 px, full speed towards it:
        // the sum of distances (3000) is under M.x + M.y → factor 1.
        let w = avoid_sub(&motion([0.0; 2], [3.0, 0.0]), [3000.0, 0.0], size);
        assert!((w[0] + 100.0).abs() < 1e-3 && w[1].abs() < 1e-3, "{w:?}");
        // Half speed → half strength.
        let w = avoid_sub(&motion([0.0; 2], [1.5, 0.0]), [3000.0, 0.0], size);
        assert!((w[0] + 50.0).abs() < 1e-3);
        // Moving away, or beyond 1.2 M: nothing.
        for (v, x) in [(-3.0, 3000.0), (3.0, 3601.0)] {
            let w = avoid_sub(&motion([0.0; 2], [v, 0.0]), [x, 0.0], size);
            assert_eq!(w, [0.0; 2]);
        }
        // At the same place: treated as below-left of us, no NaN.
        let w = avoid_sub(&motion([0.0; 2], [-3.0, -3.0]), [0.0; 2], size);
        assert!(w[0] > 0.0 && (w[0] - w[1]).abs() < 1e-3, "{w:?}");
    }

    fn node(id: u16, sub: Option<usize>, pos: [f32; 2], links: &[u16]) -> RawWaypoint {
        RawWaypoint {
            node: Node {
                id: EntityId(id),
                sub,
                pos,
                hull: None,
                ladder: None,
                stairs: None,
                gap: None,
                door: None,
                ..Node::default()
            },
            links: links.iter().map(|&l| EntityId(l)).collect(),
        }
    }

    fn ids(g: &SubmarineGraph, p: &SteeringPath) -> Vec<u16> {
        p.nodes.iter().map(|&i| g.graph.nodes[i].id.0).collect()
    }

    /// A main path that bends around (1 – 2 – 3 – 4) and a side tunnel
    /// (1 – 5 – 6 – 4) that would be a shortcut; 7 is an outpost node.
    fn network(side: &[u16]) -> SubmarineGraph {
        let all = Graph::build(vec![
            node(1, None, [0.0, 0.0], &[2, 5]),
            node(2, None, [0.0, -10_000.0], &[3]),
            node(3, None, [20_000.0, -10_000.0], &[4]),
            node(4, None, [20_000.0, 0.0], &[7]),
            node(5, None, [8000.0, 0.0], &[6]),
            node(6, None, [14_000.0, 0.0], &[4]),
            node(7, Some(1), [0.0, 0.0], &[]),
            node(8, Some(0), [0.0, 0.0], &[1]),
        ]);
        submarine_graph(
            &all,
            |s| s == 1,
            side.iter().map(|&i| EntityId(i)).collect(),
        )
    }

    /// §9.6: leaving a side-tunnel node costs 1000 m, so the main path wins
    /// although it is longer; without the penalty the shortcut wins.
    #[test]
    fn the_main_path_is_preferred() {
        let origins = [[500.0, 500.0], [21_000.0, 3000.0]];
        let g = network(&[5, 6]);
        assert!(
            g.graph.index_of(EntityId(8)).is_none(),
            "nodes of the moving sub do not take part"
        );
        let to = [21_000.0, 3000.0];
        let p = plan(&g, &origins, [100.0, 0.0], to, true);
        assert_eq!(ids(&g, &p), [1, 2, 3, 4, 7]);
        let p = plan(&g, &origins, [100.0, 0.0], to, false);
        assert_eq!(ids(&g, &p), [1, 5, 6, 4, 7]);
        // Already in the side tunnel it can still get out.
        let p = plan(&g, &origins, [8000.0, 100.0], to, true);
        assert_eq!(p.nodes.first().map(|&i| g.graph.nodes[i].id.0), Some(5));
        assert!(!p.unreachable);
    }

    #[test]
    fn segments_meet_or_not() {
        let hit = segment_intersection([0.0, 0.0], [10.0, 0.0], [5.0, -5.0], [5.0, 5.0]);
        assert_eq!(hit, Some([5.0, 0.0]));
        assert!(segment_intersection([0.0, 0.0], [4.0, 0.0], [5.0, -5.0], [5.0, 5.0]).is_none());
        assert!(segment_intersection([0.0, 0.0], [4.0, 0.0], [0.0, 1.0], [4.0, 1.0]).is_none());
    }
}
