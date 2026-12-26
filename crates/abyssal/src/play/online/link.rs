// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! This machine's place on a server: the session with it, the server itself if this player hosts,
//! and the round while it is built. The lobby screen and the game screen take turns with it.
//!
//! Rules: ADR 0033 §5.

use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use abyssal_core::readable_time::readable_time;
use abyssal_net::campaign::setup::{BackupList, SaveList};
use abyssal_net::chat::{ChatMessageType, ServerChatMessage};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_round::ClientRound;
use abyssal_net::client_session::{
    BuiltChecks, ClientSession, MyChoices, Phase, ServerCommand, SessionEvent, VoteResult,
    permission,
};
use abyssal_net::duel::{self, StartWarning};
use abyssal_net::files::{FileKind, FileNews};
use abyssal_net::honours::{Growth, Number};
use abyssal_net::host::Host;
use abyssal_net::respawn::RespawnNote;
use abyssal_net::round_build::build_client_round;
use abyssal_net::round_messages::{EndGame, StartGame, SubRef};
use abyssal_net::round_scripts::ScriptWishes;
use abyssal_net::server_log::LogKind;
use abyssal_net::structs::PeerDisconnect;
use abyssal_net::sub_list::{ListedSub, SubList};
use abyssal_net::transport::UdpTransport;
use abyssal_sim::sim::crew::chat::ChatKind;
use abyssal_sim::{EntityId, Simulation};
use abyssal_steam::{Steam, SteamId};
use abyssal_ui::Color;
use abyssal_ui::console::{ConsoleCore, Invocation, SERVER_LINE, colors};
use abyssal_ui::screens::net_lobby::LogLine;
use abyssal_ui::screens::pause_menu::SessionMode;
use abyssal_world::campaign::round_end::{self, ToldEnd};
use abyssal_world::campaign::summary::TraitorOutcome;
use abyssal_world::campaign::{RoundSummary, TransitionKind};
use abyssal_world::round::mission_mode::{
    GENERATED_OUTPOST, SelectableType, has_missions, never_with_submarines, selectable_outposts,
    selectable_types,
};
use abyssal_world::round::{BuiltRound, MultiplayerRound, RoundContent, RoundView};
use abyssal_world::session::GameSession;

use super::voice::VoiceChat;
use crate::play::sound::SoundSystem;
use crate::play::steam::Seat;

/// The most lines of the server's log that are kept.
const MAX_LOG: usize = 800;
/// The last seconds before the shuttle leaves, in which its time flashes.
const HURRY: f64 = 20.0;

/// Loading a campaign the server has sent.
type Loading = JoinHandle<Result<GameSession, String>>;

type Built = Result<(MultiplayerRound, ClientRound, BuiltChecks), String>;

/// Why a round on the game screen is over.
#[derive(Debug, Clone, PartialEq)]
pub enum Over {
    /// The round ended for everybody.
    Ended,
    /// The connection is gone.
    Lost,
}

/// Something that was said.
#[derive(Debug, Clone)]
pub struct Heard {
    /// The time of day when it came: the lobby may show it much later, after a round.
    pub time: String,
    /// What was said.
    pub message: ServerChatMessage,
}

fn clock_time(format: &str) -> String {
    jiff::Zoned::now().strftime(format).to_string()
}

