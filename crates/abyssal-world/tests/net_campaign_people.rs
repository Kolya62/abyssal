// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of a multiplayer campaign with hand-written fixtures: hiring
//! into active service and onto the reserve bench, moving between them, the
//! clinic's list for all, and what a client asks for and takes over.
//!
//! Rules: `docs/specs/net-campaign.md` §7, §8.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_sim::sim::characters::health::saved::SavedAffliction;
use abyssal_world::campaign::asks::{CampaignAsk, ClinicAsk, CrewAsk};
use abyssal_world::campaign::round_state::CampaignRole;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::services::clinic::{self, Healed, Treatment};
use abyssal_world::services::hiring::told::{Told, follow};
use abyssal_world::services::hiring::{self, Hired, Named, Pending, bench};
use abyssal_world::session::GameSession;

mod common;
use common::afflictions;
use common::town::{Folder, town, visit};

fn play(content: &RoundContent, s: GameSession, role: CampaignRole) -> BuiltRound {
    let mut round = start_campaign_round(content, s, &JobContext::detached()).unwrap();
    round.campaign.role = role;
    if role != CampaignRole::Client {
        let mut view = round.view();
        hiring::prepare(&mut view, content);
        hiring::number(&mut view);
    }
    round
}

/// Saves the round, loads the save and starts its round.
fn next(content: &Arc<RoundContent>, round: &mut BuiltRound) -> BuiltRound {
    let builder = RoundBuilderImpl::new(Arc::clone(content));
    let save = builder.capture_save(round).unwrap().unwrap();
    let path = save.path.clone();
    save.payload.write(&path, false).unwrap();
    let session = GameSession::load(&path, &path, content, 9).unwrap();
    play(content, session, CampaignRole::Server)
}

fn offered(round: &mut BuiltRound) -> Vec<u16> {
    let view = round.view();
    let offer = hiring::offer(&view).unwrap();
    offer.available.iter().map(|c| c.info.id).collect()
}

/// Everybody's name and whether they sit on the bench.
fn members(round: &mut BuiltRound, content: &RoundContent) -> Vec<(String, bool)> {
    let all = hiring::members(&round.view(), content).into_iter();
    all.map(|m| (m.info.name, m.bench)).collect()
}

fn id_of(round: &mut BuiltRound, content: &RoundContent, name: &str) -> u16 {
    let all = hiring::members(&round.view(), content).into_iter();
    { all }.find(|m| m.info.name == name).unwrap().info.id
}

#[test]
fn some_are_hired_into_service_and_some_onto_the_bench() {
    let c = Arc::new(town());
    let dir = Folder::new("net-hire");
    let mut r = play(&c, visit(&dir, 100_000), CampaignRole::Server);
    let ids = offered(&mut r);
    let mut v = r.view();
    let to = |id, bench| Pending { id, bench };
    // Whoever is not on offer or named twice is left out.
    let wish = [
        to(ids[0], true),
        to(60_000, false),
        to(ids[1], false),
        to(ids[0], false),
    ];
    hiring::set_pending(&mut v, &wish);
    let offer = hiring::offer(&v).unwrap();
    assert_eq!(offer.pending, [to(ids[0], true), to(ids[1], false)]);
    let salaries: i32 = { offer.pending_hires() }.map(|p| p.info.salary).sum();
    let names: Vec<String> = { offer.pending_hires() }
        .map(|p| p.info.name.clone())
        .collect();

    // The last one asks for more trust than there is: the others join all the same.
    let last = *ids.last().unwrap();
    hiring::set_pending(
        &mut v,
        &[to(last, false), to(ids[0], true), to(ids[1], false)],
    );
    let hired = hiring::validate(&mut v, &c);
    assert_eq!(
        hired,
        Hired {
            active: 1,
            bench: 1
        }
    );
    assert_eq!(hiring::offer(&v).unwrap().pending, [to(last, false)]);
    assert_eq!(abyssal_world::services::balance(&v), 100_000 - salaries);
    assert_eq!(hiring::crew_size(&v), 3, "the bench does not count");
    let new: Vec<_> = hiring::members(&v, &c).split_off(2);
    assert_eq!([new[0].info.id, new[1].info.id], [ids[0], ids[1]]);
    assert_eq!([new[0].bench, new[1].bench], [true, false]);
    let salary = new[0].info.salary;
    assert_eq!(hiring::validate(&mut v, &c), Hired::default());
    assert!(salary > 0 && abyssal_world::services::balance(&v) == 100_000 - salaries);

    // Only those in active service are there in the next round.
    let mut n = next(&c, &mut r);
    assert_eq!(n.info.crew.len(), 3);
    let all = members(&mut n, &c);
    assert_eq!(
        all[2..],
        [(names[0].clone(), true), (names[1].clone(), false)]
    );
    // Called into service they come with the round after it.
    let sitting = id_of(&mut n, &c, &names[0]);
    assert!(bench::toggle(&mut n.view(), sitting));
    assert_eq!(n.info.crew.len(), 3);
    let again = next(&c, &mut n);
    assert_eq!(again.info.crew.len(), 4);
}

