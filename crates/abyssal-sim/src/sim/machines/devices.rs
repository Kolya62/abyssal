// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reactors, engines, steering, sonar and transducers in the item loop:
//! building their states, their updates and signal handlers (called by
//! `sim/items.rs` in component order), the draw inputs copied into the
//! power net before each solve, the hook outbox and read-only snapshots.
//! Rules: `docs/specs/reactor.md`, `docs/specs/engine-steering.md`,
//! `docs/specs/sonar.md` (order: `docs/specs/game-loop.md` §3.3, §6).
//!
//! Each update works on `&mut World` in phases: it computes with the
//! component borrowed, releases it, sends its signals (which may re-enter
//! any handler, including its own), and continues, so signal order and
//! re-entrancy follow the specs' step order.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Query, ResMut, Resource, World as EcsWorld};
use bevy_ecs::schedule::Schedule;

use super::autopilot::{self, FollowInput, SubMotion};
use super::engine::EngineState;
use super::reactor::{self, FuelItem, ReactorState};
use super::sonar::{SonarState, TRANSDUCER_DATA, TransducerState};
use super::steering::{self, Destination, SteeringState, fixed4};
use crate::entities::{EntityKind, Item};
use crate::sim::inventory::Inventories;
use crate::sim::power::math::trunc_i32;
use crate::sim::power::{ConsumerKind, FireRequest, PowerNet, PoweredKind, Role};
use crate::sim::signals::text::{float_text, parse_float};
use crate::sim::signals::{self, Signal};
use crate::sim::water::SubFrames;
use crate::sim::{
    EntityIndex, EntityOrder, GameId, ItemCondition, LocalRect, Physics, Simulation, SubIndex,
    TickCount, TickSet, power,
};
use crate::{EntityId, World};

/// One tick in seconds (`f32` view of [`crate::sim::STEP`]).
const STEP: f32 = crate::sim::clock::STEP as f32;
/// Forces are given per 1/60 s (engine-steering.md §4.4).
const FORCE_RATE: f32 = 60.0;
/// Saved subs older than this load engines with rotation not affecting
/// the thrust (engine-steering.md §2).
const LEGACY_ENGINE_VERSION: [u32; 4] = [1, 15, 0, 0];

/// Which of these components a slot of the item loop runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevicePart {
    /// The reactor (`reactor.md` §4, §9).
    Reactor,
    /// The reactor item's own container: adds the contained rods' fuel
    /// (`reactor.md` §3.1, the OnContaining effects).
    ReactorFuel,
    /// An engine (`engine-steering.md` §4).
    Engine,
    /// Steering (`engine-steering.md` §8).
    Steering,
    /// Sonar (`sonar.md` §4).
    Sonar,
    /// A sonar transducer (`sonar.md` §5.1).
    Transducer,
}

/// A hook for systems that do not exist yet (status effects, explosions,
/// attacks, AI targets, sounds). Holds the last tick's requests.
#[derive(Debug, Clone, PartialEq)]
pub enum MachineEvent {
    /// A reactor melted down (`reactor.md` §8.2): the item's OnBroken
    /// effects (explosions, the conditional fission reset) are due;
    /// with `damages_other_subs` false the explosions ignore every other
    /// submarine.
    ReactorMeltdown {
        /// The reactor item.
        item: EntityId,
        /// `ExplosionDamagesOtherSubs`.
        damages_other_subs: bool,
    },
    /// An engine's propeller attack is due (`engine-steering.md` §4.5).
    PropellerDamage {
        /// The engine item.
        item: EntityId,
        /// Propeller world position (px).
        position: [f32; 2],
        /// Scaled damage range (px).
        range: f32,
    },
    /// A sonar started a ping (`sonar.md` §4): item use (OnUse effects,
    /// sounds) and the AI target sector.
    SonarPing {
        /// The sonar item.
        item: EntityId,
        /// Sector in degrees.
        sector: f32,
        /// Sector direction.
        direction: [f32; 2],
    },
}

/// Requests for other systems from the last tick (cleared before each
/// power solve).
#[derive(Resource, Debug, Default, Clone)]
pub struct MachineEvents(pub Vec<MachineEvent>);

/// Read-only state of one reactor after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReactorSnapshot {
    /// Game id of the reactor item.
    pub id: EntityId,
    /// Temperature 0…100.
    pub temperature: f32,
    /// Fission rate 0…100.
    pub fission_rate: f32,
    /// Turbine output 0…100.
    pub turbine_output: f32,
    /// Output (kW).
    pub output: f32,
    /// Grid load share (kW).
    pub load: f32,
    /// `PowerOn`.
    pub power_on: bool,
    /// `AutoTemp`.
    pub auto_temp: bool,
}

/// Read-only state of one engine after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSnapshot {
    /// Game id of the engine item.
    pub id: EntityId,
    /// Force −100…100 (propeller animation).
    pub force: f32,
    /// Thrust applied in the last update (N).
    pub thrust: [f32; 2],
}

/// Read-only state of one steering component after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteeringSnapshot {
    /// Game id of the nav terminal.
    pub id: EntityId,
    /// Target velocity −100…100 per axis.
    pub target_velocity: [f32; 2],
    /// `AutoPilot`.
    pub autopilot: bool,
    /// Position to maintain (world px).
    pub position: Option<[f32; 2]>,
    /// The selected destination.
    pub destination: Destination,
}

/// What a steering component saves of the autopilot (`engine-steering.md`
/// §7: instance values, each written only when true).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SteeringSave {
    /// Game id of the nav terminal.
    pub id: EntityId,
    /// `AutoPilot`.
    pub autopilot: bool,
    /// The selected destination.
    pub destination: Destination,
}

impl SteeringSave {
    /// The saved attributes in the original's order with their values;
    /// false ones are left out of the element. `AutoPilot` comes last, which
    /// the load order relies on (§15).
    pub fn attributes(&self) -> [(&'static str, bool); 4] {
        [
            ("MaintainPos", self.destination == Destination::Maintain),
            (
                "LevelStartSelected",
                self.destination == Destination::LevelStart,
            ),
            (
                "LevelEndSelected",
                self.destination == Destination::LevelEnd,
            ),
            ("AutoPilot", self.autopilot),
        ]
    }
}

fn now(world: &EcsWorld) -> f64 {
    // The round timer has already advanced in this tick's session stage.
    (world.resource::<TickCount>().0 + 1) as f64 * crate::sim::clock::STEP
}

/// Builds the component states after the power net exists.
pub fn build(world: &mut EcsWorld, records: &World, prefabs: &MapPrefabs) {
    world.insert_resource(MachineEvents::default());
    let items: HashMap<EntityId, &Item> = records
        .submarines
        .iter()
        .flat_map(|s| s.entities.iter())
        .filter_map(|e| match &e.kind {
            EntityKind::Item(i) => Some((e.id, &**i)),
            _ => None,
        })
        .collect();
    let index: HashMap<EntityId, Entity> = world.resource::<EntityIndex>().0.clone();
    let mut steering = Vec::new();
    for sub in &records.submarines {
        let legacy = sub.game_version != [0; 4] && sub.game_version < LEGACY_ENGINE_VERSION;
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            let Some(&entity) = index.get(&e.id) else {
                continue;
            };
            if device_states(world, entity, prefab, item, e.scale, legacy) {
                steering.push(entity);
            }
            // The reactor's fuel catalog: every loaded item the containables
            // accept or tagged `reactorfuel`, so rods moved in at run time
            // are known too.
            if let Some(c) = prefab.container.as_ref()
                && world.get::<ReactorState>(entity).is_some()
            {
                let list = reactor::containables(&prefab.components[c.component].element);
                let catalog = items
                    .keys()
                    .filter_map(|id| {
                        let entity = *index.get(id)?;
                        let f = fuel_item(*id, entity, &items, prefabs, &list)?;
                        (f.fuel.is_some() || f.reactor_fuel).then_some((*id, f))
                    })
                    .collect();
                let contents = item
                    .contained
                    .iter()
                    .flatten()
                    .filter_map(|id| {
                        let entity = *index.get(id)?;
                        fuel_item(*id, entity, &items, prefabs, &list)
                    })
                    .collect();
                if let Some(mut r) = world.get_mut::<ReactorState>(entity) {
                    r.container = Some(c.component);
                    r.catalog = catalog;
                    r.contents = contents;
                }
            }
        }
    }
    // Map loaded: steering in maintain mode takes its position.
    for e in steering {
        if world
            .get::<SteeringState>(e)
            .is_some_and(|s| s.needs_refresh)
        {
            refresh_position(world, e);
        }
    }
}

