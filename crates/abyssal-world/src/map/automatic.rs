// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions the factions create by themselves: in the level the crew
//! enters, and across the map between rounds.
//!
//! Rules: `docs/specs/missions.md` §4.6.

use abyssal_content::factions::{AutomaticMission, AutomaticMissionPlace};
use abyssal_core::random::{GameRng, MtRandom, shuffle, string_to_int, weighted_index};

use super::content::{FactionDef, MapContent, id_eq};
use super::missions::{Mission, add, allowed, in_connection};
use super::model::{CampaignMap, Location};
use super::type_change::distance_to_match;

/// What the automatic missions read besides the map.
pub struct FactionInput<'a> {
    /// A faction's current reputation.
    pub reputation: &'a dyn Fn(&FactionDef) -> f32,
    /// Levels passed so far (`totalpassedlevels`).
    pub passed_levels: i32,
}

/// Where one mission would take place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Location(usize),
    Connection(usize),
}

/// The generator of a level: its seed text followed by the number of passed
/// levels.
fn generator(seed: &str, passed_levels: i32) -> Option<MtRandom> {
    MtRandom::new(string_to_int(&format!("{seed}{passed_levels}")))
        .map_err(|e| tracing::error!("automatic missions: {e}"))
        .ok()
}

/// 0 at `a`, 1 at `b`, clamped; equal bounds are a step.
pub(super) fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a == b {
        return if v >= b { 1.0 } else { 0.0 };
    }
    ((v - a) / (b - a)).clamp(0.0, 1.0)
}

fn owned_by(l: Option<&Location>, faction: &FactionDef) -> bool {
    l.and_then(|l| l.faction.as_deref())
        .is_some_and(|f| id_eq(f, &faction.identifier))
}

fn near_own_outpost(
    map: &CampaignMap,
    a: &AutomaticMission,
    faction: &FactionDef,
    from: usize,
) -> bool {
    a.max_from_faction_outpost.is_none_or(|max| {
        distance_to_match(
            map,
            from,
            max,
            &|l| owned_by(map.locations.get(l), faction),
            &|_| false,
        )
        .is_some_and(|d| d <= max)
    })
}

/// The mission may take place there (§4.6 "Valid for"). `entering` = the
/// connection whose level is being entered.
fn valid(
    map: &CampaignMap,
    a: &AutomaticMission,
    faction: &FactionDef,
    place: Place,
    entering: Option<usize>,
) -> bool {
    match (a.place, place) {
        (AutomaticMissionPlace::Outpost, Place::Location(l)) => {
            let Some(current) = map.current_location else {
                return false;
            };
            near_own_outpost(map, a, faction, l)
                && distance_to_match(map, current, a.max_from_current, &|x| x == l, &|_| false)
                    .is_some_and(|d| d <= a.max_from_current)
        }
        (AutomaticMissionPlace::LocationConnection, Place::Connection(c)) => {
            let Some(ends) = map.connections.get(c).map(|c| c.locations) else {
                return false;
            };
            if a.only_between_own_outposts
                && !ends
                    .iter()
                    .all(|&l| owned_by(map.locations.get(l), faction))
            {
                return false;
            }
            // Quirk: the distance from the current location never rejects a
            // connection (§4.6).
            ends.iter().any(|&l| near_own_outpost(map, a, faction, l))
                && (a.max_from_current > 0 || entering == Some(c))
        }
        _ => false,
    }
}

