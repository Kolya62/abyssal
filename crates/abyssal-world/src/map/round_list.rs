// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The missions of the coming round: the selected missions that take place
//! in its level, and the extras every round creates for itself (side
//! objectives of the level, missions of the factions, end levels).
//!
//! Rules: `docs/specs/missions.md` §5.2, §5.3.

use std::sync::Arc;

use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::{MtRandom, string_to_int, weighted_index};

use super::automatic::{self, FactionInput, inverse_lerp};
use super::content::{LevelType, MapContent};
use super::missions::Mission;
use super::model::{CampaignMap, LevelData};

/// The tag of hunting grounds missions.
pub const HUNTING_GROUNDS: &str = "huntinggrounds";
/// The mission type of beacon missions.
const BEACON: &str = "Beacon";

/// What the extras of a round depend on.
pub struct Extras<'a> {
    /// Map and mission content.
    pub content: &'a MapContent,
    /// The level the round takes place in.
    pub level: &'a LevelData,
    /// The factions' standing.
    pub factions: FactionInput<'a>,
    /// Abyssal can play the mission. A round gets no side objective nobody
    /// could finish; the picks are the original's either way.
    pub playable: &'a dyn Fn(&MissionPrefab) -> bool,
}

/// Where a mission of the round comes from while the list is built.
enum Entry {
    /// The n-th available mission of a location.
    Listed(usize, usize),
    /// Created for this round.
    Extra(Box<Mission>),
}

impl Entry {
    fn mission<'a>(&'a self, map: &'a CampaignMap) -> Option<&'a Mission> {
        match self {
            Self::Listed(l, i) => map.locations.get(*l)?.missions.available().nth(*i),
            Self::Extra(m) => Some(m),
        }
    }
}

/// The round list as it stands (§5.2 "The round list"): the selected
/// missions of the current location that take place in the level.
fn selected(map: &CampaignMap, outpost_level: bool) -> Vec<Entry> {
    let Some(here) = map.current_location else {
        return Vec::new();
    };
    let destination = map.selected_location;
    let Some(l) = map.locations.get(here) else {
        return Vec::new();
    };
    l.missions
        .available()
        .enumerate()
        .filter(|(_, m)| {
            m.selected
                && if outpost_level {
                    m.in_location()
                } else {
                    destination.is_some_and(|d| m.locations.contains(&d))
                }
        })
        .map(|(i, _)| Entry::Listed(here, i))
        .collect()
}

fn generator(seed: &str) -> Option<MtRandom> {
    MtRandom::new(string_to_int(seed))
        .map_err(|e| tracing::error!("round missions: {e}"))
        .ok()
}

/// A weighted pick over prefabs in numeric id order.
fn pick<'a>(
    list: &[&'a Arc<MissionPrefab>],
    seed: &str,
    weight: impl Fn(&MissionPrefab) -> f32,
) -> Option<&'a Arc<MissionPrefab>> {
    let weights: Vec<f32> = list.iter().map(|p| weight(p)).collect();
    let i = weighted_index(&mut generator(seed)?, &weights)?;
    list.get(i).copied()
}

fn sorted(
    content: &MapContent,
    wanted: impl Fn(&MissionPrefab) -> bool,
) -> Vec<&Arc<MissionPrefab>> {
    let mut v: Vec<_> = content
        .missions
        .prefabs
        .iter()
        .filter(|p| wanted(p) && p.class.is_some())
        .collect();
    v.sort_by_key(|p| p.numeric_id);
    v
}

/// The beacon side objective of a level (§5.2 B3).
fn beacon<'a>(x: &Extras<'a>) -> Option<&'a Arc<MissionPrefab>> {
    let mut list = sorted(x.content, |p| {
        p.side_objective && p.mission_type.eq_ignore_ascii_case(BEACON)
    });
    if list.iter().any(|p| p.allows_difficulty(x.level.difficulty)) {
        list.retain(|p| p.allows_difficulty(x.level.difficulty));
    } else if !list.is_empty() {
        tracing::warn!(
            "no beacon mission for the level difficulty {}; ignoring it",
            x.level.difficulty
        );
    }
    pick(&list, &x.level.seed, |p| p.commonness as f32)
}

/// The hunting grounds side objective of a level (§5.2 B4).
fn hunting_grounds<'a>(x: &Extras<'a>) -> Option<&'a Arc<MissionPrefab>> {
    let list = sorted(x.content, |p| {
        p.side_objective && p.has_tag(HUNTING_GROUNDS)
    });
    if list.is_empty() {
        tracing::warn!("no mission with the tag \"{HUNTING_GROUNDS}\" for the level");
        return None;
    }
    let (d, threshold) = (
        x.level.difficulty,
        x.content.params.hunting_grounds_difficulty_threshold,
    );
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    pick(&list, &x.level.seed, |p| {
        let w = p.commonness.max(1) as f32;
        if p.has_tag("easy") {
            w * lerp(0.2, 2.0, inverse_lerp(80.0, threshold, d))
        } else if p.has_tag("hard") {
            w * lerp(0.5, 1.5, inverse_lerp(threshold + 10.0, 80.0, d))
        } else {
            w
        }
    })
}

