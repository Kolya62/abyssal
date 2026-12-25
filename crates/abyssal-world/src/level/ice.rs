// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Floating ice chunks (stage 15) and ice spires (stage 17).
//!
//! Rules: `docs/specs/level-generation.md` §17, §20 (§16.2 and §24.2 for
//! the destructible walls they become).

use abyssal_core::collections::HashSet;

use super::abyss::random_chunk;
use super::generate::{Gen, LevelGenError};
use super::graph::{CellType, EdgeId};
use super::math::{DVec2, Vec2, gift_wrap, lerp};
use super::{ExtraWallKind, PositionType};

impl Gen<'_, '_> {
    /// §17 (continues the last ruin's stream; the caller draws
    /// `Check(FloatingIce)`).
    pub(super) fn floating_ice(&mut self) {
        let count = self.level.params.floating_ice_chunk_count;
        if count <= 0 {
            return;
        }
        let lvl = &self.level;
        let w = lvl.min_main_path_width as f32;
        let (x0, x1) = (
            lvl.path_borders.x0() as f32 + w,
            lvl.path_borders.x1() as f32 - w,
        );
        let mut candidates: Vec<Vec2> = lvl
            .positions_of_interest
            .iter()
            .filter(|p| {
                matches!(
                    p.position_type,
                    PositionType::MainPath | PositionType::SidePath
                )
            })
            .map(|p| p.position.to_vec2())
            .filter(|p| {
                p.x >= x0
                    && p.x <= x1
                    && (p.x - lvl.start.x as f32).abs() >= 2.0 * w
                    && (p.x - lvl.end.x as f32).abs() >= 2.0 * w
                    && lvl.too_close_cells(*p, 0.7 * w).is_empty()
            })
            .collect();
        for _ in 0..count {
            if candidates.is_empty() {
                break;
            }
            let n = i32::try_from(candidates.len()).unwrap_or(i32::MAX);
            let k = usize::try_from(self.rng.int(n, "ice.pick")).unwrap_or(0);
            let k = k.min(candidates.len() - 1);
            let p = candidates[k];
            let radius = self.rng.range_f(500.0, 1000.0, "ice.radius");
            let verts = random_chunk(
                self.rng,
                8,
                radius * 2.0,
                radius * 2.0,
                radius * 0.8,
                "ice.chunk",
            );
            let mut wall = self.destructible_wall(&gift_wrap(&verts), p, 0.0);
            wall.kind = ExtraWallKind::FloatingIce;
            wall.move_amount = Vec2::new(0.0, 0.7 * w);
            wall.move_speed = self.rng.range_f(100.0, 200.0, "ice.speed");
            let index = self.add_extra_wall(wall);
            self.extra_wall_mesh(index);
            // Matches original behaviour: the first equal position goes, which
            // need not be the picked one (tunnels share cells, so positions
            // repeat); the order of the rest decides the next pick.
            if let Some(first) = candidates.iter().position(|q| *q == p) {
                candidates.remove(first);
            }
        }
    }

    /// §20 (stage 17): `Reset`, then the spires; the caller draws
    /// `Check(IceSpires)`.
    pub(super) fn ice_spires(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let mut used: HashSet<EdgeId> = HashSet::default();
        for _ in 0..self.level.params.ice_spire_count {
            let main: Vec<Vec2> = self
                .level
                .positions_of_interest
                .iter()
                .filter(|p| p.position_type == PositionType::MainPath)
                .map(|p| p.position.to_vec2())
                .collect();
            let m = self
                .rng
                .pick(main.len(), "spire.target")
                .map_or(Vec2::ZERO, |i| main[i]);
            let Some((edge, cell, d2)) = self.spire_edge(m, &used) else {
                continue;
            };
            used.insert(edge);
            let e = self.level.geometry.edges[edge].clone();
            let normal = self.level.geometry.edge_normal(edge, Some(cell));
            let length =
                (d2.sqrt() as f32).min(15_000.0) * lerp(0.3, 1.5, self.level.difficulty / 100.0);
            let e1 = e.p1 + normal * length * self.rng.range_f(0.8, 1.0, "spire.e1");
            let e2 = e.p2 + normal * length * self.rng.range_f(0.8, 1.0, "spire.e2");
            let t1 = self.rng.range_f(0.3, 0.45, "spire.tip1");
            let t2 = self.rng.range_f(0.3, 0.45, "spire.tip2");
            let verts = [e.p1, e1 + (e2 - e1) * t1, e2 + (e1 - e2) * t2, e.p2];
            let mut sum = Vec2::ZERO;
            for v in verts {
                sum = sum + v;
            }
            let centre = sum.div_scalar(4.0);
            let rel: Vec<Vec2> = verts.iter().map(|v| *v - centre).collect();
            let mut wall = self.destructible_wall(&gift_wrap(&rel), centre, 100.0);
            wall.kind = ExtraWallKind::IceSpire;
            wall.body.is_static = true;
            wall.body.fixed_rotation = true;
            wall.body.ignore_gravity = true;
            wall.body.linear_damping = 0.0;
            wall.damage_on_touch = 50.0;
            if self.input.client {
                // The base edge (between the original p1 and p2) is not solid.
                let (b1, b2) = (e.p1 - centre, e.p2 - centre);
                let cell = wall.cells[0];
                for &k in &self.level.geometry.cells[cell].edges {
                    let ce = &mut self.level.geometry.edges[k];
                    let base = (ce.p1.nearly_equals(b1) && ce.p2.nearly_equals(b2))
                        || (ce.p1.nearly_equals(b2) && ce.p2.nearly_equals(b1));
                    ce.solid = !base;
                }
            }
            let index = self.add_extra_wall(wall);
            self.extra_wall_mesh(index);
        }
        Ok(())
    }

    /// §20 step 2: the edge facing `m` closest to it.
    fn spire_edge(
        &self,
        m: Vec2,
        used: &HashSet<EdgeId>,
    ) -> Option<(EdgeId, super::graph::CellId, f64)> {
        let lvl = &self.level;
        let geo = &lvl.geometry;
        let w = lvl.width as f32;
        let half_h = (lvl.height / 2) as f32;
        let (start, end) = (lvl.start.to_vec2(), lvl.end.to_vec2());
        let md = DVec2::new(f64::from(m.x), f64::from(m.y));
        let mut best: Option<(EdgeId, super::graph::CellId, f64)> = None;
        for &c in &lvl.solid_cells {
            if geo.cells[c].cell_type != CellType::Solid {
                continue;
            }
            for &e in &geo.cells[c].edges {
                let edge = &geo.edges[e];
                if !edge.solid || used.contains(&e) || edge.next_to_cave {
                    continue;
                }
                let centre = edge.centre();
                if centre.y > half_h && (centre.x < 0.3 * w || centre.x > 0.7 * w) {
                    continue;
                }
                if centre.distance_squared(start) < 15_000.0 * 15_000.0
                    || centre.distance_squared(end) < 15_000.0 * 15_000.0
                {
                    continue;
                }
                let l2 = edge.length_squared();
                if l2 > 1000.0 * 1000.0 || l2 < 100.0 * 100.0 {
                    continue;
                }
                // Matches original behaviour: the position vector of m is
                // normalised before the edge centre is subtracted.
                let facing = (m.normalize() - centre).dot(geo.edge_normal(e, Some(c)));
                if facing < 0.5 {
                    continue;
                }
                let d2 = DVec2::new(f64::from(centre.x), f64::from(centre.y)).distance_squared(md);
                if best.is_none_or(|(_, _, b)| d2 < b) {
                    best = Some((e, c, d2));
                }
            }
        }
        best
    }
}
