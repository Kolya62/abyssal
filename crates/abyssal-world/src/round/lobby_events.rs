// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The event manager of a lobby round: only the server's runs. It has no campaign to read, so the
//! two dummy places are all it knows of the world outside the level.
//!
//! Rules: `docs/specs/net-missions.md` §6, `docs/specs/events.md` §4.

use std::sync::Arc;

use abyssal_sim::Simulation;
use abyssal_sim::sim::events::round_start::{LevelFacts, LocationFacts, RoundEventInput};
use abyssal_sim::sim::events::{EventSpawnContent, TextLookup};

use super::mission_mode::Plan;
use super::{BuiltRound, RoundContent, layers};
use crate::level::data::LevelData;

/// Gives a simulation what events are made of: the prefabs, the texts, what they spawn. A client
/// needs it too, to show what the server tells of its events.
pub fn give_content(content: &RoundContent, sim: &mut Simulation) {
    let Some(events) = &content.events else {
        return;
    };
    let texts = Arc::clone(&content.texts);
    let lookup: TextLookup = Arc::new(move |tag: &str| texts.lookup(tag));
    sim.set_event_content(
        Arc::clone(events),
        Some(lookup),
        EventSpawnContent {
            characters: Some(Arc::clone(&content.characters)),
            outposts: Some(Arc::clone(&content.outposts)),
        },
    );
}

/// Chooses the events of the round.
pub(super) fn start(content: &RoundContent, round: &mut BuiltRound, plan: &Plan, data: &LevelData) {
    if content.events.is_none() {
        return;
    }
    let level = &round.level;
    for o in &level.generated_outposts {
        round.sim.set_outpost_module_tags(&o.module_tags);
    }
    let params = |sub: Option<usize>| {
        let made = { level.generated_outposts.iter() }.find(|o| Some(o.submarine) == sub);
        made.map(|o| o.params.clone())
    };
    let start = params(level.start_outpost);
    let mut keys = vec![data.params.identifier.clone()];
    keys.extend(start.clone());
    keys.extend(params(level.end_outpost));
    let trigger_events = start
        .as_deref()
        .filter(|_| plan.outpost)
        .and_then(|p| content.outposts.params_by_id(p))
        .map(|p| p.trigger_events.clone())
        .unwrap_or_default();
    let place = &plan.ends[0];
    let ty = content.map.location_type(&place.location_type);
    let spawn_point_tags = round
        .sim
        .waypoints()
        .iter()
        .flat_map(|w| w.tags.iter().map(|t| t.to_lowercase()))
        .collect();
    let input = RoundEventInput {
        campaign: false,
        level: Some(LevelFacts {
            seed: data.seed.clone(),
            difficulty: data.difficulty,
            outpost: plan.outpost,
            biome: data.biome.identifier.clone(),
            commonness_keys: keys,
            event_history: Vec::new(),
            non_repeatable: Vec::new(),
            finished: Vec::new(),
            exhausted: Vec::new(),
            hunting_grounds: data.has_hunting_grounds,
            layers: layers(&round.records),
            spawn_point_tags,
        }),
        location: Some(LocationFacts {
            faction: place.faction.clone(),
            secondary_faction: place.secondary_faction.clone(),
            population: -1,
            location_type: place.location_type.clone(),
            ignore_generic_events: ty.is_some_and(|t| t.ignore_generic_events),
            event_location_type: ty.and_then(|t| t.event_location_type.clone()),
            has_outpost: ty.is_some_and(|t| t.has_outpost),
            valid_for_any_outpost: ty.is_some_and(|t| t.valid_for_any_outpost),
            discovery_index: -1,
            visit_index: -1,
        }),
        outpost_trigger_events: trigger_events,
        ..RoundEventInput::default()
    };
    round.sim.start_round_events(input);
}
