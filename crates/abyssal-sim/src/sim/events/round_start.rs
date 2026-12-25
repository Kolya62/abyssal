// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The event manager's round start (settings, round seed, set selection,
//! creating the sets' events, outpost trigger events), the per-tick start
//! of pending sets with the threshold and the cooldown, and what the round
//! leaves behind in the level data.
//!
//! Rules: `docs/specs/events.md` §4, §5.1 steps 2–9, §5.2–§5.6, §8; the
//! intensity (§6) comes from [`crate::sim::music`], the crew's place (§7)
//! from [`super::level`].

use std::sync::Arc;

use abyssal_content::events::{EventManagerSettings, EventPrefab, EventSet, ScriptedDef, SetEntry};
use abyssal_core::random::{
    GameRng, MtRandom, identifier_to_int, random_index, string_to_int, weighted_index,
};

use super::level::{self, AreaFilter, EventLevel};
use super::selected::SlotMap;
use super::{ActiveEvent, EventManager};
use crate::sim::Simulation;
use crate::sim::info::SyncedRng;

// Matches original behaviour: the numbers of §5.1 steps 7–8, §8.1.
/// Seconds the crew counts as away after it came back.
const CREW_BACK: f32 = 60.0;
/// Seconds between two measurements of the distance travelled.
const DISTANCE_INTERVAL: f32 = 5.0;

/// The level facts set selection reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelFacts {
    /// Level seed.
    pub seed: String,
    /// Level difficulty (forced or the data's).
    pub difficulty: f32,
    /// An outpost level (else a location connection).
    pub outpost: bool,
    /// Biome identifier.
    pub biome: String,
    /// Commonness override keys in order: the level generation parameters,
    /// the start outpost's and the end outpost's generation parameters.
    pub commonness_keys: Vec<String>,
    /// The level's event history (identifiers, in order).
    pub event_history: Vec<String>,
    /// Non-repeatable events of the level.
    pub non_repeatable: Vec<String>,
    /// Finished events per set identifier.
    pub finished: Vec<(String, i32)>,
    /// Exhausted sets.
    pub exhausted: Vec<String>,
    /// The level has hunting grounds.
    pub hunting_grounds: bool,
    /// Layers some loaded submarine has entities on, lower case.
    pub layers: Vec<String>,
    /// Waypoint tags present, lower case.
    pub spawn_point_tags: Vec<String>,
}

/// The location facts set selection reads.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocationFacts {
    /// Primary faction.
    pub faction: Option<String>,
    /// Secondary faction.
    pub secondary_faction: Option<String>,
    /// Population (−1 = unknown).
    pub population: i32,
    /// Location type to display.
    pub location_type: String,
    /// The type ignores generic events.
    pub ignore_generic_events: bool,
    /// The type's `EventLocationType`.
    pub event_location_type: Option<String>,
    /// The location has an outpost.
    pub has_outpost: bool,
    /// The type is valid for any-outpost events.
    pub valid_for_any_outpost: bool,
    /// Discovery index (−1 = unknown or not tracked).
    pub discovery_index: i32,
    /// Visit index (−1 = unknown or not tracked).
    pub visit_index: i32,
}

/// A connection of the current location and what is at its other end
/// (§9.1 "Scripted event level requirements").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WayOut {
    /// The connection's level has a beacon station.
    pub beacon: bool,
    /// Faction of the other location.
    pub faction: Option<String>,
    /// Its type.
    pub location_type: String,
    /// It has an outpost where any-outpost events may happen.
    pub any_outpost: bool,
}

/// The inputs of the round start (§4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoundEventInput {
    /// Campaign game mode.
    pub campaign: bool,
    /// The level (`None`: no set selection, §4.5 step 1).
    pub level: Option<LevelFacts>,
    /// Start location x / map width (campaign map only).
    pub map_position: Option<f32>,
    /// The current (start) location.
    pub location: Option<LocationFacts>,
    /// `ExtraEventManagerDifficulty` of the campaign settings.
    pub extra_difficulty: f32,
    /// Single player with the tutorial setting on (`CampaignTutorialOnly`).
    pub tutorial: bool,
    /// The outpost generation parameters' `triggerevents` (§4.7 step 2).
    pub outpost_trigger_events: Vec<String>,
    /// The event that unlocks the way on from this location (§4.7 step 1).
    pub unlock_event: Option<String>,
    /// Events an earlier round left for this one (§4.8).
    pub queued: Vec<String>,
    /// Where one can go from the current location.
    pub ways: Vec<WayOut>,
}

