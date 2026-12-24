// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Light volumes of shadow-casting lights: the area visible from the light
//! (a visibility polygon) and the mesh drawn for it, a fan with a soft rim.
//!
//! Rules: docs/specs/world-rendering.md §4.4 (polygon, mesh, texture
//! coordinates, shading), §4.7 (occluders); design: docs/adr/0016.
//!
//! The polygon is computed in light-local coordinates in `f64`, so lights far
//! from the origin lose no precision; the mesh is in world space.

use super::{Occluder, WorldLight};

/// Points closer than this on both axes are one point.
const MERGE: f64 = 6.0;
/// Sideways offset of the far ends of the two rays cast toward each
/// candidate point (at twice the square's half size, not at the point).
const RAY_OFFSET: f64 = 6.0;
/// An edge passing this close to a point counts as ending at the point.
const NEAR_EDGE: f64 = 5.0;
/// Crossings this close to an end of an edge do not split it.
const SPLIT_MARGIN: f64 = 2.2;
/// A hit nearer than this fraction of the point's squared distance blocks it.
const BLOCK_RATIO: f64 = 0.8;
/// Tolerance for "on the square" and for parameters at segment ends.
const EPS: f64 = 1e-6;
/// Width of the soft rim: light leaks this far into occluders and fades.
pub(crate) const RIM: f32 = 25.0;
/// Longest mitred rim offset; a longer one is scaled so that its larger
/// component is this long.
pub(crate) const RIM_MITRE_MAX: f32 = 100.0;
/// Extra half size when the texture origin lies near the texture's edge,
/// and how near (as a fraction of the texture, from the centre).
const EDGE_ORIGIN_EXTRA: f32 = 5.0;
const EDGE_ORIGIN: f32 = 0.45;

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn len2(a: P) -> f64 {
    dot(a, a)
}

/// An occluder edge in light-local coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Edge {
    a: P,
    b: P,
}

impl Edge {
    /// Squared distance from `p` to the segment.
    fn dist2(&self, p: P) -> f64 {
        let d = sub(self.b, self.a);
        let l = len2(d);
        let t = if l > 0.0 {
            (dot(sub(p, self.a), d) / l).clamp(0.0, 1.0)
        } else {
            0.0
        };
        len2(sub(p, [self.a[0] + d[0] * t, self.a[1] + d[1] * t]))
    }
}

/// The area a light volume is built in (§4.4): a square around the
/// light's texture, and how far from the light occluders count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Area {
    /// Centre of the square relative to the light.
    centre: P,
    /// Half its size.
    half: f64,
    /// Occluders whose box is farther than this from the light are ignored.
    reach: f64,
}

impl Area {
    /// The area of a light with a centred texture.
    #[cfg(test)]
    fn centred(range: f64) -> Self {
        Self {
            centre: [0.0; 2],
            half: range,
            reach: range,
        }
    }

    /// The area of `light` from its range and its texture's origin and
    /// rotation.
    pub(crate) fn of(light: &WorldLight) -> Self {
        let [u, v] = [light.origin[0] - 0.5, light.origin[1] - 0.5];
        let reach = texture_range(light);
        let extra = if u.abs() >= EDGE_ORIGIN || v.abs() >= EDGE_ORIGIN {
            EDGE_ORIGIN_EXTRA
        } else {
            0.0
        };
        let (s, c) = light.rotation.sin_cos();
        let (x, y) = (u * reach, v * reach);
        // Matches original behaviour: the across part turns the other way
        // (it only matters for a turned texture with an uneven V origin).
        Self {
            centre: [f64::from(-x * c + y * s), f64::from(-x * s + y * c)],
            half: f64::from(reach + extra),
            reach: f64::from(reach),
        }
    }

    /// `p` (light-local) lies in the square.
    fn contains(&self, p: P) -> bool {
        (p[0] - self.centre[0]).abs() <= self.half + 1e-3
            && (p[1] - self.centre[1]).abs() <= self.half + 1e-3
    }
}

/// The square's edges plus the light-facing edges of the occluders whose
/// bounding box reaches the light circle, light-local.
fn collect_edges(light: P, area: &Area, occluders: &[Occluder]) -> Vec<Edge> {
    let h = area.half;
    let [cx, cy] = area.centre;
    let square = [
        [cx - h, cy - h],
        [cx + h, cy - h],
        [cx + h, cy + h],
        [cx - h, cy + h],
    ];
    let mut edges: Vec<Edge> = (0..4)
        .map(|i| Edge {
            a: square[i],
            b: square[(i + 1) % 4],
        })
        .collect();
    for o in occluders {
        let c = o
            .corners
            .map(|c| [f64::from(c[0]) - light[0], f64::from(c[1]) - light[1]]);
        // Invalid hulls are ignored (§11).
        if c.iter().any(|p| !p[0].is_finite() || !p[1].is_finite()) {
            continue;
        }
        let (min, max) = c
            .iter()
            .fold(([f64::MAX; 2], [f64::MIN; 2]), |(mn, mx), p| {
                (
                    [mn[0].min(p[0]), mn[1].min(p[1])],
                    [mx[0].max(p[0]), mx[1].max(p[1])],
                )
            });
        let nearest = [0.0_f64.clamp(min[0], max[0]), 0.0_f64.clamp(min[1], max[1])];
        if len2(nearest) > area.reach * area.reach {
            continue;
        }
        let centre = [
            c.iter().map(|p| p[0]).sum::<f64>() / c.len() as f64,
            c.iter().map(|p| p[1]).sum::<f64>() / c.len() as f64,
        ];
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let mut n = [-(b[1] - a[1]), b[0] - a[0]];
            if dot(n, sub(mid, centre)) < 0.0 {
                n = [-n[0], -n[1]];
            }
            // Faces the light: the light is on the outer side.
            if dot(n, sub([0.0, 0.0], mid)) > 0.0 {
                edges.push(Edge { a, b });
            }
        }
    }
    edges
}

