// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the information box tells about an outpost's economy (Home &
//! Harbor), and the log that opens beside it.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §7.

use super::Custom;
use super::column::Column;
use crate::color::Color;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::harbor::{Happening, LogLine};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// How much there is of a resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Gauge {
    /// Its picture.
    pub icon: Option<Icon>,
    /// Its name and the amount in words; rich.
    pub tooltip: String,
    /// How full the bar is, from 0 to 1.
    pub part: f32,
    /// The number on it.
    pub label: String,
}

/// An outpost whose economy is known.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutpostModel {
    /// It is the player's.
    pub owned: bool,
    /// Its resources.
    pub gauges: Vec<Gauge>,
    /// What it is known for.
    pub states: Vec<Happening>,
    /// What happened to its resources, the newest line first.
    pub log: Vec<LogLine>,
}

/// Matches original behaviour: the share of the box a line of the log takes;
/// the rest tells how long ago it was.
const LINE: f32 = 0.85;

/// The plate over the name of the player's outposts.
pub(super) fn plate(col: &mut Column<'_>, t: &dyn MenuTexts) {
    let words = t.game("PlayerOwnedOutpost");
    let [_, line] = paint::measure(col.ui, "Font", "T");
    let size = [col.width / 2, (line * 1.4) as i32];
    let b = col.ui.button(
        Some(col.frame),
        Layout::abs(size[0], size[1]).offset(0, col.y),
        &words,
        Alignment::CENTER,
        StyleRef::Named("GUIButtonPlayerOwned"),
    );
    col.ui.set_auto_scale(b, true, true);
    col.ui.set_enabled(b, false);
    col.ui.set_focusable(b, false);
    col.ui.set_fixed_size(b, true);
    col.y += size[1];
    col.space(4);
}

/// The button of the log in the corner of the box.
pub(super) fn log_button(ui: &mut Ui, content: NodeId, width: i32, t: &dyn MenuTexts) -> NodeId {
    let w = scale_i(width, 0.15);
    // As its picture is: 111 by 66.
    let h = w * 66 / 111;
    let b = ui.button(
        Some(content),
        Layout::abs(w, h).anchor(Anchor::TopRight),
        "",
        Alignment::CENTER,
        StyleRef::Named("ResourceLogButton"),
    );
    ui.set_fixed_size(b, true);
    ui.set_tooltip(b, Some(t.game("economylog.title")));
    b
}

/// The resources and the states, under everything else.
pub(super) fn status(
    col: &mut Column<'_>,
    custom: &mut Vec<(NodeId, Custom)>,
    o: &OutpostModel,
    t: &dyn MenuTexts,
) {
    let g = col.ui.scale().scale;
    let named = |ui: &Ui, name: &str, c| paint::named(ui, name, c);
    let green = named(col.ui, "Green", Color::rgba(144, 224, 98, 255));
    let orange = named(col.ui, "Orange", Color::rgba(243, 162, 50, 255));
    let red = named(col.ui, "Red", Color::rgba(245, 105, 105, 255));
    let ink = named(col.ui, "TextColorNormal", Color::WHITE);
    let words = t.game("OutpostStatus");
    let from = col.y;
    col.text(&words, "SubHeadingFont", Some(green));
    let [w, _] = paint::measure(col.ui, "SubHeadingFont", &words);
    let x = w.ceil() as i32 + scale_i(12, g);
    if x < col.width {
        let line = col.ui.image(
            Some(col.frame),
            Layout::abs(col.width - x, col.y - from).offset(x, from),
            StyleRef::Named("HorizontalLine"),
        );
        col.ui.set_fixed_size(line, true);
        col.ui.set_focusable(line, false);
    }
    col.space(4);
    let cell = [col.width / 2, scale_i(34, g)];
    let pad = scale_i(3, g);
    for (k, a) in o.gauges.iter().enumerate() {
        let x = (k % 2) as i32 * cell[0];
        let row = col.ui.frame(
            Some(col.frame),
            Layout::abs(cell[0], cell[1]).offset(x, col.y),
            StyleRef::None,
        );
        col.ui.set_fixed_size(row, true);
        col.ui.set_rich_tooltip(row, Some(a.tooltip.clone()));
        let side = cell[1] - 2 * pad;
        if let Some(i) = &a.icon {
            let id = col
                .ui
                .custom(Some(row), Layout::abs(side, side).offset(pad, pad));
            col.ui.set_focusable(id, false);
            custom.push((id, Custom::Icon(i.clone(), ink)));
        }
        let x = side + 3 * pad;
        let size = [cell[0] - x - 2 * pad, side * 4 / 5];
        let at = Layout::abs(size[0], size[1]).offset(x, (cell[1] - size[1]) / 2);
        let bar = col.ui.progress_bar(Some(row), at, StyleRef::Default);
        let color = if a.part < 0.5 {
            red.lerp(orange, a.part * 2.0)
        } else {
            orange.lerp(green, a.part * 2.0 - 1.0)
        };
        col.ui.set_progress(bar, a.part, Some(color));
        col.ui.set_focusable(bar, false);
        // Matches original behaviour: black around the number, which can lie
        // on a bright bar.
        let around = [(-1, -1), (1, -1), (-1, 1), (1, 1)].map(|o| (o, Some(Color::BLACK)));
        for ((dx, dy), color) in around.into_iter().chain([((0, 0), None)]) {
            let y = (cell[1] - size[1]) / 2;
            let at = Layout::abs(size[0], size[1]).offset(x + dx, y + dy);
            let align = Alignment::CENTER;
            let id = col
                .ui
                .text(Some(row), at, &a.label, align, StyleRef::Default);
            col.ui.set_auto_scale(id, true, true);
            col.ui.set_focusable(id, false);
            if let Some(c) = color {
                col.ui.set_text_color(id, c);
            }
            col.texts.push(id);
        }
        if k % 2 == 1 || k + 1 == o.gauges.len() {
            col.y += cell[1];
        }
    }
    if o.states.is_empty() {
        return;
    }
    col.space(6);
    // Those that do not fit are left out, as in the original's list
    // without a scroll bar.
    let side = scale_i(48, g).max(1);
    let most = (col.width / side) as usize;
    for (k, s) in o.states.iter().take(most).enumerate() {
        let Some((icon, color)) = &s.icon else {
            continue;
        };
        let at = Layout::abs(side, side).offset(k as i32 * side, col.y);
        let id = col.ui.custom(Some(col.frame), at);
        col.ui.set_fixed_size(id, true);
        col.ui.set_focusable(id, true);
        let tip = format!(
            "‖color:gui.textcolorbright‖{}‖color:end‖\n{}",
            s.name, s.text
        );
        col.ui.set_rich_tooltip(id, Some(tip));
        custom.push((id, Custom::Icon(icon.clone(), *color)));
    }
    col.y += side;
}

