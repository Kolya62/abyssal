// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The power components' part of the item update, their signals and their
//! signal inputs.
//! Rules: `docs/specs/power.md` §5.2, §6.5, §7.2–7.4, §8.5, §9, §10.3, §12.

use abyssal_core::random::{GameRng, range_f32};
use bevy_ecs::prelude::Entity;

use super::device::{PoweredKind, Role};
use super::math::{lerp, nclamp, nmax, nmin, parse_signal_f32, round_i32};
use super::{ConnId, FireRequest, PowerNet, SignalOut, View};
use crate::EntityId;
use crate::sim::ItemCondition;

// Matches original behaviour: junction box overload constants (§7.3, §14).
const OVERLOAD_CHANCE: f32 = 0.01;
const OVERLOAD_DAMAGE: (f32, f32) = (10.0, 500.0);
const OVERLOAD_COOLDOWN: f32 = 5.0;
const START_GRACE: f64 = 5.0;
const EXTRA_LOAD_HOLD: f64 = 1.0;
const EXTRA_LOAD_DECAY: f32 = 1000.0;
/// Event intensity without an event manager (§7.3 step 6).
const DEFAULT_INTENSITY: f32 = 0.5;
const NETWORK_CHARGE_THRESHOLD: f32 = 0.05;

impl PowerNet {
    /// Runs the power components' item update for every item in list order
    /// (§6.5, §7.3, §8.5, §9, §10.3). `round_time` is the game time in
    /// seconds. Returns the condition changes to write back to the ECS.
    pub fn update_items(
        &mut self,
        dt: f32,
        round_time: f64,
        rng: &mut impl GameRng,
    ) -> Vec<(Entity, f32)> {
        self.signals.clear();
        self.fires.clear();
        let mut writes = Vec::new();
        for i in 0..self.items.len() {
            if self.items[i].disabled {
                continue;
            }
            for k in 0..self.items[i].devices.len() {
                let d = self.items[i].devices[k];
                self.update_device(i, d, dt, round_time, rng, &mut writes);
            }
        }
        writes
    }

    fn view_voltage(&self, d: usize) -> f32 {
        self.devices[d].voltage(&self.view())
    }

    /// The update of powered component `d` of item `i` (§5.2, §6.5, §7.3,
    /// §8.5, §10.3); its signals go to the outbox.
    pub(crate) fn update_device(
        &mut self,
        i: usize,
        d: usize,
        dt: f32,
        round_time: f64,
        rng: &mut impl GameRng,
        writes: &mut Vec<(Entity, f32)>,
    ) {
        self.devices[d].on_active = false;
        if !self.devices[d].is_active() {
            return;
        }
        let broken = self.items[i].condition <= 0.0;
        match self.devices[d].kind() {
            PoweredKind::Consumer(_) => {
                if !broken {
                    let voltage = self.view_voltage(d);
                    let dev = &mut self.devices[d];
                    dev.on_active = (dev.curr_consumption <= 0.0 && dev.power_consumption <= 0.0)
                        || voltage > dev.stored_min_voltage();
                }
            }
            PoweredKind::Battery => {
                if !broken {
                    self.update_battery(i, d);
                }
            }
            PoweredKind::Transfer | PoweredKind::Distributor => {
                if broken {
                    self.transfer_broken(i, d);
                } else {
                    self.update_transfer(i, d, dt, round_time, rng, writes);
                }
            }
            PoweredKind::Relay => {
                if broken {
                    self.transfer_broken(i, d);
                } else {
                    self.update_relay(i, d, writes);
                }
            }
            // The reactor model (`machines::reactor`, reactor.md §4, §9)
            // runs the whole update, its signals and the broken update.
            PoweredKind::Reactor => {}
        }
    }

    /// Queues a signal on an output of item `i` if the item has it.
    fn send(&mut self, i: usize, connection: &str, value: String) {
        let item = &self.items[i];
        let exists = item.connections.iter().any(|&c| {
            self.conns
                .get(c.0 as usize)
                .is_some_and(|c| c.name == connection)
        });
        if exists {
            self.signals.push(SignalOut {
                item: item.id,
                connection: connection.to_owned(),
                value,
            });
        }
    }

