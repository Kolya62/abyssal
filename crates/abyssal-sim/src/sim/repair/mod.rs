// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item damage, deterioration and repair: the condition model's max
//! condition and setter flags, the `Repairable` component (its update in
//! the item loop, spontaneous wear with stress and delay, repair with the
//! success roll, sabotage, tinkering, the quick-time boost, `condition_out`)
//! and the damage entry points (attacks, explosions, EMP).
//!
//! Rules: `docs/specs/repair.md` (§1 condition model, §2 data, §3 update
//! order, §4 deterioration, §5 damage sources, §7 repair, §13 order within
//! the tick). Water and fire damage are content effects (`InWater`,
//! `OnFire`) run by `sim/effects`; junction box and relay overvoltage live
//! in `sim/power` (`power.md` §7.3, §8.5).
//!
//! Design: every item gets a [`Durability`] (prefab health, multipliers,
//! flags); items with `Repairable` components get an [`ItemRepair`] with
//! one [`RepairUnit`] per component, run by the item loop at the
//! component's place ([`update`]). [`RepairStats`] are what the talents of a
//! character change. The user interface, network, AI and client visuals are
//! reported as [`RepairEvent`]s.

mod damage;
mod fix;
pub mod math;
mod service;
mod wear;

use abyssal_content::prefabs::repairable::{ItemDurabilityDef, RepairableDef, parse_repairable};
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

pub use damage::{DamageSource, set_condition};
pub(crate) use fix::raise_limit;
pub use math::{QuickTime, max_condition};

use super::interaction::{InteractionEvent, InteractionEvents};
use super::net::{NetAction, actions};
use super::power::PowerNet;
use super::signals::{self, Signal};
use super::{EntityIndex, EntityOrder, GameId, ItemCondition, TickCount, TickSet, Unsynced};
use crate::{EntityId, EntityKind};

/// One tick in seconds (`f32` view of [`super::STEP`]).
pub(crate) const STEP: f32 = super::clock::STEP as f32;

/// A repair action (§2.3; the network sends it in 2 bits).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepairAction {
    /// Nothing.
    #[default]
    None = 0,
    /// Repair.
    Repair = 1,
    /// Sabotage (traitors).
    Sabotage = 2,
    /// Tinker (talent feature).
    Tinker = 3,
}

/// An item's durability facts (§1.1): what the max condition is made of
/// and the flags that block writes and attacks.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Durability {
    /// Prefab values (health, damage flags and multipliers).
    pub def: ItemDurabilityDef,
    /// `HealthMultiplier`.
    pub health_multiplier: f32,
    /// `MaxRepairConditionMultiplier` `m`.
    pub repair_multiplier: f32,
    /// `Indestructible` (instance: the prefab value).
    pub indestructible: bool,
    /// `InvulnerableToDamage`.
    pub invulnerable: bool,
}

impl Durability {
    /// Max condition `M` from the factors.
    pub fn max_condition(&self) -> f32 {
        max_condition(
            self.def.health,
            self.health_multiplier,
            self.repair_multiplier,
        )
    }

    /// Default max condition `M ÷ m`.
    pub fn default_max(&self) -> f32 {
        max_condition(self.def.health, self.health_multiplier, 1.0)
    }
}

/// The run-time state of one `Repairable` component (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairUnit {
    /// The component's values.
    pub def: RepairableDef,
    /// Deterioration delay left (s).
    pub deterioration_timer: f32,
    /// Forced deterioration left (s, sabotage).
    pub forced_timer: f32,
    /// Updates since the last deterioration step.
    pub tick_counter: u32,
    /// Stress multiplier (≥ 1).
    pub stress_multiplier: f32,
    /// "In use until" (total game time, s).
    pub last_active_time: f64,
    /// The character working on the item.
    pub fixer: Option<Entity>,
    /// The fixer's action.
    pub action: RepairAction,
    /// The tool in use.
    pub repair_item: Option<Entity>,
    /// Tinkering time left (s; infinite for fabricators).
    pub tinkering_duration: f32,
    /// Tinkering strength.
    pub tinkering_strength: f32,
    /// Tinkering powers the item's devices.
    pub tinkering_powers_devices: bool,
    /// Tinkered with in the last update.
    pub is_tinkering: bool,
    /// Was below the repair threshold during the current action.
    pub was_broken: bool,
    /// Was above the sabotage minimum during the current action.
    pub was_good: bool,
    /// `condition_out` cache: the last integer and its text.
    out_cache: Option<(i32, String)>,
    /// An interface request consumed at the start of the next update.
    request: Option<(Entity, RepairAction)>,
}

impl RepairUnit {
    fn new(def: RepairableDef, timer: f32) -> Self {
        Self {
            def,
            deterioration_timer: timer,
            forced_timer: 0.0,
            tick_counter: 0,
            stress_multiplier: 1.0,
            last_active_time: 0.0,
            fixer: None,
            action: RepairAction::None,
            repair_item: None,
            tinkering_duration: 0.0,
            tinkering_strength: 0.0,
            tinkering_powers_devices: false,
            is_tinkering: false,
            was_broken: false,
            was_good: false,
            out_cache: None,
            request: None,
        }
    }
}

/// The `Repairable` components of an item in component order.
#[derive(Component, Debug, Clone, PartialEq, Default)]
pub struct ItemRepair {
    /// One per component.
    pub units: Vec<RepairUnit>,
}

