// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing text with the sprite renderer.

use abyssal_core::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use abyssal_render::{GpuContext, Sprite, SpriteBatch, SpriteRenderer, Texture, TextureId};

use crate::layout::{GlyphSource, LineAlign, layout_aligned, measure, wrap};
use crate::raster::{ATLAS_SIZE, FontError, RasterFont};
use crate::select::{FaceSpec, ResolvedFont};
use crate::warm::FontWarmup;

/// One text to draw.
#[derive(Debug, Clone, Copy)]
pub struct TextItem<'a> {
    /// The resolved font slot.
    pub font: &'a ResolvedFont,
    /// The text (may contain `\n`).
    pub text: &'a str,
    /// Top-left corner; truncated to whole pixels like the original.
    pub origin: [f32; 2],
    /// Straight RGBA colour.
    pub color: [f32; 4],
    /// Text scale: glyph quads and advances are stretched, not re-rasterised.
    pub scale: f32,
    /// Alignment of each line around the origin's x.
    pub align: LineAlign,
    /// Colour per glyph (characters other than `\n`, in order); `None` =
    /// `color` for all.
    pub glyph_colors: Option<&'a [[f32; 4]]>,
}

/// Rasterised faces and their atlas textures.
pub struct TextRenderer {
    library: freetype::Library,
    faces: HashMap<FaceSpec, RasterFont>,
    pages: HashMap<(FaceSpec, usize), TextureId>,
    /// Faces rasterised ahead of use, taken over when opened.
    warmup: Option<Arc<FontWarmup>>,
    /// Measures only: faces open without rasterising
    /// ([`RasterFont::open_metrics`]); [`TextRenderer::draw`] draws nothing.
    measuring: bool,
}

