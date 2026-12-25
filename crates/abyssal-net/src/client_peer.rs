// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client side of the Barotrauma connection handshake, on top of the Lidgren transport or of
//! Steam's relay (`docs/specs/net-steam.md`). Drives the `AuthInfoAndVersion → (Password) → ContentPackageOrder → Success` steps and then
//! passes game messages through. Our own design, modelled on `LidgrenClientPeer` / `ClientPeer`.
//!
//! Rules: `docs/specs/net-connection.md`. Every message is a `PeerPacketHeaders` struct followed
//! by an optional body struct; the client always forwards to Lidgren reliably (as the original's
//! `LidgrenClientPeer.SendMsgInternal` does), writing the requested delivery method into the
//! header only. What is different over the relay is the business of [`crate::relay`].

use std::collections::VecDeque;
use std::net::SocketAddr;

use abyssal_steam::{OwnTicket, Steam, SteamId, TicketFor, TicketRequest, account_text};

use crate::bitstream::BitReader;
use crate::compress::{prepare_for_sending, read_incoming};
use crate::connection::Config;
use crate::headers::{ConnectionInitialization, DeliveryMethod, DisconnectReason, PacketHeader};
use crate::net_peer::{NetEvent, NetPeer};
use crate::netstruct::{from_reader, to_bytes};
use crate::peer::PeerPacketHeaders;
use crate::relay::Read;
use crate::relay::client::{Patience, RelayClient};
use crate::structs::{
    AuthenticationTicket, AuthenticationTicketKind, ClientAuthTicketAndVersion, ClientPeerPassword,
    PeerDisconnect, ServerContentPackage, ServerPeerContentPackageOrder, ServerPeerPassword,
    read_peer_message, salt_password, write_peer_message,
};
use crate::transport::Datagram;

/// What the client knows about itself when joining.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// The player's chosen name.
    pub name: String,
    /// The client's game version, e.g. `"1.15.41.0"`.
    pub game_version: String,
    /// The client's language identifier (e.g. `"english"`).
    pub language: String,
    /// The owner key when this client hosts its own server child process.
    pub owner_key: Option<i32>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            name: "Player".to_owned(),
            game_version: abyssal_core::TARGET_GAME_VERSION.to_string(),
            language: "english".to_owned(),
            owner_key: None,
        }
    }
}

/// Something the application should react to on the client.
#[derive(Debug, Clone, PartialEq)]
pub enum ClientEvent {
    /// The handshake finished; the client is now in the game session.
    InitializationComplete,
    /// A game message arrived (decompressed): the Barotrauma message bytes.
    MessageReceived {
        /// The message payload bytes.
        payload: Vec<u8>,
    },
    /// The server asked for a password; call [`ClientPeer::send_password`].
    PasswordRequired {
        /// How many wrong attempts have already been made.
        retries: i32,
    },
    /// The connection ended.
    Disconnected(PeerDisconnect),
}

/// The way to the server.
#[derive(Debug)]
enum Wire<S: Datagram> {
    /// Over UDP.
    Udp {
        peer: NetPeer<S>,
        server: SocketAddr,
    },
    /// Over Steam's relay.
    Relay(Option<RelayClient>, SteamId, Steam),
}

/// How the player proves who they are: with a ticket of their Steam library for this server.
#[derive(Debug)]
struct Proof {
    account: SteamId,
    request: Option<TicketRequest>,
    /// It is good as long as this lives, which is as long as the player is on the server.
    ticket: Option<OwnTicket>,
}

/// The client peer.
#[derive(Debug)]
pub struct ClientPeer<S: Datagram> {
    wire: Wire<S>,
    proof: Option<Proof>,
    /// The server has asked who the player is and has got no answer yet.
    asked: bool,
    cfg: ClientConfig,
    step: ConnectionInitialization,
    content_package_order_received: bool,
    server_content_packages: Vec<ServerContentPackage>,
    allow_mod_downloads: bool,
    password_salt: i32,
    active: bool,
    events: VecDeque<ClientEvent>,
}

