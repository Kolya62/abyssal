// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client's side of a multiplayer session: joining, the lobby, starting a round together with
//! the server, playing it and coming back to the lobby.
//!
//! Rules: ADR 0033, `docs/specs/net-lobby.md`, `docs/specs/net-round-start.md`.
//!
//! The session does not build rounds and does not step the simulation. It tells its owner what to
//! do ([`SessionEvent`]) and is told what was done ([`ClientSession::round_built`]); while a round
//! runs the owner passes the simulation to [`ClientSession::update`].

mod voice;

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;

use abyssal_sim::{EntityId, Simulation};

use crate::bitstream::{BitReader, BitWriter};
use crate::campaign::CampaignRequest;
use crate::campaign::clinic::ClinicNews;
use crate::campaign::crew::RecipeUnlocked;
use crate::campaign::fields::read_fields;
use crate::campaign::setup::{BackupList, SaveList};
use crate::chat::{ChatMessageType, ChatMode, ClientChatMessage, ServerChatMessage};
use crate::client_list::{ClientListEntry, ClientListSegment};
use crate::client_peer::{ClientConfig, ClientEvent, ClientPeer};
use crate::client_requests::Said;
use crate::client_round::ClientRound;
use crate::codec::{read_wire, write_wire};
use crate::duel::{LobbyRules, StartWarning};
use crate::error::{NetError, NetResult};
use crate::event_messages::write_answer;
use crate::files::{FileKind, FileMessage, FileNews, FileReceiver, FileRequest};
use crate::headers::{
    ClientNetSegment, ClientPacketHeader, DeliveryMethod, ServerNetSegment, ServerPacketHeader,
};
use crate::honours::{DebugValues, Growth};
use crate::ids::is_newer;
use crate::lobby::{ClientLobbySyncIds, LobbyPermissions, LobbySub, ServerLobbySyncIds};
use crate::netstruct::from_reader;
use crate::orders::NetOrder;
use crate::relay::client::Patience;
use crate::rights::Rights;
use crate::round_messages::{
    CharacterInfoUpdate, EndGame, NetCharacterInfo, QueryStartGame, RoundFinalize, RoundSource,
    StartGame, StartGameResponse, SubRef,
};
use crate::segment_table::read_segment_table;
use crate::server_settings::{BanRecord, ServerSettings, SettingsChange, SettingsUpdate};
use crate::structs::PeerDisconnect;
use crate::sub_list::{ListedSub, SubList};
use crate::transport::Datagram;
use crate::update::{ClientUpdate, ServerUpdate, read_server_update, write_client_update};
use crate::vote::{ClientVote, VoteStatus};

mod afterlife;
pub mod campaign;
mod campaign_people;
mod campaign_trade;
mod exchanges;
mod mods;
mod scripts;

pub use campaign::ClientCampaign;
pub use campaign_people::ReadyCheckView;
pub use campaign_trade::{OngoingVote, VoteResult};

/// The most bytes an update may have to go into one packet.
pub(crate) const MTU: usize = 1170;
/// The most chat messages in one update.
pub(crate) const MAX_CHAT_PER_UPDATE: usize = 10;
/// Seconds between requests for the finalize message.
const FINALIZE_RETRY: f64 = 2.0;
/// Updates a second until the server has told its rate.
const DEFAULT_TICK_RATE: i32 = 20;

/// Permission bits (`ClientPermissions`).
pub mod permission {
    /// Start and end rounds.
    pub const MANAGE_ROUND: u32 = 0x1;
    /// Kick players.
    pub const KICK: u32 = 0x2;
    /// Ban players.
    pub const BAN: u32 = 0x4;
    /// Lift bans.
    pub const UNBAN: u32 = 0x8;
    /// Choose the submarine and the shuttle.
    pub const SELECT_SUB: u32 = 0x10;
    /// Choose the game mode.
    pub const SELECT_MODE: u32 = 0x20;
    /// Manage the campaign.
    pub const MANAGE_CAMPAIGN: u32 = 0x40;
    /// Use console commands.
    pub const CONSOLE_COMMANDS: u32 = 0x80;
    /// See the server log.
    pub const SERVER_LOG: u32 = 0x100;
    /// Change the server settings.
    pub const MANAGE_SETTINGS: u32 = 0x200;
    /// Change permissions.
    pub const MANAGE_PERMISSIONS: u32 = 0x400;
    /// Karma does not touch them.
    pub const KARMA_IMMUNITY: u32 = 0x800;
    /// Move money that is not one's own, and set salaries.
    pub const MANAGE_MONEY: u32 = 0x1000;
    /// Sell what somebody carries.
    pub const SELL_INVENTORY_ITEMS: u32 = 0x2000;
    /// Sell what lies in the submarine.
    pub const SELL_SUB_ITEMS: u32 = 0x4000;
    /// Choose the destination and the missions.
    pub const MANAGE_MAP: u32 = 0x8000;
    /// Hire, rename and fire bots.
    pub const MANAGE_HIRES: u32 = 0x1_0000;
    /// Choose the talents of bots.
    pub const MANAGE_BOT_TALENTS: u32 = 0x2_0000;
    /// Never kicked for sending too much.
    pub const SPAM_IMMUNITY: u32 = 0x4_0000;
    /// Everything.
    pub const ALL: u32 = 0x7_FFFF;
}

/// What the player has chosen for themself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MyChoices {
    /// The name.
    pub name: String,
    /// The character: appearance and preferred jobs, best first.
    pub character: NetCharacterInfo,
    /// The preferred team in PvP (0 = none).
    pub team: u8,
    /// Only watch.
    pub spectate: bool,
    /// Away from the keyboard: rounds start without this client.
    pub afk: bool,
}

/// The lobby as the server describes it.
#[derive(Debug, Clone, Default)]
pub struct Lobby {
    /// This client's number.
    pub my_session_id: u8,
    /// The server settings (only those a client is told).
    pub settings: ServerSettings,
    /// The short form of the settings: play style, player limit, password.
    pub summary: SettingsUpdate,
    /// Per monster species whether it appears ([`FullSettings::monsters`]).
    pub monsters: Vec<bool>,
    /// Who is banned, if this client may see that.
    pub bans: Vec<BanRecord>,
    /// The submarines the server offers.
    pub subs: Vec<LobbySub>,
    /// The numbers of the hidden ones.
    pub hidden_subs: Vec<u16>,
    /// The chosen submarine.
    pub sub: SubRef,
    /// The other team's submarine.
    pub enemy_sub: Option<SubRef>,
    /// The respawn shuttle.
    pub shuttle: SubRef,
    /// Whether there is one.
    pub using_shuttle: bool,
    /// Players vote for the submarine.
    pub sub_voting: bool,
    /// Players vote for the mode.
    pub mode_voting: bool,
    /// The number of the mode in [`GAME_MODES`](crate::GAME_MODES).
    pub mode: u8,
    /// The types missions are drawn from.
    pub mission_types: Vec<String>,
    /// The level seed.
    pub level_seed: String,
    /// The difficulty.
    pub difficulty: f32,
    /// How many bots.
    pub bots: u8,
    /// Bots fill the crew up to that number instead of being added.
    pub bots_fill: bool,
    /// The chance of a traitor.
    pub traitor_probability: f32,
    /// How dangerous.
    pub traitor_danger: i32,
    /// Players may only watch.
    pub allow_spectating: bool,
    /// Players may be away.
    pub allow_afk: bool,
    /// Players can talk to each other.
    pub voice_chat: bool,
    /// Seconds until the round starts by itself.
    pub auto_restart: Option<f32>,
    /// A round is running.
    pub round_running: bool,
    /// The players.
    pub clients: Vec<ClientListEntry>,
    /// How many play in each of two teams.
    pub team_sizes: [u8; 2],
    /// Their round-trip times (ms) by session id.
    pub pings: HashMap<u8, u16>,
    /// Permissions by session id ([`permission`]).
    pub permissions: HashMap<u8, LobbyPermissions>,
    /// The votes.
    pub votes: VoteStatus,
}