impl ItemRepair {
    /// The unit of component `k`.
    pub fn unit(&self, k: usize) -> Option<&RepairUnit> {
        self.units.iter().find(|u| u.def.component == k)
    }

    fn unit_mut(&mut self, k: usize) -> Option<&mut RepairUnit> {
        self.units.iter_mut().find(|u| u.def.component == k)
    }
}

/// A character's repair stats: read from its talents for every use, plus
/// what this component adds (tests). Skills are the character's effective skill levels
/// (`character-info.md` §4.5, [`crate::sim::info::skill_level`]).
#[derive(Component, Debug, Clone, PartialEq, Default)]
pub struct RepairStats {
    /// `RepairSpeed` stat.
    pub repair_speed: f32,
    /// `MechanicalRepairSpeed` stat.
    pub mechanical_repair_speed: f32,
    /// `ElectricalRepairSpeed` stat.
    pub electrical_repair_speed: f32,
    /// `MaxRepairConditionMultiplierMechanical` stat.
    pub max_repair_mechanical: f32,
    /// `MaxRepairConditionMultiplierElectrical` stat.
    pub max_repair_electrical: f32,
    /// Ability flag `CanTinker`.
    pub can_tinker: bool,
    /// Ability flag `CanTinkerFabricatorsAndDeconstructors`.
    pub can_tinker_fabricators: bool,
    /// `TinkeringDuration` stat (s).
    pub tinkering_duration: f32,
    /// `TinkeringStrength` stat.
    pub tinkering_strength: f32,
    /// `TinkeringDamage` stat.
    pub tinkering_damage: f32,
    /// Ability flag `TinkeringPowersDevices`.
    pub tinkering_powers_devices: bool,
    /// A traitor (may sabotage).
    pub traitor: bool,
}

/// Per item prefab facts repairs need (tools, component kinds).
#[derive(Resource, Debug, Default)]
pub struct RepairLibrary {
    /// Durability values by item prefab index.
    pub durability: Vec<ItemDurabilityDef>,
    /// Component kinds by item prefab index.
    pub kinds: Vec<PrefabKinds>,
}

/// Which components an item prefab has (tinkering and the holdable of
/// tools, §2.4, §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PrefabKinds {
    /// Has an `Engine`.
    pub engine: bool,
    /// Has a `Pump`.
    pub pump: bool,
    /// Has a `Fabricator`.
    pub fabricator: bool,
    /// Has a `Deconstructor`.
    pub deconstructor: bool,
    /// The first holdable-family component (tools' OnSuccess/OnFailure).
    pub holdable: Option<usize>,
}

/// Simulation-level settings of the repair rules.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct RepairConfig {
    /// Selecting a damaged `Repairable` with the `Use` key starts a repair
    /// as if the interface's Repair button were pressed. Not the
    /// original's rule (§7.1: only the interface starts actions): a
    /// convenience for headless tests and tools; off by default, and the
    /// viewer uses the repair interface instead.
    pub start_on_select: bool,
    /// A friendly outpost level is loaded (no spontaneous wear, §4.1).
    pub friendly_outpost: bool,
    /// The tutorial game mode runs (no spontaneous wear, §4.1).
    pub tutorial: bool,
}

/// Something the repair rules did that the interface, network, AI, skill
/// system, talents or client presentation react to (§7–§10).
#[derive(Debug, Clone, PartialEq)]
pub enum RepairEvent {
    /// An action started (server: log line and a component state event).
    Started {
        /// The item.
        item: EntityId,
        /// The fixer.
        character: EntityId,
        /// The action.
        action: RepairAction,
    },
    /// The success roll failed: OnFailure effects ran, nothing started.
    StartFailed {
        /// The item.
        item: EntityId,
        /// The character.
        character: EntityId,
    },
    /// The fixer stopped (state event; the repair sound fades out).
    Stopped {
        /// The item.
        item: EntityId,
        /// The former fixer.
        character: EntityId,
        /// The action that ended.
        action: RepairAction,
    },
    /// A repair reached full condition (§7.5): skill gain for each listed
    /// skill when the item had been below its threshold (`SkillIncrease
    /// PerRepair` from `SkillSettings.xml`, skill hook), achievement and
    /// "repair complete" talent hooks.
    Completed {
        /// The item.
        item: EntityId,
        /// The fixer.
        character: EntityId,
        /// Required skills that gain (empty when it was not broken).
        skills: Vec<String>,
    },
    /// A sabotage reached its target (§7.10): skill gain hook
    /// (`SkillIncreasePerSabotage`), forced deterioration started.
    Sabotaged {
        /// The item.
        item: EntityId,
        /// The saboteur.
        character: EntityId,
        /// Required skills that gain.
        skills: Vec<String>,
    },
    /// A quick-time press was applied (§7.6).
    Boost {
        /// The item.
        item: EntityId,
        /// Success.
        success: bool,
    },
    /// The deterioration delay or the forced deterioration ran out
    /// (server: component state event).
    TimerElapsed {
        /// The item.
        item: EntityId,
    },
    /// A junction box broke from overvoltage: zap sound and 10 spark
    /// particles at the item (single player only, `power.md` §7.3 step 6).
    Zap {
        /// The item.
        item: EntityId,
    },
}

/// Outbox of [`RepairEvent`]s.
#[derive(Resource, Debug, Default)]
pub struct RepairEvents {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events of the current tick.
    pub events: Vec<RepairEvent>,
    /// Events not yet taken by [`crate::Simulation::take_repair_events`].
    pub pending: Vec<RepairEvent>,
}

