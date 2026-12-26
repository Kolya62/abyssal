// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ending a campaign round: the summary, the campaign end of round (taken
//! items, store stock, killed NPCs), the map effects of the transition, the
//! world steps, the save capture and the next round's level.
//!
//! Rules: `docs/specs/round-flow.md` §7.6 "End the round now", §8, §9,
//! §9.1, §10, §12, §13.1, §14.1; `docs/specs/campaign-map.md` §10.3–§10.5;
//! `docs/specs/reputation.md` §4.4.

use abyssal_core::collections::HashMap;

use abyssal_content::jobs::Team;
use abyssal_content::talents::program::Trigger;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::CauseOfDeathType;

use super::capture::{self, ItemIndex};
use super::path_notice;
use super::players;
use super::reputation;
use super::round_state::{CampaignRole, RoundNotice};
use super::summary::{
    self, CrewRow, CrewStatus, DuelSummary, FighterRow, Header, ReputationRow, RoundSummary,
    TeamSummary,
};
use super::talents::Been;
use super::transition::{self, TransitionKind};
use super::world_step::{self, WorldStepInput};
use crate::flow::SaveRequest;
use crate::map::model::TakenItem;
use crate::map::{LevelData, StoreTexts};
use crate::missions::combat;
use crate::round::{BuiltRound, RoundContent, RoundView};
use crate::services::refit::{document, swaps};
use crate::services::shipyard;
use crate::session::{GameSession, NextRound, unix_now};
use crate::store::CrewStats;

/// What ending a round produced.
#[derive(Debug)]
pub struct RoundEnd {
    /// The summary to show.
    pub summary: RoundSummary,
    /// The round-end save (success only).
    pub save: Option<SaveRequest>,
    /// The next round can start (a next level exists, not game over).
    pub next: bool,
    /// The campaign ended: the ending is shown before the next round, no
    /// summary.
    pub ending: bool,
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

/// The status of a dead crew member: what it died of (§12).
fn death(content: &RoundContent, round: &RoundView<'_>, id: EntityId) -> CrewStatus {
    let health = round.sim.character_health(id);
    let Some(cause) = health.and_then(|h| h.cause_of_death.as_ref()) else {
        return CrewStatus::Unknown;
    };
    let kind = match cause.kind {
        CauseOfDeathType::Affliction => {
            let registry = &content.characters.afflictions;
            let text = cause
                .affliction
                .and_then(|a| registry.prefabs.get(a))
                .and_then(|p| p.cause_of_death_text(&|k| content.texts.lookup(k)));
            return text.map_or(CrewStatus::Unknown, CrewStatus::Dead);
        }
        CauseOfDeathType::Unknown => return CrewStatus::Unknown,
        CauseOfDeathType::Pressure => "Pressure",
        CauseOfDeathType::Suffocation => "Suffocation",
        CauseOfDeathType::Drowning => "Drowning",
        CauseOfDeathType::Disconnected => "Disconnected",
    };
    CrewStatus::Dead(format!("CauseOfDeathDescription.{kind}"))
}

/// Builds the summary (round-flow §12) before dead crew leave.
fn build_summary(
    content: &RoundContent,
    round: &RoundView<'_>,
    kind: TransitionKind,
    game_over: bool,
    world_steps: i32,
) -> RoundSummary {
    let session = round.session.as_deref();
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
                Some(_) => live.map_or(CrewStatus::Unknown, |id| death(content, round, id)),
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
    let main_at_end = round.campaign.available.at_end;
    RoundSummary {
        kind,
        game_over,
        header: header(round, kind, game_over, main_at_end),
        crew: crew.into_iter().map(|(_, r)| r).collect(),
        reputation: reputation_rows(content, round),
        world_steps,
        missions: crate::missions::result::summary(content, round),
        events: summary::logged_events(round.sim),
        traitor: None,
        duel: None,
    }
}

/// What the crew's standing with every faction has become (§12).
fn reputation_rows(content: &RoundContent, round: &RoundView<'_>) -> Vec<ReputationRow> {
    let session = round.session.as_deref();
    let mut notices = session.map_or_else(Vec::new, |s| path_notice::notices(content, &s.map));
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
            notice: notices
                .iter()
                .rposition(|n| n.faction.eq_ignore_ascii_case(&f.identifier))
                .map(|i| notices.swap_remove(i)),
        })
        .collect();
    reputation.sort_by(|a, b| {
        a.menu_order
            .cmp(&b.menu_order)
            .then_with(|| a.faction.cmp(&b.faction))
    });
    reputation
}

