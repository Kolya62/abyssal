// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Positional sound math: listener placement, the linear clamped distance
//! model, panning and the muffle low-pass.
//! Rules: `docs/specs/world-audio.md` §3.1 (listener), §4.3 (attenuation),
//! §4.4 (panning), §4.6 (muffling); `docs/specs/audio.md` §7.6.
//!
//! The original's panner (OpenAL Soft) cannot be matched exactly
//! (`world-audio.md` §19.2); Abyssal pans with the documented law of
//! [`pan_gains`].

/// Distance of the listener in front of the sound plane at zoom 1.
// Matches original behaviour: listener z = -100 / zoom (world-audio.md §3.1).
pub const LISTENER_DEPTH: f32 = 100.0;

/// Corner frequency of the muffle low-pass (`audio.md` §7.6).
// Matches original behaviour: 2nd-order low-pass at 600 Hz.
pub const MUFFLE_CORNER_HZ: f32 = 600.0;

/// The listener: world position (Y up) and its distance in front of the
/// plane the sources lie in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listener {
    /// World position (px).
    pub position: [f32; 2],
    /// z coordinate; sources are at z = 0 (negative: in front).
    pub z: f32,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            position: [0.0; 2],
            z: -LISTENER_DEPTH,
        }
    }
}

impl Listener {
    /// A listener at `position` for a camera `zoom` (§3.1).
    pub fn new(position: [f32; 2], zoom: f32) -> Self {
        Self {
            position,
            z: listener_z(zoom),
        }
    }

    /// 3-D distance to a source at `p` (z = 0).
    pub fn distance(&self, p: [f32; 2]) -> f32 {
        let (dx, dy) = (p[0] - self.position[0], p[1] - self.position[1]);
        (dx * dx + dy * dy + self.z * self.z).sqrt()
    }

    /// 2-D distance to `p` (the range gate, §4.2).
    pub fn distance_2d(&self, p: [f32; 2]) -> f32 {
        let (dx, dy) = (p[0] - self.position[0], p[1] - self.position[1]);
        (dx * dx + dy * dy).sqrt()
    }

    /// Left and right gains of a mono source at `p` ([`pan_gains`]).
    pub fn pan(&self, p: [f32; 2]) -> [f32; 2] {
        pan_gains(p[0] - self.position[0], p[1] - self.position[1], -self.z)
    }
}

/// Listener z for a camera zoom: −100 / zoom (§3.1).
pub fn listener_z(zoom: f32) -> f32 {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    -LISTENER_DEPTH / zoom
}

/// Near distance of a sound with range `range` (§4.3: 0.4 × range).
pub fn near_of(range: f32) -> f32 {
    // Matches original behaviour: near = 0.4 × range.
    0.4 * range
}

/// Linear clamped distance gain with rolloff 1 (§4.3): 1 within `near`,
/// falling linearly to 0 at `far`, 0 beyond.
pub fn distance_gain(distance: f32, near: f32, far: f32) -> f32 {
    if !distance.is_finite() {
        return 0.0;
    }
    if far <= near {
        return if distance <= near { 1.0 } else { 0.0 };
    }
    let d = distance.clamp(near, far);
    (far - d) / (far - near)
}

