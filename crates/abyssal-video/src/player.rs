// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Playing an opened video: the decode and audio threads, the handle the
//! client keeps, the source the render thread reads, and frame picking.
//! Rules: `docs/specs/video-playback.md` §4 (timing, dropping, restart),
//! §6 (audio), §11 (errors); threads and queues:
//! `docs/adr/0022-video-playback.md`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use abyssal_platform::CaseInsensitiveResolver;
use crossbeam_channel::{Receiver, SendTimeoutError, Sender};

use crate::clock::{AudioCounter, PlaybackClock};
use crate::container::{self, Demuxed};
use crate::decode::{Outcome, PictureDecoder, is_keyframe};
use crate::error::OpenError;

/// Decoded pictures queued for the render thread (ADR 0022).
const FRAME_QUEUE: usize = 4;
/// Decoded audio blocks queued for the mixer (ADR 0022).
const AUDIO_QUEUE: usize = 4;
/// How often a blocked send looks at the stop flag.
const POLL: Duration = Duration::from_millis(50);
/// "No decode error yet" in [`Shared::decode_error`].
const NO_ERROR: u64 = u64::MAX;

/// One decoded picture: 8-bit I420 planes with tight strides (`width` for
/// Y, `⌈width/2⌉` for U and V).
#[derive(Clone, Default)]
pub struct YuvFrame {
    /// Index of the frame in the file's picture track.
    pub index: usize,
    /// When it is shown, in seconds of video time (§4.2).
    pub show_time: f64,
    /// Picture width.
    pub width: u32,
    /// Picture height.
    pub height: u32,
    /// Luma, `width × height`.
    pub y: Vec<u8>,
    /// Blue difference, `⌈width/2⌉ × ⌈height/2⌉`.
    pub u: Vec<u8>,
    /// Red difference, same size as `u`.
    pub v: Vec<u8>,
}

impl std::fmt::Debug for YuvFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YuvFrame")
            .field("index", &self.index)
            .field("show_time", &self.show_time)
            .field("size", &(self.width, self.height))
            .finish_non_exhaustive()
    }
}

impl YuvFrame {
    /// Width of the chroma planes.
    pub fn chroma_width(&self) -> u32 {
        self.width.div_ceil(2)
    }

    /// Height of the chroma planes.
    pub fn chroma_height(&self) -> u32 {
        self.height.div_ceil(2)
    }
}

/// State shared by the handle and the worker threads.
#[derive(Debug, Default)]
struct Shared {
    /// The handle was dropped: the workers end.
    stop: Arc<AtomicBool>,
    /// The decode thread has delivered its last frame (or failed).
    decoder_done: AtomicBool,
    /// The first frame that failed to decode, or [`NO_ERROR`].
    decode_error: AtomicU64,
    /// The decode error was taken by the client.
    error_reported: AtomicBool,
    /// Decoding ended early (codec panic).
    aborted: AtomicBool,
}

/// An opened file, ready to play (and to play again: §4.4 restart).
#[derive(Debug, Clone)]
pub struct OpenedVideo {
    path: PathBuf,
    demuxed: Arc<Demuxed>,
}

impl OpenedVideo {
    /// Opens `path` (blocking: reads and demuxes the whole file; run it on
    /// a worker, never on the main, client or render thread).
    pub fn open(path: &Path, resolver: &CaseInsensitiveResolver) -> Result<Self, OpenError> {
        let demuxed = container::open_file(path, resolver)?;
        Ok(Self::from_demuxed(path, demuxed))
    }

    /// Wraps an already demuxed file.
    pub fn from_demuxed(path: &Path, demuxed: Demuxed) -> Self {
        if let Some(why) = &demuxed.audio_ignored {
            tracing::info!("{}: playing without sound: {why}", path.display());
        }
        Self {
            path: path.to_path_buf(),
            demuxed: Arc::new(demuxed),
        }
    }

    /// The demuxed file.
    pub fn demuxed(&self) -> &Demuxed {
        &self.demuxed
    }

