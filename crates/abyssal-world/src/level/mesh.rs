// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Render meshes of the level walls [client]: the batch meshes (inner
//! textured wall, wall edge, solid fill) and the extra walls' meshes. Only
//! vertex data; drawing is the level renderer's.
//!
//! Rules: `docs/specs/level-generation.md` §19 (and §18.6 order).

use abyssal_core::random::{GameRng, MtRandom};

use super::CaveId;
use super::bodies::{fan, sort_ccw};
use super::generate::Gen;
use super::graph::{CellId, EdgeId, Geometry};
use super::math::{Vec2, line_intersection};
use super::params::LevelGenerationParams;
use super::walls::edge_normal;

/// Depth of all wall vertices (§19.1).
pub const WALL_Z: f32 = 0.9;

/// One mesh vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallVertex {
    /// Position (display units; cell-local for extra walls) and depth.
    pub position: [f32; 3],
    /// RGBA colour.
    pub color: [u8; 4],
    /// Texture coordinates.
    pub uv: [f32; 2],
}

/// The meshes of one batch or extra wall (triangle lists, 3 vertices per
/// triangle).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WallMesh {
    /// The cave whose `Wall`/`WallEdge` sprites the batch uses when that
    /// cave's parameters define them (`None` = the level's sprites).
    pub cave: Option<CaveId>,
    /// Inner textured wall (batches) or the wall triangles (extra walls).
    pub wall: Vec<WallVertex>,
    /// Wall edge strips.
    pub edge: Vec<WallVertex>,
    /// Solid fill in black (batches only).
    pub fill: Vec<WallVertex>,
}

/// Inputs of the edge strips (§19.2).
#[derive(Debug, Clone, Copy)]
struct Strips {
    outward: f32,
    inward: f32,
    outer: [u8; 4],
    inner: [u8; 4],
    no_expand_through: bool,
    /// Texture coordinates = position ÷ this (the inner wall), else the
    /// edge UVs of step 5.
    position_uv: Option<f32>,
    edge_texture_width: f32,
    z: f32,
}

/// A cell whose strips met an invalid normal (§19.2 step 4).
struct InvalidNormal;

fn vertex(p: Vec2, z: f32, color: [u8; 4], uv: [f32; 2]) -> WallVertex {
    WallVertex {
        position: [p.x, p.y, z],
        color,
        uv,
    }
}

fn shares(a: Vec2, e: (Vec2, Vec2)) -> bool {
    e.0.nearly_equals(a) || e.1.nearly_equals(a)
}

fn is_valid(v: Vec2) -> bool {
    v.x.is_finite() && v.y.is_finite()
}

/// `WrapAngleTwoPi(VectorToAngle(v))`.
fn angle(v: Vec2) -> f32 {
    let a = v.y.atan2(v.x);
    let tau = std::f32::consts::TAU;
    let w = a % tau;
    if w < 0.0 { w + tau } else { w }
}

/// The first other edge of `cell` sharing `p`, then (if it has an
/// adjacent cell) that cell's first other solid edge sharing `p`.
/// Returns (own neighbour, chosen neighbour, the chosen one's cell).
fn neighbour(
    geo: &Geometry,
    cell: CellId,
    edge: EdgeId,
    p: Vec2,
) -> (Option<EdgeId>, Option<(EdgeId, CellId)>) {
    let own = geo.cells[cell].edges.iter().copied().find(|&o| {
        o != edge && {
            let e = &geo.edges[o];
            shares(p, (e.p1, e.p2))
        }
    });
    let Some(own) = own else {
        return (None, None);
    };
    if let Some(adj) = geo.edges[own].adjacent(cell)
        && let Some(pref) = geo.cells[adj].edges.iter().copied().find(|&o| {
            o != own && geo.edges[o].solid && {
                let e = &geo.edges[o];
                shares(p, (e.p1, e.p2))
            }
        })
    {
        return (Some(own), Some((pref, adj)));
    }
    (Some(own), Some((own, cell)))
}

