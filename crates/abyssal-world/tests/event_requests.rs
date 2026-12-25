// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Scripted events that change the campaign, from the event to the saved
//! session, with hand-written fixtures (`event-actions.md` §8, §9.6, §10.7,
//! §10.8, §10.11, §10.19, §10.24).

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::missions::{MissionContent, MissionPackage, MissionSource};
use abyssal_l10n::{TextFile, TextStore};
use abyssal_world::campaign::map_news::{MapNews, follow};
use abyssal_world::campaign::reputation;
use abyssal_world::campaign::round_state::{BoxIcon, CampaignRole, NoticeBox, RoundNotice, update};
use abyssal_world::flow::JobContext;
use abyssal_world::map::{Connection, Location, MapContent, MapContentFiles};
use abyssal_world::round::{BuiltRound, RoundContent, RoundTexts, start_campaign_round};
use abyssal_xml::Document;

mod common;
use common::*;

const TYPES: &str = r#"<locationtypes>
  <Outpost nameidentifiers="generic"/><Wild hasoutpost="false" nameidentifiers="generic"/>
</locationtypes>"#;

const FACTIONS: &str = r#"<Factions>
  <Faction identifier="guild" initialreputation="10"/><Faction identifier="raiders" maxreputation="50"/>
</Factions>"#;

const MISSIONS: &str = r#"<Missions>
  <CargoMission identifier="crates" tags="cargo"><LocationType from="outpost" to="any"/>
    <Icon texture="i.png" color="1,2,3,255"/></CargoMission>
</Missions>"#;

const TEXTS: &str = r#"<infotexts language="English" nowhitespace="false" translatedname="English">
  <missionunlocked>New: [missionname]!</missionunlocked><missionname.crates>Crates</missionname.crates>
  <pathunlockedgeneric>Open.</pathunlockedgeneric>
</infotexts>"#;