    /// The path it was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Starts playing from the first frame with a fresh decoder (§4.4) and
    /// starts the clock at `now`. `id` names the video in draw lists.
    pub fn start(&self, id: u64, now: Instant) -> Playback {
        let shared = Arc::new(Shared {
            decode_error: AtomicU64::new(NO_ERROR),
            ..Shared::default()
        });
        let audio = self.demuxed.audio.as_ref().map(|track| {
            let (tx, rx) = crossbeam_channel::bounded(AUDIO_QUEUE);
            let played = Arc::new(AtomicU64::new(0));
            let demuxed = Arc::clone(&self.demuxed);
            let stop = Arc::clone(&shared.stop);
            let spawned = std::thread::Builder::new()
                .name("video-audio".into())
                .spawn(move || {
                    if let Some(track) = &demuxed.audio {
                        crate::audio::run(track, &tx, &stop);
                    }
                });
            if let Err(e) = spawned {
                tracing::error!("video audio thread: {e}");
            }
            AudioStream {
                channels: track.channels,
                rate: track.rate,
                blocks: rx,
                played,
            }
        });
        let clock = Arc::new(PlaybackClock::new(audio.as_ref().map(|a| AudioCounter {
            played: Arc::clone(&a.played),
            rate: a.rate,
        })));
        let (frames_tx, frames_rx) = crossbeam_channel::bounded(FRAME_QUEUE);
        let (recycle_tx, recycle_rx) = crossbeam_channel::bounded(FRAME_QUEUE + 2);
        {
            let demuxed = Arc::clone(&self.demuxed);
            let worker_shared = Arc::clone(&shared);
            let clock = Arc::clone(&clock);
            let path = self.path.clone();
            let spawned = std::thread::Builder::new()
                .name("video-decode".into())
                .spawn(move || {
                    let s = &worker_shared;
                    decode_loop(&demuxed, s, &clock, &frames_tx, &recycle_rx, &path);
                    s.decoder_done.store(true, Ordering::Release);
                });
            if let Err(e) = spawned {
                tracing::error!("video decode thread: {e}");
                shared.aborted.store(true, Ordering::Release);
                shared.decoder_done.store(true, Ordering::Release);
            }
        }
        clock.start(now);
        Playback {
            handle: VideoHandle {
                id,
                path: self.path.clone(),
                display_size: self.demuxed.display_size,
                end: self.demuxed.schedule.end(),
                clock: Arc::clone(&clock),
                shared,
            },
            source: Arc::new(VideoSource {
                id,
                frames: frames_rx,
                recycle: recycle_tx,
                clock,
            }),
            audio,
        }
    }
}

/// What [`OpenedVideo::start`] returns: the three ends of a playing video.
#[derive(Debug)]
pub struct Playback {
    /// For the client thread (state, size; drop to stop).
    pub handle: VideoHandle,
    /// For the render thread (decoded pictures).
    pub source: Arc<VideoSource>,
    /// For the mixer, when the file has a usable audio track. Dropping it
    /// plays the video silently on the wall clock.
    pub audio: Option<AudioStream>,
}

/// The video's sound for the mixer: wrap it into the audio crate's stream
/// source with `played` as its played-frames counter.
#[derive(Debug)]
pub struct AudioStream {
    /// Channels (1 or 2).
    pub channels: u16,
    /// Sample rate.
    pub rate: u32,
    /// Interleaved blocks; disconnected at the end of the sound.
    pub blocks: Receiver<Vec<f32>>,
    /// Source frames the mixer has played: the playback clock.
    pub played: Arc<AtomicU64>,
}

/// Where a video is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoState {
    /// Frames are still due (§1 "playing").
    Playing,
    /// The schedule has delivered its last frame, or decoding ended with
    /// an error.
    Finished,
}

/// The client's handle of a playing video. Dropping it stops decoding and
/// releases the picture (the caller also stops the audio voice).
#[derive(Debug)]
pub struct VideoHandle {
    id: u64,
    path: PathBuf,
    display_size: (u32, u32),
    end: f64,
    clock: Arc<PlaybackClock>,
    shared: Arc<Shared>,
}

impl Drop for VideoHandle {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
    }
}

impl VideoHandle {
    /// The id given to [`OpenedVideo::start`].
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The display size (§3 step 4).
    pub fn display_size(&self) -> (u32, u32) {
        self.display_size
    }

    /// The playback clock.
    pub fn clock(&self) -> &Arc<PlaybackClock> {
        &self.clock
    }

    /// The state at `now`.
    pub fn state_at(&self, now: Instant) -> VideoState {
        let done = self.shared.decoder_done.load(Ordering::Acquire);
        if done
            && (self.shared.aborted.load(Ordering::Acquire)
                || self.clock.seconds_at(now) >= self.end)
        {
            VideoState::Finished
        } else {
            VideoState::Playing
        }
    }

    /// The state now.
    pub fn state(&self) -> VideoState {
        self.state_at(Instant::now())
    }

