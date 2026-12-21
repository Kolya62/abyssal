// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ken Perlin's improved noise (2002 reference algorithm: reference
//! permutation, quintic fade, 12 gradient directions), mapped to 0–1, and
//! the game's cached noise table.
//!
//! Rules: docs/specs/perlin-noise.md §1 (direct noise, including the
//! truncation toward zero that makes negative coordinates extrapolate far
//! outside 0–1), §2 (octave sum), §3 (cached map: built in single
//! precision, mirrored bilinear lookup).
//!
//! Users: the main menu background drift (`docs/specs/main-menu.md` §2.2),
//! light flicker (`docs/specs/world-rendering.md` §4.2), the camera, and
//! [`NoiseMap`] for `docs/specs/character-rendering.md` §6.9 and the
//! "perlin" of `docs/specs/animation.md` §16.7.

use std::sync::LazyLock;

/// The reference permutation of 0–255.
const P: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69,
    142, 8, 99, 37, 240, 21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219,
    203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175,
    74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211, 133, 230,
    220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76,
    132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173,
    186, 3, 64, 52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206,
    59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163,
    70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162,
    241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141,
    128, 195, 78, 66, 215, 61, 156, 180,
];

fn perm(i: usize) -> usize {
    usize::from(P[i & 255])
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

/// Dot product with one of 12 gradient directions picked by the low 4 bits.
fn grad(hash: usize, x: f64, y: f64, z: f64) -> f64 {
    let h = hash & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
}

/// Splits a coordinate into its lattice cell (0–255) and the fraction
/// inside it.
///
/// Matches original behaviour: the integer part is truncated toward zero, not
/// floored, so a negative non-integer coordinate gets a negative fraction in
/// (−1, 0) and the cell of the next lattice point toward zero
/// (`perlin-noise.md` §1.1). The original converts to a 32-bit int; no caller
/// reaches coordinates outside that range, and `as i64` saturates instead of
/// wrapping for absurd inputs.
fn cell_and_fraction(c: f64) -> (usize, f64) {
    let k = c.trunc();
    ((k as i64 & 255) as usize, c - k)
}

/// Improved noise, nominally in −1…1.
///
/// For negative coordinates the fade is applied to a negative fraction and
/// extrapolates, so the result can lie far outside −1…1; this is the
/// original's behaviour and is kept (`perlin-noise.md` §1).
pub fn noise(x: f64, y: f64, z: f64) -> f64 {
    let (xi, x) = cell_and_fraction(x);
    let (yi, y) = cell_and_fraction(y);
    let (zi, z) = cell_and_fraction(z);
    let (u, v, w) = (fade(x), fade(y), fade(z));
    let a = perm(xi) + yi;
    let aa = perm(a) + zi;
    let ab = perm(a + 1) + zi;
    let b = perm(xi + 1) + yi;
    let ba = perm(b) + zi;
    let bb = perm(b + 1) + zi;
    lerp(
        w,
        lerp(
            v,
            lerp(u, grad(perm(aa), x, y, z), grad(perm(ba), x - 1.0, y, z)),
            lerp(
                u,
                grad(perm(ab), x, y - 1.0, z),
                grad(perm(bb), x - 1.0, y - 1.0, z),
            ),
        ),
        lerp(
            v,
            lerp(
                u,
                grad(perm(aa + 1), x, y, z - 1.0),
                grad(perm(ba + 1), x - 1.0, y, z - 1.0),
            ),
            lerp(
                u,
                grad(perm(ab + 1), x, y - 1.0, z - 1.0),
                grad(perm(bb + 1), x - 1.0, y - 1.0, z - 1.0),
            ),
        ),
    )
}

/// Noise mapped from −1…1 to 0…1.
pub fn noise01(x: f64, y: f64, z: f64) -> f64 {
    (noise(x, y, z) + 1.0) / 2.0
}

/// Sum of four octaves of [`noise01`] at `(x, y, z)`, used only to build
/// the [`NoiseMap`] (`perlin-noise.md` §2).
///
/// Matches original behaviour: start frequency 10, four octaves,
/// persistence 0.5 and a starting amplitude of 3, so the octaves have
/// frequencies 10, 20, 40, 80 and amplitudes 3, 1.5, 0.75, 0.375. The summed
/// values are the 0–1-mapped noise, accumulated in octave order in double.
fn octave_sum(x: f64, y: f64, z: f64) -> f64 {
    const OCTAVES: u32 = 4;
    const PERSISTENCE: f64 = 0.5;
    let (mut total, mut amplitude, mut frequency) = (0.0, 3.0, 10.0);
    for _ in 0..OCTAVES {
        total += noise01(x * frequency, y * frequency, z * frequency) * amplitude;
        amplitude *= PERSISTENCE;
        frequency *= 2.0;
    }
    total
}

/// Side of the [`NoiseMap`] table.
const MAP_SIZE: usize = 256;

/// The tabulated noise (`perlin-noise.md` §3, used by
/// `character-rendering.md` §6.9): a 256 × 256 single-precision table of
/// four octaves of [`noise01`], normalized to 0–1 by its own minimum and
/// maximum, sampled with a mirrored fold and bilinear filtering.
#[derive(Debug, Clone)]
pub struct NoiseMap {
    cells: Vec<f32>,
}

impl NoiseMap {
    /// Builds the table (`perlin-noise.md` §3.1).
    pub fn build() -> Self {
        let n = MAP_SIZE as f64;
        let mut cells = Vec::with_capacity(MAP_SIZE * MAP_SIZE);
        for i in 0..MAP_SIZE {
            for j in 0..MAP_SIZE {
                // Matches original behaviour: each octave sum is rounded to
                // single precision before normalization.
                cells.push(octave_sum(i as f64 / n, j as f64 / n, 0.5) as f32);
            }
        }
        let (lo, hi) = cells
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        // The original divides by zero for a flat table; the table is never
        // flat, so the guard only keeps the values finite.
        let span = if hi > lo { hi - lo } else { 1.0 };
        for v in &mut cells {
            // Matches original behaviour: normalized in single precision.
            *v = (*v - lo) / span;
        }
        Self { cells }
    }

    /// Cell `(i, j)` (row `i` along x).
    fn cell(&self, i: usize, j: usize) -> f32 {
        self.cells[i.min(MAP_SIZE - 1) * MAP_SIZE + j.min(MAP_SIZE - 1)]
    }

    /// Samples the map at `(x, y)` (`perlin-noise.md` §3.2); the result is
    /// in 0–1. All arithmetic is single precision.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        // The original fails on a non-finite input (out-of-range index);
        // callers never pass one. Checked up front because `f32::min` below
        // would turn a NaN into the last cell instead.
        if !(x.is_finite() && y.is_finite()) {
            return 0.5;
        }
        let size = MAP_SIZE as f32;
        let fold = |v: f32| {
            let v = v.abs() % 1.0;
            let t = if v < 0.5 {
                v * 2.0 * size
            } else {
                size - (v - 0.5) * 2.0 * size
            };
            t.min(size - 1.0)
        };
        let (fx, fy) = (fold(x), fold(y));
        // fx, fy ≥ 0, so truncation is the floor.
        let (x0, y0) = (fx.trunc() as usize, fy.trunc() as usize);
        let (x1, y1) = (fx.ceil() as usize, fy.ceil() as usize);
        let (tx, ty) = (fx % 1.0, fy % 1.0);
        let top = self.cell(x0, y0) + (self.cell(x1, y0) - self.cell(x0, y0)) * tx;
        let bottom = self.cell(x0, y1) + (self.cell(x1, y1) - self.cell(x0, y1)) * tx;
        top + (bottom - top) * ty
    }
}

