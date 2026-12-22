// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sea floor positions (stage 3), the abyss area (stage 4), abyss
//! islands with their caves (stage 8), the random chunk and the abyss
//! positions of interest (stage 9).
//!
//! Rules: `docs/specs/level-generation.md` §6, §7, §11.

use std::sync::Arc;

use super::generate::{Gen, LevelGenError};
use super::graph::CellType;
use super::math::{DVec2, IPoint, Rect, Vec2, lerp, nearly_equal};
use super::params::pick_cave;
use super::rng::LevelRng;
use super::tunnels::bottom_y;
use super::{AbyssIsland, PositionOfInterest, PositionType};

/// `TwoPi` as the float constant (`random.md` §3.3).
const TWO_PI_F32: f32 = std::f32::consts::TAU;

/// The random chunk (§11.3): `count` vertices around the origin.
pub(super) fn random_chunk(
    rng: &mut LevelRng<'_>,
    count: usize,
    width: f32,
    height: f32,
    variance: f32,
    tag: &'static str,
) -> Vec<Vec2> {
    let step = TWO_PI_F32 / count as f32;
    let mut angle = 0.0f32;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let a = f64::from(angle);
        let dir = Vec2::new(a.cos() as f32, a.sin() as f32);
        let base = Vec2::new(dir.x * width / 2.0, dir.y * height / 2.0);
        let r = rng.range_f(-variance, variance, tag);
        out.push(base + dir * r);
        angle += step;
    }
    out
}

