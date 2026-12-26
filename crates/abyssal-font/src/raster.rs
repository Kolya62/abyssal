// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! FreeType rasterisation into glyph atlases with the original's metrics.
//! Rules: `docs/specs/ui-style.md` §2.5.

use abyssal_core::collections::HashMap;

use freetype::face::LoadFlag;
use freetype::{Matrix, Vector};

use crate::layout::{GlyphSource, PositionedGlyph};
use crate::select::{FaceSpec, ICONS, icon_char};

/// Atlas page size in pixels.
pub const ATLAS_SIZE: u32 = 1024;
/// Texts are drawn smaller or larger with letters made at that size within
/// these limits (`docs/adr/0029-letters-at-their-size.md`); beyond them the
/// letters of the font's own size are stretched.
const OWN_SIZES: std::ops::RangeInclusive<f32> = 0.25..=1.5;
/// Steps of a pixel such sizes are rounded to: texts that nearly have the
/// same size share their letters.
const STEPS: f32 = 4.0;
/// Such letters stand on this part of a pixel across: on whole pixels the
/// gaps between small letters would differ.
const SHIFTS: f32 = 4.0;

/// Capitals that end in a straight line at the top, of both alphabets.
const FLAT_CAPITALS: &str = "HERTUNНЕРГИП";
/// Gap between glyphs in the atlas.
const GAP: u32 = 2;

/// Error while opening or rasterising a font.
#[derive(Debug, thiserror::Error)]
pub enum FontError {
    /// FreeType failed.
    #[error("FreeType: {0}")]
    FreeType(#[from] freetype::Error),
    /// The file cannot be read.
    #[error("{0}")]
    File(#[from] std::io::Error),
    /// The file is no font.
    #[error("{0}")]
    Tables(#[from] ttf_parser::FaceParsingError),
    /// A glyph does not fit into an atlas page.
    #[error("glyph {0:?} is larger than the {ATLAS_SIZE}×{ATLAS_SIZE} atlas")]
    GlyphTooLarge(char),
}

/// Where a glyph is and how to place it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphInfo {
    /// Atlas page.
    pub page: usize,
    /// Rectangle in the page: x, y, width, height (pixels).
    pub rect: [u32; 4],
    /// Bitmap offset from the pen (FreeType `bitmap_left`).
    pub left: i32,
    /// Bitmap top above the baseline (FreeType `bitmap_top`).
    pub top: i32,
    /// Horizontal advance in pixels.
    pub advance: f32,
}

/// One atlas page: how much each pixel is covered; the colour is white.
#[derive(Debug, Clone)]
pub struct AtlasPage {
    /// Coverage of the rows from [`Self::kept_from`] to the last one with a
    /// glyph, `ATLAS_SIZE` bytes each.
    coverage: Vec<u8>,
    /// The rows above are on the graphics card and full: nobody needs them
    /// here any more ([`Self::forget_uploaded`]).
    kept_from: u32,
    /// Where glyphs are (x, y, width, height): white, also where nothing is
    /// covered; between them the page is empty.
    glyphs: Vec<[u32; 4]>,
    /// The rows that changed since the last upload, first and end.
    changed: Option<[u32; 2]>,
    cursor: (u32, u32),
    row_height: u32,
}

impl AtlasPage {
    /// The page as RGBA8 pixels: the glyphs white, with the coverage in
    /// alpha.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = vec![0; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize];
        for &[x, y, w, h] in &self.glyphs {
            for row in y..y + h {
                let from = (row * ATLAS_SIZE + x) as usize;
                let to = from + w as usize;
                let (pixels, _) = out[from * 4..to * 4].as_chunks_mut::<4>();
                for (pixel, &c) in pixels.iter_mut().zip(self.covered(x, row, w)) {
                    *pixel = [255, 255, 255, c];
                }
            }
        }
        out
    }

    /// The coverage of `w` pixels of a row from `x` on, inside a glyph; none
    /// for a row that is not kept.
    pub fn covered(&self, x: u32, row: u32, w: u32) -> &[u8] {
        let Some(row) = row.checked_sub(self.kept_from) else {
            return &[];
        };
        let from = (row * ATLAS_SIZE + x) as usize;
        self.coverage.get(from..from + w as usize).unwrap_or(&[])
    }

    /// Lets go of the rows that no glyph can be added to; all of them have
    /// been uploaded. `full`: the glyphs that come go to another page.
    pub fn forget_uploaded(&mut self, full: bool) {
        let from = if full { ATLAS_SIZE } else { self.cursor.1 };
        let gone = from.saturating_sub(self.kept_from);
        if gone == 0 || self.changed.is_some() {
            return;
        }
        let gone = ((gone * ATLAS_SIZE) as usize).min(self.coverage.len());
        self.coverage.drain(..gone);
        self.coverage.shrink_to_fit();
        self.glyphs.retain(|g| g[1] >= from);
        self.glyphs.shrink_to_fit();
        self.kept_from = from;
    }

    /// Whether something changed since the last call; for those who take
    /// whole pages.
    pub fn take_dirty(&mut self) -> bool {
        self.changed.take().is_some()
    }

    /// The rows that changed since the last call: the first one, and their
    /// pixels like those of [`Self::pixels`].
    pub fn take_changed(&mut self) -> Option<(u32, Vec<u8>)> {
        let [first, end] = self.changed.take()?;
        Some((first, self.rows(first, end)))
    }

    /// The page as two bytes a pixel: the coverage, and 255 where a glyph is.
    pub fn pixels(&self) -> Vec<u8> {
        self.rows(0, ATLAS_SIZE)
    }

    fn rows(&self, first: u32, end: u32) -> Vec<u8> {
        let mut out = vec![0; ((end - first) * ATLAS_SIZE * 2) as usize];
        for &[x, y, w, h] in &self.glyphs {
            for row in y.max(first)..(y + h).min(end) {
                let at = ((row - first) * ATLAS_SIZE + x) as usize;
                let (pixels, _) = out[at * 2..(at + w as usize) * 2].as_chunks_mut::<2>();
                for (pixel, &c) in pixels.iter_mut().zip(self.covered(x, row, w)) {
                    *pixel = [c, 255];
                }
            }
        }
        out
    }

    fn new() -> Self {
        Self {
            coverage: Vec::new(),
            kept_from: 0,
            glyphs: Vec::new(),
            changed: Some([0, ATLAS_SIZE]),
            cursor: (GAP, GAP),
            row_height: 0,
        }
    }

    /// Finds room for a `w`×`h` glyph, left to right, rows as tall as their
    /// tallest glyph plus the gap. Every glyph keeps the gap of empty texels
    /// on all four sides, also at the page edges, so filtering samples the
    /// same neighbours wherever a glyph lands: the order glyphs are
    /// rasterised in (on first use or warmed up ahead,
    /// `docs/adr/0027-interface-hitches.md`) never changes the image.
    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if self.cursor.0 + w + GAP > ATLAS_SIZE {
            self.cursor = (GAP, self.cursor.1 + self.row_height);
            self.row_height = 0;
        }
        if self.cursor.1 + h + GAP > ATLAS_SIZE || w + 2 * GAP > ATLAS_SIZE {
            return None;
        }
        let at = self.cursor;
        self.cursor.0 += w + GAP;
        self.row_height = self.row_height.max(h + GAP);
        Some(at)
    }
}

