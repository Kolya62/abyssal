// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! End-to-end handshake tests: an Abyssal client and an Abyssal server complete the full
//! Barotrauma connection handshake over an in-memory loopback network and exchange game messages
//! both ways. This is the ADR 0032 first-milestone path: direct IP, authentication off.

use std::net::SocketAddr;

use abyssal_net::client_peer::{ClientConfig, ClientEvent, ClientPeer};
use abyssal_net::headers::{DeliveryMethod, DisconnectReason};
use abyssal_net::server_peer::{ServerConfig, ServerEvent, ServerPeer};
use abyssal_net::structs::ServerContentPackage;
use abyssal_net::transport::{Loopback, LoopbackEndpoint};

fn addr(p: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], p))
}

fn vanilla() -> ServerContentPackage {
    ServerContentPackage {
        name: "Vanilla".to_owned(),
        version: "1.15.41.0".to_owned(),
        hash_bytes: vec![0xAB; 16],
        ugc_id: String::new(),
        install_time_diff_secs: 0,
        is_mandatory: true,
        can_be_downloaded: false,
        steam_app_id: String::new(),
        is_vanilla: true,
    }
}

struct Harness {
    client: ClientPeer<LoopbackEndpoint>,
    server: ServerPeer<LoopbackEndpoint>,
    now: f64,
}

impl Harness {
    fn new(server_cfg: ServerConfig, client_cfg: ClientConfig) -> Self {
        let net = Loopback::new();
        let server_addr = addr(27015);
        let client_addr = addr(40000);
        let server = ServerPeer::new(net.endpoint(server_addr), server_cfg);
        let mut client = ClientPeer::new(net.endpoint(client_addr), server_addr, client_cfg);
        client.start();
        Self {
            client,
            server,
            now: 1.0,
        }
    }

    fn step(&mut self) {
        self.client.update(self.now);
        self.server.update(self.now);
        self.now += 0.016;
    }
}

#[test]
fn full_handshake_with_auth_off_and_data_both_ways() {
    let server_cfg = ServerConfig {
        content_packages: vec![vanilla()],
        ..ServerConfig::default()
    };
    let mut h = Harness::new(server_cfg, ClientConfig::default());

    let mut client_connected = false;
    let mut server_saw_name: Option<String> = None;
    let mut client_got_welcome = false;
    let mut server_got_client_msg = false;
    let mut client_sent = false;

    for _ in 0..400 {
        h.step();

        while let Some(ev) = h.server.poll_event() {
            match ev {
                ServerEvent::ClientConnected { who, name, .. } => {
                    server_saw_name = Some(name);
                    // Welcome the client with a regular (non-init) message; this is what makes
                    // the client report InitializationComplete.
                    h.server.send(
                        who.endpoint,
                        b"welcome aboard",
                        DeliveryMethod::Reliable,
                        false,
                    );
                }
                ServerEvent::MessageReceived { payload, .. } => {
                    if payload == b"hi from client" {
                        server_got_client_msg = true;
                    }
                }
                ServerEvent::ClientDisconnected { packet, .. } => {
                    panic!("unexpected disconnect: {packet:?}");
                }
                ServerEvent::Banned { name } => panic!("{name} is banned"),
                ServerEvent::Flooding { from, .. } => panic!("{from} floods"),
            }
        }

        while let Some(ev) = h.client.poll_event() {
            match ev {
                ClientEvent::InitializationComplete => {
                    client_connected = true;
                    if !client_sent {
                        h.client
                            .send(b"hi from client", DeliveryMethod::Reliable, false);
                        client_sent = true;
                    }
                }
                ClientEvent::MessageReceived { payload } => {
                    if payload == b"welcome aboard" {
                        client_got_welcome = true;
                    }
                }
                ClientEvent::Disconnected(p) => panic!("unexpected client disconnect: {p:?}"),
                ClientEvent::PasswordRequired { .. } => panic!("unexpected password request"),
            }
        }

        if client_connected && client_got_welcome && server_got_client_msg {
            break;
        }
    }

    assert!(client_connected, "client never completed initialization");
    assert_eq!(server_saw_name.as_deref(), Some("Player"));
    assert!(
        client_got_welcome,
        "client never received the welcome message"
    );
    assert!(
        server_got_client_msg,
        "server never received the client's message"
    );

    // The client learned the server's content packages during the handshake.
    assert_eq!(h.client.server_content_packages().len(), 1);
    assert_eq!(h.client.server_content_packages()[0].name, "Vanilla");
}