/// Pushes an event.
pub(crate) fn push_event(world: &mut World, event: RepairEvent) {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    if let Some(mut out) = world.get_resource_mut::<RepairEvents>() {
        if out.tick != tick {
            out.tick = tick;
            out.events.clear();
        }
        out.events.push(event.clone());
        out.pending.push(event);
        if out.pending.len() > 4096 {
            out.pending.drain(..2048);
        }
    }
}

/// Read-only repair state of one item after a tick (viewer: progress bars,
/// broken sprites, HUD icons, repair sound).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairSnapshot {
    /// Game id of the item.
    pub id: EntityId,
    /// Item prefab index.
    pub prefab: usize,
    /// Condition.
    pub condition: f32,
    /// Max condition `M`.
    pub max_condition: f32,
    /// Condition in percent of the default max (`M ÷ m`); above 100 after a
    /// boosted repair. Broken sprites and emitters use it.
    pub percent: f32,
    /// What it looks like to the player: 0 for a device a psychosis shows
    /// as broken, else `percent`.
    pub looks: f32,
    /// Condition ≤ 0.
    pub broken: bool,
    /// Below the first `Repairable`'s repair threshold.
    pub needs_repair: bool,
    /// Below half the threshold (HUD broken-item icon).
    pub icon: bool,
    /// The fixer (first component with one).
    pub fixer: Option<EntityId>,
    /// Its action.
    pub action: RepairAction,
    /// Wearing right now: in use, the delay over, above the floor.
    pub deteriorating: bool,
    /// Deterioration delay left (s) of the first component.
    pub delay: f32,
    /// Stress multiplier of the first component.
    pub stress: f32,
    /// Forced deterioration left (s).
    pub forced: f32,
}

/// Builds every item's [`Durability`] and [`ItemRepair`] and the
/// resources, after the item loop parts, machines and inventories exist.
/// The deterioration delays are drawn from the unsynced stream in item
/// order (§2.3).
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let library = RepairLibrary {
        durability: prefabs
            .items
            .iter()
            .map(|p| ItemDurabilityDef::from_prefab(p))
            .collect(),
        kinds: prefabs
            .items
            .iter()
            .map(|p| {
                let has = |n: &str| p.components.iter().any(|c| c.name.eq_ignore_ascii_case(n));
                PrefabKinds {
                    engine: has("engine"),
                    pump: has("pump"),
                    fabricator: has("fabricator"),
                    deconstructor: has("deconstructor"),
                    holdable: p.components.iter().position(|c| {
                        [
                            "holdable",
                            "meleeweapon",
                            "rangedweapon",
                            "repairtool",
                            "throwable",
                            "sprayer",
                        ]
                        .iter()
                        .any(|n| c.name.eq_ignore_ascii_case(n))
                    }),
                }
            })
            .collect(),
    };
    let mut errors = 0usize;
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            errors += item_state(world, entity, library.durability[item.prefab], prefab, item);
        }
    }
    if errors > 0 {
        tracing::warn!("{errors} Repairable content errors (see debug log)");
    }
    world.insert_resource(library);
    world.insert_resource(RepairConfig::default());
    world.insert_resource(RepairEvents::default());
}

/// The highest quality level.
// Matches original behaviour: normal 0 to masterwork 3.
const MAX_QUALITY: i32 = 3;

/// `QualityLevel` of a saved item: its share of the max condition too
/// (§1.1); the condition percentage stays.
fn saved_quality(
    world: &mut World,
    entity: Entity,
    prefab: &ItemPrefab,
    item: &crate::entities::Item,
) {
    let level = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("quality"))
        .and_then(|k| item.components.get(k)?.as_ref()?.attr("qualitylevel"))
        .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
        .map_or(0, |q| q.clamp(0, MAX_QUALITY));
    if level == 0 {
        return;
    }
    let factor = 1.0 + prefab.quality_condition * level as f32;
    let mut e = world.entity_mut(entity);
    e.insert(crate::sim::fabricators::run::ItemQuality(level));
    if let Some(mut d) = e.get_mut::<Durability>() {
        d.health_multiplier *= factor;
    }
    if let Some(mut c) = e.get_mut::<ItemCondition>() {
        c.max *= factor;
        c.value *= factor;
    }
}

/// One item's [`Durability`] and [`ItemRepair`] (at load, and for items
/// created at runtime); returns the number of content errors.
pub(crate) fn item_state(
    world: &mut World,
    entity: Entity,
    def: ItemDurabilityDef,
    prefab: &ItemPrefab,
    item: &crate::entities::Item,
) -> usize {
    let mut errors = 0;
    let [tolerance, damage, probability] = item.impact;
    let def = ItemDurabilityDef {
        impact_tolerance: tolerance.map_or(def.impact_tolerance, |t| t.max(0.0)),
        impact_damage: damage.unwrap_or(def.impact_damage),
        impact_damage_probability: probability.unwrap_or(def.impact_damage_probability),
        ..def
    };
    world.entity_mut(entity).insert(Durability {
        def,
        health_multiplier: item.health_multiplier,
        repair_multiplier: item.max_repair_condition_multiplier,
        indestructible: def.indestructible,
        invulnerable: item.invulnerable_to_damage,
    });
    saved_quality(world, entity, prefab, item);
    let mut units = Vec::new();
    for k in 0..prefab.components.len() {
        let saved = item.components.get(k).and_then(Option::as_ref);
        let mut issues = Vec::new();
        let Some(r) = parse_repairable(prefab, k, saved, &mut issues) else {
            continue;
        };
        for issue in issues {
            errors += 1;
            tracing::debug!("repairable: {issue}");
        }
        let timer = {
            let mut rng = world.resource_mut::<Unsynced>();
            range_f32(
                &mut rng.0,
                r.min_deterioration_delay,
                r.max_deterioration_delay,
            )
        };
        units.push(RepairUnit::new(r, timer));
    }
    if !units.is_empty() {
        world.entity_mut(entity).insert(ItemRepair { units });
    }
    errors
}

