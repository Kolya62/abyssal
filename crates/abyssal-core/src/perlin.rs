// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ken Perlin's improved noise (2002 reference algorithm: reference
//! permutation, quintic fade, 12 gradient directions), mapped to 0–1.
//! Used for the main menu background drift (`docs/specs/main-menu.md` §2.2)
//! and light flicker (`docs/specs/world-rendering.md` §4.2). [`NoiseMap`] is
//! the game's tabulated noise (`docs/specs/character-rendering.md` §6.9),
//! the "perlin" of `docs/specs/animation.md` §16.7.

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

/// Improved noise in −1…1.
pub fn noise(x: f64, y: f64, z: f64) -> f64 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (xi, yi, zi) = (
        (fx as i64 & 255) as usize,
        (fy as i64 & 255) as usize,
        (fz as i64 & 255) as usize,
    );
    let (x, y, z) = (x - fx, y - fy, z - fz);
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

/// Side of the [`NoiseMap`] table.
const MAP_SIZE: usize = 256;

/// The tabulated noise (`character-rendering.md` §6.9): a 256 × 256 table of
/// four octaves of [`noise`], normalized to 0–1 by its own minimum and
/// maximum, sampled with a mirrored fold and bilinear filtering.
#[derive(Debug, Clone)]
pub struct NoiseMap {
    cells: Vec<f32>,
}

impl NoiseMap {
    /// Builds the table.
    pub fn build() -> Self {
        // Matches original behaviour: frequencies 10, 20, 40, 80 with
        // amplitudes 3, 1.5, 0.75, 0.375; z = 0.5 × frequency.
        const OCTAVES: [(f64, f64); 4] = [(10.0, 3.0), (20.0, 1.5), (40.0, 0.75), (80.0, 0.375)];
        let n = MAP_SIZE as f64;
        let mut raw = Vec::with_capacity(MAP_SIZE * MAP_SIZE);
        for i in 0..MAP_SIZE {
            for j in 0..MAP_SIZE {
                let (x, y) = (i as f64 / n, j as f64 / n);
                let v: f64 = OCTAVES
                    .iter()
                    .map(|&(f, a)| a * noise(x * f, y * f, 0.5 * f))
                    .sum();
                raw.push(v);
            }
        }
        let (lo, hi) = raw
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        let span = if hi > lo { hi - lo } else { 1.0 };
        Self {
            cells: raw.iter().map(|v| ((v - lo) / span) as f32).collect(),
        }
    }

    /// Cell `(i, j)` (row `i` along x).
    fn cell(&self, i: usize, j: usize) -> f32 {
        self.cells[i.min(MAP_SIZE - 1) * MAP_SIZE + j.min(MAP_SIZE - 1)]
    }

    /// Samples the map at `(x, y)`; the result is in 0–1.
    pub fn sample(&self, x: f32, y: f32) -> f32 {
        let fold = |v: f32| {
            let v = v.abs() % 1.0;
            let t = if v < 0.5 {
                2.0 * v * MAP_SIZE as f32
            } else {
                MAP_SIZE as f32 - 2.0 * (v - 0.5) * MAP_SIZE as f32
            };
            t.min((MAP_SIZE - 1) as f32)
        };
        let (fx, fy) = (fold(x), fold(y));
        if !(fx.is_finite() && fy.is_finite()) {
            return 0.5;
        }
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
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

    #[test]
    fn noise_map_is_normalized_and_folded() {
        let m = noise_map();
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for i in 0..200 {
            let v = m.sample(i as f32 * 0.013, i as f32 * 0.029);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(lo >= 0.0 && hi <= 1.0, "{lo} {hi}");
        assert!(hi > lo);
        // Mirrored fold: x and 1 − x land on the same cell column.
        assert!((m.sample(0.2, 0.3) - m.sample(0.8, 0.3)).abs() < 1e-3);
        assert_eq!(m.sample(-0.2, 0.3), m.sample(0.2, 0.3));
    }

    #[test]
    #[allow(clippy::approx_constant)]
    fn zero_on_lattice_points_and_bounded() {
        assert_eq!(noise(1.0, 2.0, 3.0), 0.0);
        assert_eq!(noise01(0.0, 0.0, 0.0), 0.5);
        for i in 0..1000 {
            let t = f64::from(i) * 0.037;
            let n = noise(t, t * 1.3, 0.5);
            assert!((-1.0..=1.0).contains(&n), "{n}");
        }
        // Reference value of the 2002 implementation.
        assert!((noise(3.14, 42.0, 7.0) - 0.136_92).abs() < 1e-4);
    }
}
