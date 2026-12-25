// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Components that need a scene of their own between a server's and a client's simulation: docking
//! ports, turrets and their shots, plants (`docs/specs/net-client-simulation.md`, "Item
//! components").

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_net::bridge::components::*;
use abyssal_net::codec::{Int, Quant};
use abyssal_net::item_events::*;
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="hatchport" tags="dock" scale="0.5" linkable="true">
    <Sprite texture="p.png" sourcerect="0,0,256,224"/>
    <DockingPort IsHorizontal="false" DistanceTolerance="64,200" DockedDistance="172"/>
    <PowerTransfer canbeoverloaded="false"/>
    <Wire/>
    <ConnectionPanel><input name="toggle"/><output name="power" maxwires="6"/><output name="on_dock"/></ConnectionPanel>
  </Item>
  <Item identifier="hatch" scale="0.5"><Sprite texture="h.png" sourcerect="0,0,256,40"/>
    <Door horizontal="true"><Sprite texture="h.png" sourcerect="0,0,256,40"/></Door></Item>
  <Item identifier="gun"><Sprite texture="g.png" sourcerect="0,0,64,64"/>
    <Turret barrelpos="32,32" rotationlimits="0,180" reload="1" powerconsumption="0"/>
    <ItemContainer capacity="2"/></Item>
  <Item identifier="shell"><Sprite texture="s.png" sourcerect="0,0,16,8"/><Body width="16" height="8" density="10"/>
    <Pickable slots="Any"/><Projectile launchimpulse="20" spread="5"/></Item>
  <Item identifier="seed"><Sprite texture="s.png" sourcerect="0,0,16,8"/>
    <Growable maximumvines="50"/><Pickable slots="Any"/></Item>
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

fn sims(subs: &[(&str, [f32; 2])]) -> [Simulation; 2] {
    let prefabs = prefabs();
    let mut world = World::new();
    for (xml, at) in subs {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, *at)
            .expect("loads");
    }
    [NetRole::Server, NetRole::Client].map(|role| {
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        sim.set_net_role(role);
        sim
    })
}

const UPPER: &str = r#"<Submarine name="Upper" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200"/>
  <Item ID="2" name="" identifier="hatch" rect="-64,-90,128,20" linked="3"><Door IsOpen="False"/></Item>
  <Gap ID="3" rect="-64,-98,128,4" horizontal="False"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,-44,128,112"/>
</Submarine>"#;
const LOWER: &str = r#"<Submarine name="Lower" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200"/>
  <Item ID="2" name="" identifier="hatch" rect="-64,110,128,20" linked="3"><Door IsOpen="False"/></Item>
  <Gap ID="3" rect="-64,102,128,4" horizontal="False"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,156,128,112"/>
</Submarine>"#;

#[test]
fn ports_dock_lock_and_undock_when_the_server_says_so() {
    let [mut server, mut client] = sims(&[(UPPER, [0.0; 2]), (LOWER, [0.0, -300.0])]);
    let ports: Vec<EntityId> = server.docking_ports().iter().map(|p| p.id).collect();
    let [a, b] = ports[..] else {
        panic!("two ports");
    };
    let kind = ComponentKind::DockingPort;
    let state = |s: &Simulation| component_state(s, a, 0, &kind).expect("a port");
    assert_eq!(state(&server), ComponentState::DockingPort(None));
    assert!(server.dock_ports(a, b));
    let docked = |locked| {
        ComponentState::DockingPort(Some(DockedTo {
            target: b.0,
            locked,
        }))
    };
    assert_eq!(state(&server), docked(false));
    apply_component_state(&mut client, a, 0, &state(&server));
    assert_eq!(state(&client), docked(false));
    // Both pull; only the server locks.
    for _ in 0..600 {
        server.tick();
        client.tick();
    }
    assert_eq!(state(&server), docked(true));
    assert_eq!(state(&client), docked(false));
    apply_component_state(&mut client, a, 0, &state(&server));
    assert_eq!(state(&client), docked(true));
    // The same word again changes nothing.
    apply_component_state(&mut client, a, 0, &state(&server));
    assert_eq!(state(&client), docked(true));
    assert!(server.undock_port(a));
    apply_component_state(&mut client, a, 0, &state(&server));
    assert_eq!(state(&client), ComponentState::DockingPort(None));
}

