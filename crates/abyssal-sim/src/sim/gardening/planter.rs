// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Planters: water, fertilizer, salt and plant light, the growth tick,
//! signals, and planting, uprooting and emptying by hand.
//! Rules: `docs/specs/growables.md` §3–§5, §7.3 step 7, §8 step 8, §9–§12.

use std::sync::Arc;

use abyssal_content::prefabs::gardening::{PlantSlot, PlanterDef, SEAWATER};
use abyssal_content::prefabs::inventory::PickableKind;
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Component, Entity, World};

use super::plant::{Fruit, Plant, Soil};
use super::vines::{self, Growth};
use super::{Garden, STEP};
use crate::EntityId;
use crate::physics::category;
use crate::sim::characters::CharacterStatics;
use crate::sim::effects::target::{item_hull, item_world_position, sub_origin};
use crate::sim::effects::triggers::item_in_water;
use crate::sim::effects::{ApplyArgs, EffectRef, StateKey, Target, apply_effect_single};
use crate::sim::fabricators::FabricationLibrary;
use crate::sim::hud::{ProgressColors, ProgressKey, ProgressRequest, request_progress};
use crate::sim::interaction::{Interactor, ItemInteract, apply_effects, picking};
use crate::sim::inventory::{Inventories, PutOptions, with_world_inventories};
use crate::sim::power::PowerNet;
use crate::sim::repair_tool::pick::{self, PickFilter};
use crate::sim::signals::{self, Signal};
use crate::sim::weapons::spawn::{Place, remove_item, spawn_item};
use crate::sim::weapons::{entity_of, gid, to_space};
use crate::sim::{ItemRef, LocalRect, Physics, SubIndex, Unsynced};

// Matches original behaviour: growables.md §2.3, §5 step 9, §10.
const SALT_FLOOR: f32 = 0.05;
const BACKLOG: f32 = 50.0;
const LIGHT_INTERVAL: [f32; 2] = [1.5, 2.5];
const FULL_LIGHT: f32 = 100.0;

/// What a timed action does when it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Work {
    /// Plants the seed at hand, else pulls a plant out.
    #[default]
    PlantOrUproot,
    /// Pours everything out.
    Empty,
}

/// The planting choice for the items at hand (§4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedChoice {
    /// This seed fits.
    Fits(EntityId),
    /// There is room, but not for a plant this big.
    TooBig,
    /// Nothing to plant or no room.
    Nothing,
}

/// The state of a planter.
#[derive(Component, Debug, Clone)]
pub struct Planter {
    /// Prefab data.
    pub def: Arc<PlanterDef>,
    water: f32,
    fertilizer: f32,
    salinity: f32,
    target_water: f32,
    /// The plants by slot.
    pub plants: Vec<Option<Entity>>,
    growth_timer: f32,
    light: f32,
    light_timer: f32,
    light_hull: Option<Entity>,
    midpoint: [f32; 2],
    work: Work,
    /// The seed that is being planted by drag and drop.
    stash: Option<EntityId>,
    /// The last timed action ran to its end.
    pub last_work_done: bool,
    /// Text key over the bar of the running action.
    pub work_text: &'static str,
    /// Component index of the plain `Powered`.
    pub(super) powered: Option<usize>,
}

/// The salinity after a change: in bounds, and nothing left of a trace
/// (§2.3).
pub(super) fn settle_salt(old: f32, new: f32) -> f32 {
    let new = new.clamp(0.0, SEAWATER);
    if new < SALT_FLOOR && old >= SALT_FLOOR {
        0.0
    } else {
        new
    }
}

fn share(value: f32, of: f32) -> f32 {
    if of > 0.0 { value / of } else { 0.0 }
}

impl Planter {
    /// A planter as its prefab describes it.
    pub fn new(def: Arc<PlanterDef>, slots: usize) -> Self {
        let [water, fertilizer, salinity, target] = def.start;
        let mut p = Self {
            def,
            water: 0.0,
            fertilizer: 0.0,
            salinity: 0.0,
            target_water: 0.0,
            plants: vec![None; slots],
            growth_timer: 0.0,
            light: 0.0,
            light_timer: 0.0,
            light_hull: None,
            midpoint: [0.0; 2],
            work: Work::default(),
            stash: None,
            last_work_done: false,
            work_text: "",
            powered: None,
        };
        p.set_water(water);
        p.set_fertilizer(fertilizer);
        p.set_salinity(salinity);
        p.set_target_water(target);
        p
    }

