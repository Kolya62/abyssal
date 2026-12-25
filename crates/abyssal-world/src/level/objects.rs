// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level object placement (stage 21): spawn positions, clustering weights,
//! the main loop, the cave loop and the placement of one object with its
//! child objects. Data only; drawing, triggers at runtime and the object
//! grid belong to the client and the runtime.
//!
//! Rules: `docs/specs/level-objects.md` §4.2–§4.7, §4.9 (§4.8 grid and
//! depth jitter: the client's `view/level_objects.rs`).

use abyssal_content::level_objects::{LevelObjectPrefab, LevelObjectPrefabs, alignment, spawn_pos};
use abyssal_core::perlin::{noise_map, noise01};
use abyssal_core::random::vector;
use abyssal_sim::EntityKind;

use super::graph::{CellId, CellType, Geometry};
use super::math::{IPoint, Vec2, point_segment_distance_squared};
use super::round::Late;
use super::{CaveId, ExtraWallKind, Level, LevelGenError, LevelRng, PositionType, TunnelId};

/// A placed level object (not an entity, §1).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelObject {
    /// Index into `LevelObjectPrefabs::prefabs`.
    pub prefab: usize,
    /// Position (display units) and depth z.
    pub position: [f32; 3],
    /// Scale.
    pub scale: f32,
    /// Rotation in radians.
    pub rotation: f32,
    /// Sprite index (−1 = none; of the active prefab's list, §4.7).
    pub sprite_index: i32,
    /// The cave it was placed in.
    pub parent_cave: Option<CaveId>,
    /// Trigger positions (display units), in trigger order (§4.7 step 4).
    pub triggers: Vec<Vec2>,
}

/// A spawn position (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnPosition {
    /// Edge point 1.
    pub p1: Vec2,
    /// Edge point 2.
    pub p2: Vec2,
    /// Normal (zero for path points).
    pub normal: Vec2,
    /// Types (flag values; `Wall` is the composite 7).
    pub types: Vec<u32>,
    /// Alignment flags.
    pub alignment: u32,
    /// Length.
    pub length: f32,
    /// Noise value (§4.3).
    pub noise: f32,
}

impl SpawnPosition {
    /// §4.2 construction rule.
    pub fn new(p1: Vec2, p2: Vec2, normal: Vec2, types: Vec<u32>, align: u32) -> Self {
        let mut n = if normal.nearly_equals(Vec2::ZERO) {
            Vec2::new(0.0, 1.0)
        } else {
            normal.normalize()
        };
        let point_like = types.iter().any(|t| {
            matches!(
                *t,
                spawn_pos::MAIN_PATH | spawn_pos::LEVEL_START | spawn_pos::LEVEL_END
            )
        });
        let (length, align) = if point_like {
            n = Vec2::ZERO;
            (1000.0, alignment::ANY)
        } else {
            (p1.distance(p2), align)
        };
        let a = noise01(f64::from(p1.x / 10_000.0), f64::from(p1.y / 10_000.0), 0.5);
        let b = noise01(f64::from(p1.x / 20_000.0), f64::from(p1.y / 20_000.0), 0.5);
        Self {
            p1,
            p2,
            normal: n,
            types,
            alignment: align,
            length,
            noise: (a + b) as f32,
        }
    }

    /// §4.3: the weight for a prefab.
    pub fn weight(&self, p: &LevelObjectPrefab) -> f32 {
        if p.clustering_amount <= 0.0 {
            return self.length;
        }
        let c = p.clustering_group;
        let g = noise_map().sample(c, c * 0.3);
        let t = (self.noise + g) % 1.0;
        self.length * f64::from(t).powf(f64::from(p.clustering_amount)) as f32
    }
}

/// Alignment of a wall edge from its normal (§4.2 item 1).
fn alignment_of(n: Vec2) -> u32 {
    if n.y < -0.5 {
        alignment::BOTTOM
    } else if n.y > 0.5 {
        alignment::TOP
    } else if n.x < -0.5 {
        alignment::LEFT
    } else if n.x > 0.5 {
        alignment::RIGHT
    } else {
        0
    }
}

fn contains_flag(set: u32, f: u32) -> bool {
    set & f == f
}

fn alignment_ok(prefab: &LevelObjectPrefab, s: &SpawnPosition) -> bool {
    s.alignment == alignment::ANY || contains_flag(prefab.alignment, s.alignment)
}