impl Lobby {
    /// Whether this client may do `what` ([`permission`]).
    #[must_use]
    pub fn may(&self, what: u32) -> bool {
        self.permissions
            .get(&self.my_session_id)
            .is_some_and(|p| p.permissions & what == what)
    }

    /// The entry of this client in the list.
    #[must_use]
    pub fn me(&self) -> Option<&ClientListEntry> {
        self.clients
            .iter()
            .find(|c| c.session_id == self.my_session_id)
    }
}

/// Where the session stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// Connecting, or answering the server's questions.
    Joining,
    /// In the lobby.
    Lobby,
    /// The round is being built.
    Loading,
    /// The round is built and waits for the server's confirmation.
    Waiting,
    /// In the round.
    Round,
    /// The connection is gone.
    Closed,
}

/// What the owner of the session must know or do.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    /// The connection is up and the lobby is open.
    Joined,
    /// The server wants a password ([`ClientSession::send_password`]).
    PasswordRequired {
        /// How many wrong ones there were.
        retries: i32,
    },
    /// Something in the lobby changed.
    LobbyChanged,
    /// A chat message arrived.
    Chat(ServerChatMessage),
    /// Somebody speaks.
    Voice(crate::voice::SpokenVoice),
    /// The round begins soon, although some perks do not fit its submarine. Everybody may stop it
    /// ([`ClientSession::stop_start`]).
    StartWarned(Box<StartWarning>),
    /// Somebody has stopped it.
    StartStopped,
    /// A round starts: build it and call [`ClientSession::round_built`].
    BuildRound(Box<StartGame>),
    /// The server confirmed the round: it runs.
    RoundStarted,
    /// The round could not be joined; the session is back in the lobby.
    RoundFailed(String),
    /// The round ended; the session is back in the lobby.
    RoundEnded(EndGame),
    /// A file has come, or will not come.
    File(FileNews),
    /// The connection ended.
    Disconnected(PeerDisconnect),
    /// The player has earned an achievement.
    Honoured(String),
    /// A number Steam keeps of the player has grown.
    Grown(Growth),
    /// Cheats are on now: no achievements any more.
    CheatsOn,
    /// The server offers to begin a campaign or to go on with one of these
    /// ([`ClientSession::begin_campaign`]).
    SavesOffered(SaveList),
    /// The backups of one of them.
    Backups(BackupList),
    /// The campaign's save has come: read it ([`abyssal_world::session::GameSession::from_server`])
    /// and call [`ClientSession::campaign_loaded`].
    CampaignSave(std::sync::Arc<[u8]>),
    /// The campaign ([`ClientSession::campaign`]) has changed.
    CampaignChanged,
    /// This client may do other things than before ([`Lobby::permissions`]). The owner of the
    /// server is not told.
    RightsChanged,
    /// The bots of the crew or those who can be hired ([`ClientSession::crew_state`]) have changed.
    CrewChanged,
    /// The clinic says something.
    Clinic(Box<ClinicNews>),
    /// A vote of the crew ([`ClientSession::crew_vote`]) is over.
    VoteOver(Box<VoteResult>),
    /// The ready check ([`ClientSession::ready_check`]) is over: how many are ready, of how many.
    ReadyCheckOver([usize; 2]),
}

/// What the client's own round must match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltChecks {
    /// The submarine file's check value.
    pub sub: i32,
    /// The level's check values, in the order of the wire.
    pub level: [i32; crate::round_messages::LEVEL_CHECK_COUNT],
}

/// A client's session with a server.
#[derive(Debug)]
pub struct ClientSession<S: Datagram> {
    peer: ClientPeer<S>,
    phase: Phase,
    lobby: Lobby,
    /// This client runs the server.
    runs_server: bool,
    me: MyChoices,
    name_id: u16,
    subs: SubList,
    /// Received numbers, sent back in every update.
    lobby_id: u16,
    client_list_id: u16,
    chat_received: u16,
    /// Chat messages the server has not confirmed yet.
    chat_out: VecDeque<ClientChatMessage>,
    chat_out_id: u16,
    chat_taken: u16,
    /// Messages that arrived while the round was being built.
    held: Vec<Vec<u8>>,
    /// A round waits for what it is built from: the server's word on what the missions brought, the
    /// campaign's save.
    asking: Option<Box<StartGame>>,
    asking_since: f64,
    start: Option<Box<StartGame>>,
    checks: Option<BuiltChecks>,
    round: Option<ClientRound>,
    next_finalize: f64,
    next_update: f64,
    files: FileReceiver,
    mods: mods::Gate,
    voices: voice::Voices,
    events: VecDeque<SessionEvent>,
    campaign: Option<ClientCampaign>,
    /// Whether the server has offered its saved campaigns.
    saves_offer: campaign::SavesOffer,
    /// The crew's vote that runs, and what was heard of it since the last update.
    crew_vote: Option<OngoingVote>,
    vote_news: Vec<crate::campaign::votes::RunningVote>,
    /// The ready check that runs, or the last of the round.
    ready_check: Option<ReadyCheckView>,
    /// What the player has said after their character died: to wait for the next round, or not.
    waits: Option<bool>,
    exchanging: exchanges::Exchanging,
    /// The messages of scripts, if this machine runs any.
    scripts: Option<scripts::ScriptDesk>,
    /// Cheats are on, as far as the server has said.
    cheats: bool,
}

impl<S: Datagram> ClientSession<S> {
    /// A session that will join the server at `server`. `subs` are this machine's submarines.
    #[must_use]
    pub fn new(
        socket: S,
        server: SocketAddr,
        cfg: ClientConfig,
        me: MyChoices,
        subs: SubList,
    ) -> Self {
        let runs_server = cfg.owner_key.is_some();
        Self::with(ClientPeer::new(socket, server, cfg), runs_server, me, subs)
    }

