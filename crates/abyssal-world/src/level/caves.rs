// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Caves (stage 5, and the abyss caves of stage 8) and the jagged line.
//!
//! Rules: `docs/specs/level-generation.md` §8.

use std::sync::Arc;

use super::generate::{Gen, LevelGenError};
use super::math::{Axis, IPoint, Rect, Vec2, axis_aligned_intersection};
use super::params::{CaveGenerationParams, pick_cave};
use super::rng::LevelRng;
use super::{
    CAVE_TUNNEL_WIDTH, Cave, PositionOfInterest, PositionType, Tunnel, TunnelId, TunnelType,
};

/// The jagged line (§8.3): `iterations` rounds of splitting every segment
/// at its midpoint moved along its left normal by `Rf(−offset, offset)`
/// (the offset halves after each round), reflected into `bounds`.
pub(super) fn jagged_line(
    rng: &mut LevelRng<'_>,
    start: Vec2,
    end: Vec2,
    iterations: usize,
    offset: f32,
    bounds: Option<Rect>,
    tag: &'static str,
) -> Vec<(Vec2, Vec2)> {
    let mut segments = vec![(start, end)];
    let mut offset = offset;
    for _ in 0..iterations {
        let mut next = Vec::with_capacity(segments.len() * 2);
        for (a, b) in &segments {
            let mid = (*a + *b) * 0.5;
            let d = (*b - *a).normalize();
            let normal = Vec2::new(-d.y, d.x);
            let mut m = mid + normal * rng.range_f(-offset, offset, tag);
            if let Some(r) = bounds {
                let (x0, x1, y0, y1) = (r.x0() as f32, r.x1() as f32, r.y0() as f32, r.y1() as f32);
                if m.x < x0 {
                    m.x = x0 + (x0 - m.x);
                } else if m.x > x1 {
                    m.x = x1 - (m.x - x1);
                }
                if m.y < y0 {
                    m.y = y0 + (y0 - m.y);
                } else if m.y > y1 {
                    m.y = y1 - (m.y - y1);
                }
            }
            next.push((*a, m));
            next.push((m, *b));
        }
        segments = next;
        offset *= 0.5;
    }
    segments
}

/// Tunnel nodes from a jagged line: each segment's start, then the last
/// segment's end, truncated.
fn line_nodes(segments: &[(Vec2, Vec2)]) -> Vec<IPoint> {
    let mut nodes: Vec<IPoint> = segments.iter().map(|(a, _)| a.trunc()).collect();
    if let Some((_, b)) = segments.last() {
        nodes.push(b.trunc());
    }
    nodes
}

impl Gen<'_, '_> {
    /// §8.1 (stage 5, before `Check(CaveGen)`).
    pub(super) fn caves(&mut self) -> Result<(), LevelGenError> {
        self.reset()?;
        let p = Arc::clone(&self.level.params);
        let mut count = p.cave_count;
        if self.input.mission_requires_cave {
            count = count.max(1);
        }
        let (w, h) = (self.level.width, self.level.height);
        for _ in 0..count {
            let biome = self.level.biome.clone();
            let params = pick_cave(self.input.caves, &p, &biome, false, self.rng)
                .ok_or(LevelGenError::NoCaveParams)?;
            let size = IPoint::new(
                self.rng
                    .range_i(params.min_width, params.max_width, "cave.width"),
                self.rng
                    .range_i(params.min_height, params.max_height, "cave.height"),
            );
            let padding = (size.x as f32 * 1.2) as i32;
            let allowed = Rect::new(padding, padding, w - 2 * padding, h - 2 * padding);
            let radius = size.x.max(size.y) / 2;
            let d = (self.level.min_main_path_width + radius) as f32 * 1.25;
            let centre = self.find_pos_away_from_main_path(f64::from(d), true, Some(allowed))?;
            self.generate_cave(params, 0, centre, size, false);
            self.rebuild_distance_field(None);
        }
        Ok(())
    }

