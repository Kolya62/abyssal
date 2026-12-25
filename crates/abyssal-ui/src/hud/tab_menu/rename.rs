// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Another name for one's own character: the button beside the skills and the box it opens. Whoever goes
//! on as a bot of the crew after permanent death can do that once.
//!
//! Rules: docs/specs/net-campaign.md §14.5 "The new name".

use super::model::{MemberView, TabMenuModel};
use super::{TabMenu, TalentAction};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::sanitize_name;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, UiEvent};

/// Longest name.
const MAX_NAME: usize = 32;
/// The least height of the box (px at 1080 lines).
const HEIGHT: f32 = 330.0;

/// The open box.
#[derive(Debug)]
pub(super) struct RenameBox {
    frame: MessageBox,
    name: NodeId,
    who: u16,
}

impl TabMenu {
    /// Puts the button below the list of skills, if the character has one.
    pub(super) fn rename_button(&mut self, skills: NodeId, m: &MemberView, t: &dyn MenuTexts) {
        let Some(may) = m.renaming else { return };
        let ui = &mut self.ui;
        let button = ui.button(
            Some(skills),
            Layout::rel(0.6, 0.2),
            &t.game("button.RenameCharacter"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(button, true, false);
        ui.set_tooltip(button, Some(t.game("permadeath.rename.description")));
        ui.set_enabled(button, may);
        self.built.rename = Some((button, m.id));
    }

    fn ask_name(&mut self, who: u16, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let height = (HEIGHT * ui.scale().scale) as i32;
        let answers = [t.game("Confirm"), t.game("Cancel")];
        let title = t.game("button.RenameCharacter");
        let (frame, content) =
            MessageBox::build_custom(ui, &title, &answers, [0.25, 0.25], [400, height]);
        let words = ui.text(
            Some(content),
            Layout::rel(1.0, 0.0),
            &t.game("permadeath.rename.description"),
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(words, None, true, None);
        ui.fit_text_height(words);
        ui.set_fixed_size(words, true);
        let line = ui.style_height("GUITextBox").unwrap_or(30).max(24);
        let name = ui.text_box(
            Some(content),
            Layout::rel(1.0, 0.0)
                .limits([0, line], [i32::MAX, line])
                .anchor(Anchor::TopCenter),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(MAX_NAME));
        // Only what has been on the screen can have the keyboard.
        ui.update(0.0);
        ui.focus_text_box(name);
        self.renaming = Some(RenameBox { frame, name, who });
    }

    pub(super) fn close_rename(&mut self) {
        if let Some(b) = self.renaming.take() {
            b.frame.close(&mut self.ui);
            self.ui.release_focus();
        }
    }

    /// Whether an event was about the name.
    pub(super) fn rename_event(
        &mut self,
        ev: &UiEvent,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) -> bool {
        if let (UiEvent::Clicked(id), Some((button, who))) = (ev, self.built.rename)
            && *id == button
            && self.renaming.is_none()
        {
            self.ask_name(who, t);
            return true;
        }
        let Some(b) = &self.renaming else {
            return false;
        };
        let entered = matches!(ev, UiEvent::Submitted(id) if *id == b.name);
        let clicked = b.frame.clicked(std::slice::from_ref(ev));
        if clicked == Some(0) || entered {
            let name = sanitize_name(&self.ui.text_box_text(b.name));
            let name = name.trim();
            if name.is_empty() {
                self.ui.flash(b.name, None);
                return true;
            }
            let known = model.member(b.who).is_some_and(|m| m.name == name);
            if !known {
                self.actions.push(TalentAction::Rename {
                    character: b.who,
                    name: name.to_owned(),
                });
                if let Some((button, _)) = self.built.rename {
                    self.ui.set_enabled(button, false);
                }
            }
            self.close_rename();
        } else if clicked.is_some() {
            self.close_rename();
        }
        // Nothing behind the box takes clicks.
        true
    }

    /// Somebody types into the menu.
    pub fn has_text_focus(&self) -> bool {
        self.ui.keyboard_focus().is_some()
    }

    /// Where the button is (tests).
    pub fn rename_at(&self) -> Option<crate::rect::Rect> {
        self.built.rename.map(|(b, _)| self.ui.rect(b))
    }

    /// Where the name is written in the open box, and where it is confirmed (tests).
    pub fn rename_parts(&self) -> Option<[crate::rect::Rect; 2]> {
        let b = self.renaming.as_ref()?;
        let confirm = b.frame.buttons().first()?;
        Some([b.name, *confirm].map(|id| self.ui.rect(id)))
    }
}
