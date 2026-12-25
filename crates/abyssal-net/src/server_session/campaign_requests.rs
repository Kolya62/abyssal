// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What clients want of the campaign, and who may have it: the way, repairs, trade, upgrades.
//!
//! Rules: `docs/specs/net-campaign.md` §4, §4.1, §4.2.
//!
//! Everything goes through the functions that carry out a single player's clicks, on behalf of the
//! client ([`on_behalf_of`]). Whatever the server did not do as the client expected is told again.

use super::*;
use crate::bridge::campaign::{CampaignParts, Route, choose_route};
use crate::campaign::CampaignRequest;
use crate::campaign::clinic::ClinicRequest;
use crate::campaign::crew::{CrewRequest, ReserveToggle};
use crate::campaign::flags::{CampaignFlag, FlagSet};
use crate::campaign::money::{MoneyTransfer, SalaryChange};
use crate::campaign::trade::{PurchaseLine, SoldLine, StoreGoods, StoreLines, StoreRejection};
use crate::campaign::update::{RefitState, UpgradeLine};
use crate::campaign::votes::{SubChange, VoteTopic};
use crate::codec::{read_wire, write_wire};
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_world::campaign::leave::{displayed_location, mission_limit};
use abyssal_world::campaign::money::{Actor, on_behalf_of};
use abyssal_world::campaign::round_state::refresh_transition;
use abyssal_world::round::RoundView;
use abyssal_world::services::refit::{self, Repair, swaps};
use abyssal_world::store::desk::{self, Offered};
use abyssal_world::store::{CrateLine, StoreContent, Tab};

/// Seconds of a round after which somebody without the permission may stand in for those who have it
/// but cannot use it.
const STAND_IN_AFTER: f64 = 60.0;
// Matches original behaviour: how near a merchant or a desk has to be (px).
const DESK_DISTANCE: f32 = 250.0 * 1.25;
/// Seconds between two thanks of the people at the upgrade desk.
const THANKS_INTERVAL: f32 = 300.0;

/// Something a client wants of the campaign.
#[derive(Debug, Clone)]
pub(super) enum Wish {
    /// The whole state of its copy.
    Campaign(Box<CampaignRequest>),
    /// Money from one pocket into another.
    Transfer(MoneyTransfer),
    /// Another salary.
    Salary(SalaryChange),
    /// Everybody gets the salary of new characters.
    ResetSalaries,
    /// A vote about a submarine.
    Motion(VoteTopic, SubChange),
    /// Hiring, firing, renaming.
    Crew(Box<CrewRequest>),
    /// A bot to the reserve bench or back.
    Bench(ReserveToggle),
    /// Something at the clinic.
    Clinic(Box<ClinicRequest>),
    /// To go on as somebody else after permanent death: their info id.
    GoOnAs(u16),
}

/// What a client may do at a store and at the upgrade desk.
#[derive(Debug, Clone, Copy)]
struct Allowed {
    trade: bool,
    deliver_now: bool,
    sell_own: bool,
    sell_sub: bool,
    refit: bool,
}

impl<S: Datagram> ServerSession<S> {
    /// Whether a client may do something in the campaign while a round runs: like
    /// [`Self::may_manage`], but whoever is not in the round or cannot act does not stand in the way
    /// for ever.
    pub(super) fn may_manage_in(&self, sim: &Simulation, k: usize, what: u32) -> bool {
        let Phase::Round(running) = &self.phase else {
            return self.may_manage(k, what);
        };
        let has = |c: &Client| c.owner || c.may(what);
        let able = |c: &Client| {
            let character = running.round.character(c.id);
            let well = character.and_then(|c| sim.character_brief(c));
            c.in_game && well.is_some_and(|b| b.alive && !b.incapacitated)
        };
        let me = &self.clients[k];
        let begun = running.round.duration() >= STAND_IN_AFTER;
        has(me)
            || me.may(permission::MANAGE_CAMPAIGN)
            || self.clients.len() == 1
            || !{ self.clients.iter() }.any(|c| has(c) && (!begun || able(c)))
    }

    /// The client as somebody who acts in the campaign.
    pub(super) fn actor(&self, sim: &Simulation, k: usize) -> Actor {
        let id = self.clients[k].id;
        let character = match &self.phase {
            Phase::Round(running) => running.round.character(id),
            _ => None,
        };
        Actor {
            character,
            number: id,
            bank: self.may_manage_in(sim, k, permission::MANAGE_MONEY),
        }
    }

