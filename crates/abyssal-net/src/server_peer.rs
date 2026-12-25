// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server side of the Barotrauma connection handshake, on top of the Lidgren transport.
//! Accepts connections, drives each client through `AuthInfoAndVersion → (Password) →
//! ContentPackageOrder → Success`, then passes game messages through. Our own design, modelled on
//! `LidgrenServerPeer` / `ServerPeer`.
//!
//! Rules: `docs/specs/net-connection.md`. With [`ServerConfig::require_authentication`] off, a
//! client with no auth ticket is accepted as unauthenticated — the supported no-Steam path
//! (ADR 0032). The server respects the delivery method in each message's header.

mod proof;

use std::collections::VecDeque;
use std::net::SocketAddr;

use abyssal_steam::{Steam, SteamId};
use proof::Proving;

use crate::bans::{BanList, today};
use crate::bitstream::BitReader;
use crate::compress::{prepare_for_sending, read_incoming};
use crate::connection::Config;
use crate::endpoint::{Endpoint, Identity};
use crate::headers::{ConnectionInitialization, DeliveryMethod, DisconnectReason, PacketHeader};
use crate::net_peer::{NetEvent, NetPeer};
use crate::netstruct::{from_reader, to_bytes};
use crate::peer::PeerPacketHeaders;
use crate::relay::flood::Limit;
use crate::relay::server::{Incoming, RelayServer};
use crate::structs::{
    ClientAuthTicketAndVersion, ClientPeerPassword, PeerDisconnect, ServerContentPackage,
    ServerPeerContentPackageOrder, ServerPeerPassword, read_peer_message, salt_password,
    write_peer_message,
};
use crate::transport::Datagram;
use crate::who::Who;

/// The subset of server settings the handshake needs. The full settings (read from the install
/// read-only and written under Abyssal's data folder, ADR 0032) live at a higher layer.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// The server's display name.
    pub server_name: String,
    /// Maximum simultaneous connected clients.
    pub max_players: usize,
    /// The server password, or `None` for an open server.
    pub password: Option<String>,
    /// Whether clients over UDP must present a valid Steam auth ticket. Off is the no-Steam path;
    /// over Steam's relay everybody must.
    pub require_authentication: bool,
    /// The DLC every client whose ticket is checked has to own, by their numbers at Steam.
    pub licences: Vec<u32>,
    /// How much a client may send over the relay.
    pub limit: Limit,
    /// Whether clients may download missing mods from the server.
    pub allow_mod_downloads: bool,
    /// The server's enabled content packages, in load order.
    pub content_packages: Vec<ServerContentPackage>,
    /// The server's game version (for the compatibility check), e.g. `"1.15.41.0"`.
    pub game_version: String,
    /// The secret by which the server knows the player who runs it.
    pub owner_key: Option<i32>,
    /// Who may not join.
    pub bans: BanList,
    /// Wrong passwords after which an address is banned; `None`: never.
    pub password_attempts: Option<i32>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server_name: "Abyssal Server".to_owned(),
            max_players: 16,
            password: None,
            require_authentication: false,
            licences: Vec::new(),
            limit: Limit::default(),
            allow_mod_downloads: true,
            content_packages: Vec::new(),
            game_version: abyssal_core::TARGET_GAME_VERSION.to_string(),
            owner_key: None,
            bans: BanList::default(),
            password_attempts: None,
        }
    }
}

/// Something the application should react to on the server.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerEvent {
    /// A client finished the handshake and joined.
    ClientConnected {
        /// Where the client is and who, as far as they have proven it.
        who: Identity,
        /// The name the client chose.
        name: String,
        /// It is the player who runs the server.
        owner: bool,
    },
    /// A game message arrived from a connected client (decompressed).
    MessageReceived {
        /// The sender.
        from: Endpoint,
        /// The message payload bytes.
        payload: Vec<u8>,
    },
    /// Somebody has been banned for guessing the password.
    Banned {
        /// The name they gave.
        name: String,
    },
    /// A client disconnected.
    ClientDisconnected {
        /// Where the client was.
        from: Endpoint,
        /// Why it disconnected.
        packet: PeerDisconnect,
    },
    /// Somebody sends too much over the relay.
    Flooding {
        /// Who.
        from: Endpoint,
        /// It is not the first time: they are to be banned.
        again: bool,
    },
}

