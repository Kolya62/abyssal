// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wall geometry before the bodies: the edge normal, solid edges and the
//! rounding of wall cells (stage 16, first half).
//!
//! Rules: `docs/specs/level-generation.md` §10.3 (edge normal), §18.1,
//! §18.2, §18.6 (counter-clockwise order).

use abyssal_core::collections::HashSet;

use super::generate::Gen;
use super::graph::{CellId, CellType, Edge, EdgeId, Geometry};
use super::math::{Vec2, compare_ccw, line_intersection, segments_intersect, sign_f};

/// The normal of the segment p1–p2 relative to a centre (§10.3):
/// d = normalize(p1 − p2), n = (d.y, −d.x), flipped when it points away
/// from the midpoint as seen from the centre. Without a centre no flip.
pub fn edge_normal(p1: Vec2, p2: Vec2, centre: Option<Vec2>) -> Vec2 {
    let d = (p1 - p2).normalize();
    let n = Vec2::new(d.y, -d.x);
    match centre {
        Some(c) => {
            let mid = (p1 + p2) * 0.5;
            if n.dot((mid - c).normalize()) < 0.0 {
                -n
            } else {
                n
            }
        }
        None => n,
    }
}

impl Geometry {
    /// The normal of an edge relative to a cell (§10.3); the cell may be
    /// absent.
    pub fn edge_normal(&self, edge: EdgeId, cell: Option<CellId>) -> Vec2 {
        let e = &self.edges[edge];
        edge_normal(e.p1, e.p2, cell.map(|c| self.untranslated_centre(c)))
    }
}

impl Gen<'_, '_> {
    /// §18.1: solid = no adjacent cell, or the adjacent cell is not in
    /// the solid list.
    pub(super) fn solid_edges(&mut self) {
        let lvl = &mut self.level;
        let solid: HashSet<CellId> = lvl.solid_cells.iter().copied().collect();
        for &c in &lvl.solid_cells {
            for k in 0..lvl.geometry.cells[c].edges.len() {
                let e = lvl.geometry.cells[c].edges[k];
                let adj = lvl.geometry.edges[e].adjacent(c);
                lvl.geometry.edges[e].solid = adj.is_none_or(|a| !solid.contains(&a));
            }
        }
    }

    /// §18.2: rounds every solid cell (solid-list order) when rounding or
    /// irregularity is above 0.01.
    pub(super) fn round_cells(&mut self) {
        let p = &self.level.params;
        if p.cell_rounding_amount <= 0.01 && p.cell_irregularity <= 0.01 {
            return;
        }
        let cells = self.level.solid_cells.clone();
        for c in cells {
            self.round_cell(c);
        }
    }

    fn round_cell(&mut self, cell: CellId) {
        let p = std::sync::Arc::clone(&self.level.params);
        let min_len = p.cell_subdivision_length;
        let rounding = p.cell_rounding_amount;
        let irregularity = p.cell_irregularity;
        let min_thickness = p.wall_texture_expand_inwards_amount;
        let centre = self.level.geometry.untranslated_centre(cell);
        let old_edges = self.level.geometry.cells[cell].edges.clone();
        let mut new_edges: Vec<EdgeId> = Vec::with_capacity(old_edges.len());
        for &e in &old_edges {
            let edge = self.level.geometry.edges[e].clone();
            if !edge.solid || edge.outside_level {
                new_edges.push(e);
                continue;
            }
            let (p1, p2) = (edge.p1, edge.p2);
            let max_extrusion = self.max_extrusion(cell, e, &edge);
            let normal = self.level.geometry.edge_normal(e, Some(cell));
            let len = p1.distance(p2);
            let n = ((f64::from(len / min_len)).ceil() as i32).max(1);
            let mut points = vec![p1];
            for k in 1..n {
                let t = k as f32 / n as f32;
                let mut c = 0.5 - (0.5 - t).abs();
                c = (c * std::f32::consts::PI).sin();
                let v = irregularity * self.rng.range_f(-0.5, 0.5, "round.irregularity");
                let mut ext = len * (rounding * 0.25 * c + v * 0.25);
                ext = ext.min(max_extrusion);
                let base = p1 + (p2 - p1) * t;
                let next = p1 + (p2 - p1) * ((k + 1) as f32 / n as f32);
                if ext < 0.0 && min_thickness > 0.0 {
                    let margin = min_thickness * sign_f(ext) as f32;
                    for &other in &old_edges {
                        if other == e {
                            continue;
                        }
                        let o = &self.level.geometry.edges[other];
                        if let Some(hit) = line_intersection(
                            base,
                            base + normal * (ext + margin),
                            o.p1,
                            o.p2,
                            true,
                        ) {
                            ext = ext.min(p1.distance(hit)) - margin;
                            ext = ext.min(len / 2.0);
                        }
                    }
                }
                let point = base + normal * ext;
                let last = *points.last().unwrap_or(&p1);
                if self.rounding_rejects(cell, centre, p1, p2, point, last, base, next, normal) {
                    continue;
                }
                points.push(point);
            }
            points.push(p2);
            for w in points.windows(2) {
                let mut ne = Edge::new(w[0], w[1]);
                ne.site1 = edge.site1;
                ne.site2 = edge.site2;
                ne.cell1 = edge.cell1;
                ne.cell2 = edge.cell2;
                ne.solid = edge.solid;
                ne.outside_level = edge.outside_level;
                ne.next_to_cave = edge.next_to_cave;
                ne.next_to_main_path = edge.next_to_main_path;
                ne.next_to_side_path = edge.next_to_side_path;
                ne.mirrored = edge.mirrored;
                new_edges.push(self.level.geometry.add_edge(ne));
            }
        }
        self.level.geometry.cells[cell].edges = new_edges;
    }

