// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character infos in the simulation: the info attached to a character,
//! effective skill levels, skill gain, ID cards and their access rule, crew
//! spawn points, job items and the sub editor test-mode crew.
//!
//! Rules: docs/specs/character-info.md (§4.5 effective skill, §4.6 skill
//! gain, §6 spawning from an info, §7 spawn points, §8 job items, §9 ID
//! cards, §10 test mode). The record itself and its creation live in
//! `abyssal_content::jobs`.
//!
//! Design: an [`Info`] component on the character entity holds the
//! [`CharacterInfo`]; [`Crew`] holds the job content and the game mode
//! flags; [`InfoLibrary`] holds per item prefab facts (wearable skill
//! modifiers and stats, ID card defaults); [`SubAccess`] holds per
//! submarine team data for the card check. Infos are created on the
//! unsynced stream; [`SyncedRng`] stands in for the server-and-client
//! stream (wearable variants, spawn point fallbacks).

pub mod crew;
pub mod idcard;
pub mod skills;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::characters::appearance::HeadChoice;
use abyssal_content::jobs::{CharacterInfo, CrewContent, InfoIdCounter, Team};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::{MtRandom, string_to_int};
use abyssal_xml::values;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::EntityId;
use crate::sim::{EntityIndex, GameId, Simulation};

pub use crew::SpawnPoint;
pub use idcard::IdCard;
pub use skills::{skill_level, stat_value};

/// The info of a character (`character-info.md` §1, §6).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Info(pub CharacterInfo);

/// The crew content and the game mode the infos live in.
#[derive(Resource, Debug, Clone)]
pub struct Crew {
    /// Jobs, skill settings, traits and names.
    pub content: Arc<CrewContent>,
    /// A campaign: no single-round skill gain multiplier (§4.4).
    pub campaign: bool,
    /// A PvP mode (job items, skill ranges, ID card tags).
    pub pvp: bool,
    /// The info id counter (§5.7).
    pub ids: InfoIdCounter,
}

impl Default for Crew {
    fn default() -> Self {
        Self {
            content: Arc::new(CrewContent::default()),
            campaign: false,
            pvp: false,
            ids: InfoIdCounter::default(),
        }
    }
}

/// Stand-in for the server-and-client stream (`character-info.md` §11):
/// wearable variants of job items and spawn point fallbacks draw from it.
#[derive(Resource, Debug, Clone)]
pub struct SyncedRng(pub MtRandom);

/// Something infos did that the client shows (skill notifications, §4.6
/// step 6).
#[derive(Debug, Clone, PartialEq)]
pub enum InfoEvent {
    /// A skill level changed.
    SkillChanged {
        /// The character.
        character: EntityId,
        /// Skill identifier.
        skill: String,
        /// Level before.
        old: f32,
        /// Level after.
        new: f32,
        /// The caller asked for a notification.
        force_notification: bool,
    },
}

/// Info events not yet taken by the client.
#[derive(Resource, Debug, Default)]
pub struct InfoEvents(pub Vec<InfoEvent>);

/// A wearable's skill modifiers and stat values (§4.5).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WearableData {
    /// `<SkillModifier skillidentifier skillvalue>`: (lower-case id, sum).
    pub skill_modifiers: Vec<(String, f32)>,
    /// `<StatValue stattype value>`: (lower-case stat type, sum).
    pub stat_values: Vec<(String, f32)>,
    /// `variants` (sprite variants, §8.1 step 5).
    pub variants: i32,
}

/// Per item prefab facts infos need.
#[derive(Resource, Debug, Default)]
pub struct InfoLibrary {
    /// Item prefab index by lower-cased name (job items fall back to it).
    pub by_name: HashMap<String, usize>,
    /// Item prefab index by lower-cased identifier.
    pub by_identifier: HashMap<String, usize>,
    /// Wearable components of each prefab (component order).
    pub wearables: Vec<Vec<WearableData>>,
    /// The `<IdCard>` element of each prefab, if any.
    pub id_cards: Vec<Option<abyssal_xml::Element>>,
}

