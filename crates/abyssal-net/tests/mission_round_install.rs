// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rounds with missions between an Abyssal server and its clients in one process: for many mission
//! types everybody has the same things with the same ids, hears of the mission and of its end.
//! Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-missions.md`.

#![allow(clippy::print_stderr)] // What was played, and what a failed comparison looks like.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::events::{EventContent, EventSource};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{ClientSession, MyChoices, Phase, ServerCommand, SessionEvent};
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{EndGame, JobPreference, NetCharacterInfo};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::Simulation;
use abyssal_sim::sim::events::{EventSpawnContent, EventUi, MetaValue};
use abyssal_sim::sim::net::NetRole;
use abyssal_world::missions::RoundMission;
use abyssal_world::missions::told::Brought;
use abyssal_world::round::mission_mode::{draw_mission, selectable_types};
use abyssal_world::round::{MultiplayerRound, RoundContent, load_round_content};
use abyssal_xml::Document;

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    end: Option<EndGame>,
    /// What scripted events have shown.
    events: Vec<EventUi>,
    /// Boxes with messages that would have been shown.
    told: Vec<String>,
}

struct Table {
    content: Arc<RoundContent>,
    subs: SubList,
    host: ServerSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    log: Vec<String>,
    guests: Vec<Guest>,
    net: Loopback,
    now: f64,
}

impl Table {
    fn new(content: &Arc<RoundContent>, subs: &SubList, types: &str, difficulty: f32) -> Self {
        let mut settings = ServerSettings::default();
        let text = |t: &str| Value::Text(t.to_owned());
        settings.set(Setting::SelectedSubmarine, text("Dugong"));
        settings.set(Setting::GameModeIdentifier, text("mission"));
        settings.set(Setting::MissionTypes, text(types));
        settings.set(Setting::SelectedLevelDifficulty, Value::Float(difficulty));
        let net = Loopback::new();
        let mut host = ServerSession::new(
            net.endpoint(addr(27015)),
            ServerConfig {
                owner_key: Some(OWNER_KEY),
                ..ServerConfig::default()
            },
            settings,
            subs.clone(),
            vec!["Vanilla".to_owned()],
            content.characters.species.len(),
        );
        host.set_content(Arc::clone(content));
        Self {
            content: Arc::clone(content),
            subs: subs.clone(),
            host,
            round: None,
            log: Vec::new(),
            guests: Vec::new(),
            net,
            now: 1.0,
        }
    }

    fn join(&mut self, name: &str, owner: bool) {
        let port = 40_000 + u16::try_from(self.guests.len()).expect("few");
        let mut session = ClientSession::new(
            self.net.endpoint(addr(port)),
            addr(27015),
            ClientConfig {
                name: name.to_owned(),
                owner_key: owner.then_some(OWNER_KEY),
                ..ClientConfig::default()
            },
            MyChoices {
                name: name.to_owned(),
                character: NetCharacterInfo {
                    head_tags: vec!["head1".to_owned(), "male".to_owned()],
                    jobs: vec![JobPreference {
                        job: "engineer".to_owned(),
                        variant: 0,
                    }],
                    ..NetCharacterInfo::default()
                },
                ..MyChoices::default()
            },
            self.subs.clone(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            end: None,
            events: Vec::new(),
            told: Vec::new(),
        });
    }

    /// One tick of everybody.
    fn step(&mut self) {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.round {
            self.host.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
            self.host.after_tick(&mut built.round, TICK as f32);
        }
        self.host
            .update(self.round.as_mut().map(|r| &mut r.round), now);
        while let Some(event) = self.host.poll_event() {
            match event {
                HostEvent::BuildRound(start) => {
                    let (mut built, round, checks) = build_server_round(
                        &self.content,
                        &self.subs,
                        &start,
                        2,
                        self.host.respawn_rules(),
                        self.host.settings().event_times(),
                        7,
                    )
                    .expect("the server's round");
                    self.host.round_built(round, &mut built.round, &checks, now);
                    self.round = Some(built);
                }
                HostEvent::RoundEnded => self.round = None,
                HostEvent::Log(line) => self.log.push(line),
                HostEvent::RoundStarted
                | HostEvent::SettingsChanged
                | HostEvent::BansChanged
                | HostEvent::RightsChanged
                | HostEvent::PrepareCampaign(_)
                | HostEvent::SaveCampaign(_) => {}
            }
        }
        for guest in &mut self.guests {
            guest.step(&self.content, now);
        }
    }

