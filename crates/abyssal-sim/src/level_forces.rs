// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The level's forces on a submarine body: the outside-the-level-bounds
//! current and the dislodge check (`physics.md` §6.4.1 steps 4 and 8).
//!
//! Rules: `docs/specs/physics.md` §6.8.2 (outside-bounds current), §6.8.3
//! (dislodge check); constants `docs/specs/level-generation.md` §25.

use abyssal_physics::Vec2;

use crate::outpost::dock::Borders;
use crate::sim::level::LevelInfo;

// Matches original behaviour: the outside-bounds current starts this far
// past a side edge, grows quadratically past the second margin and stops
// outward motion past the hard limit, the last two measured from the first
// margin (display units, `level-generation.md` §25, physics.md §6.8.2).
/// Distance past a side edge where the push starts (display units).
pub const OUTSIDE_MARGIN: f32 = 30_000.0;
/// Distance past [`OUTSIDE_MARGIN`] where the quadratic term starts.
pub const OUTSIDE_SECOND_MARGIN: f32 = 150_000.0;
/// Distance past [`OUTSIDE_MARGIN`] where outward velocity is stopped.
pub const OUTSIDE_HARD_LIMIT: f32 = 200_000.0;
// Matches original behaviour: F = 0.5 × d newtons, the quadratic term
// ((d − 150 000) × 0.01)², the vertical drive-back (distance) × 0.01 m/s.
const FORCE_PER_PX: f32 = 0.5;
const QUADRATIC_SCALE: f32 = 0.01;
const VERTICAL_RETURN: f32 = 0.01;
// Matches original behaviour: camera shake min(F × 0.0001, 5) (camera.md §11).
const SHAKE_FACTOR: f32 = 0.0001;
const SHAKE_MAX: f32 = 5.0;

/// What the outside-bounds rule does to a sub this update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OutsideBounds {
    /// Force to add to the sub's total force (N, sim units).
    pub force: Vec2,
    /// Velocity to write to the body before the force (`None`: unchanged).
    pub velocity: Option<Vec2>,
}

impl OutsideBounds {
    /// The crew's camera shake of this push (`camera.md` §11): min(F ×
    /// 0.0001, 5), 0 without a push.
    pub fn shake(&self) -> f32 {
        (self.force.x.abs() * SHAKE_FACTOR).min(SHAKE_MAX)
    }
}

/// §6.8.2 for a sub at world `position` (display units; the body position
/// × 100) with own `borders` (sub-local, y = top) and `velocity` (m/s).
/// Inside 0 ≤ x ≤ width nothing happens. The force does not depend on the
/// mass.
pub fn outside_bounds(
    level: &LevelInfo,
    borders: Borders,
    position: [f32; 2],
    velocity: Vec2,
) -> OutsideBounds {
    let x = position[0];
    let width = level.width;
    if !(x < 0.0 || x > width) {
        return OutsideBounds::default();
    }
    let mut v = velocity;
    let mut written = false;
    // Step 1: the world borders' top and bottom against the level height
    // and bottom (int arithmetic, the position truncated toward zero).
    let top = borders.y.saturating_add(position[1] as i32);
    let bottom = top.saturating_sub(borders.h);
    let (height, floor) = (level.height as i32, level.bottom as i32);
    if top > height {
        v.y = v.y.min(height.saturating_sub(top) as f32 * VERTICAL_RETURN);
        written = true;
    } else if bottom < floor {
        v.y =
            v.y.max(floor.saturating_sub(bottom) as f32 * VERTICAL_RETURN);
        written = true;
    }
    // Step 2: distance past the margin.
    let mut d = if x < -OUTSIDE_MARGIN {
        (x + OUTSIDE_MARGIN).abs()
    } else {
        x - (width + OUTSIDE_MARGIN)
    };
    if d <= 0.0 {
        return OutsideBounds {
            force: Vec2::ZERO,
            velocity: written.then_some(v),
        };
    }
    // Step 3: hard limit on the unmodified distance.
    if d > OUTSIDE_HARD_LIMIT {
        v.x = if x < 0.0 { v.x.max(0.0) } else { v.x.min(0.0) };
        written = true;
    }
    // Step 4: the product in f32, the square in double (exact) rounded to
    // f32, then an f32 add.
    if d > OUTSIDE_SECOND_MARGIN {
        let q = f64::from((d - OUTSIDE_SECOND_MARGIN) * QUADRATIC_SCALE);
        d += (q * q) as f32;
    }
    // Step 5.
    let f = FORCE_PER_PX * d;
    OutsideBounds {
        force: Vec2::new(if x < 0.0 { f } else { -f }, 0.0),
        velocity: written.then_some(v),
    }
}

/// Dislodge factor of §6.8.3 (×100 the total force).
pub const DISLODGE_FACTOR: f32 = 100.0;
/// The check runs below this squared speed (m²/s², §6.8.3 step 1).
pub const DISLODGE_SPEED_SQUARED: f32 = 0.01;

