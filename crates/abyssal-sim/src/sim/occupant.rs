// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The item that stands for somebody who was put into a machine
//! (`LinkedControllerCharacterComponent`): it goes when the person is gone,
//! and what a deconstructor does to it happens to the person.
//!
//! Rules: `docs/specs/fabricators.md` §4.9.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefab;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_content::status_effects::ActionType;
use abyssal_xml::Element;
use abyssal_xml::values::{parse_f32, parse_serialized_bool};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::health::{CauseOfDeath, CauseOfDeathType, Healths};
use super::characters::{Character, Ragdoll, remove_entity};
use super::effects::{ApplyArgs, Target};
use super::{EntityIndex, EntityOrder, GameId, ItemRef, Simulation, Unsynced};
use crate::EntityId;

const COMPONENT: &str = "linkedcontrollercharactercomponent";
/// How long somebody is still there after the machine is done, for the
/// items that appear on them (s).
// Matches original behaviour: `fabricators.md` §4.9.
const LAST_MOMENT: f32 = 0.1;

/// A picture for one species or group of species.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// `speciesname`, lower case.
    pub species: String,
    /// `speciesgroup`, lower case.
    pub group: String,
    /// The `<Sprite>` element.
    pub sprite: Option<Element>,
}

/// The component of an item prefab.
#[derive(Debug, Clone, PartialEq)]
struct Def {
    component: usize,
    /// `MaxDeconstructTimeMultiplier`: missing limbs save no more time.
    least_time: f32,
    /// `RemoveItemIfCharacterNull`.
    goes_with_character: bool,
    pictures: Vec<Picture>,
}

impl Def {
    fn of(prefab: &ItemPrefab) -> Option<Arc<Self>> {
        let mut all = prefab.components.iter();
        let component = all.position(|c| c.name.eq_ignore_ascii_case(COMPONENT))?;
        let el = &prefab.components[component].element;
        let lower = |c: &Element, n: &str| c.attr(n).unwrap_or("").trim().to_lowercase();
        Some(Arc::new(Self {
            component,
            least_time: el
                .attr("maxdeconstructtimemultiplier")
                .and_then(|v| parse_f32(v).ok())
                .unwrap_or(0.5),
            goes_with_character: el
                .attr("removeitemifcharacternull")
                .is_none_or(parse_serialized_bool),
            pictures: el
                .children
                .iter()
                .filter(|c| c.is("spriteoverride"))
                .map(|c| Picture {
                    species: lower(c, "speciesname"),
                    group: lower(c, "speciesgroup"),
                    sprite: c.child("Sprite").cloned(),
                })
                .collect(),
        }))
    }
}

/// An item that stands for somebody.
#[derive(Component, Debug, Clone)]
pub struct Occupant {
    def: Arc<Def>,
    character: Option<Entity>,
    /// The time to take it apart is multiplied by this.
    time: f32,
}

/// What a character's params say about being taken apart.
#[derive(Component, Debug, Clone, PartialEq)]
pub(crate) struct Traits {
    /// `deconstructtimemultiplier`.
    time: f32,
    group: String,
}

/// Somebody whose end is near: the character, the machine that did it, the
/// output for what they carried, the time left.
#[derive(Debug, Clone, Copy)]
struct Leaving {
    character: Entity,
    machine: Entity,
    left: f32,
}

#[derive(Resource, Default)]
struct Occupants {
    defs: Vec<Option<Arc<Def>>>,
    items: Vec<Entity>,
    leaving: Vec<Leaving>,
}

/// Reads the components and prepares the loaded items.
pub(crate) fn build(world: &mut World, prefabs: &MapPrefabs) {
    world.insert_resource(Occupants {
        defs: prefabs.items.iter().map(|p| Def::of(p)).collect(),
        ..Occupants::default()
    });
    for e in world.resource::<EntityOrder>().items.clone() {
        if let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) {
            item_loaded(world, e, prefab);
        }
    }
}

/// A new item may stand for somebody; nobody yet.
pub(crate) fn item_loaded(world: &mut World, e: Entity, prefab: usize) {
    let Some(mut all) = world.get_resource_mut::<Occupants>() else {
        return;
    };
    let Some(def) = all.defs.get(prefab).cloned().flatten() else {
        return;
    };
    all.items.push(e);
    world.entity_mut(e).insert(Occupant {
        def,
        character: None,
        time: 1.0,
    });
}

/// Remembers what matters here about a new character.
pub(crate) fn on_spawn(world: &mut World, e: Entity, prefab: &CharacterPrefab) {
    let time = prefab.element.attr("deconstructtimemultiplier");
    world.entity_mut(e).insert(Traits {
        time: time.and_then(|v| parse_f32(v).ok()).unwrap_or(1.0),
        group: prefab.params.group.to_lowercase(),
    });
}

/// The item stands for this character from now on.
pub(crate) fn link(world: &mut World, item: Entity, character: Entity) {
    let limbs = world.get::<Ragdoll>(character).map(|rd| {
        let whole = rd.limbs.iter().filter(|l| !l.severed).count();
        whole as f32 / rd.limbs.len().max(1) as f32
    });
    let own = world.get::<Traits>(character).map_or(1.0, |t| t.time);
    if let Some(mut o) = world.get_mut::<Occupant>(item) {
        o.time = o.def.least_time.max(limbs.unwrap_or(1.0)) * own;
        o.character = Some(character);
    }
}

