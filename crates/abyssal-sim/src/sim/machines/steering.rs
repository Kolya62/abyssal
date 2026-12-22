// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Steering (nav terminals): saved flags, target velocity and steering
//! input, the manual approach, the autopilot's destinations and its
//! maintain-position mode (path following is `autopilot.rs`), the velocity
//! and position signals and their number text, and `velocity_in`.
//! Rules: `docs/specs/engine-steering.md` §7–§10, §15.

use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity};

use super::autopilot::Navigation;
use crate::sim::power::math::{lerp, parse_serialized_f32};
use crate::sim::signals::text::parse_any_float;

// Matches original behaviour: steering constants (§8–§10).
const VELOCITY_LIMIT: f32 = 100.0;
const SIGNAL_ADJUST_SPEED: f32 = 0.2;
const INSTANT_ADJUST: f32 = 0.99;
const ADJUST_GAIN: f32 = 10.0;
const VELOCITY_IN_HOLD: f64 = 1.0;
const MAINTAIN_SLOW_DOWN: f32 = 10.0;
const AUTOPILOT_LERP: f32 = 0.1;
const STEER_FAR: f32 = 500.0;
const STEER_NEAR_DIVISOR: f32 = 5.0;
const DISPLAY_PER_SIM: f32 = 100.0;
const KMH: f32 = 3.6;
const REAL_WORLD_RATIO: f32 = 0.01;
const DEFAULT_DOCKING_THRESHOLD: f32 = 1000.0;
const DEFAULT_NEUTRAL_BALLAST: f32 = 0.5;

fn length(v: [f32; 2]) -> f32 {
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

/// Vector lerp a + (b − a) × t per component.
fn lerp_v(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t)]
}

/// Limits the length of `v` to `max`.
fn clamp_length(v: [f32; 2], max: f32) -> [f32; 2] {
    let l = length(v);
    if l > max && l > 0.0 {
        [v[0] / l * max, v[1] / l * max]
    } else {
        v
    }
}

/// The selected autopilot destination (§7.4: exactly one).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// `MaintainPos`.
    Maintain,
    /// `LevelStartSelected`.
    LevelStart,
    /// `LevelEndSelected`.
    LevelEnd,
}

/// State of a `Steering` component (§7).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct SteeringState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    autopilot: bool,
    destination: Destination,
    /// The level destination selected most recently (§7.4).
    last_level: Destination,
    /// Path following.
    pub nav: Navigation,
    /// Navigating to the tactical target (§9.5).
    tactical: bool,
    /// The AI's tactical target (world px).
    pub tactical_target: Option<[f32; 2]>,
    /// Remaining time of ramming the tactical target (s).
    pub ram_timer: f32,
    /// The docking ports the AI undocks with (§11), once collected.
    pub docking_sources: Option<Vec<Entity>>,
    neutral_ballast_level: f32,
    /// `DockingAssistThreshold` (client hook).
    pub docking_assist_threshold: f32,
    target_velocity: [f32; 2],
    steering_input: [f32; 2],
    /// Steering adjust speed a.
    pub adjust_speed: f32,
    /// Position to maintain (world px).
    pub position: Option<[f32; 2]>,
    /// The position must be taken once a controlled sub appears.
    pub refresh_pending: bool,
    /// The autopilot setter asked for a position refresh (applied by the
    /// caller, which knows the submarines).
    pub needs_refresh: bool,
    /// Game time of the last `velocity_in`.
    pub last_velocity_in: Option<f64>,
    /// The character operating it (signals carry it as their sender).
    pub user: Option<Entity>,
    /// The controlled submarine of the last update (§7.2).
    pub controlled_sub: Option<usize>,
}

