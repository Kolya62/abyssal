// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event actions on a hand-written submarine: tags, item checks,
//! conditionals, spawning, removal, status effects, highlights and
//! triggers (`docs/specs/event-actions.md` §15 items 5, 6, 8, 9, 10).

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::events::{EventSpawnContent, EventUi, MetaValue, Target};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="button" tags="tutorialbutton"><Sprite texture="b.png" sourcerect="0,0,10,10"/></Item>
  <Item identifier="crate" tags="crate"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="4"><Containable items="smallitem"/></ItemContainer></Item>
  <Item identifier="wrench" tags="tool,smallitem"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Pickable slots="Any"/></Item>
</Items>"#;

const SUB: &str = r#"<Submarine name="Ev" gameversion="1.15.40.0">
  <Hull ID="1" rect="-500,500,1000,1000" roomname="roomname.ballast"/>
  <Item ID="2" name="" identifier="button" rect="0,0,10,10"/>
  <Item ID="3" name="" identifier="button" rect="300,0,10,10"/>
  <Item ID="4" name="" identifier="crate" rect="-200,-300,40,40"><ItemContainer contained="5,6"/></Item>
  <Item ID="5" name="" identifier="wrench" rect="-200,-300,8,8"/>
  <Item ID="6" name="" identifier="wrench" rect="-200,-300,8,8"/>
  <WayPoint ID="7" x="100" y="-400" spawn="Human" tags="spot"/>
  <WayPoint ID="8" x="-100" y="-400" spawn="Path"/>
</Submarine>"#;

fn sim(events: &str) -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc = Document::parse(ITEMS).expect("items");
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    let sub = Document::parse(SUB).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&sub.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let xml = format!("<RandomEvents><EventPrefabs>{events}</EventPrefabs></RandomEvents>");
    let ev = Document::parse(&xml).expect("events");
    let content = EventContent::build(
        &[EventSource {
            root: &ev.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    sim.set_event_content(Arc::new(content), None, EventSpawnContent::default());
    sim.set_event_campaign(true);
    sim
}

fn run(sim: &mut Simulation, ticks: usize) -> Vec<EventUi> {
    let mut ui = Vec::new();
    for _ in 0..ticks {
        sim.tick();
        ui.extend(sim.take_event_ui());
    }
    ui
}

fn flag(sim: &Simulation, key: &str) -> bool {
    sim.event_metadata(key) == Some(MetaValue::Bool(true))
}

fn item_ids(sim: &mut Simulation, event: &str, tag: &str) -> Vec<u16> {
    let targets = sim.event_targets(event, tag);
    targets
        .into_iter()
        .filter_map(|t| match t {
            Target::Item(e) => sim
                .world()
                .get::<abyssal_sim::sim::GameId>(e)
                .map(|g| g.0.0),
            _ => None,
        })
        .collect()
}

#[test]
fn tag_item_predicates_and_highlights() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemtag:tutorialbutton" tag="button"/>
        <TagAction criteria="itemidentifier:crate" tag="crate"/>
        <TagAction criteria="hullname:ballast" tag="ballast"/>
        <TutorialHighlightAction targettag="button"/>
        <CountTargetsAction targettag="button" minamount="2" maxamount="2">
          <Success><SetDataAction identifier="count" value="true"/></Success></CountTargetsAction>
        <CountTargetsAction targettag="ballast" amount="1">
          <Success><SetDataAction identifier="hull" value="true"/></Success></CountTargetsAction>
        <WaitAction time="100"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    let ui = run(&mut s, 20);
    assert_eq!(item_ids(&mut s, "e", "button"), [2, 3]);
    assert_eq!(item_ids(&mut s, "e", "crate"), [4]);
    let highlights: Vec<_> = ui
        .iter()
        .filter_map(|u| match u {
            EventUi::Highlight { entity, on } => Some((entity.0, *on)),
            _ => None,
        })
        .collect();
    assert_eq!(highlights, [(2, true), (3, true)]);
    assert!(flag(&s, "count"));
    assert!(flag(&s, "hull"));
}

#[test]
fn tag_choose_random_and_not_found_stalls() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemtag:tutorialbutton" tag="one" chooserandom="true"/>
        <SetDataAction identifier="a" value="true"/>
        <TagAction criteria="itemtag:nothing" tag="none" chooserandom="true"/>
        <SetDataAction identifier="b" value="true"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 20);
    assert_eq!(item_ids(&mut s, "e", "one").len(), 1);
    assert!(flag(&s, "a"));
    assert!(!flag(&s, "b"), "a random pick over nothing never finishes");
}

