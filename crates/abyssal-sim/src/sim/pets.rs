// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pets: hunger and happiness, food, playing, what they make, and whom
//! they belong to.
//!
//! Rules: `docs/specs/pets.md`. A pet is a creature of the enemy AI; its
//! [`Pet`] hangs on its [`Enemy`] controller and is updated right before
//! the AI decides (§4). Saving is `abyssal_world::campaign::creatures`.

use abyssal_content::characters::ai::{AiState, TargetParams};
use abyssal_content::characters::pet::{PetFood, PetParams};
use abyssal_core::random::range_f32;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::ai::enemy::{Enemy, EnemyAis, EnemyEvent, EnemyEvents};
use super::ai::hulls::teams_friendly;
use super::ai::items::{entity_of, id_of, item_tags};
use super::characters::ragdoll::{enabled, pose, velocity, warn_err};
use super::characters::{Character, Ragdoll, drag};
use super::info::team_of;
use super::interaction::Interactor;
use super::weapons::spawn::{Condition, Place, SpawnRequest};
use super::weapons::{SpawnQueue, WeaponLibrary};
use super::{EntityOrder, Physics, STEP, Simulation, Unsynced};
use crate::EntityId;
use abyssal_content::jobs::Team;

// Matches original behaviour (`pets.md` §3–§5).
/// Harm a friendly player has to do before a pet strikes back.
const FRIENDLY_PROVOCATION: f32 = 10.0;
/// Harm a pet pretends to have taken from its owner's new enemies.
const ENRAGED: f32 = 100.0;
/// Happiness gained by playing.
const PLAY_JOY: f32 = 10.0;
/// The hop ends after this time at the latest (s).
const HOP_TIME: f32 = 1.0;
/// … or when it falls back to this many extents of its main limb.
const HOP_HEIGHT: f32 = 3.0;
/// Part of the greatest hunger at which a pet starves.
const STARVING: f32 = 0.99;
/// Harm of starving (1/s).
const STARVING_HARM: f32 = 8.0;
/// Part of the sound interval after which a fed pet is heard.
const FED_INTERVAL: f32 = 0.5;
/// What a fresh product's timer starts at.
const PRODUCT_TIMER: f32 = 1.0;
/// Tag of corpses as food.
const CORPSE: &str = "dead";

/// What the pet shows above its head (§9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetMood {
    /// Hungry (first of all).
    Hungry,
    /// Happy.
    Happy,
    /// Sad.
    Sad,
}

impl PetMood {
    /// The name of its icon style.
    pub fn icon_style(self) -> &'static str {
        match self {
            Self::Hungry => "PetIcon.Hungry",
            Self::Happy => "PetIcon.Happy",
            Self::Sad => "PetIcon.Sad",
        }
    }
}

/// The state of a pet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pet {
    /// Its data.
    pub params: PetParams,
    /// 0 = full.
    pub hunger: f32,
    /// Happiness.
    pub happiness: f32,
    /// Whom it belongs to.
    pub owner: Option<Entity>,
    /// Nobody can play with it while this is above 0 (s).
    pub play_timer: f32,
    /// Height the hop started from (m, its submarine's frame).
    hop: Option<f32>,
    /// Timer of each product.
    products: Vec<f32>,
    /// Target entry of each food it wants (index into the AI's targets).
    pub(crate) entries: Vec<Option<usize>>,
}

impl Pet {
    /// A new pet: half hungry, half happy.
    pub fn new(params: PetParams) -> Self {
        Self {
            hunger: params.max_hunger * 0.5,
            happiness: params.max_happiness * 0.5,
            owner: None,
            play_timer: 0.0,
            hop: None,
            products: vec![PRODUCT_TIMER; params.products.len()],
            entries: vec![None; params.foods.len()],
            params,
        }
    }

    /// Changes hunger and happiness within their bounds.
    pub fn add(&mut self, hunger: f32, happiness: f32) {
        let within = |v: f32, max: f32| v.max(0.0).min(max);
        self.hunger = within(self.hunger + hunger, self.params.max_hunger);
        self.happiness = within(self.happiness + happiness, self.params.max_happiness);
    }

    /// What it shows (§9).
    pub fn mood(&self) -> Option<PetMood> {
        let p = &self.params;
        if p.hide_status_indicators {
            None
        } else if self.hunger > p.hungry_threshold {
            Some(PetMood::Hungry)
        } else if self.happiness > p.happy_threshold {
            Some(PetMood::Happy)
        } else if self.happiness < p.unhappy_threshold {
            Some(PetMood::Sad)
        } else {
            None
        }
    }

