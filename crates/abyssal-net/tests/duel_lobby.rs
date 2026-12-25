// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby of a duel: teams, their balance and chat, their submarines and perks
//! (`docs/specs/net-pvp.md` §1, §5). Without the game, over an in-memory network.

#[path = "stage/mod.rs"]
mod stage;

use std::net::SocketAddr;
use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::CrewContent;
use abyssal_content::perks::Perks;
use abyssal_content::prefab_files::PrefabSource;
use abyssal_net::chat::{ChatMessageType, ChatMode};
use abyssal_net::client_list::CharacterTeamType as Side;
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientSession, MyChoices, ServerCommand, SessionEvent, permission,
};
use abyssal_net::lobby::LobbyPermissions;
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::ServerSession;
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_world::round::RoundContent;
use abyssal_xml::Document;

const OWNER_KEY: i32 = 4711;
const PERKS: &str = r#"<DisembarkPerks>
  <DisembarkPerk identifier="free"/>
  <DisembarkPerk identifier="cheap" cost="2"/>
  <DisembarkPerk identifier="dear" cost="6"/>
</DisembarkPerks>"#;

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    chat: Vec<(ChatMessageType, String)>,
}

struct Table {
    net: Loopback,
    host: ServerSession<LoopbackEndpoint>,
    guests: Vec<Guest>,
    now: f64,
}

fn server() -> SocketAddr {
    SocketAddr::from(([10, 0, 0, 1], 27015))
}

fn content() -> Arc<RoundContent> {
    let doc = Document::parse(PERKS).expect("xml");
    let perks = Perks::build(&[PrefabSource {
        root: &doc.root,
        priority: 0,
    }]);
    let base = stage::content(&Arc::default(), CharacterPrefabs::default());
    let mut content = Arc::into_inner(base).expect("nobody else has it");
    content.crew = Arc::new(CrewContent {
        perks: Arc::new(perks),
        ..CrewContent::default()
    });
    Arc::new(content)
}

impl Table {
    /// A server in the mode `pvp`.
    fn new(settings: impl FnOnce(&mut ServerSettings)) -> Self {
        let net = Loopback::new();
        let mut rules = ServerSettings::default();
        rules.set(Setting::StartWhenClientsReady, Value::Bool(false));
        rules.set(Setting::GameModeIdentifier, Value::Text("pvp".to_owned()));
        settings(&mut rules);
        let mut host = ServerSession::new(
            net.endpoint(server()),
            ServerConfig {
                owner_key: Some(OWNER_KEY),
                ..ServerConfig::default()
            },
            rules,
            SubList::default(),
            Vec::new(),
            0,
        );
        host.set_content(content());
        Self {
            net,
            host,
            guests: Vec::new(),
            now: 1.0,
        }
    }

    /// Somebody comes who would like this team; the first one is the owner.
    fn join(&mut self, name: &str, team: u8) -> usize {
        let k = self.guests.len();
        let last = u8::try_from(k + 2).expect("few guests");
        let mut session = ClientSession::new(
            self.net
                .endpoint(SocketAddr::from(([10, 0, 0, last], 40_000))),
            server(),
            ClientConfig {
                name: name.to_owned(),
                owner_key: (k == 0).then_some(OWNER_KEY),
                ..ClientConfig::default()
            },
            MyChoices {
                name: name.to_owned(),
                team,
                ..MyChoices::default()
            },
            SubList::default(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            chat: Vec::new(),
        });
        self.run(2.0);
        k
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 1.0 / 60.0;
            self.host.update(None, self.now);
            while self.host.poll_event().is_some() {}
            for guest in &mut self.guests {
                guest.session.update(None, self.now);
                while let Some(event) = guest.session.poll_event() {
                    if let SessionEvent::Chat(m) = event {
                        guest.chat.push((m.kind, m.text));
                    }
                }
            }
        }
    }

    fn wants(&mut self, k: usize, team: u8) {
        let choices = MyChoices {
            team,
            ..self.guests[k].session.choices().clone()
        };
        self.guests[k].session.set_choices(choices);
        self.run(0.5);
    }

    /// The teams of everybody as the last guest sees them.
    fn teams(&self) -> Vec<Side> {
        let lobby = self.guests.last().expect("somebody").session.lobby();
        let id = |g: &Guest| g.session.lobby().my_session_id;
        let team = |g: &Guest| lobby.clients.iter().find(|c| c.session_id == id(g));
        { self.guests.iter() }
            .map(|g| team(g).expect("listed").team_id)
            .collect()
    }

    fn said(&self, part: &str) -> usize {
        let chat = &self.guests[0].chat;
        chat.iter().filter(|c| c.1.contains(part)).count()
    }
}

