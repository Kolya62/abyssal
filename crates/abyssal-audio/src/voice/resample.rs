// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Changes the sample rate of what a microphone gives: windowed-sinc interpolation, which also
//! removes what the lower of the two rates cannot hold.

/// Zero crossings of the kernel on each side.
const REACH: usize = 12;
/// The most kernels kept: more exact positions are rounded to these.
const MAX_PHASES: usize = 640;
/// Part of the band that passes, so that the slope of the filter lies below the limit.
const PASS: f64 = 0.94;

/// Converts one channel from one rate to another, block by block.
#[derive(Debug, Clone)]
pub struct Resampler {
    /// Input samples per output sample as a fraction.
    step: (usize, usize),
    /// Input samples a kernel reaches to each side.
    half: usize,
    phases: usize,
    /// `phases` kernels of `2 · half` weights; none when the rates are equal.
    kernels: Vec<f32>,
    /// Input still needed.
    kept: Vec<f32>,
    /// Place of the next output sample in `kept`: whole and `step.1`-ths.
    at: (usize, usize),
}

fn common(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Resampler {
    /// From `from` Hz to `to` Hz.
    #[must_use]
    pub fn new(from: u32, to: u32) -> Self {
        let (from, to) = (from.max(1) as usize, to.max(1) as usize);
        let shared = common(from, to);
        let step = (from / shared, to / shared);
        if from == to {
            return Self {
                step,
                half: 0,
                phases: 0,
                kernels: Vec::new(),
                kept: Vec::new(),
                at: (0, 0),
            };
        }
        let cut = (to as f64 / from as f64).min(1.0) * PASS;
        let half = (REACH as f64 / cut).ceil() as usize;
        let phases = step.1.min(MAX_PHASES);
        let mut kernels = Vec::with_capacity(phases * 2 * half);
        for phase in 0..phases {
            let shift = phase as f64 / phases as f64;
            let weights: Vec<f64> = (0..2 * half)
                .map(|k| {
                    // Distance from the output sample to this input sample.
                    let x = k as f64 - (half as f64 - 1.0) - shift;
                    let turn = std::f64::consts::PI * x * cut;
                    let sinc = if turn.abs() < 1e-9 {
                        1.0
                    } else {
                        turn.sin() / turn
                    };
                    let w = std::f64::consts::PI * x / half as f64;
                    let window = 0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
                    sinc * window.max(0.0)
                })
                .collect();
            let sum: f64 = weights.iter().sum();
            kernels.extend(weights.iter().map(|w| (w / sum) as f32));
        }
        Self {
            step,
            half,
            phases,
            kernels,
            // Silence before the first sample.
            kept: vec![0.0; half - 1],
            at: (half - 1, 0),
        }
    }

    /// Takes a block and appends what it becomes.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.kernels.is_empty() {
            out.extend_from_slice(input);
            return;
        }
        self.kept.extend_from_slice(input);
        let width = 2 * self.half;
        while self.at.0 + self.half < self.kept.len() {
            let phase = self.at.1 * self.phases / self.step.1;
            let kernel = &self.kernels[phase * width..][..width];
            let samples = &self.kept[self.at.0 + 1 - self.half..][..width];
            out.push(samples.iter().zip(kernel).map(|(s, k)| s * k).sum());
            let next = self.at.1 + self.step.0;
            self.at.0 += next / self.step.1;
            self.at.1 = next % self.step.1;
        }
        let done = (self.at.0 + 1 - self.half).min(self.kept.len());
        self.kept.drain(..done);
        self.at.0 -= done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frequency: f32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| 0.5 * (std::f32::consts::TAU * frequency * i as f32 / rate as f32).sin())
            .collect()
    }

    fn convert(from: u32, input: &[f32], block: usize) -> Vec<f32> {
        let mut r = Resampler::new(from, 48_000);
        let mut out = Vec::new();
        for part in input.chunks(block) {
            r.process(part, &mut out);
        }
        out
    }

    #[test]
    fn a_tone_keeps_its_pitch_and_level_from_every_rate() {
        for from in [
            8_000, 16_000, 22_050, 44_100, 48_000, 88_200, 96_000, 192_000, 47_999,
        ] {
            let out = convert(from, &tone(from, 440.0, 0.5), 333);
            // The kernel holds back the last 13 samples of the lower rate.
            let held = 14 * (48_000 / from.min(48_000) as usize);
            assert!(out.len().abs_diff(24_000) <= held, "{from}: {}", out.len());
            // Against the ideal tone: the same phase, too.
            let ideal = tone(48_000, 440.0, 0.5);
            let worst = out[2000..20_000]
                .iter()
                .zip(&ideal[2000..])
                .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(worst < 0.01, "{from}: off by {worst}");
        }
    }

    #[test]
    fn what_the_lower_rate_cannot_hold_is_removed() {
        let out = convert(96_000, &tone(96_000, 40_000.0, 0.5), 512);
        let peak = out[2000..].iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak < 0.005, "{peak}");
    }

    #[test]
    fn the_size_of_the_blocks_does_not_matter() {
        let input = tone(44_100, 1000.0, 0.2);
        let whole = convert(44_100, &input, input.len());
        assert_eq!(convert(44_100, &input, 1), whole);
        assert_eq!(convert(44_100, &input, 441), whole);
    }
}