#[test]
fn check_item_inventory_phase_and_remove() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemidentifier:crate" tag="crate"/>
        <CheckItemAction targettag="crate" itemtags="tool" amount="2" applytagtoitem="tools" applytagtotarget="full">
          <Success><SetDataAction identifier="two" value="true"/></Success></CheckItemAction>
        <CheckItemAction targettag="crate" itemidentifiers="wrench" amount="3">
          <Failure><SetDataAction identifier="notthree" value="true"/></Failure></CheckItemAction>
        <RemoveItemAction targettag="crate" removecontaineditems="true" amount="1"/>
        <WaitAction time="0.1"/>
        <CheckItemAction targettag="crate" itemtags="tool" amount="2">
          <Failure><SetDataAction identifier="removed" value="true"/></Failure></CheckItemAction>
        </ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 40);
    assert!(flag(&s, "two"));
    // Wrench 5 was tagged, then removed: removed targets drop out.
    assert_eq!(item_ids(&mut s, "e", "tools"), [6]);
    assert_eq!(item_ids(&mut s, "e", "full"), [4]);
    assert!(flag(&s, "notthree"));
    assert!(flag(&s, "removed"));
}

#[test]
fn conditional_check_and_status_effect() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemidentifier:button" tag="b"/>
        <CheckConditionalAction targettag="b" ConditionPercentage="lt 50">
          <Failure><SetDataAction identifier="full" value="true"/></Failure></CheckConditionalAction>
        <StatusEffectAction targettag="b"><StatusEffect target="This" Condition="-80" setvalue="false" disabledeltatime="true"/></StatusEffectAction>
        <CheckConditionalAction targettag="b" ConditionPercentage="lt 50" applytagtohull="damagedroom">
          <Success><SetDataAction identifier="damaged" value="true"/></Success></CheckConditionalAction>
        <CheckConditionalAction targettag="missing" IsOpen="true" failiftargetnotfound="false">
          <Success><SetDataAction identifier="vacuous" value="true"/></Success></CheckConditionalAction>
        </ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 30);
    assert!(flag(&s, "full"));
    assert!(flag(&s, "damaged"), "{:?}", s.event_debug());
    assert!(flag(&s, "vacuous"));
    let hulls = s.event_targets("e", "damagedroom");
    assert_eq!(hulls.len(), 1);
}

#[test]
fn spawn_items_at_tagged_waypoint_and_into_container() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <SpawnAction itemidentifier="wrench" spawnpointtag="spot" offset="0" targettag="new" amount="2"/>
        <TagAction criteria="itemidentifier:crate" tag="crate"/>
        <SpawnAction itemidentifier="wrench" targetinventory="crate" targettag="boxed"/>
        <CheckItemAction targettag="crate" itemtags="tool" amount="3">
          <Success><SetDataAction identifier="three" value="true"/></Success></CheckItemAction>
        </ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 20);
    let new = item_ids(&mut s, "e", "new");
    assert_eq!(new.len(), 2);
    // New items take the first free ids.
    assert!(new.iter().all(|&i| i >= 9), "{new:?}");
    assert_eq!(item_ids(&mut s, "e", "boxed").len(), 1);
    assert!(flag(&s, "three"));
}

