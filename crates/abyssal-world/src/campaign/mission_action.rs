// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `MissionAction` on the campaign map: finding (or making) the location,
//! unlocking the mission there, discovering it and setting the expiry.
//!
//! Rules: `docs/specs/event-actions.md` §8.3–§8.5; `docs/specs/missions.md`
//! §4.5 item 2.
//!
//! Actions of a mission's result have that mission as their parent: it gives
//! the start of the search and the origin.

use std::sync::Arc;

use abyssal_content::events::actions::{MissionActionDef, MissionTarget};
use abyssal_content::home_harbor::events::MissionPlace;
use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::MtRandom;

use crate::home_harbor::Outpost;
use crate::home_harbor::outpost::settle;
use crate::map::missions::{self, Mission, TagOptions};
use crate::map::rules::{ChangeTypeOptions, change_type};
use crate::map::{CampaignMap, Location, MapContent, MapTexts};

// Matches original behaviour: an empty location is only turned into a new
// one from this distance on (event-actions.md §8.4).
const CREATE_DISTANCE: i32 = 3;

/// The unlocked mission.
#[derive(Debug, Clone)]
pub struct Unlocked {
    /// The location that offers it.
    pub location: usize,
    /// Its prefab.
    pub prefab: Arc<MissionPrefab>,
}

/// What the DLC's `MissionActionExtended` asks of the place.
fn place_fits(l: &Location, place: MissionPlace) -> bool {
    let has = |f: fn(&Outpost) -> bool| l.outpost.as_deref().is_some_and(f);
    (!place.owned || has(|o| o.player_owned)) && (!place.shortcut || has(|o| o.has_shortcut))
}

/// One search for a location (§8.4).
struct Search<'a> {
    map: &'a CampaignMap,
    content: &'a MapContent,
    def: &'a MissionActionDef,
    types: &'a [&'a str],
    min_distance: i32,
    max_distance: i32,
    further: bool,
    /// Looking for a location to change: its type must be changeable, its
    /// faction does not matter.
    to_change: bool,
    difficulty_max: f32,
    position_max: f32,
}

impl Search<'_> {
    fn valid(&self, start: usize, location: usize, distance: i32) -> bool {
        let (Some(l), Some(s)) = (
            self.map.locations.get(location),
            self.map.locations.get(start),
        ) else {
            return false;
        };
        let def = self.def;
        let is = |f: &Option<String>| {
            f.as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case(&def.required_faction))
        };
        let difficulty = l.level.as_ref().map_or(0.0, |d| d.difficulty);
        let position = l.position[0] / self.map.width.max(1) as f32;
        let biome = l.biome.as_deref().unwrap_or("");
        let has = |t: &str| self.types.iter().any(|x| x.eq_ignore_ascii_case(t));
        !(def.disallow_gates && l.is_gate_between_biomes)
            && !(self.to_change && l.type_changes_blocked(self.content))
            && (self.to_change
                || def.required_faction.is_empty()
                || is(&l.faction)
                || is(&l.secondary_faction))
            && difficulty >= def.difficulty[0]
            && difficulty <= self.difficulty_max
            && position >= def.map_position[0]
            && position <= self.position_max
            && (def.allowed_biomes.is_empty()
                || def
                    .allowed_biomes
                    .iter()
                    .any(|b| b.eq_ignore_ascii_case(biome)))
            && (has(&l.location_type)
                || (has("anyoutpost") && l.has_outpost(self.content, self.map.radiation.as_ref())))
            && distance >= self.min_distance
            && !(self.further && l.position[0] < s.position[0])
            && place_fits(l, def.place)
    }

    /// The breadth-first walk from `start`. A neighbour in the same ring
    /// that was not visited yet comes up again in the next one (the
    /// original's behaviour; it can become valid by the larger distance).
    fn run(&self, start: usize) -> Option<usize> {
        if self.def.location_types.is_empty() && self.min_distance <= 1 {
            return Some(start);
        }
        let mut checked = vec![false; self.map.locations.len()];
        let mut ring = vec![start];
        let mut distance = 0;
        while !ring.is_empty() && distance <= self.max_distance {
            let mut next: Vec<usize> = Vec::new();
            for &l in &ring {
                if let Some(c) = checked.get_mut(l) {
                    *c = true;
                }
                if self.valid(start, l, distance) {
                    return Some(l);
                }
                let connections = self.map.locations.get(l).map(|l| &l.connections[..]);
                for &c in connections.unwrap_or_default() {
                    let Some(c) = self.map.connections.get(c) else {
                        continue;
                    };
                    let other = c.other(l);
                    if checked.get(other) == Some(&false) && !next.contains(&other) {
                        next.push(other);
                    }
                }
            }
            distance += 1;
            ring = next;
        }
        None
    }
}

