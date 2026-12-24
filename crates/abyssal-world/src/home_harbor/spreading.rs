// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Descendants settle along the shortcuts once an event lets them.
//!
//! Rules: `docs/specs/home-harbor/07-events.md` §4.

use abyssal_content::home_harbor::events::Spreading;
use abyssal_core::collections::HashSet;
use abyssal_core::random::{MtRandom, shuffle, string_to_int};

use crate::map::type_change::{TypeChangeInput, TypeChangeNotice, change_location};
use crate::map::{CampaignMap, MapContent};

const FACTION: &str = "descendants";
const OUTPOST: &str = "DescendantOutpost";
/// The text of the news.
const NEWS: &str = "map.locationchange.descendantsestablished";
/// Matches original behaviour: keeps the numbers from following those of
/// the map's generation.
const SALT: i32 = 0x4321;

/// How far they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlers {
    /// They spread.
    pub on: bool,
    /// World steps between two attempts.
    pub every: i32,
    /// How far from a shortcut.
    pub distance: i32,
    /// Outposts still to come, by zone; `None`: nobody has counted.
    pub left: Option<Vec<i32>>,
    /// World steps since the event; the save does not keep it.
    steps: i32,
}

impl Default for Settlers {
    fn default() -> Self {
        let usual = Spreading::default();
        Self {
            on: false,
            every: usual.every,
            distance: usual.distance,
            left: None,
            steps: 0,
        }
    }
}

fn is_theirs(map: &CampaignMap, content: &MapContent, i: usize) -> bool {
    let l = &map.locations[i];
    let ty = content.location_type(&l.location_type);
    ty.is_some_and(|t| t.has_outpost)
        && l.faction
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case(FACTION))
}

/// The zone of a location, from 0.
fn zone(map: &CampaignMap, content: &MapContent, i: usize) -> usize {
    let z = content.params.zone(map.locations[i].position[0]);
    usize::try_from(z - 1).unwrap_or(usize::MAX)
}

impl Settlers {
    /// The event: how many outposts they want is drawn from the map's seed.
    pub fn begin(&mut self, map: &CampaignMap, content: &MapContent, s: &Spreading) {
        self.on = s.on;
        self.every = s.every;
        self.distance = s.distance;
        self.steps = 0;
        let zones = usize::try_from(content.params.difficulty_zones).unwrap_or(0);
        let mut there = vec![0; zones];
        for i in 0..map.locations.len() {
            if is_theirs(map, content, i)
                && let Some(n) = there.get_mut(zone(map, content, i))
            {
                *n += 1;
            }
        }
        let seed = string_to_int(&map.seed).wrapping_add(SALT);
        let mut rng = MtRandom::new(seed).unwrap_or_else(|_| MtRandom::from_u32(0));
        let of = |k: usize, z: usize| s.wanted[k].get(z).copied().unwrap_or(0);
        let left = there.iter().enumerate().map(|(z, there)| {
            let least = of(0, z);
            let most = of(1, z).max(least);
            (rng.next_range(least, most + 1) - there).max(0)
        });
        self.left = Some(left.collect());
    }

    /// One world step: from time to time they take a place, an empty one if
    /// there is any.
    pub fn world_step(
        &mut self,
        map: &mut CampaignMap,
        input: &TypeChangeInput<'_>,
        rng: &mut MtRandom,
        news: &mut Vec<TypeChangeNotice>,
    ) {
        if !self.on {
            return;
        }
        let now = self.steps;
        self.steps += 1;
        if now % self.every.max(1) != 0 {
            return;
        }
        let Some(left) = &mut self.left else {
            tracing::warn!("the Descendants spread, but nobody knows how far");
            return;
        };
        if left.iter().all(|n| *n <= 0) {
            return;
        }
        for towns in [false, true] {
            if let Some(z) = settle(map, input, left, towns, self.distance, rng, news) {
                left[z] -= 1;
                return;
            }
        }
    }
}

/// Settles in one place; returns its zone. `towns`: where others live is no
/// matter.
fn settle(
    map: &mut CampaignMap,
    input: &TypeChangeInput<'_>,
    left: &[i32],
    towns: bool,
    distance: i32,
    rng: &mut MtRandom,
    news: &mut Vec<TypeChangeNotice>,
) -> Option<usize> {
    let content = input.content;
    let fits = |map: &CampaignMap, i: usize, z: usize| {
        let l = &map.locations[i];
        let lived_in = content
            .location_type(&l.location_type)
            .is_some_and(|t| t.has_outpost);
        let last = l.biome.as_deref().and_then(|b| content.biome(b));
        zone(map, content, i) == z
            && !last.is_some_and(|b| b.is_end_biome)
            && !l.is_gate_between_biomes
            && map.current_location != Some(i)
            && map.selected_location != Some(i)
            && !l.type_changes_blocked(content)
            && !is_theirs(map, content, i)
            && (towns || !lived_in)
            && !l.outpost.as_ref().is_some_and(|o| o.player_owned)
    };
    let shortcut = |i: &usize| {
        let o = map.locations[*i].outpost.as_ref();
        o.is_some_and(|o| o.has_shortcut)
    };
    let mut ring: Vec<usize> = (0..map.locations.len()).filter(shortcut).collect();
    let mut seen: HashSet<usize> = ring.iter().copied().collect();
    for d in 0..=distance {
        shuffle(rng, &mut ring);
        // The zones in order: places are rare in the first ones.
        for z in (0..left.len()).filter(|z| left[*z] > 0) {
            for &i in &ring {
                if fits(map, i, z) && change_location(map, input, i, OUTPOST, NEWS, rng, news) {
                    let l = &mut map.locations[i];
                    l.original_faction = Some(FACTION.to_owned());
                    // Who was here before was in another place.
                    l.times_visited = 0;
                    return Some(z);
                }
            }
        }
        if d < distance {
            let mut next = Vec::new();
            for &i in &ring {
                for c in &map.locations[i].connections {
                    let other = map.connections.get(*c).map(|c| c.other(i));
                    next.extend(other.filter(|o| seen.insert(*o)));
                }
            }
            ring = next;
        }
    }
    None
}
