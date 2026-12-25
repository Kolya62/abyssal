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
use crate::mixer::{Category, Mixer, PlayRequest, Source, Spatial, VoiceId};
use crate::spatial::Listener;

/// Ended-voice reports kept for the client at most; older ones are dropped
/// when nobody reads them (menus).
const ENDED_CAPACITY: usize = 4096;

/// How to play a buffered sound ([`AudioEngine::play_with`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayOptions {
    /// Category.
    pub category: Category,
    /// Channel gain.
    pub gain: f32,
    /// Start over at the end.
    pub looping: bool,
    /// Position and distances; `None` = listener-relative.
    pub spatial: Option<Spatial>,
    /// Frequency multiplier (clamped to 0.25…4).
    pub pitch: f32,
    /// Low-passed (`world-audio.md` §4.6).
    pub muffled: bool,
}

impl PlayOptions {
    /// Non-positional, pitch 1, not muffled.
    pub fn plain(category: Category, gain: f32, looping: bool) -> Self {
        Self {
            category,
            gain,
            looping,
            spatial: None,
            pitch: 1.0,
            muffled: false,
        }
    }
}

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
    FadeOut(VoiceId),
    FadeOutWorld,
    ListenerPosition(Listener),
    Position(VoiceId, [f32; 2]),
    Range(VoiceId, f32, f32),
    Place(VoiceId, Option<Spatial>),
    Muffled(VoiceId, bool),
    Pitch(VoiceId, f32),
}

enum Control {
    Shutdown,
    Lost,
}

/// Names of the output devices, the default device first.
pub fn output_devices() -> Vec<String> {
    let host = audio_host();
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

/// The audio host: PulseAudio (also served by PipeWire) on Linux when its
/// server answers, which lists real devices with readable names; otherwise
/// the platform default (ALSA, WASAPI, CoreAudio).
pub(crate) fn audio_host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    {
        if let Ok(host) = cpal::host_from_id(cpal::HostId::PulseAudio) {
            return host;
        }
    }
    cpal::default_host()
}

/// A stream's decode position and whether decoding has ended.
type StreamProgress = (Arc<AtomicU64>, Arc<std::sync::atomic::AtomicBool>);

/// Names of the capture devices, the default device first.
pub fn input_devices() -> Vec<String> {
    let host = audio_host();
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
    /// The device in use (changes when a lost device is replaced).
    current: Arc<Mutex<String>>,
    /// Decode positions of streams (frames).
    positions: Mutex<HashMap<VoiceId, StreamProgress>>,
    /// Voices that ended, were stopped or were refused.
    ended: Receiver<VoiceId>,
}

impl std::fmt::Debug for AudioEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioEngine")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

/// Whether a device called `actual` is the one stored as `stored`: equal
/// ignoring case, also after removing the original's `OpenAL Soft on `
/// prefix (names imported from `config_player.xml`, `audio.md` §8.3).
pub fn device_matches(stored: &str, actual: &str) -> bool {
    const PREFIX: &str = "openal soft on ";
    let stored = stored.trim();
    if stored.eq_ignore_ascii_case(actual) {
        return true;
    }
    stored
        .get(..PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX))
        && stored[PREFIX.len()..].eq_ignore_ascii_case(actual)
}

