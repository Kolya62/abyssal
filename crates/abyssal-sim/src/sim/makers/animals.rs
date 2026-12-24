// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pen around a trough: the beasts in its room are fed and keep quiet,
//! until something makes them angry.
//!
//! Rules: `docs/specs/home-harbor/09-animals.md` §2, §3.

use std::sync::Arc;

use abyssal_content::characters::ai::AiState;
use abyssal_content::home_harbor::animals::Animals;
use abyssal_content::home_harbor::makers::{MakerDef, Work};
use abyssal_core::random;
use bevy_ecs::prelude::{Component, Entity, World};

use super::{Book, Maker, Makers};
use crate::EntityId;
use crate::sim::ai::enemy::{self, Enemy, EnemyAis, SubInfo};
use crate::sim::ai::items;
use crate::sim::characters::Character;
use crate::sim::characters::health::Healths;
use crate::sim::components::{EntityOrder, GameId, SubIndex};
use crate::sim::effects::target;
use crate::sim::interaction::ItemInteract;
use crate::sim::misc_items::fence;
use crate::sim::water::{GapState, HullState};
use crate::sim::{Simulation, TickCount, Unsynced};

/// How often the pen looks who is there (s).
const LOOK: f32 = 2.0;
/// How long idle bots keep out of the room after the last tick of it (s).
const KEEP_OUT: f32 = 5.0;
/// How long a beast stays quiet after the last word of the pen (s).
const QUIET: f32 = 1.0;
/// A stun longer than this calms (s).
const STUNNED: f32 = 1.0;
/// Whoever hurt a beast is remembered for this long (s).
const REMEMBERS: f64 = 5.0;
/// Fences have this tag.
const FENCE: &str = "ranchingfence";
/// Bots leave things with this tag where they are.
const LEAVE_IT: &str = "ignorebyai";

/// A beast that looks for nobody to attack for this long yet (s).
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct Quiet(pub f32);

/// The beast is quiet, and does not mean `who` harm.
pub(crate) fn is_quiet(world: &World, beast: Entity, who: Entity) -> bool {
    let quiet = world.get::<Quiet>(beast).is_some_and(|q| q.0 > 0.0);
    let ais = || world.get_resource::<EnemyAis>()?.0.get(&beast);
    quiet
        && !ais().is_some_and(|en| {
            matches!(en.state, AiState::Attack | AiState::Aggressive) && en.selected == Some(who)
        })
}

/// What a pen knows.
#[derive(Debug, Clone, Default)]
pub(super) struct Herd {
    /// Everybody in the room, in list order.
    inside: Vec<Entity>,
    fences: Vec<Entity>,
    angry: Vec<Entity>,
    /// Food that lies there for them.
    laid_out: Vec<Entity>,
    look_in: f32,
    feed_in: f32,
    /// The world step it was last looked after.
    pub(super) step: Option<i32>,
}

impl Herd {
    /// A pen last looked after in this world step.
    pub fn since(step: Option<i32>) -> Self {
        Self {
            step,
            ..Self::default()
        }
    }
}

fn is_beast(world: &World, e: Entity) -> bool {
    let c = world.get::<Character>(e);
    c.is_some_and(|c| c.alive && !c.removed && !c.species.eq_ignore_ascii_case("human"))
}

fn names(world: &World, e: Entity) -> (String, String) {
    let species = world.get::<Character>(e).map_or("", |c| &c.species);
    let group = crate::sim::effects::species_group(world, species);
    (species.to_owned(), group)
}

/// What the pen makes now, as its beasts are.
pub(super) fn definition(world: &World, m: &Maker) -> Option<Arc<MakerDef>> {
    let Work::Animals(a) = &m.def.work else {
        return None;
    };
    let beasts = m.herd.inside.iter().filter(|&&e| is_beast(world, e));
    let names: Vec<_> = beasts.map(|&e| names(world, e)).collect();
    let herd: Vec<_> = { names.iter() }.filter_map(|(s, g)| a.kind(s, g)).collect();
    Some(Arc::new(MakerDef {
        generator: a.generator(&m.def.generator, &herd),
        ..(*m.def).clone()
    }))
}

fn change(world: &mut World, e: Entity, f: impl FnOnce(&mut World, &mut Enemy)) {
    let taken = { world.get_resource_mut::<EnemyAis>() }.and_then(|mut a| a.0.remove(&e));
    let Some(mut en) = taken else { return };
    f(world, &mut en);
    world.resource_mut::<EnemyAis>().0.insert(e, en);
}

/// It forgets whom it was after.
fn calm(world: &mut World, e: Entity) {
    change(world, e, |world, en| {
        enemy::set_state(world, e, en, AiState::Idle);
        enemy::set_target(world, e, en, None);
        en.last = None;
        en.memory.clear();
    });
}

