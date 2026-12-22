// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine autopilot in a hand-written level: following the path,
//! node visibility, the destinations, `velocity_in`, "enable maintain
//! position" and the depth signal (`docs/specs/engine-steering.md` §7–§12).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::Vec2;
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::level::{LevelInfo, LevelRoute, LevelSetup, LevelWaypoint};
use abyssal_sim::sim::{Destination, Physics};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="freeengine"><Sprite texture="e.png" sourcerect="0,0,8,8"/>
    <Engine maxforce="300" propellerpos="-320,0"/>
    <ConnectionPanel><input name="set_force"/></ConnectionPanel></Item>
  <Item identifier="relay"><Sprite texture="e.png" sourcerect="0,0,8,8"/>
    <ConnectionPanel><input name="signal_in1"/><output name="signal_out1"/></ConnectionPanel></Item>
  <Item identifier="navterminal"><Sprite texture="n.png" sourcerect="0,0,8,8"/>
    <Steering IsActive="true"/>
    <ConnectionPanel>
      <input name="velocity_in"/>
      <output name="velocity_x_out"/><output name="velocity_y_out"/>
      <output name="current_position_y"/>
    </ConnectionPanel></Item>
</Items>"#;

const TERMINAL: EntityId = EntityId(2);

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }])
}

fn load(world: &mut World, prefabs: &MapPrefabs, body: &str, at: [f32; 2]) {
    let xml = format!(
        r#"<Submarine name="Sub" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    world.load_submarine(&doc.root, prefabs, at).expect("loads");
}

fn waypoint(id: u16, position: [f32; 2], links: &[u16]) -> LevelWaypoint {
    LevelWaypoint {
        id: EntityId(id),
        position,
        links: links.iter().map(|&l| EntityId(l)).collect(),
        obstructed: Vec::new(),
        cave: false,
        side_tunnel: false,
        path: true,
        submarine: None,
    }
}

/// (0, 0) → (2500, 0) → (2500, 1500) → (12 000, 1500).
fn chain() -> Vec<LevelWaypoint> {
    vec![
        waypoint(60_001, [0.0, 0.0], &[60_002]),
        waypoint(60_002, [2500.0, 0.0], &[60_003]),
        waypoint(60_003, [2500.0, 1500.0], &[60_004]),
        waypoint(60_004, [12_000.0, 1500.0], &[]),
    ]
}

/// A small level wall on the ray from the sub's upper right corner to the
/// third node.
fn obstacle() -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([18.0, 13.0], LEVEL_CELL_TAG);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[-2.0, -2.0], [2.0, -2.0], [2.0, 2.0], [-2.0, 2.0]]),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    spec
}

fn simulate(body: &str, waypoints: &[LevelWaypoint], bodies: &[LevelBodySpec]) -> Simulation {
    let prefabs = prefabs();
    let mut world = World::new();
    load(&mut world, &prefabs, body, [0.0; 2]);
    let mut sim = Simulation::with_level(
        &world,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info: LevelInfo {
                width: 200_000.0,
                height: 100_000.0,
                params_height: 0.0,
                bottom: -200_000.0,
                initial_depth: None,
            },
            bodies,
            submarine_slots: &[],
            waypoints,
        }),
    );
    sim.set_level_route(LevelRoute {
        start_exit: [0.0, 0.0],
        end_exit: [12_000.0, 1500.0],
        connection: true,
    });
    sim
}

const NAV: &str = r#"<Item ID="2" name="" identifier="navterminal" rect="0,0,8,8"/>"#;

fn steer_to(sim: &mut Simulation, d: Destination) {
    assert!(sim.set_autopilot(TERMINAL, true));
    assert!(sim.select_destination(TERMINAL, d, None));
}

fn velocity(sim: &Simulation) -> [f32; 2] {
    sim.steering(TERMINAL).expect("steering").target_velocity()
}

fn move_sub(sim: &mut Simulation, to: [f32; 2]) {
    let body = sim.physics().submarine_body(0).expect("body");
    sim.world_mut()
        .resource_mut::<Physics>()
        .0
        .solver_mut()
        .set_transform(body, Vec2::new(to[0] * 0.01, to[1] * 0.01), 0.0)
        .expect("moved");
}

