// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! When the game view starts its next frame without a frame limit
//! (Abyssal's own).
//!
//! It prepares frames several times faster than they are drawn. Frames that
//! nobody takes only heat the processor, so the next one is begun when the
//! renderer has taken the last. (Beginning it even later, just in time to be
//! ready, made input a little fresher but lost 15 % of the frames: the
//! renderer often had to wait.)

use std::time::{Duration, Instant};

/// The renderer may stand still (a hidden window): the game goes on.
pub const LONGEST: Duration = Duration::from_millis(50);

/// How even the game view runs, for measurements
/// (`RUST_LOG=abyssal::pace=debug`): every 5 s the new frames per second,
/// the longest of them and the simulation's ticks.
#[derive(Debug, Default)]
pub struct Pace {
    started: Option<Instant>,
    last: Option<Instant>,
    /// Milliseconds of each frame and each tick since `started`.
    frames: Vec<f32>,
    ticks: Vec<f32>,
    /// How long the client thread stood still for each [`Partner`].
    waits: [Duration; 3],
}

/// Whom the client thread waits for.
#[derive(Debug, Clone, Copy)]
pub enum Partner {
    /// The sounds of a tick, made beside the particles.
    Sounds,
    /// The items, drawn beside the interface.
    Items,
    /// The renderer, to take the frame.
    Renderer,
}

impl Pace {
    fn wanted() -> bool {
        tracing::enabled!(target: "abyssal::pace", tracing::Level::DEBUG)
    }

    /// A tick took `time`.
    pub fn tick(&mut self, time: Duration) {
        if Self::wanted() {
            self.ticks.push(time.as_secs_f32() * 1000.0);
        }
    }

    /// The client thread stood still.
    pub fn waited(&mut self, partner: Partner, time: Duration) {
        self.waits[partner as usize] += time;
    }

    /// A frame is made.
    pub fn frame(&mut self) {
        if !Self::wanted() {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            self.frames.push((now - last).as_secs_f32() * 1000.0);
        }
        let started = *self.started.get_or_insert(now);
        let seconds = (now - started).as_secs_f32();
        if seconds < 5.0 {
            return;
        }
        let per_second = self.frames.len() as f32 / seconds;
        let (frame, tick) = (spread(&mut self.frames), spread(&mut self.ticks));
        let waits = std::mem::take(&mut self.waits);
        let share = waits.map(|w| 100.0 * w.as_secs_f32() / seconds);
        tracing::debug!(
            target: "abyssal::pace",
            "game view: {per_second:.1} frames/s, 99 % under {:.1} ms, longest {:.1}; ticks {:.2} ms, 99 % under {:.1}, longest {:.1}; \
             waited for sounds {:.1} %, items {:.1} %, the renderer {:.1} %",
            frame[1], frame[2], tick[0], tick[1], tick[2], share[0], share[1], share[2]
        );
        self.frames.clear();
        self.ticks.clear();
        self.started = Some(now);
    }
}

/// The mean, the 99th percentile and the largest of `times`.
fn spread(times: &mut [f32]) -> [f32; 3] {
    times.sort_by(f32::total_cmp);
    let Some(&longest) = times.last() else {
        return [0.0; 3];
    };
    let mean = times.iter().sum::<f32>() / times.len() as f32;
    [mean, times[(times.len() - 1) * 99 / 100], longest]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spread_of_times() {
        let mut times: Vec<f32> = (1..=200).rev().map(|t| t as f32).collect();
        assert_eq!(spread(&mut times), [100.5, 198.0, 200.0]);
        assert_eq!(spread(&mut []), [0.0; 3]);
    }
}
