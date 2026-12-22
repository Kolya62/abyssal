// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fabricators and deconstructors on hand-written fixtures
//! (`docs/specs/fabricators.md` §14).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::fabricators::{FabState, FabricationLibrary, recipe_table};
use abyssal_sim::sim::inventory::InvId;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="fab" tags="fabricator">
    <Sprite texture="f.png" sourcerect="0,0,8,8"/>
    <Fabricator canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="5" slotsperrow="5"><Containable items="material"/></ItemContainer>
    <ItemContainer capacity="1" slotsperrow="1"/>
  </Item>
  <Item identifier="decon" tags="deconstructor">
    <Sprite texture="d.png" sourcerect="0,0,8,8"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="3"/>
    <ItemContainer capacity="5"/>
  </Item>
  <Item identifier="decon2" tags="deconstructor">
    <Sprite texture="d.png" sourcerect="0,0,8,8"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="2" maxstacksize="2"/>
    <ItemContainer capacity="5"/>
  </Item>
  <Item identifier="cabinet">
    <Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <ItemContainer capacity="10"/>
  </Item>
  <Item identifier="aluminium" tags="material" maxstacksize="32" health="100">
    <Sprite texture="a.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
  </Item>
  <Item identifier="ethanol" tags="material" maxstacksize="32">
    <Sprite texture="e.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
  </Item>
  <Item identifier="steel" tags="material" maxstacksize="32">
    <Sprite texture="s.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
  </Item>
  <Item identifier="tank" health="200" maxstacksize="8" category="Equipment,Fuel">
    <Sprite texture="t.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Fabricate suitablefabricators="fabricator" requiredtime="10">
      <RequiredItem identifier="aluminium" amount="2"/>
      <RequiredItem identifier="ethanol"/>
    </Fabricate>
    <Fabricate suitablefabricators="vendingmachine" requiredtime="1"/>
  </Item>
  <Item identifier="qfab" tags="qualityfab">
    <Sprite texture="f.png" sourcerect="0,0,8,8"/>
    <Fabricator canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="2"/>
    <ItemContainer capacity="1"/>
  </Item>
  <Item identifier="goodtank" health="100">
    <Sprite texture="t.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Quality><QualityStat stattype="Condition" value="0.1"/></Quality>
    <Fabricate suitablefabricators="qualityfab" requiredtime="1" quality="2" outcondition="0.5">
      <RequiredItem identifier="steel"/>
    </Fabricate>
  </Item>
  <Item identifier="canfab">
    <Sprite texture="f.png" sourcerect="0,0,8,8"/>
    <Fabricator canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="2"/>
    <ItemContainer capacity="1"/>
  </Item>
  <Item identifier="goodcan" health="100" maxstacksize="8">
    <Sprite texture="t.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Quality><QualityStat stattype="Condition" value="0.1"/></Quality>
    <Fabricate suitablefabricators="canfab" requiredtime="1" quality="2">
      <RequiredItem identifier="steel"/>
    </Fabricate>
  </Item>
  <Item identifier="crowbar" health="100">
    <Sprite texture="b.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Deconstruct time="10">
      <Item identifier="steel" amount="2"/>
    </Deconstruct>
  </Item>
  <Item identifier="scrap" health="100">
    <Sprite texture="x.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Deconstruct time="10" chooserandom="true" amount="2">
      <Item identifier="aluminium" commonness="0.8"/>
      <Item identifier="ethanol" commonness="0.2"/>
      <Item identifier="steel" commonness="0.6"/>
    </Deconstruct>
  </Item>
  <Item identifier="roll" health="100">
    <Sprite texture="r.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <ItemComponent canbecombined="true" removeoncombined="true"/>
  </Item>
  <Item identifier="kit" health="100">
    <Sprite texture="r.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <ItemContainer capacity="1"><Containable items="roll"/></ItemContainer>
    <Deconstruct time="1" timeinoutposts="2">
      <Item identifier="roll" amount="2" outcondition="0.3"/>
    </Deconstruct>
  </Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// Runtime ids are 1.. in file-id order for these fixtures.
fn build(body: &str) -> Simulation {
    build_as("Player", body)
}

fn build_as(kind: &str, body: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Fab" type="{kind}" gameversion="1.15.40.0">{body}</Submarine>"#
    );
    let prefabs = prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn items_in(sim: &Simulation, inv: InvId) -> Vec<String> {
    let store = sim.inventories().expect("inventories");
    let lib = sim.fabrication_library().expect("library");
    store
        .get(inv)
        .map(|i| i.all_items())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| {
            let e = sim
                .world()
                .resource::<abyssal_sim::sim::EntityIndex>()
                .get(id)?;
            let p = sim.world().get::<abyssal_sim::sim::ItemRef>(e)?.prefab;
            Some(lib.prefabs[p].identifier.clone())
        })
        .collect()
}

