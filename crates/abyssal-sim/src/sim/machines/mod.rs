// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pumps, vents and oxygen generators: the item components that move water
//! and oxygen inside submarines, and the round-start ballast
//! neutralisation. Reactors, engines, steering and sonar live in
//! [`devices`] and their own modules.
//! Rules: `docs/specs/pumps-vents-oxygen.md` (order: `docs/specs/game-loop.md`
//! §3.3, §6); `docs/specs/reactor.md`, `docs/specs/engine-steering.md`,
//! `docs/specs/sonar.md`.
//!
//! Each component is an ECS component on its item entity ([`PumpState`],
//! [`VentState`], [`OxygenGeneratorState`]). On/off, voltage and draw of
//! pumps and generators live in their powered component in the
//! [`PowerNet`]; the pump's flow and disabled flag are copied there before
//! each solve ([`MachineDraw`](super::power::MachineDraw)). Item link lists
//! are kept in [`ItemLinks`] because vent auto-linking edits them.

pub mod autopilot;
pub mod devices;
pub mod engine;
pub mod hulls;
pub mod oxygen;
pub mod power_up;
pub(crate) mod propeller;
pub mod pump;
pub mod reactor;
pub mod singular;
pub mod sonar;
pub mod steering;

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::range_f32;
use abyssal_physics::BodyType;
use bevy_ecs::prelude::{
    Entity, IntoScheduleConfigs, Query, Res, ResMut, Resource, World as EcsWorld,
};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::system::SystemParam;

pub use devices::{
    DevicePart, EngineSnapshot, MachineEvent, MachineEvents, ReactorSnapshot, SteeringSnapshot,
};
pub use engine::EngineState;
pub use hulls::HullRect;
pub use oxygen::{OxygenGeneratorState, VentShare, VentState};
pub use pump::PumpState;
pub use reactor::ReactorState;
pub use sonar::{LinkedTransducer, SonarState, TransducerState};
pub use steering::{Destination, SteeringState};

use super::water::{GapState, HullState};
use super::{
    EntityIndex, EntityOrder, GameId, ItemCondition, Physics, SubIndex, TickCount, TickSet,
    Unsynced, power,
};
use crate::entities::{EntityKind, MapEntity};
use crate::sim::power::PowerNet;
use crate::sim::power::math::parse_serialized_f32;
use crate::{EntityId, World};

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: §5.1 refresh timer start, §8 constants.
const INITIAL_REFRESH_MAX: f32 = 5.0;
const NEUTRAL_BALLAST_DEFAULT: f32 = 0.5;
const NEUTRAL_BALLAST_SAFETY: f32 = 0.9;
/// Containers nest at most this deep when looking for an item's hull.
const MAX_CONTAINER_DEPTH: usize = 16;

/// Link lists of items (the `linked` attribute, `submarine-format.md`
/// §3.1), in list order, as runtime entities. Vent auto-linking (§4.2)
/// appends to them, so they are state, not records.
#[derive(Resource, Debug, Default, Clone)]
pub struct ItemLinks(pub HashMap<Entity, Vec<Entity>>);

impl ItemLinks {
    /// The link list of `item` (empty when it has none).
    pub fn of(&self, item: Entity) -> &[Entity] {
        self.0.get(&item).map_or(&[], Vec::as_slice)
    }

    fn unlink(&mut self, a: Entity, b: Entity) {
        if let Some(l) = self.0.get_mut(&a) {
            l.retain(|&x| x != b);
        }
        if let Some(l) = self.0.get_mut(&b) {
            l.retain(|&x| x != a);
        }
    }

    fn link(&mut self, a: Entity, b: Entity) {
        self.0.entry(a).or_default().push(b);
        self.0.entry(b).or_default().push(a);
    }
}

/// Load-time facts the ballast neutralisation needs (§8).
#[derive(Resource, Debug, Default, Clone)]
pub struct BallastInfo {
    /// Raw room name of each hull.
    pub room_names: HashMap<Entity, String>,
    /// `NeutralBallastLevel` of every steering component, in item-list
    /// order, with its submarine index.
    pub steering: Vec<(usize, f32)>,
}

/// Read-only state of one pump after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PumpSnapshot {
    /// Game id of the pump item.
    pub id: EntityId,
    /// Flow percentage −100 … 100.
    pub flow_percentage: f32,
    /// Current flow (px² per tick, signed).
    pub current_flow: f32,
    /// On.
    pub active: bool,
}

