// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What C# mods ask of the simulation while they are called: the names are those `World.Ask` uses in
//! `compat/src/Game`.

use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::chat::ChatMessageType;
use abyssal_net::error::NetResult;
use abyssal_net::round_scripts::ScriptLine;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::{Character, Ragdoll};
use abyssal_sim::sim::inventory::{Inventories, Kind};
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::scripting::{self, Blast, Property, Put, Target};
use abyssal_sim::sim::water::HullState;
use abyssal_sim::sim::{EntityOrder, SubIndex, ai, info};
use bevy_ecs::prelude::{Entity, World};

use super::gui;
use super::wire::{Value, list};
use super::{Plugins, Spawn};
use crate::facts;
use crate::network::Message;

/// The values of a request.
pub(super) struct Given<'a>(pub &'a [Value]);

impl Given<'_> {
    pub fn get(&self, i: usize) -> &Value {
        const NOTHING: Value = Value::Nothing;
        self.0.get(i).unwrap_or(&NOTHING)
    }
    pub fn number(&self, i: usize) -> f32 {
        self.get(i).number().unwrap_or(0.0) as f32
    }
    pub fn index(&self, i: usize) -> Option<usize> {
        { self.get(i).number() }
            .filter(|n| *n >= 0.0)
            .map(|n| n as usize)
    }
    pub fn text(&self, i: usize) -> &str {
        self.get(i).text()
    }
    /// The thing, if it is still there.
    fn thing(&self, world: &World, i: usize) -> Option<Target> {
        let target = self.get(i).thing()?;
        let there = world.get_entity(target.entity()).is_ok();
        (there && !scripting::removed(world, target)).then_some(target)
    }
    fn entity(&self, world: &World, i: usize) -> Option<Entity> {
        self.thing(world, i).map(Target::entity)
    }
    fn id(&self, world: &World, i: usize) -> Option<EntityId> {
        scripting::id_of(world, self.entity(world, i)?)
    }
    fn limb(&self, world: &World, i: usize) -> Option<(Entity, usize)> {
        match self.thing(world, i)? {
            Target::Limb(e, k) => Some((e, usize::from(k))),
            _ => None,
        }
    }
}

fn property(value: Property) -> Value {
    match value {
        Property::Float(v) => v.into(),
        Property::Int(v) => v.into(),
        Property::Bool(v) => v.into(),
        Property::Text(v) => v.into(),
        Property::Vec2(v) => v.into(),
        Property::Color(v) => v.map(Value::from).to_vec().into(),
        Property::Null => Value::Nothing,
    }
}

fn character(e: Entity) -> Value {
    Target::Character(e).into()
}

/// The kind of thing an entity is.
fn thing_of(world: &World, e: Entity) -> Value {
    if facts::is_character(world, e) {
        character(e)
    } else if world.get::<HullState>(e).is_some() {
        Target::Hull(e).into()
    } else {
        Target::Item(e).into()
    }
}

fn submarine_of(world: &World, thing: Target) -> Option<usize> {
    let hull = |e: Entity| Some(world.get::<HullState>(e)?.sub);
    match thing {
        Target::Hull(e) => hull(e),
        thing => { scripting::hull_of(world, thing.entity()).and_then(hull) }
            .or_else(|| world.get::<SubIndex>(thing.entity()).map(|s| s.0)),
    }
}

/// The afflictions of a character as C# reads them: (number, prefab, strength, part of the body or −1).
pub(super) fn afflictions(world: &World, e: Entity) -> Value {
    { ills(world, e) }
        .map(|(id, prefab, strength, limb)| {
            let limb = limb.map_or(-1.0, |l| l as f64);
            list![id as f64, prefab, strength, limb]
        })
        .collect()
}

/// The same as plain numbers.
pub(super) fn ills(world: &World, e: Entity) -> impl Iterator<Item = super::Ill> {
    let health = world.get::<Character>(e).and_then(|c| {
        let healths = world.get_resource::<abyssal_sim::sim::characters::health::Healths>()?;
        healths.0.get(&c.id)
    });
    { health.into_iter().flat_map(|h| h.afflictions()) }
        .map(|(a, limb)| (a.id, a.prefab, a.strength, limb))
}