    /// The condition setter on the cached condition; records the write and
    /// flags the item's connections when it crossed 0. Like the item's
    /// setter (`repair.md` §1.2) it refuses writes to indestructible items
    /// and decreases of invulnerable ones; the caller applies the write
    /// through `repair::set_condition`, which runs `OnBroken`.
    fn set_condition(&mut self, i: usize, value: f32, writes: &mut Vec<(Entity, f32)>) {
        let item = &mut self.items[i];
        let (indestructible, invulnerable) = item.guard;
        if indestructible || (invulnerable && value <= item.condition) {
            return;
        }
        let mut c = ItemCondition {
            value: item.condition,
            max: item.max_condition,
        };
        let crossed = c.set(value);
        if c.value != item.condition {
            item.condition = c.value;
            writes.push((item.entity, c.value));
        }
        if crossed {
            self.flag_item(i);
        }
    }

    fn update_battery(&mut self, i: usize, d: usize) {
        let has_connections = !self.items[i].connections.is_empty();
        let out_grid_load = {
            let view = self.view();
            self.devices[d]
                .power_outs
                .first()
                .and_then(|&o| view.grid(o))
                .map_or(0.0, |g| g.load)
        };
        let dev = &mut self.devices[d];
        let Role::Battery(b) = &mut dev.role else {
            return;
        };
        let cap = b.effective_capacity();
        if (b.charge() - b.last_sent_charge).abs() / cap > NETWORK_CHARGE_THRESHOLD {
            b.last_sent_charge = b.charge();
        }
        if !has_connections {
            return;
        }
        dev.on_active = b.charge() > 0.0;
        let values = [
            ("power_value_out", round_i32(b.current_output)),
            ("load_value_out", round_i32(out_grid_load)),
            ("charge", round_i32(b.charge())),
            ("charge_%", round_i32(b.charge() / cap * 100.0)),
            (
                "charge_rate",
                round_i32(b.recharge_speed() / b.max_recharge_speed() * 100.0),
            ),
        ];
        for (name, v) in values {
            self.send(i, name, v.to_string());
        }
    }

    fn transfer_broken(&mut self, i: usize, d: usize) {
        let dev = &mut self.devices[d];
        let Some(t) = dev.role.transfer_mut() else {
            return;
        };
        t.overload = false;
        if !t.was_broken {
            t.transfer_load = 0.0;
            t.was_broken = true;
            dev.curr_consumption = 0.0;
            self.flag_transfer_item(i);
        }
    }

    /// Clears the remembered broken state after a repair (§7.3, §8.5).
    fn repaired(&mut self, i: usize, d: usize) {
        let was = self.devices[d]
            .role
            .transfer_mut()
            .is_some_and(|t| std::mem::replace(&mut t.was_broken, false));
        if was {
            self.flag_transfer_item(i);
        }
    }

    fn update_transfer(
        &mut self,
        i: usize,
        d: usize,
        dt: f32,
        round_time: f64,
        rng: &mut impl GameRng,
        writes: &mut Vec<(Entity, f32)>,
    ) {
        if let Some(t) = self.devices[d].role.transfer_mut()
            && let Some(set) = t.extra_load_set
            && round_time - set > EXTRA_LOAD_HOLD
        {
            let step = EXTRA_LOAD_DECAY * dt;
            t.extra_load = if t.extra_load > 0.0 {
                nmax(t.extra_load - step, 0.0)
            } else {
                nmin(t.extra_load + step, 0.0)
            };
        }
        self.repaired(i, d);
        self.devices[d].on_active = true;
        if matches!(self.devices[d].role, Role::Distributor(..)) {
            self.distributor_signals(i, d);
        } else {
            self.junction_box_signals(i, d);
        }
        let voltage = self.view_voltage(d);
        self.overvoltage(i, d, voltage, dt, round_time, rng, writes);
    }

    fn junction_box_signals(&mut self, i: usize, d: usize) {
        let grid = {
            let view = self.view();
            self.devices[d]
                .power_outs
                .first()
                .and_then(|&o| view.grid(o))
                .map(|g| (g.power, g.load))
        };
        let Some(t) = self.devices[d].role.transfer_mut() else {
            return;
        };
        let (power, load) = grid.unwrap_or(if t.transfer_load < 0.0 {
            (-t.transfer_load, 0.0)
        } else {
            (0.0, t.extra_load)
        });
        let power = t.power_signal.text(power);
        let load = t.load_signal.text(load);
        self.send(i, "power_value_out", power);
        self.send(i, "load_value_out", load);
    }

