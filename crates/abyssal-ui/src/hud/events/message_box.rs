// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tutorial message boxes: the code-built layout, the slide in from below
//! and out to the right, closing by button, key and condition.
//! Rules: docs/specs/tutorial-runtime.md §4.2, docs/specs/event-actions.md
//! §11.4, docs/specs/gui-layout.md §10.10.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

use super::{FLASH_TIME, Flash, RichText, draw_style_all, rich_block};

/// Matches original behaviour: the open state advances by 2 per second
/// (0.5 s slide).
pub const OPEN_SPEED: f32 = 2.0;

/// Matches original behaviour: the default message box width at 1920 px,
/// before the type factor (`gui-layout.md` §10.10).
const DEFAULT_WIDTH: f32 = 400.0;

/// The slide animation shared by the in-game and tutorial boxes
/// (`tutorial-runtime.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Slide {
    /// Open state: 0…1 while opening, 1…2 while sliding out.
    pub open: f32,
    /// Closing (sliding out, then removed).
    pub closing: bool,
}

impl Slide {
    /// Advances the state; true once the box is gone (open state ≥ 2).
    pub fn update(&mut self, dt: f32) -> bool {
        if self.closing {
            self.open += OPEN_SPEED * dt;
            self.open >= 2.0
        } else {
            self.open = (self.open + OPEN_SPEED * dt).min(1.0);
            false
        }
    }

    /// Fully open and not closing (the close key works only then).
    pub fn fully_open(&self) -> bool {
        self.open >= 1.0 && !self.closing
    }

    /// The inner frame's offset from its top-centre anchor: up from below
    /// the screen to `rest_y`, then out to the right. A box closed before it
    /// finished opening sits at the resting position until the state
    /// reaches 1 (the original's quirk).
    pub fn offset(&self, screen: [f32; 2], rest_y: f32) -> [f32; 2] {
        if self.closing {
            if self.open < 1.0 {
                return [0.0, rest_y];
            }
            let t = smooth_step((self.open - 1.0).clamp(0.0, 1.0));
            [screen[0] * t, rest_y]
        } else {
            let t = smooth_step(self.open.clamp(0.0, 1.0));
            [0.0, screen[1] + (rest_y - screen[1]) * t]
        }
    }
}

/// The width of a message box of a type with `factor` (1.5 for in-game
/// and tutorial boxes, `gui-layout.md` §10.10).
pub fn box_width(screen_w: u32, factor: f32) -> i32 {
    let base = DEFAULT_WIDTH.max((DEFAULT_WIDTH * screen_w as f32 / 1920.0).trunc());
    (base * factor) as i32
}

/// The resting y of an inner frame of height `h`: 20 × GUI scale above the
/// lower inventory area's top (`tutorial-runtime.md` §4.2).
pub fn rest_y(inventory_top: i32, h: i32, g: f32) -> f32 {
    (inventory_top - h - (20.0 * g) as i32) as f32
}

/// An auto-close condition (`event-actions.md` §11.4 table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseOn {
    /// 1: the named input is held.
    Input(String),
    /// 2–6: a world condition, evaluated by the simulation (kind, value).
    World(u8, String),
}

impl CloseOn {
    /// From the event message's `(kind, value)`.
    pub fn from_kind(kind: u8, value: &str) -> Self {
        if kind == 1 {
            Self::Input(value.to_owned())
        } else {
            Self::World(kind, value.to_owned())
        }
    }
}

