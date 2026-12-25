// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finds what has changed in the server's simulation since the clients were last told, and writes
//! the events that tell them.
//!
//! Rules: ADR 0033, `docs/specs/net-client-simulation.md` §1, `docs/specs/net-entity-events.md`.
//!
//! The simulation does not know that somebody is listening: the watch compares what is there with
//! what was told. An event is only a [`Key`]; its body is written when it is sent
//! ([`Watch::body`]), so that a late or repeated one tells the newest state.

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_sim::sim::net::hulls::NetHull;
use abyssal_sim::sim::net::stains::NetDecal;
use abyssal_sim::sim::net::{Entity, NetAction};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::round::exchange::Exchange;
use abyssal_world::round::{BuiltRound, RoundContent};

use crate::bitstream::BitWriter;
use crate::box_watch::{BoxItemNews, BoxWatch};
use crate::bridge::circuit_box::{everything, selection_news};
use crate::bridge::components::{Told, action_state, past_lines};
use crate::bridge::events::{OFFERS_EXAMINE, OFFERS_TALK};
use crate::bridge::people::team_number;
use crate::bridge::spawns::{SubIds, character_spawn, item_spawn};
use crate::bridge::status::status_state;
use crate::character_events::{CharacterEvent, StatusState, TalentState};
use crate::codec::{Fraction, Quant};
use crate::entity_spawner::{SPAWNER_ENTITY_ID, SpawnerEvent};
use crate::event_dispatch::{EntityEventBody, Layout, Layouts, RESPAWN_MANAGER_ID};
use crate::item_events::{
    ComponentKind, ComponentState, InventorySlots, ItemEvent, ItemLayout, SlotItems,
};
use crate::map_events::{
    DecalState, FireState, HullEvent, HullStatus, LevelEvent, RespawnChoice, RespawnEvent,
    WallEvent, paint_event,
};
use crate::map_watch::{MapKey, MapNews, MapWatch};
use crate::people_watch::{PeopleKey, PeopleWatch};
use crate::property_change::{PropertyChange, is_meant};
use crate::replication::EntityEvent;

/// Seconds between two events about a room's decals.
const DECAL_INTERVAL: f64 = 0.5;
/// Seconds between two events about an item's condition.
const CONDITION_INTERVAL: f64 = 0.15;
/// Seconds between two events about a room: when it changes much, and in any case.
const HULL_INTERVALS: [f64; 2] = [0.5, 5.0];
/// How deep containers are nested at most; more than anything there is.
const MAX_NESTING: u32 = 16;
/// Seconds between two looks at the walls.
const WALL_INTERVAL: f64 = 0.2;
/// How many slots one inventory event tells at most.
const MAX_SLOTS: usize = 64;

/// What an event is about. Equal keys that have not been sent yet are one event.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// An item or character has appeared. The second number tells apart the entities that have had
    /// the same id.
    Spawn(u16, u32),
    /// It is gone.
    Remove(u16, u32),
    /// The contents of an inventory: owner, component, first slot.
    Slots(u16, usize, usize),
    /// An item's condition.
    Condition(u16),
    /// A property of an item: the item, the component (`None`: the item itself), the name.
    Property(u16, Option<usize>, &'static str),
    /// Whether an item is mirrored.
    Mirrored(u16),
    /// A character's health.
    Health(u16),
    /// A character's team.
    Team(u16),
    /// A client controls a character now, or nobody does; the last is the one it had before.
    Control(u16, Option<u8>, u16),
    /// A skill of a character.
    Skill(u16, String),
    /// A character's experience.
    Experience(u16),
    /// A character's talents.
    Talents(u16),
    /// The points a character has for taking its talents back.
    RefundPoints(u16),
    /// An item has become another one, before the round began.
    Exchanged(Exchange),
    /// A room.
    Hull(u16),
    /// The decals of a room.
    Decals(u16),
    /// The paint on a sector of a room's wall.
    Paint(u16, usize),
    /// A wall.
    Wall(u16),
    /// A wall of the level.
    LevelWall(u16),
    /// Somebody one can talk to, or something to examine.
    Offer(u16),
    /// When and how the dead come back.
    Respawn,
    /// Something of the map that is neither an item nor a character.
    Map(MapKey),
    /// Something about a character: who and what.
    People(u16, PeopleKey),
    /// All that is in a circuit box.
    CircuitBox(u16),
    /// Who has selected what in a circuit box.
    BoxSelection(u16),
    /// Something with a body of its own: the entity and the body.
    Fixed(u16, Arc<[u8]>),
    /// The same, but it counts each time it happens: the number tells them apart.
    Step(u16, u32, Arc<[u8]>),
    /// The same, but only for those who have been there from the beginning.
    Live(u16, u32, Arc<[u8]>),
    /// Something about an item or a character, and which of those that have had its id is meant (as
    /// in [`Key::Spawn`]). Who joins later is told every key once, in the order of the first time:
    /// without the number they would hear of the new entity before it has come, and not again.
    Life(u32, Box<Key>),
}

