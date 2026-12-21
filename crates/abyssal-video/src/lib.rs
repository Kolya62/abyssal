// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! WebM video playback: demuxing, VP8/VP9 picture decoding and Opus audio
//! decoding on worker threads, the playback clock and the frame schedule.
//!
//! Rules: `docs/specs/video-playback.md` §3–§6, §11.
//! Design (crates, threads, memory): `docs/adr/0022-video-playback.md`.
//!
//! The crate knows nothing about the GPU or the audio device: decoded
//! pictures leave as [`YuvFrame`]s through a [`VideoSource`] that the render
//! thread reads with a [`FramePicker`]; decoded sound leaves as an
//! [`AudioStream`] of interleaved `f32` blocks that the binary hands to the
//! mixer. The client thread keeps the [`VideoHandle`]; dropping it stops
//! both worker threads.

mod audio;
pub mod clock;
pub mod container;
pub mod convert;
mod decode;
mod error;
pub mod player;
pub mod schedule;

pub use clock::PlaybackClock;
pub use container::{AudioTrack, Demuxed, VideoCodec};
pub use error::OpenError;
pub use player::{
    AudioStream, DecodeStep, FrameDecoder, FramePicker, OpenedVideo, Playback, VideoHandle,
    VideoSource, VideoState, YuvFrame,
};
pub use schedule::Schedule;
