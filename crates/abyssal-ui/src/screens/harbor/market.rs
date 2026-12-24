// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Beside the plan: the modules for sale, the panel about the chosen one,
//! and the choice of another device.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §5.

use abyssal_core::collections::HashSet;

use super::model::{About, Book, Device, HarborModel, Material, Sale, Tab, Yard};
use super::overview::ink;
use super::parts::{self, Hand, Picture, at, button, icon, list, px, rect, row_text, text};
use super::stores::fold;
use super::yard::{Chosen, Table};
use super::{Built, Control};
use crate::color::Color;
use crate::rect::Rect;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// The share of the window the list takes.
const LIST: f32 = 0.22;

/// What the player set in the list.
#[derive(Debug, Clone, Default)]
pub(super) struct Shop {
    /// Only modules with this in their names.
    pub filter: String,
    /// Only those whose technology is known.
    pub known_only: bool,
    /// Categories that are folded in; `None`: nobody has looked yet.
    pub folded: Option<HashSet<String>>,
    /// The device that is exchanged and the choice that is looked at.
    pub device: Option<(u16, usize)>,
}

fn named(ui: &Ui, name: &str, or: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(or)
}

fn red(ui: &Ui) -> Color {
    named(ui, "Red", Color::rgba(245, 105, 105, 255))
}

fn bright(ui: &Ui) -> Color {
    named(ui, "TextColorBright", Color::WHITE)
}

pub(super) fn build(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    m: &HarborModel,
    (table, shop): (&Table, &mut Shop),
    t: &dyn MenuTexts,
) {
    let y = &m.yard;
    let left = (size.w as f32 * LIST) as i32;
    let gap = px(ui, 8.0);
    let area = rect(left + gap, 0, size.w - left - gap, size.h);
    let canvas = ui.custom(Some(parent), at(area));
    ui.set_focusable(canvas, true);
    built.canvas = Some(canvas);
    let folded = shop.folded.get_or_insert_with(|| {
        // What can be bought is seen first.
        let shut = y
            .kinds
            .iter()
            .filter(|k| !k.known || k.count.is_some_and(|(n, most)| n as i32 >= most));
        shut.map(|k| k.id.clone()).collect()
    });
    let folded = folded.clone();
    sales(
        ui,
        built,
        parent,
        rect(0, 0, left, size.h),
        y,
        table,
        (shop, &folded),
        t,
    );
    let about = match &table.chosen {
        Chosen::Nothing => None,
        Chosen::Sale(id) => { y.kinds.iter().flat_map(|k| &k.sales) }
            .find(|s| s.id == *id)
            .map(|s| &s.about),
        Chosen::Block(b) => y.drawn.iter().find(|d| d.what == *b).map(|d| &d.about),
    };
    if let Some(device) = shop.device {
        let mut all = y.drawn.iter().flat_map(|d| &d.devices);
        if let Some(d) = all.find(|d| d.id == device.0) {
            exchange(ui, built, parent, area, d, device.1, t);
            return;
        }
    }
    let low = catalogs(ui, built, parent, area, &y.catalogs);
    if let Some(a) = about {
        // The buttons of the catalogs stay in sight.
        let area = rect(area.x, area.y, area.w, area.h - low);
        panel(ui, built, parent, area, a, &table.chosen, t);
    }
}

/// How wide a line of text is.
fn width(ui: &mut Ui, font: &'static str, line: &str) -> i32 {
    let font = ui.font(font);
    let size = font.and_then(|f| ui.text_renderer().measure(&f, line).ok());
    size.map_or(0, |(w, _)| w.ceil() as i32)
}

