// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's side of voice chat: what the clients have said last, when it is passed on, and how
//! loud it is for the monsters around.
//!
//! Rules: `docs/specs/net-voice.md` §4.2, §4.3, §5.1.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use opus_pure::OpusDecoder;

use super::{FRAME, Heard, RATE, SEND_INTERVAL, VoiceWindow};
use crate::ids::is_newer;

/// Seconds after the last window when a speaker counts as silent.
const SILENT_AFTER: f64 = 1.0;

/// Tells how loud packets are.
struct Meter {
    decoder: Option<OpusDecoder>,
    samples: Vec<i16>,
}

impl Meter {
    fn new() -> Self {
        Self {
            decoder: OpusDecoder::new(RATE as i32, 1).ok(),
            samples: vec![0; FRAME],
        }
    }

    /// The greatest sample of a packet, 0–1; 0 for one that cannot be decoded.
    fn peak(&mut self, packet: &[u8]) -> f32 {
        let Some(decoder) = &mut self.decoder else {
            return 0.0;
        };
        let samples = &mut self.samples;
        // Whatever a client sends, the server lives on.
        let decoded = catch_unwind(AssertUnwindSafe(|| {
            decoder.decode_s16(packet, FRAME, samples).unwrap_or(0)
        }));
        let Ok(count) = decoded else {
            *self = Self::new();
            return 0.0;
        };
        let peak = self.samples.iter().take(count).map(|s| s.unsigned_abs());
        (f32::from(peak.max().unwrap_or(0)) / f32::from(i16::MAX)).min(1.0)
    }
}

struct Speaker {
    heard: Heard,
    /// It has not been passed on yet.
    fresh: bool,
    next: f64,
    meter: Meter,
    loudness: f32,
}

/// What the clients of a server say.
#[derive(Default)]
pub struct Relay {
    speakers: BTreeMap<u8, Speaker>,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay")
            .field("speakers", &self.speakers.keys())
            .finish()
    }
}

impl Relay {
    /// Takes a window of a client.
    pub fn take(&mut self, speaker: u8, window: VoiceWindow, now: f64) {
        let s = self.speakers.entry(speaker).or_insert_with(|| Speaker {
            heard: Heard::default(),
            fresh: false,
            next: 0.0,
            meter: Meter::new(),
            loudness: 0.0,
        });
        let before = s.heard.at().map(|_| s.heard.window().newest);
        if !s.heard.take(window, now) {
            return;
        }
        s.fresh = true;
        let window = s.heard.window();
        let mut number = window.oldest();
        s.loudness = 0.0;
        for _ in 0..super::WINDOW {
            let new = before.is_none_or(|b| is_newer(number, b));
            if let Some(packet) = window.packet(number).filter(|p| new && !p.is_empty()) {
                s.loudness = s.loudness.max(s.meter.peak(packet));
            }
            number = number.wrapping_add(1);
        }
    }

    /// The speakers whose words are to be passed on now, with the words.
    pub fn due(&mut self, now: f64) -> impl Iterator<Item = (u8, &VoiceWindow)> {
        self.speakers.iter_mut().filter_map(move |(id, s)| {
            if !s.fresh || now < s.next {
                return None;
            }
            s.fresh = false;
            s.next = now + SEND_INTERVAL;
            Some((*id, s.heard.window()))
        })
    }

    /// How loud each speaker is now, 0–1.
    pub fn loudness(&self, now: f64) -> impl Iterator<Item = (u8, f32)> {
        self.speakers.iter().map(move |(id, s)| {
            let talks = s.heard.at().is_some_and(|at| now - at <= SILENT_AFTER);
            (*id, if talks { s.loudness } else { 0.0 })
        })
    }

    /// Forgets a client that has gone.
    pub fn forget(&mut self, speaker: u8) {
        self.speakers.remove(&speaker);
    }
}

#[cfg(test)]
mod tests {
    use opus_pure::{Application, OpusEncoder};

    use super::*;

    fn tone(level: f32) -> Vec<Vec<u8>> {
        let mut encoder = OpusEncoder::new(RATE as i32, 1, Application::Voip).unwrap();
        encoder.bitrate_bps = 16_000;
        (0..10)
            .map(|n| {
                let pcm: Vec<f32> = (0..FRAME)
                    .map(|i| {
                        let t = (n * FRAME + i) as f32 / RATE as f32;
                        level * (std::f32::consts::TAU * 300.0 * t).sin()
                    })
                    .collect();
                let mut packet = vec![0; crate::voice::MAX_PACKET];
                let len = encoder.encode(&pcm, FRAME, &mut packet).unwrap();
                packet.truncate(len);
                packet
            })
            .collect()
    }

    #[test]
    fn a_window_is_passed_on_once_and_not_too_often() {
        let mut relay = Relay::default();
        let mut w = VoiceWindow::default();
        w.push(&[1, 2, 3]);
        relay.take(4, w.clone(), 1.0);
        assert_eq!(relay.due(1.0).map(|d| d.0).collect::<Vec<_>>(), [4]);
        assert_eq!(relay.due(2.0).count(), 0, "nothing new");
        w.push(&[4]);
        relay.take(4, w.clone(), 2.0);
        assert_eq!(relay.due(2.0).count(), 1);
        w.push(&[5]);
        relay.take(4, w.clone(), 2.01);
        assert_eq!(relay.due(2.01).count(), 0, "too soon");
        let due: Vec<_> = relay.due(2.021).map(|(_, w)| w.clone()).collect();
        assert_eq!(due, [w.clone()]);
        relay.take(4, w, 3.0);
        assert_eq!(relay.due(3.0).count(), 0, "a repeated window");
        relay.forget(4);
        assert_eq!(relay.loudness(3.0).count(), 0);
    }

    #[test]
    fn loudness_follows_the_voice() {
        let level_of = |relay: &Relay, now| relay.loudness(now).next().map(|l| l.1).unwrap();
        for level in [0.1_f32, 0.6] {
            let mut relay = Relay::default();
            let mut w = VoiceWindow::default();
            for (n, packet) in tone(level).iter().enumerate() {
                w.push(packet);
                relay.take(1, w.clone(), 1.0 + n as f64 * 0.02);
            }
            let heard = level_of(&relay, 1.2);
            assert!((heard / level - 1.0).abs() < 0.35, "{level}: {heard}");
            assert_eq!(level_of(&relay, 3.0), 0.0, "nothing has come for long");
            w.push(&[]);
            relay.take(1, w.clone(), 1.22);
            assert_eq!(level_of(&relay, 1.22), 0.0, "only silence is new");
        }
    }

    #[test]
    fn rubbish_is_silent() {
        let mut relay = Relay::default();
        let mut w = VoiceWindow::default();
        let mut rng = fastrand::Rng::with_seed(3);
        for n in 0..3000 {
            let rubbish: Vec<u8> = (0..rng.usize(1..200)).map(|_| rng.u8(..)).collect();
            w.push(&rubbish);
            relay.take(1, w.clone(), f64::from(n));
        }
        assert!(relay.loudness(3000.0).all(|l| (0.0..=1.0).contains(&l.1)));
    }
}
