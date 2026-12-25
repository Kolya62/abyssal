// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Running a server while everybody is in the lobby: rights, kicks, bans, votes and console commands
//! (`docs/specs/net-admin.md` §1 to §3, §7). Without the game, over an in-memory network.

use std::net::SocketAddr;

use abyssal_net::bans::BanList;
use abyssal_net::chat::{ChatMessageType, ChatMode};
use abyssal_net::client_peer::ClientConfig;
use abyssal_net::client_session::{
    ClientSession, MyChoices, Phase, ServerCommand, SessionEvent, permission,
};
use abyssal_net::headers::DisconnectReason;
use abyssal_net::lobby::LobbyPermissions;
use abyssal_net::rights::{Presets, RightsBook};
use abyssal_net::server_log;
use abyssal_net::server_peer::ServerConfig;
use abyssal_net::server_session::{HostEvent, ServerSession};
use abyssal_net::server_settings::{ServerSettings, Setting, SettingsChange, Value};
use abyssal_net::structs::PeerDisconnect;
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_net::vote::ClientVote;
use abyssal_xml::Document;

const OWNER_KEY: i32 = 4711;
const PRESETS: &str = r#"<PermissionPresets>
  <Preset name="None" permissions="None"/>
  <Preset name="Helper" permissions="Kick,ConsoleCommands">
    <Command name="clientlist"/><Command name="fly"/></Preset>
  <Preset name="Boss" permissions="All"><Command name="giverank"/></Preset>
</PermissionPresets>"#;

fn presets() -> Presets {
    let mut presets = Presets::default();
    presets.add(&Document::parse(PRESETS).expect("xml").root);
    presets
}

struct Guest {
    session: ClientSession<LoopbackEndpoint>,
    /// What the server and its console have said.
    chat: Vec<(ChatMessageType, String)>,
    out: Option<PeerDisconnect>,
}

impl Guest {
    fn has(&self, id: u8) -> (u32, Vec<String>) {
        let rights = self.session.lobby().permissions.get(&id);
        rights.map_or((0, Vec::new()), |p| {
            (p.permissions, p.console_commands.clone())
        })
    }

    fn id(&self) -> u8 {
        self.session.lobby().my_session_id
    }
}

struct Table {
    net: Loopback,
    host: ServerSession<LoopbackEndpoint>,
    guests: Vec<Guest>,
    events: Vec<HostEvent>,
    now: f64,
    ports: u16,
}

impl Table {
    fn new(settings: impl FnOnce(&mut ServerSettings), book: RightsBook, bans: BanList) -> Self {
        let net = Loopback::new();
        let mut rules = ServerSettings::default();
        // Nothing starts by itself.
        rules.set(Setting::StartWhenClientsReady, Value::Bool(false));
        settings(&mut rules);
        let mut host = ServerSession::new(
            net.endpoint(server()),
            ServerConfig {
                owner_key: Some(OWNER_KEY),
                bans,
                ..ServerConfig::default()
            },
            rules,
            SubList::default(),
            Vec::new(),
            0,
        );
        host.set_rights(presets(), book);
        Self {
            net,
            host,
            guests: Vec::new(),
            events: Vec::new(),
            now: 1.0,
            ports: 40_000,
        }
    }

    /// Somebody comes from this address; the first one is the owner. Returns their place.
    fn join(&mut self, name: &str, ip: &str) -> usize {
        self.ports += 1;
        let from = SocketAddr::new(ip.parse().expect("an address"), self.ports);
        let mut session = ClientSession::new(
            self.net.endpoint(from),
            server(),
            ClientConfig {
                name: name.to_owned(),
                owner_key: self.guests.is_empty().then_some(OWNER_KEY),
                ..ClientConfig::default()
            },
            MyChoices {
                name: name.to_owned(),
                ..MyChoices::default()
            },
            SubList::default(),
        );
        session.start();
        self.guests.push(Guest {
            session,
            chat: Vec::new(),
            out: None,
        });
        self.run(1.0);
        self.guests.len() - 1
    }