/// One attempt to create a mission (§4.6 "Creating one").
fn attempt(
    map: &CampaignMap,
    content: &MapContent,
    a: &AutomaticMission,
    faction: &FactionDef,
    place: Place,
    created: &[Mission],
    input: &FactionInput<'_>,
) -> Option<Mission> {
    let level = match place {
        Place::Location(l) => map.locations.get(l)?.level.as_ref()?,
        Place::Connection(c) => map.connections.get(c)?.level.as_ref()?,
    };
    let mut rng = generator(&level.seed, input.passed_levels)?;
    let [min, max] = a.probability;
    let [low, high] = a.reputation;
    let t = inverse_lerp(low, high, (input.reputation)(faction));
    if rng.next_double() > f64::from(min + (max - min) * t) {
        return None;
    }
    let candidates = content.missions.with_tag(&a.tag);
    let weights: Vec<f32> = candidates.iter().map(|p| p.commonness as f32).collect();
    let prefab = candidates.get(weighted_index(&mut rng, &weights)?)?;
    prefab.class?;
    if prefab.disallow_same_type && created.iter().any(|m| m.prefab.same_type(prefab)) {
        return None;
    }
    let there: Vec<&Mission> = match place {
        Place::Location(l) => map.locations.get(l)?.missions.available().collect(),
        Place::Connection(c) => in_connection(map, c),
    };
    if prefab.disallow_same_type && there.iter().any(|m| m.prefab.same_type(prefab)) {
        return None;
    }
    let ends = match place {
        Place::Location(l) => [l, l],
        Place::Connection(c) => {
            let [a, b] = map.connections.get(c)?.locations;
            let suitable = |from: usize, to: usize| {
                owned_by(map.locations.get(from), faction)
                    && allowed(map, content, prefab, from, to)
            };
            match (suitable(a, b), suitable(b, a)) {
                (true, false) => [a, b],
                (false, true) => [b, a],
                (false, false) => return None,
                (true, true) if rng.next_double() < 0.5 => [b, a],
                (true, true) => [a, b],
            }
        }
    };
    Some(Mission::new(prefab, ends))
}

/// The faction's missions of one kind (`here` = max distance 0) that its
/// reputation allows, shuffled.
fn shuffled<'a>(
    faction: &'a FactionDef,
    here: bool,
    rng: &mut impl GameRng,
) -> Vec<&'a AutomaticMission> {
    let mut list: Vec<&AutomaticMission> = faction
        .automatic_missions
        .iter()
        .filter(|a| {
            if here {
                a.max_from_current == 0
            } else {
                a.max_from_current > 0
            }
        })
        .collect();
    shuffle(rng, &mut list);
    list
}

fn by_menu_order(content: &MapContent) -> Vec<&FactionDef> {
    let mut v: Vec<&FactionDef> = content.factions.iter().collect();
    v.sort_by_key(|f| f.menu_order);
    v
}

fn reputation_fits(a: &AutomaticMission, value: f32) -> bool {
    a.reputation[0] <= value && value <= a.reputation[1]
}

/// The automatic missions of the connection whose level is being entered
/// (§4.6 "Per level"). They are extras of the round.
pub fn for_connection(
    map: &CampaignMap,
    content: &MapContent,
    connection: usize,
    input: &FactionInput<'_>,
) -> Vec<Mission> {
    let mut out: Vec<Mission> = Vec::new();
    let Some(level) = map
        .connections
        .get(connection)
        .and_then(|c| c.level.as_ref())
    else {
        return out;
    };
    let Some(mut rng) = generator(&level.seed, input.passed_levels) else {
        return out;
    };
    for faction in by_menu_order(content) {
        for a in shuffled(faction, true, &mut rng) {
            let place = Place::Connection(connection);
            if reputation_fits(a, (input.reputation)(faction))
                && valid(map, a, faction, place, Some(connection))
            {
                out.extend(attempt(map, content, a, faction, place, &out, input));
            }
        }
    }
    out
}

/// The automatic missions elsewhere (§4.6 "Across the map"): a part of
/// every world step.
pub fn across_map(
    map: &mut CampaignMap,
    content: &MapContent,
    input: &FactionInput<'_>,
    unsynced: &mut MtRandom,
) {
    for faction in by_menu_order(content) {
        for a in shuffled(faction, false, unsynced) {
            if !reputation_fits(a, (input.reputation)(faction)) {
                continue;
            }
            let places = (0..map.locations.len())
                .filter(|l| Some(*l) != map.current_location && map.discovered.contains(l))
                .map(Place::Location)
                .chain(
                    (0..map.connections.len())
                        .filter(|&c| {
                            map.connections[c]
                                .locations
                                .iter()
                                .any(|l| map.discovered.contains(l))
                        })
                        .map(Place::Connection),
                )
                .collect::<Vec<_>>();
            for place in places {
                if !valid(map, a, faction, place, None) {
                    continue;
                }
                if let Some(m) = attempt(map, content, a, faction, place, &[], input) {
                    tracing::info!(
                        "faction {}: mission {} appeared at {}",
                        faction.identifier,
                        m.prefab.identifier,
                        map.locations
                            .get(m.locations[0])
                            .map_or("", |l| &l.display_name)
                    );
                    add(map, m.locations[0], m);
                }
            }
        }
    }
}
