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
//! Outpost NPCs (§5.2 step 11) are [`npcs`]; the event manager gets its
//! content and, in outpost levels, its round start (`events.md` §4).
//!
//! The round's missions are listed before the level is generated and start
//! after the crew (`crate::missions`, §5.1 step 4, §5.2 steps 6–10).
//!
//! Not yet (hooks): purchased items, upgrades and services (§5.4 steps 2,
//! 3a–3b), the round summary record (§5.5 step 2). The level is generated
//! by [`level`] (`level-generation.md`).

pub mod corpses;
pub mod crew;
pub mod level;
pub mod npcs;
pub mod outpost;
pub mod test_round;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::campaign::CampaignPresets;
use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::crew::StartItemSet;
use abyssal_content::jobs::{CrewContent, Team};
use abyssal_content::level_objects::LevelObjectPrefabs;
use abyssal_content::missions::prefab::LevelEffects;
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
    /// Event prefabs and sets (`events.md`); `None`: no events in rounds.
    pub events: Option<Arc<abyssal_content::events::EventContent>>,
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
    /// Outpost NPCs spawned at the round start: (character, human prefab).
    pub npcs: Vec<(EntityId, String)>,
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
    /// The campaign state of the round (campaign rounds).
    pub campaign: crate::campaign::CampaignRound,
}

/// Mutable access to the parts of a running round that the campaign's
/// session update reads and changes (the game screen holds the parts of a
/// [`BuiltRound`] separately while it runs the round).
pub struct RoundView<'a> {
    /// The session.
    pub session: Option<&'a mut GameSession>,
    /// The loaded map entities.
    pub records: &'a World,
    /// The simulation.
    pub sim: &'a mut Simulation,
    /// Client data.
    pub info: &'a RoundInfo,
    /// The level.
    pub level: &'a RoundLevel,
    /// The campaign state.
    pub campaign: &'a mut crate::campaign::CampaignRound,
}