    /// A session that will join the server of another player over Steam's relay.
    #[must_use]
    pub fn over_relay(
        steam: &abyssal_steam::Steam,
        host: abyssal_steam::SteamId,
        cfg: ClientConfig,
        me: MyChoices,
        subs: SubList,
    ) -> Self {
        Self::with(ClientPeer::over_relay(steam, host, cfg), false, me, subs)
    }

    /// Lets the player prove who they are to a server with an address. Before [`Self::start`].
    pub fn prove(&mut self, steam: &abyssal_steam::Steam) {
        self.peer.prove(steam);
    }

    fn with(peer: ClientPeer<S>, runs_server: bool, me: MyChoices, subs: SubList) -> Self {
        Self {
            runs_server,
            peer,
            phase: Phase::Joining,
            lobby: Lobby::default(),
            me,
            // What the player has chosen is news for the server.
            name_id: 1,
            subs,
            lobby_id: 0,
            client_list_id: 0,
            chat_received: 0,
            chat_out: VecDeque::new(),
            chat_out_id: 0,
            chat_taken: 0,
            held: Vec::new(),
            asking: None,
            asking_since: 0.0,
            start: None,
            checks: None,
            round: None,
            next_finalize: 0.0,
            next_update: 0.0,
            files: FileReceiver::default(),
            mods: mods::Gate::default(),
            voices: voice::Voices::default(),
            events: VecDeque::new(),
            campaign: None,
            saves_offer: campaign::SavesOffer::default(),
            crew_vote: None,
            vote_news: Vec::new(),
            ready_check: None,
            waits: None,
            exchanging: exchanges::Exchanging::default(),
            scripts: None,
            cheats: false,
        }
    }

    /// Starts connecting.
    pub fn start(&mut self) {
        self.peer.start();
    }

    /// Where the session stands.
    #[must_use]
    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    /// The lobby.
    #[must_use]
    pub fn lobby(&self) -> &Lobby {
        &self.lobby
    }

    /// What the player has chosen.
    #[must_use]
    pub fn choices(&self) -> &MyChoices {
        &self.me
    }

    /// This machine's submarines.
    #[must_use]
    pub fn subs(&self) -> &SubList {
        &self.subs
    }

    /// The round, while one runs.
    #[must_use]
    pub fn round(&self) -> Option<&ClientRound> {
        self.round.as_ref()
    }

    /// The round, while one runs.
    pub fn round_mut(&mut self) -> Option<&mut ClientRound> {
        self.round.as_mut()
    }

    /// The peer (round-trip time, content packages of the server).
    #[must_use]
    pub fn peer(&self) -> &ClientPeer<S> {
        &self.peer
    }

    /// The next thing the owner must know.
    pub fn poll_event(&mut self) -> Option<SessionEvent> {
        self.events.pop_front()
    }

    /// Answers [`SessionEvent::PasswordRequired`].
    pub fn send_password(&mut self, password: &str) {
        self.peer.send_password(password);
    }

    /// Changes what the player has chosen. The server hears of it with the next update.
    pub fn set_choices(&mut self, me: MyChoices) {
        if me == self.me {
            return;
        }
        let first_job = |me: &MyChoices| me.character.jobs.first().map(|j| j.job.clone());
        // The server looks at name, job and team only when this number has grown.
        if (&me.name, me.team) != (&self.me.name, self.me.team)
            || first_job(&me) != first_job(&self.me)
        {
            self.name_id = self.name_id.wrapping_add(1);
        }
        let character_changed =
            me.character != self.me.character || me.spectate != self.me.spectate;
        self.me = me;
        if character_changed && self.phase != Phase::Joining {
            let info = self.character_info();
            self.send(ClientPacketHeader::UpdateCharacterinfo, |w| info.write(w));
        }
    }

    /// Says something. It is repeated until the server has it.
    pub fn say(&mut self, text: &str, kind: ChatMessageType, mode: ChatMode) {
        self.chat_out_id = self.chat_out_id.wrapping_add(1);
        self.chat_out.push_back(ClientChatMessage {
            net_state_id: self.chat_out_id,
            kind,
            mode,
            text: text.to_owned(),
            order: None,
        });
    }

    /// Gives an order.
    fn give(&mut self, order: NetOrder) {
        self.chat_out_id = self.chat_out_id.wrapping_add(1);
        self.chat_out.push_back(ClientChatMessage {
            net_state_id: self.chat_out_id,
            kind: ChatMessageType::Order,
            mode: ChatMode::None,
            text: String::new(),
            order: Some(order),
        });
    }

    /// Votes.
    pub fn vote(&mut self, vote: &ClientVote) {
        let mut w = BitWriter::new();
        let mut table = write_client_update(&mut w, ClientUpdate::Lobby);
        table.start_new_segment(&w, ClientNetSegment::Vote);
        vote.write(&mut w);
        table.finish(&mut w);
        self.peer.send(&w.finish(), DeliveryMethod::Reliable, false);
    }

    /// Asks the server to do something this client has the permission for.
    pub fn command(&mut self, command: &ServerCommand) {
        self.send(ClientPacketHeader::ServerCommand, |w| command.write(w));
    }

    /// Asks the server for other disembark perks, by their numbers: those of the coalition and
    /// those of the separatists.
    pub fn choose_perks(&mut self, perks: &[Vec<u32>; 2]) {
        self.send(ClientPacketHeader::ServerSettingsPerks, |w| {
            for list in perks {
                w.write_var_u32(u32::try_from(list.len()).unwrap_or(0));
                for &perk in list {
                    w.write_u32(perk);
                }
            }
        });
    }

    /// Asks the server for other settings.
    pub fn change_settings(&mut self, change: &SettingsChange) {
        let mut change = change.clone();
        if change.has_properties() && change.cargo.is_none() {
            let extras = self.lobby.summary.extras.as_ref();
            change.cargo = extras.map(|e| e.cargo.clone());
        }
        self.send(ClientPacketHeader::ServerSettings, |w| change.write(w));
    }

    /// Asks to join the round that is running.
    pub fn join_round(&mut self) {
        let response = StartGameResponse {
            ready: true,
            afk: false,
            character: self.character_info(),
        };
        self.send(ClientPacketHeader::ResponseStartgame, |w| response.write(w));
    }

    /// Leaves the round (it goes on without this client).
    pub fn leave_round(&mut self) {
        self.send(ClientPacketHeader::EndroundSelf, |_| {});
        self.back_to_lobby();
    }

    /// Ends the session.
    pub fn leave(&mut self, now: f64) {
        self.peer.disconnect(now);
        self.phase = Phase::Closed;
    }

