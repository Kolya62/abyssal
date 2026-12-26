// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Points of paths made by themselves: in rooms, on platforms, stairs and
//! ladders, at openings, and in a ring around the submarine.
//! Rules: `docs/specs/sub-editor/04-hulls-gaps-waypoints.md` §8. The original asks its physics engine what lies between two
//! points; here walls, platforms, stairs and doors are boxes that lines are tried against.

use abyssal_sim::EntityKind;
use abyssal_xml::lossless::RawElement;

use crate::document::{EntityType, Handle};
use crate::history::{Edit, Label};
use crate::session::Session;
use crate::shapes::{Shape, Sort, Turned, rotate};

type Point = [f32; 2];

/// Units in a metre.
const METRE: f32 = 100.0;
/// Between points beside each other.
const STEP: f32 = 100.0;
/// From the edge of a room.
const MARGIN: f32 = 50.0;
/// Above the floor.
const ABOVE: f32 = 110.0;
/// The lowest room or opening that gets a point.
const LOW: f32 = 100.0;

/// What a line is tried against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Wall,
    Platform,
    Stairs,
    /// A door, by its place in the list of doors.
    Door(usize),
}

#[derive(Debug, Clone)]
struct Body {
    what: What,
    shape: Turned,
}

#[derive(Debug, Clone, Copy)]
struct Hit {
    at: Point,
    normal: Point,
    body: usize,
    part: f32,
}

#[derive(Debug, Clone, Default)]
struct Node {
    at: Point,
    links: Vec<usize>,
    /// In a room.
    inside: bool,
    stairs: bool,
    /// Its opening, by its place in the list of openings.
    gap: Option<usize>,
    /// Its ladder, by its place in the list of ladders.
    ladder: Option<usize>,
    gone: bool,
}

struct Opening {
    handle: Handle,
    rect: [f32; 4],
    horizontal: bool,
    /// The rooms at its two sides, by their places.
    rooms: [Option<usize>; 2],
    door: Option<usize>,
}

struct Maker {
    bodies: Vec<Body>,
    hulls: Vec<[f32; 4]>,
    openings: Vec<Opening>,
    ladders: Vec<(Handle, [f32; 4])>,
    /// Left or right: which way they go up.
    stairs: Vec<([f32; 4], f32)>,
    platforms: Vec<[f32; 4]>,
    nodes: Vec<Node>,
}

/// Why no points were made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("couldn't generate waypoints: no hulls found")]
pub struct NoHulls;

fn rect(shape: &Shape) -> [f32; 4] {
    let r = &shape.rect;
    [r.x, r.y, r.w, r.h].map(|v| v as f32)
}

fn holds([x, y, w, h]: [f32; 4], p: Point) -> bool {
    p[0] > x && p[0] < x + w && p[1] < y && p[1] > y - h
}

/// Where a line enters a box first; a line that begins inside does not count.
fn enter(body: &Turned, a: Point, b: Point) -> Option<(f32, Point)> {
    let local = |p: Point| rotate([p[0] - body.center[0], p[1] - body.center[1]], -body.angle);
    let (a, b) = (local(a), local(b));
    let along = [b[0] - a[0], b[1] - a[1]];
    let (mut from, mut to, mut normal) = (0.0_f32, 1.0_f32, [0.0, 0.0]);
    for axis in 0..2 {
        if along[axis].abs() < 1e-6 {
            if a[axis].abs() > body.half[axis] {
                return None;
            }
            continue;
        }
        let side = -along[axis].signum();
        let (near, far) = (
            (side * body.half[axis] - a[axis]) / along[axis],
            (-side * body.half[axis] - a[axis]) / along[axis],
        );
        if near > from {
            from = near;
            normal = [0.0, 0.0];
            normal[axis] = side;
        }
        to = to.min(far);
    }
    (normal != [0.0, 0.0] && from <= to && from <= 1.0).then(|| (from, rotate(normal, body.angle)))
}

