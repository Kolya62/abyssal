// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The panels beside the settings window: which monsters appear, and the
//! additional cargo.
//! Rules: `docs/specs/net-admin.md` §6.3.

use super::model::{CargoItem, ServerSettingsContent};
use super::rows::{label, line, list_room, tick};
use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::widgets::{Number, SearchBox, px};
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// The most kinds of cargo, and the most of a kind.
const MOST: [usize; 2] = [20, 10];

/// The room beside the window for a panel as high as 0.7 of the tab `tab`:
/// (x, y, width, height).
fn beside(ui: &Ui, window: Rect, tab: Rect, right: bool) -> [i32; 4] {
    let (gap, area) = (px(ui, 4.0), ui.ui_rect());
    let free = if right {
        area.right() - window.right()
    } else {
        window.x - area.x
    };
    let w = (tab.w / 2).min(free - 2 * gap).max(1);
    let h = tab.h * 7 / 10;
    let x = if right {
        window.right() + gap
    } else {
        window.x - gap - w
    };
    [x, tab.bottom() - h, w, h]
}

/// A frame at a place on the screen.
fn frame(ui: &mut Ui, parent: NodeId, [x, y, w, h]: [i32; 4]) -> NodeId {
    let at = ui.rect(parent);
    let id = ui.frame(
        Some(parent),
        Layout::abs(w, h).offset(x - at.x, y - at.y),
        StyleRef::Default,
    );
    ui.recompute();
    id
}

/// The monsters.
#[derive(Debug)]
pub(super) struct Monsters {
    root: NodeId,
    /// Tick boxes with the places in the server's list.
    ticks: Vec<(NodeId, usize)>,
    base: Vec<bool>,
}