fn build(actions: &str) -> (BuiltRound, RoundContent) {
    let docs: Vec<Document> = [TYPES, FACTIONS, MISSIONS, TEXTS]
        .iter()
        .map(|x| Document::parse(x).unwrap())
        .collect();
    let missions = MissionContent::build(&[MissionSource {
        root: &docs[2].root,
        priority: 0,
        package: MissionPackage {
            name: "Pack".into(),
            vanilla: false,
            accent_color: "red".into(),
        },
        folder: String::new(),
        resolve: &|_| None,
    }]);
    let mut c = content();
    c.map = Arc::new(
        MapContent::build(&MapContentFiles {
            location_types: vec![&docs[0].root],
            factions: vec![&docs[1].root],
            ..MapContentFiles::default()
        })
        .with_missions(missions),
    );
    let texts = [TextFile::from_element(&docs[3].root)];
    c.texts = Arc::new(RoundTexts {
        english: TextStore::build(&texts, "English"),
        current: TextStore::build(&texts, "English"),
    });
    let xml = format!(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="e">{actions}</ScriptedEvent></EventPrefabs></RandomEvents>"#
    );
    let doc = Document::parse(&xml).unwrap();
    c.events = Some(Arc::new(EventContent::build(
        &[EventSource {
            root: &doc.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    )));
    let mut s = session();
    let mut m = map();
    m.locations = vec![
        Location::new("Outpost", [0.0, 0.0]),
        Location::new("Wild", [50.0, 0.0]),
        Location::new("Wild", [90.0, 0.0]),
    ];
    m.locations[0].faction = Some("guild".into());
    m.locations[0].connections = vec![0, 1];
    m.locations[1].connections = vec![0];
    m.locations[2].connections = vec![1];
    m.connections = [(1, true), (2, false)]
        .map(|(to, locked)| Connection {
            locations: [0, to],
            length: 1.0,
            biome: None,
            difficulty: 0.0,
            level: None,
            passed: false,
            locked,
            source: None,
        })
        .to_vec();
    s.map = m;
    if let Some(c) = s.campaign_mut() {
        c.wallet.set_balance(100);
    }
    let mut round = start_campaign_round(&c, s, &JobContext::detached()).unwrap();
    round.sim.start_event("e").unwrap();
    (round, c)
}

/// Ticks the round with its session update; the notices of `n` ticks.
fn run(round: &mut BuiltRound, content: &RoundContent, n: usize) -> Vec<RoundNotice> {
    let mut out = Vec::new();
    for _ in 0..n {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
        out.extend(round.campaign.take_notices());
    }
    out
}

#[test]
fn a_mission_with_its_notification() {
    let (mut round, c) = build(r#"<MissionAction missiontag="cargo" expireafter="3"/>"#);
    let notices = run(&mut round, &c, 5);
    assert_eq!(
        notices,
        [RoundNotice::Box(NoticeBox {
            header: String::new(),
            text: "New: Crates\n‖color:red‖[Pack]‖color:end‖!".into(),
            icon: BoxIcon::Mission("crates".into()),
        })]
    );
    let session = round.session.as_mut().unwrap();
    let m: Vec<_> = session.map.locations[0].missions.available().collect();
    assert_eq!((m.len(), m[0].steps_until_expiry), (1, 3));
    // The save has it.
    session.prepare_for_save(&c, 0);
    let map = &session.campaign().unwrap().map.element;
    let l = map.elements().map(|(_, e)| e).next().unwrap();
    let saved = l.child("missions").unwrap().child("mission").unwrap();
    assert_eq!(saved.attr("prefabid"), Some("crates"));
    assert_eq!(saved.attr("WorldStepsUntilExpiry"), Some("3"));
}

/// `event-actions.md` §9.15: the starting outpost's task "buy supplies" asks
/// again and again until something with the tag was bought in some store.
#[test]
fn buying_supplies_is_noticed() {
    use abyssal_world::store::PurchasedLine;
    let (mut round, c) = build(
        r#"<Label name="again"/>
        <CheckPurchasedItemsAction itemtag="identitycard" mincount="2">
          <Success><MissionAction missiontag="cargo"/></Success>
          <Failure><WaitAction time="0.1"/><GoTo name="again"/></Failure>
        </CheckPurchasedItemsAction>"#,
    );
    let buy = |round: &mut BuiltRound, item: &str| {
        let trade = &mut round.session.as_mut().unwrap().trade;
        let line = PurchasedLine {
            item: item.to_owned(),
            quantity: 1,
            immediate: true,
            delivered: true,
            buyer: 0,
            saved: None,
        };
        trade.purchased.push((format!("store{item}"), vec![line]));
    };
    let offered = |round: &BuiltRound| {
        let map = &round.session.as_ref().unwrap().map;
        map.locations[0].missions.available().count()
    };
    buy(&mut round, "cap");
    buy(&mut round, "idcard");
    run(&mut round, &c, 60);
    assert_eq!(offered(&round), 0, "one of two");
    buy(&mut round, "idcard");
    run(&mut round, &c, 60);
    assert_eq!(offered(&round), 1);
}

#[test]
fn a_silent_mission() {
    let (mut round, c) =
        build(r#"<MissionAction missiontag="cargo" createunlocknotification="false"/>"#);
    assert!(run(&mut round, &c, 5).is_empty());
    let session = round.session.as_ref().unwrap();
    assert_eq!(session.map.locations[0].missions.available().count(), 1);
}

#[test]
fn reputation_and_its_check() {
    let (mut round, c) = build(
        r#"<ReputationAction targettype="Faction" identifier="raiders" increase="500"/>
        <ReputationAction targettype="Location" increase="-3" min="8"/>
        <CheckReputationAction targettype="Faction" identifier="raiders" condition="gte 50">
          <Success><MoneyAction amount="40"/></Success></CheckReputationAction>
        <MoneyAction amount="-1000"/>"#,
    );
    let mut money = Vec::new();
    let mut changes = Vec::new();
    for _ in 0..20 {
        for n in run(&mut round, &c, 1) {
            if let RoundNotice::Reputation(r) = n {
                changes.push((r.faction.clone(), r.increase()));
            }
        }
        let balance = round
            .session
            .as_ref()
            .unwrap()
            .campaign()
            .unwrap()
            .wallet
            .balance;
        if money.last() != Some(&balance) {
            money.push(balance);
        }
    }
    assert_eq!(changes, [("raiders".into(), 50), ("guild".into(), -2)]);
    assert_eq!(money, [100, 140, 0], "the check passed; no debts");
    let campaign = round.session.as_ref().unwrap().campaign().unwrap();
    let value = |id: &str| reputation::value(campaign, c.map.faction(id).unwrap());
    assert_eq!((value("raiders"), value("guild")), (50.0, 8.0));
}

#[test]
fn unlocked_paths_and_gains() {
    let (mut round, c) = build(
        r#"<UnlockPathAction/><TagAction criteria="player" tag="me"/>
        <GiveSkillExpAction targettag="me" skill="mechanical" amount="5"/>
        <GiveExpAction targettag="me" amount="500"/>"#,
    );
    let me = round.info.controlled.unwrap();
    let before = round.sim.skill_level(me, "mechanical");
    let notices = run(&mut round, &c, 20);
    let boxes: Vec<_> = notices
        .iter()
        .filter_map(|n| match n {
            RoundNotice::Box(b) => Some((b.text.as_str(), &b.icon)),
            _ => None,
        })
        .collect();
    assert_eq!(boxes, [("Open.", &BoxIcon::Style("UnlockPathIcon"))]);
    let map = &round.session.as_ref().unwrap().map;
    assert!(map.connections.iter().all(|c| !c.locked));
    assert!((round.sim.skill_level(me, "mechanical") - before - 5.0).abs() < 1e-3);
    assert_eq!(round.sim.character_info(me).unwrap().experience, 500);
    assert!(notices.contains(&RoundNotice::Experience {
        character: me,
        amount: 500
    }));
    assert!(
        notices
            .iter()
            .any(|n| matches!(n, RoundNotice::Skill { skill, .. } if skill == "mechanical"))
    );
}

/// `net-campaign.md` §10: what the server's events change on its map becomes news for the clients, and
/// a client that takes it over has the same map.
#[test]
fn the_news_of_a_server_make_a_clients_map_the_same() {
    let actions = r#"<MissionAction missiontag="cargo"/><UnlockPathAction/>
        <ModifyLocationAction type="Wild"/>
        <ModifyLocationAction faction="raiders" secondaryfaction="guild"/>
        <SetDataAction identifier="deeds" value="2"/>
        <SetDataAction identifier="deeds" value="3" operation="Add"/>
        <SetDataAction identifier="brave" value="true"/>"#;
    let (mut server, c) = build(actions);
    server.campaign.role = CampaignRole::Server;
    run(&mut server, &c, 20);
    let news = std::mem::take(&mut server.campaign.map_news);
    let MapNews::Mission {
        mission,
        ends,
        index,
        name,
        ..
    } = &news[0]
    else {
        panic!("{news:?}");
    };
    assert_eq!((mission.as_str(), ends[0], *index), ("crates", 0, 0));
    assert!(name.starts_with("Crates"));
    assert_eq!(news[1], MapNews::Path(0), "only the locked one");
    assert_eq!(news.len(), 7, "{news:?}");

    let (mut client, c) = build("");
    client.campaign.role = CampaignRole::Client;
    for n in news {
        follow(&mut client.view(), &c, n);
    }
    let facts = |round: &BuiltRound| {
        let s = round.session.as_ref().unwrap();
        let l = &s.map.locations[0];
        let missions: Vec<_> = { l.missions.available() }
            .map(|m| (m.prefab.identifier.clone(), m.locations))
            .collect();
        let memory = |key: &str| s.campaign().unwrap().metadata.get(key).cloned();
        (
            l.location_type.clone(),
            [l.faction.clone(), l.secondary_faction.clone()],
            s.map
                .connections
                .iter()
                .map(|c| c.locked)
                .collect::<Vec<_>>(),
            [memory("deeds"), memory("brave")],
            missions,
        )
    };
    assert_eq!(facts(&client), facts(&server));
    assert_eq!(facts(&client).0, "Wild");
    assert_eq!(facts(&client).1[0].as_deref(), Some("raiders"));
    // Its player reads of the mission and the path, once each.
    let boxes = client.campaign.take_notices();
    let boxes = boxes.iter().filter(|n| matches!(n, RoundNotice::Box(_)));
    assert_eq!(boxes.count(), 2);

    // What does not exist here changes nothing.
    let before = facts(&client);
    for n in [
        MapNews::Path(77),
        MapNews::Place {
            location: 99,
            kind: "Wild".into(),
            factions: Default::default(),
        },
        MapNews::Mission {
            mission: "unheard-of".into(),
            ends: [0, 1],
            index: 0,
            notify: true,
            name: "?".into(),
            discovered: true,
        },
    ] {
        follow(&mut client.view(), &c, n);
    }
    assert_eq!(facts(&client), before);
}

/// `SetPriceMultiplierAction` (`event-actions.md` §10.20): the multipliers
/// of the current location, within 0.1 and 10.
#[test]
fn prices_of_a_place_change() {
    let (mut round, c) = build(
        r#"<SetPriceMultiplierAction multiplier="0.85" operation="Multiply" targetmultiplier="Mechanical"/>
        <SetPriceMultiplierAction multiplier="50"/>"#,
    );
    let multipliers = |round: &BuiltRound| {
        let map = &round.session.as_ref().unwrap().map;
        let l = &map.locations[map.current_location.unwrap()];
        (l.price_multiplier, l.mechanical_price_multiplier)
    };
    assert_eq!(multipliers(&round), (1.0, 1.0));
    run(&mut round, &c, 20);
    assert_eq!(multipliers(&round), (10.0, 0.85));
}
