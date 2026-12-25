// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The connections of a player who hosts over Steam's relay.
//!
//! Rules: `docs/specs/net-steam.md` §7. Who somebody is and whether they may join is decided above;
//! here are the connections, their time-outs and the framing.

use std::collections::HashMap;

use abyssal_steam::{Relay, RelayEvent, Steam, SteamId};

use super::flood::{Flood, Limit};
use super::{Gatherer, Packet, Read, Side, Writer, read, reason_of};
use crate::headers::{ConnectionInitialization, DeliveryMethod, DisconnectReason};
use crate::structs::PeerDisconnect;

/// Seconds somebody may be silent.
const SILENCE: f64 = 60.0;
/// Seconds somebody has who was told to go.
const TIME_TO_GO: f64 = 3.0;

/// Something the server has to react to.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// Somebody is there.
    Arrived(SteamId),
    /// A step of the handshake.
    Step(SteamId, ConnectionInitialization, Vec<u8>),
    /// A message of the game.
    Message(SteamId, Vec<u8>),
    /// They are gone.
    Left(SteamId, PeerDisconnect),
    /// They send what cannot be read.
    Broken(SteamId),
    /// They send too much; `true` if not for the first time.
    Flooding(SteamId, bool),
}

#[derive(Debug)]
struct Player {
    writer: Writer,
    gatherer: Gatherer,
    /// They have said that they are there.
    known: bool,
    heard: f64,
    /// They were told to go, and until when they may do it themselves.
    goes: Option<f64>,
}

/// The connections of a host.
#[derive(Debug)]
pub struct RelayServer {
    relay: Relay,
    players: HashMap<SteamId, Player>,
    flood: Flood,
    /// How much each may send.
    pub limit: Limit,
}

impl RelayServer {
    /// Lets others connect.
    #[must_use]
    pub fn new(steam: &Steam) -> Self {
        Self {
            relay: steam.listen(),
            players: HashMap::new(),
            flood: Flood::default(),
            limit: Limit::default(),
        }
    }

    fn put(&self, to: SteamId, packet: Packet) {
        self.relay.send(to, packet.bytes, packet.reliable);
    }

    /// Asks for a step.
    pub fn send_step(&self, to: SteamId, step: ConnectionInitialization, body: &[u8]) {
        if let Some(player) = self.players.get(&to) {
            self.put(to, player.writer.step(step, body));
        }
    }

    /// Sends a message of the game.
    pub fn send(&mut self, to: SteamId, payload: &[u8], how: DeliveryMethod, compress: bool) {
        let Some(player) = self.players.get_mut(&to) else {
            return;
        };
        for packet in player.writer.message(payload, how, compress) {
            self.put(to, packet);
        }
    }

    /// Tells somebody to go. Nothing they send is read any more.
    pub fn dismiss(&mut self, player: SteamId, why: &PeerDisconnect, now: f64) {
        let Some(known) = self.players.get_mut(&player) else {
            return;
        };
        if known.goes.is_none() {
            known.goes = Some(now + TIME_TO_GO);
            let packet = known.writer.goodbye(why);
            self.put(player, packet);
        }
    }

    /// Reads what has come.
    pub fn update(&mut self, now: f64) -> Vec<Incoming> {
        let mut out = Vec::new();
        loop {
            match self.relay.poll() {
                Ok(None) => break,
                Ok(Some(RelayEvent::Opened(id))) => {
                    let player = Player {
                        writer: Writer::new(Side::Server),
                        gatherer: Gatherer::default(),
                        known: false,
                        heard: now,
                        goes: None,
                    };
                    self.players.insert(id, player);
                }
                Ok(Some(RelayEvent::Closed(id, reason))) => {
                    self.forget(id, reason_of(reason), &mut out);
                }
                Ok(Some(RelayEvent::Message(id, bytes))) => {
                    self.take(id, &bytes, now, &mut out);
                }
                Err(e) => {
                    if !self.players.is_empty() {
                        tracing::warn!("the connections over Steam are gone: {e}");
                    }
                    let why = PeerDisconnect::with_reason(DisconnectReason::SteamP2PError);
                    let all: Vec<_> = self.players.keys().copied().collect();
                    for id in all {
                        self.forget(id, why.clone(), &mut out);
                    }
                    break;
                }
            }
        }
        for (id, worse) in self.flood.judge(&self.limit, now) {
            if self.players.get(&id).is_some_and(|p| p.goes.is_none()) {
                out.push(Incoming::Flooding(id, worse));
            }
        }
        let overdue = |p: &Player| p.goes.is_some_and(|until| now > until);
        let silent = |p: &Player| p.goes.is_none() && now - p.heard > SILENCE;
        let ids = |test: &dyn Fn(&Player) -> bool| -> Vec<SteamId> {
            { self.players.iter() }
                .filter(|(_, p)| test(p))
                .map(|(id, _)| *id)
                .collect()
        };
        let (overdue, silent) = (ids(&overdue), ids(&silent));
        for id in silent {
            let why = PeerDisconnect::with_reason(DisconnectReason::Timeout);
            self.dismiss(id, &why, now);
            out.push(Incoming::Left(id, why));
        }
        for id in overdue {
            self.players.remove(&id);
            self.relay.close(id);
        }
        out
    }

    /// Somebody's connection has ended. Those above know already of whoever was told to go.
    fn forget(&mut self, id: SteamId, why: PeerDisconnect, out: &mut Vec<Incoming>) {
        self.flood.forget(id);
        let player = self.players.remove(&id);
        if player.is_some_and(|p| p.known && p.goes.is_none()) {
            out.push(Incoming::Left(id, why));
        }
    }

    fn take(&mut self, id: SteamId, bytes: &[u8], now: f64, out: &mut Vec<Incoming>) {
        self.flood.count(id);
        let Some(player) = self.players.get_mut(&id).filter(|p| p.goes.is_none()) else {
            return;
        };
        player.heard = now;
        let read = match read(Side::Server, bytes, &mut player.gatherer) {
            Ok(read) => read,
            Err(e) => {
                tracing::debug!("a broken message of a player: {e}");
                out.push(Incoming::Broken(id));
                return;
            }
        };
        match read {
            Read::Step(ConnectionInitialization::ConnectionStarted, _) => {
                if !player.known {
                    player.known = true;
                    out.push(Incoming::Arrived(id));
                }
            }
            _ if !player.known => {}
            Read::Step(step, body) => out.push(Incoming::Step(id, step, body)),
            Read::Message(payload) => out.push(Incoming::Message(id, payload)),
            Read::Goodbye(why) => {
                self.dismiss(id, &why, now);
                out.push(Incoming::Left(id, why));
            }
            Read::Nothing => {}
        }
    }
}