    /// Water.
    pub fn water(&self) -> f32 {
        self.water
    }

    /// Sets the water within its bounds.
    pub fn set_water(&mut self, v: f32) {
        self.water = v.clamp(0.0, self.def.max_water.max(0.0));
    }

    /// Fertilizer.
    pub fn fertilizer(&self) -> f32 {
        self.fertilizer
    }

    /// Sets the fertilizer within its bounds.
    pub fn set_fertilizer(&mut self, v: f32) {
        self.fertilizer = v.clamp(0.0, self.def.fertilizer_capacity.max(0.0));
    }

    /// Salinity (%).
    pub fn salinity(&self) -> f32 {
        self.salinity
    }

    /// Sets the salinity.
    pub fn set_salinity(&mut self, v: f32) {
        self.salinity = settle_salt(self.salinity, v);
    }

    /// Wanted water (%).
    pub fn target_water(&self) -> f32 {
        self.target_water
    }

    /// Sets the wanted water (%).
    pub fn set_target_water(&mut self, v: f32) {
        self.target_water = v.clamp(0.0, 100.0);
    }

    /// Water above the wanted level.
    pub fn above_target(&self) -> bool {
        self.water > self.target_water / 100.0 * self.def.max_water
    }

    /// Water and fertilizer as shares of what fits.
    pub fn levels(&self) -> [f32; 2] {
        [
            share(self.water, self.def.max_water),
            share(self.fertilizer, self.def.fertilizer_capacity),
        ]
    }

    /// Anything to pour out.
    pub fn has_contents(&self) -> bool {
        self.water > 0.0 || self.fertilizer > 0.0 || self.salinity > 0.0
    }

    /// The place of slot `i`.
    pub fn slot(&self, i: usize) -> PlantSlot {
        self.def.slots.get(i).copied().unwrap_or_default()
    }

    /// What the last light measurement gave.
    pub fn last_light(&self) -> f32 {
        self.light
    }

    /// Fresh water thins the salt out (§9.1).
    fn pour(&mut self, amount: f32, in_water: bool) {
        let before = self.water;
        let salt = self.salinity * before;
        self.set_water(before + amount);
        if self.salinity > 0.0 && !in_water && self.water > before {
            self.set_salinity(salt / self.water);
        }
    }
}

/// The planter stands on the floor (§1).
pub fn placed(world: &World, planter: Entity) -> bool {
    world
        .get::<ItemInteract>(planter)
        .is_some_and(|i| i.attached)
}

/// The planter's lamp and panel have power (§3).
pub fn has_power(world: &World, planter: Entity) -> bool {
    let Some(k) = world.get::<Planter>(planter).and_then(|p| p.powered) else {
        return true;
    };
    let (Some(net), Some(id)) = (world.get_resource::<PowerNet>(), gid(world, planter)) else {
        return true;
    };
    net.device_of(id, k)
        .is_none_or(|d| net.voltage(d) >= d.min_voltage())
}

/// The planter's container.
fn container(world: &World, planter: Entity) -> Option<crate::sim::inventory::InvId> {
    world
        .get_resource::<Inventories>()?
        .own(gid(world, planter)?)
}

/// Some plant in the planter is alive.
pub fn has_living_plant(world: &World, planter: Entity) -> bool {
    living(world, planter).next().is_some()
}

fn living(world: &World, planter: Entity) -> impl Iterator<Item = &Plant> {
    world
        .get::<Planter>(planter)
        .into_iter()
        .flat_map(|p| p.plants.iter().flatten())
        .filter_map(|&s| world.get::<Plant>(s))
        .filter(|p| !p.decayed && p.health() > 0.0)
}

/// Whether anything is planted.
pub fn occupied(world: &World, planter: Entity) -> bool {
    world
        .get::<Planter>(planter)
        .is_some_and(|p| p.plants.iter().any(Option::is_some))
}