fn pick_device(host: &cpal::Host, name: Option<&str>) -> Option<cpal::Device> {
    let wanted = name.filter(|n| !n.is_empty()).and_then(|n| {
        host.output_devices()
            .ok()?
            .find(|d| device_matches(n, &d.to_string()))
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
    ended: Sender<VoiceId>,
) -> Result<cpal::Stream, AudioError> {
    let supported = device
        .default_output_config()
        .map_err(|e| AudioError::Stream(e.to_string()))?;
    let format = supported.sample_format();
    let mut config: cpal::StreamConfig = supported.into();
    // A short fixed period: with `BufferSize::Default` the PulseAudio host
    // leaves the buffer to the server, whose default target length is up
    // to 2 s, so every sound would start that late.
    if let cpal::SupportedBufferSize::Range { min, max } = supported.buffer_size() {
        let frames = (config.sample_rate / PERIODS_PER_SECOND).clamp(*min, *max);
        let mut fixed = config;
        fixed.buffer_size = cpal::BufferSize::Fixed(frames);
        match open(device, format, fixed, &commands, &control, &ended) {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                tracing::warn!("audio output with {frames}-frame periods: {e}; using the default")
            }
        }
    }
    config.buffer_size = cpal::BufferSize::Default;
    open(device, format, config, &commands, &control, &ended)
}

/// Output periods per second requested from the device (≈ 20 ms each).
const PERIODS_PER_SECOND: u32 = 50;

fn open(
    device: &cpal::Device,
    format: SampleFormat,
    config: cpal::StreamConfig,
    commands: &Receiver<Command>,
    control: &Sender<Control>,
    ended: &Sender<VoiceId>,
) -> Result<cpal::Stream, AudioError> {
    let (commands, control, ended) = (commands.clone(), control.clone(), ended.clone());
    match format {
        SampleFormat::F32 => run::<f32>(device, config, commands, control, ended),
        SampleFormat::I16 => run::<i16>(device, config, commands, control, ended),
        SampleFormat::U16 => run::<u16>(device, config, commands, control, ended),
        SampleFormat::I32 => run::<i32>(device, config, commands, control, ended),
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
    ended: Sender<VoiceId>,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample + FromSample<f32>,
{
    let mut mixer = Mixer::new(config.sample_rate, config.channels, MAX_VOICES);
    let mut scratch: Vec<f32> = Vec::new();
    tracing::info!(
        "audio output: {} ({} Hz, {} channels, buffer {:?})",
        device,
        config.sample_rate,
        config.channels,
        config.buffer_size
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
                        Command::FadeOut(id) => mixer.fade_out(id),
                        Command::FadeOutWorld => mixer.fade_out_world(),
                        Command::ListenerPosition(l) => mixer.set_listener_position(l),
                        Command::Position(id, p) => mixer.set_voice_position(id, p),
                        Command::Range(id, near, far) => mixer.set_voice_range(id, near, far),
                        Command::Place(id, spatial) => mixer.set_voice_spatial(id, spatial),
                        Command::Muffled(id, m) => mixer.set_voice_muffled(id, m),
                        Command::Pitch(id, p) => mixer.set_voice_pitch(id, p),
                    }
                }
                scratch.resize(data.len(), 0.0);
                mixer.mix(&mut scratch);
                for id in mixer.take_ended() {
                    // A full queue means nobody reads it; dropping is fine.
                    let _ = ended.try_send(id);
                }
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
        let (ended_tx, ended_rx) = crossbeam_channel::bounded(ENDED_CAPACITY);
        let wanted = device.map(str::to_owned);
        let lost_tx = control_tx.clone();
        let current = Arc::new(Mutex::new(String::new()));
        let current_thread = Arc::clone(&current);
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let host = audio_host();
                let Some(device) = pick_device(&host, wanted.as_deref()) else {
                    let _ = ready_tx.send(Err(AudioError::NoDevice));
                    return;
                };
                let mut stream = match build_stream(
                    &device,
                    commands_rx.clone(),
                    lost_tx.clone(),
                    ended_tx.clone(),
                ) {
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
                            match build_stream(
                                &device,
                                commands_rx.clone(),
                                lost_tx.clone(),
                                ended_tx.clone(),
                            ) {
                                Ok(s) => {
                                    stream = s;
                                    if let Ok(mut c) = current_thread.lock() {
                                        *c = device.to_string();
                                    }
                                }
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
            current: {
                if let Ok(mut c) = current.lock() {
                    c.clone_from(&device);
                }
                current
            },
            device,
            thread: Some(thread),
            positions: Mutex::new(HashMap::new()),
            ended: ended_rx,
        })
    }

    /// The device opened at start.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The device in use now: after a loss, the default device it moved
    /// to (`audio.md` §6.5).
    pub fn current_device(&self) -> String {
        self.current
            .lock()
            .map(|c| c.clone())
            .unwrap_or_else(|_| self.device.clone())
    }

    /// Plays a sound; returns its handle.
    pub fn play(
        &self,
        sound: Arc<SoundData>,
        category: Category,
        gain: f32,
        looping: bool,
    ) -> VoiceId {
        self.play_with(sound, PlayOptions::plain(category, gain, looping))
    }

    /// Plays a buffered sound with a position, pitch or muffling; returns
    /// its handle (a refused play is reported by [`AudioEngine::take_ended`]).
    pub fn play_with(&self, sound: Arc<SoundData>, options: PlayOptions) -> VoiceId {
        let id = VoiceId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let _ = self.commands.send(Command::Play(PlayRequest {
            id,
            source: Source::Buffered(sound),
            category: options.category,
            gain: options.gain,
            looping: options.looping,
            spatial: options.spatial,
            pitch: options.pitch,
            muffled: options.muffled,
        }));
        id
    }

    /// Voices that ended, were stopped or were refused since the last call.
    pub fn take_ended(&self) -> Vec<VoiceId> {
        self.ended.try_iter().collect()
    }

    /// Fade-out-and-dispose (`world-audio.md` §4.9).
    pub fn fade_out(&self, id: VoiceId) {
        let _ = self.commands.send(Command::FadeOut(id));
    }

    /// Fades out every sound that belongs to a place in the world, when the
    /// world goes away; music and UI sounds play on.
    pub fn fade_out_world(&self) {
        let _ = self.commands.send(Command::FadeOutWorld);
    }

    /// Places the listener (`world-audio.md` §3.1).
    pub fn set_listener_position(&self, listener: Listener) {
        let _ = self.commands.send(Command::ListenerPosition(listener));
    }

    /// Moves a positional voice.
    pub fn set_voice_position(&self, id: VoiceId, position: [f32; 2]) {
        let _ = self.commands.send(Command::Position(id, position));
    }

    /// Sets a positional voice's near and far distances.
    pub fn set_voice_range(&self, id: VoiceId, near: f32, far: f32) {
        let _ = self.commands.send(Command::Range(id, near, far));
    }

    /// Places a voice in the world, or takes it out of it.
    pub fn set_voice_spatial(&self, id: VoiceId, spatial: Option<Spatial>) {
        let _ = self.commands.send(Command::Place(id, spatial));
    }

    /// Switches a voice to or from its low-passed signal.
    pub fn set_voice_muffled(&self, id: VoiceId, muffled: bool) {
        let _ = self.commands.send(Command::Muffled(id, muffled));
    }

    /// Sets a voice's frequency multiplier.
    pub fn set_voice_pitch(&self, id: VoiceId, pitch: f32) {
        let _ = self.commands.send(Command::Pitch(id, pitch));
    }

    /// Streams an OGG file (music) from `start_frame`; `None` if it cannot
    /// be decoded.
    pub fn play_stream(
        &self,
        path: &std::path::Path,
        category: Category,
        gain: f32,
        looping: bool,
        start_frame: u64,
    ) -> Option<VoiceId> {
        let (source, position, finished) = spawn_stream(path, start_frame, looping)
            .map_err(|e| tracing::error!("{}: {e}", path.display()))
            .ok()?;
        let id = VoiceId(self.next_id.fetch_add(1, Ordering::Relaxed));
        if let Ok(mut map) = self.positions.lock() {
            map.insert(id, (position, finished));
        }
        let _ = self.commands.send(Command::Play(PlayRequest::plain(
            id,
            Source::Stream(source),
            category,
            gain,
            false,
        )));
        Some(id)
    }

    /// Plays a stream decoded elsewhere (a video's sound, a voice); returns its
    /// handle (a refused play is reported by [`AudioEngine::take_ended`]).
    pub fn play_stream_source(
        &self,
        source: crate::mixer::StreamSource,
        category: Category,
        gain: f32,
    ) -> VoiceId {
        let id = VoiceId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let _ = self.commands.send(Command::Play(PlayRequest::plain(
            id,
            Source::Stream(source),
            category,
            gain,
            false,
        )));
        id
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_openal_names_match() {
        assert!(device_matches(
            "OpenAL Soft on Speakers (Realtek)",
            "speakers (realtek)"
        ));
        assert!(device_matches("Speakers", "SPEAKERS"));
        assert!(!device_matches("OpenAL Soft on Speakers", "Headphones"));
        assert!(!device_matches("", "Speakers"));
    }
}
