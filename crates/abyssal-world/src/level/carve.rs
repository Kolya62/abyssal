// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Carving tunnels through the cells, positions of interest, tunnel
//! waypoints, enlarging, islands and enemy spawn points (stage 10).
//!
//! Rules: `docs/specs/level-generation.md` §12.

use abyssal_core::collections::{HashMap, HashSet};

use super::generate::{Gen, LevelGenError};
use super::graph::{CellId, CellType};
use super::math::{Rect, Vec2, segments_intersect};
use super::tunnels::tunnel_distance_squared;
use super::{
    Level, PositionOfInterest, PositionType, SpawnType, TunnelId, TunnelType, Waypoint, WaypointId,
};

/// The path walk of §12.1 over `targets` (non-empty).
pub(super) fn generate_path(level: &mut Level, targets: &[CellId]) -> Vec<CellId> {
    let geo = &mut level.geometry;
    let mut current = targets[0];
    geo.cells[current].cell_type = CellType::Path;
    let mut path = vec![current];
    let mut budget = level.grid.cell_count() / 2;
    let mut visits: HashMap<CellId, u32> = HashMap::default();
    visits.insert(current, 1);
    let mut t = 0usize;
    let last = *targets.last().unwrap_or(&current);
    loop {
        let target_site = geo.site_pos(targets[t]);
        let cur_site = geo.site_pos(current);
        let cur_visits = visits.get(&current).copied().unwrap_or(0);
        let mut best: Option<(CellId, f64)> = None;
        for &e in &geo.cells[current].edges {
            let Some(a) = geo.edges[e].adjacent(current) else {
                continue;
            };
            let s = geo.site_pos(a);
            let mut score = s.distance(target_site) + s.distance(cur_site) * 0.5;
            score *= 1.0 + f64::from(visits.get(&a).copied().unwrap_or(0));
            if geo.edges[e].length_squared() < 150.0 * 150.0 {
                score *= f64::from(10.0f32 / cur_visits.max(1) as f32);
            }
            if best.is_none_or(|(_, b)| score < b) {
                best = Some((a, score));
            }
        }
        let Some((next, _)) = best else {
            tracing::error!("path walk stuck in a cell without neighbours");
            break;
        };
        current = next;
        geo.cells[current].cell_type = CellType::Path;
        path.push(current);
        budget = budget.saturating_sub(1);
        *visits.entry(current).or_insert(0) += 1;
        if current == targets[t] {
            t += 1;
            if t >= targets.len() {
                break;
            }
        }
        if current == last || budget == 0 {
            break;
        }
    }
    if current != last {
        tracing::error!("the tunnel path did not reach its last target");
    }
    path
}

impl Gen<'_, '_> {
    /// Stage 10 (§12), before `Check(VoronoiGen2)`.
    pub(super) fn carve(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        for t in 0..self.level.tunnels.len() {
            self.carve_tunnel(t);
        }
        self.islands();
        self.enemy_spawn_points();
        let first = self
            .level
            .path_cells
            .first()
            .copied()
            .ok_or(LevelGenError::Invalid("no path cells"))?;
        let x = self.level.geometry.site_pos(first).x as i32;
        self.level.start.x = x;
        self.level.start_exit.x = x;
        Ok(())
    }

