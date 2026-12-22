// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Recipe data of item prefabs: `<Fabricate>` recipes with their required
//! items and skills and the recipe hash, `<Deconstruct>` outputs, the
//! item categories and the default price.
//! Rules: `docs/specs/fabricators.md` §1, §2, §8.2; identifier hashes
//! `docs/specs/xml-reading.md` §4.8.

use abyssal_xml::Element;
use abyssal_xml::values::{identifier_list, parse_bool, parse_f32, parse_i32};
use md5::{Digest, Md5};

/// The string → uint32 hash of `xml-reading.md` §4.8 (MD5, then rotate
/// left by 5 and XOR each digest byte), applied to `s` as is.
pub fn string_hash(s: &str) -> u32 {
    Md5::digest(s.as_bytes())
        .iter()
        .fold(0u32, |v, &b| v.rotate_left(5) ^ u32::from(b))
}

/// The numeric id of an identifier: the hash of the lower-cased
/// identifier (without the collision bump of prefab ids).
pub fn identifier_hash(identifier: &str) -> u32 {
    string_hash(&identifier.to_lowercase())
}

/// One `<RequiredItem>` (§1.3).
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredItem {
    /// A specific prefab.
    pub identifier: Option<String>,
    /// Any prefab with the tag (when there is no identifier).
    pub tag: Option<String>,
    /// How many.
    pub amount: u32,
    /// Lowest acceptable condition fraction.
    pub min_condition: f32,
    /// Highest acceptable condition fraction.
    pub max_condition: f32,
    /// Partial consumption (§3.11 step 4).
    pub use_condition: bool,
    /// Icon of a tag requirement's input slot.
    pub default_item: Option<String>,
    /// Tooltip description override (text id).
    pub description: Option<String>,
    /// Tooltip header override (text id).
    pub header: Option<String>,
}

impl RequiredItem {
    /// The numeric id (§1.3): identifier hash, or the hash of `tag:<tag>`.
    pub fn numeric_id(&self) -> u32 {
        match (&self.identifier, &self.tag) {
            (Some(i), _) => identifier_hash(i),
            (None, Some(t)) => identifier_hash(&format!("tag:{t}")),
            (None, None) => 0,
        }
    }

    /// The condition test (§1.3) for a condition percentage `p`.
    pub fn condition_ok(&self, p: f32) -> bool {
        let f = p / 100.0;
        if nearly_equal(f, self.min_condition) || nearly_equal(f, self.max_condition) {
            return true;
        }
        self.min_condition <= f && f <= self.max_condition
    }

    /// Does an item with this identifier and tags match?
    pub fn matches(&self, identifier: &str, tags: &[String]) -> bool {
        match (&self.identifier, &self.tag) {
            (Some(i), _) => i.eq_ignore_ascii_case(identifier),
            (None, Some(t)) => tags.iter().any(|x| x.eq_ignore_ascii_case(t)),
            (None, None) => false,
        }
    }
}

/// One `<RequiredSkill>` (§1.4).
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredSkill {
    /// Skill identifier as written.
    pub identifier: String,
    /// Required level (an integer).
    pub level: i32,
}

/// One `<Fabricate>` recipe (§1.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    /// Target prefab identifier.
    pub target: String,
    /// `suitablefabricators` (empty = every fabricator).
    pub suitable_fabricators: Vec<String>,
    /// `requiredtime`.
    pub required_time: f32,
    /// `requiredmoney`.
    pub required_money: i32,
    /// `outcondition`.
    pub out_condition: f32,
    /// `amount`.
    pub amount: i32,
    /// `requiresrecipe`.
    pub requires_recipe: bool,
    /// `hideifnorecipe`.
    pub hide_if_no_recipe: bool,
    /// `fabricationlimitmin`.
    pub limit_min: i32,
    /// `fabricationlimitmax` (≥ 0 enables a limit).
    pub limit_max: i32,
    /// `quality`.
    pub quality: Option<i32>,
    /// `hidefornontraitors`.
    pub hide_for_non_traitors: bool,
    /// `movetoslot` as written (`None` for `None`).
    pub move_to_slot: Option<String>,
    /// `displayname`.
    pub display_name: Option<String>,
    /// Required items in final order (identifiers, then tags).
    pub items: Vec<RequiredItem>,
    /// Required skills in order.
    pub skills: Vec<RequiredSkill>,
    /// The recipe hash (§1.5).
    pub hash: u32,
}

