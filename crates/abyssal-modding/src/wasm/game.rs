// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `game` of `wit/abyssal-mod.wit`: what a Rust mod can ask and wish.

use std::sync::Arc;

use abyssal_net::round_scripts::{ScriptClient, ScriptPost};
use abyssal_sim::sim::characters::{Character, Ragdoll};
use abyssal_sim::sim::scripting::{self, Property, Target};
use abyssal_sim::sim::{EntityOrder, ai};
use bevy_ecs::prelude::{Entity, World};
use wasmtime::StoreLimits;

use super::commands::{Command, Spot, Wanted};
use super::interface::abyssal::modding::game::Host;
use super::interface::abyssal::modding::types::{
    self, Destination, Level, Moment, Player, Point, Strength, Thing, ThingKind, Value,
};
use super::{Shared, copies};
use crate::facts;
use crate::registry::When;

/// The most changes one call may ask for.
const MOST_COMMANDS: usize = 100_000;
/// The most lines one call may write.
const MOST_LINES: usize = 1000;

/// What a module's store holds beside its memory.
pub struct State {
    pub limits: StoreLimits,
    pub shared: Arc<Shared>,
    /// The world, for the time of a call.
    pub world: Option<Arc<World>>,
    pub clients: Arc<Vec<ScriptClient>>,
    /// It is being started: it may listen now.
    pub starting: bool,
    /// It is a copy that does a part of the work.
    pub copy: bool,
    pub asked: Asked,
}

/// What a call has asked for.
#[derive(Debug, Default)]
pub struct Asked {
    pub commands: Vec<Command>,
    pub lines: Vec<(Level, String)>,
    pub events: Vec<String>,
    pub patches: Vec<(String, String, When)>,
    pub messages: Vec<String>,
    pub posts: Vec<ScriptPost>,
}

impl State {
    fn command(&mut self, command: Command) {
        if self.asked.commands.len() < MOST_COMMANDS {
            self.asked.commands.push(command);
        }
    }

    fn look<R>(&self, act: impl FnOnce(&World) -> Option<R>) -> Option<R> {
        act(self.world.as_deref()?)
    }
}

// --- things ---

pub fn to_thing(target: Target) -> Thing {
    let (kind, part) = match target {
        Target::Item(_) => (ThingKind::Item, 0),
        Target::Component(_, k) => (ThingKind::Component, k),
        Target::Character(_) => (ThingKind::Character, 0),
        Target::Limb(_, k) => (ThingKind::Limb, k),
        Target::Hull(_) => (ThingKind::Hull, 0),
        Target::Structure(_) => (ThingKind::Structure, 0),
    };
    Thing {
        kind,
        id: target.entity().to_bits(),
        part,
    }
}

/// What a mod means; `None`: its number is none.
pub fn to_target(thing: Thing) -> Option<Target> {
    let e = Entity::try_from_bits(thing.id)?;
    Some(match thing.kind {
        ThingKind::Item => Target::Item(e),
        ThingKind::Component => Target::Component(e, thing.part),
        ThingKind::Character => Target::Character(e),
        ThingKind::Limb => Target::Limb(e, thing.part),
        ThingKind::Hull => Target::Hull(e),
        ThingKind::Structure => Target::Structure(e),
    })
}

/// The thing if it is still there.
fn there(world: &World, thing: Thing) -> Option<Target> {
    let target = to_target(thing)?;
    let e = target.entity();
    let right = world.get_entity(e).is_ok()
        && match target {
            Target::Item(_) => facts::item_prefab(world, e).is_some(),
            Target::Component(_, k) => scripting::component_name(world, e, k).is_some(),
            Target::Character(_) => facts::is_character(world, e),
            Target::Limb(_, k) => {
                { world.get::<Ragdoll>(e) }.is_some_and(|r| usize::from(k) < r.limbs.len())
            }
            Target::Hull(_) | Target::Structure(_) => true,
        };
    (right && !scripting::removed(world, target)).then_some(target)
}

fn point([x, y]: [f32; 2]) -> Point {
    Point { x, y }
}

fn from_property(value: Property) -> Value {
    match value {
        Property::Float(v) => Value::Number(f64::from(v)),
        Property::Int(v) => Value::Number(f64::from(v)),
        Property::Bool(v) => Value::Flag(v),
        Property::Text(v) => Value::Text(v),
        Property::Vec2(v) => Value::At(point(v)),
        Property::Color([r, g, b, a]) => Value::Text(format!("{r},{g},{b},{a}")),
        Property::Null => Value::Nothing,
    }
}

impl types::Host for State {}

impl Host for State {
    fn log(&mut self, level: Level, text: String) {
        if self.asked.lines.len() < MOST_LINES {
            self.asked.lines.push((level, text));
        }
    }

