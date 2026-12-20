// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Affliction effects by strength, periodic effects and the strength math
//! they share.
//!
//! Rules: `docs/specs/afflictions.md` §3 (effects, selection, factor,
//! vitality decrease), §4 (periodic effects). Status effects inside effects
//! are stored as raw elements: they are hooks until the status-effect spec
//! is implemented.

use abyssal_xml::Element;

use super::attrs::Attrs;
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;

/// `NearlyEqual` tolerance (relative, absolute when either side is 0).
pub const NEARLY_EQUAL: f32 = 1e-4;

/// Linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `InverseLerp` clamped to 0..1; an empty range gives 1 at or above it,
/// else 0 (§3.3).
pub fn inverse_lerp(min: f32, max: f32, v: f32) -> f32 {
    if max == min {
        return if v >= max { 1.0 } else { 0.0 };
    }
    ((v - min) / (max - min)).clamp(0.0, 1.0)
}

/// The relative "nearly equal" test (ε = 10⁻⁴, absolute when either side
/// is 0).
pub fn nearly_equal(a: f32, b: f32) -> bool {
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < NEARLY_EQUAL;
    }
    diff / a.abs().max(b.abs()) < NEARLY_EQUAL
}

/// `<Description>` target (§2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescriptionTarget {
    /// Any viewer.
    Any,
    /// The afflicted character.
    Self_,
    /// Other viewers.
    OtherCharacter,
}

/// A strength-dependent description (§2.5).
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionDescription {
    /// `textidentifier`.
    pub text_identifier: String,
    /// `text` (fallback).
    pub text: String,
    /// `minstrength`.
    pub min_strength: f32,
    /// `maxstrength`.
    pub max_strength: f32,
    /// `target`.
    pub target: DescriptionTarget,
}

/// A `<StatValue>` of an effect.
#[derive(Debug, Clone, PartialEq)]
pub struct StatValue {
    /// `stattype`, lower-cased (stat names compare ignoring case).
    pub stat: String,
    /// `minvalue` (default `value`).
    pub min: f32,
    /// `maxvalue` (default `value`).
    pub max: f32,
}

/// One `<Effect>` (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionEffect {
    /// `minstrength`.
    pub min_strength: f32,
    /// `maxstrength`.
    pub max_strength: f32,
    /// `minvitalitydecrease`.
    pub min_vitality_decrease: f32,
    /// `maxvitalitydecrease`.
    pub max_vitality_decrease: f32,
    /// `multiplybymaxvitality`.
    pub multiply_by_max_vitality: bool,
    /// `strengthchange` per second.
    pub strength_change: f32,
    /// `minspeedmultiplier`.
    pub min_speed_multiplier: f32,
    /// `maxspeedmultiplier`.
    pub max_speed_multiplier: f32,
    /// `minskillmultiplier`.
    pub min_skill_multiplier: f32,
    /// `maxskillmultiplier`.
    pub max_skill_multiplier: f32,
    /// `resistancefor`: identifiers or types, lower-cased.
    pub resistance_for: Vec<String>,
    /// `resistancelimbs`; empty = whole body.
    pub resistance_limbs: Vec<LimbType>,
    /// `minresistance`.
    pub min_resistance: f32,
    /// `maxresistance`.
    pub max_resistance: f32,
    /// `minbuffmultiplier` (buff duration class only).
    pub min_buff_multiplier: f32,
    /// `maxbuffmultiplier`.
    pub max_buff_multiplier: f32,
    /// `blocktransformation`: husk affliction ids, lower-cased.
    pub block_transformation: Vec<String>,
    /// `dialogflag`.
    pub dialog_flag: String,
    /// `tag`.
    pub tag: String,
    /// `convulseamount`.
    pub convulse_amount: f32,
    /// `minfacetint` / `maxfacetint`.
    pub face_tint: [[u8; 4]; 2],
    /// `minbodytint` / `maxbodytint`.
    pub body_tint: [[u8; 4]; 2],
    /// Client screen effects: blur, distort, radial distort, chromatic
    /// aberration, grain strength, overlay alpha multiplier (min, max).
    pub screen: ScreenEffects,
    /// `<StatValue>` children.
    pub stat_values: Vec<StatValue>,
    /// `<AbilityFlag flagtype>` names, lower-cased.
    pub ability_flags: Vec<String>,
    /// `<StatusEffect>` children (hooks; default action type OnActive).
    pub status_effects: Vec<Element>,
}

