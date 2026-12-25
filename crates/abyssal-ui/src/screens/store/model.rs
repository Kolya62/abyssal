// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the store screen shows and what it asks for: the model the client
//! builds from the campaign's store state, and the actions it returns.
//!
//! Rules: `docs/specs/store.md` §9.

use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::screens::service_window::Funds;

/// The store screen's tabs (§9.3 row 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum StoreTab {
    /// Buy.
    #[default]
    Buy,
    /// Sell from the inventory.
    Sell,
    /// Sell from the submarine.
    SellSub,
}

impl StoreTab {
    /// The tabs in screen order.
    pub const ALL: [StoreTab; 3] = [StoreTab::Buy, StoreTab::Sell, StoreTab::SellSub];

    /// Index in [`StoreTab::ALL`].
    pub fn index(self) -> usize {
        match self {
            StoreTab::Buy => 0,
            StoreTab::Sell => 1,
            StoreTab::SellSub => 2,
        }
    }
}

/// One item row of a store list (§9.4).
#[derive(Debug, Clone, PartialEq)]
pub struct StoreRow {
    /// Item identifier.
    pub item: String,
    /// Display name.
    pub name: String,
    /// Inventory icon (or sprite) and its colour.
    pub icon: Option<(Icon, Color)>,
    /// Per-unit price (buy price on Buy, sell price on the sell tabs).
    pub price: i32,
    /// The price without the deal (struck through), for deal rows.
    pub undiscounted: Option<i32>,
    /// The shown quantity (in stock, owned in the inventory, owned in the
    /// sub).
    pub quantity: i32,
    /// The owned label text (may be empty).
    pub owned: String,
    /// The tooltip (rich text).
    pub tooltip: String,
    /// The row is a deal (daily special / requested good).
    pub deal: bool,
    /// Category flags.
    pub categories: u32,
    /// The player may trade it here (permission).
    pub permitted: bool,
    /// The unmet reputation requirement value (0 when met or none).
    pub locked: i32,
}

/// One row of a crate list (§9.4).
#[derive(Debug, Clone, PartialEq)]
pub struct CrateRow {
    /// Item identifier.
    pub item: String,
    /// Display name.
    pub name: String,
    /// Icon and colour.
    pub icon: Option<(Icon, Color)>,
    /// Per-unit price.
    pub price: i32,
    /// Crate quantity.
    pub quantity: i32,
    /// The most the crate can hold of it (availability).
    pub max: i32,
    /// Owned label text.
    pub owned: String,
    /// Category flags (the crate list sorts by category).
    pub categories: u32,
    /// Tooltip.
    pub tooltip: String,
    /// The row is a deal.
    pub deal: bool,
}

/// One tab's lists.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabModel {
    /// Deal rows (daily specials on Buy, requested goods on the sell
    /// tabs); shown in a group at the top.
    pub deals: Vec<StoreRow>,
    /// The other rows.
    pub rows: Vec<StoreRow>,
    /// The crate.
    pub crate_rows: Vec<CrateRow>,
    /// The crate total.
    pub total: i32,
    /// The crate can be paid (Buy: bank ≥ total; sell: total ≤ store
    /// balance).
    pub affordable: bool,
    /// The player may not trade here (permission).
    pub refused: bool,
    /// Category flags of the tab's source entries (category buttons).
    pub categories: u32,
    /// The reputation effect: text ("+5%") and colour.
    pub reputation: (String, Color),
}

/// Everything the screen shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreModel {
    /// A store is active (else the lists are empty and the confirm button
    /// is hidden).
    pub active: bool,
    /// The store's display name.
    pub title: String,
    /// The store's balance.
    pub store_balance: i32,
    /// What the player can spend: alone the bank balance.
    pub bank: i32,
    /// Whose money that is.
    pub funds: Funds,
    /// Goods go to the submarine without a question: the player may not have
    /// them at once (`net-campaign.md` §4.1).
    pub no_hurry: bool,
    /// The three tabs.
    pub tabs: [TabModel; 3],
    /// Category flags of items that can be bought anywhere (category
    /// buttons, §9.3).
    pub categories: u32,
    /// The deal info tooltip (`campaignstore.dailyspecials.info` with
    /// `[worldsteps]`).
    pub deals_info: String,
    /// The current location's display name (`[location]` of the purchase
    /// message).
    pub location: String,
    /// Changes whenever anything shown changes (the screen rebuilds).
    pub revision: u64,
}

/// What the screen asks the client to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreAction {
    /// Change a crate quantity by a delta (§9.8).
    Change {
        /// The tab.
        tab: StoreTab,
        /// The item.
        item: String,
        /// The change.
        delta: i32,
    },
    /// Remove every entry of a tab's crate.
    Clear(StoreTab),
    /// Buy the crate; `immediate` = deliver to the character now.
    Purchase {
        /// Delivery choice.
        immediate: bool,
    },
    /// Sell a tab's crate (after the warning box).
    Sell(StoreTab),
    /// The tab changed (the client recounts what it needs).
    TabChanged(StoreTab),
    /// The screen closed.
    Closed,
}
