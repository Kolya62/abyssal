// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list on the left of the upgrade window: the entry at its top is the
//! chosen one; the wheel and clicks bring another there, the others fade
//! towards the bottom.
//!
//! Rules: `docs/specs/campaign-ui/README.md` S7.

// Matches original behaviour: S7.
/// Space between two entries.
pub const GAP: i32 = 8;
const SHARE: f32 = 0.1;
const SPEED: [f32; 2] = [5.0, 100.0];

/// Where the list stands.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wheel {
    /// The chosen entry.
    pub chosen: usize,
    scroll: f32,
}

impl Wheel {
    /// Another entry comes to the top.
    pub fn choose(&mut self, entry: usize) {
        self.chosen = entry;
    }

    /// One update: moves towards the chosen entry; `step` is the height of
    /// an entry with its gap.
    pub fn advance(&mut self, step: i32) {
        let d = (self.chosen as i32 * step) as f32 - self.scroll;
        let speed = (d.abs() * SHARE).clamp(SPEED[0], SPEED[1]);
        self.scroll += if d.abs() < speed {
            d
        } else {
            speed.copysign(d)
        };
    }

    /// Stands at the chosen entry at once.
    pub fn settle(&mut self, step: i32) {
        self.scroll = (self.chosen as i32 * step) as f32;
    }

    /// The top of an entry relative to the list's.
    pub fn top(&self, entry: usize, step: i32) -> i32 {
        entry as i32 * step - self.scroll as i32
    }
}

/// How much of an entry's colour is left: 1 at the top of the list, 0
/// before it leaves it. `top` is the entry's place, `list` the list's top
/// and height, all on the screen.
pub fn strength(top: i32, height: i32, list: [i32; 2]) -> f32 {
    let h = height.max(1) as f32;
    let centre = (list[0] + list[1] / 2) as f32;
    let faded = if top < list[0] {
        (list[0] - top) as f32 / h
    } else if top as f32 > centre {
        // Matches original behaviour: divided by a place on the screen.
        (top as f32 - centre) / (centre - h).max(1.0)
    } else {
        0.0
    };
    1.0 - faded.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_glides_to_the_chosen_entry() {
        let mut w = Wheel::default();
        w.choose(4);
        w.advance(100);
        assert_eq!(w.top(0, 100), -40, "a tenth of the way");
        let mut n = 0;
        while w.top(4, 100) != 0 && n < 200 {
            w.advance(100);
            n += 1;
        }
        assert!(n < 60, "{n}");
        w.choose(0);
        w.settle(100);
        assert_eq!(w.top(1, 100), 100);
    }

    #[test]
    fn entries_fade_above_and_below() {
        let list = [200, 400];
        assert_eq!(strength(200, 80, list), 1.0);
        assert_eq!(strength(400, 80, list), 1.0);
        assert_eq!(strength(160, 80, list), 0.5);
        assert_eq!(strength(100, 80, list), 0.0);
        // The middle is at 400: 80 below it a quarter is gone.
        assert_eq!(strength(480, 80, list), 0.75);
    }
}