fn character_is(world: &World, e: Entity, what: &str) -> bool {
    let Some(c) = world.get::<Character>(e) else {
        return false;
    };
    let player = c.input.is_some();
    match what {
        "player" => player,
        "bot" => {
            !player && facts::is_character(world, e) && c.species.eq_ignore_ascii_case("human")
        }
        "in_water" => world.get::<Ragdoll>(e).is_some_and(|r| r.in_water),
        "unconscious" => scripting::helpless(world, e).0,
        "incapacitated" => scripting::helpless(world, e).1 || !c.alive,
        // Not told apart yet.
        _ => matches!(
            scripting::read(world, Target::Character(e), what),
            Some(Property::Bool(true))
        ),
    }
}

/// Answers a request; `None`: nobody knows it.
pub(super) fn answer(world: &mut World, what: &str, v: &Given<'_>) -> Option<Value> {
    if let Some(what) = what.strip_prefix("gui.") {
        return gui::answer(world, what, v);
    }
    if let Some(value) = look(world, what, v) {
        return Some(value);
    }
    let done = act(world, what, v)?;
    Some(done.unwrap_or_default())
}

/// What only looks. The outer `None`: it is none of these.
fn look(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    let thing = || v.thing(world, 0);
    let entity = || v.entity(world, 0);
    let limb = || v.limb(world, 0);
    let pose = || limb().and_then(|(e, k)| scripting::limb_pose(world, e, k));
    let plugins = world.get_resource::<Plugins>()?;
    Some(match what {
        // --- all things ---
        "entity.id" => { entity().and_then(|e| scripting::id_of(world, e)) }
            .map_or(0.0, |id| f64::from(id.0))
            .into(),
        "entity.find" => { facts::entity_of(world, EntityId(v.number(0) as u16)) }
            .map(|e| thing_of(world, e))
            .unwrap_or_default(),
        "position" => { thing().and_then(|t| scripting::world_position(world, t)) }.into(),
        "submarine" => { thing().and_then(|t| submarine_of(world, t)) }.into(),
        "submarine.position" => {
            let sub = v.index(0)?;
            abyssal_sim::sim::weapons::sub_origin(world, sub).into()
        }
        "get" => { thing().and_then(|t| scripting::read(world, t, v.text(1))) }
            .map(property)
            .unwrap_or_default(),
        "name" => match thing() {
            Some(Target::Character(e)) => facts::character_name(world, e).into(),
            Some(t) => { scripting::read(world, t, "name") }
                .map(property)
                .unwrap_or_default(),
            None => "".into(),
        },
        "identifier" => match thing() {
            Some(Target::Character(e)) => { world.get::<Character>(e) }
                .map(|c| c.species.as_str())
                .into(),
            Some(Target::Item(e)) => { facts::item_prefab(world, e) }
                .map(|p| p.identifier.as_str())
                .into(),
            _ => Value::Nothing,
        },
        // --- characters ---
        "controlled" => {
            let order = world.get_resource::<EntityOrder>()?;
            let mine = { order.characters.iter() }.find(|e| {
                world
                    .get::<Character>(**e)
                    .is_some_and(|c| c.input.is_some())
            });
            { mine.filter(|_| !plugins.settings.server) }
                .map(|e| character(*e))
                .unwrap_or_default()
        }
        "character.is" => entity()
            .is_some_and(|e| character_is(world, e, v.text(1)))
            .into(),
        "character.of_outpost" => { world.get::<abyssal_sim::sim::npcs::OutpostNpc>(entity()?) }
            .is_some()
            .into(),
        "character.cause_of_death" => cause_of_death(world, entity()?),
        "character.last_attacker" => { scripting::last_attacker(world, entity()?) }
            .map(|e| thing_of(world, e))
            .unwrap_or_default(),
        "character.holds" => { scripting::held_character(world, entity()?) }
            .map(character)
            .unwrap_or_default(),
        "character.held_by" => { scripting::holder_of(world, entity()?) }
            .map(character)
            .unwrap_or_default(),
        "character.flag" => entity()
            .is_some_and(|e| scripting::has_flag(world, e, v.text(1)))
            .into(),
        "character.talent" => {
            { entity().is_some_and(|e| scripting::has_talent(world, e, v.text(1))) }.into()
        }
        "character.visible_hulls" => {
            let hulls = scripting::visible_hulls(world, entity()?).into_iter();
            hulls.map(|e| Target::Hull(e).into()).collect()
        }
        "character.movement" => { world.get::<Ragdoll>(entity()?) }
            .map(|r| [r.target_movement.x, r.target_movement.y])
            .into(),
        "character.reaches" => reaches(world, v).into(),
        "info.there" => entity()
            .is_some_and(|e| info::info_of(world, e).is_some())
            .into(),
        "job" => {
            let info = info::info_of(world, entity()?);
            info.and_then(|i| i.job.as_ref())
                .map(|j| j.identifier())
                .into()
        }
        "skill" | "skill.base" => entity()
            .map_or(0.0, |e| scripting::skill(world, e, v.text(1)))
            .into(),
        // --- health ---
        "afflictions" => afflictions(world, entity()?),
        "resistance" => {
            let (e, prefab) = (entity()?, v.index(1)?);
            let limb = scripting::limb_of_kind(world, e, v.number(2) as i32);
            scripting::resistance(world, e, prefab, limb).into()
        }
        "health.window" => Value::Nothing,
        "limbs" => {
            let e = entity()?;
            let count = world.get::<Ragdoll>(e).map_or(0, |r| r.limbs.len());
            (0..count as u16)
                .map(|k| Target::Limb(e, k).into())
                .collect()
        }
        "joints" => {
            let e = entity()?;
            let limb = |k: usize| Target::Limb(e, k as u16);
            let joints = scripting::joints(world, e).into_iter();
            joints.map(|(a, b)| list![limb(a), limb(b)]).collect()
        }
        "limb.type" => {
            let (e, k) = limb()?;
            { world.get::<Ragdoll>(e).and_then(|r| r.limbs.get(k)) }
                .map(|l| l.limb_type as i32)
                .into()
        }
        "limb.health" => limb()
            .and_then(|(e, k)| scripting::limb_health(world, e, k))
            .into(),
        "limb.severed" => limb()
            .is_some_and(|(e, k)| scripting::is_severed(world, e, k))
            .into(),
        "body.position" => pose().map(|p| p.position).into(),
        "body.velocity" => pose().map(|p| p.velocity).into(),
        "body.rotation" => pose().map(|p| p.rotation).into(),
        // --- items ---
        "item.prefab" => {
            let e = entity()?;
            world
                .get::<abyssal_sim::sim::components::ItemRef>(e)
                .map(|r| r.prefab)
                .into()
        }
        "item.tags" => entity()
            .map(|e| ai::items::item_tags(world, e).join(","))
            .into(),
        "item.has_tag" => entity()
            .is_some_and(|e| ai::items::has_tag(world, e, v.text(1)))
            .into(),
        "item.holder" => {
            let inventories = world.get_resource::<Inventories>()?;
            let id = v.id(world, 0)?;
            let holder = { inventories.owning_character_inventory(id) }
                .and_then(|i| inventories.get(i)?.owner_character())
                .or_else(|| inventories.container_of(id));
            { holder.and_then(|h| facts::entity_of(world, h)) }
                .map(|e| thing_of(world, e))
                .unwrap_or_default()
        }
        "item.root" => {
            let inventories = world.get_resource::<Inventories>()?;
            let id = v.id(world, 0)?;
            let holder = { inventories.owning_character_inventory(id) }
                .and_then(|i| inventories.get(i)?.owner_character())
                .or_else(|| inventories.root_container(id));
            { holder.and_then(|h| facts::entity_of(world, h)) }
                .map(|e| thing_of(world, e))
                .unwrap_or_default()
        }
        "item.stuck" => {
            let id = scripting::id_of(world, entity()?)?;
            scripting::stuck_in_hand(world, id).into()
        }
        "components" => {
            let e = entity()?;
            let all = facts::components(world, e).into_iter();
            all.map(|k| Target::Component(e, k).into()).collect()
        }
        "component.name" => match thing() {
            Some(Target::Component(e, k)) => scripting::component_name(world, e, k).into(),
            _ => Value::Nothing,
        },
        "component.picker" | "component.user" => {
            // Whoever carries it uses it.
            let inventories = world.get_resource::<Inventories>()?;
            let carrier = { v.id(world, 0) }
                .and_then(|id| inventories.owning_character_inventory(id))
                .and_then(|i| inventories.get(i)?.owner_character());
            { carrier.and_then(|c| facts::entity_of(world, c)) }
                .map(character)
                .unwrap_or_default()
        }
        "component.modifiers" => match thing() {
            Some(Target::Component(e, k)) => {
                { scripting::damage_modifiers(world, e, k).into_iter() }
                    .map(|m| {
                        let (ids, types) = (&m.written_identifiers, &m.written_types);
                        list![m.damage_multiplier, ids.join(","), types.join(",")]
                    })
                    .collect()
            }
            _ => Value::Nothing,
        },
        "prefab.element" => {
            let prefabs = world.get_resource::<RuntimePrefabs>()?;
            prefabs
                .0
                .get(v.index(0)?)
                .map(|p| super::element::of_prefab(p))
                .into()
        }
        // --- inventories ---
        "inventory.there" => {
            let owned = |id| Some(!world.get_resource::<Inventories>()?.owned_by(id).is_empty());
            v.id(world, 0).and_then(owned).into()
        }
        "inventory.items" => {
            let items = v
                .id(world, 0)
                .map_or_else(Vec::new, |id| facts::items_in(world, id));
            items.into_iter().map(|e| Target::Item(e).into()).collect()
        }
        "inventory.at" => {
            let slot = v
                .index(1)
                .and_then(|slot| stack(world, v.id(world, 0)?, slot));
            slot.and_then(|s| s.first().copied())
                .map(Target::Item)
                .into()
        }
        "inventory.index" => {
            let (owner, item) = (v.id(world, 0)?, v.entity(world, 1));
            let slots = (0..256).map_while(|slot| stack(world, owner, slot));
            let found = slots
                .enumerate()
                .find(|(_, s)| item.is_some_and(|i| s.contains(&i)));
            found.map_or(-1.0, |(i, _)| i as f64).into()
        }
        "inventory.full" => {
            v.id(world, 0)
                .is_none_or(|id| scripting::is_full(world, id, v.get(1).is_true()))
        }
        .into(),
        "inventory.slots" => {
            let inventories = world.get_resource::<Inventories>()?;
            let first = v
                .id(world, 0)
                .and_then(|id| inventories.owned_by(id).first().copied());
            let types = first.and_then(|i| match &inventories.get(i)?.kind {
                Kind::Character(c) => Some(c.types.clone()),
                Kind::Item(_) => None,
            });
            { types.unwrap_or_default().into_iter() }
                .map(Value::from)
                .collect()
        }
        "inventory.fits" => {
            let owner = scripting::id_of(world, entity()?)?;
            let item = scripting::id_of(world, v.entity(world, 1)?)?;
            scripting::fits(world, owner, item, v.index(2)?).into()
        }
        // --- the round ---
        "text" => plugins
            .settings
            .texts
            .as_ref()
            .and_then(|t| t(v.text(0)))
            .into(),
        "folder.shared" => {
            let shared = plugins.settings.data.join(crate::SHARED);
            shared.to_string_lossy().as_ref().into()
        }
        "game.paused" => plugins.paused.into(),
        "game.running" => true.into(),
        "level.there" => scripting::depth(world, 0.0).is_some().into(),
        "level.depth" => scripting::depth(world, v.number(0)).unwrap_or(0.0).into(),
        "message.read" => read_message(plugins, v),
        _ => return None,
    })
}

