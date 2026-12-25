// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat of a [`ServerSession`]: who may speak, and who hears it.
//!
//! Rules: `docs/specs/net-voice.md` §4.2–§5.1, §7.4.

use abyssal_sim::sim::crew::voice::{Hearing, Listener};
use abyssal_sim::{EntityId, Simulation};

use super::{Phase, ServerSession};
use crate::bitstream::BitReader;
use crate::chat::ChatMessageType;
use crate::error::NetResult;
use crate::headers::DeliveryMethod;
use crate::server_settings::Setting;
use crate::transport::Datagram;
use crate::voice::{SpokenVoice, read_client_message};

impl<S: Datagram> ServerSession<S> {
    /// Reads what client `k` says. `r` is behind the header.
    pub(super) fn read_voice(&mut self, k: usize, r: &mut BitReader) -> NetResult<()> {
        let client = &self.clients[k];
        if client.muted || !self.settings.on(Setting::VoiceChatEnabled) {
            return Ok(());
        }
        let (id, window) = read_client_message(r)?;
        if id == client.id {
            self.voice.take(id, window, self.now);
        }
        Ok(())
    }

    /// Passes on what has been said, and lets the monsters hear it.
    pub(super) fn relay_voice(&mut self, sim: Option<&mut Simulation>) {
        if !self.settings.on(Setting::VoiceChatEnabled) {
            return;
        }
        let round = match &self.phase {
            Phase::Round(running) => Some(&running.round),
            _ => None,
        };
        // Everybody with their living character.
        let people: Vec<(u8, Option<EntityId>)> = self
            .clients
            .iter()
            .map(|c| {
                let alive = || {
                    let character = round?.character(c.id)?;
                    let health = sim.as_deref()?.character_health(character)?;
                    (!health.dead).then_some(character)
                };
                (c.id, alive())
            })
            .collect();
        let of = |id: u8| people.iter().find(|p| p.0 == id).and_then(|p| p.1);
        for (speaker, window) in self.voice.due(self.now) {
            for client in self.clients.iter().filter(|c| c.id != speaker) {
                let hearing = match (round, sim.as_deref()) {
                    (Some(round), Some(sim)) => match (of(speaker), of(client.id)) {
                        // The dead and those who watch are among themselves.
                        (None, None) => Some(Hearing::CLEAR),
                        (None, Some(_)) => None,
                        (Some(s), Some(l)) => {
                            sim.voice_reaches(s, Listener::Character(l), window.local_only)
                        }
                        (Some(s), None) => {
                            let at = round.looks_at(client.id).unwrap_or_default();
                            sim.voice_reaches(s, Listener::Spectator(at), window.local_only)
                        }
                    },
                    _ => Some(Hearing::CLEAR),
                };
                if let Some(hearing) = hearing {
                    let message = SpokenVoice::message(speaker, hearing, window);
                    self.peer.send(
                        client.who.endpoint,
                        &message,
                        DeliveryMethod::Unreliable,
                        false,
                    );
                }
            }
        }
        if let Some(sim) = sim {
            for (id, loudness) in self.voice.loudness(self.now) {
                if let Some(character) = of(id) {
                    sim.set_voice_loudness(character, loudness);
                }
            }
        }
    }

    /// Takes a player's voice away, or gives it back. False if there is no player of that name.
    pub fn set_muted(&mut self, name: &str, muted: bool) -> bool {
        let Some(k) = self.clients.iter().position(|c| c.name == name) else {
            return false;
        };
        if self.clients[k].muted != muted {
            self.clients[k].muted = muted;
            self.list_id = self.list_id.wrapping_add(1);
        }
        let text = if muted {
            "MutedByServer"
        } else {
            "UnmutedByServer"
        };
        self.tell(k, ChatMessageType::ServerMessageBox, text);
        true
    }
}
