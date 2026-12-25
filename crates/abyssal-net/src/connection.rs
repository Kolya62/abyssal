// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One Lidgren connection: the handshake state machine, heartbeat, ping/RTT and the dispatch of
//! library and user messages to the reliability channels. Ported from Lidgren.Network (MIT,
//! `THIRD_PARTY_NOTICES.md`): `NetConnection`, `NetConnection.Handshake`, `NetConnection.Latency`.
//!
//! Rules: `docs/specs/net-lidgren.md` ("The live connection"). A [`Connection`] never touches a
//! socket; it writes the packets it wants to send into [`Connection::wire_out`] and the owning
//! [`crate::net_peer::NetPeer`] puts them on the wire. Likewise it collects released application
//! payloads and status changes for the peer to drain.

use std::collections::VecDeque;
use std::net::SocketAddr;

use crate::bitstream::{BitReader, BitWriter};
use crate::channels::{
    Outgoing, Released, ReliableOrderedReceiver, ReliableSender, UnreliableReceiver,
    UnreliableSender,
};
use crate::fragments::{Joiner, Splitter};
use crate::lidgren::{MessageType, RawMessage};

/// The failure reason Lidgren itself uses when a connection never answers.
pub const NO_RESPONSE_MESSAGE: &str =
    "Failed to establish connection - no response from remote host";

/// A connection's status (`NetConnectionStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Nothing has happened yet.
    None,
    /// We sent a Connect and await a ConnectResponse (client side).
    InitiatedConnect,
    /// We received a Connect but have not responded (server side, pre-approval).
    ReceivedInitiation,
    /// We received a Connect and await the application's approval (server side).
    RespondedAwaitingApproval,
    /// We sent a ConnectResponse and await ConnectionEstablished (server side).
    RespondedConnect,
    /// Fully connected.
    Connected,
    /// Disconnect requested, not yet finished.
    Disconnecting,
    /// Disconnected; the connection is spent.
    Disconnected,
}

/// Timeouts and identifiers shared by every connection of a peer.
#[derive(Debug, Clone)]
pub struct Config {
    /// The application identifier both ends must agree on (`"barotrauma"`).
    pub app_identifier: String,
    /// Maximum transmission unit in bytes for coalescing packets.
    pub mtu: usize,
    /// Seconds between pings on a connected link.
    pub ping_interval: f64,
    /// Seconds without traffic before a connection times out.
    pub connection_timeout: f64,
    /// Seconds between handshake resends.
    pub resend_handshake_interval: f64,
    /// How many handshake attempts before giving up.
    pub max_handshake_attempts: u32,
    /// Whether an incoming Connect needs application approval before a ConnectResponse (server).
    pub require_approval: bool,
}

impl Config {
    /// The client defaults (`NetPeerConfiguration("barotrauma")`, lenient handshake as Barotrauma
    /// uses on local networks).
    #[must_use]
    pub fn client() -> Self {
        Self {
            app_identifier: "barotrauma".to_owned(),
            mtu: 1408,
            ping_interval: 4.0,
            connection_timeout: 60.0,
            resend_handshake_interval: 5.0,
            max_handshake_attempts: 20,
            require_approval: false,
        }
    }

    /// The server defaults: like [`Config::client`], but incoming connections need approval so the
    /// server can run its ban / full / auth checks first.
    #[must_use]
    pub fn server() -> Self {
        Self {
            require_approval: true,
            ..Self::client()
        }
    }
}

/// A status change to report to the application.
#[derive(Debug, Clone)]
pub struct StatusChange {
    /// The new status.
    pub status: Status,
    /// A human-readable reason.
    pub reason: String,
}

/// One Lidgren connection and its state machine.
#[derive(Debug)]
pub struct Connection {
    /// The remote peer's address.
    pub remote_addr: SocketAddr,
    status: Status,
    is_initiator: bool,
    unique_identifier: i64,
    remote_unique_identifier: i64,
    app_identifier: String,
    connection_timeout: f64,

    connect_requested: bool,
    disconnect_requested: bool,
    disconnect_send_bye: bool,
    disconnect_message: String,
    last_handshake_send_time: f64,
    handshake_attempts: u32,

    timeout_deadline: f64,
    sent_ping_time: f64,
    sent_ping_number: u8,
    average_rtt: f64,
    remote_time_offset: f64,