/// Wall edge spawn positions of `cells` (§4.2 item 1 or the cave form);
/// `keep` = the edge counts.
fn edge_positions(
    geo: &Geometry,
    cells: &[CellId],
    cave_edges: bool,
    keep: &dyn Fn(Vec2, Vec2) -> bool,
    out: &mut Vec<SpawnPosition>,
) {
    for &c in cells {
        for &e in &geo.cells[c].edges {
            let edge = &geo.edges[e];
            if !edge.solid
                || edge.outside_level
                || edge.next_to_cave != cave_edges
                || !keep(edge.p1, edge.p2)
            {
                continue;
            }
            let n = geo.edge_normal(e, Some(c));
            let types = if cave_edges {
                vec![spawn_pos::CAVE_WALL, spawn_pos::CAVE_WALL]
            } else {
                let mut t = vec![spawn_pos::WALL];
                if edge.next_to_main_path {
                    t.push(spawn_pos::MAIN_PATH_WALL);
                }
                if edge.next_to_side_path {
                    t.push(spawn_pos::SIDE_PATH_WALL);
                }
                t
            };
            out.push(SpawnPosition::new(
                edge.p1,
                edge.p2,
                n,
                types,
                alignment_of(n),
            ));
        }
    }
}

impl Late<'_, '_, '_, '_> {
    /// §4.2: the available spawn positions.
    fn spawn_positions(&self) -> Vec<SpawnPosition> {
        let lvl = &self.g.level;
        let mut out = Vec::new();
        let all: Vec<CellId> = lvl.grid.all_cells().collect();
        edge_positions(&self.g.level.geometry, &all, false, &|_, _| true, &mut out);
        if let Some(i) = lvl.sea_floor_wall {
            let wall = &lvl.extra_walls[i];
            debug_assert_eq!(wall.kind, ExtraWallKind::SeaFloor);
            let mut sea = Vec::new();
            edge_positions(
                &self.g.level.geometry,
                &wall.cells,
                false,
                &|_, _| true,
                &mut sea,
            );
            for s in &mut sea {
                s.types = vec![spawn_pos::SEA_FLOOR];
            }
            out.extend(sea);
        }
        // Ruin and outpost walls.
        let ruin_subs: Vec<usize> = lvl.ruins.iter().filter_map(|r| r.submarine).collect();
        let hull_at = |p: Vec2| {
            self.world.submarines.iter().any(|s| {
                s.entities.iter().any(|h| {
                    matches!(h.kind, EntityKind::Hull(_))
                        && h.rect.contains([p.x - s.position[0], p.y - s.position[1]])
                })
            })
        };
        for (si, sub) in self.world.submarines.iter().enumerate() {
            let kind = if ruin_subs.contains(&si) {
                spawn_pos::RUIN_WALL
            } else if sub.sub_type.eq_ignore_ascii_case("outpost") {
                spawn_pos::OUTPOST_WALL
            } else {
                continue;
            };
            for e in &sub.entities {
                let EntityKind::Structure(s) = &e.kind else {
                    continue;
                };
                let Some(p) = self.content.prefabs.structures.get(s.prefab) else {
                    continue;
                };
                if !p.body || e.hidden_in_game {
                    continue;
                }
                let r = e.rect;
                let (x0, top) = (sub.position[0] + r.x as f32, sub.position[1] + r.y as f32);
                let c = Vec2::new(x0 + r.w as f32 / 2.0, top - r.h as f32 / 2.0);
                if r.w > r.h {
                    let above = hull_at(c + Vec2::new(0.0, 64.0));
                    let below = hull_at(c - Vec2::new(0.0, 64.0));
                    if above && below {
                        continue;
                    }
                    let (p1, p2) = (Vec2::new(x0, c.y), Vec2::new(x0 + r.w as f32, c.y));
                    let (n, a) = if below {
                        (Vec2::new(0.0, 1.0), alignment::BOTTOM)
                    } else {
                        (Vec2::new(0.0, -1.0), alignment::TOP)
                    };
                    out.push(SpawnPosition::new(p1, p2, n, vec![kind], a));
                } else {
                    let left = hull_at(c - Vec2::new(64.0, 0.0));
                    let right = hull_at(c + Vec2::new(64.0, 0.0));
                    if left && right {
                        continue;
                    }
                    let (p1, p2) = (Vec2::new(c.x, top), Vec2::new(c.x, top - r.h as f32));
                    let (n, a) = if left {
                        (Vec2::new(1.0, 0.0), alignment::LEFT)
                    } else {
                        (Vec2::new(-1.0, 0.0), alignment::RIGHT)
                    };
                    out.push(SpawnPosition::new(p1, p2, n, vec![kind], a));
                }
            }
        }
        for poi in &lvl.positions_of_interest {
            if matches!(
                poi.position_type,
                PositionType::MainPath | PositionType::SidePath
            ) {
                let p = poi.position.to_vec2();
                out.push(SpawnPosition::new(
                    p,
                    p + Vec2::new(1.0, 0.0),
                    Vec2::new(0.0, 1.0),
                    vec![spawn_pos::MAIN_PATH],
                    alignment::TOP,
                ));
            }
        }
        for (p, t) in [
            (lvl.start, spawn_pos::LEVEL_START),
            (lvl.end, spawn_pos::LEVEL_END),
        ] {
            let p = p.to_vec2();
            out.push(SpawnPosition::new(
                p - Vec2::new(1.0, 0.0),
                p + Vec2::new(1.0, 0.0),
                Vec2::new(0.0, -1.0),
                vec![t],
                alignment::TOP,
            ));
        }
        out
    }

