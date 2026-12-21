// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level's forces on a submarine body: the outside-the-level-bounds
//! current and the dislodge check (`physics.md` §6.4.1 steps 4 and 8).
//!
//! Rules: `docs/specs/physics.md` §6.4, §6.4.1; constants
//! `docs/specs/level-generation.md` §25.
//!
//! The spec gives these two rules only in summary (no formula for the push
//! strength, no exact "opposite sides" test, no base of the ×100 force).
//! The shapes below follow the summary; the strengths marked
//! `ABYSSAL_APPROXIMATION` are Abyssal's own choice until the spec is made
//! exact (listed in the spec's implementation status).

use abyssal_physics::Vec2;

use crate::sim::level::LevelInfo;

/// Outside-bounds current: no push within this distance past a side
/// (display units, `level-generation.md` §25).
pub const OUTSIDE_MARGIN: f32 = 30_000.0;
/// Past this distance the push grows quadratically (§25).
pub const OUTSIDE_SECOND_MARGIN: f32 = 150_000.0;
/// Past this distance outward velocity is stopped (§25).
pub const OUTSIDE_HARD_LIMIT: f32 = 200_000.0;

// ABYSSAL_APPROXIMATION: acceleration (m/s²) of the linear push at the
// second margin, and the extra acceleration of the quadratic part at the
// hard limit. Not given by the spec.
const LINEAR_PUSH: f32 = 1.0;
const QUADRATIC_PUSH: f32 = 10.0;

/// What the outside-bounds rule does to a sub this update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OutsideBounds {
    /// Force to add to the sub's total force (N, sim units).
    pub force: Vec2,
    /// Velocity to set before the force is applied (`None`: unchanged).
    pub velocity: Option<Vec2>,
}

/// §6.4 "outside the level's horizontal bounds" for a sub at world
/// `position` (display units) with `velocity` (m/s) and `mass` (kg).
/// Inside the horizontal bounds nothing happens.
pub fn outside_bounds(
    level: &LevelInfo,
    position: [f32; 2],
    velocity: Vec2,
    mass: f32,
) -> OutsideBounds {
    let x = position[0];
    let (distance, inward) = if x < 0.0 {
        (-x, 1.0)
    } else if x > level.width {
        (x - level.width, -1.0)
    } else {
        return OutsideBounds::default();
    };
    let mut v = velocity;
    let mut changed = false;
    // Vertical velocity limited toward the level: no further climbing
    // above the top or sinking below the bottom while outside.
    if position[1] > level.height && v.y > 0.0 || position[1] < level.bottom && v.y < 0.0 {
        v.y = 0.0;
        changed = true;
    }
    // Hard limit: outward velocity stops.
    if distance > OUTSIDE_HARD_LIMIT && v.x * inward < 0.0 {
        v.x = 0.0;
        changed = true;
    }
    let mut accel = 0.0;
    if distance > OUTSIDE_MARGIN {
        let linear =
            ((distance - OUTSIDE_MARGIN) / (OUTSIDE_SECOND_MARGIN - OUTSIDE_MARGIN)).min(1.0);
        accel += LINEAR_PUSH * linear;
    }
    if distance > OUTSIDE_SECOND_MARGIN {
        let t = (distance - OUTSIDE_SECOND_MARGIN) / (OUTSIDE_HARD_LIMIT - OUTSIDE_SECOND_MARGIN);
        accel += QUADRATIC_PUSH * t * t;
    }
    OutsideBounds {
        force: Vec2::new(inward * accel * mass, 0.0),
        velocity: changed.then_some(v),
    }
}

/// Dislodge factor of §6.4.1 step 8 (`physics.md` §6.4: "×100 extra
/// force").
pub const DISLODGE_FACTOR: f32 = 100.0;
/// The check runs below this squared speed (m²/s², §6.4.1 step 8).
pub const DISLODGE_SPEED_SQUARED: f32 = 0.01;

/// §6.4.1 step 8: the sub touches the level "on opposite sides" when two
/// of its touching level contacts have normals (pointing from the level
/// toward the sub) that point against each other (negative dot product;
/// ABYSSAL_APPROXIMATION: the spec does not give the test).
pub fn wedged(normals: &[Vec2]) -> bool {
    normals
        .iter()
        .enumerate()
        .any(|(i, a)| normals[i + 1..].iter().any(|b| a.x * b.x + a.y * b.y < 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level() -> LevelInfo {
        LevelInfo {
            width: 100_000.0,
            height: 50_000.0,
            params_height: 50_000.0,
            bottom: -10_000.0,
            initial_depth: None,
        }
    }

    #[test]
    fn no_push_inside_or_within_the_margin() {
        let l = level();
        let v = Vec2::new(3.0, 1.0);
        assert_eq!(
            outside_bounds(&l, [50_000.0, 1000.0], v, 1000.0),
            OutsideBounds::default()
        );
        let o = outside_bounds(&l, [-20_000.0, 1000.0], v, 1000.0);
        assert_eq!(o.force, Vec2::ZERO);
        assert_eq!(o.velocity, None);
    }

    #[test]
    fn push_grows_toward_the_level_and_the_hard_limit_stops_outward_motion() {
        let l = level();
        let m = 1000.0;
        let left = outside_bounds(&l, [-90_000.0, 0.0], Vec2::ZERO, m);
        assert!(left.force.x > 0.0);
        let right = outside_bounds(&l, [l.width + 90_000.0, 0.0], Vec2::ZERO, m);
        assert!((right.force.x + left.force.x).abs() < 1e-3);
        let farther = outside_bounds(&l, [-175_000.0, 0.0], Vec2::ZERO, m);
        let farthest = outside_bounds(&l, [-199_000.0, 0.0], Vec2::ZERO, m);
        assert!(farther.force.x > left.force.x && farthest.force.x > farther.force.x);
        let stop = outside_bounds(&l, [-210_000.0, 0.0], Vec2::new(-5.0, 0.0), m);
        assert_eq!(stop.velocity, Some(Vec2::ZERO));
        let back = outside_bounds(&l, [-210_000.0, 0.0], Vec2::new(5.0, 0.0), m);
        assert_eq!(back.velocity, None);
    }

    #[test]
    fn vertical_motion_away_from_the_level_is_stopped_outside() {
        let l = level();
        let o = outside_bounds(&l, [-1000.0, 60_000.0], Vec2::new(0.0, 2.0), 1.0);
        assert_eq!(o.velocity, Some(Vec2::ZERO));
        let o = outside_bounds(&l, [-1000.0, 60_000.0], Vec2::new(0.0, -2.0), 1.0);
        assert_eq!(o.velocity, None);
    }

    #[test]
    fn wedged_needs_opposite_normals() {
        let up = Vec2::new(0.0, 1.0);
        let down = Vec2::new(0.0, -1.0);
        let side = Vec2::new(1.0, 0.0);
        assert!(!wedged(&[up]));
        assert!(!wedged(&[up, side]));
        assert!(wedged(&[up, side, down]));
    }
}