    /// The owner has built the round [`SessionEvent::BuildRound`] asked for.
    pub fn round_built(&mut self, mut round: ClientRound, checks: BuiltChecks) {
        if self.phase != Phase::Loading {
            return;
        }
        round.set_session_id(self.lobby.my_session_id);
        self.round = Some(round);
        self.checks = Some(checks);
        self.phase = Phase::Waiting;
        self.next_finalize = 0.0;
        let start = self.start.take();
        let finalize = start.as_ref().and_then(|s| s.finalize.clone());
        self.exchanging.built(start);
        if let Some(finalize) = finalize {
            self.finalize(&finalize);
        }
    }

    /// The owner could not build the round.
    pub fn round_failed(&mut self, why: String) {
        if matches!(self.phase, Phase::Loading | Phase::Waiting) {
            self.fail_round(why);
        }
    }

    /// Reads what has arrived and sends what is due. `sim` is the round's simulation, while there
    /// is one.
    pub fn update(&mut self, mut sim: Option<&mut Simulation>, now: f64) {
        self.peer.set_patience(match self.phase {
            Phase::Round => Patience::ROUND,
            // Nobody looks at messages while a round is built.
            Phase::Loading | Phase::Waiting => Patience::Endless,
            _ => Patience::LOBBY,
        });
        self.peer.update(now);
        while let Some(event) = self.peer.poll_event() {
            match event {
                ClientEvent::InitializationComplete => {
                    self.phase = Phase::Lobby;
                    self.mods.handshake_over();
                    self.events.push_back(SessionEvent::Joined);
                }
                ClientEvent::PasswordRequired { retries } => {
                    self.events
                        .push_back(SessionEvent::PasswordRequired { retries });
                }
                ClientEvent::Disconnected(packet) => {
                    self.phase = Phase::Closed;
                    self.round = None;
                    self.events.push_back(SessionEvent::Disconnected(packet));
                }
                ClientEvent::MessageReceived { payload } => {
                    self.receive(payload, sim.as_deref_mut(), now);
                }
            }
        }
        if self.phase == Phase::Round && !self.held.is_empty() {
            for payload in std::mem::take(&mut self.held) {
                self.receive(payload, sim.as_deref_mut(), now);
            }
        }
        self.follow_votes(now);
        self.ask_for_saves(now);
        if self.save_overdue(self.asking_since, now) {
            self.fail_round("campaignsavetransfer.timeout".to_owned());
        }
        let asking = { self.asking.as_ref() }.is_some_and(|s| s.finalize.is_none());
        self.follow_exchanges(now);
        let listens = self.exchanging.listens();
        if (self.phase == Phase::Waiting || asking) && !listens && now >= self.next_finalize {
            self.next_finalize = now + FINALIZE_RETRY;
            let header = [ClientPacketHeader::RequestStartgamefinalize.to_u8()];
            self.peer.send(&header, DeliveryMethod::Unreliable, false);
        }
        if let (Some(round), Some(sim)) = (self.round.as_mut(), sim.as_deref_mut()) {
            for said in round.take_said(sim) {
                match said {
                    Said::Line { text, radio: true } => {
                        self.say(&text, ChatMessageType::Default, ChatMode::Radio);
                    }
                    Said::Line { text, .. } => {
                        self.say(&text, ChatMessageType::Default, ChatMode::Local);
                    }
                    Said::Order(order) => self.give(order),
                }
            }
            for answer in sim.take_event_answers() {
                self.send(ClientPacketHeader::EventmanagerResponse, |w| {
                    write_answer(&answer, w);
                });
            }
        }
        if now >= self.next_update {
            let rate = match self.lobby.summary.tick_rate {
                // The server has not told its settings yet.
                0 => DEFAULT_TICK_RATE,
                rate => rate.max(1),
            };
            self.next_update = now + 1.0 / f64::from(rate);
            match (&self.phase, sim) {
                (Phase::Round, Some(sim)) => self.send_round_update(sim, now),
                (Phase::Loading | Phase::Waiting, _) if listens => self.send_listening_update(),
                (Phase::Lobby | Phase::Loading | Phase::Waiting, _) => self.send_lobby_update(),
                _ => {}
            }
        }
        self.send_voice(now);
    }

    fn send(&mut self, header: ClientPacketHeader, body: impl FnOnce(&mut BitWriter)) {
        let mut w = BitWriter::new();
        w.write_byte(header.to_u8());
        body(&mut w);
        self.peer.send(&w.finish(), DeliveryMethod::Reliable, false);
    }

    /// Stops the round the server has warned of ([`SessionEvent::StartWarned`]).
    pub fn stop_start(&mut self) {
        self.send(ClientPacketHeader::ResponseCancelStartgame, |_| {});
    }

    /// The submarines and the shuttle of the lobby this machine does not have.
    #[must_use]
    pub fn missing_subs(&self) -> Vec<SubRef> {
        let lobby = &self.lobby;
        let shuttle = lobby.using_shuttle.then_some(&lobby.shuttle);
        let mut missing: Vec<SubRef> = Vec::new();
        if self.waits_for_mods() {
            // They may be in the mods.
            return missing;
        }
        let wanted = std::iter::once(&lobby.sub).chain(shuttle);
        for sub in wanted.chain(lobby.enemy_sub.as_ref()) {
            let known = sub.name.is_empty() || self.subs.find(sub).is_some();
            if !known && !missing.contains(sub) {
                missing.push(sub.clone());
            }
        }
        missing
    }

    /// Asks the server for a submarine. It comes as a [`SessionEvent::File`].
    pub fn request_sub(&mut self, sub: &SubRef) {
        let request = FileRequest::Want {
            kind: FileKind::Submarine,
            what: Some((sub.name.clone(), sub.hash.clone())),
        };
        self.send(ClientPacketHeader::FileRequest, |w| request.write(w));
    }

    /// This machine has got another submarine.
    pub fn add_sub(&mut self, sub: ListedSub) {
        self.subs.add(sub);
        self.events.push_back(SessionEvent::LobbyChanged);
    }

    /// The file that is coming: its name on the server, the bytes that are here and its size.
    #[must_use]
    pub fn download(&self) -> Option<(&str, usize, usize)> {
        self.files.current()
    }

    /// Stops the download that is shown.
    pub fn cancel_download(&mut self) {
        if let Some(request) = self.files.cancel() {
            self.send(ClientPacketHeader::FileRequest, |w| request.write(w));
        }
    }

    fn take_file(&mut self, message: FileMessage, now: f64) {
        let mut answers = Vec::new();
        self.files.refuse_saves = self.waits_for_mods();
        let news = self.files.take(message, now, &mut answers);
        for (answer, reliable) in answers {
            let mut w = BitWriter::new();
            w.write_byte(ClientPacketHeader::FileRequest.to_u8());
            answer.write(&mut w);
            let delivery = if reliable {
                DeliveryMethod::Reliable
            } else {
                DeliveryMethod::Unreliable
            };
            self.peer.send(&w.finish(), delivery, false);
        }
        if let Some(news) = news.and_then(|n| self.take_save(n)) {
            self.events.push_back(SessionEvent::File(news));
        }
    }