    fn run(&mut self, seconds: f64) {
        let end = self.now + seconds;
        while self.now < end {
            self.now += 1.0 / 60.0;
            self.host.update(None, self.now);
            while let Some(event) = self.host.poll_event() {
                self.events.push(event);
            }
            for guest in &mut self.guests {
                guest.session.update(None, self.now);
                while let Some(event) = guest.session.poll_event() {
                    match event {
                        SessionEvent::Chat(m) => guest.chat.push((m.kind, m.text)),
                        SessionEvent::Disconnected(why) => guest.out = Some(why),
                        _ => {}
                    }
                }
            }
        }
    }

    fn command(&mut self, k: usize, command: &ServerCommand) {
        self.guests[k].session.command(command);
        self.run(0.5);
    }

    fn typed(&mut self, k: usize, line: &str) -> Vec<String> {
        let from = self.guests[k].chat.len();
        let line = line.to_owned();
        let cursor = [0.0; 2];
        self.command(k, &ServerCommand::Console { line, cursor });
        let console = |c: &&(ChatMessageType, String)| c.0 == ChatMessageType::Console;
        let new = self.guests[k].chat[from..].iter().filter(console);
        new.map(|c| c.1.clone()).collect()
    }

    fn give(&mut self, by: usize, to: usize, flags: u32, commands: &[&str]) {
        let block = LobbyPermissions {
            session_id: self.guests[to].id(),
            permissions: flags,
            console_commands: commands.iter().map(|c| (*c).to_owned()).collect(),
        };
        self.command(by, &ServerCommand::SetRights(block));
    }

    fn here(&self, k: usize) -> bool {
        *self.guests[k].session.phase() == Phase::Lobby
    }

    /// Whether somebody has been thrown out, how and why.
    fn out(&self, k: usize) -> Option<(DisconnectReason, &str)> {
        let out = self.guests[k].out.as_ref()?;
        Some((out.reason, out.additional_information.as_str()))
    }

    fn said(&self, k: usize, part: &str) -> bool {
        self.guests[k].chat.iter().any(|c| c.1.contains(part))
    }
}

fn server() -> SocketAddr {
    SocketAddr::from(([10, 0, 0, 1], 27015))
}

fn plain(settings: impl FnOnce(&mut ServerSettings)) -> Table {
    Table::new(settings, RightsBook::default(), BanList::default())
}

fn kick(name: &str, reason: &str) -> ServerCommand {
    ServerCommand::Kick {
        name: name.to_owned(),
        reason: reason.to_owned(),
    }
}

fn ban(name: &str, reason: &str, seconds: f64) -> ServerCommand {
    ServerCommand::Ban {
        name: name.to_owned(),
        reason: reason.to_owned(),
        seconds,
    }
}

