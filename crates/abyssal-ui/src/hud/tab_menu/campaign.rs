// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign and mission parts of the tab menu: the balance frame, the
//! Reputation tab with its bar, and the Mission tab.
//! Rules: docs/specs/tab-menu.md §3.7, §6, §7.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::new_game::group_thousands;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

use super::build::{gi, measure, plain, text};
use super::model::{
    CampaignView, FactionView, MissionEntry, MissionTabView, TabMenuModel, UnlockNotice,
};
use super::rules::{self, ReputationTier};
use super::{Custom, TabMenu};

/// A reputation tier's colour from the styles.
pub fn tier_color(ui: &Ui, n: f32) -> Color {
    let (style, fallback) = ReputationTier::of(n).color_style();
    paint::named(ui, style, fallback)
}

/// The value text of a faction (§7.5): the coloured formatted reputation
/// and the change this round.
pub fn value_text(ui: &Ui, f: &FactionView, t: &dyn MenuTexts) -> String {
    let tier = ReputationTier::of(f.normalized);
    let name = t.game(tier.key());
    let formatted = rules::format_reputation(&t.game("reputationformat"), &name, f.value);
    let c = tier_color(ui, f.normalized);
    let mut s = format!("‖color:{},{},{}‖{formatted}‖end‖", c.r, c.g, c.b);
    if let Some(d) = rules::reputation_change(f.value, f.round_start) {
        let (key, fallback, sign) = if d > 0 {
            ("gui.Green", Color::rgba(0, 255, 0, 255), "+")
        } else {
            ("gui.Red", Color::rgba(255, 0, 0, 255), "")
        };
        let c = paint::named(ui, key, fallback);
        s.push_str(&format!(" ‖color:{},{},{}‖({sign}{d})‖end‖", c.r, c.g, c.b));
    }
    s
}

/// Draws the reputation bar (§7.5).
pub fn draw_bar(ui: &mut Ui, list: &mut UiDrawList, r: Rect, n: f32, min: f32, max: f32) {
    let (segs, outline) = rules::bar_segments(r);
    let bg = paint::named(ui, "ColorInventoryBackground", Color::rgba(56, 56, 56, 255));
    for (i, s) in segs.iter().enumerate() {
        list.rect(s.to_f32(), tier_color(ui, i as f32 / 5.0).to_f32());
        paint::outline(list, s.to_f32(), bg, 1.0);
    }
    paint::outline(list, outline.to_f32(), bg, 1.0);
    let x = rules::bar_marker_x(r, n);
    let normal = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
    if let Some(arrow) = paint::slot_icon(ui, "Arrow") {
        let g = ui.scale().scale;
        for (scale, color) in [(g, bg), (0.8 * g, normal)] {
            let [sx, sy, sw, sh] = arrow.source;
            let (w, h) = (sw * scale, sh * scale);
            // Flipped vertically, its centre at (x, R.y).
            list.quad(
                crate::draw::TextureKey::File(arrow.texture.clone()),
                [x - w / 2.0, r.y as f32 - h / 2.0, w, h],
                Some([sx, sy + sh, sw, -sh]),
                color.to_f32(),
            );
        }
    }
    let lo = (min.trunc() as i32).to_string();
    let hi = (max.trunc() as i32).to_string();
    paint::text(
        ui,
        list,
        "SmallFont",
        &lo,
        [r.x as f32, r.bottom() as f32],
        normal,
        1.0,
    );
    let w = paint::measure(ui, "SmallFont", &hi)[0];
    paint::text(
        ui,
        list,
        "SmallFont",
        &hi,
        [outline.right() as f32 - w, r.bottom() as f32],
        normal,
        1.0,
    );
}