impl SteeringState {
    /// Builds the state from the prefab and saved elements (attributes in
    /// element order through the setters, §15 "loading saved flags").
    pub fn load(component: usize, prefab: &Element, saved: Option<&Element>) -> Self {
        let mut s = Self {
            component,
            autopilot: false,
            destination: Destination::LevelEnd,
            last_level: Destination::LevelEnd,
            nav: Navigation::default(),
            tactical: false,
            tactical_target: None,
            ram_timer: 0.0,
            docking_sources: None,
            neutral_ballast_level: DEFAULT_NEUTRAL_BALLAST,
            docking_assist_threshold: DEFAULT_DOCKING_THRESHOLD,
            target_velocity: [0.0; 2],
            steering_input: [0.0; 2],
            adjust_speed: 1.0,
            position: None,
            refresh_pending: false,
            needs_refresh: false,
            last_velocity_in: None,
            user: None,
            controlled_sub: None,
        };
        for el in std::iter::once(prefab).chain(saved) {
            for (name, value) in &el.attributes {
                let b = parse_serialized_bool(value);
                match name.to_ascii_lowercase().as_str() {
                    "autopilot" => s.set_autopilot(b),
                    "maintainpos" if b => s.select(Destination::Maintain),
                    "levelstartselected" if b => s.select(Destination::LevelStart),
                    "levelendselected" if b => s.select(Destination::LevelEnd),
                    "neutralballastlevel" => {
                        if let Some(v) = parse_serialized_f32(value) {
                            s.set_neutral_ballast_level(v);
                        }
                    }
                    "dockingassistthreshold" => {
                        if let Some(v) = parse_serialized_f32(value) {
                            s.docking_assist_threshold = v;
                        }
                    }
                    _ => {}
                }
            }
        }
        // Map load: maintain mode refreshes the position (§7.3).
        if s.maintain_pos() {
            s.needs_refresh = true;
        }
        s
    }

    /// The selected destination.
    pub fn destination(&self) -> Destination {
        self.destination
    }

    /// `MaintainPos`.
    pub fn maintain_pos(&self) -> bool {
        self.destination == Destination::Maintain
    }

    /// `LevelStartSelected`.
    pub fn level_start_selected(&self) -> bool {
        self.destination == Destination::LevelStart
    }

    /// `LevelEndSelected`.
    pub fn level_end_selected(&self) -> bool {
        self.destination == Destination::LevelEnd
    }

    /// Navigating to the tactical target.
    pub fn tactical(&self) -> bool {
        self.tactical
    }

    /// Selects a destination as a click on its radio box does (§7.4).
    /// Maintain asks for the sub's position ([`Self::needs_refresh`]).
    pub fn select(&mut self, d: Destination) {
        if d == self.destination {
            return;
        }
        self.destination = d;
        self.position = None;
        if d == Destination::Maintain {
            self.needs_refresh = true;
            return;
        }
        self.needs_refresh = false;
        // Matches original behaviour: only the level destination selected
        // last recomputes the path at once.
        if d == self.last_level {
            self.nav.recompute = true;
        }
        self.last_level = d;
    }

    /// Navigate to the level start or end (§9.5).
    pub fn set_level_destination(&mut self, d: Destination) {
        self.set_autopilot(true);
        self.position = None;
        self.needs_refresh = false;
        self.tactical = false;
        if self.destination != d {
            self.select(d);
            self.nav.recompute = true;
        }
    }

    /// Navigate to the tactical target, optionally replacing it (§9.5).
    pub fn set_tactical_destination(&mut self, target: Option<[f32; 2]>) {
        if target.is_some() {
            self.tactical_target = target;
        }
        self.set_autopilot(true);
        self.position = None;
        self.needs_refresh = false;
        if !self.tactical {
            self.tactical = true;
            self.nav.recompute = true;
        }
    }

    /// Maintain the current position unless one is being maintained (§9.5
    /// "set maintain position").
    pub fn set_maintain_position(&mut self) {
        self.select(Destination::Maintain);
        if self.position.is_none() {
            self.needs_refresh = true;
        }
        self.tactical = false;
    }

    /// Hold `position` with the autopilot on (§12 "enable maintain
    /// position").
    pub fn hold(&mut self, position: [f32; 2]) {
        self.set_autopilot(true);
        self.select(Destination::Maintain);
        self.position = Some(position);
        self.needs_refresh = false;
    }

