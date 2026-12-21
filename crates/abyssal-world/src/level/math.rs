// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Arithmetic and geometry primitives of level generation, with the exact
//! float semantics the generator depends on.
//!
//! Rules: `docs/specs/level-generation.md` §1, §10.6, §18.6 (and the vector
//! conventions of `docs/specs/level-resources.md` §1).

use std::ops::{Add, Mul, Neg, Sub};

/// A single-precision 2D vector (level space, Y up).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    /// X.
    pub x: f32,
    /// Y.
    pub y: f32,
}

impl Vec2 {
    /// (0, 0).
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// A vector from its components.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// `x² + y²` in float.
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// Correctly rounded float length (the original takes the root in
    /// double and rounds once, which gives the same value).
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }

    /// `Distance(a, b)`.
    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }

    /// `DistanceSquared(a, b)`.
    pub fn distance_squared(self, other: Self) -> f32 {
        (self - other).length_squared()
    }

    /// `Normalize`: multiplied by the float reciprocal of the length (NaN
    /// for a zero vector, like the original).
    pub fn normalize(self) -> Self {
        let inv = 1.0 / self.length();
        self * inv
    }

    /// Vector ÷ scalar: one float reciprocal, then two products.
    pub fn div_scalar(self, s: f32) -> Self {
        self * (1.0 / s)
    }

    /// Dot product in float.
    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// `Lerp(a, b, t)` per component, unclamped.
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
    }

    /// Both components nearly equal (relative test, §1).
    pub fn nearly_equals(self, other: Self) -> bool {
        nearly_equal(self.x, other.x) && nearly_equal(self.y, other.y)
    }

    /// Both components truncated toward zero.
    pub fn trunc(self) -> IPoint {
        IPoint::new(self.x as i32, self.y as i32)
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }
}

impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// A double-precision 2D point (Voronoi sites).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DVec2 {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
}

impl DVec2 {
    /// A point from its components.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// The point rounded to float per component.
    pub fn to_f32(self) -> Vec2 {
        Vec2::new(self.x as f32, self.y as f32)
    }

    /// Squared distance in double.
    pub fn distance_squared(self, o: Self) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        dx * dx + dy * dy
    }

    /// Distance in double.
    pub fn distance(self, o: Self) -> f64 {
        self.distance_squared(o).sqrt()
    }
}

/// An integer point.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct IPoint {
    /// X.
    pub x: i32,
    /// Y.
    pub y: i32,
}

impl IPoint {
    /// A point from its components.
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// As a float vector.
    pub fn to_vec2(self) -> Vec2 {
        Vec2::new(self.x as f32, self.y as f32)
    }

    /// As a double point.
    pub fn to_dvec2(self) -> DVec2 {
        DVec2::new(f64::from(self.x), f64::from(self.y))
    }
}

/// An integer rectangle (X, Y, Width, Height). In level space `y0 = Y` is
/// the lower edge and `y1 = Y + Height` the upper one (§1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    /// X.
    pub x: i32,
    /// Y.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// A rectangle from its fields.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Left edge.
    pub fn x0(&self) -> i32 {
        self.x
    }

    /// Right edge (`X + Width`, wrapping like the original's int fields).
    pub fn x1(&self) -> i32 {
        self.x.wrapping_add(self.w)
    }

    /// Lower edge.
    pub fn y0(&self) -> i32 {
        self.y
    }

    /// Upper edge (`Y + Height`).
    pub fn y1(&self) -> i32 {
        self.y.wrapping_add(self.h)
    }

    /// Centre with integer halving.
    pub fn centre(&self) -> IPoint {
        IPoint::new(self.x + self.w / 2, self.y + self.h / 2)
    }

    /// Half-open containment of an integer point.
    pub fn contains(&self, p: IPoint) -> bool {
        self.x0() <= p.x && p.x < self.x1() && self.y0() <= p.y && p.y < self.y1()
    }

    /// Strict containment of a double point (§1).
    pub fn contains_strict(&self, p: DVec2) -> bool {
        f64::from(self.x0()) < p.x
            && p.x < f64::from(self.x1())
            && f64::from(self.y0()) < p.y
            && p.y < f64::from(self.y1())
    }

    /// Overlap: touching edges do not overlap.
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x0() < o.x1() && o.x0() < self.x1() && self.y0() < o.y1() && o.y0() < self.y1()
    }

    /// Inflated by (a, b) on each side.
    pub fn inflate(&self, a: i32, b: i32) -> Rect {
        Rect::new(self.x - a, self.y - b, self.w + 2 * a, self.h + 2 * b)
    }
}

