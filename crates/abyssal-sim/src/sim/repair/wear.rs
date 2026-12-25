// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Spontaneous wear: the "in use" predicates, the stress multiplier, the
//! delay multiplier and the deterioration step.
//! Rules: `docs/specs/repair.md` §4.1–§4.3, §7.10 (forced deterioration).

use abyssal_content::talents::stats::ItemStat;
use bevy_ecs::prelude::{Entity, World};

use super::{ItemRepair, RepairEvent, RepairUnit, math, push_event, set_condition};
use crate::sim::machines::{EngineState, OxygenGeneratorState, PumpState, ReactorState};
use crate::sim::power::{ConsumerKind, PowerNet, PoweredKind, Role};
use crate::sim::talents::item_stats;
use crate::sim::{GameId, ItemCondition, TickCount};

// Matches original behaviour: deterioration batching and thresholds
// (repair.md §4.1–§4.2, §14).
/// Updates per deterioration step.
pub(crate) const STEP_INTERVAL: u32 = 10;
/// Pump: |target flow %| above this.
const PUMP_IN_USE_FLOW: f32 = 1.0;
/// Engine: |target force| above this.
const ENGINE_IN_USE_FORCE: f32 = 1.0;
/// Oxygen generator current flow, junction box voltage, battery flows,
/// reactor temperature: above this.
const IN_USE_EPSILON: f32 = 0.1;
/// Minimum wear rate during forced deterioration (per second).
const FORCED_MIN_RATE: f32 = 1.0;

/// The current total game time in seconds (the round timer has already
/// advanced in this tick's session stage).
pub(crate) fn now(world: &World) -> f64 {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    (tick + 1) as f64 * crate::sim::clock::STEP
}

/// Whether any component of the item reports "causes deterioration"
/// (§4.1 table).
fn components_cause_deterioration(world: &World, e: Entity) -> bool {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return false;
    };
    let net = world.resource::<PowerNet>();
    if let Some(i) = net.item_index(id) {
        for &d in &net.items()[i].devices {
            let Some(dev) = net.devices().get(d) else {
                continue;
            };
            let causes = match dev.kind() {
                PoweredKind::Consumer(ConsumerKind::Pump) => world
                    .get::<PumpState>(e)
                    .filter(|p| p.component == dev.component)
                    .is_some_and(|p| {
                        p.flow_percentage.abs() > PUMP_IN_USE_FLOW
                            && dev.is_active()
                            && net.has_power(dev)
                    }),
                PoweredKind::Consumer(ConsumerKind::Engine) => world
                    .get::<EngineState>(e)
                    .is_some_and(|s| s.force().abs() > ENGINE_IN_USE_FORCE),
                PoweredKind::Consumer(ConsumerKind::OxygenGenerator) => world
                    .get::<OxygenGeneratorState>(e)
                    .is_some_and(|g| g.current_flow > IN_USE_EPSILON),
                PoweredKind::Consumer(
                    ConsumerKind::Light | ConsumerKind::Fabricator | ConsumerKind::Deconstructor,
                ) => false,
                PoweredKind::Consumer(_) => net.has_power(dev),
                PoweredKind::Reactor => world
                    .get::<ReactorState>(e)
                    .is_some_and(|r| r.temperature() > IN_USE_EPSILON),
                PoweredKind::Battery => match &dev.role {
                    Role::Battery(b) => {
                        dev.curr_consumption.abs() > IN_USE_EPSILON
                            || b.current_output.abs() > IN_USE_EPSILON
                    }
                    _ => false,
                },
                PoweredKind::Transfer | PoweredKind::Relay | PoweredKind::Distributor => {
                    net.voltage(dev) > IN_USE_EPSILON
                }
            };
            if causes {
                return true;
            }
        }
    }
    // Machine components without a powered part (an engine or a reactor
    // whose powered part is missing never counts: the original's rules
    // live on the powered component).
    false
}

/// "In use" (§4.1): forced deterioration, or (outside friendly outposts
/// and the tutorial) the last-active window or a component that causes
/// deterioration.
pub(crate) fn in_use(world: &World, e: Entity, unit: &RepairUnit) -> bool {
    if unit.forced_timer > 0.0 {
        return true;
    }
    let config = world
        .get_resource::<super::RepairConfig>()
        .copied()
        .unwrap_or_default();
    if config.friendly_outpost || config.tutorial {
        return false;
    }
    unit.last_active_time > now(world) || components_cause_deterioration(world, e)
}

