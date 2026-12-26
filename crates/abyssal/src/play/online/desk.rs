// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The screens around the rounds: the servers, the boxes while joining, the lobby, and the loading
//! screen while a round is built.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use abyssal_config::Settings;
use abyssal_l10n::TextStore;
use abyssal_l10n::fluent::Localizer;
use abyssal_net::campaign::setup::BackupList;
use abyssal_net::chat::{ChatMessageType, ServerChatMessage};
use abyssal_net::client_session::Phase;
use abyssal_net::structs::PeerDisconnect;
use abyssal_net::sub_list::SubList;
use abyssal_steam::account_from_text;
use abyssal_ui::screens::loading::LoadingScreen;
use abyssal_ui::screens::main_menu::{MainMenu, MenuTexts};
use abyssal_ui::screens::message_box::MessageBox;
use abyssal_ui::screens::net_lobby::{
    JobItemView, JobVariantView, LobbyAction, LobbyContent, LobbyJob, LobbyPerk, LobbyScreen,
    LobbyVoice,
};
use abyssal_ui::screens::net_warning::StartWarningBox;
use abyssal_ui::screens::server_list::{
    JoinAnswer, JoinBox, ServerAddress, ServerListAction, ServerListData, ServerListScreen,
};
use abyssal_ui::{Color, InputEvent, Key, NodeId, SpriteDef, Ui, UiDrawList, UiEvent, UiResources};
use crossbeam_channel::TryRecvError;

use super::link::{Link, LinkSetup, Target, TextLookup, resolve};
use super::lobby::{LobbyModel, choices, remember};
use super::mods::ServerMods;
use super::{NewContent, Start, server_settings_path, start_host, sub_list};
use crate::play::flow::{Screens, round_content};
use crate::play::render::Frame;
use crate::play::sound::SoundSystem;
use servers::Search;

mod admin;
mod console;
mod mods;
mod servers;
mod settings;
mod warning;

/// The most servers remembered as joined last.
const RECENT: usize = 20;

/// Why the screens are left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// To the main menu.
    Menu,
    /// The window closed.
    Closed,
    /// A round is ready.
    Round,
}

struct Texts {
    game: Arc<TextStore>,
    own: Localizer,
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.game_opt(key).unwrap_or_else(|| key.to_owned())
    }

    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.own.tr_args(key, args)
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        self.game.get(key).map(abyssal_l10n::unescape)
    }

    fn selected_variants(&self, key: &str) -> Vec<String> {
        if !self.game.has_in_selected(key) {
            return Vec::new();
        }
        let variants = self.game.variants(key);
        variants.into_iter().map(abyssal_l10n::unescape).collect()
    }
}

enum Face {
    Servers(Box<ServerListScreen>),
    /// Nothing but a box: joining or gone.
    Empty,
    Lobby(Box<LobbyScreen>),
}

/// A server on the way to it.
struct Looking {
    address: ServerAddress,
    /// Looks up the address; a player's account needs none.
    thread: Option<JoinHandle<Option<SocketAddr>>>,
}

/// The screens, and the link once there is one.
pub struct Desk {
    /// The connection.
    pub link: Option<Link>,
    model: LobbyModel,
    content: Arc<LobbyContent>,
    subs: SubList,
    texts: Arc<TextStore>,
    language: String,
    /// The language the player has chosen in the settings.
    chosen: Option<String>,
    /// Where the player wants to go, until its address is known.
    looking: Option<Looking>,
    /// The servers Steam finds.
    search: Search,
    server_name: String,
    joined: bool,
    /// The way to the server's mods.
    mods: ServerMods,
}