impl BuiltRound {
    /// The parts as a [`RoundView`].
    pub fn view(&mut self) -> RoundView<'_> {
        RoundView {
            session: self.session.as_mut(),
            records: &self.records,
            sim: &mut self.sim,
            info: &self.info,
            level: &self.level,
            campaign: &mut self.campaign,
        }
    }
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
    type EndKind = crate::campaign::TransitionKind;
    type Summary = crate::campaign::RoundSummary;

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
        let mut round = start_campaign_round(&self.content, session, cx)?;
        round.campaign.content = Some(Arc::clone(&self.content));
        Ok(round)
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
        let friendly = round.info.friendly_outpost;
        let Some(session) = round.session.as_mut() else {
            return Ok(None);
        };
        // Store stock and rebuilds before the save (`store.md` §7.1, §11).
        crate::store::campaign::save_and_quit(session, &self.content, friendly);
        // §14.1 step 3: the missions end without a transition.
        crate::missions::end(
            &mut round.view(),
            &self.content,
            crate::campaign::TransitionKind::None,
        );
        crate::campaign::event_history::register(&mut round.view(), true);
        let Some(session) = round.session.as_mut() else {
            return Ok(None);
        };
        // Dead or removed outpost NPCs are registered as killed at the
        // location (`round-flow.md` §14.1 step 4, §9.1 step 4).
        if round.level.start_outpost.is_some()
            && let Some(cur) = session.map.current_location
            && let Some(loc) = session.map.locations.get_mut(cur)
        {
            npcs::register_killed(&mut round.sim, loc);
        }
        if round.level.start_outpost.is_some() {
            crate::home_harbor::counting::depart(&mut round.view(), &self.content.map);
            crate::home_harbor::dwellers::leave(&mut round.view(), &self.content);
            crate::home_harbor::animals::leave(&mut round.view(), &self.content);
        }
        // §14.1 steps 3 and 5: the regenerated submarine and the crew.
        crate::campaign::round_end::capture_round(&self.content, round);
        let Some(session) = round.session.as_mut() else {
            return Ok(None);
        };
        session.prepare_for_save(&self.content, unix_now());
        let request = session.save_request(false);
        session.saved(false);
        Ok(Some(request))
    }

    fn end_round(
        &self,
        round: &mut BuiltRound,
        kind: crate::campaign::TransitionKind,
        game_over: bool,
    ) -> Option<crate::flow::RoundEndOutcome<crate::campaign::RoundSummary>> {
        round.session.as_ref()?;
        if !game_over {
            crate::campaign::round_state::refresh_transition(&mut round.view(), &self.content);
            let a = &round.campaign.available;
            if a.kind != kind || a.next.is_none() {
                tracing::error!(
                    "failed to load a new campaign level: no available transition \
                     (requested {}, available {}, next level: {})",
                    kind.name(),
                    a.kind.name(),
                    a.next.is_some()
                );
                return None;
            }
        }
        let end = crate::campaign::round_end::end_round(&self.content, round, kind, game_over);
        if let Some(s) = round.session.as_mut() {
            // The ending has no summary (round-flow §9 step 3e).
            s.pending_summary = (!end.ending).then(|| end.summary.clone());
        }
        Some(crate::flow::RoundEndOutcome {
            summary: end.summary,
            save: end.save,
            next: end.next,
            ending: end.ending,
        })
    }

    fn take_session(&self, round: &mut BuiltRound) -> Option<GameSession> {
        round.session.take()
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

/// The faction of a location is hostile to the crew (`reputation.md` §1).
pub fn faction_hostile(session: &GameSession, map: &MapContent, l: usize) -> bool {
    session
        .map
        .locations
        .get(l)
        .and_then(|l| map.faction(l.faction.as_deref()?))
        .zip(session.campaign())
        .is_some_and(|(f, c)| crate::campaign::reputation::is_hostile(c, f))
}

/// Why the outpost at `l` does not let the submarine dock by itself: the
/// text of the message (`outpost-generation.md` §16.2 step 4, round-flow
/// §5.2 step 3).
fn docking_refusal(
    content: &RoundContent,
    map: &CampaignMap,
    l: usize,
    hostile: bool,
) -> Option<String> {
    let here = map.locations.get(l)?;
    let ty = content.map.location_type(&here.location_type)?;
    // The visit that starts now is counted already. Another place of the
    // type counts by its visits, whatever it was then.
    let first = ty.refuse_docking_first
        && here.times_visited <= 1
        && map
            .locations
            .iter()
            .enumerate()
            .filter(|(i, o)| *i != l && o.is_type(&here.location_type))
            .all(|(_, o)| o.times_visited == 0);
    if !(hostile || ty.refuse_docking || first) {
        return None;
    }
    let key = ty
        .docking_refuse_text
        .as_deref()
        .unwrap_or("campaignenteroutpostprompt.cantdockwithhostile");
    let text = content.texts.current.get_pinned(key);
    Some(text.map_or_else(|| key.to_owned(), abyssal_l10n::unescape))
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
    // The level of a transition (round-flow §8, §11 step 2), else the
    // initial level (§4 step 1). Start = the current location, end = the
    // selected one (`GameSession` start/end locations).
    let level = match session.next_round.take() {
        Some(n) => InitialLevel {
            data: Some(n.data),
            mirror: n.mirror,
            start: session.map.current_location,
            end: session.map.selected_location,
        },
        None => initial_level(&session.map),
    };
    session.round_level = level.data.clone();
    let level_data = level.data.clone();
    let outpost_level = level_data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::content::LevelType::Outpost);
    // Step 4: the round's missions (`missions.md` §5.2).
    cx.stage(BuildStage::Missions)?;
    let missions = round_missions(content, &mut session, level_data.as_ref(), outpost_level);
    let mission_flag = |f: fn(&LevelEffects) -> bool| missions.iter().any(|m| f(&m.prefab.level));
    // The first mission that asks for an outpost of its own
    // (`outpost-generation.md` §3.2 item 1).
    let mission_outpost_params = missions
        .iter()
        .map(|m| m.prefab.level.force_outpost_params.clone())
        .find(|p| !p.is_empty())
        .filter(|p| content.outposts.params_by_id(p).is_some());
    let (wrecks, beacon) = crate::missions::level_requests(content, &missions, level_data.as_ref());
    // Step 5: the main sub from the current sub document, with what the
    // crew bought for it (`upgrades.md` §13.3).
    cx.stage(BuildStage::Submarine)?;
    crate::services::refit::start_round(&mut session, content, outpost_level, &mut issues);
    let entry = session
        .current_sub()
        .ok_or_else(|| data("the session has no current submarine document"))?;
    let path = PathBuf::from(&entry.entry_name);
    let doc =
        abyssal_formats::sub_file::parse_submarine_bytes(&path, &entry.data, true).map_err(data)?;
    if doc.root.children.is_empty() {
        return Err(data("the current submarine document is empty"));
    }
    let crew_size = abyssal_formats::sub_info::SubInfo::from_root(&path, &doc.root).crew_size;
    let mut world = World::new();
    world.save_version = Some(session.saved_version());
    // Shuttles left behind in another level stay there.
    world.linked_rules = abyssal_sim::submarine::LinkedSubRules {
        level_seed: level_data.as_ref().map(|d| d.seed.clone()),
        mirrored_width: level_data
            .as_ref()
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
    let encounters = crate::missions::encounter::load(
        content,
        &missions,
        &session.map,
        level_data.as_ref(),
        level.end,
        &mut world,
    );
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
    let hostile = level
        .start
        .is_some_and(|l| faction_hostile(&session, &content.map, l));
    let refusal = level
        .start
        .filter(|_| outpost_level)
        .and_then(|l| docking_refusal(content, &session.map, l, hostile));
    let unnamed = unnamed_sub_name(content);
    let mut round_level = match &level_data {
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
                    .clone()
                    .or_else(|| d.forced_outpost_params.clone()),
                mirror: level.mirror,
                main_sub: main,
                start: start_location
                    .as_ref()
                    .map(|l| level_location(content, l, d)),
                end: end_location.as_ref().map(|l| level_location(content, l, d)),
                campaign: true,
                start_outpost_allowed: true,
                requires_cave: mission_flag(|l| l.require_cave),
                requires_ruin: mission_flag(|l| l.require_ruin),
                wrecks,
                beacon,
                game_mode: Some(outpost::SINGLE_PLAYER_CAMPAIGN.to_owned()),
                // §16.2 step 4.
                dock: outpost_level && refusal.is_none(),
                cancel: Some(cx.cancel_flag()),
            };
            level::build_round_level(&input, &mut world, &mut synced).map_err(level_error)?
        }
        None => level::level_less(None),
    };
    for o in &mut session.map.locations {
        if let Some(o) = &mut o.outpost {
            o.just_left = false;
        }
    }
    for (place, sub) in [
        (level.start, round_level.start_outpost),
        (level.end, round_level.end_outpost),
    ] {
        let made = round_level
            .generated_outposts
            .iter()
            .find(|o| Some(o.submarine) == sub && !o.modules.is_empty());
        if let (Some(place), Some(made)) = (place, made) {
            crate::home_harbor::ownership::seen(&mut session.map, place, made.loaded);
            if made.loaded
                && outpost_level
                && let Some(o) = &mut session.map.locations[place].outpost
            {
                crate::home_harbor::orders::done(o, &made.gaps);
            }
        }
    }
    // A station that found no place is gone from the level data
    // (`level-ruins-wrecks.md` §7.1 step 7).
    if round_level
        .level
        .as_ref()
        .is_some_and(|l| l.contents.beacon_failed)
        && let Some(d) = &level_data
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
    let difficulty = level_data.as_ref().map(|d| d.difficulty);
    sim.set_campaign_rules(campaign_rules(&session.settings(), difficulty));
    // The session's streams move into the round (ADR 0021 §4 rule 3).
    sim.world_mut()
        .insert_resource(Unsynced(session.unsynced.clone()));
    sim.world_mut().insert_resource(SyncedRng(synced));
    // End of level generation: every outpost powers up
    // (`outpost-generation.md` §17).
    for sub in outpost_subs(&round_level) {
        let report = sim.power_up_outpost(sub);
        tracing::debug!(
            "outpost {sub} powered up: {} reactors, {} powered items",
            report.reactors,
            report.items
        );
    }
    let team1_outpost =
        location_type.is_some_and(|t| t.outpost_team == crate::map::content::OutpostTeam::Team1);
    if let Some(p) = &session.home_harbor {
        sim.start_makers(p.last_id, session.map.world_step_count, team1_outpost);
    }
    // Whose the outposts are comes from the types of their locations; what
    // else was generated belongs to the one of the start.
    let end_type =
        { end_location.as_ref() }.and_then(|l| content.map.location_type(&l.location_type));
    for sub in outpost_subs(&round_level) {
        let ty = if Some(sub) == round_level.end_outpost {
            end_type
        } else {
            location_type
        };
        if let Some(t) = ty {
            sim.set_outpost_team(sub, t.outpost_team.into());
        }
    }
    match round_level.start_outpost.filter(|_| team1_outpost) {
        Some(own) if outpost_level => sim.hand_over_outpost(own, &content.prefabs),
        _ => secure_outposts(&mut sim, &content.outposts, &round_level),
    }
    if !matches!(round_level.placement, Some(Placement::Docked(..))) {
        for sub in 0..world.submarines.len() {
            sim.neutralize_ballast(sub);
        }
        // `outpost-generation.md` §16.2 steps 4–6.
        sim.enable_maintain_position(main);
    }
    // A friendly outpost level stops spontaneous wear of every item
    // (`repair.md` §4.1); reputation does not matter here.
    let friendly_outpost_level = outpost_level
        && location_type.is_some_and(|t| {
            matches!(
                t.outpost_team,
                crate::map::content::OutpostTeam::FriendlyNpc
                    | crate::map::content::OutpostTeam::Team1
            )
        });
    let mut repair = sim.repair_config();
    repair.friendly_outpost = friendly_outpost_level;
    sim.set_repair_config(repair);
    sim.set_crew_content(Arc::clone(&content.crew), true, false);
    // The crew and the outpost's people talk (`ai-human.md` §17.2).
    let location = session
        .map
        .current_location
        .and_then(|i| session.map.locations.get(i));
    let population_low = location.zip(location_type).is_some_and(|(l, t)| {
        npcs::Population {
            replace_after: t.replace_killed_characters_after,
            threshold: t.insufficient_population_threshold,
        }
        .below_threshold(l)
    });
    sim.allow_chatter(abyssal_sim::sim::crew::chatter::ChatterPlace {
        location_type: location.map_or_else(String::new, |l| l.location_type.clone()),
        population_low,
        radiated: location
            .into_iter()
            .chain(end_location.as_ref())
            .any(|l| l.is_radiated(session.map.radiation.as_ref())),
        end_biome: level_data
            .as_ref()
            .and_then(|d| content.map.level.biome(&d.biome))
            .is_some_and(|b| b.is_end_biome),
    });
    // §5.4: the game mode start.
    cx.stage(BuildStage::ModeStart)?;
    // Step 3a: purchased items to the main sub (`store.md` §5.6).
    let cargo = crate::store::campaign::deliver_round_cargo(&mut session, &mut sim, main);
    issues.extend(cargo.issues);
    // Step 2: paid repairs, of the submarine and what is docked to it.
    let repaired: Vec<usize> = world
        .submarines
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.sub_type.eq_ignore_ascii_case("player")
                && (*i == main || sim.docked_to(main).contains(i))
        })
        .map(|(i, _)| i)
        .collect();
    crate::services::refit::carry_out_repairs(&mut session, &mut sim, &repaired);
    // Step 3c: the on-load save of a new campaign, before the crew spawns.
    let mut on_load_save = None;
    let mut new_variants = Vec::new();
    if !session.saved_on_start {
        new_variants = create_pending_records(content, &mut session, &mut sim);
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
    // Some missions begin on board (Home & Harbor).
    let in_the_sub = missions
        .iter()
        .any(|m| m.prefab.level.force_team_spawn_inside_sub[0]);
    let outpost_points = start_record
        .as_ref()
        .filter(|r| {
            outpost_level
                && docked
                && !hostile
                && !in_the_sub
                && content
                    .outposts
                    .params_by_id(&r.params)
                    .is_some_and(|p| p.spawn_crew_inside_outpost)
        })
        .map(|r| outpost_crew_points(&sim, &world, r))
        .unwrap_or_default();
    let main_origin = world.submarines[main].position;
    let mut spawned = spawn_crew(
        content,
        &mut session,
        &mut sim,
        main,
        main_origin,
        &outpost_points,
        &new_variants,
        &mut issues,
    );
    crate::store::campaign::claim_bought_cards(&mut session, &mut sim, &spawned.crew, main);
    // Pets and others that live on board (round-flow §5.4 step 2f).
    let creatures = crate::campaign::creatures::restore(
        content,
        &mut session,
        &mut sim,
        &world,
        main,
        &spawned.crew,
        &mut spawned.sources,
        &mut issues,
    );
    // What everybody was doing (`save-format.md` §5.9.6).
    let reader = crate::campaign::orders::OrderReader::new(&doc.root, &world.submarines, main);
    reader.restore(&mut sim, &session, &spawned.records);
    // What a crew older than learned recipes could already make
    // (`submarine-format.md` §8.3 item 1).
    let recipes = abyssal_sim::legacy::unlocked_recipes(&world, &content.prefabs);
    if let Some(c) = session.campaign_mut() {
        for r in recipes {
            crate::campaign::talents::learn_recipe(c, r);
        }
    }
    // The talents of the crew act once the bodies are complete
    // (`talents/02-trees-and-unlocking.md` §9).
    *sim.round_talents_mut() =
        crate::campaign::talents::round_facts(&session.map, session.campaign(), main, None);
    for &c in &spawned.crew {
        sim.load_talents(c);
    }
    // The campaign state of the round (round-flow §5.4 step 1 snapshot,
    // `reputation.md` §4.3 origins, §6).
    let mut campaign = crate::campaign::CampaignRound {
        level: crate::campaign::transition::LoadedLevel {
            data: level_data.clone(),
            start: level.start,
            end: level.end,
            has_start_outpost: round_level.start_outpost.is_some(),
            has_end_outpost: round_level.end_outpost.is_some(),
        },
        mirror: level.mirror,
        end_biome: level_data
            .as_ref()
            .and_then(|d| content.map.level.biome(&d.biome))
            .is_some_and(|b| b.is_end_biome),
        team1_outpost,
        reputation_start: session
            .campaign()
            .map(|c| crate::campaign::reputation::snapshot(c, &content.map))
            .unwrap_or_default(),
        crew_dead_timer: crate::campaign::round_state::CREW_DEAD_DELAY,
        crew_records: spawned.records.clone(),
        item_sources: spawned.sources.clone(),
        creatures,
        summary: session.pending_summary.take(),
        ..Default::default()
    };
    if let Some(text) = refusal {
        campaign.notices.push(crate::campaign::RoundNotice::Message(
            crate::campaign::round_state::Message {
                header: String::new(),
                text,
            },
        ));
    }
    if std::mem::take(&mut session.items_relocated)
        && let Some(text) = content.texts.lookup("itemrelocated")
    {
        campaign.notices.push(crate::campaign::RoundNotice::Message(
            crate::campaign::round_state::Message {
                header: String::new(),
                text,
            },
        ));
    }
    // §5.2 steps 6–10: the missions start before the event manager.
    let mut info = RoundInfo {
        main_sub: main,
        crew: spawned.crew.clone(),
        controlled: spawned.controlled,
        ..RoundInfo::default()
    };
    info.sub_name = world.submarines[main].name.clone();
    crate::missions::start_with(
        &mut RoundView {
            session: Some(&mut session),
            records: &world,
            sim: &mut sim,
            info: &info,
            level: &round_level,
            campaign: &mut campaign,
        },
        content,
        missions,
        &encounters,
        Some(crew_size),
    );
    let objects = crate::missions::take_level_objects(&mut campaign.missions);
    round_level.keep_objects(objects);
    // §5.2 step 11: outpost NPCs (`outpost-generation.md` §18), then the
    // initial supplies.
    cx.stage(BuildStage::Npcs)?;
    let location_faction = level
        .start
        .and_then(|i| session.map.locations.get(i))
        .and_then(|l| l.faction.clone());
    let reputations = crate::campaign::event_requests::faction_reputations(&session, content);
    // The event manager starts before the NPCs (`outpost-generation.md`
    // §18.1).
    events_round_start(
        content,
        &mut sim,
        &world,
        &mut session,
        &round_level,
        outpost_level,
        &level,
    );
    sim.set_npc_rules(true, outpost_level, location_faction, reputations);
    // The first event update reads the campaign.
    crate::campaign::facts::sync(
        &mut RoundView {
            session: Some(&mut session),
            records: &world,
            sim: &mut sim,
            info: &info,
            level: &round_level,
            campaign: &mut campaign,
        },
        content,
    );
    let mission_npcs = campaign
        .missions
        .list
        .iter()
        .all(|m| m.mission.prefab.level.allow_outpost_npcs);
    let mut npcs = Vec::new();
    let saved_version = session.saved_version();
    if outpost_level
        && mission_npcs
        && let (Some(record), Some(d), Some(start)) = (&start_record, &level_data, level.start)
        && let Some(loc) = session.map.locations.get_mut(start)
    {
        let known = { loc.outpost.as_ref() }.is_some_and(|o| o.player_owned && !o.dwellers.unknown);
        if known {
            let mut sources = std::mem::take(&mut campaign.item_sources);
            campaign.dwellers = crate::home_harbor::dwellers::spawn(
                content,
                &mut sim,
                &world,
                record.submarine,
                &record.module_tags,
                loc,
                &mut session.info_ids,
                crew::SavedFrom {
                    prefabs: &content.prefabs,
                    version: saved_version,
                },
                &mut sources,
                &mut issues,
            );
            campaign.item_sources = sources;
            let named = campaign.dwellers.iter();
            npcs = named.map(|d| (d.character, String::new())).collect();
        } else {
            let report = npcs::spawn_outpost_npcs(
                content,
                &mut sim,
                &world,
                record,
                &d.seed,
                loc,
                &mut session.info_ids,
                true,
            );
            issues.extend(report.issues);
            npcs = report.spawned;
        }
    }
    // The player's outpost has been left to itself.
    if outpost_level
        && team1_outpost
        && let Some(sub) = round_level.start_outpost
        && let Some(o) = { level.start.and_then(|i| session.map.locations.get(i)) }
            .and_then(|l| l.outpost.as_ref())
    {
        let parts = crate::home_harbor::counting::parts_of(&sim, &round_level, sub);
        let mut rng = sim.unsynced();
        let settings = &content.map.home_harbor.outposts;
        crate::home_harbor::neglect::soil(
            &mut sim,
            &world,
            &content.prefabs,
            settings,
            (sub, &parts),
            o.steps_away,
            &mut rng,
        );
        let modules = round_level
            .start_outpost_record()
            .map_or(0, |r| r.modules.len());
        crate::home_harbor::neglect::infest(&mut sim, &parts, modules, o.steps_away, &mut rng);
        sim.set_unsynced(rng);
    }
    level::populate(content, &mut sim, &world, &round_level);
    cx.stage(BuildStage::Supplies)?;
    let mut start = RoundStart::test_mode(main, Arc::clone(&content.item_sets));
    // With a second submarine none is filled any more (§4 step 2).
    start.owned_submarines = session.archive.session.owned_submarines.len().max(1);
    start.mode.campaign = true;
    start.level = level::supply_level(&content.map.level, &round_level).map(|mut l| {
        if let Some(loc) = &start_location {
            l.start_outpost_name.clone_from(&loc.display_name);
            l.friendly_outpost = location_type
                .is_some_and(|t| t.outpost_team == crate::map::content::OutpostTeam::FriendlyNpc);
            // What is gone from the player's outpost is gone from its save.
            let loaded = round_level.start_outpost_record();
            let loaded = loaded.is_some_and(|o| o.loaded);
            l.taken_items = (!loaded).then(|| {
                loc.taken_items
                    .iter()
                    .map(|t| abyssal_sim::sim::supplies::TakenItem {
                        identifier: t.identifier.clone(),
                        original_id: t.original_id,
                        container_index: t.container_index,
                        module_index: i32::from(t.module_index),
                    })
                    .collect()
            });
        }
        l
    });
    start.start_item_set = Some(session.settings().start_item_set.clone());
    sim.round_talents_mut().supplies = start.level.clone().map(|l| (start.mode, l));
    sim.set_outpost_items(outpost_items(content, &round_level));
    sim.place_initial_supplies(&start);
    for issue in sim.physics().issues() {
        tracing::warn!("physics: {issue}");
    }
    let sub_name = world.submarines[main].name.clone();
    if let Some(d) = &level_data {
        let outposts = &round_level.generated_outposts;
        crate::home_harbor::catalogs::arrive(&mut sim, &d.seed, outposts, outpost_level);
    }
    // The goods of the DLC's outpost, before it is noted whose things are.
    if outpost_level {
        crate::home_harbor::counting::arrive(
            &mut sim,
            &round_level,
            &mut session.map,
            &content.map,
            &mut session.unsynced,
        );
    }
    if !team1_outpost {
        campaign.origins = item_origins(content, &sim, &world, &round_level);
    }
    if campaign
        .missions
        .list
        .iter()
        .any(|m| m.mission.prefab.level.force_allow_stealing)
    {
        for o in campaign.origins.values_mut() {
            o.allow_stealing = true;
        }
    }
    // What was taken from here before is still not the crew's.
    if outpost_level && let Some(d) = &level_data {
        campaign.taken_before = crate::campaign::origins::stolen_items(&spawned.sources, &d.seed);
        reader.visit(&doc.root, &world.submarines, main, &mut |el, id| {
            if el.is("Item") && crate::campaign::origins::is_stolen(el, &d.seed) {
                campaign.taken_before.insert(id);
            }
        });
    }
    let (crew, controlled) = (spawned.crew, spawned.controlled);
    // The trees of the modules it was made of are not needed again.
    content.outposts.pack();
    let mut round = BuiltRound {
        mode: RoundMode::Campaign,
        campaign,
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
            npcs,
        },
        session: Some(session),
        records: world,
        sim,
        level: round_level,
    };
    // What the player finds at the outpost (Home & Harbor).
    if outpost_level {
        crate::home_harbor::animals::arrive(&mut round.view(), content);
        if team1_outpost && round.campaign.dwellers.is_empty() {
            crate::home_harbor::dwellers::convert(&mut round.view(), content);
        }
        crate::home_harbor::counting::settle(&mut round.view(), content);
        crate::home_harbor::counting::start_events(&mut round.view(), &content.map);
    }
    Ok(round)
}