    /// Whether a client's character is with somebody who offers this (§4.2). Unlike the original the
    /// server does not ask whether they see each other.
    pub(super) fn at_desk(&self, sim: &Simulation, k: usize, kind: InteractionType) -> bool {
        let me = self.actor(sim, k).character;
        let Some(me) =
            { me.and_then(|c| sim.character_brief(c)) }.filter(|b| b.alive && !b.incapacitated)
        else {
            return false;
        };
        if self.settings.on(Setting::AllowRemoteCampaignInteractions) {
            return true;
        }
        let npcs = sim.npc_views().into_iter();
        npcs.filter(|n| n.kind == kind)
            .filter_map(|n| sim.character_brief(n.id))
            .any(|n| {
                let [dx, dy] = [0, 1].map(|i| n.position[i] - me.position[i]);
                dx.hypot(dy) <= DESK_DISTANCE
            })
    }

    /// Notes what a client wants; the campaign may be part of a round.
    pub(super) fn wish(&mut self, k: usize, wish: Wish) {
        let id = self.clients[k].id;
        self.desk.wishes.push((id, wish));
    }

    /// A client wants something of the crew's bots or of the clinic.
    pub(super) fn read_people_wish(
        &mut self,
        k: usize,
        header: ClientPacketHeader,
        r: &mut BitReader,
    ) -> NetResult<()> {
        let wish = match header {
            ClientPacketHeader::Crew => Wish::Crew(Box::new(read_wire(r)?)),
            ClientPacketHeader::ToggleReserveBench => Wish::Bench(read_wire(r)?),
            _ => Wish::Clinic(Box::new(ClinicRequest::read(r)?)),
        };
        self.wish(k, wish);
        Ok(())
    }

    /// Goes through what the clients want between two rounds: only the way can be chosen.
    pub(super) fn serve_wishes_in_lobby(&mut self) {
        for (id, wish) in std::mem::take(&mut self.desk.wishes) {
            let k = self.clients.iter().position(|c| c.id == id);
            let k = k.filter(|&k| self.may_manage(k, permission::MANAGE_MAP));
            let (Some(k), Wish::Campaign(request)) = (k, wish) else {
                continue;
            };
            self.log(&format!("{} chooses the way.", self.clients[k].name));
            let session = self.desk.current.as_mut().and_then(|c| c.session_mut());
            if let Some(session) = session {
                let limit = session.settings().max_mission_count;
                let limit = usize::try_from(limit).unwrap_or(0);
                choose_route(session, &route(&request), None, limit);
            }
        }
    }

    /// Goes through what the clients want during a round.
    pub(super) fn serve_wishes(&mut self, round: &mut BuiltRound, content: &Arc<RoundContent>) {
        for (id, wish) in std::mem::take(&mut self.desk.wishes) {
            let Some(k) = self.clients.iter().position(|c| c.id == id) else {
                continue;
            };
            match wish {
                Wish::Campaign(request) => {
                    self.serve_request(round, k, &request, content);
                    if let Some(campaign) = &mut self.desk.current {
                        campaign.look_soon();
                    }
                }
                Wish::Transfer(transfer) => self.transfer(round, k, &transfer),
                Wish::Salary(change) => self.set_salary(round, k, &change),
                Wish::ResetSalaries => self.reset_salaries(round, k),
                Wish::Motion(topic, sub) => self.propose(round, k, topic, sub),
                Wish::Crew(request) => self.serve_crew(round, k, &request, content),
                Wish::Bench(toggle) => self.serve_bench(round, k, toggle, content),
                Wish::Clinic(request) => self.serve_clinic(round, k, &request, content),
                Wish::GoOnAs(id) => self.serve_takeover(round, k, id, content),
            }
        }
    }

    /// Goes through a client's command, in the order of §4.
    fn serve_request(
        &mut self,
        round: &mut BuiltRound,
        k: usize,
        request: &CampaignRequest,
        content: &Arc<RoundContent>,
    ) {
        let stores = self.desk.store_content(content);
        let actor = self.actor(&round.sim, k);
        let may = |what| self.may_manage_in(&round.sim, k, what);
        let client = &self.clients[k];
        let allowed = Allowed {
            trade: self.at_desk(&round.sim, k, InteractionType::Store),
            deliver_now: client.owner
                || client.may(permission::MANAGE_CAMPAIGN)
                || self.settings.on(Setting::AllowImmediateItemDelivery),
            sell_own: may(permission::SELL_INVENTORY_ITEMS),
            sell_sub: may(permission::SELL_SUB_ITEMS),
            refit: may(permission::MANAGE_CAMPAIGN)
                && self.at_desk(&round.sim, k, InteractionType::Upgrade),
        };
        let map = may(permission::MANAGE_MAP);
        let name = client.name.clone();

        // The client may have been wrong about its money.
        self.desk.purses.tell_again(actor.character);
        self.desk.purses.tell_again(None);
        let mut again: Vec<CampaignFlag> = Vec::new();
        let mut done: Vec<String> = Vec::new();

        let mut view = round.view();
        on_behalf_of(&mut view, actor, |view| {
            if !repair(view, content, request, &mut done) {
                again.push(CampaignFlag::Repairs);
            }
        });
        if map {
            choose(&mut view, content, request);
        }
        let mut rejected = FlagSet::default();
        if allowed.trade {
            on_behalf_of(&mut view, actor, |view| {
                trade(view, content, &stores, request, allowed, &mut done);
            });
            rejected = unlike(&view, content, request);
        } else if wants_trade(request) {
            use CampaignFlag as F;
            rejected = [F::BuyCrate, F::SubSellCrate, F::Purchases, F::Sales]
                .into_iter()
                .collect();
        }
        let wanted = &request.refit;
        if !wanted.upgrades.is_empty() || swaps_differ(&view, wanted) {
            again.push(CampaignFlag::Upgrades);
            if allowed.refit {
                on_behalf_of(&mut view, actor, |view| {
                    refit_sub(view, content, wanted, &mut done);
                });
            }
        }
        refresh_transition(&mut view, content);

        if let Some(campaign) = &mut self.desk.current {
            for flag in again {
                campaign.tell_again(flag);
            }
        }
        if !rejected.is_empty() {
            let message = StoreRejection { parts: rejected };
            self.send(k, ServerPacketHeader::StoreChangesRejected, |w| {
                write_wire(&message, w);
            });
        }
        for what in done {
            self.log(&format!("{name} {what}."));
        }
    }
}

