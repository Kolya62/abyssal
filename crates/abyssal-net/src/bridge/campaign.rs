// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's session and the parts of it that go over the wire: what a server tells of its
//! campaign, what has changed since it looked last, and how a client takes it over.
//!
//! Rules: `docs/specs/net-campaign.md` §2, §3; ADR 0034 §2.

use abyssal_formats::save::session::{OwnedSub, PendingUpgrade};
use abyssal_sim::EntityId;
use abyssal_world::campaign::reputation;
use abyssal_world::campaign::transition::{
    clear_selection, select_from, select_location, select_random, set_location,
};
use abyssal_world::map::follow::{Offer, follow_missions};
use abyssal_world::map::selection::choose_missions;
use abyssal_world::round::RoundContent;
use abyssal_world::services::refit::{self, swaps};
use abyssal_world::session::GameSession;
use abyssal_world::store::{CrateLine, PurchasedLine, SoldItem, Tab};

use crate::campaign::flags::{CampaignFlag, FlagSet, UpdateIds};
use crate::campaign::trade::{
    PurchaseLine, Quantity, SoldLine, StoreBalance, StoreBalances, StoreGoods, StoreLines,
};
use crate::campaign::update::{
    CampaignUpdate, GoodsState, MapState, MissionOffer, Numbered, OwnedSubs, PaidRepairs,
    RefitState, Standing, Standings, SwapLine, UpgradeLine,
};
use crate::campaign::{CampaignRequest, Place};

/// Everything all clients are told alike, as it is at one moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampaignParts {
    /// Paid repairs.
    pub repairs: PaidRepairs,
    /// The map.
    pub map: MapState,
    /// The crew's submarines.
    pub owned_subs: OwnedSubs,
    /// Upgrades and exchanged items.
    pub refit: RefitState,
    /// Crates for buying.
    pub buy_crate: GoodsState<PurchaseLine>,
    /// Crates for selling from the submarine.
    pub sub_sell_crate: GoodsState<PurchaseLine>,
    /// What was bought.
    pub purchases: GoodsState<PurchaseLine>,
    /// What was sold.
    pub sales: GoodsState<SoldLine>,
    /// Reputation.
    pub standings: Standings,
}

fn short(n: usize) -> Option<u16> {
    u16::try_from(n).ok()
}

impl CampaignParts {
    /// The parts of a campaign between two rounds. `subs` are the names in the server's list of
    /// submarines, in its order.
    #[must_use]
    pub fn of(session: &GameSession, content: &RoundContent, subs: &[&str]) -> Self {
        let balances = balances(session);
        let goods = |lines| GoodsState {
            lines: StoreLines(lines),
            balances: balances.clone(),
        };
        let crates = |tab| {
            let lines = session.trade.crates(tab).map(|(store, lines)| StoreGoods {
                store: store.to_owned(),
                lines: lines
                    .iter()
                    .map(|l| line(&l.item, l.quantity, false))
                    .collect(),
            });
            goods(lines.collect())
        };
        let purchased = session.trade.purchased.iter();
        let purchases = purchased
            .filter(|(_, lines)| !lines.is_empty())
            .map(|(store, lines)| StoreGoods {
                store: store.clone(),
                lines: lines
                    .iter()
                    .map(|l| line(&l.item, l.quantity, l.immediate))
                    .collect(),
            });
        Self {
            repairs: repairs(session),
            map: map_state(session, &balances),
            owned_subs: owned_subs(session, subs),
            refit: RefitState {
                upgrades: upgrades(session),
                swaps: orders(session),
            },
            buy_crate: crates(Tab::Buy),
            sub_sell_crate: crates(Tab::SellSub),
            purchases: goods(purchases.collect()),
            sales: GoodsState {
                lines: sales(session),
                balances: balances.clone(),
            },
            standings: standings(session, content),
        }
    }

    /// The parts that are not as they were. The stores' money alone is no change: it is told
    /// together with one.
    #[must_use]
    pub fn changed_since(&self, before: &Self) -> FlagSet {
        use CampaignFlag as F;
        let same_map = MapState {
            balances: before.map.balances.clone(),
            ..self.map.clone()
        } == before.map;
        // The crates for selling from the submarine never count: every player has their own.
        [
            (F::Repairs, self.repairs != before.repairs),
            (F::Map, !same_map),
            (F::OwnedSubs, self.owned_subs != before.owned_subs),
            (F::Upgrades, self.refit != before.refit),
            (F::BuyCrate, self.buy_crate.lines != before.buy_crate.lines),
            (F::Purchases, self.purchases.lines != before.purchases.lines),
            (F::Sales, self.sales.lines != before.sales.lines),
            (F::Reputation, self.standings != before.standings),
        ]
        .into_iter()
        .filter_map(|(flag, changed)| changed.then_some(flag))
        .collect()
    }
}