#[test]
fn rights_are_told_checked_and_kept() {
    let mut t = plain(|_| {});
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let cleo = t.join("Cleo", "10.0.0.4");
    let ids = [ann, ben, cleo].map(|k| t.guests[k].id());
    assert_eq!(t.guests[ben].has(ids[0]).0, permission::ALL, "the owner");
    assert_eq!(t.guests[ann].has(ids[1]), (0, Vec::new()));

    // Without the right nothing happens, whatever a client sends.
    t.give(ben, cleo, permission::ALL, &[]);
    t.command(ben, &kick("Cleo", ""));
    t.command(ben, &ban("Cleo", "", 0.0));
    assert!(t.here(cleo));
    assert_eq!(t.guests[ann].has(ids[2]).0, 0);

    // The owner gives a rank: everybody hears of it.
    let commands = ["clientlist", "fly"];
    let flags = permission::KICK | permission::CONSOLE_COMMANDS;
    t.give(ann, ben, flags, &commands);
    for k in [ann, ben, cleo] {
        let names = commands.map(str::to_owned).to_vec();
        assert_eq!(t.guests[k].has(ids[1]), (flags, names), "guest {k}");
        let list = &t.guests[k].session.lobby().clients;
        let entry = list.iter().find(|c| c.session_id == ids[1]).expect("Ben");
        assert!(entry.has_permissions);
    }
    assert!(t.events.contains(&HostEvent::RightsChanged));

    // Nobody changes their own rights or the owner's, even with the right to manage them.
    t.give(ann, ben, flags | permission::MANAGE_PERMISSIONS, &commands);
    t.give(ben, ben, permission::ALL, &[]);
    t.give(ben, ann, 0, &[]);
    let managing = flags | permission::MANAGE_PERMISSIONS;
    assert_eq!(t.guests[cleo].has(ids[1]).0, managing);
    assert_eq!(t.guests[cleo].has(ids[0]).0, permission::ALL);
    t.give(ben, cleo, permission::SELECT_SUB, &[]);
    assert_eq!(t.guests[ann].has(ids[2]).0, permission::SELECT_SUB);

    // Who leaves and comes back has them still, also on a server that starts anew.
    let path = std::env::temp_dir().join(format!("abyssal-admin-{}.xml", std::process::id()));
    let (book, all) = t.host.rights();
    book.save(&path, all).expect("writes");
    t.guests[ben].session.leave(t.now);
    t.run(0.5);
    let again = t.join("Ben", "10.0.0.3");
    assert_eq!(t.guests[again].has(t.guests[again].id()).0, managing);
    let book = RightsBook::load(&path, &presets());
    std::fs::remove_file(&path).expect("removes");
    let mut t = Table::new(|_| {}, book, BanList::default());
    t.join("Ann", "10.0.0.2");
    let ben = t.join("Benjamin", "10.0.0.3");
    let dan = t.join("Ben", "10.0.0.9");
    assert_eq!(t.guests[ben].has(t.guests[ben].id()).0, managing);
    let stranger = t.guests[dan].has(t.guests[dan].id()).0;
    assert_eq!(stranger, 0, "a name proves nothing");
}

#[test]
fn who_is_thrown_out_hears_why_and_may_come_back() {
    let mut t = plain(|_| {});
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let cleo = t.join("Cleo", "10.0.0.4");
    t.give(ann, ben, permission::KICK, &[]);
    t.command(ben, &kick("ANN", "I am the captain now"));
    t.command(ben, &kick("Ben", ""));
    assert!(t.here(ann) && t.here(ben), "neither the owner nor oneself");
    assert!(t.said(ben, "ServerMessage.PlayerNotFound~[player]=ANN"));

    t.command(ben, &kick("cleo", ""));
    let by_ben = "ServerMessage.KickedBy~[initiator]=Ben";
    assert_eq!(t.out(cleo), Some((DisconnectReason::Kicked, by_ben)));
    assert!(t.said(ann, "ServerMessage.KickedFromServer~[client]="));
    assert!(t.said(ann, &format!("/ /ServerMessage.Reason/: /{by_ben}")));

    // Another name does not hide who it is.
    let back = t.join("Cleopatra", "10.0.0.4");
    assert!(t.here(back));
    assert!(t.said(ann, "ServerMessage.PreviousClientName~"));
    assert!(t.said(ann, "~[previousname]=Cleo"));
}

