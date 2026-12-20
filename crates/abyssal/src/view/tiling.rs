// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tiled sprite drawing: the texture repeats over a target size, never
//! stretched, cut in whole texels at the start and the end.
//! Rules: `docs/specs/map-entity-prefabs.md` §2.8.

/// One drawn piece of a tiled sprite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slice {
    /// Top-left inside the target area (screen axes, Y down).
    pub pos: [f32; 2],
    /// Source rectangle in texels (negative size = mirrored).
    pub src: [f32; 4],
    /// Drawn size.
    pub size: [f32; 2],
}

/// Most slices one tiled draw may produce (guards against tiny textures on
/// huge rectangles).
const MAX_SLICES: usize = 20_000;

/// Segments along one axis: (position, source offset, source length).
fn axis(target: f32, source: f32, k: f32, start: f32) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    if source <= 0.0 || k <= 0.0 || target <= 0.0 {
        return out;
    }
    let offset = (start / k) % source;
    let first = offset.trunc().max(0.0);
    let mut pos = 0.0;
    let mut src_off = first;
    let mut len = source - first;
    while pos < target && out.len() < MAX_SLICES {
        let remaining = target - pos;
        if len * k > remaining {
            // The overshoot in texels is truncated, so the last tile may
            // pass the edge by less than one scaled texel.
            len -= ((len * k - remaining) / k).trunc();
        }
        if len <= 0.0 {
            break;
        }
        out.push((pos, src_off, len));
        pos += len * k;
        src_off = 0.0;
        len = source;
    }
    out
}

/// Tiles `src` (texels) over `target` with texture scale `k`, start offset
/// `start` (screen pixels) and flips.
pub fn tiled(
    target: [f32; 2],
    src: [f32; 4],
    k: [f32; 2],
    start: [f32; 2],
    flip: [bool; 2],
) -> Vec<Slice> {
    let xs = axis(target[0], src[2], k[0], start[0]);
    let ys = axis(target[1], src[3], k[1], start[1]);
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for &(x, sx, lx) in &xs {
        for &(y, sy, ly) in &ys {
            if out.len() >= MAX_SLICES {
                return out;
            }
            let size = [lx * k[0], ly * k[1]];
            let mut pos = [x, y];
            let mut s = [src[0] + sx, src[1] + sy, lx, ly];
            if flip[0] {
                pos[0] = target[0] - x - size[0];
                s[0] += lx;
                s[2] = -lx;
            }
            if flip[1] {
                pos[1] = target[1] - y - size[1];
                s[1] += ly;
                s[3] = -ly;
            }
            out.push(Slice { pos, src: s, size });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_partial_tiles() {
        let s = tiled(
            [64.0, 32.0],
            [0.0, 0.0, 32.0, 32.0],
            [1.0, 1.0],
            [0.0; 2],
            [false; 2],
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].pos, [32.0, 0.0]);
        let s = tiled(
            [40.0, 32.0],
            [0.0, 0.0, 32.0, 32.0],
            [1.0, 1.0],
            [0.0; 2],
            [false; 2],
        );
        assert_eq!(s[1].src, [0.0, 0.0, 8.0, 32.0]);
        assert_eq!(s[1].size, [8.0, 32.0]);
    }

    #[test]
    fn start_offset_scale_and_flip() {
        let s = tiled(
            [32.0, 16.0],
            [10.0, 0.0, 16.0, 16.0],
            [1.0, 1.0],
            [4.5, 0.0],
            [false; 2],
        );
        // First tile cut by the whole-texel offset (4).
        assert_eq!(s[0].src, [14.0, 0.0, 12.0, 16.0]);
        assert_eq!(s[1].pos, [12.0, 0.0]);
        let s = tiled(
            [48.0, 16.0],
            [0.0, 0.0, 16.0, 16.0],
            [2.0, 1.0],
            [0.0; 2],
            [true, false],
        );
        assert_eq!(s.len(), 2);
        // Mirrored: the first slice sits at the right end.
        assert_eq!(s[0].pos, [16.0, 0.0]);
        assert_eq!(s[0].src, [16.0, 0.0, -16.0, 16.0]);
        assert_eq!(s[1].size, [16.0, 16.0]);
        // The last tile's overshoot is truncated in texels: 4 texels × 3
        // pass a 10-pixel target by 2 pixels (less than one scaled texel).
        let s = tiled(
            [10.0, 4.0],
            [0.0, 0.0, 4.0, 4.0],
            [3.0, 1.0],
            [0.0; 2],
            [false; 2],
        );
        assert_eq!(s.iter().map(|t| t.src[2]).collect::<Vec<_>>(), vec![4.0]);
        let s = tiled(
            [14.0, 4.0],
            [0.0, 0.0, 4.0, 4.0],
            [3.0, 1.0],
            [0.0; 2],
            [false; 2],
        );
        assert_eq!(
            s.iter().map(|t| t.src[2]).collect::<Vec<_>>(),
            vec![4.0, 1.0]
        );
    }
}
