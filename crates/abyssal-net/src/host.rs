// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Runs a server: a thread of its own beside the game of the player who hosts, or the main thread
//! of `abyssal server`.
//!
//! Rules: ADR 0033 §5. The thread owns the session and the round's simulation; nothing else touches
//! them. Rounds are built on another thread, so that nobody is dropped meanwhile.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_steam::{OwnLobby, ServerFields, State, Steam};
use abyssal_world::round::{MultiplayerRound, RoundContent};
use abyssal_world::session::multiplayer::PackedSave;

use crate::bans::{self, BanList};
use crate::karma::{self, KarmaPresets};
use crate::mods::Offer;
use crate::rights::{self, Presets, RightsBook};
use crate::round_build::BuiltServerRound;
use crate::round_scripts::RoundScripts;
use crate::server_campaign::prepare::ReadyCampaign;
use crate::server_campaign::saves::SaveShelf;
use crate::server_log::{self, LogFiles};
use crate::server_peer::ServerConfig;
use crate::server_session::{HostEvent, SaveJob, ServerSession};
use crate::server_settings::{ServerSettings, Setting};
use crate::structs::ServerContentPackage;
use crate::sub_list::SubList;
use crate::transport::UdpTransport;

/// Seconds of one tick of the simulation.
const TICK: f64 = 1.0 / 60.0;
/// The most ticks made up for at once when the machine has fallen behind.
const MAX_TICKS: u32 = 6;
/// How long the loop sleeps when there is nothing to do.
const NAP: Duration = Duration::from_millis(1);

/// How long a server waits for Steam to start.
const STEAM_START: Duration = Duration::from_secs(8);

/// What a server is started with.
#[derive(Debug, Clone)]
pub struct HostSetup {
    /// The content.
    pub content: Arc<RoundContent>,
    /// The submarines.
    pub subs: SubList,
    /// The settings.
    pub settings: ServerSettings,
    /// Where changed settings are saved.
    pub settings_path: Option<PathBuf>,
    /// The enabled content packages as clients are told of them.
    pub packages: Vec<ServerContentPackage>,
    /// The mods it sends to clients that lack them.
    pub mods: Offer,
    /// The game's `Data` folder: the permission presets, and the bans and rights a new server
    /// begins with. It is only read.
    pub game_data: Option<PathBuf>,
    /// The secret by which the server knows the player who runs it.
    pub owner_key: Option<i32>,
    /// Accept players without proof of who they are when there is no Steam to ask, whatever the
    /// settings say (`docs/specs/net-steam.md` §6.3).
    pub trust_everybody: bool,
    /// Steam, if it runs, and what it is used for.
    pub steam: Option<HostSteam>,
    /// Where the campaigns are saved.
    pub saves: SaveShelf,
    /// Runs the scripts of mods in its rounds.
    pub scripts: Option<Arc<dyn RoundScripts>>,
}

/// What a server does with Steam.
#[derive(Debug, Clone)]
pub struct HostSteam {
    /// Steam.
    pub steam: Steam,
    /// Whose server it is.
    pub kind: HostKind,
    /// The DLC everybody has to own whose ticket is checked, by their numbers at Steam.
    pub licences: Vec<u32>,
}

/// Whose server it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    /// A player's: others join over Steam's relay, and a lobby tells of it.
    Player,
    /// A dedicated one: it has an address, and Steam's list of servers tells of it.
    Dedicated,
}

type Built = Result<BuiltServerRound, String>;

/// Tells others that the server is there.
#[derive(Debug)]
struct Crier {
    steam: Steam,
    kind: HostKind,
    lobby: Option<OwnLobby>,
    next: f64,
    told: Option<(ServerFields, Vec<(String, String)>)>,
}

impl Crier {
    fn new(steam: Steam, kind: HostKind) -> Self {
        Self {
            steam,
            kind,
            lobby: None,
            next: 0.0,
            told: None,
        }
    }

