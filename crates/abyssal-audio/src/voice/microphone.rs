// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The recording thread: opens the microphone, brings its sound to the rate of voice chat and turns
//! it into packets.
//! Rules: `docs/specs/net-voice.md` §3.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use crossbeam_channel::{Receiver, Sender, select};

use super::{FRAME, RATE, Resampler, Spoken, TalkControl, Talker};
use crate::capture::{Input, SILENCE_DB, open_input};
use crate::engine::AudioError;

/// Blocks that may wait for the thread; more are dropped (it has hung for more than a second).
const WAITING_BLOCKS: usize = 64;

/// How the microphone is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophoneState {
    /// The device is being opened.
    Opening,
    /// It records.
    On,
    /// There is no device, or none works.
    Failed,
}

#[derive(Debug)]
struct Shared {
    state: AtomicU8,
    level: AtomicU32,
}

impl Shared {
    fn set(&self, state: MicrophoneState) {
        self.state.store(state as u8, Ordering::Release);
    }
}

/// Turns blocks of sound into packets: the thread's work without the device.
struct Recorder {
    resampler: Resampler,
    /// Converted samples that do not make a frame yet.
    waiting: Vec<f32>,
    talker: Talker,
    control: TalkControl,
    controls: Receiver<TalkControl>,
    spoken: Sender<Spoken>,
}

impl Recorder {
    /// Takes a block; `level` hears of the peak of every frame.
    fn block(&mut self, samples: &[f32], mut level: impl FnMut(f32)) {
        self.resampler.process(samples, &mut self.waiting);
        let (frames, rest) = self.waiting.as_chunks::<FRAME>();
        let whole = self.waiting.len() - rest.len();
        for frame in frames {
            // The newest order counts.
            if let Some(control) = self.controls.try_iter().last() {
                self.control = control;
            }
            let spoken = &self.spoken;
            let peak = self.talker.frame(frame, &self.control, |s| {
                // Nobody listens any more when the game is being left.
                let _ = spoken.send(s);
            });
            level(peak);
        }
        self.waiting.drain(..whole);
    }
}