impl Key {
    /// The item or character it is about; the id can also be that of something else.
    fn owner(&self) -> Option<u16> {
        match self {
            Self::Slots(id, ..)
            | Self::Condition(id)
            | Self::Offer(id)
            | Self::Property(id, ..)
            | Self::Mirrored(id)
            | Self::Health(id)
            | Self::Team(id)
            | Self::Control(id, ..)
            | Self::Skill(id, _)
            | Self::Experience(id)
            | Self::Talents(id)
            | Self::RefundPoints(id)
            | Self::People(id, _)
            | Self::CircuitBox(id)
            | Self::BoxSelection(id)
            | Self::Fixed(id, _)
            | Self::Step(id, ..)
            | Self::Live(id, ..) => Some(*id),
            Self::Spawn(..)
            | Self::Remove(..)
            | Self::Exchanged(_)
            | Self::Hull(_)
            | Self::Decals(_)
            | Self::Paint(..)
            | Self::Wall(_)
            | Self::LevelWall(_)
            | Self::Map(_)
            | Self::Respawn
            | Self::Life(..) => None,
        }
    }
}

#[derive(Debug)]
struct WatchedItem {
    entity: Entity,
    generation: u32,
    /// When it was first seen.
    since: f64,
    layout: Arc<ItemLayout>,
    told: Vec<Told>,
    condition: f32,
    condition_at: f64,
    seen: u32,
}

#[derive(Debug, Default)]
struct WatchedCharacter {
    entity: Option<Entity>,
    generation: u32,
    /// When it was first seen.
    since: f64,
    owner: Option<u8>,
    team: u8,
    status: Option<StatusState>,
    skills: Vec<(String, f32)>,
    /// Experience and extra talent points.
    experience: [i32; 2],
    /// How many talents, how often they were taken back, and the points for that.
    talents: [i32; 3],
    seen: u32,
}

#[derive(Debug)]
struct WatchedHull {
    told: NetHull,
    at: f64,
    decals: Vec<NetDecal>,
    decals_at: f64,
}

/// Compares the simulation with what the clients have been told.
#[derive(Debug)]
pub struct Watch {
    content: Arc<RoundContent>,
    /// How the events of every entity look.
    pub layouts: Layouts,
    subs: SubIds,
    items: HashMap<u16, WatchedItem>,
    characters: HashMap<u16, WatchedCharacter>,
    slots: HashMap<(u16, usize), Vec<Vec<EntityId>>>,
    hulls: HashMap<u16, WatchedHull>,
    walls: HashMap<u16, Vec<f32>>,
    walls_at: f64,
    level_walls: Vec<f32>,
    /// Who offers a conversation, and what can be examined.
    offers: HashMap<u16, bool>,
    map: MapWatch,
    people: PeopleWatch,
    boxes: BoxWatch,
    steps: u32,
    generation: u32,
    pass: u32,
    /// Whose character it is. With the entity: its number may have been that of somebody else a moment
    /// ago, of whom this forgets everything. Whether that client may give it another name.
    owners: HashMap<u16, (u8, Option<Entity>, bool)>,
    respawn: Option<RespawnEvent>,
    /// What the state of the respawns says to these clients alone.
    choices: HashMap<u8, RespawnChoice>,
    /// What has been exchanged and not told yet.
    exchanged: Vec<Exchange>,
    /// The teams of the clients, where they are not the first one.
    teams: HashMap<u8, u8>,
}

impl Watch {
    /// A watch that knows nothing yet.
    #[must_use]
    pub fn new(content: Arc<RoundContent>) -> Self {
        Self {
            layouts: Layouts::new(&content),
            content,
            subs: SubIds(Vec::new()),
            items: HashMap::new(),
            characters: HashMap::new(),
            slots: HashMap::new(),
            hulls: HashMap::new(),
            walls: HashMap::new(),
            walls_at: 0.0,
            level_walls: Vec::new(),
            offers: HashMap::new(),
            map: MapWatch::default(),
            people: PeopleWatch::default(),
            boxes: BoxWatch::default(),
            steps: 0,
            generation: 0,
            pass: 0,
            owners: HashMap::new(),
            respawn: None,
            choices: HashMap::new(),
            exchanged: Vec::new(),
            teams: HashMap::new(),
        }
    }

    /// The team a client plays in.
    pub fn set_team(&mut self, client: u8, team: abyssal_content::jobs::Team) {
        self.teams.insert(client, team_number(team));
    }

    /// What `Key::Respawn` tells from now on. It is written when it is sent, so that a client that
    /// catches up hears how things are and not how they were.
    pub fn set_respawn(&mut self, state: RespawnEvent) {
        self.respawn = Some(state);
    }

    /// What that says to each client alone, besides.
    pub fn set_choices(&mut self, choices: HashMap<u8, RespawnChoice>) {
        self.choices = choices;
    }

    /// The player of this character may give it another name, or not any more.
    pub fn set_renamable(&mut self, character: EntityId, may: bool) {
        if let Some(owner) = self.owners.get_mut(&character.0) {
            owner.2 = may;
        }
    }

    fn renamable(&self, id: u16) -> bool {
        self.owners.get(&id).is_some_and(|o| o.2)
    }

    /// These exchanges are the first thing everybody hears.
    pub fn tell_exchanges(&mut self, exchanged: &[Exchange]) {
        self.exchanged = exchanged.to_vec();
    }

