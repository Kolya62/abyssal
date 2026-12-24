// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The DLC's outpost while the player is there: counted when the round
//! starts and when it is left (`docs/specs/home-harbor/02-resources.md` §14).

#![allow(clippy::unwrap_used, clippy::print_stderr)]

mod install;

use abyssal_config::CampaignSettings;
use abyssal_sim::EntityId;
use abyssal_world::flow::JobContext;
use abyssal_world::home_harbor::counting::depart;
use abyssal_world::missions::RoundMission;
use abyssal_world::round::{BuiltRound, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};
use install::{Scratch, content};

const COUNTED: [&str; 8] = [
    "bunks",
    "doctors",
    "guards",
    "currentpopulation",
    "lightamount",
    "reactor",
    "qualityleisurehullcount",
    "happiness",
];

fn new_session(content: &abyssal_world::round::RoundContent, scratch: &Scratch) -> GameSession {
    let root = std::path::PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").unwrap());
    let setup = NewCampaignSetup {
        sub: root.join("Content/Submarines/Dugong.sub"),
        save_path: scratch.0.join("harbor.save"),
        seed: "harbor".to_owned(),
        settings: CampaignSettings {
            tutorial_enabled: false,
            ..CampaignSettings::default()
        },
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
        appearance: Vec::new(),
    };
    GameSession::new_campaign(setup, content, 3).unwrap()
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn an_outpost_is_counted_when_somebody_comes_and_goes() {
    let content = content();
    let scratch = Scratch::new("harbor-round");
    let session = new_session(&content, &scratch);
    let before = session.map.current_location.unwrap();
    let amounts = |s: &GameSession| {
        let l = &s.map.locations[before];
        l.outpost.as_ref().unwrap().amounts(&content.map, l, before)
    };
    let print = |what: &str, all: &[(String, f32)]| {
        let shown: Vec<_> = all
            .iter()
            .filter(|(id, _)| COUNTED.contains(&id.as_str()))
            .collect();
        eprintln!("{what}: {shown:?}");
    };
    let unseen = amounts(&session);
    print("nobody was there", &unseen);
    let mut round: BuiltRound =
        start_campaign_round(&content, session, &JobContext::detached()).unwrap();
    let there = amounts(round.session.as_ref().unwrap());
    print("the player is there", &there);
    let changed: Vec<_> = there
        .iter()
        .zip(&unseen)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| (a.0.as_str(), b.1, a.1))
        .collect();
    eprintln!("{} changed: {changed:?}", changed.len());
    let of = |id: &str| there.iter().find(|(i, _)| i == id).unwrap().1;
    assert!(changed.len() > 5);
    assert!((1.0..=100.0).contains(&of("lightamount")));
    let session = round.session.as_ref().unwrap();
    let outpost = session.map.locations[before].outpost.as_ref().unwrap();
    assert!(outpost.devices.as_ref().unwrap().len() > 20);
    for _ in 0..60 {
        round.sim.tick();
    }
    depart(&mut round.view(), &content.map);
    let left = amounts(round.session.as_ref().unwrap());
    print("the player leaves", &left);
    // Nobody touched anything: the goods are what they were.
    const GOODS: [&str; 5] = [
        "goods_toolsequipment",
        "goods_essentials",
        "food",
        "rawfish",
        "basicfuel",
    ];
    let of = |all: &[(String, f32)], id: &str| all.iter().find(|(i, _)| i == id).unwrap().1;
    for id in GOODS {
        let (a, b) = (of(&there, id), of(&left, id));
        assert!((a - b).abs() < 1.0, "{id}: {a} / {b}");
    }
    // The player takes three tools away.
    let sub = round.level.start_outpost.unwrap();
    let stock = round.sim.stock_items(&[sub]);
    let tool = |i: &&abyssal_sim::sim::supplies::stock::StockItem| {
        let p = &content.prefabs.items[i.prefab];
        ["wrench", "screwdriver"].contains(&p.identifier.as_str())
    };
    let taken: Vec<_> = stock.iter().filter(tool).take(3).map(|i| i.id).collect();
    assert_eq!(taken.len(), 3);
    for id in taken {
        round.sim.remove_item(id);
    }
    depart(&mut round.view(), &content.map);
    let session = round.session.as_ref().unwrap();
    let after = amounts(session);
    let lost = of(&left, "goods_toolsequipment") - of(&after, "goods_toolsequipment");
    eprintln!("three tools gone: {lost} less");
    assert!(lost > 0.0);
    let stock = session.map.locations[before].outpost.as_ref().unwrap();
    let lines = &stock.stock.as_ref().unwrap().log.steps()[0].1;
    let key = "EconomyLog.PlayerResourceTransfer.Decreasing";
    assert!(lines.iter().any(|l| l.text_key() == key), "{lines:?}");
}

fn saved(
    content: &abyssal_world::round::RoundContent,
    scratch: &Scratch,
    name: &str,
) -> Option<GameSession> {
    let Some(folder) = std::env::var_os("ABYSSAL_DLC_JOURNEY") else {
        eprintln!("skipped: ABYSSAL_DLC_JOURNEY is not set");
        return None;
    };
    let file = std::path::PathBuf::from(folder).join(name);
    let save = scratch.0.join("copy.save");
    Some(GameSession::load(&file, &save, content, 3).unwrap())
}

/// The missions of a journey bring the money and experience they brought in
/// the original: `before.save` and `after.save` of a folder
/// (`ABYSSAL_DLC_JOURNEY`), one journey apart, with every mission completed
/// and nothing bought.
#[test]
#[ignore = "needs the game install and two saves of the original (ABYSSAL_DLC_JOURNEY)"]
fn missions_pay_what_the_original_pays() {
    let content = content();
    let scratch = Scratch::new("harbor-journey");
    let Some(before) = saved(&content, &scratch, "before.save") else {
        return;
    };
    let after = saved(&content, &scratch, "after.save").unwrap();
    let experience = |s: &GameSession| {
        let crew = &s.campaign().unwrap().crew.characters;
        crew.iter().map(|c| c.experience_points).collect::<Vec<_>>()
    };
    let money = |s: &GameSession| s.campaign().unwrap().wallet.balance;
    let theirs = (
        money(&after) - money(&before),
        experience(&after)[0] - experience(&before)[0],
    );
    let settings = before.settings();
    let round = start_campaign_round(&content, before, &JobContext::detached()).unwrap();
    let level = round.campaign.level.data.as_ref().unwrap();
    let biome = content
        .map
        .level
        .biome(&level.biome)
        .unwrap()
        .mission_experience;
    let mut ours = (0, 0);
    // The crew left the beacon by the way alone.
    let chosen = |m: &&RoundMission| m.mission.prefab.identifier != "beacon";
    for m in round.campaign.missions.list.iter().filter(chosen) {
        let reward = m.base_reward().unwrap();
        let xp = abyssal_world::missions::result::experience(
            &m.mission,
            reward,
            settings.experience_reward_multiplier,
            biome,
        );
        eprintln!(
            "{}: {reward} mk, {xp} experience",
            m.mission.prefab.identifier
        );
        ours.0 += m.reward(settings.mission_reward_multiplier).unwrap().total;
        ours.1 += xp as i32;
    }
    assert_eq!(ours, theirs);
}

/// The devices the original counted at the outpost of `there.save`, against
/// those of our round from the same save.
#[test]
#[ignore = "needs the game install with the DLC and a save of the original (ABYSSAL_DLC_JOURNEY)"]
fn the_devices_are_the_originals() {
    let content = content();
    let scratch = Scratch::new("harbor-devices");
    let Some(session) = saved(&content, &scratch, "there.save") else {
        return;
    };
    let here = session.map.current_location.unwrap();
    let devices = |s: &GameSession| {
        let outpost = s.map.locations[here].outpost.as_ref().unwrap();
        outpost.devices.clone().expect("somebody was there")
    };
    let theirs = devices(&session);
    let round = start_campaign_round(&content, session, &JobContext::detached()).unwrap();
    let ours = devices(round.session.as_ref().unwrap());
    let mut all: Vec<usize> = theirs.keys().chain(ours.keys()).copied().collect();
    all.sort_unstable();
    all.dedup();
    let count = |i: &usize| [&theirs, &ours].map(|d| d.get(i).copied().unwrap_or(0));
    let other: Vec<_> = all
        .iter()
        .map(|i| (&content.prefabs.items[*i], count(i)))
        .filter(|(_, [a, b])| a != b)
        .collect();
    let names: Vec<_> = other.iter().map(|(p, n)| (&p.identifier, n)).collect();
    let [a, b] = [&theirs, &ours].map(|d| d.values().sum::<i32>());
    eprintln!(
        "{} kinds, {a} / {b} devices, {} differ: {names:?}",
        all.len(),
        names.len()
    );
    // What can be carried is a matter of chance.
    const CARRIED: [&str; 3] = ["smallitem", "mediumitem", "largeitem"];
    const AMMO: [&str; 3] = [
        "coilgunammobox",
        "coilgunharpoonbox_strong",
        "nucleargunbolt",
    ];
    let fixed = |p: &abyssal_content::prefabs::ItemPrefab| {
        let carried = p.tags.iter().any(|t| CARRIED.contains(&t.as_str()));
        !carried && !AMMO.contains(&p.identifier.as_str())
    };
    let wrong: Vec<_> = other
        .iter()
        .filter(|(p, _)| fixed(p))
        .map(|(p, n)| (&p.identifier, n))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    // Clothes of the inhabitants and a few loose things.
    let off: i32 = other.iter().map(|(_, [a, b])| (a - b).abs()).sum();
    assert!(off < 25, "{off} items");
}

