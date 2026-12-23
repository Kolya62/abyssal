// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A sprite list of the static scene on the graphics card. Of a whole
//! submarine and outpost only what the camera can see goes there: what is
//! left out would have been outside the picture, and neighbours that share
//! a texture then draw together.

use std::ops::Range;

use super::placement::{sprite_tag, sub_offset};
use super::{Camera, SceneSprite, WorldSprite};
use crate::GpuContext;

/// The visible part is chosen for a view this much larger than the
/// camera's (a share of its size), so that it lasts for several frames.
const MARGIN: f32 = 0.15;

/// Draws of consecutive sprites with one texture: texture, instances.
pub(super) type Runs = Vec<(u32, Range<u32>)>;

/// Texture runs of consecutive sprites, as instance ranges from `base`.
pub(super) fn texture_runs(textures: impl Iterator<Item = u32>, base: u32) -> Runs {
    let mut runs: Runs = Vec::new();
    for (i, texture) in textures.enumerate() {
        let i = base + i as u32;
        match runs.last_mut() {
            Some((t, r)) if *t == texture => r.end = i + 1,
            _ => runs.push((texture, i..i + 1)),
        }
    }
    runs
}

/// A world rectangle: left, bottom, right, top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct View([f32; 4]);

impl View {
    /// What `camera` shows on a screen of `size`.
    pub fn of(camera: &Camera, size: (u32, u32)) -> Self {
        let zoom = camera.zoom.max(1e-6);
        let mut half = [size.0 as f32 / 2.0 / zoom, size.1 as f32 / 2.0 / zoom];
        if camera.rotation != 0.0 {
            half = [half[0].hypot(half[1]); 2];
        }
        let [x, y] = camera.position;
        Self([x - half[0], y - half[1], x + half[0], y + half[1]])
    }

    fn grown(self) -> Self {
        let [l, b, r, t] = self.0;
        let (dx, dy) = ((r - l) * MARGIN, (t - b) * MARGIN);
        Self([l - dx, b - dy, r + dx, t + dy])
    }

    fn holds(&self, other: &Self) -> bool {
        let (a, b) = (self.0, other.0);
        a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
    }

    pub fn touches(&self, p: [f32; 2], reach: f32) -> bool {
        let [l, b, r, t] = self.0;
        p[0] + reach >= l && p[0] - reach <= r && p[1] + reach >= b && p[1] - reach <= t
    }
}

/// How far a sprite reaches from its pivot, however it is turned; infinite
/// for sprites a body moves about.
fn reach(s: &WorldSprite) -> f32 {
    if s.body != 0.0 {
        return f32::INFINITY;
    }
    let x = s.offset[0].abs().max((s.offset[0] + s.size[0]).abs());
    let y = s.offset[1].abs().max((s.offset[1] + s.size[1]).abs());
    let r = x.hypot(y);
    // Broken numbers are for the graphics card to judge.
    if r.is_finite() { r } else { f32::INFINITY }
}

/// An uploaded sprite list and what is seen of it now.
#[derive(Debug)]
pub(super) struct SceneList {
    sprites: Vec<SceneSprite>,
    reach: Vec<f32>,
    /// Sprite batch depths, back to front (empty: none).
    depths: Vec<f32>,
    buffer: Option<wgpu::Buffer>,
    /// The visible sprites: their draws and depths.
    runs: Runs,
    seen_depths: Vec<f32>,
    seen: usize,
    /// The view and the submarines' places they were chosen for.
    chosen: Option<(View, Vec<[f32; 2]>)>,
}

impl SceneList {
    /// A list with room for all its `sprites`; `depths` (one per sprite, or
    /// none) go with them.
    pub fn new(gpu: &GpuContext, label: &str, sprites: &[SceneSprite], depths: &[f32]) -> Self {
        let buffer = (!sprites.is_empty()).then(|| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of_val(sprites).max(size_of::<WorldSprite>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self {
            sprites: sprites.to_vec(),
            reach: sprites.iter().map(|s| reach(&s.sprite)).collect(),
            depths: if depths.len() == sprites.len() {
                depths.to_vec()
            } else {
                Vec::new()
            },
            buffer,
            runs: Vec::new(),
            seen_depths: Vec::new(),
            seen: 0,
            chosen: None,
        }
    }

    /// Chooses what `view` shows with the submarines moved by `offsets`.
    pub fn choose(&mut self, gpu: &GpuContext, view: &View, offsets: &[[f32; 2]]) {
        if let Some((v, o)) = &self.chosen
            && v.holds(view)
            && o == offsets
        {
            return;
        }
        let Some(buffer) = &self.buffer else { return };
        let view = view.grown();
        let kept = visible(&self.sprites, &self.reach, &view, offsets);
        self.runs = texture_runs(kept.iter().map(|&i| self.sprites[i].texture), 0);
        self.seen_depths = if self.depths.is_empty() {
            Vec::new()
        } else {
            kept.iter().map(|&i| self.depths[i]).collect()
        };
        self.seen = kept.len();
        let data: Vec<WorldSprite> = kept.iter().map(|&i| self.sprites[i].sprite).collect();
        if !data.is_empty() {
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&data));
        }
        self.chosen = Some((view, offsets.to_vec()));
    }

