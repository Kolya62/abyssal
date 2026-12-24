// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store records over time: what a store can sell, new records, stock
//! quantities, daily specials and requested goods, creating, rebuilding,
//! updating and clearing a location's stores, the round-end stock update
//! and the rebuild after a mid-round type change.
//!
//! Rules: `docs/specs/store.md` §3.3–§3.7, §7.1. Every draw is on the
//! unsynced stream given by the caller.

use std::sync::Arc;

use abyssal_content::home_harbor::economy::PriceChange;
use abyssal_content::prefabs::price::PriceInfo;
use abyssal_core::random::{GameRng, random_index, range_i32, weighted_index};

use super::content::{StoreContent, StoreItem, StoreSettings};
use super::id_eq;
use super::model::{LifetimeStock, LocationStores, StockEntry, StoreRecord};
use super::own_shop;

/// What the store logic reads of a location (§2.5).
#[derive(Debug, Clone, Copy)]
pub struct LocationView<'a> {
    /// The location type's store settings.
    pub settings: &'a StoreSettings,
    /// The location type's store keys (§2.3).
    pub type_keys: &'a [String],
    /// Level difficulty (0 without level data).
    pub difficulty: f32,
    /// Primary faction.
    pub faction: Option<&'a str>,
    /// Secondary faction.
    pub secondary_faction: Option<&'a str>,
    /// World steps since the location was visited.
    pub steps_since_visited: i32,
    /// Extra daily specials from the crew (`ExtraSpecialSalesCount`).
    pub extra_specials: i32,
    /// The outpost is the player's: shops at workstations stay.
    pub own_outpost: bool,
}

impl LocationView<'_> {
    fn is_location_faction(&self, faction: &str) -> bool {
        self.faction.is_some_and(|f| id_eq(f, faction))
            || self.secondary_faction.is_some_and(|f| id_eq(f, faction))
    }
}

/// "Can be bought from the store" (§3.3): a sold price info whose purchase
/// requirements the location meets.
pub fn can_buy(item: &StoreItem, key: &str, view: &LocationView<'_>) -> bool {
    item.price_info(key)
        .is_some_and(|info| info.sold && meets_requirements(info, view))
}

pub(super) fn meets_requirements(info: &PriceInfo, view: &LocationView<'_>) -> bool {
    if view.difficulty < info.min_level_difficulty as f32 {
        return false;
    }
    if let Some(f) = &info.required_faction
        && !view.is_location_faction(f)
    {
        return false;
    }
    info.reputation.is_empty()
        || info
            .reputation
            .iter()
            .any(|(f, _)| view.is_location_faction(f))
}

/// What is left of an item's lifetime supply at a store (§3.7.7).
fn lifetime_left(lifetime: &LifetimeStock, key: &str, item: &str, info: &PriceInfo) -> i32 {
    lifetime.get(key, item).unwrap_or(info.lifetime_available)
}

/// §3.5.
fn initial_quantity(
    item: &StoreItem,
    info: &PriceInfo,
    key: &str,
    view: &LocationView<'_>,
    (lifetime, market): (&LifetimeStock, &[PriceChange]),
    rng: &mut impl GameRng,
) -> i32 {
    let q = if info.lifetime_limited() {
        info.max
            .min(lifetime_left(lifetime, key, &item.identifier, info))
    } else {
        let q = range_i32(rng, info.min, info.max.wrapping_add(1));
        q.saturating_add(view.steps_since_visited).min(info.max)
    };
    // The outpost has plenty: the last word, also over the lifetime.
    if market.iter().any(|m| m.plenty && m.concerns(&item.tags)) {
        info.max
    } else {
        q
    }
}

/// A fresh stock (§3.4 step 2): every item the store can sell, in content
/// order, with its initial quantity.
pub(super) fn fresh_stock(
    store: &StoreRecord,
    view: &LocationView<'_>,
    content: &StoreContent,
    supply: (&LifetimeStock, &[PriceChange]),
    rng: &mut impl GameRng,
) -> Vec<StockEntry> {
    let mut out = Vec::new();
    for item in &content.items {
        let price_key = store.price_key(&item.identifier);
        if !can_buy(item, price_key, view) {
            continue;
        }
        let Some(info) = item.price_info(price_key) else {
            continue;
        };
        out.push(StockEntry {
            item: item.identifier.clone(),
            quantity: initial_quantity(item, info, &store.key, view, supply, rng),
        });
    }
    out
}

