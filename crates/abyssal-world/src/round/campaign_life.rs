// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What comes to life in a campaign round once the level stands: cargo and
//! repairs, the crew, missions, events, the outpost's people, supplies.
//! [`super::campaign_round`] says who does which of it, and when.
//!
//! Rules: `docs/specs/round-flow.md` §5.2–§5.4; `docs/specs/net-campaign.md`
//! §13.3; `docs/specs/outpost-generation.md` §18.

use std::sync::Arc;

use abyssal_sim::EntityId;
use abyssal_sim::outpost::dock::Placement;
use abyssal_sim::sim::info::crew::SpawnPoint;
use abyssal_sim::sim::supplies::{RoundStart, TakenItem};

use super::campaign_round::Stage;
use super::{
    BuiltRound, RoundContent, create_pending_records, crew, events_round_start, item_origins,
    level, npcs, outpost_crew_points, outpost_items, spawn_crew,
};
use crate::campaign;
use crate::campaign::orders::OrderReader;
use crate::home_harbor;
use crate::map::content::OutpostTeam;
use crate::missions;
use crate::services::refit;
use crate::session::unix_now;

/// §5.4 step 3a: purchased items to the main sub (`store.md` §5.6).
pub(super) fn cargo(stage: &Stage, round: &mut BuiltRound) {
    let Some(session) = &mut round.session else {
        return;
    };
    let cargo = crate::store::campaign::deliver_round_cargo(session, &mut round.sim, stage.main);
    round.info.issues.extend(cargo.issues);
}

/// Step 2: paid repairs, of the submarine and what is docked to it.
pub(super) fn repairs(stage: &Stage, round: &mut BuiltRound) {
    let Some(session) = &mut round.session else {
        return;
    };
    let docked = round.sim.docked_to(stage.main);
    let repaired: Vec<usize> = { round.records.submarines.iter().enumerate() }
        .filter(|(i, s)| {
            s.sub_type.eq_ignore_ascii_case("player") && (*i == stage.main || docked.contains(i))
        })
        .map(|(i, _)| i)
        .collect();
    refit::carry_out_repairs(session, &mut round.sim, &repaired);
}

/// Step 3c: the on-load save of a new campaign, before the crew spawns.
/// Returns the job variants of the new crew.
pub(super) fn first_save(content: &RoundContent, round: &mut BuiltRound) -> Vec<(i32, i32)> {
    let Some(session) = { round.session.as_mut() }.filter(|s| !s.saved_on_start) else {
        return Vec::new();
    };
    let variants = create_pending_records(content, session, &mut round.sim);
    session.prepare_for_save(content, unix_now());
    let request = session.save_request(true);
    session.saved_on_start = true;
    // Written by this job, which owns the session (ADR 0021 §7 table);
    // a failure is a console error and the round continues (§8.5).
    let path = request.path.clone();
    match request.payload.write(&path, true) {
        Ok(_) => tracing::info!("on-load save written: {}", path.display()),
        Err(e) => tracing::error!("on-load save failed: {e}"),
    }
    variants
}

/// Where the crew begins if not aboard.
pub(super) fn crew_points(
    content: &RoundContent,
    stage: &Stage,
    round: &BuiltRound,
) -> Vec<SpawnPoint> {
    let docked = matches!(round.level.placement, Some(Placement::Docked(..)));
    // Some missions begin on board (Home & Harbor).
    let aboard = stage.any(|l| l.force_team_spawn_inside_sub[0]);
    { round.level.start_outpost_record() }
        .filter(|r| {
            stage.outpost_level && docked && !stage.hostile && !aboard && {
                content.outposts.params_by_id(&r.params)
            }
            .is_some_and(|p| p.spawn_crew_inside_outpost)
        })
        .map(|r| outpost_crew_points(&round.sim, &round.records, r))
        .unwrap_or_default()
}

/// Where those come back who have died in the round, if not aboard. `first`: where the crew began.
pub(super) fn later_points(
    stage: &Stage,
    round: &BuiltRound,
    first: &[SpawnPoint],
) -> Vec<SpawnPoint> {
    // The same missions want them ashore again (Home & Harbor).
    if !stage.any(|l| l.force_respawn_inside_outpost) {
        return first.to_vec();
    }
    { round.level.start_outpost_record() }
        .filter(|_| stage.outpost_level && !stage.hostile)
        .map(|r| outpost_crew_points(&round.sim, &round.records, r))
        .unwrap_or_default()
}

/// The members of the crew list, with what each was doing.
pub(super) fn crew(
    content: &RoundContent,
    stage: &Stage,
    round: &mut BuiltRound,
    points: &[SpawnPoint],
    variants: &[(i32, i32)],
    reader: &OrderReader,
) {
    let Some(session) = &mut round.session else {
        return;
    };
    let origin = round.records.submarines[stage.main].position;
    let spawned = spawn_crew(
        content,
        session,
        &mut round.sim,
        stage.main,
        origin,
        points,
        variants,
        &mut round.info.issues,
    );
    // What everybody was doing (`save-format.md` §5.9.6).
    reader.restore(&mut round.sim, session, &spawned.records);
    round.info.crew = spawned.crew;
    round.info.controlled = spawned.controlled;
    round.campaign.crew_records = spawned.records;
    round.campaign.item_sources = spawned.sources;
}

