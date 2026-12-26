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

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_content::status_effects::conditional;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, Has, IntoScheduleConfigs, QueryState, ResMut, World};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::system::SystemState;

use super::doors::{self, DoorState};
use super::effects;
use super::machines::power_up::ItemLoopOnly;
use super::machines::{
    self, DevicePart, MachineParams, MachinePart, OxygenGeneratorState, PumpState, VentState,
    devices,
};
use super::power::{ConnId, PowerNet, PoweredKind};
use super::signals::generic::{GenericInput, GenericInputs, generic_input};
use super::signals::logic::{self, LogicParts};
use super::signals::{self, Signal, SignalBus};
use super::{Disabled, EntityIndex, EntityOrder, TickCount, TickSet, Unsynced};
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
    /// `Repairable` (`sim::repair`, `repair.md` §3).
    Repairable,
    /// A signal component (index in the item's [`LogicParts`]).
    Logic(usize),
    /// A reactor, its fuel container, an engine, steering, sonar or a
    /// transducer (`machines::devices`).
    Machine(DevicePart),
    /// An item container (index among the item's containers,
    /// `item-containers.md` §7).
    Container(usize),
    /// A fabricator's own update (`fabricators.md` §3), after its powered
    /// part.
    Fabricator,
    /// A deconstructor's own update (`fabricators.md` §4), after its
    /// powered part.
    Deconstructor,
    /// A docking port (`docking-port.md` §6, §10; [`super::docking`]).
    Docking,
    /// A discharger, trigger, propulsion, label or wall-condition
    /// component (index in the item's [`super::misc_items::MiscParts`]).
    Misc(usize),
    /// A seed's plant (`growables.md` §6.5).
    Plant,
    /// A planter (`growables.md` §5).
    Planter,
    /// A gene (`genetics.md` §5).
    Gene,
    /// A component that a mod brings ([`super::mod_components`]).
    Mod,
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
            build_item(
                world,
                &hull_rects,
                sub_index,
                e,
                item,
                prefab,
                entity,
                &mut wifi,
            );
        }
    }
    world.insert_resource(RuntimePrefabs(prefabs.items.clone()));
    let items = world.resource::<PowerNet>().items().len();
    let mut bus = SignalBus::new(items);
    bus.wifi = wifi;
    world.insert_resource(bus);
}

/// Builds one item's [`ItemParts`] and signal components (at load, and
/// for items created at runtime from a default record).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_item(
    world: &mut World,
    hull_rects: &[machines::hulls::HullRect],
    sub_index: usize,
    e: &crate::MapEntity,
    item: &crate::entities::Item,
    prefab: &ItemPrefab,
    entity: Entity,
    wifi: &mut Vec<(Entity, usize, usize)>,
) {
    let power = world.resource::<PowerNet>().item_index(e.id);
    let hull = machines::hulls::find_item_hull(hull_rects, sub_index, e.rect.center());
    let mut slots = Vec::new();
    let mut parts = LogicParts::default();
    let mut light_index = 0usize;
    let mut misc = super::misc_items::MiscParts::default();
    let parents = super::misc_items::component_parents(prefab);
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
        if name == "repairable" {
            push(Part::Repairable);
        }
        if prefab.growable.as_ref().is_some_and(|g| g.component == k) {
            push(Part::Plant);
        }
        if prefab.planter.as_ref().is_some_and(|p| p.component == k) {
            push(Part::Planter);
        }
        if prefab.gene.as_ref().is_some_and(|g| g.component == k) {
            push(Part::Gene);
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
        let misc_cx = super::misc_items::BuildCx { prefab, item };
        if let Some(m) = super::misc_items::build_slot(
            world,
            &name,
            k,
            parents.get(k).copied().flatten(),
            &misc_cx,
        ) {
            misc.0.push(m);
            push(Part::Misc(misc.0.len() - 1));
        }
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
    // Component active-state conditionals (`conditionals.md` §8.1).
    let mut active_when = ActiveConditionals::default();
    for (k, def) in prefab.components.iter().enumerate() {
        let mut list = Vec::new();
        let mut errors = Vec::new();
        for c in def.element.children.iter().filter(|c| {
            c.is("isactive") || c.is("isactiveconditional") || c.is("activeconditional")
        }) {
            list.extend(conditional::parse_conditional(c, &mut errors));
        }
        if !list.is_empty() {
            let op = conditional::LogicOp::parse(
                def.element
                    .attr("isactiveconditionalcomparison")
                    .unwrap_or(""),
                conditional::LogicOp::And,
            );
            active_when.0.push((k, list, op));
        }
    }
    if !active_when.0.is_empty() {
        world.entity_mut(entity).insert(active_when);
    }
    super::lights::build(world, entity, prefab, item, prefab.has_body);
    super::gardening::item_loaded(world, entity, prefab, item);
    super::genetics::item_loaded(world, entity, prefab, item);
    if !misc.0.is_empty() {
        world.entity_mut(entity).insert(misc);
        super::misc_items::finish_load(world, entity);
    }
    if !slots.is_empty() {
        let mut spawned = world.entity_mut(entity);
        spawned.insert(ItemParts { power, slots });
        if !parts.0.is_empty() {
            spawned.insert(parts);
        }
    }
    super::mod_components::note(world, entity, prefab, &item.components);
}

/// Registers the item loop in [`TickSet::Items`].
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(
        (
            super::level_items::update,
            update_items,
            super::item_bodies::update,
        )
            .chain()
            .in_set(TickSet::Items),
    );
}

