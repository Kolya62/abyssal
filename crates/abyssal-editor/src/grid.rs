// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The grid of 16 by 16 units on which submarines are built.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §1.1.

/// The width and the height of a cell.
pub const GRID: f32 = 16.0;

/// The upper left corner of the cell a point is in (Y goes up).
#[must_use]
pub fn floor([x, y]: [f32; 2]) -> [f32; 2] {
    [(x / GRID).floor() * GRID, (y / GRID).ceil() * GRID]
}

/// The nearest corner of a cell; a point in the middle goes to the even one.
#[must_use]
pub fn round([x, y]: [f32; 2]) -> [f32; 2] {
    let near = |v: f32| (v / GRID).round_ties_even() * GRID;
    [near(x), near(y)]
}

/// The corner of a cell towards the origin: for distances.
#[must_use]
pub fn truncate([x, y]: [f32; 2]) -> [f32; 2] {
    let less = |v: f32| (v / GRID).trunc() * GRID;
    [less(x), less(y)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_of_cells() {
        assert_eq!(floor([17.0, 17.0]), [16.0, 32.0]);
        assert_eq!(floor([-1.0, -1.0]), [-16.0, 0.0]);
        assert_eq!(floor([32.0, 32.0]), [32.0, 32.0]);
        // Halves go to the even multiple.
        assert_eq!(round([8.0, 24.0]), [0.0, 32.0]);
        assert_eq!(round([-8.0, -24.0]), [0.0, -32.0]);
        assert_eq!(round([8.1, 23.9]), [16.0, 16.0]);
        assert_eq!(truncate([31.0, -31.0]), [16.0, -16.0]);
        assert_eq!(truncate([15.9, -15.9]), [0.0, 0.0]);
    }
}
