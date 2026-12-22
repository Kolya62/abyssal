// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Removing cells and holes (stage 11), ruin slots (stage 12), the final
//! cell sets, mirroring, the grid, cave passages and destructible cave
//! walls (stage 13).
//!
//! Rules: `docs/specs/level-generation.md` §13–§16 (§21.3 for the
//! intermediate waypoints of the cave passages).

use abyssal_core::collections::HashSet;
use std::sync::Arc;

use super::generate::{Gen, LevelGenError};
use super::graph::{CellId, CellType};
use super::math::{IPoint, Rect, Vec2, gift_wrap, lerp, nearly_equal, segments_intersect};
use super::{
    Destructible, ExtraWall, ExtraWallKind, SpawnType, TunnelType, WallBody, Waypoint, WaypointId,
};

impl Gen<'_, '_> {
    /// §13 (stage 11).
    pub(super) fn remove_cells(&mut self) {
        let lvl = &mut self.level;
        let path: HashSet<CellId> = lvl.path_cells.iter().copied().collect();
        let mut solid: Vec<CellId> = Vec::new();
        if lvl.params.no_level_geometry {
            for &c in &lvl.cells {
                lvl.geometry.cells[c].cell_type = CellType::Removed;
            }
        } else {
            solid = lvl
                .cells
                .iter()
                .copied()
                .filter(|c| !path.contains(c))
                .collect();
        }
        // Border cells.
        let h = lvl.height as f32;
        let geo = &mut lvl.geometry;
        solid.retain(|&c| {
            let border = geo.cells[c].edges.iter().any(|&e| {
                let edge = &geo.edges[e];
                edge.adjacent(c).is_none() && !nearly_equal(edge.p1.y, h)
            });
            if border {
                geo.cells[c].cell_type = CellType::Removed;
            }
            !border
        });
        lvl.solid_cells = solid;
        self.holes();
        let lvl = &mut self.level;
        let half_h = f64::from(lvl.height / 2);
        for &c in &lvl.solid_cells {
            if lvl.geometry.site_pos(c).y >= half_h {
                for e in lvl.geometry.cells[c].edges.clone() {
                    lvl.geometry.edges[e].outside_level = true;
                }
            }
        }
        for island in &mut lvl.abyss_islands {
            let geo = &lvl.geometry;
            island
                .cells
                .retain(|c| geo.cells[*c].cell_type != CellType::Path);
            lvl.solid_cells.extend(island.cells.iter().copied());
        }
    }

    /// §13 step 4.
    fn holes(&mut self) {
        let (w, h) = (self.level.width, self.level.height);
        let limits = Rect::new(w / 5, 0, w - 2 * (w / 5), h / 2);
        let prob = self.level.params.bottom_hole_probability;
        let solid = self.level.solid_cells.clone();
        for c in solid {
            let geo = &self.level.geometry;
            if geo.cells[c]
                .edges
                .iter()
                .any(|e| geo.edges[*e].next_to_cave)
            {
                continue;
            }
            if self.rng.range_f(0.0, 1.0, "holes.chance") > prob {
                continue;
            }
            let geo = &self.level.geometry;
            if !limits.contains_strict(geo.site_pos(c)) {
                continue;
            }
            let centre = geo.centre(c);
            let mut best: Option<(IPoint, f32)> = None;
            for t in &self.level.tunnels {
                for n in &t.nodes {
                    let d = (centre.x - n.x as f32).abs();
                    if best.is_none_or(|(_, b)| d < b) {
                        best = Some((*n, d));
                    }
                }
            }
            let Some((node, _)) = best else { continue };
            if (node.y as f32) < centre.y {
                continue;
            }
            self.level.path_cells.push(c);
        }
    }

    /// §14 ruin slots (stage 12).
    pub(super) fn ruin_slots(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let p = Arc::clone(&self.level.params);
        let mut count = if p.min_ruin_count >= 0 && p.max_ruin_count > 0 {
            self.rng
                .range_i(p.min_ruin_count, p.max_ruin_count + 1, "ruins.count")
        } else {
            p.ruin_count
        };
        let forced = self.input.mission_requires_ruin;
        if forced {
            count = count.max(1);
        }
        if count > 0 {
            self.rebuild_distance_field(Some(&[]));
        }
        for _ in 0..count {
            if !forced && self.rng.range_f(0.0, 1.0, "ruins.chance") >= p.ruin_spawn_probability {
                continue;
            }
            let lvl = &self.level;
            let left = lvl.start.x.max(2500);
            let limits = Rect::new(
                left,
                5000,
                lvl.end.x.min(lvl.width - 2500) - left,
                lvl.height - 5000,
            );
            let d = (5000 + lvl.min_main_path_width) as f32 * 1.2;
            let pos = self.find_pos_away_from_main_path(f64::from(d), true, Some(limits))?;
            self.level.ruin_positions.push(pos);
            let ruins = self.level.ruin_positions.clone();
            self.rebuild_distance_field(Some(&ruins));
        }
        Ok(())
    }