impl Recipe {
    /// The hash input string of §1.5.
    pub fn hash_string(&self) -> String {
        let items: Vec<String> = self
            .items
            .iter()
            .map(|r| format!("{}:{}", r.numeric_id(), r.amount))
            .collect();
        let skills: Vec<String> = self
            .skills
            .iter()
            .map(|s| format!("{}:{}", s.identifier, s.level))
            .collect();
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.amount,
            identifier_hash(&self.target),
            self.required_time,
            if self.requires_recipe {
                "True"
            } else {
                "False"
            },
            items.join(":"),
            skills.join(":")
        )
    }

    /// Does a fabricator with this identifier and tags offer the recipe
    /// (§3.2 step 1)?
    pub fn suitable_for(&self, identifier: &str, tags: &[String]) -> bool {
        self.suitable_fabricators.is_empty()
            || self.suitable_fabricators.iter().any(|s| {
                s.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| t.eq_ignore_ascii_case(s))
            })
    }
}

/// "Nearly equal" (`inventory.md` §3.3).
fn nearly_equal(a: f32, b: f32) -> bool {
    const EPS: f32 = 1e-4;
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < EPS;
    }
    let sum = a.abs() + b.abs();
    sum < EPS || diff / sum < EPS
}

fn attr<'a>(el: &'a Element, name: &str) -> Option<&'a str> {
    el.attr(name).map(str::trim)
}

fn f32_attr(el: &Element, name: &str, default: f32) -> f32 {
    attr(el, name)
        .and_then(|v| parse_f32(v).ok())
        .unwrap_or(default)
}

fn i32_attr(el: &Element, name: &str, default: i32) -> i32 {
    attr(el, name)
        .and_then(|v| parse_i32(v).ok())
        .unwrap_or(default)
}

fn bool_attr(el: &Element, name: &str, default: bool) -> bool {
    attr(el, name)
        .and_then(|v| parse_bool(v).ok())
        .unwrap_or(default)
}

fn opt(el: &Element, name: &str) -> Option<String> {
    attr(el, name).filter(|v| !v.is_empty()).map(str::to_owned)
}

fn list(el: &Element, name: &str) -> Vec<String> {
    identifier_list(attr(el, name).unwrap_or(""))
        .map(str::to_owned)
        .collect()
}

