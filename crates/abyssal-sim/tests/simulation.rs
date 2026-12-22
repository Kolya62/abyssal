// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ECS simulation built from a hand-written submarine (ADR 0013).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::{DoorState, EntityOrder, GameId, GapState, HullState, STEP};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="box"><Sprite texture="b.png" sourcerect="0,0,20,20"/><Body width="20" height="20" density="10"/></Item>
  <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,10,80"/><Door><Sprite texture="d.png" sourcerect="0,0,20,100"/></Door></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// Two 200 × 200 hulls side by side (x −200…0 and 0…200, y −100…100)
/// joined by a horizontal gap in the shared wall, plus a loose box.
fn sub_xml(left_water: f32, right_water: f32) -> String {
    format!(
        r#"<Submarine name="Fixture" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,200,200" water="{left_water}"/>
  <Hull ID="2" rect="0,100,200,200" water="{right_water}"/>
  <Gap ID="3" rect="-8,0,16,100" horizontal="true"/>
  <Structure ID="4" name="" identifier="wall" rect="-216,-100,432,32"/>
  <Item ID="5" name="" identifier="box" rect="-110,50,20,20"/>
</Submarine>"#
    )
}

fn build(left: f32, right: f32) -> Simulation {
    let prefabs = prefabs();
    let doc = Document::parse(&sub_xml(left, right)).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn ids(sim: &Simulation, list: &[bevy_ecs::entity::Entity]) -> Vec<EntityId> {
    list.iter()
        .map(|&e| sim.world().get::<GameId>(e).expect("id").0)
        .collect()
}

#[test]
fn entities_keep_the_original_list_order() {
    let sim = build(0.0, 0.0);
    let order = sim.world().resource::<EntityOrder>();
    let hulls = ids(&sim, &order.hulls);
    let gaps = ids(&sim, &order.gaps);
    assert_eq!(hulls.len(), 2);
    assert!(hulls[0] < hulls[1]);
    assert_eq!(gaps.len(), 1);
    assert_eq!(order.items.len(), 1);
    assert_eq!(order.structures.len(), 1);
    let h = sim.world().get::<HullState>(order.hulls[0]).expect("hull");
    assert_eq!(h.volume(), 40_000.0);
    assert_eq!(h.oxygen, 40_000.0, "absent oxygen = full room");
    assert!(sim.world().get::<GapState>(order.gaps[0]).is_some());
}

#[test]
fn ticks_step_physics_once_each() {
    let mut sim = build(0.0, 0.0);
    assert_eq!(sim.advance(STEP * 3.5), 3);
    assert_eq!(sim.ticks(), 3);
    assert_eq!(sim.physics().ticks(), 3);
    assert_eq!(sim.snapshot().tick, 3);
    assert_eq!(sim.snapshot().hulls.len(), 2);
}

/// A simulation of hand-written entities (hull-water.md §16 fixtures).
fn sim_of(body: &str) -> Simulation {
    let prefabs = prefabs();
    let xml = format!(r#"<Submarine name="Water" gameversion="1.15.40.0">{body}</Submarine>"#);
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

fn gap(sim: &Simulation, n: usize) -> GapState {
    let order = sim.world().resource::<EntityOrder>();
    sim.world()
        .get::<GapState>(order.gaps[n])
        .expect("gap")
        .clone()
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// `hull-water.md` §4.6, §4.7 (audit G4): two holes in the same place let in
/// as much as one, also after the one that gave way opens wider.
#[test]
fn overlapping_holes_look_again_when_one_changes() {
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Gap ID="3" rect="-5,100,10,100" horizontal="true"/>
  <Gap ID="4" rect="-5,100,10,100" horizontal="true"/>"#,
    );
    let set = |sim: &mut Simulation, n: usize, open: f32| {
        let e = sim.world().resource::<EntityOrder>().gaps[n];
        let mut g = sim.world_mut().get_mut::<GapState>(e).expect("gap");
        g.set_open(open);
    };
    set(&mut sim, 0, 0.5);
    set(&mut sim, 1, 0.5);
    for _ in 0..16 {
        sim.tick();
    }
    // Equally open: the older one stays whole.
    assert_eq!((gap(&sim, 0).overlap, gap(&sim, 1).overlap), (0.0, 0.5));
    set(&mut sim, 1, 1.0);
    for _ in 0..16 {
        sim.tick();
    }
    assert_eq!((gap(&sim, 0).overlap, gap(&sim, 1).overlap), (1.0, 0.0));
}

#[test]
fn horizontal_room_to_room_example() {
    // §7.5.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100" water="10000"/>
  <Hull ID="2" rect="200,100,200,100"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>"#,
    );
    let g = gap(&sim, 0);
    assert_eq!(g.links.len(), 2);
    for _ in 0..7 {
        sim.tick();
    }
    assert_eq!(hull(&sim, 0).water, 10_000.0, "the gap waits 8 ticks");
    sim.tick();
    let (l, r) = (hull(&sim, 0), hull(&sim, 1));
    assert!(close(l.water, 8000.0, 0.05), "{}", l.water);
    assert!(close(r.water, 2000.0, 0.05), "{}", r.water);
    assert!(r.update);
    let g = gap(&sim, 0);
    assert!(close(g.flow_force[0], 250.0, 0.01), "{:?}", g.flow_force);
    assert_eq!(g.smoothed_force, g.flow_force);
    assert!(close(g.opened_timer, 1.0 - 8.0 / 60.0, 1e-5));
    // §7.5 step 8: velocities from the surfaces and the edge heights at that
    // moment. The edge heights are not 0: wave coupling across the gap
    // (§3 step 10.2) has run since tick 1, both surfaces being inside the
    // gap's extent.
    let last = l.velocities.len() - 1;
    let avg = (l.surface + r.surface) / 2.0;
    let vl = (avg - (l.surface + l.heights[last])) * 0.1;
    let vr = (avg - (r.surface + r.heights[0])) * 0.1;
    assert!(l.heights[last] != 0.0);
    assert!(close(l.velocities[last], vl, 1e-4));
    assert!(close(l.velocities[last - 1], vl, 1e-4));
    assert!(close(r.velocities[0], vr, 1e-4));
    assert!(close(r.velocities[1], vr, 1e-4));
    sim.tick();
    let (l, r) = (hull(&sim, 0), hull(&sim, 1));
    assert!(close(l.water, 7850.0, 0.05), "{}", l.water);
    assert!(close(r.water, 2150.0, 0.05));
    let g = gap(&sim, 0);
    assert!(close(g.flow_force[0], 150.0, 0.01));
    assert!(close(g.smoothed_force[0], 241.6667, 0.01));
    sim.tick();
    assert!(close(hull(&sim, 1).water, 2292.5, 0.05));
}

#[test]
fn vertical_room_to_room_example() {
    // §7.6: the upper room drains completely.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,200,200,100" water="5000"/>
  <Hull ID="2" rect="0,100,200,100"/>
  <Gap ID="3" rect="50,105,100,10" horizontal="false"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let (u, d) = (hull(&sim, 0), hull(&sim, 1));
    assert!(close(u.water, 1666.667, 0.05), "{}", u.water);
    assert!(close(d.water, 3333.333, 0.05));
    assert_eq!(gap(&sim, 0).flow_force[1], -200.0);
    for _ in 0..6 {
        sim.tick();
    }
    let (u, d) = (hull(&sim, 0), hull(&sim, 1));
    assert_eq!(u.water, 0.0);
    assert!(close(d.water, 5000.0, 0.05));
}

#[test]
fn room_to_outside_example() {
    // §8.6: a half-open breach in the right wall.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Gap ID="2" rect="198,50,4,50" horizontal="true"/>"#,
    );
    let e = sim.world().resource::<EntityOrder>().gaps[0];
    sim.world_mut()
        .get_mut::<GapState>(e)
        .expect("gap")
        .set_open(0.5);
    assert_eq!(gap(&sim, 0).links.len(), 1);
    for _ in 0..8 {
        sim.tick();
    }
    let h = hull(&sim, 0);
    assert!(close(h.water, 833.333, 0.01), "{}", h.water);
    let g = gap(&sim, 0);
    assert!(
        close(g.flow_force[0], -104.1667, 0.01),
        "{:?}",
        g.flow_force
    );
    assert!(close(h.velocities[7], 1.736, 1e-3), "{:?}", h.velocities);
    assert!(close(h.velocities[6], 1.736, 1e-3));
    assert_eq!(h.lethal, 0.0);
    // Interval 4 afterwards: 416.67 per run.
    for _ in 0..4 {
        sim.tick();
    }
    assert!(close(hull(&sim, 0).water, 1250.0, 0.05));
}

#[test]
fn outside_water_fills_and_builds_lethal_pressure() {
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Gap ID="2" rect="198,50,4,50" horizontal="true"/>"#,
    );
    let e = sim.world().resource::<EntityOrder>().gaps[0];
    sim.world_mut()
        .get_mut::<GapState>(e)
        .expect("gap")
        .set_open(0.5);
    // 3.2 s to the volume, then lethal pressure rises 3.75/s.
    for _ in 0..(60 * 10) {
        sim.tick();
    }
    let h = hull(&sim, 0);
    assert!(close(h.water, 21_000.0, 0.5), "{}", h.water);
    assert!(h.lethal > 10.0 && h.lethal < 40.0, "{}", h.lethal);
}

