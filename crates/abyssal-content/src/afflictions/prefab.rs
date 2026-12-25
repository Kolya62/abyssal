// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One affliction prefab: class, attributes with their defaults, husk
//! parameters, descriptions, effects and periodic effects.
//!
//! Rules: `docs/specs/afflictions.md` §1.1 (class by element name), §2
//! (attributes, husk attributes, descriptions, load-time checks), §3–§4.

use abyssal_xml::Element;

use super::attrs::Attrs;
use super::effect::{
    AfflictionDescription, AfflictionEffect, DescriptionTarget, PeriodicEffect, lerp, select_effect,
};
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;

/// The behaviour class an element name selects (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AfflictionClass {
    /// Generic affliction (any other element name).
    Generic,
    /// Bleeding: feeds bloodloss (§7.1).
    Bleeding,
    /// Husk infection stages (§7.2).
    Husk,
    /// Psychosis: generic plus client hallucinations (§7.3).
    Psychosis,
    /// Space herpes: inverted controls and stuns (§7.4).
    SpaceHerpes,
    /// Slows the decay of other buffs (§7.5).
    BuffDurationIncrease,
}

impl AfflictionClass {
    /// The class of an element name, compared ignoring case, with or
    /// without a leading `Affliction`.
    pub fn from_element_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        let bare = lower.strip_prefix("affliction").unwrap_or(&lower);
        match bare {
            "bleeding" => Self::Bleeding,
            "husk" => Self::Husk,
            "psychosis" => Self::Psychosis,
            "spaceherpes" => Self::SpaceHerpes,
            "buffdurationincrease" => Self::BuffDurationIncrease,
            _ => Self::Generic,
        }
    }
}

/// Where the husk appendage attaches (`<AttachLimb>`, §2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct AttachLimb {
    /// `id` (−1 = unset).
    pub id: i32,
    /// `name`.
    pub name: String,
    /// `type`.
    pub limb_type: LimbType,
}

/// Husk class parameters (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct HuskParams {
    /// `huskedspeciesname` with `[speciesname]` removed.
    pub husked_species_name: String,
    /// `dormantthreshold`.
    pub dormant_threshold: f32,
    /// `activethreshold`.
    pub active_threshold: f32,
    /// `transitionthreshold`.
    pub transition_threshold: f32,
    /// `transformthresholdondeath`.
    pub transform_threshold_on_death: f32,
    /// `transferbuffs`.
    pub transfer_buffs: bool,
    /// `sendmessages`.
    pub send_messages: bool,
    /// `causespeechimpediment`.
    pub cause_speech_impediment: bool,
    /// `needsair`.
    pub needs_air: bool,
    /// `controlhusk`.
    pub control_husk: bool,
    /// `<AttachLimb>`.
    pub attach_limb: Option<AttachLimb>,
}

impl AfflictionPrefab {
    /// The text for a death by it (§2): its own text, else
    /// `causeofdeathdescription` as a text id or literally.
    pub fn cause_of_death_text(&self, text: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        self.death_text(
            "AfflictionCauseOfDeath",
            &self.cause_of_death_description,
            text,
        )
    }

    /// The same for whoever has died by it (`selfcauseofdeathdescription`).
    pub fn own_death_text(&self, text: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        let given = &self.self_cause_of_death_description;
        self.death_text("AfflictionCauseOfDeathSelf", given, text)
    }

    fn death_text(
        &self,
        what: &str,
        given: &str,
        text: &dyn Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let own = [&self.translation_override, &self.identifier];
        let key = own.into_iter().find(|k| !k.is_empty())?;
        text(&format!("{what}.{key}"))
            .or_else(|| text(given).filter(|_| !given.is_empty()))
            .or_else(|| (!given.is_empty()).then(|| given.to_owned()))
    }
}

