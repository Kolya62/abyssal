// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A server and its clients in one process, for the tests that play a campaign with the content of the
//! install.

#![allow(dead_code)] // Not every test needs everything.
#![allow(clippy::print_stderr)] // What a failed comparison looks like.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::CampaignSettings;
use abyssal_net::campaign::setup::{CampaignSetup, NewCampaign, NewCampaignNames};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientSession, MyChoices, Phase, ServerCommand, SessionEvent, VoteResult,
};
use abyssal_net::round_build::build_client_round;
use abyssal_net::round_messages::{EndGame, JobPreference, NetCharacterInfo};
use abyssal_net::server_campaign::prepare::rules_of;
use abyssal_net::server_campaign::saves::SaveShelf;
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, SaveJob, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_platform::GameInstall;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::{MultiplayerRound, RoundContent, load_round_content};
use abyssal_world::session::GameSession;

pub const TICK: f64 = 1.0 / 60.0;
pub const OWNER_KEY: i32 = 4711;
/// The number of the campaign among the game modes.
pub const CAMPAIGN: u16 = 3;

pub fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

pub struct Guest {
    pub session: ClientSession<LoopbackEndpoint>,
    pub round: Option<MultiplayerRound>,
    pub ends: Vec<EndGame>,
    pub failures: Vec<String>,
    /// How many saves have come.
    pub saves: usize,
    /// The votes that are over.
    pub votes: Vec<VoteResult>,
    /// How the ready checks ended: how many were ready, of how many.
    pub ready: Vec<[usize; 2]>,
}

pub struct Table {
    pub content: Arc<RoundContent>,
    pub subs: SubList,
    pub folder: PathBuf,
    pub server: ServerSession<LoopbackEndpoint>,
    pub round: Option<MultiplayerRound>,
    pub log: Vec<String>,
    pub guests: Vec<Guest>,
    pub net: Loopback,
    pub now: f64,
}

impl Drop for Table {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Table {
    /// `name` is for the folder of its saves.
    pub fn new(name: &str) -> Self {
        Self::with(name, &[])
    }

    /// The same with other server settings.
    pub fn with(name: &str, rules: &[(Setting, Value)]) -> Self {
        let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        let content = Arc::new(load_round_content(&install).expect("round content"));
        let files: Vec<PathBuf> = ["Dugong", "Hemulen", "Barsuk"]
            .iter()
            .map(|n| install.root.join(format!("Content/Submarines/{n}.sub")))
            .collect();
        let subs = SubList::read(&files);
        assert_eq!(subs.subs.len(), 3);
        let mut settings = ServerSettings::default();
        let text = |t: &str| Value::Text(t.to_owned());
        settings.set(Setting::SelectedSubmarine, text("Dugong"));
        settings.set(Setting::SelectedShuttle, text("Hemulen"));
        settings.set(Setting::UseRespawnShuttle, Value::Bool(true));
        settings.set(Setting::RespawnMode, text("MidRound"));
        settings.set(Setting::RespawnInterval, Value::Float(1.0));
        settings.set(Setting::BotCount, Value::Int(1));
        for (setting, value) in rules {
            settings.set(*setting, value.clone());
        }
        let net = Loopback::new();
        let mut server = ServerSession::new(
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
        let folder = std::env::temp_dir().join(format!("abyssal-{name}-{}", std::process::id()));
        server.set_content(Arc::clone(&content));
        let shelf = SaveShelf {
            folder: Some(folder.clone()),
            read_only: Vec::new(),
        };
        server.offer_campaigns(Arc::clone(&content), shelf);
        Self {
            content,
            subs,
            folder,
            server,
            round: None,
            log: Vec::new(),
            guests: Vec::new(),
            net,
            now: 1.0,
        }
    }

    pub fn join(&mut self, name: &str, owner: bool, job: &str) {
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
            self.subs.clone(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            round: None,
            ends: Vec::new(),
            failures: Vec::new(),
            saves: 0,
            votes: Vec::new(),
            ready: Vec::new(),
        });
    }

    /// Everybody has joined: the first player begins a campaign, and all are in its first round.
    pub fn begin(&mut self) {
        let count = self.guests.len();
        self.until("all in the lobby", 10.0, |t| {
            { t.guests.iter() }.all(|g| {
                *g.session.phase() == Phase::Lobby
                    && g.session.lobby().clients.len() == count
                    && !g.session.lobby().subs.is_empty()
            })
        });
        self.command(0, &ServerCommand::SelectMode(CAMPAIGN));
        self.run(0.5);
        let sub = self.subs.by_name("Dugong").expect("listed").reference();
        let new = NewCampaign {
            names: NewCampaignNames {
                save: "Trip".to_owned(),
                seed: "abyssal".to_owned(),
                submarine: sub.name,
                hash: sub.hash,
            },
            rules: rules_of(&CampaignSettings::default()),
        };
        let setup = CampaignSetup::New(Box::new(new));
        self.guests[0].session.begin_campaign(&setup);
        // It begins by itself, in the outpost of the first location.
        self.all_in_round("the first round");
        self.run(2.0);
    }