/// Left/right gains of a mono source offset by (dx, dy) from the listener
/// that sits `depth` in front of the plane (§4.4).
///
/// Abyssal's pan law: the lateral share p = dx / |(dx, dy, depth)| (world
/// +x is the listener's right, the vertical offset does not pan) maps to an
/// angle θ = (p + 1)·π/4; the gains are √2·cos θ and √2·sin θ, each capped
/// at 1. A centred source plays at full level on both sides, like a
/// non-positional one; a source fully to one side is silent on the other.
pub fn pan_gains(dx: f32, dy: f32, depth: f32) -> [f32; 2] {
    let len = (dx * dx + dy * dy + depth * depth).sqrt();
    let p = if len > 0.0 && len.is_finite() {
        (dx / len).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let theta = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    let s = std::f32::consts::SQRT_2;
    [(s * theta.cos()).min(1.0), (s * theta.sin()).min(1.0)]
}

/// Azimuth of a source in degrees (positive to the right), for logs and
/// tests (§18 example 1).
pub fn azimuth_degrees(dx: f32, depth: f32) -> f32 {
    dx.atan2(depth).to_degrees()
}

/// A 2nd-order Butterworth low-pass (biquad, transposed direct form II)
/// for one channel: the live replacement of the original's low-passed copy
/// (`world-audio.md` §19.2). Running it on every frame and only choosing
/// its output while muffled keeps the switch seamless.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LowPass {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl LowPass {
    /// A filter with corner `corner_hz` at sample rate `rate`.
    pub fn new(corner_hz: f32, rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        let w0 = 2.0 * std::f32::consts::PI * (corner_hz / rate).min(0.49);
        let q = std::f32::consts::FRAC_1_SQRT_2;
        let alpha = w0.sin() / (2.0 * q);
        let cos = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - cos) / 2.0 / a0,
            b1: (1.0 - cos) / a0,
            b2: (1.0 - cos) / 2.0 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// The muffle filter at `rate`.
    pub fn muffle(rate: u32) -> Self {
        Self::new(MUFFLE_CORNER_HZ, rate)
    }

    /// Filters one sample.
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        if !self.z1.is_finite() || !self.z2.is_finite() {
            self.z1 = 0.0;
            self.z2 = 0.0;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn worked_example_1_attenuation_and_zoom() {
        // world-audio.md §18 example 1.
        let listener = Listener::new([0.0, 0.0], 1.0);
        let p = [600.0, 0.0];
        assert!(listener.distance_2d(p) <= 1000.0);
        let d = listener.distance(p);
        assert!(close(d, 608.3, 0.05), "{d}");
        let g = distance_gain(d, near_of(1000.0), 1000.0);
        assert!(close(g, 0.653, 0.001), "{g}");
        assert!(close(azimuth_degrees(600.0, 100.0), 80.5, 0.1));
        let zoomed = Listener::new([0.0, 0.0], 0.5);
        assert_eq!(zoomed.z, -200.0);
        let d = zoomed.distance(p);
        assert!(close(d, 632.5, 0.05), "{d}");
        let g = distance_gain(d, 400.0, 1000.0);
        assert!(close(g, 0.613, 0.001), "{g}");
    }

    #[test]
    fn distance_gain_edges() {
        assert_eq!(distance_gain(0.0, 400.0, 1000.0), 1.0);
        assert_eq!(distance_gain(400.0, 400.0, 1000.0), 1.0);
        assert!(close(distance_gain(700.0, 400.0, 1000.0), 0.5, 1e-6));
        assert_eq!(distance_gain(1000.0, 400.0, 1000.0), 0.0);
        assert_eq!(distance_gain(3000.0, 400.0, 1000.0), 0.0);
        assert_eq!(distance_gain(f32::NAN, 400.0, 1000.0), 0.0);
        assert_eq!(distance_gain(5.0, 10.0, 10.0), 1.0);
        assert_eq!(distance_gain(15.0, 10.0, 10.0), 0.0);
    }

    #[test]
    fn worked_example_2_clamp_before_attenuation() {
        // volume 3 × soundvolume 0.5 = 1.5 → 1 → × 0.653.
        let chain = (3.0_f32 * 0.5).clamp(0.0, 1.0);
        let g = distance_gain(Listener::default().distance([600.0, 0.0]), 400.0, 1000.0);
        assert!(close(chain * g, 0.653, 0.001));
    }

    #[test]
    fn panning_law() {
        let centre = pan_gains(0.0, 0.0, 100.0);
        assert!(close(centre[0], 1.0, 1e-6) && close(centre[1], 1.0, 1e-6));
        // 100 px right at zoom 1 is 45° right.
        assert!(close(azimuth_degrees(100.0, 100.0), 45.0, 1e-4));
        let right = pan_gains(100.0, 0.0, 100.0);
        assert!(right[1] == 1.0 && right[0] < 0.4, "{right:?}");
        let left = pan_gains(-100.0, 0.0, 100.0);
        assert!(close(left[0], right[1], 1e-6) && close(left[1], right[0], 1e-6));
        // Vertical offsets do not pan.
        let below = pan_gains(0.0, -500.0, 100.0);
        assert!(close(below[0], below[1], 1e-6));
        let far_right = pan_gains(1e6, 0.0, 100.0);
        assert!(far_right[0] < 1e-3 && far_right[1] == 1.0);
    }

    #[test]
    fn low_pass_keeps_low_and_cuts_high_frequencies() {
        let rate = 48_000;
        let gain = |freq: f32| {
            let mut f = LowPass::muffle(rate);
            let mut peak = 0.0_f32;
            for n in 0..rate {
                let x = (2.0 * std::f32::consts::PI * freq * n as f32 / rate as f32).sin();
                let y = f.process(x);
                if n > rate / 2 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        assert!(gain(100.0) > 0.95);
        // −3 dB at the corner.
        assert!(close(gain(600.0), std::f32::consts::FRAC_1_SQRT_2, 0.02));
        assert!(gain(6000.0) < 0.02);
    }

    #[test]
    fn listener_z_ignores_bad_zoom() {
        assert_eq!(listener_z(2.0), -50.0);
        assert_eq!(listener_z(0.0), -100.0);
        assert_eq!(listener_z(f32::NAN), -100.0);
    }
}