/// §9.2: the first node is passed at once, the next visible one skipped,
/// and V turns towards the current node by a tenth per tick.
#[test]
fn follows_the_path_and_skips_visible_nodes() {
    let mut sim = simulate(NAV, &chain(), &[]);
    steer_to(&mut sim, Destination::LevelEnd);
    sim.tick();
    let (points, index) = sim.autopilot_path(TERMINAL).expect("path");
    assert_eq!(points.len(), 4);
    assert_eq!(
        index, 2,
        "node 0 reached, node 1 skipped (node 2 is visible)"
    );
    let v = velocity(&sim);
    // N = 100 × unit(2500, 1500).
    let l = 2500f32.hypot(1500.0);
    assert!((v[0] - 10.0 * 2500.0 / l).abs() < 0.05, "{v:?}");
    assert!((v[1] - 10.0 * 1500.0 / l).abs() < 0.05, "{v:?}");
}

/// §9.3: a level wall in the way of one corner ray keeps the nearer node.
#[test]
fn hidden_nodes_are_not_skipped() {
    let mut sim = simulate(NAV, &chain(), &[obstacle()]);
    steer_to(&mut sim, Destination::LevelEnd);
    sim.tick();
    assert_eq!(sim.autopilot_path(TERMINAL).expect("path").1, 1);
    let v = velocity(&sim);
    assert!(v[0] > 9.9 && v[1].abs() < 0.05, "{v:?}");
}

/// §9.2 step 1, §9.6: the path is recomputed every 5 s from where the sub
/// is; at the last node there is no wanted velocity and the autopilot
/// stays on.
#[test]
fn hovers_at_the_destination() {
    let mut sim = simulate(NAV, &chain(), &[]);
    steer_to(&mut sim, Destination::LevelEnd);
    for _ in 0..30 {
        sim.tick();
    }
    assert!(velocity(&sim)[0] > 50.0);
    move_sub(&mut sim, [11_800.0, 1500.0]);
    for _ in 0..330 {
        sim.tick();
    }
    let v = velocity(&sim);
    assert!(v[0].abs() < 0.1 && v[1].abs() < 0.1, "{v:?}");
    let s = sim.steering(TERMINAL).expect("steering");
    assert!(s.autopilot() && s.level_end_selected());
    // Pushed away, it comes back after the next recalculation.
    move_sub(&mut sim, [8000.0, 1500.0]);
    for _ in 0..330 {
        sim.tick();
    }
    assert!(velocity(&sim)[0] > 50.0, "{:?}", velocity(&sim));
}

/// §7.4, §9.5: the start is reached the other way round; changing between
/// the ends keeps the old path until the 5 s timer runs out.
#[test]
fn changing_the_destination() {
    let mut sim = simulate(NAV, &chain(), &[]);
    steer_to(&mut sim, Destination::LevelEnd);
    sim.tick();
    move_sub(&mut sim, [6000.0, 1500.0]);
    assert!(sim.select_destination(TERMINAL, Destination::LevelStart, None));
    sim.tick();
    let last = |sim: &Simulation| {
        sim.autopilot_path(TERMINAL)
            .expect("path")
            .0
            .last()
            .copied()
    };
    assert_eq!(last(&sim), Some([12_000.0, 1500.0]), "still the old path");
    for _ in 0..310 {
        sim.tick();
    }
    assert_eq!(last(&sim), Some([0.0, 0.0]));
    assert!(velocity(&sim)[0] < -50.0, "{:?}", velocity(&sim));
    // Maintain takes the sub's position and stops the path following.
    assert!(sim.select_destination(TERMINAL, Destination::Maintain, None));
    let s = sim.steering(TERMINAL).expect("steering");
    let p = s.position.expect("position");
    assert!(
        (p[0] - 6000.0).abs() < 1.0 && (p[1] - 1500.0).abs() < 1.0,
        "{p:?}"
    );
    for _ in 0..200 {
        sim.tick();
    }
    assert!(velocity(&sim)[0].abs() < 0.1);
}

/// A destination without a reachable node: an empty path, V decays.
#[test]
fn unreachable_destination_stops() {
    let far = [
        waypoint(60_001, [0.0, 0.0], &[60_002]),
        waypoint(60_002, [100.0, 0.0], &[]),
        waypoint(60_003, [11_000.0, 1500.0], &[60_004]),
        waypoint(60_004, [12_000.0, 1500.0], &[]),
    ];
    let mut sim = simulate(NAV, &far, &[]);
    steer_to(&mut sim, Destination::LevelEnd);
    for _ in 0..60 {
        sim.tick();
    }
    assert!(sim.autopilot_path(TERMINAL).expect("path").0.is_empty());
    assert_eq!(velocity(&sim), [0.0, 0.0]);
}

