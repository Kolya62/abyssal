// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level data of locations and connections, and the choice of level
//! generation parameters.
//!
//! Rules: `docs/specs/campaign-map.md` §5. The choice and the constructor
//! arithmetic are level generation's (`crate::level::params`,
//! `crate::level::data`); this module adapts them to the map's records.

use std::sync::Arc;

use abyssal_core::random::{MtRandom, string_to_int};

use super::MapError;
use super::content::{LevelGenerationParams, LevelType, MapContent};
use super::model::LevelData;
use crate::level::data::{self, ConnectionInput, LevelDataError, LevelDataFields};
use crate::level::params::{self, ChoiceError, ChoiceRequest};

/// Replaces the synced stream by `MT(SH(seed))` (`random.md` §6.1).
pub fn reseed(synced: &mut MtRandom, seed: &str) -> Result<(), MapError> {
    *synced = MtRandom::new(string_to_int(seed)).map_err(|_| MapError::Seed(seed.to_owned()))?;
    Ok(())
}

/// `a + (b − a) × t` in float.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `(v − a) / (b − a)` clamped to 0…1, in float.
pub fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    ((v - a) / (b - a)).clamp(0.0, 1.0)
}

/// Rounds toward zero to a multiple of 2000 (float division, §5).
pub fn trunc_to_grid(v: i32) -> i32 {
    let q = v as f32 / 2000.0;
    let r = if q >= 0.0 { q.floor() } else { q.ceil() };
    (r * 2000.0) as i32
}

/// Chooses a level generation parameter set (§5.3) with the shared
/// choice of level generation (`level::params::choose_params`). Reseeds
/// the synced stream with `seed` and makes one weighted pick. Returns the
/// index into `content.level.params`, or `None` (reported) when nothing can
/// be picked.
pub fn choose_params(
    content: &MapContent,
    synced: &mut MtRandom,
    seed: &str,
    level_type: LevelType,
    difficulty: f32,
    biome: &str,
    transition: bool,
) -> Result<Option<usize>, MapError> {
    let mut warnings = Vec::new();
    let chosen = params::choose_params(
        &content.level,
        synced,
        seed,
        ChoiceRequest {
            level_type,
            difficulty,
            biome,
            pvp_only: false,
            transition,
        },
        &mut warnings,
    );
    log_warnings(&warnings);
    match chosen {
        Ok(p) => Ok(content.level.params.iter().position(|q| Arc::ptr_eq(q, &p))),
        Err(ChoiceError::Seed) => Err(MapError::Seed(seed.to_owned())),
        Err(e) => {
            tracing::error!("map: {e} (seed \"{seed}\")");
            Ok(None)
        }
    }
}

fn log_warnings(warnings: &[String]) {
    for w in warnings {
        tracing::error!("map: {w}");
    }
}

fn data_error(seed: &str, e: LevelDataError) -> MapError {
    match e {
        LevelDataError::Seed => MapError::Seed(seed.to_owned()),
        other => MapError::Generation(other.to_string()),
    }
}

fn empty_level(fields: LevelDataFields, difficulty: f32, biome: &str) -> LevelData {
    LevelData {
        seed: fields.seed,
        level_type: fields.level_type,
        difficulty,
        biome: biome.to_owned(),
        generation_params: fields
            .params
            .map(|p| p.identifier.clone())
            .unwrap_or_default(),
        size: [fields.size.0, fields.size.1],
        initial_depth: fields.initial_depth,
        has_beacon_station: fields.has_beacon_station,
        is_beacon_active: false,
        has_hunting_grounds: fields.has_hunting_grounds,
        originally_had_hunting_grounds: fields.has_hunting_grounds,
        forced_outpost_params: None,
        event_history: Vec::new(),
        non_repeatable_events: Vec::new(),
        finished_events: Vec::new(),
        exhausted_event_sets: Vec::new(),
        events_exhausted: false,
        finished_source: None,
        source: None,
    }
}

/// The initial depth a level data gets from its seed and parameter set
/// (§5.1: second draw for outposts; §5.2: first draw for connections).
pub fn initial_depth(
    params: &LevelGenerationParams,
    seed: &str,
    level_type: LevelType,
) -> Result<i32, MapError> {
    data::initial_depth(params, seed, level_type).map_err(|e| data_error(seed, e))
}

/// Level data of a location (§5.1): seed = name identifier + list index.
pub fn location_level(
    content: &MapContent,
    synced: &mut MtRandom,
    name_identifier: &str,
    index: usize,
    biome: &str,
    difficulty: f32,
) -> Result<LevelData, MapError> {
    let mut warnings = Vec::new();
    let fields = data::location_fields(
        &content.level,
        synced,
        name_identifier,
        index,
        biome,
        difficulty,
        &mut warnings,
    );
    log_warnings(&warnings);
    let fields = fields.map_err(|e| data_error(&format!("{name_identifier}{index}"), e))?;
    Ok(empty_level(fields, difficulty, biome))
}

/// Inputs of a connection's level data (§5.2).
#[derive(Debug, Clone, Copy)]
pub struct ConnectionLevelInput<'a> {
    /// Level seed of the first location.
    pub first_seed: &'a str,
    /// Level seed of the second location.
    pub second_seed: &'a str,
    /// The two locations' biomes differ.
    pub transition: bool,
    /// Connection biome.
    pub biome: &'a str,
    /// Connection difficulty.
    pub difficulty: f32,
    /// Stored connection length.
    pub length: f32,
    /// The larger `beaconstationchance` of the two ends' types.
    pub beacon_chance: f32,
}

/// Level data of a connection (§5.2).
pub fn connection_level(
    content: &MapContent,
    synced: &mut MtRandom,
    input: ConnectionLevelInput<'_>,
) -> Result<LevelData, MapError> {
    let p = &content.params;
    let mut warnings = Vec::new();
    let fields = data::connection_fields(
        &content.level,
        synced,
        &ConnectionInput {
            seed_a: input.first_seed,
            seed_b: input.second_seed,
            biome: input.biome,
            difficulty: input.difficulty,
            transition: input.transition,
            small_length: p.small_level_connection_length,
            large_length: p.large_level_connection_length,
            length: input.length,
            hunting_grounds_threshold: p.hunting_grounds_difficulty_threshold,
            max_hunting_grounds_probability: p.max_hunting_grounds_probability,
            beacon_station_chance: input.beacon_chance,
        },
        &mut warnings,
    );
    log_warnings(&warnings);
    let seed = format!("{}{}", input.first_seed, input.second_seed);
    let fields = fields.map_err(|e| data_error(&seed, e))?;
    Ok(empty_level(fields, input.difficulty, input.biome))
}