/// The items in a slot; `None`: there is no such slot.
fn stack(world: &World, owner: EntityId, slot: usize) -> Option<Vec<Entity>> {
    let inventories = world.get_resource::<Inventories>()?;
    let first = inventories.owned_by(owner).first()?;
    let items = inventories.get(*first)?.slots.get(slot)?;
    Some(
        items
            .iter()
            .filter_map(|i| facts::entity_of(world, *i))
            .collect(),
    )
}

fn cause_of_death(world: &World, e: Entity) -> Value {
    let cause = || {
        let id = world.get::<Character>(e)?.id;
        let healths = world.get_resource::<abyssal_sim::sim::characters::health::Healths>()?;
        healths.0.get(&id)?.cause_of_death.clone()
    };
    cause().map_or(Value::Nothing, |c| list![c.kind as i32, c.affliction])
}

/// Whether two characters are near enough to each other: (who, whom, distance or −1 for any, …).
fn reaches(world: &World, v: &Given<'_>) -> bool {
    let at = |i: usize| scripting::world_position(world, v.thing(world, i)?);
    let (Some(a), Some(b)) = (at(0), at(1)) else {
        return false;
    };
    let most = v.number(2);
    most < 0.0 || (a[0] - b[0]).hypot(a[1] - b[1]) <= most
}