    /// Stage 21 (`Reset` and the check value are the caller's).
    pub(super) fn level_objects(&mut self) {
        let Some(reg) = self.content.level_objects else {
            self.warn_once("level objects are not placed (no level object content)");
            return;
        };
        let amount = self.g.level.params.level_object_amount;
        let positions = self.spawn_positions();
        let (params_id, old_id, biome) = {
            let p = &self.g.level.params;
            (
                p.identifier.clone(),
                p.old_identifier.clone(),
                self.g.level.biome.clone(),
            )
        };
        let mut available = reg.by_numeric_id();
        let n = reg.prefabs.len();
        let mut cache: Vec<Option<(Vec<usize>, Vec<f32>)>> = vec![None; n];
        let width = self.g.level.width as f32;
        for _ in 0..amount.max(0) {
            let weights: Vec<f32> = available
                .iter()
                .map(|&i| reg.prefabs[i].level_commonness(&params_id, old_id.as_deref(), &biome))
                .collect();
            let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
            if total <= 0.0 {
                continue;
            }
            let Some(k) = self.g.rng.weighted(&weights, "objects.prefab") else {
                continue;
            };
            let pi = available[k];
            let prefab = &reg.prefabs[pi];
            if cache[pi].is_none() {
                let (mut at_start, mut at_end) = (prefab.allow_at_start, prefab.allow_at_end);
                if self.req.duel {
                    let both = at_start && at_end;
                    (at_start, at_end) = (both, both);
                }
                let mut idx = Vec::new();
                let mut w = Vec::new();
                for (j, s) in positions.iter().enumerate() {
                    let typed = s.types.iter().any(|t| contains_flag(prefab.spawn_pos, *t));
                    let centre = (s.p1 + s.p2) * 0.5;
                    if typed
                        && s.length >= prefab.min_surface_width
                        && (at_start || !self.g.level.close_to(centre, true, width * 0.2))
                        && (at_end || !self.g.level.close_to(centre, false, width * 0.2))
                        && alignment_ok(prefab, s)
                    {
                        idx.push(j);
                        w.push(s.weight(prefab));
                    }
                }
                cache[pi] = Some((idx, w));
            }
            let (idx, w) = cache[pi].clone().unwrap_or_default();
            let pos = self.g.rng.weighted(&w, "objects.position").map(|j| idx[j]);
            if pos.is_none() && prefab.spawn_pos != spawn_pos::NONE {
                continue;
            }
            self.place_object(reg, pi, pos.map(|j| &positions[j]), None);
            if prefab.max_count < amount {
                let placed = self
                    .g
                    .level
                    .objects
                    .iter()
                    .filter(|o| o.prefab == pi)
                    .count();
                if placed >= usize::try_from(prefab.max_count).unwrap_or(0) {
                    available.retain(|&x| x != pi);
                }
            }
        }
        self.cave_objects(reg, amount);
    }

