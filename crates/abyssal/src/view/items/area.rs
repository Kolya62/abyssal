// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which things are worth drawing: a level has several outposts and wrecks
//! with thousands of items each, and the camera sees a part of one of them.

/// How far the camera may move before things are drawn again (px): several
/// frames are drawn from one tick.
const KEEP: f32 = 400.0;
/// How far something may stick out of its rectangle (px): barrels, plants,
/// contents, decorations.
const STICKS_OUT: f32 = 1500.0;

/// The part of the drawn world that things were drawn for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Left, top, right, bottom; y points up.
    sides: [f32; 4],
}

impl Area {
    /// Around a view (left, top, width, height).
    pub fn around([left, top, w, h]: [f32; 4]) -> Self {
        Self {
            sides: [left - KEEP, top + KEEP, left + w + KEEP, top - h - KEEP],
        }
    }

    /// Everything a view shows was drawn.
    pub fn covers(&self, [left, top, w, h]: [f32; 4]) -> bool {
        let [l, t, r, b] = self.sides;
        left >= l && top <= t && left + w <= r && top - h >= b
    }

    /// A rectangle (left, top, width, height) comes closer than `margin`.
    pub fn is_near(&self, [left, top, w, h]: [f32; 4], margin: f32) -> bool {
        let [l, t, r, b] = self.sides;
        left - margin <= r && left + w + margin >= l && top - h - margin <= t && top + margin >= b
    }

    /// Something of this size (width plus height) around a point could be
    /// seen.
    pub fn meets(&self, at: [f32; 2], size: f32) -> bool {
        let [l, t, r, b] = self.sides;
        let reach = size + STICKS_OUT;
        at[0] + reach >= l && at[0] - reach <= r && at[1] - reach <= t && at[1] + reach >= b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_submarine_is_near_until_it_is_farther_than_the_margin() {
        let area = Area::around([0.0, 0.0, 100.0, 100.0]);
        let sub = |left: f32, top: f32| [left, top, 1000.0, 500.0];
        for (x, y) in [(100.0 + KEEP + 50.0, 0.0), (-1000.0 - KEEP - 50.0, 0.0)] {
            assert!(area.is_near(sub(x, y), 50.0), "{x}");
            assert!(!area.is_near(sub(x, y), 49.0), "{x}");
        }
        assert!(area.is_near(sub(0.0, 500.0 + KEEP + 50.0), 50.0));
        assert!(!area.is_near(sub(0.0, 500.0 + KEEP + 51.0), 50.0));
        assert!(area.is_near(sub(-500.0, 200.0), 0.0), "around it");
    }

    #[test]
    fn what_is_far_away_is_left_out() {
        let view = [-100.0, 100.0, 200.0, 200.0];
        let area = Area::around(view);
        assert!(area.covers(view));
        assert!(area.covers([view[0] + KEEP, view[1], 200.0, 200.0]));
        assert!(!area.covers([view[0] + KEEP + 1.0, view[1], 200.0, 200.0]));
        assert!(!area.covers([view[0], view[1] - KEEP - 1.0, 200.0, 200.0]));
        // Zoomed out: more is seen than was drawn.
        assert!(!area.covers([-600.0, 600.0, 1200.0, 1200.0]));
        let edge = 100.0 + KEEP + STICKS_OUT;
        for at in [[edge, 0.0], [-edge, 0.0], [0.0, edge], [0.0, -edge]] {
            assert!(area.meets(at, 0.0), "{at:?}");
            let past = at.map(|v| v * 1.1);
            assert!(!area.meets(past, 0.0), "{past:?}");
            assert!(area.meets(past, 0.1 * edge), "a large one");
        }
    }
}