/// The ways out of the current location suit a scripted event (§9.1).
pub(super) fn destination_ok(def: &ScriptedDef, ways: &[WayOut]) -> bool {
    let (types, faction) = (
        &def.required_destination_types,
        &def.required_destination_faction,
    );
    if ways.is_empty() || (types.is_empty() && faction.is_empty()) {
        return true;
    }
    ways.iter().any(|w| {
        (w.beacon || !def.require_beacon_station)
            && (faction.is_empty()
                || w.faction
                    .as_deref()
                    .is_some_and(|f| f.eq_ignore_ascii_case(faction)))
            && ((has_id(types, "anyoutpost") && w.any_outpost) || has_id(types, &w.location_type))
    })
}

/// An event chosen for a set. The set remembers it after it started.
pub(crate) struct Chosen {
    pub prefab: Arc<EventPrefab>,
    /// Until its set starts.
    pub event: Option<ActiveEvent>,
    /// The creatures of a monster event.
    pub monsters: Vec<crate::EntityId>,
}

/// The identifier of a set, an event chosen for it, its creatures.
pub type PlannedEvent = (String, Arc<EventPrefab>, Vec<crate::EntityId>);

/// What a round leaves in the level data (§8.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventRecord {
    /// The set of every finished event, by identifier.
    pub finished_sets: Vec<String>,
    /// Sets that are used up, parents included.
    pub exhausted: Vec<String>,
    /// Finished prefabs (they are in the history as soon as they finish).
    pub finished: Vec<String>,
    /// Every event chosen for a set, in the sets' order.
    pub selected: Vec<String>,
    /// Events that never come back to this level.
    pub non_repeatable: Vec<String>,
}

/// The round-start state of the manager (§3).
#[derive(Default)]
pub(crate) struct RoundState {
    pub input: RoundEventInput,
    pub settings: Option<EventManagerSettings>,
    pub rng: Option<MtRandom>,
    pub pending: Vec<Arc<EventSet>>,
    pub selected: SlotMap<usize, Vec<Chosen>>,
    pub threshold: f32,
    pub cooldown: f32,
    pub duration: f32,
    pub started: bool,
    /// The chosen events were initialised.
    initialized: bool,
    /// The way through the level (px), `None` when there is none.
    whole_path: Option<f32>,
    /// Distance travelled, 0…1.
    pub travelled: f32,
    distance_timer: f32,
    /// The crew is away now, since when (s), and how long it still counts
    /// as coming back (s).
    away: bool,
    away_for: f32,
    back_timer: f32,
    non_repeatable: Vec<String>,
}

fn key(set: &Arc<EventSet>) -> usize {
    Arc::as_ptr(set) as usize
}

fn has_id(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(id))
}

/// `IsValidForLevel` (§4.4).
fn valid_for_level(set: &EventSet, input: &RoundEventInput) -> bool {
    let Some(level) = &input.level else {
        return false;
    };
    let pos = input.map_position.unwrap_or(0.0);
    if input.map_position.is_some() && (pos < set.min_map_position || pos > set.max_map_position) {
        return false;
    }
    if level.difficulty < set.min_level_difficulty || level.difficulty > set.max_level_difficulty {
        return false;
    }
    let ty = if level.outpost {
        abyssal_content::events::set::level_type::OUTPOST
    } else {
        abyssal_content::events::set::level_type::LOCATION_CONNECTION
    };
    if set.level_type & ty == 0 {
        return false;
    }
    if !set.required_layer.is_empty() && !has_id(&level.layers, &set.required_layer) {
        return false;
    }
    if !set.required_spawn_point_tag.is_empty()
        && !has_id(&level.spawn_point_tags, &set.required_spawn_point_tag)
    {
        return false;
    }
    set.biome.is_empty() || set.biome.eq_ignore_ascii_case(&level.biome)
}

/// Valid for the location (§4.4).
fn valid_for_location(set: &EventSet, input: &RoundEventInput) -> bool {
    let Some(loc) = &input.location else {
        return true;
    };
    if !set.faction.is_empty() {
        let is = |f: &Option<String>| {
            f.as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case(&set.faction))
        };
        if !is(&loc.faction) && !is(&loc.secondary_faction) {
            return false;
        }
    }
    if loc.population >= 0 && loc.population < set.min_population {
        return false;
    }
    let connection = input.level.as_ref().is_some_and(|l| !l.outpost);
    let generic = connection || !loc.ignore_generic_events;
    let Some(types) = &set.location_types else {
        return generic;
    };
    if has_id(types, "anyoutpost") && loc.has_outpost && loc.valid_for_any_outpost {
        return true;
    }
    has_id(types, &loc.location_type)
        || loc
            .event_location_type
            .as_deref()
            .is_some_and(|t| !t.is_empty() && has_id(types, t))
}

