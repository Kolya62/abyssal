// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's chat and list of players.
//! Rules: `docs/specs/net-lobby-screen.md` §9.

use super::character::team_color;
use super::model::{
    ChatPrefix, LobbyAction, LobbyChatLine, LobbyClient, LobbyContent, LobbyData, LobbyVoice,
    Muted, Team,
};
use super::server_log::ServerLog;
use super::widgets::{gap, percent, px};
use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList};
use crate::hud::character::paint;
use crate::hud::crew::chat::{DEFAULT_COLOR, History};
use crate::hud::crew::voice;
use crate::hud::machines::frame::label_value;
use crate::input::Key;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Most lines kept before one is added.
const MAX_LINES: usize = 60;
/// Longest message (UTF-16 units).
const MAX_MESSAGE_LEN: usize = 200;
/// Pictures per second of the download mark.
const THROBBER_SPEED: f32 = 24.0;
/// The colour of team messages.
const TEAM_COLOR: Color = Color::rgba(86, 91, 205, 255);
/// The least level the loudspeaker shows when something is heard.
const HEARD_LEVEL: f32 = 0.18;

/// A line as the chat shows it.
fn line_text(t: &dyn MenuTexts, line: &LobbyChatLine) -> String {
    let mut out = String::new();
    if !line.time.is_empty() {
        out.push_str(&format!("[{}] ", line.time));
    }
    let prefix = match line.prefix {
        ChatPrefix::None => None,
        ChatPrefix::Private => Some("PrivateMessageTag"),
        ChatPrefix::Team => Some("PvP.ChatMode.Team.ChatPrefixTag"),
    };
    if let Some(key) = prefix {
        out.push_str(&t.game(key));
        out.push(' ');
    }
    if !line.sender.trim().is_empty() {
        out.push_str(&format!("{}: ", line.sender));
    }
    out.push_str(&line.text);
    out
}

#[derive(Debug)]
struct Player {
    id: u8,
    row: NodeId,
    sound: NodeId,
    muted: NodeId,
    /// Level of the loudspeaker, 0–1, and whether it may be shown at all.
    level: f32,
    audible: bool,
    ready: NodeId,
    /// Drawn by us: the download mark.
    throbber: NodeId,
    downloading: bool,
}

/// What the lobby has to open for a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PlayerClick {
    /// Nothing.
    None,
    /// The window about them.
    Window(u8),
    /// The context menu.
    Menu(u8),
}

/// Chat and players.
#[derive(Debug)]
pub(super) struct Social {
    /// "Chat" and "server log", for those who may read the log.
    tab_row: NodeId,
    tabs: [NodeId; 2],
    /// The chat with the players.
    talk: NodeId,
    log: ServerLog,
    log_shown: bool,
    chat: NodeId,
    lines: Vec<NodeId>,
    width: i32,
    last_line: Option<u64>,
    stripe: bool,
    players: NodeId,
    player_rows: Vec<Player>,
    players_width: i32,
    input_row: NodeId,
    mode: NodeId,
    team_chat: bool,
    input: NodeId,
    microphone: NodeId,
    history: History,
    time: f32,
}