/// §8 step 7: `velocity_in` overrides the path for one second; §10: the
/// position signal carries the level's real-world depth.
#[test]
fn velocity_in_overrides_and_the_depth_signal_uses_the_level() {
    let mut sim = simulate(NAV, &chain(), &[]);
    steer_to(&mut sim, Destination::LevelEnd);
    sim.tick();
    assert!(sim.deliver_signal(TERMINAL, "velocity_in", "-30,0"));
    sim.set_signal_log(true);
    sim.tick();
    assert_eq!(velocity(&sim), [-30.0, 0.0]);
    let log = sim.take_signal_log();
    let depth = log
        .iter()
        .find(|s| s.connection == "current_position_y")
        .map(|s| s.value.clone());
    // (−(0 − 0) + 80 000) ÷ 100.
    assert_eq!(depth.as_deref(), Some("800.0000"));
    for _ in 0..90 {
        sim.tick();
    }
    assert!(velocity(&sim)[0] > 0.0);
}

/// §12 "enable maintain position": a terminal that controls its own sub's
/// engine (here through a relay) holds the sub's position.
#[test]
fn round_start_holds_the_position() {
    let panel = |links: &[&[(u16, u8)]]| {
        let mut s = String::from("<ConnectionPanel>");
        for l in links {
            s.push_str("<input name=\"x\">");
            for (w, i) in *l {
                s.push_str(&format!(r#"<link w="{w}" i="{i}"/>"#));
            }
            s.push_str("</input>");
        }
        s + "</ConnectionPanel>"
    };
    let wires = |ids: &[u16]| -> String {
        ids.iter()
            .map(|w| {
                format!(
                    r#"<Item ID="{w}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#
                )
            })
            .collect()
    };
    let body = format!(
        r#"<Item ID="2" name="" identifier="navterminal" rect="0,0,8,8">{}</Item>
           <Item ID="3" name="" identifier="freeengine" rect="0,0,8,8">{}</Item>
           <Item ID="4" name="" identifier="relay" rect="0,0,8,8">{}</Item>{}"#,
        panel(&[&[], &[(10, 0)]]),
        panel(&[&[(11, 1)]]),
        panel(&[&[(10, 1)], &[(11, 0)]]),
        wires(&[10, 11])
    );
    let mut sim = simulate(&body, &chain(), &[]);
    let s = sim.steering(TERMINAL).expect("steering");
    assert!(!s.autopilot() && s.level_end_selected());
    assert_eq!(sim.enable_maintain_position(0), 1);
    let s = sim.steering(TERMINAL).expect("steering");
    assert!(s.autopilot() && s.maintain_pos());
    assert_eq!(s.position, Some([0.0, 0.0]));
    // The saved attributes (§7): only true ones are written.
    let saved: Vec<&str> = sim.steering_saves()[0]
        .attributes()
        .into_iter()
        .filter(|a| a.1)
        .map(|a| a.0)
        .collect();
    assert_eq!(saved, ["MaintainPos", "AutoPilot"]);
}

/// §9.4: another submarine in the way pushes the target velocity away from
/// it while the sub moves towards it.
#[test]
fn avoids_other_submarines() {
    let prefabs = prefabs();
    let run = |with_other: bool| {
        let mut world = World::new();
        load(&mut world, &prefabs, NAV, [0.0; 2]);
        if with_other {
            load(&mut world, &prefabs, "", [1100.0, 0.0]);
        }
        let mut sim = Simulation::with_level(
            &world,
            &prefabs,
            SimOptions::default(),
            Some(LevelSetup {
                info: LevelInfo {
                    width: 200_000.0,
                    height: 100_000.0,
                    params_height: 0.0,
                    bottom: -200_000.0,
                    initial_depth: None,
                },
                bodies: &[],
                submarine_slots: &[],
                waypoints: &chain(),
            }),
        );
        sim.set_level_route(LevelRoute {
            start_exit: [0.0, 0.0],
            end_exit: [12_000.0, 1500.0],
            connection: true,
        });
        steer_to(&mut sim, Destination::LevelEnd);
        let body = sim.physics().submarine_body(0).expect("body");
        for _ in 0..3 {
            sim.world_mut()
                .resource_mut::<Physics>()
                .0
                .solver_mut()
                .set_linear_velocity(body, Vec2::new(3.0, 0.0))
                .expect("velocity");
            sim.tick();
        }
        velocity(&sim)[0]
    };
    assert!(run(false) > 0.0);
    assert!(run(true) < 0.0);
}