/// The allowed sets from a candidate list (§4.4).
fn allowed_sets(
    candidates: &[Arc<EventSet>],
    input: &RoundEventInput,
    campaign_filter: bool,
) -> Vec<Arc<EventSet>> {
    if input.level.is_none() {
        return Vec::new();
    }
    let mut v: Vec<Arc<EventSet>> = candidates
        .iter()
        .filter(|s| valid_for_level(s, input))
        .cloned()
        .collect();
    if campaign_filter {
        if input.campaign {
            if v.iter().any(|s| s.campaign) {
                v.retain(|s| s.campaign);
            } else {
                tracing::warn!("no campaign event sets for this level; using all");
            }
        } else {
            v.retain(|s| !s.campaign);
        }
    }
    v.retain(|s| valid_for_location(s, input));
    if !input.tutorial {
        v.retain(|s| !s.campaign_tutorial_only);
    }
    if let Some(loc) = &input.location {
        if loc.discovery_index >= 0
            && v.iter()
                .any(|s| s.force_at_discovered == loc.discovery_index)
        {
            v.retain(|s| s.force_at_discovered == loc.discovery_index);
        } else if loc.visit_index >= 0 && v.iter().any(|s| s.force_at_visited == loc.visit_index) {
            v.retain(|s| s.force_at_visited == loc.visit_index);
        } else {
            v.retain(|s| s.force_at_discovered < 0 && s.force_at_visited < 0);
        }
    }
    v
}

fn commonness(set: &EventSet, input: &RoundEventInput) -> f32 {
    let keys: Vec<&str> = input
        .level
        .as_ref()
        .map(|l| l.commonness_keys.iter().map(String::as_str).collect())
        .unwrap_or_default();
    set.commonness_for(&keys)
}

/// The weighted set pick (§4.4): no draw for exactly one set; one draw
/// otherwise (also for none); no "last positive" fallback.
fn pick_set(
    sets: &[Arc<EventSet>],
    input: &RoundEventInput,
    rng: &mut MtRandom,
) -> Option<Arc<EventSet>> {
    if sets.len() == 1 {
        return Some(Arc::clone(&sets[0]));
    }
    let weights: Vec<f32> = sets.iter().map(|s| commonness(s, input)).collect();
    let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
    let mut r = rng.next_double() as f32;
    r *= total;
    for (s, w) in sets.iter().zip(&weights) {
        if r <= *w {
            return Some(Arc::clone(s));
        }
        r -= *w;
    }
    None
}

fn faction_ok(faction: &str, input: &RoundEventInput) -> bool {
    if faction.is_empty() {
        return true;
    }
    input.location.as_ref().is_some_and(|l| {
        let is = |f: &Option<String>| {
            f.as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case(faction))
        };
        is(&l.faction) || is(&l.secondary_faction)
    })
}

fn prefab_suitable(p: &EventPrefab, input: &RoundEventInput) -> bool {
    level_suitable(p, input) && faction_ok(&p.faction, input)
}

/// The level suits an event, whoever it belongs to.
pub(super) fn level_suitable(p: &EventPrefab, input: &RoundEventInput) -> bool {
    let Some(level) = &input.level else {
        return false;
    };
    (p.biome.is_empty() || p.biome.eq_ignore_ascii_case(&level.biome))
        && (p.required_layer.is_empty() || has_id(&level.layers, &p.required_layer))
        && (p.required_spawn_point_tag.is_empty()
            || has_id(&level.spawn_point_tags, &p.required_spawn_point_tag))
        && !has_id(&level.non_repeatable, &p.identifier)
}

fn suitable_prefabs<'a>(e: &'a SetEntry, input: &RoundEventInput) -> Vec<&'a Arc<EventPrefab>> {
    e.prefabs
        .iter()
        .filter(|p| prefab_suitable(p, input))
        .collect()
}

impl EventManager {
    fn add_set(&mut self, sim: &Simulation, set: &Arc<EventSet>) {
        if self.round.pending.iter().any(|s| Arc::ptr_eq(s, set)) {
            return;
        }
        self.round.pending.push(Arc::clone(set));
        self.create_events(sim, set);
    }