fn line(item: &str, quantity: i32, immediate: bool) -> PurchaseLine {
    PurchaseLine {
        item: item.to_owned(),
        immediate,
        quantity: Quantity(quantity.clamp(0, 100)),
    }
}

fn repairs(session: &GameSession) -> PaidRepairs {
    session
        .campaign()
        .map(|c| PaidRepairs {
            hull: c.purchased_hull_repairs,
            items: c.purchased_item_repairs,
            shuttles: c.purchased_lost_shuttles,
        })
        .unwrap_or_default()
}

fn balances(session: &GameSession) -> StoreBalances {
    let map = &session.map;
    let here = map.current_location.and_then(|l| map.locations.get(l));
    let stores = here.and_then(|l| l.stores.records.as_deref());
    let all = stores.unwrap_or_default().iter().map(|s| StoreBalance {
        store: s.key.clone(),
        // Matches original behaviour: cut to 16 bits.
        balance: s.balance as u16,
    });
    StoreBalances(all.collect())
}

fn map_state(session: &GameSession, balances: &StoreBalances) -> MapState {
    let map = &session.map;
    let mut state = MapState {
        current: Place(map.current_location.and_then(short)),
        selected: Place(map.selected_location.and_then(short)),
        balances: balances.clone(),
        ..MapState::default()
    };
    let here = map.current_location.and_then(|l| map.locations.get(l));
    for mission in here.into_iter().flat_map(|l| l.missions.available()) {
        let connection = here.filter(|_| !mission.in_location()).and_then(|l| {
            let leads_there = |c: &usize| {
                let c = map.connections.get(*c);
                c.is_some_and(|c| c.locations.contains(&mission.locations[1]))
            };
            let at = l.connections.iter().position(leads_there)?;
            u8::try_from(at).ok()
        });
        if mission.selected
            && let Ok(number) = u8::try_from(state.missions.len())
        {
            state.chosen.push(number);
        }
        state.missions.push(MissionOffer {
            mission: mission.prefab.identifier.clone(),
            connection,
        });
    }
    state
}

fn owned_subs(session: &GameSession, subs: &[&str]) -> OwnedSubs {
    let owned = &session.archive.session.owned_submarines;
    let has = |name: &str| owned.iter().any(|o| o.name == name);
    let numbers = subs.iter().enumerate().filter(|(_, name)| has(name));
    OwnedSubs(numbers.filter_map(|(i, _)| short(i)).collect())
}

fn upgrades(session: &GameSession) -> Vec<UpgradeLine> {
    let pending = session.campaign().map(|c| c.upgrades.pending.as_slice());
    let pending = pending.unwrap_or_default().iter();
    pending
        .map(|u| UpgradeLine {
            upgrade: u.prefab.clone(),
            category: u.category.clone(),
            level: u.level.clamp(0, 255) as u8,
        })
        .collect()
}

/// The items that will be exchanged: those of the running round.
fn orders(session: &GameSession) -> Vec<SwapLine> {
    { swaps::orders(&session.services.refit) }
        .map(|(item, replacement)| SwapLine {
            item: item.0,
            replacement: replacement.to_owned(),
        })
        .collect()
}

/// What was sold in the running round.
fn sales(session: &GameSession) -> StoreLines<SoldLine> {
    let sold = session.trade.sold.iter();
    let stores = sold.filter(|(_, lines)| !lines.is_empty());
    let goods = stores.map(|(store, lines)| StoreGoods {
        store: store.clone(),
        lines: lines
            .iter()
            .map(|s| SoldLine {
                item: s.item.clone(),
                entity: s.id.0,
                removed: s.removed,
                seller: s.seller,
                origin: if s.from_sub {
                    SoldLine::FROM_SUB
                } else {
                    SoldLine::FROM_POCKETS
                },
            })
            .collect(),
    });
    StoreLines(goods.collect())
}

fn standings(session: &GameSession, content: &RoundContent) -> Standings {
    let Some(campaign) = session.campaign() else {
        return Standings::default();
    };
    let all = content.map.factions.iter().map(|f| Standing {
        faction: f.identifier.clone(),
        reputation: reputation::value(campaign, f),
    });
    Standings(all.collect())
}

