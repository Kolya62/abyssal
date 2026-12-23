// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The path graph, start and end node choice, the best-first search and
//! the steering path.
//!
//! Rules: docs/specs/ai-pathfinding.md §3 (graph), §4 (finding a path), §5
//! (steering path).
//!
//! Design: the search is pure. Everything it needs from the world (frames,
//! penalties, filters, visibility rays) comes through [`SearchEnv`], so the
//! worked example of §12.1 runs against a hand-written graph in the tests.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::Entity;

use crate::EntityId;

// Matches original behaviour: path finder constants (ai-pathfinding.md §11).
/// Vertical start-cost threshold (m): 1.5 × the 110 px waypoint height.
const VERTICAL_THRESHOLD: f32 = 1.65;
/// Added to Δy without a ladder or stairs (m).
const VERTICAL_EXTRA: f32 = 10.0;
/// Start/end skip distance inside a submarine (m).
const SKIP_INSIDE: f32 = 100.0;
/// Start/end skip distance outside (m).
const SKIP_OUTSIDE: f32 = 800.0;
/// Start shortcut distance (m): 2 × the default reach.
const START_SHORTCUT: f32 = 2.0;
/// End shortcut (m²).
const END_SHORTCUT: f32 = 1.0;
/// Other-sub, outdoor and door multiplier.
const MULTIPLIER: f32 = 10.0;

/// One path node (a `Path` waypoint) in the graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Node {
    /// The waypoint's id.
    pub id: EntityId,
    /// Submarine (`None` for level waypoints).
    pub sub: Option<usize>,
    /// Position: sub-local px (world px without a submarine).
    pub pos: [f32; 2],
    /// Hull containing the waypoint (`None` = outside).
    pub hull: Option<Entity>,
    /// The ladder item (`ladders`).
    pub ladder: Option<Entity>,
    /// On stairs (§2.2 probe).
    pub stairs: Option<EntityId>,
    /// The connected gap (`gap`).
    pub gap: Option<Entity>,
    /// The connected door (the gap's door).
    pub door: Option<Entity>,
    /// The submarine is a ruin.
    pub ruin: bool,
    /// Disabled.
    pub disabled: bool,
    /// Belongs to a submarine and was outside its hulls when the graph was
    /// built (§2.8).
    pub outer: bool,
    /// A cave tunnel's node without a submarine (§3.3).
    pub cave: bool,
    /// Fully open floor gaps without a door under it (§2.2).
    pub open_gaps: Vec<Entity>,
    /// Connections (node indices) in "node order, then link order".
    pub connections: Vec<usize>,
    /// Obstructed connections (node indices, §2.8).
    pub obstructed: Vec<usize>,
}

impl Node {
    /// Position in metres of the node's own frame.
    pub fn sim_pos(&self) -> Vec2 {
        Vec2::new(self.pos[0] * 0.01, self.pos[1] * 0.01)
    }

    /// Outside every hull.
    pub fn outdoor(&self) -> bool {
        self.hull.is_none()
    }
}

/// The waypoint graph (§3.1): path nodes in list order, orphans dropped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Graph {
    /// Nodes in graph order.
    pub nodes: Vec<Node>,
}

/// A waypoint as loaded, before the graph is built.
#[derive(Debug, Clone, PartialEq)]
pub struct RawWaypoint {
    /// The node (connections empty).
    pub node: Node,
    /// Linked waypoint ids (`linkedtoN`).
    pub links: Vec<EntityId>,
}

