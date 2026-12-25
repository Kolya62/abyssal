// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two clients and the people of their campaign on an Abyssal server: hiring, the reserve bench, names,
//! dismissals, the clinic, a ready check, news of the map. Both sides and the written save are compared.
//! Needs the game install (`ABYSSAL_GAME_DIR`).
//!
//! Rules: `docs/specs/net-campaign.md` §7–§10.

#![allow(clippy::print_stderr)] // What a failed comparison looks like.

mod campaign_table;

use std::sync::Arc;

use abyssal_net::campaign::ready_check::ReadyAnswer;
use abyssal_net::client_session::ServerCommand;
use abyssal_net::server_settings::{Setting, Value};
use abyssal_sim::EntityId;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::leave;
use abyssal_world::campaign::map_news::MapNews;
use abyssal_world::campaign::round_state::RoundNotice;
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::clinic::{self, Healed};
use abyssal_world::services::hiring::{self, Hired, Named, bench};
use abyssal_world::session::GameSession;
use campaign_table::Table;

/// Something a player does in their copy of the round.
fn act<R>(t: &mut Table, k: usize, f: impl FnOnce(&mut RoundView<'_>) -> R) -> R {
    f(&mut t.guests[k].round.as_mut().expect("a round").round.view())
}

/// Something that happens in the server's round.
fn there<R>(t: &mut Table, f: impl FnOnce(&mut RoundView<'_>) -> R) -> R {
    f(&mut t.round.as_mut().expect("a round").round.view())
}

fn set_bank(t: &mut Table, money: i32) {
    there(t, |view| {
        let session = view.session.as_deref_mut().expect("the campaign");
        let campaign = session.campaign_mut().expect("a campaign");
        campaign.wallet.set_balance(money);
    });
}

fn bank(session: &GameSession) -> i32 {
    session.campaign().expect("a campaign").wallet.balance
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

/// A candidate: number, name, job, price, and how they are to be hired.
type Offered = (u16, String, Option<String>, i32, Option<bool>);
/// Somebody of the crew: number, name, on the bench, their character.
type Listed = (u16, String, bool, Option<EntityId>);

/// Everything of the crew and those for hire, in one copy.
fn people(view: &RoundView<'_>, content: &RoundContent) -> (Vec<Offered>, Vec<Listed>) {
    let offer = hiring::offer(view).expect("an offer");
    let one = |c: &hiring::Candidate| {
        let job = c.info.job.as_ref().map(|j| j.identifier().to_owned());
        let how = offer.pending(c.info.id).map(|p| p.bench);
        let price = hiring::price(view, &c.info);
        (c.info.id, c.info.name.clone(), job, price, how)
    };
    let offered = offer.available.iter().map(one).collect();
    let mut members: Vec<Listed> = { hiring::members(view, content).into_iter() }
        .map(|m| (m.info.id, m.info.name, m.bench, m.character))
        .collect();
    members.sort_unstable();
    (offered, members)
}

/// Every client has the server's people.
fn assert_same(t: &mut Table, what: &str) -> (Vec<Offered>, Vec<Listed>) {
    let content = Arc::clone(&t.content);
    let server = there(t, |view| people(view, &content));
    for k in 0..t.guests.len() {
        let mine = act(t, k, |view| people(view, &content));
        assert_eq!(mine.0, server.0, "{what}: the candidates of {k}");
        assert_eq!(mine.1, server.1, "{what}: the crew of {k}");
        assert_eq!(bank(t.guests[k].game()), bank(t.game()), "{what}: {k}");
    }
    server
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_group_looks_after_its_people() {
    let rules = [(Setting::BotCount, Value::Int(3))];
    let mut t = Table::with("people", &rules);
    t.join("Ann", true, "captain");
    t.join("Ben", false, "engineer");
    t.begin();
    t.run(1.5);
    let content = Arc::clone(&t.content);
    let [ann, ben] = [0, 1].map(|k| t.guests[k].own().expect("a character"));
    set_bank(&mut t, 50_000);
    t.run(0.5);
    let (offered, crew) = assert_same(&mut t, "at the start");
    assert!(offered.len() >= hiring::MAX_CANDIDATES);
    assert_eq!(crew.len(), 3, "only bots: {crew:?}");
    assert!(
        crew.iter()
            .all(|(_, _, bench, body)| !bench && body.is_some())
    );
    // Nobody shares a number: neither with the players nor with the candidates.
    let sim = &t.server().round.sim;
    let players = [ann, ben].map(|c| sim.character_info(c).expect("a person").id);
    let mut numbers: Vec<u16> = players.to_vec();
    numbers.extend(offered.iter().map(|o| o.0));
    numbers.extend(crew.iter().map(|m| m.0));
    let all = numbers.len();
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), all, "{numbers:?}");
    let limit = act(&mut t, 0, |view| hiring::crew_size(view));
    assert_eq!(limit, 5, "a client counts the players");

    // ---- hiring ----
    let [first, second, third] = [0, 1, 2].map(|i| offered[i].clone());
    // The engineer may not, not even at the desk.
    visit(&mut t, ben, InteractionType::Crew);
    t.run(0.5);
    act(&mut t, 1, |view| {
        assert!(!view.campaign.rights.hire, "his window would not offer it");
        assert!(hiring::add_pending(view, first.0, false));
    });
    t.run(1.0);
    assert_eq!(assert_same(&mut t, "refused").0, offered);
    // The captain may, but not from afar.
    act(&mut t, 0, |view| {
        assert!(view.campaign.rights.hire);
        assert!(hiring::add_pending(view, first.0, false));
    });
    t.run(1.0);
    assert_eq!(assert_same(&mut t, "from afar").0, offered);
    visit(&mut t, ann, InteractionType::Crew);
    t.run(0.5);
    act(&mut t, 0, |view| {
        for (id, bench) in [(first.0, false), (second.0, true), (third.0, false)] {
            assert!(hiring::add_pending(view, id, bench));
        }
        hiring::remove_pending(view, third.0);
        assert!(bench::toggle(view, first.0));
        assert!(bench::toggle(view, second.0));
        assert!(hiring::rename(view, Named::Pending(first.0), "Rusty"));
    });
    t.run(1.0);
    let now = assert_same(&mut t, "pending").0;
    let how: Vec<_> = now.iter().map(|o| o.4).collect();
    assert_eq!(how[..3], [Some(true), Some(false), None]);
    assert_eq!(now[0].1, "Rusty");
    act(&mut t, 0, |view| {
        let hired = hiring::validate(view, &content);
        assert_eq!(
            hired,
            Hired {
                active: 1,
                bench: 1
            }
        );
    });
    t.run(1.0);
    let (left, crew) = assert_same(&mut t, "hired");
    assert_eq!(left.len(), offered.len() - 2);
    assert_eq!(bank(t.game()), 50_000 - first.3 - second.3);
    let rusty = crew.iter().find(|m| m.1 == "Rusty").expect("hired");
    assert_eq!((rusty.0, rusty.2, rusty.3), (first.0, true, None));

    // ---- the bench, names, dismissals ----
    let bots: Vec<Listed> = { crew.iter() }.filter(|m| m.3.is_some()).cloned().collect();
    let (sitting, gone) = (bots[0].clone(), bots[1].clone());
    act(&mut t, 0, |view| {
        assert!(bench::toggle(view, sitting.0));
        assert!(hiring::rename(view, Named::Crew(sitting.0), "Sleepy"));
        assert!(hiring::fire(view, gone.0));
    });
    t.run(1.0);
    let (_, crew) = assert_same(&mut t, "moved");
    let sleepy = crew.iter().find(|m| m.0 == sitting.0).expect("still there");
    assert_eq!((sleepy.1.as_str(), sleepy.2), ("Sleepy", true));
    assert!(crew.iter().all(|m| m.0 != gone.0));
    let bodies = [sitting.3, gone.3].map(|b| b.expect("in the round"));
    for k in 0..2 {
        act(&mut t, k, |view| {
            let info = view.sim.character_info(bodies[0]).expect("a person");
            assert_eq!(info.name, "Sleepy", "{k}");
            let listed = view.sim.crew_members();
            assert!(
                bodies.iter().all(|b| !listed.contains(b)),
                "{k}: {listed:?}"
            );
            // They stay where they are for the rest of the round.
            assert!(
                bodies
                    .iter()
                    .all(|b| view.sim.character_brief(*b).is_some())
            );
        });
    }
    // Nobody may give a player another name, and a player only once and only after becoming a bot.
    act(&mut t, 0, |view| {
        assert!(hiring::rename(view, Named::Crew(players[1]), "Benjamin"));
    });
    act(&mut t, 1, |view| {
        assert!(hiring::rename(view, Named::Crew(players[1]), "Benjamin"));
    });
    t.run(1.0);
    let sim = &t.server().round.sim;
    assert_eq!(sim.character_info(ben).expect("Ben").name, "Ben");

    // ---- the clinic ----
    there(&mut t, |view| {
        for (affliction, strength) in [("burn", 30.0), ("lacerations", 20.0)] {
            assert!(
                view.sim
                    .apply_affliction(ben, affliction, strength, Some(0), true)
            );
        }
    });
    t.run(1.0);
    let ill = |view: &mut RoundView<'_>| clinic::treatments(view, &content, ben);
    let truth = there(&mut t, ill);
    assert!(truth.len() >= 2, "{truth:?}");
    let patient = act(&mut t, 0, |view| {
        let info = view.sim.character_info(ben).expect("Ben");
        let identity = info.original_identity_hash();
        clinic::told::ask_list(view);
        clinic::told::watch(view, Some(identity), true);
        identity
    });
    t.run(0.5);
    let known = |view: &mut RoundView<'_>| clinic::told::known(view, patient).map(<[_]>::to_vec);
    let told = act(&mut t, 0, known).expect("the server has told");
    let names = |l: &[clinic::Treatment]| -> Vec<String> {
        let mut names: Vec<_> = l.iter().map(|t| t.affliction.clone()).collect();
        names.sort_unstable();
        names
    };
    assert_eq!(names(&told), names(&truth));
    // One treatment, seen by everybody; the server's price counts.
    let mut cheap = told[0].clone();
    (cheap.price, cheap.strength) = (1, 1);
    act(&mut t, 0, |view| clinic::add(view, patient, &[cheap]));
    t.run(0.5);
    let list = |view: &mut RoundView<'_>| clinic::pending(view).cloned().expect("a list");
    let server = there(&mut t, list);
    assert_eq!(server.pending.len(), 1);
    assert_eq!(
        server.pending[0].treatments[0].affliction,
        told[0].affliction
    );
    assert!(server.total() > 1);
    for k in 0..2 {
        assert_eq!(act(&mut t, k, list).pending, server.pending, "{k}");
    }
    act(&mut t, 1, |view| clinic::add_everybody(view, &content));
    t.run(0.5);
    let server = there(&mut t, list);
    assert_eq!(names(&server.pending[0].treatments), names(&truth));
    for k in 0..2 {
        assert_eq!(act(&mut t, k, list).pending, server.pending, "{k}");
    }
    // Ben has no money of his own.
    there(&mut t, |view| {
        view.sim.set_purse(ben, Purse::default());
    });
    act(&mut t, 1, |view| {
        clinic::remove(view, patient, &told[0].affliction);
        assert_eq!(clinic::heal(view, &content), None);
    });
    t.run(0.5);
    let outcomes = [0, 1].map(|k| act(&mut t, k, clinic::told::outcome));
    assert_eq!(outcomes, [None, Some(Healed::TooExpensive)]);
    let server = there(&mut t, list);
    assert_eq!(server.pending[0].treatments.len(), truth.len() - 1);
    let money = bank(t.game());
    act(&mut t, 0, |view| {
        clinic::heal(view, &content);
    });
    t.run(1.5);
    assert_eq!(bank(t.game()), money - server.total());
    assert_eq!(names(&there(&mut t, ill)), [told[0].affliction.clone()]);
    for k in 0..2 {
        assert!(act(&mut t, k, list).pending.is_empty(), "{k}");
        assert_eq!(
            names(&act(&mut t, k, ill)),
            names(&there(&mut t, ill)),
            "{k}"
        );
    }
    let outcomes = [0, 1].map(|k| act(&mut t, k, clinic::told::outcome));
    assert_eq!(outcomes, [Some(Healed::Done), None]);
    // She still looks at him, so she hears that he is better.
    let told = act(&mut t, 0, known).expect("still told");
    assert_eq!(told.len(), 1);

    // ---- a ready check ----
    t.guests[1].session.start_ready_check();
    t.run(0.5);
    let check = |t: &Table, k: usize| t.guests[k].session.ready_check().cloned().expect("asked");
    let hers = check(&t, 0);
    assert_eq!(
        (hers.author.as_str(), hers.own, hers.seconds),
        ("Ben", false, 30)
    );
    assert_eq!((hers.count(), hers.mine), ([1, 2], ReadyAnswer::None));
    assert!(check(&t, 1).own && t.guests[0].ready.is_empty());
    t.guests[0].session.answer_ready_check(false);
    t.run(0.5);
    for k in 0..2 {
        assert_eq!(t.guests[k].ready, [[1, 2]], "{k}");
        assert!(check(&t, k).over);
    }
    // Nobody answers: it ends by itself.
    t.guests[0].session.start_ready_check();
    t.run(28.0);
    assert_eq!(t.guests[1].ready.len(), 1);
    t.run(3.0);
    assert_eq!(t.guests[1].ready[1], [1, 2]);

    // ---- news of the map ----
    let close = |view: &mut RoundView<'_>| {
        let session = view.session.as_deref_mut().expect("the campaign");
        session.map.connections[0].locked = true;
        view.campaign.take_notices();
    };
    for k in 0..2 {
        act(&mut t, k, close);
    }
    there(&mut t, |view| {
        view.campaign.map_news.push(MapNews::Path(0));
    });
    t.run(0.5);
    for k in 0..2 {
        act(&mut t, k, |view| {
            let session = view.session.as_deref().expect("the campaign");
            assert!(!session.map.connections[0].locked, "{k}");
            let notices = view.campaign.take_notices();
            assert!(
                notices.iter().any(|n| matches!(n, RoundNotice::Box(_))),
                "{k}"
            );
        });
    }

    // ---- the journey: who sits, who was hired, who is gone ----
    let (_, crew) = assert_same(&mut t, "before the journey");
    act(&mut t, 0, |view| {
        let map = &view.session.as_deref().expect("the campaign").map;
        let here = map.current_location.expect("a place");
        let road = map.locations[here].connections[0];
        let there = map.connections[road].other(here);
        leave::choose_destination(view, &content, Some(there));
    });
    t.run(2.0);
    let go = ServerCommand::StartRound {
        continue_campaign: false,
    };
    t.command(0, &go);
    t.until("the end of the first round", 5.0, |t| {
        t.guests.iter().all(|g| g.ends.len() == 1)
    });
    let path = t.folder.join("Trip.save");
    let saved = GameSession::load_multiplayer(&path, &path, &content, 1).expect("loads");
    let mut written: Vec<(String, bool)> = { saved.campaign().into_iter() }
        .flat_map(|c| &c.crew.characters)
        .map(|r| (r.name.clone(), r.is_on_reserve_bench))
        .collect();
    written.sort_unstable();
    let mut wanted: Vec<(String, bool)> = crew.iter().map(|m| (m.1.clone(), m.2)).collect();
    wanted.sort_unstable();
    assert_eq!(written, wanted);
    t.all_in_round("the second round");
    t.run(3.0);
    let (_, crew) = assert_same(&mut t, "the next round");
    let mut now: Vec<(String, bool)> = crew.iter().map(|m| (m.1.clone(), m.2)).collect();
    now.sort_unstable();
    assert_eq!(now, wanted);
    // Whoever sits is not here, the others are.
    assert!(crew.iter().all(|m| m.2 == m.3.is_none()), "{crew:?}");
}
