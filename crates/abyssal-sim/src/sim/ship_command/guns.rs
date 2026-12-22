// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a turret can reach (`ship-command.md` §5 "Arc of a turret for an
//! area").

use std::f32::consts::{PI, TAU};

use crate::sim::weapons::turret::Gun;

/// Length of the line of a turret that cannot turn (px).
const FIXED_LINE: f32 = 10_000.0;

/// The clockwise angle from `from` to `to`, within half a turn of `mid`.
fn angle(from: [f32; 2], to: [f32; 2], mid: f32) -> f32 {
    let mut a = -(to[1] - from[1]).atan2(to[0] - from[0]);
    if !a.is_finite() || !mid.is_finite() {
        return f32::NAN;
    }
    while a - mid > PI {
        a -= TAU;
    }
    while a - mid < -PI {
        a += TAU;
    }
    a
}

/// A point lies in the arc of a turret at `at`.
pub(super) fn reaches_point(gun: &Gun, at: [f32; 2], target: [f32; 2]) -> bool {
    let a = angle(at, target, (gun.limits[0] + gun.limits[1]) / 2.0);
    a >= gun.limits[0] && a <= gun.limits[1]
}

/// Some part of an area (centre, size) lies in the arc.
pub(super) fn reaches_area(gun: &Gun, centre: [f32; 2], size: [f32; 2]) -> bool {
    if gun.fixed {
        // Matches original behaviour: the area is taken half its size too
        // far to the left and down.
        let low = [centre[0] - size[0], centre[1] - size[1]];
        return line_meets(gun.muzzle, gun.direction, low, centre);
    }
    let mid = (gun.limits[0] + gun.limits[1]) / 2.0;
    let [w, h] = [size[0] / 2.0, size[1] / 2.0];
    let corners = [[-w, -h], [-w, h], [w, h], [w, -h]]
        .map(|c| angle(gun.muzzle, [centre[0] + c[0], centre[1] + c[1]], mid));
    let min = corners.iter().copied().fold(f32::INFINITY, f32::min);
    let max = corners.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    max >= gun.limits[0] && min <= gun.limits[1]
}

fn line_meets(from: [f32; 2], direction: [f32; 2], low: [f32; 2], high: [f32; 2]) -> bool {
    let (mut enter, mut leave) = (0.0f32, FIXED_LINE);
    for k in 0..2 {
        if direction[k].abs() < 1e-6 {
            if from[k] < low[k] || from[k] > high[k] {
                return false;
            }
            continue;
        }
        let a = (low[k] - from[k]) / direction[k];
        let b = (high[k] - from[k]) / direction[k];
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    enter <= leave
}

/// How much a turret counts (§5 step 1).
pub(super) fn weight(gun: &Gun) -> f32 {
    [gun.powered, gun.loaded, gun.operated]
        .into_iter()
        .filter(|ok| !ok)
        .fold(10.0, |w, _| w * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gun(limits: [f32; 2], fixed: bool) -> Gun {
        Gun {
            limits,
            fixed,
            muzzle: [0.0; 2],
            direction: [0.0, -1.0],
            range: 1000.0,
            powered: true,
            loaded: true,
            operated: false,
        }
    }

    #[test]
    fn arcs_of_points_and_areas() {
        // Clockwise: −π … 0 is the half above.
        let up = gun([-PI, 0.0], false);
        assert!(reaches_point(&up, [0.0; 2], [10.0, 500.0]));
        assert!(!reaches_point(&up, [0.0; 2], [10.0, -500.0]));
        assert!(
            reaches_area(&up, [900.0, -50.0], [200.0, 200.0]),
            "a corner"
        );
        assert!(!reaches_area(&up, [900.0, -500.0], [200.0, 200.0]));
        // Straight down, with the quirk of the shifted area.
        let tube = gun([1.0, 1.0], true);
        assert!(reaches_area(&tube, [50.0, -500.0], [200.0, 100.0]));
        assert!(!reaches_area(&tube, [-50.0, -500.0], [200.0, 100.0]));
    }

    #[test]
    fn idle_guns_count_less() {
        let mut g = gun([0.0, 1.0], false);
        assert_eq!(weight(&g), 5.0);
        g.loaded = false;
        assert_eq!(weight(&g), 2.5);
    }
}