/// What changes something. The outer `None`: nobody knows it.
fn act(world: &mut World, what: &str, v: &Given<'_>) -> Option<Option<Value>> {
    let entity = v.entity(world, 0);
    let id = v.id(world, 0);
    let limb = v.limb(world, 0);
    let mut plugins = world.get_resource_mut::<Plugins>()?;
    let done = |did: bool| Some(Value::Flag(did));
    Some(match what {
        // --- words ---
        "log" => {
            plugins.write(v.text(0).to_owned(), v.get(1).is_true());
            None
        }
        "chat" => {
            let color = match v.get(3).list() {
                [r, g, b, a] => Some([r, g, b, a].map(|c| c.number().unwrap_or(0.0) as u8)),
                _ => None,
            };
            let kind = ChatMessageType::from_i32(v.number(2) as i32);
            plugins.network.wishes.lines.push(ScriptLine {
                sender: v.text(0).to_owned(),
                text: v.text(1).to_owned(),
                kind: kind.unwrap_or(ChatMessageType::Default),
                color,
                to: v.get(4).number().map(|n| n as u8),
            });
            None
        }
        "client.command" => {
            plugins.network.wishes.commands.push(v.text(0).to_owned());
            None
        }
        "client.control" => {
            let character = v.id(world, 1);
            let mut plugins = world.get_resource_mut::<Plugins>()?;
            plugins
                .network
                .wishes
                .control
                .push((v.number(0) as u8, character));
            None
        }
        // --- messages ---
        "message.new" => {
            plugins.messages.push(Message::new(v.text(0)));
            Some((plugins.messages.len() - 1).into())
        }
        "message.write" => {
            let message = plugins.messages.get(v.index(0)?).cloned();
            message.and_then(|m| m.write(|w| write_message(w, v.text(1), v.get(2))));
            None
        }
        "message.listen" => {
            plugins.network.listen(v.text(0), ());
            None
        }
        "message.send" => {
            let message = plugins.messages.get(v.index(0)?).cloned();
            let to = v.get(1).number().map(|n| n as u8);
            { message }.and_then(|m| done(plugins.network.send(&m, to, v.get(2).is_true())))
        }
        // --- things ---
        "spawn" => {
            let put = match v.get(1) {
                Value::Point(at) => Some(Put::At(*at)),
                _ => v.id(world, 1).map(Put::Into),
            };
            let (prefab, put) = (v.index(0)?, put?);
            let mut plugins = world.get_resource_mut::<Plugins>()?;
            plugins.spawns.push(Spawn {
                prefab,
                put,
                condition: v.get(2).number().map(|n| n as f32),
                quality: v.get(3).number().map(|n| n as i32),
                later: v.get(4).number(),
            });
            None
        }
        "remove" | "remove.later" => {
            plugins.removals.extend(entity);
            None
        }
        "set" => {
            let (thing, name) = (v.thing(world, 0), v.text(1).to_lowercase());
            thing.and_then(|t| done(set(world, t, &name, v.get(2))))
        }
        "team" => {
            let team = match v.number(1) as i32 {
                1 => abyssal_content::jobs::Team::Team1,
                2 => abyssal_content::jobs::Team::Team2,
                3 => abyssal_content::jobs::Team::FriendlyNpc,
                _ => abyssal_content::jobs::Team::None,
            };
            scripting::set_team(world, entity?, team);
            None
        }
        "say" => {
            let e = entity?;
            scripting::say(world, e, v.text(1), v.number(2), v.text(3), v.number(4));
            None
        }
        "kill" => {
            scripting::kill(world, entity?);
            None
        }
        "character.revive" => {
            scripting::revive(world, entity?, v.get(1).is_true());
            None
        }
        "character.stun" => {
            scripting::set_stun(world, entity?, v.number(1), v.get(2).is_true());
            None
        }
        "character.hold" => {
            let whom = v.entity(world, 1);
            scripting::hold(world, entity?, whom);
            None
        }
        "character.add_attacker" => {
            let attacker = v.entity(world, 1);
            scripting::add_attacker(world, entity?, attacker?, v.number(2));
            None
        }
        "character.set_all_damage" => {
            let e = entity?;
            for (name, amount) in [("internaldamage", 1), ("bleeding", 2), ("burn", 3)] {
                if let Some(prefab) = facts::affliction_named(world, name) {
                    scripting::apply_affliction(world, e, prefab, v.number(amount), None, false);
                }
            }
            None
        }
        // The bots see it themselves once damage is done.
        "ai.attacked" | "health.recalculate" => None,
        "skill.raise" => {
            info::skills::increase_skill_level(world, entity?, v.text(1), v.number(2), false);
            None
        }
        // --- health ---
        "affliction.set" => {
            let number = v.get(1).number()? as u64;
            scripting::set_affliction_strength(world, entity?, number, v.number(2));
            None
        }
        "afflict" => {
            let limb = v
                .limb(world, 3)
                .and_then(|(e, k)| scripting::limb_health(world, e, k));
            let (e, prefab) = (entity?, v.index(1)?);
            let stacks = v.get(4).is_true();
            scripting::apply_affliction(world, e, prefab, v.number(2), limb, stacks);
            None
        }
        "relieve" => {
            let limb = v.limb(world, 3).map(|(_, k)| k);
            scripting::reduce_affliction(world, entity?, Some(v.text(1)), v.number(2), limb);
            None
        }
        "limb.sever" => limb.and_then(|(e, k)| done(scripting::sever_limb(world, e, k))),
        "body.place" => {
            let place = v.get(1).point().map(|at| (at, v.number(2)));
            let ((e, k), place) = (limb?, place?);
            done(scripting::place_limb(world, e, k, Some(place)))
        }
        "body.stop" => limb.and_then(|(e, k)| done(scripting::place_limb(world, e, k, None))),
        // --- items ---
        "item.set_tags" => {
            scripting::set_tags(world, entity?, v.text(1));
            None
        }
        "item.add_tag" => {
            scripting::add_tag(world, entity?, v.text(1));
            None
        }
        "item.drop" => {
            let dropper = v.id(world, 1);
            scripting::drop_item(world, id?, dropper);
            None
        }
        "item.signal" => done(scripting::send_signal(world, id?, v.text(1), v.text(2))),
        "prefab.stack" => {
            let [every, character, holdable] = [1, 2, 3].map(|i| v.number(i) as i32);
            scripting::set_stack_size(world, v.index(0)?, every, character, holdable);
            None
        }
        "inventory.put" => {
            let (item, user) = (v.id(world, 1)?, v.id(world, 3));
            done(scripting::put_in(world, id?, item, v.index(2), user))
        }
        "explode" => {
            let blast = Blast {
                range: v.number(1),
                force: v.number(2),
                damage: v.number(3),
                structure_damage: v.number(4),
                item_damage: v.number(5),
                emp: v.number(6),
                flora: v.number(7),
            };
            scripting::explode(world, v.get(0).point()?, &blast);
            None
        }
        _ => return None,
    })
}

