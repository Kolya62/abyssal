// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign map's records: the map, locations, connections, level data
//! and radiation.
//!
//! Rules: `docs/specs/campaign-map.md` §5, §7, §8, §12.

use abyssal_xml::RawElement;

use std::sync::Arc;

use super::content::{LevelType, MapContent, id_eq};
use crate::level::data::LevelDataError;
use crate::level::params::{ChoiceError, LevelGenContent};

/// The level data a location or connection owns (§5).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelData {
    /// Seed text, hashed by the level generator.
    pub seed: String,
    /// `Outpost` or `LocationConnection`.
    pub level_type: LevelType,
    /// Difficulty 0…100.
    pub difficulty: f32,
    /// Biome identifier.
    pub biome: String,
    /// Level generation parameter set identifier (empty if none could be chosen).
    pub generation_params: String,
    /// Width and height (multiples of 2000 when generated).
    pub size: [i32; 2],
    /// Depth of the level top in game units.
    pub initial_depth: i32,
    /// Beacon station (connections).
    pub has_beacon_station: bool,
    /// Beacon active.
    pub is_beacon_active: bool,
    /// Hunting grounds (connections).
    pub has_hunting_grounds: bool,
    /// Hunting grounds when generated.
    pub originally_had_hunting_grounds: bool,
    /// Forced outpost generation parameters (end locations; not saved).
    pub forced_outpost_params: Option<String>,
    /// Event history (identifiers, in order).
    pub event_history: Vec<String>,
    /// Non-repeatable events.
    pub non_repeatable_events: Vec<String>,
    /// Finished events: (set identifier, count).
    pub finished_events: Vec<(String, i32)>,
    /// Exhausted event sets.
    pub exhausted_event_sets: Vec<String>,
    /// Legacy `EventsExhausted`: every set exhausted until the next world step.
    pub events_exhausted: bool,
    /// The `FinishedEvents` element this was loaded from (kept when unchanged).
    pub finished_source: Option<RawElement>,
    /// The element this was loaded from (unknown data is written back).
    pub source: Option<RawElement>,
}

impl LevelData {
    /// The record of a level that only one round knows.
    pub fn of_generation(data: &crate::level::LevelData) -> Self {
        Self {
            seed: data.seed.clone(),
            level_type: data.level_type,
            difficulty: data.difficulty,
            biome: data.biome.identifier.clone(),
            generation_params: data.params.identifier.clone(),
            size: [data.size.0, data.size.1],
            initial_depth: data.initial_depth,
            has_beacon_station: data.has_beacon_station,
            is_beacon_active: data.is_beacon_active,
            has_hunting_grounds: data.has_hunting_grounds,
            originally_had_hunting_grounds: data.originally_had_hunting_grounds,
            forced_outpost_params: None,
            event_history: Vec::new(),
            non_repeatable_events: Vec::new(),
            finished_events: Vec::new(),
            exhausted_event_sets: Vec::new(),
            events_exhausted: false,
            finished_source: None,
            source: None,
        }
    }

    /// The record as level generation takes it (`level-generation.md` §2.1
    /// item 4): the parameter set by identifier or old identifier (missing:
    /// reported, then the first set of the same type, else the first at
    /// all) and the biome (missing: reported, then the first biome). The
    /// saved size and depth are used as they are.
    pub fn to_generation_data(
        &self,
        content: &LevelGenContent,
        warnings: &mut Vec<String>,
    ) -> Result<crate::level::LevelData, LevelDataError> {
        let params = match content.params(&self.generation_params) {
            Some(p) => Arc::clone(p),
            None => {
                warnings.push(format!(
                    "unknown level generation parameters \"{}\"",
                    self.generation_params
                ));
                content
                    .params
                    .iter()
                    .find(|p| p.level_type == self.level_type)
                    .or(content.params.first())
                    .cloned()
                    .ok_or(LevelDataError::Choice(ChoiceError::NoParameters))?
            }
        };
        let biome = match content.biome(&self.biome) {
            Some(b) => Arc::clone(b),
            None => {
                warnings.push(format!("unknown biome \"{}\"", self.biome));
                content
                    .biomes
                    .first()
                    .cloned()
                    .ok_or(LevelDataError::NoBiome)?
            }
        };
        Ok(crate::level::LevelData {
            seed: self.seed.clone(),
            level_type: self.level_type,
            difficulty: self.difficulty,
            biome,
            params,
            size: (self.size[0], self.size[1]),
            initial_depth: self.initial_depth,
            has_beacon_station: self.has_beacon_station,
            is_beacon_active: self.is_beacon_active,
            has_hunting_grounds: self.has_hunting_grounds,
            originally_had_hunting_grounds: self.originally_had_hunting_grounds,
            min_main_path_width: None,
        })
    }
}

