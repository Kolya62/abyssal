// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Catalogs in a campaign: getting one from the builder window, and buying
//! furniture and devices from it.
//!
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §1, §4.

use abyssal_content::home_harbor::Catalog;
use abyssal_content::home_harbor::catalogs::{FurnishingCatalog, Offer};
use abyssal_content::prefabs::upgrades::ResourceCost;
use abyssal_core::collections::HashMap;
use abyssal_sim::outpost::GeneratedOutpost;
use abyssal_sim::sim::misc_items::furnishing::Furnished;
use abyssal_sim::{EntityId, Simulation};

use super::shop::{Refusal, knows};
use crate::campaign::round_state::{Message, RoundNotice};
use crate::round::{RoundContent, RoundView};
use crate::services::{self, refit};

/// The part that makes an item a terminal of the outpost's management.
const TERMINAL: &str = "outpostmanagementcomponent";

/// Whether something from a catalog can be bought now.
pub fn can_buy(view: &RoundView<'_>, content: &RoundContent, offer: &Offer) -> Result<(), Refusal> {
    if !knows(view, content, &offer.technology) {
        Err(Refusal::Research)
    } else if view.session.is_some() && services::balance(view) < offer.price {
        Err(Refusal::Money)
    } else if materials(view, content, offer).is_none() {
        Err(Refusal::Materials)
    } else {
        Ok(())
    }
}

/// The items the crew would hand over.
fn materials(view: &RoundView<'_>, content: &RoundContent, offer: &Offer) -> Option<Vec<EntityId>> {
    if offer.costs.is_empty() {
        return Some(Vec::new());
    }
    view.sim.controlled()?;
    let have = refit::materials(view);
    refit::payment_for(&content.prefabs, offer.costs.iter(), &have)
}

/// Buys something from the catalog item `catalog`: the player gets a
/// blueprint of it.
pub fn buy(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    catalog: EntityId,
    offer: usize,
) -> Result<EntityId, Refusal> {
    let c = view.sim.catalog(catalog).ok_or(Refusal::NotOffered)?;
    let wanted = c.offers.get(offer).ok_or(Refusal::NotOffered)?;
    let me = view.sim.controlled().ok_or(Refusal::NotOffered)?;
    can_buy(view, content, wanted)?;
    let parts = materials(view, content, wanted).ok_or(Refusal::Materials)?;
    if view.session.is_some() && !services::pay(view, content, wanted.price) {
        return Err(Refusal::Money);
    }
    for id in parts {
        view.sim.remove_item(id);
    }
    let new = view.sim.give_blueprint(me, catalog, offer);
    let text = content.texts.lookup("catalog.purchasemessage");
    let notice = Message {
        header: String::new(),
        text: text.unwrap_or_default(),
    };
    view.campaign.notices.push(RoundNotice::Message(notice));
    new.ok_or(Refusal::NotOffered)
}

/// Why a catalog cannot be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locked {
    /// A technology is missing.
    Research,
    /// The outpost has no terminal for its management.
    NoTerminal,
    /// The hands are full of something that cannot be put away, or the
    /// inventory is full.
    HandsFull,
    /// Nobody is there to take it.
    NoOne,
}

/// Whether the player can have a catalog now.
pub fn locked(view: &RoundView<'_>, content: &RoundContent, catalog: &Catalog) -> Option<Locked> {
    if !knows(view, content, &catalog.technology) {
        return Some(Locked::Research);
    }
    if catalog.requires_management && !has_terminal(view, content) {
        return Some(Locked::NoTerminal);
    }
    let me = view.sim.controlled();
    let alive = |me: &EntityId| view.sim.character_brief(*me).is_some_and(|c| c.alive);
    let Some(me) = me.filter(alive) else {
        return Some(Locked::NoOne);
    };
    let free = view.sim.has_hands_for(me, &catalog.item);
    (!free).then_some(Locked::HandsFull)
}

/// Something in the outpost, or in a submarine docked to it, can be used to
/// manage it.
fn has_terminal(view: &RoundView<'_>, content: &RoundContent) -> bool {
    let Some(sub) = view.level.start_outpost else {
        return false;
    };
    let is = |prefab: &str| {
        let p = content.prefabs.item(prefab);
        let p = p.and_then(|i| content.prefabs.items.get(i));
        p.is_some_and(|p| {
            let mut all = p.components.iter();
            all.any(|c| c.name.eq_ignore_ascii_case(TERMINAL))
        })
    };
    let near = view.sim.connected_submarines(sub);
    let items = view.sim.trade_items();
    let mut items = items
        .iter()
        .filter(|t| t.sub.is_some_and(|s| near.contains(&s)));
    items.any(|t| is(&t.prefab))
}

/// Gives the player a catalog into the hands; one they carry already is
/// taken into the hands.
pub fn get(view: &mut RoundView<'_>, content: &RoundContent, catalog: &Catalog) -> bool {
    if locked(view, content, catalog).is_some() {
        return false;
    }
    let Some(me) = view.sim.controlled() else {
        return false;
    };
    let item = view.sim.item_in_slots(me, &catalog.item);
    let item = item.or_else(|| view.sim.spawn_item_in_inventory(me, &catalog.item));
    item.is_some_and(|i| view.sim.hold_item(me, i))
}

/// Tells the simulation about the level: catalogs are for one outpost, and
/// some things may be there only so often in each module.
pub(crate) fn arrive(
    sim: &mut Simulation,
    seed: &str,
    outposts: &[GeneratedOutpost],
    outpost_level: bool,
) {
    sim.set_furnishing_level(seed, outpost_level);
    // Hallways count as modules of their own.
    let mut next = 0;
    for o in outposts {
        for (m, ids) in o.modules.iter().zip(&o.record_entities) {
            let (own, hallway) = ids.split_at(m.entities.min(ids.len()));
            for (k, part) in [own, hallway].into_iter().enumerate() {
                sim.set_modules(part.iter().map(|id| (*id, next + k)));
            }
            next += 2;
        }
    }
}

/// What the crew has for something a catalog offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Stand {
    /// The technology is known.
    pub known: bool,
    /// There is money enough.
    pub affordable: bool,
    /// How many of each material there are.
    pub has: Vec<i32>,
    /// How many there are of it here.
    pub here: Option<Furnished>,
}

/// [`Stand`] of everything a catalog offers.
pub fn stand(view: &RoundView<'_>, content: &RoundContent, c: &FurnishingCatalog) -> Vec<Stand> {
    let me = view.sim.controlled();
    let mut have: HashMap<String, i32> = HashMap::default();
    if me.is_some() {
        for t in refit::materials(view) {
            *have.entry(t.prefab).or_default() += 1;
        }
    }
    let here = me.map_or_else(Vec::new, |me| view.sim.furnished(me, c));
    let money = view.session.is_some().then(|| services::balance(view));
    let of = |cost: &ResourceCost| -> i32 {
        let all = have.iter();
        all.filter(|(item, _)| refit::is_material(&content.prefabs, cost, item))
            .map(|(_, n)| n)
            .sum()
    };
    let offers = c.offers.iter().enumerate();
    offers
        .map(|(k, o)| Stand {
            known: knows(view, content, &o.technology),
            affordable: money.is_none_or(|m| m >= o.price),
            has: o.costs.iter().map(of).collect(),
            here: here.get(k).copied(),
        })
        .collect()
}