/// Where the round has led, seen from the campaign map.
fn header(round: &RoundView<'_>, kind: TransitionKind, game_over: bool, at_end: bool) -> Header {
    let session = round.session.as_deref();
    let location = if kind == TransitionKind::Teleport {
        let here = session.and_then(|s| s.map.current_location);
        round.campaign.teleport_to.or(here)
    } else if summary::header_uses_end(kind, at_end) {
        round.campaign.level.end
    } else {
        round.campaign.level.start
    };
    let location = location
        .and_then(|l| session.and_then(|s| s.map.locations.get(l)))
        .map_or_else(|| "[UNKNOWN]".to_owned(), |l| l.display_name.clone());
    Header {
        key: summary::header_key(kind, game_over, at_end),
        location,
        sub: round.info.sub_name.clone(),
    }
}

/// The store content with what the crew's talents add to the specials.
pub(super) fn stores_for(content: &RoundContent, crew: &CrewStats) -> crate::store::StoreContent {
    let mut out = crate::store::campaign::content_of(content);
    out.extra_specials = crew.extra_special_sales();
    out
}

/// The round is at an outpost.
fn on_outpost_level(round: &super::CampaignRound) -> bool {
    let data = round.level.data.as_ref();
    data.is_some_and(|d| d.level_type == crate::map::LevelType::Outpost)
}

/// Round-flow §9.1 steps 1–4 and §10.5 (the parts Abyssal models): taken
/// items with the stealing loss, the store stock, the crates, killed NPCs
/// and pending store rebuilds.
fn campaign_end_of_round(content: &RoundContent, round: &mut RoundView<'_>, transition: bool) {
    let outpost_level = on_outpost_level(round.campaign);
    // Whoever is still in the outpost with stolen goods leaves them there.
    if outpost_level {
        for item in round.sim.drop_stolen_goods() {
            tracing::info!("stolen item {} stays in the outpost", item.0);
        }
    }
    if outpost_level {
        crate::home_harbor::counting::depart(round, &content.map);
        crate::home_harbor::dwellers::leave(round, content);
        crate::home_harbor::animals::leave(round, content);
    }
    let items = ItemIndex::new(round.sim.item_saves());
    let briefs = round.sim.character_briefs();
    let crew = CrewStats::of(round.sim);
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
                .any(|b| b.id == h && b.alive && b.team != Team::Team1)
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
    let Some(session) = round.session.as_deref_mut() else {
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
                if let Some(ch) = reputation::add(c, &crew, f, -loss, f32::MAX, 0.0)
                    && ch.increase() != 0
                {
                    round.campaign.notices.push(RoundNotice::Reputation(ch));
                }
            }
        }
        // Store stock (§9.1 step 2) and crates (step 3).
        let stores = stores_for(content, &crew);
        if let Some(loc) = session.map.locations.get_mut(cur) {
            session
                .trade
                .end_round(&mut loc.stores, &stores, transition);
        }
        // Step 4: killed outpost NPCs.
        if round.level.start_outpost.is_some()
            && let Some(loc) = session.map.locations.get_mut(cur)
        {
            crate::round::npcs::register_killed(round.sim, loc);
        }
        // §10.5: stores marked by a mid-round type change.
        let mut rng = session.unsynced.clone();
        // Modules that come and go change the outpost's second faction.
        if outpost_level
            && let Some(at) = round.campaign.level.start
            && let Some(loc) = session.map.locations.get_mut(at)
            && let Some(o) = loc.outpost.as_ref().filter(|o| o.player_owned)
        {
            use crate::home_harbor::orders;
            let standing = round.level.start_outpost_record();
            let standing = standing.map_or(&[][..], |r| &r.modules);
            let new = orders::second_faction(content, &o.orders, standing);
            if new.is_some_and(|f| orders::set_second_faction(&content.map, loc, f)) {
                world_step::refresh_stores(loc, &stores, &mut rng);
            }
        }
        for loc in &mut session.map.locations {
            let crate::map::Location {
                stores: st,
                location_type,
                level,
                faction,
                secondary_faction,
                world_steps_since_visited,
                outpost,
                ..
            } = loc;
            let view = crate::store::LocationView {
                settings: stores.settings_for(location_type),
                type_keys: stores.keys_for(location_type),
                difficulty: level.as_ref().map_or(0.0, |l| l.difficulty),
                faction: faction.as_deref(),
                secondary_faction: secondary_faction.as_deref(),
                steps_since_visited: *world_steps_since_visited,
                extra_specials: stores.extra_specials,
                own_outpost: outpost.as_ref().is_some_and(|o| o.player_owned),
            };
            crate::store::round_end_rebuild(st, &view, &stores, &mut rng);
        }
        session.unsynced = rng;
    }
}

