// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew page's portraits: the head with its attachments and colours
//! composed into one image. Rules: `docs/specs/campaign-setup.md` §6.3.1
//! (the threshold tint of `character-rendering.md` §5.4).
//!
//! The UI renderer has no tint-mask shader, so the portrait is composed on
//! the CPU whenever the shown head changes (a head or colour switch or
//! preview, not every frame) and drawn as one textured quad. Texels are
//! premultiplied like the original's loaded textures; layers are blended
//! "over" in premultiplied form; the result is stored with straight alpha
//! (what [`UiImage`] holds).

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_content::characters::appearance::{AttachmentKind, HeadChoice};

use super::crew::{CrewArt, Look};
use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList, UiImage};

// Matches original behaviour: threshold tint parameters of the character
// head effect (`character-rendering.md` §5.4).
const HIGHLIGHT_THRESHOLD: f32 = 0.6;
const HIGHLIGHT_MULTIPLIER: f32 = 0.8;

/// Ids of portrait images: far from other run-time images' ids, which count
/// up from 0.
const FIRST_IMAGE_ID: u64 = 0x4E47_0000_0000_0000;

/// A decoded texture, straight RGBA8.
#[derive(Debug)]
pub(super) struct Sheet {
    size: [u32; 2],
    rgba: Vec<u8>,
}

impl Sheet {
    /// Builds a sheet from straight RGBA8 pixels (tests, decoded files).
    pub(super) fn new(size: [u32; 2], rgba: Vec<u8>) -> Self {
        Self { size, rgba }
    }

    /// Premultiplied texel in 0–1; outside the texture: transparent.
    fn texel(&self, x: i64, y: i64) -> [f32; 4] {
        if x < 0 || y < 0 || x >= i64::from(self.size[0]) || y >= i64::from(self.size[1]) {
            return [0.0; 4];
        }
        let i = ((y as usize) * self.size[0] as usize + x as usize) * 4;
        let Some(p) = self.rgba.get(i..i + 4) else {
            return [0.0; 4];
        };
        let a = f32::from(p[3]) / 255.0;
        [
            f32::from(p[0]) / 255.0 * a,
            f32::from(p[1]) / 255.0 * a,
            f32::from(p[2]) / 255.0 * a,
            a,
        ]
    }

    /// Mask texel colour (rgb, straight), outside: black.
    fn mask(&self, x: i64, y: i64) -> [f32; 3] {
        if x < 0 || y < 0 || x >= i64::from(self.size[0]) || y >= i64::from(self.size[1]) {
            return [0.0; 3];
        }
        let i = ((y as usize) * self.size[0] as usize + x as usize) * 4;
        self.rgba.get(i..i + 3).map_or([0.0; 3], |p| {
            [
                f32::from(p[0]) / 255.0,
                f32::from(p[1]) / 255.0,
                f32::from(p[2]) / 255.0,
            ]
        })
    }
}

/// Decoded texture files, kept for the panel's lifetime (a broken or
/// missing file is remembered as `None` and reported once).
#[derive(Debug, Default)]
pub(super) struct Sheets {
    files: HashMap<Arc<Path>, Option<Arc<Sheet>>>,
}

fn decode(path: &Path) -> Option<Sheet> {
    match image::open(path) {
        Ok(img) => {
            let img = img.into_rgba8();
            Some(Sheet::new([img.width(), img.height()], img.into_raw()))
        }
        Err(e) => {
            tracing::warn!("portrait texture {}: {e}", path.display());
            None
        }
    }
}

impl Sheets {
    /// Decodes every file not decoded yet, in parallel.
    pub(super) fn prefetch(&mut self, paths: &[Arc<Path>]) {
        use rayon::prelude::*;
        let mut wanted: Vec<&Arc<Path>> = paths
            .iter()
            .filter(|p| !self.files.contains_key(*p))
            .collect();
        wanted.sort();
        wanted.dedup();
        if wanted.is_empty() {
            return;
        }
        let _span = tracing::trace_span!(target: "abyssal::hitch", "portrait_decode").entered();
        let decoded: Vec<(Arc<Path>, Option<Arc<Sheet>>)> = wanted
            .par_iter()
            .map(|p| (Arc::clone(p), decode(p).map(Arc::new)))
            .collect();
        self.files.extend(decoded);
    }