/// [`item_state`] for an item created at runtime (prefab defaults).
pub(crate) fn runtime_item_state(
    world: &mut World,
    entity: Entity,
    prefab_index: usize,
    prefab: &ItemPrefab,
    item: &crate::entities::Item,
) {
    let Some(def) = world
        .get_resource::<RepairLibrary>()
        .and_then(|l| l.durability.get(prefab_index).copied())
    else {
        return;
    };
    item_state(world, entity, def, prefab, item);
}

/// Registers the repair systems: interface stand-in requests before the
/// item stage and the junction box zaps after it. The `Repairable` updates
/// run in the item loop ([`update`]).
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems((
        requests_from_selection.in_set(TickSet::Power),
        collect_zaps.in_set(TickSet::SpawnQueue),
    ));
}

/// With [`RepairConfig::start_on_select`], every `RepairStarted`
/// interaction event of this tick queues a Repair request (the press of
/// the interface's Repair button, consumed at the item's next update).
fn requests_from_selection(world: &mut World) {
    if !world
        .get_resource::<RepairConfig>()
        .is_some_and(|c| c.start_on_select)
    {
        return;
    }
    let tick = world.resource::<TickCount>().0;
    let starts: Vec<(Entity, Entity, usize)> = world
        .get_resource::<InteractionEvents>()
        .filter(|e| e.tick == tick)
        .map(|e| {
            e.events
                .iter()
                .filter_map(|ev| match ev {
                    InteractionEvent::RepairStarted {
                        character,
                        item,
                        component,
                    } => Some((*character, *item, *component)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    for (character, item, k) in starts {
        // The Repair button is enabled only while the item is not full
        // (`repair.md` §9): selecting an intact item (e.g. to rewire it
        // with the same screwdriver) starts nothing.
        let full = world
            .get::<ItemCondition>(item)
            .is_none_or(|c| c.value >= c.max);
        if full {
            continue;
        }
        if let Some(mut r) = world.get_mut::<ItemRepair>(item)
            && let Some(u) = r.unit_mut(k)
            && (u.fixer.is_none() || u.fixer == Some(character))
        {
            u.request = Some((character, RepairAction::Repair));
        }
    }
}

/// Moves the junction box zaps of this tick's item stage into the events.
fn collect_zaps(world: &mut World) {
    let zaps = match world.get_resource_mut::<PowerNet>() {
        Some(mut net) if !net.zaps.is_empty() => std::mem::take(&mut net.zaps),
        _ => return,
    };
    for item in zaps {
        push_event(world, RepairEvent::Zap { item });
    }
}

/// The `Repairable` update of component `k` of item `e` (§3), called by
/// the item loop at the component's place in component order, broken or
/// not. `power` is the item's index in the power net.
pub(crate) fn update(world: &mut World, e: Entity, k: usize, power: Option<usize>) {
    let dt = STEP;
    if world.get::<ItemRepair>(e).and_then(|r| r.unit(k)).is_none() {
        return;
    }
    // Step 1: a single-player interface request.
    let request = world
        .get_mut::<ItemRepair>(e)
        .and_then(|mut r| r.unit_mut(k)?.request.take());
    if let Some((character, action)) = request {
        fix::start(world, e, k, character, action);
    }
    // Step 2.
    fix::clear_tinkering(world, e, k);
    // Step 3.
    condition_out(world, e, k, power);
    // Step 4.
    wear::update_stress(world, e, k, dt);
    // Step 5.
    let elapsed = {
        let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
            return;
        };
        let Some(u) = r.unit_mut(k) else { return };
        if u.forced_timer > 0.0 {
            u.forced_timer -= dt;
            u.forced_timer <= 0.0
        } else {
            false
        }
    };
    if elapsed && let Some(id) = world.get::<GameId>(e).map(|g| g.0) {
        push_event(world, RepairEvent::TimerElapsed { item: id });
    }
    let fixer = world
        .get::<ItemRepair>(e)
        .and_then(|r| r.unit(k))
        .and_then(|u| u.fixer);
    match fixer {
        // Step 6.
        None => {
            let due = {
                let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
                    return;
                };
                let Some(u) = r.unit_mut(k) else { return };
                u.tick_counter += 1;
                if u.tick_counter >= wear::STEP_INTERVAL {
                    u.tick_counter = 0;
                    true
                } else {
                    false
                }
            };
            if due {
                wear::deterioration_step(world, e, k, dt * wear::STEP_INTERVAL as f32);
            }
        }
        // Step 7.
        Some(character) => fix::fixer_update(world, e, k, character, dt),
    }
}

/// `condition_out` (§3 step 3): truncate(c ÷ (M ÷ m) × 100) as text,
/// every update, broken or not.
fn condition_out(world: &mut World, e: Entity, k: usize, power: Option<usize>) {
    let Some(item) = power else {
        return;
    };
    let has_output = world
        .resource::<PowerNet>()
        .item_connection_named(item, "condition_out")
        .is_some();
    if !has_output {
        return;
    }
    let Some(percent) = percent_of_default_max(world, e) else {
        return;
    };
    // A float-to-integer conversion that saturates (NaN → 0).
    let value = percent as i32;
    let text = {
        let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
            return;
        };
        let Some(u) = r.unit_mut(k) else { return };
        match &u.out_cache {
            Some((v, text)) if *v == value => text.clone(),
            _ => {
                let text = value.to_string();
                u.out_cache = Some((value, text.clone()));
                text
            }
        }
    };
    signals::send_named(world, item, "condition_out", Signal::new(text));
}

/// c ÷ (M ÷ m) × 100 (§1.1): every repair threshold test uses it.
pub(crate) fn percent_of_default_max(world: &World, e: Entity) -> Option<f32> {
    let c = world.get::<ItemCondition>(e)?;
    let m = world
        .get::<Durability>(e)
        .map_or(1.0, |d| d.repair_multiplier);
    let base = c.max / m;
    Some(c.value / base * 100.0)
}

/// Read-only repair state of every item with a `Repairable`, in item list
/// order.
pub fn snapshot(world: &World) -> Vec<RepairSnapshot> {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return Vec::new();
    };
    crate::sim::having::having::<ItemRepair>(world, &order.items)
        .filter_map(|e| {
            let r = world.get::<ItemRepair>(e)?;
            let first = r.units.first()?;
            let c = world.get::<ItemCondition>(e)?;
            let percent = percent_of_default_max(world, e).unwrap_or(0.0);
            let looks = if super::psychosis::looks_broken(world, e) {
                0.0
            } else {
                percent
            };
            let worker = r.units.iter().find(|u| u.fixer.is_some());
            let fixer = worker
                .and_then(|u| u.fixer)
                .and_then(|f| world.get::<GameId>(f).map(|g| g.0));
            Some(RepairSnapshot {
                id: world.get::<GameId>(e)?.0,
                prefab: world.get::<super::ItemRef>(e)?.prefab,
                condition: c.value,
                max_condition: c.max,
                percent,
                looks,
                broken: c.value <= 0.0,
                needs_repair: first.def.below_threshold(percent),
                icon: first.def.below_icon_threshold(percent),
                fixer,
                action: worker.map_or(RepairAction::None, |u| u.action),
                deteriorating: worker.is_none() && wear::is_wearing(world, e, first),
                delay: first.deterioration_timer,
                stress: first.stress_multiplier,
                forced: first.forced_timer,
            })
        })
        .collect()
}

/// A broken item on a character's HUD (`character-hud.md` §11.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrokenItemMarker {
    /// The item.
    pub id: EntityId,
    /// World position (simulation frame).
    pub position: [f32; 2],
    /// Condition.
    pub condition: f32,
    /// Max condition.
    pub max_condition: f32,
}

