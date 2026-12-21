// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level content of a sonar ping: the level's top and bottom lines and
//! the near faces of the wall cells around the ping source, as line
//! segments for the sonar's line routine.
//!
//! Rules: `docs/specs/sonar-level-content.md` §2.2 (cells, outward normal,
//! LV-6 cells near a point), §4.1 (order), §4.2 (top and bottom), §4.3
//! (wall cells). The line routine itself (§4.4) runs in the sonar
//! display (`abyssal-ui`).

use super::graph::{CellId, GRID_CELL_SIZE};
use super::math::Vec2;
use super::{ExtraWallKind, Level};

// Matches original behaviour: sonar-level-content.md §4.2–§4.3 steps and
// the LV-6 search depth of the sonar.
const SONAR_CELL_DEPTH: i32 = 7;
const EDGE_LINE_STEP: f32 = 250.0;
const EDGE_Z_STEP: f32 = 150.0;
const WALL_LINE_STEP: f32 = 350.0;
const WALL_Z_STEP: f32 = 3.0;

/// A segment the sonar walks (world display units, y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarLine {
    /// First end point.
    pub a: [f32; 2],
    /// Second end point.
    pub b: [f32; 2],
    /// Line step (display units at zoom 1).
    pub line_step: f32,
    /// Z step (display units at zoom 1).
    pub z_step: f32,
    /// Blip type Destructible (else Default).
    pub destructible: bool,
}

/// The live state of extra wall `i`: its cells' translation (the body
/// position, `level-generation.md` §24.1) and whether it is destroyed;
/// `None` = as generated.
pub type LiveWall<'a> = &'a dyn Fn(usize) -> Option<(Vec2, bool)>;

/// §4.2–§4.3 for a ping from `q` with range `range` (the ping argument L):
/// the top line, the bottom line, then every solid, source-facing edge of
/// the LV-6 cells around `q` (depth 7), in that order.
pub fn sonar_lines(level: &Level, q: Vec2, range: f32, live: LiveWall<'_>) -> Vec<SonarLine> {
    let mut out = Vec::new();
    let h = level.height as f32;
    let bottom = level.sea_floor.bottom_pos as f32;
    if h - q.y < range {
        out.push(SonarLine {
            a: [q.x - range, h],
            b: [q.x + range, h],
            line_step: EDGE_LINE_STEP,
            z_step: EDGE_Z_STEP,
            destructible: false,
        });
    }
    if q.y - bottom < range {
        out.push(SonarLine {
            a: [q.x - range, bottom],
            b: [q.x + range, bottom],
            line_step: EDGE_LINE_STEP,
            z_step: EDGE_Z_STEP,
            destructible: false,
        });
    }
    let g = &level.geometry;
    for (cell, translation) in cells_near(level, q, SONAR_CELL_DEPTH, live) {
        let c = &g.cells[cell];
        let site = g.untranslated_centre(cell);
        let centre = site + translation;
        for &e in &c.edges {
            let edge = &g.edges[e];
            if !edge.solid {
                continue;
            }
            let n = outward_normal(edge.p1, edge.p2, site);
            let mid = (edge.p1 + edge.p2) * 0.5 + translation;
            if (mid - q).dot(n) > 0.0 {
                continue;
            }
            let facing = unit(edge.p1 - edge.p2).dot(unit(centre - q));
            let a = edge.p1 + translation;
            let b = edge.p2 + translation;
            out.push(SonarLine {
                a: [a.x, a.y],
                b: [b.x, b.y],
                line_step: WALL_LINE_STEP,
                z_step: WALL_Z_STEP * (facing.abs() + 1.0),
                destructible: c.destructible,
            });
        }
    }
    out
}

/// §2.2: d = unit(P1 − P2), n = (d.y, −d.x), turned away from the site.
fn outward_normal(p1: Vec2, p2: Vec2, site: Vec2) -> Vec2 {
    let d = unit(p1 - p2);
    let n = Vec2::new(d.y, -d.x);
    let mid = (p1 + p2) * 0.5;
    if n.dot(unit(mid - site)) < 0.0 {
        Vec2::new(-n.x, -n.y)
    } else {
        n
    }
}

