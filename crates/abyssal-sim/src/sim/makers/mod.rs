// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items that make resources for an outpost (Home & Harbor): their ids and
//! whether they work. What they make is reckoned in world steps, by the
//! campaign.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §2–§4.

pub mod animals;
mod plants;
pub(crate) mod stations;
mod talks;
pub(crate) use stations::station_item;

use std::sync::Arc;

use abyssal_content::home_harbor::makers::{MakerDef, Work};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::conditional::{LogicOp, item_matches_all};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::Simulation;
use super::clock::STEP;
use super::components::{EntityIndex, GameId, SubIndex};
use super::effects::WorldEnv;
use super::effects::target::Target;
use crate::entities::{EntityKind, Item};
use crate::{EntityId, World as Records};
use plants::Growing;

/// Matches original behaviour: how often plants and stations are looked at.
const LOOK: f32 = 1.0;

/// The parts of every item prefab that make resources.
#[derive(Resource, Debug, Default)]
struct Defs(Vec<Option<Arc<[Arc<MakerDef>]>>>);

/// Everything there is about them in the round.
#[derive(Resource, Debug, Default)]
pub(crate) struct Book {
    /// The campaign has the DLC.
    on: bool,
    /// The last id given to one.
    last_id: i32,
    /// Items with such parts, in the order they were made.
    items: Vec<Entity>,
    /// Those that may have no id yet.
    fresh: Vec<Entity>,
    /// World steps of the campaign, and whether the outpost is the
    /// player's.
    pub(super) steps: i32,
    pub(super) own_outpost: bool,
    /// The pens eat more than the ranchers make.
    herds_outgrow: bool,
}

/// The parts of an item that make resources.
#[derive(Component, Debug, Clone, Default)]
pub(crate) struct Makers(pub(super) Vec<Maker>);

/// One of them.
#[derive(Debug, Clone)]
pub(super) struct Maker {
    pub def: Arc<MakerDef>,
    /// Tells it apart in the whole campaign; 0: it has none yet.
    pub id: i32,
    pub active: bool,
    /// Recipes the player switched on or off.
    pub switched: Vec<(u32, bool)>,
    /// Mean skill of who works there.
    pub skill: f32,
    /// Who works there.
    pub workers: Vec<Entity>,
    timer: f32,
    plant: Growing,
    herd: animals::Herd,
}

/// What the campaign reads of one.
#[derive(Debug, Clone, PartialEq)]
pub struct MakerView {
    /// The item.
    pub item: EntityId,
    /// What it is.
    pub def: Arc<MakerDef>,
    /// Its id.
    pub id: i32,
    /// It works.
    pub active: bool,
    /// Recipes the player switched on or off, by hash.
    pub switched: Vec<(u32, bool)>,
    /// Mean skill of who works there.
    pub skill: f32,
    /// Who works there.
    pub workers: Vec<EntityId>,
    /// What a plant bears of each product now and in the coming steps.
    pub amounts: Option<Vec<Vec<f32>>>,
}

/// The player is at an outpost of theirs.
pub(crate) fn own_outpost(world: &World) -> bool {
    world.get_resource::<Book>().is_some_and(|b| b.own_outpost)
}

fn make(defs: &[Arc<MakerDef>], record: Option<&Item>) -> Makers {
    let one = |def: &Arc<MakerDef>| {
        let el = record.and_then(|r| r.components.get(def.component)?.as_ref());
        let text = |name: &str| el.and_then(|e| e.attr(name)).unwrap_or("").trim();
        let hashes = |name: &str, on: bool| -> Vec<(u32, bool)> {
            let all = text(name).split(',');
            all.filter_map(|h| Some((h.trim().parse().ok()?, on)))
                .collect()
        };
        let mut switched = hashes("enabledconversions", true);
        switched.extend(hashes("disabledconversions", false));
        Maker {
            def: Arc::clone(def),
            id: text("generatorid").parse().unwrap_or(0),
            active: false,
            switched,
            skill: 0.0,
            workers: Vec::new(),
            timer: 0.0,
            plant: Growing::new(text("lastsavedworldstep").parse().ok()),
            herd: animals::Herd::since(text("lastsavedworldstep").parse().ok()),
        }
    };
    Makers(defs.iter().map(one).collect())
}