    /// Takes the simulation as it is now as known to everybody.
    pub fn know(&mut self, sim: &Simulation) {
        let mut nothing = Vec::new();
        self.compare(sim, 0.0, true, &mut nothing);
    }

    /// Learns what the round consists of, once it is built.
    pub fn set_round(&mut self, round: &BuiltRound) {
        let content = Arc::clone(&self.content);
        self.layouts
            .add_round(round, content.level_objects.as_deref());
        let subs = &round.records.submarines;
        self.subs = SubIds(subs.iter().map(|s| s.id.0).collect());
    }

    /// The same character belongs to this client from now on (its player has come back).
    pub fn pass_on(&mut self, character: EntityId, client: u8) {
        if let Some(owner) = self.owners.get_mut(&character.0) {
            owner.0 = client;
        }
        if let Some(c) = self.characters.get_mut(&character.0) {
            c.owner = Some(client);
        }
    }

    /// The client that controls a character is told so with the character.
    pub fn set_owner(&mut self, sim: &Simulation, character: EntityId, client: Option<u8>) {
        match client {
            Some(client) => {
                let whose = (client, sim.net_entity(character), false);
                self.owners.insert(character.0, whose);
            }
            None => {
                self.owners.remove(&character.0);
            }
        }
        if let Some(c) = self.characters.get_mut(&character.0) {
            c.owner = client;
        }
    }

    /// When an item or a character was first seen.
    #[must_use]
    pub fn since(&self, id: u16) -> Option<f64> {
        let character = || self.characters.get(&id).map(|c| c.since);
        self.items.get(&id).map(|i| i.since).or_else(character)
    }

    /// The state of this component was asked to be told again, whatever it is.
    pub fn forget_component(&mut self, item: u16, component: usize) {
        if let Some(told) = self
            .items
            .get_mut(&item)
            .and_then(|i| i.told.get_mut(component))
        {
            told.forget();
        }
    }

    /// The contents of this inventory are to be told again, whatever they are.
    pub fn forget_slots(&mut self, owner: u16, component: usize) {
        self.slots.remove(&(owner, component));
    }

    /// Finds the news. `out` gets the events, in an order in which they make sense.
    pub fn news(&mut self, sim: &mut Simulation, now: f64, out: &mut Vec<Key>) {
        out.extend(self.exchanged.drain(..).map(Key::Exchanged));
        // First what is there at all: everything else may be about it.
        let mut later = Vec::new();
        sim.net_leave_circuit_boxes();
        self.compare(sim, now, false, &mut later);
        out.append(&mut later);
        for action in sim.take_net_actions() {
            if let Some(key) = self.map.hear(sim, &action) {
                out.push(Key::Map(key));
                continue;
            }
            if let Some(attack) = self.people.hear(&action, now) {
                out.extend(attack.map(|(id, key)| Key::People(id, key)));
                continue;
            }
            match action {
                NetAction::Property {
                    item,
                    component,
                    property,
                } => {
                    out.push(Key::Property(item.0, component, property));
                    continue;
                }
                NetAction::Mirrored { item } => {
                    out.push(Key::Mirrored(item.0));
                    continue;
                }
                _ => {}
            }
            let Some((item, index, state)) = action_state(sim, &action) else {
                continue;
            };
            if let Some(told) = self
                .items
                .get_mut(&item.0)
                .and_then(|i| i.told.get_mut(index))
            {
                told.note(0, state.clone(), now);
            }
            if let Some(body) = self.component_body(item.0, index, state) {
                out.push(Key::Fixed(item.0, body));
            }
        }
        self.level_walls(sim, false, out);
        self.compare_offers(sim, out);
        for key in out {
            self.bind(key);
        }
    }

    fn compare_offers(&mut self, sim: &Simulation, out: &mut Vec<Key>) {
        let now: HashMap<u16, bool> = { sim.event_offers().into_iter() }
            .map(|(id, talk)| (id.0, talk))
            .collect();
        let mut news: Vec<u16> = { now.keys().chain(self.offers.keys()) }
            .copied()
            .filter(|id| now.get(id) != self.offers.get(id))
            .collect();
        news.sort_unstable();
        news.dedup();
        out.extend(news.into_iter().map(Key::Offer));
        self.offers = now;
    }

    /// Ties an event to the item or character that has the id now.
    pub fn bind(&self, key: &mut Key) {
        if let Some(generation) = key.owner().and_then(|id| self.generation_of(id)) {
            let bound = std::mem::replace(key, Key::LevelWall(0));
            *key = Key::Life(generation, Box::new(bound));
        }
    }

    /// Which of the entities that have had this id has it now.
    fn generation_of(&self, id: u16) -> Option<u32> {
        let item = self.items.get(&id).map(|i| i.generation);
        item.or_else(|| self.characters.get(&id).map(|c| c.generation))
    }