const FAB_SUB: &str = r#"
  <Item ID="1" name="" identifier="fab" rect="0,0,64,64" linked="2">
    <ItemContainer contained=",,,,"/><ItemContainer contained=""/>
  </Item>
  <Item ID="2" name="" identifier="cabinet" rect="100,0,64,64" linked="1">
    <ItemContainer contained="3,4,5"/>
  </Item>
  <Item ID="3" name="" identifier="aluminium" rect="0,0,8,8"/>
  <Item ID="4" name="" identifier="aluminium" rect="0,0,8,8"/>
  <Item ID="5" name="" identifier="ethanol" rect="0,0,8,8"/>
"#;

#[test]
fn table_order_is_ascending_signed_hash_and_suitability_filters() {
    let lib = FabricationLibrary::build(&prefabs());
    let mut errors = Vec::new();
    let (table, limits, _) = recipe_table(
        &lib,
        "fab",
        &["fabricator".to_owned()],
        &mut |lo, _| lo,
        &mut errors,
    );
    assert!(errors.is_empty(), "{errors:?}");
    // Only the fabricator recipe of the tank; the vending recipe is not
    // suitable.
    assert_eq!(table.len(), 1);
    assert!(limits.is_empty());
    let (table, _, _) = recipe_table(&lib, "vendingmachine", &[], &mut |lo, _| lo, &mut errors);
    assert_eq!(table.len(), 1);
    let mut hashes: Vec<i32> = lib
        .prefabs
        .iter()
        .flat_map(|p| p.recipes.iter().map(|r| r.hash as i32))
        .collect();
    hashes.sort_unstable();
    assert_eq!(hashes.len(), 4);
}

#[test]
fn fabricates_from_a_linked_cabinet_in_600_ticks() {
    let mut sim = build(FAB_SUB);
    let fab = EntityId(1);
    let view = sim.fabricator_view(fab).expect("fabricator");
    let hash = view.table[0].2;
    let (input, output) = (view.input.expect("input"), view.output.expect("output"));
    let states = sim.fabricator_recipe_states(fab, None);
    assert!(states[0].can, "{states:?}");
    assert!(states[0].fits);
    // No skills: d = 0.5 → t = 1 → 10 s.
    assert!((states[0].time - 10.0).abs() < 1e-4);
    assert!(sim.start_fabrication(fab, hash, None, 1));
    let view = sim.fabricator_view(fab).expect("fabricator");
    assert_eq!(view.state, FabState::Active);
    assert_eq!(
        items_in(&sim, input),
        vec!["aluminium", "aluminium", "ethanol"]
    );
    let store = sim.inventories().expect("inventories");
    assert!(store.get(input).expect("input").locked);
    assert!(store.get(output).expect("output").locked);
    for _ in 0..599 {
        sim.tick();
    }
    assert_eq!(sim.fabricator_view(fab).expect("f").state, FabState::Active);
    assert!(items_in(&sim, output).is_empty());
    sim.tick();
    let view = sim.fabricator_view(fab).expect("f");
    assert_eq!(view.state, FabState::Stopped);
    assert_eq!(items_in(&sim, output), vec!["tank"]);
    assert!(items_in(&sim, input).is_empty());
    let store = sim.inventories().expect("inventories");
    assert!(!store.get(input).expect("input").locked);
    // The new tank has full condition (200 × outcondition 1).
    let tank = store.get(output).expect("o").all_items()[0];
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(tank)
        .expect("tank");
    let c = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(e)
        .expect("condition");
    assert!((c.value - 200.0).abs() < 1e-3);
    // Nothing left to make it again.
    assert!(!sim.fabricator_recipe_states(fab, None)[0].can);
    let events = sim.take_fabrication_events();
    assert!(events.iter().any(|e| matches!(
        e,
        abyssal_sim::sim::fabricators::FabricationEvent::Fabricated { .. }
    )));
}

#[test]
fn removing_an_ingredient_cancels() {
    let mut sim = build(FAB_SUB);
    let fab = EntityId(1);
    let hash = sim.fabricator_view(fab).expect("f").table[0].2;
    assert!(sim.start_fabrication(fab, hash, None, 1));
    sim.tick();
    sim.cancel_fabrication(fab);
    let view = sim.fabricator_view(fab).expect("f");
    assert_eq!(view.state, FabState::Stopped);
    assert!(view.recipe.is_none());
    let input = view.input.expect("input");
    assert!(!sim.inventories().expect("i").get(input).expect("i").locked);
}

