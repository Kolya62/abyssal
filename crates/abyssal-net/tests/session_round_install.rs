// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A whole session in one process: clients join an Abyssal server, play a real round and come back
//! to the lobby. Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-lobby.md`, `docs/specs/net-round-start.md`,
//! `docs/specs/net-client-simulation.md`.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::talents::record::IdentifierSet;
use abyssal_net::chat::{ChatMessageType, ChatMode};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientSession, MyChoices, Phase, ServerCommand, SessionEvent, permission,
};
use abyssal_net::files::FileNews;
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{JobPreference, NetCharacterInfo};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::{ListedSub, SubList};
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::sim::characters::anim::MovementInput;
use abyssal_sim::sim::crew::orders::{Order, OrderTarget};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::{MultiplayerRound, RoundContent, load_round_content};

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

struct Host {
    session: ServerSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    log: Vec<String>,
}

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    chat: Vec<String>,
    walk: MovementInput,
    ended: bool,
}

struct Table {
    content: Arc<RoundContent>,
    subs: SubList,
    host: Host,
    guests: Vec<Guest>,
    net: Loopback,
    now: f64,
}

impl Table {
    fn new() -> Self {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = Arc::new(load_round_content(&install).expect("round content"));
        let files: Vec<PathBuf> = ["Dugong", "Hemulen"]
            .iter()
            .map(|n| install.root.join(format!("Content/Submarines/{n}.sub")))
            .collect();
        let subs = SubList::read(&files);
        assert_eq!(subs.subs.len(), 2);
        let mut settings = ServerSettings::default();
        settings.set(Setting::ServerName, Value::Text("Test".to_owned()));
        settings.set(Setting::SelectedSubmarine, Value::Text("Dugong".to_owned()));
        settings.set(Setting::SelectedShuttle, Value::Text("Hemulen".to_owned()));
        settings.set(Setting::UseRespawnShuttle, Value::Bool(true));
        settings.set(Setting::RespawnInterval, Value::Float(1.0));
        let net = Loopback::new();
        let session = ServerSession::new(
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
        Self {
            content,
            subs,
            host: Host {
                session,
                round: None,
                log: Vec::new(),
            },
            guests: Vec::new(),
            net,
            now: 1.0,
        }
    }

    fn join(&mut self, name: &str, owner: bool, job: &str) {
        let subs = self.subs.clone();
        self.join_with(name, owner, job, subs);
    }

    fn join_with(&mut self, name: &str, owner: bool, job: &str, subs: SubList) {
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
                        job: job.to_owned(),
                        variant: 0,
                    }],
                    ..NetCharacterInfo::default()
                },
                ..MyChoices::default()
            },
            subs,
        );
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            chat: Vec::new(),
            walk: MovementInput::default(),
            ended: false,
        });
    }

    /// One tick of everybody.
    fn step(&mut self) {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.host.round {
            self.host.session.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
            self.host.session.after_tick(&mut built.round, TICK as f32);
        }
        self.host
            .session
            .update(self.host.round.as_mut().map(|r| &mut r.round), now);
        while let Some(event) = self.host.session.poll_event() {
            match event {
                HostEvent::BuildRound(start) => {
                    let (mut built, round, checks) = build_server_round(
                        &self.content,
                        &self.subs,
                        &start,
                        2,
                        self.host.session.respawn_rules(),
                        self.host.session.settings().event_times(),
                        7,
                    )
                    .expect("the server's round");
                    self.host
                        .session
                        .round_built(round, &mut built.round, &checks, now);
                    self.host.round = Some(built);
                }
                HostEvent::RoundEnded => self.host.round = None,
                HostEvent::Log(line) => self.host.log.push(line),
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
            assert!(self.now < end, "{what}: not within {seconds} s");
            self.step();
        }
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.step();
        }
    }

    fn server(&self) -> &Simulation {
        &self.host.round.as_ref().expect("a round").round.sim
    }

    fn client(&self, k: usize) -> &Simulation {
        &self.guests[k].round.as_ref().expect("a round").round.sim
    }
}

