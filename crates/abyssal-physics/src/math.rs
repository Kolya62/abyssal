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

//! Vectors, rotations, transforms, sweeps and small matrices (Box2D `b2Math`).
//!
//! Rules: docs/specs/physics.md §5. Everything is single precision and keeps
//! Box2D's expression shapes: the operands of every sum and product are evaluated
//! in the same order as the original, Rust never fuses multiply-adds, and the
//! comparisons in [`min`], [`max`], [`clamp`] and [`abs`] are written out so NaN and
//! signed zero behave like the C++ templates.

use std::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

/// A 2D column vector.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
}

impl Vec2 {
    /// The zero vector.
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    /// Builds a vector from its components.
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }

    /// Euclidean length.
    #[inline]
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Squared length.
    #[inline]
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// Box2D normalisation: leaves the vector unchanged and returns 0 when its
    /// length is below `f32::EPSILON`, else normalises it and returns the length.
    #[inline]
    pub fn normalize(&mut self) -> f32 {
        let length = self.length();
        if length < f32::EPSILON {
            return 0.0;
        }
        let inv_length = 1.0 / length;
        self.x *= inv_length;
        self.y *= inv_length;
        length
    }

    /// Normalisation without the epsilon guard (the original's vector type):
    /// a zero vector becomes NaN. Used where the spec says the fork normalises
    /// unguarded (physics.md §4.3 D15).
    #[inline]
    pub fn normalize_unguarded(&mut self) {
        let inv_length = 1.0 / self.length();
        self.x *= inv_length;
        self.y *= inv_length;
    }

    /// True when both components are finite.
    #[inline]
    pub fn is_valid(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// The vector rotated by +90°: (−y, x).
    #[inline]
    pub fn skew(self) -> Vec2 {
        Vec2::new(-self.y, self.x)
    }

    /// Component by index (0 = x, 1 = y).
    #[inline]
    pub(crate) fn get(self, i: usize) -> f32 {
        if i == 0 { self.x } else { self.y }
    }

    /// Mutable component by index (0 = x, 1 = y).
    #[inline]
    pub(crate) fn get_mut(&mut self, i: usize) -> &mut f32 {
        if i == 0 { &mut self.x } else { &mut self.y }
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    #[inline]
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    #[inline]
    fn add(self, b: Vec2) -> Vec2 {
        Vec2::new(self.x + b.x, self.y + b.y)
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    #[inline]
    fn sub(self, b: Vec2) -> Vec2 {
        Vec2::new(self.x - b.x, self.y - b.y)
    }
}

impl Mul<Vec2> for f32 {
    type Output = Vec2;
    #[inline]
    fn mul(self, a: Vec2) -> Vec2 {
        Vec2::new(self * a.x, self * a.y)
    }
}

impl AddAssign for Vec2 {
    #[inline]
    fn add_assign(&mut self, v: Vec2) {
        self.x += v.x;
        self.y += v.y;
    }
}

impl SubAssign for Vec2 {
    #[inline]
    fn sub_assign(&mut self, v: Vec2) {
        self.x -= v.x;
        self.y -= v.y;
    }
}

impl MulAssign<f32> for Vec2 {
    #[inline]
    fn mul_assign(&mut self, a: f32) {
        self.x *= a;
        self.y *= a;
    }
}

/// A 3D column vector (used by the 3×3 joint solvers).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Z component.
    pub z: f32,
}

impl Vec3 {
    /// The zero vector.
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// Builds a vector from its components.
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }
}

impl Neg for Vec3 {
    type Output = Vec3;
    #[inline]
    fn neg(self) -> Vec3 {
        Vec3::new(-self.x, -self.y, -self.z)
    }
}

