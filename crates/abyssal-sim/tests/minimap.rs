// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status monitors on hand-written fixtures (`docs/specs/status-monitor.md`
//! §3, §9.1, §22.1).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::water::HullState;
use abyssal_sim::sim::{EntityIndex, minimap};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="monitor">
    <Sprite texture="m.png" sourcerect="0,0,8,8"/>
    <MiniMap canbeselected="true"/>
  </Item>
  <Item identifier="monitor2">
    <Sprite texture="m.png" sourcerect="0,0,8,8"/>
    <MiniMap canbeselected="true" RequireOxygenDetectors="false" ShowHullIntegrity="true"/>
  </Item>
  <Item identifier="wdet">
    <Sprite texture="w.png" sourcerect="0,0,8,8"/>
    <WaterDetector/>
  </Item>
  <Item identifier="odet">
    <Sprite texture="o.png" sourcerect="0,0,8,8"/>
    <OxygenDetector/>
  </Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }])
}

/// Hull 1 alone; hulls 2 and 3 linked; one outer gap on hull 1.
const ROOMS: &str = r#"<Hull ID="1" rect="0,200,400,200" water="20000"/>
  <Hull ID="2" rect="400,200,400,200" water="0" linked="3"/>
  <Hull ID="3" rect="800,200,400,200" water="40000" linked="2"/>
  <Gap ID="4" rect="-10,150,10,100" horizontal="true"/>"#;

/// Runtime ids are 1.. in file order: hulls 1–3, the gap 4, items 5….
fn build(items: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Mon" type="Player" gameversion="1.15.40.0">{ROOMS}{items}</Submarine>"#
    );
    let prefabs = prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn entity(sim: &Simulation, id: u16) -> bevy_ecs::prelude::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(EntityId(id))
        .expect("entity")
}

#[test]
fn properties_default_and_saved_values() {
    let sim = build(
        r#"<Item ID="5" name="" identifier="monitor" rect="100,100,8,8"/>
           <Item ID="6" name="" identifier="monitor" rect="100,100,8,8">
             <MiniMap RequireOxygenDetectors="false" EnableItemFinder="false"/>
           </Item>"#,
    );
    let a = sim.status_monitor(EntityId(5)).expect("monitor");
    assert!(a.require_oxygen && !a.require_water && a.show_hull_integrity);
    assert_eq!(a.enable, [true; 3]);
    let b = sim.status_monitor(EntityId(6)).expect("monitor");
    assert!(!b.require_oxygen);
    assert_eq!(b.enable, [true, true, false]);
}

#[test]
fn detector_percentage_rule() {
    let sim = build("");
    let h = |id| {
        sim.world()
            .get::<HullState>(entity(&sim, id))
            .expect("hull")
            .clone()
    };
    // 20000 / (400 × 200) = 25 %.
    assert_eq!(minimap::detector_water(&h(1)), 25.0);
    assert_eq!(minimap::detector_water(&h(2)), 0.0);
    let mut tiny = h(1);
    tiny.water = 400.0; // water ÷ width = 1 → 0
    assert_eq!(minimap::detector_water(&tiny), 0.0);
    tiny.water = 401.0;
    assert_eq!(minimap::detector_water(&tiny), 1.0);
}