/// A new store record (§3.4).
fn new_store(
    key: &str,
    view: &LocationView<'_>,
    content: &StoreContent,
    (lifetime, market): (&LifetimeStock, &Arc<[PriceChange]>),
    rng: &mut impl GameRng,
) -> StoreRecord {
    let supply = (lifetime.clone(), Arc::clone(market));
    new_shop(key, None, view, content, &supply, rng)
}

/// A new store record of a kind (`CustomStoreType`).
pub(super) fn new_shop(
    key: &str,
    kind: Option<&str>,
    view: &LocationView<'_>,
    content: &StoreContent,
    (lifetime, market): &(LifetimeStock, Arc<[PriceChange]>),
    rng: &mut impl GameRng,
) -> StoreRecord {
    let mut store = StoreRecord::new(key, view.settings.initial_balance);
    store.custom_store_type = kind.map(str::to_owned);
    own_shop::choose(&mut store, view, content);
    store.market = Arc::clone(market);
    store.stock = fresh_stock(&store, view, content, (lifetime, market), rng);
    generate_specials(&mut store, view, content, rng);
    store.price_modifier = new_price_modifier(view.settings, rng);
    store
}

fn new_price_modifier(s: &StoreSettings, rng: &mut impl GameRng) -> i32 {
    range_i32(
        rng,
        s.price_modifier_range.wrapping_neg(),
        s.price_modifier_range.wrapping_add(1),
    )
}

/// The expected number of daily specials (§3.6).
fn specials_count(view: &LocationView<'_>) -> i32 {
    view.settings
        .daily_specials_count
        .saturating_add(view.extra_specials)
}

/// Daily specials and requested goods (§3.6).
fn generate_specials(
    store: &mut StoreRecord,
    view: &LocationView<'_>,
    content: &StoreContent,
    rng: &mut impl GameRng,
) {
    // Candidates: stocked entries (quantity ≥ 1) whose price info can be
    // special; an entry without a price info counts with weight 1.
    let mut candidates: Vec<(String, f32)> = Vec::new();
    for e in &store.stock {
        if e.quantity < 1 {
            continue;
        }
        let info = content.item(&e.item);
        let info = info.and_then(|i| i.price_info(store.price_key(&e.item)));
        let weight = match info {
            None => 1.0,
            Some(i) if !i.can_be_special => continue,
            Some(i) => 1.0 + (e.quantity - i.min) as f32 / i.min.max(1) as f32,
        };
        if weight < 0.0 {
            continue;
        }
        candidates.push((e.item.clone(), weight));
    }
    store.daily_specials.clear();
    for _ in 0..specials_count(view).max(0) {
        let weights: Vec<f32> = candidates.iter().map(|(_, w)| *w).collect();
        let Some(k) = weighted_index(rng, &weights) else {
            break;
        };
        let (item, _) = candidates.remove(k);
        store.daily_specials.push(item);
    }
    store.requested_goods.clear();
    let order = content.by_numeric_id();
    for _ in 0..view.settings.requested_goods_count.max(0) {
        let pool: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&k| {
                let item = &content.items[k];
                item.prices.can_be_sold()
                    && !store.is_special(&item.identifier)
                    && !store.is_requested(&item.identifier)
                    && item
                        .price_info(store.price_key(&item.identifier))
                        .is_some_and(|i| i.can_be_special)
            })
            .collect();
        let Some(k) = random_index(rng, pool.len()) else {
            break;
        };
        store
            .requested_goods
            .push(content.items[pool[k]].identifier.clone());
    }
    store.steps_since_specials_updated = 0;
}

/// Create stores (§3.7.1). `force` rebuilds existing records.
pub fn create_stores(
    stores: &mut LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    force: bool,
    rng: &mut impl GameRng,
) {
    if !force && stores.records.is_some() {
        return;
    }
    stores.keys = view.type_keys.to_vec();
    let keys = stores.keys.clone();
    let lifetime = stores.lifetime.clone();
    let market = Arc::clone(&stores.market);
    match &mut stores.records {
        Some(records) => {
            records.retain(|r| match &r.custom_store_type {
                Some(_) if own_shop::is(r) => view.own_outpost,
                Some(_) => true,
                None => keys.iter().any(|k| id_eq(k, &r.key)),
            });
            for r in records.iter_mut() {
                if stores
                    .added_after_type_change
                    .iter()
                    .any(|k| id_eq(k, &r.key))
                {
                    continue;
                }
                r.balance = r.balance.max(view.settings.initial_balance);
                own_shop::choose(r, view, content);
                let mut fresh = fresh_stock(r, view, content, (&lifetime, &market), rng);
                for f in &mut fresh {
                    if let Some(old) = r.stock_of(&f.item) {
                        f.quantity = f.quantity.max(old.quantity);
                    }
                }
                r.stock = fresh;
                generate_specials(r, view, content, rng);
                r.price_modifier = new_price_modifier(view.settings, rng);
            }
            for k in &keys {
                if !records.iter().any(|r| id_eq(&r.key, k)) {
                    let s = new_store(k, view, content, (&lifetime, &market), rng);
                    records.push(s);
                    note_added(
                        &mut stores.added_after_type_change,
                        stores.rebuild_after_round,
                        k,
                    );
                }
            }
            if records.is_empty() {
                stores.records = None;
            }
        }
        None => {
            if keys.is_empty() {
                return;
            }
            let mut records = Vec::new();
            for k in &keys {
                records.push(new_store(k, view, content, (&lifetime, &market), rng));
                note_added(
                    &mut stores.added_after_type_change,
                    stores.rebuild_after_round,
                    k,
                );
            }
            stores.records = Some(records);
        }
    }
    stores.rebuild_requested = false;
}