impl Add for Vec3 {
    type Output = Vec3;
    #[inline]
    fn add(self, b: Vec3) -> Vec3 {
        Vec3::new(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;
    #[inline]
    fn sub(self, b: Vec3) -> Vec3 {
        Vec3::new(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}

impl Mul<Vec3> for f32 {
    type Output = Vec3;
    #[inline]
    fn mul(self, a: Vec3) -> Vec3 {
        Vec3::new(self * a.x, self * a.y, self * a.z)
    }
}

impl AddAssign for Vec3 {
    #[inline]
    fn add_assign(&mut self, v: Vec3) {
        self.x += v.x;
        self.y += v.y;
        self.z += v.z;
    }
}

impl MulAssign<f32> for Vec3 {
    #[inline]
    fn mul_assign(&mut self, s: f32) {
        self.x *= s;
        self.y *= s;
        self.z *= s;
    }
}

/// Dot product of two 2D vectors.
#[inline]
pub fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// 2D cross product (a scalar).
#[inline]
pub fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// Cross product of a vector and a scalar: (s·a.y, −s·a.x).
#[inline]
pub fn cross_vs(a: Vec2, s: f32) -> Vec2 {
    Vec2::new(s * a.y, -s * a.x)
}

/// Cross product of a scalar and a vector: (−s·a.y, s·a.x).
#[inline]
pub fn cross_sv(s: f32, a: Vec2) -> Vec2 {
    Vec2::new(-s * a.y, s * a.x)
}

/// Dot product of two 3D vectors.
#[inline]
pub fn dot3(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Cross product of two 3D vectors.
#[inline]
pub fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}

/// Distance between two points.
#[inline]
pub fn distance(a: Vec2, b: Vec2) -> f32 {
    (a - b).length()
}

/// Squared distance between two points.
#[inline]
pub fn distance_squared(a: Vec2, b: Vec2) -> f32 {
    let c = a - b;
    dot(c, c)
}

/// `a < b ? a : b`, exactly as the original's template.
#[inline]
pub fn min(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// `a > b ? a : b`, exactly as the original's template.
#[inline]
pub fn max(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// `max(low, min(a, high))`.
#[inline]
pub fn clamp(a: f32, low: f32, high: f32) -> f32 {
    max(low, min(a, high))
}

/// `a > 0 ? a : -a`.
#[inline]
pub fn abs(a: f32) -> f32 {
    if a > 0.0 { a } else { -a }
}

/// Component-wise [`min`].
#[inline]
pub fn min_v(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(min(a.x, b.x), min(a.y, b.y))
}

/// Component-wise [`max`].
#[inline]
pub fn max_v(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(max(a.x, b.x), max(a.y, b.y))
}

/// Component-wise [`abs`].
#[inline]
pub fn abs_v(a: Vec2) -> Vec2 {
    Vec2::new(abs(a.x), abs(a.y))
}

/// A 2×2 matrix stored by columns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mat22 {
    /// First column.
    pub ex: Vec2,
    /// Second column.
    pub ey: Vec2,
}

impl Mat22 {
    /// The zero matrix.
    pub const ZERO: Mat22 = Mat22 {
        ex: Vec2::ZERO,
        ey: Vec2::ZERO,
    };

    /// Builds the matrix from its columns.
    #[inline]
    pub const fn from_columns(c1: Vec2, c2: Vec2) -> Self {
        Mat22 { ex: c1, ey: c2 }
    }

    /// The inverse, or the zero matrix when singular.
    pub fn inverse(&self) -> Mat22 {
        let (a, b, c, d) = (self.ex.x, self.ey.x, self.ex.y, self.ey.y);
        let mut det = a * d - b * c;
        if det != 0.0 {
            det = 1.0 / det;
        }
        Mat22 {
            ex: Vec2::new(det * d, -det * c),
            ey: Vec2::new(-det * b, det * a),
        }
    }

    /// Solves `A · x = b`.
    pub fn solve(&self, b: Vec2) -> Vec2 {
        let (a11, a12, a21, a22) = (self.ex.x, self.ey.x, self.ex.y, self.ey.y);
        let mut det = a11 * a22 - a12 * a21;
        if det != 0.0 {
            det = 1.0 / det;
        }
        Vec2::new(det * (a22 * b.x - a12 * b.y), det * (a11 * b.y - a21 * b.x))
    }

    /// `A · v`.
    #[inline]
    pub fn mul_vec(&self, v: Vec2) -> Vec2 {
        Vec2::new(
            self.ex.x * v.x + self.ey.x * v.y,
            self.ex.y * v.x + self.ey.y * v.y,
        )
    }

    /// `Aᵀ · v`.
    #[inline]
    pub fn mul_t_vec(&self, v: Vec2) -> Vec2 {
        Vec2::new(dot(v, self.ex), dot(v, self.ey))
    }
}

/// A 3×3 matrix stored by columns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mat33 {
    /// First column.
    pub ex: Vec3,
    /// Second column.
    pub ey: Vec3,
    /// Third column.
    pub ez: Vec3,
}

impl Mat33 {
    /// The zero matrix.
    pub const ZERO: Mat33 = Mat33 {
        ex: Vec3::ZERO,
        ey: Vec3::ZERO,
        ez: Vec3::ZERO,
    };

    /// Solves `A · x = b` for the full 3×3 system (zero when singular).
    pub fn solve33(&self, b: Vec3) -> Vec3 {
        let mut det = dot3(self.ex, cross3(self.ey, self.ez));
        if det != 0.0 {
            det = 1.0 / det;
        }
        Vec3::new(
            det * dot3(b, cross3(self.ey, self.ez)),
            det * dot3(self.ex, cross3(b, self.ez)),
            det * dot3(self.ex, cross3(self.ey, b)),
        )
    }

    /// Solves the upper-left 2×2 block `A · x = b`.
    pub fn solve22(&self, b: Vec2) -> Vec2 {
        let (a11, a12, a21, a22) = (self.ex.x, self.ey.x, self.ex.y, self.ey.y);
        let mut det = a11 * a22 - a12 * a21;
        if det != 0.0 {
            det = 1.0 / det;
        }
        Vec2::new(det * (a22 * b.x - a12 * b.y), det * (a11 * b.y - a21 * b.x))
    }

    /// The inverse of the upper-left 2×2 block, embedded in a 3×3 matrix.
    pub fn inverse22(&self) -> Mat33 {
        let (a, b, c, d) = (self.ex.x, self.ey.x, self.ex.y, self.ey.y);
        let mut det = a * d - b * c;
        if det != 0.0 {
            det = 1.0 / det;
        }
        Mat33 {
            ex: Vec3::new(det * d, -det * c, 0.0),
            ey: Vec3::new(-det * b, det * a, 0.0),
            ez: Vec3::ZERO,
        }
    }

    /// The inverse of a symmetric matrix (zero when singular).
    pub fn sym_inverse33(&self) -> Mat33 {
        let mut det = dot3(self.ex, cross3(self.ey, self.ez));
        if det != 0.0 {
            det = 1.0 / det;
        }
        let (a11, a12, a13) = (self.ex.x, self.ey.x, self.ez.x);
        let (a22, a23) = (self.ey.y, self.ez.y);
        let a33 = self.ez.z;
        let ex = Vec3::new(
            det * (a22 * a33 - a23 * a23),
            det * (a13 * a23 - a12 * a33),
            det * (a12 * a23 - a13 * a22),
        );
        let ey = Vec3::new(
            ex.y,
            det * (a11 * a33 - a13 * a13),
            det * (a13 * a12 - a11 * a23),
        );
        let ez = Vec3::new(ex.z, ey.z, det * (a11 * a22 - a12 * a12));
        Mat33 { ex, ey, ez }
    }

    /// `A · v`.
    #[inline]
    pub fn mul_vec3(&self, v: Vec3) -> Vec3 {
        v.x * self.ex + v.y * self.ey + v.z * self.ez
    }

    /// Upper-left 2×2 block times `v`.
    #[inline]
    pub fn mul22(&self, v: Vec2) -> Vec2 {
        Vec2::new(
            self.ex.x * v.x + self.ey.x * v.y,
            self.ex.y * v.x + self.ey.y * v.y,
        )
    }
}

/// A rotation stored as sine and cosine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rot {
    /// Sine of the angle.
    pub s: f32,
    /// Cosine of the angle.
    pub c: f32,
}

impl Default for Rot {
    fn default() -> Self {
        Rot::IDENTITY
    }
}

impl Rot {
    /// The identity rotation.
    pub const IDENTITY: Rot = Rot { s: 0.0, c: 1.0 };

    /// The rotation for `angle` radians (single-precision `sin`/`cos`).
    #[inline]
    pub fn new(angle: f32) -> Rot {
        Rot {
            s: angle.sin(),
            c: angle.cos(),
        }
    }

    /// The angle in radians.
    #[inline]
    pub fn angle(self) -> f32 {
        self.s.atan2(self.c)
    }

    /// The rotated x axis.
    #[inline]
    pub fn x_axis(self) -> Vec2 {
        Vec2::new(self.c, self.s)
    }

    /// The rotated y axis.
    #[inline]
    pub fn y_axis(self) -> Vec2 {
        Vec2::new(-self.s, self.c)
    }

    /// `q · r`.
    #[inline]
    pub fn mul_rot(self, r: Rot) -> Rot {
        Rot {
            s: self.s * r.c + self.c * r.s,
            c: self.c * r.c - self.s * r.s,
        }
    }

    /// `qᵀ · r`.
    #[inline]
    pub fn mul_t_rot(self, r: Rot) -> Rot {
        Rot {
            s: self.c * r.s - self.s * r.c,
            c: self.c * r.c + self.s * r.s,
        }
    }

    /// Rotates a vector.
    #[inline]
    pub fn mul_vec(self, v: Vec2) -> Vec2 {
        Vec2::new(self.c * v.x - self.s * v.y, self.s * v.x + self.c * v.y)
    }

    /// Inverse-rotates a vector.
    #[inline]
    pub fn mul_t_vec(self, v: Vec2) -> Vec2 {
        Vec2::new(self.c * v.x + self.s * v.y, -self.s * v.x + self.c * v.y)
    }
}

/// A rigid transform: translation and rotation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transform {
    /// Translation.
    pub p: Vec2,
    /// Rotation.
    pub q: Rot,
}

impl Transform {
    /// The identity transform.
    pub const IDENTITY: Transform = Transform {
        p: Vec2::ZERO,
        q: Rot::IDENTITY,
    };

    /// Builds a transform from a position and a rotation.
    #[inline]
    pub const fn new(p: Vec2, q: Rot) -> Self {
        Transform { p, q }
    }

    /// Builds a transform from a position and an angle.
    #[inline]
    pub fn from_angle(p: Vec2, angle: f32) -> Self {
        Transform {
            p,
            q: Rot::new(angle),
        }
    }

    /// Transforms a point.
    #[inline]
    pub fn mul_vec(&self, v: Vec2) -> Vec2 {
        let x = (self.q.c * v.x - self.q.s * v.y) + self.p.x;
        let y = (self.q.s * v.x + self.q.c * v.y) + self.p.y;
        Vec2::new(x, y)
    }

    /// Inverse-transforms a point.
    #[inline]
    pub fn mul_t_vec(&self, v: Vec2) -> Vec2 {
        let px = v.x - self.p.x;
        let py = v.y - self.p.y;
        let x = self.q.c * px + self.q.s * py;
        let y = -self.q.s * px + self.q.c * py;
        Vec2::new(x, y)
    }

    /// `A · B`.
    #[inline]
    pub fn mul(&self, b: &Transform) -> Transform {
        Transform {
            q: self.q.mul_rot(b.q),
            p: self.q.mul_vec(b.p) + self.p,
        }
    }

    /// `Aᵀ · B`.
    #[inline]
    pub fn mul_t(&self, b: &Transform) -> Transform {
        Transform {
            q: self.q.mul_t_rot(b.q),
            p: self.q.mul_t_vec(b.p - self.p),
        }
    }
}

/// The motion of a body over one step: centre and angle at the step start
/// (`c0`, `a0`) and end (`c`, `a`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sweep {
    /// Centre of mass in body coordinates.
    pub local_center: Vec2,
    /// World centre at the start of the step.
    pub c0: Vec2,
    /// Current world centre.
    pub c: Vec2,
    /// World angle at the start of the step.
    pub a0: f32,
    /// Current world angle.
    pub a: f32,
    /// Fraction of the step already covered (TOI bookkeeping; stays 0 here).
    pub alpha0: f32,
}

impl Sweep {
    /// The interpolated transform at `beta` ∈ [0, 1].
    pub fn transform(&self, beta: f32) -> Transform {
        let mut p = (1.0 - beta) * self.c0 + beta * self.c;
        let angle = (1.0 - beta) * self.a0 + beta * self.a;
        let q = Rot::new(angle);
        p -= q.mul_vec(self.local_center);
        Transform { p, q }
    }

