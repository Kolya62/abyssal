// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The overview: what is wrong, the most important resources, what is being
//! built, the people, the research, and what has happened.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §2.

use super::model::{Figure, HarborModel, Tab, Topic};
use super::parts::{
    self, Hand, area, at, button, cell, columns, icon, inside, list, middle, panel, px, rect,
    row_text, row_width, rows, text,
};
use super::{Built, Control};
use crate::color::Color;
use crate::rect::Rect;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// The share of a log line's width its text gets.
const LOG_TEXT: f32 = 0.85;

pub(super) fn build(
    ui: &mut Ui,
    built: &mut Built,
    parent: NodeId,
    size: Rect,
    m: &HarborModel,
    t: &dyn MenuTexts,
) {
    let o = &m.overview;
    let gap = px(ui, 16.0);
    let mut top = 0;
    if o.outposts.len() > 1 {
        let h = (size.h as f32 * 0.06) as i32;
        let label = rect(0, 0, size.w / 5, h);
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
        text(
            ui,
            parent,
            label,
            &t.game("outpostoverview.selectoutpost"),
            hand,
        );
        let place = rect(size.w / 5 + gap, h / 10, size.w * 3 / 10, h * 4 / 5);
        let drop = ui.drop_down(
            Some(parent),
            at(place),
            &o.outposts,
            Some(o.shown),
            StyleRef::Default,
        );
        built.outposts = Some(drop);
        top = h + gap / 2;
    }
    let body = area(ui, parent, rect(0, top, size.w, size.h - top));
    let height = size.h - top;
    let wide = columns(size.w, gap, &[0.75, 0.25]);
    let half = columns(wide[0].w, gap, &[0.5, 0.5]);
    let three = rows(height, gap, &[0.33, 0.33, 0.34]);

    let p = &mut built.pictures;
    let title = |key: &str| t.game(&format!("outpostoverview.{key}"));

    let place = cell(wide[0], three[0]);
    let (c, r) = panel(ui, p, body, place, &title("alerts"), "AlertsBackground");
    alerts(ui, c, r, o.alerts.iter().map(|a| a.1.as_str()));

    let place = cell(half[0], three[1]);
    let (c, r) = panel(
        ui,
        p,
        body,
        place,
        &title("resources"),
        "ResourcesBackground",
    );
    let shares = vec![1.0; o.resources.len().max(1)];
    for (f, column) in o.resources.iter().zip(columns(r.w, gap, &shares)) {
        let h = r.h * 9 / 10;
        let place = rect(column.x, (r.h - h) / 2, column.w, h);
        let frame = ui.frame(Some(c), at(place), StyleRef::Default);
        ui.set_rich_tooltip(frame, Some(f.tooltip.clone()));
        let picture = middle(rect(0, h / 20, place.w, h / 2), place.w * 4 / 5, h * 2 / 5);
        icon(ui, p, frame, picture, f.icon.as_ref(), ink(ui));
        let hand = Hand::new("IconFont", Alignment::CENTER);
        let line = inside(rect(0, h * 11 / 20, place.w, h * 3 / 20), 2);
        text(ui, frame, line, &f.change, hand);
        let hand = Hand::new("LargeFont", Alignment::CENTER);
        let line = inside(rect(0, h * 7 / 10, place.w, h / 4), 2);
        text(ui, frame, line, &f.amount, hand);
    }

    let place = cell(half[1], three[1]);
    let (c, r) = panel(ui, p, body, place, &title("modules"), "ModulesBackground");
    let row = r.h * 3 / 10;
    let b = button(ui, c, rect(0, 0, r.w, row), &title("managemodules"), BLANK);
    open_tab(ui, &mut built.controls, b, m, Tab::Building);
    let l = list(ui, c, rect(0, row + gap / 2, r.w, r.h - row - gap / 2), 0);
    row_text(ui, l, &o.building, "IconFont");

    let place = cell(half[0], three[2]);
    let (c, r) = panel(ui, p, body, place, &title("dwellers"), "DwellersBackground");
    let mut shares = vec![0.5; o.people.len()];
    shares.push(1.0);
    let parts = columns(r.w, px(ui, 6.0), &shares);
    for (f, column) in o.people.iter().zip(&parts) {
        person(ui, p, c, rect(column.x, 0, column.w, row), f);
    }
    if let Some(last) = parts.last() {
        let place = rect(last.x, 0, last.w, row);
        let b = button(ui, c, place, &title("managedwellers"), BLANK);
        open_tab(ui, &mut built.controls, b, m, Tab::Dwellers);
    }
    let of = |topic: Topic| {
        let all = o.alerts.iter().filter(move |a| a.0 == topic);
        all.map(|a| a.1.as_str())
    };
    let rest = rect(0, row + gap / 2, r.w, r.h - row - gap / 2);
    alerts(ui, c, rest, of(Topic::Dwellers));

    let place = cell(half[1], three[2]);
    let (c, r) = panel(ui, p, body, place, &title("research"), "ResearchBackground");
    let b = button(ui, c, rect(0, 0, r.w, row), &title("manageresearch"), BLANK);
    open_tab(ui, &mut built.controls, b, m, Tab::Research);
    let line = rect(0, row + gap / 2, r.w, (r.h - row) / 5);
    let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
    text(ui, c, line, &o.research, hand);
    let y = line.y + line.h + gap / 4;
    alerts(ui, c, rect(0, y, r.w, r.h - y), of(Topic::Research));

    let place = rect(wide[1].x, 0, wide[1].w, height);
    let (c, r) = panel(
        ui,
        p,
        body,
        place,
        &title("happenings"),
        "HappeningsBackground",
    );
    let l = list(ui, c, r, gap / 2);
    let w = row_width(ui, l);
    let content = ui.list_content(l);
    for h in &o.happenings {
        let high = (height as f32 * 0.12) as i32;
        let frame = ui.frame(Some(content), Layout::abs(w, high), StyleRef::Default);
        ui.set_fixed_size(frame, true);
        ui.set_tooltip(frame, Some(h.text.clone()));
        let side = (w / 4).min(high * 4 / 5);
        let picture = rect(gap / 2, (high - side) / 2, side, side);
        if let Some((i, color)) = &h.icon {
            icon(ui, p, frame, picture, Some(i), *color);
        }
        let x = side + gap;
        let hand = Hand::new("SubHeadingFont", Alignment::CENTER_LEFT);
        text(ui, frame, rect(x, 4, w - x - 4, high / 4), &h.name, hand);
        let hand = Hand::wrapped("SmallFont", Alignment::TOP_LEFT);
        let place = rect(x, 4 + high / 4, w - x - 4, high * 3 / 4 - 8);
        let words = text(ui, frame, place, &h.text, hand);
        ui.cut_lines(words, "…");
    }
    log_lines(ui, l, &o.log);
}