/// A killed outpost character (§9.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KilledCharacter {
    /// Character identifier (`id`, kept as text).
    pub id: String,
    /// `WorldStepsSinceKilled`.
    pub world_steps_since_killed: i32,
}

/// An item taken from an outpost (§7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenItem {
    /// Item identifier.
    pub identifier: String,
    /// Original entity id.
    pub original_id: u16,
    /// Container index.
    pub container_index: i32,
    /// Outpost module index.
    pub module_index: u16,
}

/// A pending location type change (§9.4, §13.2).
#[derive(Debug, Clone, PartialEq)]
pub enum PendingTypeChange {
    /// A rule of the current type by index.
    Rule {
        /// Rule index.
        index: usize,
        /// Remaining delay.
        timer: i32,
    },
    /// A change caused by a mission.
    Mission {
        /// Mission identifier.
        identifier: String,
        /// Remaining delay.
        timer: i32,
    },
}

/// A mission identifier or tag a location unlocks initially (§3.8): the
/// pick, which generation draws on the synced stream. `missions::settle`
/// unlocks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitialMission {
    /// A mission by identifier.
    Identifier(String),
    /// A random mission with this tag.
    Tag(String),
}

/// A location (§7).
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    /// Location type identifier.
    pub location_type: String,
    /// Original type (set at the end of the campaign start).
    pub original_type: String,
    /// Name identifier (a text key, or the raw name for legacy content).
    pub name_identifier: String,
    /// Name format index (0 for new locations, as observed for forced names).
    pub name_format_index: i32,
    /// Raw name (legacy content).
    pub raw_name: Option<String>,
    /// Display name in the current language.
    pub display_name: String,
    /// Map position.
    pub position: [f32; 2],
    /// Biome identifier.
    pub biome: Option<String>,
    /// The location's own level.
    pub level: Option<LevelData>,
    /// Left end of a gate between zones.
    pub is_gate_between_biomes: bool,
    /// Faction.
    pub faction: Option<String>,
    /// Secondary faction.
    pub secondary_faction: Option<String>,
    /// Faction at the campaign start.
    pub original_faction: Option<String>,
    /// Faction before the last type change.
    pub previous_faction: Option<String>,
    /// `PriceMultiplier`.
    pub price_multiplier: f32,
    /// `MechanicalPriceMultiplier`.
    pub mechanical_price_multiplier: f32,
    /// `TimesVisited`.
    pub times_visited: i32,
    /// `WorldStepsSinceVisited`.
    pub world_steps_since_visited: i32,
    /// `turnsinradiation`.
    pub turns_in_radiation: i32,
    /// `InitialPopulation` (−1 = unknown).
    pub initial_population: i32,
    /// `BasePopulation` (−1 = unknown).
    pub base_population: i32,
    /// Killed characters.
    pub killed_characters: Vec<KilledCharacter>,
    /// Taken items.
    pub taken_items: Vec<TakenItem>,
    /// `TimeSinceLastTypeChange`.
    pub time_since_last_type_change: i32,
    /// `locationtypechangecooldown`.
    pub type_change_cooldown: i32,
    /// Pending type change.
    pub pending_type_change: Option<PendingTypeChange>,
    /// Proximity timers: ((rule, modifier), value).
    pub proximity_timers: Vec<((usize, usize), i32)>,
    /// `LastTypeChangeMessage`.
    pub last_type_change_message: Option<String>,
    /// Indices of this location's connections, in order.
    pub connections: Vec<usize>,
    /// Type changes forbidden (the location before the end; not saved).
    pub forbid_type_changes: bool,
    /// Portrait id (drawing only; not saved).
    pub portrait_id: i32,
    /// Initial missions picked by generation or a type change and not
    /// unlocked yet (`missions::settle`; not saved).
    pub initial_missions: Vec<InitialMission>,
    /// The missions offered here (`missions.md` §4.1).
    pub missions: super::missions::LocationMissions,
    /// Stores, store keys and lifetime supply (`store.md` §3).
    pub stores: crate::store::LocationStores,
    /// What the Home & Harbor DLC keeps of it.
    pub outpost: Option<Box<crate::home_harbor::Outpost>>,
    /// The element this was loaded from: unknown attributes and children.
    pub source: Option<RawElement>,
}

