// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What an item that has just appeared says of itself, and catalogs with their blueprints, between
//! a server's and a client's simulation (`docs/specs/net-client-simulation.md`, "Item components").

mod stage;
mod walker;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use stage::Stage;

const ITEMS: &str = r#"<Items>
  <Item identifier="logbook"><Sprite texture="b.png" sourcerect="0,0,20,20"/><Body width="20" height="20"/>
    <Holdable slots="Any,RightHand+LeftHand"/><Terminal welcomemessage="hello"/></Item>
  <Item identifier="book"><Sprite texture="b.png" sourcerect="0,0,20,20"/><Body width="20" height="20"/>
    <Holdable slots="Any,RightHand+LeftHand"/>
    <ItemCatalog blueprintitem="plan"><Category identifier="work">
      <CatalogItem identifier="desk" attachestofloor="true" maxperoutpost="1"/></Category></ItemCatalog></Item>
  <Item identifier="plan"><Sprite texture="p.png" sourcerect="0,0,10,10"/><Body width="10" height="10"/>
    <Holdable slots="Any,RightHand+LeftHand" aimable="true" attachable="true" attachedbydefault="false"/>
    <ItemCatalogBlueprint inheritcatalogpropertiesfrom="book"/></Item>
  <Item identifier="desk"><Sprite texture="d.png" sourcerect="0,0,96,64"/><Controller/></Item>
</Items>"#;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-800,200,1600,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-816,-200,1632,32"/>
  <Item ID="3" name="" identifier="desk" rect="60,-136,96,64"/>
</Submarine>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const DESK: EntityId = EntityId(3);

/// The room, and somebody in it.
fn stage() -> (Stage, EntityId) {
    let none = |_: &str| -> Option<PathBuf> { None };
    let docs = [
        (ITEMS, PrefabKind::Item),
        (STRUCTURES, PrefabKind::Structure),
    ];
    let files = docs.map(|(xml, kind)| {
        let doc: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("xml")));
        PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind,
        }
    });
    let prefabs = Arc::new(MapPrefabs::build(&files));
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    let doc = Document::parse(SUB).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let content = stage::content(&prefabs, walker::characters());
    let make = || Simulation::new(&world, &prefabs, SimOptions::default());
    let mut stage = Stage::new(content, &world, &make, &|_| {});
    let chars = walker::characters();
    let made = stage
        .server
        .spawn_character(&chars, "Walker", [16.0, -85.0]);
    let who = made.expect("spawn");
    assert!(stage.server.create_character_inventory(&chars, who, ""));
    let still = Some(MovementInput::default());
    assert!(stage.server.set_character_input(who, still));
    stage.play(0.5);
    (stage, who)
}

/// Where a kind of component is in an item.
fn component(sim: &Simulation, item: EntityId, is: impl Fn(&Simulation, usize) -> bool) -> usize {
    (0..8)
        .find(|&k| is(sim, k))
        .unwrap_or_else(|| panic!("item {} has none", item.0))
}

#[test]
fn a_terminal_that_appears_says_what_is_on_it() {
    let (mut stage, who) = stage();
    let item = stage.server.spawn_item_in_inventory(who, "logbook");
    let item = item.expect("a logbook");
    let long = "word ".repeat(50);
    for line in ["one", "two"] {
        assert!(stage.server.enter_terminal_text(item, line));
    }
    let at = component(&stage.server, item, |sim, k| {
        let e = sim.net_entity(item);
        e.is_some_and(|e| matches!(sim.net_logic(e, k), Some(Logic::Terminal(_))))
    });
    stage.server.net_change_logic(item, at, |logic| {
        if let Logic::Terminal(t) = logic {
            t.history[2].text.clone_from(&long);
        }
    });
    // As if it had been written long ago: a line that is typed now is told by itself.
    drop(stage.server.take_net_actions());
    stage.pass();
    let lines = |sim: &Simulation| -> Vec<(String, bool)> {
        let e = sim.net_entity(item).expect("the item");
        let Some(Logic::Terminal(t)) = sim.net_logic(e, at) else {
            panic!("a terminal");
        };
        t.history
            .iter()
            .map(|l| (l.text.clone(), l.welcome))
            .collect()
    };
    let here = lines(&stage.client.sim);
    assert_eq!(here[0], ("hello".to_owned(), true), "its own welcome");
    assert_eq!(here[1], ("one".to_owned(), false));
    let rest: String = here[2..].iter().map(|l| l.0.as_str()).collect();
    assert_eq!((here.len(), rest), (4, long), "cut in two");
    // Once is enough.
    stage.play(1.0);
    assert_eq!(lines(&stage.client.sim), here);
}