/// What waits for the crew to be there: bought ID cards, and pets and others
/// that live on board (round-flow §5.4 steps 2f, 3h). `members` is everybody
/// who plays or belongs to the crew.
pub fn settle_crew(content: &RoundContent, round: &mut BuiltRound, members: &[EntityId]) {
    let main = round.info.main_sub;
    let Some(session) = &mut round.session else {
        return;
    };
    crate::store::campaign::claim_bought_cards(session, &mut round.sim, members, main);
    round.campaign.creatures = campaign::creatures::restore(
        content,
        session,
        &mut round.sim,
        &round.records,
        main,
        members,
        &mut round.campaign.item_sources,
        &mut round.info.issues,
    );
}

/// What a crew older than learned recipes could already make
/// (`submarine-format.md` §8.3 item 1), and the talents: they act once the
/// bodies are complete (`talents/02-trees-and-unlocking.md` §9).
pub(super) fn recipes_and_talents(content: &RoundContent, stage: &Stage, round: &mut BuiltRound) {
    let recipes = abyssal_sim::legacy::unlocked_recipes(&round.records, &content.prefabs);
    let Some(session) = &mut round.session else {
        return;
    };
    if let Some(c) = session.campaign_mut() {
        for r in recipes {
            campaign::talents::learn_recipe(c, r);
        }
    }
    *round.sim.round_talents_mut() =
        campaign::talents::round_facts(&session.map, session.campaign(), stage.main, None);
    for &c in &round.info.crew {
        round.sim.load_talents(c);
    }
}

pub(super) fn start_missions(content: &RoundContent, stage: &mut Stage, round: &mut BuiltRound) {
    let missions = std::mem::take(&mut stage.missions);
    // What they ask of the level is needed afterwards.
    stage.missions.clone_from(&missions);
    let crew_size = Some(stage.crew_size);
    missions::start_with(
        &mut round.view(),
        content,
        missions,
        &stage.encounters,
        crew_size,
    );
    let objects = missions::take_level_objects(&mut round.campaign.missions);
    round.level.keep_objects(objects);
}

/// The event manager starts before the NPCs (`outpost-generation.md` §18.1).
pub(super) fn events(content: &RoundContent, stage: &Stage, round: &mut BuiltRound) {
    let Some(session) = &mut round.session else {
        return;
    };
    let faction = { stage.level.start }
        .and_then(|i| session.map.locations.get(i))
        .and_then(|l| l.faction.clone());
    let reputations = campaign::event_requests::faction_reputations(session, content);
    events_round_start(
        content,
        &mut round.sim,
        &round.records,
        session,
        &round.level,
        stage.outpost_level,
        &stage.level,
    );
    round
        .sim
        .set_npc_rules(true, stage.outpost_level, faction, reputations);
    // The first event update reads the campaign.
    campaign::facts::sync(&mut round.view(), content);
}

/// The people of the outpost, and what became of one of the player's own that
/// was left to itself.
pub(super) fn people(content: &RoundContent, stage: &Stage, round: &mut BuiltRound) {
    if !stage.outpost_level {
        return;
    }
    let BuiltRound {
        session: Some(session),
        records: world,
        sim,
        info,
        level: round_level,
        campaign,
        ..
    } = round
    else {
        return;
    };
    let wanted = stage
        .missions
        .iter()
        .all(|m| m.prefab.level.allow_outpost_npcs);
    let saved_version = session.saved_version();
    let record = round_level.start_outpost_record();
    if wanted
        && let (Some(record), Some(d), Some(start)) = (record, stage.data(), stage.level.start)
        && let Some(loc) = session.map.locations.get_mut(start)
    {
        let known = { loc.outpost.as_ref() }.is_some_and(|o| o.player_owned && !o.dwellers.unknown);
        if known {
            campaign.dwellers = home_harbor::dwellers::spawn(
                content,
                sim,
                world,
                record.submarine,
                &record.module_tags,
                loc,
                &mut session.info_ids,
                crew::SavedFrom {
                    prefabs: &content.prefabs,
                    version: saved_version,
                },
                &mut campaign.item_sources,
                &mut info.issues,
            );
            let named = campaign.dwellers.iter();
            info.npcs = named.map(|d| (d.character, String::new())).collect();
        } else {
            let report = npcs::spawn_outpost_npcs(
                content,
                sim,
                world,
                record,
                &d.seed,
                loc,
                &mut session.info_ids,
                true,
            );
            info.issues.extend(report.issues);
            info.npcs = report.spawned;
        }
    }
    // The player's outpost has been left to itself.
    if stage.team1_outpost
        && let Some(sub) = round_level.start_outpost
        && let Some(o) = { stage.level.start.and_then(|i| session.map.locations.get(i)) }
            .and_then(|l| l.outpost.as_ref())
    {
        let parts = home_harbor::counting::parts_of(sim, round_level, sub);
        let mut rng = sim.unsynced();
        let settings = &content.map.home_harbor.outposts;
        home_harbor::neglect::soil(
            sim,
            world,
            &content.prefabs,
            settings,
            (sub, &parts),
            o.steps_away,
            &mut rng,
        );
        let modules = record.map_or(0, |r| r.modules.len());
        home_harbor::neglect::infest(sim, &parts, modules, o.steps_away, &mut rng);
        sim.set_unsynced(rng);
    }
}