fn route(request: &CampaignRequest) -> Route {
    Route {
        selected: request.selected,
        chosen: request.chosen.clone(),
    }
}

/// Step 5: the way.
fn choose(view: &mut RoundView<'_>, content: &RoundContent, request: &CampaignRequest) {
    let campaign = &view.campaign;
    if let Some(session) = view.session.as_deref_mut() {
        let at = displayed_location(&session.map, &campaign.level, &campaign.available);
        let limit = mission_limit(session, view.sim);
        choose_route(session, &route(request), at, limit);
    }
    refresh_transition(view, content);
}

/// Step 3: repairs. False if one was not paid for.
fn repair(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    request: &CampaignRequest,
    done: &mut Vec<String>,
) -> bool {
    let wanted = [
        (request.repairs.hull, Repair::Hull, "the walls"),
        (request.repairs.items, Repair::Items, "the devices"),
        // Nothing is ever left behind here: nobody pays for getting it back.
        (request.repairs.shuttles, Repair::Shuttles, ""),
    ];
    let mut all = true;
    for (wanted, what, name) in wanted {
        if !wanted || refit::repair_bought(view, what) {
            continue;
        }
        if what != Repair::Shuttles && refit::buy_repair(view, content, what) {
            done.push(format!("has {name} repaired"));
        } else {
            all = false;
        }
    }
    all
}

fn wants_trade(request: &CampaignRequest) -> bool {
    !(request.buy_crate.is_empty()
        && request.sub_sell_crate.is_empty()
        && request.purchases.is_empty()
        && request.sales.is_empty())
}

/// The parts about goods that are not as the client believes.
fn unlike(view: &RoundView<'_>, content: &RoundContent, request: &CampaignRequest) -> FlagSet {
    use CampaignFlag as F;
    let Some(session) = view.session.as_deref() else {
        return FlagSet::default();
    };
    let now = CampaignParts::of(session, content, &[]);
    [
        (F::BuyCrate, now.buy_crate.lines != request.buy_crate),
        (
            F::SubSellCrate,
            now.sub_sell_crate.lines != request.sub_sell_crate,
        ),
        (F::Purchases, now.purchases.lines != request.purchases),
        (F::Sales, now.sales.lines != request.sales),
    ]
    .into_iter()
    .filter_map(|(flag, unlike)| unlike.then_some(flag))
    .collect()
}

/// Step 6: the stores.
fn trade(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    request: &CampaignRequest,
    allowed: Allowed,
    done: &mut Vec<String>,
) {
    fill_crates(view, stores, Tab::Buy, &request.buy_crate);
    for goods in &request.purchases.0 {
        buy(view, content, stores, goods, allowed.deliver_now, done);
    }
    if allowed.sell_sub {
        fill_crates(view, stores, Tab::SellSub, &request.sub_sell_crate);
    }
    for goods in &request.sales.0 {
        sell(view, content, stores, goods, allowed, done);
    }
}