/// A font face at one pixel size with its glyph atlases.
pub struct RasterFont {
    face: freetype::Face,
    spec: FaceSpec,
    glyphs: HashMap<char, Option<GlyphInfo>>,
    /// Atlas pages.
    pub pages: Vec<AtlasPage>,
    base_height: i32,
    line_height: f32,
    baseline: i32,
    /// Measures only: glyphs are loaded for their advance, never rendered
    /// into the atlas.
    metrics_only: bool,
    icons: Option<IconFace>,
    /// Letters at other sizes, by the size in [`STEPS`] of a pixel and how
    /// far they are moved to the right in [`SHIFTS`]; they lie on the same
    /// pages.
    sized: HashMap<(u32, u8, char), Option<GlyphInfo>>,
    /// The size a letter of another size has its height from, see
    /// [`RasterFont::even`].
    evened: HashMap<u32, u32>,
}

/// Where the icons of a font come from.
struct IconFace {
    face: freetype::Face,
    /// Characters for icons and those they have in the font.
    names: Vec<(char, usize)>,
}

impl IconFace {
    fn open(library: &freetype::Library, spec: &FaceSpec) -> Option<Self> {
        let (file, px) = spec.icons.as_ref()?;
        let open = || -> Result<Self, FontError> {
            let face = library.new_face(file, 0)?;
            face.set_pixel_sizes(0, *px)?;
            // FreeType's binding does not tell the names.
            let bytes = std::fs::read(file)?;
            let named = ttf_parser::Face::parse(&bytes, 0)?;
            // Matches original behaviour: only private use characters.
            let names = (0xE000_u32..=0xF8FF).filter_map(|code| {
                let glyph = named.glyph_index(char::from_u32(code)?)?;
                Some((icon_char(named.glyph_name(glyph)?), code as usize))
            });
            let names = names.collect();
            Ok(Self { face, names })
        };
        match open() {
            Ok(i) => Some(i),
            Err(e) => {
                tracing::error!("icon font {}: {e}", file.display());
                None
            }
        }
    }
}