/// The initial supplies.
pub(super) fn supplies(content: &RoundContent, stage: &Stage, round: &mut BuiltRound, alone: bool) {
    let Some(session) = &mut round.session else {
        return;
    };
    let (sim, round_level) = (&mut round.sim, &round.level);
    let mut start = RoundStart::test_mode(stage.main, Arc::clone(&content.item_sets));
    // With a second submarine none is filled any more (§4 step 2).
    start.owned_submarines = session.archive.session.owned_submarines.len().max(1);
    start.mode.campaign = true;
    start.mode.single_player = alone;
    start.level = level::supply_level(&content.map.level, round_level).map(|mut l| {
        if let Some(loc) = &stage.start {
            l.start_outpost_name.clone_from(&loc.display_name);
            l.friendly_outpost = { stage.place(content) }
                .is_some_and(|t| t.outpost_team == OutpostTeam::FriendlyNpc);
            // What is gone from the player's outpost is gone from its save.
            let loaded = round_level.start_outpost_record();
            let loaded = loaded.is_some_and(|o| o.loaded);
            let taken = loc.taken_items.iter().map(|t| TakenItem {
                identifier: t.identifier.clone(),
                original_id: t.original_id,
                container_index: t.container_index,
                module_index: i32::from(t.module_index),
            });
            l.taken_items = (!loaded).then(|| taken.collect());
        }
        l
    });
    start.start_item_set = Some(session.settings().start_item_set.clone());
    sim.round_talents_mut().supplies = start.level.clone().map(|l| (start.mode, l));
    sim.set_outpost_items(outpost_items(content, round_level));
    sim.place_initial_supplies(&start);
    for issue in sim.physics().issues() {
        tracing::warn!("physics: {issue}");
    }
    if let Some(d) = stage.data() {
        let outposts = &round_level.generated_outposts;
        home_harbor::catalogs::arrive(sim, &d.seed, outposts, stage.outpost_level);
    }
    // The goods of the DLC's outpost, before it is noted whose things are.
    if stage.outpost_level {
        home_harbor::counting::arrive(
            sim,
            round_level,
            &mut session.map,
            &content.map,
            &mut session.unsynced,
        );
    }
}

/// Notes which things belong to the outposts, and which were taken from this
/// one before.
pub(super) fn whose_things(
    content: &RoundContent,
    stage: &Stage,
    round: &mut BuiltRound,
    reader: &OrderReader,
) {
    let campaign = &mut round.campaign;
    if !stage.team1_outpost {
        campaign.origins = item_origins(content, &round.sim, &round.records, &round.level);
    }
    if stage.any(|l| l.force_allow_stealing) {
        for o in campaign.origins.values_mut() {
            o.allow_stealing = true;
        }
    }
    // What was taken from here before is still not the crew's.
    if stage.outpost_level
        && let Some(d) = stage.data()
    {
        let is_stolen = campaign::origins::is_stolen;
        campaign.taken_before = campaign::origins::stolen_items(&campaign.item_sources, &d.seed);
        let (root, subs) = (&stage.doc.root, &round.records.submarines);
        reader.visit(root, subs, stage.main, &mut |el, id| {
            if el.is("Item") && is_stolen(el, &d.seed) {
                campaign.taken_before.insert(id);
            }
        });
    }
}

/// What the player finds at the outpost (Home & Harbor).
pub(super) fn at_the_outpost(content: &RoundContent, stage: &Stage, round: &mut BuiltRound) {
    if !stage.outpost_level {
        return;
    }
    home_harbor::animals::arrive(&mut round.view(), content);
    if stage.team1_outpost && round.campaign.dwellers.is_empty() {
        home_harbor::dwellers::convert(&mut round.view(), content);
    }
    home_harbor::counting::settle(&mut round.view(), content);
    home_harbor::counting::start_events(&mut round.view(), &content.map);
}

/// What the exchanged items come with, on the server of a multiplayer
/// campaign: made now, so that clients hear of it
/// (`net-campaign.md` §13.3).
pub(super) fn put_in(stage: &Stage, round: &mut BuiltRound) {
    let Some(sub) = round.records.submarines.get(stage.main) else {
        return;
    };
    if stage.supplies.is_empty() {
        return;
    }
    let ids = { stage.doc.root.children.iter() }.map(|e| {
        let id = e.attr("ID")?;
        id.trim().parse::<i64>().ok()
    });
    let Ok(remap) = abyssal_sim::ids::IdRemap::new(ids, sub.id_offset) else {
        return;
    };
    for supply in &stage.supplies {
        let into = remap.get(supply.into);
        for item in &supply.items {
            if round.sim.spawn_item_in_container(into, 0, item).is_none() {
                tracing::warn!("cannot put \"{item}\" into the exchanged item {}", into.0);
            }
        }
    }
}