/// A record added while the "rebuild after round" flag is set is not
/// re-rolled by that rebuild (§3.7.5).
fn note_added(set: &mut Vec<String>, flag: bool, key: &str) {
    if flag && !set.iter().any(|k| id_eq(k, key)) {
        set.push(key.to_owned());
    }
}

/// Update stores for one world step (§3.7.2).
pub fn update_stores(
    stores: &mut LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    create_missing: bool,
    rng: &mut impl GameRng,
) {
    if !stores.has_stores() {
        if create_missing {
            create_stores(stores, view, content, false, rng);
        }
        return;
    }
    let s = view.settings;
    let lifetime = stores.lifetime.clone();
    let market = Arc::clone(&stores.market);
    let keys = stores.keys.clone();
    let flag = stores.rebuild_after_round;
    let records = stores.records.get_or_insert_with(Vec::new);
    for r in records.iter_mut() {
        own_shop::choose(r, view, content);
        if r.balance < s.initial_balance {
            r.balance = r
                .balance
                .saturating_add(s.initial_balance / 10)
                .min(s.initial_balance);
        }
        for item in &content.items {
            let price_key = r.price_key(&item.identifier).to_owned();
            let buyable = can_buy(item, &price_key, view);
            let pos = r
                .stock
                .iter()
                .position(|e| id_eq(&e.item, &item.identifier));
            match (buyable, pos) {
                (true, None) => {
                    if let Some(info) = item.price_info(&price_key) {
                        let q =
                            initial_quantity(item, info, &r.key, view, (&lifetime, &r.market), rng);
                        r.stock.push(StockEntry {
                            item: item.identifier.clone(),
                            quantity: q,
                        });
                    }
                }
                (true, Some(p)) => {
                    if let Some(info) = item.price_info(&price_key) {
                        let cap = if info.lifetime_limited() {
                            info.max
                                .min(lifetime_left(&lifetime, &r.key, &item.identifier, info))
                        } else {
                            info.max
                        };
                        let e = &mut r.stock[p];
                        e.quantity = e.quantity.saturating_add(1).min(cap);
                    }
                }
                (false, Some(p)) => {
                    r.stock.remove(p);
                }
                (false, None) => {}
            }
        }
        r.price_modifier = new_price_modifier(s, rng);
        r.steps_since_specials_updated = r.steps_since_specials_updated.saturating_add(1);
    }
    let missing: Vec<String> = keys
        .iter()
        .filter(|k| !records.iter().any(|r| id_eq(&r.key, k)))
        .cloned()
        .collect();
    for k in missing {
        records.push(new_store(&k, view, content, (&lifetime, &market), rng));
        note_added(&mut stores.added_after_type_change, flag, &k);
    }
}

/// Update specials after a round's world steps (§3.7.3), once.
pub fn update_specials(
    stores: &mut LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    rng: &mut impl GameRng,
) {
    let Some(records) = stores.records.as_mut() else {
        return;
    };
    let expected = usize::try_from(specials_count(view).max(0)).unwrap_or(0);
    for r in records.iter_mut() {
        if r.steps_since_specials_updated < 3 && r.daily_specials.len() == expected {
            continue;
        }
        generate_specials(r, view, content, rng);
    }
}

/// Clear stores (§3.7.4): the lifetime data stays.
pub fn clear_stores(stores: &mut LocationStores) {
    stores.records = None;
    stores.rebuild_after_round = false;
    stores.added_after_type_change.clear();
    stores.rebuild_requested = false;
}