#[test]
fn trigger_by_distance() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemidentifier:button" tag="b"/>
        <TagAction criteria="itemidentifier:crate" tag="c"/>
        <TriggerAction target1tag="c" target2tag="b" radius="100" applytotarget2="near"/>
        <SetDataAction identifier="far" value="true"/>
        <TriggerAction target1tag="c" target2tag="b" radius="400" applytotarget2="near2"/>
        <SetDataAction identifier="near" value="true"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 20);
    assert!(!flag(&s, "far"), "no button within 100 px of the crate");
    let mut s = sim(r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemidentifier:button" tag="b"/>
        <TagAction criteria="itemidentifier:crate" tag="c"/>
        <TriggerAction target1tag="c" target2tag="b" radius="400" applytotarget2="near"/>
        <SetDataAction identifier="near" value="true"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 20);
    assert!(flag(&s, "near"));
    assert_eq!(item_ids(&mut s, "e", "near"), [2]);
}

#[test]
fn waypoint_targets_and_entity_ids() {
    let mut s = sim(r#"<ScriptedEvent identifier="e"><WaitAction time="100"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 2);
    assert_eq!(
        s.event_targets("e", "spot"),
        [Target::WayPoint(EntityId(7))]
    );
}

/// §7 module test, §9.25 `RequiredModuleTag`: hulls carry the tags of their
/// outpost module.
#[test]
fn outpost_module_tags_reach_the_events() {
    let events = r#"<ScriptedEvent identifier="e">
        <TagAction criteria="itemidentifier:crate" tag="crate"/>
        <TagAction criteria="itemtag:tutorialbutton" tag="medical" RequiredModuleTag="medicalmodule"/>
        <TriggerAction target1tag="crate" targetmoduletype="MedicalModule" radius="10"/>
        <SetDataAction identifier="near" value="true"/>
        <TriggerAction target1tag="crate" targetmoduletype="SecurityModule" radius="10"/>
        <SetDataAction identifier="far" value="true"/></ScriptedEvent>"#;
    for tagged in [false, true] {
        let mut s = sim(events);
        if tagged {
            s.set_outpost_module_tags(&[(EntityId(1), vec!["MedicalModule".to_owned()])]);
        }
        s.start_event("e").unwrap();
        run(&mut s, 30);
        assert_eq!(flag(&s, "near"), tagged);
        assert!(!flag(&s, "far"), "no such module");
        if tagged {
            assert_eq!(item_ids(&mut s, "e", "medical"), [2, 3]);
        }
    }
}

/// §9.20: somebody sees a target within the distance; both get tags, and
/// one that is excluded or too far away sees nothing.
#[test]
fn visibility_checks_tag_who_saw_whom() {
    let mut s = sim(r#"<ScriptedEvent identifier="e">
      <TagAction criteria="itemtag:crate" tag="looks"/>
      <TagAction criteria="itemtag:tutorialbutton" tag="seen"/>
      <CheckVisibilityAction entitytag="looks" targettag="seen" maxdistance="100">
        <Success><SetDataAction identifier="near" value="true"/></Success></CheckVisibilityAction>
      <CheckVisibilityAction entitytag="looks" targettag="seen" excludedentitytag="looks">
        <Success><SetDataAction identifier="excluded" value="true"/></Success></CheckVisibilityAction>
      <CheckVisibilityAction entitytag="looks" targettag="seen" applytagtoentity="seer" applytagtotarget="spotted">
        <Success><SetDataAction identifier="far" value="true"/></Success></CheckVisibilityAction>
      <WaitAction time="100"/></ScriptedEvent>"#);
    s.start_event("e").unwrap();
    run(&mut s, 20);
    assert!(!flag(&s, "near") && !flag(&s, "excluded"));
    assert!(flag(&s, "far"));
    assert_eq!(item_ids(&mut s, "e", "seer"), [4]);
    assert_eq!(item_ids(&mut s, "e", "spotted"), [2]);
}