/// Delay multiplier (§4.2): the first engine, pump or reactor component in
/// component order decides; 1 without one.
fn delay_multiplier(world: &World, e: Entity) -> f32 {
    let mut best: Option<(usize, f32)> = None;
    let mut consider = |k: usize, m: f32| {
        if best.is_none_or(|(b, _)| k < b) {
            best = Some((k, m));
        }
    };
    if let Some(s) = world.get::<EngineState>(e) {
        consider(s.component, s.force().abs() / 100.0);
    }
    if let Some(p) = world.get::<PumpState>(e) {
        consider(p.component, p.flow_percentage.abs() / 100.0);
    }
    if let Some(r) = world.get::<ReactorState>(e) {
        consider(r.component, (r.fission_rate() + r.turbine_output()) / 200.0);
    }
    best.map_or(1.0, |(_, m)| m)
}

/// Stress values of the item's reporting components in component order
/// (§4.3): a pump reports |flow %| ÷ 100 while active (power not needed),
/// an engine |smoothed force ÷ 100 × v| with v = 1 without a min voltage,
/// else min(voltage, 1).
fn stress_reports(world: &World, e: Entity) -> Vec<f32> {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return Vec::new();
    };
    let net = world.resource::<PowerNet>();
    let mut out: Vec<(usize, f32)> = Vec::new();
    if let Some(p) = world.get::<PumpState>(e) {
        let active = net
            .device_of(id, p.component)
            .is_some_and(|d| d.is_active());
        let stress = if active {
            p.flow_percentage.abs() / 100.0
        } else {
            0.0
        };
        out.push((p.component, stress));
    }
    if let Some(s) = world.get::<EngineState>(e) {
        let v = match net.device_of(id, s.component) {
            Some(d) if d.min_voltage() > 0.0 => net.voltage(d).min(1.0),
            _ => 1.0,
        };
        out.push((s.component, (s.force() / 100.0 * v).abs()));
    }
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, s)| s).collect()
}

/// §3 step 4: the stress multiplier, once per reporting component.
pub(crate) fn update_stress(world: &mut World, e: Entity, k: usize, dt: f32) {
    let reports = stress_reports(world, e);
    if reports.is_empty() {
        return;
    }
    let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
        return;
    };
    let Some(u) = r.unit_mut(k) else { return };
    for s in reports {
        u.stress_multiplier = math::stress_step(&u.def, u.stress_multiplier, s, dt);
    }
}

/// The wear rate per second (§4.2 step 4): the deterioration speed with
/// the item's talent stats, at least 1 during forced deterioration.
fn rate(world: &World, e: Entity, unit: &RepairUnit) -> f32 {
    let r = item_stats::multiplied(
        world,
        e,
        ItemStat::DetoriationSpeed,
        unit.def.deterioration_speed,
    );
    if unit.forced_timer > 0.0 {
        r.max(FORCED_MIN_RATE)
    } else {
        r
    }
}

/// The deterioration step (§4.2) with `d` = dt × 10.
pub(crate) fn deterioration_step(world: &mut World, e: Entity, k: usize, d: f32) {
    if crate::sim::net::must_wait(world) {
        return;
    }
    let Some(c) = world.get::<ItemCondition>(e).copied() else {
        return;
    };
    if c.value <= 0.0 {
        return;
    }
    let Some(unit) = world.get::<ItemRepair>(e).and_then(|r| r.unit(k)).cloned() else {
        return;
    };
    if !in_use(world, e, &unit) {
        return;
    }
    if unit.deterioration_timer > 0.0 && unit.forced_timer <= 0.0 {
        let m = delay_multiplier(world, e);
        let ran_out = {
            let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
                return;
            };
            let Some(u) = r.unit_mut(k) else { return };
            u.deterioration_timer -= d * m;
            u.deterioration_timer <= 0.0
        };
        if ran_out && let Some(id) = world.get::<GameId>(e).map(|g| g.0) {
            push_event(world, RepairEvent::TimerElapsed { item: id });
        }
        return;
    }
    if c.ratio() * 100.0 > unit.def.min_deterioration_condition {
        let loss = rate(world, e, &unit) * unit.stress_multiplier * d;
        set_condition(world, e, c.value - loss);
    }
}

/// Wearing right now (viewer, debug readout): in use, no delay left (or
/// forced), above the floor, not broken.
pub(crate) fn is_wearing(world: &World, e: Entity, unit: &RepairUnit) -> bool {
    let Some(c) = world.get::<ItemCondition>(e) else {
        return false;
    };
    c.value > 0.0
        && (unit.deterioration_timer <= 0.0 || unit.forced_timer > 0.0)
        && c.ratio() * 100.0 > unit.def.min_deterioration_condition
        && rate(world, e, unit) > 0.0
        && in_use(world, e, unit)
}
