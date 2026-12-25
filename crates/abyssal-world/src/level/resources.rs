// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level resources (stage 22): the minerals and plants on the level walls.
//! Fixed-quantity clusters, abyss clusters and the clusters at path points,
//! all on the synced stream after a reseed, each item with its entity id,
//! rectangle, rotation and the wall it hangs on.
//!
//! Rules: `docs/specs/level-resources.md` §3–§8, Appendix A.

use abyssal_content::prefabs::item::{BodyDef, ItemPrefab};
use abyssal_content::prefabs::level_resource::{
    FixedQuantity, LevelCommonness, LevelResourceDef, ResourcePlacement,
};
use abyssal_core::dotnet_sort::introsort_by;
use abyssal_sim::outpost::dock::own_borders;
use abyssal_sim::{EntityId, Rect as EntityRect};

use super::graph::{CellId, CellType, EdgeId};
use super::math::{IPoint, Rect, Vec2, clamp, inverse_lerp, lerp, rect_intersection_world};
use super::round::Late;
use super::{ExtraWallKind, Level, PositionType, TunnelType};

// Matches original behaviour: the constants of `level-resources.md` §1.1.
/// Largest overlap of neighbours in path, fixed and mission clusters.
pub(super) const MAX_OVERLAP: f32 = 0.4;
/// Resources keep this far from wrecks and the beacon station (px).
const SUB_PADDING: i32 = 4000;
/// How far behind an edge extra walls are looked for (px).
const EXTRA_WALL_PROBE: f32 = 100.0;
/// How far towards a cell's centre the attach cell is looked for (px).
const ATTACH_PROBE: f32 = 150.0;
/// Part of the body's extent an item is pushed off the wall.
const WALL_OFFSET: f32 = 0.7;
/// Tags of which a path point keeps one family.
const EXCLUSIVE_TAGS: [&str; 2] = ["ore", "plant"];

/// A place for a cluster (§4): an edge of a solid cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClusterLocation {
    /// The cell.
    pub cell: CellId,
    /// Its edge.
    pub edge: EdgeId,
    /// The edge's centre.
    pub centre: Vec2,
}

/// An item generation puts into the open level.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelItem {
    /// Entity id.
    pub id: EntityId,
    /// Item prefab index.
    pub prefab: usize,
    /// Rectangle in world coordinates (y = top).
    pub rect: EntityRect,
    /// Item rotation (radians, clockwise).
    pub rotation: f32,
    /// Attached to the wall (else its body is turned by `body_angle`).
    pub attached: bool,
    /// Angle of the body when it is not attached (radians, §6.2 step 6).
    pub body_angle: f32,
    /// The destructible extra wall it hangs on (§8.2 step 3).
    pub host_wall: Option<usize>,
}

/// A placed cluster: indices into [`super::LevelContents::items`].
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceCluster {
    /// Where.
    pub location: ClusterLocation,
    /// Its items.
    pub items: Vec<usize>,
}

/// A point along a tunnel that can hold resources (§5.4).
#[derive(Debug, Clone, PartialEq)]
pub struct PathPoint {
    /// Tunnel index.
    pub tunnel: usize,
    /// Position.
    pub position: Vec2,
    /// The tunnel's own type.
    pub tunnel_type: TunnelType,
    /// It holds resources.
    pub has_resources: bool,
    /// Its clusters.
    pub clusters: Vec<ResourceCluster>,
    /// The exclusive tags of its first resource.
    tags: Vec<&'static str>,
}

/// The size and offset facts of a resource prefab.
#[derive(Debug, Clone)]
struct Resource {
    prefab: usize,
    /// Unscaled sprite size.
    size: [f32; 2],
    scale: f32,
    /// Body extent (sim units) before the wall offset factor.
    extent: Option<f32>,
    /// `RandomOffsetFromWall` of the component.
    random_offset: f32,
    attachable: bool,
    rotates: bool,
    tags: Vec<&'static str>,
}