/// Sets what the planter offers to a character (§4.1).
fn update_flags(world: &mut World, planter: Entity, k: usize) {
    let on = placed(world, planter);
    let Some(ii) = world.get::<ItemInteract>(planter) else {
        return;
    };
    let msg = if on { "ItemMsgInspectPlant" } else { "" };
    let done = ii.components.get(k).is_none_or(|c| {
        c.can_be_selected == on && !c.can_be_picked && c.msg == msg && c.required.is_empty()
    });
    if done {
        return;
    }
    if let Some(mut ii) = world.get_mut::<ItemInteract>(planter)
        && let Some(c) = ii.components.get_mut(k)
    {
        // A loose planter's own check always fails: the holdable takes it.
        c.can_be_selected = on;
        c.can_be_picked = false;
        msg.clone_into(&mut c.msg);
        c.required.clear();
    }
}

/// Finds the plants in the container (§3).
pub(super) fn refresh_plants(world: &mut World, planter: Entity) {
    let seeds: Vec<Option<EntityId>> = container(world, planter)
        .and_then(|inv| world.resource::<Inventories>().get(inv))
        .map(|i| i.slots.iter().map(|s| s.first().copied()).collect())
        .unwrap_or_default();
    let slots: Vec<Option<Entity>> = seeds
        .into_iter()
        .map(|s| {
            s.and_then(|id| entity_of(world, id))
                .filter(|&e| world.get::<Plant>(e).is_some())
        })
        .collect();
    let Some(old) = world.get::<Planter>(planter).map(|p| p.plants.clone()) else {
        return;
    };
    for (i, was) in old.iter().enumerate() {
        let now = slots.get(i).copied().flatten();
        if *was == now {
            continue;
        }
        // A plant that is gone from its slot is dead.
        if now.is_none()
            && let Some(mut p) = was.and_then(|e| world.get_mut::<Plant>(e))
        {
            p.decayed = true;
            p.active = false;
        }
        let mut loaded = false;
        if let Some(e) = now
            && let Some(mut p) = world.get_mut::<Plant>(e)
        {
            p.active = true;
            loaded = !p.vines.is_empty();
        }
        if let Some(mut p) = world.get_mut::<Planter>(planter) {
            p.plants[i] = now;
        }
        if loaded {
            update_midpoint(world, planter);
        }
    }
}

/// The middle of everything that grows here (§3).
pub(crate) fn update_midpoint(world: &mut World, planter: Entity) {
    let Some(p) = world.get::<Planter>(planter) else {
        return;
    };
    let (mut sum, mut n) = ([0.0f32; 2], 0.0f32);
    for (i, seed) in p.plants.iter().enumerate() {
        let Some(plant) = seed.and_then(|e| world.get::<Plant>(e)) else {
            continue;
        };
        let o = p.slot(i).offset;
        let mut add = |v: [f32; 2]| {
            sum = [sum[0] + v[0] + o[0], sum[1] + v[1] + o[1]];
            n += 1.0;
        };
        if plant.vines.is_empty() {
            add([0.0; 2]);
        }
        plant.vines.iter().for_each(|v| add(v.position));
    }
    let mid = if n > 0.0 {
        [sum[0] / n, sum[1] / n]
    } else {
        [0.0; 2]
    };
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.midpoint = mid;
    }
}

/// Plant light at the planter (§10), measured again every two seconds.
pub fn plant_light(world: &mut World, planter: Entity) -> f32 {
    let hull = item_hull(world, planter);
    let Some(p) = world.get::<Planter>(planter) else {
        return 0.0;
    };
    if p.light_timer > 0.0 && p.light_hull == hull {
        return p.light;
    }
    let light = measure_light(world, planter, p.midpoint, hull);
    let [a, b] = LIGHT_INTERVAL;
    let timer = range_f32(&mut world.resource_mut::<Unsynced>().0, a, b);
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.light = light;
        p.light_timer = timer;
        p.light_hull = hull;
    }
    light
}