/// A tutorial-type message box (`MessageBoxAction` style `Tutorial`).
#[derive(Debug, Clone, PartialEq)]
pub struct TutorialBox {
    /// The action's identifier.
    pub identifier: String,
    /// The tag (`type="close"` closes by it).
    pub tag: String,
    /// Header text (resolved; empty in vanilla).
    pub header: String,
    /// Body text: rich text with the key names already in it.
    pub body: String,
    /// UI style of the icon (empty: no icon).
    pub icon_style: String,
    /// Has the close button.
    pub close_button: bool,
    /// The auto-close condition.
    pub close_on: Option<CloseOn>,
    /// The objective row that reopens this box.
    pub objective: Option<String>,
    /// The animation.
    pub slide: Slide,
    /// The inner frame's flash (auto-close: green).
    pub flash: Option<Flash>,
    /// The close button's flash (closed by key).
    pub button_flash: Option<Flash>,
}

impl TutorialBox {
    /// A new box, below the screen.
    pub fn new(
        identifier: &str,
        tag: &str,
        header: &str,
        body: &str,
        icon_style: &str,
        close_button: bool,
        close_on: Option<CloseOn>,
    ) -> Self {
        Self {
            identifier: identifier.to_owned(),
            tag: tag.to_owned(),
            header: header.to_owned(),
            body: body.to_owned(),
            icon_style: icon_style.trim().to_owned(),
            close_button,
            close_on,
            objective: None,
            slide: Slide::default(),
            flash: None,
            button_flash: None,
        }
    }

    /// Starts closing (no-op when already closing).
    pub fn close(&mut self) {
        self.slide.closing = true;
    }
}

/// The code-built layout of a tutorial box (`tutorial-runtime.md` §4.2),
/// relative to the inner frame's top-left.
#[derive(Debug, Clone, PartialEq)]
pub struct TutorialLayout {
    /// Inner frame size.
    pub size: [i32; 2],
    /// The icon image.
    pub icon: Option<Rect>,
    /// The header block (`None`: empty header).
    pub header: Option<RichText>,
    /// The body block.
    pub body: Option<RichText>,
    /// The close button.
    pub close: Option<Rect>,
}

/// Sizes of a horizontal stretch group (`gui-layout.md` §3): children of
/// relative widths `rel` and relative spacing `spacing` in `width` px.
/// Returns (x, width) per child.
pub fn stretch_row(width: i32, rel: &[f32], spacing: f32) -> Vec<(i32, i32)> {
    let w = width as f32;
    let n = rel.len() as f32;
    let total: f32 = rel.iter().map(|r| r * w).sum::<f32>() + (n - 1.0).max(0.0) * spacing * w;
    let f = if total <= 0.0 { 1.0 } else { w / total };
    let mut out = Vec::new();
    let mut pos = 0.0f32;
    for r in rel {
        let size = ((r * f * w).round() / w * w) as i32;
        let x = ((pos * w).round()) as i32;
        out.push((x, size));
        // The relative position grows by the child's share and the spacing,
        // then snaps to whole pixels.
        pos += size as f32 / w + spacing * f;
        pos = (pos * w).round() / w;
    }
    out
}