fn set(world: &mut World, thing: Target, name: &str, value: &Value) -> bool {
    let new = match value {
        Value::Flag(v) => Property::Bool(*v),
        Value::Text(v) => Property::Text(v.clone()),
        Value::Point(v) => Property::Vec2(*v),
        Value::Number(v) => match scripting::read(world, thing, name) {
            Some(Property::Int(_)) => Property::Int(*v as i32),
            _ => Property::Float(*v as f32),
        },
        _ => return false,
    };
    scripting::write(world, thing, name, new)
}

fn write_message(w: &mut BitWriter, kind: &str, value: &Value) {
    let number = value.number().unwrap_or(0.0);
    match kind {
        "Boolean" => w.write_bool(value.is_true()),
        "Byte" => w.write_byte(number as u8),
        "UInt16" => w.write_u16(number as u16),
        "Int32" => w.write_i32(number as i32),
        "UInt32" => w.write_u32(number as u32),
        "Double" => w.write_f64(number),
        "String" => w.write_string(value.text()),
        _ => w.write_f32(number as f32),
    }
}

fn read_message(plugins: &Plugins, v: &Given<'_>) -> Value {
    let read = |r: &mut BitReader<'_>| -> NetResult<Value> {
        Ok(match v.text(1) {
            "Boolean" => r.read_bool()?.into(),
            "Byte" => r.read_byte()?.into(),
            "UInt16" => r.read_u16()?.into(),
            "Int32" => r.read_i32()?.into(),
            "UInt32" => r.read_u32()?.into(),
            "Double" => r.read_f64()?.into(),
            "String" => r.read_string()?.into(),
            _ => r.read_f32()?.into(),
        })
    };
    let message = v.index(0).and_then(|i| plugins.messages.get(i));
    // What is not there any more reads as nothing.
    message
        .and_then(|m| m.read(read))
        .and_then(Result::ok)
        .unwrap_or_default()
}
