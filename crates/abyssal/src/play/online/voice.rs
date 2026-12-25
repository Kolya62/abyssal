// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat between the session and the sound: when the microphone is open and what of it is
//! sent, and one voice in the mixer for everybody who speaks.
//!
//! Rules: `docs/specs/net-voice.md` §3, §6, §7. Recording, encoding and decoding happen on the
//! threads of [`abyssal_audio::voice`]; this only passes packets on and turns knobs, once per frame.

use std::collections::{BTreeMap, BTreeSet};

use abyssal_audio::spatial::Listener;
use abyssal_audio::voice::{
    Microphone, MicrophoneState, Packets, Talk, TalkControl, Treatment, VoicePlayer, VoiceStream,
};
use abyssal_audio::{AudioEngine, Category, Spatial, VoiceId};
use abyssal_config::{AudioSettings, ControlSettings, VoiceMode};
use abyssal_net::client_session::ClientSession;
use abyssal_net::transport::Datagram;
use abyssal_net::voice::{SpokenVoice, VoiceReader, VoiceWindow};
use abyssal_ui::InputEvent;

use super::voice_mix::{Body, Mix, Room, Tuning};

// Both sides must mean the same by a packet.
const _: () = assert!(
    abyssal_audio::voice::FRAME == abyssal_net::voice::FRAME
        && abyssal_audio::voice::RATE == abyssal_net::voice::RATE
        && abyssal_audio::voice::MAX_PACKET == abyssal_net::voice::MAX_PACKET
);

/// Seconds after their last words during which the player counts as speaking.
const JUST_SPOKEN: f64 = 0.1;
/// Changes of a gain too small to tell the mixer.
const SAME: f32 = 1e-3;

/// The packets of a speaker for the playing thread.
struct Queue(VoiceReader);

impl Packets for Queue {
    type News = VoiceWindow;

    fn begin(news: VoiceWindow) -> Self {
        Self(VoiceReader::new(news))
    }

    fn take(&mut self, news: VoiceWindow) {
        self.0.take(news);
    }

    fn next(&mut self) -> Option<&[u8]> {
        self.0.next_packet()
    }
}

/// The noise of a weak radio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Noise {
    /// Its gain.
    pub gain: f32,
    /// How far it is heard (px).
    pub far: f32,
    /// Where it comes from.
    pub place: Option<Spatial>,
}

/// The round around the player, as far as voices are concerned.
pub trait Place {
    /// Where the player hears from.
    fn listener(&self) -> Listener;
    /// Whether the player controls nobody.
    fn spectating(&self) -> bool;
    /// The living character of a client.
    fn body(&self, client: u8) -> Option<Body>;
    /// The part of a client's voice that does not reach the player without a radio.
    fn lost(&self, client: u8) -> f32;
    /// Whether a wall is between the player and a client.
    fn muffled(&self, client: u8) -> bool;
    /// Plays the noise of a client's radio, or ends it.
    fn noise(&mut self, client: u8, noise: Option<Noise>);
}

/// What a frame of voice chat goes by.
pub struct Frame<'a> {
    /// The settings.
    pub audio: &'a AudioSettings,
    /// The keys.
    pub controls: &'a ControlSettings,
    /// A text box has the keyboard.
    pub typing: bool,
    /// The settings are open.
    pub in_settings: bool,
    /// The chat box is set to the radio.
    pub radio_mode: bool,
    /// Seconds since the last frame.
    pub dt: f32,
    /// The sound output, if there is one.
    pub engine: Option<&'a AudioEngine>,
}

/// Somebody who can be seen speaking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sign {
    /// Their session id.
    pub client: u8,
    /// How loud, 0–1.
    pub amplitude: f32,
    /// Something of them has just come.
    pub speaks: bool,
    /// Over the radio.
    pub radio: bool,
}

/// What a frame leads to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// Who speaks.
    pub signs: Vec<Sign>,
    /// The volume of all other sounds.
    pub others: f32,
    /// The microphone could not be opened (told once).
    pub no_microphone: bool,
}

/// The keys and the window, as voice chat needs them: independent of what else wants the keys.
#[derive(Debug)]
struct Held {
    keys: Vec<String>,
    focused: bool,
}

