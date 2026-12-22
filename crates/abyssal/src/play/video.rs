// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wires `abyssal-video` into the client: opening on the worker pool,
//! starting and stopping the sound in the mixer, handing decoded pictures to
//! the render thread through the frame's video list, and the render thread's
//! `video-yuv` conversion.
//! Rules: `docs/specs/video-playback.md` §3 (open), §6.2 (sound), §11
//! (errors); design: `docs/adr/0022-video-playback.md`.

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use abyssal_audio::{AudioEngine, Category, StreamSource, VoiceId};
use abyssal_l10n::fluent::Localizer;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::{GpuContext, VideoConverter, VideoTarget, YuvPlanes, wgpu};
use abyssal_ui::screens::intro::{ScreenVideo, ScreenVideoState};
use abyssal_ui::{TextureKey, UiRenderer};
use abyssal_video::{
    AudioStream, FramePicker, OpenError, OpenedVideo, VideoHandle, VideoSource, VideoState,
};
use crossbeam_channel::{Receiver, Sender, TryRecvError};

/// "No voice" in a voice slot.
const NO_VOICE: u64 = u64::MAX;

/// Requests to the mixer, applied by [`Videos::service`] on the client
/// thread that owns the sound system.
enum AudioRequest {
    Start {
        stream: AudioStream,
        gain: f32,
        voice: Arc<AtomicU64>,
    },
    Stop(Arc<AtomicU64>),
}

/// Opens and tracks the client's videos.
#[derive(Debug)]
pub struct Videos {
    resolver: Arc<CaseInsensitiveResolver>,
    next_id: u64,
    requests: (Sender<AudioRequest>, Receiver<AudioRequest>),
    l10n: Rc<Localizer>,
}

impl std::fmt::Debug for AudioRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Start { gain, .. } => write!(f, "Start(gain {gain})"),
            Self::Stop(_) => write!(f, "Stop"),
        }
    }
}

impl Videos {
    /// Videos with messages in the `language` setting's language.
    pub fn new(language: Option<&str>) -> Self {
        Self {
            resolver: Arc::new(CaseInsensitiveResolver::new()),
            next_id: 1,
            requests: crossbeam_channel::unbounded(),
            l10n: Rc::new(Localizer::new(language)),
        }
    }

    /// Starts opening `path` on the worker pool; the video plays with sound
    /// gain `gain` as soon as it is open (§3 step 9, §6.2).
    pub fn open(&mut self, path: PathBuf, gain: f32) -> ClientVideo {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let resolver = Arc::clone(&self.resolver);
        let worker_path = path.clone();
        rayon::spawn(move || {
            let _ = tx.send(OpenedVideo::open(&worker_path, &resolver));
        });
        ClientVideo {
            id,
            path,
            gain,
            state: Inner::Opening(rx),
            voice: Arc::new(AtomicU64::new(NO_VOICE)),
            requests: self.requests.0.clone(),
            l10n: Rc::clone(&self.l10n),
        }
    }

    /// Opens the tutorial panel's video (§9): a missing file is reported
    /// (`video-not-found`) and gives `None`, the panel then stops at once and
    /// runs its stop callback. Gain 1.0.
    pub fn open_panel_video(&mut self, path: &std::path::Path) -> Option<ClientVideo> {
        if self.resolver.resolve(path).is_none() {
            tracing::error!(
                "{}",
                self.message("video-not-found", &[("path", &path.display().to_string())])
            );
            return None;
        }
        Some(self.open(path.to_path_buf(), 1.0))
    }

    /// A Fluent message with arguments, for the log and the console.
    pub fn message(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.l10n.tr_args(id, args)
    }

    /// Applies the sound requests: starts the voices of videos that began
    /// playing and stops those of dropped videos. Without an engine the
    /// videos play silently on the wall clock.
    pub fn service(&self, engine: Option<&AudioEngine>) {
        for request in self.requests.1.try_iter() {
            match request {
                AudioRequest::Start {
                    stream,
                    gain,
                    voice,
                } => {
                    let Some(engine) = engine else { continue };
                    let id = engine.play_stream_source(
                        StreamSource {
                            channels: stream.channels,
                            rate: stream.rate,
                            blocks: stream.blocks,
                            played: Some(stream.played),
                        },
                        // §6.2: the video category (multiplier 1).
                        Category::Video,
                        gain,
                    );
                    tracing::debug!("video sound: voice {}, gain {gain}", id.0);
                    voice.store(id.0, Ordering::Release);
                }
                AudioRequest::Stop(voice) => {
                    let id = voice.swap(NO_VOICE, Ordering::AcqRel);
                    if let (Some(engine), true) = (engine, id != NO_VOICE) {
                        engine.stop(VoiceId(id));
                    }
                }
            }
        }
    }

