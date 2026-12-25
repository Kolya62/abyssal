// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's list of game modes.
//! Rules: `docs/specs/net-lobby-screen.md` §3.

use super::model::{LobbyAction, LobbyData, LobbyMode};
use super::widgets::{named, px, sub_header};
use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Width kept free for the votes at the right end of a row.
pub(super) const VOTES_WIDTH: f32 = 30.0;

/// The word above a column of votes.
pub(super) fn votes_header(ui: &mut Ui, header: NodeId, t: &dyn MenuTexts) -> NodeId {
    let id = ui.text(
        Some(header),
        Layout::rel(0.5, 1.0).anchor(Anchor::TopRight),
        &t.game("Votes"),
        Alignment::CENTER_RIGHT,
        StyleRef::Default,
    );
    ui.set_auto_scale(id, true, false);
    ui.set_focusable(id, false);
    ui.set_visible(id, false);
    id
}

/// The number of votes at the right end of a row.
pub(super) fn votes_text(ui: &mut Ui, row: NodeId) -> NodeId {
    let w = px(ui, VOTES_WIDTH);
    let h = ui.rect(row).h.max(1);
    let id = ui.text(
        Some(row),
        Layout::abs(w, h).anchor(Anchor::CenterRight),
        "",
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_focusable(id, false);
    id
}

/// Votes as shown: nothing for none.
pub(super) fn votes_of(n: u32) -> String {
    if n == 0 { String::new() } else { n.to_string() }
}

#[derive(Debug)]
struct Row {
    frame: NodeId,
    title: NodeId,
    description: NodeId,
    votes: NodeId,
}

/// What a click on a mode needs from the lobby.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModeClick {
    /// Nothing.
    None,
    /// Ask whether to end the campaign, then select this mode.
    LeaveCampaign(usize),
}

/// The list.
#[derive(Debug)]
pub(super) struct Modes {
    votes_word: NodeId,
    list: NodeId,
    rows: Vec<Row>,
    shown: Vec<LobbyMode>,
    width: i32,
}

impl Modes {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let holder = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(holder, 0, 0.005, true);
        let header = sub_header(ui, holder, &t.game("GameMode"));
        let votes_word = votes_header(ui, header, t);
        let list = ui.list_box(Some(holder), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_select_sound(list, true);
        Self {
            votes_word,
            list,
            rows: Vec::new(),
            shown: Vec::new(),
            width: 0,
        }
    }

