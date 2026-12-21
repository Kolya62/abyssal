// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// This file is a modified Rust port of the public C# Voronoi code by Burhan
// Joukhadar (CodeProject tip 797123, "Fast Voronoi Diagram in C#", file
// Voronoi.cs), itself a port of Zhenyu Pan's Java version of Shane
// O'Sullivan's C++ VoronoiDiagramGenerator, which is based on Steven
// Fortune's C sweep-line program. See THIRD_PARTY_NOTICES.md. The notices of
// that file are reproduced below, unchanged:
//
// * The author of this software is Steven Fortune.  Copyright (c) 1994 by AT&T
// * Bell Laboratories.
// * Permission to use, copy, modify, and distribute this software for any
// * purpose without fee is hereby granted, provided that this entire notice
// * is included in all copies of any software which is or includes a copy
// * or modification of this software and in all copies of the supporting
// * documentation for such software.
// * THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
// * WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
// * REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
// * OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
//
// * This code was originally written by Stephan Fortune in C code.  I, Shane O'Sullivan,
// * have since modified it, encapsulating it in a C++ class and, fixing memory leaks and
// * adding accessors to the Voronoi Edges.
// * Permission to use, copy, modify, and distribute this software for any
// * purpose without fee is hereby granted, provided that this entire notice
// * is included in all copies of any software which is or includes a copy
// * or modification of this software and in all copies of the supporting
// * documentation for such software.
// * THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
// * WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
// * REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
// * OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
//
// * Java Version by Zhenyu Pan
// * Permission to use, copy, modify, and distribute this software for any
// * purpose without fee is hereby granted, provided that this entire notice
// * is included in all copies of any software which is or includes a copy
// * or modification of this software and in all copies of the supporting
// * documentation for such software.
// * THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
// * WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
// * REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
// * OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.
//
// * C# Version by Burhan Joukhadar
// *
// * Permission to use, copy, modify, and distribute this software for any
// * purpose without fee is hereby granted, provided that this entire notice
// * is included in all copies of any software which is or includes a copy
// * or modification of this software and in all copies of the supporting
// * documentation for such software.
// * THIS SOFTWARE IS BEING PROVIDED "AS IS", WITHOUT ANY EXPRESS OR IMPLIED
// * WARRANTY.  IN PARTICULAR, NEITHER THE AUTHORS NOR AT&T MAKE ANY
// * REPRESENTATION OR WARRANTY OF ANY KIND CONCERNING THE MERCHANTABILITY
// * OF THIS SOFTWARE OR ITS FITNESS FOR ANY PARTICULAR PURPOSE.

//! Fortune's sweep-line Voronoi solver in the exact formulation of the
//! public C → C++ → Java → C# lineage, which the original game embeds.
//!
//! Rules: `docs/specs/level-generation.md` §10.1 (the solver only; the game's
//! additions on top of it, such as cells, edge flags, float end points and
//! the area variant, are specified there and implemented by the level
//! generator, not here).
//!
//! Seed parity depends on getting the same edges in the same order, so the
//! port keeps every detail that affects the output: double arithmetic in the
//! same operation order, the .NET sort of the sites, the hashed event queue
//! and beach line (including their bucket arithmetic), the order in which
//! edges are clipped and emitted, and the edges that are emitted twice. Only
//! the bookkeeping that never reaches the output (vertex and edge numbers) is
//! left out. The upstream code was ported closely under its permissive
//! notices; the structure (index arenas instead of object references,
//! `Result` instead of null dereferences) is our own.

mod elements;
#[cfg(test)]
mod tests;

pub use elements::{GraphEdge, Point};

use elements::{Edge, HalfEdge, LE, RE, Site, compare_sites_yx};

use crate::dotnet_sort::introsort_by;

/// The bounding box the edges are clipped to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Smallest x.
    pub min_x: f64,
    /// Largest x.
    pub max_x: f64,
    /// Smallest y.
    pub min_y: f64,
    /// Largest y.
    pub max_y: f64,
}