/// The connection to a server.
pub struct Link {
    /// The session.
    pub session: ClientSession<UdpTransport>,
    host: Option<Host>,
    content: Arc<RoundContent>,
    clock: Instant,
    building: Option<JoinHandle<Built>>,
    loading: Option<Loading>,
    /// The campaigns the server has offered to go on with.
    pub saves: Option<SaveList>,
    /// The backups of one of them, to be shown.
    pub backups: Option<BackupList>,
    /// The round that has been built and is to be shown.
    pub round: Option<BuiltRound>,
    /// Everything said since the last look.
    pub chat: Vec<Heard>,
    /// Why the connection ended.
    pub lost: Option<PeerDisconnect>,
    /// How many wrong passwords there were, when the server wants one.
    pub password: Option<i32>,
    /// Why the last round could not be joined.
    pub failed: Option<String>,
    /// Submarines the server was asked for, whatever came of it.
    asked: Vec<SubRef>,
    /// What the player must be told about them.
    pub sub_trouble: Vec<String>,
    /// The voices of the players.
    pub voice: VoiceChat,
    /// The client this player accuses of being the traitor.
    pub accused: Option<u8>,
    over: Option<Over>,
    /// How the last round ended, until its summary is made.
    ended: Option<EndGame>,
    /// The campaign has come to its end: the ending is to be shown.
    pub campaign_over: bool,
    /// The mission types there are.
    mission_types: Vec<SelectableType>,
    /// The words of the server's messages.
    texts: TextLookup,
    /// Votes of the crew that are over, to be told in the chat.
    pub vote_results: Vec<VoteResult>,
    /// What has become of the mods that were asked for.
    pub mod_files: Vec<FileNews>,
    /// What the server's console has answered, with its colour.
    pub answers: Vec<(String, Option<[u8; 4]>)>,
    /// The player's own rights have changed and they have not read it yet.
    pub rights_news: bool,
    /// The warning before a round that is about to begin, and when it begins ([`Self::now`]).
    pub warned: Option<(Box<StartWarning>, f64)>,
    /// Somebody has stopped it: nobody is ready any more.
    pub start_stopped: bool,
    /// The server's log, as far as it was sent.
    pub log: Arc<Vec<LogLine>>,
    /// The number of its next line.
    next_log_line: u64,
    /// Mods of this machine run scripts in its rounds.
    pub scripts: bool,
    /// What the server has said of achievements and cheats, until Steam hears it.
    honours: Vec<SessionEvent>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("phase", self.session.phase())
            .field("hosting", &self.host.is_some())
            .finish_non_exhaustive()
    }
}

/// Looks up a game text.
pub type TextLookup = Arc<dyn Fn(&str) -> Option<String>>;

/// Where a server is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// At an address.
    Address(SocketAddr),
    /// With a player, over Steam's relay.
    Player(SteamId),
}

/// What a link is made of.
pub struct LinkSetup {
    /// Where the server is.
    pub server: Target,
    /// Steam, if the player is logged on: they can prove who they are.
    pub steam: Option<Steam>,
    /// The server, if this player hosts it.
    pub host: Option<Host>,
    /// The secret that makes this player the server's owner.
    pub owner_key: Option<i32>,
    /// The content.
    pub content: Arc<RoundContent>,
    /// This machine's submarines.
    pub subs: SubList,
    /// The player.
    pub me: MyChoices,
    /// The language the player reads.
    pub language: String,
    /// Looks up a game text.
    pub texts: TextLookup,
}

impl Link {
    /// Starts connecting.
    pub fn new(setup: LinkSetup) -> std::io::Result<Self> {
        let config = ClientConfig {
            name: setup.me.name.clone(),
            language: setup.language,
            owner_key: setup.owner_key,
            game_version: setup.content.game_version.to_string(),
        };
        let mut session = match (setup.server, &setup.steam) {
            (Target::Address(server), steam) => {
                let local: SocketAddr = if server.is_ipv4() {
                    ([0, 0, 0, 0], 0).into()
                } else {
                    ([0u16; 8], 0).into()
                };
                let socket = UdpTransport::bind(local)?;
                let mut session = ClientSession::new(socket, server, config, setup.me, setup.subs);
                // The player's own server knows them by the key.
                if let Some(steam) = steam.as_ref().filter(|_| setup.host.is_none()) {
                    session.prove(steam);
                }
                session
            }
            (Target::Player(host), Some(steam)) => {
                ClientSession::over_relay(steam, host, config, setup.me, setup.subs)
            }
            (Target::Player(_), None) => {
                return Err(std::io::Error::other("Steam is not running"));
            }
        };
        session.compare_mods();
        session.start();
        let mission_types = selectable_types(&setup.content);
        Ok(Self {
            session,
            host: setup.host,
            content: setup.content,
            clock: Instant::now(),
            building: None,
            loading: None,
            saves: None,
            backups: None,
            round: None,
            chat: Vec::new(),
            lost: None,
            password: None,
            failed: None,
            asked: Vec::new(),
            sub_trouble: Vec::new(),
            voice: VoiceChat::default(),
            accused: None,
            over: None,
            ended: None,
            honours: Vec::new(),
            campaign_over: false,
            mission_types,
            texts: setup.texts,
            vote_results: Vec::new(),
            mod_files: Vec::new(),
            answers: Vec::new(),
            rights_news: false,
            warned: None,
            start_stopped: false,
            log: Arc::default(),
            next_log_line: 1,
            scripts: false,
        })
    }