/// What a server has told of its campaign last, and the numbers of it.
#[derive(Debug, Clone)]
pub struct CampaignWatch {
    parts: CampaignParts,
    ids: UpdateIds,
}

impl CampaignWatch {
    /// Starts with what is true now. Every client has to be told all of it: their numbers begin
    /// at 0.
    #[must_use]
    pub fn new(parts: CampaignParts) -> Self {
        Self {
            parts,
            ids: UpdateIds::all_at(1),
        }
    }

    /// The numbers.
    #[must_use]
    pub fn ids(&self) -> &UpdateIds {
        &self.ids
    }

    /// The numbers, for changes that are no change of a state (§2, the column on the right).
    pub fn ids_mut(&mut self) -> &mut UpdateIds {
        &mut self.ids
    }

    /// Looks again: what has changed gets a new number.
    pub fn look(&mut self, parts: CampaignParts) {
        for flag in parts.changed_since(&self.parts).iter() {
            self.ids.bump(flag);
        }
        self.parts = parts;
    }

    /// Puts the parts a client with these numbers does not have into the block. The character is
    /// not among them, because everybody has their own.
    pub fn fill(&self, update: &mut CampaignUpdate, known: &UpdateIds) {
        use CampaignFlag as F;
        let newer = self.ids.newer_than(known);
        let p = &self.parts;
        update.repairs = self.part(newer, F::Repairs, &p.repairs);
        update.map = self.part(newer, F::Map, &p.map);
        update.owned_subs = self.part(newer, F::OwnedSubs, &p.owned_subs);
        update.refit = self.part(newer, F::Upgrades, &p.refit);
        update.buy_crate = self.part(newer, F::BuyCrate, &p.buy_crate);
        update.sub_sell_crate = self.part(newer, F::SubSellCrate, &p.sub_sell_crate);
        update.purchases = self.part(newer, F::Purchases, &p.purchases);
        update.sales = self.part(newer, F::Sales, &p.sales);
        update.standings = self.part(newer, F::Reputation, &p.standings);
    }

    fn part<T: Clone>(&self, newer: FlagSet, flag: CampaignFlag, state: &T) -> Option<Numbered<T>> {
        newer.has(flag).then(|| Numbered {
            id: self.ids.get(flag),
            state: state.clone(),
        })
    }
}

// ---- what a client wants ----

/// Where a player wants to go and which missions to take: changes of these are told to the server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Route {
    /// The selected location.
    pub selected: Place,
    /// The numbers of the chosen missions.
    pub chosen: Vec<u8>,
}

/// The route in a copy of the campaign.
#[must_use]
pub fn route_of(session: &GameSession) -> Route {
    let state = map_state(session, &StoreBalances::default());
    Route {
        selected: state.selected,
        chosen: state.chosen,
    }
}

/// Everything a client says when it wants something: how its copy of the campaign is now, and which
/// levels of upgrades it has just bought.
#[must_use]
pub fn request_of(
    session: &GameSession,
    content: &RoundContent,
    ordered: &[refit::Offer],
) -> CampaignRequest {
    let parts = CampaignParts::of(session, content, &[]);
    let level = |offer: &refit::Offer| {
        let (upgrade, category) = refit::names_of(content, *offer)?;
        Some(UpgradeLine {
            upgrade,
            category,
            level: 1,
        })
    };
    CampaignRequest {
        current: parts.map.current,
        selected: parts.map.selected,
        teleport: Place(None),
        chosen: parts.map.chosen,
        repairs: parts.repairs,
        buy_crate: parts.buy_crate.lines,
        sub_sell_crate: parts.sub_sell_crate.lines,
        purchases: parts.purchases.lines,
        sales: parts.sales.lines,
        refit: RefitState {
            upgrades: ordered.iter().filter_map(level).collect(),
            swaps: parts.refit.swaps,
        },
    }
}

