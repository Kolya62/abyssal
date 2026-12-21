// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ending a campaign round: the summary, the campaign end of round (taken
//! items, store stock, killed NPCs), the map effects of the transition, the
//! world steps, the save capture and the next round's level.
//!
//! Rules: `docs/specs/round-flow.md` §7.6 "End the round now", §8, §9,
//! §9.1, §10, §12, §13.1, §14.1; `docs/specs/campaign-map.md` §10.3–§10.5;
//! `docs/specs/reputation.md` §4.4.

use std::collections::HashMap;

use abyssal_sim::EntityId;

use super::capture::{self, ItemIndex};
use super::reputation;
use super::round_state::RoundNotice;
use super::summary::{self, CrewRow, CrewStatus, Header, ReputationRow, RoundSummary};
use super::transition::{self, TransitionKind};
use super::world_step::{self, WorldStepInput};
use crate::flow::SaveRequest;
use crate::map::model::TakenItem;
use crate::map::{LevelData, StoreTexts};
use crate::round::{BuiltRound, RoundContent};
use crate::session::{GameSession, NextRound, unix_now};

/// What ending a round produced.
#[derive(Debug)]
pub struct RoundEnd {
    /// The summary to show.
    pub summary: RoundSummary,
    /// The round-end save (success only).
    pub save: Option<SaveRequest>,
    /// The next round can start (a next level exists, not game over).
    pub next: bool,
}

/// Prefab tags by identifier.
fn tags_lookup(content: &RoundContent) -> impl Fn(&str) -> Vec<String> + '_ {
    move |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
            .map(|p| p.tags.clone())
            .unwrap_or_default()
    }
}

fn job_name(content: &RoundContent) -> impl Fn(&str) -> String + '_ {
    move |id: &str| {
        content
            .texts
            .current
            .get_pinned(&format!("JobName.{id}"))
            .map_or_else(|| id.to_owned(), str::to_owned)
    }
}

/// The minimum store price of an item prefab (`reputation.md` §4.3).
pub(crate) fn min_price(content: &RoundContent, identifier: &str) -> Option<i32> {
    let p = content
        .prefabs
        .items
        .get(content.prefabs.item(identifier)?)?;
    let pools = p.prices.pools.iter().map(|x| x.price);
    let min_pool = pools.min();
    match (min_pool, &p.prices.default) {
        (Some(m), Some(d)) => Some(m.min(d.price)),
        (Some(m), None) => Some(m),
        (None, d) => d.as_ref().map(|d| d.price),
    }
}

/// Builds the summary (round-flow §12) before dead crew leave.
fn build_summary(
    content: &RoundContent,
    round: &BuiltRound,
    kind: TransitionKind,
    game_over: bool,
    world_steps: i32,
) -> RoundSummary {
    let session = round.session.as_ref();
    let controlled = round.sim.controlled();
    let mut crew: Vec<(i32, CrewRow)> = Vec::new();
    if let Some(c) = session.and_then(GameSession::campaign) {
        for (i, rec) in c.crew.characters.iter().enumerate() {
            if rec.is_on_reserve_bench {
                continue;
            }
            let live = round
                .campaign
                .crew_records
                .iter()
                .find(|(r, _)| *r == i)
                .map(|(_, id)| *id);
            let status = match live.and_then(|id| round.sim.character_brief(id)) {
                Some(b) if b.alive && !b.removed => {
                    summary::alive_status(b.unconscious, b.vitality_ratio)
                }
                Some(_) => CrewStatus::Unknown,
                None if live.is_none() => CrewStatus::NewHire,
                None => CrewStatus::Unknown,
            };
            crew.push((
                rec.crew_list_index,
                CrewRow {
                    name: rec.name.clone(),
                    job: rec.job.as_ref().map(|j| j.identifier.clone()),
                    status,
                    controlled: live.is_some() && live == controlled,
                },
            ));
        }
    }
    crew.sort_by_key(|(i, _)| *i);
    let mut reputation: Vec<ReputationRow> = content
        .map
        .factions
        .iter()
        .map(|f| ReputationRow {
            faction: f.identifier.clone(),
            start: reputation::start_value(&round.campaign.reputation_start, f),
            value: session
                .and_then(GameSession::campaign)
                .map_or(f.initial_reputation, |c| reputation::value(c, f)),
            range: (f.min_reputation, f.max_reputation),
            menu_order: f.menu_order,
        })
        .collect();
    reputation.sort_by(|a, b| {
        a.menu_order
            .cmp(&b.menu_order)
            .then_with(|| a.faction.cmp(&b.faction))
    });
    let main_at_end = round.campaign.available.at_end;
    let key = summary::header_key(kind, game_over, main_at_end);
    let location = if summary::header_uses_end(kind, main_at_end) {
        round.campaign.level.end
    } else {
        round.campaign.level.start
    };
    let location = location
        .and_then(|l| session.and_then(|s| s.map.locations.get(l)))
        .map_or_else(|| "[UNKNOWN]".to_owned(), |l| l.display_name.clone());
    RoundSummary {
        kind,
        game_over,
        header: Header {
            key,
            location,
            sub: round.info.sub_name.clone(),
        },
        crew: crew.into_iter().map(|(_, r)| r).collect(),
        reputation,
        world_steps,
        missions: Vec::new(),
    }
}