    /// The server's packages are enabled: this is the content now.
    pub fn mods_settled(&mut self, content: Arc<RoundContent>, subs: SubList, texts: TextLookup) {
        self.mission_types = selectable_types(&content);
        self.content = content;
        self.texts = texts;
        self.session.mods_settled(subs);
    }

    /// The mission types a lobby can choose.
    #[must_use]
    pub fn mission_types(&self) -> &[SelectableType] {
        &self.mission_types
    }

    /// The outposts a lobby can choose for its missions: what is sent and what is shown.
    #[must_use]
    pub fn outposts_to_choose(
        &self,
        text: &dyn Fn(&str) -> Option<String>,
    ) -> Vec<(String, String)> {
        let lobby = self.session.lobby();
        let duel = usize::from(lobby.mode) == duel::MODE;
        let names = selectable_outposts(&self.content, &lobby.mission_types, duel);
        { names.into_iter() }
            .map(|name| {
                let key = if name == GENERATED_OUTPOST {
                    "outpostselection.procedurallygenerated".to_owned()
                } else {
                    format!("submarine.name.{}", name.to_lowercase())
                };
                let shown = text(&key).unwrap_or_else(|| name.clone());
                (name, shown)
            })
            .collect()
    }

    /// Nobody can choose disembark perks: they are about submarines, and the lobby's missions have
    /// none (or there are no missions: the original lets nobody choose then either).
    #[must_use]
    pub fn perks_are_useless(&self) -> bool {
        let lobby = self.session.lobby();
        let mode = abyssal_net::GAME_MODES.get(usize::from(lobby.mode));
        let duel = usize::from(lobby.mode) == duel::MODE;
        !mode.is_some_and(|m| has_missions(m))
            || never_with_submarines(&self.content, &lobby.mission_types, duel)
    }

    /// Seconds since the link was made, never exactly 0.
    #[must_use]
    pub fn now(&self) -> f64 {
        1.0 + self.clock.elapsed().as_secs_f64()
    }

    /// Whether this player runs the server.
    #[must_use]
    pub fn hosting(&self) -> bool {
        self.host.is_some()
    }

    /// Whether a round is being built or waits for the server.
    #[must_use]
    pub fn loading(&self) -> bool {
        matches!(self.session.phase(), Phase::Loading | Phase::Waiting)
    }

    /// The round can be shown: it is built and the server has confirmed it.
    #[must_use]
    pub fn round_ready(&self) -> bool {
        self.round.is_some() && *self.session.phase() == Phase::Round
    }

    /// Call right before every tick of the round's simulation.
    pub fn before_tick(&mut self, sim: &mut Simulation) {
        let now = self.now();
        if let Some(round) = self.session.round_mut() {
            round.before_tick(sim, now);
        }
    }

    /// Call right after every tick of the round's simulation: the missions, as the server says.
    pub fn after_tick(&mut self, round: &mut RoundView<'_>, dt: f32) {
        // Who has killed whom is told by the clients' numbers.
        let clients = &self.session.lobby().clients;
        round.campaign.missions.clients = { clients.iter() }
            .filter(|c| c.character_id != 0)
            .map(|c| (EntityId(c.character_id), c.session_id))
            .collect();
        self.session.after_tick(round, dt);
    }

    /// Tells Steam what the server has said of the player's achievements.
    pub fn tell_steam(&mut self, seat: &mut Seat) {
        for news in self.honours.drain(..) {
            match news {
                SessionEvent::Honoured(name) => seat.honour(&name),
                SessionEvent::Grown(growth) => seat.grow(growth),
                SessionEvent::CheatsOn => {
                    seat.cheated();
                }
                _ => {}
            }
        }
    }

    /// The server has ended the round: what the player has travelled in it counts.
    pub fn arrived(&self, round: &RoundView<'_>, seat: &Seat) {
        let way = { round.sim.controlled() }
            .and_then(|me| abyssal_world::campaign::feats::travelled(round, me));
        if let Some(amount) = way {
            let number = Number::Kilometres;
            seat.grow(Growth { number, amount });
        }
        seat.store();
    }

