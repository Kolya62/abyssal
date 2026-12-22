// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! State that comes out of a save and goes back into one, on hand-written
//! fixtures: marks of the crew, items out of inventories, quality, power
//! groups, half-made things. Rules: `docs/specs/submarine-format.md` §4.9,
//! `docs/specs/save-format.md` §5.9.4, `docs/specs/fabricators.md` §3.16.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::crew::OrderTarget;
use abyssal_sim::sim::fabricators::FabState;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::{Document, Element};

const ITEMS: &str = r#"<Items>
  <Item identifier="fab" tags="fabricator"><Sprite texture="f.png" sourcerect="0,0,8,8"/>
    <Fabricator canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="5"/><ItemContainer capacity="1"/></Item>
  <Item identifier="decon" tags="deconstructor"><Sprite texture="d.png" sourcerect="0,0,8,8"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="3"/><ItemContainer capacity="5"/></Item>
  <Item identifier="ore"><Sprite texture="a.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Deconstruct time="2"><Item identifier="dust"/></Deconstruct></Item>
  <Item identifier="dust"><Sprite texture="a.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/></Item>
  <Item identifier="ingot"><Sprite texture="t.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Fabricate suitablefabricators="fabricator" requiredtime="10"><RequiredItem identifier="ore"/></Fabricate></Item>
  <Item identifier="radio"><Sprite texture="r.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <WifiComponent channel="1" linktochat="true"/></Item>
  <Item identifier="blade" health="100"><Sprite texture="b.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Quality><QualityStat stattype="Condition" value="0.1"/></Quality></Item>
  <Item identifier="memory"><Sprite texture="m.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <MemoryComponent value="0"/></Item>
  <Item identifier="clock"><Sprite texture="m.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <OscillatorComponent frequency="1" outputtype="Pulse"/>
    <ConnectionPanel><input name="set_frequency"/><input name="set_outputtype"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="splitter" tags="junctionbox"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <PowerDistributor/>
    <ConnectionPanel><input name="power_in" ispower="true"/>
      <output name="power_out_0" ispower="true"/><output name="power_out_1" ispower="true"/></ConnectionPanel></Item>
</Items>"#;

const WALLS: &str = r#"<prefabs><wall identifier="wall" body="true" width="64" height="32" resizehorizontal="true"><Sprite texture="w.png" sourcerect="0,0,64,32"/></wall></prefabs>"#;

fn parse(xml: &str) -> &'static Document {
    Box::leak(Box::new(Document::parse(xml).expect("fixture")))
}

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let file = |xml, kind| PrefabFile {
        root: &parse(xml).root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    MapPrefabs::build(&[
        file(ITEMS, PrefabKind::Item),
        file(WALLS, PrefabKind::Structure),
    ])
}

fn sub(prefabs: &MapPrefabs, inside: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-400,200,800,400"/>{inside}</Submarine>"#
    );
    let mut world = World::new();
    world
        .load_submarine(&parse(&xml).root, prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn seconds(sim: &mut Simulation, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        sim.tick();
    }
}

fn contents(sim: &Simulation, id: EntityId, container: usize) -> Vec<String> {
    let store = sim.inventories().expect("inventories");
    let inv = store.get(store.owned_by(id)[container]).expect("container");
    let items = sim.item_saves();
    inv.all_items()
        .into_iter()
        .filter_map(|i| items.iter().find(|s| s.id == i))
        .map(|s| s.identifier.clone())
        .collect()
}

fn attr(sim: &Simulation, id: EntityId, component: &str, name: &str) -> String {
    let all = sim.live_components(id);
    let c = all.iter().find(|c| c.name.eq_ignore_ascii_case(component));
    let attributes = &c.expect("component").attributes;
    let a = attributes
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(name));
    a.expect("attribute").value.clone()
}