impl std::fmt::Debug for RasterFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RasterFont")
            .field("spec", &self.spec)
            .field("glyphs", &self.glyphs.len())
            .field("pages", &self.pages.len())
            .finish_non_exhaustive()
    }
}

/// A rasterised face without its FreeType handle: what a background
/// warm-up hands over (`crate::FontWarmup`). FreeType handles cannot move
/// between threads; the rasterised glyphs and pages can.
#[derive(Debug, Clone)]
pub struct PreparedFont {
    spec: FaceSpec,
    glyphs: HashMap<char, Option<GlyphInfo>>,
    pages: Vec<AtlasPage>,
    base_height: i32,
    line_height: f32,
    baseline: i32,
}

impl PreparedFont {
    /// The face it was rasterised from.
    pub fn spec(&self) -> &FaceSpec {
        &self.spec
    }

    /// Characters with a known glyph entry (rasterised or known missing).
    pub fn knows(&self, c: char) -> bool {
        self.glyphs.contains_key(&c)
    }

    /// Atlas pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

impl RasterFont {
    /// Rasterises `chars` (in this order) that are not rasterised yet; for
    /// dynamic faces, ahead of their first use.
    pub fn warm(&mut self, chars: &[char]) -> Result<(), FontError> {
        for &c in chars {
            self.glyph_untimed(c)?;
        }
        Ok(())
    }

    /// The rasterised state without the FreeType handle.
    pub fn prepared(self) -> PreparedFont {
        PreparedFont {
            spec: self.spec,
            glyphs: self.glyphs,
            pages: self.pages,
            base_height: self.base_height,
            line_height: self.line_height,
            baseline: self.baseline,
        }
    }

    /// Continues from a prepared face: opens the FreeType face for glyphs
    /// not rasterised yet and takes over the prepared glyphs and pages (all
    /// marked for upload).
    pub fn from_prepared(
        library: &freetype::Library,
        prepared: PreparedFont,
    ) -> Result<Self, FontError> {
        let icons = IconFace::open(library, &prepared.spec);
        let face = library.new_face(&prepared.spec.file, 0)?;
        face.set_pixel_sizes(0, prepared.spec.px)?;
        let mut pages = prepared.pages;
        for page in &mut pages {
            page.changed = Some([0, ATLAS_SIZE]);
        }
        Ok(Self {
            face,
            spec: prepared.spec,
            glyphs: prepared.glyphs,
            pages,
            base_height: prepared.base_height,
            line_height: prepared.line_height,
            baseline: prepared.baseline,
            metrics_only: false,
            icons,
            sized: HashMap::default(),
            evened: HashMap::default(),
        })
    }

    /// Opens `spec` for measuring only (`docs/adr/0027-interface-hitches.md`):
    /// the same metrics and advances as [`RasterFont::open`] (the advance
    /// comes from loading the glyph; rendering it changes nothing), but
    /// glyphs are loaded when first measured and never rendered, so opening
    /// a face costs no rasterisation. [`GlyphInfo::rect`] is empty and
    /// `left`/`top` are 0 for such faces.
    pub fn open_metrics(library: &freetype::Library, spec: &FaceSpec) -> Result<Self, FontError> {
        let face = library.new_face(&spec.file, 0)?;
        face.set_pixel_sizes(0, spec.px)?;
        face.load_char('T' as usize, LoadFlag::DEFAULT)?;
        // The width of FreeType's numbers differs between systems.
        #[allow(clippy::unnecessary_cast)]
        let base_height = (face.glyph().metrics().height >> 6) as i32;
        Ok(Self {
            face,
            spec: spec.clone(),
            glyphs: HashMap::default(),
            pages: Vec::new(),
            base_height,
            line_height: 1.8 * base_height as f32,
            baseline: (14 * base_height) / 10,
            metrics_only: true,
            icons: IconFace::open(library, spec),
            sized: HashMap::default(),
            evened: HashMap::default(),
        })
    }

