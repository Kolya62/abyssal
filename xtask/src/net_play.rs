// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask net-play`: a client without a window that joins a server, gets a round started, walks
//! about in it and reports how well both sides agree. Meant for an original dedicated server that
//! starts a round once its players are ready (`StartWhenClientsReady`), and for Abyssal's own.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::CampaignSettings;
use abyssal_net::campaign::crew::CrewState;
use abyssal_net::campaign::setup::{CampaignSetup, NewCampaign, NewCampaignNames};
use abyssal_net::character_events::CharacterInfoState;
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientCampaign, ClientSession, MyChoices, Phase, ServerCommand, SessionEvent, permission,
};
use abyssal_net::lobby::LobbySub;
use abyssal_net::round_build::build_client_round;
use abyssal_net::round_messages::{JobPreference, NetCharacterInfo, RoundSource, SubRef};
use abyssal_net::server_campaign::prepare::rules_of;
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::UdpTransport;
use abyssal_net::vote::ClientVote;
use abyssal_platform::GameInstall;
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::events::EventUi;
use abyssal_sim::{EntityId, EntityKind, Simulation};
use abyssal_world::campaign::leave;
use abyssal_world::round::{MultiplayerRound, load_round_content};
use abyssal_world::session::GameSession;
use abyssal_world::store::campaign::content_of;
use anyhow::{Context, Result, anyhow, bail};

use crate::net_deeds::Deed;
use crate::net_voice::Voice;

const TICK: f64 = 1.0 / 60.0;
/// Seconds after the beginning of a round until `--watch` looks.
const WATCH_AFTER: f64 = 5.0;
/// The campaign's place among the game modes.
const CAMPAIGN: usize = 3;

/// The submarine files of the game itself.
pub fn vanilla_subs(install: &GameInstall) -> Result<Vec<PathBuf>> {
    let folder = install.root.join("Content/Submarines");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .with_context(|| folder.display().to_string())?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "sub"))
        .collect();
    files.sort();
    Ok(files)
}

#[allow(clippy::print_stdout)] // xtask reports to the terminal.
fn report(line: &str) {
    println!("{line}");
}

/// Where a character stands: the submarine, whether it is in a room, on the ground, on stairs, in water.
fn footing(sim: &Simulation, who: EntityId) -> String {
    sim.character(who).map_or_else(String::new, |(_, r)| {
        let words = [
            (r.hull.is_some(), "room"),
            (r.on_ground, "ground"),
            (r.stairs.is_some(), "stairs"),
            (r.in_water, "water"),
        ];
        let words: Vec<&str> = { words.iter().filter(|w| w.0) }.map(|w| w.1).collect();
        format!("(submarine {:?}, {})", r.sub, words.join(" "))
    })
}

/// What the walker does at a time of the round: some seconds each way, then the ladder keys.
fn walk(t: f64) -> MovementInput {
    let step = (t / 3.0) as u64 % 5;
    MovementInput {
        right: step == 1,
        left: step == 2,
        up: step == 3,
        run: step == 2,
        crouch: step == 4,
        ..MovementInput::default()
    }
}

/// What the player reads of the missions and events since the last call. Whoever talks to them gets
/// the first answer.
fn shown(round: &mut MultiplayerRound) -> Vec<String> {
    let notices = round.round.campaign.take_notices().into_iter();
    let events = round.round.sim.take_event_ui();
    for e in &events {
        if let EventUi::Conversation { id, options, .. } = e
            && !options.is_empty()
        {
            round.round.sim.event_conversation_response(*id, 0);
        }
    }
    let events = events.into_iter();
    notices
        .map(|n| format!("shown: {n:?}"))
        .chain(events.map(|e| format!("event: {e:?}")))
        .map(|line| line.chars().take(400).collect())
        .collect()
}

/// How the missions stand and what they count.
fn missions(round: &MultiplayerRound) -> Vec<String> {
    { round.round.campaign.missions.list.iter() }
        .map(|m| {
            format!(
                "mission {} state {}: {:?}",
                m.mission.prefab.identifier,
                m.mission.state,
                m.progress()
            )
        })
        .collect()
}

