// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Buying and selling at a store of the current location: what the trade state ([`Trade`]) needs of
//! the running round, who pays, who gets the goods, and what becomes of sold items. The same for one
//! player alone, for a server that serves a client's wish, and for a client's own copy.
//!
//! Rules: `docs/specs/store.md` §5, §6; `docs/specs/net-campaign.md` §4 step 6, §4.3.

use abyssal_core::collections::HashSet;
use abyssal_sim::sim::trade::TradeItem;
use abyssal_sim::{EntityId, EntityKind};

use super::campaign::factions;
use super::content::StoreContent;
use super::model::LocationStores;
use super::price::{CrewStats, Pricing};
use super::sellable::{
    ContainerFacts, EQUIPMENT_SLOTS, ItemFacts, ItemPlace, SellableGroup, sellable_groups,
};
use super::stock::LocationView;
use super::trade::{CrateLine, PurchaseOutcome, SellOutcome, Tab, Trade};
use super::{SoldItem, id_eq};
use crate::campaign::money;
use crate::campaign::round_state::CampaignRole;
use crate::home_harbor::outpost::money_spent;
use crate::round::{RoundContent, RoundView};

/// What the trade state asks for at the current location.
struct Terms<'a> {
    place: LocationView<'a>,
    pricing: Pricing<'a>,
    /// A talent of the crew opens the store for an item.
    unlocked: &'a dyn Fn(&str) -> bool,
}

