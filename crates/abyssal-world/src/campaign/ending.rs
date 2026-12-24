// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The end of the campaign: the crew is healed, the map, the factions and
//! the story start over, the save is written, and the next round is the
//! first one of a new run.
//!
//! Rules: `docs/specs/round-flow.md` §15; `docs/specs/campaign-map.md`
//! §10.6.

use abyssal_core::random::MtRandom;
use abyssal_formats::save::session::{Campaign, MetaValue, Metadata};

use super::round_end::{self, RoundEnd};
use super::summary::RoundSummary;
use super::transition;
use crate::map::generate::{rebuild_connection_level, rebuild_location_level};
use crate::map::missions::{TagOptions, unlock_by_identifier, unlock_by_tag};
use crate::map::model::InitialMission;
use crate::map::rules::{self, ChangeTypeOptions};
use crate::map::{CampaignMap, MapContent, MapTexts, StoreTexts};
use crate::round::{BuiltRound, RoundContent};
use crate::session::unix_now;
use crate::store::CrewStats;

/// Story data with these beginnings survives the end.
const KEPT_METADATA: [&str; 3] = ["campaign.", "upgrade.", "tiermodifier"];
/// How often the campaign was finished.
const ENDINGS: &str = "campaign.endings";

/// Starts the map over (`campaign-map.md` §10.6 steps 2–4).
pub fn reset_map(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    synced: &mut MtRandom,
    unsynced: &mut MtRandom,
) {
    let hardest = |biome: Option<&str>| {
        biome
            .and_then(|b| content.biome(b))
            .map(|b| b.adjusted_max_difficulty())
    };
    // The connections first: their seeds come from the levels the locations
    // have before the reset.
    for c in 0..map.connections.len() {
        let conn = &mut map.connections[c];
        conn.passed = false;
        if let Some(d) = hardest(conn.biome.as_deref()) {
            conn.difficulty = d;
        }
        let forced = conn
            .level
            .as_ref()
            .and_then(|l| l.forced_outpost_params.clone());
        if let Err(e) = rebuild_connection_level(map, content, synced, c) {
            tracing::error!("the end of the campaign: connection {c}: {e}");
        }
        if let Some(l) = &mut map.connections[c].level {
            l.forced_outpost_params = forced;
            l.has_hunting_grounds = l.originally_had_hunting_grounds;
            l.is_beacon_active = false;
        }
    }
    for i in 0..map.locations.len() {
        reset_location(map, content, texts, synced, unsynced, i, &hardest);
    }
    map.discovered.clear();
    map.visited.clear();
    map.visited_remotely.clear();
    map.furthest_discovered = map.start_location;
    transition::set_location(map, map.start_location);
    transition::clear_selection(map);
    if let (Some(r), Some(p)) = (map.radiation.as_mut(), content.params.radiation.as_ref()) {
        r.amount = p.starting_radiation;
    }
    for l in &mut map.locations {
        l.turns_in_radiation = 0;
    }
}

fn reset_location(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    synced: &mut MtRandom,
    unsynced: &mut MtRandom,
    i: usize,
    hardest: &dyn Fn(Option<&str>) -> Option<f32>,
) {
    let l = &map.locations[i];
    let old = l.level.as_ref();
    let forced = old.and_then(|l| l.forced_outpost_params.clone());
    let difficulty = hardest(l.biome.as_deref())
        .or(old.map(|l| l.difficulty))
        .unwrap_or_default();
    if let Err(e) = rebuild_location_level(map, content, synced, i, difficulty) {
        tracing::error!("the end of the campaign: location {i}: {e}");
    }
    let radiated = map.locations[i].is_critically_radiated(map.radiation.as_ref());
    let l = &mut map.locations[i];
    if let Some(level) = &mut l.level {
        level.forced_outpost_params = forced;
        level.event_history.clear();
    }
    if !l.is_type(&l.original_type) && !l.type_changes_blocked(content) {
        match content.location_type_index(&l.original_type) {
            Some(ty) => rules::change_type(
                content,
                texts,
                l,
                ty,
                // Both would be dropped again below.
                ChangeTypeOptions {
                    create_stores: false,
                    unlock_missions: false,
                    critically_radiated: radiated,
                },
                unsynced,
            ),
            None => tracing::error!("unknown location type \"{}\"", l.original_type),
        }
        l.pending_type_change = None;
    }
    l.last_type_change_message = None;
    rules::clear_stores(l);
    l.missions.clear();
    l.initial_missions.clear();
    let picks = content
        .location_type(&l.location_type)
        .map(|ty| rules::initial_missions(ty, synced))
        .unwrap_or_default();
    for pick in picks {
        match pick {
            InitialMission::Identifier(id) => {
                unlock_by_identifier(map, content, i, &id, None, unsynced);
            }
            InitialMission::Tag(tag) => {
                unlock_by_tag(map, content, i, &tag, TagOptions::default(), unsynced);
            }
        }
    }
}