    fn rebuild(&mut self, ui: &mut Ui, t: &dyn MenuTexts, modes: &[LobbyMode]) {
        for row in self.rows.drain(..) {
            ui.remove(row.frame);
        }
        let content = ui.list_content(self.list);
        for mode in modes {
            let text = |given: &str, prefix: &str| {
                if given.is_empty() {
                    t.game_opt(&format!("{prefix}.{}", mode.identifier))
                        .unwrap_or_default()
                } else {
                    given.to_owned()
                }
            };
            let frame = ui.frame(Some(content), Layout::rel(1.0, 0.25), StyleRef::None);
            let texts = ui.group(
                Some(frame),
                Layout::rel(0.76, 0.9).anchor(Anchor::CenterRight),
                false,
                Anchor::TopLeft,
            );
            let five = px(ui, 5.0);
            ui.set_group(texts, five, 0.0, false);
            let mut block = |s: &str, font: &'static str, wrap: bool| {
                let id = ui.text(
                    Some(texts),
                    Layout::rel(1.0, 0.0),
                    s,
                    Alignment::TOP_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some(font), wrap, None);
                ui.set_auto_scale(id, !wrap, false);
                ui.set_focusable(id, false);
                id
            };
            let name = text(&mode.name, "GameMode");
            let name = if name.is_empty() {
                mode.identifier.clone()
            } else {
                name
            };
            let title = block(&name, "SubHeadingFont", false);
            let about = text(&mode.description, "GameModeDescription");
            let description = block(&about, "SmallFont", true);
            let mut padding = ui.text_padding(description);
            padding[2] = px(ui, VOTES_WIDTH) as f32;
            ui.set_text_padding(description, padding);
            let style = format!("GameModeIcon.{}", mode.identifier.to_ascii_lowercase());
            if ui.resources().styles.style(&style).is_some() {
                let icon = ui.image(
                    Some(frame),
                    Layout::rel(0.2, 0.8)
                        .anchor(Anchor::CenterLeft)
                        .rel_offset(0.02, 0.0),
                    StyleRef::Named(&style),
                );
                ui.set_focusable(icon, false);
            }
            let votes = votes_text(ui, frame);
            self.rows.push(Row {
                frame,
                title,
                description,
                votes,
            });
        }
        self.width = 0;
    }

    /// Row heights follow the wrapped texts, which follow the list's width.
    fn fit(&mut self, ui: &mut Ui) {
        for _ in 0..3 {
            ui.recompute();
            let width = ui.rect(ui.list_content(self.list)).w;
            if width == self.width {
                return;
            }
            self.width = width;
            let five = px(ui, 5.0);
            let least = ui.rect(self.list).h / 4;
            for row in &self.rows {
                let mut h = 0;
                for id in [row.title, row.description] {
                    let text = ui.fit_text_height(id);
                    ui.set_limits(id, [0, text], [i32::MAX, text]);
                    h += text + five;
                }
                let h = ((h as f32 / 0.9).ceil() as i32).max(least);
                ui.set_limits(row.frame, [0, h], [i32::MAX, h]);
                let w = px(ui, VOTES_WIDTH);
                ui.set_abs_size(row.votes, [w, h]);
            }
        }
    }

    pub fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, old: Option<&LobbyData>, d: &LobbyData) {
        let same = |a: &LobbyMode, b: &LobbyMode| {
            a.identifier == b.identifier && a.name == b.name && a.description == b.description
        };
        let rebuilt = self.shown.len() != d.modes.len()
            || self.shown.iter().zip(&d.modes).any(|(a, b)| !same(a, b));
        if rebuilt {
            self.rebuild(ui, t, &d.modes);
        }
        self.shown.clone_from(&d.modes);
        let voting = d.settings.vote_modes;
        for (row, mode) in self.rows.iter().zip(&d.modes) {
            let votes = if voting {
                votes_of(mode.votes)
            } else {
                String::new()
            };
            ui.set_text(row.votes, &votes);
        }
        let moved = old
            .is_none_or(|o| o.selected_mode != d.selected_mode || o.settings.vote_modes != voting);
        if rebuilt || moved {
            ui.select_list_item(self.list, d.selected_mode);
        }
        ui.set_visible(self.votes_word, voting);
        ui.set_enabled(self.list, !d.round_running && (voting || d.may.select_mode));
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> ModeClick {
        let UiEvent::Chosen(id, index) = *event else {
            return ModeClick::None;
        };
        if id != self.list || index >= d.modes.len() {
            return ModeClick::None;
        }
        if d.settings.vote_modes {
            out.push(LobbyAction::VoteMode(index));
            return ModeClick::None;
        }
        // The server decides: until then its mode stays marked.
        ui.select_list_item(self.list, d.selected_mode);
        if !d.may.select_mode || index == d.selected_mode {
            return ModeClick::None;
        }
        if d.is_campaign() {
            return ModeClick::LeaveCampaign(index);
        }
        out.push(LobbyAction::SelectMode(index));
        ModeClick::None
    }

    /// Each update: sizes, and the marked row's texts are the bright ones.
    pub fn update(&mut self, ui: &mut Ui) {
        self.fit(ui);
        let selected = ui.list_selection(self.list);
        let bright = named(ui, "TextColorNormal");
        let enabled = ui.is_enabled(self.list);
        for row in &self.rows {
            let lit = selected.contains(&row.frame) || (enabled && ui.mouse_is_on(row.frame));
            let color = if lit { bright } else { half(bright) };
            ui.set_text_color(row.title, color);
            ui.set_text_color(row.description, color);
        }
    }

    /// List and rows (tests).
    #[cfg(test)]
    pub fn parts(&self) -> (NodeId, Vec<NodeId>) {
        (self.list, self.rows.iter().map(|r| r.frame).collect())
    }
}

fn half(c: Color) -> Color {
    c.mul_alpha(0.5)
}
