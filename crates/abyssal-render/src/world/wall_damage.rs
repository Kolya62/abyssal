// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Geometry of damageable walls on the CPU side: the wall's unrotated frame
//! in which `fs_wall` (`world.wgsl`) finds a pixel's section, and section
//! centres for the debug draw. The tests also check the damage shader's
//! per-pixel rule against a CPU reference of it.
//!
//! Rules: `docs/specs/world-rendering.md` §8.1, `docs/specs/wall-damage.md`
//! §7.5 and §12 (debug text position).

use super::WallView;

impl WallView {
    /// A world point in the wall's unrotated frame (the inverse of the
    /// sprites' rotation about [`WallView::center`]), as the shader does.
    pub fn to_unrotated(&self, world: [f32; 2]) -> [f32; 2] {
        let d = [world[0] - self.center[0], -(world[1] - self.center[1])];
        let (s, c) = (-self.rotation).sin_cos();
        let t = [d[0] * c - d[1] * s, d[0] * s + d[1] * c];
        [self.center[0] + t[0], self.center[1] - t[1]]
    }

    /// A point of the wall's unrotated frame back in the world.
    pub fn from_unrotated(&self, local: [f32; 2]) -> [f32; 2] {
        let t = [local[0] - self.center[0], -(local[1] - self.center[1])];
        let (s, c) = self.rotation.sin_cos();
        let d = [t[0] * c - t[1] * s, t[0] * s + t[1] * c];
        [self.center[0] + d[0], self.center[1] - d[1]]
    }

    /// The section (index from 0 within this wall) under a world point:
    /// the first whose extent along the wall's axis contains it.
    /// `sections` is the scene's whole section list.
    pub fn section_at(&self, sections: &[[f32; 2]], world: [f32; 2]) -> Option<usize> {
        let local = self.to_unrotated(world);
        let along = if self.horizontal > 0.5 {
            local[0]
        } else {
            local[1]
        };
        let own = sections.get(self.base as usize..(self.base + self.count) as usize)?;
        own.iter().position(|s| along >= s[0] && along <= s[1])
    }

    /// World centre of section `i` of this wall (on the wall's centre line).
    pub fn section_centre(&self, sections: &[[f32; 2]], i: usize) -> Option<[f32; 2]> {
        if i >= self.count as usize {
            return None;
        }
        let s = sections.get(self.base as usize + i)?;
        let mid = (s[0] + s[1]) / 2.0;
        let local = if self.horizontal > 0.5 {
            [mid, self.center[1]]
        } else {
            [self.center[0], mid]
        };
        Some(self.from_unrotated(local))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CPU reference of `fs_wall` for one pixel: `None` = discarded.
    fn damage_texel(stencil: [f32; 4], sprite: [f32; 4], ratio: f32) -> Option<[f32; 4]> {
        if ratio <= 0.0 {
            return Some(sprite);
        }
        let cutoff = 0.65 * ratio.clamp(0.0, 1.0);
        if stencil[3] < cutoff {
            return None;
        }
        let alpha = ((stencil[3] - cutoff) * 50.0).min(sprite[3]);
        let k = ((stencil[3] - 1.2 * cutoff) * 200.0).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * k;
        Some([
            mix(stencil[0], sprite[0]),
            mix(stencil[1], sprite[1]),
            mix(stencil[2], sprite[2]),
            alpha,
        ])
    }

    #[test]
    fn the_shader_follows_the_spec_formula() {
        let sprite = [0.5, 0.4, 0.3, 1.0];
        let stencil = [0.1, 0.1, 0.1, 0.5];
        // Undamaged: the plain sprite.
        assert_eq!(damage_texel(stencil, sprite, 0.0), Some(sprite));
        // Ratio 1: cutoff 0.65; stencil alpha 0.5 is a hole.
        assert_eq!(damage_texel(stencil, sprite, 1.0), None);
        // Ratio 0.5: cutoff 0.325, colour cutoff 0.39; alpha ≥ 1 → sprite
        // alpha; k = (0.5 − 0.39) × 200 > 1 → sprite colour.
        assert_eq!(damage_texel(stencil, sprite, 0.5), Some(sprite));
        // Near the hole edge the stencil colour shows and alpha fades.
        let edge = damage_texel([0.0, 0.0, 0.0, 0.33], sprite, 0.5).expect("kept");
        assert!((edge[3] - (0.33 - 0.325) * 50.0).abs() < 1e-5);
        assert_eq!(&edge[..3], &[0.0, 0.0, 0.0], "k = 0: stencil colour");
        // The shader source keeps these constants.
        let src = super::super::renderer::WORLD_SHADER;
        for needle in ["0.65 * clamp(ratio", "* 50.0", "1.2 * cutoff", "* 200.0"] {
            assert!(src.contains(needle), "{needle}");
        }
    }

    #[test]
    fn holes_grow_with_damage() {
        // A stencil with alphas spread like the install's (10/255..198/255):
        // the discarded share rises with the damage ratio and is zero
        // without damage.
        let alphas: Vec<f32> = (10..=198).map(|a| a as f32 / 255.0).collect();
        let holes = |ratio: f32| {
            alphas
                .iter()
                .filter(|&&a| damage_texel([0.0, 0.0, 0.0, a], [1.0; 4], ratio).is_none())
                .count()
        };
        let counts: Vec<usize> = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(holes).to_vec();
        assert_eq!(counts[0], 0);
        assert!(counts.windows(2).all(|w| w[0] < w[1]), "{counts:?}");
        assert!(
            counts[5] < alphas.len(),
            "some plating stays at full damage"
        );
    }

    fn wall(rotation: f32, horizontal: bool) -> WallView {
        WallView {
            center: [100.0, 50.0],
            rotation,
            horizontal: if horizontal { 1.0 } else { 0.0 },
            base: 1,
            count: 3,
            pad: [0; 2],
        }
    }

    #[test]
    fn sections_are_found_along_the_axis() {
        // Sections 0..40, 40..120, 120..200 along X (one foreign section
        // before them in the scene list).
        let sections = [[-5.0, 0.0], [0.0, 40.0], [40.0, 120.0], [120.0, 200.0]];
        let w = wall(0.0, true);
        assert_eq!(w.section_at(&sections, [10.0, 50.0]), Some(0));
        assert_eq!(w.section_at(&sections, [100.0, 60.0]), Some(1));
        assert_eq!(w.section_at(&sections, [199.0, 40.0]), Some(2));
        assert_eq!(w.section_at(&sections, [250.0, 50.0]), None);
        assert_eq!(w.section_centre(&sections, 1), Some([80.0, 50.0]));
        assert_eq!(w.section_centre(&sections, 3), None);
        // A wall turned 90° clockwise on screen: its X axis now points
        // down in world space (Y up).
        let turned = wall(std::f32::consts::FRAC_PI_2, true);
        let c = turned.section_centre(&sections, 1).expect("section");
        assert!(
            (c[0] - 100.0).abs() < 1e-3 && (c[1] - 70.0).abs() < 1e-3,
            "{c:?}"
        );
        assert_eq!(turned.section_at(&sections, c), Some(1));
        let back = turned.to_unrotated(turned.from_unrotated([13.0, 17.0]));
        assert!((back[0] - 13.0).abs() < 1e-3 && (back[1] - 17.0).abs() < 1e-3);
        // Vertical walls use Y.
        let v = wall(0.0, false);
        assert_eq!(v.section_at(&sections, [100.0, 130.0]), Some(2));
        assert_eq!(v.section_centre(&sections, 0), Some([100.0, 20.0]));
    }
}
