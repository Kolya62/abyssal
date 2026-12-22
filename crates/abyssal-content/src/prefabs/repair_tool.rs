// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `<RepairTool>` components of an item prefab: the attributes, the
//! `<Fixable>`/`<NonFixable>` lists, the light child and the quality stats
//! the tool reads.
//!
//! Rules: `docs/specs/repair-tool.md` §2 (data), §3 (vanilla values).
//! Particle emitters, status effects, sounds and required items are read
//! by their own parsers from the component element.

use abyssal_xml::{Element, values};

use super::ItemPrefab;
use super::attrs::{bool_or, color_or, f32_or, vec2_or};

/// `usablein` (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsableIn {
    /// Only out of water.
    Air,
    /// Only in water.
    Water,
    /// Anywhere (default).
    #[default]
    Both,
    /// Never (a use always fails).
    None,
}

impl UsableIn {
    /// Parses the attribute value (case-insensitive); unknown → `None` of
    /// the option (the caller keeps the default).
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "air" => Self::Air,
            "water" => Self::Water,
            "both" => Self::Both,
            "none" => Self::None,
            _ => return None,
        })
    }
}

/// The light child of a tool (§2.2, §10.3): lit while the tool is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolLight {
    /// `LightColor` (alpha scales intensity).
    pub color: [u8; 4],
    /// `Range` (px).
    pub range: f32,
    /// `Flicker` 0…1.
    pub flicker: f32,
    /// `FlickerSpeed`.
    pub flicker_speed: f32,
    /// `LightOffset` (px, × item scale).
    pub offset: [f32; 2],
    /// `CastShadows`.
    pub cast_shadows: bool,
}

/// One `<RepairTool>` component (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct RepairToolDef {
    /// Index among the item's components.
    pub component: usize,
    /// `usablein`.
    pub usable_in: UsableIn,
    /// `disallowusingbycharacters`.
    pub disallow_using_by_characters: bool,
    /// `range` (px).
    pub range: f32,
    /// `spread` (degrees, at degree of success 1).
    pub spread: f32,
    /// `unskilledspread` (degrees, at degree of success 0).
    pub unskilled_spread: f32,
    /// `structurefixamount` (per use call, not × dt).
    pub structure_fix_amount: f32,
    /// `levelwallfixamount` (per second).
    pub level_wall_fix_amount: f32,
    /// `firedamage` (per second).
    pub fire_damage: f32,
    /// `extinguishamount` (fire width per second).
    pub extinguish_amount: f32,
    /// `wateramount` (per second).
    pub water_amount: f32,
    /// `fertilizeramount` (per second).
    pub fertilizer_amount: f32,
    /// `barrelpos` (px, not scaled by the item scale).
    pub barrel_pos: [f32; 2],
    /// `barrelrotation` (degrees).
    pub barrel_rotation: f32,
    /// `repairthroughwalls`.
    pub repair_through_walls: bool,
    /// `repairmultiple`.
    pub repair_multiple: bool,
    /// `repairmultiplewalls` (default true).
    pub repair_multiple_walls: bool,
    /// `repairthroughholes`.
    pub repair_through_holes: bool,
    /// `maxoverlappingwalldist` (px, default 100).
    pub max_overlapping_wall_dist: f32,
    /// `deattachspeed` (default 1).
    pub deattach_speed: f32,
    /// `hititems` (default true).
    pub hit_items: bool,
    /// `hitbrokendoors`.
    pub hit_broken_doors: bool,
    /// `ignorecharacters`.
    pub ignore_characters: bool,
    /// `fireprobability` (per second).
    pub fire_probability: f32,
    /// `targetforce`.
    pub target_force: f32,
    /// `<Fixable>` identifiers, lowercase (`structure` = every wall).
    pub fixable: Vec<String>,
    /// `<NonFixable>` identifiers or tags, lowercase.
    pub non_fixable: Vec<String>,
    /// The `<LightComponent>` child.
    pub light: Option<ToolLight>,
    /// The tool is nested in an `<Engine>` (DLC plasma thruster, §4.6).
    pub in_engine: bool,
}