/// The log beside the box.
#[derive(Debug, Clone)]
pub(super) struct Log {
    pub frame: NodeId,
    pub close: NodeId,
    pub custom: Vec<(NodeId, Custom)>,
    pub texts: Vec<NodeId>,
}

impl Log {
    pub fn build(
        ui: &mut Ui,
        canvas: NodeId,
        beside: Rect,
        lines: &[LogLine],
        t: &dyn MenuTexts,
    ) -> Self {
        let g = ui.scale().scale;
        let (sw, sh) = (ui.screen().0 as i32, ui.screen().1 as i32);
        let w = beside.w;
        let h = beside.h.max(scale_i(sh, 0.33)).min(sh);
        let x = if beside.right() + w > sw {
            (beside.x - w).max(0)
        } else {
            beside.right()
        };
        let y = beside.y.min(sh - h).max(0);
        let frame = ui.frame(
            Some(canvas),
            Layout::abs(w, h).offset(x, y),
            StyleRef::Named("GUIToolTip"),
        );
        ui.set_fixed_size(frame, true);
        ui.set_overlay(frame, true);
        let pad = [w / 40, h / 40];
        let foot = scale_i(30, g);
        let inner = [w - 2 * pad[0], h - 3 * pad[1] - foot];
        let back = ui.custom(
            Some(frame),
            Layout::abs(inner[0], inner[1]).offset(pad[0], pad[1]),
        );
        ui.set_focusable(back, false);
        let mut custom = Vec::new();
        if let Some(i) = paint::style_sprite(ui, "HappeningsBackground", crate::style::State::None)
            .and_then(|s| paint::slot_icon_of(ui, &s))
        {
            custom.push((back, Custom::Cover(i, Color::rgba(80, 80, 80, 255))));
        }
        let list = ui.list_box(
            Some(frame),
            Layout::abs(scale_i(inner[0], 0.95), inner[1])
                .offset(pad[0] + scale_i(inner[0], 0.025), pad[1]),
            StyleRef::None,
        );
        ui.set_list_spacing(list, scale_i(16, g));
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let content = ui.list_content(list);
        let wide = ui.rect(content).w;
        let words = scale_i(wide, LINE);
        let mut texts = Vec::new();
        for l in lines {
            let row = ui.frame(Some(content), Layout::abs(wide, 1), StyleRef::None);
            ui.set_focusable(row, false);
            let mut write = |ui: &mut Ui, x: i32, w: i32, s: &str, wrap: bool, align| {
                let id = ui.text(
                    Some(row),
                    Layout::abs(w, 0).offset(x, 0),
                    s,
                    align,
                    StyleRef::Default,
                );
                ui.set_text_padding(id, [0.0; 4]);
                ui.set_text_options(id, Some("IconFont"), wrap, None);
                ui.set_focusable(id, false);
                texts.push(id);
                id
            };
            let id = write(ui, 0, words, &l.text, true, Alignment::TOP_LEFT);
            let h = ui.fit_text_height(id);
            ui.set_abs_size(id, [words, h]);
            ui.set_fixed_size(id, true);
            let id = write(ui, words, wide - words, &l.ago, false, Alignment::CENTER);
            ui.set_abs_size(id, [wide - words, h]);
            ui.set_fixed_size(id, true);
            ui.set_auto_scale(id, true, true);
            ui.set_abs_size(row, [wide, h]);
            ui.set_fixed_size(row, true);
        }
        let close = ui.button(
            Some(frame),
            Layout::abs(inner[0], foot).offset(pad[0], h - pad[1] - foot),
            &t.game("close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.recompute();
        Self {
            frame,
            close,
            custom,
            texts,
        }
    }
}