fn attach(world: &mut World, e: Entity, prefab: usize, record: Option<&Item>) {
    let defs = world.get_resource::<Defs>().and_then(|d| d.0.get(prefab));
    let Some(defs) = defs.cloned().flatten() else {
        return;
    };
    world.entity_mut(e).insert(make(&defs, record));
    let mut book = world.resource_mut::<Book>();
    book.items.push(e);
    book.fresh.push(e);
}

/// Reads the parts of the prefabs and of the loaded items. Without the DLC
/// there is nothing.
pub(super) fn build(world: &mut World, records: &Records, prefabs: &MapPrefabs) {
    let mut errors = Vec::new();
    let defs = prefabs.items.iter().map(|p| {
        let all = MakerDef::of_item(p, &mut errors);
        (!all.is_empty()).then(|| all.into_iter().map(Arc::new).collect())
    });
    let defs = Defs(defs.collect());
    for e in errors {
        tracing::error!("{e}");
    }
    if defs.0.iter().all(Option::is_none) {
        return;
    }
    world.insert_resource(defs);
    world.insert_resource(Book::default());
    for e in records.submarines.iter().flat_map(|s| &s.entities) {
        if let EntityKind::Item(item) = &e.kind
            && let Some(entity) = world.resource::<EntityIndex>().get(e.id)
        {
            attach(world, entity, item.prefab, Some(item));
        }
    }
}

/// An item was made during the round.
pub(super) fn created(world: &mut World, e: Entity, prefab: usize, record: Option<&Item>) {
    if world.contains_resource::<Book>() {
        attach(world, e, prefab, record);
        // At once: ids are not given again when it is gone soon.
        number(world);
    }
}

/// Every new one gets the next id.
fn number(world: &mut World) {
    let mut book = world.resource_mut::<Book>();
    if !book.on || book.fresh.is_empty() {
        return;
    }
    let mut last = book.last_id;
    for e in std::mem::take(&mut book.fresh) {
        for m in world.get_mut::<Makers>(e).iter_mut().flat_map(|m| &mut m.0) {
            if m.id == 0 {
                last += 1;
                m.id = last;
            }
        }
    }
    world.resource_mut::<Book>().last_id = last;
}

/// Whether the part works now; `None`: it stays as it is.
fn works(world: &World, e: Entity, m: &Maker) -> Option<bool> {
    match &m.def.work {
        Work::Machine(conditions, _) => {
            let env = WorldEnv { world };
            Some(item_matches_all(
                &env,
                Target::Item(e),
                conditions,
                LogicOp::And,
            ))
        }
        Work::Plant { tended_by, .. } => Some(plants::tended(world, e, tended_by)),
        Work::Station(s) => Some(staffed(world, e, m, &s.needs)),
        Work::Animals(_) => None,
    }
}

/// Somebody works there, and what the work needs is in the outpost or on
/// them.
fn staffed(world: &World, station: Entity, m: &Maker, needs: &[String]) -> bool {
    if m.workers.is_empty() {
        return false;
    }
    if needs.is_empty() {
        return true;
    }
    let sub = world.get::<SubIndex>(station).map(|s| s.0);
    let items = &world.resource::<super::EntityOrder>().items;
    let near = |e: Entity| {
        let own = world.get::<SubIndex>(e).map(|s| s.0);
        super::ai::conduct::subs_connected(world, sub, own)
    };
    needs.iter().all(|n| {
        let is = |e: &&Entity| is_named(world, **e, n);
        items.iter().filter(is).any(|e| near(*e))
    })
}

/// The item has this identifier or tag.
fn is_named(world: &World, e: Entity, name: &str) -> bool {
    super::events::world::item_identifier(world, e).is_some_and(|i| i.eq_ignore_ascii_case(name))
        || super::ai::items::has_tag(world, e, name)
}

fn look(world: &mut World, e: Entity, k: usize) {
    let Some(m) = world.get::<Makers>(e).and_then(|m| m.0.get(k)) else {
        return;
    };
    let Some(now) = works(world, e, m) else {
        return;
    };
    if let Some(m) = world
        .get_mut::<Makers>(e)
        .as_mut()
        .and_then(|m| m.0.get_mut(k))
    {
        m.active = now;
    }
}

