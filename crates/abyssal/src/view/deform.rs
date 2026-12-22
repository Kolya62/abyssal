// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Sprite deformations of character limbs.
//!
//! Rules: docs/specs/character-rendering.md §6.3–6.10 (grids, multipliers,
//! updates, combination); the noise map of §6.9 is
//! [`abyssal_core::perlin::NoiseMap`]. The grids are small (at most
//! 15×15) and change once per tick; the GPU interpolates them per vertex.

use abyssal_content::characters::appearance::{DeformBlend, DeformKind, DeformParams};
use abyssal_core::perlin::NoiseMap;
use abyssal_core::random::{GameRng, range_f32};

/// Inputs of a joint bend for one side (§6.7): right, left, up, down.
#[derive(Debug, Clone, Copy, PartialEq)]
struct BendSide {
    angle: f32,
    reference: [f32; 2],
}

const SIDE_DEFAULTS: [[f32; 2]; 4] = [[1.0, 0.5], [0.0, 0.5], [0.5, 0.0], [0.5, 1.0]];

/// A deformation instance with its state.
#[derive(Debug, Clone)]
pub struct Deformation {
    /// Parameters.
    pub params: DeformParams,
    phase: f32,
    /// Noise offset φ.
    noise_offset: f32,
    /// The current grid (rows of `resolution[0]` points).
    grid: Vec<[f32; 2]>,
    /// Custom grid with columns reversed (used while flipped).
    flipped: Vec<[f32; 2]>,
    sides: [BendSide; 4],
    /// Deformable sprite size the joint bend was set up with.
    bend_size: [f32; 2],
}

/// Bilinear resize of a grid (`custom` rows, mismatched resolutions).
pub fn resize(src: &[Vec<[f32; 2]>], w: usize, h: usize) -> Vec<[f32; 2]> {
    let old_h = src.len();
    let old_w = src.iter().map(Vec::len).max().unwrap_or(0);
    if old_h == 0 || old_w == 0 {
        return vec![[0.0; 2]; w * h];
    }
    let at = |x: usize, y: usize| {
        let row = &src[y.min(old_h - 1)];
        row.get(x.min(row.len().saturating_sub(1)))
            .copied()
            .unwrap_or([0.0; 2])
    };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let sx = if w > 1 {
                x as f32 / (w - 1) as f32 * (old_w - 1) as f32
            } else {
                0.0
            };
            let sy = if h > 1 {
                y as f32 / (h - 1) as f32 * (old_h - 1) as f32
            } else {
                0.0
            };
            let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            let mix = |a: [f32; 2], b: [f32; 2], t: f32| {
                [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
            };
            let top = mix(at(x0, y0), at(x0 + 1, y0), fx);
            let bottom = mix(at(x0, y0 + 1), at(x0 + 1, y0 + 1), fx);
            out.push(mix(top, bottom, fy));
        }
    }
    out
}

fn rows_of(grid: &[[f32; 2]], w: usize) -> Vec<Vec<[f32; 2]>> {
    grid.chunks(w.max(1)).map(<[_]>::to_vec).collect()
}

/// The inflate grid (§6.6): pushes outward, the offset growing fastest near
/// the centre and levelling off at r = 1 (length at most 0.5). Both axes are
/// normalized by the x resolution (original quirk).
pub fn inflate_grid(res: [usize; 2]) -> Vec<[f32; 2]> {
    let div = (res[0].max(2) - 1) as f32;
    let mut out = Vec::with_capacity(res[0] * res[1]);
    for y in 0..res[1] {
        for x in 0..res[0] {
            let c = [x as f32 / div - 0.5, y as f32 / div - 0.5];
            let len = (c[0] * c[0] + c[1] * c[1]).sqrt();
            if len == 0.0 {
                out.push([0.0; 2]);
                continue;
            }
            // value = (c / r) · t(2 − t) with r = 2|c|: the direction has
            // length 0.5 (§6.6).
            let r = 2.0 * len;
            let t = r.min(1.0);
            let k = t * (2.0 - t) / r;
            out.push([c[0] * k, c[1] * k]);
        }
    }
    out
}

