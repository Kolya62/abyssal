// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What voice chat needs of the world's sounds: whether a wall muffles a voice, and the noise of
//! weak radios.
//! Rules: `docs/specs/net-voice.md` §6.2; `docs/specs/world-audio.md` §4.5.

use abyssal_audio::{AudioEngine, Category, VoiceId};
use abyssal_content::characters::LimbType;
use abyssal_core::collections::HashMap;
use abyssal_sim::sim::crew::voice::VOICE_RANGE;
use abyssal_sim::{EntityId, Simulation};

use super::muffle::{Hearing, should_muffle};
use super::out::{EngineOut, Output, Play};
use super::{HullGraph, WorldAudio};
use crate::play::online::voice::Noise;

/// The sound of a weak radio.
const STATIC: &str = "radiostatic";

/// The noises playing, by the speaker's session id.
pub type Noises = HashMap<u8, VoiceId>;

/// Hulls and ears of a moment, for several voices at once.
pub struct Ears {
    graph: HullGraph,
    hearing: Option<Hearing>,
}

impl Ears {
    /// Whether the player hears a voice at `position` only dully.
    pub fn muffled(&self, position: [f32; 2]) -> bool {
        should_muffle(
            &self.graph,
            self.hearing.as_ref(),
            position,
            VOICE_RANGE,
            None,
        )
    }
}

impl WorldAudio {
    /// The player's ears now. Not cheap: only for when somebody speaks.
    pub fn ears(&self, sim: &Simulation, controlled: Option<EntityId>) -> Ears {
        let flow = abyssal_sim::sim::water::flow_view(sim.world());
        let (graph, index) = self.graph(sim, &flow);
        let snapshot = |id| abyssal_sim::sim::characters::snapshot_one(sim.world(), id);
        let hearing = controlled.and_then(snapshot).map(|c| Hearing {
            hull: c.hull.and_then(|h| index.get(&h).copied()),
            position: c.collider.position,
            head_in_water: c
                .limbs
                .iter()
                .any(|l| l.limb_type == LimbType::Head && l.in_water),
            low_pass: sim.hearing(c.id),
        });
        Ears { graph, hearing }
    }

    /// Plays the noise in the voice of a speaker, or ends it (`None`).
    pub fn radio_noise(&mut self, speaker: u8, noise: Option<Noise>, engine: Option<&AudioEngine>) {
        let mut out = EngineOut {
            engine,
            voices: &mut self.voices,
        };
        let playing = self.noises.get(&speaker).copied();
        let playing = playing.filter(|id| out.playing(*id));
        let Some(noise) = noise else {
            if let Some(id) = playing {
                out.stop(id);
            }
            self.noises.remove(&speaker);
            return;
        };
        let id = match playing {
            Some(id) => id,
            // It starts with the first noise and then plays on, silent if need be.
            None if noise.gain > 0.0 => {
                let entry = self.sounds.tag(STATIC, &mut self.rng);
                let Some(data) = entry.and_then(|e| self.decoder.get(&e.path)) else {
                    return;
                };
                let started = out.play(Play {
                    category: Category::Voip,
                    looping: true,
                    ..Play::at(data, [0.0; 2], noise.far, 0.0)
                });
                let Some(id) = started else { return };
                self.noises.insert(speaker, id);
                id
            }
            None => return,
        };
        if let Some(engine) = engine {
            engine.set_voice_spatial(id, noise.place);
        }
        if out.gain(id) != noise.gain {
            out.set_gain(id, noise.gain);
        }
    }
}
