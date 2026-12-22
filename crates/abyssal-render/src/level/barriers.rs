// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The strips that close the level above its top and below its floor: a
//! black area and the wall edge texture along it, drawn over the lit image.
//!
//! Rules: `docs/specs/level-rendering.md` §8.

use super::scene::{LevelBarriers, LevelVertex};

/// How close (world units) the view must come to the level's top or sea
/// floor before the strips are drawn (§8).
const REACH: f32 = 1024.0;
/// The black area starts this far beyond the level's end.
const BLACK_GAP: f32 = 60.0;
/// Divisor of the view width in the top strip's length (§8; the bottom one
/// uses the texture width).
const TOP_DIVISOR: i32 = 1024;

/// The view rectangle in world units (`world-rendering.md` §2.1): left,
/// top, and the size truncated to whole units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct View {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) size: [i32; 2],
}

/// The quads of this frame: black areas (solid) and strips (textured),
/// each as two triangles, in drawing order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct BarrierQuads {
    /// Vertices, six per quad.
    pub(super) vertices: Vec<LevelVertex>,
    /// Per quad: textured (else solid).
    pub(super) textured: Vec<bool>,
}

impl BarrierQuads {
    /// A quad over x0…x1 and `top`…`bottom` (world, Y up) with texture
    /// coordinates u 0…`u` and v `v[0]` at its top, `v[1]` at its bottom.
    /// A quad turned inside out is not drawn.
    fn push(
        &mut self,
        x: [f32; 2],
        top: f32,
        bottom: f32,
        texture: Option<(f32, [f32; 2])>,
        color: [f32; 4],
    ) {
        if top <= bottom || x[1] <= x[0] {
            return;
        }
        let (u, v) = texture.unwrap_or((0.0, [0.0; 2]));
        let at = |i: usize, row: usize| LevelVertex {
            position: [x[i], [top, bottom][row]],
            uv: [[0.0, u][i], v[row]],
            color,
        };
        self.vertices
            .extend([at(0, 0), at(1, 0), at(0, 1), at(0, 1), at(1, 0), at(1, 1)]);
        self.textured.push(texture.is_some());
    }
}

/// `value` rounded to a multiple of `step`, toward zero.
fn round_to_multiple(value: f32, step: f32) -> f32 {
    (value / step).trunc() * step
}

/// The quads for a view (§8). `texture` is the edge texture's size,
/// `color` the strips' colour.
pub(super) fn quads(
    b: &LevelBarriers,
    view: View,
    texture: [f32; 2],
    color: [f32; 4],
) -> BarrierQuads {
    let mut out = BarrierQuads::default();
    let [tw, th] = texture;
    if tw < 1.0 || th < 1.0 || view.size[0] <= 0 {
        return out;
    }
    const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    let view_bottom = view.top - view.size[1] as f32;
    let x0 = round_to_multiple(view.left - tw, tw);
    if view.top >= b.height - REACH {
        let tiles = (view.size[0] / TOP_DIVISOR + 4) as f32;
        let x = [x0, x0 + tiles * tw];
        out.push(x, view.top, b.height + BLACK_GAP, None, BLACK);
        // Upside down: the texture's outer (first) row faces the level.
        let low = b.height - b.outward;
        out.push(x, low + th, low, Some((tiles, [0.0, -1.0])), color);
    }
    if view_bottom < b.sea_floor_top + REACH {
        let tiles = (view.size[0] / tw as i32 + 4) as f32;
        let x = [x0, x0 + tiles * tw];
        out.push(
            x,
            b.bottom - BLACK_GAP,
            view_bottom - BLACK_GAP,
            None,
            BLACK,
        );
        let high = b.bottom + b.outward;
        out.push(x, high, high - th, Some((tiles, [0.0, 1.0])), color);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMBIENT: [f32; 4] = [0.1, 0.2, 0.3, 1.0];

    fn barriers() -> LevelBarriers {
        LevelBarriers {
            texture: 0,
            height: 60_000.0,
            sea_floor_top: -39_000.0,
            bottom: -40_000.0,
            outward: 128.0,
            color: [1.0; 4],
        }
    }

    fn view(x: f32, y: f32, zoom: f32) -> View {
        let size = [(1920.0 / zoom) as i32, (1080.0 / zoom) as i32];
        View {
            left: x - size[0] as f32 / 2.0,
            top: y + size[1] as f32 / 2.0,
            size,
        }
    }

    fn rects(q: &BarrierQuads) -> Vec<[f32; 4]> {
        q.vertices
            .as_chunks::<6>()
            .0
            .iter()
            .map(|v| {
                [
                    v[0].position[0],
                    v[0].position[1],
                    v[5].position[0],
                    v[5].position[1],
                ]
            })
            .collect()
    }

    /// The worked example of §8.
    #[test]
    fn top_barrier_example() {
        let q = quads(
            &barriers(),
            view(100_000.0, 59_800.0, 1.0),
            [4096.0, 512.0],
            AMBIENT,
        );
        assert_eq!(q.textured, vec![false, true]);
        let r = rects(&q);
        // x0 = the multiple of 4096 at or below 99 040 − 4096.
        let x0 = 23.0 * 4096.0;
        assert_eq!(r[0], [x0, 60_340.0, x0 + 20_480.0, 60_060.0]);
        assert_eq!(r[1], [x0, 60_384.0, x0 + 20_480.0, 59_872.0]);
        // Five repeats across; mirrored: v 0 → −1 downward.
        assert_eq!(q.vertices[6].uv, [0.0, 0.0]);
        assert_eq!(q.vertices[11].uv, [5.0, -1.0]);
        assert_eq!(q.vertices[6].color, AMBIENT);
        assert_eq!(q.vertices[0].color, [0.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn widths_at_zoom_a_tenth_differ() {
        let texture = [4096.0, 512.0];
        let top = quads(&barriers(), view(0.0, 59_000.0, 0.1), texture, AMBIENT);
        let r = rects(&top);
        assert_eq!(r[1][2] - r[1][0], 90_112.0);
        let bottom = quads(&barriers(), view(0.0, -39_000.0, 0.1), texture, AMBIENT);
        let r = rects(&bottom);
        assert_eq!(r[1][2] - r[1][0], 32_768.0);
        // Upright, its outer row on top.
        assert_eq!([r[1][1], r[1][3]], [-39_872.0, -40_384.0]);
        assert_eq!(bottom.vertices[6].uv, [0.0, 0.0]);
        assert_eq!(bottom.vertices[11].uv, [8.0, 1.0]);
    }

    #[test]
    fn nothing_far_from_both_ends_and_no_inverted_black() {
        let texture = [4096.0, 512.0];
        let far = quads(&barriers(), view(0.0, 10_000.0, 1.0), texture, AMBIENT);
        assert!(far.vertices.is_empty() && far.textured.is_empty());
        // Close to the top but still below it: only the strip.
        let below = quads(&barriers(), view(0.0, 58_900.0, 1.0), texture, AMBIENT);
        assert_eq!(below.textured, vec![true]);
    }

    #[test]
    fn multiples_round_toward_zero() {
        assert_eq!(round_to_multiple(5000.0, 4096.0), 4096.0);
        assert_eq!(round_to_multiple(-5000.0, 4096.0), -4096.0);
        assert_eq!(round_to_multiple(-4000.0, 4096.0), 0.0);
    }
}
