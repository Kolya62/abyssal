// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Render-thread side: turns a [`UiDrawList`] into GPU draws.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_font::{FontError, TextItem, TextRenderer};
use abyssal_render::{
    BlendMode, ClipRect, GpuContext, Sprite, SpriteBatch, SpriteRenderer, Texture, TextureId, wgpu,
};

use rayon::prelude::*;

use crate::draw::{DrawCmd, TextureKey, UiDrawList};

/// GPU state for drawing GUI draw lists into targets of one format.
#[derive(Debug)]
pub struct UiRenderer {
    sprites: SpriteRenderer,
    text: TextRenderer,
    textures: HashMap<TextureKey, Option<(TextureId, [f32; 2])>>,
    batch: SpriteBatch,
    /// Sprite slots of finished videos, reused by the next video.
    free_video_slots: Vec<TextureId>,
}

impl UiRenderer {
    /// Creates the renderer for targets of `format`.
    pub fn new(gpu: &GpuContext, format: wgpu::TextureFormat) -> Result<Self, FontError> {
        // Straight alpha for sprites and text: docs/specs/ui-style.md §2.5.
        let mut sprites = SpriteRenderer::new(gpu, format, BlendMode::Alpha);
        let white = Texture::from_rgba(gpu, 1, 1, &[255; 4], "white");
        let white = sprites.add_texture(gpu, white);
        let mut textures = HashMap::new();
        textures.insert(TextureKey::White, Some((white, [1.0, 1.0])));
        Ok(Self {
            sprites,
            text: TextRenderer::new()?,
            textures,
            batch: SpriteBatch::default(),
            free_video_slots: Vec::new(),
        })
    }

    /// GPU memory of the loaded GUI textures (glyph atlases not counted).
    pub fn texture_memory(&self) -> abyssal_render::TextureMemory {
        self.sprites.texture_memory()
    }

    /// Size of a texture in pixels, loading it on first use.
    pub fn texture_size(&mut self, gpu: &GpuContext, key: &TextureKey) -> Option<[f32; 2]> {
        self.texture(gpu, key).map(|(_, size)| size)
    }

    fn texture(&mut self, gpu: &GpuContext, key: &TextureKey) -> Option<(TextureId, [f32; 2])> {
        if !self.textures.contains_key(key) {
            self.load(gpu, std::slice::from_ref(key));
        }
        self.textures.get(key).copied().flatten()
    }