/// The style of the plain buttons.
const BLANK: &str = "OutpostManagementBlankButton";

/// The colour of texts, which icons have too.
pub(super) fn ink(ui: &Ui) -> Color {
    let known = ui.resources().styles.color("TextColorNormal");
    known.unwrap_or(Color::rgba(228, 217, 167, 255))
}

fn open_tab(ui: &mut Ui, controls: &mut super::Controls, b: NodeId, m: &HarborModel, tab: Tab) {
    ui.set_enabled(b, m.locks[tab as usize].is_none());
    controls.insert(b, Control::Tab(tab));
}

fn alerts<'a>(ui: &mut Ui, parent: NodeId, r: Rect, all: impl Iterator<Item = &'a str>) {
    let gap = px(ui, 8.0);
    let l = list(ui, parent, r, gap);
    for a in all {
        row_text(ui, l, a, "IconFont");
    }
}

fn person(ui: &mut Ui, p: &mut parts::Pictures, parent: NodeId, r: Rect, f: &Figure) {
    let frame = ui.frame(Some(parent), at(r), StyleRef::Default);
    ui.set_rich_tooltip(frame, Some(f.tooltip.clone()));
    let side = (r.w / 2).min(r.h) * 2 / 3;
    let left = middle(rect(0, 0, r.w / 2, r.h), side, side);
    icon(ui, p, frame, left, f.icon.as_ref(), ink(ui));
    let hand = Hand::new("LargeFont", Alignment::CENTER);
    let place = inside(rect(r.w / 2, 0, r.w / 2, r.h), 2);
    text(ui, frame, place, &f.amount, hand);
}

/// The lines of the log, each with how long ago it was.
pub(super) fn log_lines(ui: &mut Ui, l: NodeId, lines: &[super::model::LogLine]) {
    let content = ui.list_content(l);
    let w = row_width(ui, l);
    let wide = (w as f32 * LOG_TEXT) as i32;
    for e in lines {
        let row = ui.frame(Some(content), Layout::abs(w, 1), StyleRef::None);
        ui.set_focusable(row, false);
        let s = ui.text(
            Some(row),
            Layout::abs(wide, 0),
            &e.text,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(s, Some("IconFont"), true, Some(false));
        ui.set_text_padding(s, [0.0; 4]);
        ui.set_focusable(s, false);
        let h = ui.fit_text_height(s).max(1);
        ui.set_abs_size(s, [wide, h]);
        ui.set_fixed_size(s, true);
        ui.set_abs_size(row, [w, h]);
        ui.set_fixed_size(row, true);
        let hand = Hand::new("IconFont", Alignment::CENTER);
        text(ui, row, rect(wide, 0, w - wide, h), &e.ago, hand);
    }
}