#[test]
fn whoever_goes_to_the_bench_stays_for_the_round() {
    let c = Arc::new(town());
    let dir = Folder::new("net-bench");
    let mut r = play(&c, visit(&dir, 0), CampaignRole::Server);
    let [ann, bo] = [r.info.crew[0], r.info.crew[1]];
    let ann_id = id_of(&mut r, &c, "Ann");
    assert!(bench::toggle(&mut r.view(), ann_id));
    assert!(!bench::toggle(&mut r.view(), 60_000), "nobody");
    assert!(r.sim.character_brief(ann).unwrap().alive, "still here");
    assert_eq!(hiring::crew_size(&r.view()), 1);
    r.sim.give_experience(ann, 70);
    let mut n = next(&c, &mut r);
    assert_eq!(
        members(&mut n, &c),
        [("Ann".into(), true), ("Bo".into(), false)]
    );
    assert_eq!(n.info.crew.len(), 1);
    let ann_now = &hiring::members(&n.view(), &c)[0];
    assert_eq!(ann_now.info.experience, 70, "saved as she was at the end");
    assert!(ann_now.character.is_none() && ann_now.info.id != 0);

    // Whoever dies on the bench is there again, as before the round; in service they are gone.
    let mut r = play(&c, visit(&dir, 0), CampaignRole::Server);
    let ids = [id_of(&mut r, &c, "Ann"), id_of(&mut r, &c, "Bo")];
    assert!(bench::toggle(&mut r.view(), ids[0]));
    for who in [ann, bo] {
        r.sim.kill_character(who);
    }
    let mut n = next(&c, &mut r);
    assert_eq!(members(&mut n, &c), [("Ann".into(), true)]);
}

#[test]
fn active_service_has_sixteen_places_and_the_bench_any_number() {
    let c = town();
    let dir = Folder::new("net-sixteen");
    let mut s = visit(&dir, 1_000_000);
    let crew = &mut s.campaign_mut().unwrap().crew.characters;
    while crew.len() < hiring::MAX_CREW - 1 {
        crew.push(common::record("Extra", 9, false));
    }
    for _ in 0..20 {
        let mut r = common::record("Sitting", 9, false);
        r.is_on_reserve_bench = true;
        crew.push(r);
    }
    for r in crew.iter_mut() {
        r.species_name = "human".to_owned();
    }
    let mut r = play(&c, s, CampaignRole::Server);
    let ids = offered(&mut r);
    let sitting: Vec<u16> = { hiring::members(&r.view(), &c).into_iter() }
        .filter(|m| m.bench)
        .map(|m| m.info.id)
        .collect();
    let mut v = r.view();
    let to = |id, bench| Pending { id, bench };
    let wish = [to(ids[0], false), to(ids[1], false), to(ids[2], true)];
    hiring::set_pending(&mut v, &wish);
    let pending = hiring::offer(&v).unwrap().pending.clone();
    assert_eq!(pending, [to(ids[0], false), to(ids[2], true)]);
    assert!(!bench::toggle(&mut v, ids[2]), "no room");
    assert!(bench::toggle(&mut v, ids[0]));
    assert!(bench::toggle(&mut v, ids[2]), "now there is");
    hiring::set_pending(&mut v, &[]);
    assert!(bench::toggle(&mut v, sitting[0]));
    assert_eq!(hiring::crew_size(&v), hiring::MAX_CREW);
    assert!(!bench::toggle(&mut v, sitting[1]));
    // On the bench there is always room, and everybody there can be fired.
    hiring::set_pending(&mut v, &[to(ids[3], true)]);
    assert_eq!(
        hiring::validate(&mut v, &c),
        Hired {
            active: 0,
            bench: 1
        }
    );
    assert!(hiring::fire(&mut v, sitting[2]));
    assert_eq!(hiring::members(&v, &c).len(), 15 + 20);
}