/// Below this squared length a pushed point is back in its place.
const SETTLED: f32 = 0.000_001;

fn clamp_length(v: [f32; 2], max: f32) -> [f32; 2] {
    let l = v[0].hypot(v[1]);
    if l > max && l > 0.0 {
        [v[0] / l * max, v[1] / l * max]
    } else {
        v
    }
}

impl Deformation {
    /// A new instance; random phases come from `rng` (the unsynced stream).
    pub fn new(params: &DeformParams, rng: &mut impl GameRng, noise: &NoiseMap) -> Self {
        let res = params.resolution;
        let mut d = Self {
            params: params.clone(),
            phase: 0.0,
            noise_offset: 0.0,
            grid: vec![[0.0; 2]; res[0] * res[1]],
            flipped: Vec::new(),
            sides: SIDE_DEFAULTS.map(|reference| BendSide {
                angle: 0.0,
                reference,
            }),
            bend_size: [1.0, 1.0],
        };
        match &params.kind {
            DeformKind::Inflate { .. } => {
                d.grid = inflate_grid(res);
                d.phase = range_f32(rng, 0.0, std::f32::consts::TAU);
            }
            DeformKind::Custom { rows, .. } => {
                d.grid = resize(rows, res[0], res[1]);
                d.flipped = d
                    .grid
                    .chunks(res[0])
                    .flat_map(|row| row.iter().rev().copied())
                    .collect();
                d.phase = range_f32(rng, 0.0, std::f32::consts::TAU);
            }
            DeformKind::Noise { .. } => {
                d.noise_offset = range_f32(rng, 0.0, 255.0);
                d.rebuild_noise(noise);
            }
            DeformKind::JointBend | DeformKind::Positional { .. } => {}
        }
        d
    }

    fn rebuild_noise(&mut self, noise: &NoiseMap) {
        let DeformKind::Noise { frequency, .. } = self.params.kind else {
            return;
        };
        let res = self.params.resolution;
        let div = (res[0].max(2) - 1) as f32;
        let phi = self.noise_offset;
        self.grid = (0..res[1])
            .flat_map(|y| (0..res[0]).map(move |x| (x, y)))
            .map(|(x, y)| {
                let nx = x as f32 / div * frequency;
                let ny = y as f32 / div * frequency;
                [
                    noise.sample(nx + phi, ny + phi) - 0.5,
                    noise.sample(ny - phi, nx - phi) - 0.5,
                ]
            })
            .collect();
    }

    /// Sets one joint's bend input (§6.7 steps 3–4): `anchor` in sim units
    /// (Y up, as the joint holds it now), `angle` in radians, `origin` the
    /// limb's pixel origin, `size` its deformable sprite size.
    pub fn set_bend(&mut self, anchor: [f32; 2], angle: f32, origin: [f32; 2], size: [f32; 2]) {
        self.bend_size = size;
        let p = [
            (100.0 * anchor[0] + origin[0]) / size[0].max(f32::EPSILON),
            (-100.0 * anchor[1] + origin[1]) / size[1].max(f32::EPSILON),
        ];
        let side = if anchor[0].abs() > anchor[1].abs() {
            if anchor[0] > 0.0 { 0 } else { 1 }
        } else if anchor[1] > 0.0 {
            2
        } else {
            3
        };
        let max = self.params.max_rotation.to_radians();
        self.sides[side] = BendSide {
            angle: angle.clamp(-max, max),
            reference: p,
        };
    }

    /// Whether this is a joint bend.
    pub fn is_bend(&self) -> bool {
        self.params.kind == DeformKind::JointBend
    }

    /// `usemovementsine`: the phase follows the walk cycle and the
    /// deformation is not updated (§6.10).
    pub fn set_movement_phase(&mut self, walk_pos: f32) {
        let f = match self.params.kind {
            DeformKind::Inflate { frequency, .. }
            | DeformKind::Custom { frequency, .. }
            | DeformKind::Noise { frequency, .. } => frequency,
            _ => 0.0,
        };
        self.phase = (walk_pos * f + std::f32::consts::PI * self.params.sine_offset)
            .rem_euclid(std::f32::consts::TAU);
    }