/// One affliction prefab (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionPrefab {
    /// `identifier` as written (compared ignoring case).
    pub identifier: String,
    /// Element name.
    pub element_name: String,
    /// Behaviour class.
    pub class: AfflictionClass,
    /// Package index of the defining file.
    pub priority: usize,
    /// Network identifier (§1.3).
    pub uint_id: u32,
    /// `type`, lower-cased.
    pub affliction_type: String,
    /// `translationoverride` (default: the identifier).
    pub translation_override: String,
    /// `name` (fallback text).
    pub name: String,
    /// `nameidentifier`.
    pub name_identifier: String,
    /// `description` (fallback text).
    pub description: String,
    /// `causeofdeathdescription`.
    pub cause_of_death_description: String,
    /// `selfcauseofdeathdescription`.
    pub self_cause_of_death_description: String,
    /// `showdescriptionintooltip`.
    pub show_description_in_tooltip: bool,
    /// `iconcolors`.
    pub icon_colors: Vec<[u8; 4]>,
    /// `showbarinhealthmenu`.
    pub show_bar_in_health_menu: bool,
    /// `hideiconafterdelay`.
    pub hide_icon_after_delay: bool,
    /// `showiconthreshold`.
    pub show_icon_threshold: f32,
    /// `showicontoothersthreshold`.
    pub show_icon_to_others_threshold: f32,
    /// `showinhealthscannerthreshold`.
    pub show_in_health_scanner_threshold: f32,
    /// `damageoverlayalpha`.
    pub damage_overlay_alpha: f32,
    /// `burnoverlayalpha`.
    pub burn_overlay_alpha: f32,
    /// `afflictionoverlayalphaislinear`.
    pub affliction_overlay_alpha_is_linear: bool,
    /// `grainburst`.
    pub grain_burst: f32,
    /// `damageparticles`.
    pub damage_particles: bool,
    /// `achievementonreceived`.
    pub achievement_on_received: String,
    /// `achievementonremoved`.
    pub achievement_on_removed: String,
    /// `limbspecific`.
    pub limb_specific: bool,
    /// `indicatorlimb` (whole-body afflictions only; `None` when invalid).
    pub indicator_limb: Option<LimbType>,
    /// `isbuff`.
    pub is_buff: bool,
    /// `affectedbyattackmultipliers`.
    pub affected_by_attack_multipliers: bool,
    /// `affectmachines`.
    pub affect_machines: bool,
    /// `maxstrength`.
    pub max_strength: f32,
    /// `activationthreshold`.
    pub activation_threshold: f32,
    /// `duration`.
    pub duration: f32,
    /// `targets`, lower-cased; empty = every species.
    pub targets: Vec<String>,
    /// `resetbetweenrounds`.
    pub reset_between_rounds: bool,
    /// `treatmentthreshold`.
    pub treatment_threshold: f32,
    /// `treatmentsuggestionthreshold`.
    pub treatment_suggestion_threshold: f32,
    /// `vitalitylossrequiredfortreatment`.
    pub vitality_loss_required_for_treatment: bool,
    /// `ignoretreatmentifafflictedby`, lower-cased.
    pub ignore_treatment_if_afflicted_by: Vec<String>,
    /// `healableinmedicalclinic`.
    pub healable_in_medical_clinic: bool,
    /// `healcostmultiplier`.
    pub heal_cost_multiplier: f32,
    /// `basehealcost`.
    pub base_heal_cost: i32,
    /// `karmachangeonapplied`.
    pub karma_change_on_applied: f32,
    /// `flatkarmachangethreshold`.
    pub flat_karma_change_threshold: f32,
    /// `flatkarmachange`.
    pub flat_karma_change: f32,
    /// `medicalskillgain`.
    pub medical_skill_gain: f32,
    /// `weaponsskillgain`.
    pub weapons_skill_gain: f32,
    /// Husk parameters (class husk only).
    pub husk: Option<HuskParams>,
    /// `<Description>` children in document order.
    pub descriptions: Vec<AfflictionDescription>,
    /// `<Effect>` children in document order.
    pub effects: Vec<AfflictionEffect>,
    /// `<PeriodicEffect>` children in document order.
    pub periodic_effects: Vec<PeriodicEffect>,
    /// `<Icon>` (UI sprite data).
    pub icon: Option<Element>,
    /// `<AfflictionOverlay>` or `<AfflictionOverlayAnimated>` (UI).
    pub overlay: Option<Element>,
    /// Item → treatment suitability (non-zero entries, §8), filled after
    /// loading.
    pub treatments: Vec<(String, f32)>,
}

/// `talentbuff`: health scanner hides these by default.
const TALENT_BUFF: &str = "talentbuff";

