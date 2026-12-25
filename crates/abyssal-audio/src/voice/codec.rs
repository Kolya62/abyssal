// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Opus with the settings of the original's voice chat.
//! Rules: `docs/specs/net-voice.md` §1.

use std::panic::{AssertUnwindSafe, catch_unwind};

use opus_pure::{Application, OpusDecoder, OpusEncoder, Signal};

use super::{BITRATE, FRAME, MAX_PACKET, RATE};
use crate::engine::AudioError;

fn failed(e: impl std::fmt::Display) -> AudioError {
    AudioError::Stream(format!("Opus: {e}"))
}

/// Makes packets.
#[derive(Debug)]
pub struct VoiceEncoder {
    opus: OpusEncoder,
    packet: [u8; MAX_PACKET],
}

impl VoiceEncoder {
    /// A new encoder.
    pub fn new() -> Result<Self, AudioError> {
        let mut opus = OpusEncoder::new(RATE as i32, 1, Application::Voip).map_err(failed)?;
        opus.bitrate_bps = BITRATE;
        opus.signal_type = Some(Signal::Voice);
        Ok(Self {
            opus,
            packet: [0; MAX_PACKET],
        })
    }

    /// The packet of a frame ([`FRAME`] samples); empty if it cannot be encoded.
    pub fn encode(&mut self, frame: &[i16]) -> &[u8] {
        // The room given is the limit the encoder keeps to.
        match self.opus.encode_s16(frame, FRAME, &mut self.packet) {
            Ok(len) => self.packet.get(..len).unwrap_or_default(),
            Err(e) => {
                tracing::debug!("a voice frame cannot be encoded: {e}");
                &[]
            }
        }
    }
}

/// Turns packets back into sound.
#[derive(Debug)]
pub struct VoiceDecoder {
    opus: OpusDecoder,
    samples: Vec<i16>,
}

impl VoiceDecoder {
    /// A new decoder.
    pub fn new() -> Result<Self, AudioError> {
        Ok(Self {
            opus: OpusDecoder::new(RATE as i32, 1).map_err(failed)?,
            samples: vec![0; FRAME],
        })
    }

    /// The samples (±1) of a packet, at most [`FRAME`]; `None` if it is broken.
    pub fn decode(&mut self, packet: &[u8]) -> Option<Vec<f32>> {
        let samples = &mut self.samples;
        // Packets are made by strangers: whatever is in them, the others stay audible.
        let decoded = catch_unwind(AssertUnwindSafe(|| {
            self.opus.decode_s16(packet, FRAME, samples)
        }));
        match decoded {
            Ok(Ok(count)) => {
                let samples = self.samples.iter().take(count);
                Some(samples.map(|s| f32::from(*s) / 32_768.0).collect())
            }
            Ok(Err(e)) => {
                tracing::debug!("a broken voice packet: {e}");
                None
            }
            Err(_) => {
                if let Ok(new) = Self::new() {
                    *self = new;
                }
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like a vowel: a fundamental with overtones that comes and goes.
    fn vowel(frames: usize) -> Vec<i16> {
        (0..frames * FRAME)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let loud = 0.5 + 0.5 * (std::f32::consts::TAU * 3.0 * t).sin();
                let tone: f32 = (1..8)
                    .map(|k| (std::f32::consts::TAU * 140.0 * k as f32 * t).sin() / k as f32)
                    .sum();
                (tone * loud * 9000.0) as i16
            })
            .collect()
    }

    fn power(samples: &[f32], frequency: f32) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in samples.iter().enumerate() {
            let a = std::f32::consts::TAU * frequency * i as f32 / RATE as f32;
            re += s * a.cos();
            im += s * a.sin();
        }
        (re.hypot(im) / samples.len() as f32) * 2.0
    }

    #[test]
    fn speech_survives_in_small_packets() {
        let mut encoder = VoiceEncoder::new().unwrap();
        let mut decoder = VoiceDecoder::new().unwrap();
        let (mut sound, mut bytes) = (Vec::new(), 0);
        for frame in vowel(100).chunks(FRAME) {
            let packet = encoder.encode(frame).to_vec();
            assert!((1..=MAX_PACKET).contains(&packet.len()), "{}", packet.len());
            bytes += packet.len();
            let samples = decoder.decode(&packet).unwrap();
            assert_eq!(samples.len(), FRAME);
            sound.extend(samples);
        }
        let rate = bytes * 8 / 2;
        assert!((8_000..=16_000).contains(&rate), "{rate} bit/s");
        let sound = &sound[RATE as usize / 2..];
        let rms = |s: &[f32]| (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
        let spoken: Vec<f32> = vowel(100)
            .iter()
            .map(|s| f32::from(*s) / 32_768.0)
            .collect();
        let level = rms(sound) / rms(&spoken[RATE as usize / 2..]);
        assert!((0.9..1.1).contains(&level), "{level} times as loud");
        let (tone, beside) = (power(sound, 140.0), power(sound, 95.0));
        assert!(tone > 0.05 && tone > 5.0 * beside, "{tone} {beside}");
    }

    /// The loudest and richest thing a microphone can give still fits.
    #[test]
    fn noise_fits_too() {
        let mut encoder = VoiceEncoder::new().unwrap();
        let mut rng = fastrand::Rng::with_seed(5);
        for _ in 0..200 {
            let frame: Vec<i16> = (0..FRAME).map(|_| rng.i16(..)).collect();
            let len = encoder.encode(&frame).len();
            assert!((1..=MAX_PACKET).contains(&len), "{len}");
        }
    }

    #[test]
    fn broken_packets_are_refused_and_do_no_harm() {
        let mut decoder = VoiceDecoder::new().unwrap();
        let mut rng = fastrand::Rng::with_seed(9);
        for _ in 0..2000 {
            let packet: Vec<u8> = (0..rng.usize(1..255)).map(|_| rng.u8(..)).collect();
            if let Some(samples) = decoder.decode(&packet) {
                assert!(samples.len() <= FRAME && samples.iter().all(|s| s.abs() <= 1.0));
            }
        }
        let mut encoder = VoiceEncoder::new().unwrap();
        let packet = encoder.encode(&vowel(1)).to_vec();
        assert_eq!(decoder.decode(&packet).map(|s| s.len()), Some(FRAME));
    }
}
