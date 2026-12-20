// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The fixed-step frame accumulator.
//! Rules: `docs/specs/game-loop.md` §1.1–1.2.

/// One simulation step in seconds (60 Hz).
pub const STEP: f64 = 1.0 / 60.0;

/// Backlog limit in seconds.
pub const MAX_BACKLOG: f64 = 0.25;

/// Turns real elapsed time into a number of fixed ticks.
#[derive(Debug, Clone, Default)]
pub struct FixedClock {
    accumulator: f64,
    alpha: f32,
}

impl FixedClock {
    /// A clock with an empty accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `elapsed` seconds and returns how many ticks to run now.
    ///
    /// A backlog above [`MAX_BACKLOG`] collapses to exactly one step: the
    /// original slows down instead of catching up (§1.2 step 1).
    pub fn advance(&mut self, elapsed: f64) -> u32 {
        if elapsed.is_finite() && elapsed > 0.0 {
            self.accumulator += elapsed;
        }
        if self.accumulator > MAX_BACKLOG {
            self.accumulator = STEP;
        }
        let mut ticks = 0;
        while self.accumulator >= STEP {
            self.accumulator -= STEP;
            ticks += 1;
        }
        self.alpha = (self.accumulator / STEP).clamp(0.0, 1.0) as f32;
        ticks
    }

    /// Interpolation factor between the last two ticks (§1.2 step 4).
    pub fn alpha(&self) -> f32 {
        self.alpha
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_steps_run_and_the_rest_is_kept() {
        let mut c = FixedClock::new();
        assert_eq!(c.advance(STEP * 2.5), 2);
        assert!((c.alpha() - 0.5).abs() < 1e-4);
        // 0.5 + 0.5 steps may round below one step; a little more is enough.
        assert_eq!(c.advance(STEP * 0.51), 1);
    }

    #[test]
    fn a_long_frame_runs_one_tick() {
        let mut c = FixedClock::new();
        assert_eq!(c.advance(1.0), 1);
        assert_eq!(c.alpha(), 0.0);
        // Exactly at the limit nothing collapses: 15 ticks, the 15th may
        // fall to rounding (§1.2).
        let mut c = FixedClock::new();
        let n = c.advance(MAX_BACKLOG);
        assert!(n == 14 || n == 15);
    }

    #[test]
    fn bad_input_is_ignored() {
        let mut c = FixedClock::new();
        assert_eq!(c.advance(f64::NAN), 0);
        assert_eq!(c.advance(-1.0), 0);
    }
}