fn set_on(world: &mut World, e: Entity, on: Entity, state: AiState) {
    change(world, e, |world, en| {
        enemy::set_state(world, e, en, state);
        enemy::select_target(world, e, en, on, Some(100.0));
    });
}

/// The pens' beasts are quiet a little less long.
pub(super) fn tick_quiet(world: &mut World, dt: f32) {
    let mut all = world.query::<&mut Quiet>();
    for mut q in all.iter_mut(world) {
        q.0 = (q.0 - dt).max(0.0);
    }
}

fn herd<R>(world: &mut World, e: Entity, k: usize, f: impl FnOnce(&mut Herd) -> R) -> Option<R> {
    let mut makers = world.get_mut::<Makers>(e)?;
    makers.0.get_mut(k).map(|m| f(&mut m.herd))
}

fn pick(world: &mut World, list: &[Entity]) -> Option<Entity> {
    let i = random::random_index(&mut world.resource_mut::<Unsynced>().0, list.len());
    i.map(|i| list[i])
}

/// One tick of the pen of part `k` of item `e`.
pub(super) fn update(world: &mut World, e: Entity, k: usize, dt: f32) {
    let Some(m) = world.get::<Makers>(e).and_then(|m| m.0.get(k)) else {
        return;
    };
    let Work::Animals(def) = m.def.work.clone() else {
        return;
    };
    let (look, feed) = (m.herd.look_in - dt, m.herd.feed_in - dt);
    herd(world, e, k, |h| (h.look_in, h.feed_in) = (look, feed));
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let outpost = world.get_resource::<SubInfo>().zip(sub);
    let outpost = outpost.is_some_and(|(i, s)| i.subs.get(s).is_some_and(|s| s.outpost));
    let hull = target::item_hull(world, e);
    let fixed = world.get::<ItemInteract>(e).is_some_and(|i| i.attached);
    let works = outpost && fixed && hull.is_some();
    if let Some(mut makers) = world.get_mut::<Makers>(e) {
        makers.0[k].active = works;
    }
    let Some(hull) = hull.filter(|_| works) else {
        return;
    };
    if let Some(mut h) = world.get_mut::<HullState>(hull) {
        h.keep_out = h.keep_out.max(KEEP_OUT);
    }
    if look <= 0.0 {
        look_around(world, e, k, hull);
    }
    if feed <= 0.0 {
        herd(world, e, k, |h| h.feed_in = def.feed_every);
        lay_out_food(world, e, k, hull);
    }
    keep_quiet(world, e, k, &def, dt);
}

/// Who is in the room, and which fences there are around it.
fn look_around(world: &mut World, e: Entity, k: usize, hull: Entity) {
    // The rooms behind its open gaps count, too.
    let gaps = world.get::<HullState>(hull).map(|h| h.gaps.as_slice());
    let open = { gaps.unwrap_or_default().iter() }
        .filter_map(|&g| world.get::<GapState>(g))
        .filter(|g| g.open > 0.0);
    let near: Vec<Entity> = open.flat_map(|g| g.links.iter().copied()).collect();
    let order = world.resource::<EntityOrder>();
    let inside = order.characters.iter().copied().filter(|&c| {
        let lives = world
            .get::<Character>(c)
            .is_some_and(|c| c.alive && !c.removed);
        lives && target::entity_hull(world, c) == Some(hull)
    });
    let inside: Vec<Entity> = inside.collect();
    let fences = order.items.iter().copied().filter(|&i| {
        let room = || target::item_hull(world, i);
        items::has_tag(world, i, FENCE) && room().is_some_and(|h| h == hull || near.contains(&h))
    });
    let fences: Vec<Entity> = fences.collect();
    herd(world, e, k, |h| {
        (h.inside, h.fences, h.look_in) = (inside, fences, LOOK);
    });
}

/// A meal: something from the trough falls to the floor for the hungriest.
fn lay_out_food(world: &mut World, e: Entity, k: usize, hull: Entity) {
    let Some(h) = herd(world, e, k, |h| h.clone()) else {
        return;
    };
    let beasts: Vec<Entity> = { h.inside.iter().copied() }
        .filter(|&c| is_beast(world, c))
        .collect();
    if beasts.is_empty() {
        return;
    }
    let lies = |f: &Entity| {
        world.get::<GameId>(*f).is_some() && target::item_hull(world, *f) == Some(hull)
    };
    let mut laid: Vec<Entity> = h.laid_out.iter().copied().filter(lies).collect();
    let food = laid.first().copied();
    let food = food.or_else(|| items::contained(world, e).first().copied());
    let ais = world.get_resource::<EnemyAis>();
    let pet = |c: &Entity| ais.and_then(|a| a.0.get(c)?.pet_state.as_ref());
    let hungry = { beasts.iter().copied() }
        .filter(|c| pet(c).is_some_and(|p| p.hunger >= p.params.hungry_threshold));
    let hungry: Vec<Entity> = hungry.collect();
    let wild = beasts.iter().any(|c| pet(c).is_none());
    let Some(food) = food.filter(|_| wild || !hungry.is_empty()) else {
        herd(world, e, k, |h| h.laid_out = laid);
        return;
    };
    if !laid.contains(&food) {
        items::drop_item(world, e, food);
        crate::sim::effects::add_item_tag(world, food, LEAVE_IT);
        laid.push(food);
    }
    herd(world, e, k, |h| h.laid_out = laid);
    let who = pick(world, if hungry.is_empty() { &beasts } else { &hungry });
    if let Some(who) = who {
        set_on(world, who, food, AiState::Eat);
    }
}

