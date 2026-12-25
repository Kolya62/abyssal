// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rounds of two teams from the lobby to the winner, with every combat mission of the game and four
//! players: everybody has the same level and the same things, the right team wins, and the clients
//! are told. Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-pvp.md`.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::jobs::Team;
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{ClientSession, MyChoices, Phase, SessionEvent};
use abyssal_net::duel::StartWarning;
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{EndGame, JobPreference, NetCharacterInfo};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, SettingsChange, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::net::spawns::NetPlace;
use abyssal_sim::upgrades::UpgradeEntry;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::missions::combat::{Party, Standing};
use abyssal_world::round::{BuiltRound, MultiplayerRound, RoundContent, load_round_content};

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;
/// Name, team, job.
const PLAYERS: [(&str, u8, &str); 4] = [
    ("Ann", 1, "captain"),
    ("Ben", 2, "captain"),
    ("Cleo", 1, "securityofficer"),
    ("Dan", 2, "medicaldoctor"),
];

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    end: Option<EndGame>,
    /// How often it has built the round.
    built: u32,
    warning: Option<StartWarning>,
    stopped: bool,
}

struct Table {
    content: Arc<RoundContent>,
    subs: SubList,
    host: ServerSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    guests: Vec<Guest>,
    log: Vec<String>,
    now: f64,
}

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

impl Table {
    /// Everybody is in the round: a mission of this type between these submarines.
    fn begin(mission: &str, subs: [&str; 2], rules: &[(Setting, Value)]) -> Self {
        let mut table = Self::lobby(mission, subs, rules, &["engineeringrawmaterials"]);
        table.host.ask_to_start();
        table.round_begins();
        table
    }

    /// Everybody is in the lobby. Both teams have these perks and a talent point.
    fn lobby(mission: &str, subs: [&str; 2], rules: &[(Setting, Value)], perks: &[&str]) -> Self {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = Arc::new(load_round_content(&install).expect("round content"));
        let files: Vec<PathBuf> = [subs[0], subs[1], "Hemulen"]
            .iter()
            .map(|n| install.root.join(format!("Content/Submarines/{n}.sub")))
            .collect();
        let list = SubList::read(&files);
        let mut settings = ServerSettings::default();
        let text = |s: &str| Value::Text(s.to_owned());
        for (setting, value) in [
            (Setting::GameModeIdentifier, text("pvp")),
            (Setting::MissionTypes, text(mission)),
            (Setting::SelectedSubmarine, text(subs[0])),
            (Setting::SelectedShuttle, text("Hemulen")),
            (Setting::UseRespawnShuttle, Value::Bool(true)),
            (Setting::RespawnInterval, Value::Float(1.0)),
            (Setting::MinRespawnRatio, Value::Float(0.0)),
        ] {
            settings.set(setting, value);
        }
        for (setting, value) in rules {
            settings.set(*setting, value.clone());
        }
        // Beside those that cost nothing.
        for list in &mut settings.perks {
            list.push("talentpoints".to_owned());
            list.extend(perks.iter().map(|&p| p.to_owned()));
        }
        settings.extra_cargo = vec![("bikehorn".to_owned(), 3)];
        let net = Loopback::new();
        let mut host = ServerSession::new(
            net.endpoint(addr(27015)),
            ServerConfig {
                owner_key: Some(OWNER_KEY),
                ..ServerConfig::default()
            },
            settings,
            list.clone(),
            vec!["Vanilla".to_owned()],
            content.characters.species.len(),
        );
        host.set_content(Arc::clone(&content));
        host.change_settings(&SettingsChange {
            level_seed: Some("duel".to_owned()),
            ..SettingsChange::default()
        });
        host.set_enemy_sub(subs[1]);
        let mut table = Self {
            content,
            subs: list,
            host,
            round: None,
            guests: Vec::new(),
            log: Vec::new(),
            now: 1.0,
        };
        for (i, (name, team, job)) in PLAYERS.iter().enumerate() {
            let port = 40_000 + u16::try_from(i).expect("few");
            let mut session = ClientSession::new(
                net.endpoint(addr(port)),
                addr(27015),
                ClientConfig {
                    name: (*name).to_owned(),
                    owner_key: (i == 0).then_some(OWNER_KEY),
                    ..ClientConfig::default()
                },
                MyChoices {
                    name: (*name).to_owned(),
                    team: *team,
                    character: NetCharacterInfo {
                        head_tags: vec!["head1".to_owned(), "male".to_owned()],
                        jobs: vec![JobPreference {
                            job: (*job).to_owned(),
                            variant: 0,
                        }],
                        ..NetCharacterInfo::default()
                    },
                    ..MyChoices::default()
                },
                table.subs.clone(),
            );
            session.start();
            table.guests.push(Guest {
                session,
                round: None,
                end: None,
                built: 0,
                warning: None,
                stopped: false,
            });
        }
        let everybody = |t: &Self| {
            { t.guests.iter() }.all(|g| g.session.lobby().clients.len() == PLAYERS.len())
        };
        table.until("everybody in the lobby", 10.0, everybody);
        table.run(0.5);
        table
    }