/// The reactor, engine, steering, sonar and transducer states of one item
/// (at load, and for items created at runtime; the reactor's fuel catalog
/// is the loader's). Returns true when it has a steering component.
pub(crate) fn device_states(
    world: &mut EcsWorld,
    entity: Entity,
    prefab: &abyssal_content::prefabs::ItemPrefab,
    item: &Item,
    scale: f32,
    legacy: bool,
) -> bool {
    let has_turret = prefab.turret.is_some()
        || prefab
            .components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case("turret"));
    let mut steering = false;
    let mut spawned = world.entity_mut(entity);
    for (k, def) in prefab.components.iter().enumerate() {
        let saved = item.components.get(k).and_then(Option::as_ref);
        match def.name.to_ascii_lowercase().as_str() {
            "reactor" | "singularityreactor" if !spawned.contains::<ReactorState>() => {
                let mut r = ReactorState::load(k, &def.element, saved);
                r.container = prefab.container.as_ref().map(|c| c.component);
                spawned.insert(r);
            }
            "engine" if !spawned.contains::<EngineState>() => {
                let mut s = EngineState::load(k, &def.element, saved, item.flipped, legacy);
                s.has_turret = has_turret;
                s.rotation = item.rotation;
                s.scale = scale;
                spawned.insert(s);
            }
            "steering" if !spawned.contains::<SteeringState>() => {
                spawned.insert(SteeringState::load(k, &def.element, saved));
                steering = true;
            }
            "sonar" if !spawned.contains::<SonarState>() => {
                spawned.insert(SonarState::load(k, &def.element, saved));
            }
            "sonartransducer" if !spawned.contains::<TransducerState>() => {
                spawned.insert(TransducerState::new(k));
            }
            _ => {}
        }
    }
    steering
}

/// A contained item resolved against the reactor container's
/// containables.
fn fuel_item(
    id: EntityId,
    entity: Entity,
    items: &HashMap<EntityId, &Item>,
    prefabs: &MapPrefabs,
    list: &[reactor::Containable],
) -> Option<FuelItem> {
    let item = items.get(&id)?;
    let prefab = prefabs.items.get(item.prefab)?;
    let c = reactor::matching(list, prefab, &item.tags);
    Some(FuelItem {
        entity,
        id,
        fuel: c.and_then(|c| c.fuel),
        exclude_broken: c.is_none_or(|c| c.exclude_broken),
        reactor_fuel: item
            .tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case("reactorfuel")),
    })
}

/// The loop slot of component `component` of `entity`, if it is one of
/// these.
pub fn part_of(world: &EcsWorld, entity: Entity, component: usize) -> Option<DevicePart> {
    let r = world.get_entity(entity).ok()?;
    if let Some(s) = r.get::<ReactorState>() {
        if s.component == component {
            return Some(DevicePart::Reactor);
        }
        if s.container == Some(component) {
            return Some(DevicePart::ReactorFuel);
        }
    }
    if r.get::<EngineState>()
        .is_some_and(|s| s.component == component)
    {
        return Some(DevicePart::Engine);
    }
    if r.get::<SteeringState>()
        .is_some_and(|s| s.component == component)
    {
        return Some(DevicePart::Steering);
    }
    if r.get::<SonarState>()
        .is_some_and(|s| s.component == component)
    {
        return Some(DevicePart::Sonar);
    }
    if r.get::<TransducerState>()
        .is_some_and(|s| s.component == component)
    {
        return Some(DevicePart::Transducer);
    }
    None
}

/// Registers the draw sync before the power solve.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(sync_power.in_set(TickSet::Power).before(power::solve_power));
}

/// Copies what the grid reads into the powered components (`power.md`
/// §10.1 inputs, the engine/sonar/transducer draw factors) and clears the
/// last tick's hooks.
fn sync_power(
    mut net: ResMut<PowerNet>,
    mut events: ResMut<MachineEvents>,
    reactors: Query<(&GameId, &ReactorState)>,
    engines: Query<(&GameId, &EngineState)>,
    sonars: Query<(&GameId, &SonarState)>,
    transducers: Query<(&GameId, &TransducerState)>,
) {
    events.0.clear();
    for (id, r) in &reactors {
        if let Some(d) = net.device_of_mut(id.0, r.component)
            && let Role::Reactor(p) = &mut d.role
        {
            p.max_power_output = r.effective_max_output();
            p.power_on = r.power_on;
            p.temperature = r.temperature();
            p.turbine_output = r.turbine_output();
            p.optimal_turbine = r.ranges.optimal_turbine;
            p.optimal_temperature = r.ranges.optimal_temperature;
            p.generated = r.generated_range();
        }
    }
    for (id, e) in &engines {
        if let Some(d) = net.device_of_mut(id.0, e.component) {
            d.machine.ratio = e.draw_ratio();
        }
    }
    for (id, s) in &sonars {
        if let Some(d) = net.device_of_mut(id.0, s.component) {
            d.machine.ratio = s.draw_ratio();
        }
    }
    for (id, t) in &transducers {
        let active = t
            .connected_sonar
            .and_then(|e| sonars.get(e).ok())
            .is_some_and(|(_, s)| s.active);
        if let Some(d) = net.device_of_mut(id.0, t.component) {
            // Matches original behaviour: 10 % draw unless its sonar pings.
            d.machine.ratio = if active { 1.0 } else { 0.1 };
        }
    }
}

/// Device facts of a component: active, voltage, min voltage as read,
/// current consumption and (reactors) the stored load.
#[derive(Debug, Clone, Copy)]
struct DeviceInfo {
    active: bool,
    voltage: f32,
    min_voltage: f32,
    consumption: f32,
    load: f32,
}

fn device_info(world: &EcsWorld, id: EntityId, component: usize) -> Option<DeviceInfo> {
    let net = world.resource::<PowerNet>();
    let d = net.device_of(id, component)?;
    Some(DeviceInfo {
        active: d.is_active(),
        voltage: net.voltage(d),
        min_voltage: d.min_voltage(),
        consumption: d.curr_consumption,
        load: match &d.role {
            Role::Reactor(r) => r.load,
            _ => 0.0,
        },
    })
}

pub(super) fn send(
    world: &mut EcsWorld,
    item: Option<usize>,
    name: &str,
    value: String,
    sender: Option<Entity>,
) {
    if let Some(item) = item {
        signals::send_named(world, item, name, Signal::from_sender(value, sender));
    }
}

