// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Root attributes of a `Character` content file.
//!
//! Rules: `docs/specs/character-params.md` §2. Only the fields this spec
//! gives defaults for are typed here; AI, audio, visual and meta attributes
//! are read by their own specs from [`super::CharacterPrefab::element`].

use abyssal_xml::{Element, values};

use super::read::Reader;

/// Body and movement related root attributes of a character (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterParams {
    /// `speciesname` as written in the merged element.
    pub species_name: String,
    /// `humanoid`: humanoid ragdoll and controller instead of the fish one.
    pub humanoid: bool,
    /// `group`: characters of the same non-empty group are friendly.
    pub group: String,
    /// `tags`, split on `,` (empty items dropped).
    pub tags: Vec<String>,
    /// `caninteract`: can use items.
    pub can_interact: bool,
    /// `canclimb`: can use ladders (only together with `caninteract`).
    pub can_climb: bool,
    /// `forceslowclimbing`: always climbs with walk parameters.
    pub force_slow_climbing: bool,
    /// `showhealthbar`: a damaged one gets a health bar.
    pub show_health_bar: bool,
    /// `usebosshealthbar`: a big bar on the screen of who fights it.
    pub boss_health_bar: bool,
    /// `needsair`.
    pub needs_air: bool,
    /// `needswater`.
    pub needs_water: bool,
    /// `ismachine`.
    pub is_machine: bool,
    /// `husk`.
    pub husk: bool,
    /// `huskedspecies`.
    pub husked_species: String,
    /// `nonhuskedspecies`.
    pub non_husked_species: String,
    /// `usehuskappendage`.
    pub use_husk_appendage: bool,
    /// `caneat`.
    pub can_eat: bool,
    /// `eatingspeed`.
    pub eating_speed: f32,
    /// `disabledistance`, px.
    pub disable_distance: f32,
    /// `simplephysicsdistanceindoors`, px.
    pub simple_physics_distance_indoors: f32,
    /// `simplephysicsdistanceoutdoors`, px.
    pub simple_physics_distance_outdoors: f32,
    /// `simplephysicsdistanceoffscreen`, px; negative = off.
    pub simple_physics_distance_offscreen: f32,
    /// `deadbuoyancymultiplier`.
    pub dead_buoyancy_multiplier: f32,
    /// `noise`: AI hearing range.
    pub noise: f32,
    /// `visibility`: AI sight range.
    pub visibility: f32,
    /// `sonardisruption`.
    pub sonar_disruption: f32,
    /// `hideinsonar`: no sonar shows it while it is conscious.
    pub hide_in_sonar: bool,
    /// `distantsonarrange`, px: sonars notice it from this far.
    pub distant_sonar_range: f32,
    /// `aiturretpriority`, `aislowturretpriority` (1): how much turrets that
    /// aim by themselves or with a bot prefer it (0 = never).
    pub turret_priority: [f32; 2],
    /// `blooddecal`: the hull decal of bleeding hits and severing
    /// (`decals.md` §7; empty = none).
    pub blood_decal: String,
    /// `musictype` (monster), lower case: the music while it is near
    /// (`world-audio.md` §14.1 rule 5).
    pub music_type: String,
    /// `musiccommonness` (1): its weight among several.
    pub music_commonness: f32,
    /// `musicrangemultiplier` (1).
    pub music_range: f32,
    /// `hideinthermalgoggles`.
    pub hide_in_thermal: bool,
    /// `unlockkillachievementforwholecrew`: the achievement for killing it is everybody's
    /// (`achievements.md` §3.2).
    pub kill_counts_for_crew: bool,
}

/// Default sonar range, the default outdoor simple-physics distance.
// Matches original behaviour: the sonar's default range.
pub const DEFAULT_SONAR_RANGE: f32 = 10_000.0;