/// §19.2 for one cell.
fn cell_strips(
    geo: &Geometry,
    cell: CellId,
    s: &Strips,
    out: &mut Vec<WallVertex>,
) -> Result<(), InvalidNormal> {
    let edges = &geo.cells[cell].edges;
    let centre = geo.untranslated_centre(cell);
    let (mut lo, mut hi) = (Vec2::new(f32::MAX, f32::MAX), Vec2::new(f32::MIN, f32::MIN));
    let mut circumference = 0.0f32;
    for &e in edges {
        let e = &geo.edges[e];
        lo = Vec2::new(lo.x.min(e.p1.x), lo.y.min(e.p1.y));
        hi = Vec2::new(hi.x.max(e.p1.x), hi.y.max(e.p1.y));
        circumference += e.p1.distance(e.p2);
    }
    let box_centre = (lo + hi) * 0.5;
    for &e in edges {
        let edge = &geo.edges[e];
        if !edge.solid {
            continue;
        }
        let (p1, p2) = (edge.p1, edge.p2);
        let len = p1.distance(p2);
        let normal = edge_normal(p1, p2, Some(centre));
        let side = |p: Vec2| -> (Vec2, f32, Option<EdgeId>) {
            let mut t = s.inward.min(len);
            let (own, chosen) = neighbour(geo, cell, e, p);
            let n = match chosen {
                None => (centre - p).normalize(),
                Some((o, ocell)) => {
                    let oe = &geo.edges[o];
                    let olen = oe.p1.distance(oe.p2);
                    if !oe.solid {
                        t = t.min(olen / 2.0);
                        let far = if oe.p1.nearly_equals(p) { oe.p2 } else { oe.p1 };
                        (far - p).normalize()
                    } else {
                        let on = edge_normal(oe.p1, oe.p2, Some(geo.untranslated_centre(ocell)));
                        let own_len = own.map_or(f32::MAX, |x| {
                            let x = &geo.edges[x];
                            x.p1.distance(x.p2)
                        });
                        t = t.min(olen).min(own_len);
                        let sum = (normal + on).normalize();
                        if is_valid(sum) { -sum } else { -normal }
                    }
                }
            };
            t = t.min(p.distance(centre));
            (n, t, chosen.map(|(o, _)| o))
        };
        let (n_l, mut t1, left) = side(p1);
        let (n_r, mut t2, right) = side(p2);
        if !is_valid(n_l) || !is_valid(n_r) {
            return Err(InvalidNormal);
        }
        // Step 5: edge UVs.
        let mut u1 = angle(p1 - box_centre);
        let mut u2 = angle(p2 - box_centre);
        if u1 - u2 > std::f32::consts::PI {
            u1 -= std::f32::consts::TAU;
        }
        let repeat = ((circumference / 2.0 / s.edge_texture_width) as i32).max(1) as f32;
        u1 = u1 / std::f32::consts::TAU * repeat;
        u2 = u2 / std::f32::consts::TAU * repeat;
        if (u2 - u1) * s.edge_texture_width < 0.1 * len {
            u2 = u1 + len / 2.0 / s.edge_texture_width;
        }
        // Step 6.
        if s.no_expand_through {
            for &o in edges {
                if o == e {
                    continue;
                }
                let oe = &geo.edges[o];
                if edge_normal(oe.p1, oe.p2, Some(centre)).dot(normal) > 0.0 {
                    continue;
                }
                if Some(o) != left
                    && let Some(hit) = line_intersection(p1, p1 + n_l * t1, oe.p1, oe.p2, true)
                {
                    t1 = t1.min(p1.distance(hit));
                }
                if Some(o) != right
                    && let Some(hit) = line_intersection(p2, p2 + n_r * t2, oe.p1, oe.p2, true)
                {
                    t2 = t2.min(p2.distance(hit));
                }
            }
        }
        // Step 7.
        t1 = t1.max(100.0f32.min(s.inward));
        t2 = t2.max(100.0f32.min(s.inward));
        // Step 8.
        let o1 = p1 - n_l * s.outward;
        let o2 = p2 - n_r * s.outward;
        let i1 = p1 + n_l * t1;
        let i2 = p2 + n_r * t2;
        let uv = |p: Vec2, u: f32, v: f32| match s.position_uv {
            Some(size) => [p.x / size, p.y / size],
            None => [u, v],
        };
        out.push(vertex(o1, s.z, s.outer, uv(o1, u1, 0.0)));
        out.push(vertex(o2, s.z, s.outer, uv(o2, u2, 0.0)));
        out.push(vertex(i1, s.z, s.inner, uv(i1, u1, 1.0)));
        out.push(vertex(i1, s.z, s.inner, uv(i1, u1, 1.0)));
        out.push(vertex(o2, s.z, s.outer, uv(o2, u2, 0.0)));
        out.push(vertex(i2, s.z, s.inner, uv(i2, u2, 1.0)));
    }
    Ok(())
}

/// The mesh of a piece of a broken wall from its corners around its centre
/// (§19.3 as for every destructible wall; `level-rendering.md` §7.4).
pub fn piece_mesh(p: &LevelGenerationParams, corners: &[[f32; 2]]) -> WallMesh {
    let corners: Vec<Vec2> = corners.iter().map(|c| Vec2::new(c[0], c[1])).collect();
    let mut geo = Geometry::default();
    let cell = geo.cell_from_vertices(&corners);
    for e in geo.cells[cell].edges.clone() {
        geo.edges[e].cell1 = Some(cell);
        geo.edges[e].solid = true;
    }
    let centre = geo.untranslated_centre(cell);
    let mut sorted = corners;
    sort_ccw(&mut sorted, centre);
    let size = p.wall_texture_size;
    let wall = fan(&sorted, centre)
        .into_iter()
        .flatten()
        .map(|v| vertex(v, WALL_Z, [255; 4], [v.x / size, v.y / size]))
        .collect();
    let strips = edge_strips(p, [255; 4], WALL_Z);
    let mut edge = Vec::new();
    // The strips made before an invalid normal stay (§19.2 step 4).
    let _ = cell_strips(&geo, cell, &strips, &mut edge);
    WallMesh {
        cave: None,
        wall,
        edge,
        fill: Vec::new(),
    }
}

