// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The start of a campaign round on a staging world: for one player, for the
//! server of a multiplayer campaign and for its clients.
//!
//! Rules: `docs/specs/round-flow.md` §5; `docs/specs/net-campaign.md` §13.3
//! (what both sides build alike and in which order, what only the server
//! makes); `docs/specs/outpost-generation.md` §16.2–§18; ADR 0034 §6.
//!
//! [`lay_out`] is the part that everybody has: the submarine, the level and
//! the simulation of what was loaded. What lives in it comes afterwards: at
//! once when one plays alone, on the server after the clients' part is
//! complete, and not at all on a client, which is told of it. Those steps are
//! in [`super::campaign_life`].

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::missions::prefab::LevelEffects;
use abyssal_core::random::MtRandom;
use abyssal_formats::sub_info::SubInfo;
use abyssal_sim::outpost::dock::Placement;
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::crew::chatter::ChatterPlace;
use abyssal_sim::sim::info::{SpawnPoint, SyncedRng};
use abyssal_sim::submarine::LinkedSubRules;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

use super::campaign_life::{
    at_the_outpost, cargo, crew, crew_points, events, first_save, later_points, people, put_in,
    recipes_and_talents, repairs, settle_crew, start_missions, supplies, whose_things,
};
use super::campaign_plan::CampaignPlan;
use super::multiplayer::{MultiplayerRound, Side, check_value};
use super::{
    BuiltRound, InitialLevel, RoundContent, RoundInfo, campaign_rules, data, docking_refusal,
    faction_hostile, level, level_error, level_location, npcs, outpost, outpost_subs,
    secure_outposts, unnamed_sub_name,
};
use crate::campaign::orders::OrderReader;
use crate::campaign::round_state::{CREW_DEAD_DELAY, Message};
use crate::campaign::{self, CampaignRole, CampaignRound, RoundNotice};
use crate::flow::{BuildError, BuildStage, JobContext, RoundMode};
use crate::home_harbor;
use crate::map::content::{LocationTypeDef, OutpostTeam};
use crate::map::missions::Mission;
use crate::map::{LevelData, Location};
use crate::missions::encounter::Loaded;
use crate::missions::{self, RoundMission};
use crate::services::refit;
use crate::services::refit::document::{Supplies, Supply};
use crate::session::GameSession;

/// How often a server builds a round until the shuttle's ids follow those of
/// the missions.
const ATTEMPTS: usize = 3;

/// A round of a multiplayer campaign, as one side builds it.
#[derive(Debug, Clone)]
pub struct NetCampaign {
    /// Which side this is.
    pub side: Side,
    /// The seed of the synced random stream.
    pub seed: i32,
    /// The respawn shuttle file, if one is used. At an outpost there is none.
    pub shuttle: Option<PathBuf>,
    /// The last id of what the server's missions brought (a client knows it
    /// from the finalize message).
    pub mission_ids: Option<EntityId>,
    /// How many play; only the server needs it.
    pub players: usize,
}

/// What the parts of building a round need to know of it.
pub(super) struct Stage {
    pub(super) level: InitialLevel,
    pub(super) outpost_level: bool,
    /// The locations as they were when the round began.
    pub(super) start: Option<Location>,
    pub(super) end: Option<Location>,
    /// The faction of the place does not like the crew.
    pub(super) hostile: bool,
    /// Why the outpost does not let the submarine dock.
    pub(super) refusal: Option<String>,
    pub(super) team1_outpost: bool,
    pub(super) main: usize,
    /// The document of the submarine.
    pub(super) doc: Document,
    pub(super) crew_size: [i32; 2],
    pub(super) missions: Vec<Mission>,
    pub(super) encounters: Vec<Option<Loaded>>,
    pub(super) shuttle: Option<usize>,
    /// What still has to be put into exchanged items.
    pub(super) supplies: Vec<Supply>,
}

impl Stage {
    pub(super) fn data(&self) -> Option<&LevelData> {
        self.level.data.as_ref()
    }

    /// The type of the location the round starts at.
    pub(super) fn place<'a>(&self, content: &'a RoundContent) -> Option<&'a LocationTypeDef> {
        type_of(content, self.start.as_ref())
    }

    /// Some mission has this effect on the round.
    pub(super) fn any(&self, effect: fn(&LevelEffects) -> bool) -> bool {
        self.missions.iter().any(|m| effect(&m.prefab.level))
    }
}