    /// A nudge button (`machine-interfaces.md` §6.5) by `delta` (px) for a
    /// sub at `sub_pos`.
    pub fn nudge(&mut self, delta: [f32; 2], sub_pos: [f32; 2]) {
        if !(self.autopilot && self.maintain_pos()) || self.position.is_none() {
            self.hold(sub_pos);
        }
        if let Some(p) = &mut self.position {
            *p = [p[0] + delta[0], p[1] + delta[1]];
        }
    }

    /// `AutoPilot`.
    pub fn autopilot(&self) -> bool {
        self.autopilot
    }

    /// The autopilot setter (§7.1). Turning it on without a position asks
    /// for a refresh ([`Self::needs_refresh`]).
    pub fn set_autopilot(&mut self, on: bool) {
        if on == self.autopilot {
            return;
        }
        self.autopilot = on;
        if on {
            self.select(Destination::Maintain);
            if self.position.is_none() {
                self.needs_refresh = true;
            }
        } else {
            // The destination box stays selected (§7.4).
            self.position = None;
            self.needs_refresh = false;
        }
    }

    /// `NeutralBallastLevel` 0…1.
    pub fn neutral_ballast_level(&self) -> f32 {
        self.neutral_ballast_level
    }

    /// `NeutralBallastLevel` setter (clamped).
    pub fn set_neutral_ballast_level(&mut self, v: f32) {
        if !v.is_nan() {
            self.neutral_ballast_level = v.clamp(0.0, 1.0);
        }
    }

    /// Target velocity V.
    pub fn target_velocity(&self) -> [f32; 2] {
        self.target_velocity
    }