    /// Reports a video's first decode error once (§11.2).
    pub fn report(&self, video: &ClientVideo) {
        if let Inner::Playing(handle, ..) = &video.state
            && let Some(frame) = handle.take_decode_error()
        {
            tracing::warn!(
                "{}",
                self.message(
                    "video-decode-error",
                    &[
                        ("path", &video.path.display().to_string()),
                        ("frame", &frame.to_string())
                    ]
                )
            );
        }
    }
}

enum Inner {
    Opening(Receiver<Result<OpenedVideo, OpenError>>),
    Playing(VideoHandle, Arc<VideoSource>, OpenedVideo),
    Failed(String),
}

/// A video owned by a screen. Dropping it stops the picture and the sound.
pub struct ClientVideo {
    id: u64,
    path: PathBuf,
    gain: f32,
    state: Inner,
    voice: Arc<AtomicU64>,
    requests: Sender<AudioRequest>,
    l10n: Rc<Localizer>,
}

impl std::fmt::Debug for ClientVideo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientVideo")
            .field("id", &self.id)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Drop for ClientVideo {
    fn drop(&mut self) {
        // §4.4: dropping stops decoding (the handle) and the sound at once.
        let _ = self
            .requests
            .send(AudioRequest::Stop(Arc::clone(&self.voice)));
    }
}

impl ClientVideo {
    /// The picture source for the render thread while playing.
    pub fn source(&self) -> Option<Arc<VideoSource>> {
        match &self.state {
            Inner::Playing(_, source, _) => Some(Arc::clone(source)),
            _ => None,
        }
    }

    /// Starts `video` from its first frame with its sound.
    fn start(&self, video: OpenedVideo) -> Inner {
        let playback = video.start(self.id, Instant::now());
        if let Some(stream) = playback.audio {
            let _ = self.requests.send(AudioRequest::Start {
                stream,
                gain: self.gain,
                voice: Arc::clone(&self.voice),
            });
        }
        Inner::Playing(playback.handle, playback.source, video)
    }

    /// Takes a finished open and starts playing.
    fn advance(&mut self) {
        let Inner::Opening(rx) = &self.state else {
            return;
        };
        let opened = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(OpenError::NotFound),
        };
        self.state = match opened {
            Ok(video) => {
                let d = video.demuxed();
                tracing::info!(
                    "video {}: {:?} {}×{}, {} frames, {:.2} s, {}",
                    self.path.display(),
                    d.codec,
                    d.display_size.0,
                    d.display_size.1,
                    d.packets.len(),
                    d.schedule.end(),
                    d.audio.as_ref().map_or("no sound".to_owned(), |a| format!(
                        "Opus {} Hz × {}",
                        a.rate, a.channels
                    ))
                );
                self.start(video)
            }
            Err(e) => {
                // §11.2: the `$reason` text.
                let reason = match e.reason_id() {
                    (id, Some(codec)) => self.l10n.tr_args(id, &[("codec", codec)]),
                    (id, None) => self.l10n.tr(id),
                };
                Inner::Failed(reason)
            }
        };
    }
}

impl ScreenVideo for ClientVideo {
    fn poll(&mut self) -> ScreenVideoState {
        self.advance();
        match &self.state {
            Inner::Opening(_) => ScreenVideoState::Opening,
            Inner::Failed(reason) => ScreenVideoState::Failed(reason.clone()),
            Inner::Playing(handle, ..) => match handle.state() {
                VideoState::Playing => ScreenVideoState::Playing,
                VideoState::Finished => ScreenVideoState::Finished,
            },
        }
    }

    fn display_size(&self) -> Option<(u32, u32)> {
        match &self.state {
            Inner::Playing(handle, ..) => Some(handle.display_size()),
            _ => None,
        }
    }

    fn texture(&self) -> TextureKey {
        TextureKey::Video(self.id)
    }