/// Round-flow §9.1 steps 1–4 and §10.5 (the parts Abyssal models): taken
/// items with the stealing loss, the store stock, the crates, killed NPCs
/// and pending store rebuilds.
fn campaign_end_of_round(content: &RoundContent, round: &mut BuiltRound, transition: bool) {
    let outpost_level = round
        .campaign
        .level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
    let items = ItemIndex::new(round.sim.item_saves());
    let briefs = round.sim.character_briefs();
    let outpost_subs: Vec<usize> = round
        .level
        .generated_outposts
        .iter()
        .map(|o| o.submarine)
        .collect();
    // Taken items (§9.1 step 1): outpost items not held by a living outpost
    // NPC that left the outpost.
    let mut taken: Vec<(EntityId, String, super::round_state::ItemOrigin)> = Vec::new();
    for (&id, origin) in &round.campaign.origins {
        let Some(it) = items.get(id) else { continue };
        if let Some(h) = items.holder(id)
            && briefs
                .iter()
                .any(|b| b.id == h && b.alive && b.team != abyssal_content::jobs::Team::Team1)
        {
            continue;
        }
        let root_in_outpost = match items.holder(id) {
            Some(h) => briefs
                .iter()
                .find(|b| b.id == h)
                .and_then(|b| b.sub)
                .is_some_and(|s| outpost_subs.contains(&s)),
            None => items
                .root_sub(id)
                .is_some_and(|s| outpost_subs.contains(&s)),
        };
        let item_in_outpost = outpost_subs.contains(&it.sub);
        if !root_in_outpost || !item_in_outpost {
            taken.push((id, it.identifier.clone(), *origin));
        }
    }
    taken.sort_by_key(|(id, _, _)| id.0);
    let Some(session) = round.session.as_mut() else {
        return;
    };
    let location_faction = session
        .map
        .current_location
        .and_then(|c| session.map.locations.get(c))
        .and_then(|l| l.faction.clone());
    // §9.1 step 2 / campaign-map §9.3, reputation §4.4.
    if let Some(cur) = session.map.current_location {
        for (id, identifier, origin) in &taken {
            let Some(loc) = session.map.locations.get_mut(cur) else {
                break;
            };
            let original_id = id.0;
            if loc.taken_items.iter().any(|t| {
                t.identifier.eq_ignore_ascii_case(identifier) && t.original_id == original_id
            }) {
                continue;
            }
            if let Ok(module) = u16::try_from(origin.module_index) {
                loc.taken_items.push(TakenItem {
                    identifier: identifier.clone(),
                    original_id,
                    container_index: origin.container_index,
                    module_index: module,
                });
            }
            if outpost_level
                && round.campaign.stolen.contains(id)
                && !origin.allow_stealing
                && !round.campaign.team1_outpost
                && let Some(f) = location_faction
                    .as_deref()
                    .and_then(|f| content.map.faction(f))
                && let Some(c) = session.archive.session.campaign.as_mut()
            {
                let loss = reputation::stealing_loss(min_price(content, identifier));
                tracing::info!(
                    "applying reputation loss for stealing {identifier} ({})",
                    -loss
                );
                if let Some(ch) = reputation::add(c, f, -loss, f32::MAX, 0.0)
                    && ch.increase() != 0
                {
                    round.campaign.notices.push(RoundNotice::Reputation(ch));
                }
            }
        }
        // Store stock (§9.1 step 2) and crates (step 3).
        let stores = crate::store::campaign::content_of(content);
        if let Some(loc) = session.map.locations.get_mut(cur) {
            session
                .trade
                .end_round(&mut loc.stores, &stores, transition);
        }
        // Step 4: killed outpost NPCs.
        if round.level.start_outpost.is_some()
            && let Some(loc) = session.map.locations.get_mut(cur)
        {
            crate::round::npcs::register_killed(&mut round.sim, loc);
        }
        // §10.5: stores marked by a mid-round type change.
        let mut rng = session.unsynced.clone();
        for loc in &mut session.map.locations {
            let crate::map::Location {
                stores: st,
                location_type,
                level,
                faction,
                secondary_faction,
                world_steps_since_visited,
                ..
            } = loc;
            let view = crate::store::LocationView {
                settings: stores.settings_for(location_type),
                type_keys: stores.keys_for(location_type),
                difficulty: level.as_ref().map_or(0.0, |l| l.difficulty),
                faction: faction.as_deref(),
                secondary_faction: secondary_faction.as_deref(),
                steps_since_visited: *world_steps_since_visited,
                extra_specials: 0,
            };
            crate::store::round_end_rebuild(st, &view, &stores, &mut rng);
        }
        session.unsynced = rng;
    }
}