/// `Lerp(a, b, t)` in float.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `InverseLerp(min, max, v)` (`level-resources.md` §1).
pub fn inverse_lerp(min: f32, max: f32, v: f32) -> f32 {
    if max - min == 0.0 {
        return if v >= max { 1.0 } else { 0.0 };
    }
    clamp((v - min) / (max - min), 0.0, 1.0)
}

/// Clamp with the XNA operand order: the maximum is applied first, then
/// the minimum.
pub fn clamp(v: f32, min: f32, max: f32) -> f32 {
    let v = if v > max { max } else { v };
    if v < min { min } else { v }
}

/// Integer clamp with the same operand order.
pub fn clamp_i(v: i32, min: i32, max: i32) -> i32 {
    let v = if v > max { max } else { v };
    if v < min { min } else { v }
}

/// `NearlyEqual` with ε = 0.0001 (relative unless one side is zero).
pub fn nearly_equal(a: f32, b: f32) -> bool {
    const EPS: f32 = 0.0001;
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < EPS;
    }
    let sum = a.abs() + b.abs();
    if sum < EPS {
        return true;
    }
    diff / sum < EPS
}

/// `Math.Sign` of a float (0 for zero; NaN has no sign in .NET and throws,
/// which never happens with the values passed here, so NaN gives 0).
pub fn sign_f(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// 2D cross product `a.x·b.y − a.y·b.x` in float.
pub fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// Segment intersection test (§10.6); touching counts.
pub fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let den = (b.x - a.x) * (d.y - c.y) - (b.y - a.y) * (d.x - c.x);
    let n1 = (a.y - c.y) * (d.x - c.x) - (a.x - c.x) * (d.y - c.y);
    let n2 = (a.y - c.y) * (b.x - a.x) - (a.x - c.x) * (b.y - a.y);
    if den == 0.0 {
        if n1 == 0.0 && n2 == 0.0 {
            let overlap_x = a.x.min(b.x) <= c.x.max(d.x) && c.x.min(d.x) <= a.x.max(b.x);
            let overlap_y = a.y.min(b.y) <= c.y.max(d.y) && c.y.min(d.y) <= a.y.max(b.y);
            return overlap_x && overlap_y;
        }
        return false;
    }
    let r = n1 / den;
    let s = n2 / den;
    (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&s)
}

/// `GetLineIntersection` (§10.6): the intersection of a1–a2 with b1–b2,
/// as lines or (with `segments`) as segments.
pub fn line_intersection(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2, segments: bool) -> Option<Vec2> {
    let b = a2 - a1;
    let d = b2 - b1;
    let k = b.x * d.y - b.y * d.x;
    if k == 0.0 {
        return None;
    }
    let c = b1 - a1;
    let t = (c.x * d.y - c.y * d.x) / k;
    if segments {
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        let u = (c.x * b.y - c.y * b.x) / k;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
    }
    Some(a1 + b * t)
}

/// Which axis an axis-aligned side lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// A horizontal side `y = line`, from x = q1 to x = q2.
    Horizontal,
    /// A vertical side `x = line`, from y = q1 to y = q2.
    Vertical,
}

/// Intersection of segment a1–a2 with an axis-aligned side (§10.6).
///
/// The crossing coordinate is `a1 + (line − a1)·slope` along the other
/// axis, slope = Δother ÷ Δaxis (the spec says "by slope"; the exact float
/// expression is UNVERIFIED, see the spec's implementation status).
pub fn axis_aligned_intersection(
    a1: Vec2,
    a2: Vec2,
    axis: Axis,
    line: f32,
    q1: f32,
    q2: f32,
) -> Option<Vec2> {
    let (p1, p2, o1, o2) = match axis {
        Axis::Horizontal => (a1.y, a2.y, a1.x, a2.x),
        Axis::Vertical => (a1.x, a2.x, a1.y, a2.y),
    };
    if sign_f(line - p1) == sign_f(line - p2) {
        return None;
    }
    let slope = (o2 - o1) / (p2 - p1);
    let other = o1 + (line - p1) * slope;
    let (lo, hi) = if q1 <= q2 { (q1, q2) } else { (q2, q1) };
    if other < lo || other > hi {
        return None;
    }
    Some(match axis {
        Axis::Horizontal => Vec2::new(other, line),
        Axis::Vertical => Vec2::new(line, other),
    })
}

