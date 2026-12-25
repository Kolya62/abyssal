// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The mixer: plays decoded or streamed sounds into an interleaved output
//! buffer. Gain chain, pool limits and the listener gain (focus mute,
//! dynamic range compression) follow `docs/specs/audio.md` §3.2, §3.4, §7.1;
//! resampling is linear interpolation (§8.2: OpenAL's resampler cannot be
//! matched). Positional voices (distance attenuation after the [0, 1]
//! clamp, panning, muffling, pitch) follow `docs/specs/world-audio.md`
//! §4.3–§4.6 and §4.9. Pure computation, so it is tested without a sound
//! card.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_channel::Receiver;

use crate::decode::{SoundData, level};
use crate::spatial::{Listener, LowPass, distance_gain};

/// Sound categories with their own volume (`audio.md` §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Game sounds (`soundvolume`).
    Default,
    /// Water ambience (`soundvolume`).
    WaterAmbience,
    /// Interface sounds (`uivolume`).
    Ui,
    /// Music (`musicvolume`).
    Music,
    /// Voice chat (`voicechatvolume`).
    Voip,
    /// Video audio (always 1).
    Video,
}

impl Category {
    const COUNT: usize = 6;

    fn index(self) -> usize {
        match self {
            Self::Default => 0,
            Self::WaterAmbience => 1,
            Self::Ui => 2,
            Self::Music => 3,
            Self::Voip => 4,
            Self::Video => 5,
        }
    }
}

/// A playing sound's handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoiceId(pub u64);

/// Interleaved blocks of a streamed sound, produced by a decoder thread.
#[derive(Debug)]
pub struct StreamSource {
    /// Channels of the stream.
    pub channels: u16,
    /// Sample rate.
    pub rate: u32,
    /// Decoded blocks; disconnected at the end.
    pub blocks: Receiver<Vec<f32>>,
    /// Counts the source frames the mixer has consumed (a video's playback
    /// clock, `docs/adr/0022-video-playback.md`).
    pub played: Option<Arc<AtomicU64>>,
}

/// Where a voice's samples come from.
#[derive(Debug)]
pub enum Source {
    /// A whole decoded sound (shared between voices).
    Buffered(Arc<SoundData>),
    /// A stream (music).
    Stream(StreamSource),
}

/// Where a positional voice is and how far it carries
/// (`world-audio.md` §4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spatial {
    /// World position (px, Y up; z = 0).
    pub position: [f32; 2],
    /// Near distance: full gain within it.
    pub near: f32,
    /// Far distance: silent beyond it.
    pub far: f32,
}

/// What to play.
#[derive(Debug)]
pub struct PlayRequest {
    /// Handle chosen by the caller.
    pub id: VoiceId,
    /// The samples.
    pub source: Source,
    /// Its category.
    pub category: Category,
    /// Channel gain (negative counts as 0).
    pub gain: f32,
    /// Start over at the end (buffered sounds; streams loop in the decoder).
    pub looping: bool,
    /// Position and distances; `None` = listener-relative (UI, music).
    pub spatial: Option<Spatial>,
    /// Frequency multiplier (clamped to 0.25…4, `world-audio.md` §5.3).
    pub pitch: f32,
    /// Play the low-passed signal (`world-audio.md` §4.6; streams never).
    pub muffled: bool,
}

impl PlayRequest {
    /// A non-positional request at pitch 1, not muffled.
    pub fn plain(
        id: VoiceId,
        source: Source,
        category: Category,
        gain: f32,
        looping: bool,
    ) -> Self {
        Self {
            id,
            source,
            category,
            gain,
            looping,
            spatial: None,
            pitch: 1.0,
            muffled: false,
        }
    }
}

/// Pitch clamp of a channel (`world-audio.md` §5.3).
// Matches original behaviour: frequency multiplier limited to 0.25…4.
pub const PITCH_RANGE: (f32, f32) = (0.25, 4.0);

/// Gain removed per second by fade-out-and-dispose (`world-audio.md` §4.9:
/// 0.1 per 10 ms pass).
// Matches original behaviour: −0.1 gain per stream-thread pass (≤ 10 ms).
pub const DISPOSE_FADE_PER_SECOND: f32 = 10.0;