/// The process-wide noise table, built on first use. Immutable after
/// construction (a lookup table, not state).
pub fn noise_map() -> &'static NoiseMap {
    static MAP: LazyLock<NoiseMap> = LazyLock::new(NoiseMap::build);
    &MAP
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The "floor" variant the module used before `perlin-noise.md` §5, kept
    /// only to show that non-negative inputs are unaffected.
    fn noise01_floor(x: f64, y: f64, z: f64) -> f64 {
        let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
        // Shift each coordinate to a non-negative one with the same cell and
        // fraction: floor and truncation agree there.
        let shift = |c: f64, f: f64| {
            let cell = (f as i64).rem_euclid(256) as f64;
            cell + (c - f)
        };
        noise01(shift(x, fx), shift(y, fy), shift(z, fz))
    }

    #[test]
    #[allow(clippy::approx_constant)] // 3.14 is a spec input, not π.
    fn spec_vectors_direct_noise() {
        // perlin-noise.md §6 (model values, UNVERIFIED until the probe).
        let cases = [
            ((3.14, 42.0, 7.0), 0.568_459_979_392_000_1),
            ((0.3, 0.7, 0.5), 0.413_098_913_6),
            ((-0.25, 0.3, 0.5), 0.847_354_423_828_125),
            ((-1.75, -2.5, 0.5), 46.439_590_454_101_56),
            ((-0.0123, -3.0456, 0.5), 0.372_183_656_842_241_64),
            ((-12.5, 4.25, 0.5), 2.200_683_593_75),
        ];
        for ((x, y, z), want) in cases {
            assert_eq!(noise01(x, y, z), want, "Pn({x}, {y}, {z})");
        }
    }

    #[test]
    #[allow(clippy::approx_constant)] // 3.14 is a spec input, not π.
    fn spec_vectors_floor_variant_differs_only_for_negatives() {
        // The right-hand column of perlin-noise.md §6: what floor would give.
        let cases = [
            ((3.14, 42.0, 7.0), 0.568_459_979_392_000_1),
            ((0.3, 0.7, 0.5), 0.413_098_913_6),
            ((-0.25, 0.3, 0.5), 0.594_306_899_414_062_5),
            ((-1.75, -2.5, 0.5), 0.438_598_632_812_5),
            ((-0.0123, -3.0456, 0.5), 0.372_038_394_808_779_76),
            ((-12.5, 4.25, 0.5), 0.591_552_734_375),
        ];
        for ((x, y, z), want) in cases {
            let floor = noise01_floor(x, y, z);
            assert!(
                (floor - want).abs() < 1e-12,
                "floor Pn({x}, {y}, {z}) = {floor}"
            );
            if x >= 0.0 && y >= 0.0 && z >= 0.0 {
                assert_eq!(noise01(x, y, z), floor);
            } else {
                assert_ne!(noise01(x, y, z), floor);
            }
        }
    }

    #[test]
    fn cell_index_truncates_toward_zero_and_wraps() {
        assert_eq!(cell_and_fraction(3.25), (3, 0.25));
        assert_eq!(cell_and_fraction(-0.25), (0, -0.25));
        assert_eq!(cell_and_fraction(-1.0), (255, 0.0));
        assert_eq!(cell_and_fraction(-3.0), (253, 0.0));
        assert_eq!(cell_and_fraction(-3.5), (253, -0.5));
        assert_eq!(cell_and_fraction(256.75), (0, 0.75));
        assert_eq!(cell_and_fraction(-256.5), (0, -0.5));
        let (cell, frac) = cell_and_fraction(-0.0);
        assert_eq!(cell, 0);
        assert_eq!(frac, 0.0);
    }

    #[test]
    fn fade_extrapolates_negative_fractions() {
        // perlin-noise.md §1.2.
        assert_eq!(fade(0.0), 0.0);
        assert_eq!(fade(0.5), 0.5);
        assert_eq!(fade(1.0), 1.0);
        assert_eq!(fade(-0.5), -2.375);
        assert_eq!(fade(-1.0), -31.0);
    }

    #[test]
    fn zero_on_lattice_points_including_negative_ones() {
        for (x, y, z) in [
            (1.0, 2.0, 3.0),
            (0.0, 0.0, 0.0),
            (-1.0, -2.0, -3.0),
            (-255.0, 17.0, -256.0),
            (-0.0, -0.0, -0.0),
        ] {
            assert_eq!(noise(x, y, z), 0.0, "({x}, {y}, {z})");
            assert_eq!(noise01(x, y, z), 0.5);
        }
    }

    #[test]
    fn period_256_holds_for_both_signs() {
        // Exactly representable fractions, so adding 256 keeps the fraction.
        assert_eq!(noise(3.25, 1.5, 0.75), noise(259.25, 1.5, 0.75));
        assert_eq!(noise(3.25, 1.5, 0.75), noise(3.25, 513.5, 0.75));
        // Truncation: −0.25 and −256.25 both have cell 0 and fraction −0.25.
        assert_eq!(noise(-0.25, 0.3, 0.5), noise(-256.25, 0.3, 0.5));
        assert_eq!(noise(-1.75, -2.5, 0.5), noise(-257.75, -258.5, 0.5));
    }

    #[test]
    fn negative_coordinates_leave_the_unit_range() {
        // perlin-noise.md §1: the original's extrapolation must be kept.
        let (mut below, mut above) = (false, false);
        for i in 0..2000 {
            let t = f64::from(i) * 0.0173;
            let n = noise01(-t, -1.37 * t, 0.5);
            below |= n < 0.0;
            above |= n > 1.0;
        }
        assert!(below && above);
    }

    #[test]
    fn non_negative_coordinates_stay_bounded() {
        for i in 0..1000 {
            let t = f64::from(i) * 0.037;
            let n = noise(t, t * 1.3, 0.5);
            assert!((-1.0..=1.0).contains(&n), "{n}");
        }
    }

    #[test]
    fn spec_vectors_noise_map_cells() {
        // perlin-noise.md §6 (model values, UNVERIFIED until the probe);
        // cell (x, y). The spec prints the single values as doubles.
        let m = noise_map();
        assert_eq!(f64::from(m.cell(0, 0)), 0.491_834_878_921_508_8);
        assert_eq!(f64::from(m.cell(1, 0)), 0.518_951_117_992_401_1);
        assert_eq!(f64::from(m.cell(1, 1)), 0.564_024_686_813_354_5);
        // Index 12 345 in the original's x + 256·y layout.
        assert_eq!(12_345 % 256, 57);
        assert_eq!(12_345 / 256, 48);
        assert_eq!(f64::from(m.cell(57, 48)), 0.553_547_620_773_315_4);
    }

    #[test]
    fn noise_map_is_built_in_single_precision() {
        // §3.1: every cell is the single-rounded octave sum, normalized in
        // single precision by the single min and max.
        let m = noise_map();
        let raw: Vec<f32> = (0..MAP_SIZE)
            .flat_map(|i| {
                (0..MAP_SIZE)
                    .map(move |j| octave_sum(i as f64 / 256.0, j as f64 / 256.0, 0.5) as f32)
            })
            .collect();
        let lo = raw.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = raw.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        for (k, v) in raw.iter().enumerate() {
            let want = (v - lo) / (hi - lo);
            assert_eq!(m.cells[k].to_bits(), want.to_bits(), "cell {k}");
        }
        let min = m.cells.iter().copied().fold(f32::INFINITY, f32::min);
        let max = m.cells.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert_eq!((min, max), (0.0, 1.0));
    }

    #[test]
    fn octave_sum_uses_the_unit_range_noise() {
        // At the origin every octave samples a lattice point in x and y, so
        // the sum is Σ amplitude × Pn(0, 0, 0.5·f).
        let want = noise01(0.0, 0.0, 5.0) * 3.0
            + noise01(0.0, 0.0, 10.0) * 1.5
            + noise01(0.0, 0.0, 20.0) * 0.75
            + noise01(0.0, 0.0, 40.0) * 0.375;
        assert_eq!(octave_sum(0.0, 0.0, 0.5), want);
        // All z are lattice points too: every Pn is 0.5.
        assert_eq!(want, 0.5 * (3.0 + 1.5 + 0.75 + 0.375));
    }

    #[test]
    fn noise_map_lookup_hits_cells_exactly() {
        let m = noise_map();
        // x = i / 512 folds to X = i exactly.
        assert_eq!(m.sample(57.0 / 512.0, 48.0 / 512.0), m.cell(57, 48));
        assert_eq!(m.sample(0.0, 0.0), m.cell(0, 0));
        // Mirror: 1 − x folds onto the same X (0.75 → 128, 0.25 → 128).
        assert_eq!(m.sample(0.75, 0.25), m.cell(128, 128));
        assert_eq!(m.sample(0.25, 0.75), m.cell(128, 128));
        // x = 0.5 folds to 256, clamped to the last cell.
        assert_eq!(m.sample(0.5, 0.0), m.cell(255, 0));
        // Sign and whole numbers are ignored.
        assert_eq!(m.sample(-0.2, 0.3), m.sample(0.2, 0.3));
        assert_eq!(m.sample(1.25, -2.75), m.sample(0.25, 0.75));
    }

    #[test]
    fn noise_map_lookup_interpolates_bilinearly() {
        let m = noise_map();
        // X = 57.5, Y = 48 (y = 48 / 512).
        let x = 57.5 / 512.0;
        let want = m.cell(57, 48) + (m.cell(58, 48) - m.cell(57, 48)) * 0.5;
        assert_eq!(m.sample(x, 48.0 / 512.0), want);
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..200 {
            let v = m.sample(i as f32 * 0.013, i as f32 * 0.029);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(lo >= 0.0 && hi <= 1.0 && hi > lo, "{lo} {hi}");
    }

    #[test]
    fn noise_map_guards_non_finite_input() {
        let m = noise_map();
        assert_eq!(m.sample(f32::NAN, 0.3), 0.5);
        assert_eq!(m.sample(0.3, f32::INFINITY), 0.5);
    }
}