/// What makes a beast angry, and what it does while it is not.
fn keep_quiet(world: &mut World, e: Entity, k: usize, def: &Animals, dt: f32) {
    let Some(h) = herd(world, e, k, |h| h.clone()) else {
        return;
    };
    let now = world.get_resource::<TickCount>().map_or(0, |t| t.0) as f64 * crate::sim::clock::STEP;
    let wet = crate::sim::effects::triggers::item_in_water(world, e);
    let closed = h.fences.iter().any(|&f| fence::stands(world, f));
    let mut angry = h.angry.clone();
    angry.retain(|&c| world.get::<Character>(c).is_some_and(|c| c.alive));
    for &c in &h.inside {
        let ais = world.get_resource::<EnemyAis>();
        let Some(en) = ais.and_then(|a| a.0.get(&c)).filter(|_| is_beast(world, c)) else {
            continue;
        };
        if en.pet_state.is_some() {
            continue;
        }
        let selected = en.selected;
        let health = world.get::<Character>(c).map(|c| c.id);
        let health =
            { world.get_resource::<Healths>().zip(health) }.and_then(|(h, id)| h.0.get(&id));
        let stunned = health.is_some_and(|h| h.stun() > STUNNED);
        let needs_water = health.is_some_and(|h| h.needs_water);
        let hurt = health.and_then(|h| h.last_damage.as_ref());
        let hurt = hurt.filter(|d| d.result.damage > 0.0 && now - d.time < REMEMBERS);
        let by = hurt.and_then(|d| items::entity_of(world, d.attacker?));
        if stunned {
            angry.retain(|x| *x != c);
            calm(world, c);
        }
        if angry.contains(&c) {
            continue;
        }
        if wet != needs_water || !closed {
            angry.push(c);
            continue;
        }
        let stranger = h
            .inside
            .iter()
            .copied()
            .find(|&o| is_beast(world, o) && !crate::sim::ai::hulls::friendly(world, c, o));
        let roll = enemy::value(world);
        if let Some(by) = by {
            if target::entity_hull(world, by) != target::entity_hull(world, c) {
                // Out of reach: it tries to get out.
                angry.push(c);
                continue;
            }
            set_on(world, c, by, AiState::Attack);
        } else if !h.fences.is_empty() && roll <= def.fence_chance * dt {
            if let Some(f) = pick(world, &h.fences) {
                set_on(world, c, f, AiState::Attack);
            }
        } else if let Some(o) = stranger.filter(|o| selected != Some(*o)) {
            calm(world, c);
            set_on(world, c, o, AiState::Attack);
        } else if selected.is_none() {
            change(world, c, |world, en| {
                enemy::set_state(world, c, en, AiState::Idle)
            });
        }
        world.entity_mut(c).insert(Quiet(QUIET));
    }
    herd(world, e, k, |h| h.angry = angry);
}

/// The pens eat more than the ranchers make.
pub(crate) fn herds_outgrow(world: &World) -> bool {
    { world.get_resource::<Book>() }.is_some_and(|b| b.herds_outgrow)
}

/// The beasts in the pens of an item.
pub(crate) fn in_pen(world: &World, e: Entity) -> Vec<Entity> {
    let makers = world.get::<Makers>(e).into_iter().flat_map(|m| &m.0);
    let pens = makers.filter(|m| matches!(m.def.work, Work::Animals(_)));
    pens.flat_map(|m| m.herd.inside.iter().copied())
        .filter(|&c| is_beast(world, c))
        .collect()
}

/// Those of them that are pets and unhappy.
pub(crate) fn unhappy(world: &World, beasts: &[Entity]) -> Vec<Entity> {
    let ais = world.get_resource::<EnemyAis>();
    let sad = |c: &Entity| {
        let pet = ais.and_then(|a| a.0.get(c)?.pet_state.as_ref());
        pet.is_some_and(|p| p.happiness < p.params.unhappy_threshold)
    };
    beasts.iter().copied().filter(sad).collect()
}