    /// It complains instead of making its ordinary sounds (§9).
    pub fn complains(&self) -> bool {
        self.happiness < self.params.unhappy_threshold || self.hunger > self.params.hungry_threshold
    }

    /// It has eaten something with these tags; true when that was food.
    pub fn fed<'a>(&mut self, tags: impl IntoIterator<Item = &'a str>) -> bool {
        let food = tags.into_iter().find_map(|t| {
            let list = &self.params.foods;
            list.iter()
                .find(|f| f.tag.eq_ignore_ascii_case(t))
                .map(|f| (f.hunger, f.happiness))
        });
        let Some((hunger, happiness)) = food else {
            return false;
        };
        self.add(hunger, happiness);
        true
    }
}

/// An aggressive state (`ai-enemy.md` §4).
pub(crate) fn aggressive(state: AiState) -> bool {
    matches!(
        state,
        AiState::Attack | AiState::Aggressive | AiState::PassiveAggressive
    )
}

fn sound(world: &mut World, e: Entity, happy: bool, interval: f32) {
    let Some(character) = id_of(world, e) else {
        return;
    };
    if let Some(mut events) = world.get_resource_mut::<EnemyEvents>() {
        events.0.push(EnemyEvent::PetSound {
            character,
            happy,
            interval,
        });
    }
}

fn ragdoll(world: &mut World, e: Entity, on: bool) {
    if let Some(mut c) = world.get_mut::<Character>(e) {
        c.ragdolled = on;
    }
}

/// Height of the collider (m).
fn height(world: &World, e: Entity) -> Option<f32> {
    let solver = world.get_resource::<Physics>()?.0.solver();
    let rd = world.get::<Ragdoll>(e)?;
    Some(rd.collider_pose(solver)?.position.y)
}

/// One tick of a pet (§4), before its AI decides. The controller is out of
/// [`EnemyAis`] meanwhile.
pub(crate) fn update(world: &mut World, e: Entity, en: &mut Enemy) {
    let Some(mut pet) = en.pet_state.take() else {
        return;
    };
    let state = world
        .get::<Character>(e)
        .map(|c| (c.enabled && c.alive && !c.removed, c.incapacitated));
    if let Some((true, incapacitated)) = state {
        step(world, e, en, &mut pet, incapacitated);
    }
    en.pet_state = Some(pet);
}

fn step(world: &mut World, e: Entity, en: &mut Enemy, pet: &mut Pet, incapacitated: bool) {
    let dt = STEP as f32;
    let holder = |world: &World| world.get::<Interactor>(e).and_then(|i| i.selected_by);
    // 2.
    if aggressive(en.state)
        && !incapacitated
        && let Some(h) = holder(world).filter(|&h| pet.owner != Some(h))
    {
        drag::release(world, h);
    }
    // 3.
    if let Some(start) = pet.hop {
        let hopping = pet.play_timer > pet.params.play_cooldown - HOP_TIME;
        let on = hopping && !landed(world, e, start);
        ragdoll(world, e, on);
        if !on {
            pet.hop = None;
        }
    }
    // 4.
    pet.play_timer -= dt;
    // 5.
    let lost = |o: Entity| {
        world
            .get::<Character>(o)
            .is_none_or(|c| !c.alive || c.removed)
    };
    if pet.owner.is_some_and(lost) {
        pet.owner = None;
    }
    // 6.
    pet.add(
        pet.params.hunger_increase_rate * dt,
        -pet.params.happiness_decrease_rate * dt,
    );
    // 7.
    appetite(en, pet);
    // 8.
    if pet.hunger >= pet.params.max_hunger * STARVING {
        super::spawner::afflict(world, e, "internaldamage", STARVING_HARM * dt);
    }
    // 9.
    if holder(world).is_some() {
        ragdoll(world, e, true);
        pet.hop = height(world, e);
    }
    // 10.
    produce(world, e, pet, dt);
}

