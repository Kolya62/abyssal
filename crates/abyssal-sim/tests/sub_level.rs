// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine and the level on a hand-written submarine: depth damage
//! timing and ratios, impacts against a level wall, the first-10-seconds
//! rule and the body creation order.
//!
//! Rules: `docs/specs/wall-damage.md` §4.5 (depth damage, submarine
//! impact), §14.7, §14.8; `docs/specs/physics.md` §6.3, §6.7.8;
//! `docs/specs/level-generation.md` §26.

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::Vec2;
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::Physics;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup, RoundRules};
use abyssal_sim::sim::sub_level::{LevelSound, SubDepths};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const STRUCTURES: &str = r#"<prefabs>
  <shell identifier="shell" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell>
</prefabs>"#;

fn prefabs() -> MapPrefabs {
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
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const SHELL: EntityId = EntityId(2);

/// One hull and a 1088-px shell wall under it (crush depth `crush`).
fn world(prefabs: &MapPrefabs, crush: f32) -> World {
    let xml = format!(
        r#"<Submarine name="Deep" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,444,800,888"/>
  <Structure ID="2" name="" identifier="shell" rect="-352,-454,1088,96" MaxHealth="200" CrushDepth="{crush}"/>
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    world
}

/// A level whose parameter height puts world y = 0 at `depth` metres
/// outside a campaign (`level-generation.md` §25: (Hp + 80 000) ÷ 100).
fn level_at(depth: f32) -> LevelInfo {
    LevelInfo {
        width: 200_000.0,
        height: 100_000.0,
        params_height: depth * 100.0 - 80_000.0,
        bottom: -200_000.0,
        initial_depth: None,
    }
}

fn sim_with(
    world: &World,
    prefabs: &MapPrefabs,
    info: LevelInfo,
    bodies: &[LevelBodySpec],
) -> Simulation {
    Simulation::with_level(
        world,
        prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info,
            bodies,
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

fn shell_damage(sim: &Simulation) -> f32 {
    sim.wall(SHELL)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
}

/// §14.8 / §4.5: 500 m past the wall's crush depth → ratio 1, every wall
/// hit (chance 1) with lerp(50, 500, 1) = 500 at its centre, range 100:
/// the centre section becomes a hole at once; the next check comes 5–10 s
/// later.
#[test]
fn depth_damage_hits_every_5_to_10_seconds() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    assert_eq!(sim.world().resource::<SubDepths>().crush[0], 3500.0);
    sim.tick();
    let first = shell_damage(&sim);
    assert!(first > 0.0, "depth damage on the first check");
    let wall = sim.wall(SHELL).unwrap();
    assert!(
        wall.sections.iter().any(|s| s.damage >= 200.0),
        "the centre section is a hole: {:?}",
        wall.sections.iter().map(|s| s.damage).collect::<Vec<_>>()
    );
    let sounds = sim.drain_level_sounds();
    assert!(
        sounds
            .iter()
            .any(|s| matches!(s, LevelSound::Pressure { gain, .. } if (*gain - 3.0).abs() < 1e-4))
    );
    assert!(
        sounds
            .iter()
            .any(|s| matches!(s, LevelSound::WallStrain { structure, .. } if *structure == SHELL))
    );
    // Nothing more for at least 5 s (300 ticks at 60 Hz).
    let timer = sim.world().resource::<SubDepths>().timers[0];
    assert!((5.0..10.0).contains(&timer), "timer {timer}");
    for _ in 0..298 {
        sim.tick();
    }
    assert!(sim.drain_level_sounds().is_empty());
    // The next check comes by 10 s.
    let mut hit = false;
    for _ in 0..302 {
        sim.tick();
        if !sim.drain_level_sounds().is_empty() {
            hit = true;
            break;
        }
    }
    assert!(hit, "a second check within 10 s");
}

/// Not past the cosmetic depth (both crush depths − 500): nothing; and in
/// a session the first 60 s are spared.
#[test]
fn no_depth_damage_above_cosmetic_depth_or_early_in_a_session() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(2900.0), &[]);
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(sim.drain_level_sounds().is_empty());
    // Cosmetic depth but not past crush depth: the pressure sound only.
    let mut sim = sim_with(&w, &prefabs, level_at(3200.0), &[]);
    sim.tick();
    assert_eq!(shell_damage(&sim), 0.0);
    let sounds = sim.drain_level_sounds();
    assert!(
        sounds
            .iter()
            .any(|s| matches!(s, LevelSound::Pressure { .. }))
    );
    assert!(
        !sounds
            .iter()
            .any(|s| matches!(s, LevelSound::WallStrain { .. }))
    );
    // A session's first 60 s.
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    sim.set_round_rules(RoundRules {
        session: true,
        test_mode: false,
    });
    for _ in 0..600 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    // Test mode: never.
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    sim.set_round_rules(RoundRules {
        session: false,
        test_mode: true,
    });
    sim.tick();
    assert_eq!(shell_damage(&sim), 0.0);
}

/// A static level box right of the shell wall's end (x 739).
fn level_box() -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([9.0, -5.0], LEVEL_CELL_TAG);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[-1.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-1.0, 3.0]]),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    spec
}