    fn rng(&mut self) -> &mut MtRandom {
        let seed = self.round_seed;
        self.round.rng.get_or_insert_with(|| generator(seed))
    }

    /// `CreateEvents` (§4.5).
    fn create_events(&mut self, sim: &Simulation, set: &Arc<EventSet>) {
        self.round.selected.remove(&key(set));
        let input = self.round.input.clone();
        let Some(level) = &input.level else {
            return;
        };
        if set.disable_in_hunting_grounds && level.hunting_grounds {
            return;
        }
        if set.exhaustible && has_id(&level.exhausted, &set.identifier) {
            return;
        }
        for e in &set.entries {
            for m in &e.missing {
                tracing::error!("event set {}: no event prefab \"{m}\"", set.identifier);
            }
        }
        let entries: Vec<&SetEntry> = set
            .entries
            .iter()
            .filter(|e| faction_ok(&e.faction, &input) && !suitable_prefabs(e, &input).is_empty())
            .collect();
        for area in areas(sim, set) {
            self.create_once(sim, set, &input, level, &entries, area);
        }
    }

    /// Takes a new event into its set (§4.5 step 4).
    fn choose(
        &mut self,
        set: &Arc<EventSet>,
        prefab: Arc<EventPrefab>,
        area: Option<AreaFilter>,
    ) -> bool {
        match self.new_instance(&prefab) {
            Ok(mut event) => {
                event.area = area;
                self.round
                    .selected
                    .entry_or_insert_with(key(set), Vec::new)
                    .push(Chosen {
                        prefab,
                        event: Some(event),
                        monsters: Vec::new(),
                    });
                true
            }
            Err(e) => {
                e.report(&format!("event set {}", set.identifier));
                false
            }
        }
    }

