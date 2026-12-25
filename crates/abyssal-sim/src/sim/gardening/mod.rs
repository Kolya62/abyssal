// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Gardening: seeds that grow in planters.
//! Rules: `docs/specs/growables.md`.
//!
//! A seed item carries a [`Plant`], a planter item a [`Planter`]. Both are
//! updated by the item loop at their component's place. A plant's vines grow
//! into view here as well, because a save holds how far they are.

pub(crate) mod light;
pub mod plant;
pub mod planter;
pub mod save;
pub mod vines;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::gardening::PlantValue;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

pub use plant::{Condition, Plant, Soil};
pub use planter::{Planter, SeedChoice, Supply, Work};
pub use vines::Vine;

use super::effects::props::{PropType, Value};
use super::effects::target::{item_hull, item_local_position};
use super::fire::{FireReach, Fires};
use super::inventory::{Inventories, Owner};
use super::net::{NetAction, PlanterWork, actions};
use super::water::HullState;
use super::weapons::{entity_of, gid};
use super::{ItemCondition, Simulation, Unsynced};
use crate::EntityId;

/// One tick (s).
pub(crate) const STEP: f32 = super::clock::STEP as f32;
/// Seconds between two looks for fires (§11).
const FIRE_INTERVAL: f32 = 10.0;

/// A bot waters or fertilizes a planter with a tool: the tool does not have
/// to hit it (`repair-tool.md` §6.6).
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct Tends {
    /// The planter.
    pub planter: Entity,
    /// The tool.
    pub tool: Entity,
}

/// How fast gardens live: changed by console commands only.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Garden {
    /// Seconds between growth ticks.
    pub tick_delay: f32,
    /// How many times faster than usual.
    pub speed: f32,
}

impl Default for Garden {
    fn default() -> Self {
        Self {
            tick_delay: 1.0,
            speed: 1.0,
        }
    }
}

/// Gives a loaded or created item its plant, its planter and its lamps.
pub(crate) fn item_loaded(
    world: &mut World,
    e: Entity,
    prefab: &ItemPrefab,
    record: &crate::entities::Item,
) {
    let saved = |k: usize| record.components.get(k).and_then(Option::as_ref);
    light::register(world, e, prefab, record);
    if let Some(def) = &prefab.growable {
        let mut plant = Plant::new(def.clone());
        if let Some(el) = saved(def.component) {
            save::load_plant(&mut plant, el);
        }
        if plant.flower_tiles.is_empty() {
            let mut rng = world.resource_mut::<Unsynced>();
            plant.flower_tiles = vines::flower_tiles(&plant.props, &mut rng.0);
        }
        world.entity_mut(e).insert(plant);
    }
    if let Some(def) = &prefab.planter {
        let slots = prefab
            .inventory
            .containers
            .first()
            .map_or(0, |c| c.main_capacity());
        let mut p = Planter::new(def.clone(), slots);
        p.powered = prefab
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("powered"));
        if let Some(el) = saved(def.component) {
            save::load_planter(&mut p, el);
        }
        world.entity_mut(e).insert(p);
    }
}

/// Reports what is wrong with the plants and planters of the content.
pub(crate) fn build(world: &mut World, prefabs: &abyssal_content::prefabs::MapPrefabs) {
    world.init_resource::<Garden>();
    for p in &prefabs.items {
        let plant = p.growable.iter().flat_map(|g| &g.warnings);
        for w in plant.chain(p.planter.iter().flat_map(|g| &g.warnings)) {
            tracing::warn!("{w}");
        }
        if let Some(def) = &p.planter {
            let slots = p
                .inventory
                .containers
                .first()
                .map_or(0, |c| c.main_capacity());
            if slots != def.slots.len() {
                tracing::error!(
                    "planter \"{}\": {} plant slots, but room for {slots} seeds",
                    p.identifier,
                    def.slots.len()
                );
            }
        }
    }
}

/// The planter a seed is planted in.
pub fn planter_of(world: &World, seed: Entity) -> Option<Entity> {
    let store = world.get_resource::<Inventories>()?;
    let inv = store.get(store.parent(gid(world, seed)?)?)?;
    let Owner::Item { item, .. } = inv.owner else {
        return None;
    };
    entity_of(world, item).filter(|&e| world.get::<Planter>(e).is_some())
}