impl Monsters {
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        [window, tab]: [Rect; 2],
        content: &ServerSettingsContent,
        may_edit: bool,
    ) -> Self {
        let place = beside(ui, window, tab, false);
        let root = frame(ui, parent, place);
        let list = ui.list_box(
            Some(root),
            Layout::rel(0.94, 0.95).anchor(Anchor::Center),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        let (list, w) = list_room(ui, list);
        let mut names: Vec<(usize, &String)> = content.monsters.iter().enumerate().collect();
        names.sort_by_key(|n| n.1.to_lowercase());
        let h = px(ui, 25.0).max(18);
        let ticks = { names.into_iter() }
            .map(|(place, name)| {
                let id = tick(ui, list, [w, h], name, "Font");
                ui.set_enabled(id, may_edit);
                (id, place)
            })
            .collect();
        ui.recompute();
        Self {
            root,
            ticks,
            base: Vec::new(),
        }
    }

    fn now(&self, ui: &Ui) -> Vec<bool> {
        let mut all = vec![true; self.ticks.len()];
        for (id, place) in &self.ticks {
            all[*place] = ui.ticked(*id);
        }
        all
    }

    /// All of them, if the player has changed one.
    pub fn changed(&self, ui: &Ui) -> Option<Vec<bool>> {
        let now = self.now(ui);
        (self.base.len() == now.len() && now != self.base).then_some(now)
    }

    /// What the server says; the player's changes stay.
    pub fn take(&mut self, ui: &mut Ui, on: &[bool]) {
        if self.changed(ui).is_none() {
            for (id, place) in &self.ticks {
                ui.set_ticked(*id, on.get(*place).copied().unwrap_or(true));
            }
        }
        self.base = on.to_vec();
        self.base.resize(self.ticks.len(), true);
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The tick boxes in the order shown (tests).
    #[cfg(test)]
    pub fn ticks(&self) -> Vec<NodeId> {
        self.ticks.iter().map(|t| t.0).collect()
    }
}

#[derive(Debug)]
struct CargoRow {
    root: NodeId,
    identifier: String,
    /// The name in lower case.
    name: String,
    number: Number,
}

/// The cargo.
#[derive(Debug)]
pub(super) struct Cargo {
    root: NodeId,
    search: SearchBox,
    rows: Vec<CargoRow>,
    base: Vec<(String, u8)>,
}

impl Cargo {
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        parent: NodeId,
        [window, tab]: [Rect; 2],
        content: &ServerSettingsContent,
        may_edit: bool,
    ) -> Self {
        let place = beside(ui, window, tab, true);
        let root = frame(ui, parent, place);
        let holder = ui.group(
            Some(root),
            Layout::rel(0.94, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.recompute();
        let room = ui.rect(holder);
        let line_h = ui.style_height("GUITextBox").unwrap_or(px(ui, 28.0));
        let search = SearchBox::build(
            ui,
            holder,
            Layout::abs(room.w, line_h),
            &t.game("serverlog.filter"),
        );
        let gap = px(ui, 6.0);
        let list = ui.list_box(
            Some(holder),
            Layout::abs(room.w, (room.h - line_h - gap).max(1)),
            StyleRef::Default,
        );
        ui.set_group(holder, gap, 0.0, false);
        ui.set_list_selectable(list, false);
        let (list, w) = list_room(ui, list);
        let rows = { content.cargo.iter() }
            .map(|item| CargoRow::build(ui, list, w, item, may_edit))
            .collect();
        ui.recompute();
        Self {
            root,
            search,
            rows,
            base: Vec::new(),
        }
    }

    fn now(&self, ui: &Ui) -> Vec<(String, u8)> {
        let amount = |r: &CargoRow| {
            let n = u8::try_from(r.number.value(ui)).unwrap_or(u8::MAX);
            (n > 0).then(|| (r.identifier.clone(), n))
        };
        let mut all: Vec<_> = self.rows.iter().filter_map(amount).collect();
        all.sort();
        all
    }

    /// All of it, if the player has changed some.
    pub fn changed(&self, ui: &Ui) -> Option<Vec<(String, u8)>> {
        let now = self.now(ui);
        (now != self.base).then_some(now)
    }

    /// What the server says; the player's changes stay.
    pub fn take(&mut self, ui: &mut Ui, cargo: &[(String, u8)], first: bool) {
        if first || self.changed(ui).is_none() {
            for row in &self.rows {
                let same = |c: &&(String, u8)| c.0.eq_ignore_ascii_case(&row.identifier);
                let n = cargo.iter().find(same).map_or(0, |c| c.1);
                ui.set_text_box_text(row.number.field, &n.to_string());
            }
        }
        let known = |r: &CargoRow| {
            let same = |c: &&(String, u8)| c.0.eq_ignore_ascii_case(&r.identifier);
            let found = cargo.iter().find(same).filter(|c| c.1 > 0)?;
            Some((r.identifier.clone(), found.1))
        };
        self.base = self.rows.iter().filter_map(known).collect();
        self.base.sort();
    }

    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent) {
        if matches!(event, UiEvent::TextChanged(id) if *id == self.search.field) {
            let wanted = self.search.wanted(ui);
            for row in &self.rows {
                let shown = row.name.contains(&wanted);
                ui.set_visible(row.root, shown);
                ui.set_ignore_layout(row.root, !shown);
            }
            ui.recompute();
            return;
        }
        for i in 0..self.rows.len() {
            let before = self.rows[i].number.value(ui);
            self.rows[i].number.event(ui, event);
            // No more than so many kinds.
            if before == 0 && self.rows[i].number.value(ui) > 0 && self.now(ui).len() > MOST[0] {
                ui.set_text_box_text(self.rows[i].number.field, "0");
            }
        }
    }

    pub fn update(&self, ui: &mut Ui) {
        self.search.update(ui);
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The search box and the numbers (tests).
    #[cfg(test)]
    pub fn parts(&self) -> (NodeId, Vec<(NodeId, Number)>) {
        let rows = self.rows.iter().map(|r| (r.root, r.number.clone()));
        (self.search.field, rows.collect())
    }
}

impl CargoRow {
    fn build(ui: &mut Ui, list: NodeId, w: i32, item: &CargoItem, may_edit: bool) -> Self {
        let h = px(ui, 34.0).max(24);
        let row = line(ui, list, w, h);
        let beside = (w * 35 / 100).max(px(ui, 90.0));
        let gap = px(ui, 6.0);
        let picture = match &item.icon {
            Some((sprite, color)) => {
                let id = ui.image_sprite(
                    Some(row),
                    Layout::abs(h, h),
                    sprite.clone(),
                    ScaleMode::SmallestExtent,
                );
                ui.set_color(id, *color);
                id
            }
            None => ui.custom(Some(row), Layout::abs(h, h)),
        };
        ui.set_focusable(picture, false);
        let blank = ui.custom(Some(row), Layout::abs(gap, 1));
        ui.set_fixed_size(blank, true);
        let room = (w - h - beside - 2 * gap).max(1);
        label(ui, row, [room, h], &item.name, "SmallFont", None);
        let blank = ui.custom(Some(row), Layout::abs(gap, 1));
        ui.set_fixed_size(blank, true);
        let most = u32::try_from(MOST[1]).unwrap_or(u32::MAX);
        let number = Number::build(ui, row, beside, h.min(px(ui, 28.0)), most);
        if !may_edit {
            ui.set_tree_enabled(row, false);
            ui.dim_disabled_tree(row, 0.8);
        }
        Self {
            root: row,
            identifier: item.identifier.clone(),
            name: item.name.to_lowercase(),
            number,
        }
    }
}