/// An event makes the outpost the player's while the crew is there.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn an_outpost_becomes_the_players() {
    use abyssal_world::campaign::RoundNotice;
    let content = content();
    let scratch = Scratch::new("harbor-claim");
    let mut round = start_campaign_round(
        &content,
        new_session(&content, &scratch),
        &JobContext::detached(),
    )
    .unwrap();
    round.campaign.content = Some(std::sync::Arc::new(content));
    let content = round.campaign.content.clone().unwrap();
    let here = round
        .session
        .as_ref()
        .unwrap()
        .map
        .current_location
        .unwrap();
    // The DLC brings an event for trying it out.
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let session = round.session.as_ref().unwrap();
    let l = &session.map.locations[here];
    assert_eq!(l.location_type, "PlayerOutpost");
    let outpost = l.outpost.as_ref().unwrap();
    assert!(outpost.player_owned && outpost.devices.is_some());
    assert!(session.home_harbor.as_ref().unwrap().has_owned);
    assert!(round.campaign.team1_outpost);
    let told =
        round.campaign.notices.iter().any(
            |n| matches!(n, RoundNotice::Message(m) if m.header != "outpostclaimedpopup.title"),
        );
    assert!(told, "{:?}", round.campaign.notices);
}

/// What an outpost consists of, counted by kind; places are measured from
/// its lowest left corner.
fn parts(round: &BuiltRound) -> std::collections::BTreeMap<String, usize> {
    use abyssal_sim::EntityKind;
    let content = round.campaign.content.as_ref().unwrap();
    let sub = round.level.start_outpost.unwrap();
    let entities = &round.records.submarines[sub].entities;
    let hulls = entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)));
    let corner = hulls.clone().fold([i32::MAX; 2], |c, e| {
        [c[0].min(e.rect.x), c[1].min(e.rect.bottom())]
    });
    let mut out = std::collections::BTreeMap::new();
    let mut add = |what: String, r: &abyssal_sim::Rect| {
        let at = [r.x - corner[0], r.y - corner[1], r.w, r.h];
        *out.entry(format!("{what} {at:?}")).or_default() += 1;
    };
    for e in entities {
        let off = if e.disabled { "off " } else { "" };
        match &e.kind {
            EntityKind::Structure(s) => {
                let id = &content.prefabs.structures[s.prefab].identifier;
                add(format!("{off}{id}"), &e.rect);
            }
            EntityKind::Hull(h) => add(format!("{off}hull {}", h.room_name), &e.rect),
            EntityKind::Gap(g) => add(format!("{off}gap {}", g.horizontal), &e.rect),
            EntityKind::WayPoint(w) => {
                let to = [w.gap.is_some(), w.ladder.is_some()];
                let mut r = e.rect;
                (r.w, r.h) = (0, 0);
                add(
                    format!("{off}waypoint {} {} {to:?}", w.spawn, e.links.len()),
                    &r,
                );
            }
            EntityKind::Item(_) | EntityKind::LinkedSub(_) => {}
        }
    }
    // Things as they are now.
    let items = abyssal_world::campaign::capture::ItemIndex::new(round.sim.item_saves());
    let mut there = std::collections::HashSet::new();
    for it in items.iter() {
        if items.holder(it.id).is_some() || items.root_sub(it.id) != Some(sub) {
            continue;
        }
        there.insert(it.id);
        let inside = matches!(
            it.place,
            abyssal_sim::sim::item_view::ItemPlace::Container { .. }
        );
        let id = &it.identifier;
        let r = if inside || it.body.is_some() {
            Default::default()
        } else {
            abyssal_sim::Rect {
                x: it.rect.x - corner[0],
                y: it.rect.y - corner[1],
                ..Default::default()
            }
        };
        let at = [r.x, r.y];
        *out.entry(format!("item {id} {inside} {at:?}")).or_default() += 1;
    }
    let (panels, wires) = round.sim.wiring_save();
    let links: usize = panels
        .iter()
        .filter(|p| there.contains(&p.item))
        .flat_map(|p| &p.connections)
        .map(|c| c.links.len())
        .sum();
    out.insert("connected wire ends".to_owned(), links);
    let nodes: usize = wires
        .iter()
        .filter(|w| there.contains(&w.item))
        .map(|w| w.nodes.len())
        .sum();
    out.insert("wire nodes".to_owned(), nodes);
    out
}

fn compare(
    a: &std::collections::BTreeMap<String, usize>,
    b: &std::collections::BTreeMap<String, usize>,
) -> usize {
    let mut off = 0;
    for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        let (x, y) = (a.get(key).copied(), b.get(key).copied());
        if x != y {
            off += 1;
            if off < 40 {
                eprintln!("{key}: {x:?} / {y:?}");
            }
        }
    }
    off
}

/// The player's outpost is the same one after a save, not a new one.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn the_players_outpost_stays_as_it_was_built() {
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-built");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    assert!(round.campaign.team1_outpost);
    let first = parts(&round);
    let mut before = round.level.start_outpost_record().unwrap().clone();
    let mut last = first;
    for turn in 0..2 {
        let request = builder.capture_save(&mut round).unwrap().unwrap();
        let path = request.path.clone();
        request.payload.write(&path, false).unwrap();
        let session = GameSession::load(&path, &path, &content, 5).unwrap();
        let here = session.map.current_location.unwrap();
        let outpost = session.map.locations[here].outpost.as_ref().unwrap();
        assert!(outpost.player_owned);
        eprintln!("turn {turn}: {:?}", outpost.building);
        let now = builder
            .start_round(session, &JobContext::detached())
            .unwrap();
        let record = now.level.start_outpost_record().unwrap().clone();
        assert!(record.loaded, "generated again");
        let sub = &now.records.submarines[record.submarine];
        eprintln!("issues: {:?} {:?}", sub.issues, now.level.warnings);
        assert_eq!(record.modules.len(), before.modules.len());
        for (a, b) in record.modules.iter().zip(&before.modules) {
            assert_eq!(
                (&a.file, a.index, a.previous),
                (&b.file, b.index, b.previous)
            );
            assert_eq!((a.own_side, a.used_sides), (b.own_side, b.used_sides));
            assert_eq!((a.walls, a.hulls, a.visible), (b.walls, b.hulls, b.visible));
            assert_eq!(a.hallway, b.hallway, "{}", a.file);
            assert_eq!(a.gaps.len(), b.gaps.len());
            assert_eq!(a.this_gap.is_some(), b.this_gap.is_some());
        }
        let parts = parts(&now);
        let off = compare(&last, &parts);
        eprintln!("turn {turn}: {} kinds, {off} differ", parts.len());
        // Once what belongs to the faction it had is put away, nothing
        // changes but some of the goods.
        assert!(off < [40, 5][turn], "{off}");
        (last, before, round) = (parts, record, now);
        for _ in 0..60 {
            round.sim.tick();
        }
    }
}