/// A type change of a location with stores (§3.7.5): during a round the
/// rebuild waits for the round end; otherwise the caller rebuilds now.
/// Returns true when the caller must rebuild now.
pub fn mark_type_changed(stores: &mut LocationStores, round_running: bool) -> bool {
    if round_running {
        stores.rebuild_after_round = true;
        stores.added_after_type_change.clear();
        false
    } else {
        true
    }
}

/// Round end and save-and-quit (§3.7.5): a location with the flag clears
/// it, rebuilds (forced) and empties the set.
pub fn round_end_rebuild(
    stores: &mut LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    rng: &mut impl GameRng,
) {
    if !stores.rebuild_after_round {
        return;
    }
    stores.rebuild_after_round = false;
    create_stores(stores, view, content, true, rng);
    stores.added_after_type_change.clear();
}

/// After a save was loaded (§11): drops stock, special and requested
/// entries naming unknown items (canonicalising the known ones), adds the
/// type's keys to the loaded ones and creates records for keys without
/// one; a location type change asked for by the map is carried out.
pub fn apply_loaded(
    stores: &mut LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    rng: &mut impl GameRng,
) {
    if let Some(records) = stores.records.as_mut() {
        for r in records.iter_mut() {
            let canon = |id: &str| content.item(id).map(|i| i.identifier.clone());
            r.stock = r
                .stock
                .drain(..)
                .filter_map(|e| {
                    let item = canon(&e.item);
                    if item.is_none() {
                        tracing::warn!("store \"{}\": unknown stock item \"{}\"", r.key, e.item);
                    }
                    item.map(|item| StockEntry {
                        item,
                        quantity: e.quantity,
                    })
                })
                .collect();
            r.daily_specials = r.daily_specials.iter().filter_map(|i| canon(i)).collect();
            r.requested_goods = r.requested_goods.iter().filter_map(|i| canon(i)).collect();
            own_shop::choose(r, view, content);
        }
    }
    if stores.loaded_from_save {
        let mut keys = view.type_keys.to_vec();
        for k in &stores.keys {
            if !keys.iter().any(|x| id_eq(x, k)) {
                keys.push(k.clone());
            }
        }
        stores.keys = keys.clone();
        let lifetime = stores.lifetime.clone();
        let market = Arc::clone(&stores.market);
        let records = stores.records.get_or_insert_with(Vec::new);
        for k in &keys {
            if !records.iter().any(|r| id_eq(&r.key, k)) {
                records.push(new_store(k, view, content, (&lifetime, &market), rng));
            }
        }
        stores.loaded_from_save = false;
    }
    if stores.rebuild_requested {
        create_stores(stores, view, content, true, rng);
    }
}

/// The round-end stock update (§7.1 steps 1 and 3): sold items return to
/// the stock (uncapped, lifetime-limited ones capped by what is left),
/// purchases leave it.
pub fn apply_round_trade(
    stores: &mut LocationStores,
    content: &StoreContent,
    sold: &[(String, Vec<String>)],
    purchased: &[(String, Vec<(String, i32)>)],
) {
    let mut lifetime = std::mem::take(&mut stores.lifetime);
    for (key, items) in sold {
        let Some(store) = stores.get_mut(key) else {
            continue;
        };
        for item in items {
            let info = content.item(item);
            let info = info.and_then(|i| i.price_info(store.price_key(item)));
            let Some(e) = store.stock_of_mut(item) else {
                continue;
            };
            match info.filter(|i| i.lifetime_limited()) {
                Some(info) => {
                    let left = lifetime_left(&lifetime, key, item, info).saturating_add(1);
                    lifetime.set(key, item, left);
                    e.quantity = e.quantity.saturating_add(1).min(info.max.min(left));
                }
                None => e.quantity = e.quantity.saturating_add(1),
            }
        }
    }
    for (key, lines) in purchased {
        let Some(store) = stores.get_mut(key) else {
            continue;
        };
        for (item, qty) in lines {
            let info = content
                .item(item)
                .and_then(|i| i.price_info(store.price_key(item)))
                .cloned();
            let Some(e) = store.stock_of_mut(item) else {
                continue;
            };
            let before = e.quantity;
            e.quantity = e.quantity.saturating_sub(*qty).max(0);
            let removed = before - e.quantity;
            if let Some(info) = info.filter(PriceInfo::lifetime_limited) {
                let left = lifetime_left(&lifetime, key, item, &info);
                lifetime.set(key, item, left.saturating_sub(removed).max(0));
            }
        }
    }
    stores.lifetime = lifetime;
}
