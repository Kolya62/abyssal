// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Small vector helpers for the character systems (the solver's vector type
//! only has the operators Box2D needs).

use abyssal_physics::Vec2;

/// `v × k`.
pub fn mul(v: Vec2, k: f32) -> Vec2 {
    Vec2::new(v.x * k, v.y * k)
}

/// Length.
pub fn len(v: Vec2) -> f32 {
    v.length()
}

/// Unit vector along `v`; zero for a zero vector.
pub fn normalize(v: Vec2) -> Vec2 {
    let l = v.length();
    if l > 0.0 {
        Vec2::new(v.x / l, v.y / l)
    } else {
        Vec2::ZERO
    }
}

/// Dot product.
pub fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// Rotates `v` counter-clockwise by `angle`, in double precision.
pub fn rotate(v: Vec2, angle: f64) -> [f64; 2] {
    let (s, c) = angle.sin_cos();
    let (x, y) = (f64::from(v.x), f64::from(v.y));
    [c * x - s * y, s * x + c * y]
}
