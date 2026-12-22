// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `Repairable` component data: deterioration, stress, repair durations,
//! required skills, the legacy threshold names and the damage emitters'
//! condition ranges, plus the item prefab attributes repairs read.
//!
//! Rules: `docs/specs/repair.md` §2.1–§2.2 (attributes, children), §1.1
//! (prefab health cap), §7.3 (tool attributes). Required items are parsed
//! with the interaction data (`interaction.rs`, `interaction.md` §3.8).

use abyssal_xml::{Element, values};

use super::ItemPrefab;
use super::attrs::f32_or;

// Matches original behaviour: `Repairable` attribute defaults (repair.md
// §2.1, §14).
const DEFAULT_MIN_DETERIORATION_CONDITION: f32 = 50.0;
const DEFAULT_SABOTAGE_DURATION: f32 = 60.0;
const DEFAULT_REPAIR_THRESHOLD: f32 = 80.0;
const DEFAULT_STRESS_THRESHOLD: f32 = 0.5;
const DEFAULT_STRESS_SPEED: f32 = 0.1;
const DEFAULT_FIX_LOW: f32 = 100.0;
const DEFAULT_FIX_HIGH: f32 = 10.0;
/// Prefab `health` is capped on load (§1.1).
pub const MAX_PREFAB_HEALTH: f32 = 1_000_000.0;

/// One `<RequiredSkill>` (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairSkill {
    /// Skill identifier, lower case.
    pub identifier: String,
    /// Required level (an integer in the data).
    pub level: f32,
}

/// The condition range of a damage particle emitter (§2.2, client hook).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmitterRange {
    /// `mincondition` (percent relative to the default max).
    pub min: f32,
    /// `maxcondition`.
    pub max: f32,
}

/// The values of one `Repairable` component (§2.1), saved instance values
/// applied over the prefab's.
#[derive(Debug, Clone, PartialEq)]
pub struct RepairableDef {
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// `DeteriorationSpeed` (condition points per second).
    pub deterioration_speed: f32,
    /// `MinDeteriorationDelay` (s).
    pub min_deterioration_delay: f32,
    /// `MaxDeteriorationDelay` (s).
    pub max_deterioration_delay: f32,
    /// `MinDeteriorationCondition` (percent of the max condition).
    pub min_deterioration_condition: f32,
    /// `MinSabotageCondition` (percent of the max condition).
    pub min_sabotage_condition: f32,
    /// `SabotageDeteriorationDuration` (s).
    pub sabotage_deterioration_duration: f32,
    /// `RepairThreshold` (percent relative to the default max).
    pub repair_threshold: f32,
    /// `MaxStressDeteriorationMultiplier`.
    pub max_stress_multiplier: f32,
    /// `StressDeteriorationThreshold`.
    pub stress_threshold: f32,
    /// `StressDeteriorationIncreaseSpeed` (per second).
    pub stress_increase_speed: f32,
    /// `StressDeteriorationDecreaseSpeed` (per second).
    pub stress_decrease_speed: f32,
    /// `FixDurationLowSkill` (s).
    pub fix_duration_low_skill: f32,
    /// `FixDurationHighSkill` (s).
    pub fix_duration_high_skill: f32,
    /// `SkillRequirementMultiplier`.
    pub skill_requirement_multiplier: f32,
    /// Required skills (after `inheritrequiredskillsfrom`).
    pub skills: Vec<RepairSkill>,
    /// The component element has `<StatusEffect>` children (a repair start
    /// without any never rolls, §7.2 step 3.1).
    pub has_status_effects: bool,
    /// Damage particle emitters' condition ranges (client hook).
    pub emitters: Vec<EmitterRange>,
    /// `header` text id (client hook).
    pub header: Option<String>,
    /// `Description` text (client hook).
    pub description: String,
}

