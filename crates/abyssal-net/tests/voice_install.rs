// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat through a whole server: players and a spectator talk in the lobby and in a real round,
//! near, far and over the radio. No sound device is touched: the voices are computed. Needs the game
//! install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-voice.md` §4, §5.

use std::net::SocketAddr;
use std::sync::Arc;

use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{ClientSession, MyChoices, Phase, ServerCommand, SessionEvent};
use abyssal_net::round_build::{build_client_round, build_server_round};
use abyssal_net::round_messages::{JobPreference, NetCharacterInfo};
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, SettingsChange, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_net::voice::{FRAME, MAX_PACKET, RATE, SpokenVoice};
use abyssal_platform::GameInstall;
use abyssal_sim::sim::crew::chat::Speech;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::{MultiplayerRound, RoundContent, load_round_content};
use opus_pure::{Application, OpusEncoder};

const TICK: f64 = 1.0 / 60.0;
const OWNER_KEY: i32 = 4711;
const ANN: usize = 0;
const BEN: usize = 1;
const EVE: usize = 2;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    heard: Vec<SpokenVoice>,
}

struct Table {
    content: Arc<RoundContent>,
    subs: SubList,
    host: ServerSession<LoopbackEndpoint>,
    round: Option<MultiplayerRound>,
    guests: Vec<Guest>,
    net: Loopback,
    now: f64,
    encoder: OpusEncoder,
    said: usize,
}

impl Table {
    fn new() -> Self {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = Arc::new(load_round_content(&install).expect("round content"));
        let files =
            ["Dugong", "Hemulen"].map(|n| install.root.join(format!("Content/Submarines/{n}.sub")));
        let subs = SubList::read(&files);
        let mut settings = ServerSettings::default();
        settings.set(Setting::SelectedSubmarine, Value::Text("Dugong".to_owned()));
        let net = Loopback::new();
        let host = ServerSession::new(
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
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).expect("encoder");
        encoder.bitrate_bps = 16_000;
        Self {
            content,
            subs,
            host,
            round: None,
            guests: Vec::new(),
            net,
            now: 1.0,
            encoder,
            said: 0,
        }
    }

    fn join(&mut self, name: &str, job: &str, spectate: bool) {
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
                    head_tags: vec!["head1".to_owned(), "male".to_owned()],
                    jobs: vec![JobPreference {
                        job: job.to_owned(),
                        variant: 0,
                    }],
                    ..NetCharacterInfo::default()
                },
                spectate,
                ..MyChoices::default()
            },
            self.subs.clone(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            heard: Vec::new(),
        });
    }

    fn step(&mut self) {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.round {
            self.host.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
        }
        self.host
            .update(self.round.as_mut().map(|r| &mut r.round), now);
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

    fn until(&mut self, what: &str, seconds: f64, done: impl Fn(&Self) -> bool) {
        let end = self.now + seconds;
        while !done(self) {
            assert!(self.now < end, "{what}: not within {seconds} s");
            self.step();
        }
    }

    /// `who` talks for half a second. Returns what everybody has heard of it.
    fn talk(&mut self, who: usize, local_only: bool) -> Vec<Vec<SpokenVoice>> {
        for guest in &mut self.guests {
            guest.heard.clear();
        }
        for step in 0..45 {
            // Then silence, so that the next words are told apart.
            let packet = if step < 30 { self.packet() } else { Vec::new() };
            self.guests[who].session.speak(&packet, local_only);
            self.step();
        }
        let all = self.guests.iter_mut().map(|g| std::mem::take(&mut g.heard));
        all.collect()
    }

    /// The next 20 ms of a tone, half as loud as can be.
    fn packet(&mut self) -> Vec<u8> {
        let pcm: Vec<f32> = (self.said..self.said + FRAME)
            .map(|i| 0.5 * (std::f32::consts::TAU * 300.0 * i as f32 / RATE as f32).sin())
            .collect();
        self.said += FRAME;
        let mut packet = vec![0; MAX_PACKET];
        let len = self
            .encoder
            .encode(&pcm, FRAME, &mut packet)
            .expect("a packet");
        packet.truncate(len);
        packet
    }

    fn server(&mut self) -> &mut Simulation {
        &mut self.round.as_mut().expect("a round").round.sim
    }

    fn own(&self, k: usize) -> EntityId {
        let round = self.guests[k].session.round().expect("a round");
        round.own().expect("a character")
    }

    /// Puts a character `x` px beside another one, on the server.
    fn beside(&mut self, who: EntityId, other: EntityId, x: f32) {
        let sim = self.server();
        let at = |c| {
            abyssal_sim::sim::characters::snapshot_one(sim.world(), c)
                .expect("a character")
                .collider
                .position
        };
        let to = at(other);
        assert!(sim.teleport_character(who, [to[0] + x, to[1]]));
    }
}