/// The steps of leaving an outpost in a campaign, some time after the round has begun.
#[derive(Clone, Copy, PartialEq)]
enum Leaving {
    Not,
    /// The way has been chosen; the crew sets off a little later.
    Chosen(f64),
    Done,
}

/// Chooses the first way that is open.
fn choose_way(round: &mut MultiplayerRound) -> bool {
    let Some(content) = round.round.campaign.content.clone() else {
        return false;
    };
    let ways: Vec<usize> = { round.round.session.as_ref() }
        .and_then(|s| {
            let map = &s.map;
            let here = map.current_location?;
            let roads = map.locations.get(here)?.connections.iter();
            let roads = roads.filter_map(|&c| map.connections.get(c));
            Some(roads.map(|c| c.other(here)).collect())
        })
        .unwrap_or_default();
    let mut view = round.round.view();
    { ways.into_iter() }.any(|to| leave::choose_destination(&mut view, &content, Some(to)))
}

/// How far the people who have appeared are from the nearest waypoint of a submarine or outpost:
/// both sides must have put the outposts at the same place.
fn people(round: &MultiplayerRound, seen: &mut Vec<u16>) -> Vec<String> {
    let sim = &round.round.sim;
    let mut out = Vec::new();
    for id in sim.character_ids() {
        if seen.contains(&id.0) {
            continue;
        }
        seen.push(id.0);
        let Some(at) = sim.net_character(id).map(|c| c.position) else {
            continue;
        };
        let near = round.round.records.submarines.iter().flat_map(|s| {
            s.entities
                .iter()
                .filter(|e| matches!(e.kind, EntityKind::WayPoint(_)))
                .map(move |e| {
                    let c = e.rect.center();
                    let d = [s.position[0] + c[0] - at[0], s.position[1] + c[1] - at[1]];
                    (d[0].hypot(d[1]), d, s.sub_type.as_str())
                })
        });
        if let Some((_, d, kind)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
            out.push(format!("{} {kind} off by {:.1},{:.1}", id.0, d[0], d[1]));
        }
    }
    out
}

/// Settings that are all different from each other and from the usual ones.
fn unusual_settings() -> CampaignSettings {
    CampaignSettings {
        radiation_enabled: true,
        max_mission_count: 3,
        crew_vitality_multiplier: 1.1,
        non_crew_vitality_multiplier: 0.9,
        oxygen_multiplier: 1.2,
        fuel_multiplier: 1.3,
        mission_reward_multiplier: 1.4,
        experience_reward_multiplier: 1.5,
        shop_price_multiplier: 0.8,
        shipyard_price_multiplier: 0.7,
        repair_fail_multiplier: 0.6,
        ..CampaignSettings::default()
    }
}

/// Where the items of a kind are: the ids of the items and of what they are in.
fn watch(sim: &Simulation, kind: &str) -> Vec<String> {
    let all = sim.trade_items();
    let name = |id: EntityId| {
        let item = all.iter().find(|i| i.id == id);
        item.map_or("?", |i| i.prefab.as_str())
    };
    let found = all.iter().filter(|i| i.prefab.eq_ignore_ascii_case(kind));
    let highest = all.iter().map(|i| i.id.0).max();
    found
        .map(|i| {
            let place: Vec<String> = { i.containers.iter() }
                .map(|c| format!("{} {}", c.item.0, name(c.item)))
                .collect();
            format!("{kind} {} in {place:?}, submarine {:?}", i.id.0, i.sub)
        })
        .chain([format!("the highest id of an item: {highest:?}")])
        .collect()
}

/// The name of somebody of the other team who lives.
fn enemy(sim: &Simulation, own: EntityId) -> Option<String> {
    let own = sim.character_info(own)?.team;
    let mut others = sim.crew_members().into_iter().filter(|&c| {
        sim.character_info(c).is_some_and(|i| i.team != own)
            && sim.character_brief(c).is_some_and(|b| b.alive)
    });
    let id = others.next()?;
    Some(sim.character_info(id)?.name.clone())
}