    reliable_sender: Option<ReliableSender>,
    unreliable_sender: Option<UnreliableSender>,
    reliable_receiver: Option<ReliableOrderedReceiver>,
    unreliable_receiver: Option<UnreliableReceiver>,

    queued_outgoing_acks: VecDeque<(u8, u16)>,
    queued_incoming_acks: VecDeque<(u8, u16)>,

    /// Messages to put on the wire this update (drained by the peer).
    pub wire_out: Vec<RawMessage>,
    /// Status changes to report (drained by the peer).
    pub status_events: Vec<StatusChange>,
    /// Application payloads released in order: `(bit length, bytes)` (drained by the peer).
    pub released: Vec<(u32, Vec<u8>)>,
    /// What the channels let through and is not put together yet.
    pieces: Vec<Released>,
    splitter: Splitter,
    joiner: Joiner,
    mtu: usize,
    /// Set when an incoming Connect awaits [`Connection::approve`] / [`Connection::deny`].
    pub approval_pending: bool,
}

impl Connection {
    fn new(remote_addr: SocketAddr, unique_identifier: i64, is_initiator: bool) -> Self {
        Self {
            remote_addr,
            status: Status::None,
            is_initiator,
            unique_identifier,
            remote_unique_identifier: 0,
            app_identifier: "barotrauma".to_owned(),
            connection_timeout: 60.0,
            connect_requested: false,
            disconnect_requested: false,
            disconnect_send_bye: false,
            disconnect_message: String::new(),
            last_handshake_send_time: 0.0,
            handshake_attempts: 0,
            timeout_deadline: f64::MAX,
            sent_ping_time: 0.0,
            sent_ping_number: 0,
            average_rtt: -1.0,
            remote_time_offset: 0.0,
            reliable_sender: None,
            unreliable_sender: None,
            reliable_receiver: None,
            unreliable_receiver: None,
            queued_outgoing_acks: VecDeque::new(),
            queued_incoming_acks: VecDeque::new(),
            wire_out: Vec::new(),
            status_events: Vec::new(),
            released: Vec::new(),
            pieces: Vec::new(),
            splitter: Splitter::default(),
            joiner: Joiner::default(),
            mtu: Config::client().mtu,
            approval_pending: false,
        }
    }

    /// A client connection that will send a Connect on its next update.
    #[must_use]
    pub fn initiating(remote_addr: SocketAddr, unique_identifier: i64) -> Self {
        let mut c = Self::new(remote_addr, unique_identifier, true);
        c.connect_requested = true;
        c
    }

    /// A server connection created on receipt of a Connect (status `ReceivedInitiation`).
    #[must_use]
    pub fn received_initiation(remote_addr: SocketAddr, unique_identifier: i64) -> Self {
        let mut c = Self::new(remote_addr, unique_identifier, false);
        c.status = Status::ReceivedInitiation;
        c
    }

    /// The current status.
    #[must_use]
    pub fn status(&self) -> Status {
        self.status
    }