/// What makes resources in a city, as the original has listed it.
#[test]
#[ignore = "needs the game install with the DLC and a save made with it"]
fn the_generators_are_the_originals() {
    let content = content();
    let scratch = Scratch::new("harbor-makers");
    let Some(session) = saved(&content, &scratch, "there.save") else {
        return;
    };
    let here = session.map.current_location.unwrap();
    let list = |s: &GameSession| {
        let o = s.map.locations[here].outpost.as_ref().unwrap();
        let mut all: Vec<String> = { o.generators.iter() }
            .map(|g| {
                let e = g.save();
                let of = |n: &str| e.attr(n).unwrap_or("-").to_owned();
                let made: Vec<_> = { e.children_named("producedresource") }
                    .map(|p| {
                        let items = p
                            .children
                            .iter()
                            .map(|i| format!("{:?}/{:?}", i.attr("item"), i.attr("weight")));
                        let items: Vec<_> = items.collect();
                        let of = |n: &str| p.attr(n).unwrap_or("").to_owned();
                        let next = of("upcomingamountsschedule");
                        format!("{} {} [{next}] {items:?}", of("identifier"), of("amount"))
                    })
                    .collect();
                let names = [
                    "isactive",
                    "producedresourcessetbycomponent",
                    "isworkstation",
                    "showoninterfaceidentifier",
                    "maximumrecipespertick",
                    "skillidentifier",
                    "itemprefabidentifier",
                    "itemcomponentname",
                    "itemcomponentindex",
                    "logtexttag",
                ];
                let kept: Vec<String> = names.iter().map(|n| of(n)).collect();
                format!("{} {made:?}", kept.join(" "))
            })
            .collect();
        all.sort();
        all
    };
    let theirs = list(&session);
    let last = session.home_harbor.as_ref().unwrap().last_id;
    let mut round = start_campaign_round(&content, session, &JobContext::detached()).unwrap();
    let ours = list(round.session.as_ref().unwrap());
    let now = round.sim.last_maker_id().unwrap();
    eprintln!(
        "{} theirs, {} ours, ids {last} -> {now}",
        theirs.len(),
        ours.len()
    );
    let missing: Vec<_> = theirs.iter().filter(|t| !ours.contains(t)).collect();
    let more: Vec<_> = ours.iter().filter(|t| !theirs.contains(t)).collect();
    eprintln!("missing: {missing:#?}\nmore: {more:#?}");
    assert!(missing.is_empty() && more.is_empty());
    assert_eq!(theirs.len(), ours.len());
}

/// As the game's view does it (`view/crew.rs`).
fn give_orders(round: &mut BuiltRound) {
    let root = std::path::PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").unwrap());
    let mut orders = abyssal_content::orders::OrderPrefabs::default();
    for file in ["Content/Orders.xml", "DLC/Home & Harbor/Content/Orders.xml"] {
        let doc = std::fs::read_to_string(root.join(file)).unwrap();
        let doc = abyssal_xml::Document::parse(doc.trim_start_matches('\u{feff}')).unwrap();
        orders.add_file(&doc.root);
    }
    round.sim.set_order_prefabs(std::sync::Arc::new(orders));
}

/// People of the player's outpost: put to work, they work, are there again
/// after a save, and make things while the player is away.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn people_work_in_the_players_outpost() {
    use abyssal_sim::sim::ai::HumanAis;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-people");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    let run = |round: &mut BuiltRound, ticks: usize| {
        for _ in 0..ticks {
            round.sim.tick();
            abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
        }
    };
    give_orders(&mut round);
    run(&mut round, 5);
    round.sim.start_event("testoutpostownership").unwrap();
    run(&mut round, 30);
    let people: Vec<_> = round
        .campaign
        .dwellers
        .iter()
        .map(|d| d.character)
        .collect();
    let sub = round.level.start_outpost.unwrap();
    let stations: Vec<_> = { round.sim.makers(&[sub]).into_iter() }
        .filter(|m| m.def.station().is_some())
        .collect();
    let names: Vec<_> = { stations.iter() }
        .map(|m| (m.def.origin.item.as_str(), m.id))
        .collect();
    eprintln!("{} people, stations {names:?}", people.len());
    assert!(people.len() > 4 && !stations.is_empty());
    let mut at_work = Vec::new();
    for (who, s) in people.iter().zip(&stations) {
        assert!(round.sim.set_workplace(*who, Some(s.item)).is_none());
        at_work.push((*who, s.id, s.def.origin.item.clone()));
    }
    // They are called after their work; the manager has something to say
    // while at work (the event waits for 5 s first), and the base game's
    // events find them by their tag.
    run(&mut round, 330);
    let titles: Vec<_> = { at_work.iter() }
        .map(|(who, ..)| round.sim.work_title(*who).map(str::to_owned))
        .collect();
    eprintln!("titles {titles:?}");
    assert!(titles.iter().flatten().count() > 0);
    let speaks = |r: &BuiltRound, who: EntityId| {
        let all = r.sim.event_snapshot().interactions;
        all.iter().any(|(npc, talk)| *npc == who && *talk)
    };
    let manager = { stations.iter() }
        .zip(&people)
        .find(|(s, _)| s.def.station().is_some_and(|s| s.talk.is_some()));
    if let Some((s, who)) = manager {
        let (event, tag) = s.def.station().unwrap().talk.clone().unwrap();
        assert!(speaks(&round, *who), "{event}: {who:?} says nothing");
        assert_eq!(round.sim.event_targets(&event, &tag).len(), 1);
        round.sim.set_workplace(*who, None);
        run(&mut round, 5);
        assert!(!speaks(&round, *who), "{event}: they still talk");
        assert!(round.sim.event_targets(&event, &tag).is_empty());
        assert_eq!(round.sim.work_title(*who), None);
        round.sim.set_workplace(*who, Some(s.item));
        run(&mut round, 330);
        assert!(speaks(&round, *who), "{event}: not again");
    }
    let job = |r: &BuiltRound, id| {
        let j = r.sim.character_info(id).unwrap().job.clone().unwrap();
        j.prefab.identifier.clone()
    };
    for (who, id, item) in &at_work {
        eprintln!(
            "{item} {id}: {} is {} at work and {} at home",
            round.sim.character_info(*who).unwrap().name,
            job(&round, *who),
            round.sim.own_job(*who).unwrap().prefab.identifier
        );
    }
    let show = |r: &BuiltRound| {
        for (who, _, item) in &at_work {
            let e = r.sim.world().resource::<abyssal_sim::sim::EntityIndex>();
            let ais = r.sim.world().resource::<HumanAis>();
            let ai = ais.0.get(&e.get(*who).unwrap()).and_then(|c| {
                let o = c.manager.current_objective()?;
                let mut chain = vec![format!("{} {:.0}", o.identifier, o.priority)];
                let mut at = o;
                while let Some(s) = at.subs.first() {
                    chain.push(s.identifier.clone());
                    at = s;
                }
                Some(chain.join(" > "))
            });
            let at = r.sim.character_brief(*who).unwrap().position;
            let station = stations
                .iter()
                .find(|s| s.def.origin.item == *item)
                .unwrap();
            let to = r.sim.item_draw_state(station.item).unwrap().rect.center();
            let o = r.sim.physics().submarine_world_position(sub).unwrap();
            let d = [at[0] - to[0] - o[0], at[1] - to[1] - o[1]];
            eprintln!("  {item}: {ai:?}, off {d:.0?}");
        }
    };
    run(&mut round, 700);
    show(&round);
    let busy = |r: &BuiltRound| {
        let ais = r.sim.world().resource::<HumanAis>();
        let e = r.sim.world().resource::<abyssal_sim::sim::EntityIndex>();
        let works = |who| {
            let c = ais.0.get(&e.get(who).unwrap());
            let o = c.and_then(|c| c.manager.current_objective());
            o.is_some_and(|o| o.identifier == "operateworkstation")
        };
        at_work.iter().filter(|(who, ..)| works(*who)).count()
    };
    assert!(busy(&round) + 2 >= at_work.len());
    // A save, and the outpost again.
    let known = |r: &BuiltRound| -> Vec<(String, String, String, i32)> {
        let mut all: Vec<_> = { r.campaign.dwellers.iter() }
            .map(|d| {
                let id = d.character;
                let at = r.sim.workplace(id).map_or(0, |w| w.1);
                let own = r.sim.own_job(id).unwrap().prefab.identifier.clone();
                let name = r.sim.character_info(id).unwrap().name.clone();
                (name, own, job(r, id), at)
            })
            .collect();
        all.sort();
        all
    };
    let before = known(&round);
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let mut session = GameSession::load(&path, &path, &content, 5).unwrap();
    session.map.world_step_count += 6;
    let here = session.map.current_location.unwrap();
    let outpost = session.map.locations[here].outpost.as_ref().unwrap();
    assert_eq!(outpost.dwellers.count(), Some(people.len() as i32));
    let working = outpost.generators.iter().filter(|g| g.active).count();
    eprintln!(
        "{} of {} generators work",
        working,
        outpost.generators.len()
    );
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    let again: Vec<_> = {
        round
            .sim
            .makers(&[round.level.start_outpost.unwrap()])
            .into_iter()
    }
    .filter(|m| m.def.station().is_some())
    .map(|m| (m.def.origin.item.clone(), m.id))
    .collect();
    let kept: Vec<_> = { round.campaign.dwellers.iter() }
        .map(|d| d.data.station)
        .collect();
    eprintln!(
        "stations {again:?}, people at {kept:?}, issues {:?}",
        round.info.issues
    );
    assert_eq!(known(&round), before);
    // They are where they work.
    for d in &round.campaign.dwellers {
        let Some((item, _)) = round.sim.workplace(d.character) else {
            continue;
        };
        let sub = round.level.start_outpost.unwrap();
        let o = round.sim.physics().submarine_world_position(sub).unwrap();
        let to = round.sim.item_draw_state(item).unwrap().rect.center();
        let at = round.sim.character_brief(d.character).unwrap().position;
        assert!((at[0] - to[0] - o[0]).abs() < 60.0, "{at:?} {to:?} {o:?}");
        let info = round.sim.outpost_npc(d.character).unwrap();
        eprintln!("{:?} {:?} {}", info.service, info.merchant, d.data.station);
    }
    // It has got dirty meanwhile, but for what the mechanic cleans; the
    // rooms are dry, so only oil can lie there.
    let away = round.session.as_ref().unwrap().map.locations[here]
        .outpost
        .as_ref();
    assert_eq!(away.unwrap().steps_away, 6);
    let outpost = round.level.start_outpost.unwrap();
    assert_eq!(round.sim.machines_maintained(outpost), 20);
    let room = round
        .sim
        .hull_snapshots()
        .iter()
        .find(|h| h.sub == outpost)
        .unwrap()
        .id;
    assert!(round.sim.painted_cells().is_empty());
    round.sim.soil_hull(room, 0.3);
    let cells = round.sim.painted_cells();
    assert!(!cells.is_empty() && cells.iter().all(|c| c.sub == outpost));
    // World steps while the player is away.
    depart(&mut round.view(), &content.map);
    abyssal_world::home_harbor::dwellers::leave(&mut round.view(), &content);
    let session = round.session.as_mut().unwrap();
    let goods = |s: &GameSession| {
        let l = &s.map.locations[here];
        let all = l.outpost.as_ref().unwrap().amounts(&content.map, l, here);
        all.into_iter()
            .find(|(i, _)| i == "workstation_goods")
            .unwrap()
            .1
    };
    let skill = |s: &GameSession| -> f32 {
        let o = s.map.locations[here].outpost.as_ref().unwrap();
        { o.dwellers.list.iter() }
            .map(|d| d.skill(&d.learns.0))
            .sum()
    };
    let (g, k) = (goods(session), skill(session));
    let mut rng = abyssal_core::random::MtRandom::from_u32(3);
    let mut points = 0;
    for _ in 0..4 {
        points += abyssal_world::home_harbor::outpost::world_step(
            &mut session.map,
            &content.map,
            &|_| false,
            &mut rng,
        );
    }
    eprintln!(
        "goods {g} -> {}, skill {k} -> {}, {points} points",
        goods(session),
        skill(session)
    );
    assert!(skill(session) > k && points > 0);
}