impl Graph {
    /// Builds the graph from path waypoints in list order (§3.1): one node
    /// per id (duplicates skipped), connections in node order then link
    /// order, both ways and without duplicates; orphans dropped.
    pub fn build(raw: Vec<RawWaypoint>) -> Self {
        let mut nodes: Vec<Node> = Vec::new();
        let mut links: Vec<Vec<EntityId>> = Vec::new();
        // First node of each id (level graphs have thousands of nodes).
        let mut by_id: abyssal_core::collections::HashMap<EntityId, usize> =
            abyssal_core::collections::HashMap::default();
        for w in raw {
            if by_id.contains_key(&w.node.id) {
                continue;
            }
            by_id.insert(w.node.id, nodes.len());
            nodes.push(w.node);
            links.push(w.links);
        }
        for i in 0..nodes.len() {
            for &l in &links[i].clone() {
                let Some(&j) = by_id.get(&l) else {
                    continue;
                };
                if j == i {
                    continue;
                }
                if !nodes[i].connections.contains(&j) {
                    nodes[i].connections.push(j);
                }
                if !nodes[j].connections.contains(&i) {
                    nodes[j].connections.push(i);
                }
            }
        }
        // Drop orphans and renumber.
        let keep: Vec<bool> = nodes.iter().map(|n| !n.connections.is_empty()).collect();
        let mut map = vec![usize::MAX; nodes.len()];
        let mut next = 0;
        for (i, k) in keep.iter().enumerate() {
            if *k {
                map[i] = next;
                next += 1;
            }
        }
        let nodes = nodes
            .into_iter()
            .zip(keep)
            .filter(|(_, k)| *k)
            .map(|(mut n, _)| {
                n.connections = n.connections.iter().map(|&c| map[c]).collect();
                n
            })
            .collect();
        Self { nodes }
    }

    /// Index of the node of waypoint `id`.
    pub fn index_of(&self, id: EntityId) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
}

/// What the search needs from the world and the character.
pub trait SearchEnv {
    /// Node position in the host frame (m).
    fn temp_pos(&self, n: &Node) -> Vec2;
    /// The caller's node filter.
    fn node_filter(&self, _n: &Node) -> bool {
        true
    }
    /// The caller's start-node filter.
    fn start_filter(&self, _n: &Node) -> bool {
        true
    }
    /// The caller's end-node filter.
    fn end_filter(&self, _n: &Node) -> bool {
        true
    }
    /// The single-node penalty (§4.8); `None` = impassable.
    fn node_penalty(&self, _n: &Node) -> Option<f32> {
        Some(0.0)
    }
    /// The step penalty from `a` to `b` (§4.8, including `b`'s single-node
    /// penalty); `None` = impassable.
    fn step_penalty(&self, _a: &Node, b: &Node) -> Option<f32> {
        self.node_penalty(b)
    }
    /// The node's gap is wide enough (`CanFitThrough`).
    fn gap_fits(&self, _n: &Node) -> bool {
        true
    }
    /// A ray from `from` (host frame, m) to the node is clear (§4.5);
    /// `start` = the start-node check (which knows the current stairs).
    fn visible(&self, _from: Vec2, _n: &Node, _start: bool) -> bool {
        true
    }
    /// The node is inside a submarine for this character (§4.2).
    fn inside_sub(&self, n: &Node) -> bool {
        n.sub.is_some()
    }
    /// The node is in another submarine than the host (§4.2).
    fn other_sub(&self, n: &Node) -> bool;
}

/// A path request (§4.1).
#[derive(Debug, Clone)]
pub struct Request<'a> {
    /// Start (host frame, m).
    pub start: Vec2,
    /// End (host frame, m).
    pub end: Vec2,
    /// The search is inside a submarine (caller flag, §7.1).
    pub inside_submarine: bool,
    /// Outdoor nodes are penalised (caller flag, §7.1).
    pub penalize_outdoor: bool,
    /// Visibility check for end nodes.
    pub check_end_visibility: bool,
    /// Visibility check for start nodes (character path finders).
    pub check_start_visibility: bool,
    /// The extra penalty per step from an outdoor node.
    pub outside_penalty: f32,
    /// The current path (preferred start candidates).
    pub current: Option<&'a SteeringPath>,
    /// The start hull.
    pub start_hull: Option<Entity>,
}

/// A steering path (§5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SteeringPath {
    /// Node indices in path order (empty for an unreachable path).
    pub nodes: Vec<usize>,
    /// Current index.
    pub index: usize,
    /// Unreachable.
    pub unreachable: bool,
    /// Path cost (sum of F except the start).
    pub cost: f32,
    /// Some node lies outside hulls.
    pub has_outdoor: bool,
}

