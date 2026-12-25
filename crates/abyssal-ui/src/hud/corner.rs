// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The top right corner during a multiplayer round: the vote for ending the
//! round, the server's log in a window, and whether the free camera goes with
//! the submarine.
//!
//! Rules: docs/specs/net-admin.md §8.1.

use std::sync::Arc;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::input::{InputEvent, Key};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::LogLine;
use crate::screens::net_lobby::server_log::ServerLog;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

// Matches original behaviour: the area for the buttons at the top, in units of the HUD scale, and what
// is in it.
const PADDING: f32 = 11.0;
const HEIGHT: f32 = 50.0;
const SPACING: i32 = 5;
const SHARE: f32 = 0.1;
const LEAST_WIDTH: i32 = 150;
const TICK: f32 = 0.4;
const BUTTON: f32 = 0.6;
/// The window: at least so big.
const WINDOW: [i32; 2] = [700, 500];

/// What the corner shows.
#[derive(Debug, Clone, Default)]
pub struct CornerView {
    /// Something hides the interface.
    pub hidden: bool,
    /// This player may vote for ending the round.
    pub may_vote: bool,
    /// The votes for ending the round and how many may vote.
    pub votes: (u8, u8),
    /// The lines of the log, for those who may read it.
    pub log: Option<Arc<Vec<LogLine>>>,
    /// The campaign's windows are open: there is no button for the log.
    pub campaign_open: bool,
    /// Whether the free camera goes with the submarine; `None`: there is no free camera.
    pub follows_sub: Option<bool>,
}

/// What the player wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerAction {
    /// Votes for ending the round, or no longer.
    EndRound(bool),
    /// The free camera goes with the submarine, or not.
    FollowSub(bool),
}

#[derive(Debug)]
struct Window {
    /// Everything, dark around the window.
    around: NodeId,
    frame: NodeId,
    log: ServerLog,
    close: NodeId,
}

#[derive(Debug)]
struct Nodes {
    row: NodeId,
    vote: NodeId,
    log: NodeId,
    follow: NodeId,
    /// The votes for those who see no tick box.
    votes: NodeId,
}

/// The corner.
pub struct RoundCorner {
    ui: Ui,
    nodes: Option<Nodes>,
    window: Option<Window>,
    /// The words of the vote as they stand there.
    words: String,
    /// The player has voted for ending the round.
    voted: bool,
}

impl std::fmt::Debug for RoundCorner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundCorner")
            .field("nodes", &self.nodes)
            .field("window", &self.window)
            .finish_non_exhaustive()
    }
}