#[test]
fn oxygen_needs_detectors_by_default() {
    let mut sim = build(r#"<Item ID="5" name="" identifier="monitor" rect="100,100,8,8"/>"#);
    let v = sim
        .status_monitor_update(EntityId(5), 1.0 / 60.0, 0.0, None)
        .expect("view");
    assert!(v.powered && v.in_sub);
    assert_eq!(v.hulls.len(), 3);
    assert!(v.hulls.iter().all(|h| h.oxygen.is_none()));
    // Water is read from the hulls (RequireWaterDetectors false).
    assert_eq!(v.hulls[0].water, Some(25.0));
    // The monitor is in hull 1: "you are here".
    assert_eq!(v.you_are_here.map(|y| y.0), Some(0));
}

#[test]
fn linked_hulls_show_averages_and_breaches() {
    let mut sim = build(r#"<Item ID="5" name="" identifier="monitor2" rect="100,100,8,8"/>"#);
    let v = sim
        .status_monitor_update(EntityId(5), 1.0 / 60.0, 0.0, None)
        .expect("view");
    let (a, b, c) = (&v.hulls[0], &v.hulls[1], &v.hulls[2]);
    assert_eq!(a.oxygen, Some(100.0));
    // Linked list includes the hull itself.
    assert_eq!(b.linked.len(), 2);
    let sorted = |v: &[usize]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v
    };
    assert_eq!(sorted(&b.linked), vec![1, 2]);
    assert_eq!(sorted(&c.linked), vec![1, 2]);
    assert!(a.linked.is_empty());
    // Water over the linked group: only hull 3 is wet, 50 % of its volume.
    assert_eq!(b.water, Some(50.0));
    assert_eq!(b.fill_water, Some(0.0));
    assert_eq!(c.fill_water, Some(50.0));
    // The outer gap is closed in the fixture (open 0 unless given).
    assert!(a.breach <= 1.0);
}

#[test]
fn oxygen_signals_set_received_data_and_go_stale() {
    let mut sim = build(
        r#"<Item ID="5" name="" identifier="monitor" rect="100,100,8,8"/>
           <Item ID="6" name="" identifier="odet" rect="500,100,8,8"/>"#,
    );
    let monitor = entity(&sim, 5);
    let src = entity(&sim, 6);
    sim.status_monitor_update(EntityId(5), 0.0, 0.0, None);
    assert!(minimap::signal(
        sim.world_mut(),
        monitor,
        "oxygen_data_in",
        "42.5",
        Some(src),
        10.0
    ));
    let v = sim
        .status_monitor_update(EntityId(5), 0.0, 0.5, None)
        .expect("view");
    // Hull 2 got it; its linked hull 3 too (one level).
    assert_eq!(v.hulls[1].oxygen, Some(42.5));
    assert_eq!(v.hulls[2].oxygen, Some(42.5));
    assert_eq!(v.hulls[0].oxygen, None);
    // Unparsable value → random in [0, 100).
    minimap::signal(
        sim.world_mut(),
        monitor,
        "oxygen_data_in",
        "x",
        Some(src),
        10.0,
    );
    let r = sim.status_monitor(EntityId(5)).expect("m").records[&entity(&sim, 2)]
        .received_oxygen
        .expect("value");
    assert!((0.0..100.0).contains(&r));
    // A stale reset more than 1 s after the signal clears it (the tick's
    // total time is far below 10 s here, so nothing is stale yet).
    let v = sim
        .status_monitor_update(EntityId(5), 0.0, 2.0, None)
        .expect("view");
    assert!(v.hulls[1].oxygen.is_some());
    // A signal at total time 0, then 1.5 s of ticks: the next reset (due
    // once per wall-clock second) clears it.
    minimap::signal(
        sim.world_mut(),
        monitor,
        "oxygen_data_in",
        "50",
        Some(src),
        0.0,
    );
    for _ in 0..90 {
        sim.tick();
    }
    let v = sim
        .status_monitor_update(EntityId(5), 0.0, 4.0, None)
        .expect("view");
    assert_eq!(v.hulls[1].oxygen, None);
}

#[test]
fn water_signal_needs_a_water_detector() {
    let mut sim = build(
        r#"<Item ID="5" name="" identifier="monitor" rect="100,100,8,8"/>
           <Item ID="6" name="" identifier="odet" rect="900,100,8,8"/>
           <Item ID="7" name="" identifier="wdet" rect="900,100,8,8"/>"#,
    );
    let monitor = entity(&sim, 5);
    let (o, w) = (entity(&sim, 6), entity(&sim, 7));
    minimap::signal(sim.world_mut(), monitor, "water_data_in", "1", Some(o), 0.0);
    let rec = |sim: &Simulation, h| {
        sim.status_monitor(EntityId(5)).expect("m").records[&entity(sim, h)].clone()
    };
    assert_eq!(rec(&sim, 3).received_water, None);
    minimap::signal(sim.world_mut(), monitor, "water_data_in", "1", Some(w), 0.0);
    assert_eq!(rec(&sim, 3).received_water, Some(50.0));
    // The directly linked hull gets its own percentage, not the time.
    assert_eq!(rec(&sim, 2).received_water, Some(0.0));
    // Records made by a signal keep an empty linked list (quirk).
    assert!(rec(&sim, 2).linked.is_empty());
}