#[test]
fn an_incompatible_version_is_rejected() {
    let client_cfg = ClientConfig {
        game_version: "1.14.0.0".to_owned(),
        ..ClientConfig::default()
    };
    let mut h = Harness::new(ServerConfig::default(), client_cfg);

    let mut disconnected = None;
    for _ in 0..400 {
        h.step();
        while let Some(ev) = h.client.poll_event() {
            if let ClientEvent::Disconnected(p) = ev {
                disconnected = Some(p);
            }
        }
        if disconnected.is_some() {
            break;
        }
    }
    let p = disconnected.expect("client was not disconnected for a version mismatch");
    assert_eq!(p.reason, DisconnectReason::InvalidVersion);
}

#[test]
fn a_large_message_is_compressed_and_round_trips() {
    let server_cfg = ServerConfig {
        content_packages: vec![vanilla()],
        ..ServerConfig::default()
    };
    let mut h = Harness::new(server_cfg, ClientConfig::default());

    // A highly compressible 4 KiB payload (past the 1000-byte threshold).
    let big: Vec<u8> = (0..4096).map(|i| (i % 7) as u8).collect();
    let mut delivered = false;

    for _ in 0..600 {
        h.step();
        while let Some(ev) = h.server.poll_event() {
            match ev {
                ServerEvent::ClientConnected { who, .. } => {
                    h.server
                        .send(who.endpoint, &big, DeliveryMethod::Reliable, true);
                }
                ServerEvent::ClientDisconnected { packet, .. } => panic!("disconnect: {packet:?}"),
                ServerEvent::MessageReceived { .. }
                | ServerEvent::Banned { .. }
                | ServerEvent::Flooding { .. } => {}
            }
        }
        while let Some(ev) = h.client.poll_event() {
            if let ClientEvent::MessageReceived { payload } = ev {
                assert_eq!(payload, big, "decompressed payload mismatch");
                delivered = true;
            }
        }
        if delivered {
            break;
        }
    }
    assert!(
        delivered,
        "the large compressed message never arrived intact"
    );
}

#[test]
fn who_guesses_the_password_is_banned() {
    let net = Loopback::new();
    let server_addr = addr(27015);
    let cfg = ServerConfig {
        password: Some("right".to_owned()),
        password_attempts: Some(2),
        ..ServerConfig::default()
    };
    let mut server = ServerPeer::new(net.endpoint(server_addr), cfg);
    // Not from this machine, which cannot be banned.
    let guest = |port: u16| SocketAddr::from(([10, 0, 0, 7], port));
    let mut now = 1.0;
    let mut join = |server: &mut ServerPeer<LoopbackEndpoint>, port: u16| {
        let mut client = ClientPeer::new(
            net.endpoint(guest(port)),
            server_addr,
            ClientConfig::default(),
        );
        client.start();
        let mut guesses = 0;
        for _ in 0..2000 {
            client.update(now);
            server.update(now);
            now += 0.016;
            while let Some(ev) = client.poll_event() {
                match ev {
                    ClientEvent::PasswordRequired { retries } => {
                        assert_eq!(retries, guesses);
                        client.send_password("wrong");
                        guesses += 1;
                    }
                    ClientEvent::Disconnected(p) => return (guesses, p),
                    other => panic!("{other:?}"),
                }
            }
        }
        panic!("the guest is still there");
    };
    let (guesses, p) = join(&mut server, 40_001);
    assert_eq!((guesses, p.reason), (3, DisconnectReason::Banned));
    let banned = std::iter::from_fn(|| server.poll_event());
    let banned = banned.filter(|e| matches!(e, ServerEvent::Banned { .. }));
    assert_eq!(banned.count(), 1);
    // The next time there is not even a question, whatever the port.
    let (guesses, p) = join(&mut server, 40_002);
    assert_eq!((guesses, p.reason), (0, DisconnectReason::Banned));
    assert!(!p.additional_information.is_empty());
}