    fn carve_tunnel(&mut self, t: TunnelId) {
        let lvl = &mut self.level;
        let mut targets: Vec<CellId> = Vec::new();
        for n in lvl.tunnels[t].nodes.clone() {
            if let Some(c) = lvl.closest_cell(n.to_vec2())
                && !targets.contains(&c)
            {
                targets.push(c);
            }
        }
        let path = if targets.is_empty() {
            Vec::new()
        } else {
            generate_path(lvl, &targets)
        };
        lvl.tunnels[t].cells = path;
        let tunnel_type = lvl.tunnels[t].tunnel_type;
        // §12.2 step 1.
        let poi_type = match tunnel_type {
            TunnelType::MainPath => Some(PositionType::MainPath),
            TunnelType::SidePath => Some(PositionType::SidePath),
            TunnelType::Cave => None,
        };
        let special = lvl.special;
        let excluded = [special.start_path, special.end_path, special.end_hole].contains(&Some(t));
        if let Some(position_type) = poi_type.filter(|_| !excluded) {
            let mut distinct: Vec<CellId> = Vec::new();
            let mut seen = HashSet::default();
            for &c in &lvl.tunnels[t].cells {
                if seen.insert(c) {
                    distinct.push(c);
                }
            }
            for c in distinct.iter().step_by(3) {
                let s = lvl.geometry.site_pos(*c);
                lvl.positions_of_interest.push(PositionOfInterest {
                    position: super::math::IPoint::new(s.x as i32, s.y as i32),
                    position_type,
                    cave: None,
                    ruin: None,
                    submarine: None,
                    is_valid: true,
                });
            }
        }
        // Step 2.
        let parent = lvl.tunnels[t].parent;
        let parent_is_cave = parent.is_some_and(|p| lvl.tunnels[p].tunnel_type == TunnelType::Cave);
        let connect = tunnel_type != TunnelType::Cave || parent_is_cave;
        self.tunnel_waypoints(t, if connect { parent } else { None });
        // Step 3.
        let lvl = &mut self.level;
        let width = lvl.tunnels[t].min_width;
        if width > 0 {
            let extra = lvl.too_close_cells_of(&lvl.tunnels[t].cells.clone(), width as f32);
            for c in extra {
                if lvl.geometry.cells[c].cell_type != CellType::Path {
                    lvl.geometry.cells[c].cell_type = CellType::Path;
                    lvl.tunnels[t].cells.push(c);
                }
            }
        }
        // Step 4.
        let cells = lvl.tunnels[t].cells.clone();
        for &c in &cells {
            for &e in &lvl.geometry.cells[c].edges.clone() {
                let edge = &mut lvl.geometry.edges[e];
                match tunnel_type {
                    TunnelType::MainPath => edge.next_to_main_path = true,
                    TunnelType::SidePath => edge.next_to_side_path = true,
                    TunnelType::Cave => edge.next_to_cave = true,
                }
            }
        }
        // Step 5.
        let mut in_list: HashSet<CellId> = lvl.path_cells.iter().copied().collect();
        for c in cells {
            if in_list.insert(c) {
                lvl.path_cells.push(c);
            }
        }
    }

    /// A path waypoint with the rectangle `(x, y, 10, 10)` (§12.3).
    fn rect_waypoint(&mut self, x: i32, y: i32, tunnel: Option<TunnelId>) -> WaypointId {
        self.level.add_waypoint(Waypoint {
            rect: Rect::new(x, y, 10, 10),
            spawn_type: SpawnType::Path,
            tunnel,
            cave: None,
            ruin: None,
            links: Vec::new(),
            entity_id: None,
            removed: false,
            submarine: None,
        })
    }

    /// §12.3 tunnel waypoints, connected to `parent` when given.
    fn tunnel_waypoints(&mut self, t: TunnelId, parent: Option<TunnelId>) {
        let cells = self.level.tunnels[t].cells.clone();
        let mut cell_wps: Vec<WaypointId> = Vec::with_capacity(cells.len());
        let mut prev: Option<WaypointId> = None;
        for (i, &cell) in cells.iter().enumerate() {
            self.level.geometry.cells[cell].cell_type = CellType::Path;
            let site = self.level.geometry.site_pos(cell);
            let centre = self.level.geometry.centre(cell);
            let wp = self.rect_waypoint(site.x as i32, centre.y as i32, Some(t));
            cell_wps.push(wp);
            if i > 0 {
                let mut previous = prev.unwrap_or(wp);
                let (a, b) = (
                    self.level.waypoints[wp].position(),
                    self.level.waypoints[previous].position(),
                );
                let geo = &self.level.geometry;
                let blocked = geo.cells[cell].edges.iter().any(|&e| {
                    geo.edges[e]
                        .adjacent(cell)
                        .is_some_and(|adj| geo.cells[adj].cell_type == CellType::Solid)
                        && segments_intersect(geo.edges[e].p1, geo.edges[e].p2, a, b)
                });
                if blocked {
                    let prev_cell = cells[i - 1];
                    let shared = geo.cells[cell]
                        .edges
                        .iter()
                        .copied()
                        .find(|&e| geo.edges[e].adjacent(cell) == Some(prev_cell));
                    if let Some(e) = shared {
                        let c = geo.edges[e].centre();
                        let mid = self.rect_waypoint(c.x as i32, c.y as i32, Some(t));
                        self.level.link(previous, mid);
                        previous = mid;
                    }
                }
                self.level.link(previous, wp);
                // Look back (step 3).
                let mut j = i as isize - 2;
                while j >= 1 && j > i as isize - 5 {
                    let cj = cells[j as usize];
                    let geo = &self.level.geometry;
                    let found = geo.cells[cell].edges.iter().copied().find(|&e| {
                        let edge = &geo.edges[e];
                        edge.length_squared() >= 30.0 * 30.0
                            && !edge.solid
                            && edge.adjacent(cell) == Some(cj)
                    });
                    if let Some(e) = found {
                        let c = geo.edges[e].centre();
                        let mid = self.rect_waypoint(c.x as i32, c.y as i32, Some(t));
                        self.level.link(cell_wps[j as usize], mid);
                        self.level.link(mid, wp);
                    }
                    j -= 1;
                }
            }
            prev = Some(wp);
        }
        self.level.tunnels[t].waypoints = cell_wps.clone();
        if let (Some(p), Some(&first), Some(&last)) = (parent, cell_wps.first(), cell_wps.last()) {
            for wp in [first, last] {
                if let Some(target) =
                    self.closest_waypoint_of(p, self.level.waypoints[wp].position())
                {
                    self.level.link(wp, target);
                }
            }
        }
    }