#[test]
fn oxygen_example() {
    // §6: share 10 000, limited to 30 000 × 8/60 = 4000.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100"/>
  <Hull ID="2" rect="200,100,200,100" oxygen="0"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>"#,
    );
    for _ in 0..8 {
        sim.tick();
    }
    let (a, b) = (hull(&sim, 0), hull(&sim, 1));
    assert!(close(a.oxygen, 15_999.96, 0.01), "{}", a.oxygen);
    assert!(close(b.oxygen, 4000.0, 0.01), "{}", b.oxygen);
}

#[test]
fn a_dry_sub_stays_dry() {
    let mut sim = build(0.0, 0.0);
    for _ in 0..120 {
        sim.tick();
    }
    assert!(sim.snapshot().hulls.iter().all(|h| h.water == 0.0));
}

#[test]
fn a_closed_door_holds_water_until_it_opens() {
    // doors.md §3.4, §4.3, §4.5: the door drives its gap every tick.
    let mut sim = sim_of(
        r#"<Hull ID="1" rect="0,100,200,100" water="10000"/>
  <Hull ID="2" rect="200,100,200,100"/>
  <Gap ID="3" rect="195,100,10,100" horizontal="true"/>
  <Item ID="4" name="" identifier="door" rect="190,100,20,100" linked="3"><Door IsOpen="False"/></Item>"#,
    );
    assert_eq!(gap(&sim, 0).open, 0.0);
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(hull(&sim, 1).water, 0.0, "closed door, no flow");
    let order = sim.world().resource::<EntityOrder>();
    let door = order.items[0];
    let id = sim.world().get::<GameId>(door).expect("id").0;
    assert_eq!(sim.physics().door_body_enabled(id), Some(true));
    // Toggle at the door's centre (world = local here: the sub is at 0,0
    // after recentring, so use the door rect from the simulation).
    let rect = sim
        .world()
        .get::<abyssal_sim::sim::LocalRect>(door)
        .expect("rect")
        .0;
    let c = rect.center();
    assert_eq!(sim.toggle_door_at(c, 0.0), Some(true));
    for _ in 0..19 {
        sim.tick();
    }
    let d = sim.world().get::<DoorState>(door).expect("door").clone();
    assert!(d.amount < 1.0 && d.amount > 0.9, "{}", d.amount);
    assert_eq!(sim.physics().door_body_enabled(id), Some(true));
    sim.tick();
    let d = sim.world().get::<DoorState>(door).expect("door").clone();
    assert_eq!(d.amount, 1.0, "20 ticks at speed 3");
    assert_eq!(sim.physics().door_body_enabled(id), Some(false));
    assert_eq!(gap(&sim, 0).open, 1.0);
    for _ in 0..60 {
        sim.tick();
    }
    assert!(hull(&sim, 1).water > 1000.0, "water flows once open");
    // Closing: the body stays off until the amount reaches 0.
    assert_eq!(sim.toggle_door_at(c, 0.0), Some(false));
    for _ in 0..19 {
        sim.tick();
    }
    assert_eq!(sim.physics().door_body_enabled(id), Some(false));
    sim.tick();
    assert_eq!(sim.physics().door_body_enabled(id), Some(true));
    assert_eq!(gap(&sim, 0).open, 0.0);
}