    /// One update with `dt` (§6.6–6.8).
    pub fn update(&mut self, dt: f32, noise: &NoiseMap) {
        match self.params.kind {
            DeformKind::Inflate { frequency, .. } | DeformKind::Custom { frequency, .. } => {
                self.phase = (self.phase + dt * frequency).rem_euclid(std::f32::consts::TAU);
            }
            DeformKind::Noise { change_speed, .. } => {
                if change_speed > 0.0 {
                    self.noise_offset = (self.noise_offset + dt * change_speed / 100.0) % 1.0;
                    self.rebuild_noise(noise);
                }
            }
            DeformKind::JointBend => self.rebuild_bend(),
            // Nothing pushes limb deformations: their grid stays zero.
            DeformKind::Positional { recover, .. } => {
                if recover <= 0.0 {
                    return;
                }
                for v in &mut self.grid {
                    if v[0] * v[0] + v[1] * v[1] < SETTLED {
                        *v = [0.0; 2];
                        continue;
                    }
                    let back = clamp_length(*v, recover);
                    *v = [v[0] - back[0] * dt, v[1] - back[1] * dt];
                }
            }
        }
    }

    /// Pushes the grid at `at` (0–1 over the sprite) by `amount` (sprite
    /// sizes, y down), for `dt` seconds (`level-objects.md` §6.3); nothing
    /// outside the sprite.
    pub fn push(&mut self, at: [f32; 2], amount: [f32; 2], dt: f32) {
        let DeformKind::Positional {
            falloff,
            max,
            reaction,
            ..
        } = self.params.kind
        else {
            return;
        };
        let res = self.params.resolution;
        // Truncated: a little outside counts as the first point.
        let index = [0, 1].map(|k| (at[k] * (res[k] - 1) as f32) as i32);
        if (0..2).any(|k| index[k] < 0 || index[k] >= res[k] as i32) {
            return;
        }
        let amount = clamp_length(amount, max);
        for (i, v) in self.grid.iter_mut().enumerate() {
            let p = [(i % res[0]) as i32, (i / res[0]) as i32];
            let d = [0, 1].map(|k| (p[k] - index[k]) as f32 / (res[k] as f32 * 0.5));
            let share = (1.0 - d[0].hypot(d[1]) * falloff).clamp(0.0, 1.0);
            let step = clamp_length(
                [amount[0] * share - v[0], amount[1] * share - v[1]],
                reaction,
            );
            *v = [v[0] + step[0] * dt, v[1] + step[1] * dt];
        }
    }

    /// Whether triggerers push it.
    pub fn is_pushed(&self) -> bool {
        matches!(self.params.kind, DeformKind::Positional { .. })
    }

    fn rebuild_bend(&mut self) {
        let res = self.params.resolution;
        let strength = self.params.strength;
        let s = self.bend_size;
        let mut grid = vec![[0.0; 2]; res[0] * res[1]];
        for y in 0..res[1] {
            for x in 0..res[0] {
                let n = [
                    x as f32 / (res[0] - 1) as f32,
                    y as f32 / (res[1] - 1) as f32,
                ];
                let mut sum = [0.0f32; 2];
                for (i, side) in self.sides.iter().enumerate() {
                    if side.angle.abs() <= 0.001 {
                        continue;
                    }
                    let w = match i {
                        0 => 2.0 * (n[0] - 0.5),
                        1 => 2.0 * (0.5 - n[0]),
                        2 => 2.0 * (0.5 - n[1]),
                        _ => 2.0 * (n[1] - 0.5),
                    };
                    if w <= 0.0 {
                        continue;
                    }
                    let a = side.angle * w * strength;
                    let (sin, cos) = a.sin_cos();
                    let d = [n[0] - side.reference[0], n[1] - side.reference[1]];
                    let rotated = [
                        side.reference[0] + d[0] * cos - d[1] * sin,
                        side.reference[1] + d[0] * sin + d[1] * cos,
                    ];
                    let mut off = [rotated[0] - n[0], rotated[1] - n[1]];
                    if i < 2 {
                        off[0] *= s[1] / s[0].max(f32::EPSILON);
                    } else {
                        off[1] *= s[0] / s[1].max(f32::EPSILON);
                    }
                    sum[0] += off[0];
                    sum[1] += off[1];
                }
                grid[y * res[0] + x] = sum;
            }
        }
        self.grid = grid;
    }

