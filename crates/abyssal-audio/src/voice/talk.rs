// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which parts of what the microphone hears are sent, and as what packets.
//! Rules: `docs/specs/net-voice.md` §3.

use super::{FRAME, RATE, VoiceEncoder};
use crate::engine::AudioError;

/// Milliseconds of a frame.
const FRAME_MS: i32 = (FRAME as u32 * 1000 / RATE) as i32;

/// Whether the player wants to be heard.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Talk {
    /// No.
    #[default]
    Off,
    /// Yes: a key is held.
    On,
    /// When they are louder than this (dB).
    Above(f32),
}

/// What the recording goes by.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TalkControl {
    /// Whether to send.
    pub talk: Talk,
    /// Not over the radio.
    pub local_only: bool,
    /// Volume of the microphone.
    pub gain: f32,
    /// Milliseconds that are still sent after the last wanted frame.
    pub hold_ms: i32,
}

/// The next 20 ms of the player.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Spoken {
    /// The packet; empty for silence.
    pub packet: Vec<u8>,
    /// Not over the radio.
    pub local_only: bool,
    /// The greatest sample, 0–1.
    pub peak: f32,
}

/// Chooses and encodes frames.
#[derive(Debug)]
pub struct Talker {
    encoder: VoiceEncoder,
    /// The frame before, and whether it was sent.
    before: Vec<i16>,
    sent: bool,
    hold: i32,
    local_only: bool,
}

impl Talker {
    /// Nothing has been said yet.
    pub fn new() -> Result<Self, AudioError> {
        Ok(Self {
            encoder: VoiceEncoder::new()?,
            before: vec![0; FRAME],
            sent: true,
            hold: 0,
            local_only: false,
        })
    }

    /// Takes a frame ([`FRAME`] samples, ±1) and gives its packets to `out`. Returns its peak
    /// (0–1).
    pub fn frame(
        &mut self,
        samples: &[f32],
        control: &TalkControl,
        mut out: impl FnMut(Spoken),
    ) -> f32 {
        let full = f32::from(i16::MAX);
        let gain = if control.gain.is_finite() {
            control.gain
        } else {
            1.0
        };
        let frame: Vec<i16> = samples
            .iter()
            .map(|s| (s * gain * full).clamp(-full, full) as i16)
            .collect();
        let peak = frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        let peak = f32::from(peak) / full;
        let wanted = match control.talk {
            Talk::Off => false,
            Talk::On => true,
            Talk::Above(gate) => 20.0 * peak.log10() > gate,
        };
        if control.talk != Talk::Off {
            self.local_only = control.local_only;
        }
        let local_only = self.local_only;
        let mut say = |packet: &[u8]| {
            out(Spoken {
                packet: packet.to_vec(),
                local_only,
                peak,
            });
        };
        if wanted || self.hold > 0 {
            if !self.sent {
                // The beginning of the first sound.
                say(self.encoder.encode(&self.before));
            }
            say(self.encoder.encode(&frame));
            self.hold -= FRAME_MS;
            if wanted {
                self.hold = control.hold_ms;
            }
            self.sent = true;
        } else {
            say(&[]);
            self.hold = 0;
            self.sent = false;
        }
        self.before = frame;
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level: f32) -> Vec<f32> {
        (0..FRAME)
            .map(|i| level * (std::f32::consts::TAU * 400.0 * i as f32 / RATE as f32).sin())
            .collect()
    }

    fn control(talk: Talk) -> TalkControl {
        TalkControl {
            talk,
            local_only: false,
            gain: 1.0,
            hold_ms: 200,
        }
    }

    /// How many packets with and without voice a frame gives.
    fn count(t: &mut Talker, level: f32, c: &TalkControl) -> (usize, usize) {
        let (mut voice, mut silence) = (0, 0);
        t.frame(&tone(level), c, |s| {
            if s.packet.is_empty() {
                silence += 1;
            } else {
                voice += 1;
            }
        });
        (voice, silence)
    }

    #[test]
    fn a_key_opens_with_the_frame_before_and_closes_late() {
        let mut t = Talker::new().unwrap();
        let (off, on) = (control(Talk::Off), control(Talk::On));
        assert_eq!(count(&mut t, 0.3, &off), (0, 1));
        assert_eq!(count(&mut t, 0.3, &on), (2, 0), "with the one before");
        assert_eq!(count(&mut t, 0.3, &on), (1, 0));
        for n in 0..10 {
            assert_eq!(count(&mut t, 0.3, &off), (1, 0), "held for {n}");
        }
        assert_eq!(count(&mut t, 0.3, &off), (0, 1));
        assert_eq!(count(&mut t, 0.3, &on), (2, 0));
    }

    #[test]
    fn without_hold_time_the_end_is_sharp() {
        let mut t = Talker::new().unwrap();
        let sharp = |talk| TalkControl {
            hold_ms: 0,
            ..control(talk)
        };
        assert_eq!(
            count(&mut t, 0.3, &sharp(Talk::On)),
            (1, 0),
            "nothing before"
        );
        assert_eq!(count(&mut t, 0.3, &sharp(Talk::Off)), (0, 1));
    }

    #[test]
    fn the_gate_opens_above_its_level_after_the_gain() {
        let gate = TalkControl {
            hold_ms: 0,
            ..control(Talk::Above(-20.0))
        };
        let mut t = Talker::new().unwrap();
        assert_eq!(count(&mut t, 0.05, &gate), (0, 1));
        assert_eq!(count(&mut t, 0.2, &gate), (2, 0));
        let louder = TalkControl { gain: 5.0, ..gate };
        assert_eq!(count(&mut t, 0.05, &louder), (1, 0));
        assert_eq!(count(&mut t, 0.0, &louder), (0, 1), "digital silence");
        // The default gate of 0 dB lets nothing through, not even full scale.
        let shut = TalkControl {
            talk: Talk::Above(0.0),
            gain: 50.0,
            ..gate
        };
        assert_eq!(count(&mut t, 1.0, &shut), (0, 1));
    }

    #[test]
    fn the_peak_counts_the_gain_and_clips() {
        let mut t = Talker::new().unwrap();
        let mut c = control(Talk::Off);
        c.gain = 2.0;
        let peak = t.frame(&tone(0.25), &c, |_| {});
        assert!((peak - 0.5).abs() < 0.01, "{peak}");
        assert_eq!(t.frame(&tone(0.9), &c, |_| {}), 1.0);
        c.gain = f32::NAN;
        assert!((t.frame(&tone(0.25), &c, |_| {}) - 0.25).abs() < 0.01);
    }

    #[test]
    fn local_only_lasts_until_the_next_words() {
        let mut t = Talker::new().unwrap();
        let mut said = Vec::new();
        for (talk, local_only) in [
            (Talk::On, true),
            (Talk::Off, false),
            (Talk::On, false),
            (Talk::Off, true),
        ] {
            let c = TalkControl {
                local_only,
                ..control(talk)
            };
            t.frame(&tone(0.3), &c, |s| said.push(s.local_only));
        }
        assert_eq!(said, [true, true, false, false]);
    }
}
