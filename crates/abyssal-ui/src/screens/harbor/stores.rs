// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Resources: a summary, what stands behind the chosen one, and the goods
//! in the outpost's cabinets.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §4.

use abyssal_core::collections::HashSet;

use super::model::{Behind, HarborModel, RecipeRow, Shelf, Tab, Works};
use super::overview::{ink, log_lines};
use super::parts::{
    self, Hand, Picture, Pictures, at, columns, icon, list, px, rect, row_width, text,
};
use super::{Built, Control};
use crate::color::Color;
use crate::rect::Rect;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// Goods beside each other.
const BESIDE: usize = 10;

/// What is folded out.
#[derive(Debug, Clone, Default)]
pub(super) struct Folds {
    /// The chosen resource.
    pub resource: Option<String>,
    /// Sections of it, by [`Section`].
    pub sections: HashSet<Section>,
    /// Shelves, by [`Shelf::id`].
    pub shelves: HashSet<String>,
}

/// A section of a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Section {
    Stations,
    Others,
    History,
}

pub(super) fn build(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    m: &HarborModel,
    folds: &Folds,
    t: &dyn MenuTexts,
) {
    let gap = px(ui, 12.0);
    let c = columns(size.w, gap, &[0.2, 0.46, 0.34]);
    let head = px(ui, 30.0);
    let body = |k: usize| rect(c[k].x, head + gap / 2, c[k].w, size.h - head - gap / 2);
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    text(
        ui,
        parent,
        rect(c[0].x, 0, c[0].w, head),
        &t.game("Summary"),
        hand,
    );
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER);
    let place = rect(c[2].x, 0, c[2].w, head);
    text(ui, parent, place, &t.game("Label.Storage"), hand);

    summary(ui, built, parent, body(0), m, folds);
    let chosen = folds.resource.as_ref();
    let behind = chosen.and_then(|id| m.stores.behind.iter().find(|b| b.id == *id));
    if let Some(b) = behind {
        details(ui, built, parent, body(1), b, folds, t);
    }
    storage(ui, built, parent, body(2), &m.stores.shelves, folds);
}

fn summary(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    r: Rect,
    m: &HarborModel,
    folds: &Folds,
) {
    let l = list(ui, parent, r, px(ui, 8.0));
    let content = ui.list_content(l);
    let w = row_width(ui, l);
    let h = (r.h / 10).max(px(ui, 52.0));
    for e in &m.stores.list {
        let row = ui.button(
            Some(content),
            Layout::abs(w, h),
            "",
            Alignment::CENTER,
            StyleRef::Named("UpgradeUIFrame"),
        );
        ui.set_fixed_size(row, true);
        ui.set_rich_tooltip(row, Some(e.tooltip.clone()));
        let green = Color::rgba(144, 224, 98, 255);
        let glow = ui.frame(
            Some(row),
            at(rect(0, 0, w, h)),
            StyleRef::Named("InnerGlow"),
        );
        let chosen = folds.resource.as_ref() == Some(&e.id);
        let shine = green.scale(0.8);
        let normal = if chosen { shine } else { Color::TRANSPARENT };
        ui.set_state_colors(
            glow,
            [normal, green.scale(0.66), shine, shine, Color::TRANSPARENT],
        );
        ui.set_focusable(glow, false);
        let side = h * 3 / 5;
        let pad = w / 30;
        let tint = ink(ui);
        let place = rect(pad, (h - side) / 2, side, side);
        icon(ui, &mut built.pictures, row, place, e.icon.as_ref(), tint);
        let x = pad * 2 + side;
        let change = w / 4;
        let hand = Hand::new("SubHeadingFont", Alignment::BOTTOM_LEFT);
        text(
            ui,
            row,
            rect(x, h / 10, w - x - pad, h * 2 / 5),
            &e.name,
            hand,
        );
        let hand = Hand::new("Font", Alignment::TOP_LEFT);
        let place = rect(x, h / 2, w - x - pad - change, h * 2 / 5);
        text(ui, row, place, &e.amount, hand);
        let hand = Hand::new("IconFont", Alignment::TOP_RIGHT);
        text(
            ui,
            row,
            rect(w - change - pad, h / 2, change, h * 2 / 5),
            &e.change,
            hand,
        );
        built.controls.insert(row, Control::Resource(e.id.clone()));
    }
}

