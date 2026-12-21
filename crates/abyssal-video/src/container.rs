// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Opening a WebM file: tracks, picture size, every picture and audio packet
//! in memory. Rules: `docs/specs/video-playback.md` §3, §11; limits from
//! `docs/adr/0022-video-playback.md` ("Threads and data flow").

use std::io::Cursor;
use std::path::Path;

use abyssal_platform::CaseInsensitiveResolver;
use matroska_demuxer::{Frame, MatroskaFile, TrackEntry, TrackType};

use crate::error::OpenError;
use crate::schedule::Schedule;

/// Files above this size are refused (Abyssal limit, §11).
pub const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Pictures wider or taller than this are refused (Abyssal limit, §11).
pub const MAX_PICTURE_SIDE: u32 = 4096;

/// Opus sample rates a decoder can be made for (§3 step 6).
const OPUS_RATES: [u32; 5] = [8_000, 12_000, 16_000, 24_000, 48_000];

/// The picture codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    /// `V_VP8`.
    Vp8,
    /// `V_VP9`.
    Vp9,
}

/// The usable audio track (Opus, 1 or 2 channels).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrack {
    /// Sample rate.
    pub rate: u32,
    /// Channels (1 or 2).
    pub channels: u16,
    /// Opus packets in file order.
    pub packets: Vec<Vec<u8>>,
}

/// An opened file: everything playback needs, compressed.
#[derive(Debug, Clone)]
pub struct Demuxed {
    /// The picture codec.
    pub codec: VideoCodec,
    /// Display size (the pixel size when the file has none).
    pub display_size: (u32, u32),
    /// Picture packets in file order (one frame each; laced blocks are
    /// split into their frames).
    pub packets: Vec<Vec<u8>>,
    /// When each picture frame is shown.
    pub schedule: Schedule,
    /// The audio track, when it is one the player uses.
    pub audio: Option<AudioTrack>,
    /// Why an audio track is not used (silent video), for the log.
    pub audio_ignored: Option<String>,
}

/// Reads and demuxes `path` (resolved ignoring case).
pub fn open_file(path: &Path, resolver: &CaseInsensitiveResolver) -> Result<Demuxed, OpenError> {
    let resolved = resolver.resolve(path).ok_or(OpenError::NotFound)?;
    let meta = std::fs::metadata(&resolved.path).map_err(|_| OpenError::NotFound)?;
    if !meta.is_file() {
        return Err(OpenError::NotFound);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(OpenError::FileTooLarge);
    }
    let bytes = std::fs::read(&resolved.path).map_err(|_| OpenError::NotFound)?;
    demux(&bytes)
}

fn container_error(e: impl std::fmt::Display) -> OpenError {
    OpenError::Container(e.to_string())
}

/// Demuxes a whole file held in memory.
pub fn demux(bytes: &[u8]) -> Result<Demuxed, OpenError> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(OpenError::FileTooLarge);
    }
    let mut file = MatroskaFile::open(Cursor::new(bytes)).map_err(container_error)?;
    let scale = file.info().timestamp_scale().get() as f64 / 1e9;
    // §3 step 3: the first video and the first audio track in track order.
    let video = file
        .tracks()
        .iter()
        .find(|t| t.track_type() == TrackType::Video)
        .cloned()
        .ok_or(OpenError::NoVideoTrack)?;
    let codec = match video.codec_id() {
        "V_VP8" => VideoCodec::Vp8,
        "V_VP9" => VideoCodec::Vp9,
        other => return Err(OpenError::UnsupportedCodec(other.to_owned())),
    };
    let display_size = picture_size(&video)?;
    let audio_track = file
        .tracks()
        .iter()
        .find(|t| t.track_type() == TrackType::Audio)
        .cloned();
    let (audio_format, audio_ignored) = match &audio_track {
        None => (None, None),
        Some(track) => match opus_format(track) {
            Ok(format) => (Some(format), None),
            Err(why) => (None, Some(why)),
        },
    };
    let video_number = video.track_number().get();
    let audio_number = audio_format
        .and(audio_track.as_ref())
        .map(|t| t.track_number().get());

    let mut packets = Vec::new();
    let mut blocks: Vec<(f64, usize)> = Vec::new();
    let mut last_time: Option<u64> = None;
    let mut audio_packets = Vec::new();
    let mut frame = Frame::default();
    // §3 step 7: every block in file order; a laced block arrives as
    // several frames with the same time and no duration.
    while file.next_frame(&mut frame).map_err(container_error)? {
        if frame.data.is_empty() {
            continue;
        }
        if frame.track == video_number {
            let laced_with_previous = last_time == Some(frame.timestamp)
                && frame.duration.is_none()
                && !packets.is_empty();
            match blocks.last_mut() {
                Some(block) if laced_with_previous => block.1 += 1,
                _ => blocks.push((frame.timestamp as f64 * scale, 1)),
            }
            last_time = Some(frame.timestamp);
            packets.push(std::mem::take(&mut frame.data));
        } else if Some(frame.track) == audio_number {
            audio_packets.push(std::mem::take(&mut frame.data));
        }
    }
    let audio = audio_format.map(|(rate, channels)| AudioTrack {
        rate,
        channels,
        packets: audio_packets,
    });
    Ok(Demuxed {
        codec,
        display_size,
        packets,
        schedule: Schedule::from_blocks(&blocks),
        audio,
        audio_ignored,
    })
}

/// §3 step 4: the display size, falling back to the pixel size.
fn picture_size(track: &TrackEntry) -> Result<(u32, u32), OpenError> {
    let video = track.video().ok_or(OpenError::PictureTooLarge)?;
    let width = video.display_width().unwrap_or(video.pixel_width()).get();
    let height = video.display_height().unwrap_or(video.pixel_height()).get();
    let side = u64::from(MAX_PICTURE_SIDE);
    if width > side
        || height > side
        || video.pixel_width().get() > side
        || video.pixel_height().get() > side
    {
        return Err(OpenError::PictureTooLarge);
    }
    Ok((width as u32, height as u32))
}

/// §3 step 6: an Opus track with 1 or 2 channels at a rate Opus accepts;
/// anything else plays the video without sound.
fn opus_format(track: &TrackEntry) -> Result<(u32, u16), String> {
    if track.codec_id() != "A_OPUS" {
        return Err(format!("unsupported audio codec {}", track.codec_id()));
    }
    let audio = track
        .audio()
        .ok_or_else(|| "audio track without audio settings".to_owned())?;
    let frequency = audio.sampling_frequency();
    let rate = OPUS_RATES
        .into_iter()
        .find(|r| (f64::from(*r) - frequency).abs() < 0.5)
        .ok_or_else(|| format!("unsupported Opus sample rate {frequency}"))?;
    let channels = match audio.channels().get() {
        1 => 1,
        2 => 2,
        n => return Err(format!("unsupported Opus channel count {n}")),
    };
    Ok((rate, channels))
}