    /// §8.2 `GenerateCave`.
    pub(super) fn generate_cave(
        &mut self,
        params: Arc<CaveGenerationParams>,
        parent: TunnelId,
        c: IPoint,
        size: IPoint,
        is_abyss: bool,
    ) {
        let area = Rect::new(c.x - size.x / 2, c.y - size.y / 2, size.x, size.y);
        let parent_nodes = &self.level.tunnels[parent].nodes;
        let cd = c.to_dvec2();
        let mut closest: Option<IPoint> = None;
        let mut best = f64::MAX;
        for n in parent_nodes {
            if area.contains(*n) {
                continue;
            }
            let d = n.to_dvec2().distance_squared(cd);
            if d < best {
                best = d;
                closest = Some(*n);
            }
        }
        let closest = closest.unwrap_or(parent_nodes[0]);
        let (a1, a2) = (closest.to_vec2(), c.to_vec2());
        let (x0, x1, y0, y1) = (
            area.x0() as f32,
            area.x1() as f32,
            area.y0() as f32,
            area.y1() as f32,
        );
        let hit = axis_aligned_intersection(a1, a2, Axis::Horizontal, y1, x0, x1)
            .or_else(|| axis_aligned_intersection(a1, a2, Axis::Horizontal, y0, x0, x1))
            .or_else(|| axis_aligned_intersection(a1, a2, Axis::Vertical, x0, y0, y1))
            .or_else(|| axis_aligned_intersection(a1, a2, Axis::Vertical, x1, y0, y1));
        let entrance = hit.map_or(IPoint::new(area.x0(), area.y0()), Vec2::trunc);
        let exit = IPoint::new(c.x - (entrance.x - c.x), c.y - (entrance.y - c.y));
        let cave_id = self.level.caves.len();
        self.level.caves.push(Cave {
            params: Arc::clone(&params),
            area,
            start: entrance,
            end: exit,
            is_abyss,
            tunnels: Vec::new(),
        });
        let mut branches: Vec<TunnelId> = Vec::new();
        let (s, e) = (entrance.to_vec2(), exit.to_vec2());
        let segs = jagged_line(
            self.rng,
            s,
            e,
            3,
            0.75 * s.distance(e),
            Some(area),
            "cave.jag",
        );
        branches.push(self.push_cave_tunnel(line_nodes(&segs), parent));
        let count = self.rng.range_i(
            params.min_branch_count,
            params.max_branch_count + 1,
            "cave.branch_count",
        );
        for _ in 0..count {
            let Some(pi) = self.rng.pick(branches.len(), "cave.branch_parent") else {
                break;
            };
            let pb = branches[pi];
            let nodes = self.level.tunnels[pb].nodes.clone();
            let n = nodes.len() as i32;
            let si = self.rng.int(n / 2, "cave.branch_start");
            let ei = self.rng.range_i(n / 2, n, "cave.branch_end");
            let at = |i: i32| usize::try_from(i).ok().and_then(|i| nodes.get(i).copied());
            let (Some(bs), Some(be)) = (at(si), at(ei)) else {
                continue;
            };
            let (s, e) = (bs.to_vec2(), be.to_vec2());
            let segs = jagged_line(
                self.rng,
                s,
                e,
                3,
                0.75 * s.distance(e),
                Some(area),
                "cave.jag",
            );
            branches.push(self.push_cave_tunnel(line_nodes(&segs), pb));
        }
        for &t in &branches {
            let Some(last) = self.level.tunnels[t].nodes.last().copied() else {
                continue;
            };
            let position_type = if last.y < self.level.abyss.start {
                PositionType::AbyssCave
            } else {
                PositionType::Cave
            };
            self.level.positions_of_interest.push(PositionOfInterest {
                position: last,
                position_type,
                cave: Some(cave_id),
                ruin: None,
                submarine: None,
                is_valid: true,
            });
            self.level.caves[cave_id].tunnels.push(t);
        }
    }

    fn push_cave_tunnel(&mut self, nodes: Vec<IPoint>, parent: TunnelId) -> TunnelId {
        self.level.tunnels.push(Tunnel {
            tunnel_type: TunnelType::Cave,
            nodes,
            min_width: CAVE_TUNNEL_WIDTH,
            parent: Some(parent),
            cells: Vec::new(),
            waypoints: Vec::new(),
        });
        self.level.tunnels.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::{MtRandom, SyncedStreams};

    #[test]
    fn jagged_line_draw_count_and_bounds() {
        let mut s = SyncedStreams {
            synced: MtRandom::from_u32(1),
            client_only: None,
        };
        let mut rng = LevelRng::new(&mut s, "a", false);
        rng.reset().unwrap();
        let area = Rect::new(0, 0, 1000, 1000);
        let segs = jagged_line(
            &mut rng,
            Vec2::new(100.0, 500.0),
            Vec2::new(900.0, 500.0),
            3,
            600.0,
            Some(area),
            "t",
        );
        assert_eq!(segs.len(), 8);
        assert_eq!(rng.draws, 7);
        // Consecutive segments join.
        for w in segs.windows(2) {
            assert_eq!(w[0].1, w[1].0);
        }
        assert_eq!(segs[0].0, Vec2::new(100.0, 500.0));
        assert_eq!(segs[7].1, Vec2::new(900.0, 500.0));
        assert_eq!(line_nodes(&segs).len(), 9);
    }
}