/// A heading that folds its section out and in.
pub(super) fn fold(
    ui: &mut Ui,
    built: &mut Built,
    list: NodeId,
    title: &str,
    open: bool,
    control: Control,
) -> (NodeId, Rect) {
    let content = ui.list_content(list);
    let (w, h) = (row_width(ui, list), px(ui, 38.0));
    let b = ui.button(
        Some(content),
        Layout::abs(w, h),
        "",
        Alignment::CENTER,
        StyleRef::Named("GUIFrameCategory"),
    );
    ui.set_fixed_size(b, true);
    let side = h * 3 / 5;
    let arrow = rect(w - side - h / 3, (h - side) / 2, side, side);
    let style = "GUIButtonVerticalArrowFreeScale";
    let place = ui.custom(Some(b), at(arrow));
    built.pictures.insert(place, Picture::Arrow(style, open));
    built.controls.insert(b, control);
    let middle = rect(h, 0, w - 2 * h - h / 3, h);
    if !title.is_empty() {
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER);
        text(ui, b, middle, title, hand);
    }
    (b, middle)
}

fn details(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    r: Rect,
    b: &Behind,
    folds: &Folds,
    t: &dyn MenuTexts,
) {
    let frame = ui.frame(Some(parent), at(r), StyleRef::Default);
    let edge = px(ui, 16.0);
    let inner = parts::inside(rect(0, 0, r.w, r.h), edge);
    let l = list(ui, frame, inner, px(ui, 5.0));
    built.scrolls.push(l);
    let open = |s: Section| folds.sections.contains(&s);
    for (all, section, key) in [
        (
            &b.stations,
            Section::Stations,
            "outpostbuilderui.workstations",
        ),
        (
            &b.others,
            Section::Others,
            "outpostbuilderui.othergenerators",
        ),
    ] {
        // Nothing of that kind makes it: no heading either.
        if all.is_empty() {
            continue;
        }
        let shown = open(section);
        fold(ui, built, l, &t.game(key), shown, Control::Section(section));
        for w in all.iter().filter(|_| shown) {
            works(ui, built, l, w, t);
        }
    }
    let shown = open(Section::History) && !b.log.is_empty();
    let control = Control::Section(Section::History);
    let (head, _) = fold(ui, built, l, &b.history, shown, control);
    ui.set_enabled(head, !b.log.is_empty());
    if shown {
        log_lines(ui, l, &b.log);
    }
}

/// A row of a list.
fn row(ui: &mut Ui, list: NodeId, h: i32) -> (NodeId, i32) {
    let content = ui.list_content(list);
    let w = row_width(ui, list);
    let id = ui.frame(Some(content), Layout::abs(w, h), StyleRef::None);
    ui.set_fixed_size(id, true);
    (id, w)
}

fn item(
    ui: &mut Ui,
    p: &mut Pictures,
    parent: NodeId,
    r: Rect,
    i: Option<&(crate::hud::inventory::Icon, Color)>,
) {
    if let Some((i, color)) = i {
        icon(ui, p, parent, r, Some(i), *color);
    }
}

fn dim(ui: &Ui) -> Color {
    let known = ui.resources().styles.color("TextColorDim");
    known.unwrap_or(Color::rgba(228, 217, 167, 153))
}