    /// §15 (stage 13): final path cells, mirroring and the grid.
    pub(super) fn final_cells(&mut self) {
        let lvl = &mut self.level;
        let path: HashSet<CellId> = lvl.path_cells.iter().copied().collect();
        for &c in &lvl.path_cells {
            for e in lvl.geometry.cells[c].edges.clone() {
                lvl.geometry.edges[e].outside_level = false;
            }
            lvl.geometry.cells[c].cell_type = CellType::Path;
        }
        lvl.solid_cells.retain(|c| !path.contains(c));
        lvl.grid.clear();
        if lvl.mirrored {
            self.mirror();
        }
        let lvl = &mut self.level;
        for &c in &lvl.solid_cells {
            if let Some((bx, by)) = lvl.grid.bucket_of(lvl.geometry.site_pos(c), (0, 0)) {
                lvl.grid.push(bx, by, c);
            }
        }
    }

    /// §15.2.
    fn mirror(&mut self) {
        let lvl = &mut self.level;
        let w = lvl.width;
        let wf = w as f32;
        let wd = f64::from(w);
        let geo = &mut lvl.geometry;
        let mirror_site = |sites: &mut Vec<super::graph::Site>, s: usize| {
            let site = &mut sites[s];
            if site.mirrored {
                return;
            }
            let mut x = site.pos.x;
            let r = x % 2000.0;
            if (0.0..1.0).contains(&r) {
                x += 1.0;
            }
            site.pos.x = wd - x;
            site.mirrored = true;
        };
        let cells: Vec<CellId> = lvl
            .solid_cells
            .iter()
            .chain(lvl.path_cells.iter())
            .copied()
            .collect();
        for c in cells {
            for e in geo.cells[c].edges.clone() {
                let edge = &mut geo.edges[e];
                if edge.mirrored {
                    continue;
                }
                edge.mirrored = true;
                edge.p1.x = wf - edge.p1.x;
                edge.p2.x = wf - edge.p2.x;
                let (s1, s2) = (edge.site1, edge.site2);
                for s in [s1, s2].into_iter().flatten() {
                    mirror_site(&mut geo.sites, s);
                }
            }
        }
        for island in &mut lvl.abyss_islands {
            island.area.x = w - island.area.x1();
            for &c in &island.cells {
                let s = geo.cells[c].site;
                mirror_site(&mut geo.sites, s);
            }
        }
        let mx = |p: &mut IPoint| p.x = w - p.x;
        for r in &mut lvl.ruin_positions {
            mx(r);
        }
        for cave in &mut lvl.caves {
            cave.area.x = w - cave.area.x1();
            mx(&mut cave.start);
            mx(&mut cave.end);
        }
        for t in &mut lvl.tunnels {
            for n in &mut t.nodes {
                mx(n);
            }
        }
        for poi in &mut lvl.positions_of_interest {
            mx(&mut poi.position);
        }
        let half = (w / 2) as f32;
        for wp in &mut lvl.waypoints {
            let shift = (2.0 * (half - wp.position().x)) as i32;
            wp.rect.x += shift;
        }
        for p in &mut lvl.sea_floor.points {
            mx(p);
        }
        lvl.sea_floor.points.reverse();
        mx(&mut lvl.start);
        mx(&mut lvl.end);
        mx(&mut lvl.start_exit);
        mx(&mut lvl.end_exit);
        let ruins = lvl.ruin_positions.clone();
        self.rebuild_distance_field(Some(&ruins));
    }

    /// A path waypoint at a position (6 × 6 rectangle around it).
    pub(super) fn point_waypoint(&mut self, p: Vec2, cave: Option<usize>) -> WaypointId {
        let (x, y) = (p.x as i32, p.y as i32);
        self.level.add_waypoint(Waypoint {
            rect: Rect::new(x - 3, y + 3, 6, 6),
            spawn_type: SpawnType::Path,
            tunnel: None,
            cave,
            ruin: None,
            links: Vec::new(),
            entity_id: None,
            removed: false,
            submarine: None,
        })
    }

