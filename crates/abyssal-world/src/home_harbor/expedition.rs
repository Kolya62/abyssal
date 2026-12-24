// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions to places where the player has not been, over several levels
//! and through the shortcuts.
//!
//! Rules: `docs/specs/home-harbor/07-events.md` §5.

use std::collections::BTreeSet;
use std::sync::Arc;

use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::MtRandom;

use crate::map::missions::{TagOptions, unlock_by_identifier, unlock_by_tag};
use crate::map::{CampaignMap, MapContent};

/// What is asked for.
pub(super) struct Wanted<'a> {
    /// The mission, or a tag it has.
    pub mission: &'a str,
    /// The tag.
    pub tag: &'a str,
    /// How far it may be.
    pub distance: [i32; 2],
    /// Other ends of the shortcuts may be its start.
    pub shortcuts: bool,
}

/// An end of the shortcuts that can be used: there is an outpost.
pub(super) fn usable(map: &CampaignMap, content: &MapContent, i: usize) -> bool {
    let l = &map.locations[i];
    let ty = content.location_type(&l.location_type);
    ty.is_some_and(|t| t.has_outpost) && l.outpost.as_ref().is_some_and(|o| o.has_shortcut)
}

/// The shortest ways from `from` to everything within `most` connections
/// that are open and do not lead to the end of the map.
fn ways(map: &CampaignMap, content: &MapContent, from: usize, most: i32) -> Vec<Vec<usize>> {
    let last = |i: usize| {
        let biome = map.locations[i].biome.as_deref();
        let end = biome.and_then(|b| content.biome(b));
        end.is_some_and(|b| b.is_end_biome) || map.end_locations.contains(&i)
    };
    let mut out: Vec<Vec<usize>> = vec![vec![from]];
    let mut next = 0;
    while let Some(way) = out.get(next).cloned() {
        next += 1;
        if way.len() as i32 > most {
            continue;
        }
        let here = way[way.len() - 1];
        for c in &map.locations[here].connections {
            let Some(c) = map.connections.get(*c) else {
                continue;
            };
            let there = c.other(here);
            if c.locked || c.locations.iter().any(|l| last(*l)) {
                continue;
            }
            if out.iter().all(|w| w.last() != Some(&there)) {
                let mut longer = way.clone();
                longer.push(there);
                out.push(longer);
            }
        }
    }
    out.remove(0);
    out
}

/// Offers a mission to the best place that has none of the kind yet: one
/// nobody has discovered, the furthest on the map. Returns it.
pub(super) fn send(
    map: &mut CampaignMap,
    content: &MapContent,
    open: bool,
    w: &Wanted<'_>,
    rng: &mut MtRandom,
) -> Option<Arc<MissionPrefab>> {
    let here = map.current_location?;
    let mut starts = vec![here];
    if w.shortcuts && open && usable(map, content, here) {
        let other = |i: &usize| *i != here && map.visited.contains(i) && usable(map, content, *i);
        starts.extend((0..map.locations.len()).filter(other));
    }
    let of_kind = |p: &MissionPrefab| {
        if w.mission.is_empty() {
            p.has_tag(w.tag)
        } else {
            p.identifier.eq_ignore_ascii_case(w.mission)
        }
    };
    let taken: BTreeSet<usize> = { map.locations.iter() }
        .flat_map(|l| l.missions.available())
        .filter(|m| of_kind(&m.prefab))
        .map(crate::map::missions::Mission::destination)
        .collect();
    let [least, most] = w.distance;
    // The shortest way to each place; the current location wins a tie.
    let mut best: Vec<Vec<usize>> = Vec::new();
    for &s in &starts {
        for way in ways(map, content, s, most) {
            let to = way[way.len() - 1];
            match best.iter_mut().find(|b| b.last() == Some(&to)) {
                Some(b) if way.len() < b.len() => *b = way,
                Some(_) => {}
                None => best.push(way),
            }
        }
    }
    let x = |i: usize| map.locations[i].position[0];
    best.retain(|way| {
        let to = way[way.len() - 1];
        !map.visited.contains(&to)
            && !taken.contains(&to)
            && starts.iter().any(|s| x(to) > x(*s))
            && way.len() as i32 > least
    });
    best.sort_by(|a, b| {
        let [a, b] = [a, b].map(|w| w[w.len() - 1]);
        let known = |i: &usize| map.discovered.contains(i);
        known(&a).cmp(&known(&b)).then(x(b).total_cmp(&x(a)))
    });
    for way in best {
        let (from, next) = (way[0], way[1]);
        let over = map.locations[from].connections.iter().copied();
        let over = { over }.find(|c| {
            map.connections
                .get(*c)
                .is_some_and(|c| c.other(from) == next)
        });
        let mission = if w.mission.is_empty() {
            let options = TagOptions {
                forced: over,
                ..TagOptions::default()
            };
            unlock_by_tag(map, content, from, w.tag, options, rng)
        } else {
            unlock_by_identifier(map, content, from, w.mission, over, rng)
        };
        let Some(mission) = mission else { continue };
        mission.path = way;
        // It comes from here, wherever it starts.
        mission.origin = Some(here);
        let prefab = Arc::clone(&mission.prefab);
        map.discover(next);
        return Some(prefab);
    }
    None
}