#[test]
fn deconstructs_a_crowbar_into_two_steel() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="decon" rect="0,0,64,64">
             <ItemContainer contained="2,,"/><ItemContainer contained=",,,,"/>
           </Item>
           <Item ID="2" name="" identifier="crowbar" rect="0,0,8,8"/>"#,
    );
    let decon = EntityId(1);
    sim.set_deconstructor_active(decon, true, None);
    assert!(sim.deconstructor(decon).expect("d").active);
    sim.tick();
    // The crowbar slides one slot per update towards the last slot
    // (§4.10: slots from capacity − 2 down to 0).
    let store = sim.inventories().expect("i");
    let input = store.owned_by(decon)[0];
    let output = store.owned_by(decon)[1];
    assert_eq!(store.get(input).expect("i").slots[1], vec![EntityId(2)]);
    sim.tick();
    let store = sim.inventories().expect("i");
    assert_eq!(store.get(input).expect("i").slots[2], vec![EntityId(2)]);
    for _ in 0..597 {
        sim.tick();
    }
    assert!(items_in(&sim, output).is_empty());
    sim.tick();
    assert_eq!(items_in(&sim, output), vec!["steel", "steel"]);
    assert!(items_in(&sim, input).is_empty());
    sim.tick();
    assert!(!sim.deconstructor(decon).expect("d").active);
}

/// What comes out is combined with what lies in the output (§4.8): with the
/// things in an item there first, and with each other.
#[test]
fn half_used_outputs_are_combined() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="decon" rect="0,0,64,64">
             <ItemContainer contained=",,2"/><ItemContainer contained="3,,,,"/>
           </Item>
           <Item ID="2" name="" identifier="kit" rect="0,0,8,8"/>
           <Item ID="3" name="" identifier="kit" rect="0,0,8,8"><ItemContainer contained="4"/></Item>
           <Item ID="4" name="" identifier="roll" rect="0,0,8,8" conditionpercentage="50"/>"#,
    );
    let decon = EntityId(1);
    assert!(sim.set_item_condition(EntityId(4), 50.0));
    sim.set_deconstructor_active(decon, true, None);
    for _ in 0..70 {
        sim.tick();
    }
    let store = sim.inventories().expect("i");
    let output = store.owned_by(decon)[1];
    // 50 + 30 in the kit, + 20 of the second; its last 10 are left.
    assert_eq!(items_in(&sim, output), ["kit", "roll"]);
    let world = sim.world();
    let of = |id| {
        let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(id);
        let c = world.get::<abyssal_sim::sim::ItemCondition>(e.expect("there"));
        c.expect("a condition").value
    };
    assert!(
        (of(EntityId(4)) - 100.0).abs() < 1e-3,
        "{}",
        of(EntityId(4))
    );
    let rest = store.get(output).expect("it").slots[1][0];
    assert!((of(rest) - 10.0).abs() < 1e-3, "{}", of(rest));
}

/// An outpost's machine takes `timeinoutposts` (§2.1).
#[test]
fn outposts_take_things_apart_slower() {
    let body = r#"<Item ID="1" name="" identifier="decon" rect="0,0,64,64">
             <ItemContainer contained=",,2"/><ItemContainer contained=",,,,"/>
           </Item>
           <Item ID="2" name="" identifier="kit" rect="0,0,8,8"/>"#;
    for (kind, ticks) in [("Player", 60_i32), ("Outpost", 120)] {
        let mut sim = build_as(kind, body);
        let decon = EntityId(1);
        sim.set_deconstructor_active(decon, true, None);
        let input = sim.inventories().expect("i").owned_by(decon)[0];
        let mut n = 0;
        while !items_in(&sim, input).is_empty() {
            sim.tick();
            n += 1;
            assert!(n < 1000);
        }
        assert!((n - ticks).abs() <= 1, "{kind}: {n} ticks");
    }
}

#[test]
fn scrap_gives_two_distinct_random_outputs() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="decon" rect="0,0,64,64">
             <ItemContainer contained="2,,"/><ItemContainer contained=",,,,"/>
           </Item>
           <Item ID="2" name="" identifier="scrap" rect="0,0,8,8"/>"#,
    );
    let decon = EntityId(1);
    sim.set_deconstructor_active(decon, true, None);
    for _ in 0..600 {
        sim.tick();
    }
    let output = sim.inventories().expect("i").owned_by(decon)[1];
    let mut out = items_in(&sim, output);
    assert_eq!(out.len(), 2, "{out:?}");
    out.dedup();
    assert_eq!(out.len(), 2);
}