#[test]
fn a_ban_keeps_somebody_out_until_it_is_lifted() {
    let mut t = plain(|_| {});
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    t.command(ann, &ban("Ben", "noise", 3600.0));
    assert_eq!(t.out(ben), Some((DisconnectReason::Banned, "noise")));
    assert!(t.events.contains(&HostEvent::BansChanged));
    let told = t.guests[ann].session.lobby().bans.clone();
    assert_eq!(told[0].who, Some((true, "10.0.0.3".to_owned())));
    assert!(told[0].hours_left.is_some_and(|h| (0.9..=1.0).contains(&h)));
    // Neither another name nor another port helps.
    let again = t.join("Benjamin", "10.0.0.3");
    assert_eq!(t.out(again), Some((DisconnectReason::Banned, "noise")));

    // Lifted by number, by name and by address.
    let lifted = SettingsChange {
        lifted_bans: vec![told[0].id],
        ..SettingsChange::default()
    };
    t.guests[ann].session.change_settings(&lifted);
    t.run(0.5);
    let ben = t.join("Ben", "10.0.0.3");
    assert!(t.here(ben));
    for (who, by_name) in [("Ben", true), ("10.0.0.3", false)] {
        let k = t.guests.len() - 1;
        t.command(ann, &ban("Ben", "", 0.0));
        assert!(t.out(k).is_some_and(|o| o.1.contains("BannedBy")));
        let who = who.to_owned();
        t.command(ann, &ServerCommand::Unban { who, by_name });
        let k = t.join("Ben", "10.0.0.3");
        assert!(t.here(k));
    }

    // Somebody who has left is not out of reach.
    let ben = t.guests.len() - 1;
    t.guests[ben].session.leave(t.now);
    t.run(0.5);
    t.command(ann, &ban("ben", "", 0.0));
    assert!(t.said(ann, "ServerMessage.BannedFromServer~[client]=Ben"));
    let k = t.join("Ben", "10.0.0.3");
    assert!(t.out(k).is_some());
    t.command(ann, &ban("Nobody", "", 0.0));
    assert!(t.said(ann, "ServerMessage.PlayerNotFound~[player]=Nobody"));

    // Behind a relay everybody comes from this machine: there the name is banned.
    let dan = t.join("Dan", "127.0.0.1");
    t.command(ann, &ban("Dan", "", 0.0));
    assert!(t.out(dan).is_some());
    let dan = t.join("Dan", "127.0.0.1");
    assert_eq!(t.out(dan).map(|o| o.0), Some(DisconnectReason::Banned));
    let eve = t.join("Eve", "127.0.0.1");
    assert!(t.here(eve));
}

#[test]
fn enough_votes_throw_somebody_out() {
    let mut t = plain(|s| {
        s.set(Setting::DisallowKickVoteTime, Value::Float(0.0));
        s.set(Setting::KickVoteRequiredRatio, Value::Float(0.5));
    });
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let cleo = t.join("Cleo", "10.0.0.4");
    let dan = t.join("Dan", "10.0.0.5");
    let vote = |t: &mut Table, by: usize, against: usize| {
        let session_id = t.guests[against].id();
        t.guests[by].session.vote(&ClientVote::Kick { session_id });
        t.run(0.5);
    };
    vote(&mut t, ben, dan);
    vote(&mut t, ben, dan);
    assert!(t.here(dan), "one vote each");
    // He goes and comes back: the vote still counts.
    t.guests[dan].session.leave(t.now);
    t.run(0.5);
    let dan = t.join("Dan", "10.0.0.5");
    vote(&mut t, cleo, dan);
    let reason = "ServerMessage.KickedByVoteAutoBan";
    assert_eq!(t.out(dan), Some((DisconnectReason::Banned, reason)));
    let left = t.host.bans().records(true, abyssal_net::bans::today())[0].hours_left;
    assert!(left.is_some_and(|h| (0.9..=1.0).contains(&h)), "{left:?}");

    // Nobody votes out the owner or those who may kick.
    t.give(ann, cleo, permission::KICK, &[]);
    for target in [ann, cleo] {
        for by in [ann, ben, cleo].into_iter().filter(|k| *k != target) {
            vote(&mut t, by, target);
        }
        assert!(t.here(target));
    }
}