impl Maker {
    fn new(session: &Session) -> Self {
        let shapes = session.shapes();
        let sort = |s: Sort| shapes.all.iter().filter(move |x| x.sort == s);
        let hulls: Vec<[f32; 4]> = sort(Sort::Hull).map(rect).collect();
        let (mut bodies, mut stairs, mut platforms) = (Vec::new(), Vec::new(), Vec::new());
        let prefabs = session.prefabs();
        let identifier = |s: &Shape| {
            let entity = session.document().get(s.handle)?;
            Some(entity.element.attr("identifier")?.trim().to_owned())
        };
        for shape in shapes
            .all
            .iter()
            .filter(|s| s.kind == EntityType::Structure)
        {
            let Some(place) = identifier(shape).and_then(|i| prefabs.structure(&i)) else {
                continue;
            };
            let prefab = &prefabs.structures[place];
            let what = if shape.stairs != 0.0 {
                stairs.push((rect(shape), shape.stairs));
                What::Stairs
            } else if prefab.platform {
                platforms.push(rect(shape));
                What::Platform
            } else if prefab.body {
                What::Wall
            } else {
                continue;
            };
            bodies.push(Body {
                what,
                shape: shape.body,
            });
        }
        let mut ladders = Vec::new();
        let mut doors = Vec::new();
        for shape in sort(Sort::Item).filter(|s| s.container.is_none()) {
            let Some(place) = identifier(shape).and_then(|i| prefabs.item(&i)) else {
                continue;
            };
            let prefab = &prefabs.items[place];
            if prefab
                .components
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("ladder"))
            {
                ladders.push((shape.handle, rect(shape)));
            }
            if prefab.door.is_some() {
                bodies.push(Body {
                    what: What::Door(doors.len()),
                    shape: shape.body,
                });
                doors.push(shape.handle);
            }
        }
        let across = |handle: Handle| {
            let records = shapes.world.submarines.first().map(|s| &s.entities);
            let id = session.document().get(handle).and_then(|e| e.id());
            // The document says it, whatever ids the loader gave.
            let own = session
                .document()
                .get(handle)
                .and_then(|e| e.element.attr("horizontal"));
            match own {
                Some(v) => v.trim().eq_ignore_ascii_case("true"),
                None => records.is_some_and(|all| {
                    all.iter().any(|e| {
                        Some(e.id.0) == id && matches!(&e.kind, EntityKind::Gap(g) if g.horizontal)
                    })
                }),
            }
        };
        let openings = sort(Sort::Gap)
            .map(|shape| {
                let (r, horizontal) = (rect(shape), across(shape.handle));
                let middle = shape.position();
                // As far beside it as the loader looks for rooms.
                let side = |way: f32| {
                    let at = if horizontal {
                        [middle[0] + way * (r[2] / 2.0 + 5.0), middle[1]]
                    } else {
                        [middle[0], middle[1] + way * (r[3] / 2.0 + 5.0)]
                    };
                    hulls.iter().position(|h| holds(*h, at))
                };
                Opening {
                    handle: shape.handle,
                    rect: r,
                    horizontal,
                    rooms: [side(-1.0), side(1.0)],
                    door: shape
                        .companion
                        .and_then(|d| doors.iter().position(|x| *x == d)),
                }
            })
            .collect();
        Self {
            bodies,
            hulls,
            openings,
            ladders,
            stairs,
            platforms,
            nodes: Vec::new(),
        }
    }

    fn ray(&self, a: Point, b: Point, fits: &dyn Fn(usize, What) -> bool) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (i, body) in self
            .bodies
            .iter()
            .enumerate()
            .filter(|(i, b)| fits(*i, b.what))
        {
            if let Some((part, normal)) = enter(&body.shape, a, b)
                && best.is_none_or(|h| part < h.part)
            {
                let at = [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part];
                best = Some(Hit {
                    at,
                    normal,
                    body: i,
                    part,
                });
            }
        }
        best
    }

    /// Nothing solid lies between two points; one door may be open.
    fn sees(&self, a: Point, b: Point, open: Option<usize>) -> bool {
        self.ray(a, b, &|_, what| what != Self::door(open))
            .is_none()
    }

    fn door(open: Option<usize>) -> What {
        open.map_or(What::Door(usize::MAX), What::Door)
    }

    fn inside(&self, p: Point) -> bool {
        self.hulls.iter().any(|h| holds(*h, p))
    }

    fn add(&mut self, at: Point) -> usize {
        let inside = self.inside(at);
        self.nodes.push(Node {
            at,
            inside,
            ..Node::default()
        });
        self.nodes.len() - 1
    }

    fn on_stairs(&self, at: Point) -> bool {
        let below = [at[0], at[1] - 1.2 * METRE];
        self.ray(at, below, &|_, w| w == What::Stairs).is_some()
    }

    fn link(&mut self, a: usize, b: usize) {
        if a != b && !self.nodes[a].links.contains(&b) {
            self.nodes[a].links.push(b);
            self.nodes[b].links.push(a);
        }
    }

    fn remove(&mut self, i: usize) {
        self.nodes[i].gone = true;
        for other in std::mem::take(&mut self.nodes[i].links) {
            self.nodes[other].links.retain(|l| *l != i);
        }
    }

    /// The nearest point in a direction (§8.15); `way`: -1 or 1.
    #[allow(clippy::too_many_arguments)]
    fn closest(
        &self,
        from: usize,
        way: f32,
        across: bool,
        window: [f32; 2],
        open: Option<usize>,
        fits: &dyn Fn(usize, &Node) -> bool,
    ) -> Option<usize> {
        let s = &self.nodes[from];
        let mut best: Option<(usize, f32)> = None;
        for (i, node) in self.nodes.iter().enumerate() {
            let d = [node.at[0] - s.at[0], node.at[1] - s.at[1]];
            if i == from || node.gone || d[0].abs() > window[0] || d[1].abs() > window[1] {
                continue;
            }
            let (main, side) = if across { (d[0], d[1]) } else { (d[1], d[0]) };
            if main == 0.0 || main.signum() != way || s.links.contains(&i) || !fits(i, node) {
                continue;
            }
            let mut cost = main.abs() + side.abs() / 5.0;
            if !across && node.ladder.is_some() {
                cost /= 2.0;
            }
            if best.is_none_or(|(_, b)| cost < b) && self.sees(s.at, node.at, open) {
                best = Some((i, cost));
            }
        }
        best.map(|(i, _)| i)
    }

    /// Points along the floor of every room (§8.5).
    fn rooms(&mut self) {
        let mut removed = Vec::new();
        for [x, y, w, h] in self.hulls.clone() {
            if h < LOW {
                continue;
            }
            let (middle, bottom) = ([x + w / 2.0, y - h / 2.0], y - h);
            let floor = [0.0, 0.2, 0.4, -0.2, -0.4].iter().any(|o| {
                let at = [middle[0] + o * w, middle[1]];
                let down = [at[0], bottom - 50.0];
                self.ray(at, down, &|_, what| {
                    matches!(what, What::Wall | What::Platform)
                })
                .is_some()
            });
            if !floor {
                continue;
            }
            let above = if h > 2.0 * ABOVE {
                ABOVE
            } else {
                (h / 2.0).floor()
            };
            let height = bottom + above;
            if w < 150.0 {
                self.add([middle[0], height]);
                continue;
            }
            let mut last = None;
            let mut at = x + MARGIN;
            while at <= x + w - MARGIN {
                let node = self.add([at, height]);
                at += STEP;
                if self.on_stairs(self.nodes[node].at) {
                    removed.push(node);
                    continue;
                }
                if let Some(last) = last {
                    self.link(last, node);
                }
                last = Some(node);
            }
            if last.is_none() {
                self.add([middle[0], height]);
            }
        }
        // On stairs others come; platforms look for all that is there.
        self.along_platforms();
        self.ring();
        for node in removed {
            self.remove(node);
        }
    }

    /// Points over platforms that no other point is near to (§8.7).
    fn along_platforms(&mut self) {
        for [x, y, w, _] in self.platforms.clone() {
            let mut last: Option<usize> = None;
            let mut at = x + MARGIN;
            while at <= x + w - MARGIN {
                let node = self.add([at, y + ABOVE]);
                at += STEP;
                if let Some(last) = last {
                    self.link(last, node);
                }
                let near = [-1.0, 1.0].iter().any(|way| {
                    let other = |i: usize, _: &Node| Some(i) != last;
                    self.closest(node, *way, true, [STEP, ABOVE], None, &other)
                        .is_some()
                });
                last = if near {
                    self.remove(node);
                    None
                } else {
                    Some(node)
                };
            }
        }
    }

    /// The ring around the submarine (§8.8).
    fn ring(&mut self) {
        let mut b = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
        for [x, y, w, h] in &self.hulls {
            b = [b[0].min(*x), b[1].max(*y), b[2].max(x + w), b[3].min(y - h)];
        }
        let center = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let (w0, h0) = (b[2] - b[0], b[1] - b[3]);
        let x = b[0] - 500.0_f32.min(w0 / 4.0);
        let y = b[1] + 500.0_f32.min(h0 / 4.0);
        let w = (w0 + 1500.0_f32.min(w0 / 2.0)).max(200.0);
        let h = (h0 + 1000.0_f32.min(h0 / 2.0)).max(200.0);
        let first = self.nodes.len();
        let mut corners = [[None, None], [None, None]];
        for (row, height) in [y, y - h].into_iter().enumerate() {
            let mut last: Option<usize> = None;
            let mut at = x + STEP;
            while at < x + w - STEP {
                let node = self.add([at, height]);
                match last {
                    Some(last) => self.link(last, node),
                    None => corners[row][0] = Some(node),
                }
                last = Some(node);
                corners[row][1] = last;
                at += STEP;
            }
        }
        for (side, at) in [x, x + w].into_iter().enumerate() {
            let mut last = corners[1][side];
            let mut height = y - h;
            while height < y {
                let node = self.add([at, height]);
                if let Some(last) = last {
                    self.link(last, node);
                }
                last = Some(node);
                height += STEP;
            }
            if let (Some(a), Some(b)) = (last, corners[0][side]) {
                self.link(a, b);
            }
        }
        let ring: Vec<usize> = (first..self.nodes.len()).collect();
        // Towards the walls, but not too near; at the stern farther, where the engine is.
        for &i in &ring {
            let p = self.nodes[i].at;
            let dx = center[0] - p[0];
            let wall = |_: usize, what: What| what == What::Wall;
            let hit = self.ray(p, [center[0] - 0.5 * dx, center[1]], &wall);
            let hit = hit.or_else(|| self.ray(p, [p[0], center[1]], &wall));
            let Some(hit) = hit else { continue };
            let mut away = METRE;
            if dx > 0.0 {
                let half = (h / 2.0).max(1.0);
                let near = (1.0 - (center[1] - p[1]).abs() / half).clamp(0.0, 1.0);
                away = METRE * (1.0 + 2.0 * near);
            }
            let at = [
                hit.at[0] + hit.normal[0] * away,
                hit.at[1] + hit.normal[1] * away,
            ];
            self.nodes[i].at = at;
            self.nodes[i].inside = self.inside(at);
        }
        let mut marked = vec![false; self.nodes.len()];
        let mut before: Option<usize> = None;
        for &i in &ring {
            let p = self.nodes[i].at;
            let to = [center[0] - p[0], center[1] - p[1]];
            let far = to[0].hypot(to[1]).max(1.0);
            let near = [p[0] + to[0] / far * 10.0, p[1] + to[1] / far * 10.0];
            let solid = |_: usize, what: What| matches!(what, What::Wall | What::Door(_));
            let within = self
                .bodies
                .iter()
                .any(|b| b.what == What::Wall && b.shape.contains(p));
            if self.nodes[i].inside || within || self.ray(p, near, &solid).is_some() {
                marked[i] = true;
            } else if before.is_none_or(|b| !marked[b]) {
                let close = |j: &usize| {
                    let q = self.nodes[*j].at;
                    *j != i && !marked[*j] && (q[0] - p[0]).hypot(q[1] - p[1]) < 50.0
                };
                marked[i] = ring.iter().any(close);
            }
            before = Some(i);
        }
        for &i in &ring {
            if marked[i] {
                self.remove(i);
            }
        }
        let left: Vec<usize> = ring.into_iter().filter(|i| !marked[*i]).collect();
        for &i in &left {
            for _ in 0..2 {
                let count = self.nodes[i].links.len();
                if count > 1 {
                    break;
                }
                let reach = if count == 0 { f32::INFINITY } else { 500.0 };
                let p = self.nodes[i].at;
                let mut best: Option<(usize, f32)> = None;
                for &j in &left {
                    let node = &self.nodes[j];
                    let known = node.links.iter().any(|l| self.nodes[i].links.contains(l));
                    if j == i || node.links.len() > 1 || node.links.contains(&i) || known {
                        continue;
                    }
                    let far = (node.at[0] - p[0]).hypot(node.at[1] - p[1]);
                    if far < reach
                        && best.is_none_or(|(_, b)| far < b)
                        && self.sees(p, node.at, None)
                    {
                        best = Some((j, far));
                    }
                }
                if let Some((j, _)) = best {
                    self.link(i, j);
                }
            }
        }
    }

    /// Three points on every flight of stairs (§8.10).
    fn on_flights(&mut self) {
        for ([x, y, w, h], way) in self.stairs.clone() {
            let (up, down) = (y + 32.0, y - h + 100.0);
            // Stairs that go up to the right have their upper end there.
            let ends = if way > 0.0 {
                [[x + 5.0, down], [x + w - 5.0, up]]
            } else {
                [[x + 5.0, up], [x + w - 5.0, down]]
            };
            let ends = ends.map(|at| self.add(at));
            for end in ends {
                for way in [-1.0, 1.0] {
                    let window = [150.0, 50.0];
                    let plain = |i: usize, n: &Node| !ends.contains(&i) && !n.stairs;
                    let other = |i: usize, _: &Node| !ends.contains(&i);
                    let near = { self.closest(end, way, true, window, None, &plain) }
                        .or_else(|| self.closest(end, way, true, window, None, &other));
                    if let Some(near) = near {
                        self.link(end, near);
                    }
                }
            }
            let [a, b] = ends.map(|e| self.nodes[e].at);
            let middle = self.add([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
            self.link(ends[0], middle);
            self.link(middle, ends[1]);
            for i in [ends[0], middle, ends[1]] {
                self.nodes[i].stairs = true;
            }
        }
    }

    /// A chain of points up every ladder (§8.11).
    fn up_ladders(&mut self) {
        let mut chains: Vec<Vec<usize>> = Vec::new();
        for (l, (_, [x, y, w, h])) in self
            .ladders
            .iter()
            .map(|(a, b)| (*a, *b))
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
        {
            let middle = x + w / 2.0;
            let lowest = self.add([middle, y - h + 10.0]);
            // The points that are linked with others beside the ladder.
            let mut hooks = vec![lowest];
            let mut chain = vec![lowest];
            let at = self.nodes[lowest].at;
            let ground = self.ray(at, [at[0], at[1] - METRE], &|_, what| {
                !matches!(what, What::Door(_))
            });
            let start = ground.map_or(at[1], |g| self.bodies[g.body].shape.center[1]) + ABOVE;
            let mut last = lowest;
            if (at[1] - start).abs() > 40.0 && self.inside([middle, start]) {
                let node = self.add([middle, start]);
                self.link(lowest, node);
                hooks.push(node);
                chain.push(node);
                last = node;
            }
            let mut from = self.nodes[last].at;
            let mut seen: Vec<usize> = Vec::new();
            let mut height = from[1] + 75.0;
            while height < y - 1.0 {
                let down = [middle, height];
                let door = self.ray(down, from, &|i, what| {
                    matches!(what, What::Door(_)) && !seen.contains(&i)
                });
                let hit = door.or_else(|| {
                    self.ray(down, from, &|i, what| {
                        !matches!(what, What::Door(_)) && !seen.contains(&i)
                    })
                });
                let node = match hit {
                    Some(hit) => {
                        seen.push(hit.body);
                        let body = self.bodies[hit.body].clone();
                        if let What::Door(d) = body.what {
                            let node = self.add(body.shape.center);
                            self.nodes[node].gap =
                                self.openings.iter().position(|o| o.door == Some(d));
                            from = [middle, body.shape.center[1] - 2.0 * body.shape.half[1]];
                            height = height.max(body.shape.center[1]);
                            node
                        } else {
                            let node = self.add([middle, hit.at[1] + ABOVE]);
                            from = self.nodes[node].at;
                            height = height.max(from[1]);
                            node
                        }
                    }
                    None => {
                        from = down;
                        self.add(down)
                    }
                };
                if hit.is_some() {
                    hooks.push(node);
                }
                self.link(last, node);
                chain.push(node);
                last = node;
                height += 75.0;
            }
            if self.nodes[last].at[1] + 3.0 < y - 40.0 {
                let node = self.add([middle, y - 1.0]);
                self.link(last, node);
                hooks.push(node);
                chain.push(node);
            }
            for &node in &chain {
                self.nodes[node].ladder = Some(l);
            }
            for hook in hooks {
                let gap = self.nodes[hook].gap;
                let hatch = gap.is_some_and(|g| self.openings[g].rooms.iter().any(Option::is_none));
                let open = gap.and_then(|g| self.openings[g].door);
                for way in [-1.0, 1.0] {
                    let near = if hatch {
                        let fits = |i: usize, n: &Node| !chain.contains(&i) && !n.inside;
                        self.closest(hook, way, true, [500.0, 1000.0], open, &fits)
                    } else {
                        let fits = |i: usize, _: &Node| !chain.contains(&i);
                        self.closest(hook, way, true, [150.0, 100.0], open, &fits)
                    };
                    if let Some(near) = near {
                        self.link(hook, near);
                    }
                }
            }
            chains.push(chain);
        }
        // A ladder that goes on above another (§8.12).
        for (l, chain) in chains.iter().enumerate() {
            let height = |i: &&usize| self.nodes[**i].at[1];
            let order = |a: &&usize, b: &&usize| height(a).total_cmp(&height(b));
            let ends = [
                (chain.iter().max_by(order).copied(), 1.0),
                (chain.iter().min_by(order).copied(), -1.0),
            ];
            for (end, way) in ends {
                let Some(end) = end else { continue };
                let other = |_: usize, n: &Node| n.ladder.is_some_and(|o| o != l);
                if let Some(near) = self.closest(end, way, false, [25.0, 50.0], None, &other) {
                    self.link(end, near);
                }
            }
        }
    }

    /// Points in openings (§8.13).
    fn in_openings(&mut self) {
        for g in 0..self.openings.len() {
            let Opening {
                rect: [x, y, w, h],
                horizontal,
                rooms,
                door,
                ..
            } = self.openings[g];
            let between = rooms.iter().all(Option::is_some);
            if horizontal {
                if h < LOW {
                    continue;
                }
                let node = self.add([(x + w / 2.0).floor(), y - h + ABOVE]);
                self.nodes[node].gap = Some(g);
                let window = if between { [150.0, 70.0] } else { [1000.0; 2] };
                for way in [-1.0, 1.0] {
                    if let Some(near) = self.closest(node, way, true, window, door, &|_, _| true) {
                        self.link(node, near);
                    }
                }
                continue;
            }
            let room = rooms.iter().flatten().next().copied();
            let taken = self.nodes.iter().any(|n| !n.gone && n.gap == Some(g));
            let Some(room) = room.filter(|_| !between && w >= 50.0 && !taken) else {
                continue;
            };
            let middle = [x + w / 2.0, y - h / 2.0];
            let node = self.add(middle);
            self.nodes[node].gap = Some(g);
            let hull = self.hulls[room];
            let way = (hull[1] - hull[3] / 2.0 - middle[1]).signum();
            if let Some(near) = self.closest(node, way, false, [50.0, 100.0], door, &|_, _| true) {
                self.link(node, near);
            }
            for way in [-1.0, 1.0] {
                let outside = |_: usize, n: &Node| !n.inside;
                if let Some(near) = self.closest(node, way, true, [500.0, 1000.0], door, &outside) {
                    self.link(node, near);
                }
            }
        }
    }
}

impl Session {
    /// Makes the points of paths anew; spawn points stay. How many there are now.
    pub fn generate_waypoints(&mut self) -> Result<usize, NoHulls> {
        let mut maker = Maker::new(self);
        if maker.hulls.is_empty() {
            return Err(NoHulls);
        }
        maker.rooms();
        maker.on_flights();
        maker.up_ladders();
        maker.in_openings();
        let old: Vec<Handle> = { self.shapes().all.iter() }
            .filter(|s| s.sort == Sort::WayPoint)
            .map(|s| s.handle)
            .collect();
        let ids = |handle: Handle| self.document().get(handle).and_then(|e| e.id());
        let gaps: Vec<Option<u16>> = maker.openings.iter().map(|o| ids(o.handle)).collect();
        let ladders: Vec<Option<u16>> = maker.ladders.iter().map(|(h, _)| ids(*h)).collect();
        let gone: std::collections::HashSet<u16> = old.iter().filter_map(|h| ids(*h)).collect();
        // A point without links leads nowhere.
        let kept: Vec<usize> = { maker.nodes.iter().enumerate() }
            .filter(|(_, n)| !n.gone && !n.links.is_empty())
            .map(|(i, _)| i)
            .collect();
        let prefabs = std::sync::Arc::clone(self.prefabs());
        let label = Label {
            key: "GenerateWaypointsButton",
            args: Vec::new(),
        };
        self.command(label, |edit: &mut Edit<'_>| {
            for handle in old {
                edit.delete(handle);
            }
            let left: Vec<(Handle, EntityType)> = edit
                .document()
                .entities()
                .iter()
                .map(|e| (e.handle, e.kind))
                .collect();
            for (handle, kind) in left {
                edit.change(handle, |e| {
                    crate::references::rewrite(e, kind, &|id| (!gone.contains(&id)).then_some(id));
                });
            }
            let mut made = std::collections::HashMap::new();
            for &i in &kept {
                let node = &maker.nodes[i];
                let mut element = RawElement::new("WayPoint");
                // The file has the corner of a small square.
                element.set_attr("x", (node.at[0] as i32 - 8).to_string());
                element.set_attr("y", (node.at[1] as i32 + 8).to_string());
                element.set_attr("spawn", "Path");
                if let Some(id) = node.gap.and_then(|g| gaps[g]) {
                    element.set_attr("gap", id.to_string());
                }
                if let Some(id) = node.ladder.and_then(|l| ladders[l]) {
                    element.set_attr("ladders", id.to_string());
                }
                let Some(handle) = edit.add(EntityType::WayPoint, element, &prefabs) else {
                    break;
                };
                made.insert(i, handle);
            }
            for (&i, &handle) in &made {
                let id = |l: &usize| edit.document().get(*made.get(l)?)?.id();
                let mut links: Vec<u16> = maker.nodes[i].links.iter().filter_map(id).collect();
                links.sort_unstable();
                edit.change(handle, |element| {
                    for (k, id) in links.iter().enumerate() {
                        element.set_attr(&format!("linkedto{k}"), id.to_string());
                    }
                });
            }
        });
        Ok(kept.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{handle, session};

    fn points(s: &Session) -> Vec<(Point, usize)> {
        let all = s.shapes().all.iter().filter(|s| s.sort == Sort::WayPoint);
        all.map(|p| (p.position(), p.links.len())).collect()
    }

    #[test]
    fn lines_meet_boxes() {
        let body = Turned {
            center: [0.0, 0.0],
            half: [10.0, 5.0],
            angle: 0.0,
        };
        let (part, normal) = enter(&body, [0.0, 25.0], [0.0, -25.0]).unwrap();
        assert!((part - 0.4).abs() < 1e-6 && normal == [0.0, 1.0]);
        assert!(enter(&body, [0.0, 25.0], [0.0, 6.0]).is_none());
        assert!(enter(&body, [20.0, 25.0], [20.0, -25.0]).is_none());
        // Whoever stands in it goes out unhindered.
        assert!(enter(&body, [0.0, 0.0], [0.0, 25.0]).is_none());
        let turned = Turned {
            angle: std::f32::consts::FRAC_PI_2,
            ..body
        };
        let (part, _) = enter(&turned, [0.0, 25.0], [0.0, -25.0]).unwrap();
        assert!((part - 0.3).abs() < 1e-5);
    }

    #[test]
    fn a_room_with_a_floor_gets_a_row_of_points() {
        let mut s = session();
        let before = s.document().entities().len();
        // The wall of the test submarine is its ceiling; as a floor it lies below.
        s.choose(&[handle(&s, 2)], false);
        s.move_by([0, -336]);
        let made = s.generate_waypoints().unwrap();
        let all = points(&s);
        assert_eq!(
            (made, s.document().entities().len()),
            (all.len(), before + made)
        );
        let row: Vec<&(Point, usize)> = all
            .iter()
            .filter(|(p, _)| p[1] == -50.0 && p[0].abs() < 320.0)
            .collect();
        assert!(row.len() >= 6, "{all:?}");
        assert!(all.iter().all(|(_, links)| *links > 0));
        // Around the submarine they are linked in a ring.
        assert!(all.iter().any(|(p, _)| p[1] > 176.0) && all.iter().any(|(p, _)| p[1] < -180.0));
        // Again: the same, not more.
        assert_eq!(s.generate_waypoints(), Ok(made));
        assert!(s.undo() && s.undo());
        assert!(points(&s).is_empty());
    }

    #[test]
    fn without_rooms_there_is_nothing_to_go_through() {
        let mut s = session();
        s.delete(&[handle(&s, 1)]);
        assert_eq!(s.generate_waypoints(), Err(NoHulls));
    }
}