/// The microphone of voice chat, on a thread of its own. Dropping it closes the device.
#[derive(Debug)]
pub struct Microphone {
    shared: Arc<Shared>,
    controls: Sender<TalkControl>,
    control: TalkControl,
    spoken: Receiver<Spoken>,
    stop: Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Microphone {
    /// Starts opening the named device, or the default one. Returns at once: [`Self::state`] tells
    /// how it went.
    pub fn start(device: Option<&str>) -> Result<Self, AudioError> {
        let shared = Arc::new(Shared {
            state: AtomicU8::new(MicrophoneState::Opening as u8),
            level: AtomicU32::new(SILENCE_DB.to_bits()),
        });
        let (controls, controls_in) = crossbeam_channel::unbounded();
        let (spoken_out, spoken) = crossbeam_channel::unbounded();
        let (stop, stopped) = crossbeam_channel::bounded(1);
        let control = TalkControl::default();
        let recorder = Recorder {
            resampler: Resampler::new(RATE, RATE),
            waiting: Vec::with_capacity(2 * FRAME),
            talker: Talker::new()?,
            control,
            controls: controls_in,
            spoken: spoken_out,
        };
        let (told, device) = (Arc::clone(&shared), device.map(str::to_owned));
        let thread = std::thread::Builder::new()
            .name("voice-in".to_owned())
            .spawn(move || record(device.as_deref(), recorder, &told, &stopped))
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        Ok(Self {
            shared,
            controls,
            control,
            spoken,
            stop,
            thread: Some(thread),
        })
    }

    /// How it is doing.
    #[must_use]
    pub fn state(&self) -> MicrophoneState {
        match self.shared.state.load(Ordering::Acquire) {
            0 => MicrophoneState::Opening,
            1 => MicrophoneState::On,
            _ => MicrophoneState::Failed,
        }
    }

    /// The level of the last frame in dB, with the volume of the microphone.
    #[must_use]
    pub fn level_db(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    /// Says what to send from now on.
    pub fn control(&mut self, control: TalkControl) {
        if self.control != control {
            self.control = control;
            // The thread has ended if there is no device.
            let _ = self.controls.send(control);
        }
    }

    /// What has been said since the last call, 20 ms each.
    pub fn spoken(&self) -> impl Iterator<Item = Spoken> {
        self.spoken.try_iter()
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
        // The device may take its time to close, and nobody has to wait for it.
        drop(self.thread.take());
    }
}

/// The thread: records until it is stopped or no device is left.
fn record(device: Option<&str>, mut recorder: Recorder, shared: &Shared, stopped: &Receiver<()>) {
    let mut wanted = device;
    loop {
        let (blocks_in, blocks) = crossbeam_channel::bounded(WAITING_BLOCKS);
        let (lost_in, lost) = crossbeam_channel::bounded(1);
        let open = |name: Option<&str>| {
            let (blocks, lost) = (blocks_in.clone(), lost_in.clone());
            open_input(
                name,
                move |b: &[f32]| {
                    let _ = blocks.try_send(b.to_vec());
                },
                move || {
                    let _ = lost.try_send(());
                },
            )
        };
        let input = open(wanted).or_else(|e| {
            if wanted.is_none() {
                return Err(e);
            }
            tracing::warn!("microphone {wanted:?}: {e}; using the default one");
            open(None)
        });
        let Input {
            stream,
            device,
            rate,
        } = match input {
            Ok(input) => input,
            Err(e) => {
                tracing::warn!("microphone: {e}");
                shared.set(MicrophoneState::Failed);
                return;
            }
        };
        tracing::info!("microphone: {device} ({rate} Hz)");
        recorder.resampler = Resampler::new(rate, RATE);
        recorder.waiting.clear();
        shared.set(MicrophoneState::On);
        let level = |peak: f32| {
            let db = (20.0 * peak.log10()).clamp(SILENCE_DB, 0.0);
            shared.level.store(db.to_bits(), Ordering::Relaxed);
        };
        loop {
            select! {
                recv(blocks) -> block => match block {
                    Ok(block) => recorder.block(&block, level),
                    Err(_) => return,
                },
                recv(lost) -> _ => break,
                recv(stopped) -> _ => return,
            }
        }
        // The device is gone: the default one takes over.
        drop(stream);
        wanted = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{Talk, VoiceDecoder};

    /// Two seconds of a 44.1 kHz microphone in odd blocks, the key held in the second half.
    #[test]
    fn a_recording_becomes_packets_of_the_right_sound() {
        let (controls, controls_in) = crossbeam_channel::unbounded();
        let (spoken_out, spoken) = crossbeam_channel::unbounded();
        let from = 44_100;
        let mut recorder = Recorder {
            resampler: Resampler::new(from, RATE),
            waiting: Vec::new(),
            talker: Talker::new().unwrap(),
            control: TalkControl::default(),
            controls: controls_in,
            spoken: spoken_out,
        };
        let sound: Vec<f32> = (0..2 * from)
            .map(|i| 0.4 * (std::f32::consts::TAU * 300.0 * i as f32 / from as f32).sin())
            .collect();
        let (mut peaks, mut taken) = (Vec::new(), 0);
        for block in sound.chunks(700) {
            if taken >= from as usize && peaks.len() < 55 {
                controls
                    .send(TalkControl {
                        talk: Talk::On,
                        gain: 1.0,
                        ..TalkControl::default()
                    })
                    .unwrap();
            }
            taken += block.len();
            recorder.block(block, |p| peaks.push(p));
        }
        assert!((98..=100).contains(&peaks.len()), "{}", peaks.len());
        assert_eq!(peaks[20], 0.0, "the volume was 0");
        assert!((peaks[80] - 0.4).abs() < 0.01, "{}", peaks[80]);
        let said: Vec<Spoken> = spoken.try_iter().collect();
        let first = said.iter().position(|s| !s.packet.is_empty()).unwrap();
        assert!((48..=52).contains(&first), "{first}");
        assert!(said[first..].iter().all(|s| !s.packet.is_empty()));
        let mut decoder = VoiceDecoder::new().unwrap();
        let heard: Vec<f32> = said[first + 10..]
            .iter()
            .flat_map(|s| decoder.decode(&s.packet).unwrap())
            .collect();
        let crossings = heard.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        let pitch = crossings.count() as f32 * RATE as f32 / heard.len() as f32;
        assert!((pitch - 300.0).abs() < 8.0, "{pitch} Hz");
    }
}