    /// Target velocity setter: components clamped ±100; an invalid value is
    /// ignored (V := 0 if V itself was invalid).
    pub fn set_target_velocity(&mut self, v: [f32; 2]) {
        if !(v[0].is_finite() && v[1].is_finite()) {
            let cur = self.target_velocity;
            if !(cur[0].is_finite() && cur[1].is_finite()) {
                self.target_velocity = [0.0; 2];
            }
            return;
        }
        self.target_velocity = [
            v[0].clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT),
            v[1].clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT),
        ];
    }

    /// Steering input S.
    pub fn steering_input(&self) -> [f32; 2] {
        self.steering_input
    }

    /// Steering input setter (same rule as V).
    pub fn set_steering_input(&mut self, v: [f32; 2]) {
        if !(v[0].is_finite() && v[1].is_finite()) {
            let cur = self.steering_input;
            if !(cur[0].is_finite() && cur[1].is_finite()) {
                self.steering_input = [0.0; 2];
            }
            return;
        }
        self.steering_input = [
            v[0].clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT),
            v[1].clamp(-VELOCITY_LIMIT, VELOCITY_LIMIT),
        ];
    }

    /// `velocity_in` overrides the autopilot.
    pub fn velocity_in_active(&self, now: f64) -> bool {
        self.last_velocity_in
            .is_some_and(|t| now - t < VELOCITY_IN_HOLD)
    }

    /// `velocity_in` (§10): "x,y", y positive down.
    pub fn receive_velocity(&mut self, value: &str, now: f64) {
        self.adjust_speed = SIGNAL_ADJUST_SPEED;
        let parts: Vec<&str> = value.split(',').collect();
        let s = if parts.len() == 2 {
            let x = parse_any_float(parts[0]).unwrap_or(0.0);
            let y = parse_any_float(parts[1]).unwrap_or(0.0);
            [x.clamp(-100.0, 100.0), (-y).clamp(-100.0, 100.0)]
        } else {
            [0.0; 2]
        };
        self.set_steering_input(s);
        let input = self.steering_input;
        self.set_target_velocity(input);
        self.last_velocity_in = Some(now);
    }

    /// Manual steering (§8 step 7): V approaches S.
    pub fn manual_step(&mut self, dt: f32) {
        self.nav.ice_spire_warning = false;
        let (s, v) = (self.steering_input, self.target_velocity);
        if s == v {
            return;
        }
        if self.adjust_speed >= INSTANT_ADJUST {
            self.set_target_velocity(s);
            return;
        }
        let d = [s[0] - v[0], s[1] - v[1]];
        let dist = length(d);
        let k = (1.0 / (1.0 - self.adjust_speed)).powi(2) * ADJUST_GAIN;
        let step = (k * dt).min(dist);
        let next = [v[0] + d[0] / dist * step, v[1] + d[1] / dist * step];
        self.set_target_velocity(next);
    }

    /// Maintain-position autopilot (§9.1) for a sub at `sub_pos` (px)
    /// moving at `sub_vel` (m/s).
    pub fn maintain_step(&mut self, sub_pos: [f32; 2], sub_vel: [f32; 2]) {
        let Some(target) = self.position else {
            return;
        };
        self.nav.ice_spire_warning = false;
        let n = steering_velocity(target, MAINTAIN_SLOW_DOWN, sub_pos, sub_vel);
        let v = lerp_v(self.target_velocity, n, AUTOPILOT_LERP);
        self.set_target_velocity(v);
    }

    /// Path following (§9.2 step 8): V approaches `wanted` (N + 100 A) and
    /// is limited to length 100.
    pub fn follow_step(&mut self, wanted: [f32; 2]) {
        let v = lerp_v(self.target_velocity, wanted, AUTOPILOT_LERP);
        self.set_target_velocity(v);
        self.set_target_velocity(clamp_length(self.target_velocity, VELOCITY_LIMIT));
    }

    /// Full speed at the tactical target (§8 step 7 "AI ramming"); false
    /// when not ramming.
    pub fn ram_step(&mut self, dt: f32, sub_pos: [f32; 2], sub_vel: [f32; 2]) -> bool {
        let Some(target) = self.tactical_target.filter(|_| self.ram_timer > 0.0) else {
            return false;
        };
        self.ram_timer -= dt;
        self.set_target_velocity(steering_velocity(target, 0.0, sub_pos, sub_vel));
        true
    }

    /// The autopilot's speed cap (§8 step 7) with user skill `u` (0…1)
    /// and the controlled sub's velocity (`None` without one).
    pub fn throttle_cap(&mut self, u: f32, sub_vel: Option<[f32; 2]>) {
        let v = self.target_velocity;
        let throttle = sub_vel.map_or(1.0, |s| {
            ((s[0] * v[0] + s[1] * v[1]) / 100.0).clamp(0.0, 1.0)
        });
        let max_speed = lerp(0.5, 1.0, u) * 100.0;
        let limit = lerp(100.0, max_speed, throttle);
        self.set_target_velocity(clamp_length(v, limit));
    }

    /// `velocity_x_out` value.
    pub fn velocity_x_out(&self, sub_flipped: bool) -> f32 {
        if sub_flipped {
            -self.target_velocity[0]
        } else {
            self.target_velocity[0]
        }
    }

    /// `velocity_y_out` value: the ballast target for vanilla wiring.
    pub fn velocity_y_out(&self) -> f32 {
        let n = self.neutral_ballast_level;
        let vy = self.target_velocity[1];
        let sign = if vy > 0.0 {
            1.0
        } else if vy < 0.0 {
            -1.0
        } else {
            0.0
        };
        lerp((n * 100.0 - 50.0) * 2.0, -100.0 * sign, vy.abs() / 100.0)
    }
}

/// Steering velocity towards `target` (§9.4) with slow-down `sigma`.
pub fn steering_velocity(
    target: [f32; 2],
    sigma: f32,
    sub_pos: [f32; 2],
    sub_vel: [f32; 2],
) -> [f32; 2] {
    let g = [
        (target[0] - sub_pos[0]) - (sub_vel[0] * DISPLAY_PER_SIM) * sigma,
        (target[1] - sub_pos[1]) - (sub_vel[1] * DISPLAY_PER_SIM) * sigma,
    ];
    let l = length(g);
    if l > STEER_FAR {
        [g[0] / l * 100.0, g[1] / l * 100.0]
    } else {
        [g[0] / STEER_NEAR_DIVISOR, g[1] / STEER_NEAR_DIVISOR]
    }
}

