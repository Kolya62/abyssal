// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Obstructed vision: in a diving suit or with some afflictions the
//! controlled character sees only a stretched circle toward the cursor.
//!
//! Rules: `docs/specs/world-rendering.md` §5.2 step 1 (the circle), step 2
//! (a head poking through a wall).

use abyssal_render::world::{SceneSprite, WorldSprite};
use abyssal_sim::EntityId;
use abyssal_sim::sim::Simulation;

/// The texture of the visible area.
pub const TEXTURE: &str = "Content/Lights/visioncircle.png";

// Matches original behaviour: cursor offsets shorter than this keep the
// last direction; the area is stretched by offset ÷ 256 within limits that
// tighten with the obstruction; 20 % of the texture lies behind the
// character (§5.2).
const MIN_OFFSET: f32 = 20.0;
const FULL_OFFSET: f32 = 256.0;
const MIN_LENGTH: [f32; 2] = [3.5, 1.5];
const MAX_LENGTH: f32 = 10.0;
const WIDTH: [f32; 2] = [4.0, 1.25];
const BEHIND: f32 = 0.2;

/// Obstructed vision of the controlled character.
#[derive(Debug, Clone, Copy, Default)]
pub struct VisionView {
    /// Scene texture and its size in texels.
    texture: Option<(u32, [f32; 2])>,
    /// The last cursor offset long enough to give a direction.
    offset: [f32; 2],
}

impl VisionView {
    /// The view with its scene texture (without one nothing is hidden).
    pub fn new(texture: Option<(u32, [f32; 2])>) -> Self {
        Self {
            texture,
            offset: [0.0; 2],
        }
    }

    /// The visible area of `id` this frame, when its vision is obstructed;
    /// `at` is where it is drawn and `cursor` the cursor's world point.
    pub fn sprite(
        &mut self,
        sim: &Simulation,
        id: EntityId,
        at: [f32; 2],
        cursor: [f32; 2],
    ) -> Option<SceneSprite> {
        self.area(sim.obstructed_vision(id), at, cursor)
    }

    fn area(&mut self, amount: f32, at: [f32; 2], cursor: [f32; 2]) -> Option<SceneSprite> {
        let (texture, size) = self.texture?;
        if amount <= 0.0 {
            return None;
        }
        let d = [cursor[0] - at[0], cursor[1] - at[1]];
        if d[0].hypot(d[1]) > MIN_OFFSET {
            self.offset = d;
        }
        let lerp = |[a, b]: [f32; 2]| a + (b - a) * amount;
        let length = self.offset[0].hypot(self.offset[1]);
        let scale = [
            (length / FULL_OFFSET).clamp(lerp(MIN_LENGTH), MAX_LENGTH),
            lerp(WIDTH),
        ];
        // The part behind the character keeps its length however far the
        // area is stretched.
        let origin = [size[0] * BEHIND / scale[0], size[1] / 2.0];
        Some(SceneSprite {
            texture,
            sprite: WorldSprite {
                pivot: at,
                offset: [-origin[0] * scale[0], -origin[1] * scale[1]],
                size: [size[0] * scale[0], size[1] * scale[1]],
                // Clockwise on screen.
                rotation: (-self.offset[1]).atan2(self.offset[0]),
                light: 0.0,
                src: [0.0, 0.0, size[0], size[1]],
                color: [1.0; 4],
                body: 0.0,
                pad: [0.0; 3],
            },
        })
    }
}

/// Do the segments a–b and c–d cross?
pub fn segments_cross(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let side = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suit_leaves_an_oval_toward_the_cursor() {
        let mut v = VisionView::new(Some((4, [512.0, 512.0])));
        assert!(v.area(0.0, [0.0; 2], [500.0, 0.0]).is_none());
        // Obstruction 0.5, cursor near: 2.5 × 2.625 texture sizes, a fifth
        // of one texture (102 units) behind the character.
        let s = v
            .area(0.5, [10.0, 20.0], [310.0, 20.0])
            .expect("area")
            .sprite;
        assert_eq!(s.size, [1280.0, 1344.0]);
        assert!((s.offset[0] + 102.4).abs() < 1e-3);
        assert_eq!(s.offset[1], -672.0);
        assert_eq!(s.rotation, 0.0);
        // Far cursor: longer, the same part behind.
        let far = v.area(0.5, [0.0; 2], [1024.0, 0.0]).expect("area").sprite;
        assert_eq!(far.size[0], 2048.0);
        assert!((far.offset[0] + 102.4).abs() < 1e-3);
        // Up is a quarter turn counter-clockwise; a cursor on the character
        // keeps the direction.
        let up = v.area(0.5, [0.0; 2], [0.0, 300.0]).expect("area").sprite;
        assert!((up.rotation + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        let on = v.area(0.5, [0.0; 2], [5.0, 0.0]).expect("area").sprite;
        assert_eq!(on.rotation, up.rotation);
    }

    #[test]
    fn crossing_segments() {
        assert!(segments_cross(
            [0.0, 0.0],
            [0.0, 10.0],
            [-5.0, 5.0],
            [5.0, 5.0]
        ));
        assert!(!segments_cross(
            [0.0, 0.0],
            [0.0, 4.0],
            [-5.0, 5.0],
            [5.0, 5.0]
        ));
    }
}
