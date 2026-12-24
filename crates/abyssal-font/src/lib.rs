// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fonts and text as the original draws them: font slots from UI style files,
//! per-language font choice, FreeType rasterisation into glyph atlases, the
//! original's metrics and line wrapping.
//! Rules: `docs/specs/ui-style.md` §2–4.

mod gpu;
mod layout;
mod raster;
mod scale;
mod select;
mod style;
mod warm;

pub use gpu::{TextItem, TextRenderer};
pub use layout::{GlyphSource, LineAlign, PositionedGlyph, layout, layout_aligned, measure, wrap};
pub use raster::{FontError, GlyphInfo, PreparedFont, RasterFont};
pub use scale::GuiScale;
pub use select::{Categories, FaceSpec, ResolvedFont, categories, icon_char, round_half_even};
pub use style::{
    FONT_SLOTS, FontDef, FontVariant, SizeEntry, SizeValue, StyleFile, collect_fonts, font_slot,
    parse_size_entries, pick_size,
};
pub use warm::{DYNAMIC_WARM_CHARS, FontWarmup, prepare};
