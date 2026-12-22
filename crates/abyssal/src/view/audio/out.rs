// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The channel layer the world sounds talk to: starts positional voices,
//! remembers which are still playing (the engine reports ended and refused
//! voices) and their last gain. A fake implementation drives the tests.
//! Rules: `docs/specs/world-audio.md` §4.1 (start properties), §4.7 (a
//! refused start is a channel that reports "not playing"), §4.9.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_audio::spatial::near_of;
use abyssal_audio::{AudioEngine, Category, PlayOptions, SoundData, Spatial, VoiceId};

/// One start request.
#[derive(Debug, Clone)]
pub struct Play {
    /// Decoded samples (shared per file: the 5-instance limit counts by
    /// file, `world-audio.md` §4.7).
    pub sound: Arc<SoundData>,
    /// Category.
    pub category: Category,
    /// Channel gain.
    pub gain: f32,
    /// Looping.
    pub looping: bool,
    /// World position; `None` = listener-relative.
    pub position: Option<[f32; 2]>,
    /// Far distance; near = 0.4 × range.
    pub range: f32,
    /// Frequency multiplier.
    pub pitch: f32,
    /// Low-passed.
    pub muffled: bool,
    /// Mutes the background music while it plays (`world-audio.md` §14.4).
    pub mute_music: bool,
}

impl Play {
    /// A positional request at pitch 1, not muffled, not looping.
    pub fn at(sound: Arc<SoundData>, position: [f32; 2], range: f32, gain: f32) -> Self {
        Self {
            sound,
            category: Category::Default,
            gain,
            looping: false,
            position: Some(position),
            range,
            pitch: 1.0,
            muffled: false,
            mute_music: false,
        }
    }
}

/// What the world sounds need from the audio output.
pub trait Output {
    /// Starts a voice; `None` when the sound system is off. A voice the
    /// mixer refuses reports "not playing" soon after.
    fn play(&mut self, play: Play) -> Option<VoiceId>;
    /// Whether a voice is still playing.
    fn playing(&self, id: VoiceId) -> bool;
    /// The last gain set on a voice (0 for unknown voices).
    fn gain(&self, id: VoiceId) -> f32;
    /// Sets a voice's channel gain.
    fn set_gain(&mut self, id: VoiceId, gain: f32);
    /// Moves a positional voice.
    fn set_position(&mut self, id: VoiceId, position: [f32; 2]);
    /// Switches the low-pass.
    fn set_muffled(&mut self, id: VoiceId, muffled: bool);
    /// Changes the frequency multiplier.
    fn set_pitch(&mut self, id: VoiceId, pitch: f32);
    /// Fade-out-and-dispose (§4.9).
    fn fade_out(&mut self, id: VoiceId);
    /// Stops at once.
    fn stop(&mut self, id: VoiceId);
}

/// Client-side record of a live voice.
#[derive(Debug, Clone, Copy)]
struct Live {
    gain: f32,
    mute_music: bool,
    fading: bool,
}

/// Voices started by the world sounds that have not ended yet.
#[derive(Debug, Default)]
pub struct Voices {
    live: HashMap<VoiceId, Live>,
}

impl Voices {
    /// Drops the voices the engine reported as ended.
    pub fn poll(&mut self, engine: Option<&AudioEngine>) {
        if let Some(engine) = engine {
            for id in engine.take_ended() {
                self.live.remove(&id);
            }
        }
    }

    /// Whether a playing voice mutes the background music (§14.4).
    pub fn mutes_music(&self) -> bool {
        self.live.values().any(|l| l.mute_music && !l.fading)
    }
}

/// [`Output`] over the real engine.
pub struct EngineOut<'a> {
    /// The engine; `None` = sound disabled.
    pub engine: Option<&'a AudioEngine>,
    /// Live voices.
    pub voices: &'a mut Voices,
}

