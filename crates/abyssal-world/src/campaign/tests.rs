// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Campaign progression with hand-written fixtures: the available
//! transition table (round-flow §7.5), map effects (`campaign-map.md`
//! §10.3), world steps (§10.4, §9.4) and the submarine regeneration
//! (`submarine-format.md` §4.9).

#![allow(clippy::unwrap_used)]

use abyssal_core::collections::HashMap;

use abyssal_core::random::MtRandom;
use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session::{Campaign, MetaValue, Metadata};
use abyssal_sim::sim::campaign::ItemSave;
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, Rect, Submarine};
use abyssal_xml::Document;

use super::capture::{ItemIndex, regenerate_sub};
use super::transition::*;
use super::world_step::{WorldStepInput, progress_world};
use crate::map::fixtures;
use crate::map::model::KilledCharacter;
use crate::map::{CampaignMap, Connection, LevelData, LevelType, Location, MapContent};

fn level(seed: &str, t: LevelType) -> LevelData {
    LevelData {
        seed: seed.to_owned(),
        level_type: t,
        difficulty: 10.0,
        biome: "shallows".to_owned(),
        generation_params: "shallowsa".to_owned(),
        size: [10_000, 8000],
        initial_depth: 1000,
        has_beacon_station: false,
        is_beacon_active: false,
        has_hunting_grounds: false,
        originally_had_hunting_grounds: false,
        forced_outpost_params: None,
        event_history: Vec::new(),
        non_repeatable_events: Vec::new(),
        finished_events: Vec::new(),
        exhausted_event_sets: Vec::new(),
        events_exhausted: false,
        finished_source: None,
        source: None,
    }
}

/// L0 (Outpost) —c0— L1 (None) —c1— L2 (Outpost).
fn map() -> CampaignMap {
    let mut locs = vec![
        Location::new("Outpost", [0.0, 0.0]),
        Location::new("None", [100.0, 0.0]),
        Location::new("Outpost", [200.0, 0.0]),
    ];
    for (i, l) in locs.iter_mut().enumerate() {
        l.display_name = format!("Loc{i}");
        l.name_identifier = format!("generic.{i}");
        l.biome = Some("shallows".to_owned());
        l.level = Some(level(&format!("loc{i}"), LevelType::Outpost));
    }
    locs[0].connections = vec![0];
    locs[1].connections = vec![0, 1];
    locs[2].connections = vec![1];
    let conn = |a: usize, b: usize, seed: &str| Connection {
        locations: [a, b],
        length: 100.0,
        biome: Some("shallows".to_owned()),
        difficulty: 10.0,
        level: Some(level(seed, LevelType::LocationConnection)),
        passed: false,
        locked: false,
        source: None,
    };
    CampaignMap {
        seed: "t".to_owned(),
        width: 300,
        height: 100,
        locations: locs,
        connections: vec![conn(0, 1, "c0"), conn(1, 2, "c1")],
        start_location: Some(0),
        end_locations: Vec::new(),
        current_location: Some(0),
        selected_location: None,
        selected_connection: None,
        current_location_connection: None,
        world_step_count: 0,
        discovered: vec![0],
        visited: vec![0],
        visited_remotely: Vec::new(),
        furthest_discovered: Some(0),
        order_tracking_unknown: false,
        radiation: None,
        loaded_version: None,
        discovered_source: None,
        visited_source: None,
        source: None,
    }
}

fn sub(position: [f32; 2], docked_to: Vec<usize>, outpost: bool) -> SubFacts {
    SubFacts {
        outpost,
        player: !outpost,
        team1: !outpost,
        position,
        borders: WorldRect {
            x: position[0] - 100.0,
            y: position[1] + 100.0,
            w: 200.0,
            h: 200.0,
        },
        docked_to,
        ..SubFacts::default()
    }
}

fn exits(outpost_level: bool, main_at: [f32; 2]) -> ExitInput {
    ExitInput {
        outpost_level,
        start_exit: [0.0, 0.0],
        end_exit: [50_000.0, 0.0],
        main: 0,
        subs: vec![sub(main_at, Vec::new(), false)],
        players: vec![Some(0)],
        ..ExitInput::default()
    }
}

#[test]
fn outpost_level_leaves_only_with_a_destination() {
    let content = fixtures::content();
    let mut m = map();
    let lvl = LoadedLevel {
        data: m.locations[0].level.clone(),
        start: Some(0),
        ..LoadedLevel::default()
    };
    let e = exits(true, [0.0, 0.0]);
    let a = available(&m, &content, &lvl, &e, None);
    assert_eq!(a.kind, TransitionKind::None);
    assert!(a.next.is_none());
    select_location(&mut m, 1);
    assert_eq!(m.selected_connection, Some(0));
    let a = available(&m, &content, &lvl, &e, None);
    assert_eq!(a.kind, TransitionKind::Leave);
    assert_eq!(a.next.as_ref().unwrap().seed, "c0");
    let label = button_label(&a, &lvl, true, ButtonFacts::default()).unwrap();
    assert_eq!(label.key, "LeaveLocation");
    assert_eq!(label.location, Some(0));
}

