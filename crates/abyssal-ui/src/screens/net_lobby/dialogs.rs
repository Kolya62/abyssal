// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The boxes over the lobby: questions, the welcome message, waiting for
//! the round, the window about a player and the reason for a kick or ban.
//! Rules: `docs/specs/net-lobby-screen.md` §2, §9, §10.

use std::sync::Arc;

use super::model::{
    BanDuration, LobbyAction, LobbyClient, LobbyPermissions, Muted, RightsView, SubKey,
};
use super::rights::{RightsPanel, least_height};
use super::widgets::{Number, dots, percent, px};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::save_table::BackupBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Longest reason (UTF-16 units).
const MAX_REASON_LEN: usize = 100;
/// Seconds the start button waits for the server.
const START_TIMEOUT: f32 = 10.0;
/// The loudest a player can be made.
const MAX_VOLUME: f32 = 2.0;
/// Seconds to wait for a campaign.
const CAMPAIGN_TIMEOUT: f32 = 20.0;

/// What a yes means.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Then {
    /// Leave the server.
    Leave,
    /// End the round.
    EndRound,
    /// Select a mode.
    SelectMode(usize),
    /// Select a submarine.
    SelectSub {
        /// Which.
        sub: SubKey,
        /// For the second team.
        enemy: bool,
    },
    /// Something else.
    Do(LobbyAction),
}

impl Then {
    fn action(self) -> LobbyAction {
        match self {
            Self::Leave => LobbyAction::Leave,
            Self::EndRound => LobbyAction::EndRound,
            Self::SelectMode(i) => LobbyAction::SelectMode(i),
            Self::SelectSub { sub, enemy } => LobbyAction::SelectSub { sub, enemy },
            Self::Do(action) => action,
        }
    }
}

/// What the lobby does after an event of a box.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Outcome {
    /// The box stays.
    Open,
    /// The box closes; perhaps with an action.
    Close(Option<LobbyAction>),
    /// The box stays; an action.
    Act(LobbyAction),
    /// Ask why the player is kicked or banned.
    Reason {
        /// Session id.
        client: u8,
        /// Banned.
        ban: bool,
    },
    /// Load this save, or its backup, after the check of its packages.
    Load {
        /// The save's path on the server.
        path: String,
        /// The backup.
        backup: Option<u32>,
    },
}

/// The window about a player.
#[derive(Debug)]
pub(super) struct PlayerWindow {
    canvas: NodeId,
    behind: NodeId,
    frame: NodeId,
    client: u8,
    mute: Option<NodeId>,
    volume: Option<Volume>,
    rights: Option<RightsPanel>,
    ban: Option<NodeId>,
    vote: Option<NodeId>,
    kick: Option<NodeId>,
    close: NodeId,
}

/// How loud a player is heard: the slider and the number above it.
#[derive(Debug)]
struct Volume {
    slider: NodeId,
    number: NodeId,
}

impl Volume {
    /// A line of text over a slider, `w` wide, at `y`.
    fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        parent: NodeId,
        [w, y, line]: [i32; 3],
        volume: f32,
    ) -> Self {
        let text = |ui: &mut Ui, x: i32, w: i32, text: &str, align| {
            let id = ui.text(
                Some(parent),
                Layout::abs(w, line).offset(x, y),
                text,
                align,
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            id
        };
        let left = w * 6 / 10;
        text(
            ui,
            0,
            left,
            &t.game("VoiceChatVolume"),
            Alignment::CENTER_LEFT,
        );
        let now = percent(t, volume);
        let number = text(ui, left, w - left, &now, Alignment::CENTER_RIGHT);
        let slider = ui.scroll_bar(
            Some(parent),
            Layout::abs(w, slider_height(ui)).offset(0, y + line),
            StyleRef::Named("GUISlider"),
            true,
            0.1,
            0.0,
        );
        ui.set_scroll_value(slider, volume / MAX_VOLUME);
        Self { slider, number }
    }
}

fn slider_height(ui: &Ui) -> i32 {
    ui.style_height("GUISlider").unwrap_or(px(ui, 22.0)).max(1)
}