/// Chooses a route on the server's map, as far as the map allows. `far` is where the crew stands, if
/// that is not the current location: at the far end of a level without an outpost.
/// `missions`: how many missions may lead to one place.
pub fn choose_route(session: &mut GameSession, route: &Route, far: Option<usize>, missions: usize) {
    let selected = route.selected.0.map(usize::from);
    let map = &mut session.map;
    if selected != map.selected_location {
        let from = far.or(map.current_location);
        let way = { selected.zip(from) }.and_then(|(to, from)| map.connection_between(from, to));
        let open = |c: usize| map.connections.get(c).is_some_and(|c| !c.locked);
        match (selected, from, way.filter(|&c| open(c))) {
            (Some(to), Some(from), Some(_)) => select_from(map, from, to),
            (None, ..) => select_random(map, &mut session.unsynced),
            _ => tracing::warn!("there is no way to the location {selected:?}"),
        }
    }
    if session.map.selected_connection.is_some() {
        let chosen: Vec<usize> = route.chosen.iter().map(|&n| usize::from(n)).collect();
        choose_missions(&mut session.map, &chosen, missions);
    }
}

// ---- a client takes it over ----

/// The paid repairs.
pub fn apply_repairs(session: &mut GameSession, paid: &PaidRepairs) {
    if let Some(c) = session.campaign_mut() {
        c.purchased_hull_repairs = paid.hull;
        c.purchased_item_repairs = paid.items;
        c.purchased_lost_shuttles = paid.shuttles;
    }
}

/// Where the crew is, where it wants to go, and the missions.
pub fn apply_map(session: &mut GameSession, content: &RoundContent, state: &MapState) {
    let map = &mut session.map;
    let count = map.locations.len();
    let place = |p: Place| p.0.map(usize::from);
    let unknown = |p: Place| place(p).is_some_and(|l| l >= count);
    if unknown(state.current) || unknown(state.selected) {
        tracing::error!("the server's map has more places: {state:?}");
        return;
    }
    if place(state.current) != map.current_location {
        set_location(map, place(state.current));
    }
    match place(state.selected) {
        Some(l) if map.selected_location != Some(l) => select_location(map, l),
        Some(_) => {}
        None => clear_selection(map),
    }
    let offers: Vec<Offer> = state
        .missions
        .iter()
        .map(|m| Offer {
            mission: m.mission.clone(),
            connection: m.connection.map(usize::from),
        })
        .collect();
    let chosen: Vec<usize> = state.chosen.iter().map(|&n| usize::from(n)).collect();
    follow_missions(map, &content.map, &offers, &chosen);
    apply_balances(session, &state.balances);
}

fn apply_balances(session: &mut GameSession, balances: &StoreBalances) {
    let map = &mut session.map;
    let here = map.current_location.and_then(|l| map.locations.get_mut(l));
    let Some(stores) = here.and_then(|l| l.stores.records.as_mut()) else {
        return;
    };
    for b in &balances.0 {
        if let Some(s) = stores
            .iter_mut()
            .find(|s| s.key.eq_ignore_ascii_case(&b.store))
        {
            s.balance = i32::from(b.balance);
        }
    }
}

/// The crew's submarines. `subs` are the names in the server's list.
pub fn apply_owned_subs(session: &mut GameSession, owned: &OwnedSubs, subs: &[&str]) {
    let list = &mut session.archive.session.owned_submarines;
    for &number in &owned.0 {
        let Some(name) = subs.get(usize::from(number)) else {
            tracing::error!("the crew owns submarine {number}, which the server has not listed");
            continue;
        };
        if !list.iter().any(|o| o.name == *name) {
            list.push(OwnedSub {
                name: (*name).to_owned(),
                ..OwnedSub::default()
            });
        }
    }
}

/// The upgrades that will be made and the items that will be exchanged. The latter are items of the
/// round; between rounds nobody knows them.
pub fn apply_refit(session: &mut GameSession, content: &RoundContent, refit: &RefitState) {
    let orders: Vec<(EntityId, String)> = { refit.swaps.iter() }
        .map(|s| (EntityId(s.item), s.replacement.clone()))
        .collect();
    let known = &mut session.services.refit;
    known.awaits = false;
    swaps::follow(known, content, &orders);
    let Some(c) = session.campaign_mut() else {
        return;
    };
    let old = std::mem::take(&mut c.upgrades.pending);
    let upgrades = refit.upgrades.iter().map(|u| {
        let known = old.iter().find(|p| {
            p.prefab.eq_ignore_ascii_case(&u.upgrade)
                && p.category.eq_ignore_ascii_case(&u.category)
        });
        PendingUpgrade {
            category: u.category.clone(),
            prefab: u.upgrade.clone(),
            level: i32::from(u.level),
            ..known.cloned().unwrap_or_default()
        }
    });
    c.upgrades.pending = upgrades.collect();
}

