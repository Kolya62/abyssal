// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A crew in the round summary: the one crew, or either team of a round between two.
//!
//! Rules: `docs/specs/campaign-ui/05-round-summary.md` §2, `docs/specs/net-pvp.md` §6,
//! `docs/specs/net-traitors.md` §6.

use abyssal_core::collections::HashMap;

use super::{APPEAR_STEP, Appearing, SummaryCrewRow, SummaryMissionRow, SummaryTeam, mission_row};
use crate::color::Color;
use crate::hud::tab_menu::Custom;
use crate::hud::tab_menu::build::{OWN_ROW, limit};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// What a panel adds to the summary beside its nodes.
pub(super) struct Parts {
    /// What fades in.
    pub appearing: Vec<Appearing>,
    /// Parts with their own drawing, and when they appear.
    pub custom: HashMap<NodeId, (Custom, f32)>,
    /// The heads of the columns, by panel.
    pub heads: Vec<Vec<NodeId>>,
}

/// A crew with its heading.
pub(super) struct CrewPanel<'a> {
    pub title: &'a str,
    /// What has come of accusing a traitor, above the people.
    pub accusation: Option<&'a SummaryMissionRow>,
    /// Whether it has won, in the colour of that.
    pub result: Option<&'a (String, Color)>,
    pub rows: &'a [SummaryCrewRow],
    /// Kills and deaths are listed, not how everybody is.
    pub counts: bool,
}