/// The edge strips of an extra wall in one colour.
fn edge_strips(p: &LevelGenerationParams, colour: [u8; 4], z: f32) -> Strips {
    Strips {
        outward: p.wall_edge_expand_outwards_amount,
        inward: p.wall_edge_expand_inwards_amount,
        outer: colour,
        inner: colour,
        no_expand_through: false,
        position_uv: None,
        edge_texture_width: p.wall_edge_texture_width,
        z,
    }
}

impl Gen<'_, '_> {
    /// Edge strips of `cells`; an invalid normal removes that cell's body
    /// from the world and clears its body reference (§19.2 step 4).
    fn strips(&mut self, cells: &[CellId], s: &Strips) -> Vec<WallVertex> {
        let mut out = Vec::new();
        for &c in cells {
            let mut v = Vec::new();
            match cell_strips(&self.level.geometry, c, s, &mut v) {
                Ok(()) => out.extend(v),
                Err(InvalidNormal) => {
                    // The vertices made before the invalid edge stay.
                    out.extend(v);
                    if let Some(b) = self.level.geometry.cells[c].body.take() {
                        self.level.bodies[b].enabled = false;
                        self.level.warnings.push(format!(
                            "invalid wall edge normal in cell {c}: body {b} removed (client)"
                        ));
                    }
                }
            }
        }
        out
    }

    /// §19.1: the batch meshes (client only).
    pub(super) fn batch_meshes(&mut self) {
        if !self.input.client {
            return;
        }
        let p = std::sync::Arc::clone(&self.level.params);
        for k in 0..self.level.batches.len() {
            let cells = self.level.batches[k].cells.clone();
            let wall = self.strips(
                &cells,
                &Strips {
                    outward: 0.0,
                    inward: p.wall_texture_expand_inwards_amount,
                    outer: p.wall_color,
                    inner: [0, 0, 0, 255],
                    no_expand_through: true,
                    position_uv: Some(p.wall_texture_size),
                    edge_texture_width: p.wall_edge_texture_width,
                    z: WALL_Z,
                },
            );
            let edge = self.strips(
                &cells,
                &Strips {
                    outward: p.wall_edge_expand_outwards_amount,
                    inward: p.wall_edge_expand_inwards_amount,
                    outer: p.wall_color,
                    inner: p.wall_color,
                    no_expand_through: false,
                    position_uv: None,
                    edge_texture_width: p.wall_edge_texture_width,
                    z: WALL_Z,
                },
            );
            let fill = self.level.batches[k]
                .triangles
                .iter()
                .flat_map(|t| {
                    t.iter()
                        .map(|v| vertex(*v, WALL_Z, [0, 0, 0, 255], [0.0, 0.0]))
                })
                .collect();
            let cave = self.level.batches[k].cave;
            self.level.meshes.push(WallMesh {
                cave,
                wall,
                edge,
                fill,
            });
        }
    }

    /// §19.3: the mesh of extra wall `index` (client only), relative to
    /// its body.
    pub(super) fn extra_wall_mesh(&mut self, index: usize) {
        if !self.input.client {
            return;
        }
        let p = std::sync::Arc::clone(&self.level.params);
        let wall = &self.level.extra_walls[index];
        if wall.body_id.is_none() {
            return;
        }
        let z = if wall.destructible.is_some() {
            // Unsynced visual draw (`level-generation.md` §27: may differ).
            let mut r = MtRandom::from_u32(index as u32);
            WALL_Z + r.next_double() as f32 * 0.1
        } else {
            WALL_Z
        };
        // Destructible walls are white (`level-rendering.md` §7.4).
        let colour = if wall.destructible.is_some() {
            [255; 4]
        } else {
            p.wall_color
        };
        let tris: Vec<WallVertex> = wall
            .triangles
            .iter()
            .flat_map(|t| {
                t.iter().map(|v| {
                    vertex(
                        *v,
                        z,
                        colour,
                        [v.x / p.wall_texture_size, v.y / p.wall_texture_size],
                    )
                })
            })
            .collect();
        let cells = wall.cells.clone();
        let edge = self.strips(&cells, &edge_strips(&p, colour, z));
        self.level.extra_walls[index].mesh = Some(WallMesh {
            cave: None,
            wall: tris,
            edge,
            fill: Vec::new(),
        });
    }
}