impl AfflictionPrefab {
    /// Reads a prefab element. `identifier` is the trimmed, non-empty
    /// `identifier`; problems go to `errors` / `warnings`.
    pub(crate) fn read(
        el: &Element,
        identifier: &str,
        priority: usize,
        errors: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let a = Attrs(el);
        let class = AfflictionClass::from_element_name(&el.name);
        let affliction_type = a.string("type").trim().to_ascii_lowercase();
        let max_strength = a.f32("maxstrength", 100.0);
        let mut activation_threshold = a.f32("activationthreshold", 0.0);
        if identifier.eq_ignore_ascii_case("stun") && activation_threshold != 0.0 {
            // Matches original behaviour: the stun affliction always acts.
            warnings.push(format!(
                "the activation threshold of \"{identifier}\" is forced to 0"
            ));
            activation_threshold = 0.0;
        }
        let is_buff = a.bool("isbuff", false);
        let limb_specific = a.bool("limbspecific", false);
        let indicator_limb = if limb_specific {
            None
        } else {
            match a.raw("indicatorlimb") {
                None => Some(LimbType::Torso),
                Some(v) => {
                    let parsed = parse_limb_case_sensitive(v);
                    if parsed.is_none() {
                        errors.push(format!("invalid indicator limb \"{v}\""));
                    }
                    parsed
                }
            }
        };
        let show_icon_threshold = a.f32("showiconthreshold", activation_threshold.max(0.05));
        let show_icon_to_others_threshold = a.f32("showicontoothersthreshold", show_icon_threshold);
        let scanner_default = activation_threshold.max(if affliction_type == TALENT_BUFF {
            f32::MAX
        } else {
            show_icon_to_others_threshold
        });
        let treatment_threshold = a.f32("treatmentthreshold", activation_threshold.max(10.0));
        let mut targets = a.ids("targets");
        let husk = (class == AfflictionClass::Husk).then(|| {
            if !a.has("targets") {
                warnings.push(format!(
                    "husk affliction \"{identifier}\" has no targets; defaulting to human"
                ));
                targets = vec!["human".to_owned()];
            }
            read_husk(el, identifier, max_strength, errors, warnings)
        });
        let vitality_loss_default = !(affliction_type == "paralysis"
            || affliction_type == "poison"
            || class == AfflictionClass::Husk);
        let genetic =
            affliction_type == "geneticmaterialbuff" || affliction_type == "geneticmaterialdebuff";
        let flat_karma_change_threshold = a.f32("flatkarmachangethreshold", 0.0);
        let flat_karma_change = a.f32("flatkarmachange", 0.0);
        if flat_karma_change_threshold < 0.0 {
            errors.push(format!(
                "\"{identifier}\": flatkarmachangethreshold is negative"
            ));
        }
        if flat_karma_change_threshold > 0.0 && flat_karma_change == 0.0 {
            errors.push(format!(
                "\"{identifier}\": flatkarmachangethreshold is set without flatkarmachange"
            ));
        }
        if flat_karma_change_threshold > max_strength {
            errors.push(format!(
                "\"{identifier}\": flatkarmachangethreshold exceeds the max strength"
            ));
        }

        let mut descriptions = Vec::new();
        let mut effects = Vec::new();
        let mut periodic_effects = Vec::new();
        let mut icon = None;
        let mut overlay = None;
        for child in &el.children {
            let name = child.name.to_ascii_lowercase();
            match name.as_str() {
                "icon" => icon = Some(child.clone()),
                "afflictionoverlay" | "afflictionoverlayanimated" => overlay = Some(child.clone()),
                "description" => {
                    if let Some(d) = read_description(child, identifier, errors) {
                        descriptions.push(d);
                    }
                }
                "effect" => effects.push(AfflictionEffect::read(child, errors, warnings)),
                "periodiceffect" => periodic_effects.push(PeriodicEffect::read(child)),
                "statvalue" => errors.push(format!(
                    "\"{identifier}\": <StatValue> must be inside an <Effect>"
                )),
                "attachlimb" if class == AfflictionClass::Husk => {}
                _ => warnings.push(format!(
                    "\"{identifier}\": unrecognized element <{}>",
                    child.name
                )),
            }
        }
        for (i, e) in effects.iter().enumerate() {
            let overlaps = effects[..i]
                .iter()
                .any(|o| e.min_strength < o.max_strength && o.min_strength < e.max_strength);
            if overlaps {
                warnings.push(format!(
                    "\"{identifier}\": effect {i} overlaps an earlier effect's strength range"
                ));
            }
        }

        Self {
            identifier: identifier.to_owned(),
            element_name: el.name.clone(),
            class,
            priority,
            uint_id: 0,
            affliction_type,
            translation_override: a
                .raw("translationoverride")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(identifier)
                .to_owned(),
            name: a.string("name").to_owned(),
            name_identifier: a.string("nameidentifier").trim().to_owned(),
            description: a.string("description").to_owned(),
            cause_of_death_description: a.string("causeofdeathdescription").to_owned(),
            self_cause_of_death_description: a.string("selfcauseofdeathdescription").to_owned(),
            show_description_in_tooltip: a.bool("showdescriptionintooltip", true),
            icon_colors: a
                .raw("iconcolors")
                .map(|v| {
                    v.split(';')
                        .filter(|c| !c.trim().is_empty())
                        .map(abyssal_xml::color::parse_color_or_white)
                        .collect()
                })
                .unwrap_or_default(),
            show_bar_in_health_menu: a.bool("showbarinhealthmenu", true),
            hide_icon_after_delay: a.bool("hideiconafterdelay", false),
            show_icon_threshold,
            show_icon_to_others_threshold,
            show_in_health_scanner_threshold: a
                .f32("showinhealthscannerthreshold", scanner_default),
            damage_overlay_alpha: a.f32("damageoverlayalpha", 0.0),
            burn_overlay_alpha: a.f32("burnoverlayalpha", 0.0),
            affliction_overlay_alpha_is_linear: a.bool("afflictionoverlayalphaislinear", false),
            grain_burst: a.f32("grainburst", 0.0),
            damage_particles: a.bool("damageparticles", true),
            achievement_on_received: a.string("achievementonreceived").trim().to_owned(),
            achievement_on_removed: a.string("achievementonremoved").trim().to_owned(),
            limb_specific,
            indicator_limb,
            is_buff,
            affected_by_attack_multipliers: a.bool("affectedbyattackmultipliers", !is_buff),
            affect_machines: a.bool("affectmachines", true),
            max_strength,
            activation_threshold,
            duration: a.f32("duration", 0.0),
            targets,
            reset_between_rounds: a.bool("resetbetweenrounds", false),
            treatment_threshold,
            treatment_suggestion_threshold: a
                .f32("treatmentsuggestionthreshold", treatment_threshold),
            vitality_loss_required_for_treatment: a
                .bool("vitalitylossrequiredfortreatment", vitality_loss_default),
            ignore_treatment_if_afflicted_by: a.ids("ignoretreatmentifafflictedby"),
            healable_in_medical_clinic: a.bool("healableinmedicalclinic", !is_buff && !genetic),
            heal_cost_multiplier: a.f32("healcostmultiplier", 1.0),
            base_heal_cost: a.i32("basehealcost", 0),
            karma_change_on_applied: a.f32("karmachangeonapplied", 0.0),
            flat_karma_change_threshold,
            flat_karma_change,
            medical_skill_gain: a.f32("medicalskillgain", 0.0),
            weapons_skill_gain: a.f32("weaponsskillgain", 0.0),
            husk,
            descriptions,
            effects,
            periodic_effects,
            icon,
            overlay,
            treatments: Vec::new(),
        }
    }

