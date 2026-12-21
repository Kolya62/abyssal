// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Starting a round: the initial level's data, the main submarine, the
//! outpost and the docking, the game mode start with the on-load save, the
//! crew spawn and the initial supplies, all on a staging world that the
//! round flow installs (ADR 0021 §3–§5).
//!
//! Rules: `docs/specs/round-flow.md` §4, §5 (§5.1–§5.5), §14.1;
//! `docs/specs/outpost-generation.md` §3.1, §16.2; `docs/specs/character-info.md`
//! §10.3–§10.4; `docs/specs/save-format.md` §8.1 trigger 1.
//!
//! Not yet (hooks): round missions (§5.1 step 4, §5.2 steps 6–10), the
//! event manager's round start, outpost NPCs (§5.2 step 11), creatures from
//! the save (§5.4), purchased items, upgrades and services (§5.4 steps 2,
//! 3a–3b), the round summary record (§5.5 step 2). The level is generated
//! by [`level`] (`level-generation.md`).

pub mod crew;
pub mod level;
pub mod outpost;
pub mod test_round;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::campaign::CampaignPresets;
use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::crew::StartItemSet;
use abyssal_content::jobs::{CrewContent, Team};
use abyssal_content::level_objects::LevelObjectPrefabs;
use abyssal_content::outposts::OutpostContent;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::MtRandom;
use abyssal_l10n::TextStore;
use abyssal_sim::outpost::dock::Placement;
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::info::SyncedRng;
use abyssal_sim::sim::info::crew::{SpawnPoint, select_crew_points};
use abyssal_sim::sim::supplies::RoundStart;
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};

use crate::flow::{BuildError, BuildStage, JobContext, RoundBuilder, RoundMode, SaveRequest};
use crate::map::{CampaignMap, LevelData, Location, MapContent};
use crate::session::{GameSession, NewCampaignSetup, unix_now};

pub use level::{RoundLevel, RoundLevelError};
pub use test_round::{SuppliesRules, TestLevel, TestSetup};

/// Texts the round builder needs (location names, job names).
#[derive(Debug)]
pub struct RoundTexts {
    /// English texts (name pools, `campaign-map.md` §3.5).
    pub english: TextStore,
    /// Texts of the current language.
    pub current: TextStore,
}

/// The shared, read-only content a round build reads (ADR 0021 §4: `Arc`s
/// of the content registries).
#[derive(Debug, Clone)]
pub struct RoundContent {
    /// Structure and item prefabs.
    pub prefabs: Arc<MapPrefabs>,
    /// Character prefabs.
    pub characters: Arc<CharacterPrefabs>,
    /// Jobs, names, traits, skill settings.
    pub crew: Arc<CrewContent>,
    /// Outpost modules, parameters and location types.
    pub outposts: Arc<OutpostContent>,
    /// Campaign map content.
    pub map: Arc<MapContent>,
    /// Start item sets (initial supplies).
    pub item_sets: Arc<Vec<StartItemSet>>,
    /// Campaign presets and definitions (`Data/campaignsettings.xml`).
    pub presets: Arc<CampaignPresets>,
    /// Texts.
    pub texts: Arc<RoundTexts>,
    /// `selectedcontentpackagenames` of new saves (`save-format.md` §5.1).
    pub content_packages: Vec<String>,
    /// Level object prefabs (`level-objects.md`); `None`: levels get no
    /// objects (reported by generation).
    pub level_objects: Option<Arc<LevelObjectPrefabs>>,
}

/// What the client needs to know about a built round besides its world.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoundInfo {
    /// The main submarine's index in the records.
    pub main_sub: usize,
    /// The crew in crew order.
    pub crew: Vec<EntityId>,
    /// The character the player controls at start.
    pub controlled: Option<EntityId>,
    /// The main sub's name.
    pub sub_name: String,
    /// The main sub's file (test mode).
    pub sub_path: Option<PathBuf>,
    /// The level generation parameter set for the backdrop (`None` =
    /// random, the test mode's rule).
    pub level_params: Option<String>,
    /// The round is in a friendly outpost level (pause-menu Save and Quit,
    /// round-flow §14).
    pub friendly_outpost: bool,
    /// The current location's display name.
    pub location_name: Option<String>,
    /// How the sub was placed at the outpost.
    pub placement: Option<String>,
    /// Problems found while building (also logged).
    pub issues: Vec<String>,
}