/// The question why.
#[derive(Debug)]
pub(super) struct ReasonPrompt {
    frame: MessageBox,
    client: u8,
    reason: NodeId,
    ban: Option<BanInputs>,
}

#[derive(Debug)]
struct BanInputs {
    forever: NodeId,
    row: NodeId,
    days: Number,
    hours: Number,
}

/// An open box.
#[derive(Debug)]
pub(super) enum Dialog {
    /// A question; the first button means yes.
    Ask(MessageBox, Then),
    /// Something to read.
    Tell(MessageBox),
    /// Waiting for the round to start or for a campaign.
    Starting {
        /// The box.
        frame: MessageBox,
        /// Its header, followed by dots.
        header: String,
        /// Seconds it is open.
        time: f32,
        /// Seconds it stays open at most.
        limit: f32,
    },
    /// The save was made with another respawn mode: go back, or load it.
    Respawn(MessageBox, String),
    /// The backups of a save.
    Backups(BackupBox, String),
    /// The window about a player.
    Player(PlayerWindow),
    /// Why a player is kicked or banned.
    Reason(ReasonPrompt),
}

impl Dialog {
    /// Asks with a yes and a no button.
    pub fn ask(ui: &mut Ui, header: &str, body: &str, buttons: [String; 2], then: Then) -> Self {
        Self::Ask(MessageBox::build(ui, header, body, &buttons, None), then)
    }

    /// Tells something.
    pub fn tell(ui: &mut Ui, t: &dyn MenuTexts, header: &str, body: &str) -> Self {
        Self::Tell(MessageBox::build(ui, header, body, &[t.game("OK")], None))
    }

