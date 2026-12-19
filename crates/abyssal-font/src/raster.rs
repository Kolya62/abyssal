// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! FreeType rasterisation into glyph atlases with the original's metrics.
//! Rules: `docs/specs/ui-style.md` §2.5.

use std::collections::HashMap;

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

/// One atlas page: white RGB, coverage in alpha.
#[derive(Debug, Clone)]
pub struct AtlasPage {
    /// RGBA8 pixels, `ATLAS_SIZE`² × 4 bytes.
    pub rgba: Vec<u8>,
    /// Changed since the last upload.
    pub dirty: bool,
    cursor: (u32, u32),
    row_height: u32,
}

impl AtlasPage {
    fn new() -> Self {
        Self {
            rgba: vec![0; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize],
            dirty: true,
            cursor: (0, 0),
            row_height: 0,
        }
    }

    /// Finds room for a `w`×`h` glyph, left to right, rows as tall as their
    /// tallest glyph plus the gap.
    fn place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if self.cursor.0 + w > ATLAS_SIZE {
            self.cursor = (0, self.cursor.1 + self.row_height);
            self.row_height = 0;
        }
        if self.cursor.1 + h > ATLAS_SIZE || w > ATLAS_SIZE {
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

impl RasterFont {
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
            glyphs: HashMap::new(),
            pages: vec![AtlasPage::new()],
            base_height,
            line_height: 1.8 * base_height as f32,
            baseline: (14 * base_height) / 10,
        };
        if !spec.dynamic {
            let chars: Vec<char> = font
                .face
                .chars()
                .filter_map(|(code, _)| char::from_u32(code as u32))
                .filter(|c| (0x20..=0xFFFF).contains(&u32::from(*c)))
                .collect();
            for c in chars {
                font.glyph(c)?;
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
        let info = self.rasterise(c)?;
        self.glyphs.insert(c, info);
        Ok(info)
    }

    fn rasterise(&mut self, c: char) -> Result<Option<GlyphInfo>, FontError> {
        if self.face.get_char_index(c as usize).is_none() {
            return Ok(None);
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
                let i = (((y as usize + row) * ATLAS_SIZE as usize) + x as usize + col) * 4;
                target.rgba[i..i + 4].copy_from_slice(&[255, 255, 255, coverage]);
            }
        }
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
    fn atlas_rows_and_pages() {
        let mut page = AtlasPage::new();
        assert_eq!(page.place(1000, 10), Some((0, 0)));
        assert_eq!(
            page.place(100, 20),
            Some((0, 12)),
            "new row below the tallest glyph + gap"
        );
        assert_eq!(page.place(10, 5), Some((102, 12)));
        assert_eq!(page.place(10, 2000), None);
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
    }
}