/// Rectangle intersection in world form (§10.6): sides tested upper,
/// lower, left, right; the first hit wins.
pub fn rect_intersection_world(a1: Vec2, a2: Vec2, r: &Rect) -> Option<Vec2> {
    let (x0, x1, y0, y1) = (r.x0() as f32, r.x1() as f32, r.y0() as f32, r.y1() as f32);
    axis_aligned_intersection(a1, a2, Axis::Horizontal, y1, x0, x1)
        .or_else(|| axis_aligned_intersection(a1, a2, Axis::Horizontal, y0, x0, x1))
        .or_else(|| axis_aligned_intersection(a1, a2, Axis::Vertical, x0, y0, y1))
        .or_else(|| axis_aligned_intersection(a1, a2, Axis::Vertical, x1, y0, y1))
}

/// Squared double distance from `p` to segment a–b (§5.4), with integer
/// points.
pub fn point_segment_distance_squared(p: IPoint, a: IPoint, b: IPoint) -> f64 {
    let (px, py) = (f64::from(p.x), f64::from(p.y));
    let (ax, ay) = (f64::from(a.x), f64::from(a.y));
    let (bx, by) = (f64::from(b.x), f64::from(b.y));
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        let (ex, ey) = (px - ax, py - ay);
        return ex * ex + ey * ey;
    }
    let t = ((px - ax) * dx + (py - ay) * dy) / len2;
    let (cx, cy) = if t < 0.0 {
        (ax, ay)
    } else if t > 1.0 {
        (bx, by)
    } else {
        (ax + t * dx, ay + t * dy)
    };
    let (ex, ey) = (px - cx, py - cy);
    ex * ex + ey * ey
}

/// The clockwise comparison of a and b around c (§18.6).
pub fn compare_cw(a: Vec2, b: Vec2, c: Vec2) -> i32 {
    if a == b {
        return 0;
    }
    let ax = a.x - c.x;
    let bx = b.x - c.x;
    if ax >= 0.0 && bx < 0.0 {
        return 1;
    }
    if ax < 0.0 && bx >= 0.0 {
        return -1;
    }
    if ax == 0.0 && bx == 0.0 {
        return sign_f(a.y - b.y);
    }
    let det = cross(a - c, b - c);
    if det < 0.0 {
        return 1;
    }
    if det > 0.0 {
        return -1;
    }
    sign_f((a - c).length_squared() - (b - c).length_squared())
}

/// The counter-clockwise comparison: the negation of [`compare_cw`].
pub fn compare_ccw(a: Vec2, b: Vec2, c: Vec2) -> i32 {
    -compare_cw(a, b, c)
}

