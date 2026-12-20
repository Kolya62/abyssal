// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Health configuration of a species: the `<Health>` elements and their
//! limb healths.
//!
//! Rules: `docs/specs/character-health.md` §2.1 (attributes and the choice
//! among several elements), §2.2 (limb healths and vitality multipliers),
//! §2.4 (no `<Health>`).

use abyssal_core::random::{MtRandom, string_to_int, weighted_index};
use abyssal_xml::{Element, values};

use super::read::{Reader, serialized_f32};

/// Display units → real-world metres (`physics.md`).
const DISPLAY_TO_REAL: f32 = 1.0 / 100.0;

/// Health parameters of one `<Health>` element (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct HealthParams {
    /// `vitality`: unmodified max vitality.
    pub vitality: f32,
    /// `minvitality`: death threshold of characters without a job.
    pub min_vitality: f32,
    /// `doesbleed`.
    pub does_bleed: bool,
    /// `crushdepth` (real-world metres).
    pub crush_depth: f32,
    /// `usehealthwindow`.
    pub use_health_window: bool,
    /// `bleedingreduction` per second.
    pub bleeding_reduction: f32,
    /// `burnreduction` per second.
    pub burn_reduction: f32,
    /// `constanthealthregeneration` per second.
    pub constant_health_regeneration: f32,
    /// `healthregenerationwheneating` per second.
    pub health_regeneration_when_eating: f32,
    /// `stunimmunity`.
    pub stun_immunity: bool,
    /// `poisonimmunity`.
    pub poison_immunity: bool,
    /// `poisonvulnerability`.
    pub poison_vulnerability: f32,
    /// `empvulnerability`.
    pub emp_vulnerability: f32,
    /// `applymovementpenalties`.
    pub apply_movement_penalties: bool,
    /// `diefrombeheading`.
    pub die_from_beheading: bool,
    /// `allowseveringlegs`.
    pub allow_severing_legs: bool,
    /// `applyafflictioncolors`.
    pub apply_affliction_colors: bool,
    /// `immunities`, lower-cased.
    pub immunities: Vec<String>,
}

impl HealthParams {
    /// The defaults of a species (min vitality −100 for humans, else 0).
    pub fn defaults(human: bool) -> Self {
        Self {
            vitality: 100.0,
            min_vitality: if human { -100.0 } else { 0.0 },
            does_bleed: true,
            crush_depth: f32::INFINITY,
            use_health_window: false,
            bleeding_reduction: 0.0,
            burn_reduction: 0.0,
            constant_health_regeneration: 0.0,
            health_regeneration_when_eating: 0.0,
            stun_immunity: false,
            poison_immunity: false,
            poison_vulnerability: 1.0,
            emp_vulnerability: 0.0,
            apply_movement_penalties: true,
            die_from_beheading: true,
            allow_severing_legs: false,
            apply_affliction_colors: false,
            immunities: Vec::new(),
        }
    }
}

/// One `<VitalityMultiplier>` table of a limb health (§2.2): lower-cased
/// identifiers and types with their multipliers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LimbHealthParams {
    /// `name` (UI text `HealthLimbName.<name>`).
    pub name: String,
    /// Multipliers by affliction identifier.
    pub by_identifier: Vec<(String, f32)>,
    /// Multipliers by affliction type.
    pub by_type: Vec<(String, f32)>,
}

impl LimbHealthParams {
    /// The multiplier of an affliction on this limb health: identifier
    /// multiplier × type multiplier (each 1 when not listed, §6.2).
    pub fn multiplier(&self, identifier: &str, affliction_type: &str) -> f32 {
        let id = self
            .by_identifier
            .iter()
            .find(|(i, _)| i.eq_ignore_ascii_case(identifier))
            .map_or(1.0, |(_, m)| *m);
        let ty = if affliction_type.is_empty() {
            1.0
        } else {
            self.by_type
                .iter()
                .find(|(t, _)| t.eq_ignore_ascii_case(affliction_type))
                .map_or(1.0, |(_, m)| *m)
        };
        id * ty
    }
}

/// One `<Health>` element (§2.1–§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct HealthConfig {
    /// `commonness` for the choice among several elements.
    pub commonness: f32,
    /// The attributes.
    pub params: HealthParams,
    /// Limb healths in document order (one generic limb health when the
    /// element has none).
    pub limbs: Vec<LimbHealthParams>,
    /// Whether the element had `<Limb>` children (a variant without them
    /// takes the limb healths of the original file).
    pub has_limbs: bool,
}

impl HealthConfig {
    /// The container without a `<Health>` element (§2.4): vitality 100,
    /// bleeds, min vitality 0, one generic limb health.
    pub fn fallback() -> Self {
        Self {
            commonness: 1.0,
            params: HealthParams::defaults(false),
            limbs: vec![LimbHealthParams {
                name: "generic".to_owned(),
                ..LimbHealthParams::default()
            }],
            has_limbs: false,
        }
    }

