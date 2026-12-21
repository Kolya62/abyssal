// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event sets: selection data, entries and child sets.
//! Rules: `docs/specs/events.md` §2.4.

use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::Issues;
use super::prefab::EventPrefab;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};

/// Level type flags (§2.4 `leveltype`).
pub mod level_type {
    /// `LocationConnection`.
    pub const LOCATION_CONNECTION: u8 = 1;
    /// `Outpost`.
    pub const OUTPOST: u8 = 2;
}

/// One entry of a set: one or more prefabs with shared weights.
#[derive(Debug, Clone)]
pub struct SetEntry {
    /// The prefabs that resolved (reference entries: standalone prefabs).
    pub prefabs: Vec<Arc<EventPrefab>>,
    /// Identifiers of a reference entry that did not resolve (reported
    /// when the set is used, §4.5 step 1).
    pub missing: Vec<String>,
    /// Entry commonness.
    pub commonness: f32,
    /// Entry probability.
    pub probability: f32,
    /// Entry faction.
    pub faction: String,
}

/// An event set (root or child).
#[derive(Debug, Clone)]
pub struct EventSet {
    /// Identifier (not unique for child sets).
    pub identifier: String,
    /// `biome`.
    pub biome: String,
    /// `minleveldifficulty`.
    pub min_level_difficulty: f32,
    /// `maxleveldifficulty` (raised to the minimum).
    pub max_level_difficulty: f32,
    /// `MinMapPosition`.
    pub min_map_position: f32,
    /// `MaxMapPosition` (raised to the minimum).
    pub max_map_position: f32,
    /// `Additive`.
    pub additive: bool,
    /// `SelectAlways`.
    pub select_always: bool,
    /// `leveltype` flags ([`level_type`]).
    pub level_type: u8,
    /// `Faction`.
    pub faction: String,
    /// `MinPopulation`.
    pub min_population: i32,
    /// `locationtype` (lower-cased); `None` = generic set.
    pub location_types: Option<Vec<String>>,
    /// `minintensity`.
    pub min_intensity: f32,
    /// `maxintensity` (raised to the minimum).
    pub max_intensity: f32,
    /// `chooserandom`.
    pub choose_random: bool,
    /// `eventcount`.
    pub event_count: i32,
    /// `setcount`.
    pub set_count: i32,
    /// `exhaustible`.
    pub exhaustible: bool,
    /// `mindistancetraveled`.
    pub min_distance_traveled: f32,
    /// `minmissiontime`.
    pub min_mission_time: f32,
    /// `allowatstart`.
    pub allow_at_start: bool,
    /// `perruin`.
    pub per_ruin: bool,
    /// `percave`.
    pub per_cave: bool,
    /// `perwreck`.
    pub per_wreck: bool,
    /// `disableinhuntinggrounds`.
    pub disable_in_hunting_grounds: bool,
    /// `ignorecooldown`.
    pub ignore_cooldown: bool,
    /// `ignoreintensity`.
    pub ignore_intensity: bool,
    /// `delaywhencrewaway`.
    pub delay_when_crew_away: bool,
    /// `onceperlevel` / `onceperoutpost`.
    pub once_per_level: bool,
    /// `triggereventcooldown`.
    pub trigger_cooldown: bool,
    /// `campaign`.
    pub campaign: bool,
    /// `ResetTime`.
    pub reset_time: f32,
    /// `CampaignTutorialOnly`.
    pub campaign_tutorial_only: bool,
    /// `RequiredLayer`.
    pub required_layer: String,
    /// `RequiredSpawnPointTag`.
    pub required_spawn_point_tag: String,
    /// `ForceAtDiscoveredNr`.
    pub force_at_discovered: i32,
    /// `ForceAtVisitedNr`.
    pub force_at_visited: i32,
    /// Default commonness.
    pub commonness: f32,
    /// Commonness overrides: generation parameter identifier (lower-cased)
    /// → commonness, first per key.
    pub commonness_overrides: Vec<(String, f32)>,
    /// `OverrideEventCount`: location type (lower-cased) → count.
    pub event_count_overrides: Vec<(String, i32)>,
    /// Entries in order.
    pub entries: Vec<SetEntry>,
    /// Child sets in order.
    pub children: Vec<Arc<EventSet>>,
}

fn level_type_flags(value: &str, issues: &mut Issues) -> u8 {
    let mut flags = 0;
    for part in value.split(',') {
        let p = part.trim();
        if p.eq_ignore_ascii_case("locationconnection") {
            flags |= level_type::LOCATION_CONNECTION;
        } else if p.eq_ignore_ascii_case("outpost") {
            flags |= level_type::OUTPOST;
        } else if let Ok(n) = p.parse::<u8>() {
            flags |= n;
        } else {
            issues.error(format!("event set: invalid level type \"{value}\""));
            return 0;
        }
    }
    flags
}

