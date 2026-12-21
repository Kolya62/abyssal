// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The event manager's round start (settings, round seed, set selection,
//! creating the sets' events, outpost trigger events) and the per-tick start
//! of pending sets with the threshold and the cooldown.
//!
//! Rules: `docs/specs/events.md` §4.1–§4.5, §4.7 step 2, §5.1 steps 5–9,
//! §5.2–§5.5.
//!
//! Not modelled (inputs Abyssal does not have yet; documented in the spec's
//! status section): intensity (§6: taken as 0, so sets with a positive
//! `minintensity` never start), progress and crew-away (§7: the crew is
//! never away, the distance travelled is 0), the `allowatstart` distance
//! rule (§5.5 step 1: such sets never start), reset times (§5.6), per-ruin,
//! per-cave and per-wreck filters (§4.5 step 2: the body runs once), the
//! unlock-path event (§4.7 step 1), non-repeatable registration (§4.7 step
//! 3, §8.3), the destination requirements (§9.1), preloading (§4.1 step 8).

use std::sync::Arc;

use abyssal_content::events::{EventManagerSettings, EventPrefab, EventSet, SetEntry};
use abyssal_core::random::{GameRng, MtRandom, identifier_to_int, string_to_int, weighted_index};

use super::selected::SlotMap;
use super::{ActiveEvent, EventManager};
use crate::sim::Simulation;
use crate::sim::info::SyncedRng;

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
}

/// The round-start state of the manager (§3).
#[derive(Default)]
pub(crate) struct RoundState {
    pub input: RoundEventInput,
    pub settings: Option<EventManagerSettings>,
    pub rng: Option<MtRandom>,
    pub pending: Vec<Arc<EventSet>>,
    pub selected: SlotMap<usize, Vec<ActiveEvent>>,
    pub threshold: f32,
    pub cooldown: f32,
    pub duration: f32,
    pub started: bool,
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
    let Some(level) = &input.level else {
        return false;
    };
    (p.biome.is_empty() || p.biome.eq_ignore_ascii_case(&level.biome))
        && (p.required_layer.is_empty() || has_id(&level.layers, &p.required_layer))
        && (p.required_spawn_point_tag.is_empty()
            || has_id(&level.spawn_point_tags, &p.required_spawn_point_tag))
        && !has_id(&level.non_repeatable, &p.identifier)
        && faction_ok(&p.faction, input)
}

fn suitable_prefabs<'a>(e: &'a SetEntry, input: &RoundEventInput) -> Vec<&'a Arc<EventPrefab>> {
    e.prefabs
        .iter()
        .filter(|p| prefab_suitable(p, input))
        .collect()
}

impl EventManager {
    fn add_set(&mut self, set: &Arc<EventSet>) {
        if self.round.pending.iter().any(|s| Arc::ptr_eq(s, set)) {
            return;
        }
        self.round.pending.push(Arc::clone(set));
        self.create_events(set);
    }

    fn rng(&mut self) -> &mut MtRandom {
        let seed = self.round_seed;
        self.round
            .rng
            .get_or_insert_with(|| MtRandom::from_u32(seed))
    }