/// Runs a transaction at the current location; `None` if there is none.
fn at_location<R>(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    f: impl FnOnce(&mut Trade, &mut LocationStores, &Terms<'_>) -> R,
) -> Option<R> {
    let sim = &*view.sim;
    let crew = CrewStats::of(sim);
    let members = sim.session_crew();
    let unlocked = |id: &str| {
        let item = stores.item(id);
        let open = |c: &EntityId| item.is_some_and(|i| sim.has_store_access(*c, &i.tags));
        members.iter().any(open)
    };
    let session = view.session.as_deref_mut()?;
    let current = session.map.current_location?;
    let factions = factions(session.campaign(), &content.map);
    let shop = session.settings().shop_price_multiplier;
    let loc = session.map.locations.get_mut(current)?;
    let settings = stores.settings_for(&loc.location_type).clone();
    let terms = Terms {
        place: LocationView {
            settings: &settings,
            type_keys: stores.keys_for(&loc.location_type),
            difficulty: loc.level.as_ref().map_or(0.0, |l| l.difficulty),
            faction: loc.faction.as_deref(),
            secondary_faction: loc.secondary_faction.as_deref(),
            steps_since_visited: loc.world_steps_since_visited,
            extra_specials: crew.extra_special_sales(),
            own_outpost: loc.outpost.as_ref().is_some_and(|o| o.player_owned),
        },
        pricing: Pricing {
            settings: &settings,
            factions: &factions,
            location_faction: loc.faction.as_deref(),
            shop_multiplier: shop,
            crew: &crew,
        },
        unlocked: &unlocked,
    };
    Some(f(&mut session.trade, &mut loc.stores, &terms))
}

fn buyer(view: &RoundView<'_>) -> i32 {
    money::acting(view)
        .and_then(|c| view.sim.character_info(c))
        .map_or(0, |i| i.identity_hash())
}

/// Buys what is in the store's crate for buying. `None` when nothing was bought.
pub fn purchase(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    key: &str,
    immediate: bool,
) -> Option<PurchaseOutcome> {
    let (buyer, mut purse) = (buyer(view), money::balance(view));
    let out = at_location(view, content, stores, |trade, records, terms| {
        trade.purchase(
            key,
            records,
            &terms.place,
            stores,
            &terms.pricing,
            immediate,
            buyer,
            terms.unlocked,
            &mut purse,
        )
    })??;
    settle(view, content, &out);
    Some(out)
}

/// Buys goods, each as far as the money goes; what is on the list already stays as it is.
pub fn purchase_lines(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    key: &str,
    lines: &[CrateLine],
    immediate: bool,
) -> PurchaseOutcome {
    let (buyer, mut purse) = (buyer(view), money::balance(view));
    let out = at_location(view, content, stores, |trade, records, terms| {
        trade.purchase_lines(
            key,
            lines,
            records,
            &terms.place,
            stores,
            &terms.pricing,
            immediate,
            buyer,
            terms.unlocked,
            &mut purse,
        )
    });
    let out = out.unwrap_or_default();
    settle(view, content, &out);
    out
}

/// The buyer pays, and what is wanted at once is handed over.
fn settle(view: &mut RoundView<'_>, content: &RoundContent, out: &PurchaseOutcome) {
    let price = out.money.iter().fold(0i32, |a, m| a.saturating_sub(m.0));
    if !money::spend(view, price) {
        tracing::error!("goods for {price} were bought without the money");
    }
    if let Some(session) = view.session.as_deref_mut() {
        for m in &out.money {
            money_spent(&mut session.map, &content.map, -m.0);
        }
    }
    // The server creates the goods; its clients hear of them as of all new items.
    if view.campaign.role == CampaignRole::Client {
        return;
    }
    let who = money::acting(view);
    let main = view.sim.player_subs().first().copied();
    for (item, quantity, _) in &out.immediate {
        match (who, main) {
            (Some(who), main) => {
                for id in view.sim.deliver_to_character(who, item, *quantity) {
                    view.sim.initialize_bought_card(id, who, main.unwrap_or(0));
                }
            }
            (None, Some(main)) => {
                tracing::error!("nobody is there to take \"{item}\": it goes to the submarine");
                view.sim.deliver_cargo(main, &[(item.clone(), *quantity)]);
            }
            (None, None) => tracing::error!("\"{item}\" was bought and cannot be delivered"),
        }
    }
}

/// The items of submarines that are not the crew's, as loaded: they are not sold (`store.md` §6.1
/// rule 2).
#[must_use]
pub fn foreign_items(view: &RoundView<'_>) -> HashSet<EntityId> {
    let player = view.sim.player_subs();
    let foreign = view.records.submarines.iter().enumerate();
    foreign
        .filter(|(i, _)| !player.contains(i))
        .flat_map(|(_, s)| s.entities.iter())
        .filter(|e| matches!(e.kind, EntityKind::Item(_)))
        .map(|e| e.id)
        .collect()
}

/// The facts of the sell rules for the items of a sell tab: what `who` carries, or what lies in the
/// submarines `subs`.
fn facts(
    items: &[TradeItem],
    from_sub: bool,
    who: Option<EntityId>,
    subs: &[usize],
    foreign: &HashSet<EntityId>,
) -> Vec<ItemFacts> {
    let place = |t: &TradeItem| {
        if from_sub {
            let ours = t.sub.is_some_and(|s| subs.contains(&s));
            (t.character.is_none() && ours).then_some(ItemPlace::Sub {
                attached: t.attached,
                connected_wire: t.connected_wire,
                interactable: t.interactable,
            })
        } else {
            (t.character.is_some() && t.character == who).then(|| ItemPlace::Character {
                slots: t.slots,
                allowed: t.allowed_slots.clone(),
            })
        }
    };
    let facts = items.iter().filter_map(|t| {
        Some(ItemFacts {
            place: place(t)?,
            id: t.id,
            item: t.prefab.clone(),
            condition_percent: t.condition_percent,
            disallow_selling: false,
            spawned_in_non_player: foreign.contains(&t.id) || t.placed_non_player,
            allow_selling_spawned: false,
            containers: { t.containers.iter() }
                .map(|c| ContainerFacts {
                    draws_inventory: c.draws_inventory,
                    accessible: c.accessible,
                    dont_sell: c.dont_sell,
                    interactable: c.interactable,
                    in_equipment_slot: c.character_slots & EQUIPMENT_SLOTS != 0,
                })
                .collect(),
            contents: t.contents.clone(),
            removes_contents_on_deconstruct: t.removes_contents_on_deconstruct,
        })
    });
    facts.collect()
}

/// What the acting player can sell from their pockets or from the submarine. `items`: a scan of all
/// items ([`abyssal_sim::Simulation::trade_items`]).
#[must_use]
pub fn sellable(
    view: &RoundView<'_>,
    stores: &StoreContent,
    items: &[TradeItem],
    foreign: &HashSet<EntityId>,
    from_sub: bool,
) -> Vec<SellableGroup> {
    let Some(trade) = view.session.as_deref().map(|s| &s.trade) else {
        return Vec::new();
    };
    let subs = view.sim.player_subs();
    let facts = facts(items, from_sub, money::acting(view), &subs, foreign);
    let sold = |id| trade.is_sold(id);
    let mut groups = sellable_groups(&facts, from_sub, stores, &sold, false);
    if from_sub {
        // The server has yet to choose the items of these sales.
        for group in &mut groups {
            let open = trade.unnamed_sales(&group.item);
            group.ids.truncate(group.ids.len().saturating_sub(open));
        }
        groups.retain(|g| !g.ids.is_empty());
    }
    groups
}

/// Sells what is in one of the crates for selling; `groups` from [`sellable`]. `None` when nothing
/// was sold.
pub fn sell(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    key: &str,
    tab: Tab,
    groups: &[SellableGroup],
) -> Option<SellOutcome> {
    let mut earned = 0;
    let seller = view.campaign.actor.map_or(0, |a| a.number);
    let waits = view.campaign.role == CampaignRole::Client;
    let out = at_location(view, content, stores, |trade, records, terms| {
        let before = trade.sold_at(key).len();
        let out = trade.sell(
            key,
            tab,
            records,
            stores,
            &terms.pricing,
            groups,
            &mut earned,
        );
        if waits {
            trade.await_sales(key, before, seller);
        }
        out
    })??;
    if !waits {
        for id in &out.removed {
            view.sim.remove_item(*id);
        }
    }
    money::earn(view, earned);
    Some(out)
}

/// An item somebody wants to sell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// Its prefab.
    pub item: String,
    /// Which one; `None` lets the server choose one in the submarine.
    pub id: Option<EntityId>,
    /// It lies in the submarine.
    pub from_sub: bool,
}