    fn character_info(&self) -> CharacterInfoUpdate {
        CharacterInfoUpdate {
            spectate_only: self.me.spectate,
            campaign_character_discarded: self.character_given_up(),
            info: Some(NetCharacterInfo {
                new_name: String::new(),
                ..self.me.character.clone()
            }),
        }
    }

    fn receive(&mut self, payload: Vec<u8>, sim: Option<&mut Simulation>, now: f64) {
        if payload.first() == Some(&crate::script_messages::SERVER_HEADER) {
            // Whatever the round is at: numbers of names count at once, messages wait.
            self.read_script(payload);
            return;
        }
        let Some(header) = payload
            .first()
            .and_then(|&b| ServerPacketHeader::from_u8(b).ok())
        else {
            tracing::debug!("a message with an unknown header");
            return;
        };
        use ServerPacketHeader as H;
        if self.too_early(header) {
            return;
        }
        let building = matches!(self.phase, Phase::Loading | Phase::Waiting);
        if building
            && !matches!(
                header,
                H::Startgamefinalize
                    | H::Endgame
                    | H::PingRequest
                    | H::FileTransfer
                    | H::Voice
                    | H::Achievement
                    | H::AchievementStat
                    | H::DebugValues
            )
        {
            // The server is already ahead; its news makes sense once the round exists.
            self.overhear(&payload);
            self.held.push(payload);
            return;
        }
        if let Err(e) = self.read(header, &payload, sim, now) {
            tracing::warn!("a broken {header:?} message: {e}");
        }
    }

    fn read(
        &mut self,
        header: ServerPacketHeader,
        payload: &[u8],
        sim: Option<&mut Simulation>,
        now: f64,
    ) -> NetResult<()> {
        use ServerPacketHeader as H;
        let mut r = BitReader::new(payload);
        match header {
            H::UpdateLobby => self.read_lobby(&mut r)?,
            H::UpdateIngame => self.read_round_update(&mut r, sim, now)?,
            H::PingRequest => {
                let mut answer = payload.to_vec();
                answer[0] = ClientPacketHeader::PingResponse.to_u8();
                self.peer.send(&answer, DeliveryMethod::Unreliable, false);
            }
            H::FileTransfer => {
                r.read_byte()?;
                let message = FileMessage::read(&mut r)?;
                self.take_file(message, now);
            }
            H::Voice => {
                r.read_byte()?;
                self.read_voice(&mut r, now)?;
            }
            H::ClientPings => {
                r.read_byte()?;
                for _ in 0..r.read_byte()? {
                    let id = r.read_byte()?;
                    let ping = r.read_u16()?;
                    self.lobby.pings.insert(id, ping);
                }
            }
            H::Permissions => {
                r.read_byte()?;
                let p = LobbyPermissions::read(&mut r)?;
                self.take_rights(p);
                self.events.push_back(SessionEvent::LobbyChanged);
            }
            H::WarnStartgame => {
                r.read_byte()?;
                let warning = from_reader::<StartWarning>(&mut r)?;
                self.events
                    .push_back(SessionEvent::StartWarned(Box::new(warning)));
            }
            H::CancelStartgame => self.events.push_back(SessionEvent::StartStopped),
            H::QueryStartgame => {
                r.read_byte()?;
                let query = QueryStartGame::read(&mut r)?;
                let have = |sub: &SubRef| self.subs.find(sub).is_some();
                let response = StartGameResponse {
                    ready: if query.campaign_id == 0 {
                        have(&query.sub)
                            && have(&query.shuttle)
                            && query.enemy_sub.as_ref().is_none_or(have)
                    } else {
                        self.campaign.as_ref().is_some_and(|c| c.matches(&query))
                    },
                    afk: self.me.afk && self.lobby.allow_afk,
                    character: self.character_info(),
                };
                self.send(ClientPacketHeader::ResponseStartgame, |w| response.write(w));
            }
            H::Startgame => {
                r.read_byte()?;
                let mut start = Box::new(StartGame::read(&mut r)?);
                if let RoundSource::Single(round) = &mut start.source {
                    round.rules = LobbyRules::of(&self.lobby.settings);
                    if let Some(extras) = &self.lobby.summary.extras {
                        round.rules.perks.clone_from(&extras.perks);
                    }
                }
                self.lobby.round_running = true;
                if self.me.afk && self.lobby.allow_afk {
                    self.events.push_back(SessionEvent::LobbyChanged);
                    return Ok(());
                }
                self.phase = Phase::Loading;
                self.round = None;
                self.exchanging.clear();
                let possible = self.begin_campaign_round(&start);
                self.asking = Some(start);
                (self.asking_since, self.next_finalize) = (now, now);
                match possible {
                    Ok(()) => self.build_when_ready(),
                    Err(why) => self.fail_round(why),
                }
            }
            H::Startgamefinalize => {
                if self.phase == Phase::Waiting {
                    r.read_byte()?;
                    let finalize = RoundFinalize::read(&mut r)?;
                    self.finalize(&finalize);
                } else if let Some(start) =
                    { self.asking.as_mut() }.filter(|s| s.finalize.is_none())
                {
                    r.read_byte()?;
                    let finalize = RoundFinalize::read(&mut r)?;
                    if start.round_number() != finalize.round_id {
                        // Another round has begun; its own start message comes too.
                        return Ok(());
                    }
                    start.finalize = Some(finalize);
                    // It says how the missions stand by now.
                    let old = ServerPacketHeader::Mission.to_u8();
                    self.held.retain(|m| m.first() != Some(&old));
                    self.build_when_ready();
                }
            }
            H::Mission => {
                r.read_byte()?;
                if let Some(round) = &mut self.round {
                    round.read_mission(&mut r)?;
                }
            }
            H::Eventaction => {
                r.read_byte()?;
                if let (Some(round), Some(sim)) = (&mut self.round, sim) {
                    round.read_event_action(&mut r, sim)?;
                }
            }
            H::TraitorMessage => {
                // What it says of the task the events tell in words.
                let own = self.round.as_ref().and_then(|r| r.own());
                match (own, sim) {
                    (Some(own), Some(sim)) => sim.set_traitor(own, true),
                    _ => tracing::debug!("a traitor's news without a character"),
                }
            }
            H::CampaignSetupInfo => self.read_saves(&mut r)?,
            H::Money => self.read_money(&mut r)?,
            H::Unlockrecipe => {
                r.read_byte()?;
                let recipe: RecipeUnlocked = read_wire(&mut r)?;
                if let Some(sim) = sim {
                    sim.told_recipe(&recipe.item);
                }
            }
            H::Crew => self.read_crew(&mut r)?,
            H::Medical => self.read_clinic(&mut r)?,
            H::ReadyCheck => self.read_ready_check(&mut r, now)?,
            H::Stores => self.read_stores(&mut r)?,
            H::StoreChangesRejected => self.read_rejection(&mut r)?,
            H::Achievement => {
                r.read_byte()?;
                self.events
                    .push_back(SessionEvent::Honoured(r.read_string()?));
            }
            H::AchievementStat => {
                r.read_byte()?;
                self.events
                    .push_back(SessionEvent::Grown(read_fields(&mut r)?));
            }
            H::DebugValues => {
                r.read_byte()?;
                let values = DebugValues::read(&mut r)?;
                if values.cheats && !self.cheats {
                    self.events.push_back(SessionEvent::CheatsOn);
                }
                self.cheats = values.cheats;
            }
            H::SendBackupIndices => self.read_backups(&mut r)?,
            H::Endgame => {
                r.read_byte()?;
                let end = EndGame::read(&mut r)?;
                self.back_to_lobby();
                self.lobby.round_running = false;
                self.events.push_back(SessionEvent::RoundEnded(end));
            }
            other => tracing::debug!("the server sent {other:?}, which is not handled"),
        }
        Ok(())
    }