    /// The grid to use and its multiplier (§6.6–6.8). `back`: the phase of
    /// a custom sine runs backwards (§7.2).
    fn grid(&self, flipped: bool, back: bool) -> (&[[f32; 2]], f32) {
        let strength = self.params.strength;
        match self.params.kind {
            DeformKind::Inflate { frequency, scale } => {
                let k = if frequency <= 0.0 {
                    scale
                } else {
                    (self.phase.sin() + 1.0) / 2.0 * scale
                };
                (&self.grid, k * strength)
            }
            DeformKind::Custom {
                frequency,
                amplitude,
                ..
            } => {
                let k = if frequency <= 0.0 {
                    amplitude
                } else {
                    (if back { -self.phase } else { self.phase }).sin() * amplitude
                };
                let grid = if flipped && !self.flipped.is_empty() {
                    &self.flipped
                } else {
                    &self.grid
                };
                (grid, k * strength)
            }
            DeformKind::Noise { amplitude, .. } => (&self.grid, amplitude * strength),
            DeformKind::JointBend | DeformKind::Positional { .. } => (&self.grid, 1.0),
        }
    }
}

/// Combines active deformations into one offset grid in source pixels
/// (§6.5). Mismatched resolutions are all reduced to the smallest (by
/// x + y); returns the resolution and whether they mismatched.
pub fn combine(
    defs: &[&Deformation],
    size: [f32; 2],
    flipped: bool,
) -> ([usize; 2], Vec<[f32; 2]>, bool) {
    blend(defs, size, flipped, false)
}

/// [`combine`] for the deformable glow of a limb that faces left (§7.2).
/// The original turns the glow by half a turn and flips it upside down
/// instead of mirroring it, and bends it before that: a custom grid has its
/// rows and its sine reversed for it, the others do not. Seen from a
/// mirrored mesh, the grid is the opposite of the one half a turn away.
pub fn combine_glow_left(
    defs: &[&Deformation],
    size: [f32; 2],
    flipped: bool,
) -> ([usize; 2], Vec<[f32; 2]>) {
    let (res, mut grid, _) = blend(defs, size, flipped, true);
    grid.reverse();
    grid.iter_mut().flatten().for_each(|v| *v = -*v);
    (res, grid)
}