/// Why a repair request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RepairError {
    /// No such character (or it is dead or removed).
    #[error("unknown or dead character")]
    Character,
    /// No such item, or it has no `Repairable`.
    #[error("the item has no Repairable component")]
    NotRepairable,
    /// Someone else is working on the item.
    #[error("another character is working on the item")]
    Busy,
    /// The action needs something the character lacks (`None`, tinkering
    /// without the ability).
    #[error("the action is not available")]
    Unavailable,
    /// The success roll failed (OnFailure effects ran).
    #[error("the repair attempt failed")]
    Failed,
}

/// Progress of a repair as the interface shows it (§8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairProgress {
    /// Bar fill: c ÷ (M ÷ m) (above 1 after a boosted repair).
    pub fill: f32,
    /// The fixer.
    pub fixer: Option<EntityId>,
    /// Its action.
    pub action: RepairAction,
    /// Below the repair threshold.
    pub needs_repair: bool,
    /// Full condition.
    pub full: bool,
}

/// One required skill line of the repair interface (§8).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairSkillView {
    /// Skill identifier (text id `SkillName.<id>`).
    pub identifier: String,
    /// Required level shown: round(level × `SkillRequirementMultiplier`).
    pub required: i32,
    /// The unrounded level × multiplier (the line is red below it).
    pub required_exact: f32,
    /// The viewing character's level (the line is red when below).
    pub level: f32,
}

/// What the repair interface of one `Repairable` component shows to a
/// character (§7.1, §8).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairInterfaceView {
    /// The component's index among the item's components.
    pub component: usize,
    /// The should-draw rule of §7.1 passes.
    pub shown: bool,
    /// `header` text id.
    pub header: Option<String>,
    /// `Description` text.
    pub description: String,
    /// Required skills.
    pub skills: Vec<RepairSkillView>,
    /// Condition `c`.
    pub condition: f32,
    /// Max condition `M`.
    pub max_condition: f32,
    /// Default max condition `M ÷ m`.
    pub default_max: f32,
    /// The fixer.
    pub fixer: Option<EntityId>,
    /// Its action.
    pub action: RepairAction,
    /// The viewing character is the fixer.
    pub viewer_is_fixer: bool,
    /// The viewing character is a traitor (Sabotage shown).
    pub traitor: bool,
    /// The item is tinkerable for the viewer (Tinker shown).
    pub tinkerable: bool,
    /// The viewer can tinker now (Tinker enabled).
    pub can_tinker: bool,
    /// `MinSabotageCondition` (percent).
    pub min_sabotage_condition: f32,
    /// Below the repair threshold.
    pub needs_repair: bool,
}