/// The server's word to a client.
fn told(server: &mut BuiltRound, content: &RoundContent) -> Told {
    let view = server.view();
    let offer = hiring::offer(&view).unwrap().clone();
    let crew = hiring::members(&view, content).into_iter();
    Told {
        candidates: offer.available,
        pending: offer.pending,
        crew: crew.map(|m| (m.info, m.bench)).collect(),
        renamed: None,
    }
}

fn asks(round: &mut BuiltRound) -> Vec<CampaignAsk> {
    std::mem::take(&mut round.campaign.asks)
}

#[test]
fn a_client_asks_and_believes_the_server() {
    let c = town();
    let dir = Folder::new("net-client");
    let mut server = play(&c, visit(&dir, 100_000), CampaignRole::Server);
    let mut client = play(&c, visit(&dir, 100_000), CampaignRole::Client);
    let [ann, bo] = [client.info.crew[0], client.info.crew[1]];
    hiring::prepare(&mut client.view(), &c);
    assert!(
        hiring::offer(&client.view()).is_none(),
        "it makes nobody up"
    );
    follow(&mut client.view(), &c, told(&mut server, &c));
    let ids = offered(&mut client);
    assert_eq!(ids, offered(&mut server));
    let seen = hiring::members(&client.view(), &c);
    assert_eq!(
        [seen[0].character, seen[1].character],
        [Some(ann), Some(bo)]
    );
    client.campaign.player_characters = vec![ann];
    assert_eq!(hiring::crew_size(&client.view()), 3, "players count here");
    client.campaign.player_characters.clear();

    // The whole list goes out with every change.
    let mut v = client.view();
    let to = |id, bench| Pending { id, bench };
    assert!(hiring::add_pending(&mut v, ids[0], true));
    assert!(hiring::add_pending(&mut v, ids[1], false));
    assert!(bench::toggle(&mut v, ids[1]));
    assert_eq!(
        hiring::validate(&mut v, &c),
        Hired {
            active: 1,
            bench: 1
        }
    );
    assert_eq!(hiring::validate(&mut v, &c), Hired::default(), "asked once");
    assert!(hiring::rename(&mut v, Named::Crew(9), " Rusty "));
    let crew = |a| CampaignAsk::Crew(a);
    let wanted = vec![to(ids[0], true), to(ids[1], false)];
    let rename = CrewAsk::Rename {
        info: 9,
        name: "Rusty".into(),
        in_crew: true,
    };
    let bench = CrewAsk::Bench {
        info: ids[1],
        pending: true,
    };
    assert_eq!(
        asks(&mut client),
        [
            crew(CrewAsk::Pending(wanted[..1].to_vec())),
            crew(CrewAsk::Pending(wanted)),
            crew(bench),
            crew(CrewAsk::Hire { left: Vec::new() }),
            crew(rename),
        ]
    );
    // It has not paid: the server does that.
    assert_eq!(abyssal_world::services::balance(&client.view()), 100_000);

    // Ann goes to the bench and gets another name, Bo is fired.
    let [ann_id, bo_id] = ["Ann", "Bo"].map(|n| id_of(&mut server, &c, n));
    assert!(bench::toggle(&mut server.view(), ann_id));
    assert!(hiring::rename(
        &mut server.view(),
        Named::Crew(ann_id),
        "Annie"
    ));
    assert!(hiring::fire(&mut server.view(), bo_id));
    let news = Told {
        renamed: Some((ann_id, "Annie".into())),
        ..told(&mut server, &c)
    };
    // Both are bots here.
    client.sim.set_controlled(None);
    follow(&mut client.view(), &c, news);
    assert_eq!(members(&mut client, &c), [("Annie".into(), true)]);
    assert_eq!(client.sim.character_info(ann).unwrap().name, "Annie");
    assert!(client.sim.crew_members().is_empty(), "nobody is in service");
}

fn hospital() -> RoundContent {
    let mut c = town();
    Arc::make_mut(&mut c.characters).afflictions = Arc::new(afflictions());
    c
}

fn treatment(affliction: &str, strength: u16, price: u16) -> Treatment {
    Treatment {
        affliction: affliction.to_owned(),
        strength,
        price,
        vitality: 0,
    }
}

