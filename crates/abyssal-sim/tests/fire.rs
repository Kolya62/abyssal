// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fires in the ECS simulation, from hand-written submarines
//! (`docs/specs/fire.md` §19).

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::{EntityOrder, FireReach, FireSnapshot, GapState, HullFires, HullState};
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

fn sim_of(body: &str) -> Simulation {
    let prefabs = MapPrefabs::default();
    let xml = format!(r#"<Submarine name="Fire" gameversion="1.15.40.0">{body}</Submarine>"#);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// Hulls A (x −400…0) and B (x 10…410), y −100…100, joined by an open
/// door gap x 0…10 (centred, so the load does not move them).
const TWO_ROOMS: &str = r#"<Hull ID="1" rect="-400,100,400,200"/>
  <Hull ID="2" rect="10,100,400,200"/>
  <Gap ID="3" rect="0,50,10,150" horizontal="true"/>"#;

fn fires(sim: &Simulation, hull: usize) -> HullFires {
    let order = sim.world().resource::<EntityOrder>();
    sim.world()
        .get::<HullFires>(order.hulls[hull])
        .expect("fires")
        .clone()
}

fn refill_oxygen(sim: &mut Simulation) {
    let hulls = sim.world().resource::<EntityOrder>().hulls.clone();
    for e in hulls {
        if let Some(mut h) = sim.world_mut().get_mut::<HullState>(e) {
            let v = h.volume();
            h.set_oxygen(v);
        }
    }
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn creation_rules() {
    let mut sim = sim_of(TWO_ROOMS);
    let id = sim.start_fire([-200.0, -50.0], None).expect("dry room");
    let snapshot = sim.snapshot();
    let hull_a = snapshot.hulls[0].id;
    assert_eq!(
        snapshot.fires,
        vec![FireSnapshot {
            id,
            hull: hull_a,
            position: [-195.0, -55.0],
            size: [10.0, 10.0],
            fake: false,
        }]
    );
    assert_eq!(sim.start_fire([1000.0, 0.0], None), None, "no hull");
    // The 17th real fire of a hull is refused.
    for i in 1..16 {
        assert!(
            sim.start_fire([-390.0 + 20.0 * i as f32, 0.0], None)
                .is_some()
        );
    }
    assert_eq!(fires(&sim, 0).real.len(), 16);
    assert_eq!(sim.start_fire([-100.0, 0.0], None), None);
    // Fake fires have no cap.
    for _ in 0..20 {
        assert!(sim.start_fake_fire([100.0, 0.0], None).is_some());
    }
    assert_eq!(fires(&sim, 1).fake.len(), 20);
    // Status-effect size: centred on the creation point + 10.
    let mut sim = sim_of(TWO_ROOMS);
    sim.start_fire([100.0, 0.0], Some([400.0, 10.0]))
        .expect("fire");
    let f = &sim.snapshot().fires[0];
    assert_eq!(
        (f.position[0], f.size[0]),
        (10.0, 400.0),
        "clamped at the walls"
    );
}

#[test]
fn no_fire_under_water() {
    // Depth 50: surface at y = −50.
    let mut sim = sim_of(r#"<Hull ID="1" rect="-200,100,400,200" water="20000"/>"#);
    assert_eq!(sim.start_fire([0.0, -60.0], None), None);
    assert!(
        sim.start_fire([0.0, -50.0], None).is_some(),
        "at the water line"
    );
}

#[test]
fn psychosis_fires_need_psychosis() {
    let mut sim = sim_of(TWO_ROOMS);
    sim.start_fake_fire([100.0, 0.0], None).expect("fire");
    sim.set_local_psychosis(10.0);
    sim.tick();
    let f = fires(&sim, 1);
    assert_eq!(f.fake.len(), 1);
    assert_eq!(f.fake[0].size[0], 10.0 + 20.0 / 60.0);
    assert_eq!(f.fake[0].position[0], 105.0, "no drift");
    sim.set_local_psychosis(0.0);
    sim.tick();
    assert!(fires(&sim, 1).fake.is_empty());
    // Fake floods put them out.
    sim.set_local_psychosis(10.0);
    sim.start_fake_fire([100.0, 0.0], None).expect("fire");
    for _ in 0..13 {
        sim.extinguish_fake_fires(50.0);
    }
    assert!(fires(&sim, 1).fake.is_empty());
}

#[test]
fn a_sealed_room_burns_out() {
    // §18.1 through the whole hull update (with oxygen deterioration).
    let mut sim = sim_of(r#"<Hull ID="1" rect="-500,100,1000,200"/>"#);
    sim.start_fire([0.0, 0.0], None).expect("fire");
    let mut gone = None;
    for t in 1..=3000 {
        sim.tick();
        if sim.snapshot().fires.is_empty() {
            gone = Some(t);
            break;
        }
    }
    let t = gone.expect("burnt out");
    assert!((2240..=2250).contains(&t), "{t}");
    assert_eq!(sim.snapshot().hulls[0].oxygen, 0.0);
}

#[test]
fn spreading_into_a_later_hull_burns_in_the_same_tick() {
    let mut sim = sim_of(TWO_ROOMS);
    // Right edge at A's wall: touches the door gap.
    sim.start_fire([-15.0, -50.0], None).expect("fire");
    let mut spread = None;
    for t in 1..=6000u32 {
        refill_oxygen(&mut sim);
        sim.tick();
        if !fires(&sim, 1).real.is_empty() {
            spread = Some(t);
            break;
        }
    }
    let t = spread.expect("spreads within 20 checks");
    assert_eq!(t % 300, 1, "checks run on the first update, then every 5 s");
    let f = &fires(&sim, 1).real[0];
    // Spawn point B left + 20 = 30 at the gap's mid-height −25, then +5/−5,
    // then one update.
    assert!(
        close(f.position[0], 35.0 - 10.0 / 60.0, 1e-4),
        "{:?}",
        f.position
    );
    assert_eq!(f.position[1], -30.0);
    assert!(close(f.size[0], 10.0 + 20.0 / 60.0, 1e-5));
    assert_eq!(f.spread_timer, 5.0);
}

#[test]
fn spreading_into_an_earlier_hull_waits_a_tick() {
    let mut sim = sim_of(TWO_ROOMS);
    sim.start_fire([10.0, -50.0], None).expect("fire");
    let mut spread = None;
    for t in 1..=9000u32 {
        refill_oxygen(&mut sim);
        sim.tick();
        if !fires(&sim, 0).real.is_empty() {
            spread = Some(t);
            break;
        }
    }
    let t = spread.expect("spreads");
    assert_eq!(t % 300, 1);
    let f = &fires(&sim, 0).real[0];
    assert_eq!(
        f.position,
        [-15.0, -30.0],
        "A right − 20, gap mid-height, +5/−5"
    );
    assert_eq!(f.size, [10.0, 10.0], "not updated yet");
    assert_eq!(f.spread_timer, 0.0);
}

#[test]
fn a_closed_door_stops_spreading() {
    let mut sim = sim_of(TWO_ROOMS);
    // Gaps load open; a closed door writes 0.
    let gap = sim.world().resource::<EntityOrder>().gaps[0];
    sim.world_mut()
        .get_mut::<GapState>(gap)
        .expect("gap")
        .set_open(0.0);
    sim.start_fire([-15.0, -50.0], None).expect("fire");
    for _ in 0..3000 {
        refill_oxygen(&mut sim);
        sim.tick();
    }
    assert!(fires(&sim, 1).real.is_empty());
    assert_eq!(fires(&sim, 0).real.len(), 1);
}

#[test]
fn extinguisher_hits_fires_in_its_box() {
    let mut sim = sim_of(TWO_ROOMS);
    sim.start_fire([-200.0, -50.0], None).expect("fire");
    // Span [−195, −185]: 100 px margin on both sides.
    assert_eq!(sim.extinguish_at(&[[-296.0, -60.0]], None, 60.0), 0);
    assert_eq!(
        sim.extinguish_at(&[[-295.0, -60.0], [-290.0, -60.0]], None, 60.0),
        1,
        "each fire once"
    );
    let f = &fires(&sim, 0).real[0];
    assert_eq!(f.size[0], 9.0);
    assert_eq!(f.position[0], -194.5);
    for _ in 0..9 {
        sim.extinguish_at(&[[-190.0, -60.0]], None, 60.0);
    }
    assert!(fires(&sim, 0).real.is_empty(), "removed under 1 px");
}

#[test]
fn damage_areas_are_published_each_tick() {
    let mut sim = sim_of(TWO_ROOMS);
    sim.start_fire([-200.0, -50.0], None).expect("fire");
    sim.tick();
    let areas = sim.fire_damage();
    assert_eq!(areas.len(), 2);
    assert!(matches!(areas[0].reach, FireReach::Characters { .. }));
    assert_eq!(areas[1].reach, FireReach::Items);
    assert_eq!(areas[0].origin, [-195.0, -55.0]);
}