impl RepairInterfaceView {
    /// Condition in percent of the default max.
    pub fn percent(&self) -> f32 {
        if self.default_max > 0.0 {
            self.condition / self.default_max * 100.0
        } else {
            0.0
        }
    }

    /// Full condition (`c ≥ M`).
    pub fn full(&self) -> bool {
        self.condition >= self.max_condition
    }
}

impl super::Simulation {
    fn repair_entities(
        &self,
        character: EntityId,
        item: EntityId,
    ) -> Result<(Entity, Entity, usize), RepairError> {
        self.repair_entities_at(character, item, None)
    }

    fn repair_entities_at(
        &self,
        character: EntityId,
        item: EntityId,
        component: Option<usize>,
    ) -> Result<(Entity, Entity, usize), RepairError> {
        let index = self.world().resource::<EntityIndex>();
        let c = index
            .get(character)
            .filter(|&c| {
                self.world()
                    .get::<super::Character>(c)
                    .is_some_and(|ch| ch.alive && !ch.removed)
            })
            .ok_or(RepairError::Character)?;
        let i = index.get(item).ok_or(RepairError::NotRepairable)?;
        let k = self
            .world()
            .get::<ItemRepair>(i)
            .and_then(|r| match component {
                Some(k) => r.unit(k),
                None => r.units.first(),
            })
            .map(|u| u.def.component)
            .ok_or(RepairError::NotRepairable)?;
        Ok((c, i, k))
    }

    /// The repair interfaces of an item for a character (§7.1, §8), one per
    /// `Repairable` component in component order; empty for unknown
    /// characters or items without a `Repairable`.
    pub fn repair_interfaces(
        &self,
        character: EntityId,
        item: EntityId,
    ) -> Vec<RepairInterfaceView> {
        let world = self.world();
        let index = world.resource::<EntityIndex>();
        let (Some(c), Some(i)) = (index.get(character), index.get(item)) else {
            return Vec::new();
        };
        let (Some(r), Some(cond)) = (world.get::<ItemRepair>(i), world.get::<ItemCondition>(i))
        else {
            return Vec::new();
        };
        let m = world
            .get::<Durability>(i)
            .map_or(1.0, |d| d.repair_multiplier);
        let default_max = cond.max / m;
        let percent = if default_max > 0.0 {
            cond.value / default_max * 100.0
        } else {
            0.0
        };
        let hidden = world
            .get::<super::interaction::ItemInteract>(i)
            .is_some_and(|ii| ii.hidden);
        let selected = world
            .get::<super::interaction::Interactor>(c)
            .is_some_and(|st| st.selected == Some(i));
        let traitor = world.get::<RepairStats>(c).is_some_and(|s| s.traitor);
        let tinkerable = fix::tinkerable(world, i, c);
        let can_tinker = fix::can_tinker(world, i, c);
        r.units
            .iter()
            .map(|u| {
                let k = u.def.component;
                let has_items = super::interaction::reach::has_required_items(world, c, i, k).0;
                let viewer_is_fixer = u.fixer == Some(c);
                let needs_repair = u.def.below_threshold(percent);
                let shown = !hidden
                    && has_items
                    && selected
                    && ((traitor && percent > u.def.min_sabotage_condition)
                        || needs_repair
                        || (viewer_is_fixer && cond.value < cond.max)
                        || tinkerable);
                RepairInterfaceView {
                    component: k,
                    shown,
                    header: u.def.header.clone(),
                    description: u.def.description.clone(),
                    skills: u
                        .def
                        .skills
                        .iter()
                        .map(|s| RepairSkillView {
                            identifier: s.identifier.clone(),
                            required: (s.level * u.def.skill_requirement_multiplier).round() as i32,
                            required_exact: s.level * u.def.skill_requirement_multiplier,
                            level: crate::sim::info::skill_level(world, c, &s.identifier),
                        })
                        .collect(),
                    condition: cond.value,
                    max_condition: cond.max,
                    default_max,
                    fixer: u.fixer.and_then(|f| world.get::<GameId>(f).map(|g| g.0)),
                    action: u.action,
                    viewer_is_fixer,
                    traitor,
                    tinkerable,
                    can_tinker,
                    min_sabotage_condition: u.def.min_sabotage_condition,
                    needs_repair,
                }
            })
            .collect()
    }

    /// The interface's action buttons for component `component` (§7.2,
    /// §8, single player): like [`Self::request_repair`] on that
    /// `Repairable`.
    pub fn request_component_repair(
        &mut self,
        character: EntityId,
        item: EntityId,
        component: usize,
        action: RepairAction,
    ) -> Result<(), RepairError> {
        let (c, i, k) = self.repair_entities_at(character, item, Some(component))?;
        self.queue_request(c, i, k, action)
    }

    /// A client only tells the server how the press went.
    fn boost(&mut self, item: EntityId, i: Entity, k: usize, success: bool) {
        if actions::asks(self.world()) {
            let asked = NetAction::RepairBoost {
                item,
                component: k,
                success,
            };
            actions::note(self.world_mut(), asked);
        } else {
            fix::boost(self.world_mut(), i, k, success);
        }
    }

