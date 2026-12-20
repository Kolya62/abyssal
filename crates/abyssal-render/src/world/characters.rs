// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Per-frame character draw lists (`docs/specs/character-rendering.md`
//! §2, §3, §6.2, §10.1).
//!
//! The client turns the simulation snapshot into a [`CharacterFrame`]; the
//! renderer only draws it. Character textures are not part of the static
//! [`WorldScene`](super::WorldScene): every frame names its textures in
//! [`CharacterFrame::textures`], and texture ids at or above
//! [`FRAME_TEXTURE_BASE`] index that list. The renderer keeps them cached by
//! path across frames and scene uploads (ADR 0015).

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use super::WorldSprite;

/// Texture ids from here on index [`CharacterFrame::textures`].
pub const FRAME_TEXTURE_BASE: u32 = 1 << 30;

/// How a character sprite is shaded ([`WorldSprite::pad`]`[1]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpriteMode {
    /// Texel × colour.
    Plain,
    /// Threshold tint through a tint mask (§5.4).
    TintMask,
    /// Colour × texel alpha (light map silhouettes, §10.1).
    Solid,
}

impl SpriteMode {
    /// The value stored in the instance.
    pub fn value(self) -> f32 {
        match self {
            Self::Plain => 0.0,
            Self::TintMask => 1.0,
            Self::Solid => 2.0,
        }
    }
}

/// A character sprite quad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterSprite {
    /// Texture id ([`FRAME_TEXTURE_BASE`] + index, or
    /// [`WHITE_TEXTURE`](super::WHITE_TEXTURE)).
    pub texture: u32,
    /// Tint mask texture for [`SpriteMode::TintMask`].
    pub mask: Option<u32>,
    /// Sprite batch depth (larger = further back).
    pub depth: f32,
    /// The quad; `pad[1]` holds the [`SpriteMode`].
    pub sprite: WorldSprite,
}

/// One deformable sprite mesh (§6.2), drawn as `cells.x × cells.y` quads.
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct MeshInstance {
    /// Body draw position (world, Y up).
    pub position: [f32; 2],
    /// Body draw rotation, radians, counter-clockwise.
    pub rotation: f32,
    /// 1 = the mirrored UV set.
    pub mirror: f32,
    /// Sprite scale per axis.
    pub scale: [f32; 2],
    /// Pixel origin in the source rect (already mirrored on flips).
    pub origin: [f32; 2],
    /// Source rect in texels.
    pub src: [f32; 4],
    /// Colour, straight alpha.
    pub color: [f32; 4],
    /// Mesh cells per axis.
    pub cells: [f32; 2],
    /// Deformation grid resolution per axis (0 = no deformation).
    pub grid_res: [f32; 2],
    /// First grid point in [`CharacterFrame::grids`].
    pub grid_base: f32,
    /// [`SpriteMode`] value (plain or solid).
    pub mode: f32,
    /// Padding.
    pub pad: [f32; 2],
}

/// A deformable mesh with its texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeformMesh {
    /// Texture id.
    pub texture: u32,
    /// The mesh.
    pub instance: MeshInstance,
}

/// Characters drawn into the light map as silhouettes (§10.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Silhouettes {
    /// First deferred batch: non-deformable limbs, solid.
    pub sprites: Vec<CharacterSprite>,
    /// Second batch: deformed meshes (solid), drawn as they come.
    pub meshes: Vec<DeformMesh>,
    /// Second batch: its queued sprites (textured × the override colour).
    pub mesh_sprites: Vec<CharacterSprite>,
}

/// A texture made by the client instead of read from a file (a glyph
/// atlas page of world-space text): its key stands for a file path in
/// [`CharacterFrame::textures`].
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedTexture {
    /// The key (not a real file).
    pub key: Arc<Path>,
    /// Width and height in texels.
    pub size: [u32; 2],
    /// RGBA8 texels, straight alpha.
    pub rgba: Arc<Vec<u8>>,
    /// Changes whenever the texels change; the renderer uploads again.
    pub version: u64,
}