impl Resource {
    fn new(prefab: usize, p: &ItemPrefab) -> Self {
        Self {
            prefab,
            size: p.size,
            scale: p.scale,
            extent: p.body.as_ref().map(|b| max_extent(b, p.scale)),
            random_offset: LevelResourceDef::of(p).map_or(0.0, |d| d.random_offset),
            attachable: p.attachable,
            rotates: p.allow_rotating,
            tags: EXCLUSIVE_TAGS
                .into_iter()
                .filter(|t| p.tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
                .collect(),
        }
    }
}

/// The largest extent of an item body from its centre in sim units (§6.2
/// step 2; shapes as `physics.md` §3.1).
fn max_extent(b: &BodyDef, scale: f32) -> f32 {
    let (w, h, r) = (
        b.width * 0.01 * scale,
        b.height * 0.01 * scale,
        b.radius * 0.01 * scale,
    );
    if r > 0.0 {
        if w <= 0.0 && h <= 0.0 {
            r
        } else if w > h {
            w / 2.0 + r
        } else {
            h / 2.0 + r
        }
    } else {
        Vec2::new(w * 0.5, h * 0.5).length()
    }
}

/// How many items of width `size` fit an edge (§5.8).
fn capacity(length: f32, size: f32) -> i32 {
    (length / ((1.0f32 - MAX_OVERLAP) * size)).floor() as i32
}

/// The weight of a path point for another cluster (§5.6 step 1).
fn next_cluster_weight(clusters: usize) -> f32 {
    match clusters {
        1 => 5.0,
        2 => 2.5,
        3 => 1.0,
        _ => 0.0,
    }
}

/// `interval.Y²` as the original computes it: a wrapping 32-bit product.
fn reach_squared(interval: IPoint) -> f32 {
    interval.y.wrapping_mul(interval.y) as f32
}

/// Two boxes a submarine blocks (§4 item 1): the padded rectangle whose
/// lower-left corner is the sub's position, and the same rectangle hanging
/// below that corner (the segment test reads it as top-left).
fn blocked_by(r: &Rect, p1: Vec2, p2: Vec2, centre: Vec2) -> bool {
    let inside = |p: Vec2| {
        r.x0() as f32 <= p.x && p.x < r.x1() as f32 && r.y0() as f32 <= p.y && p.y < r.y1() as f32
    };
    let below = Rect::new(r.x, r.y - r.h, r.w, r.h);
    inside(p1) || inside(p2) || inside(centre) || rect_intersection_world(p1, p2, &below).is_some()
}

/// The next point `distance` along the tunnel nodes from `pos` (§5.4 step
/// 2): `Err` with the last node when the tunnel ends before.
fn walk(nodes: &[IPoint], next: &mut usize, pos: Vec2, distance: i32) -> Result<Vec2, Vec2> {
    let mut pos = pos;
    let mut walked = 0.0f32;
    while let Some(node) = nodes.get(*next) {
        let node = node.to_vec2();
        let length = pos.distance(node);
        let t = (distance as f32 - walked) / length;
        if t <= 1.0 {
            return Ok(Vec2::lerp(pos, node, t));
        }
        pos = node;
        *next += 1;
        walked += length;
    }
    Err(pos)
}

impl Level {
    /// The cluster locations of the level (§4), in cell and edge order.
    /// `blocked` are the padded rectangles of the wrecks and the beacon.
    pub(super) fn cluster_locations(&self, blocked: &[Rect]) -> Vec<ClusterLocation> {
        let geo = &self.geometry;
        let mut out = Vec::new();
        for cell in self.grid.all_cells() {
            if geo.cells[cell].cell_type != CellType::Solid {
                continue;
            }
            for &edge in &geo.cells[cell].edges {
                let e = &geo.edges[edge];
                if !e.solid || e.outside_level {
                    continue;
                }
                let centre = e.centre();
                if blocked.iter().any(|r| blocked_by(r, e.p1, e.p2, centre))
                    || self.edge_in_extra_wall(edge, centre)
                {
                    continue;
                }
                out.push(ClusterLocation { cell, edge, centre });
            }
        }
        out
    }

    /// The edge touches or leads into an extra wall (§4 item 2).
    fn edge_in_extra_wall(&self, edge: EdgeId, centre: Vec2) -> bool {
        let geo = &self.geometry;
        self.extra_walls.iter().flat_map(|w| &w.cells).any(|&c| {
            geo.contains(c, centre)
                || geo.contains(
                    c,
                    centre - geo.edge_normal(edge, Some(c)) * EXTRA_WALL_PROBE,
                )
                || geo.cells[c].edges.contains(&edge)
        })
    }

    /// The wall cell an item at `p` hangs on (§8.2).
    pub fn attach_cell(&self, p: Vec2) -> Option<CellId> {
        let geo = &self.geometry;
        self.cells_near(p, 1).into_iter().find(|&c| {
            if geo.cells[c].cell_type != CellType::Solid {
                return false;
            }
            let mut dir = geo.centre(c) - p;
            // Matches original behaviour: no normalising next to the centre.
            if dir.length_squared() > 0.0001 {
                dir = dir.normalize();
            }
            geo.contains(c, p + dir * ATTACH_PROBE)
        })
    }

    /// The destructible extra wall an item at `p` would hang on.
    pub(crate) fn host_wall(&self, p: Vec2) -> Option<usize> {
        let cell = self.attach_cell(p)?;
        self.extra_walls.iter().position(|w| {
            w.kind != ExtraWallKind::SeaFloor && w.destructible.is_some() && w.cells.contains(&cell)
        })
    }