    fn compare(&mut self, sim: &Simulation, now: f64, quiet: bool, out: &mut Vec<Key>) {
        self.pass = self.pass.wrapping_add(1);
        let bodies = self.gone(sim, quiet, out);
        let first = out.len();
        self.compare_items(sim, now, quiet, out);
        self.compare_characters(sim, now, quiet, out);
        self.spawns_first(sim, first, out);
        self.compare_slots(sim, quiet, out);
        out.extend(bodies);
        let mut news = Vec::new();
        self.people.news(sim, now, quiet, &mut news);
        out.extend(news.into_iter().map(|(id, key)| Key::People(id, key)));
        self.compare_hulls(sim, now, quiet, out);
        if quiet || now - self.walls_at >= WALL_INTERVAL {
            self.walls_at = now;
            self.compare_walls(sim, quiet, out);
        }
        if quiet {
            self.level_walls(sim, true, out);
        }
        let mut news = Vec::new();
        self.map.news(sim, now, quiet, &mut news);
        for n in news {
            match n {
                MapNews::Key(key) => out.push(Key::Map(key)),
                MapNews::Now(id, body) => {
                    let body = self.bytes(id, &body);
                    let step = self.next_step();
                    out.extend(body.map(|b| Key::Step(id, step, b.into())));
                }
            }
        }
        let mut news = Vec::new();
        self.boxes.news(sim, quiet, &mut news);
        for n in news {
            match n {
                BoxItemNews::All(item) => out.push(Key::CircuitBox(item)),
                BoxItemNews::Selection(item) => out.push(Key::BoxSelection(item)),
                BoxItemNews::Step(item, index, news) => {
                    let state = ComponentState::CircuitBox(news);
                    let body = self.component_body(item, index, state);
                    let step = self.next_step();
                    out.extend(body.map(|b| Key::Live(item, step, b)));
                }
            }
        }
    }

    fn next_step(&mut self) -> u32 {
        self.steps = self.steps.wrapping_add(1);
        self.steps
    }

    /// Somebody has caught up with the round.
    pub fn caught_up(&mut self) {
        self.boxes.tell_again();
    }

    /// Puts what has appeared before everything else that has happened since `first`: characters
    /// first, then containers before their contents. An original client looks for the owner while it
    /// makes an item and leaves the item lying about if there is none yet.
    fn spawns_first(&self, sim: &Simulation, first: usize, out: &mut Vec<Key>) {
        let (mut spawns, rest): (Vec<Key>, Vec<Key>) =
            { out.drain(first..) }.partition(|k| matches!(k, Key::Spawn(..)));
        let store = sim.inventories();
        spawns.sort_by_cached_key(|key| match key {
            Key::Spawn(id, _) if self.items.contains_key(id) => {
                let mut inside = EntityId(*id);
                let mut depth = 1;
                while depth < MAX_NESTING
                    && let Some(holder) = store.as_ref().and_then(|s| s.container_of(inside))
                {
                    inside = holder;
                    depth += 1;
                }
                depth
            }
            _ => 0,
        });
        out.extend(spawns);
        out.extend(rest);
    }

    /// Entities that are gone, or whose id somebody else has now. Returns the bodies that go last: a
    /// client removes what they carry with them, so it has to hear first where that is now.
    fn gone(&mut self, sim: &Simulation, quiet: bool, out: &mut Vec<Key>) -> Vec<Key> {
        let mut gone: Vec<(u16, u32)> = Vec::new();
        let mut bodies: Vec<(u16, u32)> = Vec::new();
        for item in sim.net_items() {
            if let Some(w) = self.items.get_mut(&item.id.0)
                && w.entity == item.entity
            {
                w.seen = self.pass;
            }
        }
        for id in sim.all_character_ids() {
            if let Some(w) = self.characters.get_mut(&id.0)
                && w.entity == sim.net_entity(id)
            {
                w.seen = self.pass;
            }
        }
        let pass = self.pass;
        self.items.retain(|&id, w| {
            let here = w.seen == pass;
            if !here {
                gone.push((id, w.generation));
            }
            here
        });
        self.characters.retain(|&id, w| {
            let here = w.seen == pass;
            if !here {
                let list = if sim_has(sim, id) {
                    &mut gone
                } else {
                    &mut bodies
                };
                list.push((id, w.generation));
            }
            here
        });
        gone.sort_unstable();
        bodies.sort_unstable();
        for &(id, _) in gone.iter().chain(&bodies) {
            self.slots.retain(|(owner, _), _| *owner != id);
            if { self.owners.get(&id) }.is_some_and(|o| o.1 != sim.net_entity(EntityId(id))) {
                self.owners.remove(&id);
            }
            if !sim_has(sim, id) {
                self.layouts.remove(id);
            }
        }
        if quiet {
            return Vec::new();
        }
        let remove = |(id, g)| Key::Remove(id, g);
        out.extend(gone.into_iter().map(remove));
        bodies.into_iter().map(remove).collect()
    }

