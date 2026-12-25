// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The DLC's data on the campaign map: made, kept through a save, changed by
//! the world step.

use abyssal_content::home_harbor::{Files, HomeHarbor};
use abyssal_content::missions::{MissionContent, MissionPackage, MissionSource};
use abyssal_content::prefab_files::PrefabSource;
use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::SaveArchive;
use abyssal_formats::save::session::{Campaign, Session};
use abyssal_xml::lossless::{Layout, RawDocument};
use abyssal_xml::{Document, RawElement};

use super::events::{Ends, ask, carry_out};
use super::outpost::{ELEMENT, leave, money_spent, world_step};
use super::ownership::{reset, set_owned};
use super::sending::ways;
use super::{Generator, Progress};
use crate::map::content::OutpostTeam;
use crate::map::generate::{GenerationMode, GenerationOptions, generate};
use crate::map::save::{LoadOptions, load, write};
use crate::map::{CampaignMap, MapContent, fixtures};
use crate::session::GameSession;

const LAYOUT: Layout<'static> = Layout {
    newline: "\n",
    indent: "  ",
};

fn content() -> MapContent {
    let doc = Document::parse(
        r#"<Resources>
             <SimpleResource identifier="wealth" defaultamount="100,120"/>
             <SimpleResource identifier="food" defaultamount="10,20"><Generation><Add constant="1"/></Generation></SimpleResource>
             <LinkedResource identifier="basepopulation" source="OutpostData::BasePopulation" simulatedvalue="9"/>
             <LinkedResource identifier="currentpopulation" source="OutpostData::CurrentPopulation" simulatedvalue="9"/>
           </Resources>"#,
    )
    .unwrap();
    let data = HomeHarbor::build(&Files {
        resources: vec![PrefabSource {
            root: &doc.root,
            priority: 0,
        }],
        ..Files::default()
    });
    assert_eq!(data.errors, []);
    fixtures::content().with_home_harbor(data, &[])
}

fn new_map(c: &MapContent) -> CampaignMap {
    let options = GenerationOptions::single_player("seed1");
    let mut unsynced = MtRandom::from_u32(1);
    let texts = fixtures::texts();
    generate(c, &texts, &options, &mut unsynced).unwrap().map
}

fn reload(el: &RawElement, c: &MapContent) -> CampaignMap {
    let options = LoadOptions {
        radiation_enabled: true,
        mode: GenerationMode::Client,
        level_difficulty_multiplier: 1.0,
    };
    let texts = fixtures::texts();
    load(el, c, &texts, &options, &mut MtRandom::from_u32(3))
        .unwrap()
        .map
}

/// The DLC's element of each location in a saved map.
fn data(map: &RawElement) -> Vec<String> {
    let locations = map.elements().map(|(_, e)| e).filter(|e| e.is("location"));
    let data = locations.filter_map(|l| l.child(ELEMENT));
    data.map(|d| d.write(LAYOUT)).collect()
}

fn food(map: &CampaignMap, c: &MapContent, i: usize) -> Option<String> {
    let saved = write(map, c);
    let id = i.to_string();
    let mut all = saved.elements().map(|(_, e)| e);
    let l = all.find(|e| e.is("location") && e.attr("i") == Some(&id))?;
    let stock = l.child(ELEMENT)?.child("ResourceManager")?;
    let mut all = stock.elements().map(|(_, e)| e);
    let food = all.find(|e| e.attr("identifier") == Some("food"))?;
    food.attr("Amount").map(str::to_owned)
}

#[test]
fn every_location_has_its_data_and_keeps_it() {
    let c = content();
    let map = new_map(&c);
    assert!(map.locations.iter().all(|l| l.outpost.is_some()));
    for l in &map.locations {
        let has_outpost = c.location_type(&l.location_type).unwrap().has_outpost;
        let stock = &l.outpost.as_ref().unwrap().stock;
        assert_eq!(stock.is_some(), has_outpost, "{}", l.location_type);
    }
    let saved = write(&map, &c);
    let second = write(&reload(&saved, &c), &c);
    assert_eq!(data(&second), data(&saved));
    // Loading adds timers of its own once.
    let third = write(&reload(&second, &c), &c);
    assert_eq!(third.write(LAYOUT), second.write(LAYOUT));
    // Generated again, the same place has the same.
    let k = map.locations.iter().position(|l| {
        let o = l.outpost.as_ref();
        o.is_some_and(|o| o.stock.is_some())
    });
    let k = k.unwrap();
    assert_eq!(food(&new_map(&c), &c, k), food(&map, &c, k));
    assert!(food(&map, &c, k).is_some());
}

