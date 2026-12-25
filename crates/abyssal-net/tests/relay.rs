// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Joining a server over Steam's relay and proving who one is, with the network in memory of
//! `abyssal_steam::fake` for Steam. Rules: `docs/specs/net-steam.md`.

use std::net::SocketAddr;

use abyssal_net::bans::BanList;
use abyssal_net::client_peer::{ClientConfig, ClientEvent, ClientPeer};
use abyssal_net::endpoint::{Endpoint, Identity};
use abyssal_net::headers::{DeliveryMethod, DisconnectReason};
use abyssal_net::relay::client::Patience;
use abyssal_net::relay::flood::Limit;
use abyssal_net::server_peer::{ServerConfig, ServerEvent, ServerPeer};
use abyssal_net::structs::{PeerDisconnect, ServerContentPackage};
use abyssal_net::transport::{Loopback, LoopbackEndpoint};
use abyssal_net::who::{Account, Who};
use abyssal_steam::fake::FakeNetwork;
use abyssal_steam::{CloseReason, Steam, SteamId, Worker};

const HOST: SteamId = SteamId(76_561_197_960_265_999);
const GUEST: SteamId = SteamId(76_561_197_960_266_111);
const OTHER: SteamId = SteamId(76_561_197_960_266_222);
const DLC: u32 = 77;

fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

fn vanilla() -> ServerContentPackage {
    ServerContentPackage {
        name: "Vanilla".to_owned(),
        version: "1.15.41.0".to_owned(),
        hash_bytes: vec![0xAB; 16],
        is_mandatory: true,
        is_vanilla: true,
        ..ServerContentPackage::default()
    }
}

fn config() -> ServerConfig {
    ServerConfig {
        content_packages: vec![vanilla()],
        ..ServerConfig::default()
    }
}

fn named(name: &str) -> ClientConfig {
    ClientConfig {
        name: name.to_owned(),
        ..ClientConfig::default()
    }
}

/// A host with Steam, and one guest who comes over the relay or by address.
struct Table {
    net: FakeNetwork,
    wires: Loopback,
    server: ServerPeer<LoopbackEndpoint>,
    host_worker: Worker,
    client: ClientPeer<LoopbackEndpoint>,
    guest: Steam,
    guest_worker: Worker,
    now: f64,
    client_events: Vec<ClientEvent>,
    server_events: Vec<ServerEvent>,
}

impl Table {
    fn new(cfg: ServerConfig, by_address: bool) -> Self {
        Self::with(cfg, by_address, &FakeNetwork::new(), "Bo")
    }

    fn with(cfg: ServerConfig, by_address: bool, net: &FakeNetwork, name: &str) -> Self {
        let wires = Loopback::new();
        let (host, host_worker) = Steam::by_hand(Box::new(net.account(HOST, "Ann")));
        let (guest, guest_worker) = Steam::by_hand(Box::new(net.account(GUEST, "Bo")));
        let mut server = ServerPeer::new(wires.endpoint(addr(1)), cfg);
        server.use_steam(host, true);
        let client = if by_address {
            let mut client = ClientPeer::new(wires.endpoint(addr(2)), addr(1), named(name));
            client.prove(&guest);
            client
        } else {
            ClientPeer::over_relay(&guest, HOST, named(name))
        };
        let mut table = Self {
            net: net.clone(),
            wires,
            server,
            host_worker,
            client,
            guest,
            guest_worker,
            now: 1.0,
            client_events: Vec::new(),
            server_events: Vec::new(),
        };
        // The host listens before anybody comes.
        table.host_worker.turn();
        table.client.start();
        table
    }

    fn step(&mut self, seconds: f64) {
        self.now += seconds;
        self.client.update(self.now);
        self.guest_worker.turn();
        self.host_worker.turn();
        self.server.update(self.now);
        self.host_worker.turn();
        self.guest_worker.turn();
        self.client_events
            .extend(std::iter::from_fn(|| self.client.poll_event()));
        self.server_events
            .extend(std::iter::from_fn(|| self.server.poll_event()));
    }

    fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            self.step(0.05);
        }
    }

    /// The handshake ends with the server's first message.
    fn join(&mut self) -> Identity {
        self.run(100);
        let joined = self.joined().expect("the guest has not joined");
        let hello = [1, 2, 3];
        self.server
            .send(joined.endpoint, &hello, DeliveryMethod::Reliable, true);
        self.run(5);
        assert!(
            self.client_events
                .contains(&ClientEvent::InitializationComplete)
        );
        assert_eq!(self.heard(), [hello.to_vec()]);
        self.client_events.clear();
        self.server_events.clear();
        joined
    }

    fn joined(&self) -> Option<Identity> {
        self.server_events.iter().find_map(|e| match e {
            ServerEvent::ClientConnected { who, .. } => Some(who.clone()),
            _ => None,
        })
    }

    /// What the guest has been told by the server.
    fn heard(&self) -> Vec<Vec<u8>> {
        let message = |e: &ClientEvent| match e {
            ClientEvent::MessageReceived { payload } => Some(payload.clone()),
            _ => None,
        };
        self.client_events.iter().filter_map(message).collect()
    }

    /// What the server has been told by the guest.
    fn told(&self) -> Vec<Vec<u8>> {
        let message = |e: &ServerEvent| match e {
            ServerEvent::MessageReceived { payload, .. } => Some(payload.clone()),
            _ => None,
        };
        self.server_events.iter().filter_map(message).collect()
    }

    /// Why the guest is out.
    fn out(&self) -> Option<PeerDisconnect> {
        self.client_events.iter().find_map(|e| match e {
            ClientEvent::Disconnected(why) => Some(why.clone()),
            _ => None,
        })
    }

    fn out_reason(&self) -> Option<DisconnectReason> {
        self.out().map(|why| why.reason)
    }

    /// Why the guest has left, as the server has it.
    fn left(&self) -> Option<DisconnectReason> {
        self.server_events.iter().find_map(|e| match e {
            ServerEvent::ClientDisconnected { packet, .. } => Some(packet.reason),
            _ => None,
        })
    }
}

/// Bytes that cannot be compressed.
fn noise(len: usize) -> Vec<u8> {
    let mut rng = fastrand::Rng::with_seed(7);
    std::iter::repeat_with(|| rng.u8(..)).take(len).collect()
}

#[test]
fn a_guest_joins_over_the_relay_and_both_talk() {
    let mut table = Table::new(config(), false);
    let who = table.join();
    assert_eq!(who.endpoint, Endpoint::Steam(GUEST));
    assert_eq!(who.accounts, [Account::of_steam(GUEST)]);
    assert_eq!(table.client.server_content_packages(), [vanilla()]);
    assert!(table.net.is_checked(HOST, GUEST));

    // Short, packed and in pieces, both ways and in order.
    let messages = [vec![9], vec![4; 6000], noise(5000), noise(1100)];
    for message in &messages {
        table.client.send(message, DeliveryMethod::Reliable, true);
        table
            .server
            .send(who.endpoint, message, DeliveryMethod::Reliable, true);
    }
    table.run(3);
    assert_eq!(table.told(), messages);
    assert_eq!(table.heard(), messages);

    // The ticket and its check end with the visit.
    table.client.disconnect(table.now);
    table.run(3);
    assert_eq!(table.left(), Some(DisconnectReason::Disconnected));
    assert!(!table.net.is_checked(HOST, GUEST));
    assert_eq!(table.net.tickets(), 0);
}

#[test]
fn the_password_is_asked_for_over_the_relay() {
    let cfg = ServerConfig {
        password: Some("tief".to_owned()),
        password_attempts: Some(1),
        ..config()
    };
    let mut table = Table::new(cfg.clone(), false);
    table.run(40);
    let asked = |t: &Table| {
        t.client_events.iter().rev().find_map(|e| match e {
            ClientEvent::PasswordRequired { retries } => Some(*retries),
            _ => None,
        })
    };
    assert_eq!(asked(&table), Some(0));
    table.client.send_password("flach");
    table.run(40);
    assert_eq!(asked(&table), Some(1));
    table.client.send_password("tief");
    table.join();

    // Who guesses is banned by the account they have proven.
    let mut table = Table::new(cfg, false);
    for _ in 0..3 {
        table.run(40);
        table.client.send_password("falsch");
    }
    table.run(5);
    assert_eq!(table.out_reason(), Some(DisconnectReason::Banned));
    let bans = &table.server.config().bans;
    let account = Who::Account(Account::of_steam(GUEST));
    assert!(bans.reason(&[account], 0).is_some());
}