    /// The instances and their draws.
    pub fn drawn(&self) -> (Option<&wgpu::Buffer>, &[(u32, Range<u32>)]) {
        (self.buffer.as_ref(), &self.runs)
    }

    /// How many sprites are drawn.
    pub fn len(&self) -> usize {
        self.seen
    }

    /// The depths of the drawn sprites; `None` when the list has none.
    pub fn depths(&self) -> Option<&[f32]> {
        (!self.depths.is_empty() || self.sprites.is_empty()).then_some(&self.seen_depths)
    }
}

/// The indices of the sprites that `view` may show, in order.
fn visible(
    sprites: &[SceneSprite],
    reach: &[f32],
    view: &View,
    offsets: &[[f32; 2]],
) -> Vec<usize> {
    std::iter::zip(sprites, reach)
        .enumerate()
        .filter(|(_, (s, r))| {
            let o = sub_offset(offsets, sprite_tag(&s.sprite));
            let p = [s.sprite.pivot[0] + o[0], s.sprite.pivot[1] + o[1]];
            !p[0].is_finite() || !p[1].is_finite() || view.touches(p, **r)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The draws of instances `from..to`, cut at both ends. `cursor` remembers
/// where the last call ended: calls go from the front to the back.
pub(super) fn runs_between(
    runs: &[(u32, Range<u32>)],
    cursor: &mut usize,
    from: usize,
    to: usize,
) -> Runs {
    let (from, to) = (from as u32, to as u32);
    while runs.get(*cursor).is_some_and(|(_, r)| r.end <= from) {
        *cursor += 1;
    }
    runs[*cursor..]
        .iter()
        .take_while(|(_, r)| r.start < to)
        .map(|(t, r)| (*t, r.start.max(from)..r.end.min(to)))
        .filter(|(_, r)| !r.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(x: f32, texture: u32, sub: f32, body: f32) -> SceneSprite {
        SceneSprite {
            texture,
            sprite: WorldSprite {
                pivot: [x, 0.0],
                offset: [-10.0, -10.0],
                size: [20.0, 20.0],
                rotation: 0.7,
                light: 0.0,
                src: [0.0; 4],
                color: [1.0; 4],
                body,
                pad: [0.0, sub, 0.0],
            },
        }
    }

    fn camera(x: f32, rotation: f32) -> Camera {
        Camera {
            position: [x, 0.0],
            zoom: 2.0,
            rotation,
        }
    }

    /// 200 × 100 pixels at zoom 2 show 100 × 50 units.
    const SIZE: (u32, u32) = (200, 100);

    #[test]
    fn only_what_the_camera_can_see_is_kept() {
        let sprites = [
            sprite(-80.0, 0, 0.0, 0.0),
            sprite(-60.0, 0, 0.0, 0.0),
            sprite(0.0, 1, 0.0, 0.0),
            sprite(300.0, 2, 0.0, 0.0),
            // Moved by a body: it may be anywhere.
            sprite(300.0, 2, 0.0, 1.0),
            // Its submarine brings it here.
            sprite(300.0, 2, 1.0, 0.0),
        ];
        let reach: Vec<f32> = sprites.iter().map(|s| reach(&s.sprite)).collect();
        let view = View::of(&camera(0.0, 0.0), SIZE);
        assert_eq!(
            visible(&sprites, &reach, &view, &[[-300.0, 0.0]]),
            [1, 2, 4, 5]
        );
        assert_eq!(visible(&sprites, &reach, &view, &[]), [1, 2, 4]);
        // A turned camera sees as far as its corners.
        let turned = View::of(&camera(0.0, 0.1), SIZE);
        assert!(turned.holds(&view) && !view.holds(&turned));
    }

    #[test]
    fn a_grown_view_lasts_while_the_camera_moves_a_little() {
        let grown = View::of(&camera(0.0, 0.0), SIZE).grown();
        assert!(grown.holds(&View::of(&camera(14.0, 0.0), SIZE)));
        assert!(!grown.holds(&View::of(&camera(16.0, 0.0), SIZE)));
    }

    #[test]
    fn neighbours_with_one_texture_draw_together() {
        assert_eq!(
            texture_runs([4, 4, 7, 4].into_iter(), 10),
            [(4, 10..12), (7, 12..13), (4, 13..14)]
        );
        let runs = texture_runs([4, 4, 4, 7, 7, 9].into_iter(), 0);
        let mut cursor = 0;
        assert_eq!(runs_between(&runs, &mut cursor, 0, 2), [(4, 0..2)]);
        assert_eq!(runs_between(&runs, &mut cursor, 2, 2), []);
        assert_eq!(
            runs_between(&runs, &mut cursor, 2, 6),
            [(4, 2..3), (7, 3..5), (9, 5..6)]
        );
        assert_eq!(runs_between(&runs, &mut cursor, 6, 6), []);
    }
}