/// The item condition setter (`game-loop.md` §3.4), flagging the power
/// net when the value crosses 0.
/// Condition writes of the machines go through the item condition setter
/// (`repair.md` §1.2): Indestructible/Invulnerable are respected and
/// OnBroken runs at the moment of the write (`status-effects.md`), e.g. the
/// reactor's meltdown explosion while its fuel is still counted
/// (`reactor.md` §8.2).
fn set_condition(world: &mut EcsWorld, entity: Entity, value: f32) {
    crate::sim::repair::set_condition(world, entity, value);
}

/// A submarine's world position (body position; the load position
/// without a body).
fn sub_world_position(world: &EcsWorld, sub: usize) -> [f32; 2] {
    world
        .resource::<Physics>()
        .0
        .submarine_world_position(sub)
        .or_else(|| world.resource::<SubFrames>().world.get(sub).copied())
        .unwrap_or([0.0; 2])
}

fn sub_velocity(world: &EcsWorld, sub: usize) -> [f32; 2] {
    let v = world.resource::<Physics>().0.submarine_velocity(sub);
    [v.x, v.y]
}

/// An item's world position: its sub's position + its rect centre.
fn item_world_position(world: &EcsWorld, e: Entity) -> Option<[f32; 2]> {
    let sub = world.get::<SubIndex>(e)?.0;
    let c = world.get::<LocalRect>(e)?.0.center();
    let o = sub_world_position(world, sub);
    Some([o[0] + c[0], o[1] + c[1]])
}

/// Runs one slot's update (called by the item loop for items that are
/// not disabled).
pub fn update(world: &mut EcsWorld, e: Entity, item: Option<usize>, part: DevicePart) {
    match part {
        DevicePart::Reactor => update_reactor(world, e, item),
        DevicePart::ReactorFuel => update_fuel(world, e),
        DevicePart::Engine => update_engine(world, e),
        DevicePart::Steering => update_steering(world, e, item),
        DevicePart::Sonar => update_sonar(world, e),
        DevicePart::Transducer => update_transducer(world, e, item),
    }
}

/// The reactor's own inventory now: the contents of its first container
/// in the inventory store (items can move at run time), or the loaded
/// contents without a store. Also refreshes [`ReactorState::contents`].
fn reactor_contents(world: &mut EcsWorld, e: Entity) -> Vec<FuelItem> {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return Vec::new();
    };
    let ids = world.get_resource::<Inventories>().and_then(|store| {
        let inv = *store.owned_by(id).first()?;
        Some(store.get(inv)?.all_items())
    });
    let Some(ids) = ids else {
        return world
            .get::<ReactorState>(e)
            .map(|r| r.contents.clone())
            .unwrap_or_default();
    };
    let list: Vec<FuelItem> = {
        let index = world.resource::<EntityIndex>();
        let Some(r) = world.get::<ReactorState>(e) else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| match r.catalog.get(id) {
                Some(f) => Some(f.clone()),
                None => Some(FuelItem {
                    entity: index.get(*id)?,
                    id: *id,
                    fuel: None,
                    exclude_broken: true,
                    reactor_fuel: false,
                }),
            })
            .collect()
    };
    if let Some(mut r) = world.get_mut::<ReactorState>(e)
        && r.contents != list
    {
        r.contents = list.clone();
    }
    list
}

/// The reactor container's OnContaining fuel effects (§3.1); runs broken
/// or not. With the status-effect system and the inventory store present
/// the containable rules' own effects add the fuel (`status-effects.md`
/// §4.3) at the container's position in the item loop; this special case
/// only remains for worlds built without them.
fn update_fuel(world: &mut EcsWorld, e: Entity) {
    if world.contains_resource::<crate::sim::effects::EffectLibrary>()
        && world.contains_resource::<Inventories>()
    {
        return;
    }
    let contents = reactor_contents(world, e);
    if contents.is_empty() {
        return;
    }
    let mut adds = Vec::new();
    for c in &contents {
        let Some(v) = c.fuel else { continue };
        let condition = world
            .get::<ItemCondition>(c.entity)
            .map_or(0.0, |c| c.value);
        if c.exclude_broken && condition <= 0.0 {
            continue;
        }
        adds.push(v);
    }
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        for v in adds {
            r.available_fuel += v;
        }
    }
}

fn update_reactor(world: &mut EcsWorld, e: Entity, item: Option<usize>) {
    update_reactor_dt(world, e, item, STEP);
}

/// The full reactor update (§4) with step `dt`; `item` is `None` when no
/// signals should be sent (power-up helper, §13).
fn update_reactor_dt(world: &mut EcsWorld, e: Entity, item: Option<usize>, dt: f32) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<ReactorState>(e).map(|r| r.component) else {
        return;
    };
    let info = device_info(world, id, component).unwrap_or(DeviceInfo {
        active: true,
        voltage: 0.0,
        min_voltage: 0.0,
        consumption: 0.0,
        load: 0.0,
    });
    if !info.active {
        return;
    }
    let condition = world.get::<ItemCondition>(e).copied();
    let now = now(world);
    if condition.is_none_or(|c| c.value <= 0.0) {
        // §9: broken update.
        let before = match world.get_mut::<ReactorState>(e) {
            Some(mut r) => r.broken_update(dt),
            None => return,
        };
        if let Some(d) = world
            .resource_mut::<PowerNet>()
            .device_of_mut(id, component)
        {
            d.curr_consumption = 0.0;
        }
        if is_singular(world, e) {
            super::singular::update_broken(world, e, dt);
            return;
        }
        send(
            world,
            item,
            "temperature_out",
            trunc_i32(before * 100.0).to_string(),
            None,
        );
        return;
    }
    let output = -info.consumption;
    release_ai_user(world, e);
    // §4.1 steps 1–6.
    let (loss, available) = {
        let Some(mut r) = world.get_mut::<ReactorState>(e) else {
            return;
        };
        r.base_update(dt, now, now, output, info.load);
        (r.rod_loss_rate() * dt, r.available_fuel)
    };
    let contents = reactor_contents(world, e);
    // Step 7: the fuel loop; rods do not burn while the reactor's sub is
    // docked to a friendly outpost (`reactor.md` §5).
    let free_fuel = connected_to_friendly_outpost(world, e);
    let mut fuel_left = 0.0f32;
    for c in contents.iter().filter(|c| c.reactor_fuel) {
        if loss > 0.0
            && !free_fuel
            && let Some(v) = world.get::<ItemCondition>(c.entity).map(|c| c.value)
        {
            set_condition(world, c.entity, v - loss);
        }
        if let Some(cond) = world.get::<ItemCondition>(c.entity) {
            fuel_left += cond.value / cond.max * 100.0;
        }
    }
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.fuel_left = fuel_left;
    }
    // Step 8: the AI sound range (`reactor.md` §4.1 step 8).
    let (fission, max_output) = world
        .get::<ReactorState>(e)
        .map_or((0.0, 0.0), |r| (r.fission_rate(), r.max_power_output()));
    if fission > 0.0 && max_output > 0.0 {
        crate::sim::ai::targets::reactor_noise(world, e, info.consumption.abs() / max_output);
    }
    // Step 9: signals.
    let values = [
        ("power_value_out", trunc_i32(output)),
        ("load_value_out", trunc_i32(info.load)),
        ("fuel_out", trunc_i32(available)),
        ("fuel_percentage_left", trunc_i32(fuel_left)),
    ];
    for (name, v) in values {
        send(world, item, name, v.to_string(), None);
    }
    if is_singular(world, e) {
        super::singular::update(world, e, item, dt, now);
        return;
    }
    // §4.2 steps 2–7, then 8.
    let temperature = {
        let Some(mut r) = world.get_mut::<ReactorState>(e) else {
            return;
        };
        r.reactor_update(dt, now, info.load);
        r.temperature()
    };
    send(
        world,
        item,
        "temperature_out",
        trunc_i32(temperature * 100.0).to_string(),
        None,
    );
    // §8.1: warning every update, then the timers.
    let warning = world
        .get::<ReactorState>(e)
        .is_some_and(ReactorState::temperature_critical);
    send(
        world,
        item,
        "meltdown_warning",
        if warning { "1" } else { "0" }.to_owned(),
        None,
    );
    let ratio = world
        .get::<ItemCondition>(e)
        .map_or(0.0, ItemCondition::ratio);
    let invulnerable = world
        .get::<crate::sim::repair::Durability>(e)
        .is_some_and(|d| d.invulnerable);
    let (meltdown, fire) = match world.get_mut::<ReactorState>(e) {
        Some(mut r) => r.failure_timers(dt, ratio, invulnerable),
        None => return,
    };
    if let Some(r) = world.get::<ReactorState>(e).filter(|r| r.overheats) {
        let by = r.blame;
        crate::sim::net::deeds::reactor(world, e, by, false);
    }
    if meltdown {
        melt_down(world, e, id);
    } else if fire
        && let (Some(sub), Some(rect)) = (world.get::<SubIndex>(e), world.get::<LocalRect>(e))
    {
        let request = FireRequest {
            item: id,
            sub: sub.0,
            position: rect.0.center(),
        };
        world.resource_mut::<PowerNet>().fires.push(request);
    }
    // §4.2 step 10.
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.available_fuel = 0.0;
    }
}

