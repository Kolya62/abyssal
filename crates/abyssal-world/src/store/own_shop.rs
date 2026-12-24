// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shop somebody keeps at a workstation of the player's own outpost
//! (Home & Harbor): it sells what several merchants have, each thing at the
//! best price among them, and always as to the best of friends.
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §8.

use abyssal_core::random::GameRng;

use super::content::StoreContent;
use super::id_eq;
use super::model::{LocationStores, StoreRecord};
use super::stock::{self, LocationView};

/// `CustomStoreType` of these shops.
pub const KIND: &str = "workstation";

/// The shop is one of these.
pub fn is(store: &StoreRecord) -> bool {
    let kind = store.custom_store_type.as_deref();
    kind.is_some_and(|k| id_eq(k.trim(), KIND))
}

/// Finds out whose price such a shop takes for each item: its own (the
/// first pool), else the lowest of the others that may sell it here, of
/// equal ones that with the largest supply.
pub(super) fn choose(store: &mut StoreRecord, view: &LocationView<'_>, content: &StoreContent) {
    if !is(store) {
        return;
    }
    let key = store.key.clone();
    let mut pools = key.split(';').map(str::trim).filter(|p| !p.is_empty());
    let own = pools.next().unwrap_or_default();
    let others: Vec<&str> = pools.collect();
    store.best_pools.clear();
    for item in &content.items {
        if item.prices.pool(own).is_some() {
            continue;
        }
        let prices = others
            .iter()
            .filter_map(|p| Some((*p, item.prices.pool(p)?)));
        let mut best: Option<(&str, i32, i32)> = None;
        for (pool, info) in prices {
            if !info.sold || !stock::meets_requirements(info, view) {
                continue;
            }
            let supply = info.min.saturating_add(info.max) / 2;
            let better = best.is_none_or(|(_, price, most)| {
                info.price < price || (info.price == price && supply > most)
            });
            if better {
                best = Some((pool, info.price, supply));
            }
        }
        if let Some((pool, ..)) = best {
            let id = item.identifier.to_ascii_lowercase();
            store.best_pools.insert(id, pool.to_owned());
        }
    }
}

/// Somebody keeps shop with this key here: the shop is there, and one of
/// another kind becomes such a one, with what it did not have before.
pub fn open(
    stores: &mut LocationStores,
    key: &str,
    view: &LocationView<'_>,
    content: &StoreContent,
    rng: &mut impl GameRng,
) {
    if key.trim().is_empty() || stores.get(key).is_some_and(is) {
        return;
    }
    let supply = (stores.lifetime.clone(), stores.market.clone());
    if stores.get(key).is_none() {
        let store = stock::new_shop(key, Some(KIND), view, content, &supply, rng);
        stores.records.get_or_insert_with(Vec::new).push(store);
        return;
    }
    let Some(store) = stores.get_mut(key) else {
        return;
    };
    store.custom_store_type = Some(KIND.to_owned());
    choose(store, view, content);
    let fresh = stock::fresh_stock(store, view, content, (&supply.0, &supply.1), rng);
    let new = fresh
        .into_iter()
        .filter(|e| store.stock_of(&e.item).is_none());
    let new: Vec<_> = new.collect();
    store.stock.extend(new);
}