impl SteeringPath {
    /// An unreachable path.
    pub fn unreachable() -> Self {
        Self {
            unreachable: true,
            ..Self::default()
        }
    }

    /// A path through `nodes` of `graph`.
    pub fn new(graph: &Graph, nodes: Vec<usize>, cost: f32) -> Self {
        let has_outdoor = nodes
            .iter()
            .any(|&n| graph.nodes.get(n).is_some_and(Node::outdoor));
        Self {
            nodes,
            index: 0,
            unreachable: false,
            cost,
            has_outdoor,
        }
    }

    /// The current node.
    pub fn current(&self) -> Option<usize> {
        self.nodes.get(self.index).copied()
    }

    /// The next node.
    pub fn next(&self) -> Option<usize> {
        self.nodes.get(self.index + 1).copied()
    }

    /// The previous node.
    pub fn previous(&self) -> Option<usize> {
        self.index
            .checked_sub(1)
            .and_then(|i| self.nodes.get(i).copied())
    }

    /// At the end node.
    pub fn at_end(&self) -> bool {
        self.index + 1 >= self.nodes.len()
    }

    /// Finished (an empty path is finished at once).
    pub fn finished(&self) -> bool {
        self.index >= self.nodes.len()
    }

    /// Advance to the next node.
    pub fn skip_to_next(&mut self) {
        self.index += 1;
    }

    /// Total length (px, world distances) or ∞ when unreachable.
    pub fn total_length(&self, graph: &Graph) -> f32 {
        if self.unreachable {
            return f32::INFINITY;
        }
        self.length_between(graph, 0, self.nodes.len().saturating_sub(1))
    }

    /// Sum of segment lengths from node `i` to node `j` (px).
    pub fn length_between(&self, graph: &Graph, i: usize, j: usize) -> f32 {
        let mut sum = 0.0;
        for k in i..j {
            let (Some(a), Some(b)) = (self.nodes.get(k), self.nodes.get(k + 1)) else {
                break;
            };
            let (a, b) = (&graph.nodes[*a], &graph.nodes[*b]);
            sum += (a.pos[0] - b.pos[0]).hypot(a.pos[1] - b.pos[1]);
        }
        sum
    }
}

/// Valid start or end node (§4.5).
fn valid(env: &dyn SearchEnv, n: &Node, from: Vec2, start: bool, visibility: bool) -> bool {
    if n.disabled || !env.node_filter(n) {
        return false;
    }
    let filter = if start {
        env.start_filter(n)
    } else {
        env.end_filter(n)
    };
    if !filter || env.node_penalty(n).is_none() {
        return false;
    }
    if !n.connections.iter().any(|c| !n.obstructed.contains(c)) {
        return false;
    }
    if !env.gap_fits(n) {
        return false;
    }
    !visibility || env.visible(from, n, start)
}

/// The nodes by value, of equal ones the later first (§4.3 step 5).
fn by_value(mut list: Vec<(f32, usize)>) -> impl Iterator<Item = usize> {
    list.reverse();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    list.into_iter().map(|(_, i)| i)
}

/// The start cost of a node (§4.3 step 2).
fn start_cost(env: &dyn SearchEnv, req: &Request<'_>, n: &Node) -> f32 {
    let p = env.temp_pos(n);
    let dx = (req.start.x - p.x).abs();
    let mut dy = (req.start.y - p.y).abs();
    if req.inside_submarine && !n.ruin {
        if dy > VERTICAL_THRESHOLD && n.ladder.is_none() && n.stairs.is_none() {
            dy += VERTICAL_EXTRA;
        }
        if dy > VERTICAL_THRESHOLD {
            dy *= MULTIPLIER;
        }
    }
    let mut cost = dx + dy;
    if env.other_sub(n) {
        cost *= MULTIPLIER;
    }
    if req.penalize_outdoor && n.outdoor() {
        cost *= MULTIPLIER;
    }
    cost
}