/// The reactor lives off a singularity.
fn is_singular(world: &EcsWorld, e: Entity) -> bool {
    world
        .get::<ReactorState>(e)
        .is_some_and(|r| r.singular.is_some())
}

/// §4.1 step 2: the bot at the controls turned to something else, though it
/// could still reach them.
fn release_ai_user(world: &mut EcsWorld, e: Entity) {
    use crate::sim::interaction::{Interactor, reach};
    let Some(user) = world.get::<ReactorState>(e).and_then(ReactorState::ai_user) else {
        return;
    };
    if world
        .get::<Interactor>(user)
        .is_some_and(|i| i.selected == Some(e))
    {
        return;
    }
    let reaches = {
        let spaces = reach::Spaces::capture(world);
        reach::who(world, user, &spaces)
            .is_some_and(|who| reach::can_interact_with(world, &who, e, &spaces, true).is_some())
    };
    if reaches && let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.release_ai();
    }
}

/// How well `user` can run the reactor `e`: its own skill requirement only,
/// at most 1 (`reactor.md` §2.3).
pub fn reactor_success(world: &EcsWorld, e: Entity, user: Entity) -> f32 {
    world.get::<ReactorState>(e).map_or(0.0, |r| {
        crate::sim::weapons::degree_of_success(world, e, r.component, Some(user)).min(1.0)
    })
}

/// A bot at the controls of reactor `e` (`reactor.md` §11), after its
/// upkeep; that a player holds the controls is the caller's business.
/// Returns whether the job is done.
pub fn operate_reactor(
    world: &mut EcsWorld,
    e: Entity,
    user: Entity,
    job: reactor::ReactorJob,
    override_control: bool,
) -> bool {
    let (Some(id), Some(component)) = (
        world.get::<GameId>(e).map(|g| g.0),
        world.get::<ReactorState>(e).map(|r| r.component),
    ) else {
        return false;
    };
    let success = reactor_success(world, e, user);
    let (output, load) =
        device_info(world, id, component).map_or((0.0, 0.0), |d| (-d.consumption, d.load));
    world
        .get_mut::<ReactorState>(e)
        .is_some_and(|mut r| r.ai_operate(user, success, job, override_control, output, load))
}

/// Meltdown (§8.2) as the authority.
fn melt_down(world: &mut EcsWorld, e: Entity, id: EntityId) {
    if crate::sim::net::must_wait(world)
        || world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0)
    {
        return;
    }
    let Some(damages_other_subs) = world
        .get::<ReactorState>(e)
        .map(|r| r.explosion_damages_other_subs)
    else {
        return;
    };
    let contents = reactor_contents(world, e);
    world
        .resource_mut::<MachineEvents>()
        .0
        .push(MachineEvent::ReactorMeltdown {
            item: id,
            damages_other_subs,
        });
    // Step 1: the explosions of the component's OnBroken effects ignore
    // every other submarine before the write below runs them.
    if !damages_other_subs && let Some(k) = world.get::<ReactorState>(e).map(|r| r.component) {
        crate::sim::weapons::explosion::ignore_other_subs(world, e, k);
    }
    set_condition(world, e, 0.0);
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.melt_down();
    }
    let by = world.get::<ReactorState>(e).and_then(|r| r.blame);
    crate::sim::net::deeds::reactor(world, e, by, true);
    for c in contents {
        set_condition(world, c.entity, 0.0);
    }
}

fn update_engine(world: &mut EcsWorld, e: Entity) {
    let dt = STEP;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<EngineState>(e).map(|s| s.component) else {
        return;
    };
    let Some(info) = device_info(world, id, component) else {
        return;
    };
    if !info.active {
        return;
    }
    let ratio = world
        .get::<ItemCondition>(e)
        .map_or(0.0, ItemCondition::ratio);
    let broken = world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0);
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let position = item_world_position(world, e);
    let Some(mut s) = world.get_mut::<EngineState>(e) else {
        return;
    };
    if broken {
        s.broken_update();
        return;
    }
    s.smooth(dt, info.voltage >= info.min_voltage);
    if !s.operating() {
        s.last_thrust = [0.0; 2];
        return;
    }
    // The user's effective `helm` skill (`character-info.md` §4.5).
    let user = s.user;
    let helm = user.map(|u| crate::sim::info::skill_level(world, u, "helm"));
    let Some(s) = world.get::<EngineState>(e) else {
        return;
    };
    let f = s.thrust(info.voltage, info.min_voltage, ratio, helm, false);
    // engine-steering.md §4.2 AI noise: |f × v^(2/3)| × lerp(1.5, 1, c).
    let v = if info.min_voltage <= 0.0 {
        1.0
    } else {
        info.voltage.min(2.0)
    };
    let noise = (s.force() * v.powf(2.0 / 3.0)).abs() * (1.5 - 0.5 * ratio);
    crate::sim::ai::targets::engine_noise(world, e, noise);
    let Some(mut s) = world.get_mut::<EngineState>(e) else {
        return;
    };
    let v = s.direction(f, None);
    let force = [v[0] * dt * FORCE_RATE, v[1] * dt * FORCE_RATE];
    s.last_thrust = force;
    let hit = s.propeller_tick(dt);
    let range = s.propeller_damage_range.map(|r| r * s.scale);
    let offset = s.propeller_offset(None);
    if let Some(sub) = sub {
        world
            .resource_mut::<Physics>()
            .0
            .apply_submarine_force(sub, Vec2::new(force[0], force[1]));
    }
    if hit && let (Some(range), Some(p)) = (range, position) {
        super::propeller::strike(world, e, [p[0] + offset[0], p[1] + offset[1]], range);
        world
            .resource_mut::<MachineEvents>()
            .0
            .push(MachineEvent::PropellerDamage {
                item: id,
                position: [p[0] + offset[0], p[1] + offset[1]],
                range,
            });
    }
}