    /// §18.2 step 2: the extrusion limit from a roughly parallel solid
    /// edge across a non-solid neighbour.
    fn max_extrusion(&self, cell: CellId, e: EdgeId, edge: &Edge) -> f32 {
        let geo = &self.level.geometry;
        let Some(adj) = edge.adjacent(cell) else {
            return f32::INFINITY;
        };
        if geo.cells[adj].cell_type == CellType::Solid {
            return f32::INFINITY;
        }
        let dir = (edge.p2 - edge.p1).normalize();
        for &o in &geo.cells[adj].edges {
            if o == e {
                continue;
            }
            let oe = &geo.edges[o];
            let Some(other) = oe.adjacent(adj) else {
                continue;
            };
            if geo.cells[other].cell_type != CellType::Solid {
                continue;
            }
            let odir = (oe.p2 - oe.p1).normalize();
            if dir.dot(odir).abs() > 0.7 {
                // Matches original behaviour: |p1 − q2| twice, |p2 − q2| never.
                let d = edge
                    .p1
                    .distance(oe.p1)
                    .min(edge.p1.distance(oe.p2))
                    .min(edge.p2.distance(oe.p1));
                return (d - 200.0).max(0.0);
            }
        }
        f32::INFINITY
    }

    /// §18.2 steps 7–9.
    #[allow(clippy::too_many_arguments)]
    fn rounding_rejects(
        &self,
        cell: CellId,
        centre: Vec2,
        p1: Vec2,
        p2: Vec2,
        point: Vec2,
        last: Vec2,
        base: Vec2,
        next: Vec2,
        normal: Vec2,
    ) -> bool {
        let geo = &self.level.geometry;
        let mid = (p1 + p2 + point) * (1.0 / 3.0);
        for other in self.level.cells_near(point, 2) {
            if other == cell || geo.cells[other].cell_type != CellType::Solid {
                continue;
            }
            if geo.contains(other, point) {
                return true;
            }
            for &oe in &geo.cells[other].edges {
                let v = geo.edges[oe].p1;
                if !segments_intersect(v, mid, p1, point)
                    && !segments_intersect(v, mid, p2, point)
                    && !segments_intersect(v, mid, p1, p2)
                {
                    return true;
                }
            }
        }
        if edge_normal(last, point, Some(centre)).dot(normal) < 0.0
            || edge_normal(point, p2, Some(centre)).dot(normal) < 0.0
        {
            return true;
        }
        compare_ccw(last, base, centre) != compare_ccw(last, point, centre)
            || compare_ccw(base, next, centre) != compare_ccw(point, next, centre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_normal_points_away_from_the_centre() {
        let n = edge_normal(
            Vec2::new(0.0, 10.0),
            Vec2::new(10.0, 10.0),
            Some(Vec2::new(5.0, 0.0)),
        );
        assert_eq!(n, Vec2::new(0.0, 1.0));
        let n = edge_normal(
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
            Some(Vec2::new(5.0, 0.0)),
        );
        assert_eq!(n, Vec2::new(0.0, 1.0));
        // Without a centre: (d.y, −d.x) of d = normalize(p1 − p2).
        let n = edge_normal(Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0), None);
        assert_eq!(n, Vec2::new(0.0, -1.0));
    }
}