#[test]
fn marks_of_the_crew_come_back() {
    let prefabs = prefabs();
    let mut sim = sub(
        &prefabs,
        r#"<Item ID="2" name="" identifier="ore" rect="0,0,8,8" OrderedToBeIgnored="True"/>
           <Item ID="3" name="" identifier="ore" rect="20,0,8,8" markedfordeconstruction="true"/>
           <Structure ID="4" name="" identifier="wall" rect="-400,-200,800,32">
             <section i="2" damage="0" OrderedToBeIgnored="true"/></Structure>"#,
    );
    assert_eq!(sim.item_marks(EntityId(2)), (true, false));
    assert_eq!(sim.item_marks(EntityId(3)), (false, true));
    assert_eq!(sim.live_wall(EntityId(4)), Some(vec![(2, 0.0, true)]));
    // They can be taken back once the orders are known.
    assert!(sim.active_orders().is_empty());
    let mut orders = OrderPrefabs::default();
    orders.add_file(
        &parse(r#"<Orders><Order identifier="ignorethis" targetallcharacters="true"/></Orders>"#)
            .root,
    );
    sim.set_order_prefabs(Arc::new(orders));
    let targets: Vec<OrderTarget> = sim
        .active_orders()
        .into_iter()
        .map(|a| a.order.target)
        .collect();
    let section = OrderTarget::WallSection {
        wall: EntityId(4),
        section: 2,
    };
    assert_eq!(targets, [OrderTarget::Entity(EntityId(2)), section]);
}

#[test]
fn an_item_out_of_a_pocket_keeps_its_state() {
    let prefabs = prefabs();
    let mut sim = sub(&prefabs, "");
    let mut take = |xml: &str| {
        let el: &Element = &parse(xml).root;
        sim.spawn_saved_item(&prefabs, el, [1, 15, 40, 0], [0.0; 2], Some(0))
            .expect("known")
    };
    let radio = take(
        r#"<Item name="" identifier="radio" tags="mine" conditionpercentage="40">
          <WifiComponent channel="7" channelmemory="1,2,3,4,5,6,7,8,9,10"/></Item>"#,
    );
    let blade = take(
        r#"<Item name="" identifier="blade" conditionpercentage="50"><Quality QualityLevel="2"/></Item>"#,
    );
    let memory = take(
        r#"<Item name="" identifier="memory" OrderedToBeIgnored="true"><MemoryComponent Value="hello"/></Item>"#,
    );
    assert_eq!(attr(&sim, radio, "WifiComponent", "Channel"), "7");
    assert!(attr(&sim, radio, "WifiComponent", "channelmemory").starts_with("1,2,3"));
    assert_eq!(attr(&sim, memory, "MemoryComponent", "Value"), "hello");
    assert_eq!(sim.item_marks(memory), (true, false));
    assert_eq!(attr(&sim, blade, "Quality", "QualityLevel"), "2");
    let saves = sim.item_saves();
    let of = |id| saves.iter().find(|s| s.id == id).expect("item");
    assert_eq!(of(radio).tags, ["mine"]);
    assert!((of(radio).condition.0 - 40.0).abs() < 1e-3);
    // Two levels of 10 % more: half of 120.
    let (value, max) = of(blade).condition;
    assert!(
        (max - 120.0).abs() < 1e-3 && (value - 60.0).abs() < 1e-3,
        "{value} {max}"
    );
    // An unknown item is nothing.
    let none = parse(r#"<Item name="" identifier="gone"/>"#);
    let made = sim.spawn_saved_item(&prefabs, &none.root, [1, 15, 40, 0], [0.0; 2], None);
    assert_eq!(made, None);
}

/// The same quality on an item of a loaded submarine.
#[test]
fn quality_is_read_with_a_submarine() {
    let prefabs = prefabs();
    let sim = sub(
        &prefabs,
        r#"<Item ID="2" name="" identifier="blade" rect="0,0,8,8" conditionpercentage="50"><Quality QualityLevel="3"/></Item>"#,
    );
    assert_eq!(attr(&sim, EntityId(2), "Quality", "QualityLevel"), "3");
    let (value, max) = sim.item_saves()[0].condition;
    assert!((max - 130.0).abs() < 1e-3 && (value - 65.0).abs() < 1e-3);
}

#[test]
fn power_groups_are_written_as_they_are() {
    let prefabs = prefabs();
    let groups = |sim: &Simulation, id: u16| {
        let all = sim.live_components(EntityId(id));
        let c = all.into_iter().find(|c| c.name == "PowerDistributor");
        let children = c.and_then(|c| c.children).expect("groups");
        assert_eq!(children.replaces, ["powergroup"]);
        let read = |e: &Element| {
            let of = |n: &str| e.attr(n).map(str::to_owned);
            (of("name"), of("ratio"))
        };
        children.elements.iter().map(read).collect::<Vec<_>>()
    };
    let sim = sub(
        &prefabs,
        r#"<Item ID="2" name="" identifier="splitter" rect="0,0,8,8"><PowerDistributor>
             <PowerGroup name="Guns" ratio="0.25"/><PowerGroup name="Lights" ratio="1"/></PowerDistributor></Item>
           <Item ID="3" name="" identifier="splitter" rect="50,0,8,8"/>"#,
    );
    let text = |t: &str| Some(t.to_owned());
    assert_eq!(
        groups(&sim, 2),
        [(text("Guns"), text("0.25")), (text("Lights"), text("1"))]
    );
    assert!(groups(&sim, 3).is_empty(), "nothing to say");
}

#[test]
fn a_fabricator_finishes_what_it_was_making() {
    let prefabs = prefabs();
    let machine = |inside: &str| {
        format!(
            r#"<Item ID="2" name="" identifier="fab" rect="0,0,8,8">
              <Fabricator fabricateditemidentifier="ingot" savedtimeuntilready="1.5" savedrequiredtime="20"/>
              <ItemContainer contained="{inside}"/><ItemContainer contained=""/></Item>
            <Item ID="3" name="" identifier="ore" rect="0,0,8,8"/>"#
        )
    };
    let mut sim = sub(&prefabs, &machine("3"));
    let id = EntityId(2);
    let view = sim.fabricator_view(id).expect("fabricator");
    assert_eq!(view.state, FabState::Active);
    assert_eq!(view.remaining, 1.5);
    // Saved again before a tick: the same.
    assert_eq!(attr(&sim, id, "Fabricator", "savedtimeuntilready"), "1.5");
    assert_eq!(attr(&sim, id, "Fabricator", "savedrequiredtime"), "20");
    seconds(&mut sim, 1.0);
    assert!(contents(&sim, id, 1).is_empty(), "not yet");
    seconds(&mut sim, 1.0);
    assert_eq!(contents(&sim, id, 1), ["ingot"]);
    assert!(contents(&sim, id, 0).is_empty(), "the ore is used up");
    // Without the ingredient it gives up.
    let mut sim = sub(&prefabs, &machine(""));
    seconds(&mut sim, 3.0);
    let view = sim.fabricator_view(id).expect("fabricator");
    assert_eq!(view.state, FabState::Stopped);
    assert!(contents(&sim, id, 1).is_empty());
}

#[test]
fn a_running_deconstructor_starts_over() {
    let prefabs = prefabs();
    let mut sim = sub(
        &prefabs,
        r#"<Item ID="2" name="" identifier="decon" rect="0,0,8,8">
             <Deconstructor IsActive="True"/><ItemContainer contained="3"/><ItemContainer contained=""/></Item>
           <Item ID="3" name="" identifier="ore" rect="0,0,8,8"/>"#,
    );
    let id = EntityId(2);
    assert_eq!(attr(&sim, id, "Deconstructor", "IsActive"), "True");
    seconds(&mut sim, 1.0);
    assert_eq!(contents(&sim, id, 0), ["ore"]);
    seconds(&mut sim, 1.5);
    assert_eq!(contents(&sim, id, 1), ["dust"]);
    seconds(&mut sim, 0.1);
    assert_eq!(attr(&sim, id, "Deconstructor", "IsActive"), "False");
}
