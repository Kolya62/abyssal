// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tunnels: path nodes, the main path and the special tunnels, side
//! tunnels, distances to tunnels, the distance field and the search for a
//! position away from the main path (stage 2).
//!
//! Rules: `docs/specs/level-generation.md` §5.

use super::generate::{Gen, LevelGenError};
use super::math::{
    IPoint, Rect, Vec2, clamp, clamp_i, nearly_equal, point_segment_distance_squared,
    segments_intersect,
};
use super::{Level, Tunnel, TunnelId, TunnelType};

/// Squared distance from `p` to the nearest segment of a tunnel (§5.4);
/// `f64::MAX` for a tunnel with fewer than two nodes.
pub(super) fn tunnel_distance_squared(p: IPoint, nodes: &[IPoint]) -> f64 {
    nodes
        .windows(2)
        .map(|s| point_segment_distance_squared(p, s[0], s[1]))
        .fold(f64::MAX, f64::min)
}

impl Gen<'_, '_> {
    /// §5.1 `GeneratePathNodes`.
    pub(super) fn path_nodes(
        &mut self,
        s: IPoint,
        e: IPoint,
        parent: Option<TunnelId>,
        variance: f32,
    ) -> Vec<IPoint> {
        let p: Rect = self.level.path_borders;
        let range = self.level.params.main_path_node_interval_range;
        let (a, b) = (range.x, range.y);
        let mut nodes = vec![s];
        let mut x = s.x + a;
        let half_span = p.h as f32 * variance * 0.5;
        while x < e.x - a {
            let last = *nodes.last().unwrap_or(&s);
            let mut node = IPoint::new(x, self.rng.range_i(p.y0(), p.y1(), "tunnel.node_y"));
            if nodes.len() > 2 || parent.is_some() {
                node.y = clamp(
                    node.y as f32,
                    last.y as f32 - half_span,
                    last.y as f32 + half_span,
                ) as i32;
            }
            if nodes.len() == 1 {
                let dir = -(node.y - p.centre().y).signum();
                node.y = s.y + (node.y - s.y).abs() * dir;
                node.y = clamp_i(node.y, p.y0(), p.y1());
            }
            for t in &self.level.tunnels {
                for seg in t.nodes.windows(2) {
                    let (n1, n2) = (seg[0], seg[1]);
                    if n1.x >= node.x || n2.x <= last.x || nearly_equal(n1.x as f32, last.x as f32)
                    {
                        continue;
                    }
                    let far =
                        (n1.y - node.y).abs() > t.min_width && (n2.y - node.y).abs() > t.min_width;
                    if far
                        && !segments_intersect(
                            last.to_vec2(),
                            node.to_vec2(),
                            n1.to_vec2(),
                            n2.to_vec2(),
                        )
                    {
                        continue;
                    }
                    node.y = if node.y < last.y {
                        (n1.y.max(n2.y) + 2 * t.min_width).min(p.y1())
                    } else {
                        (n1.y.min(n2.y) - 2 * t.min_width).max(p.y0())
                    };
                    break;
                }
            }
            nodes.push(node);
            x += self.rng.range_i(a, b, "tunnel.interval");
        }
        if nodes.len() == 1 {
            nodes.push(IPoint::new(p.centre().x, p.y0()));
        }
        nodes.push(e);
        nodes
    }

    fn add_tunnel(
        &mut self,
        tunnel_type: TunnelType,
        nodes: Vec<IPoint>,
        width: i32,
        parent: Option<TunnelId>,
    ) -> TunnelId {
        self.level.tunnels.push(Tunnel {
            tunnel_type,
            nodes,
            min_width: width,
            parent,
            cells: Vec::new(),
            waypoints: Vec::new(),
        });
        self.level.tunnels.len() - 1
    }

