// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vents and oxygen generators.
//! Rules: `docs/specs/pumps-vents-oxygen.md` §4, §5.

use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, Query};

use super::hulls::connected_hulls;
use crate::sim::power::math::{lerp, nmin, parse_serialized_f32};
use crate::sim::water::{GapState, HullState};

// Matches original behaviour: vent and generator constants of §12.
const VENT_FLOW_DECAY: f32 = 1000.0;
const SMOOTHED_HOLD: f64 = 1.0;
const SMOOTHED_DECAY: f32 = 10.0;
const DEFAULT_GENERATED_AMOUNT: f32 = 400.0;
const GENERATED_AMOUNT_LIMIT: f32 = 10_000.0;
const OUTPUT_SCALE: f32 = 100.0;
const MAX_OVERVOLTAGE: f32 = 2.0;
const VENT_REFRESH: f32 = 5.0;
const CONNECTED_BUDGET: u32 = 3;

/// Oxygen percentage of a hull (`hull-water.md` §2.1: 100 at volume ≤ 0).
fn oxygen_percentage(h: &HullState) -> f32 {
    let v = h.volume();
    if v <= 0.0 {
        100.0
    } else {
        h.oxygen / v * 100.0
    }
}

/// State of a `Vent` component (§4.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct VentState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// `MaxOxygenFlowToOtherVents` (> 0: an intake).
    pub max_flow_to_others: f32,
    /// `ShouldOxygenFlowToHull`.
    pub flows_to_hull: bool,
    /// `FixedOxygenConsumptionFromOtherVents`.
    pub fixed_pull: f32,
    /// `LinkWithOtherVentsIdOrTag`, split at commas.
    pub auto_link: Vec<String>,
    /// Oxygen flow from a generator (px²/s, never negative).
    pub oxygen_flow: f32,
    /// Flow pulled from intakes in the last update (px²/s).
    pub flow_from_others: f32,
    /// Blocked time (s); written by status effects.
    pub blocked: f32,
    /// Smoothed total flow (sound and animation).
    pub smoothed_flow: f32,
    /// Game time of the last update with flow (s).
    pub last_flow_time: f64,
    /// Automatic linking has run.
    pub auto_linked: bool,
    /// The component's active flag.
    pub active: bool,
    /// The item's current hull (§2.1).
    pub hull: Option<Entity>,
    /// The item's centre (sub-local), for the in-water check.
    pub centre: [f32; 2],
    /// OnActive effects applied in this tick's update (hook).
    pub on_active: bool,
}

impl VentState {
    /// State after loading: defaults, prefab attributes, saved attributes.
    pub fn new(component: usize, prefab: &Element, saved: Option<&Element>) -> Self {
        let mut state = Self {
            component,
            max_flow_to_others: 0.0,
            flows_to_hull: true,
            fixed_pull: 0.0,
            auto_link: Vec::new(),
            oxygen_flow: 0.0,
            flow_from_others: 0.0,
            blocked: 0.0,
            smoothed_flow: 0.0,
            last_flow_time: 0.0,
            auto_linked: false,
            active: true,
            hull: None,
            centre: [0.0; 2],
            on_active: false,
        };
        for el in std::iter::once(prefab).chain(saved) {
            for (name, value) in &el.attributes {
                let f = || parse_serialized_f32(value);
                match name.to_ascii_lowercase().as_str() {
                    "maxoxygenflowtoothervents" => {
                        if let Some(v) = f() {
                            state.max_flow_to_others = v;
                        }
                    }
                    "shouldoxygenflowtohull" => {
                        state.flows_to_hull = parse_serialized_bool(value);
                    }
                    "fixedoxygenconsumptionfromothervents" => {
                        if let Some(v) = f() {
                            state.fixed_pull = v;
                        }
                    }
                    "linkwithotherventsidortag" => {
                        state.auto_link = value
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect();
                    }
                    _ => {}
                }
            }
        }
        state
    }

    /// Oxygen flow setter: negative (and NaN) → 0.
    pub fn set_oxygen_flow(&mut self, value: f32) {
        self.oxygen_flow = if value > 0.0 { value } else { 0.0 };
    }

    /// Total flow: 0 while blocked, else oxygen flow + flow from others.
    pub fn total_flow(&self) -> f32 {
        if self.blocked > 0.0 {
            0.0
        } else {
            self.oxygen_flow + self.flow_from_others
        }
    }