/// Parses the recipes of an item element (§1.1–§1.5). Errors (packages
/// refuse to load in the original) go to `errors`, warnings to `warnings`.
/// Recipes with a duplicate hash are dropped with a warning.
pub fn parse_recipes(
    item: &Element,
    target: &str,
    errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Vec<Recipe> {
    let mut out: Vec<Recipe> = Vec::new();
    for el in item
        .children
        .iter()
        .filter(|c| c.is("fabricate") || c.is("fabricable") || c.is("fabricableitem"))
    {
        let limit = i32_attr(el, "fabricationlimit", -1);
        let out_condition = f32_attr(el, "outcondition", 1.0);
        if out_condition > 1.0 {
            warnings.push(format!(
                "item \"{target}\": recipe outcondition {out_condition} is above 1"
            ));
        }
        let mut ids: Vec<RequiredItem> = Vec::new();
        let mut tags: Vec<RequiredItem> = Vec::new();
        let mut skills = Vec::new();
        for c in &el.children {
            if c.is("requiredskill") {
                if c.attr("name").is_some() {
                    errors.push(format!(
                        "item \"{target}\": required skills must use identifiers, not names"
                    ));
                    continue;
                }
                skills.push(RequiredSkill {
                    identifier: attr(c, "identifier").unwrap_or("").to_owned(),
                    level: i32_attr(c, "level", 0),
                });
                continue;
            }
            if !(c.is("requireditem") || c.is("item")) {
                continue;
            }
            if c.attr("name").is_some() {
                errors.push(format!(
                    "item \"{target}\": required items must use identifiers, not names"
                ));
                continue;
            }
            let identifier = opt(c, "identifier");
            let tag = opt(c, "tag");
            if identifier.is_none() && tag.is_none() {
                errors.push(format!(
                    "item \"{target}\": a required item has no identifier or tag"
                ));
                continue;
            }
            let amount = attr(c, "count")
                .or_else(|| attr(c, "amount"))
                .and_then(|v| parse_i32(v).ok())
                .unwrap_or(1)
                .max(0) as u32;
            let r = RequiredItem {
                identifier: identifier.clone(),
                tag: if identifier.is_some() { None } else { tag },
                amount,
                min_condition: f32_attr(c, "mincondition", 1.0),
                max_condition: f32_attr(c, "maxcondition", 1.0),
                use_condition: bool_attr(c, "usecondition", true),
                default_item: opt(c, "defaultitem"),
                description: opt(c, "description"),
                header: opt(c, "header"),
            };
            // Matches original behaviour: a repeated requirement replaces
            // the earlier one, appended with the summed amount (§1.3).
            let group = if r.identifier.is_some() {
                &mut ids
            } else {
                &mut tags
            };
            let same = group.iter().position(|e| {
                e.identifier.as_deref().map(str::to_lowercase)
                    == r.identifier.as_deref().map(str::to_lowercase)
                    && e.tag.as_deref().map(str::to_lowercase)
                        == r.tag.as_deref().map(str::to_lowercase)
                    && nearly_equal(e.min_condition, r.min_condition)
                    && nearly_equal(e.max_condition, r.max_condition)
            });
            match same {
                Some(i) => {
                    let old = group.remove(i);
                    group.push(RequiredItem {
                        amount: old.amount + r.amount,
                        ..r
                    });
                }
                None => group.push(r),
            }
        }
        ids.extend(tags);
        let min = i32_attr(el, "fabricationlimitmin", limit);
        let max = i32_attr(el, "fabricationlimitmax", limit);
        let mut recipe = Recipe {
            target: target.to_owned(),
            suitable_fabricators: list(el, "suitablefabricators"),
            required_time: f32_attr(el, "requiredtime", 1.0),
            required_money: i32_attr(el, "requiredmoney", 0),
            out_condition,
            amount: i32_attr(el, "amount", 1),
            requires_recipe: bool_attr(el, "requiresrecipe", false),
            hide_if_no_recipe: bool_attr(el, "hideifnorecipe", false),
            limit_min: min,
            limit_max: max,
            quality: attr(el, "quality").and_then(|v| parse_i32(v).ok()),
            hide_for_non_traitors: bool_attr(el, "hidefornontraitors", false),
            move_to_slot: opt(el, "movetoslot").filter(|s| !s.eq_ignore_ascii_case("none")),
            display_name: opt(el, "displayname"),
            items: ids,
            skills,
            hash: 0,
        };
        let h = string_hash(&recipe.hash_string());
        recipe.hash = if h == 0 { 1 } else { h };
        if out.iter().any(|r| r.hash == recipe.hash) {
            warnings.push(format!(
                "item \"{target}\" has identical, duplicate recipes (hash {})",
                recipe.hash
            ));
            continue;
        }
        out.push(recipe);
    }
    out
}

/// One output of `<Deconstruct>` (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct DeconstructOutput {
    /// Output prefab identifier.
    pub identifier: String,
    /// Items per output.
    pub amount: i32,
    /// Skipped when the input's condition fraction is below this.
    pub min_condition: f32,
    /// Skipped when the input's condition fraction is above this.
    pub max_condition: f32,
    /// Output condition fraction range.
    pub out_condition: [f32; 2],
    /// `copycondition`.
    pub copy_condition: bool,
    /// Weight for `chooserandom`.
    pub commonness: f32,
    /// Deconstructors (identifier or tag) that produce it; empty = any.
    pub required_deconstructor: Vec<String>,
    /// Another input item (identifier or tag) that must be present.
    pub required_other_item: Vec<String>,
    /// `activatebuttontext`.
    pub activate_button_text: Option<String>,
    /// `infotext`.
    pub info_text: Option<String>,
    /// `infotextonotheritemmissing`.
    pub info_text_on_other_item_missing: Option<String>,
}

