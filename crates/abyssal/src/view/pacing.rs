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
const LONGEST: Duration = Duration::from_millis(50);
/// How often it looks whether the frame was taken.
const LOOK: Duration = Duration::from_micros(100);

/// Waits until the renderer has taken the last frame.
pub fn until_taken(consumed: &dyn Fn() -> bool) {
    let made = Instant::now();
    while !consumed() && made.elapsed() < LONGEST {
        std::thread::sleep(LOOK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renderer_that_takes_nothing_does_not_stop_the_game() {
        let t = Instant::now();
        until_taken(&|| false);
        assert!(t.elapsed() >= LONGEST && t.elapsed() < 10 * LONGEST);
        let t = Instant::now();
        until_taken(&|| true);
        assert!(t.elapsed() < LONGEST);
    }
}