fn unit(v: Vec2) -> Vec2 {
    let l = v.length();
    if l > 0.0 { v.div_scalar(l) } else { v }
}

/// LV-6 with the extra walls' live translations: grid buckets around `p`
/// (y outer, x inner), the extra walls, the abyss islands; each cell with
/// its translation.
fn cells_near(level: &Level, p: Vec2, depth: i32, live: LiveWall<'_>) -> Vec<(CellId, Vec2)> {
    let g = &level.geometry;
    let mut out = Vec::new();
    let size = GRID_CELL_SIZE as f32;
    let grid = &level.grid;
    if grid.width > 0 && grid.height > 0 {
        let bx = (p.x / size).floor() as i32;
        let by = (p.y / size).floor() as i32;
        let (wx, wy) = (grid.width as i32 - 1, grid.height as i32 - 1);
        let (x0, x1) = ((bx - depth).clamp(0, wx), (bx + depth).clamp(0, wx));
        let (y0, y1) = ((by - depth).clamp(0, wy), (by + depth).clamp(0, wy));
        for y in y0..=y1 {
            for x in x0..=x1 {
                for &c in grid.bucket(x as usize, y as usize) {
                    out.push((c, g.cells[c].translation));
                }
            }
        }
    }
    let reach = (depth * GRID_CELL_SIZE) as f32;
    let margin = ((depth + 1) * GRID_CELL_SIZE / 2) as f32;
    for (i, wall) in level.extra_walls.iter().enumerate() {
        let state = live(i);
        if wall.kind == ExtraWallKind::SeaFloor {
            if (level.sea_floor.top_pos as f32) >= p.y - reach {
                for &c in &wall.cells {
                    out.push((c, state.map_or(g.cells[c].translation, |s| s.0)));
                }
            }
            continue;
        }
        let destroyed = state.map_or(wall.destructible.is_some_and(|d| d.destroyed), |s| s.1);
        if wall.destructible.is_some() && destroyed {
            continue;
        }
        let translation = |c: CellId| state.map_or(g.cells[c].translation, |s| s.0);
        if wall
            .cells
            .iter()
            .any(|&c| !outside_bounds(level, c, p - translation(c), margin))
        {
            for &c in &wall.cells {
                out.push((c, translation(c)));
            }
        }
    }
    for island in &level.abyss_islands {
        let a = island.area;
        if a.x0() as f32 > p.x + reach
            || (a.x1() as f32) < p.x - reach
            || a.y0() as f32 > p.y + reach
            || (a.y1() as f32) < p.y - reach
        {
            continue;
        }
        for &c in &island.cells {
            out.push((c, g.cells[c].translation));
        }
    }
    out
}

/// The edge bounding test of §10.3 for an untranslated point.
fn outside_bounds(level: &Level, cell: CellId, p: Vec2, margin: f32) -> bool {
    let g = &level.geometry;
    let c = &g.cells[cell];
    let edges = || c.edges.iter().map(|e| &g.edges[*e]);
    edges().all(|e| e.p1.x < p.x - margin && e.p2.x < p.x - margin)
        || edges().all(|e| e.p1.y < p.y - margin && e.p2.y < p.y - margin)
        || edges().all(|e| e.p1.x > p.x + margin && e.p2.x > p.x + margin)
        || edges().all(|e| e.p1.y > p.y + margin && e.p2.y > p.y + margin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outward_normal_points_away_from_the_site() {
        let n = outward_normal(
            Vec2::new(0.0, 10.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(5.0, 0.0),
        );
        assert_eq!(n, Vec2::new(0.0, 1.0));
        let n = outward_normal(
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
            Vec2::new(5.0, 0.0),
        );
        assert_eq!(n, Vec2::new(0.0, 1.0));
    }
}