/// Read-only state of one oxygen generator after a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OxygenGeneratorSnapshot {
    /// Game id of the generator item.
    pub id: EntityId,
    /// Output this tick (px²/s).
    pub current_flow: f32,
}

/// Builds the machine components after hulls, gaps and the power net exist
/// (each item's map-loaded step: current hull, then vent auto-linking, in
/// item-list order).
pub fn build(world: &mut EcsWorld, records: &World, prefabs: &MapPrefabs) {
    let hull_rects: Vec<HullRect> = {
        let order = world.resource::<EntityOrder>();
        order
            .hulls
            .iter()
            .filter_map(|&e| {
                let h = world.get::<HullState>(e)?;
                Some(HullRect {
                    entity: e,
                    sub: h.sub,
                    rect: h.rect,
                })
            })
            .collect()
    };
    let by_id: HashMap<EntityId, (usize, &MapEntity)> = records
        .submarines
        .iter()
        .enumerate()
        .flat_map(|(s, sub)| sub.entities.iter().map(move |e| (e.id, (s, e))))
        .collect();
    let mut links = ItemLinks::default();
    let mut ballast = BallastInfo::default();
    // (entity, sub, identifier, tags) of every item, in item-list order.
    let mut matchable: Vec<(Entity, usize, &str, &[String])> = Vec::new();
    let mut auto_linking: Vec<Entity> = Vec::new();
    for (sub_index, sub) in records.submarines.iter().enumerate() {
        for e in &sub.entities {
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            let item = match &e.kind {
                EntityKind::Hull(h) => {
                    ballast.room_names.insert(entity, h.room_name.clone());
                    continue;
                }
                EntityKind::Item(i) => i,
                _ => continue,
            };
            let mapped: Vec<Entity> = {
                let index = world.resource::<EntityIndex>();
                e.links.iter().filter_map(|id| index.get(*id)).collect()
            };
            if !mapped.is_empty() {
                links.0.insert(entity, mapped);
            }
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            matchable.push((entity, sub_index, &prefab.identifier, &item.tags));
            let (sub_of_item, centre) = item_position(e, sub_index, &by_id);
            let hull = hulls::find_item_hull(&hull_rects, sub_of_item, centre);
            if machine_states(world, entity, prefab, item, hull, e.rect.center()) {
                auto_linking.push(entity);
            }
            for (k, def) in prefab.components.iter().enumerate() {
                if def.name.eq_ignore_ascii_case("steering") {
                    let saved = item.components.get(k).and_then(Option::as_ref);
                    let mut level = NEUTRAL_BALLAST_DEFAULT;
                    for el in std::iter::once(&def.element).chain(saved) {
                        if let Some(v) = el
                            .attr("neutralballastlevel")
                            .and_then(parse_serialized_f32)
                            && !v.is_nan()
                        {
                            level = v.clamp(0.0, 1.0);
                        }
                    }
                    ballast.steering.push((sub_index, level));
                }
            }
        }
    }
    auto_link(world, &mut links, &auto_linking, &matchable);
    world.insert_resource(links);
    world.insert_resource(ballast);
    devices::build(world, records, prefabs);
}

/// The submarine and sub-local point an item's hull is looked up at: its
/// rect centre, or that of its outermost container (§2.1).
fn item_position(
    e: &MapEntity,
    sub: usize,
    by_id: &HashMap<EntityId, (usize, &MapEntity)>,
) -> (usize, [f32; 2]) {
    let mut current = (sub, e);
    for _ in 0..MAX_CONTAINER_DEPTH {
        let EntityKind::Item(i) = &current.1.kind else {
            break;
        };
        match i.container.and_then(|c| by_id.get(&c)) {
            Some(&(s, parent)) => current = (s, parent),
            None => break,
        }
    }
    (current.0, current.1.rect.center())
}

/// §4.2 for every vent with an auto-link spec, in item-list order.
fn auto_link(
    world: &mut EcsWorld,
    links: &mut ItemLinks,
    vents: &[Entity],
    items: &[(Entity, usize, &str, &[String])],
) {
    for &vent in vents {
        let (spec, sub) = {
            let Some(v) = world.get::<VentState>(vent) else {
                continue;
            };
            let sub = items.iter().find(|i| i.0 == vent).map(|i| i.1);
            (v.auto_link.clone(), sub)
        };
        let Some(sub) = sub else { continue };
        if let Some(mut v) = world.get_mut::<VentState>(vent) {
            v.auto_linked = true;
        }
        let existing = links.of(vent).to_vec();
        for other in existing {
            let keep = world.get::<VentState>(other).is_some_and(|o| o.auto_linked);
            if !keep {
                links.unlink(vent, other);
            }
        }
        // Only the vent's own submarine: a submarine's items link before
        // its shuttles dock (§4.2).
        for &(item, item_sub, identifier, tags) in items {
            if item == vent || item_sub != sub {
                continue;
            }
            let matches = spec.iter().any(|s| {
                s.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| s.eq_ignore_ascii_case(t))
            });
            if matches {
                links.link(vent, item);
            }
        }
    }
}