    fn until(&mut self, what: &str, seconds: f64, done: impl Fn(&Self) -> bool) {
        let end = self.now + seconds;
        while !done(self) {
            assert!(
                self.now < end,
                "{what}: not within {seconds} s; {:?}",
                self.log
            );
            self.step();
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end && self.round.is_some() {
            self.step();
        }
    }
}

impl Guest {
    fn step(&mut self, content: &Arc<RoundContent>, now: f64) {
        if *self.session.phase() == Phase::Round
            && let Some(built) = &mut self.round
        {
            if let Some(running) = self.session.round_mut() {
                running.before_tick(&mut built.round.sim, now);
            }
            built.round.sim.tick();
            if let Some(running) = self.session.round_mut() {
                running.after_tick(&mut built.round.view(), TICK as f32);
            }
            self.events.append(&mut built.round.sim.take_event_ui());
            let notices = built.round.campaign.take_notices();
            self.told.extend(notices.iter().map(|n| format!("{n:?}")));
        }
        self.session
            .update(self.round.as_mut().map(|r| &mut r.round.sim), now);
        while let Some(event) = self.session.poll_event() {
            match event {
                SessionEvent::BuildRound(start) => {
                    let (built, running, checks) =
                        build_client_round(content, self.session.subs(), &start, 99, None)
                            .expect("the client's round");
                    self.round = Some(built);
                    self.session.round_built(running, checks);
                }
                SessionEvent::RoundEnded(end) => {
                    self.round = None;
                    self.end = Some(end);
                }
                SessionEvent::RoundFailed(why) => panic!("the round failed: {why}"),
                SessionEvent::Disconnected(d) => panic!("disconnected: {d:?}"),
                _ => {}
            }
        }
    }

    /// It is in the round and knows everything; with a character, if it can get one.
    fn ready(&self, alive: bool) -> bool {
        let running = self.session.round();
        *self.session.phase() == Phase::Round
            && running.is_some_and(|r| r.synced() && (r.own().is_some() || !alive))
    }
}

impl Guest {
    fn sim(&mut self) -> &mut Simulation {
        &mut self.round.as_mut().expect("a round").round.sim
    }

    /// The conversations that were opened: number, text and options.
    fn talks(&self) -> Vec<(u16, &str, usize)> {
        { self.events.iter() }
            .filter_map(|e| match e {
                EventUi::Conversation {
                    id, text, options, ..
                } => Some((*id, text.as_str(), options.len())),
                _ => None,
            })
            .collect()
    }
}

/// Every item's prefab and every character's species, by id.
fn entities(sim: &Simulation) -> BTreeMap<u16, String> {
    let items = sim
        .net_items()
        .map(|i| (i.id.0, format!("item {}", i.prefab)));
    let people = sim.all_character_ids().into_iter().map(|id| {
        let species = sim.net_character(id).map(|c| c.species);
        (id.0, format!("character {}", species.unwrap_or_default()))
    });
    items.chain(people).collect()
}

fn missions(round: &Option<MultiplayerRound>) -> &[RoundMission] {
    let round = round.as_ref().expect("a round");
    &round.round.campaign.missions.list
}

/// What two sides differ in; entities that come and go at this moment may.
fn compare(t: &Table, k: usize) {
    let server = &t.round.as_ref().expect("a round").round.sim;
    let client = &t.guests[k].round.as_ref().expect("a round").round.sim;
    let (a, b) = (entities(server), entities(client));
    let missing: Vec<_> = a.iter().filter(|e| b.get(e.0) != Some(e.1)).collect();
    let extra: Vec<_> = b.iter().filter(|e| a.get(e.0) != Some(e.1)).collect();
    assert!(
        missing.len() + extra.len() <= 3,
        "guest {k}: missing {missing:?}, extra {extra:?}"
    );
    let (ours, theirs) = (missions(&t.round), missions(&t.guests[k].round));
    assert_eq!(ours.len(), theirs.len());
    for (a, b) in ours.iter().zip(theirs) {
        assert_eq!(a.mission.prefab.identifier, b.mission.prefab.identifier);
        assert_eq!(a.mission.state, b.mission.state, "guest {k}");
        assert_eq!(a.progress(), b.progress(), "guest {k}");
        if t.guests[k].session.round().is_some() {
            assert_eq!(a.brought(), b.brought(), "guest {k}");
        }
    }
    let stats = t.guests[k].session.round().expect("a round").stats();
    assert_eq!(stats.bad_events, 0, "guest {k}: {stats:?}");
}

fn install() -> (Arc<RoundContent>, SubList) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = Arc::new(load_round_content(&install).expect("round content"));
    let files: Vec<PathBuf> = ["Dugong", "Hemulen"]
        .iter()
        .map(|n| install.root.join(format!("Content/Submarines/{n}.sub")))
        .collect();
    (content, SubList::read(&files))
}