/// Why the solver could not produce a diagram.
///
/// The upstream code throws (index out of range, null dereference) in these
/// situations, so its caller gets no diagram either.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VoronoiError {
    /// The site list is empty.
    #[error("no sites to build a Voronoi diagram from")]
    NoSites,
    /// The sweep reached a state the algorithm does not expect (possible only
    /// with degenerate input such as NaN coordinates).
    #[error("the Voronoi sweep reached an inconsistent state: {0}")]
    Inconsistent(&'static str),
}

/// The solver's configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Voronoi {
    min_distance_between_sites: f64,
}

impl Voronoi {
    /// A solver that drops every edge whose two sites are closer than
    /// `min_distance_between_sites` (the original game uses 1.0 for levels
    /// and 0.5 for the campaign map).
    pub const fn new(min_distance_between_sites: f64) -> Self {
        Self {
            min_distance_between_sites,
        }
    }

    /// Computes the Voronoi edges of `sites`, clipped to `bounds`, in the
    /// upstream emission order.
    ///
    /// A reversed box (min > max on an axis) is swapped first. Each edge's
    /// `site1` is the site whose arc was split (site event) or the lower one
    /// by y (vertex event); `site2` is the other. An edge is emitted when it
    /// gets its second end point; edges still open when the sweep ends follow,
    /// left to right along the beach line, so an edge that never got a vertex
    /// is emitted twice. One site gives no edges.
    pub fn generate(
        &self,
        sites: &[Point],
        bounds: Bounds,
    ) -> Result<Vec<GraphEdge>, VoronoiError> {
        if sites.is_empty() {
            return Err(VoronoiError::NoSites);
        }
        let mut border = bounds;
        if border.min_x > border.max_x {
            std::mem::swap(&mut border.min_x, &mut border.max_x);
        }
        if border.min_y > border.max_y {
            std::mem::swap(&mut border.min_y, &mut border.max_y);
        }
        let mut sweep = Sweep::new(sites, border, self.min_distance_between_sites);
        sweep.run()?;
        Ok(sweep.out)
    }
}

/// Converts a double to a 32-bit int like the .NET 8 JIT on x86-64
/// (`cvttsd2si`): truncation toward zero, and `i32::MIN` for NaN and for
/// values outside the int range. The hash bucket formulas below divide by the
/// site spread, which can be zero, so this case is reachable.
// Matches original behaviour: .NET 8 x64 double-to-int conversion (not
// saturating; .NET 9 changed it).
fn dotnet_x64_double_to_i32(v: f64) -> i32 {
    if v > -2_147_483_649.0 && v < 2_147_483_648.0 {
        v as i32
    } else {
        i32::MIN
    }
}

/// Hash bucket of a value: the converted value clamped to `0..size`.
fn bucket_index(scaled: f64, size: usize) -> usize {
    let raw = i64::from(dotnet_x64_double_to_i32(scaled));
    raw.clamp(0, size as i64 - 1) as usize
}

fn dist(s: Point, t: Point) -> f64 {
    let dx = s.x - t.x;
    let dy = s.y - t.y;
    (dx * dx + dy * dy).sqrt()
}

/// Index of the left sentinel of the beach line.
const LEFT_END: usize = 0;
/// Index of the right sentinel of the beach line.
const RIGHT_END: usize = 1;

/// State of one run.
struct Sweep {
    /// Sites sorted by y, then x.
    sites: Vec<Site>,
    border: Bounds,
    min_distance_between_sites: f64,
    xmin: f64,
    ymin: f64,
    deltax: f64,
    deltay: f64,
    /// Next site to hand out, in sorted order.
    site_cursor: usize,
    /// The lowest site; it answers for the sentinels.
    bottom_site: usize,
    edges: Vec<Edge>,
    half_edges: Vec<HalfEdge>,
    /// Event queue: the first entry of each bucket's list (ordered by
    /// priority, then vertex x).
    pq_heads: Vec<Option<usize>>,
    pq_count: usize,
    /// No non-empty bucket below this one.
    pq_min: usize,
    /// Beach-line hash: a half-edge near each x range, or none.
    el_hash: Vec<Option<usize>>,
    out: Vec<GraphEdge>,
}