    /// True while the video plays.
    pub fn is_playing(&self) -> bool {
        self.state() == VideoState::Playing
    }

    /// The first frame that could not be decoded, once per video (the
    /// caller reports it, §11.2 `video-decode-error`).
    pub fn take_decode_error(&self) -> Option<u64> {
        let frame = self.shared.decode_error.load(Ordering::Acquire);
        (frame != NO_ERROR && !self.shared.error_reported.swap(true, Ordering::AcqRel))
            .then_some(frame)
    }
}

/// The render thread's end: decoded pictures and the clock. Shared through
/// an `Arc` in draw lists; the decode thread stops when the handle drops,
/// whoever still holds this.
#[derive(Debug)]
pub struct VideoSource {
    /// The id given to [`OpenedVideo::start`].
    pub id: u64,
    frames: Receiver<YuvFrame>,
    recycle: Sender<YuvFrame>,
    clock: Arc<PlaybackClock>,
}

impl VideoSource {
    /// Gives a frame's buffers back to the decoder (after uploading it).
    pub fn recycle(&self, frame: YuvFrame) {
        let _ = self.recycle.try_send(frame);
    }

    /// The playback clock.
    pub fn clock(&self) -> &PlaybackClock {
        &self.clock
    }
}

/// Picks the picture to show on the render thread (§4.3: the newest due
/// frame; older due ones are dropped unshown).
#[derive(Debug, Default)]
pub struct FramePicker {
    pending: Option<YuvFrame>,
}

impl FramePicker {
    /// The newest frame due at `now`, if a new one is due. Frames it skips
    /// go back to the decoder.
    pub fn take_due(&mut self, source: &VideoSource, now: Instant) -> Option<YuvFrame> {
        let t = source.clock.seconds_at(now);
        let mut newest: Option<YuvFrame> = None;
        while let Some(frame) = self
            .pending
            .take()
            .or_else(|| source.frames.try_recv().ok())
        {
            if frame.show_time <= t {
                if let Some(old) = newest.replace(frame) {
                    source.recycle(old);
                }
            } else {
                self.pending = Some(frame);
                break;
            }
        }
        newest
    }
}

/// Sends a frame, waiting while the queue is full; false when stopped.
fn send_frame(tx: &Sender<YuvFrame>, mut frame: YuvFrame, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        match tx.send_timeout(frame, POLL) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(f)) => frame = f,
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

/// What one step of a [`FrameDecoder`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeStep {
    /// Frame `index` was decoded into the output frame.
    Picture(usize),
    /// Frame `index` was decoded but shows nothing new (hidden, late, or
    /// skipped while waiting for a keyframe).
    Nothing(usize),
    /// Frame `index` could not be decoded; decoding resumes at the next
    /// keyframe.
    Failed(usize, String),
    /// The codec panicked at frame `index`; the video ends.
    Panicked(usize),
}

/// Decodes a file's picture packets in order (§4.1): failed frames are
/// skipped and decoding resumes at the next keyframe on a fresh decoder; a
/// codec panic ends decoding. Used by the decode thread and by tests.
pub struct FrameDecoder<'a> {
    demuxed: &'a Demuxed,
    decoder: PictureDecoder,
    waiting_for_key: bool,
    next: usize,
    ended: bool,
}

impl<'a> FrameDecoder<'a> {
    /// A decoder at the first frame.
    pub fn new(demuxed: &'a Demuxed) -> Self {
        Self {
            demuxed,
            decoder: PictureDecoder::new(demuxed.codec),
            waiting_for_key: false,
            next: 0,
            ended: false,
        }
    }

    /// Decodes the next packet into `frame` (its planes, size, index and
    /// show time). `want_picture(index)` false decodes without copying the
    /// planes out. `None` at the end.
    pub fn step(
        &mut self,
        frame: &mut YuvFrame,
        want_picture: impl Fn(usize) -> bool,
    ) -> Option<DecodeStep> {
        if self.ended {
            return None;
        }
        let index = self.next;
        let packet = self.demuxed.packets.get(index)?;
        self.next += 1;
        let codec = self.demuxed.codec;
        if self.waiting_for_key {
            if !is_keyframe(codec, packet) {
                return Some(DecodeStep::Nothing(index));
            }
            // Abyssal: resume on a fresh decoder at the next keyframe.
            self.decoder = PictureDecoder::new(codec);
            self.waiting_for_key = false;
        }
        let want = want_picture(index);
        let decoder = &mut self.decoder;
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            decoder.decode(packet, want, frame)
        }));
        Some(match outcome {
            Ok(Outcome::Picture) => {
                frame.index = index;
                frame.show_time = self.demuxed.schedule.show_time(index).unwrap_or(0.0);
                DecodeStep::Picture(index)
            }
            Ok(Outcome::Hidden) => DecodeStep::Nothing(index),
            Ok(Outcome::Failed(why)) => {
                self.waiting_for_key = true;
                DecodeStep::Failed(index, why)
            }
            Err(_) => {
                self.ended = true;
                DecodeStep::Panicked(index)
            }
        })
    }
}

