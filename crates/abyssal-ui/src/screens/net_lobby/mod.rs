// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The network lobby: the server's banner, game modes, submarines, mission
//! types, settings, my character, chat, players and the bottom bar.
//!
//! The screen knows nothing of the network. The caller builds it from
//! [`LobbyContent`] and [`LobbyData`], calls [`LobbyScreen::set_data`]
//! whenever its session reports a change, and carries out the
//! [`LobbyAction`]s that [`LobbyScreen::update`] returns.
//! Rules: `docs/specs/net-lobby-screen.md`, part A.

pub(crate) mod banner;
mod bottom;
mod campaign;
#[cfg(test)]
mod campaign_tests;
mod character;
mod dialogs;
mod jobs;
mod kept;
mod missions;
mod model;
mod modes;
pub mod new_character;
mod perks;
#[cfg(test)]
mod perks_tests;
mod rights;
#[cfg(test)]
mod rights_tests;
pub(crate) mod server_log;
mod settings;
mod social;
mod subs;
#[cfg(test)]
pub(crate) mod tests;
pub(crate) mod widgets;

use std::path::Path;
use std::sync::Arc;

use abyssal_formats::save::{Backup, SaveRecord};

pub use model::{
    Appearance, BanDuration, BotSpawnMode, ChatPrefix, Choice, FileTransfer, JobChoice,
    JobItemView, JobVariantView, KeptCharacter, LobbyAction, LobbyChatLine, LobbyClient,
    LobbyContent, LobbyData, LobbyJob, LobbyMissionType, LobbyMode, LobbyPerk, LobbyPermissions,
    LobbySetting, LobbySettings, LobbySub, LobbyVoice, LogLine, MAX_PLAYERS, Microphone, Muted,
    MyCharacter, PerksView, RANDOM, RankView, RespawnMode, RightsView, ServerTags, ServerView,
    SubKey, SubStatus, Team,
};
pub use rights::rights_box;

use banner::Banner;
use bottom::{BarClick, Bottom};
use campaign::{CampaignClick, CampaignPanel};
use character::Character;
use dialogs::{Dialog, Outcome, Then};
use missions::Missions;
use modes::{ModeClick, Modes};
use rights::{rank_help, rank_name};
use settings::Settings;
use social::{PlayerClick, Social};
use subs::{SubClick, Subs};
use widgets::px;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::save_table::{BackupBox, fresh_box};
use crate::style::SpriteDef;
use crate::ui::{Layout, MenuOption, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// Spacing between the elements of the panels (§1).
const P: f32 = 0.005;

/// Entries of a player's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuEntry {
    Window,
    Rank,
    Mute(bool),
    Kick,
    VoteKick,
    Ban,
}

/// What the player had typed and opened: [`LobbyScreen::state`] before the
/// interface is built anew (another resolution or language),
/// [`LobbyScreen::restore`] afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LobbyState {
    chat: String,
    chat_focused: bool,
    character_tab: usize,
}

/// The screen.
#[derive(Debug)]
pub struct LobbyScreen {
    root: NodeId,
    background: NodeId,
    content: Arc<LobbyContent>,
    data: LobbyData,
    banner: Banner,
    modes: Modes,
    subs: Subs,
    missions: Missions,
    campaign: CampaignPanel,
    settings: Settings,
    character: Character,
    social: Social,
    bottom: Bottom,
    dialog: Option<Dialog>,
    menu: Option<(NodeId, u8, Vec<MenuEntry>)>,
    /// The start button begins a campaign.
    begins: bool,
}

/// The picture behind the panels.
fn background_sprite(path: Option<&Arc<Path>>) -> Option<SpriteDef> {
    path.map(|p| SpriteDef {
        texture: Some(Arc::clone(p)),
        source: None,
        size: [1.0, 1.0],
        overrides: Vec::new(),
    })
}

