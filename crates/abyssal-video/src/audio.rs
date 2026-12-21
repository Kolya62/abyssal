// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The video's sound: Opus packets to interleaved `f32` blocks on the
//! `video-audio` thread. Rules: `docs/specs/video-playback.md` §6.1 (no
//! pre-skip removal, no trimming; a packet that fails adds nothing).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{SendTimeoutError, Sender};

use crate::container::AudioTrack;

/// Blocks of about 100 ms (ADR 0022).
const BLOCK_SECONDS: f64 = 0.1;
/// The longest Opus packet: 120 ms.
const MAX_PACKET_SECONDS: f64 = 0.12;
/// How often a blocked send looks at the stop flag.
const POLL: Duration = Duration::from_millis(50);

/// Sends `block`, waiting while the queue is full; false when playback
/// stopped or the receiver is gone.
fn send(tx: &Sender<Vec<f32>>, mut block: Vec<f32>, stop: &AtomicBool) -> bool {
    loop {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        match tx.send_timeout(block, POLL) {
            Ok(()) => return true,
            Err(SendTimeoutError::Timeout(b)) => block = b,
            Err(SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

/// Decodes the whole track into `tx`; returns when done or stopped. The
/// channel disconnects when this returns (end of stream).
pub(crate) fn run(track: &AudioTrack, tx: &Sender<Vec<f32>>, stop: &Arc<AtomicBool>) {
    let channels = usize::from(track.channels);
    let rate = track.rate;
    let mut decoder = match opus_pure::OpusDecoder::new(rate as i32, channels) {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("video audio: Opus decoder: {e}");
            return;
        }
    };
    let max_frames = (f64::from(rate) * MAX_PACKET_SECONDS).ceil() as usize;
    let block_samples = (f64::from(rate) * BLOCK_SECONDS) as usize * channels;
    let mut pcm = vec![0.0_f32; max_frames * channels];
    let mut block = Vec::with_capacity(block_samples + pcm.len());
    for packet in &track.packets {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            decoder.decode(packet, max_frames, &mut pcm)
        }));
        match decoded {
            Ok(Ok(frames)) => block.extend_from_slice(&pcm[..(frames * channels).min(pcm.len())]),
            Ok(Err(e)) => tracing::debug!("video audio: packet skipped: {e}"),
            Err(_) => {
                tracing::warn!("video audio: the Opus decoder panicked; the sound ends");
                break;
            }
        }
        if block.len() >= block_samples {
            let full = std::mem::replace(&mut block, Vec::with_capacity(block_samples + pcm.len()));
            if !send(tx, full, stop) {
                return;
            }
        }
    }
    if !block.is_empty() {
        send(tx, block, stop);
    }
}