    /// Whether `id` names this prefab's identifier or type (ignoring
    /// case); many rules match "identifier or type".
    pub fn matches(&self, id: &str) -> bool {
        self.identifier.eq_ignore_ascii_case(id)
            || (!self.affliction_type.is_empty() && self.affliction_type.eq_ignore_ascii_case(id))
    }

    /// Whether the type equals `t` (ignoring case).
    pub fn is_type(&self, t: &str) -> bool {
        self.affliction_type.eq_ignore_ascii_case(t)
    }

    /// The active effect index for strength `s` (§3.2).
    pub fn effect_at(&self, s: f32) -> Option<usize> {
        select_effect(&self.effects, s)
    }

    /// Vitality decrease of strength `s` with effect `effect` (the one
    /// selected by the instance's current strength) for max vitality `m`
    /// (§3.4). Limb multipliers are not applied.
    pub fn vitality_decrease(&self, effect: Option<usize>, s: f32, m: f32) -> f32 {
        if s < self.activation_threshold {
            return 0.0;
        }
        let Some(e) = effect.and_then(|i| self.effects.get(i)) else {
            return 0.0;
        };
        if e.empty_range() {
            return 0.0;
        }
        let f = e.factor(s.min(self.max_strength).max(0.0));
        let d = lerp(e.min_vitality_decrease, e.max_vitality_decrease, f);
        if e.multiply_by_max_vitality { d * m } else { d }
    }

    /// Nominal vitality decrease of a strength with the effect it selects
    /// and max vitality 100 (attack result damage, §3.4 step 4).
    pub fn nominal_decrease(&self, s: f32) -> f32 {
        self.vitality_decrease(self.effect_at(s), s, 100.0)
    }