fn measure_light(world: &World, planter: Entity, middle: [f32; 2], hull: Option<Entity>) -> f32 {
    if hull.is_none() {
        return 0.0;
    }
    let at = item_world_position(world, planter);
    let at = [at[0] + middle[0], at[1] + middle[1]];
    let sub = world.get::<SubIndex>(planter).map(|s| s.0);
    let mut total = 0.0;
    for (light, reach) in super::light::shining(world, sub) {
        let d = (light.position[0] - at[0]).hypot(light.position[1] - at[1]);
        if d > reach {
            continue;
        }
        let (from, to) = (
            to_space(world, sub, at),
            to_space(world, sub, light.position),
        );
        if crate::sim::ai::rays::visibility(world, from, to, true).is_some() {
            continue;
        }
        total += light.amount * (1.0 - d / reach);
        if total >= FULL_LIGHT {
            return FULL_LIGHT;
        }
    }
    total.clamp(0.0, FULL_LIGHT)
}

/// The surroundings of the plants.
pub fn soil(world: &mut World, planter: Entity) -> Soil {
    let light = plant_light(world, planter);
    let Some(p) = world.get::<Planter>(planter) else {
        return Soil::default();
    };
    let [water, fertilizer] = p.levels();
    Soil {
        water,
        fertilizer,
        salinity: p.salinity,
        light,
    }
}

/// The planter's update (§5).
pub(super) fn update(world: &mut World, planter: Entity, power: Option<usize>) {
    let Some(k) = world.get_mut::<Planter>(planter).map(|mut p| {
        if p.light_timer > 0.0 {
            p.light_timer -= STEP;
        }
        p.def.component
    }) else {
        return;
    };
    update_flags(world, planter, k);
    refresh_plants(world, planter);
    if let Some(item) = power
        && has_power(world, planter)
    {
        send_signals(world, planter, item);
    }
    let on = placed(world, planter);
    let contained = world
        .get_resource::<Inventories>()
        .zip(gid(world, planter))
        .is_some_and(|(s, id)| s.parent(id).is_some());
    let garden = *world.resource::<Garden>();
    let slots = {
        let Some(mut p) = world.get_mut::<Planter>(planter) else {
            return;
        };
        if on && !contained {
            p.growth_timer += STEP;
        }
        p.plants.len()
    };
    let delay = garden.tick_delay / garden.speed;
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.growth_timer = p.growth_timer.min(BACKLOG * delay);
    }
    while world
        .get::<Planter>(planter)
        .is_some_and(|p| p.growth_timer > delay)
    {
        for i in 0..slots {
            grow(world, planter, i, delay, garden.speed);
        }
        if let Some(mut p) = world.get_mut::<Planter>(planter) {
            p.growth_timer -= delay;
        }
    }
    if on
        && item_in_water(world, planter)
        && let Some(mut p) = world.get_mut::<Planter>(planter)
    {
        let (water, salt) = (p.def.flooding * STEP, p.def.salt_rate * STEP);
        let (w, s) = (p.water + water, p.salinity + salt);
        p.set_water(w);
        p.set_salinity(s);
    }
}

/// The growth tick of the plant in slot `i` (§6.2).
fn grow(world: &mut World, planter: Entity, i: usize, t: f32, speed: f32) {
    let Some(seed) = world
        .get::<Planter>(planter)
        .and_then(|p| p.plants.get(i).copied().flatten())
    else {
        return;
    };
    if world.get::<Plant>(seed).is_none_or(|p| p.decayed) {
        return;
    }
    let mut soil = soil(world, planter);
    let slot = world.get::<Planter>(planter).map(|p| p.slot(i));
    let slot = slot.unwrap_or_default();
    let (optimal, alive) = {
        let Some(mut p) = world.get_mut::<Plant>(seed) else {
            return;
        };
        let optimal = p.live(&mut soil, t);
        (optimal, p.health() > 0.0)
    };
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.salinity = soil.salinity;
    }
    if alive {
        let can = world.get::<Plant>(seed).is_some_and(Plant::can_produce);
        if can {
            bear(world, planter, seed, slot, t, speed);
        }
        if optimal {
            add_vines(world, planter, seed, slot, t, speed);
        }
    }
    super::check_plant(world, seed);
    let Some(p) = world.get::<Planter>(planter) else {
        return;
    };
    let [water, fertilizer] = p.levels();
    let mut used = [0.0; 2];
    if let Some(mut plant) = world.get_mut::<Plant>(seed) {
        plant.update_overlay(&Soil {
            water,
            fertilizer,
            ..soil
        });
        let n = plant.vines.len() as f32;
        used = [
            plant.props.water_per_vine * n.max(1.0) * t,
            plant.props.fertilizer_per_vine * n * t,
        ];
    }
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        let (w, f) = (p.water - used[0], p.fertilizer - used[1]);
        p.set_water(w);
        p.set_fertilizer(f);
    }
}