/// The power net and the random numbers its devices draw.
type PowerParams<'w> = (ResMut<'w, PowerNet>, ResMut<'w, Unsynced>);

/// What an item is made of, in one look: whether it is disabled, has an AI
/// target, effects, active-state conditionals and lights; its parts and prefab.
type Make = (
    Has<Disabled>,
    Has<crate::sim::ai::targets::AiTarget>,
    Has<effects::ItemFx>,
    Has<ActiveConditionals>,
    Has<super::lights::ItemLights>,
    Option<&'static ItemParts>,
    Option<&'static super::ItemRef>,
);

/// The item stage (`game-loop.md` §3.3 step 5): every item that is not
/// disabled, in list order; per item its components in component order,
/// with signals delivered synchronously.
fn update_items(
    world: &mut World,
    machines: &mut SystemState<MachineParams<'static, 'static>>,
    power_state: &mut SystemState<PowerParams<'static>>,
    makes: &mut QueryState<Make>,
) {
    let tick = world.resource::<TickCount>().0;
    // The round timer has already advanced in this tick's session stage.
    let round_time = (tick + 1) as f64 * super::clock::STEP;
    world.resource_scope(|world, mut net: bevy_ecs::world::Mut<PowerNet>| {
        net.begin_item_stage(|e| world.get::<Disabled>(e).is_some());
        net.intensity = world
            .get_resource::<super::music::Intensity>()
            .map_or(0.5, |i| i.current);
    });
    {
        let mut bus = world.resource_mut::<SignalBus>();
        bus.time = round_time;
        bus.tick = tick;
    }
    let mut items = world.resource::<EntityOrder>().items.clone();
    // The outpost power-up updates only its captured items
    // (`outpost-generation.md` §17).
    if let Some(only) = world.get_resource::<ItemLoopOnly>() {
        items.retain(|e| only.0.contains(e));
    }
    let mut impacts = super::item_impacts::take(world);
    let targets = crate::sim::ai::targets::prefabs_with_target(world);
    for e in items {
        if makes.get(world, e).is_ok_and(|(disabled, ..)| disabled) {
            continue;
        }
        // The blows of the last step (`physics.md` §6.9.4).
        if !impacts.is_empty() {
            super::item_impacts::receive_queued(world, &mut impacts, e);
        }
        // Step 3: the AI target fade (`ai-core.md` §4.4).
        let Ok((_, has_target, has_fx, conditioned, lit, parts, item)) = makes.get(world, e) else {
            continue;
        };
        let power = parts.map(|p| p.power);
        let targeted = has_target || item.is_some_and(|r| targets.get(r.prefab) == Some(&true));
        if targeted {
            crate::sim::ai::targets::item_fade(world, e);
        }
        if power.is_none() && !has_fx {
            continue;
        }
        let power = power.flatten();
        // Step 4: Always, OnContained / OnNotContained.
        if has_fx {
            effects::item_pre_components(world, e);
        }
        // Component active states from their conditionals, before the
        // components update (`conditionals.md` §8.1).
        if conditioned {
            apply_active_conditionals(world, e);
        }
        // Step 5: components in component order; each component's
        // OnActive effects run right after its update.
        let components = if has_fx {
            effects::component_count(world, e)
        } else {
            0
        };
        let mut next = 0usize;
        let mut k = 0usize;
        while let Some(slot) = world
            .get::<ItemParts>(e)
            .and_then(|p| p.slots.get(k).copied())
        {
            while has_fx && next < slot.component {
                effects::run_component_on_active(world, e, next);
                next += 1;
            }
            update_slot(
                world,
                machines,
                power_state,
                (e, lit),
                power,
                slot,
                round_time,
            );
            k += 1;
        }
        while next < components {
            effects::run_component_on_active(world, e, next);
            next += 1;
        }
        // Step 8: InWater / NotInWater.
        if has_fx {
            effects::item_post_components(world, e);
        }
        // Light components raise the AI target's sight (`ai-core.md`
        // §4.7.3).
        if targeted {
            crate::sim::ai::targets::light_tick(world, e);
        }
    }
}