/// The pump, vent and oxygen generator states of one item (at load, and
/// for items created at runtime). Returns true when its vent links itself
/// automatically.
pub(crate) fn machine_states(
    world: &mut EcsWorld,
    entity: Entity,
    prefab: &abyssal_content::prefabs::ItemPrefab,
    item: &crate::entities::Item,
    hull: Option<Entity>,
    centre: [f32; 2],
) -> bool {
    let has_panel = prefab
        .components
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case("connectionpanel"));
    let mut pump: Option<PumpState> = None;
    let mut vent: Option<VentState> = None;
    let mut generator: Option<OxygenGeneratorState> = None;
    let mut auto = false;
    for (k, def) in prefab.components.iter().enumerate() {
        let saved = item.components.get(k).and_then(Option::as_ref);
        match def.name.to_ascii_lowercase().as_str() {
            "pump" if pump.is_none() => {
                let mut p = PumpState::new(k, &def.element, saved);
                p.hull = hull;
                p.has_panel = has_panel;
                p.ballast_tag = item.tags.iter().any(|t| t.eq_ignore_ascii_case("ballast"));
                pump = Some(p);
            }
            "vent" if vent.is_none() => {
                let mut v = VentState::new(k, &def.element, saved);
                v.hull = hull;
                v.centre = centre;
                auto = !v.auto_link.is_empty();
                vent = Some(v);
            }
            "oxygengenerator" if generator.is_none() => {
                let timer = range_f32(
                    &mut world.resource_mut::<Unsynced>().0,
                    0.0,
                    INITIAL_REFRESH_MAX,
                );
                let mut g = OxygenGeneratorState::new(k, &def.element, saved, timer);
                g.hull = hull;
                generator = Some(g);
            }
            _ => {}
        }
    }
    let mut spawned = world.entity_mut(entity);
    if let Some(p) = pump {
        spawned.insert(p);
    }
    if let Some(v) = vent {
        spawned.insert(v);
    }
    if let Some(g) = generator {
        spawned.insert(g);
    }
    auto
}

/// Registers the machine systems: the draw inputs before the power solve
/// and the component updates in the item stage.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(sync_draw.in_set(TickSet::Power).before(power::solve_power));
    devices::add_systems(schedule);
    // The component updates run in the unified item loop (`sim/items.rs`)
    // through [`update_part`].
}

/// Copies the pump state the draw rule reads into its powered component
/// (§3.6), and keeps pumps with unevaluated activity conditionals off.
fn sync_draw(mut net: ResMut<PowerNet>, pumps: Query<(&GameId, &PumpState)>) {
    for (id, p) in &pumps {
        if let Some(d) = net.device_of_mut(id.0, p.component) {
            d.machine.flow_percentage = p.flow_percentage;
            d.machine.disabled = p.disabled;
            if p.activity_conditionals {
                d.set_active(false);
            }
        }
    }
}

/// Which machine component of an item to update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachinePart {
    /// The pump (§3.3).
    Pump,
    /// The vent (§4.3).
    Vent,
    /// The oxygen generator (§5.2).
    OxygenGenerator,
}

/// What the machine updates read and write, borrowed by the item loop.
#[derive(SystemParam)]
pub struct MachineParams<'w, 's> {
    ticks: Res<'w, TickCount>,
    links: Res<'w, ItemLinks>,
    net: ResMut<'w, PowerNet>,
    items: Query<'w, 's, (&'static GameId, &'static ItemCondition)>,
    pumps: Query<'w, 's, &'static mut PumpState>,
    vents: Query<'w, 's, &'static mut VentState>,
    generators: Query<'w, 's, &'static mut OxygenGeneratorState>,
    hulls: Query<'w, 's, &'static mut HullState>,
    gaps: Query<'w, 's, &'static GapState>,
}

