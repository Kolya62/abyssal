// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rectangles, triggers and the distance formulas of interaction.
//! Rules: `docs/specs/interaction.md` §3.3 (triggers), §3.4 step 12 (body
//! distance), §4.3 (cursor distance).

use crate::Rect;

/// A rectangle in world px, y up: `top` is the upper edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WRect {
    /// Left edge.
    pub left: f32,
    /// Top edge.
    pub top: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

impl WRect {
    /// A map rect shifted by `origin`.
    pub fn from_rect(r: &Rect, origin: [f32; 2]) -> Self {
        Self {
            left: r.x as f32 + origin[0],
            top: r.y as f32 + origin[1],
            width: r.w as f32,
            height: r.h as f32,
        }
    }

    /// Right edge.
    pub fn right(&self) -> f32 {
        self.left + self.width
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.top - self.height
    }

    /// Centre.
    pub fn center(&self) -> [f32; 2] {
        [self.left + self.width / 2.0, self.top - self.height / 2.0]
    }

    /// Half-open containment: left ≤ x < right, bottom ≤ y < top (§3.4).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.left && p[0] < self.right() && p[1] >= self.bottom() && p[1] < self.top
    }

    /// Strict containment: left < x < right, bottom < y < top (§3.3).
    pub fn contains_strict(&self, p: [f32; 2]) -> bool {
        p[0] > self.left && p[0] < self.right() && p[1] > self.bottom() && p[1] < self.top
    }

    /// The nearest point of the rectangle to `p`.
    pub fn nearest(&self, p: [f32; 2]) -> [f32; 2] {
        [
            p[0].clamp(self.left, self.right().max(self.left)),
            p[1].clamp(self.bottom().min(self.top), self.top),
        ]
    }

    /// Euclidean distance from `p` to the rectangle (0 inside).
    pub fn distance(&self, p: [f32; 2]) -> f32 {
        let n = self.nearest(p);
        (n[0] - p[0]).hypot(n[1] - p[1])
    }
}

/// The integer centre of a map rect (`Rectangle.Center`: truncating
/// division), in local px.
pub fn int_center(r: &Rect) -> [i32; 2] {
    [r.x + r.w / 2, r.y - r.h / 2]
}

/// A trigger transformed into the item's space (§3.3): offset from the
/// rect's top-left by `t.xy × scale`, size `t.wh × scale` or the rect's
/// size for 0, truncated to integers, mirrored inside the rect when the
/// item is flipped.
pub fn transform_trigger(item: &Rect, t: [f32; 4], scale: f32, flipped: [bool; 2]) -> Rect {
    let mut r = Rect {
        x: item.x + (t[0] * scale) as i32,
        y: item.y + (t[1] * scale) as i32,
        w: if t[2] == 0.0 {
            item.w
        } else {
            (t[2] * scale) as i32
        },
        h: if t[3] == 0.0 {
            item.h
        } else {
            (t[3] * scale) as i32
        },
    };
    if flipped[0] {
        let right = item.x + item.w;
        r.x = item.x + (right - (r.x + r.w));
    }
    if flipped[1] {
        let bottom = item.y - item.h;
        r.y = item.y + (bottom - (r.y - r.h));
    }
    r
}

/// Distance from the body segment (`lower`…`upper`, the probe points of
/// §3.4 step 11) to a rectangle (§3.4 step 12): the rect's integer centre
/// clamped per axis into the segment's bounding box; 0 if the rect holds
/// that point (half-open), else the distance to the rect.
pub fn body_distance(rect: &WRect, int_center: [f32; 2], lower: [f32; 2], upper: [f32; 2]) -> f32 {
    let lo = [lower[0].min(upper[0]), lower[1].min(upper[1])];
    let hi = [lower[0].max(upper[0]), lower[1].max(upper[1])];
    let probe = [
        int_center[0].clamp(lo[0], hi[0]),
        int_center[1].clamp(lo[1], hi[1]),
    ];
    if rect.contains(probe) {
        0.0
    } else {
        rect.distance(probe)
    }
}

