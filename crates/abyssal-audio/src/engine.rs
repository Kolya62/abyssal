// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The audio engine: an output stream on its own thread whose callback runs
//! the mixer. Other threads send commands through a channel; nothing blocks
//! the callback. A lost device is replaced by the default one.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use crossbeam_channel::{Receiver, Sender};

use crate::decode::{SoundData, spawn_stream};
use crate::mixer::{Category, Mixer, PlayRequest, Source, VoiceId};

/// Sources of the `Default` pool (`audio.md` §7.1).
const MAX_VOICES: usize = 32;

/// Starting the audio output failed.
#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    /// No output device exists.
    #[error("no audio output device")]
    NoDevice,
    /// The device refused the stream.
    #[error("audio output: {0}")]
    Stream(String),
}

enum Command {
    Play(PlayRequest),
    Stop(VoiceId),
    Fade(VoiceId, f32, f32, bool),
    VoiceGain(VoiceId, f32),
    Gain(Category, f32),
    Listener(bool, bool),
}

enum Control {
    Shutdown,
    Lost,
}

/// Names of the output devices, the default device first.
pub fn output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default = host.default_output_device().map(|d| d.to_string());
    let mut names: Vec<String> = host
        .output_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    if let Some(d) = default {
        names.retain(|n| *n != d);
        names.insert(0, d);
    }
    names
}

/// A stream's decode position and whether decoding has ended.
type StreamProgress = (Arc<AtomicU64>, Arc<std::sync::atomic::AtomicBool>);

/// Names of the capture devices, the default device first.
pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let default = host.default_input_device().map(|d| d.to_string());
    let mut names: Vec<String> = host
        .input_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    if let Some(d) = default {
        names.retain(|n| *n != d);
        names.insert(0, d);
    }
    names
}

/// A running audio output.
pub struct AudioEngine {
    commands: Sender<Command>,
    control: Sender<Control>,
    next_id: AtomicU64,
    device: String,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Decode positions of streams (frames).
    positions: Mutex<HashMap<VoiceId, StreamProgress>>,
}

impl std::fmt::Debug for AudioEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEngine")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

fn pick_device(host: &cpal::Host, name: Option<&str>) -> Option<cpal::Device> {
    let wanted = name.filter(|n| !n.is_empty()).and_then(|n| {
        host.output_devices()
            .ok()?
            .find(|d| d.to_string().eq_ignore_ascii_case(n))
    });
    if wanted.is_none() && name.is_some_and(|n| !n.is_empty()) {
        tracing::warn!("audio device {name:?} not found; using the default device");
    }
    wanted.or_else(|| host.default_output_device())
}

fn build_stream(
    device: &cpal::Device,
    commands: Receiver<Command>,
    control: Sender<Control>,
) -> Result<cpal::Stream, AudioError> {
    let config = device
        .default_output_config()
        .map_err(|e| AudioError::Stream(e.to_string()))?;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    match format {
        SampleFormat::F32 => run::<f32>(device, config, commands, control),
        SampleFormat::I16 => run::<i16>(device, config, commands, control),
        SampleFormat::U16 => run::<u16>(device, config, commands, control),
        SampleFormat::I32 => run::<i32>(device, config, commands, control),
        other => Err(AudioError::Stream(format!(
            "unsupported sample format {other}"
        ))),
    }
}

fn run<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    commands: Receiver<Command>,
    control: Sender<Control>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    let mut mixer = Mixer::new(config.sample_rate, config.channels, MAX_VOICES);
    let mut scratch: Vec<f32> = Vec::new();
    tracing::info!(
        "audio output: {} ({} Hz, {} channels)",
        device,
        config.sample_rate,
        config.channels
    );
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                while let Ok(command) = commands.try_recv() {
                    match command {
                        Command::Play(r) => {
                            mixer.play(r);
                        }
                        Command::Stop(id) => mixer.stop(id),
                        Command::Fade(id, gain, secs, stop) => mixer.fade(id, gain, secs, stop),
                        Command::VoiceGain(id, gain) => mixer.set_voice_gain(id, gain),
                        Command::Gain(c, g) => mixer.set_gain(c, g),
                        Command::Listener(mute, compression) => {
                            mixer.set_listener(mute, compression);
                        }
                    }
                }
                scratch.resize(data.len(), 0.0);
                mixer.mix(&mut scratch);
                for (out, s) in data.iter_mut().zip(&scratch) {
                    *out = T::from_sample(*s);
                }
            },
            move |e| {
                tracing::warn!("audio stream: {e}");
                if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
                    let _ = control.send(Control::Lost);
                }
            },
            None,
        )
        .map_err(|e| AudioError::Stream(e.to_string()))?;
    stream
        .play()
        .map_err(|e| AudioError::Stream(e.to_string()))?;
    Ok(stream)
}