/// One machine component's update (§3.3, §4.3, §5.2), called by the item
/// loop in component order for items that are not disabled.
pub fn update_part(p: &mut MachineParams<'_, '_>, e: Entity, part: MachinePart) {
    let dt = STEP;
    // The round timer has already advanced in this tick's session stage.
    let now = (p.ticks.0 + 1) as f64 * super::clock::STEP;
    let Ok((id, condition)) = p.items.get(e) else {
        return;
    };
    let id = id.0;
    let ratio = condition.ratio();
    let broken = condition.value <= 0.0;
    match part {
        MachinePart::Pump => {
            update_pump(e, id, ratio, broken, &mut p.net, &mut p.pumps, &mut p.hulls)
        }
        MachinePart::Vent => update_vent(e, broken, now, &p.links, &mut p.vents, &mut p.hulls),
        MachinePart::OxygenGenerator => {
            let Ok(mut g) = p.generators.get_mut(e) else {
                return;
            };
            let Some(dev) = p.net.device_of(id, g.component) else {
                return;
            };
            if !dev.is_active() {
                return;
            }
            // Broken update: output 0, vents decay on their own.
            g.current_flow = 0.0;
            if broken || g.hull.is_none() {
                return;
            }
            let pc = dev.power_consumption;
            if pc > 0.0 && !p.net.has_power(dev) {
                return;
            }
            let voltage = p.net.voltage(dev);
            g.current_flow = g.output(voltage, pc, ratio);
            g.distribute(dt, p.links.of(e), &mut p.vents, &p.hulls, &p.gaps);
        }
    }
}

fn update_pump(
    e: Entity,
    id: EntityId,
    ratio: f32,
    broken: bool,
    net: &mut PowerNet,
    pumps: &mut Query<&mut PumpState>,
    hulls: &mut Query<&mut HullState>,
) {
    let Ok(mut p) = pumps.get_mut(e) else { return };
    if broken && !p.update_when_broken {
        // No update: timers stop, the current flow keeps its value.
        p.on_active = false;
    } else {
        let device = net.device_of(id, p.component);
        let voltage = device.map_or(0.0, |d| net.voltage(d));
        p.update(STEP, device, voltage, ratio, hulls);
    }
    // The pump's own OnActive rule replaces the generic powered one.
    if let Some(d) = net.device_of_mut(id, p.component) {
        d.on_active = p.on_active;
    }
}

fn update_vent(
    e: Entity,
    broken: bool,
    now: f64,
    links: &ItemLinks,
    vents: &mut Query<&mut VentState>,
    hulls: &mut Query<&mut HullState>,
) {
    match vents.get(e) {
        Ok(v) if v.active && !broken => {}
        _ => return,
    }
    let intakes: Vec<(Entity, f32)> = links
        .of(e)
        .iter()
        .filter_map(|&l| {
            let v = vents.get(l).ok()?;
            (v.max_flow_to_others > 0.0).then_some((v.hull?, v.max_flow_to_others))
        })
        .collect();
    let Ok(mut v) = vents.get_mut(e) else { return };
    if v.begin(STEP, hulls) {
        v.update(STEP, now, &intakes, hulls);
    }
}

/// Delivers a signal to item `id`'s input `connection` (§3.4 for pumps; the
/// generic `toggle`/`set_active`/`set_state` inputs for vents). The item
/// must have the input. Returns true when a machine component took it.
pub fn receive_signal(world: &mut EcsWorld, id: EntityId, connection: &str, value: &str) -> bool {
    let Some(e) = world.resource::<EntityIndex>().get(id) else {
        return false;
    };
    let has_input = world
        .resource::<PowerNet>()
        .connection_named(id, connection)
        .is_some();
    if !has_input {
        return false;
    }
    if world.get::<PumpState>(e).is_some() {
        return pump_signal(world, e, id, connection, value);
    }
    vent_signal(world, e, connection, value)
}

/// A signal into a pump's connection `connection` (§3.4). Returns true
/// when the pump took it.
pub(crate) fn pump_signal(
    world: &mut EcsWorld,
    e: Entity,
    id: EntityId,
    connection: &str,
    value: &str,
) -> bool {
    world.resource_scope(|world, mut net: bevy_ecs::world::Mut<PowerNet>| {
        let Some(mut p) = world.get_mut::<PumpState>(e) else {
            return false;
        };
        let component = p.component;
        p.receive_signal(connection, value, net.device_of_mut(id, component))
    })
}