#[test]
fn a_world_step_changes_every_outpost() {
    let c = content();
    let mut map = new_map(&c);
    let amount = |m: &CampaignMap, i| food(m, &c, i).and_then(|f| f.parse::<f32>().ok());
    let before: Vec<_> = (0..map.locations.len()).map(|i| amount(&map, i)).collect();
    let mut unsynced = MtRandom::from_u32(5);
    let at = map
        .locations
        .iter()
        .position(|l| l.outpost.as_ref().is_some_and(|o| o.stock.is_some()))
        .unwrap();
    map.locations[at].base_population = 20;
    map.locations[at].initial_population = 20;
    map.locations[at].outpost.as_mut().unwrap().player_owned = true;
    world_step(&mut map, &c, &|_| false, &mut unsynced);
    for (i, b) in before.iter().enumerate() {
        assert_eq!(amount(&map, i), b.map(|b| b + 1.0), "location {i}");
    }
    let owned = map.locations[at].outpost.as_ref().unwrap();
    assert!((200..240).contains(&owned.wallet), "{}", owned.wallet);
    let others = map.locations.iter().enumerate().filter(|(i, _)| *i != at);
    let others = others.filter_map(|(_, l)| l.outpost.as_ref());
    assert!(others.into_iter().all(|o| o.wallet == 0));
    // The wallet and whose it is are saved.
    let again = reload(&write(&map, &c), &c);
    let back = again.locations[at].outpost.as_ref().unwrap();
    assert_eq!((back.player_owned, back.wallet), (true, owned.wallet));
}

#[test]
fn new_resources_come_with_a_new_type() {
    let c = content();
    let mut map = new_map(&c);
    let bare = c.location_types.iter().find(|t| !t.has_outpost);
    let bare = bare.map(|t| t.identifier.clone());
    let at = map
        .locations
        .iter()
        .position(|l| l.outpost.as_ref().is_some_and(|o| o.stock.is_some()))
        .unwrap();
    if let Some(bare) = bare {
        map.locations[at].location_type = bare;
        world_step(&mut map, &c, &|_| false, &mut MtRandom::from_u32(5));
        assert!(map.locations[at].outpost.as_ref().unwrap().stock.is_none());
    }
}

#[test]
fn what_is_not_known_yet_stays_in_the_save() {
    let c = content();
    let map = new_map(&c);
    let text = write(&map, &c).write(LAYOUT);
    let at = text.find("</PersistentOutpostData>").unwrap();
    let extra = r#"<OutpostDwellerManager later="1"><Dweller name="a" /></OutpostDwellerManager>"#;
    let text = format!("{}{extra}{}", &text[..at], &text[at..]);
    let text = text.replacen(
        "<PersistentOutpostData ",
        r#"<PersistentOutpostData IsPlayerOwned="True" Odd="7" "#,
        1,
    );
    let root = RawDocument::parse(&text).unwrap().root;
    let with = write(&reload(&root, &c), &c).write(LAYOUT);
    for part in [
        r#"later="1""#,
        r#"name="a""#,
        r#"Odd="7""#,
        r#"IsPlayerOwned="True""#,
    ] {
        assert!(with.contains(part), "{part}");
    }
    // Without the DLC nothing of it is touched.
    let plain = fixtures::content();
    let without = write(&reload(&root, &plain), &plain);
    assert_eq!(data(&without), data(&root));
}

fn wealth(map: &CampaignMap, c: &MapContent, i: usize) -> f32 {
    let l = &map.locations[i];
    let all = l.outpost.as_ref().unwrap().amounts(c, l, i);
    all.iter().find(|(id, _)| id == "wealth").unwrap().1
}