    /// §5.2–§5.3 (after `Check(TunnelGen1)`).
    pub(super) fn tunnels(&mut self) -> Result<(), LevelGenError> {
        let params = std::sync::Arc::clone(&self.level.params);
        let (start, end) = (self.level.start, self.level.end);
        let w = self.level.width;
        let min_width = self.level.min_width;
        // Main path.
        let nodes = self.path_nodes(start, end, None, params.main_path_variance);
        let main = self.add_tunnel(
            TunnelType::MainPath,
            nodes,
            self.level.min_main_path_width,
            None,
        );
        // Start path.
        if params.start_position.y < 0.5 && !self.level.start_side_outpost() {
            let nodes = vec![self.level.start_exit, start];
            self.level.special.start_path =
                Some(self.add_tunnel(TunnelType::SidePath, nodes, min_width, Some(main)));
        } else {
            self.level.start_exit = start;
        }
        // End path.
        if params.end_position.y < 0.5 && !self.level.end_side_outpost() {
            let nodes = vec![end, self.level.end_exit];
            self.level.special.end_path =
                Some(self.add_tunnel(TunnelType::SidePath, nodes, min_width, Some(main)));
        } else {
            self.level.end_exit = end;
        }
        // End hole.
        if params.create_hole_next_to_end {
            let nodes = if self.level.mirrored {
                vec![start, IPoint::new(0, start.y)]
            } else {
                vec![end, IPoint::new(w, end.y)]
            };
            self.level.special.end_hole =
                Some(self.add_tunnel(TunnelType::SidePath, nodes, min_width, Some(main)));
        }
        // Abyss tunnel.
        if params.create_hole_to_abyss {
            let main_nodes = &self.level.tunnels[main].nodes;
            let mut lowest = main_nodes[0];
            for n in main_nodes {
                if n.y < lowest.y {
                    lowest = *n;
                }
            }
            let nodes = vec![lowest, IPoint::new(lowest.x, 0)];
            self.level.special.abyss =
                Some(self.add_tunnel(TunnelType::SidePath, nodes, min_width, Some(main)));
        }
        // Side tunnels (§5.3).
        let count = self.rng.range_i(
            params.side_tunnel_count.x,
            params.side_tunnel_count.y + 1,
            "tunnel.side_count",
        );
        for _ in 0..count {
            if self.level.tunnels[main].nodes.len() < 4 {
                break;
            }
            let candidates: Vec<TunnelId> = (0..self.level.tunnels.len())
                .filter(|t| {
                    self.level.tunnels[*t].tunnel_type != TunnelType::Cave
                        && !self.level.special.contains(*t)
                })
                .collect();
            let i = self.rng.int(candidates.len() as i32, "tunnel.side_parent");
            let parent = *usize::try_from(i)
                .ok()
                .and_then(|i| candidates.get(i))
                .ok_or(LevelGenError::Invalid("side tunnel parent out of range"))?;
            let pn = self.level.tunnels[parent].nodes.clone();
            let n = pn.len() as i32;
            let si = self.rng.range_i(0, n / 3, "tunnel.side_start");
            let ei = self.rng.range_i(n / 3 * 2, n - 1, "tunnel.side_end");
            let node_at = |i: i32| usize::try_from(i).ok().and_then(|i| pn.get(i).copied());
            let (Some(bs), Some(be)) = (node_at(si), node_at(ei)) else {
                return Err(LevelGenError::Invalid("side tunnel node out of range"));
            };
            let nodes = self.path_nodes(bs, be, Some(parent), params.side_tunnel_variance);
            let width = self.rng.range_i(
                params.min_side_tunnel_radius.x,
                params.min_side_tunnel_radius.y,
                "tunnel.side_width",
            );
            self.add_tunnel(TunnelType::SidePath, nodes, width, Some(parent));
        }
        Ok(())
    }

