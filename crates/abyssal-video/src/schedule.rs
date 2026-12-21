// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! When each picture frame is shown and when playback ends.
//! Rules: `docs/specs/video-playback.md` §4.2.
//!
//! The original's library attaches to each block the interval since the
//! *previous* block, so every frame appears one interval before its own
//! timestamp: frame 0 at 0, the frames of block `k` spread evenly over
//! `[T(k−1), T(k))` with `T(−1) = 0`, and playback ends at the last frame's
//! show time.

/// Show times of all picture frames, in file order.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    show: Vec<f64>,
}

impl Schedule {
    /// The schedule of picture blocks given as `(time in seconds, frame
    /// count)` in file order. Times that go backwards (broken files) are
    /// held at the previous time so the schedule never decreases.
    pub fn from_blocks(blocks: &[(f64, usize)]) -> Self {
        let mut show = Vec::with_capacity(blocks.iter().map(|b| b.1).sum());
        let mut previous = 0.0_f64;
        for &(time, frames) in blocks {
            let time = if time.is_finite() {
                time.max(previous)
            } else {
                previous
            };
            for j in 0..frames {
                // Matches original behaviour: the duration of block k is
                // T(k) − T(k−1), split evenly between its frames.
                show.push(previous + (time - previous) * j as f64 / frames as f64);
            }
            previous = time;
        }
        Self { show }
    }

    /// Number of picture frames.
    pub fn len(&self) -> usize {
        self.show.len()
    }

    /// True when there are no picture frames.
    pub fn is_empty(&self) -> bool {
        self.show.is_empty()
    }

    /// Show time of frame `index` in seconds (`None` past the end).
    pub fn show_time(&self, index: usize) -> Option<f64> {
        self.show.get(index).copied()
    }

    /// The time playback ends: the last frame's show time (0 for an empty
    /// or one-frame video).
    pub fn end(&self) -> f64 {
        self.show.last().copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(s: &Schedule) -> Vec<i64> {
        (0..s.len())
            .map(|i| (s.show_time(i).unwrap_or(-1.0) * 1000.0).round() as i64)
            .collect()
    }

    #[test]
    fn frames_lead_by_one_interval() {
        let s = Schedule::from_blocks(&[(0.0, 1), (0.033, 1), (0.066, 1), (0.1, 1)]);
        assert_eq!(ms(&s), [0, 0, 33, 66]);
        assert!((s.end() - 0.066).abs() < 1e-9);
    }

    #[test]
    fn first_block_offset_moves_frame_one() {
        let s = Schedule::from_blocks(&[(0.007, 1), (0.040, 1), (0.073, 1)]);
        assert_eq!(ms(&s), [0, 7, 40]);
    }

    #[test]
    fn one_frame_video_ends_at_zero() {
        let s = Schedule::from_blocks(&[(0.5, 1)]);
        assert_eq!(ms(&s), [0]);
        assert_eq!(s.end(), 0.0);
        assert_eq!(Schedule::from_blocks(&[]).end(), 0.0);
    }

    #[test]
    fn laced_block_spreads_evenly() {
        // Block 1 holds 3 frames: spread over [T0, T1) = [0.1, 0.4).
        let s = Schedule::from_blocks(&[(0.1, 1), (0.4, 3), (0.5, 1)]);
        assert_eq!(ms(&s), [0, 100, 200, 300, 400]);
        // A laced first block spreads over [0, T0).
        let s = Schedule::from_blocks(&[(0.3, 3)]);
        assert_eq!(ms(&s), [0, 100, 200]);
        assert!((s.end() - 0.2).abs() < 1e-9);
    }

    #[test]
    fn backwards_times_never_decrease() {
        let s = Schedule::from_blocks(&[(0.2, 1), (0.1, 1), (f64::NAN, 1), (0.3, 1)]);
        assert_eq!(ms(&s), [0, 200, 200, 200]);
    }
}