#[test]
fn connection_level_exits_pick_next_back_and_empty_kinds() {
    let content = fixtures::content();
    let mut m = map();
    select_location(&mut m, 1);
    let lvl = LoadedLevel {
        data: m.connections[0].level.clone(),
        start: Some(0),
        end: Some(1),
        has_start_outpost: true,
        has_end_outpost: false,
    };
    // Mid-level: nothing.
    let a = available(&m, &content, &lvl, &exits(false, [25_000.0, 0.0]), None);
    assert_eq!(a.kind, TransitionKind::None);
    assert!(a.leaving.is_none());
    // At the end exit of an empty location: next-empty along the selected
    // connection.
    let a = available(&m, &content, &lvl, &exits(false, [49_000.0, 0.0]), None);
    assert_eq!(a.kind, TransitionKind::NextEmpty);
    assert_eq!(a.next.as_ref().unwrap().seed, "c0");
    assert!(a.at_end);
    // Back at the start (the current location has an outpost).
    let a = available(&m, &content, &lvl, &exits(false, [5_999.0, 0.0]), None);
    assert_eq!(a.kind, TransitionKind::Back);
    assert_eq!(a.next.unwrap().seed, "loc0");
    // 6000 px is not "within" (strict).
    let a = available(&m, &content, &lvl, &exits(false, [6_000.0, 0.0]), None);
    assert_eq!(a.kind, TransitionKind::None);
    // The second leg: docked to the end outpost → next.
    m.current_location = Some(1);
    select_location(&mut m, 2);
    let lvl2 = LoadedLevel {
        data: m.connections[1].level.clone(),
        start: Some(1),
        end: Some(2),
        has_start_outpost: false,
        has_end_outpost: true,
    };
    let mut e = exits(false, [30_000.0, 0.0]);
    e.end_outpost = Some(1);
    e.subs[0].docked_to = vec![1];
    e.subs.push(sub([30_100.0, 0.0], vec![0], true));
    let a = available(&m, &content, &lvl2, &e, None);
    assert_eq!(a.kind, TransitionKind::Next);
    assert_eq!(a.next.unwrap().seed, "loc2");
    // Docked: the button is hidden (auto trigger instead).
    let facts = ButtonFacts {
        docked_to_end: true,
        ..ButtonFacts::default()
    };
    let a = available(&m, &content, &lvl2, &e, None);
    assert!(button_label(&a, &lvl2, false, facts).is_none());
}

#[test]
fn leaving_the_main_sub_behind_blocks_the_transition() {
    let content = fixtures::content();
    let mut m = map();
    select_location(&mut m, 1);
    let lvl = LoadedLevel {
        data: m.locations[0].level.clone(),
        start: Some(0),
        ..LoadedLevel::default()
    };
    let mut e = exits(true, [0.0, 0.0]);
    // A second player sub far away is "left behind", the main sub is not.
    e.subs.push(sub([90_000.0, 0.0], Vec::new(), false));
    assert_eq!(e.left_behind(0), vec![1]);
    let a = available(&m, &content, &lvl, &e, None);
    assert_eq!(a.kind, TransitionKind::Leave);
}

#[test]
fn map_effects_move_visit_and_record_the_location() {
    let mut m = map();
    select_location(&mut m, 1);
    let lvl = LoadedLevel {
        data: m.connections[0].level.clone(),
        start: Some(0),
        end: Some(1),
        ..LoadedLevel::default()
    };
    let mut meta = Metadata::default();
    assert!(apply_map_effects(
        &mut m,
        TransitionKind::Next,
        &lvl,
        None,
        &mut meta
    ));
    assert_eq!(m.current_location, Some(1));
    assert!(m.connections[0].passed);
    assert!(m.discovered.contains(&1) && m.visited.contains(&1));
    assert_eq!(m.locations[1].times_visited, 1);
    assert_eq!(m.selected_location, None);
    // The original keeps the selected connection (the save writes only the
    // selected location).
    assert_eq!(m.selected_connection, Some(0));
    assert_eq!(meta.get("campaign.location.id"), Some(&MetaValue::Int(1)));
    assert_eq!(
        meta.get("campaign.location.name"),
        Some(&MetaValue::Identifier("generic.1".to_owned()))
    );
    // Back: visit and clear.
    select_location(&mut m, 2);
    assert!(apply_map_effects(
        &mut m,
        TransitionKind::Back,
        &lvl,
        None,
        &mut meta
    ));
    assert_eq!(m.locations[1].times_visited, 2);
    assert_eq!((m.selected_location, m.selected_connection), (None, None));
    // None is the coroutine's error.
    assert!(!apply_map_effects(
        &mut m,
        TransitionKind::None,
        &lvl,
        None,
        &mut meta
    ));
    // Set location marks the connection passed.
    set_location(&mut m, Some(2));
    assert!(m.connections[1].passed);
}