    /// The update (§4.3 from step 4; steps 1–3 are in [`Self::begin`]).
    /// `intakes` are the linked intakes in link order as (hull, max flow
    /// to other vents); `now` is the game time.
    pub fn update(
        &mut self,
        dt: f32,
        now: f64,
        intakes: &[(Entity, f32)],
        hulls: &mut Query<&mut HullState>,
    ) {
        let Some(hull) = self.hull else { return };
        // Step 4.
        self.on_active = self.total_flow() > 0.0;
        // Step 5.
        self.flow_from_others = 0.0;
        for &(intake_hull, max) in intakes {
            let own_percentage = hulls.get(hull).map_or(100.0, oxygen_percentage);
            let Ok(mut ih) = hulls.get_mut(intake_hull) else {
                continue;
            };
            let mut r = if self.fixed_pull > 0.0 {
                if ih.oxygen > self.fixed_pull * dt {
                    self.fixed_pull
                } else {
                    0.0
                }
            } else if self.flows_to_hull && oxygen_percentage(&ih) > own_percentage {
                ih.oxygen
            } else {
                0.0
            };
            r = nmin(max, r);
            if r > 0.0 {
                let o = ih.oxygen - r * dt;
                ih.set_oxygen(o);
                self.flow_from_others += r;
            }
        }
        // Step 6.
        let total = self.total_flow();
        if total > 0.0 {
            self.smoothed_flow = total;
            self.last_flow_time = now;
        } else if now - self.last_flow_time > SMOOTHED_HOLD {
            self.smoothed_flow = if self.smoothed_flow > 1.0 {
                lerp(self.smoothed_flow, 0.0, SMOOTHED_DECAY * dt)
            } else {
                (self.smoothed_flow - dt).max(0.0)
            };
        }
        // Step 7.
        if self.flows_to_hull
            && let Ok(mut h) = hulls.get_mut(hull)
        {
            let o = h.oxygen + total * dt;
            h.set_oxygen(o);
        }
        // Step 8.
        self.oxygen_flow = (self.oxygen_flow - VENT_FLOW_DECAY * dt).max(0.0);
    }

    /// §4.3 steps 1–2: counts the blocked time down; false when the vent
    /// has no hull or is in water (then nothing else happens).
    pub fn begin(&mut self, dt: f32, hulls: &Query<&mut HullState>) -> bool {
        self.on_active = false;
        self.blocked -= dt;
        let Some(hull) = self.hull else { return false };
        let Ok(h) = hulls.get(hull) else { return false };
        let in_water = h.water > 0.0 && self.centre[1] < h.surface;
        !in_water
    }
}

/// One entry of a generator's vent list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VentShare {
    /// The vent item.
    pub vent: Entity,
    /// Its share volume.
    pub volume: f32,
}

/// State of an `OxygenGenerator` component (§5.1). Active, voltage and
/// power draw live in its powered component.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct OxygenGeneratorState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// `GeneratedAmount` (−10 000 … 10 000).
    pub generated_amount: f32,
    /// Output this tick (px²/s).
    pub current_flow: f32,
    /// Vent list, `None` until first built.
    pub vents: Option<Vec<VentShare>>,
    /// Sum of the share volumes.
    pub total_volume: f32,
    /// Vent list refresh timer (s).
    pub refresh_timer: f32,
    /// The item's current hull (§2.1).
    pub hull: Option<Entity>,
}

impl OxygenGeneratorState {
    /// State after loading; `refresh_timer` is the construction-time draw.
    pub fn new(
        component: usize,
        prefab: &Element,
        saved: Option<&Element>,
        refresh_timer: f32,
    ) -> Self {
        let mut state = Self {
            component,
            generated_amount: DEFAULT_GENERATED_AMOUNT,
            current_flow: 0.0,
            vents: None,
            total_volume: 0.0,
            refresh_timer,
            hull: None,
        };
        for el in std::iter::once(prefab).chain(saved) {
            if let Some(v) = el.attr("generatedamount").and_then(parse_serialized_f32) {
                state.set_generated_amount(v);
            }
        }
        state
    }

    /// Generated amount setter: clamped to ±10 000 (NaN ignored).
    pub fn set_generated_amount(&mut self, value: f32) {
        if !value.is_nan() {
            self.generated_amount = value.clamp(-GENERATED_AMOUNT_LIMIT, GENERATED_AMOUNT_LIMIT);
        }
    }

    /// The output (§5.2 step 5) for a device that has power.
    pub fn output(&self, voltage: f32, power_consumption: f32, condition_ratio: f32) -> f32 {
        let factor = nmin(
            if power_consumption > 0.0 {
                voltage
            } else {
                1.0
            },
            MAX_OVERVOLTAGE,
        );
        factor * self.generated_amount * OUTPUT_SCALE * (condition_ratio * condition_ratio)
    }