    fn compare_items(&mut self, sim: &Simulation, now: f64, quiet: bool, out: &mut Vec<Key>) {
        let mut changes = Vec::new();
        let mut lines_said = Vec::new();
        for item in sim.net_items() {
            let id = item.id.0;
            if let Some(w) = self.items.get_mut(&id) {
                for (index, kind) in w.layout.components.iter().enumerate() {
                    for state in w.told[index].news(sim, item.id, index, kind, now) {
                        changes.push((id, index, state));
                    }
                }
                let (was, is) = (w.condition, item.condition);
                let edge = (is <= 0.0) != (was <= 0.0)
                    || (is >= item.max_condition) != (was >= item.max_condition);
                if edge || (is - was).abs() > 1.0 && now - w.condition_at > CONDITION_INTERVAL {
                    (w.condition, w.condition_at) = (is, now);
                    if !quiet {
                        out.push(Key::Condition(id));
                    }
                }
                continue;
            }
            self.layouts.add_item(id, item.prefab);
            let Some(Layout::Item(layout)) = self.layouts.get(id) else {
                continue;
            };
            let layout = Arc::clone(layout);
            let kinds = Arc::clone(&layout);
            self.generation += 1;
            let told = layout
                .components
                .iter()
                .enumerate()
                .map(|(index, kind)| {
                    if quiet {
                        Told::known(sim, item.id, index, kind)
                    } else {
                        // What the item comes with is not known: the client makes a new one.
                        Told::default()
                    }
                })
                .collect();
            self.items.insert(
                id,
                WatchedItem {
                    entity: item.entity,
                    generation: self.generation,
                    since: now,
                    layout,
                    told,
                    condition: item.condition,
                    condition_at: now,
                    seen: self.pass,
                },
            );
            if !quiet {
                out.push(Key::Spawn(id, self.generation));
                if item.condition < item.max_condition {
                    out.push(Key::Condition(id));
                }
                let own = sim.net_own_properties(item.id).into_iter();
                out.extend(own.map(|(k, property)| Key::Property(id, k, property.name)));
                let kinds = kinds.components.iter().enumerate();
                for (index, _) in kinds.filter(|(_, k)| **k == ComponentKind::Terminal) {
                    let lines = past_lines(sim, item.id, index);
                    lines_said.extend(lines.into_iter().map(|line| (id, index, line)));
                }
            }
        }
        for (id, index, line) in lines_said {
            let body = self.component_body(id, index, ComponentState::Terminal(line));
            let step = self.next_step();
            out.extend(body.map(|b| Key::Step(id, step, b)));
        }
        if quiet {
            return;
        }
        for (id, index, state) in changes {
            if let Some(body) = self.component_body(id, index, state) {
                out.push(Key::Fixed(id, body));
            }
        }
    }

    fn compare_characters(&mut self, sim: &Simulation, now: f64, quiet: bool, out: &mut Vec<Key>) {
        for id in sim.all_character_ids() {
            let Some(c) = sim.net_character(id) else {
                continue;
            };
            let info = c.info.as_ref();
            let skills: Vec<(String, f32)> = info
                .and_then(|i| i.job.as_ref())
                .map(|j| {
                    j.skills
                        .iter()
                        .map(|s| (s.identifier.clone(), s.level))
                        .collect()
                })
                .unwrap_or_default();
            let experience = info.map_or([0; 2], |i| [i.experience, i.additional_talent_points]);
            let team = team_number(c.team);
            let active = i32::try_from(sim.active_talents(id).len()).unwrap_or(i32::MAX);
            let talents = info.map_or([active, 0, 0], |i| {
                [active, i.talents.reset_count, i.talents.refund_points]
            });
            let Some(w) = self.characters.get_mut(&id.0) else {
                self.layouts.add_character(id.0, &c.species, &c.seed);
                self.generation += 1;
                self.characters.insert(
                    id.0,
                    WatchedCharacter {
                        entity: sim.net_entity(id),
                        generation: self.generation,
                        since: now,
                        owner: self.owners.get(&id.0).map(|o| o.0),
                        team,
                        status: status_state(sim, id.0),
                        skills,
                        experience,
                        talents,
                        seen: self.pass,
                    },
                );
                if !quiet {
                    out.push(Key::Spawn(id.0, self.generation));
                    if active > 0 {
                        out.push(Key::Talents(id.0));
                    }
                }
                continue;
            };
            if w.team != team {
                w.team = team;
                out.push(Key::Team(id.0));
            }
            if w.experience != experience {
                w.experience = experience;
                out.push(Key::Experience(id.0));
            }
            if w.talents[1] != talents[1] {
                // They forget them all and hear of those that stay.
                let taken_back = CharacterEvent::ConfirmRefund;
                let body = EntityEventBody::Character(taken_back);
                if let Some(bytes) = event_bytes(&self.layouts, id.0, &body) {
                    out.push(Key::Fixed(id.0, bytes.into()));
                }
                out.push(Key::Talents(id.0));
            } else if w.talents[0] != talents[0] {
                out.push(Key::Talents(id.0));
            }
            if w.talents[2] != talents[2] {
                out.push(Key::RefundPoints(id.0));
            }
            w.talents = talents;
            for (skill, level) in &skills {
                let known = w.skills.iter_mut().find(|(s, _)| s == skill);
                match known {
                    // The original tells whole steps.
                    Some((_, l)) if l.floor() == level.floor() => {}
                    Some((_, l)) => {
                        *l = *level;
                        out.push(Key::Skill(id.0, skill.clone()));
                    }
                    None => w.skills.push((skill.clone(), *level)),
                }
            }
            // Deaths and lost limbs cannot wait for the next position.
            let life = |s: &Option<StatusState>| {
                s.as_ref().map(|s| {
                    let dead = matches!(s.life, crate::character_events::Life::Dead(_));
                    (dead, s.severed.clone())
                })
            };
            let status = status_state(sim, id.0);
            if life(&status) != life(&w.status) {
                out.push(Key::Health(id.0));
            }
            w.status = status;
        }
    }