/// A workstation or a device with what it makes.
fn works(ui: &mut Ui, built: &mut Built, l: NodeId, w: &Works, t: &dyn MenuTexts) {
    let red = ui.resources().styles.color("Red").unwrap_or(Color::WHITE);
    let high = px(ui, 56.0);
    let line = px(ui, 30.0);
    let pad = px(ui, 10.0);
    let (head, wide) = row(ui, l, high);
    let side = high * 9 / 10;
    let p = &mut built.pictures;
    item(
        ui,
        p,
        head,
        rect(pad, (high - side) / 2, side, side),
        w.icon.as_ref(),
    );
    let people = if w.station { wide * 3 / 10 } else { 0 };
    let x = pad * 2 + side;
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    text(
        ui,
        head,
        rect(x, 0, wide - x - people - pad, high),
        &w.name,
        hand,
    );
    if w.station && w.people.is_empty() {
        let place = rect(wide - high - pad, pad / 2, high - pad, high - pad);
        let style = StyleRef::Named("DwellerUIWorkstationAssignButton");
        let b = ui.button(Some(head), at(place), "", Alignment::CENTER, style);
        ui.set_tooltip(b, Some(t.game("outpostbuilderui.assigndweller")));
        built.controls.insert(b, Control::Tab(Tab::Dwellers));
        let (r, wide) = row(ui, l, line);
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER);
        let words = t.game("outpostbuilderui.nodwellerassigned");
        let id = text(ui, r, rect(pad, 0, wide - 2 * pad, line), &words, hand);
        ui.set_text_color(id, red);
        return;
    }
    if w.station {
        let words = if w.people.len() == 1 {
            t.game("outpostbuilderui.dwellerslayoutsingular")
        } else {
            let words = t.game("outpostbuilderui.dwellerslayout");
            words.replace("[amount]", &w.people.len().to_string())
        };
        let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
        let id = text(
            ui,
            head,
            rect(wide - people - pad, 0, people, high),
            &words,
            hand,
        );
        ui.set_tooltip(id, Some(w.people.join("\n")));
        ui.set_focusable(id, true);
    }
    if let Some(limit) = &w.limit {
        let (r, wide) = row(ui, l, line);
        let hand = Hand::new("Font", Alignment::CENTER_LEFT);
        let id = text(ui, r, rect(pad, 0, wide - 2 * pad, line), limit, hand);
        ui.set_text_color(id, red);
    }
    for e in &w.makes {
        let (r, wide) = row(ui, l, line);
        ui.set_rich_tooltip(r, Some(e.tooltip.clone()));
        let mut x = if e.deeper { pad * 3 } else { pad };
        if e.icon.is_some() {
            item(
                ui,
                &mut built.pictures,
                r,
                rect(x, 1, line - 2, line - 2),
                e.icon.as_ref(),
            );
            x += line + pad / 2;
        }
        let hand = Hand::new("IconFont", Alignment::CENTER_LEFT);
        let id = text(ui, r, rect(x, 0, wide - x - pad, line), &e.text, hand);
        if e.idle {
            let color = dim(ui);
            ui.set_text_color(id, color);
        }
    }
    for e in &w.recipes {
        recipe(ui, built, l, w.id, e, t);
    }
}

