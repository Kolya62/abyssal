// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Voice chat for `cargo xtask net-play`: says a computed tone and tells what is heard of the others.
//! Uses neither a microphone nor the sound output.

use std::collections::BTreeMap;

use abyssal_audio::voice::{FRAME, RATE, VoiceDecoder, VoiceEncoder};
use abyssal_net::client_session::ClientSession;
use abyssal_net::transport::Datagram;
use abyssal_net::voice::{SpokenVoice, VoiceReader};
use anyhow::{Result, anyhow, bail};

/// Seconds of a tone, and as long a pause after it.
const TURN: f64 = 2.0;
/// Hz and peak of the tone.
const TONE: f32 = 300.0;
const LEVEL: f32 = 0.5;

/// What has come of a speaker since the last report.
struct Heard {
    reader: VoiceReader,
    decoder: VoiceDecoder,
    messages: usize,
    frames: usize,
    broken: usize,
    peak: f32,
    /// Upward zero crossings: the pitch.
    waves: usize,
    before: f32,
    last: (f32, bool),
}

/// The voice of the walker.
pub struct Voice {
    talk: bool,
    encoder: VoiceEncoder,
    next: f64,
    sample: usize,
    said: usize,
    heard: BTreeMap<u8, Heard>,
}

impl Voice {
    /// `how`: `talk` or `listen`.
    pub fn new(how: &str) -> Result<Self> {
        let talk = match how {
            "talk" => true,
            "listen" => false,
            other => bail!("--voice is talk or listen, not {other}"),
        };
        Ok(Self {
            talk,
            encoder: VoiceEncoder::new().map_err(|e| anyhow!(e))?,
            next: 0.0,
            sample: 0,
            said: 0,
            heard: BTreeMap::new(),
        })
    }

    /// Says what is due.
    pub fn speak<S: Datagram>(&mut self, session: &mut ClientSession<S>, now: f64) {
        if self.next == 0.0 {
            self.next = now;
        }
        while self.next <= now {
            let speaks = self.talk && self.next % (2.0 * TURN) < TURN;
            self.next += FRAME as f64 / f64::from(RATE);
            if !speaks {
                session.speak(&[], false);
                continue;
            }
            let frame: Vec<i16> = (self.sample..self.sample + FRAME)
                .map(|i| {
                    let turn = std::f32::consts::TAU * TONE * i as f32 / RATE as f32;
                    (turn.sin() * LEVEL * f32::from(i16::MAX)) as i16
                })
                .collect();
            // Whole waves in a second: the count may start over.
            self.sample = (self.sample + FRAME) % RATE as usize;
            self.said += 1;
            session.speak(self.encoder.encode(&frame), false);
        }
    }

    /// Takes what somebody says.
    pub fn hear(&mut self, voice: SpokenVoice) -> Result<()> {
        let window = voice.window;
        let known = match self.heard.entry(voice.speaker) {
            std::collections::btree_map::Entry::Occupied(e) => {
                let known = e.into_mut();
                known.reader.take(window);
                known
            }
            std::collections::btree_map::Entry::Vacant(e) => e.insert(Heard {
                reader: VoiceReader::new(window),
                decoder: VoiceDecoder::new().map_err(|e| anyhow!(e))?,
                messages: 0,
                frames: 0,
                broken: 0,
                peak: 0.0,
                waves: 0,
                before: 0.0,
                last: (0.0, false),
            }),
        };
        known.messages += 1;
        known.last = (voice.distance, voice.radio);
        // Finding its place costs the reader one turn.
        for _ in 0..=abyssal_net::voice::WINDOW {
            let Some(packet) = known.reader.next_packet() else {
                continue;
            };
            let Some(samples) = known.decoder.decode(packet) else {
                known.broken += 1;
                continue;
            };
            known.frames += 1;
            for s in samples {
                known.peak = known.peak.max(s.abs());
                known.waves += usize::from(known.before < 0.0 && s >= 0.0);
                known.before = s;
            }
        }
        Ok(())
    }

    /// What was said and heard since the last report.
    pub fn report(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.said > 0 {
            lines.push(format!("voice: {} packets said", self.said));
            self.said = 0;
        }
        for (id, h) in &mut self.heard {
            if h.messages > 0 {
                let seconds = (h.frames * FRAME) as f32 / RATE as f32;
                lines.push(format!(
                    "voice of {id}: {} messages, {} frames ({} broken), peak {:.2}, {:.0} Hz, \
                     distance {:.3}{}",
                    h.messages,
                    h.frames,
                    h.broken,
                    h.peak,
                    h.waves as f32 / seconds.max(0.02),
                    h.last.0,
                    if h.last.1 { " by radio" } else { "" }
                ));
            }
            (h.messages, h.frames, h.broken, h.peak, h.waves) = (0, 0, 0, 0.0, 0);
        }
        lines
    }
}