/// Active-state conditionals of an item's components: component index,
/// comparisons and their combination (`conditionals.md` §8.1).
#[derive(bevy_ecs::prelude::Component, Debug, Clone, Default)]
pub struct ActiveConditionals(pub Vec<(usize, Vec<conditional::Comparison>, conditional::LogicOp)>);

/// Sets each conditioned component's active flag (its powered part, e.g. a
/// light, and its signal part) from item matching over its conditionals.
/// All of the item's components are evaluated before the first one
/// updates (the original evaluates each right before its own update; no
/// vanilla conditional reads a sibling that changes in between).
fn apply_active_conditionals(world: &mut World, e: Entity) {
    let Some(list) = world.get::<ActiveConditionals>(e) else {
        return;
    };
    let results: Vec<(usize, bool)> = {
        let world = &*world;
        let env = effects::WorldEnv { world };
        list.0
            .iter()
            .map(|(k, conds, op)| {
                (
                    *k,
                    conditional::item_matches_all(&env, effects::Target::Item(e), conds, *op),
                )
            })
            .collect()
    };
    let id = world.get::<super::GameId>(e).map(|g| g.0);
    for (k, on) in results {
        // A light whose inherited parent is inactive keeps its state
        // (`light-component.md` §4.2).
        if !super::lights::conditionals_allowed(world, e, k) {
            continue;
        }
        if let Some(id) = id {
            let mut net = world.resource_mut::<PowerNet>();
            if let Some(dev) = net.device_of_mut(id, k) {
                dev.set_active(on);
            }
        }
        if let Some(mut parts) = world.get_mut::<LogicParts>(e) {
            for slot in parts.0.iter_mut().filter(|s| s.component == k) {
                slot.active = on;
            }
        }
        super::misc_items::apply_conditional(world, e, k, on);
    }
}

