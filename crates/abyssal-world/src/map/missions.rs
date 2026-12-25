// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions as the campaign map offers them: instances in the lists of the
//! locations, unlocking them by identifier or tag, where they take place,
//! what replaces or blocks them, world steps and removal, and their
//! `<missions>` element.
//!
//! Rules: `docs/specs/missions.md` §2.6, §3, §4 (without the automatic
//! missions: [`super::automatic`]), §8. The missions of a round are listed
//! by [`super::round_list`]; `crate::missions` plays them.

use std::sync::Arc;

use abyssal_content::missions::{CompletionCondition, MissionClass, MissionPrefab};
use abyssal_core::random::{MtRandom, weighted_index};
use abyssal_xml::RawElement;
use abyssal_xml::format::bool_x;
use abyssal_xml::lossless::RawNode;

use super::content::{MapContent, id_eq};
use super::model::{CampaignMap, InitialMission, Location};
use super::save::{Out, boolean, int, int_list};

// Matches original behaviour: the weight of a connection to a location that
// wants to be a mission destination and is none yet (`missions.md` §4.4).
const GUARANTEED_WEIGHT: f32 = 100_000.0;

/// A mission offered at a location (§3.1).
#[derive(Debug, Clone)]
pub struct Mission {
    /// The prefab.
    pub prefab: Arc<MissionPrefab>,
    /// L0 (the location that offers it) and L1 (its destination); equal for a
    /// mission inside the location.
    pub locations: [usize; 2],
    /// The location credited for "location" reputation rewards.
    pub origin: Option<usize>,
    /// The path of a multi-level mission (empty = none).
    pub path: Vec<usize>,
    /// State (0 outside rounds).
    pub state: i32,
    /// Completed.
    pub completed: bool,
    /// Failed.
    pub failed: bool,
    /// Counts as failed and is removed, whatever else happened.
    pub force_failure: bool,
    /// Is never removed.
    pub force_retry: bool,
    /// Rounds it was played in.
    pub times_attempted: i32,
    /// World steps since it was unlocked.
    pub steps_since_unlocked: i32,
    /// World steps until it expires (−1 = never).
    pub steps_until_expiry: i32,
    /// In the location's selected list. The list is always in the order of
    /// the available list, so a flag is enough.
    pub selected: bool,
    /// In the running round's list (not saved).
    pub in_round: bool,
    /// Its place in the running round's list. The round plays its own copy
    /// of the mission and writes the state back here.
    pub round_slot: Option<usize>,
    /// Its start message was shown in this session (never reset, §3.1).
    pub start_message_shown: bool,
    /// The element this was loaded from.
    pub source: Option<RawElement>,
}

impl PartialEq for Mission {
    fn eq(&self, o: &Self) -> bool {
        id_eq(&self.prefab.identifier, &o.prefab.identifier)
            && self.locations == o.locations
            && self.origin == o.origin
            && self.path == o.path
            && self.state == o.state
            && (self.completed, self.failed) == (o.completed, o.failed)
            && (self.force_failure, self.force_retry) == (o.force_failure, o.force_retry)
            && self.times_attempted == o.times_attempted
            && self.steps_since_unlocked == o.steps_since_unlocked
            && self.steps_until_expiry == o.steps_until_expiry
            && self.selected == o.selected
    }
}

impl Mission {
    /// A new mission between two locations.
    pub fn new(prefab: &Arc<MissionPrefab>, locations: [usize; 2]) -> Self {
        Self {
            prefab: Arc::clone(prefab),
            locations,
            origin: Some(locations[0]),
            path: Vec::new(),
            state: 0,
            completed: false,
            failed: false,
            force_failure: false,
            force_retry: false,
            times_attempted: 0,
            steps_since_unlocked: 0,
            steps_until_expiry: -1,
            selected: false,
            in_round: false,
            round_slot: None,
            start_message_shown: false,
            source: None,
        }
    }