    /// §4.5: the cave loop.
    fn cave_objects(&mut self, reg: &LevelObjectPrefabs, main_amount: i32) {
        for cave_id in 0..self.g.level.caves.len() {
            let cave = self.g.level.caves[cave_id].clone();
            let mut available: Vec<usize> = reg
                .by_numeric_id()
                .into_iter()
                .filter(|&i| contains_flag(reg.prefabs[i].spawn_pos, spawn_pos::CAVE_WALL))
                .collect();
            let cells = self.g.level.cave_cells(&cave.tunnels, &|_, _| true);
            let mut positions = Vec::new();
            edge_positions(
                &self.g.level.geometry,
                &cells,
                true,
                &|_, _| true,
                &mut positions,
            );
            let mut cache: Vec<Option<(Vec<usize>, Vec<f32>)>> = vec![None; reg.prefabs.len()];
            for _ in 0..cave.params.level_object_amount.max(0) {
                let weights: Vec<f32> = available
                    .iter()
                    .map(|&i| reg.prefabs[i].cave_commonness(&cave.params.identifier, false))
                    .collect();
                let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
                if total <= 0.0 {
                    continue;
                }
                let Some(k) = self.g.rng.weighted(&weights, "objects.cave_prefab") else {
                    continue;
                };
                let pi = available[k];
                let prefab = &reg.prefabs[pi];
                if cache[pi].is_none() {
                    let mut idx = Vec::new();
                    let mut w = Vec::new();
                    for (j, s) in positions.iter().enumerate() {
                        if s.length >= prefab.min_surface_width && alignment_ok(prefab, s) {
                            idx.push(j);
                            w.push(s.weight(prefab));
                        }
                    }
                    cache[pi] = Some((idx, w));
                }
                let (idx, w) = cache[pi].clone().unwrap_or_default();
                let pos = self
                    .g
                    .rng
                    .weighted(&w, "objects.cave_position")
                    .map(|j| idx[j]);
                if pos.is_none() && prefab.spawn_pos != spawn_pos::NONE {
                    continue;
                }
                self.place_object(reg, pi, pos.map(|j| &positions[j]), Some(cave_id));
                // Matches original behaviour: compares with the main amount.
                let max = usize::try_from(prefab.max_count).unwrap_or(0);
                if main_amount > prefab.max_count && self.g.level.objects.len() > max {
                    let in_cave = self
                        .g
                        .level
                        .objects
                        .iter()
                        .filter(|o| o.prefab == pi && o.parent_cave == Some(cave_id))
                        .take(max)
                        .count();
                    if in_cave >= max {
                        available.retain(|&x| x != pi);
                    }
                }
            }
        }
    }

    /// §4.6: one object in the level.
    fn place_object(
        &mut self,
        reg: &LevelObjectPrefabs,
        pi: usize,
        s: Option<&SpawnPosition>,
        cave: Option<CaveId>,
    ) {
        let level = &mut self.g.level;
        Placer {
            size: [level.width as f32, level.height as f32],
            rng: &mut *self.g.rng,
            objects: &mut level.objects,
        }
        .place_object(reg, pi, s, cave);
    }
}

/// Places objects into a list.
struct Placer<'a, 'r> {
    /// Level size.
    size: [f32; 2],
    rng: &'a mut LevelRng<'r>,
    objects: &'a mut Vec<LevelObject>,
}

