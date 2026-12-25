// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's log, beside the lobby's chat or in a window of a round: its
//! lines, a filter by what they are about and one by words.
//! Rules: `docs/specs/net-admin.md` §8.

use super::model::LogLine;
use super::widgets::{SearchBox, gap, px};
use crate::color::Color;
use crate::hud::machines::frame::normalize;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Most lines shown.
const MOST: usize = 500;

/// What a line can be about: the end of the text's key, and the colour.
pub(super) const KINDS: [(&str, [u8; 3]); 14] = [
    ("ChatMessage", [173, 216, 230]),
    ("ItemInteraction", [205, 205, 180]),
    ("InventoryUsage", [255, 234, 85]),
    ("AttackDeath", [204, 74, 78]),
    ("Spawning", [163, 73, 164]),
    ("Wiring", [255, 157, 85]),
    ("ServerMessage", [157, 225, 160]),
    ("ConsoleUsage", [0, 162, 232]),
    ("Money", [0, 128, 0]),
    ("DoSProtection", [255, 69, 0]),
    ("Karma", [75, 88, 255]),
    ("Talent", [125, 125, 255]),
    ("Traitors", [107, 69, 158]),
    ("Error", [255, 0, 0]),
];

/// The height of a kind's tick box in the window.
const ROW: i32 = 30;

fn kind_name(kind: usize, t: &dyn MenuTexts) -> String {
    let name = KINDS[kind].0;
    let known = t.game_opt(&format!("ServerLog.{name}"));
    known.unwrap_or_else(|| name.to_owned())
}

fn color(kind: usize) -> Color {
    let [r, g, b] = KINDS.get(kind).map_or([255; 3], |k| k.1);
    Color::rgba(r, g, b, 255)
}

#[derive(Debug)]
struct Shown {
    id: u64,
    node: NodeId,
    kind: usize,
    /// The text in lower case.
    words: String,
}

/// The log.
#[derive(Debug)]
pub(crate) struct ServerLog {
    root: NodeId,
    turn: NodeId,
    list: NodeId,
    ticks: Vec<NodeId>,
    search: SearchBox,
    lines: Vec<Shown>,
    width: i32,
    /// The newest line is at the top.
    newest_first: bool,
}

impl ServerLog {
    /// Builds it over all of `parent`, hidden.
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let root = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(root, 0, 0.0, true);
        gap(ui, root, 1.0, 0.02);
        let row = ui.group(Some(root), Layout::rel(1.0, 0.9), true, Anchor::TopLeft);
        ui.set_group(row, 0, 0.0, true);
        let left = ui.group(Some(row), Layout::rel(0.6, 1.0), false, Anchor::TopLeft);
        ui.set_group(left, 0, 0.0, true);
        let turn = ui.button(
            Some(left),
            Layout::rel(1.0, 0.05),
            "",
            Alignment::CENTER,
            StyleRef::Named("UIToggleButtonVertical"),
        );
        let list = ui.list_box(Some(left), Layout::rel(1.0, 0.95), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        let filters = ui.list_box(Some(row), Layout::rel(0.4, 1.0), StyleRef::Default);
        ui.set_list_selectable(filters, false);
        gap(ui, root, 1.0, 0.02);
        let search = SearchBox::build(
            ui,
            root,
            Layout::rel(1.0, 0.07),
            &t.game("ServerLog.Filter"),
        );
        ui.recompute();
        let content = ui.list_content(filters);
        let h = px(ui, 25.0).max(16);
        let ticks = (0..KINDS.len())
            .map(|i| {
                let id = ui.tick_box(
                    Some(content),
                    Layout::rel(1.0, 0.0).limits([0, h], [i32::MAX, h]),
                    &kind_name(i, t),
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some("SmallFont"), false, None);
                ui.set_auto_scale(id, true, false);
                ui.set_text_state_colors(id, [color(i); 4]);
                ui.set_ticked(id, true);
                id
            })
            .collect();
        ui.set_visible(root, false);
        Self::of(root, turn, list, ticks, search)
    }