impl EventSet {
    /// Parses a set element; `parent` gives the inherited values.
    pub fn parse(
        el: &Element,
        parent: Option<&EventSet>,
        identifier: &str,
        standalone: &[Arc<EventPrefab>],
        issues: &mut Issues,
    ) -> Self {
        let inherit = |name: &str, from: fn(&EventSet) -> bool, root: bool| {
            el.attr(name)
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or_else(|| parent.map_or(root, from))
        };
        let level_type = match el.attr("leveltype") {
            Some(v) => level_type_flags(v, issues),
            None => parent.map_or(level_type::LOCATION_CONNECTION, |p| p.level_type),
        };
        let per_ruin = bool_or(el, "perruin", false);
        let per_cave = bool_or(el, "percave", false);
        let per_wreck = bool_or(el, "perwreck", false);
        if [per_ruin, per_cave, per_wreck]
            .iter()
            .filter(|b| **b)
            .count()
            > 1
        {
            issues.warn(format!(
                "event set \"{identifier}\": more than one of perruin, percave, perwreck"
            ));
        }
        let per_any = per_ruin || per_cave || per_wreck;
        let min_level = f32_or(el, "minleveldifficulty", 0.0);
        let min_map = f32_or(el, "minmapposition", 0.0);
        let min_intensity = f32_or(el, "minintensity", 0.0);
        let event_count = i32_or(el, "eventcount", 1);
        let campaign = el
            .attr("campaign")
            .and_then(|v| values::parse_bool(v).ok())
            .unwrap_or_else(|| {
                level_type == level_type::OUTPOST || parent.is_some_and(|p| p.campaign)
            });
        let force_at_discovered = i32_or(el, "forceatdiscoverednr", -1);
        let force_at_visited = i32_or(el, "forceatvisitednr", -1);
        if force_at_discovered >= 0 && force_at_visited >= 0 {
            issues.error(format!(
                "event set \"{identifier}\": both ForceAtDiscoveredNr and ForceAtVisitedNr are set"
            ));
        }
        if el.attr("probability").is_some() {
            issues.warn(format!(
                "event set \"{identifier}\": probability is not supported in event sets"
            ));
        }
        let once_per_level = el
            .attr("onceperlevel")
            .or_else(|| el.attr("onceperoutpost"))
            .and_then(|v| values::parse_bool(v).ok())
            .unwrap_or_else(|| parent.is_some_and(|p| p.once_per_level));
        let mut set = Self {
            identifier: identifier.to_owned(),
            biome: str_or(el, "biome").trim().to_owned(),
            min_level_difficulty: min_level,
            max_level_difficulty: f32_or(el, "maxleveldifficulty", 100.0).max(min_level),
            min_map_position: min_map,
            max_map_position: f32_or(el, "maxmapposition", 1.0).max(min_map),
            additive: bool_or(el, "additive", false),
            select_always: bool_or(el, "selectalways", false),
            level_type,
            faction: str_or(el, "faction").trim().to_owned(),
            min_population: i32_or(el, "minpopulation", 0),
            location_types: el
                .attr("locationtype")
                .map(|v| values::identifier_list(v).map(str::to_lowercase).collect()),
            min_intensity,
            max_intensity: f32_or(el, "maxintensity", 100.0).max(min_intensity),
            choose_random: bool_or(el, "chooserandom", false),
            event_count,
            set_count: i32_or(el, "setcount", 1),
            exhaustible: inherit("exhaustible", |p| p.exhaustible, false),
            min_distance_traveled: f32_or(el, "mindistancetraveled", 0.0),
            min_mission_time: f32_or(el, "minmissiontime", 0.0),
            allow_at_start: inherit("allowatstart", |p| p.allow_at_start, false),
            per_ruin,
            per_cave,
            per_wreck,
            disable_in_hunting_grounds: inherit(
                "disableinhuntinggrounds",
                |p| p.disable_in_hunting_grounds,
                false,
            ),
            ignore_cooldown: el
                .attr("ignorecooldown")
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or_else(|| parent.map_or(per_any, |p| p.ignore_cooldown)),
            ignore_intensity: inherit("ignoreintensity", |p| p.ignore_intensity, false),
            delay_when_crew_away: el
                .attr("delaywhencrewaway")
                .and_then(|v| values::parse_bool(v).ok())
                .unwrap_or_else(|| parent.map_or(!per_any, |p| p.delay_when_crew_away)),
            once_per_level,
            trigger_cooldown: inherit("triggereventcooldown", |p| p.trigger_cooldown, true),
            campaign,
            reset_time: el
                .attr("resettime")
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or_else(|| parent.map_or(0.0, |p| p.reset_time)),
            campaign_tutorial_only: inherit(
                "campaigntutorialonly",
                |p| p.campaign_tutorial_only,
                false,
            ),
            required_layer: str_or(el, "requiredlayer").trim().to_owned(),
            required_spawn_point_tag: str_or(el, "requiredspawnpointtag").trim().to_owned(),
            force_at_discovered,
            force_at_visited,
            commonness: f32_or(el, "commonness", 1.0),
            commonness_overrides: Vec::new(),
            event_count_overrides: Vec::new(),
            entries: Vec::new(),
            children: Vec::new(),
        };
        for (index, child) in el.children.iter().enumerate() {
            if child.is("commonness") {
                set.commonness = f32_or(child, "commonness", set.commonness);
                for o in child.children_named("override") {
                    let key = str_or(o, "leveltype").trim().to_lowercase();
                    if !set.commonness_overrides.iter().any(|(k, _)| *k == key) {
                        set.commonness_overrides
                            .push((key, f32_or(o, "commonness", 0.0)));
                    }
                }
            } else if child.is("eventset") {
                let id = child
                    .attr("identifier")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| format!("{identifier}-{index}"), str::to_owned);
                let c = EventSet::parse(child, Some(&set), &id, standalone, issues);
                set.children.push(Arc::new(c));
            } else if child.is("overrideeventcount") {
                let key = str_or(child, "locationtype").trim().to_lowercase();
                if !set.event_count_overrides.iter().any(|(k, _)| *k == key) {
                    set.event_count_overrides
                        .push((key, i32_or(child, "eventcount", event_count)));
                }
            } else if child.children.is_empty()
                && child
                    .attributes
                    .first()
                    .is_some_and(|(n, _)| n.eq_ignore_ascii_case("identifier"))
            {
                set.entries.push(reference_entry(child, standalone));
            } else {
                let id = child
                    .attr("identifier")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map_or_else(|| format!("{identifier}-{index}"), str::to_owned);
                let prefab = Arc::new(EventPrefab::parse(child, &id, false, issues));
                set.entries.push(SetEntry {
                    commonness: prefab.commonness,
                    probability: prefab.probability,
                    faction: prefab.faction.clone(),
                    prefabs: vec![prefab],
                    missing: Vec::new(),
                });
            }
        }
        set
    }

    /// The commonness of this set for a level (§4.4): the override for the
    /// level's generation parameters, else for the start outpost's, else for
    /// the end outpost's, else the default.
    pub fn commonness_for(&self, keys: &[&str]) -> f32 {
        for k in keys {
            if let Some((_, c)) = self
                .commonness_overrides
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(k))
            {
                return *c;
            }
        }
        self.commonness
    }

    /// The event count for a start location type (§4.5).
    pub fn event_count_for(&self, location_type: Option<&str>) -> i32 {
        location_type
            .and_then(|t| {
                self.event_count_overrides
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(t))
            })
            .map_or(self.event_count, |(_, c)| *c)
    }

    /// Every prefab of every entry, then of every child set, depth first.
    pub fn all_prefabs(&self, out: &mut Vec<Arc<EventPrefab>>) {
        for e in &self.entries {
            out.extend(e.prefabs.iter().cloned());
        }
        for c in &self.children {
            c.all_prefabs(out);
        }
    }
}

fn reference_entry(el: &Element, standalone: &[Arc<EventPrefab>]) -> SetEntry {
    let mut prefabs = Vec::new();
    let mut missing = Vec::new();
    for id in values::identifier_list(str_or(el, "identifier")) {
        match standalone
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(id))
        {
            Some(p) => prefabs.push(Arc::clone(p)),
            None => missing.push(id.to_owned()),
        }
    }
    let own = |name: &str| {
        el.attr(name)
            .and_then(|v| values::parse_f32(v.trim()).ok())
            .filter(|v| *v >= 0.0)
    };
    let largest = |f: fn(&EventPrefab) -> f32| {
        prefabs
            .iter()
            .map(|p| f(p))
            .fold(None, |acc: Option<f32>, v| {
                Some(acc.map_or(v, |a| a.max(v)))
            })
            .unwrap_or(0.0)
    };
    let commonness = own("commonness").unwrap_or_else(|| largest(|p| p.commonness));
    let probability = own("probability").unwrap_or_else(|| largest(|p| p.probability));
    SetEntry {
        commonness,
        probability,
        faction: str_or(el, "faction").trim().to_owned(),
        prefabs,
        missing,
    }
}