impl std::fmt::Debug for TextRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextRenderer")
            .field("faces", &self.faces.len())
            .field("pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

impl TextRenderer {
    /// Starts FreeType.
    pub fn new() -> Result<Self, FontError> {
        Ok(Self {
            library: freetype::Library::init()?,
            faces: HashMap::default(),
            pages: HashMap::default(),
            warmup: None,
            measuring: false,
        })
    }

    /// A renderer that only measures and wraps text (the GUI layout's):
    /// faces open without rasterising any glyph, with the same metrics
    /// (`docs/adr/0027-interface-hitches.md`).
    pub fn measuring() -> Result<Self, FontError> {
        let mut r = Self::new()?;
        r.measuring = true;
        Ok(r)
    }

    /// Uses `warmup`'s faces from now on for faces not opened yet.
    pub fn set_warmup(&mut self, warmup: Option<Arc<FontWarmup>>) {
        self.warmup = warmup;
    }

    /// The warm-up in use.
    pub fn warmup(&self) -> Option<&Arc<FontWarmup>> {
        self.warmup.as_ref()
    }

    /// Takes over up to `max` warmed-up faces not opened yet and uploads
    /// their atlas pages (a few per frame, so a frame never uploads them
    /// all at once). Returns how many it took.
    pub fn adopt_warm(
        &mut self,
        gpu: &GpuContext,
        sprites: &mut SpriteRenderer,
        max: usize,
    ) -> usize {
        let Some(warmup) = self.warmup.clone() else {
            return 0;
        };
        let mut taken = 0;
        for spec in warmup.faces() {
            if taken >= max {
                break;
            }
            if self.faces.contains_key(spec) {
                continue;
            }
            let Some(prepared) = warmup.take(spec) else {
                continue;
            };
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "font_adopt").entered();
            match RasterFont::from_prepared(&self.library, prepared) {
                Ok(font) => {
                    self.faces.insert(spec.clone(), font);
                    self.upload_pages(gpu, sprites, spec);
                    taken += 1;
                }
                Err(e) => tracing::warn!("font {}: {e}", spec.file.display()),
            }
        }
        taken
    }

    /// The rasterised face for `spec`, opening it on first use.
    pub fn face(&mut self, spec: &FaceSpec) -> Result<&mut RasterFont, FontError> {
        match self.faces.entry(spec.clone()) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                let _hitch = tracing::trace_span!(target: "abyssal::hitch", "glyphs").entered();
                let warmup = self.warmup.as_ref().filter(|_| !self.measuring);
                let font = match warmup.and_then(|w| w.take(spec)) {
                    _ if self.measuring => RasterFont::open_metrics(&self.library, spec)?,
                    Some(p) => RasterFont::from_prepared(&self.library, p)?,
                    None => RasterFont::open(&self.library, spec)?,
                };
                Ok(entry.insert(font))
            }
        }
    }

    /// The text as it will be drawn: upper-cased (culture-invariant) if the
    /// font forces it.
    pub fn prepare(font: &ResolvedFont, text: &str) -> String {
        if font.force_uppercase {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }

    /// Wraps `text` to `width` pixels with the face the original would pick.
    pub fn wrap(
        &mut self,
        font: &ResolvedFont,
        text: &str,
        width: f32,
    ) -> Result<String, FontError> {
        let text = Self::prepare(font, text);
        match font.face_for(&text) {
            Some(spec) => {
                let spec = spec.clone();
                Ok(wrap(&text, width, self.face(&spec)?))
            }
            None => Ok(text),
        }
    }

    /// Size of `text` in pixels.
    pub fn measure(&mut self, font: &ResolvedFont, text: &str) -> Result<(f32, f32), FontError> {
        let text = Self::prepare(font, text);
        match font.face_for(&text) {
            Some(spec) => {
                let spec = spec.clone();
                Ok(measure(&text, self.face(&spec)?))
            }
            None => Ok((0.0, 0.0)),
        }
    }

    /// Adds a text to `batch`. New glyph pages are uploaded to `sprites`.
    pub fn draw(
        &mut self,
        gpu: &GpuContext,
        sprites: &mut SpriteRenderer,
        batch: &mut SpriteBatch,
        item: &TextItem<'_>,
    ) -> Result<(), FontError> {
        let TextItem {
            font,
            text,
            origin,
            color,
            scale,
            align,
            glyph_colors,
        } = *item;
        if self.measuring {
            return Ok(());
        }
        let text = Self::prepare(font, text);
        let Some(spec) = font.face_for(&text).cloned() else {
            return Ok(());
        };
        let face = self.face(&spec)?;
        let placed = layout_aligned(&text, face, align);
        let baseline = face.baseline() as f32;
        let line_height = face.line_height();
        let mut quads = Vec::with_capacity(placed.len());
        for (index, glyph) in placed.into_iter().enumerate() {
            if let Some(info) = face.glyph(glyph.c)?
                && info.rect[2] > 0
                && info.rect[3] > 0
            {
                let c = glyph_colors
                    .and_then(|g| g.get(index).copied())
                    .unwrap_or(color);
                quads.push((glyph, info, c));
            }
        }
        self.upload_pages(gpu, sprites, &spec);
        let origin = [origin[0].trunc(), origin[1].trunc()];
        let size = ATLAS_SIZE as f32;
        for (glyph, info, color) in quads {
            let Some(texture) = self.pages.get(&(spec.clone(), info.page)) else {
                continue;
            };
            let [x, y, w, h] = info.rect.map(|v| v as f32);
            batch.push(
                *texture,
                Sprite {
                    dst: [
                        origin[0] + (glyph.x + info.left as f32) * scale,
                        // Line n starts at ceil(n × line height × scale).
                        origin[1]
                            + (glyph.line as f32 * line_height * scale).ceil()
                            + (baseline - info.top as f32) * scale,
                        w * scale,
                        h * scale,
                    ],
                    uv: [x / size, y / size, w / size, h / size],
                    color,
                    rotation: [0.0; 4],
                },
            );
        }
        Ok(())
    }

    /// Uploads atlas pages of `spec` that changed since the last upload.
    fn upload_pages(&mut self, gpu: &GpuContext, sprites: &mut SpriteRenderer, spec: &FaceSpec) {
        let Some(face) = self.faces.get_mut(spec) else {
            return;
        };
        for (index, page) in face.pages.iter_mut().enumerate() {
            if !page.dirty {
                continue;
            }
            let _hitch = tracing::trace_span!(target: "abyssal::hitch", "glyphs").entered();
            page.dirty = false;
            match self.pages.get(&(spec.clone(), index)) {
                Some(id) => {
                    if let Some(texture) = sprites.texture(*id) {
                        texture.write_rgba(gpu, &page.rgba());
                    }
                }
                None => {
                    let texture = Texture::from_rgba(
                        gpu,
                        ATLAS_SIZE,
                        ATLAS_SIZE,
                        &page.rgba(),
                        "glyph atlas",
                    );
                    let id = sprites.add_texture(gpu, texture);
                    self.pages.insert((spec.clone(), index), id);
                }
            }
        }
    }
}