/// The hop from height `start` is over: the main limb falls and the pet is
/// close to where it started.
fn landed(world: &World, e: Entity, start: f32) -> bool {
    let (Some(rd), Some(y)) = (world.get::<Ragdoll>(e), height(world, e)) else {
        return true;
    };
    let solver = world.resource::<Physics>().0.solver();
    rd.main_limb().is_none_or(|m| {
        let l = &rd.limbs[m];
        let extent = super::weapons::attack::shape_extent(l.width, l.height, l.radius);
        y < start + extent * HOP_HEIGHT && velocity(solver, l.body).y < 0.0
    })
}

/// The target entries of what it wants to eat (§4 step 7).
fn appetite(en: &mut Enemy, pet: &mut Pet) {
    for i in 0..pet.params.foods.len() {
        let food = &pet.params.foods[i];
        if food.hunger_range.contains(pet.hunger) {
            if pet.entries[i].is_none() {
                pet.entries[i] = Some(want(en, food));
            }
        } else if let Some(gone) = pet.entries[i].take() {
            super::ai::enemy::triggers::remove_entries(en, |k, _| k == gone);
            for entry in &mut pet.entries {
                *entry = match *entry {
                    Some(k) if k == gone => None,
                    Some(k) if k > gone => Some(k - 1),
                    other => other,
                };
            }
        }
    }
}

/// The entry for a food: the last one with its tag, else a new one.
fn want(en: &mut Enemy, food: &PetFood) -> usize {
    let list = &mut en.params.targets;
    let i = match list.iter().rposition(|t| t.tag == food.tag) {
        Some(i) => i,
        None => {
            // With an element of its own, so that a reset of the creature's
            // temporary entries leaves it alone.
            let attributes = [
                ("tag", food.tag.clone()),
                ("state", AiState::Eat.name().to_owned()),
                ("priority", food.priority.to_string()),
            ];
            let el = abyssal_xml::Element {
                name: "target".to_owned(),
                attributes: attributes.map(|(k, v)| (k.to_owned(), v)).to_vec(),
                ..abyssal_xml::Element::default()
            };
            list.push(TargetParams::read(&el, &mut Vec::new()));
            list.len() - 1
        }
    };
    let entry = &mut list[i];
    entry.state = AiState::Eat;
    entry.priority = food.priority;
    entry.ignore_contained = food.ignore_contained;
    i
}

/// What it makes (§6).
fn produce(world: &mut World, e: Entity, pet: &mut Pet, dt: f32) {
    for (product, timer) in pet.params.products.iter().zip(&mut pet.products) {
        let Some(speed) = product.speed(pet.hunger, pet.happiness) else {
            continue;
        };
        *timer -= speed * dt;
        if *timer > 0.0 {
            continue;
        }
        *timer = PRODUCT_TIMER;
        let r = range_f32(
            &mut world.resource_mut::<Unsynced>().0,
            0.0,
            product.total(),
        );
        let prefab = world.get_resource::<WeaponLibrary>().and_then(|lib| {
            let id = product.pick(r, |id| lib.by_identifier.contains_key(id))?;
            lib.by_identifier.get(id).copied()
        });
        let position = super::ai::items::world_pos(world, e);
        if let (Some(prefab), Some(position)) = (prefab, position)
            && let Some(mut q) = world.get_resource_mut::<SpawnQueue>()
        {
            q.spawns.push(SpawnRequest {
                prefab,
                place: Place::World {
                    position,
                    sub: None,
                },
                condition: Condition::Fraction(1.0),
                user: None,
                launch: None,
                if_full: false,
            });
        }
    }
}

/// Somebody can play with it: a friendly team, and it is able to act.
pub(crate) fn can_play(world: &World, pet: Entity, player: Entity) -> bool {
    let able = world
        .get::<Character>(pet)
        .is_some_and(|c| c.alive && !c.removed && !c.incapacitated);
    able && world
        .get_resource::<EnemyAis>()
        .and_then(|a| a.0.get(&pet))
        .is_some_and(|en| en.pet_state.is_some())
        && teams_friendly(team_of(world, pet), team_of(world, player))
}