/// Two players in a round with a mission of this type.
fn two_in_a_round(
    content: &Arc<RoundContent>,
    subs: &SubList,
    kind: &str,
    difficulty: f32,
) -> Table {
    let mut t = Table::new(content, subs, kind, difficulty);
    t.join("Ann", true);
    t.join("Ben", false);
    t.until("both in the lobby", 10.0, |t| {
        let there =
            |g: &Guest| *g.session.phase() == Phase::Lobby && g.session.lobby().clients.len() == 2;
        t.guests.iter().all(there)
    });
    t.guests[0].session.command(&ServerCommand::StartRound {
        continue_campaign: false,
    });
    t.until("both in the round", 60.0, |t| {
        t.guests.iter().all(|g| g.ready(true))
    });
    t
}

fn play(content: &Arc<RoundContent>, subs: &SubList, kind: &str, difficulty: f32) {
    let mut t = two_in_a_round(content, subs, kind, difficulty);
    t.run(3.0);
    let played = missions(&t.round);
    assert_eq!(played.len(), 1);
    assert!(
        played[0]
            .mission
            .prefab
            .mission_type
            .eq_ignore_ascii_case(kind)
    );
    let name = played[0].mission.prefab.identifier.clone();
    let brought = format!("{:?}", played[0].brought());
    eprintln!(
        "{kind}: {name}, {} entities, {}",
        entities(&t.round.as_ref().expect("a round").round.sim).len(),
        brought.chars().take(160).collect::<String>()
    );
    for k in 0..2 {
        compare(&t, k);
    }

    // Somebody comes later and finds the same.
    t.join("Cleo", false);
    t.until("the third in the lobby", 10.0, |t| {
        t.guests[2].session.lobby().round_running
    });
    t.guests[2].session.join_round();
    // They get a character only after the first minute, or never where nobody may come back.
    t.until("the third is there", 60.0, |t| t.guests[2].ready(false));
    t.run(2.0);
    assert!(t.round.is_some(), "{kind} is over already: {:?}", t.log);
    compare(&t, 2);

    t.guests[0].session.command(&ServerCommand::EndRound {
        save: false,
        quit_campaign: false,
    });
    t.until("everybody back in the lobby", 5.0, |t| {
        t.guests.iter().all(|g| g.end.is_some())
    });
    assert!(t.round.is_none());
    for g in &t.guests {
        let end = g.end.as_ref().expect("an end");
        assert_eq!(end.missions.len(), 1, "{kind}: {end:?}");
    }
    eprintln!("  Ann reads {:?}", t.guests[0].told);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn rounds_of_every_mission_type() {
    let (content, subs) = install();
    // Some types can be picked for a closer look.
    let only = std::env::var("ABYSSAL_MISSION_TYPE").ok();
    let mut failed = Vec::new();
    for kind in selectable_types(&content) {
        let wanted = only.as_ref().is_none_or(|o| {
            o.split(',')
                .any(|o| o.eq_ignore_ascii_case(&kind.identifier))
        });
        if !kind.coop || !wanted {
            continue;
        }
        // One that fails does not hide the others.
        let round = || play(&content, &subs, &kind.identifier, 30.0);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(round)).is_err() {
            failed.push(kind.identifier);
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}

/// The round's only mission on the server.
fn mission(t: &Table) -> &RoundMission {
    &missions(&t.round)[0]
}

fn end_by_vote(t: &mut Table) {
    t.guests[0].session.command(&ServerCommand::EndRound {
        save: false,
        quit_campaign: false,
    });
}

fn results(t: &Table, k: usize) -> (bool, bool) {
    let end = t.guests[k].end.as_ref().expect("an end");
    (end.missions[0].completed, end.missions[0].failed)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn killed_monsters_complete_the_mission_for_everybody() {
    let (content, subs) = install();
    let mut t = two_in_a_round(&content, &subs, "Monster", 30.0);
    let Brought::Monster(monsters) = mission(&t).brought() else {
        panic!("a monster mission")
    };
    let sim = &mut t.round.as_mut().expect("a round").round.sim;
    for m in monsters {
        sim.kill_character(m);
    }
    t.run(2.0);
    assert_eq!(mission(&t).mission.state, 1);
    for k in 0..2 {
        compare(&t, k);
    }
    assert!(!t.guests[0].told.is_empty());
    assert_eq!(t.guests[0].told, t.guests[1].told);
    // It is won, but the crew may go on.
    t.run(8.0);
    assert!(t.round.is_some());
    end_by_vote(&mut t);
    t.until("everybody back in the lobby", 5.0, |t| {
        t.guests.iter().all(|g| g.end.is_some())
    });
    assert_eq!([results(&t, 0), results(&t, 1)], [(true, false); 2]);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_dead_hostage_ends_the_round() {
    let (content, subs) = install();
    let mut t = two_in_a_round(&content, &subs, "OutpostRescue", 30.0);
    let Brought::Outpost { rescue, .. } = mission(&t).brought() else {
        panic!("an outpost mission")
    };
    let hostage = *rescue.first().expect("a hostage");
    let sim = &mut t.round.as_mut().expect("a round").round.sim;
    sim.kill_character(hostage);
    t.run(2.0);
    assert_eq!(mission(&t).mission.state, 5);
    compare(&t, 0);
    t.until("the server ends the round", 8.0, |t| {
        t.guests.iter().all(|g| g.end.is_some())
    });
    assert_eq!(results(&t, 1), (false, true));
}

/// An event of our own, run by the server.
fn start_event(t: &mut Table, actions: &str) {
    let xml = format!(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="netevent">{actions}</ScriptedEvent>
        </EventPrefabs></RandomEvents>"#
    );
    let doc = Document::parse(&xml).expect("the event");
    let events = EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    let sim = &mut t.round.as_mut().expect("a round").round.sim;
    sim.set_event_content(Arc::new(events), None, EventSpawnContent::default());
    // The manager is a new one.
    sim.set_net_role(NetRole::Server);
    sim.set_event_campaign(true);
    sim.start_event("netevent").expect("the event starts");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_conversation_reaches_the_players_and_the_first_answer_counts() {
    let (content, subs) = install();
    let mut t = two_in_a_round(&content, &subs, "Cargo", 30.0);
    start_event(
        &mut t,
        r#"<TagAction criteria="player" tag="everybody"/>
        <ConversationAction text="Which way?" targettag="everybody">
          <Option text="left"><SetDataAction identifier="left" value="1"/></Option>
          <Option text="right"><SetDataAction identifier="right" value="1"/></Option>
        </ConversationAction>
        <EventLogAction id="way" text="They have chosen"/>
        <WaitAction time="100"/>"#,
    );
    t.run(1.0);
    let id = t.guests[0].talks().first().expect("a conversation").0;
    for g in &t.guests {
        assert_eq!(g.talks(), [(id, "Which way?", 2)], "{:?}", g.events);
    }
    let data = |t: &Table, key: &str| {
        let sim = &t.round.as_ref().expect("a round").round.sim;
        sim.event_metadata(key)
    };
    assert_eq!(data(&t, "right"), None, "it waits for an answer");
    // Ben is first; Ann's answer comes too late.
    t.guests[1].sim().event_conversation_response(id, 1);
    t.run(0.3);
    t.guests[0].sim().event_conversation_response(id, 0);
    t.run(1.0);
    assert_eq!(data(&t, "right"), Some(MetaValue::Float(1.0)));
    assert_eq!(data(&t, "left"), None);
    for g in &t.guests {
        let line = |e: &EventUi| matches!(e, EventUi::LogEntry { entry, .. } if entry == "way");
        assert!(g.events.iter().any(line), "{:?}", g.events);
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_level_seed_draws_the_mission() {
    let (content, _) = install();
    let types: Vec<String> = selectable_types(&content)
        .into_iter()
        .map(|t| t.identifier)
        .collect();
    assert!(types.iter().any(|t| t.eq_ignore_ascii_case("cargo")));
    assert!(!types.iter().any(|t| t.eq_ignore_ascii_case("goto")));
    let draw = |types: &[String], seed: &str, difficulty: f32| {
        draw_mission(&content, types, seed, difficulty, false).map(|p| p.identifier.clone())
    };
    let first = draw(&types, "abcdefgh", 30.0);
    assert!(first.is_some());
    assert_eq!(first, draw(&types, "abcdefgh", 30.0));
    let seeds = ["a", "b", "c", "d", "e", "f"].map(|s| draw(&types, s, 30.0));
    assert!(seeds.iter().any(|s| *s != seeds[0]), "{seeds:?}");
    let cargo = ["Cargo".to_owned()];
    for seed in ["a", "b", "c"] {
        let p = draw_mission(&content, &cargo, seed, 30.0, false).expect("a cargo mission");
        assert!(p.mission_type.eq_ignore_ascii_case("cargo"));
        assert!(!p.campaign_only && !p.singleplayer_only);
    }
    // Two crews are another mode; a type that does not exist draws nothing.
    assert_eq!(draw(&["nosuchtype".to_owned()], "a", 30.0), None);
}
