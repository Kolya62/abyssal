// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's side of a multiplayer session: who is there, the lobby, starting and ending
//! rounds.
//!
//! Rules: ADR 0033, `docs/specs/net-lobby.md`, `docs/specs/net-round-start.md`.
//!
//! Like [`ClientSession`](crate::client_session::ClientSession) it neither builds rounds nor steps
//! the simulation: its owner does what the [`HostEvent`]s ask for.

mod voice;

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;

use abyssal_content::jobs::Team;
use abyssal_content::missions::MissionPrefab;
use abyssal_content::missions::prefab::RespawnMode;
use abyssal_sim::sim::crew::{ChatEvent, ChatKind, ChatSender, MemberState};
use abyssal_sim::sim::events::news::Audience;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::SessionSignal;
use abyssal_world::missions::served::allows_respawning;
use abyssal_world::round::mission_mode::{ALL_TYPES, draw_mission, has_missions, selectable_types};
use abyssal_world::round::{BuiltRound, RoundContent};

use crate::GAME_MODES;
use crate::bans::{BanList, today};
use crate::bitstream::{BitReader, BitWriter};
use crate::chat::{
    ChatMessageType, ChatMode, ClientChatMessage, PlayerConnectionChangeType, ServerChatMessage,
};
use crate::chat_filter::{ChatFilter, ORDERS};
use crate::client_error::ClientError;
use crate::client_list::{ClientListEntry, ClientListSegment};
use crate::client_session::{
    BuiltChecks, MAX_CHAT_PER_UPDATE, MTU, ServerCommand, SubRole, permission,
};
use crate::codec::read_wire;
use crate::duel::{LobbyRules, TEAMS, numbers};
use crate::endpoint::{Endpoint, Identity};
use crate::error::{NetError, NetResult};
use crate::event_messages::{EventMessage, read_answer};
use crate::event_queue::EventSegment;
use crate::files::{FileKind, FileMessage, FileRequest, FileSender};
use crate::finalize_tail::ActiveOrder;
use crate::headers::{
    ClientNetSegment, ClientPacketHeader, DeliveryMethod, DisconnectReason, ServerNetSegment,
    ServerPacketHeader,
};
use crate::ids::{is_newer, is_valid_ack};
use crate::lobby::{
    ClientLobbySyncIds, InitialLobbyUpdate, LobbyPermissions, ServerLobbyState, ServerLobbySyncIds,
};
use crate::orders::NetOrder;
use crate::relay::flood::Limit;
use crate::replication::{ClientIngameSyncIds, ServerIngameSyncIds};
use crate::respawn::RespawnRules;
use crate::rights::Rights;
use crate::round_messages::{
    CharacterInfoUpdate, EndGame, NetCharacterInfo, QueryStartGame, RoundFinalize, RoundSettings,
    RoundSource, SingleRound, StartGame, StartGameResponse, SubRef, TraitorResults,
};
use crate::segment_table::{SegmentTableWriter, read_segment_table};
use crate::server_campaign::ClientCopy;
use crate::server_campaign::prepare::Preparation;
use crate::server_crew::Player;
use crate::server_log::{LogKind, plain};
use crate::server_peer::{ServerConfig, ServerEvent, ServerPeer};
use crate::server_round::{NewCrew, Relief, ServerRound};
use crate::server_settings::{
    Extras, FullSettings, ServerSettings, Setting, SettingsChange, SettingsUpdate, Value,
};
use crate::structs::PeerDisconnect;
use crate::sub_list::SubList;
use crate::traitors::Traitors;
use crate::transport::Datagram;
use crate::update::{ClientUpdate, ServerUpdate, read_client_update, write_server_update};
use crate::vote::{ClientVote, VoteStatus};
use campaign::CampaignDesk;
use campaign_news::NewsDesk;
use campaign_round::Leave;
pub use campaign_round::SaveJob;
use door::Gone;
use karma::Court;
use mods::ModDesk;
use ready_check::ReadyCheck;
use rights::Office;
use rulebook::Rulebook;
use scripts::ScriptDesk;
use teams::Teams;

mod campaign;
mod campaign_death;
mod campaign_money;
mod campaign_news;
mod campaign_people;
mod campaign_requests;
mod campaign_round;
mod campaign_votes;
mod clinic;
mod console;
mod door;
mod honours;
mod karma;
mod listing;
mod mods;
mod perks;
mod ready_check;
mod rights;
mod rulebook;
mod scripts;
mod teams;
mod traitors;
mod warning;

/// Seconds the clients have to say whether they are ready.
const QUERY_TIME: f64 = 5.0;
/// Seconds they have beyond that to finish their downloads.
const DOWNLOAD_TIME: f64 = 20.0;
/// Seconds between two pings.
const PING_INTERVAL: f64 = 1.0;
/// The most characters of a name.
const MAX_NAME: usize = 32;
/// Seconds of grace until a round ends: at the destination, with nobody left, with somebody who
/// might still be saved.
const END_DELAYS: [f64; 3] = [5.0, 5.0, 120.0];
/// The characters a level seed is made of.
const SEED_LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
/// The message at the end of a round.
const ROUND_ENDED: &str = "RoundSummaryRoundHasEnded~";

/// What the owner of the session must know or do.
#[derive(Debug, Clone, PartialEq)]
pub enum HostEvent {
    /// Something worth a line in the server's log.
    Log(String),
    /// Build this round ([`ServerSession::round_job`]) and call [`ServerSession::round_built`].
    BuildRound(Box<StartGame>),
    /// The round runs.
    RoundStarted,
    /// The round is over.
    RoundEnded,
    /// The settings have changed and are worth saving.
    SettingsChanged,
    /// The bans ([`ServerSession::bans`]) have changed and are worth saving.
    BansChanged,
    /// Somebody's rights ([`ServerSession::rights`]) have changed and are worth saving.
    RightsChanged,
    /// Make this campaign ready ([`Preparation::run`]) and call
    /// [`ServerSession::campaign_ready`].
    PrepareCampaign(Box<Preparation>),
    /// Write the campaign's save and call [`ServerSession::campaign_saved`].
    SaveCampaign(SaveJob),
}

#[derive(Debug, Clone, Default)]
struct Votes {
    sub: Option<usize>,
    mode: Option<String>,
    end_round: bool,
    start_round: bool,
    kick: Vec<u8>,
    /// Who is accused of being the traitor.
    traitor: Option<u8>,
}

/// One client.
#[derive(Debug, Clone)]
struct Client {
    who: Identity,
    id: u8,
    owner: bool,
    name: String,
    name_id: u16,
    joined: f64,
    rights: Rights,
    preferred_job: String,
    preferred_team: u8,
    /// The team it plays in, once that is known.
    team: Team,
    character: Option<NetCharacterInfo>,
    spectate: bool,
    /// Its answer to the question after death: to wait for the next round, or not.
    waits: Option<bool>,
    afk: bool,
    ready: bool,
    in_game: bool,
    ping: u16,
    votes: Votes,
    /// Its voice is not passed on.
    muted: bool,
    // What the client has.
    lobby_id: u16,
    initial_sent: bool,
    list_id: u16,
    chat: VecDeque<ServerChatMessage>,
    chat_id: u16,
    chat_received: u16,
    chat_taken: u16,
    /// What it has of the campaign.
    copy: ClientCopy,
    /// It has been shown the server's saves.
    saves_shown: bool,
    /// Against floods of chat.
    filter: ChatFilter,
    /// Its mods run scripts: it has said so.
    runs_scripts: bool,
    /// The achievements they have been told of.
    honours: Vec<&'static str>,
}

impl Client {
    fn may(&self, what: u32) -> bool {
        self.rights.may(what)
    }

    /// As the original writes a client in its messages.
    fn log_name(&self) -> String {
        format!("‖metadata:{}‖{}‖end‖", self.id, self.name)
    }

    fn player(&self, karma: f32) -> Player {
        Player {
            name: self.name.clone(),
            team: self.team,
            character: self.character.clone(),
            karma,
            kept: None,
            waits: false,
            aboard: false,
        }
    }
}

#[derive(Debug)]
enum Phase {
    Lobby,
    /// The clients are asked whether they are ready.
    Asking {
        until: f64,
        start: Box<StartGame>,
    },
    Building(Box<StartGame>),
    Round(Box<Running>),
}

#[derive(Debug)]
struct Running {
    start: StartGame,
    finalize: RoundFinalize,
    round: ServerRound,
    /// Since when the conditions for the end have held.
    ending: Option<(f64, f64)>,
}

impl Running {
    /// What a client that builds the round now has to know.
    fn finalize(&self, sim: Option<&Simulation>) -> RoundFinalize {
        let orders = sim.map(ActiveOrder::all_of).unwrap_or_default();
        let campaign = matches!(self.start.source, RoundSource::Campaign(_));
        RoundFinalize {
            tail: self
                .round
                .missions
                .tail(self.round.content(), &orders, !campaign),
            ..self.finalize.clone()
        }
    }
}

/// A session of a server.
#[derive(Debug)]
pub struct ServerSession<S: Datagram> {
    peer: ServerPeer<S>,
    settings: ServerSettings,
    subs: SubList,
    packages: Vec<String>,
    /// How many kinds of monsters there are.
    monsters: usize,
    rules: Rulebook,
    sub: SubRef,
    shuttle: SubRef,
    /// The second team's own submarine.
    enemy: Option<SubRef>,
    teams: Teams,
    seed: String,
    clients: Vec<Client>,
    lobby_id: u16,
    list_id: u16,
    phase: Phase,
    events: VecDeque<HostEvent>,
    next_update: f64,
    next_ping: f64,
    ping_data: Vec<u8>,
    ping_at: f64,
    restart_at: Option<f64>,
    /// A round that begins unless somebody stops it.
    warned: Option<warning::Warned>,
    files: FileSender,
    mods: ModDesk,
    office: Office,
    gone: Vec<Gone>,
    /// How many transfers the clients know of.
    files_shown: usize,
    voice: crate::voice::relay::Relay,
    rng: fastrand::Rng,
    now: f64,
    desk: CampaignDesk,
    /// Where missions are drawn from.
    content: Option<Arc<RoundContent>>,
    /// The round ends with the next tick: its missions have to be ended first.
    ending: bool,
    court: Court,
    traitors: Traitors,
    /// How the traitor's task of the last round ended.
    results: Option<TraitorResults>,
    ready_check: Option<ReadyCheck>,
    map_news: NewsDesk,
    /// The messages of scripts, if the server's mods run any.
    scripts: Option<ScriptDesk>,
    /// Somebody has cheated: there are no achievements until the server ends.
    cheats: bool,
}