/// A module that was ordered stands at the outpost when it is loaded again,
/// and goes when it is given up.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_module_is_built_and_taken_down() {
    use abyssal_content::home_harbor::modules::ModulePlan;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::orders::{self, Order};
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-modules");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let free = orders::openings(&round.view());
    eprintln!("free: {free:?}");
    let data = &content.map.home_harbor;
    let (order, name) = { free.iter() }
        .find_map(|place| {
            { data.modules.iter().filter(|m| m.sold) }.find_map(|m| {
                let (_, file) = orders::file_of(&content, m)?;
                let plan = ModulePlan::read(&file.root())?;
                let fits = |o: &abyssal_content::home_harbor::modules::Opening| {
                    orders::sides(o.side) == place.side.opposite()
                };
                let opening = plan.openings.iter().position(fits)?;
                let order = Order {
                    gap: i64::from(place.gap.0),
                    module: m.identifier.clone(),
                    opening: opening as i32,
                    ..Order::default()
                };
                Some((order, file.name.clone()))
            })
        })
        .expect("a module that fits somewhere");
    eprintln!("{order:?} {name}");
    let here = round
        .session
        .as_ref()
        .unwrap()
        .map
        .current_location
        .unwrap();
    let again = |round: &mut BuiltRound| {
        let request = builder.capture_save(round).unwrap().unwrap();
        let path = request.path.clone();
        request.payload.write(&path, false).unwrap();
        let session = GameSession::load(&path, &path, &content, 5).unwrap();
        builder
            .start_round(session, &JobContext::detached())
            .unwrap()
    };
    let orders_of = |r: &mut BuiltRound, f: &dyn Fn(&mut orders::Orders)| {
        let s = r.session.as_mut().unwrap();
        f(&mut s.map.locations[here].outpost.as_mut().unwrap().orders);
    };
    // Once more without a change, so that nothing of a faction is in the way.
    let mut round = again(&mut round);
    let plain = parts(&round);
    let modules = round.level.start_outpost_record().unwrap().modules.len();
    let free = orders::openings(&round.view());
    let place = { free.iter() }.find(|p| {
        let m = data
            .modules
            .iter()
            .find(|m| m.identifier == order.module)
            .unwrap();
        let plan = ModulePlan::read(&orders::file_of(&content, m).unwrap().1.root()).unwrap();
        orders::sides(plan.openings[order.opening as usize].side) == p.side.opposite()
    });
    let place = place.unwrap().gap;
    orders_of(&mut round, &|o| {
        o.modules.push(Order {
            gap: i64::from(place.0),
            ..order.clone()
        });
    });
    let mut round = again(&mut round);
    let record = round.level.start_outpost_record().unwrap().clone();
    eprintln!("{:?}", round.level.warnings);
    assert_eq!(record.modules.len(), modules + 1);
    let new = record.modules.last().unwrap();
    eprintln!("{new:?}");
    assert_eq!(
        (new.file.as_str(), new.previous.is_some()),
        (name.as_str(), true)
    );
    let built = parts(&round);
    assert!(built.len() > plain.len());
    orders_of(&mut round, &|o| assert!(o.modules.is_empty()));
    // It stays, and then it goes.
    let mut round = again(&mut round);
    let off = compare(&built, &parts(&round));
    assert!(off < 5, "{off}");
    let index = new.index as i32;
    orders_of(&mut round, &|o| o.removals.push(index));
    let mut round = again(&mut round);
    assert_eq!(
        round.level.start_outpost_record().unwrap().modules.len(),
        modules
    );
    orders_of(&mut round, &|o| assert!(o.removals.is_empty()));
    let off = compare(&plain, &parts(&round));
    eprintln!("{off} differ from before");
    assert!(off < 30, "{off}");
}

/// Modules and devices are paid for, can be given up, and other devices are
/// there when the outpost is loaded again.
/// What events do with people of the outpost, and what these do for the
/// player.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn events_change_the_life_in_the_outpost() {
    use abyssal_content::home_harbor::events::Service;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::people;
    use abyssal_world::round::RoundBuilderImpl;
    use abyssal_world::services::balance;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-events");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    // Nobody serves the player yet.
    assert_eq!(
        people::serve(&mut round.view(), &content, &Service::Money),
        None
    );
    round.sim.start_event("testoutpostownership").unwrap();
    let run = |round: &mut BuiltRound, ticks: usize| {
        for _ in 0..ticks {
            round.sim.tick();
            abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
        }
    };
    run(&mut round, 30);
    let at = round.campaign.level.start.unwrap();
    let place = |r: &mut BuiltRound| r.session.as_ref().unwrap().map.locations[at].clone();
    let n = place(&mut round).base_population;
    let who = round.campaign.dwellers[0].character;
    // They fall ill and leave their work; later they come back.
    let sub = round.level.start_outpost.unwrap();
    let station = { round.sim.makers(&[sub]).into_iter() }
        .find(|m| m.def.station().is_some())
        .unwrap();
    people::assign(&mut round.view(), &content, who, Some(station.id)).unwrap();
    people::set_off_work(
        &mut round.view(),
        &content,
        who,
        5,
        "dwellerui.unavailable.addiction",
    );
    assert_eq!(round.sim.workplace(who), None);
    let no = people::assign(&mut round.view(), &content, who, Some(station.id));
    assert_eq!(no, Err(people::Refusal::OffWork));
    assert!(people::to_crew(&mut round.view(), &content, who).is_err());
    people::set_off_work(&mut round.view(), &content, who, 0, "");
    people::assign(&mut round.view(), &content, who, Some(station.id)).unwrap();
    // They leave for good and come back.
    people::move_out(&mut round.view(), &content, who);
    assert_eq!(place(&mut round).base_population, n - 1);
    assert_eq!(round.sim.workplace(who), None);
    people::move_in(&mut round.view(), &content, who);
    people::move_in(&mut round.view(), &content, who);
    assert_eq!(place(&mut round).base_population, n);
    assert_eq!(round.campaign.dwellers.len() as i32, n);
    // The taxes.
    let session = round.session.as_mut().unwrap();
    session.map.locations[at].outpost.as_mut().unwrap().wallet = 1234;
    let before = balance(&round.view());
    let words = people::serve(&mut round.view(), &content, &Service::Money).unwrap();
    assert!(words.contains("1,234"), "{words}");
    assert_eq!(balance(&round.view()), before + 1234);
    let again = people::serve(&mut round.view(), &content, &Service::Money).unwrap();
    assert!(!again.contains("1,234") && balance(&round.view()) == before + 1234);
    let told = people::serve(&mut round.view(), &content, &Service::Status).unwrap();
    eprintln!("{told}");
    assert!(told.contains(&n.to_string()) && told.lines().count() > 5);
    // Things of a kind go from the submarine, nothing else does.
    let main = round.info.main_sub;
    let hull = { round.records.submarines[main].entities.iter() }
        .find(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)))
        .map(|e| e.rect.center())
        .unwrap();
    let origin = round.sim.physics().submarine_world_position(main).unwrap();
    let p = [hull[0] + origin[0], hull[1] + origin[1]];
    for _ in 0..3 {
        round.sim.spawn_item_at("steel", p, Some(main)).unwrap();
    }
    let count = |r: &BuiltRound, id: &str| {
        let all = r.sim.trade_items();
        all.iter()
            .filter(|t| t.prefab.eq_ignore_ascii_case(id))
            .count()
    };
    let (steel, all) = (count(&round, "steel"), round.sim.trade_items().len());
    let cleanup = Service::Cleanup {
        items: vec!["steel".to_owned()],
        tags: Vec::new(),
        empty: false,
        below: f32::MAX,
        text: "outpostservice.willremoveitems".to_owned(),
    };
    people::serve(&mut round.view(), &content, &cleanup).unwrap();
    run(&mut round, 2);
    let gone = steel - count(&round, "steel");
    assert!(gone >= 3, "{gone} of {steel}");
    assert_eq!(round.sim.trade_items().len(), all - gone);
}