    /// §21.3: connects `a` to `b` with intermediate path waypoints every
    /// `interval` px; returns the new points.
    pub(super) fn connect_with_points(
        &mut self,
        a: WaypointId,
        b: WaypointId,
        interval: f32,
    ) -> Vec<WaypointId> {
        let pa = self.level.waypoints[a].position();
        let pb = self.level.waypoints[b].position();
        let d = pa.distance(pb);
        let mut prev = a;
        let mut new = Vec::new();
        let mut s = interval;
        while s < d - interval {
            let p = pa + (pb - pa).div_scalar(d) * s;
            let wp = self.point_waypoint(p, None);
            self.level.link(prev, wp);
            new.push(wp);
            prev = wp;
            s += interval;
        }
        self.level.link(prev, b);
        new
    }

    /// §16 (stage 13, before `Check(VoronoiGen3)`).
    pub(super) fn cave_connections(&mut self) {
        let ratio = lerp(0.2, 1.0, self.level.difficulty / 100.0);
        for cave_id in 0..self.level.caves.len() {
            let cave = self.level.caves[cave_id].clone();
            if cave.area.y0() > 0 {
                let passage = self.path_to_closest_tunnel(cave.start.to_vec2());
                let main_tunnel = cave.tunnels.iter().copied().find(|t| {
                    self.level.tunnels[*t]
                        .parent
                        .is_none_or(|p| self.level.tunnels[p].tunnel_type != TunnelType::Cave)
                });
                let mut previous =
                    main_tunnel.and_then(|t| self.level.tunnels[t].waypoints.first().copied());
                for (i, &cell) in passage.iter().enumerate() {
                    if i > 0 {
                        let geo = &self.level.geometry;
                        let shared = geo.cells[cell]
                            .edges
                            .iter()
                            .copied()
                            .find(|&e| geo.edges[e].adjacent(cell) == Some(passage[i - 1]));
                        if let Some(e) = shared {
                            let c = geo.edges[e].centre();
                            let wp = self.point_waypoint(c, Some(cave_id));
                            if let Some(p) = previous {
                                self.connect_with_points(p, wp, 500.0);
                            }
                            previous = Some(wp);
                        }
                    }
                    let c = self.level.geometry.centre(cell);
                    let wp = self.point_waypoint(c, Some(cave_id));
                    if let Some(p) = previous {
                        self.connect_with_points(p, wp, 500.0);
                    }
                    previous = Some(wp);
                }
                let parent = main_tunnel.and_then(|t| self.level.tunnels[t].parent);
                if let (Some(last), Some(parent)) = (previous, parent) {
                    let pos = self.level.waypoints[last].position();
                    if let Some(target) = self.closest_waypoint_of(parent, pos) {
                        self.connect_with_points(last, target, 500.0);
                    }
                }
            }
            let chance = ratio * cave.params.destructible_wall_ratio;
            for &t in &cave.tunnels {
                for cell in self.level.tunnels[t].cells.clone() {
                    let geo = &self.level.geometry;
                    if self
                        .level
                        .positions_of_interest
                        .iter()
                        .any(|poi| geo.contains(cell, poi.position.to_vec2()))
                    {
                        continue;
                    }
                    if self.rng.range_f(0.0, 1.0, "cave.destructible") < chance {
                        let centre = self.level.geometry.centre(cell);
                        if let Some(mut wall) = self.ice_chunk_from_cell(cell, centre, 50.0) {
                            wall.body.is_static = true;
                            wall.kind = ExtraWallKind::CaveWall;
                            self.add_extra_wall(wall);
                        }
                    }
                }
            }
        }
    }