/// Looks at all of them, stations first: plants need who tends them.
fn look_at_all(world: &mut World) {
    let items = world.resource::<Book>().items.clone();
    for stations in [true, false] {
        for &e in &items {
            let kinds = world.get::<Makers>(e).map_or_else(Vec::new, |m| {
                let is = |m: &Maker| m.def.station().is_some();
                m.0.iter().map(is).collect()
            });
            for (k, _) in kinds.iter().enumerate().filter(|(_, s)| **s == stations) {
                look(world, e, k);
            }
        }
    }
}

/// One tick.
pub(super) fn update(sim: &mut Simulation) {
    let world = sim.world_mut();
    if !world.get_resource::<Book>().is_some_and(|b| b.on) {
        return;
    }
    number(world);
    let mut book = world.resource_mut::<Book>();
    let mut items = std::mem::take(&mut book.items);
    items.retain(|&e| world.get::<Makers>(e).is_some());
    let mut due: Vec<(Entity, usize)> = Vec::new();
    for &e in &items {
        let Some(mut makers) = world.get_mut::<Makers>(e) else {
            continue;
        };
        for (k, m) in makers.0.iter_mut().enumerate() {
            let every = match &m.def.work {
                Work::Machine(_, every) => *every,
                Work::Plant { .. } => LOOK,
                // They look for themselves while they work.
                _ => continue,
            };
            m.timer += STEP as f32;
            if m.timer > every {
                m.timer = 0.0;
                due.push((e, k));
            }
        }
    }
    for &e in &items {
        plants::update(world, e);
    }
    animals::tick_quiet(world, STEP as f32);
    for &e in &items {
        let is = |m: &Maker| matches!(m.def.work, Work::Animals(_));
        let pens = world.get::<Makers>(e).map_or_else(Vec::new, |m| {
            let all = m.0.iter().enumerate();
            all.filter(|(_, m)| is(m)).map(|(k, _)| k).collect()
        });
        for k in pens {
            animals::update(world, e, k, STEP as f32);
        }
    }
    for (e, k) in due {
        look(world, e, k);
    }
    stations::forget_dead(world);
    // What came meanwhile is behind.
    let mut book = world.resource_mut::<Book>();
    items.append(&mut book.items);
    book.items = items;
    sim.send_to_work();
    talks::update(sim);
}