impl<S: Datagram> ClientPeer<S> {
    /// Creates a client peer that will connect to `server_addr` over `socket`.
    #[must_use]
    pub fn new(socket: S, server_addr: SocketAddr, cfg: ClientConfig) -> Self {
        Self {
            wire: Wire::Udp {
                peer: NetPeer::client(socket, Config::client()),
                server: server_addr,
            },
            proof: None,
            asked: false,
            cfg,
            step: ConnectionInitialization::AuthInfoAndVersion,
            content_package_order_received: false,
            server_content_packages: Vec::new(),
            allow_mod_downloads: true,
            password_salt: 0,
            active: false,
            events: VecDeque::new(),
        }
    }

    /// Creates a client peer that will connect to the server of a player over Steam's relay. It
    /// shows the server a ticket.
    #[must_use]
    pub fn over_relay(steam: &Steam, host: SteamId, cfg: ClientConfig) -> Self {
        let mut peer = Self {
            wire: Wire::Relay(None, host, steam.clone()),
            proof: None,
            asked: false,
            cfg,
            step: ConnectionInitialization::AuthInfoAndVersion,
            content_package_order_received: false,
            server_content_packages: Vec::new(),
            allow_mod_downloads: true,
            password_salt: 0,
            active: false,
            events: VecDeque::new(),
        };
        peer.prove(steam);
        peer
    }

    /// Lets the player prove who they are, if they are logged on to Steam. To be called before
    /// [`ClientPeer::start`]. Without this, or without Steam, they join without proof, which a
    /// server may refuse.
    pub fn prove(&mut self, steam: &Steam) {
        let Some(me) = steam.me() else {
            return;
        };
        let server = match &self.wire {
            Wire::Udp { server, .. } => TicketFor::Address(*server),
            Wire::Relay(_, host, _) => TicketFor::Player(*host),
        };
        self.proof = Some(Proof {
            account: me.id,
            request: Some(steam.ticket(server)),
            ticket: None,
        });
    }

    /// How long a silent server is waited for. Over UDP the transport decides by itself.
    pub fn set_patience(&mut self, patience: Patience) {
        if let Wire::Relay(Some(relay), ..) = &mut self.wire {
            relay.set_patience(patience);
        }
    }

    /// Begins connecting.
    pub fn start(&mut self) {
        if self.active {
            return;
        }
        self.content_package_order_received = false;
        self.step = ConnectionInitialization::AuthInfoAndVersion;
        self.active = true;
        match &mut self.wire {
            Wire::Udp { peer, server } => peer.connect(*server),
            Wire::Relay(relay, host, steam) => *relay = Some(RelayClient::new(steam, *host)),
        }
    }

    /// Whether the client is still active (connecting or connected).
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The content packages the server reported, once received.
    #[must_use]
    pub fn server_content_packages(&self) -> &[ServerContentPackage] {
        &self.server_content_packages
    }

    /// Whether the server allows downloading missing mods.
    #[must_use]
    pub fn allow_mod_downloads(&self) -> bool {
        self.allow_mod_downloads
    }

    /// The round-trip time estimate in seconds, if connected over UDP. The relay does not tell.
    #[must_use]
    pub fn average_rtt(&self) -> Option<f64> {
        match &self.wire {
            Wire::Udp { peer, server } => peer.connection(*server).map(|c| c.average_rtt()),
            Wire::Relay(..) => None,
        }
    }

    /// Takes the next client event, if any.
    pub fn poll_event(&mut self) -> Option<ClientEvent> {
        self.events.pop_front()
    }

    /// Advances the client at time `now` (seconds).
    pub fn update(&mut self, now: f64) {
        if !self.active {
            return;
        }
        match &mut self.wire {
            Wire::Udp { peer, .. } => {
                peer.update(now);
                let events: Vec<_> = std::iter::from_fn(|| peer.poll_event()).collect();
                for event in events {
                    match event {
                        NetEvent::Data { payload, .. } => self.handle_data(&payload),
                        NetEvent::Disconnected { reason, .. } => {
                            self.end(PeerDisconnect::from_lidgren_string(&reason));
                        }
                        NetEvent::Connected { .. } | NetEvent::Approval { .. } => {}
                    }
                }
            }
            Wire::Relay(relay, ..) => {
                let read = relay.as_mut().map_or_else(Vec::new, |r| r.update(now));
                for read in read {
                    self.take(read);
                }
            }
        }
        self.answer_who();
    }