fn drive_into_the_wall(sim: &mut Simulation, speed: f32, ticks: usize) {
    for _ in 0..ticks {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, Vec2::new(speed, 0.0));
        sim.tick();
    }
}

/// §6.3, §14.7: a sub moving into a level wall at 5 m/s takes an impact of
/// 15 (range 750, damage 45 at the point): its wall near the contact is
/// damaged and a collision sound is queued.
#[test]
fn a_sub_driven_into_a_level_wall_takes_impact_damage() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    // Shallow: no depth damage.
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_box()]);
    assert!(sim.level_bodies()[0].is_some());
    drive_into_the_wall(&mut sim, 5.0, 60);
    let damage = shell_damage(&sim);
    assert!(damage > 0.0, "impact damage on the shell");
    let sounds = sim.drain_level_sounds();
    let collision = sounds.iter().find_map(|s| match s {
        LevelSound::Collision {
            damage,
            range,
            slash,
            structure,
            ..
        } => Some((*damage, *range, *slash, *structure)),
        _ => None,
    });
    let (d, range, slash, structure) = collision.expect("a collision sound");
    assert!(d >= 30.0 && range > 2000.0 && !slash);
    assert_eq!(structure, Some(SHELL));
}

/// §6.7.8: in a session's first 10 s level impacts are dropped.
#[test]
fn level_impacts_wait_for_ten_seconds_of_a_session() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_box()]);
    sim.set_round_rules(RoundRules {
        session: true,
        test_mode: false,
    });
    drive_into_the_wall(&mut sim, 5.0, 60);
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(
        sim.drain_level_sounds()
            .iter()
            .all(|s| !matches!(s, LevelSound::Collision { .. }))
    );
}

/// §26: the level bodies come after the main sub's bodies and before a
/// sub generation loaded after them.
#[test]
fn level_bodies_are_created_in_the_original_order() {
    let prefabs = prefabs();
    let mut w = world(&prefabs, 3500.0);
    // A second copy as a "ruin" loaded after the first level body.
    let xml = r#"<Submarine name="Ruin" gameversion="1.15.40.0">
  <Hull ID="1" rect="-100,100,200,200"/>
</Submarine>"#;
    let doc = Document::parse(xml).expect("ruin");
    w.load_submarine(&doc.root, &prefabs, [20_000.0, 0.0])
        .expect("loads");
    let bodies = [level_box(), level_box()];
    let sim = Simulation::with_level(
        &w,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info: level_at(500.0),
            bodies: &bodies,
            submarine_slots: &[(1, 1)],
            waypoints: &[],
        }),
    );
    let physics = sim.physics();
    let main = physics.submarine_body(0).unwrap();
    let ruin = physics.submarine_body(1).unwrap();
    let l0 = sim.level_bodies()[0].unwrap();
    let l1 = sim.level_bodies()[1].unwrap();
    let order: Vec<_> = physics.solver().bodies().collect();
    let pos = |h| order.iter().position(|&b| b == h).unwrap();
    assert!(pos(main) < pos(l0));
    assert!(pos(l0) < pos(ruin));
    assert!(pos(ruin) < pos(l1));
}
