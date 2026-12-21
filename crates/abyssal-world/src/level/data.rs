// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level data: the record a level is generated from, and the ways it is
//! made (from a map connection, from a location, at random).
//!
//! Rules: `docs/specs/level-generation.md` §2.1, `docs/specs/campaign-map.md`
//! §5.1–§5.3 (the campaign map builds its saved level records from the
//! same constructor fields). The XML form is read and written with the
//! campaign map (`map::save`); `map::model::LevelData::to_generation_data`
//! resolves such a record into a [`LevelData`] (§2.1 item 4).

use std::sync::Arc;

use abyssal_core::random::{GameRng, MtRandom, string_to_int};

use super::math::{inverse_lerp, lerp};
use super::params::{
    Biome, ChoiceError, ChoiceRequest, LevelGenContent, LevelGenerationParams, LevelType,
    ParamStream, choose_params,
};
use super::rng::LevelRng;

/// The record a level is generated from (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelData {
    /// Seed text; all synced generation randomness derives from `SH(seed)`.
    pub seed: String,
    /// Level type.
    pub level_type: LevelType,
    /// Difficulty 0–100.
    pub difficulty: f32,
    /// Biome.
    pub biome: Arc<Biome>,
    /// Generation parameters.
    pub params: Arc<LevelGenerationParams>,
    /// Size (W, H).
    pub size: (i32, i32),
    /// Display units of depth at the level's top.
    pub initial_depth: i32,
    /// Has a beacon station.
    pub has_beacon_station: bool,
    /// The beacon is active.
    pub is_beacon_active: bool,
    /// Has hunting grounds.
    pub has_hunting_grounds: bool,
    /// Originally had hunting grounds.
    pub originally_had_hunting_grounds: bool,
    /// Written by generation (§4.1).
    pub min_main_path_width: Option<i32>,
}

/// `Round(v, d)`: toward zero to a multiple of `d`, in float (§2.1).
pub fn round_to(v: f32, d: f32) -> f32 {
    if v >= 0.0 {
        (v / d).floor() * d
    } else {
        (v / d).ceil() * d
    }
}

/// The size from a width and the parameter set's height (§2.1).
pub fn rounded_size(width: i32, params: &LevelGenerationParams) -> (i32, i32) {
    (
        round_to(width as f32, 2000.0) as i32,
        round_to(params.height as f32, 2000.0) as i32,
    )
}

impl LevelData {
    /// Crush depth in display units: `max(H, 3500 ÷ 0.01) − initial depth`
    /// in float (§2.1).
    pub fn crush_depth(&self) -> f32 {
        (self.size.1 as f32).max(3500.0 / 0.01f32) - self.initial_depth as f32
    }

    /// Real-world crush depth in metres: `max(H × 0.01, 3500)`.
    pub fn real_world_crush_depth(&self) -> f32 {
        (self.size.1 as f32 * 0.01).max(3500.0)
    }
}

/// Why a level data record could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LevelDataError {
    /// The parameter choice failed.
    #[error(transparent)]
    Choice(#[from] ChoiceError),
    /// No biome exists.
    #[error("no biomes are loaded")]
    NoBiome,
    /// The biome of the record does not exist.
    #[error("unknown biome \"{0}\"")]
    UnknownBiome(String),
    /// The seed hashes to `int.MinValue`.
    #[error("the seed cannot seed the generator")]
    Seed,
}

/// The fields the map-driven constructors compute (§2.1 items 1–2,
/// `campaign-map.md` §5.1–§5.2). Shared by [`LevelData`] and the campaign
/// map's saved level records.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelDataFields {
    /// Seed text.
    pub seed: String,
    /// Level type.
    pub level_type: LevelType,
    /// The chosen parameter set; `None` when nothing could be chosen (the
    /// sizes then come from the parameter defaults, as the map keeps them).
    pub params: Option<Arc<LevelGenerationParams>>,
    /// Size (W, H), multiples of 2000.
    pub size: (i32, i32),
    /// Initial depth.
    pub initial_depth: i32,
    /// Has hunting grounds (connections; "originally had" is the same).
    pub has_hunting_grounds: bool,
    /// Has a beacon station (connections).
    pub has_beacon_station: bool,
}

/// The map inputs of a connection level (§2.1 item 1; `campaign-map.md`
/// §5.2).
#[derive(Debug, Clone, Copy)]
pub struct ConnectionInput<'a> {
    /// First location's level seed.
    pub seed_a: &'a str,
    /// Second location's level seed.
    pub seed_b: &'a str,
    /// The connection's biome identifier.
    pub biome: &'a str,
    /// The connection's difficulty.
    pub difficulty: f32,
    /// The two locations' biomes differ.
    pub transition: bool,
    /// Map generation parameters: small connection length.
    pub small_length: f32,
    /// Large connection length.
    pub large_length: f32,
    /// This connection's stored length.
    pub length: f32,
    /// `HuntingGroundsDifficultyThreshold`.
    pub hunting_grounds_threshold: f32,
    /// `MaxHuntingGroundsProbability`.
    pub max_hunting_grounds_probability: f32,
    /// The larger `BeaconStationChance` of the two locations' types.
    pub beacon_station_chance: f32,
}