impl Held {
    fn event(&mut self, event: &InputEvent) {
        let (code, pressed) = match event {
            InputEvent::Key {
                code: Some(code),
                pressed,
                ..
            } => (code.as_str(), *pressed),
            InputEvent::Button { button, pressed } => {
                let Some(code) = crate::view::interaction::mouse_code(*button) else {
                    return;
                };
                (code, *pressed)
            }
            InputEvent::Focused(focused) => {
                self.focused = *focused;
                // Their release goes to another window.
                self.keys.clear();
                return;
            }
            _ => return,
        };
        self.keys.retain(|k| k != code);
        if pressed {
            self.keys.push(code.to_owned());
        }
    }

    fn down(&self, binding: &str) -> bool {
        self.keys.iter().any(|k| k.eq_ignore_ascii_case(binding))
    }
}

/// What the microphone is to do (§3.1).
fn talk(frame: &Frame<'_>, held: &Held) -> TalkControl {
    let down = |name: &str| !frame.typing && held.down(&frame.controls.binding(name));
    let [any, local, radio] = ["Voice", "LocalVoice", "RadioVoice"].map(down);
    let local_mode = !frame.radio_mode;
    let (wanted, local_only) = match frame.audio.voice_setting {
        VoiceMode::Disabled => (Talk::Off, local_mode),
        VoiceMode::PushToTalk if any || local || radio => (Talk::On, local || (any && local_mode)),
        VoiceMode::PushToTalk => (Talk::Off, local_mode),
        VoiceMode::Activity => (
            Talk::Above(frame.audio.noise_gate_threshold),
            if local || radio { local } else { local_mode },
        ),
    };
    TalkControl {
        talk: if held.focused && !frame.in_settings {
            wanted
        } else {
            Talk::Off
        },
        local_only,
        gain: frame.audio.microphone_volume,
        hold_ms: frame.audio.voice_chat_cutoff_prevention,
    }
}

/// A voice in the mixer.
struct Playing {
    id: VoiceId,
    stream: VoiceStream,
    gain: f32,
    place: Option<Spatial>,
    treatment: Treatment,
}

/// Somebody who has spoken lately.
struct Speaker {
    tuning: Tuning,
    mix: Mix,
    playing: Option<Playing>,
}

/// The voice chat of a connection.
pub struct VoiceChat {
    microphone: Option<Microphone>,
    /// The mode and device that did not work.
    broken: Option<(VoiceMode, String)>,
    device: String,
    mode: VoiceMode,
    held: Held,
    player: Option<VoicePlayer<Queue>>,
    arrived: Vec<SpokenVoice>,
    speakers: BTreeMap<u8, Speaker>,
    /// What the player has set for others, by session id with the name.
    muted: BTreeSet<(u8, String)>,
    volumes: BTreeMap<(u8, String), f32>,
    names: BTreeMap<u8, String>,
    me: u8,
    /// When the player last spoke, how loud, and whether over the radio.
    spoken: f64,
    peak: f32,
    local_only: bool,
    room: Room,
}

impl Default for VoiceChat {
    fn default() -> Self {
        Self {
            microphone: None,
            broken: None,
            device: String::new(),
            mode: VoiceMode::default(),
            held: Held {
                keys: Vec::new(),
                focused: true,
            },
            player: None,
            arrived: Vec::new(),
            speakers: BTreeMap::new(),
            muted: BTreeSet::new(),
            volumes: BTreeMap::new(),
            names: BTreeMap::new(),
            me: 0,
            spoken: f64::MIN,
            peak: 0.0,
            local_only: false,
            room: Room::default(),
        }
    }
}

impl VoiceChat {
    /// Follows the keys and the window.
    pub fn event(&mut self, event: &InputEvent) {
        self.held.event(event);
    }

    /// Takes what somebody says; it is dealt with in the next frame.
    pub fn hear(&mut self, voice: SpokenVoice) {
        self.arrived.push(voice);
    }

    fn known(&self, client: u8) -> (u8, String) {
        (client, self.names.get(&client).cloned().unwrap_or_default())
    }

    /// Whether the player does not want to hear a client.
    #[must_use]
    pub fn is_muted(&self, client: u8) -> bool {
        self.muted.contains(&self.known(client))
    }

    /// Turns a client's voice off or on for this player.
    pub fn mute(&mut self, client: u8, muted: bool) {
        let who = self.known(client);
        if muted {
            self.muted.insert(who);
        } else {
            self.muted.remove(&who);
        }
    }

    /// How loud the player hears a client, 0–2.
    #[must_use]
    pub fn volume(&self, client: u8) -> f32 {
        let set = self.volumes.get(&self.known(client));
        set.copied().unwrap_or(1.0)
    }