    fn queue_request(
        &mut self,
        c: Entity,
        i: Entity,
        k: usize,
        action: RepairAction,
    ) -> Result<(), RepairError> {
        let action = fix::validated_action(self.world(), c, action)?;
        if actions::asks(self.world()) {
            let item = self.world().get::<GameId>(i).map(|g| g.0);
            let item = item.ok_or(RepairError::NotRepairable)?;
            let asked = NetAction::Repair {
                item,
                component: k,
                action,
            };
            actions::note(self.world_mut(), asked);
            return Ok(());
        }
        let mut r = self
            .world_mut()
            .get_mut::<ItemRepair>(i)
            .ok_or(RepairError::NotRepairable)?;
        let u = r.unit_mut(k).ok_or(RepairError::NotRepairable)?;
        if u.fixer.is_some_and(|f| f != c) {
            return Err(RepairError::Busy);
        }
        u.request = Some((c, action));
        Ok(())
    }

    /// A quick-time press on component `component` (§7.6); see
    /// [`Self::repair_boost`].
    pub fn component_repair_boost(
        &mut self,
        character: EntityId,
        item: EntityId,
        component: usize,
        success: bool,
    ) -> Result<(), RepairError> {
        let (c, i, k) = self.repair_entities_at(character, item, Some(component))?;
        let unit = self.world().get::<ItemRepair>(i).and_then(|r| r.unit(k));
        if unit.is_none_or(|u| u.fixer != Some(c) || u.action != RepairAction::Repair) {
            return Err(RepairError::Unavailable);
        }
        self.boost(item, i, k, success);
        Ok(())
    }

    /// The broken-item list of a character's HUD (`character-hud.md`
    /// §11.4), rebuilt by the client once a second: items with a
    /// `Repairable` below its repair icon threshold (§2.4) with a clear
    /// visibility ray from the character (`interaction.md` §3.5), cast
    /// here, once per rebuild. Every loaded submarine counts as the
    /// character's team's (no wrecks or teams yet); render culling is the
    /// client's. The per-frame interactable test is
    /// [`Self::item_interactable_by`].
    pub fn broken_item_markers(&self, character: EntityId) -> Vec<BrokenItemMarker> {
        use super::interaction::reach;
        let world = self.world();
        let Some(c) = world.resource::<EntityIndex>().get(character) else {
            return Vec::new();
        };
        let spaces = reach::Spaces::capture(world);
        let Some(who) = reach::who(world, c, &spaces) else {
            return Vec::new();
        };
        let Some(order) = world.get_resource::<EntityOrder>() else {
            return Vec::new();
        };
        crate::sim::having::having::<ItemRepair>(world, &order.items)
            .filter_map(|e| {
                let r = world.get::<ItemRepair>(e)?;
                let percent = percent_of_default_max(world, e)?;
                if !r.units.iter().any(|u| u.def.below_icon_threshold(percent)) {
                    return None;
                }
                let position = reach::item_geo(world, e, &spaces)?.position;
                if reach::visibility_ray(world, &who, position, &spaces).is_some() {
                    return None;
                }
                let cond = world.get::<ItemCondition>(e)?;
                Some(BrokenItemMarker {
                    id: world.get::<GameId>(e)?.0,
                    position,
                    condition: cond.value,
                    max_condition: cond.max,
                })
            })
            .collect()
    }

    /// Is the item interactable by the character (`interaction.md` §3.2:
    /// the hidden, player-team and non-interactable flags only, no
    /// distance)? Unknown ids → false.
    pub fn item_interactable_by(&self, character: EntityId, item: EntityId) -> bool {
        use super::interaction::reach;
        let world = self.world();
        let index = world.resource::<EntityIndex>();
        let (Some(c), Some(i)) = (index.get(character), index.get(item)) else {
            return false;
        };
        let spaces = reach::Spaces::capture(world);
        reach::who(world, c, &spaces).is_some_and(|who| reach::interactable(world, &who, i))
    }

    /// The repair state of every item with a `Repairable` (viewer: repair
    /// sounds, damage particles, HUD icons), like [`super::SimSnapshot`]'s
    /// `repairs`.
    pub fn repair_snapshots(&self) -> Vec<RepairSnapshot> {
        snapshot(self.world())
    }

    /// The interface's action buttons (§7.2, single player): queues
    /// `action` by `character` on the item's first `Repairable`; it starts
    /// (with the success roll) at the item's next update and continues
    /// every tick while the character keeps the item selected, holds the
    /// required tools and can reach it. A non-traitor's sabotage becomes a
    /// repair.
    pub fn request_repair(
        &mut self,
        character: EntityId,
        item: EntityId,
        action: RepairAction,
    ) -> Result<(), RepairError> {
        let (c, i, k) = self.repair_entities(character, item)?;
        self.queue_request(c, i, k, action)
    }

    /// Starts an action at once (AI and network requests, §7.2, §10, §12):
    /// runs the success roll now. The character must have the item
    /// selected for the action to continue.
    pub fn start_repair(
        &mut self,
        character: EntityId,
        item: EntityId,
        action: RepairAction,
    ) -> Result<(), RepairError> {
        let (c, i, k) = self.repair_entities(character, item)?;
        let action = fix::validated_action(self.world(), c, action)?;
        let busy = self
            .world()
            .get::<ItemRepair>(i)
            .and_then(|r| r.unit(k))
            .and_then(|u| u.fixer)
            .is_some_and(|f| f != c);
        if busy {
            return Err(RepairError::Busy);
        }
        if fix::start(self.world_mut(), i, k, c, action) {
            Ok(())
        } else {
            Err(RepairError::Failed)
        }
    }

    /// Stops the character's action on the item (§7.7); returns false when
    /// it was not the fixer.
    pub fn stop_repair(&mut self, character: EntityId, item: EntityId) -> bool {
        let Ok((c, i, k)) = self.repair_entities(character, item) else {
            return false;
        };
        fix::stop(self.world_mut(), i, k, c)
    }