/// Sells items one by one, each if it can be sold and the store has the money. Returns how many were
/// sold.
pub fn sell_offered(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    key: &str,
    offered: &[Offered],
) -> usize {
    let items = view.sim.trade_items();
    let foreign = foreign_items(view);
    let mut groups =
        [false, true].map(|from_sub| sellable(view, stores, &items, &foreign, from_sub));
    let mut chosen: Vec<SoldItem> = Vec::new();
    let seller = view.campaign.actor.map_or(0, |a| a.number);
    for o in offered {
        let group = groups[usize::from(o.from_sub)]
            .iter_mut()
            .find(|g| id_eq(&g.item, &o.item));
        let Some(group) = group else {
            continue;
        };
        let at = match o.id {
            Some(id) => group.ids.iter().position(|i| *i == id),
            None => (!group.ids.is_empty()).then_some(0),
        };
        if let Some(at) = at {
            chosen.push(SoldItem {
                item: group.item.clone(),
                id: group.ids.remove(at),
                from_sub: o.from_sub,
                removed: true,
                seller,
            });
        }
    }
    let mut earned = 0;
    let sold = at_location(view, content, stores, |trade, records, terms| {
        trade.sell_items(key, chosen, records, stores, &terms.pricing, &mut earned)
    });
    let sold = sold.unwrap_or_default();
    for id in &sold {
        view.sim.remove_item(*id);
    }
    money::earn(view, earned);
    sold.len()
}