    /// Reads a `<Health>` element; problems go to `errors` / `warnings`.
    pub fn read(
        el: &Element,
        human: bool,
        errors: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let mut p = HealthParams::defaults(human);
        let mut r = Reader::new(el, "health".to_owned(), errors);
        p.vitality = r.f32("vitality", p.vitality);
        p.min_vitality = r.f32("minvitality", p.min_vitality);
        p.does_bleed = r.bool("doesbleed", p.does_bleed);
        p.crush_depth = r.f32("crushdepth", p.crush_depth);
        p.use_health_window = r.bool("usehealthwindow", p.use_health_window);
        p.bleeding_reduction = r.f32("bleedingreduction", p.bleeding_reduction);
        p.burn_reduction = r.f32("burnreduction", p.burn_reduction);
        p.constant_health_regeneration =
            r.f32("constanthealthregeneration", p.constant_health_regeneration);
        p.health_regeneration_when_eating = r.f32(
            "healthregenerationwheneating",
            p.health_regeneration_when_eating,
        );
        p.stun_immunity = r.bool("stunimmunity", p.stun_immunity);
        p.poison_immunity = r.bool("poisonimmunity", p.poison_immunity);
        p.poison_vulnerability = r.f32("poisonvulnerability", p.poison_vulnerability);
        p.emp_vulnerability = r.f32("empvulnerability", p.emp_vulnerability);
        p.apply_movement_penalties = r.bool("applymovementpenalties", p.apply_movement_penalties);
        p.die_from_beheading = r.bool("diefrombeheading", p.die_from_beheading);
        p.allow_severing_legs = r.bool("allowseveringlegs", p.allow_severing_legs);
        p.apply_affliction_colors = r.bool("applyafflictioncolors", p.apply_affliction_colors);
        let commonness = r.f32("commonness", 1.0);
        if p.crush_depth < 0.0 {
            // Matches original behaviour: legacy negative crush depths are
            // display-unit positions converted to real-world metres.
            warnings.push(format!(
                "negative crush depth {} converted to real-world metres",
                p.crush_depth
            ));
            p.crush_depth = -p.crush_depth * DISPLAY_TO_REAL + 1000.0;
        }
        p.immunities = el
            .attr("immunities")
            .map(|v| {
                values::identifier_list(v)
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default();
        let mut limbs = Vec::new();
        for limb in el.children_named("limb") {
            limbs.push(read_limb(limb, errors));
        }
        let has_limbs = !limbs.is_empty();
        if !has_limbs {
            limbs.push(LimbHealthParams {
                name: "generic".to_owned(),
                ..LimbHealthParams::default()
            });
        }
        Self {
            commonness,
            params: p,
            limbs,
            has_limbs,
        }
    }
}

fn read_limb(el: &Element, errors: &mut Vec<String>) -> LimbHealthParams {
    let name = el
        .attr("name")
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("generic")
        .to_owned();
    let mut out = LimbHealthParams {
        name,
        ..LimbHealthParams::default()
    };
    for m in el.children_named("vitalitymultiplier") {
        if m.attr("name").is_some() {
            errors.push(format!(
                "limb health \"{}\": <VitalityMultiplier name> is not supported; use identifier or type",
                out.name
            ));
            continue;
        }
        let multiplier = m.attr("multiplier").and_then(serialized_f32).unwrap_or(1.0);
        let list = |names: [&str; 2]| -> Vec<String> {
            names
                .iter()
                .filter_map(|n| m.attr(n))
                .flat_map(values::identifier_list)
                .map(str::to_ascii_lowercase)
                .collect()
        };
        for id in list(["identifier", "identifiers"]) {
            if out.by_identifier.iter().any(|(i, _)| *i == id) {
                errors.push(format!(
                    "limb health \"{}\": vitality multiplier for \"{id}\" is defined twice",
                    out.name
                ));
                continue;
            }
            out.by_identifier.push((id, multiplier));
        }
        for t in list(["type", "types"]) {
            if out.by_type.iter().any(|(i, _)| *i == t) {
                errors.push(format!(
                    "limb health \"{}\": vitality multiplier for type \"{t}\" is defined twice",
                    out.name
                ));
                continue;
            }
            out.by_type.push((t, multiplier));
        }
    }
    out
}

/// The `<Health>` and `<Inventory>` candidates of a species (§2.1): the
/// variant override's own elements replace the merged list when it has any.
pub(crate) fn candidates<'a>(
    merged: &'a Element,
    own: Option<&'a Element>,
    name: &'static str,
) -> Vec<&'a Element> {
    if let Some(own) = own {
        let list: Vec<&Element> = own.children_named(name).collect();
        if !list.is_empty() {
            return list;
        }
    }
    merged.children_named(name).collect()
}

/// Index of the `<Health>` element a character with `seed` gets (§2.1):
/// the construction generator (a game MT seeded with `StringToInt(seed)`)
/// first picks among two or more inventories, then among two or more
/// health elements; a single candidate takes no draw.
pub fn choose_health(configs: &[HealthConfig], inventory_commonness: &[f32], seed: &str) -> usize {
    if configs.len() < 2 {
        return 0;
    }
    let Ok(mut rng) = MtRandom::new(string_to_int(seed)) else {
        return 0;
    };
    if inventory_commonness.len() >= 2 {
        let _ = weighted_index(&mut rng, inventory_commonness);
    }
    let weights: Vec<f32> = configs.iter().map(|c| c.commonness).collect();
    weighted_index(&mut rng, &weights).unwrap_or(0)
}
