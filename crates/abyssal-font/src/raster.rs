// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! FreeType rasterisation into glyph atlases with the original's metrics.
//! Rules: `docs/specs/ui-style.md` §2.5.

use abyssal_core::collections::HashMap;

use freetype::face::LoadFlag;

use crate::layout::GlyphSource;
use crate::select::FaceSpec;

/// Atlas page size in pixels.
pub const ATLAS_SIZE: u32 = 1024;
/// Gap between glyphs in the atlas.
const GAP: u32 = 2;

/// Error while opening or rasterising a font.
#[derive(Debug, thiserror::Error)]
pub enum FontError {
    /// FreeType failed.
    #[error("FreeType: {0}")]
    FreeType(#[from] freetype::Error),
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
    /// Coverage, `ATLAS_SIZE`² bytes.
    pub coverage: Vec<u8>,
    /// Where glyphs are (x, y, width, height): white, also where nothing is
    /// covered; between them the page is empty.
    glyphs: Vec<[u32; 4]>,
    /// Changed since the last upload.
    pub dirty: bool,
    cursor: (u32, u32),
    row_height: u32,
}

impl AtlasPage {
    /// The page as RGBA8 pixels: the glyphs white, with the coverage in
    /// alpha.
    pub fn rgba(&self) -> Vec<u8> {
        let mut out = vec![0; self.coverage.len() * 4];
        for &[x, y, w, h] in &self.glyphs {
            for row in y..y + h {
                let from = (row * ATLAS_SIZE + x) as usize;
                let to = from + w as usize;
                let (pixels, _) = out[from * 4..to * 4].as_chunks_mut::<4>();
                for (pixel, &c) in pixels.iter_mut().zip(&self.coverage[from..to]) {
                    *pixel = [255, 255, 255, c];
                }
            }
        }
        out
    }

    fn new() -> Self {
        Self {
            coverage: vec![0; (ATLAS_SIZE * ATLAS_SIZE) as usize],
            glyphs: Vec::new(),
            dirty: true,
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
        let face = library.new_face(&prepared.spec.file, 0)?;
        face.set_pixel_sizes(0, prepared.spec.px)?;
        let mut pages = prepared.pages;
        for page in &mut pages {
            page.dirty = true;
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
        })
    }

    /// Opens `spec.file` at `spec.px`. A static font rasterises every
    /// character in U+0020–U+FFFF it has; a dynamic one rasterises on use.
    pub fn open(library: &freetype::Library, spec: &FaceSpec) -> Result<Self, FontError> {
        let face = library.new_face(&spec.file, 0)?;
        face.set_pixel_sizes(0, spec.px)?;
        // Base height: floor of the hinted bounding-box height of "T".
        face.load_char('T' as usize, LoadFlag::DEFAULT)?;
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
        let info = self.rasterise(c)?;
        self.glyphs.insert(c, info);
        Ok(info)
    }

    fn rasterise(&mut self, c: char) -> Result<Option<GlyphInfo>, FontError> {
        if self.face.get_char_index(c as usize).is_none() {
            return Ok(None);
        }
        if self.metrics_only {
            self.face.load_char(c as usize, LoadFlag::DEFAULT)?;
            let advance = (self.face.glyph().advance().x as f32 / 64.0).max(0.0);
            return Ok(Some(GlyphInfo {
                page: 0,
                rect: [0; 4],
                left: 0,
                top: 0,
                advance,
            }));
        }
        self.face
            .load_char(c as usize, LoadFlag::DEFAULT | LoadFlag::RENDER)?;
        let slot = self.face.glyph();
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
        for row in 0..h as usize {
            for col in 0..w as usize {
                let coverage = buffer.get(row * pitch + col).copied().unwrap_or(0);
                let i = ((y as usize + row) * ATLAS_SIZE as usize) + x as usize + col;
                target.coverage[i] = coverage;
            }
        }
        target.glyphs.push([x, y, w, h]);
        target.dirty |= w > 0 && h > 0;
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
    fn a_page_is_white_where_glyphs_are() {
        let mut page = AtlasPage::new();
        let at = (ATLAS_SIZE + 3) as usize;
        page.glyphs.push([3, 1, 2, 1]);
        page.coverage[at] = 9;
        let rgba = page.rgba();
        assert_eq!(rgba.len(), page.coverage.len() * 4);
        assert_eq!(rgba[at * 4 - 4..at * 4], [0; 4]);
        assert_eq!(rgba[at * 4..at * 4 + 4], [255, 255, 255, 9]);
        // Nothing covered, but part of a glyph: sampling blends with it.
        assert_eq!(rgba[at * 4 + 4..at * 4 + 8], [255, 255, 255, 0]);
        assert_eq!(rgba[at * 4 + 8..at * 4 + 12], [0; 4]);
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