/// A dedicated generator `MT(SH(seed))`.
fn dedicated(seed: &str) -> Result<MtRandom, LevelDataError> {
    MtRandom::new(string_to_int(seed)).map_err(|_| LevelDataError::Seed)
}

/// `trunc(lerp(min, max, (float)NextDouble()))`.
fn depth_draw(g: &mut MtRandom, params: &LevelGenerationParams) -> i32 {
    let t = g.next_double() as f32;
    lerp(
        params.initial_depth_min as f32,
        params.initial_depth_max as f32,
        t,
    ) as i32
}

/// The parameter choice of the constructors: `None` (reported) when no
/// set can be chosen; a bad seed is an error.
fn choose_or_none(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    seed: &str,
    req: ChoiceRequest<'_>,
    warnings: &mut Vec<String>,
) -> Result<Option<Arc<LevelGenerationParams>>, LevelDataError> {
    match choose_params(content, rng, seed, req, warnings) {
        Ok(p) => Ok(Some(p)),
        Err(ChoiceError::Seed) => Err(LevelDataError::Seed),
        Err(e) => {
            warnings.push(format!("{e}; seed \"{seed}\""));
            Ok(None)
        }
    }
}

/// The initial depth a level data gets from its seed and parameter set:
/// the second dedicated draw for outposts, the first for connections.
pub fn initial_depth(
    params: &LevelGenerationParams,
    seed: &str,
    level_type: LevelType,
) -> Result<i32, LevelDataError> {
    let mut g = dedicated(seed)?;
    if level_type == LevelType::Outpost {
        g.next_double();
    }
    Ok(depth_draw(&mut g, params))
}

/// The fields of a connection level (§2.1 item 1). Reseeds `rng` with the
/// level seed (the parameter choice).
pub fn connection_fields(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    input: &ConnectionInput<'_>,
    warnings: &mut Vec<String>,
) -> Result<LevelDataFields, LevelDataError> {
    let seed = format!("{}{}", input.seed_a, input.seed_b);
    let params = choose_or_none(
        content,
        rng,
        &seed,
        ChoiceRequest {
            level_type: LevelType::LocationConnection,
            difficulty: input.difficulty,
            biome: input.biome,
            pvp_only: false,
            transition: input.transition,
        },
        warnings,
    )?;
    let defaults = LevelGenerationParams::default();
    let p = params.as_deref().unwrap_or(&defaults);
    // `InverseLerp` gives 1 at or beyond Large when Large = Small
    // (campaign-map.md §5.2).
    let factor = inverse_lerp(input.small_length, input.large_length, input.length);
    let width = lerp(p.min_width as f32, p.max_width as f32, factor) as i32;
    let mut g = dedicated(&seed)?;
    let initial_depth = depth_draw(&mut g, p);
    let (mut hunting, mut beacon) = (false, false);
    let end_biome = content.biome(input.biome).is_some_and(|b| b.is_end_biome);
    if !end_biome {
        // The product in float, the comparison in double.
        let limit = inverse_lerp(input.hunting_grounds_threshold, 100.0, input.difficulty)
            * input.max_hunting_grounds_probability;
        hunting = g.next_double() < f64::from(limit);
        if !hunting {
            beacon = g.next_double() < f64::from(input.beacon_station_chance);
        }
    }
    Ok(LevelDataFields {
        size: rounded_size(width, p),
        seed,
        level_type: LevelType::LocationConnection,
        params,
        initial_depth,
        has_hunting_grounds: hunting,
        has_beacon_station: beacon,
    })
}

/// The fields of a location's outpost level (§2.1 item 2): seed = name
/// identifier followed by the location's index. Reseeds `rng`.
pub fn location_fields(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    name_identifier: &str,
    index: usize,
    biome: &str,
    difficulty: f32,
    warnings: &mut Vec<String>,
) -> Result<LevelDataFields, LevelDataError> {
    let seed = format!("{name_identifier}{index}");
    let params = choose_or_none(
        content,
        rng,
        &seed,
        ChoiceRequest {
            level_type: LevelType::Outpost,
            difficulty,
            biome,
            pvp_only: false,
            transition: false,
        },
        warnings,
    )?;
    let defaults = LevelGenerationParams::default();
    let p = params.as_deref().unwrap_or(&defaults);
    let mut g = dedicated(&seed)?;
    let d1 = g.next_double() as f32;
    let width = lerp(p.min_width as f32, p.max_width as f32, d1) as i32;
    let initial_depth = depth_draw(&mut g, p);
    Ok(LevelDataFields {
        size: rounded_size(width, p),
        seed,
        level_type: LevelType::Outpost,
        params,
        initial_depth,
        has_hunting_grounds: false,
        has_beacon_station: false,
    })
}