#[test]
fn the_server_looks_up_what_a_client_wants_treated() {
    let c = hospital();
    let dir = Folder::new("net-clinic");
    let mut server = play(&c, visit(&dir, 100_000), CampaignRole::Server);
    let ann = server.info.crew[0];
    let hurt = |round: &mut BuiltRound| {
        let list = [("burn", 40.0), ("bloodloss", 20.0)];
        let saved = list.map(|(identifier, strength)| SavedAffliction {
            limb: None,
            identifier: identifier.into(),
            strength,
        });
        let errors = round.sim.load_saved_health(round.info.crew[0], &saved, "");
        assert!(errors.is_empty(), "{errors:?}");
    };
    hurt(&mut server);
    let number = server.sim.character_info(ann).unwrap().id;
    let id = i32::from(number);
    let mut v = server.view();
    let truth = clinic::told::examine(&v, &c, id).unwrap();
    assert_eq!(truth.0, number);
    assert!(!truth.1.is_empty() && truth.1.iter().all(|t| t.price > 0));
    let first = truth.1[0].affliction.clone();
    assert!(clinic::told::examine(&v, &c, 60_000).is_none());
    assert!(clinic::told::put(&mut v, &c, id, &["rash".into()]).is_none());
    assert!(clinic::told::put(&mut v, &c, 60_000, std::slice::from_ref(&first)).is_none());
    let entry = clinic::told::put(&mut v, &c, id, &["rash".into(), first.clone()]).unwrap();
    assert_eq!(entry.1, truth.1[..1], "strength and price are the server's");
    assert_eq!(clinic::told::list(&v), std::slice::from_ref(&entry));

    // A client waits for the answer.
    let mut client = play(&c, visit(&dir, 100_000), CampaignRole::Client);
    hurt(&mut client);
    let patient = clinic::patients(&client.view())[0].identity;
    let mut w = client.view();
    clinic::add(&mut w, patient, &[treatment(&first, 1, 1)]);
    assert!(clinic::pending(&w).unwrap().pending.is_empty());
    clinic::told::follow(&mut w, vec![(id, entry.1.clone())], false);
    assert_eq!(
        clinic::pending(&w).unwrap().total(),
        i32::from(entry.1[0].price)
    );
    // One more of the same patient: the server replaces the entry, so all of it is sent.
    clinic::add(&mut w, patient, &[treatment("other", 2, 2)]);
    clinic::remove(&mut w, patient, "unknown");
    clinic::remove(&mut w, patient, &first);
    assert_eq!(clinic::heal(&mut w, &c), None);
    clinic::told::watch(&mut w, Some(patient), false);
    clinic::told::watch(&mut w, Some(patient), false);
    clinic::told::heard(&mut w, id, truth.1.clone());
    assert_eq!(clinic::told::known(&w, patient), Some(&truth.1[..]));
    clinic::told::watch(&mut w, None, false);
    assert_eq!(clinic::told::known(&w, patient), None);
    let clinic = |a| CampaignAsk::Clinic(a);
    let both = vec![entry.1[0].clone(), treatment("other", 2, 2)];
    assert_eq!(
        asks(&mut client),
        [
            clinic(ClinicAsk::Put(number, vec![treatment(&first, 1, 1)])),
            clinic(ClinicAsk::Put(number, both)),
            clinic(ClinicAsk::Remove(number, entry.1[0].clone())),
            clinic(ClinicAsk::Heal),
            clinic(ClinicAsk::Watch(number)),
            clinic(ClinicAsk::Unwatch),
        ]
    );

    // The server is paid and heals; the client heals its copy and tells only who has paid.
    let before = abyssal_world::services::balance(&server.view());
    let price = i32::from(entry.1[0].price);
    assert_eq!(clinic::heal(&mut server.view(), &c), Some(Healed::Done));
    assert_eq!(
        abyssal_world::services::balance(&server.view()),
        before - price
    );
    let mut w = client.view();
    clinic::told::healed(&mut w, Healed::Done, false);
    assert_eq!(clinic::told::outcome(&mut w), None);
    assert!(clinic::pending(&w).unwrap().pending.is_empty());
    let left = |round: &mut BuiltRound| {
        let patient = round.info.crew[0];
        let mut all = clinic::treatments(&round.view(), &c, patient).into_iter();
        all.any(|t| t.is(&first))
    };
    assert!(!left(&mut server) && !left(&mut client));
    let mut w = client.view();
    clinic::told::healed(&mut w, Healed::TooExpensive, true);
    assert_eq!(clinic::told::outcome(&mut w), Some(Healed::TooExpensive));
    assert_eq!(clinic::told::outcome(&mut w), None, "once");
}