#[test]
fn a_wish_is_a_team_and_a_team_has_its_own_chat() {
    let mut t = Table::new(|_| {});
    t.join("Ann", 1);
    t.join("Ben", 2);
    t.join("Cleo", 1);
    t.join("Dan", 0);
    assert_eq!(
        t.teams(),
        [Side::Team1, Side::Team2, Side::Team1, Side::None]
    );
    // Everybody hears how many there are of each.
    t.wants(2, 2);
    assert_eq!(
        t.teams(),
        [Side::Team1, Side::Team2, Side::Team2, Side::None]
    );
    t.guests[1]
        .session
        .say("to us", ChatMessageType::Team, ChatMode::Local);
    t.run(0.5);
    let heard = |g: &Guest| g.chat.iter().any(|c| c.1 == "to us");
    let heard: Vec<bool> = t.guests.iter().map(heard).collect();
    assert_eq!(heard, [false, true, true, false]);
}

#[test]
fn a_lobby_with_choice_counts_down_to_the_balance() {
    let mut t = Table::new(|s| {
        s.set(
            Setting::PvpTeamSelectionMode,
            Value::Text("PlayerChoice".to_owned()),
        );
    });
    for name in ["Ann", "Ben", "Cleo"] {
        t.join(name, 1);
    }
    assert_eq!(t.said("AutoBalance.CountdownStarted"), 1);
    // Somebody goes to the other side by themselves.
    t.wants(1, 2);
    assert_eq!(t.said("AutoBalance.CountdownCancelled"), 1);
    t.wants(1, 1);
    assert_eq!(t.said("AutoBalance.CountdownStarted"), 2);
    t.run(6.0);
    assert_eq!(t.said("AutoBalance.CountdownRemaining"), 1);
    assert_eq!(t.said("AutoBalance.PlayerMoved"), 0);
    t.run(5.0);
    assert_eq!(t.said("AutoBalance.Activating"), 1);
    assert_eq!(t.said("AutoBalance.PlayerMoved"), 1);
    let teams = t.teams();
    let second = teams.iter().filter(|t| **t == Side::Team2).count();
    assert_eq!(second, 1, "{teams:?}");
    // It stays as it is.
    t.run(12.0);
    assert_eq!(t.said("AutoBalance.CountdownStarted"), 2);
}

#[test]
fn a_lobby_with_wishes_waits_for_the_round() {
    let mut t = Table::new(|_| {});
    for name in ["Ann", "Ben", "Cleo"] {
        t.join(name, 1);
    }
    t.run(12.0);
    assert_eq!(t.said("AutoBalance"), 0);
    assert_eq!(t.teams(), [Side::Team1; 3]);
}

#[test]
fn perks_are_chosen_by_those_who_may() {
    let mut t = Table::new(|_| {});
    let ann = t.join("Ann", 1);
    let ben = t.join("Ben", 2);
    let perks = content().crew.perks.clone();
    let number = |id: &str| {
        let perk = perks.all.iter().find(|p| p.identifier == id);
        perk.expect("a perk").numeric_id
    };
    let [free, cheap, dear] = ["free", "cheap", "dear"].map(number);
    let seen = |t: &Table, k: usize| {
        let extras = t.guests[k].session.lobby().summary.extras.clone();
        extras.expect("told").perks
    };
    assert_eq!(seen(&t, ben), [vec![free], vec![free]], "for nothing");
    // The other team's boss has no say in this one.
    t.guests[ben]
        .session
        .choose_perks(&[vec![free], vec![free, cheap, 99]]);
    t.run(0.5);
    assert_eq!(seen(&t, ann), [vec![free], vec![free, cheap]]);
    // A team mate with the right does.
    let cleo = t.join("Cleo", 2);
    let block = LobbyPermissions {
        session_id: t.guests[cleo].session.lobby().my_session_id,
        permissions: permission::MANAGE_SETTINGS,
        console_commands: Vec::new(),
    };
    t.guests[ann]
        .session
        .command(&ServerCommand::SetRights(block));
    t.run(0.5);
    t.guests[ben].session.choose_perks(&[vec![], vec![dear]]);
    t.run(0.5);
    assert_eq!(seen(&t, ann), [vec![free], vec![free, cheap]]);
    t.guests[cleo].session.choose_perks(&[vec![dear], vec![]]);
    t.run(0.5);
    assert_eq!(seen(&t, ann), [vec![dear], vec![]]);
}
