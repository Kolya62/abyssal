// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Stored upgrades on hand-written submarines (`docs/specs/upgrades.md`
//! §18 items 4–6).

use std::path::PathBuf;

use abyssal_content::prefabs::upgrades::{UpgradeFile, UpgradePrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::entities::{Item, Structure};
use abyssal_sim::sim::power::Role;
use abyssal_sim::sim::walls::WallState;
use abyssal_sim::sim::{EntityOrder, PumpState, SonarState};
use abyssal_sim::upgrades::UpgradeEntry;
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_xml::{Document, Element};

const ITEMS: &str = r#"<Items>
  <Item identifier="battery" tags="battery"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <PowerContainer capacity="500" maxrechargespeed="500"/></Item>
  <Item identifier="junctionbox" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer overloadvoltage="1.7"/></Item>
  <Item identifier="navterminal" tags="navterminal"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <Sonar/></Item>
  <Item identifier="statusmonitor" tags="statusmonitor"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <Powered/></Item>
  <Item identifier="pump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="80"/></Item>
  <Item identifier="legacypump" allowedupgrades="pumps"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="80"/></Item>
  <Item identifier="crate"><Sprite texture="c.png" sourcerect="0,0,8,8"/></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" resizehorizontal="true" health="75"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const MODULES: &str = r#"<UpgradeModules>
  <UpgradeCategory identifier="walls" wallupgrade="true"/>
  <UpgradeCategory identifier="electricaldevices" items="junctionbox,battery,sonarmonitor,navterminal,statusmonitor"/>
  <UpgradeCategory identifier="junctionboxes" items="junctionbox"/>
  <UpgradeCategory identifier="pumps" items="pump"/>
  <UpgradeCategory identifier="batteries" items="battery"/>
  <UpgradeCategory identifier="monitors" items="sonarmonitor,statusmonitor,navterminal"/>
  <UpgradeModule identifier="increasewallhealth" maxlevel="6" categories="walls">
    <Structure maxhealth="+20%" crushdepth="+15%"/>
    <MaxLevel tier="1" level="2"/><MaxLevel tier="2" level="4"/>
  </UpgradeModule>
  <UpgradeModule identifier="increasebatterycapacity" maxlevel="3" categories="batteries">
    <PowerContainer capacity="+20%"/>
    <MaxLevel tier="1" level="1"/><MaxLevel tier="2" level="2"/>
  </UpgradeModule>
  <UpgradeModule identifier="increaseovervoltageresistance" maxlevel="3" categories="junctionboxes">
    <PowerTransfer fireprobability="-10%" overloadvoltage="+10%"/>
    <PowerDistributor fireprobability="-10%" overloadvoltage="+10%"/>
  </UpgradeModule>
  <UpgradeModule identifier="increasemaxpumpflow" maxlevel="3" categories="pumps">
    <Pump maxflow="+10%"/>
  </UpgradeModule>
  <UpgradeModule identifier="decreasedeteriorationspeed" maxlevel="3" categories="electricaldevices">
    <Item healthmultiplier="+0.2"/>
  </UpgradeModule>
  <UpgradeModule identifier="enablemineralscanner" maxlevel="0" categories="monitors">
    <Sonar hasmineralscanner="True"/>
    <MaxLevel class="Scout" level="+1"/><MaxLevel class="Transport" level="+1"/>
  </UpgradeModule>
</UpgradeModules>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let leak =
        |s: &str| -> &'static Document { Box::leak(Box::new(Document::parse(s).expect("xml"))) };
    let (items, structures, modules) = (leak(ITEMS), leak(STRUCTURES), leak(MODULES));
    let mut prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
    ]);
    prefabs.upgrades = UpgradePrefabs::build(&[UpgradeFile {
        root: &modules.root,
        priority: 0,
        resolve: &none,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    assert!(
        prefabs.upgrades.errors.is_empty(),
        "{:?}",
        prefabs.upgrades.errors
    );
    prefabs
}

fn load(header: &str, body: &str) -> (World, MapPrefabs) {
    let prefabs = prefabs();
    let xml = format!(
        r#"<Submarine name="Up" gameversion="1.15.40.0" {header}>
  <Hull ID="1" rect="-500,500,1000,1000"/>
  {body}
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    (world, prefabs)
}

fn item(world: &World, id: u16) -> &Item {
    match &world.submarines[0]
        .entity(EntityId(id))
        .expect("entity")
        .kind
    {
        EntityKind::Item(i) => i,
        _ => panic!("not an item"),
    }
}

fn structure(world: &World, id: u16) -> &Structure {
    match &world.submarines[0]
        .entity(EntityId(id))
        .expect("entity")
        .kind
    {
        EntityKind::Structure(s) => s,
        _ => panic!("not a structure"),
    }
}

fn comp_attr(i: &Item, k: usize, name: &str) -> Option<String> {
    i.components[k].as_ref()?.attr(name).map(str::to_owned)
}

const BATTERY: &str = r#"<Item ID="2" identifier="battery" name="" rect="0,0,8,8">
    <PowerContainer Capacity="700" MaxRechargeSpeed="500"/>
    <Upgrade identifier="increasebatterycapacity" level="2"><PowerContainer><capacity value="500"/></PowerContainer></Upgrade>
  </Item>"#;

const JUNCTION_BOX: &str = r#"<Item ID="3" identifier="junctionbox" name="" rect="20,0,8,8">
    <PowerTransfer OverloadVoltage="2.0400002" FireProbability="0.120000005"/>
    <Upgrade identifier="increaseovervoltageresistance" level="2"><PowerTransfer><overloadvoltage value="1.7"/><fireprobability value="0.15"/></PowerTransfer></Upgrade>
  </Item>"#;

const WALL: &str = r#"<Structure ID="4" name="" identifier="wall" rect="-200,-300,400,32" MaxHealth="75">
    <Upgrade identifier="increasewallhealth" level="2"/>
  </Structure>"#;

#[test]
fn battery_junction_box_and_wall_examples() {
    // §16.1–§16.3 on a tier-2 attack sub.
    let body = format!("{BATTERY}{JUNCTION_BOX}{WALL}");
    let (world, prefabs) = load(r#"tier="2" class="Attack""#, &body);
    let bat = item(&world, 2);
    assert_eq!(comp_attr(bat, 0, "capacity").as_deref(), Some("700"));
    assert_eq!(
        comp_attr(bat, 0, "maxrechargespeed").as_deref(),
        Some("500")
    );
    let jb = item(&world, 3);
    assert_eq!(
        comp_attr(jb, 0, "overloadvoltage").as_deref(),
        Some("2.0400002")
    );
    assert_eq!(
        comp_attr(jb, 0, "fireprobability").as_deref(),
        Some("0.120000005")
    );
    let wall = structure(&world, 4);
    assert_eq!(wall.max_health, 105.0);
    assert_eq!(wall.crush_depth, 4550.0);
    assert_eq!(
        abyssal_sim::upgrades::crush_depth(&world.submarines[0], &prefabs),
        Some(4550.0)
    );
    // The simulation reads the upgraded values.
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let cap = sim
        .power()
        .device_of(EntityId(2), 0)
        .and_then(|d| match &d.role {
            Role::Battery(b) => Some(b.effective_capacity()),
            _ => None,
        });
    assert_eq!(cap, Some(700.0));
    let ov = sim
        .power()
        .device_of(EntityId(3), 0)
        .and_then(|d| d.role.transfer().map(|t| t.overload_voltage));
    assert_eq!(ov, Some(2.040_000_2));
    let walls: Vec<f32> = {
        let order = sim.world().resource::<EntityOrder>();
        order
            .structures
            .iter()
            .filter_map(|&e| sim.world().get::<WallState>(e).map(|w| w.max_health))
            .collect()
    };
    assert_eq!(walls, vec![105.0]);
    // Saved back: §7.1 format, originals of `This` for the wall.
    let saved = sim.save_upgrades(EntityId(4));
    let expected = Document::parse(
        r#"<Upgrade identifier="increasewallhealth" level="2"><This><maxhealth value="75"/><crushdepth value="3500"/></This></Upgrade>"#,
    )
    .expect("xml")
    .root;
    assert_eq!(strip(&saved[0]), strip(&expected));
    let saved = sim.save_upgrades(EntityId(3));
    let expected = Document::parse(
        r#"<Upgrade identifier="increaseovervoltageresistance" level="2"><PowerTransfer><fireprobability value="0.15"/><overloadvoltage value="1.7"/></PowerTransfer></Upgrade>"#,
    )
    .expect("xml")
    .root;
    assert_eq!(strip(&saved[0]), strip(&expected));
}

/// Drops line numbers and text for comparisons.
fn strip(e: &Element) -> Element {
    Element {
        name: e.name.clone(),
        attributes: e.attributes.clone(),
        children: e.children.iter().map(strip).collect(),
        ..Element::default()
    }
}

/// Replaces the `<Upgrade>` children of an element by `upgrades`.
fn with_upgrades(el: &Element, upgrades: &[Element]) -> Element {
    let mut out = el.clone();
    out.children.retain(|c| !c.is("upgrade"));
    out.children.extend(upgrades.iter().cloned());
    out
}

#[test]
fn save_round_trip_keeps_values_and_unknown_elements() {
    let body = format!(
        r#"{BATTERY}{JUNCTION_BOX}{WALL}
  <Item ID="5" identifier="pump" name="" rect="40,0,8,8">
    <Upgrade identifier="futuremodule" level="3" custom="1"><Pump><x value="2"/></Pump></Upgrade>
    <Pump flowpercentage="0"/>
    <Upgrade identifier="increasemaxpumpflow" level="1" extra="kept"><Pump><maxflow value="80"/></Pump><Mystery/></Upgrade>
  </Item>"#
    );
    let (world, prefabs) = load(r#"tier="2" class="Attack""#, &body);
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    // Write the saved upgrades back into the elements and load again.
    let doc = Document::parse(&format!(
        r#"<Submarine name="Up" gameversion="1.15.40.0" tier="2" class="Attack"><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    ))
    .expect("sub");
    let mut root = doc.root.clone();
    for child in &mut root.children {
        if let Some(id) = child.attr("ID").and_then(|v| v.parse::<u16>().ok()) {
            let saved = sim.save_upgrades(EntityId(id));
            if !saved.is_empty() {
                *child = with_upgrades(child, &saved);
            }
        }
    }
    let pump_saved = sim.save_upgrades(EntityId(5));
    assert_eq!(pump_saved.len(), 2);
    assert_eq!(
        strip(&pump_saved[0]),
        strip(&doc.root.children[4].children[0]),
        "unknown kept verbatim"
    );
    assert_eq!(
        pump_saved[1].attr("extra"),
        Some("kept"),
        "unknown attributes of a known upgrade are kept"
    );
    assert!(pump_saved[1].child("mystery").is_some());
    let mut again = World::new();
    again
        .load_submarine(&root, &prefabs, [0.0; 2])
        .expect("loads again");
    let comps = |w: &World, id: u16| -> Vec<Option<Element>> {
        item(w, id)
            .components
            .iter()
            .map(|c| c.as_ref().map(strip))
            .collect()
    };
    for id in [2u16, 3, 5] {
        assert_eq!(comps(&again, id), comps(&world, id), "item {id}");
    }
    assert_eq!(structure(&again, 4).max_health, 105.0);
    assert_eq!(structure(&again, 4).crush_depth, 4550.0);
    let sim2 = Simulation::new(&again, &prefabs, SimOptions::default());
    for id in [2u16, 3, 4, 5] {
        let a: Vec<Element> = sim.save_upgrades(EntityId(id)).iter().map(strip).collect();
        let b: Vec<Element> = sim2.save_upgrades(EntityId(id)).iter().map(strip).collect();
        assert_eq!(a, b, "entity {id}");
    }
    // Pump max flow (never saved by the original) is upgraded on load.
    let order = sim2.world().resource::<EntityOrder>();
    let flows: Vec<f32> = order
        .items
        .iter()
        .filter_map(|&e| sim2.world().get::<PumpState>(e).map(|p| p.max_flow))
        .collect();
    assert_eq!(flows, vec![88.0]);
}

#[test]
fn admission_rules() {
    let body = r#"
  <Item ID="2" identifier="navterminal" name="" rect="0,0,8,8">
    <Upgrade identifier="enablemineralscanner" level="1"/>
  </Item>
  <Item ID="8" identifier="statusmonitor" name="" rect="20,0,8,8">
    <Upgrade identifier="enablemineralscanner" level="1"/>
  </Item>
  <Item ID="3" identifier="crate" name="" rect="0,0,8,8">
    <Upgrade identifier="increasemaxpumpflow" level="1"/>
  </Item>
  <Item ID="4" identifier="legacypump" name="" rect="0,0,8,8">
    <Upgrade identifier="increasemaxpumpflow" level="2"/>
  </Item>
  <Item ID="5" identifier="pump" name="" rect="0,0,8,8" DisallowedUpgrades="pumps">
    <Upgrade identifier="increasemaxpumpflow" level="1"/>
  </Item>
  <Item ID="6" identifier="pump" name="" rect="0,0,8,8">
    <Upgrade identifier="increasewallhealth" level="1"/>
  </Item>
  <Structure ID="7" name="" identifier="wall" rect="-200,-300,400,32">
    <Upgrade identifier="increasemaxpumpflow" level="1"/>
  </Structure>"#;
    // §16.4: an attack sub (Humpback) refuses the mineral scanner on its
    // nav terminal (and on a status monitor).
    let (world, _) = load(r#"tier="1" class="Attack""#, body);
    assert!(item(&world, 2).upgrades.is_empty());
    assert!(item(&world, 8).upgrades.is_empty());
    assert!(
        item(&world, 2).components[0].is_none(),
        "prefab value stays"
    );
    assert!(
        item(&world, 3).upgrades.is_empty(),
        "no category accepts it"
    );
    assert_eq!(item(&world, 4).upgrades.len(), 1, "allowedupgrades");
    assert_eq!(
        comp_attr(item(&world, 4), 0, "maxflow").as_deref(),
        Some("96")
    );
    assert!(
        item(&world, 5).upgrades.is_empty(),
        "disallowed by category"
    );
    assert!(
        item(&world, 6).upgrades.is_empty(),
        "wall module on an item"
    );
    assert!(
        structure(&world, 7).upgrades.is_empty(),
        "item module on a wall"
    );
    // Scout (DeepDiver) and transport subs take it: the nav terminal's
    // sonar gets the scanner; a status monitor (no sonar) takes it too,
    // nothing changes, and it is saved.
    for header in [
        r#"price="25000" class="DeepDiver""#,
        r#"tier="1" class="Transport""#,
    ] {
        let (world, prefabs) = load(header, body);
        assert_eq!(item(&world, 2).upgrades.len(), 1, "{header}");
        assert_eq!(
            comp_attr(item(&world, 2), 0, "hasmineralscanner").as_deref(),
            Some("True")
        );
        let status = item(&world, 8);
        assert_eq!(status.upgrades.len(), 1, "{header}");
        assert!(
            status.components.iter().all(Option::is_none),
            "nothing changes"
        );
        let sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let scanners: Vec<bool> = {
            let order = sim.world().resource::<EntityOrder>();
            order
                .items
                .iter()
                .filter_map(|&e| sim.world().get::<SonarState>(e))
                .map(|s| s.has_mineral_scanner)
                .collect()
        };
        assert_eq!(scanners, vec![true]);
        let saved = sim.save_upgrades(EntityId(8));
        assert_eq!(saved.len(), 1);
        assert_eq!(
            strip(&saved[0]),
            strip(
                &Document::parse(r#"<Upgrade identifier="enablemineralscanner" level="1"/>"#)
                    .expect("xml")
                    .root
            )
        );
    }
}

#[test]
fn stacking_order_and_dropped_properties() {
    let body = r#"
  <Item ID="2" identifier="battery" name="" rect="0,0,8,8">
    <Upgrade identifier="increasebatterycapacity" level="1"><PowerContainer><capacity value="500"/><maxrechargespeed value="123"/></PowerContainer></Upgrade>
    <Upgrade identifier="increasebatterycapacity" level="1"/>
    <PowerContainer Capacity="9999"/>
  </Item>
  <Item ID="3" identifier="battery" name="" rect="0,0,8,8">
    <PowerContainer Capacity="600"/>
    <Upgrade identifier="increasebatterycapacity" level="1"/>
  </Item>
  <Item ID="4" identifier="junctionbox" name="" rect="0,0,8,8" HealthMultiplier="1">
    <Upgrade identifier="decreasedeteriorationspeed" level="2"/>
  </Item>"#;
    let (world, _) = load(r#"tier="3""#, body);
    let bat = item(&world, 2);
    // Two elements stack to level 2 from the saved original 500, whatever
    // the component element after them says (§7.6).
    assert_eq!(bat.upgrades.len(), 1);
    match &bat.upgrades[0] {
        UpgradeEntry::Known(u) => assert_eq!(u.level, 2),
        UpgradeEntry::Unknown(_) => panic!("known"),
    }
    assert_eq!(comp_attr(bat, 0, "capacity").as_deref(), Some("700"));
    // The dropped property is reset to its saved value.
    assert_eq!(
        comp_attr(bat, 0, "maxrechargespeed").as_deref(),
        Some("123")
    );
    // No saved original after the component element: applied on top
    // (§14, §17 item 2): 600 × 1.2.
    assert_eq!(
        comp_attr(item(&world, 3), 0, "capacity").as_deref(),
        Some("720")
    );
    // Health multiplier: 1 + 0.2 × 2.
    let jb = item(&world, 4);
    assert_eq!(jb.health_multiplier, 1.4);
}
