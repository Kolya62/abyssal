// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Money and trade of a multiplayer campaign with hand-written fixtures: who
//! pays, whose pockets things come from and go to, what a client does in its
//! own copy, and what is kept in the players' records.
//!
//! Rules: `docs/specs/net-campaign.md` §4.3, §6; `docs/specs/store.md` §5, §6.

#![allow(clippy::unwrap_used)]

use abyssal_content::prefabs::price::ItemPrices;
use abyssal_formats::save::session::{CampaignKind, UNAUTHENTICATED};
use abyssal_sim::EntityId;
use abyssal_sim::sim::events::Payee;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::asks::CampaignAsk;
use abyssal_world::campaign::money::{self, Actor, on_behalf_of};
use abyssal_world::campaign::players::{self, Who};
use abyssal_world::campaign::round_end::end_round;
use abyssal_world::campaign::round_state::{CampaignRole, refresh_transition};
use abyssal_world::campaign::transition::{TransitionKind, select_from};
use abyssal_world::flow::JobContext;
use abyssal_world::round::{
    CampaignPlan, MultiplayerRound, NetCampaign, RoundContent, Side, build_campaign_round,
};
use abyssal_world::session::GameSession;
use abyssal_world::store::desk::{self, Offered};
use abyssal_world::store::{
    CrateLine, StockEntry, StoreContent, StoreItem, StoreRecord, StoreSettings, Tab,
    stores_from_xml, stores_to_xml,
};
use abyssal_xml::Document;

mod common;
use common::afflictions;
use common::journey::*;

const SHOP: &str = "merchanttest";

fn store_content(content: &RoundContent) -> StoreContent {
    let item = |id: &str, price: &str| {
        let doc = Document::parse(&format!("<Item>{price}</Item>")).unwrap();
        StoreItem {
            identifier: id.to_owned(),
            prefab: content.prefabs.item(id).unwrap(),
            uint_id: 0,
            tags: Vec::new(),
            categories: 1,
            prices: ItemPrices::parse(&doc.root, id),
        }
    };
    let price = |base: i32| {
        format!(
            r#"<Price baseprice="{base}" minavailable="10"><Price storeidentifier="{SHOP}"/></Price>"#
        )
    };
    StoreContent::from_parts(
        vec![item("tank", &price(100)), item("badge", &price(50))],
        vec![("Wild".to_owned(), vec![SHOP.to_owned()])],
        vec![("Wild".to_owned(), StoreSettings::default())],
    )
}

struct Table {
    content: RoundContent,
    stores: StoreContent,
    net: MultiplayerRound,
}

impl Table {
    /// A round of the server with a store at its location and this much in the bank.
    fn new(name: &str, side: Side, bank: i32) -> Self {
        let mut content = campaign_content();
        std::sync::Arc::make_mut(&mut content.characters).afflictions =
            std::sync::Arc::new(afflictions());
        let mut s: GameSession = campaign_session(&tempfile_dir(name));
        let c = s.campaign_mut().unwrap();
        c.kind = CampaignKind::MultiPlayer;
        c.wallet.set_balance(bank);
        c.wallet.reward_distribution = 10;
        s.players = (side == Side::Server).then(Box::default);
        let stores = store_content(&content);
        let mut record = StoreRecord::new(SHOP, 1000);
        for id in ["tank", "badge"] {
            record.stock.push(StockEntry {
                item: id.to_owned(),
                quantity: 5,
            });
        }
        s.map.locations[0].stores.records = Some(vec![record]);
        let net = NetCampaign {
            side,
            seed: 77,
            shuttle: None,
            mission_ids: None,
            players: 2,
        };
        let plan = CampaignPlan::new(&content, s);
        let job = JobContext::detached();
        let net = build_campaign_round(&content, plan, &net, &job, &mut |_| {}).unwrap();
        Self {
            content,
            stores,
            net,
        }
    }

