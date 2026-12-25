// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's location stores: store settings of location types, the
//! store keys of a location, store records with stock, daily specials and
//! requested goods, prices, world-step updates, buying (crate, purchase,
//! cargo delivery list), selling, the round-end stock update and the
//! `store` / `lifetimestock` / `cargo` save data.
//!
//! Rules: `docs/specs/store.md` (§2–§8, §11). The store screen is in
//! `abyssal-ui` (`screens/store`); item spawning, cargo crates and the
//! scan of sellable items are in `abyssal-sim` (`sim::trade`).

pub mod campaign;
mod content;
pub mod desk;
mod model;
pub mod own_shop;
mod price;
mod save;
mod sellable;
mod stock;
mod trade;

#[cfg(test)]
mod tests;

pub use content::{StoreContent, StoreItem, StoreSettings, merchant_key};
pub use model::{LifetimeStock, LocationStores, StockEntry, StoreRecord};
pub use price::{
    CrewMemberStats, CrewStats, EffectColor, FactionStanding, Pricing, StatType, effect_text,
    liked_most,
};
pub use save::{read_location_stores, stores_from_xml, stores_to_xml, write_location_stores};
pub use sellable::{
    ContainerFacts, EQUIPMENT_SLOTS, ItemFacts, ItemPlace, SellableGroup, sellable_groups,
};
pub use stock::{
    LocationView, apply_loaded, apply_round_trade, can_buy, clear_stores, create_stores,
    mark_type_changed, round_end_rebuild, update_specials, update_stores,
};
pub use trade::{
    CrateLine, MAX_CRATE_QUANTITY, MoneyChange, PurchaseOutcome, PurchasedLine, SellOutcome,
    SoldItem, Tab, Trade,
};

/// The `store` text key used when no pool has a `storename.<pool>` text
/// (§3.1).
pub const GENERIC_NAME_KEY: &str = "store";

/// The display name text key of a store key (§3.1): the first pool, left
/// to right, for which `has_text("storename.<pool>")` is true, else
/// [`GENERIC_NAME_KEY`].
pub fn display_name_key(key: &str, has_text: impl Fn(&str) -> bool) -> String {
    key.split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("storename.{p}"))
        .find(|k| has_text(k))
        .unwrap_or_else(|| GENERIC_NAME_KEY.to_owned())
}

/// Identifier comparison (ASCII case ignored).
pub(crate) fn id_eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}