    /// More legs of the path follow after this one (§3.9).
    pub fn more_path(&self) -> bool {
        self.path.len() > 2
    }

    /// It takes place inside a location (an outpost level).
    pub fn in_location(&self) -> bool {
        self.locations[0] == self.locations[1]
    }

    /// The final destination (§3.9).
    pub fn destination(&self) -> usize {
        match self.path.as_slice() {
            [_, .., last] => *last,
            _ => self.locations[1],
        }
    }

    /// Shown in menus (the instance rule, §3.4).
    pub fn shown_in_menus(&self) -> bool {
        if self.prefab.show_in_menus_after_state > -1 {
            self.state >= self.prefab.show_in_menus_after_state
        } else {
            self.prefab.show_in_menus
        }
    }

    /// It keeps its location from changing type (§3.5).
    pub fn blocks_type_changes(&self) -> bool {
        self.prefab.block_type_changes && !self.completed
    }

    /// Removed from its location when the list is next read (§3.7).
    pub fn removable(&self) -> bool {
        !self.force_retry
            && (self.force_failure
                || self.completed
                || (self.failed && !self.prefab.allow_retry)
                || self.steps_until_expiry == 0)
    }

    /// The reward in a campaign with this `MissionRewardMultiplier` (§3.3),
    /// for the classes whose base reward is the prefab's.
    pub fn reward(&self, multiplier: f32) -> i32 {
        (self.prefab.reward as f32 * multiplier).round_ties_even() as i32
    }

    fn involves(&self, ends: [usize; 2]) -> bool {
        self.locations.contains(&ends[0]) && self.locations.contains(&ends[1])
    }

    /// One world step (§3.6). `count_expiry` = not at the round's location
    /// and not played this round.
    /// Returns whether its time limit gave it a result.
    fn world_step(&mut self, count_expiry: bool) -> bool {
        self.steps_since_unlocked = self.steps_since_unlocked.saturating_add(1);
        if count_expiry && self.steps_until_expiry > 0 && !self.completed {
            self.steps_until_expiry -= 1;
        }
        let limit = self.prefab.time_limit;
        if self.completed || limit < 0 || self.steps_since_unlocked < limit {
            return false;
        }
        if !self.prefab.complete_on_time_limit {
            self.failed = true;
        } else if self.failed {
            return false;
        } else {
            self.completed = true;
        }
        tracing::info!(
            "mission {} reached its time limit ({})",
            self.prefab.identifier,
            if self.completed {
                "completed"
            } else {
                "failed"
            }
        );
        true
    }
}

/// A mission that got its result between rounds or from a change of the map:
/// its rewards or actions (§6.6 "Completion step", "Failure step") still
/// have to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The mission.
    pub mission: Mission,
    /// Completed (else failed).
    pub completed: bool,
}

/// The missions of a location (§4.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocationMissions {
    list: Vec<Mission>,
    /// The `missions` element this was loaded from: the known missions cut
    /// out, the records of missing prefabs still in it.
    source: Option<RawElement>,
    /// Results whose steps have not run yet ([`take_outcomes`]).
    outcomes: Vec<Outcome>,
}

impl LocationMissions {
    /// The available missions in list order (§4.1, §3.7).
    pub fn available(&self) -> impl Iterator<Item = &Mission> {
        self.list.iter().filter(|m| !m.removable())
    }

    /// The selected missions in list order.
    pub fn selected(&self) -> impl Iterator<Item = &Mission> {
        self.available().filter(|m| m.selected)
    }

    /// The missions whose end was not dealt with yet.
    pub fn ended(&self) -> impl Iterator<Item = &Mission> {
        self.outcomes.iter().map(|o| &o.mission)
    }

    /// Drops the missions that are over (§3.7).
    pub fn prune(&mut self) {
        self.list.retain(|m| !m.removable());
    }

    /// The available missions, for changing them.
    pub fn available_mut(&mut self) -> &mut Vec<Mission> {
        self.prune();
        &mut self.list
    }

