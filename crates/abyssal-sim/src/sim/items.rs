// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The item stage: one loop over the item list that runs each item's
//! components in prefab component order, and the delivery of signals into
//! an item's components.
//! Rules: `docs/specs/game-loop.md` §3.3, §6.3; `docs/specs/signals.md` §7,
//! §13.
//!
//! Every item gets an [`ItemParts`] list: its modelled components in prefab
//! order, each pointing at the place its state lives (a powered component
//! in the [`PowerNet`], a door, a machine or a signal component). Powered
//! machines appear twice under one component index: the generic powered
//! part first, then the machine's own update.
//!
//! Generic signal inputs (`signals.md` §7.1) are applied once per
//! component, on its first slot, before any of its handlers: a machine
//! that adds its own handler (engine, sonar) gets "default first, then
//! own" by plugging into [`deliver`] after the slot of its powered part.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, World};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::system::SystemState;

use super::doors::{self, DoorState};
use super::machines::{
    self, DevicePart, MachineParams, MachinePart, OxygenGeneratorState, PumpState, VentState,
    devices,
};
use super::power::{ConnId, PowerNet, PoweredKind};
use super::signals::generic::{GenericInput, GenericInputs, generic_input};
use super::signals::logic::{self, LogicParts};
use super::signals::{self, Signal, SignalBus};
use super::{Disabled, EntityIndex, EntityOrder, ItemCondition, TickCount, TickSet, Unsynced};
use crate::EntityKind;

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

/// Where a component's state lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A powered component (index in the power net's powered list).
    Device(usize),
    /// The door ([`DoorState`]).
    Door,
    /// The pump ([`PumpState`]).
    Pump,
    /// The vent ([`VentState`]).
    Vent,
    /// The oxygen generator ([`OxygenGeneratorState`]).
    OxygenGenerator,
    /// `Repairable`: only its `condition_out` signal so far.
    Repairable,
    /// A signal component (index in the item's [`LogicParts`]).
    Logic(usize),
    /// A reactor, its fuel container, an engine, steering, sonar or a
    /// transducer (`machines::devices`).
    Machine(DevicePart),
    /// An item container (index among the item's containers,
    /// `item-containers.md` §7).
    Container(usize),
}

/// One modelled component of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// Index among the prefab's component elements.
    pub component: usize,
    /// Where its state lives.
    pub part: Part,
    /// `IgnoreSignals` (prefab attribute, `signals.md` §7 step 2).
    pub ignore_signals: bool,
    /// How the component takes the generic inputs (§7.1).
    pub generic: GenericInputs,
}

/// `Repairable`'s `condition_out` state (`signal-components.md` §25.5).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct RepairableOutput {
    /// The item's `MaxRepairConditionMultiplier`.
    pub multiplier: f32,
    /// The last integer sent and its text (recreated only on change).
    pub cache: Option<(i32, String)>,
}

/// An item's modelled components in prefab component order.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct ItemParts {
    /// The item's index in the power net (items with connections or
    /// powered components); `None` = it can neither send nor receive.
    pub power: Option<usize>,
    /// The components.
    pub slots: Vec<Slot>,
}