/// Where the main submarine's shuttles are now (`submarine-format.md` §4.9
/// step 3d).
fn linked_places(round: &mut BuiltRound, main: usize) -> Option<super::linked::LinkedPlaces> {
    use super::linked::{LinkedPlaces, Place};
    let left = super::round_state::exit_input(&round.view()).left_behind(main);
    let level = round.level.level.as_ref();
    let mirrored = level.filter(|l| l.mirrored).map(|l| l.width as f32);
    let at = |s: usize| round.sim.physics().submarine_world_position(s);
    let origin = at(main)?;
    let seed = level.map_or("", |l| l.seed.as_str());
    let place = |s: usize| {
        let p = at(s)?;
        Some(if left.contains(&s) && !seed.is_empty() {
            Place::LeftAt([mirrored.map_or(p[0], |w| w - p[0]), p[1]])
        } else {
            Place::Along([p[0] - origin[0], p[1] - origin[1]])
        })
    };
    let main = round.records.submarines.get(main)?;
    Some(LinkedPlaces::collect(seed, main, place))
}

/// What the save says about the origin of outpost items.
pub(super) fn origin_marks(round: &BuiltRound) -> super::origins::OriginMarks {
    let data = round.campaign.level.data.as_ref();
    let origins = round.campaign.origins.iter();
    super::origins::OriginMarks {
        seed: data.map_or_else(String::new, |d| d.seed.clone()),
        items: origins.map(|(id, o)| (*id, o.allow_stealing)).collect(),
    }
}