impl InfoLibrary {
    /// Builds the library from the item prefabs.
    pub fn build(prefabs: &MapPrefabs) -> Self {
        let mut out = Self::default();
        for (i, p) in prefabs.items.iter().enumerate() {
            out.by_identifier
                .entry(p.identifier.to_lowercase())
                .or_insert(i);
            if !p.name.trim().is_empty() {
                out.by_name.entry(p.name.trim().to_lowercase()).or_insert(i);
            }
            let mut wearables = Vec::new();
            let mut card = None;
            for c in &p.components {
                if c.name.eq_ignore_ascii_case("wearable") {
                    wearables.push(read_wearable(&c.element));
                } else if c.name.eq_ignore_ascii_case("idcard") && card.is_none() {
                    card = Some(c.element.clone());
                }
            }
            out.wearables.push(wearables);
            out.id_cards.push(card);
        }
        out
    }

    /// An item prefab by identifier, else by name (§8.1 step 2).
    pub fn find(&self, identifier: &str) -> Option<usize> {
        let key = identifier.trim().to_lowercase();
        self.by_identifier
            .get(&key)
            .or_else(|| self.by_name.get(&key))
            .copied()
    }
}

fn read_wearable(el: &abyssal_xml::Element) -> WearableData {
    let mut w = WearableData {
        variants: el
            .attr("variants")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(0),
        ..WearableData::default()
    };
    let f = |e: &abyssal_xml::Element, name: &str| {
        e.attr(name)
            .and_then(|v| values::parse_f32(v).ok())
            .unwrap_or(0.0)
    };
    for child in &el.children {
        if child.is("skillmodifier") {
            let id = child
                .attr("skillidentifier")
                .unwrap_or("")
                .trim()
                .to_lowercase();
            add(&mut w.skill_modifiers, id, f(child, "skillvalue"));
        } else if child.is("statvalue") {
            let id = child.attr("stattype").unwrap_or("").trim().to_lowercase();
            add(&mut w.stat_values, id, f(child, "value"));
        }
    }
    w
}

fn add(list: &mut Vec<(String, f32)>, id: String, v: f32) {
    match list.iter_mut().find(|(k, _)| *k == id) {
        Some((_, s)) => *s += v,
        None => list.push((id, v)),
    }
}

/// Team and access data of one submarine (§9.3).
#[derive(Debug, Clone, PartialEq)]
pub struct SubInfo {
    /// Team.
    pub team: Team,
    /// An outpost (or outpost module).
    pub outpost: bool,
    /// A respawn shuttle (cards always pass).
    pub respawn_shuttle: bool,
    /// `StringToInt(level seed + sub name)` (no level: the name only).
    pub specific_id: i32,
    /// Missions may require submarine-specific cards (runtime flag).
    pub require_specific_cards: bool,
    /// The parent submarine of a linked sub.
    pub parent: Option<usize>,
}

/// Per submarine access data, by submarine index.
#[derive(Resource, Debug, Default, Clone)]
pub struct SubAccess(pub Vec<SubInfo>);

/// Fills the info resources from the loaded submarines.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let library = InfoLibrary::build(prefabs);
    let subs = records
        .submarines
        .iter()
        .map(|s| {
            let t = s.sub_type.to_ascii_lowercase();
            SubInfo {
                team: Team::None,
                outpost: t == "outpost" || t == "outpostmodule",
                respawn_shuttle: false,
                specific_id: string_to_int(&s.name),
                require_specific_cards: false,
                parent: s.parent,
            }
        })
        .collect();
    // ID cards placed in the submarine: prefab values overlaid by the saved
    // component element.
    let mut cards = Vec::new();
    {
        let index = world.resource::<EntityIndex>();
        for sub in &records.submarines {
            for e in &sub.entities {
                let crate::EntityKind::Item(item) = &e.kind else {
                    continue;
                };
                let Some(Some(def)) = library.id_cards.get(item.prefab) else {
                    continue;
                };
                let Some(entity) = index.get(e.id) else {
                    continue;
                };
                let saved = prefabs
                    .items
                    .get(item.prefab)
                    .and_then(|p| {
                        p.components
                            .iter()
                            .position(|c| c.name.eq_ignore_ascii_case("idcard"))
                    })
                    .and_then(|k| item.components.get(k).cloned().flatten());
                let mut card = IdCard::from_element(def);
                if let Some(saved) = saved {
                    card.overlay(&saved);
                }
                cards.push((entity, card));
            }
        }
    }
    for (entity, card) in cards {
        world.entity_mut(entity).insert(card);
    }
    world.insert_resource(library);
    world.insert_resource(SubAccess(subs));
    world.insert_resource(crew::WayPoints::build(records));
    world.insert_resource(Crew::default());
    world.insert_resource(InfoEvents::default());
    world.insert_resource(SyncedRng(MtRandom::from_u32(0x5eed_0001)));
}