impl Social {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let outer = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(outer, 0, 0.0, true);
        let least = px(ui, 24.0);
        let tab_row = ui.group(
            Some(outer),
            Layout::rel(1.0, 0.0625).limits([0, least], [i32::MAX; 2]),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(tab_row, 0, 0.02, true);
        let tabs = ["Chat", "ServerLog"].map(|key| {
            let id = ui.button(
                Some(tab_row),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_auto_scale(id, true, false);
            id
        });
        ui.set_selected(tabs[0], true);
        ui.set_visible(tab_row, false);
        ui.set_ignore_layout(tab_row, true);
        let pages = ui.frame(Some(outer), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(pages, false);
        ui.recompute();
        let log = ServerLog::build(ui, pages, t);
        let whole = ui.group(Some(pages), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(whole, 0, 0.0, true);
        gap(ui, whole, 1.0, 0.02);
        let row = ui.group(Some(whole), Layout::rel(1.0, 0.9), true, Anchor::TopLeft);
        ui.set_group(row, 0, 0.0, true);
        let chat = ui.list_box(Some(row), Layout::rel(0.6, 1.0), StyleRef::Default);
        ui.set_list_selectable(chat, false);
        let players = ui.list_box(Some(row), Layout::rel(0.4, 1.0), StyleRef::Default);
        ui.set_list_select_sound(players, true);
        gap(ui, whole, 1.0, 0.02);
        let input_row = ui.group(
            Some(whole),
            Layout::rel(1.0, 0.07),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(input_row, 0, 0.0, true);
        let modes = ["PvP.ChatMode.Team", "PvP.ChatMode.All"].map(|k| t.game(k));
        let mode = ui.drop_down(
            Some(input_row),
            Layout::rel(0.25, 1.0),
            &modes,
            Some(1),
            StyleRef::Default,
        );
        ui.set_drop_down_item_style(mode, 0, None, Some(TEAM_COLOR));
        ui.set_drop_down_item_style(mode, 1, None, Some(DEFAULT_COLOR));
        ui.set_visible(mode, false);
        ui.set_ignore_layout(mode, true);
        let input = ui.text_box(
            Some(input_row),
            Layout::rel(0.75, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(input, Some(MAX_MESSAGE_LEN));
        let microphone = ui.image(
            Some(input_row),
            Layout::rel(0.05, 1.0),
            StyleRef::Named("GUIMicrophoneUnavailable"),
        );
        ui.set_focusable(microphone, false);
        Self {
            tab_row,
            tabs,
            talk: whole,
            log,
            log_shown: false,
            chat,
            lines: Vec::new(),
            width: 0,
            last_line: None,
            stripe: false,
            players,
            player_rows: Vec::new(),
            players_width: 0,
            input_row,
            mode,
            team_chat: false,
            input,
            microphone,
            history: History::default(),
            time: 0.0,
        }
    }

    /// Gives the chat input the focus.
    pub fn focus(&self, ui: &mut Ui) {
        ui.focus_text_box(self.input);
    }

    /// What was typed and whether the box has the focus.
    pub fn typed(&self, ui: &Ui) -> (String, bool) {
        let focused = ui.keyboard_focus() == Some(self.input);
        (ui.text_box_text(self.input), focused)
    }

    /// Puts typed text back.
    pub fn restore(&self, ui: &mut Ui, text: &str) {
        ui.set_text_box_text(self.input, text);
    }

    /// The log for those who may read it; without the right the chat is all
    /// there is.
    fn sync_log(&mut self, ui: &mut Ui, d: &LobbyData) {
        if ui.is_visible(self.tab_row) != d.may.server_log {
            ui.set_visible(self.tab_row, d.may.server_log);
            ui.set_ignore_layout(self.tab_row, !d.may.server_log);
            if let Some(outer) = ui.node_parent(self.tab_row) {
                ui.relayout_group(outer);
            }
            ui.recompute();
            // Other widths, other lines.
            (self.width, self.players_width) = (0, 0);
        }
        if !d.may.server_log && self.log_shown {
            self.turn_to(ui, d, false);
        }
        // Hidden lines are not worth the work: they come with the tab.
        if self.log_shown {
            self.log.add(ui, &d.log);
        }
    }

    fn turn_to(&mut self, ui: &mut Ui, d: &LobbyData, log: bool) {
        self.log_shown = log;
        for (i, tab) in self.tabs.into_iter().enumerate() {
            ui.set_selected(tab, (i == 1) == log);
        }
        ui.set_visible(self.talk, !log);
        self.log.show(ui, log);
        if log {
            self.log.add(ui, &d.log);
            self.log.show(ui, true);
        }
    }

    fn add_lines(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData, silent: bool) {
        let last = self.last_line;
        let fresh: Vec<&LobbyChatLine> = d
            .chat
            .iter()
            .filter(|l| last.is_none_or(|last| l.id > last))
            .collect();
        let Some(newest) = fresh.last() else { return };
        self.last_line = Some(newest.id);
        ui.recompute();
        let (at, hidden) = ui.list_scroll(self.chat);
        let content = ui.list_content(self.chat);
        let mut dropped = 0;
        for line in &fresh {
            while self.lines.len() > MAX_LINES {
                let old = self.lines.remove(0);
                dropped += ui.rect(old).h;
                ui.remove(old);
            }
            let id = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                &line_text(t, line),
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), true, None);
            ui.set_text_color(id, line.color);
            let back = if self.stripe {
                Color::BLACK.mul_alpha(0.1)
            } else {
                Color::TRANSPARENT
            };
            ui.set_color(id, back);
            self.stripe = !self.stripe;
            ui.set_focusable(id, false);
            self.lines.push(id);
            if !silent && let Some(sound) = line.sound {
                ui.push_sound(sound);
            }
        }
        self.width = 0;
        self.fit_lines(ui);
        let (_, now) = ui.list_scroll(self.chat);
        if hidden <= 0 || at >= 0.999 {
            ui.set_list_scroll(self.chat, 1.0);
        } else if now > 0 {
            // The lines being read stay where they are.
            let top = (at * hidden as f32) - dropped as f32;
            ui.set_list_scroll(self.chat, top / now as f32);
        }
    }

    fn fit_lines(&mut self, ui: &mut Ui) {
        for _ in 0..3 {
            ui.recompute();
            let width = ui.rect(ui.list_content(self.chat)).w;
            if width == self.width {
                return;
            }
            self.width = width;
            for &id in &self.lines {
                let h = ui.text_height(id).ceil() as i32;
                ui.set_limits(id, [0, h], [i32::MAX, h]);
            }
        }
    }

    fn add_player(&self, ui: &mut Ui, t: &dyn MenuTexts, id: u8) -> Player {
        let content = ui.list_content(self.players);
        let min = px(ui, 30.0);
        let row = ui.text(
            Some(content),
            Layout::rel(1.0, 0.1).limits([0, min], [i32::MAX; 2]),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::None,
        );
        ui.set_text_options(row, Some("SmallFont"), false, None);
        let mut image = |style: &str, size: f32| {
            let id = ui.image(
                Some(row),
                Layout::rel(size, size)
                    .basis(ScaleBasis::BothHeight)
                    .anchor(Anchor::CenterRight),
                StyleRef::Named(style),
            );
            ui.set_focusable(id, false);
            id
        };
        let sound = image(voice::ICON, 0.8);
        let muted = image(voice::ICON_MUTED, 0.8);
        let ready = image("GUIReadyToStart", 0.6);
        ui.set_tooltip(ready, Some(t.game("ReadyToStartTickBox")));
        let throbber = ui.custom(
            Some(row),
            Layout::rel(1.0, 1.0)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::CenterRight),
        );
        ui.set_tooltip(throbber, Some(t.game("PlayerIsDownloadingFiles")));
        Player {
            id,
            row,
            sound,
            muted,
            level: 0.0,
            audible: true,
            ready,
            throbber,
            downloading: false,
        }
    }

    fn show_player(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        c: &LobbyClient,
        d: &LobbyData,
    ) {
        let pvp = d.is_pvp();
        let Some(p) = self.player_rows.iter_mut().find(|p| p.id == c.id) else {
            return;
        };
        let job = c.job.as_deref().and_then(|id| {
            let jobs = &content.jobs;
            jobs.iter().find(|j| j.identifier.eq_ignore_ascii_case(id))
        });
        let color = if pvp {
            team_color(c.team)
        } else {
            job.map_or(Color::WHITE, |j| j.color)
        };
        let [normal, hover, selected] = [0.4, 0.6, 0.8].map(|a| color.mul_alpha(a));
        ui.set_state_colors(p.row, [normal, hover, selected, selected, normal]);
        ui.set_text_color(p.row, color);

        let none = || t.game("none");
        let mut tip = vec![if pvp {
            let team = match c.team {
                Team::None => none(),
                Team::Team1 => t.game("teampreference.team1"),
                Team::Team2 => t.game("teampreference.team2"),
            };
            t.game("teampreference").replace("[team]", &team)
        } else {
            let name = job.map_or_else(none, |j| t.game(&format!("JobName.{}", j.identifier)));
            t.game("jobpreference").replace("[job]", &name)
        }];
        if c.spectating {
            tip.push(t.game("PlayingAsSpectator"));
        }
        if d.round_running && !c.in_game {
            tip.push(t.game("tabmenu.inlobby"));
        }
        let language = ui.resources().language.clone();
        if let Some(ping) = c.ping {
            let value = ping.to_string();
            tip.push(label_value(&t.game("ServerListPing"), &value, &language));
        }
        if let Some(karma) = c.karma {
            let value = percent(t, karma / 100.0);
            tip.push(label_value(&t.game("Karma"), &value, &language));
        }
        ui.set_tooltip(p.row, Some(tip.join("\n")));

        p.audible = c.muted == Muted::No;
        ui.set_visible(p.sound, p.audible && p.level > 0.0);
        ui.set_visible(p.muted, c.muted != Muted::No);
        ui.set_focusable(p.muted, c.muted != Muted::No);
        let key = if c.muted == Muted::Locally {
            "MutedLocally"
        } else {
            "MutedGlobally"
        };
        ui.set_tooltip(p.muted, Some(t.game(key)));
        ui.set_visible(p.ready, c.ready);
        ui.set_visible(p.throbber, c.downloading);
        ui.set_focusable(p.throbber, c.downloading);
        p.downloading = c.downloading;
        self.players_width = 0;
    }

    /// Icons from the right edge, the name in what is left.
    fn fit_players(&mut self, ui: &mut Ui, clients: &[LobbyClient]) {
        for _ in 0..3 {
            ui.recompute();
            let width = ui.rect(ui.list_content(self.players)).w;
            if width == self.players_width {
                return;
            }
            self.players_width = width;
            let edge = px(ui, 10.0) as f32;
            // A narrow list with every icon still shows a letter of the name.
            let (space, left) = if width < 130 { (2, 4.0) } else { (5, edge) };
            for p in &self.player_rows {
                let mut x = space;
                ui.set_offset(p.sound, [x, 0]);
                ui.set_offset(p.muted, [x, 0]);
                x += ui.rect(p.sound).w + space;
                if ui.is_visible(p.ready) {
                    ui.set_offset(p.ready, [x, 0]);
                    x += ui.rect(p.ready).w + space;
                }
                if p.downloading {
                    ui.set_offset(p.throbber, [x, 0]);
                    x += ui.rect(p.throbber).w + space;
                }
                ui.set_text_padding(p.row, [left, 0.0, x as f32, 0.0]);
                if let Some(c) = clients.iter().find(|c| c.id == p.id) {
                    ui.set_text_truncated(p.row, &c.name);
                }
            }
        }
    }

    pub fn sync(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        old: Option<&LobbyData>,
        d: &LobbyData,
    ) {
        self.add_lines(ui, t, d, old.is_none());
        self.sync_log(ui, d);

        // Players: rows come and go one by one, in the server's order.
        let gone: Vec<Player> = self
            .player_rows
            .extract_if(.., |p| d.clients.iter().all(|c| c.id != p.id))
            .collect();
        for p in gone {
            ui.remove(p.row);
        }
        let pvp = d.is_pvp();
        let same = |o: &&LobbyData| o.is_pvp() == pvp && o.round_running == d.round_running;
        for c in &d.clients {
            let known = self.player_rows.iter().any(|p| p.id == c.id);
            if !known {
                let row = self.add_player(ui, t, c.id);
                self.player_rows.push(row);
            }
            let before = old
                .filter(|o| known && same(o))
                .and_then(|o| o.clients.iter().find(|x| x.id == c.id));
            if before != Some(c) {
                self.show_player(ui, t, content, c, d);
            }
        }
        let place = |p: &Player| d.clients.iter().position(|c| c.id == p.id);
        if !self.player_rows.is_sorted_by_key(place) {
            self.player_rows.sort_by_key(place);
            let order = self.player_rows.iter().map(|p| p.row).collect();
            ui.set_children_order(ui.list_content(self.players), order);
        }
        self.fit_players(ui, &d.clients);

        let style = d.microphone.style();
        if old.is_none_or(|o| o.microphone != d.microphone) {
            let next = ui.image(
                Some(self.input_row),
                Layout::rel(0.05, 1.0),
                StyleRef::Named(style),
            );
            ui.set_focusable(next, false);
            ui.remove(self.microphone);
            self.microphone = next;
        }
        let teams = pvp && d.settings.pvp_players_choose && d.me.team != Team::None;
        if ui.is_visible(self.mode) != teams {
            ui.set_visible(self.mode, teams);
            ui.set_ignore_layout(self.mode, !teams);
            ui.relayout_group(self.input_row);
            if !teams {
                self.team_chat = false;
                ui.select_drop_down(self.mode, 1);
            }
        }
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> PlayerClick {
        if self.log_shown {
            self.log.event(ui, event);
        }
        match *event {
            UiEvent::Clicked(id) if self.tabs.contains(&id) => {
                self.turn_to(ui, d, id == self.tabs[1]);
            }
            UiEvent::Submitted(id) if id == self.input => {
                let text = ui.text_box_text(id);
                if !text.trim().is_empty() {
                    self.history.store(&text);
                    ui.set_text_box_text(id, "");
                    let team = self.team_chat;
                    out.push(LobbyAction::Chat { text, team });
                }
            }
            UiEvent::FocusLost(id) if id == self.input => self.history.reset(),
            UiEvent::Chosen(id, index) if id == self.mode => self.team_chat = index == 0,
            UiEvent::Chosen(id, index) if id == self.players => {
                let player = self.player_rows.get(index).map(|p| p.id);
                return player.map_or(PlayerClick::None, PlayerClick::Window);
            }
            UiEvent::SecondaryClicked(Some(_)) => {
                let on = self.player_rows.iter().find(|p| ui.mouse_is_on(p.row));
                let on = on.filter(|p| d.clients.iter().any(|c| c.id == p.id));
                return on.map_or(PlayerClick::None, |p| PlayerClick::Menu(p.id));
            }
            _ => {}
        }
        PlayerClick::None
    }

    /// Shows who speaks, and how loud (`net-voice.md` §7.2).
    pub fn voices(&mut self, ui: &mut Ui, dt: f32, voices: &[LobbyVoice]) {
        let icon = paint::style_sprite(ui, voice::ICON, State::None);
        for p in &mut self.player_rows {
            let now = voices.iter().find(|v| v.client == p.id);
            let now = now.copied().unwrap_or_default();
            p.level = (p.level - dt).max(now.amplitude).max(0.0);
            if now.speaks {
                p.level = p.level.max(HEARD_LEVEL);
            }
            let cell = voice::cell(p.level).filter(|_| p.audible);
            ui.set_visible(p.sound, cell.is_some());
            if let (Some((column, row)), Some(icon)) = (cell, &icon) {
                let mut sprite = icon.sprite.clone();
                if let Some([x, y, w, h]) = &mut sprite.source {
                    *x += column as i32 * *w;
                    *y += row as i32 * *h;
                }
                ui.set_image_sprite(p.sound, Some(sprite));
            }
        }
    }

    /// Whether the loudspeaker of a player is shown (tests).
    #[cfg(test)]
    pub fn speaks(&self, ui: &Ui, id: u8) -> bool {
        let row = self.player_rows.iter().find(|p| p.id == id);
        row.is_some_and(|p| ui.is_visible(p.sound))
    }

    /// No player is marked (their window closed).
    pub fn unmark(&self, ui: &mut Ui) {
        ui.select_list_item(self.players, usize::MAX);
    }

    pub fn update(&mut self, ui: &mut Ui, d: &LobbyData, dt: f32) {
        self.time = (self.time + dt) % 3600.0;
        if self.log_shown {
            self.log.update(ui);
        }
        self.fit_lines(ui);
        self.fit_players(ui, &d.clients);
        if ui.keyboard_focus() == Some(self.input) {
            let keys: Vec<bool> = ui
                .pressed_keys()
                .iter()
                .filter_map(|k| match k {
                    Key::Up => Some(true),
                    Key::Down => Some(false),
                    _ => None,
                })
                .collect();
            for up in keys {
                let current = ui.text_box_text(self.input);
                if let Some(text) = self.history.browse(&current, up) {
                    ui.set_text_box_text(self.input, &text);
                }
            }
        }
    }

    /// Draws a download mark.
    pub fn draw_custom(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList) {
        let mine = |p: &Player| p.throbber == id && p.downloading;
        if !self.player_rows.iter().any(mine) {
            return;
        }
        let Some((icon, columns, rows)) = paint::sheet_icon(ui, "GenericThrobber") else {
            return;
        };
        let (columns, rows) = (columns.max(1), rows.max(1));
        let n = (self.time * THROBBER_SPEED) as u32 % (columns * rows);
        let [x, y, w, h] = icon.source;
        let (w, h) = (w / columns as f32, h / rows as f32);
        let source = [
            x + (n % columns) as f32 * w,
            y + (n / columns) as f32 * h,
            w,
            h,
        ];
        list.quad(
            TextureKey::File(icon.texture),
            ui.rect(id).to_f32(),
            Some(source),
            Color::WHITE.to_f32(),
        );
    }

    /// Chat list and lines, input (tests).
    #[cfg(test)]
    pub fn chat(&self) -> (NodeId, &[NodeId], NodeId) {
        (self.chat, &self.lines, self.input)
    }

    /// Player list and rows with session ids (tests).
    #[cfg(test)]
    pub fn players(&self) -> (NodeId, Vec<(u8, NodeId)>) {
        let rows = self.player_rows.iter().map(|p| (p.id, p.row)).collect();
        (self.players, rows)
    }

    /// The tabs (tests).
    #[cfg(test)]
    pub fn log(&self) -> ([NodeId; 2], &ServerLog) {
        (self.tabs, &self.log)
    }

    /// The team chat dropdown (tests).
    #[cfg(test)]
    pub fn mode(&self) -> NodeId {
        self.mode
    }
}