/// Captures the live round into the session (save-format §8.2 steps 2, 5):
/// the regenerated submarine document and the crew records. Dead crew
/// members leave the crew (§9.1 steps 5, 7).
pub fn capture_round(content: &RoundContent, round: &mut BuiltRound) {
    // What bots left in the outpost comes aboard first (`ai-human.md` §7.6).
    if round.sim.bring_back_items() > 0
        && let Some(s) = round.session.as_mut()
    {
        s.items_relocated = true;
    }
    // The crew changes to another submarine (`save-format.md` §8.2 step 4).
    let mut luggage = shipyard::plan(round, content);
    let switched = shipyard::changes_submarine(&round.view());
    let items = ItemIndex::new(round.sim.item_saves());
    let tags = tags_lookup(content);
    let names = capture::job_name(content);
    let main = round.info.main_sub;
    let shuttles = linked_places(round, main);
    let origins = origin_marks(round);
    let outpost_level = on_outpost_level(&round.campaign);
    let start_outpost = round.level.start_outpost_record().cloned();
    let last_maker = round.sim.last_maker_id();
    let Some(session) = round.session.as_mut() else {
        return;
    };
    if let (Some(p), Some(id)) = (&mut session.home_harbor, last_maker) {
        p.last_id = id;
    }
    let live = super::live::Live::new(&round.sim, &content.prefabs);
    let subs = &round.records.submarines;
    // The outpost, if it is the player's.
    if outpost_level && let Some(outpost) = &start_outpost {
        let here = round.campaign.level.start;
        let data = here.and_then(|i| session.map.locations.get_mut(i)?.outpost.as_mut());
        if let Some(data) = data.filter(|o| o.player_owned) {
            let built = crate::home_harbor::building::Built {
                content,
                sim: &round.sim,
                records: &round.records,
                items: &items,
                live: &live,
                sources: &round.campaign.item_sources,
                orders: &data.orders,
            };
            match crate::home_harbor::building::build(&built, outpost, data.building.as_ref()) {
                Ok(b) => data.building = Some(b),
                Err(e) => tracing::error!("writing the player's outpost failed: {e}"),
            }
        }
    }
    // The submarine document (§6.3).
    let mut sources: HashMap<EntityId, abyssal_xml::RawElement> =
        round.campaign.item_sources.clone();
    let mut ids = HashMap::default();
    if let Some(entry) = session.current_sub().cloned() {
        // Exchanges ordered this round (`upgrades.md` §13.4).
        let marks = swaps::marks(&session.services.refit, &entry.name);
        let sim = &round.sim;
        let mut edit = |mut doc: capture::Doc<'_>| {
            live.write(&mut doc);
            origins.write(&mut doc);
            super::header::write(&mut doc, sim, subs, &items);
            let root = doc.root;
            if doc.sub == main {
                if let Some(s) = &shuttles {
                    s.write(root);
                }
                document::write_marks(root, &marks, &content.prefabs);
            }
            // Or it is filled again after loading (`initial-supplies.md` §3).
            if sim.initial_supplies_spawned(doc.sub) {
                root.set_attr("initialsuppliesspawned", "true");
            }
        };
        let made = capture::regenerate_sub(
            &entry,
            subs,
            main,
            &items,
            &sources,
            Some(&content.prefabs),
            &tags,
            &mut edit,
        );
        match made {
            Ok(regen) => {
                let mut entry = regen.entry.clone();
                if !luggage.items.is_empty() {
                    luggage.pack(&items, &regen.elements);
                    match shipyard::clear_out(&regen, subs, main, &luggage.items) {
                        Ok(e) => entry = e,
                        Err(e) => tracing::error!("clearing the submarine failed: {e}"),
                    }
                }
                for (id, el) in regen.elements {
                    sources.insert(id, el);
                }
                ids = regen.ids;
                if let Some(e) = session
                    .archive
                    .subs
                    .iter_mut()
                    .find(|s| s.name == entry.name)
                {
                    *e = entry;
                }
            }
            Err(e) => tracing::error!("regenerating the submarine document failed: {e}"),
        }
    }
    let records = capture::Records {
        items: &items,
        sources: &sources,
        live: &live,
        origins: &origins,
    };
    let orders = super::orders::OrderWriter::new(&round.sim, subs, main, &ids, switched);
    // The crew records.
    let controlled = round.sim.controlled();
    // Who is a player's character by now is saved with those.
    let known = { session.players.as_ref() }.map_or(&[][..], |p| &p.records);
    let mut dead = super::takeover::leave_crew_list(&session.archive.session, known);
    if let Some(c) = session.archive.session.campaign.as_mut() {
        for &(index, id) in &round.campaign.crew_records {
            if dead.contains(&index) {
                continue;
            }
            // The id of somebody who is gone can belong to another now.
            let Some(rec) = c.crew.characters.get_mut(index) else {
                continue;
            };
            let bench = rec.is_on_reserve_bench;
            let theirs = round.sim.in_crew_records(id)
                || (bench && crate::services::hiring::bench::is_still(&round.sim, rec, id));
            let alive = theirs
                && round
                    .sim
                    .character_brief(id)
                    .is_some_and(|b| b.alive && !b.removed);
            if !alive && bench {
                // Whoever is on the bench stays there, as they were before the round.
                continue;
            }
            if !alive {
                dead.push(index);
                continue;
            }
            capture::update_crew_record(
                rec,
                &round.sim,
                id,
                Some(id) == controlled,
                &records,
                &orders,
                &names,
            );
        }
        c.creatures.list = super::creatures::capture(
            &round.sim,
            &round.records,
            &round.campaign.creatures,
            &records,
            &names,
        );
        dead.sort_unstable();
        dead.dedup();
        for i in dead.into_iter().rev() {
            c.crew.characters.remove(i);
        }
    }
    if let Some(players) = &mut session.players {
        let seats = std::mem::take(&mut round.campaign.seats);
        let losses = round.campaign.losses;
        players::write_all(
            content, &round.sim, seats, losses, players, &records, &orders,
        );
    }
    shipyard::carry_out(round, content, &luggage);
}