/// Crossing of two segments as parameters along each, if they cross in one
/// point (parallel pairs never do).
fn crossing(e: &Edge, f: &Edge) -> Option<(f64, f64)> {
    let d1 = sub(e.b, e.a);
    let d2 = sub(f.b, f.a);
    let denom = cross(d1, d2);
    if denom.abs() < EPS * (len2(d1) * len2(d2)).sqrt().max(1.0) {
        return None;
    }
    let w = sub(f.a, e.a);
    let t = cross(w, d2) / denom;
    let u = cross(w, d1) / denom;
    ((-EPS..=1.0 + EPS).contains(&t) && (-EPS..=1.0 + EPS).contains(&u)).then_some((t, u))
}

/// The pairs of edges whose boxes meet, the lower index first; no others
/// can cross. Swept from left to right: a light of a large submarine has
/// several hundred edges.
fn meeting_pairs(edges: &[Edge]) -> Vec<(usize, usize)> {
    // Left, right, bottom, top, with room for [`crossing`]'s tolerance.
    let boxes: Vec<[f64; 4]> = edges
        .iter()
        .map(|e| {
            let room = 0.01 + 1e-5 * len2(sub(e.b, e.a)).sqrt();
            [
                e.a[0].min(e.b[0]) - room,
                e.a[0].max(e.b[0]) + room,
                e.a[1].min(e.b[1]) - room,
                e.a[1].max(e.b[1]) + room,
            ]
        })
        .collect();
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_by(|&a, &b| boxes[a][0].total_cmp(&boxes[b][0]));
    let mut out = Vec::new();
    for (k, &i) in order.iter().enumerate() {
        let [_, right, bottom, top] = boxes[i];
        let after = order[k + 1..].iter();
        for &j in after.take_while(|&&j| boxes[j][0] <= right) {
            if boxes[j][2] <= top && boxes[j][3] >= bottom {
                out.push((i.min(j), i.max(j)));
            }
        }
    }
    out
}

/// Splits edges where they cross each other, except near their own ends,
/// then drops pieces with an end outside the square.
fn split_edges(edges: &[Edge], area: &Area) -> Vec<Edge> {
    let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); edges.len()];
    for (i, j) in meeting_pairs(edges) {
        let Some((t, u)) = crossing(&edges[i], &edges[j]) else {
            continue;
        };
        for (k, s) in [(i, t), (j, u)] {
            let e = &edges[k];
            let d = sub(e.b, e.a);
            let l = len2(d).sqrt();
            if s * l > SPLIT_MARGIN && (1.0 - s) * l > SPLIT_MARGIN {
                cuts[k].push(s);
            }
        }
    }
    let mut out = Vec::with_capacity(edges.len() * 2);
    for (e, mut ts) in edges.iter().zip(cuts) {
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < EPS);
        let d = sub(e.b, e.a);
        let at = |t: f64| [e.a[0] + d[0] * t, e.a[1] + d[1] * t];
        let mut start = e.a;
        for t in ts.into_iter().chain(std::iter::once(1.0)) {
            let end = if t >= 1.0 { e.b } else { at(t) };
            if area.contains(start) && area.contains(end) {
                out.push(Edge { a: start, b: end });
            }
            start = end;
        }
    }
    out
}

/// Merges points closer than [`MERGE`] on both axes (the first one stays).
fn merge_points(mut points: Vec<P>) -> Vec<P> {
    // Sorting by x makes the merge a window scan; ties keep input order.
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut kept: Vec<P> = Vec::with_capacity(points.len());
    for p in points {
        let close = kept
            .iter()
            .rev()
            .take_while(|k| p[0] - k[0] < MERGE)
            .any(|k| (p[1] - k[1]).abs() < MERGE);
        if !close {
            kept.push(p);
        }
    }
    kept
}

/// Sorts points clockwise around the light (Y up: decreasing angle).
fn sort_clockwise(points: &mut [P]) {
    let key = |p: &P| (p[1].atan2(p[0]), len2(*p), *p);
    let mut keyed: Vec<(f64, f64, P)> = points.iter().map(key).collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)));
    for (p, k) in points.iter_mut().zip(keyed) {
        *p = k.2;
    }
}