/// A built round: the staging world and, in a campaign, the session.
pub struct BuiltRound {
    /// Campaign or test.
    pub mode: RoundMode,
    /// The session (campaign rounds).
    pub session: Option<GameSession>,
    /// The loaded map entities (the client builds its scene from them).
    pub records: World,
    /// The simulation.
    pub sim: Simulation,
    /// Client data.
    pub info: RoundInfo,
    /// The round's level (empty in a level-less round).
    pub level: RoundLevel,
}

impl std::fmt::Debug for BuiltRound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuiltRound")
            .field("mode", &self.mode)
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// The real round builder of the flow.
#[derive(Debug, Clone)]
pub struct RoundBuilderImpl {
    content: Arc<RoundContent>,
}

impl RoundBuilderImpl {
    /// A builder over shared content.
    pub fn new(content: Arc<RoundContent>) -> Self {
        Self { content }
    }

    /// The content.
    pub fn content(&self) -> &Arc<RoundContent> {
        &self.content
    }
}

impl RoundBuilder for RoundBuilderImpl {
    type NewCampaign = NewCampaignSetup;
    type Test = TestSetup;
    type Session = GameSession;
    type Round = BuiltRound;

    fn new_campaign(
        &self,
        setup: NewCampaignSetup,
        unsynced_seed: u32,
        _cx: &JobContext,
    ) -> Result<GameSession, BuildError> {
        GameSession::new_campaign(setup, &self.content, unsynced_seed)
    }

    fn load_save(
        &self,
        load: &Path,
        save: &Path,
        unsynced_seed: u32,
        _cx: &JobContext,
    ) -> Result<GameSession, BuildError> {
        GameSession::load(load, save, &self.content, unsynced_seed)
    }

    fn start_round(&self, session: GameSession, cx: &JobContext) -> Result<BuiltRound, BuildError> {
        start_campaign_round(&self.content, session, cx)
    }

    fn start_test(&self, setup: TestSetup, cx: &JobContext) -> Result<BuiltRound, BuildError> {
        test_round::build_test_round(&self.content, setup, cx)
    }

    fn paths(&self, round: &BuiltRound) -> Option<(PathBuf, PathBuf)> {
        round
            .session
            .as_ref()
            .map(|s| (s.load_path.clone(), s.save_path.clone()))
    }

    fn capture_save(&self, round: &mut BuiltRound) -> Result<Option<SaveRequest>, BuildError> {
        let Some(session) = round.session.as_mut() else {
            return Ok(None);
        };
        // Store stock and rebuilds before the save (`store.md` §7.1, §11).
        crate::store::campaign::save_and_quit(session, &self.content, round.info.friendly_outpost);
        capture_save_and_quit(&self.content, session, &round.sim);
        Ok(Some(session.save_request(false)))
    }
}

fn data(e: impl std::fmt::Display) -> BuildError {
    BuildError::Data(e.to_string())
}

/// The initial level's data and mirror flag (round-flow §4 step 1).
#[derive(Debug, Clone, PartialEq)]
pub struct InitialLevel {
    /// The level data (the selected connection's, else the current
    /// location's).
    pub data: Option<LevelData>,
    /// The mirror flag.
    pub mirror: bool,
    /// The current (start) location.
    pub start: Option<usize>,
    /// The other end of the selected connection.
    pub end: Option<usize>,
}