/// Captures the live round into the session (save-format §8.2 steps 2, 5):
/// the regenerated submarine document and the crew records. Dead crew
/// members leave the crew (§9.1 steps 5, 7).
pub fn capture_round(content: &RoundContent, round: &mut BuiltRound) {
    let items = ItemIndex::new(round.sim.item_saves());
    let tags = tags_lookup(content);
    let names = job_name(content);
    let main = round.info.main_sub;
    let Some(session) = round.session.as_mut() else {
        return;
    };
    // The submarine document (§6.3).
    let mut sources: HashMap<EntityId, abyssal_xml::RawElement> =
        round.campaign.item_sources.clone();
    if let (Some(entry), Some(sub)) = (
        session.current_sub().cloned(),
        round.records.submarines.get(main),
    ) {
        match capture::regenerate_sub(&entry, sub, main, &items, &tags) {
            Ok(regen) => {
                for (id, el) in regen.elements {
                    sources.entry(id).or_insert(el);
                }
                if let Some(e) = session
                    .archive
                    .subs
                    .iter_mut()
                    .find(|s| s.name == entry.name)
                {
                    *e = regen.entry;
                }
            }
            Err(e) => tracing::error!("regenerating the submarine document failed: {e}"),
        }
    }
    // The crew records.
    let controlled = round.sim.controlled();
    let mut dead: Vec<usize> = Vec::new();
    if let Some(c) = session.archive.session.campaign.as_mut() {
        for &(index, id) in &round.campaign.crew_records {
            let alive = round
                .sim
                .character_brief(id)
                .is_some_and(|b| b.alive && !b.removed);
            let Some(rec) = c.crew.characters.get_mut(index) else {
                continue;
            };
            if !alive {
                dead.push(index);
                continue;
            }
            capture::update_crew_record(
                rec,
                &round.sim,
                id,
                Some(id) == controlled,
                &items,
                &sources,
                &tags,
                &names,
            );
        }
        dead.sort_unstable();
        for i in dead.into_iter().rev() {
            c.crew.characters.remove(i);
        }
    }
}