/// The controlled submarine (§7.2): the item's own, or with transducers
/// the first connected transducer's (none without one).
fn controlled_sub(world: &EcsWorld, e: Entity) -> Option<usize> {
    match world.get::<SonarState>(e) {
        Some(s) if s.use_transducers => s
            .transducers
            .first()
            .and_then(|t| world.get::<SubIndex>(t.item))
            .map(|s| s.0),
        _ => world.get::<SubIndex>(e).map(|s| s.0),
    }
}

fn uses_transducers(world: &EcsWorld, e: Entity) -> bool {
    world
        .get::<SonarState>(e)
        .is_some_and(|s| s.use_transducers)
}

/// Refreshes the position to maintain (§7.3).
fn refresh_position(world: &mut EcsWorld, e: Entity) {
    let controlled = controlled_sub(world, e);
    let position = match controlled {
        Some(sub) => Some(sub_world_position(world, sub)),
        None => match world.get::<SubIndex>(e) {
            Some(s) => Some(sub_world_position(world, s.0)),
            None => item_world_position(world, e),
        },
    };
    let pending = controlled.is_none() && uses_transducers(world, e);
    if let Some(mut s) = world.get_mut::<SteeringState>(e) {
        s.position = position;
        s.refresh_pending = pending;
        s.needs_refresh = false;
        s.controlled_sub = controlled;
    }
}

fn update_steering(world: &mut EcsWorld, e: Entity, item: Option<usize>) {
    let dt = STEP;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<SteeringState>(e).map(|s| s.component) else {
        return;
    };
    let Some(info) = device_info(world, id, component) else {
        return;
    };
    if !info.active || world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0) {
        return;
    }
    let now = now(world);
    // Step 3.
    let controlled = controlled_sub(world, e);
    let sub_state = controlled.map(|s| (sub_world_position(world, s), sub_velocity(world, s)));
    let needs_refresh = {
        let Some(mut s) = world.get_mut::<SteeringState>(e) else {
            return;
        };
        s.controlled_sub = controlled;
        if s.refresh_pending
            && let Some((pos, _)) = sub_state
        {
            s.refresh_pending = false;
            if s.maintain_pos() && s.position.is_some() {
                s.position = Some(pos);
            }
        }
        s.needs_refresh
    };
    if needs_refresh {
        refresh_position(world, e);
    }
    // Step 4.
    if info.voltage < info.min_voltage {
        return;
    }
    let user = world.get::<SteeringState>(e).and_then(|s| s.user);
    let user_alive = user.map(|u| world.get_entity(u).is_ok());
    // Step 6: the pilot's skill, while the terminal (or an item it is
    // linked to) is selected.
    let selection = user.and_then(|u| selected_item(world, u));
    let u = match (user, selection, controlled) {
        (Some(user), Some(item), Some(_)) if item == e || linked(world, e, item) => {
            crate::sim::info::skill_level(world, user, "helm") / 100.0
        }
        _ => 0.0,
    };
    let flipped = false;
    let (vx, vy, sender) = {
        let Some(mut s) = world.get_mut::<SteeringState>(e) else {
            return;
        };
        // Step 5: a removed user is cleared.
        if user_alive == Some(false) {
            s.user = None;
        }
        // Step 7.
        let ramming = sub_state.is_some_and(|(pos, vel)| s.ram_step(dt, pos, vel));
        let mut manual = false;
        if !ramming {
            if s.autopilot() {
                // `velocity_in` overrides the autopilot and its throttle.
                if !s.velocity_in_active(now) {
                    if let Some((pos, vel)) = sub_state {
                        if s.position.is_some() {
                            s.maintain_step(pos, vel);
                        } else {
                            follow_path(world, e, pos, vel);
                        }
                    }
                    if let Some(mut s) = world.get_mut::<SteeringState>(e) {
                        s.throttle_cap(u, sub_state.map(|(_, v)| v));
                    }
                }
            } else {
                manual = true;
            }
        }
        // Manual steering skill gain for a user that has the terminal
        // itself selected.
        if manual && selection == Some(e) {
            steering_skill_gain(world, e);
        }
        let Some(mut s) = world.get_mut::<SteeringState>(e) else {
            return;
        };
        if manual {
            s.manual_step(dt);
        }
        (s.velocity_x_out(flipped), s.velocity_y_out(), s.user)
    };
    // Step 8: signals.
    send(world, item, "velocity_x_out", float_text(vx), sender);
    send(world, item, "velocity_y_out", float_text(vy), sender);
    let Some((sub_pos, vel)) = sub_state else {
        return;
    };
    let v = steering::current_velocity(vel);
    let centre = transducer_centre(world, e).unwrap_or(sub_pos);
    let depth = world
        .get_resource::<crate::sim::level::LevelState>()
        .map(|l| l.info.real_world_depth(centre[1]));
    let p = steering::current_position(centre, depth);
    send(world, item, "current_velocity_x", fixed4(v[0]), sender);
    send(world, item, "current_velocity_y", fixed4(v[1]), sender);
    send(world, item, "current_position_x", fixed4(p[0]), sender);
    send(world, item, "current_position_y", fixed4(p[1]), sender);
    // Step 9: the tactical pilot has left.
    let left = world.get::<SteeringState>(e).is_some_and(|s| s.tactical()) && selection != Some(e);
    if left {
        if let Some(mut s) = world.get_mut::<SteeringState>(e) {
            s.ram_timer = 0.0;
            s.set_maintain_position();
        }
        refresh_steering(world, e);
    }
}

/// The item character `c` has selected.
fn selected_item(world: &EcsWorld, c: Entity) -> Option<Entity> {
    world
        .get::<crate::sim::interaction::Interactor>(c)?
        .selected
}

fn linked(world: &EcsWorld, a: Entity, b: Entity) -> bool {
    world
        .get_resource::<super::ItemLinks>()
        .is_some_and(|l| l.of(a).contains(&b))
}

/// Path following (`engine-steering.md` §9.2) of terminal `e` for its
/// controlled sub at `pos` (px) moving at `vel` (m/s).
fn follow_path(world: &mut EcsWorld, e: Entity, pos: [f32; 2], vel: [f32; 2]) {
    let own = world.get::<SubIndex>(e).map(|s| s.0);
    let Some((controlled, tactical, to_end)) = world.get::<SteeringState>(e).and_then(|s| {
        Some((
            s.controlled_sub?,
            s.tactical_target.filter(|_| s.tactical()),
            s.level_end_selected(),
        ))
    }) else {
        return;
    };
    autopilot::ensure_graph(world);
    let size = world
        .resource::<Physics>()
        .0
        .submarine_borders(controlled)
        .map_or([0.0; 2], |b| [b.w as f32, b.h as f32]);
    // The navigation state leaves the component while the world is read.
    let Some(mut nav) = world
        .get_mut::<SteeringState>(e)
        .map(|mut s| std::mem::take(&mut s.nav))
    else {
        return;
    };
    let wanted = autopilot::follow(
        world,
        &mut nav,
        &FollowInput {
            controlled,
            own,
            motion: SubMotion {
                position: pos,
                velocity: vel,
                size,
            },
            tactical,
            to_end,
            dt: STEP,
        },
    );
    if let Some(mut s) = world.get_mut::<SteeringState>(e) {
        s.nav = nav;
        if let Some(w) = wanted {
            s.follow_step(w);
        }
    }
}