/// §8 step 9: the world steps of a round played at `start`, what the
/// player reads about them, and the results of missions they end.
pub(super) fn progress_world(
    content: &RoundContent,
    round: &mut RoundView<'_>,
    start: Option<usize>,
    steps: i32,
) {
    let crew = CrewStats::of(round.sim);
    let Some(session) = round.session.as_deref_mut() else {
        return;
    };
    // Stores of the new current location (move to the next location).
    let stores = stores_for(content, &crew);
    let mut rng = session.unsynced.clone();
    crate::store::campaign::ensure_current(&mut session.map, &stores, &mut rng);
    let texts = StoreTexts {
        english: &content.texts.english,
        current: &content.texts.current,
    };
    let input = WorldStepInput {
        content: &content.map,
        stores: &stores,
        texts: &texts,
        round_location: start,
        passed_levels: session
            .campaign()
            .map_or(0, |c| c.stats.total_passed_levels),
    };
    let report = match session.archive.session.campaign.as_mut() {
        Some(c) => {
            let settlers = session.home_harbor.as_mut().map(|p| &mut p.settlers);
            world_step::progress_world(&mut session.map, c, &input, settlers, steps, &mut rng)
        }
        None => Default::default(),
    };
    session.unsynced = rng;
    if let Some(progress) = &mut session.home_harbor
        && let Some(c) = session.archive.session.campaign.as_mut()
    {
        let data = &content.map.home_harbor;
        if report.steps > 0 {
            progress.add_points(data, c, &session.map, report.research_points);
        }
    }
    crate::home_harbor::dwellers::introduce(
        content,
        &mut session.map,
        &mut session.info_ids,
        &mut session.unsynced,
    );
    session.map_memory.missions_ended(&session.map);
    for t in &report.type_changes {
        session.map_memory.type_changed(
            &mut session.map,
            t,
            &|key| {
                let texts = content.texts.current.variants(key);
                texts.into_iter().map(abyssal_l10n::unescape).collect()
            },
            &mut session.unsynced,
        );
        tracing::info!(
            "location {} ({}) changed its type ({})",
            t.location,
            t.previous_name,
            t.message_tag
        );
    }
    // Results of the world steps (`missions.md` §3.6).
    crate::missions::result::run_outcomes(round, content);
}

/// The next round's level data and mirror flag (round-flow §7.5 "Load a
/// new level": the mirror flag is computed before the location changes).
fn mirror_flag(session: &GameSession) -> bool {
    let map = &session.map;
    map.selected_connection
        .and_then(|c| map.connections.get(c))
        .is_some_and(|c| map.current_location != Some(c.locations[0]))
}

/// The part of the end that every round has (§9 steps 3a–3g): events,
/// missions, talents, the summary and the campaign's end of round.
fn finish(
    content: &RoundContent,
    round: &mut RoundView<'_>,
    kind: TransitionKind,
    game_over: bool,
    steps: i32,
    success: bool,
) -> RoundSummary {
    if success {
        super::event_history::register(round, false);
    }
    // §9 step 3a: the round-end actions of the events, then 3c: the
    // missions, before anything reads the crew, the bank or the map.
    super::facts::sync(round, content);
    round.sim.round_talents_mut().ending = true;
    round.sim.run_round_end_actions();
    super::round_state::drain_events(round, content, None);
    if let Some(s) = round.session.as_deref_mut() {
        s.map_memory.date_missions(&s.map);
    }
    crate::missions::end(round, content, kind);
    crate::missions::result::run_outcomes(round, content);
    // §9 step 3d.
    round.sim.raise_crew_talents(Trigger::OnRoundEnd, None);
    super::round_state::drain_events(round, content, None);
    super::feats::end(round);
    let summary = build_summary(content, round, kind, game_over, steps);
    // §9 step 3g: the campaign end of round.
    campaign_end_of_round(content, round, kind != TransitionKind::None);
    summary
}

