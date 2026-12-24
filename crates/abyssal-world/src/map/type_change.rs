// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Location type changes: the `<ChangeTo>` rules of a location type, their
//! probability for a location, the per-world-step processing and applying
//! a change.
//!
//! Rules: `docs/specs/campaign-map.md` §9.4.

use abyssal_core::random::{MtRandom, range_f32, range_i32, weighted_index};
use abyssal_xml::Element;

use super::content::{MapContent, attr, bool_attr, f32_attr, i32_attr, id_list, point_attr};
use super::model::{CampaignMap, PendingTypeChange};
use super::names::MapTexts;
use super::rules::{ChangeTypeOptions, change_type};

/// The rule index of a mission's type change: it is no rule of the type, so
/// it has no proximity timers.
const NO_RULE: usize = usize::MAX;

/// `Add` or `Multiply`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Function {
    /// Added to the probability.
    #[default]
    Add,
    /// Multiplies the probability.
    Multiply,
}

/// The requirement attributes shared by a rule's root and its modifiers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Requirement {
    /// `RequiredLocations` (legacy `requiredadjacentlocations`).
    pub required_locations: Vec<String>,
    /// `RequiredProximity` (default 1, at least 0).
    pub required_proximity: i32,
    /// `RequireBeaconStation`.
    pub require_beacon_station: bool,
    /// `RequireHuntingGrounds`.
    pub require_hunting_grounds: bool,
    /// `MinPopulation` (0).
    pub min_population: f32,
    /// `MaxPopulation` (1).
    pub max_population: f32,
    /// `Function`.
    pub function: Function,
    /// `ProbabilityModifier` (alias `probability`; 0 for Add, 1 for
    /// Multiply).
    pub probability_modifier: f32,
    /// `RequiredProximityForProbabilityIncrease` (−1).
    pub proximity_for_increase: i32,
    /// `ProximityProbabilityIncrease` (0).
    pub proximity_increase: f32,
}

impl Requirement {
    fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut required = id_list(el, "requiredlocations");
        if attr(el, "requiredlocations").is_none() {
            required = id_list(el, "requiredadjacentlocations");
        }
        let function = match attr(el, "function").map(str::trim) {
            None => Function::Add,
            Some(v) if v.eq_ignore_ascii_case("add") => Function::Add,
            Some(v) if v.eq_ignore_ascii_case("multiply") => Function::Multiply,
            Some(v) => {
                errors.push(format!("location type change: invalid function {v:?}"));
                Function::Add
            }
        };
        let default_modifier = match function {
            Function::Add => 0.0,
            Function::Multiply => 1.0,
        };
        let probability_modifier = match attr(el, "probability") {
            Some(_) => f32_attr(el, "probability", default_modifier, errors),
            None => f32_attr(el, "probabilitymodifier", default_modifier, errors),
        };
        Self {
            required_locations: required,
            required_proximity: i32_attr(el, "requiredproximity", 1, errors).max(0),
            require_beacon_station: bool_attr(el, "requirebeaconstation", false),
            require_hunting_grounds: bool_attr(el, "requirehuntinggrounds", false),
            min_population: f32_attr(el, "minpopulation", 0.0, errors),
            max_population: f32_attr(el, "maxpopulation", 1.0, errors),
            function,
            probability_modifier,
            proximity_for_increase: i32_attr(
                el,
                "requiredproximityforprobabilityincrease",
                -1,
                errors,
            ),
            proximity_increase: f32_attr(el, "proximityprobabilityincrease", 0.0, errors),
        }
    }

    /// Has a nearby location requirement.
    pub fn has_nearby(&self) -> bool {
        self.require_beacon_station
            || self.require_hunting_grounds
            || !self.required_locations.is_empty()
    }
}

/// One `<ChangeTo>` rule.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChangeRule {
    /// Target type (`type`, legacy `to`).
    pub to: String,
    /// `probability` (0).
    pub probability: f32,
    /// `requirediscovered`.
    pub require_discovered: bool,
    /// `disallowedadjacentlocations`.
    pub disallowed_adjacent: Vec<String>,
    /// `disallowedproximity` (default 1, at least 1).
    pub disallowed_proximity: i32,
    /// `requireddurationrange` (legacy `requiredduration` = both).
    pub duration_range: [i32; 2],
    /// `cooldownafterchange` (≥ 0).
    pub cooldown: i32,
    /// `messagetag`.
    pub message_tag: String,
    /// The root requirements.
    pub requirements: Requirement,
    /// `<Modifier>` / `<Requirement>` children in order.
    pub modifiers: Vec<Requirement>,
}