    /// Removes every mission.
    pub fn clear(&mut self) {
        *self = Self {
            outcomes: std::mem::take(&mut self.outcomes),
            ..Self::default()
        };
    }

    /// Takes the state of the round's missions over (`round_slot` → the
    /// round's copy).
    pub(crate) fn update_from<'a>(&mut self, source: impl Fn(usize) -> Option<&'a Mission>) {
        for m in &mut self.list {
            let Some(from) = m.round_slot.and_then(&source) else {
                continue;
            };
            if !id_eq(&m.prefab.identifier, &from.prefab.identifier) {
                continue;
            }
            m.state = from.state;
            m.completed = from.completed;
            m.failed = from.failed;
            m.force_failure = from.force_failure;
            m.force_retry = from.force_retry;
            m.times_attempted = from.times_attempted;
            m.start_message_shown = from.start_message_shown;
        }
    }

    /// Some mission keeps the location's type (§3.5).
    pub fn block_type_changes(&self) -> bool {
        self.list.iter().any(Mission::blocks_type_changes)
    }

    /// Takes the raw element of a location for [`instantiate_loaded`].
    pub(super) fn from_source(source: Option<RawElement>) -> Self {
        Self {
            list: Vec::new(),
            source,
            outcomes: Vec::new(),
        }
    }

    /// **Add** (§4.2): a mission that allows no others clears the list.
    fn add(&mut self, mission: Mission) {
        self.prune();
        if !mission.prefab.allow_other_missions {
            self.clear();
        }
        self.list.push(mission);
    }

    fn blocked(&self) -> bool {
        self.available().any(|m| !m.prefab.allow_other_missions)
    }

    fn has_prefab(&self, p: &MissionPrefab) -> bool {
        self.available()
            .any(|m| id_eq(&m.prefab.identifier, &p.identifier))
    }

    /// Replacing and blocking (§4.3); false = the new mission is blocked.
    fn make_room(&mut self, new: &Mission) -> bool {
        self.prune();
        if new.prefab.replace_others {
            self.list
                .retain(|m| !(m.prefab.replaceable_by_others && m.involves(new.locations)));
        }
        let rival = self.list.iter().position(|m| {
            m.prefab.disallow_same_type
                && m.prefab.same_type(&new.prefab)
                && m.involves(new.locations)
        });
        match rival {
            None => true,
            Some(i) if self.list[i].prefab.replaceable_by_same_type => {
                self.list.remove(i);
                true
            }
            Some(_) => false,
        }
    }
}

/// `Allowed(from, to)` (§2.6).
pub fn allowed(
    map: &CampaignMap,
    content: &MapContent,
    prefab: &MissionPrefab,
    from: usize,
    to: usize,
) -> bool {
    let (Some(a), Some(b)) = (map.locations.get(from), map.locations.get(to)) else {
        return false;
    };
    let any_outpost = |l: &Location| {
        l.has_outpost(content, map.radiation.as_ref())
            && content
                .location_type(&l.location_type)
                .is_some_and(|t| t.valid_for_any_outpost)
    };
    if from == to {
        let wanted = &prefab.required_location_faction;
        if !wanted.is_empty() && !a.faction.as_deref().is_some_and(|f| id_eq(f, wanted)) {
            return false;
        }
        return prefab.allowed_locations.iter().any(|t| {
            id_eq(t, "any") || a.is_type(t) || (id_eq(t, "anyoutpost") && any_outpost(a))
        });
    }
    let end = |t: &str, l: &Location| {
        id_eq(t, "any")
            || l.is_type(t)
            || (id_eq(t, "anyoutpost") && any_outpost(l) && !l.is_type("abandoned"))
    };
    prefab
        .allowed_connections
        .iter()
        .any(|c| end(&c.from, a) && end(&c.to, b))
}