/// The buttons of the catalogs at the bottom on the right, each with its
/// name below; how high they are.
fn catalogs(ui: &mut Ui, built: &mut Built, parent: NodeId, area: Rect, all: &[Book]) -> i32 {
    if all.is_empty() {
        return 0;
    }
    let gap = px(ui, 15.0);
    let side = area.h * 9 / 100;
    let hand = Hand::new("SmallFont", Alignment::TOP_CENTER);
    // A word of the name in each line.
    let names: Vec<Vec<&str>> = all.iter().map(|b| b.name.split(' ').collect()).collect();
    let line = px(ui, 18.0);
    let lines = names.iter().map(Vec::len).max().unwrap_or(1) as i32;
    let below = line * lines + px(ui, 4.0);
    let mut x = area.right();
    for (k, (b, name)) in all.iter().zip(&names).enumerate().rev() {
        let widths = name.iter().map(|n| width(ui, "SmallFont", n));
        let words = widths.max().unwrap_or(0) + px(ui, 6.0);
        let wide = side.max(words);
        x -= wide;
        let y = area.bottom() - below - side;
        let place = at(rect(x + (wide - side) / 2, y, side, side));
        let (label, style) = if b.style.is_empty() {
            (b.name.as_str(), "GUIButtonSmallFreeScale")
        } else {
            ("", b.style.as_str())
        };
        let align = Alignment::CENTER;
        let button = ui.button(Some(parent), place, label, align, StyleRef::Named(style));
        ui.set_auto_scale(button, true, true);
        ui.set_enabled(button, b.open);
        ui.set_tooltip(button, Some(b.tooltip.clone()));
        built.controls.insert(button, Control::Catalog(k));
        for (n, word) in name.iter().enumerate() {
            let y = y + side + px(ui, 4.0) + line * n as i32;
            text(ui, parent, rect(x, y, wide, line), word, hand);
        }
        x -= gap;
    }
    side + below + gap
}