#[derive(Debug)]
struct StreamState {
    source: StreamSource,
    block: Vec<f32>,
    ended: bool,
    /// Source frames of the blocks already finished.
    consumed: u64,
}

#[derive(Debug)]
enum VoiceSource {
    Buffered(Arc<SoundData>),
    Stream(Box<StreamState>),
}

#[derive(Debug)]
struct Voice {
    id: VoiceId,
    source: VoiceSource,
    category: Category,
    gain: f32,
    fade: Option<(f32, f32)>,
    stop_after_fade: bool,
    looping: bool,
    /// Position in source frames (in the current block for streams).
    pos: f64,
    done: bool,
    spatial: Option<Spatial>,
    pitch: f32,
    muffled: bool,
    /// Muffle filters per output side; always fed so a switch keeps the
    /// position and the filter state.
    filters: [LowPass; 2],
}

/// Most buffered instances of one sound at once (`audio.md` §4.2).
pub const MAX_PER_SOUND: usize = 5;

/// Sources of voice chat and its noise, beside those of all other sounds (`audio.md` §7.1).
// Matches original behaviour: a pool of 16 sources for voices.
pub const VOICE_CHAT_SOURCES: usize = 16;

/// The mixer state, owned by the audio callback.
#[derive(Debug)]
pub struct Mixer {
    rate: u32,
    channels: u16,
    voices: Vec<Voice>,
    gains: [f32; Category::COUNT],
    max_voices: usize,
    muted: bool,
    compression: bool,
    /// Current compression gain.
    compression_gain: f32,
    listener: Listener,
    /// Voices that ended, were stopped or were refused since the last
    /// [`Mixer::take_ended`].
    ended: Vec<VoiceId>,
}

impl Mixer {
    /// A mixer for an output of `rate` Hz and `channels` channels with a
    /// pool of `max_voices` sources.
    pub fn new(rate: u32, channels: u16, max_voices: usize) -> Self {
        Self {
            rate: rate.max(1),
            channels: channels.max(1),
            voices: Vec::new(),
            gains: [1.0; Category::COUNT],
            max_voices: max_voices.max(1),
            muted: false,
            compression: false,
            compression_gain: 1.0,
            listener: Listener::default(),
            ended: Vec::new(),
        }
    }

    /// Starts a sound. Refused (silently) when the pool is full or the
    /// sound already plays five times; nothing is ever cut off (§7.1). A
    /// refused voice is reported as ended.
    pub fn play(&mut self, request: PlayRequest) -> bool {
        let id = request.id;
        let ok = self.start(request);
        if !ok {
            self.ended.push(id);
        }
        ok
    }

    fn start(&mut self, request: PlayRequest) -> bool {
        let chat = request.category == Category::Voip;
        let pool = if chat {
            VOICE_CHAT_SOURCES
        } else {
            self.max_voices
        };
        let same_pool = |v: &&Voice| (v.category == Category::Voip) == chat;
        if self.voices.iter().filter(same_pool).count() >= pool {
            return false;
        }
        let source = match request.source {
            Source::Buffered(sound) => {
                let same = self
                    .voices
                    .iter()
                    .filter(
                        |v| matches!(&v.source, VoiceSource::Buffered(s) if Arc::ptr_eq(s, &sound)),
                    )
                    .count();
                if same >= MAX_PER_SOUND {
                    return false;
                }
                VoiceSource::Buffered(sound)
            }
            Source::Stream(source) => VoiceSource::Stream(Box::new(StreamState {
                source,
                block: Vec::new(),
                ended: false,
                consumed: 0,
            })),
        };
        let muffled = request.muffled && matches!(source, VoiceSource::Buffered(_));
        self.voices.push(Voice {
            id: request.id,
            source,
            category: request.category,
            gain: if request.gain.is_finite() {
                request.gain.max(0.0)
            } else {
                0.0
            },
            fade: None,
            stop_after_fade: false,
            looping: request.looping,
            pos: 0.0,
            done: false,
            spatial: request.spatial,
            pitch: clamp_pitch(request.pitch),
            muffled,
            filters: [LowPass::muffle(self.rate); 2],
        });
        true
    }

    /// Stops a sound at once.
    pub fn stop(&mut self, id: VoiceId) {
        let before = self.voices.len();
        self.voices.retain(|v| v.id != id);
        if self.voices.len() != before {
            self.ended.push(id);
        }
    }