impl<S: Datagram> ServerSession<S> {
    /// A session that listens on `socket`. `subs` are this machine's submarines, `packages` the
    /// names of the enabled content packages, `monsters` the number of species.
    #[must_use]
    pub fn new(
        socket: S,
        mut cfg: ServerConfig,
        settings: ServerSettings,
        subs: SubList,
        packages: Vec<String>,
        monsters: usize,
    ) -> Self {
        cfg.max_players = usize::from(settings.max_players());
        cfg.server_name = settings.text(Setting::ServerName).to_owned();
        cfg.password = Some(settings.password.clone()).filter(|p| !p.is_empty());
        cfg.password_attempts = password_attempts(&settings);
        cfg.limit = flood_limit(&settings);
        let mut session = Self {
            court: Court::new(&settings),
            traitors: Traitors::default(),
            results: None,
            ready_check: None,
            map_news: NewsDesk::default(),
            scripts: None,
            cheats: false,
            peer: ServerPeer::new(socket, cfg),
            sub: SubRef::default(),
            shuttle: SubRef::default(),
            enemy: None,
            teams: Teams::default(),
            settings,
            subs,
            packages,
            monsters,
            seed: String::new(),
            clients: Vec::new(),
            lobby_id: 1,
            list_id: 1,
            phase: Phase::Lobby,
            events: VecDeque::new(),
            next_update: 0.0,
            next_ping: 0.0,
            ping_data: Vec::new(),
            ping_at: 0.0,
            restart_at: None,
            warned: None,
            files: FileSender::default(),
            mods: ModDesk::default(),
            office: Office::default(),
            rules: Rulebook::default(),
            gone: Vec::new(),
            files_shown: 0,
            voice: crate::voice::relay::Relay::default(),
            rng: fastrand::Rng::new(),
            now: 0.0,
            desk: CampaignDesk::default(),
            content: None,
            ending: false,
        };
        session.choose_subs();
        session.new_seed();
        session
    }

    /// Gives the session the content: without it there is no mission mode.
    pub fn set_content(&mut self, content: Arc<RoundContent>) {
        self.content = Some(content);
        self.choose_free_perks();
    }

    fn choose_subs(&mut self) {
        let pick = |name: &str, shuttle: bool| {
            let offered = || self.subs.offered().filter(|s| s.info.shuttle == shuttle);
            offered()
                .find(|s| s.info.name.eq_ignore_ascii_case(name))
                .or_else(|| offered().next())
                .map(crate::sub_list::ListedSub::reference)
                .unwrap_or_default()
        };
        let sub = pick(self.settings.text(Setting::SelectedSubmarine), false);
        let shuttle = pick(self.settings.text(Setting::SelectedShuttle), true);
        (self.sub, self.shuttle) = (sub, shuttle);
    }

    fn new_seed(&mut self) {
        self.seed = (0..8)
            .map(|_| char::from(SEED_LETTERS[self.rng.usize(..SEED_LETTERS.len())]))
            .collect();
    }

    /// The next thing the owner must know.
    pub fn poll_event(&mut self) -> Option<HostEvent> {
        self.events.pop_front()
    }

    /// The settings.
    #[must_use]
    pub fn settings(&self) -> &ServerSettings {
        &self.settings
    }

    /// The names of the clients.
    pub fn client_names(&self) -> impl Iterator<Item = &str> {
        self.clients.iter().map(|c| c.name.as_str())
    }

    /// The running round.
    #[must_use]
    pub fn round(&self) -> Option<&ServerRound> {
        match &self.phase {
            Phase::Round(r) => Some(&r.round),
            _ => None,
        }
    }

    /// Lets Steam check who the clients are and, with `relay`, clients join over it.
    pub fn use_steam(&mut self, steam: abyssal_steam::Steam, relay: bool) {
        self.peer.use_steam(steam, relay);
    }