/// Runs one modelled component part of an item.
fn update_slot(
    world: &mut World,
    machines: &mut SystemState<MachineParams<'static, 'static>>,
    power_state: &mut SystemState<PowerParams<'static>>,
    (e, lit): (Entity, bool),
    power: Option<usize>,
    slot: Slot,
    round_time: f64,
) {
    match slot.part {
        Part::Device(d) => {
            update_device(world, power_state, power, d, round_time);
            // A light's brightness and visibility (`light-component.md`
            // §5.1); nothing for other powered components.
            if lit {
                super::lights::update(world, e, slot.component);
            }
        }
        Part::Door => {
            if let Some(open) = doors::update_door(world, e)
                && let Some(p) = power
            {
                let value = if open { "1" } else { "0" };
                signals::send_named(world, p, "state_out", Signal::new(value));
            }
        }
        Part::Mod => super::mod_components::update(world, e, slot.component),
        Part::Pump => update_machine(world, machines, e, MachinePart::Pump),
        Part::Vent => update_machine(world, machines, e, MachinePart::Vent),
        Part::OxygenGenerator => {
            update_machine(world, machines, e, MachinePart::OxygenGenerator);
        }
        Part::Repairable => super::repair::update(world, e, slot.component, power),
        Part::Logic(index) => {
            match power {
                Some(p) => logic::update(world, p, e, index),
                None => logic::update_unwired(world, e, index),
            }
            // A controller's user (`interaction.md` §9.4).
            super::interaction::controller::item_update(world, e, index);
        }
        Part::Machine(part) => devices::update(world, e, power, part),
        Part::Fabricator => super::fabricators::run::update_fabricator(world, e),
        Part::Deconstructor => super::fabricators::run::update_deconstructor(world, e),
        Part::Docking => super::docking::update(world, e),
        Part::Misc(index) => super::misc_items::update(world, e, power, index),
        Part::Plant => super::gardening::update_plant(world, e),
        Part::Planter => super::gardening::update_planter(world, e, power),
        Part::Gene => super::genetics::update(world, e),
        Part::Container(index) => {
            super::inventory::update_container(world, e, power, index);
            // Containable effects run at the container's position.
            effects::process_inventory_hooks(world);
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
fn update_device(
    world: &mut World,
    state: &mut SystemState<PowerParams<'static>>,
    power: Option<usize>,
    d: usize,
    round_time: f64,
) {
    let Some(item) = power else {
        return;
    };
    let mut writes = Vec::new();
    let sends: Vec<(String, String)> = {
        let Ok((mut net, mut rng)) = state.get_mut(world) else {
            return;
        };
        let start = net.signals.len();
        net.update_device(item, d, STEP, round_time, &mut rng.0, &mut writes);
        net.signals[start..]
            .iter()
            .map(|s| (s.connection.clone(), s.value.clone()))
            .collect()
    };
    // Through the item's condition setter: durability flags, door welds
    // and OnBroken right away (`repair.md` §1.2, `power.md` §7.3).
    for (entity, value) in writes {
        super::repair::set_condition(world, entity, value);
    }
    for (connection, value) in sends {
        signals::send_named(world, item, &connection, Signal::new(value));
    }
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
            apply_generic(
                world,
                entity,
                slot.part,
                &name,
                &signal.value,
                input,
                signal.sender,
            );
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
            Part::Vent
            | Part::OxygenGenerator
            | Part::Repairable
            | Part::Container(_)
            | Part::Fabricator
            | Part::Plant
            | Part::Gene
            | Part::Deconstructor => {}
            Part::Planter => super::gardening::signal(world, entity, &name, &signal.value),
            Part::Logic(index) => logic::receive(world, item, entity, index, conn, &name, signal),
            Part::Docking => super::docking::signal(world, entity, &name, &signal.value),
            Part::Misc(index) => super::misc_items::signal(world, entity, index, &name, signal),
            Part::Mod => {
                super::mod_components::signal(world, entity, slot.component, &name, signal);
            }
            Part::Machine(part) => devices::signal(world, entity, part, &name, signal),
        }
    }
    // A circuit box hands the signal to the pin of this connection
    // (`circuit-box.md` §4.2).
    super::wiring::circuit_box::deliver_into_box(world, conn, signal);
    // Status monitors take detector data (`status-monitor.md` §3.3).
    if world.get::<super::minimap::MiniMapState>(entity).is_some() {
        let source = signal.source.and_then(|s| {
            world
                .resource::<PowerNet>()
                .items()
                .get(s)
                .map(|i| i.entity)
        });
        let now = super::minimap::total_time(world);
        super::minimap::signal(world, entity, &name, &signal.value, source, now);
    }
    // Turrets take their own inputs (`turrets.md` §11).
    if world
        .get::<super::weapons::Weapon>(entity)
        .is_some_and(|w| w.turret.is_some())
    {
        super::weapons::turret::signal(world, entity, &name, signal);
    }
    // Receiver-side connection effects (§7 step 3): an empty value
    // triggers them too.
    if signal.value != "0" {
        effects::connection_effects(world, item, conn, false);
    }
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
    sender: Option<Entity>,
) {
    // Triggers and propulsion keep the default handler, item use included
    // (`misc-item-components.md` §3.7, §5.4).
    if let Part::Misc(index) = part {
        super::misc_items::generic(world, entity, index, input, sender);
        return;
    }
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
        | Part::Container(_)
        | Part::Fabricator
        | Part::Deconstructor
        | Part::Docking
        | Part::Plant
        | Part::Planter
        | Part::Gene
        | Part::Misc(_)
        | Part::Mod => {}
    }
}

/// Every item prefab, for items created at runtime.
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub struct RuntimePrefabs(pub Vec<std::sync::Arc<ItemPrefab>>);

