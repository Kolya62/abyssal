// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the gap update leaves for the client's flow particles:
//! `docs/specs/gap-particles.md` §1 (when emission runs) and §2.1 (the
//! higher and lower surfaces), read through `water::flow_view`.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::water::flow_view;
use abyssal_sim::sim::{EntityOrder, GapState, HullState, STEP};
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

fn sim_of(body: &str) -> Simulation {
    let prefabs = MapPrefabs::default();
    let xml = format!(r#"<Submarine name="Flow" gameversion="1.15.40.0">{body}</Submarine>"#);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn hull(sim: &Simulation, n: usize) -> HullState {
    let order = sim.world().resource::<EntityOrder>();
    sim.world()
        .get::<HullState>(order.hulls[n])
        .expect("hull")
        .clone()
}

fn set_open(sim: &mut Simulation, n: usize, open: f32) {
    let e = sim.world().resource::<EntityOrder>().gaps[n];
    if let Some(mut g) = sim.world_mut().get_mut::<GapState>(e) {
        g.set_open(open);
    }
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn outside_horizontal_breach_writes_the_hull_surface_and_gap_top() {
    // gap-particles.md §13.1: the first run is on tick 8.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Gap ID="2" rect="198,50,4,50" horizontal="true"/>"#,
    );
    set_open(&mut sim, 0, 0.5);
    for _ in 0..7 {
        sim.tick();
        assert_eq!(flow_view(sim.world()).gaps[0].emission, None);
    }
    sim.tick();
    let view = flow_view(sim.world());
    let g = &view.gaps[0];
    let (dt, index) = g.emission.expect("the run reached its end");
    assert!(close(dt, 8.0 * STEP as f32, 1e-6));
    assert_eq!(index, 0);
    assert!(!g.is_room_to_room());
    assert_eq!(g.flow_target, Some(0));
    assert!(
        close(g.flow_force[0], -104.1667, 1e-3),
        "{:?}",
        g.flow_force
    );
    assert_eq!(g.smoothed_force, g.flow_force);
    assert_eq!(g.higher_surface, hull(&sim, 0).surface);
    // Loading recentres the sub, so compare with the loaded rect.
    assert_eq!(g.lower_surface, g.rect.y as f32, "the gap's top");
    // Throttled ticks do not emit.
    sim.tick();
    assert_eq!(flow_view(sim.world()).gaps[0].emission, None);
}

#[test]
fn room_to_room_horizontal_surfaces_and_target() {
    // hull-water.md §7.5 setup, flowing left → right.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100" water="10000"/>
  <Hull ID="2" rect="200,100,200,100"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    // Surfaces change only in the hull update, which ran before the gaps
    // in tick 8; wave heights of the destination do not change in the gap
    // run either (only velocities are set, hull-water.md §7.2 step 8).
    let view = flow_view(sim.world());
    let g = &view.gaps[0];
    assert!(g.emission.is_some());
    assert!(g.is_room_to_room());
    assert_eq!(g.flow_target, Some(1), "the destination");
    let (l, r) = (hull(&sim, 0), hull(&sim, 1));
    assert_eq!(g.higher_surface, l.surface.max(r.surface));
    let last = r.heights.len() - 1;
    assert_eq!(g.lower_surface, r.surface - r.heights[last]);

    // Flowing right → left: the target is the left hull and `lower` uses
    // its last column.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Hull ID="2" rect="200,100,200,100" water="10000"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let view = flow_view(sim.world());
    let g = &view.gaps[0];
    assert_eq!(g.flow_target, Some(0));
    let l = hull(&sim, 0);
    let last = l.heights.len() - 1;
    assert_eq!(g.lower_surface, l.surface - l.heights[last]);
    assert!(g.flow_force[0] < 0.0);
}

#[test]
fn dry_rooms_and_vertical_gaps_keep_the_surfaces() {
    // Both dry: `higher` is written only after the dry return.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Hull ID="2" rect="200,100,200,100"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let g = flow_view(sim.world()).gaps[0].clone();
    assert!(g.emission.is_some(), "the run still reaches its end");
    assert_eq!((g.higher_surface, g.lower_surface), (0.0, 0.0));

    // Vertical room-to-room: never written; the target follows the flow.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,200,200,100" water="5000"/>
  <Hull ID="2" rect="0,100,200,100"/>
  <Gap ID="3" rect="50,105,100,10" horizontal="false"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let g = flow_view(sim.world()).gaps[0].clone();
    assert_eq!((g.higher_surface, g.lower_surface), (0.0, 0.0));
    assert_eq!(g.flow_target, Some(1));
    assert!(close(g.flow_force[1], -200.0, 1e-3));
}

#[test]
fn emitting_runs_are_numbered_in_shuffled_order() {
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Gap ID="2" rect="198,50,4,50" horizontal="true"/>
  <Gap ID="3" rect="-2,50,4,50" horizontal="true"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let view = flow_view(sim.world());
    let mut order: Vec<u32> = view
        .gaps
        .iter()
        .map(|g| g.emission.expect("both run").1)
        .collect();
    order.sort_unstable();
    assert_eq!(order, vec![0, 1]);
    assert_eq!(view.hulls[0].gaps.len(), 2);
    assert_eq!(sim.snapshot().gaps, view.gaps);
}