/// The generic inputs of a vent (`signals.md` §7.1). Returns true when the
/// vent took the signal.
pub(crate) fn vent_signal(world: &mut EcsWorld, e: Entity, connection: &str, value: &str) -> bool {
    let Some(mut v) = world.get_mut::<VentState>(e) else {
        return false;
    };
    match connection {
        "toggle" if value != "0" => v.active = !v.active,
        "set_active" | "set_state" => v.active = value != "0",
        _ => return false,
    }
    true
}

/// Ballast neutralisation (§8) of submarine `sub`. Returns false when the
/// submarine was skipped (not dynamic, or unknown).
pub fn neutralize_ballast(world: &mut EcsWorld, sub: usize) -> bool {
    let dynamic = {
        let physics = &world.resource::<Physics>().0;
        physics
            .submarine_body(sub)
            .and_then(|b| physics.solver().body(b))
            .is_some_and(|b| b.body_type() == BodyType::Dynamic)
    };
    if !dynamic {
        return false;
    }
    // Step 2: the last steering component of the submarine wins.
    let info = world.resource::<BallastInfo>().clone();
    let neutral = info
        .steering
        .iter()
        .rev()
        .find(|(s, _)| *s == sub)
        .map_or(NEUTRAL_BALLAST_DEFAULT, |(_, n)| *n);
    // Step 3.
    let items = world.resource::<EntityOrder>().items.clone();
    let mut ballast: Vec<Entity> = Vec::new();
    for e in items {
        if world.get::<SubIndex>(e).is_none_or(|s| s.0 != sub) {
            continue;
        }
        let Some(p) = world.get::<PumpState>(e) else {
            continue;
        };
        let Some(hull) = p.hull.filter(|_| p.has_panel) else {
            continue;
        };
        let room = info.room_names.get(&hull).map_or("", String::as_str);
        if !(p.ballast_tag || room.to_lowercase().contains("ballast")) {
            continue;
        }
        if let Some(mut p) = world.get_mut::<PumpState>(e) {
            p.set_flow(0.0);
        }
        if !ballast.contains(&hull) {
            ballast.push(hull);
        }
    }
    // Steps 4–6.
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    let (mut total, mut dry_water) = (0.0f32, 0.0f32);
    for &h in &hulls {
        let Some(state) = world.get::<HullState>(h) else {
            continue;
        };
        if state.sub != sub {
            continue;
        }
        total += state.volume();
        if !ballast.contains(&h) {
            dry_water += state.water;
        }
    }
    let n = (neutral - dry_water / total) * NEUTRAL_BALLAST_SAFETY;
    for h in ballast {
        if let Some(mut state) = world.get_mut::<HullState>(h) {
            let w = state.volume() * n;
            state.set_water(w);
        }
    }
    true
}

/// Pumps in item-list order.
pub fn pump_snapshots(world: &EcsWorld) -> Vec<PumpSnapshot> {
    let net = world.resource::<PowerNet>();
    crate::sim::having::having::<PumpState>(world, &world.resource::<EntityOrder>().items)
        .filter_map(|e| {
            let r = world.get_entity(e).ok()?;
            let p = r.get::<PumpState>()?;
            let id = r.get::<GameId>()?.0;
            Some(PumpSnapshot {
                id,
                flow_percentage: p.flow_percentage,
                current_flow: p.current_flow,
                active: net
                    .device_of(id, p.component)
                    .is_some_and(power::Device::is_active),
            })
        })
        .collect()
}

/// Oxygen generators in item-list order.
pub fn generator_snapshots(world: &EcsWorld) -> Vec<OxygenGeneratorSnapshot> {
    crate::sim::having::having::<OxygenGeneratorState>(
        world,
        &world.resource::<EntityOrder>().items,
    )
    .filter_map(|e| {
        let r = world.get_entity(e).ok()?;
        let g = r.get::<OxygenGeneratorState>()?;
        Some(OxygenGeneratorSnapshot {
            id: r.get::<GameId>()?.0,
            current_flow: g.current_flow,
        })
    })
    .collect()
}

/// Numbers of pumps, vents and oxygen generators (diagnostics).
pub fn counts(world: &EcsWorld) -> (usize, usize, usize) {
    let mut n = (0, 0, 0);
    for &e in &world.resource::<EntityOrder>().items {
        let Ok(r) = world.get_entity(e) else { continue };
        n.0 += usize::from(r.contains::<PumpState>());
        n.1 += usize::from(r.contains::<VentState>());
        n.2 += usize::from(r.contains::<OxygenGeneratorState>());
    }
    n
}