impl Placer<'_, '_> {
    /// §4.6–§4.7: one object (and its children).
    fn place_object(
        &mut self,
        reg: &LevelObjectPrefabs,
        pi: usize,
        s: Option<&SpawnPosition>,
        cave: Option<CaveId>,
    ) {
        let prefab = &reg.prefabs[pi];
        let mut r = 0.0f32;
        if prefab.align_with_surface
            && let Some(s) = s
            && s.normal.length_squared() > 0.001
        {
            r = s.normal.x.atan2(s.normal.y);
        }
        r += self.rng.range_f(
            prefab.random_rotation[0],
            prefab.random_rotation[1],
            "objects.rotation",
        );
        let [w, h] = self.size;
        let (mut pos, e) = match s {
            None => {
                let x = self.rng.range_f(0.0, w, "objects.x");
                let y = self.rng.range_f(0.0, h, "objects.y");
                (Vec2::new(x, y), Vec2::new(1.0, 0.0))
            }
            Some(s) => {
                let e = (s.p1 - s.p2).div_scalar(s.length);
                let half = prefab.min_surface_width / 2.0;
                let t = self.rng.range_f(half, s.length - half, "objects.along");
                (s.p2 + e * t, e)
            }
        };
        let off = prefab.random_offset;
        if !super::math::nearly_equal(off[0], 0.0) || !super::math::nearly_equal(off[1], 0.0) {
            match s {
                Some(s) => {
                    let dir = if s.normal.length_squared() > 0.001 {
                        s.normal
                    } else {
                        let v = vector(&mut *self.rng, 1.0);
                        Vec2::new(v[0], v[1])
                    };
                    pos = pos + dir * self.rng.range_f(off[0], off[1], "objects.offset");
                }
                None => tracing::warn!(
                    "level object {}: random offset without a spawn position",
                    prefab.identifier
                ),
            }
        }
        let z = self
            .rng
            .range_f(prefab.depth_range[0], prefab.depth_range[1], "objects.z");
        let scale = self
            .rng
            .range_f(prefab.min_size, prefab.max_size, "objects.scale");
        self.create_object(prefab, pi, pos, z, scale, r, cave);
        for child in &prefab.child_objects {
            let count =
                self.rng
                    .range_i(child.min_count, child.max_count + 1, "objects.child_count");
            for _ in 0..count {
                let candidates: Vec<usize> = reg
                    .by_numeric_id()
                    .into_iter()
                    .filter(|&i| child.names.iter().any(|n| *n == reg.prefabs[i].identifier))
                    .collect();
                if candidates.is_empty() {
                    continue;
                }
                let n = i32::try_from(candidates.len()).unwrap_or(i32::MAX);
                let k = usize::try_from(self.rng.range_i(0, n, "objects.child_pick")).unwrap_or(0);
                let ci = candidates[k.min(candidates.len() - 1)];
                let cp = &reg.prefabs[ci];
                let along = self.rng.range_f(-0.5, 0.5, "objects.child_pos");
                let cpos = pos + e * along * prefab.min_surface_width;
                let cz = self
                    .rng
                    .range_f(cp.depth_range[0], cp.depth_range[1], "objects.z");
                let cs = self.rng.range_f(cp.min_size, cp.max_size, "objects.scale");
                let cr = r + self.rng.range_f(
                    cp.random_rotation[0],
                    cp.random_rotation[1],
                    "objects.rotation",
                );
                self.create_object(cp, ci, cpos, cz, cs, cr, cave);
            }
        }
    }

    /// §4.7 (synced part) and registration without the client grid.
    #[allow(clippy::too_many_arguments)]
    fn create_object(
        &mut self,
        prefab: &LevelObjectPrefab,
        pi: usize,
        pos: Vec2,
        z: f32,
        scale: f32,
        rotation: f32,
        cave: Option<CaveId>,
    ) {
        let mut sprite_index = if prefab.sprites.is_empty() {
            -1
        } else {
            let n = i32::try_from(prefab.sprites.len()).unwrap_or(i32::MAX);
            self.rng.int(n, "objects.sprite")
        };
        let (c, s) = (rotation.cos(), rotation.sin());
        let triggers = prefab
            .triggers
            .iter()
            .map(|t| {
                let o = Vec2::new(t.position[0] * scale, t.position[1] * scale);
                let o = if rotation != 0.0 {
                    Vec2::new(c * o.x + s * o.y, -s * o.x + c * o.y)
                } else {
                    o
                };
                pos + o
            })
            .collect();
        if sprite_index == -1 {
            for o in prefab.overrides.iter().flatten() {
                if !o.sprites.is_empty() {
                    let n = i32::try_from(o.sprites.len()).unwrap_or(i32::MAX);
                    sprite_index = self.rng.int(n, "objects.override_sprite");
                    break;
                }
            }
        }
        self.objects.push(LevelObject {
            prefab: pi,
            position: [pos.x, pos.y, z],
            scale,
            rotation,
            sprite_index,
            parent_cave: cave,
            triggers,
        });
    }
}

