// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a voice sounds like through a radio or a wall.
//! Rules: `docs/specs/net-voice.md` §6.2 ("Filters").

use super::RATE;
use crate::spatial::LowPass;

/// Corner of what is heard through walls.
// Matches original behaviour: voices are muffled at 800 Hz, other sounds at 600 Hz.
const MUFFLE_HZ: f32 = 800.0;
/// Centre of what a radio lets through.
// Matches original behaviour: 2000 Hz, 1.2 times louder.
const RADIO_HZ: f32 = 2000.0;
const RADIO_BOOST: f32 = 1.2;

/// A second-order band-pass that leaves its centre as loud as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandPass {
    pass: f32,
    back: [f32; 2],
    before: [[f32; 2]; 2],
}

impl BandPass {
    /// A filter around `centre` Hz with quality `q` at a sample rate.
    #[must_use]
    pub fn new(centre: f32, q: f32, rate: u32) -> Self {
        let turn = std::f32::consts::TAU * (centre / rate.max(1) as f32).min(0.49);
        let width = turn.sin() / (2.0 * q.max(1e-3));
        let whole = 1.0 + width;
        Self {
            pass: width / whole,
            back: [-2.0 * turn.cos() / whole, (1.0 - width) / whole],
            before: [[0.0; 2]; 2],
        }
    }

    /// Filters one sample.
    pub fn process(&mut self, x: f32) -> f32 {
        let [inputs, outputs] = &mut self.before;
        let y = self.pass * (x - inputs[1]) - self.back[0] * outputs[0] - self.back[1] * outputs[1];
        let y = if y.is_finite() { y } else { 0.0 };
        *inputs = [x, inputs[0]];
        *outputs = [y, outputs[0]];
        y
    }
}

/// The filters of one voice.
#[derive(Debug, Clone)]
pub(super) struct VoiceFilters {
    muffle: LowPass,
    radio: BandPass,
}

impl VoiceFilters {
    pub fn new() -> Self {
        Self {
            muffle: LowPass::new(MUFFLE_HZ, RATE),
            radio: BandPass::new(RADIO_HZ, std::f32::consts::FRAC_1_SQRT_2, RATE),
        }
    }

    /// Changes samples in place: louder if `gain` is above 1, then the wall, then the radio.
    pub fn apply(&mut self, samples: &mut [f32], how: super::Treatment) {
        for s in samples {
            if how.gain > 1.0 {
                *s = (*s * how.gain).clamp(-1.0, 1.0);
            }
            if how.muffled {
                *s = self.muffle.process(*s);
            }
            if how.radio {
                *s = (self.radio.process(*s) * RADIO_BOOST).clamp(-1.0, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::Treatment;

    /// The peak a tone of 0.5 comes out with.
    fn through(frequency: f32, how: Treatment) -> f32 {
        let mut filters = VoiceFilters::new();
        let mut samples: Vec<f32> = (0..RATE / 2)
            .map(|i| 0.5 * (std::f32::consts::TAU * frequency * i as f32 / RATE as f32).sin())
            .collect();
        filters.apply(&mut samples, how);
        let settled = &samples[samples.len() / 2..];
        settled.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    #[test]
    fn a_radio_takes_the_lows_and_the_highs() {
        let radio = Treatment {
            radio: true,
            ..Treatment::default()
        };
        let centre = through(2000.0, radio);
        assert!((centre - 0.6).abs() < 0.005, "{centre}");
        assert!(through(100.0, radio) < 0.05);
        assert!(through(16_000.0, radio) < 0.1);
    }

    #[test]
    fn a_wall_takes_the_highs() {
        let wall = Treatment {
            muffled: true,
            ..Treatment::default()
        };
        assert!(through(100.0, wall) > 0.49);
        let corner = through(800.0, wall);
        assert!((corner - 0.3536).abs() < 0.005, "{corner}");
        assert!(through(8000.0, wall) < 0.01);
    }

    #[test]
    fn louder_than_recorded_clips() {
        let loud = |gain| Treatment {
            gain,
            ..Treatment::default()
        };
        assert!((through(500.0, loud(1.5)) - 0.75).abs() < 1e-3);
        assert_eq!(through(500.0, loud(3.0)), 1.0);
        assert!(
            (through(500.0, loud(0.2)) - 0.5).abs() < 1e-3,
            "the mixer's"
        );
    }
}