/// The normalised cursor distance of §4.3 for a cursor inside a rectangle
/// with centre `c` and size `w`×`h`: smaller items win.
pub fn focus_distance(c: [f32; 2], w: f32, h: f32, cursor: [f32; 2]) -> f32 {
    let wx = if w == 0.0 { 1.0 } else { w };
    let hy = if h == 0.0 { 1.0 } else { h };
    let d = (c[0] - cursor[0]).abs() / wx + (c[1] - cursor[1]).abs() / hy;
    // Matches original behaviour: size factor lerp(0.05, 2, (w + h) / 250),
    // not clamped.
    let t = (w + h) / 250.0;
    d * (0.05 + (2.0 - 0.05) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn ladder_trigger_of_the_spec() {
        // §8.1: vanilla ladder rect (x, y, 11, h), trigger (−40, 20, 90, 0)
        // at scale 0.5 → (x − 20, y + 10, 45, h).
        let r = transform_trigger(
            &rect(624, 525, 11, 597),
            [-40.0, 20.0, 90.0, 0.0],
            0.5,
            [false; 2],
        );
        assert_eq!(r, rect(604, 535, 45, 597));
        let w = WRect::from_rect(&r, [0.0; 2]);
        assert!(w.contains_strict([612.0, 100.0]));
        assert!(!w.contains_strict([604.0, 100.0]), "edge is outside");
        assert!(!w.contains_strict([612.0, -62.0]), "bottom edge is outside");
        assert!(w.contains_strict([612.0, -61.0]));
    }

    #[test]
    fn flipped_triggers_mirror_inside_the_rect() {
        let item = rect(0, 100, 100, 50);
        let t = [10.0, -5.0, 20.0, 10.0];
        let r = transform_trigger(&item, t, 1.0, [true, false]);
        // Unflipped x 10…30 → mirrored 70…90.
        assert_eq!((r.x, r.w), (70, 20));
        let r = transform_trigger(&item, t, 1.0, [false, true]);
        // Unflipped y 95…85 → mirrored: top = 100 + (50 − 85) = 65.
        assert_eq!((r.y, r.h), (65, 10));
        // Zero size takes the rect size; scaling truncates.
        let r = transform_trigger(&item, [3.0, 0.0, 0.0, 0.0], 0.5, [false; 2]);
        assert_eq!(r, rect(1, 100, 100, 50));
    }

    #[test]
    fn half_open_rect_and_box_clamp() {
        let r = WRect {
            left: 0.0,
            top: 100.0,
            width: 10.0,
            height: 100.0,
        };
        assert!(r.contains([0.0, 0.0]));
        assert!(!r.contains([10.0, 50.0]));
        assert!(!r.contains([5.0, 100.0]));
        // A body segment beside the rect: 12 px away horizontally.
        let d = body_distance(&r, [5.0, 50.0], [22.0, 0.0], [22.0, 80.0]);
        assert!((d - 12.0).abs() < 1e-4, "{d}");
        // Overlapping vertically and horizontally → 0.
        let d = body_distance(&r, [5.0, 50.0], [5.0, -20.0], [5.0, 60.0]);
        assert_eq!(d, 0.0);
    }

    #[test]
    fn focus_distance_prefers_small_items() {
        let cursor = [5.0, 5.0];
        let small = focus_distance([5.0, 5.0], 10.0, 10.0, [6.0, 5.0]);
        let big = focus_distance([5.0, 5.0], 200.0, 200.0, [25.0, 5.0]);
        assert!(small < big, "{small} {big}");
        assert_eq!(focus_distance([5.0, 5.0], 100.0, 100.0, cursor), 0.0);
        // §16.2: the terminal centre → 0.
        assert_eq!(
            focus_distance([1781.0, 58.0], 192.0, 152.0, [1781.0, 58.0]),
            0.0
        );
    }
}