impl RoundCorner {
    /// The corner of a round that begins.
    pub fn new(resources: UiResources, size: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(resources, size)?,
            nodes: None,
            window: None,
            words: String::new(),
            voted: false,
        })
    }

    /// The log's window is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.window.is_some()
    }

    /// What is typed belongs to the window.
    #[must_use]
    pub fn has_text_focus(&self) -> bool {
        self.is_open() && self.ui.keyboard_focus().is_some()
    }

    /// The pointer is over something of the corner.
    #[must_use]
    pub fn mouse_on(&self) -> bool {
        let Some(pointer) = self.ui.pointer() else {
            return false;
        };
        let over = |id: NodeId| self.ui.is_visible(id) && self.ui.rect(id).contains(pointer);
        let buttons = |n: &Nodes| over(n.row) && [n.vote, n.log, n.follow].into_iter().any(over);
        self.is_open() || self.nodes.as_ref().is_some_and(buttons)
    }

    /// Closes the window. Returns whether it was open.
    pub fn close(&mut self) -> bool {
        let Some(window) = self.window.take() else {
            return false;
        };
        self.ui.release_focus();
        self.ui.remove(window.around);
        true
    }

    /// A window event. Returns whether it belongs to the corner alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.close();
            self.ui.resize((*w, *h));
            self.ui.clear();
            self.nodes = None;
        }
        if let InputEvent::Key {
            key: Key::Escape,
            pressed: true,
            ..
        } = ev
            && self.close()
        {
            return true;
        }
        let typing = self.has_text_focus();
        self.ui.input(ev);
        match ev {
            InputEvent::Button { pressed: true, .. } => self.mouse_on(),
            InputEvent::Wheel(_) => self.is_open(),
            InputEvent::Key { .. } | InputEvent::Text(_) => typing,
            _ => false,
        }
    }

    /// One frame.
    pub fn frame(&mut self, dt: f32, view: &CornerView, t: &dyn MenuTexts) -> Vec<CornerAction> {
        if self.nodes.is_none() {
            self.build(t);
        }
        self.show(view, t);
        let mut actions = Vec::new();
        for event in self.ui.update(dt) {
            if let Some(window) = &mut self.window {
                window.log.event(&mut self.ui, &event);
            }
            match event {
                UiEvent::Clicked(id) if self.nodes.as_ref().is_some_and(|n| n.log == id) => {
                    if !self.close()
                        && let Some(lines) = &view.log
                    {
                        self.open(lines, t);
                    }
                }
                UiEvent::Clicked(id) if self.window.as_ref().is_some_and(|w| w.close == id) => {
                    self.close();
                }
                UiEvent::MouseClicked { on: Some(on), .. }
                    if self.window.as_ref().is_some_and(|w| w.around == on) =>
                {
                    self.close();
                }
                UiEvent::Toggled(id, on) => {
                    let Some(n) = &self.nodes else { continue };
                    if id == n.vote {
                        self.voted = on;
                        actions.push(CornerAction::EndRound(on));
                    } else if id == n.follow {
                        actions.push(CornerAction::FollowSub(on));
                    }
                }
                _ => {}
            }
        }
        actions
    }

    fn show(&mut self, view: &CornerView, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let Some(n) = &self.nodes else { return };
        ui.set_visible(n.row, !view.hidden);
        ui.set_visible(n.vote, view.may_vote);
        ui.set_visible(n.log, view.log.is_some() && !view.campaign_open);
        ui.set_visible(n.follow, view.follows_sub.is_some());
        if let Some(follows) = view.follows_sub
            && ui.ticked(n.follow) != follows
        {
            ui.set_ticked(n.follow, follows);
        }
        let (yes, all) = view.votes;
        let end = t.game("EndRound");
        let words = if yes > 0 {
            format!("{end} {yes}/{all}")
        } else {
            end
        };
        if self.words != words {
            ui.set_text(ui.tick_box_label(n.vote).unwrap_or(n.vote), &words);
            let told = t.game("EndRoundVotes");
            let told = told.replace("[votes]", &yes.to_string());
            ui.set_text(n.votes, &told.replace("[max]", &all.to_string()));
            self.words = words;
        }
        ui.set_visible(n.votes, yes > 0 && !view.may_vote);
        match (&view.log, &mut self.window) {
            // The right was taken.
            (None, Some(_)) => {
                self.close();
            }
            (Some(lines), Some(window)) => {
                window.log.add(ui, lines);
                window.log.update(ui);
            }
            _ => {}
        }
    }

    fn build(&mut self, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let g = ui.scale().scale;
        let padding = (PADDING * g) as i32;
        let height = (HEIGHT * g) as i32;
        let width = i32::try_from(ui.screen().0).unwrap_or(i32::MAX) - padding * 2;
        let row = ui.group(
            None,
            Layout::abs(width, height).offset(padding, padding),
            true,
            Anchor::CenterRight,
        );
        ui.set_group(row, SPACING, 0.0, false);
        let place = |h: f32| Layout::rel(SHARE, h).limits([LEAST_WIDTH, 0], [i32::MAX; 2]);
        let vote = ui.tick_box(
            Some(row),
            place(TICK),
            &t.game("EndRound"),
            StyleRef::Default,
        );
        ui.set_auto_scale(vote, true, false);
        ui.set_ticked(vote, self.voted);
        let log = ui.button(
            Some(row),
            place(BUTTON),
            &t.game("ServerLog"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(log, true, false);
        let follow = ui.tick_box(
            Some(row),
            place(TICK),
            &t.game("CamFollowSubmarine"),
            StyleRef::Default,
        );
        ui.set_auto_scale(follow, true, false);
        ui.recompute();
        let at = ui.rect(vote);
        let votes = ui.text(
            None,
            Layout::abs(at.w, height).offset(at.x, padding),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_text_options(votes, Some("SmallFont"), true, None);
        ui.set_text_color(votes, Color::rgba(255, 255, 255, 255));
        ui.set_focusable(votes, false);
        self.words.clear();
        self.nodes = Some(Nodes {
            row,
            vote,
            log,
            follow,
            votes,
        });
    }

    fn open(&mut self, lines: &[LogLine], t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let around = ui.frame(
            None,
            Layout::rel(1.0, 1.0),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_focusable(around, true);
        let frame = ui.frame(
            Some(around),
            Layout::rel(0.5, 0.5)
                .anchor(Anchor::Center)
                .limits(WINDOW, [i32::MAX; 2]),
            StyleRef::Default,
        );
        let inner = ui.frame(
            Some(frame),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(inner, false);
        ui.recompute();
        let (mut log, close) = ServerLog::build_window(ui, inner, t);
        log.add(ui, lines);
        log.show(ui, true);
        log.focus(ui);
        self.window = Some(Window {
            around,
            frame,
            log,
            close,
        });
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the corner without a cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if self.nodes.is_some() {
            self.ui.draw_layers(list, &mut |_, _, _| {});
        }
    }

    /// The interface, for pictures and checks of the layout.
    pub fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// Where the tick box of the vote, the log's button and, if it is open, the log's window and its
    /// button to close are; for tests.
    #[must_use]
    pub fn places(&self) -> Option<[crate::rect::Rect; 4]> {
        let n = self.nodes.as_ref()?;
        let window = |f: fn(&Window) -> NodeId| {
            let id = self.window.as_ref().map(f);
            id.map_or_else(Default::default, |id| self.ui.rect(id))
        };
        let (vote, log) = (self.ui.rect(n.vote), self.ui.rect(n.log));
        Some([vote, log, window(|w| w.frame), window(|w| w.close)])
    }
}