    fn compare_slots(&mut self, sim: &Simulation, quiet: bool, out: &mut Vec<Key>) {
        for (owner, component, slots) in sim.net_contents() {
            let known = self.slots.get(&(owner.0, component));
            if known.is_some_and(|k| k.as_slice() == slots) {
                continue;
            }
            // Only what is told of can hold something.
            if !self.items.contains_key(&owner.0) && !self.characters.contains_key(&owner.0) {
                continue;
            }
            let was_empty = known.is_none() && slots.iter().all(Vec::is_empty);
            self.slots.insert((owner.0, component), slots.to_vec());
            if !quiet && !was_empty {
                for start in (0..slots.len()).step_by(MAX_SLOTS) {
                    out.push(Key::Slots(owner.0, component, start));
                }
            }
        }
    }

    fn compare_hulls(&mut self, sim: &Simulation, now: f64, quiet: bool, out: &mut Vec<Key>) {
        for id in sim.hull_ids() {
            let Some(is) = sim.net_hull(id) else {
                continue;
            };
            let Some(w) = self.hulls.get_mut(&id.0) else {
                let hull = WatchedHull {
                    told: is,
                    at: now,
                    decals: sim.net_decals(id),
                    decals_at: now,
                };
                self.hulls.insert(id.0, hull);
                continue;
            };
            if now - w.decals_at >= DECAL_INTERVAL {
                w.decals_at = now;
                let decals = sim.net_decals(id);
                if decals != w.decals {
                    w.decals = decals;
                    if !quiet {
                        out.push(Key::Decals(id.0));
                    }
                }
            }
            let much = (w.told.water - is.water).abs() > is.volume * 0.1
                || (w.told.oxygen - is.oxygen).abs() > 5.0
                || w.told.fires.len() != is.fires.len();
            let any = w.told.water != is.water
                || (w.told.oxygen - is.oxygen).abs() > 0.5
                || w.told.fires != is.fires;
            let since = now - w.at;
            if much && since > HULL_INTERVALS[0] || any && since > HULL_INTERVALS[1] {
                (w.told, w.at) = (is, now);
                if !quiet {
                    out.push(Key::Hull(id.0));
                }
            }
        }
    }

    fn compare_walls(&mut self, sim: &Simulation, quiet: bool, out: &mut Vec<Key>) {
        for wall in sim.net_walls() {
            let now = wall.sections.iter().map(|s| s.damage);
            match self.walls.get_mut(&wall.id.0) {
                Some(known) => {
                    let step = wall.max_health / 255.0;
                    let same = known.len() == wall.sections.len()
                        && known
                            .iter()
                            .zip(now.clone())
                            .all(|(a, b)| (a - b).abs() < step && (*a > 0.0) == (b > 0.0));
                    if !same {
                        *known = now.collect();
                        if !quiet {
                            out.push(Key::Wall(wall.id.0));
                        }
                    }
                }
                None if wall.has_damage || quiet => {
                    let damage: Vec<f32> = now.collect();
                    let damaged = damage.iter().any(|d| *d > 0.0);
                    self.walls.insert(wall.id.0, damage);
                    if damaged && !quiet {
                        out.push(Key::Wall(wall.id.0));
                    }
                }
                None => {}
            }
        }
    }

    fn level_walls(&mut self, sim: &Simulation, quiet: bool, out: &mut Vec<Key>) {
        let walls = sim.level_wall_states();
        self.level_walls.resize(walls.len(), 0.0);
        for (i, wall) in walls.iter().enumerate() {
            if (self.level_walls[i] - wall.damage).abs() > 1.0 / 255.0
                || wall.damage >= 1.0 && self.level_walls[i] < 1.0
            {
                self.level_walls[i] = wall.damage;
                if let Some(i) = u16::try_from(i).ok().filter(|_| !quiet) {
                    out.push(Key::LevelWall(i));
                }
            }
        }
    }

    fn component_body(&self, id: u16, index: usize, state: ComponentState) -> Option<Arc<[u8]>> {
        let event = ItemEvent::Component {
            index: i32::try_from(index).ok()?,
            state,
        };
        self.bytes(id, &EntityEventBody::Item(event)).map(Arc::from)
    }

    fn bytes(&self, id: u16, body: &EntityEventBody) -> Option<Vec<u8>> {
        event_bytes(&self.layouts, id, body)
    }

