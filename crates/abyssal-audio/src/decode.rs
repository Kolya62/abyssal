// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! OGG Vorbis decoding into interleaved samples: 16 bits as the decoder
//! gives them for whole sounds (a round keeps hundreds of them in memory),
//! `f32` blocks for streams.

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};

use lewton::inside_ogg::OggStreamReader;

/// A decoded sound.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundData {
    /// Channels (1 or 2 in practice).
    pub channels: u16,
    /// Sample rate in Hz.
    pub rate: u32,
    /// Interleaved samples as decoded; [`level`] makes them −1…1.
    pub samples: Vec<i16>,
}

/// A decoded sample in −1…1.
pub fn level(sample: i16) -> f32 {
    f32::from(sample) / 32768.0
}

impl SoundData {
    /// Number of frames (samples per channel).
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }

    /// Length in seconds.
    pub fn duration(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }
}

/// Decoding failed.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    /// The stream is not valid OGG Vorbis.
    #[error("OGG Vorbis: {0}")]
    Vorbis(#[from] lewton::VorbisError),
    /// The file cannot be read.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The stream declares no channels or no sample rate.
    #[error("OGG Vorbis: invalid header ({channels} channels, {rate} Hz)")]
    Header {
        /// Declared channels.
        channels: u8,
        /// Declared rate.
        rate: u32,
    },
}

/// Decodes a whole OGG Vorbis file.
pub fn decode_ogg(bytes: &[u8]) -> Result<SoundData, DecodeError> {
    let mut reader = OggStreamReader::new(Cursor::new(bytes))?;
    let channels = reader.ident_hdr.audio_channels;
    let rate = reader.ident_hdr.audio_sample_rate;
    if channels == 0 || rate == 0 {
        return Err(DecodeError::Header { channels, rate });
    }
    let mut samples = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl()? {
        samples.extend(packet);
    }
    samples.shrink_to_fit();
    Ok(SoundData {
        channels: u16::from(channels),
        rate,
        samples,
    })
}

/// Frames per streamed block (≈0.1 s at 44.1 kHz).
const STREAM_BLOCK_FRAMES: usize = 4410;

/// Starts a decoder thread for a streamed sound (`audio.md` §7.2): blocks
/// go to the returned source (4 queued at most); `position` counts the
/// decoded frames (the decode position, §5.7). With `looping` decoding
/// restarts at the end; `finished` is set once decoding has ended. The
/// thread ends when the source is dropped.
pub fn spawn_stream(
    path: &std::path::Path,
    start_frame: u64,
    looping: bool,
) -> Result<
    (
        crate::mixer::StreamSource,
        std::sync::Arc<std::sync::atomic::AtomicU64>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ),
    DecodeError,
> {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    // The file is read as it plays: a track has up to 30 MB.
    let open = |path: &std::path::Path| -> Result<_, DecodeError> {
        let file = BufReader::with_capacity(READ_AHEAD, File::open(path)?);
        Ok(OggStreamReader::new(file)?)
    };
    let reader = open(path)?;
    let path = path.to_owned();
    let channels = reader.ident_hdr.audio_channels;
    let rate = reader.ident_hdr.audio_sample_rate;
    if channels == 0 || rate == 0 {
        return Err(DecodeError::Header { channels, rate });
    }
    let (tx, rx) = crossbeam_channel::bounded::<Vec<f32>>(4);
    let position = std::sync::Arc::new(AtomicU64::new(start_frame));
    let pos = std::sync::Arc::clone(&position);
    let finished = std::sync::Arc::new(AtomicBool::new(false));
    let done = std::sync::Arc::clone(&finished);
    let ch = usize::from(channels);
    let spawned = std::thread::Builder::new()
        .name("audio-stream".into())
        .spawn(move || {
            let mut reader = reader;
            let mut skip = start_frame;
            let mut decoded: u64 = 0;
            let mut block: Vec<f32> = Vec::with_capacity(STREAM_BLOCK_FRAMES * ch);
            loop {
                match reader.read_dec_packet_itl() {
                    Ok(Some(packet)) => {
                        let frames = (packet.len() / ch) as u64;
                        let mut samples = &packet[..];
                        if skip > 0 {
                            let n = skip.min(frames);
                            skip -= n;
                            samples = &samples[(n as usize * ch).min(samples.len())..];
                        }
                        block.extend(samples.iter().map(|&s| level(s)));
                        decoded += frames;
                        if block.len() >= STREAM_BLOCK_FRAMES * ch {
                            pos.store(decoded, Ordering::Relaxed);
                            if tx.send(std::mem::take(&mut block)).is_err() {
                                return;
                            }
                        }
                    }
                    Ok(None) if looping => {
                        match open(&path) {
                            Ok(r) => reader = r,
                            Err(e) => {
                                tracing::error!("restarting stream: {e}");
                                break;
                            }
                        }
                        decoded = 0;
                        if block.is_empty() && skip > 0 {
                            // The start position was past the end.
                            skip = 0;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        tracing::error!("decoding stream: {e}");
                        break;
                    }
                }
            }
            if !block.is_empty() {
                let _ = tx.send(block);
            }
            pos.store(decoded, Ordering::Relaxed);
            done.store(true, Ordering::Relaxed);
        });
    if let Err(e) = spawned {
        tracing::error!("stream thread: {e}");
    }
    Ok((
        crate::mixer::StreamSource {
            channels: u16::from(channels),
            rate,
            blocks: rx,
            played: None,
        },
        position,
        finished,
    ))
}

/// How much of a track is read at once (bytes).
const READ_AHEAD: usize = 256 * 1024;
/// An Ogg page has at most 65307 bytes, so this much of a file's end has at
/// least one whole page.
const LAST_PAGES: u64 = 128 * 1024;

/// [`ogg_length_frames`] of a file; reads only its end.
pub fn ogg_file_length(path: &std::path::Path) -> std::io::Result<Option<u64>> {
    let mut file = File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(LAST_PAGES);
    file.seek(SeekFrom::Start(from))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    Ok(ogg_length_frames(&end))
}

/// Length of an Ogg Vorbis stream in frames: the granule position of the
/// last Ogg page (`startfromrandomtime` needs it, `audio.md` §5.7).
pub fn ogg_length_frames(bytes: &[u8]) -> Option<u64> {
    let mut end = bytes.len();
    while end >= 14 {
        let start = bytes[..end].windows(4).rposition(|w| w == b"OggS")?;
        if let Some(granule) = bytes.get(start + 6..start + 14) {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(granule);
            let value = i64::from_le_bytes(raw);
            if value >= 0 {
                return u64::try_from(value).ok();
            }
        }
        end = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_from_the_last_page() {
        let mut bytes = b"junkOggS\0\0".to_vec();
        bytes.extend_from_slice(&100i64.to_le_bytes());
        bytes.extend_from_slice(b"..OggS\0\x04");
        bytes.extend_from_slice(&4410i64.to_le_bytes());
        bytes.extend_from_slice(b"tail");
        assert_eq!(ogg_length_frames(&bytes), Some(4410));
        assert_eq!(ogg_length_frames(b"nothing"), None);
    }
}