#[test]
fn a_shot_is_seen_on_the_client_once() {
    const SUB: &str = r#"<Submarine name="Gun" gameversion="1.15.40.0">
      <Hull ID="1" rect="-200,100,400,200"/>
      <Item ID="2" name="" identifier="gun" rect="0,200,64,64"/>
    </Submarine>"#;
    let [mut server, mut client] = sims(&[(SUB, [0.0; 2])]);
    let gun = EntityId(2);
    let shell = server
        .spawn_item_in_container(gun, 0, "shell")
        .expect("loads");
    // A client makes nothing by itself: here it does what the server would have told it.
    client.set_net_role(NetRole::Alone);
    assert_eq!(client.spawn_item_in_container(gun, 0, "shell"), Some(shell));
    client.set_net_role(NetRole::Client);
    let limits = server.turret_state(gun).expect("turret").limits;
    let aim = limits[0] + 0.25 * (limits[1] - limits[0]);
    server.told_shot(gun, Some(shell), aim);
    let actions = server.take_net_actions();
    assert_eq!(actions.len(), 1, "{actions:?}");
    let (item, k, state) = action_state(&server, &actions[0]).expect("told");
    let ComponentState::Turret(shot) = &state else {
        panic!("a turret: {state:?}");
    };
    assert_eq!((item, k, shot.projectile), (gun, 0, shell.0));
    assert!((shot.rotation.0 - 0.25).abs() < 1e-3, "{shot:?}");
    client.take_weapon_events();
    apply_component_state(&mut client, item, k, &state);
    let events = client.take_weapon_events();
    let count = |f: fn(&WeaponEvent) -> bool| events.iter().filter(|e| f(e)).count();
    assert_eq!(count(|e| matches!(e, WeaponEvent::Fired { .. })), 1);
    assert_eq!(count(|e| matches!(e, WeaponEvent::Launched { .. })), 1);
    let aimed = client.turret_state(gun).expect("turret").target;
    assert!((aimed - aim).abs() < 1e-3);
    assert!(client.take_net_actions().is_empty());
    // A shot without a projectile: 65535 on the wire.
    let empty = ComponentState::Turret(TurretState {
        projectile: u16::MAX,
        rotation: Quant(0.5),
    });
    apply_component_state(&mut client, gun, 0, &empty);
    let fired = client.take_weapon_events();
    assert!(
        matches!(fired[..], [WeaponEvent::Fired { .. }]),
        "{fired:?}"
    );
}

#[test]
fn vines_grow_on_the_client_as_told() {
    const SUB: &str = r#"<Submarine name="Garden" gameversion="1.15.40.0">
      <Hull ID="1" rect="-200,100,400,200"/>
      <Item ID="2" name="" identifier="seed" rect="0,0,16,8"/>
    </Submarine>"#;
    let [server, mut client] = sims(&[(SUB, [0.0; 2])]);
    let seed = EntityId(2);
    let kind = ComponentKind::Growable { maximum_vines: 50 };
    let vine = |i: usize| VineState {
        sides: Int(5),
        flower: Foliage {
            variant: Int(1),
            rotation: Quant(0.5),
            scale: Quant(1.0),
        },
        leaf: Foliage::default(),
        x: i as u8,
        // One below the root.
        y: 255,
    };
    assert!(component_state(&server, seed, 0, &kind).is_some());
    // Two parts: 32 vines and 8.
    let part = |offset: usize, n: usize, grow_immediately| {
        ComponentState::Growable(GrowableState {
            health: Quant(1.0),
            chunk: Some(VineChunk {
                offset: offset as i32,
                grow_immediately,
                vines: (offset..offset + n).map(vine).collect(),
            }),
        })
    };
    apply_component_state(&mut client, seed, 0, &part(0, 32, true));
    apply_component_state(&mut client, seed, 0, &part(32, 8, false));
    let plant = client.plant(seed).expect("plant");
    assert_eq!(plant.vines.len(), 40);
    assert_eq!(plant.vines[3].position, [96.0, -32.0]);
    assert!(plant.vines[0].step > plant.vines[39].step);
    assert_eq!(component_parts(&client, seed, &kind), 2);
    let ComponentState::Growable(back) =
        component_state_part(&client, seed, 0, &kind, 1).expect("the second part")
    else {
        panic!("a plant");
    };
    let chunk = back.chunk.expect("vines");
    assert_eq!((chunk.offset, chunk.vines.len()), (32, 8));
    let same = |a: &VineState, b: &VineState| {
        (a.sides, a.x, a.y, a.flower.variant) == (b.sides, b.x, b.y, b.flower.variant)
    };
    assert!(same(&chunk.vines[0], &vine(32)));
}