/// The `helm` gain of the terminal's user (`engine-steering.md` §12): while
/// the sub moves and is not docked to a static body in a campaign.
pub(crate) fn steering_skill_gain(world: &mut EcsWorld, e: Entity) {
    let Some((user, sub, target)) = world.get::<SteeringState>(e).and_then(|s| {
        let v = s.target_velocity();
        Some((s.user?, s.controlled_sub?, v[0].hypot(v[1])))
    }) else {
        return;
    };
    let v = sub_velocity(world, sub);
    if v[0] * v[0] + v[1] * v[1] < 0.01 || world.get::<crate::sim::info::Info>(user).is_none() {
        return;
    }
    let campaign = world
        .get_resource::<crate::sim::npcs::NpcState>()
        .is_some_and(|n| n.campaign);
    let docked_static = campaign
        && world
            .get_resource::<crate::sim::docking::DockedSubs>()
            .is_some_and(|d| {
                let physics = &world.resource::<Physics>().0;
                d.docked_to(sub)
                    .iter()
                    .any(|&o| !physics.submarine_dynamic(o))
            });
    if docked_static {
        return;
    }
    let g = crate::sim::info::skills::site_gain(
        world,
        abyssal_content::jobs::settings::GainKind::Steering,
    ) * (target / 100.0).clamp(0.0, 1.0)
        * STEP;
    crate::sim::info::skills::apply_skill_gain(
        world,
        user,
        "helm",
        g,
        abyssal_content::jobs::info::DEFAULT_MAX_GAIN,
    );
}

/// Mean world position of the connected transducers when the sonar
/// centres on them (`engine-steering.md` §10).
fn transducer_centre(world: &EcsWorld, e: Entity) -> Option<[f32; 2]> {
    let s = world.get::<SonarState>(e)?;
    if !(s.use_transducers && s.center_on_transducers) || s.transducers.is_empty() {
        return None;
    }
    let mut sum = [0.0f32; 2];
    for t in &s.transducers {
        let p = item_world_position(world, t.item)?;
        sum[0] += p[0];
        sum[1] += p[1];
    }
    let n = s.transducers.len() as f32;
    Some([sum[0] / n, sum[1] / n])
}

fn update_sonar(world: &mut EcsWorld, e: Entity) {
    let dt = STEP;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<SonarState>(e).map(|s| s.component) else {
        return;
    };
    let Some(info) = device_info(world, id, component) else {
        return;
    };
    if !info.active || world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0) {
        return;
    }
    let started = {
        let Some(mut s) = world.get_mut::<SonarState>(e) else {
            return;
        };
        s.tick_transducers(dt);
        s.ping_step(dt, info.voltage >= info.min_voltage)
    };
    // sonar.md §4 steps 4b–5: the AI targets hear the ping.
    crate::sim::ai::targets::sonar_tick(
        world,
        e,
        started
            .as_ref()
            .map(|p| (p.sector.to_radians(), p.direction)),
    );
    if let Some(p) = started {
        world
            .resource_mut::<MachineEvents>()
            .0
            .push(MachineEvent::SonarPing {
                item: id,
                sector: p.sector,
                direction: p.direction,
            });
        // sonar.md §4.2: the item is used without a character; every
        // component's use succeeds, so their OnUse effects run (the item
        // sounds of type OnUse play from the event on the client).
        let count = if crate::sim::scripting::use_stopped(world, e, None) {
            0
        } else {
            crate::sim::effects::component_count(world, e)
        };
        let args = crate::sim::effects::ApplyArgs::new(1.0);
        for k in 0..count {
            crate::sim::effects::apply_component_effects(
                world,
                e,
                k,
                abyssal_content::status_effects::ActionType::OnUse,
                &args,
            );
        }
    }
}

fn update_transducer(world: &mut EcsWorld, e: Entity, item: Option<usize>) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<TransducerState>(e).map(|s| s.component) else {
        return;
    };
    let Some(info) = device_info(world, id, component) else {
        return;
    };
    if !info.active
        || world.get::<ItemCondition>(e).is_none_or(|c| c.value <= 0.0)
        || info.voltage < info.min_voltage
    {
        return;
    }
    let due = world
        .get_mut::<TransducerState>(e)
        .is_some_and(|mut t| t.tick(STEP));
    if due {
        send(world, item, "data_out", TRANSDUCER_DATA.to_owned(), None);
    }
}

/// A signal into one of these components' own inputs. The generic inputs
/// (`signals.md` §7.1) have already been applied to the powered part by
/// the delivery.
pub fn signal(world: &mut EcsWorld, e: Entity, part: DevicePart, name: &str, signal: &Signal) {
    let now = now(world);
    match part {
        DevicePart::Reactor => {
            let Some(mut r) = world.get_mut::<ReactorState>(e) else {
                return;
            };
            match name {
                "set_fissionrate" => {
                    r.signal_target(true, parse_float(&signal.value), now);
                }
                "set_turbineoutput" => {
                    r.signal_target(false, parse_float(&signal.value), now);
                }
                "set_feedingrate" if r.singular.is_some() => {
                    r.signal_target(true, parse_float(&signal.value), now);
                }
                "set_containmentrate" if r.singular.is_some() => {
                    let rate = parse_float(&signal.value);
                    r.signal_target(false, rate.map(|v| 100.0 - v), now);
                }
                "shutdown" => {
                    r.shutdown();
                }
                _ => {}
            }
        }
        DevicePart::Engine => {
            if name == "set_force"
                && let Some(mut s) = world.get_mut::<EngineState>(e)
            {
                s.receive_force(parse_float(&signal.value), signal.sender);
            }
        }
        DevicePart::Steering => {
            if name == "velocity_in"
                && let Some(mut s) = world.get_mut::<SteeringState>(e)
            {
                s.receive_velocity(&signal.value, now);
            }
        }
        DevicePart::Sonar => {
            if name != "transducer_in" {
                return;
            }
            let Some(source) = signal.source.and_then(|i| {
                world
                    .resource::<PowerNet>()
                    .items()
                    .get(i)
                    .map(|i| i.entity)
            }) else {
                return;
            };
            let Some(mut t) = world.get_mut::<TransducerState>(source) else {
                return;
            };
            t.connected_sonar = Some(e);
            if let Some(mut s) = world.get_mut::<SonarState>(e) {
                s.link_transducer(source, signal.strength);
            }
        }
        DevicePart::ReactorFuel | DevicePart::Transducer => {}
    }
}

/// Reactors in item-list order.
pub fn reactor_snapshots(world: &EcsWorld) -> Vec<ReactorSnapshot> {
    let net = world.resource::<PowerNet>();
    crate::sim::having::having::<ReactorState>(world, &world.resource::<EntityOrder>().items)
        .filter_map(|e| {
            let r = world.get_entity(e).ok()?;
            let s = r.get::<ReactorState>()?;
            let id = r.get::<GameId>()?.0;
            let (output, load) = net.device_of(id, s.component).map_or((0.0, 0.0), |d| {
                let load = match &d.role {
                    Role::Reactor(p) => p.load,
                    _ => 0.0,
                };
                (-d.curr_consumption, load)
            });
            Some(ReactorSnapshot {
                id,
                temperature: s.temperature(),
                fission_rate: s.fission_rate(),
                turbine_output: s.turbine_output(),
                output,
                load,
                power_on: s.power_on,
                auto_temp: s.auto_temp,
            })
        })
        .collect()
}

/// Engines in item-list order.
pub fn engine_snapshots(world: &EcsWorld) -> Vec<EngineSnapshot> {
    crate::sim::having::having::<EngineState>(world, &world.resource::<EntityOrder>().items)
        .filter_map(|e| {
            let r = world.get_entity(e).ok()?;
            let s = r.get::<EngineState>()?;
            Some(EngineSnapshot {
                id: r.get::<GameId>()?.0,
                force: s.force(),
                thrust: s.last_thrust,
            })
        })
        .collect()
}

