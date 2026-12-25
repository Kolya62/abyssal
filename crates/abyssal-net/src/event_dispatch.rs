// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which body an entity event has: the table from entity ids to event layouts, and the one entry
//! point that reads or writes an event by its target's id.
//!
//! Rules: `docs/specs/net-entity-events.md` §2, §6.
//!
//! The wire never says what an entity is. Both sides know it, because they built the same round
//! ([`Layouts::add_round`]) and follow the spawner's events ([`Layouts::follow`]).

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::level_objects::{LevelObjectPrefab, LevelObjectPrefabs};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::{EntityKind, Submarine};
use abyssal_world::level::Level;
use abyssal_world::round::{BuiltRound, RoundContent};

use crate::bitstream::{BitReader, BitWriter};
use crate::character_events::{CharacterEvent, CharacterLayout};
use crate::codec::{read_wire, write_wire};
use crate::entity_spawner::{SPAWNER_ENTITY_ID, SpawnerEvent};
use crate::error::{NetError, NetResult};
use crate::item_events::{ItemEvent, ItemLayout};
use crate::map_events::{
    HullEvent, LevelEvent, LevelObjectEvent, LevelObjectLayout, RespawnEvent, SubmarineEvent,
    WallEvent,
};

/// The reserved id of the respawn manager.
pub const RESPAWN_MANAGER_ID: u16 = 65534;

/// Edge length of a hull's background section (px).
const SECTION_SIZE: i32 = 16;

/// What an entity's events look like.
#[derive(Debug, Clone)]
pub enum Layout {
    /// An item.
    Item(Arc<ItemLayout>),
    /// A character.
    Character(CharacterLayout),
    /// A hull with so many background sections.
    Hull(usize),
    /// A wall.
    Wall,
    /// A submarine.
    Submarine,
    /// The level, with so many moving walls.
    Level(usize),
    /// The level's objects.
    LevelObjects(Arc<[LevelObjectLayout]>),
    /// Loaded, but never the target of an event (gaps, waypoints, …).
    Silent,
}

/// A decoded entity event.
#[derive(Debug, Clone, PartialEq)]
pub enum EntityEventBody {
    /// Something was created or removed.
    Spawner(SpawnerEvent),
    /// The respawn shuttle.
    Respawn(RespawnEvent),
    /// An item's event.
    Item(ItemEvent),
    /// A character's event.
    Character(CharacterEvent),
    /// A hull's event.
    Hull(HullEvent),
    /// A wall's damage.
    Wall(WallEvent),
    /// A submarine's event.
    Submarine(SubmarineEvent),
    /// The level's event.
    Level(LevelEvent),
    /// A level object's state.
    LevelObject(LevelObjectEvent),
}

/// The layouts of every entity of a round.
#[derive(Debug, Clone)]
pub struct Layouts {
    prefabs: Arc<MapPrefabs>,
    characters: Arc<CharacterPrefabs>,
    entities: HashMap<u16, Layout>,
    /// One layout per item prefab, made when the first such item appears.
    items: HashMap<usize, Arc<ItemLayout>>,
    /// Teams with a respawn state: 2 in PvP, else 1.
    respawn_teams: usize,
}

impl Layouts {
    /// An empty table over the round's content.
    #[must_use]
    pub fn new(content: &RoundContent) -> Self {
        Self {
            prefabs: Arc::clone(&content.prefabs),
            characters: Arc::clone(&content.characters),
            entities: HashMap::new(),
            items: HashMap::new(),
            respawn_teams: 1,
        }
    }

    /// The table of a freshly built round.
    #[must_use]
    pub fn of_round(content: &RoundContent, round: &BuiltRound) -> Self {
        let mut layouts = Self::new(content);
        layouts.add_round(round, content.level_objects.as_deref());
        if round.sim.duel().is_some() {
            layouts.set_respawn_teams(2);
        }
        // What the missions brought is in no file.
        for item in round.sim.net_items() {
            if layouts.get(item.id.0).is_none() {
                layouts.add_item(item.id.0, item.prefab);
            }
        }
        for id in round.sim.character_ids() {
            if let Some(c) = round
                .sim
                .net_character(id)
                .filter(|_| layouts.get(id.0).is_none())
            {
                layouts.add_character(id.0, &c.species, &c.seed);
            }
        }
        layouts
    }

