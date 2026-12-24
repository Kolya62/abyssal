// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outposts that become the player's, and stop being it.
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md`.

use abyssal_core::random::MtRandom;

use super::outpost::{Outpost, settle};
use super::progress::owns_outpost;
use crate::map::rules::{ChangeTypeOptions, change_type};
use crate::map::{CampaignMap, Location, MapContent, MapTexts};

/// The location type of the player's outposts.
const PLAYERS: &str = "PlayerOutpost";
/// How a save tells that there was no faction.
const NO_FACTION: &str = "None";

impl Outpost {
    /// The outpost was taken by force, and is nobody else's since.
    pub fn was_conquered(&self, faction: Option<&str>) -> bool {
        !self.conquered_from.is_empty()
            && faction.is_none_or(|f| f.eq_ignore_ascii_case(&self.conquered_from))
    }

    /// Notes that it was taken by force, or that this does not count any
    /// more.
    pub fn set_conquered(&mut self, conquered: bool, faction: Option<&str>) {
        self.conquered_from = if conquered {
            faction.unwrap_or(NO_FACTION).to_owned()
        } else {
            String::new()
        };
    }
}

/// Whether the location may change hands.
pub(super) fn may_change(content: &MapContent, loc: &Location) -> bool {
    !loc.is_gate_between_biomes && !loc.type_changes_blocked(content)
}

/// Makes the outpost at `index` the player's, or gives it back; false when
/// nothing changed. Its resources start anew with its new type.
pub fn set_owned(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    index: usize,
    (owned, force): (bool, bool),
    unsynced: &mut MtRandom,
) -> bool {
    let radiation = map.radiation.clone();
    let Some(loc) = map.locations.get_mut(index) else {
        return false;
    };
    let allowed = force || may_change(content, loc);
    let Some(outpost) = loc.outpost.as_mut().filter(|o| o.player_owned != owned) else {
        return false;
    };
    if !allowed {
        tracing::error!("{} cannot change hands", loc.display_name);
        return false;
    }
    outpost.player_owned = owned;
    outpost.building = None;
    outpost.dwellers = Default::default();
    outpost.orders = Default::default();
    let new_type = if owned {
        outpost.set_conquered(false, None);
        outpost.original_type.clone_from(&loc.location_type);
        PLAYERS.to_owned()
    } else {
        outpost.original_type.clone()
    };
    let before = loc.faction.clone();
    let people = (loc.base_population, loc.initial_population);
    if owned {
        loc.faction = None;
    }
    let options = ChangeTypeOptions {
        create_stores: true,
        unlock_missions: true,
        critically_radiated: loc.is_critically_radiated(radiation.as_ref()),
    };
    match content.location_type_index(&new_type) {
        Some(ty) => change_type(content, texts, loc, ty, options, unsynced),
        None if new_type.is_empty() => {}
        None => tracing::error!("no location type \"{new_type}\""),
    }
    if owned {
        // The people stay.
        (loc.base_population, loc.initial_population) = people;
        loc.previous_faction = before;
    }
    crate::map::missions::settle(map, content, unsynced);
    settle(map, content);
    true
}

/// The outpost at `index` was made for a level: `loaded`, as the player had
/// built it. The player's outposts are attacked by what lives where the
/// player has got to, not by what lived there once.
pub(crate) fn seen(map: &mut CampaignMap, index: usize, loaded: bool) {
    let hardest = map
        .visited
        .iter()
        .filter(|i| !map.visited_remotely.contains(i))
        .filter_map(|&i| map.locations.get(i)?.level.as_ref())
        .fold(0.0, |d: f32, l| d.max(l.difficulty));
    let step = map.world_step_count;
    let Some(loc) = map.locations.get_mut(index) else {
        return;
    };
    let Some(outpost) = &mut loc.outpost else {
        return;
    };
    outpost.steps_away = step - outpost.last_visit;
    outpost.last_visit = step;
    if !loaded {
        return;
    }
    let mut difficulty = hardest;
    if let Some(l) = &mut loc.level {
        difficulty = difficulty.max(l.difficulty);
        l.difficulty = difficulty;
    }
    for c in &mut map.connections {
        if c.locations.contains(&index) {
            c.difficulty = c.difficulty.max(difficulty);
        }
    }
}

/// The campaign starts over: the player's outposts are what they were.
pub fn reset(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    unsynced: &mut MtRandom,
) {
    for i in 0..map.locations.len() {
        let loc = &mut map.locations[i];
        let Some(outpost) = loc.outpost.as_ref().filter(|o| o.player_owned) else {
            continue;
        };
        let shortcut = outpost.has_shortcut;
        if loc.original_type.eq_ignore_ascii_case(PLAYERS) {
            loc.original_type = "outpost".to_owned();
        }
        let faction = loc.original_faction.clone();
        loc.faction = faction
            .or_else(|| loc.previous_faction.clone())
            .or_else(|| {
                let largest = content.factions.iter().max_by(|a, b| {
                    let share = |f: &crate::map::content::FactionDef| f.primary_percentage;
                    share(a).total_cmp(&share(b))
                });
                largest.map(|f| f.identifier.clone())
            });
        set_owned(map, content, texts, i, (false, true), unsynced);
        // Nothing the player made of it is left.
        map.locations[i].outpost = None;
        settle(map, content);
        if let Some(o) = &mut map.locations[i].outpost {
            o.has_shortcut = shortcut;
        }
    }
    debug_assert!(!owns_outpost(map));
}