/// Why somebody is banned who guesses.
const TOO_MANY_PASSWORDS: &str = "Too many wrong passwords";

#[derive(Debug)]
struct PendingClient {
    who: Identity,
    /// Their ticket, while Steam looks at it.
    proving: Option<Proving>,
    name: Option<String>,
    owner: bool,
    step: ConnectionInitialization,
    update_time: f64,
    password_salt: Option<i32>,
    password_retries: i32,
}

impl PendingClient {
    fn new(at: Endpoint, now: f64) -> Self {
        Self {
            who: Identity::unproven(at),
            proving: None,
            name: None,
            owner: false,
            step: ConnectionInitialization::AuthInfoAndVersion,
            update_time: now,
            password_salt: None,
            password_retries: 0,
        }
    }
}

/// The server peer: clients come over UDP and, if a player hosts with Steam, over its relay.
#[derive(Debug)]
pub struct ServerPeer<S: Datagram> {
    peer: NetPeer<S>,
    relay: Option<RelayServer>,
    steam: Option<Steam>,
    cfg: ServerConfig,
    pending: Vec<PendingClient>,
    connected: Vec<Endpoint>,
    /// Whose tickets Steam has checked. It is told when they are gone.
    checked: Vec<(Endpoint, SteamId)>,
    events: VecDeque<ServerEvent>,
}

impl<S: Datagram> ServerPeer<S> {
    /// Creates a server peer listening on `socket`.
    #[must_use]
    pub fn new(socket: S, cfg: ServerConfig) -> Self {
        Self {
            peer: NetPeer::server(socket, Config::server()),
            relay: None,
            steam: None,
            cfg,
            pending: Vec::new(),
            connected: Vec::new(),
            checked: Vec::new(),
            events: VecDeque::new(),
        }
    }

    /// Lets Steam check tickets and, with `relay`, players join over it.
    pub fn use_steam(&mut self, steam: Steam, relay: bool) {
        self.relay = relay.then(|| RelayServer::new(&steam));
        self.steam = Some(steam);
    }

    /// The configuration.
    #[must_use]
    pub fn config(&self) -> &ServerConfig {
        &self.cfg
    }

    /// The configuration (what a later client is told).
    pub fn config_mut(&mut self) -> &mut ServerConfig {
        &mut self.cfg
    }