    /// The address the server listens on.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.peer.local_addr()
    }

    /// The owner has built the round it was asked for.
    pub fn round_built(
        &mut self,
        mut round: ServerRound,
        built: &mut BuiltRound,
        checks: &BuiltChecks,
        now: f64,
    ) {
        let Phase::Building(start) = std::mem::replace(&mut self.phase, Phase::Lobby) else {
            return;
        };
        let campaign = matches!(start.source, RoundSource::Campaign(_));
        let mut players = self.players();
        if campaign {
            let gone = |id: u8| {
                let k = self.clients.iter().position(|c| c.id == id);
                k.is_some_and(|k| self.is_gone(built.session.as_ref(), k))
            };
            players.retain(|(id, _)| !gone(*id));
            self.recall(built, &mut players);
        }
        let bots = usize::try_from(self.settings.int(Setting::BotCount)).unwrap_or(0);
        let missing = |players: usize| {
            if self.settings.is(Setting::BotSpawnMode, "Fill") {
                bots.saturating_sub(players)
            } else {
                bots
            }
        };
        // Every team gets its own.
        let bots = if built.sim.duel().is_some() {
            TEAMS.map(|t| missing(players.iter().filter(|(_, p)| p.team == t).count()))
        } else {
            [missing(players.len()), 0]
        };
        round.link_radios = self.settings.on(Setting::AllowLinkingWifiToChat);
        round.kill_disconnected = self.patience();
        let bots = if campaign {
            [self.new_bots(built, bots[0]), 0]
        } else {
            bots
        };
        self.rules_of_the_round(&mut built.sim);
        campaign_round::share_numbers(built, true);
        let new = round.spawn_players(&mut built.sim, &players, bots);
        campaign_round::share_numbers(built, false);
        let content = Arc::clone(round.content());
        self.equip_guards(&mut built.sim, &content, &new);
        if campaign {
            self.settle(&round, built, &new);
        }
        if let RoundSource::Single(single) = &start.source {
            self.deliver_extra_cargo(built);
            self.grant_perks(built, &new, &single.rules.perks);
        }
        let finalize = RoundFinalize {
            preload: Vec::new(),
            round_id: start.round_number(),
            sub_check: checks.sub,
            missions: round.missions.names().to_vec(),
            level_checks: checks.level,
            // Written when it is sent: missions go on.
            tail: Vec::new(),
        };
        self.phase = Phase::Round(Box::new(Running {
            start: *start,
            finalize,
            round,
            ending: None,
        }));
        self.now = now;
        self.list_id = self.list_id.wrapping_add(1);
        for client in &mut self.clients {
            client.votes = Votes {
                kick: std::mem::take(&mut client.votes.kick),
                ..Votes::default()
            };
        }
        self.map_news = NewsDesk::default();
        self.begin_honours(built);
        self.begin_traitors(built);
        self.log("Round started.");
        if let Phase::Round(running) = &self.phase {
            let names = running.round.missions.names().join(", ");
            if !names.is_empty() {
                self.log(&format!("Mission: {names}"));
            }
        }
        self.events.push_back(HostEvent::RoundStarted);
    }

    /// The owner could not build the round.
    pub fn round_failed(&mut self, why: &str) {
        let campaign = self.campaign_round();
        self.phase = Phase::Lobby;
        self.log(&format!("The round could not be started: {why}"));
        self.tell_all(ChatMessageType::Error, why, None);
        self.end_message(EndGame::default());
        let lost = |c: &crate::server_campaign::ServerCampaign| c.session().is_none();
        if campaign && self.desk.current.as_ref().is_some_and(lost) {
            // Its session is gone with the round.
            self.reload(false);
        }
    }

    /// Call right before every tick of the simulation.
    pub fn before_tick(&mut self, sim: &mut Simulation, now: f64) {
        if let Phase::Round(r) = &mut self.phase {
            r.round.before_tick(sim, now);
        }
    }

    /// Call right after every tick of the simulation: the missions of the round go on, and their
    /// news goes out.
    pub fn after_tick(&mut self, round: &mut BuiltRound, dt: f32) {
        let campaign = self.campaign_round();
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        let content = Arc::clone(running.round.content());
        round.campaign.missions.clients = running.round.actors();
        let missions = &mut running.round.missions;
        let (over, signal) = if campaign {
            let signal = missions.after_campaign_tick(&mut round.view(), &content, dt);
            (false, signal)
        } else {
            let over = missions.after_tick(&mut round.view(), &content, dt);
            (over, SessionSignal::None)
        };
        self.tell_events();
        self.tell_map_news(round);
        self.step_traitors(round, dt);
        self.step_honours(&mut round.sim);
        if campaign {
            self.after_campaign_tick(round, signal);
            return;
        }
        if over && !self.ending {
            self.log("The missions are over.");
        }
        if over || self.ending {
            if let Phase::Round(running) = &mut self.phase {
                running.round.missions.end(&mut round.view(), &content);
            }
            abyssal_world::campaign::feats::end(&mut round.view());
            self.step_honours(&mut round.sim);
            self.end_traitors(round);
            // What the end has brought is news too.
            self.tell_events();
            self.finish_round();
        }
    }

    /// Tells the clients what has happened to the missions and events of the round.
    fn tell_events(&mut self) {
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        let updates = running.round.missions.take_updates();
        let events: Vec<_> = { running.round.missions.take_events().into_iter() }
            .map(|(to, news)| match to {
                Audience::Everyone => (None, news),
                Audience::Of(characters) => (Some(running.round.clients_of(&characters)), news),
            })
            .collect();
        for k in 0..self.clients.len() {
            for update in &updates {
                self.send(k, ServerPacketHeader::Mission, |w| update.write(w));
            }
            let (id, in_game) = (self.clients[k].id, self.clients[k].in_game);
            for (to, news) in &events {
                if in_game && to.as_ref().is_none_or(|to| to.contains(&id)) {
                    let message = EventMessage::News(news.clone());
                    self.send(k, ServerPacketHeader::Eventaction, |w| message.write(w));
                }
            }
        }
    }

    /// Ends the session.
    pub fn close(&mut self, now: f64) {
        let packet = PeerDisconnect::with_reason(DisconnectReason::ServerShutdown);
        for client in std::mem::take(&mut self.clients) {
            self.peer.disconnect(client.who.endpoint, &packet, now);
        }
        self.peer.update(now);
    }

    /// Reads what has arrived and sends what is due. `round` is the round, while there is one.
    pub fn update(&mut self, mut round: Option<&mut BuiltRound>, now: f64) {
        self.now = now;
        self.peer.update(now);
        while let Some(event) = self.peer.poll_event() {
            match event {
                ServerEvent::ClientConnected { who, name, owner } => {
                    self.take_client(who, &name, owner);
                }
                ServerEvent::MessageReceived { from, payload } => {
                    let Some(k) = self.client_at(from) else {
                        continue;
                    };
                    let sim = round.as_deref_mut().map(|r| &mut r.sim);
                    if let Err(e) = self.read(k, &payload, sim) {
                        tracing::debug!("a broken message of {from}: {e}");
                    }
                }
                ServerEvent::Banned { name } => {
                    self.log(&format!("{name} is banned after too many wrong passwords."));
                    self.bans_changed();
                }
                ServerEvent::ClientDisconnected { from, packet } => {
                    if let Some(k) = self.client_at(from) {
                        self.lose_client(k, &packet);
                    }
                }
                ServerEvent::Flooding { from, again } => self.stop_flood(from, again),
            }
        }
        self.step_phase(round.as_deref_mut());
        self.step_karma(round.as_deref_mut().map(|r| &mut r.sim));
        self.step_campaign();
        self.step_teams();
        self.step_ready_check();
        self.step_rights();
        self.send_files();
        self.relay_voice(round.as_deref_mut().map(|r| &mut r.sim));
        if now >= self.next_ping {
            self.next_ping = now + PING_INTERVAL;
            self.ping();
        }
        if now >= self.next_update {
            self.next_update = now + 1.0 / f64::from(self.settings.tick_rate());
            self.send_updates(round.as_deref().map(|r| &r.sim));
        }
    }

    fn log(&mut self, text: &str) {
        self.note(LogKind::ServerMessage, text);
    }

    /// A line for the log, and for the clients who may read it.
    fn note(&mut self, kind: LogKind, text: &str) {
        self.events.push_back(HostEvent::Log(plain(text)));
        if !self.settings.on(Setting::SaveServerLogs) {
            return;
        }
        let none = PlayerConnectionChangeType::None;
        let message = ServerChatMessage {
            sender_name: kind.name().to_owned(),
            ..server_says(ChatMessageType::ServerLog, text, none)
        };
        for k in 0..self.clients.len() {
            if self.clients[k].may(permission::SERVER_LOG) {
                self.queue(k, message.clone());
            }
        }
    }

    // ---- clients ----

    fn client_at(&self, at: Endpoint) -> Option<usize> {
        self.clients.iter().position(|c| c.who.endpoint == at)
    }

    fn take_client(&mut self, who: Identity, name: &str, owner: bool) {
        let name = clean_name(name);
        let taken = self
            .clients
            .iter()
            .any(|c| c.name.to_lowercase() == name.to_lowercase());
        let id = (1..=u8::MAX).find(|i| self.clients.iter().all(|c| c.id != *i));
        let refusal = match (taken, id) {
            (true, _) => Some(DisconnectReason::NameTaken),
            (_, None) => Some(DisconnectReason::ServerFull),
            _ => None,
        };
        let Some(id) = id.filter(|_| refusal.is_none()) else {
            let packet =
                PeerDisconnect::with_reason(refusal.unwrap_or(DisconnectReason::NameTaken));
            self.peer.disconnect(who.endpoint, &packet, self.now);
            return;
        };
        let client = Client {
            rights: self.rights_for(&who, owner),
            who,
            id,
            owner,
            name,
            name_id: 0,
            joined: self.now,
            preferred_job: String::new(),
            preferred_team: 0,
            team: Team::None,
            character: None,
            spectate: false,
            waits: None,
            afk: false,
            ready: false,
            in_game: false,
            ping: 0,
            votes: Votes::default(),
            muted: false,
            lobby_id: 0,
            initial_sent: false,
            list_id: 0,
            chat: VecDeque::new(),
            chat_id: 0,
            chat_received: 0,
            chat_taken: 0,
            copy: ClientCopy::default(),
            saves_shown: false,
            filter: ChatFilter::default(),
            runs_scripts: false,
            honours: Vec::new(),
        };
        let who = client.log_name();
        self.log(&format!("{} has joined the server.", client.log_name()));
        let mark = door::mark(&client.who, &client.name);
        self.court.joined(client.id, mark);
        self.clients.push(client);
        self.list_id = self.list_id.wrapping_add(1);
        self.tell_all(
            ChatMessageType::Server,
            &format!("ServerMessage.JoinedServer~[client]={who}"),
            Some(PlayerConnectionChangeType::Joined),
        );
        self.welcome_back(self.clients.len() - 1);
        let motd = self.settings.text(Setting::ServerMessageText).to_owned();
        if !motd.is_empty() {
            let k = self.clients.len() - 1;
            self.tell(k, ChatMessageType::Server, &motd);
        }
        self.tell_permissions(id);
        self.tell_debug_values(self.clients.len() - 1);
    }

    fn lose_client(&mut self, k: usize, packet: &PeerDisconnect) {
        let client = self.clients.remove(k);
        let out = matches!(
            packet.reason,
            DisconnectReason::Kicked | DisconnectReason::Banned
        );
        let who = door::mark(&client.who, &client.name);
        self.court.left(client.id, who, out);
        self.remember_gone(&client);
        self.files.forget(client.id);
        self.voice.forget(client.id);
        if let Phase::Round(r) = &mut self.phase {
            r.round.leave(client.id, self.now);
        }
        for other in &mut self.clients {
            other.votes.kick.retain(|v| *v != client.id);
        }
        self.list_id = self.list_id.wrapping_add(1);
        self.log(&format!("{} has left ({:?}).", client.name, packet.reason));
        let (text, change) = match packet.reason {
            DisconnectReason::Kicked => (
                "ServerMessage.KickedFromServer",
                PlayerConnectionChangeType::Kicked,
            ),
            DisconnectReason::Banned => (
                "ServerMessage.BannedFromServer",
                PlayerConnectionChangeType::Banned,
            ),
            _ => (
                "ServerMessage.HasDisconnected",
                PlayerConnectionChangeType::Disconnected,
            ),
        };
        let text = format!("{text}~[client]={}", client.log_name());
        let out = change != PlayerConnectionChangeType::Disconnected;
        let why = packet.additional_information.as_str();
        let text = door::with_reason(&text, if out { why } else { "" });
        self.tell_all(ChatMessageType::Server, &text, Some(change));
        self.teams_changed();
        self.send_votes();
    }

    // ---- chat ----

    fn queue(&mut self, k: usize, message: ServerChatMessage) {
        let client = &mut self.clients[k];
        client.chat_id = client.chat_id.wrapping_add(1);
        client.chat.push_back(ServerChatMessage {
            net_state_id: client.chat_id,
            ..message
        });
    }

    fn tell(&mut self, k: usize, kind: ChatMessageType, text: &str) {
        self.queue(k, server_says(kind, text, PlayerConnectionChangeType::None));
    }

    fn tell_all(
        &mut self,
        kind: ChatMessageType,
        text: &str,
        change: Option<PlayerConnectionChangeType>,
    ) {
        let message = server_says(
            kind,
            text,
            change.unwrap_or(PlayerConnectionChangeType::None),
        );
        for k in 0..self.clients.len() {
            self.queue(k, message.clone());
        }
    }

    /// Passes on what a client says to those who can hear it.
    fn relay(&mut self, k: usize, message: &ClientChatMessage, mut sim: Option<&mut Simulation>) {
        let sender = self.clients[k].clone();
        let round = match &self.phase {
            Phase::Round(r) => Some(&r.round),
            _ => None,
        };
        // The living characters of those who are in the round.
        let alive: Vec<Option<EntityId>> = self
            .clients
            .iter()
            .map(|c| {
                let character = round?.character(c.id).filter(|_| c.in_game)?;
                let health = sim.as_deref()?.character_health(character)?;
                (!health.dead).then_some(character)
            })
            .collect();
        let speaker = alive[k];
        let mut text = message.text.trim();
        let mut kind = message.kind;
        let mut to = None;
        if let Some((command, rest)) = text.split_once(';').filter(|(c, _)| c.len() <= MAX_NAME) {
            let command = command.trim();
            match command.to_lowercase().as_str() {
                "r" | "radio" => (kind, text) = (ChatMessageType::Radio, rest.trim()),
                "d" | "dead" => (kind, text) = (ChatMessageType::Dead, rest.trim()),
                name => {
                    let found = self.clients.iter().find(|c| c.name.to_lowercase() == name);
                    if let Some(other) = found {
                        to = Some(other.id);
                        (kind, text) = (ChatMessageType::Private, rest.trim());
                    }
                }
            }
        }
        if text.is_empty() {
            return;
        }
        let in_round = round.is_some() && sender.in_game;
        if kind != ChatMessageType::Private {
            kind = match kind {
                ChatMessageType::Team => ChatMessageType::Team,
                _ if !in_round => ChatMessageType::Default,
                _ if speaker.is_none() => ChatMessageType::Dead,
                ChatMessageType::Radio => ChatMessageType::Radio,
                _ if message.mode == ChatMode::Radio => ChatMessageType::Radio,
                _ => ChatMessageType::Default,
            };
        }
        let line = ServerChatMessage {
            net_state_id: 0,
            kind,
            change_type: PlayerConnectionChangeType::None,
            text: text.to_owned(),
            sender_name: sender.name.clone(),
            sender_client_id: Some(sender.id.to_string()),
            sender_entity_id: speaker.map(|s| s.0),
            custom_color: None,
            icon_style: None,
            order: None,
        };
        let mut heard = Vec::new();
        for (i, client) in self.clients.iter().enumerate() {
            let listener = alive[i];
            let radio = kind == ChatMessageType::Radio;
            let text = match kind {
                ChatMessageType::Dead if listener.is_some() && client.id != sender.id => continue,
                // Whoever is in no team hears no team.
                ChatMessageType::Team
                    if client.team == Team::None || client.team != sender.team =>
                {
                    continue;
                }
                ChatMessageType::Private if client.id != sender.id && Some(client.id) != to => {
                    continue;
                }
                ChatMessageType::Default | ChatMessageType::Radio => {
                    match (speaker, listener, sim.as_deref_mut()) {
                        (Some(s), Some(l), Some(sim)) => match sim.net_heard(s, l, text, radio) {
                            Some(t) => t,
                            None => continue,
                        },
                        _ => text.to_owned(),
                    }
                }
                _ => text.to_owned(),
            };
            heard.push((i, text));
        }
        for (i, text) in heard {
            let line = ServerChatMessage {
                text,
                ..line.clone()
            };
            self.queue(i, line);
        }
        self.note(LogKind::Chat, &format!("{}: {text}", sender.log_name()));
    }

    /// A client gives an order (`docs/specs/net-orders.md` §3).
    fn relay_order(&mut self, k: usize, order: &NetOrder, sim: &mut Simulation) {
        let Phase::Round(running) = &self.phase else {
            return;
        };
        let Some(giver) = running.round.character(self.clients[k].id) else {
            return;
        };
        let prefabs = sim.order_prefabs();
        let Some((to, given)) = order.order(Some(giver), &prefabs) else {
            tracing::warn!("{} gives an unknown order", self.clients[k].name);
            return;
        };
        if given.prefab.hidden {
            let line = format!(
                "{} attempted to give the hidden order \"{}\".",
                self.clients[k].log_name(),
                order.order
            );
            self.log(&line);
            return;
        }
        let speaks = |m: &MemberState| m.alive && m.speech_impediment < 100.0;
        if !sim.member_state(giver).is_some_and(|m| speaks(&m)) {
            return;
        }
        let words = running.round.order_line(sim, &given, to, giver);
        sim.net_order(to, given);
        let line = ServerChatMessage {
            sender_name: sim.member_state(giver).map(|m| m.name).unwrap_or_default(),
            sender_client_id: Some(self.clients[k].id.to_string()),
            sender_entity_id: Some(giver.0),
            order: Some(order.clone()),
            ..server_says(
                ChatMessageType::Order,
                &words,
                PlayerConnectionChangeType::None,
            )
        };
        for i in 0..self.clients.len() {
            let listener = self.listener(i, sim);
            if listener.is_none_or(|l| l == giver || sim.can_hear(l, giver)) {
                self.queue(i, line.clone());
            }
        }
    }

    /// The living character with which a client listens.
    fn listener(&self, k: usize, sim: &Simulation) -> Option<EntityId> {
        let Phase::Round(running) = &self.phase else {
            return None;
        };
        let client = &self.clients[k];
        let character = running
            .round
            .character(client.id)
            .filter(|_| client.in_game)?;
        let health = sim.character_health(character)?;
        (!health.dead).then_some(character)
    }

    /// Passes on what the bots say.
    fn relay_speech(&mut self, sim: &mut Simulation) {
        for event in sim.take_chat_events() {
            let ChatEvent::Message(said) = event else {
                continue;
            };
            let Some(ChatSender::Character(speaker)) = said.sender else {
                continue;
            };
            let radio = said.kind == ChatKind::Radio;
            let kind = if radio {
                ChatMessageType::Radio
            } else {
                ChatMessageType::Default
            };
            for i in 0..self.clients.len() {
                if !self.clients[i].in_game {
                    continue;
                }
                let text = match self.listener(i, sim) {
                    Some(l) => sim.net_heard(speaker, l, &said.text, radio),
                    None => Some(said.text.clone()),
                };
                let Some(text) = text else {
                    continue;
                };
                let line = ServerChatMessage {
                    sender_name: said.sender_name.clone(),
                    sender_entity_id: Some(speaker.0),
                    ..server_says(kind, &text, PlayerConnectionChangeType::None)
                };
                self.queue(i, line);
            }
        }
    }

    // ---- what clients send ----

    /// A client wants a file, or says how far it is with one (`docs/specs/net-files.md`).
    fn take_file_request(&mut self, k: usize, request: FileRequest) {
        let client = self.clients[k].id;
        match request {
            FileRequest::Cancel { id } => self.files.cancel(client, id),
            FileRequest::Progress { id, expects, seen } => {
                self.files.progress(client, id, expects, seen, self.now);
            }
            FileRequest::Want {
                kind: FileKind::Submarine,
                what: Some((name, hash)),
            } if self.settings.on(Setting::AllowFileTransfers) => {
                // Only what the lobby offers, whatever the client asks for.
                let wanted = SubRef { name, hash };
                let offered = |s: &&crate::sub_list::ListedSub| s.reference() == wanted;
                let Some(sub) = self.subs.offered().find(offered) else {
                    return;
                };
                let path = sub.info.path.clone();
                let Some(file) = path.file_name().map(|f| f.to_string_lossy().into_owned()) else {
                    return;
                };
                match std::fs::read(&path) {
                    Ok(data) => {
                        if self
                            .files
                            .start(client, FileKind::Submarine, &file, data.into())
                        {
                            let to = self.clients[k].name.clone();
                            self.log(&format!("Sending {file} to {to}."));
                        }
                    }
                    Err(e) => tracing::error!("{}: {e}", path.display()),
                }
            }
            FileRequest::Want {
                kind: FileKind::CampaignSave,
                ..
            } => self.save_wanted(k),
            FileRequest::Want {
                kind: FileKind::Mod,
                what: Some((_, hash)),
            } => self.mod_wanted(k, &hash),
            FileRequest::Want { kind, .. } => {
                tracing::debug!("a request for a {kind:?}, which is not sent");
            }
        }
    }

    fn send_files(&mut self) {
        self.step_mods();
        // The list of clients shows who is downloading.
        let busy = self.files.count();
        if busy != self.files_shown {
            self.files_shown = busy;
            self.list_id = self.list_id.wrapping_add(1);
        }
        let (clients, peer) = (&self.clients, &mut self.peer);
        self.files.update(self.now, &mut |client, message| {
            let Some(to) = clients.iter().find(|c| c.id == client) else {
                return;
            };
            let mut w = BitWriter::new();
            w.write_byte(ServerPacketHeader::FileTransfer.to_u8());
            message.write(&mut w);
            // Data is sent again until it is confirmed, the end of a transfer is not.
            let delivery = if matches!(message, FileMessage::Cancel { .. }) {
                DeliveryMethod::Reliable
            } else {
                DeliveryMethod::Unreliable
            };
            peer.send(to.who.endpoint, &w.finish(), delivery, false);
        });
    }

    fn send(&mut self, k: usize, header: ServerPacketHeader, body: impl FnOnce(&mut BitWriter)) {
        self.send_by(DeliveryMethod::Reliable, k, header, body);
    }

    fn send_unreliable(
        &mut self,
        k: usize,
        header: ServerPacketHeader,
        body: impl FnOnce(&mut BitWriter),
    ) {
        self.send_by(DeliveryMethod::Unreliable, k, header, body);
    }

    fn send_by(
        &mut self,
        how: DeliveryMethod,
        k: usize,
        header: ServerPacketHeader,
        body: impl FnOnce(&mut BitWriter),
    ) {
        let mut w = BitWriter::new();
        w.write_byte(header.to_u8());
        body(&mut w);
        let to = self.clients[k].who.endpoint;
        self.peer.send(to, &w.finish(), how, true);
    }

    fn read(&mut self, k: usize, payload: &[u8], sim: Option<&mut Simulation>) -> NetResult<()> {
        use ClientPacketHeader as H;
        if payload.first() == Some(&crate::script_messages::CLIENT_HEADER) {
            return self.read_script(k, payload);
        }
        let header = payload
            .first()
            .ok_or_else(|| NetError::Malformed("an empty message".to_owned()))
            .and_then(|&b| ClientPacketHeader::from_u8(b))?;
        let mut r = BitReader::new(payload);
        match header {
            H::UpdateLobby => self.read_lobby(k, &mut r, sim)?,
            H::UpdateIngame => self.read_ingame(k, &mut r, sim)?,
            H::Voice => {
                r.read_byte()?;
                self.read_voice(k, &mut r)?;
            }
            H::PingResponse => {
                if payload.get(2..) == Some(self.ping_data.as_slice()) {
                    let ms = (self.now - self.ping_at) * 1000.0;
                    self.clients[k].ping = ms.clamp(0.0, f64::from(u16::MAX)) as u16;
                }
            }
            H::ResponseStartgame => {
                r.read_byte()?;
                let response = StartGameResponse::read(&mut r)?;
                let client = &mut self.clients[k];
                client.ready = response.ready;
                client.afk = response.afk;
                self.take_character(k, response.character);
                if let Phase::Round(running) = &self.phase {
                    // The round already runs: the client may build it at once.
                    let start = StartGame {
                        finalize: Some(running.finalize(sim.as_deref())),
                        ..self.start_now(&running.start)
                    };
                    self.send(k, ServerPacketHeader::Startgame, |w| start.write(w));
                }
            }
            H::RequestStartgamefinalize => {
                if let Phase::Round(running) = &self.phase {
                    let finalize = running.finalize(sim.as_deref());
                    self.send(k, ServerPacketHeader::Startgamefinalize, |w| {
                        finalize.write(w);
                    });
                }
            }
            H::UpdateCharacterinfo => {
                r.read_byte()?;
                let update = CharacterInfoUpdate::read(&mut r)?;
                self.take_character(k, update);
            }
            H::EndroundSelf => {
                let id = self.clients[k].id;
                self.clients[k].in_game = false;
                if let Phase::Round(running) = &mut self.phase {
                    running.round.leave(id, self.now);
                }
                self.list_id = self.list_id.wrapping_add(1);
            }
            H::EventmanagerResponse => {
                r.read_byte()?;
                let answer = read_answer(&mut r)?;
                let id = self.clients[k].id;
                if let (Phase::Round(running), Some(sim)) = (&self.phase, sim)
                    && let Some(player) = running.round.character(id)
                {
                    sim.event_answer(player, answer);
                }
            }
            H::ServerSettings => {
                r.read_byte()?;
                let change = SettingsChange::read(&mut r)?;
                if self.clients[k].may(permission::MANAGE_SETTINGS) {
                    if self.clients[k].may(permission::UNBAN) {
                        self.lift_bans(&change.lifted_bans);
                    }
                    let who = self.clients[k].name.clone();
                    self.settings_wanted(&who, &change);
                }
            }
            H::ResponseCancelStartgame => self.stop_warned_round(k),
            H::ServerSettingsPerks => {
                r.read_byte()?;
                self.read_perks(k, &mut r)?;
            }
            H::FileRequest => {
                r.read_byte()?;
                let request = FileRequest::read(&mut r)?;
                self.take_file_request(k, request);
            }
            H::ServerCommand => {
                r.read_byte()?;
                let command = ServerCommand::read(&mut r)?;
                self.command(k, &command);
            }
            H::CampaignSetupInfo => self.read_setup(k, &mut r)?,
            H::TransferMoney | H::RewardDistribution | H::ResetRewardDistribution => {
                r.read_byte()?;
                self.read_money_wish(k, header, &mut r)?;
            }
            H::Crew | H::ToggleReserveBench | H::Medical => {
                r.read_byte()?;
                self.read_people_wish(k, header, &mut r)?;
            }
            H::ReadyCheck => {
                r.read_byte()?;
                let request = read_wire(&mut r)?;
                self.serve_ready_check(k, request);
            }
            H::ReadyToSpawn => {
                r.read_byte()?;
                self.read_spawn_choice(k, &mut r)?;
            }
            H::Takeoverbot => {
                r.read_byte()?;
                self.read_takeover(k, &mut r)?;
            }
            H::RequestBackupIndices => self.read_backup_request(k, &mut r)?,
            H::Error => {
                r.read_byte()?;
                let report = ClientError::read(&mut r)?;
                let line = format!("{} reports: {report}", self.clients[k].log_name());
                self.note(LogKind::Error, &line);
                // It cannot follow the round any more; it may join it again.
                self.throw_out(k, DisconnectReason::Kicked, &report.to_string());
            }
            // The settings of plugins. Neither the game nor its expansion has any; the original's
            // server does not answer either then.
            H::PluginSettings => {}
            other => tracing::debug!("a client sent {other:?}, which is not handled"),
        }
        Ok(())
    }

    fn take_character(&mut self, k: usize, update: CharacterInfoUpdate) {
        if update.campaign_character_discarded {
            self.wants_new_character(k);
        }
        let allowed = self.settings.on(Setting::AllowSpectating);
        let client = &mut self.clients[k];
        client.spectate = update.spectate_only && (allowed || client.owner);
        if let Some(info) = update.info {
            client.character = Some(info);
        }
    }

    fn read_lobby(
        &mut self,
        k: usize,
        r: &mut BitReader,
        mut sim: Option<&mut Simulation>,
    ) -> NetResult<()> {
        read_client_update(r)?;
        for entry in read_segment_table::<ClientNetSegment>(r)? {
            r.set_bit_position(entry.start_bit);
            match entry.id {
                ClientNetSegment::SyncIds => {
                    let sync = ClientLobbySyncIds::read(r)?;
                    let (lobby_id, list_id) = (self.lobby_id, self.list_id);
                    let client = &mut self.clients[k];
                    if is_valid_ack(sync.lobby_update_id, client.lobby_id, lobby_id) {
                        client.lobby_id = sync.lobby_update_id;
                    }
                    if is_valid_ack(sync.last_client_list_update_id, client.list_id, list_id) {
                        client.list_id = sync.last_client_list_update_id;
                    }
                    client.heard(sync.chat_last_id);
                    let mut news = client.afk != sync.afk_selected;
                    client.afk = sync.afk_selected;
                    // Older news about the player are no longer true: they may have been moved to
                    // the other team since.
                    let mut sides = false;
                    if is_newer(sync.name_id, client.name_id) {
                        sides = client.preferred_team != sync.team_preference;
                        client.preferred_team = sync.team_preference;
                        news |= sides || client.preferred_job != sync.preferred_job;
                        client.preferred_job = sync.preferred_job;
                    }
                    if news {
                        self.list_id = self.list_id.wrapping_add(1);
                    }
                    if sides {
                        self.teams_changed();
                        self.send_votes();
                    }
                    self.campaign_heard(k, sync.campaign);
                    self.rename(k, sync.name_id, &sync.name);
                }
                ClientNetSegment::ChatMessage => self.read_chat(k, r, sim.as_deref_mut())?,
                ClientNetSegment::Vote => self.read_vote(k, r, sim.as_deref_mut())?,
                other => {
                    return Err(NetError::Malformed(format!(
                        "a lobby update with {other:?}"
                    )));
                }
            }
        }
        Ok(())
    }

    fn read_ingame(
        &mut self,
        k: usize,
        r: &mut BitReader,
        mut sim: Option<&mut Simulation>,
    ) -> NetResult<()> {
        let ClientUpdate::Ingame {
            mid_round_syncing_done,
        } = read_client_update(r)?
        else {
            return Ok(());
        };
        let Phase::Round(running) = &mut self.phase else {
            return Ok(());
        };
        let client = &mut self.clients[k];
        let id = client.id;
        if !client.in_game {
            client.in_game = true;
            client.afk = false;
            let spectator = client.spectate;
            running
                .round
                .enter(id, spectator, mid_round_syncing_done, self.now);
            self.list_id = self.list_id.wrapping_add(1);
        }
        for entry in read_segment_table::<ClientNetSegment>(r)? {
            r.set_bit_position(entry.start_bit);
            match entry.id {
                ClientNetSegment::SyncIds => {
                    let sync = ClientIngameSyncIds::read(r)?;
                    self.campaign_heard(k, sync.campaign);
                    let list_id = self.list_id;
                    let client = &mut self.clients[k];
                    client.heard(sync.chat_last_id);
                    if is_valid_ack(sync.last_client_list_update_id, client.list_id, list_id) {
                        client.list_id = sync.last_client_list_update_id;
                    }
                    if let Phase::Round(running) = &mut self.phase {
                        running
                            .round
                            .acknowledge(id, sync.entity_event_last_received_id);
                    }
                }
                ClientNetSegment::ChatMessage => self.read_chat(k, r, sim.as_deref_mut())?,
                ClientNetSegment::Vote => self.read_vote(k, r, sim.as_deref_mut())?,
                kind => {
                    if let (Phase::Round(running), Some(sim)) =
                        (&mut self.phase, sim.as_deref_mut())
                    {
                        running.round.read_segment(id, kind, r, sim, self.now)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn read_chat(
        &mut self,
        k: usize,
        r: &mut BitReader,
        sim: Option<&mut Simulation>,
    ) -> NetResult<()> {
        let message = ClientChatMessage::read(r)?;
        let client = &mut self.clients[k];
        if is_newer(message.net_state_id, client.chat_taken) {
            client.chat_taken = message.net_state_id;
            let weight = if message.order.is_some() { ORDERS } else { 1.0 };
            if !self.passes_filter(k, &message.text, weight) {
                return Ok(());
            }
            match (&message.order, sim) {
                (Some(order), Some(sim)) => self.relay_order(k, order, sim),
                (Some(_), None) => {}
                (None, sim) => self.relay(k, &message, sim),
            }
        }
        Ok(())
    }

    fn rename(&mut self, k: usize, name_id: u16, name: &str) {
        if !is_newer(name_id, self.clients[k].name_id) {
            return;
        }
        self.clients[k].name_id = name_id;
        let name = clean_name(name);
        let old = self.clients[k].name.clone();
        if name == old || name.is_empty() {
            return;
        }
        let taken = self
            .clients
            .iter()
            .enumerate()
            .find(|(i, c)| *i != k && c.name.to_lowercase() == name.to_lowercase())
            .map(|(_, c)| c.name.clone());
        if let Some(taken) = taken {
            let text = format!(
                "ServerMessage.NameChangeFailedClientTooSimilar~[newname]={name}~[takenname]={taken}"
            );
            self.tell(k, ChatMessageType::ServerMessageBox, &text);
        } else {
            self.tell_all(
                ChatMessageType::Server,
                &format!("ServerMessage.NameChangeSuccessful~[oldname]={old}~[newname]={name}"),
                None,
            );
            self.clients[k].name = name;
        }
        self.list_id = self.list_id.wrapping_add(1);
    }

    // ---- votes, settings, commands ----

    fn read_vote(
        &mut self,
        k: usize,
        r: &mut BitReader,
        sim: Option<&mut Simulation>,
    ) -> NetResult<()> {
        let vote = ClientVote::read(r)?;
        let id = self.clients[k].id;
        match vote {
            ClientVote::Sub { hash, .. } => {
                if self.settings.is(Setting::SubSelectionMode, "Vote") {
                    let sub = self
                        .subs
                        .offered()
                        .position(|s| Some(&s.hash) == hash.as_ref());
                    self.clients[k].votes.sub = sub;
                }
            }
            ClientVote::Mode { mode_identifier } => {
                if self.settings.is(Setting::ModeSelectionMode, "Vote") {
                    self.clients[k].votes.mode = Some(mode_identifier);
                }
            }
            ClientVote::EndRound(yes) => self.clients[k].votes.end_round = yes,
            ClientVote::StartRound(yes) => self.clients[k].votes.start_round = yes,
            ClientVote::Campaign(vote) => self.take_campaign_vote(k, vote),
            ClientVote::Traitor { session_id } => self.accuse(k, session_id, sim),
            ClientVote::Kick { session_id } => {
                if self.settings.on(Setting::AllowVoteKick)
                    && let Some(target) = self.clients.iter_mut().find(|c| c.id == session_id)
                    && target.id != id
                    && !target.votes.kick.contains(&id)
                {
                    target.votes.kick.push(id);
                    let text = format!(
                        "ServerMessage.HasVotedToKick~[initiator]={}~[target]={}",
                        self.clients[k].name.clone(),
                        self.name_of(session_id)
                    );
                    self.tell_all(ChatMessageType::Server, &text, None);
                }
            }
        }
        self.count_votes();
        Ok(())
    }

    fn name_of(&self, id: u8) -> String {
        self.clients
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
            .unwrap_or_default()
    }

    /// Acts on votes that have been decided and tells everybody how they stand.
    fn count_votes(&mut self) {
        let now = self.now;
        let grace = f64::from(self.settings.number(Setting::DisallowKickVoteTime));
        let voters = self.clients.iter().filter(|c| now - c.joined > grace);
        let needed =
            (voters.count() as f32 * self.settings.number(Setting::KickVoteRequiredRatio)).max(2.0);
        let out = self
            .clients
            .iter()
            .position(|c| c.can_be_voted_out() && c.votes.kick.len() as f32 >= needed);
        if let Some(k) = out {
            let time = f64::from(self.settings.number(Setting::AutoBanTime));
            let name = self.clients[k].name.clone();
            self.ban(k, "ServerMessage.KickedByVoteAutoBan", Some(time));
            self.forget_votes_against(&name);
        }
        self.send_votes();
        let (yes, all) = self.end_votes();
        let ratio = self.settings.number(Setting::EndVoteRequiredRatio);
        if self.settings.on(Setting::AllowEndVoting)
            && all > 0
            && f32::from(yes) / f32::from(all) >= ratio
        {
            self.log(&format!("The round is ended by votes ({yes}/{all})."));
            self.end_round();
        }
    }

    fn end_votes(&self) -> (u8, u8) {
        let in_round = || self.clients.iter().filter(|c| c.in_game);
        let count = |n: usize| u8::try_from(n).unwrap_or(u8::MAX);
        (
            count(in_round().filter(|c| c.votes.end_round).count()),
            count(in_round().count()),
        )
    }

    fn vote_status(&self) -> VoteStatus {
        let mut subs: Vec<(String, u8)> = Vec::new();
        let mut modes: Vec<(String, u8)> = Vec::new();
        let add = |list: &mut Vec<(String, u8)>, name: String| match list
            .iter_mut()
            .find(|(n, _)| *n == name)
        {
            Some((_, count)) => *count = count.saturating_add(1),
            None => list.push((name, 1)),
        };
        let duel = self.duel_chosen();
        let mut enemy_subs: Vec<(String, u8)> = Vec::new();
        for client in &self.clients {
            if let Some(sub) = client.votes.sub.and_then(|i| self.subs.offered().nth(i)) {
                // In a duel only those count who have said for which team they vote.
                let list = match teams::wished(client) {
                    _ if !duel => Some(&mut subs),
                    Team::Team1 => Some(&mut subs),
                    Team::Team2 => Some(&mut enemy_subs),
                    _ => None,
                };
                if let Some(list) = list {
                    add(list, sub.info.name.clone());
                }
            }
            if let Some(mode) = &client.votes.mode {
                add(&mut modes, mode.clone());
            }
        }
        VoteStatus {
            subs: self
                .settings
                .is(Setting::SubSelectionMode, "Vote")
                .then_some(subs),
            enemy_subs: duel.then_some(enemy_subs),
            modes: self
                .settings
                .is(Setting::ModeSelectionMode, "Vote")
                .then_some(modes),
            end_round: self
                .settings
                .on(Setting::AllowEndVoting)
                .then(|| self.end_votes()),
            kick: self.settings.on(Setting::AllowVoteKick),
            running: self.running_vote(),
            ready: self
                .clients
                .iter()
                .filter(|c| c.votes.start_round)
                .map(|c| c.id)
                .collect(),
        }
    }

    fn send_votes(&mut self) {
        let status = self.vote_status();
        for k in 0..self.clients.len() {
            self.send_vote_status(k, &status);
        }
    }

    fn send_vote_status(&mut self, k: usize, status: &VoteStatus) {
        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, ServerUpdate::Lobby);
        table.start_new_segment(&w, ServerNetSegment::Vote);
        status.write(&mut w);
        table.finish(&mut w);
        let to = self.clients[k].who.endpoint;
        self.peer
            .send(to, &w.finish(), DeliveryMethod::Reliable, true);
    }

    /// Changes settings the way a client with the permission does.
    pub fn change_settings(&mut self, change: &SettingsChange) {
        self.take_rules(change);
        if let Some(hidden) = &change.hidden_subs {
            let names: Vec<String> = self.subs.offered().map(|s| s.info.name.clone()).collect();
            self.settings.hidden_subs = hidden
                .iter()
                .filter_map(|&i| names.get(usize::from(i)).cloned())
                .collect();
        }
        let mut types = self.mission_types();
        if !change.add_mission_type.is_empty() {
            types.push(change.add_mission_type.clone());
        }
        types.retain(|t| !t.eq_ignore_ascii_case(&change.remove_mission_type));
        self.settings
            .set(Setting::MissionTypes, Value::Text(types.join(",")));
        let danger =
            self.settings.int(Setting::TraitorDangerLevel) + i32::from(change.traitor_danger);
        self.settings
            .set(Setting::TraitorDangerLevel, Value::Int(danger.clamp(1, 3)));
        if let Some(seed) = &change.level_seed {
            self.seed.clone_from(seed);
        }
        let cfg = self.peer.config_mut();
        cfg.max_players = usize::from(self.settings.max_players());
        cfg.server_name = self.settings.text(Setting::ServerName).to_owned();
        cfg.password_attempts = password_attempts(&self.settings);
        cfg.limit = flood_limit(&self.settings);
        self.mods_allowed();
        self.karma_rules_changed();
        self.teams_changed();
        self.lobby_changed();
        self.events.push_back(HostEvent::SettingsChanged);
    }

    fn lobby_changed(&mut self) {
        self.lobby_id = self.lobby_id.wrapping_add(1);
    }

    fn mission_types(&self) -> Vec<String> {
        let chosen = self.settings.text(Setting::MissionTypes);
        let types = chosen.split(',').map(str::trim).filter(|t| !t.is_empty());
        if let Some(content) = &self.content
            && types.clone().any(|t| t.eq_ignore_ascii_case(ALL_TYPES))
        {
            let all = selectable_types(content).into_iter();
            return all.map(|t| t.identifier).collect();
        }
        types.map(str::to_owned).collect()
    }

    fn command(&mut self, k: usize, command: &ServerCommand) {
        if let ServerCommand::Console { line, .. } = command {
            // It answers who may not.
            return self.console(k, line);
        }
        let who = &self.clients[k];
        if !who.may(command.permission()) && !self.may_command(k, command) {
            let text = format!("{} may not do that: {command:?}", who.name);
            self.log(&text);
            return;
        }
        match command {
            ServerCommand::Campaign(request) => {
                self.wish(k, campaign_requests::Wish::Campaign(request.clone()));
            }
            ServerCommand::StartRound {
                continue_campaign: true,
            } => self.continue_campaign(k),
            ServerCommand::StartRound { .. } if self.campaign_round() => {
                // Whoever may choose the way may also set off.
                self.desk.leave = Some(Leave::OnCommand);
            }
            ServerCommand::StartRound { .. } => self.ask_to_start(),
            ServerCommand::EndRound { .. }
                if matches!(self.phase, Phase::Lobby) && !self.preparing() =>
            {
                self.quit_campaign(k);
            }
            ServerCommand::EndRound { save: true, .. } if self.campaign_round() => {
                self.desk.leave = Some(Leave::Save);
            }
            ServerCommand::EndRound { .. } => self.end_round(),
            ServerCommand::Kick { name, reason } => self.kick_wanted(k, name, reason),
            ServerCommand::Ban {
                name,
                reason,
                seconds,
            } => self.ban_wanted(k, name, reason, *seconds),
            ServerCommand::Unban { who, by_name } => {
                self.lift_ban(who, *by_name);
            }
            ServerCommand::SetRights(block) => self.rights_wanted(k, block),
            ServerCommand::SelectSub { role, hash } => {
                let sub = self
                    .subs
                    .offered()
                    .find(|s| s.hash.eq_ignore_ascii_case(hash))
                    .map(crate::sub_list::ListedSub::reference);
                let Some(sub) = sub else {
                    return;
                };
                let setting = match role {
                    SubRole::Shuttle => {
                        self.shuttle = sub.clone();
                        Setting::SelectedShuttle
                    }
                    SubRole::Sub => {
                        self.sub = sub.clone();
                        Setting::SelectedSubmarine
                    }
                    SubRole::EnemySub => {
                        self.enemy = Some(sub);
                        self.lobby_changed();
                        return;
                    }
                };
                self.settings.set(setting, Value::Text(sub.name));
                self.lobby_changed();
                self.events.push_back(HostEvent::SettingsChanged);
            }
            ServerCommand::Console { .. } => {}
            ServerCommand::SelectMode(mode) => {
                if let Some(mode) = GAME_MODES.get(usize::from(*mode)) {
                    self.settings
                        .set(Setting::GameModeIdentifier, Value::Text((*mode).to_owned()));
                    self.karma_rules_changed();
                    self.teams_changed();
                    self.lobby_changed();
                    self.events.push_back(HostEvent::SettingsChanged);
                    // Who chooses the campaign again wants to see the saves again.
                    self.clients[k].saves_shown = false;
                }
            }
        }
    }

    // ---- rounds ----

    /// Asks everybody whether they are ready, if there is a round to start.
    pub fn ask_to_start(&mut self) {
        let free = matches!(self.phase, Phase::Lobby) && self.warned.is_none();
        if !free || self.preparing() {
            return;
        }
        self.apply_lobby_votes();
        if self.campaign_mode() {
            self.ask_for_campaign();
            return;
        }
        let mode = self.settings.text(Setting::GameModeIdentifier).to_owned();
        let missions = has_missions(&mode) && self.content.is_some();
        if !mode.eq_ignore_ascii_case(GAME_MODES[0]) && !missions {
            let text = format!("The game mode \"{mode}\" is not supported in multiplayer yet.");
            self.tell_all(ChatMessageType::Error, &text, None);
            self.log(&text);
            return;
        }
        if self.subs.find(&self.sub).is_none() {
            self.tell_all(ChatMessageType::Error, "SelectSubRequest", None);
            return;
        }
        let mission = if missions { self.draw_mission() } else { None };
        if missions && mission.is_none() {
            let text = "There is no mission of the chosen types.";
            self.tell_all(ChatMessageType::Error, text, None);
            self.log(text);
            return;
        }
        let Some(perks) = self.perks_of_the_round(mission.as_deref()) else {
            self.tell_all(ChatMessageType::Error, "DisembarkPointsNotValid", None);
            self.log("The disembark perks cost too much.");
            return;
        };
        let mut start = Box::new(self.round_start(&mode, mission.as_deref()));
        if let RoundSource::Single(single) = &mut start.source {
            single.rules.perks = perks;
        }
        let RoundSource::Single(single) = &start.source else {
            return;
        };
        let query = QueryStartGame {
            sub: single.sub.clone(),
            enemy_sub: single.enemy_sub.clone(),
            using_shuttle: start.settings.using_shuttle,
            shuttle: single.shuttle.clone(),
            ..QueryStartGame::default()
        };
        if let Some((query, start)) = self.warn_of_the_round(query, start) {
            self.teams_of_the_round();
            self.ask(&query, start);
        }
    }

    /// Asks everybody whether they can take part in the round `start`.
    fn ask(&mut self, query: &QueryStartGame, start: Box<StartGame>) {
        for k in 0..self.clients.len() {
            self.clients[k].ready = false;
            self.send(k, ServerPacketHeader::QueryStartgame, |w| query.write(w));
        }
        self.phase = Phase::Asking {
            until: self.now + QUERY_TIME,
            start,
        };
    }

    /// The submarine and the mode most have voted for.
    fn apply_lobby_votes(&mut self) {
        let status = self.vote_status();
        let most = |list: Option<Vec<(String, u8)>>| {
            let list = list?;
            let best = list.iter().map(|v| v.1).max()?;
            list.into_iter().find(|v| v.1 == best).map(|v| v.0)
        };
        let voted = status.subs.is_some();
        let subs = [most(status.subs), most(status.enemy_subs)];
        if self.duel_chosen() {
            if voted {
                self.apply_team_votes(subs);
            }
        } else if let [Some(name), _] = &subs
            && let Some(sub) = self.subs.by_name(name)
        {
            self.sub = sub.reference();
        }
        if let Some(mode) = most(status.modes) {
            self.settings
                .set(Setting::GameModeIdentifier, Value::Text(mode));
        }
    }

    /// The mission of the next round (`net-missions.md` §2).
    fn draw_mission(&self) -> Option<Arc<MissionPrefab>> {
        let difficulty = self.settings.number(Setting::SelectedLevelDifficulty);
        draw_mission(
            self.content.as_deref()?,
            &self.mission_types(),
            &self.seed,
            difficulty,
            self.duel_chosen(),
        )
    }

    fn round_start(&mut self, mode: &str, mission: Option<&MissionPrefab>) -> StartGame {
        let may_return = mission.is_none_or(allows_respawning);
        let s = &self.settings;
        // Some missions decide themselves how people come back.
        let forced = mission.and_then(|m| m.level.force_respawn_mode);
        let respawn_mode = forced.map_or_else(
            || {
                s.option(
                    Setting::RespawnMode,
                    &["None", "MidRound", "BetweenRounds", "Permadeath"],
                )
            },
            |mode| mode as u8,
        );
        let biome = s.text(Setting::Biome);
        let biome = if biome.eq_ignore_ascii_case("random") {
            String::new()
        } else {
            biome.to_owned()
        };
        StartGame {
            seed: self.rng.i32(1..1_000_000),
            mode: mode.to_owned(),
            settings: RoundSettings {
                respawn_allowed: may_return && respawn_mode != RespawnMode::BetweenRounds as u8,
                allow_disguises: s.on(Setting::AllowDisguises),
                allow_rewiring: s.on(Setting::AllowRewiring),
                allow_immediate_item_delivery: s.on(Setting::AllowImmediateItemDelivery),
                allow_friendly_fire: s.on(Setting::AllowFriendlyFire),
                allow_drag_and_drop_give: s.on(Setting::AllowDragAndDropGive),
                lock_all_default_wires: s.on(Setting::LockAllDefaultWires),
                allow_linking_wifi_to_chat: s.on(Setting::AllowLinkingWifiToChat),
                maximum_money_transfer_request: s.int(Setting::MaximumMoneyTransferRequest),
                respawn_mode,
                using_shuttle: s.on(Setting::UseRespawnShuttle)
                    && self.subs.find(&self.shuttle).is_some(),
                los_mode: s.option(Setting::LosMode, &["None", "Transparent", "Opaque"]),
                show_enemy_health_bars: s.option(
                    Setting::ShowEnemyHealthBars,
                    &["ShowAll", "BossHealthBarsOnly", "HideAll"],
                ),
                monsters_enabled: self.monsters_on(),
            },
            source: RoundSource::Single(SingleRound {
                level_seed: self.seed.clone(),
                difficulty: s.number(Setting::SelectedLevelDifficulty),
                biome,
                sub: self.sub.clone(),
                shuttle: self.shuttle.clone(),
                enemy_sub: self.enemy_of_the_round(),
                missions: mission.iter().map(|m| m.numeric_id).collect(),
                rules: LobbyRules::of(&self.settings),
            }),
            finalize: None,
            exchanges: None,
        }
    }

    /// How many of the clients play.
    #[must_use]
    pub fn player_count(&self) -> usize {
        self.players().len()
    }

    /// The clients that get a character when a round starts, and what they want.
    fn players(&self) -> Vec<(u8, Player)> {
        let spectating = self.settings.on(Setting::AllowSpectating);
        { self.clients.iter() }
            .filter(|c| !c.afk && !(c.spectate && (spectating || c.owner)))
            .map(|c| (c.id, c.player(self.court.judge.karma(c.id))))
            .collect()
    }

    /// How players come back in the round to be built.
    #[must_use]
    pub fn respawn_rules(&self) -> RespawnRules {
        RespawnRules {
            allowed: self.settings.is(Setting::RespawnMode, "MidRound"),
            interval: self.settings.number(Setting::RespawnInterval),
            min_ratio: self.settings.number(Setting::MinRespawnRatio),
            transport_time: self.settings.number(Setting::MaxTransportTime),
        }
    }

    fn step_phase(&mut self, round: Option<&mut BuiltRound>) {
        let now = self.now;
        if matches!(self.phase, Phase::Lobby) && self.waits_after_warning() {
            return;
        }
        match &mut self.phase {
            Phase::Lobby => self.maybe_start(),
            Phase::Asking { until, .. } => {
                let all = self.clients.iter().all(|c| c.ready || c.afk);
                // Somebody who is getting the submarine has some more time.
                let loading = self.files.count() > 0 && now < *until + DOWNLOAD_TIME;
                if (all || now >= *until)
                    && !loading
                    && let Phase::Asking { mut start, .. } =
                        std::mem::replace(&mut self.phase, Phase::Lobby)
                    && self.begin_campaign_round(&mut start)
                {
                    for k in 0..self.clients.len() {
                        self.send(k, ServerPacketHeader::Startgame, |w| start.write(w));
                    }
                    self.phase = Phase::Building(start.clone());
                    self.events.push_back(HostEvent::BuildRound(start));
                }
            }
            Phase::Building(_) => {}
            Phase::Round(_) => {
                if let Some(round) = round {
                    self.step_round(round);
                }
            }
        }
    }

    /// Starts by itself: when enough are ready, or when the time has come.
    fn maybe_start(&mut self) {
        let players = self.clients.iter().filter(|c| !c.afk).count();
        if players == 0 {
            self.restart_at = None;
            return;
        }
        if self.desk.next_start.is_some_and(|at| self.now >= at) && !self.preparing() {
            self.ask_to_start();
            return;
        }
        // A campaign has to be set up first.
        if self.campaign_mode() && self.desk.current.is_none() {
            return;
        }
        if self.settings.on(Setting::StartWhenClientsReady) {
            let yes = self
                .clients
                .iter()
                .filter(|c| !c.afk && c.votes.start_round)
                .count();
            let ratio = self.settings.number(Setting::StartWhenClientsReadyRatio);
            if yes as f32 / players as f32 >= ratio {
                self.ask_to_start();
                return;
            }
        }
        if self.settings.on(Setting::AutoRestart) {
            let interval = f64::from(self.settings.number(Setting::AutoRestartInterval));
            if self.restart_at.is_none() {
                self.restart_at = Some(self.now + interval);
                self.lobby_changed();
            }
            if self.restart_at.is_some_and(|at| self.now >= at) {
                self.restart_at = None;
                self.ask_to_start();
            }
        } else {
            self.restart_at = None;
        }
    }

    fn step_round(&mut self, built: &mut BuiltRound) {
        self.relay_speech(&mut built.sim);
        let now = self.now;
        let campaign = self.campaign_round();
        let players: Vec<(u8, Player)> = { 0..self.clients.len() }
            .filter(|&k| self.clients[k].in_game && !self.clients[k].spectate)
            .map(|k| {
                let karma = self.court.judge.karma(self.clients[k].id);
                let mut player = self.clients[k].player(karma);
                if campaign {
                    self.prospects(built, k, &mut player);
                }
                (self.clients[k].id, player)
            })
            .collect();
        let owner = self.clients.iter().find(|c| c.owner).map(|c| c.id);
        let restart = self.settings.on(Setting::AutoRestart);
        let choices = campaign.then(|| self.choices(built));
        let permadeath = campaign && self.permadeath();
        let anybody = self.clients.iter().any(|c| c.in_game);
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        if let Some(choices) = choices {
            running.round.set_choices(choices);
        }
        if running.round.is_due(now) {
            let reliefs = running.round.update(&mut built.sim, now, &players);
            for relief in reliefs {
                self.bring_back(built, relief);
            }
            if let Phase::Round(running) = &mut self.phase {
                running.round.tell(&mut built.sim, now);
            }
        }
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        let lost = running.round.check_clients(owner, now);
        let (down, somebody_down) = running.round.crew_down(&built.sim);
        // With permanent death all of the dead only watch.
        let down = down && (!players.is_empty() || (permadeath && anybody));
        let last_chance = !running.round.goes_on_without_crew();
        let hopeless = down && (restart || last_chance);
        let campaign_delay = self.crew_down_delay(down, somebody_down, last_chance);
        let sim = &mut built.sim;
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        let arrived = !campaign && running.round.at_destination(sim);
        let delay = if campaign {
            campaign_delay
        } else if arrived {
            Some(END_DELAYS[0])
        } else if hopeless && restart && !somebody_down {
            Some(END_DELAYS[1])
        } else if hopeless {
            Some(END_DELAYS[2])
        } else {
            None
        };
        let begins = delay.is_some() && running.ending.is_none();
        if begins && permadeath {
            // Those who still have a choice are asked now at the latest.
            running.round.tell_respawns();
        }
        let begins = begins && campaign && last_chance && !permadeath;
        running.ending = match (delay, running.ending) {
            (Some(d), Some((since, _))) => Some((since, d)),
            (Some(d), None) => Some((now, d)),
            (None, _) => None,
        };
        let over = running.ending.is_some_and(|(since, d)| now - since >= d);
        for (id, reason) in lost {
            if let Some(k) = self.clients.iter().position(|c| c.id == id) {
                self.throw_out(k, reason, "");
            }
        }
        if begins {
            let text = format!("CrewDeadNoRespawns~[time]={}", END_DELAYS[2]);
            self.tell_all(ChatMessageType::Server, &text, None);
        }
        if over {
            let why = if arrived {
                "the submarine has reached the end of the level"
            } else {
                "nobody is left standing"
            };
            self.log(&format!("The round is over: {why}."));
            self.end_round();
        }
    }

    /// Ends the round for everybody; one with missions after the next tick.
    pub fn end_round(&mut self) {
        match &self.phase {
            Phase::Round(_) if self.campaign_round() => self.desk.leave = Some(Leave::Abandon),
            // The missions and the traitor's task have an end of their own first.
            Phase::Round(r) if r.round.missions.any() || !self.traitors.active.is_empty() => {
                self.ending = true;
            }
            _ => self.finish_round(),
        }
    }

    /// Brings players back into the round.
    fn bring_back(&mut self, built: &mut BuiltRound, mut relief: Relief) {
        let campaign = self.campaign_round();
        if campaign {
            self.charge(built, &relief.waiting);
            self.recall(built, &mut relief.waiting);
        }
        let Phase::Round(mut running) = std::mem::replace(&mut self.phase, Phase::Lobby) else {
            return;
        };
        campaign_round::share_numbers(built, true);
        let new = running.round.dispatch(&mut built.sim, &relief);
        campaign_round::share_numbers(built, false);
        let content = Arc::clone(running.round.content());
        self.equip_guards(&mut built.sim, &content, &new);
        self.traitors_return(&relief.waiting);
        if campaign {
            self.seat(&running.round, built, &new);
        }
        self.phase = Phase::Round(running);
    }

    fn finish_round(&mut self) {
        self.ending = false;
        let Phase::Round(running) = std::mem::replace(&mut self.phase, Phase::Lobby) else {
            return;
        };
        self.end_message(EndGame {
            duration: running.round.duration() as f32,
            missions: running.round.missions.results().to_vec(),
            winning_team: running.round.missions.winner(),
            ..EndGame::default()
        });
        if self.settings.on(Setting::RandomizeSeed) {
            self.new_seed();
        }
        self.lobby_changed();
        self.court.judge.round_ended();
        self.log("Round ended.");
        self.events.push_back(HostEvent::RoundEnded);
    }

    fn end_message(&mut self, end: EndGame) {
        let end = EndGame {
            world_steps: -1,
            message: ROUND_ENDED.to_owned(),
            traitor: self.results.take(),
            ..end
        };
        for k in 0..self.clients.len() {
            self.send(k, ServerPacketHeader::Endgame, |w| end.write(w));
            let client = &mut self.clients[k];
            client.in_game = false;
            client.votes.end_round = false;
            client.votes.start_round = false;
            client.waits = None;
        }
        self.list_id = self.list_id.wrapping_add(1);
    }

    // ---- what the server sends ----

    fn ping(&mut self) {
        self.ping_data = (0..64).map(|_| self.rng.u8(33..126)).collect();
        self.ping_at = self.now;
        let mut request = vec![ServerPacketHeader::PingRequest.to_u8(), 64];
        request.extend_from_slice(&self.ping_data);
        let mut w = BitWriter::new();
        w.write_byte(ServerPacketHeader::ClientPings.to_u8());
        w.write_byte(u8::try_from(self.clients.len()).unwrap_or(u8::MAX));
        for client in &self.clients {
            w.write_byte(client.id);
            w.write_u16(client.ping);
        }
        let pings = w.finish();
        for client in &self.clients {
            for message in [&request, &pings] {
                self.peer.send(
                    client.who.endpoint,
                    message,
                    DeliveryMethod::Unreliable,
                    false,
                );
            }
        }
    }

    fn send_updates(&mut self, sim: Option<&Simulation>) {
        for k in 0..self.clients.len() {
            if self.clients[k].in_game
                && let Some(sim) = sim
            {
                self.send_ingame(k, sim);
            } else {
                self.send_lobby(k);
            }
        }
    }

    fn lobby_state(&self, k: usize) -> ServerLobbyState {
        let s = &self.settings;
        let client = &self.clients[k];
        let first = !client.initial_sent;
        let offered = || self.subs.offered();
        let hidden = offered()
            .enumerate()
            .filter(|(_, o)| {
                s.hidden_subs
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&o.info.name))
            })
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .collect();
        let settings = SettingsUpdate {
            play_style: s.play_style(),
            max_players: s.max_players(),
            has_password: !s.password.is_empty(),
            public: s.on(Setting::IsPublic),
            file_transfers: s.on(Setting::AllowFileTransfers),
            tick_rate: s.tick_rate(),
            extras: Some(Extras {
                cargo: s.extra_cargo.clone(),
                perks: numbers(&s.perks),
            }),
            hidden_subs: Some(hidden),
            full: Some(FullSettings {
                properties: s.properties(Setting::ALL.iter().copied()),
                monsters: self.monsters_on(),
                bans: client
                    .may(permission::BAN)
                    .then(|| (client.owner, self.bans().records(client.owner, today()))),
            }),
        };
        let mut block = BitWriter::new();
        settings.write(&mut block);
        let running = matches!(self.phase, Phase::Round(_));
        let mode = s.text(Setting::GameModeIdentifier);
        ServerLobbyState {
            update_id: self.lobby_id,
            settings: block.finish(),
            initial: first.then(|| InitialLobbyUpdate {
                session_id: client.id,
                subs: self.subs.for_clients(&self.packages),
                game_started: running,
                allow_spectating: s.on(Setting::AllowSpectating),
                allow_afk: s.on(Setting::AllowAFK),
                permadeath: s.is(Setting::RespawnMode, "Permadeath"),
                ironman: s.on(Setting::IronmanMode),
                permissions: client.permissions_block(),
            }),
            select_sub_name: self.sub.name.clone(),
            select_sub_hash: self.sub.hash.clone(),
            enemy_sub: { self.enemy.as_ref() }.map(|s| (s.name.clone(), s.hash.clone())),
            using_shuttle: s.on(Setting::UseRespawnShuttle),
            shuttle_name: self.shuttle.name.clone(),
            shuttle_hash: self.shuttle.hash.clone(),
            allow_sub_voting: s.is(Setting::SubSelectionMode, "Vote"),
            allow_mode_voting: s.is(Setting::ModeSelectionMode, "Vote"),
            voice_chat_enabled: s.on(Setting::VoiceChatEnabled),
            allow_spectating: s.on(Setting::AllowSpectating),
            allow_afk: s.on(Setting::AllowAFK),
            traitor_probability: s.number(Setting::TraitorProbability),
            traitor_danger_level: s.int(Setting::TraitorDangerLevel).clamp(1, 3),
            mission_types: self.mission_types(),
            mode_index: GAME_MODES
                .iter()
                .position(|m| m.eq_ignore_ascii_case(mode))
                .and_then(|i| u8::try_from(i).ok())
                .unwrap_or(0),
            level_seed: self.seed.clone(),
            level_difficulty: s.number(Setting::SelectedLevelDifficulty),
            bot_count: u8::try_from(s.int(Setting::BotCount)).unwrap_or(0),
            bot_spawn_fill: s.is(Setting::BotSpawnMode, "Fill"),
            auto_restart: s
                .on(Setting::AutoRestart)
                .then(|| self.restart_at.map_or(0.0, |at| (at - self.now) as f32)),
        }
    }

    fn send_lobby(&mut self, k: usize) {
        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, ServerUpdate::Lobby);
        table.start_new_segment(&w, ServerNetSegment::SyncIds);
        self.offer_setup(k);
        let first = !self.clients[k].initial_sent;
        let news = first || is_newer(self.lobby_id, self.clients[k].lobby_id);
        ServerLobbySyncIds {
            state: news.then(|| Box::new(self.lobby_state(k))),
            // The settings fill a packet; the campaign comes with the next update.
            campaign: if news { None } else { self.campaign_block(k) },
            last_chat: Some(self.clients[k].chat_taken),
        }
        .write(&mut w);
        if w.len_bytes() < MTU - 500 {
            self.write_list(k, &mut w, &mut table);
        }
        self.write_chat(k, &mut w, &mut table);
        table.finish(&mut w);
        let bytes = w.finish();
        let to = self.clients[k].who.endpoint;
        // What does not fit into a packet has to be cut up, which only the reliable channel does.
        if first || bytes.len() > MTU {
            self.peer.send(to, &bytes, DeliveryMethod::Reliable, true);
            self.clients[k].lobby_id = self.lobby_id;
        } else {
            self.peer
                .send(to, &bytes, DeliveryMethod::Unreliable, false);
        }
        if first {
            self.clients[k].initial_sent = true;
            let status = self.vote_status();
            self.send_vote_status(k, &status);
        }
    }

    fn write_list(
        &self,
        k: usize,
        w: &mut BitWriter,
        table: &mut SegmentTableWriter<ServerNetSegment>,
    ) {
        if !is_newer(self.list_id, self.clients[k].list_id) {
            return;
        }
        let round = self.round();
        table.start_new_segment(w, ServerNetSegment::ClientList);
        let sizes = if self.duel_chosen() || self.duel_runs() {
            self.team_sizes()
        } else {
            [self.clients.iter().filter(|c| !c.spectate).count(), 0]
        };
        let [team1_count, team2_count] = sizes.map(|n| u8::try_from(n).unwrap_or(u8::MAX));
        ClientListSegment {
            update_id: self.list_id,
            team1_count,
            team2_count,
            clients: self
                .clients
                .iter()
                .map(|c| ClientListEntry {
                    name: c.name.clone(),
                    preferred_job: c.preferred_job.clone(),
                    team_id: self.shown_team(c),
                    preferred_team: teams::shown(teams::wished(c)),
                    name_id: c.name_id,
                    account_id: { c.who.accounts.first() }.map(|a| a.as_str().to_owned()),
                    other_matching_ids: { c.who.accounts.iter().skip(1) }
                        .map(|a| a.as_str().to_owned())
                        .collect(),
                    session_id: c.id,
                    character_id: round
                        .and_then(|r| r.character(c.id))
                        .map_or(0, |character| character.0),
                    karma: self.shown_karma(c.id, k),
                    muted: c.muted,
                    in_game: c.in_game,
                    has_permissions: c.rights.flags != 0,
                    is_owner: c.owner,
                    is_downloading: self.files.busy_with(c.id),
                })
                .collect(),
        }
        .write(w);
    }

    fn write_chat(
        &self,
        k: usize,
        w: &mut BitWriter,
        table: &mut SegmentTableWriter<ServerNetSegment>,
    ) {
        for (i, message) in self.clients[k]
            .chat
            .iter()
            .take(MAX_CHAT_PER_UPDATE)
            .enumerate()
        {
            let size = message.text.len() + message.sender_name.len() + 24;
            if i > 0 && w.len_bytes() + size > MTU - 5 {
                break;
            }
            table.start_new_segment(w, ServerNetSegment::ChatMessage);
            if let Err(e) = message.write(w) {
                tracing::warn!("a chat message cannot be sent: {e}");
            }
        }
    }

    fn ingame_header(&self) -> ServerUpdate {
        let (duration, left) = match &self.phase {
            Phase::Round(r) => (
                r.round.duration(),
                r.ending.map_or(0.0, |(since, d)| since + d - self.now),
            ),
            _ => (0.0, 0.0),
        };
        ServerUpdate::Ingame {
            sending_time: self.now as f32,
            end_round_time_remaining: left as f32,
            server_round_duration: duration as f32,
        }
    }

    fn send_ingame(&mut self, k: usize, sim: &Simulation) {
        let header = self.ingame_header();
        let (to, id) = (self.clients[k].who.endpoint, self.clients[k].id);
        let mut w = BitWriter::new();
        let mut table = write_server_update(&mut w, header);
        table.start_new_segment(&w, ServerNetSegment::SyncIds);
        ServerIngameSyncIds {
            last_sent_chat_msg_id: self.clients[k].chat_taken,
            last_sent_entity_event_id: self.round().map_or(0, |r| r.taken(id)),
            campaign: self.campaign_block(k),
        }
        .write(&mut w);
        self.write_list(k, &mut w, &mut table);
        self.write_chat(k, &mut w, &mut table);
        let now = self.now;
        let Phase::Round(running) = &mut self.phase else {
            return;
        };
        running
            .round
            .write_positions(id, &mut w, &mut table, sim, now);
        table.finish(&mut w);
        self.peer
            .send(to, &w.finish(), DeliveryMethod::Unreliable, false);
        for segment in running.round.event_packets(id, sim, now, 24) {
            let mut w = BitWriter::new();
            let mut table = write_server_update(&mut w, header);
            match segment {
                EventSegment::New(batch) => {
                    table.start_new_segment(&w, ServerNetSegment::EntityEvent);
                    batch.write(&mut w);
                }
                EventSegment::Initial(initial) => {
                    table.start_new_segment(&w, ServerNetSegment::EntityEventInitial);
                    initial.write(&mut w);
                }
            }
            table.finish(&mut w);
            self.peer
                .send(to, &w.finish(), DeliveryMethod::Unreliable, false);
        }
    }
}

