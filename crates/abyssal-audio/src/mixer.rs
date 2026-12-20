// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The mixer: plays decoded or streamed sounds into an interleaved output
//! buffer. Gain chain, pool limits and the listener gain (focus mute,
//! dynamic range compression) follow `docs/specs/audio.md` §3.2, §3.4, §7.1;
//! resampling is linear interpolation (§8.2: OpenAL's resampler cannot be
//! matched). Pure computation, so it is tested without a sound card.

use std::sync::Arc;

use crossbeam_channel::Receiver;

use crate::decode::SoundData;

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
}

/// Where a voice's samples come from.
#[derive(Debug)]
pub enum Source {
    /// A whole decoded sound (shared between voices).
    Buffered(Arc<SoundData>),
    /// A stream (music).
    Stream(StreamSource),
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
}

#[derive(Debug)]
struct StreamState {
    source: StreamSource,
    block: Vec<f32>,
    ended: bool,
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
}

/// Most buffered instances of one sound at once (`audio.md` §4.2).
pub const MAX_PER_SOUND: usize = 5;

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
        }
    }

    /// Starts a sound. Refused (silently) when the pool is full or the
    /// sound already plays five times; nothing is ever cut off (§7.1).
    pub fn play(&mut self, request: PlayRequest) -> bool {
        if self.voices.len() >= self.max_voices {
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
            })),
        };
        self.voices.push(Voice {
            id: request.id,
            source,
            category: request.category,
            gain: request.gain.max(0.0),
            fade: None,
            stop_after_fade: false,
            looping: request.looping,
            pos: 0.0,
            done: false,
        });
        true
    }

    /// Stops a sound at once.
    pub fn stop(&mut self, id: VoiceId) {
        self.voices.retain(|v| v.id != id);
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
        for v in &mut self.voices {
            let category = gains[v.category.index()];
            let peak = mix_voice(v, out, channels, rate, category);
            amplitude += peak;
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

/// Adds one voice to `out`; returns its peak × channel gain for the
/// compression estimate.
fn mix_voice(v: &mut Voice, out: &mut [f32], channels: usize, rate: f64, category: f32) -> f32 {
    let mut peak = 0.0_f32;
    for frame in out.chunks_mut(channels) {
        let Some((sample, src_channels)) = next_frame(v, rate) else {
            v.done = true;
            break;
        };
        // Gain chain: channel gain × category, clamped to [0, 1] (§3.2).
        let gain = (v.gain * category).clamp(0.0, 1.0);
        for (c, out) in frame.iter_mut().enumerate().take(2) {
            let s = sample[c.min(src_channels - 1)];
            peak = peak.max(s.abs() * v.gain);
            *out += s * gain;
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
                sound.samples[frame * src_channels + c.min(src_channels - 1)]
            };
            let s = [0, 1].map(|c| at(i, c) + (at(next, c) - at(i, c)) * t);
            v.pos += f64::from(sound.rate) / rate;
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
            samples: vec![value; frames * usize::from(channels)],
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
        assert!((out[0] - 0.375).abs() < 1e-6, "{}", out[0]);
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
            }),
            category: Category::Music,
            gain: 1.0,
            looping: false,
        });
        let mut out = vec![0.0; 10];
        m.mix(&mut out);
        assert_eq!(&out[..8], &[0.5, 0.5, 0.5, 0.5, 0.25, 0.25, 0.25, 0.25]);
        assert!(!m.is_playing(VoiceId(1)));
    }
}