    /// The description for `strength` and a viewer (§2.5); `None` → the
    /// default description.
    pub fn description_for(
        &self,
        strength: f32,
        self_view: bool,
    ) -> Option<&AfflictionDescription> {
        self.descriptions.iter().find(|d| {
            d.min_strength <= strength
                && strength <= d.max_strength
                && match d.target {
                    DescriptionTarget::Any => true,
                    DescriptionTarget::Self_ => self_view,
                    DescriptionTarget::OtherCharacter => !self_view,
                }
        })
    }
}

/// A limb type by its exact name or number (`indicatorlimb`, §2.2).
fn parse_limb_case_sensitive(value: &str) -> Option<LimbType> {
    let v = value.trim();
    if let Some((_, l)) = LimbType::NAMES.iter().find(|(n, _)| *n == v) {
        return Some(*l);
    }
    let i: usize = v.parse().ok()?;
    LimbType::NAMES.get(i).map(|(_, l)| *l)
}

fn read_description(
    el: &Element,
    identifier: &str,
    errors: &mut Vec<String>,
) -> Option<AfflictionDescription> {
    let a = Attrs(el);
    let text_identifier = a.string("textidentifier").trim().to_owned();
    let text = a.string("text").to_owned();
    if text_identifier.is_empty() && text.is_empty() {
        errors.push(format!(
            "\"{identifier}\": a description has neither text nor a text identifier"
        ));
        return None;
    }
    let min_strength = a.f32("minstrength", 0.0);
    let max_strength = a.f32("maxstrength", 100.0);
    if min_strength >= max_strength {
        errors.push(format!(
            "\"{identifier}\": a description's minstrength is not below its maxstrength"
        ));
        return None;
    }
    let target = match a.raw("target").map(str::trim) {
        None => DescriptionTarget::Any,
        Some(t) if t.eq_ignore_ascii_case("any") || t == "0" => DescriptionTarget::Any,
        Some(t) if t.eq_ignore_ascii_case("self") || t == "1" => DescriptionTarget::Self_,
        Some(t) if t.eq_ignore_ascii_case("othercharacter") || t == "2" => {
            DescriptionTarget::OtherCharacter
        }
        Some(t) => {
            errors.push(format!(
                "\"{identifier}\": invalid description target \"{t}\""
            ));
            DescriptionTarget::Any
        }
    };
    Some(AfflictionDescription {
        text_identifier,
        text,
        min_strength,
        max_strength,
        target,
    })
}

fn read_husk(
    el: &Element,
    identifier: &str,
    max_strength: f32,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> HuskParams {
    let a = Attrs(el);
    let husked_species_name = match a.raw("huskedspeciesname") {
        Some(n) => n.replace("[speciesname]", "").trim().to_owned(),
        None => {
            warnings.push(format!(
                "husk affliction \"{identifier}\" has no huskedspeciesname; using \"husk\""
            ));
            "husk".to_owned()
        }
    };
    let dormant_threshold = a.f32("dormantthreshold", max_strength * 0.5);
    let active_threshold = a.f32("activethreshold", max_strength * 0.75);
    let transition_threshold = a.f32("transitionthreshold", max_strength);
    if dormant_threshold > active_threshold {
        errors.push(format!(
            "\"{identifier}\": the dormant threshold is above the active threshold"
        ));
    }
    if active_threshold > transition_threshold {
        errors.push(format!(
            "\"{identifier}\": the active threshold is above the transition threshold"
        ));
    }
    let attach_limb = el.child("attachlimb").map(|c| {
        let c = Attrs(c);
        let limb_type = match c.raw("type") {
            None => LimbType::None,
            Some(v) => LimbType::parse(v).unwrap_or_else(|| {
                errors.push(format!(
                    "\"{identifier}\": invalid attach limb type \"{v}\""
                ));
                LimbType::None
            }),
        };
        AttachLimb {
            id: c.i32("id", -1),
            name: c.string("name").to_owned(),
            limb_type,
        }
    });
    HuskParams {
        husked_species_name,
        dormant_threshold,
        active_threshold,
        transition_threshold,
        transform_threshold_on_death: a.f32("transformthresholdondeath", active_threshold),
        transfer_buffs: a.bool("transferbuffs", true),
        send_messages: a.bool("sendmessages", true),
        cause_speech_impediment: a.bool("causespeechimpediment", true),
        needs_air: a.bool("needsair", false),
        control_husk: a.bool("controlhusk", false),
        attach_limb,
    }
}