impl Sweep {
    fn new(input: &[Point], border: Bounds, min_distance_between_sites: f64) -> Self {
        let n = input.len();
        let mut sites = Vec::with_capacity(n);
        let (mut xmin, mut ymin) = (input[0].x, input[0].y);
        let (mut xmax, mut ymax) = (xmin, ymin);
        for (i, p) in input.iter().enumerate() {
            sites.push(Site {
                coord: *p,
                input_index: i,
            });
            if p.x < xmin {
                xmin = p.x;
            } else if p.x > xmax {
                xmax = p.x;
            }
            if p.y < ymin {
                ymin = p.y;
            } else if p.y > ymax {
                ymax = p.y;
            }
        }
        // Matches original behaviour: the runtime's unstable sort decides the
        // order of sites with equal coordinates.
        introsort_by(&mut sites, compare_sites_yx);

        // Matches original behaviour: hash sizes from trunc(sqrt(n + 4)).
        let sqrt_nsites = ((n as f64) + 4.0).sqrt() as usize;
        let pq_size = 4 * sqrt_nsites;
        let el_size = 2 * sqrt_nsites;

        let mut half_edges = vec![HalfEdge::new(None, LE), HalfEdge::new(None, LE)];
        half_edges[LEFT_END].right = Some(RIGHT_END);
        half_edges[RIGHT_END].left = Some(LEFT_END);
        let mut el_hash = vec![None; el_size];
        el_hash[0] = Some(LEFT_END);
        el_hash[el_size - 1] = Some(RIGHT_END);

        Self {
            sites,
            border,
            min_distance_between_sites,
            xmin,
            ymin,
            deltax: xmax - xmin,
            deltay: ymax - ymin,
            site_cursor: 0,
            bottom_site: 0,
            edges: Vec::new(),
            half_edges,
            pq_heads: vec![None; pq_size],
            pq_count: 0,
            pq_min: 0,
            el_hash,
            out: Vec::new(),
        }
    }

    fn next_site(&mut self) -> Option<usize> {
        if self.site_cursor < self.sites.len() {
            self.site_cursor += 1;
            Some(self.site_cursor - 1)
        } else {
            None
        }
    }

    fn coord(&self, site: usize) -> Point {
        self.sites[site].coord
    }

    // ---- edges ---------------------------------------------------------

    /// Creates the bisector of two sites.
    fn bisect(&mut self, s1: usize, s2: usize) -> usize {
        let (p1, p2) = (self.coord(s1), self.coord(s2));
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let adx = if dx > 0.0 { dx } else { -dx };
        let ady = if dy > 0.0 { dy } else { -dy };
        let mut c = p1.x * dx + p1.y * dy + (dx * dx + dy * dy) * 0.5;
        let (a, b);
        if adx > ady {
            a = 1.0;
            b = dy / dx;
            c /= dx;
        } else {
            a = dx / dy;
            b = 1.0;
            c /= dy;
        }
        self.edges.push(Edge {
            a,
            b,
            c,
            ep: [None, None],
            reg: [s1, s2],
        });
        self.edges.len() - 1
    }

    /// Sets one end point of an edge; the second one emits the edge.
    fn endpoint(&mut self, edge: usize, side: usize, vertex: Point) {
        self.edges[edge].ep[side] = Some(vertex);
        if self.edges[edge].ep[RE - side].is_none() {
            return;
        }
        self.clip_line(edge);
    }