    /// Opens `spec.file` at `spec.px`. A static font rasterises every
    /// character in U+0020–U+FFFF it has; a dynamic one rasterises on use.
    pub fn open(library: &freetype::Library, spec: &FaceSpec) -> Result<Self, FontError> {
        let face = library.new_face(&spec.file, 0)?;
        face.set_pixel_sizes(0, spec.px)?;
        // Base height: floor of the hinted bounding-box height of "T".
        face.load_char('T' as usize, LoadFlag::DEFAULT)?;
        // The width of FreeType's numbers differs between systems.
        #[allow(clippy::unnecessary_cast)]
        let base_height = (face.glyph().metrics().height >> 6) as i32;
        let mut font = Self {
            face,
            spec: spec.clone(),
            glyphs: HashMap::default(),
            pages: vec![AtlasPage::new()],
            base_height,
            line_height: 1.8 * base_height as f32,
            baseline: (14 * base_height) / 10,
            metrics_only: false,
            icons: IconFace::open(library, spec),
            sized: HashMap::default(),
            evened: HashMap::default(),
        };
        if !spec.dynamic {
            let chars: Vec<char> = font
                .face
                .chars()
                .filter_map(|(code, _)| char::from_u32(code as u32))
                .filter(|c| (0x20..=0xFFFF).contains(&u32::from(*c)))
                .collect();
            for c in chars {
                font.glyph_untimed(c)?;
            }
        }
        Ok(font)
    }

    /// The face this was built from.
    pub fn spec(&self) -> &FaceSpec {
        &self.spec
    }

    /// Floor of the hinted height of "T".
    pub fn base_height(&self) -> i32 {
        self.base_height
    }

    /// Distance from the line top to the baseline.
    pub fn baseline(&self) -> i32 {
        self.baseline
    }

    /// The glyph for `c`, rasterising it if needed. `None` if the font has
    /// no glyph (it then has zero advance and draws nothing).
    pub fn glyph(&mut self, c: char) -> Result<Option<GlyphInfo>, FontError> {
        if let Some(known) = self.glyphs.get(&c) {
            return Ok(*known);
        }
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "glyphs").entered();
        self.glyph_untimed(c)
    }

    /// [`RasterFont::glyph`] without a hitch span (bulk rasterising).
    fn glyph_untimed(&mut self, c: char) -> Result<Option<GlyphInfo>, FontError> {
        if let Some(known) = self.glyphs.get(&c) {
            return Ok(*known);
        }
        let info = self.rasterise(c, None)?;
        self.glyphs.insert(c, info);
        Ok(info)
    }

    /// The nearest size at which capitals with a flat top are equally high.
    ///
    /// Each letter is fitted to whole rows by itself. At a few sizes that
    /// makes one of them a row higher than the others, which is a fifth of
    /// the height of small capitals. Only the height is taken from there,
    /// the letters stay as wide as they should be.
    fn even(&mut self, size: u32) -> Result<u32, FontError> {
        if let Some(known) = self.evened.get(&size) {
            return Ok(*known);
        }
        let mut found = size;
        for by in [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5] {
            let near = size.saturating_add_signed(by).max(1);
            if self.is_even(near)? {
                found = near;
                break;
            }
        }
        self.face.set_pixel_sizes(0, self.spec.px)?;
        self.evened.insert(size, found);
        Ok(found)
    }

