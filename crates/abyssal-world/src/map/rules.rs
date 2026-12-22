// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rules shared by generation, the campaign start and loading: difficulty,
//! random location types and factions, type changes, initial missions and
//! crack-line draws.
//!
//! Rules: `docs/specs/campaign-map.md` §3, §4.15.

use abyssal_core::random::{GameRng, MtRandom, random_index, range_f32, weighted_index};

use super::MapError;
use super::content::{Biome, FactionSpec, LocationTypeDef, MapContent, MapGenerationParams};
use super::model::{InitialMission, Location};
use super::names::{MapTexts, display_name};

/// `difficulty(x, biome)` (§3.3); `m` is the level difficulty multiplier.
pub fn difficulty_at(x: f32, width: i32, biome: Option<&Biome>, m: f32) -> f32 {
    let d = x / width as f32 * 100.0;
    match biome {
        Some(b) => {
            let inv = 1.0 / b.max_zone() as f32;
            let d = d * (1.0 - inv * (1.0 - m));
            clamp_xna(d, b.min_difficulty, b.adjusted_max_difficulty())
        }
        None => clamp_xna(d, 0.0, 100.0),
    }
}

/// XNA's clamp: the maximum is applied first, then the minimum (no panic
/// when min > max).
pub fn clamp_xna(v: f32, min: f32, max: f32) -> f32 {
    let v = if v > max { max } else { v };
    if v < min { min } else { v }
}

/// Random location type for a zone and biome (§3.4): one weighted draw
/// over the candidates in numeric-id order.
pub fn random_location_type(
    content: &MapContent,
    rng: &mut impl GameRng,
    zone: i32,
    biome: Option<&str>,
) -> Result<usize, MapError> {
    if biome.is_none() {
        tracing::error!("map: no biome for zone {zone}");
    }
    let cand: Vec<usize> = content
        .types_by_numeric_id()
        .into_iter()
        .filter(|i| {
            content.location_types[*i]
                .area_settings
                .iter()
                .any(|s| s.matches(zone, biome))
        })
        .collect();
    if cand.is_empty() {
        return Err(MapError::Generation(format!(
            "no location type can appear in zone {zone} / biome {biome:?}"
        )));
    }
    let weights: Vec<f32> = cand
        .iter()
        .map(|i| {
            content.location_types[*i]
                .commonness_for(zone, biome)
                .unwrap_or(0.0)
        })
        .collect();
    weighted_index(rng, &weights)
        .map(|k| cand[k])
        .ok_or_else(|| MapError::Generation(format!("no location type picked in zone {zone}")))
}

/// Random faction (§3.7): one weighted draw over the factions in
/// identifier order plus a "none" entry filling up to 100.
pub fn random_faction(
    content: &MapContent,
    rng: &mut impl GameRng,
    secondary: bool,
) -> Option<String> {
    let order = content.factions_by_identifier();
    let mut weights: Vec<f32> = order
        .iter()
        .map(|i| {
            let f = &content.factions[*i];
            if secondary {
                f.secondary_percentage
            } else {
                f.primary_percentage
            }
        })
        .collect();
    let sum = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
    if sum < 100.0 {
        weights.push(100.0 - sum);
    }
    let k = weighted_index(rng, &weights)?;
    order
        .get(k)
        .map(|i| content.factions[*i].identifier.clone())
}

/// Initial missions of a location type (§3.8): one pick per non-empty list.
pub fn initial_missions(ty: &LocationTypeDef, rng: &mut impl GameRng) -> Vec<InitialMission> {
    let mut out = Vec::new();
    if let Some(i) = random_index(rng, ty.mission_identifiers.len()) {
        out.push(InitialMission::Identifier(
            ty.mission_identifiers[i].clone(),
        ));
    }
    if let Some(i) = random_index(rng, ty.mission_tags.len()) {
        out.push(InitialMission::Tag(ty.mission_tags[i].clone()));
    }
    out
}