    fn round_begins(&mut self) {
        self.until("everybody in the round", 60.0, |t| {
            { t.guests.iter() }.all(|g| {
                let own = g.session.round().and_then(|r| r.own());
                own.is_some() && *g.session.phase() == Phase::Round
            })
        });
        self.run(2.0);
    }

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
                        PLAYERS.len(),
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
                _ => {}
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
                "{what}: not within {seconds} s; the server says {:?}",
                self.log
            );
            self.step();
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.step();
        }
    }

    fn server(&self) -> &BuiltRound {
        &self.round.as_ref().expect("a round").round
    }

    fn sim(&mut self) -> &mut Simulation {
        &mut self.round.as_mut().expect("a round").round.sim
    }

    fn client(&self, k: usize) -> &BuiltRound {
        &self.guests[k].round.as_ref().expect("a round").round
    }

    #[track_caller]
    fn own(&self, k: usize) -> EntityId {
        let round = self.guests[k].session.round().expect("a round");
        round.own().expect("a character")
    }

    fn number(&self, k: usize) -> u8 {
        self.guests[k].session.lobby().my_session_id
    }

    /// `victim` dies by the hand of `killer`.
    fn kill(&mut self, victim: usize, killer: Option<usize>) {
        let (victim, killer) = (self.own(victim), killer.map(|k| self.own(k)));
        self.sim().net_kill(
            victim,
            CauseOfDeath {
                kind: CauseOfDeathType::Unknown,
                affliction: None,
                killer,
            },
        );
    }

    /// Everybody has the same things as the server, the same submarines at the same places, and the
    /// same teams.
    fn compare(&self) {
        let things = |sim: &Simulation| {
            let mut list: Vec<_> = sim.net_items().map(|i| (i.id.0, i.prefab)).collect();
            list.sort_unstable();
            list
        };
        let subs = |r: &BuiltRound| -> Vec<(String, [i32; 2], Team)> {
            { r.records.submarines.iter().enumerate() }
                .map(|(i, s)| {
                    let at = r.sim.physics().submarine_world_position(i);
                    let at = at.unwrap_or_default().map(|v| (v / 200.0).round() as i32);
                    (s.name.clone(), at, r.sim.submarine_team(i))
                })
                .collect()
        };
        let ours = things(&self.server().sim);
        for k in 0..self.guests.len() {
            let theirs = things(&self.client(k).sim);
            let missing: Vec<_> = ours.iter().filter(|i| !theirs.contains(i)).collect();
            let extra: Vec<_> = theirs.iter().filter(|i| !ours.contains(i)).collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "guest {k}: missing {missing:?}, extra {extra:?}"
            );
            let (a, b) = (subs(self.server()), subs(self.client(k)));
            for (a, b) in a.iter().zip(&b) {
                let near = (0..2).all(|i| (a.1[i] - b.1[i]).abs() <= 1);
                assert!(near && a.0 == b.0 && a.2 == b.2, "guest {k}: {a:?} {b:?}");
            }
            let stats = self.guests[k].session.round().expect("a round").stats();
            assert_eq!((stats.bad_events, stats.homeless), (0, 0), "guest {k}");
            assert!(stats.worst_correction < 5.0, "guest {k}: {stats:?}");
            // Everybody is aboard the same.
            let (ours, theirs) = (&self.server().sim, &self.client(k).sim);
            for c in ours.character_ids() {
                let at = |sim: &Simulation| sim.character_brief(c).map(|b| b.sub);
                if at(ours) != at(theirs) {
                    let pose = |sim: &Simulation| sim.net_pose(c).map(|p| (p.position, p.sub));
                    let there = format!("{:?} {:?}", pose(ours), pose(theirs));
                    panic!(
                        "guest {k}: {c:?} is in {:?}, not {:?}: {there}",
                        at(theirs),
                        at(ours)
                    );
                }
            }
        }
    }

    fn standing(round: &BuiltRound) -> &Standing {
        &round
            .campaign
            .missions
            .combat()
            .expect("a fight")
            .1
            .standing
    }

    /// What everybody has been told when the round is over; the winner's number.
    fn end(&mut self, seconds: f64) -> u8 {
        let start = self.now;
        while self.now < start + seconds && self.guests.iter().any(|g| g.end.is_none()) {
            self.step();
        }
        if self.guests.iter().any(|g| g.end.is_none()) {
            let missions = &self.server().campaign.missions;
            let states: Vec<_> = { missions.list.iter() }.map(|m| m.mission.state).collect();
            let fight = missions.combat().expect("a fight").1;
            panic!(
                "no end: states {states:?}, {fight:?}; the server says {:?}",
                self.log
            );
        }
        let ends: Vec<&EndGame> = self.guests.iter().filter_map(|g| g.end.as_ref()).collect();
        for end in &ends {
            assert_eq!(end.winning_team, ends[0].winning_team);
            assert_eq!(end.missions.len(), 1);
            assert_eq!(end.missions[0].completed, end.winning_team != 0);
        }
        ends[0].winning_team
    }

    fn team(&self, k: usize) -> Team {
        let own = self.own(k);
        let info = self.server().sim.character_info(own).expect("a person");
        info.team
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
                    self.built += 1;
                    self.session.round_built(running, checks);
                }
                SessionEvent::StartWarned(warning) => self.warning = Some(*warning),
                SessionEvent::StartStopped => self.stopped = true,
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
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_last_submarine_with_a_crew_wins() {
    let mut t = Table::begin("SubVsSubCombat", ["Dugong", "Orca"], &[]);
    t.compare();
    assert_eq!(
        [0, 1, 2, 3].map(|k| t.team(k)),
        [Team::Team1, Team::Team2, Team::Team1, Team::Team2]
    );
    // Each crew is aboard its own submarine, one at each end of the level.
    let round = t.server();
    let home = |team| round.sim.home_submarine(team).expect("a submarine");
    let (first, second) = (home(Team::Team1), home(Team::Team2));
    assert_eq!(round.records.submarines[first].name, "Dugong");
    assert_eq!(round.records.submarines[second].name, "Orca");
    for k in 0..4 {
        let at = round.sim.character_brief(t.own(k)).expect("somebody").sub;
        assert_eq!(at, Some(if k % 2 == 0 { first } else { second }), "{k}");
    }
    let x = |s| round.sim.physics().submarine_world_position(s).unwrap()[0];
    let [a, b] = round.sim.level_route().expect("a level").start_exit;
    let far = (x(second) - a).abs();
    eprintln!("start {a} {b}, first {}, second {}", x(first), x(second));
    assert!((x(first) - a).abs() < far, "the second is at the other end");
    // Nobody comes back in this mission: no shuttle.
    let subs = &round.records.submarines;
    assert!(subs.iter().all(|s| s.name != "Hemulen"), "no shuttles");
    // Both have things of their own, and what their perks bring.
    for (s, team) in [(first, Team::Team1), (second, Team::Team2)] {
        assert!(round.sim.initial_supplies_spawned(s), "supplies in {s}");
        for (name, round) in [("server", round), ("client", t.client(0))] {
            let hard = |u: &UpgradeEntry| match u {
                UpgradeEntry::Known(u) => {
                    u.identifier.eq_ignore_ascii_case("increasewallhealth") && u.level == 2
                }
                UpgradeEntry::Unknown(_) => false,
            };
            let walls = round.records.submarines[s].entities.iter();
            let steel = walls.filter(|e| round.sim.upgrades_of(e.id).iter().any(hard));
            assert!(
                steel.count() > 10,
                "{name}: the walls of {team:?} are harder"
            );
        }
        let alloy = { round.sim.net_items() }
            .filter(|i| t.content.prefabs.items[i.prefab].identifier == "titaniumaluminiumalloy");
        assert!(alloy.count() > 0, "raw materials");
    }
    for k in 0..4 {
        let info = round.sim.character_info(t.own(k)).expect("a person");
        assert_eq!(info.additional_talent_points, 3, "{k}");
    }

    t.kill(1, Some(0));
    t.run(1.0);
    assert!(t.guests.iter().all(|g| g.end.is_none()), "Dan stands");
    t.kill(3, Some(2));
    t.run(1.0);
    for k in 0..4 {
        let tallies = &Table::standing(t.client(k)).tallies;
        let of = |k: usize| {
            let who = Party::Client(t.number(k));
            let tally = tallies.iter().find(|x| x.who == who);
            tally.map_or((0, 0), |x| (x.deaths, x.kills))
        };
        assert_eq!([0, 1, 2, 3].map(of), [(0, 1), (1, 0), (0, 1), (1, 0)]);
    }
    assert_eq!(t.end(10.0), 1);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn kills_decide_in_an_outpost() {
    let rules = [(Setting::WinScorePvP, Value::Int(20))];
    let mut t = Table::begin("OutpostCombat", ["Dugong", "Orca"], &rules);
    t.compare();
    let round = t.server();
    let outpost = round.level.start_outpost.expect("an outpost");
    eprintln!("the outpost: {}", round.records.submarines[outpost].name);
    let kinds = { round.records.submarines.iter() }.map(|s| s.sub_type.to_lowercase());
    assert!(
        kinds.clone().all(|k| k != "player"),
        "nobody has a submarine"
    );
    let place = |t: &Table, k: usize| {
        let who = t.server().sim.character_brief(t.own(k));
        who.expect("somebody")
    };
    for k in 0..4 {
        assert_eq!(place(&t, k).sub, Some(outpost), "{k}");
    }
    assert!(t.server().info.npcs.is_empty(), "nobody lives there");

    let before = t.own(0);
    t.kill(0, Some(3));
    t.run(1.0);
    for k in 0..4 {
        assert_eq!(Table::standing(t.client(k)).scores, [0, 10]);
    }
    let own = t.guests[0].session.round().expect("a round").own();
    assert_eq!(own, None, "the dead control nobody");
    // Ann comes back in the outpost, once the quiet beginning is over.
    t.until("Ann is back", 80.0, |t| {
        let round = t.guests[0].session.round().expect("a round");
        round.own().is_some_and(|c| {
            let brief = t.server().sim.character_brief(c);
            brief.is_some_and(|b| b.alive)
        })
    });
    // The new body may well have the number of the old one, which is free again.
    assert_eq!(place(&t, 0).sub, Some(outpost));
    assert_eq!(t.team(0), Team::Team1);
    eprintln!("Ann was {before:?}, is {:?}", t.own(0));
    t.run(2.0);
    t.compare();
    t.kill(2, Some(1));
    assert_eq!(t.end(10.0), 2);
}

/// The mission of the Home & Harbor DLC.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_submarine_attacks_an_outpost() {
    let mut t = Table::begin("SubVsOutpostCombat", ["Dugong", "Orca"], &[]);
    t.compare();
    let round = t.server();
    let outpost = round.level.start_outpost.expect("an outpost");
    assert_eq!(round.sim.submarine_team(outpost), Team::Team1, "theirs");
    let home = |team| round.sim.home_submarine(team).expect("a submarine");
    let (first, second) = (home(Team::Team1), home(Team::Team2));
    let near = [first, second].map(|s| round.sim.connected_submarines(s));
    eprintln!(
        "{:?}; connected {near:?}, outpost {outpost}",
        round.level.placement
    );
    assert!(near[0].contains(&outpost), "the first is docked");
    assert!(!round.sim.connected_submarines(outpost).contains(&second));
    for k in 0..4 {
        let at = round.sim.character_brief(t.own(k)).expect("somebody").sub;
        assert_eq!(at, Some(if k % 2 == 0 { outpost } else { second }), "{k}");
    }
    t.kill(0, Some(1));
    t.kill(2, Some(3));
    assert_eq!(t.end(10.0), 2);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_beacon_station_belongs_to_who_holds_it() {
    let rules = [(Setting::WinScorePvP, Value::Int(5))];
    let mut t = Table::begin("KingOfTheHull", ["Dugong", "Dugong"], &rules);
    t.compare();
    let round = t.server();
    let station = round.sim.beacon_station().expect("a beacon station").sub;
    let subs = &round.records.submarines;
    let shuttles = subs.iter().filter(|s| s.name == "Hemulen").count();
    assert_eq!(shuttles, 2, "one for each team");
    let at = round.sim.physics().submarine_world_position(station);
    let points = { round.sim.waypoints().iter() }.filter(|p| p.sub == station);
    let inside = { points.map(|p| round.sim.spawn_point_position(p)) }.next();
    let inside = inside.or(at).expect("a place");
    let markers = t.client(1).sim.mission_markers().len();
    assert!(markers > 0, "it is on the sonar");
    let ben = t.own(1);
    t.sim().teleport_character(ben, inside);
    t.run(3.0);
    for k in 0..4 {
        let [a, b] = Table::standing(t.client(k)).scores;
        assert!(a == 0 && b >= 1, "guest {k}: {a}:{b}");
    }
    assert_eq!(t.end(15.0), 2);
}

/// The items of a kind and how much is in them.
fn filled(round: &BuiltRound, content: &RoundContent, kind: &str) -> Vec<(EntityId, usize)> {
    let sim = &round.sim;
    let is = |prefab: usize| {
        let prefab = &content.prefabs.items[prefab];
        prefab.identifier.eq_ignore_ascii_case(kind)
    };
    let holder = |id| match sim.net_item(id)?.place {
        NetPlace::Inventory { owner, .. } => Some(owner),
        NetPlace::World { .. } => None,
    };
    let holders: Vec<EntityId> = sim.net_items().filter_map(|i| holder(i.id)).collect();
    { sim.net_items() }
        .filter(|i| is(i.prefab))
        .map(|i| (i.id, holders.iter().filter(|h| **h == i.id).count()))
        .collect()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn perks_put_turrets_on_empty_mounts() {
    let perks = ["slotcoilgunturret"];
    let mut t = Table::lobby("SubVsSubCombat", ["Dugong", "Orca"], &[], &perks);
    t.host.ask_to_start();
    t.round_begins();
    t.compare();
    assert!(t.guests.iter().all(|g| g.warning.is_none()));
    assert!(t.guests.iter().all(|g| g.built == 2), "with what was told");
    let mounts = |r: &BuiltRound| filled(r, &t.content, "turrethardpoint").len();
    let loaders = filled(t.server(), &t.content, "coilgunloader");
    let new: Vec<_> = loaders.iter().filter(|l| l.0.0 > 60_000).collect();
    assert_eq!((mounts(t.server()), new.len()), (0, 2), "{loaders:?}");
    assert!(new.iter().all(|l| l.1 > 0), "they come with shells");
    let horns = |r: &BuiltRound| filled(r, &t.content, "bikehorn").len();
    assert!(horns(t.server()) >= 6, "three in each submarine");
    for k in 0..4 {
        assert_eq!(horns(t.client(k)), horns(t.server()), "{k}");
        assert_eq!(filled(t.client(k), &t.content, "coilgunloader"), loaders);
        assert_eq!(mounts(t.client(k)), 0, "{k}");
    }

    // Somebody who comes back hears of it too.
    t.guests[3].session.leave_round();
    t.guests[3].round = None;
    t.run(2.0);
    t.guests[3].session.join_round();
    t.until("Dan is back", 60.0, |t| {
        let session = &t.guests[3].session;
        *session.phase() == Phase::Round && session.round().is_some_and(|r| r.synced())
    });
    t.run(1.0);
    assert_eq!(t.guests[3].built, 4);
    assert_eq!(filled(t.client(3), &t.content, "coilgunloader"), loaders);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_perk_without_a_mount_is_a_reason_to_think_again() {
    let perks = ["slotcoilgunturret"];
    let mut t = Table::lobby("SubVsSubCombat", ["Dugong", "Selkie"], &[], &perks);
    let number = |id: &str| {
        let all = &t.content.crew.perks.all;
        all.iter()
            .find(|p| p.identifier == id)
            .expect("a perk")
            .numeric_id
    };
    let expected = StartWarning {
        seconds: 15.0,
        first: ("Dugong".to_owned(), Vec::new()),
        second: ("Selkie".to_owned(), vec![number(perks[0])]),
    };
    t.host.ask_to_start();
    t.run(1.0);
    for g in &t.guests {
        assert_eq!(g.warning.as_ref(), Some(&expected));
        assert_eq!(*g.session.phase(), Phase::Lobby);
    }
    t.guests[2].session.stop_start();
    t.run(20.0);
    assert!(t.guests.iter().all(|g| g.stopped));
    assert!(t.round.is_none(), "it was stopped");

    t.host.ask_to_start();
    t.run(13.0);
    assert!(t.round.is_none(), "there is still time");
    t.round_begins();
    t.compare();
    let of = |kind: &str| filled(t.server(), &t.content, kind);
    let new = of("coilgunloader")
        .iter()
        .filter(|l| l.0.0 > 60_000)
        .count();
    assert_eq!(new, 1, "only the first submarine has a mount");
}