    /// §16.1 `CreatePathToClosestTunnel`.
    pub(super) fn path_to_closest_tunnel(&mut self, q: Vec2) -> Vec<CellId> {
        let lvl = &mut self.level;
        let qd = super::math::DVec2::new(f64::from(q.x), f64::from(q.y));
        let mut closest: Option<(CellId, f64)> = None;
        for t in &lvl.tunnels {
            if t.tunnel_type == TunnelType::Cave {
                continue;
            }
            for &c in &t.cells {
                let d = lvl.geometry.site_pos(c).distance_squared(qd);
                if closest.is_none_or(|(_, b)| d < b) {
                    closest = Some((c, d));
                }
            }
        }
        let Some((closest, _)) = closest else {
            return Vec::new();
        };
        let from = lvl.geometry.centre(closest);
        let candidates: Vec<CellId> = lvl
            .solid_cells
            .iter()
            .copied()
            .filter(|c| {
                !matches!(
                    lvl.geometry.cells[*c].cell_type,
                    CellType::Empty | CellType::Removed
                )
            })
            .collect();
        let mut passage = vec![closest];
        for c in candidates {
            let geo = &lvl.geometry;
            let hit = geo.cells[c]
                .edges
                .iter()
                .any(|&e| segments_intersect(geo.edges[e].p1, geo.edges[e].p2, from, q));
            if !hit {
                continue;
            }
            passage.push(c);
            lvl.geometry.cells[c].cell_type = CellType::Removed;
            lvl.grid.remove_everywhere(c);
            lvl.solid_cells.retain(|s| *s != c);
            let edges = lvl.geometry.cells[c].edges.clone();
            for &e in &edges {
                let geo = &lvl.geometry;
                let edge = &geo.edges[e];
                let Some(adj) = edge.adjacent(c) else {
                    continue;
                };
                if geo.cells[adj].cell_type == CellType::Solid
                    || edge.length_squared() >= 500.0 * 500.0
                {
                    continue;
                }
                let (a1, a2) = (edge.p1, edge.p2);
                for &e2 in &edges {
                    if e2 == e {
                        continue;
                    }
                    let geo = &lvl.geometry;
                    let other = &geo.edges[e2];
                    let shares = a1.nearly_equals(other.p1)
                        || a2.nearly_equals(other.p1)
                        || a2.nearly_equals(other.p2);
                    if !shares {
                        continue;
                    }
                    let Some(adj2) = other.adjacent(c) else {
                        continue;
                    };
                    if geo.cells[adj2].cell_type == CellType::Removed {
                        continue;
                    }
                    lvl.geometry.cells[adj2].cell_type = CellType::Removed;
                    lvl.grid.remove_everywhere(adj2);
                    lvl.solid_cells.retain(|s| *s != adj2);
                }
            }
        }
        let geo = &lvl.geometry;
        let mut keyed: Vec<(f32, CellId)> = passage
            .iter()
            .map(|&c| (geo.centre(c).distance_squared(q), c))
            .collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
        keyed.into_iter().map(|(_, c)| c).collect()
    }

    /// §16.2: an ice chunk (destructible wall) from a cell's edges at
    /// `centre`; `None` with fewer than three vertices.
    pub(super) fn ice_chunk_from_cell(
        &mut self,
        cell: CellId,
        centre: Vec2,
        health: f32,
    ) -> Option<ExtraWall> {
        let geo = &self.level.geometry;
        let mut verts: Vec<Vec2> = Vec::new();
        for (k, &e) in geo.cells[cell].edges.iter().enumerate() {
            let edge = &geo.edges[e];
            if k == 0 || !verts.iter().any(|v| v.nearly_equals(edge.p1)) {
                verts.push(edge.p1);
            } else if !verts.iter().any(|v| v.nearly_equals(edge.p2)) {
                verts.push(edge.p2);
            }
        }
        if verts.len() < 3 {
            return None;
        }
        let rel: Vec<Vec2> = verts.iter().map(|v| *v - centre).collect();
        Some(self.destructible_wall(&gift_wrap(&rel), centre, health))
    }

    /// A destructible wall from vertices relative to `centre` (§24.2 as
    /// §16.2 sets it up): dynamic, fixed rotation, damping 0.5, no gravity,
    /// mass × 10.
    /// `health` ≤ 0 = from the body's mass (§24.2).
    pub(super) fn destructible_wall(
        &mut self,
        vertices: &[Vec2],
        centre: Vec2,
        health: f32,
    ) -> ExtraWall {
        let cell = self.level.geometry.cell_from_vertices(vertices);
        let c = &mut self.level.geometry.cells[cell];
        c.destructible = true;
        c.translation = centre;
        // Every edge of an extra wall is a wall face: it gets an edge strip
        // and answers the sonar (§24.1).
        for e in c.edges.clone() {
            let edge = &mut self.level.geometry.edges[e];
            edge.cell1 = Some(cell);
            edge.solid = true;
        }
        ExtraWall {
            kind: ExtraWallKind::FloatingIce,
            cells: vec![cell],
            vertices: vertices.to_vec(),
            body: WallBody {
                position: centre * 0.01,
                is_static: false,
                fixed_rotation: true,
                linear_damping: 0.5,
                ignore_gravity: true,
                mass_scale: 10.0,
            },
            destructible: Some(Destructible {
                max_health: health,
                damage: 0.0,
                destroyed: false,
            }),
            move_amount: Vec2::ZERO,
            move_speed: 0.0,
            damage_on_touch: 0.0,
            body_id: None,
            triangles: Vec::new(),
            mesh: None,
        }
    }
}