    /// The welcome message, in a list that scrolls.
    pub fn message(ui: &mut Ui, t: &dyn MenuTexts, server: &str, message: &str) -> Self {
        let side = px(ui, 650.0);
        let (frame, content) = MessageBox::build_custom(
            ui,
            server,
            &[t.game("OK")],
            [0.2, 0.2],
            [side, side.min(ui.screen().1 as i32)],
        );
        ui.recompute();
        let header = ui.children(content).first().copied();
        if let Some(h) = header {
            ui.set_text_options(h, Some("LargeFont"), true, None);
            ui.keep_words(h, 0.5);
            let high = ui.text_height(h).ceil() as i32;
            ui.set_abs_size(h, [ui.rect(h).w, high]);
        }
        let used = header.map_or(0, |h| ui.rect(h).h + 5);
        let r = ui.rect(content);
        let list = ui.list_box(
            Some(content),
            Layout::abs(r.w, (r.h - used).max(1)),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let text = ui.text(
            Some(ui.list_content(list)),
            Layout::rel(1.0, 0.0),
            message,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(text, None, true, None);
        let h = ui.text_height(text).ceil() as i32;
        ui.set_limits(text, [0, h], [i32::MAX, h]);
        ui.set_focusable(text, false);
        Self::Tell(frame)
    }

    /// Waits for the round to start.
    pub fn starting(ui: &mut Ui, t: &dyn MenuTexts) -> Self {
        let header = t.game("RoundStartingPleaseWait");
        // As wide as it gets.
        let widest = dots(&header, 2.0);
        let frame = MessageBox::build(ui, &widest, &t.game("RoundStarting"), &[], None);
        Self::Starting {
            frame,
            header,
            time: 0.0,
            limit: START_TIMEOUT,
        }
    }

    /// Waits for a campaign.
    pub fn campaign(ui: &mut Ui, t: &dyn MenuTexts) -> Self {
        let header = t.game("CampaignStartingPleaseWait");
        let widest = dots(&header, 2.0);
        let buttons = [t.game("Cancel")];
        let frame = MessageBox::build(ui, &widest, &t.game("CampaignStarting"), &buttons, None);
        Self::Starting {
            frame,
            header,
            time: 0.0,
            limit: CAMPAIGN_TIMEOUT,
        }
    }

    /// The window about a player. `rights` are those there are.
    pub fn player(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        c: &LobbyClient,
        may: LobbyPermissions,
        voting: bool,
        rights: &Arc<RightsView>,
    ) -> Self {
        let canvas = ui.canvas();
        let (w, h) = ui.screen();
        let blocker = ui.frame(
            Some(canvas),
            Layout::abs(w as i32, h as i32),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        let behind = ui.button(
            Some(blocker),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        let button_h = ui.style_height("GUIButton").unwrap_or(px(ui, 37.0)).max(1);
        let tick_h = ui.style_height("GUITickBox").unwrap_or(px(ui, 30.0)).max(1);
        let space = px(ui, 10.0);
        let can_ban = !c.me && may.ban && c.can_be_kicked;
        let rows = 1 + i32::from(can_ban);
        let line = px(ui, 45.0);
        // Volume and mute, for everybody but oneself.
        let words = px(ui, 25.0);
        let voice_h = if c.me {
            0
        } else {
            words + slider_height(ui) + space
        };
        let ui_rect = ui.ui_rect();
        let mut inner_h = line + space + voice_h + rows * (button_h + space);
        // As high as half the screen, if the rights are shown.
        let shows_rights = may.manage_permissions && !c.owner;
        let rights_h = if shows_rights {
            let free = ui_rect.h * 5 / 10 * 8 / 10 - inner_h - space;
            free.max(least_height(ui))
        } else {
            0
        };
        inner_h += rights_h + if shows_rights { space } else { 0 };
        let frame_w = (ui_rect.w * 28 / 100).max(550).min(ui_rect.w);
        let frame_h = (inner_h as f32 / 0.8) as i32;
        let frame = ui.frame(
            Some(blocker),
            Layout::abs(frame_w, frame_h.max(ui_rect.h * 15 / 100)).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let inner = ui.frame(
            Some(frame),
            Layout::rel(0.9, 0.8).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(inner, false);
        let r = ui.rect(inner);
        let name = ui.text(
            Some(inner),
            Layout::abs(r.w, line),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(name, Some("LargeFont"), false, None);
        ui.set_text_truncated(name, &c.name);
        let mute = (!c.me).then(|| {
            let id = ui.tick_box(
                Some(inner),
                Layout::abs(r.w * 3 / 10, tick_h)
                    .anchor(Anchor::TopRight)
                    .offset(0, line + (voice_h - space - tick_h) / 2),
                &t.game("Mute"),
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            ui.set_ticked(id, c.muted == Muted::Locally);
            id
        });
        let volume =
            (!c.me).then(|| Volume::build(ui, t, inner, [r.w * 6 / 10, line, words], c.volume));
        let rights = shows_rights.then(|| {
            let area = [r.w, line + space + voice_h, rights_h];
            RightsPanel::build(ui, t, inner, area, rights, c)
        });
        let third = r.w / 3;
        let button = |ui: &mut Ui, key: &str, x: i32, row: i32| {
            let b = ui.button(
                Some(inner),
                Layout::abs(third - space / 2, button_h)
                    .anchor(Anchor::BottomLeft)
                    .offset(x * third, row * (button_h + space)),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            b
        };
        let ban = can_ban.then(|| button(ui, "Ban", 0, 1));
        let kickable = !c.me && c.can_be_kicked;
        let vote = (kickable && voting).then(|| button(ui, "VoteToKick", 0, 0));
        let kick = (kickable && may.kick).then(|| button(ui, "Kick", 1, 0));
        let close = button(ui, "Close", 2, 0);
        Self::Player(PlayerWindow {
            canvas,
            behind,
            frame,
            client: c.id,
            mute,
            volume,
            rights,
            ban,
            vote,
            kick,
            close,
        })
    }

    /// Asks why a player is kicked or banned.
    pub fn reason(ui: &mut Ui, t: &dyn MenuTexts, client: u8, ban: bool) -> Self {
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);
        let header = t.game(if ban {
            "BanReasonPrompt"
        } else {
            "KickReasonPrompt"
        });
        let buttons = [t.game("OK"), t.game("Cancel")];
        let button_h = ui.style_height("GUIButton").unwrap_or(35) + 5;
        // Header, reason and, for a ban, three lines about its length.
        let lines = if ban { 5 } else { 2 };
        let h = ((lines * (line + 6) + 2 * button_h + 20) as f32 / 0.85) as i32;
        let (frame, content) =
            MessageBox::build_custom(ui, &header, &buttons, [0.25, 0.25], [400, h.max(260)]);
        ui.recompute();
        let w = ui.rect(content).w;
        let reason = ui.text_box(
            Some(content),
            Layout::abs(w, line),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(reason, Some(MAX_REASON_LEN));
        ui.focus_text_box(reason);
        let ban = ban.then(|| {
            let title = ui.text(
                Some(content),
                Layout::abs(w, line),
                &t.game("BanDuration"),
                Alignment::BOTTOM_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(title, Some("SubHeadingFont"), false, None);
            ui.set_text_padding(title, [0.0; 4]);
            let forever = ui.tick_box(
                Some(content),
                Layout::abs(w, line),
                &t.game("BanPermanent"),
                StyleRef::Default,
            );
            ui.set_auto_scale(forever, true, false);
            ui.set_ticked(forever, true);
            let row = ui.group(
                Some(content),
                Layout::abs(w, line),
                true,
                Anchor::CenterLeft,
            );
            let mut number = |most: u32, key: &str| {
                let n = Number::build(ui, row, w * 3 / 10, line, most);
                let word = ui.text(
                    Some(row),
                    Layout::abs(w / 5, line),
                    &t.game(key),
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_padding(word, [5.0, 0.0, 0.0, 0.0]);
                ui.set_auto_scale(word, true, false);
                n
            };
            let days = number(1000, "Days");
            let hours = number(24, "Hours");
            ui.set_visible(row, false);
            BanInputs {
                forever,
                row,
                days,
                hours,
            }
        });
        Self::Reason(ReasonPrompt {
            frame,
            client,
            reason,
            ban,
        })
    }

    /// Handles one event.
    pub fn event(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> Outcome {
        let events = std::slice::from_ref(event);
        match self {
            Self::Ask(frame, then) => match frame.clicked(events) {
                Some(0) => Outcome::Close(Some(then.clone().action())),
                Some(_) => Outcome::Close(None),
                None => Outcome::Open,
            },
            Self::Tell(frame) => match frame.clicked(events) {
                Some(_) => Outcome::Close(None),
                None => Outcome::Open,
            },
            Self::Starting { frame, .. } => match frame.clicked(events) {
                Some(_) => Outcome::Close(None),
                None => Outcome::Open,
            },
            Self::Respawn(frame, path) => match frame.clicked(events) {
                Some(1) => Outcome::Load {
                    path: std::mem::take(path),
                    backup: None,
                },
                Some(_) => Outcome::Close(None),
                None => Outcome::Open,
            },
            Self::Backups(frame, path) => match frame.update(ui, events) {
                Some(Some(index)) => Outcome::Load {
                    path: std::mem::take(path),
                    backup: Some(index),
                },
                Some(None) => Outcome::Close(None),
                None => Outcome::Open,
            },
            Self::Player(w) => w.event(ui, t, event),
            Self::Reason(p) => p.event(ui, event),
        }
    }

    /// Each update; true when the wait for the round is over.
    pub fn update(&mut self, ui: &mut Ui, dt: f32) -> bool {
        let Self::Starting {
            frame,
            header,
            time,
            limit,
        } = self
        else {
            return false;
        };
        *time += dt;
        frame.set_header(ui, &dots(header, *time));
        *time >= *limit
    }

    /// Each update with the player the box is about.
    pub fn show_client(&mut self, ui: &mut Ui, dt: f32, c: &LobbyClient) {
        if let Self::Player(PlayerWindow {
            rights: Some(rights),
            ..
        }) = self
        {
            rights.update(ui, dt, c);
        }
    }

    /// The player the box is about.
    pub fn client(&self) -> Option<u8> {
        match self {
            Self::Player(w) => Some(w.client),
            Self::Reason(p) => Some(p.client),
            _ => None,
        }
    }

    /// Removes the box.
    pub fn close(self, ui: &mut Ui) {
        match self {
            Self::Ask(frame, _)
            | Self::Tell(frame)
            | Self::Starting { frame, .. }
            | Self::Respawn(frame, _) => frame.close(ui),
            Self::Backups(frame, _) => frame.close(ui),
            Self::Player(w) => ui.remove(w.canvas),
            Self::Reason(p) => p.frame.close(ui),
        }
    }

    /// The buttons of the box, in order (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> Vec<NodeId> {
        match self {
            Self::Ask(f, _)
            | Self::Tell(f)
            | Self::Starting { frame: f, .. }
            | Self::Respawn(f, _) => f.buttons().to_vec(),
            Self::Backups(f, _) => f.buttons(),
            Self::Player(w) => [w.mute, w.ban, w.vote, w.kick, Some(w.close)]
                .into_iter()
                .flatten()
                .collect(),
            Self::Reason(p) => p.frame.buttons().to_vec(),
        }
    }

    /// The volume slider of a player's window (tests).
    #[cfg(test)]
    pub fn volume_slider(&self) -> Option<NodeId> {
        match self {
            Self::Player(w) => w.volume.as_ref().map(|v| v.slider),
            _ => None,
        }
    }

    /// The part of a player's window with their rights (tests).
    #[cfg(test)]
    pub fn rights(&self) -> Option<&RightsPanel> {
        match self {
            Self::Player(w) => w.rights.as_ref(),
            _ => None,
        }
    }

    /// The rows of the backups (tests).
    #[cfg(test)]
    pub fn rows(&self, ui: &Ui) -> Vec<NodeId> {
        match self {
            Self::Backups(f, _) => ui.children(ui.list_content(f.list())),
            _ => Vec::new(),
        }
    }

    /// "Permanent" and the two numbers of a ban (tests).
    #[cfg(test)]
    pub fn ban_parts(&self) -> Option<(NodeId, [&Number; 2])> {
        match self {
            Self::Reason(p) => p.ban.as_ref().map(|b| (b.forever, [&b.days, &b.hours])),
            _ => None,
        }
    }
}

impl PlayerWindow {
    fn event(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> Outcome {
        let client = self.client;
        let changed = self.rights.as_mut().and_then(|r| r.event(ui, event));
        if let Some(action) = changed {
            return Outcome::Act(action);
        }
        if let (UiEvent::Moved(id, to), Some(v)) = (event, &self.volume)
            && *id == v.slider
        {
            let volume = to * MAX_VOLUME;
            ui.set_text(v.number, &percent(t, volume));
            return Outcome::Act(LobbyAction::Volume { client, volume });
        }
        match *event {
            UiEvent::Toggled(id, muted) if Some(id) == self.mute => {
                Outcome::Act(LobbyAction::Mute { client, muted })
            }
            UiEvent::Clicked(id) if Some(id) == self.vote => {
                ui.set_enabled(id, false);
                Outcome::Act(LobbyAction::VoteKick(client))
            }
            UiEvent::Clicked(id) if Some(id) == self.kick => Outcome::Reason { client, ban: false },
            UiEvent::Clicked(id) if Some(id) == self.ban => Outcome::Reason { client, ban: true },
            UiEvent::Clicked(id) if id == self.close => Outcome::Close(None),
            UiEvent::Clicked(id) if id == self.behind && !ui.mouse_is_on(self.frame) => {
                Outcome::Close(None)
            }
            _ => Outcome::Open,
        }
    }
}

impl ReasonPrompt {
    fn event(&self, ui: &mut Ui, event: &UiEvent) -> Outcome {
        if let Some(ban) = &self.ban {
            if matches!(event, UiEvent::Toggled(id, _) if *id == ban.forever) {
                let forever = ui.ticked(ban.forever);
                ui.set_visible(ban.row, !forever);
                return Outcome::Open;
            }
            ban.days.event(ui, event);
            ban.hours.event(ui, event);
        }
        match self.frame.clicked(std::slice::from_ref(event)) {
            Some(0) => {}
            Some(_) => return Outcome::Close(None),
            None => return Outcome::Open,
        }
        let reason = ui.text_box_text(self.reason).trim().to_owned();
        let client = self.client;
        Outcome::Close(Some(match &self.ban {
            None => LobbyAction::Kick { client, reason },
            Some(ban) => LobbyAction::Ban {
                client,
                reason,
                duration: (!ui.ticked(ban.forever)).then(|| BanDuration {
                    days: ban.days.value(ui),
                    hours: ban.hours.value(ui),
                }),
            },
        }))
    }
}