    /// Makes a client louder or quieter for this player.
    pub fn set_volume(&mut self, client: u8, volume: f32) {
        let who = self.known(client);
        self.volumes.insert(who, volume.clamp(0.0, 2.0));
    }

    /// The mode in effect, and whether the microphone could not be opened.
    #[must_use]
    pub fn microphone(&self) -> (VoiceMode, bool) {
        (self.mode, self.broken.is_some())
    }

    /// Hands the player's words to the session, and learns who is there.
    pub fn speak<S: Datagram>(&mut self, session: &mut ClientSession<S>, now: f64) {
        let lobby = session.lobby();
        self.me = lobby.my_session_id;
        let same = lobby.clients.len() == self.names.len()
            && (lobby.clients.iter()).all(|c| self.names.get(&c.session_id) == Some(&c.name));
        if !same {
            let clients = lobby.clients.iter();
            self.names = clients.map(|c| (c.session_id, c.name.clone())).collect();
        }
        let Some(microphone) = &self.microphone else {
            return;
        };
        for words in microphone.spoken() {
            if !words.packet.is_empty() {
                (self.spoken, self.local_only) = (now, words.local_only);
            }
            self.peak = words.peak;
            session.speak(&words.packet, words.local_only);
        }
    }

    /// Opens or closes the microphone as the settings want it (§3.2). True if it does not work.
    fn follow_settings(&mut self, audio: &AudioSettings, allowed: bool) -> bool {
        self.mode = audio.voice_setting;
        let device = &audio.capture_device;
        if self
            .broken
            .as_ref()
            .is_some_and(|(mode, name)| *mode != self.mode || name != device)
        {
            self.broken = None;
        }
        if !allowed || self.mode == VoiceMode::Disabled {
            self.microphone = None;
            return false;
        }
        if self.device != *device {
            self.microphone = None;
        }
        if self.broken.is_some() {
            return false;
        }
        let failed = match &self.microphone {
            Some(m) => m.state() == MicrophoneState::Failed,
            None => {
                self.device.clone_from(device);
                match Microphone::start(Some(device).filter(|d| !d.is_empty()).map(String::as_str))
                {
                    Ok(m) => {
                        self.microphone = Some(m);
                        false
                    }
                    Err(e) => {
                        tracing::warn!("microphone: {e}");
                        true
                    }
                }
            }
        };
        if failed {
            self.microphone = None;
            self.broken = Some((self.mode, device.clone()));
        }
        failed
    }

    /// One frame. `allowed`: the server lets players talk; `place`: the round, if the player is in
    /// one.
    pub fn frame(
        &mut self,
        frame: &Frame<'_>,
        allowed: bool,
        now: f64,
        place: Option<&mut dyn Place>,
    ) -> Outcome {
        let no_microphone = self.follow_settings(frame.audio, allowed);
        let control = talk(frame, &self.held);
        if let Some(m) = &mut self.microphone {
            m.control(control);
        }
        let mut signs: Vec<Sign> = Vec::new();
        let listener = place
            .as_deref()
            .map_or_else(Listener::default, Place::listener);
        for voice in std::mem::take(&mut self.arrived) {
            if self.is_muted(voice.speaker) {
                continue;
            }
            signs.retain(|s| s.client != voice.speaker);
            signs.push(self.take(frame, voice, place.as_deref(), &listener));
        }
        self.mix(frame, place, &listener);
        for sign in &mut signs {
            sign.amplitude = self.amplitude(sign.client);
        }
        for &client in self.speakers.keys() {
            if signs.iter().all(|s| s.client != client) {
                signs.push(Sign {
                    client,
                    amplitude: self.amplitude(client),
                    speaks: false,
                    radio: false,
                });
            }
        }
        if now - self.spoken < JUST_SPOKEN {
            signs.push(Sign {
                client: self.me,
                amplitude: self.peak,
                speaks: true,
                radio: !self.local_only,
            });
        }
        Outcome {
            signs,
            others: self.room.step(frame.dt, frame.audio.voip_attenuation),
            no_microphone,
        }
    }

    fn amplitude(&self, client: u8) -> f32 {
        let playing = self.speakers.get(&client).and_then(|s| s.playing.as_ref());
        playing.map_or(0.0, |p| p.stream.amplitude())
    }

