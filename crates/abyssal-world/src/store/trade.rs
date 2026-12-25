// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's trade state ("cargo manager"): the shopping crates of
//! every store, the purchased items waiting for delivery, the sold items of
//! the round, the purchase and sale transactions, the round-end stock
//! update and the cargo list of the next round start; the `cargo` save
//! element.
//!
//! Rules: `docs/specs/store.md` §5, §6.4, §7, §8, §11.

use abyssal_formats::save::session::{Cargo, CargoItem, MAX_MONEY};

use super::content::StoreContent;
use super::id_eq;
use super::model::LocationStores;
use super::price::Pricing;
use super::sellable::SellableGroup;
use super::stock::{LocationView, apply_round_trade, can_buy};

/// The most of one item a buy crate holds (`MaxQuantity`, §5.1).
pub const MAX_CRATE_QUANTITY: i32 = 100;

/// The store screen's tabs and their crates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Buy.
    Buy,
    /// Sell from the character's inventory.
    Sell,
    /// Sell from the submarine.
    SellSub,
}

impl Tab {
    /// The three tabs in screen order.
    pub const ALL: [Tab; 3] = [Tab::Buy, Tab::Sell, Tab::SellSub];

    /// Index in [`Tab::ALL`].
    pub fn index(self) -> usize {
        match self {
            Tab::Buy => 0,
            Tab::Sell => 1,
            Tab::SellSub => 2,
        }
    }
}

/// One crate entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrateLine {
    /// Item identifier.
    pub item: String,
    /// Quantity (≥ 1).
    pub quantity: i32,
}

/// One purchased line (§5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct PurchasedLine {
    /// Item identifier.
    pub item: String,
    /// Quantity.
    pub quantity: i32,
    /// Delivered to the buyer immediately.
    pub immediate: bool,
    /// Already delivered.
    pub delivered: bool,
    /// The buyer's identity hash (`character-info.md` §5.9; 0 = none).
    pub buyer: i32,
    /// The saved `item` element (unknown attributes are written back).
    pub saved: Option<CargoItem>,
}

/// One sold item (§6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoldItem {
    /// Item identifier.
    pub item: String,
    /// The sold entity.
    pub id: abyssal_sim::EntityId,
    /// Sold from the submarine (else from the inventory).
    pub from_sub: bool,
    /// It has left the world. On a client false until the server has sold
    /// it.
    pub removed: bool,
    /// The number of the player who sold it (0 alone).
    pub seller: u8,
}

/// A money change of the bank (round-flow §18.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoneyChange(pub i32);

/// What a confirmed purchase did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PurchaseOutcome {
    /// Bank changes in line order (negative).
    pub money: Vec<MoneyChange>,
    /// Lines to deliver now to the controlled character: (item, quantity,
    /// buyer).
    pub immediate: Vec<(String, i32, i32)>,
}

/// What a confirmed sale did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SellOutcome {
    /// Bank changes in line order (positive).
    pub money: Vec<MoneyChange>,
    /// Entities to remove from the game (single player).
    pub removed: Vec<abyssal_sim::EntityId>,
}

/// The crates of one store.
#[derive(Debug, Clone, Default, PartialEq)]
struct Crates {
    tabs: [Vec<CrateLine>; 3],
}

/// The trade state of a campaign.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trade {
    /// Purchased lines per store key, in store order.
    pub purchased: Vec<(String, Vec<PurchasedLine>)>,
    /// Sold items per store key (round only).
    pub sold: Vec<(String, Vec<SoldItem>)>,
    crates: Vec<(String, Crates)>,
    /// Bumped whenever crates, purchases or sales change (screen refresh,
    /// §9.7).
    pub revision: u64,
    /// The `cargo` element this was loaded from.
    cargo_source: Option<Cargo>,
    /// The last round-start delivery (the client shows its notification,
    /// §5.6 step 4; not saved).
    pub last_delivery: Option<abyssal_sim::sim::supplies::CargoDelivery>,
    /// Delivered items and their buyers, until the crew is there (§5.7;
    /// not saved).
    pub unclaimed: Vec<(abyssal_sim::EntityId, i32)>,
}