/// An inhabitant joins the crew and a crew member stays in the outpost.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn people_move_between_crew_and_outpost() {
    use abyssal_sim::sim::npcs::OutpostNpc;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::people::{self, Refusal};
    use abyssal_world::round::RoundBuilderImpl;
    use abyssal_world::services::hiring;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-moving-in");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let at = round.campaign.level.start.unwrap();
    let population =
        |r: &mut BuiltRound| r.session.as_ref().unwrap().map.locations[at].base_population;
    let of_outpost = |r: &BuiltRound, id| {
        let e = r.sim.world().resource::<abyssal_sim::sim::EntityIndex>();
        let e = e.get(id).unwrap();
        r.sim.world().get::<OutpostNpc>(e).is_some()
    };
    let names = |r: &mut BuiltRound| -> Vec<String> {
        let all = hiring::crew(&r.view(), &content).into_iter();
        all.map(|m| m.info.name).collect()
    };
    let (n, crew) = (population(&mut round), names(&mut round));
    let who = round.campaign.dwellers[0].character;
    let name = round.sim.character_info(who).unwrap().name.clone();
    let skills = round
        .sim
        .character_info(who)
        .unwrap()
        .job
        .clone()
        .unwrap()
        .skills;
    // Whoever works leaves the workstation first.
    let sub = round.level.start_outpost.unwrap();
    let station = { round.sim.makers(&[sub]).into_iter() }
        .find(|m| m.def.station().is_some())
        .expect("a workstation");
    people::assign(&mut round.view(), &content, who, Some(station.id)).unwrap();
    assert!(round.sim.workplace(who).is_some());
    assert!(of_outpost(&round, who));
    people::to_crew(&mut round.view(), &content, who).unwrap();
    assert_eq!(round.sim.workplace(who), None);
    assert!(!of_outpost(&round, who) && round.sim.in_crew_records(who));
    let info = round.sim.character_info(who).unwrap().clone();
    let job = info.job.unwrap();
    eprintln!("{name} is {} now", job.prefab.identifier);
    assert!(!job.prefab.hidden && job.prefab.identifier != "outpostdweller");
    assert_eq!(job.skills, skills);
    assert_eq!(names(&mut round).last(), Some(&name));
    assert_eq!(population(&mut round), n - 1);
    let again = people::to_crew(&mut round.view(), &content, who);
    assert_eq!(again, Err(Refusal::Gone));
    // The player stays with the crew; another goes back.
    let second = round.campaign.dwellers[0].character;
    people::to_crew(&mut round.view(), &content, second).unwrap();
    let me = round.sim.controlled().unwrap();
    let members = hiring::crew(&round.view(), &content);
    let mine = members.iter().find(|m| m.character == Some(me)).unwrap();
    let no = people::to_outpost(&mut round.view(), &content, mine.record);
    assert_eq!(no, Err(Refusal::Needed));
    let other = { members.iter() }
        .find(|m| m.character == Some(second))
        .unwrap();
    people::to_outpost(&mut round.view(), &content, other.record).unwrap();
    let other_id = other.character.unwrap();
    assert!(of_outpost(&round, other_id) && !round.sim.in_crew_records(other_id));
    assert_eq!(population(&mut round), n - 1);
    let now = names(&mut round);
    assert_eq!(now.len(), crew.len() + 1);
    assert!(now.contains(&name) && !now.contains(&other.info.name));
    // Both go on for a while, and stay what they are over a save.
    for _ in 0..120 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    abyssal_world::home_harbor::dwellers::leave(&mut round.view(), &content);
    let o = &round.session.as_ref().unwrap().map.locations[at].outpost;
    let list = &o.as_ref().unwrap().dwellers.list;
    let lives = |n: &str| list.iter().any(|d| d.person.name == n);
    assert!(lives(&other.info.name) && !lives(&name));
    assert_eq!(list.len() as i32, n - 1);
}