/// The troughs of pens that need somebody: there are beasts, and nothing to
/// eat or an unhappy pet.
pub(crate) fn pens_to_tend(world: &World) -> Vec<Entity> {
    let all = world.get_resource::<Book>().map_or(&[][..], |b| &b.items);
    let needs = |e: &Entity| {
        let beasts = in_pen(world, *e);
        !beasts.is_empty()
            && (items::contained(world, *e).is_empty() || !unhappy(world, &beasts).is_empty())
    };
    all.iter().copied().filter(needs).collect()
}

/// A pen for the campaign.
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    /// The trough.
    pub item: EntityId,
    /// Which of its parts makes resources.
    pub part: usize,
    /// What it knows of beasts.
    pub def: Box<Animals>,
    /// The beasts there: id, species, group.
    pub beasts: Vec<(EntityId, String, String)>,
    /// The world step it was last looked after; none: never.
    pub step: Option<i32>,
}

impl Simulation {
    /// The pens of these submarines that work, after a look who is there.
    pub fn pens(&mut self, subs: &[usize]) -> Vec<Pen> {
        let world = self.world_mut();
        let items = world
            .get_resource::<Book>()
            .map_or_else(Vec::new, |b| b.items.clone());
        let mut out = Vec::new();
        for e in items {
            let here = world
                .get::<SubIndex>(e)
                .is_some_and(|s| subs.contains(&s.0));
            let kinds = world.get::<Makers>(e).map_or(0, |m| m.0.len());
            for k in (0..kinds).filter(|_| here) {
                let is = |m: &Makers| match &m.0[k].def.work {
                    Work::Animals(a) => Some(a.clone()),
                    _ => None,
                };
                let Some(def) = world.get::<Makers>(e).and_then(is) else {
                    continue;
                };
                let fixed = world.get::<ItemInteract>(e).is_some_and(|i| i.attached);
                let Some(hull) = target::item_hull(world, e).filter(|_| fixed) else {
                    continue;
                };
                look_around(world, e, k, hull);
                let Some(h) = herd(world, e, k, |h| h.clone()) else {
                    continue;
                };
                let Some(item) = world.get::<GameId>(e).map(|g| g.0) else {
                    continue;
                };
                let beasts = h.inside.iter().copied().filter(|&c| is_beast(world, c));
                let beasts = beasts.filter_map(|c| {
                    let (species, group) = names(world, c);
                    Some((items::id_of(world, c)?, species, group))
                });
                out.push(Pen {
                    item,
                    part: k,
                    def,
                    beasts: beasts.collect(),
                    step: h.step,
                });
            }
        }
        out
    }

    /// The pen has been looked after in this world step; these of its
    /// beasts are angry, the others quiet and fed.
    pub fn tend_pen(&mut self, pen: &Pen, step: i32, starving: &[EntityId], angry: &[EntityId]) {
        let world = self.world_mut();
        let Some(e) = items::entity_of(world, pen.item) else {
            return;
        };
        let of = |ids: &[EntityId], world: &World| -> Vec<Entity> {
            ids.iter()
                .filter_map(|&i| items::entity_of(world, i))
                .collect()
        };
        let all: Vec<EntityId> = pen.beasts.iter().map(|b| b.0).collect();
        let (all, starving, angry) = (of(&all, world), of(starving, world), of(angry, world));
        herd(world, e, pen.part, |h| {
            h.step = Some(step);
            for a in angry {
                if !h.angry.contains(&a) {
                    h.angry.push(a);
                }
            }
        });
        for c in all.into_iter().filter(|c| !starving.contains(c)) {
            fill(world, c);
        }
    }

    /// The beasts of a pen are quiet from the start of a round.
    pub fn quiet_pen(&mut self, pen: &Pen) {
        let world = self.world_mut();
        for (id, ..) in &pen.beasts {
            if let Some(e) = items::entity_of(world, *id) {
                calm(world, e);
                world.entity_mut(e).insert(Quiet(QUIET));
            }
        }
    }

    /// One of them dies of hunger.
    pub fn starve_beast(&mut self, id: EntityId, strength: f32) {
        self.apply_affliction(id, "internaldamage", strength, None, true);
    }

    /// A young one is quiet and has all it needs.
    pub fn welcome_beast(&mut self, id: EntityId) {
        let world = self.world_mut();
        if let Some(e) = items::entity_of(world, id) {
            fill(world, e);
        }
    }
}

fn fill(world: &mut World, c: Entity) {
    if !is_beast(world, c) {
        return;
    }
    calm(world, c);
    world.entity_mut(c).insert(Quiet(QUIET));
    change(world, c, |_, en| {
        if let Some(p) = &mut en.pet_state {
            (p.happiness, p.hunger) = (p.params.max_happiness, 0.0);
        }
    });
}