/// Builds every item's [`ItemParts`] and signal components after the power
/// net, doors and machines exist.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let hull_rects = logic::hull_rects(world);
    let mut wifi = Vec::new();
    for (sub_index, sub) in records.submarines.iter().enumerate() {
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            let power = world.resource::<PowerNet>().item_index(e.id);
            let hull = machines::hulls::find_item_hull(&hull_rects, sub_index, e.rect.center());
            let mut slots = Vec::new();
            let mut parts = LogicParts::default();
            let mut light_index = 0usize;
            let door_component = world
                .get::<DoorState>(entity)
                .and(prefab.door.as_ref())
                .map(|d| d.component);
            let pump = world.get::<PumpState>(entity).map(|p| p.component);
            let vent = world.get::<VentState>(entity).map(|v| v.component);
            let generator = world
                .get::<OxygenGeneratorState>(entity)
                .map(|g| g.component);
            for (k, def) in prefab.components.iter().enumerate() {
                let ignore_signals = def
                    .element
                    .attr("ignoresignals")
                    .is_some_and(parse_serialized_bool);
                let generic = GenericInputs::for_component(&def.name);
                let mut push = |part| {
                    slots.push(Slot {
                        component: k,
                        part,
                        ignore_signals,
                        generic,
                    });
                };
                let mut device = None;
                if let Some(p) = power {
                    let net = world.resource::<PowerNet>();
                    if let Some(d) = net.items()[p]
                        .devices
                        .iter()
                        .copied()
                        .find(|&d| net.devices()[d].component == k)
                    {
                        device = Some(d);
                        push(Part::Device(d));
                    }
                }
                if door_component == Some(k) {
                    push(Part::Door);
                }
                if pump == Some(k) {
                    push(Part::Pump);
                }
                if vent == Some(k) {
                    push(Part::Vent);
                }
                if generator == Some(k) {
                    push(Part::OxygenGenerator);
                }
                if let Some(part) = devices::part_of(world, entity, k) {
                    push(Part::Machine(part));
                }
                if let Some(c) = prefab
                    .inventory
                    .containers
                    .iter()
                    .position(|c| c.component == k)
                {
                    push(Part::Container(c));
                }
                let name = def.name.to_ascii_lowercase();
                if name == "repairable"
                    && power.is_some_and(|p| {
                        world
                            .resource::<PowerNet>()
                            .item_connection_named(p, "condition_out")
                            .is_some()
                    })
                {
                    push(Part::Repairable);
                }
                let saved = item.components.get(k).and_then(Option::as_ref);
                let cx = logic::BuildCx {
                    prefab,
                    item,
                    entity: e,
                    sub: sub_index,
                    power,
                    hull,
                    device,
                    light_index,
                };
                if name == "lightcomponent" {
                    light_index += 1;
                }
                let slot = {
                    let net = world.resource::<PowerNet>();
                    logic::build_slot(&name, k, &def.element, saved, &cx, net)
                };
                if let Some(mut slot) = slot {
                    slot.init(world);
                    let index = parts.0.len();
                    if slot.is_wifi()
                        && let Some(p) = power
                    {
                        wifi.push((entity, index, p));
                    }
                    parts.0.push(slot);
                    push(Part::Logic(index));
                }
            }
            if slots.is_empty() {
                continue;
            }
            let repairable = slots.iter().any(|s| s.part == Part::Repairable);
            let mut spawned = world.entity_mut(entity);
            if repairable {
                spawned.insert(RepairableOutput {
                    multiplier: item.max_repair_condition_multiplier,
                    cache: None,
                });
            }
            spawned.insert(ItemParts { power, slots });
            if !parts.0.is_empty() {
                spawned.insert(parts);
            }
        }
    }
    let items = world.resource::<PowerNet>().items().len();
    let mut bus = SignalBus::new(items);
    bus.wifi = wifi;
    world.insert_resource(bus);
}

/// Registers the item loop in [`TickSet::Items`].
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update_items.in_set(TickSet::Items));
}

/// The item stage (`game-loop.md` §3.3 step 5): every item that is not
/// disabled, in list order; per item its components in component order,
/// with signals delivered synchronously.
fn update_items(world: &mut World, machines: &mut SystemState<MachineParams<'static, 'static>>) {
    let tick = world.resource::<TickCount>().0;
    // The round timer has already advanced in this tick's session stage.
    let round_time = (tick + 1) as f64 * super::clock::STEP;
    world.resource_scope(|world, mut net: bevy_ecs::world::Mut<PowerNet>| {
        net.begin_item_stage(|e| world.get::<Disabled>(e).is_some());
    });
    {
        let mut bus = world.resource_mut::<SignalBus>();
        bus.time = round_time;
        bus.tick = tick;
    }
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        if world.get::<Disabled>(e).is_some() {
            continue;
        }
        let Some((power, count)) = world.get::<ItemParts>(e).map(|p| (p.power, p.slots.len()))
        else {
            continue;
        };
        for k in 0..count {
            let Some(slot) = world
                .get::<ItemParts>(e)
                .and_then(|p| p.slots.get(k).copied())
            else {
                break;
            };
            match slot.part {
                Part::Device(d) => update_device(world, power, d, round_time),
                Part::Door => {
                    if let Some(open) = doors::update_door(world, e)
                        && let Some(p) = power
                    {
                        let value = if open { "1" } else { "0" };
                        signals::send_named(world, p, "state_out", Signal::new(value));
                    }
                }
                Part::Pump => update_machine(world, machines, e, MachinePart::Pump),
                Part::Vent => update_machine(world, machines, e, MachinePart::Vent),
                Part::OxygenGenerator => {
                    update_machine(world, machines, e, MachinePart::OxygenGenerator);
                }
                Part::Repairable => update_repairable(world, e, power),
                Part::Logic(index) => {
                    if let Some(p) = power {
                        logic::update(world, p, e, index);
                    }
                }
                Part::Machine(part) => devices::update(world, e, power, part),
                Part::Container(index) => {
                    super::inventory::update_container(world, e, power, index);
                }
            }
        }
    }
}