impl Guest {
    fn step(&mut self, content: &Arc<RoundContent>, now: f64) {
        if *self.session.phase() == Phase::Round
            && let Some(built) = &mut self.round
        {
            let sim = &mut built.round.sim;
            if let Some(running) = self.session.round_mut() {
                if let Some(own) = running.own() {
                    sim.set_character_input(own, Some(self.walk));
                }
                running.before_tick(sim, now);
            }
            sim.tick();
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
                SessionEvent::Chat(m) => self.chat.push(m.text),
                SessionEvent::RoundEnded(_) => {
                    self.round = None;
                    self.ended = true;
                }
                SessionEvent::File(FileNews::Received { data, .. }) => {
                    let folder = std::env::temp_dir()
                        .join(format!("abyssal-session-{}", std::process::id()));
                    let wanted = self.session.missing_subs();
                    let sub = { wanted.iter() }
                        .find_map(|w| ListedSub::from_download(&folder, w, &data).ok())
                        .expect("a submarine that was missing");
                    self.session.add_sub(sub);
                }
                SessionEvent::File(news) => panic!("a file: {news:?}"),
                SessionEvent::RoundFailed(why) => panic!("the round failed: {why}"),
                SessionEvent::Disconnected(d) => panic!("disconnected: {d:?}"),
                _ => {}
            }
        }
    }
}

/// What the two simulations hold: every item's prefab and place, every character.
fn inventory(sim: &Simulation) -> Vec<(u16, usize, Option<u16>, i32)> {
    let mut parents = std::collections::HashMap::new();
    for (owner, _, slots) in sim.net_contents() {
        for item in slots.iter().flatten() {
            parents.insert(item.0, owner.0);
        }
    }
    let mut list: Vec<_> = sim
        .net_items()
        .map(|i| {
            let parent = parents.get(&i.id.0).copied();
            (i.id.0, i.prefab, parent, i.condition.round() as i32)
        })
        .collect();
    list.sort_unstable();
    list
}

fn assert_same_items(table: &Table, k: usize, slack: usize) {
    let (a, b) = (inventory(table.server()), inventory(table.client(k)));
    let ids = |l: &[(u16, usize, Option<u16>, i32)]| -> Vec<(u16, usize)> {
        l.iter().map(|i| (i.0, i.1)).collect()
    };
    let (ia, ib) = (ids(&a), ids(&b));
    let missing: Vec<_> = ia.iter().filter(|i| !ib.contains(i)).collect();
    let extra: Vec<_> = ib.iter().filter(|i| !ia.contains(i)).collect();
    assert!(
        missing.len() + extra.len() <= slack,
        "guest {k}: missing {missing:?}, extra {extra:?}"
    );
    let prefabs = &table.content.prefabs.items;
    let differ: Vec<_> = a
        .iter()
        .filter_map(|i| {
            let other = b.iter().find(|o| o.0 == i.0)?;
            (other.2 != i.2 || (other.3 - i.3).abs() > 2)
                .then(|| (&prefabs[i.1].identifier, i, other))
        })
        .collect();
    for d in differ.iter().take(20) {
        eprintln!("guest {k}: {d:?}");
    }
    assert!(
        differ.len() <= slack,
        "guest {k}: {} items differ",
        differ.len()
    );
}

