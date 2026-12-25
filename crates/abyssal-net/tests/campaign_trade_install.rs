// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two clients spend money on an Abyssal server: they buy and sell, order upgrades and exchanges,
//! move money and vote about a submarine. Both sides and the written save are compared. Needs the
//! game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-campaign.md` §4–§6, §12.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

mod campaign_table;

use std::sync::Arc;

use abyssal_net::bridge::campaign::CampaignParts;
use abyssal_net::campaign::votes::{Ballot, VoteTopic};
use abyssal_net::client_session::ServerCommand;
use abyssal_net::server_settings::{Setting, Value};
use abyssal_sim::EntityId;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::{TransitionKind, leave, money};
use abyssal_world::round::RoundView;
use abyssal_world::services::refit::{self, Offer, swaps};
use abyssal_world::services::shipyard;
use abyssal_world::session::GameSession;
use abyssal_world::store::{StoreContent, Tab, campaign::content_of, desk};
use campaign_table::Table;

/// Something a player does in their copy of the round.
fn act<R>(t: &mut Table, k: usize, f: impl FnOnce(&mut RoundView<'_>) -> R) -> R {
    f(&mut t.guests[k].round.as_mut().expect("a round").round.view())
}

/// Gives somebody money, as the server.
fn give(t: &mut Table, who: EntityId, money: i32) {
    let sim = &mut t.round.as_mut().expect("a round").round.sim;
    let purse = sim.purse(who);
    sim.set_purse(who, Purse { money, ..purse });
}

fn set_bank(t: &mut Table, money: i32) {
    let session = t.round.as_mut().expect("a round").round.session.as_mut();
    let campaign = session.expect("the campaign").campaign_mut();
    campaign.expect("a campaign").wallet.set_balance(money);
}

fn bank(session: &GameSession) -> i32 {
    session.campaign().expect("a campaign").wallet.balance
}

/// Everybody has the same campaign, the same money and the same things.
fn assert_same(t: &Table, what: &str) {
    let server = CampaignParts::of(t.game(), &t.content, &[]);
    let players: Vec<EntityId> = t
        .guests
        .iter()
        .filter_map(campaign_table::Guest::own)
        .collect();
    let sim = &t.server().round.sim;
    for (k, g) in t.guests.iter().enumerate() {
        let mine = CampaignParts::of(g.game(), &t.content, &[]);
        assert_eq!(mine.purchases, server.purchases, "{what}: {k}");
        assert_eq!(mine.buy_crate, server.buy_crate, "{what}: {k}");
        assert_eq!(mine.sales, server.sales, "{what}: {k}");
        assert_eq!(mine.refit, server.refit, "{what}: {k}");
        assert_eq!(mine.repairs, server.repairs, "{what}: {k}");
        assert_eq!(mine.map.balances, server.map.balances, "{what}: {k}");
        assert_eq!(bank(g.game()), bank(t.game()), "{what}: {k}");
        let theirs = &g.round.as_ref().expect("a round").round.sim;
        for p in &players {
            assert_eq!(theirs.purse(*p), sim.purse(*p), "{what}: {k}");
        }
    }
    t.assert_same_items(0);
}

/// Puts a character beside somebody who offers a service.
fn visit(t: &mut Table, who: EntityId, kind: InteractionType) {
    let sim = &mut t.round.as_mut().expect("a round").round.sim;
    let npc = { sim.npc_views().into_iter() }
        .find(|n| n.kind == kind)
        .expect("somebody who offers this");
    let at = sim.character_brief(npc.id).expect("alive").position;
    sim.teleport_character(who, at);
}

/// The store of the merchant next to somebody, and something cheap that it has.
fn goods(t: &Table, stores: &StoreContent) -> (String, String) {
    let map = &t.game().map;
    let here = map.current_location.expect("a place");
    let records = map.locations[here].stores.records();
    let found = records.iter().find_map(|r| {
        let cheap = r.stock.iter().find(|s| {
            let item = stores.item(&s.item);
            let price = item.and_then(|i| i.price_info(r.price_key(&s.item)));
            // Something everybody may buy and that fits into a pocket.
            s.quantity >= 5
                && price.is_some_and(|p| p.reputation.is_empty() && p.price < 200)
                && item.is_some_and(|i| i.tags.iter().any(|t| t == "smallitem"))
        })?;
        Some((r.key.clone(), cheap.item.clone()))
    });
    found.expect("a store with something cheap")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_group_spends_its_money() {
    let mut t = Table::new("trade");
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    let content = Arc::clone(&t.content);
    let stores = content_of(&content);
    let [ann, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));

    // Money: the clients hear of every change.
    set_bank(&mut t, 50_000);
    give(&mut t, ben, 1000);
    t.run(0.5);
    assert_same(&t, "money");

    // ---- buying ----
    let (shop, item) = goods(&t, &stores);
    eprintln!("{item} at {shop}");
    let buys = |t: &mut Table, k: usize, n: i32, now: bool| {
        act(t, k, |view| {
            let session = view.session.as_deref_mut().expect("the campaign");
            assert!(session.trade.change_crate(&shop, Tab::Buy, &item, n, 100));
            desk::purchase(view, &content, &stores, &shop, now)
        })
    };
    // Too far away from the merchant: the server refuses, and the client learns of it.
    let before = t.person(1).2;
    assert!(buys(&mut t, 1, 2, true).is_some(), "the client believes it");
    t.run(2.0);
    assert_eq!(t.person(1).2, before);
    assert_eq!(t.server().round.sim.purse(ben).money, 1000);
    assert_same(&t, "refused");

    // Beside them it works: his money, his pockets.
    visit(&mut t, ben, InteractionType::Store);
    t.run(0.5);
    assert!(buys(&mut t, 1, 2, true).is_some());
    t.run(2.0);
    let left = t.server().round.sim.purse(ben).money;
    assert!(left < 1000, "he has paid");
    assert_eq!(bank(t.game()), 50_000, "the bank is not his");
    assert_eq!(t.person(1).2.len(), before.len() + 2);
    assert_same(&t, "bought");

    // Two players fill the same crate, and the captain's goods wait for the journey.
    visit(&mut t, ann, InteractionType::Store);
    t.run(0.5);
    act(&mut t, 1, |view| {
        let session = view.session.as_deref_mut().expect("the campaign");
        assert!(session.trade.change_crate(&shop, Tab::Buy, &item, 1, 100));
    });
    t.run(2.0);
    assert_same(&t, "crate");
    assert!(buys(&mut t, 0, 1, false).is_some());
    t.run(2.0);
    assert_same(&t, "ordered");
    let trade = &t.game().trade;
    assert_eq!(trade.bought(&shop, &item, true), 2);
    assert_eq!(trade.bought(&shop, &item, false), 2);
    assert!(bank(t.game()) < 50_000, "she has nothing of her own");

    // ---- selling ----
    let sells = |t: &mut Table, k: usize, from_sub: bool| {
        act(t, k, |view| {
            let items = view.sim.trade_items();
            let foreign = desk::foreign_items(view);
            let groups = desk::sellable(view, &stores, &items, &foreign, from_sub);
            // Something one of the stores takes.
            let session = view.session.as_deref_mut().expect("the campaign");
            let here = session.map.current_location.expect("a place");
            let records = session.map.locations[here].stores.records();
            let found = records.iter().find_map(|r| {
                let group = groups.iter().find(|g| {
                    let known = stores.item(&g.item);
                    known.is_some_and(|i| i.price_info(r.price_key(&g.item)).is_some())
                })?;
                Some((r.key.clone(), group.item.clone()))
            });
            let (shop, what) = found.expect("something to sell");
            let tab = if from_sub { Tab::SellSub } else { Tab::Sell };
            assert!(session.trade.change_crate(&shop, tab, &what, 1, 1));
            desk::sell(view, &content, &stores, &shop, tab, &groups).expect("sells");
            what
        })
    };
    let count = |t: &Table| t.server().round.sim.net_items().count();
    let (things, money) = (count(&t), t.server().round.sim.purse(ann).money);
    let what = sells(&mut t, 0, false);
    eprintln!("the captain sells {what}");
    t.run(2.0);
    assert!(count(&t) < things);
    assert!(t.server().round.sim.purse(ann).money > money);
    assert_same(&t, "sold");
    // From the submarine the server picks the item.
    let things = count(&t);
    let what = sells(&mut t, 0, true);
    eprintln!("and {what} from the submarine");
    t.run(2.0);
    assert!(count(&t) < things);
    assert_same(&t, "sold from the submarine");
    // The engineer has no right to sell.
    let things = count(&t);
    sells(&mut t, 1, false);
    t.run(2.0);
    assert_eq!(count(&t), things);
    assert_same(&t, "not sold");

    // ---- upgrades and exchanges ----
    visit(&mut t, ann, InteractionType::Upgrade);
    t.run(0.5);
    let offer = act(&mut t, 0, |view| {
        let (categories, modules) = {
            let u = &content.prefabs.upgrades;
            (u.categories.len(), u.modules.len())
        };
        let have = refit::materials(view);
        let all = (0..categories)
            .flat_map(|category| (0..modules).map(move |module| Offer { category, module }));
        let mut found = None;
        for offer in all {
            let Some((module, category)) = refit::names_of(&content, offer) else {
                continue;
            };
            if refit::offer_named(&content, &module, &category) == Some(offer)
                && refit::applies(view, &content, offer)
                && refit::can_buy(view, &content, offer, &have)
            {
                eprintln!("{module} in {category}");
                found = Some(offer);
                break;
            }
        }
        let offer = found.expect("an upgrade");
        assert!(refit::buy(view, &content, offer));
        offer
    });
    t.run(2.0);
    assert_same(&t, "upgraded");
    let pending = |s: &GameSession| s.campaign().map(|c| c.upgrades.pending.len());
    assert_eq!(pending(t.game()), Some(1));
    let level = |view: &mut RoundView<'_>| refit::level(view, &content, offer);
    let here = level(&mut t.round.as_mut().expect("a round").round.view());
    assert_eq!([0, 1].map(|k| act(&mut t, k, level)), [here; 2]);

    let exchanged = act(&mut t, 0, |view| {
        let ids: Vec<i64> = { view.session.as_deref() }
            .map(|s| s.services.refit.slots.keys().copied().collect())
            .unwrap_or_default();
        ids.into_iter().find(|&id| {
            let new = swaps::choices(view, &content, id).first().copied();
            new.is_some_and(|item| swaps::swap(view, &content, id, item))
        })
    });
    t.run(2.0);
    assert_same(&t, "exchanged");
    let orders = |s: &GameSession| swaps::orders(&s.services.refit).count();
    eprintln!("exchanged: {exchanged:?}, {} items", orders(t.game()));
    if let Some(id) = exchanged {
        assert!(orders(t.game()) > 0);
        // Called off again: no order is left on either side.
        act(&mut t, 0, |view| {
            assert!(swaps::uninstall(view, &content, id));
        });
        t.run(2.0);
        assert_eq!(orders(t.game()), 0);
        assert_same(&t, "called off");
    }

    // ---- wallets ----
    let before = bank(t.game());
    act(&mut t, 0, |view| money::set_salary(view, Some(ben), 30));
    act(&mut t, 1, |view| money::set_salary(view, Some(ann), 99));
    act(&mut t, 0, |view| {
        assert!(money::transfer(view, None, Some(ben), 500));
    });
    t.run(1.0);
    let sim = &t.server().round.sim;
    assert_eq!(
        sim.purse(ben),
        Purse {
            money: left + 500,
            salary: 30
        }
    );
    assert_eq!(sim.purse(ann).salary, 0, "he may not");
    assert_eq!(bank(t.game()), before - 500);
    assert_same(&t, "transferred");

    // He asks for more; the captain agrees.
    act(&mut t, 1, |view| {
        assert!(money::transfer(view, None, Some(ben), 100));
    });
    t.run(1.0);
    let vote = t.guests[0].session.crew_vote().expect("a vote").clone();
    assert_eq!((vote.topic, vote.mine), (VoteTopic::Money, Ballot::None));
    assert_eq!(vote.counts, [0, 0, 1]);
    let his = t.guests[1].session.crew_vote().expect("his vote");
    assert_eq!(his.mine, Ballot::Yes);
    t.guests[0].session.answer_vote(Ballot::Yes);
    t.run(1.0);
    for g in &t.guests {
        assert_eq!(g.votes.len(), 1);
        assert!(g.votes[0].passed && g.session.crew_vote().is_none());
    }
    assert_eq!(t.server().round.sim.purse(ben).money, left + 600);
    assert_same(&t, "asked for");

    // ---- a new submarine ----
    set_bank(&mut t, 100_000);
    t.run(0.5);
    let barsuk = t.subs.by_name("Barsuk").expect("listed").info.clone();
    let wants = |t: &mut Table| {
        act(t, 0, |view| {
            assert!(!shipyard::buy_and_switch(view, &content, &barsuk, true));
        });
        t.run(1.0);
    };
    wants(&mut t);
    t.guests[1].session.answer_vote(Ballot::No);
    t.run(1.0);
    assert!(!t.guests[0].votes[1].passed);
    wants(&mut t);
    assert!(t.guests[1].session.crew_vote().is_none(), "not so soon");
    // Somebody else may ask, if they can pay.
    give(&mut t, ben, 60_000);
    t.run(0.5);
    act(&mut t, 1, |view| {
        assert!(!shipyard::buy_and_switch(view, &content, &barsuk, true));
    });
    t.run(1.0);
    t.guests[0].session.answer_vote(Ballot::Yes);
    t.run(1.0);
    assert!(t.guests[1].votes[2].passed);
    assert!(t.server().round.sim.purse(ben).money < 60_000);
    assert_same(&t, "a new submarine");
    let owns = |view: &mut RoundView<'_>| {
        let next = shipyard::current_or_pending(view);
        (shipyard::is_owned(view, "Barsuk"), next)
    };
    let yes = (true, "Barsuk".to_owned());
    assert_eq!(
        [0, 1].map(|k| act(&mut t, k, owns)),
        [yes.clone(), yes.clone()]
    );
    assert_eq!(
        owns(&mut t.round.as_mut().expect("a round").round.view()),
        yes
    );

    // ---- the journey: everything is saved, and is there in the next round ----
    act(&mut t, 0, |view| {
        let map = &view.session.as_deref().expect("the campaign").map;
        let here = map.current_location.expect("a place");
        let road = map.locations[here].connections[0];
        let there = map.connections[road].other(here);
        leave::choose_destination(view, &content, Some(there));
    });
    t.run(2.0);
    let purses = [ann, ben].map(|c| t.server().round.sim.purse(c));
    let money = bank(t.game());
    t.command(
        0,
        &ServerCommand::StartRound {
            continue_campaign: false,
        },
    );
    t.until("the end of the first round", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() == 1)
    });
    assert_eq!(
        t.guests[0].ends[0].transition,
        TransitionKind::Leave.number()
    );
    let path = t.folder.join("Trip.save");
    let saved = GameSession::load_multiplayer(&path, &path, &content, 1).expect("loads");
    assert_eq!(bank(&saved), money);
    assert_eq!(saved.archive.session.submarine, "Barsuk");
    let owned = &saved.archive.session.owned_submarines;
    assert!(owned.iter().any(|o| o.name == "Barsuk"));
    let records = &saved.players.as_ref().expect("records").records;
    for (name, purse) in ["Ann", "Ben"].into_iter().zip(purses) {
        let record = records.iter().find(|r| r.name == name).expect("a record");
        let wallet = record.wallet.as_ref().expect("a wallet");
        let saved = (wallet.balance, wallet.reward_distribution);
        assert_eq!(saved, (purse.money, purse.salary), "{name}");
    }
    let bought = saved.trade.purchased.iter().flat_map(|(_, l)| l);
    let waiting: i32 = { bought.filter(|l| !l.immediate) }
        .map(|l| l.quantity)
        .sum();
    assert_eq!(waiting, 2, "the goods are on their way");

    t.all_in_round("the second round");
    t.run(2.0);
    assert_same(&t, "the next round");
    assert_eq!(t.game().archive.session.submarine, "Barsuk");
    let [ann, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));
    let sim = &t.server().round.sim;
    assert_eq!([ann, ben].map(|c| sim.purse(c)), purses);
    let left = t.game().trade.purchased.iter().any(|(_, l)| !l.is_empty());
    assert!(!left, "delivered");
}

/// Where nobody has to stand beside a merchant.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn trade_from_afar_if_the_server_allows_it() {
    let rules = [
        (Setting::AllowRemoteCampaignInteractions, Value::Bool(true)),
        (Setting::AllowImmediateItemDelivery, Value::Bool(false)),
    ];
    let mut t = Table::with("afar", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    let content = Arc::clone(&t.content);
    let stores = content_of(&content);
    let ben = t.guests[1].own().expect("a character");
    give(&mut t, ben, 1000);
    t.run(0.5);
    let (shop, item) = goods(&t, &stores);
    let before = t.person(1).2;
    let rights = act(&mut t, 1, |view| {
        let session = view.session.as_deref_mut().expect("the campaign");
        assert!(session.trade.change_crate(&shop, Tab::Buy, &item, 2, 100));
        // His client would not offer it, but what if.
        desk::purchase(view, &content, &stores, &shop, true).expect("buys");
        view.campaign.rights
    });
    assert!(!rights.deliver_now && !rights.sell_own && !rights.refit);
    t.run(2.0);
    assert_eq!(t.person(1).2, before, "not into his hands");
    assert_eq!(t.game().trade.bought(&shop, &item, false), 2);
    assert_same(&t, "ordered from afar");
}