/// The missions of the coming round in session order (`missions.md` §5.2).
fn round_missions(
    content: &RoundContent,
    session: &mut GameSession,
    level: Option<&LevelData>,
    outpost_level: bool,
) -> Vec<crate::map::missions::Mission> {
    let campaign = session.archive.session.campaign.as_ref();
    let reputation = |f: &crate::map::content::FactionDef| {
        campaign.map_or(f.initial_reputation, |c| {
            crate::campaign::reputation::value(c, f)
        })
    };
    let extras = level.map(|level| crate::map::round_list::Extras {
        content: &content.map,
        level,
        factions: crate::map::automatic::FactionInput {
            reputation: &reputation,
            passed_levels: campaign.map_or(0, |c| c.stats.total_passed_levels),
        },
        playable: &crate::missions::playable,
    });
    crate::map::round_list::build(&mut session.map, outpost_level, extras.as_ref())
}

/// Nobody rewires the outposts or takes their devices off the walls
/// (`outpost-generation.md` §17.2).
pub(crate) fn secure_outposts(
    sim: &mut Simulation,
    outposts: &OutpostContent,
    round_level: &RoundLevel,
) {
    for sub in outpost_subs(round_level) {
        let params = round_level
            .generated_outposts
            .iter()
            .find(|o| o.submarine == sub)
            .and_then(|o| outposts.params_by_id(&o.params));
        // Only outposts made by the generator lock their wiring.
        sim.secure_outpost(sub, params.is_none_or(|p| p.always_rewireable));
    }
}

