// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Cell queries other stages and systems use: cells near a point, the
//! closest cell and the too-close cells.
//!
//! Rules: `docs/specs/level-generation.md` §10.4.

use super::graph::{CellId, EdgeId, GRID_CELL_SIZE};
use super::math::{IPoint, Vec2, point_segment_distance_squared};
use super::{ExtraWallKind, Level};

impl Level {
    /// `GetCells(p, depth)` (§10.4): grid buckets around `p` (y outer, x
    /// inner), then the extra walls, then the abyss islands. A cell can
    /// appear more than once.
    pub fn cells_near(&self, p: Vec2, depth: i32) -> Vec<CellId> {
        let mut out = Vec::new();
        let size = GRID_CELL_SIZE as f32;
        let g = &self.grid;
        if g.width > 0 && g.height > 0 {
            let bx = (p.x / size).floor() as i32;
            let by = (p.y / size).floor() as i32;
            let (wx, wy) = (g.width as i32 - 1, g.height as i32 - 1);
            // Beyond an edge the range is empty, not the edge row (the abyss lies below the grid).
            let (x0, x1) = ((bx - depth).max(0), (bx + depth).min(wx));
            let (y0, y1) = ((by - depth).max(0), (by + depth).min(wy));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    out.extend_from_slice(g.bucket(x as usize, y as usize));
                }
            }
        }
        let reach = (depth * GRID_CELL_SIZE) as f32;
        let margin = ((depth + 1) * GRID_CELL_SIZE / 2) as f32;
        for wall in &self.extra_walls {
            if wall.kind == ExtraWallKind::SeaFloor {
                // The sea floor wall: included unless its top is more than
                // k·2000 below the point.
                if (self.sea_floor.top_pos as f32) >= p.y - reach {
                    out.extend_from_slice(&wall.cells);
                }
                continue;
            }
            if wall.destructible.is_some_and(|d| d.destroyed) {
                continue;
            }
            if wall
                .cells
                .iter()
                .any(|c| !self.geometry.outside_bounds(*c, p, margin))
            {
                out.extend_from_slice(&wall.cells);
            }
        }
        for island in &self.abyss_islands {
            let a = island.area;
            if a.x0() as f32 > p.x + reach
                || (a.x1() as f32) < p.x - reach
                || a.y0() as f32 > p.y + reach
                || (a.y1() as f32) < p.y - reach
            {
                continue;
            }
            out.extend_from_slice(&island.cells);
        }
        out
    }

    /// "Close to the start/end" (§25) of a truncated point.
    pub fn close_to(&self, p: Vec2, start: bool, d: f32) -> bool {
        let (a, b) = if start {
            (self.start, self.start_exit)
        } else {
            (self.end, self.end_exit)
        };
        point_segment_distance_squared(p.trunc(), a, b) < f64::from(d) * f64::from(d)
    }

    /// The floor at `x` (`events.md` §10.3): between the two floor points
    /// around it, the lowest level outside of them.
    pub fn bottom_at(&self, x: f32) -> f32 {
        let points = &self.sea_floor.points;
        let lowest = self.sea_floor.bottom_pos as f32;
        if points.len() < 2 {
            return lowest;
        }
        let interval = self.width as f32 / (points.len() - 1) as f32;
        let i = (x / interval).floor();
        if !(0.0..(points.len() - 1) as f32).contains(&i) {
            return lowest;
        }
        let (a, b) = (points[i as usize], points[i as usize + 1]);
        let t = ((x - a.x as f32) / interval).clamp(0.0, 1.0);
        a.y as f32 + (b.y - a.y) as f32 * t
    }

    /// "Position inside a wall" (§25): inside the closest cell.
    pub fn is_inside_wall(&self, p: Vec2) -> bool {
        self.closest_cell(p)
            .is_some_and(|c| self.geometry.contains(c, p))
    }

    /// `GetClosestCell` (§10.4): depth 2, 3, 4 until a cell is found; the
    /// cell whose site is nearest (double, first wins).
    pub fn closest_cell(&self, p: Vec2) -> Option<CellId> {
        let pd = super::math::DVec2::new(f64::from(p.x), f64::from(p.y));
        for depth in 2..=4 {
            let mut best: Option<(CellId, f64)> = None;
            for c in self.cells_near(p, depth) {
                let d = self.geometry.site_pos(c).distance_squared(pd);
                if best.is_none_or(|(_, b)| d < b) {
                    best = Some((c, d));
                }
            }
            if let Some((c, _)) = best {
                return Some(c);
            }
        }
        None
    }

    /// The point lies inside an extra wall (ice, cave walls, sea floor).
    pub fn in_extra_wall(&self, p: Vec2) -> bool {
        self.extra_walls
            .iter()
            .filter(|w| !w.destructible.is_some_and(|d| d.destroyed))
            .flat_map(|w| &w.cells)
            .any(|&c| self.geometry.contains(c, p))
    }

    /// The cave walls a nest can sit on (`missions.md` §7.5 step 2): end
    /// points and the direction off the wall. Those within `radius` of
    /// `nest`, else the closest one with a radius that reaches it.
    pub fn nest_walls(&self, nest: Vec2, radius: f32) -> (Vec<([Vec2; 2], Vec2)>, f32) {
        let g = &self.geometry;
        let edges: Vec<EdgeId> = self
            .cells_near(nest, 3)
            .into_iter()
            .flat_map(|c| g.cells[c].edges.iter().copied())
            .filter(|&e| g.edges[e].next_to_cave && g.edges[e].solid)
            .collect();
        let mut near: Vec<EdgeId> = Vec::new();
        for &e in &edges {
            let edge = &g.edges[e];
            let out = g.edge_normal(e, edge.cell1.or(edge.cell2));
            let close =
                point_segment_distance_squared(nest.trunc(), edge.p1.trunc(), edge.p2.trunc())
                    < f64::from(radius) * f64::from(radius);
            if close && !near.contains(&e) && !self.in_extra_wall(edge.centre() + out * 100.0) {
                near.push(e);
            }
        }
        let mut radius = radius;
        if near.is_empty() {
            let d = |e: EdgeId| g.edges[e].centre().distance_squared(nest);
            let closest = edges
                .into_iter()
                .reduce(|a, b| if d(b) < d(a) { b } else { a });
            if let Some(e) = closest {
                radius = radius.max(d(e).sqrt() * 1.5);
                near.push(e);
            }
        }
        let solid = |c: Option<CellId>| {
            c.filter(|&c| g.cells[c].cell_type == super::graph::CellType::Solid)
        };
        let walls = near
            .into_iter()
            .map(|e| {
                let edge = &g.edges[e];
                let normal = solid(edge.cell1)
                    .or_else(|| solid(edge.cell2))
                    .map_or(Vec2::new(0.0, 1.0), |c| g.edge_normal(e, Some(c)));
                ([edge.p1, edge.p2], normal)
            })
            .collect();
        (walls, radius)
    }

    /// Too-close cells of a point (§10.4), without duplicates, in
    /// encounter order.
    pub fn too_close_cells(&self, p: Vec2, d: f32) -> Vec<CellId> {
        let mut out = Vec::new();
        if d <= 0.0 {
            return out;
        }
        let depth = ((d / GRID_CELL_SIZE as f32).ceil() as i32).max(3);
        let d2 = d * d;
        let ip = p.trunc();
        for c in self.cells_near(p, depth) {
            if out.contains(&c) {
                continue;
            }
            if self.cell_too_close(c, p, ip, d2) {
                out.push(c);
            }
        }
        out
    }

    fn cell_too_close(&self, c: CellId, p: Vec2, ip: IPoint, d2: f32) -> bool {
        if self.geometry.contains(c, p) {
            return true;
        }
        self.geometry.cells[c].edges.iter().any(|e| {
            let e = &self.geometry.edges[*e];
            e.p1.distance_squared(p) < d2
                || e.p2.distance_squared(p) < d2
                || point_segment_distance_squared(ip, e.p1.trunc(), e.p2.trunc()) < f64::from(d2)
        })
    }

    /// Too-close cells of a list of cells: the union over the distinct
    /// cells' centres, in encounter order.
    pub fn too_close_cells_of(&self, cells: &[CellId], d: f32) -> Vec<CellId> {
        let mut seen: Vec<CellId> = Vec::new();
        let mut out = Vec::new();
        for &c in cells {
            if seen.contains(&c) {
                continue;
            }
            seen.push(c);
            for t in self.too_close_cells(self.geometry.centre(c), d) {
                if !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }
}