    fn seat(&mut self, name: &str, money: i32) -> EntityId {
        let who = who(name);
        let round = &mut self.net.round;
        let job = self.content.crew.jobs.get("mechanic").cloned();
        let info = round.sim.create_info(
            &self.content.characters,
            "Walker",
            job.map(|j| (j, 0)),
            name,
        );
        let main = round.info.main_sub;
        let crew =
            { &mut round.sim }.spawn_crew_at(&self.content.characters, vec![info], main, main, &[]);
        let arrival = crew[0].clone().unwrap();
        players::arrive(&self.content, round, &who, &arrival, None);
        let mut all = round.sim.players();
        all.push(arrival.id);
        round.sim.set_client_characters(all);
        let salary = round.sim.purse(arrival.id).salary;
        round.sim.set_purse(arrival.id, Purse { money, salary });
        arrival.id
    }

    fn money(&self, who: EntityId) -> i32 {
        self.net.round.sim.purse(who).money
    }

    fn bank(&self) -> i32 {
        let session = self.net.round.session.as_ref().unwrap();
        session.campaign().unwrap().wallet.balance
    }

    /// The items of a kind somebody carries.
    fn has(&self, who: EntityId, item: &str) -> Vec<EntityId> {
        let all = self.net.round.sim.trade_items().into_iter();
        all.filter(|t| t.character == Some(who) && t.prefab == item)
            .map(|t| t.id)
            .collect()
    }

    fn buy(&mut self, actor: Actor, item: &str, quantity: i32, immediate: bool) -> i32 {
        let line = CrateLine {
            item: item.to_owned(),
            quantity,
        };
        let (content, stores) = (&self.content, &self.stores);
        let out = on_behalf_of(&mut self.net.round.view(), actor, |view| {
            desk::purchase_lines(view, content, stores, SHOP, &[line], immediate)
        });
        out.money.iter().map(|m| m.0).sum()
    }
}

fn who(name: &str) -> Who {
    Who {
        name: name.to_owned(),
        account: format!("{UNAUTHENTICATED}{name}"),
        address: "127.0.0.1".to_owned(),
    }
}

fn actor(character: EntityId, bank: bool) -> Actor {
    Actor {
        character: Some(character),
        number: 3,
        bank,
    }
}

#[test]
fn whoever_buys_pays_and_gets_the_goods() {
    let mut t = Table::new("trade_buy", Side::Server, 1000);
    let (ann, bo) = (t.seat("Ann", 250), t.seat("Bo", 250));
    assert_eq!(t.net.round.campaign.role, CampaignRole::Server);
    let had = [t.has(ann, "badge").len(), t.has(bo, "badge").len()];

    // Two for the price of what she has; the bank is not hers to use.
    let paid = -t.buy(actor(ann, false), "badge", 2, true);
    assert!(paid > 0);
    assert_eq!(t.money(ann), 250 - paid);
    assert_eq!((t.money(bo), t.bank()), (250, 1000));
    assert_eq!(t.has(ann, "badge").len(), had[0] + 2, "in her hands");
    assert_eq!(t.has(bo, "badge").len(), had[1]);

    // Four tanks cost more than somebody has; the bank adds the rest if it may.
    assert_eq!(t.buy(actor(bo, false), "tank", 4, false), 0);
    assert_eq!((t.money(bo), t.bank()), (250, 1000));
    let paid = -t.buy(actor(bo, true), "tank", 4, false);
    assert!(paid > 250);
    assert_eq!((t.money(bo), t.bank()), (0, 1000 - (paid - 250)));
    // These wait for the next round.
    let trade = &t.net.round.session.as_ref().unwrap().trade;
    assert_eq!(trade.bought(SHOP, "tank", false), 4);
    assert_eq!(trade.bought(SHOP, "badge", true), 2);
    let hash = t.net.round.sim.character_info(bo).unwrap().identity_hash();
    let line = trade.purchased[0].1.iter().find(|l| l.item == "tank");
    assert_eq!(line.unwrap().buyer, hash);
}