#[test]
fn console_commands_need_their_permission() {
    let mut t = plain(|_| {});
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let cleo = t.join("Cleo C", "10.0.0.4");
    let refused = "You are not permitted to use console commands!";
    assert_eq!(t.typed(ben, "clientlist"), [refused]);
    assert_eq!(
        t.typed(ann, "giverank Ben helper"),
        ["Assigned the rank \"Helper\" to Ben."]
    );
    let list = t.typed(ben, "clientlist");
    assert_eq!(list.len(), 5, "{list:?}");
    assert!(list[3].contains("Cleo C") && list[3].contains("10.0.0.4"));
    let refused = "You are not permitted to use the command \"kick\"!";
    assert_eq!(t.typed(ben, "KICK \"Cleo C\""), [refused]);
    assert_eq!(t.typed(ben, "fly"), ["Command \"fly\" not found."]);

    // By number, by address; one more flag, one more command, and back.
    let number = t.guests[ben].id();
    t.typed(ann, &format!("giveperm {number} managemap"));
    t.typed(ann, "givecommandperm 10.0.0.3 kick mute nonsense");
    assert!(t.said(ann, "Could not find the command \"nonsense\"!"));
    let has = t.guests[cleo].has(number);
    assert!(has.0 & permission::MANAGE_MAP != 0);
    assert_eq!(has.1, ["clientlist", "fly", "kick", "mute"]);
    let shown = t.typed(ann, "showperm Ben");
    assert!(
        shown.iter().any(|l| l.ends_with("- ManageMap")),
        "{shown:?}"
    );
    t.typed(ann, "revokecommandperm Ben all");
    t.typed(ann, "revokeperm Ben Kick");
    let left = t.guests[cleo].has(number);
    assert_eq!(left, (permission::MANAGE_MAP, Vec::new()));
    let wrong = t.typed(ann, "giveperm Ben Fly");
    assert_eq!(wrong[0], "\"Fly\" is not a valid permission!");
    assert_eq!(
        t.typed(ann, "revokeperm Ann All"),
        ["Cannot revoke permissions from the server owner!"]
    );
    assert_eq!(
        t.typed(ann, "giverank Nobody None"),
        ["Client \"Nobody\" not found."]
    );

    // At the server's own console, with a name of two words.
    assert!(t.host.operator_line("kick Cleo C being late").is_empty());
    t.run(0.5);
    assert_eq!(t.out(cleo), Some((DisconnectReason::Kicked, "being late")));
    assert!(t.host.operator_line("ban Ben 1d too much noise").is_empty());
    t.run(0.5);
    assert_eq!(
        t.out(ben),
        Some((DisconnectReason::Banned, "too much noise"))
    );
    let ban = &t.host.bans().records(true, abyssal_net::bans::today())[0];
    assert!(ban.hours_left.is_some_and(|h| (23.9..=24.0).contains(&h)));
    assert_eq!(
        t.host.operator_line("unban Ben"),
        ["The ban of Ben is lifted."]
    );
    assert_eq!(
        t.host.operator_line("banip 10.9.9.9"),
        ["10.9.9.9 is banned."]
    );
    assert_eq!(
        t.host.operator_line("unbanip 10.9.9.9"),
        ["The ban of 10.9.9.9 is lifted."]
    );
    assert_eq!(
        t.host.operator_line("banaddress 127.0.0.1"),
        ["The address of this machine cannot be banned."]
    );
    assert!(t.host.operator_line("help").len() > 10);
    assert!(t.host.operator_line("  ").is_empty());
}