    /// Clips an edge to the box and emits it (unless its sites are too close
    /// or it lies entirely outside the box).
    fn clip_line(&mut self, edge: usize) {
        let e = self.edges[edge];
        let r0 = self.coord(e.reg[0]);
        let r1 = self.coord(e.reg[1]);
        let mut x1 = r0.x;
        let mut y1 = r0.y;
        let mut x2 = r1.x;
        let mut y2 = r1.y;
        let x = x2 - x1;
        let y = y2 - y1;
        if (x * x + y * y).sqrt() < self.min_distance_between_sites {
            return;
        }
        let Bounds {
            min_x: pxmin,
            max_x: pxmax,
            min_y: pymin,
            max_y: pymax,
        } = self.border;

        let (s1, s2) = if e.a == 1.0 && e.b >= 0.0 {
            (e.ep[1], e.ep[0])
        } else {
            (e.ep[0], e.ep[1])
        };

        if e.a == 1.0 {
            y1 = pymin;
            if let Some(s) = s1
                && s.y > pymin
            {
                y1 = s.y;
            }
            if y1 > pymax {
                y1 = pymax;
            }
            x1 = e.c - e.b * y1;
            y2 = pymax;
            if let Some(s) = s2
                && s.y < pymax
            {
                y2 = s.y;
            }
            if y2 < pymin {
                y2 = pymin;
            }
            x2 = e.c - e.b * y2;
            if (x1 > pxmax && x2 > pxmax) || (x1 < pxmin && x2 < pxmin) {
                return;
            }
            if x1 > pxmax {
                x1 = pxmax;
                y1 = (e.c - x1) / e.b;
            }
            if x1 < pxmin {
                x1 = pxmin;
                y1 = (e.c - x1) / e.b;
            }
            if x2 > pxmax {
                x2 = pxmax;
                y2 = (e.c - x2) / e.b;
            }
            if x2 < pxmin {
                x2 = pxmin;
                y2 = (e.c - x2) / e.b;
            }
        } else {
            x1 = pxmin;
            if let Some(s) = s1
                && s.x > pxmin
            {
                x1 = s.x;
            }
            if x1 > pxmax {
                x1 = pxmax;
            }
            y1 = e.c - e.a * x1;
            x2 = pxmax;
            if let Some(s) = s2
                && s.x < pxmax
            {
                x2 = s.x;
            }
            if x2 < pxmin {
                x2 = pxmin;
            }
            y2 = e.c - e.a * x2;
            if (y1 > pymax && y2 > pymax) || (y1 < pymin && y2 < pymin) {
                return;
            }
            if y1 > pymax {
                y1 = pymax;
                x1 = (e.c - y1) / e.a;
            }
            if y1 < pymin {
                y1 = pymin;
                x1 = (e.c - y1) / e.a;
            }
            if y2 > pymax {
                y2 = pymax;
                x2 = (e.c - y2) / e.a;
            }
            if y2 < pymin {
                y2 = pymin;
                x2 = (e.c - y2) / e.a;
            }
        }

        self.out.push(GraphEdge {
            p1: Point::new(x1, y1),
            p2: Point::new(x2, y2),
            site1: self.sites[e.reg[0]].input_index,
            site2: self.sites[e.reg[1]].input_index,
        });
    }

    // ---- event queue ---------------------------------------------------

    fn pq_bucket(&mut self, he: usize) -> usize {
        let size = self.pq_heads.len();
        let scaled = (self.half_edges[he].ystar - self.ymin) / self.deltay * size as f64;
        let bucket = bucket_index(scaled, size);
        if bucket < self.pq_min {
            self.pq_min = bucket;
        }
        bucket
    }

    fn pq_vertex(&self, he: usize) -> Result<Point, VoronoiError> {
        self.half_edges[he].vertex.ok_or(VoronoiError::Inconsistent(
            "queued half-edge without a vertex",
        ))
    }

    /// Queues a vertex event for `he` at `v` with priority `v.y + offset`.
    /// A new event goes before queued ones with the same priority and x.
    fn pq_insert(&mut self, he: usize, v: Point, offset: f64) -> Result<(), VoronoiError> {
        self.half_edges[he].vertex = Some(v);
        let ystar = v.y + offset;
        self.half_edges[he].ystar = ystar;
        let bucket = self.pq_bucket(he);
        let mut prev: Option<usize> = None;
        let next = loop {
            let next = match prev {
                None => self.pq_heads[bucket],
                Some(p) => self.half_edges[p].pq_next,
            };
            let Some(n) = next else { break None };
            let n_ystar = self.half_edges[n].ystar;
            if ystar > n_ystar || (ystar == n_ystar && v.x > self.pq_vertex(n)?.x) {
                prev = Some(n);
            } else {
                break Some(n);
            }
        };
        self.half_edges[he].pq_next = next;
        match prev {
            None => self.pq_heads[bucket] = Some(he),
            Some(p) => self.half_edges[p].pq_next = Some(he),
        }
        self.pq_count += 1;
        Ok(())
    }