/// Round-flow §4 step 1.
pub fn initial_level(map: &CampaignMap) -> InitialLevel {
    let current = map.current_location;
    match map.selected_connection.and_then(|c| map.connections.get(c)) {
        Some(c) => InitialLevel {
            data: c.level.clone(),
            mirror: current != Some(c.locations[0]),
            start: current,
            end: current.map(|l| c.other(l)),
        },
        None => InitialLevel {
            data: current
                .and_then(|i| map.locations.get(i))
                .and_then(|l| l.level.clone()),
            mirror: true,
            start: current,
            end: None,
        },
    }
}

/// The campaign round start (round-flow §5) on a staging world.
pub fn start_campaign_round(
    content: &RoundContent,
    mut session: GameSession,
    cx: &JobContext,
) -> Result<BuiltRound, BuildError> {
    let mut issues: Vec<String> = Vec::new();
    // §5.1 step 1–3: the staging world starts empty; nothing to unload.
    cx.stage(BuildStage::Unloading)?;
    let level = initial_level(&session.map);
    let level_data = level.data.clone();
    let outpost_level = level_data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::content::LevelType::Outpost);
    // Step 4: round missions (hook).
    cx.stage(BuildStage::Missions)?;
    // Step 5: the main sub from the current sub document.
    cx.stage(BuildStage::Submarine)?;
    let entry = session
        .current_sub()
        .ok_or_else(|| data("the session has no current submarine document"))?;
    let path = PathBuf::from(&entry.entry_name);
    let doc =
        abyssal_formats::sub_file::parse_submarine_bytes(&path, &entry.data, true).map_err(data)?;
    if doc.root.children.is_empty() {
        return Err(data("the current submarine document is empty"));
    }
    let mut world = World::new();
    let main = world
        .load_submarine(&doc.root, &content.prefabs, [0.0, 0.0])
        .map_err(data)?;
    // Step 7: the level, with the current location as start and the
    // selected one as end (`campaign-map.md` §5.4).
    cx.stage(BuildStage::Level)?;
    let mut synced = session.synced.clone();
    let start_location = level
        .start
        .and_then(|i| session.map.locations.get(i))
        .cloned();
    let end_location = level
        .end
        .and_then(|i| session.map.locations.get(i))
        .cloned();
    let location_type = start_location
        .as_ref()
        .and_then(|l| content.map.location_type(&l.location_type));
    let hostile = false; // Reputation is not modelled yet (factions spec).
    let unnamed = unnamed_sub_name(content);
    let round_level = match &level_data {
        Some(d) => {
            let gen_data = level::generation_data(&content.map.level, d).map_err(level_error)?;
            let input = level::LevelInput {
                level_content: &content.map.level,
                prefabs: &content.prefabs,
                outposts: &content.outposts,
                level_objects: content.level_objects.as_deref(),
                unnamed_sub_name: &unnamed,
                data: &gen_data,
                forced_outpost_params: d.forced_outpost_params.clone(),
                mirror: level.mirror,
                main_sub: main,
                start: start_location
                    .as_ref()
                    .map(|l| level_location(content, l, d)),
                end: end_location.as_ref().map(|l| level_location(content, l, d)),
                campaign: true,
                start_outpost_allowed: true,
                game_mode: Some(outpost::SINGLE_PLAYER_CAMPAIGN.to_owned()),
                // §16.2 step 4: docking refusal is not modelled yet (the
                // location types lack the attributes); hostility neither.
                dock: outpost_level && !hostile,
                cancel: Some(cx.cancel_flag()),
            };
            level::build_round_level(&input, &mut world, &mut synced).map_err(level_error)?
        }
        None => level::level_less(None),
    };
    // §5.2 step 3: the main sub was placed by the level (§16.2).
    cx.stage(BuildStage::Outposts)?;
    let start_record = round_level.start_outpost_record().cloned();
    let friendly_outpost = outpost_level
        && round_level.start_outpost.is_some()
        && location_type.is_some_and(|t| t.friendly_outpost())
        && !hostile;
    let placement = round_level.placement.as_ref().map(|p| format!("{p:?}"));
    for sub in &world.submarines {
        for issue in &sub.issues {
            tracing::warn!("{}: {issue}", sub.name);
        }
    }
    // The simulation of the staging world: buoyancy and drag always apply
    // (`physics.md` §6.4.1); the interiors' hidden positions lie above the
    // level (`submarine-format.md` §5 step 3).
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    options.physics.level_height = round_level.level.as_ref().map_or(0.0, |l| l.height as f32);
    let (mut sim, level_issues) =
        level::build_simulation(&world, &content.prefabs, options, &round_level);
    issues.extend(level_issues);
    // A campaign round has a game session (`physics.md` §6.7.8,
    // `wall-damage.md` §4.5).
    sim.set_round_rules(abyssal_sim::sim::level::RoundRules {
        session: true,
        test_mode: false,
    });
    // The session's streams move into the round (ADR 0021 §4 rule 3).
    sim.world_mut()
        .insert_resource(Unsynced(session.unsynced.clone()));
    sim.world_mut().insert_resource(SyncedRng(synced));
    if !matches!(round_level.placement, Some(Placement::Docked(..))) {
        for sub in 0..world.submarines.len() {
            sim.neutralize_ballast(sub);
        }
    }
    sim.set_crew_content(Arc::clone(&content.crew), true, false);
    // §5.4: the game mode start.
    cx.stage(BuildStage::ModeStart)?;
    // Step 3a: purchased items to the main sub (`store.md` §5.6).
    let cargo = crate::store::campaign::deliver_round_cargo(&mut session, &mut sim, main);
    issues.extend(cargo.issues);
    // Step 3c: the on-load save of a new campaign, before the crew spawns.
    let mut on_load_save = None;
    if !session.saved_on_start {
        create_pending_records(content, &mut session, &mut sim);
        session.prepare_for_save(content, unix_now());
        on_load_save = Some(session.save_request(true));
        session.saved_on_start = true;
    }
    if let Some(request) = on_load_save {
        // Written by this job, which owns the session (ADR 0021 §7 table);
        // a failure is a console error and the round continues (§8.5).
        let path = request.path.clone();
        match request.payload.write(&path, true) {
            Ok(_) => tracing::info!("on-load save written: {}", path.display()),
            Err(e) => tracing::error!("on-load save failed: {e}"),
        }
    }
    // Step 3e: the crew (§5.3).
    cx.stage(BuildStage::Crew)?;
    let docked = matches!(round_level.placement, Some(Placement::Docked(..)));
    let outpost_points = start_record
        .as_ref()
        .filter(|r| {
            outpost_level
                && docked
                && !hostile
                && content
                    .outposts
                    .params_by_id(&r.params)
                    .is_some_and(|p| p.spawn_crew_inside_outpost)
        })
        .map(|r| outpost_crew_points(&sim, &world, r))
        .unwrap_or_default();
    let main_origin = world.submarines[main].position;
    let (crew, controlled) = spawn_crew(
        content,
        &mut session,
        &mut sim,
        main,
        main_origin,
        &outpost_points,
        &mut issues,
    );
    // §5.2 step 11: NPCs (hook), then the initial supplies.
    cx.stage(BuildStage::Npcs)?;
    cx.stage(BuildStage::Supplies)?;
    let mut start = RoundStart::test_mode(main, Arc::clone(&content.item_sets));
    start.mode.campaign = true;
    start.start_item_set = Some(session.settings().start_item_set.clone());
    sim.place_initial_supplies(&start);
    for issue in sim.physics().issues() {
        tracing::warn!("physics: {issue}");
    }
    let sub_name = world.submarines[main].name.clone();
    Ok(BuiltRound {
        mode: RoundMode::Campaign,
        info: RoundInfo {
            main_sub: main,
            crew,
            controlled,
            sub_name,
            sub_path: None,
            level_params: round_level.generation_params.clone(),
            friendly_outpost,
            location_name: start_location.map(|l| l.display_name),
            placement,
            issues,
        },
        session: Some(session),
        records: world,
        sim,
        level: round_level,
    })
}