    /// The clusters the mineral scanner can show: path point clusters, then
    /// abyss clusters (§11).
    pub fn resource_clusters(&self) -> impl Iterator<Item = &ResourceCluster> {
        self.contents
            .path_points
            .iter()
            .flat_map(|p| &p.clusters)
            .chain(&self.contents.abyss_resources)
    }
}

/// What the path stages share.
struct Placer {
    resources: Vec<(Resource, LevelCommonness)>,
    /// Smallest and largest commonness above 0, on paths and in caves.
    path_range: (f32, f32),
    cave_range: (f32, f32),
    candidates: Vec<ClusterLocation>,
    placed: i32,
}

impl Placer {
    fn weight(&self, i: usize, t: TunnelType) -> f32 {
        let c = &self.resources[i].1;
        if t == TunnelType::Cave {
            c.cave
        } else {
            c.commonness
        }
    }

    fn take(&mut self, l: &ClusterLocation) {
        if let Some(i) = self
            .candidates
            .iter()
            .position(|c| c.cell == l.cell && c.edge == l.edge)
        {
            self.candidates.remove(i);
        }
    }
}

fn widen(range: &mut (f32, f32), v: f32) {
    if v > 0.0 {
        *range = (range.0.min(v), range.1.max(v));
    }
}

impl Late<'_, '_, '_, '_> {
    /// Stage 22 (§5). The caller has reseeded the stream.
    pub(super) fn level_resources(&mut self) {
        let params = std::sync::Arc::clone(&self.g.level.params);
        let biome = self.g.level.biome.clone();
        let prefabs = self.content.prefabs;
        let mut order: Vec<usize> = (0..prefabs.items.len()).collect();
        order.sort_by_key(|&i| prefabs.items[i].uint_id);
        let mut fixed: Vec<(Resource, FixedQuantity)> = Vec::new();
        let mut placer = Placer {
            resources: Vec::new(),
            path_range: (f32::MAX, f32::MIN),
            cave_range: (f32::MAX, f32::MIN),
            candidates: Vec::new(),
            placed: 0,
        };
        for i in order {
            let p = &prefabs.items[i];
            let rows = ResourcePlacement::of(p);
            if rows.is_empty() {
                continue;
            }
            let common = rows
                .commonness(&params.identifier, &biome)
                .filter(LevelCommonness::can_appear);
            if common.is_none() && rows.fixed(&params.identifier, &biome).is_none() {
                continue;
            }
            let r = Resource::new(i, p);
            // An attachable item without a body cannot attach (§15 item 5).
            if r.attachable && r.extent.is_none() {
                self.warn(format!(
                    "level resource \"{}\" can attach but has no body",
                    p.identifier
                ));
                continue;
            }
            if let Some(c) = common {
                widen(&mut placer.path_range, c.commonness);
                widen(&mut placer.cave_range, c.cave);
                placer.resources.push((r, c));
            } else if let Some(f) = rows.fixed(&params.identifier, &biome) {
                fixed.push((r, f));
            }
        }
        placer.candidates = self.g.level.cluster_locations(&self.blocking_rects());
        self.fixed_resources(&fixed, &mut placer);
        self.abyss_clusters(&mut placer);
        self.make_path_points();
        self.first_clusters(&mut placer);
        self.more_clusters(&mut placer);
    }

    /// The padded rectangles of the wrecks and the beacon station (§4 item
    /// 1), in that order.
    fn blocking_rects(&self) -> Vec<Rect> {
        blocking_rects(&self.g.level, self.world, self.content.prefabs)
    }

    fn edge_length(&self, l: &ClusterLocation) -> f32 {
        let e = &self.g.level.geometry.edges[l.edge];
        e.p1.distance(e.p2)
    }

    /// One pick among the candidates that pass (one draw, none without a
    /// match).
    fn pick_location(
        &mut self,
        candidates: &[ClusterLocation],
        tag: &'static str,
        ok: impl Fn(&Self, &ClusterLocation) -> bool,
    ) -> Option<ClusterLocation> {
        let fitting: Vec<ClusterLocation> =
            candidates.iter().filter(|l| ok(self, l)).copied().collect();
        self.g.rng.pick(fitting.len(), tag).map(|i| fitting[i])
    }

    /// §5.2.
    fn fixed_resources(&mut self, fixed: &[(Resource, FixedQuantity)], placer: &mut Placer) {
        for (r, f) in fixed {
            for _ in 0..f.cluster_quantity {
                let start = self.g.level.start.y as f32;
                let width = self.g.level.width as f32;
                let abyss = self.g.level.abyss.start as f32;
                let Some(l) =
                    self.pick_location(&placer.candidates, "resources.fixed_location", |s, l| {
                        let c = l.centre;
                        let length = s.edge_length(l);
                        (!f.island_specific || s.g.level.geometry.cells[l.cell].island)
                            && (f.allow_at_start || c.y <= start || c.x >= width * 0.25)
                            && (f.allow_at_end || c.y <= start || c.x <= width * 0.75)
                            && length >= r.size[0]
                            && c.y >= abyss
                            && f.cluster_size <= capacity(length, r.size[0])
                    })
                else {
                    break;
                };
                if f.cluster_size < 1 {
                    // The original fails here (§15 item 4).
                    self.warn_once("a fixed-quantity level resource has no cluster size");
                    continue;
                }
                self.place_cluster(r, f.cluster_size, &l, MAX_OVERLAP);
                placer.take(&l);
            }
        }
    }