    /// The summary of the round the server has just ended, once.
    pub fn summary(&mut self, round: &mut RoundView<'_>) -> Option<RoundSummary> {
        let end = self.ended.take()?;
        for (i, m) in end.missions.iter().enumerate() {
            let missions = &mut round.campaign.missions;
            abyssal_world::missions::told::result(missions, i, m.completed, m.failed);
        }
        let winner = match abyssal_net::bridge::people::team_of_number(end.winning_team) {
            abyssal_content::jobs::Team::None => None,
            team => Some(team),
        };
        abyssal_world::missions::told::winner(&mut round.campaign.missions, winner);
        let told = ToldEnd {
            kind: TransitionKind::of_number(end.transition),
            saved: end.saved,
            duration: end.duration,
            world_steps: (end.world_steps >= 0).then_some(end.world_steps),
        };
        self.accused = None;
        let mut summary = round_end::told_round(&self.content, round, told);
        summary.traitor = end.traitor.map(|t| {
            let clients = self.session.lobby().clients.iter();
            let mut of = clients.filter(|c| c.session_id == t.voted_session_id);
            // Who it was is known by the character, or if there is none by the player's name.
            let name = of.next().map(|c| {
                let info = round.sim.character_info(EntityId(c.character_id));
                info.map_or_else(|| c.name.clone(), |i| i.name.clone())
            });
            TraitorOutcome {
                event: t.event,
                accused: name.filter(|_| t.voted_session_id != 0),
                right: t.voted_correctly,
                done: t.objective_successful,
                penalty: t.money_penalty,
            }
        });
        Some(summary)
    }

    /// What a player without a character looks at.
    pub fn look_at(&mut self, position: [f32; 2]) {
        if let Some(round) = self.session.round_mut() {
            round.spectating = round.own().is_none().then_some(position);
        }
    }

    /// Reads what has come and sends what is due. `sim` is the round's simulation while it is on
    /// the screen. Returns why the round is over, once.
    pub fn frame(&mut self, mut sim: Option<&mut Simulation>) -> Option<Over> {
        let now = self.now();
        self.voice.speak(&mut self.session, now);
        self.session.update(sim.as_deref_mut(), now);
        while let Some(event) = self.session.poll_event() {
            self.take(event, sim.as_deref_mut());
        }
        if let (Some(sim), Some(round)) = (sim, self.session.round_mut())
            && round.shuttle_warning(sim, now)
        {
            let text = self.text("ServerMessage.ShuttleLeaving");
            sim.net_say(None, "", &text, ChatKind::Server);
        }
        if let Some(thread) = self.building.take_if(|b| b.is_finished()) {
            match thread.join() {
                Ok(Ok((built, round, checks))) => {
                    self.round = Some(built.round);
                    self.session.round_built(round, checks);
                }
                Ok(Err(why)) => self.session.round_failed(why),
                Err(_) => {
                    self.session
                        .round_failed("building the round has crashed".to_owned());
                }
            }
        }
        if let Some(thread) = self.loading.take_if(|l| l.is_finished()) {
            let crashed = Err("reading the campaign has crashed".to_owned());
            let loaded = thread.join().unwrap_or(crashed);
            let content = Arc::clone(&self.content);
            self.session.campaign_loaded(loaded, content);
        }
        self.over.take()
    }

    /// Reads the campaign the server has sent, on another thread: making the map takes a while.
    fn load_campaign(&mut self, bytes: Arc<[u8]>) {
        let content = Arc::clone(&self.content);
        let seed = fastrand::u32(..);
        let job =
            move || GameSession::from_server(&bytes, &content, seed).map_err(|e| e.to_string());
        match std::thread::Builder::new()
            .name("campaign".to_owned())
            .spawn(job)
        {
            // Of two saves only the newer one matters.
            Ok(thread) => self.loading = Some(thread),
            Err(e) => tracing::error!("the campaign cannot be read: {e}"),
        }
    }