fn type_of<'a>(content: &'a RoundContent, place: Option<&Location>) -> Option<&'a LocationTypeDef> {
    place.and_then(|l| content.map.location_type(&l.location_type))
}

/// The campaign round start (round-flow §5) on a staging world, for one
/// player.
pub fn start_campaign_round(
    content: &RoundContent,
    session: GameSession,
    cx: &JobContext,
) -> Result<BuiltRound, BuildError> {
    // §5.1 steps 1–3: the staging world starts empty; nothing to unload.
    cx.stage(BuildStage::Unloading)?;
    cx.stage(BuildStage::Missions)?;
    let plan = CampaignPlan::new(content, session);
    let (mut stage, mut round) = lay_out(content, plan, None, cx)?;
    // §5.4: the game mode start.
    cx.stage(BuildStage::ModeStart)?;
    cargo(&stage, &mut round);
    repairs(&stage, &mut round);
    let variants = first_save(content, &mut round);
    // Step 3e: the crew (§5.3).
    cx.stage(BuildStage::Crew)?;
    let points = crew_points(content, &stage, &round);
    let reader = OrderReader::new(&stage.doc.root, &round.records.submarines, stage.main);
    crew(content, &stage, &mut round, &points, &variants, &reader);
    let members = round.info.crew.clone();
    settle_crew(content, &mut round, &members);
    recipes_and_talents(content, &stage, &mut round);
    // §5.2 steps 6–10: the missions start before the event manager.
    start_missions(content, &mut stage, &mut round);
    // §5.2 step 11: outpost NPCs (`outpost-generation.md` §18), then the
    // initial supplies.
    cx.stage(BuildStage::Npcs)?;
    events(content, &stage, &mut round);
    people(content, &stage, &mut round);
    level::populate(content, &mut round.sim, &round.records, &round.level);
    cx.stage(BuildStage::Supplies)?;
    supplies(content, &stage, &mut round, true);
    whose_things(content, &stage, &mut round, &reader);
    // The trees of the modules it was made of are not needed again.
    content.outposts.pack();
    at_the_outpost(content, &stage, &mut round);
    Ok(round)
}

/// What came of building a round once.
enum Attempt {
    Done(Box<MultiplayerRound>),
    /// The missions' ids end here, not where the shuttle left room.
    Again(Option<EntityId>),
}