    /// `CreateEvents` (§4.5) without per-area filters.
    fn create_events(&mut self, set: &Arc<EventSet>) {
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
        if set.choose_random {
            if !entries.is_empty() {
                let mut unused: Vec<&SetEntry> = entries.clone();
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
                    let suitable = suitable_prefabs(entry, &input);
                    let pw: Vec<f32> = suitable.iter().map(|p| p.commonness).collect();
                    let Some(pi) = weighted_index(self.rng(), &pw) else {
                        continue;
                    };
                    let prefab = Arc::clone(suitable[pi]);
                    match self.new_instance(&prefab) {
                        Ok(ev) => {
                            self.round
                                .selected
                                .entry_or_insert_with(key(set), Vec::new)
                                .push(ev);
                            unused.remove(k);
                        }
                        Err(e) => tracing::error!("event set {}: {e}", set.identifier),
                    }
                }
            }
            if !set.children.is_empty() {
                if set.set_count > 1 {
                    let mut unused: Vec<Arc<EventSet>> = set.children.clone();
                    for _ in 0..set.set_count {
                        let allowed = allowed_sets(&unused, &input, false);
                        let Some(c) = pick_set(&allowed, &input, self.rng()) else {
                            break;
                        };
                        unused.retain(|x| !Arc::ptr_eq(x, &c));
                        self.create_events(&c);
                    }
                } else {
                    let allowed = allowed_sets(&set.children, &input, false);
                    if let Some(c) = pick_set(&allowed, &input, self.rng()) {
                        self.create_events(&c);
                    }
                }
            }
        } else {
            for entry in entries {
                let roll = self.rng().next_double();
                if roll > f64::from(entry.probability) {
                    continue;
                }
                let suitable = suitable_prefabs(entry, &input);
                let pw: Vec<f32> = suitable.iter().map(|p| p.commonness).collect();
                let Some(pi) = weighted_index(self.rng(), &pw) else {
                    continue;
                };
                let prefab = Arc::clone(suitable[pi]);
                match self.new_instance(&prefab) {
                    Ok(ev) => self
                        .round
                        .selected
                        .entry_or_insert_with(key(set), Vec::new)
                        .push(ev),
                    Err(e) => tracing::error!("event set {}: {e}", set.identifier),
                }
            }
            for c in &set.children {
                if valid_for_level(c, &input) && valid_for_location(c, &input) {
                    self.create_events(c);
                }
            }
        }
    }

    /// §5.2–§5.5: starts the pending sets that may start now.
    pub(crate) fn start_pending_sets(&mut self) {
        let Some(settings) = self.round.settings.clone() else {
            return;
        };
        let intensity = 0.0f32;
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
                if !self.can_start(&set, intensity) {
                    continue;
                }
                self.round.pending.remove(i);
                let events = self
                    .round
                    .selected
                    .get_mut(&key(&set))
                    .map(std::mem::take)
                    .unwrap_or_default();
                let mut cooldown = false;
                for ev in events {
                    if ev.prefab().trigger_cooldown {
                        cooldown = true;
                    }
                    self.round.threshold = settings.default_threshold;
                    self.active.push(ev);
                }
                if set.trigger_cooldown && cooldown {
                    self.round.cooldown = settings.cooldown;
                }
                if set.reset_time > 0.0 {
                    tracing::debug!(
                        "event set {}: reset time is not modelled yet",
                        set.identifier
                    );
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

    /// `CanStartEventSet` (§5.5) with the modelled inputs.
    fn can_start(&self, set: &EventSet, intensity: f32) -> bool {
        if !set.allow_at_start {
            return false;
        }
        if self.round.duration < set.min_mission_time {
            return false;
        }
        intensity >= set.min_intensity && intensity <= set.max_intensity
    }

    /// §5.1 steps 5–9 (single player, crew never away).
    pub(crate) fn round_update(&mut self, dt: f32) {
        if !self.round.started {
            return;
        }
        self.round.duration += dt;
        if let Some(s) = &self.round.settings {
            self.round.threshold = (self.round.threshold + s.threshold_increase * dt).min(1.0);
            self.round.cooldown -= dt;
        }
        self.start_pending_sets();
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
pub fn round_seed(level: Option<&LevelFacts>) -> u32 {
    let Some(l) = level else { return 0 };
    let mut s = string_to_int(&l.seed);
    for e in &l.event_history {
        s ^= identifier_to_int(e);
    }
    s as u32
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
        mgr.round.rng = Some(MtRandom::from_u32(mgr.round_seed));
        // §4.3.
        let roots: Vec<Arc<EventSet>> = mgr.shared.content.sets.clone();
        let allowed = allowed_sets(&roots, &input, true);
        let mut initial: Option<Arc<EventSet>> = None;
        let mut additive: Vec<Arc<EventSet>> = Vec::new();
        for s in allowed.iter().filter(|s| s.select_always) {
            if commonness(s, &input) <= 0.0 {
                continue;
            }
            if s.additive {
                additive.push(Arc::clone(s));
            } else if initial.is_none() {
                initial = Some(Arc::clone(s));
            }
        }
        for a in &additive {
            mgr.add_set(a);
        }
        if let Some(s) = &initial {
            mgr.add_set(s);
        } else if input.level.is_some() {
            let first = pick_set(&allowed, &input, mgr.rng());
            let mut extra = None;
            let initial = match first {
                Some(s) if s.additive => {
                    let non_additive: Vec<Arc<EventSet>> =
                        allowed.iter().filter(|x| !x.additive).cloned().collect();
                    let second = pick_set(&non_additive, &input, mgr.rng());
                    extra = Some(s);
                    second
                }
                other => other,
            };
            if let Some(s) = &initial {
                mgr.add_set(s);
            }
            if let Some(s) = &extra {
                mgr.add_set(s);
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
                        Ok(e) => mgr.active.push(e),
                        Err(e) => tracing::error!("outpost trigger event: {e}"),
                    },
                    None => tracing::error!("outpost trigger event \"{id}\" not found"),
                }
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
            .map(|e| e.prefab().identifier.clone())
            .collect();
        (pending, active)
    }
}
