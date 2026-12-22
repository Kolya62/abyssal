// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the stores read from content: the `<Store>` settings of location
//! types, the priced item prefabs and the store keys of location types.
//!
//! Rules: `docs/specs/store.md` §2.

use abyssal_core::collections::HashMap;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::price::{ItemPrices, PriceInfo};
use abyssal_xml::Element;
use abyssal_xml::values::{parse_f32, parse_i32};

use super::id_eq;
use crate::map::MapContent;

/// The `<Store>` settings of a location type (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct StoreSettings {
    /// `maxreputationmodifier`.
    pub max_reputation_modifier: f32,
    /// `minreputationmodifier`.
    pub min_reputation_modifier: f32,
    /// `buypricemodifier`.
    pub buy_price_modifier: f32,
    /// `sellpricemodifier`.
    pub sell_price_modifier: f32,
    /// `dailyspecialpricemodifier`.
    pub daily_special_price_modifier: f32,
    /// `requestgoodpricemodifier` (sell prices).
    pub request_good_price_modifier: f32,
    /// `requestgoodbuypricemodifier`.
    pub request_good_buy_price_modifier: f32,
    /// `initialbalance`.
    pub initial_balance: i32,
    /// `pricemodifierrange` (percent).
    pub price_modifier_range: i32,
    /// `dailyspecialscount`.
    pub daily_specials_count: i32,
    /// `requestedgoodscount`.
    pub requested_goods_count: i32,
    /// `ShipyardPriceMultiplier` (shipyard, not stores).
    pub shipyard_price_multiplier: f32,
}

impl Default for StoreSettings {
    /// The values of a type without a `<Store>` element.
    fn default() -> Self {
        Self {
            max_reputation_modifier: 0.1,
            min_reputation_modifier: 1.0,
            buy_price_modifier: 1.0,
            sell_price_modifier: 0.3,
            daily_special_price_modifier: 0.5,
            request_good_price_modifier: 2.0,
            request_good_buy_price_modifier: 5.0,
            initial_balance: 5000,
            price_modifier_range: 5,
            daily_specials_count: 1,
            requested_goods_count: 1,
            shipyard_price_multiplier: 1.0,
        }
    }
}

fn f(el: &Element, name: &str) -> Option<f32> {
    el.attr(name).map(|v| parse_f32(v).unwrap_or(0.0))
}

fn i(el: &Element, name: &str) -> Option<i32> {
    el.attr(name).map(|v| parse_i32(v).unwrap_or(0))
}

impl StoreSettings {
    /// Reads the `<Store>` children of a location type element. Each one
    /// overwrites the values it sets; inside a `<Store>` element that omits
    /// `minreputationmodifier` it defaults to that element's max modifier
    /// (its own attribute, else 0.1) — reproduced (§2.2).
    pub fn parse_type(location_type: &Element) -> Self {
        let mut s = Self::default();
        for el in location_type.children.iter().filter(|c| c.is("store")) {
            let max = f(el, "maxreputationmodifier");
            if let Some(v) = max {
                s.max_reputation_modifier = v;
            }
            s.min_reputation_modifier =
                f(el, "minreputationmodifier").unwrap_or(max.unwrap_or(0.1));
            let set = |v: Option<f32>, out: &mut f32| {
                if let Some(v) = v {
                    *out = v;
                }
            };
            set(f(el, "buypricemodifier"), &mut s.buy_price_modifier);
            set(f(el, "sellpricemodifier"), &mut s.sell_price_modifier);
            set(
                f(el, "dailyspecialpricemodifier"),
                &mut s.daily_special_price_modifier,
            );
            set(
                f(el, "requestgoodpricemodifier"),
                &mut s.request_good_price_modifier,
            );
            set(
                f(el, "requestgoodbuypricemodifier"),
                &mut s.request_good_buy_price_modifier,
            );
            set(
                f(el, "shipyardpricemultiplier"),
                &mut s.shipyard_price_multiplier,
            );
            let seti = |v: Option<i32>, out: &mut i32| {
                if let Some(v) = v {
                    *out = v;
                }
            };
            seti(i(el, "initialbalance"), &mut s.initial_balance);
            seti(i(el, "pricemodifierrange"), &mut s.price_modifier_range);
            seti(i(el, "dailyspecialscount"), &mut s.daily_specials_count);
            seti(i(el, "requestedgoodscount"), &mut s.requested_goods_count);
        }
        s
    }
}

/// A priced item prefab as the stores see it.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreItem {
    /// Identifier (canonical spelling of the prefab).
    pub identifier: String,
    /// Index in the item prefab collection.
    pub prefab: usize,
    /// Numeric id (`xml-reading.md` §4.8).
    pub uint_id: u32,
    /// Tags.
    pub tags: Vec<String>,
    /// `MapEntityCategory` flags.
    pub categories: u32,
    /// Price data.
    pub prices: ItemPrices,
}

impl StoreItem {
    /// The price info of a store key (§3.2).
    pub fn price_info(&self, key: &str) -> Option<&PriceInfo> {
        self.prices.for_store(key)
    }