/// Grows `steps` vines at once, whatever the soil; they are there in full.
pub(crate) fn grow_at_once(world: &mut World, seed: Entity, steps: usize) {
    let Some(planter) = planter_of(world, seed) else {
        return;
    };
    let slot = world.get::<Planter>(planter).and_then(|p| {
        let i = p.plants.iter().position(|s| *s == Some(seed))?;
        Some(p.slot(i))
    });
    let before = world.get::<Plant>(seed).map_or(0, |p| p.vines.len());
    let left = world.get::<Plant>(seed).map_or(0, |p| {
        let most = usize::try_from(p.props.maximum_vines).unwrap_or(0);
        if p.grown {
            0
        } else {
            most.saturating_sub(p.vines.len())
        }
    });
    // A step can fail to find a place: more steps than vines are missing.
    for _ in 0..steps {
        if world
            .get::<Plant>(seed)
            .is_none_or(|p| p.vines.len() >= before + left)
        {
            break;
        }
        planter::grow_steps(world, planter, seed, slot.unwrap_or_default(), 1);
    }
    if let Some(mut p) = world.get_mut::<Plant>(seed) {
        for v in p.vines.iter_mut().skip(before) {
            v.set_step(vines::GROWN);
        }
    }
}

/// Death, full growth, torn out (§6.4).
fn check_plant(world: &mut World, seed: Entity) {
    let held = gid(world, seed)
        .zip(world.get_resource::<Inventories>())
        .is_some_and(|(id, s)| {
            s.parent(id)
                .and_then(|p| s.get(p))
                .is_some_and(|i| i.owner_character().is_some())
        });
    world.resource_scope(|world, mut rng: bevy_ecs::world::Mut<Unsynced>| {
        if let Some(mut p) = world.get_mut::<Plant>(seed) {
            p.check(held, &mut rng.0);
        }
    });
}

/// The update of a planted seed (§6.5).
pub(crate) fn update_plant(world: &mut World, seed: Entity) {
    let Some(plant) = world.get::<Plant>(seed).filter(|p| p.active) else {
        return;
    };
    let whole = world
        .get::<ItemCondition>(seed)
        .is_none_or(|c| c.value > 0.0);
    if whole {
        let oxygen = if plant.health() > 0.0 {
            plant.props.oxygen_per_vine * plant.vines.len() as f32 * STEP
        } else {
            0.0
        };
        let burns = !plant.decayed && plant.props.fire_vulnerability > 0.0;
        let at = planter_of(world, seed).unwrap_or(seed);
        if (oxygen > 0.0 || burns)
            && let Some(hull) = item_hull(world, at)
        {
            if oxygen > 0.0
                && let Some(mut h) = world.get_mut::<HullState>(hull)
            {
                h.oxygen = (h.oxygen + oxygen).clamp(0.0, h.volume());
            }
            if burns {
                burn(world, seed, at, hull);
            }
        }
        let speed = world.resource::<Garden>().speed;
        if let Some(mut p) = world.get_mut::<Plant>(seed) {
            let p = &mut *p;
            let interval = p.props.growth_interval / speed;
            for v in &mut p.vines {
                v.update_look(STEP, p.decayed, interval, p.props.tile_size);
            }
        }
    }
    let done = world
        .get::<Plant>(seed)
        .is_some_and(|p| p.decayed || (p.health() > 0.0 && (p.grown || p.vine_fraction() < 1.0)));
    if !done {
        check_plant(world, seed);
    }
}

/// Fires scorch a plant every ten seconds (§11).
fn burn(world: &mut World, seed: Entity, at: Entity, hull: Entity) {
    let Some(mut p) = world.get_mut::<Plant>(seed) else {
        return;
    };
    if p.fire_cooldown > 0.0 {
        p.fire_cooldown -= STEP;
        return;
    }
    p.fire_cooldown = FIRE_INTERVAL;
    let Some(pos) = item_local_position(world, at) else {
        return;
    };
    let fires = world.get_resource::<Fires>().map_or(0, |f| {
        f.damage
            .iter()
            .filter(|d| {
                d.hull == hull
                    && d.reach == FireReach::Items
                    && (0..2).all(|i| (d.min[i]..=d.max[i]).contains(&pos[i]))
            })
            .count()
    });
    if let Some(mut p) = world.get_mut::<Plant>(seed) {
        let health = p.health() - p.props.fire_vulnerability * fires as f32;
        p.set_health(health);
    }
}

/// The update of a planter in the item loop.
pub(crate) fn update_planter(world: &mut World, planter: Entity, power: Option<usize>) {
    planter::update(world, planter, power);
}

/// A signal into a planter.
pub(crate) fn signal(world: &mut World, planter: Entity, name: &str, value: &str) {
    planter::signal(world, planter, name, value);
}