/// Selects the missions the coming level always has, creates the round's
/// extras and returns the round's missions in session order (§5.2). The
/// missions that belong to a location's list are marked with their place in
/// the result ([`Mission::round_slot`]).
pub fn build(
    map: &mut CampaignMap,
    outpost_level: bool,
    extras: Option<&Extras<'_>>,
) -> Vec<Mission> {
    for l in &mut map.locations {
        for m in l.missions.available_mut() {
            m.in_round = false;
            m.round_slot = None;
        }
    }
    let Some(here) = map.current_location.filter(|c| *c < map.locations.len()) else {
        return Vec::new();
    };
    // A and B1.
    for m in map.locations[here].missions.available_mut() {
        if m.in_location() {
            m.selected = outpost_level;
        }
    }
    let connection = map
        .selected_connection
        .and_then(|c| map.connections.get(c))
        .map(|c| c.locations);
    let mut list: Vec<Entry> = Vec::new();
    // B2.
    if !outpost_level && let Some(d) = map.selected_location.filter(|d| *d != here) {
        list.extend(map.locations.get(d).into_iter().flat_map(|l| {
            l.missions
                .available()
                .enumerate()
                .filter(|(_, m)| m.prefab.selected_automatically() && m.locations.contains(&here))
                .map(move |(i, _)| Entry::Listed(d, i))
        }));
    }
    if let Some(x) = extras {
        let any = |map: &CampaignMap, list: &[Entry], test: &dyn Fn(&MissionPrefab) -> bool| {
            selected(map, outpost_level)
                .iter()
                .chain(list)
                .filter_map(|e| e.mission(map))
                .any(|m| test(&m.prefab))
        };
        let create = |p: &Arc<MissionPrefab>, ends| Entry::Extra(Box::new(Mission::new(p, ends)));
        if !outpost_level && let Some(ends) = connection {
            // B3.
            if x.level.has_beacon_station
                && !x.level.is_beacon_active
                && !any(map, &list, &|p| p.mission_type.eq_ignore_ascii_case(BEACON))
                && let Some(p) = beacon(x)
            {
                list.push(create(p, ends));
            }
            // B4.
            if x.level.has_hunting_grounds
                && let Some(p) = hunting_grounds(x)
                && !any(map, &list, &|p| p.has_tag(HUNTING_GROUNDS))
            {
                list.push(create(p, ends));
            }
            // B5.
            if let Some(c) = map.selected_connection {
                list.extend(
                    automatic::for_connection(map, x.content, c, &x.factions)
                        .into_iter()
                        .map(|m| Entry::Extra(Box::new(m))),
                );
            }
        }
        // C.
        let end_biome = x
            .content
            .level
            .biome(&x.level.biome)
            .is_some_and(|b| b.is_end_biome);
        if end_biome {
            let (what, place) = if x.level.level_type == LevelType::LocationConnection {
                ("locationconnection", map.selected_location)
            } else {
                ("location", Some(here))
            };
            let index = place.and_then(|p| map.end_locations.iter().position(|e| *e == p));
            if let Some(i) = index {
                let tag = format!("endlevel_{what}_{i}");
                let candidates = sorted(x.content, |p| p.has_tag(&tag));
                let ends = if outpost_level {
                    Some([here, here])
                } else {
                    connection
                };
                if let Some(p) = pick(&candidates, &x.level.seed, |p| p.commonness as f32)
                    && !any(map, &list, &|o| o.same_type(p))
                    && let Some(ends) = ends
                {
                    list.push(create(p, ends));
                }
            }
        }
    }
    if let Some(x) = extras {
        list.retain(|e| match e {
            Entry::Extra(m) => (x.playable)(&m.prefab),
            Entry::Listed(..) => true,
        });
    }
    // D.
    for m in map.locations[here].missions.available_mut() {
        if m.prefab.selected_automatically() {
            m.selected = true;
        }
    }
    let mut all = selected(map, outpost_level);
    all.append(&mut list);
    let mut out: Vec<Mission> = Vec::new();
    for e in all {
        let slot = out.len();
        match e {
            Entry::Extra(mut m) => {
                m.in_round = true;
                m.round_slot = Some(slot);
                out.push(*m);
            }
            Entry::Listed(l, i) => {
                let Some(m) = map.locations[l].missions.available_mut().get_mut(i) else {
                    continue;
                };
                if m.in_round {
                    continue;
                }
                m.in_round = true;
                m.round_slot = Some(slot);
                out.push(m.clone());
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "round_list_tests.rs"]
mod tests;