    fn take(&mut self, event: SessionEvent, sim: Option<&mut Simulation>) {
        match event {
            SessionEvent::Joined => self.password = None,
            SessionEvent::PasswordRequired { retries } => self.password = Some(retries),
            SessionEvent::LobbyChanged
            | SessionEvent::RoundStarted
            | SessionEvent::CampaignChanged => {}
            SessionEvent::RightsChanged => {
                self.rights_news = true;
                if let Some(sim) = sim {
                    let text = self.text("PermissionsChanged");
                    sim.net_say(None, "", &text, ChatKind::Server);
                }
            }
            // The windows read these from the round's copy of the campaign.
            SessionEvent::CrewChanged | SessionEvent::Clinic(_) => {}
            SessionEvent::ReadyCheckOver([ready, asked]) => {
                if let Some(sim) = sim {
                    let text = self.text("readycheck.readycount");
                    let text = text.replace("[ready]", &ready.to_string());
                    let text = text.replace("[total]", &asked.to_string());
                    sim.net_say(None, "", &text, ChatKind::Server);
                }
            }
            SessionEvent::VoteOver(result) => self.vote_results.push(*result),
            SessionEvent::SavesOffered(saves) => self.saves = Some(saves),
            SessionEvent::Backups(backups) => self.backups = Some(backups),
            SessionEvent::CampaignSave(bytes) => self.load_campaign(bytes),
            SessionEvent::Chat(message) => {
                // Neither is said by anybody.
                let quiet = [ChatMessageType::ServerLog, ChatMessageType::Console];
                if let Some(sim) = sim.filter(|_| !quiet.contains(&message.kind)) {
                    let sender = message.sender_entity_id.map(EntityId);
                    let text = self.words(&message);
                    sim.net_say(sender, &message.sender_name, &text, chat_kind(message.kind));
                }
                match message.kind {
                    ChatMessageType::Console => {
                        let text = self.words(&message);
                        self.answers.push((text, message.custom_color));
                    }
                    ChatMessageType::ServerLog => self.log_line(&message),
                    _ => self.chat.push(Heard {
                        time: clock_time("%H:%M"),
                        message,
                    }),
                }
            }
            SessionEvent::File(news) => self.take_file(news),
            SessionEvent::CheatsOn => {
                if let Some(sim) = sim {
                    let text = self.text("CheatsEnabledDescription");
                    sim.net_say(None, "", &text, ChatKind::Server);
                }
                self.honours.push(SessionEvent::CheatsOn);
            }
            SessionEvent::Honoured(_) | SessionEvent::Grown(_) => self.honours.push(event),
            SessionEvent::Voice(voice) => self.voice.hear(voice),
            SessionEvent::StartWarned(warning) => {
                let until = self.now() + f64::from(warning.seconds);
                self.warned = Some((warning, until));
            }
            SessionEvent::StartStopped => {
                self.warned = None;
                self.start_stopped = true;
            }
            SessionEvent::BuildRound(start) => self.build(start),
            SessionEvent::RoundFailed(why) => {
                self.round = None;
                self.failed = Some(why);
                self.over = Some(Over::Ended);
            }
            SessionEvent::RoundEnded(end) => {
                self.round = None;
                // The ending takes the place of the summary (net-campaign.md §13.5).
                let last = TransitionKind::of_number(end.transition) == TransitionKind::End;
                self.campaign_over = last && self.session.campaign().is_some();
                self.ended = (!self.campaign_over).then_some(end);
                self.over = Some(Over::Ended);
            }
            SessionEvent::Disconnected(why) => {
                self.round = None;
                self.lost = Some(why);
                self.over = Some(Over::Lost);
            }
        }
    }

    /// Takes a line of the server's log.
    fn log_line(&mut self, message: &ServerChatMessage) {
        let Some(kind) = LogKind::named(&message.sender_name) else {
            return;
        };
        let log = Arc::make_mut(&mut self.log);
        log.push(LogLine {
            id: self.next_log_line,
            time: clock_time("%H:%M:%S"),
            kind: { LogKind::ALL.iter() }
                .position(|k| *k == kind)
                .unwrap_or(0),
            text: message.text.clone(),
        });
        self.next_log_line += 1;
        let surplus = log.len().saturating_sub(MAX_LOG);
        log.drain(..surplus);
    }