    fn listen(&mut self, event: String) {
        if self.starting {
            self.asked.events.push(event);
        }
    }

    fn patch(&mut self, of: String, method: String, when: Moment) -> bool {
        let known = { scripting::METHODS.iter() }.any(|m| m.of == of && m.name == method);
        if known && self.starting {
            let when = match when {
                Moment::Before => When::Before,
                Moment::After => When::After,
            };
            self.asked.patches.push((of, method, when));
        }
        known
    }

    fn listen_message(&mut self, name: String) {
        if self.starting {
            self.asked.messages.push(name);
        }
    }

    fn all(&mut self, kind: ThingKind) -> Vec<Thing> {
        self.look(|world| {
            let order = world.get_resource::<EntityOrder>()?;
            let (all, make): (&[Entity], fn(Entity) -> Target) = match kind {
                ThingKind::Item => (&order.items, Target::Item),
                ThingKind::Character => (&order.characters, Target::Character),
                ThingKind::Hull => (&order.hulls, Target::Hull),
                _ => return None,
            };
            Some(all.iter().map(|e| to_thing(make(*e))).collect())
        })
        .unwrap_or_default()
    }

    fn controlled(&mut self) -> Option<Thing> {
        if self.shared.server {
            return None;
        }
        self.look(|world| {
            let order = world.get_resource::<EntityOrder>()?;
            let mine = { order.characters.iter() }.find(|e| {
                world
                    .get::<Character>(**e)
                    .is_some_and(|c| c.input.is_some())
            })?;
            Some(to_thing(Target::Character(*mine)))
        })
    }

    fn exists(&mut self, thing: Thing) -> bool {
        self.look(|w| there(w, thing)).is_some()
    }

    fn get(&mut self, thing: Thing, property: String) -> Value {
        self.look(|w| scripting::read(w, there(w, thing)?, &property.to_lowercase()))
            .map_or(Value::Nothing, from_property)
    }

    fn identifier(&mut self, thing: Thing) -> String {
        self.look(|w| {
            let target = there(w, thing)?;
            let e = target.entity();
            match target {
                Target::Item(_) => Some(facts::item_prefab(w, e)?.identifier.clone()),
                Target::Component(_, k) => scripting::component_name(w, e, k),
                Target::Character(_) => Some(w.get::<Character>(e)?.species.clone()),
                _ => None,
            }
        })
        .unwrap_or_default()
    }

    fn name(&mut self, thing: Thing) -> String {
        self.look(|w| {
            let target = there(w, thing)?;
            match target {
                Target::Character(e) => Some(facts::character_name(w, e)),
                target => match scripting::read(w, target, "name")? {
                    Property::Text(name) => Some(name),
                    _ => None,
                },
            }
        })
        .unwrap_or_default()
    }

    fn position(&mut self, thing: Thing) -> Option<Point> {
        self.look(|w| scripting::world_position(w, there(w, thing)?))
            .map(point)
    }

    fn hull(&mut self, thing: Thing) -> Option<Thing> {
        self.look(|w| scripting::hull_of(w, there(w, thing)?.entity()))
            .map(|e| to_thing(Target::Hull(e)))
    }

    fn has_tag(&mut self, item: Thing, tag: String) -> bool {
        self.look(|w| Some(ai::items::has_tag(w, there(w, item)?.item()?, &tag))) == Some(true)
    }

    fn components(&mut self, item: Thing) -> Vec<Thing> {
        self.look(|w| {
            let e = there(w, item)?.item()?;
            let all = facts::components(w, e).into_iter();
            Some(all.map(|k| to_thing(Target::Component(e, k))).collect())
        })
        .unwrap_or_default()
    }

    fn contents(&mut self, owner: Thing) -> Vec<Thing> {
        self.look(|w| {
            let owner = scripting::id_of(w, there(w, owner)?.entity())?;
            let all = facts::items_in(w, owner).into_iter();
            Some(all.map(|e| to_thing(Target::Item(e))).collect())
        })
        .unwrap_or_default()
    }

    fn afflictions(&mut self, character: Thing) -> Vec<Strength> {
        self.look(|w| {
            let all = facts::afflictions(w, there(w, character)?.entity());
            let named = all.into_iter().filter_map(|(_, prefab, amount)| {
                Some(Strength {
                    affliction: facts::affliction_prefab(w, prefab)?.identifier.clone(),
                    amount,
                })
            });
            Some(named.collect())
        })
        .unwrap_or_default()
    }

    fn skill(&mut self, character: Thing, skill: String) -> f32 {
        self.look(|w| Some(scripting::skill(w, there(w, character)?.entity(), &skill)))
            .unwrap_or(0.0)
    }

