// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pump: state, flow setter, per-tick update and signal inputs.
//! Rules: `docs/specs/pumps-vents-oxygen.md` §3.

use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, Query};

use super::hulls::linked_hulls;
use crate::sim::power::Device;
use crate::sim::power::math::{lerp, nmin, parse_serialized_f32};
use crate::sim::water::HullState;

// Matches original behaviour: pump constants of §12.
const DEFAULT_MAX_FLOW: f32 = 80.0;
const FIXED_RATE: f32 = 60.0;
const MAX_OVERVOLTAGE: f32 = 2.0;
const NEAR_ZERO_FLOW: f32 = 0.01;
const OVERFULL_PRESSURE_RISE: f32 = 30.0;
const LETHAL_BUILD_UP: f32 = 15.0;
const TARGET_GAIN: f32 = 10.0;
const LOCK_TIME: f32 = 0.1;
const TINKERING_SPEED: f32 = 4.0;

/// State of a `Pump` component (§3.1). Whether the pump is on lives in its
/// powered component (`IsOn` and `IsActive` are one field, `power.md`
/// §2.2), so the update and the signal inputs take that [`Device`].
#[derive(Component, Debug, Clone, PartialEq)]
pub struct PumpState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// Flow percentage −100 … 100 (write through [`Self::set_flow`]).
    pub flow_percentage: f32,
    /// `MaxFlow` (px² per tick at 100 %).
    pub max_flow: f32,
    /// `Disabled`.
    pub disabled: bool,
    /// `CanCauseLethalPressure`.
    pub can_cause_lethal_pressure: bool,
    /// Target water level 0 … 100 %, set by signal (not saved).
    pub target_level: Option<f32>,
    /// Ignores every signal while set (ballast flora hook, §10).
    pub hijacked: bool,
    /// Last computed flow (px²/tick, signed).
    pub current_flow: f32,
    /// Speed lock timer (s).
    pub speed_lock: f32,
    /// Active lock timer (s).
    pub active_lock: f32,
    /// The prefab's `updatewhenbroken`.
    pub update_when_broken: bool,
    /// The prefab gives the component activity conditionals, which are not
    /// evaluated yet: such a pump is kept off (vanilla weak points, which
    /// are off at full condition).
    pub activity_conditionals: bool,
    /// The item's current hull (§2.1).
    pub hull: Option<Entity>,
    /// `PumpSpeed` item stat (talents; 1 without talents).
    pub speed_multiplier: f32,
    /// Repair tinkering strength while the item is tinkered with (hook).
    pub tinkering: Option<f32>,
    /// OnActive effects applied in this tick's update (hook for status
    /// effects, §3.3 step 13).
    pub on_active: bool,
    /// Tagged `ballast` (§8 step 3).
    pub ballast_tag: bool,
    /// The item has a connection panel (§8 step 3).
    pub has_panel: bool,
}

impl PumpState {
    /// State after loading: defaults, then the prefab element's attributes,
    /// then the saved element's, each in element order (§3.1).
    pub fn new(component: usize, prefab: &Element, saved: Option<&Element>) -> Self {
        let mut state = Self {
            component,
            flow_percentage: 0.0,
            max_flow: DEFAULT_MAX_FLOW,
            disabled: false,
            can_cause_lethal_pressure: false,
            target_level: None,
            hijacked: false,
            current_flow: 0.0,
            speed_lock: 0.0,
            active_lock: 0.0,
            update_when_broken: false,
            activity_conditionals: prefab.children.iter().any(|c| c.is("isactiveconditional")),
            hull: None,
            speed_multiplier: 1.0,
            tinkering: None,
            on_active: false,
            ballast_tag: false,
            has_panel: false,
        };
        for el in std::iter::once(prefab).chain(saved) {
            for (name, value) in &el.attributes {
                state.apply_attribute(name, value);
            }
        }
        state
    }

    fn apply_attribute(&mut self, name: &str, value: &str) {
        let f = || parse_serialized_f32(value);
        match name.to_ascii_lowercase().as_str() {
            "flowpercentage" => {
                if let Some(v) = f() {
                    self.set_flow(v);
                }
            }
            "maxflow" => {
                if let Some(v) = f() {
                    self.max_flow = v;
                }
            }
            "disabled" => self.disabled = parse_serialized_bool(value),
            "cancauselethalpressure" => {
                self.can_cause_lethal_pressure = parse_serialized_bool(value);
            }
            "updatewhenbroken" => self.update_when_broken = parse_serialized_bool(value),
            _ => {}
        }
    }

    /// Flow percentage setter (§3.2): NaN/∞ ignored, clamp, round half to
    /// even.
    pub fn set_flow(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        self.flow_percentage = value.clamp(-100.0, 100.0).round_ties_even();
    }

