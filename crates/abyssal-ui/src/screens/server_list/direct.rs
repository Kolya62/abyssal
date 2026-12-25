// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The prompt for a server's address.
//! Rules: `docs/specs/net-lobby-screen.md` §13.

use super::model::ServerAddress;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::widgets::px;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// What the prompt was left with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Entered {
    /// Join this server.
    Join(ServerAddress),
    /// Keep it as a favourite.
    Favorite(ServerAddress),
    /// The text is no address.
    Bad(String),
    /// Nothing.
    Cancel,
}

/// The prompt.
#[derive(Debug)]
pub(super) struct DirectJoin {
    frame: MessageBox,
    field: NodeId,
}

impl DirectJoin {
    /// With `steam` the servers of players can be joined by their account.
    pub fn open(ui: &mut Ui, t: &dyn MenuTexts, steam: bool) -> Self {
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);
        let button = ui.style_height("GUIButton").unwrap_or(35) + 5;
        let buttons = ["ServerListJoin", "AddToFavorites", "Cancel"].map(|k| t.game(k));
        // Header, label, box and the buttons.
        let least = ((4 * line + 3 * button + 20) as f32 / 0.85) as i32;
        let (frame, content) = MessageBox::build_custom(
            ui,
            &t.game("ServerListDirectJoin"),
            &buttons,
            [0.25, 0.2],
            [400, least.max(150)],
        );
        ui.recompute();
        let w = ui.rect(content).w * 4 / 5;
        let label = ui.text(
            Some(content),
            Layout::abs(w, line).anchor(Anchor::TopCenter),
            &t.game(if steam { "ServerEndpoint" } else { "ServerIP" }),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(label, true, false);
        let field = ui.text_box(
            Some(content),
            Layout::abs(w, line).anchor(Anchor::TopCenter),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.focus_text_box(field);
        let it = Self { frame, field };
        it.allow(ui);
        it
    }

    /// The first two buttons need a text.
    fn allow(&self, ui: &mut Ui) {
        let some = !ui.text_box_text(self.field).trim().is_empty();
        self.frame.set_button_enabled(ui, 0, some);
        self.frame.set_button_enabled(ui, 1, some);
    }

    pub fn event(&self, ui: &mut Ui, event: &UiEvent) -> Option<Entered> {
        let clicked = self.frame.clicked(std::slice::from_ref(event));
        let wanted = match (event, clicked) {
            (UiEvent::TextChanged(id), _) if *id == self.field => {
                self.allow(ui);
                return None;
            }
            (UiEvent::Submitted(id), _) if *id == self.field => {
                if ui.text_box_text(self.field).trim().is_empty() {
                    return None;
                }
                ui.push_sound(UiSound::Select);
                0
            }
            (_, Some(i)) => i,
            _ => return None,
        };
        if wanted > 1 {
            return Some(Entered::Cancel);
        }
        let text = ui.text_box_text(self.field);
        Some(match ServerAddress::parse(&text) {
            Some(address) if wanted == 0 => Entered::Join(address),
            Some(address) => Entered::Favorite(address),
            None => Entered::Bad(text),
        })
    }

    /// The address was no good: the box says so and waits for another.
    pub fn refuse(&self, ui: &mut Ui) {
        ui.flash(self.field, None);
        ui.focus_text_box(self.field);
    }

    pub fn close(self, ui: &mut Ui) {
        if ui.keyboard_focus() == Some(self.field) {
            ui.release_focus();
        }
        self.frame.close(ui);
    }

    /// Text box and buttons (tests).
    #[cfg(test)]
    pub fn parts(&self) -> (NodeId, &[NodeId]) {
        (self.field, self.frame.buttons())
    }
}