/// The id of an item that is used up goes to the next new one at once.
#[test]
fn an_item_in_the_place_of_another_is_told() {
    let (mut stage, who) = stage();
    let old = stage.server.spawn_item_in_inventory(who, "logbook");
    let old = old.expect("a logbook");
    stage.pass();
    let kind = |sim: &Simulation, id: EntityId| {
        let item = sim.net_items().find(|i| i.id == id);
        item.map(|i| i.prefab)
    };
    let before = kind(&stage.client.sim, old);
    assert!(before.is_some());
    assert!(stage.server.remove_item(old));
    let new = stage.server.spawn_item_in_inventory(who, "plan");
    assert_eq!(new, Some(old), "the same id");
    stage.pass();
    let there = kind(&stage.server, old);
    assert_ne!(there, before);
    assert_eq!(kind(&stage.client.sim, old), there);
    let held = |sim: &Simulation| sim.net_slots(sim.net_inventory(who, 0).expect("one"));
    assert_eq!(held(&stage.server), held(&stage.client.sim));
}

#[test]
fn a_blueprint_says_what_it_is_for() {
    let (mut stage, who) = stage();
    let book = stage.server.spawn_item_in_inventory(who, "book");
    let book = book.expect("a catalog");
    let plan = stage.server.give_blueprint(who, book, 0);
    let plan = plan.expect("a blueprint");
    // First that it is there, then what it is for.
    stage.pass();
    stage.pass();
    assert_eq!(stage.client.sim.blueprint_of(plan), Some("desk"));
    let saved = |sim: &Simulation| {
        let mut all = sim.live_components(plan).into_iter();
        let part = all.find(|c| c.name.eq_ignore_ascii_case("itemcatalogblueprint"));
        part.expect("the component").attributes
    };
    assert_eq!(saved(&stage.server), saved(&stage.client.sim));
}

#[test]
fn taking_something_back_shows_on_the_client() {
    let (mut stage, who) = stage();
    let book = stage.server.spawn_item_in_inventory(who, "book");
    let book = book.expect("a catalog");
    let at = component(&stage.server, book, |sim, k| {
        sim.net_catalog_work(book, k).is_some()
    });
    stage.pass();
    let work = |sim: &Simulation| sim.net_catalog_work(book, at).expect("a catalog");
    assert_eq!(work(&stage.client.sim), None);
    let begun = Some((DESK, who));
    stage.server.net_set_catalog_work(book, at, begun);
    assert_eq!(work(&stage.server), begun);
    stage.pass();
    assert_eq!(work(&stage.client.sim), begun);
    // The client's player is not the one who does it: it goes on until the server has more to say.
    for _ in 0..60 {
        stage.client.sim.tick();
    }
    assert_eq!(work(&stage.client.sim), begun);
    stage.server.net_set_catalog_work(book, at, None);
    stage.pass();
    assert_eq!(work(&stage.client.sim), None);
    assert!(stage.client.sim.net_entity(DESK).is_some());
}

/// How far back the player wanted it and that it is mirrored, both of a thing that is there only
/// since the plan was put up.
#[test]
fn a_plan_is_put_up_as_the_player_wanted_it() {
    let (mut stage, who) = stage();
    let book = stage.server.spawn_item_in_inventory(who, "book");
    let book = book.expect("a catalog");
    let plan = stage.server.give_blueprint(who, book, 0);
    let plan = plan.expect("a blueprint");
    stage.play(0.5);
    let [x, y] = stage.server.net_pose(who).expect("somebody").position;
    let at = [x + 0.5, y];
    assert!(stage.server.net_attach(plan, who, at, 0.75, true));
    stage.play(0.5);
    let desk = stage.server.prefab_index("desk").expect("a desk");
    let new = { stage.server.net_items() }
        .filter(|i| i.prefab == desk)
        .map(|i| i.id)
        .find(|i| *i != DESK)
        .expect("another desk");
    for sim in [&stage.server, &stage.client.sim] {
        assert!((sim.net_sprite_depth(new) - 0.75).abs() < 1e-6);
        assert_eq!(sim.net_mirrored(new), [true, false]);
    }
}