impl DeconstructOutput {
    /// Is the output valid for a deconstructor item (§2.3)?
    pub fn valid_for(&self, identifier: &str, tags: &[String]) -> bool {
        self.required_deconstructor.is_empty()
            || self.required_deconstructor.iter().any(|d| {
                d.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| t.eq_ignore_ascii_case(d))
            })
    }

    /// The input condition window (inclusive at both ends, §2.2).
    pub fn condition_ok(&self, fraction: f32) -> bool {
        !(fraction < self.min_condition || fraction > self.max_condition)
    }
}

/// `<Deconstruct>` of a prefab (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Deconstruct {
    /// Base time (s).
    pub time: f32,
    /// Time in outpost submarines.
    pub time_in_outposts: f32,
    /// Pick `amount` distinct outputs at random.
    pub choose_random: bool,
    /// Number of random picks (clamped to the outputs).
    pub amount: i32,
    /// Outputs in XML order.
    pub outputs: Vec<DeconstructOutput>,
}

impl Deconstruct {
    /// The random pick count (clamped to the number of outputs).
    pub fn random_amount(&self) -> usize {
        usize::try_from(self.amount.max(0))
            .unwrap_or(0)
            .min(self.outputs.len())
    }
}

/// Parses `<Deconstruct>` elements (§2.1–§2.2); the last one's attributes
/// win and outputs accumulate. `None` when the item has none.
pub fn parse_deconstruct(
    item: &Element,
    target: &str,
    errors: &mut Vec<String>,
) -> Option<Deconstruct> {
    let mut result: Option<Deconstruct> = None;
    for el in item.children.iter().filter(|c| c.is("deconstruct")) {
        let time = f32_attr(el, "time", 1.0);
        let parent_required = el
            .attr("requireddeconstructor")
            .map(|_| list(el, "requireddeconstructor"));
        let mut outputs = result.take().map(|d| d.outputs).unwrap_or_default();
        for c in &el.children {
            if c.attr("name").is_some() {
                errors.push(format!(
                    "item \"{target}\": deconstruction outputs must use identifiers, not names"
                ));
                continue;
            }
            let identifier = attr(c, "identifier").unwrap_or("");
            if identifier.is_empty() {
                errors.push(format!(
                    "item \"{target}\": a deconstruction output has no identifier"
                ));
                continue;
            }
            let out_condition = f32_attr(c, "outcondition", 1.0);
            let required = match c.attr("requireddeconstructor") {
                Some(_) => list(c, "requireddeconstructor"),
                None => parent_required
                    .clone()
                    .unwrap_or_else(|| vec!["deconstructor".to_owned()]),
            };
            outputs.push(DeconstructOutput {
                identifier: identifier.to_owned(),
                amount: i32_attr(c, "amount", 1),
                min_condition: f32_attr(c, "mincondition", -0.1),
                max_condition: f32_attr(c, "maxcondition", 1.0),
                out_condition: [
                    f32_attr(c, "outconditionmin", out_condition),
                    f32_attr(c, "outconditionmax", out_condition),
                ],
                copy_condition: bool_attr(c, "copycondition", false),
                commonness: f32_attr(c, "commonness", 1.0),
                required_deconstructor: required,
                required_other_item: list(c, "requiredotheritem"),
                activate_button_text: opt(c, "activatebuttontext"),
                info_text: opt(c, "infotext"),
                info_text_on_other_item_missing: opt(c, "infotextonotheritemmissing"),
            });
        }
        result = Some(Deconstruct {
            time,
            time_in_outposts: f32_attr(el, "timeinoutposts", time),
            choose_random: bool_attr(el, "chooserandom", false),
            amount: i32_attr(el, "amount", 1),
            outputs,
        });
    }
    result
}

/// `MapEntityCategory` flags in enum order (`fabricators.md` §8.2).
pub const CATEGORIES: [&str; 15] = [
    "Structure",
    "Decorative",
    "Machine",
    "Medical",
    "Weapon",
    "Diving",
    "Equipment",
    "Fuel",
    "Electrical",
    "Material",
    "Alien",
    "Wrecked",
    "ItemAssembly",
    "Legacy",
    "Misc",
];