    /// Loads textures that are not loaded yet. Files are read and decoded in
    /// parallel on the worker pool; only the GPU upload happens here.
    fn load(&mut self, gpu: &GpuContext, keys: &[TextureKey]) {
        for key in keys {
            if let TextureKey::Image(image) = key
                && !self.textures.contains_key(key)
            {
                let [w, h] = image.size;
                let loaded = (image.rgba.len() == (w as usize) * (h as usize) * 4
                    && w > 0
                    && h > 0)
                    .then(|| {
                        let texture = Texture::from_rgba(gpu, w, h, &image.rgba, "ui image");
                        (self.sprites.add_texture(gpu, texture), [w as f32, h as f32])
                    });
                // Keyed by id only (see `UiImage`'s `Eq`): the map keeps no
                // copy of the pixels once they are on the GPU.
                let key = TextureKey::Image(Arc::new(crate::draw::UiImage {
                    id: image.id,
                    size: image.size,
                    rgba: Vec::new(),
                }));
                self.textures.insert(key, loaded);
            }
        }
        let mut wanted: Vec<&Arc<Path>> = keys
            .iter()
            .filter(|k| !self.textures.contains_key(*k))
            .filter_map(|k| match k {
                TextureKey::File(path) => Some(path),
                TextureKey::White | TextureKey::Image(_) | TextureKey::Video(_) => None,
            })
            .collect();
        wanted.sort();
        wanted.dedup();
        let decoded: Vec<_> = wanted
            .par_iter()
            .map(|path| {
                let image = std::fs::read(path.as_ref())
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| {
                        image::load_from_memory(&bytes)
                            .map(image::DynamicImage::into_rgba8)
                            .map_err(|e| e.to_string())
                    });
                (*path, image)
            })
            .collect();
        for (path, image) in decoded {
            let loaded = match image {
                Ok(image) => {
                    let (w, h) = image.dimensions();
                    let texture =
                        Texture::from_rgba(gpu, w, h, image.as_raw(), &path.display().to_string());
                    Some((self.sprites.add_texture(gpu, texture), [w as f32, h as f32]))
                }
                Err(e) => {
                    // Remembered as missing so the error is reported once.
                    tracing::warn!("{}: {e}", path.display());
                    None
                }
            };
            self.textures
                .insert(TextureKey::File(Arc::clone(path)), loaded);
        }
    }

    /// Registers (or replaces) a video's picture texture for
    /// [`TextureKey::Video`] (`docs/adr/0022-video-playback.md`).
    pub fn set_video_texture(&mut self, gpu: &GpuContext, id: u64, texture: Texture) {
        let size = [texture.width as f32, texture.height as f32];
        let key = TextureKey::Video(id);
        let slot = match self.textures.get(&key).copied().flatten() {
            Some((slot, _)) => {
                self.sprites.replace_texture(gpu, slot, texture);
                slot
            }
            None => match self.free_video_slots.pop() {
                Some(slot) => {
                    self.sprites.replace_texture(gpu, slot, texture);
                    slot
                }
                None => self.sprites.add_texture(gpu, texture),
            },
        };
        self.textures.insert(key, Some((slot, size)));
    }

    /// Forgets a finished video: its slot keeps a 1 × 1 texture, so the
    /// picture's memory is freed, and its key draws nothing.
    pub fn remove_video_texture(&mut self, gpu: &GpuContext, id: u64) {
        if let Some(Some((slot, _))) = self.textures.remove(&TextureKey::Video(id)) {
            let empty = Texture::from_rgba(gpu, 1, 1, &[0, 0, 0, 255], "finished video");
            self.sprites.replace_texture(gpu, slot, empty);
            self.free_video_slots.push(slot);
        }
    }

    /// Prepares `list` for drawing: loads textures, rasterises glyphs and
    /// fills the sprite batch. Call before [`UiRenderer::draw`].
    pub fn prepare(&mut self, gpu: &GpuContext, list: &UiDrawList) {
        let missing: Vec<TextureKey> = list
            .cmds
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Quad { texture, .. }
                | DrawCmd::Rotated { texture, .. }
                | DrawCmd::Multiply { texture, .. }
                    if !self.textures.contains_key(texture) =>
                {
                    Some(texture.clone())
                }
                _ => None,
            })
            .collect();
        if !missing.is_empty() {
            self.load(gpu, &missing);
        }
        let mut batch = std::mem::take(&mut self.batch);
        batch.clear();
        for cmd in &list.cmds {
            match cmd {
                DrawCmd::Quad {
                    texture,
                    dst,
                    src,
                    color,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [0.0; 4],
                        },
                    );
                }
                DrawCmd::Rotated {
                    texture,
                    dst,
                    src,
                    color,
                    rotation,
                    pivot,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [*rotation, pivot[0], pivot[1], 0.0],
                        },
                    );
                }
                DrawCmd::Multiply {
                    texture,
                    dst,
                    src,
                    color,
                } => {
                    let Some((id, size)) = self.texture(gpu, texture) else {
                        continue;
                    };
                    let uv = src.map_or([0.0, 0.0, 1.0, 1.0], |[x, y, w, h]| {
                        [x / size[0], y / size[1], w / size[0], h / size[1]]
                    });
                    batch.push(
                        id,
                        Sprite {
                            dst: *dst,
                            uv,
                            color: *color,
                            rotation: [0.0, 0.0, 0.0, 2.0],
                        },
                    );
                }
                DrawCmd::Text {
                    font,
                    text,
                    origin,
                    color,
                    scale,
                    align,
                    colors,
                } => {
                    let item = TextItem {
                        font: Arc::as_ref(font),
                        text,
                        origin: *origin,
                        color: *color,
                        scale: *scale,
                        align: *align,
                        glyph_colors: colors.as_deref(),
                    };
                    if let Err(e) = self.text.draw(gpu, &mut self.sprites, &mut batch, &item) {
                        tracing::warn!("text: {e}");
                    }
                }
                DrawCmd::Clip(clip) => {
                    batch.set_clip(clip.map(to_pixels));
                }
                DrawCmd::Additive(on) => batch.set_mode(if *on { 3.0 } else { 0.0 }),
            }
        }
        self.batch = batch;
    }

    /// Records the prepared list into `pass`.
    pub fn draw(
        &mut self,
        gpu: &GpuContext,
        pass: &mut wgpu::RenderPass<'_>,
        target_size: (u32, u32),
    ) {
        self.sprites.draw(gpu, pass, &self.batch, target_size);
    }
}

/// A clip rectangle in whole pixels; fractional edges round outwards.
fn to_pixels([x, y, w, h]: [f32; 4]) -> ClipRect {
    let x0 = x.max(0.0).floor();
    let y0 = y.max(0.0).floor();
    let x1 = (x + w).max(0.0).ceil();
    let y1 = (y + h).max(0.0).ceil();
    // Float-to-int `as` saturates; values are non-negative here.
    [
        x0 as u32,
        y0 as u32,
        (x1 - x0).max(0.0) as u32,
        (y1 - y0).max(0.0) as u32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_rounds_outwards_and_clamps() {
        assert_eq!(to_pixels([1.5, 2.2, 3.0, 4.0]), [1, 2, 4, 5]);
        assert_eq!(to_pixels([-5.0, -5.0, 10.0, 10.0]), [0, 0, 5, 5]);
    }
}