    /// Looks once a second whether there is something new to tell.
    fn step(&mut self, session: &ServerSession<UdpTransport>, now: f64) {
        if now < self.next {
            return;
        }
        self.next = now + 1.0;
        let listing = session.listing();
        match self.kind {
            HostKind::Player => {
                // Matches original behaviour: room for ten more than fit in.
                let members = listing.max_players + 10;
                let steam = &self.steam;
                let lobby = { &mut self.lobby }.get_or_insert_with(|| steam.open_lobby(members));
                let public = session.settings().on(Setting::IsPublic);
                lobby.tell(public, listing.lobby_values());
            }
            HostKind::Dedicated => {
                let fields = ServerFields {
                    name: listing.name.clone(),
                    map: listing.submarine.clone(),
                    max_players: listing.max_players,
                    password: listing.password,
                };
                let news = Some((fields, listing.server_values()));
                if self.told != news {
                    if let Some((fields, values)) = news.clone() {
                        self.steam.publish(fields, values);
                    }
                    self.told = news;
                }
            }
        }
    }
}

/// A server that runs beside the game.
#[derive(Debug)]
pub struct Host {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    port: u16,
}

impl Host {
    /// Opens the port and starts the server.
    pub fn start(setup: HostSetup) -> std::io::Result<Self> {
        let socket = bind(setup.settings.port)?;
        let port = crate::transport::Datagram::local_addr(&socket)?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let told = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("server".to_owned())
            .spawn(move || {
                run(setup, socket, &told, None, &mut |line| {
                    tracing::info!("server: {line}")
                })
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
            port,
        })
    }

    /// The address the host's own game joins.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.port))
    }

    /// Whether the server still runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the server has crashed");
        }
    }
}

/// Waits until Steam runs, or it is clear that it does not.
fn comes_up(steam: &Steam, kind: HostKind) -> bool {
    let end = Instant::now() + STEAM_START;
    loop {
        match steam.state() {
            // A dedicated server has no player; it logs on by itself when it is published.
            State::Running(me) => return me.is_some() || kind == HostKind::Dedicated,
            State::Off(_) => return false,
            State::Starting if Instant::now() > end => return false,
            State::Starting => std::thread::sleep(NAP),
        }
    }
}

/// Opens the server's port.
pub fn bind(port: u16) -> std::io::Result<UdpTransport> {
    UdpTransport::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))
}

/// The server's own file of this name if there is one, else the game's.
fn list_file(own: Option<&Path>, game: Option<&Path>, name: &str) -> Option<PathBuf> {
    let own = own.map(|p| p.with_file_name(name)).filter(|p| p.exists());
    own.or_else(|| game_file(game?, name))
}

/// A file of the game's `Data` folder, however its name is written there.
fn game_file(data: &Path, name: &str) -> Option<PathBuf> {
    let found = CaseInsensitiveResolver::new().resolve(&data.join(name));
    found.map(|f| f.path)
}

/// The permission presets: the game's, the player's in the game's folder, and their own ones for
/// Abyssal, beside its settings.
#[must_use]
pub fn presets(settings: Option<&Path>, game: Option<&Path>) -> Presets {
    let names = [rights::PRESETS, rights::OWN_PRESETS];
    let game = names.into_iter().filter_map(|n| game_file(game?, n));
    let own = settings.map(|p| p.with_file_name(rights::OWN_PRESETS));
    Presets::read(game.chain(own))
}

/// The sets of karma rules: the game's, and the player's own for Abyssal.
#[must_use]
pub fn karma_sets(settings: Option<&Path>, game: Option<&Path>) -> KarmaPresets {
    let game = game.and_then(|g| game_file(g, karma::FILE_NAME));
    let own = settings.map(|p| p.with_file_name(karma::FILE_NAME));
    KarmaPresets::read(game.into_iter().chain(own))
}