    /// `CurrFlow`: |current flow| while active, else 0.
    pub fn curr_flow(&self, active: bool) -> f32 {
        if active { self.current_flow.abs() } else { 0.0 }
    }

    /// `IsAutoControlled`: a lock timer is running.
    pub fn is_auto_controlled(&self) -> bool {
        self.speed_lock > 0.0 || self.active_lock > 0.0
    }

    /// The update (§3.3) with the device's voltage and the item's condition
    /// ratio. Writes the current hull's water and pressure.
    pub fn update(
        &mut self,
        dt: f32,
        device: Option<&Device>,
        voltage: f32,
        condition_ratio: f32,
        hulls: &mut Query<&mut HullState>,
    ) {
        self.on_active = false;
        // Step 1–2.
        self.speed_lock -= dt;
        self.active_lock -= dt;
        self.current_flow = 0.0;
        // Step 3.
        let Some(hull) = self.hull else {
            if self.target_level.is_some() {
                self.set_flow(0.0);
            }
            return;
        };
        // Step 4.
        if let Some(target) = self.target_level {
            let (mut w, mut v) = match hulls.get(hull) {
                Ok(h) => (h.water, h.volume()),
                Err(_) => return,
            };
            for linked in linked_hulls(hull, hulls) {
                if linked == hull {
                    continue;
                }
                if let Ok(h) = hulls.get(linked) {
                    w += h.water;
                    v += h.volume();
                }
            }
            self.set_flow((target - w / v * 100.0) * TARGET_GAIN);
        }
        // Step 5 (network timer) belongs to the server's event writer.
        // Step 6.
        let active = device.is_some_and(Device::is_active);
        if !active || self.disabled {
            return;
        }
        let Ok(mut h) = hulls.get_mut(hull) else {
            return;
        };
        // Step 7.
        if self.flow_percentage <= 0.0 && h.water <= 0.0 {
            return;
        }
        // Step 8: no minimum-voltage check (UNVERIFIED in game, §15).
        let mut p = match device {
            Some(d) if d.power_consumption > 0.0 && d.stored_min_voltage() > 0.0 => voltage,
            _ => 1.0,
        };
        p = nmin(p, MAX_OVERVOLTAGE);
        // Step 9.
        let mut f = self.flow_percentage / 100.0 * self.max_flow * p;
        if let Some(strength) = self.tinkering {
            f *= 1.0 + strength * TINKERING_SPEED;
        }
        f *= self.speed_multiplier;
        f *= lerp(0.5, 1.0, condition_ratio);
        // Step 10.
        if f.abs() < NEAR_ZERO_FLOW {
            self.current_flow = 0.0;
            return;
        }
        // Step 11.
        self.current_flow = f;
        let water = h.water + f * dt * FIXED_RATE;
        h.set_water(water);
        // Step 12.
        if self.flow_percentage > 0.0 && h.water > h.volume() {
            h.pressure += OVERFULL_PRESSURE_RISE * dt;
            if self.can_cause_lethal_pressure {
                let lethal = h.lethal + LETHAL_BUILD_UP * dt;
                h.set_lethal(lethal);
            }
        }
        // Step 13.
        self.on_active = true;
    }

    /// A signal on input `connection` (§3.4). `device` is the pump's
    /// powered component (its active flag). Returns false when the input
    /// is not one the pump handles or the pump ignored it.
    pub fn receive_signal(
        &mut self,
        connection: &str,
        value: &str,
        device: Option<&mut Device>,
    ) -> bool {
        if self.hijacked {
            return false;
        }
        match connection {
            "toggle" => {
                if let Some(d) = device {
                    let on = !d.is_active();
                    d.set_active(on);
                }
                self.active_lock = LOCK_TIME;
            }
            "set_active" => {
                if let Some(d) = device {
                    d.set_active(value != "0");
                }
                self.active_lock = LOCK_TIME;
            }
            "set_speed" => {
                let Some(v) = parse_signal_number(value) else {
                    return false;
                };
                // A field write, not the setter: no rounding, NaN passes.
                self.flow_percentage = if v.is_nan() {
                    v
                } else {
                    v.clamp(-100.0, 100.0)
                };
                self.target_level = None;
                self.speed_lock = LOCK_TIME;
            }
            "set_targetlevel" => {
                let Some(v) = parse_signal_number(value) else {
                    return false;
                };
                self.target_level = Some(inverse_lerp(-100.0, 100.0, v) * 100.0);
                self.speed_lock = LOCK_TIME;
            }
            _ => return false,
        }
        true
    }
}

