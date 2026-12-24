// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ends of the shortcuts across the map: given out when it is made, seen
//! and used once the story has opened them.
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md` §3.

use abyssal_core::random::{MtRandom, value};

use super::expedition::usable;
use super::outpost::settle;
use crate::map::{CampaignMap, MapContent};
use crate::session::GameSession;

// Matches original behaviour: how they are spread.
const LEAST_DISTANCE: f32 = 200.0;
const CHANCE: f32 = 0.66;
const LEAST_PER_BIOME: usize = 2;
const TRIES: usize = 100;

/// An end of the shortcuts that can be used now.
fn open(session: &GameSession, content: &MapContent, i: usize) -> bool {
    let story = session
        .home_harbor
        .as_ref()
        .is_some_and(|p| p.shortcuts_open);
    story && i < session.map.locations.len() && usable(&session.map, content, i)
}

/// The map shows that there is one: the place is known, or at most two
/// connections away.
pub fn marked(session: &GameSession, content: &MapContent, i: usize) -> bool {
    let map = &session.map;
    if !open(session, content, i) {
        return false;
    }
    let beside = |i: usize| -> Vec<usize> {
        let ways = map.locations[i].connections.iter();
        let ways = ways.filter_map(|&c| map.connections.get(c));
        ways.map(|c| c.other(i)).collect()
    };
    let near = |here: usize| {
        let first = beside(i);
        first.contains(&here) || first.iter().any(|&n| beside(n).contains(&here))
    };
    map.discovered.contains(&i) || map.current_location.is_some_and(near)
}

/// Where a shortcut leads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Way {
    /// The location.
    pub to: usize,
    /// Its outpost is the player's.
    pub owned: bool,
    /// How far away it is on the map.
    pub distance: f32,
}

/// The places the crew has been to that a shortcut leads to from where it
/// is: the player's own first, then the nearest. `None`: there is none
/// here.
pub fn ways(session: &GameSession, content: &MapContent) -> Option<Vec<Way>> {
    let map = &session.map;
    let here = map
        .current_location
        .filter(|h| open(session, content, *h))?;
    let from = map.locations[here].position;
    let mut out: Vec<Way> = (0..map.locations.len())
        .filter(|i| *i != here && map.visited.contains(i) && open(session, content, *i))
        .map(|to| {
            let l = &map.locations[to];
            Way {
                to,
                owned: l.outpost.as_ref().is_some_and(|o| o.player_owned),
                distance: (l.position[0] - from[0]).hypot(l.position[1] - from[1]),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        let near = a.distance.total_cmp(&b.distance);
        b.owned.cmp(&a.owned).then(near)
    });
    Some(out)
}

/// Gives shortcuts to the locations of a new map.
pub(crate) fn generate(map: &mut CampaignMap, content: &MapContent, synced: &mut MtRandom) {
    if content.home_harbor.resources.is_empty() {
        return;
    }
    settle(map, content);
    let near_start: Vec<usize> = map.start_location.map_or_else(Vec::new, |s| {
        let ways = map.locations[s].connections.iter();
        let ends = ways.filter_map(|&c| map.connections.get(c));
        ends.map(|c| c.other(s)).chain([s]).collect()
    });
    let biome = |i: usize| map.locations[i].biome.as_deref().unwrap_or("");
    // Empty places count: an outpost can come there.
    let open: Vec<usize> = (0..map.locations.len())
        .filter(|&i| {
            let l = &map.locations[i];
            let fixed = content
                .location_type(&l.location_type)
                .is_some_and(|t| t.disallow_location_type_changes);
            let last = content
                .level
                .biome(biome(i))
                .is_some_and(|b| b.is_end_biome);
            !l.is_gate_between_biomes
                && !l.forbid_type_changes
                && !fixed
                && !last
                && !near_start.contains(&i)
                && !map.end_locations.contains(&i)
        })
        .collect();
    let mut biomes: Vec<&str> = open.iter().map(|&i| biome(i)).collect();
    biomes.sort_unstable();
    biomes.dedup();
    let mut chosen: Vec<usize> = Vec::new();
    let mut enough = false;
    for _ in 0..TRIES {
        chosen.clear();
        for &i in &open {
            let at = map.locations[i].position;
            let close = chosen.iter().filter(|&&c| biome(c) == biome(i)).any(|&c| {
                let p = map.locations[c].position;
                (p[0] - at[0]).hypot(p[1] - at[1]) < LEAST_DISTANCE
            });
            if !close && value(synced) <= CHANCE {
                chosen.push(i);
            }
        }
        let count = |b: &str| chosen.iter().filter(|&&c| biome(c) == b).count();
        enough = biomes.iter().all(|b| count(b) >= LEAST_PER_BIOME);
        if enough {
            break;
        }
    }
    if !enough {
        tracing::error!("a biome of the map has too few shortcuts");
    }
    for i in chosen {
        if let Some(o) = &mut map.locations[i].outpost {
            o.has_shortcut = true;
        }
    }
}
