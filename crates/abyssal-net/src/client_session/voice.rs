// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat of a [`ClientSession`]: the player's own packets on their way out, and those of the
//! others on their way in.
//!
//! Rules: `docs/specs/net-voice.md` §4.1, §6.1.

use std::collections::BTreeMap;

use super::{ClientSession, Phase, SessionEvent};
use crate::bitstream::BitReader;
use crate::error::NetResult;
use crate::headers::DeliveryMethod;
use crate::transport::Datagram;
use crate::voice::{Heard, SpokenVoice, VoiceSender, client_message};

/// The voices of a session.
#[derive(Debug, Default)]
pub(super) struct Voices {
    mine: VoiceSender,
    /// By session id, with the name: somebody else may get the number.
    others: BTreeMap<u8, (String, Heard)>,
}

impl<S: Datagram> ClientSession<S> {
    /// Whether the players of this server can talk to each other.
    #[must_use]
    pub fn voice_allowed(&self) -> bool {
        self.lobby.voice_chat && !matches!(self.phase, Phase::Joining | Phase::Closed)
    }

    /// Adds the next 20 ms of the player's voice: an Opus packet, or nothing for silence.
    pub fn speak(&mut self, packet: &[u8], local_only: bool) {
        self.voices.mine.push(packet, local_only);
    }

    pub(super) fn send_voice(&mut self, now: f64) {
        if self.voice_allowed()
            && let Some(window) = self.voices.mine.due(now)
        {
            let message = client_message(self.lobby.my_session_id, window);
            self.peer.send(&message, DeliveryMethod::Unreliable, false);
        }
    }

    /// Reads what somebody says. `r` is behind the header.
    pub(super) fn read_voice(&mut self, r: &mut BitReader, now: f64) -> NetResult<()> {
        let voice = SpokenVoice::read(r)?;
        let clients = &self.lobby.clients;
        let Some(speaker) = clients.iter().find(|c| c.session_id == voice.speaker) else {
            return Ok(());
        };
        if speaker.muted || voice.speaker == self.lobby.my_session_id {
            return Ok(());
        }
        let known = self.voices.others.entry(voice.speaker).or_default();
        if known.0 != speaker.name {
            *known = (speaker.name.clone(), Heard::default());
        }
        if known.1.take(voice.window.clone(), now) {
            self.events.push_back(SessionEvent::Voice(voice));
        }
        Ok(())
    }
}
