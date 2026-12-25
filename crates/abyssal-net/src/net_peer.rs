// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Lidgren peer: owns the datagram socket, routes incoming packets to [`Connection`]s, runs
//! their heartbeats, flushes the packets they want to send, and surfaces [`NetEvent`]s. Plays the
//! role of Lidgren's `NetPeer` / `NetClient` / `NetServer` without their threading — the caller
//! drives it by calling [`NetPeer::update`] with a monotonic `now`.
//!
//! Rules: `docs/specs/net-lidgren.md`. The peer is generic over [`Datagram`] so it runs over a
//! real UDP socket or an in-memory [`crate::transport::Loopback`] in tests.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::connection::{Config, Connection, Status};
use crate::lidgren::{MessageType, RawMessage, read_packet};
use crate::transport::Datagram;

/// Something the application should react to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetEvent {
    /// A connection became fully established.
    Connected {
        /// The remote address.
        addr: SocketAddr,
    },
    /// A connection ended.
    Disconnected {
        /// The remote address.
        addr: SocketAddr,
        /// The raw Lidgren disconnect string (decoded by the peer layer).
        reason: String,
    },
    /// A server connection awaits approval; call [`NetPeer::approve`] or [`NetPeer::deny`].
    Approval {
        /// The remote address.
        addr: SocketAddr,
    },
    /// An application payload arrived in order.
    Data {
        /// The remote address.
        addr: SocketAddr,
        /// The payload's bit length.
        bits: u32,
        /// The payload bytes.
        payload: Vec<u8>,
    },
}

/// A Lidgren peer driven by the caller's update loop.
#[derive(Debug)]
pub struct NetPeer<S: Datagram> {
    socket: S,
    cfg: Config,
    unique_identifier: i64,
    accept_incoming: bool,
    connections: Vec<Connection>,
    events: VecDeque<NetEvent>,
    recv_buf: Vec<u8>,
}

impl<S: Datagram> NetPeer<S> {
    fn new(socket: S, cfg: Config, accept_incoming: bool) -> Self {
        Self {
            socket,
            cfg,
            unique_identifier: random_identifier(),
            accept_incoming,
            connections: Vec::new(),
            events: VecDeque::new(),
            recv_buf: vec![0u8; 65536],
        }
    }

    /// A client peer: connects out, does not accept incoming connections.
    #[must_use]
    pub fn client(socket: S, cfg: Config) -> Self {
        Self::new(socket, cfg, false)
    }

    /// A server peer: accepts incoming connections.
    #[must_use]
    pub fn server(socket: S, cfg: Config) -> Self {
        Self::new(socket, cfg, true)
    }

    /// This peer's local socket address.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Starts connecting to `addr` (client). The connection progresses on [`NetPeer::update`].
    pub fn connect(&mut self, addr: SocketAddr) {
        if self.connections.iter().any(|c| c.remote_addr == addr) {
            return;
        }
        self.connections
            .push(Connection::initiating(addr, self.unique_identifier));
    }

    /// Returns the connection for `addr`, if any.
    #[must_use]
    pub fn connection(&self, addr: SocketAddr) -> Option<&Connection> {
        self.connections.iter().find(|c| c.remote_addr == addr)
    }

    fn connection_mut(&mut self, addr: SocketAddr) -> Option<&mut Connection> {
        self.connections.iter_mut().find(|c| c.remote_addr == addr)
    }

    /// Enqueues `payload` for reliable-ordered delivery to `addr`.
    pub fn send_reliable(&mut self, addr: SocketAddr, payload: Vec<u8>) {
        if let Some(c) = self.connection_mut(addr) {
            c.send_reliable(payload);
        }
    }

    /// Enqueues `payload` for unreliable delivery to `addr`.
    pub fn send_unreliable(&mut self, addr: SocketAddr, payload: Vec<u8>) {
        if let Some(c) = self.connection_mut(addr) {
            c.send_unreliable(payload);
        }
    }

    /// Approves a pending incoming connection (server).
    pub fn approve(&mut self, addr: SocketAddr, now: f64) {
        if let Some(c) = self.connection_mut(addr) {
            c.approve(now);
        }
    }

    /// Denies a pending incoming connection (server).
    pub fn deny(&mut self, addr: SocketAddr, reason: &str) {
        if let Some(c) = self.connection_mut(addr) {
            c.deny(reason);
        }
    }

    /// Gracefully disconnects `addr`.
    pub fn disconnect(&mut self, addr: SocketAddr, reason: &str, now: f64) {
        if let Some(c) = self.connection_mut(addr) {
            c.disconnect(reason, now);
        }
    }

    /// Takes the next queued event, if any.
    pub fn poll_event(&mut self) -> Option<NetEvent> {
        self.events.pop_front()
    }

    /// Reads waiting packets, runs the connection heartbeats, and sends queued packets.
    pub fn update(&mut self, now: f64) {
        self.receive(now);
        let cfg = self.cfg.clone();
        for c in &mut self.connections {
            c.update(now, &cfg);
        }
        self.collect_and_flush(now);
        self.remove_dead();
    }

    fn receive(&mut self, now: f64) {
        loop {
            let mut buf = std::mem::take(&mut self.recv_buf);
            let result = self.socket.recv_from(&mut buf);
            self.recv_buf = buf;
            match result {
                Ok(Some((n, from))) => {
                    let packet = self.recv_buf[..n].to_vec();
                    self.dispatch_packet(&packet, from, now);
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::debug!("net: recv error: {e}");
                    break;
                }
            }
        }
    }