/// The next round's level data and mirror flag (round-flow §7.5 "Load a
/// new level": the mirror flag is computed before the location changes).
fn mirror_flag(session: &GameSession) -> bool {
    let map = &session.map;
    map.selected_connection
        .and_then(|c| map.connections.get(c))
        .is_some_and(|c| map.current_location != Some(c.locations[0]))
}

/// Ends the round with a transition (round-flow §7.6 "End the round now",
/// §8) or, with `game_over`, the crew-dead end (§13.1, kind *none*).
pub fn end_round(
    content: &RoundContent,
    round: &mut BuiltRound,
    kind: TransitionKind,
    game_over: bool,
) -> RoundEnd {
    super::round_state::refresh_transition(&mut round.view(), content);
    let next: Option<LevelData> = round
        .campaign
        .available
        .next
        .clone()
        .filter(|_| !game_over && round.campaign.available.kind == kind);
    let success = !game_over
        && round
            .sim
            .crew_members()
            .iter()
            .any(|&c| round.sim.character_brief(c).is_some_and(|b| b.alive));
    // "End the round now" (§7.6): an empty next location becomes current
    // before "load a new level" computes the mirror flag (§7.5).
    if kind == TransitionKind::NextEmpty
        && let Some(s) = round.session.as_mut()
    {
        let target = round.campaign.level.end.or(s.map.current_location);
        transition::set_location(&mut s.map, target);
    }
    let mirror = round.session.as_ref().is_some_and(mirror_flag);
    let duration = round.campaign.duration;
    let steps = if game_over || kind == TransitionKind::None {
        0
    } else {
        transition::world_steps(duration, kind)
    };
    let summary = build_summary(content, round, kind, game_over, steps);
    // §9 step 3g: the campaign end of round.
    campaign_end_of_round(content, round, kind != TransitionKind::None);
    if game_over || !success {
        // Nothing is saved (§13.1).
        return RoundEnd {
            summary,
            save: None,
            next: false,
        };
    }
    let level = round.campaign.level.clone();
    let Some(session) = round.session.as_mut() else {
        return RoundEnd {
            summary,
            save: None,
            next: false,
        };
    };
    if let Some(c) = session.archive.session.campaign.as_mut() {
        c.stats.total_play_time += f64::from(duration);
        if kind.progresses() {
            c.stats.total_passed_levels = c.stats.total_passed_levels.saturating_add(1);
        }
    }
    session.first_round = false;
    // §8 step 8: map effects.
    let mut metadata = session
        .archive
        .session
        .campaign
        .as_mut()
        .map(|c| std::mem::take(&mut c.metadata))
        .unwrap_or_default();
    let ok = transition::apply_map_effects(&mut session.map, kind, &level, None, &mut metadata);
    if let Some(c) = session.archive.session.campaign.as_mut() {
        c.metadata = metadata;
    }
    if !ok {
        tracing::error!("no transitions available");
    }
    // Stores of the new current location (move to the next location).
    let stores = crate::store::campaign::content_of(content);
    let mut rng = session.unsynced.clone();
    crate::store::campaign::ensure_current(&mut session.map, &stores, &mut rng);
    // §8 step 9: world steps.
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let input = WorldStepInput {
        content: &content.map,
        stores: &stores,
        texts: &texts,
    };
    let report = match session.archive.session.campaign.as_mut() {
        Some(c) => world_step::progress_world(&mut session.map, c, &input, steps, &mut rng),
        None => Default::default(),
    };
    session.unsynced = rng;
    for t in &report.type_changes {
        tracing::info!(
            "location {} ({}) changed its type ({})",
            t.location,
            t.previous_name,
            t.message_tag
        );
    }
    session.next_round = next.clone().map(|data| NextRound { data, mirror });
    // §8 step 11c: regenerate and save.
    capture_round(content, round);
    let Some(session) = round.session.as_mut() else {
        return RoundEnd {
            summary,
            save: None,
            next: false,
        };
    };
    session.prepare_for_save(content, unix_now());
    let save = session.save_request(false);
    session.saved(false);
    RoundEnd {
        summary,
        save: Some(save),
        next: next.is_some(),
    }
}