fn entry<'a, T: Default>(list: &'a mut Vec<(String, T)>, key: &str) -> &'a mut T {
    let p = match list.iter().position(|(k, _)| id_eq(k, key)) {
        Some(p) => p,
        None => {
            list.push((key.to_owned(), T::default()));
            list.len() - 1
        }
    };
    &mut list[p].1
}

impl Trade {
    /// The purchased items from the saved `cargo` element (§11): store key
    /// default `merchant` (applied by the reader), immediate lines count as
    /// delivered.
    pub fn from_cargo(cargo: &Cargo) -> Self {
        let mut t = Self {
            cargo_source: Some(cargo.clone()),
            ..Self::default()
        };
        for item in &cargo.items {
            entry(&mut t.purchased, &item.store_id).push(PurchasedLine {
                item: item.id.clone(),
                quantity: item.qty,
                immediate: item.deliver_immediately,
                delivered: item.deliver_immediately,
                buyer: item.buyer,
                saved: Some(item.clone()),
            });
        }
        t
    }

    /// The `cargo` element: purchased lines grouped by store in store
    /// order (§11).
    pub fn to_cargo(&self) -> Cargo {
        let mut cargo = self.cargo_source.clone().unwrap_or_default();
        cargo.items = self
            .purchased
            .iter()
            .flat_map(|(key, lines)| {
                lines.iter().map(move |l| {
                    let mut item = l.saved.clone().unwrap_or_default();
                    item.id = l.item.clone();
                    item.qty = l.quantity;
                    item.store_id = key.clone();
                    item.deliver_immediately = l.immediate;
                    item.buyer = l.buyer;
                    item
                })
            })
            .collect();
        cargo
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// A tab's crate of a store.
    pub fn crate_lines(&self, key: &str, tab: Tab) -> &[CrateLine] {
        self.crates
            .iter()
            .find(|(k, _)| id_eq(k, key))
            .map_or(&[], |(_, c)| c.tabs[tab.index()].as_slice())
    }

    /// A tab's crates of all stores that have anything in them.
    pub fn crates(&self, tab: Tab) -> impl Iterator<Item = (&str, &[CrateLine])> {
        self.crates
            .iter()
            .map(move |(key, c)| (key.as_str(), c.tabs[tab.index()].as_slice()))
            .filter(|(_, lines)| !lines.is_empty())
    }

    /// Replaces a tab's crates of all stores with what a server says
    /// (`net-campaign.md` §3.2).
    pub fn set_crates(&mut self, tab: Tab, crates: Vec<(String, Vec<CrateLine>)>) {
        for (_, c) in &mut self.crates {
            c.tabs[tab.index()].clear();
        }
        for (key, lines) in crates {
            entry(&mut self.crates, &key).tabs[tab.index()] = lines;
        }
        self.bump();
    }

    /// Replaces the purchases of all stores with what a server says.
    pub fn set_purchased(&mut self, purchased: Vec<(String, Vec<PurchasedLine>)>) {
        self.purchased = purchased;
        self.bump();
    }

    /// The crate quantity of an item.
    pub fn crate_quantity(&self, key: &str, tab: Tab, item: &str) -> i32 {
        self.crate_lines(key, tab)
            .iter()
            .find(|l| id_eq(&l.item, item))
            .map_or(0, |l| l.quantity)
    }

    /// The purchased quantity of an item at a store this round (all lines).
    pub fn purchased_quantity(&self, key: &str, item: &str) -> i32 {
        self.purchased
            .iter()
            .filter(|(k, _)| id_eq(k, key))
            .flat_map(|(_, lines)| lines.iter())
            .filter(|l| id_eq(&l.item, item))
            .map(|l| l.quantity)
            .sum()
    }

    /// The quantity of an item bought at a store this round with one way of
    /// delivery.
    pub fn bought(&self, key: &str, item: &str, immediate: bool) -> i32 {
        let store = self.purchased.iter().find(|(k, _)| id_eq(k, key));
        let lines = store.into_iter().flat_map(|(_, lines)| lines);
        lines
            .filter(|l| l.immediate == immediate && id_eq(&l.item, item))
            .map(|l| l.quantity)
            .sum()
    }

    /// The not-immediate purchased quantity (the owned count, §9.4).
    pub fn cargo_quantity(&self, key: &str, item: &str) -> i32 {
        self.purchased
            .iter()
            .filter(|(k, _)| id_eq(k, key))
            .flat_map(|(_, lines)| lines.iter())
            .filter(|l| !l.immediate && id_eq(&l.item, item))
            .map(|l| l.quantity)
            .sum()
    }

    /// Buy availability (§5.1): stock − purchases this round, ≥ 0.
    pub fn buy_availability(&self, stores: &LocationStores, key: &str, item: &str) -> i32 {
        let Some(store) = stores.get(key) else {
            return 0;
        };
        let Some(stock) = store.stock_of(item) else {
            return 0;
        };
        (stock.quantity - self.purchased_quantity(key, item)).max(0)
    }

    /// Changes a crate quantity by `delta` (§5.1, §6.4); `limit` is the
    /// buy availability or the number of matching sellable items. False
    /// when refused.
    pub fn change_crate(
        &mut self,
        key: &str,
        tab: Tab,
        item: &str,
        delta: i32,
        limit: i32,
    ) -> bool {
        let crates = entry(&mut self.crates, key);
        let lines = &mut crates.tabs[tab.index()];
        let current = lines
            .iter()
            .find(|l| id_eq(&l.item, item))
            .map_or(0, |l| l.quantity);
        if delta > 0 {
            if tab == Tab::Buy && current >= MAX_CRATE_QUANTITY {
                return false;
            }
            if current.saturating_add(delta) > limit {
                return false;
            }
        }
        match lines.iter().position(|l| id_eq(&l.item, item)) {
            Some(p) => {
                lines[p].quantity += delta;
                if lines[p].quantity < 1 {
                    lines.remove(p);
                }
            }
            None if delta > 0 => lines.push(CrateLine {
                item: item.to_owned(),
                quantity: delta,
            }),
            None => return false,
        }
        self.bump();
        true
    }

    /// Removes every entry of a tab's crate ("Clear all").
    pub fn clear_crate(&mut self, key: &str, tab: Tab) {
        if let Some((_, c)) = self.crates.iter_mut().find(|(k, _)| id_eq(k, key)) {
            c.tabs[tab.index()].clear();
        }
        self.bump();
    }

    /// Sell crate entries larger than what is available now are reduced
    /// (§6.2).
    pub fn clamp_sell_crate(&mut self, key: &str, tab: Tab, available: &dyn Fn(&str) -> i32) {
        let mut changed = false;
        if let Some((_, c)) = self.crates.iter_mut().find(|(k, _)| id_eq(k, key)) {
            let lines = &mut c.tabs[tab.index()];
            for l in lines.iter_mut() {
                let a = available(&l.item);
                if l.quantity > a {
                    l.quantity = a;
                    changed = true;
                }
            }
            lines.retain(|l| l.quantity >= 1);
        }
        if changed {
            self.bump();
        }
    }

    /// The crate total of a tab (§4.4) at the store's current prices.
    pub fn crate_total(
        &self,
        key: &str,
        tab: Tab,
        stores: &LocationStores,
        content: &StoreContent,
        pricing: &Pricing<'_>,
    ) -> i32 {
        let Some(store) = stores.get(key) else {
            return 0;
        };
        self.crate_lines(key, tab)
            .iter()
            .filter_map(|l| {
                let item = content.item(&l.item)?;
                let unit = match tab {
                    Tab::Buy => pricing.buy_price(store, item, true),
                    _ => pricing.sell_price(store, item, true),
                };
                Some(l.quantity.saturating_mul(unit))
            })
            .fold(0i32, i32::saturating_add)
    }

    /// Confirms the buy crate (§5.2 steps 1–2 and §5.3). `unlocked` says
    /// whether some crew character has the talent unlock of an item;
    /// `buyer` is the controlled character's identity hash (0 without one).
    /// Returns `None` when nothing happens (empty or unaffordable).
    #[allow(clippy::too_many_arguments)]
    pub fn purchase(
        &mut self,
        key: &str,
        stores: &mut LocationStores,
        view: &LocationView<'_>,
        content: &StoreContent,
        pricing: &Pricing<'_>,
        immediate: bool,
        buyer: i32,
        unlocked: &dyn Fn(&str) -> bool,
        bank: &mut i32,
    ) -> Option<PurchaseOutcome> {
        let lines = self.crate_lines(key, Tab::Buy);
        let priced = priced(key, lines, stores, view, content, pricing, unlocked);
        let total = { priced.iter() }
            .map(|(l, p)| l.quantity.saturating_mul(*p))
            .fold(0i32, i32::saturating_add);
        if priced.is_empty() || *bank < total {
            return None;
        }
        let (out, bought) = self.buy(key, priced, stores, immediate, buyer, bank);
        // Step 4: the bought quantities leave the crate.
        for line in bought {
            self.change_crate(key, Tab::Buy, &line.item, -line.quantity, i32::MAX);
        }
        self.bump();
        Some(out)
    }

    /// Buys goods without a crate, line by line as far as the money goes
    /// (`net-campaign.md` §4 step 6b).
    #[allow(clippy::too_many_arguments)]
    pub fn purchase_lines(
        &mut self,
        key: &str,
        lines: &[CrateLine],
        stores: &mut LocationStores,
        view: &LocationView<'_>,
        content: &StoreContent,
        pricing: &Pricing<'_>,
        immediate: bool,
        buyer: i32,
        unlocked: &dyn Fn(&str) -> bool,
        bank: &mut i32,
    ) -> PurchaseOutcome {
        let priced = priced(key, lines, stores, view, content, pricing, unlocked);
        let (out, bought) = self.buy(key, priced, stores, immediate, buyer, bank);
        if !bought.is_empty() {
            self.bump();
        }
        out
    }

    /// Buys lines at the given unit prices; returns what was bought.
    fn buy(
        &mut self,
        key: &str,
        priced: Vec<(CrateLine, i32)>,
        stores: &mut LocationStores,
        immediate: bool,
        buyer: i32,
        bank: &mut i32,
    ) -> (PurchaseOutcome, Vec<CrateLine>) {
        let mut out = PurchaseOutcome::default();
        let mut bought = Vec::new();
        for (line, unit) in priced {
            if line.quantity <= 0 {
                continue;
            }
            let value = line.quantity.saturating_mul(unit);
            if !pay(bank, value) {
                continue;
            }
            if value != 0 {
                out.money.push(MoneyChange(-value));
            }
            let list = entry(&mut self.purchased, key);
            match list
                .iter_mut()
                .find(|p| id_eq(&p.item, &line.item) && p.immediate == immediate)
            {
                Some(p) => p.quantity += line.quantity,
                None => list.push(PurchasedLine {
                    item: line.item.clone(),
                    quantity: line.quantity,
                    immediate,
                    delivered: immediate,
                    buyer,
                    saved: None,
                }),
            }
            if let Some(s) = stores.get_mut(key) {
                s.balance = s.balance.saturating_add(value);
            }
            if immediate {
                out.immediate
                    .push((line.item.clone(), line.quantity, buyer));
            }
            bought.push(line);
        }
        (out, bought)
    }

    /// Confirms a sell crate after the warning box (§6.4). `groups` are the
    /// tab's sellable items (§6.2/§6.3) in enumeration order.
    #[allow(clippy::too_many_arguments)]
    pub fn sell(
        &mut self,
        key: &str,
        tab: Tab,
        stores: &mut LocationStores,
        content: &StoreContent,
        pricing: &Pricing<'_>,
        groups: &[SellableGroup],
        bank: &mut i32,
    ) -> Option<SellOutcome> {
        if tab == Tab::Buy {
            return None;
        }
        let price_key = |item: &str| stores.get(key).map_or(key, |s| s.price_key(item));
        let lines: Vec<CrateLine> = self
            .crate_lines(key, tab)
            .iter()
            .filter(|l| {
                content
                    .item(&l.item)
                    .is_some_and(|i| i.price_info(price_key(&l.item)).is_some())
            })
            .cloned()
            .collect();
        let store = stores.get(key)?;
        let priced: Vec<(CrateLine, i32)> = lines
            .into_iter()
            .filter_map(|l| {
                let unit = pricing.sell_price(store, content.item(&l.item)?, true);
                Some((l, unit))
            })
            .collect();
        let total = priced
            .iter()
            .map(|(l, p)| l.quantity.saturating_mul(*p))
            .fold(0i32, i32::saturating_add);
        if priced.is_empty() || total > store.balance {
            return None;
        }
        let mut out = SellOutcome::default();
        for (line, unit) in priced {
            let value = line.quantity.saturating_mul(unit);
            let Some(store) = stores.get_mut(key) else {
                break;
            };
            // Re-checked per line, after earlier lines lowered the balance.
            if store.balance < value {
                continue;
            }
            let matches: Vec<abyssal_sim::EntityId> = groups
                .iter()
                .find(|g| id_eq(&g.item, &line.item))
                .map(|g| g.ids.clone())
                .unwrap_or_default();
            let count = usize::try_from(line.quantity.max(0))
                .unwrap_or(0)
                .min(matches.len());
            let sold = entry(&mut self.sold, key);
            for &id in &matches[..count] {
                sold.push(SoldItem {
                    item: line.item.clone(),
                    id,
                    from_sub: tab == Tab::SellSub,
                    removed: true,
                    seller: 0,
                });
                out.removed.push(id);
            }
            store.balance -= value;
            receive(bank, value);
            if value != 0 {
                out.money.push(MoneyChange(value));
            }
            if let Some((_, c)) = self.crates.iter_mut().find(|(k, _)| id_eq(k, key)) {
                c.tabs[tab.index()].retain(|l| !id_eq(&l.item, &line.item));
            }
        }
        self.bump();
        Some(out)
    }

    /// Sells chosen items one by one (`net-campaign.md` §4 step 6d); returns
    /// those that were sold.
    pub fn sell_items(
        &mut self,
        key: &str,
        items: Vec<SoldItem>,
        stores: &mut LocationStores,
        content: &StoreContent,
        pricing: &Pricing<'_>,
        bank: &mut i32,
    ) -> Vec<abyssal_sim::EntityId> {
        let Some(store) = stores.get_mut(key) else {
            return Vec::new();
        };
        // The prices are those before the first sale.
        let units: Vec<Option<i32>> = { items.iter() }
            .map(|i| {
                let item = content.item(&i.item)?;
                item.price_info(store.price_key(&i.item))?;
                Some(pricing.sell_price(store, item, true))
            })
            .collect();
        let mut out = Vec::new();
        for (item, unit) in items.into_iter().zip(units) {
            let Some(unit) = unit.filter(|u| *u <= store.balance) else {
                continue;
            };
            store.balance -= unit;
            receive(bank, unit);
            out.push(item.id);
            entry(&mut self.sold, key).push(item);
        }
        if !out.is_empty() {
            self.bump();
        }
        out
    }

    /// What was sold at a store this round.
    pub fn sold_at(&self, key: &str) -> &[SoldItem] {
        let of = self.sold.iter().find(|(k, _)| id_eq(k, key));
        of.map_or(&[], |(_, sold)| sold.as_slice())
    }

    /// The sales of a store from the given one on wait for the server: it
    /// removes the items, and picks those from the submarine.
    pub fn await_sales(&mut self, key: &str, from: usize, seller: u8) {
        let sold = entry(&mut self.sold, key);
        for sale in sold.iter_mut().skip(from) {
            sale.removed = false;
            sale.seller = seller;
            if sale.from_sub {
                sale.id = abyssal_sim::EntityId(0);
            }
        }
    }

    /// How many of an item were sold from the submarine without the server
    /// having chosen which.
    pub fn unnamed_sales(&self, item: &str) -> usize {
        let all = self.sold.iter().flat_map(|(_, sold)| sold);
        all.filter(|s| s.id.0 == 0 && !s.removed && id_eq(&s.item, item))
            .count()
    }

    /// Replaces the sales of all stores with what a server says.
    pub fn set_sold(&mut self, sold: Vec<(String, Vec<SoldItem>)>) {
        self.sold = sold;
        self.bump();
    }

    /// An entity was sold this round (§6.1 rule 4).
    pub fn is_sold(&self, id: abyssal_sim::EntityId) -> bool {
        self.sold.iter().any(|(_, s)| s.iter().any(|i| i.id == id))
    }

    /// The round-end stock update of the current location (§7.1) and the
    /// crate clearing (§7.2). `transition` = the round ends with a
    /// transition (or a single-player save-and-quit in a friendly outpost).
    pub fn end_round(
        &mut self,
        stores: &mut LocationStores,
        content: &StoreContent,
        transition: bool,
    ) {
        if transition {
            let sold: Vec<(String, Vec<String>)> = self
                .sold
                .iter()
                .map(|(k, s)| (k.clone(), s.iter().map(|i| i.item.clone()).collect()))
                .collect();
            let purchased: Vec<(String, Vec<(String, i32)>)> = self
                .purchased
                .iter()
                .map(|(k, l)| {
                    (
                        k.clone(),
                        l.iter().map(|p| (p.item.clone(), p.quantity)).collect(),
                    )
                })
                .collect();
            apply_round_trade(stores, content, &sold, &purchased);
            self.sold.clear();
        }
        self.crates.clear();
        self.bump();
    }

    /// The round-start delivery list (§5.6): every not-immediate line of
    /// every store, in store then line order, as (item, quantity, buyer);
    /// the purchased list is cleared.
    pub fn take_cargo(&mut self) -> Vec<(String, i32, i32)> {
        let out = self
            .purchased
            .iter()
            .flat_map(|(_, lines)| lines.iter())
            .filter(|l| !l.immediate && !l.delivered)
            .map(|l| (l.item.clone(), l.quantity, l.buyer))
            .collect();
        self.purchased.clear();
        self.bump();
        out
    }
}

/// The lines that can be bought here with their unit prices, before any
/// money moves (§5.2 step 1).
fn priced(
    key: &str,
    lines: &[CrateLine],
    stores: &LocationStores,
    view: &LocationView<'_>,
    content: &StoreContent,
    pricing: &Pricing<'_>,
    unlocked: &dyn Fn(&str) -> bool,
) -> Vec<(CrateLine, i32)> {
    let Some(store) = stores.get(key) else {
        return Vec::new();
    };
    { lines.iter() }
        .filter_map(|l| {
            let item = content.item(&l.item)?;
            let locked = { item.prices.default.as_ref() }.is_some_and(|d| d.requires_unlock);
            let open = can_buy(item, store.price_key(&l.item), view)
                && (!locked || unlocked(&item.identifier));
            open.then(|| (l.clone(), pricing.buy_price(store, item, true)))
        })
        .collect()
}

/// Paying (§8): a price of 0 always succeeds; otherwise the balance must
/// cover it.
fn pay(bank: &mut i32, price: i32) -> bool {
    if price == 0 {
        return true;
    }
    if *bank < price {
        return false;
    }
    *bank = (*bank - price).clamp(0, MAX_MONEY);
    true
}

/// Receiving money (§8), clamped like every wallet change.
fn receive(bank: &mut i32, amount: i32) {
    *bank = bank.saturating_add(amount).clamp(0, MAX_MONEY);
}