impl Location {
    /// A new location of `location_type` at `position` with default state.
    pub fn new(location_type: &str, position: [f32; 2]) -> Self {
        Self {
            location_type: location_type.to_owned(),
            original_type: location_type.to_owned(),
            name_identifier: String::new(),
            name_format_index: 0,
            raw_name: None,
            display_name: String::new(),
            position,
            biome: None,
            level: None,
            is_gate_between_biomes: false,
            faction: None,
            secondary_faction: None,
            original_faction: None,
            previous_faction: None,
            price_multiplier: 1.0,
            mechanical_price_multiplier: 1.0,
            times_visited: 0,
            world_steps_since_visited: 0,
            turns_in_radiation: 0,
            initial_population: -1,
            base_population: -1,
            killed_characters: Vec::new(),
            taken_items: Vec::new(),
            time_since_last_type_change: 0,
            type_change_cooldown: 0,
            pending_type_change: None,
            proximity_timers: Vec::new(),
            last_type_change_message: None,
            connections: Vec::new(),
            forbid_type_changes: false,
            portrait_id: 0,
            initial_missions: Vec::new(),
            missions: super::missions::LocationMissions::default(),
            stores: crate::store::LocationStores::default(),
            outpost: None,
            source: None,
        }
    }

    /// True if the location's type has an outpost and it is not critically
    /// radiated (§7).
    pub fn has_outpost(&self, content: &MapContent, radiation: Option<&Radiation>) -> bool {
        content
            .location_type(&self.location_type)
            .is_some_and(|t| t.has_outpost)
            && !self.is_critically_radiated(radiation)
    }

    /// Radiation has reached the location (§12).
    pub fn is_radiated(&self, radiation: Option<&Radiation>) -> bool {
        radiation.is_some_and(|r| r.enabled && r.amount > self.position[0])
    }

    /// Turns in radiation above the threshold, when the map has radiation (§12).
    pub fn is_critically_radiated(&self, radiation: Option<&Radiation>) -> bool {
        radiation.is_some_and(|r| self.turns_in_radiation > r.critical_threshold)
    }

    /// Nothing may change the type now (§9.4 "Applying"): the location, its
    /// type or one of its missions forbids it.
    pub fn type_changes_blocked(&self, content: &MapContent) -> bool {
        self.forbid_type_changes
            || content
                .location_type(&self.location_type)
                .is_some_and(|t| t.disallow_location_type_changes)
            || self.missions.block_type_changes()
    }

    /// The `type` value written by the type key.
    pub fn is_type(&self, id: &str) -> bool {
        id_eq(&self.location_type, id)
    }
}

/// A connection between two locations (§4.6, §13.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Connection {
    /// First and second location (indices).
    pub locations: [usize; 2],
    /// Length when created (never updated, §4.6).
    pub length: f32,
    /// Biome identifier.
    pub biome: Option<String>,
    /// Difficulty.
    pub difficulty: f32,
    /// The connection's level.
    pub level: Option<LevelData>,
    /// Passed by the crew.
    pub passed: bool,
    /// Locked gate.
    pub locked: bool,
    /// The element this was loaded from.
    pub source: Option<RawElement>,
}

impl Connection {
    /// The other end seen from `location`.
    pub fn other(&self, location: usize) -> usize {
        if self.locations[0] == location {
            self.locations[1]
        } else {
            self.locations[0]
        }
    }
}