    /// The body of an event for the client `to`, who may still be `catching_up` with the round, as
    /// things are now; `None` if there is nothing to say any more. `newest` is the last event there
    /// is.
    #[must_use]
    pub fn body(
        &self,
        sim: &Simulation,
        key: &Key,
        (to, catching_up): (u8, bool),
        newest: u16,
    ) -> Option<EntityEvent> {
        use EntityEventBody as B;
        let same = |id: u16, generation: u32| self.generation_of(id) == Some(generation);
        let (id, body) = match key {
            Key::Life(generation, key) => {
                let here = key.owner().is_some_and(|id| same(id, *generation));
                let event = here.then(|| self.body(sim, key, (to, catching_up), newest));
                return event.flatten();
            }
            Key::Live(..) | Key::CircuitBox(_) | Key::BoxSelection(_) if catching_up => {
                return None;
            }
            Key::Fixed(id, body) | Key::Step(id, _, body) | Key::Live(id, _, body) => {
                return self.layouts.get(*id).map(|_| EntityEvent {
                    entity_id: *id,
                    type_hash: 0,
                    body: body.to_vec(),
                });
            }
            Key::Exchanged(e) => {
                let event = ItemEvent::Swap {
                    new_id: e.new.0,
                    prefab: e.prefab,
                };
                return Some(EntityEvent {
                    entity_id: e.old.0,
                    type_hash: 0,
                    body: self.bytes(e.new.0, &B::Item(event))?,
                });
            }
            Key::Respawn => {
                let mut w = BitWriter::new();
                let mut state = self.respawn.clone()?;
                if let Some(own) = self.teams.get(&to) {
                    state.own_team = *own;
                }
                let choice = self.choices.get(&to).copied().unwrap_or_default();
                for team in &mut state.teams {
                    choice.write_into(&mut team.phase);
                }
                state.write(&mut w).ok()?;
                return Some(EntityEvent {
                    entity_id: RESPAWN_MANAGER_ID,
                    type_hash: 0,
                    body: w.finish(),
                });
            }
            Key::Spawn(id, generation) => {
                if !same(*id, *generation) {
                    return None;
                }
                let event = if self.items.contains_key(id) {
                    let spawn = item_spawn(sim, &self.content, &self.subs, *id)?;
                    SpawnerEvent::SpawnItem(Box::new(spawn))
                } else {
                    let owner = self.characters.get(id).and_then(|c| c.owner);
                    let mut spawn = character_spawn(sim, *id, owner)?;
                    if let Some(person) = &mut spawn.person {
                        person.info.renaming |= self.renamable(*id);
                    }
                    SpawnerEvent::SpawnCharacter(Box::new(spawn))
                };
                (SPAWNER_ENTITY_ID, B::Spawner(event))
            }
            Key::Remove(id, _) => (
                SPAWNER_ENTITY_ID,
                B::Spawner(SpawnerEvent::Remove { entity_id: *id }),
            ),
            Key::Slots(owner, component, start) => {
                let slots = self.slot_items(sim, *owner, *component, *start)?;
                let body = if self.items.contains_key(owner) {
                    B::Item(ItemEvent::Inventory {
                        index: i32::try_from(*component).ok()?,
                        after_event: newest,
                        slots,
                    })
                } else {
                    B::Character(CharacterEvent::Inventory {
                        after_event: newest,
                        slots,
                    })
                };
                (*owner, body)
            }
            Key::Condition(id) => {
                let item = sim.net_item_condition(EntityId(*id))?;
                let event = ItemEvent::Status {
                    loading_round: false,
                    condition: item,
                };
                (*id, B::Item(event))
            }
            Key::Property(id, component, name) => {
                let item = EntityId(*id);
                let place = sim.net_property_place(item, *component, name)?;
                let Some(Layout::Item(layout)) = self.layouts.get(*id) else {
                    return None;
                };
                if !is_meant(layout, place, false) {
                    tracing::debug!("{name} of {id} would mean another component");
                    return None;
                }
                let value = sim.net_property(item, place)?;
                let change = PropertyChange::Known { place, value };
                (*id, B::Item(ItemEvent::ChangeProperty(change)))
            }
            Key::Mirrored(id) => {
                let [x, y] = sim.net_mirrored(EntityId(*id));
                (*id, B::Item(ItemEvent::Flip { x, y }))
            }
            Key::Health(id) => (
                *id,
                B::Character(CharacterEvent::Status {
                    status: status_state(sim, *id)?,
                    god_mode: false,
                }),
            ),
            Key::Team(id) => {
                let c = sim.net_character(EntityId(*id))?;
                (*id, B::Character(CharacterEvent::Team(team_number(c.team))))
            }
            Key::Control(id, owner, previous) => (
                *id,
                B::Character(CharacterEvent::Control {
                    is_you: owner.is_some_and(|o| o == to),
                    owner: owner.unwrap_or(0),
                    previous: *previous,
                    renaming: self.renamable(*id),
                }),
            ),
            Key::Skill(id, skill) => {
                let info = sim.character_info(EntityId(*id))?;
                let level = info.job.as_ref()?.level(skill);
                (
                    *id,
                    B::Character(CharacterEvent::Skill {
                        skill: skill.clone(),
                        change: Some((true, level)),
                    }),
                )
            }
            Key::Experience(id) => {
                let info = sim.character_info(EntityId(*id))?;
                (
                    *id,
                    B::Character(CharacterEvent::Experience {
                        points: info.experience,
                        talent_points: info.additional_talent_points,
                    }),
                )
            }
            Key::Decals(id) => {
                let decals = sim.net_decals(EntityId(*id));
                let state = |d: &NetDecal| DecalState {
                    prefab: d.prefab,
                    sprite: u8::try_from(d.sprite).unwrap_or(0),
                    x: Quant(d.at[0]),
                    y: Quant(d.at[1]),
                    scale: Quant(d.scale.clamp(0.0, 2.0)),
                    alpha: Quant(d.alpha.clamp(0.0, 1.0)),
                };
                let decals = decals.iter().map(state).collect();
                (*id, B::Hull(HullEvent::Decals(decals)))
            }
            Key::Paint(id, sector) => {
                let Some(Layout::Hull(count)) = self.layouts.get(*id) else {
                    return None;
                };
                (*id, B::Hull(paint_event(sim, *id, *sector, *count)?))
            }
            Key::Talents(id) => {
                let talents = sim.active_talents(EntityId(*id));
                let state = |t: &String| TalentState {
                    added_this_round: true,
                    talent: identifier_hash(t),
                };
                let all = talents.iter().map(state).collect();
                (*id, B::Character(CharacterEvent::Talents(all)))
            }
            Key::RefundPoints(id) => {
                let points = sim.character_info(EntityId(*id))?.talents.refund_points;
                (*id, B::Character(CharacterEvent::RefundPoints(points)))
            }
            Key::Hull(id) => (*id, B::Hull(HullEvent::Status(hull_status(sim, *id)?))),
            Key::Wall(id) => {
                let wall = sim.wall(EntityId(*id))?;
                let damage = wall
                    .sections
                    .iter()
                    .map(|s| Quant((s.damage / wall.max_health).clamp(0.0, 1.0)))
                    .collect();
                (*id, B::Wall(WallEvent(damage)))
            }
            Key::Offer(id) => {
                let interaction = match self.offers.get(id) {
                    Some(true) => OFFERS_TALK,
                    Some(false) => OFFERS_EXAMINE,
                    None => 0,
                };
                let body = if self.items.contains_key(id) {
                    B::Item(ItemEvent::CampaignInteraction(Some(interaction)))
                } else {
                    B::Character(CharacterEvent::CampaignInteraction {
                        interaction,
                        needs_consciousness: true,
                        merchant: None,
                    })
                };
                (*id, body)
            }
            Key::CircuitBox(item) | Key::BoxSelection(item) => {
                let (index, bx) = BoxWatch::now(sim, *item)?;
                let news = if matches!(key, Key::CircuitBox(_)) {
                    everything(sim, bx)
                } else {
                    selection_news(bx, &sim.circuit_box_selection(EntityId(*item)))
                };
                let event = ItemEvent::Component {
                    index: i32::try_from(index).ok()?,
                    state: ComponentState::CircuitBox(news),
                };
                (*item, B::Item(event))
            }
            Key::Map(key) => self.map.body(sim, &self.layouts, key)?,
            Key::People(id, key) => (*id, B::Character(self.people.body(sim, *id, key)?)),
            Key::LevelWall(index) => {
                let damage = sim.level_wall_states().get(usize::from(*index))?.damage;
                let event = LevelEvent::Wall {
                    index: *index,
                    damage: (damage.clamp(0.0, 1.0) * 255.0) as u8,
                };
                (self.layouts.level_id()?, B::Level(event))
            }
        };
        Some(EntityEvent {
            entity_id: id,
            type_hash: 0,
            body: self.bytes(id, &body)?,
        })
    }