/// The missions in a connection (§4.1): each end's missions to the other.
pub fn in_connection(map: &CampaignMap, connection: usize) -> Vec<&Mission> {
    let Some(c) = map.connections.get(connection) else {
        return Vec::new();
    };
    let [a, b] = c.locations;
    let to = |from: usize, dest: usize| {
        map.locations
            .get(from)
            .into_iter()
            .flat_map(|l| l.missions.available())
            .filter(move |m| m.locations[1] == dest)
    };
    to(a, b).chain(to(b, a)).collect()
}

/// The weight of a connection as the place of a new mission (§4.4).
fn connection_weight(
    map: &CampaignMap,
    content: &MapContent,
    location: usize,
    connection: usize,
) -> f32 {
    let (Some(here), Some(c)) = (map.locations.get(location), map.connections.get(connection))
    else {
        return 0.0;
    };
    let other = c.other(location);
    let Some(there) = map.locations.get(other) else {
        return 0.0;
    };
    let visible = here
        .missions
        .available()
        .filter(|m| m.shown_in_menus() && m.locations.contains(&other))
        .count();
    let ty = content.location_type(&there.location_type);
    if visible == 0 && ty.is_some_and(|t| t.guarantee_as_mission_destination) {
        return GUARANTEED_WEIGHT;
    }
    let mut w: f32 = if c.passed { 0.2 } else { 1.0 };
    let dx = there.position[0] - here.position[0];
    let first_zone = here
        .biome
        .as_deref()
        .and_then(|b| content.biome(b))
        .is_some_and(|b| b.allowed_zones.contains(&1));
    if first_zone {
        if dx < 0.0 {
            w *= 0.1;
        } else {
            w += (2.0 - w) * (dx / 300.0).clamp(0.0, 1.0);
        }
    } else if dx > 0.0 {
        w *= 2.0;
    }
    if visible > 0 {
        w /= (visible * 2) as f32;
    }
    let radiated = map
        .radiation
        .as_ref()
        .is_some_and(|r| r.enabled && r.amount - there.position[0] > 0.0);
    if radiated {
        w *= 0.001;
    }
    w.clamp(0.0001, 2.0) * ty.map_or(1.0, |t| t.mission_destination_preferability)
}

/// Where a new mission takes place (§4.4).
enum Place {
    /// In the location.
    Here,
    /// In a connection.
    Connection(usize),
}

fn choose_place(
    map: &CampaignMap,
    content: &MapContent,
    location: usize,
    prefab: &MissionPrefab,
    unsynced: &mut MtRandom,
) -> Option<Place> {
    if allowed(map, content, prefab, location, location) {
        return Some(Place::Here);
    }
    if !prefab.allowed_locations.is_empty() && prefab.allowed_connections.is_empty() {
        return None;
    }
    let all = &map.locations.get(location)?.connections;
    let mut suitable: Vec<usize> = all
        .iter()
        .copied()
        .filter(|&c| {
            map.connections
                .get(c)
                .is_some_and(|x| allowed(map, content, prefab, location, x.other(location)))
                && !in_connection(map, c)
                    .iter()
                    .any(|m| m.prefab.disallow_same_type && m.prefab.same_type(prefab))
        })
        .collect();
    if suitable.is_empty() {
        suitable.clone_from(all);
    }
    let weights: Vec<f32> = suitable
        .iter()
        .map(|&c| connection_weight(map, content, location, c))
        .collect();
    weighted_index(unsynced, &weights).map(|i| Place::Connection(suitable[i]))
}

/// The level data of the place is adjusted for the mission (§6.1): only
/// beacon missions do.
pub(super) fn adjust_level(map: &mut CampaignMap, location: usize, mission: &Mission) {
    if mission.prefab.class != Some(MissionClass::Beacon) {
        return;
    }
    let level = if mission.locations[1] == location {
        map.locations
            .get_mut(location)
            .and_then(|l| l.level.as_mut())
    } else {
        map.connection_between(location, mission.locations[1])
            .and_then(|c| map.connections.get_mut(c))
            .and_then(|c| c.level.as_mut())
    };
    if let Some(l) = level {
        l.has_beacon_station = true;
        l.is_beacon_active = false;
    }
}