#[test]
fn everybody_sells_only_what_is_theirs_for_their_own_purse() {
    let mut t = Table::new("trade_sell", Side::Server, 0);
    let (ann, bo) = (t.seat("Ann", 0), t.seat("Bo", 0));
    let [hers, his] = [ann, bo].map(|c| t.has(c, "badge")[0]);
    let offer = |id| Offered {
        item: "badge".to_owned(),
        id: Some(id),
        from_sub: false,
    };
    let (content, stores) = (&t.content, &t.stores);
    let mut view = t.net.round.view();
    let sold = on_behalf_of(&mut view, actor(ann, false), |view| {
        // His is not hers to sell, and hers can be sold only once.
        let offered = [offer(his), offer(hers), offer(hers)];
        desk::sell_offered(view, content, stores, SHOP, &offered)
    });
    assert_eq!(sold, 1);
    assert!(t.money(ann) > 0);
    assert_eq!((t.money(bo), t.bank()), (0, 0));
    assert!(!t.has(ann, "badge").contains(&hers));
    assert!(t.has(bo, "badge").contains(&his));
    let trade = &t.net.round.session.as_ref().unwrap().trade;
    let line = &trade.sold_at(SHOP)[0];
    assert!(line.removed && line.id == hers && line.seller == 3);
}

/// A client's copy: the player pays at once, but goods and items are the server's business.
#[test]
fn a_client_only_prepares_its_trade() {
    let mut t = Table::new("trade_client", Side::Client, 1000);
    let me = t.seat("Me", 300);
    t.net.round.campaign.actor = Some(actor(me, false));
    let badges = t.has(me, "badge").len();
    let session = t.net.round.session.as_mut().unwrap();
    assert!(session.trade.change_crate(SHOP, Tab::Buy, "badge", 2, 5));
    let (content, stores) = (&t.content, &t.stores);
    let mut view = t.net.round.view();
    let out = desk::purchase(&mut view, content, stores, SHOP, true).unwrap();
    let paid: i32 = out.money.iter().map(|m| -m.0).sum();
    assert_eq!(t.money(me), 300 - paid);
    assert_eq!(t.has(me, "badge").len(), badges, "the server creates them");

    // What is for sale stays until the server takes it away, but is not offered twice.
    let session = t.net.round.session.as_mut().unwrap();
    assert!(session.trade.change_crate(SHOP, Tab::Sell, "badge", 1, 1));
    let (content, stores) = (&t.content, &t.stores);
    let mut view = t.net.round.view();
    let items = view.sim.trade_items();
    let foreign = desk::foreign_items(&view);
    let groups = desk::sellable(&view, stores, &items, &foreign, false);
    let offered = |groups: &[abyssal_world::store::SellableGroup]| {
        let badges = groups.iter().find(|g| g.item == "badge");
        badges.map_or(0, |g| g.ids.len())
    };
    let before = offered(&groups);
    desk::sell(&mut view, content, stores, SHOP, Tab::Sell, &groups).unwrap();
    let groups = desk::sellable(&view, stores, &items, &foreign, false);
    assert_eq!(offered(&groups), before - 1);
    assert_eq!(t.money(me), 300 - paid, "the server pays");
    assert_eq!(t.has(me, "badge").len(), badges);
    let trade = &t.net.round.session.as_ref().unwrap().trade;
    assert!(!trade.sold_at(SHOP)[0].removed);

    // Money is moved by asking.
    let mut view = t.net.round.view();
    assert!(money::transfer(&mut view, None, Some(me), 50));
    let asked = CampaignAsk::Money {
        from: None,
        to: Some(me),
        amount: 50,
    };
    assert_eq!(t.net.round.campaign.asks, [asked]);
    assert_eq!(t.bank(), 1000);
}