/// The crates of a tab.
pub fn apply_crates(session: &mut GameSession, tab: Tab, goods: &GoodsState<PurchaseLine>) {
    let crates = goods.lines.0.iter().map(|s| {
        let lines = s.lines.iter().map(|l| CrateLine {
            item: l.item.clone(),
            quantity: l.quantity.0,
        });
        (s.store.clone(), lines.filter(|l| l.quantity > 0).collect())
    });
    let crates = crates.collect();
    session.trade.set_crates(tab, crates);
    apply_balances(session, &goods.balances);
}

/// What was bought.
pub fn apply_purchases(session: &mut GameSession, goods: &GoodsState<PurchaseLine>) {
    let purchased = goods.lines.0.iter().map(|s| {
        let lines = s.lines.iter().map(|l| PurchasedLine {
            item: l.item.clone(),
            quantity: l.quantity.0,
            immediate: l.immediate,
            // The server hands it over, and to whom is its business.
            delivered: l.immediate,
            buyer: 0,
            saved: None,
        });
        (s.store.clone(), lines.collect())
    });
    let purchased = purchased.collect();
    session.trade.set_purchased(purchased);
    apply_balances(session, &goods.balances);
}

/// What was sold.
pub fn apply_sales(session: &mut GameSession, goods: &GoodsState<SoldLine>) {
    let sold = goods.lines.0.iter().map(|s| {
        let lines = s.lines.iter().map(|l| SoldItem {
            item: l.item.clone(),
            id: EntityId(l.entity),
            from_sub: l.origin != SoldLine::FROM_POCKETS,
            removed: l.removed,
            seller: l.seller,
        });
        (s.store.clone(), lines.collect())
    });
    let sold = sold.collect();
    session.trade.set_sold(sold);
    apply_balances(session, &goods.balances);
}

/// The reputation with every faction.
pub fn apply_standings(session: &mut GameSession, content: &RoundContent, standings: &Standings) {
    let Some(campaign) = session.campaign_mut() else {
        return;
    };
    for s in &standings.0 {
        let known = |f: &&_| {
            let f: &abyssal_world::map::content::FactionDef = f;
            f.identifier.eq_ignore_ascii_case(&s.faction)
        };
        match content.map.factions.iter().find(known) {
            Some(f) => {
                reputation::set(campaign, f, s.reputation);
            }
            None => tracing::error!("the reputation with {:?}, which is unknown", s.faction),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crate_of(quantity: i32) -> GoodsState<PurchaseLine> {
        GoodsState {
            lines: StoreLines(vec![StoreGoods {
                store: "merchant".to_owned(),
                lines: vec![line("tank", quantity, false)],
            }]),
            balances: StoreBalances::default(),
        }
    }

    #[test]
    fn only_what_has_changed_is_told_and_only_once() {
        let mut watch = CampaignWatch::new(CampaignParts::default());
        let told = |watch: &CampaignWatch, known: &UpdateIds| {
            let mut update = CampaignUpdate::default();
            watch.fill(&mut update, known);
            update.parts().iter().collect::<Vec<_>>()
        };
        let nothing = UpdateIds::default();
        // All but the character, which everybody has of their own.
        assert_eq!(told(&watch, &nothing).len(), CampaignFlag::ALL.len() - 1);
        let known = *watch.ids();
        assert_eq!(told(&watch, &known), []);

        let mut now = CampaignParts {
            purchases: crate_of(2),
            ..CampaignParts::default()
        };
        watch.look(now.clone());
        watch.look(now.clone());
        assert_eq!(told(&watch, &known), [CampaignFlag::Purchases]);
        assert_eq!(watch.ids().get(CampaignFlag::Purchases), 2);

        // Neither the stores' money nor the crates for selling from the submarine count.
        let known = *watch.ids();
        let money = StoreBalances(vec![StoreBalance {
            store: "merchant".to_owned(),
            balance: 5,
        }]);
        now.map.balances = money.clone();
        now.purchases.balances = money;
        now.sub_sell_crate = crate_of(3);
        watch.look(now);
        assert_eq!(told(&watch, &known), []);
        // They come along with everything else.
        watch.ids_mut().bump_all();
        let mut update = CampaignUpdate::default();
        watch.fill(&mut update, &known);
        let crates = update.sub_sell_crate.expect("told");
        assert_eq!(crates.state, crate_of(3));
    }

    #[test]
    fn quantities_stay_in_the_range_of_the_message() {
        assert_eq!(line("tank", 1000, false).quantity, Quantity(100));
        assert_eq!(line("tank", -5, false).quantity, Quantity(0));
    }
}
