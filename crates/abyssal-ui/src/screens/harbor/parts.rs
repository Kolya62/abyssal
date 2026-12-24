// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the tabs of the management window are put together from: places in
//! pixels, panels with a picture behind them, icons, lists of texts.

use abyssal_core::collections::HashMap;

use std::sync::Arc;

use crate::UiDrawList;
use crate::color::Color;
use crate::draw::{TextureKey, UiImage};
use crate::hud::character::paint::{icon_fit, icon_quad, slot_icon_of, style_sprite, ui_sprite};
use crate::hud::inventory::Icon;
use crate::rect::Rect;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};
use abyssal_content::characters::appearance::HeadChoice;

/// Something the window draws itself.
#[derive(Debug, Clone)]
pub(super) enum Picture {
    /// An icon as large as fits.
    Icon(Icon, Color),
    /// The sprite of a style, so large that it covers its place.
    Cover(&'static str),
    /// A filled rectangle with a border.
    Plate(Color, Color, i32),
    /// The back of a column: a colour and a picture that fades out.
    Column(Color, Option<Icon>),
    /// A colour that fades out to the right.
    Fading(Color),
    /// A style's sprite as large as fits, upside down when folded out.
    Arrow(&'static str, bool),
    /// A picture that was made.
    Photo(Arc<UiImage>),
    /// Parts of the plan, in screen pixels.
    Shapes(Vec<Shape>),
    /// Somebody's face; the window draws it.
    Head(HeadChoice),
    /// Lines.
    Wires(Vec<super::research::Wire>),
}

/// A part of the plan; places are x, y, width, height.
#[derive(Debug, Clone)]
pub(super) enum Shape {
    /// Filled with the lines of a screen.
    Lines([f32; 4], Color),
    /// A border of this width.
    Border([f32; 4], Color, f32),
    /// Filled with a colour.
    Fill([f32; 4], Color),
    /// A picture that was made.
    Image([f32; 4], Arc<UiImage>, Color),
    /// An icon as large as fits.
    Icon([f32; 4], Icon, Color),
    /// The sprite of a style.
    Style([f32; 4], &'static str),
}

/// The pictures of the window by their components.
pub(super) type Pictures = HashMap<NodeId, Picture>;

/// A place in the parent, from its top left corner.
pub(super) fn at(r: Rect) -> Layout {
    Layout::abs(r.w.max(1), r.h.max(1)).offset(r.x, r.y)
}

/// A rectangle.
pub(super) fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

/// A length of the original's design in pixels.
pub(super) fn px(ui: &Ui, n: f32) -> i32 {
    (n * ui.scale().scale) as i32
}

/// An invisible part of the window.
pub(super) fn area(ui: &mut Ui, parent: NodeId, r: Rect) -> NodeId {
    let id = ui.frame(Some(parent), at(r), StyleRef::None);
    ui.set_focusable(id, false);
    id
}

/// An icon.
pub(super) fn icon(
    ui: &mut Ui,
    pictures: &mut Pictures,
    parent: NodeId,
    r: Rect,
    icon: Option<&Icon>,
    color: Color,
) {
    if let Some(i) = icon {
        let id = ui.custom(Some(parent), at(r));
        pictures.insert(id, Picture::Icon(i.clone(), color));
    }
}

/// How a text is written.
#[derive(Debug, Clone, Copy)]
pub(super) struct Hand {
    pub font: &'static str,
    pub align: Alignment,
    /// Over several lines; otherwise it is made narrower where it has to.
    pub wrap: bool,
}

impl Hand {
    pub(super) const fn new(font: &'static str, align: Alignment) -> Self {
        Self {
            font,
            align,
            wrap: false,
        }
    }

    pub(super) const fn wrapped(font: &'static str, align: Alignment) -> Self {
        Self {
            font,
            align,
            wrap: true,
        }
    }
}

/// A text in a place it never leaves.
pub(super) fn text(ui: &mut Ui, parent: NodeId, r: Rect, s: &str, hand: Hand) -> NodeId {
    // Matches original behaviour: a button lights up what lies in it
    // directly, and texts lie deeper. Otherwise their places would light up
    // instead of the button.
    let (parent, r) = if ui.is_button(parent) {
        (area(ui, parent, r), rect(0, 0, r.w, r.h))
    } else {
        (parent, r)
    };
    let id = ui.text(Some(parent), at(r), s, hand.align, StyleRef::Default);
    ui.set_text_options(id, Some(hand.font), hand.wrap, Some(false));
    ui.set_text_padding(id, [0.0; 4]);
    if !hand.wrap {
        ui.set_auto_scale(id, true, true);
    }
    ui.set_focusable(id, false);
    id
}

/// A panel with a heading and a picture behind its contents; returns the
/// place for those.
pub(super) fn panel(
    ui: &mut Ui,
    pictures: &mut Pictures,
    parent: NodeId,
    r: Rect,
    title: &str,
    background: &'static str,
) -> (NodeId, Rect) {
    // Matches original behaviour: the colours and sizes of the panels.
    let front = Color::rgba(25, 35, 35, 255);
    let back = front.scale(0.33);
    let line = px(ui, 1.0).max(1);
    let border = |c: Color| c.lerp(Color::WHITE, 0.1);
    let head = px(ui, 48.0).min(r.h / 3);
    let edge = px(ui, 16.0);
    let frame = area(ui, parent, r);
    let whole = ui.custom(Some(frame), at(rect(0, 0, r.w, r.h)));
    pictures.insert(whole, Picture::Plate(back, border(back), line));
    let body = rect(line, head, r.w - 2 * line, r.h - head - line);
    let picture = ui.custom(Some(frame), at(body));
    pictures.insert(picture, Picture::Cover(background));
    let bar = rect(0, 0, r.w, head);
    let plate = ui.custom(Some(frame), at(bar));
    pictures.insert(plate, Picture::Plate(front, border(front), line));
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER);
    let label = text(ui, frame, rect(edge, 0, r.w - 2 * edge, head), title, hand);
    ui.set_text_color(label, Color::WHITE);
    let inner = rect(edge, head + edge / 2, r.w - 2 * edge, r.h - head - edge);
    let place = area(ui, frame, inner);
    (place, rect(0, 0, inner.w, inner.h))
}

/// A list without a frame.
pub(super) fn list(ui: &mut Ui, parent: NodeId, r: Rect, gap: i32) -> NodeId {
    let l = ui.list_box(Some(parent), at(r), StyleRef::None);
    ui.set_list_spacing(l, gap);
    ui.set_list_selectable(l, false);
    ui.set_list_scroll_always(l, true);
    ui.recompute();
    l
}

/// The width rows of a list have.
pub(super) fn row_width(ui: &Ui, list: NodeId) -> i32 {
    ui.rect(ui.list_content(list)).w
}

/// A text over the whole width of a list, as high as it needs.
pub(super) fn row_text(ui: &mut Ui, list: NodeId, s: &str, font: &'static str) -> NodeId {
    let content = ui.list_content(list);
    let w = row_width(ui, list);
    let id = ui.text(
        Some(content),
        Layout::abs(w, 0),
        s,
        Alignment::TOP_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some(font), true, Some(false));
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_focusable(id, false);
    let h = ui.fit_text_height(id);
    ui.set_abs_size(id, [w, h.max(1)]);
    ui.set_fixed_size(id, true);
    id
}

/// A button of the management window.
pub(super) fn button(ui: &mut Ui, parent: NodeId, r: Rect, label: &str, style: &str) -> NodeId {
    let id = ui.button(
        Some(parent),
        at(r),
        label,
        Alignment::CENTER,
        StyleRef::Named(style),
    );
    ui.set_auto_scale(id, true, true);
    id
}

fn shape(ui: &mut Ui, s: &Shape, list: &mut UiDrawList) {
    let whole = |r: [f32; 4]| {
        let [x, y] = [r[0].round() as i32, r[1].round() as i32];
        let end = [(r[0] + r[2]).round() as i32, (r[1] + r[3]).round() as i32];
        rect(x, y, end[0] - x, end[1] - y)
    };
    match s {
        Shape::Lines(r, color) => {
            if let Some(sprite) = style_sprite(ui, "ScanLines", State::None) {
                ui_sprite(ui, list, &sprite, whole(*r), *color);
            }
        }
        Shape::Border(r, color, line) => border(list, *r, *color, *line),
        Shape::Fill(r, color) => list.rect(*r, color.to_f32()),
        Shape::Image(r, image, color) => {
            list.quad(
                TextureKey::Image(Arc::clone(image)),
                *r,
                None,
                color.to_f32(),
            );
        }
        Shape::Icon(r, i, color) => icon_fit(list, i, *r, *color, 1.0),
        Shape::Style(r, style) => {
            let color = ui.resources().styles.style(style).map(|s| s.color);
            let sprite = style_sprite(ui, style, State::None);
            if let Some(i) = sprite.and_then(|s| slot_icon_of(ui, &s)) {
                icon_fit(list, &i, *r, color.unwrap_or(Color::WHITE), 1.0);
            }
        }
    }
}

fn border(list: &mut UiDrawList, r: [f32; 4], color: Color, l: f32) {
    let c = color.to_f32();
    for side in [
        [r[0], r[1], r[2], l],
        [r[0], r[1] + r[3] - l, r[2], l],
        [r[0], r[1] + l, l, r[3] - 2.0 * l],
        [r[0] + r[2] - l, r[1] + l, l, r[3] - 2.0 * l],
    ] {
        list.rect(side, c);
    }
}

/// Draws a picture at its place.
pub(super) fn draw(ui: &mut Ui, id: NodeId, picture: &Picture, list: &mut UiDrawList) {
    let r = ui.rect(id).to_f32();
    match picture {
        Picture::Icon(i, color) => icon_fit(list, i, r, *color, 1.0),
        Picture::Plate(fill, edge, line) => {
            list.rect(r, fill.to_f32());
            border(list, r, *edge, *line as f32);
        }
        Picture::Column(color, picture) => {
            list.rect(r, color.to_f32());
            if let Some(i) = picture {
                let [sx, sy, sw, sh] = i.source;
                // The upper middle, as wide as the column.
                let h = (r[2] * 1.2).min(r[3]);
                let w = (sh * r[2] / h).min(sw);
                let bands = 24;
                for k in 0..bands {
                    let (a, b) = (k as f32 / bands as f32, (k + 1) as f32 / bands as f32);
                    let part = Icon {
                        source: [sx + (sw - w) / 2.0, sy + sh * a, w, sh * (b - a)],
                        ..i.clone()
                    };
                    let place = [r[0], r[1] + h * a, r[2], h * (b - a)];
                    let color = Color::WHITE.scale(100.0 * (1.0 - a) / 255.0);
                    icon_quad(list, &part, place, color);
                }
            }
            for k in 0..12 {
                let a = 1.0 - k as f32 / 12.0;
                let h = r[2] * 0.02;
                let place = [r[0], r[1] + k as f32 * h, r[2], h];
                list.rect(place, Color::BLACK.scale(a * 0.8).to_f32());
            }
        }
        Picture::Fading(color) => {
            let bands = 48;
            for k in 0..bands {
                let a = 1.0 - (k as f32 + 0.5) / bands as f32;
                let w = r[2] / bands as f32;
                let place = [r[0] + k as f32 * w, r[1], w, r[3]];
                list.rect(place, color.scale(a * 0.6).to_f32());
            }
        }
        Picture::Head(_) => {}
        Picture::Photo(image) => {
            list.quad(TextureKey::Image(Arc::clone(image)), r, None, [1.0; 4]);
        }
        Picture::Shapes(shapes) => {
            let clip = list.clip_inside(r);
            for s in shapes {
                shape(ui, s, list);
            }
            list.clip(clip);
        }
        Picture::Arrow(style, turned) => {
            let sprite = style_sprite(ui, style, State::None);
            let color = ui.resources().styles.style(style).map(|s| s.color);
            let Some(mut i) = sprite.and_then(|s| slot_icon_of(ui, &s)) else {
                return;
            };
            if *turned {
                // From the bottom to the top.
                i.source[1] += i.source[3];
                let [w, h] = [i.source[2], i.source[3]];
                let s = (r[2] / w).min(r[3] / h);
                let place = [
                    r[0] + (r[2] - w * s) / 2.0,
                    r[1] + (r[3] - h * s) / 2.0,
                    w * s,
                    h * s,
                ];
                i.source[3] = -h;
                icon_quad(list, &i, place, color.unwrap_or(Color::WHITE));
            } else {
                icon_fit(list, &i, r, color.unwrap_or(Color::WHITE), 1.0);
            }
        }
        Picture::Wires(wires) => {
            for w in wires {
                for pair in w.points.windows(2) {
                    let half = w.width / 2.0;
                    let (a, b) = (pair[0], pair[1]);
                    // Every piece goes along an axis; its ends meet.
                    let low = [a[0].min(b[0]) - half, a[1].min(b[1]) - half];
                    let high = [a[0].max(b[0]) + half, a[1].max(b[1]) - half];
                    let high = [high[0], high[1] + if a[1] == b[1] { w.width } else { 0.0 }];
                    let size = [high[0] - low[0], high[1] - low[1]];
                    let place = [r[0] + low[0], r[1] + low[1], size[0], size[1]];
                    list.rect(place, w.color.to_f32());
                }
            }
        }
        Picture::Cover(style) => {
            let sprite = style_sprite(ui, style, State::None);
            let Some(sprite) = sprite.and_then(|s| slot_icon_of(ui, &s)) else {
                return;
            };
            let [sx, sy, sw, sh] = sprite.source;
            if sw <= 0.0 || sh <= 0.0 || r[2] <= 0.0 || r[3] <= 0.0 {
                return;
            }
            // The middle of the picture, as much as has the place's shape.
            let scale = (r[2] / sw).max(r[3] / sh);
            let (w, h) = (r[2] / scale, r[3] / scale);
            let part = [sx + (sw - w) / 2.0, sy + (sh - h) / 2.0, w, h];
            let cut = Icon {
                source: part,
                ..sprite
            };
            // Matches original behaviour: darkened to 80 of 255.
            icon_fit(list, &cut, r, Color::rgba(80, 80, 80, 255), 1.0);
        }
    }
}

/// Texts that are put into a place side by side: how wide each may be.
pub(super) fn columns(width: i32, gap: i32, shares: &[f32]) -> Vec<Rect> {
    let free = (width - gap * (shares.len() as i32 - 1)).max(0) as f32;
    let sum: f32 = shares.iter().sum();
    let mut out = Vec::new();
    let mut x = 0;
    for s in shares {
        let w = (free * s / sum) as i32;
        out.push(rect(x, 0, w, 0));
        x += w + gap;
    }
    out
}

/// The same from top to bottom.
pub(super) fn rows(height: i32, gap: i32, shares: &[f32]) -> Vec<Rect> {
    { columns(height, gap, shares).into_iter() }
        .map(|c| rect(0, c.x, 0, c.w))
        .collect()
}

/// The place a column and a row share.
pub(super) fn cell(column: Rect, row: Rect) -> Rect {
    rect(column.x, row.y, column.w, row.h)
}

/// A place smaller by `by` on every side.
pub(super) fn inside(r: Rect, by: i32) -> Rect {
    rect(r.x + by, r.y + by, r.w - 2 * by, r.h - 2 * by)
}

/// The middle of a place of this size.
pub(super) fn middle(r: Rect, w: i32, h: i32) -> Rect {
    rect(r.x + (r.w - w) / 2, r.y + (r.h - h) / 2, w, h)
}