#[test]
fn rewards_gifts_and_the_money_of_the_dead() {
    let mut t = Table::new("trade_money", Side::Server, 0);
    let (ann, bo) = (t.seat("Ann", 5), t.seat("Bo", 40));
    // New characters begin with the bank's salary.
    assert_eq!(t.net.round.sim.purse(ann).salary, 10);
    let mut view = t.net.round.view();
    money::set_salary(&mut view, Some(ann), 25);
    assert_eq!(money::share_reward(&mut view, 1000), 650);
    assert_eq!((t.money(ann), t.money(bo)), (255, 140));

    // What a talent earns is its player's; a bot's is the bank's.
    let mut view = t.net.round.view();
    money::give(&mut view, Payee::Player(ann), 10);
    money::give(&mut view, Payee::Player(EntityId(9999)), 7);
    assert_eq!((t.money(ann), t.bank()), (265, 7));

    // Whoever takes hold of the dead gets their money, as the server is set.
    let mut view = t.net.round.view();
    view.campaign.loot_is_private = true;
    view.sim.set_purse(bo, Purse::default());
    let players = view.session.as_deref_mut().unwrap().players.as_mut();
    let mut records = players.unwrap().records.iter_mut();
    let saved = records.find(|r| r.name == "Bo").unwrap();
    saved.wallet.as_mut().unwrap().balance = 90;
    let looter = Payee::Looter { who: ann, body: bo };
    money::give(&mut view, looter, 140);
    assert_eq!(t.money(ann), 405);
    let players = t.net.round.session.as_ref().unwrap().players.as_ref();
    let record = players.unwrap().of(&who("Bo").account, "").unwrap();
    assert_eq!(record.wallet.as_ref().unwrap().balance, 0);
    let mut view = t.net.round.view();
    view.campaign.loot_is_private = false;
    money::give(&mut view, looter, 3);
    assert_eq!((t.money(ann), t.bank()), (405, 10));

    // Transfers need the money and somebody to get it.
    let mut view = t.net.round.view();
    assert!(!money::transfer(&mut view, Some(ann), None, 406));
    assert!(!money::transfer(
        &mut view,
        Some(ann),
        Some(EntityId(9999)),
        5
    ));
    assert!(money::transfer(&mut view, Some(ann), Some(bo), 5));
    assert_eq!((t.money(ann), t.money(bo), t.bank()), (400, 5, 10));
}

#[test]
fn purses_are_saved_with_their_players() {
    let mut t = Table::new("trade_save", Side::Server, 100);
    let ann = t.seat("Ann", 77);
    money::set_salary(&mut t.net.round.view(), Some(ann), 33);
    let round = &mut t.net.round;
    for seat in &mut round.campaign.seats {
        seat.present = true;
    }
    drive_to_end_exit(round);
    select_from(&mut round.session.as_mut().unwrap().map, 1, 2);
    refresh_transition(&mut round.view(), &t.content);
    end_round(&t.content, round, TransitionKind::NextEmpty, false);
    let session = t.net.round.session.as_ref().unwrap();
    let players = session.players.as_ref().unwrap();
    let record = players.of(&who("Ann").account, "").unwrap();
    let wallet = record.wallet.as_ref().unwrap();
    assert_eq!((wallet.balance, wallet.reward_distribution), (77, 33));
}

#[test]
fn stores_travel_as_one_line() {
    let t = Table::new("trade_xml", Side::Server, 0);
    let session = t.net.round.session.as_ref().unwrap();
    let stores = &session.map.locations[0].stores;
    let xml = stores_to_xml(stores);
    assert!(xml.starts_with("<stores") && !xml.contains('\n'), "{xml}");
    let read = stores_from_xml(&xml, stores, 0).unwrap();
    let (a, b) = (stores.get(SHOP).unwrap(), read.get(SHOP).unwrap());
    assert_eq!((&a.stock, a.balance), (&b.stock, b.balance));
    assert!(stores_from_xml("<stores", stores, 0).is_err());
}