#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn modules_and_devices_are_bought() {
    use abyssal_content::home_harbor::modules::ModulePlan;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::orders;
    use abyssal_world::home_harbor::shop::{self, Refusal};
    use abyssal_world::round::RoundBuilderImpl;
    use abyssal_world::services::balance;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-shop");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let data = &content.map.home_harbor;
    let money = |round: &mut BuiltRound, n: i32| {
        let c = round.session.as_mut().unwrap().campaign_mut().unwrap();
        c.wallet.set_balance(n);
    };
    // Prices, and how many there are of each category.
    let view = round.view();
    let total = shop::count(&view, &content, None);
    for m in data.modules.iter().filter(|m| m.sold) {
        let n = shop::count(&view, &content, Some(&m.category));
        let can = shop::can_buy(&view, &content, m);
        eprintln!(
            "{} ({} of {}): {} -> {can:?}",
            m.identifier,
            n,
            m.category,
            shop::price(&content, m)
        );
        assert!(shop::price(&content, m) >= 0);
    }
    let places = orders::openings(&view);
    let fitting = |place: &orders::Place, m: &abyssal_content::home_harbor::modules::Module| {
        let (_, file) = orders::file_of(&content, m)?;
        let plan = ModulePlan::read(&file.root())?;
        let fits = |o: &abyssal_content::home_harbor::modules::Opening| {
            orders::sides(o.side) == place.side.opposite()
        };
        plan.openings.iter().position(fits)
    };
    money(&mut round, 1_000_000);
    let view = round.view();
    // One that only lacks materials.
    let (place, m, opening) = { places.iter() }
        .find_map(|p| {
            let mut all = data.modules.iter();
            all.find_map(|m| {
                let ok = shop::can_buy(&view, &content, m) == Err(Refusal::Materials);
                Some((*p, m, fitting(p, m).filter(|_| ok)?))
            })
        })
        .expect("a module");
    let price = shop::price(&content, m);
    money(&mut round, 0);
    if price > 0 {
        let no = shop::buy(&mut round.view(), &content, m, &place, opening, 0.0);
        assert_eq!(no, Err(Refusal::Money));
    }
    money(&mut round, price + 100_000);
    let no = shop::buy(&mut round.view(), &content, m, &place, opening, 0.0);
    assert_eq!(no, Err(Refusal::Materials));
    let me = round.sim.controlled().unwrap();
    let at = round.sim.npc_position(me).unwrap();
    let sub = round.info.main_sub;
    let inside = { round.records.submarines[sub].entities.iter() }
        .find(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)))
        .map(|e| e.rect.center())
        .unwrap();
    let origin = round.sim.physics().submarine_world_position(sub).unwrap();
    let mut given = 0;
    for c in &m.costs {
        let of = |i: &&std::sync::Arc<abyssal_content::prefabs::ItemPrefab>| {
            abyssal_world::services::refit::is_material(&content.prefabs, c, &i.identifier)
        };
        let item = content.prefabs.items.iter().find(of).unwrap();
        eprintln!("{} x {}", c.amount, item.identifier);
        for _ in 0..c.amount {
            let p = [inside[0] + origin[0], inside[1] + origin[1]];
            round
                .sim
                .spawn_item_at(&item.identifier, p, Some(sub))
                .unwrap();
            given += 1;
        }
    }
    let count_items = |round: &BuiltRound| round.sim.trade_items().len() as i32;
    let before = count_items(&round);
    shop::buy(&mut round.view(), &content, m, &place, opening, 0.0).unwrap();
    assert_eq!(balance(&round.view()), 100_000);
    assert_eq!(count_items(&round), before - given);
    assert_eq!(shop::count(&round.view(), &content, None), total + 1);
    let again = shop::buy(&mut round.view(), &content, m, &place, opening, 0.0);
    assert!(again.is_err());
    // The money and the things come back.
    assert!(shop::cancel(&mut round.view(), &content, 0));
    assert_eq!(balance(&round.view()), 100_000 + price);
    assert_eq!(count_items(&round), before);
    assert_eq!(shop::count(&round.view(), &content, None), total);
    let _ = at;
    // Which can go.
    let placed = round.level.start_outpost_record().unwrap().modules.iter();
    let kept: Vec<_> = placed.map(|m| (m.index, m.file.clone())).collect();
    for (i, file) in &kept {
        eprintln!("{i} {file}: {:?}", shop::can_remove(&round.view(), *i));
    }
    assert_eq!(
        shop::can_remove(&round.view(), kept[0].0),
        Err(shop::Kept::First)
    );
    let gone = { kept.iter() }
        .find(|(i, _)| shop::can_remove(&round.view(), *i).is_ok())
        .expect("a module at an end");
    shop::remove(&mut round.view(), gone.0, true).unwrap();
    shop::remove(&mut round.view(), gone.0, false).unwrap();
    // Devices.
    let devices = shop::devices(&round.view(), &content);
    let mut done = Vec::new();
    for (id, module) in &devices {
        let view = round.view();
        let own = shop::device(&view, &content, *id).unwrap();
        let own = &content.prefabs.items[own];
        let all = shop::choices(&view, &content, own);
        let names: Vec<_> = { all.iter() }
            .map(|i| {
                let p = &content.prefabs.items[*i];
                (
                    p.identifier.as_str(),
                    shop::swap_price(&view, p),
                    shop::swap_needs(&view, &content, p),
                )
            })
            .collect();
        eprintln!("{} in {module}: {names:?}", own.identifier);
        let new = all.iter().copied().find(|i| {
            let p = &content.prefabs.items[*i];
            p.identifier != own.identifier && shop::swap_needs(&view, &content, p).is_none()
        });
        if let Some(new) = new {
            let had = balance(&view);
            let cost = shop::swap_price(&view, &content.prefabs.items[new]);
            shop::swap(&mut round.view(), &content, *id, new).unwrap();
            assert_eq!(balance(&round.view()), had - cost);
            done.push(content.prefabs.items[new].identifier.clone());
        }
    }
    assert!(!done.is_empty());
    let kinds = |round: &BuiltRound| {
        let sub = round.level.start_outpost_record().unwrap().submarine;
        let mut out: Vec<String> = { round.records.submarines[sub].entities.iter() }
            .filter_map(|e| match &e.kind {
                abyssal_sim::EntityKind::Item(i) => Some(i.prefab),
                _ => None,
            })
            .map(|i| content.prefabs.items[i].identifier.clone())
            .collect();
        out.sort();
        out
    };
    let old = kinds(&round);
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let session = GameSession::load(&path, &path, &content, 5).unwrap();
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    eprintln!("{:?}", round.level.warnings);
    let new = kinds(&round);
    for name in &done {
        let n = |all: &[String]| all.iter().filter(|x| *x == name).count();
        eprintln!("{name}: {} -> {}", n(&old), n(&new));
        assert!(n(&new) > n(&old), "{name}");
    }
    assert_eq!(
        round.level.start_outpost_record().unwrap().modules.len(),
        total
    );
    // They work: the world goes on.
    for _ in 0..120 {
        round.sim.tick();
    }
    assert!(
        shop::outpost(&round.view())
            .unwrap()
            .orders
            .exchanges
            .is_empty()
    );
}

/// Modules that are moved, and whatever hangs on them, stand elsewhere when
/// the outpost is loaded again, with a hallway in between; moved back, the
/// outpost is what it was.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn modules_are_moved() {
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::plan::{self, What};
    use abyssal_world::home_harbor::shop;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-moves");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let again = |round: &mut BuiltRound| {
        let request = builder.capture_save(round).unwrap().unwrap();
        let path = request.path.clone();
        request.payload.write(&path, false).unwrap();
        let session = GameSession::load(&path, &path, &content, 5).unwrap();
        builder
            .start_round(session, &JobContext::detached())
            .unwrap()
    };
    let mut round = again(&mut round);
    let plain = parts(&round);
    // The plan is what stands there, and nothing in it is in the way.
    let map = plan::plan(&round.view(), &content).unwrap();
    for b in &map.blocks {
        eprintln!(
            "{:?} {:?} {:?} {:?}",
            b.what,
            b.hulls,
            b.hallway(),
            map.check(b)
        );
    }
    let gaps = |round: &BuiltRound, index: usize| {
        let o = round.level.start_outpost_record().unwrap();
        let m = o.modules.iter().find(|m| m.index == index).unwrap();
        let sub = &round.records.submarines[o.submarine];
        let c = |g: Option<EntityId>| sub.entity(g.unwrap()).unwrap().rect.center();
        let (a, b) = (c(m.previous_gap), c(m.this_gap));
        ([b[0] - a[0], b[1] - a[1]], m.hallway)
    };
    // Whatever can be moved, by a good piece: first one with others on it.
    let mut tried = Vec::new();
    for b in &map.blocks {
        let What::Placed(index) = b.what else {
            continue;
        };
        let Some(j) = b.join.filter(|_| plan::can_move(&round.view(), index)) else {
            continue;
        };
        let k = usize::from(!j.horizontal);
        let (from, to) = b.hallway().unwrap();
        let sign = if to[k] >= from[k] && (j.side.0 & 5) != 0 {
            1.0
        } else {
            -1.0
        };
        let mut by = [0.0; 2];
        by[k] = 400.0 * sign;
        let n = map.with_others(b.what).len();
        let result = map.moved(b.what, map.along(b.what, by)).1;
        eprintln!(
            "{index}: {by:?} with {n}: {result:?} {:?}",
            map.along(b.what, by)
        );
        if result.is_ok() && map.along(b.what, by) == by {
            tried.push((n, index, by));
        }
    }
    tried.sort_by_key(|t| std::cmp::Reverse(t.0));
    let (n, index, by) = tried[0];
    let before = gaps(&round, index);
    plan::shift(&mut round.view(), &content, What::Placed(index), by).unwrap();
    assert_eq!(shop::outpost(&round.view()).unwrap().orders.moves.len(), n);
    let mut round = again(&mut round);
    eprintln!(
        "{:?} {:?}",
        round.level.warnings,
        round.level.start_outpost_record().unwrap().issues
    );
    let after = gaps(&round, index);
    eprintln!("{before:?} -> {after:?}");
    for k in 0..2 {
        assert!((after.0[k] - before.0[k] - by[k]).abs() < 1.5, "{by:?}");
    }
    assert!(after.1 > before.1);
    assert!(
        shop::outpost(&round.view())
            .unwrap()
            .orders
            .moves
            .is_empty()
    );
    let moved = parts(&round);
    // It stays so, and back again.
    let mut round = again(&mut round);
    let off = compare(&moved, &parts(&round));
    assert!(off < 5, "{off}");
    let back = by.map(|v| -v);
    plan::shift(&mut round.view(), &content, What::Placed(index), back).unwrap();
    let round = again(&mut round);
    assert_eq!(gaps(&round, index).0, before.0);
    let off = compare(&plain, &parts(&round));
    eprintln!("{off} differ from before");
    assert!(off < 40, "{off}");
}