impl Desk {
    /// Goes where the player wants.
    pub fn new(screens: &Screens, start: Start) -> Result<Self, String> {
        let chosen = abyssal_l10n::fluent::effective_language(screens.settings.language.as_deref());
        let language = chosen.original.to_owned();
        let texts = Arc::new(screens.content.texts.store(&language));
        let mut desk = Self {
            link: None,
            model: LobbyModel::new(&screens.content.new_game.subs),
            content: Arc::new(lobby_content(&screens.content, &texts)),
            subs: sub_list(&screens.content),
            texts,
            chosen: screens.settings.language.clone(),
            language,
            looking: None,
            search: Search::default(),
            server_name: String::new(),
            joined: false,
            mods: ServerMods::default(),
        };
        let data = screens.content.install_root.join("Data");
        let own = server_settings_path(&screens.settings_path);
        let presets = abyssal_net::host::presets(Some(&own), Some(&data));
        desk.model.set_rights(super::admin::rights_view(&presets));
        match start {
            Start::List => {}
            Start::Join(address) => desk.look_up(address),
            Start::Host(launch) => {
                let content = round_content(&screens.content, &screens.settings);
                let host = start_host(screens, &launch, Arc::clone(&content), desk.subs.clone())?;
                desk.server_name.clone_from(&launch.name);
                let addr = host.addr();
                let server = Target::Address(addr);
                desk.connect(screens, server, Some((host, launch.owner_key)), content)?;
            }
        }
        Ok(desk)
    }

    fn texts(&self) -> Texts {
        Texts {
            game: Arc::clone(&self.texts),
            own: Localizer::new(self.chosen.as_deref()),
        }
    }

    fn look_up(&mut self, address: ServerAddress) {
        self.server_name = address.to_string();
        let thread = (!address.is_account()).then(|| {
            let (host, port) = (address.host.clone(), address.port);
            std::thread::spawn(move || resolve(&host, port))
        });
        self.looking = Some(Looking { address, thread });
    }

    fn connect(
        &mut self,
        screens: &Screens,
        server: Target,
        host: Option<(abyssal_net::host::Host, i32)>,
        content: Arc<abyssal_world::round::RoundContent>,
    ) -> Result<(), String> {
        let mut me = choices(&screens.settings.online);
        if me.character.head_tags.is_empty() {
            self.first_character(&mut me);
        }
        let (host, owner_key) = host.map_or((None, None), |(h, k)| (Some(h), Some(k)));
        self.joined = false;
        self.mods.stop();
        self.link = Some(
            Link::new(LinkSetup {
                server,
                steam: screens.steam.ready().cloned(),
                host,
                owner_key,
                content,
                subs: self.subs.clone(),
                me,
                language: self.language.to_lowercase(),
                texts: self.lookup(),
            })
            .map_err(|e| e.to_string())?,
        );
        Ok(())
    }

    /// The words of the server's messages.
    fn lookup(&self) -> TextLookup {
        let store = Arc::clone(&self.texts);
        Arc::new(move |key| store.get(key).map(abyssal_l10n::unescape))
    }

    /// Somebody who has never been online gets a random head and the first jobs.
    fn first_character(&self, me: &mut abyssal_net::client_session::MyChoices) {
        if let Some(art) = &self.content.art {
            let looks = art.random_appearance();
            super::lobby::take_appearance(&mut me.character, &looks);
        }
        if me.character.jobs.is_empty() {
            me.character.jobs = self
                .content
                .jobs
                .iter()
                .take(3)
                .map(|j| abyssal_net::round_messages::JobPreference {
                    job: j.identifier.clone(),
                    variant: 0,
                })
                .collect();
        }
    }

    /// Shows the screens until something else has to be shown.
    pub fn run(
        &mut self,
        screens: &mut Screens,
        loading: &mut LoadingScreen,
        closing: &AtomicBool,
        new_content: NewContent<'_>,
    ) -> anyhow::Result<Left> {
        let mut console = console::DeskConsole::new(screens, &self.language, &self.texts)?;
        let left = self.show(screens, loading, closing, new_content, &mut console);
        console.keep(screens);
        left
    }

