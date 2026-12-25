// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decals and paint on the walls of a room, between a server's and a client's simulation
//! (`docs/specs/net-entity-events.md` §7.1).

use std::path::PathBuf;

use abyssal_content::prefabs::decals::{DecalFile, DecalPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::anim::MovementInput;
use abyssal_sim::sim::decals::AddDecal;
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::sim::net::stains::NetPaint;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

mod walker;

const ITEMS: &str = r#"<Items>
  <Item identifier="sprayer"><Sprite texture="s.png" sourcerect="0,0,16,16"/><Body width="16" height="16" density="10"/>
    <Holdable slots="RightHand+LeftHand"/>
    <Sprayer range="200" barrelpos="8,0">
      <PaintColors><paint paintitem="redpaint" color="255,0,0,255"/><paint paintitem="soap" color="0,0,0,0"/></PaintColors>
    </Sprayer>
    <ItemContainer capacity="1"/></Item>
  <Item identifier="redpaint"><Sprite texture="p.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/></Item>
  <Item identifier="soap"><Sprite texture="p.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/></Item>
</Items>"#;

const DECALS: &str = r#"<prefabs>
  <blood color="102,0,0,255" lifetime="6000" fadeouttime="20">
    <sprite texture="a.png" sourcerect="0,0,128,128"/>
    <sprite texture="a.png" sourcerect="128,0,128,128"/>
  </blood>
</prefabs>"#;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-800,200,1600,400"/>
</Submarine>"#;

const ROOM: EntityId = EntityId(1);
const RED: [u8; 4] = [255, 0, 0, 255];
/// Sections of 16 px in a row of the room.
const COLUMNS: usize = 100;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let mut prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    let decals = Document::parse(DECALS).expect("decals");
    prefabs.decals = DecalPrefabs::build(&[DecalFile {
        root: &decals.root,
        priority: 0,
        resolve: &none,
    }]);
    prefabs
}

fn both() -> [Simulation; 2] {
    let prefabs = prefabs();
    let doc = Document::parse(SUB).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    [NetRole::Server, NetRole::Client].map(|role| {
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        sim.set_net_role(role);
        sim
    })
}

#[test]
fn a_client_has_the_decals_the_server_tells() {
    let [mut server, mut client] = both();
    let splash = |x: f32| AddDecal {
        point: [x, -20.0],
        scale: 0.8,
        multiply: false,
        sprite: Some(1),
        network: false,
    };
    assert!(
        client
            .add_decal("blood", Some(ROOM), &splash(0.0))
            .is_none()
    );
    assert!(
        server
            .add_decal("blood", Some(ROOM), &splash(0.0))
            .is_some()
    );
    let told = server.net_decals(ROOM);
    assert_eq!(told.len(), 1);
    client.net_set_decals(ROOM, &told);
    assert_eq!(client.net_decals(ROOM), told);

    // A decal that is there goes on fading; the new one starts.
    for _ in 0..60 {
        client.tick();
    }
    assert!(
        server
            .add_decal("blood", Some(ROOM), &splash(300.0))
            .is_some()
    );
    client.net_set_decals(ROOM, &server.net_decals(ROOM));
    let ages: Vec<f32> = { client.hull_decals(ROOM).expect("decals").list.iter() }
        .map(|d| d.timer)
        .collect();
    assert_eq!(ages.len(), 2);
    assert!(ages[0] > 0.9 && ages[1] == 0.0, "{ages:?}");

    client.net_set_decals(ROOM, &[]);
    assert!(client.net_decals(ROOM).is_empty());
}

#[test]
fn a_player_paints_what_their_sprayer_can() {
    let [mut server, _] = both();
    let chars = walker::characters();
    let who = server
        .spawn_character(&chars, "Walker", [0.0, -85.0])
        .expect("spawn");
    assert!(server.create_character_inventory(&chars, who, ""));
    assert!(server.set_character_input(who, Some(MovementInput::default())));
    // The section beside the character, and one at the end of the room.
    let near = 15 * COLUMNS + 50;
    let far = 15 * COLUMNS + 99;
    let dirty = NetPaint {
        color: [0, 0, 0, 255],
        strength: 0.2,
    };
    server.net_set_paint(ROOM, near, &[dirty]);
    let red = NetPaint {
        color: [60, 0, 0, 255],
        strength: 0.4,
    };
    assert!(!server.net_spray(who, ROOM, near, red), "empty hands");

    let sprayer = server
        .spawn_item_in_inventory(who, "sprayer")
        .expect("in the hands");
    assert_eq!(server.held_sprayer(who), Some(sprayer));
    assert!(!server.net_spray(who, ROOM, near, red), "nothing in it");
    server
        .spawn_item_in_container(sprayer, 0, "redpaint")
        .expect("fits");
    assert!(!server.net_spray(who, ROOM, far, red), "too far away");
    let blue = NetPaint {
        color: [0, 0, 60, 255],
        ..red
    };
    assert!(!server.net_spray(who, ROOM, near, blue), "another colour");
    assert_eq!(server.net_paint(ROOM, near, 1), [dirty]);
    assert!(server.net_spray(who, ROOM, near, red));
    assert_eq!(server.net_paint(ROOM, near, 1), [red]);
    assert!(server.net_spray(who, ROOM, near, NetPaint { color: RED, ..red }));
}

#[test]
fn soap_only_takes_paint_off() {
    let [mut server, _] = both();
    let chars = walker::characters();
    let who = server
        .spawn_character(&chars, "Walker", [0.0, -85.0])
        .expect("spawn");
    assert!(server.create_character_inventory(&chars, who, ""));
    let sprayer = server
        .spawn_item_in_inventory(who, "sprayer")
        .expect("in the hands");
    server
        .spawn_item_in_container(sprayer, 0, "soap")
        .expect("fits");
    let section = 15 * COLUMNS + 50;
    let red = NetPaint {
        color: RED,
        strength: 0.5,
    };
    server.net_set_paint(ROOM, section, &[red]);
    let wish = |strength| NetPaint {
        color: [1, 2, 3, 4],
        strength,
    };
    assert!(!server.net_spray(who, ROOM, section, wish(0.6)));
    assert!(server.net_spray(who, ROOM, section, wish(0.1)));
    // The colour is not the player's to choose.
    let left = NetPaint {
        color: RED,
        strength: 0.1,
    };
    assert_eq!(server.net_paint(ROOM, section, 1), [left]);

    let request = AddDecal {
        point: [0.0, 0.0],
        scale: 1.0,
        multiply: false,
        sprite: None,
        network: false,
    };
    server
        .add_decal("blood", Some(ROOM), &request)
        .expect("a decal");
    server.net_fade_decal(who, ROOM, 0, 0.4);
    server.net_fade_decal(who, ROOM, 0, 0.9);
    server.net_fade_decal(who, ROOM, 7, 0.0);
    assert_eq!(server.net_decals(ROOM)[0].alpha, 0.4);
}