    /// A decoded file (decoded now if needed).
    pub(super) fn get(&mut self, path: &Arc<Path>) -> Option<Arc<Sheet>> {
        if !self.files.contains_key(path) {
            let sheet = decode(path).map(Arc::new);
            self.files.insert(Arc::clone(path), sheet);
        }
        self.files.get(path).cloned().flatten()
    }

    /// Adds a sheet under a path (tests).
    #[cfg(test)]
    pub(super) fn insert(&mut self, path: Arc<Path>, sheet: Sheet) {
        self.files.insert(path, Some(Arc::new(sheet)));
    }
}

/// What a composed portrait depends on.
type Key = (usize, [Option<usize>; 4], [[u8; 4]; 3]);

/// Composed portraits by what they show (so going back to a shown head
/// reuses its image and GPU texture).
#[derive(Debug)]
pub(super) struct Portraits {
    images: HashMap<Key, Arc<UiImage>>,
    next_id: u64,
}

impl Default for Portraits {
    fn default() -> Self {
        Self {
            images: HashMap::default(),
            next_id: FIRST_IMAGE_ID,
        }
    }
}

/// Portraits for other screens: draws the head of a character info.
#[derive(Debug)]
pub struct HeadPainter {
    art: Option<Arc<CrewArt>>,
    sheets: Sheets,
    portraits: Portraits,
}

/// The composed head of one character.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    image: Arc<UiImage>,
    /// Where the head's origin is, relative to its size.
    origin: [f32; 2],
}

impl Face {
    /// Its size in pixels.
    #[must_use]
    pub fn size(&self) -> [f32; 2] {
        self.image.size.map(|v| v as f32)
    }

    /// Draws the head fitted into `rect` around its centre; `flipped`: it looks the other way.
    pub fn draw(&self, list: &mut UiDrawList, rect: [f32; 4], flipped: bool, alpha: f32) {
        let [w, h] = self.image.size.map(|v| v as f32);
        let source = flipped.then_some([w, 0.0, -w, h]);
        list.quad(
            TextureKey::Image(Arc::clone(&self.image)),
            placed(self.origin, self.image.size, rect),
            source,
            Color::WHITE.mul_alpha(alpha).to_f32(),
        );
    }
}

impl HeadPainter {
    /// A painter; `screen` tells its images from those of other painters
    /// drawn by the same renderer (0 is the New Game panel's).
    pub fn new(art: Option<Arc<CrewArt>>, screen: u8) -> Self {
        Self {
            art,
            sheets: Sheets::default(),
            portraits: Portraits::for_screen(screen),
        }
    }

    /// Draws the head fitted into `rect` around its centre.
    pub fn draw(&mut self, list: &mut UiDrawList, head: HeadChoice, rect: [f32; 4], alpha: f32) {
        if let Some(face) = self.face(head) {
            face.draw(list, rect, false, alpha);
        }
    }

    /// A painter that has its textures (tests).
    #[cfg(test)]
    pub(super) fn with_sheets(art: CrewArt, sheets: Sheets) -> Self {
        Self {
            sheets,
            ..Self::new(Some(Arc::new(art)), 0)
        }
    }

    /// The head as a picture; `None` without the art or for a head it does not know.
    pub fn face(&mut self, head: HeadChoice) -> Option<Face> {
        let art = self.art.clone()?;
        if head.preset >= art.looks.presets.len() {
            return None;
        }
        let look = Look::from_choice(&art, head);
        Some(Face {
            image: self.portraits.get(&art, &mut self.sheets, &look)?,
            origin: art.head_origin,
        })
    }
}