/// Lays out a tutorial box: `wrap(text, width)` wraps rich text into a
/// block of that width (its measured height). `screen_w` and the scales
/// give the width; `y_scale` the extra height.
pub fn tutorial_layout(
    b: &TutorialBox,
    screen_w: u32,
    y_scale: f32,
    wrap: &mut dyn FnMut(&str, i32) -> RichText,
) -> TutorialLayout {
    let width = box_width(screen_w, 1.5);
    let group_w = (width as f32 * 0.98) as i32;
    let has_icon = !b.icon_style.is_empty();
    let mut rel = Vec::new();
    if has_icon {
        rel.push(0.2);
    }
    rel.push(if has_icon { 0.65 } else { 0.85 });
    if b.close_button {
        rel.push(0.15);
    }
    let cols = stretch_row(group_w, &rel, 0.02);
    let content = cols[usize::from(has_icon)];
    let header = (!b.header.trim().is_empty()).then(|| wrap(&b.header, content.1));
    let body = (!b.body.trim().is_empty()).then(|| wrap(&b.body, content.1));
    let h = header.as_ref().map_or(0, |t| t.size[1]) + body.as_ref().map_or(0, |t| t.size[1]);
    let inner_h = h + (50.0 * y_scale) as i32;
    let group_h = (inner_h as f32 * 0.95) as i32;
    let gx = (width - group_w) / 2;
    let gy = (inner_h - group_h) / 2;
    // Content: a vertical group; centred when the header is empty.
    let mut header = header;
    let mut body = body;
    let mut y = if header.is_none() {
        gy + (group_h - h) / 2
    } else {
        gy
    };
    for block in [&mut header, &mut body].into_iter().flatten() {
        block.origin = [gx + content.0, y];
        y += block.size[1];
    }
    let icon = has_icon.then(|| {
        let ih = (group_h as f32 * 0.95) as i32;
        Rect::new(gx + cols[0].0, gy + (group_h - ih) / 2, cols[0].1, ih)
    });
    let close = b.close_button.then(|| {
        let (hx, hw) = *cols.last().unwrap_or(&(0, 0));
        let (bw, bh) = ((hw as f32 * 0.3) as i32, (group_h as f32 * 0.5) as i32);
        Rect::new(gx + hx + (hw - bw) / 2, gy + (group_h - bh) / 2, bw, bh)
    });
    TutorialLayout {
        size: [width, inner_h],
        icon,
        header,
        body,
        close,
    }
}

/// Where the inner frame of a box with `layout` is drawn now.
pub fn frame_rect(slide: &Slide, size: [i32; 2], screen: [f32; 2], rest: f32) -> Rect {
    let off = slide.offset(screen, rest);
    Rect::new(
        ((screen[0] as i32 - size[0]) / 2) + off[0] as i32,
        off[1] as i32,
        size[0],
        size[1],
    )
}

/// Draws a tutorial box at `frame` (its inner frame rectangle).
pub fn draw_tutorial(
    ui: &mut Ui,
    list: &mut UiDrawList,
    b: &TutorialBox,
    layout: &TutorialLayout,
    frame: Rect,
    close_hover: bool,
) {
    let frame_style = ui
        .resources()
        .styles
        .style("GUIMessageBox.Tutorial")
        .and_then(|s| s.child("GUIFrame"))
        .cloned();
    let text_color = frame_style
        .as_ref()
        .map_or(Color::rgba(228, 217, 167, 255), |s| s.text_color);
    if let Some(st) = &frame_style
        && let Some(sprite) = st.sprites_for(State::None).next().cloned()
    {
        paint::ui_sprite(ui, list, &sprite, frame, st.color);
    }
    if let Some(f) = b.flash {
        super::draw_flash(ui, list, frame, f);
    }
    let at = |r: Rect| Rect::new(frame.x + r.x, frame.y + r.y, r.w, r.h);
    if let Some(r) = layout.icon {
        let color = ui
            .resources()
            .styles
            .style(&b.icon_style)
            .map_or(Color::WHITE, |s| s.color);
        draw_style_all(ui, list, &b.icon_style, State::None, at(r), Some(color));
    }
    let bright = paint::named(ui, "TextColorBright", Color::WHITE);
    if let Some(h) = &layout.header {
        rich_block(ui, list, h, [frame.x, frame.y], bright);
    }
    if let Some(t) = &layout.body {
        rich_block(ui, list, t, [frame.x, frame.y], text_color);
    }
    if let Some(r) = layout.close {
        let state = if close_hover {
            State::Hover
        } else {
            State::None
        };
        draw_style_all(ui, list, "UIToggleButton", state, at(r), None);
        if let Some(f) = b.button_flash {
            super::draw_flash(ui, list, at(r), f);
        }
    }
}

/// A box flashing green (auto-close, key press).
pub fn green_flash(ui: &Ui) -> Flash {
    Flash {
        color: paint::named(ui, "Green", Color::rgba(0, 255, 0, 255)),
        left: FLASH_TIME,
        duration: FLASH_TIME,
    }
}