#[allow(clippy::too_many_arguments)]
fn sales(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    r: Rect,
    y: &Yard,
    table: &Table,
    (shop, folded): (&Shop, &HashSet<String>),
    t: &dyn MenuTexts,
) {
    let frame = ui.frame(Some(parent), at(r), StyleRef::Named("UpgradeUIFrame"));
    let pad = px(ui, 12.0);
    let line = px(ui, 30.0);
    let wide = r.w - 2 * pad;
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    let label = wide * 7 / 20;
    text(
        ui,
        frame,
        rect(pad, pad, label, line),
        &t.game("serverlog.filter"),
        hand,
    );
    let filter = ui.text_box(
        Some(frame),
        at(rect(pad + label, pad, wide - label, line)),
        &shop.filter,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.add_text_box_cross(filter);
    built.filter = Some(filter);
    let y0 = pad * 3 / 2 + line;
    let tick = ui.tick_box(
        Some(frame),
        at(rect(pad, y0, wide, line * 4 / 5)),
        &t.game("outpostbuilderui.showresearched"),
        StyleRef::Default,
    );
    ui.set_ticked(tick, shop.known_only);
    if let Some(words) = ui.tick_box_label(tick) {
        ui.set_auto_scale(words, true, true);
    }
    built.controls.insert(tick, Control::KnownOnly);
    // The box itself does not get smaller than its picture.
    let top = y0 + line.max(ui.rect(tick).h) + pad / 2;
    let l = list(
        ui,
        frame,
        rect(pad, top, wide, r.h - top - pad),
        px(ui, 5.0),
    );
    built.scrolls.push(l);
    let filter = shop.filter.trim().to_lowercase();
    for k in &y.kinds {
        if shop.known_only && !k.known {
            continue;
        }
        let open = !folded.contains(&k.id);
        let control = Control::Kind(k.id.clone());
        let (head, place) = fold(ui, built, l, "", open, control);
        let count = place.w / 4;
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
        let left = place.h / 4;
        let words = rect(left, 0, place.right() - count - left, place.h);
        let name = text(ui, head, words, &k.name, hand);
        if !k.known {
            ui.set_tooltip(
                head,
                Some(t.game("outpostbuilderui.categoryrequiresresearch")),
            );
        }
        let dim = named(ui, "TextColorDim", Color::rgba(228, 217, 167, 153));
        let mut color = if k.known { ink(ui) } else { red(ui) };
        if let Some((n, most)) = k.count {
            if n as i32 >= most {
                color = dim;
            }
            let hand = Hand::new("SubHeadingFont", Alignment::CENTER_RIGHT);
            let r = rect(place.right() - count, 0, count - left, place.h);
            let id = text(ui, head, r, &format!("{n}/{most}"), hand);
            ui.set_text_color(id, color);
            if k.known {
                let tip = t.game("outpostbuilderui.maxmodulecount.tooltip");
                ui.set_tooltip(head, Some(tip.replace("[count]", &most.to_string())));
            }
        }
        ui.set_text_color(name, color);
        for s in &k.sales {
            let known = s.research.is_none();
            let shown = if filter.is_empty() {
                open
            } else {
                // A secret is not given away by its name.
                !s.secret && s.about.name.to_lowercase().contains(&filter)
            };
            if shown && (known || !shop.known_only) {
                let chosen = table.chosen == Chosen::Sale(s.id.clone());
                sale(ui, built, l, s, chosen, t);
            }
        }
    }
}

/// A module for sale.
fn sale(ui: &mut Ui, built: &mut Built, l: NodeId, s: &Sale, chosen: bool, t: &dyn MenuTexts) {
    let content = ui.list_content(l);
    let (w, h) = (parts::row_width(ui, l), px(ui, 170.0));
    let b = ui.button(
        Some(content),
        Layout::abs(w, h),
        "",
        Alignment::CENTER,
        StyleRef::Named("UpgradeUIFrame"),
    );
    ui.set_fixed_size(b, true);
    ui.set_tooltip(b, Some(s.tooltip.clone()));
    let base = if s.full {
        named(ui, "Green", Color::rgba(144, 224, 98, 255))
    } else if s.open {
        Color::WHITE
    } else {
        red(ui)
    };
    let at_rest = if chosen {
        Color::rgba(101, 135, 121, 255)
    } else {
        base.scale(0.78)
    };
    ui.set_button_colors(b, at_rest, base.scale(0.86), base.scale(0.86));
    built.controls.insert(b, Control::Sale(s.id.clone()));
    let pad = px(ui, 12.0);
    let side = (w * 2 / 5).min(h - 2 * pad);
    if let Some(p) = s.portrait.as_ref().filter(|_| !s.secret) {
        let [pw, ph] = [p.place[2], p.place[3]];
        let k = side as f32 / pw.max(ph).max(1.0);
        let place = parts::middle(rect(pad, 0, side, h), (pw * k) as i32, (ph * k) as i32);
        let id = ui.custom(Some(b), at(place));
        built.pictures.insert(id, Picture::Photo(p.plain.clone()));
    }
    let x = pad * 2 + side;
    let wide = w - x - pad;
    let line = px(ui, 24.0);
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    text(ui, b, rect(x, pad, wide, line), &s.about.name, hand);
    if let Some(what) = &s.research {
        let words = format!("{}\n{what}", t.game("outpostbuilderui.requiredresearch"));
        let hand = Hand::wrapped("SubHeadingFont", Alignment::CENTER);
        let ask = ui.button(
            Some(b),
            at(rect(x, pad + line, wide, h - 2 * pad - line)),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_tooltip(ask, Some(t.game("outpostbuilderui.openresearchtab")));
        let place = rect(0, 0, wide, h - 2 * pad - line);
        let id = text(ui, ask, place, &words, hand);
        ui.set_auto_scale(id, true, true);
        let color = red(ui);
        ui.set_text_color(id, color);
        built.controls.insert(ask, Control::Tab(Tab::Research));
        return;
    }
    let hand = Hand::new("SmallFont", Alignment::CENTER_LEFT);
    let small = px(ui, 18.0);
    let mut y = pad + line;
    for (words, color) in [
        (
            t.game("outpostbuilderui.modulerequirements"),
            named(ui, "Orange", Color::WHITE),
        ),
        (s.steps.clone(), bright(ui)),
        (
            s.price.0.clone(),
            if s.price.1 { bright(ui) } else { red(ui) },
        ),
    ] {
        let id = text(ui, b, rect(x, y, wide, small), &words, hand);
        ui.set_text_color(id, color);
        y += small;
    }
    let place = rect(x, y + pad / 4, wide, h - y - pad);
    materials(ui, built, b, place, &s.about.materials);
}

/// Materials beside each other.
fn materials(ui: &mut Ui, built: &mut Built, parent: NodeId, r: Rect, all: &[Material]) {
    if all.is_empty() || r.h <= 0 {
        return;
    }
    let side = r.h.min(r.w / all.len() as i32).min(px(ui, 50.0));
    for (k, x) in all.iter().enumerate() {
        let place = rect(r.x + k as i32 * side, r.y, side, side);
        let cell = ui.frame(Some(parent), at(place), StyleRef::None);
        ui.set_tooltip(cell, Some(x.name.clone()));
        let inner = rect(0, 0, side, side);
        if let Some((i, color)) = &x.icon {
            let color = if x.enough { *color } else { color.scale(0.5) };
            let place = parts::inside(inner, side / 12);
            icon(ui, &mut built.pictures, cell, place, Some(i), color);
        }
        let hand = Hand::new("SmallFont", Alignment::BOTTOM_RIGHT);
        let id = text(ui, cell, inner, &x.count, hand);
        let color = if x.enough { bright(ui) } else { red(ui) };
        ui.set_text_color(id, color);
    }
}

/// The panel about a module in the corner of the plan.
fn panel(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    area: Rect,
    a: &About,
    chosen: &Chosen,
    t: &dyn MenuTexts,
) {
    let w = (area.w / 4).clamp(px(ui, 350.0), px(ui, 600.0)).min(area.w);
    let pad = px(ui, 14.0);
    let wide = w - 2 * pad;
    let line = px(ui, 26.0);
    let head = px(ui, 34.0);
    let rows = |n: usize| {
        if n == 0 {
            0
        } else {
            line * (n as i32 + 1) + pad / 2
        }
    };
    let materials_h = if a.materials.is_empty() {
        0
    } else {
        px(ui, 54.0)
    };
    let foot = if a.button.is_some() { px(ui, 40.0) } else { 0 };
    let progress = if a.progress.is_empty() { 0 } else { line * 2 };
    let fixed = 2 * pad
        + head
        + rows(a.features.len())
        + rows(a.needs.len())
        + materials_h
        + progress
        + foot;
    // The text takes what it needs, the panel never more than the plan.
    let words = if a.text.is_empty() { 0 } else { px(ui, 120.0) };
    let h = (fixed + words).min(area.h);
    let frame = ui.frame(
        Some(parent),
        at(rect(area.right() - w, area.y, w, h)),
        StyleRef::Named("GUIFrameListBox"),
    );
    built.detail = Some(frame);
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    text(ui, frame, rect(pad, pad, wide * 3 / 5, head), &a.name, hand);
    let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
    let place = rect(pad + wide * 3 / 5, pad, wide * 2 / 5, head);
    text(ui, frame, place, &a.category, hand);
    let body = rect(pad, pad + head, wide, h - 2 * pad - head - foot - progress);
    let l = list(ui, frame, body, 0);
    let content = ui.list_content(l);
    let wide_row = parts::row_width(ui, l);
    let heading = |ui: &mut Ui, key: &str| {
        let row = ui.frame(Some(content), Layout::abs(wide_row, line), StyleRef::None);
        ui.set_fixed_size(row, true);
        let hand = Hand::new("Font", Alignment::CENTER_LEFT);
        let id = text(ui, row, rect(0, 0, wide_row, line), &t.game(key), hand);
        let color = named(ui, "Orange", Color::WHITE);
        ui.set_text_color(id, color);
    };
    let entry = |ui: &mut Ui, what: &str, value: &str, color: Option<Color>| {
        let row = ui.frame(Some(content), Layout::abs(wide_row, line), StyleRef::None);
        ui.set_fixed_size(row, true);
        let half = wide_row * 3 / 5;
        let hand = Hand::new("Font", Alignment::CENTER_LEFT);
        text(ui, row, rect(0, 0, half, line), what, hand);
        let hand = Hand::new("SmallFont", Alignment::CENTER_RIGHT);
        let id = text(ui, row, rect(half, 0, wide_row - half, line), value, hand);
        if let Some(c) = color {
            ui.set_text_color(id, c);
        }
    };
    if !a.features.is_empty() {
        heading(ui, "OutpostBuilderUI.ModuleFeatures");
        for (what, value) in &a.features {
            entry(ui, what, value, None);
        }
    }
    if !a.needs.is_empty() || !a.materials.is_empty() {
        heading(ui, "OutpostBuilderUI.ModuleRequirements");
        for (what, value, there) in &a.needs {
            let color = if *there { bright(ui) } else { red(ui) };
            entry(ui, what, value, Some(color));
        }
        if !a.materials.is_empty() {
            let row = ui.frame(
                Some(content),
                Layout::abs(wide_row, materials_h),
                StyleRef::None,
            );
            ui.set_fixed_size(row, true);
            materials(
                ui,
                built,
                row,
                rect(0, 2, wide_row, materials_h - 4),
                &a.materials,
            );
        }
    }
    if !a.text.is_empty() {
        row_text(ui, l, &a.text, "SmallFont");
    }
    let mut y = h - pad - foot;
    if let Some((words, refused)) = &a.button {
        let place = rect(pad + wide / 8, y + pad / 4, wide * 3 / 4, foot - pad / 4);
        let b = button(ui, frame, place, words, "GUIButtonSmall");
        ui.set_enabled(b, refused.is_none());
        ui.set_tooltip(b, refused.clone());
        if let Chosen::Block(what) = chosen {
            built.controls.insert(b, Control::TakeBack(*what));
        }
    }
    y -= progress;
    if progress > 0 {
        let hand = Hand::wrapped("Font", Alignment::CENTER);
        let id = text(ui, frame, rect(pad, y, wide, progress), &a.progress, hand);
        let color = red(ui);
        ui.set_text_color(id, color);
    }
}

/// The choice of another device over the plan.
fn exchange(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    area: Rect,
    d: &Device,
    chosen: usize,
    t: &dyn MenuTexts,
) {
    let shade = ui.frame(
        Some(parent),
        at(area),
        StyleRef::Named("GUIBackgroundBlocker"),
    );
    built.detail = Some(shade);
    let n = d.choices.len();
    let Some(now) = d.choices.get(chosen) else {
        return;
    };
    let (w, h) = (area.w * 2 / 5, area.h / 2);
    let place = parts::middle(
        rect(0, 0, area.w, area.h),
        w.max(px(ui, 420.0)).min(area.w),
        h,
    );
    let green = named(ui, "Green", Color::rgba(144, 224, 98, 255));
    let color = |k: usize, faint: bool| {
        let c = &d.choices[k];
        let color = match (k, c.owned) {
            (0, _) => green,
            (_, true) => Color::rgba(243, 162, 50, 255),
            _ => Color::rgba(169, 169, 169, 255),
        };
        if faint { color.scale(0.5) } else { color }
    };
    // The one before and the one after stand beside it.
    let high = place.h * 11 / 20;
    let big = rect(place.x + place.w / 4, place.y, place.w / 2, high);
    let small = place.w / 6;
    let (before, after) = ((chosen + n - 1) % n, (chosen + 1) % n);
    if n > 1 {
        for (k, x) in [
            (before, place.x + small / 2),
            (after, place.right() - small * 3 / 2),
        ] {
            let r = rect(x, place.y + high / 4, small, high / 2);
            let drawing = d.choices[k].drawing.as_ref();
            icon(ui, &mut built.pictures, shade, r, drawing, color(k, true));
        }
    }
    let drawing = now.drawing.as_ref();
    icon(
        ui,
        &mut built.pictures,
        shade,
        big,
        drawing,
        color(chosen, false),
    );
    let line = px(ui, 30.0);
    let mut y = place.y + high + line / 3;
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER);
    text(ui, shade, rect(place.x, y, place.w, line), &now.name, hand);
    y += line;
    let hand = Hand::new("Font", Alignment::CENTER);
    let id = text(ui, shade, rect(place.x, y, place.w, line), &now.price, hand);
    let tone = if now.open { green } else { red(ui) };
    ui.set_text_color(id, tone);
    y += line + line / 3;
    let half = place.w / 2;
    let x = place.x + (place.w - half) / 2;
    let b = button(
        ui,
        shade,
        rect(x, y, half, line * 6 / 5),
        &now.button,
        "GUIButton",
    );
    ui.set_enabled(b, now.open);
    built.controls.insert(b, Control::Exchange(d.id, now.item));
    y += line * 7 / 5;
    let words = t.game("outpostswap.exit");
    let b = button(
        ui,
        shade,
        rect(x, y, half, line * 6 / 5),
        &words,
        "GUIButton",
    );
    built.controls.insert(b, Control::Device(None));
    let side = place.w / 12;
    for (style, k, x) in [
        ("GUIButtonToggleLeft", before, place.x - side),
        ("GUIButtonToggleRight", after, place.right()),
    ] {
        let r = rect(
            x.clamp(0, area.w - side),
            place.y + high / 2 - side,
            side,
            side * 2,
        );
        let b = ui.button(
            Some(shade),
            at(r),
            "",
            Alignment::CENTER,
            StyleRef::Named(style),
        );
        ui.set_enabled(b, n > 1);
        built.controls.insert(b, Control::Device(Some((d.id, k))));
    }
}