    /// Fade-out-and-dispose (`world-audio.md` §4.9): the gain falls by 0.1
    /// per 10 ms and the voice stops at 0.
    pub fn fade_out(&mut self, id: VoiceId) {
        let delta = -DISPOSE_FADE_PER_SECOND / self.rate as f32;
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.fade = Some((0.0, delta));
            v.stop_after_fade = true;
        }
    }

    /// Fades out all buffered voices but the UI's (streams are music and
    /// video).
    pub fn fade_out_world(&mut self) {
        let world: Vec<VoiceId> = self
            .voices
            .iter()
            .filter(|v| v.category != Category::Ui && !matches!(v.source, VoiceSource::Stream(_)))
            .map(|v| v.id)
            .collect();
        for id in world {
            self.fade_out(id);
        }
    }

    /// Places the listener (`world-audio.md` §3.1).
    pub fn set_listener_position(&mut self, listener: Listener) {
        if listener.position.iter().all(|c| c.is_finite()) && listener.z.is_finite() {
            self.listener = listener;
        }
    }

    /// Moves a positional voice.
    pub fn set_voice_position(&mut self, id: VoiceId, position: [f32; 2]) {
        if !position.iter().all(|c| c.is_finite()) {
            return;
        }
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            if let Some(s) = &mut v.spatial {
                s.position = position;
            }
        }
    }

    /// Changes a positional voice's near and far distances.
    pub fn set_voice_range(&mut self, id: VoiceId, near: f32, far: f32) {
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            if let Some(s) = &mut v.spatial {
                s.near = near;
                s.far = far;
            }
        }
    }

    /// Places a voice in the world, or takes it out of it.
    pub fn set_voice_spatial(&mut self, id: VoiceId, spatial: Option<Spatial>) {
        let numbers = spatial.map(|s| [s.position[0], s.position[1], s.near, s.far]);
        if numbers.is_some_and(|n| n.iter().any(|v| !v.is_finite())) {
            return;
        }
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.spatial = spatial;
        }
    }

    /// Switches a voice between its plain and low-passed signal at the
    /// same position (streams are never muffled).
    pub fn set_voice_muffled(&mut self, id: VoiceId, muffled: bool) {
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.muffled = muffled && matches!(v.source, VoiceSource::Buffered(_));
        }
    }

    /// Changes a voice's frequency multiplier.
    pub fn set_voice_pitch(&mut self, id: VoiceId, pitch: f32) {
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.pitch = clamp_pitch(pitch);
        }
    }

    /// Takes the voices that ended, were stopped or were refused.
    pub fn take_ended(&mut self) -> Vec<VoiceId> {
        std::mem::take(&mut self.ended)
    }

    /// Sets a sound's channel gain (NaN and infinity are ignored, §3.2).
    pub fn set_voice_gain(&mut self, id: VoiceId, gain: f32) {
        if !gain.is_finite() {
            return;
        }
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.gain = gain.max(0.0);
            v.fade = None;
        }
    }

    /// Fades a sound's gain linearly to `target` over `seconds`; with
    /// `stop`, the sound ends when the fade does.
    pub fn fade(&mut self, id: VoiceId, target: f32, seconds: f32, stop: bool) {
        let frames = (seconds.max(0.0) * self.rate as f32).max(1.0);
        for v in self.voices.iter_mut().filter(|v| v.id == id) {
            v.fade = Some((target, (target - v.gain) / frames));
            v.stop_after_fade = stop;
        }
    }

    /// Sets a category's multiplier.
    pub fn set_gain(&mut self, category: Category, gain: f32) {
        if gain.is_finite() {
            self.gains[category.index()] = gain;
        }
    }

    /// Focus mute and dynamic range compression (§3.4).
    pub fn set_listener(&mut self, muted: bool, compression: bool) {
        self.muted = muted;
        self.compression = compression;
        if !compression {
            self.compression_gain = 1.0;
        }
    }

    /// Whether a sound is still playing.
    pub fn is_playing(&self, id: VoiceId) -> bool {
        self.voices.iter().any(|v| v.id == id && !v.done)
    }

    /// Number of playing sounds.
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Mixes into `out` (interleaved, overwritten).
    pub fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let channels = usize::from(self.channels);
        let rate = f64::from(self.rate);
        let gains = self.gains;
        // Estimated amplitude for the compression: peaks × channel gain
        // before the category multiplier (§3.4).
        let mut amplitude = 0.0_f32;
        let listener = self.listener;
        for v in &mut self.voices {
            let category = gains[v.category.index()];
            let peak = mix_voice(v, out, channels, rate, category, &listener);
            amplitude += peak;
            if let VoiceSource::Stream(state) = &v.source
                && let Some(played) = &state.source.played
            {
                let frames = state.block.len() / usize::from(state.source.channels.max(1));
                let within = (v.pos.max(0.0) as u64).min(frames as u64);
                played.store(state.consumed + within, Ordering::Release);
            }
        }
        for v in self.voices.iter().filter(|v| v.done) {
            self.ended.push(v.id);
        }
        self.voices.retain(|v| !v.done);
        let frames = out.len() / channels.max(1);
        let seconds = frames as f32 / self.rate as f32;
        if self.compression {
            let target = if amplitude > 0.0 {
                1.0 - 0.5 * (1.0 - (1.0 / amplitude).min(1.0))
            } else {
                1.0
            };
            if target < self.compression_gain {
                self.compression_gain = target;
            } else {
                // 0.95 / 0.05 per 60 Hz step.
                let keep = 0.95_f32.powf(seconds * 60.0);
                self.compression_gain = target + (self.compression_gain - target) * keep;
            }
        }
        let listener = if self.muted {
            0.0
        } else {
            self.compression_gain
        };
        for s in out.iter_mut() {
            *s = (*s * listener).clamp(-1.0, 1.0);
        }
    }
}