    /// Does what the scripts of this machine want of the server.
    pub fn script_wishes(&mut self, wishes: &ScriptWishes) {
        self.session.script_wishes(wishes);
        for line in &wishes.commands {
            let request = super::admin::request_of(line, [0.0; 2], self.session.lobby());
            self.session.command(&request);
        }
    }

    /// Sends a line of the console to the server and shows what it has answered.
    pub fn console(&mut self, core: &mut ConsoleCore, lines: &[Invocation], cursor: [f32; 2]) {
        for inv in lines.iter().filter(|i| i.command == SERVER_LINE) {
            let line = inv.args.first().map_or("", String::as_str);
            let request = super::admin::request_of(line, cursor, self.session.lobby());
            self.session.command(&request);
        }
        for (text, color) in self.answers.drain(..) {
            let color = color.map_or(colors::WHITE, |[r, g, b, a]| Color::rgba(r, g, b, a));
            for line in text.lines() {
                core.print(line, color);
            }
        }
    }

    /// The content rounds are made of.
    #[must_use]
    pub fn content(&self) -> &Arc<RoundContent> {
        &self.content
    }

    fn text(&self, key: &str) -> String {
        (self.texts)(key).unwrap_or_else(|| key.to_owned())
    }

    /// When players come back, when the shuttle leaves or the round ends
    /// (`docs/specs/net-respawn.md` §7), and how red that is (0–1): it flashes when there is little
    /// time left.
    #[must_use]
    pub fn respawn_notice(&self) -> Option<(String, f32)> {
        let time = |s: f64| readable_time(&|key| self.text(key), s as f32);
        let timed = |key: &str, s| self.text(key).replace("[time]", &time(s));
        match self.session.round()?.respawn_note(self.now())? {
            RespawnNote::RoundEnds(s) => Some((timed("endinground", s), 0.0)),
            RespawnNote::ComingIn(s) => Some((timed("RespawningIn", s), 0.0)),
            RespawnNote::Waiting { dead, needed } => {
                let text = self
                    .text("RespawnWaitingForMoreDeadPlayers")
                    .replace("[deadplayers]", &dead.to_string())
                    .replace("[requireddeadplayers]", &needed.to_string());
                Some((text, 0.0))
            }
            RespawnNote::ShuttleLeaves(s) => {
                let flash = ((s * std::f64::consts::PI).sin() as f32 + 1.0) * 0.5;
                let red = if s < HURRY { flash } else { 0.0 };
                Some((timed("RespawnShuttleLeavingIn", s), red))
            }
        }
    }

    /// A message in the player's language.
    #[must_use]
    pub fn words(&self, message: &ServerChatMessage) -> String {
        match message.kind {
            ChatMessageType::Default
            | ChatMessageType::Radio
            | ChatMessageType::Dead
            | ChatMessageType::Private
            | ChatMessageType::Team => message.text.clone(),
            _ => abyssal_l10n::server_message::server_message(&message.text, &*self.texts),
        }
    }

    /// Gets the submarines of the lobby that this machine does not have, or says why it cannot
    /// (`docs/specs/net-files.md` §4).
    pub fn fetch_subs(&mut self) {
        for sub in self.session.missing_subs() {
            if self.asked.contains(&sub) {
                continue;
            }
            if self.session.lobby().summary.file_transfers {
                tracing::info!("asking the server for the submarine \"{}\"", sub.name);
                self.session.request_sub(&sub);
            } else {
                let text = self.text("SubNotFoundError");
                self.sub_trouble.push(text.replace("[subname]", &sub.name));
            }
            self.asked.push(sub);
        }
    }

    fn take_file(&mut self, news: FileNews) {
        if self.session.waits_for_mods() {
            self.mod_files.push(news);
            return;
        }
        match news {
            FileNews::Received {
                kind: FileKind::Submarine,
                data,
                ..
            } => {
                // It is whichever of the missing ones its content says.
                let folder = super::download_folder();
                let mut why = String::new();
                for wanted in &self.asked {
                    match ListedSub::from_download(&folder, wanted, &data) {
                        Ok(sub) => {
                            tracing::info!("got the submarine \"{}\"", wanted.name);
                            self.session.add_sub(sub);
                            return;
                        }
                        Err(e) => why = e,
                    }
                }
                tracing::warn!("a downloaded submarine is of no use: {why}");
                self.sub_trouble.push(why);
            }
            // The player's own server uses the same files.
            FileNews::Here { .. } => {}
            // Mods are asked for only while the session waits for them.
            FileNews::Stored { path, .. } => {
                let _ = std::fs::remove_file(path);
            }
            FileNews::Received { kind, .. } => tracing::warn!("nobody asked for a {kind:?}"),
            FileNews::Failed { name } => tracing::warn!("the file {name:?} does not come"),
        }
    }

