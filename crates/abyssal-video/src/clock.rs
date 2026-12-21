// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The playback clock (`docs/adr/0022-video-playback.md`, "Clock and A/V
//! sync"; `docs/specs/video-playback.md` §6.3).
//!
//! With an audio track the clock follows the frames the mixer has consumed
//! (the audio is the master). Between two mixer updates, and whenever the
//! count stops moving (voice refused, not yet started, underrun, or the
//! sound ended before the picture), the clock runs on wall time from the
//! last audio time. Without audio it is plain wall time from the start. It
//! never goes backwards. Lock-free: any thread may read it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Marks "not started" in `start_ns`.
const NOT_STARTED: u64 = u64::MAX;

/// The mixer's count of consumed source frames of a stream.
#[derive(Debug, Clone)]
pub struct AudioCounter {
    /// Source frames played so far.
    pub played: Arc<AtomicU64>,
    /// The stream's sample rate.
    pub rate: u32,
}

/// Video time shared by the client, render and decode threads.
#[derive(Debug)]
pub struct PlaybackClock {
    epoch: Instant,
    /// Start, in ns since `epoch`, or [`NOT_STARTED`].
    start_ns: AtomicU64,
    audio: Option<AudioCounter>,
    /// The audio count seen last, and when it changed (ns since `epoch`).
    seen_played: AtomicU64,
    seen_at_ns: AtomicU64,
    /// The largest time handed out (ns of video time).
    last_ns: AtomicU64,
}

impl PlaybackClock {
    /// A stopped clock; `audio` makes the mixer's count the master.
    pub fn new(audio: Option<AudioCounter>) -> Self {
        let audio = audio.filter(|a| a.rate > 0);
        Self {
            epoch: Instant::now(),
            start_ns: AtomicU64::new(NOT_STARTED),
            audio,
            seen_played: AtomicU64::new(0),
            seen_at_ns: AtomicU64::new(0),
            last_ns: AtomicU64::new(0),
        }
    }

    fn ns_since_epoch(&self, at: Instant) -> u64 {
        u64::try_from(at.saturating_duration_since(self.epoch).as_nanos()).unwrap_or(u64::MAX - 1)
    }

    /// Starts the clock at `at` (once; later calls do nothing).
    pub fn start(&self, at: Instant) {
        let ns = self.ns_since_epoch(at);
        if self
            .start_ns
            .compare_exchange(NOT_STARTED, ns, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.seen_at_ns.store(ns, Ordering::Release);
        }
    }

    /// True once [`PlaybackClock::start`] was called.
    pub fn started(&self) -> bool {
        self.start_ns.load(Ordering::Acquire) != NOT_STARTED
    }

    /// Video time in seconds at `now` (0 before the start).
    pub fn seconds_at(&self, now: Instant) -> f64 {
        let start = self.start_ns.load(Ordering::Acquire);
        if start == NOT_STARTED {
            return 0.0;
        }
        let now_ns = self.ns_since_epoch(now).max(start);
        let t = match &self.audio {
            None => now_ns - start,
            Some(audio) => {
                let played = audio.played.load(Ordering::Acquire);
                if played != self.seen_played.swap(played, Ordering::AcqRel) {
                    self.seen_at_ns.store(now_ns, Ordering::Release);
                }
                let base =
                    u64::try_from(u128::from(played) * 1_000_000_000 / u128::from(audio.rate))
                        .unwrap_or(u64::MAX / 2);
                let since = now_ns.saturating_sub(self.seen_at_ns.load(Ordering::Acquire));
                base.saturating_add(since)
            }
        };
        let previous = self.last_ns.fetch_max(t, Ordering::AcqRel);
        previous.max(t) as f64 / 1e9
    }

    /// Video time in seconds now.
    pub fn seconds(&self) -> f64 {
        self.seconds_at(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn ms(d: u64) -> Duration {
        Duration::from_millis(d)
    }

    #[test]
    fn wall_clock_without_audio() {
        let c = PlaybackClock::new(None);
        let t0 = Instant::now();
        assert_eq!(c.seconds_at(t0 + ms(500)), 0.0);
        c.start(t0);
        assert!((c.seconds_at(t0 + ms(250)) - 0.25).abs() < 1e-6);
        // A second start is ignored.
        c.start(t0 + ms(100));
        assert!((c.seconds_at(t0 + ms(300)) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn audio_is_master_while_it_plays() {
        let played = Arc::new(AtomicU64::new(0));
        let c = PlaybackClock::new(Some(AudioCounter {
            played: Arc::clone(&played),
            rate: 1000,
        }));
        let t0 = Instant::now();
        c.start(t0);
        // Before the mixer consumed anything: wall time from the start.
        assert!((c.seconds_at(t0 + ms(10)) - 0.010).abs() < 1e-6);
        // The mixer is behind wall time: the clock holds (never backwards).
        played.store(5, Ordering::Release);
        assert!((c.seconds_at(t0 + ms(12)) - 0.010).abs() < 1e-6);
        // It catches up and leads: the audio time wins.
        played.store(100, Ordering::Release);
        assert!((c.seconds_at(t0 + ms(20)) - 0.100).abs() < 1e-6);
        // Between updates it runs on from the last audio time.
        assert!((c.seconds_at(t0 + ms(30)) - 0.110).abs() < 1e-6);
    }

    #[test]
    fn stalled_audio_falls_back_to_wall_time() {
        let played = Arc::new(AtomicU64::new(0));
        let c = PlaybackClock::new(Some(AudioCounter {
            played: Arc::clone(&played),
            rate: 1000,
        }));
        let t0 = Instant::now();
        c.start(t0);
        played.store(200, Ordering::Release);
        assert!((c.seconds_at(t0 + ms(200)) - 0.2).abs() < 1e-6);
        // The sound ended (or the voice was refused): wall time continues
        // from the last audio time.
        assert!((c.seconds_at(t0 + ms(1200)) - 1.2).abs() < 1e-6);
    }

    #[test]
    fn refused_voice_runs_on_wall_time() {
        let c = PlaybackClock::new(Some(AudioCounter {
            played: Arc::new(AtomicU64::new(0)),
            rate: 48_000,
        }));
        let t0 = Instant::now();
        c.start(t0);
        assert!((c.seconds_at(t0 + ms(700)) - 0.7).abs() < 1e-6);
        // Never backwards, even for an earlier instant.
        assert!((c.seconds_at(t0 + ms(100)) - 0.7).abs() < 1e-6);
    }
}