    /// The layout of an entity.
    #[must_use]
    pub fn get(&self, id: u16) -> Option<&Layout> {
        self.entities.get(&id)
    }

    /// The entity that tells of the level's walls.
    #[must_use]
    pub fn level_id(&self) -> Option<u16> {
        let is_level = |(_, l): &(&u16, &Layout)| matches!(l, Layout::Level(_));
        self.entities.iter().find(is_level).map(|(&id, _)| id)
    }

    /// The entity that tells of the level's objects, and what each of them sends.
    #[must_use]
    pub fn level_objects(&self) -> Option<(u16, &[LevelObjectLayout])> {
        self.entities.iter().find_map(|(&id, l)| match l {
            Layout::LevelObjects(objects) => Some((id, &**objects)),
            _ => None,
        })
    }

    /// Sets the number of respawning teams (2 in PvP).
    pub fn set_respawn_teams(&mut self, teams: usize) {
        self.respawn_teams = teams;
    }

    /// Adds an item of prefab `prefab`.
    pub fn add_item(&mut self, id: u16, prefab: usize) {
        let Some(def) = self.prefabs.items.get(prefab) else {
            return;
        };
        let layout = self
            .items
            .entry(prefab)
            .or_insert_with(|| Arc::new(ItemLayout::from_prefab(def)));
        self.entities.insert(id, Layout::Item(Arc::clone(layout)));
    }

    /// Adds a character; `seed` decides between the health configurations of its species.
    pub fn add_character(&mut self, id: u16, species: &str, seed: &str) {
        let limb_healths = self.limb_healths(species, seed);
        self.entities
            .insert(id, Layout::Character(CharacterLayout { limb_healths }));
    }

    /// How many limb healths a character of `species` with `seed` has.
    fn limb_healths(&self, species: &str, seed: &str) -> i32 {
        let Some(prefab) = self.characters.get(species) else {
            tracing::warn!("no species \"{species}\"");
            return 1;
        };
        i32::try_from(prefab.health_config(seed).limbs.len()).unwrap_or(1)
    }

    /// Forgets an entity.
    pub fn remove(&mut self, id: u16) {
        self.entities.remove(&id);
    }

    /// Adds everything a round consists of when it starts.
    pub fn add_round(&mut self, round: &BuiltRound, objects: Option<&LevelObjectPrefabs>) {
        for sub in &round.records.submarines {
            self.add_submarine(sub);
        }
        if let Some(level) = round.level.level.as_deref() {
            self.add_level(level, objects);
        }
    }

    /// Adds a submarine and everything in it.
    pub fn add_submarine(&mut self, sub: &Submarine) {
        self.entities.insert(sub.id.0, Layout::Submarine);
        for e in &sub.entities {
            let layout = match &e.kind {
                EntityKind::Item(item) => {
                    self.add_item(e.id.0, item.prefab);
                    continue;
                }
                EntityKind::Structure(_) => Layout::Wall,
                EntityKind::Hull(_) => {
                    let sections = (e.rect.w / SECTION_SIZE) * (e.rect.h / SECTION_SIZE);
                    Layout::Hull(usize::try_from(sections).unwrap_or(0))
                }
                _ => Layout::Silent,
            };
            self.entities.insert(e.id.0, layout);
        }
    }

    /// Adds an entity whose events look like this.
    pub fn insert(&mut self, id: u16, layout: Layout) {
        self.entities.insert(id, layout);
    }

    fn add_level(&mut self, level: &Level, objects: Option<&LevelObjectPrefabs>) {
        if let Some(id) = level.entity_id {
            let moving = level.extra_walls.iter().filter(|w| !w.body.is_static);
            self.entities.insert(id.0, Layout::Level(moving.count()));
        }
        if let (Some(id), Some(prefabs)) = (level.object_manager_id, objects) {
            let layouts = level
                .objects
                .iter()
                .map(|o| object_layout(&prefabs.prefabs[o.prefab]))
                .collect();
            self.entities.insert(id.0, Layout::LevelObjects(layouts));
        }
        for waypoint in level.waypoints.iter().filter_map(|w| w.entity_id) {
            self.entities.insert(waypoint.0, Layout::Silent);
        }
        for item in &level.contents.items {
            self.add_item(item.id.0, item.prefab);
        }
    }