/// The items generated outposts were built with (`initial-supplies.md`
/// §7.5): what is put into them belongs to their modules.
fn outpost_items(
    content: &RoundContent,
    round_level: &RoundLevel,
) -> Vec<abyssal_sim::sim::supplies::OutpostModules> {
    let outposts = round_level.generated_outposts.iter();
    outposts
        .map(|o| abyssal_sim::sim::supplies::OutpostModules {
            sub: o.submarine,
            allow_stealing: content
                .outposts
                .params_by_id(&o.params)
                .is_some_and(|p| p.allow_stealing),
            modules: o.module_index.clone(),
        })
        .collect()
}

/// Origins of the items that belong to outposts (`reputation.md` §4.3):
/// items of generated outposts and their linked subs, and the items their
/// NPCs carry.
fn item_origins(
    content: &RoundContent,
    sim: &Simulation,
    world: &World,
    round_level: &RoundLevel,
) -> abyssal_core::collections::HashMap<EntityId, crate::campaign::round_state::ItemOrigin> {
    use crate::campaign::capture::ItemIndex;
    use crate::campaign::round_state::ItemOrigin;
    let mut out = abyssal_core::collections::HashMap::default();
    if round_level.generated_outposts.is_empty() {
        return out;
    }
    let items = ItemIndex::new(sim.item_saves());
    let briefs = sim.character_briefs();
    let prefab = |id: &str| {
        content
            .prefabs
            .item(id)
            .and_then(|i| content.prefabs.items.get(i))
    };
    let always = |id: &str| {
        prefab(id).is_some_and(|p| {
            p.attributes.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("allowstealingalways")
                    && abyssal_xml::values::parse_bool(v).unwrap_or(false)
            })
        })
    };
    for o in &round_level.generated_outposts {
        let allow = content
            .outposts
            .params_by_id(&o.params)
            .is_some_and(|p| p.allow_stealing);
        let subs: Vec<usize> = world
            .submarines
            .iter()
            .enumerate()
            .filter(|(i, s)| *i == o.submarine || s.parent == Some(o.submarine))
            .map(|(i, _)| i)
            .collect();
        for it in items.iter() {
            let holder = items.holder(it.id);
            let npc_item = holder.is_some_and(|h| {
                briefs
                    .iter()
                    .any(|b| b.id == h && b.team == Team::FriendlyNpc)
            });
            let outpost_item =
                holder.is_none() && items.root_sub(it.id).is_some_and(|s| subs.contains(&s));
            if !npc_item && !outpost_item {
                continue;
            }
            let mut root = it.id;
            while let Some(abyssal_sim::sim::item_view::ItemPlace::Container {
                container, ..
            }) = items.get(root).map(|r| r.place)
            {
                root = container;
            }
            let root_allows = root != it.id
                && items
                    .get(root)
                    .and_then(|r| prefab(&r.identifier))
                    .is_some_and(|p| p.supplies.allow_stealing_contained_items);
            let (allow_stealing, module_index, container_index) = match it.placed {
                Some(p) => (p.allow_stealing, p.module_index, p.container_index),
                None => (
                    allow || (outpost_item && root_allows),
                    o.module_index.get(&it.id).map_or(-1, |m| *m as i32),
                    -1,
                ),
            };
            out.insert(
                it.id,
                ItemOrigin {
                    allow_stealing: allow_stealing || always(&it.identifier),
                    module_index,
                    container_index,
                },
            );
        }
    }
    out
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
        built: loc
            .outpost
            .as_ref()
            .filter(|o| o.player_owned)
            .and_then(|o| o.building.clone()),
        changes: { loc.outpost.as_ref() }
            .filter(|o| o.player_owned)
            .map(|o| crate::home_harbor::orders::changes(content, o))
            .unwrap_or_default(),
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
/// (`character-info.md` §5, §12.1), in column order. Returns each new
/// record's crew list index and job variant: records do not save the
/// variant, but the first round spawns the panel's infos with theirs
/// (round-flow §2 step 3, `campaign-setup.md` §6.4).
fn create_pending_records(
    content: &RoundContent,
    session: &mut GameSession,
    sim: &mut Simulation,
) -> Vec<(i32, i32)> {
    let pending = std::mem::take(&mut session.pending_crew);
    if pending.is_empty() {
        return Vec::new();
    }
    let mut variants = Vec::new();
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
        // The panel's variant and head when it chose them
        // (`campaign-setup.md` §6.4); otherwise rolled here.
        let job = job.map(|j| {
            let v = m
                .variant
                .unwrap_or_else(|| crew::random_variant(&j, &mut unsynced));
            (j, v)
        });
        let info = crew::create_info_with_head(
            &content.characters,
            &content.crew,
            "human",
            job,
            &m.name,
            m.head,
            &mut session.info_ids,
            &mut unsynced,
        );
        if let Some(j) = &info.job {
            variants.push((i as i32, j.variant));
        }
        records.push(crew::record_from_info(&info, i as i32, &job_name));
    }
    session.unsynced = unsynced.clone();
    sim.world_mut().insert_resource(Unsynced(unsynced));
    if let Some(c) = session.campaign_mut() {
        c.crew.characters.extend(records);
    }
    variants
}

