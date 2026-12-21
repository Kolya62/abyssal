// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `<aitarget>` element of an item prefab.
//!
//! Rules: docs/specs/ai-core.md §4.2 (attributes, clamping of the start
//! values), docs/specs/sonar.md §2.1 (the sonar `Range` rule needs the
//! element order).

use abyssal_xml::Element;

/// `<aitarget>` data (§4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct AiTargetDef {
    /// Minimum sight range.
    pub min_sight: f32,
    /// Maximum sight range.
    pub max_sight: f32,
    /// Minimum sound range.
    pub min_sound: f32,
    /// Maximum sound range.
    pub max_sound: f32,
    /// Seconds of a full fade.
    pub fade_out: f32,
    /// Both ranges constant at their maxima.
    pub static_target: bool,
    /// Sight constant at its maximum.
    pub static_sight: bool,
    /// Sound constant at its maximum.
    pub static_sound: bool,
    /// Sonar display multiplier.
    pub sound_on_sonar_multiplier: f32,
    /// Sonar disruption.
    pub sonar_disruption: f32,
    /// Sonar label (text id or literal).
    pub sonar_label: String,
    /// `type="HumanOnly"`: monsters ignore it.
    pub human_only: bool,
    /// The element comes before the item's sonar component element (the
    /// sonar `Range` rule fires only then, `sonar.md` §2.1).
    pub before_sonar: bool,
}

fn f(el: &Element, name: &str) -> Option<f32> {
    el.attributes
        .iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case(name))
        .filter_map(|(_, v)| v.trim().parse::<f32>().ok())
        .next_back()
}

fn b(el: &Element, name: &str) -> bool {
    el.attributes
        .iter()
        .rfind(|(n, _)| n.eq_ignore_ascii_case(name))
        .is_some_and(|(_, v)| v.trim().eq_ignore_ascii_case("true"))
}

impl AiTargetDef {
    /// Reads the item's `<aitarget>` child, if any.
    pub fn parse(item: &Element) -> Option<Self> {
        let index = item.children.iter().position(|c| c.is("aitarget"))?;
        let el = &item.children[index];
        let sonar = item.children.iter().position(|c| c.is("sonar"));
        // The setter clamps `sightrange` against the defaults 0…100 000
        // before it becomes the default maximum (§4.2).
        let sight = f(el, "sightrange").unwrap_or(0.0).clamp(0.0, 100_000.0);
        let sound = f(el, "soundrange").unwrap_or(0.0).clamp(0.0, 100_000.0);
        let static_target = b(el, "static");
        let kind = el
            .attributes
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("type"))
            .map(|(_, v)| v.trim().to_owned())
            .unwrap_or_default();
        Some(Self {
            min_sight: f(el, "minsightrange").unwrap_or(0.0),
            max_sight: f(el, "maxsightrange").unwrap_or(sight),
            min_sound: f(el, "minsoundrange").unwrap_or(0.0),
            max_sound: f(el, "maxsoundrange").unwrap_or(sound),
            fade_out: f(el, "fadeouttime").unwrap_or(2.0),
            static_target,
            static_sight: static_target || b(el, "staticsight"),
            static_sound: static_target || b(el, "staticsound"),
            sound_on_sonar_multiplier: f(el, "soundrangeonsonarmultiplier").unwrap_or(1.0),
            sonar_disruption: f(el, "sonardisruption").unwrap_or(0.0),
            sonar_label: el
                .attributes
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("sonarlabel"))
                .map(|(_, v)| v.clone())
                .unwrap_or_default(),
            human_only: kind.eq_ignore_ascii_case("humanonly"),
            before_sonar: sonar.is_some_and(|s| index < s),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn vanilla_shapes() {
        let door =
            Document::parse(r#"<Item><AiTarget sightrange="1500" static="true"/></Item>"#).unwrap();
        let d = AiTargetDef::parse(&door.root).unwrap();
        assert_eq!((d.max_sight, d.min_sight), (1500.0, 0.0));
        assert!(d.static_sight && d.static_sound);
        let nav = Document::parse(
            r#"<Item><Sonar/><aitarget sightrange="200" soundrange="8000" staticsight="true" fadeouttime="5"/></Item>"#,
        )
        .unwrap();
        let n = AiTargetDef::parse(&nav.root).unwrap();
        assert_eq!((n.max_sight, n.max_sound, n.fade_out), (200.0, 8000.0, 5.0));
        assert!(n.static_sight && !n.static_sound && !n.before_sonar);
        let engine = Document::parse(
            r#"<Item><aitarget minsightrange="1000" maxsightrange="4000" soundrange="5000"/></Item>"#,
        )
        .unwrap();
        let e = AiTargetDef::parse(&engine.root).unwrap();
        assert_eq!(
            (e.min_sight, e.max_sight, e.max_sound),
            (1000.0, 4000.0, 5000.0)
        );
        assert!(AiTargetDef::parse(&Document::parse("<Item/>").unwrap().root).is_none());
    }
}
