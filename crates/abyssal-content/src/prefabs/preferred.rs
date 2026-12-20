// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the automatic item placer reads from an item prefab: its
//! `<PreferredContainer>` elements, whether it is a container itself, its
//! cargo crate and its stealing flag.
//!
//! Rules: docs/specs/initial-supplies.md §5.3 (cargo crate), §6.1
//! (parsing and defaults), §6.3 (matching), §7.2 (direct `ItemContainer`).

use abyssal_xml::Element;
use abyssal_xml::values;

use super::attrs::{bool_or, f32_or};

/// Default cargo crate of an item prefab (§5.3).
pub const DEFAULT_CARGO_CONTAINER: &str = "metalcrate";

/// One `<PreferredContainer>` element after the defaults of §6.1.
#[derive(Debug, Clone, PartialEq)]
pub struct PreferredContainer {
    /// `primary`: container identifiers or tags, lower-cased.
    pub primary: Vec<String>,
    /// `secondary`: the fallback list, lower-cased.
    pub secondary: Vec<String>,
    /// `spawnprobability` after the defaults.
    pub spawn_probability: f32,
    /// `minamount` after the defaults.
    pub min_amount: i32,
    /// `maxamount`: at least `min_amount`.
    pub max_amount: i32,
    /// `amount`: overrides the range when non-zero.
    pub amount: i32,
    /// `campaignonly`.
    pub campaign_only: bool,
    /// `notcampaign`.
    pub not_campaign: bool,
    /// `notpvp`.
    pub not_pvp: bool,
    /// `minleveldifficulty` (−∞ when absent).
    pub min_level_difficulty: f32,
    /// `maxleveldifficulty` (+∞ when absent).
    pub max_level_difficulty: f32,
    /// `mincondition` (percent; start items and transfers only).
    pub min_condition: f32,
    /// `maxcondition` (percent).
    pub max_condition: f32,
    /// `transferonlyonepercontainer` (campaign transfers; not the placer).
    pub transfer_only_one_per_container: bool,
    /// `allowtransfershere` (campaign transfers; not the placer).
    pub allow_transfers_here: bool,
}

impl PreferredContainer {
    /// Reads one element; `None` when it lists no container at all (§6.1:
    /// such elements are dropped).
    pub fn parse(el: &Element) -> Option<Self> {
        let list = |name: &str| -> Vec<String> {
            values::identifier_list(el.attr(name).unwrap_or(""))
                .map(str::to_lowercase)
                .collect()
        };
        let primary = list("primary");
        let secondary = list("secondary");
        if primary.is_empty() && secondary.is_empty() {
            return None;
        }
        let int = |name: &str| {
            el.attr(name)
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(0)
        };
        let has = |name: &str| el.attr(name).is_some();
        let mut min_amount = int("minamount");
        let mut max_amount = int("maxamount").max(min_amount);
        let mut amount = int("amount");
        let probability_given = has("spawnprobability");
        let mut spawn_probability = f32_or(el, "spawnprobability", 0.0);
        if !probability_given && (max_amount > 0 || amount > 0) {
            spawn_probability = 1.0;
        }
        if probability_given && !has("minamount") && !has("maxamount") && !has("amount") {
            min_amount = 1;
            max_amount = 1;
            amount = 1;
        }
        Some(Self {
            primary,
            secondary,
            spawn_probability,
            min_amount,
            max_amount,
            amount,
            campaign_only: bool_or(el, "campaignonly", false),
            not_campaign: bool_or(el, "notcampaign", false),
            not_pvp: bool_or(el, "notpvp", false),
            min_level_difficulty: f32_or(el, "minleveldifficulty", f32::MIN),
            max_level_difficulty: f32_or(el, "maxleveldifficulty", f32::MAX),
            min_condition: f32_or(el, "mincondition", 0.0),
            max_condition: f32_or(el, "maxcondition", 100.0),
            transfer_only_one_per_container: bool_or(el, "transferonlyonepercontainer", false),
            allow_transfers_here: bool_or(el, "allowtransfershere", true),
        })
    }