/// Creates a mission of `prefab` at `location` and adds it when nothing
/// forbids it (§4.2 steps from "create" on). `forced`: the connection it
/// must take place in.
fn create(
    map: &mut CampaignMap,
    content: &MapContent,
    location: usize,
    prefab: &Arc<MissionPrefab>,
    forced: Option<usize>,
    unsynced: &mut MtRandom,
) -> bool {
    let place = match forced {
        Some(c) => Some(Place::Connection(c)),
        None => choose_place(map, content, location, prefab, unsynced),
    };
    let other = match place {
        Some(Place::Here) => Some(location),
        Some(Place::Connection(c)) => map.connections.get(c).map(|c| c.other(location)),
        None => None,
    };
    // A mission of an unknown class cannot be created (§2.2).
    let (Some(other), true) = (other, prefab.class.is_some()) else {
        tracing::error!(
            "failed to unlock mission \"{}\": no suitable location or connection",
            prefab.identifier
        );
        return false;
    };
    let mission = Mission::new(prefab, [location, other]);
    // Creating it adjusts the level data even if it is not added below.
    adjust_level(map, location, &mission);
    if !prefab.allow_multiple {
        // Automatic missions are played from either end (§4.2.1).
        let ends = [
            Some(location),
            prefab.selected_automatically().then_some(other),
        ];
        let duplicate = ends.into_iter().flatten().any(|l| {
            map.locations.get(l).is_some_and(|l| {
                l.missions.available().any(|m| {
                    id_eq(&m.prefab.identifier, &prefab.identifier) && m.involves(mission.locations)
                })
            })
        });
        if duplicate {
            return false;
        }
    }
    let Some(l) = map.locations.get_mut(location) else {
        return false;
    };
    if !l.missions.make_room(&mission) {
        return false;
    }
    l.missions.add(mission);
    true
}

/// A mission that was just added is the last of its location's list.
fn added(map: &mut CampaignMap, location: usize, ok: bool) -> Option<&mut Mission> {
    if !ok {
        return None;
    }
    map.locations.get_mut(location)?.missions.list.last_mut()
}

/// Unlocks a mission by identifier (§4.2); returns the new mission.
pub fn unlock_by_identifier<'m>(
    map: &'m mut CampaignMap,
    content: &MapContent,
    location: usize,
    identifier: &str,
    forced: Option<usize>,
    unsynced: &mut MtRandom,
) -> Option<&'m mut Mission> {
    let missions = &map.locations.get(location)?.missions;
    if missions.blocked() {
        return None;
    }
    let Some(prefab) = content.missions.get(identifier) else {
        tracing::error!("failed to unlock the mission \"{identifier}\": it does not exist");
        return None;
    };
    if !prefab.allow_multiple && missions.has_prefab(prefab) {
        return None;
    }
    let ok = create(map, content, location, prefab, forced, unsynced);
    added(map, location, ok)
}

/// Options of unlocking by tag.
#[derive(Default)]
pub struct TagOptions<'a> {
    /// The generator of the weighted pick (`None` = the unsynced stream).
    pub generator: Option<&'a mut MtRandom>,
    /// The connection the mission must take place in.
    pub forced: Option<usize>,
    /// Used instead of the location's own level difficulty.
    pub difficulty: Option<f32>,
}