#[test]
fn world_step_count_per_round() {
    assert_eq!(world_steps(599.0, TransitionKind::Leave), 0);
    assert_eq!(world_steps(599.0, TransitionKind::Next), 1);
    assert_eq!(world_steps(599.0, TransitionKind::Teleport), 0);
    assert_eq!(world_steps(1300.0, TransitionKind::Back), 2);
    assert_eq!(world_steps(4000.0, TransitionKind::NextEmpty), 5);
}

fn type_change_content() -> MapContent {
    let types = Document::parse(
        r#"<locationtypes>
  <None hasoutpost="false" nameidentifiers="generic"/>
  <Outpost nameidentifiers="generic">
    <ChangeTo type="None" probability="1" requireddurationrange="2,3" cooldownafterchange="4"/>
  </Outpost>
</locationtypes>"#,
    )
    .unwrap();
    let factions = Document::parse(
        r#"<Factions><Faction identifier="alpha" initialreputation="0" minreputation="-100" maxreputation="100" reputationrecoverythreshold="-50" reputationrecoveryperworldstep="1"/></Factions>"#,
    )
    .unwrap();
    let levels = Document::parse(fixtures::LEVELS).unwrap();
    MapContent::build(&crate::map::MapContentFiles {
        location_types: vec![&types.root],
        factions: vec![&factions.root],
        level_params: vec![&levels.root],
        ..Default::default()
    })
}

#[test]
fn world_steps_age_locations_recover_reputation_and_change_types() {
    let content = type_change_content();
    let stores = crate::store::StoreContent::default();
    let texts = fixtures::texts();
    let input = WorldStepInput {
        content: &content,
        stores: &stores,
        texts: &texts,
        round_location: None,
        passed_levels: 0,
    };
    let mut m = map();
    // L2 is discovered (left of nothing further) and will change.
    m.discover(1);
    m.discover(2);
    m.visit(2, true, true, false);
    m.locations[2].killed_characters.push(KilledCharacter {
        id: "npc".into(),
        world_steps_since_killed: 0,
    });
    m.locations[2].level.as_mut().unwrap().finished_events = vec![("e".into(), 1)];
    let mut campaign = Campaign::default();
    let f = content.faction("alpha").unwrap().clone();
    super::reputation::set(&mut campaign, &f, -60.0);
    let mut rng = MtRandom::from_u32(1);
    let report = progress_world(&mut m, &mut campaign, &input, None, 1, &mut rng);
    assert_eq!(report.steps, 1);
    assert_eq!(m.world_step_count, 1);
    assert_eq!(m.locations[2].world_steps_since_visited, 1);
    assert_eq!(
        m.locations[2].killed_characters[0].world_steps_since_killed,
        1
    );
    assert!(
        m.locations[2]
            .level
            .as_ref()
            .unwrap()
            .finished_events
            .is_empty()
    );
    assert_eq!(super::reputation::value(&campaign, &f), -59.0);
    // The change is pending with a delay of Range(2, 3) = 2.
    assert!(m.locations[2].is("Outpost"));
    assert!(m.locations[2].pending_type_change.is_some());
    // The current location never changes.
    assert!(m.locations[0].is("Outpost"));
    progress_world(&mut m, &mut campaign, &input, None, 1, &mut rng);
    assert!(m.locations[2].is("Outpost"));
    let report = progress_world(&mut m, &mut campaign, &input, None, 1, &mut rng);
    assert!(m.locations[2].is("None"), "applied after the delay");
    assert_eq!(report.type_changes.len(), 1);
    assert_eq!(
        report.type_changes[0].message_tag,
        "LocationChange.Outpost.ChangeTo.None"
    );
    assert_eq!(m.locations[2].type_change_cooldown, 4);
    assert_eq!(super::reputation::value(&campaign, &f), -57.0);
}

trait IsType {
    fn is(&self, t: &str) -> bool;
}

impl IsType for Location {
    fn is(&self, t: &str) -> bool {
        self.is_type(t)
    }
}

const SUB_DOC: &str = "<Submarine name=\"Box\" gameversion=\"1.15.41.0\">\n  <Hull ID=\"1\" rect=\"-100,100,200,200\" />\n  <Item name=\"\" identifier=\"crate\" ID=\"3\" rect=\"0,0,32,32\" conditionpercentage=\"100\">\n    <ItemContainer contained=\"4\" />\n  </Item>\n  <Item name=\"\" identifier=\"tank\" ID=\"4\" rect=\"0,0,8,8\" conditionpercentage=\"100\" />\n  <Item name=\"\" identifier=\"rod\" ID=\"7\" rect=\"10,10,8,8\" conditionpercentage=\"80\" />\n</Submarine>";