fn end_bias(env: &dyn SearchEnv, req: &Request<'_>, n: &Node) -> f32 {
    let p = env.temp_pos(n);
    ((req.end.x - p.x).abs() + (req.end.y - p.y).abs()) / 100.0
}

/// The start node (§4.3).
pub fn start_node(graph: &Graph, env: &dyn SearchEnv, req: &Request<'_>) -> Option<usize> {
    let mut order: Vec<usize> = Vec::with_capacity(graph.nodes.len());
    if let Some(path) = req.current
        && !path.unreachable
        && path.current().is_some()
    {
        order.extend(path.nodes.iter().rev().copied());
    }
    let mut on_path = vec![false; graph.nodes.len()];
    for &i in &order {
        on_path[i] = true;
    }
    order.extend((0..graph.nodes.len()).filter(|&i| !on_path[i]));
    let skip = if req.inside_submarine {
        SKIP_INSIDE
    } else {
        SKIP_OUTSIDE
    };
    let is_valid = |i: usize| {
        valid(
            env,
            &graph.nodes[i],
            req.start,
            true,
            req.check_start_visibility,
        )
    };
    let mut sorted: Vec<(f32, usize)> = Vec::new();
    for &i in &order {
        let n = &graph.nodes[i];
        let cost = start_cost(env, req, n);
        if cost > skip {
            continue;
        }
        if cost < START_SHORTCUT
            && is_valid(i)
            && env.inside_sub(n) == req.inside_submarine
            && req.start_hull.is_none_or(|h| n.hull == Some(h))
        {
            // Two-step neighbourhood (§4.3 step 4).
            let mut best = (cost + end_bias(env, req, n), i);
            let mut seen = vec![i];
            for &a in &n.connections {
                if !seen.contains(&a) {
                    seen.push(a);
                }
                for &b in &graph.nodes[a].connections {
                    if !seen.contains(&b) {
                        seen.push(b);
                    }
                }
            }
            for &k in &seen {
                if k == i || !is_valid(k) {
                    continue;
                }
                let m = &graph.nodes[k];
                let v = start_cost(env, req, m) + end_bias(env, req, m);
                if v < best.0 {
                    best = (v, k);
                }
            }
            return Some(best.1);
        }
        sorted.push((cost + end_bias(env, req, n), i));
    }
    by_value(sorted).find(|&i| is_valid(i))
}

/// The end node (§4.4).
pub fn end_node(graph: &Graph, env: &dyn SearchEnv, req: &Request<'_>) -> Option<usize> {
    let skip = if req.inside_submarine {
        SKIP_INSIDE * SKIP_INSIDE
    } else {
        SKIP_OUTSIDE * SKIP_OUTSIDE
    };
    let mut sorted: Vec<(f32, usize)> = Vec::new();
    for (i, n) in graph.nodes.iter().enumerate() {
        let p = env.temp_pos(n);
        let mut v = (req.end - p).length_squared();
        if req.inside_submarine {
            if req.penalize_outdoor && n.outdoor() {
                v *= MULTIPLIER;
            }
            if n.door.is_some() {
                v *= MULTIPLIER;
            }
        }
        if env.other_sub(n) {
            v *= MULTIPLIER;
        }
        if v > skip {
            continue;
        }
        let ok = |n: &Node| valid(env, n, req.end, false, req.check_end_visibility);
        if v < END_SHORTCUT && env.inside_sub(n) == req.inside_submarine && ok(n) {
            return Some(i);
        }
        sorted.push((v, i));
    }
    by_value(sorted).find(|&i| {
        valid(
            env,
            &graph.nodes[i],
            req.end,
            false,
            req.check_end_visibility,
        )
    })
}