/// Directions the edges are sorted into around the light.
const SECTORS: usize = 64;

/// The edges by the directions they are seen in from the light, so that a ray
/// asks only the few that lie in its own.
struct Fan<'a> {
    edges: &'a [Edge],
    /// Edges by index, in ascending order.
    sectors: Vec<Vec<u32>>,
}

impl<'a> Fan<'a> {
    fn new(edges: &'a [Edge]) -> Self {
        let mut sectors = vec![Vec::new(); SECTORS];
        let all = SECTORS as i64;
        for (i, e) in edges.iter().enumerate() {
            let (a, b) = (Self::direction(e.a), Self::direction(e.b));
            // The short way round from one end to the other.
            let half = SECTORS as f64 / 2.0;
            let way = (b - a + half).rem_euclid(2.0 * half) - half;
            let (from, to) = (a.min(a + way), a.max(a + way));
            // One more on both sides: a ray may miss an end by a hair.
            let (mut first, mut last) = (from.floor() as i64 - 1, to.floor() as i64 + 1);
            // From close by an edge may be seen in every direction.
            if e.dist2([0.0; 2]) < 1.0 || last - first >= all {
                (first, last) = (0, all - 1);
            }
            for s in first..=last {
                sectors[s.rem_euclid(all) as usize].push(i as u32);
            }
        }
        Self { edges, sectors }
    }

    /// The direction of a point, in sectors.
    fn direction(p: P) -> f64 {
        (p[1].atan2(p[0]) / std::f64::consts::TAU + 0.5) * SECTORS as f64
    }

    /// The nearest edge hit by a ray from the light to `r`: edge index, hit
    /// point and its squared distance.
    fn cast(&self, r: P) -> Option<(usize, P, f64)> {
        let sector = (Self::direction(r) as usize).min(SECTORS - 1);
        let mut best: Option<(usize, f64)> = None;
        for &i in &self.sectors[sector] {
            let i = i as usize;
            let e = &self.edges[i];
            let d = sub(e.b, e.a);
            let denom = cross(r, d);
            if denom.abs() < 1e-12 {
                continue;
            }
            let t = cross(e.a, d) / denom;
            let u = cross(e.a, r) / denom;
            if t > EPS
                && t <= 1.0
                && (-EPS..=1.0 + EPS).contains(&u)
                && best.is_none_or(|b| t < b.1)
            {
                best = Some((i, t));
            }
        }
        best.map(|(i, t)| {
            let p = [r[0] * t, r[1] * t];
            (i, p, len2(p))
        })
    }
}

/// Vertices one candidate point contributes (§4.4 ray pair rules); the
/// rays are `reach` long.
fn point_vertices(fan: &Fan<'_>, p: P, reach: f64, out: &mut Vec<P>) {
    let d = len2(p).sqrt();
    if d <= EPS {
        return;
    }
    let dir = [p[0] / d, p[1] / d];
    let end = [dir[0] * reach, dir[1] * reach];
    let side = [-dir[1] * RAY_OFFSET, dir[0] * RAY_OFFSET];
    let (Some(h1), Some(h2)) = (
        fan.cast([end[0] + side[0], end[1] + side[1]]),
        fan.cast([end[0] - side[0], end[1] - side[1]]),
    ) else {
        return;
    };
    let near = |h: &(usize, P, f64)| fan.edges[h.0].dist2(p) < NEAR_EDGE * NEAR_EDGE;
    let (n1, n2) = (near(&h1), near(&h2));
    if n1 && n2 {
        out.push(p);
    } else if h1.0 == h2.0 {
        // Both rays stop on the same edge in front of the point: hidden.
    } else if n1 || n2 {
        // One ray ends at the point's own edge, the other passes it.
        let other = if n1 { h2 } else { h1 };
        if other.2 >= BLOCK_RATIO * len2(p) {
            out.push(p);
        }
        out.push(other.1);
    } else {
        out.push(h1.1);
        out.push(h2.1);
    }
}

/// The part of `area` visible from a light (world, clockwise with Y up),
/// or `None` with fewer than three vertices.
pub(crate) fn visibility_polygon(
    light: [f32; 2],
    area: &Area,
    occluders: &[Occluder],
) -> Option<Vec<[f32; 2]>> {
    let origin = [f64::from(light[0]), f64::from(light[1])];
    if !area.half.is_finite()
        || area.half <= 0.0
        || !area.centre.iter().chain(&origin).all(|v| v.is_finite())
    {
        return None;
    }
    let edges = split_edges(&collect_edges(origin, area, occluders), area);
    let points = merge_points(edges.iter().flat_map(|e| [e.a, e.b]).collect());
    let reach = 2.0 * area.half;
    let fan = Fan::new(&edges);
    let mut vertices = Vec::with_capacity(points.len() * 2);
    for &p in &points {
        point_vertices(&fan, p, reach, &mut vertices);
    }
    let mut vertices = merge_points(vertices);
    if vertices.len() < 3 {
        return None;
    }
    sort_clockwise(&mut vertices);
    Some(
        vertices
            .into_iter()
            .map(|v| [(v[0] + origin[0]) as f32, (v[1] + origin[1]) as f32])
            .collect(),
    )
}