    /// Removes `he`'s pending event, if any.
    fn pq_delete(&mut self, he: usize) -> Result<(), VoronoiError> {
        if self.half_edges[he].vertex.is_none() {
            return Ok(());
        }
        let bucket = self.pq_bucket(he);
        let after = self.half_edges[he].pq_next;
        if self.pq_heads[bucket] == Some(he) {
            self.pq_heads[bucket] = after;
        } else {
            let mut last = self.pq_heads[bucket];
            loop {
                let Some(l) = last else {
                    return Err(VoronoiError::Inconsistent(
                        "queued half-edge not in its bucket",
                    ));
                };
                if self.half_edges[l].pq_next == Some(he) {
                    self.half_edges[l].pq_next = after;
                    break;
                }
                last = self.half_edges[l].pq_next;
            }
        }
        self.pq_count -= 1;
        self.half_edges[he].vertex = None;
        Ok(())
    }

    /// The smallest queued event as (vertex x, priority).
    fn pq_min_point(&mut self) -> Result<Point, VoronoiError> {
        while self.pq_heads[self.pq_min].is_none() {
            self.pq_min += 1;
            if self.pq_min >= self.pq_heads.len() {
                return Err(VoronoiError::Inconsistent(
                    "event queue count without events",
                ));
            }
        }
        let he = self.pq_heads[self.pq_min].ok_or(VoronoiError::Inconsistent("empty bucket"))?;
        Ok(Point::new(self.pq_vertex(he)?.x, self.half_edges[he].ystar))
    }

    /// Takes the smallest event off the queue (after [`Self::pq_min_point`]).
    /// The half-edge keeps its vertex.
    fn pq_extract_min(&mut self) -> Result<usize, VoronoiError> {
        let he = self.pq_heads[self.pq_min].ok_or(VoronoiError::Inconsistent("empty bucket"))?;
        self.pq_heads[self.pq_min] = self.half_edges[he].pq_next;
        self.pq_count -= 1;
        Ok(he)
    }

    // ---- beach line ----------------------------------------------------

    fn create_half_edge(&mut self, edge: usize, side: usize) -> usize {
        self.half_edges.push(HalfEdge::new(Some(edge), side));
        self.half_edges.len() - 1
    }

    fn left(&self, he: usize) -> Result<usize, VoronoiError> {
        self.half_edges[he]
            .left
            .ok_or(VoronoiError::Inconsistent("no half-edge to the left"))
    }

    fn right(&self, he: usize) -> Result<usize, VoronoiError> {
        self.half_edges[he]
            .right
            .ok_or(VoronoiError::Inconsistent("no half-edge to the right"))
    }

    fn edge_of(&self, he: usize) -> Result<usize, VoronoiError> {
        self.half_edges[he]
            .edge
            .ok_or(VoronoiError::Inconsistent("sentinel used as an edge"))
    }

    /// The site left of a half-edge (the bottom site for a sentinel).
    fn left_reg(&self, he: usize) -> usize {
        match self.half_edges[he].edge {
            None => self.bottom_site,
            Some(e) => self.edges[e].reg[self.half_edges[he].side],
        }
    }

    /// The site right of a half-edge (the bottom site for a sentinel).
    fn right_reg(&self, he: usize) -> usize {
        match self.half_edges[he].edge {
            None => self.bottom_site,
            Some(e) => self.edges[e].reg[RE - self.half_edges[he].side],
        }
    }

    /// Links `new` into the beach line right of `lb`.
    fn el_insert(&mut self, lb: usize, new: usize) -> Result<(), VoronoiError> {
        let lb_right = self.right(lb)?;
        self.half_edges[new].left = Some(lb);
        self.half_edges[new].right = Some(lb_right);
        self.half_edges[lb_right].left = Some(new);
        self.half_edges[lb].right = Some(new);
        Ok(())
    }

    /// Unlinks a half-edge; hash entries may still point at it, so it is
    /// only marked deleted.
    fn el_delete(&mut self, he: usize) -> Result<(), VoronoiError> {
        let l = self.left(he)?;
        let r = self.right(he)?;
        self.half_edges[l].right = Some(r);
        self.half_edges[r].left = Some(l);
        self.half_edges[he].deleted = true;
        Ok(())
    }