/// The localized `UnspecifiedSubFileName` text (outposts, `outpost-generation.md` §14).
fn unnamed_sub_name(content: &RoundContent) -> String {
    content
        .texts
        .current
        .get_pinned("UnspecifiedSubFileName")
        .or_else(|| content.texts.english.get_pinned("UnspecifiedSubFileName"))
        .map_or_else(String::new, str::to_owned)
}

/// A campaign location as level generation takes it (start or end of the
/// level, `outpost-generation.md` §3.1).
fn level_location(
    content: &RoundContent,
    loc: &Location,
    data: &LevelData,
) -> crate::level::LevelLocation {
    crate::level::LevelLocation {
        location_type: loc.location_type.clone(),
        display_name: Some(loc.display_name.clone()),
        faction: loc.faction.clone(),
        secondary_faction: loc.secondary_faction.clone(),
        difficulty: Some(loc.level.as_ref().map_or(data.difficulty, |l| l.difficulty)),
        // Radiation is not modelled yet (campaign-map.md radiation).
        critically_irradiated: false,
        has_outpost: content
            .map
            .location_type(&loc.location_type)
            .is_some_and(|t| t.has_outpost),
    }
}

/// A level generation error as a build error (cancellation stays one).
fn level_error(e: RoundLevelError) -> BuildError {
    match e {
        RoundLevelError::Generation(crate::level::LevelGenError::Cancelled) => {
            BuildError::Cancelled
        }
        e => data(e),
    }
}