    /// The address the server listens on.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.peer.local_addr()
    }

    /// Where the connected clients are.
    #[must_use]
    pub fn connected_clients(&self) -> &[Endpoint] {
        &self.connected
    }

    /// Takes the next server event, if any.
    pub fn poll_event(&mut self) -> Option<ServerEvent> {
        self.events.pop_front()
    }

    /// Sends a game message to `to` with the given delivery method.
    pub fn send(&mut self, to: Endpoint, payload: &[u8], delivery: DeliveryMethod, compress: bool) {
        if !self.connected.contains(&to) {
            return;
        }
        let addr = match to {
            Endpoint::Udp(addr) => addr,
            Endpoint::Steam(id) => {
                if let Some(relay) = &mut self.relay {
                    relay.send(id, payload, delivery, compress);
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
        match delivery {
            DeliveryMethod::Reliable => self.peer.send_reliable(addr, bytes),
            DeliveryMethod::Unreliable => self.peer.send_unreliable(addr, bytes),
        }
    }

    /// Disconnects a client with `packet`.
    pub fn disconnect(&mut self, client: Endpoint, packet: &PeerDisconnect, now: f64) {
        match client {
            Endpoint::Udp(addr) => self.peer.disconnect(addr, &packet.to_lidgren_string(), now),
            Endpoint::Steam(id) => {
                if let Some(relay) = &mut self.relay {
                    relay.dismiss(id, packet, now);
                }
            }
        }
        self.forget(client);
    }

    /// Somebody is gone or has to go.
    fn forget(&mut self, client: Endpoint) {
        self.connected.retain(|at| *at != client);
        self.pending.retain(|p| p.who.endpoint != client);
        let steam = self.steam.as_ref();
        self.checked.retain(|(at, id)| {
            if *at == client
                && let Some(steam) = steam
            {
                steam.end_check(*id);
            }
            *at != client
        });
    }

    /// Advances the server at time `now` (seconds).
    pub fn update(&mut self, now: f64) {
        self.peer.update(now);

        while let Some(ev) = self.peer.poll_event() {
            match ev {
                NetEvent::Approval { addr } => {
                    if let Some(packet) = self.banned(&[Who::address(addr.ip())]) {
                        self.peer.deny(addr, &packet.to_lidgren_string());
                    } else if self.connected.len() >= self.cfg.max_players {
                        self.peer.deny(
                            addr,
                            &PeerDisconnect::with_reason(DisconnectReason::ServerFull)
                                .to_lidgren_string(),
                        );
                    } else {
                        self.peer.approve(addr, now);
                    }
                }
                NetEvent::Connected { addr } => self.arrived(addr.into(), now),
                NetEvent::Data { addr, payload, .. } => self.handle_data(addr, &payload, now),
                NetEvent::Disconnected { addr, reason } => {
                    self.left(addr.into(), PeerDisconnect::from_lidgren_string(&reason));
                }
            }
        }

        let limit = self.cfg.limit;
        let incoming = self.relay.as_mut().map_or_else(Vec::new, |relay| {
            relay.limit = limit;
            relay.update(now)
        });
        for incoming in incoming {
            self.take(incoming, now);
        }

        // Drive the pending clients' handshakes.
        let all: Vec<Endpoint> = self.pending.iter().map(|p| p.who.endpoint).collect();
        for client in all {
            self.follow_proof(client, now);
            self.update_pending_client(client, now);
        }
    }

    fn arrived(&mut self, client: Endpoint, now: f64) {
        let known = self.pending.iter().any(|p| p.who.endpoint == client);
        if !known && !self.connected.contains(&client) {
            self.pending.push(PendingClient::new(client, now));
        }
    }

    fn left(&mut self, client: Endpoint, packet: PeerDisconnect) {
        self.forget(client);
        self.events.push_back(ServerEvent::ClientDisconnected {
            from: client,
            packet,
        });
    }

    /// Something that has come over the relay.
    fn take(&mut self, incoming: Incoming, now: f64) {
        match incoming {
            Incoming::Arrived(id) => {
                let client = Endpoint::Steam(id);
                self.arrived(client, now);
                if let Some(packet) = self.banned(&[client.who()]) {
                    self.disconnect(client, &packet, now);
                }
            }
            Incoming::Step(id, step, body) => {
                self.read_init_step(Endpoint::Steam(id), step, &mut BitReader::new(&body), now);
            }
            Incoming::Message(id, payload) => {
                let from = Endpoint::Steam(id);
                if self.connected.contains(&from) {
                    self.events
                        .push_back(ServerEvent::MessageReceived { from, payload });
                }
            }
            Incoming::Left(id, why) => self.left(Endpoint::Steam(id), why),
            Incoming::Broken(id) => {
                let (from, reason) = (Endpoint::Steam(id), DisconnectReason::MalformedData);
                let connected = self.connected.contains(&from);
                self.reject(from, reason, now);
                if connected {
                    self.left(from, PeerDisconnect::with_reason(reason));
                }
            }
            Incoming::Flooding(id, again) => {
                let from = Endpoint::Steam(id);
                self.events.push_back(ServerEvent::Flooding { from, again });
            }
        }
    }

    fn handle_data(&mut self, addr: SocketAddr, payload: &[u8], now: f64) {
        let mut r = BitReader::new(payload);
        let headers = match from_reader::<PeerPacketHeaders>(&mut r) {
            Ok(h) => h,
            Err(e) => {
                tracing::debug!("server: malformed peer headers from {addr}: {e}");
                return;
            }
        };

        let from = Endpoint::Udp(addr);
        let is_init = headers.packet_header.is_connection_initialization_step();
        let is_pending = self.pending.iter().any(|p| p.who.endpoint == from);

        if is_init && is_pending {
            if let Some(step) = headers.initialization {
                self.read_init_step(from, step, &mut r, now);
            }
        } else if !is_init {
            if self.connected.contains(&from) {
                match read_peer_message(&mut r) {
                    Ok(buffer) => {
                        match read_incoming(&buffer, headers.packet_header.is_compressed()) {
                            Ok(payload) => {
                                self.events
                                    .push_back(ServerEvent::MessageReceived { from, payload });
                            }
                            Err(e) => tracing::debug!("server: bad compressed message: {e}"),
                        }
                    }
                    Err(e) => tracing::debug!("server: malformed message body from {addr}: {e}"),
                }
            } else {
                // A non-init message from an unauthenticated peer: kick it.
                self.reject(from, DisconnectReason::AuthenticationRequired, now);
            }
        }
    }

    fn read_init_step(
        &mut self,
        client: Endpoint,
        step: ConnectionInitialization,
        r: &mut BitReader,
        now: f64,
    ) {
        let Some(idx) = { self.pending.iter() }.position(|p| p.who.endpoint == client) else {
            return;
        };
        if self.pending[idx].step != step {
            return;
        }
        self.pending[idx].update_time = now;

        match step {
            ConnectionInitialization::AuthInfoAndVersion => {
                // It answers again while Steam looks at its ticket.
                if self.pending[idx].proving.is_none() {
                    let packet = from_reader::<ClientAuthTicketAndVersion>(r).ok();
                    self.introduce(client, packet, now);
                }
            }
            ConnectionInitialization::Password => {
                let packet = match from_reader::<ClientPeerPassword>(r) {
                    Ok(p) => p,
                    Err(_) => {
                        self.reject(client, DisconnectReason::MalformedData, now);
                        return;
                    }
                };
                let Some(salt) = self.pending[idx].password_salt else {
                    tracing::debug!("server: password from {client} without a salt");
                    return;
                };
                if self.password_correct(&packet.password, salt) {
                    self.pending[idx].step = ConnectionInitialization::ContentPackageOrder;
                } else {
                    self.pending[idx].password_retries += 1;
                    let tries = self.pending[idx].password_retries;
                    if self.cfg.password_attempts.is_some_and(|most| tries > most) {
                        self.ban_guesser(idx);
                        self.reject(client, DisconnectReason::Banned, now);
                        return;
                    }
                }
                self.pending[idx].update_time = now;
            }
            ConnectionInitialization::ContentPackageOrder => {
                self.pending[idx].step = ConnectionInitialization::Success;
                self.pending[idx].update_time = now;
            }
            ConnectionInitialization::Success | ConnectionInitialization::ConnectionStarted => {}
        }
    }

    /// Bans somebody who guesses the password: by the accounts they have proven, or by where they
    /// come from.
    fn ban_guesser(&mut self, idx: usize) {
        let client = &self.pending[idx];
        let name = client.name.clone().unwrap_or_default();
        let mut marks: Vec<Who> = { client.who.accounts.iter().cloned() }
            .map(Who::Account)
            .collect();
        if marks.is_empty() {
            marks.push(client.who.endpoint.who());
        }
        let mut banned = false;
        for who in marks {
            let bans = &mut self.cfg.bans;
            banned |= bans.ban(&name, who, TOO_MANY_PASSWORDS, None, today());
        }
        if banned {
            self.events.push_back(ServerEvent::Banned { name });
        }
    }

    fn update_pending_client(&mut self, client: Endpoint, now: f64) {
        let Some(idx) = { self.pending.iter() }.position(|p| p.who.endpoint == client) else {
            return;
        };

        if self.connected.len() >= self.cfg.max_players
            && self.pending[idx].step != ConnectionInitialization::Success
        {
            self.reject(client, DisconnectReason::ServerFull, now);
            return;
        }

        if self.pending[idx].step == ConnectionInitialization::Success {
            // Move to connected, tell the app, and send one init(Success) as the original does.
            let joined = self.pending.remove(idx);
            self.connected.push(client);
            self.events.push_back(ServerEvent::ClientConnected {
                who: joined.who,
                name: joined.name.unwrap_or_default(),
                owner: joined.owner,
            });
            self.send_step(client, ConnectionInitialization::Success, &[]);
            return;
        }

        if now < self.pending[idx].update_time {
            return;
        }
        self.pending[idx].update_time = now + 1.0;

        let step = self.pending[idx].step;
        let body = match step {
            ConnectionInitialization::ContentPackageOrder => {
                let order = ServerPeerContentPackageOrder {
                    server_name: self.cfg.server_name.clone(),
                    content_packages: self.cfg.content_packages.clone(),
                    allow_mod_downloads: self.cfg.allow_mod_downloads,
                };
                to_bytes(&order)
            }
            ConnectionInitialization::Password => {
                let salt = *self.pending[idx]
                    .password_salt
                    .get_or_insert_with(random_salt);
                let packet = ServerPeerPassword {
                    salt: Some(salt),
                    retries_left: Some(self.pending[idx].password_retries),
                };
                to_bytes(&packet)
            }
            _ => Vec::new(),
        };
        self.send_step(client, step, &body);
    }

    /// What somebody is told who is banned; `None` if they are not.
    fn banned(&self, who: &[Who]) -> Option<PeerDisconnect> {
        let why = self.cfg.bans.reason(who, today())?;
        let mut packet = PeerDisconnect::with_reason(DisconnectReason::Banned);
        packet.additional_information = why.to_owned();
        Some(packet)
    }

    fn reject(&mut self, client: Endpoint, reason: DisconnectReason, now: f64) {
        self.disconnect(client, &PeerDisconnect::with_reason(reason), now);
    }

    fn password_correct(&self, input: &[u8], salt: i32) -> bool {
        match &self.cfg.password {
            None => true,
            Some(pw) => salt_password(pw.as_bytes(), salt) == input,
        }
    }

    /// Asks for a step of the handshake, or says that it is over.
    fn send_step(&mut self, to: Endpoint, step: ConnectionInitialization, body: &[u8]) {
        match to {
            Endpoint::Udp(addr) => {
                let mut bytes = to_bytes(&server_init_headers(step));
                bytes.extend_from_slice(body);
                self.peer.send_reliable(addr, bytes);
            }
            Endpoint::Steam(id) => {
                if let Some(relay) = &self.relay {
                    relay.send_step(id, step, body);
                }
            }
        }
    }
}

fn server_init_headers(step: ConnectionInitialization) -> PeerPacketHeaders {
    PeerPacketHeaders {
        delivery_method: DeliveryMethod::Reliable,
        packet_header: PacketHeader::IS_CONNECTION_INITIALIZATION_STEP
            | PacketHeader::IS_SERVER_MESSAGE,
        initialization: Some(step),
    }
}

/// Barotrauma's version compatibility: major, minor and build must match; the revision is ignored
/// (`NetworkMember.IsCompatible`).
#[must_use]
pub fn version_compatible(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> [u32; 3] {
        let mut it = v.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
        [
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
        ]
    }
    parts(a) == parts(b)
}

fn random_salt() -> i32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    (nanos as i32) ^ 0x5F3759DF
}