/// The story starts over: metadata (the reputations are part of it) and the
/// event log (`campaign-map.md` §10.6 step 4).
pub fn reset_story(campaign: &mut Campaign) {
    campaign.metadata.entries.retain(|e| {
        let key = e.key.to_ascii_lowercase();
        KEPT_METADATA.iter().any(|k| key.starts_with(k))
    });
    campaign.event_log.events.clear();
}

/// How often the campaign was finished.
pub fn endings(metadata: &Metadata) -> i32 {
    match metadata.get(ENDINGS) {
        Some(MetaValue::Int(n)) => *n,
        _ => 0,
    }
}

/// Ends the campaign after the round itself ended (`round-flow.md` §15, §8
/// steps 8–9). The world steps and the count of endings come after the save,
/// as in the original.
pub(super) fn end_campaign(
    content: &RoundContent,
    round: &mut BuiltRound,
    summary: RoundSummary,
    steps: i32,
) -> RoundEnd {
    round.sim.heal_player_team();
    let crew = CrewStats::of(&round.sim);
    let mut save = None;
    if let Some(session) = round.session.as_mut() {
        let texts = StoreTexts {
            english: &content.texts.english,
            current: &content.texts.current,
        };
        let (mut synced, mut unsynced) = (session.synced.clone(), session.unsynced.clone());
        let from = session.map.current_location;
        crate::home_harbor::ownership::reset(&mut session.map, &content.map, &texts, &mut unsynced);
        crate::home_harbor::events::start_over(session);
        reset_map(
            &mut session.map,
            &content.map,
            &texts,
            &mut synced,
            &mut unsynced,
        );
        let stores = round_end::stores_for(content, &crew);
        crate::store::campaign::ensure_current(&mut session.map, &stores, &mut unsynced);
        (session.synced, session.unsynced) = (synced, unsynced);
        // The news may be about what is undone now.
        session.map_memory.news.clear();
        session.map_memory.mission_icons.clear();
        session.map_memory.moved(from, session.map.current_location);
        if let Some(c) = session.archive.session.campaign.as_mut() {
            reset_story(c);
            if let Some(progress) = &mut session.home_harbor {
                progress.reset_story(&content.map.home_harbor, c);
            }
        }
        session.next_round = None;
    }
    round_end::capture_round(content, round);
    if let Some(session) = round.session.as_mut() {
        session.prepare_for_save(content, unix_now());
        save = Some(session.save_request(false));
        session.saved(false);
        if let Some(c) = session.campaign_mut() {
            let n = endings(&c.metadata) + 1;
            c.metadata.set(ENDINGS, MetaValue::Int(n));
            c.settings.settings.tutorial_enabled = false;
            tracing::info!("the campaign was finished {n} time(s); a new run begins");
        }
        session.first_round = true;
    }
    let start = round.campaign.level.start;
    round_end::progress_world(content, &mut round.view(), start, steps);
    RoundEnd {
        summary,
        save,
        next: true,
        ending: true,
    }
}

#[cfg(test)]
#[path = "ending_tests.rs"]
mod tests;