/// Creates the infos of a new campaign's crew and their records
/// (`character-info.md` §5, §12.1), in column order.
fn create_pending_records(content: &RoundContent, session: &mut GameSession, sim: &mut Simulation) {
    let pending = std::mem::take(&mut session.pending_crew);
    if pending.is_empty() {
        return;
    }
    let job_name = |id: &str| {
        content
            .texts
            .current
            .get_pinned(&format!("JobName.{id}"))
            .map_or_else(|| id.to_owned(), str::to_owned)
    };
    let mut unsynced = session.unsynced.clone();
    let mut records = Vec::new();
    for (i, m) in pending.iter().enumerate() {
        let job = content.crew.jobs.get(&m.job).cloned();
        if job.is_none() {
            tracing::error!("new campaign: unknown job \"{}\"", m.job);
        }
        let job = job.map(|j| {
            let v = crew::random_variant(&j, &mut unsynced);
            (j, v)
        });
        let info = crew::create_info(
            &content.characters,
            &content.crew,
            "human",
            job,
            &m.name,
            &mut session.info_ids,
            &mut unsynced,
        );
        records.push(crew::record_from_info(&info, i as i32, &job_name));
    }
    session.unsynced = unsynced.clone();
    sim.world_mut().insert_resource(Unsynced(unsynced));
    if let Some(c) = session.campaign_mut() {
        c.crew.characters.extend(records);
    }
}