    fn dispatch_packet(&mut self, packet: &[u8], from: SocketAddr, now: f64) {
        let messages = match read_packet(packet) {
            Ok(m) => m,
            Err(e) => {
                tracing::debug!("net: malformed packet from {from}: {e}");
                return;
            }
        };
        let cfg = self.cfg.clone();
        for msg in messages {
            if self.connection(from).is_none() {
                // No connection yet: a server may open one on a Connect; others are ignored.
                if self.accept_incoming && msg.message_type == MessageType::CONNECT {
                    self.connections.push(Connection::received_initiation(
                        from,
                        self.unique_identifier,
                    ));
                } else {
                    continue;
                }
            }
            if let Some(c) = self.connection_mut(from) {
                c.handle_received(msg, now, &cfg);
            }
        }
    }

    fn collect_and_flush(&mut self, _now: f64) {
        let mtu = self.cfg.mtu;
        // Borrow-split: take events/socket out of the loop over connections.
        let mut out_events = std::mem::take(&mut self.events);
        for c in &mut self.connections {
            let addr = c.remote_addr;
            for change in c.status_events.drain(..) {
                match change.status {
                    Status::Connected => out_events.push_back(NetEvent::Connected { addr }),
                    Status::Disconnected => out_events.push_back(NetEvent::Disconnected {
                        addr,
                        reason: change.reason,
                    }),
                    Status::RespondedAwaitingApproval => {
                        out_events.push_back(NetEvent::Approval { addr });
                    }
                    _ => {}
                }
            }
            for (bits, payload) in c.released.drain(..) {
                out_events.push_back(NetEvent::Data {
                    addr,
                    bits,
                    payload,
                });
            }
            flush_wire(&self.socket, addr, mtu, &mut c.wire_out);
        }
        self.events = out_events;
    }

    fn remove_dead(&mut self) {
        self.connections.retain(|c| !c.is_disconnected());
    }
}

/// Coalesces `wire` messages into datagrams no larger than `mtu` and sends them to `addr`.
fn flush_wire<S: Datagram>(socket: &S, addr: SocketAddr, mtu: usize, wire: &mut Vec<RawMessage>) {
    if wire.is_empty() {
        return;
    }
    let mut packet = Vec::with_capacity(mtu);
    for m in wire.drain(..) {
        let sz = encoded_len(&m);
        if !packet.is_empty() && packet.len() + sz > mtu {
            let _ = socket.send_to(&packet, addr);
            packet.clear();
        }
        m.encode(&mut packet);
        if packet.len() > mtu {
            let _ = socket.send_to(&packet, addr);
            packet.clear();
        }
    }
    if !packet.is_empty() {
        let _ = socket.send_to(&packet, addr);
    }
}

fn encoded_len(m: &RawMessage) -> usize {
    use crate::lidgren::{HEADER_BYTE_SIZE, bytes_to_hold_bits};
    HEADER_BYTE_SIZE
        + m.fragment.map_or(0, |f| f.encoded_len())
        + bytes_to_hold_bits(m.payload_bits).max(m.payload.len())
}

/// A non-cryptographic unique identifier for this peer, like Lidgren's `m_uniqueIdentifier`.
fn random_identifier() -> i64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    // Mix with the address of a stack local for a little extra entropy per process.
    let mix = (&nanos as *const u64 as u64).rotate_left(17);
    (nanos ^ mix ^ 0x9E37_79B9_7F4A_7C15) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Loopback;

    fn addr(p: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], p))
    }

    /// Drives a client and a server over a loopback network until both report Connected (or a
    /// step budget runs out). The server auto-approves. Returns the event lists.
    fn run_handshake() -> (Vec<NetEvent>, Vec<NetEvent>) {
        let net = Loopback::new();
        let server_addr = addr(27015);
        let client_addr = addr(50000);

        let mut server = NetPeer::server(net.endpoint(server_addr), Config::server());
        let mut client = NetPeer::client(net.endpoint(client_addr), Config::client());

        client.connect(server_addr);

        let mut server_events = Vec::new();
        let mut client_events = Vec::new();
        let mut now = 1.0;
        for _ in 0..200 {
            client.update(now);
            server.update(now);
            while let Some(e) = server.poll_event() {
                if let NetEvent::Approval { addr } = e {
                    server.approve(addr, now);
                } else {
                    server_events.push(e);
                }
            }
            while let Some(e) = client.poll_event() {
                client_events.push(e);
            }
            if client_events
                .iter()
                .any(|e| matches!(e, NetEvent::Connected { .. }))
                && server_events
                    .iter()
                    .any(|e| matches!(e, NetEvent::Connected { .. }))
            {
                break;
            }
            now += 0.016;
        }
        (client_events, server_events)
    }

    #[test]
    fn a_client_and_server_complete_the_lidgren_handshake() {
        let (client_events, server_events) = run_handshake();
        assert!(
            client_events
                .iter()
                .any(|e| matches!(e, NetEvent::Connected { .. })),
            "client never connected: {client_events:?}"
        );
        assert!(
            server_events
                .iter()
                .any(|e| matches!(e, NetEvent::Connected { .. })),
            "server never connected: {server_events:?}"
        );
    }
}
