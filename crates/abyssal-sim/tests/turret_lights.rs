// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Nested components in the item's component list, saved component
//! elements matched over that list, instance values of turrets, and turret
//! child lights driven by signals.
//!
//! Rules: `docs/specs/submarine-format.md` §3.3 step 9, §3.3.2;
//! `docs/specs/turrets.md` §2.1, §11; `docs/specs/signal-components.md` §20.

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::weapons::{LaunchRefusal, WeaponEvent};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_xml::Document;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

/// A searchlight-like turret: the light is nested in the turret and needs
/// no power; its inputs as on the vanilla searchlight plus the turret's
/// light inputs.
const ITEMS: &str = r#"<Items>
  <Item identifier="beam" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,98,81"/>
    <Turret barrelpos="49,24" reload="2" rotationlimits="180,360" recoildistance="0">
      <BarrelSprite texture="s.png" sourcerect="99,0,64,88"/>
      <LightComponent range="2500" lightcolor="1.0,0.8,0.8,1.0" ison="true" drawbehindsubs="true" ignorecontinuoustoggle="true" inheritparentisactive="false"/>
    </Turret>
    <ConnectionPanel>
      <input name="toggle"/><input name="set_state"/><input name="toggle_light"/><input name="set_light"/>
    </ConnectionPanel>
  </Item>
  <Item identifier="gun" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,98,81"/>
    <Turret barrelpos="49,24" reload="0.5" rotationlimits="180,360" powerconsumption="0"/>
    <ConnectionPanel><input name="power_in"/><input name="trigger_in"/></ConnectionPanel>
  </Item>
  <Item identifier="hungrygun" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,98,81"/>
    <Turret barrelpos="49,24" reload="0.5" rotationlimits="180,360" powerconsumption="1000"/>
    <ConnectionPanel><input name="power_in"/><input name="trigger_in"/></ConnectionPanel>
  </Item>
  <Item identifier="ldr"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <ItemContainer capacity="1"/>
  </Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn load(item: &str) -> (World, MapPrefabs) {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          {item}
        </Submarine>"#
    );
    let prefabs = map_prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    (world, prefabs)
}

fn item(world: &World) -> &abyssal_sim::entities::Item {
    world.submarines[0]
        .entities
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::Item(i) => Some(i),
            _ => None,
        })
        .expect("item")
}

/// The runtime id of the item (ids are remapped at load).
fn beam_id(world: &World) -> EntityId {
    world.submarines[0]
        .entities
        .iter()
        .find(|e| matches!(e.kind, EntityKind::Item(_)))
        .map(|e| e.id)
        .expect("item")
}

#[test]
fn saved_nested_light_replaces_the_prefab_values() {
    // Saved in component order: the nested light first (§3.3.2).
    let (world, prefabs) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40">
             <LightComponent Range="1000" IsOn="False" LightColor="255,0,0,255"/>
             <Turret Reload="1.7" RotationLimits="200,340"/>
             <ConnectionPanel/>
           </Item>"#,
    );
    let p = &prefabs.items[item(&world).prefab];
    let names: Vec<&str> = p.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["LightComponent", "Turret", "ConnectionPanel"]);
    let light = &item(&world).lights[0];
    assert_eq!(light.range, 1000.0);
    assert!(!light.is_on);
    assert_eq!(light.color, [255, 0, 0, 255]);
    // The simulation starts with the light off and takes the instance's
    // non-saveable turret values (§2.1: Reload).
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.tick();
    assert_eq!(sim.light(beam_id(&world), 0).map(|l| l.0), Some(false));
    // Switched on with IsOn="True": a light of range 1000.
    let (world, _) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40">
             <LightComponent Range="1000" IsOn="True"/><Turret/><ConnectionPanel/>
           </Item>"#,
    );
    assert!(item(&world).lights[0].is_on && item(&world).lights[0].range == 1000.0);
}

#[test]
fn component_elements_match_by_exact_name_in_list_order() {
    // A lower-case element matches no component (case-sensitive); the
    // light keeps the prefab's values.
    let (world, _) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40">
             <lightcomponent Range="10"/><Turret/>
           </Item>"#,
    );
    assert_eq!(item(&world).lights[0].range, 2500.0);
    assert!(item(&world).components[0].is_none());
    assert!(item(&world).components[1].is_some());
    // "Use prefab values" (isoverride differs from the prefab, which is no
    // override): only IsOn, LightColor, CastShadows, DrawBehindSubs of the
    // light are read, not Range.
    let (world, _) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40" isoverride="true">
             <LightComponent Range="10" IsOn="False"/><Turret Reload="1.7"/>
           </Item>"#,
    );
    let light = &item(&world).lights[0];
    assert_eq!(light.range, 2500.0);
    assert!(!light.is_on);
}