impl Client {
    /// The client has all messages up to `id`.
    fn heard(&mut self, id: u16) {
        if is_valid_ack(id, self.chat_received, self.chat_id) {
            self.chat_received = id;
        }
        let received = self.chat_received;
        self.chat.retain(|m| is_newer(m.net_state_id, received));
    }
}

/// How many wrong passwords are too many; `None` if nobody is banned for them.
fn password_attempts(settings: &ServerSettings) -> Option<i32> {
    settings
        .on(Setting::BanAfterWrongPassword)
        .then(|| settings.int(Setting::MaxPasswordRetriesBeforeBan))
}

/// How much a client may send over Steam's relay.
fn flood_limit(settings: &ServerSettings) -> Limit {
    Limit {
        on: settings.on(Setting::EnableDoSProtection),
        per_minute: settings.int(Setting::MaxPacketAmount),
        tick_rate: settings.int(Setting::TickRate),
    }
}

fn server_says(
    kind: ChatMessageType,
    text: &str,
    change_type: PlayerConnectionChangeType,
) -> ServerChatMessage {
    ServerChatMessage {
        net_state_id: 0,
        kind,
        change_type,
        text: text.to_owned(),
        sender_name: String::new(),
        sender_client_id: None,
        sender_entity_id: None,
        custom_color: None,
        icon_style: None,
        order: None,
    }
}

/// A name without what would break messages, and not too long.
fn clean_name(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '‖' | ':' | ';' | ',' | '<' | '>' | '/' | '\\' | '[' | ']'
            )
        })
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect()
}