/// `inverse_lerp` of §1: clamp((v − lo) / (hi − lo), 0, 1); NaN stays NaN.
fn inverse_lerp(lo: f32, hi: f32, v: f32) -> f32 {
    let t = (v - lo) / (hi - lo);
    if t.is_nan() { t } else { t.clamp(0.0, 1.0) }
}

/// A signal value parsed as a single-precision number with the invariant
/// "any" style (§3.5): white space, leading or trailing sign, parentheses
/// for negative, `,` group separators, exponent, the currency symbol `¤`,
/// and `NaN` / `Infinity` / `-Infinity` (case-insensitive). Out-of-range
/// values saturate to ±∞. The exact accepted set is UNVERIFIED (§15).
pub fn parse_signal_number(value: &str) -> Option<f32> {
    let mut v: String = value
        .trim()
        .chars()
        .filter(|c| *c != ',' && *c != '¤')
        .collect();
    v = v.trim().to_owned();
    let mut negative = false;
    if let Some(inner) = v.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        negative = true;
        v = inner.trim().to_owned();
    }
    if let Some(rest) = v.strip_suffix('-') {
        negative = !negative;
        v = rest.trim_end().to_owned();
    } else if let Some(rest) = v.strip_suffix('+') {
        v = rest.trim_end().to_owned();
    }
    if let Some(rest) = v.strip_prefix('-') {
        negative = !negative;
        v = rest.to_owned();
    } else if let Some(rest) = v.strip_prefix('+') {
        v = rest.to_owned();
    }
    let lower = v.to_ascii_lowercase();
    let magnitude = match lower.as_str() {
        "nan" => return Some(f32::NAN),
        "infinity" | "∞" => f32::INFINITY,
        "" => return None,
        _ => {
            let valid = lower
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '+' | '-'));
            if !valid || lower.starts_with('e') {
                return None;
            }
            lower.parse::<f32>().ok()?
        }
    };
    Some(if negative { -magnitude } else { magnitude })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pump() -> PumpState {
        let el = Element::default();
        PumpState::new(0, &el, None)
    }

    #[test]
    fn flow_setter_rules() {
        let mut p = pump();
        p.set_flow(-150.0);
        assert_eq!(p.flow_percentage, -100.0);
        p.set_flow(37.4);
        assert_eq!(p.flow_percentage, 37.0);
        p.set_flow(2.5);
        assert_eq!(p.flow_percentage, 2.0);
        p.set_flow(-2.5);
        assert_eq!(p.flow_percentage, -2.0);
        p.set_flow(0.5);
        assert_eq!(p.flow_percentage, 0.0);
        p.set_flow(f32::NAN);
        assert_eq!(p.flow_percentage, 0.0);
        p.set_flow(f32::INFINITY);
        assert_eq!(p.flow_percentage, 0.0);
    }

    #[test]
    fn signal_numbers() {
        assert_eq!(parse_signal_number(" 10 "), Some(10.0));
        assert_eq!(parse_signal_number("1,000"), Some(1000.0));
        assert_eq!(parse_signal_number("(5)"), Some(-5.0));
        assert_eq!(parse_signal_number("5-"), Some(-5.0));
        assert_eq!(parse_signal_number("1e2"), Some(100.0));
        assert_eq!(parse_signal_number("-Infinity"), Some(f32::NEG_INFINITY));
        assert_eq!(parse_signal_number("1e50"), Some(f32::INFINITY));
        assert!(parse_signal_number("nan").is_some_and(f32::is_nan));
        assert_eq!(parse_signal_number("abc"), None);
        assert_eq!(parse_signal_number(""), None);
    }

    #[test]
    fn target_level_mapping() {
        for (v, t) in [(-100.0, 0.0), (0.0, 50.0), (100.0, 100.0), (-20.0, 40.0)] {
            let mut p = pump();
            assert!(p.receive_signal("set_targetlevel", &format!("{v}"), None));
            assert_eq!(p.target_level, Some(t));
        }
        let mut p = pump();
        p.receive_signal("set_targetlevel", "500", None);
        assert_eq!(p.target_level, Some(100.0));
    }

    #[test]
    fn set_speed_keeps_fractions_and_clears_the_target() {
        let mut p = pump();
        p.target_level = Some(50.0);
        assert!(p.receive_signal("set_speed", "37.5", None));
        assert_eq!(p.flow_percentage, 37.5);
        assert_eq!(p.target_level, None);
        assert_eq!(p.speed_lock, LOCK_TIME);
        assert!(p.receive_signal("set_speed", "Infinity", None));
        assert_eq!(p.flow_percentage, 100.0);
        assert!(!p.receive_signal("set_speed", "fast", None));
        p.hijacked = true;
        assert!(!p.receive_signal("set_speed", "10", None));
        assert_eq!(p.flow_percentage, 100.0);
    }
}
