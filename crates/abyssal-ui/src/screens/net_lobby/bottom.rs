// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's bottom bar: leaving, the file transfer, the automatic
//! restart, being ready, and starting, joining or ending the round.
//! Rules: `docs/specs/net-lobby-screen.md` §10.

use super::missions::DIMMED;
use super::model::{FileTransfer, LobbyAction, LobbyData, LobbySetting};
use super::widgets::{named, readable_time};
use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Colour of the transfer's bar.
const TRANSFER_COLOR: Color = Color::rgba(0, 100, 0, 255);

/// What a click asks the lobby for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarClick {
    /// Nothing.
    None,
    /// Ask whether to leave.
    Leave,
    /// Ask whether to end the round.
    EndRound,
    /// Start a round.
    Start,
    /// Join the running round.
    Join,
}

/// The bar.
#[derive(Debug)]
pub(super) struct Bottom {
    leave: NodeId,
    left: NodeId,
    transfer: NodeId,
    transfer_title: NodeId,
    transfer_bar: NodeId,
    transfer_text: NodeId,
    transfer_cancel: NodeId,
    countdown: NodeId,
    restart_box: NodeId,
    restart: NodeId,
    right: NodeId,
    ready_box: NodeId,
    ready: NodeId,
    join: NodeId,
    end: NodeId,
    start: NodeId,
    /// Seconds until the restart, counted down here between updates.
    seconds: f32,
    /// The player has asked to join and waits.
    joining: bool,
}