fn clamp_pitch(pitch: f32) -> f32 {
    if pitch.is_finite() {
        pitch.clamp(PITCH_RANGE.0, PITCH_RANGE.1)
    } else {
        1.0
    }
}

/// Distance factor and per-side pan of a voice for this block
/// (`world-audio.md` §4.3, §4.4): mono positional voices are attenuated and
/// panned; stereo ones only attenuated; listener-relative ones neither.
fn spatial_gains(v: &Voice, listener: &Listener) -> (f32, [f32; 2]) {
    let Some(s) = v.spatial else {
        return (1.0, [1.0; 2]);
    };
    let distance = distance_gain(listener.distance(s.position), s.near, s.far);
    let mono = match &v.source {
        VoiceSource::Buffered(sound) => sound.channels <= 1,
        VoiceSource::Stream(state) => state.source.channels <= 1,
    };
    let pan = if mono {
        listener.pan(s.position)
    } else {
        [1.0; 2]
    };
    (distance, pan)
}

/// Adds one voice to `out`; returns its peak × channel gain × distance
/// factor for the compression estimate (`audio.md` §3.4).
fn mix_voice(
    v: &mut Voice,
    out: &mut [f32],
    channels: usize,
    rate: f64,
    category: f32,
    listener: &Listener,
) -> f32 {
    let mut peak = 0.0_f32;
    let (distance, pan) = spatial_gains(v, listener);
    for frame in out.chunks_mut(channels) {
        let Some((sample, src_channels)) = next_frame(v, rate) else {
            v.done = true;
            break;
        };
        // Gain chain: channel gain × category, clamped to [0, 1] (§3.2),
        // then the distance attenuation (world-audio.md §4.3).
        let gain = (v.gain * category).clamp(0.0, 1.0) * distance;
        for (c, out) in frame.iter_mut().enumerate().take(2) {
            let raw = sample[c.min(src_channels - 1)];
            let filtered = v.filters[c].process(raw);
            let s = if v.muffled { filtered } else { raw };
            peak = peak.max(s.abs() * v.gain * distance);
            *out += s * gain * pan[c];
        }
        if let Some((target, delta)) = v.fade {
            v.gain = (v.gain + delta).max(0.0);
            if (delta >= 0.0 && v.gain >= target) || (delta < 0.0 && v.gain <= target) {
                v.gain = target;
                v.fade = None;
                if v.stop_after_fade {
                    v.done = true;
                    break;
                }
            }
        }
    }
    peak
}