/// Unlocks a random mission with a tag (§4.2); returns the new mission.
pub fn unlock_by_tag<'m>(
    map: &'m mut CampaignMap,
    content: &MapContent,
    location: usize,
    tag: &str,
    options: TagOptions<'_>,
    unsynced: &mut MtRandom,
) -> Option<&'m mut Mission> {
    let loc = map.locations.get(location)?;
    if loc.missions.blocked() {
        return None;
    }
    let candidates = content.missions.with_tag(tag);
    if candidates.is_empty() {
        tracing::error!("failed to unlock a mission with the tag \"{tag}\": no such mission");
        return None;
    }
    let unused: Vec<&Arc<MissionPrefab>> = candidates
        .into_iter()
        .filter(|p| p.allow_multiple || !loc.missions.has_prefab(p))
        .collect();
    if unused.is_empty() {
        tracing::info!(
            "no mission with the tag \"{tag}\" unlocked at {}: it already has them",
            loc.display_name
        );
        return None;
    }
    let mut suitable: Vec<&Arc<MissionPrefab>> = unused
        .iter()
        .copied()
        .filter(|p| {
            loc.connections.iter().any(|&c| {
                map.connections
                    .get(c)
                    .is_some_and(|c| allowed(map, content, p, location, c.other(location)))
                    || allowed(map, content, p, location, location)
            })
        })
        .collect();
    if let Some(c) = options.forced {
        let there = in_connection(map, c);
        suitable.retain(|p| !p.disallow_same_type || !there.iter().any(|m| m.prefab.same_type(p)));
        if suitable.is_empty() {
            return None;
        }
    }
    if suitable.is_empty() {
        suitable = unused;
    }
    let difficulty = options
        .difficulty
        .or_else(|| loc.level.as_ref().map(|l| l.difficulty))
        .unwrap_or(0.0);
    let fitting: Vec<_> = suitable
        .iter()
        .copied()
        .filter(|p| p.allows_difficulty(difficulty))
        .collect();
    if fitting.is_empty() {
        tracing::warn!(
            "no mission with the tag \"{tag}\" for the level difficulty {difficulty}; ignoring it"
        );
    } else {
        suitable = fitting;
    }
    let weights: Vec<f32> = suitable.iter().map(|p| p.commonness as f32).collect();
    let pick = match options.generator {
        Some(g) => weighted_index(g, &weights),
        None => weighted_index(unsynced, &weights),
    };
    let prefab = Arc::clone(suitable.get(pick?)?);
    let ok = create(map, content, location, &prefab, options.forced, unsynced);
    added(map, location, ok)
}

/// Finishes type changes and map generation: unlocks the initial missions
/// that were picked (`campaign-map.md` §3.8) and re-checks the destinations
/// of every available mission (§3.8). Without mission content the picks
/// stay pending.
pub fn settle(map: &mut CampaignMap, content: &MapContent, unsynced: &mut MtRandom) {
    if content.missions.is_empty() {
        return;
    }
    for i in 0..map.locations.len() {
        for pick in std::mem::take(&mut map.locations[i].initial_missions) {
            match pick {
                InitialMission::Identifier(id) => {
                    unlock_by_identifier(map, content, i, &id, None, unsynced);
                }
                InitialMission::Tag(tag) => {
                    unlock_by_tag(map, content, i, &tag, TagOptions::default(), unsynced);
                }
            }
        }
    }
    let factions: Vec<Option<String>> = map.locations.iter().map(|l| l.faction.clone()).collect();
    let mut failed = Vec::new();
    for (i, m) in map
        .locations
        .iter_mut()
        .enumerate()
        .flat_map(|(i, l)| l.missions.list.iter_mut().map(move |m| (i, m)))
    {
        let wanted = &m.prefab.required_destination_faction;
        if wanted.is_empty() || m.completed {
            continue;
        }
        let faction = factions.get(m.destination()).and_then(Option::as_deref);
        let valid = match faction {
            None => id_eq(wanted, "none"),
            Some(f) => id_eq(wanted, f),
        };
        if !valid && !m.failed {
            m.failed = true;
            failed.push((i, m.clone()));
            tracing::info!(
                "mission {} failed: its destination changed hands",
                m.prefab.identifier
            );
        }
    }
    // The failure actions run although the mission only disappears (§3.8
    // quirk).
    for (i, mission) in failed {
        map.locations[i].missions.outcomes.push(Outcome {
            mission,
            completed: false,
        });
    }
}

