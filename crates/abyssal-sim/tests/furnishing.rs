// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Catalogs and blueprints on hand-written fixtures
//! (`docs/specs/home-harbor/11-catalogs.md`).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="book" tags="paper"><Sprite texture="b.png" sourcerect="0,0,20,20"/><Body width="20" height="20"/>
    <Holdable slots="Any,RightHand+LeftHand"/>
    <ItemCatalog blueprintitem="plan" disallowattachingovertags="solid" disallowplacingoveranycatalogitembydefault="true">
      <Category identifier="light">
        <CatalogItem identifier="lamp" cost="100" maxperhull="2" defaultspritedepth="0.8">
          <ResourceCost item="iron" amount="2"/><RequiredResearch identifier="power"/></CatalogItem>
        <CatalogItem identifier="nothing" cost="1"/></Category>
      <Category identifier="work"><CatalogItem identifier="desk" attachestofloor="true" maxperoutpost="1"/></Category>
    </ItemCatalog></Item>
  <Item identifier="plan"><Sprite texture="p.png" sourcerect="0,0,10,10"/><Body width="10" height="10"/>
    <Holdable slots="Any,RightHand+LeftHand" aimable="true" attachable="true" attachedbydefault="false"/>
    <ItemCatalogBlueprint/></Item>
  <Item identifier="plan_lamp" variantof="plan">
    <ItemCatalogBlueprint itemtoplaceidentifier="lamp" inheritcatalogpropertiesfrom="book"/></Item>
  <Item identifier="lamp" scale="0.5"><Sprite texture="l.png" sourcerect="0,0,64,32" depth="0.7"/>
    <LightComponent range="100"/></Item>
  <Item identifier="desk"><Sprite texture="d.png" sourcerect="0,0,96,64"/><Controller/></Item>
  <Item identifier="vase"><Sprite texture="v.png" sourcerect="0,0,16,16"/><Body width="16" height="16"/>
    <Holdable slots="Any" attachable="true"/>
    <CatalogItem catalog="paper" category="extras" cost="7" maxpermodule="3"/></Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items = Document::parse(ITEMS).expect("items");
    MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }])
}

fn build(body: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Test" gameversion="1.15.40.0">
          <Hull ID="1" rect="-500,200,1000,400"/>
          <Item ID="2" name="" identifier="book" rect="0,0,20,20"/>{body}</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let prefabs = prefabs();
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

#[test]
fn a_catalog_offers_its_things_and_what_items_bring() {
    let sim = build("");
    let c = sim.catalog(abyssal_sim::EntityId(2)).expect("a catalog");
    assert_eq!(c.categories, ["light", "work", "extras"]);
    let names: Vec<&str> = c.offers.iter().map(|o| o.item.as_str()).collect();
    assert_eq!(
        names,
        ["lamp", "desk", "vase"],
        "what does not exist is left out"
    );
    let lamp = c.offer("Lamp").expect("a lamp");
    assert_eq!((lamp.price, lamp.technology.as_str()), (100, "power"));
    assert_eq!((lamp.costs.len(), lamp.costs[0].amount), (1, 2));
    assert_eq!((lamp.rules.most.hull, lamp.rules.most.outpost), (2, -1));
    assert_eq!(lamp.rules.depth, Some(0.8));
    // Nothing hangs over anything else of the catalog, nor over its tags.
    assert_eq!(lamp.rules.not_over, ["lamp", "desk", "vase", "solid"]);
    let desk = c.offer("desk").expect("a desk");
    assert!(desk.rules.on_floor && desk.rules.most.outpost == 1);
    assert_eq!(desk.rules.most.module, 1, "as many as in the outpost");
    let vase = c.offer("vase").expect("a vase");
    assert_eq!(
        (vase.price, vase.rules.most.module, vase.category),
        (7, 3, 2)
    );
}

#[test]
fn a_blueprint_knows_its_thing_and_saves_it() {
    let sim = build(
        r#"<Item ID="3" name="" identifier="plan_lamp" rect="0,0,10,10"/>
           <Item ID="4" name="" identifier="plan" rect="0,0,10,10">
             <ItemCatalogBlueprint ItemToPlaceIdentifier="desk" MaxPerHull="4" AttachesToFloor="True" WasAttachedBefore="True"
               DisallowAttachingOverTags="a,b"/></Item>"#,
    );
    let id = abyssal_sim::EntityId;
    assert_eq!(sim.blueprint_of(id(3)), Some("lamp"));
    assert_eq!(sim.blueprint_of(id(4)), Some("desk"));
    assert_eq!(sim.blueprint_of(id(2)), None);
    let saved = |item: u16| {
        let all = sim.live_components(id(item));
        let part = all
            .into_iter()
            .find(|c| c.name.eq_ignore_ascii_case("itemcatalogblueprint"));
        part.expect("the component").attributes
    };
    let has = |item, name: &str, value: &str| {
        let all = saved(item);
        let found = all.iter().find(|a| a.name == name).expect(name);
        assert_eq!(found.value, value, "{name}");
    };
    // From the catalog it names, and from its own attributes.
    has(3, "ItemToPlaceIdentifier", "lamp");
    has(3, "MaxPerHull", "2");
    has(3, "WasAttachedBefore", "False");
    has(4, "MaxPerHull", "4");
    has(4, "AttachesToFloor", "True");
    has(4, "WasAttachedBefore", "True");
    has(4, "DisallowAttachingOverTags", "a,b");
}