/// The campaign as this client has it.
fn campaign_line(campaign: Option<&ClientCampaign>) -> String {
    let Some(campaign) = campaign else {
        return "campaign: none".to_owned();
    };
    let number = campaign.number();
    let Some(game) = campaign.session() else {
        return format!("campaign {number}: its save has not come yet");
    };
    let map = &game.map;
    let here = map.current_location.and_then(|l| map.locations.get(l));
    let missions: Vec<&str> = here
        .into_iter()
        .flat_map(|l| l.missions.available())
        .map(|m| m.prefab.identifier.as_str())
        .collect();
    let stores = here.and_then(|l| l.stores.records.as_ref());
    format!(
        "campaign {number} (up to date: {}): seed {} at {:?} of {} places, to {:?}, bank {}, {} stores, missions {missions:?}",
        campaign.is_current(),
        map.seed,
        map.current_location,
        map.locations.len(),
        map.selected_location,
        game.campaign().map_or(0, |c| c.wallet.balance),
        stores.map_or(0, Vec::len),
    )
}

/// `cargo xtask net-play --server <addr> [--name N] [--seconds S] [--round S] [--voice talk|listen]
/// [--campaign N [--travel S]]`. With `--round` every round is voted to its end after that many seconds and the next
/// one begins. With `--voice` it says a tone every other two seconds, and tells what it hears of the
/// others. With `--travel` a campaign's crew leaves the outpost that many seconds after a round has
/// begun, on the first open way. With `--campaign` the client chooses the campaign mode if it may, and begins a campaign with
/// that name when the server offers it (on a server without anybody in charge it offers it to everybody).
/// `--team 1` or `2` is the team it wants in a duel.
pub fn run(args: &[&str]) -> Result<()> {
    let mut server: Option<SocketAddr> = None;
    let mut name = "Walker".to_owned();
    let mut seconds = 40.0;
    let mut round_seconds = f64::MAX;
    let mut voice: Option<Voice> = None;
    let mut campaign: Option<String> = None;
    let mut travel: Option<f64> = None;
    let mut owner_key = None;
    let mut team = 0;
    let mut console: Vec<(f64, String)> = Vec::new();
    let mut deeds: Vec<Deed> = Vec::new();
    let mut wanted_sub: Option<String> = None;
    let mut watched: Option<String> = None;
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            bail!("{} needs a value", pair[0]);
        };
        match *flag {
            "--server" => server = Some(value.parse().context("--server must be host:port")?),
            "--name" => name = (*value).to_owned(),
            "--team" => team = value.parse().context("--team must be 0, 1 or 2")?,
            "--seconds" => seconds = value.parse().context("--seconds must be a number")?,
            "--campaign" => campaign = Some((*value).to_owned()),
            "--travel" => travel = Some(value.parse().context("--travel")?),
            "--round" => round_seconds = value.parse().context("--round must be a number")?,
            "--voice" => voice = Some(Voice::new(value)?),
            "--owner-key" => {
                owner_key = Some(value.parse().context("--owner-key must be a number")?);
            }
            // A line for the server's console and when to send it: `12:killmonsters`. `[enemy]` in it is
            // the name of somebody of the other team, `[me]` that of the own character:
            // `90:kill "[enemy]"`.
            "--console" => {
                let (at, line) = value.split_once(':').context("--console SECONDS:LINE")?;
                let at: f64 = at.parse().context("--console SECONDS:LINE")?;
                console.push((at, line.to_owned()));
            }
            // What to do in the first round of a campaign: `12:swap=railgun` ([`Deed`]).
            "--deed" => deeds.push(Deed::parse(value)?),
            // The submarine of a new campaign.
            "--sub" => wanted_sub = Some((*value).to_owned()),
            // Tells where the items of this kind are, five seconds after each round has begun.
            "--watch" => watched = Some((*value).to_owned()),
            other => bail!("unknown argument {other}"),
        }
    }
    let server = server.context("--server is required")?;
    abyssal_core::logging::init("warn");
    let install = GameInstall::discover(None).context("set ABYSSAL_GAME_DIR")?;
    let start = Instant::now();
    let content = Arc::new(load_round_content(&install).map_err(|e| anyhow!(e))?);
    let subs = SubList::read(&vanilla_subs(&install)?);
    let stores = content_of(&content);
    report(&format!(
        "content and {} submarines in {:.1} s",
        subs.subs.len(),
        start.elapsed().as_secs_f64()
    ));
    let job = |job: &str| JobPreference {
        job: job.to_owned(),
        variant: 0,
    };
    let me = MyChoices {
        name: name.clone(),
        character: NetCharacterInfo {
            head_tags: vec!["head1".to_owned(), "male".to_owned()],
            jobs: vec![job("engineer"), job("mechanic"), job("captain")],
            skin_color: [255, 215, 200],
            hair_color: [80, 60, 40],
            facial_hair_color: [80, 60, 40],
            ..NetCharacterInfo::default()
        },
        team,
        ..MyChoices::default()
    };
    let local: SocketAddr = "0.0.0.0:0".parse().context("local address")?;
    let mut session = ClientSession::new(
        UdpTransport::bind(local).context("binding a socket")?,
        server,
        ClientConfig {
            name,
            owner_key,
            game_version: content.game_version.to_string(),
            ..ClientConfig::default()
        },
        me,
        subs,
    );
    session.start();
    let clock = Instant::now();
    // Never exactly 0: the reliable sender takes 0 for "not sent".
    let now = || 1.0 + clock.elapsed().as_secs_f64();
    let mut round: Option<MultiplayerRound> = None;
    let mut round_started = 0.0;
    let mut looked = 0.0;
    let mut next_tick = now();
    let mut next_report = 0.0;
    let mut seen: Vec<u16> = Vec::new();
    let mut leaving = Leaving::Not;
    let mut asked = false;
    while clock.elapsed().as_secs_f64() < seconds {
        let t = now();
        let in_round = *session.phase() == Phase::Round;
        while in_round && next_tick <= t {
            next_tick += TICK;
            if let Some(built) = &mut round {
                let sim = &mut built.round.sim;
                if let Some(running) = session.round_mut() {
                    if let Some(own) = running.own() {
                        sim.set_character_input(own, Some(walk(t - round_started)));
                    }
                    running.before_tick(sim, t);
                }
                sim.tick();
                session.after_tick(&mut built.round.view(), TICK as f32);
                for line in shown(built) {
                    report(&line);
                }
                let begun = t - round_started;
                match leaving {
                    Leaving::Not
                        if travel.is_some_and(|after| begun > after)
                            && built.round.level.start_outpost.is_some() =>
                    {
                        report(&format!("a way is open: {}", choose_way(built)));
                        leaving = Leaving::Chosen(begun);
                    }
                    Leaving::Chosen(at) if begun > at + 2.0 => {
                        report("setting off");
                        session.command(&ServerCommand::StartRound {
                            continue_campaign: false,
                        });
                        leaving = Leaving::Done;
                    }
                    _ => {}
                }
                let look = begun >= WATCH_AFTER && looked != round_started;
                if let Some(kind) = watched.as_ref().filter(|_| look) {
                    looked = round_started;
                    watch(&built.round.sim, kind).iter().for_each(|l| report(l));
                }
                while let Some(i) = deeds.iter().position(|d| begun > d.at) {
                    let deed = deeds.remove(i);
                    report(&deed.perform(&mut session, built, &stores));
                }
                let due = |c: &(f64, String)| t - round_started > c.0;
                while let Some(i) = console.iter().position(due) {
                    let line = console.remove(i).1;
                    let own = session.round().and_then(|r| r.own());
                    let enemy = own.and_then(|own| enemy(&built.round.sim, own));
                    let line = line.replace("[enemy]", &enemy.unwrap_or_default());
                    let me = own.and_then(|c| built.round.sim.character_info(c));
                    let line = line.replace("[me]", me.map_or("", |i| &i.name));
                    report(&format!("console: {line}"));
                    let cursor = [0.0; 2];
                    session.command(&ServerCommand::Console { line, cursor });
                }
            }
        }
        if let Some(voice) = &mut voice {
            voice.speak(&mut session, t);
        }
        session.update(round.as_mut().map(|r| &mut r.round.sim), t);
        while let Some(event) = session.poll_event() {
            match event {
                SessionEvent::Honoured(name) => report(&format!("achievement: {name}")),
                SessionEvent::Grown(growth) => report(&format!("a number grows: {growth:?}")),
                SessionEvent::CheatsOn => report("cheats are on at the server"),
                SessionEvent::File(news) => report(&format!("a file: {news:?}")),
                SessionEvent::Joined => report("joined"),
                SessionEvent::LobbyChanged => {
                    // Even if it is chosen already: choosing it makes the server offer its saves to
                    // somebody in charge.
                    if campaign.is_some() && !asked && session.lobby().may(permission::SELECT_MODE)
                    {
                        asked = true;
                        session.command(&ServerCommand::SelectMode(CAMPAIGN as u16));
                    }
                }
                SessionEvent::SavesOffered(saves) => {
                    report(&format!("the server offers {} saves:", saves.0.len()));
                    saves.0.iter().for_each(|s| report(&format!("    {s:?}")));
                    if let Some(first) = saves.0.first() {
                        session.request_backups(&first.path);
                    }
                    if let Some(save) = campaign.take() {
                        let lobby = session.lobby();
                        let named = |s: &&LobbySub| Some(&s.name) == wanted_sub.as_ref();
                        let sub = match lobby.subs.iter().find(named) {
                            Some(s) => SubRef {
                                name: s.name.clone(),
                                hash: s.hash.clone(),
                            },
                            None => lobby.sub.clone(),
                        };
                        report(&format!("beginning the campaign {save} with {}", sub.name));
                        let names = NewCampaignNames {
                            save,
                            seed: "abyssal1".to_owned(),
                            submarine: sub.name,
                            hash: sub.hash,
                        };
                        // Hardly anything as usual: the server's save shows what it has understood.
                        let rules = rules_of(&if wanted_sub.is_some() {
                            unusual_settings()
                        } else {
                            CampaignSettings::default()
                        });
                        let new = Box::new(NewCampaign { names, rules });
                        session.begin_campaign(&CampaignSetup::New(new));
                    }
                }
                SessionEvent::Backups(backups) => report(&format!("backups: {backups:?}")),
                SessionEvent::CrewChanged => {
                    let crew = session.crew_state();
                    let names = |c: &CrewState| {
                        let names = |l: &[CharacterInfoState]| -> Vec<String> {
                            l.iter().map(|i| i.name.clone()).collect()
                        };
                        format!(
                            "crew {:?}, bench {:?}, {} candidates, to be hired {:?}",
                            names(&c.crew),
                            names(&c.reserve),
                            c.candidates.len(),
                            c.pending
                        )
                    };
                    report(&format!("{:?}", crew.map(names)));
                }
                SessionEvent::Clinic(news) => report(&format!("the clinic: {news:?}")),
                SessionEvent::ReadyCheckOver([ready, asked]) => {
                    report(&format!("{ready} of {asked} are ready"));
                }
                SessionEvent::VoteOver(result) => report(&format!("a vote is over: {result:?}")),
                SessionEvent::CampaignChanged => report(&campaign_line(session.campaign())),
                SessionEvent::CampaignSave(bytes) => {
                    report(&format!("the campaign's save: {} bytes", bytes.len()));
                    let read = GameSession::from_server(&bytes, &content, 1);
                    let read = read.map_err(|e| e.to_string());
                    session.campaign_loaded(read, Arc::clone(&content));
                }
                SessionEvent::Chat(m) => report(&format!("chat {:?}: {}", m.kind, m.text)),
                SessionEvent::RightsChanged => {
                    let lobby = session.lobby();
                    let mine = lobby.permissions.get(&lobby.my_session_id);
                    report(&format!("my rights: {mine:?}"));
                }
                SessionEvent::Voice(heard) => {
                    if let Some(voice) = &mut voice {
                        voice.hear(heard)?;
                    }
                }
                SessionEvent::PasswordRequired { .. } => bail!("the server wants a password"),
                SessionEvent::BuildRound(start) => {
                    if let RoundSource::Campaign(c) = &start.source {
                        report(&format!("--- round: seed {} {c:?}", start.seed));
                        let missions = start.finalize.as_ref().map(|f| &f.missions);
                        report(&format!("missions {missions:?}"));
                    }
                    if let RoundSource::Single(single) = &start.source {
                        report(&format!(
                            "--- round: seed {} level {} sub {}",
                            start.seed, single.level_seed, single.sub.name
                        ));
                        let missions = start.finalize.as_ref().map(|f| &f.missions);
                        report(&format!("missions {:?} {missions:?}", single.missions));
                    }
                    seen.clear();
                    let begun = Instant::now();
                    let lent = session.lend_campaign(&start);
                    match build_client_round(&content, session.subs(), &start, 1, lent) {
                        Ok((built, running, checks)) => {
                            report(&format!(
                                "built the round in {:.1} s",
                                begun.elapsed().as_secs_f64()
                            ));
                            round = Some(built);
                            session.round_built(running, checks);
                        }
                        Err(e) => session.round_failed(e),
                    }
                }
                SessionEvent::StartWarned(w) => report(&format!("a warning: {w:?}")),
                SessionEvent::StartStopped => report("somebody has stopped the start"),
                SessionEvent::RoundStarted => {
                    round_started = now();
                    leaving = Leaving::Not;
                    next_tick = round_started;
                    report("the server confirmed the round");
                }
                SessionEvent::RoundFailed(why) => report(&format!("the round failed: {why}")),
                SessionEvent::RoundEnded(end) => {
                    round = None;
                    report(&format!(
                        "the round ended: {} {:?}, winner {}",
                        end.message, end.missions, end.winning_team
                    ));
                }
                SessionEvent::Disconnected(d) => {
                    bail!(
                        "disconnected: {} {}",
                        d.reason.name(),
                        d.additional_information
                    )
                }
            }
        }
        if t >= next_report {
            next_report = t + 2.0;
            for line in voice.iter_mut().flat_map(Voice::report) {
                report(&line);
            }
            let lobby = session.lobby();
            if *session.phase() == Phase::Lobby {
                report(&format!(
                    "lobby: \"{}\" mode {} seed {} sub {} ({} offered), {} players",
                    lobby
                        .settings
                        .text(abyssal_net::server_settings::Setting::ServerName),
                    lobby.mode,
                    lobby.level_seed,
                    lobby.sub.name,
                    lobby.subs.len(),
                    lobby.clients.len()
                ));
                if lobby.round_running {
                    report("joining the running round");
                    session.join_round();
                } else if !lobby.subs.is_empty() {
                    session.vote(&ClientVote::StartRound(true));
                }
            } else if let (Some(running), Some(built)) = (session.round(), &round) {
                for line in people(built, &mut seen).into_iter().chain(missions(built)) {
                    report(&line);
                }
                let sim = &built.round.sim;
                let own = running.own();
                report(&format!(
                    "round {:.0} s: own {:?} at {:?} {}, {} characters, {:?}",
                    running.round_time(),
                    own.map(|o| o.0),
                    own.and_then(|o| sim.net_pose(o)).map(|p| p.position),
                    own.map_or_else(String::new, |o| footing(sim, o)),
                    sim.character_ids().len(),
                    running.stats()
                ));
                if t - round_started > round_seconds {
                    session.vote(&ClientVote::EndRound(true));
                }
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    session.leave(now());
    report("done");
    Ok(())
}
