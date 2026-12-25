// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list of the banned players.
//! Rules: `docs/specs/net-admin.md` §6.5.

use super::model::BanView;
use super::rows::{label, line, list_room};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::widgets::px;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The list.
#[derive(Debug)]
pub(super) struct Bans {
    list: NodeId,
    shown: Vec<BanView>,
    /// Lifted here; the server may not know it yet.
    lifted: Vec<u32>,
    buttons: Vec<(NodeId, u32)>,
}

impl Bans {
    /// The list fills `parent`.
    pub fn build(ui: &mut Ui, parent: NodeId) -> Self {
        let list = ui.list_box(Some(parent), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.recompute();
        Self {
            list,
            shown: Vec::new(),
            lifted: Vec::new(),
            buttons: Vec::new(),
        }
    }

    /// Shows these bans.
    pub fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts, bans: &[BanView], may_unban: bool) {
        let known = |id: &u32| bans.iter().any(|b| b.id == *id);
        self.lifted.retain(known);
        let left = bans.iter().filter(|b| !self.lifted.contains(&b.id));
        let left: Vec<BanView> = left.cloned().collect();
        if left != self.shown || self.buttons.len() != left.len() {
            self.fill(ui, t, &left, may_unban);
            self.shown = left;
        }
        for (id, _) in &self.buttons {
            ui.set_enabled(*id, may_unban);
        }
    }

    fn fill(&mut self, ui: &mut Ui, t: &dyn MenuTexts, bans: &[BanView], may_unban: bool) {
        let (content, room) = list_room(ui, self.list);
        for id in ui.children(content) {
            ui.remove(id);
        }
        self.buttons.clear();
        let (pad, gap) = (px(ui, 10.0), px(ui, 4.0));
        let inner = (room - 2 * pad).max(1);
        let small = ui.style_height("GUIButtonSmall").unwrap_or(px(ui, 24.0));
        let text_h = px(ui, 20.0);
        for ban in bans {
            let frame = ui.frame(
                Some(content),
                Layout::abs(room, 1),
                StyleRef::Named("InnerFrame"),
            );
            ui.set_fixed_size(frame, true);
            let mut y = pad;
            let mut place = |ui: &mut Ui, row: NodeId| {
                ui.set_offset(row, [pad, y]);
                y += ui.rect(row).h + gap;
            };
            let button_w = (inner / 4).max(px(ui, 90.0));
            let head = line(ui, frame, inner, small);
            let name = match &ban.who {
                Some(who) => format!("{} ({who})", ban.name),
                None => ban.name.clone(),
            };
            label(ui, head, [inner - button_w, small], &name, "Font", None);
            let button = ui.button(
                Some(head),
                Layout::abs(button_w, small),
                &t.game("BanListRemove"),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmall"),
            );
            ui.set_auto_scale(button, true, false);
            ui.set_enabled(button, may_unban);
            self.buttons.push((button, ban.id));
            place(ui, head);
            let until = match &ban.ends {
                Some(time) => t.game("BanExpires").replace("[time]", time),
                None => t.game("BanPermanent"),
            };
            let why = if ban.reason.trim().is_empty() {
                t.game("None")
            } else {
                ban.reason.clone()
            };
            let why = format!("{} {why}", t.game("BanReason"));
            for text in [until, why] {
                let row = line(ui, frame, inner, text_h);
                label(ui, row, [inner, text_h], &text, "SmallFont", None);
                place(ui, row);
            }
            let h = (y - gap + pad).max(px(ui, 70.0));
            ui.set_abs_size(frame, [room, h]);
            let rule = ui.image(
                Some(content),
                Layout::abs(room, px(ui, 6.0)),
                StyleRef::Named("HorizontalLine"),
            );
            ui.set_fixed_size(rule, true);
            ui.set_focusable(rule, false);
        }
        ui.recompute();
    }

    /// The ban whose button was clicked; it leaves the list.
    pub fn event(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> Option<u32> {
        let UiEvent::Clicked(id) = event else {
            return None;
        };
        let (_, ban) = *self.buttons.iter().find(|b| b.0 == *id)?;
        self.lifted.push(ban);
        let left: Vec<BanView> = { self.shown.iter() }
            .filter(|b| b.id != ban)
            .cloned()
            .collect();
        self.fill(ui, t, &left, true);
        self.shown = left;
        Some(ban)
    }

    /// The buttons (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> Vec<NodeId> {
        self.buttons.iter().map(|b| b.0).collect()
    }
}

/// Fills a tab's page; its size is known afterwards.
pub(super) fn page(ui: &mut Ui, parent: NodeId) -> NodeId {
    let page = ui.group(
        Some(parent),
        Layout::rel(0.95, 0.95).anchor(Anchor::Center),
        false,
        Anchor::TopLeft,
    );
    ui.recompute();
    page
}