    /// Passes a window on to the playing thread (§6.1, first part of §6.2).
    fn take(
        &mut self,
        frame: &Frame<'_>,
        voice: SpokenVoice,
        place: Option<&dyn Place>,
        listener: &Listener,
    ) -> Sign {
        let client = voice.speaker;
        let hearing = abyssal_net::voice::Hearing {
            distance: voice.distance,
            radio: voice.radio,
        };
        let body = place.and_then(|p| Some((p, p.body(client)?)));
        let speaker = self.speakers.entry(client).or_insert_with(|| Speaker {
            tuning: Tuning::default(),
            mix: Mix::PLAIN,
            playing: None,
        });
        if let Some((place, body)) = body {
            speaker.tuning = Tuning::new(
                &body,
                hearing,
                || place.muffled(client),
                place.spectating(),
                !frame.audio.disable_voice_chat_filters,
            );
        }
        if self.player.is_none() {
            let player = VoicePlayer::start();
            self.player = player
                .map_err(|e| tracing::error!("voices cannot be played: {e}"))
                .ok();
        }
        if let (Some(player), Some(engine)) = (&self.player, frame.engine) {
            match &speaker.playing {
                Some(p) if !p.stream.ended() => player.take(client, voice.window),
                _ => {
                    // The first words already sound like a radio.
                    let treatment = Treatment {
                        gain: 1.0,
                        muffled: speaker.tuning.muffled && body.is_some(),
                        radio: speaker.tuning.radio_filter && body.is_some(),
                    };
                    match player.begin(client, voice.window, treatment) {
                        Ok((source, stream)) => {
                            // Silent until this frame's mix is known.
                            let id = engine.play_stream_source(source, Category::Voip, 0.0);
                            speaker.playing = Some(Playing {
                                id,
                                stream,
                                gain: 0.0,
                                place: None,
                                treatment,
                            });
                        }
                        Err(e) => tracing::error!("a voice cannot be played: {e}"),
                    }
                }
            }
        }
        let who = body.as_ref().map(|(_, body)| (body, &speaker.tuning));
        if let Some(p) = &speaker.playing
            && frame.audio.voip_attenuation
            && speaker.mix.is_noticed(
                who,
                p.stream.amplitude(),
                frame.audio.voice_chat_volume,
                listener,
            )
        {
            self.room.make();
        }
        Sign {
            client,
            amplitude: 0.0,
            speaks: true,
            radio: voice.radio,
        }
    }

    /// Sets the loudness and place of every voice (§6.2).
    fn mix(&mut self, frame: &Frame<'_>, mut place: Option<&mut dyn Place>, listener: &Listener) {
        let audio = frame.audio;
        let clients: Vec<u8> = self.speakers.keys().copied().collect();
        for client in clients {
            let gone = !self.names.contains_key(&client) || self.is_muted(client);
            let own = self.volume(client);
            let Some(speaker) = self.speakers.get_mut(&client) else {
                continue;
            };
            let over = speaker.playing.as_ref().is_none_or(|p| p.stream.ended());
            if gone || over {
                if let (Some(p), Some(player)) = (&speaker.playing, &self.player) {
                    player.end(client);
                    if gone && let Some(engine) = frame.engine {
                        engine.stop(p.id);
                    }
                }
                if let Some(place) = place.as_deref_mut() {
                    place.noise(client, None);
                }
                self.speakers.remove(&client);
                continue;
            }
            let tuning = speaker.tuning;
            let body = place.as_deref().and_then(|p| Some((p, p.body(client)?)));
            let mix = body.map_or(Mix::PLAIN, |(place, body)| {
                let lost = || place.lost(client);
                Mix::new(&body, &tuning, lost, listener, audio.directional_voice_chat)
            });
            speaker.mix = mix;
            let volume = audio.voice_chat_volume * own;
            let (Some(p), Some(engine), Some(player)) =
                (&mut speaker.playing, frame.engine, &self.player)
            else {
                continue;
            };
            let gain = mix.gain * volume;
            let treatment = Treatment {
                gain: gain.max(1.0),
                muffled: tuning.muffled && body.is_some(),
                radio: tuning.radio_filter && body.is_some(),
            };
            if p.treatment != treatment {
                p.treatment = treatment;
                player.treat(client, treatment);
            }
            if p.place != mix.place {
                p.place = mix.place;
                engine.set_voice_spatial(p.id, mix.place);
            }
            if (p.gain - gain).abs() > SAME || (gain == 0.0) != (p.gain == 0.0) {
                p.gain = gain;
                engine.set_voice_gain(p.id, gain);
            }
            if let Some(place) = place.as_deref_mut() {
                place.noise(
                    client,
                    Some(Noise {
                        gain: mix.noise,
                        far: tuning.far,
                        place: mix.place,
                    }),
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "voice_tests.rs"]
mod tests;