    /// §5.3.
    fn abyss_clusters(&mut self, placer: &mut Placer) {
        let abyss: Vec<usize> = (0..placer.resources.len())
            .filter(|&i| placer.resources[i].1.abyss > 0.0)
            .collect();
        if abyss.is_empty() {
            return;
        }
        let weights: Vec<f32> = abyss.iter().map(|&i| placer.resources[i].1.abyss).collect();
        let data = self.req.data;
        let p = std::sync::Arc::clone(&self.g.level.params);
        let t = inverse_lerp(
            data.biome.min_difficulty,
            data.biome.adjusted_max_difficulty(),
            self.g.level.difficulty,
        );
        let count = lerp(
            p.abyss_resource_clusters_min as f32,
            p.abyss_resource_clusters_max as f32,
            t,
        ) as i32;
        let top = self.g.level.abyss.start as f32;
        let sizes = p.resource_cluster_size_range;
        for _ in 0..count {
            let Some(k) = self.g.rng.weighted(&weights, "resources.abyss_prefab") else {
                break;
            };
            let r = placer.resources[abyss[k]].0.clone();
            let Some(l) =
                self.pick_location(&placer.candidates, "resources.abyss_location", |s, l| {
                    l.centre.y <= top && s.edge_length(l) >= r.size[0]
                })
            else {
                break;
            };
            let size = self
                .g
                .rng
                .range_i(sizes.x, sizes.y + 1, "resources.abyss_size");
            let items = self.place_cluster(&r, size, &l, 0.0);
            self.g
                .level
                .contents
                .abyss_resources
                .push(ResourceCluster { location: l, items });
            placer.take(&l);
        }
    }

    /// §5.4: the points along every tunnel, with their draws even when the
    /// level takes no resources.
    fn make_path_points(&mut self) {
        let p = std::sync::Arc::clone(&self.g.level.params);
        self.g.level.contents.path_points.clear();
        for i in 0..self.g.level.tunnels.len() {
            let tunnel = &self.g.level.tunnels[i];
            let tunnel_type = tunnel.tunnel_type;
            let cave = tunnel_type == TunnelType::Cave;
            let in_cave = cave
                || tunnel
                    .parent
                    .is_some_and(|q| self.g.level.tunnels[q].tunnel_type == TunnelType::Cave);
            let interval = interval_of(&p, tunnel_type);
            let chance = if in_cave {
                p.cave_resource_spawn_chance
            } else {
                p.resource_spawn_chance
            };
            let nodes = tunnel.nodes.clone();
            let (Some(first), Some(last)) = (nodes.first(), nodes.last()) else {
                self.warn_once("a tunnel without nodes holds no resources");
                continue;
            };
            let last = last.to_vec2();
            let limit = reach_squared(interval);
            let mut pos = first.to_vec2();
            let mut next = 1;
            loop {
                let d = self
                    .g
                    .rng
                    .range_i(interval.x, interval.y, "resources.path_distance");
                let step = walk(&nodes, &mut next, pos, d);
                let at_end = step.is_err();
                pos = step.unwrap_or_else(|end| end);
                let has_resources =
                    chance >= 1.0 || self.g.rng.range_f(0.0, 1.0, "resources.path_roll") <= chance;
                self.g.level.contents.path_points.push(PathPoint {
                    tunnel: i,
                    position: pos,
                    tunnel_type,
                    has_resources,
                    clusters: Vec::new(),
                    tags: Vec::new(),
                });
                if at_end || pos.distance_squared(last) <= limit {
                    break;
                }
            }
        }
    }

    /// §5.5.
    fn first_clusters(&mut self, placer: &mut Placer) {
        let p = std::sync::Arc::clone(&self.g.level.params);
        let top = self.g.level.abyss.start as f32;
        let mut disabled = Vec::new();
        for i in 0..self.g.level.contents.path_points.len() {
            if placer.placed >= p.item_count {
                break;
            }
            let point = &self.g.level.contents.path_points[i];
            if !point.has_resources {
                continue;
            }
            let (at, t) = (point.position, point.tunnel_type);
            let reach = 3.0f32 * reach_squared(interval_of(&p, t));
            introsort_by(&mut placer.candidates, |a, b| {
                let (a, b) = (at.distance_squared(a.centre), at.distance_squared(b.centre));
                a.partial_cmp(&b).map_or(0, |o| o as i32)
            });
            let lvl = &self.g.level;
            let found = placer.candidates.iter().copied().find(|l| {
                let e = &lvl.geometry.edges[l.edge];
                let next_to = match t {
                    TunnelType::MainPath => e.next_to_main_path,
                    TunnelType::SidePath => e.next_to_side_path,
                    TunnelType::Cave => e.next_to_cave,
                };
                let d = at.distance_squared(l.centre);
                next_to
                    && l.centre.y >= top
                    && d <= reach
                    && d <= at.distance_squared(lvl.geometry.centre(l.cell))
                    && !lvl
                        .contents
                        .path_points
                        .iter()
                        .enumerate()
                        .any(|(k, q)| k != i && q.position.distance_squared(l.centre) < d)
            });
            if let Some(l) = found {
                self.create_cluster(placer, i, &l);
                placer.take(&l);
            }
            if self.g.level.contents.path_points[i].clusters.is_empty() {
                disabled.push(i);
            }
        }
        // Points that got nothing move to the end of the list.
        for (moved, i) in disabled.into_iter().enumerate() {
            let mut q = self.g.level.contents.path_points.remove(i - moved);
            q.has_resources = false;
            self.g.level.contents.path_points.push(q);
        }
    }