#[test]
fn turret_instance_values_reach_the_simulation() {
    let (world, prefabs) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40">
             <LightComponent/><Turret Reload="1.7"/><ConnectionPanel/>
           </Item>"#,
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.tick();
    let st = sim.turret_state(beam_id(&world)).expect("turret");
    let p = st.instance.as_deref().expect("instance values");
    assert_eq!(p.reload, 1.7);
    assert_eq!(p.child_lights, [0]);
}

#[test]
fn turret_light_follows_signals() {
    let (world, prefabs) = load(
        r#"<Item ID="10" name="" identifier="beam" rect="0,100,49,40">
             <LightComponent IsOn="True"/><Turret/><ConnectionPanel/>
           </Item>"#,
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let beam = beam_id(&world);
    sim.tick();
    let on = |sim: &Simulation| sim.light(beam, 0).expect("light").0;
    assert!(on(&sim));
    // The light's own `toggle` (signal-components.md §20).
    assert!(sim.deliver_signal(beam, "toggle", "1"));
    assert!(!on(&sim));
    // A continuous toggle within 0.1 s is ignored (IgnoreContinuousToggle).
    assert!(sim.deliver_signal(beam, "toggle", "1"));
    assert!(!on(&sim));
    for _ in 0..12 {
        sim.tick();
    }
    assert!(sim.deliver_signal(beam, "toggle", "1"));
    assert!(on(&sim));
    // The turret's light inputs (turrets.md §11).
    assert!(sim.deliver_signal(beam, "set_light", "0"));
    assert!(!on(&sim));
    assert!(sim.deliver_signal(beam, "toggle_light", "1"));
    assert!(on(&sim));
    assert!(sim.deliver_signal(beam, "toggle_light", "0"));
    assert!(on(&sim), "\"0\" does not toggle");
    assert!(sim.deliver_signal(beam, "set_state", "0"));
    assert!(!on(&sim));
}

fn id_of(world: &World, prefabs: &MapPrefabs, identifier: &str) -> EntityId {
    world.submarines[0]
        .entities
        .iter()
        .find(|e| match &e.kind {
            EntityKind::Item(i) => prefabs.items[i.prefab].identifier == identifier,
            _ => false,
        })
        .map(|e| e.id)
        .expect("item")
}

fn refusals(sim: &mut Simulation) -> Vec<(Option<EntityId>, LaunchRefusal)> {
    sim.take_weapon_events()
        .into_iter()
        .filter_map(|e| match e {
            WeaponEvent::LaunchRefused { user, kind, .. } => Some((user, kind)),
            _ => None,
        })
        .collect()
}

#[test]
fn refused_launches_are_reported() {
    // turret-hud.md §8.1, §18: a broken linked loader and a power-starved
    // turret, triggered without a character.
    let (world, prefabs) = load(
        r#"<Item ID="10" name="" identifier="gun" rect="0,100,49,40" linked="11"/>
           <Item ID="11" name="" identifier="ldr" rect="100,100,8,8" linked="10" conditionpercentage="0"/>
           <Item ID="12" name="" identifier="hungrygun" rect="300,100,49,40"/>"#,
    );
    let gun = id_of(&world, &prefabs, "gun");
    let hungry = id_of(&world, &prefabs, "hungrygun");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.tick();
    sim.take_weapon_events();
    assert!(sim.deliver_signal(gun, "trigger_in", "1"));
    assert_eq!(
        refusals(&mut sim),
        [(
            None,
            LaunchRefusal::NoAmmo {
                loader_broken: true
            }
        )]
    );
    assert!(sim.deliver_signal(hungry, "trigger_in", "1"));
    assert_eq!(refusals(&mut sim), [(None, LaunchRefusal::LowPower)]);
    // The HUD's battery status: no batteries, E = 1000.
    let p = sim.turret_hud_power(hungry).expect("power");
    assert_eq!((p.charge, p.capacity, p.consumption), (0.0, 0.0, 1000.0));
    assert!(!p.has_power);
}