/// Attributes of the item prefab that repairs and damage read (§1.1,
/// §1.4, §5, §7.2–§7.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemDurabilityDef {
    /// Prefab `health`, capped at [`MAX_PREFAB_HEALTH`].
    pub health: f32,
    /// `indestructible`.
    pub indestructible: bool,
    /// `damagedbyexplosions`.
    pub damaged_by_explosions: bool,
    /// `damagedbyprojectiles`.
    pub damaged_by_projectiles: bool,
    /// `damagedbymeleeweapons`.
    pub damaged_by_melee_weapons: bool,
    /// `damagedbyrepairtools`.
    pub damaged_by_repair_tools: bool,
    /// `damagedbymonsters`.
    pub damaged_by_monsters: bool,
    /// `itemdamagemultiplier` (attacks).
    pub item_damage_multiplier: f32,
    /// `explosiondamagemultiplier`.
    pub explosion_damage_multiplier: f32,
    /// `ondamagedthreshold`.
    pub on_damaged_threshold: f32,
    /// `addedrepairspeedmultiplier` (as a repair tool, §7.3).
    pub added_repair_speed_multiplier: f32,
    /// `cannotrepairfail` (as a repair tool, §7.2 step 3.2).
    pub cannot_repair_fail: bool,
    /// `ImpactTolerance`: harder blows register (§5.6; 0 = none does).
    pub impact_tolerance: f32,
    /// `ImpactDamage`: condition lost per unit of a registered blow.
    pub impact_damage: f32,
    /// `ImpactDamageProbability`: the chance that a hard blow registers.
    pub impact_damage_probability: f32,
    /// `receivesubmarineimpacts`: blows on the hull reach it although it
    /// has no moving body.
    pub receives_submarine_impacts: bool,
}

impl ItemDurabilityDef {
    /// Reads the attributes from an item prefab's root attributes.
    pub fn from_prefab(prefab: &ItemPrefab) -> Self {
        let attr = |name: &str| {
            prefab
                .attributes
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        };
        let f = |name: &str, default: f32| {
            attr(name)
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or(default)
        };
        let b = |name: &str| attr(name).and_then(|v| values::parse_bool(v).ok()) == Some(true);
        Self {
            health: prefab.max_condition.min(MAX_PREFAB_HEALTH),
            indestructible: b("indestructible"),
            damaged_by_explosions: b("damagedbyexplosions"),
            damaged_by_projectiles: b("damagedbyprojectiles"),
            damaged_by_melee_weapons: b("damagedbymeleeweapons"),
            damaged_by_repair_tools: b("damagedbyrepairtools"),
            damaged_by_monsters: b("damagedbymonsters"),
            item_damage_multiplier: f("itemdamagemultiplier", 1.0),
            explosion_damage_multiplier: f("explosiondamagemultiplier", 1.0),
            on_damaged_threshold: f("ondamagedthreshold", 0.0),
            added_repair_speed_multiplier: f("addedrepairspeedmultiplier", 0.0),
            cannot_repair_fail: b("cannotrepairfail"),
            impact_tolerance: f("impacttolerance", 0.0).max(0.0),
            impact_damage: f("impactdamage", 0.0),
            impact_damage_probability: f("impactdamageprobability", 1.0),
            receives_submarine_impacts: b("receivesubmarineimpacts"),
        }
    }
}