impl ChangeRule {
    /// Reads a `<ChangeTo>` element of the type `from`.
    pub fn parse(from: &str, el: &Element, errors: &mut Vec<String>) -> Self {
        Self::parse_with(from, el, 0.0, errors)
    }

    /// Reads the `<LocationTypeChange>` of a mission (`missions.md` §2.4).
    pub fn parse_of_mission(el: &Element, errors: &mut Vec<String>) -> Self {
        Self::parse_with(attr(el, "from").unwrap_or("").trim(), el, 1.0, errors)
    }

    fn parse_with(
        from: &str,
        el: &Element,
        default_probability: f32,
        errors: &mut Vec<String>,
    ) -> Self {
        let to = attr(el, "type")
            .or_else(|| attr(el, "to"))
            .unwrap_or("")
            .trim()
            .to_owned();
        let mut duration_range = point_attr(el, "requireddurationrange", [0, 0]);
        if attr(el, "requiredduration").is_some() {
            let d = i32_attr(el, "requiredduration", 0, errors);
            duration_range = [d, d];
        }
        let modifiers = el
            .children
            .iter()
            .filter(|c| c.is("modifier") || c.is("requirement"))
            .map(|c| Requirement::parse(c, errors))
            .collect();
        Self {
            message_tag: attr(el, "messagetag").map_or_else(
                || format!("LocationChange.{from}.ChangeTo.{to}"),
                str::to_owned,
            ),
            to,
            probability: f32_attr(el, "probability", default_probability, errors),
            require_discovered: bool_attr(el, "requirediscovered", false),
            disallowed_adjacent: id_list(el, "disallowedadjacentlocations"),
            disallowed_proximity: i32_attr(el, "disallowedproximity", 1, errors).max(1),
            duration_range,
            cooldown: i32_attr(el, "cooldownafterchange", 0, errors).max(0),
            requirements: Requirement::parse(el, errors),
            modifiers,
        }
    }
}

/// Distance to the closest location or connection matching the criteria
/// (the original's breadth-first walk, quirks kept: a matching connection
/// of a location at distance d counts as d; the walk stops with "none" after
/// the first location of a batch beyond `max`).
pub(super) fn distance_to_match(
    map: &CampaignMap,
    start: usize,
    max: i32,
    loc_ok: &dyn Fn(usize) -> bool,
    conn_ok: &dyn Fn(usize) -> bool,
) -> Option<i32> {
    let mut distance = 0;
    let mut batch = vec![start];
    let mut checked: Vec<usize> = Vec::new();
    while !batch.is_empty() {
        let mut next: Vec<usize> = Vec::new();
        for &l in &batch {
            checked.push(l);
            if loc_ok(l) {
                return Some(distance);
            }
            let Some(loc) = map.locations.get(l) else {
                continue;
            };
            for &c in &loc.connections {
                if conn_ok(c) {
                    return Some(distance);
                }
                let Some(conn) = map.connections.get(c) else {
                    continue;
                };
                let other = conn.other(l);
                if !checked.contains(&other) && !next.contains(&other) {
                    next.push(other);
                }
            }
            if distance > max {
                return None;
            }
        }
        distance += 1;
        batch = next;
    }
    None
}

/// What the probability needs to know about a location besides the map.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LocationFacts {
    /// Population ÷ base population (1 when unknown, 0 when the base is 0).
    pub population_fraction: f32,
}

fn within(map: &CampaignMap, content: &MapContent, loc: usize, r: &Requirement, d: i32) -> bool {
    let radiation = map.radiation.as_ref();
    let loc_ok = |l: usize| {
        map.locations.get(l).is_some_and(|x| {
            r.required_locations.iter().any(|t| x.is_type(t))
                && !x.is_critically_radiated(radiation)
        })
    };
    let conn_ok = |c: usize| {
        map.connections
            .get(c)
            .and_then(|c| c.level.as_ref())
            .is_some_and(|l| {
                (r.require_beacon_station && l.has_beacon_station && l.is_beacon_active)
                    || (r.require_hunting_grounds && l.has_hunting_grounds)
            })
    };
    let _ = content;
    distance_to_match(map, loc, d, &loc_ok, &conn_ok).is_some_and(|x| x <= d)
}