fn distance(table: &Table, k: usize, character: EntityId) -> f32 {
    let at = |sim: &Simulation| sim.net_pose(character).map(|p| p.position).expect("a pose");
    let (a, b) = (at(table.server()), at(table.client(k)));
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn two_players_and_a_late_one_play_a_round() {
    let mut t = Table::new();
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.until("both in the lobby", 10.0, |t| {
        t.guests.iter().all(|g| {
            *g.session.phase() == Phase::Lobby
                && g.session.lobby().clients.len() == 2
                && !g.session.lobby().subs.is_empty()
        })
    });
    assert!(t.guests[0].session.lobby().may(permission::ALL));
    assert!(!t.guests[1].session.lobby().may(permission::MANAGE_ROUND));
    assert_eq!(t.guests[1].session.lobby().sub.name, "Dugong");
    assert_eq!(
        t.guests[1]
            .session
            .lobby()
            .settings
            .text(Setting::ServerName),
        "Test"
    );

    // Chat, and a command only one of them may give.
    t.guests[1]
        .session
        .say("hello", ChatMessageType::Default, ChatMode::None);
    t.guests[1].session.command(&ServerCommand::StartRound {
        continue_campaign: false,
    });
    t.run(1.0);
    assert!(t.guests[0].chat.iter().any(|c| c == "hello"));
    assert_eq!(*t.guests[1].session.phase(), Phase::Lobby);

    t.guests[0].session.command(&ServerCommand::StartRound {
        continue_campaign: false,
    });
    t.until("both in the round", 30.0, |t| {
        t.guests.iter().all(|g| {
            g.session
                .round()
                .is_some_and(|r| r.own().is_some() && *g.session.phase() == Phase::Round)
        })
    });
    let own = |t: &Table, k: usize| {
        t.guests[k]
            .session
            .round()
            .and_then(abyssal_net::client_round::ClientRound::own)
            .expect("a character")
    };
    let (ann, ben) = (own(&t, 0), own(&t, 1));
    assert_ne!(ann, ben);
    let job = |t: &Table, c: EntityId| {
        let info = t.server().character_info(c).cloned().expect("a person");
        info.job.map(|j| j.identifier().to_lowercase())
    };
    assert_eq!(job(&t, ann).as_deref(), Some("captain"));
    assert_eq!(job(&t, ben).as_deref(), Some("engineer"));

    // Everybody walks; their own machines, the server and the other one agree where they are.
    let place = |t: &Table, c: EntityId| t.server().net_pose(c).expect("a pose").position;
    t.run(1.0);
    let before = [place(&t, ann), place(&t, ben)];
    t.guests[0].walk.right = true;
    t.guests[1].walk.left = true;
    t.run(1.5);
    t.guests[0].walk = MovementInput::default();
    t.guests[1].walk = MovementInput::default();
    t.run(3.0);
    for (from, c) in before.into_iter().zip([ann, ben]) {
        let to = place(&t, c);
        eprintln!("{} went from {from:?} to {to:?}", c.0);
        assert!((to[0] - from[0]).abs() > 0.3, "{} has not moved", c.0);
    }
    for k in 0..2 {
        for c in [ann, ben] {
            let d = distance(&t, k, c);
            assert!(d < 0.15, "guest {k} sees {} off by {d} m", c.0);
        }
        let stats = t.guests[k]
            .session
            .round()
            .expect("a round")
            .stats()
            .clone();
        eprintln!("guest {k}: {stats:?}");
        assert_eq!((stats.bad_events, stats.homeless), (0, 0));
        let crew = t.client(k).crew_members();
        assert_eq!(crew, t.server().crew_members(), "guest {k}");
        assert_eq!(crew.len(), 2, "the players are the crew");
        assert!(stats.worst_correction < 0.5, "{stats:?}");
        assert_same_items(&t, k, 0);
    }

    // What a player does with their things the server and the others see.
    let things = |sim: &Simulation, c: EntityId| {
        let inventory = sim.net_inventory(c, 0).expect("an inventory");
        (inventory, sim.net_slots(inventory))
    };
    let (_, before) = things(t.client(1), ben);
    let dropped = *before.iter().flatten().last().expect("something carried");
    eprintln!("Ben drops {}", dropped.0);
    t.guests[1]
        .round
        .as_mut()
        .expect("a round")
        .round
        .sim
        .drop_item(dropped, Some(ben));
    t.run(2.0);
    let (_, after) = things(t.server(), ben);
    assert!(!after.iter().flatten().any(|i| *i == dropped));
    assert_eq!(after, things(t.client(1), ben).1);
    assert_eq!(after, things(t.client(0), ben).1);
    for k in 0..2 {
        assert_same_items(&t, k, 0);
    }

    // Ann tells Ben to wait: the server gives the order, everybody sees it and Ben hears it.
    let sim = &mut t.guests[0].round.as_mut().expect("a round").round.sim;
    let wait = sim.order_prefabs().get("wait").expect("an order").clone();
    let mut order = Order::new(wait);
    order.giver = Some(ann);
    order.target = OrderTarget::Position {
        pos: sim.npc_position(ann).expect("a place"),
        hull: None,
    };
    assert!(sim.issue_order(Some(ben), order, "", true));
    assert!(
        sim.character_orders(ben).is_empty(),
        "only the server gives it"
    );
    let heard = t.guests[1].chat.len();
    t.run(1.0);
    let orders = |sim: &Simulation| {
        let all = sim.character_orders(ben);
        all.iter()
            .map(|o| (o.identifier().to_owned(), o.giver, o.target.clone()))
            .collect::<Vec<_>>()
    };
    let given = orders(t.server());
    assert_eq!(given.len(), 1, "{given:?}");
    assert_eq!((given[0].0.as_str(), given[0].1), ("wait", Some(ann)));
    for k in 0..2 {
        assert_eq!(orders(t.client(k)), given, "guest {k}");
    }
    let lines = &t.guests[1].chat[heard..];
    eprintln!("Ben hears {lines:?}");
    assert!(lines.iter().any(|l| !l.is_empty()), "Ben hears nothing");

    // She marks what he has dropped as not to be tidied: that holds for the whole crew.
    let sim = &mut t.guests[0].round.as_mut().expect("a round").round.sim;
    let ignore = sim.order_prefabs().get("ignorethis").cloned();
    let mut order = Order::new(ignore.expect("an order"));
    order.giver = Some(ann);
    order.target = OrderTarget::Entity(dropped);
    assert!(sim.issue_order(None, order, "", true));
    t.run(1.0);
    let marks = |sim: &Simulation| {
        let all = sim.active_orders();
        all.into_iter()
            .map(|o| (o.order.identifier().to_owned(), o.order.target))
            .collect::<Vec<_>>()
    };
    let marked = marks(t.server());
    assert_eq!(marked.len(), 1, "{marked:?}");
    for k in 0..2 {
        assert_eq!(marks(t.client(k)), marked, "guest {k}");
    }

    // Ben has a talent point and spends it: the server gives him the talent and tells everybody.
    let sim = &mut t.host.round.as_mut().expect("a round").round.sim;
    sim.edit_character_info(ben, |info| info.additional_talent_points = 1);
    t.run(1.0);
    let sim = &mut t.guests[1].round.as_mut().expect("a round").round.sim;
    let info = sim.character_info(ben).expect("a person").clone();
    let tree = sim.crew_content().talents.tree("engineer").cloned();
    let tree = tree.expect("a talent tree");
    let none = IdentifierSet::default();
    let all = tree.subtrees.iter().flat_map(|s| &s.stages);
    let names: Vec<String> = all.flat_map(|s| s.talents.clone()).collect();
    let viable: Vec<&String> = names
        .iter()
        .filter(|n| tree.viable(&info, n, &none))
        .take(2)
        .collect();
    assert_eq!(viable.len(), 2, "{names:?}");
    // One point is not enough for two of them, whatever the client says.
    sim.choose_talents(ben, &[viable[0].clone(), viable[1].clone()]);
    assert!(sim.active_talents(ben).is_empty());
    t.run(1.0);
    let has = |sim: &Simulation| sim.active_talents(ben);
    assert_eq!(has(t.server()).len(), 1);
    assert!(has(t.server())[0].eq_ignore_ascii_case(viable[0]));
    for k in 0..2 {
        assert_eq!(has(t.client(k)), has(t.server()), "guest {k}");
    }

    let shuttle = { t.host.round.as_ref() }
        .and_then(|r| r.shuttle)
        .expect("a shuttle");
    let place_of = |sim: &Simulation| {
        let place = sim.physics().submarine_world_position(shuttle);
        place.expect("a body")
    };
    let home = place_of(t.server());
    assert_eq!(home, place_of(t.client(0)));
    let go_over = |t: &mut Table, who: EntityId, to: EntityId| {
        let sim = &mut t.host.round.as_mut().expect("a round").round.sim;
        let at = sim.npc_position(to).expect("a place");
        assert!(sim.teleport_character(who, at));
    };
    let until_gone = |t: &mut Table| {
        let away = |sim: &Simulation| {
            let p = place_of(sim);
            (p[0] - home[0]).hypot(p[1] - home[1]) < 1.0
        };
        let guests = t.guests.len();
        for second in 0..60 {
            if away(t.server()) && (0..guests).all(|k| away(t.client(k))) {
                eprintln!("the shuttle is gone after {second} s");
                t.run(2.0);
                return;
            }
            t.run(1.0);
        }
        let on = |sim: &Simulation| {
            let aboard: Vec<_> = sim.characters_in(shuttle).iter().map(|c| c.0).collect();
            format!("{:?} with {aboard:?}", place_of(sim))
        };
        let seen: Vec<String> = (0..guests).map(|k| on(t.client(k))).collect();
        panic!(
            "the shuttle stays: home {home:?}, server {}, guests {seen:?}",
            on(t.server())
        );
    };

    // Somebody comes later.
    // She has none of the submarines and gets them from the server first.
    t.join_with("Cleo", false, "medicaldoctor", SubList::default());
    t.until("the third in the lobby", 10.0, |t| {
        t.guests[2].session.lobby().round_running
    });
    let missing = t.guests[2].session.missing_subs();
    let names: Vec<&str> = missing.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Dugong", "Hemulen"]);
    for sub in &missing {
        t.guests[2].session.request_sub(sub);
    }
    let start = t.now;
    t.until("the third has the submarines", 60.0, |t| {
        t.guests[2].session.missing_subs().is_empty()
    });
    eprintln!("the submarines took {:.1} s", t.now - start);
    let folder = std::env::temp_dir().join(format!("abyssal-session-{}", std::process::id()));
    t.guests[2].session.join_round();
    // Nobody gets a character in the first minute after the start.
    t.until("the third has a character", 100.0, |t| {
        t.guests[2]
            .session
            .round()
            .is_some_and(|r| r.synced() && r.own().is_some())
    });
    t.run(3.0);
    assert_same_items(&t, 2, 0);
    let cleo = own(&t, 2);
    assert_eq!(marks(t.server()), marked, "the mark still holds");
    assert_eq!(marks(t.client(2)), marked, "she knows of it too");
    assert_eq!(job(&t, cleo).as_deref(), Some("medicaldoctor"));
    // The shuttle has just been let go and shakes her about; the others must come to agree on her.
    let mut worst = 0.0_f32;
    for _ in 0..10 {
        worst = worst.max(distance(&t, 0, cleo));
        t.run(0.5);
    }
    eprintln!("Ann sees Cleo off by {worst} m at worst");
    assert!(worst < 1.0);
    t.until("Ann sees Cleo where she is", 10.0, |t| {
        distance(t, 0, cleo) < 0.15
    });

    // The shuttle has brought her. It is taken away as soon as she has gone over to the submarine.
    assert!(place_of(t.server())[1] < home[1]);
    go_over(&mut t, cleo, ann);
    until_gone(&mut t);

    // Ben dies, waits, and comes back the same way.
    let sim = &mut t.host.round.as_mut().expect("a round").round.sim;
    sim.net_kill(
        ben,
        abyssal_sim::sim::characters::health::CauseOfDeath {
            kind: abyssal_sim::sim::characters::health::CauseOfDeathType::Unknown,
            affliction: None,
            killer: None,
        },
    );
    // The countdown lasts a second.
    t.run(0.5);
    for k in 0..3 {
        let round = t.guests[k].session.round().expect("in the round");
        let note = round.respawn_note(t.now);
        assert!(note.is_some(), "guest {k} does not hear of it");
    }
    // His new character may well have the number of the old one, which has made room for it.
    t.until("Ben is back", 90.0, |t| {
        let now = t.guests[1].session.round().and_then(|r| r.own());
        let lives = |sim: &Simulation, c| sim.character_health(c).is_some_and(|h| !h.dead);
        now.is_some_and(|c| lives(t.server(), c) && lives(t.client(1), c))
    });
    let ben = own(&t, 1);
    t.run(5.0);
    assert_eq!(job(&t, ben).as_deref(), Some("engineer"));
    let aboard = |sim: &Simulation, c: EntityId| sim.character(c).and_then(|(_, rd)| rd.sub);
    assert_eq!(aboard(t.server(), ben), Some(shuttle));
    for k in 0..3 {
        assert_eq!(aboard(t.client(k), ben), Some(shuttle), "guest {k}");
        let (a, b) = (place_of(t.server()), place_of(t.client(k)));
        let off = (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(off < 30.0, "guest {k} sees the shuttle off by {off} px");
        assert_same_items(&t, k, 0);
    }
    assert!(place_of(t.server())[1] < home[1]);
    let suits = t.server().items_with_tag("deepdiving").len();
    // He goes over to the submarine.
    go_over(&mut t, ben, ann);
    until_gone(&mut t);
    assert!(t.server().items_with_tag("deepdiving").len() < suits);
    assert!(t.server().character_health(ben).is_some_and(|h| !h.dead));
    for k in 0..3 {
        assert_same_items(&t, k, 0);
        assert!(distance(&t, k, ben) < 0.15);
    }

    // The one who may ends it.
    t.guests[0].session.command(&ServerCommand::EndRound {
        save: false,
        quit_campaign: false,
    });
    t.until("everybody back in the lobby", 5.0, |t| {
        t.guests.iter().all(|g| g.ended)
    });
    assert!(t.host.round.is_none());
    std::fs::remove_dir_all(folder).expect("removes the downloads");
}
