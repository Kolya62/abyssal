// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// This file is a modified Rust port of the element types of the public C#
// Voronoi code by Burhan Joukhadar (CodeProject tip 797123, "Fast Voronoi
// Diagram in C#", file VoronoiElements.cs). See THIRD_PARTY_NOTICES.md. The
// notices of that file are reproduced below, unchanged:
//
//      Copyright 2011 James Humphreys. All rights reserved.
//
//    Redistribution and use in source and binary forms, with or without modification, are
//    permitted provided that the following conditions are met:
//
//       1. Redistributions of source code must retain the above copyright notice, this list of
//          conditions and the following disclaimer.
//
//       2. Redistributions in binary form must reproduce the above copyright notice, this list
//          of conditions and the following disclaimer in the documentation and/or other materials
//          provided with the distribution.
//
//    THIS SOFTWARE IS PROVIDED BY James Humphreys ``AS IS'' AND ANY EXPRESS OR IMPLIED
//    WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND
//    FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL <COPYRIGHT HOLDER> OR
//    CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
//    CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//    SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
//    ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
//    NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
//    ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
//
//    The views and conclusions contained in the software and documentation are those of the
//    authors and should not be interpreted as representing official policies, either expressed
//    or implied, of James Humphreys.
//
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

//! Value types of the sweep-line solver: points, the emitted graph edges and
//! the solver's internal site, edge and half-edge records.
//!
//! Records refer to each other by index into the solver's arenas instead of
//! by reference; identity comparisons of the upstream code (same site, same
//! half-edge) become index comparisons.

/// A point with double coordinates (a site or a Voronoi vertex).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// X coordinate.
    pub x: f64,
    /// Y coordinate.
    pub y: f64,
}

impl Point {
    /// A point at (`x`, `y`).
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// One Voronoi edge, clipped to the bounding box, as the solver emits it.
///
/// The end points stay in double precision; any rounding a caller needs
/// (the original game stores them as single floats) is the caller's job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphEdge {
    /// First end point.
    pub p1: Point,
    /// Second end point.
    pub p2: Point,
    /// Index (in the caller's input order) of the edge's first site (see
    /// [`super::Voronoi::generate`] for which one that is).
    pub site1: usize,
    /// Index (in the caller's input order) of the edge's second site.
    pub site2: usize,
}

/// Side of a half-edge: the left (0) or right (1) half of its edge. Also
/// indexes an edge's end points.
pub(super) const LE: usize = 0;
/// See [`LE`].
pub(super) const RE: usize = 1;

/// An input site after sorting, with its index in the caller's input.
#[derive(Debug, Clone, Copy)]
pub(super) struct Site {
    pub coord: Point,
    pub input_index: usize,
}

/// A bisector line `a·x + b·y = c` between two sites (`reg`, indices into
/// the sorted sites) with its end points, once known (`ep`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Edge {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub ep: [Option<Point>; 2],
    pub reg: [usize; 2],
}

/// A beach-line entry: one side of an edge, linked to its neighbours, and,
/// while it has a pending vertex event, a member of the event queue.
#[derive(Debug, Clone, Copy)]
pub(super) struct HalfEdge {
    pub left: Option<usize>,
    pub right: Option<usize>,
    /// `None` for the two sentinels at the ends of the beach line.
    pub edge: Option<usize>,
    pub deleted: bool,
    /// [`LE`] or [`RE`].
    pub side: usize,
    /// The pending vertex event's point.
    pub vertex: Option<Point>,
    /// The pending event's priority (vertex y plus its distance to a site).
    pub ystar: f64,
    pub pq_next: Option<usize>,
}

impl HalfEdge {
    pub(super) const fn new(edge: Option<usize>, side: usize) -> Self {
        Self {
            left: None,
            right: None,
            edge,
            deleted: false,
            side,
            vertex: None,
            ystar: 0.0,
            pq_next: None,
        }
    }
}

/// Site order: by y, then by x, as −1, 0 or 1 (0 also for NaN coordinates,
/// since every comparison with NaN is false).
pub(super) fn compare_sites_yx(p1: &Site, p2: &Site) -> i32 {
    let (s1, s2) = (p1.coord, p2.coord);
    if s1.y < s2.y {
        return -1;
    }
    if s1.y > s2.y {
        return 1;
    }
    if s1.x < s2.x {
        return -1;
    }
    if s1.x > s2.x {
        return 1;
    }
    0
}