/// Adds a mission to a location's list without any check (§4.2 "Add").
pub fn add(map: &mut CampaignMap, location: usize, mission: Mission) {
    if let Some(l) = map.locations.get_mut(location) {
        l.missions.add(mission);
    }
}

/// Unlocks a prefab in a connection (§4.2 "Unlock a prefab").
fn unlock_prefab<'m>(
    map: &'m mut CampaignMap,
    location: usize,
    prefab: &Arc<MissionPrefab>,
    other: usize,
) -> Option<&'m mut Mission> {
    let missions = &mut map.locations.get_mut(location)?.missions;
    if missions.blocked() || (!prefab.allow_multiple && missions.has_prefab(prefab)) {
        return None;
    }
    let mission = Mission::new(prefab, [location, other]);
    if !missions.make_room(&mission) {
        return None;
    }
    missions.add(mission.clone());
    adjust_level(map, location, &mission);
    added(map, location, true)
}

/// A mission with a path goes on instead of getting its result (§3.9):
/// the next leg is unlocked. False = it has no more legs or its prefab does
/// not go on with this result.
pub fn continue_path(map: &mut CampaignMap, mission: &Mission, completed: bool) -> bool {
    let wanted = if completed {
        CompletionCondition::OnlyWhenCompleted
    } else {
        CompletionCondition::OnlyWhenFailed
    };
    let condition = mission.prefab.continue_path;
    let [_, from, to, ..] = mission.path[..] else {
        return false;
    };
    if condition != CompletionCondition::Always && condition != wanted {
        return false;
    }
    if map.connection_between(from, to).is_none() {
        tracing::error!(
            "mission {}: its path has no connection between the locations {from} and {to}",
            mission.prefab.identifier
        );
        return true;
    }
    if let Some(next) = unlock_prefab(map, from, &mission.prefab, to) {
        if mission.origin.is_some() {
            next.origin = mission.origin;
        }
        next.path = mission.path[1..].to_vec();
        if mission.prefab.discover_path {
            map.discover(from);
            map.discover(to);
        }
    }
    true
}

/// The results waiting for their steps, in map order.
pub fn take_outcomes(map: &mut CampaignMap) -> Vec<Outcome> {
    map.locations
        .iter_mut()
        .flat_map(|l| std::mem::take(&mut l.missions.outcomes))
        .collect()
}

/// The missions' world step (§3.6) for the whole map.
pub fn world_step(map: &mut CampaignMap, round_location: Option<usize>) {
    for (i, l) in map.locations.iter_mut().enumerate() {
        l.missions.prune();
        let LocationMissions { list, outcomes, .. } = &mut l.missions;
        for m in list {
            if m.world_step(Some(i) != round_location && !m.in_round) {
                outcomes.push(Outcome {
                    completed: m.completed,
                    mission: m.clone(),
                });
            }
        }
    }
}

/// Selects the missions the coming level always has and marks the round's
/// list, without the extras of the level (tests, [`super::round_list`]).
pub fn start_round(map: &mut CampaignMap, outpost_level: bool) {
    super::round_list::build(map, outpost_level, None);
}

// ---- save ------------------------------------------------------------------------------------