/// Reads the `Repairable` component `component` of `prefab` with the saved
/// element `saved` (instance values win). Content errors go to `errors`;
/// the broken parts are skipped or repaired as the original does.
pub fn parse_repairable(
    prefab: &ItemPrefab,
    component: usize,
    saved: Option<&Element>,
    errors: &mut Vec<String>,
) -> Option<RepairableDef> {
    let def = prefab.components.get(component)?;
    if !def.name.eq_ignore_ascii_case("repairable") {
        return None;
    }
    let el = &def.element;
    let mut r = RepairableDef {
        component,
        deterioration_speed: 0.0,
        min_deterioration_delay: 0.0,
        max_deterioration_delay: 0.0,
        min_deterioration_condition: DEFAULT_MIN_DETERIORATION_CONDITION,
        min_sabotage_condition: 0.0,
        sabotage_deterioration_duration: DEFAULT_SABOTAGE_DURATION,
        repair_threshold: DEFAULT_REPAIR_THRESHOLD,
        max_stress_multiplier: 1.0,
        stress_threshold: DEFAULT_STRESS_THRESHOLD,
        stress_increase_speed: DEFAULT_STRESS_SPEED,
        stress_decrease_speed: DEFAULT_STRESS_SPEED,
        fix_duration_low_skill: DEFAULT_FIX_LOW,
        fix_duration_high_skill: DEFAULT_FIX_HIGH,
        skill_requirement_multiplier: 1.0,
        skills: Vec::new(),
        has_status_effects: el.children.iter().any(|c| c.is("statuseffect")),
        emitters: Vec::new(),
        header: el.attr("header").map(str::to_owned),
        description: el.attr("description").unwrap_or("").to_owned(),
    };
    r.apply(el);
    // Legacy names on the prefab element (§2.1): the first one present.
    if let Some(v) = ["showrepairuithreshold", "airepairthreshold"]
        .iter()
        .find_map(|n| el.attr(n))
    {
        match values::parse_f32(v.trim()) {
            Ok(t) => r.repair_threshold = t,
            Err(_) => errors.push(format!(
                "item \"{}\": Repairable legacy repair threshold \"{v}\" is not a number",
                prefab.identifier
            )),
        }
    }
    if let Some(s) = saved {
        r.apply(s);
    }
    // Required skills: the component's own, or another component's list.
    let source = match el.attr("inheritrequiredskillsfrom") {
        Some(name) => match prefab
            .components
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name.trim()))
        {
            Some(c) => &c.element,
            None => {
                errors.push(format!(
                    "item \"{}\": Repairable inherits required skills from a missing component \"{name}\"",
                    prefab.identifier
                ));
                el
            }
        },
        None => el,
    };
    r.skills = parse_skills(source, &prefab.identifier, errors);
    for c in &el.children {
        if !(c.is("particleemitter") || c.is("emitter")) {
            continue;
        }
        let mut min = f32_or(c, "mincondition", 0.0);
        let mut max = f32_or(c, "maxcondition", 100.0);
        if max < min {
            errors.push(format!(
                "item \"{}\": Repairable emitter (line {}) has maxcondition < mincondition; swapped",
                prefab.identifier, c.line
            ));
            std::mem::swap(&mut min, &mut max);
        }
        r.emitters.push(EmitterRange { min, max });
    }
    Some(r)
}

impl RepairableDef {
    /// Applies the attributes of one element (prefab or saved).
    fn apply(&mut self, el: &Element) {
        let fields: [(&str, &mut f32); 14] = [
            ("deteriorationspeed", &mut self.deterioration_speed),
            ("mindeteriorationdelay", &mut self.min_deterioration_delay),
            ("maxdeteriorationdelay", &mut self.max_deterioration_delay),
            (
                "mindeteriorationcondition",
                &mut self.min_deterioration_condition,
            ),
            ("minsabotagecondition", &mut self.min_sabotage_condition),
            (
                "sabotagedeteriorationduration",
                &mut self.sabotage_deterioration_duration,
            ),
            ("repairthreshold", &mut self.repair_threshold),
            (
                "maxstressdeteriorationmultiplier",
                &mut self.max_stress_multiplier,
            ),
            ("stressdeteriorationthreshold", &mut self.stress_threshold),
            (
                "stressdeteriorationincreasespeed",
                &mut self.stress_increase_speed,
            ),
            (
                "stressdeteriorationdecreasespeed",
                &mut self.stress_decrease_speed,
            ),
            ("fixdurationlowskill", &mut self.fix_duration_low_skill),
            ("fixdurationhighskill", &mut self.fix_duration_high_skill),
            (
                "skillrequirementmultiplier",
                &mut self.skill_requirement_multiplier,
            ),
        ];
        for (name, slot) in fields {
            *slot = f32_or(el, name, *slot);
        }
    }

    /// The percentage below which the item needs repair (§2.4), relative
    /// to the default max: strict comparison.
    pub fn below_threshold(&self, percent_of_default_max: f32) -> bool {
        percent_of_default_max < self.repair_threshold
    }

    /// The HUD broken-item icon threshold (§2.4): half the repair threshold.
    pub fn below_icon_threshold(&self, percent_of_default_max: f32) -> bool {
        percent_of_default_max < self.repair_threshold / 2.0
    }

    /// Any required skill is `skill` (case-insensitive).
    pub fn requires_skill(&self, skill: &str) -> bool {
        self.skills
            .iter()
            .any(|s| s.identifier.eq_ignore_ascii_case(skill))
    }
}