    fn build(&mut self, start: Box<StartGame>) {
        // Of a round that is built again nothing is left.
        self.round = None;
        if self.scripts {
            self.session.use_scripts();
        }
        let (content, subs) = (Arc::clone(&self.content), self.session.subs().clone());
        let seed = fastrand::u32(..);
        let lent = self.session.lend_campaign(&start);
        let job = move || build_client_round(&content, &subs, &start, seed, lent);
        match std::thread::Builder::new()
            .name("round".to_owned())
            .spawn(job)
        {
            Ok(thread) => self.building = Some(thread),
            Err(e) => self.session.round_failed(e.to_string()),
        }
    }

    /// Goes back to the lobby while the round goes on.
    pub fn leave_round(&mut self) {
        self.round = None;
        self.session.leave_round();
    }

    /// Ends the round for everybody, if this player may.
    pub fn end_round(&mut self) {
        self.session.command(&ServerCommand::EndRound {
            save: false,
            quit_campaign: false,
        });
    }

    /// Saves the campaign in the outpost and ends the round for everybody.
    pub fn save_and_quit(&mut self) {
        self.session.command(&ServerCommand::EndRound {
            save: true,
            quit_campaign: false,
        });
    }

    /// The crew sets off to wherever the way leads, if this player may say so.
    pub fn travel(&mut self) {
        self.session.command(&ServerCommand::StartRound {
            continue_campaign: false,
        });
    }

    /// The other sounds need not make room for voices any more.
    pub fn voice_off(&mut self, sound: Option<&mut SoundSystem>) {
        if let Some(sound) = sound {
            sound.set_voice_attenuation(1.0);
        }
    }

    /// Leaves the server.
    pub fn leave(&mut self) {
        let now = self.now();
        self.session.leave(now);
        self.session.update(None, now);
    }

    /// This player has left the server.
    #[must_use]
    pub fn left(&self) -> bool {
        self.lost.is_none() && *self.session.phase() == Phase::Closed
    }

    /// The pause menu's mode.
    #[must_use]
    pub fn pause_mode(&self, round: &BuiltRound) -> SessionMode {
        SessionMode::Multiplayer {
            campaign: round.session.is_some(),
            server_owner: self.host.is_some(),
            manage_round: self.session.lobby().may(permission::MANAGE_ROUND),
            friendly_outpost: round.info.friendly_outpost,
            saving_disallowed: round.campaign.missions.disallow_saving(),
        }
    }
}

impl Drop for Link {
    /// Whatever the way out, the server hears of it and need not wait for a timeout.
    fn drop(&mut self) {
        if *self.session.phase() != Phase::Closed {
            self.leave();
        }
    }
}

/// Looks up the address of a server. Blocks, so it belongs on a thread of its own.
pub fn resolve(host: &str, port: u16) -> Option<SocketAddr> {
    let mut found = (host, port).to_socket_addrs().ok()?;
    // Most servers listen on IPv4 only.
    let all: Vec<SocketAddr> = found.by_ref().collect();
    let v4 = all.iter().find(|a| a.is_ipv4());
    v4.or(all.first()).copied()
}

pub fn chat_kind(kind: ChatMessageType) -> ChatKind {
    match kind {
        ChatMessageType::Default => ChatKind::Default,
        ChatMessageType::Error => ChatKind::Error,
        ChatMessageType::Dead => ChatKind::Dead,
        ChatMessageType::Server => ChatKind::Server,
        ChatMessageType::Radio => ChatKind::Radio,
        ChatMessageType::Private => ChatKind::Private,
        ChatMessageType::Console => ChatKind::Console,
        ChatMessageType::Order => ChatKind::Order,
        ChatMessageType::ServerLog => ChatKind::ServerLog,
        _ => ChatKind::Server,
    }
}