/// How a server has ended a round.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToldEnd {
    /// Where the round leads.
    pub kind: TransitionKind,
    /// The campaign was saved.
    pub saved: bool,
    /// The round's length (s).
    pub duration: f32,
    /// The world steps, if the server has counted them.
    pub world_steps: Option<i32>,
}

/// The summary of a round on a client: the server has ended it and said how the missions ended
/// (`net-missions.md` §8, `net-campaign.md` §13.5).
pub fn told_round(content: &RoundContent, round: &RoundView<'_>, end: ToldEnd) -> RoundSummary {
    let people = |team| -> Vec<(EntityId, CrewRow)> {
        { crew_of(content, round, team).into_iter() }
            .map(|(_, id, row)| (id, row))
            .collect()
    };
    let duel = duel_summary(content, round, &people);
    let crew = if duel.is_some() {
        Vec::new()
    } else {
        people(Team::Team1)
    };
    let main = round.info.main_sub;
    let at_end = super::round_state::exit_input(round).at_end_exit(main);
    let kind = end.kind;
    let campaign = round.session.is_some();
    let nobody =
        { crew.iter() }.all(|(_, r)| matches!(r.status, CrewStatus::Dead(_) | CrewStatus::Unknown));
    let header = if duel.is_some() {
        Header {
            key: "RoundSummaryRoundHasEnded",
            location: String::new(),
            sub: String::new(),
        }
    } else if campaign {
        // Nothing was saved because nobody is left.
        let lost = !end.saved && kind == TransitionKind::None && nobody;
        header(round, kind, lost, at_end)
    } else {
        let place = usize::from(summary::header_uses_end(kind, at_end));
        let place = crate::missions::places(round).and_then(|m| m.locations.get(place));
        Header {
            key: summary::header_key(kind, false, at_end),
            location: place.map_or_else(|| "[UNKNOWN]".to_owned(), |l| l.display_name.clone()),
            sub: round.info.sub_name.clone(),
        }
    };
    let steps = transition::world_steps(end.duration, kind);
    RoundSummary {
        kind,
        // Its buttons would load a save, which only the server can.
        game_over: false,
        header,
        crew: crew.into_iter().map(|(_, r)| r).collect(),
        reputation: if campaign {
            reputation_rows(content, round)
        } else {
            Vec::new()
        },
        world_steps: end.world_steps.unwrap_or(steps),
        missions: crate::missions::result::summary(content, round),
        events: summary::logged_events(round.sim),
        traitor: None,
        duel,
    }
}

/// The people of a team with the numbers of their infos, in the order of these.
fn crew_of(
    content: &RoundContent,
    round: &RoundView<'_>,
    team: Team,
) -> Vec<(u16, EntityId, CrewRow)> {
    let controlled = round.sim.controlled();
    let mut crew: Vec<(u16, EntityId, CrewRow)> = Vec::new();
    for id in round.sim.character_ids() {
        let Some(b) = round.sim.character_brief(id) else {
            continue;
        };
        let info = round.sim.character_info(id);
        let Some(info) = info.filter(|i| i.team == team) else {
            continue;
        };
        let status = if b.alive && !b.removed {
            summary::alive_status(b.unconscious, b.vitality_ratio)
        } else {
            death(content, round, id)
        };
        let row = CrewRow {
            name: info.name.clone(),
            job: info.job.as_ref().map(|j| j.identifier().to_owned()),
            status,
            controlled: Some(id) == controlled,
        };
        crew.push((info.id, id, row));
    }
    crew.sort_by_key(|(number, ..)| *number);
    crew
}

