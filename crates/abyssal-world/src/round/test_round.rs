// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The test mode's round (`abyssal play --sub`, later the sub editor's
//! Test): the sub alone (or docked to a generated outpost), the test-mode
//! crew and the initial supplies, plus Abyssal's development options.
//!
//! Rules: `docs/specs/character-info.md` §10 (test-mode crew),
//! `docs/specs/initial-supplies.md` §1.2, §4, §16, `docs/specs/physics.md`
//! §6.4.1 (level-less forces), ADR 0021 §8.
//!
//! Abyssal development option: [`TestLevel`] (`play --level`) generates a
//! level around the test sub (`level-generation.md`, `CreateRandom` level
//! data of §2.1 item 3), which the original's test mode never does.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_core::random::{MtRandom, SyncedStreams};
use abyssal_sim::outpost::dock::Placement;
use abyssal_sim::sim::supplies::RoundStart;
use abyssal_sim::{SimOptions, World};

use super::level::{self as round_level, RoundLevel};
use super::outpost::{OutpostOptions, generate_into};
use super::{BuiltRound, RoundContent, RoundInfo};
use crate::flow::{BuildError, BuildStage, JobContext, RoundMode};
use crate::level::data::{RandomRequest, create_random};
use crate::level::{LevelLocation, LevelRng, LevelType};

/// Which rules the initial supplies use (`initial-supplies.md` §1.2, §16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SuppliesRules {
    /// The sub editor's test mode: non-campaign filters, default set.
    #[default]
    Test,
    /// Campaign filters and the campaign setting's start item set.
    Campaign,
}

/// The test mode's setup (ADR 0021 §8): the sub and the development
/// options.
#[derive(Debug, Clone, PartialEq)]
pub struct TestSetup {
    /// The submarine file (already resolved).
    pub sub: PathBuf,
    /// Power up every reactor at start (`reactor.md` §13).
    pub reactor_on: bool,
    /// The initial supplies' rules; `None` = none.
    pub supplies: Option<SuppliesRules>,
    /// Seed of the synced stream before the supplies are placed.
    pub supplies_seed: Option<i32>,
    /// The campaign setting's start item set (`SuppliesRules::Campaign`).
    pub start_item_set: String,
    /// Seed of the unsynced stream (taken by the caller from the clock or
    /// `--seed`).
    pub unsynced_seed: u32,
    /// Generate an outpost and dock the sub to it.
    pub outpost: Option<OutpostOptions>,
    /// Generate a level around the sub (Abyssal development option).
    pub level: Option<TestLevel>,
}

/// A generated level for the test round (`play --level`): `CreateRandom`
/// level data (`level-generation.md` §2.1 item 3) with plain `outpost`
/// locations at both ends (unknown locations would draw the outpost
/// parameters from every set, end-level and unique outposts included,
/// `outpost-generation.md` §3.2 step 4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TestLevel {
    /// Seed text (empty: drawn from the unsynced seed).
    pub seed: String,
    /// Level generation parameter set identifier (`None`: chosen from the
    /// seed among the connection sets).
    pub params: Option<String>,
    /// Difficulty 0…100 (`None`: drawn).
    pub difficulty: Option<f32>,
    /// Mirror the level.
    pub mirror: bool,
}

fn data(e: impl std::fmt::Display) -> BuildError {
    BuildError::Data(e.to_string())
}

