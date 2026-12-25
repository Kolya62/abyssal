// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The boxes shown while joining a server: connecting, the password, and
//! why the connection ended.
//! Rules: `docs/specs/net-lobby-screen.md` §14.

use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::widgets::{dots, named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The player's answer to a box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinAnswer {
    /// Stop connecting, or leave instead of giving a password.
    Cancel,
    /// Try this password.
    Password(String),
    /// The reason was read.
    Read,
}

#[derive(Debug)]
enum Kind {
    Connecting { time: f32 },
    Password { field: NodeId },
    Lost,
}

/// One of the boxes. It lies over everything built before it.
#[derive(Debug)]
pub struct JoinBox {
    frame: MessageBox,
    kind: Kind,
}

impl JoinBox {
    /// Connecting to a server: its name, or its address when the name is
    /// not known.
    pub fn connecting(ui: &mut Ui, t: &dyn MenuTexts, server: &str) -> Self {
        let server = if server.trim().is_empty() {
            t.game("Unknown")
        } else {
            server.to_owned()
        };
        let body = t.game("ConnectingTo").replace("[serverip]", &server);
        let header = dots(&t.game("Connecting"), 2.0);
        Self {
            frame: MessageBox::build(ui, &header, &body, &[t.game("Cancel")], None),
            kind: Kind::Connecting { time: 0.0 },
        }
    }

    /// The server wants a password. `failed_attempts`: how many wrong ones
    /// it has had from us (the number it sends; the original calls it
    /// "retries left").
    pub fn password(ui: &mut Ui, t: &dyn MenuTexts, failed_attempts: u32) -> Self {
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);
        let button = ui.style_height("GUIButton").unwrap_or(35) + 5;
        // Header, box, the red line and both buttons.
        let least = ((4 * line + 2 * button + 20) as f32 / 0.85) as i32;
        let (frame, content) = MessageBox::build_custom(
            ui,
            &t.game("PasswordRequired"),
            &[t.game("OK"), t.game("Cancel")],
            [0.25, 0.1],
            [400, px(ui, 170.0).max(least)],
        );
        ui.recompute();
        let w = ui.rect(content).w;
        let field = ui.text_box(
            Some(content),
            Layout::abs(w * 4 / 5, line).anchor(Anchor::TopCenter),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_masked(field, true);
        if failed_attempts > 0 {
            let wrong = ui.text(
                Some(content),
                Layout::abs(w, line),
                &t.game("incorrectpassword"),
                Alignment::CENTER,
                StyleRef::Default,
            );
            let red = named(ui, "Red");
            ui.set_text_color(wrong, red);
            ui.set_auto_scale(wrong, true, false);
        }
        ui.focus_text_box(field);
        Self {
            frame,
            kind: Kind::Password { field },
        }
    }

    /// The connection ended (`was_connected`) or never came about; `reason`
    /// is shown as it is.
    pub fn lost(ui: &mut Ui, t: &dyn MenuTexts, was_connected: bool, reason: &str) -> Self {
        let header = t.game(if was_connected {
            "ConnectionLost"
        } else {
            "CouldNotConnectToServer"
        });
        Self {
            frame: MessageBox::build(ui, &header, reason, &[t.game("OK")], None),
            kind: Kind::Lost,
        }
    }

    /// Handles this update's events; the caller closes the box after an
    /// answer.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        dt: f32,
        t: &dyn MenuTexts,
    ) -> Option<JoinAnswer> {
        let clicked = self.frame.clicked(events);
        match &mut self.kind {
            Kind::Connecting { time } => {
                *time = (*time + dt) % 3600.0;
                let header = dots(&t.game("Connecting"), *time);
                self.frame.set_header(ui, &header);
                clicked.map(|_| JoinAnswer::Cancel)
            }
            Kind::Password { field } => {
                let entered = events.contains(&UiEvent::Submitted(*field));
                match clicked {
                    Some(1) => Some(JoinAnswer::Cancel),
                    Some(_) => Some(JoinAnswer::Password(ui.text_box_text(*field))),
                    None if entered => Some(JoinAnswer::Password(ui.text_box_text(*field))),
                    None => None,
                }
            }
            Kind::Lost => clicked.map(|_| JoinAnswer::Read),
        }
    }

    /// Escape: what it means for this box.
    pub fn escape(&self) -> JoinAnswer {
        match self.kind {
            Kind::Connecting { .. } | Kind::Password { .. } => JoinAnswer::Cancel,
            Kind::Lost => JoinAnswer::Read,
        }
    }

    /// Removes the box.
    pub fn close(self, ui: &mut Ui) {
        if let Kind::Password { field } = self.kind
            && ui.keyboard_focus() == Some(field)
        {
            ui.release_focus();
        }
        self.frame.close(ui);
    }

    /// Buttons, and the password's text box (tests).
    #[cfg(test)]
    pub(super) fn parts(&self) -> (&[NodeId], Option<NodeId>) {
        let field = match self.kind {
            Kind::Password { field } => Some(field),
            _ => None,
        };
        (self.frame.buttons(), field)
    }
}
