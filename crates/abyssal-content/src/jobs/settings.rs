// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Skill settings (`SkillSettings` content file).
//! Rules: docs/specs/character-info.md §4.4.

use abyssal_xml::{Element, values};

/// The skill gain settings. [`Default`] gives the code defaults (used
/// when no file defines them).
#[derive(Debug, Clone, PartialEq)]
pub struct SkillSettings {
    /// `SingleRoundSkillGainMultiplier`: multiplies every gain below outside
    /// the campaign.
    pub single_round_multiplier: f32,
    /// `SkillIncreasePerRepair`.
    pub per_repair: f32,
    /// `SkillIncreasePerSabotage`.
    pub per_sabotage: f32,
    /// `SkillIncreasePerCprRevive`.
    pub per_cpr_revive: f32,
    /// `SkillIncreasePerRepairedStructureDamage`.
    pub per_repaired_structure_damage: f32,
    /// `SkillIncreasePerSecondWhenSteering`.
    pub per_second_steering: f32,
    /// `SkillIncreasePerFabricatorRequiredSkill`.
    pub per_fabricator_required_skill: f32,
    /// `SkillIncreasePerHostileDamage`.
    pub per_hostile_damage: f32,
    /// `SkillIncreasePerSecondWhenOperatingTurret`.
    pub per_second_turret: f32,
    /// `SkillIncreasePerFriendlyHealed`.
    pub per_friendly_healed: f32,
    /// `AssistantSkillIncreaseMultiplier`.
    pub assistant_multiplier: f32,
    /// `MaximumSkillWithTalents`.
    pub maximum_with_talents: f32,
    /// `SkillIncreaseExponent`.
    pub exponent: f32,
    /// `OutpostSkills` (`;`-separated identifiers).
    pub outpost_skills: Vec<String>,
}

impl SkillSettings {
    /// How much a skill of this level grows from a base gain `g`
    /// (`character-info.md` §4.6), at most `max`.
    pub fn increase(&self, level: f32, g: f32, max: f32) -> f32 {
        let divider = level
            .max(super::info::GAIN_DIVIDER_FLOOR)
            .powf(self.exponent);
        (g / divider).min(max)
    }
}

impl Default for SkillSettings {
    // Matches original behaviour: the code defaults of the skill settings.
    fn default() -> Self {
        Self {
            single_round_multiplier: 4.0,
            per_repair: 5.0,
            per_sabotage: 3.0,
            per_cpr_revive: 0.5,
            per_repaired_structure_damage: 0.0025,
            per_second_steering: 0.005,
            per_fabricator_required_skill: 0.5,
            per_hostile_damage: 0.01,
            per_second_turret: 0.001,
            per_friendly_healed: 0.001,
            assistant_multiplier: 1.1,
            maximum_with_talents: 200.0,
            exponent: 1.5,
            outpost_skills: Vec::new(),
        }
    }
}

/// Which base gain a skill gain site uses (§4.6 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GainKind {
    /// Finishing a repair.
    Repair,
    /// A sabotage.
    Sabotage,
    /// CPR revive.
    CprRevive,
    /// Repaired wall damage.
    RepairedStructureDamage,
    /// Steering, per second.
    Steering,
    /// Fabricating, per required skill level.
    FabricatorRequiredSkill,
    /// Damage to hostiles.
    HostileDamage,
    /// Operating a turret, per second.
    Turret,
    /// Healing friendlies.
    FriendlyHealed,
}

impl SkillSettings {
    /// Reads a `SkillSettings` element; invalid values keep the default and
    /// are reported.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let d = Self::default();
        let mut f = |name: &str, default: f32| match el.attr(name) {
            None => default,
            Some(v) => values::parse_f32(v).unwrap_or_else(|_| {
                errors.push(format!("skill settings: invalid {name} {v:?}"));
                default
            }),
        };
        Self {
            single_round_multiplier: f("singleroundskillgainmultiplier", d.single_round_multiplier),
            per_repair: f("skillincreaseperrepair", d.per_repair),
            per_sabotage: f("skillincreasepersabotage", d.per_sabotage),
            per_cpr_revive: f("skillincreasepercprrevive", d.per_cpr_revive),
            per_repaired_structure_damage: f(
                "skillincreaseperrepairedstructuredamage",
                d.per_repaired_structure_damage,
            ),
            per_second_steering: f("skillincreasepersecondwhensteering", d.per_second_steering),
            per_fabricator_required_skill: f(
                "skillincreaseperfabricatorrequiredskill",
                d.per_fabricator_required_skill,
            ),
            per_hostile_damage: f("skillincreaseperhostiledamage", d.per_hostile_damage),
            per_second_turret: f(
                "skillincreasepersecondwhenoperatingturret",
                d.per_second_turret,
            ),
            per_friendly_healed: f("skillincreaseperfriendlyhealed", d.per_friendly_healed),
            assistant_multiplier: f("assistantskillincreasemultiplier", d.assistant_multiplier),
            maximum_with_talents: f("maximumskillwithtalents", d.maximum_with_talents),
            exponent: f("skillincreaseexponent", d.exponent),
            outpost_skills: el
                .attr("outpostskills")
                .map(|v| {
                    v.split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The base gain of a site, × the single-round multiplier outside the
    /// campaign (§4.4).
    pub fn gain(&self, kind: GainKind, campaign: bool) -> f32 {
        let base = match kind {
            GainKind::Repair => self.per_repair,
            GainKind::Sabotage => self.per_sabotage,
            GainKind::CprRevive => self.per_cpr_revive,
            GainKind::RepairedStructureDamage => self.per_repaired_structure_damage,
            GainKind::Steering => self.per_second_steering,
            GainKind::FabricatorRequiredSkill => self.per_fabricator_required_skill,
            GainKind::HostileDamage => self.per_hostile_damage,
            GainKind::Turret => self.per_second_turret,
            GainKind::FriendlyHealed => self.per_friendly_healed,
        };
        if campaign {
            base
        } else {
            base * self.single_round_multiplier
        }
    }

    /// Is this an outpost skill (UI lists may hide them)?
    pub fn is_outpost_skill(&self, identifier: &str) -> bool {
        self.outpost_skills
            .iter()
            .any(|s| s.eq_ignore_ascii_case(identifier))
    }
}

/// The `SkillSettings` element of a file root: the root itself, or the
/// one inside a root `<Override>` (second value true).
pub fn settings_element(root: &Element) -> Option<(&Element, bool)> {
    if root.is("override") {
        root.child("skillsettings").map(|e| (e, true))
    } else {
        Some((root, false))
    }
}