/// Builds a round of a multiplayer campaign on a staging world. On a server
/// `shared` sees the simulation when it holds what every client builds for
/// itself or is told with the missions; what comes after that the clients
/// must be told.
pub fn build_campaign_round(
    content: &RoundContent,
    plan: CampaignPlan,
    net: &NetCampaign,
    cx: &JobContext,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<MultiplayerRound, BuildError> {
    // As in the lobby's rounds: the shuttle's ids follow those of what the
    // missions brought, which the server sees only when they have started.
    let may_repeat = net.side == Side::Server
        && net.shuttle.is_some()
        && !plan.is_outpost()
        && !plan.missions.is_empty();
    let mut last = net.mission_ids;
    let mut plan = Some(plan);
    for _ in 0..ATTEMPTS {
        let this = if may_repeat {
            plan.clone()
        } else {
            plan.take()
        };
        let Some(this) = this else { break };
        let net = NetCampaign {
            mission_ids: last,
            ..net.clone()
        };
        match build_once(content, this, &net, cx, shared)? {
            Attempt::Done(round) => return Ok(*round),
            Attempt::Again(ids) => {
                tracing::debug!("the missions' ids end at {ids:?}, not at {last:?}");
                last = ids;
            }
        }
    }
    Err(data("the missions bring something else every time"))
}

fn build_once(
    content: &RoundContent,
    plan: CampaignPlan,
    net: &NetCampaign,
    cx: &JobContext,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<Attempt, BuildError> {
    let (mut stage, mut round) = lay_out(content, plan, Some(net), cx)?;
    cx.stage(BuildStage::ModeStart)?;
    repairs(&stage, &mut round);
    recipes_and_talents(content, &stage, &mut round);
    level::populate_shared(content, &mut round.sim, &round.level);
    let reader = OrderReader::new(&stage.doc.root, &round.records.submarines, stage.main);
    let [mut points, mut later] = <[Vec<SpawnPoint>; 2]>::default();
    match net.side {
        Side::Client => {
            // It shows what the server tells of its events.
            super::lobby_events::give_content(content, &mut round.sim);
            let missions = std::mem::take(&mut stage.missions);
            round.campaign.missions.list = missions.into_iter().map(RoundMission::new).collect();
            level::find_beacon(&mut round.sim, &round.level);
            missions::told::prepare(
                &mut round.view(),
                content,
                &stage.encounters,
                stage.crew_size,
            );
        }
        Side::Server => {
            start_missions(content, &mut stage, &mut round);
            let last = missions::last_id(&round.sim, &round.campaign.missions);
            if stage.shuttle.is_some() && last != net.mission_ids {
                return Ok(Attempt::Again(last));
            }
            shared(&round.sim);
            cx.stage(BuildStage::Npcs)?;
            events(content, &stage, &mut round);
            cargo(&stage, &mut round);
            put_in(&stage, &mut round);
            people(content, &stage, &mut round);
            super::corpses::spawn_corpses(content, &mut round.sim, &round.records, &round.level);
            level::populate_beacon(&mut round.sim, &round.level);
            cx.stage(BuildStage::Supplies)?;
            supplies(content, &stage, &mut round, false);
            cx.stage(BuildStage::Crew)?;
            points = crew_points(content, &stage, &round);
            later = later_points(&stage, &round, &points);
            crew(content, &stage, &mut round, &points, &[], &reader);
            for &c in &round.info.crew {
                round.sim.load_talents(c);
            }
            // Nobody sits at this machine.
            round.sim.set_controlled(None);
            round.info.controlled = None;
            whose_things(content, &stage, &mut round, &reader);
            at_the_outpost(content, &stage, &mut round);
        }
    }
    content.outposts.pack();
    Ok(Attempt::Done(Box::new(MultiplayerRound {
        round,
        shuttle: stage.shuttle,
        crew_points: points,
        later_points: later,
        rivals: super::duel::Rivals::default(),
        exchanges: super::exchange::Exchanges::default(),
        sub_check: check_value(&stage.doc.root),
        saved_ids: Some(reader),
    })))
}

/// The submarine, the level and the simulation of what was loaded, up to the
/// start of the game mode (§5.1, §5.2).
#[allow(clippy::too_many_lines)] // One list of steps whose order fixes the ids.
fn lay_out(
    content: &RoundContent,
    plan: CampaignPlan,
    net: Option<&NetCampaign>,
    cx: &JobContext,
) -> Result<(Stage, BuiltRound), BuildError> {
    let outpost_level = plan.is_outpost();
    let CampaignPlan {
        mut session,
        level,
        missions,
    } = plan;
    let mut issues: Vec<String> = Vec::new();
    let level_data = level.data.as_ref();
    let mission_flag = |f: fn(&LevelEffects) -> bool| missions.iter().any(|m| f(&m.prefab.level));
    // The first mission that asks for an outpost of its own
    // (`outpost-generation.md` §3.2 item 1).
    let mission_outpost_params = missions
        .iter()
        .map(|m| m.prefab.level.force_outpost_params.clone())
        .find(|p| !p.is_empty())
        .filter(|p| content.outposts.params_by_id(p).is_some());
    let (wrecks, beacon) = missions::level_requests(content, &missions, level_data);
    // Step 5: the main sub from the current sub document, with what the
    // crew bought for it (`upgrades.md` §13.3).
    cx.stage(BuildStage::Submarine)?;
    let place = if net.is_some() {
        Supplies::Later
    } else {
        Supplies::InDocument
    };
    let supplies = refit::start_round(&mut session, content, outpost_level, place, &mut issues);
    let entry = session
        .current_sub()
        .ok_or_else(|| data("the session has no current submarine document"))?;
    let path = PathBuf::from(&entry.entry_name);
    let doc =
        abyssal_formats::sub_file::parse_submarine_bytes(&path, &entry.data, true).map_err(data)?;
    if doc.root.children.is_empty() {
        return Err(data("the current submarine document is empty"));
    }
    let crew_size = SubInfo::from_root(&path, &doc.root).crew_size;
    let mut world = World::new();
    world.save_version = Some(session.saved_version());
    // Shuttles left behind in another level stay there.
    world.linked_rules = LinkedSubRules {
        level_seed: level_data.map(|d| d.seed.clone()),
        mirrored_width: level_data
            .filter(|_| level.mirror)
            .map(|d| d.size[0] as f32),
        restore: session
            .campaign()
            .is_some_and(|c| c.purchased_lost_shuttles),
    };
    let main = world
        .load_submarine(&doc.root, &content.prefabs, [0.0, 0.0])
        .map_err(data)?;
    world.linked_rules = Default::default();
    // Submarines of missions come before the level (`missions.md` §7.9).
    let encounters = missions::encounter::load(
        content,
        &missions,
        &session.map,
        level_data,
        level.end,
        &mut world,
    );
    // Step 7: the level, with the current location as start and the
    // selected one as end (`campaign-map.md` §5.4).
    cx.stage(BuildStage::Level)?;
    let mut synced = match net {
        Some(net) => MtRandom::new(net.seed).map_err(data)?,
        None => session.synced.clone(),
    };
    let at = |l: Option<usize>| l.and_then(|i| session.map.locations.get(i)).cloned();
    let (start, end) = (at(level.start), at(level.end));
    let location_type = type_of(content, start.as_ref());
    let hostile = level
        .start
        .is_some_and(|l| faction_hostile(&session, &content.map, l));
    let refusal = level
        .start
        .filter(|_| outpost_level)
        .and_then(|l| docking_refusal(content, &session.map, l, hostile));
    let unnamed = unnamed_sub_name(content);
    let mode = match net {
        Some(_) => outpost::MULTIPLAYER_CAMPAIGN,
        None => outpost::SINGLE_PLAYER_CAMPAIGN,
    };
    let round_level = match level_data {
        Some(d) => {
            let gen_data = level::generation_data(&content.map.level, d).map_err(level_error)?;
            let input = level::LevelInput {
                level_content: &content.map.level,
                prefabs: &content.prefabs,
                outposts: &content.outposts,
                level_objects: content.level_objects.as_deref(),
                unnamed_sub_name: &unnamed,
                data: &gen_data,
                forced_outpost_params: mission_outpost_params
                    .or_else(|| d.forced_outpost_params.clone()),
                mirror: level.mirror,
                main_sub: Some(main),
                rival: None,
                duel: false,
                outpost_choice: None,
                start: start.as_ref().map(|l| level_location(content, l, d)),
                end: end.as_ref().map(|l| level_location(content, l, d)),
                campaign: true,
                start_outpost_allowed: true,
                requires_cave: mission_flag(|l| l.require_cave),
                requires_ruin: mission_flag(|l| l.require_ruin),
                wrecks,
                beacon,
                game_mode: Some(mode.to_owned()),
                // §16.2 step 4.
                dock: outpost_level && refusal.is_none(),
                cancel: Some(cx.cancel_flag()),
            };
            level::build_round_level(&input, &mut world, &mut synced).map_err(level_error)?
        }
        None => level::level_less(None),
    };
    cx.stage(BuildStage::Outposts)?;
    let shuttle = match net.filter(|_| !outpost_level) {
        Some(net) => load_shuttle(content, net, &mut world, &round_level)?,
        None => None,
    };
    let team1_outpost = location_type.is_some_and(|t| t.outpost_team == OutpostTeam::Team1);
    let mut stage = Stage {
        outpost_level,
        start,
        end,
        hostile,
        refusal,
        team1_outpost,
        main,
        doc,
        crew_size,
        missions,
        encounters,
        shuttle,
        supplies,
        level,
    };
    seen_on_the_way(&stage, &mut session, &round_level);
    for sub in &world.submarines {
        for issue in &sub.issues {
            tracing::warn!("{}: {issue}", sub.name);
        }
    }
    let (sim, level_issues) = open(
        content,
        &stage,
        &mut session,
        &world,
        &round_level,
        synced,
        net,
    );
    issues.extend(level_issues);
    let info = RoundInfo {
        main_sub: main,
        sub_name: world.submarines[main].name.clone(),
        level_params: round_level.generation_params.clone(),
        // §5.2 step 3: the main sub was placed by the level (§16.2).
        friendly_outpost: outpost_level
            && round_level.start_outpost.is_some()
            && location_type.is_some_and(|t| t.friendly_outpost())
            && !hostile,
        location_name: stage.start.as_ref().map(|l| l.display_name.clone()),
        placement: round_level.placement.as_ref().map(|p| format!("{p:?}")),
        issues,
        ..RoundInfo::default()
    };
    let mut round = BuiltRound {
        mode: RoundMode::Campaign,
        campaign: campaign_state(content, &mut stage, &mut session, &round_level),
        info,
        session: Some(session),
        records: world,
        sim,
        level: round_level,
    };
    if let Some(net) = net {
        round.campaign.players = net.players;
        round.campaign.role = match net.side {
            Side::Server => CampaignRole::Server,
            Side::Client => CampaignRole::Client,
        };
    }
    Ok((stage, round))
}

/// The respawn shuttle: loaded after the level and what the missions bring,
/// it waits above the level.
fn load_shuttle(
    content: &RoundContent,
    net: &NetCampaign,
    world: &mut World,
    round_level: &level::RoundLevel,
) -> Result<Option<usize>, BuildError> {
    let Some(path) = &net.shuttle else {
        return Ok(None);
    };
    if let Some(last) = net.mission_ids {
        world.ids.leave_room(last);
    }
    let doc = abyssal_formats::sub_file::read_submarine_file(path).map_err(data)?;
    let level = round_level.level.as_ref();
    let above = level.map_or([0.0, 0.0], |l| [l.start.x as f32, l.height as f32]);
    world
        .load_submarine(&doc.root, &content.prefabs, above)
        .map(Some)
        .map_err(data)
}

/// What the map learns from the level that was just generated.
fn seen_on_the_way(stage: &Stage, session: &mut GameSession, round_level: &level::RoundLevel) {
    for o in &mut session.map.locations {
        if let Some(o) = &mut o.outpost {
            o.just_left = false;
        }
    }
    for (place, sub) in [
        (stage.level.start, round_level.start_outpost),
        (stage.level.end, round_level.end_outpost),
    ] {
        let made = round_level
            .generated_outposts
            .iter()
            .find(|o| Some(o.submarine) == sub && !o.modules.is_empty());
        if let (Some(place), Some(made)) = (place, made) {
            home_harbor::ownership::seen(&mut session.map, place, made.loaded);
            if made.loaded
                && stage.outpost_level
                && let Some(o) = &mut session.map.locations[place].outpost
            {
                home_harbor::orders::done(o, &made.gaps);
            }
        }
    }
    // A station that found no place is gone from the level data
    // (`level-ruins-wrecks.md` §7.1 step 7).
    if round_level
        .level
        .as_ref()
        .is_some_and(|l| l.contents.beacon_failed)
        && let Some(d) = stage.data()
    {
        let own = session
            .map
            .connections
            .iter_mut()
            .filter_map(|c| c.level.as_mut())
            .filter(|l| l.seed == d.seed);
        for l in own.chain(session.round_level.as_mut()) {
            l.has_beacon_station = false;
        }
    }
}

/// The simulation of the staging world: buoyancy and drag always apply
/// (`physics.md` §6.4.1); the interiors' hidden positions lie above the level
/// (`submarine-format.md` §5 step 3).
fn open(
    content: &RoundContent,
    stage: &Stage,
    session: &mut GameSession,
    world: &World,
    round_level: &level::RoundLevel,
    synced: MtRandom,
    net: Option<&NetCampaign>,
) -> (Simulation, Vec<String>) {
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    options.physics.level_height = round_level.level.as_ref().map_or(0.0, |l| l.height as f32);
    let (mut sim, issues) = level::build_simulation(world, &content.prefabs, options, round_level);
    // A campaign round has a game session (`physics.md` §6.7.8,
    // `wall-damage.md` §4.5).
    sim.set_round_rules(abyssal_sim::sim::level::RoundRules {
        session: true,
        test_mode: false,
    });
    sim.set_multiplayer(net.is_some());
    let difficulty = stage.data().map(|d| d.difficulty);
    sim.set_campaign_rules(campaign_rules(&session.settings(), difficulty));
    // The session's streams move into the round (ADR 0021 §4 rule 3).
    sim.world_mut()
        .insert_resource(Unsynced(session.unsynced.clone()));
    sim.world_mut().insert_resource(SyncedRng(synced));
    // End of level generation: every outpost powers up
    // (`outpost-generation.md` §17).
    for sub in outpost_subs(round_level) {
        let report = sim.power_up_outpost(sub);
        tracing::debug!(
            "outpost {sub} powered up: {} reactors, {} powered items",
            report.reactors,
            report.items
        );
    }
    if let Some(p) = &session.home_harbor {
        sim.start_makers(p.last_id, session.map.world_step_count, stage.team1_outpost);
    }
    // Whose the outposts are comes from the types of their locations; what
    // else was generated belongs to the one of the start.
    let end_type = type_of(content, stage.end.as_ref());
    for sub in outpost_subs(round_level) {
        let ty = if Some(sub) == round_level.end_outpost {
            end_type
        } else {
            stage.place(content)
        };
        if let Some(t) = ty {
            sim.set_outpost_team(sub, t.outpost_team.into());
        }
    }
    match round_level.start_outpost.filter(|_| stage.team1_outpost) {
        Some(own) if stage.outpost_level => sim.hand_over_outpost(own, &content.prefabs),
        _ => secure_outposts(&mut sim, &content.outposts, round_level),
    }
    if !matches!(round_level.placement, Some(Placement::Docked(..))) {
        for sub in 0..world.submarines.len() {
            sim.neutralize_ballast(sub);
        }
        // `outpost-generation.md` §16.2 steps 4–6.
        sim.enable_maintain_position(stage.main);
    }
    if let (Some(shuttle), Some(level)) = (stage.shuttle, round_level.level.as_ref()) {
        sim.neutralize_ballast(shuttle);
        sim.enable_maintain_position(shuttle);
        let borders = sim.physics().submarine_borders(shuttle);
        let above = level.height as f32 + borders.map_or(0.0, |b| b.h as f32);
        sim.prepare_shuttle(shuttle, [level.start.x as f32, above]);
    }
    // A friendly outpost level stops spontaneous wear of every item
    // (`repair.md` §4.1); reputation does not matter here.
    let friendly = stage.place(content).is_some_and(|t| {
        matches!(
            t.outpost_team,
            OutpostTeam::FriendlyNpc | OutpostTeam::Team1
        )
    });
    let mut repair = sim.repair_config();
    repair.friendly_outpost = stage.outpost_level && friendly;
    sim.set_repair_config(repair);
    sim.set_crew_content(Arc::clone(&content.crew), true, false);
    if net.is_none_or(|n| n.side == Side::Server) {
        chatter(content, stage, session, &mut sim);
    }
    if net.is_some_and(|n| n.side == Side::Server) {
        let language = content.texts.current.language();
        sim.set_conversations(content.crew.conversations.of(language));
    }
    (sim, issues)
}

/// The crew and the outpost's people talk (`ai-human.md` §17.2).
fn chatter(content: &RoundContent, stage: &Stage, session: &GameSession, sim: &mut Simulation) {
    let map = &session.map;
    let location = { map.current_location }.and_then(|i| map.locations.get(i));
    let population_low = { location.zip(stage.place(content)) }.is_some_and(|(l, t)| {
        npcs::Population {
            replace_after: t.replace_killed_characters_after,
            threshold: t.insufficient_population_threshold,
        }
        .below_threshold(l)
    });
    sim.allow_chatter(ChatterPlace {
        location_type: location.map_or_else(String::new, |l| l.location_type.clone()),
        population_low,
        radiated: location
            .into_iter()
            .chain(stage.end.as_ref())
            .any(|l| l.is_radiated(map.radiation.as_ref())),
        end_biome: is_end_biome(content, stage),
    });
}

fn is_end_biome(content: &RoundContent, stage: &Stage) -> bool {
    { stage.data() }
        .and_then(|d| content.map.level.biome(&d.biome))
        .is_some_and(|b| b.is_end_biome)
}

/// The campaign state of the round (round-flow §5.4 step 1 snapshot,
/// `reputation.md` §4.3 origins, §6).
fn campaign_state(
    content: &RoundContent,
    stage: &mut Stage,
    session: &mut GameSession,
    round_level: &level::RoundLevel,
) -> CampaignRound {
    let mut campaign = CampaignRound {
        level: campaign::transition::LoadedLevel {
            data: stage.level.data.clone(),
            start: stage.level.start,
            end: stage.level.end,
            has_start_outpost: round_level.start_outpost.is_some(),
            has_end_outpost: round_level.end_outpost.is_some(),
        },
        mirror: stage.level.mirror,
        end_biome: is_end_biome(content, stage),
        team1_outpost: stage.team1_outpost,
        reputation_start: { session.campaign() }
            .map(|c| campaign::reputation::snapshot(c, &content.map))
            .unwrap_or_default(),
        crew_dead_timer: CREW_DEAD_DELAY,
        summary: session.pending_summary.take(),
        ..Default::default()
    };
    let mut tell = |text: String| {
        let header = String::new();
        let message = Message { header, text };
        campaign.notices.push(RoundNotice::Message(message));
    };
    if let Some(text) = stage.refusal.take() {
        tell(text);
    }
    if std::mem::take(&mut session.items_relocated)
        && let Some(text) = content.texts.lookup("itemrelocated")
    {
        tell(text);
    }
    campaign
}