    /// True if the item has the tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| id_eq(t, tag))
    }
}

/// The store key of a merchant prefab (§2.3): its `;`-joined store
/// identifiers (the prefab identifier when it has none); `None` for an NPC
/// whose campaign interaction is not `Store`.
pub fn merchant_key(prefab: &HumanPrefab) -> Option<String> {
    if !prefab
        .campaign_interaction_type
        .eq_ignore_ascii_case("store")
    {
        return None;
    }
    let key = prefab.store_identifiers.join(";");
    Some(if key.is_empty() {
        prefab.identifier.clone()
    } else {
        key
    })
}

/// Everything the store logic reads from content.
#[derive(Debug, Clone, Default)]
pub struct StoreContent {
    /// Priced item prefabs in collection (load) order.
    pub items: Vec<StoreItem>,
    by_id: HashMap<String, usize>,
    /// Store keys per location type identifier (lower case): the keys of
    /// the outpost parameter sets that allow the type, then its forced
    /// keys (§2.3).
    keys_by_type: HashMap<String, Vec<String>>,
    /// Settings per location type identifier (lower case).
    settings: HashMap<String, StoreSettings>,
    /// Category flags of items that can be bought anywhere (§9.3).
    pub buyable_categories: u32,
    /// The settings of a type without a `<Store>` element.
    default_settings: StoreSettings,
    /// Daily specials the crew's talents add (§3.6).
    pub extra_specials: i32,
}

impl StoreContent {
    /// Builds the store content from fixture parts (tests) or from the
    /// game's registries.
    pub fn from_parts(
        items: Vec<StoreItem>,
        keys_by_type: Vec<(String, Vec<String>)>,
        settings: Vec<(String, StoreSettings)>,
    ) -> Self {
        let by_id = items
            .iter()
            .enumerate()
            .map(|(k, it)| (it.identifier.to_ascii_lowercase(), k))
            .collect();
        let buyable_categories = items
            .iter()
            .filter(|i| i.prices.can_be_bought_anywhere())
            .fold(0, |acc, i| acc | i.categories);
        Self {
            items,
            by_id,
            keys_by_type: keys_by_type
                .into_iter()
                .map(|(t, k)| (t.to_ascii_lowercase(), k))
                .collect(),
            settings: settings
                .into_iter()
                .map(|(t, s)| (t.to_ascii_lowercase(), s))
                .collect(),
            buyable_categories,
            default_settings: StoreSettings::default(),
            extra_specials: 0,
        }
    }

    /// Builds the store content from the loaded registries.
    pub fn build(prefabs: &MapPrefabs, outposts: &OutpostContent, map: &MapContent) -> Self {
        let items = prefabs
            .items
            .iter()
            .enumerate()
            .filter(|(_, p)| p.prices.can_be_sold())
            .map(|(k, p)| StoreItem {
                identifier: p.identifier.clone(),
                prefab: k,
                uint_id: p.uint_id,
                tags: p.tags.clone(),
                categories: p.categories,
                prices: p.prices.clone(),
            })
            .collect();
        let mut keys_by_type = Vec::new();
        let mut settings = Vec::new();
        for ty in &map.location_types {
            let mut keys: Vec<String> = Vec::new();
            let mut add = |k: String| {
                if !keys.iter().any(|x| id_eq(x, &k)) {
                    keys.push(k);
                }
            };
            for params in &outposts.params {
                if !params
                    .allowed_location_types
                    .iter()
                    .any(|a| id_eq(a, &ty.identifier))
                {
                    continue;
                }
                for collection in &params.npc_collections {
                    let mut entries: Vec<_> = collection.iter().collect();
                    entries.sort_by_key(|e| e.file_index);
                    for e in entries {
                        if let Some(k) = e
                            .resolve(&outposts.npc_sets)
                            .as_deref()
                            .and_then(merchant_key)
                        {
                            add(k);
                        }
                    }
                }
            }
            for k in &ty.forced_store_identifiers {
                add(k.clone());
            }
            keys_by_type.push((ty.identifier.clone(), keys));
            settings.push((ty.identifier.clone(), ty.store.clone()));
        }
        Self::from_parts(items, keys_by_type, settings)
    }

    /// An item by identifier (ASCII case ignored).
    pub fn item(&self, identifier: &str) -> Option<&StoreItem> {
        self.index(identifier).map(|k| &self.items[k])
    }

    /// The index of an item by identifier.
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.by_id.get(&identifier.to_ascii_lowercase()).copied()
    }

    /// The store keys of a location type (§2.3).
    pub fn keys_for(&self, location_type: &str) -> &[String] {
        self.keys_by_type
            .get(&location_type.to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    /// The `<Store>` settings of a location type (defaults when unknown).
    pub fn settings_for(&self, location_type: &str) -> &StoreSettings {
        self.settings
            .get(&location_type.to_ascii_lowercase())
            .unwrap_or(&self.default_settings)
    }

    /// Items sorted stably by numeric id (`random.md` §3.4 prefab picks).
    pub fn by_numeric_id(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.items.len()).collect();
        v.sort_by_key(|&k| self.items[k].uint_id);
        v
    }
}