/// Fills a list with the faction elements (§7.4), equally high, and gives
/// the parts [`super::draw_custom`] draws.
pub(crate) fn faction_list(
    ui: &mut Ui,
    content: NodeId,
    factions: &[FactionView],
    t: &dyn MenuTexts,
) -> Vec<(NodeId, Custom)> {
    let mut factions = factions.to_vec();
    rules::sort_factions(&mut factions);
    let mut drawn = Vec::new();
    let elements: Vec<Element> = factions
        .iter()
        .map(|f| faction_element(ui, content, f, t, &mut drawn))
        .collect();
    // The icon grows with the element and leaves the texts less room, which
    // can make them higher: a second pass settles it.
    for _ in 0..2 {
        let d = elements
            .iter()
            .map(|e| ui.text_size(e.description)[1] * 1.1 + 1.25 * e.notice_h as f32)
            .fold(0.0, f32::max) as i32;
        for e in &elements {
            let r = ui.rect(e.description);
            ui.set_abs_size(e.description, [r.w, d]);
            ui.set_fixed_size(e.description, true);
            let spacing = gi(ui, 10.0);
            let children: Vec<i32> = ui
                .children(e.column)
                .iter()
                .map(|c| {
                    if *c == e.description {
                        d
                    } else {
                        ui.rect(*c).h
                    }
                })
                .collect();
            let h = rules::element_height(e.header_h, &children, spacing);
            let er = ui.rect(e.element);
            ui.set_abs_size(e.element, [er.w, h]);
        }
        ui.recompute();
        for e in &elements {
            e.fit(ui);
        }
        ui.recompute();
    }
    drawn
}