impl Portraits {
    /// Portraits whose image ids differ from those of other screens.
    pub(super) fn for_screen(screen: u8) -> Self {
        Self {
            images: HashMap::default(),
            next_id: FIRST_IMAGE_ID + (u64::from(screen) << 32),
        }
    }

    /// The portrait of `look` (composed now if not cached); `None` without
    /// a head texture.
    pub(super) fn get(
        &mut self,
        art: &CrewArt,
        sheets: &mut Sheets,
        look: &Look,
    ) -> Option<Arc<UiImage>> {
        let attachments = art.attachments_of(look);
        let key = (look.preset, attachments, look.colors);
        if let Some(image) = self.images.get(&key) {
            return Some(Arc::clone(image));
        }
        let (size, rgba) = compose(art, sheets, look)?;
        let image = Arc::new(UiImage {
            id: self.next_id,
            size,
            rgba,
        });
        self.next_id += 1;
        self.images.insert(key, Arc::clone(&image));
        Some(image)
    }
}

fn sat(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn rgba01(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

/// The threshold tint of one premultiplied texel `b` with mask `m` and
/// colour `c` (§5.4): masked parts take the colour with bright texels
/// pushed toward white; unmasked parts keep the texel.
fn threshold_tint(b: [f32; 4], m: [f32; 3], c: [f32; 4]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for k in 0..3 {
        let hl = sat((b[k] - HIGHLIGHT_THRESHOLD) * HIGHLIGHT_MULTIPLIER);
        let t = sat(b[k] * c[k] + hl);
        out[k] = t * m[k] + b[k] * (1.0 - m[k]);
    }
    out[3] = b[3] * c[3];
    out
}

/// Premultiplied "over".
fn over(dst: &mut [f32; 4], src: [f32; 4]) {
    for k in 0..4 {
        dst[k] = src[k] + dst[k] * (1.0 - src[3]);
    }
}

/// The head cell size in texels (the source size; zero = the texture's).
pub(super) fn cell_size(art: &CrewArt, head: &Sheet) -> [u32; 2] {
    let [w, h] = art.head_size;
    [
        if w > 0.0 { w as u32 } else { head.size[0] },
        if h > 0.0 { h as u32 } else { head.size[1] },
    ]
}

/// Composes the portrait of `look` (§6.3.1): one head cell, straight RGBA8.
pub(super) fn compose(
    art: &CrewArt,
    sheets: &mut Sheets,
    look: &Look,
) -> Option<([u32; 2], Vec<u8>)> {
    let preset = art.looks.presets.get(look.preset)?;
    let head_path = art.heads.get(look.preset)?.as_ref()?;
    let head = sheets.get(head_path)?;
    let mask = art
        .masks
        .get(look.preset)
        .and_then(Option::as_ref)
        .and_then(|p| sheets.get(p));
    let [w, h] = cell_size(art, &head);
    if w == 0 || h == 0 {
        return None;
    }
    let (wi, hi) = (i64::from(w), i64::from(h));
    let cell = [
        (f64::from(w) * f64::from(preset.sheet_index[0])) as i64,
        (f64::from(h) * f64::from(preset.sheet_index[1])) as i64,
    ];
    let origin = [art.head_origin[0] * w as f32, art.head_origin[1] * h as f32];
    let mut px = vec![[0.0f32; 4]; (w * h) as usize];
    // The head through its tint mask, skin colour.
    let skin = rgba01(look.colors[2]);
    for y in 0..hi {
        for x in 0..wi {
            let (sx, sy) = (cell[0] + x, cell[1] + y);
            let b = head.texel(sx, sy);
            if b[3] <= 0.0 {
                continue;
            }
            // Same UVs as the head: scaled when the mask's size differs.
            let m = mask.as_ref().map_or([1.0; 3], |m| {
                m.mask(
                    sx * i64::from(m.size[0]) / i64::from(head.size[0].max(1)),
                    sy * i64::from(m.size[1]) / i64::from(head.size[1].max(1)),
                )
            });
            over(&mut px[(y * wi + x) as usize], threshold_tint(b, m, skin));
        }
    }
    // Attachments: face, beard, moustache, hair; white mask.
    for (index, kind) in [
        (3, AttachmentKind::FaceAttachment),
        (1, AttachmentKind::Beard),
        (2, AttachmentKind::Moustache),
        (0, AttachmentKind::Hair),
    ] {
        let Some(attachment) = art.attachments_of(look)[index] else {
            continue;
        };
        let Some(wearable) = art.looks.attachments.get(attachment) else {
            continue;
        };
        let color = rgba01(match kind {
            AttachmentKind::Hair => look.colors[0],
            AttachmentKind::Beard | AttachmentKind::Moustache => look.colors[1],
            _ => [255; 4],
        });
        for (s, sprite) in wearable.sprites.iter().enumerate() {
            let Some(texture) = art
                .attachment_textures
                .get(attachment)
                .and_then(|t| t.get(s))
                .and_then(Option::as_ref)
                .and_then(|p| sheets.get(p))
            else {
                continue;
            };
            // Source rect and origin (§6.3.1, `character-rendering.md` §5.6).
            let (src, size) = if sprite.inherit_source_rect {
                let index = sprite.sheet_index.unwrap_or(preset.sheet_index);
                (
                    [
                        (f64::from(w) * f64::from(index[0])) as i64,
                        (f64::from(h) * f64::from(index[1])) as i64,
                    ],
                    [wi, hi],
                )
            } else {
                let [sx, sy, sw, sh] = sprite.source;
                let (sw, sh) = if sw > 0.0 && sh > 0.0 {
                    (sw as i64, sh as i64)
                } else {
                    (i64::from(texture.size[0]), i64::from(texture.size[1]))
                };
                ([sx as i64, sy as i64], [sw, sh])
            };
            let own_origin = if sprite.inherit_origin {
                origin
            } else {
                [
                    sprite.origin[0] * size[0] as f32,
                    sprite.origin[1] * size[1] as f32,
                ]
            };
            // Destination of the sprite's top-left in the cell.
            let dx = (origin[0] - own_origin[0]).round() as i64;
            let dy = (origin[1] - own_origin[1]).round() as i64;
            for y in 0..size[1] {
                let ty = dy + y;
                if ty < 0 || ty >= hi {
                    continue;
                }
                for x in 0..size[0] {
                    let tx = dx + x;
                    if tx < 0 || tx >= wi {
                        continue;
                    }
                    let b = texture.texel(src[0] + x, src[1] + y);
                    if b[3] <= 0.0 {
                        continue;
                    }
                    over(
                        &mut px[(ty * wi + tx) as usize],
                        threshold_tint(b, [1.0; 3], color),
                    );
                }
            }
        }
    }
    let mut rgba = Vec::with_capacity(px.len() * 4);
    for p in px {
        let a = p[3];
        let un = |v: f32| {
            if a > 0.0 {
                (sat(v / a) * 255.0).round() as u8
            } else {
                0
            }
        };
        rgba.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), (sat(a) * 255.0).round() as u8]);
    }
    Some(([w, h], rgba))
}

/// The portrait quad in `rect` (x, y, w, h): the head's pixel origin at the
/// rectangle's centre, fitted (§6.3.1).
pub(super) fn placement(art: &CrewArt, image: [u32; 2], rect: [f32; 4]) -> [f32; 4] {
    placed(art.head_origin, image, rect)
}

fn placed(origin: [f32; 2], image: [u32; 2], rect: [f32; 4]) -> [f32; 4] {
    let (w, h) = (image[0] as f32, image[1] as f32);
    if w <= 0.0 || h <= 0.0 {
        return [rect[0], rect[1], 0.0, 0.0];
    }
    let s = (rect[2] / w).min(rect[3] / h);
    let cx = rect[0] + rect[2] / 2.0;
    let cy = rect[1] + rect[3] / 2.0;
    [cx - origin[0] * w * s, cy - origin[1] * h * s, w * s, h * s]
}