/// Gift wrap (§18.6): the hull starting at the leftmost point.
pub fn gift_wrap(points: &[Vec2]) -> Vec<Vec2> {
    if points.is_empty() {
        return Vec::new();
    }
    let mut start = 0;
    for (i, p) in points.iter().enumerate() {
        if p.x < points[start].x {
            start = i;
        }
    }
    let mut hull = Vec::new();
    let mut current = start;
    // A hull never has more points than the input; the bound stops a
    // degenerate input (NaN) from looping.
    for _ in 0..=points.len() {
        hull.push(points[current]);
        let cur = points[current];
        let mut candidate = 0;
        for (i, p) in points.iter().enumerate().skip(1) {
            if p.nearly_equals(cur) {
                continue;
            }
            let cand = points[candidate];
            if cand == cur || -sign_f(cross(cand - cur, *p - cur)) == -1 {
                candidate = i;
            }
        }
        current = candidate;
        if current == start {
            break;
        }
    }
    hull
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearly_equal_rules() {
        assert!(nearly_equal(0.0, 0.00005));
        assert!(!nearly_equal(0.0, 0.0002));
        // Relative: 10 px apart at 50 000 is "equal".
        assert!(nearly_equal(50_000.0, 50_009.0));
        assert!(!nearly_equal(50_000.0, 50_011.0));
    }

    #[test]
    fn segment_tests_including_touching_and_collinear() {
        let v = Vec2::new;
        assert!(segments_intersect(
            v(0., 0.),
            v(2., 2.),
            v(0., 2.),
            v(2., 0.)
        ));
        // Touching at an end point counts.
        assert!(segments_intersect(
            v(0., 0.),
            v(1., 1.),
            v(1., 1.),
            v(2., 0.)
        ));
        // Parallel, not collinear.
        assert!(!segments_intersect(
            v(0., 0.),
            v(1., 0.),
            v(0., 1.),
            v(1., 1.)
        ));
        // Collinear: overlapping ranges intersect, disjoint ones do not.
        assert!(segments_intersect(
            v(0., 0.),
            v(2., 0.),
            v(1., 0.),
            v(3., 0.)
        ));
        assert!(segments_intersect(
            v(0., 0.),
            v(1., 0.),
            v(1., 0.),
            v(3., 0.)
        ));
        assert!(!segments_intersect(
            v(0., 0.),
            v(1., 0.),
            v(2., 0.),
            v(3., 0.)
        ));
    }

    #[test]
    fn line_and_rectangle_intersections() {
        let v = Vec2::new;
        assert_eq!(
            line_intersection(v(0., 0.), v(2., 0.), v(1., -1.), v(1., 1.), true),
            Some(v(1., 0.))
        );
        assert_eq!(
            line_intersection(v(0., 0.), v(2., 0.), v(3., -1.), v(3., 1.), true),
            None
        );
        assert_eq!(
            line_intersection(v(0., 0.), v(2., 0.), v(3., -1.), v(3., 1.), false),
            Some(v(3., 0.))
        );
        assert_eq!(
            line_intersection(v(0., 0.), v(1., 0.), v(0., 1.), v(1., 1.), false),
            None
        );
        // From below, the upper side is tested first but the segment
        // crosses only the lower one.
        let r = Rect::new(0, 0, 10, 10);
        assert_eq!(
            rect_intersection_world(v(5., -5.), v(5., 5.), &r),
            Some(v(5., 0.))
        );
        assert_eq!(
            rect_intersection_world(v(5., 15.), v(5., 5.), &r),
            Some(v(5., 10.))
        );
        assert_eq!(
            rect_intersection_world(v(-5., 5.), v(5., 5.), &r),
            Some(v(0., 5.))
        );
        // Both ends on the line: no hit.
        assert_eq!(
            axis_aligned_intersection(v(0., 0.), v(5., 0.), Axis::Horizontal, 0.0, 0.0, 10.0),
            None
        );
    }

    #[test]
    fn ccw_order_and_gift_wrap() {
        let c = Vec2::ZERO;
        let v = Vec2::new;
        assert_eq!(compare_cw(v(1., 0.), v(1., 0.), c), 0);
        assert_eq!(compare_cw(v(1., 1.), v(-1., 1.), c), 1);
        assert_eq!(compare_cw(v(-1., 1.), v(1., 1.), c), -1);
        assert_eq!(compare_ccw(v(1., 1.), v(-1., 1.), c), -1);
        // Same x as the centre: by y.
        assert_eq!(compare_cw(v(0., 2.), v(0., 1.), c), 1);
        // Collinear with the centre: by distance.
        assert_eq!(compare_cw(v(2., 2.), v(1., 1.), c), 1);
        let pts = [v(0., 0.), v(2., 0.), v(1., 1.), v(2., 2.), v(0., 2.)];
        let hull = gift_wrap(&pts);
        assert_eq!(hull.len(), 4);
        assert_eq!(hull[0], v(0., 0.));
        assert!(!hull.contains(&v(1., 1.)));
        assert!(gift_wrap(&[]).is_empty());
    }

    #[test]
    fn rect_rules() {
        let r = Rect::new(0, 0, 10, 4);
        assert_eq!(r.centre(), IPoint::new(5, 2));
        assert!(r.contains(IPoint::new(0, 0)));
        assert!(!r.contains(IPoint::new(10, 0)));
        assert!(!r.contains_strict(DVec2::new(0.0, 1.0)));
        assert!(r.overlaps(&Rect::new(9, 3, 5, 5)));
        assert!(!r.overlaps(&Rect::new(10, 0, 5, 5)));
        assert_eq!(r.inflate(-2, 1), Rect::new(2, -1, 6, 6));
        assert_eq!(Rect::new(0, 0, 11, 11).centre(), IPoint::new(5, 5));
        assert_eq!(inverse_lerp(0.0, 0.0, 1.0), 1.0);
        assert_eq!(inverse_lerp(0.0, 10.0, 5.0), 0.5);
    }
}