    /// §4.4: a fresh decoder from the first frame, same picture id; the old
    /// sound stops first (requests are applied in order).
    fn restart(&mut self) {
        let old = std::mem::replace(&mut self.state, Inner::Failed(String::new()));
        self.state = match old {
            Inner::Playing(handle, source, video) => {
                drop((handle, source));
                let _ = self
                    .requests
                    .send(AudioRequest::Stop(Arc::clone(&self.voice)));
                self.start(video)
            }
            other => other,
        };
    }
}

/// One video on the render thread.
struct RenderVideo {
    /// The source the picker reads (a restart brings a new one).
    source: Arc<VideoSource>,
    picker: FramePicker,
    target: Option<VideoTarget>,
}

/// The render thread's video state: textures per video and the
/// conversion pass (`video-yuv`, run before the GUI pass).
#[derive(Default)]
pub struct RenderVideos {
    converter: Option<VideoConverter>,
    videos: HashMap<u64, RenderVideo>,
}

impl RenderVideos {
    /// Uploads and converts the newest due picture of every listed video,
    /// registers their textures with the GUI and releases videos that are
    /// no longer listed. Submits its own commands before the frame's.
    pub fn update(&mut self, gpu: &GpuContext, ui: &mut UiRenderer, sources: &[Arc<VideoSource>]) {
        let gone: Vec<u64> = self
            .videos
            .keys()
            .copied()
            .filter(|id| !sources.iter().any(|s| s.id == *id))
            .collect();
        for id in gone {
            self.videos.remove(&id);
            ui.remove_video_texture(gpu, id);
        }
        if sources.is_empty() {
            return;
        }
        let converter = self
            .converter
            .get_or_insert_with(|| VideoConverter::new(gpu));
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("video-yuv"),
            });
        let mut recorded = false;
        let now = Instant::now();
        for source in sources {
            let video = self.videos.entry(source.id).or_insert(RenderVideo {
                source: Arc::clone(source),
                picker: FramePicker::default(),
                target: None,
            });
            if !Arc::ptr_eq(&video.source, source) {
                // Restarted (§4.4): frames of the old run are not due.
                video.source = Arc::clone(source);
                video.picker = FramePicker::default();
            }
            let Some(frame) = video.picker.take_due(source, now) else {
                continue;
            };
            let size = (frame.width, frame.height);
            if video.target.as_ref().map(VideoTarget::size) != Some(size) {
                let target = converter.create_target(gpu, size.0, size.1);
                ui.set_video_texture(gpu, source.id, target.shared_output());
                video.target = Some(target);
            }
            if let Some(target) = &video.target {
                let planes = YuvPlanes {
                    width: frame.width,
                    height: frame.height,
                    y: &frame.y,
                    u: &frame.u,
                    v: &frame.v,
                };
                recorded |= converter.convert(gpu, &mut encoder, target, planes);
            }
            source.recycle(frame);
        }
        if recorded {
            gpu.queue.submit([encoder.finish()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../abyssal-video/tests/fixtures")
            .join(name)
    }

    /// §9: a missing file opens no panel video (the caller runs the stop
    /// callback at once).
    #[test]
    fn panel_video_missing_file() {
        let mut videos = Videos::new(Some("English"));
        assert!(videos.open_panel_video(&fixture("missing.webm")).is_none());
        assert!(
            videos
                .open_panel_video(&fixture("vp9_silent.webm"))
                .is_some()
        );
    }

    /// The panel's loop: a finished video restarts from frame 0 with a new
    /// picture source under the same id, and its sound is stopped first.
    #[test]
    fn restart_keeps_the_id_and_replaces_the_source() {
        let mut videos = Videos::new(Some("English"));
        let mut v = videos.open(fixture("vp8_opus.webm"), 1.0);
        let started = Instant::now();
        while v.poll() == ScreenVideoState::Opening {
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let first = v.source().expect("playing");
        v.restart();
        let second = v.source().expect("playing again");
        assert_eq!(first.id, second.id);
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(v.texture(), TextureKey::Video(first.id));
        let requests: Vec<String> = videos
            .requests
            .1
            .try_iter()
            .map(|r| format!("{r:?}"))
            .collect();
        assert_eq!(requests, ["Start(gain 1)", "Stop", "Start(gain 1)"]);
    }
}