impl LevelData {
    /// A level data record from constructor fields; the parameter set and
    /// the biome must exist.
    pub fn from_fields(
        fields: LevelDataFields,
        biome: Arc<Biome>,
        difficulty: f32,
    ) -> Result<Self, LevelDataError> {
        let params = fields
            .params
            .ok_or_else(|| ChoiceError::NoneSuitable(biome.identifier.clone()))?;
        Ok(Self {
            seed: fields.seed,
            level_type: fields.level_type,
            difficulty,
            biome,
            params,
            size: fields.size,
            initial_depth: fields.initial_depth,
            has_beacon_station: fields.has_beacon_station,
            is_beacon_active: false,
            has_hunting_grounds: fields.has_hunting_grounds,
            originally_had_hunting_grounds: fields.has_hunting_grounds,
            min_main_path_width: None,
        })
    }
}

/// A connection level (§2.1 item 1).
pub fn from_connection(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    input: &ConnectionInput<'_>,
    warnings: &mut Vec<String>,
) -> Result<LevelData, LevelDataError> {
    let biome = content
        .biome(input.biome)
        .cloned()
        .ok_or_else(|| LevelDataError::UnknownBiome(input.biome.to_owned()))?;
    let fields = connection_fields(content, rng, input, warnings)?;
    LevelData::from_fields(fields, biome, input.difficulty)
}

/// An outpost level of a location (§2.1 item 2).
pub fn from_location(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    name_identifier: &str,
    index: usize,
    biome: Arc<Biome>,
    difficulty: f32,
    warnings: &mut Vec<String>,
) -> Result<LevelData, LevelDataError> {
    let fields = location_fields(
        content,
        rng,
        name_identifier,
        index,
        &biome.identifier,
        difficulty,
        warnings,
    )?;
    LevelData::from_fields(fields, biome, difficulty)
}

/// The inputs of `CreateRandom` (§2.1 item 3).
#[derive(Debug, Clone, Default)]
pub struct RandomRequest {
    /// Seed text; empty = drawn.
    pub seed: String,
    /// Fixed difficulty.
    pub difficulty: Option<f32>,
    /// Fixed parameters.
    pub params: Option<Arc<LevelGenerationParams>>,
    /// Biome id (empty or `Random` = any).
    pub biome: String,
    /// An outpost is required.
    pub require_outpost: bool,
    /// PvP sets only.
    pub pvp_only: bool,
}

/// `CreateRandom` (§2.1 item 3). Mission adjustments (step 10) are the
/// caller's (missions spec).
pub fn create_random(
    content: &LevelGenContent,
    rng: &mut LevelRng<'_>,
    req: &RandomRequest,
    warnings: &mut Vec<String>,
) -> Result<LevelData, LevelDataError> {
    let seed = if req.seed.is_empty() {
        rng.range_i(0, i32::MAX, "data.seed").to_string()
    } else {
        req.seed.clone()
    };
    rng.set_seed(&seed);
    rng.reset().map_err(|_| LevelDataError::Seed)?;
    let level_type = match &req.params {
        Some(p) => p.level_type,
        None if req.require_outpost => LevelType::Outpost,
        None => LevelType::LocationConnection,
    };
    let difficulty = match req.difficulty {
        Some(d) => d,
        None => rng.range_f(30.0, 80.0, "data.difficulty"),
    };
    let mut biome = if !req.biome.is_empty() && !req.biome.eq_ignore_ascii_case("random") {
        content.biome(&req.biome).cloned()
    } else {
        None
    };
    let params = match &req.params {
        Some(p) => Arc::clone(p),
        None => choose_params(
            content,
            rng,
            &seed,
            ChoiceRequest {
                level_type,
                difficulty,
                biome: &req.biome,
                pvp_only: req.pvp_only,
                transition: false,
            },
            warnings,
        )?,
    };
    if biome.is_none() {
        let sorted = content.biomes_by_numeric_id();
        // Abyssal uses numeric-id order for the original's collection order.
        biome = sorted
            .iter()
            .find(|b| params.lists_biome(&b.identifier))
            .map(|b| Arc::clone(b));
        if biome.is_none() {
            biome = rng
                .pick(sorted.len(), "data.biome")
                .map(|i| Arc::clone(sorted[i]));
        }
    }
    let biome = biome.ok_or(LevelDataError::NoBiome)?;
    let factor = rng.range_f(0.0, 1.0, "data.size");
    let width = lerp(params.min_width as f32, params.max_width as f32, factor) as i32;
    let initial_depth = lerp(
        params.initial_depth_min as f32,
        params.initial_depth_max as f32,
        factor,
    ) as i32;
    let (mut beacon, mut active) = (false, false);
    if level_type == LevelType::LocationConnection {
        let b = rng.range_f(0.0, 1.0, "data.beacon");
        beacon = b < 0.5;
        active = b > 0.25;
    }
    Ok(LevelData {
        seed,
        level_type,
        difficulty,
        biome,
        size: rounded_size(width, &params),
        params,
        initial_depth,
        has_beacon_station: beacon,
        is_beacon_active: active,
        has_hunting_grounds: false,
        originally_had_hunting_grounds: false,
        min_main_path_width: None,
    })
}