    fn distributor_signals(&mut self, i: usize, d: usize) {
        let (power, draw) = {
            let view = View {
                conns: &self.conns,
                grids: &self.grids,
                items: &self.items,
            };
            let power = self.devices[d]
                .power_in
                .and_then(|p| view.grid(p))
                .map_or(0.0, |g| g.power);
            let mut dev = self.devices[d].clone();
            let draw = dev.power_in.map_or(0.0, |p| dev.consumption(p, &view));
            (power, draw)
        };
        self.send(i, "power_value_out", round_i32(power).to_string());
        self.send(i, "load_value_out", round_i32(draw).to_string());
        let ratios: Vec<f32> = match &self.devices[d].role {
            Role::Distributor(_, dist) => dist.groups.iter().map(|g| g.ratio()).collect(),
            _ => Vec::new(),
        };
        let outs: Vec<String> = self.items[i]
            .connections
            .iter()
            .filter_map(|&c| self.conns.get(c.0 as usize))
            .filter(|c| c.is_output && c.name.starts_with("supply_ratio_out"))
            .map(|c| c.name.clone())
            .collect();
        for (name, ratio) in outs.into_iter().zip(ratios) {
            self.send(i, &name, round_i32(ratio * 100.0).to_string());
        }
    }

    /// Junction box overvoltage damage (§7.3 steps 1–6).
    #[allow(clippy::too_many_arguments)]
    fn overvoltage(
        &mut self,
        i: usize,
        d: usize,
        voltage: f32,
        dt: f32,
        round_time: f64,
        rng: &mut impl GameRng,
        writes: &mut Vec<(Entity, f32)>,
    ) {
        let repairable = self.items[i].repairable;
        let Some(t) = self.devices[d].role.transfer_mut() else {
            return;
        };
        if !repairable || !t.can_be_overloaded {
            return;
        }
        let overloaded = voltage > nmax(t.overload_voltage, 1.0) && round_time >= START_GRACE;
        t.overload = overloaded;
        if !overloaded {
            return;
        }
        if t.cooldown > 0.0 {
            t.cooldown -= dt;
            return;
        }
        if range_f32(rng, 0.0, 1.0) >= OVERLOAD_CHANCE {
            return;
        }
        let before = self.items[i].condition;
        let ratio = if self.items[i].max_condition > 0.0 {
            before / self.items[i].max_condition
        } else {
            0.0
        };
        let damage =
            dt * range_f32(rng, OVERLOAD_DAMAGE.0, OVERLOAD_DAMAGE.1) * lerp(5.0, 1.0, ratio);
        self.set_condition(i, before - damage, writes);
        if before > 0.0 && self.items[i].condition <= 0.0 {
            let fire_probability = match self.devices[d].role.transfer_mut() {
                Some(t) => {
                    t.cooldown = OVERLOAD_COOLDOWN;
                    t.fire_probability
                }
                None => 0.0,
            };
            if fire_probability > 0.0
                && range_f32(rng, 0.0, 1.0)
                    < lerp(fire_probability, fire_probability * 0.1, DEFAULT_INTENSITY)
            {
                let item = &self.items[i];
                self.fires.push(FireRequest {
                    item: item.id,
                    sub: item.sub,
                    position: item.position,
                });
            }
            // Then, in single player only (Abyssal has no multiplayer
            // client yet), the zap sound and the sparks.
            let id = self.items[i].id;
            self.zaps.push(id);
        }
    }

    fn update_relay(&mut self, i: usize, d: usize, writes: &mut Vec<(Entity, f32)>) {
        let out_load = {
            let view = self.view();
            self.devices[d]
                .power_outs
                .first()
                .and_then(|&o| view.grid(o))
                .map_or(0.0, |g| g.load)
        };
        let (is_on, transfer_load) = match &self.devices[d].role {
            Role::Relay(t, r) => (r.is_on, t.transfer_load),
            _ => return,
        };
        self.send(i, "state_out", if is_on { "1" } else { "0" }.to_owned());
        self.send(i, "power_value_out", round_i32(-transfer_load).to_string());
        self.send(i, "load_value_out", round_i32(out_load).to_string());
        self.repaired(i, d);
        self.devices[d].on_active = true;
        let voltage = self.view_voltage(d);
        let repairable = self.items[i].repairable;
        if let Role::Relay(t, _) = &self.devices[d].role
            && voltage > t.overload_voltage
            && t.can_be_overloaded
            && repairable
        {
            self.set_condition(i, 0.0, writes);
        }
    }