/// The probability of a rule for a location (§9.4 "Probability").
pub fn probability(
    map: &CampaignMap,
    content: &MapContent,
    loc: usize,
    rule_index: usize,
    rule: &ChangeRule,
    facts: LocationFacts,
) -> f32 {
    let Some(l) = map.locations.get(loc) else {
        return 0.0;
    };
    if rule.require_discovered && !map.discovered.contains(&loc) {
        return 0.0;
    }
    if l.is_critically_radiated(map.radiation.as_ref())
        || l.type_change_cooldown > 0
        || l.is_gate_between_biomes
    {
        return 0.0;
    }
    if !rule.disallowed_adjacent.is_empty() {
        let bad = |x: usize| {
            map.locations
                .get(x)
                .is_some_and(|o| rule.disallowed_adjacent.iter().any(|t| o.is_type(t)))
        };
        if distance_to_match(map, loc, rule.disallowed_proximity, &bad, &|_| false)
            .is_some_and(|d| d <= rule.disallowed_proximity)
        {
            return 0.0;
        }
    }
    let p = facts.population_fraction;
    let root = &rule.requirements;
    if p < root.min_population
        || p > root.max_population
        || (root.has_nearby() && !within(map, content, loc, root, root.required_proximity))
    {
        return 0.0;
    }
    let mut prob = rule.probability;
    for (mi, m) in rule.modifiers.iter().enumerate() {
        if p < m.min_population || p > m.max_population {
            continue;
        }
        if !m.has_nearby() || within(map, content, loc, m, m.required_proximity) {
            match m.function {
                Function::Add => prob += m.probability_modifier,
                Function::Multiply => prob *= m.probability_modifier,
            }
        }
        if let Some((_, timer)) = l
            .proximity_timers
            .iter()
            .find(|(k, _)| *k == (rule_index, mi))
            && within(map, content, loc, m, m.proximity_for_increase)
        {
            let t = *timer as f32;
            match m.function {
                Function::Add => prob += m.proximity_increase * t,
                Function::Multiply => prob *= 1.0 + m.proximity_increase * t,
            }
        }
    }
    prob
}

/// A type change that happened (the client's notification, §9.4
/// "Applying").
#[derive(Debug, Clone, PartialEq)]
pub struct TypeChangeNotice {
    /// The location.
    pub location: usize,
    /// Its display name before.
    pub previous_name: String,
    /// The rule's message tag (`<tag>.<faction>` first).
    pub message_tag: String,
}

/// Inputs of a world step's type changes.
pub struct TypeChangeInput<'a> {
    /// Map content.
    pub content: &'a MapContent,
    /// Location name texts.
    pub texts: &'a dyn MapTexts,
}

/// Applies a rule's change (§9.4 "Applying"). Returns false when blocked or
/// the target type is unknown.
pub fn apply_change(
    map: &mut CampaignMap,
    input: &TypeChangeInput<'_>,
    loc: usize,
    rule_index: usize,
    rule: &ChangeRule,
    unsynced: &mut MtRandom,
    notices: &mut Vec<TypeChangeNotice>,
) -> bool {
    let tag = &rule.message_tag;
    if !change_location(map, input, loc, &rule.to, tag, unsynced, notices) {
        return false;
    }
    if let Some(l) = map.locations.get_mut(loc) {
        l.type_change_cooldown = rule.cooldown;
        l.proximity_timers.retain(|((r, _), _)| *r != rule_index);
    }
    true
}

/// Turns a location into another type; the news about it has the text
/// `message_tag`. Returns false when blocked or the type is unknown.
pub fn change_location(
    map: &mut CampaignMap,
    input: &TypeChangeInput<'_>,
    loc: usize,
    to: &str,
    message_tag: &str,
    unsynced: &mut MtRandom,
    notices: &mut Vec<TypeChangeNotice>,
) -> bool {
    let content = input.content;
    let Some(new_index) = content.location_type_index(to) else {
        tracing::error!("cannot change a location's type: location type \"{to}\" not found");
        return false;
    };
    let radiation = map.radiation.clone();
    let Some(l) = map.locations.get_mut(loc) else {
        return false;
    };
    let old_type = content.location_type(&l.location_type);
    if l.type_changes_blocked(content) {
        return false;
    }
    let previous_name = l.display_name.clone();
    if let (Some(old), Some(new)) = (old_type, content.location_types.get(new_index))
        && (old.outpost_team != new.outpost_team || old.has_outpost != new.has_outpost)
    {
        l.missions.clear();
        l.initial_missions.clear();
    }
    let critically_radiated = l.is_critically_radiated(radiation.as_ref());
    change_type(
        content,
        input.texts,
        l,
        new_index,
        ChangeTypeOptions {
            create_stores: false,
            unlock_missions: true,
            critically_radiated,
        },
        unsynced,
    );
    l.time_since_last_type_change = 0;
    l.type_change_cooldown = 0;
    l.pending_type_change = None;
    notices.push(TypeChangeNotice {
        location: loc,
        previous_name,
        message_tag: message_tag.to_owned(),
    });
    super::missions::settle(map, content, unsynced);
    true
}