/// Builds the test round on a staging world.
pub fn build_test_round(
    content: &RoundContent,
    setup: TestSetup,
    cx: &JobContext,
) -> Result<BuiltRound, BuildError> {
    cx.stage(BuildStage::Submarine)?;
    let doc = abyssal_formats::sub_file::read_submarine_file(&setup.sub).map_err(data)?;
    let mut world = World::new();
    let index = world
        .load_submarine(&doc.root, &content.prefabs, [0.0, 0.0])
        .map_err(data)?;
    cx.stage(BuildStage::Level)?;
    let round_level = match &setup.level {
        Some(test) => test_level(content, test, setup.unsynced_seed, &mut world, index, cx)?,
        None => RoundLevel::default(),
    };
    cx.stage(BuildStage::Outposts)?;
    let mut outposts = super::outpost_subs(&round_level);
    if round_level.generated() && setup.outpost.is_some() {
        tracing::warn!("--outpost is ignored with --level (the level makes its outposts)");
    } else if let Some(options) = &setup.outpost {
        let report = generate_into(
            &mut world,
            &content.prefabs,
            &content.outposts,
            options,
            Some(index),
        )
        .map_err(data)?;
        tracing::warn!("{}", report.summary_line());
        outposts.push(report.outpost.submarine);
    }
    for sub in &world.submarines {
        for issue in &sub.issues {
            tracing::warn!("{}: {issue}", sub.name);
        }
    }
    // Like the original's sub editor test mode (`physics.md` §6.4.1): the
    // submarine bodies get buoyancy and drag without a level, and every
    // loaded sub's ballast is neutralised once.
    let mut options = SimOptions {
        unsynced_seed: setup.unsynced_seed,
        ..SimOptions::default()
    };
    options.physics.submarine_forces = true;
    options.physics.level_height = round_level.level.as_ref().map_or(0.0, |l| l.height as f32);
    cx.stage(BuildStage::ModeStart)?;
    let (mut sim, mut issues) =
        round_level::build_simulation(&world, &content.prefabs, options, &round_level);
    // The test round has a session. The original's test mode never has a
    // level; Abyssal's `--level` test round counts as a normal round for
    // the level rules (depth damage), an Abyssal choice.
    sim.set_round_rules(abyssal_sim::sim::level::RoundRules {
        session: true,
        test_mode: !round_level.generated(),
    });
    // Every outpost powers up (`outpost-generation.md` §17).
    for &sub in &outposts {
        let report = sim.power_up_outpost(sub);
        tracing::info!(
            "outpost {sub} powered up: {} reactors, {} powered items",
            report.reactors,
            report.items
        );
    }
    super::secure_outposts(&mut sim, &content.outposts, &round_level);
    if setup.reactor_on {
        let n = sim.power_up_reactors();
        tracing::info!("powered up {n} reactor(s) (--reactor-on)");
    }
    if !matches!(round_level.placement, Some(Placement::Docked(..))) {
        for sub in 0..world.submarines.len() {
            sim.neutralize_ballast(sub);
        }
        // `outpost-generation.md` §16.2: not without a level (step 1).
        if round_level.generated() {
            sim.enable_maintain_position(index);
        }
    }
    cx.stage(BuildStage::Crew)?;
    // The sub editor's test mode (`character-info.md` §10).
    sim.set_crew_content(Arc::clone(&content.crew), false, false);
    let crew = sim.init_test_crew(&content.characters, index);
    for &id in &crew {
        if let Some(info) = sim.character_info(id) {
            tracing::info!(
                "crew: {} ({}) {}",
                info.name,
                info.job.as_ref().map_or("no job", |j| j.identifier()),
                id.0
            );
        }
    }
    round_level::populate(content, &mut sim, &world, &round_level);
    cx.stage(BuildStage::Supplies)?;
    if let Some(rules) = setup.supplies {
        if let Some(seed) = setup.supplies_seed {
            sim.reseed_synced(seed);
        }
        let mut start = RoundStart::test_mode(index, Arc::clone(&content.item_sets));
        if rules == SuppliesRules::Campaign {
            start.mode.campaign = true;
            start.start_item_set = Some(setup.start_item_set.clone());
        }
        start.level = round_level::supply_level(&content.map.level, &round_level);
        sim.place_initial_supplies(&start);
    }
    for issue in sim.physics().issues() {
        tracing::warn!("physics: {issue}");
    }
    issues.extend(round_level.warnings.iter().cloned());
    let sub_name = world.submarines[index].name.clone();
    // The trees of the modules it was made of are not needed again.
    content.outposts.pack();
    Ok(BuiltRound {
        mode: RoundMode::Test,
        session: None,
        records: world,
        sim,
        info: RoundInfo {
            main_sub: index,
            controlled: crew.first().copied(),
            crew,
            sub_name,
            sub_path: Some(setup.sub),
            level_params: round_level.generation_params.clone(),
            placement: round_level.placement.as_ref().map(|p| format!("{p:?}")),
            issues,
            ..RoundInfo::default()
        },
        level: round_level,
        campaign: Default::default(),
    })
}

/// Generates the `--level` level into `world` (the sub at `main`).
fn test_level(
    content: &RoundContent,
    test: &TestLevel,
    unsynced_seed: u32,
    world: &mut World,
    main: usize,
    cx: &JobContext,
) -> Result<RoundLevel, BuildError> {
    let levels = &content.map.level;
    let params = match &test.params {
        Some(id) => Some(
            levels
                .params(id)
                .cloned()
                .ok_or_else(|| data(format!("unknown level generation parameters \"{id}\"")))?,
        ),
        None => None,
    };
    let seed = if test.seed.is_empty() {
        unsynced_seed.to_string()
    } else {
        test.seed.clone()
    };
    let mut streams = SyncedStreams {
        synced: MtRandom::from_u32(unsynced_seed),
        client_only: None,
    };
    let mut warnings = Vec::new();
    let level_data = {
        let mut rng = LevelRng::new(&mut streams, &seed, true);
        create_random(
            levels,
            &mut rng,
            &RandomRequest {
                seed,
                difficulty: test.difficulty,
                biome: params
                    .as_ref()
                    .and_then(|p| p.biomes.first().cloned())
                    .unwrap_or_default(),
                params,
                ..RandomRequest::default()
            },
            &mut warnings,
        )
        .map_err(data)?
    };
    for w in &warnings {
        tracing::warn!("level data: {w}");
    }
    let location = LevelLocation {
        location_type: "outpost".to_owned(),
        has_outpost: true,
        ..LevelLocation::default()
    };
    let input = round_level::LevelInput {
        level_content: levels,
        prefabs: &content.prefabs,
        outposts: &content.outposts,
        level_objects: content.level_objects.as_deref(),
        unnamed_sub_name: "",
        data: &level_data,
        forced_outpost_params: None,
        mirror: test.mirror,
        main_sub: Some(main),
        rival: None,
        duel: false,
        outpost_choice: None,
        start: Some(location.clone()),
        end: Some(location),
        campaign: false,
        start_outpost_allowed: true,
        requires_cave: false,
        requires_ruin: false,
        wrecks: crate::level::WreckRequest::default(),
        beacon: crate::level::BeaconRequest::default(),
        game_mode: None,
        dock: level_data.level_type == LevelType::Outpost,
        cancel: Some(cx.cancel_flag()),
    };
    let mut synced = streams.synced.clone();
    round_level::build_round_level(&input, world, &mut synced).map_err(|e| match e {
        round_level::RoundLevelError::Generation(crate::level::LevelGenError::Cancelled) => {
            BuildError::Cancelled
        }
        e => data(e),
    })
}