/// The category flags of an item element (bit i = [`CATEGORIES`]\[i\]).
/// The list is read as a whole: without the attribute, or when any of its
/// names is unknown (vanilla "Weapons,Machine"), the item is `Misc`;
/// `Thalamus` is `Wrecked` (`map-entity-prefabs.md` §1.6).
pub fn parse_categories(item: &Element) -> u32 {
    const MISC: u32 = 1 << 14;
    let Some(value) = item.attr("category") else {
        return MISC;
    };
    if value.trim().eq_ignore_ascii_case("thalamus") {
        return 1 << 11;
    }
    let known = |part: &str| {
        let mut names = CATEGORIES.iter();
        names.position(|c| c.eq_ignore_ascii_case(part.trim()))
    };
    value
        .split(',')
        .try_fold(0, |flags, part| Some(flags | (1 << known(part)?)))
        .unwrap_or(MISC)
}

/// The default price of an item element (`<Price baseprice=…>`).
pub fn parse_default_price(item: &Element) -> Option<i32> {
    item.children
        .iter()
        .find(|c| c.is("price"))
        .and_then(|p| attr(p, "baseprice"))
        .and_then(|v| parse_f32(v).ok())
        .map(|v| v as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(xml: &str) -> abyssal_xml::Document {
        abyssal_xml::Document::parse(xml).expect("xml")
    }

    const TANK: &str = r#"<Item identifier="weldingfueltank" category="Equipment,Fuel">
        <Price baseprice="120"/>
        <Deconstruct time="10"><Item identifier="aluminium"/></Deconstruct>
        <Fabricate suitablefabricators="fabricator" requiredtime="10">
          <RequiredSkill identifier="mechanical" level="20"/>
          <RequiredItem identifier="aluminium" amount="2"/>
          <RequiredItem identifier="ethanol"/>
        </Fabricate>
        <Fabricate suitablefabricators="fabricator" requiredtime="5" displayname="recycleitem">
          <RequiredSkill identifier="mechanical" level="15"/>
          <RequiredItem identifier="weldingfueltank" mincondition="0.0" maxcondition="0.1" usecondition="false"/>
          <RequiredItem identifier="ethanol"/>
        </Fabricate>
        <Fabricate suitablefabricators="vendingmachine" requiredtime="1" requiredmoney="190" fabricationlimitmin="0" fabricationlimitmax="4" quality="0"/>
      </Item>"#;

    #[test]
    fn identifier_hashes_match_the_spec() {
        assert_eq!(identifier_hash("weldingfueltank"), 78_600_712);
        assert_eq!(identifier_hash("aluminium"), 1_431_152_953);
        assert_eq!(identifier_hash("ethanol"), 35_207_561);
    }

    #[test]
    fn welding_fuel_tank_recipes_and_hashes() {
        let d = doc(TANK);
        let (mut e, mut w) = (Vec::new(), Vec::new());
        let r = parse_recipes(&d.root, "weldingfueltank", &mut e, &mut w);
        assert!(e.is_empty() && w.is_empty());
        assert_eq!(r.len(), 3);
        assert_eq!(
            r[0].hash_string(),
            "1|78600712|10|False|1431152953:2:35207561:1|mechanical:20"
        );
        assert_eq!(r[0].hash, 4_003_955_798);
        assert_eq!(
            r[1].hash_string(),
            "1|78600712|5|False|78600712:1:35207561:1|mechanical:15"
        );
        assert_eq!(r[1].hash, 1_740_014_172);
        assert_eq!(r[2].hash_string(), "1|78600712|1|False||");
        assert_eq!(r[2].hash, 2_062_382_660);
        assert_eq!(
            (r[2].limit_min, r[2].limit_max, r[2].quality),
            (0, 4, Some(0))
        );
        assert_eq!(r[1].display_name.as_deref(), Some("recycleitem"));
        assert!(!r[1].items[0].use_condition);
        assert!(r[1].items[0].condition_ok(0.0));
        assert!(r[1].items[0].condition_ok(10.0));
        assert!(!r[1].items[0].condition_ok(50.0));
        assert!(r[0].items[0].condition_ok(100.0));
        assert!(!r[0].items[0].condition_ok(99.0));
        assert_eq!(parse_categories(&d.root), (1 << 6) | (1 << 7));
        let of = |c: &str| parse_categories(&doc(&format!(r#"<Item category="{c}"/>"#)).root);
        assert_eq!(of("machine, Weapon"), (1 << 2) | (1 << 4));
        // One unknown name spoils the list.
        assert_eq!(of("Weapons,Machine"), 1 << 14);
        assert_eq!(of("Thalamus"), 1 << 11);
        assert_eq!(parse_default_price(&d.root), Some(120));
    }

    #[test]
    fn merging_order_defaults_and_errors() {
        let d = doc(r#"<Item identifier="x">
            <Fabricate fabricationlimit="3">
              <RequiredItem tag="t" amount="1"/>
              <RequiredItem identifier="a" count="2" amount="5"/>
              <RequiredItem identifier="b"/>
              <RequiredItem identifier="A" amount="3"/>
              <RequiredItem name="old"/>
              <RequiredItem/>
              <RequiredSkill identifier="s" level="7"/>
              <Other/>
            </Fabricate>
          </Item>"#);
        let (mut e, mut w) = (Vec::new(), Vec::new());
        let r = parse_recipes(&d.root, "x", &mut e, &mut w);
        assert_eq!(e.len(), 2);
        let r = &r[0];
        // `a` (count wins: 2) merged with `A` (3) and appended after `b`;
        // tags come last.
        let order: Vec<(Option<&str>, Option<&str>, u32)> = r
            .items
            .iter()
            .map(|i| (i.identifier.as_deref(), i.tag.as_deref(), i.amount))
            .collect();
        assert_eq!(
            order,
            vec![
                (Some("b"), None, 1),
                (Some("A"), None, 5),
                (None, Some("t"), 1)
            ]
        );
        assert_eq!((r.limit_min, r.limit_max), (3, 3));
        assert_eq!(r.skills[0].level, 7);
        assert!((r.required_time - 1.0).abs() < f32::EPSILON);
        assert_eq!(r.amount, 1);
    }

    #[test]
    fn duplicate_recipes_are_dropped() {
        let d = doc(r#"<Item identifier="x"><Fabricate/><Fabricate/></Item>"#);
        let (mut e, mut w) = (Vec::new(), Vec::new());
        assert_eq!(parse_recipes(&d.root, "x", &mut e, &mut w).len(), 1);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn deconstruct_outputs() {
        let d = doc(r#"<Item identifier="crowbar">
            <Deconstruct time="10" requireddeconstructor="lab">
              <Item identifier="steel" amount="2" mincondition="0.5"/>
              <RequiredItem identifier="iron" requireddeconstructor=""/>
              <Item name="x"/>
              <Item identifier=""/>
            </Deconstruct>
          </Item>"#);
        let mut e = Vec::new();
        let dc = parse_deconstruct(&d.root, "crowbar", &mut e).expect("deconstruct");
        assert_eq!(e.len(), 2);
        assert_eq!(dc.outputs.len(), 2);
        assert_eq!(dc.outputs[0].required_deconstructor, vec!["lab".to_owned()]);
        assert!(dc.outputs[1].required_deconstructor.is_empty());
        assert!(dc.outputs[1].valid_for("anything", &[]));
        assert!(!dc.outputs[0].valid_for("deconstructor", &["deconstructor".into()]));
        assert!(dc.outputs[0].condition_ok(0.5));
        assert!(!dc.outputs[0].condition_ok(0.49));
        assert!((dc.time_in_outposts - 10.0).abs() < f32::EPSILON);
        let d = doc(r#"<Item><Deconstruct><Item identifier="a"/></Deconstruct></Item>"#);
        let dc = parse_deconstruct(&d.root, "y", &mut e).expect("deconstruct");
        assert_eq!(
            dc.outputs[0].required_deconstructor,
            vec!["deconstructor".to_owned()]
        );
        assert!((dc.outputs[0].min_condition + 0.1).abs() < f32::EPSILON);
    }
}