    /// Advances the start of the sweep to `alpha`.
    pub fn advance(&mut self, alpha: f32) {
        let beta = (alpha - self.alpha0) / (1.0 - self.alpha0);
        self.c0 += beta * (self.c - self.c0);
        self.a0 += beta * (self.a - self.a0);
        self.alpha0 = alpha;
    }

    /// Wraps the angles so that `a0` is in [0, 2π).
    pub fn normalize(&mut self) {
        let two_pi = 2.0 * std::f32::consts::PI;
        let d = two_pi * (self.a0 / two_pi).floor();
        self.a0 -= d;
        self.a -= d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_round_trip() {
        let q = Rot::new(0.7);
        let v = Vec2::new(1.5, -2.0);
        let w = q.mul_t_vec(q.mul_vec(v));
        assert!((w.x - v.x).abs() < 1e-6 && (w.y - v.y).abs() < 1e-6);
        assert!((q.angle() - 0.7).abs() < 1e-6);
    }

    #[test]
    fn transform_composition() {
        let a = Transform::from_angle(Vec2::new(1.0, 2.0), 0.3);
        let b = Transform::from_angle(Vec2::new(-0.5, 4.0), -1.1);
        let p = Vec2::new(0.25, 0.75);
        let direct = a.mul_vec(b.mul_vec(p));
        let composed = a.mul(&b).mul_vec(p);
        assert!((direct.x - composed.x).abs() < 1e-5);
        assert!((direct.y - composed.y).abs() < 1e-5);
        let back = a.mul_t(&a.mul(&b));
        assert!((back.p.x - b.p.x).abs() < 1e-5 && (back.q.s - b.q.s).abs() < 1e-6);
    }

    #[test]
    fn normalisation_guard() {
        let mut tiny = Vec2::new(1e-9, 0.0);
        assert_eq!(tiny.normalize(), 0.0);
        assert_eq!(tiny, Vec2::new(1e-9, 0.0));
        let mut zero = Vec2::ZERO;
        zero.normalize_unguarded();
        assert!(zero.x.is_nan());
        let mut v = Vec2::new(3.0, 4.0);
        assert_eq!(v.normalize(), 5.0);
        assert_eq!(v, Vec2::new(0.6, 0.8));
    }

    #[test]
    fn matrices_solve() {
        let m = Mat22::from_columns(Vec2::new(4.0, 1.0), Vec2::new(2.0, 3.0));
        let x = m.solve(Vec2::new(1.0, 2.0));
        let b = m.mul_vec(x);
        assert!((b.x - 1.0).abs() < 1e-6 && (b.y - 2.0).abs() < 1e-6);
        let inv = m.inverse();
        let i = inv.mul_vec(m.mul_vec(Vec2::new(1.0, 0.0)));
        assert!((i.x - 1.0).abs() < 1e-6 && i.y.abs() < 1e-6);

        let k = Mat33 {
            ex: Vec3::new(4.0, 1.0, 0.5),
            ey: Vec3::new(1.0, 3.0, 0.25),
            ez: Vec3::new(0.5, 0.25, 2.0),
        };
        let x = k.solve33(Vec3::new(1.0, 2.0, 3.0));
        let b = k.mul_vec3(x);
        assert!((b.x - 1.0).abs() < 1e-5 && (b.y - 2.0).abs() < 1e-5 && (b.z - 3.0).abs() < 1e-5);
        let s = k.sym_inverse33();
        let y = s.mul_vec3(Vec3::new(1.0, 2.0, 3.0));
        assert!((y.x - x.x).abs() < 1e-5 && (y.z - x.z).abs() < 1e-5);
        // Singular matrices solve to zero instead of dividing by zero.
        assert_eq!(Mat33::ZERO.solve33(Vec3::new(1.0, 1.0, 1.0)), Vec3::ZERO);
    }

    #[test]
    fn min_max_follow_the_templates() {
        assert!(min(f32::NAN, 1.0) == 1.0);
        assert!(min(1.0, f32::NAN).is_nan());
        assert_eq!(clamp(5.0, -1.0, 1.0), 1.0);
        assert_eq!(abs(-0.0).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn sweep_transform_endpoints() {
        let sweep = Sweep {
            local_center: Vec2::new(0.5, 0.0),
            c0: Vec2::new(0.0, 0.0),
            c: Vec2::new(2.0, 0.0),
            a0: 0.0,
            a: 0.0,
            alpha0: 0.0,
        };
        let xf = sweep.transform(1.0);
        assert_eq!(xf.p, Vec2::new(1.5, 0.0));
    }
}
