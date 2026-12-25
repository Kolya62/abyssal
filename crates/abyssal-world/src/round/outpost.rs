// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outposts of a round: the generation request for a campaign location and
//! for the developer options (`play --outpost`, `abyssal outpost`), and the
//! docking of the player sub at round start.
//!
//! Rules: `docs/specs/outpost-generation.md` §3.1 (level outposts), §3.2
//! (parameter choice), §4, §16.2 (docking at round start).
//!
//! Campaign rounds get their outposts from level generation (§3.1, §16.1,
//! inside `crate::level`, see [`super::level`]); this module serves the
//! developer options.

use std::sync::Arc;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::params::{LevelType, LocationType, OutpostGenerationParams};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::MtRandom;
use abyssal_sim::World;
use abyssal_sim::outpost::dock::{Placement, place_sub_at_outpost};
use abyssal_sim::outpost::{
    self, GeneratedOutpost, OutpostLocation, OutpostRequest, choose_params, suitable_params,
};

/// The game mode preset identifier the parameter filter uses (§3.2 a).
pub const SINGLE_PLAYER_CAMPAIGN: &str = "singleplayercampaign";
/// The one of a campaign on a server.
pub const MULTIPLAYER_CAMPAIGN: &str = "multiplayercampaign";

/// What to generate (developer options).
#[derive(Debug, Clone, PartialEq)]
pub struct OutpostOptions {
    /// Seed of the synced stream before generation (like a level seed's
    /// reseed, `random.md` §6.1).
    pub seed: i32,
    /// Parameter set identifier; `None` = the location type's forced set,
    /// else a random suitable set (§3.2).
    pub params: Option<String>,
    /// Location type identifier.
    pub location_type: String,
}

/// The outcome for logs and dumps.
#[derive(Debug, Clone)]
pub struct OutpostReport {
    /// The generated outpost.
    pub outpost: GeneratedOutpost,
    /// How the sub was placed.
    pub placement: Option<Placement>,
    /// Entities of the outpost.
    pub entities: usize,
    /// The parameter set used.
    pub params: Arc<OutpostGenerationParams>,
}

impl OutpostReport {
    /// One log line.
    pub fn summary_line(&self) -> String {
        format!(
            "outpost: parameters {}, {} modules, {} attempts, {} entities{}{}",
            self.outpost.params,
            self.outpost.modules.len(),
            self.outpost.attempts,
            self.entities,
            self.outpost
                .prebuilt
                .as_ref()
                .map(|p| format!(", pre-built {p}"))
                .unwrap_or_default(),
            self.placement
                .as_ref()
                .map(|p| format!(", sub {p:?}"))
                .unwrap_or_default(),
        )
    }
}

/// Why no outpost could be generated.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OutpostBuildError {
    /// The seed cannot seed the stream.
    #[error("bad outpost seed: {0}")]
    Seed(String),
    /// A named parameter set does not exist.
    #[error("no outpost parameter set {0}")]
    NoParams(String),
    /// No parameter set at all.
    #[error("no outpost parameter sets")]
    NoParamSets,
    /// The generator refused.
    #[error(transparent)]
    Generate(#[from] outpost::OutpostError),
}

/// Inputs of one generation.
pub struct OutpostInput<'a> {
    /// Content.
    pub content: &'a OutpostContent,
    /// Prefabs.
    pub prefabs: &'a MapPrefabs,
    /// The synced stream, already reseeded by the caller.
    pub rng: &'a mut MtRandom,
    /// Forced parameter set identifiers in priority order (§3.2 steps 1–3).
    pub forced: Vec<String>,
    /// The location type identifier.
    pub location_type: &'a str,
    /// The location, if known.
    pub location: Option<OutpostLocation>,
    /// Game mode preset for §3.2 a (`None` = all).
    pub game_mode: Option<&'a str>,
    /// The sub to dock and whether docking is allowed (§16.2 step 4).
    pub dock: Option<(usize, bool)>,
    /// `UnspecifiedSubFileName` text (§14 step 1).
    pub unnamed_sub_name: String,
}

/// Chooses the parameters (§3.2), generates the outpost (§4) and docks the
/// sub (§16.2).
pub fn generate_outpost(
    world: &mut World,
    input: OutpostInput<'_>,
) -> Result<OutpostReport, OutpostBuildError> {
    let content = input.content;
    let location_type: Option<Arc<LocationType>> =
        content.location_type(input.location_type).cloned();
    if location_type.is_none() {
        tracing::warn!("unknown location type {}", input.location_type);
    }
    let forced = input
        .forced
        .iter()
        .find_map(|id| content.params_by_id(id).cloned());
    let params = match forced {
        Some(p) => p,
        None => {
            if let Some(id) = input.forced.first()
                && content.params_by_id(id).is_none()
            {
                tracing::warn!("forced outpost parameter set {id} not found");
            }
            let suitable = suitable_params(
                content,
                input.game_mode,
                Some(LevelType::Outpost),
                location_type.as_deref(),
            );
            choose_params(input.rng, &suitable).ok_or(OutpostBuildError::NoParamSets)?
        }
    };
    let req = OutpostRequest {
        content,
        prefabs: input.prefabs,
        params: Arc::clone(&params),
        location_type: location_type.clone(),
        location: input.location,
        only_entrance: false,
        allow_invalid: false,
        level_height: None,
        unnamed_sub_name: input.unnamed_sub_name,
        factions: content.factions.clone(),
        choice: None,
    };
    let generated = outpost::generate(world, input.rng, &req)?;
    for issue in &generated.issues {
        tracing::info!("outpost: {issue}");
    }
    let placement = input.dock.map(|(sub, dock)| {
        place_sub_at_outpost(
            world,
            input.prefabs,
            content,
            location_type.as_deref().map(|t| t.module_ref()),
            sub,
            &generated,
            dock,
        )
    });
    let entities = world.submarines[generated.submarine].entities.len();
    Ok(OutpostReport {
        outpost: generated,
        placement,
        entities,
        params,
    })
}

/// The developer path (`play --outpost`, `abyssal outpost`): generates an
/// outpost with `options` into `world` and docks sub `sub` to it.
pub fn generate_into(
    world: &mut World,
    prefabs: &MapPrefabs,
    content: &OutpostContent,
    options: &OutpostOptions,
    sub: Option<usize>,
) -> Result<OutpostReport, OutpostBuildError> {
    let mut rng =
        MtRandom::new(options.seed).map_err(|e| OutpostBuildError::Seed(e.to_string()))?;
    let forced_by_type = content
        .location_type(&options.location_type)
        .and_then(|t| t.force_outpost_generation_params.clone());
    let forced: Vec<String> = options
        .params
        .iter()
        .cloned()
        .chain(forced_by_type)
        .collect();
    if let Some(id) = &options.params
        && content.params_by_id(id).is_none()
    {
        return Err(OutpostBuildError::NoParams(id.clone()));
    }
    generate_outpost(
        world,
        OutpostInput {
            content,
            prefabs,
            rng: &mut rng,
            forced,
            location_type: &options.location_type,
            location: None,
            game_mode: None,
            dock: sub.map(|s| (s, true)),
            unnamed_sub_name: options.location_type.clone(),
        },
    )
}