    fn set(&mut self, thing: Thing, property: String, value: Value) {
        let wanted = match value {
            Value::Flag(v) => Wanted::Flag(v),
            Value::Number(v) => Wanted::Number(v),
            Value::Text(v) => Wanted::Text(v),
            Value::At(p) => Wanted::Point([p.x, p.y]),
            _ => return,
        };
        if let Some(target) = to_target(thing) {
            self.command(Command::Set(target, property, wanted));
        }
    }

    fn add_tag(&mut self, item: Thing, tag: String) {
        if let Some(Target::Item(e)) = to_target(item) {
            self.command(Command::AddTag(e, tag));
        }
    }

    fn afflict(&mut self, character: Thing, affliction: String, amount: f32, limb: Option<u16>) {
        if let Some(Target::Character(e)) = to_target(character)
            && amount.is_finite()
        {
            self.command(Command::Afflict(e, affliction, amount.max(0.0), limb));
        }
    }

    fn relieve(&mut self, character: Thing, affliction: String, amount: f32, limb: Option<u16>) {
        if let Some(Target::Character(e)) = to_target(character)
            && amount > 0.0
            && amount.is_finite()
        {
            self.command(Command::Afflict(e, affliction, -amount, limb));
        }
    }

    fn spawn_item(&mut self, prefab: String, to: Destination, condition: Option<f32>) {
        let spot = match to {
            Destination::Place(p) => Some(Spot::At([p.x, p.y])),
            Destination::Inventory(owner) => to_target(owner).map(|t| Spot::Into(t.entity())),
        };
        if let Some(spot) = spot {
            self.command(Command::Spawn(prefab, spot, condition));
        }
    }

    fn remove(&mut self, item: Thing) {
        if let Some(Target::Item(e)) = to_target(item) {
            self.command(Command::Remove(e));
        }
    }

    fn put(&mut self, item: Thing, owner: Thing, slot: Option<u32>) {
        if let (Some(Target::Item(item)), Some(owner)) = (to_target(item), to_target(owner)) {
            self.command(Command::Put(item, owner.entity(), slot));
        }
    }

    fn drop(&mut self, item: Thing) {
        if let Some(Target::Item(e)) = to_target(item) {
            self.command(Command::Drop(e));
        }
    }

    fn signal(&mut self, item: Thing, connection: String, value: String) {
        if let Some(Target::Item(e)) = to_target(item) {
            self.command(Command::Signal(e, connection, value));
        }
    }

    fn say(&mut self, character: Thing, text: String) {
        if let Some(Target::Character(e)) = to_target(character) {
            self.command(Command::Say(e, text));
        }
    }

    fn kill(&mut self, character: Thing) {
        if let Some(Target::Character(e)) = to_target(character) {
            self.command(Command::Kill(e));
        }
    }

    fn spread(&mut self, job: String, things: Vec<Thing>) -> wasmtime::Result<()> {
        // A copy cannot make more copies.
        let Some(world) = self.world.as_ref().filter(|_| !self.copy) else {
            return Ok(());
        };
        let parts = copies::spread(&self.shared, world, &self.clients, &job, &things)?;
        for part in parts {
            for command in part.commands {
                self.command(command);
            }
            for (level, text) in part.lines {
                self.log(level, text);
            }
            self.asked.posts.extend(part.posts);
        }
        Ok(())
    }

    fn read_file(&mut self, name: String) -> Option<Vec<u8>> {
        self.shared.files.read_bytes(&self.shared.path(&name)).ok()
    }

    fn write_file(&mut self, name: String, content: Vec<u8>) -> bool {
        // Copies run at the same time: which one wrote last would be chance.
        if self.copy || name.starts_with(super::PACKAGE) {
            return false;
        }
        let path = self.shared.path(&name);
        match self.shared.files.write_bytes(&path, &content) {
            Ok(()) => true,
            Err(e) => {
                self.log(Level::Warning, e.to_string());
                false
            }
        }
    }

    fn is_server(&mut self) -> bool {
        self.shared.server
    }

    fn is_multiplayer(&mut self) -> bool {
        self.shared.multiplayer
    }

    fn players(&mut self) -> Vec<Player> {
        let clients = Arc::clone(&self.clients);
        let character = |c: &ScriptClient| {
            let id = c.character?;
            let e = self.look(|w| facts::entity_of(w, id))?;
            Some(to_thing(Target::Character(e)))
        };
        { clients.iter() }
            .map(|c| Player {
                id: c.id,
                name: c.name.clone(),
                character: character(c),
                owner: c.owner,
            })
            .collect()
    }

    fn send(&mut self, name: String, content: Vec<u8>, to: Option<u8>) {
        self.asked.posts.push(ScriptPost {
            name,
            body: content,
            to: to.filter(|_| self.shared.server),
            reliable: true,
        });
    }
}
