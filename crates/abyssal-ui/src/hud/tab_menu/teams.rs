// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Crew tab of a round between two teams: a list for each, the player's own first.
//!
//! Rules: `docs/specs/net-pvp.md` §6, `docs/specs/tab-menu.md` §4.

use super::build::{OWN_ROW, gi, limit};
use super::model::{DuelTeam, TabMenuModel};
use super::{Custom, TabMenu};
use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// The height of a team's name, as a share of the page.
const NAME: f32 = 0.075;
/// The columns: job, name, kills, deaths.
const COLUMNS: [(&str, f32); 4] = [
    ("tabmenu.job", 0.138),
    ("name", 0.45),
    ("killcount", 0.1),
    ("deathcount", 0.1),
];

/// The list of a team as it was built.
#[derive(Debug, Clone, Default)]
pub(super) struct TeamList {
    pub list: Option<NodeId>,
    pub rows: Vec<(NodeId, u16)>,
    /// What the rows show: a change builds them anew.
    shown: Vec<(u16, [u32; 2])>,
    columns: [i32; 4],
}

/// Who is listed of a team and with what: the living.
fn listed(team: &DuelTeam, model: &TabMenuModel) -> Vec<(u16, [u32; 2])> {
    let alive = |id: u16| model.member(id).is_some_and(|m| m.alive);
    { team.members.iter() }
        .filter(|(id, _)| alive(*id))
        .copied()
        .collect()
}