/// Finds the location, or turns another one into it (§8.4
/// "Find-or-create").
fn find_or_create(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    def: &MissionActionDef,
    start: usize,
    max_distance: i32,
    unsynced: &mut MtRandom,
) -> Option<usize> {
    let types: Vec<&str> = def.location_types.iter().map(String::as_str).collect();
    let find = |map: &CampaignMap, further: bool| {
        Search {
            map,
            content,
            def,
            types: &types,
            min_distance: def.min_distance,
            max_distance,
            further,
            to_change: false,
            difficulty_max: def.difficulty[1],
            position_max: def.map_position[1],
        }
        .run(start)
    };
    let found = find(map, def.further_on_map)
        .or_else(|| def.further_on_map.then(|| find(map, false)).flatten());
    if found.is_some() || !def.create_location {
        return found;
    }
    let Some(&new_type) = types.first() else {
        tracing::error!("MissionAction: CreateLocationIfNotFound needs a location type");
        return None;
    };
    let min_distance = def.min_distance.max(CREATE_DISTANCE).min(max_distance);
    let find = |types: &[&str], further: bool, limits: bool| {
        Search {
            map,
            content,
            def,
            types,
            min_distance,
            max_distance,
            further,
            to_change: true,
            difficulty_max: if limits { def.difficulty[1] } else { f32::MAX },
            position_max: if limits { def.map_position[1] } else { 1.0 },
        }
        .run(start)
    };
    let limited = def.difficulty[1] < f32::MAX || def.map_position[1] < 1.0;
    let changed = find(&["none"], true, true)
        .or_else(|| find(&["none"], false, true))
        .or_else(|| find(&["anyoutpost"], false, true))
        .or_else(|| limited.then(|| find(&["none"], false, false)).flatten())?;
    let Some(type_index) = content.location_type_index(new_type) else {
        tracing::error!("MissionAction: no location type \"{new_type}\"");
        return None;
    };
    let critically_radiated = map.locations[changed].is_critically_radiated(map.radiation.as_ref());
    tracing::info!(
        "turning {} into a location of the type {new_type} for a mission",
        map.locations[changed].display_name
    );
    change_type(
        content,
        texts,
        &mut map.locations[changed],
        type_index,
        ChangeTypeOptions {
            create_stores: true,
            unlock_missions: def.unlock_initial,
            critically_radiated,
        },
        unsynced,
    );
    missions::settle(map, content, unsynced);
    if !def.required_faction.is_empty() {
        map.locations[changed].faction = content
            .faction(&def.required_faction)
            .map(|f| f.identifier.clone());
    }
    Some(changed)
}

/// Unlocks the action's mission at `location` (§8.5), by identifier or tag.
fn unlock<'m>(
    map: &'m mut CampaignMap,
    content: &MapContent,
    def: &MissionActionDef,
    location: usize,
    forced: Option<usize>,
    generator: &mut MtRandom,
    unsynced: &mut MtRandom,
) -> Option<&'m mut Mission> {
    if !def.identifier.is_empty() {
        missions::unlock_by_identifier(map, content, location, &def.identifier, forced, unsynced)
    } else if !def.tag.is_empty() {
        let options = TagOptions {
            generator: Some(generator),
            forced,
            difficulty: None,
        };
        missions::unlock_by_tag(map, content, location, &def.tag, options, unsynced)
    } else {
        None
    }
}

