// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hull decals as quads of the main scene's back batch.
//!
//! Rules: `docs/specs/decals.md` §9 (texture, clipped source, top-left
//! position with origin (0, 0), no rotation or flip, uniform scale, colour
//! with the alpha applied, list order). The simulation's
//! [`DecalSnapshot`]s give everything but the texture; the scene's texture
//! index of every decal sprite is looked up once at load.

use abyssal_content::prefabs::SpriteDef;
use abyssal_content::prefabs::decals::DecalPrefabs;
use abyssal_render::world::{SceneSprite, WorldSprite};
use abyssal_sim::sim::decals::DecalSnapshot;

/// Registers a sprite's texture with the scene: its index and source rect.
type TextureLookup<'a> = dyn FnMut(&SpriteDef) -> Option<(u32, [f32; 4])> + 'a;

/// Scene texture index of every decal sprite, by prefab and sprite.
#[derive(Debug, Default, Clone)]
pub struct DecalViews {
    textures: Vec<Vec<Option<u32>>>,
}

impl DecalViews {
    /// Registers the decal sprites' textures with the scene (`texture`
    /// returns the scene texture index, `None` for a missing file).
    pub fn new(prefabs: &DecalPrefabs, texture: &mut TextureLookup<'_>) -> Self {
        Self {
            textures: prefabs
                .prefabs
                .iter()
                .map(|p| {
                    p.sprites
                        .iter()
                        .map(|s| texture(s).map(|(i, _)| i))
                        .collect()
                })
                .collect(),
        }
    }

    /// The quads of this frame's decals. `sub_origin` gives each
    /// submarine's drawn world position (§9.2: sub-local top-left plus the
    /// submarine's draw position); decals whose texture is missing are not
    /// drawn.
    pub fn sprites(
        &self,
        decals: &[DecalSnapshot],
        sub_origin: &dyn Fn(usize) -> [f32; 2],
    ) -> Vec<SceneSprite> {
        decals
            .iter()
            .filter_map(|d| {
                let texture = (*self.textures.get(d.prefab)?.get(d.sprite)?)?;
                let o = sub_origin(d.sub);
                let src = d.source.map(|v| v as f32);
                Some(SceneSprite {
                    texture,
                    sprite: WorldSprite {
                        pivot: [d.top_left[0] + o[0], d.top_left[1] + o[1]],
                        offset: [0.0, 0.0],
                        size: [src[2] * d.scale, src[3] * d.scale],
                        rotation: 0.0,
                        light: 0.0,
                        src,
                        color: d.color.map(|c| f32::from(c) / 255.0),
                        body: 0.0,
                        pad: [0.0; 3],
                    },
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_follow_the_snapshot() {
        let views = DecalViews {
            textures: vec![vec![Some(7), None]],
        };
        let snap = |sprite| DecalSnapshot {
            hull: abyssal_sim::EntityId(1),
            sub: 0,
            prefab: 0,
            sprite,
            source: [26, 36, 486, 300],
            top_left: [-500.0, 300.0],
            scale: 1.5,
            color: [255, 255, 255, 102],
        };
        let quads = views.sprites(&[snap(0), snap(1)], &|_| [10.0, 20.0]);
        assert_eq!(quads.len(), 1, "a missing texture is not drawn");
        let q = quads[0];
        assert_eq!(q.texture, 7);
        assert_eq!(q.sprite.pivot, [-490.0, 320.0]);
        assert_eq!(q.sprite.size, [729.0, 450.0]);
        assert_eq!(q.sprite.src, [26.0, 36.0, 486.0, 300.0]);
        assert_eq!(q.sprite.color[3], 0.4);
    }
}