    fn is_even(&self, size: u32) -> Result<bool, FontError> {
        let height = (size as f32 / STEPS * 64.0).round().max(64.0) as isize;
        self.face.set_char_size(0, height, 72, 72)?;
        let mut first = None;
        for c in FLAT_CAPITALS.chars() {
            if self.face.get_char_index(c as usize).is_none() {
                continue;
            }
            self.face.load_char(c as usize, LoadFlag::DEFAULT)?;
            let top = (self.face.glyph().metrics().horiBearingY as f32 / 64.0).ceil();
            if *first.get_or_insert(top) != top {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// A letter at a size in [`STEPS`] of a pixel, moved to the right by
    /// `shift` in [`SHIFTS`] of one.
    fn sized(&mut self, c: char, size: u32, shift: u8) -> Result<Option<GlyphInfo>, FontError> {
        if size == self.spec.px * STEPS as u32 && shift == 0 {
            return self.glyph(c);
        }
        if let Some(known) = self.sized.get(&(size, shift, c)) {
            return Ok(*known);
        }
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "glyphs").entered();
        let info = self.rasterise(c, Some((size, shift)))?;
        self.sized.insert((size, shift, c), info);
        Ok(info)
    }

    /// Where a letter of a text goes on the screen (x, y, width, height)
    /// and which picture it has. Other sizes than the font's own keep the
    /// widths of the stretched text, so every layout stays as it is; only
    /// the letters are made at their size and stand on whole rows.
    pub fn letter(
        &mut self,
        g: &PositionedGlyph,
        origin: [f32; 2],
        scale: f32,
    ) -> Result<Option<(GlyphInfo, [f32; 4])>, FontError> {
        // Line n starts at ceil(n × line height × scale).
        let line = (g.line as f32 * self.line_height * scale).ceil();
        let base = self.baseline as f32;
        if scale == 1.0 || !OWN_SIZES.contains(&scale) || !self.face.is_scalable() {
            let info = self.glyph(g.c)?;
            return Ok(info.map(|i| {
                let [_, _, w, h] = i.rect.map(|v| v as f32);
                let x = origin[0] + (g.x + i.left as f32) * scale;
                let y = origin[1] + line + (base - i.top as f32) * scale;
                (i, [x, y, w * scale, h * scale])
            }));
        }
        let size = (self.spec.px as f32 * scale * STEPS).round().max(1.0) as u32;
        // The nearest part of a pixel, then the pixel it is in.
        let at = ((origin[0] + g.x * scale) * SHIFTS).round();
        let pixel = (at / SHIFTS).floor();
        let shift = (at - pixel * SHIFTS) as u8;
        let info = self.sized(g.c, size, shift)?;
        Ok(info.map(|i| {
            let [_, _, w, h] = i.rect.map(|v| v as f32);
            let x = pixel + i.left as f32;
            let y = (origin[1] + line + base * scale).round() - i.top as f32;
            (i, [x, y, w, h])
        }))
    }

    fn rasterise(
        &mut self,
        c: char,
        size: Option<(u32, u8)>,
    ) -> Result<Option<GlyphInfo>, FontError> {
        let icon = ICONS.contains(&u32::from(c));
        let tall = match size {
            Some((size, _)) if !icon => self.even(size)?,
            Some((size, _)) => size,
            None => 0,
        };
        let (face, code, px) = if icon {
            let Some(i) = &self.icons else {
                return Ok(None);
            };
            match i.names.iter().find(|(n, _)| *n == c) {
                Some((_, code)) => {
                    let px = self.spec.icons.as_ref().map_or(self.spec.px, |(_, px)| *px);
                    (&i.face, *code, px)
                }
                None => return Ok(None),
            }
        } else {
            (&self.face, c as usize, self.spec.px)
        };
        if face.get_char_index(code).is_none() {
            return Ok(None);
        }
        if self.metrics_only {
            face.load_char(code, LoadFlag::DEFAULT)?;
            let advance = (face.glyph().advance().x as f32 / 64.0).max(0.0);
            return Ok(Some(GlyphInfo {
                page: 0,
                rect: [0; 4],
                left: 0,
                top: 0,
                advance,
            }));
        }
        let flags = LoadFlag::DEFAULT | LoadFlag::RENDER;
        if let Some((size, shift)) = size {
            // In 64ths of a pixel at 72 dots per inch.
            let units = |size: u32| {
                let part = size as f32 / (self.spec.px as f32 * STEPS);
                (px as f32 * part * 64.0).round().max(64.0) as isize
            };
            face.set_char_size(units(size), units(tall), 72, 72)?;
            let mut same = Matrix {
                xx: 0x1_0000,
                xy: 0,
                yx: 0,
                yy: 0x1_0000,
            };
            let across = |shift: f32| Vector {
                x: (shift / SHIFTS * 64.0) as _,
                y: 0,
            };
            face.set_transform(&mut same, &mut across(f32::from(shift)));
            let loaded = face.load_char(code, flags);
            // The slot keeps the letter.
            face.set_transform(&mut same, &mut across(0.0));
            face.set_pixel_sizes(0, px)?;
            loaded?;
        } else {
            face.load_char(code, flags)?;
        }
        let slot = face.glyph();
        let bitmap = slot.bitmap();
        let (w, h) = (bitmap.width().max(0) as u32, bitmap.rows().max(0) as u32);
        let pitch = bitmap.pitch().unsigned_abs() as usize;
        let advance = (slot.advance().x as f32 / 64.0).max(0.0);
        let (left, top) = (slot.bitmap_left(), slot.bitmap_top());
        let buffer = bitmap.buffer().to_vec();

        let page_index = self.pages.len() - 1;
        let at = match self.pages[page_index].place(w, h) {
            Some(at) => (page_index, at),
            None => {
                let mut page = AtlasPage::new();
                let at = page.place(w, h).ok_or(FontError::GlyphTooLarge(c))?;
                self.pages.push(page);
                (page_index + 1, at)
            }
        };
        let (page, (x, y)) = at;
        let target = &mut self.pages[page];
        let side = ATLAS_SIZE as usize;
        let top_row = (y - target.kept_from) as usize;
        let needed = (top_row + h as usize) * side;
        if target.coverage.len() < needed {
            target.coverage.resize(needed, 0);
        }
        for row in 0..h as usize {
            let at = (top_row + row) * side + x as usize;
            let line = &mut target.coverage[at..at + w as usize];
            for (col, out) in line.iter_mut().enumerate() {
                *out = buffer.get(row * pitch + col).copied().unwrap_or(0);
            }
        }
        target.glyphs.push([x, y, w, h]);
        if w > 0 && h > 0 {
            let [from, to] = target.changed.unwrap_or([y, y + h]);
            target.changed = Some([from.min(y), to.max(y + h)]);
        }
        Ok(Some(GlyphInfo {
            page,
            rect: [x, y, w, h],
            left,
            top,
            advance,
        }))
    }
}

impl GlyphSource for RasterFont {
    fn advance(&mut self, c: char) -> f32 {
        match self.glyph(c) {
            Ok(Some(g)) => g.advance,
            Ok(None) => 0.0,
            Err(e) => {
                tracing::warn!("glyph {c:?}: {e}");
                0.0
            }
        }
    }

    fn line_height(&self) -> f32 {
        self.line_height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploaded_rows_are_forgotten_and_the_last_one_goes_on() {
        let put = |page: &mut AtlasPage, w: u32, h: u32, v: u8| {
            let (x, y) = page.place(w, h).expect("room");
            let side = ATLAS_SIZE as usize;
            let needed = (y - page.kept_from + h) as usize * side;
            if page.coverage.len() < needed {
                page.coverage.resize(needed, 0);
            }
            for row in y..y + h {
                let at = (row - page.kept_from) as usize * side + x as usize;
                page.coverage[at..at + w as usize].fill(v);
            }
            page.glyphs.push([x, y, w, h]);
            let [a, b] = page.changed.unwrap_or([y, y + h]);
            page.changed = Some([a.min(y), b.max(y + h)]);
            [x, y, w, h]
        };
        let (mut page, mut whole) = (AtlasPage::new(), AtlasPage::new());
        // What the card has: rows are written where they changed.
        let mut card = vec![0_u8; (ATLAS_SIZE * ATLAS_SIZE * 2) as usize];
        for i in 0..200_u32 {
            let (w, h, v) = (40 + i % 7, 12 + i % 5, (i + 1) as u8);
            let at = put(&mut page, w, h, v);
            assert_eq!(at, put(&mut whole, w, h, v));
            if i % 3 == 0 {
                let (first, rows) = page.take_changed().expect("changed");
                let from = (first * ATLAS_SIZE * 2) as usize;
                card[from..from + rows.len()].copy_from_slice(&rows);
                page.forget_uploaded(false);
                // One row of glyphs at most.
                assert!(page.coverage.len() <= (20 * ATLAS_SIZE) as usize);
            }
        }
        let (first, rows) = page.take_changed().expect("changed");
        let from = (first * ATLAS_SIZE * 2) as usize;
        card[from..from + rows.len()].copy_from_slice(&rows);
        assert!(card == whole.pixels(), "the card has every glyph");
        page.forget_uploaded(true);
        assert!(page.coverage.is_empty() && page.glyphs.is_empty());
    }

    #[test]
    fn a_page_is_white_where_glyphs_are() {
        let mut page = AtlasPage::new();
        let at = (ATLAS_SIZE + 3) as usize;
        page.glyphs.push([3, 1, 2, 1]);
        page.coverage.resize(at + 2, 0);
        page.coverage[at] = 9;
        let rgba = page.rgba();
        assert_eq!(rgba.len(), (ATLAS_SIZE * ATLAS_SIZE * 4) as usize);
        assert_eq!(rgba[at * 4 - 4..at * 4], [0; 4]);
        assert_eq!(rgba[at * 4..at * 4 + 4], [255, 255, 255, 9]);
        // Nothing covered, but part of a glyph: sampling blends with it.
        assert_eq!(rgba[at * 4 + 4..at * 4 + 8], [255, 255, 255, 0]);
        assert_eq!(rgba[at * 4 + 8..at * 4 + 12], [0; 4]);
        // The same page for the interface: the shader makes the same colours.
        let made: Vec<u8> = page
            .pixels()
            .chunks(2)
            .flat_map(|p| [p[1], p[1], p[1], p[0]])
            .collect();
        assert!(made == rgba);
    }

    #[test]
    fn atlas_rows_and_pages() {
        let mut page = AtlasPage::new();
        assert_eq!(page.place(1000, 10), Some((2, 2)), "a gap at the page edge");
        assert_eq!(
            page.place(100, 20),
            Some((2, 14)),
            "new row below the tallest glyph + gap"
        );
        assert_eq!(page.place(10, 5), Some((104, 14)));
        assert_eq!(page.place(10, 2000), None);
        assert_eq!(page.place(1021, 5), None, "no room for the gaps");
    }

    /// The icons of the DLC's texts, by their names in its font.
    #[test]
    #[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
    fn icons_have_glyphs() {
        let root = std::path::PathBuf::from(
            std::env::var_os("ABYSSAL_GAME_DIR").expect("set ABYSSAL_GAME_DIR"),
        );
        let library = freetype::Library::init().unwrap();
        let icons = root.join("DLC/Home & Harbor/Content/Fonts/JosefinSans-Regular.ttf");
        let spec = FaceSpec {
            file: root.join("Content/Fonts/Exo2-SemiBold.otf"),
            px: 14,
            dynamic: true,
            icons: Some((icons, 14)),
        };
        let mut font = RasterFont::open(&library, &spec).unwrap();
        for name in ["up", "down", "timestep", "Up"] {
            let g = font.glyph(icon_char(name)).unwrap();
            assert!(
                g.is_some_and(|g| g.advance > 3.0 && g.rect[2] > 3),
                "{name}: {g:?}"
            );
        }
        assert_eq!(font.glyph(icon_char("no such icon")).unwrap(), None);
        assert!(font.advance('A') > 0.0);
    }

    /// Letters of a smaller text: as large as the text is, on whole pixels.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn letters_are_made_at_their_size() {
        let dir = std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR");
        let file = std::path::Path::new(&dir).join("Content/Fonts/Exo2-Medium.otf");
        let library = freetype::Library::init().expect("FreeType");
        let spec = FaceSpec {
            file,
            px: 20,
            dynamic: true,
            icons: None,
        };
        let mut font = RasterFont::open(&library, &spec).expect("a font");
        let glyph = |c, x| PositionedGlyph {
            c,
            x,
            line: 0,
            line_top: 0.0,
        };
        let at = |x| glyph('H', x);
        let (own, r) = font.letter(&at(3.0), [5.0, 7.0], 1.0).unwrap().unwrap();
        assert_eq!(r[2], own.rect[2] as f32);
        let (small, r) = font.letter(&at(3.0), [5.0, 7.0], 0.63).unwrap().unwrap();
        assert!(small.rect[3] < own.rect[3] && small.rect != own.rect);
        assert!((r[3] - own.rect[3] as f32 * 0.63).abs() <= 1.0, "{r:?}");
        assert!(r.iter().all(|v| v.fract() == 0.0), "{r:?}");
        // It stands on a quarter of a pixel: moved by whole pixels it is the
        // same picture, by a half another one of the same size.
        let place =
            |font: &mut RasterFont, x: f32| font.letter(&at(0.0), [x, 7.0], 0.63).unwrap().unwrap();
        let [(a, ra), (b, rb), (c, rc)] = [5.0, 9.0, 5.5].map(|x| place(&mut font, x));
        assert!(a == b && rb[0] - ra[0] == 4.0, "{ra:?} {rb:?}");
        assert!(
            a != c && (rc[2] - ra[2]).abs() <= 1.0 && rc[3] == ra[3],
            "{ra:?} {rc:?}"
        );
        // The middle of its ink moves by that half.
        let ink = |font: &RasterFont, (i, r): (GlyphInfo, [f32; 4])| {
            let [x, y, w, h] = i.rect.map(|v| v as usize);
            let (mut sum, mut at) = (0.0, 0.0);
            for row in y..y + h {
                for col in 0..w {
                    let v = font.pages[i.page].covered((x + col) as u32, row as u32, 1)[0];
                    sum += f32::from(v);
                    at += f32::from(v) * (r[0] + col as f32);
                }
            }
            at / sum
        };
        let moved = ink(&font, (c, rc)) - ink(&font, (a, ra));
        assert!((moved - 0.5).abs() < 0.1, "{moved}");
        // The same letter again; the next one at the full size as before.
        let again = font.letter(&at(3.0), [5.0, 7.0], 0.631).unwrap().unwrap();
        assert_eq!(again.0, small);
        let e = glyph('E', 0.0);
        let (big, _) = font.letter(&e, [0.0; 2], 1.0).unwrap().unwrap();
        assert_eq!(big.rect[3], own.rect[3]);
        // Far smaller ones are stretched.
        let (tiny, r) = font.letter(&at(0.0), [0.0; 2], 0.1).unwrap().unwrap();
        assert_eq!((tiny, r[2]), (own, own.rect[2] as f32 * 0.1));
        assert_eq!(font.pages.len(), 1);
    }

    /// No capital of a word sticks out at the top, whatever its size.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn capitals_are_equally_high_at_every_size() {
        let dir = std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR");
        let fonts = std::path::Path::new(&dir).join("Content/Fonts");
        let library = freetype::Library::init().expect("FreeType");
        let mut uneven = Vec::new();
        for name in [
            "Exo2-Light.otf",
            "Exo2-Medium.otf",
            "Exo2-SemiBold.otf",
            "Exo2-Bold.ttf",
        ] {
            for px in [10, 14, 18, 24, 32] {
                let spec = FaceSpec {
                    file: fonts.join(name),
                    px,
                    dynamic: true,
                    icons: None,
                };
                let mut font = RasterFont::open(&library, &spec).expect("a font");
                for part in 30..100 {
                    let scale = part as f32 / 100.0;
                    let mut top = |c| {
                        let g = PositionedGlyph {
                            c,
                            x: 0.0,
                            line: 0,
                            line_top: 0.0,
                        };
                        let (info, _) = font.letter(&g, [0.0; 2], scale).unwrap().unwrap();
                        info.top
                    };
                    let first = top('H');
                    let odd: String = FLAT_CAPITALS.chars().filter(|c| top(*c) != first).collect();
                    if !odd.is_empty() {
                        uneven.push(format!("{name} {px} at {scale}: {odd}"));
                    }
                }
            }
        }
        assert!(uneven.is_empty(), "{}: {uneven:#?}", uneven.len());
    }

    /// Rasterises a real font from the game install, if available.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn rasterises_install_fonts() {
        let root = std::path::PathBuf::from(
            std::env::var_os("ABYSSAL_GAME_DIR").expect("set ABYSSAL_GAME_DIR"),
        );
        let library = freetype::Library::init().unwrap();
        let spec = FaceSpec {
            file: root.join("Content/Fonts/Exo2-SemiBold.otf"),
            px: 14,
            dynamic: false,
            icons: None,
        };
        let mut font = RasterFont::open(&library, &spec).unwrap();
        assert!(
            font.base_height() > 5 && font.base_height() < 14,
            "{}",
            font.base_height()
        );
        assert!(font.advance('A') > 0.0);
        assert!(font.advance('Ж') > 0.0, "Exo 2 has Cyrillic");
        assert_eq!(font.advance('漢'), 0.0, "missing glyphs have zero advance");
        let cjk = FaceSpec {
            file: root.join("Content/Fonts/NotoSans/NotoSansCJKsc-Medium.otf"),
            px: 14,
            dynamic: true,
            icons: None,
        };
        let mut cjk = RasterFont::open(&library, &cjk).unwrap();
        assert!(cjk.advance('漢') > 0.0 && cjk.advance('한') > 0.0);
        // Measuring-only faces measure exactly like rasterised ones.
        let mut metrics = RasterFont::open_metrics(&library, &spec).unwrap();
        assert_eq!(metrics.base_height(), font.base_height());
        assert_eq!(metrics.line_height(), font.line_height());
        for c in (' '..='~').chain('А'..='я').chain("ёЁ№—«»…".chars()) {
            assert_eq!(metrics.advance(c), font.advance(c), "{c:?}");
        }
        assert!(metrics.pages.is_empty(), "nothing rendered");
    }
}
