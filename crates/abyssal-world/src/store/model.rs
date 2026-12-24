// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store records and the per-location store state.
//!
//! Rules: `docs/specs/store.md` §3.1, §3.7.5, §3.7.7.

use std::sync::Arc;

use abyssal_content::home_harbor::economy::PriceChange;
use abyssal_xml::RawElement;

use super::id_eq;

/// One stock entry (§3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockEntry {
    /// Item identifier.
    pub item: String,
    /// Quantity (≥ 0).
    pub quantity: i32,
}

/// A store record (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct StoreRecord {
    /// Store key (pools joined with `;`).
    pub key: String,
    /// Merchant faction (may be empty).
    pub merchant_faction: String,
    /// Balance.
    pub balance: i32,
    /// Stock in order.
    pub stock: Vec<StockEntry>,
    /// Daily specials in order.
    pub daily_specials: Vec<String>,
    /// Requested goods in order.
    pub requested_goods: Vec<String>,
    /// Random price modifier in percent.
    pub price_modifier: i32,
    /// World steps since the specials were updated.
    pub steps_since_specials_updated: i32,
    /// Plugin stores only (§13): `workstation`, the shop of the player's own
    /// outpost.
    pub custom_store_type: Option<String>,
    /// Which pool's price such a shop takes for an item, by identifier in
    /// lower case; not saved ([`super::own_shop`]).
    pub best_pools: std::collections::HashMap<String, String>,
    /// Prices the outpost's state changes ([`LocationStores::market`]).
    pub market: Arc<[PriceChange]>,
    /// The element this was loaded from (unknown attributes and children
    /// are written back).
    pub source: Option<RawElement>,
}

impl StoreRecord {
    /// An empty record for `key`.
    pub fn new(key: &str, balance: i32) -> Self {
        Self {
            key: key.to_owned(),
            merchant_faction: String::new(),
            balance,
            stock: Vec::new(),
            daily_specials: Vec::new(),
            requested_goods: Vec::new(),
            price_modifier: 0,
            steps_since_specials_updated: 0,
            custom_store_type: None,
            best_pools: std::collections::HashMap::new(),
            market: Arc::default(),
            source: None,
        }
    }

    /// The pools of the key (§1).
    pub fn pools(&self) -> impl Iterator<Item = &str> {
        self.key.split(';').map(str::trim).filter(|p| !p.is_empty())
    }

    /// The key an item's price is looked up with.
    pub fn price_key(&self, item: &str) -> &str {
        let best = &self.best_pools;
        if best.is_empty() {
            return &self.key;
        }
        best.get(&item.to_ascii_lowercase()).unwrap_or(&self.key)
    }

    /// The stock entry of an item.
    pub fn stock_of(&self, item: &str) -> Option<&StockEntry> {
        self.stock.iter().find(|s| id_eq(&s.item, item))
    }

    /// The stock entry of an item, mutably.
    pub fn stock_of_mut(&mut self, item: &str) -> Option<&mut StockEntry> {
        self.stock.iter_mut().find(|s| id_eq(&s.item, item))
    }

    /// The stocked quantity (0 when not in stock).
    pub fn quantity(&self, item: &str) -> i32 {
        self.stock_of(item).map_or(0, |s| s.quantity)
    }

    /// The item is a daily special.
    pub fn is_special(&self, item: &str) -> bool {
        self.daily_specials.iter().any(|s| id_eq(s, item))
    }

    /// The item is a requested good.
    pub fn is_requested(&self, item: &str) -> bool {
        self.requested_goods.iter().any(|s| id_eq(s, item))
    }
}

/// Lifetime supply per store key and item (§3.7.7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LifetimeStock {
    /// (store key, [(item, left)]) in order.
    pub stores: Vec<(String, Vec<(String, i32)>)>,
    /// The `lifetimestock` element this was loaded from.
    pub source: Option<RawElement>,
}

impl LifetimeStock {
    /// The stored amount left, if any.
    pub fn get(&self, key: &str, item: &str) -> Option<i32> {
        self.stores
            .iter()
            .find(|(k, _)| id_eq(k, key))
            .and_then(|(_, items)| items.iter().find(|(i, _)| id_eq(i, item)))
            .map(|(_, left)| *left)
    }

    /// Stores an amount left.
    pub fn set(&mut self, key: &str, item: &str, left: i32) {
        let store = match self.stores.iter().position(|(k, _)| id_eq(k, key)) {
            Some(p) => &mut self.stores[p].1,
            None => {
                self.stores.push((key.to_owned(), Vec::new()));
                let last = self.stores.len() - 1;
                &mut self.stores[last].1
            }
        };
        match store.iter_mut().find(|(i, _)| id_eq(i, item)) {
            Some(e) => e.1 = left,
            None => store.push((item.to_owned(), left)),
        }
    }

    /// True when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.stores.iter().all(|(_, items)| items.is_empty())
    }
}

/// The store state of a location (§3.7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocationStores {
    /// Store records; `None` = no store collection (nothing is saved).
    pub records: Option<Vec<StoreRecord>>,
    /// The location's store keys (recomputed when stores are created,
    /// rebuilt or loaded; loaded keys are added).
    pub keys: Vec<String>,
    /// Lifetime supply (survives clears).
    pub lifetime: LifetimeStock,
    /// "Rebuild stores after round" (§3.7.5).
    pub rebuild_after_round: bool,
    /// Keys of records added while the rebuild flag was set.
    pub added_after_type_change: Vec<String>,
    /// A type change asked for a forced rebuild that the store system has
    /// not done yet (the map has no store content; Abyssal bookkeeping,
    /// not saved).
    pub rebuild_requested: bool,
    /// Store elements were loaded from the save: records for missing keys
    /// are created once the content is known (§11; not saved).
    pub loaded_from_save: bool,
    /// Prices and quantities the state of the outpost changes (Home &
    /// Harbor's status indicators; not saved).
    pub market: Arc<[PriceChange]>,
}

impl LocationStores {
    /// Takes over how the outpost's state changes prices.
    pub fn set_market(&mut self, market: Vec<PriceChange>) {
        if *self.market == market[..] {
            return;
        }
        self.market = market.into();
        for r in self.records.iter_mut().flatten() {
            r.market = Arc::clone(&self.market);
        }
    }

    /// The records (empty when there is no collection).
    pub fn records(&self) -> &[StoreRecord] {
        self.records.as_deref().unwrap_or(&[])
    }

    /// A record by key.
    pub fn get(&self, key: &str) -> Option<&StoreRecord> {
        self.records().iter().find(|s| id_eq(&s.key, key))
    }

    /// A record by key, mutably.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut StoreRecord> {
        self.records
            .as_mut()?
            .iter_mut()
            .find(|s| id_eq(&s.key, key))
    }

    /// True if the location has any store record.
    pub fn has_stores(&self) -> bool {
        !self.records().is_empty()
    }
}