    /// Has the round built that begins, if everything it is built from is there: where the
    /// shuttle's entities begin depends on what the missions brought, and a campaign's level is in
    /// its save.
    fn build_when_ready(&mut self) {
        let ready = |s: &mut Box<StartGame>| s.finalize.is_some() || !s.needs_finalize();
        let Some(start) = self.asking.take_if(ready) else {
            return;
        };
        if !self.has_save_for(&start) {
            self.asking = Some(start);
            return;
        }
        self.start = Some(start.clone());
        self.events.push_back(SessionEvent::BuildRound(start));
    }

    fn finalize(&mut self, finalize: &RoundFinalize) {
        let Some(checks) = self.checks.take() else {
            return;
        };
        if finalize.sub_check != checks.sub {
            self.fail_round(format!(
                "the submarine is not the server's (check value {} instead of {})",
                checks.sub, finalize.sub_check
            ));
            return;
        }
        if let Some(stage) =
            (0..checks.level.len()).find(|&i| checks.level[i] != finalize.level_checks[i])
        {
            self.fail_round(format!(
                "the level is not the server's (stage {stage}: {:#x} instead of {:#x})",
                checks.level[stage], finalize.level_checks[stage]
            ));
            return;
        }
        if !self.listen_for_exchanges(finalize) {
            self.enter_round();
        }
    }

    fn enter_round(&mut self) {
        self.phase = Phase::Round;
        self.start = None;
        self.exchanging.clear();
        if let Some(campaign) = &mut self.campaign {
            campaign.enter_round();
        }
        self.events.push_back(SessionEvent::RoundStarted);
    }

    fn fail_round(&mut self, why: String) {
        tracing::error!("cannot join the round: {why}");
        self.send(ClientPacketHeader::EndroundSelf, |_| {});
        self.back_to_lobby();
        self.events.push_back(SessionEvent::RoundFailed(why));
    }

    fn back_to_lobby(&mut self) {
        self.phase = Phase::Lobby;
        self.round = None;
        if let Some(campaign) = &mut self.campaign {
            campaign.leave_round();
        }
        self.asking = None;
        self.start = None;
        self.checks = None;
        self.ready_check = None;
        self.forget_death();
        self.exchanging.clear();
        for payload in std::mem::take(&mut self.held) {
            // Lobby news still counts; the round's is void.
            if payload.first() != Some(&ServerPacketHeader::UpdateIngame.to_u8()) {
                self.receive(payload, None, 0.0);
            }
        }
    }

    fn read_lobby(&mut self, r: &mut BitReader) -> NetResult<()> {
        read_server_update(r)?;
        for entry in read_segment_table::<ServerNetSegment>(r)? {
            r.set_bit_position(entry.start_bit);
            match entry.id {
                ServerNetSegment::SyncIds => {
                    let sync = ServerLobbySyncIds::read(r)?;
                    if let Some(id) = sync.last_chat {
                        self.chat_confirmed(id);
                    }
                    if let Some(state) = sync.state {
                        self.take_lobby_state(*state);
                        self.check_campaign_mode();
                    }
                    self.take_campaign(sync.campaign);
                }
                ServerNetSegment::ClientList => self.read_client_list(r)?,
                ServerNetSegment::ChatMessage => self.read_chat(r, None)?,
                ServerNetSegment::Vote => {
                    self.take_votes(VoteStatus::read(r)?);
                    self.events.push_back(SessionEvent::LobbyChanged);
                }
                other => {
                    return Err(NetError::Malformed(format!(
                        "a lobby update with {other:?}"
                    )));
                }
            }
        }
        Ok(())
    }

    fn take_lobby_state(&mut self, state: crate::lobby::ServerLobbyState) {
        // An older state may arrive late.
        if !is_newer(state.update_id, self.lobby_id) && state.initial.is_none() {
            return;
        }
        self.lobby_id = state.update_id;
        let lobby = &mut self.lobby;
        match SettingsUpdate::read(&mut BitReader::new(&state.settings)) {
            Ok(mut update) => {
                if let Some(full) = update.full.take() {
                    lobby.settings.apply(&full.properties);
                    lobby.monsters = full.monsters;
                    lobby.bans = full.bans.map(|b| b.1).unwrap_or_default();
                }
                if let Some(hidden) = update.hidden_subs.take() {
                    lobby.hidden_subs = hidden;
                }
                let extras = update.extras.take().or(lobby.summary.extras.take());
                lobby.summary = SettingsUpdate { extras, ..update };
            }
            Err(e) => tracing::warn!("the server settings cannot be read: {e}"),
        }
        let mut rights = None;
        if let Some(initial) = state.initial {
            lobby.my_session_id = initial.session_id;
            lobby.subs = initial.subs;
            lobby.round_running = initial.game_started;
            rights = Some(initial.permissions);
        }
        lobby.sub = SubRef {
            name: state.select_sub_name,
            hash: state.select_sub_hash,
        };
        lobby.enemy_sub = state.enemy_sub.map(|(name, hash)| SubRef { name, hash });
        lobby.using_shuttle = state.using_shuttle;
        lobby.shuttle = SubRef {
            name: state.shuttle_name,
            hash: state.shuttle_hash,
        };
        lobby.sub_voting = state.allow_sub_voting;
        lobby.mode_voting = state.allow_mode_voting;
        lobby.allow_spectating = state.allow_spectating;
        lobby.allow_afk = state.allow_afk;
        lobby.voice_chat = state.voice_chat_enabled;
        lobby.traitor_probability = state.traitor_probability;
        lobby.traitor_danger = state.traitor_danger_level;
        lobby.mission_types = state.mission_types;
        lobby.mode = state.mode_index;
        lobby.level_seed = state.level_seed;
        lobby.difficulty = state.level_difficulty;
        lobby.bots = state.bot_count;
        lobby.bots_fill = state.bot_spawn_fill;
        lobby.auto_restart = state.auto_restart;
        if let Some(rights) = rights {
            self.take_rights(rights);
        }
        self.events.push_back(SessionEvent::LobbyChanged);
    }