/// Outer rim vertices: each polygon vertex pushed outward by [`RIM`] to
/// where the shifted lines of its two edges meet. `polygon` is clockwise
/// with Y up.
pub(crate) fn rim_vertices(polygon: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = polygon.len();
    // Matches original behaviour: an edge is shifted along its normal
    // scaled to a larger component of 1, so slanted edges move farther.
    let shift = |i: usize| -> Option<[f32; 2]> {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        // Clockwise with Y up: the outside is on the left of each edge.
        let m = [a[1] - b[1], b[0] - a[0]];
        let l = m[0].abs().max(m[1].abs());
        (l > 1e-4).then(|| [m[0] / l * RIM, m[1] / l * RIM])
    };
    (0..n)
        .map(|i| {
            let v = polygon[i];
            let (prev, next) = match (shift((i + n - 1) % n), shift(i)) {
                (Some(a), Some(b)) => (a, b),
                (Some(a), None) | (None, Some(a)) => (a, a),
                (None, None) => return v,
            };
            // The offset o with o·prev = |prev|² and o·next = |next|².
            let det = prev[0] * next[1] - prev[1] * next[0];
            let mut o = if det.abs() > 1e-3 {
                let p2 = prev[0] * prev[0] + prev[1] * prev[1];
                let n2 = next[0] * next[0] + next[1] * next[1];
                [
                    (p2 * next[1] - n2 * prev[1]) / det,
                    (n2 * prev[0] - p2 * next[0]) / det,
                ]
            } else {
                next
            };
            if o[0] * o[0] + o[1] * o[1] > RIM_MITRE_MAX * RIM_MITRE_MAX {
                let l = o[0].abs().max(o[1].abs());
                o = o.map(|c| c / l * RIM_MITRE_MAX);
            }
            [v[0] + o[0], v[1] + o[1]]
        })
        .collect()
}

/// One vertex of a light volume mesh (triangle list).
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub(crate) struct VolumeVertex {
    /// World position.
    pub position: [f32; 2],
    /// Light position (texture coordinates are relative to it).
    pub light: [f32; 2],
    /// Light range.
    pub range: f32,
    /// Vertex colour: 1 in the polygon, 0 on the rim's outer edge.
    pub alpha: f32,
    /// Index into the light buffer (colour, brightness).
    pub index: f32,
    /// Texture rotation (rad, counter-clockwise).
    pub rotation: f32,
    /// Texture origin (0–1, V down).
    pub origin: [f32; 2],
}

/// Appends the mesh of one light volume: a fan from the light to the
/// polygon (opaque) and the rim quads (fading to transparent outward).
pub(crate) fn push_mesh(
    out: &mut Vec<VolumeVertex>,
    light: &WorldLight,
    index: usize,
    polygon: &[[f32; 2]],
) {
    let n = polygon.len();
    if n < 3 {
        return;
    }
    let rim = rim_vertices(polygon);
    let vertex = |position: [f32; 2], alpha: f32| VolumeVertex {
        position,
        light: light.position,
        range: light.range,
        alpha,
        index: index as f32,
        rotation: light.rotation,
        origin: light.origin,
    };
    // Rim triangles that fold over (short edges beside a deep corner) are
    // left out: the original culls them as back faces.
    let faces_front = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) < 0.0
    };
    out.reserve(n * 9);
    for i in 0..n {
        let j = (i + 1) % n;
        out.extend([
            vertex(light.position, 1.0),
            vertex(polygon[i], 1.0),
            vertex(polygon[j], 1.0),
        ]);
        if faces_front(polygon[i], rim[j], polygon[j]) {
            out.extend([
                vertex(polygon[i], 1.0),
                vertex(polygon[j], 1.0),
                vertex(rim[j], 0.0),
            ]);
        }
        if faces_front(polygon[i], rim[i], rim[j]) {
            out.extend([
                vertex(polygon[i], 1.0),
                vertex(rim[j], 0.0),
                vertex(rim[i], 0.0),
            ]);
        }
    }
}

/// The light's texture range: the distance within which occluders count,
/// the range for a centred texture and up to 1.5 × range for one whose
/// origin lies at its edge (`world-rendering.md` §4.1, §4.4). A cone still
/// shines 2 × range ahead, through walls beyond this distance.
pub(crate) fn texture_range(light: &WorldLight) -> f32 {
    let off = (light.origin[0] - 0.5)
        .abs()
        .max((light.origin[1] - 0.5).abs());
    light.range * (1.0 + off)
}