/// Growth of the vines (§7.1, §7.2).
fn add_vines(
    world: &mut World,
    planter: Entity,
    seed: Entity,
    slot: PlantSlot,
    t: f32,
    speed: f32,
) {
    let Some(mut plant) = world.get_mut::<Plant>(seed) else {
        return;
    };
    if plant.grown {
        return;
    }
    plant.growth_time += t;
    if plant.growth_time <= plant.props.growth_interval / speed {
        return;
    }
    plant.growth_time = 0.0;
    grow_steps(world, planter, seed, slot, 1);
}

/// Grows `steps` steps whatever the conditions.
pub(super) fn grow_steps(
    world: &mut World,
    planter: Entity,
    seed: Entity,
    slot: PlantSlot,
    steps: usize,
) -> bool {
    let Some(mut plant) = world.get_mut::<Plant>(seed) else {
        return false;
    };
    let mut tiles = std::mem::take(&mut plant.vines);
    let (props, flowers) = (plant.props.clone(), plant.flower_tiles.clone());
    let variants = plant.def.foliage_variants();
    let grew = world.resource_scope(|world, mut rng: bevy_ecs::world::Mut<Unsynced>| {
        let world: &World = world;
        let height = world.get::<LocalRect>(planter).map_or(0, |r| r.0.h);
        let inset = (height / 2) as f32 - slot.offset[1];
        let meets = |p: [f32; 2]| collides(world, planter, slot, p, props.tile_size);
        let growth = Growth {
            props: &props,
            variants,
            flower_tiles: &flowers,
            // Tiles too small to leave the pot do not care about it.
            collides: (props.tile_size as f32 / 2.0 >= inset).then_some(&meets),
        };
        let mut grew = false;
        for _ in 0..steps {
            grew |= vines::grow(&mut tiles, &growth, &mut rng.0);
        }
        grew
    });
    if let Some(mut plant) = world.get_mut::<Plant>(seed) {
        plant.vines = tiles;
        if grew {
            plant.update_max_health();
        }
    }
    if grew {
        update_midpoint(world, planter);
    }
    grew
}

/// A new tile meets the planter or something solid (§7.3 step 7).
fn collides(world: &World, planter: Entity, slot: PlantSlot, p: [f32; 2], size: i32) -> bool {
    let Some(rect) = world.get::<LocalRect>(planter).map(|r| r.0) else {
        return false;
    };
    let origin = world
        .get::<SubIndex>(planter)
        .map_or([0.0; 2], |s| sub_origin(world, s.0));
    let centre = item_world_position(world, planter);
    // Whole pixels, Y up, from the lower left corner.
    let low = |i: usize| centre[i] as i32 + slot.offset[i] as i32 + p[i] as i32 - size / 2;
    let (x, y) = (low(0), low(1));
    let pot = [
        origin[0] as i32 + rect.x,
        origin[1] as i32 + rect.y - rect.h,
    ];
    if x < pot[0] + rect.w && pot[0] < x + size && y < pot[1] + rect.h && pot[1] < y + size {
        return true;
    }
    let corner = |dx: i32, dy: i32| to_space(world, None, [(x + dx) as f32, (y + dy) as f32]);
    let corners = [
        corner(0, 0),
        corner(size, 0),
        corner(size, size),
        corner(0, size),
    ];
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let statics = world.get_resource::<CharacterStatics>();
    let solid = |solver: &abyssal_physics::World, f: abyssal_physics::FixtureHandle| {
        solver.fixture(f).is_some_and(|f| {
            let hull = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&EntityId(u)))
            });
            !hull && f.filter().mask & category::ITEM != 0
        })
    };
    let filter = PickFilter {
        mask: Some(category::WALL | category::CHARACTER | category::ITEM | category::LEVEL),
        ignore_sensors: true,
        ignored: &[],
        custom: &solid,
        allow_inside: false,
    };
    (0..4).any(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        pick::closest(physics.0.solver(), a, b, &filter).0.is_some()
    })
}