/// Radiation state (§12).
#[derive(Debug, Clone, PartialEq)]
pub struct Radiation {
    /// Current amount (map x up to which the map is irradiated).
    pub amount: f32,
    /// Enabled.
    pub enabled: bool,
    /// Critical threshold (turns), from the parameters.
    pub critical_threshold: i32,
    /// The element this was loaded from.
    pub source: Option<RawElement>,
}

/// The campaign map (§4, §13).
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignMap {
    /// Map seed.
    pub seed: String,
    /// Width (map units).
    pub width: i32,
    /// Height.
    pub height: i32,
    /// Locations in list order.
    pub locations: Vec<Location>,
    /// Connections in list order.
    pub connections: Vec<Connection>,
    /// Start location.
    pub start_location: Option<usize>,
    /// End locations in order.
    pub end_locations: Vec<usize>,
    /// Current location.
    pub current_location: Option<usize>,
    /// Selected destination.
    pub selected_location: Option<usize>,
    /// Selected connection.
    pub selected_connection: Option<usize>,
    /// `currentlocationconnection` as loaded or set by the campaign (§13.1);
    /// `None` = not written.
    pub current_location_connection: Option<i32>,
    /// World steps so far.
    pub world_step_count: i32,
    /// Discovered locations in order.
    pub discovered: Vec<usize>,
    /// Visited locations in order.
    pub visited: Vec<usize>,
    /// Locations visited only remotely.
    pub visited_remotely: Vec<usize>,
    /// The location with the largest x among the discovered.
    pub furthest_discovered: Option<usize>,
    /// The save predates discovery/visit order tracking (§8).
    pub order_tracking_unknown: bool,
    /// Radiation, when the parameters have it.
    pub radiation: Option<Radiation>,
    /// Version stamp the map was loaded with (`None` for a new map).
    pub loaded_version: Option<String>,
    /// The `discovered` element this was loaded from.
    pub discovered_source: Option<RawElement>,
    /// The `visited` element this was loaded from.
    pub visited_source: Option<RawElement>,
    /// The element this was loaded from.
    pub source: Option<RawElement>,
}

impl CampaignMap {
    /// A map that only knows these places: a lobby round has no campaign, but
    /// its missions still name where they lead.
    pub fn of_places(locations: Vec<Location>) -> Self {
        Self {
            seed: String::new(),
            width: 0,
            height: 0,
            locations,
            connections: Vec::new(),
            start_location: None,
            end_locations: Vec::new(),
            current_location: None,
            selected_location: None,
            selected_connection: None,
            current_location_connection: None,
            world_step_count: 0,
            discovered: Vec::new(),
            visited: Vec::new(),
            visited_remotely: Vec::new(),
            furthest_discovered: None,
            order_tracking_unknown: false,
            radiation: None,
            loaded_version: None,
            discovered_source: None,
            visited_source: None,
            source: None,
        }
    }

    /// The connection between two locations, if any.
    pub fn connection_between(&self, a: usize, b: usize) -> Option<usize> {
        self.locations
            .get(a)?
            .connections
            .iter()
            .copied()
            .find(|c| {
                self.connections
                    .get(*c)
                    .is_some_and(|c| c.locations.contains(&a) && c.locations.contains(&b))
            })
    }

    /// Discover a location (§8): append once, update the furthest one.
    pub fn discover(&mut self, location: usize) {
        if !self.discovered.contains(&location) {
            self.discovered.push(location);
        }
        let x = |i: usize| self.locations.get(i).map_or(f32::MIN, |l| l.position[0]);
        if self.furthest_discovered.is_none_or(|f| x(location) > x(f)) {
            self.furthest_discovered = Some(location);
        }
    }

    /// Visit a location (§8).
    pub fn visit(&mut self, location: usize, reset_time: bool, count: bool, remote: bool) {
        if let Some(l) = self.locations.get_mut(location) {
            if reset_time {
                l.world_steps_since_visited = 0;
            }
            if count {
                l.times_visited += 1;
            }
        }
        if !remote {
            self.visited_remotely.retain(|i| *i != location);
        }
        if !self.visited.contains(&location) {
            self.visited.push(location);
            if remote {
                self.visited_remotely.push(location);
            }
        }
    }
}