    /// Builds the vent list (§5.3) from the generator's link list.
    pub fn build_vents(
        &mut self,
        links: &[Entity],
        vents: &Query<&mut VentState>,
        hulls: &Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) {
        self.total_volume = 0.0;
        let mut list: Vec<(VentShare, Entity)> = Vec::new();
        for &link in links {
            let Ok(v) = vents.get(link) else { continue };
            let Some(hull) = v.hull else { continue };
            let volume = hulls.get(hull).map_or(0.0, HullState::volume);
            self.total_volume += volume;
            list.push((VentShare { vent: link, volume }, hull));
        }
        for i in 0..list.len() {
            let (me, hull) = list[i];
            for x in connected_hulls(hull, CONNECTED_BUDGET, hulls, gaps) {
                let hosted = list
                    .iter()
                    .any(|(other, h)| other.vent != me.vent && *h == x);
                if hosted {
                    continue;
                }
                let volume = hulls.get(x).map_or(0.0, HullState::volume);
                self.total_volume += volume;
                list[i].0.volume += volume;
            }
        }
        self.vents = Some(list.into_iter().map(|(s, _)| s).collect());
    }

    /// Distribution (§5.3) of the current flow to the vents.
    pub fn distribute(
        &mut self,
        dt: f32,
        links: &[Entity],
        vents: &mut Query<&mut VentState>,
        hulls: &Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) {
        if self.vents.is_none() || self.refresh_timer < 0.0 {
            self.build_vents(links, vents, hulls, gaps);
            self.refresh_timer = VENT_REFRESH;
        }
        self.refresh_timer -= dt;
        let Some(list) = &self.vents else { return };
        if list.is_empty() || self.total_volume <= 0.0 {
            return;
        }
        for share in list {
            let Ok(mut v) = vents.get_mut(share.vent) else {
                continue;
            };
            if v.hull.is_none() {
                continue;
            }
            v.set_oxygen_flow(self.current_flow * share.volume / self.total_volume);
            v.active = true;
        }
    }

    /// The nominal flow into a vent (§5.3 helper, editor warning): generated
    /// amount × 100 × share, ignoring voltage and condition; builds the list
    /// first if it does not exist.
    pub fn nominal_vent_flow(
        &mut self,
        vent: Entity,
        links: &[Entity],
        vents: &Query<&mut VentState>,
        hulls: &Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) -> f32 {
        if self.vents.is_none() {
            self.build_vents(links, vents, hulls, gaps);
        }
        let share: f32 = self
            .vents
            .iter()
            .flatten()
            .filter(|s| s.vent == vent)
            .map(|s| s.volume)
            .sum();
        self.generated_amount * OUTPUT_SCALE * share / self.total_volume
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generator_output_by_voltage_and_condition() {
        let g = OxygenGeneratorState::new(0, &Element::default(), None, 0.0);
        assert_eq!(g.output(1.0, 1000.0, 1.0), 40_000.0);
        assert_eq!(g.output(1.5, 1000.0, 1.0), 60_000.0);
        assert_eq!(g.output(3.0, 1000.0, 1.0), 80_000.0);
        assert_eq!(g.output(0.5, 1000.0, 1.0), 20_000.0);
        assert_eq!(
            g.output(0.0, 0.0, 1.0),
            40_000.0,
            "no consumption: factor 1"
        );
        assert_eq!(g.output(1.0, 1000.0, 0.5), 10_000.0);
        assert!((g.output(1.0, 1000.0, 0.8) - 25_600.0).abs() < 0.01);
    }

    #[test]
    fn generated_amount_is_clamped() {
        let mut g = OxygenGeneratorState::new(0, &Element::default(), None, 0.0);
        g.set_generated_amount(20_000.0);
        assert_eq!(g.generated_amount, 10_000.0);
        g.set_generated_amount(f32::NAN);
        assert_eq!(g.generated_amount, 10_000.0);
    }

    #[test]
    fn vent_flow_setter_and_total() {
        let mut v = VentState::new(0, &Element::default(), None);
        v.set_oxygen_flow(-5.0);
        assert_eq!(v.oxygen_flow, 0.0);
        v.set_oxygen_flow(f32::NAN);
        assert_eq!(v.oxygen_flow, 0.0);
        v.set_oxygen_flow(100.0);
        v.flow_from_others = 10.0;
        assert_eq!(v.total_flow(), 110.0);
        v.blocked = 1.0;
        assert_eq!(v.total_flow(), 0.0);
    }
}
