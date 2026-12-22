// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Damage modifiers (`<damagemodifier>`) of limbs and wearables: armour,
//! with sectors and projectile deflection.
//!
//! Rules: `docs/specs/character-health.md` §5.5 step 3 (how limb damage uses
//! them, penetration), §5.5.1 (data, matching, where a limb's list comes
//! from, armour sector), §5.6 D–F (worked examples).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use abyssal_xml::Element;
use abyssal_xml::values::identifier_list;

use crate::prefabs::attrs::{bool_or, f32_or, str_or};

/// One `<damagemodifier>`.
#[derive(Debug, Clone, PartialEq)]
pub struct DamageModifier {
    /// `damagemultiplier` (1).
    pub damage_multiplier: f32,
    /// `probabilitymultiplier` (1).
    pub probability_multiplier: f32,
    /// `armorsector` (radians; default 0 … 2π).
    pub armor_sector: [f32; 2],
    /// `deflectprojectiles`.
    pub deflect_projectiles: bool,
    /// `afflictionidentifiers` (lower-case).
    pub identifiers: Vec<String>,
    /// `afflictiontypes` (lower-case).
    pub types: Vec<String>,
    /// `afflictionidentifiers` as written (trimmed, original casing): the
    /// label fallback of the item tooltip (`inventory-hud.md` §9.4.2).
    pub written_identifiers: Vec<String>,
    /// `afflictiontypes` as written (trimmed, original casing).
    pub written_types: Vec<String>,
    /// `damagesound` (client).
    pub damage_sound: String,
    /// `damageparticle` (client).
    pub damage_particle: String,
}

impl Default for DamageModifier {
    fn default() -> Self {
        Self {
            damage_multiplier: 1.0,
            probability_multiplier: 1.0,
            armor_sector: [0.0, TAU],
            deflect_projectiles: false,
            identifiers: Vec::new(),
            types: Vec::new(),
            written_identifiers: Vec::new(),
            written_types: Vec::new(),
            damage_sound: String::new(),
            damage_particle: String::new(),
        }
    }
}

impl DamageModifier {
    /// Parses a `<damagemodifier>`; content errors (the legacy
    /// `afflictionnames`) go to `errors`, the modifier still loads.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        if el.attr("afflictionnames").is_some() {
            errors.push(
                "damage modifier: the legacy \"afflictionnames\" attribute is not supported"
                    .to_owned(),
            );
        }
        let list = |name: &str| -> Vec<String> {
            identifier_list(str_or(el, name))
                .map(str::to_lowercase)
                .collect()
        };
        let written = |name: &str| -> Vec<String> {
            identifier_list(str_or(el, name))
                .map(str::to_owned)
                .collect()
        };
        let sector = str_or(el, "armorsector");
        let armor_sector =
            parse_pair(sector).map_or([0.0, TAU], |[a, b]| [a.to_radians(), b.to_radians()]);
        Self {
            damage_multiplier: f32_or(el, "damagemultiplier", 1.0),
            probability_multiplier: f32_or(el, "probabilitymultiplier", 1.0),
            armor_sector,
            deflect_projectiles: bool_or(el, "deflectprojectiles", false),
            identifiers: list("afflictionidentifiers"),
            types: list("afflictiontypes"),
            written_identifiers: written("afflictionidentifiers"),
            written_types: written("afflictiontypes"),
            damage_sound: str_or(el, "damagesound").trim().to_owned(),
            damage_particle: str_or(el, "damageparticle").trim().to_owned(),
        }
    }

    /// The `<damagemodifier>` children of an element, in document order.
    pub fn children(el: &Element, errors: &mut Vec<String>) -> Vec<Self> {
        el.children
            .iter()
            .filter(|c| c.is("damagemodifier"))
            .map(|c| Self::parse(c, errors))
            .collect()
    }

    /// Matching (§5.5.1): both lists empty → every affliction; otherwise
    /// the identifier is listed or the affliction's type is listed.
    pub fn matches(&self, identifier: &str, affliction_type: &str) -> bool {
        if self.identifiers.is_empty() && self.types.is_empty() {
            return true;
        }
        self.identifiers
            .iter()
            .any(|i| i.eq_ignore_ascii_case(identifier))
            || self
                .types
                .iter()
                .any(|t| t.eq_ignore_ascii_case(affliction_type))
    }

    /// Whether it counts for a type of affliction as a whole (hit
    /// particles, §5.5 step 4): listed, or no types are listed.
    pub fn matches_type(&self, affliction_type: &str) -> bool {
        self.types.is_empty()
            || self
                .types
                .iter()
                .any(|t| t.eq_ignore_ascii_case(affliction_type))
    }

    /// The multiplier this modifier applies with `penetration` (§5.5 step
    /// 3): a deflecting multiplier below 1 is raised towards 1 (not
    /// clamped).
    pub fn multiplier(&self, penetration: f32) -> f32 {
        let m = self.damage_multiplier;
        if self.deflect_projectiles && m < 1.0 {
            m + (1.0 - m) * penetration
        } else {
            m
        }
    }

    /// `SectorHit` (§5.5.1): is a hit coming from direction `w` (from the
    /// limb towards the hit point) inside the armour sector of a limb with
    /// facing `dir` and body angle `angle`?
    pub fn sector_hit(&self, dir: f32, angle: f32, w: [f32; 2]) -> bool {
        sector_hit(self.armor_sector, dir, angle, w)
    }
}