/// Somebody plays with it (§5).
pub(crate) fn play(world: &mut World, e: Entity, player: Entity) {
    if !can_play(world, e, player) {
        return;
    }
    let start = height(world, e);
    let Some(mut ais) = world.get_resource_mut::<EnemyAis>() else {
        return;
    };
    let Some(pet) = ais.0.get_mut(&e).and_then(|en| en.pet_state.as_mut()) else {
        return;
    };
    if pet.play_timer > 0.0 {
        return;
    }
    if pet.params.toggle_owner && pet.owner == Some(player) {
        pet.owner = None;
    } else {
        pet.owner.get_or_insert(player);
    }
    pet.play_timer = pet.params.play_cooldown;
    pet.add(0.0, PLAY_JOY);
    pet.hop = start;
    let (owned, force) = (pet.owner.is_some(), pet.params.play_force);
    ragdoll(world, e, true);
    let limb = world
        .get::<Ragdoll>(e)
        .and_then(|rd| rd.limbs.get(rd.main_limb()?))
        .map(|l| l.body);
    if let (Some(b), Some(mut physics)) = (limb, world.get_resource_mut::<Physics>()) {
        let solver = physics.0.solver_mut();
        if enabled(solver, b) && pose(solver, b).position.is_valid() {
            let v = velocity(solver, b) + Vec2::new(0.0, force);
            warn_err("velocity", solver.set_linear_velocity(b, v));
        }
    }
    sound(world, e, owned, 1.0);
}

/// Gives a pet an owner; other creatures have none.
pub(crate) fn set_owner(world: &mut World, e: Entity, owner: Option<Entity>) {
    if let Some(mut ais) = world.get_resource_mut::<EnemyAis>()
        && let Some(pet) = ais.0.get_mut(&e).and_then(|en| en.pet_state.as_mut())
    {
        pet.owner = owner;
    }
}

/// It has eaten an item up (§7). The controller is out of [`EnemyAis`].
pub(crate) fn ate_item(world: &mut World, e: Entity, en: &mut Enemy, item: Entity) {
    let tags = item_tags(world, item);
    if let Some(pet) = &mut en.pet_state
        && pet.fed(tags.iter().map(String::as_str))
    {
        sound(world, e, true, FED_INTERVAL);
    }
}

/// It has eaten a corpse up (§7).
pub(crate) fn ate_corpse(world: &mut World, e: Entity) {
    let fed = world
        .get_resource_mut::<EnemyAis>()
        .and_then(|mut a| Some(a.0.get_mut(&e)?.pet_state.as_mut()?.fed([CORPSE])))
        == Some(true);
    if fed {
        sound(world, e, true, FED_INTERVAL);
    }
}

/// The character `c`'s AI is after, if it is attacking somebody (§3).
pub(crate) fn attack_target(world: &World, c: Entity) -> Option<Entity> {
    if let Some(en) = world.get_resource::<EnemyAis>().and_then(|a| a.0.get(&c)) {
        return en.selected.filter(|_| aggressive(en.state));
    }
    super::ai::fights(world, c)
}

/// A pet has reason to strike back at `x` (§3).
pub(crate) fn provoked_by(world: &World, e: Entity, en: &Enemy, x: Entity) -> bool {
    if !en.params.attack_when_provoked {
        return false;
    }
    let harm = en.attackers.iter().find(|a| a.0 == x).map_or(0.0, |a| a.1);
    if harm <= 0.0 {
        return false;
    }
    if !teams_friendly(team_of(world, e), team_of(world, x)) {
        return true;
    }
    if super::events::world::is_bot(world, x) {
        return attack_target(world, x) == Some(e);
    }
    harm >= FRIENDLY_PROVOCATION
}

/// Somebody turns on a team: the pets it owns turn on everybody of that
/// team, those that strike back at all (`ai-human.md` §6.8).
pub(crate) fn owner_turns_hostile(world: &mut World, owner: Entity, team: Team) {
    let foes: Vec<Entity> = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&c| team_of(world, c) == team)
        .collect();
    let Some(mut ais) = world.get_resource_mut::<EnemyAis>() else {
        return;
    };
    for en in ais.0.values_mut() {
        let its = en.pet_state.as_ref().and_then(|p| p.owner) == Some(owner);
        if its && en.params.attack_when_provoked {
            for &f in &foes {
                super::ai::enemy::add_attacker(&mut en.attackers, f, ENRAGED);
            }
        }
    }
}

/// `x` and the owner of a pet are fighting (§3).
pub(crate) fn fights_owner(world: &World, owner: Option<Entity>, x: Entity) -> bool {
    let Some(owner) = owner else {
        return false;
    };
    let harmless = world.get::<Character>(x).is_none_or(|c| c.incapacitated)
        || world.get::<Ragdoll>(x).is_some_and(Ragdoll::hands_locked);
    !harmless && (attack_target(world, x) == Some(owner) || attack_target(world, owner) == Some(x))
}