/// The outpost crew points (round-flow §5.3 step 3): `Human` waypoints of
/// the outpost in hulls at most half full; airlock ones first, else the
/// initial module's, else untagged ones.
fn outpost_crew_points(
    sim: &Simulation,
    world: &World,
    outpost: &abyssal_sim::outpost::GeneratedOutpost,
) -> Vec<SpawnPoint> {
    let o = outpost.submarine;
    let Some(sub) = world.submarines.get(o) else {
        return Vec::new();
    };
    let hulls: Vec<(EntityId, abyssal_sim::Rect)> = sub
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .map(|e| (e.id, e.rect))
        .collect();
    let water = sim.snapshot().hulls;
    let hull_of = |p: [f32; 2]| {
        hulls.iter().find(|(_, r)| {
            p[0] >= r.x as f32
                && p[0] <= (r.x + r.w) as f32
                && p[1] <= r.y as f32
                && p[1] >= (r.y - r.h) as f32
        })
    };
    let water_percent = |id: EntityId, r: &abyssal_sim::Rect| {
        let volume = (r.w as f32 * r.h as f32).max(1.0);
        water
            .iter()
            .find(|h| h.id == id)
            .map_or(0.0, |h| h.water / volume * 100.0)
    };
    let airlock_hull = |id: EntityId| {
        outpost
            .module_tags
            .iter()
            .find(|(h, _)| *h == id)
            .is_some_and(|(_, tags)| tags.iter().any(|t| t.eq_ignore_ascii_case("airlock")))
    };
    let initial: Vec<EntityId> = outpost.record_entities.first().cloned().unwrap_or_default();
    let candidates: Vec<(SpawnPoint, Option<EntityId>)> = sim
        .waypoints()
        .iter()
        .filter(|p| p.sub == o && p.human)
        .filter_map(|p| {
            let h = hull_of(p.local);
            match h {
                Some((id, r)) if water_percent(*id, r) <= 50.0 => Some((p.clone(), Some(*id))),
                _ => None,
            }
        })
        .collect();
    let airlock: Vec<SpawnPoint> = candidates
        .iter()
        .filter(|(p, h)| {
            h.is_some_and(airlock_hull) || p.tags.iter().any(|t| t.eq_ignore_ascii_case("airlock"))
        })
        .map(|(p, _)| p.clone())
        .collect();
    if !airlock.is_empty() {
        return airlock;
    }
    let first_module: Vec<SpawnPoint> = candidates
        .iter()
        .filter(|(p, _)| initial.contains(&p.id))
        .map(|(p, _)| p.clone())
        .collect();
    if !first_module.is_empty() {
        return first_module;
    }
    candidates
        .into_iter()
        .filter(|(p, _)| p.tags.is_empty())
        .map(|(p, _)| p)
        .collect()
}

