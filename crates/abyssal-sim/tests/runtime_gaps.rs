// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Gaps made at run time and the unsynced glow-phase draws of every gap
//! (`hull-water.md` §11, `wall-damage.md` §6.4, `gap-particles.md` §1), and
//! repeated explosions on one wall (`wall-damage.md` §4.4: damage adds up).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::{self, MtRandom};
use abyssal_sim::sim::water::{GapState, flow_view};
use abyssal_sim::sim::{EntityIndex, GameId};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const SEED: u32 = 4321;
const SHELL: EntityId = EntityId(2);

fn sim() -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><shell identifier="shell" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell></prefabs>"#,
        )
        .expect("structures"),
    ));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &structures.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Structure,
    }]);
    let xml = r#"<Submarine name="Gaps" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,400,400,400"/>
  <Hull ID="5" rect="0,400,400,400"/>
  <Structure ID="2" name="" identifier="shell" rect="-400,0,800,32"/>
  <Gap ID="3" rect="-8,300,16,100" horizontal="true"/>
  <Gap ID="4" rect="-8,200,16,100" horizontal="true"/>
</Submarine>"#;
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(
        &world,
        &prefabs,
        SimOptions {
            unsynced_seed: SEED,
            ..SimOptions::default()
        },
    )
}

fn gap_entity(sim: &Simulation, section: usize) -> bevy_ecs::entity::Entity {
    sim.wall(SHELL).expect("wall").sections[section]
        .gap
        .expect("gap")
}

#[test]
fn every_gap_draws_its_glow_phase_from_the_unsynced_stream() {
    let mut sim = sim();
    // The loaded gaps took the stream's first draws, in gap order.
    let mut expected = MtRandom::from_u32(SEED);
    let loaded: Vec<f32> = flow_view(sim.world())
        .gaps
        .iter()
        .map(|g| g.glow_phase)
        .collect();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded[0], random::value(&mut expected));
    assert_eq!(loaded[1], random::value(&mut expected));
    // A breach gap made next takes the next draw (nothing else drew).
    assert!(sim.damage_wall_section(SHELL, 1, 200.0, None));
    let phase = sim
        .world()
        .get::<GapState>(gap_entity(&sim, 1))
        .expect("gap")
        .glow_phase;
    assert_eq!(phase, random::value(&mut expected));
}

#[test]
fn breach_gaps_keep_their_freed_id_and_reach_the_particles() {
    let mut sim = sim();
    assert!(sim.damage_wall_section(SHELL, 1, 200.0, None));
    let e = gap_entity(&sim, 1);
    let id = sim.world().get::<GameId>(e).expect("the taken id").0;
    assert_eq!(
        sim.world().resource::<EntityIndex>().get(id),
        None,
        "freed at once: never looked up"
    );
    // The flow view (the particles' input) lists the breach, and its run
    // reaches the emission point while water pours in.
    let mut emitted = false;
    for _ in 0..240 {
        sim.tick();
        let flow = flow_view(sim.world());
        let g = flow.gaps.iter().find(|g| g.id == id).expect("listed");
        assert_eq!(g.links.len(), 1, "room to outside");
        emitted |= g.emission.is_some();
    }
    assert!(emitted, "the breach emits flow particles");
    // Two breaches made in a row share the freed id but not their key.
    assert!(sim.damage_wall_section(SHELL, 4, 200.0, None));
    let flow = flow_view(sim.world());
    let breaches: Vec<_> = flow.gaps.iter().filter(|g| g.links.len() == 1).collect();
    assert_eq!(breaches.len(), 2);
    assert_ne!(breaches[0].creation, breaches[1].creation);
}

#[test]
fn explosions_at_one_spot_add_up() {
    // `wall-damage.md` §4.4: every explosion adds `damage × factor` to each
    // section in range; nothing caps repeated hits below max health.
    let mut sim = sim();
    let at = {
        let r = sim.wall(SHELL).expect("wall").sections[3].rect;
        let o = sim.physics().submarine_world_position(0).expect("sub body");
        [
            o[0] + r.x as f32 + r.w as f32 / 2.0,
            o[1] + r.y as f32 - r.h as f32 / 2.0,
        ]
    };
    let xml = abyssal_content::prefabs::weapons::code_built_explosion(
        500.0, 10.0, 50.0, 20.0, 100.0, 0.0, 50.0,
    );
    let damage = |sim: &Simulation| sim.wall(SHELL).expect("wall").sections[3].damage;
    assert!(sim.explode_at(&xml, at, None));
    let one = damage(&sim);
    assert!(one > 0.0);
    for _ in 0..3 {
        sim.explode_at(&xml, at, None);
    }
    let four = damage(&sim);
    for _ in 0..8 {
        sim.explode_at(&xml, at, None);
    }
    let twelve = damage(&sim);
    assert!((four - 4.0 * one).abs() < 1e-3, "{one} {four}");
    // Section damage is clamped to max health (§5), here 100.
    let max = sim.wall(SHELL).expect("wall").max_health;
    assert_eq!(twelve, (12.0 * one).min(max), "{one} {twelve}");
}