/// Reads a property of a plant or planter component (§13).
pub(crate) fn read(world: &World, e: Entity, k: usize, name: &str) -> Option<(PropType, Value)> {
    if let Some(p) = world.get::<Planter>(e).filter(|p| p.def.component == k) {
        let number = match name {
            "currentwater" => p.water(),
            "maxwater" => p.def.max_water,
            "wateringwhenflooded" => p.def.flooding,
            "fertilizer" => p.fertilizer(),
            "fertilizercapacity" => p.def.fertilizer_capacity,
            "salinity" => p.salinity(),
            "saltabsorptionrate" => p.def.salt_rate,
            "targetwaterlevel" => p.target_water(),
            "plantlightamount" => p.last_light(),
            _ => {
                let on = match name {
                    "waterabovetarget" => p.above_target(),
                    "haslivingplant" => planter::has_living_plant(world, e),
                    "showtargetwaterlevel" => p.def.show_target,
                    _ => return None,
                };
                return Some((PropType::Bool, Value::Bool(on)));
            }
        };
        return Some((PropType::Float, Value::Float(number)));
    }
    let p = world.get::<Plant>(e).filter(|p| p.def.component == k)?;
    Some(match p.property(name)? {
        PlantValue::Float(v) => (PropType::Float, Value::Float(v)),
        PlantValue::Int(v) => (PropType::Int, Value::Int(v)),
        PlantValue::Vec2(v) => (PropType::Vec2, Value::Vec2(v)),
        PlantValue::Color(v) => (PropType::Color, Value::Color(v)),
        PlantValue::Text(v) => (PropType::Text, Value::Text(v)),
        PlantValue::Vec4(_) => return None,
    })
}

/// Writes a property of a plant or planter component; `None`: not one.
pub(crate) fn write(
    world: &mut World,
    e: Entity,
    k: usize,
    name: &str,
    value: &Value,
) -> Option<Result<(), String>> {
    if let Some(mut p) = world.get_mut::<Planter>(e).filter(|p| p.def.component == k) {
        let number = value.as_f32().ok_or_else(|| "expected a number".to_owned());
        let set = match name {
            "currentwater" => Planter::set_water,
            "fertilizer" => Planter::set_fertilizer,
            "salinity" => Planter::set_salinity,
            "targetwaterlevel" => Planter::set_target_water,
            _ => return None,
        };
        return Some(number.map(|v| set(&mut p, v)));
    }
    let mut p = world.get_mut::<Plant>(e).filter(|p| p.def.component == k)?;
    p.property(name)?;
    let value = match value {
        Value::Float(v) => PlantValue::Float(*v),
        Value::Int(v) => PlantValue::Int(*v),
        Value::Vec2(v) => PlantValue::Vec2(*v),
        Value::Color(v) => PlantValue::Color(*v),
        Value::Text(v) => PlantValue::Text(v.clone()),
        _ => return Some(Err("no such value for a plant".to_owned())),
    };
    Some(if p.set_property(name, &value) {
        Ok(())
    } else {
        Err("a value of another type".to_owned())
    })
}

/// A plant as the client draws it.
#[derive(Debug, Clone, Copy)]
pub struct PlantedView<'a> {
    /// The planter.
    pub planter: EntityId,
    /// The seed item.
    pub seed: EntityId,
    /// Offset of its place from the planter's centre (px, Y up).
    pub offset: [f32; 2],
    /// The plant.
    pub plant: &'a Plant,
}

/// What a planter's panel shows besides the planter itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanterView {
    /// It has power.
    pub powered: bool,
    /// Somebody works on it.
    pub busy: bool,
    /// Taking the plant is theft.
    pub forbidden: bool,
    /// The first planted seed.
    pub seed: Option<EntityId>,
    /// The seed in the first slot.
    pub first: Option<EntityId>,
    /// The planter is in a hull.
    pub in_hull: bool,
}

impl Simulation {
    fn garden_entity(&self, id: EntityId) -> Option<Entity> {
        entity_of(self.world(), id)
    }

    /// The planter of an item.
    pub fn planter(&self, id: EntityId) -> Option<&Planter> {
        self.world().get::<Planter>(self.garden_entity(id)?)
    }

    /// The plant of a seed item.
    pub fn plant(&self, id: EntityId) -> Option<&Plant> {
        self.world().get::<Plant>(self.garden_entity(id)?)
    }

    /// The seeds in a planter by slot.
    pub fn planted_in(&self, id: EntityId) -> Vec<Option<EntityId>> {
        self.planter(id).map_or_else(Vec::new, |p| {
            p.plants
                .iter()
                .map(|s| s.and_then(|e| gid(self.world(), e)))
                .collect()
        })
    }

