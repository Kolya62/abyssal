// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The connection of a player who joins another player's server over Steam's relay.
//!
//! Rules: `docs/specs/net-steam.md` §4.

use abyssal_steam::{Relay, RelayEvent, Steam, SteamId};

use super::{Gatherer, Packet, Read, Side, Writer, read, reason_of};
use crate::headers::{ConnectionInitialization, DeliveryMethod, DisconnectReason};
use crate::structs::PeerDisconnect;

/// Seconds before the first sign of life.
const FIRST_HEARTBEAT: f64 = 1.0;
/// Seconds after the last message before the next sign of life.
const HEARTBEAT: f64 = 5.0;

/// How long the player waits for a server that says nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Patience {
    /// So many seconds.
    Seconds(f64),
    /// For ever: this machine is busy loading a round and does not look.
    Endless,
}

impl Patience {
    /// Outside rounds (`TimeoutThresholdNotInGame`).
    pub const LOBBY: Self = Self::Seconds(60.0);
    /// During a round (`TimeoutThresholdInGame`).
    pub const ROUND: Self = Self::Seconds(10.0);
}

/// A connection to the player who hosts.
#[derive(Debug)]
pub struct RelayClient {
    relay: Relay,
    host: SteamId,
    writer: Writer,
    gatherer: Gatherer,
    patience: Patience,
    /// Seconds the server may still be silent.
    left: f64,
    now: f64,
    heartbeat: f64,
}

impl RelayClient {
    /// Connects to a player and tells them that somebody is there.
    #[must_use]
    pub fn new(steam: &Steam, host: SteamId) -> Self {
        let client = Self {
            relay: steam.connect(host),
            host,
            writer: Writer::new(Side::Client),
            gatherer: Gatherer::default(),
            patience: Patience::LOBBY,
            left: 60.0,
            now: 0.0,
            heartbeat: FIRST_HEARTBEAT,
        };
        let hello = client
            .writer
            .step(ConnectionInitialization::ConnectionStarted, &[]);
        client.relay.send(host, hello.bytes, hello.reliable);
        client
    }

    /// The player who hosts.
    #[must_use]
    pub fn host(&self) -> SteamId {
        self.host
    }

    /// How long a silent server is waited for from its next message on.
    pub fn set_patience(&mut self, patience: Patience) {
        self.patience = patience;
    }

    fn put(&mut self, packet: Packet) {
        self.heartbeat = self.now + HEARTBEAT;
        self.relay.send(self.host, packet.bytes, packet.reliable);
    }

    /// Answers a step.
    pub fn send_step(&mut self, step: ConnectionInitialization, body: &[u8]) {
        let packet = self.writer.step(step, body);
        self.put(packet);
    }

    /// Sends a message of the game.
    pub fn send(&mut self, payload: &[u8], delivery: DeliveryMethod, compress: bool) {
        for packet in self.writer.message(payload, delivery, compress) {
            self.put(packet);
        }
    }

    /// Tells the server that the player leaves. The connection closes when this is dropped.
    pub fn leave(&mut self, why: &PeerDisconnect) {
        let packet = self.writer.goodbye(why);
        self.put(packet);
    }

    /// What has come; the last of it may be the end.
    pub fn update(&mut self, now: f64) -> Vec<Read> {
        // The first turn has no time before it.
        let passed = if self.now > 0.0 { now - self.now } else { 0.0 };
        if self.now <= 0.0 {
            self.heartbeat = now + FIRST_HEARTBEAT;
        }
        self.now = now;
        let mut out = Vec::new();
        loop {
            let bytes = match self.relay.poll() {
                Ok(None) => break,
                Ok(Some(RelayEvent::Message(from, bytes))) if from == self.host => bytes,
                Ok(Some(RelayEvent::Closed(_, reason))) => {
                    out.push(Read::Goodbye(reason_of(reason)));
                    return out;
                }
                Ok(Some(_)) => continue,
                Err(e) => {
                    tracing::warn!("the connection over Steam is gone: {e}");
                    let why = PeerDisconnect::with_reason(DisconnectReason::SteamP2PError);
                    out.push(Read::Goodbye(why));
                    return out;
                }
            };
            if let Patience::Seconds(seconds) = self.patience {
                self.left = seconds;
            }
            match read(Side::Client, &bytes, &mut self.gatherer) {
                Ok(Read::Nothing) => {}
                Ok(Read::Goodbye(why)) => {
                    self.leave(&why);
                    out.push(Read::Goodbye(why));
                    return out;
                }
                Ok(read) => out.push(read),
                Err(e) => tracing::debug!("a broken message of the server: {e}"),
            }
        }
        if self.patience != Patience::Endless {
            self.left -= passed;
        }
        if self.left < 0.0 {
            let why = PeerDisconnect::with_reason(DisconnectReason::SteamP2PTimeOut);
            self.leave(&why);
            out.push(Read::Goodbye(why));
            return out;
        }
        if now > self.heartbeat {
            let packet = self.writer.heartbeat();
            self.put(packet);
        }
        out
    }
}
