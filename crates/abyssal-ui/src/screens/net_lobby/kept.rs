// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The character a player has in the campaign, where the lobby shows the one to be made else: nothing of
//! it can be changed, but it can be given up.
//!
//! Rules: `docs/specs/net-campaign.md` §14.4.

use std::cell::RefCell;
use std::sync::Arc;

use super::model::{KeptCharacter, LobbyAction, LobbyContent};
use super::widgets::px;
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::new_game::HeadPainter;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Tells its portrait from other screens'.
const PORTRAIT: u8 = 8;

/// The question before a character of the campaign is given up.
pub(super) fn ask_to_give_up(ui: &mut Ui, t: &dyn MenuTexts) -> MessageBox {
    MessageBox::build(
        ui,
        &t.game("NewCampaignCharacterHeader"),
        &t.game("NewCampaignCharacterText"),
        &[t.game("Yes"), t.game("No")],
        None,
    )
}

/// The sheet.
#[derive(Debug)]
pub(super) struct Kept {
    pub root: NodeId,
    shown: KeptCharacter,
    picture: NodeId,
    /// Its textures are read when it is drawn for the first time.
    heads: RefCell<HeadPainter>,
    give_up: Option<NodeId>,
    question: Option<MessageBox>,
}

impl Kept {
    pub fn build(
        ui: &mut Ui,
        area: NodeId,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        c: &KeptCharacter,
    ) -> Self {
        let root = ui.frame(Some(area), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(root, false);
        // The button has a place of its own at the bottom; what is above it ends before.
        let share = if c.replaceable { 0.88 } else { 1.0 };
        let column = ui.group(
            Some(root),
            Layout::rel(1.0, share),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, px(ui, 4.0), 0.0, false);
        let name = ui.text_box(
            Some(column),
            Layout::rel(1.0, 0.065 / share),
            &c.name,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(name, false);
        let picture = ui.custom(Some(column), Layout::rel(1.0, 0.16 / share));
        ui.set_focusable(picture, false);
        ui.recompute();
        let whole = ui.rect(column);
        let mut left = whole.bottom() - ui.rect(picture).bottom();
        let mut line = |ui: &mut Ui, words: &str, font: &'static str, color: Option<Color>| {
            let align = if color.is_some() {
                Alignment::CENTER_LEFT
            } else {
                Alignment::CENTER
            };
            let id = ui.text(
                Some(column),
                Layout::rel(1.0, 0.0),
                words,
                align,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some(font), true, None);
            if let Some(color) = color {
                ui.set_text_color(id, color);
            }
            ui.fit_text_height(id);
            ui.set_fixed_size(id, true);
            ui.set_focusable(id, false);
            ui.recompute();
            left -= ui.rect(id).h + px(ui, 4.0);
            // Whatever has no room any more is left out.
            if left < 0 {
                ui.remove(id);
            }
        };
        match c.dead {
            Some(ironman) => {
                line(ui, &t.game("deceased"), "LargeFont", None);
                let infos: &[&str] = if ironman {
                    &["lobby.ironmaninfo"]
                } else {
                    &["lobby.permadeathinfo", "lobby.permadeathoptionsexplanation"]
                };
                for key in infos {
                    line(ui, &t.game(key), "Font", None);
                }
            }
            None => {
                line(ui, &c.job, "SubHeadingFont", None);
                line(ui, &t.game("Skills"), "SubHeadingFont", Some(Color::WHITE));
                for (skill, level) in &c.skills {
                    let words = format!("  - {skill}: {}", *level as i32);
                    let bright = Color::WHITE.mul_alpha(0.5 + level / 200.0);
                    line(ui, &words, "SmallFont", Some(bright));
                }
            }
        }
        let give_up = c.replaceable.then(|| {
            let b = ui.button(
                Some(root),
                Layout::rel(0.8, 0.1).anchor(Anchor::BottomCenter),
                &t.game("CreateNew"),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            b
        });
        ui.recompute();
        Self {
            root,
            shown: c.clone(),
            picture,
            heads: RefCell::new(HeadPainter::new(
                content.art.as_ref().map(Arc::clone),
                PORTRAIT,
            )),
            give_up,
            question: None,
        }
    }

    /// Whether this is what it shows.
    pub fn shows(&self, c: &KeptCharacter) -> bool {
        self.shown == *c
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<LobbyAction>,
    ) {
        if let Some(q) = &self.question {
            if let Some(answer) = q.clicked(std::slice::from_ref(event)) {
                self.close_question(ui);
                if answer == 0 {
                    out.push(LobbyAction::GiveUpCharacter);
                }
            }
            return;
        }
        if matches!(event, UiEvent::Clicked(id) if Some(*id) == self.give_up) {
            self.question = Some(ask_to_give_up(ui, t));
        }
    }

    fn close_question(&mut self, ui: &mut Ui) {
        if let Some(q) = self.question.take() {
            q.close(ui);
        }
    }

    /// Escape: closes the question; false when there is none.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        let asks = self.question.is_some();
        self.close_question(ui);
        asks
    }

    pub fn close(mut self, ui: &mut Ui) {
        self.close_question(ui);
        ui.remove(self.root);
    }

    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        if id == self.picture
            && let Some(head) = self.shown.head
        {
            let at = ui.rect(id).to_f32();
            self.heads.borrow_mut().draw(list, head, at, 1.0);
        }
    }

    /// The button and the open question (tests).
    pub fn parts(&self) -> (Option<NodeId>, Option<&MessageBox>) {
        (self.give_up, self.question.as_ref())
    }
}