/// An open node: the lowest F first, of equal ones the last node.
#[derive(Debug, Clone, Copy)]
struct Open {
    f: f32,
    node: usize,
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        // The heap gives the greatest.
        let by_f = other.f.total_cmp(&self.f);
        by_f.then(self.node.cmp(&other.node))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Open {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Unvisited,
    Open,
    Rejected,
    Closed,
}

/// One expansion of the search (for tests and debugging).
#[derive(Debug, Clone, PartialEq)]
pub struct Expansion {
    /// The node expanded.
    pub node: usize,
    /// Its G.
    pub g: f32,
    /// Its F.
    pub f: f32,
}

/// Finds a path (§4.3–§4.6). `trace` receives the expansions.
pub fn find_path(
    graph: &Graph,
    env: &dyn SearchEnv,
    req: &Request<'_>,
    trace: Option<&mut Vec<Expansion>>,
) -> SteeringPath {
    let Some(start) = start_node(graph, env, req) else {
        return SteeringPath::unreachable();
    };
    let Some(end) = end_node(graph, env, req) else {
        return SteeringPath::unreachable();
    };
    search(graph, env, req, start, end, trace)
}

/// The best-first search between two nodes (§4.6).
pub fn search(
    graph: &Graph,
    env: &dyn SearchEnv,
    req: &Request<'_>,
    start: usize,
    end: usize,
    mut trace: Option<&mut Vec<Expansion>>,
) -> SteeringPath {
    if start == end {
        return SteeringPath::new(graph, vec![start], 0.0);
    }
    let count = graph.nodes.len();
    let temp = |i: usize| env.temp_pos(&graph.nodes[i]);
    let target = temp(end);
    let mut state = vec![State::Unvisited; count];
    let mut g = vec![0.0f32; count];
    let mut h = vec![0.0f32; count];
    let mut f = vec![0.0f32; count];
    let mut parent: Vec<Option<usize>> = vec![None; count];
    let mut open = BinaryHeap::new();
    state[start] = State::Open;
    open.push(Open {
        f: 0.0,
        node: start,
    });
    // A node whose F fell is in the heap twice; the old entry comes later
    // and finds it closed. One that must not be entered stays out.
    while let Some(Open { f: seen, node: c }) = open.pop() {
        let n = &graph.nodes[c];
        if state[c] != State::Open
            || seen.to_bits() != f[c].to_bits()
            || !(env.node_filter(n) && env.gap_fits(n))
        {
            continue;
        }
        if let Some(t) = trace.as_deref_mut() {
            t.push(Expansion {
                node: c,
                g: g[c],
                f: f[c],
            });
        }
        if c == end {
            break;
        }
        state[c] = State::Closed;
        let a = n;
        let from = temp(c);
        for &next in &a.connections {
            let b = &graph.nodes[next];
            let mut cost = g[c] + (from - temp(next)).length();
            let penalty = if a.obstructed.contains(&next) {
                None
            } else {
                env.step_penalty(a, b)
            };
            match penalty {
                Some(p) => cost += p,
                None => cost = f32::INFINITY,
            }
            if a.outdoor() {
                cost += req.outside_penalty;
            }
            match state[next] {
                State::Unvisited => {
                    h[next] = (temp(next) - target).length();
                    if cost.is_finite() {
                        g[next] = cost;
                        f[next] = cost + h[next];
                        parent[next] = Some(c);
                        state[next] = State::Open;
                        open.push(Open {
                            f: f[next],
                            node: next,
                        });
                    } else {
                        g[next] = f32::INFINITY;
                        state[next] = State::Rejected;
                    }
                }
                State::Open | State::Rejected => {
                    if cost < g[next] {
                        g[next] = cost;
                        f[next] = cost + h[next];
                        parent[next] = Some(c);
                        state[next] = State::Open;
                        open.push(Open {
                            f: f[next],
                            node: next,
                        });
                    }
                }
                State::Closed => {}
            }
        }
    }
    if parent[end].is_none() {
        return SteeringPath::unreachable();
    }
    let mut nodes = vec![end];
    let mut cost = 0.0;
    let mut at = end;
    while let Some(p) = parent[at] {
        cost += f[at];
        nodes.push(p);
        at = p;
        if nodes.len() > count {
            return SteeringPath::unreachable();
        }
    }
    nodes.reverse();
    SteeringPath::new(graph, nodes, cost)
}