    /// Somebody's rights as the server says.
    fn take_rights(&mut self, now: LobbyPermissions) {
        let mine = now.session_id == self.lobby.my_session_id;
        let of = |p: &LobbyPermissions| Rights::new(p.permissions, &p.console_commands);
        let new = of(&now);
        let old = self.lobby.permissions.insert(now.session_id, now);
        let old = old.as_ref().map(of).unwrap_or_default();
        if mine && !self.runs_server && old != new {
            self.events.push_back(SessionEvent::RightsChanged);
        }
    }

    fn read_client_list(&mut self, r: &mut BitReader) -> NetResult<()> {
        let list = ClientListSegment::read(r)?;
        if !is_newer(list.update_id, self.client_list_id) {
            return Ok(());
        }
        self.client_list_id = list.update_id;
        let lobby = &mut self.lobby;
        let mine = lobby.my_session_id;
        let wish = |clients: &[ClientListEntry]| {
            let me = clients.iter().find(|c| c.session_id == mine);
            me.map(|c| c.preferred_team)
        };
        let before = wish(&lobby.clients);
        lobby.clients = list.clients;
        lobby.team_sizes = [list.team1_count, list.team2_count];
        // The server has moved the player to the other team.
        let now = wish(&lobby.clients);
        if let Some(team) = now.filter(|_| before.is_some() && before != now) {
            self.me.team = team as u8;
        }
        let here = |id: &u8| lobby.clients.iter().any(|c| c.session_id == *id);
        lobby.pings.retain(|id, _| here(id));
        // Somebody else may get the number.
        lobby.permissions.retain(|id, _| *id == mine || here(id));
        self.events.push_back(SessionEvent::LobbyChanged);
        Ok(())
    }

    fn read_chat(&mut self, r: &mut BitReader, sim: Option<&mut Simulation>) -> NetResult<()> {
        let message = ServerChatMessage::read(r)?;
        // Messages are repeated until confirmed.
        if is_newer(message.net_state_id, self.chat_received) {
            self.chat_received = message.net_state_id;
            if let (Some(order), Some(sim)) = (&message.order, sim) {
                let giver = message.sender_entity_id.map(EntityId);
                match order.order(giver, &sim.order_prefabs()) {
                    Some((to, order)) => {
                        sim.as_told(|sim| sim.net_order(to, order));
                    }
                    None => tracing::warn!("the order \"{}\" is not known here", order.order),
                }
            }
            self.events.push_back(SessionEvent::Chat(message));
        }
        Ok(())
    }

    fn chat_confirmed(&mut self, id: u16) {
        self.chat_taken = id;
        while self
            .chat_out
            .front()
            .is_some_and(|m| !is_newer(m.net_state_id, id))
        {
            self.chat_out.pop_front();
        }
    }