    /// The number an original client knows an item's prefab by.
    #[must_use]
    pub fn prefab_id(&self, sim: &Simulation, item: u16) -> Option<u32> {
        let prefab = sim.net_item(EntityId(item))?.prefab;
        Some(self.content.prefabs.items.get(prefab)?.uint_id)
    }

    fn slot_items(
        &self,
        sim: &Simulation,
        owner: u16,
        component: usize,
        start: usize,
    ) -> Option<InventorySlots> {
        let inventory = sim.net_inventory(EntityId(owner), component)?;
        let slots = sim.net_slots(inventory);
        Some(InventorySlots {
            start: u8::try_from(start).ok()?,
            slots: slots
                .iter()
                .skip(start)
                .take(MAX_SLOTS)
                .map(|s| SlotItems(s.iter().map(|i| i.0).collect()))
                .collect(),
        })
    }
}

fn event_bytes(layouts: &Layouts, id: u16, body: &EntityEventBody) -> Option<Vec<u8>> {
    let mut w = BitWriter::new();
    match layouts.write(id, body, &mut w) {
        Ok(()) => Some(w.finish()),
        Err(e) => {
            tracing::warn!("an event for {id} cannot be written: {e}");
            None
        }
    }
}

fn sim_has(sim: &Simulation, id: u16) -> bool {
    sim.net_entity(EntityId(id)).is_some()
}

fn hull_status(sim: &Simulation, id: u16) -> Option<HullStatus> {
    let hull = sim.net_hull(EntityId(id))?;
    let fraction = |v: f32| -> Fraction { Quant(v.clamp(0.0, 1.0)) };
    Some(HullStatus {
        oxygen: Quant(hull.oxygen),
        water: hull.water,
        fires: hull
            .fires
            .iter()
            .take(16)
            .map(|f| FireState {
                x: fraction(f.x),
                y: fraction(f.y),
                width: fraction(f.width),
            })
            .collect(),
    })
}