    /// Whether the connection is fully established.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.status == Status::Connected
    }

    /// Whether the connection is spent and should be removed.
    #[must_use]
    pub fn is_disconnected(&self) -> bool {
        self.status == Status::Disconnected
    }

    /// Whether this side initiated the connection (a client).
    #[must_use]
    pub fn is_initiator(&self) -> bool {
        self.is_initiator
    }

    /// The remote peer's unique identifier, learned during the handshake.
    #[must_use]
    pub fn remote_unique_identifier(&self) -> i64 {
        self.remote_unique_identifier
    }

    /// The remote peer's clock offset from ours, in seconds (`local + offset = remote`).
    #[must_use]
    pub fn remote_time_offset(&self) -> f64 {
        self.remote_time_offset
    }

    /// The round-trip time estimate in seconds (negative until the first pong).
    #[must_use]
    pub fn average_rtt(&self) -> f64 {
        self.average_rtt
    }

    fn resend_delay(&self) -> f64 {
        let avg = if self.average_rtt <= 0.0 {
            0.1
        } else {
            self.average_rtt
        };
        0.025 + avg * 2.1
    }

    fn set_status(&mut self, status: Status, reason: &str, now: f64) {
        self.status = status;
        if status == Status::Connected {
            self.timeout_deadline = now + self.connection_timeout;
        }
        self.status_events.push(StatusChange {
            status,
            reason: reason.to_owned(),
        });
    }

    // --- application-facing send ---

    /// Enqueues an application payload for reliable-ordered delivery.
    pub fn send_reliable(&mut self, payload: Vec<u8>) {
        let delay = self.resend_delay();
        let sender = self.reliable_sender.get_or_insert_with(|| {
            ReliableSender::new(MessageType::user_reliable_ordered(0), delay)
        });
        match self.splitter.split(&payload, self.mtu) {
            Some(pieces) => {
                for piece in pieces {
                    sender.enqueue(Outgoing {
                        bits: (piece.bytes.len() * 8) as u32,
                        payload: piece.bytes,
                        fragment: Some(piece.header),
                    });
                }
            }
            None => sender.enqueue(Outgoing {
                bits: (payload.len() * 8) as u32,
                payload,
                fragment: None,
            }),
        }
    }

    /// Enqueues an application payload for unreliable delivery.
    pub fn send_unreliable(&mut self, payload: Vec<u8>) {
        let bits = (payload.len() * 8) as u32;
        let sender = self
            .unreliable_sender
            .get_or_insert_with(|| UnreliableSender::new(MessageType::USER_UNRELIABLE));
        sender.enqueue(Outgoing {
            bits,
            payload,
            fragment: None,
        });
    }

    /// Requests a graceful disconnect, sending a bye message with `reason`.
    pub fn disconnect(&mut self, reason: &str, now: f64) {
        if self.status == Status::None || self.status == Status::Disconnected {
            return;
        }
        self.disconnect_message = reason.to_owned();
        self.set_status(Status::Disconnecting, reason, now);
        self.handshake_attempts = 0;
        self.disconnect_requested = true;
        self.disconnect_send_bye = true;
    }

    // --- server approval ---

    /// Approves a pending incoming connection (server), sending a ConnectResponse.
    pub fn approve(&mut self, now: f64) {
        if self.status != Status::RespondedAwaitingApproval {
            return;
        }
        self.approval_pending = false;
        self.handshake_attempts = 0;
        self.send_connect_response(now);
    }

    /// Denies a pending incoming connection (server), sending a disconnect with `reason`.
    pub fn deny(&mut self, reason: &str) {
        self.send_disconnect(reason);
        self.approval_pending = false;
        self.status = Status::Disconnected;
    }

    // --- heartbeats ---

    /// Advances the connection by one update at time `now` (seconds).
    pub fn update(&mut self, now: f64, cfg: &Config) {
        self.app_identifier.clone_from(&cfg.app_identifier);
        self.connection_timeout = cfg.connection_timeout;
        self.mtu = cfg.mtu;
        match self.status {
            Status::Connected | Status::Disconnecting => self.connected_heartbeat(now, cfg),
            _ => self.unconnected_heartbeat(now, cfg),
        }
    }

    fn unconnected_heartbeat(&mut self, now: f64, cfg: &Config) {
        if self.disconnect_requested {
            self.execute_disconnect(&self.disconnect_message.clone(), true, now);
            return;
        }

        if self.connect_requested {
            match self.status {
                Status::Connected | Status::RespondedConnect => {
                    self.execute_disconnect("Reconnecting", true, now);
                }
                Status::InitiatedConnect => self.send_connect(now, cfg),
                Status::Disconnecting => {}
                _ => self.send_connect(now, cfg),
            }
            return;
        }

        if now - self.last_handshake_send_time > cfg.resend_handshake_interval {
            if self.handshake_attempts >= cfg.max_handshake_attempts {
                self.execute_disconnect(NO_RESPONSE_MESSAGE, true, now);
                return;
            }
            match self.status {
                Status::InitiatedConnect => self.send_connect(now, cfg),
                Status::RespondedConnect => self.send_connect_response(now),
                Status::RespondedAwaitingApproval => {
                    self.last_handshake_send_time = now; // postpone
                }
                _ => {}
            }
        }
    }

    fn connected_heartbeat(&mut self, now: f64, cfg: &Config) {
        if now > self.timeout_deadline {
            self.execute_disconnect("Connection timed out", true, now);
            return;
        }

        if self.status == Status::Connected && now > self.sent_ping_time + cfg.ping_interval {
            self.send_ping(now);
        }

        if self.disconnect_requested {
            let msg = self.disconnect_message.clone();
            let bye = self.disconnect_send_bye;
            self.execute_disconnect(&msg, bye, now);
            return;
        }

        // Send outgoing acks.
        self.flush_outgoing_acks(cfg);

        // Parse incoming acks (may queue fast-resends).
        while let Some((tp, seq)) = self.queued_incoming_acks.pop_front() {
            self.route_ack(now, tp, i32::from(seq));
        }

        // Send queued channel messages (reliable first).
        let delay = self.resend_delay();
        if let Some(s) = &mut self.reliable_sender {
            s.set_resend_delay(delay);
            let mut out = std::mem::take(&mut self.wire_out);
            s.send_queued(now, &mut out);
            s.take_fast_resends(&mut out);
            self.wire_out = out;
        }
        if let Some(s) = &mut self.unreliable_sender {
            let mut out = std::mem::take(&mut self.wire_out);
            s.send_queued(&mut out);
            self.wire_out = out;
        }
    }

    fn flush_outgoing_acks(&mut self, cfg: &Config) {
        if self.queued_outgoing_acks.is_empty() {
            return;
        }
        let per_msg = ((cfg.mtu.saturating_sub(5)) / 3).max(1);
        while !self.queued_outgoing_acks.is_empty() {
            let n = per_msg.min(self.queued_outgoing_acks.len());
            let mut payload = Vec::with_capacity(n * 3);
            for _ in 0..n {
                let Some((tp, seq)) = self.queued_outgoing_acks.pop_front() else {
                    break;
                };
                payload.push(tp);
                payload.push(seq as u8);
                payload.push((seq >> 8) as u8);
            }
            self.wire_out
                .push(RawMessage::control(MessageType::ACKNOWLEDGE, 0, payload));
        }
    }

    fn route_ack(&mut self, now: f64, tp: u8, seq: i32) {
        if MessageType(tp) == MessageType::USER_UNRELIABLE
            && let Some(s) = &mut self.unreliable_sender
        {
            s.receive_acknowledge(seq);
        } else if (67..=98).contains(&tp)
            && let Some(s) = &mut self.reliable_sender
        {
            s.receive_acknowledge(now, seq);
        }
    }

    // --- incoming dispatch ---

    /// Dispatches one received Lidgren message.
    pub fn handle_received(&mut self, msg: RawMessage, now: f64, cfg: &Config) {
        self.app_identifier.clone_from(&cfg.app_identifier);
        self.connection_timeout = cfg.connection_timeout;
        let tp = msg.message_type;
        if self.status == Status::Connected || self.status == Status::Disconnecting {
            if tp.is_library() {
                self.received_library_message(tp, &msg.payload, now);
            } else {
                self.received_user_message(msg);
            }
        } else {
            self.received_handshake(msg, now, cfg);
        }
    }

    fn received_user_message(&mut self, msg: RawMessage) {
        let tp = msg.message_type.0;
        if tp == MessageType::USER_UNRELIABLE.0 {
            self.unreliable_receiver
                .get_or_insert_with(UnreliableReceiver::default)
                .receive(msg, &mut self.queued_outgoing_acks, &mut self.pieces);
        } else if (67..=98).contains(&tp) {
            self.reliable_receiver
                .get_or_insert_with(ReliableOrderedReceiver::new)
                .receive(msg, &mut self.queued_outgoing_acks, &mut self.pieces);
        }
        // Other channels are unused by the protocol; ignore.
        for piece in self.pieces.drain(..) {
            self.released.extend(match &piece.fragment {
                Some(header) => self.joiner.take(header, &piece.payload),
                None => Some((piece.bits, piece.payload)),
            });
        }
    }

    fn received_library_message(&mut self, tp: MessageType, payload: &[u8], now: f64) {
        match tp {
            MessageType::DISCONNECT => {
                let mut r = BitReader::new(payload);
                let reason = r.read_string().unwrap_or_default();
                self.disconnect_requested = true;
                self.disconnect_message = reason;
                self.disconnect_send_bye = false;
            }
            MessageType::ACKNOWLEDGE => {
                let mut i = 0;
                while i + 3 <= payload.len() {
                    let acktp = payload[i];
                    let seq = u16::from(payload[i + 1]) | (u16::from(payload[i + 2]) << 8);
                    self.queued_incoming_acks.push_back((acktp, seq));
                    i += 3;
                }
            }
            MessageType::PING => {
                if let Some(&ping_nr) = payload.first() {
                    self.send_pong(ping_nr, now);
                }
            }
            MessageType::PONG => {
                let mut r = BitReader::new(payload);
                if let (Ok(pong_nr), Ok(remote_send)) = (r.read_byte(), r.read_f32()) {
                    self.received_pong(now, pong_nr, remote_send);
                }
            }
            MessageType::EXPAND_MTU_REQUEST => {
                // We never shrink below the default MTU; acknowledge the probe so a vanilla peer
                // (which expands MTU by default) finishes its expansion.
                self.send_mtu_success(payload.len() as i32);
            }
            MessageType::CONNECT_RESPONSE => {
                // Our ConnectionEstablished was lost; resend it.
                if self.status == Status::Connected {
                    self.send_connection_established(now);
                }
            }
            _ => {}
        }
    }

    fn received_handshake(&mut self, msg: RawMessage, now: f64, cfg: &Config) {
        match msg.message_type {
            MessageType::CONNECT => match self.status {
                Status::ReceivedInitiation => {
                    if self.validate_handshake_data(&msg.payload, cfg, now) {
                        if cfg.require_approval {
                            self.approval_pending = true;
                            self.set_status(
                                Status::RespondedAwaitingApproval,
                                "Awaiting approval",
                                now,
                            );
                        } else {
                            self.send_connect_response(now);
                        }
                    }
                }
                Status::RespondedConnect => {
                    // Our ConnectResponse was lost; resend it.
                    self.send_connect_response(now);
                }
                _ => {}
            },
            MessageType::CONNECT_RESPONSE => self.handle_connect_response(&msg.payload, now, cfg),
            MessageType::CONNECTION_ESTABLISHED => {
                if self.status == Status::RespondedConnect {
                    let mut r = BitReader::new(&msg.payload);
                    if let Ok(remote_time) = r.read_f32() {
                        self.initialize_remote_time_offset(remote_time, now);
                    }
                    self.send_connection_established_accept(now);
                }
            }
            MessageType::DISCONNECT => {
                let mut r = BitReader::new(&msg.payload);
                let reason = r.read_string().unwrap_or_else(|_| "Ouch".to_owned());
                self.execute_disconnect(&reason, false, now);
            }
            _ => {}
        }
    }

    fn handle_connect_response(&mut self, payload: &[u8], now: f64, cfg: &Config) {
        match self.status {
            Status::InitiatedConnect => {
                if self.validate_handshake_data(payload, cfg, now) {
                    self.send_connection_established(now);
                }
            }
            Status::Connected => {
                // Our ConnectionEstablished was lost; resend.
                self.send_connection_established(now);
            }
            _ => {}
        }
    }

    fn validate_handshake_data(&mut self, payload: &[u8], cfg: &Config, now: f64) -> bool {
        let mut r = BitReader::new(payload);
        let remote_app = r.read_string();
        let remote_uid = r.read_i64();
        let remote_time = r.read_f32();
        match (remote_app, remote_uid, remote_time) {
            (Ok(app), Ok(uid), Ok(time)) => {
                self.initialize_remote_time_offset(time, now);
                if app != cfg.app_identifier {
                    self.execute_disconnect("Wrong application identifier!", true, now);
                    return false;
                }
                self.remote_unique_identifier = uid;
                true
            }
            _ => {
                self.execute_disconnect("Handshake data validation failed", true, now);
                false
            }
        }
    }

    // --- library message senders ---

    fn send_connect(&mut self, now: f64, cfg: &Config) {
        let mut w = BitWriter::new();
        w.write_string(&cfg.app_identifier);
        w.write_i64(self.unique_identifier);
        w.write_f32(now as f32);
        self.wire_out
            .push(RawMessage::control(MessageType::CONNECT, 0, w.finish()));
        self.connect_requested = false;
        self.last_handshake_send_time = now;
        self.handshake_attempts += 1;
        self.set_status(Status::InitiatedConnect, "Locally requested connect", now);
    }

    fn send_connect_response(&mut self, now: f64) {
        let mut w = BitWriter::new();
        w.write_string(&self.app_identifier);
        w.write_i64(self.unique_identifier);
        w.write_f32(now as f32);
        self.wire_out.push(RawMessage::control(
            MessageType::CONNECT_RESPONSE,
            0,
            w.finish(),
        ));
        self.last_handshake_send_time = now;
        self.handshake_attempts += 1;
        self.set_status(Status::RespondedConnect, "Remotely requested connect", now);
    }

    fn send_disconnect(&mut self, reason: &str) {
        let mut w = BitWriter::new();
        w.write_string(reason);
        self.wire_out
            .push(RawMessage::control(MessageType::DISCONNECT, 0, w.finish()));
    }

    /// Client side: accept the ConnectResponse and tell the server we are established.
    fn send_connection_established(&mut self, now: f64) {
        let mut w = BitWriter::new();
        w.write_f32(now as f32);
        self.wire_out.push(RawMessage::control(
            MessageType::CONNECTION_ESTABLISHED,
            0,
            w.finish(),
        ));
        self.handshake_attempts = 0;
        self.initialize_ping(now);
        if self.status != Status::Connected {
            self.set_status(Status::Connected, "Connected", now);
        }
    }

    /// Server side: the client is established; mark ourselves connected.
    fn send_connection_established_accept(&mut self, now: f64) {
        self.initialize_ping(now);
        self.set_status(Status::Connected, "Connected", now);
    }

    fn send_ping(&mut self, now: f64) {
        self.sent_ping_number = self.sent_ping_number.wrapping_add(1);
        self.sent_ping_time = now;
        self.wire_out.push(RawMessage::control(
            MessageType::PING,
            0,
            vec![self.sent_ping_number],
        ));
    }

    fn send_pong(&mut self, ping_number: u8, now: f64) {
        let mut w = BitWriter::new();
        w.write_byte(ping_number);
        w.write_f32(now as f32);
        self.wire_out
            .push(RawMessage::control(MessageType::PONG, 0, w.finish()));
    }

    fn send_mtu_success(&mut self, size: i32) {
        let mut w = BitWriter::new();
        w.write_i32(size);
        self.wire_out.push(RawMessage::control(
            MessageType::EXPAND_MTU_SUCCESS,
            0,
            w.finish(),
        ));
    }

    // --- ping / time ---

    fn initialize_ping(&mut self, now: f64) {
        // Initially allow a little more time, as Lidgren does.
        self.timeout_deadline = now + self.connection_timeout * 2.0;
        self.send_ping(now);
    }

    fn initialize_remote_time_offset(&mut self, remote_send_time: f32, now: f64) {
        self.remote_time_offset = (f64::from(remote_send_time) + self.average_rtt / 2.0) - now;
    }

    fn received_pong(&mut self, now: f64, pong_number: u8, remote_send_time: f32) {
        if pong_number != self.sent_ping_number {
            return;
        }
        self.timeout_deadline = now + self.connection_timeout;
        let rtt = (now - self.sent_ping_time).max(0.0);
        let diff = (f64::from(remote_send_time) + rtt / 2.0) - now;
        if self.average_rtt < 0.0 {
            self.remote_time_offset = diff;
            self.average_rtt = rtt;
        } else {
            self.average_rtt = self.average_rtt * 0.7 + rtt * 0.3;
            self.remote_time_offset =
                (self.remote_time_offset * f64::from(self.sent_ping_number.wrapping_sub(1)) + diff)
                    / f64::from(self.sent_ping_number.max(1));
        }
    }

    // --- disconnect ---

    fn execute_disconnect(&mut self, reason: &str, send_bye: bool, now: f64) {
        if let Some(s) = &mut self.reliable_sender {
            s.reset();
        }
        if let Some(s) = &mut self.unreliable_sender {
            s.reset();
        }
        if send_bye {
            self.send_disconnect(reason);
        }
        if self.status == Status::ReceivedInitiation {
            self.status = Status::Disconnected;
        } else {
            self.set_status(Status::Disconnected, reason, now);
        }
        self.disconnect_requested = false;
        self.connect_requested = false;
        self.handshake_attempts = 0;
    }

    /// The last disconnect message as the raw Lidgren string the peer sent (decoded by the
    /// Barotrauma peer layer into a [`PeerDisconnect`]).
    #[must_use]
    pub fn disconnect_message(&self) -> &str {
        &self.disconnect_message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(p: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], p))
    }

    #[test]
    fn a_client_first_update_sends_connect() {
        let cfg = Config::client();
        let mut c = Connection::initiating(addr(2000), 0x1122_3344_5566_7788);
        c.update(10.0, &cfg);
        assert_eq!(c.status(), Status::InitiatedConnect);
        assert_eq!(c.wire_out.len(), 1);
        assert_eq!(c.wire_out[0].message_type, MessageType::CONNECT);
    }
}