    /// Every plant that grows somewhere, by planter in item order.
    pub fn plants(&self) -> Vec<PlantedView<'_>> {
        let world = self.world();
        let mut out = Vec::new();
        for e in crate::sim::having::having::<Planter>(
            world,
            &world.resource::<super::EntityOrder>().items,
        ) {
            let (Some(p), Some(planter)) = (world.get::<Planter>(e), gid(world, e)) else {
                continue;
            };
            for (i, seed) in p.plants.iter().enumerate() {
                let Some(seed) = *seed else { continue };
                if let (Some(plant), Some(id)) = (world.get::<Plant>(seed), gid(world, seed)) {
                    out.push(PlantedView {
                        planter,
                        seed: id,
                        offset: p.slot(i).offset,
                        plant,
                    });
                }
            }
        }
        out
    }

    /// What a planter's panel shows besides the planter itself.
    pub fn planter_view(&mut self, id: EntityId) -> Option<PlanterView> {
        let e = self.garden_entity(id)?;
        let busy = planter::busy(self.world_mut(), e);
        let world = self.world();
        let p = world.get::<Planter>(e)?;
        let id_of = |s: Option<Entity>| s.and_then(|e| gid(world, e));
        Some(PlanterView {
            powered: planter::has_power(world, e),
            busy,
            forbidden: super::ai::theft::illegitimate(world, e),
            seed: id_of(p.plants.iter().flatten().next().copied()),
            first: id_of(p.plants.first().copied().flatten()),
            in_hull: item_hull(world, e).is_some(),
        })
    }

    /// The surroundings of a planter's plants (measures the light when that
    /// is due).
    pub fn planter_soil(&mut self, id: EntityId) -> Option<Soil> {
        let e = self.garden_entity(id)?;
        self.world().get::<Planter>(e)?;
        Some(planter::soil(self.world_mut(), e))
    }

    /// A character starts to uproot or plant, or to empty the planter.
    pub fn start_planter_work(
        &mut self,
        character: EntityId,
        planter: EntityId,
        work: Work,
    ) -> bool {
        let (Some(c), Some(p)) = (self.garden_entity(character), self.garden_entity(planter))
        else {
            return false;
        };
        let asked = match work {
            Work::PlantOrUproot => PlanterWork::Uproot,
            Work::Empty => PlanterWork::Empty,
        };
        if self.ask_planter(planter, p, asked) {
            return true;
        }
        planter::start_work(self.world_mut(), c, p, work)
    }

    /// On a client: asks the server for work at a planter, and returns true.
    fn ask_planter(&mut self, item: EntityId, e: Entity, work: PlanterWork) -> bool {
        let component = self.world().get::<Planter>(e).map(|p| p.def.component);
        let Some(component) = component.filter(|_| actions::asks(self.world())) else {
            return false;
        };
        let asked = NetAction::Planter {
            item,
            component,
            work,
        };
        actions::note(self.world_mut(), asked);
        true
    }

    /// What would come of planting this item in the planter.
    pub fn seed_choice(&self, planter: EntityId, seed: EntityId) -> SeedChoice {
        self.garden_entity(planter)
            .map_or(SeedChoice::Nothing, |p| {
                planter::choose_seed(self.world(), p, Some(seed), None)
            })
    }

    /// A character plants a dragged seed; `Err` holds the text key of the
    /// complaint.
    pub fn plant_seed(
        &mut self,
        character: EntityId,
        planter: EntityId,
        seed: EntityId,
    ) -> Result<bool, &'static str> {
        let (Some(c), Some(p)) = (self.garden_entity(character), self.garden_entity(planter))
        else {
            return Ok(false);
        };
        if self.ask_planter(planter, p, PlanterWork::Plant(seed)) {
            return Ok(true);
        }
        planter::plant_dragged(self.world_mut(), c, p, seed)
    }

    /// Sets a planter's wanted water level (%).
    pub fn set_planter_target(&mut self, planter: EntityId, percent: f32) {
        if let Some(e) = self.garden_entity(planter)
            && let Some(mut p) = self.world_mut().get_mut::<Planter>(e)
        {
            p.set_target_water(percent);
        }
    }

    /// The planter stands on the floor.
    pub fn planter_placed(&self, planter: EntityId) -> bool {
        self.garden_entity(planter)
            .is_some_and(|e| planter::placed(self.world(), e))
    }

    /// The text key of the planter action that runs.
    pub fn planter_work_text(&self, planter: EntityId) -> Option<&'static str> {
        self.planter(planter)
            .map(|p| p.work_text)
            .filter(|t| !t.is_empty())
    }

    /// How fast gardens live (console commands).
    pub fn garden_mut(&mut self) -> bevy_ecs::world::Mut<'_, Garden> {
        self.world_mut().resource_mut::<Garden>()
    }

    /// Changes a plant (console commands, tests).
    pub fn edit_plant(&mut self, seed: EntityId, f: impl FnOnce(&mut Plant)) -> bool {
        let Some(e) = self.garden_entity(seed) else {
            return false;
        };
        self.world_mut()
            .get_mut::<Plant>(e)
            .map(|mut p| f(&mut p))
            .is_some()
    }

    /// Changes a planter (console commands, tests).
    pub fn edit_planter(&mut self, planter: EntityId, f: impl FnOnce(&mut Planter)) -> bool {
        let Some(e) = self.garden_entity(planter) else {
            return false;
        };
        self.world_mut()
            .get_mut::<Planter>(e)
            .map(|mut p| f(&mut p))
            .is_some()
    }
}