fn update_machine(
    world: &mut World,
    state: &mut SystemState<MachineParams<'static, 'static>>,
    e: Entity,
    part: MachinePart,
) {
    if let Ok(mut params) = state.get_mut(world) {
        machines::update_part(&mut params, e, part);
    }
}

/// A powered component's update; its signals are sent right after it.
fn update_device(world: &mut World, power: Option<usize>, d: usize, round_time: f64) {
    let Some(item) = power else {
        return;
    };
    let (sends, writes) = world.resource_scope(|world, mut net: bevy_ecs::world::Mut<PowerNet>| {
        let start = net.signals.len();
        let mut writes = Vec::new();
        let mut rng = world.resource_mut::<Unsynced>();
        net.update_device(item, d, STEP, round_time, &mut rng.0, &mut writes);
        let sends: Vec<(String, String)> = net.signals[start..]
            .iter()
            .map(|s| (s.connection.clone(), s.value.clone()))
            .collect();
        (sends, writes)
    });
    for (entity, value) in writes {
        if let Some(mut c) = world.get_mut::<ItemCondition>(entity) {
            c.set(value);
        }
    }
    for (connection, value) in sends {
        signals::send_named(world, item, &connection, Signal::new(value));
    }
}

/// `Repairable`'s `condition_out` (`signal-components.md` §25.5): every
/// tick, also while broken, the condition as a truncated percentage of
/// the max condition without the repair multiplier m, i.e. condition ÷
/// (max ÷ m) × 100 (above 100 after a boosted repair).
fn update_repairable(world: &mut World, e: Entity, power: Option<usize>) {
    let (Some(item), Some(c)) = (power, world.get::<ItemCondition>(e).copied()) else {
        return;
    };
    let Some(mut out) = world.get_mut::<RepairableOutput>(e) else {
        return;
    };
    let base = c.max / out.multiplier;
    // A float-to-integer conversion that saturates (NaN → 0).
    let percent = (c.value / base * 100.0) as i32;
    let text = match &out.cache {
        Some((v, text)) if *v == percent => text.clone(),
        _ => {
            let text = percent.to_string();
            out.cache = Some((percent, text.clone()));
            text
        }
    };
    signals::send_named(world, item, "condition_out", Signal::new(text));
}