fn recipe(
    ui: &mut Ui,
    built: &mut Built,
    l: NodeId,
    station: i32,
    e: &RecipeRow,
    t: &dyn MenuTexts,
) {
    let high = px(ui, 50.0);
    let pad = px(ui, 10.0);
    let (r, wide) = row(ui, l, high);
    ui.set_rich_tooltip(r, Some(e.tooltip.clone()));
    let tick = high * 3 / 5;
    let place = rect(pad, (high - tick) / 2, tick, tick);
    let b = ui.tick_box(Some(r), at(place), "", StyleRef::Default);
    ui.set_ticked(b, e.on);
    ui.set_tooltip(b, Some(t.game("outpostbuilderui.disablecraftingcheckbox")));
    built.controls.insert(b, Control::Recipe(station, e.hash));
    let x = pad * 2 + tick;
    let side = high * 4 / 5;
    let arrow = high / 2;
    // Icon and words on both sides of the arrow.
    let words = (wide - x - 2 * side - arrow - pad * 4) / 2;
    let y = (high - side) / 2;
    let p = &mut built.pictures;
    item(ui, p, r, rect(x, y, side, side), e.input.0.as_ref());
    let a = rect(x + side + pad / 2, 0, words, high * 3 / 5);
    let owned = rect(a.x, high * 3 / 5, words, high * 2 / 5);
    let mid = a.x + words + pad / 2;
    let style = "GUIButtonHorizontalArrowFreeScale";
    let place = ui.custom(Some(r), at(rect(mid, (high - arrow) / 2, arrow, arrow)));
    p.insert(place, Picture::Arrow(style, false));
    let out = mid + arrow + pad / 2;
    item(ui, p, r, rect(out, y, side, side), e.output.0.as_ref());
    let b = rect(out + side + pad / 2, 0, wide - out - side - pad, high);
    let faint = (!e.on).then(|| dim(ui));
    for (place, s, font, align) in [
        (a, &e.input.1, "IconFont", Alignment::BOTTOM_LEFT),
        (owned, &e.owned, "SmallFont", Alignment::TOP_LEFT),
        (b, &e.output.1, "IconFont", Alignment::CENTER_LEFT),
    ] {
        let id = text(ui, r, place, s, Hand::new(font, align));
        if let Some(c) = faint {
            ui.set_text_color(id, c);
        }
    }
}

fn storage(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    r: Rect,
    shelves: &[Shelf],
    folds: &Folds,
) {
    let frame = ui.frame(Some(parent), at(r), StyleRef::Default);
    let edge = px(ui, 12.0);
    let inner = parts::inside(rect(0, 0, r.w, r.h), edge);
    let l = list(ui, frame, inner, px(ui, 3.0));
    built.scrolls.push(l);
    for s in shelves {
        let open = folds.shelves.contains(&s.id) && !s.goods.is_empty();
        let control = Control::Shelf(s.id.clone());
        let (head, middle) = fold(ui, built, l, "", open, control);
        ui.set_enabled(head, !s.goods.is_empty());
        let side = middle.h;
        let tint = ink(ui);
        let place = parts::inside(rect(side / 4, 0, side, side), side / 8);
        if s.icon.is_some() {
            icon(ui, &mut built.pictures, head, place, s.icon.as_ref(), tint);
        } else {
            text(
                ui,
                head,
                place,
                "?",
                Hand::new("LargeFont", Alignment::CENTER),
            );
        }
        let count = middle.w / 5;
        let x = side * 3 / 2;
        let hand = Hand::new("UnscaledSmallFont", Alignment::CENTER_LEFT);
        text(
            ui,
            head,
            rect(x, 0, middle.right() - count - x, side),
            &s.name,
            hand,
        );
        let hand = Hand::new("Font", Alignment::CENTER_RIGHT);
        let n = s.goods.len().to_string();
        text(
            ui,
            head,
            rect(middle.right() - count, 0, count - side / 4, side),
            &n,
            hand,
        );
        for goods in s.goods.chunks(BESIDE).filter(|_| open) {
            let w = row_width(ui, l) / BESIDE as i32;
            let (line, _) = row(ui, l, w);
            for (k, g) in goods.iter().enumerate() {
                let place = rect(k as i32 * w, 0, w, w);
                let cell = ui.frame(Some(line), at(place), StyleRef::None);
                ui.set_rich_tooltip(cell, Some(g.tooltip.clone()));
                let p = &mut built.pictures;
                item(
                    ui,
                    p,
                    cell,
                    parts::inside(rect(0, 0, w, w), w / 20),
                    g.icon.as_ref(),
                );
                let hand = Hand::new("Font", Alignment::BOTTOM_RIGHT);
                text(ui, cell, rect(0, w / 2, w, w / 2), &g.count, hand);
            }
        }
    }
}