#[test]
fn nobody_joins_over_the_relay_without_a_good_ticket() {
    // Authentication is off for addresses; the relay wants a ticket all the same.
    let net = FakeNetwork::new();
    let mut table = Table::with(config(), false, &net, "Bo");
    // Steam is not there for the guest when they are asked: no ticket is made.
    let mut without = ClientPeer::over_relay(&table.guest, HOST, named("Bo"));
    std::mem::swap(&mut table.client, &mut without);
    drop(without);
    net.fall_silent();
    table.client.start();
    table.run(20);
    assert!(table.joined().is_none() && table.out().is_none());
    // Steam's answer does not come.
    for _ in 0..62 {
        table.step(1.0);
    }
    assert_eq!(
        table.out_reason(),
        Some(DisconnectReason::AuthenticationFailed)
    );
    assert!(!net.is_checked(HOST, GUEST));
}

#[test]
fn a_guest_without_a_ticket_is_refused_on_the_relay() {
    let net = FakeNetwork::new();
    let mut table = Table::with(config(), false, &net, "Bo");
    // The guest was not logged on when they set out, and is now.
    net.cut_off(GUEST, true);
    table.guest_worker.turn();
    table.client = ClientPeer::over_relay(&table.guest, HOST, named("Bo"));
    net.cut_off(GUEST, false);
    table.client.start();
    table.run(20);
    let reason = DisconnectReason::AuthenticationFailed;
    assert_eq!(table.out_reason(), Some(reason));
    assert!(table.joined().is_none() && !net.is_checked(HOST, GUEST));
}

#[test]
fn a_dlc_is_asked_for_and_the_owner_of_a_copy_is_known() {
    let cfg = ServerConfig {
        licences: vec![DLC],
        ..config()
    };
    let mut table = Table::new(cfg.clone(), false);
    table.run(40);
    let reason = DisconnectReason::DlcAuthenticationFailed;
    assert_eq!(table.out_reason(), Some(reason));
    assert!(!table.net.is_checked(HOST, GUEST));

    let mut table = Table::new(cfg, false);
    table.net.give(GUEST, DLC);
    table.net.lend(GUEST, OTHER);
    let who = table.join();
    let both = [GUEST, OTHER].map(Account::of_steam);
    assert_eq!(who.accounts, both);
}

#[test]
fn bans_count_for_every_account() {
    for banned in [GUEST, OTHER] {
        let mut bans = BanList::default();
        let who = Who::Account(Account::of_steam(banned));
        assert!(bans.ban("Bo", who, "enough", None, 0));
        let mut table = Table::new(ServerConfig { bans, ..config() }, false);
        table.net.lend(GUEST, OTHER);
        table.run(40);
        let why = table.out().expect("still there");
        assert_eq!(why.reason, DisconnectReason::Banned);
        assert_eq!(why.additional_information, "enough");
        assert!(!table.net.is_checked(HOST, GUEST));
    }
}

#[test]
fn by_address_a_ticket_is_needed_only_if_the_server_wants_it() {
    let strict = ServerConfig {
        require_authentication: true,
        ..config()
    };
    // With a ticket the account is known in either case.
    for cfg in [strict.clone(), config()] {
        let mut table = Table::new(cfg, true);
        let who = table.join();
        assert_eq!(who.endpoint, Endpoint::Udp(addr(2)));
        assert_eq!(who.accounts, [Account::of_steam(GUEST)]);
    }
    // Without one it depends on the setting.
    for (cfg, joins) in [(strict, false), (config(), true)] {
        let mut table = Table::new(cfg, true);
        let mut plain = ClientPeer::new(table.wires.endpoint(addr(3)), addr(1), named("Cy"));
        plain.start();
        std::mem::swap(&mut table.client, &mut plain);
        drop(plain);
        table.run(60);
        assert_eq!(table.joined().is_some(), joins);
        if joins {
            assert!(table.joined().is_some_and(|who| who.accounts.is_empty()));
        } else {
            let reason = DisconnectReason::AuthenticationFailed;
            assert_eq!(table.out_reason(), Some(reason));
        }
    }
}

