// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A multiplayer lobby round (sandbox and missions): the same world on the server and on every
//! client from what the start message carries.
//!
//! Rules: `docs/specs/net-round-start.md` §1, §3, §7 (the build order and what only the server
//! does); `docs/specs/net-missions.md` §3 (missions); `docs/specs/level-generation.md` §2.1 item 3
//! (random level data), §26 (entity ids); `docs/specs/random.md` §6.2 (dummy locations).
//!
//! Entity ids are the point of it: both sides load the same things in the same order, so an id on
//! the wire names the same entity everywhere. Everything only the server creates (supplies,
//! corpses, characters) comes **after** the shared part and reaches clients through the spawner.

use std::path::{Path, PathBuf};

use abyssal_content::missions::MissionPrefab;
use abyssal_content::perks::PerkEffect;
use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_formats::sub_file::read_submarine_raw;
use abyssal_sim::Simulation;
use abyssal_sim::outpost::dock::Placement;
use abyssal_sim::sim::info::{SpawnPoint, SyncedRng};
use abyssal_sim::sim::supplies::RoundStart;
use abyssal_sim::{EntityId, SimOptions, World};

use super::duel::{self, DuelSetup, Rivals};
use super::exchange::{self, Exchange, Exchanges, Refitted, Says};
use super::level::{self as round_level, RoundLevel};
use super::mission_mode::Plan;
use super::perks;
use super::{
    BuiltRound, RoundContent, RoundInfo, data, level_error, lobby_events, outpost_subs,
    unnamed_sub_name,
};
use crate::campaign::orders::OrderReader;
use crate::flow::{BuildError, BuildStage, JobContext, RoundMode};
use crate::level::data::{LevelData, RandomRequest, create_random};
use crate::level::{LevelRng, flip_group};
use crate::missions::encounter::Loaded;
use crate::missions::{self, RoundMission};

/// Which side builds the round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The server: it also places the supplies, the corpses and the beacon station's state.
    Server,
    /// A client: it builds only the shared part and waits for the server's spawns.
    Client,
}

/// What a lobby round is built from.
#[derive(Debug, Clone)]
pub struct MultiplayerSetup {
    /// The submarine file (already resolved, its hash checked).
    pub sub: PathBuf,
    /// The respawn shuttle file, if one is used.
    pub shuttle: Option<PathBuf>,
    /// The game mode identifier.
    pub game_mode: String,
    /// The seed of the synced random stream.
    pub seed: i32,
    /// The level seed text.
    pub level_seed: String,
    /// The level difficulty.
    pub difficulty: f32,
    /// The forced biome, or empty.
    pub biome: String,
    /// Seed of this side's own (unsynced) stream.
    pub unsynced_seed: u32,
    /// Which side this is.
    pub side: Side,
    /// How many play; only the server needs it.
    pub players: usize,
    /// The missions, in the order of the start message.
    pub missions: Vec<std::sync::Arc<MissionPrefab>>,
    /// What two teams fight with, in the mode `pvp`.
    pub duel: Option<DuelSetup>,
    /// The disembark perks of both teams, by their numbers.
    pub perks: [Vec<u32>; 2],
    /// What the server says it has exchanged for the perks; `None`: it has not said yet. A server
    /// decides itself.
    pub exchanges: Option<Vec<Exchange>>,
    /// The last id of what the server's missions brought: a client with a respawn shuttle has to
    /// know it before it builds the round (`net-missions.md` §3).
    pub mission_ids: Option<EntityId>,
}

impl MultiplayerSetup {
    fn says(&self) -> Says<'_> {
        match (self.side, &self.exchanges) {
            (Side::Server, _) => Says::Us,
            (Side::Client, None) => Says::NotYet,
            (Side::Client, Some(told)) => Says::Them(told),
        }
    }
}

/// A built lobby round.
#[derive(Debug)]
pub struct MultiplayerRound {
    /// The round.
    pub round: BuiltRound,
    /// The respawn shuttle's index in the records.
    pub shuttle: Option<usize>,
    /// Where the crew begins the round if not aboard.
    pub crew_points: Vec<SpawnPoint>,
    /// In a campaign: where those come back who have died in it, if not aboard.
    pub later_points: Vec<SpawnPoint>,
    /// The second team's part of all that.
    pub rivals: Rivals,
    /// What the perks have exchanged.
    pub exchanges: Exchanges,
    /// The value both sides compare to know that they have the same
    /// submarine (0 if the file has none).
    pub sub_check: i32,
    /// What the ids of the campaign's save became in this round.
    pub saved_ids: Option<OrderReader>,
}