impl Gen<'_, '_> {
    /// §6.1 `GenerateSeaFloorPositions` (before `Check(TunnelGen2)`).
    pub(super) fn sea_floor_positions(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let p = Arc::clone(&self.level.params);
        let w = self.level.width;
        let bottom = p.sea_floor_depth;
        let mut pts = vec![IPoint::new(0, bottom)];
        let m = self.rng.range_i(
            p.mountain_count_min,
            p.mountain_count_max + 1,
            "floor.mountain_count",
        );
        for i in 0..m {
            let h = self.rng.range_i(
                p.mountain_height_min,
                p.mountain_height_max + 1,
                "floor.mountain_height",
            );
            pts.push(IPoint::new(w / (m + 1) * (i + 1), bottom + h));
        }
        pts.push(IPoint::new(w, bottom));
        let mut interval = (w / 2) as f32;
        while interval > 5000.0 {
            let mut next = Vec::with_capacity(pts.len() * 2);
            for pair in pts.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                next.push(a);
                let v = self
                    .rng
                    .range_i(0, p.sea_floor_variance + 1, "floor.subdivide");
                next.push(IPoint::new((a.x + b.x) / 2, (a.y + b.y) / 2 + v));
            }
            if let Some(last) = pts.last() {
                next.push(*last);
            }
            pts = next;
            interval /= 2.0;
        }
        self.level.sea_floor.bottom_pos = bottom;
        self.level.sea_floor.top_pos = pts.iter().map(|p| p.y).max().unwrap_or(bottom);
        self.level.sea_floor.points = pts;
        Ok(())
    }

    /// §7 (before `Check(AbyssGen)`).
    pub(super) fn abyss_area(&mut self) {
        let bottom = self.level.sea_floor.bottom_pos;
        let mut start = -5000;
        let mut end = (start - 100_000).max(bottom + 1000);
        let height = start - end;
        if height < 0 {
            start = 0;
            end = bottom;
            if start - end < 1000 {
                tracing::warn!("the abyss is only {} px high", start - end);
            }
        } else if height > 30_000 {
            let crush = self.input.data.crush_depth();
            if (end as f32 + crush) < 0.0 && start as f32 > -crush {
                end += (-(end + crush as i32)).min(height / 2);
            }
            if start - end < 10_000 {
                start = 0;
            }
        }
        self.level.abyss.area = Rect::new(0, end, self.level.width, start - end);
        self.level.abyss.start = start;
        self.level.abyss.end = end;
    }

    /// §11.1 islands and abyss caves (stage 8).
    pub(super) fn abyss_islands(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let p = Arc::clone(&self.level.params);
        let f = self.rng.range_f(0.0, 1.0, "island.size");
        let size = IPoint::new(
            lerp(
                p.abyss_island_size_min.x as f32,
                p.abyss_island_size_max.x as f32,
                f,
            ) as i32,
            lerp(
                p.abyss_island_size_min.y as f32,
                p.abyss_island_size_max.y as f32,
                f,
            ) as i32,
        );
        let area = self.level.abyss.area;
        if area.h < size.y {
            return Ok(());
        }
        let mut cave_created = false;
        for i in 0..p.abyss_island_count {
            let mut tries = 0;
            let mut accepted = None;
            while tries < 20 {
                tries += 1;
                let x = self.rng.range_i(area.x0(), area.x1() - size.x, "island.x");
                let mut y = self.rng.range_i(area.y0(), area.y1() - size.y, "island.y");
                y = y.max(bottom_y(&self.level, x as f32) as i32 + 500);
                y = y.max(bottom_y(&self.level, (x + size.x) as f32) as i32 + 500);
                let rect = Rect::new(x, y, size.x, size.y);
                let free = !self
                    .level
                    .abyss_islands
                    .iter()
                    .any(|isl| isl.area.overlaps(&rect));
                if free && rect.y1() <= self.level.abyss.start {
                    accepted = Some(rect);
                    break;
                }
            }
            // Matches original behaviour: 20 used tries stop the islands,
            // also when the 20th try was accepted (§11.1 quirk).
            let Some(rect) = accepted.filter(|_| tries < 20) else {
                break;
            };
            let cave = if i == p.abyss_island_count - 1 && !cave_created {
                true
            } else {
                self.rng.range_f(0.0, 1.0, "island.cave") < p.abyss_island_cave_probability
            };
            let (w, h) = (rect.w, rect.h);
            let centre = rect.centre();
            if !cave {
                let rv = w.min(h) as f32 * 0.1;
                let shrink = (rv * 2.0) as i32;
                let verts = random_chunk(
                    self.rng,
                    16,
                    (w - shrink) as f32,
                    (h - shrink) as f32,
                    rv,
                    "island.chunk",
                );
                let moved: Vec<Vec2> = verts.iter().map(|v| *v + centre.to_vec2()).collect();
                let cell = self.level.geometry.cell_from_vertices(&moved);
                self.level.abyss_islands.push(AbyssIsland {
                    area: rect,
                    cells: vec![cell],
                });
                continue;
            }
            let mut sites = Vec::new();
            let mut x = rect.x0();
            while x < rect.x1() {
                let mut y = rect.y0();
                while y < rect.y1() {
                    let sx = x + self.rng.range_i(-200, 200, "island.site");
                    let sy = y + self.rng.range_i(-200, 200, "island.site");
                    sites.push(DVec2::new(f64::from(sx), f64::from(sy)));
                    y += 500;
                }
                x += 500;
            }
            let edges = self.level.geometry.solve_area(&sites, rect)?;
            let (mut cells, _) = self.level.geometry.graph_edges_to_cells(&edges, rect);
            let geo = &mut self.level.geometry;
            let (hw, hh) = (f64::from(w) * 0.5, f64::from(h) * 0.5);
            let (cx, cy) = (f64::from(centre.x), f64::from(centre.y));
            let (x0, x1, y0, y1) = (
                rect.x0() as f32,
                rect.x1() as f32,
                rect.y0() as f32,
                rect.y1() as f32,
            );
            for idx in (0..cells.len()).rev() {
                let c = cells[idx];
                let s = geo.site_pos(c);
                let mut xd = (s.x - cx) / hw;
                let yd = (s.y - cy) / hh;
                if yd < 0.0 {
                    xd += xd * yd.abs();
                }
                let touches = geo.cells[c].edges.iter().any(|e| {
                    let p = geo.edges[*e].p1;
                    nearly_equal(p.x, x0)
                        || nearly_equal(p.x, x1)
                        || nearly_equal(p.y, y0)
                        || nearly_equal(p.y, y1)
                });
                if (xd * xd + yd * yd).sqrt() > 0.95 || touches {
                    geo.cells[c].cell_type = CellType::Removed;
                    cells.remove(idx);
                }
            }
            let biome = self.level.biome.clone();
            let params = pick_cave(self.input.caves, &p, &biome, true, self.rng)
                .ok_or(LevelGenError::NoCaveParams)?;
            let cave_centre = IPoint::new(centre.x, centre.y + ((h as f32 * 0.3) as i32) / 2);
            let cave_size = IPoint::new((w as f32 * 0.7) as i32, (h as f32 * 0.7) as i32);
            self.generate_cave(params, 0, cave_centre, cave_size, true);
            cave_created = true;
            self.level
                .abyss_islands
                .push(AbyssIsland { area: rect, cells });
        }
        Ok(())
    }

    /// §11.4 (stage 9).
    pub(super) fn abyss_positions(&mut self) {
        let (w, start, end) = (
            self.level.width,
            self.level.abyss.start,
            self.level.abyss.end,
        );
        for i in 0..10 {
            let mut x = lerp(0.0, w as f32, i as f32 / 9.0);
            let f = bottom_y(&self.level, x);
            if f > start as f32 {
                continue;
            }
            let y = lerp(
                start as f32,
                f.max(end as f32),
                self.rng.range_f(0.2, 1.0, "abyss_pos.y"),
            );
            for k in 0..self.level.abyss_islands.len() {
                let area = self.level.abyss_islands[k].area;
                if area.contains(IPoint::new(x as i32, y as i32)) {
                    self.rng.int(1, "abyss_pos.island");
                    x = (area.centre().x + (area.w as f32 * -0.6) as i32) as f32;
                }
            }
            self.level.positions_of_interest.push(PositionOfInterest {
                position: IPoint::new(x as i32, y as i32),
                position_type: PositionType::Abyss,
                cave: None,
                ruin: None,
                submarine: None,
                is_valid: true,
            });
        }
    }
}