/// Gives an item created at runtime (spawns into inventories or the world,
/// supplies, kits, fabricator output, status-effect spawns, circuit-box
/// components) what a loaded item gets: its place in the power net
/// (connections and powered components), its item-loop parts in component
/// order through [`build_item`], its durability and repair state and its
/// trigger bodies. `saved` is the record of an item that comes from a save.
/// Runs once per item.
pub(crate) fn register_runtime(
    world: &mut World,
    e: Entity,
    prefab_index: usize,
    saved: Option<&crate::entities::Item>,
) {
    if world.get::<ItemParts>(e).is_some() {
        return;
    }
    let Some(prefab) = world
        .get_resource::<RuntimePrefabs>()
        .and_then(|l| l.0.get(prefab_index).cloned())
    else {
        return;
    };
    let Some(id) = world.get::<super::GameId>(e).map(|g| g.0) else {
        return;
    };
    let record = match saved {
        Some(s) => s.clone(),
        None => crate::submarine::default_item_record(prefab_index, &prefab),
    };
    let rect = world
        .get::<super::LocalRect>(e)
        .map(|r| r.0)
        .unwrap_or_default();
    let map_entity = crate::MapEntity {
        id,
        rect,
        layer: String::new(),
        hidden_in_game: false,
        disabled: false,
        sprite_depth: None,
        scale: prefab.scale,
        links: Vec::new(),
        kind: EntityKind::Item(Box::new(record.clone())),
    };
    let sub_index = world
        .get::<super::SubIndex>(e)
        .map_or(super::components::NO_SUB, |s| s.0);
    let mut links = Vec::new();
    world.resource_mut::<PowerNet>().push_item(
        sub_index,
        &map_entity,
        &record,
        &prefab,
        e,
        &mut links,
    );
    let hull_rects = logic::hull_rects(world);
    let hull = machines::hulls::find_item_hull(&hull_rects, sub_index, rect.center());
    machines::machine_states(world, e, &prefab, &record, hull, rect.center());
    devices::device_states(world, e, &prefab, &record, prefab.scale, false);
    let mut wifi = Vec::new();
    build_item(
        world,
        &hull_rects,
        sub_index,
        &map_entity,
        &record,
        &prefab,
        e,
        &mut wifi,
    );
    if let Some(mut bus) = world.get_resource_mut::<SignalBus>() {
        bus.wifi.extend(wifi);
    }
    super::repair::runtime_item_state(world, e, prefab_index, &prefab, &record);
    super::misc_items::trigger::build_bodies(world, e);
    super::misc_items::furnishing::item_loaded(world, e, &record);
    super::level_items::item_loaded(world, e, prefab_index);
    super::scanner::item_loaded(world, e, prefab_index);
    super::occupant::item_loaded(world, e, prefab_index);
    super::interaction::data::item_created(world, e);
}

/// Adds a component part built after the item loop's parts (fabricators,
/// deconstructors) after the existing slots of its component, keeping
/// component order. The part takes no signals of its own.
pub(crate) fn insert_part(world: &mut World, e: Entity, component: usize, part: Part) {
    let power = world
        .get::<super::GameId>(e)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0));
    let slot = Slot {
        component,
        part,
        ignore_signals: true,
        generic: GenericInputs::for_component(""),
    };
    match world.get_mut::<ItemParts>(e) {
        Some(mut parts) => {
            let at = parts
                .slots
                .iter()
                .position(|s| s.component > component)
                .unwrap_or(parts.slots.len());
            parts.slots.insert(at, slot);
        }
        None => {
            world.entity_mut(e).insert(ItemParts {
                power,
                slots: vec![slot],
            });
        }
    }
}

/// Adds a component of a mod in its place among the others; it hears signals.
pub(crate) fn insert_mod_part(world: &mut World, e: Entity, component: usize) {
    let deaf = world.get::<super::ItemRef>(e).is_some_and(|r| {
        let prefab = { world.get_resource::<RuntimePrefabs>() }.and_then(|p| p.0.get(r.prefab));
        { prefab.and_then(|p| p.components.get(component)) }
            .and_then(|c| c.element.attr("ignoresignals"))
            .is_some_and(parse_serialized_bool)
    });
    insert_part(world, e, component, Part::Mod);
    if let Some(mut parts) = world.get_mut::<ItemParts>(e) {
        for slot in &mut parts.slots {
            if slot.component == component && slot.part == Part::Mod {
                slot.ignore_signals = deaf;
            }
        }
    }
}

/// Takes the components of mods out again.
pub(crate) fn remove_mod_parts(world: &mut World, e: Entity) {
    if let Ok(mut e) = world.get_entity_mut(e)
        && let Some(mut parts) = e.get_mut::<ItemParts>()
    {
        parts.slots.retain(|s| s.part != Part::Mod);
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