    /// Hash entry `b`; entries pointing at deleted half-edges are cleared.
    fn el_get_hash(&mut self, b: i64) -> Option<usize> {
        if b < 0 || b >= self.el_hash.len() as i64 {
            return None;
        }
        let b = b as usize;
        let he = self.el_hash[b]?;
        if !self.half_edges[he].deleted {
            return Some(he);
        }
        self.el_hash[b] = None;
        None
    }

    /// The beach-line half-edge immediately left of `p`.
    fn el_left_bound(&mut self, p: Point) -> Result<usize, VoronoiError> {
        let size = self.el_hash.len();
        let bucket = bucket_index((p.x - self.xmin) / self.deltax * size as f64, size);
        let mut found = self.el_get_hash(bucket as i64);
        if found.is_none() {
            for i in 1..size as i64 {
                found = self.el_get_hash(bucket as i64 - i);
                if found.is_some() {
                    break;
                }
                found = self.el_get_hash(bucket as i64 + i);
                if found.is_some() {
                    break;
                }
            }
        }
        let mut he = found.ok_or(VoronoiError::Inconsistent("empty beach-line hash"))?;

        if he == LEFT_END || (he != RIGHT_END && self.right_of(he, p)?) {
            loop {
                he = self.right(he)?;
                if he == RIGHT_END || !self.right_of(he, p)? {
                    break;
                }
            }
            he = self.left(he)?;
        } else {
            loop {
                he = self.left(he)?;
                if he == LEFT_END || self.right_of(he, p)? {
                    break;
                }
            }
        }

        if bucket > 0 && bucket < size - 1 {
            self.el_hash[bucket] = Some(he);
        }
        Ok(he)
    }

    /// Whether `p` lies right of the half-edge.
    fn right_of(&self, el: usize, p: Point) -> Result<bool, VoronoiError> {
        let e = self.edges[self.edge_of(el)?];
        let side = self.half_edges[el].side;
        let topsite = self.coord(e.reg[1]);
        let right_of_site = p.x > topsite.x;
        if right_of_site && side == LE {
            return Ok(true);
        }
        if !right_of_site && side == RE {
            return Ok(false);
        }

        let mut above;
        if e.a == 1.0 {
            let dxp = p.x - topsite.x;
            let dyp = p.y - topsite.y;
            let mut fast = false;
            if (!right_of_site && e.b < 0.0) || (right_of_site && e.b >= 0.0) {
                above = dyp >= e.b * dxp;
                fast = above;
            } else {
                above = p.x + p.y * e.b > e.c;
                if e.b < 0.0 {
                    above = !above;
                }
                if !above {
                    fast = true;
                }
            }
            if !fast {
                let dxs = topsite.x - self.coord(e.reg[0]).x;
                above =
                    e.b * (dxp * dxp - dyp * dyp) < dxs * dyp * (1.0 + 2.0 * dxp / dxs + e.b * e.b);
                if e.b < 0.0 {
                    above = !above;
                }
            }
        } else {
            let yl = e.c - e.a * p.x;
            let t1 = p.y - yl;
            let t2 = p.x - topsite.x;
            let t3 = yl - topsite.y;
            above = t1 * t1 > t2 * t2 + t3 * t3;
        }
        Ok(if side == LE { above } else { !above })
    }

    /// Where the edges of two half-edges meet, if that point can become a
    /// vertex event.
    fn intersect(&self, el1: usize, el2: usize) -> Option<Point> {
        let (Some(i1), Some(i2)) = (self.half_edges[el1].edge, self.half_edges[el2].edge) else {
            return None;
        };
        let (e1, e2) = (self.edges[i1], self.edges[i2]);
        if e1.reg[1] == e2.reg[1] {
            return None;
        }
        let d = e1.a * e2.b - e1.b * e2.a;
        if -1.0e-10 < d && d < 1.0e-10 {
            return None;
        }
        let xint = (e1.c * e2.b - e2.c * e1.b) / d;
        let yint = (e2.c * e1.a - e1.c * e2.a) / d;

        let (t1, t2) = (self.coord(e1.reg[1]), self.coord(e2.reg[1]));
        let (el, e) = if t1.y < t2.y || (t1.y == t2.y && t1.x < t2.x) {
            (el1, e1)
        } else {
            (el2, e2)
        };
        let right_of_site = xint >= self.coord(e.reg[1]).x;
        let side = self.half_edges[el].side;
        if (right_of_site && side == LE) || (!right_of_site && side == RE) {
            return None;
        }
        Some(Point::new(xint, yint))
    }

