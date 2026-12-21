// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The debug draw extraction (`sim::debug_view`) on a hand-written
//! submarine: bodies come back in world space (not at the hidden position),
//! the waypoint graph keeps its links, hulls are AI targets.

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::debug_view::{self, BodyState, DebugShape, TargetKind};
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

const STRUCTURES: &str = r#"<prefabs>
  <shell identifier="shell" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell>
</prefabs>"#;

fn sim() -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &structures.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Structure,
    }]);
    let xml = r#"<Submarine name="Debug" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,400,800,400"/>
  <Structure ID="2" name="" identifier="shell" rect="-400,0,800,32"/>
  <WayPoint ID="3" x="-100" y="100" spawn="Path" linkedto0="4"/>
  <WayPoint ID="4" x="100" y="100" spawn="Path" linkedto0="3"/>
</Submarine>"#;
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

#[test]
fn debug_view_reports_world_space_primitives() {
    let sim = sim();
    let world = sim.world();
    let at = sim.physics().submarine_world_position(0).expect("sub body");
    let near = |p: [f32; 2]| (p[0] - at[0]).abs() < 2_000.0 && (p[1] - at[1]).abs() < 2_000.0;

    let bodies = debug_view::bodies(world);
    assert!(!bodies.is_empty());
    // Every outline is near the sub, none at the hidden position.
    let mut points = 0;
    for b in &bodies {
        for s in &b.shapes {
            let ps: Vec<[f32; 2]> = match s {
                DebugShape::Circle { centre, .. } => vec![*centre],
                DebugShape::Polygon(p) | DebugShape::Polyline(p) => p.clone(),
            };
            for p in ps {
                assert!(near(p), "{p:?} is far from the sub at {at:?}");
                points += 1;
            }
        }
    }
    assert!(points > 0);
    assert!(bodies.iter().any(|b| b.state == BodyState::Static));

    let nodes = debug_view::waypoints(world);
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0].connections, vec![1]);
    assert!(near(nodes[0].position));
    assert!((nodes[1].position[0] - nodes[0].position[0] - 200.0).abs() < 1e-3);

    let targets = debug_view::ai_targets(world);
    assert!(
        targets
            .iter()
            .any(|t| t.kind == TargetKind::Other && near(t.position) && !t.draw_sight),
        "the hull is a target without a drawn sight range: {targets:?}"
    );
    assert!(debug_view::paths(world).is_empty(), "no AI characters");
    assert!(sim.snapshot().gaps.is_empty());

    // A breach gap keeps the id it took and freed, so the snapshot lists it
    // (gap particles and the debug draw read that list).
    let mut sim = sim;
    let free_before = sim
        .world()
        .resource::<abyssal_sim::sim::walls::Ids>()
        .0
        .len();
    assert!(sim.damage_wall_section(abyssal_sim::EntityId(2), 0, 200.0, None));
    assert_eq!(
        sim.world()
            .resource::<abyssal_sim::sim::walls::Ids>()
            .0
            .len(),
        free_before,
        "the id is freed at once"
    );
    let gaps = sim.snapshot().gaps;
    assert_eq!(gaps.len(), 1);
    assert!(gaps[0].open > 0.0 && gaps[0].links.len() == 1);
    assert!((0.0..1.0).contains(&gaps[0].glow_phase));
}