/// Delivers `signal` into connection `conn` of item `item` (`signals.md` §7):
/// every component in component order, unless it ignores signals.
/// `skip_plain_transfer` leaves out plain junction-box components (the
/// pass-through of §9.3).
pub(crate) fn deliver(
    world: &mut World,
    item: usize,
    conn: ConnId,
    signal: &Signal,
    skip_plain_transfer: bool,
) {
    let (entity, name) = {
        let net = world.resource::<PowerNet>();
        let (Some(i), Some(c)) = (
            net.items().get(item),
            net.connections().get(conn.0 as usize),
        ) else {
            return;
        };
        (i.entity, c.name.clone())
    };
    world.resource_mut::<SignalBus>().stats.deliveries += 1;
    let count = world.get::<ItemParts>(entity).map_or(0, |p| p.slots.len());
    for k in 0..count {
        let Some(slot) = world
            .get::<ItemParts>(entity)
            .and_then(|p| p.slots.get(k).copied())
        else {
            break;
        };
        if slot.ignore_signals {
            continue;
        }
        let first_of_component = k == 0
            || world
                .get::<ItemParts>(entity)
                .and_then(|p| p.slots.get(k - 1))
                .is_none_or(|prev| prev.component != slot.component);
        if first_of_component
            && slot.generic.reaches_default(&name)
            && let Some(input) = generic_input(&name, &signal.value)
        {
            apply_generic(world, entity, slot.part, &name, &signal.value, input);
        }
        match slot.part {
            Part::Device(d) => device_signal(world, item, d, conn, signal, skip_plain_transfer),
            Part::Door => doors::door_signal(world, entity, &name, signal),
            Part::Pump => {
                if let Some(id) = world.get::<super::GameId>(entity).map(|g| g.0) {
                    machines::pump_signal(world, entity, id, &name, &signal.value);
                }
            }
            // Vents and oxygen generators have only the generic inputs,
            // applied above on their active flag.
            // Container inputs use the item (item use rules: hook).
            Part::Vent | Part::OxygenGenerator | Part::Repairable | Part::Container(_) => {}
            Part::Logic(index) => logic::receive(world, item, entity, index, conn, &name, signal),
            Part::Machine(part) => devices::signal(world, entity, part, &name, signal),
        }
    }
    // Receiver-side connection effects (§7 step 3) need status effects,
    // which do not exist yet.
}

/// A generic input (§7.1) on the active flag of the component whose first
/// slot is `part`.
fn apply_generic(
    world: &mut World,
    entity: Entity,
    part: Part,
    name: &str,
    value: &str,
    input: GenericInput,
) {
    if input == GenericInput::Use {
        // "Use" the item once: needs the item use rules (OnUse effects,
        // weapons), which do not exist yet.
        return;
    }
    match part {
        Part::Device(d) => {
            let mut net = world.resource_mut::<PowerNet>();
            if let Some(dev) = net.devices_mut().get_mut(d)
                && let Some(on) = input.active_after(dev.is_active())
            {
                dev.set_active(on);
            }
        }
        Part::Vent => {
            machines::vent_signal(world, entity, name, value);
        }
        Part::Logic(index) => {
            if let Some(mut parts) = world.get_mut::<LogicParts>(entity)
                && let Some(slot) = parts.0.get_mut(index)
                && let Some(on) = input.active_after(slot.active)
            {
                slot.active = on;
            }
        }
        // The door, the pump and the repairable replace the default
        // handler; the oxygen generator's first slot is its powered part.
        // The machine parts' first slot is their powered part.
        Part::Door
        | Part::Pump
        | Part::OxygenGenerator
        | Part::Repairable
        | Part::Machine(_)
        | Part::Container(_) => {}
    }
}

/// The signal handler of a powered component.
fn device_signal(
    world: &mut World,
    item: usize,
    d: usize,
    conn: ConnId,
    signal: &Signal,
    skip_plain_transfer: bool,
) {
    let kind = match world.resource::<PowerNet>().devices().get(d) {
        Some(dev) => dev.kind(),
        None => return,
    };
    match kind {
        PoweredKind::Transfer => {
            if !skip_plain_transfer {
                signals::junction_pass_through(world, item, conn, signal);
            }
        }
        PoweredKind::Relay | PoweredKind::Battery | PoweredKind::Distributor => {
            let forward = world
                .resource_mut::<PowerNet>()
                .device_signal(d, conn, &signal.value);
            if let Some(out) = forward {
                signals::send_named(world, item, &out, signal.clone());
            }
        }
        // Plain consumers, fabricators, deconstructors, transducers and
        // generators have only the generic inputs (applied by the
        // delivery); lights take theirs in their signal slot, pumps in
        // their machine slot. Engines, sonars and steering add their own
        // handlers after the generic part in their machine slots
        // (`engine-steering.md`, `sonar.md`).
        PoweredKind::Consumer(_) | PoweredKind::Reactor => {}
    }
}