/// The crates of a tab as the client has them, as far as the stores have the goods.
fn fill_crates(
    view: &mut RoundView<'_>,
    content: &StoreContent,
    tab: Tab,
    wanted: &StoreLines<PurchaseLine>,
) {
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let here = session.map.current_location;
    let Some(place) = here.and_then(|l| session.map.locations.get(l)) else {
        return;
    };
    let mut crates = Vec::new();
    for goods in &wanted.0 {
        if place.stores.get(&goods.store).is_none() {
            tracing::debug!("there is no store \"{}\" here", goods.store);
            continue;
        }
        let lines = { goods.lines.iter() }
            .filter(|l| content.item(&l.item).is_some())
            .map(|l| {
                let most = match tab {
                    Tab::Buy => {
                        let trade = &session.trade;
                        trade.buy_availability(&place.stores, &goods.store, &l.item)
                    }
                    _ => i32::MAX,
                };
                CrateLine {
                    item: l.item.clone(),
                    quantity: l.quantity.0.min(most),
                }
            })
            .filter(|l| l.quantity > 0);
        crates.push((goods.store.clone(), lines.collect()));
    }
    session.trade.set_crates(tab, crates);
}

/// Buys what is on a client's list of purchases beyond what was bought before.
fn buy(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    goods: &StoreGoods<PurchaseLine>,
    deliver_now: bool,
    done: &mut Vec<String>,
) {
    let key = &goods.store;
    for immediate in [true, false] {
        let Some(session) = view.session.as_deref() else {
            return;
        };
        let here = session.map.current_location;
        let Some(place) = here.and_then(|l| session.map.locations.get(l)) else {
            return;
        };
        let trade = &session.trade;
        let lines: Vec<CrateLine> = { goods.lines.iter() }
            .filter(|l| l.immediate == immediate)
            .map(|l| {
                let new = l.quantity.0 - trade.bought(key, &l.item, immediate);
                let stock = trade.buy_availability(&place.stores, key, &l.item);
                CrateLine {
                    item: l.item.clone(),
                    quantity: new.min(stock),
                }
            })
            .filter(|l| l.quantity > 0)
            .collect();
        if lines.is_empty() {
            continue;
        }
        let at_once = immediate && deliver_now;
        let out = desk::purchase_lines(view, content, stores, key, &lines, at_once);
        let price: i32 = out.money.iter().map(|m| -m.0).sum();
        let what: Vec<String> = { lines.iter() }
            .map(|l| format!("{} x{}", l.item, l.quantity))
            .collect();
        done.push(format!("buys for {price} at {key}: {}", what.join(", ")));
    }
}

/// Sells what is new on a client's list of sales.
fn sell(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    stores: &StoreContent,
    goods: &StoreGoods<SoldLine>,
    allowed: Allowed,
    done: &mut Vec<String>,
) {
    let offered: Vec<Offered> = { goods.lines.iter() }
        .filter(|l| !l.removed)
        .filter_map(|l| {
            let from_sub = l.origin != SoldLine::FROM_POCKETS;
            let allowed = if from_sub {
                allowed.sell_sub
            } else {
                allowed.sell_own
            };
            let id = (l.entity != 0).then_some(EntityId(l.entity));
            (allowed && (from_sub || id.is_some())).then(|| Offered {
                item: l.item.clone(),
                id,
                from_sub,
            })
        })
        .collect();
    if offered.is_empty() {
        return;
    }
    let sold = desk::sell_offered(view, content, stores, &goods.store, &offered);
    done.push(format!("sells {sold} items at {}", goods.store));
}

/// Whether the client's list of exchanges is not the server's.
fn swaps_differ(view: &RoundView<'_>, wanted: &RefitState) -> bool {
    let Some(session) = view.session.as_deref() else {
        return false;
    };
    let orders: Vec<_> = swaps::orders(&session.services.refit).collect();
    orders.len() != wanted.swaps.len()
        || orders.iter().any(|(entity, item)| {
            let same = |s: &&crate::campaign::update::SwapLine| {
                s.item == entity.0 && s.replacement.eq_ignore_ascii_case(item)
            };
            !wanted.swaps.iter().any(|s| same(&s))
        })
}

/// Step 7: upgrades and exchanges.
fn refit_sub(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    wanted: &RefitState,
    done: &mut Vec<String>,
) {
    let mut thanks = false;
    for UpgradeLine {
        upgrade, category, ..
    } in &wanted.upgrades
    {
        let offer = refit::offer_named(content, upgrade, category);
        if offer.is_some_and(|o| refit::buy(view, content, o)) {
            done.push(format!("buys the upgrade {upgrade}"));
            thanks = true;
        }
    }
    if swaps_differ(view, wanted) {
        let list: Vec<(EntityId, String)> = { wanted.swaps.iter() }
            .map(|s| (EntityId(s.item), s.replacement.clone()))
            .collect();
        swaps::carry_out(view, content, &list);
        done.push("has items of the submarine exchanged".to_owned());
        thanks = true;
    }
    if thanks {
        let npcs = view.sim.npc_views().into_iter();
        if let Some(npc) = { npcs }.find(|n| n.kind == InteractionType::Upgrade) {
            let (world, line) = (view.sim.world_mut(), "Dialog.UpgradePurchased");
            abyssal_sim::sim::ai::say(world, npc.id, line, &[], 0.0, THANKS_INTERVAL);
        }
    }
}