/// Draws of one crack line (§4.15): `2^iterations − 1` ranges.
pub fn crack_line_draws(rng: &mut MtRandom, length: f32, params: &MapGenerationParams) {
    let it = (f64::from(length * params.connection_indicator_iteration_multiplier)).sqrt() as i32;
    let it = it.clamp(0, 5);
    let offset = length * params.connection_indicator_displacement_multiplier;
    for _ in 0..((1u32 << it) - 1) {
        range_f32(rng, -offset, offset);
    }
}

/// Fixed faction of a type (§3.6 step 3): `None` = leave the location's.
fn fixed_faction(content: &MapContent, spec: &FactionSpec) -> Option<Option<String>> {
    match spec {
        FactionSpec::Random => None,
        FactionSpec::NoFaction => Some(None),
        FactionSpec::Named(f) => match content.faction(f) {
            Some(def) => Some(Some(def.identifier.clone())),
            None => {
                tracing::error!("map: unknown faction \"{f}\"");
                Some(None)
            }
        },
    }
}

/// Applies the type's fixed factions (§3.6 step 3).
pub fn apply_fixed_factions(content: &MapContent, loc: &mut Location, ty: &LocationTypeDef) {
    if let Some(f) = fixed_faction(content, &ty.faction) {
        loc.faction = f;
    }
    if let Some(f) = fixed_faction(content, &ty.secondary_faction) {
        loc.secondary_faction = f;
    }
}

/// Options of a type change (§3.6).
#[derive(Debug, Clone, Copy)]
pub struct ChangeTypeOptions {
    /// Create (rebuild) stores; else clear them.
    pub create_stores: bool,
    /// Unlock the initial missions (unsynced).
    pub unlock_missions: bool,
    /// The location is critically radiated.
    pub critically_radiated: bool,
}

/// Changes a location's type (§3.6). Random factions and initial missions
/// draw from `unsynced`; the missions are only picked, the caller unlocks
/// them with `missions::settle` once the map is consistent. Stores are data
/// the store system owns: clearing drops the records, creating is left to
/// that system (`crate::store`).
pub fn change_type(
    content: &MapContent,
    texts: &dyn MapTexts,
    loc: &mut Location,
    type_index: usize,
    opts: ChangeTypeOptions,
    unsynced: &mut MtRandom,
) {
    let Some(ty) = content.location_types.get(type_index) else {
        tracing::error!("map: missing location type");
        return;
    };
    if loc.is_type(&ty.identifier) {
        return;
    }
    loc.location_type = ty.identifier.clone();
    if let Some(forced) = &ty.forced_name {
        loc.name_identifier = forced.clone();
        loc.raw_name = None;
    }
    loc.display_name = display_name(
        Some(ty),
        &loc.name_identifier,
        loc.raw_name.as_deref(),
        loc.name_format_index,
        texts,
    );
    apply_fixed_factions(content, loc, ty);
    loc.previous_faction = loc.faction.clone();
    if ty.friendly_outpost() {
        if !ty.faction.is_fixed() && loc.faction.is_none() {
            loc.faction = random_faction(content, unsynced, false);
        }
        if !ty.secondary_faction.is_fixed() && loc.secondary_faction.is_none() {
            loc.secondary_faction = random_faction(content, unsynced, true);
        }
    } else {
        if !ty.faction.is_fixed() {
            loc.faction = None;
        }
        if !ty.secondary_faction.is_fixed() {
            loc.secondary_faction = None;
        }
    }
    loc.initial_population = -1;
    loc.base_population = -1;
    if opts.unlock_missions && !opts.critically_radiated {
        let picks = initial_missions(ty, unsynced);
        loc.initial_missions.extend(picks);
    }
    if opts.create_stores {
        // The store system rebuilds when it next runs with its content
        // (`store.md` §3.7.1, §3.7.5).
        loc.stores.rebuild_requested = true;
    } else {
        clear_stores(loc);
    }
}

/// Drops the location's store records (§9.2 "Clear stores"; the lifetime
/// supply stays, `store.md` §3.7.4).
pub fn clear_stores(loc: &mut Location) {
    crate::store::clear_stores(&mut loc.stores);
}