    /// It is over.
    fn end(&mut self, why: PeerDisconnect) {
        if !self.active {
            return;
        }
        self.active = false;
        self.proof = None;
        if let Wire::Relay(relay, ..) = &mut self.wire {
            *relay = None;
        }
        self.events.push_back(ClientEvent::Disconnected(why));
    }

    /// Something that has come over the relay.
    fn take(&mut self, read: Read) {
        if !self.active {
            return;
        }
        match read {
            Read::Step(step, body) => {
                if self.step != ConnectionInitialization::Success {
                    self.read_init_step(step, &mut BitReader::new(&body));
                }
            }
            Read::Message(payload) => {
                let known = self.content_package_order_received;
                if !known || self.server_content_packages.is_empty() {
                    tracing::warn!("the server has not said which content it uses");
                    let why = PeerDisconnect::with_reason(DisconnectReason::Disconnected);
                    if let Wire::Relay(Some(relay), ..) = &mut self.wire {
                        relay.leave(&why);
                    }
                    self.end(why);
                    return;
                }
                self.on_initialization_complete();
                self.events
                    .push_back(ClientEvent::MessageReceived { payload });
            }
            Read::Goodbye(why) => self.end(why),
            Read::Nothing => {}
        }
    }

    /// Tells the server who the player is, once it has asked and the ticket is there.
    fn answer_who(&mut self) {
        if let Some(proof) = &mut self.proof
            && let Some(made) = proof.request.as_ref().and_then(TicketRequest::poll)
        {
            proof.request = None;
            match made {
                Ok(ticket) => proof.ticket = Some(ticket),
                Err(e) => tracing::warn!("Steam makes no ticket for this server: {e}"),
            }
        }
        let waits = { self.proof.as_ref() }.is_some_and(|p| p.request.is_some());
        if !self.active || !self.asked || waits {
            return;
        }
        self.asked = false;
        let proof = self.proof.as_ref();
        // The account first, then the ticket as the library has made it.
        let ticket = proof.and_then(|p| {
            let data = [&p.account.0.to_le_bytes()[..], p.ticket.as_ref()?.bytes()].concat();
            Some(AuthenticationTicket {
                kind: AuthenticationTicketKind::SteamAuthTicketForSteamHost,
                data,
            })
        });
        let body = ClientAuthTicketAndVersion {
            name: self.cfg.name.clone(),
            owner_key: self.cfg.owner_key,
            account_id: proof.map(|p| account_text(p.account)),
            auth_ticket: ticket,
            game_version: self.cfg.game_version.clone(),
            language: self.cfg.language.clone(),
        };
        self.send_step(
            ConnectionInitialization::AuthInfoAndVersion,
            &to_bytes(&body),
        );
    }

    /// Ends the connection.
    pub fn disconnect(&mut self, now: f64) {
        if self.active {
            let packet = PeerDisconnect::with_reason(DisconnectReason::Disconnected);
            match &mut self.wire {
                Wire::Udp { peer, server } => {
                    peer.disconnect(*server, &packet.to_lidgren_string(), now);
                    peer.update(now);
                }
                Wire::Relay(relay, ..) => {
                    if let Some(mut relay) = relay.take() {
                        relay.leave(&packet);
                    }
                }
            }
            self.active = false;
            self.proof = None;
        }
    }

    /// Sends a game message with the given delivery method, compressing past the threshold.
    pub fn send(&mut self, payload: &[u8], delivery: DeliveryMethod, compress: bool) {
        if !self.active {
            return;
        }
        let (peer, server) = match &mut self.wire {
            Wire::Udp { peer, server } => (peer, *server),
            Wire::Relay(relay, ..) => {
                if let Some(relay) = relay {
                    relay.send(payload, delivery, compress);
                }
                return;
            }
        };
        let prepared = prepare_for_sending(payload, compress);
        let headers = PeerPacketHeaders {
            delivery_method: delivery,
            packet_header: if prepared.compressed {
                PacketHeader::IS_COMPRESSED
            } else {
                PacketHeader::NONE
            },
            initialization: None,
        };
        let mut bytes = to_bytes(&headers);
        bytes.extend_from_slice(&write_peer_message(&prepared.data));
        // The client always sends reliably over UDP.
        peer.send_reliable(server, bytes);
    }