/// Where a mission action's target location is: the parent mission's first
/// or second location, else the current one.
pub fn target_location(
    map: &CampaignMap,
    target: MissionTarget,
    parent: Option<&Mission>,
) -> Option<usize> {
    let of_parent = |i: usize| parent.map(|p| p.locations[i]);
    match target {
        MissionTarget::Default => None,
        MissionTarget::MissionStartLocation => of_parent(0),
        MissionTarget::MissionEndLocation => of_parent(1),
    }
    .or(map.current_location)
}

/// Runs a `MissionAction` (§8.3). `generator` is the action's own, `parent`
/// the mission whose result runs it.
#[allow(clippy::too_many_arguments)]
pub fn run(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    def: &MissionActionDef,
    generator: &mut MtRandom,
    unsynced: &mut MtRandom,
    parent: Option<&Mission>,
) -> Option<Unlocked> {
    let what = if def.identifier.is_empty() {
        &def.tag
    } else {
        &def.identifier
    };
    let current = map.current_location?;
    let start = target_location(map, def.target, parent)?;
    let mut target = find_or_create(map, content, texts, def, start, def.max_distance, unsynced);
    if target.is_none() && def.create_location && def.max_distance < i32::MAX {
        target = find_or_create(map, content, texts, def, start, i32::MAX, unsynced);
    }
    let Some(target) = target else {
        tracing::warn!("no suitable location to unlock the mission \"{what}\" ({def:?})");
        return None;
    };
    let mut origin = current;
    let mut location = target;
    let mission = if def.in_level_leading_there {
        // Every connection gets a key from the generator, in order (§8.3).
        let mut order: Vec<(i32, usize)> = map
            .locations
            .get(target)
            .map(|l| &l.connections[..])
            .unwrap_or_default()
            .iter()
            .map(|&c| (generator.next_int(), c))
            .collect();
        order.sort_by_key(|(k, _)| *k);
        let found = order.into_iter().find(|&(_, c)| {
            let Some(from) = map.connections.get(c).map(|c| c.other(target)) else {
                return false;
            };
            let wanted = |p: &MissionPrefab| {
                if def.identifier.is_empty() {
                    p.has_tag(&def.tag)
                } else {
                    p.identifier.eq_ignore_ascii_case(&def.identifier)
                }
            };
            let fits = content
                .missions
                .prefabs
                .iter()
                .any(|p| wanted(p) && missions::allowed(map, content, p, from, target));
            location = from;
            fits && unlock(map, content, def, from, Some(c), generator, unsynced).is_some()
        });
        if found.is_none() {
            tracing::warn!("the mission \"{what}\" fits no level leading to its location");
        }
        origin = location;
        found.and_then(|_| {
            map.locations
                .get_mut(location)?
                .missions
                .available_mut()
                .last_mut()
        })
    } else {
        unlock(map, content, def, target, None, generator, unsynced)
    }?;
    mission.origin = match parent {
        Some(p) => p.origin,
        None => Some(origin),
    };
    if def.expire_after > 0 && mission.prefab.time_limit < 0 {
        mission.steps_until_expiry = def.expire_after;
    }
    let prefab = Arc::clone(&mission.prefab);
    let [from, to] = mission.locations;
    if def.place.makes_shortcut {
        settle(map, content);
        if let Some(o) = &mut map.locations[target].outpost {
            o.has_shortcut = true;
        }
    }
    if def.mark_discovered {
        map.discover(location);
    }
    let name = |i: usize| map.locations.get(i).map_or("", |l| &l.display_name);
    if from == to {
        tracing::info!("mission {} unlocked in {}", prefab.identifier, name(from));
    } else {
        tracing::info!(
            "mission {} unlocked between {} and {}",
            prefab.identifier,
            name(from),
            name(to)
        );
    }
    Some(Unlocked { location, prefab })
}

#[cfg(test)]
#[path = "mission_action_tests.rs"]
mod tests;