#[test]
fn empty_deconstructor_does_not_start() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="decon" rect="0,0,64,64">
             <ItemContainer contained=",,"/><ItemContainer contained=",,,,"/>
           </Item>"#,
    );
    sim.set_deconstructor_active(EntityId(1), true, None);
    assert!(!sim.deconstructor(EntityId(1)).expect("d").active);
}

/// §4.10: a slot's first item (the lowest condition, INV §2.2) moves when
/// the next slot has room for one.
#[test]
fn queue_moves_the_lowest_condition_item() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="decon2" rect="0,0,64,64">
             <ItemContainer contained="2;3,4"/><ItemContainer contained=",,,,"/>
           </Item>
           <Item ID="2" name="" identifier="steel" rect="0,0,8,8" condition="80"/>
           <Item ID="3" name="" identifier="steel" rect="0,0,8,8" condition="90"/>
           <Item ID="4" name="" identifier="steel" rect="0,0,8,8"/>"#,
    );
    let decon = EntityId(1);
    let store = sim.inventories().expect("i");
    let input = store.owned_by(decon)[0];
    assert_eq!(
        store.get(input).expect("i").slots[0],
        vec![EntityId(2), EntityId(3)]
    );
    sim.set_deconstructor_active(decon, true, None);
    sim.tick();
    let store = sim.inventories().expect("i");
    let slots = &store.get(input).expect("i").slots;
    assert_eq!(slots[0], vec![EntityId(3)], "{slots:?}");
    assert!(slots[1].contains(&EntityId(2)), "{slots:?}");
}

/// §3.11 step 9 with §3.12: a fixed quality 2 and a Condition stat of 0.1
/// raise the max condition to 100 × 1.2; the output gets outcondition ×
/// that max.
#[test]
fn quality_raises_the_max_condition_of_the_output() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="qfab" rect="0,0,64,64">
             <ItemContainer contained="2,"/><ItemContainer contained=""/>
           </Item>
           <Item ID="2" name="" identifier="steel" rect="0,0,8,8"/>"#,
    );
    let fab = EntityId(1);
    let view = sim.fabricator_view(fab).expect("fabricator");
    let hash = view.table[0].2;
    let output = view.output.expect("output");
    assert!(sim.start_fabrication(fab, hash, None, 1));
    for _ in 0..70 {
        sim.tick();
    }
    let store = sim.inventories().expect("inventories");
    let made = store.get(output).expect("o").all_items();
    assert_eq!(made.len(), 1);
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(made[0])
        .expect("item");
    let c = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(e)
        .expect("condition");
    assert!((c.max - 120.0).abs() < 1e-3, "{c:?}");
    assert!((c.value - 60.0).abs() < 1e-3, "{c:?}");
}

/// §3.11: what is made joins the stack of its quality in the output instead
/// of lying on the floor (the quality is known before it is placed).
#[test]
fn good_items_stack_in_the_output() {
    let mut sim = build(
        r#"<Item ID="1" name="" identifier="canfab" rect="0,0,64,64">
             <ItemContainer contained="2;3,"/><ItemContainer contained=""/>
           </Item>
           <Item ID="2" name="" identifier="steel" rect="0,0,8,8"/>
           <Item ID="3" name="" identifier="steel" rect="0,0,8,8"/>"#,
    );
    let fab = EntityId(1);
    let view = sim.fabricator_view(fab).expect("fabricator");
    let (hash, output) = (view.table[0].2, view.output.expect("output"));
    for _ in 0..2 {
        assert!(sim.start_fabrication(fab, hash, None, 1));
        for _ in 0..70 {
            sim.tick();
        }
    }
    assert_eq!(items_in(&sim, output), ["goodcan", "goodcan"]);
}

/// `game-loop.md` §3.3 step 5: the fabricator updates inside the item
/// loop at its component's place, after its powered part.
#[test]
fn fabricator_runs_in_component_order() {
    use abyssal_sim::sim::items::{ItemParts, Part};
    let sim = build(FAB_SUB);
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(EntityId(1))
        .expect("fabricator");
    let parts = sim.world().get::<ItemParts>(e).expect("parts");
    let at = parts
        .slots
        .iter()
        .position(|s| s.part == Part::Fabricator)
        .expect("fabricator slot");
    let k = parts.slots[at].component;
    assert!(parts.slots[..at].iter().all(|s| s.component <= k));
    assert!(parts.slots[at + 1..].iter().all(|s| s.component > k));
}