impl Level {
    /// The nest objects of a mission (§4.9): on the cave walls within
    /// `radius` of `centre`. The synced streams are reseeded and continue
    /// from there. The caller adds them to the simulation and the view.
    pub fn nest_objects(
        &self,
        reg: &LevelObjectPrefabs,
        cave: CaveId,
        centre: IPoint,
        radius: f32,
        amount: i32,
        rng: &mut LevelRng<'_>,
    ) -> Result<Vec<LevelObject>, LevelGenError> {
        rng.reset().map_err(|_| LevelGenError::Seed)?;
        let Some(cave) = self.caves.get(cave) else {
            return Ok(Vec::new());
        };
        let mut available: Vec<usize> = reg
            .by_numeric_id()
            .into_iter()
            .filter(|&i| contains_flag(reg.prefabs[i].spawn_pos, spawn_pos::NEST_WALL))
            .collect();
        let near = |a: Vec2, b: Vec2| {
            point_segment_distance_squared(centre, a.trunc(), b.trunc())
                <= f64::from(radius).powi(2)
        };
        let cells = self.cave_cells(&cave.tunnels, &near);
        let mut positions = Vec::new();
        edge_positions(&self.geometry, &cells, true, &near, &mut positions);
        let mut out: Vec<LevelObject> = Vec::new();
        for _ in 0..amount.max(0) {
            let weights: Vec<f32> = available
                .iter()
                .map(|&i| reg.prefabs[i].cave_commonness(&cave.params.identifier, true))
                .collect();
            let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
            if total <= 0.0 {
                continue;
            }
            let Some(k) = rng.weighted(&weights, "objects.nest_prefab") else {
                continue;
            };
            let pi = available[k];
            let prefab = &reg.prefabs[pi];
            let fitting: Vec<&SpawnPosition> = positions
                .iter()
                .filter(|s| s.length >= prefab.min_surface_width && alignment_ok(prefab, s))
                .collect();
            let w: Vec<f32> = fitting.iter().map(|s| s.weight(prefab)).collect();
            let at = rng
                .weighted(&w, "objects.nest_position")
                .map(|j| fitting[j]);
            if at.is_none() && prefab.spawn_pos != spawn_pos::NONE {
                continue;
            }
            Placer {
                size: [self.width as f32, self.height as f32],
                rng: &mut *rng,
                objects: &mut out,
            }
            .place_object(reg, pi, at, None);
            let placed = self
                .objects
                .iter()
                .chain(&out)
                .filter(|o| o.prefab == pi)
                .count();
            if placed >= usize::try_from(prefab.max_count).unwrap_or(0) {
                available.retain(|&x| x != pi);
            }
        }
        Ok(out)
    }

    /// The solid cells at the kept cave edges of a cave's tunnels, first
    /// occurrences only (§4.5 step 2).
    fn cave_cells(&self, tunnels: &[TunnelId], keep: &dyn Fn(Vec2, Vec2) -> bool) -> Vec<CellId> {
        let geo = &self.geometry;
        let mut cells: Vec<CellId> = Vec::new();
        for &t in tunnels {
            for &c in &self.tunnels[t].cells {
                for &e in &geo.cells[c].edges {
                    let e = &geo.edges[e];
                    if !e.next_to_cave || !keep(e.p1, e.p2) {
                        continue;
                    }
                    for side in [e.cell1, e.cell2].into_iter().flatten() {
                        if geo.cells[side].cell_type == CellType::Solid && !cells.contains(&side) {
                            cells.push(side);
                        }
                    }
                }
            }
        }
        cells
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_like_positions_and_alignment() {
        let s = SpawnPosition::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            vec![spawn_pos::MAIN_PATH],
            alignment::TOP,
        );
        assert_eq!(s.length, 1000.0);
        assert_eq!(s.normal, Vec2::ZERO);
        assert_eq!(s.alignment, alignment::ANY);
        let w = SpawnPosition::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(300.0, 400.0),
            Vec2::ZERO,
            vec![spawn_pos::WALL],
            alignment::TOP,
        );
        assert_eq!(w.length, 500.0);
        assert_eq!(w.normal, Vec2::new(0.0, 1.0));
        assert_eq!(alignment_of(Vec2::new(0.0, -1.0)), alignment::BOTTOM);
        assert_eq!(alignment_of(Vec2::new(0.6, 0.4)), alignment::RIGHT);
        assert_eq!(alignment_of(Vec2::new(0.4, 0.4)), 0);
        // The composite `Wall` type needs all three wall bits.
        assert!(!contains_flag(
            spawn_pos::MAIN_PATH_WALL | spawn_pos::SIDE_PATH_WALL,
            spawn_pos::WALL
        ));
        assert!(contains_flag(
            spawn_pos::WALL | spawn_pos::RUIN_WALL,
            spawn_pos::WALL
        ));
    }
}