    /// §5.5: rebuilds the distance field, with the ruin slots when given.
    pub(super) fn rebuild_distance_field(&mut self, ruins: Option<&[IPoint]>) {
        let lvl = &self.level;
        let (w, h) = (lvl.width, lvl.height);
        let mut xs = Vec::new();
        if lvl.mirrored {
            let mut x = w - 1;
            while x >= 0 {
                xs.push(x);
                x -= 1000;
            }
        } else {
            let mut x = 0;
            while x < w {
                xs.push(x);
                x += 1000;
            }
        }
        let use_outposts = lvl.params.force_outpost_position == Vec2::ZERO;
        let start_seg = (use_outposts && lvl.start_side_outpost())
            .then(|| (lvl.start, IPoint::new(lvl.start.x, h)));
        let end_seg =
            (use_outposts && lvl.end_side_outpost()).then(|| (lvl.end, IPoint::new(lvl.end.x, h)));
        let points = [
            lvl.start,
            IPoint::new(lvl.start_exit.x, h),
            lvl.end,
            IPoint::new(lvl.end_exit.x, h),
        ];
        let mut field = Vec::new();
        for x in xs {
            let mut y = 0;
            while y < h {
                let p = IPoint::new(x, y);
                let mut d2 = f64::MAX;
                for t in &lvl.tunnels {
                    d2 = d2.min(tunnel_distance_squared(p, &t.nodes));
                }
                for r in ruins.unwrap_or(&[]) {
                    let dx = f64::from(r.x - p.x);
                    let dy = f64::from(r.y - p.y);
                    let v = if dx.abs() < 10_000.0 && dy.abs() < 10_000.0 {
                        0.0
                    } else {
                        dx * dx + dy * dy
                    };
                    d2 = d2.min(v);
                }
                for q in points {
                    d2 = d2.min(p.to_dvec2().distance_squared(q.to_dvec2()));
                }
                for (a, b) in [start_seg, end_seg].into_iter().flatten() {
                    d2 = d2.min(point_segment_distance_squared(p, a, b));
                }
                field.push((p, d2.sqrt()));
                y += 1000;
            }
        }
        self.level.distance_field = field;
    }

    /// §5.6 `FindPosAwayFromMainPath`.
    pub(super) fn find_pos_away_from_main_path(
        &mut self,
        min_distance: f64,
        as_close_as_possible: bool,
        limits: Option<Rect>,
    ) -> Result<IPoint, LevelGenError> {
        let lvl = &self.level;
        let above: Vec<(IPoint, f64)> = lvl
            .distance_field
            .iter()
            .copied()
            .filter(|(p, _)| f64::from(p.y) > f64::from(bottom_y(lvl, p.x as f32)) + min_distance)
            .collect();
        if above.is_empty() {
            tracing::error!("no position above the sea floor for distance {min_distance}");
            let n = lvl.distance_field.len() as i32;
            let i = self.rng.int(n, "pos_away.fallback");
            return usize::try_from(i)
                .ok()
                .and_then(|i| self.level.distance_field.get(i))
                .map(|(p, _)| *p)
                .ok_or(LevelGenError::Invalid("empty distance field"));
        }
        let in_limits = |p: IPoint| limits.is_none_or(|l| l.contains(p));
        let valid: Vec<(IPoint, f64)> = above
            .iter()
            .copied()
            .filter(|(p, d)| *d >= min_distance && in_limits(*p))
            .collect();
        if valid.is_empty() {
            tracing::warn!("no position at least {min_distance} away from the main path");
            let mut fallback: Vec<(IPoint, f64)> = if limits.is_some() {
                above
                    .iter()
                    .copied()
                    .filter(|(p, _)| in_limits(*p))
                    .collect()
            } else {
                Vec::new()
            };
            if fallback.is_empty() {
                fallback = above;
            }
            let mut best = fallback[0];
            for s in &fallback {
                if s.1 > best.1 {
                    best = *s;
                }
            }
            return Ok(best.0);
        }
        if as_close_as_possible {
            let mut best = valid[0];
            for s in &valid {
                if s.1 < best.1 {
                    best = *s;
                }
            }
            return Ok(best.0);
        }
        let i = self.rng.int(valid.len() as i32, "pos_away.pick");
        usize::try_from(i)
            .ok()
            .and_then(|i| valid.get(i))
            .map(|(p, _)| *p)
            .ok_or(LevelGenError::Invalid("position pick out of range"))
    }
}

/// `BottomY(x)` (§6.2).
pub(super) fn bottom_y(level: &Level, x: f32) -> f32 {
    let pts = &level.sea_floor.points;
    let n = pts.len() as i32;
    if n < 2 {
        return level.sea_floor.bottom_pos as f32;
    }
    let interval = (level.width / (n - 1)) as f32;
    let index = (x / interval).floor();
    if index < 0.0 || index >= (n - 1) as f32 || index.is_nan() {
        return level.sea_floor.bottom_pos as f32;
    }
    let i = index as usize;
    let (a, b) = (pts[i], pts[i + 1]);
    let t = clamp((x - a.x as f32) / interval, 0.0, 1.0);
    super::math::lerp(a.y as f32, b.y as f32, t)
}
