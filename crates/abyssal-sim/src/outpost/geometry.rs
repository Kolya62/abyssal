// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Geometry of outpost layout: bottom-based integer rectangles, the strict
//! intersection test, segment tests and near equality.
//!
//! Rules: `docs/specs/outpost-generation.md` §10.2 step 8, §11.2, §11.5.

use crate::Rect;

/// A rectangle with `x` = left, `y` = bottom (Y up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BRect {
    /// Left.
    pub x: i32,
    /// Bottom.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl BRect {
    /// The default bounds of an empty list (§10.2 step 8).
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        w: 16,
        h: 16,
    };

    /// From an entity rect (top-left, Y up).
    pub fn from_rect(r: &Rect) -> Self {
        Self {
            x: r.x,
            y: r.y - r.h,
            w: r.w,
            h: r.h,
        }
    }

    /// Right edge.
    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    /// Top edge.
    pub fn top(&self) -> i32 {
        self.y + self.h
    }

    /// Union.
    pub fn union(&self, o: &Self) -> Self {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Self {
            x,
            y,
            w: self.right().max(o.right()) - x,
            h: self.top().max(o.top()) - y,
        }
    }

    /// Union of rects; `EMPTY` when there are none.
    pub fn bounds(rects: impl IntoIterator<Item = Self>) -> Self {
        rects
            .into_iter()
            .reduce(|a, b| a.union(&b))
            .unwrap_or(Self::EMPTY)
    }

    /// Moved by a position truncated toward zero per axis (§11.2).
    pub fn moved(&self, pos: [f32; 2]) -> Self {
        Self {
            x: self.x + pos[0] as i32,
            y: self.y + pos[1] as i32,
            ..*self
        }
    }

    /// Shrunk by `d` on every side.
    pub fn shrunk(&self, d: i32) -> Self {
        Self {
            x: self.x + d,
            y: self.y + d,
            w: self.w - 2 * d,
            h: self.h - 2 * d,
        }
    }

    /// Strict open-interval intersection (touching edges do not count).
    pub fn intersects(&self, o: &Self) -> bool {
        o.x < self.right() && self.x < o.right() && o.y < self.top() && self.y < o.top()
    }
}

/// Integer sign of a float (0 for 0).
fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// Does segment `a`–`b` cross one of the four edges of `r` (§11.2 edge
/// test)? The end points must lie on different sides of the edge line by
/// sign; the crossing point must be within the edge (inclusive).
pub fn crosses_edges(a: [f32; 2], b: [f32; 2], r: &BRect) -> bool {
    let (l, rr, bot, top) = (r.x as f32, r.right() as f32, r.y as f32, r.top() as f32);
    let vertical = |x: f32| {
        let (sa, sb) = (sign(a[0] - x), sign(b[0] - x));
        if sa == sb {
            return false;
        }
        let y = a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0]);
        y >= bot && y <= top
    };
    let horizontal = |y: f32| {
        let (sa, sb) = (sign(a[1] - y), sign(b[1] - y));
        if sa == sb {
            return false;
        }
        let x = a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
        x >= l && x <= rr
    };
    vertical(l) || vertical(rr) || horizontal(bot) || horizontal(top)
}

/// Strictly inside `r`.
pub fn strictly_inside(p: [f32; 2], r: &BRect) -> bool {
    p[0] > r.x as f32 && p[0] < r.right() as f32 && p[1] > r.y as f32 && p[1] < r.top() as f32
}

/// Near equality of floats (§11.5).
pub fn nearly_equal(a: f32, b: f32) -> bool {
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    let (aa, ab) = (a.abs(), b.abs());
    if a == 0.0 || b == 0.0 {
        return diff < 1e-4;
    }
    let sum = aa + ab;
    if sum < 1e-4 {
        return true;
    }
    diff / sum < 1e-4
}

/// Near equality of vectors.
pub fn nearly_equal2(a: [f32; 2], b: [f32; 2]) -> bool {
    nearly_equal(a[0], b[0]) && nearly_equal(a[1], b[1])
}

/// Standard segment intersection with parameters in [0, 1]; parallel
/// segments intersect only when collinear and their boxes overlap
/// (inclusive).
pub fn segments_intersect(a1: [f32; 2], a2: [f32; 2], b1: [f32; 2], b2: [f32; 2]) -> bool {
    let d1 = [a2[0] - a1[0], a2[1] - a1[1]];
    let d2 = [b2[0] - b1[0], b2[1] - b1[1]];
    let denom = d1[0] * d2[1] - d1[1] * d2[0];
    let w = [b1[0] - a1[0], b1[1] - a1[1]];
    if denom == 0.0 {
        let collinear = w[0] * d1[1] - w[1] * d1[0] == 0.0;
        if !collinear {
            return false;
        }
        let overlap =
            |i: usize| a1[i].min(a2[i]) <= b1[i].max(b2[i]) && b1[i].min(b2[i]) <= a1[i].max(a2[i]);
        return overlap(0) && overlap(1);
    }
    let t = (w[0] * d2[1] - w[1] * d2[0]) / denom;
    let u = (w[0] * d1[1] - w[1] * d1[0]) / denom;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects() {
        let a = BRect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let b = BRect { x: 10, ..a };
        assert!(!a.intersects(&b), "touching does not count");
        assert!(a.intersects(&BRect { x: 9, ..a }));
        assert_eq!(a.moved([-1.9, 2.9]), BRect { x: -1, y: 2, ..a });
        assert_eq!(BRect::bounds([]), BRect::EMPTY);
        assert_eq!(
            a.union(&BRect {
                x: -5,
                y: 5,
                w: 2,
                h: 20
            }),
            BRect {
                x: -5,
                y: 0,
                w: 15,
                h: 25
            }
        );
        let r = Rect {
            x: 0,
            y: 10,
            w: 4,
            h: 6,
        };
        assert_eq!(
            BRect::from_rect(&r),
            BRect {
                x: 0,
                y: 4,
                w: 4,
                h: 6
            }
        );
    }

    #[test]
    fn segments() {
        let r = BRect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        // Through the box.
        assert!(crosses_edges([-5.0, 5.0], [15.0, 5.0], &r));
        // End exactly on the left edge: signs differ (−1 vs 0).
        assert!(crosses_edges([-5.0, 5.0], [0.0, 5.0], &r));
        // Both ends on the edge line: equal signs (0, 0), no crossing.
        assert!(!crosses_edges([0.0, 20.0], [0.0, 30.0], &r));
        assert!(!crosses_edges([20.0, 5.0], [30.0, 5.0], &r));
        assert!(strictly_inside([5.0, 5.0], &r) && !strictly_inside([0.0, 5.0], &r));
        assert!(segments_intersect(
            [0.0, 0.0],
            [2.0, 2.0],
            [0.0, 2.0],
            [2.0, 0.0]
        ));
        assert!(segments_intersect(
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 0.0],
            [3.0, 0.0]
        ));
        assert!(!segments_intersect(
            [0.0, 0.0],
            [2.0, 0.0],
            [0.0, 1.0],
            [2.0, 1.0]
        ));
        assert!(nearly_equal(1.0, 1.00001) && !nearly_equal(0.0, 0.001));
    }
}