    // ---- main loop -----------------------------------------------------

    fn run(&mut self) -> Result<(), VoronoiError> {
        self.bottom_site = self.next_site().ok_or(VoronoiError::NoSites)?;
        let mut new_site = self.next_site();
        let mut min_event = Point::default();
        loop {
            if self.pq_count != 0 {
                min_event = self.pq_min_point()?;
            }
            let site_first = new_site.is_some_and(|s| {
                let c = self.coord(s);
                self.pq_count == 0 || c.y < min_event.y || (c.y == min_event.y && c.x < min_event.x)
            });
            if let (true, Some(s)) = (site_first, new_site) {
                self.site_event(s)?;
                new_site = self.next_site();
            } else if self.pq_count != 0 {
                self.vertex_event()?;
            } else {
                break;
            }
        }

        let mut he = self.right(LEFT_END)?;
        while he != RIGHT_END {
            let e = self.edge_of(he)?;
            self.clip_line(e);
            he = self.right(he)?;
        }
        Ok(())
    }

    fn site_event(&mut self, site: usize) -> Result<(), VoronoiError> {
        let p = self.coord(site);
        let lbnd = self.el_left_bound(p)?;
        let rbnd = self.right(lbnd)?;
        let bot = self.right_reg(lbnd);
        let e = self.bisect(bot, site);

        let bisector = self.create_half_edge(e, LE);
        self.el_insert(lbnd, bisector)?;
        if let Some(v) = self.intersect(lbnd, bisector) {
            self.pq_delete(lbnd)?;
            self.pq_insert(lbnd, v, dist(v, p))?;
        }

        let lbnd = bisector;
        let bisector = self.create_half_edge(e, RE);
        self.el_insert(lbnd, bisector)?;
        if let Some(v) = self.intersect(bisector, rbnd) {
            self.pq_insert(bisector, v, dist(v, p))?;
        }
        Ok(())
    }

    fn vertex_event(&mut self) -> Result<(), VoronoiError> {
        let lbnd = self.pq_extract_min()?;
        let llbnd = self.left(lbnd)?;
        let rbnd = self.right(lbnd)?;
        let rrbnd = self.right(rbnd)?;
        let mut bot = self.left_reg(lbnd);
        let mut top = self.right_reg(rbnd);

        let v = self.pq_vertex(lbnd)?;
        let (l_edge, l_side) = (self.edge_of(lbnd)?, self.half_edges[lbnd].side);
        self.endpoint(l_edge, l_side, v);
        let (r_edge, r_side) = (self.edge_of(rbnd)?, self.half_edges[rbnd].side);
        self.endpoint(r_edge, r_side, v);
        self.el_delete(lbnd)?;
        self.pq_delete(rbnd)?;
        self.el_delete(rbnd)?;

        let mut side = LE;
        if self.coord(bot).y > self.coord(top).y {
            std::mem::swap(&mut bot, &mut top);
            side = RE;
        }
        let e = self.bisect(bot, top);
        let bisector = self.create_half_edge(e, side);
        self.el_insert(llbnd, bisector)?;
        self.endpoint(e, RE - side, v);

        let bot_coord = self.coord(bot);
        if let Some(p) = self.intersect(llbnd, bisector) {
            self.pq_delete(llbnd)?;
            self.pq_insert(llbnd, p, dist(p, bot_coord))?;
        }
        if let Some(p) = self.intersect(bisector, rrbnd) {
            self.pq_insert(bisector, p, dist(p, bot_coord))?;
        }
        Ok(())
    }
}