impl Output for EngineOut<'_> {
    fn play(&mut self, play: Play) -> Option<VoiceId> {
        let engine = self.engine?;
        tracing::trace!(
            "world sound: gain {:.2}, at {:?}, range {}, looping {}, muffled {}",
            play.gain,
            play.position,
            play.range,
            play.looping,
            play.muffled
        );
        let id = engine.play_with(
            play.sound,
            PlayOptions {
                category: play.category,
                gain: play.gain,
                looping: play.looping,
                spatial: play.position.map(|position| Spatial {
                    position,
                    near: near_of(play.range),
                    far: play.range,
                }),
                pitch: play.pitch,
                muffled: play.muffled,
            },
        );
        self.voices.live.insert(
            id,
            Live {
                gain: play.gain,
                mute_music: play.mute_music,
                fading: false,
            },
        );
        Some(id)
    }

    fn playing(&self, id: VoiceId) -> bool {
        self.voices.live.get(&id).is_some_and(|l| !l.fading)
    }

    fn gain(&self, id: VoiceId) -> f32 {
        self.voices.live.get(&id).map_or(0.0, |l| l.gain)
    }

    fn set_gain(&mut self, id: VoiceId, gain: f32) {
        if !gain.is_finite() {
            return;
        }
        if let (Some(engine), Some(l)) = (self.engine, self.voices.live.get_mut(&id)) {
            l.gain = gain.max(0.0);
            engine.set_voice_gain(id, gain);
        }
    }

    fn set_position(&mut self, id: VoiceId, position: [f32; 2]) {
        if let Some(engine) = self.engine {
            engine.set_voice_position(id, position);
        }
    }

    fn set_muffled(&mut self, id: VoiceId, muffled: bool) {
        if let Some(engine) = self.engine {
            engine.set_voice_muffled(id, muffled);
        }
    }

    fn set_pitch(&mut self, id: VoiceId, pitch: f32) {
        if let Some(engine) = self.engine {
            engine.set_voice_pitch(id, pitch);
        }
    }

    fn fade_out(&mut self, id: VoiceId) {
        if let Some(l) = self.voices.live.get_mut(&id) {
            l.fading = true;
        }
        if let Some(engine) = self.engine {
            engine.fade_out(id);
        }
    }

    fn stop(&mut self, id: VoiceId) {
        self.voices.live.remove(&id);
        if let Some(engine) = self.engine {
            engine.stop(id);
        }
    }
}

/// A recording [`Output`] for tests: voices play until stopped, faded or
/// marked finished.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct FakeOut {
    next: u64,
    /// Every start request with its handle.
    pub started: Vec<(VoiceId, Play)>,
    /// Live voices: gain, position, range, muffled, pitch.
    pub live: HashMap<VoiceId, FakeVoice>,
    /// Voices faded out.
    pub faded: Vec<VoiceId>,
    /// Voices stopped.
    pub stopped: Vec<VoiceId>,
}

/// State of a fake voice.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq)]
pub struct FakeVoice {
    /// Gain.
    pub gain: f32,
    /// Position.
    pub position: Option<[f32; 2]>,
    /// Range.
    pub range: f32,
    /// Muffled.
    pub muffled: bool,
    /// Pitch.
    pub pitch: f32,
}

#[cfg(test)]
impl FakeOut {
    /// Ends a voice as if its clip finished.
    pub fn finish(&mut self, id: VoiceId) {
        self.live.remove(&id);
    }
}

#[cfg(test)]
impl Output for FakeOut {
    fn play(&mut self, play: Play) -> Option<VoiceId> {
        self.next += 1;
        let id = VoiceId(self.next);
        self.live.insert(
            id,
            FakeVoice {
                gain: play.gain,
                position: play.position,
                range: play.range,
                muffled: play.muffled,
                pitch: play.pitch,
            },
        );
        self.started.push((id, play));
        Some(id)
    }

    fn playing(&self, id: VoiceId) -> bool {
        self.live.contains_key(&id)
    }

    fn gain(&self, id: VoiceId) -> f32 {
        self.live.get(&id).map_or(0.0, |v| v.gain)
    }

    fn set_gain(&mut self, id: VoiceId, gain: f32) {
        if let Some(v) = self.live.get_mut(&id) {
            v.gain = gain;
        }
    }

    fn set_position(&mut self, id: VoiceId, position: [f32; 2]) {
        if let Some(v) = self.live.get_mut(&id) {
            v.position = Some(position);
        }
    }

    fn set_muffled(&mut self, id: VoiceId, muffled: bool) {
        if let Some(v) = self.live.get_mut(&id) {
            v.muffled = muffled;
        }
    }

    fn set_pitch(&mut self, id: VoiceId, pitch: f32) {
        if let Some(v) = self.live.get_mut(&id) {
            v.pitch = pitch;
        }
    }

    fn fade_out(&mut self, id: VoiceId) {
        self.live.remove(&id);
        self.faded.push(id);
    }

    fn stop(&mut self, id: VoiceId) {
        self.live.remove(&id);
        self.stopped.push(id);
    }
}
