// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the events of a round leave in the level's data and in the
//! campaign: the event history, finished events, used-up sets, events that
//! never come back, and the events queued for the next round.
//!
//! Rules: `docs/specs/events.md` §4.7 step 1, §8, §13.2.

use abyssal_sim::sim::events::round_start::EventRecord;

use crate::map::{CampaignMap, LevelData, LevelType};
use crate::round::{RoundContent, RoundView};

// Matches original behaviour: the length of the history (§8.1).
const HISTORY: usize = 20;

fn contains(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(id))
}

fn add_missing(list: &mut Vec<String>, ids: &[String]) {
    for id in ids {
        if !contains(list, id) {
            list.push(id.clone());
        }
    }
}

/// §8.1 for one level.
fn store(level: &mut LevelData, r: &EventRecord, only_finished: bool) {
    if level.level_type == LevelType::Outpost {
        // A finished event is in the history as soon as it finishes (§5.7).
        add_missing(&mut level.event_history, &r.finished);
        add_missing(&mut level.exhausted_event_sets, &r.exhausted);
        for set in &r.finished_sets {
            match level
                .finished_events
                .iter_mut()
                .find(|(s, _)| s.eq_ignore_ascii_case(set))
            {
                Some((_, n)) => *n += 1,
                None => level.finished_events.push((set.clone(), 1)),
            }
        }
        if !only_finished {
            add_missing(&mut level.event_history, &r.selected);
            let excess = level.event_history.len().saturating_sub(HISTORY);
            level.event_history.drain(..excess);
        }
    }
    if !only_finished {
        add_missing(&mut level.non_repeatable_events, &r.non_repeatable);
    }
}

/// Registers the round's events (§8.1). `only_finished`: saving and
/// quitting, which does not use the unfinished ones up.
pub fn register(round: &mut RoundView<'_>, only_finished: bool) {
    let record = round.sim.event_record();
    let next = round.sim.next_round_events();
    let Some(seed) = round.campaign.level.data.as_ref().map(|d| d.seed.clone()) else {
        return;
    };
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    if let Some(c) = session.campaign_mut() {
        c.event_manager.queued = next;
    }
    let map = &mut session.map;
    let levels = map
        .locations
        .iter_mut()
        .filter_map(|l| l.level.as_mut())
        .chain(map.connections.iter_mut().filter_map(|c| c.level.as_mut()));
    for l in levels.filter(|l| l.seed == seed) {
        store(l, &record, only_finished);
    }
}

/// The event that unlocks the way on from a location (§4.7 step 1). A gate
/// without such an event opens by itself.
pub fn unlock_event(
    map: &mut CampaignMap,
    content: &RoundContent,
    start: Option<usize>,
    biome: &str,
) -> Option<String> {
    let start = start?;
    let l = map.locations.get(start)?;
    let x = l.position[0];
    let closed = l.connections.iter().any(|&c| {
        map.connections.get(c).is_some_and(|c| {
            c.locked
                && map
                    .locations
                    .get(c.other(start))
                    .is_some_and(|o| o.position[0] > x)
        })
    });
    if !closed {
        return None;
    }
    let event = content.events.as_ref().and_then(|e| {
        abyssal_content::campaign_map::unlock_path_event(e, biome, l.faction.as_deref())
    });
    if let Some(e) = event {
        return Some(e.identifier.clone());
    }
    for c in l.connections.clone() {
        if let Some(c) = map.connections.get_mut(c) {
            c.locked = false;
        }
    }
    None
}