/// Runs a server until `stop` is set. `lines` are what somebody types at its console, `log` gets
/// the lines of the server's log and the answers.
pub fn run(
    setup: HostSetup,
    socket: UdpTransport,
    stop: &AtomicBool,
    lines: Option<&Receiver<String>>,
    log: &mut dyn FnMut(&str),
) {
    let HostSetup {
        content,
        subs,
        settings,
        settings_path,
        packages,
        mods,
        game_data,
        owner_key,
        trust_everybody,
        steam,
        saves,
        scripts,
    } = setup;
    let steam = steam.filter(|s| {
        let there = comes_up(&s.steam, s.kind);
        if !there {
            log("Steam is not running: players join by address only, and nobody proves who they are");
        }
        there
    });
    let trust_everybody = trust_everybody && steam.is_none();
    let beside = |name| settings_path.as_deref().map(|p| p.with_file_name(name));
    let (bans_path, rights_path) = (beside(bans::FILE_NAME), beside(rights::FILE_NAME));
    let known = |name| list_file(settings_path.as_deref(), game_data.as_deref(), name);
    let presets = presets(settings_path.as_deref(), game_data.as_deref());
    let book = known(rights::FILE_NAME).map(|p| RightsBook::load(&p, &presets));
    let config = ServerConfig {
        game_version: content.game_version.to_string(),
        content_packages: packages.clone(),
        owner_key,
        require_authentication: !trust_everybody && settings.on(Setting::RequireAuthentication),
        bans: known(bans::FILE_NAME)
            .map(|p| BanList::load(&p))
            .unwrap_or_default(),
        licences: { steam.as_ref() }.map_or_else(Vec::new, |s| s.licences.clone()),
        ..ServerConfig::default()
    };
    let mut session = ServerSession::new(
        socket,
        config,
        settings,
        subs.clone(),
        packages.into_iter().map(|p| p.name).collect(),
        content.characters.species.len(),
    );
    let mut crier = steam.map(|HostSteam { steam, kind, .. }| {
        session.use_steam(steam.clone(), kind == HostKind::Player);
        Crier::new(steam, kind)
    });
    session.set_content(Arc::clone(&content));
    session.offer_campaigns(Arc::clone(&content), saves);
    session.offer_mods(mods);
    session.set_rights(presets, book.unwrap_or_default());
    let species = content.characters.species.iter();
    session.set_species(species.map(|s| s.identifier.clone()).collect());
    session.set_karma(karma_sets(settings_path.as_deref(), game_data.as_deref()));
    if scripts.is_some() {
        session.use_scripts();
    }
    let karma_path = beside(karma::FILE_NAME);
    let mut log_files = beside(server_log::FOLDER).map(LogFiles::new);
    match session.local_addr() {
        Ok(addr) => log(&format!("listening on {addr}")),
        Err(e) => log(&format!("the socket has no address: {e}")),
    }
    let clock = Instant::now();
    // Never exactly 0: the reliable channel takes 0 for "not sent".
    let now = || 1.0 + clock.elapsed().as_secs_f64();
    let mut round: Option<MultiplayerRound> = None;
    let mut building: Option<JoinHandle<Built>> = None;
    let mut preparing: Option<JoinHandle<Result<ReadyCampaign, String>>> = None;
    let mut saving: Option<JoinHandle<Result<PackedSave, String>>> = None;
    let mut next_tick = now();
    while !stop.load(Ordering::Relaxed) {
        let t = now();
        for line in lines.iter().flat_map(|l| l.try_iter()) {
            for answer in session.operator_line(&line) {
                log(&answer);
            }
        }
        if let Some(built) = &mut round {
            for _ in 0..MAX_TICKS {
                if next_tick > t {
                    break;
                }
                next_tick += TICK;
                session.before_tick(&mut built.round.sim, t);
                built.round.sim.tick();
                session.after_tick(&mut built.round, TICK as f32);
                if let Some(scripts) = &scripts {
                    scripts.tick(&mut built.round.sim, TICK as f32);
                }
            }
            if let Some(scripts) = &scripts {
                let sim = &mut built.round.sim;
                let wishes = scripts.exchange(sim, session.script_news());
                session.script_wishes(wishes, Some(sim));
                for line in scripts.lines(sim) {
                    log(&line);
                }
            }
            if next_tick < t {
                next_tick = t;
            }
        }
        session.update(round.as_mut().map(|r| &mut r.round), t);
        if let Some(crier) = &mut crier {
            crier.step(&session, t);
        }
        while let Some(event) = session.poll_event() {
            match event {
                HostEvent::Log(line) => {
                    log(&line);
                    let settings = session.settings();
                    if let Some(files) = &mut log_files
                        && settings.on(Setting::SaveServerLogs)
                    {
                        let most = settings.int(Setting::LinesPerLogFile);
                        let most = usize::try_from(most).unwrap_or(0);
                        let name = settings.text(Setting::ServerName);
                        if let Err(e) = files.write(&line, name, most) {
                            log(&format!("the log cannot be written: {e}"));
                            // Not once for every line.
                            log_files = None;
                        }
                    }
                }
                HostEvent::BuildRound(start) => {
                    let job = session.round_job(&content, start);
                    match std::thread::Builder::new()
                        .name("server round".to_owned())
                        .spawn(move || job.run())
                    {
                        Ok(thread) => building = Some(thread),
                        Err(e) => session.round_failed(&e.to_string()),
                    }
                }
                HostEvent::PrepareCampaign(campaign) => {
                    match std::thread::Builder::new()
                        .name("server campaign".to_owned())
                        .spawn(move || campaign.run())
                    {
                        Ok(thread) => preparing = Some(thread),
                        Err(e) => session.campaign_ready(Err(e.to_string())),
                    }
                }
                HostEvent::SaveCampaign(SaveJob(save)) => {
                    match std::thread::Builder::new()
                        .name("server save".to_owned())
                        .spawn(move || save.write())
                    {
                        Ok(thread) => saving = Some(thread),
                        Err(e) => session.campaign_saved(Err(e.to_string())),
                    }
                }
                HostEvent::RoundStarted => {
                    if let (Some(scripts), Some(built)) = (&scripts, &mut round) {
                        scripts.start(&mut built.round.sim);
                    }
                }
                HostEvent::RoundEnded => {
                    if let (Some(scripts), Some(built)) = (&scripts, &mut round) {
                        scripts.end(&mut built.round.sim);
                    }
                    round = None;
                }
                HostEvent::BansChanged => {
                    if let Some(path) = &bans_path
                        && let Err(e) = session.bans().save(path, bans::today())
                    {
                        log(&format!("{}: {e}", path.display()));
                    }
                }
                HostEvent::RightsChanged => {
                    let (book, presets) = session.rights();
                    if let Some(path) = &rights_path
                        && let Err(e) = book.save(path, presets)
                    {
                        log(&format!("{}: {e}", path.display()));
                    }
                }
                HostEvent::SettingsChanged => {
                    if let Some(path) = &settings_path
                        && let Err(e) = session.settings().save(path)
                    {
                        log(&format!("{}: {e}", path.display()));
                    }
                    let own = session.settings().is(Setting::KarmaPreset, karma::CUSTOM);
                    if let Some(path) = karma_path.as_ref().filter(|_| own)
                        && let Err(e) = session.karma().save_custom(path)
                    {
                        log(&format!("{}: {e}", path.display()));
                    }
                }
            }
        }
        if let Some(thread) = building.take_if(|b| b.is_finished()) {
            match thread.join() {
                Ok(Ok((mut built, server_round, checks))) => {
                    let t = now();
                    session.round_built(server_round, &mut built.round, &checks, t);
                    round = Some(built);
                    next_tick = t;
                }
                Ok(Err(why)) => session.round_failed(&why),
                Err(_) => session.round_failed("building the round has crashed"),
            }
        }
        if let Some(thread) = preparing.take_if(|p| p.is_finished()) {
            let crashed = Err("making the campaign ready has crashed".to_owned());
            session.campaign_ready(thread.join().unwrap_or(crashed));
        }
        if let Some(thread) = saving.take_if(|s| s.is_finished()) {
            let crashed = Err("saving has crashed".to_owned());
            session.campaign_saved(thread.join().unwrap_or(crashed));
        }
        std::thread::sleep(NAP);
    }
    // What is being saved must not be cut off.
    if let Some(thread) = saving.take()
        && thread.join().is_err()
    {
        log("saving the campaign has crashed");
    }
    session.close(now());
}
