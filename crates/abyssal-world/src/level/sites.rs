// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voronoi sites (stage 6) and the main graph with its cells (stage 7).
//!
//! Rules: `docs/specs/level-generation.md` §9, §10.5.

use super::TunnelType;
use super::generate::{Gen, LevelGenError};
use super::graph::Geometry;
use super::math::{DVec2, IPoint};

impl Gen<'_, '_> {
    /// §9 `GenerateVoronoiSites` (before `Check(VoronoiGen)`).
    pub(super) fn voronoi_sites(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let p = std::sync::Arc::clone(&self.level.params);
        let (ix, iy) = (p.voronoi_site_interval.x, p.voronoi_site_interval.y);
        let (vx, vy) = (p.voronoi_site_variance.x, p.voronoi_site_variance.y);
        let (w, h) = (self.level.width, self.level.height);
        let mut sites: Vec<DVec2> = Vec::new();
        let near =
            |sites: &[DVec2], s: DVec2, d2: f64| sites.iter().any(|o| o.distance_squared(s) < d2);
        let mut gx = ix / 2;
        while gx < w - ix / 2 {
            let mut gy = iy / 2;
            while gy < h - iy / 2 {
                let sx = gx + self.rng.range_i(-vx, vx + 1, "sites.jitter");
                let sy = gy + self.rng.range_i(-vy, vy + 1, "sites.jitter");
                let site = IPoint::new(sx, sy);
                let (close_tunnel, close_cave) = self.site_closeness(site, ix, iy);
                if !close_tunnel && self.rng.range_i(0, 10, "sites.thin") != 0 {
                    gy += iy;
                    continue;
                }
                let sd = site.to_dvec2();
                if !near(&sites, sd, 100.0) {
                    sites.push(sd);
                }
                if close_cave {
                    let mut x2 = gx - ix;
                    while x2 < gx + ix {
                        let mut y2 = gy - iy;
                        while y2 < gy + iy {
                            let ax = x2 + self.rng.int(250, "sites.cave");
                            let ay = y2 + self.rng.int(250, "sites.cave");
                            let sub = DVec2::new(f64::from(ax), f64::from(ay));
                            if !near(&sites, sub, 500.0 * 500.0) {
                                sites.push(sub);
                            }
                            y2 += 500;
                        }
                        x2 += 500;
                    }
                }
                gy += iy;
            }
            gx += ix;
        }
        self.level.voronoi_sites = sites;
        Ok(())
    }

    /// §9 step 2.2: (close to a tunnel, close to a cave tunnel).
    fn site_closeness(&self, site: IPoint, ix: i32, iy: i32) -> (bool, bool) {
        let (mut tunnel, mut cave) = (false, false);
        for t in &self.level.tunnels {
            let limit = (2 * t.min_width).max(ix.max(iy)) as f32;
            let limit_d = f64::from(limit);
            for seg in t.nodes.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let (sx, sy) = (site.x as f32, site.y as f32);
                if sx < a.x.min(b.x) as f32 - limit
                    || sx > a.x.max(b.x) as f32 + limit
                    || sy < a.y.min(b.y) as f32 - limit
                    || sy > a.y.max(b.y) as f32 + limit
                {
                    continue;
                }
                let d = super::math::point_segment_distance_squared(site, a, b).sqrt();
                if d < limit_d {
                    tunnel = true;
                    if t.tunnel_type == TunnelType::Cave {
                        cave = true;
                    }
                    break;
                }
            }
        }
        (tunnel, cave)
    }

    /// §10.5: the main graph, cells and grid (one attempt; a retry would
    /// give the identical graph).
    pub(super) fn main_graph(&mut self) -> Result<(), LevelGenError> {
        let geo = &mut self.level.geometry;
        let base = geo.sites.len();
        for s in &self.level.voronoi_sites {
            geo.add_site(*s);
        }
        let edges = Geometry::solve(&self.level.voronoi_sites, self.level.borders, base)?;
        let (cells, grid) = geo.graph_edges_to_cells(&edges, self.level.borders);
        self.level.cells = cells;
        self.level.grid = grid;
        Ok(())
    }
}
