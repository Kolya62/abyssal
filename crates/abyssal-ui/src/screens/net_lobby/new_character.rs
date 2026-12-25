// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's panel of a new character in another window: during a round of a campaign, for a player
//! who wants to go on with somebody else.
//!
//! Rules: `docs/specs/net-campaign.md` §14.5; the panel itself: `docs/specs/net-lobby-screen.md` §8.

use std::sync::Arc;

use super::character::Character;
use super::kept::ask_to_give_up;
use super::model::{LobbyAction, LobbyContent, LobbyData, MyCharacter};
use crate::draw::UiDrawList;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::ui::{NodeId, Ui, UiEvent};

/// The panel. What is chosen in it counts when the player says so.
#[derive(Debug)]
pub struct NewCharacter {
    character: Character,
    content: Arc<LobbyContent>,
    data: LobbyData,
    question: Option<MessageBox>,
}

impl NewCharacter {
    /// Fills `parent` with the panel; `me`: what the player has chosen last.
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        t: &dyn MenuTexts,
        content: Arc<LobbyContent>,
        me: MyCharacter,
    ) -> Self {
        let mut character = Character::build(ui, parent, t).without_ticks(ui);
        ui.recompute();
        let data = LobbyData {
            me: MyCharacter {
                spectate: false,
                kept: None,
                changes_pending: false,
                ..me
            },
            ..LobbyData::default()
        };
        character.sync(ui, t, &content, None, &data);
        Self {
            character,
            content,
            data,
            question: None,
        }
    }

    /// Asks whether to take them.
    pub fn ask(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        if self.question.is_none() {
            self.question = Some(ask_to_give_up(ui, t));
        }
    }

    /// Takes the frame's events. Returns the character once the player wants to be it.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        events: &[UiEvent],
    ) -> Option<MyCharacter> {
        if let Some(q) = &self.question {
            let answer = q.clicked(events)?;
            if let Some(q) = self.question.take() {
                q.close(ui);
            }
            return (answer == 0).then(|| self.data.me.clone());
        }
        let mut news = Vec::new();
        for event in events {
            let (content, data) = (&self.content, &self.data);
            self.character.event(ui, t, content, event, data, &mut news);
        }
        self.character.update(ui, t, &self.content, &mut news);
        let old = self.data.clone();
        let me = &mut self.data.me;
        for action in news {
            match action {
                LobbyAction::Name(name) => me.name = name,
                LobbyAction::Appearance(looks) => me.appearance = *looks,
                LobbyAction::Jobs(jobs) => me.jobs = jobs,
                _ => {}
            }
        }
        if old != self.data {
            let (content, data) = (&self.content, &self.data);
            self.character.sync(ui, t, content, Some(&old), data);
        }
        None
    }

    /// Escape: closes the question or what the jobs opened; false when that is nothing.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if let Some(q) = self.question.take() {
            q.close(ui);
            return true;
        }
        self.character.escape(ui)
    }

    /// Takes away what it opened over the window.
    pub fn close(mut self, ui: &mut Ui) {
        if let Some(q) = self.question.take() {
            q.close(ui);
        }
        self.character.close(ui);
    }

    /// Draws portraits and colours; pass it to [`Ui::draw_with`].
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        self.character.draw_custom(ui, id, list);
    }
}