/// Builds the volume of a light against `occluders` (`None` when the
/// polygon has fewer than three vertices).
pub(crate) fn light_polygon(light: &WorldLight, occluders: &[Occluder]) -> Option<Vec<[f32; 2]>> {
    if light.range.is_nan() || light.range < 1.0 {
        return None;
    }
    visibility_polygon(light.position, &Area::of(light), occluders)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Occluder {
        Occluder {
            corners: [[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
        }
    }

    fn has(poly: &[[f32; 2]], p: [f32; 2], tol: f32) -> bool {
        poly.iter()
            .any(|v| (v[0] - p[0]).abs() <= tol && (v[1] - p[1]).abs() <= tol)
    }

    /// Weight a point gets from a triangle list (max over triangles of the
    /// interpolated vertex alpha; 0 outside).
    fn coverage(mesh: &[VolumeVertex], p: [f32; 2]) -> f32 {
        let mut best = 0.0_f32;
        for t in mesh.chunks(3) {
            let (a, b, c) = (t[0].position, t[1].position, t[2].position);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            let w = |u: [f32; 2], v: [f32; 2]| {
                ((v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0])) / area
            };
            let (wa, wb, wc) = (w(b, c), w(c, a), w(a, b));
            if wa >= -1e-5 && wb >= -1e-5 && wc >= -1e-5 {
                best = best.max(wa * t[0].alpha + wb * t[1].alpha + wc * t[2].alpha);
            }
        }
        best
    }

    fn light(position: [f32; 2], range: f32) -> WorldLight {
        WorldLight {
            position,
            range,
            color: [1.0; 4],
            texture: 0,
            cast_shadows: true,
            behind_subs: false,
            anim: super::super::LightAnim::default(),
            origin: WorldLight::CENTRED,
            rotation: 0.0,
        }
    }

    #[test]
    fn no_occluders_give_the_square() {
        let poly = visibility_polygon([10.0, 20.0], &Area::centred(100.0), &[]).expect("polygon");
        assert_eq!(poly.len(), 4, "{poly:?}");
        for c in [
            [-90.0, -80.0],
            [110.0, -80.0],
            [110.0, 120.0],
            [-90.0, 120.0],
        ] {
            assert!(has(&poly, c, 1e-3), "{c:?} in {poly:?}");
        }
        // Clockwise with Y up: the signed area is negative.
        let area: f32 = (0..4)
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % 4]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        assert!(area < 0.0, "{poly:?}");
    }

    /// The nearest hit, asking every edge.
    fn cast_plainly(edges: &[Edge], r: P) -> Option<(usize, P, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (i, e) in edges.iter().enumerate() {
            let d = sub(e.b, e.a);
            let denom = cross(r, d);
            if denom.abs() < 1e-12 {
                continue;
            }
            let (t, u) = (cross(e.a, d) / denom, cross(e.a, r) / denom);
            let on_both = t > EPS && t <= 1.0 && (-EPS..=1.0 + EPS).contains(&u);
            if on_both && best.is_none_or(|b| t < b.1) {
                best = Some((i, t));
            }
        }
        best.map(|(i, t)| (i, [r[0] * t, r[1] * t], len2([r[0] * t, r[1] * t])))
    }

    /// The shortcuts (boxes that meet, directions) give bit for bit what
    /// asking every edge gives.
    #[test]
    fn the_shortcuts_change_nothing() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut hits = 0;
        for round in 0..60 {
            let mut at = |r: f64| (rng.f64() - 0.5) * r;
            let mut boxes = Vec::new();
            for k in 0..=round * 4 {
                let (x, y) = (at(4000.0) as f32, at(3000.0) as f32);
                // Walls, posts, and some that are nearly parallel.
                let (w, h) = match k % 4 {
                    0 => (at(1200.0).abs() as f32 + 5.0, 16.0),
                    1 => (16.0, at(900.0).abs() as f32 + 5.0),
                    _ => (at(90.0).abs() as f32 + 1.0, at(90.0).abs() as f32 + 1.0),
                };
                let lean = if k % 5 == 0 { at(4.0) as f32 } else { 0.0 };
                boxes.push(Occluder {
                    corners: [[x, y], [x + w, y + lean], [x + w, y - h + lean], [x, y - h]],
                });
            }
            let light = [at(3000.0), at(2000.0)];
            let area = Area::centred(400.0 + 60.0 * f64::from(round));
            let edges = collect_edges(light, &area, &boxes);
            let mut plain = Vec::new();
            for i in 0..edges.len() {
                for j in i + 1..edges.len() {
                    if crossing(&edges[i], &edges[j]).is_some() {
                        plain.push((i, j));
                    }
                }
            }
            let mut quick = meeting_pairs(&edges);
            quick.retain(|&(i, j)| crossing(&edges[i], &edges[j]).is_some());
            quick.sort_unstable();
            assert_eq!(quick, plain, "round {round}");
            let edges = split_edges(&edges, &area);
            let fan = Fan::new(&edges);
            let ends = edges.iter().flat_map(|e| [e.a, e.b]);
            let others = (0..200).map(|_| [at(9000.0), at(9000.0)]);
            for p in ends.chain(others).collect::<Vec<_>>() {
                for r in [p, [p[0] * 9.0 + 6.0, p[1] * 9.0], [-p[0], p[1] + 1e-9]] {
                    let (a, b) = (fan.cast(r), cast_plainly(&edges, r));
                    assert_eq!(a, b, "round {round}, ray {r:?}");
                    hits += usize::from(a.is_some());
                }
            }
        }
        assert!(hits > 50_000, "{hits}");
    }

    /// How long the largest shapes take (run in release, `--nocapture`).
    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_large_shape_takes() {
        let mut rng = fastrand::Rng::with_seed(3);
        let boxes: Vec<Occluder> = (0..370)
            .map(|_| {
                let (x, y) = (rng.f32() * 6000.0 - 3000.0, rng.f32() * 2000.0 - 1000.0);
                rect(x, y, x + 40.0 + rng.f32() * 200.0, y + 16.0)
            })
            .collect();
        let started = std::time::Instant::now();
        for _ in 0..50 {
            let shape = visibility_polygon([10.0, 5.0], &Area::centred(3000.0), &boxes);
            assert!(shape.is_some());
        }
        eprintln!("{:.2} ms", started.elapsed().as_secs_f64() * 1000.0 / 50.0);
    }

    #[test]
    fn fewer_than_three_vertices_is_no_volume() {
        // All four square corners merge into one point.
        assert!(visibility_polygon([0.0, 0.0], &Area::centred(2.0), &[]).is_none());
        assert!(light_polygon(&light([0.0, 0.0], 0.5), &[]).is_none());
    }

    #[test]
    fn points_within_six_units_merge() {
        let merged = merge_points(vec![[0.0, 0.0], [5.9, -5.9], [6.0, 0.0], [0.0, 6.5]]);
        assert_eq!(merged, vec![[0.0, 0.0], [0.0, 6.5], [6.0, 0.0]]);
        // Two boxes whose corners are 4 units apart: their corners are one
        // point, which adds itself and at most the hit just behind it.
        let poly = visibility_polygon(
            [0.0, 0.0],
            &Area::centred(500.0),
            &[
                rect(100.0, -50.0, 150.0, 50.0),
                rect(104.0, 54.0, 154.0, 154.0),
            ],
        )
        .expect("polygon");
        let near = poly
            .iter()
            .filter(|v| (v[0] - 102.0).abs() < 6.0 && (v[1] - 52.0).abs() < 6.0)
            .count();
        assert!(near <= 2, "{poly:?}");
    }

    #[test]
    fn a_box_corner_adds_itself_and_the_far_hit() {
        // A box right of the light: its near corners are vertices and the
        // rays passing them reach the square.
        let poly = visibility_polygon(
            [0.0, 0.0],
            &Area::centred(1000.0),
            &[rect(200.0, -50.0, 300.0, 50.0)],
        )
        .expect("polygon");
        assert!(has(&poly, [200.0, 50.0], 0.01), "{poly:?}");
        assert!(has(&poly, [200.0, -50.0], 0.01), "{poly:?}");
        // The shadow boundary through (200, 50) meets the right side of the
        // square at y = 250, plus the ray's 6 units at twice the range: about
        // 3 units here, not 6 units at the corner (30 here).
        assert!(
            poly.iter()
                .any(|v| (v[0] - 1000.0).abs() < 0.01 && v[1] > 250.0 && v[1] < 254.0),
            "{poly:?}"
        );
        // The far corners are hidden behind the box.
        assert!(!has(&poly, [300.0, 50.0], 1.0), "{poly:?}");
        assert!(!has(&poly, [300.0, -50.0], 1.0), "{poly:?}");
        // Behind the box nothing is lit.
        let mut mesh = Vec::new();
        push_mesh(&mut mesh, &light([0.0, 0.0], 1000.0), 0, &poly);
        assert_eq!(coverage(&mesh, [600.0, 0.0]), 0.0);
        assert!(coverage(&mesh, [150.0, 0.0]) > 0.99);
        assert!(coverage(&mesh, [600.0, 400.0]) > 0.99);
    }

    #[test]
    fn hidden_points_add_nothing() {
        // A small box straight behind a wide one: both rays toward its
        // corners stop on the wide box's front edge.
        let poly = visibility_polygon(
            [0.0, 0.0],
            &Area::centred(1000.0),
            &[
                rect(100.0, -200.0, 120.0, 200.0),
                rect(400.0, -20.0, 420.0, 20.0),
            ],
        )
        .expect("polygon");
        assert!(
            poly.iter()
                .all(|v| !(v[0] > 300.0 && v[0] < 500.0 && v[1].abs() < 100.0)),
            "{poly:?}"
        );
    }

    #[test]
    fn concave_corner_where_both_rays_end_near_the_point() {
        // An L made of two boxes seen from inside the corner: the inner
        // corner (both rays end on edges through it) is a vertex.
        let poly = visibility_polygon(
            [0.0, 0.0],
            &Area::centred(1000.0),
            &[
                rect(200.0, -300.0, 240.0, 300.0),
                rect(-300.0, 200.0, 240.0, 240.0),
            ],
        )
        .expect("polygon");
        // Merged with a ray hit next to it (merging keeps one of the two).
        assert!(has(&poly, [200.0, 200.0], 2.0), "{poly:?}");
    }

    #[test]
    fn only_edges_facing_the_light_count() {
        let edges = collect_edges(
            [0.0, 0.0],
            &Area::centred(1000.0),
            &[rect(200.0, -50.0, 300.0, 50.0)],
        );
        // The square (4) plus the box's left side: a light at y = 0 is
        // between the box's top and bottom, which face away from it.
        assert_eq!(edges.len(), 5, "{edges:?}");
        assert_eq!(edges[4].a[0], 200.0);
        assert_eq!(edges[4].b[0], 200.0);
        // Above the box the bottom edge faces the light too.
        let edges = collect_edges(
            [0.0, -200.0],
            &Area::centred(1000.0),
            &[rect(200.0, -50.0, 300.0, 50.0)],
        );
        assert_eq!(edges.len(), 6, "{edges:?}");
        // A box outside the light circle adds nothing; a light inside a box
        // sees no edge of it.
        assert_eq!(
            collect_edges(
                [0.0, 0.0],
                &Area::centred(100.0),
                &[rect(200.0, 0.0, 300.0, 50.0)]
            )
            .len(),
            4
        );
        assert_eq!(
            collect_edges(
                [0.0, 0.0],
                &Area::centred(100.0),
                &[rect(-10.0, -10.0, 10.0, 10.0)]
            )
            .len(),
            4
        );
        // Non-finite corners mark the hull invalid.
        assert_eq!(
            collect_edges(
                [0.0, 0.0],
                &Area::centred(1000.0),
                &[rect(f32::NAN, 0.0, 300.0, 50.0)]
            )
            .len(),
            4
        );
    }

    #[test]
    fn edges_are_split_at_crossings_and_cut_at_the_square() {
        // A tall box sticking out of the square: its facing side (x = 50)
        // is split at the square's top and bottom and the outer pieces are
        // dropped; the square's top and bottom are split there too.
        let edges = split_edges(
            &collect_edges(
                [0.0, 0.0],
                &Area::centred(100.0),
                &[rect(50.0, -150.0, 80.0, 150.0)],
            ),
            &Area::centred(100.0),
        );
        let inside = |p: P| p[0].abs() <= 100.001 && p[1].abs() <= 100.001;
        assert!(
            edges.iter().all(|e| inside(e.a) && inside(e.b)),
            "{edges:?}"
        );
        let side: Vec<_> = edges
            .iter()
            .filter(|e| e.a[0] == 50.0 && e.b[0] == 50.0)
            .collect();
        assert_eq!(side.len(), 1, "{edges:?}");
        let (lo, hi) = (
            side[0].a[1].min(side[0].b[1]),
            side[0].a[1].max(side[0].b[1]),
        );
        assert!(
            (lo + 100.0).abs() < 1e-9 && (hi - 100.0).abs() < 1e-9,
            "{side:?}"
        );
        // Square (4 sides, top and bottom split in two) plus the side: 7.
        assert_eq!(edges.len(), 7, "{edges:?}");
        // Crossings near an end do not split: two boxes meeting at a corner.
        let crossed = split_edges(
            &[
                Edge {
                    a: [0.0, 0.0],
                    b: [100.0, 0.0],
                },
                Edge {
                    a: [1.0, -50.0],
                    b: [1.0, 50.0],
                },
            ],
            &Area::centred(1000.0),
        );
        // The first edge's crossing at x = 1 is within 2.2 of its end, so
        // only the second edge is split.
        assert_eq!(crossed.len(), 3, "{crossed:?}");
    }

    #[test]
    fn rim_is_mitred_and_capped() {
        // Clockwise square of half-size 100: each corner moves 25 along
        // both axes (mitre 25 / cos 45°).
        let square = [
            [-100.0, 100.0],
            [100.0, 100.0],
            [100.0, -100.0],
            [-100.0, -100.0],
        ];
        let rim = rim_vertices(&square);
        for (v, r) in square.iter().zip(&rim) {
            assert!((r[0] - v[0] * 1.25).abs() < 1e-3, "{v:?} {r:?}");
            assert!((r[1] - v[1] * 1.25).abs() < 1e-3, "{v:?} {r:?}");
        }
        // A straight run moves exactly 25 along the normal.
        let run = [
            [0.0, 100.0],
            [100.0, 100.0],
            [200.0, 100.0],
            [100.0, -300.0],
        ];
        let rim = rim_vertices(&run);
        assert!(
            (rim[1][1] - 125.0).abs() < 1e-3 && (rim[1][0] - 100.0).abs() < 1e-3,
            "{rim:?}"
        );
        // A slanted edge moves 25 along the larger axis, 35 in all.
        let diamond = [[0.0, 100.0], [100.0, 0.0], [0.0, -100.0], [-100.0, 0.0]];
        let rim = rim_vertices(&diamond);
        assert!((rim[1][0] - 150.0).abs() < 1e-3, "{rim:?}");
        // A sharp spike is capped at 100 along the larger axis.
        let spike = [[0.0, 0.0], [1000.0, 10.0], [0.0, 20.0], [-50.0, 10.0]];
        let rim = rim_vertices(&spike);
        let d = [(rim[1][0] - 1000.0).abs(), (rim[1][1] - 10.0).abs()];
        assert!((d[0].max(d[1]) - RIM_MITRE_MAX).abs() < 1e-2, "{d:?}");
    }

    #[test]
    fn mesh_fades_over_the_rim() {
        let l = light([0.0, 0.0], 100.0);
        let poly = light_polygon(&l, &[]).expect("polygon");
        let mut mesh = Vec::new();
        push_mesh(&mut mesh, &l, 3, &poly);
        assert_eq!(mesh.len(), poly.len() * 9);
        assert!(mesh.iter().all(|v| v.index == 3.0 && v.range == 100.0));
        assert!((coverage(&mesh, [50.0, 0.0]) - 1.0).abs() < 1e-5);
        assert!((coverage(&mesh, [112.5, 0.0]) - 0.5).abs() < 1e-3);
        assert_eq!(coverage(&mesh, [130.0, 0.0]), 0.0);
    }

    #[test]
    fn a_cone_is_built_around_its_texture() {
        let cone = WorldLight {
            origin: [0.0, 0.5],
            ..light([0.0, 0.0], 800.0)
        };
        // Texture range 1200: the square reaches from 605 behind the light
        // to 1805 ahead, 1205 to each side.
        let poly = light_polygon(&cone, &[]).expect("polygon");
        let (lo, hi) = poly.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
            (lo.min(v[0]), hi.max(v[0]))
        });
        assert!(
            (lo + 605.0).abs() < 0.1 && (hi - 1805.0).abs() < 0.1,
            "{poly:?}"
        );
        // A wall within the texture range stops the light, one beyond it
        // does not, though the cone shines 1600 far.
        let lit = |x: f32| {
            let wall = [rect(x, -2000.0, x + 48.0, 2000.0)];
            let mut mesh = Vec::new();
            let poly = light_polygon(&cone, &wall).expect("polygon");
            push_mesh(&mut mesh, &cone, 0, &poly);
            coverage(&mesh, [x + 100.0, 0.0])
        };
        assert_eq!(lit(1100.0), 0.0);
        assert!(lit(1300.0) > 0.99);
        // Turned a quarter counter-clockwise the square lies above.
        let up = WorldLight {
            rotation: std::f32::consts::FRAC_PI_2,
            ..cone
        };
        let poly = light_polygon(&up, &[]).expect("polygon");
        assert!(poly.iter().any(|v| (v[1] - 1805.0).abs() < 0.1), "{poly:?}");
    }

    /// The old extruded-quad shadows leaked light through a floor when the
    /// light sat nearly level with its long top edge.
    #[test]
    fn a_light_level_with_a_floor_does_not_light_below_it() {
        // A 48-unit floor split into 1024-unit hulls, a wall at each side,
        // and lights 0.5, 2, 10 and 100 units above the floor's top.
        let mut occluders: Vec<Occluder> = (-3..3)
            .map(|k| rect(k as f32 * 1024.0, -48.0, (k + 1) as f32 * 1024.0, 0.0))
            .collect();
        occluders.push(rect(-1500.0, -600.0, -1452.0, 600.0));
        occluders.push(rect(1452.0, -600.0, 1500.0, 600.0));
        for (x, h) in [
            (0.0, 0.5),
            (300.0, 2.0),
            (-700.0, 10.0),
            (1000.0, 100.0),
            (37.0, 0.01),
        ] {
            let l = light([x, h], 2048.0);
            let poly = light_polygon(&l, &occluders).expect("polygon");
            let mut mesh = Vec::new();
            push_mesh(&mut mesh, &l, 0, &poly);
            for sx in (-1440..=1440).step_by(40) {
                for sy in [-48.0 - RIM - 1.0, -120.0, -300.0, -590.0] {
                    let c = coverage(&mesh, [sx as f32, sy]);
                    assert_eq!(c, 0.0, "light at ({x}, {h}) lights ({sx}, {sy})");
                }
            }
            // Inside the walls no polygon vertex lies below the floor's top.
            assert!(
                poly.iter().all(|v| v[1] >= -1e-3 || v[0].abs() >= 1452.0),
                "light at ({x}, {h}): {poly:?}"
            );
            // The room itself is lit.
            assert!(coverage(&mesh, [x + 5.0, h + 200.0]) > 0.99);
        }
    }

    #[test]
    fn closed_door_blocks_and_open_door_passes() {
        // A wall with a doorway, the door filling it when closed.
        let wall = [
            rect(200.0, 100.0, 240.0, 600.0),
            rect(200.0, -600.0, 240.0, -100.0),
        ];
        let door = rect(205.0, -100.0, 235.0, 100.0);
        let l = light([0.0, 0.0], 1000.0);
        let closed: Vec<Occluder> = wall.iter().copied().chain([door]).collect();
        let mut mesh = Vec::new();
        push_mesh(
            &mut mesh,
            &l,
            0,
            &light_polygon(&l, &closed).expect("polygon"),
        );
        assert_eq!(coverage(&mesh, [500.0, 0.0]), 0.0);
        mesh.clear();
        push_mesh(
            &mut mesh,
            &l,
            0,
            &light_polygon(&l, &wall).expect("polygon"),
        );
        assert!(coverage(&mesh, [500.0, 0.0]) > 0.99);
    }
}