fn faction_element(
    ui: &mut Ui,
    content: NodeId,
    f: &FactionView,
    t: &dyn MenuTexts,
    drawn: &mut Vec<(NodeId, Custom)>,
) -> Element {
    let mut custom = |ui: &mut Ui, parent: NodeId, c: Custom| {
        drawn.push((ui.custom(Some(parent), Layout::rel(1.0, 1.0)), c));
    };
    let element = plain(ui, content, Layout::rel(1.0, 0.1));
    if let Some(p) = f.portrait.clone() {
        let back = plain(ui, element, Layout::rel(1.0, 1.0));
        ui.set_ignore_layout(back, true);
        let color = f.icon_color.scale(0.2);
        custom(ui, back, Custom::Portrait { icon: p, color });
    }
    let row = ui.group(
        Some(element),
        Layout::rel(0.95, 0.9).anchor(Anchor::Center),
        true,
        Anchor::CenterRight,
    );
    ui.set_group(row, gi(ui, 5.0), 0.0, true);
    let icon = plain(ui, row, Layout::rel(0.7, 0.7).basis(ScaleBasis::Smallest));
    let column = ui.group(Some(row), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
    ui.set_group(column, gi(ui, 10.0), 0.0, true);
    ui.recompute();
    let cw = ui.rect(column).w;
    let header_h = gi(ui, 40.0);
    let header = text(
        ui,
        column,
        Layout::abs(cw, header_h),
        &f.name,
        Alignment::CENTER_LEFT,
        "SubHeadingFont",
    );
    ui.set_text_padding(header, [0.0; 4]);
    ui.set_fixed_size(header, true);
    let bar_row = ui.group(
        Some(column),
        Layout::abs((0.8 * cw as f32) as i32, gi(ui, 20.0)),
        true,
        Anchor::CenterLeft,
    );
    ui.set_fixed_size(bar_row, true);
    ui.set_group(bar_row, 0, 0.05, true);
    let bar = plain(ui, bar_row, Layout::rel(0.8, 1.0));
    let value = text(
        ui,
        bar_row,
        Layout::rel(0.5, 1.0),
        &value_text(ui, f, t),
        Alignment::CENTER_LEFT,
        "SubHeadingFont",
    );
    ui.set_text_padding(value, [0.0; 4]);
    if rules::shows_recovery(f) {
        let tip = t.game("reputationrecovery.tooltip").replace(
            "[threshold]",
            &(f.recovery_threshold.trunc() as i32).to_string(),
        );
        ui.set_tooltip(bar, Some(tip.clone()));
        ui.set_tooltip(value, Some(tip));
    }
    let s5 = gi(ui, 5.0);
    let sp = plain(ui, column, Layout::abs(cw, s5));
    ui.set_limits(sp, [0, s5], [i32::MAX, i32::MAX]);
    let description = ui.text(
        Some(column),
        Layout::rel(0.8, 0.0),
        &f.short_description,
        Alignment::TOP_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(description, Some("SmallFont"), true, None);
    ui.set_text_padding(description, [0.0; 4]);
    ui.fit_text_height(description);
    if !f.description.is_empty() && f.description != f.short_description {
        ui.set_tooltip(description, Some(f.description.clone()));
    }
    let sp = plain(ui, column, Layout::abs(cw, s5));
    ui.set_limits(sp, [0, s5], [i32::MAX, i32::MAX]);
    if let Some(i) = f.icon.clone() {
        let color = f.icon_color;
        custom(ui, icon, Custom::Icon { icon: i, color });
    }
    custom(
        ui,
        bar,
        Custom::Bar {
            normalized: f.normalized,
            min: f.min,
            max: f.max,
        },
    );
    let notice_h = f
        .unlock_notice
        .as_ref()
        .map_or(0, |n| path_notice(ui, element, n, t));
    Element {
        element,
        column,
        description,
        row,
        icon,
        header,
        bar_row,
        bar,
        value,
        header_h,
        notice_h,
    }
}

/// The notice about a locked path at the foot of a faction's element
/// (§7.7); returns its height.
fn path_notice(ui: &mut Ui, element: NodeId, n: &UnlockNotice, t: &dyn MenuTexts) -> i32 {
    let name = t.game(ReputationTier::of(n.normalized).key());
    let needed = rules::format_reputation(&t.game("reputationformat"), &name, n.required);
    let tag = |c: Color, s: &str| format!("‖color:{},{},{}‖{s}‖end‖", c.r, c.g, c.b);
    let needed = tag(tier_color(ui, n.normalized), &needed);
    let orange = paint::named(ui, "gui.Orange", Color::rgba(255, 165, 0, 255));
    let s = t
        .game("lockedpathreputationrequirement")
        .replace("[reputation]", &needed)
        .replace("[biomename]", &tag(orange, &n.biome));
    let id = ui.text(
        Some(element),
        Layout::rel(0.8, 0.0)
            .anchor(Anchor::BottomCenter)
            .offset(0, gi(ui, 3.0)),
        &s,
        Alignment::CENTER,
        StyleRef::Named("GUIButtonRound"),
    );
    ui.set_ignore_layout(id, true);
    ui.set_text_options(id, None, true, None);
    if let Some(c) = ui.state_colors(id) {
        ui.set_state_colors(id, c.map(|c| c.lerp(Color::rgba(0, 0, 0, c.a), 0.8)));
    }
    let normal = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
    ui.set_text_color(id, normal);
    ui.recompute();
    if ui.text_width(id) > ui.rect(id).w as f32 * 0.7 {
        ui.set_text_options(id, Some("SmallFont"), true, None);
    }
    let h = ui.fit_text_height(id).max(gi(ui, 30.0));
    let w = ui.rect(id).w;
    ui.set_abs_size(id, [w, h]);
    ui.set_fixed_size(id, true);
    h
}

impl TabMenu {
    /// The balance frame below the holder (§3.7).
    pub(super) fn build_balance(
        &mut self,
        inner: NodeId,
        ir: Rect,
        holder_h: i32,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.ui;
        let frame = ui.frame(
            Some(inner),
            Layout::abs(ir.w, ir.h - holder_h),
            StyleRef::Named("InnerFrame"),
        );
        ui.set_focusable(frame, false);
        let salary = ui.group(
            Some(frame),
            Layout::rel(0.66, 1.0),
            true,
            Anchor::CenterLeft,
        );
        ui.set_focusable(salary, false);
        self.default_salary(salary, model, t);
        let ui = &mut self.ui;
        let bank = model.campaign.as_ref().map_or(0, |c| c.bank);
        let s = t
            .game("bankbalanceformat")
            .replace("[money]", &group_thousands(bank));
        let b = text(
            ui,
            frame,
            Layout::rel(0.33, 1.0).anchor(Anchor::TopRight),
            &s,
            Alignment::RIGHT,
            "Font",
        );
        ui.set_focusable(b, false);
    }

    /// The Reputation tab (§7.4).
    pub(super) fn build_reputation(
        &mut self,
        holder: NodeId,
        campaign: &CampaignView,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.ui;
        let bg = ui.frame(
            Some(holder),
            Layout::rel(1.0, 1.0).anchor(Anchor::TopCenter),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_focusable(bg, false);
        let list = ui.list_box(Some(bg), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.recompute();
        let content = ui.list_content(list);
        let drawn = faction_list(ui, content, &campaign.factions, t);
        self.built.custom.extend(drawn);
        self.ui.recompute();
    }

    /// The Mission tab (§6).
    pub(super) fn build_mission(
        &mut self,
        holder: NodeId,
        m: &MissionTabView,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.ui;
        let bg = ui.frame(
            Some(holder),
            Layout::rel(1.0, 1.0).anchor(Anchor::TopCenter),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_focusable(bg, false);
        ui.recompute();
        let br = ui.rect(bg);
        let p = (0.0245 * br.h as f32) as i32;
        let content = ui.group(
            Some(holder),
            Layout::abs(br.w - 2 * p, br.h - 2 * p).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(content, gi(ui, 10.0), 0.0, false);
        // Location block (§6.2).
        let block = ui.group(Some(content), Layout::rel(1.0, 0.3), false, Anchor::TopLeft);
        ui.set_group(block, gi(ui, 10.0), 0.0, false);
        let l = &m.location;
        if let Some(portrait) = l.portrait.clone().filter(|p| p.source[2] > 0.0) {
            let img = plain(
                ui,
                block,
                Layout::rel(0.45, 1.0).anchor(Anchor::CenterRight),
            );
            ui.set_ignore_layout(img, true);
            ui.recompute();
            let r = ui.rect(img);
            let a = (portrait.source[2] as i32) / (portrait.source[3] as i32).max(1);
            let w = (r.h * a).min(r.w);
            ui.set_abs_size(img, [w, r.h]);
            self.add_custom(img, Custom::Cover { icon: portrait });
        }
        let ui = &mut self.ui;
        text(
            ui,
            block,
            Layout::rel(1.0, 0.0),
            &l.name,
            Alignment::TOP_LEFT,
            "LargeFont",
        );
        text(
            ui,
            block,
            Layout::rel(1.0, 0.0),
            &l.type_name,
            Alignment::TOP_LEFT,
            "SubHeadingFont",
        );
        let labelled = |ui: &mut Ui, label: &str, value: &str| {
            let lt = text(
                ui,
                block,
                Layout::rel(0.5, 0.0),
                label,
                Alignment::CENTER_LEFT,
                "SubHeadingFont",
            );
            text(
                ui,
                lt,
                Layout::rel(1.0, 1.0),
                value,
                Alignment::CENTER_RIGHT,
                "Font",
            );
        };
        if let Some(fac) = &l.faction {
            labelled(ui, &t.game("Faction"), fac);
        }
        let biome = t.game_opt("Biome").unwrap_or_else(|| t.game("location"));
        labelled(ui, &biome, &l.biome);
        labelled(
            ui,
            &t.game("LevelDifficulty"),
            &t.game("percentageformat")
                .replace("[value]", &(l.difficulty.trunc() as i32).to_string()),
        );
        ui.recompute();
        let cw = ui.rect(content).w;
        // Abyssal: in a low window the block grows with its lines (the
        // original lets them run into the counter below).
        let r = ui.rect(block);
        let lines = ui.children(block).into_iter();
        let bottom = lines.map(|l| ui.rect(l).bottom()).max().unwrap_or(0);
        if bottom > r.bottom() {
            ui.set_abs_size(block, [r.w, bottom - r.y]);
            ui.recompute();
        }
        let line = |ui: &mut Ui| {
            let id = ui.frame(
                Some(content),
                Layout::abs(cw, 2),
                StyleRef::Named("HorizontalLine"),
            );
            ui.set_fixed_size(id, true);
            ui.set_focusable(id, false);
        };
        line(ui);
        // World-step counter (§6.3).
        // As high as its label from the start: in a row without height the
        // texts would keep none either.
        let ch = measure(ui, "SubHeadingFont", &t.game("timeonmission.label"))[1].ceil() as i32;
        let counter = ui.group(Some(content), Layout::abs(cw, ch), true, Anchor::TopLeft);
        ui.set_group(counter, 0, 0.0, true);
        let n = rules::world_steps(m.round_duration);
        let key = if n == 1 {
            "timeonmission.valuesingular"
        } else {
            "timeonmission.valueplural"
        };
        let label = text(
            ui,
            counter,
            Layout::rel(0.3, 1.0),
            &t.game("timeonmission.label"),
            Alignment::CENTER_LEFT,
            "SubHeadingFont",
        );
        ui.set_tooltip(label, Some(t.game("timeonmission.tooltip")));
        let steps = text(
            ui,
            counter,
            Layout::rel(0.3, 1.0),
            &t.game(key).replace("[worldsteps]", &n.to_string()),
            Alignment::CENTER,
            "Font",
        );
        let remaining = text(
            ui,
            counter,
            Layout::rel(0.4, 1.0),
            &t.game("timeonmission.remainingvalue")
                .replace("[remaining]", &rules::remaining_text(m.round_duration)),
            Alignment::CENTER_RIGHT,
            "Font",
        );
        ui.recompute();
        crate::hud::machines::frame::normalize(ui, &[label, steps, remaining]);
        line(ui);
        ui.recompute();
        // Missions and events (§6.4).
        let used: i32 = ui
            .children(content)
            .iter()
            .map(|c| ui.rect(*c).h)
            .sum::<i32>();
        let ch_total = ui.rect(content).h;
        let list = ui.list_box(
            Some(content),
            Layout::abs(cw, (ch_total - used - 3 * p).max(0)),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.set_list_spacing(list, gi(ui, 15.0));
        ui.recompute();
        let lc = ui.list_content(list);
        let mut entries: Vec<&MissionEntry> = Vec::new();
        match &m.missions {
            Some(ms) => entries.extend(ms.iter()),
            None => {
                text(
                    ui,
                    lc,
                    Layout::rel(1.0, 0.0),
                    &t.game("NoMission"),
                    Alignment::TOP_LEFT,
                    "LargeFont",
                );
            }
        }
        entries.extend(m.events.iter());
        let count = entries.len();
        let mut built = Vec::new();
        for (i, e) in entries.into_iter().enumerate() {
            built.push(self.mission_entry(lc, e, &model.language));
            if i + 1 < count {
                let ui = &mut self.ui;
                let sep = ui.frame(
                    Some(lc),
                    Layout::rel(0.5, 0.1),
                    StyleRef::Named("HorizontalLine"),
                );
                ui.set_focusable(sep, false);
            }
        }
        // The scroll bar may have made the list narrower.
        self.ui.recompute();
        for (row, column, gap, size) in built {
            self.ui.fit_text_column(row, column, gap, size);
        }
        self.ui.recompute();
    }

    /// One mission entry (§6.5): its row, its text column, the gap and the
    /// least height.
    fn mission_entry(
        &mut self,
        parent: NodeId,
        e: &MissionEntry,
        _language: &str,
    ) -> (NodeId, NodeId, i32, i32) {
        let ui = &mut self.ui;
        let s = rules::mission_icon_size(
            measure(ui, "SubHeadingFont", "T")[1],
            measure(ui, "Font", "T")[1],
        ) as i32;
        let pw = ui.rect(parent).w;
        let row = ui.group(Some(parent), Layout::abs(pw, s), true, Anchor::TopLeft);
        ui.set_group(row, gi(ui, 5.0), 0.0, true);
        ui.set_focusable(row, true);
        let icon = e.icon.clone().map(|i| {
            let id = plain(ui, row, Layout::abs(s, s));
            ui.set_fixed_size(id, true);
            (id, i)
        });
        let col = ui.group(Some(row), Layout::rel(0.744, 1.0), false, Anchor::TopLeft);
        ui.set_group(col, gi(ui, 5.0), 0.0, false);
        ui.recompute();
        let cw = ui.rect(col).w;
        let gap = gi(ui, 5.0);
        if !e.header.is_empty() {
            let h = ui.text(
                Some(col),
                Layout::rel(1.0, 0.0),
                &e.header,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(h, Some("SubHeadingFont"), true, None);
        }
        if e.difficulty > 0 {
            let dh = measure(ui, "Font", "T")[1].ceil() as i32;
            let drow = ui.group(Some(col), Layout::abs(cw, dh), true, Anchor::TopLeft);
            ui.set_group(drow, 1, 0.0, false);
            ui.indent_like_text(drow, col);
            let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
            let orange = paint::named(ui, "gui.Orange", Color::rgba(255, 165, 0, 255));
            let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            let c = rules::difficulty_color(e.difficulty, green, orange, red);
            for _ in 0..e.difficulty {
                let d = ui.image(
                    Some(drow),
                    Layout::abs(dh, dh),
                    StyleRef::Named("DifficultyIndicator"),
                );
                ui.set_color(d, c);
                ui.set_rich_tooltip(d, e.difficulty_tooltip.clone());
            }
        }
        for t in &e.texts {
            let id = ui.text(
                Some(col),
                Layout::rel(1.0, 0.0),
                t,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("Font"), true, None);
        }
        ui.fit_text_column(row, col, gap, s);
        if let Some((id, i)) = icon {
            self.add_custom(
                id,
                Custom::Icon {
                    icon: i,
                    color: e.icon_color,
                },
            );
            if let Some(done) = e.state {
                let ui = &mut self.ui;
                let style = if done {
                    "MissionCompletedIcon"
                } else {
                    "MissionFailedIcon"
                };
                let o = ui.image(Some(id), Layout::rel(1.0, 1.0), StyleRef::Named(style));
                ui.set_focusable(o, false);
            }
        }
        (row, col, gap, s)
    }
}

/// A built faction element (§7.4 equalisation).
#[derive(Debug, Clone, Copy)]
struct Element {
    element: NodeId,
    column: NodeId,
    description: NodeId,
    row: NodeId,
    icon: NodeId,
    header: NodeId,
    bar_row: NodeId,
    bar: NodeId,
    value: NodeId,
    header_h: i32,
    /// Height of the path notice (0 without one).
    notice_h: i32,
}

impl Element {
    /// Fits the parts to the column's width. A value too long for its share
    /// of the bar's row takes some of the bar's (Abyssal's own rule,
    /// `AGENTS.md` §5).
    fn fit(&self, ui: &mut Ui) {
        // The icon is as wide as its element is high; stretching the row
        // would get there only after several passes.
        let row = ui.rect(self.row);
        let cw = row.w - ui.rect(self.icon).w - gi(ui, 5.0);
        ui.set_abs_size(self.column, [cw, row.h]);
        ui.set_abs_size(self.header, [cw, self.header_h]);
        ui.set_text_scale(self.header, 1.0);
        let name = ui.text_width(self.header);
        if name > cw as f32 {
            ui.set_text_scale(self.header, cw as f32 / name);
        }
        let row = ui.rect(self.bar_row);
        let mut width = (0.8 * cw as f32) as i32;
        let gap = (0.05 * width as f32) as i32;
        // The bar keeps its good third.
        ui.set_text_scale(self.value, 1.0);
        let most = 0.62 * cw as f32;
        let whole = ui.text_width(self.value);
        if whole > most {
            ui.set_text_scale(self.value, (most / whole).max(0.7));
        }
        let needed = ui.text_width(self.value).ceil() as i32 + 2;
        let mut value = ((width - gap) as f32 * 0.5 / 1.3) as i32;
        if needed > value {
            width = cw;
            value = needed;
        }
        let gap = (0.05 * width as f32) as i32;
        ui.set_abs_size(self.bar_row, [width, row.h]);
        // Fonts shrink less than the bar at low resolutions.
        let high = row.h.max(ui.text_size(self.value)[1].ceil() as i32);
        ui.set_abs_size(self.value, [value, high]);
        ui.set_abs_size(self.bar, [(width - gap - value).max(1), row.h]);
        for id in [self.value, self.bar] {
            ui.set_fixed_size(id, true);
        }
        let h = ui.rect(self.description).h;
        let w = (0.8 * cw as f32) as i32;
        ui.set_abs_size(self.description, [w, h]);
        ui.fit_text_height(self.description);
        ui.set_abs_size(self.description, [w, h]);
    }
}