#[test]
fn money_spent_makes_the_outpost_richer() {
    let c = content();
    let mut map = new_map(&c);
    let has = |l: &crate::map::Location| l.outpost.as_ref().unwrap().stock.is_some();
    let at = map.locations.iter().position(has).unwrap();
    map.current_location = Some(at);
    let before = wealth(&map, &c, at);
    money_spent(&mut map, &c, 250);
    money_spent(&mut map, &c, 0);
    assert!((wealth(&map, &c, at) - before - 2.5).abs() < 1e-3);
    // Until the player leaves, the log owes a line; the save knows.
    let again = reload(&write(&map, &c), &c);
    let owed = |m: &CampaignMap| m.locations[at].outpost.as_ref().unwrap().pending_wealth;
    assert_eq!(owed(&again), 2.5);
    leave(&mut map, &c);
    leave(&mut map, &c);
    let outpost = map.locations[at].outpost.as_ref().unwrap();
    assert_eq!(outpost.stock.as_ref().unwrap().log.steps().len(), 1);
    assert_eq!(owed(&map), 0.0);
}

#[test]
fn a_campaign_keeps_its_research() {
    let doc = Document::parse(
        r#"<R><Technologies>
             <Technology identifier="first" cost="5" unlockedbydefault="true" tier="t" category="c"/>
             <Technology identifier="second" cost="5" tier="t" category="c"/>
           </Technologies></R>"#,
    )
    .unwrap();
    let recipes = Document::parse(
        r#"<TechnologyRecipeUnlocks><Any overrideidentifier="u" technologyprefab="second" unlockitemidentifiers="lamp"/></TechnologyRecipeUnlocks>"#,
    )
    .unwrap();
    let resources =
        Document::parse(r#"<Resources><SimpleResource identifier="wealth"/></Resources>"#).unwrap();
    let source = |root| vec![PrefabSource { root, priority: 0 }];
    let data = HomeHarbor::build(&Files {
        resources: source(&resources.root),
        technologies: source(&doc.root.children[0]),
        recipes: source(&recipes.root),
        ..Files::default()
    });
    assert_eq!(
        (data.technologies.len(), data.recipes.len()),
        (2, 1),
        "{:?}",
        data.errors
    );
    let c = fixtures::content().with_home_harbor(data, &[]);
    let data = &c.home_harbor;
    let mut map = new_map(&c);
    let mut campaign = Campaign::default();
    let known = |_: &str| true;
    let mut p = Progress::load(data, &known, &mut campaign, &map).unwrap();
    // Nobody asked for research: the save has none.
    p.write(&mut campaign);
    let el = campaign.source.element().unwrap();
    assert!(el.child("ResearchManager").is_none());
    assert_eq!(el.attr("PlayerHasOwnedOutpost"), Some("false"));

    let second = data.technology("second").unwrap().clone();
    let state = p.research(data, &mut campaign);
    assert!(state.is_finished("first"));
    state.select(&second);
    // No station works on this tier: the points are lost.
    p.add_points(data, &mut campaign, &map, 3);
    assert_eq!(p.research(data, &mut campaign).active, None);
    let station = Document::parse(
        r#"<ResourceGenerator isactive="true" unlockresearchtiers="t" uniqueid="7"/>"#,
    )
    .unwrap();
    let outpost = map.locations[0].outpost.as_mut().unwrap();
    outpost.player_owned = true;
    let station = Generator::load(&station.root, &|_| None, &mut Vec::new());
    outpost.generators.push(station);
    map.discovered = vec![0];
    p.research(data, &mut campaign).select(&second);
    p.add_points(data, &mut campaign, &map, 3);
    assert!(campaign.unlocked_recipes.is_empty());
    p.write(&mut campaign);
    let mut again = Progress::load(data, &known, &mut campaign, &map).unwrap();
    assert!(again.has_owned, "an outpost is the player's");
    assert_eq!(
        again.research(data, &mut campaign),
        p.research(data, &mut campaign)
    );
    again.add_points(data, &mut campaign, &map, 9);
    assert!(again.research(data, &mut campaign).is_finished("second"));
    assert_eq!(campaign.unlocked_recipes[0].identifier, "lamp");
    // Written twice, it stands there once.
    again.write(&mut campaign);
    again.write(&mut campaign);
    let el = campaign.source.element().unwrap();
    let all = el.elements().filter(|(_, e)| e.is("ResearchManager"));
    assert_eq!(all.count(), 1);
}

fn session(map: CampaignMap) -> GameSession {
    let mut saved = Session::new();
    saved.campaign = Some(Campaign::default());
    GameSession {
        load_path: Default::default(),
        save_path: Default::default(),
        archive: SaveArchive {
            session: saved,
            subs: Vec::new(),
            other: Vec::new(),
        },
        map,
        synced: MtRandom::from_u32(1),
        unsynced: MtRandom::from_u32(2),
        first_round: false,
        saved_on_start: true,
        pending_crew: Vec::new(),
        info_ids: Default::default(),
        trade: Default::default(),
        next_round: None,
        items_relocated: false,
        round_level: None,
        pending_summary: None,
        services: Default::default(),
        map_memory: Default::default(),
        home_harbor: Some(Box::default()),
        players: None,
        kept_experience: Vec::new(),
    }
}

#[test]
fn events_ask_and_change_an_outpost() {
    use abyssal_content::home_harbor::events::{deed, question};
    let c = content();
    let mut map = new_map(&c);
    let has = |l: &crate::map::Location| l.outpost.as_ref().unwrap().stock.is_some();
    let places: Vec<usize> = (0..map.locations.len())
        .filter(|&i| has(&map.locations[i]))
        .collect();
    let (here, there) = (places[0], places[1]);
    map.current_location = Some(here);
    let mut s = session(map);
    let ends = Ends::new(&s.map, [Some(here), Some(there)], None);
    let ask_it = |s: &mut GameSession, attrs: &str| {
        let doc = Document::parse(&format!("<CheckResourceAction {attrs}/>")).unwrap();
        let q = question(&doc.root, &mut Vec::new()).unwrap();
        ask(s, &c, &q, &ends, &mut None)
    };
    let act = |s: &mut GameSession, attrs: &str| {
        let doc = Document::parse(&format!("<ModifyResourceAction {attrs}/>")).unwrap();
        carry_out(s, &c, &deed(&doc.root).unwrap(), &ends);
    };
    act(&mut s, r#"resource="wealth" operation="set" value="40""#);
    assert!(ask_it(&mut s, r#"resource="wealth" condition="eq 40""#));
    assert!(ask_it(&mut s, r#"resource="wealth" value="gt food""#));
    assert!(!ask_it(&mut s, r#"resource="wealth" condition="lt 40""#));
    assert!(
        !ask_it(&mut s, r#"resource="gold" condition="gte 0""#),
        "nobody has it"
    );
    // The other end of the level, and a line in its log.
    act(
        &mut s,
        r#"resource="food" operation="subtract" value="4" targetlocation="EndLocation" source="CrewReturned""#,
    );
    let log = |s: &GameSession, i: usize| {
        let stock = s.map.locations[i].outpost.as_ref().unwrap().stock.as_ref();
        stock.unwrap().log.steps().to_vec()
    };
    let lines = log(&s, there);
    assert_eq!((lines.len(), lines[0].1.len()), (1, 1));
    let line = &lines[0].1[0];
    assert_eq!((line.change, line.location), (-4.0, Some(there)));
    // Nothing told: nothing logged.
    assert!(log(&s, here).is_empty());
    act(
        &mut s,
        r#"resource="wealth" operation="add" value="5" source="EventDwellerInteraction""#,
    );
    let text = log(&s, here)[0].1[0].text_key();
    assert_eq!(text, "economylog.increasedbydwellerevent");
    // Half of what is asked: about every other time.
    act(&mut s, r#"resource="wealth" value="50""#);
    let mut often = |attrs: &str| (0..400).filter(|_| ask_it(&mut s, attrs)).count();
    let half = often(r#"resource="wealth" condition="gte 100" probabilitybased="true""#);
    assert!((150..250).contains(&half), "{half}");
    let less = often(r#"resource="wealth" condition="lt 50" probabilitybased="true""#);
    assert_eq!(less, 0);
}

/// Content with a resource that sends goods to a neighbour that has less.
fn sending_content(trigger: &str) -> MapContent {
    let resources = format!(
        r#"<Resources>
             <SimpleResource identifier="wealth"/>
             <SimpleResource identifier="food" defaultamount="10,11">{trigger}</SimpleResource>
           </Resources>"#
    );
    let doc = Document::parse(&resources).unwrap();
    let data = HomeHarbor::build(&Files {
        resources: vec![PrefabSource {
            root: &doc.root,
            priority: 0,
        }],
        ..Files::default()
    });
    assert_eq!(data.errors, []);
    let missions = Document::parse(
        r#"<Missions><CargoMission identifier="goods" tags="goods" commonness="1" allowmultiple="false"/></Missions>"#,
    )
    .unwrap();
    let missions = MissionContent::build(&[MissionSource {
        root: &missions.root,
        priority: 0,
        package: MissionPackage::default(),
        folder: String::new(),
        resolve: &|_| None,
    }]);
    let c = fixtures::content().with_missions(missions);
    c.with_home_harbor(data, &[])
}

const GOODS: &str = r#"<MissionTrigger missionidentifier="goods" maxdistancefromdestinationoutpost="2">
    <Conditional resource="food" condition="gt 20"/>
    <Conditional resource="food" condition="lt 5" comparefromdestinationoutpost="true"/>
    <Generation resource="food"><Subtract constant="8"/></Generation>
    <Generation resource="food" target="destination"><Add constant="6"/></Generation>
  </MissionTrigger>"#;

fn have(map: &CampaignMap, c: &MapContent, i: usize) -> f32 {
    let l = &map.locations[i];
    let all = l.outpost.as_ref().unwrap().amounts(c, l, i);
    all.iter().find(|(id, _)| id == "food").unwrap().1
}

fn set_food(s: &mut GameSession, c: &MapContent, i: usize, amount: i32) {
    use abyssal_content::home_harbor::events::deed;
    let xml = format!(r#"<ModifyResourceAction resource="food" value="{amount}"/>"#);
    let deed = deed(&Document::parse(&xml).unwrap().root).unwrap();
    s.map.current_location = Some(i);
    let ends = Ends::new(&s.map, [None, None], None);
    carry_out(s, c, &deed, &ends);
}

#[test]
fn an_outpost_sends_goods_to_one_that_lacks_them() {
    let c = sending_content(GOODS);
    let map = new_map(&c);
    let has = |m: &CampaignMap, l: usize| m.locations[l].outpost.as_ref().unwrap().stock.is_some();
    // An outpost with another within two connections.
    let (from, way) = (0..map.locations.len())
        .filter(|&l| has(&map, l))
        .find_map(|l| {
            let all = ways(&map, l, 2);
            Some((l, all.into_iter().find(|w| has(&map, w[w.len() - 1]))?))
        })
        .unwrap();
    let to = way[way.len() - 1];
    let mut s = session(map);
    s.map.locations[from].missions.clear();
    let sent = |s: &GameSession| {
        let all = s.map.locations[from].missions.available();
        let mut all = all.filter(|m| m.prefab.identifier == "goods");
        all.next().map(|m| (m.path.clone(), m.origin))
    };
    let step = |s: &mut GameSession| {
        world_step(&mut s.map, &c, &|_| false, &mut MtRandom::from_u32(5));
    };
    // Enough here, but nobody lacks it.
    set_food(&mut s, &c, from, 30);
    step(&mut s);
    assert_eq!(sent(&s), None);
    // One lacks it: the goods leave here and are on their way.
    set_food(&mut s, &c, to, 2);
    step(&mut s);
    let (path, origin) = sent(&s).expect("sent");
    assert_eq!(
        (path[0], path[path.len() - 1], origin),
        (from, to, Some(from))
    );
    assert_eq!((have(&s.map, &c, from), have(&s.map, &c, to)), (22.0, 8.0));
    // It has enough now.
    step(&mut s);
    assert_eq!((have(&s.map, &c, from), have(&s.map, &c, to)), (22.0, 8.0));
}

#[test]
fn an_event_makes_a_neighbour_send_a_mission() {
    use abyssal_content::home_harbor::events::question;
    let c = sending_content("");
    let map = new_map(&c);
    let has = |m: &CampaignMap, l: usize| m.locations[l].outpost.as_ref().unwrap().stock.is_some();
    let (from, to) = (0..map.locations.len())
        .filter(|&l| has(&map, l))
        .find_map(|l| {
            let all = ways(&map, l, 2);
            let w = all.into_iter().find(|w| has(&map, w[w.len() - 1]))?;
            Some((l, w[w.len() - 1]))
        })
        .unwrap();
    let mut s = session(map);
    for l in &mut s.map.locations {
        l.missions.clear();
    }
    set_food(&mut s, &c, from, 30);
    set_food(&mut s, &c, to, 2);
    let xml = GOODS.replace("MissionTrigger", "TryTriggerResourceMissionAction");
    let q = question(&Document::parse(&xml).unwrap().root, &mut Vec::new()).unwrap();
    let ends = Ends::new(&s.map, [None, None], None);
    let mut told = None;
    assert!(ask(&mut s, &c, &q, &ends, &mut told));
    assert_eq!(told.unwrap().identifier, "goods");
    assert_eq!((have(&s.map, &c, from), have(&s.map, &c, to)), (22.0, 8.0));
    // Nobody lacks anything now.
    assert!(!ask(&mut s, &c, &q, &ends, &mut None));
    assert!(s.map.locations.iter().all(|l| l.outpost.is_some()));
}

/// Content with the location type of the player's outposts.
fn claiming_content() -> MapContent {
    let mut c = sending_content("");
    let of = c.location_type_index("Outpost").unwrap();
    let mut players = c.location_types[of].clone();
    players.identifier = "PlayerOutpost".to_owned();
    players.outpost_team = OutpostTeam::Team1;
    c.location_types.push(players);
    c
}

#[test]
fn an_outpost_changes_hands_and_back() {
    let c = claiming_content();
    let texts = fixtures::texts();
    let mut map = new_map(&c);
    let has = |l: &crate::map::Location| {
        l.outpost.as_ref().unwrap().stock.is_some()
            && l.faction.is_some()
            && !l.is_gate_between_biomes
            && !l.type_changes_blocked(&c)
    };
    let at = map.locations.iter().position(has).unwrap();
    let was = map.locations[at].clone();
    map.locations[at].initial_population = 12;
    map.locations[at].base_population = 12;
    let faction = was.faction.clone();
    let taken = map.locations[at].outpost.as_mut().unwrap();
    taken.set_conquered(true, faction.as_deref());
    assert!(taken.was_conquered(faction.as_deref()) && taken.was_conquered(None));
    assert!(!taken.was_conquered(Some("others")));
    let mut rng = MtRandom::from_u32(5);
    let mut set = |map: &mut CampaignMap, owned, force| {
        set_owned(map, &c, &texts, at, (owned, force), &mut rng)
    };
    assert!(set(&mut map, true, false));
    assert!(!set(&mut map, true, false), "it is already");
    let l = &map.locations[at];
    assert_eq!(
        (l.location_type.as_str(), l.faction.as_deref()),
        ("PlayerOutpost", None)
    );
    assert_eq!(
        (l.base_population, l.initial_population),
        (12, 12),
        "the people stay"
    );
    assert_eq!(l.previous_faction, faction);
    let o = l.outpost.as_ref().unwrap();
    assert!(o.player_owned && !o.was_conquered(None) && o.stock.is_some());
    // It is saved, and comes back as the player's.
    let again = reload(&write(&map, &c), &c);
    let back = &again.locations[at];
    assert_eq!(back.location_type, "PlayerOutpost");
    assert!(back.outpost.as_ref().unwrap().player_owned);
    assert!(set(&mut map, false, false));
    let l = &map.locations[at];
    assert_eq!(l.location_type, was.location_type);
    assert!(!l.outpost.as_ref().unwrap().player_owned);
    // A gate changes hands by force only.
    map.locations[at].is_gate_between_biomes = true;
    assert!(!set(&mut map, true, false));
    assert!(set(&mut map, true, true));
    // The story starts over: the faction has it again, the shortcut stays.
    map.locations[at].original_faction.clone_from(&faction);
    map.locations[at].outpost.as_mut().unwrap().has_shortcut = true;
    reset(&mut map, &c, &texts, &mut MtRandom::from_u32(6));
    let l = &map.locations[at];
    assert_eq!(
        (&l.location_type, &l.faction),
        (&was.location_type, &faction)
    );
    let o = l.outpost.as_ref().unwrap();
    assert!(!o.player_owned && o.has_shortcut);
}