    /// Delivers a signal to item `id`'s input `connection` (§6.5, §8.5, §9)
    /// outside the signal system: relay forwards go to the outbox.
    /// Signals on power connections are ignored.
    pub fn receive_signal(&mut self, id: EntityId, connection: &str, value: &str) {
        let Some(i) = self.item_index(id) else {
            return;
        };
        let Some(conn) = self.connection_named(id, connection) else {
            return;
        };
        for k in 0..self.items[i].devices.len() {
            let d = self.items[i].devices[k];
            if let Some(out) = self.device_signal(d, conn, value) {
                self.send(i, &out, value.to_owned());
            }
        }
    }

    /// The signal handler of powered component `d` for a signal into
    /// connection `conn` (§6.5 batteries, §8.5 relays, §9 distributors).
    /// Returns the output a relay forwards the signal to. Junction boxes'
    /// pass-through and lights are handled by the signal system.
    pub(crate) fn device_signal(&mut self, d: usize, conn: ConnId, value: &str) -> Option<String> {
        let c = self.conns.get(conn.0 as usize)?;
        if c.is_power {
            return None;
        }
        let connection = c.name.clone();
        let i = self.devices.get(d)?.item;
        let ratio_index = self.items[i]
            .connections
            .iter()
            .filter_map(|&c| self.conns.get(c.0 as usize).map(|x| (c, x)))
            .filter(|(_, x)| !x.is_output && x.name.starts_with("set_supply_ratio"))
            .position(|(c, _)| c == conn);
        let broken = self.items[i].condition <= 0.0;
        let dev = &mut self.devices[d];
        let mut forward = None;
        match &mut dev.role {
            Role::Battery(b) => match connection.as_str() {
                "set_rate" => {
                    if let Some(v) = parse_signal_f32(value) {
                        let max = b.max_recharge_speed();
                        b.set_recharge_speed(nclamp(v / 100.0, 0.0, 1.0) * max);
                    }
                }
                "disable_output" => b.output_disabled = value != "0",
                _ => {}
            },
            Role::Relay(_, r) => {
                // signal-components.md §19: a broken relay ignores signals.
                if broken {
                    return None;
                }
                match connection.as_str() {
                    "toggle" => {
                        if value != "0" {
                            r.is_on = !r.is_on;
                        }
                    }
                    "set_state" => r.is_on = value != "0",
                    _ => {
                        if let Some(n) = connection.strip_prefix("signal_in")
                            && r.is_on
                        {
                            forward = Some(format!("signal_out{n}"));
                        }
                    }
                }
                if !r.is_on {
                    dev.curr_consumption = 0.0;
                }
            }
            Role::Distributor(_, dist) => {
                if let Some(k) = ratio_index
                    && let Some(v) = parse_signal_f32(value)
                    && let Some(g) = dist.groups.get_mut(k)
                {
                    g.set_ratio(v / 100.0);
                }
            }
            _ => {}
        }
        forward
    }

    /// Starts the item stage: clears the outboxes and refreshes the
    /// disabled flags.
    pub(crate) fn begin_item_stage(&mut self, mut disabled: impl FnMut(Entity) -> bool) {
        self.signals.clear();
        self.fires.clear();
        self.zaps.clear();
        for item in &mut self.items {
            item.disabled = disabled(item.entity);
        }
    }

    /// Sets "active" of a powered component; a junction-box-like component
    /// that changes also zeroes its loads and flags its connections (§3.5).
    pub fn set_active(&mut self, id: EntityId, component: usize, active: bool) {
        let Some(i) = self.item_index(id) else {
            return;
        };
        let Some(d) = self.device_index(id, component) else {
            return;
        };
        let dev = &mut self.devices[d];
        let changed = dev.is_active() != active;
        dev.set_active(active);
        if changed && let Some(t) = dev.role.transfer_mut() {
            t.transfer_load = 0.0;
            dev.curr_consumption = 0.0;
            self.flag_transfer_item(i);
        }
    }

    /// Sets the extra load of a junction-box-like component at game time
    /// `now` (§7.2).
    pub fn set_extra_load(&mut self, id: EntityId, component: usize, load: f32, now: f64) {
        if let Some(t) = self
            .device_of_mut(id, component)
            .and_then(|d| d.role.transfer_mut())
        {
            t.extra_load = load;
            t.extra_load_set = Some(now);
        }
    }
}
