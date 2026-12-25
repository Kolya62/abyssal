// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where a client puts the characters of others (`docs/specs/net-character-control.md` §7).

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

mod walker;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-800,200,1600,400"/>
</Submarine>"#;

#[test]
fn who_appears_before_their_submarine_gets_aboard() {
    let doc = Document::parse(SUB).expect("sub");
    let prefabs = MapPrefabs::default();
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let [mut server, mut client] =
        [(); 2].map(|()| Simulation::new(&world, &prefabs, SimOptions::default()));
    let chars = walker::characters();
    // On the client the submarine is still far away.
    client.place_submarine(0, [9000.0, 0.0]);
    let [who, seen] = [&mut server, &mut client].map(|sim| {
        sim.spawn_character(&chars, "Walker", [0.0, -85.0])
            .expect("spawn")
    });
    // Only now, for a client makes nobody by itself.
    client.set_net_role(NetRole::Client);
    let sub = |sim: &Simulation, c| sim.net_pose(c).expect("a pose").sub;
    assert_eq!((sub(&server, who), sub(&client, seen)), (Some(0), None));

    let told = server.net_pose(who).expect("a pose").position;
    let here = client.net_pose(seen).expect("a pose").position;
    client.net_shift(seen, [told[0] - here[0], told[1] - here[1]]);
    let now = client.net_pose(seen).expect("a pose");
    assert_eq!((now.sub, now.position), (Some(0), told));
    client.tick();
    assert_eq!(sub(&client, seen), Some(0), "and stays there");

    // Out again, by a place in the water.
    client.net_place(seen, [0.0, -50.0]);
    assert_eq!(sub(&client, seen), None);
}