/// Products and seeds (§8).
fn bear(world: &mut World, planter: Entity, seed: Entity, slot: PlantSlot, t: f32, speed: f32) {
    let roll = world.resource_scope(|world, mut rng: bevy_ecs::world::Mut<Unsynced>| {
        world.get_mut::<Plant>(seed)?.bear(t, speed, &mut rng.0)
    });
    let Some((fruit, vine)) = roll else {
        return;
    };
    let Some(plant) = world.get::<Plant>(seed) else {
        return;
    };
    let at = plant.vines[vine].position;
    let product = match fruit {
        Fruit::Product(i) => plant.def.products.get(i).cloned(),
        Fruit::Seed => None,
    };
    let prefab = match &product {
        Some(p) => world
            .get_resource::<FabricationLibrary>()
            .and_then(|l| l.prefab(&p.identifier)),
        None => world.get::<ItemRef>(seed).map(|r| r.prefab),
    };
    let Some(prefab) = prefab else {
        tracing::warn!("a plant bears an unknown item: {product:?}");
        return;
    };
    if let Some(p) = product.as_ref().filter(|p| p.fertilizer > 0.0)
        && let Some(mut planter) = world.get_mut::<Planter>(planter)
    {
        let left = planter.fertilizer - p.fertilizer;
        planter.set_fertilizer(left);
    }
    let c = item_world_position(world, planter);
    let place = Place::World {
        position: [c[0] + slot.offset[0] + at[0], c[1] + slot.offset[1] + at[1]],
        sub: world.get::<SubIndex>(planter).map(|s| s.0),
    };
    let Some(new) = spawn_item(world, prefab, place) else {
        return;
    };
    crate::sim::ai::theft::same_owner(world, seed, new);
    let args = ApplyArgs::new(1.0);
    for (i, def) in product.iter().flat_map(|p| p.effects.iter()).enumerate() {
        let eff = EffectRef {
            def: Arc::clone(def),
            // Behind the item's own effects.
            key: StateKey::Item(seed, u32::MAX - i as u32),
        };
        apply_effect_single(
            world,
            &eff,
            ActionType::OnProduceSpawned,
            1.0,
            Some(new),
            Target::Item(new),
            None,
        );
    }
    crate::sim::effects::apply_item_effects(world, new, ActionType::OnProduceSpawned, &args);
}

/// §12.
fn send_signals(world: &mut World, planter: Entity, item: usize) {
    let light = plant_light(world, planter);
    let Some(p) = world.get::<Planter>(planter) else {
        return;
    };
    let whole = |v: f32| (f64::from(v).round_ties_even() as i64).to_string();
    let [water, fertilizer] = p.levels();
    let salt = f64::from(p.salinity * 100.0).round_ties_even() / 100.0;
    let health = p
        .plants
        .iter()
        .flatten()
        .filter_map(|&s| world.get::<Plant>(s))
        .map(Plant::vitality)
        .fold(1.0f32, f32::min);
    let texts = [
        ("water_%", whole(water * 100.0)),
        ("fertilizer_%", whole(fertilizer * 100.0)),
        ("salinity", format!("{salt:.2}")),
        ("light", whole(light)),
        ("health_%", whole(health * 100.0)),
    ];
    for (name, text) in texts {
        signals::send_named(world, item, name, Signal::new(text));
    }
}

/// The input `set_target_water` (§12).
pub(super) fn signal(world: &mut World, planter: Entity, name: &str, value: &str) {
    if name == "set_target_water"
        && let Some(v) =
            abyssal_xml::format::parse_float_any(value.trim()).filter(|v| v.is_finite())
        && let Some(mut p) = world.get_mut::<Planter>(planter)
    {
        p.set_target_water(v);
    }
}