impl LobbyScreen {
    /// Builds the whole screen over everything built so far. The chat input
    /// has the focus.
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: Arc<LobbyContent>,
        data: &LobbyData,
    ) -> Self {
        let root = ui.canvas();
        let (w, h) = ui.screen();
        let full = Layout::abs(w as i32, h as i32);
        let back = ui.frame(Some(root), full, StyleRef::None);
        ui.set_color(back, Color::BLACK);
        let nothing = SpriteDef {
            texture: None,
            source: None,
            size: [1.0, 1.0],
            overrides: Vec::new(),
        };
        let background = ui.image_sprite(
            Some(back),
            Layout::rel(1.0, 1.0),
            nothing,
            ScaleMode::LargestExtent,
        );
        ui.set_focusable(background, false);

        let area = ui.group(
            Some(root),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(area, 0, P, true);
        let columns = ui.group(Some(area), Layout::rel(1.0, 1.0), true, Anchor::TopLeft);
        ui.set_group(columns, 0, P, true);
        // At least as high as its buttons and the framed tick boxes.
        let button = ui.style_height("GUIButton").unwrap_or(px(ui, 37.0));
        let tick = ui.style_height("GUITickBox").unwrap_or(px(ui, 30.0));
        let least = button.max((tick as f32 / 0.75) as i32);
        let bar = ui.group(
            Some(area),
            Layout::rel(1.0, 0.05).limits([0, least], [i32::MAX; 2]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(bar, 0, P, true);
        let main = ui.frame(Some(columns), Layout::rel(0.7, 1.0), StyleRef::Default);
        let side = ui.frame(Some(columns), Layout::rel(0.3, 1.0), StyleRef::Default);
        ui.recompute();

        let border = px(ui, 20.0);
        let r = ui.rect(main);
        let main = ui.group(
            Some(main),
            Layout::abs(r.w, r.h - border).anchor(Anchor::TopCenter),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(main, 0, 4.0 * P, true);
        let banner = Banner::build(ui, main, t);
        let mut row = || {
            let row = ui.group(
                Some(main),
                Layout::abs(r.w - 2 * border, r.h / 2),
                true,
                Anchor::TopLeft,
            );
            ui.set_group(row, 0, P, true);
            row
        };
        // Every column exists before one of them is filled: a group shares
        // its room among the children it has at a layout.
        let [top, low] = [row(), row()].map(|row| {
            [(); 3].map(|()| {
                let column = ui.frame(Some(row), Layout::rel(1.0, 1.0), StyleRef::None);
                ui.set_focusable(column, false);
                column
            })
        });
        ui.recompute();
        let modes = Modes::build(ui, top[0], t);
        let subs = Subs::build(ui, top[1], top[2], t);
        let missions = Missions::build(ui, low[0], t);
        let campaign = CampaignPanel::build(ui, low[0], t, &content);
        let settings = Settings::build(ui, low[1], low[2], t, &content);

        let r = ui.rect(side);
        let side = ui.group(
            Some(side),
            Layout::abs(r.w - 2 * border, r.h - 2 * border).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(side, 0, 4.0 * P, true);
        let [upper, lower] = [0.55, 0.45].map(|h| {
            let part = ui.frame(Some(side), Layout::rel(1.0, h), StyleRef::None);
            ui.set_focusable(part, false);
            part
        });
        ui.recompute();
        let character = Character::build(ui, upper, t);
        let social = Social::build(ui, lower, t);
        ui.recompute();
        let bottom = Bottom::build(ui, bar, t);
        ui.recompute();
        ui.recompute();

        let mut it = Self {
            root,
            background,
            content,
            data: data.clone(),
            banner,
            modes,
            subs,
            missions,
            campaign,
            settings,
            character,
            social,
            bottom,
            dialog: None,
            menu: None,
            begins: false,
        };
        it.sync(ui, t, None);
        it.social.focus(ui);
        it
    }

    /// Puts the present data into the controls; `old`: what they showed.
    fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, old: Option<&LobbyData>) {
        let d = &self.data;
        let content = &self.content;
        if old.is_none_or(|o| o.background != d.background) {
            let sprite = background_sprite(d.background.as_ref());
            ui.set_image_sprite(self.background, sprite);
        }
        self.banner.sync(ui, t, &d.server);
        self.modes.sync(ui, t, old, d);
        self.subs.sync(ui, t, old, d);
        self.missions.sync(ui, t, d);
        self.campaign.sync(ui, t, content, d);
        self.settings.sync(ui, t, content, old, d);
        self.character.sync(ui, t, content, old, d);
        self.social.sync(ui, t, content, old, d);
        self.begins = self.campaign.starts(d);
        self.bottom.sync(ui, old, d, self.begins);
        ui.recompute();
    }

    /// Shows new data. Only what differs from the data before is touched:
    /// focus, scroll positions, open lists and half-typed text stay.
    pub fn set_data(&mut self, ui: &mut Ui, t: &dyn MenuTexts, data: &LobbyData) {
        if *data == self.data {
            return;
        }
        let old = std::mem::replace(&mut self.data, data.clone());
        self.sync(ui, t, Some(&old));
        let round = data.round_running && !old.round_running;
        if round || data.campaign_running && !old.campaign_running {
            self.stop_waiting(ui);
        }
        // The player a box is about has left.
        let gone = |id: u8| data.clients.iter().all(|c| c.id != id);
        let about = self.dialog.as_ref().and_then(Dialog::client);
        if about.is_some_and(gone) {
            self.close_dialog(ui);
        }
        if self.menu.as_ref().is_some_and(|m| gone(m.1)) {
            ui.close_context_menu();
            self.menu = None;
        }
    }

    /// Shows who speaks; call in every frame.
    pub fn voices(&mut self, ui: &mut Ui, dt: f32, voices: &[LobbyVoice]) {
        self.social.voices(ui, dt, voices);
    }

    /// The data shown now.
    pub fn data(&self) -> &LobbyData {
        &self.data
    }

    /// The server will not start a round or not let the player join it:
    /// the buttons work again and the waiting box closes.
    pub fn stop_waiting(&mut self, ui: &mut Ui) {
        if matches!(self.dialog, Some(Dialog::Starting { .. })) {
            self.close_dialog(ui);
        }
        self.bottom.set_starting(ui, false);
        self.bottom.set_joining(ui, false);
    }

    /// The money of the campaign that is being set up, for
    /// [`LobbyData::starting_money`].
    pub fn starting_money(&self) -> i32 {
        self.campaign.starting_money()
    }

    /// Shows the backups [`LobbyAction::RequestBackups`] has asked for.
    pub fn show_backups(&mut self, ui: &mut Ui, t: &dyn MenuTexts, path: &str, backups: &[Backup]) {
        if self.data.setting_up() {
            let frame = BackupBox::open(ui, t, backups);
            self.open(ui, Dialog::Backups(frame, path.to_owned()));
        }
    }

    /// What was typed and opened, to show it again in a new interface.
    pub fn state(&self, ui: &Ui) -> LobbyState {
        let (chat, chat_focused) = self.social.typed(ui);
        LobbyState {
            chat,
            chat_focused,
            character_tab: self.character.tab(),
        }
    }

    /// Shows what [`LobbyScreen::state`] noted.
    pub fn restore(&mut self, ui: &mut Ui, state: &LobbyState) {
        self.social.restore(ui, &state.chat);
        self.character.restore_tab(ui, state.character_tab);
        if !state.chat_focused {
            ui.release_focus();
        }
    }

    /// Shows or hides the screen without its boxes.
    pub fn set_visible(&self, ui: &mut Ui, visible: bool) {
        ui.set_visible(self.root, visible);
    }

    /// A box lies over the lobby.
    pub fn has_dialog(&self) -> bool {
        self.dialog.is_some()
    }

    /// Escape: closes the box, window or list on top; false when nothing is
    /// open that can be closed (the caller may then open its pause menu).
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        match self.dialog {
            None => self.character.escape(ui),
            Some(Dialog::Starting { .. }) => false,
            Some(_) => {
                self.close_dialog(ui);
                true
            }
        }
    }

    /// Removes the screen.
    pub fn close(mut self, ui: &mut Ui) {
        self.close_dialog(ui);
        self.character.close(ui);
        if self.menu.take().is_some() {
            ui.close_context_menu();
        }
        ui.release_focus();
        ui.remove(self.root);
    }

    fn close_dialog(&mut self, ui: &mut Ui) {
        if let Some(d) = self.dialog.take() {
            if matches!(d, Dialog::Player(_) | Dialog::Reason(_)) {
                self.social.unmark(ui);
            }
            d.close(ui);
        }
    }

    fn open(&mut self, ui: &mut Ui, dialog: Dialog) {
        self.close_dialog(ui);
        self.dialog = Some(dialog);
    }

    /// Reports an action the player has confirmed. One that begins a campaign
    /// is waited for.
    fn confirmed(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        action: LobbyAction,
        out: &mut Vec<LobbyAction>,
    ) {
        let begins = matches!(
            action,
            LobbyAction::NewCampaign { .. } | LobbyAction::LoadCampaign { .. }
        );
        if begins {
            if self.character.back(ui) {
                out.push(LobbyAction::Afk(false));
            }
            let dialog = Dialog::campaign(ui, t);
            self.open(ui, dialog);
        }
        out.push(action);
    }

    /// Asks yes or no before an action.
    fn ask_first(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        header: &str,
        body: &str,
        action: LobbyAction,
    ) {
        let buttons = [t.game("Yes"), t.game("No")];
        let dialog = Dialog::ask(ui, &t.game(header), body, buttons, Then::Do(action));
        self.open(ui, dialog);
    }

    /// §5.1: begins a campaign with the chosen submarine.
    fn begin_campaign(&mut self, ui: &mut Ui, t: &dyn MenuTexts, out: &mut Vec<LobbyAction>) {
        let Some(action) = self.campaign.new_campaign(ui) else {
            return;
        };
        let d = &self.data;
        let Some(sub) = d.selected_sub.and_then(|i| d.subs.get(i)) else {
            return;
        };
        if sub.shuttle {
            let body = t.game("ShuttleWarning");
            self.ask_first(ui, t, "ShuttleSelected", &body, action);
        } else if !sub.missing_packages.is_empty() {
            let body = t.game("ContentPackageMismatchWarning").replace(
                "[requiredcontentpackages]",
                &sub.missing_packages.join(", "),
            );
            self.ask_first(ui, t, "ContentPackageMismatch", &body, action);
        } else {
            self.confirmed(ui, t, action, out);
        }
    }

    /// §5.1: loads a save if its respawn mode is the server's, or asks.
    fn load_campaign(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        save: &SaveRecord,
        out: &mut Vec<LobbyAction>,
    ) {
        let path = save.path.to_string_lossy().into_owned();
        let now = self.data.settings.respawn_mode.name();
        let then = &save.respawn_mode;
        if then.eq_ignore_ascii_case("None") || then.eq_ignore_ascii_case(now) {
            return self.load_checked(ui, t, path, None, out);
        }
        let mode = |m: &str| t.game(&format!("respawnmode.{m}"));
        let body = t
            .game("RespawnModeMismatch")
            .replace("[currentrespawnmode]", &mode(now))
            .replace("[savedrespawnmode]", &mode(then));
        let buttons = ["GoBack", "LoadAnyway"].map(|b| t.game(&format!("RespawnModeMismatch.{b}")));
        let frame = MessageBox::build(ui, &t.game("Warning"), &body, &buttons, None);
        self.open(ui, Dialog::Respawn(frame, path));
    }

    /// Loads a save unless packages want a new campaign, which it asks about.
    fn load_checked(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        path: String,
        backup: Option<u32>,
        out: &mut Vec<LobbyAction>,
    ) {
        let save = self.campaign.save(&path);
        let missing = save.map(|s| CampaignPanel::missing(&self.content, s));
        let name = save.map(|s| s.name.clone()).unwrap_or_default();
        let action = LobbyAction::LoadCampaign { path, backup };
        match missing.filter(|m| !m.is_empty()) {
            Some(missing) => {
                let frame = fresh_box(ui, t, &name, &missing);
                self.open(ui, Dialog::Ask(frame, Then::Do(action)));
            }
            None => self.confirmed(ui, t, action, out),
        }
    }

    fn client(&self, id: u8) -> Option<&LobbyClient> {
        self.data.clients.iter().find(|c| c.id == id)
    }

    fn open_player(&mut self, ui: &mut Ui, t: &dyn MenuTexts, id: u8) {
        let Some(c) = self.client(id) else { return };
        let voting = self.data.settings.allow_vote_kick;
        let rights = &self.data.rights;
        let dialog = Dialog::player(ui, t, c, self.data.may, voting, rights);
        self.open(ui, dialog);
    }

    /// §9: right click on a player.
    fn open_menu(&mut self, ui: &mut Ui, t: &dyn MenuTexts, id: u8) {
        let Some(c) = self.client(id) else { return };
        let may = self.data.may;
        let muted = c.muted == Muted::Locally;
        let kickable = !c.me && c.can_be_kicked;
        let kick = if may.kick {
            (MenuEntry::Kick, "Kick", kickable)
        } else {
            let on = kickable && self.data.settings.allow_vote_kick;
            (MenuEntry::VoteKick, "VoteToKick", on)
        };
        let entries = [
            (MenuEntry::Window, "ModerationMenu.ManagePlayer", true),
            (
                MenuEntry::Rank,
                "Rank",
                !c.me && !c.owner && may.manage_permissions,
            ),
            (
                MenuEntry::Mute(!muted),
                if muted { "Unmute" } else { "Mute" },
                !c.me,
            ),
            kick,
            (MenuEntry::Ban, "Ban", kickable && may.ban),
        ];
        let ranks = || {
            let ranks = self.data.rights.ranks.iter();
            let option = |r| MenuOption {
                tooltip: Some(rank_help(t, r)),
                ..MenuOption::new(rank_name(t, r))
            };
            ranks.map(option).collect()
        };
        let options = entries
            .iter()
            .map(|&(entry, key, enabled)| MenuOption {
                enabled,
                options: if entry == MenuEntry::Rank {
                    ranks()
                } else {
                    Vec::new()
                },
                ..MenuOption::new(t.game(key))
            })
            .collect();
        let name = c.name.clone();
        let menu = ui.open_context_menu(&name, options);
        self.menu = Some((menu, id, entries.map(|e| e.0).to_vec()));
    }

    fn menu_chosen(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        client: u8,
        entry: MenuEntry,
        out: &mut Vec<LobbyAction>,
    ) {
        match entry {
            // The menu beside it is chosen from.
            MenuEntry::Rank => {}
            MenuEntry::Window => self.open_player(ui, t, client),
            MenuEntry::Mute(muted) => out.push(LobbyAction::Mute { client, muted }),
            MenuEntry::VoteKick => out.push(LobbyAction::VoteKick(client)),
            MenuEntry::Kick | MenuEntry::Ban => {
                let dialog = Dialog::reason(ui, t, client, entry == MenuEntry::Ban);
                self.open(ui, dialog);
            }
        }
    }

    /// Asks whether to give a player the rank number `n`.
    fn ask_rank(&mut self, ui: &mut Ui, t: &dyn MenuTexts, client: u8, n: usize) {
        let rank = self.data.rights.ranks.get(n);
        let (Some(rank), Some(c)) = (rank, self.client(client)) else {
            return;
        };
        let key = if rank.flags == 0 {
            "clearrankprompt"
        } else {
            "giverankprompt"
        };
        let name = rank_name(t, rank);
        let body = { t.game(key) }
            .replace("[rank]", &name)
            .replace("[user]", &c.name);
        let action = LobbyAction::SetRights {
            client,
            flags: rank.flags,
            commands: rank.commands.clone(),
        };
        let buttons = [t.game("Yes"), t.game("Cancel")];
        let dialog = Dialog::ask(ui, "", &body, buttons, Then::Do(action));
        self.open(ui, dialog);
    }

    fn dialog_event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<LobbyAction>,
    ) {
        let Some(d) = &mut self.dialog else { return };
        match d.event(ui, t, event) {
            Outcome::Open => {}
            Outcome::Act(action) => out.push(action),
            Outcome::Close(action) => {
                self.close_dialog(ui);
                if let Some(action) = action {
                    self.confirmed(ui, t, action, out);
                }
            }
            Outcome::Load { path, backup } => {
                self.close_dialog(ui);
                self.load_checked(ui, t, path, backup, out);
            }
            Outcome::Reason { client, ban } => {
                let dialog = Dialog::reason(ui, t, client, ban);
                self.open(ui, dialog);
            }
        }
    }

    /// Handles this update's events ([`Ui::update`]) and returns what the
    /// player did.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        dt: f32,
        t: &dyn MenuTexts,
    ) -> Vec<LobbyAction> {
        let mut out = Vec::new();
        if let Some(dialog) = &mut self.dialog
            && let Some(id) = dialog.client()
            && let Some(c) = self.data.clients.iter().find(|c| c.id == id)
        {
            dialog.show_client(ui, dt, c);
        }
        for event in events {
            if let UiEvent::SubMenuChosen(menu, _, rank) = *event {
                if let Some((_, client, _)) = self.menu.take_if(|m| m.0 == menu) {
                    self.ask_rank(ui, t, client, rank);
                }
                continue;
            }
            if let UiEvent::MenuChosen(menu, index) = *event {
                if let Some((_, client, entries)) = self.menu.take_if(|m| m.0 == menu)
                    && let Some(entry) = entries.get(index)
                {
                    self.menu_chosen(ui, t, client, *entry, &mut out);
                }
                continue;
            }
            if self.dialog.is_some() {
                self.dialog_event(ui, t, event, &mut out);
                // Text boxes under the box still report that they lost the
                // focus to it.
                if !matches!(event, UiEvent::FocusLost(_)) {
                    continue;
                }
            }
            self.event(ui, t, event, &mut out);
        }
        let begins = self.campaign.starts(&self.data);
        self.campaign
            .update(ui, t, &self.content, &self.data, events, dt);
        if begins != self.begins {
            self.begins = begins;
            self.bottom.show_buttons(ui, &self.data, begins);
        }
        self.modes.update(ui);
        self.subs.update(ui, t, &self.data);
        self.settings.update(ui, &mut out);
        self.character.update(ui, t, &self.content, &mut out);
        self.social.update(ui, &self.data, dt);
        self.bottom.update(ui, t, dt);
        if self.dialog.as_mut().is_some_and(|d| d.update(ui, dt)) {
            self.stop_waiting(ui);
        }
        out
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<LobbyAction>,
    ) {
        let d = &self.data;
        let content = &self.content;
        if self.banner.event(ui, t, event, out) {
            if !d.server.message.trim().is_empty() {
                let dialog = Dialog::message(ui, t, &d.server.name, &d.server.message);
                self.open(ui, dialog);
            }
            return;
        }
        self.missions.event(ui, event, out);
        if let CampaignClick::Load(save) = self.campaign.event(ui, event, d, out) {
            return self.load_campaign(ui, t, &save, out);
        }
        self.settings.event(ui, t, content, event, d, out);
        if self.character.event(ui, t, content, event, d, out) && self.bottom.unready(ui) {
            out.push(LobbyAction::Ready(false));
        }
        if let ModeClick::LeaveCampaign(mode) = self.modes.event(ui, event, d, out) {
            let dialog = Dialog::ask(
                ui,
                "",
                &t.game("endcampaignverification"),
                [t.game("yes"), t.game("no")],
                Then::SelectMode(mode),
            );
            return self.open(ui, dialog);
        }
        match self.subs.event(ui, t, event, d, out) {
            SubClick::None => {}
            SubClick::NeedTeam => self.character.flash_teams(ui),
            SubClick::Warn(key) => {
                let dialog = Dialog::tell(ui, t, &t.game("warning"), &t.game(key));
                return self.open(ui, dialog);
            }
            SubClick::Packages {
                sub,
                enemy,
                missing,
            } => {
                let body = t
                    .game("ContentPackageMismatchWarning")
                    .replace("[requiredcontentpackages]", &missing.join(", "));
                let dialog = Dialog::ask(
                    ui,
                    &t.game("ContentPackageMismatch"),
                    &body,
                    [t.game("Yes"), t.game("No")],
                    Then::SelectSub { sub, enemy },
                );
                return self.open(ui, dialog);
            }
        }
        match self.social.event(ui, event, d, out) {
            PlayerClick::None => {}
            PlayerClick::Window(id) => return self.open_player(ui, t, id),
            PlayerClick::Menu(id) => return self.open_menu(ui, t, id),
        }
        match self.bottom.event(event, out) {
            BarClick::None => {}
            BarClick::Leave => {
                let dialog = Dialog::ask(
                    ui,
                    "",
                    &t.game("PauseMenuQuitVerification"),
                    [t.game("Yes"), t.game("Cancel")],
                    Then::Leave,
                );
                self.open(ui, dialog);
            }
            BarClick::EndRound => {
                let dialog = Dialog::ask(
                    ui,
                    "",
                    &t.game("EndRoundSubNotAtLevelEnd"),
                    [t.game("Yes"), t.game("No")],
                    Then::EndRound,
                );
                self.open(ui, dialog);
            }
            BarClick::Start if self.campaign.starts(&self.data) => {
                self.begin_campaign(ui, t, out);
            }
            BarClick::Start => {
                if self.character.back(ui) {
                    out.push(LobbyAction::Afk(false));
                }
                out.push(LobbyAction::StartRound);
                let dialog = Dialog::starting(ui, t);
                self.open(ui, dialog);
                self.bottom.set_starting(ui, true);
            }
            BarClick::Join => {
                if self.character.back(ui) {
                    out.push(LobbyAction::Afk(false));
                }
                out.push(LobbyAction::JoinRound);
                self.bottom.set_joining(ui, true);
            }
        }
    }

    /// Draws the screen's own components (portraits, colour swatches,
    /// download marks); pass it to [`Ui::draw_with`].
    pub fn draw_custom(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList) {
        self.character.draw_custom(ui, id, list);
        self.social.draw_custom(ui, id, list);
    }

    /// The button that gives up the character of the campaign (tests).
    #[must_use]
    pub fn give_up_button(&self) -> Option<NodeId> {
        self.character.kept()?.parts().0
    }

    /// The *yes* of the question it asks (tests).
    #[must_use]
    pub fn give_up_answer(&self) -> Option<NodeId> {
        self.character.kept()?.parts().1?.buttons().first().copied()
    }

    /// Texts that are cut off, stick out or run into a neighbour, as of the
    /// last update (`AGENTS.md` §5); the layout tests expect none.
    pub fn layout_problems(&self, ui: &Ui) -> Vec<String> {
        ui.text_problems()
    }
}
