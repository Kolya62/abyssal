// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A server and its players around one table: real sessions and rounds over a loopback, without a
//! window. Needs the game install.

use std::net::SocketAddr;
use std::sync::Arc;

use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{ClientSession, MyChoices, Phase, ServerCommand, SessionEvent};
use abyssal_net::honours::Growth;
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{EndGame, JobPreference, NetCharacterInfo};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::ServerSettings;
use abyssal_net::structs::PeerDisconnect;
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::{MultiplayerRound, RoundContent, load_round_content};

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

/// A player.
pub struct Guest {
    pub session: ClientSession<LoopbackEndpoint>,
    pub round: Option<MultiplayerRound>,
    pub left: Option<PeerDisconnect>,
    pub ended: Option<EndGame>,
    pub read: Vec<String>,
    /// The achievements the server has told of, and the numbers that have grown.
    pub honours: Vec<String>,
    pub numbers: Vec<Growth>,
}

impl Guest {
    fn step(&mut self, content: &Arc<RoundContent>, now: f64) {
        if self.left.is_some() {
            return;
        }
        if *self.session.phase() == Phase::Round
            && let Some(built) = &mut self.round
        {
            if let Some(running) = self.session.round_mut() {
                running.before_tick(&mut built.round.sim, now);
            }
            built.round.sim.tick();
            self.session
                .after_tick(&mut built.round.view(), TICK as f32);
        }
        let sim = self.round.as_mut().map(|r| &mut r.round.sim);
        self.session.update(sim, now);
        while let Some(event) = self.session.poll_event() {
            match event {
                SessionEvent::BuildRound(start) => {
                    let subs = self.session.subs();
                    let (built, running, checks) =
                        build_client_round(content, subs, &start, 99, None)
                            .expect("the client's round");
                    self.round = Some(built);
                    self.session.round_built(running, checks);
                }
                SessionEvent::Chat(message) => self.read.push(message.text),
                SessionEvent::Honoured(name) => self.honours.push(name),
                SessionEvent::Grown(growth) => self.numbers.push(growth),
                SessionEvent::RoundFailed(why) => panic!("the round failed: {why}"),
                SessionEvent::RoundEnded(end) => self.ended = Some(end),
                SessionEvent::Disconnected(d) => self.left = Some(d),
                _ => {}
            }
        }
    }
}

/// The server and its players.
pub struct Table {
    pub content: Arc<RoundContent>,
    pub subs: SubList,
    pub host: ServerSession<LoopbackEndpoint>,
    pub round: Option<MultiplayerRound>,
    pub guests: Vec<Guest>,
    pub net: Loopback,
    pub now: f64,
}

impl Table {
    pub fn new(settings: ServerSettings) -> Self {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = Arc::new(load_round_content(&install).expect("round content"));
        let files =
            ["Dugong", "Hemulen"].map(|n| install.root.join(format!("Content/Submarines/{n}.sub")));
        let subs = SubList::read(&files);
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
        // Missions are drawn from it.
        host.set_content(Arc::clone(&content));
        Self {
            content,
            subs,
            host,
            round: None,
            guests: Vec::new(),
            net,
            now: 1.0,
        }
    }

    pub fn join(&mut self, name: &str, job: &str) {
        let looks = NetCharacterInfo {
            head_tags: vec!["head1".to_owned(), "male".to_owned()],
            ..NetCharacterInfo::default()
        };
        self.join_as(name, job, looks);
    }

    /// Joins as somebody who looks like this.
    pub fn join_as(&mut self, name: &str, job: &str, looks: NetCharacterInfo) {
        let first = self.guests.is_empty();
        let port = 40_000 + u16::try_from(self.guests.len()).expect("few");
        let mut session = ClientSession::new(
            self.net.endpoint(addr(port)),
            addr(27015),
            ClientConfig {
                name: name.to_owned(),
                owner_key: first.then_some(OWNER_KEY),
                ..ClientConfig::default()
            },
            MyChoices {
                name: name.to_owned(),
                character: NetCharacterInfo {
                    jobs: vec![JobPreference {
                        job: job.to_owned(),
                        variant: 0,
                    }],
                    ..looks
                },
                ..MyChoices::default()
            },
            self.subs.clone(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            left: None,
            ended: None,
            read: Vec::new(),
            honours: Vec::new(),
            numbers: Vec::new(),
        });
    }

    pub fn step(&mut self) {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.round {
            self.host.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
            self.host.after_tick(&mut built.round, TICK as f32);
        }
        let round = self.round.as_mut().map(|r| &mut r.round);
        self.host.update(round, now);
        while let Some(event) = self.host.poll_event() {
            if let HostEvent::BuildRound(start) = event {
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
        }
        for guest in &mut self.guests {
            guest.step(&self.content, now);
        }
    }

    pub fn until(&mut self, what: &str, seconds: f64, done: impl Fn(&Self) -> bool) {
        let end = self.now + seconds;
        while !done(self) {
            assert!(self.now < end, "{what}: not within {seconds} s");
            self.step();
        }
    }

    pub fn pass(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.step();
        }
    }

    pub fn server(&mut self) -> &mut Simulation {
        &mut self.round.as_mut().expect("a round").round.sim
    }

    pub fn own(&self, k: usize) -> EntityId {
        let round = self.guests[k].session.round().expect("a round");
        round.own().expect("a character")
    }

    /// The owner, who has joined first, starts a round.
    pub fn start(&mut self) {
        let start = ServerCommand::StartRound {
            continue_campaign: false,
        };
        self.guests[0].session.command(&start);
    }

    /// Everybody plays: they have built the round and have a character.
    pub fn all_play(&mut self) {
        self.until("everybody plays", 90.0, |t| {
            { t.guests.iter() }.all(|g| {
                *g.session.phase() == Phase::Round
                    && g.session.round().is_some_and(|r| r.own().is_some())
            })
        });
    }
}