    fn show(
        &mut self,
        screens: &mut Screens,
        loading: &mut LoadingScreen,
        closing: &AtomicBool,
        new_content: NewContent<'_>,
        console: &mut console::DeskConsole,
    ) -> anyhow::Result<Left> {
        if screens.sound.is_none() {
            let sounds = screens.content.sounds.clone();
            screens.sound = Some(SoundSystem::start(&mut screens.settings.audio, sounds));
        }
        if let Some(sound) = &mut screens.sound {
            sound.set_game_music(None);
        }
        let mut stage = Stage::new(self, screens)?;
        let mut was_loading = false;
        let (mut last, mut next) = (Instant::now(), Instant::now());
        let rate = screens.rate_hz.clone();
        loop {
            if closing.load(Ordering::Relaxed) {
                return Ok(Left::Closed);
            }
            loop {
                match screens.input.try_recv() {
                    Ok(InputEvent::Resized(w, h))
                        if (w, h) != stage.ui.screen() && w > 0 && h > 0 =>
                    {
                        screens.size = (w, h);
                        loading.resize(screens.size);
                        stage = Stage::new(self, screens)?;
                        console.event(&InputEvent::Resized(w, h));
                    }
                    Ok(InputEvent::Barrier) => break,
                    Ok(event) => {
                        if let Some(link) = &mut self.link {
                            link.voice.event(&event);
                        }
                        if !was_loading && console.event(&event) {
                            continue;
                        }
                        if let InputEvent::Focused(focused) = event
                            && let Some(sound) = &mut screens.sound
                        {
                            sound.set_focused(focused);
                        }
                        let escape = matches!(
                            &event,
                            InputEvent::Key {
                                key: Key::Escape,
                                pressed: true,
                                ..
                            }
                        );
                        if escape && !was_loading && stage.escape(self) {
                            return Ok(Left::Menu);
                        }
                        stage.ui.input(&event);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(Left::Closed),
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            self.follow_link(screens, &mut stage)?;
            self.follow_search(screens, &mut stage);
            self.follow_mods(screens, &mut stage, new_content)?;
            self.follow_rights(&mut stage);
            self.voices(screens, &mut stage, dt);
            let is_loading = self.link.as_ref().is_some_and(Link::loading) || self.mods.loading();
            if is_loading && !was_loading {
                crate::play::loading::open_for_round(screens, loading);
            }
            was_loading = is_loading;
            if self.link.as_ref().is_some_and(Link::round_ready) {
                self.model.reset_ready();
                return Ok(Left::Round);
            }
            let events = stage.ui.update(dt);
            if !is_loading && stage.act(self, screens, &events, dt)? {
                return Ok(Left::Menu);
            }
            let mut clicks = stage.ui.take_sounds();
            let typing = stage.ui.keyboard_focus().is_some();
            clicks.extend(console.frame(screens, self.link.as_mut(), dt, typing));
            if let Some(sound) = &mut screens.sound {
                for click in clicks {
                    sound.play_ui(click);
                }
                sound.update(dt);
            }
            let mut list = UiDrawList::new(screens.size);
            if is_loading {
                loading.clock.frame(f64::from(dt));
                loading.draw(&mut list, stage.ui.pointer().unwrap_or_default());
            } else {
                stage.draw(&mut list);
                console.draw(&mut list);
            }
            screens.frames.write(Frame {
                ui: list,
                world: None,
                loading: is_loading,
                videos: Vec::new(),
            });
            next += rate.tick();
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                None => next = now,
            }
        }
    }

    /// Lets the link work and shows what has become of it.
    fn follow_link(&mut self, screens: &mut Screens, stage: &mut Stage) -> anyhow::Result<()> {
        // With Steam the player can prove who they are, so it gets the time to start.
        let starting = screens.steam.starting();
        let known = |l: &mut Looking| l.thread.as_ref().is_none_or(JoinHandle::is_finished);
        if let Some(looking) = self.looking.take_if(|l| !starting && known(l)) {
            let Looking { address, thread } = looking;
            let found = match thread {
                Some(thread) => thread.join().ok().flatten().map(Target::Address),
                None => account_from_text(&address.host).map(Target::Player),
            };
            match found {
                Some(Target::Player(_)) if screens.steam.ready().is_none() => {
                    stage.servers(self, screens);
                    let text = "CannotJoinSteamServer.SteamNotInitialized";
                    let text = self.texts().game(text);
                    stage.message(self, "error", &text);
                }
                Some(server) => {
                    let content = round_content(&screens.content, &screens.settings);
                    if let Err(e) = self.connect(screens, server, None, content) {
                        anyhow::bail!(e);
                    }
                    note_recent(&mut screens.settings, &address);
                    save(screens);
                }
                None => stage.address_failed(self, screens, &address.to_string()),
            }
        }
        let Some(link) = &mut self.link else {
            return Ok(());
        };
        link.frame(None);
        link.tell_steam(&mut screens.steam);
        let heard = std::mem::take(&mut link.chat);
        self.model.hear(link, &heard, self.joined);
        let heard: Vec<&ServerChatMessage> = heard.iter().map(|h| &h.message).collect();
        let boxed = |m: &&ServerChatMessage| {
            matches!(
                m.kind,
                ChatMessageType::MessageBox | ChatMessageType::ServerMessageBox
            )
        };
        // Whatever the lobby waits for, the server has said why it does not come.
        let refused = heard
            .iter()
            .any(|m| boxed(m) || m.kind == ChatMessageType::Error);
        let boxed: Vec<String> = { heard.into_iter() }
            .filter(boxed)
            .map(|m| link.words(m))
            .collect();
        let backups = link.backups.take();
        if let Some(saves) = link.saves.take() {
            self.model.offer(&saves);
        }
        if let Some(why) = link.lost.take() {
            link.voice_off(screens.sound.as_mut());
            let reason = self.reason(&why);
            let was_joined = self.joined;
            self.link = None;
            self.mods.stop();
            stage.lost(self, was_joined, &reason);
            return Ok(());
        }
        let phase = link.session.phase().clone();
        let failed = link.failed.take();
        let waits = link.session.waits_for_mods();
        let lobby_known = !link.session.lobby().subs.is_empty() && !waits;
        if phase == Phase::Lobby && lobby_known && !self.joined {
            self.joined = true;
            remember(&mut screens.settings.online, link.session.choices());
            save(screens);
        }
        if phase == Phase::Lobby && lobby_known {
            link.fetch_subs();
        }
        let trouble = std::mem::take(&mut link.sub_trouble);
        if let Some(why) = failed {
            stage.message(self, "error", &why);
        }
        for why in trouble {
            stage.message(self, "DownloadSubLabel", &why);
        }
        if refused {
            stage.refused();
        }
        for text in boxed {
            stage.message(self, "", &text);
        }
        if let Some(backups) = backups {
            stage.backups(self, &backups);
        }
        if phase == Phase::Lobby && lobby_known {
            stage.lobby(self);
        } else if phase == Phase::Joining {
            stage.joining(self);
        }
        Ok(())
    }

    /// Shows the servers Steam finds while the list is open.
    fn follow_search(&mut self, screens: &Screens, stage: &mut Stage) {
        let Face::Servers(list) = &mut stage.face else {
            self.search.stop();
            return;
        };
        if self
            .search
            .follow(&screens.steam, &screens.content.net_packages)
        {
            let (t, data) = (self.texts(), self.server_data(screens));
            list.set_data(&mut stage.ui, &t, &data);
        }
    }

    fn server_data(&self, screens: &Screens) -> ServerListData {
        let t = self.texts();
        let own = |key: &str| t.own(key, &[]);
        let v = screens.content.game_version;
        ServerListData {
            version: [v.major, v.minor, v.build, v.revision],
            ..servers::server_data(&screens.settings, &self.search, &screens.steam, &own)
        }
    }

    /// Voice chat outside a round (`net-voice.md` §7.2).
    fn voices(&mut self, screens: &mut Screens, stage: &mut Stage, dt: f32) {
        let Some(link) = &mut self.link else {
            return;
        };
        let frame = super::voice::Frame {
            audio: &screens.settings.audio,
            controls: &screens.settings.controls,
            typing: stage.ui.keyboard_focus().is_some(),
            in_settings: false,
            radio_mode: true,
            dt,
            engine: screens.sound.as_ref().and_then(SoundSystem::engine),
        };
        let (now, allowed) = (link.now(), link.session.voice_allowed());
        let out = link.voice.frame(&frame, allowed, now, None);
        if let Some(sound) = &mut screens.sound {
            sound.set_voice_attenuation(out.others);
        }
        if let Face::Lobby(screen) = &mut stage.face {
            let voices: Vec<LobbyVoice> = out
                .signs
                .iter()
                .map(|s| LobbyVoice {
                    client: s.client,
                    amplitude: s.amplitude,
                    speaks: s.speaks,
                })
                .collect();
            screen.voices(&mut stage.ui, dt, &voices);
        }
        if out.no_microphone {
            let text = self.texts().game("VoipCaptureDeviceNotFound");
            stage.message(self, "error", &text);
        }
    }

    /// Why the server has ended the connection, in the player's language.
    fn reason(&self, why: &PeerDisconnect) -> String {
        let t = self.texts();
        let key = format!("DisconnectReason.{}", why.reason.name());
        let more =
            abyssal_l10n::server_message::server_message(&why.additional_information, &|k| {
                t.game_opt(k)
            });
        let words = t
            .game_opt(&key)
            .unwrap_or_else(|| format!("{} ({})", t.game("ConnectionLost"), why.reason.name()));
        if more.trim().is_empty() {
            words
        } else {
            format!("{words}\n{more}")
        }
    }
}

/// The interface, built for one window size.
struct Stage {
    ui: Ui,
    /// Only its background is drawn.
    menu: MainMenu,
    face: Face,
    joining: Option<JoinBox>,
    /// The wrong attempts the password box was made for.
    asked: Option<i32>,
    mods: mods::ModFace,
    /// What the player may do from now on.
    rights: Option<MessageBox>,
    settings: settings::SettingsFace,
    warning: Option<StartWarningBox>,
    boxes: Vec<MessageBox>,
}

impl Stage {
    fn new(desk: &Desk, screens: &Screens) -> anyhow::Result<Self> {
        let g = &screens.settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&screens.content.styles),
            fonts: Arc::clone(&screens.content.fonts),
            install_root: Arc::from(screens.content.install_root.as_path()),
            language: desk.language.clone(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let mut ui = Ui::new(resources, screens.size)?;
        if let Some(c) = crate::play::client::system_clipboard() {
            ui.set_clipboard(c);
        }
        // The mouse may rest: the cursor stays where it is.
        if let Some(e) = screens.input.pointer() {
            ui.input(&e);
        }
        let root = &screens.content.install_root;
        let menu = crate::play::client::backdrop(&mut ui, &desk.texts(), &screens.settings, root);
        let mut stage = Self {
            ui,
            menu,
            face: Face::Empty,
            joining: None,
            asked: None,
            mods: mods::ModFace::default(),
            rights: None,
            settings: settings::SettingsFace::default(),
            warning: None,
            boxes: Vec::new(),
        };
        if desk.link.is_none() && desk.looking.is_none() {
            stage.servers(desk, screens);
        }
        Ok(stage)
    }

    fn clear(&mut self) {
        if let Some(b) = self.joining.take() {
            b.close(&mut self.ui);
        }
        self.asked = None;
        std::mem::take(&mut self.mods).close(&mut self.ui);
        self.settings.close(&mut self.ui);
        self.close_warning();
        match std::mem::replace(&mut self.face, Face::Empty) {
            Face::Servers(s) => s.close(&mut self.ui),
            Face::Lobby(l) => l.close(&mut self.ui),
            Face::Empty => {}
        }
    }

    fn servers(&mut self, desk: &Desk, screens: &Screens) {
        self.clear();
        let data = desk.server_data(screens);
        let screen = ServerListScreen::build(&mut self.ui, &desk.texts(), &data);
        self.face = Face::Servers(Box::new(screen));
    }

    fn joining(&mut self, desk: &Desk) {
        let wrong = desk.link.as_ref().and_then(|l| l.password);
        if self.joining.is_some() && wrong == self.asked {
            return;
        }
        if !matches!(self.face, Face::Empty) {
            self.clear();
        }
        if let Some(b) = self.joining.take() {
            b.close(&mut self.ui);
        }
        self.asked = wrong;
        let t = desk.texts();
        self.joining = Some(match wrong {
            Some(n) => JoinBox::password(&mut self.ui, &t, u32::try_from(n).unwrap_or(0)),
            None => JoinBox::connecting(&mut self.ui, &t, &desk.server_name),
        });
    }

    fn lobby(&mut self, desk: &Desk) {
        let Some(link) = &desk.link else {
            return;
        };
        let t = desk.texts();
        let mut data = desk.model.data(link, &|k| t.game_opt(k));
        if let Face::Lobby(screen) = &mut self.face {
            data.starting_money = screen.starting_money();
            screen.set_data(&mut self.ui, &t, &data);
            return;
        }
        self.clear();
        let content = Arc::clone(&desk.content);
        let screen = LobbyScreen::build(&mut self.ui, &t, content, &data);
        self.face = Face::Lobby(Box::new(screen));
    }

    fn lost(&mut self, desk: &Desk, was_joined: bool, reason: &str) {
        self.clear();
        let t = desk.texts();
        self.joining = Some(JoinBox::lost(&mut self.ui, &t, was_joined, reason));
    }

    fn address_failed(&mut self, desk: &Desk, screens: &Screens, address: &str) {
        self.servers(desk, screens);
        if let Face::Servers(s) = &mut self.face {
            s.address_failed(&mut self.ui, &desk.texts(), address);
        }
    }

    /// The server has said no to something the lobby waits for.
    fn refused(&mut self) {
        if let Face::Lobby(screen) = &mut self.face {
            screen.stop_waiting(&mut self.ui);
        }
    }

    fn backups(&mut self, desk: &Desk, list: &BackupList) {
        if let Face::Lobby(screen) = &mut self.face {
            let backups = super::lobby::backups_view(list);
            screen.show_backups(&mut self.ui, &desk.texts(), &list.path, &backups);
        }
    }

    fn message(&mut self, desk: &Desk, header: &str, body: &str) {
        let t = desk.texts();
        let ok = [t.game("Ok")];
        let header = if header.is_empty() {
            String::new()
        } else {
            t.game(header)
        };
        self.boxes
            .push(MessageBox::build(&mut self.ui, &header, body, &ok, None));
    }

    /// Escape. Returns true if the player wants to go back to the main menu.
    fn escape(&mut self, desk: &mut Desk) -> bool {
        if let Some(b) = self.boxes.pop().or_else(|| self.rights.take()) {
            b.close(&mut self.ui);
            return false;
        }
        if self.joining.is_some() {
            return true;
        }
        if self.escape_settings(desk.link.as_mut()) {
            return false;
        }
        match &mut self.face {
            Face::Servers(s) => !s.escape(&mut self.ui),
            Face::Lobby(l) => {
                l.escape(&mut self.ui);
                false
            }
            Face::Empty => desk.link.is_none(),
        }
    }

    /// Carries out what the player has clicked. Returns true to go back to the main menu.
    fn act(
        &mut self,
        desk: &mut Desk,
        screens: &mut Screens,
        events: &[UiEvent],
        dt: f32,
    ) -> anyhow::Result<bool> {
        let t = desk.texts();
        if let Some(k) = self.boxes.iter().position(|b| b.clicked(events).is_some()) {
            self.boxes.remove(k).close(&mut self.ui);
        }
        self.act_rights(events);
        if let Some(b) = &mut self.joining {
            match b.update(&mut self.ui, events, dt, &t) {
                Some(JoinAnswer::Password(password)) => {
                    if let Some(link) = &mut desk.link {
                        link.password = None;
                        link.session.send_password(&password);
                    }
                }
                Some(JoinAnswer::Cancel | JoinAnswer::Read) => {
                    if let Some(link) = &mut desk.link {
                        link.voice_off(screens.sound.as_mut());
                        link.leave();
                    }
                    desk.link = None;
                    desk.looking = None;
                    return Ok(true);
                }
                None => {}
            }
        }
        if self.act_mods(desk, screens, events) {
            if let Some(link) = &mut desk.link {
                link.voice_off(screens.sound.as_mut());
                link.leave();
            }
            desk.link = None;
            desk.mods.stop();
            return Ok(true);
        }
        if let Some(link) = &mut desk.link {
            self.act_settings(link, &t, events);
        }
        self.follow_warning(desk, events);
        match &mut self.face {
            Face::Empty => {}
            Face::Servers(s) => {
                for action in s.update(&mut self.ui, events, dt, &t) {
                    match action {
                        ServerListAction::Back => return Ok(true),
                        ServerListAction::Refresh => desk.search.start(&screens.steam),
                        ServerListAction::Filters(_) => {}
                        ServerListAction::Join { address, name } => {
                            desk.look_up(address);
                            if !name.is_empty() {
                                desk.server_name = name;
                            }
                            self.joining(desk);
                            return Ok(false);
                        }
                        ServerListAction::Favorite { address, name, on } => {
                            let list = &mut screens.settings.online.favorites;
                            let address = address.to_string();
                            list.retain(|(a, _)| *a != address);
                            if on {
                                list.push((address, name));
                            }
                            save(screens);
                            let data = desk.server_data(screens);
                            s.set_data(&mut self.ui, &t, &data);
                        }
                        ServerListAction::PlayerName(name) => {
                            screens.settings.online.name = name;
                            save(screens);
                        }
                    }
                }
            }
            Face::Lobby(screen) => {
                let actions = screen.update(&mut self.ui, events, dt, &t);
                let Some(link) = &mut desk.link else {
                    return Ok(false);
                };
                let before = screens.settings.online.clone();
                let rest = desk.model.act(link, &mut screens.settings.online, actions);
                if before != screens.settings.online {
                    save(screens);
                }
                if rest.contains(&LobbyAction::OpenSettings) && !self.settings.is_open() {
                    self.open_settings(link, &t, screens);
                    return Ok(false);
                }
                for action in rest {
                    match action {
                        LobbyAction::Leave => {
                            link.voice_off(screens.sound.as_mut());
                            link.leave();
                            desk.link = None;
                            return Ok(true);
                        }
                        other => tracing::info!("the lobby cannot do that yet: {other:?}"),
                    }
                }
            }
        }
        Ok(false)
    }

    fn draw(&mut self, list: &mut UiDrawList) {
        let face = &self.face;
        if !matches!(face, Face::Lobby(_)) {
            self.menu.draw_background(&mut self.ui, list);
        }
        let mut part = |ui: &mut Ui, id: NodeId, list: &mut UiDrawList| {
            if let Face::Lobby(l) = face {
                l.draw_custom(ui, id, list);
            }
        };
        self.ui.draw_with(list, &mut part);
    }
}

/// A sprite of a content file as the interface draws it.
fn picture(sprite: &abyssal_content::prefabs::SpriteDef) -> SpriteDef {
    let whole = sprite.source[2] <= 0.0 || sprite.source[3] <= 0.0;
    SpriteDef {
        texture: sprite.texture.clone(),
        source: (!whole).then(|| sprite.source.map(|v| v as i32)),
        size: [1.0, 1.0],
        overrides: Vec::new(),
    }
}

fn save(screens: &Screens) {
    if let Err(e) = screens.settings.save(&screens.settings_path) {
        tracing::error!("{e}");
    }
}

fn note_recent(settings: &mut Settings, address: &ServerAddress) {
    let list = &mut settings.online.recent;
    let address = address.to_string();
    list.retain(|(a, _)| *a != address);
    list.insert(0, (address.clone(), address));
    list.truncate(RECENT);
}

/// The parts of the lobby that come from the content.
pub fn lobby_content(content: &crate::play::Content, texts: &TextStore) -> LobbyContent {
    let text = |key: &str| texts.get(key).map(abyssal_l10n::unescape);
    let icon = |id: &str| -> Option<SpriteDef> {
        let prefab = &content.prefabs.items[content.prefabs.item(id)?];
        let sprite = prefab
            .inventory_ui
            .icon
            .as_ref()
            .or(prefab.sprite.as_ref())?;
        Some(picture(sprite))
    };
    let item_name = |id: &str| {
        text(&format!("entityname.{}", id.to_lowercase())).unwrap_or_else(|| id.to_owned())
    };
    let jobs = content.crew.jobs.jobs.iter();
    LobbyContent {
        jobs: jobs
            .filter(|j| !j.hidden && j.max_number > 0)
            .map(|j| {
                let [r, g, b, a] = j.ui_color;
                LobbyJob {
                    identifier: j.identifier.clone(),
                    color: Color::rgba(r, g, b, a),
                    variants: j
                        .item_sets
                        .iter()
                        .map(|set| JobVariantView {
                            outfit: set
                                .items
                                .iter()
                                .find(|i| i.outfit)
                                .and_then(|i| icon(&i.identifier)),
                            items: set
                                .items
                                .iter()
                                .filter(|i| i.show_preview)
                                .map(|i| JobItemView {
                                    name: item_name(&i.identifier),
                                    icon: icon(&i.identifier),
                                    count: i.amount,
                                })
                                .collect(),
                        })
                        .collect(),
                    skills: j
                        .skills
                        .iter()
                        .map(|s| (s.identifier.clone(), s.level.map(|v| v as i32)))
                        .collect(),
                }
            })
            .collect(),
        art: content.new_game.art.clone(),
        inventory_atlas: Some(Arc::from(
            content
                .install_root
                .join("Content/UI/InventoryUIAtlas.png")
                .as_path(),
        )),
        difficulties: Vec::new(),
        biomes: content
            .map
            .level
            .biomes
            .iter()
            .map(|b| abyssal_ui::screens::net_lobby::Choice {
                identifier: b.identifier.clone(),
                name: text(&format!("biomename.{}", b.identifier.to_lowercase()))
                    .unwrap_or_else(|| b.identifier.clone()),
            })
            .collect(),
        perks: lobby_perks(content, &text),
        presets: Arc::clone(&content.new_game.presets),
        item_sets: content.new_game.item_sets.clone(),
        packages: content.packages.clone(),
        utc_offset: crate::play::client::utc_offset(),
    }
}

/// The disembark perks as the lobby lists them (`campaign-ui/06-disembark-perks.md` §2).
fn lobby_perks(
    content: &crate::play::Content,
    text: &dyn Fn(&str) -> Option<String>,
) -> Vec<LobbyPerk> {
    let mut perks: Vec<LobbyPerk> = { content.crew.perks.all.iter() }
        .map(|p| {
            let id = p.identifier.to_lowercase();
            let category = p.category.to_lowercase();
            let named = |key: String, other: &str| text(&key).unwrap_or_else(|| other.to_owned());
            LobbyPerk {
                identifier: p.identifier.clone(),
                number: p.numeric_id,
                name: named(format!("disembarkperk.{id}"), &p.identifier),
                description: named(format!("disembarkperkdescription.{id}"), ""),
                category_name: named(format!("perkcategory.{category}"), &p.category),
                category,
                cost: p.cost,
                prerequisite: p.prerequisite.clone(),
                exclusive: p.exclusive.clone(),
                needs_submarine: !p.effects.is_empty(),
            }
        })
        .collect();
    let place = |p: &LobbyPerk| {
        let known = { content.crew.perks.all.iter() }.find(|k| k.numeric_id == p.number);
        known.map_or(0, |k| k.sort_key)
    };
    perks.sort_by_cached_key(|p| (p.category.clone(), place(p), p.cost));
    perks
}