/// `docs/specs/home-harbor/09-animals.md`: beasts in a pen make what they
/// make and keep quiet, are there again after a save, grow and multiply
/// while the player is away, and starve without food.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn beasts_live_in_the_outpost() {
    use abyssal_sim::EntityId;
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::interaction::ItemInteract;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::outpost::Outpost;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-beasts");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    for _ in 0..30 {
        round.sim.tick();
        abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
    }
    let sub = round.level.start_outpost.unwrap();
    let points = round.sim.waypoints().iter();
    let point = { points }
        .find(|p| p.human && p.sub == sub)
        .unwrap()
        .clone();
    let at = round.sim.spawn_point_position(&point);
    let put = |round: &mut BuiltRound, name: &str, off: f32| -> EntityId {
        let id = round
            .sim
            .spawn_item_at(name, [at[0] + off, at[1]], Some(sub))
            .unwrap();
        let e = round.sim.world().resource::<EntityIndex>().get(id).unwrap();
        let world = round.sim.world_mut();
        world.get_mut::<ItemInteract>(e).unwrap().attached = true;
        id
    };
    put(&mut round, "foodtrough", 0.0);
    let fence = put(&mut round, "ranchingfence", 60.0);
    let kinds = [
        "crawler",
        "crawler",
        "crawler",
        "crawler",
        "crawler_hatchling",
    ];
    for k in kinds {
        let place = [at[0] - 30.0, at[1]];
        { round.sim.spawn_creature(&content.characters, k, place, "s") }.unwrap();
    }
    for _ in 0..150 {
        round.sim.tick();
    }
    assert!(round.sim.fence_stands(fence));
    assert!(
        round.sim.fence_waypoint(fence).is_some(),
        "it is in the way"
    );
    let pens = |round: &mut BuiltRound| {
        let sub = round.level.start_outpost.unwrap();
        let pen = round.sim.pens(&[sub]).pop().expect("a pen");
        let mut kinds: Vec<String> = pen.beasts.iter().map(|b| b.1.to_lowercase()).collect();
        kinds.sort();
        (pen.step, kinds)
    };
    let (step, there) = pens(&mut round);
    assert_eq!(there, kinds);
    eprintln!("step {step:?}: {there:?}");
    // What the pen makes and eats.
    let made = |round: &mut BuiltRound| {
        let sub = round.level.start_outpost.unwrap();
        let all = round.sim.makers(&[sub]).into_iter();
        let pen = { all }
            .find(|m| m.def.origin.item == "foodtrough")
            .expect("the pen");
        assert!(pen.active);
        let g = &pen.def.generator;
        let of = |r: &str| {
            g.products
                .iter()
                .find(|p| p.resource == r)
                .map(|p| p.amount.flat)
        };
        (of("creatureproducts"), of("creaturefood"))
    };
    assert_eq!(made(&mut round), (Some(8.0), Some(-5.0)));
    let away = |round: &mut BuiltRound, steps: i32, food: f32| -> BuiltRound {
        let request = builder.capture_save(round).unwrap().unwrap();
        let path = request.path.clone();
        request.payload.write(&path, false).unwrap();
        let mut session = GameSession::load(&path, &path, &content, 5).unwrap();
        session.map.world_step_count += steps;
        let here = session.map.current_location.unwrap();
        let map = &mut session.map;
        Outpost::set_amount(map, &content.map, here, "creaturefood", food);
        builder
            .start_round(session, &JobContext::detached())
            .unwrap()
    };
    // Back at once: the same ones.
    let mut round = away(&mut round, 0, 100.0);
    assert_eq!(pens(&mut round).1, kinds);
    // They keep quiet, and nobody looks for them.
    for _ in 0..240 {
        round.sim.tick();
    }
    let sub = round.level.start_outpost.unwrap();
    for (id, kind, _) in &round.sim.pens(&[sub])[0].beasts {
        let target = round.sim.enemy_target(*id);
        assert_eq!(target, None, "{kind} {:?}", round.sim.enemy_state(*id));
        assert!(round.sim.character_brief(*id).unwrap().alive);
    }
    assert_eq!(pens(&mut round).1, kinds);
    // Two steps: the hatchling is grown.
    let mut round = away(&mut round, 2, 100.0);
    assert_eq!(pens(&mut round).1, ["crawler"; 5]);
    // Long enough for young ones: two pairs, one each.
    let mut round = away(&mut round, 60, 100.0);
    let n = pens(&mut round).1.len();
    eprintln!("{n} after 60 steps");
    assert_eq!(n, 7);
    // Nothing to eat for long: most of them die.
    let mut round = away(&mut round, 20, 0.0);
    for _ in 0..5 {
        round.sim.tick();
    }
    let left = pens(&mut round).1.len();
    eprintln!("{left} left without food");
    assert!(left < n - 3, "{left} of {n}");
}

/// A catalog comes into the hands, something is bought from it and put up,
/// and it is still there when the outpost is loaded again.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn furniture_is_bought_and_put_up() {
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::catalogs::{self, Locked};
    use abyssal_world::home_harbor::shop::Refusal;
    use abyssal_world::round::RoundBuilderImpl;
    use abyssal_world::services::balance;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-catalog");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    round.sim.start_event("testoutpostownership").unwrap();
    let pass = |round: &mut BuiltRound, n: usize| {
        for _ in 0..n {
            round.sim.tick();
            abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
        }
    };
    pass(&mut round, 30);
    let again = |round: &mut BuiltRound| {
        let request = builder.capture_save(round).unwrap().unwrap();
        let path = request.path.clone();
        request.payload.write(&path, false).unwrap();
        let session = GameSession::load(&path, &path, &content, 5).unwrap();
        builder
            .start_round(session, &JobContext::detached())
            .unwrap()
    };
    // It belongs to the player's team from the next visit on.
    let mut round = again(&mut round);
    pass(&mut round, 30);
    let data = &content.map.home_harbor;
    let me = round.sim.controlled().unwrap();
    let all: Vec<_> = { data.catalogs.iter() }
        .map(|c| (c, catalogs::locked(&round.view(), &content, c)))
        .collect();
    for (c, l) in &all {
        eprintln!(
            "{} ({}, needs {:?}, manager {}): {l:?}",
            c.identifier, c.item, c.technology, c.requires_management
        );
    }
    let book = all
        .iter()
        .find(|(_, l)| !matches!(l, Some(Locked::Research | Locked::NoTerminal)));
    let (book, _) = *book.expect("one that can be had");
    // Into the hands, and not a second one.
    assert!(catalogs::get(&mut round.view(), &content, book));
    let item = round.sim.item_in_slots(me, &book.item).unwrap();
    let held = |r: &BuiltRound| r.sim.inventories().unwrap().held_items(me);
    assert!(held(&round).contains(&item));
    assert!(catalogs::get(&mut round.view(), &content, book));
    assert_eq!(round.sim.item_in_slots(me, &book.item), Some(item));

    let c = round.sim.catalog(item).unwrap();
    let money = |round: &mut BuiltRound, n: i32| {
        let c = round.session.as_mut().unwrap().campaign_mut().unwrap();
        c.wallet.set_balance(n);
    };
    money(&mut round, 1_000_000);
    let can: Vec<_> = { c.offers.iter() }
        .map(|o| catalogs::can_buy(&round.view(), &content, o))
        .collect();
    let of = |r: Result<(), Refusal>| can.iter().filter(|c| **c == r).count();
    eprintln!(
        "{} offers: {} can be bought, {} need research, {} materials",
        can.len(),
        of(Ok(())),
        of(Err(Refusal::Research)),
        of(Err(Refusal::Materials))
    );
    // A small thing for the wall that costs money only, else one whose
    // materials we get.
    let wanted = { c.offers.iter().enumerate() }
        .filter(|(k, _)| !matches!(can[*k], Err(Refusal::Research | Refusal::NotOffered)))
        .filter(|(_, o)| !o.rules.on_floor)
        .min_by_key(|(k, o)| (can[*k].is_err(), o.costs.len(), o.price == 0, *k));
    let (k, offer) = wanted.expect("something for a wall");
    let price = offer.price;
    eprintln!("{} for {price}, {:?}", offer.item, offer.costs);
    for cost in &offer.costs {
        let is = |i: &&std::sync::Arc<abyssal_content::prefabs::ItemPrefab>| {
            abyssal_world::services::refit::is_material(&content.prefabs, cost, &i.identifier)
        };
        let material = content.prefabs.items.iter().find(is).unwrap();
        for _ in 0..cost.amount {
            let own = round.sim.spawn_item_in_inventory(me, &material.identifier);
            own.expect("room for materials");
        }
    }
    if price > 0 {
        money(&mut round, price - 1);
        let no = catalogs::buy(&mut round.view(), &content, item, k);
        assert_eq!(no, Err(Refusal::Money));
    }
    money(&mut round, price + 50);
    let plan = catalogs::buy(&mut round.view(), &content, item, k).unwrap();
    assert_eq!(balance(&round.view()), 50);
    assert_eq!(round.sim.blueprint_of(plan), Some(offer.item.as_str()));

    // To a room of the outpost, and aim until it fits.
    let sub = round.level.start_outpost.unwrap();
    let origin = round.sim.physics().submarine_world_position(sub).unwrap();
    let mut rooms: Vec<_> = { round.records.submarines[sub].entities.iter() }
        .filter(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)) && !e.disabled)
        .map(|e| e.rect)
        .collect();
    rooms.sort_by_key(|r| std::cmp::Reverse(r.w * r.h));
    let key = |held: bool, hit: bool| KeyState { hit, held };
    let mut done = false;
    'rooms: for r in rooms.iter().take(6) {
        let [x, y] = r.center();
        round
            .sim
            .teleport_character(me, [x + origin[0], y + origin[1]]);
        pass(&mut round, 5);
        if !held(&round).contains(&plan) {
            assert!(round.sim.hold_item(me, plan), "it is taken into the hands");
        }
        for step in 0..24 {
            let at = round.sim.npc_position(me).unwrap();
            let by = [(step % 8) as f32 * 20.0 - 70.0, (step / 8) as f32 * 30.0];
            let cursor = [at[0] + by[0], at[1] + by[1]];
            for shoot in [false, true, false] {
                round.sim.set_character_cursor(me, Some(cursor));
                let input = InteractionInput {
                    aim: key(true, false),
                    shoot: key(shoot, shoot),
                    ..InteractionInput::default()
                };
                round.sim.set_interaction_input(me, input);
                if shoot && !round.sim.placement(me).is_some_and(|p| p.fits) {
                    break;
                }
                round.sim.tick();
            }
            if round.sim.blueprint_of(plan).is_none() {
                done = true;
                break 'rooms;
            }
        }
    }
    assert!(done, "it is nowhere put up: {:?}", round.sim.placement(me));
    // Only what was put up can be taken back, with the catalog in hand.
    let ours = |r: &mut BuiltRound| {
        let me = r.sim.controlled().unwrap();
        let book = r.sim.item_in_slots(me, &book.item).expect("the catalog");
        assert!(r.sim.hold_item(me, book));
        let all = r.sim.trade_items();
        let is = |id: &EntityId| all.iter().any(|t| t.id == *id && t.prefab == offer.item);
        let mut back = r.sim.things_to_take_back(me);
        eprintln!("{} things can be taken back", back.len());
        back.retain(is);
        back
    };
    let place = |r: &BuiltRound, id: EntityId| {
        let sub = r.level.start_outpost.unwrap();
        let origin = r.sim.physics().submarine_world_position(sub).unwrap();
        let at = r.sim.item_world_position(id).unwrap();
        [at[0] - origin[0], at[1] - origin[1]]
    };
    round
        .sim
        .set_interaction_input(me, InteractionInput::default());
    pass(&mut round, 5);

    let new = ours(&mut round);
    assert_eq!(new.len(), 1, "it stands in the outpost");
    let was = place(&round, new[0]);
    let mut round = again(&mut round);
    pass(&mut round, 5);
    // The player begins in the submarine.
    let me = round.sim.controlled().unwrap();
    let sub = round.level.start_outpost.unwrap();
    let origin = round.sim.physics().submarine_world_position(sub).unwrap();
    round
        .sim
        .teleport_character(me, [was[0] + origin[0], was[1] + origin[1]]);
    pass(&mut round, 5);
    let new = ours(&mut round);
    assert_eq!(new.len(), 1, "it is still there");
    let now = place(&round, new[0]);
    eprintln!("{was:?} -> {now:?}");
    assert!((0..2).all(|k| (was[k] - now[k]).abs() < 2.0));
}