impl TabMenu {
    /// Builds the page.
    pub(super) fn build_teams(&mut self, holder: NodeId, model: &TabMenuModel, t: &dyn MenuTexts) {
        let count = model.teams.len().max(1) as f32;
        let ui = &mut self.ui;
        let page = ui.group(Some(holder), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        let font_px = ui
            .font("HotkeyFont")
            .and_then(|f| f.main.as_ref().map(|m| m.px))
            .unwrap_or(12) as f32;
        let heads_h = font_px / self.built.holder_build_h.max(1) as f32 * 1.5;
        let list_h = (1.0 / count - NAME - heads_h).max(0.1);
        for team in &model.teams {
            let ui = &mut self.ui;
            let name = heading(ui, page, team);
            let sign = ui.image(
                Some(name),
                Layout::rel(1.0, 1.0),
                StyleRef::Named(crate::hud::crew::score::SIGNS[usize::from(team.second)]),
            );
            ui.recompute();
            let h = ui.rect(name).h;
            ui.set_abs_size(sign, [h, h]);
            ui.set_color(sign, team.color);
            ui.set_focusable(sign, false);
            let columns = heads(ui, page, heads_h, t);
            let list = ui.list_box(Some(page), Layout::rel(1.0, list_h), StyleRef::Default);
            ui.set_list_padding(list, [2, 5, 0, 0]);
            ui.set_list_scroll_always(list, true);
            ui.set_list_select_sound(list, true);
            ui.recompute();
            self.built.teams.push(TeamList {
                list: Some(list),
                columns: columns.map(|c| self.ui.rect(c).w),
                ..TeamList::default()
            });
        }
        self.fill_teams(model);
    }

    /// Somebody has died, come back or killed.
    pub(super) fn teams_changed(&self, model: &TabMenuModel) -> bool {
        let built = &self.built.teams;
        built.len() != model.teams.len() || { built.iter().zip(&model.teams) }
            .any(|(b, team)| b.shown != listed(team, model))
    }

    /// Lists everybody.
    pub(super) fn fill_teams(&mut self, model: &TabMenuModel) {
        for (k, team) in model.teams.iter().enumerate() {
            let Some(built) = self.built.teams.get(k).cloned() else {
                continue;
            };
            let Some(list) = built.list else { continue };
            let content = self.ui.list_content(list);
            for c in self.ui.children(content) {
                self.ui.remove(c);
            }
            let shown = listed(team, model);
            let mut rows = Vec::new();
            for &(id, counts) in &shown {
                rows.extend(self.team_row(content, id, counts, &built.columns, model));
            }
            self.built.teams[k] = TeamList {
                rows,
                shown,
                ..built
            };
        }
        self.ui.recompute();
    }

    fn team_row(
        &mut self,
        content: NodeId,
        id: u16,
        counts: [u32; 2],
        columns: &[i32; 4],
        model: &TabMenuModel,
    ) -> Option<(NodeId, u16)> {
        let m = model.member(id)?;
        let ui = &mut self.ui;
        let w = ui.rect(content).w;
        let row = ui.frame(
            Some(content),
            Layout::abs(w, gi(ui, 33.0)),
            StyleRef::Named("ListBoxElement"),
        );
        let own = model.controlled == Some(id);
        ui.set_normal_color(row, if own { OWN_ROW } else { Color::TRANSPARENT });
        let inner = ui.group(
            Some(row),
            Layout::rel(1.0, 0.9).anchor(Anchor::Center),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(inner, 2, 0.0, true);
        ui.recompute();
        let h = ui.rect(inner).h;
        let color = m.job.as_ref().map_or(Color::WHITE, |j| j.color);
        let job = ui.frame(Some(inner), Layout::abs(columns[0], h), StyleRef::None);
        if let Some(icon) = m.job.as_ref().and_then(|j| j.icon.clone()) {
            self.add_custom(job, Custom::Icon { icon, color });
        }
        let ui = &mut self.ui;
        let name = limit(ui, "Font", &m.name, columns[1] as f32 - 4.0);
        let [kills, deaths] = counts.map(|n| n.to_string());
        let texts = [(name, color), (kills, Color::WHITE), (deaths, Color::WHITE)];
        for (w, (text, color)) in columns[1..].iter().zip(texts) {
            let id = ui.text(
                Some(inner),
                Layout::abs(*w, h),
                &text,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("Font"), false, None);
            ui.set_text_padding(id, [0.0; 4]);
            ui.set_text_color(id, color);
            ui.set_focusable(id, false);
        }
        Some((row, id))
    }

    /// Whom the row `index` of a list is, if it is one of these; the choice in the others goes.
    pub(super) fn team_choice(&mut self, list: NodeId, index: usize) -> Option<u16> {
        let k = self.built.teams.iter().position(|b| b.list == Some(list))?;
        for (i, other) in self.built.teams.iter().enumerate() {
            if let Some(other) = other.list.filter(|_| i != k) {
                self.ui.set_list_selection(other, &[]);
            }
        }
        self.built.teams[k].rows.get(index).map(|(_, id)| *id)
    }
}

/// The team's name in its colour, beside its sign.
fn heading(ui: &mut Ui, page: NodeId, team: &DuelTeam) -> NodeId {
    let id = ui.text(
        Some(page),
        Layout::rel(1.0, NAME),
        &team.name,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, None, false, Some(true));
    ui.set_text_color(id, team.color);
    ui.recompute();
    let r = ui.rect(id);
    ui.set_text_padding(id, [r.h as f32 + 10.0, 0.0, 10.0, 0.0]);
    let shown = limit(
        ui,
        "Font",
        &team.name.to_uppercase(),
        (r.w - r.h) as f32 - 20.0,
    );
    ui.set_text(id, &shown);
    id
}

/// The heads of the columns. The narrow ones hold their words, the name takes the rest.
fn heads(ui: &mut Ui, page: NodeId, height: f32, t: &dyn MenuTexts) -> [NodeId; 4] {
    let r = ui.rect(page);
    let bar = crate::hud::crew::layout::scroll_thickness(ui.scale().scale, r.h);
    let w = r.w - bar;
    let row = ui.group(
        Some(page),
        Layout::rel(w as f32 / r.w.max(1) as f32, height).offset(2, 0),
        true,
        Anchor::TopLeft,
    );
    ui.set_group(row, 2, 0.0, true);
    let nodes = COLUMNS.map(|(key, rel)| {
        let b = ui.button(
            Some(row),
            Layout::rel(rel, 1.0),
            &t.game(key),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmallFreeScale"),
        );
        ui.set_text_options(b, Some("HotkeyFont"), false, Some(true));
        ui.set_focusable(b, false);
        b
    });
    ui.recompute();
    let h = ui.rect(row).h;
    let mut widths = nodes.map(|n| ui.rect(n).w);
    let mut short = false;
    for i in [0, 2, 3] {
        let needed = ui.text_width(nodes[i]).ceil() as i32 + 26;
        if widths[i] < needed {
            (widths[i], short) = (needed, true);
        }
    }
    if short {
        widths[1] = (w - 6 - widths[0] - widths[2] - widths[3]).max(0);
        for (n, w) in nodes.into_iter().zip(widths) {
            ui.set_abs_size(n, [w, h]);
            ui.set_fixed_size(n, true);
        }
        ui.relayout_group(row);
        ui.recompute();
    }
    nodes
}