    /// A quick-time press (§7.6) by the fixer while repairing: success adds
    /// 3 × d, failure may run the OnFailure effects on the fixer.
    pub fn repair_boost(
        &mut self,
        character: EntityId,
        item: EntityId,
        success: bool,
    ) -> Result<(), RepairError> {
        let (c, i, k) = self.repair_entities(character, item)?;
        let unit = self.world().get::<ItemRepair>(i).and_then(|r| r.unit(k));
        if unit.is_none_or(|u| u.fixer != Some(c) || u.action != RepairAction::Repair) {
            return Err(RepairError::Unavailable);
        }
        self.boost(item, i, k, success);
        Ok(())
    }

    /// The repair state of an item as the interface shows it.
    pub fn repair_progress(&self, item: EntityId) -> Option<RepairProgress> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        let r = self.world().get::<ItemRepair>(e)?;
        let first = r.units.first()?;
        let worker = r.units.iter().find(|u| u.fixer.is_some()).unwrap_or(first);
        let percent = percent_of_default_max(self.world(), e)?;
        Some(RepairProgress {
            fill: percent / 100.0,
            fixer: worker
                .fixer
                .and_then(|f| self.world().get::<GameId>(f).map(|g| g.0)),
            action: worker.action,
            needs_repair: first.def.below_threshold(percent),
            full: self.world().get::<ItemCondition>(e)?.is_full(),
        })
    }

    /// The `Repairable` state of an item (tests, debug readout).
    pub fn item_repair(&self, item: EntityId) -> Option<&ItemRepair> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        self.world().get::<ItemRepair>(e)
    }

    /// Changes the `Repairable` state of an item (debug tools and tests:
    /// delays, timers, last active time).
    pub fn item_repair_mut(
        &mut self,
        item: EntityId,
    ) -> Option<bevy_ecs::world::Mut<'_, ItemRepair>> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        self.world_mut().get_mut::<ItemRepair>(e)
    }

    /// Adds repair stats to those of a character's talents (tests).
    pub fn set_repair_stats(&mut self, character: EntityId, stats: RepairStats) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(character) else {
            return false;
        };
        if self.world().get::<super::Character>(e).is_none() {
            return false;
        }
        self.world_mut().entity_mut(e).insert(stats);
        true
    }

    /// The repair settings.
    pub fn repair_config(&self) -> RepairConfig {
        self.world()
            .get_resource::<RepairConfig>()
            .copied()
            .unwrap_or_default()
    }

    /// Changes the repair settings.
    pub fn set_repair_config(&mut self, config: RepairConfig) {
        self.world_mut().insert_resource(config);
    }

    /// The repair events not yet taken.
    pub fn take_repair_events(&mut self) -> Vec<RepairEvent> {
        self.world_mut()
            .get_resource_mut::<RepairEvents>()
            .map(|mut e| std::mem::take(&mut e.pending))
            .unwrap_or_default()
    }

    /// Damage to an item through the attack entry point (§1.4, §5.4–§5.5):
    /// filtered by the prefab's `damagedby*` flag for `source`, scaled by
    /// its damage multipliers; OnDamaged when the amount reaches its
    /// threshold. Returns the condition removed (0 when blocked).
    pub fn damage_item(&mut self, item: EntityId, source: DamageSource, amount: f32) -> f32 {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return 0.0;
        };
        damage::attack(self.world_mut(), e, source, amount)
    }

    /// EMP on an item (§5.1, `power.md` §11): an item whose first powered
    /// component is vulnerable and that has a `Repairable` loses
    /// `M × strength`, strength being the EMP strength × distance factor.
    pub fn emp_item(&mut self, item: EntityId, strength: f32) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        damage::emp(self.world_mut(), e, strength)
    }

    /// Marks an item "in use" for the next `seconds` of game time (§4.1
    /// last-active-time writers: `CauseDeterioration` 1 s, fabricating and
    /// deconstructing 10 s, a turret firing from a loader 1 s). Returns
    /// false for items without a `Repairable`.
    pub fn mark_item_in_use(&mut self, item: EntityId, seconds: f64) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        mark_in_use(self.world_mut(), e, seconds)
    }

    /// Restores an item (respawn shuttle reset, bought repairs, §7.12):
    /// condition := M, a new deterioration delay. Returns false for
    /// unknown items.
    pub fn restore_item(&mut self, item: EntityId) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        damage::restore(self.world_mut(), e);
        true
    }
}

/// [`Simulation::mark_item_in_use`] of an entity.
pub(crate) fn mark_in_use(world: &mut World, e: Entity, seconds: f64) -> bool {
    let now = wear::now(world);
    let Some(mut r) = world.get_mut::<ItemRepair>(e) else {
        return false;
    };
    for u in &mut r.units {
        u.last_active_time = now + seconds;
    }
    true
}

/// AI entry point (`ai-objectives.md` §4.2 "start repairing"): starts a
/// repair action of `character` on component `k` with the success roll.
pub(crate) fn ai_start_repair(world: &mut World, e: Entity, k: usize, character: Entity) -> bool {
    fix::start(world, e, k, character, RepairAction::Repair)
}

/// AI entry point: stops the character's action on component `k`.
pub(crate) fn ai_stop_repair(world: &mut World, e: Entity, k: usize, character: Entity) -> bool {
    fix::stop(world, e, k, character)
}