/// Client-only screen effect values of an effect (§3.1 **[client]** rows).
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenEffects {
    /// `minscreenblur`, `maxscreenblur`.
    pub blur: [f32; 2],
    /// `minscreendistort`, `maxscreendistort`.
    pub distort: [f32; 2],
    /// `minradialdistort`, `maxradialdistort`.
    pub radial_distort: [f32; 2],
    /// `minchromaticaberration`, `maxchromaticaberration`.
    pub chromatic_aberration: [f32; 2],
    /// `graincolor`.
    pub grain_color: [u8; 4],
    /// `mingrainstrength`, `maxgrainstrength`.
    pub grain_strength: [f32; 2],
    /// `screeneffectfluctuationfrequency`.
    pub fluctuation_frequency: f32,
    /// `minafflictionoverlayalphamultiplier`, `max…`.
    pub overlay_alpha_multiplier: [f32; 2],
    /// `thermaloverlayrange`.
    pub thermal_overlay_range: f32,
    /// `thermaloverlaycolor`.
    pub thermal_overlay_color: [u8; 4],
}

impl AfflictionEffect {
    /// Reads an `<Effect>`; problems go to `errors` / `warnings`.
    pub(crate) fn read(el: &Element, errors: &mut Vec<String>, warnings: &mut Vec<String>) -> Self {
        let a = Attrs(el);
        let mut resistance_limbs = Vec::new();
        for name in a.ids("resistancelimbs") {
            match LimbType::parse(&name) {
                Some(l) => resistance_limbs.push(l),
                None => errors.push(format!("invalid limb type \"{name}\" in resistancelimbs")),
            }
        }
        let mut stat_values: Vec<StatValue> = Vec::new();
        let mut ability_flags = Vec::new();
        let mut status_effects = Vec::new();
        for child in &el.children {
            let name = child.name.to_ascii_lowercase();
            match name.as_str() {
                "statuseffect" => status_effects.push(child.clone()),
                "statvalue" => {
                    let c = Attrs(child);
                    let stat = c.string("stattype").trim().to_ascii_lowercase();
                    if stat.is_empty() || stat == "none" {
                        errors.push("a stat value has no stat type".to_owned());
                        continue;
                    }
                    if stat_values.iter().any(|s| s.stat == stat) {
                        errors.push(format!("stat type \"{stat}\" is defined twice in one effect"));
                        continue;
                    }
                    let value = c.f32("value", 0.0);
                    stat_values.push(StatValue {
                        stat,
                        min: c.f32("minvalue", value),
                        max: c.f32("maxvalue", value),
                    });
                }
                "abilityflag" => {
                    let flag = Attrs(child).string("flagtype").trim().to_ascii_lowercase();
                    if flag.is_empty() || flag == "none" {
                        errors.push("an ability flag has no flag type".to_owned());
                    } else {
                        ability_flags.push(flag);
                    }
                }
                "affliction" => warnings.push(
                    "<Affliction> inside an affliction effect is ignored; put it in a status effect"
                        .to_owned(),
                ),
                _ => warnings.push(format!("unrecognized element <{}> in an effect", child.name)),
            }
        }
        Self {
            min_strength: a.f32("minstrength", 0.0),
            max_strength: a.f32("maxstrength", 0.0),
            min_vitality_decrease: a.f32("minvitalitydecrease", 0.0),
            max_vitality_decrease: a.f32("maxvitalitydecrease", 0.0),
            multiply_by_max_vitality: a.bool("multiplybymaxvitality", false),
            strength_change: a.f32("strengthchange", 0.0),
            min_speed_multiplier: a.f32("minspeedmultiplier", 1.0),
            max_speed_multiplier: a.f32("maxspeedmultiplier", 1.0),
            min_skill_multiplier: a.f32("minskillmultiplier", 1.0),
            max_skill_multiplier: a.f32("maxskillmultiplier", 1.0),
            resistance_for: a.ids("resistancefor"),
            resistance_limbs,
            min_resistance: a.f32("minresistance", 0.0),
            max_resistance: a.f32("maxresistance", 0.0),
            min_buff_multiplier: a.f32("minbuffmultiplier", 1.0),
            max_buff_multiplier: a.f32("maxbuffmultiplier", 1.0),
            block_transformation: a.ids("blocktransformation"),
            dialog_flag: a.string("dialogflag").trim().to_owned(),
            tag: a.string("tag").trim().to_owned(),
            convulse_amount: a.f32("convulseamount", 0.0),
            face_tint: [
                a.color("minfacetint", [0; 4]),
                a.color("maxfacetint", [0; 4]),
            ],
            body_tint: [
                a.color("minbodytint", [0; 4]),
                a.color("maxbodytint", [0; 4]),
            ],
            screen: ScreenEffects {
                blur: [a.f32("minscreenblur", 0.0), a.f32("maxscreenblur", 0.0)],
                distort: [
                    a.f32("minscreendistort", 0.0),
                    a.f32("maxscreendistort", 0.0),
                ],
                radial_distort: [
                    a.f32("minradialdistort", 0.0),
                    a.f32("maxradialdistort", 0.0),
                ],
                chromatic_aberration: [
                    a.f32("minchromaticaberration", 0.0),
                    a.f32("maxchromaticaberration", 0.0),
                ],
                grain_color: a.color("graincolor", [255; 4]),
                grain_strength: [
                    a.f32("mingrainstrength", 0.0),
                    a.f32("maxgrainstrength", 0.0),
                ],
                fluctuation_frequency: a.f32("screeneffectfluctuationfrequency", 0.0),
                overlay_alpha_multiplier: [
                    a.f32("minafflictionoverlayalphamultiplier", 1.0),
                    a.f32("maxafflictionoverlayalphamultiplier", 1.0),
                ],
                thermal_overlay_range: a.f32("thermaloverlayrange", 0.0),
                thermal_overlay_color: a.color("thermaloverlaycolor", [255, 0, 0, 255]),
            },
            stat_values,
            ability_flags,
            status_effects,
        }
    }

