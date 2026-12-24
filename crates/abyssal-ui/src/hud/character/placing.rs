// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The keys that work while the player aims to put something up, below the
//! place it would go to.
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §3.

use std::sync::Arc;

use abyssal_font::ResolvedFont;

use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::rect::Rect;
use crate::text::parse_rich;
use crate::ui::Ui;

/// Room around the text (px).
const PADDING: f32 = 2.0;

fn measured(ui: &mut Ui, text: &str) -> Option<(Arc<ResolvedFont>, f32, f32)> {
    let font = ui.font("SmallFont")?;
    let (w, h) = ui.text_renderer().measure(&font, text).ok()?;
    Some((font, w, h))
}

/// Where the text is drawn: from `at` to the right and down, inside the
/// screen.
pub fn place(ui: &mut Ui, at: [f32; 2], text: &str) -> Rect {
    let plain = parse_rich(text).0;
    let (w, h) = measured(ui, &plain).map_or((0.0, 0.0), |(_, w, h)| (w, h));
    let (w, h) = (w + 2.0 * PADDING, h + 2.0 * PADDING);
    let (sw, sh) = ui.screen();
    let x = at[0].min(sw as f32 - w).max(0.0);
    let y = at[1].min(sh as f32 - h).max(0.0);
    let [x, y, w, h] = [x.floor(), y.floor(), w.ceil(), h.ceil()].map(|v| v as i32);
    Rect::new(x, y, w, h)
}

/// Draws the text, in the colours it asks for.
pub fn draw(ui: &mut Ui, list: &mut UiDrawList, at: [f32; 2], text: &str) {
    if text.is_empty() {
        return;
    }
    let r = place(ui, at, text).to_f32();
    let (plain, rich) = parse_rich(text);
    let Some((font, ..)) = measured(ui, &plain) else {
        return;
    };
    list.rect(r, [0.0, 0.0, 0.0, 0.7]);
    let normal = ui.resources().styles.color("TextColorNormal");
    let color = normal.unwrap_or(Color::rgba(228, 217, 167, 255));
    let letters = ui.rich_text_colors(&plain, &rich, &plain, color);
    let from = [r[0] + PADDING, r[1] + PADDING];
    list.text(font, plain, from, color.to_f32());
    if let Some(DrawCmd::Text { colors, .. }) = list.cmds.last_mut() {
        *colors = letters;
    }
}