/// Steering components in item-list order.
pub fn steering_snapshots(world: &EcsWorld) -> Vec<SteeringSnapshot> {
    crate::sim::having::having::<SteeringState>(world, &world.resource::<EntityOrder>().items)
        .filter_map(|e| {
            let r = world.get_entity(e).ok()?;
            let s = r.get::<SteeringState>()?;
            Some(SteeringSnapshot {
                id: r.get::<GameId>()?.0,
                target_velocity: s.target_velocity(),
                autopilot: s.autopilot(),
                position: s.position,
                destination: s.destination(),
            })
        })
        .collect()
}

/// The kinds whose own handlers live here (the delivery leaves their
/// powered part to the generic inputs only).
pub fn handles_kind(kind: PoweredKind) -> bool {
    matches!(
        kind,
        PoweredKind::Reactor
            | PoweredKind::Consumer(
                ConsumerKind::Engine
                    | ConsumerKind::Steering
                    | ConsumerKind::Sonar
                    | ConsumerKind::SonarTransducer
            )
    )
}

/// "Power up immediately" (`reactor.md` §13) for reactor entity `e`:
/// power on, automatic control on, then 100 rounds of the full reactor
/// update and one automatic control step at speed 100, each with dt = 1/6 s,
/// restoring the available fuel after each round. No power phase runs in
/// between, so load and consumption keep their values.
pub(crate) fn power_up_immediately(world: &mut EcsWorld, e: Entity) {
    const ROUNDS: usize = 100;
    const DT: f32 = 1.0 / 6.0;
    const SPEED: f32 = 100.0;
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(component) = world.get::<ReactorState>(e).map(|r| r.component) else {
        return;
    };
    // Abyssal addition for worlds that have not ticked yet: the container
    // fuel effects (§3.1) have not run, so take the fuel the contents give.
    let missing_fuel = world
        .get::<ReactorState>(e)
        .is_some_and(|r| r.available_fuel <= 0.0);
    if missing_fuel {
        let contents = reactor_contents(world, e);
        let fuel: f32 = contents
            .iter()
            .filter_map(|c| {
                let condition = world
                    .get::<ItemCondition>(c.entity)
                    .map_or(0.0, |c| c.value);
                c.fuel.filter(|_| !(c.exclude_broken && condition <= 0.0))
            })
            .sum();
        if let Some(mut r) = world.get_mut::<ReactorState>(e) {
            r.available_fuel = fuel;
        }
    }
    let Some(fuel) = world.get_mut::<ReactorState>(e).map(|mut r| {
        r.power_on = true;
        r.auto_temp = true;
        r.available_fuel
    }) else {
        return;
    };
    for _ in 0..ROUNDS {
        update_reactor_dt(world, e, None, DT);
        let info = device_info(world, id, component);
        let (output, load) = info.map_or((0.0, 0.0), |i| (-i.consumption, i.load));
        if let Some(mut r) = world.get_mut::<ReactorState>(e) {
            r.auto_control(SPEED, DT, false, output, load);
            r.available_fuel = fuel;
        }
    }
}

impl Simulation {
    fn machine_entity(&self, id: EntityId) -> Option<Entity> {
        self.world.resource::<EntityIndex>().get(id)
    }

    /// Powers up every reactor immediately (`reactor.md` §13), as the
    /// original does for generated content and the debug command. Used by
    /// `play --reactor-on` and by tests that need a powered sub.
    pub fn power_up_reactors(&mut self) -> usize {
        let mut query = self
            .world
            .query_filtered::<Entity, bevy_ecs::query::With<ReactorState>>();
        let reactors: Vec<Entity> = query.iter(&self.world).collect();
        for &e in &reactors {
            power_up_immediately(&mut self.world, e);
        }
        reactors.len()
    }

    /// The reactor model of item `id`.
    pub fn reactor(&self, id: EntityId) -> Option<&ReactorState> {
        self.world.get::<ReactorState>(self.machine_entity(id)?)
    }

    /// The reactor model of item `id`, for operator actions between ticks
    /// (power switch, auto temp, targets, boost, last user).
    pub fn reactor_mut(&mut self, id: EntityId) -> Option<bevy_ecs::world::Mut<'_, ReactorState>> {
        let e = self.machine_entity(id)?;
        self.world.get_mut::<ReactorState>(e)
    }

    /// The engine of item `id`.
    pub fn engine(&self, id: EntityId) -> Option<&EngineState> {
        self.world.get::<EngineState>(self.machine_entity(id)?)
    }

    /// The engine of item `id`, for interface changes between ticks.
    pub fn engine_mut(&mut self, id: EntityId) -> Option<bevy_ecs::world::Mut<'_, EngineState>> {
        let e = self.machine_entity(id)?;
        self.world.get_mut::<EngineState>(e)
    }

    /// The pump of item `id`.
    pub fn pump(&self, id: EntityId) -> Option<&super::PumpState> {
        self.world.get::<super::PumpState>(self.machine_entity(id)?)
    }

    /// The pump of item `id`, for interface changes between ticks.
    pub fn pump_mut(&mut self, id: EntityId) -> Option<bevy_ecs::world::Mut<'_, super::PumpState>> {
        let e = self.machine_entity(id)?;
        self.world.get_mut::<super::PumpState>(e)
    }

    /// The steering of item `id`.
    pub fn steering(&self, id: EntityId) -> Option<&SteeringState> {
        self.world.get::<SteeringState>(self.machine_entity(id)?)
    }

    /// The steering of item `id`, for HUD-like changes between ticks.
    pub fn steering_mut(
        &mut self,
        id: EntityId,
    ) -> Option<bevy_ecs::world::Mut<'_, SteeringState>> {
        let e = self.machine_entity(id)?;
        self.world.get_mut::<SteeringState>(e)
    }

    /// Turns the autopilot of item `id` on or off through its setter; a
    /// position to maintain is taken from the controlled sub (§7.1).
    pub fn set_autopilot(&mut self, id: EntityId, on: bool) -> bool {
        let Some(e) = self.machine_entity(id) else {
            return false;
        };
        let Some(mut s) = self.world.get_mut::<SteeringState>(e) else {
            return false;
        };
        s.set_autopilot(on);
        if s.needs_refresh {
            refresh_position(&mut self.world, e);
        }
        true
    }

    /// Clicks a destination box of item `id` (`engine-steering.md` §7.4);
    /// `user` operates the terminal from now on.
    pub fn select_destination(
        &mut self,
        id: EntityId,
        destination: Destination,
        user: Option<EntityId>,
    ) -> bool {
        let user = user.and_then(|u| self.machine_entity(u));
        let Some(e) = self.machine_entity(id) else {
            return false;
        };
        let Some(mut s) = self.world.get_mut::<SteeringState>(e) else {
            return false;
        };
        if s.destination() != destination {
            s.select(destination);
            s.user = user;
        }
        refresh_steering(&mut self.world, e);
        true
    }

    /// The saved autopilot state of every steering component.
    pub fn steering_saves(&self) -> Vec<SteeringSave> {
        steering_snapshots(&self.world)
            .into_iter()
            .map(|s| SteeringSave {
                id: s.id,
                autopilot: s.autopilot,
                destination: s.destination,
            })
            .collect()
    }

    /// "Enable maintain position" of submarine `sub` (`engine-steering.md`
    /// §12, round start): every terminal of the sub that does not mostly
    /// control engines and pumps of other subs holds the sub's position.
    /// Returns how many do.
    pub fn enable_maintain_position(&mut self, sub: usize) -> usize {
        let items: Vec<Entity> = self
            .world
            .resource::<EntityOrder>()
            .items
            .iter()
            .copied()
            .filter(|&e| {
                self.world.get::<SteeringState>(e).is_some()
                    && self.world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub)
            })
            .collect();
        let position = sub_world_position(&self.world, sub);
        let mut n = 0;
        for e in items {
            let Some(machines) = connected_machines(&self.world, e) else {
                continue;
            };
            let elsewhere = machines
                .iter()
                .filter(|&&m| self.world.get::<SubIndex>(m).map(|s| s.0) != Some(sub))
                .count();
            if elsewhere > machines.len() / 2 {
                continue;
            }
            if let Some(mut s) = self.world.get_mut::<SteeringState>(e) {
                s.hold(position);
                n += 1;
            }
        }
        n
    }

    /// Length (px) of the waypoint path between two world positions, `None`
    /// without one (the sonar's marker distances, `sonar-level-content.md`
    /// §8.8).
    pub fn waypoint_distance(&mut self, from: [f32; 2], to: [f32; 2]) -> Option<f32> {
        autopilot::path_length(&mut self.world, from, to)
    }

    /// The path of terminal `id`'s autopilot: the world position of every
    /// node and the index of the current one.
    pub fn autopilot_path(&self, id: EntityId) -> Option<(Vec<[f32; 2]>, usize)> {
        let path = self.steering(id)?.nav.path.as_ref()?;
        Some((autopilot::path_points(&self.world, path), path.index))
    }

    /// The sonar of item `id`.
    pub fn sonar(&self, id: EntityId) -> Option<&SonarState> {
        self.world.get::<SonarState>(self.machine_entity(id)?)
    }

    /// The sonar of item `id`, for HUD changes (mode, zoom, direction).
    pub fn sonar_mut(&mut self, id: EntityId) -> Option<bevy_ecs::world::Mut<'_, SonarState>> {
        let e = self.machine_entity(id)?;
        self.world.get_mut::<SonarState>(e)
    }

    /// The hook requests of the last tick (meltdowns, propeller hits,
    /// pings).
    pub fn machine_events(&self) -> &[MachineEvent] {
        &self.world.resource::<MachineEvents>().0
    }
}