/// How often a server builds a round until the shuttle's ids follow those of the missions.
const ATTEMPTS: usize = 3;

/// What came of building a round once.
enum Attempt {
    Done(Box<MultiplayerRound>),
    /// The missions' ids end here, not where the shuttle left room.
    Again(Option<EntityId>),
}

/// The `checkval` of a submarine's document.
pub(super) fn check_value(root: &abyssal_xml::Element) -> i32 {
    let value = root.attr("checkval");
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

fn read_sub(path: &Path) -> Result<abyssal_xml::Document, BuildError> {
    abyssal_formats::sub_file::read_submarine_file(path).map_err(data)
}

/// Builds the round on a staging world. On a server `shared` sees the simulation when it holds what
/// every client builds for itself or is told with the missions; what comes after that the clients
/// must be told.
pub fn build_multiplayer_round(
    content: &RoundContent,
    setup: &MultiplayerSetup,
    cx: &JobContext,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<MultiplayerRound, BuildError> {
    let plan = Plan::new(
        content,
        &setup.game_mode,
        &setup.missions,
        &setup.level_seed,
    )?;
    // The shuttle's ids follow those of what the missions brought. The server sees which these are
    // only once the simulation runs, and that is made with the shuttle: so it tries again.
    let mut last = setup.mission_ids;
    for _ in 0..ATTEMPTS {
        match build_once(content, setup, &plan, last, cx, shared)? {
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
    setup: &MultiplayerSetup,
    plan: &Plan,
    mission_ids: Option<EntityId>,
    cx: &JobContext,
    shared: &mut dyn FnMut(&Simulation),
) -> Result<Attempt, BuildError> {
    cx.stage(BuildStage::Submarine)?;
    let mut world = World::new();
    let Fleet {
        main,
        second,
        crew_size,
        sub_check,
        refitted,
    } = load_fleet(content, setup, plan, &mut world)?;

    cx.stage(BuildStage::Level)?;
    let GeneratedLevel {
        level: mut round_level,
        data: level_data,
        synced,
        encounters,
    } = build_level(content, setup, plan, &mut world, [main, second], cx)?;
    // A round without submarines is about its outpost.
    let home = { main.or(round_level.start_outpost) }
        .ok_or_else(|| data("the round has neither a submarine nor an outpost"))?;
    if let Some(last) = mission_ids {
        world.ids.leave_room(last);
    }

    // The respawn shuttle is loaded after the level and waits above it.
    cx.stage(BuildStage::Outposts)?;
    let level = round_level.level.as_ref();
    let waiting = level.map_or([[0.0; 2]; 2], |l| {
        [l.start, l.end].map(|p| [p.x as f32, l.height as f32])
    });
    let mut shuttles = [None; 2];
    if let Some(path) = setup.shuttle.as_ref().filter(|_| main.is_some()) {
        let doc = read_sub(path)?;
        let teams = if setup.duel.is_some() { 2 } else { 1 };
        for k in 0..teams {
            let sub = world
                .load_submarine(&doc.root, &content.prefabs, waiting[k])
                .map_err(data)?;
            if k == 1 {
                flip_group(&mut world, &content.prefabs, sub);
            }
            shuttles[k] = Some(sub);
        }
    }
    for sub in &world.submarines {
        for issue in &sub.issues {
            tracing::warn!("{}: {issue}", sub.name);
        }
    }

    let mut exchanges = Exchanges::default();
    for (sub, refitted) in refitted {
        exchange::settle(&mut world, sub, refitted, setup.says(), &mut exchanges);
    }

    cx.stage(BuildStage::ModeStart)?;
    let mut options = SimOptions {
        unsynced_seed: setup.unsynced_seed,
        ..SimOptions::default()
    };
    options.physics.submarine_forces = true;
    options.physics.level_height = round_level.level.as_ref().map_or(0.0, |l| l.height as f32);
    let (mut sim, mut issues) =
        round_level::build_simulation(&world, &content.prefabs, options, &round_level);
    sim.set_round_rules(abyssal_sim::sim::level::RoundRules {
        session: true,
        test_mode: false,
    });
    sim.set_multiplayer(true);
    sim.world_mut().insert_resource(SyncedRng(synced));
    for sub in outpost_subs(&round_level) {
        sim.power_up_outpost(sub);
    }
    super::secure_outposts(&mut sim, &content.outposts, &round_level);
    plan.assign_outposts(content, &mut sim, &round_level);
    let docked = matches!(round_level.placement, Some(Placement::Docked(..)));
    for sub in 0..world.submarines.len() {
        // In a duel also the one at the outpost: the mission itself does it.
        if !docked || setup.duel.is_some() || shuttles.contains(&Some(sub)) {
            sim.neutralize_ballast(sub);
        }
    }
    for sub in [main.filter(|_| !docked), second].into_iter().flatten() {
        sim.enable_maintain_position(sub);
    }
    for (k, shuttle) in shuttles.iter().enumerate() {
        let Some(shuttle) = *shuttle else { continue };
        sim.enable_maintain_position(shuttle);
        let borders = sim.physics().submarine_borders(shuttle);
        let [x, y] = waiting[k];
        sim.prepare_shuttle(shuttle, [x, y + borders.map_or(0.0, |b| b.h as f32)]);
        let types = plan.prefabs().map(|p| p.mission_type.as_str());
        sim.mark_respawn_cabinets(shuttle, types);
    }
    let pvp = setup.duel.is_some();
    sim.set_crew_content(std::sync::Arc::clone(&content.crew), false, pvp);
    if let Some(duel) = &setup.duel {
        duel::begin(&mut sim, duel, main, second);
    }
    // Only the server's bots speak.
    if setup.side == Side::Server {
        let language = content.texts.current.language();
        sim.set_conversations(content.crew.conversations.of(language));
    }

    issues.extend(std::mem::take(&mut round_level.warnings));
    let mut round = BuiltRound {
        mode: RoundMode::Test,
        session: None,
        info: RoundInfo {
            main_sub: home,
            sub_name: world.submarines[home].name.clone(),
            sub_path: Some(setup.sub.clone()),
            level_params: round_level.generation_params.clone(),
            placement: round_level.placement.as_ref().map(|p| format!("{p:?}")),
            issues,
            ..RoundInfo::default()
        },
        records: world,
        sim,
        level: round_level,
        campaign: Default::default(),
    };
    plan.settle(&mut round, &level_data);
    round.campaign.players = setup.players;
    lobby_events::give_content(content, &mut round.sim);
    round_level::populate_shared(content, &mut round.sim, &round.level);
    let mut crew_points = <[Vec<SpawnPoint>; 2]>::default();
    match setup.side {
        Side::Server => {
            plan.start(content, &mut round, &encounters, crew_size);
            let last = missions::last_id(&round.sim, &round.campaign.missions);
            if shuttles[0].is_some() && last != mission_ids {
                return Ok(Attempt::Again(last));
            }
            shared(&round.sim);
            exchanges.supply(&mut round.sim);
            lobby_events::start(content, &mut round, plan, &level_data);
            plan.spawn_npcs(content, &mut round, &setup.level_seed);
            let BuiltRound {
                sim,
                records,
                level,
                ..
            } = &mut round;
            super::corpses::spawn_corpses(content, sim, records, level);
            round_level::populate_beacon(sim, level);
            cx.stage(BuildStage::Supplies)?;
            let mut start = RoundStart::test_mode(home, std::sync::Arc::clone(&content.item_sets));
            start.main_subs = [main, second];
            start.mode.single_player = false;
            start.mode.pvp = pvp;
            start.level = round_level::supply_level(&content.map.level, level);
            sim.place_initial_supplies(&start);
            crew_points = if pvp {
                duel::crew_points(&content.outposts, sim, level, plan.prefabs(), main)
            } else {
                let points = plan.crew_points(content, sim, records, level, home);
                [points, Vec::new()]
            };
        }
        // The missions are filled from what the server tells of them.
        Side::Client => {
            round.campaign.missions.list = plan.missions().map(RoundMission::new).collect();
            round_level::find_beacon(&mut round.sim, &round.level);
            missions::told::prepare(&mut round.view(), content, &encounters, crew_size);
            round.sim.free_ids(&exchanges.left);
        }
    }
    content.outposts.pack();
    let [crew_points, their_points] = crew_points;
    Ok(Attempt::Done(Box::new(MultiplayerRound {
        round,
        shuttle: shuttles[0],
        crew_points,
        later_points: Vec::new(),
        rivals: Rivals {
            sub: second,
            shuttle: shuttles[1],
            crew_points: their_points,
        },
        exchanges,
        sub_check,
        saved_ids: None,
    })))
}

/// The submarines a round begins with.
struct Fleet {
    main: Option<usize>,
    second: Option<usize>,
    crew_size: [i32; 2],
    sub_check: i32,
    /// What perks exchange in which submarine.
    refitted: Vec<(usize, Refitted)>,
}

/// Loads the submarines of the teams, unless the missions are played without any.
fn load_fleet(
    content: &RoundContent,
    setup: &MultiplayerSetup,
    plan: &Plan,
    world: &mut World,
) -> Result<Fleet, BuildError> {
    let mut doc = read_sub(&setup.sub)?;
    let crew_size = abyssal_formats::sub_info::SubInfo::from_root(&setup.sub, &doc.root).crew_size;
    let mut fleet = Fleet {
        main: None,
        second: None,
        crew_size,
        sub_check: 0,
        refitted: Vec::new(),
    };
    if duel::no_submarines(plan.prefabs()) {
        return Ok(fleet);
    }
    let mut refitted = Vec::new();
    let mut load = |path: &Path, root: &mut abyssal_xml::Element, perks: &[u32]| {
        let perks = content.crew.perks.of_numbers(perks);
        let effects = || perks.iter().flat_map(|p| &p.effects);
        let mut new = None;
        if effects().any(|e| matches!(e, PerkEffect::Swap { .. })) {
            let mut raw = read_submarine_raw(path).map_err(data)?;
            let offset = world.ids.next_offset();
            let prefabs = &content.prefabs;
            let done = exchange::refit(&mut raw.root, effects(), setup.says(), offset, prefabs);
            *root = raw.root.to_element();
            new = Some(done);
        }
        perks::install_modules(root, &perks, &content.prefabs);
        let sub = { world.load_submarine(root, &content.prefabs, [0.0, 0.0]) }.map_err(data)?;
        refitted.extend(new.map(|new| (sub, new)));
        Ok::<_, BuildError>(sub)
    };
    let [ours, theirs] = &setup.perks;
    fleet.sub_check = check_value(&doc.root);
    fleet.main = Some(load(&setup.sub, &mut doc.root, ours)?);
    if let Some(duel) = &setup.duel {
        let path = &duel.enemy_sub;
        fleet.second = Some(load(path, &mut read_sub(path)?.root, theirs)?);
    }
    fleet.refitted = refitted;
    Ok(fleet)
}

/// The level of a lobby round as it was generated.
struct GeneratedLevel {
    level: RoundLevel,
    data: LevelData,
    /// The synced stream as generation leaves it.
    synced: MtRandom,
    /// The submarines that came with the missions.
    encounters: Vec<Option<Loaded>>,
}

fn build_level(
    content: &RoundContent,
    setup: &MultiplayerSetup,
    plan: &Plan,
    world: &mut World,
    [main, second]: [Option<usize>; 2],
    cx: &JobContext,
) -> Result<GeneratedLevel, BuildError> {
    let levels = &content.map.level;
    let mut streams = SyncedStreams {
        synced: MtRandom::new(setup.seed).map_err(data)?,
        client_only: None,
    };
    let mut warnings = Vec::new();
    let mut level_data = {
        let mut rng = LevelRng::new(&mut streams, &setup.level_seed, true);
        create_random(
            levels,
            &mut rng,
            &RandomRequest {
                seed: setup.level_seed.clone(),
                difficulty: Some(setup.difficulty),
                biome: setup.biome.clone(),
                require_outpost: plan.outpost,
                pvp_only: setup.duel.is_some(),
                ..RandomRequest::default()
            },
            &mut warnings,
        )
        .map_err(data)?
    };
    plan.adjust(&mut level_data);
    let encounters = plan.load_encounters(content, &level_data, world);
    let unnamed = unnamed_sub_name(content);
    let mut input = round_level::LevelInput {
        level_content: levels,
        prefabs: &content.prefabs,
        outposts: &content.outposts,
        level_objects: content.level_objects.as_deref(),
        unnamed_sub_name: &unnamed,
        data: &level_data,
        forced_outpost_params: None,
        mirror: false,
        main_sub: main,
        rival: duel::rival(second, plan.prefabs()),
        duel: setup.duel.is_some(),
        outpost_choice: { setup.duel.as_ref() }.map(|d| duel::outpost_choice(d, plan.prefabs())),
        start: None,
        end: None,
        campaign: false,
        // Only campaigns start at an outpost on a connection level.
        start_outpost_allowed: false,
        requires_cave: false,
        requires_ruin: false,
        wrecks: crate::level::WreckRequest::default(),
        beacon: crate::level::BeaconRequest::default(),
        game_mode: Some(setup.game_mode.clone()),
        dock: false,
        cancel: Some(cx.cancel_flag()),
    };
    plan.request(content, &mut input);
    if let Some(duel) = &setup.duel {
        input.wrecks.disabled = !duel.wrecks;
        input.wrecks.no_thalamus = !duel.monsters;
    }
    let mut synced = streams.synced;
    let mut level =
        round_level::build_round_level(&input, world, &mut synced).map_err(level_error)?;
    level.warnings.extend(warnings);
    Ok(GeneratedLevel {
        level,
        data: level_data,
        synced,
        encounters,
    })
}