impl CharacterParams {
    /// Reads the params from a (merged) character element.
    pub(crate) fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "character".to_owned(), errors);
        Self {
            species_name: r.string("speciesname", ""),
            humanoid: r.bool("humanoid", false),
            group: r.string("group", ""),
            tags: values::identifier_list(&r.string("tags", ""))
                .map(str::to_owned)
                .collect(),
            can_interact: r.bool("caninteract", false),
            can_climb: r.bool("canclimb", true),
            force_slow_climbing: r.bool("forceslowclimbing", false),
            show_health_bar: r.bool("showhealthbar", true),
            boss_health_bar: r.bool("usebosshealthbar", false),
            needs_air: r.bool("needsair", false),
            needs_water: r.bool("needswater", false),
            is_machine: r.bool("ismachine", false),
            husk: r.bool("husk", false),
            husked_species: r.string("huskedspecies", ""),
            non_husked_species: r.string("nonhuskedspecies", ""),
            use_husk_appendage: r.bool("usehuskappendage", false),
            can_eat: r.bool("caneat", true),
            eating_speed: r.f32("eatingspeed", 10.0),
            disable_distance: r.f32("disabledistance", 25_000.0),
            simple_physics_distance_indoors: r.f32("simplephysicsdistanceindoors", 2_000.0),
            simple_physics_distance_outdoors: r
                .f32("simplephysicsdistanceoutdoors", DEFAULT_SONAR_RANGE),
            simple_physics_distance_offscreen: r.f32("simplephysicsdistanceoffscreen", -1.0),
            dead_buoyancy_multiplier: r.f32("deadbuoyancymultiplier", 1.0),
            noise: r.f32("noise", 100.0),
            visibility: r.f32("visibility", 100.0),
            turret_priority: [
                r.f32("aiturretpriority", 1.0),
                r.f32("aislowturretpriority", 1.0),
            ],
            sonar_disruption: r.f32("sonardisruption", 0.0),
            hide_in_sonar: r.bool("hideinsonar", false),
            distant_sonar_range: r.f32("distantsonarrange", 0.0),
            blood_decal: r.string("blooddecal", "blood").trim().to_owned(),
            music_type: r.string("musictype", "monster").trim().to_lowercase(),
            music_commonness: r.f32("musiccommonness", 1.0),
            music_range: r.f32("musicrangemultiplier", 1.0),
            hide_in_thermal: r.bool("hideinthermalgoggles", false),
            kill_counts_for_crew: r.bool("unlockkillachievementforwholecrew", false),
        }
    }
}

/// Multipliers a variant applies to every limb attack (§3.1), read from the
/// unmerged variant document's `attack` child.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackMultipliers {
    /// `damagemultiplier`.
    pub damage: f32,
    /// `rangemultiplier`.
    pub range: f32,
    /// `impactmultiplier`.
    pub impact: f32,
}

impl Default for AttackMultipliers {
    fn default() -> Self {
        Self {
            damage: 1.0,
            range: 1.0,
            impact: 1.0,
        }
    }
}

/// The variant's own `ragdoll` scaling (§3.3), from the unmerged document.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VariantScale {
    /// `scalemultiplier` (default 1).
    pub scale_multiplier: f32,
    /// `texturescale` (default 0 = keep the ragdoll's).
    pub texture_scale: f32,
    /// `sourcerectscale` (default 0 = keep the ragdoll's).
    pub source_rect_scale: f32,
    /// `impacttolerance` of the `ragdoll` child only (not `ragdolls`).
    pub impact_tolerance: Option<f32>,
}

impl Default for VariantScale {
    fn default() -> Self {
        Self {
            scale_multiplier: 1.0,
            texture_scale: 0.0,
            source_rect_scale: 0.0,
            impact_tolerance: None,
        }
    }
}

/// What the unmerged variant document says on its own (§3.1).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VariantOverrides {
    /// Root `texture`: default limb texture of the variant.
    pub texture: Option<String>,
    /// Attack multipliers.
    pub attack: AttackMultipliers,
    /// Ragdoll scaling.
    pub scale: VariantScale,
}

/// A float read with the helper getter rules (`xml-reading.md` §4.3):
/// invalid → error and the default.
fn helper_f32(el: &Element, name: &str, default: f32, what: &str, errors: &mut Vec<String>) -> f32 {
    match el.attr(name) {
        None => default,
        Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
            errors.push(format!("{what} \"{name}\": {e}"));
            default
        }),
    }
}

impl VariantOverrides {
    /// Reads the overrides from the unmerged variant root.
    pub(crate) fn read(own: &Element, errors: &mut Vec<String>) -> Self {
        let mut out = Self {
            texture: own
                .attr("texture")
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            ..Self::default()
        };
        if let Some(attack) = own.child("attack") {
            let a = &mut out.attack;
            a.damage = helper_f32(attack, "damagemultiplier", 1.0, "attack", errors);
            a.range = helper_f32(attack, "rangemultiplier", 1.0, "attack", errors);
            a.impact = helper_f32(attack, "impactmultiplier", 1.0, "attack", errors);
        }
        // The scale reads `ragdoll` before `ragdolls`, the opposite of the
        // ragdoll lookup (§3.3).
        if let Some(rd) = own.child("ragdoll").or_else(|| own.child("ragdolls")) {
            let s = &mut out.scale;
            s.scale_multiplier = helper_f32(rd, "scalemultiplier", 1.0, "ragdoll", errors);
            s.texture_scale = helper_f32(rd, "texturescale", 0.0, "ragdoll", errors);
            s.source_rect_scale = helper_f32(rd, "sourcerectscale", 0.0, "ragdoll", errors);
        }
        if let Some(v) = own
            .child("ragdoll")
            .and_then(|rd| rd.attr("impacttolerance"))
        {
            // An invalid value keeps the ragdoll's own tolerance.
            match values::parse_f32(v) {
                Ok(x) => out.scale.impact_tolerance = Some(x),
                Err(e) => errors.push(format!("ragdoll \"impacttolerance\": {e}")),
            }
        }
        out
    }
}