    /// Keeps the table up to date with what the spawner says.
    pub fn follow(&mut self, event: &SpawnerEvent) {
        match event {
            SpawnerEvent::Remove { entity_id } => self.remove(*entity_id),
            SpawnerEvent::SpawnItem(item) => {
                let prefab = self
                    .prefabs
                    .find_item_for_sub(&item.prefab_identifier, &item.prefab_original_name);
                match prefab {
                    Some(prefab) => self.add_item(item.entity_id, prefab),
                    None => tracing::warn!(
                        "no item prefab \"{}\" for the item {}",
                        item.prefab_identifier,
                        item.entity_id
                    ),
                }
            }
            SpawnerEvent::SpawnCharacter(c) => {
                self.add_character(c.entity_id, &c.species_name, &c.seed);
            }
        }
    }

    /// Reads the event body of entity `id`.
    pub fn read(&self, id: u16, r: &mut BitReader) -> NetResult<EntityEventBody> {
        use EntityEventBody as B;
        if id == SPAWNER_ENTITY_ID {
            let limbs = |species: &str, seed: &str| self.limb_healths(species, seed);
            return SpawnerEvent::read(&limbs, r).map(B::Spawner);
        }
        if id == RESPAWN_MANAGER_ID {
            return RespawnEvent::read(self.respawn_teams, r).map(B::Respawn);
        }
        Ok(match self.known(id)? {
            Layout::Item(layout) => B::Item(ItemEvent::read(layout, r)?),
            Layout::Character(layout) => B::Character(CharacterEvent::read(*layout, r)?),
            Layout::Hull(sections) => B::Hull(HullEvent::read(*sections, r)?),
            Layout::Wall => B::Wall(read_wire(r)?),
            Layout::Submarine => B::Submarine(read_wire(r)?),
            Layout::Level(moving) => B::Level(LevelEvent::read(*moving, r)?),
            Layout::LevelObjects(objects) => B::LevelObject(LevelObjectEvent::read(objects, r)?),
            Layout::Silent => return Err(no_events(id)),
        })
    }

    /// Writes the event body of entity `id`.
    pub fn write(&self, id: u16, body: &EntityEventBody, w: &mut BitWriter) -> NetResult<()> {
        use EntityEventBody as B;
        match body {
            B::Spawner(e) => e.write(&|species, seed| self.limb_healths(species, seed), w),
            B::Respawn(e) => e.write(w),
            B::Wall(e) => {
                write_wire(e, w);
                Ok(())
            }
            B::Submarine(e) => {
                write_wire(e, w);
                Ok(())
            }
            B::Item(_) | B::Character(_) | B::Hull(_) | B::Level(_) | B::LevelObject(_) => {
                match (body, self.known(id)?) {
                    (B::Item(e), Layout::Item(layout)) => e.write(layout, w),
                    (B::Character(e), Layout::Character(layout)) => e.write(*layout, w),
                    (B::Hull(e), Layout::Hull(sections)) => e.write(*sections, w),
                    (B::Level(e), Layout::Level(moving)) => e.write(*moving, w),
                    (B::LevelObject(e), Layout::LevelObjects(objects)) => e.write(objects, w),
                    _ => Err(NetError::Malformed(format!(
                        "the event does not belong to the entity {id}"
                    ))),
                }
            }
        }
    }

    fn known(&self, id: u16) -> NetResult<&Layout> {
        self.get(id)
            .ok_or_else(|| NetError::Malformed(format!("an event for the unknown entity {id}")))
    }
}

fn no_events(id: u16) -> NetError {
    NetError::Malformed(format!("the entity {id} has no events"))
}

/// What a level object sends: its health if it takes damage, and the synced triggers.
#[must_use]
pub fn object_layout(prefab: &LevelObjectPrefab) -> LevelObjectLayout {
    if prefab.triggers.is_empty() {
        return LevelObjectLayout::default();
    }
    let number = |el: &abyssal_xml::Element, name: &str| {
        el.attr(name)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(0.0)
    };
    LevelObjectLayout {
        takes_damage: prefab.take_level_wall_damage,
        triggers: prefab
            .triggers
            .iter()
            .map(|t| &t.element)
            .filter(|el| {
                el.attr("networksyncing")
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
            })
            .map(|el| {
                (
                    number(el, "forcefluctuationstrength") > 0.0,
                    number(el, "staytriggereddelay") > 0.0,
                )
            })
            .collect(),
    }
}