/// The item stands for nobody any more.
pub(crate) fn unlink(world: &mut World, item: Entity) {
    if let Some(mut o) = world.get_mut::<Occupant>(item) {
        o.character = None;
        o.time = 1.0;
    }
}

fn is_there(world: &World, character: Entity) -> bool {
    world
        .get::<Character>(character)
        .is_some_and(|c| !c.removed)
}

/// The character an item stands for, while it exists.
pub(crate) fn of(world: &World, item: Entity) -> Option<Entity> {
    let c = world.get::<Occupant>(item)?.character?;
    is_there(world, c).then_some(c)
}

/// What the time to take an item apart is multiplied by.
pub(crate) fn time_multiplier(world: &World, item: Entity) -> f32 {
    world.get::<Occupant>(item).map_or(1.0, |o| o.time)
}

/// `DoesBleed` of the component, for conditions.
pub(crate) fn does_bleed(world: &World, item: Entity, component: usize) -> Option<bool> {
    let o = world.get::<Occupant>(item)?;
    if o.def.component != component {
        return None;
    }
    let health = of(world, item)
        .and_then(|c| world.get::<GameId>(c))
        .and_then(|id| world.get_resource::<Healths>()?.0.get(&id.0));
    Some(health.is_some_and(|h| h.params.does_bleed))
}

/// Items of people who are gone go too; those whom a machine finished die.
pub(crate) fn update(world: &mut World) {
    let Some(mut all) = world.get_resource_mut::<Occupants>() else {
        return;
    };
    let items = std::mem::take(&mut all.items);
    let mut leaving = std::mem::take(&mut all.leaving);
    let mut kept = Vec::new();
    for e in items {
        let Some(o) = world.get::<Occupant>(e) else {
            continue;
        };
        if o.def.goes_with_character && of(world, e).is_none() {
            super::weapons::spawn::remove_item(world, e);
        } else {
            kept.push(e);
        }
    }
    leaving.retain_mut(|l| {
        l.left -= super::clock::STEP as f32;
        if l.left > 0.0 {
            return is_there(world, l.character);
        }
        if is_there(world, l.character) {
            finish(world, l.machine, l.character);
        }
        false
    });
    if let Some(mut all) = world.get_resource_mut::<Occupants>() {
        all.items.append(&mut kept);
        all.leaving.append(&mut leaving);
    }
}

/// The end: what appeared on them goes into the output, and they are gone.
fn finish(world: &mut World, machine: Entity, character: Entity) {
    super::fabricators::run::empty_pockets(world, machine, character);
    super::characters::health::with_healths(world, &[character], |hc, _, _, _, _| {
        let cause = CauseOfDeath {
            kind: CauseOfDeathType::Unknown,
            affliction: None,
            killer: None,
        };
        hc.health.kill(hc.reg, cause, hc.out);
    });
    remove_entity(world, character);
}

/// Effects of taking an item apart (§4.9): of the machine, of the item, and
/// of the person it stands for, one of whose limbs is hit.
pub(crate) fn deconstruction_effects(
    world: &mut World,
    machine: Entity,
    item: Entity,
    user: Option<EntityId>,
    action: ActionType,
    dt: f32,
) {
    let character = of(world, item);
    let limb = character.and_then(|c| {
        let limbs = world.get::<Ragdoll>(c)?.limbs.len();
        let mut rng = world.resource_mut::<Unsynced>();
        let k = abyssal_core::random::random_index(&mut rng.0, limbs)?;
        Some(Target::Limb(c, u16::try_from(k).ok()?))
    });
    let args = ApplyArgs {
        character,
        limb,
        user,
        ..ApplyArgs::new(dt)
    };
    let on_machine = ApplyArgs {
        use_target: Some(Target::Item(item)),
        ..args
    };
    super::effects::apply_item_effects(world, machine, action, &on_machine);
    super::effects::apply_item_effects(world, item, action, &args);
    let Some(c) = character else {
        return;
    };
    let done = action == ActionType::OnDeconstructed;
    if done {
        // Room for what the effects put there.
        super::fabricators::run::empty_pockets(world, machine, c);
    }
    super::effects::triggers::character_action(world, c, action, dt);
    if done && let Some(mut all) = world.get_resource_mut::<Occupants>() {
        all.leaving.push(Leaving {
            character: c,
            machine,
            left: LAST_MOMENT,
        });
    }
}

impl Simulation {
    /// The character an item in a machine stands for.
    pub fn occupant(&self, item: EntityId) -> Option<EntityId> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        let c = of(self.world(), e)?;
        self.world().get::<GameId>(c).map(|g| g.0)
    }

    /// The picture of an item that stands for somebody; `None`: its own.
    pub fn occupant_picture(&self, item: EntityId) -> Option<Element> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        let c = of(world, e)?;
        let species = world.get::<Character>(c)?.species.to_lowercase();
        let group = world.get::<Traits>(c).map_or("", |t| t.group.as_str());
        let pictures = &world.get::<Occupant>(e)?.def.pictures;
        let own = pictures.iter().find(|p| p.species == species);
        let of_group = || {
            let mut all = pictures.iter();
            all.find(|p| !group.is_empty() && p.group == group)
        };
        own.or_else(of_group)?.sprite.clone()
    }
}
