// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Recording devices: opening one, and the level meter of the settings menu, which shows the peak of
//! the latest captured block in dB. Voice chat records with [`crate::voice::Microphone`].
//! Rules: `docs/specs/settings-menu.md` §5.1, §5.3, `docs/specs/settings.md`
//! §6.2, `docs/specs/audio.md` §6.6.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

use crate::engine::AudioError;

/// Quietest level reported (dB).
pub const SILENCE_DB: f32 = -100.0;

/// A running capture.
pub struct Capture {
    level: Arc<AtomicU32>,
    device: String,
    stop: Option<crossbeam_channel::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

/// Peak of `samples` in dB, at least [`SILENCE_DB`].
pub fn peak_db(samples: &[f32]) -> f32 {
    let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak <= 0.0 {
        SILENCE_DB
    } else {
        (20.0 * peak.log10()).max(SILENCE_DB)
    }
}

/// Blocks of sound asked for per second (20 ms each).
const PERIODS_PER_SECOND: u32 = 50;

/// An open recording device.
pub(crate) struct Input {
    /// Records as long as it lives.
    pub stream: cpal::Stream,
    /// The device's name.
    pub device: String,
    /// Samples per second.
    pub rate: u32,
}

/// Opens the named device (ignoring case), else the default one. `on_block` gets every block with
/// all channels mixed into one; `on_lost` is told when the device is gone.
pub(crate) fn open_input(
    name: Option<&str>,
    on_block: impl FnMut(&[f32]) + Clone + Send + 'static,
    on_lost: impl Fn() + Clone + Send + 'static,
) -> Result<Input, AudioError> {
    let host = crate::engine::audio_host();
    let device = name
        .filter(|n| !n.is_empty())
        .and_then(|n| {
            host.input_devices()
                .ok()?
                .find(|d| crate::engine::device_matches(n, &d.to_string()))
        })
        .or_else(|| host.default_input_device())
        .ok_or(AudioError::NoDevice)?;
    let supported = device
        .default_input_config()
        .map_err(|e| AudioError::Stream(e.to_string()))?;
    let open = |config: cpal::StreamConfig| {
        let (on_block, on_lost) = (on_block.clone(), on_lost.clone());
        match supported.sample_format() {
            SampleFormat::F32 => run::<f32>(&device, config, on_block, on_lost),
            SampleFormat::I16 => run::<i16>(&device, config, on_block, on_lost),
            SampleFormat::U16 => run::<u16>(&device, config, on_block, on_lost),
            SampleFormat::I32 => run::<i32>(&device, config, on_block, on_lost),
            other => Err(AudioError::Stream(format!(
                "unsupported sample format {other}"
            ))),
        }
    };
    let mut config: cpal::StreamConfig = supported.into();
    let rate = config.sample_rate;
    // Short blocks: what the server chooses by itself may be seconds long.
    if let cpal::SupportedBufferSize::Range { min, max } = supported.buffer_size() {
        let frames = (rate / PERIODS_PER_SECOND).clamp(*min, *max);
        config.buffer_size = cpal::BufferSize::Fixed(frames);
    }
    let stream = open(config).or_else(|e| {
        tracing::warn!("audio capture with short blocks: {e}; using the default");
        config.buffer_size = cpal::BufferSize::Default;
        open(config)
    })?;
    Ok(Input {
        stream,
        device: device.to_string(),
        rate,
    })
}

fn run<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut on_block: impl FnMut(&[f32]) + Send + 'static,
    on_lost: impl Fn() + Send + 'static,
) -> Result<cpal::Stream, AudioError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    let mut mono: Vec<f32> = Vec::new();
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                mono.clear();
                mono.extend(data.chunks_exact(channels).map(|frame| {
                    let sum: f32 = frame.iter().map(|s| <f32 as Sample>::from_sample(*s)).sum();
                    sum / channels as f32
                }));
                on_block(&mono);
            },
            move |e| {
                tracing::warn!("audio capture: {e}");
                if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
                    on_lost();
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

impl Capture {
    /// Starts capturing from the named device (ignoring case), else the
    /// default capture device (`settings.md` §4 `voicecapturedevice`).
    pub fn start(name: Option<&str>) -> Result<Self, AudioError> {
        let level = Arc::new(AtomicU32::new(SILENCE_DB.to_bits()));
        let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(1);
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
        let wanted = name.filter(|n| !n.is_empty()).map(str::to_owned);
        let shared = Arc::clone(&level);
        let thread = std::thread::Builder::new()
            .name("audio-capture".into())
            .spawn(move || {
                let measure = move |block: &[f32]| {
                    shared.store(peak_db(block).to_bits(), Ordering::Relaxed);
                };
                match open_input(wanted.as_deref(), measure, || {}) {
                    Ok(input) => {
                        let _ = ready_tx.send(Ok(input.device));
                        // Keep the stream until stopped.
                        let _ = stop_rx.recv();
                        drop(input.stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        let device = ready_rx
            .recv()
            .map_err(|e| AudioError::Stream(e.to_string()))??;
        tracing::info!("audio capture: {device}");
        Ok(Self {
            level,
            device,
            stop: Some(stop_tx),
            thread: Some(thread),
        })
    }

    /// The device in use.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The peak level of the latest captured block (dB).
    pub fn level_db(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_in_db() {
        assert_eq!(peak_db(&[]), SILENCE_DB);
        assert!((peak_db(&[0.5, -1.0]) - 0.0).abs() < 1e-6);
        assert!((peak_db(&[0.1]) + 20.0).abs() < 1e-4);
        assert_eq!(peak_db(&[1e-9]), SILENCE_DB);
    }
}

#[cfg(test)]
mod device_tests {
    use super::*;

    #[test]
    #[ignore = "needs a capture device"]
    fn reports_a_level() {
        let capture = Capture::start(None).expect("capture");
        let mut levels = Vec::new();
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            levels.push(capture.level_db());
        }
        assert!(
            levels.iter().all(|l| (SILENCE_DB..=0.0).contains(l)),
            "{levels:?}"
        );
        // Shown with --nocapture.
        let line = format!("{}: levels (dB) {levels:?}\n", capture.device());
        std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes()).ok();
    }
}