/// The info of a character entity.
pub fn info_of(world: &World, e: Entity) -> Option<&CharacterInfo> {
    world.get::<Info>(e).map(|i| &i.0)
}

/// The team of a character (the info's team; `None` without one).
pub fn team_of(world: &World, e: Entity) -> Team {
    info_of(world, e).map_or(Team::None, |i| i.team)
}

/// What the client needs of a character's info.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoSnapshot {
    /// Display name.
    pub name: String,
    /// Job identifier.
    pub job: Option<String>,
    /// Head choice (indices into the species' head data).
    pub head: Option<HeadChoice>,
    /// Head preset tags, lower case (gendered sounds, sprite tags).
    pub head_tags: Vec<String>,
    /// Team.
    pub team: Team,
}

/// The info snapshot of a character entity.
pub fn snapshot_of(world: &World, e: Entity) -> Option<InfoSnapshot> {
    let info = info_of(world, e)?;
    Some(InfoSnapshot {
        name: info.display_name().to_owned(),
        job: info.job.as_ref().map(|j| j.identifier().to_owned()),
        head: info.head.as_ref().map(|h| h.choice),
        head_tags: info.head_tags().to_vec(),
        team: info.team,
    })
}

fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

impl Simulation {
    /// Replaces the crew content (jobs, skill settings, names, traits) and
    /// the game mode flags.
    pub fn set_crew_content(&mut self, content: Arc<CrewContent>, campaign: bool, pvp: bool) {
        let mut crew = self.world_mut().resource_mut::<Crew>();
        crew.content = content;
        crew.campaign = campaign;
        crew.pvp = pvp;
    }

    /// The crew content.
    pub fn crew_content(&self) -> Arc<CrewContent> {
        self.world().resource::<Crew>().content.clone()
    }

    /// Attaches (or replaces) a character's info; the health container
    /// takes the job's vitality modifier (`character-health.md` §4.1).
    pub fn set_character_info(&mut self, character: EntityId, info: CharacterInfo) -> bool {
        let Some(e) = entity_of(self.world(), character) else {
            return false;
        };
        if self
            .world()
            .get::<crate::sim::characters::Character>(e)
            .is_none()
        {
            return false;
        }
        let modifier = info.job.as_ref().map(|j| j.prefab.vitality_modifier);
        self.world_mut().entity_mut(e).insert(Info(info));
        crew::apply_vitality_modifier(self.world_mut(), character, modifier);
        true
    }

    /// A character's info.
    pub fn character_info(&self, character: EntityId) -> Option<&CharacterInfo> {
        let e = entity_of(self.world(), character)?;
        info_of(self.world(), e)
    }

    /// A character's info snapshot.
    pub fn character_info_snapshot(&self, character: EntityId) -> Option<InfoSnapshot> {
        let e = entity_of(self.world(), character)?;
        snapshot_of(self.world(), e)
    }

    /// The effective skill level of a character (§4.5).
    pub fn skill_level(&self, character: EntityId, skill: &str) -> f32 {
        entity_of(self.world(), character).map_or(0.0, |e| skill_level(self.world(), e, skill))
    }

    /// Sets one job skill level of a character (console `setskill`, tests;
    /// §4.6 "set skill level"). False without an info with a job.
    pub fn set_character_skill(&mut self, character: EntityId, skill: &str, level: f32) -> bool {
        let Some(e) = entity_of(self.world(), character) else {
            return false;
        };
        skills::set_skill_level(self.world_mut(), e, skill, level)
    }

    /// Info events since the last call (skill notifications).
    pub fn take_info_events(&mut self) -> Vec<InfoEvent> {
        self.world_mut()
            .get_resource_mut::<InfoEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// Per submarine access data (teams, outposts, card ids).
    pub fn sub_access_mut(&mut self) -> bevy_ecs::world::Mut<'_, SubAccess> {
        self.world_mut().resource_mut::<SubAccess>()
    }
}