    fn read_round_update(
        &mut self,
        r: &mut BitReader,
        sim: Option<&mut Simulation>,
        now: f64,
    ) -> NetResult<()> {
        let ServerUpdate::Ingame {
            sending_time,
            server_round_duration,
            end_round_time_remaining,
            ..
        } = read_server_update(r)?
        else {
            return Ok(());
        };
        let (Some(round), Some(sim)) = (self.round.as_mut(), sim) else {
            return Ok(());
        };
        round.heard(
            sending_time,
            [server_round_duration, end_round_time_remaining],
            now,
        );
        let entries = read_segment_table::<ServerNetSegment>(r)?;
        for entry in entries {
            r.set_bit_position(entry.start_bit);
            match entry.id {
                ServerNetSegment::SyncIds => {
                    let sync = crate::replication::ServerIngameSyncIds::read(r)?;
                    self.chat_confirmed(sync.last_sent_chat_msg_id);
                    if let Some(round) = self.round.as_mut() {
                        round.events_taken(sync.last_sent_entity_event_id);
                    }
                    self.take_campaign(sync.campaign);
                }
                ServerNetSegment::ClientList => self.read_client_list(r)?,
                ServerNetSegment::ChatMessage => self.read_chat(r, Some(sim))?,
                ServerNetSegment::Vote => self.take_votes(VoteStatus::read(r)?),
                ServerNetSegment::EntityPosition
                | ServerNetSegment::EntityEvent
                | ServerNetSegment::EntityEventInitial => {
                    if let Some(round) = self.round.as_mut() {
                        round.read_segment(entry.id, r, sim)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn send_lobby_update(&mut self) {
        let mut w = BitWriter::new();
        let mut table = write_client_update(&mut w, ClientUpdate::Lobby);
        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        ClientLobbySyncIds {
            lobby_update_id: self.lobby_id,
            chat_last_id: self.chat_received,
            last_client_list_update_id: self.client_list_id,
            afk_selected: self.me.afk,
            name_id: self.name_id,
            name: self.me.name.clone(),
            preferred_job: self
                .me
                .character
                .jobs
                .first()
                .map(|j| j.job.clone())
                .unwrap_or_default(),
            team_preference: self.me.team,
            campaign: self.campaign_sync(),
        }
        .write(&mut w);
        self.write_chat(&mut w, &mut table);
        table.finish(&mut w);
        self.peer
            .send(&w.finish(), DeliveryMethod::Unreliable, false);
    }

    fn send_round_update(&mut self, sim: &mut Simulation, now: f64) {
        let campaign = self.campaign_sync();
        let Some(round) = self.round.as_mut() else {
            return;
        };
        let mut w = BitWriter::new();
        let mut table = write_client_update(
            &mut w,
            ClientUpdate::Ingame {
                mid_round_syncing_done: round.synced(),
            },
        );
        table.start_new_segment(&w, ClientNetSegment::SyncIds);
        crate::replication::ClientIngameSyncIds {
            chat_last_id: self.chat_received,
            entity_event_last_received_id: round.received(),
            last_client_list_update_id: self.client_list_id,
            campaign,
        }
        .write(&mut w);
        round.write(&mut w, &mut table, sim, now);
        self.write_chat(&mut w, &mut table);
        table.finish(&mut w);
        self.peer
            .send(&w.finish(), DeliveryMethod::Unreliable, false);
    }

    fn write_chat(
        &self,
        w: &mut BitWriter,
        table: &mut crate::segment_table::SegmentTableWriter<ClientNetSegment>,
    ) {
        for message in self.chat_out.iter().take(MAX_CHAT_PER_UPDATE) {
            if w.len_bytes() + message.text.len() + 8 > MTU - 5 {
                break;
            }
            table.start_new_segment(w, ClientNetSegment::ChatMessage);
            if let Err(e) = message.write(w) {
                tracing::warn!("a chat message cannot be sent: {e}");
            }
        }
    }
}

/// What a client with the permission can tell the server to do (`ServerCommand`).
#[derive(Debug, Clone, PartialEq)]
pub enum ServerCommand {
    /// Start a round.
    StartRound {
        /// Go on with the campaign.
        continue_campaign: bool,
    },
    /// End the round.
    EndRound {
        /// Save the campaign.
        save: bool,
        /// Leave the campaign.
        quit_campaign: bool,
    },
    /// Kick a player.
    Kick {
        /// The name.
        name: String,
        /// Why.
        reason: String,
    },
    /// Ban a player.
    Ban {
        /// The name.
        name: String,
        /// Why.
        reason: String,
        /// For how many seconds (0 = for good).
        seconds: f64,
    },
    /// Lift a ban.
    Unban {
        /// The player's name, or the address.
        who: String,
        /// It is a name.
        by_name: bool,
    },
    /// Give the player with the session number of the block other rights.
    SetRights(LobbyPermissions),
    /// Choose a submarine.
    SelectSub {
        /// For what.
        role: SubRole,
        /// Its hash.
        hash: String,
    },
    /// Choose the game mode by its number.
    SelectMode(u16),
    /// Change the campaign.
    Campaign(Box<CampaignRequest>),
    /// Run a console command on the server, e.g. `mute "Name"`.
    Console {
        /// The command and its arguments.
        line: String,
        /// Where the mouse is (world px): some commands act there.
        cursor: [f32; 2],
    },
}

/// What a submarine is chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubRole {
    /// The respawn shuttle.
    Shuttle = 0,
    /// The players' submarine.
    Sub = 1,
    /// The other team's submarine.
    EnemySub = 2,
}

impl ServerCommand {
    /// The permission it needs, which is also its number on the wire.
    #[must_use]
    pub fn permission(&self) -> u32 {
        match self {
            Self::StartRound { .. } | Self::EndRound { .. } => permission::MANAGE_ROUND,
            Self::Kick { .. } => permission::KICK,
            Self::Ban { .. } => permission::BAN,
            Self::Unban { .. } => permission::UNBAN,
            Self::SetRights(_) => permission::MANAGE_PERMISSIONS,
            Self::SelectSub { .. } => permission::SELECT_SUB,
            Self::SelectMode(_) => permission::SELECT_MODE,
            Self::Campaign(_) => permission::MANAGE_CAMPAIGN,
            Self::Console { .. } => permission::CONSOLE_COMMANDS,
        }
    }

    /// Writes the command.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_u16(self.permission() as u16);
        match self {
            Self::StartRound { continue_campaign } => {
                w.write_bool(false);
                w.write_bool(*continue_campaign);
            }
            Self::EndRound {
                save,
                quit_campaign,
            } => {
                w.write_bool(true);
                w.write_bool(*save);
                w.write_bool(*quit_campaign);
            }
            Self::Kick { name, reason } => {
                w.write_string(name);
                w.write_string(reason);
            }
            Self::Ban {
                name,
                reason,
                seconds,
            } => {
                w.write_string(name);
                w.write_string(reason);
                w.write_f64(*seconds);
            }
            Self::Unban { who, by_name } => {
                w.write_bool(*by_name);
                w.write_pad_bits();
                w.write_string(who);
            }
            Self::SetRights(block) => block.write(w),
            Self::SelectSub { role, hash } => {
                w.write_byte(*role as u8);
                w.write_string(hash);
            }
            Self::SelectMode(mode) => w.write_u16(*mode),
            Self::Campaign(request) => write_wire(request.as_ref(), w),
            Self::Console { line, cursor } => {
                w.write_string(line);
                w.write_f32(cursor[0]);
                w.write_f32(cursor[1]);
            }
        }
        w.write_pad_bits();
    }

    /// Reads a command.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let command = match u32::from(r.read_u16()?) {
            permission::MANAGE_ROUND => {
                if r.read_bool()? {
                    Self::EndRound {
                        save: r.read_bool()?,
                        quit_campaign: r.read_bool()?,
                    }
                } else {
                    Self::StartRound {
                        continue_campaign: r.read_bool()?,
                    }
                }
            }
            permission::KICK => Self::Kick {
                name: r.read_string()?,
                reason: r.read_string()?,
            },
            permission::BAN => Self::Ban {
                name: r.read_string()?,
                reason: r.read_string()?,
                seconds: r.read_f64()?,
            },
            permission::UNBAN => {
                let by_name = r.read_bool()?;
                r.read_pad_bits();
                Self::Unban {
                    who: r.read_string()?,
                    by_name,
                }
            }
            permission::MANAGE_PERMISSIONS => Self::SetRights(LobbyPermissions::read(r)?),
            permission::SELECT_SUB => Self::SelectSub {
                role: match r.read_byte()? {
                    0 => SubRole::Shuttle,
                    1 => SubRole::Sub,
                    2 => SubRole::EnemySub,
                    n => return Err(NetError::Malformed(format!("no submarine role {n}"))),
                },
                hash: r.read_string()?,
            },
            permission::SELECT_MODE => Self::SelectMode(r.read_u16()?),
            permission::MANAGE_CAMPAIGN => Self::Campaign(Box::new(read_wire(r)?)),
            permission::CONSOLE_COMMANDS => Self::Console {
                line: r.read_string()?,
                cursor: [r.read_f32()?, r.read_f32()?],
            },
            other => {
                return Err(NetError::Malformed(format!(
                    "a server command {other:#x} is not known"
                )));
            }
        };
        r.read_pad_bits();
        Ok(command)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_round_trip() {
        for command in [
            ServerCommand::StartRound {
                continue_campaign: false,
            },
            ServerCommand::EndRound {
                save: true,
                quit_campaign: false,
            },
            ServerCommand::Kick {
                name: "A".to_owned(),
                reason: String::new(),
            },
            ServerCommand::Ban {
                name: "A".to_owned(),
                reason: "b".to_owned(),
                seconds: 60.0,
            },
            ServerCommand::Unban {
                who: "Ann B".to_owned(),
                by_name: true,
            },
            ServerCommand::SetRights(LobbyPermissions {
                session_id: 3,
                permissions: permission::KICK | permission::CONSOLE_COMMANDS,
                console_commands: vec!["mute".to_owned()],
            }),
            ServerCommand::SelectSub {
                role: SubRole::Shuttle,
                hash: "AB".to_owned(),
            },
            ServerCommand::SelectMode(3),
            ServerCommand::Campaign(Box::default()),
            ServerCommand::Console {
                line: "mute \"A b\"".to_owned(),
                cursor: [1.5, -2.0],
            },
        ] {
            let mut w = BitWriter::new();
            command.write(&mut w);
            let bytes = w.finish();
            assert_eq!(
                ServerCommand::read(&mut BitReader::new(&bytes)).expect("reads"),
                command
            );
        }
    }
}