impl Guest {
    fn step(&mut self, content: &Arc<RoundContent>, now: f64) {
        if *self.session.phase() == Phase::Round
            && let Some(built) = &mut self.round
        {
            let sim = &mut built.round.sim;
            if let Some(running) = self.session.round_mut() {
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
                SessionEvent::Voice(v) => self.heard.push(v),
                SessionEvent::RoundFailed(why) => panic!("the round failed: {why}"),
                SessionEvent::Disconnected(d) => panic!("disconnected: {d:?}"),
                _ => {}
            }
        }
    }
}

/// Everything of the half second has arrived: 30 packets of voice, with nothing between them lost.
fn assert_complete(heard: &[SpokenVoice], speaker: u8) {
    assert!(heard.len() >= 15, "only {} messages", heard.len());
    assert!(heard.iter().all(|v| v.speaker == speaker));
    let mut packets = std::collections::BTreeMap::new();
    for v in heard {
        for back in 0..8 {
            let number = v.window.newest.wrapping_sub(back);
            if let Some(p) = v.window.packet(number).filter(|p| !p.is_empty()) {
                packets.insert(number, p.to_vec());
            }
        }
    }
    assert_eq!(packets.len(), 30);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn players_hear_each_other_near_far_and_by_radio() {
    let mut t = Table::new();
    t.join("Ann", "captain", false);
    t.join("Ben", "engineer", false);
    t.join("Eve", "captain", true);
    t.until("all in the lobby", 10.0, |t| {
        t.guests.iter().all(|g| {
            let lobby = g.session.lobby();
            *g.session.phase() == Phase::Lobby && lobby.clients.len() == 3 && lobby.voice_chat
        })
    });
    let id = |t: &Table, k: usize| t.guests[k].session.lobby().my_session_id;
    let (ann_id, ben_id) = (id(&t, ANN), id(&t, BEN));

    // The lobby: everybody but the speaker.
    let heard = t.talk(ANN, true);
    assert!(heard[ANN].is_empty(), "nobody hears themself");
    for k in [BEN, EVE] {
        assert_complete(&heard[k], ann_id);
        assert!(heard[k].iter().all(|v| v.distance == 0.0 && !v.radio));
        assert!(heard[k].iter().all(|v| v.window.local_only));
    }

    // Muted by the server, and back.
    let mute = |line: &str| ServerCommand::Console {
        line: line.to_owned(),
        cursor: [0.0; 2],
    };
    // Ben may not, Ann (the owner) may.
    t.guests[BEN].session.command(&mute("mute Ann"));
    assert_complete(&t.talk(ANN, false)[BEN], ann_id);
    t.guests[ANN].session.command(&mute("mute \"Ann\""));
    t.until("the list tells it", 2.0, |t| {
        let clients = &t.guests[BEN].session.lobby().clients;
        clients.iter().any(|c| c.session_id == ann_id && c.muted)
    });
    assert!(t.talk(ANN, false).iter().all(Vec::is_empty));
    assert_complete(&t.talk(BEN, false)[ANN], ben_id);
    t.host.set_muted("Ann", false);
    t.until("the list tells it", 2.0, |t| {
        let clients = &t.guests[BEN].session.lobby().clients;
        clients.iter().all(|c| !c.muted)
    });
    assert_complete(&t.talk(ANN, false)[BEN], ann_id);

    t.guests[ANN].session.command(&ServerCommand::StartRound {
        continue_campaign: false,
    });
    t.until("everybody in the round", 60.0, |t| {
        t.guests.iter().enumerate().all(|(k, g)| {
            *g.session.phase() == Phase::Round
                && (k == EVE || g.session.round().is_some_and(|r| r.own().is_some()))
        })
    });
    let (ann, ben) = (t.own(ANN), t.own(BEN));
    let range = t.server().voice_radio(ben).expect("a headset");
    assert_eq!(range, 35_000.0);

    // Beside each other, without the radio.
    t.beside(ben, ann, 60.0);
    let heard = t.talk(BEN, true);
    assert_complete(&heard[ANN], ben_id);
    assert!(heard[ANN].iter().all(|v| !v.radio && v.distance < 0.2));
    // Monsters hear it, too, until it is over.
    let loudness = |t: &mut Table, id: EntityId| {
        let sim = t.server();
        let e = sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(id);
        let speech = e.and_then(|e| sim.world().get::<Speech>(e));
        speech.map_or(0.0, |s| s.voice_loudness)
    };
    assert_eq!(loudness(&mut t, ben), 0.0);
    for _ in 0..12 {
        let packet = t.packet();
        t.guests[BEN].session.speak(&packet, true);
        t.step();
    }
    let loud = loudness(&mut t, ben);
    assert!((0.4..0.6).contains(&loud), "{loud}");
    assert_eq!(loudness(&mut t, ann), 0.0);
    t.talk(BEN, true);

    // Far outside: the voice does not carry, the radio does.
    let far = |t: &mut Table| t.beside(ben, ann, 9000.0);
    far(&mut t);
    let heard = t.talk(BEN, true);
    assert!(heard[ANN].is_empty(), "{} messages", heard[ANN].len());
    far(&mut t);
    let heard = t.talk(BEN, false);
    assert_complete(&heard[ANN], ben_id);
    for v in &heard[ANN] {
        assert!(
            v.radio && (v.distance - 9000.0 / range).abs() < 0.03,
            "{v:?}"
        );
    }

    // On another channel nobody answers.
    let headset = t.server().chat_radio(ben).expect("a headset");
    assert!(
        t.server()
            .set_radio_channel(headset.item, headset.channel + 1)
    );
    far(&mut t);
    assert!(t.talk(BEN, false)[ANN].is_empty());
    assert!(t.server().set_radio_channel(headset.item, headset.channel));

    // Whoever watches hears the living where they look, and is not heard by them.
    t.beside(ben, ann, 60.0);
    let place = {
        let sim = t.server();
        let c = abyssal_sim::sim::characters::snapshot_one(sim.world(), ben).expect("Ben");
        c.collider.position
    };
    let look = |t: &mut Table, x: f32| {
        let round = t.guests[EVE].session.round_mut().expect("a round");
        round.spectating = Some([place[0] + x, place[1]]);
        for _ in 0..30 {
            t.step();
        }
    };
    look(&mut t, 500.0);
    let heard = t.talk(BEN, true);
    assert_complete(&heard[EVE], ben_id);
    assert!(
        heard[EVE]
            .iter()
            .all(|v| !v.radio && (v.distance - 0.5).abs() < 0.15)
    );
    look(&mut t, 3000.0);
    assert!(t.talk(BEN, true)[EVE].is_empty());
    let heard = t.talk(BEN, false);
    assert!(heard[EVE].iter().all(|v| v.radio && v.distance < 0.15));
    assert_complete(&heard[EVE], ben_id);
    assert!(t.talk(EVE, false).iter().all(Vec::is_empty));

    // The server can do without voices at all.
    t.host.change_settings(&SettingsChange {
        properties: {
            let mut s = t.host.settings().clone();
            s.set(Setting::VoiceChatEnabled, Value::Bool(false));
            s.properties(std::iter::once(Setting::VoiceChatEnabled))
        },
        ..SettingsChange::default()
    });
    assert!(t.talk(BEN, false).iter().all(Vec::is_empty));
}