/// The written name of the first name tag a pet carries.
fn tag_name(world: &World, e: Entity) -> Option<String> {
    super::ai::items::inventory_items(world, e)
        .into_iter()
        .find_map(|item| {
            let n = super::effects::component_count(world, item) as u16;
            (0..n).find_map(|k| {
                let t = super::effects::Target::Component(item, k);
                match super::effects::props::read(world, t, "writtenname")? {
                    super::effects::Value::Text(s) if !s.trim().is_empty() => Some(s),
                    _ => None,
                }
            })
        })
}

impl Simulation {
    fn pet_of(&self, id: EntityId) -> Option<&Pet> {
        self.enemy_ai(id)?.pet_state.as_ref()
    }

    /// The state of a pet (`None`: no pet).
    pub fn pet(&self, id: EntityId) -> Option<&Pet> {
        self.pet_of(id)
    }

    /// The state of a pet, to be changed (loading, debug tools).
    pub fn pet_mut(&mut self, id: EntityId) -> Option<&mut Pet> {
        self.enemy_ai_mut(id)?.pet_state.as_mut()
    }

    /// Whom a pet belongs to.
    pub fn pet_owner(&self, id: EntityId) -> Option<EntityId> {
        id_of(self.world(), self.pet_of(id)?.owner?)
    }

    /// Gives a pet an owner.
    pub fn set_pet_owner(&mut self, id: EntityId, owner: Option<EntityId>) {
        let world = self.world_mut();
        let owner = owner.and_then(|o| entity_of(world, o));
        if let Some(e) = entity_of(world, id) {
            set_owner(world, e, owner);
        }
    }

    /// The icon above a pet's head: none for the dead and unconscious.
    pub fn pet_mood(&self, id: EntityId) -> Option<PetMood> {
        let mood = self.pet_of(id)?.mood()?;
        let c = self
            .world()
            .get::<Character>(entity_of(self.world(), id)?)?;
        (c.alive && !c.incapacitated).then_some(mood)
    }

    /// The name on a pet's name tag.
    pub fn pet_name(&self, id: EntityId) -> Option<String> {
        self.pet_of(id)?;
        tag_name(self.world(), entity_of(self.world(), id)?)
    }

    /// `player` can play with the pet `id` now (the hint, §5).
    pub fn can_play_with(&self, id: EntityId, player: EntityId) -> bool {
        let world = self.world();
        entity_of(world, id)
            .zip(entity_of(world, player))
            .is_some_and(|(e, p)| can_play(world, e, p))
    }

    /// `player` plays with the pet `id`.
    pub fn play_with(&mut self, id: EntityId, player: EntityId) {
        let world = self.world_mut();
        if let Some((e, p)) = entity_of(world, id).zip(entity_of(world, player)) {
            play(world, e, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use abyssal_xml::Document;

    use super::*;

    fn pet(xml: &str) -> Pet {
        let doc = Document::parse(xml).unwrap();
        Pet::new(PetParams::read(&doc.root, &mut Vec::new()))
    }

    #[test]
    fn moods_have_an_order() {
        let mut p = pet(r#"<petbehavior unhappythreshold="20" happythreshold="80"/>"#);
        assert_eq!(p.mood(), None);
        p.happiness = 90.0;
        assert_eq!(p.mood(), Some(PetMood::Happy));
        p.happiness = 10.0;
        assert_eq!(p.mood(), Some(PetMood::Sad));
        assert!(p.complains());
        p.hunger = 51.0;
        p.happiness = 90.0;
        assert_eq!(p.mood(), Some(PetMood::Hungry));
        p.params.hide_status_indicators = true;
        assert_eq!(p.mood(), None);
    }

    #[test]
    fn food_is_found_by_its_tag_and_counts_within_bounds() {
        let mut p = pet(
            r#"<petbehavior><eat tag="petfood1" hunger="-60" happiness="5"/>
                <eat tag="dead" hunger="-10" happiness="60"/></petbehavior>"#,
        );
        assert!(!p.fed(["smallitem", "alienblood"]));
        assert_eq!([p.hunger, p.happiness], [50.0, 50.0]);
        assert!(p.fed(["smallitem", "PetFood1"]));
        assert_eq!([p.hunger, p.happiness], [0.0, 55.0]);
        assert!(p.fed([CORPSE]));
        assert_eq!(p.happiness, 100.0);
    }
}