impl AudioEngine {
    /// Opens the named output device (the default one if it is missing or
    /// `None`) on a new audio thread.
    pub fn start(device: Option<&str>) -> Result<Self, AudioError> {
        let (commands_tx, commands_rx) = crossbeam_channel::unbounded();
        let (control_tx, control_rx) = crossbeam_channel::unbounded();
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
        let wanted = device.map(str::to_owned);
        let lost_tx = control_tx.clone();
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let host = cpal::default_host();
                let Some(device) = pick_device(&host, wanted.as_deref()) else {
                    let _ = ready_tx.send(Err(AudioError::NoDevice));
                    return;
                };
                let mut stream = match build_stream(&device, commands_rx.clone(), lost_tx.clone()) {
                    Ok(s) => {
                        let _ = ready_tx.send(Ok(device.to_string()));
                        s
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                // The stream lives on this thread until shutdown.
                while let Ok(message) = control_rx.recv() {
                    match message {
                        Control::Shutdown => break,
                        Control::Lost => {
                            drop(stream);
                            let Some(device) = pick_device(&host, None) else {
                                tracing::error!("no audio output device left");
                                break;
                            };
                            match build_stream(&device, commands_rx.clone(), lost_tx.clone()) {
                                Ok(s) => stream = s,
                                Err(e) => {
                                    tracing::error!("{e}");
                                    break;
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        let device = ready_rx
            .recv()
            .map_err(|e| AudioError::Stream(e.to_string()))??;
        Ok(Self {
            commands: commands_tx,
            control: control_tx,
            next_id: AtomicU64::new(1),
            device,
            thread: Some(thread),
            positions: Mutex::new(HashMap::new()),
        })
    }

    /// The device in use.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// Plays a sound; returns its handle.
    pub fn play(
        &self,
        sound: Arc<SoundData>,
        category: Category,
        gain: f32,
        looping: bool,
    ) -> VoiceId {
        let id = VoiceId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let _ = self.commands.send(Command::Play(PlayRequest {
            id,
            source: Source::Buffered(sound),
            category,
            gain,
            looping,
        }));
        id
    }

    /// Streams an OGG file (music) from `start_frame`; `None` if it cannot
    /// be decoded.
    pub fn play_stream(
        &self,
        bytes: Arc<[u8]>,
        category: Category,
        gain: f32,
        looping: bool,
        start_frame: u64,
    ) -> Option<VoiceId> {
        let (source, position, finished) = spawn_stream(bytes, start_frame, looping)
            .map_err(|e| tracing::error!("{e}"))
            .ok()?;
        let id = VoiceId(self.next_id.fetch_add(1, Ordering::Relaxed));
        if let Ok(mut map) = self.positions.lock() {
            map.insert(id, (position, finished));
        }
        let _ = self.commands.send(Command::Play(PlayRequest {
            id,
            source: Source::Stream(source),
            category,
            gain,
            looping: false,
        }));
        Some(id)
    }

    /// A stream's decode position in frames.
    pub fn stream_position(&self, id: VoiceId) -> Option<u64> {
        self.positions
            .lock()
            .ok()?
            .get(&id)
            .map(|(p, _)| p.load(Ordering::Relaxed))
    }

    /// Whether a non-looping stream has been decoded to its end.
    pub fn stream_finished(&self, id: VoiceId) -> bool {
        self.positions
            .lock()
            .ok()
            .and_then(|m| m.get(&id).map(|(_, f)| f.load(Ordering::Relaxed)))
            .unwrap_or(false)
    }

    /// Sets a sound's channel gain.
    pub fn set_voice_gain(&self, id: VoiceId, gain: f32) {
        let _ = self.commands.send(Command::VoiceGain(id, gain));
    }

    /// Focus mute and dynamic range compression (`audio.md` §3.4).
    pub fn set_listener(&self, muted: bool, compression: bool) {
        let _ = self.commands.send(Command::Listener(muted, compression));
    }

    /// Stops a sound.
    pub fn stop(&self, id: VoiceId) {
        if let Ok(mut map) = self.positions.lock() {
            map.remove(&id);
        }
        let _ = self.commands.send(Command::Stop(id));
    }

    /// Fades a sound to `gain` over `seconds`, stopping it at the end if
    /// `stop`.
    pub fn fade(&self, id: VoiceId, gain: f32, seconds: f32, stop: bool) {
        let _ = self.commands.send(Command::Fade(id, gain, seconds, stop));
    }

    /// Sets a category's gain.
    pub fn set_gain(&self, category: Category, gain: f32) {
        let _ = self.commands.send(Command::Gain(category, gain));
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.control.send(Control::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