fn parse_skills(el: &Element, item: &str, errors: &mut Vec<String>) -> Vec<RepairSkill> {
    let mut out = Vec::new();
    for c in &el.children {
        if !(c.is("requiredskill") || c.is("requiredskills")) {
            continue;
        }
        let Some(identifier) = c.attr("identifier").map(|s| s.trim().to_lowercase()) else {
            if c.attr("name").is_some() {
                errors.push(format!(
                    "item \"{item}\": RequiredSkill (line {}) uses \"name\" instead of \"identifier\"; skipped",
                    c.line
                ));
            } else {
                errors.push(format!(
                    "item \"{item}\": RequiredSkill (line {}) has no identifier; skipped",
                    c.line
                ));
            }
            continue;
        };
        // Integer levels; a failed integer parse reads as 0 (the original's
        // integer getter, `xml-reading.md` §4.2).
        let level = c
            .attr("level")
            .map(|v| values::parse_i32(v).unwrap_or(0))
            .unwrap_or(0) as f32;
        out.push(RepairSkill { identifier, level });
    }
    out
}

/// Whether the item prefab has a `Repairable` component (any).
pub fn has_repairable(prefab: &ItemPrefab) -> bool {
    prefab
        .components
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case("repairable"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn prefabs(xml: &str) -> MapPrefabs {
        let none = |_: &str| -> Option<PathBuf> { None };
        let doc: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("xml")));
        MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }])
    }

    #[test]
    fn defaults_values_and_saved_overrides() {
        let p = prefabs(
            r#"<Items><Item identifier="pump" health="2000000" addedrepairspeedmultiplier="0.4"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
              <Pump/>
              <Repairable deteriorationspeed="0.125" mindeteriorationdelay="60" maxdeteriorationdelay="270" MinDeteriorationCondition="0"
                  fixDurationHighSkill="5" fixdurationlowskill="25">
                <RequiredSkill identifier="Mechanical" level="55"/>
                <RequiredSkill name="mechanical" level="10"/>
                <ParticleEmitter particle="smoke" mincondition="60" maxcondition="20"/>
                <StatusEffect type="OnFailure" target="Character"/>
              </Repairable></Item></Items>"#,
        );
        let item = &p.items[0];
        let doc = Document::parse(r#"<Repairable deteriorationspeed="0.5" RepairThreshold="70"/>"#)
            .expect("saved");
        let mut errors = Vec::new();
        let r = parse_repairable(item, 1, Some(&doc.root), &mut errors).expect("repairable");
        assert_eq!(r.deterioration_speed, 0.5, "saved value wins");
        assert_eq!(r.repair_threshold, 70.0);
        assert_eq!(
            (r.min_deterioration_delay, r.max_deterioration_delay),
            (60.0, 270.0)
        );
        assert_eq!(r.min_deterioration_condition, 0.0);
        assert_eq!(
            (r.fix_duration_low_skill, r.fix_duration_high_skill),
            (25.0, 5.0)
        );
        assert_eq!(r.stress_threshold, 0.5);
        assert_eq!(r.max_stress_multiplier, 1.0);
        assert_eq!(r.sabotage_deterioration_duration, 60.0);
        assert_eq!(r.skills.len(), 1);
        assert_eq!(r.skills[0].identifier, "mechanical");
        assert_eq!(r.skills[0].level, 55.0);
        assert!(r.has_status_effects);
        assert_eq!(
            r.emitters,
            vec![EmitterRange {
                min: 20.0,
                max: 60.0
            }]
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
        let d = ItemDurabilityDef::from_prefab(item);
        assert_eq!(d.health, MAX_PREFAB_HEALTH);
        assert_eq!(d.added_repair_speed_multiplier, 0.4);
        assert!(!d.cannot_repair_fail);
        assert!(parse_repairable(item, 0, None, &mut errors).is_none());
    }

    #[test]
    fn legacy_threshold_and_inherited_skills() {
        let p = prefabs(
            r#"<Items><Item identifier="door"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
              <Door><RequiredSkill identifier="mechanical" level="40"/></Door>
              <Repairable RepairThreshold="90" airepairthreshold="40" showrepairuithreshold="60" inheritrequiredskillsfrom="Door"/>
            </Item></Items>"#,
        );
        let mut errors = Vec::new();
        let r = parse_repairable(&p.items[0], 1, None, &mut errors).expect("repairable");
        assert_eq!(
            r.repair_threshold, 60.0,
            "showrepairuithreshold is read first"
        );
        assert_eq!(r.skills.len(), 1);
        assert_eq!(r.skills[0].level, 40.0);
        assert!(!r.has_status_effects);
        assert!(errors.is_empty());
        assert!(r.below_threshold(59.9));
        assert!(!r.below_threshold(60.0));
        assert!(r.below_icon_threshold(29.0));
    }
}