/// Somebody with the ranchers' order brings food to the trough of a pen and
/// plays with a sad pet; the overview tells when the beasts are too many.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn ranchers_feed_the_beasts() {
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::crew::orders::Order;
    use abyssal_sim::sim::interaction::ItemInteract;
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::overview::alerts;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-ranchers");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    give_orders(&mut round);
    round.sim.start_event("testoutpostownership").unwrap();
    let pass = |round: &mut BuiltRound, n: usize| {
        for _ in 0..n {
            round.sim.tick();
            abyssal_world::campaign::round_state::update(&mut round.view(), &content, 1.0 / 60.0);
        }
    };
    pass(&mut round, 30);
    let sub = round.level.start_outpost.unwrap();
    let who = round.campaign.dwellers[0].character;
    let at = round.sim.npc_position(who).unwrap();
    let put = |round: &mut BuiltRound, name: &str, off: f32| -> EntityId {
        let place = [at[0] + off, at[1]];
        round.sim.spawn_item_at(name, place, Some(sub)).unwrap()
    };
    let told = |round: &mut BuiltRound| {
        abyssal_world::home_harbor::counting::settle(&mut round.view(), &content);
        let s = round.session.as_ref().unwrap();
        let here = s.map.current_location.unwrap();
        let all = alerts(s, &content.map, here, Some(&[]));
        all.iter()
            .any(|a| a.key == "ranchingfoodconsumptionexceedsproduction")
    };
    assert!(!told(&mut round), "there are no beasts yet");
    let trough = put(&mut round, "foodtrough", 0.0);
    let e = { round.sim.world().resource::<EntityIndex>() }
        .get(trough)
        .unwrap();
    let world = round.sim.world_mut();
    world.get_mut::<ItemInteract>(e).unwrap().attached = true;
    let mut pets = Vec::new();
    for _ in 0..2 {
        let place = [at[0] - 30.0, at[1]];
        let sim = &mut round.sim;
        pets.push(
            sim.spawn_creature(&content.characters, "peanut", place, "s")
                .unwrap(),
        );
    }
    for _ in 0..3 {
        put(&mut round, "compactedmeatchunk", 80.0);
    }
    pass(&mut round, 150);
    assert!(told(&mut round), "nobody makes food for them");
    let order = round.sim.order_prefabs().get("ranching").unwrap().clone();
    let mood = |round: &mut BuiltRound, happy: bool| {
        for p in &pets {
            let what = round.sim.character_brief(*p);
            let Some(p) = round.sim.pet_mut(*p) else {
                panic!("no pet: {what:?}");
            };
            p.happiness = if happy { p.params.max_happiness } else { 0.0 };
            (p.hunger, p.play_timer) = (0.0, 0.0);
        }
    };
    // Until it is so, at most half a minute; the order ends when it is done.
    let wait = |round: &mut BuiltRound, happy: bool, so: &dyn Fn(&BuiltRound) -> bool| {
        for step in 0..30 {
            if step % 15 == 0 {
                mood(round, happy);
                let order = Order::new(order.clone());
                round.sim.set_character_order(who, order, true);
            }
            pass(round, 60);
            if so(round) {
                eprintln!("after {step} s");
                return true;
            }
        }
        false
    };
    let fed = |round: &BuiltRound| {
        let items = round.sim.trade_items();
        let mut all = items.iter().filter_map(|t| t.containers.first());
        all.any(|c| c.item == trough)
    };
    assert!(wait(&mut round, true, &fed), "the trough is empty");
    let played = |round: &BuiltRound| {
        let mut all = pets.iter().filter_map(|p| round.sim.pet(*p));
        all.any(|p| p.play_timer > 0.0)
    };
    assert!(wait(&mut round, false, &played), "the pets stay sad");
}

/// Somebody whom an event makes one of the crew is saved with it, and is
/// there in the next round.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn who_joins_by_an_event_stays_in_the_crew() {
    use abyssal_world::flow::RoundBuilder as _;
    use abyssal_world::home_harbor::people::recruit;
    use abyssal_world::round::RoundBuilderImpl;
    let content = std::sync::Arc::new(content());
    let builder = RoundBuilderImpl::new(std::sync::Arc::clone(&content));
    let scratch = Scratch::new("harbor-recruit");
    let session = new_session(&content, &scratch);
    let mut round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    for _ in 0..10 {
        round.sim.tick();
    }
    let crew = round.sim.crew_members();
    let all = round.sim.character_briefs();
    let who = { all.iter() }
        .find(|b| b.alive && !crew.contains(&b.id) && round.sim.character_info(b.id).is_some())
        .expect("somebody in the outpost")
        .id;
    let name = round.sim.character_info(who).unwrap().name.clone();
    let before = round.campaign.crew_records.len();
    round.sim.add_to_crew(who);
    recruit(&mut round.view(), &content, who);
    // Once more does nothing.
    recruit(&mut round.view(), &content, who);
    assert_eq!(round.campaign.crew_records.len(), before + 1);
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let session = GameSession::load(&path, &path, &content, 5).unwrap();
    let round = builder
        .start_round(session, &JobContext::detached())
        .unwrap();
    let crew = round.sim.crew_members();
    let names: Vec<String> = { crew.iter() }
        .filter_map(|c| Some(round.sim.character_info(*c)?.name.clone()))
        .collect();
    eprintln!("the crew: {names:?}");
    assert!(names.contains(&name), "{name} is not among {names:?}");
}