#[test]
fn a_nameless_or_outdated_guest_is_refused_after_the_ticket() {
    let mut table = Table::with(config(), false, &FakeNetwork::new(), " ");
    table.run(40);
    assert_eq!(table.out_reason(), Some(DisconnectReason::InvalidName));
    assert!(!table.net.is_checked(HOST, GUEST));
}

#[test]
fn a_silent_side_is_given_up() {
    // The guest falls silent; the server waits a minute.
    let mut table = Table::new(config(), false);
    table.join();
    table.net.cut_off(GUEST, true);
    table.step(59.0);
    table.step(0.5);
    assert_eq!(table.left(), None);
    table.step(1.0);
    assert_eq!(table.left(), Some(DisconnectReason::Timeout));
    assert!(table.server.connected_clients().is_empty());

    // The host falls silent: ten seconds during a round, for ever while one is loaded.
    let mut table = Table::new(config(), false);
    let who = table.join();
    table.client.set_patience(Patience::ROUND);
    table
        .server
        .send(who.endpoint, &[5], DeliveryMethod::Reliable, true);
    table.run(2);
    table.net.cut_off(HOST, true);
    table.client.set_patience(Patience::Endless);
    table.step(300.0);
    assert_eq!(table.out(), None);
    table.client.set_patience(Patience::ROUND);
    table.step(9.0);
    assert_eq!(table.out(), None);
    table.step(1.5);
    assert_eq!(table.out_reason(), Some(DisconnectReason::SteamP2PTimeOut));
}

#[test]
fn signs_of_life_keep_a_quiet_guest() {
    let mut table = Table::new(config(), false);
    let who = table.join();
    for _ in 0..30 {
        table.step(6.0);
        table
            .server
            .send(who.endpoint, &[0], DeliveryMethod::Unreliable, true);
    }
    assert_eq!((table.left(), table.out()), (None, None));
}

#[test]
fn a_broken_connection_has_a_reason() {
    for (broken, reason) in [
        (CloseReason::Failed, DisconnectReason::SteamP2PError),
        (CloseReason::TimedOut, DisconnectReason::SteamP2PTimeOut),
    ] {
        let mut table = Table::new(config(), false);
        table.join();
        table.net.break_links(GUEST, broken);
        table.run(3);
        assert_eq!(table.left(), Some(reason));
        assert_eq!(table.out_reason(), Some(reason));
        assert!(!table.net.is_checked(HOST, GUEST));
    }
}

#[test]
fn whoever_is_thrown_out_hears_why_and_may_come_back() {
    let net = FakeNetwork::new();
    let mut table = Table::with(config(), false, &net, "Bo");
    let who = table.join();
    let why = PeerDisconnect {
        reason: DisconnectReason::Kicked,
        additional_information: "enough".to_owned(),
    };
    table.server.disconnect(who.endpoint, &why, table.now);
    // What they send now is not read.
    table.client.send(&[8], DeliveryMethod::Reliable, true);
    table.run(5);
    assert_eq!(table.out(), Some(why));
    assert!(table.told().is_empty());

    table.client_events.clear();
    table.client = ClientPeer::over_relay(&table.guest, HOST, named("Bo"));
    table.client.start();
    table.join();
}

#[test]
fn floods_are_reported() {
    let cfg = ServerConfig {
        limit: Limit {
            per_minute: 1300,
            ..Limit::default()
        },
        ..config()
    };
    let mut table = Table::new(cfg, false);
    table.join();
    for _ in 0..25 {
        for _ in 0..40 {
            table.client.send(&[1], DeliveryMethod::Reliable, true);
        }
        table.step(1.0);
    }
    let flood = ServerEvent::Flooding {
        from: Endpoint::Steam(GUEST),
        again: false,
    };
    assert!(table.server_events.contains(&flood));
}