/// `SectorHit` with the sector given (§5.5.1).
pub fn sector_hit(sector: [f32; 2], dir: f32, angle: f32, w: [f32; 2]) -> bool {
    let [a, b] = sector;
    if a == 0.0 && b == 0.0 {
        return false;
    }
    if (b - a).abs() >= TAU {
        return true;
    }
    let beta = if dir < 0.0 { angle - PI } else { angle };
    let mid = (a + b) / 2.0;
    let offset = (FRAC_PI_2 - mid) * dir;
    let axis = [(beta + offset).cos(), (beta + offset).sin()];
    let len = w[0].hypot(w[1]);
    let dot = (axis[0] * w[0] + axis[1] * w[1]) / len;
    let between = dot.clamp(-1.0, 1.0).acos();
    // A zero vector gives NaN: never hit.
    between < (a - b).abs() / 2.0
}

/// "a,b" → two floats.
fn parse_pair(v: &str) -> Option<[f32; 2]> {
    let mut it = v.split(',').map(|s| s.trim().parse::<f32>());
    let a = it.next()?.ok()?;
    let b = it.next()?.ok()?;
    Some([a, b])
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn parse(xml: &str) -> DamageModifier {
        let doc = Document::parse(xml).expect("xml");
        let mut errors = Vec::new();
        DamageModifier::parse(&doc.root, &mut errors)
    }

    #[test]
    fn defaults_and_matching() {
        let m = parse(
            r#"<damagemodifier afflictionidentifiers="blunttrauma,GunshotWound" damagemultiplier="0.5"/>"#,
        );
        assert_eq!(m.armor_sector, [0.0, TAU]);
        assert!(m.matches("gunshotwound", "damage"));
        assert!(!m.matches("burn", "burn"));
        let all = parse("<damagemodifier/>");
        assert!(all.matches("anything", "x"));
        let typed = parse(r#"<damagemodifier afflictiontypes="burn"/>"#);
        assert!(typed.matches("burn", "burn") && !typed.matches("burn", "damage"));
    }

    #[test]
    fn penetration_lifts_deflecting_modifiers_only() {
        // `attacks-and-explosions.md` §5.2 step 3: armour 0.3, p 0.1 → 0.37;
        // p 1.3 → 1.21 (not clamped).
        let m = parse(r#"<damagemodifier damagemultiplier="0.3" deflectprojectiles="true"/>"#);
        assert!((m.multiplier(0.1) - 0.37).abs() < 1e-6);
        assert!((m.multiplier(1.3) - 1.21).abs() < 1e-5);
        let plain = parse(r#"<damagemodifier damagemultiplier="0.5"/>"#);
        assert_eq!(plain.multiplier(1.0), 0.5);
    }

    #[test]
    fn worked_example_e_sectors() {
        // §5.6 E: "0,180", body angle 0.
        let m = parse(r#"<damagemodifier armorsector="0,180"/>"#);
        assert!(
            m.sector_hit(1.0, 0.0, [0.5, 0.0]),
            "from the right, facing right"
        );
        assert!(!m.sector_hit(1.0, 0.0, [-0.5, 0.0]), "from the left");
        assert!(
            m.sector_hit(-1.0, 0.0, [-0.5, 0.0]),
            "facing left: left armoured"
        );
        assert!(!m.sector_hit(-1.0, 0.0, [0.5, 0.0]));
        assert!(!m.sector_hit(1.0, 0.0, [0.0, 0.0]), "centre: NaN");
        let full = parse("<damagemodifier/>");
        assert!(full.sector_hit(1.0, 0.0, [0.0, 0.0]));
        let none = parse(r#"<damagemodifier armorsector="0,0"/>"#);
        assert!(!none.sector_hit(1.0, 0.0, [1.0, 0.0]));
        // "−90,90": axis = body angle + 90° × D: hits from above.
        let up = parse(r#"<damagemodifier armorsector="-90,90"/>"#);
        assert!(up.sector_hit(1.0, 0.0, [0.0, 1.0]));
        assert!(!up.sector_hit(1.0, 0.0, [0.0, -1.0]));
    }

    #[test]
    fn legacy_names_are_an_error() {
        let doc = Document::parse(r#"<damagemodifier afflictionnames="x"/>"#).expect("xml");
        let mut errors = Vec::new();
        let _ = DamageModifier::parse(&doc.root, &mut errors);
        assert_eq!(errors.len(), 1);
    }
}