/// The outpost crew points (round-flow §5.3 step 3): `Human` waypoints of
/// the outpost in hulls at most half full; airlock ones first, else the
/// initial module's, else untagged ones.
/// The round's outpost subs: the start and end outposts and every outpost
/// the level generated, each once.
fn outpost_subs(round_level: &RoundLevel) -> Vec<usize> {
    let mut subs: Vec<usize> = round_level
        .start_outpost
        .into_iter()
        .chain(round_level.end_outpost)
        .chain(round_level.generated_outposts.iter().map(|g| g.submarine))
        .collect();
    subs.sort_unstable();
    subs.dedup();
    subs
}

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
    let water = sim.hull_snapshots();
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
#[allow(clippy::too_many_arguments)]
fn spawn_crew(
    content: &RoundContent,
    session: &mut GameSession,
    sim: &mut Simulation,
    main: usize,
    main_origin: [f32; 2],
    outpost_points: &[SpawnPoint],
    new_variants: &[(i32, i32)],
    issues: &mut Vec<String>,
) -> SpawnedCrew {
    let (record_index, records): (Vec<usize>, Vec<_>) = session
        .campaign()
        .map(|c| {
            c.crew
                .characters
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.is_on_reserve_bench)
                .map(|(i, r)| (i, r.clone()))
                .unzip()
        })
        .unwrap_or_default();
    let from = crew::SavedFrom {
        prefabs: &content.prefabs,
        version: session.saved_version(),
    };
    let mut mapping = Vec::new();
    let mut sources = abyssal_core::collections::HashMap::default();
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
        let mut info = info;
        // A new campaign's first round: the variant the record lost.
        if let Some(&(_, v)) = new_variants.iter().find(|(i, _)| *i == rec.crew_list_index)
            && let Some(job) = &mut info.job
        {
            job.variant = v;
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
                for e in crew::restore_inventory(sim, id, inv, from, sub, at, &mut sources) {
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
            None => {
                // Somebody hired from a faction wears what its NPCs wear.
                let npc = rec
                    .npc_set_id
                    .as_deref()
                    .zip(rec.npc_id.as_deref())
                    .and_then(|(set, npc)| content.outposts.npc_sets.find(set, npc));
                match npc {
                    Some(prefab) => sim.initialize_hired_npc(id, prefab, main_point),
                    None => sim.initialize_crew_member(id, main_point),
                }
            }
        }
        sim.add_to_crew(id);
        sim.set_crew_list_index(id, rec.crew_list_index);
        if controlled.is_none() || rec.last_controlled {
            controlled = Some(id);
        }
        crew.push(id);
        mapping.push((record_index[i], id));
    }
    sim.set_controlled(controlled);
    SpawnedCrew {
        crew,
        controlled,
        records: mapping,
        sources,
    }
}