// ---------------------------------------------------------------------------
// Work by hand (§4).

/// What could be planted: the given item, else the stash, else what the
/// character holds (§4.2).
pub fn choose_seed(
    world: &World,
    planter: Entity,
    given: Option<EntityId>,
    character: Option<Entity>,
) -> SeedChoice {
    let (Some(p), Some(inv), Some(store)) = (
        world.get::<Planter>(planter),
        container(world, planter),
        world.get_resource::<Inventories>(),
    ) else {
        return SeedChoice::Nothing;
    };
    let Some(facts) = crate::sim::inventory::EcsFacts::new(world) else {
        return SeedChoice::Nothing;
    };
    use crate::sim::inventory::Facts;
    let items = match given.or(p.stash) {
        Some(one) => vec![one],
        None => character
            .and_then(|c| gid(world, c))
            .map(|c| store.held_items(c))
            .unwrap_or_default(),
    };
    for id in items {
        let Some(seed) = entity_of(world, id).and_then(|e| world.get::<Plant>(e)) else {
            continue;
        };
        let suits = facts
            .def(id)
            .is_some_and(|d| p.def.suits(d, facts.tags(id)));
        if !suits || store.container_find_slot(&facts, id, inv).is_none() {
            continue;
        }
        let mut free = p.plants.iter().enumerate().filter(|(_, s)| s.is_none());
        let fits = |i: usize| {
            p.def
                .slots
                .get(i)
                .is_some_and(|s| s.size >= seed.props.minimum_planter_size)
        };
        if free.clone().any(|(i, _)| fits(i)) {
            return SeedChoice::Fits(id);
        }
        if free.next().is_some() {
            return SeedChoice::TooBig;
        }
    }
    SeedChoice::Nothing
}

/// Starts a timed action of a character (§4.3). Returns whether it runs or
/// is done at once.
pub fn start_work(world: &mut World, character: Entity, planter: Entity, work: Work) -> bool {
    let text = match work {
        Work::Empty => "progressbar.emptying",
        Work::PlantOrUproot => match choose_seed(world, planter, None, Some(character)) {
            SeedChoice::Fits(_) => "progressbar.planting",
            _ => "progressbar.uprooting",
        },
    };
    begin(world, character, planter, work, None, text)
}

fn begin(
    world: &mut World,
    character: Entity,
    planter: Entity,
    work: Work,
    stash: Option<EntityId>,
    text: &'static str,
) -> bool {
    if !placed(world, planter) || busy(world, planter) {
        return false;
    }
    let Some(k) = world.get_mut::<Planter>(planter).map(|mut p| {
        p.last_work_done = false;
        p.work = work;
        p.stash = stash;
        p.work_text = text;
        p.def.component
    }) else {
        return false;
    };
    let done = picking::pick(world, character, planter, k, PickableKind::Planter);
    done || world
        .get::<Interactor>(character)
        .and_then(|i| i.picking)
        .is_some_and(|p| p.item == planter)
}

/// Somebody is working on the planter.
pub fn busy(world: &mut World, planter: Entity) -> bool {
    let mut q = world.query::<&Interactor>();
    q.iter(world)
        .any(|s| s.picking.is_some_and(|p| p.item == planter))
}

/// Plants a seed that was dragged here (§4.3). `Err` holds the text key to
/// show.
pub fn plant_dragged(
    world: &mut World,
    character: Entity,
    planter: Entity,
    seed: EntityId,
) -> Result<bool, &'static str> {
    if !placed(world, planter) || busy(world, planter) {
        return Ok(false);
    }
    match choose_seed(world, planter, Some(seed), Some(character)) {
        SeedChoice::Fits(_) => Ok(begin(
            world,
            character,
            planter,
            Work::PlantOrUproot,
            Some(seed),
            "progressbar.planting",
        )),
        SeedChoice::TooBig => Err("ItemMsgPlanterTooSmall"),
        SeedChoice::Nothing => Ok(false),
    }
}