    /// The strength factor of `s` in this effect's range (§3.3).
    pub fn factor(&self, s: f32) -> f32 {
        inverse_lerp(self.min_strength, self.max_strength, s)
    }

    /// Whether the effect's range is empty (no vitality loss, §3.4 step 2).
    pub fn empty_range(&self) -> bool {
        self.max_strength - self.min_strength <= 0.0
    }
}

/// The active effect for strength `s` (§3.2): the first effect with
/// `min < s ≤ max`; else the one with the largest `max < s` (first on
/// ties); else none.
pub fn select_effect(effects: &[AfflictionEffect], s: f32) -> Option<usize> {
    if let Some(i) = effects
        .iter()
        .position(|e| e.min_strength < s && s <= e.max_strength)
    {
        return Some(i);
    }
    let mut best: Option<usize> = None;
    for (i, e) in effects.iter().enumerate() {
        if e.max_strength < s && best.is_none_or(|b| e.max_strength > effects[b].max_strength) {
            best = Some(i);
        }
    }
    best
}

/// One `<PeriodicEffect>` (§4).
#[derive(Debug, Clone, PartialEq)]
pub struct PeriodicEffect {
    /// Minimum interval (s).
    pub min_interval: f32,
    /// Maximum interval (s).
    pub max_interval: f32,
    /// Strength at or below which it does not run.
    pub min_strength: f32,
    /// Strength above which it does not run (when > 0).
    pub max_strength: f32,
    /// The status effects (every child; hooks).
    pub status_effects: Vec<Element>,
}

impl PeriodicEffect {
    /// Reads a `<PeriodicEffect>` (§4 table).
    pub(crate) fn read(el: &Element) -> Self {
        let a = Attrs(el);
        let status_effects = el.children.clone();
        if a.has("interval") {
            // Matches original behaviour: the single-interval form ignores
            // the strength range.
            let i = a.f32("interval", 1.0).max(1.0);
            return Self {
                min_interval: i,
                max_interval: i,
                min_strength: 0.0,
                max_strength: 0.0,
                status_effects,
            };
        }
        let min_interval = a.f32("mininterval", 1.0).max(0.1);
        let max_interval = a.f32("maxinterval", 1.0).max(min_interval);
        let min_strength = a.f32("minstrength", 0.0).max(0.0);
        let max_strength = a.f32("maxstrength", min_strength).max(min_strength);
        Self {
            min_interval,
            max_interval,
            min_strength,
            max_strength,
            status_effects,
        }
    }

    /// Whether the periodic effect runs at strength `s` (§4 per-tick rule).
    pub fn runs_at(&self, s: f32) -> bool {
        !(s <= self.min_strength || (self.max_strength > 0.0 && s > self.max_strength))
    }
}