/// The spawned campaign crew (round-flow §5.3).
struct SpawnedCrew {
    /// Characters in crew order.
    crew: Vec<EntityId>,
    /// The controlled character.
    controlled: Option<EntityId>,
    /// (record index in the campaign's crew list, character).
    records: Vec<(usize, EntityId)>,
    /// Source elements of the restored inventory items.
    sources: abyssal_core::collections::HashMap<EntityId, abyssal_xml::RawElement>,
}

/// The event manager of a campaign round: content, texts, spawn content and
/// the round start (`events.md` §4).
fn events_round_start(
    content: &RoundContent,
    sim: &mut Simulation,
    records: &World,
    session: &mut GameSession,
    round_level: &RoundLevel,
    outpost_level: bool,
    level: &InitialLevel,
) {
    let Some(events) = &content.events else {
        return;
    };
    let texts = Arc::clone(&content.texts);
    let lookup: abyssal_sim::sim::events::TextLookup = Arc::new(move |tag: &str| {
        texts
            .current
            .get(tag)
            .or_else(|| texts.english.get(tag))
            .map(str::to_owned)
    });
    sim.set_event_content(
        Arc::clone(events),
        Some(lookup),
        abyssal_sim::sim::events::EventSpawnContent {
            characters: Some(Arc::clone(&content.characters)),
            outposts: Some(Arc::clone(&content.outposts)),
        },
    );
    sim.set_event_campaign(true);
    for o in &round_level.generated_outposts {
        sim.set_outpost_module_tags(&o.module_tags);
    }
    let Some(data) = level.data.as_ref() else {
        return;
    };
    let unlock_event = if outpost_level {
        crate::campaign::event_history::unlock_event(
            &mut session.map,
            content,
            level.start,
            &data.biome,
        )
    } else {
        None
    };
    let queued = session
        .campaign_mut()
        .map(|c| std::mem::take(&mut c.event_manager.queued))
        .unwrap_or_default();
    let map = &session.map;
    let start = level.start.and_then(|i| map.locations.get(i));
    let start_params = round_level.start_outpost_record().map(|r| r.params.clone());
    let end_params = round_level
        .end_outpost
        .and_then(|e| {
            round_level
                .generated_outposts
                .iter()
                .find(|o| o.submarine == e)
        })
        .map(|o| o.params.clone());
    let mut keys = vec![data.generation_params.clone()];
    keys.extend(start_params.clone());
    keys.extend(end_params);
    let trigger_events = start_params
        .as_deref()
        .filter(|_| outpost_level)
        .and_then(|p| content.outposts.params_by_id(p))
        .map(|p| p.trigger_events.clone())
        .unwrap_or_default();
    let location = start.map(|l| {
        let ty = content.map.location_type(&l.location_type);
        let index = level.start.unwrap_or(0);
        let tracked = !map.order_tracking_unknown;
        let discovery_index = if tracked {
            map.discovered
                .iter()
                .position(|&x| x == index)
                .map_or(-1, |p| p as i32)
        } else {
            -1
        };
        let visit_index = if tracked {
            match map.visited.iter().position(|&x| x == index) {
                Some(p) => {
                    let without_outpost = map.visited[..p]
                        .iter()
                        .filter(|&&v| {
                            map.locations
                                .get(v)
                                .and_then(|l| content.map.location_type(&l.location_type))
                                .is_none_or(|t| !t.has_outpost)
                        })
                        .count();
                    p as i32 - without_outpost as i32
                }
                None => -1,
            }
        } else {
            -1
        };
        let population = ty.map_or(l.base_population, |t| {
            npcs::Population {
                replace_after: t.replace_killed_characters_after,
                threshold: t.insufficient_population_threshold,
            }
            .population(l)
        });
        abyssal_sim::sim::events::round_start::LocationFacts {
            faction: l.faction.clone(),
            secondary_faction: l.secondary_faction.clone(),
            population,
            location_type: l.location_type.clone(),
            ignore_generic_events: ty.is_some_and(|t| t.ignore_generic_events),
            event_location_type: ty.and_then(|t| t.event_location_type.clone()),
            has_outpost: ty.is_some_and(|t| t.has_outpost),
            valid_for_any_outpost: ty.is_some_and(|t| t.valid_for_any_outpost),
            discovery_index,
            visit_index,
        }
    });
    let spawn_point_tags: Vec<String> = sim
        .waypoints()
        .iter()
        .flat_map(|w| w.tags.iter().map(|t| t.to_lowercase()))
        .collect();
    let input = abyssal_sim::sim::events::round_start::RoundEventInput {
        campaign: true,
        level: Some(abyssal_sim::sim::events::round_start::LevelFacts {
            seed: data.seed.clone(),
            difficulty: data.difficulty,
            outpost: outpost_level,
            biome: data.biome.clone(),
            commonness_keys: keys,
            event_history: data.event_history.clone(),
            non_repeatable: data.non_repeatable_events.clone(),
            finished: data.finished_events.clone(),
            exhausted: data.exhausted_event_sets.clone(),
            hunting_grounds: data.has_hunting_grounds,
            layers: layers(records),
            spawn_point_tags,
        }),
        map_position: start
            .filter(|_| map.width > 0)
            .map(|l| l.position[0] / map.width as f32),
        location,
        // The world hostility's share (missing definition: 0).
        extra_difficulty: content
            .presets
            .definition(
                "ExtraEventManagerDifficulty",
                session.settings().world_hostility.name(),
            )
            .map_or(0.0, |v| v as f32),
        tutorial: session.settings().tutorial_enabled,
        outpost_trigger_events: trigger_events,
        unlock_event,
        queued,
        ways: ways_out(content, map),
    };
    sim.start_round_events(input);
}