/// The two teams of a round between them (`net-pvp.md` §6).
fn duel_summary(
    content: &RoundContent,
    round: &RoundView<'_>,
    people: &dyn Fn(Team) -> Vec<(EntityId, CrewRow)>,
) -> Option<DuelSummary> {
    let missions = &round.campaign.missions;
    let (prefab, fight) = missions.combat()?;
    let t = |key: &str| content.texts.lookup(key);
    let counts = round.sim.duel().is_some_and(|d| d.respawning);
    let teams = combat::TEAMS.map(|team| {
        let mut crew: Vec<FighterRow> = { people(team).into_iter() }
            .map(|(id, row)| {
                let tally = missions.tally_of(round.sim, id);
                FighterRow {
                    row,
                    kills: tally.map_or(0, |t| t.kills),
                    deaths: tally.map_or(0, |t| t.deaths),
                }
            })
            .collect();
        crew.sort_by_key(|f| std::cmp::Reverse(f.kills));
        TeamSummary {
            name: combat::team_name(&t, prefab, team),
            crew,
            won: fight.winner.map(|w| w == team),
        }
    });
    Some(DuelSummary { teams, counts })
}

/// Ends the round because the crew died (§13.1): the summary to show over
/// the world, which keeps running. Nothing is saved.
pub fn game_over(content: &RoundContent, round: &mut RoundView<'_>) -> RoundSummary {
    super::round_state::refresh_transition(round, content);
    finish(content, round, TransitionKind::None, true, 0, false)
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
    let been = round.session.as_ref().map(|s| Been::at(&s.map));
    let next: Option<LevelData> = round
        .campaign
        .available
        .next
        .clone()
        .filter(|_| !game_over && round.campaign.available.kind == kind);
    // Bots do not count where others play too.
    let survivors = match round.campaign.role {
        CampaignRole::Alone => round.sim.crew_members(),
        CampaignRole::Server | CampaignRole::Client => round.sim.players(),
    };
    let success = !game_over
        && survivors
            .iter()
            .any(|&c| round.sim.character_brief(c).is_some_and(|b| b.alive));
    let from = round.session.as_ref().and_then(|s| s.map.current_location);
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
    let summary = finish(content, &mut round.view(), kind, game_over, steps, success);
    // The end of the campaign does not ask whether anybody lives (§15).
    let ending = kind == TransitionKind::End && !game_over;
    if game_over || !(success || ending) {
        // Nothing is saved (§13.1).
        return RoundEnd {
            summary,
            save: None,
            next: false,
            ending: false,
        };
    }
    let level = round.campaign.level.clone();
    let Some(session) = round.session.as_mut() else {
        return RoundEnd {
            summary,
            save: None,
            next: false,
            ending: false,
        };
    };
    if let Some(c) = session.archive.session.campaign.as_mut() {
        c.stats.total_play_time += f64::from(duration);
        if kind.progresses() {
            c.stats.total_passed_levels = c.stats.total_passed_levels.saturating_add(1);
        }
    }
    session.first_round = false;
    if ending {
        return super::ending::end_campaign(content, round, summary, steps);
    }
    // §8 step 8: map effects.
    let mut metadata = session
        .archive
        .session
        .campaign
        .as_mut()
        .map(|c| std::mem::take(&mut c.metadata))
        .unwrap_or_default();
    let to = round.campaign.teleport_to;
    let ok = transition::apply_map_effects(&mut session.map, kind, &level, to, &mut metadata);
    if let Some(c) = session.archive.session.campaign.as_mut() {
        c.metadata = metadata;
    }
    if !ok {
        tracing::error!("no transitions available");
    }
    session.map_memory.moved(from, session.map.current_location);
    if let Some(been) = been {
        been.tell(&mut round.view(), content);
    }
    super::round_state::drain_events(&mut round.view(), content, None);
    progress_world(content, &mut round.view(), level.start, steps);
    if let Some(session) = round.session.as_mut() {
        session.next_round = next.clone().map(|data| NextRound { data, mirror });
    }
    // §8 step 11c: regenerate and save.
    capture_round(content, round);
    let Some(session) = round.session.as_mut() else {
        return RoundEnd {
            summary,
            save: None,
            next: false,
            ending: false,
        };
    };
    session.prepare_for_save(content, unix_now());
    let save = session.save_request(false);
    session.saved(false);
    RoundEnd {
        summary,
        save: Some(save),
        next: next.is_some(),
        ending: false,
    }
}