/// The voice's next output frame (up to 2 channels) and its channel count;
/// `None` at the end.
fn next_frame(v: &mut Voice, rate: f64) -> Option<([f32; 2], usize)> {
    match &mut v.source {
        VoiceSource::Buffered(sound) => {
            let src_channels = usize::from(sound.channels.max(1));
            let frames = sound.frames();
            if frames == 0 {
                return None;
            }
            if v.pos >= frames as f64 {
                if v.looping {
                    v.pos %= frames as f64;
                } else {
                    return None;
                }
            }
            let i = v.pos as usize;
            let t = (v.pos - i as f64) as f32;
            let next = if i + 1 < frames {
                i + 1
            } else if v.looping {
                0
            } else {
                i
            };
            let at = |frame: usize, c: usize| {
                level(sound.samples[frame * src_channels + c.min(src_channels - 1)])
            };
            let s = [0, 1].map(|c| at(i, c) + (at(next, c) - at(i, c)) * t);
            v.pos += f64::from(sound.rate) / rate * f64::from(v.pitch);
            Some((s, src_channels.min(2)))
        }
        VoiceSource::Stream(state) => {
            let src_channels = usize::from(state.source.channels.max(1));
            loop {
                let frames = state.block.len() / src_channels;
                if (v.pos as usize) < frames {
                    break;
                }
                if state.ended {
                    return None;
                }
                v.pos -= frames as f64;
                state.consumed += frames as u64;
                match state.source.blocks.try_recv() {
                    Ok(block) => state.block = block,
                    Err(crossbeam_channel::TryRecvError::Empty) => {
                        // Underrun: silence until data arrives.
                        state.block.clear();
                        v.pos = 0.0;
                        return Some(([0.0; 2], 1));
                    }
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        state.ended = true;
                        return None;
                    }
                }
            }
            let i = v.pos as usize;
            let at = |c: usize| state.block[i * src_channels + c.min(src_channels - 1)];
            let s = [at(0), at(1)];
            v.pos += f64::from(state.source.rate) / rate;
            Some((s, src_channels.min(2)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, channels: u16, frames: usize, value: f32) -> Arc<SoundData> {
        Arc::new(SoundData {
            channels,
            rate,
            samples: vec![(value * 32768.0) as i16; frames * usize::from(channels)],
        })
    }

    fn play(
        m: &mut Mixer,
        id: u64,
        sound: &Arc<SoundData>,
        category: Category,
        looping: bool,
    ) -> bool {
        m.play(PlayRequest {
            id: VoiceId(id),
            source: Source::Buffered(Arc::clone(sound)),
            category,
            gain: 1.0,
            looping,
            spatial: None,
            pitch: 1.0,
            muffled: false,
        })
    }

    #[test]
    fn mono_plays_on_both_channels_and_ends() {
        let mut m = Mixer::new(100, 2, 8);
        play(&mut m, 1, &tone(100, 1, 10, 0.5), Category::Ui, false);
        let mut out = vec![0.0; 2 * 20];
        m.mix(&mut out);
        assert_eq!(&out[..4], &[0.5, 0.5, 0.5, 0.5]);
        assert_eq!(out[2 * 15], 0.0);
        assert!(!m.is_playing(VoiceId(1)));
    }

    #[test]
    fn gain_chain_clamps_each_voice_to_one() {
        let mut m = Mixer::new(100, 1, 8);
        m.set_gain(Category::Music, 0.3);
        m.play(PlayRequest {
            id: VoiceId(1),
            source: Source::Buffered(tone(100, 1, 10, 0.5)),
            category: Category::Music,
            // volume 5 × musicvolume 0.3 = 1.5 → 1 (§3.2 example).
            gain: 5.0,
            looping: false,
            spatial: None,
            pitch: 1.0,
            muffled: false,
        });
        let mut out = vec![0.0; 2];
        m.mix(&mut out);
        assert_eq!(out[0], 0.5);
    }

    #[test]
    fn resampling_halves_the_length() {
        let mut m = Mixer::new(100, 1, 8);
        play(&mut m, 1, &tone(200, 1, 20, 0.25), Category::Ui, false);
        let mut out = vec![0.0; 12];
        m.mix(&mut out);
        assert_eq!(out[9], 0.25);
        assert_eq!(out[10], 0.0);
    }

    #[test]
    fn looping_and_fade_out_stop() {
        let mut m = Mixer::new(100, 1, 8);
        play(&mut m, 1, &tone(100, 1, 5, 0.5), Category::Music, true);
        let mut out = vec![0.0; 50];
        m.mix(&mut out);
        assert!(m.is_playing(VoiceId(1)));
        m.fade(VoiceId(1), 0.0, 0.1, true);
        m.mix(&mut out);
        assert!(!m.is_playing(VoiceId(1)));
    }

    /// A world that goes away takes its sounds along, not the UI's.
    #[test]
    fn the_world_fades_out_without_the_ui() {
        let mut m = Mixer::new(1000, 1, 8);
        play(&mut m, 1, &tone(1000, 1, 10, 0.5), Category::Default, true);
        play(&mut m, 2, &tone(1000, 1, 10, 0.5), Category::Ui, true);
        m.fade_out_world();
        m.mix(&mut vec![0.0; 200]);
        assert!(!m.is_playing(VoiceId(1)) && m.is_playing(VoiceId(2)));
    }

    #[test]
    fn full_pool_and_sixth_instance_are_refused() {
        let mut m = Mixer::new(100, 1, 2);
        let a = tone(100, 1, 50, 0.1);
        assert!(play(&mut m, 1, &a, Category::Ui, false));
        assert!(play(&mut m, 2, &tone(100, 1, 50, 0.1), Category::Ui, false));
        assert!(!play(&mut m, 3, &a, Category::Ui, false));
        assert!(m.is_playing(VoiceId(1)));
        let mut m = Mixer::new(100, 1, 32);
        for id in 0..5 {
            assert!(play(&mut m, id, &a, Category::Ui, false));
        }
        assert!(!play(&mut m, 5, &a, Category::Ui, false));
    }

    #[test]
    fn voice_chat_has_sources_of_its_own() {
        let mut m = Mixer::new(100, 1, 2);
        let sounds: Vec<_> = (0..20).map(|_| tone(100, 1, 50, 0.1)).collect();
        assert!(play(&mut m, 100, &sounds[0], Category::Ui, false));
        assert!(play(&mut m, 101, &sounds[1], Category::Default, false));
        assert!(!play(&mut m, 102, &sounds[2], Category::Music, false));
        for (id, sound) in (0..).zip(&sounds[..VOICE_CHAT_SOURCES]) {
            assert!(play(&mut m, id, sound, Category::Voip, false));
        }
        assert!(!play(&mut m, 103, &sounds[19], Category::Voip, false));
        assert!(!play(&mut m, 104, &sounds[19], Category::Ui, false));
    }

    #[test]
    fn a_voice_gets_and_loses_its_place() {
        let mut m = Mixer::new(100, 2, 8);
        play(&mut m, 1, &tone(100, 1, 100, 0.5), Category::Voip, true);
        let mut out = vec![0.0; 2];
        let far = Spatial {
            position: [5000.0, 0.0],
            near: 400.0,
            far: 1000.0,
        };
        m.set_voice_spatial(VoiceId(1), Some(far));
        m.mix(&mut out);
        assert_eq!(out, [0.0, 0.0]);
        let nowhere = Spatial {
            near: f32::NAN,
            ..far
        };
        m.set_voice_spatial(VoiceId(1), Some(nowhere));
        m.set_voice_spatial(VoiceId(1), None);
        m.mix(&mut out);
        assert_eq!(out, [0.5, 0.5]);
    }

    #[test]
    fn mute_and_compression() {
        let mut m = Mixer::new(100, 1, 8);
        m.set_listener(true, false);
        play(&mut m, 1, &tone(100, 1, 10, 0.5), Category::Ui, false);
        let mut out = vec![0.0; 4];
        m.mix(&mut out);
        assert_eq!(out[0], 0.0);
        // Two full-scale sounds: A = 2 → target 0.75 at once.
        let mut m = Mixer::new(100, 1, 8);
        m.set_listener(false, true);
        play(&mut m, 1, &tone(100, 1, 100, 1.0), Category::Ui, false);
        play(&mut m, 2, &tone(100, 1, 100, 1.0), Category::Music, false);
        m.set_gain(Category::Ui, 0.25);
        m.set_gain(Category::Music, 0.25);
        m.mix(&mut out);
        m.mix(&mut out);
        // 16 bits do not quite reach full scale.
        assert!((out[0] - 0.375).abs() < 1e-4, "{}", out[0]);
    }

    #[test]
    fn streams_play_their_blocks_and_end() {
        let (tx, rx) = crossbeam_channel::bounded(4);
        tx.send(vec![0.5; 4]).unwrap();
        tx.send(vec![0.25; 4]).unwrap();
        drop(tx);
        let mut m = Mixer::new(100, 1, 8);
        m.play(PlayRequest {
            id: VoiceId(1),
            source: Source::Stream(StreamSource {
                channels: 1,
                rate: 100,
                blocks: rx,
                played: None,
            }),
            category: Category::Music,
            gain: 1.0,
            looping: false,
            spatial: None,
            pitch: 1.0,
            muffled: false,
        });
        let mut out = vec![0.0; 10];
        m.mix(&mut out);
        assert_eq!(&out[..8], &[0.5, 0.5, 0.5, 0.5, 0.25, 0.25, 0.25, 0.25]);
        assert!(!m.is_playing(VoiceId(1)));
    }

    /// The played-frames counter follows the consumed source frames, also
    /// across blocks, resampling and underruns (the video clock).
    #[test]
    fn streams_count_played_frames() {
        let (tx, rx) = crossbeam_channel::bounded(4);
        tx.send(vec![0.5; 2 * 6]).unwrap();
        let played = Arc::new(AtomicU64::new(0));
        // Output at twice the stream's rate: 2 output frames per source frame.
        let mut m = Mixer::new(200, 2, 8);
        m.play(PlayRequest::plain(
            VoiceId(1),
            Source::Stream(StreamSource {
                channels: 2,
                rate: 100,
                blocks: rx,
                played: Some(Arc::clone(&played)),
            }),
            Category::Video,
            1.0,
            false,
        ));
        let mut out = vec![0.0; 2 * 8];
        m.mix(&mut out);
        assert_eq!(played.load(Ordering::Acquire), 4);
        // Underrun: the 6 frames are used up, nothing new arrives.
        m.mix(&mut out);
        assert_eq!(played.load(Ordering::Acquire), 6);
        m.mix(&mut out);
        assert_eq!(played.load(Ordering::Acquire), 6);
        tx.send(vec![0.5; 2 * 10]).unwrap();
        m.mix(&mut out);
        assert_eq!(played.load(Ordering::Acquire), 10);
    }

    fn positional(
        m: &mut Mixer,
        id: u64,
        sound: &Arc<SoundData>,
        at: [f32; 2],
        range: f32,
    ) -> bool {
        m.play(PlayRequest {
            id: VoiceId(id),
            source: Source::Buffered(Arc::clone(sound)),
            category: Category::Default,
            gain: 1.0,
            looping: true,
            spatial: Some(Spatial {
                position: at,
                near: 0.4 * range,
                far: range,
            }),
            pitch: 1.0,
            muffled: false,
        })
    }

    #[test]
    fn positional_voices_are_attenuated_and_panned() {
        let mut m = Mixer::new(100, 2, 8);
        let sound = tone(100, 1, 100, 0.5);
        // world-audio.md §18 example 1: 600 px right, range 1000 → 0.653.
        positional(&mut m, 1, &sound, [600.0, 0.0], 1000.0);
        let mut out = vec![0.0; 2 * 4];
        m.mix(&mut out);
        let pan = Listener::default().pan([600.0, 0.0]);
        let expected = 0.5 * 0.653;
        assert!((out[1] - expected * pan[1]).abs() < 1e-3, "{out:?}");
        assert!(out[0] < out[1]);
        // Beyond the far distance: silent but still playing.
        m.set_voice_position(VoiceId(1), [5000.0, 0.0]);
        m.mix(&mut out);
        assert_eq!(out[0], 0.0);
        assert!(m.is_playing(VoiceId(1)));
        // The listener moves next to it: full level, centred.
        m.set_listener_position(Listener::new([5000.0, 0.0], 1.0));
        m.mix(&mut out);
        assert!((out[0] - 0.5).abs() < 1e-6 && (out[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn ended_refused_and_stopped_voices_are_reported() {
        let mut m = Mixer::new(100, 1, 1);
        let a = tone(100, 1, 2, 0.1);
        assert!(play(&mut m, 1, &a, Category::Ui, false));
        assert!(!play(&mut m, 2, &a, Category::Ui, false));
        assert_eq!(m.take_ended(), [VoiceId(2)]);
        let mut out = vec![0.0; 10];
        m.mix(&mut out);
        assert_eq!(m.take_ended(), [VoiceId(1)]);
        assert!(play(&mut m, 3, &tone(100, 1, 50, 0.1), Category::Ui, true));
        m.stop(VoiceId(3));
        assert_eq!(m.take_ended(), [VoiceId(3)]);
    }

    #[test]
    fn dispose_fade_takes_a_tenth_of_a_second_per_unit_gain() {
        let mut m = Mixer::new(1000, 1, 8);
        play(&mut m, 1, &tone(1000, 1, 10, 0.5), Category::Default, true);
        m.fade_out(VoiceId(1));
        let mut out = vec![0.0; 90];
        m.mix(&mut out);
        assert!(m.is_playing(VoiceId(1)));
        let mut out = vec![0.0; 20];
        m.mix(&mut out);
        assert!(!m.is_playing(VoiceId(1)));
    }

    #[test]
    fn pitch_doubles_the_speed_and_is_clamped() {
        let mut m = Mixer::new(100, 1, 8);
        m.play(PlayRequest {
            pitch: 2.0,
            ..PlayRequest::plain(
                VoiceId(1),
                Source::Buffered(tone(100, 1, 20, 0.25)),
                Category::Ui,
                1.0,
                false,
            )
        });
        let mut out = vec![0.0; 12];
        m.mix(&mut out);
        assert_eq!(out[9], 0.25);
        assert_eq!(out[10], 0.0);
        assert_eq!(clamp_pitch(10.0), 4.0);
        assert_eq!(clamp_pitch(0.0), 0.25);
    }

    #[test]
    fn muffling_removes_high_frequencies_only() {
        let rate = 8000;
        let samples: Vec<i16> = (0..rate)
            .map(|n| if n % 2 == 0 { 16_384 } else { -16_384 })
            .collect();
        let sound = Arc::new(SoundData {
            channels: 1,
            rate: rate as u32,
            samples,
        });
        let mut m = Mixer::new(rate as u32, 1, 8);
        m.play(PlayRequest {
            muffled: true,
            ..PlayRequest::plain(
                VoiceId(1),
                Source::Buffered(sound),
                Category::Default,
                1.0,
                true,
            )
        });
        let mut out = vec![0.0; 400];
        m.mix(&mut out);
        let peak = out[200..].iter().fold(0.0_f32, |a, s| a.max(s.abs()));
        assert!(peak < 0.01, "{peak}");
        m.set_voice_muffled(VoiceId(1), false);
        m.mix(&mut out);
        let peak = out.iter().fold(0.0_f32, |a, s| a.max(s.abs()));
        assert!((peak - 0.5).abs() < 1e-6);
    }

    /// What a diver hears of the tools in their hands: duller, not silent
    /// (`world-audio.md` §4.5).
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn a_muffled_tool_is_still_heard() {
        let root = std::path::PathBuf::from(
            std::env::var_os("ABYSSAL_GAME_DIR").expect("set ABYSSAL_GAME_DIR"),
        );
        for file in ["WeldingLoop.ogg", "PlasmaCutterLoop.ogg"] {
            let bytes = std::fs::read(root.join("Content/Items/Tools").join(file)).expect(file);
            let sound = Arc::new(crate::decode_ogg(&bytes).expect(file));
            let loudness = |muffled: bool| {
                let mut m = Mixer::new(44_100, 2, 8);
                m.play(PlayRequest {
                    muffled,
                    spatial: Some(Spatial {
                        position: [40.0, 10.0],
                        near: 200.0,
                        far: 500.0,
                    }),
                    ..PlayRequest::plain(
                        VoiceId(1),
                        Source::Buffered(Arc::clone(&sound)),
                        Category::Default,
                        1.0,
                        true,
                    )
                });
                let mut out = vec![0.0; 2 * 44_100 * 3];
                m.mix(&mut out);
                let power = out.iter().map(|v| v * v).sum::<f32>() / out.len() as f32;
                10.0 * power.log10()
            };
            let (clear, dull) = (loudness(false), loudness(true));
            println!("{file}: {clear:.1} dB, muffled {dull:.1} dB");
            assert!(
                (4.0..14.0).contains(&(clear - dull)),
                "{file}: {clear} {dull}"
            );
        }
    }
}