/// Turns the raw `mission` records of every location into missions (§8
/// "Instantiation"). Records of missing prefabs stay in the element.
pub(super) fn instantiate_loaded(
    map: &mut CampaignMap,
    content: &MapContent,
    warn: &mut dyn FnMut(String),
) {
    let n = map.locations.len();
    let index = |i: i32| usize::try_from(i).ok().filter(|i| *i < n);
    for owner in 0..n {
        let Some(mut element) = map.locations[owner].missions.source.take() else {
            continue;
        };
        let first_neighbour = map.locations[owner]
            .connections
            .first()
            .and_then(|c| map.connections.get(*c))
            .map(|c| c.other(owner));
        let mut list = Vec::new();
        let slots: Vec<usize> = element
            .elements()
            .filter(|(_, e)| e.is("mission"))
            .map(|(i, _)| i)
            .collect();
        for slot in slots {
            let Some(el) = element.take_element(slot) else {
                continue;
            };
            let id = el.attr("prefabid").unwrap_or("").trim().to_owned();
            let prefab = content.missions.get(&id).filter(|p| p.class.is_some());
            let destination = index(int(&el, "destinationindex", -1)).or(first_neighbour);
            let (Some(prefab), Some(destination)) = (prefab, destination) else {
                warn(format!(
                    "location {owner}: the mission \"{id}\" cannot be loaded; it is kept as it is"
                ));
                element.fill(slot, el);
                continue;
            };
            let mut m = Mission::new(prefab, [owner, destination]);
            if let Some(o) = index(int(&el, "origin", -1)) {
                m.origin = Some(o);
            }
            m.times_attempted = int(&el, "timesattempted", 0);
            m.steps_since_unlocked = int(&el, "worldstepssinceunlocked", -1);
            m.steps_until_expiry = int(&el, "worldstepsuntilexpiry", -1);
            m.selected = boolean(&el, "selected", false);
            for i in el.attr("pathlocationindices").map_or(vec![], int_list) {
                match index(i) {
                    Some(i) => m.path.push(i),
                    None => {
                        warn(format!(
                            "mission \"{id}\": path location {i} does not exist; the rest is ignored"
                        ));
                        break;
                    }
                }
            }
            if !m.path.is_empty() && !m.locations.iter().all(|l| m.path.contains(l)) {
                warn(format!("mission \"{id}\": its path misses its locations"));
                m.path.clear();
            }
            m.source = Some(el);
            list.push(m);
        }
        for m in &list {
            adjust_level(map, owner, m);
        }
        map.locations[owner].missions = LocationMissions {
            list,
            source: Some(element),
            outcomes: Vec::new(),
        };
    }
}

fn write_mission(m: &Mission, owner: usize) -> RawElement {
    let mut o = Out::new(m.source.as_ref(), "mission");
    if !o
        .el
        .attr("prefabid")
        .is_some_and(|v| id_eq(v.trim(), &m.prefab.identifier))
    {
        o.str("prefabid", &m.prefab.identifier);
    }
    let destination = m
        .locations
        .into_iter()
        .find(|l| *l != owner)
        .unwrap_or(owner);
    o.int("destinationindex", destination as i64);
    o.int("TimesAttempted", i64::from(m.times_attempted));
    o.int("origin", m.origin.map_or(-1, |i| i as i64));
    o.int("worldstepssinceunlocked", i64::from(m.steps_since_unlocked));
    o.boolean("selected", m.selected, bool_x);
    if m.steps_until_expiry > -1 {
        o.int("WorldStepsUntilExpiry", i64::from(m.steps_until_expiry));
    } else {
        o.remove("WorldStepsUntilExpiry");
    }
    if m.path.is_empty() {
        o.remove("PathLocationIndices");
    } else {
        let path: Vec<i64> = m.path.iter().map(|i| *i as i64).collect();
        o.ints("PathLocationIndices", &path);
    }
    o.el
}

/// The `missions` element of a location (§8 "Write"); `None` when it has
/// neither missions nor records of missing prefabs.
pub(super) fn write(missions: &LocationMissions, owner: usize) -> Option<RawElement> {
    let mut o = Out::new(missions.source.as_ref(), "missions");
    let fresh: Vec<RawElement> = missions
        .available()
        .map(|m| write_mission(m, owner))
        .collect();
    let kept =
        o.el.children()
            .iter()
            .any(|c| matches!(&c.node, RawNode::Element(e) if !e.is_hole()));
    if fresh.is_empty() && !kept {
        return None;
    }
    o.children(fresh, false);
    Some(o.el)
}

#[cfg(test)]
#[path = "missions_tests.rs"]
pub(crate) mod tests;