    /// Builds it over all of the window `parent` (§8.1), with a button that
    /// closes it.
    pub fn build_window(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> (Self, NodeId) {
        let root = ui.frame(Some(parent), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(root, false);
        let left = ui.group(Some(root), Layout::rel(0.25, 1.0), false, Anchor::TopLeft);
        ui.recompute();
        let width = ui.rect(left).w;
        let ticks: Vec<NodeId> = (0..KINDS.len())
            .map(|i| {
                let id = ui.tick_box(
                    Some(left),
                    Layout::abs(width, ROW),
                    &kind_name(i, t),
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some("SmallFont"), false, None);
                ui.set_text_state_colors(id, [color(i); 4]);
                ui.set_ticked(id, true);
                id
            })
            .collect();
        normalize(ui, &ticks);
        let right = ui.group(
            Some(root),
            Layout::rel(0.75, 1.0).anchor(Anchor::CenterRight),
            false,
            Anchor::TopRight,
        );
        ui.set_group(right, 0, 0.02, true);
        let row = ui.group(
            Some(right),
            Layout::rel(1.0, 0.05),
            true,
            Anchor::CenterLeft,
        );
        let word = ui.text(
            Some(row),
            Layout::rel(0.2, 1.0),
            &t.game("ServerLog.Filter"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(word, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(word, true, false);
        let search = SearchBox::build(ui, row, Layout::rel(0.8, 1.0), "");
        let h = px(ui, 25.0).max(16);
        ui.set_limits(row, [0, h], [i32::MAX, h]);
        let lines = ui.group(Some(right), Layout::rel(1.0, 0.95), false, Anchor::TopLeft);
        ui.set_group(lines, 0, 0.0, true);
        let turn = ui.button(
            Some(lines),
            Layout::rel(1.0, 0.05),
            "",
            Alignment::CENTER,
            StyleRef::Named("UIToggleButtonVertical"),
        );
        let list = ui.list_box(Some(lines), Layout::rel(1.0, 0.95), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        let close = ui.button(
            Some(right),
            Layout::rel(0.25, 0.05),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.recompute();
        (Self::of(root, turn, list, ticks, search), close)
    }

    fn of(root: NodeId, turn: NodeId, list: NodeId, ticks: Vec<NodeId>, search: SearchBox) -> Self {
        Self {
            root,
            turn,
            list,
            ticks,
            search,
            lines: Vec::new(),
            width: 0,
            newest_first: false,
        }
    }

    /// The box for words gets the keyboard.
    pub fn focus(&self, ui: &mut Ui) {
        ui.focus_text_box(self.search.field);
    }

    pub fn show(&self, ui: &mut Ui, visible: bool) {
        ui.set_visible(self.root, visible);
        if visible {
            ui.set_list_scroll(self.list, if self.newest_first { 0.0 } else { 1.0 });
        }
    }

    fn wanted(&self, ui: &Ui, line: &Shown, words: &str) -> bool {
        let kind = self.ticks.get(line.kind).is_none_or(|id| ui.ticked(*id));
        kind && line.words.contains(words)
    }

    /// Adds the lines that are not there yet.
    pub fn add(&mut self, ui: &mut Ui, lines: &[LogLine]) {
        let last = self.lines.last().map(|l| l.id);
        let fresh = lines.iter().filter(|l| last.is_none_or(|last| l.id > last));
        let fresh: Vec<&LogLine> = fresh.collect();
        if fresh.is_empty() {
            return;
        }
        ui.recompute();
        let (at, hidden) = ui.list_scroll(self.list);
        let content = ui.list_content(self.list);
        let words = self.search.wanted(ui);
        for line in fresh {
            let node = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                &format!("[{}] {}", line.time, line.text),
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(node, Some("SmallFont"), true, None);
            ui.set_text_color(node, color(line.kind));
            ui.set_focusable(node, false);
            let shown = Shown {
                id: line.id,
                node,
                kind: line.kind,
                words: line.text.to_lowercase(),
            };
            let visible = self.wanted(ui, &shown, &words);
            ui.set_visible(node, visible);
            ui.set_ignore_layout(node, !visible);
            self.lines.push(shown);
        }
        let old = self.lines.len().saturating_sub(MOST);
        for line in self.lines.drain(..old) {
            ui.remove(line.node);
        }
        self.arrange(ui);
        self.width = 0;
        self.fit(ui);
        let now = ui.list_scroll(self.list).1;
        let end = if self.newest_first { 0.0 } else { 1.0 };
        if hidden <= 0 || (at - end).abs() < 0.001 {
            ui.set_list_scroll(self.list, end);
        } else if now > 0 && !self.newest_first {
            // The lines being read stay where they are.
            ui.set_list_scroll(self.list, at * hidden as f32 / now as f32);
        }
    }

    fn arrange(&self, ui: &mut Ui) {
        let mut order: Vec<NodeId> = self.lines.iter().map(|l| l.node).collect();
        if self.newest_first {
            order.reverse();
        }
        ui.set_children_order(ui.list_content(self.list), order);
    }

    fn fit(&mut self, ui: &mut Ui) {
        for _ in 0..3 {
            ui.recompute();
            let width = ui.rect(ui.list_content(self.list)).w;
            if width == self.width {
                return;
            }
            self.width = width;
            for line in &self.lines {
                let h = ui.text_height(line.node).ceil() as i32;
                ui.set_limits(line.node, [0, h], [i32::MAX, h]);
            }
        }
    }

    fn filter(&mut self, ui: &mut Ui) {
        let words = self.search.wanted(ui);
        for i in 0..self.lines.len() {
            let visible = self.wanted(ui, &self.lines[i], &words);
            ui.set_visible(self.lines[i].node, visible);
            ui.set_ignore_layout(self.lines[i].node, !visible);
        }
        ui.recompute();
        ui.set_list_scroll(self.list, if self.newest_first { 0.0 } else { 1.0 });
    }

    /// Each update while it is shown.
    pub fn update(&self, ui: &mut Ui) {
        self.search.update(ui);
    }

    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent) {
        match *event {
            UiEvent::Clicked(id) if id == self.turn => {
                self.newest_first = !self.newest_first;
                for arrow in ui.children(self.turn) {
                    ui.set_flip_vertical(arrow, self.newest_first);
                }
                self.arrange(ui);
                ui.recompute();
            }
            UiEvent::Toggled(id, _) if self.ticks.contains(&id) => self.filter(ui),
            UiEvent::TextChanged(id) if id == self.search.field => self.filter(ui),
            _ => {}
        }
    }

    /// The button that turns the order round, the ticks, the search box and
    /// the lines that are shown, from the top (tests).
    #[cfg(test)]
    pub fn parts(&self, ui: &Ui) -> (NodeId, Vec<NodeId>, NodeId, Vec<u64>) {
        let rows = ui.children(ui.list_content(self.list));
        let of = |id: &NodeId| self.lines.iter().find(|l| l.node == *id);
        let shown = { rows.iter() }.filter(|id| ui.is_visible(**id));
        let ids = shown.filter_map(of).map(|l| l.id).collect();
        (self.turn, self.ticks.clone(), self.search.field, ids)
    }
}