/// One world step's type change processing of a location (§9.4 "Per world
/// step"); `may_pick` = not the selected destination and not a gate.
/// Returns true when the type changed.
pub fn process_location(
    map: &mut CampaignMap,
    input: &TypeChangeInput<'_>,
    loc: usize,
    may_pick: bool,
    facts: LocationFacts,
    unsynced: &mut MtRandom,
    notices: &mut Vec<TypeChangeNotice>,
) -> bool {
    let content = input.content;
    let Some(l) = map.locations.get_mut(loc) else {
        return false;
    };
    l.time_since_last_type_change = l.time_since_last_type_change.saturating_add(1);
    l.type_change_cooldown = l.type_change_cooldown.saturating_sub(1);
    let rules: Vec<ChangeRule> = content
        .location_type(&l.location_type)
        .map(|t| t.change_rules.clone())
        .unwrap_or_default();
    match l.pending_type_change.clone() {
        Some(PendingTypeChange::Rule { index, timer }) => {
            let Some(rule) = rules.get(index) else {
                l.pending_type_change = None;
                return false;
            };
            if probability(map, content, loc, index, rule, facts) <= 0.0 {
                if let Some(l) = map.locations.get_mut(loc) {
                    l.pending_type_change = None;
                }
                return false;
            }
            let timer = timer - 1;
            if let Some(l) = map.locations.get_mut(loc) {
                l.pending_type_change = Some(PendingTypeChange::Rule { index, timer });
            }
            if timer <= 0 {
                return apply_change(map, input, loc, index, rule, unsynced, notices);
            }
            return false;
        }
        Some(PendingTypeChange::Mission { identifier, timer }) => {
            // A change whose mission is missing (a disabled mod) stays as it
            // is (`save-format.md` §12.2 class 2).
            let Some(el) = content
                .missions
                .get(&identifier)
                .and_then(|p| p.location_type_change.as_ref())
            else {
                return false;
            };
            let rule = ChangeRule::parse_of_mission(el, &mut Vec::new());
            let allowed = probability(map, content, loc, NO_RULE, &rule, facts) > 0.0;
            let timer = timer - 1;
            if let Some(l) = map.locations.get_mut(loc) {
                l.pending_type_change =
                    allowed.then_some(PendingTypeChange::Mission { identifier, timer });
            }
            return allowed
                && timer <= 0
                && apply_change(map, input, loc, NO_RULE, &rule, unsynced, notices);
        }
        None => {}
    }
    if !may_pick {
        return false;
    }
    let allowed: Vec<(usize, f32)> = rules
        .iter()
        .enumerate()
        .map(|(i, r)| (i, probability(map, content, loc, i, r, facts)))
        .filter(|(_, p)| *p > 0.0)
        .collect();
    let sum: f32 = allowed.iter().map(|(_, p)| *p).sum();
    if range_f32(unsynced, 0.0, 1.0) < sum {
        let weights: Vec<f32> = allowed.iter().map(|(_, p)| *p).collect();
        if let Some(k) = weighted_index(unsynced, &weights) {
            let (index, _) = allowed[k];
            let rule = &rules[index];
            if rule.duration_range[0] > 0 {
                let delay = range_i32(unsynced, rule.duration_range[0], rule.duration_range[1]);
                if let Some(l) = map.locations.get_mut(loc) {
                    l.pending_type_change = Some(PendingTypeChange::Rule {
                        index,
                        timer: delay,
                    });
                }
                return false;
            }
            return apply_change(map, input, loc, index, rule, unsynced, notices);
        }
    }
    // Proximity timers.
    for (ri, r) in rules.iter().enumerate() {
        for (mi, m) in r.modifiers.iter().enumerate() {
            let near = within(map, content, loc, m, m.proximity_for_increase);
            let Some(l) = map.locations.get_mut(loc) else {
                return false;
            };
            if near {
                match l.proximity_timers.iter_mut().find(|(k, _)| *k == (ri, mi)) {
                    Some((_, t)) => *t += 1,
                    None => l.proximity_timers.push(((ri, mi), 1)),
                }
            } else {
                l.proximity_timers.retain(|(k, _)| *k != (ri, mi));
            }
        }
    }
    false
}