fn blend(
    defs: &[&Deformation],
    size: [f32; 2],
    flipped: bool,
    glow_left: bool,
) -> ([usize; 2], Vec<[f32; 2]>, bool) {
    let Some(first) = defs.first() else {
        return ([0, 0], Vec::new(), false);
    };
    let mut res = first.params.resolution;
    let mut mismatch = false;
    for d in defs {
        if d.params.resolution != res {
            mismatch = true;
            if d.params.resolution[0] + d.params.resolution[1] < res[0] + res[1] {
                res = d.params.resolution;
            }
        }
    }
    let mut out = vec![[0.0f32; 2]; res[0] * res[1]];
    for d in defs {
        let (grid, k) = d.grid(flipped, glow_left);
        let resized;
        let grid = if d.params.resolution == res {
            grid
        } else {
            resized = resize(&rows_of(grid, d.params.resolution[0]), res[0], res[1]);
            &resized
        };
        let reversed = glow_left && matches!(d.params.kind, DeformKind::Custom { .. });
        for (i, g) in grid.iter().enumerate() {
            let (x, y) = (i % res[0], i / res[0]);
            let y = if reversed { res[1] - 1 - y } else { y };
            let Some(r) = out.get_mut(y * res[0] + x) else {
                break;
            };
            match d.params.blend {
                DeformBlend::Override => *r = [g[0] * size[0] * k, g[1] * size[1] * k],
                DeformBlend::Add => {
                    r[0] += g[0] * size[0] * k;
                    r[1] += g[1] * size[1] * k;
                }
                DeformBlend::Multiply => {
                    r[0] *= g[0] * k;
                    r[1] *= g[1] * k;
                }
            }
        }
    }
    (res, out, mismatch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;

    fn params(kind: DeformKind, res: [usize; 2]) -> DeformParams {
        DeformParams {
            type_name: String::new(),
            kind,
            resolution: res,
            strength: 1.0,
            blend: DeformBlend::Add,
            max_rotation: 90.0,
            sync: -1,
            use_movement_sine: false,
            sine_offset: 0.0,
            stop_when_host_is_dead: false,
            only_in_water: false,
        }
    }

    /// `level-objects.md` §6.3: what goes through a plant bends it that
    /// way, far points less, and it straightens again.
    #[test]
    fn a_pushed_grid_bends_and_recovers() {
        let kind = DeformKind::Positional {
            falloff: 1.0,
            max: 0.5,
            reaction: 10.0,
            recover: 0.5,
        };
        let mut rng = MtRandom::from_u32(1);
        let noise = abyssal_core::perlin::noise_map();
        let mut d = Deformation::new(&params(kind, [5, 5]), &mut rng, noise);
        // Outside the sprite nothing happens.
        d.push([1.6, 0.5], [2.0, 0.0], 0.1);
        assert!(d.grid.iter().all(|v| *v == [0.0; 2]));
        // At its middle: 2 is cut to 0.5, a tenth of the way per 0.1 s.
        d.push([0.5, 0.5], [2.0, 0.0], 0.1);
        let middle = d.grid[2 * 5 + 2];
        assert!((middle[0] - 0.05).abs() < 1e-6 && middle[1] == 0.0);
        // Two points away: 1 − 2 ÷ 2.5 = a fifth of it.
        assert!((d.grid[2 * 5][0] - 0.01).abs() < 1e-6);
        assert_eq!(d.grid[0], [0.0; 2], "the corner is too far");
        for _ in 0..600 {
            d.update(0.1, noise);
        }
        assert!(d.grid.iter().all(|v| *v == [0.0; 2]));
    }

    #[test]
    fn inflate_worked_example() {
        // §15.3: 5×5, point (4, 2) → (0.5, 0); point (1, 2) → (−0.375, 0);
        // the corner ≈ (0.354, 0.354).
        let g = inflate_grid([5, 5]);
        let at = |x: usize, y: usize| g[y * 5 + x];
        assert!((at(4, 2)[0] - 0.5).abs() < 1e-6 && at(4, 2)[1].abs() < 1e-6);
        assert!((at(1, 2)[0] + 0.375).abs() < 1e-6);
        assert!((at(4, 4)[0] - 0.353_553_4).abs() < 1e-5);
        assert_eq!(at(2, 2), [0.0, 0.0]);
        // Scale 0.5, frequency 0, 128 px wide: the right-middle vertex moves
        // 32 px.
        let noise = abyssal_core::perlin::noise_map();
        let d = Deformation::new(
            &params(
                DeformKind::Inflate {
                    frequency: 0.0,
                    scale: 0.5,
                },
                [5, 5],
            ),
            &mut MtRandom::new(1).unwrap(),
            noise,
        );
        let (_, grid, _) = combine(&[&d], [128.0, 64.0], false);
        assert!((grid[2 * 5 + 4][0] - 32.0).abs() < 1e-4);
    }

    #[test]
    fn inflate_uses_x_resolution_for_both_axes() {
        let g = inflate_grid([3, 5]);
        // y = 4 → ny = 4 / 2 = 2: far outside, value length 0.5.
        let v = g[4 * 3 + 1];
        assert!((v[1] - 0.5).abs() < 1e-6);
    }

    /// The glow of a limb that faces left (§7.2): what pushes outward does
    /// the same, a swaying custom grid moves with its columns the other way
    /// round, a still one the opposite way.
    #[test]
    fn a_glow_facing_left_bends_its_own_way() {
        let noise = abyssal_core::perlin::noise_map();
        let mut rng = MtRandom::new(1).unwrap();
        let near = |a: &[[f32; 2]], b: &[[f32; 2]]| {
            a.iter()
                .zip(b)
                .all(|(a, b)| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4)
        };
        let inflate = DeformKind::Inflate {
            frequency: 0.0,
            scale: 0.5,
        };
        let d = Deformation::new(&params(inflate, [5, 5]), &mut rng, noise);
        let size = [128.0, 128.0];
        let (_, limb, _) = combine(&[&d], size, true);
        assert!(near(&combine_glow_left(&[&d], size, true).1, &limb));
        for (frequency, sign) in [(1.0, 1.0), (0.0, -1.0)] {
            let custom = DeformKind::Custom {
                frequency,
                amplitude: 1.0,
                rows: vec![vec![[0.1, 0.2], [0.3, 0.4]], vec![[0.5, 0.6], [0.7, 0.8]]],
            };
            let d = Deformation::new(&params(custom, [2, 2]), &mut rng, noise);
            let (_, unflipped, _) = combine(&[&d], size, false);
            let expected: Vec<_> = unflipped.iter().map(|v| v.map(|x| x * sign)).collect();
            assert!(near(&combine_glow_left(&[&d], size, true).1, &expected));
        }
    }

    #[test]
    fn custom_resize_and_flip() {
        let rows = vec![vec![[0.0, 0.0], [1.0, 2.0]], vec![[2.0, 0.0], [3.0, 2.0]]];
        let g = resize(&rows, 3, 2);
        assert_eq!(g[1], [0.5, 1.0]);
        let noise = abyssal_core::perlin::noise_map();
        let d = Deformation::new(
            &params(
                DeformKind::Custom {
                    frequency: 0.0,
                    amplitude: 2.0,
                    rows,
                },
                [2, 2],
            ),
            &mut MtRandom::new(1).unwrap(),
            noise,
        );
        let (grid, k) = d.grid(true, false);
        assert_eq!(k, 2.0);
        assert_eq!(grid[0], [1.0, 2.0], "columns reversed, values not negated");
    }

    #[test]
    fn blend_modes_and_mismatch() {
        let noise = abyssal_core::perlin::noise_map();
        let rng = &mut MtRandom::new(3).unwrap();
        let custom = |v: f32, res: usize, blend| {
            let mut p = params(
                DeformKind::Custom {
                    frequency: 0.0,
                    amplitude: 1.0,
                    rows: vec![vec![[v, v]; 2]; 2],
                },
                [res, res],
            );
            p.blend = blend;
            p
        };
        let a = Deformation::new(&custom(1.0, 2, DeformBlend::Add), rng, noise);
        let b = Deformation::new(&custom(0.5, 3, DeformBlend::Multiply), rng, noise);
        let (res, grid, mismatch) = combine(&[&a, &b], [10.0, 20.0], false);
        assert!(mismatch);
        assert_eq!(res, [2, 2]);
        assert_eq!(grid[0], [5.0, 10.0]);
    }

    #[test]
    fn joint_bend_moves_the_far_half_only() {
        let noise = abyssal_core::perlin::noise_map();
        let mut d = Deformation::new(
            &params(DeformKind::JointBend, [5, 5]),
            &mut MtRandom::new(1).unwrap(),
            noise,
        );
        // Anchor to the right: right bend about (1, 0.5).
        d.set_bend([0.2, 0.0], 0.5, [32.0, 32.0], [64.0, 64.0]);
        assert_eq!(d.sides[0].reference, [(20.0 + 32.0) / 64.0, 0.5]);
        d.update(1.0 / 60.0, noise);
        let (grid, k) = d.grid(false, false);
        assert_eq!(k, 1.0);
        assert_eq!(grid[2 * 5], [0.0, 0.0], "left half does not move");
        assert_ne!(grid[5 + 4], [0.0, 0.0]);
        // Clamped by maxrotation.
        d.params.max_rotation = 10.0;
        d.set_bend([0.2, 0.0], 1.0, [32.0, 32.0], [64.0, 64.0]);
        assert!((d.sides[0].angle - 10f32.to_radians()).abs() < 1e-6);
    }
}
