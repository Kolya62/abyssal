// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store price data of item prefabs: the default price info, the price
//! infos per store pool, the legacy per-location-type form and the derived
//! "can be sold" / "can be bought" properties.
//!
//! Rules: `docs/specs/store.md` §2.1.

use abyssal_xml::Element;
use abyssal_xml::values::{parse_bool, parse_f32, parse_i32};

/// The price data of one item for one store pool, or the item's default
/// (`store.md` §2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct PriceInfo {
    /// The pool this entry belongs to (empty for the default price info and
    /// a location type identifier for legacy entries).
    pub pool: String,
    /// Base price.
    pub price: i32,
    /// The store sells the item (buyable).
    pub sold: bool,
    /// Minimum stock.
    pub min: i32,
    /// Maximum stock.
    pub max: i32,
    /// Minimum level difficulty of the location.
    pub min_level_difficulty: i32,
    /// May be a daily special or a requested good.
    pub can_be_special: bool,
    /// Extra factor on buy prices.
    pub buying_multiplier: f32,
    /// The store's "owned" counter separates nearly empty items.
    pub display_non_empty: bool,
    /// Buyable only with a talent unlock.
    pub requires_unlock: bool,
    /// Required location faction (primary or secondary).
    pub required_faction: Option<String>,
    /// Lifetime limit (−1 = unlimited).
    pub lifetime_available: i32,
    /// Reputation requirements: faction → minimum value, in document order.
    pub reputation: Vec<(String, f32)>,
}

impl PriceInfo {
    /// True when the store's stock of this item is limited over the
    /// campaign (§3.7.7).
    pub fn lifetime_limited(&self) -> bool {
        self.lifetime_available >= 0
    }
}

/// All price data of an item prefab (§2.1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemPrices {
    /// The default price info; `None` = the item has no price at all.
    pub default: Option<PriceInfo>,
    /// Pool entries in definition order (a redefined pool keeps its place
    /// and takes the later values).
    pub pools: Vec<PriceInfo>,
    /// `allowsellingwhenbroken` of the item (§6.1 rule 3).
    pub allow_selling_when_broken: bool,
    /// `allowasextracargo` of the item: whether a server may add it to a
    /// round's cargo; without it whatever can be bought.
    pub allow_as_extra_cargo: Option<bool>,
    /// Content errors (the original refuses the package).
    pub errors: Vec<String>,
    /// Warnings.
    pub warnings: Vec<String>,
}

impl ItemPrices {
    /// "Can be sold" (§2.1): the item has a default price info.
    pub fn can_be_sold(&self) -> bool {
        self.default.is_some()
    }

    /// "Can be bought anywhere" (§2.1): the default is buyable or some pool
    /// sells it.
    pub fn can_be_bought_anywhere(&self) -> bool {
        self.default.as_ref().is_some_and(|d| d.sold) || self.pools.iter().any(|p| p.sold)
    }

    /// The entry of `pool` (identifier comparison ignoring ASCII case).
    pub fn pool(&self, pool: &str) -> Option<&PriceInfo> {
        self.pools
            .iter()
            .find(|p| p.pool.eq_ignore_ascii_case(pool))
    }

    /// The price info of a store key (§3.2): an empty key → the default;
    /// otherwise the first pool, left to right, with an entry (even one
    /// that is not sold); no pool → the default.
    pub fn for_store(&self, store_key: &str) -> Option<&PriceInfo> {
        if store_key.is_empty() {
            return self.default.as_ref();
        }
        store_key
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .find_map(|p| self.pool(p))
            .or(self.default.as_ref())
    }
}

fn attr<'a>(el: &'a Element, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|n| el.attr(n))
}

fn int(el: &Element, names: &[&str], default: i32) -> i32 {
    attr(el, names)
        .map(|v| parse_i32(v).unwrap_or(default))
        .unwrap_or(default)
}

fn float(el: &Element, names: &[&str], default: f32) -> f32 {
    attr(el, names)
        .map(|v| parse_f32(v).unwrap_or(default))
        .unwrap_or(default)
}

/// Booleans: an unreadable value reads as `false`, not the default
/// (`xml-reading.md`).
fn boolean(el: &Element, names: &[&str], default: bool) -> bool {
    attr(el, names).map_or(default, |v| parse_bool(v).unwrap_or(false))
}