    /// Whether a list names the container item's identifier or one of its
    /// current tags (§6.3).
    pub fn list_matches(list: &[String], identifier: &str, tags: &[String]) -> bool {
        list.iter().any(|entry| {
            entry.eq_ignore_ascii_case(identifier)
                || tags.iter().any(|t| entry.eq_ignore_ascii_case(t))
        })
    }

    /// `primary` names the container.
    pub fn primary_matches(&self, identifier: &str, tags: &[String]) -> bool {
        Self::list_matches(&self.primary, identifier, tags)
    }

    /// `secondary` names the container.
    pub fn secondary_matches(&self, identifier: &str, tags: &[String]) -> bool {
        Self::list_matches(&self.secondary, identifier, tags)
    }

    /// The condition range contains `percent` (§5.2 step 4.3).
    pub fn condition_in_range(&self, percent: f32) -> bool {
        percent >= self.min_condition && percent <= self.max_condition
    }
}

/// The placer's data of one item prefab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SupplyData {
    /// `<PreferredContainer>` elements in order, dropped ones removed.
    pub preferred: Vec<PreferredContainer>,
    /// The variant-resolved element has a direct `ItemContainer` child
    /// (§7.2).
    pub has_container_child: bool,
    /// `cargocontaineridentifier` (default `metalcrate`; empty = no crate).
    /// A legacy `cargocontainername` is not mapped to anything
    /// (`map-entity-prefabs.md` §6): it is a content error in
    /// [`Self::errors`] and otherwise ignored.
    pub cargo_container: String,
    /// `allowstealingcontaineditems` of the prefab (copied onto items
    /// spawned into it, §7.5 step 4.4).
    pub allow_stealing_contained_items: bool,
    /// Elements without any list on a non-variant prefab (content errors,
    /// §6.1).
    pub errors: Vec<String>,
}

impl SupplyData {
    /// Reads the variant-resolved item element. `variant` tells whether the
    /// prefab is a variant (an element without lists is then the way to
    /// clear inherited ones, not an error).
    pub fn parse(el: &Element, identifier: &str, variant: bool) -> Self {
        let mut out = Self {
            has_container_child: el.children.iter().any(|c| c.is("itemcontainer")),
            cargo_container: el
                .attr("cargocontaineridentifier")
                .map_or(DEFAULT_CARGO_CONTAINER.to_owned(), |v| v.trim().to_owned()),
            allow_stealing_contained_items: bool_or(el, "allowstealingcontaineditems", false),
            ..Self::default()
        };
        if el.attr("cargocontainername").is_some() {
            out.errors.push(format!(
                "item \"{identifier}\": cargo container should be configured using the item's identifier (cargocontaineridentifier), not cargocontainername"
            ));
        }
        for child in el.children.iter().filter(|c| c.is("preferredcontainer")) {
            match PreferredContainer::parse(child) {
                Some(p) => out.preferred.push(p),
                None if !variant => out.errors.push(format!(
                    "item \"{identifier}\": a <PreferredContainer> (line {}) lists no primary or secondary container",
                    child.line
                )),
                None => {}
            }
        }
        out
    }