/// Everything the renderer draws for characters this frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterFrame {
    /// Texture files of this frame (ids [`FRAME_TEXTURE_BASE`] + index).
    pub textures: Vec<Arc<Path>>,
    /// Textures among [`CharacterFrame::textures`] made by the client.
    pub generated: Vec<GeneratedTexture>,
    /// Main scene back-to-front batch (§3 step 1), sorted back to front;
    /// interleaved with the scene's below-water sprites by depth.
    pub sorted: Vec<CharacterSprite>,
    /// The deferred batch (§3 step 2): its meshes are drawn first, in call
    /// order, then its queued sprites (§3.1).
    pub deferred_meshes: Vec<DeformMesh>,
    /// Queued sprites of the deferred batch, in call order.
    pub deferred_sprites: Vec<CharacterSprite>,
    /// Deformation grid points (source pixels), indexed by
    /// [`MeshInstance::grid_base`].
    pub grids: Vec<[f32; 2]>,
    /// Light map silhouettes (only when zoom > 0.5).
    pub silhouettes: Silhouettes,
    /// Items drawn per frame over water (`world-rendering.md` §3.2 step
    /// 11, `item-sprites.md` §8), sorted back to front; interleaved with
    /// the scene's front list by depth. Items below water join
    /// [`CharacterFrame::sorted`] (the original draws them in one batch).
    pub front: Vec<CharacterSprite>,
    /// The highlight map of this frame (`item-sprites.md` §17); `None` =
    /// no highlight map.
    pub highlight: Option<HighlightFrame>,
}

/// The highlight map's draws (`item-sprites.md` §17.3). Only the texel
/// alpha of the sprites matters; the colour is the parameter colour.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HighlightFrame {
    /// Pass 1: silhouettes, solid colour (`color` × texel alpha),
    /// Additive.
    pub silhouettes: Vec<CharacterSprite>,
    /// Pass 3: the same sprites with the solid colour blur (`color` × mean
    /// alpha of four diagonal taps `pad[2]` apart in whole-texture UV),
    /// NonPremultiplied.
    pub blurred: Vec<CharacterSprite>,
    /// Pass 4: the scanline texture (`Content/UI/HighlightRaster.png`), a
    /// frame texture id; `None` = no scanlines.
    pub raster: Option<u32>,
}

impl HighlightFrame {
    /// True when nothing is highlighted.
    pub fn is_empty(&self) -> bool {
        self.silhouettes.is_empty() && self.blurred.is_empty()
    }
}

impl CharacterFrame {
    /// True when nothing is drawn.
    pub fn is_empty(&self) -> bool {
        self.sorted.is_empty()
            && self.deferred_meshes.is_empty()
            && self.deferred_sprites.is_empty()
            && self.silhouettes.sprites.is_empty()
            && self.silhouettes.meshes.is_empty()
            && self.silhouettes.mesh_sprites.is_empty()
            && self.front.is_empty()
            && self.highlight.as_ref().is_none_or(HighlightFrame::is_empty)
    }
}

/// Splits the sorted character sprites among the static sprites of the
/// same batch: each entry says how many static sprites (a prefix of
/// `static_depths`, sorted back to front) are drawn before a run of
/// character sprites. Static sprites win depth ties (they were queued
/// first). Character depths must be sorted back to front.
pub fn interleave(static_depths: &[f32], sorted: &[CharacterSprite]) -> Vec<(usize, Range<usize>)> {
    let mut out: Vec<(usize, Range<usize>)> = Vec::new();
    for (i, s) in sorted.iter().enumerate() {
        let k = static_depths.partition_point(|d| *d >= s.depth);
        match out.last_mut() {
            Some((last, range)) if *last == k => range.end = i + 1,
            _ => out.push((k, i..i + 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(depth: f32) -> CharacterSprite {
        CharacterSprite {
            texture: 0,
            mask: None,
            depth,
            sprite: WorldSprite {
                pivot: [0.0; 2],
                offset: [0.0; 2],
                size: [1.0; 2],
                rotation: 0.0,
                light: 0.0,
                src: [0.0; 4],
                color: [1.0; 4],
                body: 0.0,
                pad: [0.0; 3],
            },
        }
    }

    #[test]
    fn interleave_by_depth() {
        let statics = [0.9, 0.5, 0.1, 0.1, 0.05];
        let chars = [at(0.1007), at(0.1), at(0.1), at(0.01)];
        assert_eq!(
            interleave(&statics, &chars),
            vec![(2, 0..1), (4, 1..3), (5, 3..4)],
            "ties draw after the static sprites"
        );
        assert_eq!(interleave(&[], &chars), vec![(0, 0..4)]);
    }

    #[test]
    fn mesh_instance_layout() {
        assert_eq!(size_of::<MeshInstance>(), 96);
    }
}