/// A timed action is done (§4.4).
pub(crate) fn finish_work(world: &mut World, character: Entity, planter: Entity) -> bool {
    let Some((k, work, stash)) = world.get_mut::<Planter>(planter).map(|mut p| {
        p.last_work_done = true;
        (p.def.component, std::mem::take(&mut p.work), p.stash)
    }) else {
        return false;
    };
    if work == Work::Empty {
        empty(world, planter, character, k);
        return true;
    }
    let choice = choose_seed(world, planter, None, Some(character));
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.stash = None;
    }
    let picked = |world: &mut World| {
        apply_effects(
            world,
            planter,
            Some(k),
            ActionType::OnPicked,
            Some(character),
            1.0,
            false,
        );
    };
    match choice {
        SeedChoice::Fits(seed) => {
            picked(world);
            let (Some(inv), user) = (container(world, planter), gid(world, character)) else {
                return true;
            };
            with_world_inventories(world, |s, f| {
                s.put_auto(f, seed, inv, user, None, PutOptions::default())
            });
            refresh_plants(world, planter);
        }
        _ if stash.is_some() => {}
        _ => {
            let Some((slot, seed)) = uprootable(world, planter) else {
                return true;
            };
            picked(world);
            remove_item(world, seed);
            if let Some(mut p) = world.get_mut::<Planter>(planter) {
                p.plants[slot] = None;
            }
            crate::sim::ai::theft::plant_uprooted(world, planter, character);
        }
    }
    true
}

/// The plant that uprooting removes: dead or grown ones first (§4.4).
fn uprootable(world: &World, planter: Entity) -> Option<(usize, Entity)> {
    let p = world.get::<Planter>(planter)?;
    let plants = || {
        p.plants
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, (*s)?)))
    };
    plants()
        .find(|&(_, e)| world.get::<Plant>(e).is_some_and(|p| p.decayed || p.grown))
        .or_else(|| plants().next())
}

/// Pours everything out (§9.3).
fn empty(world: &mut World, planter: Entity, character: Entity, k: usize) {
    if !world
        .get::<Planter>(planter)
        .is_some_and(Planter::has_contents)
    {
        return;
    }
    apply_effects(
        world,
        planter,
        Some(k),
        ActionType::OnPicked,
        Some(character),
        1.0,
        false,
    );
    if let Some(mut p) = world.get_mut::<Planter>(planter) {
        p.water = 0.0;
        p.fertilizer = 0.0;
        p.salinity = 0.0;
    }
    if occupied(world, planter) {
        crate::sim::ai::theft::plant_uprooted(world, planter, character);
    }
}

/// What a watering can or a fertilizer bag gives in one tick (§9.1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Supply {
    /// Water.
    pub water: f32,
    /// Fertilizer.
    pub fertilizer: f32,
}

/// Waters and fertilizes a planter, with the bars of the user's HUD.
pub fn supply(world: &mut World, planter: Entity, s: Supply, user: Option<Entity>) {
    let in_water = item_in_water(world, planter);
    let Some(mut p) = world.get_mut::<Planter>(planter) else {
        return;
    };
    let mut bar = None;
    if s.water > 0.0 && !in_water {
        p.pour(s.water, in_water);
        // Blue, saddle brown.
        bar = Some((p.levels()[0], [0, 0, 255, 255], "progressbar.watering"));
    }
    if s.fertilizer > 0.0 {
        let f = p.fertilizer + s.fertilizer;
        p.set_fertilizer(f);
        bar = Some((p.levels()[1], [139, 69, 19, 255], "progressbar.fertilizing"));
    }
    let offset = p.def.slots.last().map_or([0.0; 2], |s| s.offset);
    let (Some((progress, color, text)), Some(id), Some(user)) =
        (bar, gid(world, planter), user.and_then(|u| gid(world, u)))
    else {
        return;
    };
    let c = item_world_position(world, planter);
    request_progress(
        world,
        ProgressRequest {
            colors: ProgressColors::Custom(color, color),
            text: Some(text.to_owned()),
            ..ProgressRequest::new(
                user,
                ProgressKey::Entity(id),
                [c[0] + 10.0 + offset[0], c[1] + offset[1]],
                progress,
            )
        },
    );
}