/// What a save keeps of one: its element's name, which of those with this
/// name, and the attributes.
pub type SavedMaker = (String, usize, Vec<(&'static str, String)>);

/// A maker as the network sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetMaker {
    /// Tells it apart in the whole campaign.
    pub id: i32,
    /// It works.
    pub active: bool,
    /// Hashes of the recipes switched on.
    pub enabled: Vec<u32>,
    /// Hashes of the recipes switched off.
    pub disabled: Vec<u32>,
}

impl Simulation {
    /// The campaign has the DLC: from now on every such part has an id.
    /// `last_id` is the last one given so far, `steps` the world steps of
    /// the campaign.
    pub fn start_makers(&mut self, last_id: i32, steps: i32, own_outpost: bool) {
        let world = self.world_mut();
        if let Some(mut book) = world.get_resource_mut::<Book>() {
            book.on = true;
            book.last_id = last_id;
            book.steps = steps;
            book.own_outpost = own_outpost;
            number(world);
        }
    }

    /// The last id given.
    pub fn last_maker_id(&mut self) -> Option<i32> {
        let world = self.world_mut();
        world.get_resource::<Book>()?;
        number(world);
        let book = world.resource::<Book>();
        book.on.then_some(book.last_id)
    }

    /// The outpost has become the player's, or is not any more.
    pub fn set_makers_owned(&mut self, own: bool) {
        if let Some(mut book) = self.world_mut().get_resource_mut::<Book>() {
            book.own_outpost = own;
        }
    }

    /// The pens eat more than the ranchers make, or not any more.
    pub fn set_herds_outgrow(&mut self, much: bool) {
        if let Some(mut book) = self.world_mut().get_resource_mut::<Book>() {
            book.herds_outgrow = much;
        }
    }

    /// Those in these submarines, in the order they were made, after a look
    /// at whether they work.
    pub fn makers(&mut self, subs: &[usize]) -> Vec<MakerView> {
        let world = self.world_mut();
        if !world.get_resource::<Book>().is_some_and(|b| b.on) {
            return Vec::new();
        }
        number(world);
        look_at_all(world);
        let world: &World = world;
        let mut out = Vec::new();
        for &e in &world.resource::<Book>().items {
            let here = world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0));
            let (true, Some(id), Some(makers)) =
                (here, world.get::<GameId>(e), world.get::<Makers>(e))
            else {
                continue;
            };
            out.extend(makers.0.iter().map(|m| {
                MakerView {
                    item: id.0,
                    def: animals::definition(world, m).unwrap_or_else(|| Arc::clone(&m.def)),
                    id: m.id,
                    active: m.active,
                    switched: m.switched.clone(),
                    skill: m.skill,
                    workers: { m.workers.iter() }
                        .filter_map(|w| Some(world.get::<GameId>(*w)?.0))
                        .collect(),
                    amounts: plants::amounts(world, e, m),
                }
            }));
        }
        out
    }

    /// The player switches a recipe of the maker `id` on or off. False when
    /// there is no such maker.
    pub fn switch_recipe(&mut self, id: i32, hash: u32, on: bool) -> bool {
        let world = self.world_mut();
        let Some(book) = world.get_resource::<Book>() else {
            return false;
        };
        for e in book.items.clone() {
            let Some(mut makers) = world.get_mut::<Makers>(e) else {
                continue;
            };
            if let Some(m) = makers.0.iter_mut().find(|m| m.id == id && id != 0) {
                m.switched.retain(|(h, _)| *h != hash);
                m.switched.push((hash, on));
                return true;
            }
        }
        false
    }

    /// The maker that the component `component` of an item is, for the network.
    pub fn net_maker(&self, item: Entity, component: usize) -> Option<NetMaker> {
        let m = self
            .world()
            .get::<Makers>(item)?
            .0
            .iter()
            .find(|m| m.def.component == component)?;
        let hashes = |on: bool| {
            let of = m.switched.iter().filter(|s| s.1 == on);
            of.map(|s| s.0).collect()
        };
        Some(NetMaker {
            id: m.id,
            active: m.active,
            enabled: hashes(true),
            disabled: hashes(false),
        })
    }

    /// Changes what the network can change of a maker.
    pub fn set_net_maker(&mut self, item: EntityId, component: usize, to: &NetMaker) {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return;
        };
        let Some(mut makers) = self.world_mut().get_mut::<Makers>(e) else {
            return;
        };
        if let Some(m) = makers.0.iter_mut().find(|m| m.def.component == component) {
            m.id = to.id;
            m.active = to.active;
            m.switched = to.enabled.iter().map(|&h| (h, true)).collect();
            m.switched.extend(to.disabled.iter().map(|&h| (h, false)));
        }
    }

    /// What a save keeps of the parts of an item.
    pub fn live_makers(&self, id: EntityId) -> Vec<SavedMaker> {
        let world = self.world();
        let book = world.get_resource::<Book>().filter(|b| b.on);
        let e = world.resource::<EntityIndex>().get(id);
        let (Some(book), Some(makers)) = (book, e.and_then(|e| world.get::<Makers>(e))) else {
            return Vec::new();
        };
        let one = |m: &Maker| {
            let hashes = |on: bool| {
                let of = m.switched.iter().filter(|s| s.1 == on);
                let of: Vec<String> = of.map(|s| s.0.to_string()).collect();
                of.join(",")
            };
            let mut values = vec![
                ("DisabledConversions", hashes(false)),
                ("EnabledConversions", hashes(true)),
                ("GeneratorId", m.id.to_string()),
            ];
            if let Work::Plant { .. } = m.def.work {
                let step = m.plant.saved_step(book.steps, m.active);
                values.push((
                    "lastSavedWorldStep",
                    step.map_or_else(String::new, |s| s.to_string()),
                ));
            }
            if let Work::Animals(_) = m.def.work {
                // As long as nobody has looked after them, what was saved.
                let step = m.herd.step.unwrap_or(book.steps);
                values.push(("lastSavedWorldStep", step.to_string()));
            }
            let nth = usize::try_from(m.def.origin.index).unwrap_or(0);
            (m.def.origin.component.clone(), nth, values)
        };
        makers.0.iter().map(one).collect()
    }
}