    /// Some element's `primary` names `identifier` or one of `tags`
    /// (container-first classification, §7.2).
    pub fn primary_names(&self, identifier: &str, tags: &[String]) -> bool {
        self.preferred
            .iter()
            .any(|p| p.primary_matches(identifier, tags))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn pc(xml: &str) -> Option<PreferredContainer> {
        PreferredContainer::parse(&Document::parse(xml).unwrap().root)
    }

    #[test]
    fn probability_defaults_to_one_with_an_amount() {
        let p = pc(r#"<PreferredContainer primary="a" amount="2"/>"#).unwrap();
        assert_eq!((p.spawn_probability, p.amount), (1.0, 2));
        let p = pc(r#"<PreferredContainer primary="a" minamount="1" maxamount="3"/>"#).unwrap();
        assert_eq!(
            (p.spawn_probability, p.min_amount, p.max_amount),
            (1.0, 1, 3)
        );
        let p = pc(r#"<PreferredContainer primary="a"/>"#).unwrap();
        assert_eq!((p.spawn_probability, p.amount, p.max_amount), (0.0, 0, 0));
    }

    #[test]
    fn amount_one_with_only_a_probability() {
        let p = pc(r#"<PreferredContainer primary="a" spawnprobability="0.25"/>"#).unwrap();
        assert_eq!(
            (p.spawn_probability, p.min_amount, p.max_amount, p.amount),
            (0.25, 1, 1, 1)
        );
        let p = pc(r#"<PreferredContainer primary="a" spawnprobability="0.5" maxamount="4"/>"#)
            .unwrap();
        assert_eq!((p.min_amount, p.max_amount, p.amount), (0, 4, 0));
    }

    #[test]
    fn max_raised_to_min_and_bounds() {
        let p = pc(r#"<PreferredContainer Primary="A,b" minamount="5" maxamount="2"/>"#).unwrap();
        assert_eq!((p.min_amount, p.max_amount), (5, 5));
        assert_eq!(p.primary, ["a", "b"]);
        assert_eq!(p.min_level_difficulty, f32::MIN);
        assert_eq!(p.max_level_difficulty, f32::MAX);
        assert_eq!((p.min_condition, p.max_condition), (0.0, 100.0));
        assert!(p.allow_transfers_here);
    }

    #[test]
    fn mindifficulty_is_not_recognized() {
        let p = pc(r#"<PreferredContainer primary="a" amount="1" mindifficulty="40"/>"#).unwrap();
        assert_eq!(p.min_level_difficulty, f32::MIN);
    }

    #[test]
    fn element_without_lists_is_dropped() {
        assert!(pc(r#"<PreferredContainer amount="1"/>"#).is_none());
        let doc = Document::parse(
            r#"<Item identifier="x"><PreferredContainer amount="1"/><PreferredContainer secondary="s"/><ItemContainer/></Item>"#,
        )
        .unwrap();
        let d = SupplyData::parse(&doc.root, "x", false);
        assert_eq!(d.preferred.len(), 1);
        assert_eq!(d.errors.len(), 1);
        assert!(d.has_container_child);
        assert_eq!(d.cargo_container, DEFAULT_CARGO_CONTAINER);
        let v = SupplyData::parse(&doc.root, "x", true);
        assert!(v.errors.is_empty());
    }

    #[test]
    fn legacy_cargo_container_name_is_an_error_and_ignored() {
        // `map-entity-prefabs.md` §6: no identifier, tag or name mapping.
        let doc =
            Document::parse(r#"<Item identifier="x" cargocontainername="Steel Crate"/>"#).unwrap();
        let d = SupplyData::parse(&doc.root, "x", false);
        assert_eq!(d.cargo_container, DEFAULT_CARGO_CONTAINER);
        assert_eq!(d.errors.len(), 1);
        assert!(d.errors[0].contains("cargocontainername"));
        let doc = Document::parse(
            r#"<Item identifier="x" cargocontaineridentifier="box" cargocontainername="Box"/>"#,
        )
        .unwrap();
        let d = SupplyData::parse(&doc.root, "x", true);
        assert_eq!(d.cargo_container, "box");
        assert_eq!(d.errors.len(), 1, "also an error on variants");
    }

    #[test]
    fn matching_uses_identifier_and_tags() {
        let p = pc(r#"<PreferredContainer primary="supplycab" secondary="crate"/>"#).unwrap();
        assert!(p.primary_matches("x", &["SupplyCab".into()]));
        assert!(p.primary_matches("supplycab", &[]));
        assert!(!p.primary_matches("crate", &[]));
        assert!(p.secondary_matches("Crate", &[]));
    }
}