impl RepairToolDef {
    /// Reads one component element; content errors go to `errors`.
    pub fn parse(el: &Element, component: usize, errors: &mut Vec<String>) -> Self {
        // Matches original behaviour: `limbfixamount` is refused (§2.1).
        if el.attr("limbfixamount").is_some() {
            errors.push(
                "RepairTool: \"limbfixamount\" is not supported, use a status effect with \
                 afflictions instead"
                    .to_owned(),
            );
        }
        let mut fixable = Vec::new();
        let mut non_fixable = Vec::new();
        for c in &el.children {
            if c.is("fixable") {
                if let Some(name) = c.attr("name") {
                    errors.push(format!(
                        "RepairTool: <Fixable name=\"{name}\"> is not supported, use \
                         identifiers instead"
                    ));
                    push_list(&mut fixable, name);
                }
                for key in ["identifier", "identifiers"] {
                    if let Some(v) = c.attr(key) {
                        push_list(&mut fixable, v);
                    }
                }
            } else if c.is("nonfixable") {
                for key in ["identifier", "identifiers"] {
                    if let Some(v) = c.attr(key) {
                        push_list(&mut non_fixable, v);
                    }
                }
            }
        }
        let light = el
            .children
            .iter()
            .find(|c| c.is("lightcomponent"))
            .map(|l| ToolLight {
                color: color_or(l, "lightcolor", color_or(l, "color", [255; 4])),
                range: f32_or(l, "range", 100.0).clamp(0.0, 4096.0),
                flicker: f32_or(l, "flicker", 0.0).clamp(0.0, 1.0),
                flicker_speed: f32_or(l, "flickerspeed", 1.0),
                offset: vec2_or(l, "lightoffset", [0.0; 2]),
                cast_shadows: bool_or(l, "castshadows", true),
            });
        Self {
            component,
            usable_in: el
                .attr("usablein")
                .and_then(UsableIn::parse)
                .unwrap_or_default(),
            disallow_using_by_characters: bool_or(el, "disallowusingbycharacters", false),
            range: f32_or(el, "range", 0.0),
            spread: f32_or(el, "spread", 0.0),
            unskilled_spread: f32_or(el, "unskilledspread", 0.0),
            structure_fix_amount: f32_or(el, "structurefixamount", 0.0),
            level_wall_fix_amount: f32_or(el, "levelwallfixamount", 0.0),
            fire_damage: f32_or(el, "firedamage", 0.0),
            extinguish_amount: f32_or(el, "extinguishamount", 0.0),
            water_amount: f32_or(el, "wateramount", 0.0),
            fertilizer_amount: f32_or(el, "fertilizeramount", 0.0),
            barrel_pos: vec2_or(el, "barrelpos", [0.0; 2]),
            barrel_rotation: f32_or(el, "barrelrotation", 0.0),
            repair_through_walls: bool_or(el, "repairthroughwalls", false),
            repair_multiple: bool_or(el, "repairmultiple", false),
            repair_multiple_walls: bool_or(el, "repairmultiplewalls", true),
            repair_through_holes: bool_or(el, "repairthroughholes", false),
            max_overlapping_wall_dist: f32_or(el, "maxoverlappingwalldist", 100.0),
            deattach_speed: f32_or(el, "deattachspeed", 1.0),
            hit_items: bool_or(el, "hititems", true),
            hit_broken_doors: bool_or(el, "hitbrokendoors", false),
            ignore_characters: bool_or(el, "ignorecharacters", false),
            fire_probability: f32_or(el, "fireprobability", 0.0),
            target_force: f32_or(el, "targetforce", 0.0),
            fixable,
            non_fixable,
            light,
            in_engine: false,
        }
    }

    /// The structure prefab may be repaired or damaged by this tool
    /// (§7.1 step 3): `structure`, or its identifier listed.
    pub fn is_fixable(&self, identifier: &str) -> bool {
        self.fixable
            .iter()
            .any(|f| f == "structure" || f.eq_ignore_ascii_case(identifier))
    }

    /// The structure is excluded by identifier or by any tag (§7.1 step 4).
    pub fn is_non_fixable(&self, identifier: &str, tags: &[String]) -> bool {
        self.non_fixable.iter().any(|n| {
            n.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| t.eq_ignore_ascii_case(n))
        })
    }
}

fn push_list(out: &mut Vec<String>, value: &str) {
    for v in values::identifier_list(value) {
        let v = v.trim().to_ascii_lowercase();
        if !v.is_empty() && !out.contains(&v) {
            out.push(v);
        }
    }
}

/// A `<QualityStat>` of the item's `<Quality>` component.
#[derive(Debug, Clone, PartialEq)]
pub struct QualityStat {
    /// `stattype`, lowercase.
    pub stat: String,
    /// `value` per quality level.
    pub value: f32,
}

/// The `<QualityStat>`s of an item's components.
pub fn quality_stats(components: &[super::item::ComponentDef]) -> Vec<QualityStat> {
    components
        .iter()
        .filter(|c| c.name.eq_ignore_ascii_case("quality"))
        .flat_map(|c| &c.element.children)
        .filter(|s| {
            ["qualitystat", "stattype", "statvalue"]
                .iter()
                .any(|n| s.is(n))
        })
        .map(|s| QualityStat {
            stat: s.attr("stattype").unwrap_or("").trim().to_ascii_lowercase(),
            value: f32_or(s, "value", 0.0),
        })
        .collect()
}