/// The heading of a panel.
pub(super) fn title(ui: &mut Ui, parent: NodeId, text: &str) -> NodeId {
    let g = ui.scale().scale;
    let t = ui.text(
        Some(parent),
        Layout::rel(1.0, 0.0),
        text,
        Alignment::TOP_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(t, Some("SubHeadingFont"), false, None);
    let h = ui.fit_text_height(t);
    ui.set_abs_size(t, [ui.rect(parent).w, (2.0 * h as f32 * g) as i32]);
    ui.set_fixed_size(t, true);
    t
}

/// The framed column inside a panel.
pub(super) fn inner_panel(ui: &mut Ui, frame: NodeId, size: [i32; 2], width: f32) -> NodeId {
    let pad = (25.0 * ui.scale().scale) as i32;
    let f = ui.frame(
        Some(frame),
        Layout::abs(size[0] - 2 * pad, size[1] - 2 * pad).anchor(Anchor::Center),
        StyleRef::Named("InnerFrame"),
    );
    let content = ui.group(
        Some(f),
        Layout::rel(width, 0.95).anchor(Anchor::Center),
        false,
        Anchor::TopLeft,
    );
    ui.set_group(content, 0, 0.0, true);
    content
}

impl<'a> CrewPanel<'a> {
    pub fn of_team(team: &'a SummaryTeam) -> Self {
        Self {
            title: &team.title,
            accusation: None,
            result: team.result.as_ref(),
            rows: &team.crew,
            counts: team.counts,
        }
    }

    fn heading(&self, ui: &mut Ui, parent: NodeId) {
        let heading = title(ui, parent, self.title);
        let Some((text, color)) = self.result else {
            return;
        };
        let result = ui.text(
            Some(heading),
            Layout::rel(1.0, 1.0),
            text,
            Alignment::TOP_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(result, Some("SubHeadingFont"), false, None);
        ui.set_text_color(result, *color);
        ui.set_focusable(result, false);
        // The team's name ends where that begins.
        ui.recompute();
        let room = ui.rect(heading).w as f32 - ui.text_width(result) - 20.0;
        let shown = limit(ui, "SubHeadingFont", self.title, room);
        ui.set_text(heading, &shown);
    }

    /// The column heads. Narrow columns hold their heads' words, the name takes the rest.
    fn heads(&self, ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> (NodeId, Vec<NodeId>) {
        let heads = ui.group(Some(parent), Layout::rel(1.0, 0.0), true, Anchor::TopLeft);
        let h = (30.0 * ui.scale().scale) as i32;
        ui.set_limits(heads, [0, h], [i32::MAX, h]);
        ui.set_group(heads, 2, 0.0, true);
        let list: &[(&str, f32)] = if self.counts {
            &[
                ("tabmenu.job", 0.05),
                ("name", 0.35),
                ("killcount", 0.05),
                ("deathcount", 0.05),
            ]
        } else {
            &[
                ("tabmenu.job", 0.05),
                ("name", 0.35),
                ("label.statuslabel", 0.25),
            ]
        };
        let columns = { list.iter() }
            .map(|&(key, w)| {
                let b = ui.button(
                    Some(heads),
                    Layout::rel(w, 1.0),
                    &t.game(key),
                    Alignment::CENTER,
                    StyleRef::Named("GUIButtonSmallFreeScale"),
                );
                ui.set_text_options(b, Some("HotkeyFont"), false, Some(true));
                ui.set_focusable(b, false);
                b
            })
            .collect();
        (heads, columns)
    }

    /// Builds the panel; the holder of its rows.
    pub fn build(
        &self,
        ui: &mut Ui,
        content: NodeId,
        t: &dyn MenuTexts,
        parts: &mut Parts,
    ) -> NodeId {
        let g = ui.scale().scale;
        self.heading(ui, content);
        let (heads, columns) = self.heads(ui, content, t);
        let list = ui.list_box(Some(content), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_scroll_always(list, true);
        let pad = [4.0 * g, 10.0 * g].map(|v| v as i32);
        ui.set_list_padding(list, [pad[0], pad[1], 0, 0]);
        ui.recompute();
        let rows = ui.list_content(list);
        let list_w = ui.rect(rows).w.max(1);
        // The heads end where the scroll bar begins.
        let head_h = (30.0 * g) as i32;
        ui.set_abs_size(heads, [list_w + pad[0], head_h]);
        ui.set_fixed_size(heads, true);
        ui.recompute();
        let widths = self.widths(ui, &columns, list_w);
        for (c, w) in columns.iter().zip(&widths) {
            ui.set_abs_size(*c, [*w, head_h]);
            ui.set_fixed_size(*c, true);
        }
        ui.relayout_group(heads);
        ui.recompute();
        let widths: Vec<i32> = columns.iter().map(|c| ui.rect(*c).w).collect();
        parts.heads.push(columns);
        if let Some(accusation) = self.accusation {
            self.accusation(ui, rows, accusation, parts);
        }
        for (i, r) in self.rows.iter().enumerate() {
            let after = APPEAR_STEP * (i + 1) as f32;
            row(ui, rows, r, &widths, after, parts);
        }
        rows
    }

    fn accusation(
        &self,
        ui: &mut Ui,
        rows: NodeId,
        accusation: &SummaryMissionRow,
        parts: &mut Parts,
    ) {
        let g = ui.scale().scale;
        let entry = mission_row(ui, rows, accusation, g);
        ui.recompute();
        entry.fit(ui);
        if let Some(node) = entry.mark {
            parts.appearing.push(Appearing {
                after: APPEAR_STEP * (self.rows.len() + 1) as f32,
                colors: ui.state_colors(node).unwrap_or([Color::WHITE; 5]),
                node,
                text: false,
                pulse: Some(entry.size),
            });
        }
        let gap = ui.frame(
            Some(rows),
            Layout::abs(ui.rect(rows).w.max(1), (20.0 * g) as i32),
            StyleRef::None,
        );
        ui.set_focusable(gap, false);
    }

    /// The width of every column: as laid out, unless a head's word needs more.
    fn widths(&self, ui: &mut Ui, columns: &[NodeId], list_w: i32) -> Vec<i32> {
        let mut widths: Vec<i32> = columns.iter().map(|c| ui.rect(*c).w).collect();
        // The status' own words are longer than its head.
        let narrow: &[usize] = if self.counts { &[0, 2, 3] } else { &[0] };
        let mut short = false;
        for &i in narrow {
            let needed = ui.text_width(columns[i]).ceil() as i32 + 26;
            if widths[i] < needed {
                (widths[i], short) = (needed, true);
            }
        }
        if short {
            let gaps = 2 * (columns.len() as i32 - 1);
            let taken: i32 = narrow.iter().map(|&i| widths[i]).sum();
            let rest = (list_w - taken - gaps).max(0);
            if self.counts {
                widths[1] = rest;
            } else {
                widths[1] = (rest as f32 * 0.35 / 0.6) as i32;
                widths[2] = rest - widths[1];
            }
        }
        widths
    }
}

fn row(
    ui: &mut Ui,
    rows: NodeId,
    r: &SummaryCrewRow,
    columns: &[i32],
    after: f32,
    parts: &mut Parts,
) {
    let row_h = (45.0 * ui.scale().scale) as i32;
    let list_w = ui.rect(rows).w.max(1);
    let row = ui.frame(
        Some(rows),
        Layout::abs(list_w, row_h),
        StyleRef::Named("ListBoxElement"),
    );
    ui.set_normal_color(row, if r.own { OWN_ROW } else { Color::TRANSPARENT });
    let cells = ui.group(
        Some(row),
        Layout::rel(1.0, 0.9).anchor(Anchor::Center),
        true,
        Anchor::TopLeft,
    );
    ui.set_group(cells, 2, 0.0, true);
    ui.recompute();
    let h = ui.rect(cells).h;
    let job = ui.frame(Some(cells), Layout::abs(columns[0], h), StyleRef::None);
    if let Some(icon) = r.icon.clone() {
        let node = ui.custom(Some(job), Layout::rel(1.0, 1.0));
        let color = r.name_color;
        parts
            .custom
            .insert(node, (Custom::Icon { icon, color }, after));
        ui.set_tooltip(node, Some(r.job.clone()));
    }
    let white = Color::WHITE;
    let mut texts = vec![(&r.name, r.name_color, "Font")];
    match &r.counts {
        Some([kills, deaths]) => {
            texts.extend([(kills, white, "Font"), (deaths, white, "Font")]);
        }
        None => texts.push((&r.status, r.status_color, "SmallFont")),
    }
    for (w, (text, color, font)) in columns[1..].iter().zip(texts) {
        let shown = limit(ui, font, text, *w as f32 - 4.0);
        let id = ui.text(
            Some(cells),
            Layout::abs(*w, h),
            &shown,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some(font), false, None);
        ui.set_text_padding(id, [0.0; 4]);
        ui.set_text_color(id, color);
        if font == "SmallFont" {
            ui.set_tooltip(id, Some(text.clone()));
        }
        parts.appearing.push(Appearing {
            after,
            colors: [color; 5],
            node: id,
            text: true,
            pulse: None,
        });
    }
    if let Some(why) = &r.accused {
        let mark = ui.image(
            Some(row),
            Layout::abs(h, h).anchor(Anchor::CenterRight),
            StyleRef::Named("TraitorVoteButton"),
        );
        ui.set_tooltip(mark, Some(why.clone()));
        parts.appearing.push(Appearing {
            after: 1.0 + after,
            colors: ui.state_colors(mark).unwrap_or([Color::WHITE; 5]),
            node: mark,
            text: false,
            pulse: Some(h),
        });
    }
    if let Some(colors) = ui.state_colors(row) {
        parts.appearing.push(Appearing {
            after,
            colors,
            node: row,
            text: false,
            pulse: None,
        });
    }
}
