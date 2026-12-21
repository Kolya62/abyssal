// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hull decals in the simulation, from hand-written submarines and decal
//! prefabs (`docs/specs/decals.md` §17).

use std::path::PathBuf;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::decals::{DecalFile, DecalPrefabs};
use abyssal_sim::sim::decals::{AddDecal, MAX_DECALS_PER_HULL, explosion_decal};
use abyssal_sim::sim::{EntityOrder, HullFires};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const DECALS: &str = r#"<prefabs>
  <grime texture="g.png" sourcerect="0,0,32,32"/>
  <blood color="102,0,0,255" minscale="1.0" maxscale="1.5" lifetime="6000" fadeouttime="20">
    <sprite texture="a.png" sourcerect="256,128,128,128"/>
  </blood>
  <burnt lifetime="1000000" fadeintime="30" fadeouttime="30" minscale="0.9" maxscale="1.1">
    <sprite texture="burnt.png" sourcerect="0,0,512,512"/>
  </burnt>
  <explosion lifetime="2" fadeouttime="1" minscale="0.9" maxscale="1.1">
    <sprite texture="e.png" sourcerect="0,0,512,512"/>
  </explosion>
</prefabs>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc = Document::parse(DECALS).expect("decals");
    let mut prefabs = MapPrefabs::default();
    prefabs.decals = DecalPrefabs::build(&[DecalFile {
        root: &doc.root,
        priority: 0,
        resolve: &none,
    }]);
    assert!(
        prefabs.decals.errors.is_empty(),
        "{:?}",
        prefabs.decals.errors
    );
    prefabs
}

/// Hull 1 at x −500…500, y −300…300 (centred, so loading keeps it), with
/// two saved decals and an unknown one.
const SUB: &str = r#"<Submarine name="Decals" gameversion="1.15.40.0">
  <Hull ID="1" rect="-500,300,1000,600">
    <decal id="blood" pos="100,-150" scale="0.6" timer="5" alpha="1"/>
    <decal id="modded" pos="1,-1" scale="1" timer="0" alpha="1" />
    <decal id="explosion" pos="500,-300" scale="0.5" timer="1.5" alpha="0.5"/>
  </Hull>
</Submarine>"#;

const HULL: EntityId = EntityId(1);

fn sim() -> Simulation {
    let prefabs = prefabs();
    let doc = Document::parse(SUB).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn count(sim: &Simulation) -> usize {
    sim.hull_decals(HULL).map_or(0, |d| d.list.len())
}

#[test]
fn saved_decals_load_fade_and_save() {
    let mut sim = sim();
    let decals = sim.hull_decals(HULL).expect("decals");
    assert_eq!(decals.list.len(), 2);
    assert_eq!(decals.kept.len(), 1, "unknown kept");
    let d = &decals.list[0];
    assert_eq!((d.center, d.scale, d.timer), ([100.0, -150.0], 0.6, 5.0));
    // Drawn: two decals in hull order.
    assert_eq!(sim.decal_snapshot().len(), 2);
    // The explosion decal (lifetime 2) fades out from 1 s and goes at 2 s;
    // its alpha is half the base alpha 0.5 at timer 1.5.
    let snap = sim.decal_snapshot();
    assert_eq!(snap[1].color[3], 63);
    for _ in 0..31 {
        sim.tick();
    }
    assert_eq!(count(&sim), 1, "removed at the end of its lifetime");
    let saved = sim.save_hull_decals(HULL);
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].attr("id"), Some("blood"));
    assert_eq!(saved[0].attr("pos"), Some("100,-150"));
    let timer: f32 = saved[0]
        .attr("timer")
        .and_then(|t| t.parse().ok())
        .expect("timer");
    assert!((timer - (5.0 + 31.0 / 60.0)).abs() < 1e-3, "{timer}");
    assert_eq!(saved[1].attr("id"), Some("modded"));
}

#[test]
fn explosions_add_decals_in_their_hull() {
    let mut sim = sim();
    explosion_decal(sim.world_mut(), [0.0, 0.0], "explosion", 0.5);
    assert_eq!(count(&sim), 3);
    let d = sim.hull_decals(HULL).expect("decals").list[2].clone();
    assert!((0.45..=0.55).contains(&d.scale), "{}", d.scale);
    explosion_decal(sim.world_mut(), [0.0, 0.0], "explosion", 0.0);
    explosion_decal(sim.world_mut(), [0.0, 0.0], " ", 1.0);
    explosion_decal(sim.world_mut(), [5000.0, 0.0], "explosion", 1.0);
    explosion_decal(sim.world_mut(), [0.0, 0.0], "nosuch", 1.0);
    assert_eq!(count(&sim), 3, "size 0, no id, no hull, unknown prefab");
    // The limit: ten in all.
    for _ in 0..20 {
        sim.add_decal("blood", Some(HULL), &AddDecal::at([0.0, 0.0], 1.0));
    }
    assert_eq!(count(&sim), MAX_DECALS_PER_HULL);
}

#[test]
fn cleanhulls_fades_everything_cleanable() {
    let mut sim = sim();
    sim.clean_all_hulls();
    let decals = sim.hull_decals(HULL).expect("decals");
    assert!(decals.list.iter().all(|d| d.base_alpha == 0.0 && d.cleaned));
    sim.tick();
    assert_eq!(count(&sim), 0);
}

#[test]
fn a_wide_fire_leaves_burn_decals_that_fade_in() {
    let mut sim = sim();
    sim.clean_all_hulls();
    sim.tick();
    let fire = sim
        .start_fire([0.0, -250.0], Some([300.0, 40.0]))
        .expect("fire");
    let _ = fire;
    sim.tick();
    let decals = sim.hull_decals(HULL).expect("decals");
    assert_eq!(decals.list.len(), 1, "one burn decal");
    let id = decals.list[0].id;
    let fires = {
        let order = sim.world().resource::<EntityOrder>();
        sim.world()
            .get::<HullFires>(order.hulls[0])
            .expect("fires")
            .clone()
    };
    assert_eq!(fires.real[0].decals.len(), 1);
    assert_eq!(fires.real[0].decals[0].id, id);
    // The fire keeps refreshing: the timer never passes the fade-in time.
    for _ in 0..60 * 40 {
        sim.tick();
        if fires_left(&sim) == 0 {
            break;
        }
    }
    let d = &sim.hull_decals(HULL).expect("decals").list[0];
    assert!(d.timer <= 30.0 + 1.0 / 30.0, "{}", d.timer);
}

fn fires_left(sim: &Simulation) -> usize {
    let order = sim.world().resource::<EntityOrder>();
    sim.world()
        .get::<HullFires>(order.hulls[0])
        .map_or(0, |f| f.real.len())
}