    /// §5.6.
    fn more_clusters(&mut self, placer: &mut Placer) {
        let cap = self.g.level.params.item_count;
        let mut excluded = vec![false; self.g.level.contents.path_points.len()];
        while placer.placed < cap {
            let available: Vec<(usize, f32)> = self
                .g
                .level
                .contents
                .path_points
                .iter()
                .enumerate()
                .filter(|(i, p)| p.has_resources && !excluded[*i])
                .map(|(i, p)| (i, next_cluster_weight(p.clusters.len())))
                .filter(|(_, w)| *w > 0.0)
                .collect();
            let weights: Vec<f32> = available.iter().map(|(_, w)| *w).collect();
            let Some(k) = self.g.rng.weighted(&weights, "resources.next_point") else {
                break;
            };
            let point = available[k].0;
            let around = self.neighbour_locations(placer, point);
            let Some(k) = self.g.rng.pick(around.len(), "resources.next_location") else {
                excluded[point] = true;
                continue;
            };
            let l = around[k];
            if self.create_cluster(placer, point, &l) {
                placer.take(&l);
            } else {
                excluded[point] = true;
            }
        }
    }

    /// The free edges next to a point's clusters (§5.6 step 3): on the same
    /// cells, else on their neighbours.
    fn neighbour_locations(&self, placer: &Placer, point: usize) -> Vec<ClusterLocation> {
        let geo = &self.g.level.geometry;
        let clusters = &self.g.level.contents.path_points[point].clusters;
        let touches = |a: EdgeId, b: EdgeId| {
            let (a, b) = (&geo.edges[a], &geo.edges[b]);
            a.p1.nearly_equals(b.p1)
                || a.p1.nearly_equals(b.p2)
                || a.p2.nearly_equals(b.p1)
                || a.p2.nearly_equals(b.p2)
        };
        let mut out: Vec<ClusterLocation> = Vec::new();
        let add = |cell: CellId, edge: EdgeId, out: &mut Vec<ClusterLocation>| {
            if out.iter().any(|l| l.edge == edge)
                || clusters.iter().any(|c| c.location.edge == edge)
            {
                return;
            }
            if let Some(l) = placer
                .candidates
                .iter()
                .find(|l| l.cell == cell && l.edge == edge)
            {
                out.push(*l);
            }
        };
        for c in clusters {
            let own = c.location;
            for &e in &geo.cells[own.cell].edges {
                if e != own.edge && touches(e, own.edge) {
                    add(own.cell, e, &mut out);
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
        for c in clusters {
            let own = c.location;
            for &e in &geo.cells[own.cell].edges {
                if e == own.edge {
                    continue;
                }
                let Some(n) = geo.adjacent(e, own.cell) else {
                    continue;
                };
                for &f in &geo.cells[n].edges {
                    if f != e && touches(f, own.edge) {
                        add(n, f, &mut out);
                    }
                }
            }
        }
        out
    }

    /// §5.7: a cluster of path point `point` at `l`; false when nothing was
    /// placed.
    fn create_cluster(&mut self, placer: &mut Placer, point: usize, l: &ClusterLocation) -> bool {
        let p = std::sync::Arc::clone(&self.g.level.params);
        let q = &self.g.level.contents.path_points[point];
        let t = q.tunnel_type;
        let first = q.clusters.is_empty();
        let tags = q.tags.clone();
        let pool: Vec<usize> = (0..placer.resources.len())
            .filter(|&i| {
                first
                    || tags.is_empty()
                    || placer.resources[i].0.tags.iter().any(|x| tags.contains(x))
            })
            .collect();
        let weights: Vec<f32> = pool.iter().map(|&i| placer.weight(i, t)).collect();
        let Some(k) = self.g.rng.weighted(&weights, "resources.path_prefab") else {
            return false;
        };
        let index = pool[k];
        let r = placer.resources[index].0.clone();
        if first {
            self.g.level.contents.path_points[point]
                .tags
                .extend(r.tags.iter().copied());
        }
        let range = if t == TunnelType::Cave {
            placer.cave_range
        } else {
            placer.path_range
        };
        let sizes = p.resource_cluster_size_range;
        let amount = inverse_lerp(range.0, range.1, placer.weight(index, t));
        let mut max = lerp(sizes.x as f32, sizes.y as f32, amount) as i32;
        max = max.min(capacity(self.edge_length(l), r.size[0]));
        if placer.placed.saturating_add(max) > p.item_count {
            max = p.item_count - placer.placed;
        }
        if max < 1 {
            return false;
        }
        let min = sizes.x.min(max);
        let count = if max == 1 {
            1
        } else {
            self.g.rng.range_i(min, max + 1, "resources.path_size")
        };
        let items = self.place_cluster(&r, count, l, MAX_OVERLAP);
        placer.placed += count;
        self.g.level.contents.path_points[point]
            .clusters
            .push(ResourceCluster {
                location: *l,
                items,
            });
        true
    }

    /// §6: `count` items along an edge. Returns their indices in
    /// [`super::LevelContents::items`].
    fn place_cluster(
        &mut self,
        r: &Resource,
        count: i32,
        l: &ClusterLocation,
        max_overlap: f32,
    ) -> Vec<usize> {
        let rng = &mut self.g.rng;
        let items = cluster_layout(&self.g.level, r, count, l, max_overlap, &mut |a, b, tag| {
            rng.range_f(a, b, tag)
        });
        let mut placed = Vec::with_capacity(items.len());
        for i in items {
            match self.world.ids.take_first_free(1) {
                Ok(id) => {
                    self.g.level.contents.items.push(LevelItem { id, ..i });
                    placed.push(self.g.level.contents.items.len() - 1);
                }
                Err(e) => {
                    self.warn_once(&format!("no entity id for a level resource: {e}"));
                }
            }
        }
        placed
    }
}

/// The padded rectangles of the wrecks and the beacon station (§4 item 1).
fn blocking_rects(
    level: &Level,
    world: &abyssal_sim::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) -> Vec<Rect> {
    level
        .contents
        .wrecks
        .iter()
        .map(|w| w.submarine)
        .chain(level.contents.beacon.as_ref().map(|b| b.submarine))
        .filter_map(|s| {
            let sub = world.submarines.get(s)?;
            let b = own_borders(sub, prefabs);
            let (x, y) = (sub.position[0], sub.position[1]);
            let x = if b.w < 0 { x + b.w as f32 } else { x };
            let y = if b.h < 0 { y + b.h as f32 } else { y };
            Some(
                Rect::new(x as i32, y as i32, b.w.abs(), b.h.abs())
                    .inflate(SUB_PADDING, SUB_PADDING),
            )
        })
        .collect()
}

/// `(low, high, tag)`: a draw between the two.
type Draw<'a> = dyn FnMut(f32, f32, &'static str) -> f32 + 'a;

/// §6: `count` items along an edge, without ids.
fn cluster_layout(
    level: &Level,
    r: &Resource,
    count: i32,
    l: &ClusterLocation,
    max_overlap: f32,
    draw: &mut Draw<'_>,
) -> Vec<LevelItem> {
    let (p1, p2, normal) = {
        let geo = &level.geometry;
        let e = &geo.edges[l.edge];
        // Matches original behaviour: the centre is taken with the
        // translation added and taken away again (§6.1 step 6).
        let t = geo.cells[l.cell].translation;
        let centre = geo.centre(l.cell) - t;
        (
            e.p1,
            e.p2,
            super::walls::edge_normal(e.p1, e.p2, Some(centre)),
        )
    };
    let length = p1.distance(p2);
    let size = r.size[0];
    let mut dir = (p2 - p1).div_scalar(length);
    if !dir.x.is_finite() || !dir.y.is_finite() {
        dir = Vec2::ZERO;
    }
    let total = count as f32 * size;
    let min_overlap = clamp(-((length - total) / total), 0.0, max_overlap);
    let mut offsets = vec![0.0f32];
    let mut along = 0.0f32;
    for _ in 1..count {
        let overlap = draw(min_overlap, max_overlap, "resources.overlap");
        along = clamp(along + ((1.0 - overlap) * size) / length, 0.0, 1.0);
        offsets.push(along);
    }
    let start = draw(0.0, 1.0 - along, "resources.start");
    let half = (dir * size).div_scalar(2.0);
    let (a, b) = (p1 + half, p2 - half);
    offsets
        .into_iter()
        .map(|offset| {
            let at = if length < size {
                l.centre
            } else {
                Vec2::lerp(a, b, start + offset)
            };
            item_layout(level, r, at, normal, draw)
        })
        .collect()
}

/// §6.2: one item at `at`, pushed off the wall and turned.
fn item_layout(
    level: &Level,
    r: &Resource,
    at: Vec2,
    normal: Vec2,
    draw: &mut Draw<'_>,
) -> LevelItem {
    let mut rect = EntityRect {
        x: (at.x - r.size[0] / 2.0 * r.scale) as i32,
        y: (at.y + r.size[1] / 2.0 * r.scale) as i32,
        w: (r.size[0] * r.scale) as i32,
        h: (r.size[1] * r.scale) as i32,
    };
    let mut push = match r.extent {
        Some(e) => 100.0 * (e * WALL_OFFSET),
        None => (rect.h / 2) as f32,
    };
    push += r.random_offset * draw(-0.5, 0.5, "resources.wall_offset");
    let offset = normal * push;
    rect.x += offset.x as i32;
    rect.y += offset.y as i32;
    let angle = f64::from(normal.y).atan2(f64::from(normal.x)) as f32;
    let rotation = if r.rotates {
        wrap_angle(
            (-angle + std::f32::consts::FRAC_PI_2)
                .to_degrees()
                .to_radians(),
        )
    } else {
        0.0
    };
    let centre = rect.center();
    let host_wall = if r.attachable {
        level.host_wall(Vec2::new(centre[0], centre[1]))
    } else {
        None
    };
    LevelItem {
        id: EntityId::NULL,
        prefab: r.prefab,
        rect,
        rotation,
        attached: r.attachable,
        body_angle: angle - std::f32::consts::FRAC_PI_2,
        host_wall,
    }
}

/// What a mineral mission wants (§10).
pub struct MissionResources<'a> {
    /// The item prefab.
    pub prefab: usize,
    /// How many.
    pub amount: i32,
    /// Main path, side path, cave or abyss cave.
    pub position: PositionType,
    /// Only in one of these caves, when there are any.
    pub caves: &'a [usize],
    /// Whether an item of the level still hangs where it grew.
    pub still_there: &'a dyn Fn(EntityId) -> bool,
}

impl Level {
    /// A cluster for a mission at a free place on the walls (§10), without
    /// ids; the draws are the synced stream's. Empty when the level has no
    /// place for it.
    pub fn mission_resources(
        &self,
        world: &abyssal_sim::World,
        prefabs: &abyssal_content::prefabs::MapPrefabs,
        wanted: &MissionResources<'_>,
        rng: &mut abyssal_core::random::MtRandom,
    ) -> Vec<LevelItem> {
        let Some(prefab) = prefabs.items.get(wanted.prefab) else {
            return Vec::new();
        };
        let r = Resource::new(wanted.prefab, prefab);
        let mut places = self.cluster_locations(&blocking_rects(self, world, prefabs));
        let taken: Vec<ClusterLocation> = self
            .contents
            .path_points
            .iter()
            .flat_map(|p| &p.clusters)
            .filter(|c| {
                c.items
                    .iter()
                    .any(|&i| (wanted.still_there)(self.contents.items[i].id))
            })
            .map(|c| c.location)
            .collect();
        places.retain(|l| !taken.contains(l));
        if places.is_empty() {
            return Vec::new();
        }
        let has = |t: PositionType| {
            self.positions_of_interest
                .iter()
                .any(|p| p.position_type == t)
        };
        let mut position = wanted.position;
        if !has(position) {
            // Matches original behaviour: the order of the valid types.
            let other = [
                PositionType::Cave,
                PositionType::SidePath,
                PositionType::MainPath,
                PositionType::AbyssCave,
            ]
            .into_iter()
            .find(|&t| t != position && has(t));
            tracing::warn!("mission resources: the level has no {position:?}; using {other:?}");
            position = other.unwrap_or(position);
        }
        let geo = &self.geometry;
        let abyss = self.abyss.start as f32;
        places.retain(|l| {
            let e = &geo.edges[l.edge];
            match position {
                PositionType::MainPath => e.next_to_main_path,
                PositionType::SidePath => e.next_to_side_path,
                PositionType::Cave => e.next_to_cave && l.centre.y >= abyss,
                PositionType::AbyssCave => l.centre.y < abyss,
                _ => true,
            }
        });
        if !wanted.caves.is_empty() {
            places.retain(|l| {
                wanted.caves.iter().any(|&c| {
                    self.caves.get(c).is_some_and(|c| {
                        let a = c.area;
                        (a.x0() as f32..a.x1() as f32).contains(&l.centre.x)
                            && (a.y0() as f32..a.y1() as f32).contains(&l.centre.y)
                    })
                })
            });
        }
        let of_type: Vec<Vec2> = self
            .positions_of_interest
            .iter()
            .filter(|p| p.position_type == position)
            .map(|p| p.position.to_vec2())
            .collect();
        let near = abyssal_core::random::random_index(rng, of_type.len())
            .map_or(Vec2::ZERO, |i| of_type[i]);
        introsort_by(&mut places, |a, b| {
            near.distance_squared(a.centre)
                .total_cmp(&near.distance_squared(b.centre)) as i32
        });
        let length = |l: &ClusterLocation| {
            let e = &geo.edges[l.edge];
            e.p1.distance(e.p2)
        };
        let firm = |c: Option<CellId>| c.is_some_and(|c| !geo.cells[c].destructible);
        let chosen = places
            .iter()
            .find(|l| {
                let e = &geo.edges[l.edge];
                !e.outside_level
                    && (firm(e.cell1) || firm(e.cell2))
                    && wanted.amount <= capacity(length(l), r.size[0])
            })
            .or_else(|| {
                places
                    .iter()
                    .reduce(|a, b| if length(b) > length(a) { b } else { a })
            });
        let Some(chosen) = chosen else {
            tracing::error!("mission resources: no wall for \"{}\"", prefab.identifier);
            return Vec::new();
        };
        cluster_layout(
            self,
            &r,
            wanted.amount,
            chosen,
            MAX_OVERLAP,
            &mut |a, b, _| abyssal_core::random::range_f32(rng, a, b),
        )
    }
}

/// The path point spacing for a tunnel type (§5.4).
fn interval_of(p: &super::LevelGenerationParams, t: TunnelType) -> IPoint {
    if t == TunnelType::Cave {
        p.cave_resource_interval_range
    } else {
        p.resource_interval_range
    }
}

/// An angle in (−π, π].
fn wrap_angle(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let mut a = a % TAU;
    if a > PI {
        a -= TAU;
    } else if a <= -PI {
        a += TAU;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: i32, y: i32) -> IPoint {
        IPoint::new(x, y)
    }

    #[test]
    fn capacity_uses_the_overlapped_width() {
        // `level-resources.md` W3: 300 px hold floor(300 / 70.8) = 4.
        assert_eq!(capacity(300.0, 118.0), 4);
        assert_eq!(capacity(70.0, 118.0), 0);
        assert_eq!(capacity(0.0, 100.0), 0);
    }

    #[test]
    fn walking_skips_zero_length_steps_and_stops_at_the_end() {
        let nodes = [pt(0, 0), pt(0, 0), pt(100, 0), pt(100, 50)];
        let mut next = 1;
        let p = walk(&nodes, &mut next, Vec2::ZERO, 60).expect("inside");
        // 0.6 of the way is a hair more in single precision.
        assert!(p.distance(Vec2::new(60.0, 0.0)) < 1e-4 && next == 2);
        // 40 to the corner, then 20 up.
        let p = walk(&nodes, &mut next, p, 60).expect("inside");
        assert!(p.distance(Vec2::new(100.0, 20.0)) < 1e-4 && next == 3);
        assert!(walk(&nodes, &mut next, p, 40).is_err());
        // Exactly the rest is still inside (t = 1).
        let mut next = 1;
        let p = walk(&nodes[1..3], &mut next, Vec2::ZERO, 100).expect("inside");
        assert_eq!(p, Vec2::new(100.0, 0.0));
        assert_eq!(walk(&nodes[1..3], &mut next, p, 1), Err(p));
        // One node: the walk ends there at once.
        assert_eq!(walk(&nodes[..1], &mut 1, Vec2::ZERO, 5), Err(Vec2::ZERO));
    }

    #[test]
    fn a_sub_blocks_above_its_corner_and_segments_below_it() {
        // §4: the points are tested against the box above the corner, the
        // sides against the box below it.
        let r = Rect::new(0, 0, 100, 100);
        let p = |x, y| Vec2::new(x, y);
        assert!(blocked_by(
            &r,
            p(50.0, 50.0),
            p(300.0, 50.0),
            p(175.0, 50.0)
        ));
        assert!(blocked_by(
            &r,
            p(-300.0, 50.0),
            p(400.0, 50.0),
            p(50.0, 50.0)
        ));
        // Through the lower box without a point in the upper one.
        assert!(blocked_by(
            &r,
            p(-10.0, -50.0),
            p(400.0, -50.0),
            p(195.0, -50.0)
        ));
        // Through the upper box between the tested points.
        assert!(!blocked_by(
            &r,
            p(-10.0, 50.0),
            p(400.0, 50.0),
            p(195.0, 50.0)
        ));
    }

    #[test]
    fn body_extents() {
        let body = |xml: &str| {
            let d = abyssal_xml::Document::parse(xml).expect("xml");
            max_extent(&abyssal_content::prefabs::item::parse_body(&d.root), 0.5)
        };
        // `level-resources.md` §2.6: 0.7 × the extent = 17.5 px for a
        // horizontal capsule of radius 40 and width 20 at scale 0.5.
        let px = |e: f32| e * WALL_OFFSET * 100.0;
        assert!((px(body(r#"<Body radius="40" width="20"/>"#)) - 17.5).abs() < 1e-3);
        assert!((px(body(r#"<Body radius="30" height="50"/>"#)) - 19.25).abs() < 1e-3);
        assert!((px(body(r#"<Body radius="25"/>"#)) - 8.75).abs() < 1e-3);
        assert!((px(body(r#"<Body width="120" height="120"/>"#)) - 29.698).abs() < 1e-2);
    }

    #[test]
    fn weights_of_the_next_cluster() {
        let w: Vec<f32> = (0..5).map(next_cluster_weight).collect();
        assert_eq!(w, [0.0, 5.0, 2.5, 1.0, 0.0]);
    }
}