/// §6.8.3 step 3: some pair of the sub's touching level contacts has raw
/// (fixture A → fixture B) normals with a negative dot product.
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

    /// The §6.8.2 vertical example's borders (X −1500, top 600, 3000 ×
    /// 1200).
    fn borders() -> Borders {
        Borders {
            x: -1500,
            y: 600,
            w: 3000,
            h: 1200,
        }
    }

    fn at(x: f32, v: Vec2) -> OutsideBounds {
        outside_bounds(&level(), borders(), [x, 1000.0], v)
    }

    /// §6.8.2 table (W = 100 000).
    #[test]
    fn force_table() {
        let none = at(-20_000.0, Vec2::ZERO);
        assert_eq!(none, OutsideBounds::default());
        let cases = [
            (-90_000.0, 30_000.0, 3.0),
            (-180_000.0, 75_000.0, 5.0),
            (-205_000.0, 118_750.0, 5.0),
            (-230_000.0, 225_000.0, 5.0),
            (-240_000.0, 285_000.0, 5.0),
            (190_000.0, -30_000.0, 3.0),
        ];
        for (x, f, shake) in cases {
            let o = at(x, Vec2::ZERO);
            assert_eq!(o.force, Vec2::new(f, 0.0), "x {x}");
            assert_eq!(o.shake(), shake, "x {x}");
        }
        // At −90 000 a mass-independent force: a = F / M = 0.3 m/s² for
        // 100 000 kg.
        assert_eq!(at(-90_000.0, Vec2::ZERO).force.x / 100_000.0, 0.3);
    }

    #[test]
    fn nothing_inside_or_at_the_margin() {
        assert_eq!(at(0.0, Vec2::new(1.0, 1.0)), OutsideBounds::default());
        assert_eq!(at(100_000.0, Vec2::new(1.0, 1.0)), OutsideBounds::default());
        assert_eq!(at(-30_000.0, Vec2::new(1.0, 1.0)), OutsideBounds::default());
        assert_eq!(at(130_000.0, Vec2::new(1.0, 1.0)), OutsideBounds::default());
    }

    /// d > 200 000 stops outward motion only; the force still applies.
    #[test]
    fn hard_limit_writes_the_velocity() {
        let o = at(-240_000.0, Vec2::new(-5.0, 2.0));
        assert_eq!(o.velocity, Some(Vec2::new(0.0, 2.0)));
        assert_eq!(o.force.x, 285_000.0);
        let o = at(-240_000.0, Vec2::new(5.0, 2.0));
        assert_eq!(o.velocity, Some(Vec2::new(5.0, 2.0)));
        let o = at(330_000.0 + 10_000.0, Vec2::new(5.0, 0.0));
        assert_eq!(o.velocity, Some(Vec2::new(0.0, 0.0)));
        // Exactly at the limit: no write.
        assert_eq!(at(-230_000.0, Vec2::new(-5.0, 0.0)).velocity, None);
    }

    /// §6.8.2 vertical example: H = 50 000, P = (−1000, 50 200.7): top =
    /// 600 + 50 200 = 50 800 > H → v.y := min(v.y, −8).
    #[test]
    fn vertical_rule_drives_the_sub_back() {
        let l = level();
        let o = outside_bounds(&l, borders(), [-1000.0, 50_200.7], Vec2::new(1.0, 2.0));
        assert_eq!(o.velocity, Some(Vec2::new(1.0, -8.0)));
        assert_eq!(o.force, Vec2::ZERO);
        let o = outside_bounds(&l, borders(), [-1000.0, 50_200.7], Vec2::new(1.0, -10.0));
        assert_eq!(o.velocity, Some(Vec2::new(1.0, -10.0)));
        // Top 49 900 ≤ H, bottom 48 700 ≥ B: nothing.
        let o = outside_bounds(&l, borders(), [-1000.0, 49_300.0], Vec2::new(1.0, 2.0));
        assert_eq!(o.velocity, None);
        // Below the bottom: bottom = 600 − 20 000 − 1200 = −20 600 < −10 000
        // → v.y := max(v.y, 106).
        let o = outside_bounds(&l, borders(), [-1000.0, -20_000.0], Vec2::new(0.0, -3.0));
        assert_eq!(o.velocity, Some(Vec2::new(0.0, 106.0)));
        // Inside the horizontal bounds: no vertical rule either.
        let o = outside_bounds(&l, borders(), [1000.0, 60_000.0], Vec2::new(0.0, 2.0));
        assert_eq!(o, OutsideBounds::default());
    }

    #[test]
    fn wedged_needs_opposite_raw_normals() {
        let up = Vec2::new(0.0, 1.0);
        let down = Vec2::new(0.0, -1.0);
        let side = Vec2::new(1.0, 0.0);
        assert!(!wedged(&[up]));
        assert!(!wedged(&[up, side]));
        assert!(wedged(&[up, side, down]));
        // Floor and ceiling with the ceiling cell as fixture A: the same
        // raw normal → nothing.
        assert!(!wedged(&[down, down]));
    }
}
