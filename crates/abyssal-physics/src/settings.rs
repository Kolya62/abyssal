// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// Ported from Box2D 2.3.1 (https://box2d.org), which carries this notice:
//
// Copyright (c) 2006-2013 Erin Catto http://www.gphysics.com
//
// This software is provided 'as-is', without any express or implied
// warranty.  In no event will the authors be held liable for any damages
// arising from the use of this software.
//
// Permission is granted to anyone to use this software for any purpose,
// including commercial applications, and to alter it and redistribute it
// freely, subject to the following restrictions:
//
// 1. The origin of this software must not be misrepresented; you must not
// claim that you wrote the original software. If you use this software
// in a product, an acknowledgment in the product documentation would be
// appreciated but is not required.
// 2. Altered source versions must be plainly marked as such, and must not be
// misrepresented as being the original software.
// 3. This notice may not be removed or altered from any source distribution.
//
// Altered: ported to Rust and changed as described in docs/specs/physics.md §4 (Abyssal).

//! Tuning constants (Box2D `b2Settings`) with the values the original uses.
//!
//! Rules: docs/specs/physics.md §1.3 (table) and §4.1 (D1: fat-AABB extension 0.2).

use std::f32::consts::PI;

/// Maximum number of contact points between two convex shapes.
pub const MAX_MANIFOLD_POINTS: usize = 2;

/// Maximum number of vertices of a convex polygon.
pub const MAX_POLYGON_VERTICES: usize = 8;

/// Fattening of the AABBs stored in the dynamic tree, in metres.
///
/// Matches original behaviour: the fork uses 0.2, stock Box2D 0.1 (physics.md D1).
pub const AABB_EXTENSION: f32 = 0.2;

/// Multiplier of the displacement used to predict a moving proxy's AABB.
pub const AABB_MULTIPLIER: f32 = 2.0;

/// Collision and constraint tolerance, in metres.
pub const LINEAR_SLOP: f32 = 0.005;

/// Angular collision and constraint tolerance (2°).
pub const ANGULAR_SLOP: f32 = 2.0 / 180.0 * PI;

/// Skin radius of polygon and edge shapes.
pub const POLYGON_RADIUS: f32 = 2.0 * LINEAR_SLOP;

/// Relative normal speed below which collisions are inelastic.
pub const VELOCITY_THRESHOLD: f32 = 1.0;

/// Largest linear position correction per step.
pub const MAX_LINEAR_CORRECTION: f32 = 0.2;

/// Largest angular position correction per step (8°).
pub const MAX_ANGULAR_CORRECTION: f32 = 8.0 / 180.0 * PI;

/// Largest translation of a body per step; faster bodies are slowed down.
pub const MAX_TRANSLATION: f32 = 2.0;

/// [`MAX_TRANSLATION`] squared.
pub const MAX_TRANSLATION_SQUARED: f32 = MAX_TRANSLATION * MAX_TRANSLATION;

/// Largest rotation of a body per step (π/2).
pub const MAX_ROTATION: f32 = 0.5 * PI;

/// [`MAX_ROTATION`] squared.
pub const MAX_ROTATION_SQUARED: f32 = MAX_ROTATION * MAX_ROTATION;

/// Fraction of the overlap resolved per position iteration.
pub const BAUMGARTE: f32 = 0.2;

/// Time a body must be still before it may sleep, in seconds.
pub const TIME_TO_SLEEP: f32 = 0.5;

/// Linear speed above which a body may not sleep (compared squared).
pub const LINEAR_SLEEP_TOLERANCE: f32 = 0.01;

/// Angular speed above which a body may not sleep (2°/s, compared squared).
pub const ANGULAR_SLEEP_TOLERANCE: f32 = 2.0 / 180.0 * PI;

/// Iteration limit of the GJK distance routine.
pub const MAX_GJK_ITERATIONS: usize = 20;

/// Gravity the game sets on its world (physics.md §1.2).
pub const GAME_GRAVITY: crate::Vec2 = crate::Vec2::new(0.0, -9.82);

/// Velocity iterations the game uses (physics.md §1.3).
pub const GAME_VELOCITY_ITERATIONS: u32 = 1;

/// Position iterations the game uses (physics.md §1.3).
pub const GAME_POSITION_ITERATIONS: u32 = 1;

/// The game's fixed step: 1/60 s computed in double and cast to single
/// precision (bits `0x3C888889`, physics.md §1.4).
pub const GAME_STEP: f32 = (1.0f64 / 60.0) as f32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_step_bits() {
        assert_eq!(GAME_STEP.to_bits(), 0x3C88_8889);
        // Warm-start ratio from the second step on: previous 1/dt times dt.
        let inv_dt = 1.0 / GAME_STEP;
        assert_eq!(inv_dt * GAME_STEP, 1.0);
    }

    #[test]
    fn derived_constants() {
        assert_eq!(POLYGON_RADIUS, 0.01);
        assert_eq!(AABB_EXTENSION, 0.2);
        assert!((ANGULAR_SLOP - 0.034_906_585).abs() < 1e-8);
    }
}
