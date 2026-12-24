// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the link tool of Home & Harbor shows over the world while it is in
//! hand: the link being made, and a hint beside the mouse.
//! Rules: `docs/specs/home-harbor/08-devices.md` §9.

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::rect::Rect;
use crate::ui::Ui;

/// Width of the line (px).
const LINE: f32 = 3.0;
/// How far the hint is from the mouse (reference px).
const BESIDE: f32 = 20.0;
/// Room around the hint (px).
const PADDING: f32 = 2.0;

/// The model, in screen px.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkHud {
    /// Where the link being made starts.
    pub from: Option<[f32; 2]>,
    /// The mouse.
    pub mouse: [f32; 2],
    /// The hint beside it.
    pub hint: String,
}

fn line(list: &mut UiDrawList, a: [f32; 2], b: [f32; 2], color: Color) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    if length < 1.0 {
        return;
    }
    list.cmds.push(DrawCmd::Rotated {
        texture: TextureKey::White,
        dst: [a[0], a[1] - LINE / 2.0, length, LINE],
        src: None,
        color: color.to_f32(),
        rotation: d[1].atan2(d[0]),
        pivot: a,
    });
}

/// Where the hint is drawn: beside the mouse, inside the screen.
pub fn hint_rect(ui: &mut Ui, m: &LinkHud) -> Rect {
    let font = ui.font("SmallFont");
    let size = font.and_then(|f| ui.text_renderer().measure(&f, &m.hint).ok());
    let (w, h) = size.unwrap_or_default();
    let (w, h) = (w + 2.0 * PADDING, h + 2.0 * PADDING);
    let beside = (BESIDE * ui.scale().scale).trunc();
    let (sw, sh) = ui.screen();
    // Ours: at the right edge it moves to the left of the mouse.
    let right = m.mouse[0] + beside;
    let x = if right + w > sw as f32 {
        m.mouse[0] - beside - w
    } else {
        right
    };
    let y = m.mouse[1].min(sh as f32 - h).max(0.0);
    Rect::new(
        x.max(0.0) as i32,
        y as i32,
        w.ceil() as i32,
        h.ceil() as i32,
    )
}

/// Draws the link being made and the hint.
pub fn draw(ui: &mut Ui, list: &mut UiDrawList, m: &LinkHud) {
    let named = |ui: &Ui, name: &str, d| ui.resources().styles.color(name).unwrap_or(d);
    let green = named(ui, "Green", Color::rgba(154, 213, 163, 255));
    if let Some(from) = m.from {
        line(list, from, m.mouse, green);
    }
    if m.hint.is_empty() {
        return;
    }
    let r = hint_rect(ui, m);
    list.rect(
        [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
        [0.0, 0.0, 0.0, 0.7],
    );
    let color = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
    if let Some(font) = ui.font("SmallFont") {
        let at = [r.x as f32 + PADDING, r.y as f32 + PADDING];
        list.text(font, m.hint.as_str(), at, color.to_f32());
    }
}