#[test]
fn the_settings_change_for_everybody_and_nobody_else() {
    let mut t = plain(|_| {});
    let species = ["Crawler", "Moloch", "Human"].map(str::to_owned);
    t.host.set_species(species.to_vec());
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let change = |change: &dyn Fn(&mut ServerSettings)| {
        let mut wanted = ServerSettings::default();
        change(&mut wanted);
        let new = |s: &Setting| wanted.get(*s) != ServerSettings::default().get(*s);
        SettingsChange {
            properties: wanted.properties(Setting::ALL.iter().copied().filter(new)),
            ..SettingsChange::default()
        }
    };
    let name = change(&|s| {
        s.set(Setting::ServerName, Value::Text("Ours".into()));
        s.set(Setting::MaxPlayers, Value::Int(5));
    });
    t.guests[ben].session.change_settings(&name);
    t.run(0.5);
    assert_ne!(t.host.settings().text(Setting::ServerName), "Ours");

    // Cargo and monsters travel along; a later change of something else leaves them alone.
    let all = SettingsChange {
        cargo: Some(vec![("oxygentank".into(), 200), ("harpoon".into(), 0)]),
        monsters: Some(vec![true, false, true]),
        ..name
    };
    t.guests[ann].session.change_settings(&all);
    t.run(0.5);
    let votes = change(&|s| {
        s.set(Setting::AllowEndVoting, Value::Bool(false));
    });
    t.guests[ann].session.change_settings(&votes);
    t.run(0.5);
    for k in [ann, ben] {
        let lobby = t.guests[k].session.lobby();
        assert_eq!(lobby.settings.text(Setting::ServerName), "Ours");
        assert!(!lobby.settings.on(Setting::AllowEndVoting));
        assert_eq!(lobby.summary.max_players, 5);
        assert_eq!(lobby.monsters, [true, false, true]);
        let cargo = lobby.summary.extras.as_ref().map(|e| e.cargo.clone());
        assert_eq!(cargo, Some(vec![("oxygentank".to_owned(), 10)]));
    }
    assert_eq!(t.host.settings().disabled_monsters.len(), 1);
    let logged = |t: &Table, part: &str| {
        let has = |e: &HostEvent| matches!(e, HostEvent::Log(l) if l.contains(part));
        t.events.iter().any(has)
    };
    assert!(logged(&t, "Ann changes ServerName to \"Ours\"."));

    // A name of nothing is none.
    let empty = change(&|s| {
        s.set(Setting::ServerName, Value::Text(" ".into()));
    });
    t.guests[ann].session.change_settings(&empty);
    t.run(0.5);
    assert_eq!(t.host.settings().text(Setting::ServerName), "Ours");

    // The password has a command, and nobody finds it in the log.
    t.typed(ann, "setpassword \"open sesame\"");
    assert_eq!(t.host.settings().password, "open sesame");
    assert!(t.guests[ben].session.lobby().summary.has_password);
    assert!(!logged(&t, "sesame"));
    t.typed(ann, "setmaxplayers 99");
    assert_eq!(t.host.settings().max_players(), 16);
    t.typed(ann, "say hello there");
    assert!(t.said(ben, "hello there"));
}

#[test]
fn the_log_goes_to_those_who_may_read_it() {
    let mut t = plain(|_| {});
    let ann = t.join("Ann", "10.0.0.2");
    let ben = t.join("Ben", "10.0.0.3");
    let cleo = t.join("Cleo", "10.0.0.4");
    t.give(ann, ben, permission::SERVER_LOG, &[]);
    t.typed(ann, "clientlist");
    let session = &mut t.guests[cleo].session;
    session.say("Hello", ChatMessageType::Default, ChatMode::None);
    t.run(0.5);
    let log = |t: &Table, k: usize| -> Vec<String> {
        let of = |c: &&(ChatMessageType, String)| c.0 == ChatMessageType::ServerLog;
        let lines = t.guests[k].chat.iter().filter(of);
        lines.map(|c| server_log::plain(&c.1)).collect()
    };
    let read = log(&t, ben);
    assert!(read.contains(&"Cleo: Hello".to_owned()), "{read:?}");
    assert!(read.contains(&"Ann uses \"clientlist\".".to_owned()));
    assert!(!log(&t, ann).is_empty(), "the owner may");
    assert!(log(&t, cleo).is_empty());
    // A server without a log sends none.
    let count = log(&t, ben).len();
    t.host.change_settings(&SettingsChange {
        properties: {
            let mut s = t.host.settings().clone();
            s.set(Setting::SaveServerLogs, Value::Bool(false));
            s.properties(std::iter::once(Setting::SaveServerLogs))
        },
        ..SettingsChange::default()
    });
    t.typed(ann, "clientlist");
    assert_eq!(log(&t, ben).len(), count);
}