    /// Sends the salted password in response to a [`ClientEvent::PasswordRequired`].
    pub fn send_password(&mut self, password: &str) {
        if !self.active || self.step != ConnectionInitialization::Password {
            return;
        }
        let body = ClientPeerPassword {
            password: salt_password(password.as_bytes(), self.password_salt),
        };
        self.send_step(ConnectionInitialization::Password, &to_bytes(&body));
    }

    fn handle_data(&mut self, payload: &[u8]) {
        let mut r = BitReader::new(payload);
        let headers = match from_reader::<PeerPacketHeaders>(&mut r) {
            Ok(h) => h,
            Err(e) => {
                tracing::debug!("client: malformed peer headers: {e}");
                return;
            }
        };

        if headers.packet_header.is_connection_initialization_step() {
            if self.step == ConnectionInitialization::Success {
                return;
            }
            let Some(step) = headers.initialization else {
                tracing::debug!("client: initialization step missing");
                return;
            };
            self.read_init_step(step, &mut r);
        } else {
            self.on_initialization_complete();
            match read_peer_message(&mut r) {
                Ok(buffer) => match read_incoming(&buffer, headers.packet_header.is_compressed()) {
                    Ok(payload) => self
                        .events
                        .push_back(ClientEvent::MessageReceived { payload }),
                    Err(e) => tracing::debug!("client: bad compressed message: {e}"),
                },
                Err(e) => tracing::debug!("client: malformed message body: {e}"),
            }
        }
    }

    fn read_init_step(&mut self, server_step: ConnectionInitialization, r: &mut BitReader) {
        match server_step {
            ConnectionInitialization::AuthInfoAndVersion => {
                if self.step != ConnectionInitialization::AuthInfoAndVersion {
                    return;
                }
                self.asked = true;
                self.answer_who();
            }
            ConnectionInitialization::ContentPackageOrder => {
                if matches!(
                    self.step,
                    ConnectionInitialization::AuthInfoAndVersion
                        | ConnectionInitialization::Password
                ) {
                    self.step = ConnectionInitialization::ContentPackageOrder;
                }
                if self.step != ConnectionInitialization::ContentPackageOrder {
                    return;
                }
                match from_reader::<ServerPeerContentPackageOrder>(r) {
                    Ok(order) => {
                        if !self.content_package_order_received {
                            self.server_content_packages = order.content_packages;
                            self.allow_mod_downloads = order.allow_mod_downloads;
                            self.content_package_order_received = true;
                        }
                    }
                    Err(e) => {
                        tracing::debug!("client: malformed content package order: {e}");
                        return;
                    }
                }
                self.send_step(ConnectionInitialization::ContentPackageOrder, &[]);
            }
            ConnectionInitialization::Password => {
                if self.step == ConnectionInitialization::AuthInfoAndVersion {
                    self.step = ConnectionInitialization::Password;
                }
                if self.step != ConnectionInitialization::Password {
                    return;
                }
                match from_reader::<ServerPeerPassword>(r) {
                    Ok(p) => {
                        self.password_salt = p.salt.unwrap_or(0);
                        let retries = p.retries_left.unwrap_or(0);
                        self.events
                            .push_back(ClientEvent::PasswordRequired { retries });
                    }
                    Err(e) => tracing::debug!("client: malformed password packet: {e}"),
                }
            }
            ConnectionInitialization::Success | ConnectionInitialization::ConnectionStarted => {}
        }
    }

    fn on_initialization_complete(&mut self) {
        if self.step == ConnectionInitialization::Success {
            return;
        }
        self.step = ConnectionInitialization::Success;
        self.events.push_back(ClientEvent::InitializationComplete);
    }

    /// Answers a step of the handshake.
    fn send_step(&mut self, step: ConnectionInitialization, body: &[u8]) {
        match &mut self.wire {
            Wire::Udp { peer, server } => {
                let mut bytes = to_bytes(&init_headers(step));
                bytes.extend_from_slice(body);
                peer.send_reliable(*server, bytes);
            }
            Wire::Relay(relay, ..) => {
                if let Some(relay) = relay {
                    relay.send_step(step, body);
                }
            }
        }
    }
}

/// Builds the header for a connection-initialization step message.
fn init_headers(step: ConnectionInitialization) -> PeerPacketHeaders {
    PeerPacketHeaders {
        delivery_method: DeliveryMethod::Reliable,
        packet_header: PacketHeader::IS_CONNECTION_INITIALIZATION_STEP,
        initialization: Some(step),
    }
}