/// AI hook (`engine-steering.md` §12): a new `steer` order makes the
/// terminal's own sub's position the one to maintain.
pub(crate) fn hold_own_sub(world: &mut EcsWorld, e: Entity) {
    let position = world
        .get::<SubIndex>(e)
        .map(|s| sub_world_position(world, s.0));
    if let Some(mut s) = world.get_mut::<SteeringState>(e) {
        s.position = position;
    }
}

/// AI hook (`ai-objectives.md` §5.4): undocks the ports the terminal
/// controls (`1` on `toggle_docking`) when one of them is docked. The ports
/// are collected once (`engine-steering.md` §11).
pub(crate) fn undock_for_departure(world: &mut EcsWorld, e: Entity) {
    let Some(state) = world.get::<SteeringState>(e) else {
        return;
    };
    let sources = match &state.docking_sources {
        Some(s) => s.clone(),
        None => {
            let s = crate::sim::docking::docking_sources(world, e);
            if let Some(mut state) = world.get_mut::<SteeringState>(e) {
                state.docking_sources = Some(s.clone());
            }
            s
        }
    };
    let docked = sources.iter().any(|&p| {
        world
            .get::<crate::sim::docking::DockingPort>(p)
            .is_some_and(|d| d.docked)
    });
    if docked && let Some(id) = world.get::<GameId>(e).map(|g| g.0) {
        let item = world.resource::<PowerNet>().item_index(id);
        send(world, item, "toggle_docking", "1".to_owned(), None);
    }
}

/// AI hook (`ai-objectives.md` §5.4): after the autopilot setter asked for
/// it, takes the position to maintain from the controlled sub.
pub(crate) fn refresh_steering(world: &mut EcsWorld, e: Entity) {
    if world
        .get::<SteeringState>(e)
        .is_some_and(|s| s.needs_refresh)
    {
        refresh_position(world, e);
    }
}

/// The engines and pumps reachable from the item's non-power connections
/// (`engine-steering.md` §12): along wires and through the paired signal
/// connections of the items between, in both directions; one entry per
/// starting connection that reaches a machine. `None` without connections.
fn connected_machines(world: &EcsWorld, e: Entity) -> Option<Vec<Entity>> {
    connected_items(world, e, &|item| {
        world.get::<EngineState>(item).is_some() || world.get::<super::PumpState>(item).is_some()
    })
}

/// The wanted items reachable like that.
pub(crate) fn connected_items(
    world: &EcsWorld,
    e: Entity,
    wanted: &dyn Fn(Entity) -> bool,
) -> Option<Vec<Entity>> {
    /// Connections a signal passes between inside an item.
    const PAIRS: [(&str, &str); 8] = [
        ("power_in", "power_out"),
        ("signal_in1", "signal_out1"),
        ("signal_in2", "signal_out2"),
        ("signal_in3", "signal_out3"),
        ("signal_in4", "signal_out4"),
        ("signal_in", "signal_out"),
        ("signal_in1", "signal_out"),
        ("signal_in2", "signal_out"),
    ];
    let net = world.resource::<PowerNet>();
    let id = world.get::<GameId>(e)?.0;
    let starts = net.items().get(net.item_index(id)?)?.connections.clone();
    if starts.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for start in starts {
        let conn = |c: power::ConnId| net.connections().get(c.0 as usize);
        if conn(start).is_none_or(|c| c.is_power) {
            continue;
        }
        let mut seen = abyssal_core::collections::HashSet::from_iter([start]);
        let mut found: Vec<Entity> = Vec::new();
        let mut stack = vec![start];
        while let Some(c) = stack.pop() {
            for (far, owner) in net.far_ends(c) {
                let Some(item) = net.items().get(owner).map(|i| i.entity) else {
                    continue;
                };
                if wanted(item) && !found.contains(&item) {
                    found.push(item);
                }
                if seen.insert(far) {
                    stack.push(far);
                }
            }
            let Some(own) = conn(c) else { continue };
            for (a, b) in PAIRS {
                let other = if own.name == a {
                    b
                } else if own.name == b {
                    a
                } else {
                    continue;
                };
                if let Some(o) = net.item_connection_named(own.item, other)
                    && seen.insert(o)
                {
                    stack.push(o);
                }
            }
        }
        out.extend(found);
    }
    Some(out)
}

/// "Connected to a friendly outpost" (`reactor.md` §5): an outpost level,
/// the reactor's sub in team 1, and a sub docked to it (directly or through
/// others) is an outpost of the friendly NPC team.
fn connected_to_friendly_outpost(world: &EcsWorld, e: Entity) -> bool {
    use abyssal_content::jobs::Team;
    let outpost_level = world
        .get_resource::<crate::sim::npcs::NpcState>()
        .is_some_and(|s| s.outpost_level);
    if !outpost_level {
        return false;
    }
    let Some(sub) = world.get::<SubIndex>(e).map(|s| s.0) else {
        return false;
    };
    let Some(access) = world.get_resource::<crate::sim::info::SubAccess>() else {
        return false;
    };
    if access.0.get(sub).is_none_or(|i| i.team != Team::Team1) {
        return false;
    }
    let Some(docked) = world.get_resource::<crate::sim::docking::DockedSubs>() else {
        return false;
    };
    docked.connected(sub).into_iter().any(|o| {
        access
            .0
            .get(o)
            .is_some_and(|i| i.outpost && i.team == Team::FriendlyNpc)
    })
}