fn text(el: &Element, names: &[&str]) -> Option<String> {
    attr(el, names)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Stock bounds of a sold entry: min capped at 100; max capped at 100 but
/// never below the **unclamped** min (§2.1, reproduced).
fn bounds(sold: bool, min: i32, max: i32) -> (i32, i32) {
    if !sold {
        return (0, 0);
    }
    (min.min(100), max.min(100).max(min))
}

/// The outer `<Price>` element's defaults.
struct Outer {
    base: i32,
    min: i32,
    max: i32,
    difficulty: i32,
    can_be_special: bool,
    buying: f32,
    display_non_empty: bool,
    sold: bool,
    requires_unlock: bool,
    required_faction: Option<String>,
    lifetime: i32,
    sold_elsewhere: bool,
}

impl Outer {
    fn read(el: &Element) -> Self {
        Self {
            base: int(el, &["baseprice"], 0),
            min: int(el, &["minamount", "minavailable"], 1),
            max: int(el, &["maxamount", "maxavailable"], 5),
            difficulty: int(el, &["minleveldifficulty"], 0),
            can_be_special: boolean(el, &["canbespecial"], true),
            buying: float(el, &["buyingpricemultiplier", "buyingpricemodifier"], 1.0),
            display_non_empty: boolean(el, &["displaynonempty"], false),
            sold: boolean(el, &["sold", "soldbydefault"], true),
            requires_unlock: boolean(el, &["requiresunlock"], false),
            required_faction: text(el, &["requiredfaction"]),
            lifetime: int(el, &["lifetimeavailable"], -1),
            sold_elsewhere: boolean(el, &["soldelsewhere", "soldeverywhere"], false),
        }
    }
}

/// Reputation requirements of `el`'s `<Reputation>` children; a second
/// entry for one faction is a content error (the first is kept).
fn reputation(el: &Element, item: &str, errors: &mut Vec<String>) -> Vec<(String, f32)> {
    let mut out: Vec<(String, f32)> = Vec::new();
    for r in el.children.iter().filter(|c| c.is("reputation")) {
        let Some(faction) = text(r, &["faction"]) else {
            continue;
        };
        let min = float(r, &["min"], 0.0);
        if min <= 0.0 {
            continue;
        }
        if out.iter().any(|(f, _)| f.eq_ignore_ascii_case(&faction)) {
            errors.push(format!(
                "item \"{item}\": duplicate reputation requirement for faction \"{faction}\""
            ));
            continue;
        }
        out.push((faction, min));
    }
    out
}

impl ItemPrices {
    /// Reads the price data of an item element (after variant merging).
    pub fn parse(item: &Element, identifier: &str) -> Self {
        let mut out = Self {
            allow_selling_when_broken: boolean(item, &["allowsellingwhenbroken"], false),
            allow_as_extra_cargo: { item.attr("allowasextracargo") }
                .and_then(|v| parse_bool(v).ok()),
            ..Self::default()
        };
        let mut legacy: Vec<PriceInfo> = Vec::new();
        for p in item.children.iter().filter(|c| c.is("price")) {
            if p.attr("baseprice").is_some() {
                out.read_current(p, identifier);
            } else if p.attr("buyprice").is_some()
                && let Some(location_type) = text(p, &["locationtype"])
            {
                let min = int(p, &["minamount", "minavailable"], 1).min(100);
                let max = int(p, &["maxamount", "maxavailable"], 5).clamp(min, 100);
                let entry = PriceInfo {
                    pool: location_type,
                    price: int(p, &["buyprice"], 0),
                    sold: true,
                    min,
                    max,
                    min_level_difficulty: int(p, &["minleveldifficulty"], 0),
                    can_be_special: false,
                    buying_multiplier: float(
                        p,
                        &["buyingpricemultiplier", "buyingpricemodifier"],
                        1.0,
                    ),
                    display_non_empty: false,
                    requires_unlock: boolean(p, &["requiresunlock"], false),
                    required_faction: text(p, &["requiredfaction"]),
                    lifetime_available: -1,
                    reputation: Vec::new(),
                };
                match legacy
                    .iter_mut()
                    .find(|e| e.pool.eq_ignore_ascii_case(&entry.pool))
                {
                    Some(e) => {
                        out.warnings.push(format!(
                            "item \"{identifier}\": price for location type \"{}\" defined twice",
                            entry.pool
                        ));
                        *e = entry;
                    }
                    None => legacy.push(entry),
                }
            }
        }
        for e in legacy {
            match out
                .pools
                .iter_mut()
                .find(|p| p.pool.eq_ignore_ascii_case(&e.pool))
            {
                Some(p) => *p = e,
                None => out.pools.push(e),
            }
        }
        // Entries without a default: the smallest price, not buyable.
        if out.default.is_none() && !out.pools.is_empty() {
            let price = out.pools.iter().map(|p| p.price).min().unwrap_or(0);
            out.default = Some(PriceInfo {
                pool: String::new(),
                price,
                sold: false,
                min: 0,
                max: 0,
                min_level_difficulty: 0,
                can_be_special: true,
                buying_multiplier: 1.0,
                display_non_empty: false,
                requires_unlock: false,
                required_faction: None,
                lifetime_available: -1,
                reputation: Vec::new(),
            });
        }
        out
    }

    /// One current-form `<Price>` element: its children add pool entries,
    /// and it supplies the default price info (the last one wins).
    fn read_current(&mut self, p: &Element, identifier: &str) {
        let o = Outer::read(p);
        for c in p.children.iter().filter(|c| c.is("price")) {
            let pool = text(c, &["storeidentifier"])
                .or_else(|| text(c, &["locationtype"]).map(|t| format!("merchant{t}")));
            let Some(pool) = pool else { continue };
            let multiplier = float(c, &["multiplier"], 1.0);
            // Matches original behaviour: float32 product truncated.
            let price = (multiplier * o.base as f32) as i32;
            let sold = boolean(c, &["sold"], o.sold);
            let (min, max) = bounds(
                sold,
                int(c, &["minamount", "minavailable"], o.min),
                int(c, &["maxamount", "maxavailable"], o.max),
            );
            let entry = PriceInfo {
                pool,
                price,
                sold,
                min,
                max,
                min_level_difficulty: int(c, &["minleveldifficulty"], o.difficulty),
                can_be_special: o.can_be_special,
                buying_multiplier: float(
                    c,
                    &["buyingpricemultiplier", "buyingpricemodifier"],
                    o.buying,
                ),
                display_non_empty: o.display_non_empty,
                requires_unlock: o.requires_unlock,
                required_faction: text(c, &["requiredfaction"]).or(o.required_faction.clone()),
                lifetime_available: int(c, &["lifetimeavailable"], o.lifetime),
                reputation: reputation(c, identifier, &mut self.errors),
            };
            match self
                .pools
                .iter_mut()
                .find(|e| e.pool.eq_ignore_ascii_case(&entry.pool))
            {
                Some(e) => {
                    self.warnings.push(format!(
                        "item \"{identifier}\": store \"{}\" has two prices; the later one is used",
                        entry.pool
                    ));
                    *e = entry;
                }
                None => self.pools.push(entry),
            }
        }
        let sold = o.sold_elsewhere && o.sold;
        let (min, max) = bounds(sold, o.min, o.max);
        self.default = Some(PriceInfo {
            pool: String::new(),
            price: o.base,
            sold,
            min,
            max,
            min_level_difficulty: o.difficulty,
            can_be_special: o.can_be_special,
            buying_multiplier: o.buying,
            display_non_empty: o.display_non_empty,
            requires_unlock: o.requires_unlock,
            required_faction: o.required_faction,
            lifetime_available: o.lifetime,
            reputation: reputation(p, identifier, &mut self.errors),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn prices(xml: &str) -> ItemPrices {
        let doc = Document::parse(xml).unwrap();
        ItemPrices::parse(&doc.root, "x")
    }

    #[test]
    fn current_form_children_and_defaults() {
        let p = prices(
            r#"<Item allowsellingwhenbroken="true">
              <Price baseprice="170" minavailable="10" canbespecial="false" mindifficulty="50">
                <Price storeidentifier="merchantcity" multiplier="1.25" canbespecial="true"/>
                <Price storeidentifier="merchantmine" sold="false" minavailable="3"/>
                <Price locationtype="research" maxavailable="200"/>
                <Price storeidentifier="merchantmilitary" minleveldifficulty="15">
                  <Reputation faction="coalition" min="40"/>
                  <Reputation faction="separatists" min="0"/>
                </Price>
                <Price multiplier="2"/>
              </Price>
            </Item>"#,
        );
        assert!(p.allow_selling_when_broken);
        assert!(p.errors.is_empty());
        let city = p.pool("MerchantCity").unwrap();
        // 1.25 × 170 = 212.5 → 212; child canbespecial ignored.
        assert_eq!(city.price, 212);
        assert!(!city.can_be_special);
        // minavailable only: 10…10, not 10…5.
        assert_eq!((city.min, city.max), (10, 10));
        let mine = p.pool("merchantmine").unwrap();
        assert!(!mine.sold);
        assert_eq!((mine.min, mine.max), (0, 0));
        let research = p.pool("merchantresearch").unwrap();
        assert_eq!((research.min, research.max), (10, 100));
        let mil = p.pool("merchantmilitary").unwrap();
        assert_eq!(mil.min_level_difficulty, 15);
        // `mindifficulty` is not read; min="0" is dropped.
        assert_eq!(mil.reputation, vec![("coalition".to_owned(), 40.0)]);
        // A child without a pool is dropped.
        assert_eq!(p.pools.len(), 4);
        let d = p.default.as_ref().unwrap();
        assert_eq!(d.price, 170);
        assert!(!d.sold);
        assert_eq!((d.min, d.max), (0, 0));
        assert_eq!(d.min_level_difficulty, 0);
        assert!(p.can_be_sold());
        assert!(p.can_be_bought_anywhere());
    }

    #[test]
    fn last_outer_price_supplies_the_default_and_duplicate_pools_warn() {
        let p = prices(
            r#"<Item>
              <Price baseprice="10"><Price storeidentifier="a" multiplier="2"/></Price>
              <Price baseprice="30" soldelsewhere="true" maxavailable="7">
                <Price storeidentifier="A"/>
              </Price>
            </Item>"#,
        );
        assert_eq!(p.pools.len(), 1);
        assert_eq!(p.pool("a").unwrap().price, 30);
        assert_eq!(p.warnings.len(), 1);
        let d = p.default.unwrap();
        assert_eq!((d.price, d.sold, d.min, d.max), (30, true, 1, 7));
    }

    #[test]
    fn duplicate_reputation_is_an_error() {
        let p = prices(
            r#"<Item><Price baseprice="1"><Price storeidentifier="s">
              <Reputation faction="f" min="1"/><Reputation faction="F" min="2"/>
            </Price></Price></Item>"#,
        );
        assert_eq!(p.errors.len(), 1);
        assert_eq!(p.pool("s").unwrap().reputation, vec![("f".to_owned(), 1.0)]);
    }

    #[test]
    fn legacy_only_item() {
        let p = prices(
            r#"<Item>
              <Price locationtype="outpost" buyprice="40" minavailable="2"/>
              <Price locationtype="city" buyprice="25" maxavailable="500"/>
              <Price buyprice="10"/>
            </Item>"#,
        );
        assert_eq!(p.pools.len(), 2);
        let o = p.pool("outpost").unwrap();
        assert_eq!((o.price, o.min, o.max, o.can_be_special), (40, 2, 5, false));
        assert_eq!(p.pool("city").unwrap().max, 100);
        let d = p.default.unwrap();
        assert_eq!((d.price, d.sold, d.min, d.max), (25, false, 0, 0));
        assert!(d.can_be_special);
    }

    #[test]
    fn store_lookup_by_pools() {
        let p = prices(
            r#"<Item><Price baseprice="100" soldelsewhere="true">
              <Price storeidentifier="first" sold="false"/>
              <Price storeidentifier="second" multiplier="0.5"/>
            </Price></Item>"#,
        );
        // The first pool with an entry wins even when not sold.
        assert!(!p.for_store("first;second").unwrap().sold);
        assert_eq!(p.for_store("other;second").unwrap().price, 50);
        assert_eq!(p.for_store("none").unwrap().pool, "");
        assert_eq!(p.for_store("").unwrap().price, 100);
        assert!(prices("<Item/>").for_store("x").is_none());
    }
}