/// The crew spawn (round-flow §5.3; `character-info.md` §10.3–§10.4).
/// Returns the crew in crew order and the controlled character.
fn spawn_crew(
    content: &RoundContent,
    session: &mut GameSession,
    sim: &mut Simulation,
    main: usize,
    main_origin: [f32; 2],
    outpost_points: &[SpawnPoint],
    issues: &mut Vec<String>,
) -> (Vec<EntityId>, Option<EntityId>) {
    let records: Vec<_> = session
        .campaign()
        .map(|c| {
            c.crew
                .characters
                .iter()
                .filter(|r| !r.is_on_reserve_bench)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    // Crew members join team 1, and so do the main sub and its linked subs
    // (§5.1 step 5).
    {
        let mut access = sim.sub_access_mut();
        for (i, s) in access.0.iter_mut().enumerate() {
            if i == main || s.parent == Some(main) {
                s.team = Team::Team1;
            }
        }
    }
    let mut unsynced = sim
        .world()
        .get_resource::<Unsynced>()
        .map_or_else(|| MtRandom::from_u32(0), |u| u.0.clone());
    let mut infos = Vec::new();
    for rec in &records {
        let mut problems = Vec::new();
        let info = crew::info_from_record(
            rec,
            &content.characters,
            &content.crew,
            &mut session.info_ids,
            &mut unsynced,
            &mut problems,
        );
        for p in problems {
            tracing::error!("crew: {p}");
            issues.push(p);
        }
        infos.push(info);
    }
    // Main-sub points (§7.1).
    let main_points: Vec<SpawnPoint> = sim
        .waypoints()
        .iter()
        .filter(|p| p.sub == main)
        .cloned()
        .collect();
    let jobs: Vec<Option<String>> = infos
        .iter()
        .map(|i| i.job.as_ref().map(|j| j.identifier().to_owned()))
        .collect();
    let crew_content = Arc::clone(&content.crew);
    let point_job = |p: &SpawnPoint| -> Option<String> {
        let id = p.job.as_ref()?;
        crew_content.jobs.get(id).map(|j| j.identifier.clone())
    };
    let mut synced = sim
        .world()
        .get_resource::<SyncedRng>()
        .map_or_else(|| MtRandom::from_u32(0), |s| s.0.clone());
    let chosen = select_crew_points(&main_points, &jobs, &point_job, &mut unsynced, &mut synced);
    // Outpost points: trim or duplicate to the crew size (§5.3 step 3).
    let mut spawn_points: Vec<SpawnPoint> = outpost_points.to_vec();
    if !spawn_points.is_empty() {
        while spawn_points.len() > infos.len() {
            let i = abyssal_core::random::range_i32(&mut unsynced, 0, spawn_points.len() as i32);
            spawn_points.remove(i.clamp(0, spawn_points.len() as i32 - 1) as usize);
        }
        while spawn_points.len() < infos.len() {
            let i = abyssal_core::random::range_i32(&mut unsynced, 0, spawn_points.len() as i32);
            let p = spawn_points[i.clamp(0, spawn_points.len() as i32 - 1) as usize].clone();
            spawn_points.push(p);
        }
    }
    sim.world_mut().insert_resource(Unsynced(unsynced));
    sim.world_mut().insert_resource(SyncedRng(synced));
    let mut crew = Vec::new();
    let mut controlled: Option<EntityId> = None;
    for (i, mut info) in infos.into_iter().enumerate() {
        let rec = &records[i];
        info.team = Team::Team1;
        let main_point = chosen
            .get(i)
            .copied()
            .flatten()
            .and_then(|k| main_points.get(k));
        let spawn_point = spawn_points.get(i).or(main_point);
        let at = spawn_point.map_or(main_origin, |p| sim.spawn_point_position(p));
        let name = info.name.clone();
        let id = match sim.spawn_with_info(&content.characters, info, at) {
            Ok(id) => id,
            Err(e) => {
                let m = format!("cannot spawn crew member {name}: {e}");
                tracing::warn!("{m}");
                issues.push(m);
                continue;
            }
        };
        // §10.4 step 1: inventory data wins over "start items not given".
        if rec.inventory.is_some() && !rec.start_items_given {
            tracing::warn!("crew member {name} has saved items but no start items given");
        }
        if let Some(h) = &rec.health {
            for e in
                sim.load_saved_health(id, &crew::saved_afflictions(h), &crew::severed_joints(h))
            {
                tracing::error!("crew member {name}: {e}");
                issues.push(e);
            }
        }
        match &rec.inventory {
            Some(inv) => {
                let sub = Some(spawn_point.map_or(main, |p| p.sub));
                for e in crew::restore_inventory(sim, id, inv, sub, at) {
                    tracing::warn!("crew member {name}: {e}");
                    issues.push(e);
                }
                // Steps 5–6 without the job items (they came from the save).
                if let Some(p) = main_point {
                    sim.give_id_card_tags(id, p);
                }
                if let Some(mut info) = sim.character_info(id).cloned() {
                    info.start_items_given = true;
                    sim.set_character_info(id, info);
                }
            }
            None => sim.initialize_crew_member(id, main_point),
        }
        sim.add_to_crew(id);
        sim.set_crew_list_index(id, rec.crew_list_index);
        if controlled.is_none() || rec.last_controlled {
            controlled = Some(id);
        }
        crew.push(id);
    }
    sim.set_controlled(controlled);
    (crew, controlled)
}

/// Save and quit (round-flow §14.1 steps 2–5) as far as Abyssal can now.
///
/// **Partial**: the save is the session as it was loaded or last saved
/// (map, crew records, wallet, settings, the submarine entry). Capturing the
/// live round (regenerated submarine document, crew health, inventories and
/// orders, creatures; `save-format.md` §8.2, §12.7, §12.8) needs the
/// submarine and item writers, which do not exist yet.
fn capture_save_and_quit(content: &RoundContent, session: &mut GameSession, _sim: &Simulation) {
    session.prepare_for_save(content, unix_now());
    session.saved(false);
}