    /// The body of `CreateEvents`, once per area. Its child sets get no
    /// filter, and their events replace those of the area before.
    fn create_once(
        &mut self,
        sim: &Simulation,
        set: &Arc<EventSet>,
        input: &RoundEventInput,
        level: &LevelFacts,
        entries: &[&SetEntry],
        area: Option<AreaFilter>,
    ) {
        if set.choose_random {
            if !entries.is_empty() {
                let mut unused: Vec<&SetEntry> = entries.to_vec();
                let location_type = input.location.as_ref().map(|l| l.location_type.as_str());
                let done = level
                    .finished
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&set.identifier))
                    .map_or(0, |(_, c)| *c);
                let n = set.event_count_for(location_type) - done;
                let adjusted = |e: &SetEntry, p: &EventPrefab| {
                    if has_id(&level.non_repeatable, &p.identifier) {
                        0.0
                    } else if has_id(&level.event_history, &p.identifier) {
                        e.commonness * 0.1
                    } else {
                        e.commonness
                    }
                };
                for _ in 0..n.max(0) {
                    if unused
                        .iter()
                        .all(|e| e.prefabs.iter().all(|p| adjusted(e, p) <= 0.0))
                    {
                        break;
                    }
                    let weights: Vec<f32> = unused
                        .iter()
                        .map(|e| {
                            e.prefabs
                                .iter()
                                .map(|p| adjusted(e, p))
                                .fold(f32::MIN, f32::max)
                        })
                        .collect();
                    let Some(k) = weighted_index(self.rng(), &weights) else {
                        break;
                    };
                    let entry = unused[k];
                    let roll = self.rng().next_double();
                    if roll > f64::from(entry.probability) {
                        continue;
                    }
                    let suitable = suitable_prefabs(entry, input);
                    let pw: Vec<f32> = suitable.iter().map(|p| p.commonness).collect();
                    let Some(pi) = weighted_index(self.rng(), &pw) else {
                        continue;
                    };
                    let prefab = Arc::clone(suitable[pi]);
                    if self.choose(set, prefab, area) {
                        unused.remove(k);
                    }
                }
            }
            if !set.children.is_empty() {
                if set.set_count > 1 {
                    let mut unused: Vec<Arc<EventSet>> = set.children.clone();
                    for _ in 0..set.set_count {
                        let allowed = allowed_sets(&unused, input, false);
                        let Some(c) = pick_set(&allowed, input, self.rng()) else {
                            break;
                        };
                        unused.retain(|x| !Arc::ptr_eq(x, &c));
                        self.create_events(sim, &c);
                    }
                } else {
                    let allowed = allowed_sets(&set.children, input, false);
                    if let Some(c) = pick_set(&allowed, input, self.rng()) {
                        self.create_events(sim, &c);
                    }
                }
            }
        } else {
            for entry in entries {
                let roll = self.rng().next_double();
                if roll > f64::from(entry.probability) {
                    continue;
                }
                let suitable = suitable_prefabs(entry, input);
                let pw: Vec<f32> = suitable.iter().map(|p| p.commonness).collect();
                let Some(pi) = weighted_index(self.rng(), &pw) else {
                    continue;
                };
                let prefab = Arc::clone(suitable[pi]);
                self.choose(set, prefab, area);
            }
            for c in &set.children {
                if valid_for_level(c, input) && valid_for_location(c, input) {
                    self.create_events(sim, c);
                }
            }
        }
    }

    /// A finished event brings its set back (§5.6).
    pub(crate) fn recreate(&mut self, sim: &mut Simulation, set: &Arc<EventSet>) {
        self.round.pending.push(Arc::clone(set));
        self.create_events(sim, set);
        // Quirk: only the set's own events are initialised, those of its
        // child sets come without creatures.
        if let Some(list) = self.round.selected.get_mut(&key(set)) {
            init_all(list, sim, &self.shared, Some(set));
        }
    }

    /// Initialises everything that was chosen, in the order of the sets
    /// (§5.1 step 2): the creatures get their ids here.
    fn initialize(&mut self, sim: &mut Simulation) {
        self.round.initialized = true;
        let sets = self.all_sets();
        for (k, list) in self.round.selected.iter_mut() {
            let set = sets.iter().find(|s| key(s) == *k);
            init_all(list, sim, &self.shared, set);
        }
    }

    /// Every set of the content, child sets included.
    fn all_sets(&self) -> Vec<Arc<EventSet>> {
        let mut out: Vec<Arc<EventSet>> = Vec::new();
        let mut stack: Vec<Arc<EventSet>> =
            self.shared.content.sets.iter().rev().cloned().collect();
        while let Some(s) = stack.pop() {
            stack.extend(s.children.iter().rev().cloned());
            out.push(s);
        }
        out
    }

    /// §5.2–§5.5: starts the pending sets that may start now.
    fn start_pending_sets(&mut self, sim: &Simulation, intensity: f32) {
        let Some(settings) = self.round.settings.clone() else {
            return;
        };
        let away_from_ends = level::left_the_ends(sim.world());
        loop {
            let mut added = false;
            let mut i = self.round.pending.len();
            while i > 0 {
                i -= 1;
                let set = Arc::clone(&self.round.pending[i]);
                if self.round.cooldown > 0.0 && !set.ignore_cooldown {
                    continue;
                }
                if intensity > self.round.threshold && !set.ignore_intensity {
                    continue;
                }
                if !self.can_start(&set, &settings, intensity, away_from_ends) {
                    continue;
                }
                self.round.pending.remove(i);
                let mut cooldown = false;
                let mut started = Vec::new();
                if let Some(list) = self.round.selected.get_mut(&key(&set)) {
                    cooldown = list.iter().any(|c| c.prefab.trigger_cooldown);
                    started = list.iter_mut().filter_map(|c| c.event.take()).collect();
                }
                if !started.is_empty() {
                    let names: Vec<&str> = started
                        .iter()
                        .map(|e| e.prefab.identifier.as_str())
                        .collect();
                    tracing::info!(
                        "event set {} starts at {:.0} s: {names:?}",
                        set.identifier,
                        self.round.duration
                    );
                }
                for mut ev in started {
                    self.round.threshold = settings.default_threshold;
                    if set.trigger_cooldown && cooldown {
                        self.round.cooldown = settings.cooldown;
                    }
                    if set.reset_time > 0.0 {
                        ev.recreates = Some(Arc::clone(&set));
                    }
                    self.active.push(ev);
                }
                for c in &set.children {
                    self.round.pending.push(Arc::clone(c));
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
    }

    /// `CanStartEventSet` (§5.5).
    fn can_start(
        &self,
        set: &EventSet,
        settings: &EventManagerSettings,
        intensity: f32,
        away_from_ends: bool,
    ) -> bool {
        let r = &self.round;
        if !set.allow_at_start && !away_from_ends {
            return false;
        }
        if set.delay_when_crew_away
            && ((r.away && r.away_for < settings.freeze_when_crew_away) || r.back_timer > 0.0)
        {
            return false;
        }
        if r.travelled < set.min_distance_traveled && r.duration < set.min_mission_time {
            return false;
        }
        intensity >= set.min_intensity && intensity <= set.max_intensity
    }

    /// §5.1 steps 2 and 5–9.
    pub(crate) fn round_update(&mut self, sim: &mut Simulation, dt: f32) {
        if !self.round.started {
            return;
        }
        if !self.round.initialized {
            self.initialize(sim);
        }
        let intensity = sim.intensity().current;
        let away = level::crew_away(sim.world());
        let r = &mut self.round;
        r.duration += dt;
        r.away = away;
        if away {
            r.back_timer = CREW_BACK;
            r.away_for += dt;
        } else if r.back_timer > 0.0 {
            r.back_timer -= dt;
        } else {
            r.away_for = 0.0;
            if let Some(s) = &r.settings {
                r.threshold = (r.threshold + s.threshold_increase * dt).min(1.0);
            }
            r.cooldown -= dt;
        }
        r.distance_timer -= dt;
        if r.distance_timer <= 0.0 {
            r.distance_timer = DISTANCE_INTERVAL;
            r.travelled = level::distance_travelled(sim.world_mut(), r.whole_path);
        }
        self.start_pending_sets(sim, intensity);
    }

    /// Registers the once-per-level prefabs of a set's tree (§8.3).
    fn register_non_repeatable(&mut self, set: &EventSet) {
        if set.once_per_level {
            for p in set.entries.iter().flat_map(|e| &e.prefabs) {
                if !has_id(&self.round.non_repeatable, &p.identifier) {
                    self.round.non_repeatable.push(p.identifier.clone());
                }
            }
        }
        for c in &set.children {
            self.register_non_repeatable(c);
        }
    }
}

/// Initialises the events of a set that did not start yet.
fn init_all(
    list: &mut [Chosen],
    sim: &mut Simulation,
    shared: &super::Shared,
    set: Option<&Arc<EventSet>>,
) {
    for c in list {
        let Some(ev) = &mut c.event else { continue };
        ev.init(sim, shared, set);
        if let super::Run::Monster(m) = &ev.run {
            c.monsters.clone_from(&m.monsters);
        }
    }
}

/// How often `CreateEvents` runs for a set, and for which place each time
/// (§4.5 step 2).
fn areas(sim: &Simulation, set: &EventSet) -> Vec<Option<AreaFilter>> {
    let level = sim.world().get_resource::<EventLevel>();
    let count = |n: usize, f: fn(usize) -> AreaFilter| (0..n).map(|i| Some(f(i))).collect();
    if set.per_ruin {
        count(level.map_or(0, |l| l.ruins.len()), AreaFilter::Ruin)
    } else if set.per_cave {
        count(level.map_or(0, |l| l.caves.len()), AreaFilter::Cave)
    } else if set.per_wreck {
        level::open_wrecks(sim.world())
            .into_iter()
            .map(|s| Some(AreaFilter::Wreck(s)))
            .collect()
    } else {
        vec![None]
    }
}

/// The settings for a level difficulty (§4.2): one synced `Range(0, n)` draw
/// among the suitable settings in difficulty order (all settings when none
/// suits, with an error).
fn select_settings(
    all: &[EventManagerSettings],
    difficulty: f32,
    synced: &mut impl GameRng,
) -> Option<EventManagerSettings> {
    if all.is_empty() {
        tracing::error!("no event manager settings loaded");
        return None;
    }
    let d = difficulty.clamp(0.0, 100.0);
    let suitable: Vec<&EventManagerSettings> = all
        .iter()
        .filter(|s| s.min_difficulty <= d && d <= s.max_difficulty)
        .collect();
    let list: Vec<&EventManagerSettings> = if suitable.is_empty() {
        tracing::error!("no event manager settings for difficulty {d}");
        all.iter().collect()
    } else {
        suitable
    };
    let i = abyssal_core::random::range_i32(synced, 0, list.len() as i32)
        .clamp(0, list.len() as i32 - 1) as usize;
    Some(list[i].clone())
}

/// The round seed (§4.2): `SH(level seed)` XOR every history identifier.
pub fn round_seed(level: Option<&LevelFacts>) -> i32 {
    let Some(l) = level else { return 0 };
    let mut s = string_to_int(&l.seed);
    for e in &l.event_history {
        s ^= identifier_to_int(e);
    }
    s
}

/// The manager's generator: `MTRandom(round seed)`, which seeds with the
/// seed's absolute value (`random.md` §2.1).
fn generator(round_seed: i32) -> MtRandom {
    MtRandom::new(round_seed).unwrap_or_else(|_| MtRandom::from_u32(0))
}

impl Simulation {
    /// The event manager's round start (`events.md` §4): settings, round
    /// seed, set selection and events, outpost trigger events. Call after
    /// the event content was given.
    pub fn start_round_events(&mut self, input: RoundEventInput) {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return;
        };
        mgr.round = RoundState::default();
        mgr.round.input = input.clone();
        // §4.2.
        let difficulty = input
            .level
            .as_ref()
            .map_or(0.0, |l| l.difficulty + input.extra_difficulty);
        if input.level.is_some() {
            let settings = {
                let mut s = self.world_mut().resource_mut::<SyncedRng>();
                select_settings(&mgr.shared.content.settings, difficulty, &mut s.0)
            };
            mgr.round.threshold = settings.as_ref().map_or(0.0, |s| s.default_threshold);
            mgr.round.settings = settings;
        }
        mgr.round_seed = round_seed(input.level.as_ref());
        mgr.round.rng = Some(generator(mgr.round_seed));
        mgr.round.whole_path = level::whole_path(self.world_mut());
        // §4.3.
        let roots: Vec<Arc<EventSet>> = mgr.shared.content.sets.clone();
        let allowed = allowed_sets(&roots, &input, true);
        let mut initial: Option<Arc<EventSet>> = None;
        let mut extra: Option<Arc<EventSet>> = None;
        for s in allowed.iter().filter(|s| s.select_always) {
            if commonness(s, &input) <= 0.0 {
                continue;
            }
            if s.additive {
                extra = Some(Arc::clone(s));
            } else if initial.is_none() {
                initial = Some(Arc::clone(s));
            } else {
                continue;
            }
            mgr.add_set(self, s);
        }
        if initial.is_none() && input.level.is_some() {
            initial = pick_set(&allowed, &input, mgr.rng());
        }
        if initial.as_ref().is_some_and(|s| s.additive) {
            extra = initial.take();
            let others: Vec<Arc<EventSet>> =
                roots.iter().filter(|x| !x.additive).cloned().collect();
            let others = allowed_sets(&others, &input, true);
            initial = pick_set(&others, &input, mgr.rng());
        }
        for s in initial.iter().chain(&extra) {
            mgr.add_set(self, s);
        }
        // §4.7 step 1.
        if let Some(id) = &input.unlock_event {
            match mgr.shared.content.prefab(id).cloned() {
                Some(p) => match mgr.new_instance(&p) {
                    Ok(e) => mgr.active.push(e),
                    Err(e) => e.report("unlock path event"),
                },
                None => tracing::error!("unlock path event \"{id}\" not found"),
            }
        }
        // §4.7 step 2: the outpost's trigger events.
        if input.level.as_ref().is_some_and(|l| l.outpost) {
            for id in &input.outpost_trigger_events {
                let prefab = mgr.shared.content.prefab(id).cloned().or_else(|| {
                    let list = mgr.shared.content.prefabs_with_tag(id);
                    let weights: Vec<f32> = list.iter().map(|p| p.commonness).collect();
                    let mut u = self.world_mut().resource_mut::<crate::sim::Unsynced>();
                    weighted_index(&mut u.0, &weights).map(|i| Arc::clone(list[i]))
                });
                match prefab {
                    Some(p) => match mgr.new_instance(&p) {
                        Ok(mut e) => {
                            e.init(self, &mgr.shared, None);
                            mgr.active.push(e);
                        }
                        Err(e) => e.report("outpost trigger event"),
                    },
                    None => tracing::error!("outpost trigger event \"{id}\" not found"),
                }
            }
            if let Some(s) = &initial {
                mgr.register_non_repeatable(s);
            }
        }
        // §4.8.
        for id in &input.queued {
            let prefab = mgr.shared.content.prefab(id).cloned().or_else(|| {
                let list = mgr.shared.content.prefabs_with_tag(id);
                let mut u = self.world_mut().resource_mut::<crate::sim::Unsynced>();
                random_index(&mut u.0, list.len()).map(|i| Arc::clone(list[i]))
            });
            match prefab.map(|p| mgr.new_instance(&p)) {
                Some(Ok(e)) => mgr.queued.push_back(e),
                Some(Err(e)) => e.report("event of the last round"),
                None => tracing::error!("event of the last round \"{id}\" not found"),
            }
        }
        mgr.round.started = true;
        let selected: Vec<String> = mgr
            .round
            .pending
            .iter()
            .map(|s| s.identifier.clone())
            .collect();
        tracing::info!("event sets selected: {selected:?}");
        self.world_mut().insert_resource(mgr);
    }

    /// The identifiers of the selected (not yet started) and active events
    /// (tests, debug).
    pub fn event_round_debug(&self) -> (Vec<String>, Vec<String>) {
        let Some(m) = self.world().get_resource::<EventManager>() else {
            return (Vec::new(), Vec::new());
        };
        let pending = m
            .round
            .pending
            .iter()
            .map(|s| s.identifier.clone())
            .collect();
        let active = m
            .active
            .iter()
            .map(|e| e.prefab.identifier.clone())
            .collect();
        (pending, active)
    }

    /// The chosen events in initialisation order (`level-creatures.md`
    /// §3.10): set, event, creatures (tests, parity checks).
    pub fn event_plan(&self) -> Vec<PlannedEvent> {
        let Some(m) = self.world().get_resource::<EventManager>() else {
            return Vec::new();
        };
        let sets = m.all_sets();
        m.round
            .selected
            .iter()
            .flat_map(|(k, list)| {
                let set = sets
                    .iter()
                    .find(|s| key(s) == *k)
                    .map_or_else(String::new, |s| s.identifier.clone());
                list.iter()
                    .map(move |c| (set.clone(), Arc::clone(&c.prefab), c.monsters.clone()))
            })
            .collect()
    }

    /// Threshold, cooldown (s), distance travelled and the round's age (s).
    pub fn event_pacing(&self) -> [f32; 4] {
        self.world()
            .get_resource::<EventManager>()
            .map_or([0.0; 4], |m| {
                let r = &m.round;
                [r.threshold, r.cooldown, r.travelled, r.duration]
            })
    }

    /// What the round leaves in the level data (§8.1).
    pub fn event_record(&self) -> EventRecord {
        let mut out = EventRecord::default();
        let Some(m) = self.world().get_resource::<EventManager>() else {
            return out;
        };
        let sets = m.all_sets();
        for (id, set) in &m.finished {
            out.finished.push(id.clone());
            let Some(set) = set else { continue };
            out.finished_sets.push(set.identifier.clone());
            // An exhausted set exhausts its exhaustible parents (§8.2).
            let mut at = set.exhaustible.then(|| Arc::clone(set));
            while let Some(s) = at {
                if !has_id(&out.exhausted, &s.identifier) {
                    out.exhausted.push(s.identifier.clone());
                }
                at = sets
                    .iter()
                    .find(|p| p.children.iter().any(|c| Arc::ptr_eq(c, &s)))
                    .filter(|p| p.exhaustible)
                    .cloned();
            }
        }
        for (_, list) in m.round.selected.iter() {
            out.selected
                .extend(list.iter().map(|c| c.prefab.identifier.clone()));
        }
        out.non_repeatable.clone_from(&m.round.non_repeatable);
        out
    }

    /// Identifiers of events queued for the next round, in order (§13.2).
    pub fn next_round_events(&self) -> Vec<String> {
        self.world()
            .get_resource::<EventManager>()
            .map(|m| m.next_round.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Gives the events the level they run in.
    pub fn set_event_level(&mut self, level: EventLevel) {
        self.world_mut().insert_resource(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_need_somewhere_to_go() {
        let def = |types: &[&str], faction: &str, beacon: bool| ScriptedDef {
            required_destination_types: types.iter().map(|t| (*t).to_owned()).collect(),
            required_destination_faction: faction.to_owned(),
            require_beacon_station: beacon,
            ..ScriptedDef::default()
        };
        let way = |ty: &str, faction: Option<&str>, beacon, any_outpost| WayOut {
            beacon,
            faction: faction.map(str::to_owned),
            location_type: ty.to_owned(),
            any_outpost,
        };
        let ways = [
            way("City", Some("coalition"), false, true),
            way("Abandoned", None, true, false),
        ];
        let ok = |d: &ScriptedDef| destination_ok(d, &ways);
        assert!(ok(&def(&[], "", false)), "nothing required");
        assert!(ok(&def(&[], "", true)), "a beacon alone never fails");
        assert!(ok(&def(&["city"], "", false)));
        assert!(!ok(&def(&["military"], "", false)));
        assert!(ok(&def(&["anyoutpost"], "Coalition", false)));
        assert!(!ok(&def(&["anyoutpost"], "separatists", false)));
        assert!(!ok(&def(&["city"], "", true)), "no beacon on the way there");
        assert!(ok(&def(&["abandoned"], "", true)));
        assert!(!ok(&def(&[], "coalition", false)), "a faction needs a type");
        assert!(
            destination_ok(&def(&["military"], "", false), &[]),
            "no map"
        );
    }
}