/// The repair tools of an item prefab and what they need besides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RepairToolDefs {
    /// Tools in component order (the extinguisher has two).
    pub tools: Vec<RepairToolDef>,
    /// `<Quality>` stats of the item.
    pub quality: Vec<QualityStat>,
    /// Content errors (reported, never fatal).
    pub errors: Vec<String>,
}

impl RepairToolDefs {
    /// Reads every `<RepairTool>` of a parsed item prefab.
    pub fn parse(prefab: &ItemPrefab) -> Self {
        let mut defs = Self::default();
        // Tools nested in an engine use themselves while it runs (§4.6).
        let in_engine: Vec<&Element> = prefab
            .components
            .iter()
            .filter(|c| c.name.eq_ignore_ascii_case("engine"))
            .flat_map(|c| c.element.children.iter().filter(|x| x.is("repairtool")))
            .collect();
        for (k, c) in prefab.components.iter().enumerate() {
            let name = c.name.to_ascii_lowercase();
            if name == "repairtool" {
                let mut def = RepairToolDef::parse(&c.element, k, &mut defs.errors);
                def.in_engine = in_engine.iter().any(|e| **e == c.element);
                defs.tools.push(def);
            }
        }
        defs.quality = quality_stats(&prefab.components);
        defs
    }

    /// The tool of component `k`.
    pub fn tool(&self, k: usize) -> Option<&RepairToolDef> {
        self.tools.iter().find(|t| t.component == k)
    }

    /// The quality stat value per level (0 when absent).
    pub fn quality_stat(&self, stat: &str) -> f32 {
        self.quality
            .iter()
            .filter(|q| q.stat.eq_ignore_ascii_case(stat))
            .map(|q| q.value)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn el(xml: &str) -> Element {
        Document::parse(xml).expect("xml").root
    }

    #[test]
    fn defaults() {
        let mut errors = Vec::new();
        let d = RepairToolDef::parse(&el("<RepairTool/>"), 2, &mut errors);
        assert!(errors.is_empty());
        assert_eq!(d.component, 2);
        assert_eq!(d.usable_in, UsableIn::Both);
        assert_eq!((d.range, d.structure_fix_amount), (0.0, 0.0));
        assert!(d.repair_multiple_walls && d.hit_items);
        assert!(!d.repair_multiple && !d.repair_through_walls && !d.repair_through_holes);
        assert_eq!(d.max_overlapping_wall_dist, 100.0);
        assert_eq!(d.deattach_speed, 1.0);
        assert!(d.fixable.is_empty() && d.light.is_none());
    }

    #[test]
    fn welder_like_tool() {
        let mut errors = Vec::new();
        let d = RepairToolDef::parse(
            &el(
                r#"<RepairTool firedamage="10.0" structurefixamount="2.0" range="150"
                barrelpos="35,12" particles="weld" repairmultiple="true" UsableIn="air"
                levelwallfixamount="-0.425" targetforce="10" IgnoreCharacters="true">
                <Fixable identifier="structure"/><NonFixable identifier="thalamus,ice"/>
                <LightComponent LightColor="255,229,178,100" Range="150" Flicker="0.5"/>
              </RepairTool>"#,
            ),
            1,
            &mut errors,
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(d.range, 150.0);
        assert_eq!(d.barrel_pos, [35.0, 12.0]);
        assert_eq!(d.structure_fix_amount, 2.0);
        assert_eq!(d.level_wall_fix_amount, -0.425);
        assert_eq!(d.usable_in, UsableIn::Air);
        assert!(d.repair_multiple && d.ignore_characters);
        assert!(d.is_fixable("anywall"));
        assert!(d.is_non_fixable("thalamus", &[]));
        assert!(d.is_non_fixable("wallx", &["ice".to_owned()]));
        assert!(!d.is_non_fixable("wallx", &["wall".to_owned()]));
        let l = d.light.expect("light");
        assert_eq!(
            (l.color, l.range, l.flicker),
            ([255, 229, 178, 100], 150.0, 0.5)
        );
    }

    #[test]
    fn load_errors() {
        // §2.1: `limbfixamount` and the legacy `<Fixable name>` are errors;
        // the name is still added.
        let mut errors = Vec::new();
        let d = RepairToolDef::parse(
            &el(r#"<RepairTool limbfixamount="1"><Fixable name="shell"/></RepairTool>"#),
            0,
            &mut errors,
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(d.is_fixable("shell") && !d.is_fixable("other"));
    }
}