impl Bottom {
    pub fn build(ui: &mut Ui, bar: NodeId, t: &dyn MenuTexts) -> Self {
        let part = |ui: &mut Ui, w: f32| {
            let g = ui.group(Some(bar), Layout::rel(w, 1.0), true, Anchor::CenterLeft);
            ui.set_group(g, 0, 0.005, true);
            g
        };
        let [left, middle, right] = [0.3, 0.4, 0.3].map(|w| part(ui, w));
        let button = |ui: &mut Ui, parent: NodeId, w: f32, key: &str| {
            let b = ui.button(
                Some(parent),
                Layout::rel(w, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            b
        };
        let boxed = |ui: &mut Ui, parent: NodeId| {
            let f = ui.frame(
                Some(parent),
                Layout::rel(1.0, 1.0),
                StyleRef::Named("TextFrame"),
            );
            ui.set_focusable(f, false);
            f
        };
        let leave = button(ui, left, 0.5, "disconnect");

        let transfer = boxed(ui, left);
        let inside = ui.group(
            Some(transfer),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(inside, 0, 0.05, true);
        let small = |ui: &mut Ui, parent: NodeId, h: f32, align: Alignment| {
            let id = ui.text(
                Some(parent),
                Layout::rel(1.0, h),
                "",
                align,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), false, None);
            ui.set_auto_scale(id, true, true);
            ui.set_focusable(id, false);
            id
        };
        let transfer_title = small(ui, inside, 0.5, Alignment::CENTER_LEFT);
        let row = ui.group(
            Some(inside),
            Layout::rel(1.0, 0.5),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(row, 0, 0.0, true);
        let transfer_bar = ui.progress_bar(Some(row), Layout::rel(0.6, 1.0), StyleRef::Default);
        let transfer_text = small(ui, transfer_bar, 1.0, Alignment::CENTER_LEFT);
        let transfer_cancel = ui.button(
            Some(row),
            Layout::rel(0.4, 1.0),
            &t.game("cancel"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(transfer_cancel, true, false);
        ui.set_visible(transfer, false);
        ui.set_ignore_layout(transfer, true);

        let countdown = ui.text(
            Some(middle),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Named("TextFrame"),
        );
        ui.set_text_options(countdown, Some("SmallFont"), false, None);
        ui.set_text_padding(countdown, [5.0; 4]);
        ui.set_auto_scale(countdown, true, false);
        ui.set_visible(countdown, false);
        let ticked = |ui: &mut Ui, parent: NodeId, key: &str| {
            let holder = boxed(ui, parent);
            let tick = ui.tick_box(
                Some(holder),
                Layout::rel(0.95, 0.75).anchor(Anchor::Center),
                &t.game(key),
                StyleRef::Default,
            );
            ui.set_auto_scale(tick, true, false);
            (holder, tick)
        };
        let (restart_box, restart) = ticked(ui, middle, "AutoRestart");
        ui.dim_disabled_tree(restart, DIMMED);

        let (ready_box, ready) = ticked(ui, right, "ReadyToStartTickBox");
        let join = button(ui, right, 1.0, "ServerListJoin");
        let end = button(ui, right, 1.0, "endround");
        let red = named(ui, "Red");
        ui.set_button_colors(end, red, red, red.scale(0.8));
        let start = button(ui, right, 1.0, "StartGameButton");
        Self {
            leave,
            left,
            transfer,
            transfer_title,
            transfer_bar,
            transfer_text,
            transfer_cancel,
            countdown,
            restart_box,
            restart,
            right,
            ready_box,
            ready,
            join,
            end,
            start,
            seconds: 0.0,
            joining: false,
        }
    }

    fn show_transfer(&self, ui: &mut Ui, transfer: Option<&FileTransfer>) {
        if ui.is_visible(self.transfer) != transfer.is_some() {
            ui.set_visible(self.transfer, transfer.is_some());
            ui.set_ignore_layout(self.transfer, transfer.is_none());
            ui.set_rel_size(self.leave, [0.5, 1.0]);
            ui.set_rel_size(self.transfer, [1.0, 1.0]);
            ui.relayout_group(self.left);
            ui.recompute();
        }
        if let Some(f) = transfer {
            ui.set_text(self.transfer_title, &f.title);
            ui.set_text(self.transfer_text, &f.progress_text);
            ui.set_progress(self.transfer_bar, f.progress, Some(TRANSFER_COLOR));
        }
    }

    /// `begins`: the start button begins a campaign.
    pub fn sync(&mut self, ui: &mut Ui, old: Option<&LobbyData>, d: &LobbyData, begins: bool) {
        if old.is_none_or(|o| o.transfer != d.transfer) {
            self.show_transfer(ui, d.transfer.as_ref());
        }
        let s = &d.settings;
        let was = old.map(|o| &o.settings);
        if was.is_none_or(|w| w.restart_countdown != s.restart_countdown) {
            self.seconds = s.restart_countdown;
        }
        if was.is_none_or(|w| w.auto_restart != s.auto_restart) {
            ui.set_ticked(self.restart, s.auto_restart);
        }
        ui.set_tree_enabled(self.restart, d.may.manage_settings);
        ui.set_visible(self.restart_box, !d.is_campaign());
        if old.is_none_or(|o| o.me.ready != d.me.ready) {
            ui.set_ticked(self.ready, d.me.ready);
        }
        if old.is_none_or(|o| o.round_running != d.round_running) {
            self.set_joining(ui, false);
        }
        self.show_buttons(ui, d, begins);
    }

    /// Which buttons there are.
    pub fn show_buttons(&self, ui: &mut Ui, d: &LobbyData, begins: bool) {
        let running = d.round_running;
        let shown = [
            (self.ready_box, !running),
            (self.join, running),
            (self.end, running && d.may.manage_round),
            (
                self.start,
                begins
                    || !running
                        && if d.is_campaign() {
                            d.campaign_running && d.may_set_up
                        } else {
                            d.may.manage_round
                        },
            ),
        ];
        for (id, shown) in shown {
            ui.set_visible(id, shown);
            ui.set_ignore_layout(id, !shown);
            // Stretching has changed the widths: all share the bar again.
            ui.set_rel_size(id, [1.0, 1.0]);
        }
        ui.relayout_group(self.right);
    }

    /// The join button works again, or waits for the server.
    pub fn set_joining(&mut self, ui: &mut Ui, joining: bool) {
        self.joining = joining;
        ui.set_enabled(self.join, !joining);
    }

    /// The start button works, or waits for the server.
    pub fn set_starting(&self, ui: &mut Ui, starting: bool) {
        ui.set_enabled(self.start, !starting);
    }

    /// Unticks "ready"; true if it was ticked.
    pub fn unready(&self, ui: &mut Ui) -> bool {
        let was = ui.ticked(self.ready);
        ui.set_ticked(self.ready, false);
        was
    }

    pub fn event(&mut self, event: &UiEvent, out: &mut Vec<LobbyAction>) -> BarClick {
        match *event {
            UiEvent::Clicked(id) if id == self.leave => return BarClick::Leave,
            UiEvent::Clicked(id) if id == self.end => return BarClick::EndRound,
            UiEvent::Clicked(id) if id == self.start => return BarClick::Start,
            UiEvent::Clicked(id) if id == self.join && !self.joining => return BarClick::Join,
            UiEvent::Clicked(id) if id == self.transfer_cancel => {
                out.push(LobbyAction::CancelTransfer);
            }
            UiEvent::Toggled(id, on) if id == self.restart => {
                out.push(LobbyAction::Setting(LobbySetting::AutoRestart(on)));
            }
            UiEvent::Toggled(id, on) if id == self.ready => out.push(LobbyAction::Ready(on)),
            _ => {}
        }
        BarClick::None
    }

    pub fn update(&mut self, ui: &mut Ui, t: &dyn MenuTexts, dt: f32) {
        let counting = self.seconds > 0.0 && ui.ticked(self.restart);
        if counting {
            self.seconds = (self.seconds - dt).max(0.0);
            let time = readable_time(t, self.seconds);
            ui.set_text(
                self.countdown,
                &format!("{} {time}", t.game("RestartingIn")),
            );
        }
        ui.set_visible(self.countdown, counting);
    }

    /// Buttons: leave, join, end, start (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> [NodeId; 4] {
        [self.leave, self.join, self.end, self.start]
    }

    /// Tick boxes: restart, ready; the countdown; the transfer's button
    /// (tests).
    #[cfg(test)]
    pub fn others(&self) -> [NodeId; 4] {
        [
            self.restart,
            self.ready,
            self.countdown,
            self.transfer_cancel,
        ]
    }
}