    /// One tick of everybody.
    pub fn step(&mut self) {
        self.now += TICK;
        let now = self.now;
        if let Some(built) = &mut self.round {
            self.server.before_tick(&mut built.round.sim, now);
            built.round.sim.tick();
            self.server.after_tick(&mut built.round, TICK as f32);
        }
        self.server
            .update(self.round.as_mut().map(|r| &mut r.round), now);
        while let Some(event) = self.server.poll_event() {
            match event {
                HostEvent::PrepareCampaign(campaign) => {
                    self.server.campaign_ready(campaign.run());
                }
                HostEvent::SaveCampaign(SaveJob(save)) => self.server.campaign_saved(save.write()),
                HostEvent::BuildRound(start) => {
                    let job = self.server.round_job(&self.content, start);
                    let (mut built, round, checks) = job.run().expect("the server's round");
                    self.server
                        .round_built(round, &mut built.round, &checks, now);
                    self.round = Some(built);
                }
                HostEvent::RoundEnded => self.round = None,
                HostEvent::Log(line) => {
                    eprintln!("server: {line}");
                    self.log.push(line);
                }
                HostEvent::RoundStarted
                | HostEvent::SettingsChanged
                | HostEvent::BansChanged
                | HostEvent::RightsChanged => {}
            }
        }
        for guest in &mut self.guests {
            guest.step(&self.content, now);
        }
    }

    pub fn until(&mut self, what: &str, seconds: f64, done: impl Fn(&Self) -> bool) {
        let end = self.now + seconds;
        while !done(self) {
            for g in &self.guests {
                assert!(g.failures.is_empty(), "{what}: {:?}", g.failures);
            }
            let phases: Vec<_> = self.guests.iter().map(|g| g.session.phase()).collect();
            assert!(self.now < end, "{what}: not within {seconds} s, {phases:?}");
            self.step();
        }
    }

    pub fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.step();
        }
    }

    pub fn all_in_round(&mut self, what: &str) {
        self.until(what, 40.0, |t| {
            { t.guests.iter() }.all(|g| *g.session.phase() == Phase::Round && g.own().is_some())
        });
    }

    pub fn server(&self) -> &MultiplayerRound {
        self.round.as_ref().expect("a round")
    }

    pub fn game(&self) -> &GameSession {
        self.server().round.session.as_ref().expect("the campaign")
    }

    pub fn command(&mut self, k: usize, command: &ServerCommand) {
        self.guests[k].session.command(command);
    }

    /// Who a player is and what they carry, on the server.
    pub fn person(&self, k: usize) -> (String, Option<String>, Vec<String>) {
        let sim = &self.server().round.sim;
        let own = self.guests[k].own().expect("a character");
        let info = sim.character_info(own).expect("a person");
        let job = info.job.as_ref().map(|j| j.identifier().to_owned());
        (info.name.clone(), job, self.carried(sim, own))
    }

    pub fn carried(&self, sim: &Simulation, character: EntityId) -> Vec<String> {
        let prefabs = &self.content.prefabs.items;
        let mut items: Vec<String> = { sim.carried_items(character).into_iter() }
            .filter_map(|i| Some(prefabs[sim.net_item(i)?.prefab].identifier.clone()))
            .collect();
        items.sort_unstable();
        items
    }

    /// The clients have the same things as the server.
    pub fn assert_same_items(&self, slack: usize) {
        let list = |sim: &Simulation| -> Vec<(u16, usize)> {
            let mut list: Vec<_> = sim.net_items().map(|i| (i.id.0, i.prefab)).collect();
            list.sort_unstable();
            list
        };
        let here = list(&self.server().round.sim);
        for (k, guest) in self.guests.iter().enumerate() {
            let there = list(&guest.round.as_ref().expect("a round").round.sim);
            let name = |(id, p): &(u16, usize)| (*id, &self.content.prefabs.items[*p].identifier);
            let missing: Vec<_> = { here.iter() }.filter(|i| !there.contains(i)).collect();
            let extra: Vec<_> = { there.iter() }.filter(|i| !here.contains(i)).collect();
            assert!(
                missing.len() + extra.len() <= slack,
                "guest {k}: missing {:?}, extra {:?}",
                missing.into_iter().map(name).collect::<Vec<_>>(),
                extra.into_iter().map(name).collect::<Vec<_>>()
            );
        }
    }
}

impl Guest {
    pub fn own(&self) -> Option<EntityId> {
        self.session.round()?.own()
    }

    pub fn game(&self) -> &GameSession {
        let round = self.round.as_ref().expect("a round");
        round.round.session.as_ref().expect("the campaign")
    }

    pub fn step(&mut self, content: &Arc<RoundContent>, now: f64) {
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
        self.session
            .update(self.round.as_mut().map(|r| &mut r.round.sim), now);
        while let Some(event) = self.session.poll_event() {
            match event {
                SessionEvent::BuildRound(start) => {
                    let lent = self.session.lend_campaign(&start);
                    match build_client_round(content, self.session.subs(), &start, 99, lent) {
                        Ok((built, running, checks)) => {
                            self.round = Some(built);
                            self.session.round_built(running, checks);
                        }
                        Err(why) => self.session.round_failed(why),
                    }
                }
                SessionEvent::CampaignSave(bytes) => {
                    self.saves += 1;
                    let read = GameSession::from_server(&bytes, content, 1);
                    let read = read.map_err(|e| e.to_string());
                    self.session.campaign_loaded(read, Arc::clone(content));
                }
                SessionEvent::RoundEnded(end) => {
                    self.round = None;
                    self.ends.push(end);
                }
                SessionEvent::RoundFailed(why) => self.failures.push(why),
                SessionEvent::VoteOver(result) => self.votes.push(*result),
                SessionEvent::ReadyCheckOver(count) => self.ready.push(count),
                SessionEvent::Disconnected(d) => self.failures.push(format!("{d:?}")),
                _ => {}
            }
        }
    }
}