/// `current_velocity_x` / `_y` values (km/h; y positive down) from the
/// velocity in m/s, in the stated float order.
pub fn current_velocity(v: [f32; 2]) -> [f32; 2] {
    [
        v[0] * REAL_WORLD_RATIO * DISPLAY_PER_SIM * KMH,
        v[1] * REAL_WORLD_RATIO * DISPLAY_PER_SIM * -KMH,
    ]
}

/// `current_position_x` / `_y` values (m): x ÷ 100 and the real-world
/// depth, which without a level is −y ÷ 100 (assumption, as for
/// transducers).
pub fn current_position(p: [f32; 2], depth: Option<f32>) -> [f32; 2] {
    [
        p[0] * REAL_WORLD_RATIO,
        depth.unwrap_or(-(p[1] * REAL_WORLD_RATIO)),
    ]
}

/// The custom format `0.0000` (§10.1): first 7 significant digits
/// correctly rounded (ties to even), then 4 decimals rounded by the next
/// digit only; a negative value (−0 included) keeps its sign even when
/// it rounds to zero.
pub fn fixed4(v: f32) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let negative = v.is_sign_negative();
    let a = v.abs();
    let (mut digits, mut int_len): (Vec<u8>, i32) = if a == 0.0 {
        (vec![0], 1)
    } else {
        let s = format!("{a:.6e}");
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let exp: i32 = exp.parse().unwrap_or(0);
        let d = mantissa
            .bytes()
            .filter(u8::is_ascii_digit)
            .map(|b| b - b'0')
            .collect();
        (d, exp + 1)
    };
    if int_len <= 0 {
        let mut padded = vec![0u8; (1 - int_len) as usize];
        padded.extend_from_slice(&digits);
        digits = padded;
        int_len = 1;
    }
    let int_len = int_len as usize;
    while digits.len() < int_len + 5 {
        digits.push(0);
    }
    let round_up = digits[int_len + 4] >= 5;
    digits.truncate(int_len + 4);
    let mut int_len = int_len;
    if round_up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                int_len += 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let mut out = String::with_capacity(digits.len() + 2);
    if negative {
        out.push('-');
    }
    for (i, d) in digits.iter().enumerate() {
        if i == int_len {
            out.push('.');
        }
        out.push(char::from(b'0' + d));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = (1.0f64 / 60.0) as f32;

    fn state() -> SteeringState {
        let el = abyssal_xml::Document::parse("<Steering/>").expect("xml");
        SteeringState::load(0, &el.root, None)
    }

    #[test]
    fn fixed_four_decimals() {
        assert_eq!(fixed4(0.0), "0.0000");
        assert_eq!(fixed4(-0.0), "-0.0000");
        assert_eq!(fixed4(-0.00001), "-0.0000");
        assert_eq!(fixed4(1.000_05), "1.0001");
        assert_eq!(fixed4(12.5), "12.5000");
        assert_eq!(fixed4(-1.234_56), "-1.2346");
        assert_eq!(fixed4(0.000_05), "0.0001");
        assert_eq!(fixed4(0.000_049), "0.0000");
        assert_eq!(fixed4(9.999_96), "10.0000");
        assert_eq!(fixed4(123_456.79), "123456.8000");
        assert_eq!(fixed4(f32::NAN), "NaN");
        assert_eq!(fixed4(f32::NEG_INFINITY), "-Infinity");
        // A sub at rest sends -0.0000 on current_velocity_y.
        let v = current_velocity([0.0, 0.0]);
        assert_eq!(fixed4(v[0]), "0.0000");
        assert_eq!(fixed4(v[1]), "-0.0000");
    }

    #[test]
    fn velocity_y_out_formula() {
        let mut s = state();
        for (n, vy, expected) in [
            (0.5, 0.0, 0.0),
            (0.5, 50.0, -50.0),
            (0.5, 100.0, -100.0),
            (0.5, -100.0, 100.0),
            (0.5, -50.0, 50.0),
            (0.6, 0.0, 20.0),
            (0.0, 0.0, -100.0),
            (1.0, 0.0, 100.0),
        ] {
            s.set_neutral_ballast_level(n);
            s.set_target_velocity([0.0, vy]);
            assert!((s.velocity_y_out() - expected).abs() < 1e-4, "{n} {vy}");
        }
        s.set_target_velocity([0.0, 0.0]);
        assert_eq!(
            crate::sim::signals::text::float_text(s.velocity_x_out(true)),
            "-0"
        );
    }

    #[test]
    fn velocity_in_parses_and_negates_y() {
        let mut s = state();
        s.receive_velocity("50,20", 1.0);
        assert_eq!(s.target_velocity(), [50.0, -20.0]);
        assert!(s.velocity_in_active(1.5));
        assert!(!s.velocity_in_active(2.0));
        s.receive_velocity("garbage", 3.0);
        assert_eq!(s.target_velocity(), [0.0, 0.0]);
        s.receive_velocity("x,300", 3.0);
        assert_eq!(s.target_velocity(), [0.0, -100.0]);
        assert_eq!(s.adjust_speed, 0.2);
    }

    #[test]
    fn manual_approach_rates() {
        let mut s = state();
        s.adjust_speed = 1.0;
        s.set_steering_input([100.0, 0.0]);
        s.manual_step(DT);
        assert_eq!(s.target_velocity(), [100.0, 0.0]);
        for (a, rate) in [(0.2f32, 15.625f32), (0.6, 62.5)] {
            let mut s = state();
            s.adjust_speed = a;
            s.set_steering_input([100.0, 0.0]);
            s.manual_step(DT);
            assert!((s.target_velocity()[0] - rate * DT).abs() < 1e-3, "{a}");
        }
        // §17.2: helm 40 → a = 0.52, 100 reached in 2.30 s.
        let mut s = state();
        s.adjust_speed = lerp(0.2, 1.0, 0.4);
        s.set_steering_input([100.0, 0.0]);
        let mut ticks = 0;
        while s.target_velocity()[0] < 100.0 {
            s.manual_step(DT);
            ticks += 1;
        }
        assert!((ticks as f32 * DT - 2.30).abs() < 0.02, "{ticks}");
    }

    #[test]
    fn maintain_position_and_throttle() {
        let n = steering_velocity([1000.0, 0.0], 10.0, [0.0, 0.0], [0.0, 0.0]);
        assert_eq!(n, [100.0, 0.0]);
        let b = steering_velocity([1000.0, 0.0], 10.0, [0.0, 0.0], [2.0, 0.0]);
        assert_eq!(b, [-100.0, 0.0]);
        let near = steering_velocity([100.0, 50.0], 10.0, [0.0, 0.0], [0.0, 0.0]);
        assert_eq!(near, [20.0, 10.0]);
        let mut s = state();
        s.position = Some([1000.0, 0.0]);
        s.maintain_step([0.0, 0.0], [0.0, 0.0]);
        assert!((s.target_velocity()[0] - 10.0).abs() < 1e-5);
        // Throttle: moving fast along V with u = 0 caps V at 50.
        s.set_target_velocity([100.0, 0.0]);
        s.throttle_cap(0.0, Some([200.0, 0.0]));
        assert!((s.target_velocity()[0] - 50.0).abs() < 1e-4);
        s.set_target_velocity([100.0, 0.0]);
        s.throttle_cap(1.0, Some([200.0, 0.0]));
        assert_eq!(s.target_velocity(), [100.0, 0.0]);
    }

    #[test]
    fn autopilot_setter_and_saved_flag_order() {
        let el = abyssal_xml::Document::parse(
            r#"<Steering LevelEndSelected="True" AutoPilot="True" NeutralBallastLevel="1.7"/>"#,
        )
        .expect("xml");
        // Saved while navigating to the level end: `AutoPilot` comes last
        // and selects maintain (§15).
        let mut s = SteeringState::load(0, &el.root, None);
        assert!(s.autopilot() && s.maintain_pos() && s.needs_refresh);
        assert_eq!(s.neutral_ballast_level(), 1.0);
        s.position = Some([5.0, 5.0]);
        s.set_autopilot(false);
        assert!(s.position.is_none(), "turning off forgets the position");
        assert!(s.maintain_pos(), "the box stays selected");
        s.set_target_velocity([f32::NAN, 0.0]);
        assert_eq!(s.target_velocity(), [0.0, 0.0]);
    }

    /// §7.4: one group, level end selected at creation, and which
    /// selections recompute the path at once.
    #[test]
    fn destination_group() {
        use Destination::{LevelEnd, LevelStart, Maintain};
        let mut s = state();
        assert_eq!(s.destination(), LevelEnd);
        assert!(!s.autopilot() && !s.needs_refresh);
        // The switch turns maintain on and takes the position.
        s.set_autopilot(true);
        assert_eq!(s.destination(), Maintain);
        assert!(s.needs_refresh);
        s.position = Some([1.0, 2.0]);
        s.needs_refresh = false;
        // Back to the end, which was the last level destination.
        s.select(LevelEnd);
        assert!(s.position.is_none() && s.nav.recompute);
        s.nav.recompute = false;
        // Clicking the selected box again changes nothing.
        s.select(LevelEnd);
        assert!(s.autopilot() && !s.nav.recompute);
        // The other end keeps the old path until the timer runs out.
        s.select(LevelStart);
        assert!(s.level_start_selected() && !s.level_end_selected());
        assert!(!s.nav.recompute);
        s.select(Maintain);
        s.select(LevelStart);
        assert!(s.nav.recompute);
        // Off and on again: maintain.
        s.set_autopilot(false);
        assert!(s.level_start_selected());
        s.set_autopilot(true);
        assert!(s.maintain_pos() && s.needs_refresh);
    }

    /// §9.5: the AI's destinations always recompute when they change.
    #[test]
    fn ai_destinations() {
        let mut s = state();
        s.position = Some([1.0, 1.0]);
        s.set_level_destination(Destination::LevelStart);
        assert!(s.autopilot() && s.level_start_selected() && s.nav.recompute);
        assert!(s.position.is_none() && !s.needs_refresh);
        s.nav.recompute = false;
        s.set_level_destination(Destination::LevelStart);
        assert!(!s.nav.recompute);
        s.set_tactical_destination(Some([500.0, 0.0]));
        assert!(s.tactical() && s.nav.recompute);
        s.ram_timer = DT;
        assert!(s.ram_step(DT, [0.0; 2], [9.0, 0.0]));
        // No slow-down: |g| = 500 → g ÷ 5.
        assert_eq!(s.target_velocity(), [100.0, 0.0]);
        assert!(!s.ram_step(DT, [0.0; 2], [0.0; 2]), "the timer ran out");
        s.set_maintain_position();
        assert!(s.maintain_pos() && s.needs_refresh && !s.tactical());
        // A position that is already maintained stays.
        s.position = Some([3.0, 4.0]);
        s.needs_refresh = false;
        s.set_maintain_position();
        assert_eq!(s.position, Some([3.0, 4.0]));
        assert!(!s.needs_refresh);
    }

    #[test]
    fn nudges_move_the_position() {
        let mut s = state();
        s.nudge([0.0, 500.0], [100.0, 100.0]);
        assert!(s.autopilot() && s.maintain_pos());
        assert_eq!(s.position, Some([100.0, 600.0]));
        s.nudge([-250.0, 0.0], [0.0, 0.0]);
        assert_eq!(s.position, Some([-150.0, 600.0]));
        // From a level destination it starts at the sub again.
        s.select(Destination::LevelEnd);
        s.nudge([1.0, 0.0], [10.0, 0.0]);
        assert_eq!(s.position, Some([11.0, 0.0]));
    }

    #[test]
    fn follow_step_limits_the_length() {
        let mut s = state();
        s.set_target_velocity([100.0, 0.0]);
        s.follow_step([100.0, 1000.0]);
        let v = s.target_velocity();
        assert!((length(v) - 100.0).abs() < 1e-3);
        assert!((v[0] - v[1]).abs() < 1e-3, "{v:?}");
    }
}