fn record_sub() -> Submarine {
    Submarine {
        id: EntityId(65_532),
        name: "Box".to_owned(),
        sub_type: "Player".to_owned(),
        game_version: [1, 15, 41, 0],
        entities: Vec::new(),
        position: [0.0; 2],
        issues: Vec::new(),
        parent: None,
        containers: Default::default(),
        initial_supplies_spawned: false,
        manually_outfitted: false,
        hull_decals: Vec::new(),
        docked_at_load: None,
        left_here: false,
        id_offset: 1,
        context: Default::default(),
    }
}

fn item(id: u16, identifier: &str, place: ItemPlace, cond: f32) -> ItemSave {
    ItemSave {
        id: EntityId(id),
        identifier: identifier.to_owned(),
        sub: 0,
        place,
        rect: Rect {
            x: 0,
            y: 0,
            w: 8,
            h: 8,
        },
        body: None,
        condition: (cond, 100.0),
        tags: Vec::new(),
        id_card: None,
        containers: Vec::new(),
        placed: None,
        stats: None,
        made_later: false,
    }
}

fn entry() -> SubEntry {
    SubEntry {
        name: "Box".to_owned(),
        entry_name: "Box.sub".to_owned(),
        data: abyssal_formats::save::write::gzip(SUB_DOC.as_bytes()),
    }
}

fn text(e: &SubEntry) -> String {
    String::from_utf8(abyssal_formats::save::inflate(&e.data).unwrap()).unwrap()
}

#[test]
fn an_unchanged_submarine_regenerates_byte_for_byte() {
    // File ids 1, 3, 4, 7 → runtime 1, 2, 3, 4 (offset 1).
    let mut crate_item = item(2, "crate", ItemPlace::Free, 100.0);
    crate_item.containers = vec![vec![vec![EntityId(3)]]];
    let items = ItemIndex::new(vec![
        crate_item,
        item(
            3,
            "tank",
            ItemPlace::Container {
                container: EntityId(2),
                index: 0,
                slot: 0,
            },
            100.0,
        ),
        item(4, "rod", ItemPlace::Free, 80.0),
    ]);
    let r = regenerate_sub(
        &entry(),
        &[record_sub()],
        0,
        &items,
        &HashMap::default(),
        None,
        &|_| Vec::new(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(text(&r.entry), SUB_DOC);
}

#[test]
fn regeneration_updates_drops_and_adds_items() {
    let mut crate_item = item(2, "crate", ItemPlace::Free, 100.0);
    // The tank and a new item (runtime 5) stacked in slot 0.
    crate_item.containers = vec![vec![vec![EntityId(3), EntityId(5)]]];
    let items = ItemIndex::new(vec![
        crate_item,
        item(
            3,
            "tank",
            ItemPlace::Container {
                container: EntityId(2),
                index: 0,
                slot: 0,
            },
            50.0,
        ),
        // Runtime 4 (file 7) was removed. A new tank in the crate and one in
        // a character's inventory (not written into the submarine).
        item(
            5,
            "tank",
            ItemPlace::Container {
                container: EntityId(2),
                index: 0,
                slot: 0,
            },
            100.0,
        ),
        item(
            6,
            "tank",
            ItemPlace::Character {
                character: EntityId(90),
                slot: 3,
            },
            100.0,
        ),
    ]);
    let r = regenerate_sub(
        &entry(),
        &[record_sub()],
        0,
        &items,
        &HashMap::default(),
        None,
        &|_| Vec::new(),
        &mut |_| {},
    )
    .unwrap();
    let t = text(&r.entry);
    assert!(
        !t.contains("identifier=\"rod\""),
        "removed item dropped:\n{t}"
    );
    assert!(t.contains("<ItemContainer contained=\"4;8\" />"), "{t}");
    assert!(
        t.contains("identifier=\"tank\" ID=\"4\" rect=\"0,0,8,8\" conditionpercentage=\"50\""),
        "{t}"
    );
    assert!(
        t.contains("identifier=\"tank\" ID=\"8\""),
        "new item appended: {t}"
    );
    assert!(!t.contains("ID=\"9\""), "the held item is not in the sub");
    assert_eq!(r.written(0, EntityId(5)), Some(8));
    assert_eq!(r.written(0, EntityId(3)), Some(4));
    // The original loads it: the document parses and every ID is unique.
    let doc = Document::parse(&t).unwrap();
    let mut ids: Vec<&str> = doc
        .root
        .children
        .iter()
        .filter_map(|c| c.attr("ID"))
        .collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n);
}