    /// The waypoint of tunnel `t` closest to `p` (squared float, first
    /// wins).
    pub(super) fn closest_waypoint_of(&self, t: TunnelId, p: Vec2) -> Option<WaypointId> {
        let mut best: Option<(WaypointId, f32)> = None;
        for &wp in &self.level.tunnels[t].waypoints {
            let d = self.level.waypoints[wp].position().distance_squared(p);
            if best.is_none_or(|(_, b)| d < b) {
                best = Some((wp, d));
            }
        }
        best.map(|(wp, _)| wp)
    }

    /// §12.4 step 1.
    fn islands(&mut self) {
        let lvl = &self.level;
        let w = f64::from(lvl.min_main_path_width);
        let mut guards: Vec<TunnelId> = vec![0];
        guards.extend(
            [
                lvl.special.start_path,
                lvl.special.end_path,
                lvl.special.end_hole,
            ]
            .into_iter()
            .flatten(),
        );
        let geo = &lvl.geometry;
        let mut candidates: Vec<CellId> = Vec::new();
        for &c in &lvl.path_cells {
            let centre = geo.centre(c).trunc();
            let far = guards
                .iter()
                .all(|t| tunnel_distance_squared(centre, &lvl.tunnels[*t].nodes).sqrt() >= w);
            if !far {
                continue;
            }
            let surrounded = geo.cells[c].edges.iter().all(|&e| {
                let edge = &geo.edges[e];
                !edge.next_to_cave
                    && edge
                        .adjacent(c)
                        .is_some_and(|a| geo.cells[a].cell_type == CellType::Path)
            });
            if !surrounded {
                continue;
            }
            if lvl
                .positions_of_interest
                .iter()
                .any(|poi| geo.contains(c, poi.position.to_vec2()))
            {
                continue;
            }
            candidates.push(c);
        }
        for _ in 0..self.level.params.island_count {
            let Some(i) = self.rng.pick(candidates.len(), "islands.pick") else {
                break;
            };
            let c = candidates[i];
            let cell = &mut self.level.geometry.cells[c];
            cell.cell_type = CellType::Solid;
            cell.island = true;
            self.level.path_cells.retain(|p| *p != c);
        }
    }

    /// §12.4 step 2.
    fn enemy_spawn_points(&mut self) {
        let pois = self.level.positions_of_interest.clone();
        for poi in pois {
            let p = poi.position;
            self.level.add_waypoint(Waypoint {
                rect: Rect::new(p.x - 3, p.y + 3, 6, 6),
                spawn_type: SpawnType::Enemy,
                tunnel: None,
                cave: poi.cave,
                ruin: poi.ruin,
                links: Vec::new(),
                entity_id: None,
                removed: false,
                submarine: None,
            });
        }
    }
}
