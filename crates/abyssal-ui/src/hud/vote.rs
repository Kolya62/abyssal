// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew votes: a frame at the top right with the question, how many
//! have answered, the time and the two answers. Whether there is a vote and
//! what comes of it is the client's business.
//!
//! Rules: docs/specs/net-campaign.md §12.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::input::InputEvent;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

// Matches original behaviour: the voting area, in units of the HUD scale.
const WIDTH: f32 = 400.0;
const PADDING: f32 = 11.0;
const TOP_BUTTONS: f32 = 50.0;
const TIMER_HEIGHT: i32 = 8;
const BUTTON_SHARE: f32 = 0.3;

/// A vote as the player sees it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VoteView {
    /// The question (rich text).
    pub question: String,
    /// How many have answered.
    pub answered: u8,
    /// How many may.
    pub voters: u8,
    /// How much of the time has passed, 0 to 1.
    pub time: f32,
    /// What this player has said.
    pub mine: Option<bool>,
}

#[derive(Debug)]
struct Nodes {
    frame: NodeId,
    counter: NodeId,
    timer: NodeId,
    buttons: Option<[NodeId; 2]>,
}

/// The frame.
pub struct VotePrompt {
    ui: Ui,
    nodes: Option<Nodes>,
    /// Question and answer the frame was made for.
    made_for: (String, Option<bool>),
}

impl std::fmt::Debug for VotePrompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VotePrompt")
            .field("nodes", &self.nodes)
            .finish_non_exhaustive()
    }
}

impl VotePrompt {
    /// Without a vote.
    pub fn new(resources: UiResources, size: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(resources, size)?,
            nodes: None,
            made_for: Default::default(),
        })
    }

    /// The pointer is over the frame.
    #[must_use]
    pub fn mouse_on(&self) -> bool {
        let over = |n: &Nodes| {
            let pointer = self.ui.pointer();
            pointer.is_some_and(|p| self.ui.rect(n.frame).contains(p))
        };
        self.nodes.as_ref().is_some_and(over)
    }

    /// A window event. Returns whether it belongs to the frame alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.ui.resize((*w, *h));
            self.nodes = None;
        }
        self.ui.input(ev);
        self.mouse_on() && matches!(ev, InputEvent::Button { pressed: true, .. })
    }

    /// One frame; returns the player's answer.
    pub fn frame(&mut self, dt: f32, vote: Option<&VoteView>, t: &dyn MenuTexts) -> Option<bool> {
        let Some(vote) = vote else {
            if self.nodes.take().is_some() {
                self.ui.clear();
            }
            return None;
        };
        let made = &self.made_for;
        if self.nodes.is_none() || made.0 != vote.question || made.1 != vote.mine {
            self.build(vote, t);
        }
        if let Some(n) = &self.nodes {
            let count = format!("({}/{})", vote.answered, vote.voters);
            self.ui.set_text(n.counter, &count);
            self.ui
                .set_progress(n.timer, vote.time.clamp(0.0, 1.0), None);
        }
        let events = self.ui.update(dt);
        let [yes, no] = self.nodes.as_ref()?.buttons?;
        events.into_iter().find_map(|e| match e {
            UiEvent::Clicked(id) if id == yes => Some(true),
            UiEvent::Clicked(id) if id == no => Some(false),
            _ => None,
        })
    }

    fn build(&mut self, vote: &VoteView, t: &dyn MenuTexts) {
        self.made_for = (vote.question.clone(), vote.mine);
        let ui = &mut self.ui;
        ui.clear();
        let g = ui.scale().scale;
        let spacing = (PADDING * g) as i32;
        let padding = spacing * 2;
        let width = (WIDTH * g) as i32;
        let inner = width - padding * 2;
        let frame = ui.frame(
            None,
            Layout::abs(width, 100)
                .anchor(Anchor::TopRight)
                .offset(spacing, spacing + (TOP_BUTTONS * g) as i32),
            StyleRef::Default,
        );
        let mut y = padding;
        let question = ui.text(
            Some(frame),
            Layout::abs(inner, 0).offset(padding, y),
            &vote.question,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(question, None, true, None);
        let h = ui.fit_text_height(question);
        ui.set_abs_size(question, [inner, h]);
        y += h + spacing;
        let counter = ui.text(
            Some(frame),
            Layout::abs(inner, 0).offset(padding, y),
            "(0/0)",
            Alignment::CENTER,
            StyleRef::Default,
        );
        let green = paint::named(ui, "Green", Color::rgba(86, 163, 86, 255));
        ui.set_text_color(counter, green);
        let h = ui.fit_text_height(counter);
        ui.set_abs_size(counter, [inner, h]);
        y += h + spacing;
        let bar = spacing.max(TIMER_HEIGHT);
        let timer = ui.progress_bar(
            Some(frame),
            Layout::abs(inner, bar).offset(padding, y),
            StyleRef::Default,
        );
        ui.recompute();
        y += ui.rect(timer).h + spacing;
        let button_width = (inner as f32 * BUTTON_SHARE) as i32;
        let left = width / 2 - button_width - spacing;
        let button = |ui: &mut Ui, x: i32, key: &str| {
            ui.button(
                Some(frame),
                Layout::abs(button_width, 0).offset(x, y),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            )
        };
        let pair = [
            button(ui, left, "yes"),
            button(ui, left + button_width + padding, "no"),
        ];
        ui.recompute();
        let h = ui.rect(pair[0]).h;
        for b in pair {
            ui.set_auto_scale(b, true, false);
            ui.set_visible(b, vote.mine.is_none());
        }
        if let Some(yes) = vote.mine {
            let said = ui.text(
                Some(frame),
                Layout::abs(inner, h).offset(padding, y),
                &t.game(if yes { "yesvoted" } else { "novoted" }),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(said, true, false);
            ui.set_fixed_size(said, true);
        }
        // The frame grows, what is in it does not.
        for id in [question, counter, timer].into_iter().chain(pair) {
            ui.set_fixed_size(id, true);
        }
        ui.set_abs_size(frame, [width, y + h + padding]);
        ui.recompute();
        self.nodes = Some(Nodes {
            frame,
            counter,
            timer,
            buttons: vote.mine.is_none().then_some(pair),
        });
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the frame without a cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if self.nodes.is_some() {
            self.ui.draw_layers(list, &mut |_, _, _| {});
        }
    }

    /// Where an answer is given, for tests.
    #[must_use]
    pub fn answer_at(&self, yes: bool) -> Option<[f32; 2]> {
        let [y, n] = self.nodes.as_ref()?.buttons?;
        let r = self.ui.rect(if yes { y } else { n });
        Some([(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32])
    }

    /// Texts that do not fit, for layout checks.
    pub fn text_problems(&mut self) -> Vec<String> {
        self.ui.update(0.0);
        self.ui.text_problems()
    }
}
