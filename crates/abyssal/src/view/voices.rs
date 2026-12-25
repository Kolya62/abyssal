// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat on the game screen: where the speakers are, and what shows that they speak.
//! Rules: `docs/specs/net-voice.md` §6.2, §7.3, §7.4.

use std::cell::OnceCell;

use abyssal_audio::AudioEngine;
use abyssal_audio::spatial::Listener;
use abyssal_config::Settings;
use abyssal_net::client_list::ClientListEntry;
use abyssal_net::vote::ClientVote;
use abyssal_sim::sim::characters::snapshot_one;
use abyssal_sim::sim::crew::chat::ChatKind;
use abyssal_sim::{EntityId, Simulation};

use super::audio::WorldAudio;
use super::audio::voices::Ears;
use super::crew::{CrewView, Player};
use crate::play::online::link::Link;
use crate::play::online::voice::{Frame, Noise, Place};
use crate::play::online::voice_mix::Body;
use crate::play::sound::SoundSystem;

/// Seconds the bubble over somebody who speaks stays.
const BUBBLE: f32 = 1.25;

/// The parts of the game screen voice chat works with.
pub struct Screen<'a> {
    /// The round.
    pub sim: &'a mut Simulation,
    /// The world's sounds.
    pub audio: &'a mut WorldAudio,
    /// The sound output.
    pub sound: &'a mut SoundSystem,
    /// The crew list, the chat and the bubbles.
    pub crew: &'a mut CrewView,
    /// The settings in effect.
    pub settings: &'a Settings,
    /// The settings are open.
    pub in_settings: bool,
    /// Something but the crew's interface is typed into.
    pub typing: bool,
    /// Where the player hears from.
    pub listener: Listener,
    /// Seconds since the last frame.
    pub dt: f32,
}

/// The round as the voices see it.
struct Round<'a> {
    sim: &'a Simulation,
    audio: &'a mut WorldAudio,
    engine: Option<&'a AudioEngine>,
    controlled: Option<EntityId>,
    listener: Listener,
    clients: &'a [ClientListEntry],
    /// Looked at only when somebody speaks, and then once.
    ears: OnceCell<Ears>,
}

fn character_of(clients: &[ClientListEntry], client: u8) -> Option<EntityId> {
    let entry = clients.iter().find(|c| c.session_id == client)?;
    (entry.character_id != 0).then_some(EntityId(entry.character_id))
}

impl Place for Round<'_> {
    fn listener(&self) -> Listener {
        self.listener
    }

    fn spectating(&self) -> bool {
        self.controlled.is_none()
    }

    fn body(&self, client: u8) -> Option<Body> {
        let id = character_of(self.clients, client)?;
        let c = snapshot_one(self.sim.world(), id).filter(|c| c.alive)?;
        Some(Body {
            position: c.collider.position,
            impediment: self.sim.speech_impediment(id),
            radio: self.sim.voice_radio(id),
        })
    }

    fn lost(&self, client: u8) -> f32 {
        match (character_of(self.clients, client), self.controlled) {
            (Some(speaker), Some(listener)) => self.sim.voice_lost(speaker, listener),
            _ => 0.0,
        }
    }

    fn muffled(&self, client: u8) -> bool {
        let ears = || self.audio.ears(self.sim, self.controlled);
        self.body(client)
            .is_some_and(|b| self.ears.get_or_init(ears).muffled(b.position))
    }

    fn noise(&mut self, client: u8, noise: Option<Noise>) {
        self.audio.radio_noise(client, noise, self.engine);
    }
}

/// One frame of voice chat in a round.
pub fn frame(link: &mut Link, screen: Screen<'_>) {
    let Screen {
        sim,
        audio,
        sound,
        crew,
        settings,
        in_settings,
        typing,
        listener,
        dt,
    } = screen;
    if let Some((character, muted)) = crew.take_mute() {
        let clients = &link.session.lobby().clients;
        let client = clients.iter().find(|c| c.character_id == character.0);
        if let Some(id) = client.map(|c| c.session_id) {
            link.voice.mute(id, muted);
        }
    }
    if let Some((character, on)) = crew.take_accusation() {
        let clients = &link.session.lobby().clients;
        let client = clients.iter().find(|c| c.character_id == character.0);
        link.accused = client.map(|c| c.session_id).filter(|_| on);
        let session_id = link.accused.map_or(0, i32::from);
        link.session.vote(&ClientVote::Traitor { session_id });
    }
    let controlled = sim.controlled();
    let what = Frame {
        audio: &settings.audio,
        controls: &settings.controls,
        typing: typing || crew.has_text_focus(),
        in_settings,
        radio_mode: crew.radio_mode(),
        dt,
        engine: sound.engine(),
    };
    let (now, allowed) = (link.now(), link.session.voice_allowed());
    let lobby = link.session.lobby();
    let mut round = Round {
        sim,
        audio,
        engine: sound.engine(),
        controlled,
        listener,
        clients: &lobby.clients,
        ears: OnceCell::new(),
    };
    let out = link.voice.frame(&what, allowed, now, Some(&mut round));
    sound.set_voice_attenuation(out.others);

    let me = lobby.my_session_id;
    for sign in out.signs.iter().filter(|s| s.speaks) {
        let Some(character) = character_of(&lobby.clients, sign.client) else {
            continue;
        };
        crew.speaks(character);
        let own = sign.client == me;
        let impediment = sim.speech_impediment(character);
        // The player's own words are not told where they went: what the server would do counts.
        let radio = sign.radio && (!own || sim.voice_radio(character).is_some());
        let able = if own {
            impediment < 100.0
        } else {
            impediment <= 100.0
        };
        let alive = sim.character_health(character).is_some_and(|h| !h.dead);
        if able && alive {
            let kind = if radio {
                ChatKind::Radio
            } else {
                ChatKind::Default
            };
            crew.wordless_bubble(sim, character, kind.color(), BUBBLE);
        }
    }
    // The dead accuse nobody.
    let up = controlled
        .and_then(|c| sim.character_health(c))
        .is_some_and(|h| !h.dead);
    let accuses = lobby.traitor_probability > 0.0 && up;
    let accused = link.accused;
    crew.set_traitors(lobby.traitor_probability > 0.0);
    let players = lobby.clients.iter().filter(|c| c.character_id != 0);
    crew.set_players(players.map(|c| Player {
        character: EntityId(c.character_id),
        me: c.session_id == me,
        muted_here: link.voice.is_muted(c.session_id),
        muted_by_server: c.muted,
        accused: (accuses && c.session_id != me).then_some(accused == Some(c.session_id)),
    }));
    if out.no_microphone {
        let key = "VoipCaptureDeviceNotFound";
        let text = crew.game_text(key).unwrap_or_else(|| key.to_owned());
        sim.net_say(None, "", &text, ChatKind::Error);
    }
}

#[cfg(test)]
#[path = "voices_tests.rs"]
mod tests;