/// The connections of the current location, for events that need a certain
/// place to go to (`events.md` §9.1).
fn ways_out(
    content: &RoundContent,
    map: &CampaignMap,
) -> Vec<abyssal_sim::sim::events::round_start::WayOut> {
    let Some(here) = map.current_location else {
        return Vec::new();
    };
    let connections = map.locations.get(here).map(|l| &l.connections);
    connections
        .into_iter()
        .flatten()
        .filter_map(|&c| {
            let c = map.connections.get(c)?;
            let other = map.locations.get(c.other(here))?;
            let ty = content.map.location_type(&other.location_type);
            Some(abyssal_sim::sim::events::round_start::WayOut {
                beacon: c.level.as_ref().is_some_and(|l| l.has_beacon_station),
                faction: other.faction.clone(),
                location_type: other.location_type.clone(),
                any_outpost: ty.is_some_and(|t| t.valid_for_any_outpost)
                    && other.has_outpost(&content.map, map.radiation.as_ref()),
            })
        })
        .collect()
}

/// The editor layers some loaded submarine has entities on, lower case.
fn layers(records: &World) -> Vec<String> {
    let mut out: Vec<String> = records
        .submarines
        .iter()
        .flat_map(|s| &s.entities)
        .filter(|e| !e.layer.is_empty())
        .map(|e| e.layer.to_lowercase())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The difficulty settings that act inside a round
/// (`abyssal_sim::sim::difficulty`).
fn campaign_rules(
    s: &abyssal_config::CampaignSettings,
    level_difficulty: Option<f32>,
) -> abyssal_sim::sim::difficulty::CampaignRules {
    abyssal_sim::sim::difficulty::CampaignRules {
        crew_vitality: s.crew_vitality_multiplier,
        other_vitality: s.non_crew_vitality_multiplier,
        oxygen: s.oxygen_multiplier,
        fuel: s.fuel_multiplier,
        repair_fail: s.repair_fail_multiplier,
        hostility: Some(s.world_hostility as i64),
        level_difficulty,
        // Matches original behaviour: `Data/campaignsettings.xml`.
        pat_down: Some(match s.patdown_probability {
            abyssal_config::PatdownProbability::Off => [0.0, 0.0],
            abyssal_config::PatdownProbability::Low => [0.2, 0.9],
            abyssal_config::PatdownProbability::Medium => [0.3, 0.9],
            abyssal_config::PatdownProbability::High => [0.4, 1.0],
        }),
        husk_warning: s.show_husk_warning,
    }
}