/// The `video-decode` thread: every picture packet in order (§4.1).
fn decode_loop(
    demuxed: &Demuxed,
    shared: &Shared,
    clock: &PlaybackClock,
    tx: &Sender<YuvFrame>,
    recycled: &Receiver<YuvFrame>,
    path: &Path,
) {
    let mut decoder = FrameDecoder::new(demuxed);
    let mut frame = recycled.try_recv().unwrap_or_default();
    // Late: the next frame is already due, so this one would never be seen;
    // decode it for the references only (ADR 0022).
    let wanted = |index: usize| {
        !demuxed
            .schedule
            .show_time(index + 1)
            .is_some_and(|next| next <= clock.seconds())
    };
    let record_error = |index: usize| {
        let _ = shared.decode_error.compare_exchange(
            NO_ERROR,
            index as u64,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    };
    loop {
        if shared.stop.load(Ordering::Acquire) {
            return;
        }
        match decoder.step(&mut frame, wanted) {
            None => return,
            Some(DecodeStep::Picture(_)) => {
                let next = recycled.try_recv().unwrap_or_default();
                if !send_frame(tx, std::mem::replace(&mut frame, next), &shared.stop) {
                    return;
                }
            }
            Some(DecodeStep::Nothing(_)) => {}
            Some(DecodeStep::Failed(index, why)) => {
                tracing::debug!("{}: frame {index}: {why}", path.display());
                record_error(index);
            }
            Some(DecodeStep::Panicked(index)) => {
                tracing::error!(
                    "{}: the picture decoder panicked at frame {index}; the video ends",
                    path.display()
                );
                record_error(index);
                shared.aborted.store(true, Ordering::Release);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(index: usize, show_time: f64) -> YuvFrame {
        YuvFrame {
            index,
            show_time,
            ..YuvFrame::default()
        }
    }

    fn source() -> (VideoSource, Sender<YuvFrame>, Receiver<YuvFrame>, Instant) {
        let (tx, rx) = crossbeam_channel::bounded(8);
        let (recycle_tx, recycle_rx) = crossbeam_channel::bounded(8);
        let clock = Arc::new(PlaybackClock::new(None));
        let t0 = Instant::now();
        clock.start(t0);
        let source = VideoSource {
            id: 1,
            frames: rx,
            recycle: recycle_tx,
            clock,
        };
        (source, tx, recycle_rx, t0)
    }

    #[test]
    fn picker_shows_the_newest_due_frame_and_recycles_the_rest() {
        let (source, tx, recycled, t0) = source();
        for (i, t) in [0.0, 0.1, 0.2, 0.3].into_iter().enumerate() {
            tx.send(frame(i, t)).ok();
        }
        let mut picker = FramePicker::default();
        // The clock jumped to 0.25 s: frames 0 and 1 are dropped unshown.
        let shown = picker.take_due(&source, t0 + Duration::from_millis(250));
        assert_eq!(shown.map(|f| f.index), Some(2));
        let dropped: Vec<usize> = recycled.try_iter().map(|f| f.index).collect();
        assert_eq!(dropped, [0, 1]);
        // Frame 3 is kept until it is due.
        assert!(
            picker
                .take_due(&source, t0 + Duration::from_millis(260))
                .is_none()
        );
        let shown = picker.take_due(&source, t0 + Duration::from_millis(300));
        assert_eq!(shown.map(|f| f.index), Some(3));
        assert!(
            picker
                .take_due(&source, t0 + Duration::from_secs(1))
                .is_none()
        );
    }

    #[test]
    fn frame_zero_is_due_at_once() {
        let (source, tx, _recycled, t0) = source();
        tx.send(frame(0, 0.0)).ok();
        let mut picker = FramePicker::default();
        assert_eq!(picker.take_due(&source, t0).map(|f| f.index), Some(0));
    }
}
