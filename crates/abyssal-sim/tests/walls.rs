// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wall damage, breach gaps and holes on hand-written submarines
//! (`docs/specs/wall-damage.md` §14 worked examples, §16 test plan).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::physics::category;
use abyssal_sim::sim::walls::{BreachGap, Ids, WallConfig};
use abyssal_sim::sim::{
    DamageFlags, EntityOrder, GapState, HullState, RangedDamage, WallAttack, WallEvent,
};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const STRUCTURES: &str = r#"<prefabs>
  <shell identifier="shell" body="true" resizehorizontal="true" bodyheight="72" bodyoffset="0,-12" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell>
  <inwall identifier="inwall" body="true" resizevertical="true" health="75"><Sprite texture="w.png" sourcerect="0,0,16,16"/></inwall>
  <ice identifier="ice" body="true" resizehorizontal="true" health="350" minhealth="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></ice>
  <glass identifier="glass" body="true" resizehorizontal="true" indestructible="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></glass>
  <deck identifier="deck" body="true" platform="true" resizehorizontal="true"><Sprite texture="w.png" sourcerect="0,0,16,16"/></deck>
  <piece identifier="piece" body="true" bodywidth="80" bodyheight="32"><Sprite texture="w.png" sourcerect="0,0,16,16"/></piece>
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

/// One hull centred on the origin (no recentring shift) above the §14.1
/// shell wall, plus whatever `extra` adds.
fn sim_of(extra: &str) -> (Simulation, World) {
    let prefabs = prefabs();
    let xml = format!(
        r#"<Submarine name="Walls" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,444,800,888"/>
  <Structure ID="2" name="" identifier="shell" rect="-352,-454,1091,96" flippedy="true" MaxHealth="200"/>
  {extra}
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    (sim, world)
}

const SHELL: EntityId = EntityId(2);

fn gap_of(sim: &Simulation, id: EntityId, section: usize) -> Option<GapState> {
    let g = sim.wall(id)?.sections.get(section)?.gap?;
    sim.world().get::<GapState>(g).cloned()
}

fn breaches(events: &[WallEvent]) -> Vec<&abyssal_sim::sim::BreachEffect> {
    events
        .iter()
        .filter_map(|e| match e {
            WallEvent::Breach(b) => Some(b),
            _ => None,
        })
        .collect()
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn hammerhead_bites_breach_and_hole_a_shell() {
    // §14.1.
    let (mut sim, _) = sim_of("");
    let wall = sim.wall(SHELL).expect("wall");
    assert_eq!(wall.sections.len(), 12);
    assert!(wall.sections.iter().all(|s| !s.no_body && s.gap.is_none()));
    let bite = WallAttack {
        structure_damage: 90.0,
        damage_range: 150.0,
        create_wall_damage_projectiles: false,
    };
    let applied = sim.attack_wall(SHELL, [-16.0, -502.0], &bite, Some(EntityId(99)));
    assert_eq!(applied, 90.0);
    let wall = sim.wall(SHELL).expect("wall");
    let damage: Vec<f32> = wall.sections.iter().map(|s| s.damage).collect();
    assert_eq!(&damage[..7], &[0.0, 90.0, 90.0, 90.0, 90.0, 90.0, 0.0]);
    assert!(wall.has_damage);
    let gap = gap_of(&sim, SHELL, 3).expect("gap");
    assert_eq!(
        (gap.rect.x, gap.rect.y, gap.rect.w, gap.rect.h),
        (-74, -444, 116, 92)
    );
    assert!(!gap.horizontal);
    assert!(close(gap.open, 0.204_166_7, 1e-5));
    assert_eq!(gap.links.len(), 1, "room-to-outside");
    let order = sim.world().resource::<EntityOrder>();
    let hull = sim.world().get::<HullState>(order.hulls[0]).expect("hull");
    assert_eq!(hull.gaps.len(), 5);
    assert_eq!(order.gaps.len(), 5);
    let events = sim.drain_wall_events();
    assert!(breaches(&events).is_empty(), "jump 0.204 ≤ 0.25");
    let changed = events
        .iter()
        .filter(|e| matches!(e, WallEvent::DamageChanged { .. }))
        .count();
    let network = events
        .iter()
        .filter(|e| matches!(e, WallEvent::NetworkState { .. }))
        .count();
    let logs = events
        .iter()
        .filter(|e| matches!(e, WallEvent::Breached { inner: false, .. }))
        .count();
    assert_eq!(
        (changed, network, logs),
        (5, 5, 1),
        "log only for the first"
    );

    // Second bite: one breach effect (section 1), the others are cancelled
    // by section 1's open gap 96 px away.
    sim.attack_wall(SHELL, [-16.0, -502.0], &bite, Some(EntityId(99)));
    let events = sim.drain_wall_events();
    let b = breaches(&events);
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].section, 1);
    assert!(close(b[0].strength, 0.616_666_7, 1e-5));
    assert!(close(b[0].range, 308.333_3, 1e-2));
    assert!(close(b[0].stun, 0.616_666_7, 1e-5));
    assert_eq!(b[0].attacker, Some(EntityId(99)));
    assert_eq!(b[0].projectile_angle, None);

    // Third bite: holes in sections 1–5, runs {0} and {6…11} plus the
    // RepairableWall body.
    sim.attack_wall(SHELL, [-16.0, -502.0], &bite, None);
    let wall = sim.wall(SHELL).expect("wall");
    assert!((1..=5).all(|i| wall.is_hole(i)) && !wall.is_hole(0) && !wall.all_holes());
    assert!(close(gap_of(&sim, SHELL, 1).expect("gap").open, 0.75, 1e-6));
    assert!(breaches(&sim.drain_wall_events()).is_empty());
    let physics = sim.physics();
    let bodies = physics.wall_bodies(SHELL);
    assert_eq!(bodies.len(), 3);
    let solver = physics.solver();
    let categories: Vec<u32> = bodies
        .iter()
        .map(|&b| {
            let body = solver.body(b).expect("body");
            let f = solver.fixture(body.fixtures()[0]).expect("fixture");
            f.filter().categories
        })
        .collect();
    assert_eq!(
        categories,
        vec![category::WALL, category::WALL, category::REPAIRABLE_WALL]
    );
    let h = physics.hidden_position(0).expect("hidden");
    let p = solver.body(bodies[0]).expect("body").position();
    assert!(close(p.x * 100.0 - h[0], -303.5, 0.05), "{p:?}");
    assert!(close(p.y * 100.0 - h[1], -490.0, 0.05), "{p:?}");
    assert_eq!(physics.body(SHELL), Some(bodies[0]));

    // Repairing everything removes every gap and the extra bodies.
    sim.fix_all_walls();
    let wall = sim.wall(SHELL).expect("wall");
    assert!(
        wall.sections
            .iter()
            .all(|s| s.damage == 0.0 && s.gap.is_none())
    );
    assert!(!wall.has_damage);
    let order = sim.world().resource::<EntityOrder>();
    assert!(order.gaps.is_empty());
    let hull = sim.world().get::<HullState>(order.hulls[0]).expect("hull");
    assert!(hull.gaps.is_empty());
    assert_eq!(sim.physics().wall_bodies(SHELL).len(), 1);
    assert!(sim.snapshot().walls.is_empty());
}

#[test]
fn breach_gaps_let_water_in_and_free_their_ids() {
    let (mut sim, world) = sim_of("");
    let before = sim.world().resource::<Ids>().0.len();
    assert_eq!(before, world.ids.len());
    assert!(sim.damage_wall_section(SHELL, 3, 200.0, None));
    assert_eq!(sim.world().resource::<Ids>().0.len(), before);
    let gap = sim.wall(SHELL).expect("wall").sections[3].gap.expect("gap");
    assert!(sim.world().get::<BreachGap>(gap).is_some());
    // It keeps the id it took and freed (`submarine-format.md` §4.4), outside
    // the id index: never looked up by id.
    let id = sim
        .world()
        .get::<abyssal_sim::sim::GameId>(gap)
        .expect("taken id")
        .0;
    assert!(
        sim.world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(id)
            .is_none(),
        "never looked up by id"
    );
    for _ in 0..120 {
        sim.tick();
    }
    let water = sim.snapshot().hulls[0].water;
    assert!(water > 0.0 && water.is_finite(), "{water}");
}

#[test]
fn leak_threshold_and_open_curve_boundaries() {
    let (mut sim, _) = sim_of("");
    // Exactly 10 %: a gap with open 0.
    sim.set_wall_damage(SHELL, 0, 20.0, None, DamageFlags::default());
    let gap = gap_of(&sim, SHELL, 0).expect("gap at the threshold");
    assert_eq!(gap.open, 0.0);
    // Just below: no gap.
    sim.set_wall_damage(SHELL, 1, 19.99, None, DamageFlags::default());
    assert!(gap_of(&sim, SHELL, 1).is_none());
    // Repair below the threshold removes the gap.
    sim.set_wall_damage(SHELL, 0, 19.0, None, DamageFlags::default());
    assert!(gap_of(&sim, SHELL, 0).is_none());
    assert!(sim.world().resource::<EntityOrder>().gaps.is_empty());
    // NaN and infinity are ignored; negative clamps to 0 (no change).
    sim.drain_wall_events();
    sim.set_wall_damage(SHELL, 2, f32::NAN, None, DamageFlags::default());
    sim.set_wall_damage(SHELL, 2, f32::INFINITY, None, DamageFlags::default());
    sim.damage_wall_section(SHELL, 2, -50.0, None);
    assert_eq!(sim.wall(SHELL).expect("wall").sections[2].damage, 0.0);
    assert!(sim.drain_wall_events().is_empty(), "no diff, no event");
    // Above max health clamps to max health: a hole.
    sim.damage_wall_section(SHELL, 2, 1000.0, None);
    let wall = sim.wall(SHELL).expect("wall");
    assert_eq!(wall.sections[2].damage, 200.0);
    assert!(wall.is_hole(2));
}

#[test]
fn min_health_caps_damage() {
    let (mut sim, _) = sim_of(
        r#"<Structure ID="3" name="" identifier="ice" rect="-300,400,192,32" MaxHealth="350"/>"#,
    );
    sim.damage_wall_section(EntityId(3), 0, 1000.0, None);
    let wall = sim.wall(EntityId(3)).expect("wall");
    assert_eq!(wall.sections[0].damage, 150.0);
    assert!(!wall.is_hole(0));
    assert_eq!(sim.physics().wall_bodies(EntityId(3)).len(), 1);
}

#[test]
fn indestructible_platform_and_god_mode() {
    let (mut sim, _) = sim_of(
        r#"<Structure ID="3" name="" identifier="glass" rect="-300,400,192,32"/>
  <Structure ID="4" name="" identifier="deck" rect="-300,300,192,32"/>
  <Structure ID="5" name="" identifier="glass" rect="-300,200,192,32" Indestructible="false"/>"#,
    );
    // Indestructible (prefab fallback): AddDamage is refused, SetDamage is not.
    sim.damage_wall_section(EntityId(3), 0, 50.0, None);
    assert_eq!(sim.wall(EntityId(3)).expect("wall").sections[0].damage, 0.0);
    sim.set_wall_damage(EntityId(3), 0, 50.0, None, DamageFlags::default());
    assert_eq!(
        sim.wall(EntityId(3)).expect("wall").sections[0].damage,
        50.0
    );
    assert!(gap_of(&sim, EntityId(3), 0).is_some());
    // The instance attribute wins over the prefab.
    sim.damage_wall_section(EntityId(5), 0, 50.0, None);
    assert_eq!(
        sim.wall(EntityId(5)).expect("wall").sections[0].damage,
        50.0
    );
    // Platforms never take damage through AddDamage.
    sim.damage_wall_section(EntityId(4), 0, 50.0, None);
    assert_eq!(sim.wall(EntityId(4)).expect("wall").sections[0].damage, 0.0);
    // God mode blocks attacks and SetDamage (also repairs).
    sim.set_god_mode(0, true);
    sim.damage_wall_section(SHELL, 0, 50.0, None);
    sim.set_wall_damage(EntityId(3), 0, 0.0, None, DamageFlags::default());
    let bite = WallAttack {
        structure_damage: 90.0,
        damage_range: 150.0,
        create_wall_damage_projectiles: false,
    };
    assert_eq!(sim.attack_wall(SHELL, [-16.0, -502.0], &bite, None), 0.0);
    assert_eq!(sim.wall(SHELL).expect("wall").sections[0].damage, 0.0);
    assert_eq!(
        sim.wall(EntityId(3)).expect("wall").sections[0].damage,
        50.0
    );
}

#[test]
fn editor_creates_no_gaps() {
    let (mut sim, _) = sim_of("");
    sim.world_mut().resource_mut::<WallConfig>().editor = true;
    sim.damage_wall_section(SHELL, 0, 150.0, None);
    assert_eq!(sim.wall(SHELL).expect("wall").sections[0].damage, 150.0);
    assert!(gap_of(&sim, SHELL, 0).is_none());
}

#[test]
fn sections_outside_a_short_body_ignore_damage() {
    let (mut sim, _) =
        sim_of(r#"<Structure ID="3" name="" identifier="piece" rect="-300,400,288,32"/>"#);
    let flags: Vec<bool> = sim
        .wall(EntityId(3))
        .expect("wall")
        .sections
        .iter()
        .map(|s| s.no_body)
        .collect();
    assert_eq!(flags, vec![true, false, true]);
    sim.damage_wall_section(EntityId(3), 0, 50.0, None);
    sim.damage_wall_section(EntityId(3), 1, 50.0, None);
    let wall = sim.wall(EntityId(3)).expect("wall");
    assert_eq!(wall.sections[0].damage, 0.0);
    assert_eq!(wall.sections[1].damage, 50.0);
}

#[test]
fn welding_a_vertical_wall() {
    // §14.2: file width 96 × scale 0.5 = 48 (non-resizable axis).
    let (mut sim, _) = sim_of(
        r#"<Structure ID="3" name="" identifier="inwall" rect="-720,-104,96,240" scale="0.5" MaxHealth="75"/>"#,
    );
    let id = EntityId(3);
    let wall = sim.wall(id).expect("wall");
    assert_eq!(wall.sections.len(), 3);
    assert_eq!(wall.sections[2].rect.h, 48);
    for i in 0..3 {
        sim.damage_wall_section(id, i, 75.0, None);
    }
    let gap = gap_of(&sim, id, 2).expect("gap");
    assert_eq!(
        (gap.rect.x, gap.rect.y, gap.rect.w, gap.rect.h),
        (-730, -286, 68, 68)
    );
    assert!(gap.horizontal);
    assert!(sim.wall(id).expect("wall").all_holes());
    assert_eq!(
        sim.physics().wall_bodies(id).len(),
        1,
        "only the repairable body"
    );
    sim.drain_wall_events();
    let welder = Some(EntityId(77));
    let target = sim.repair_wall_at(id, [-696.0, -248.0], 2.0, welder);
    assert_eq!(target, Some(1));
    let wall = sim.wall(id).expect("wall");
    assert!(wall.sections.iter().all(|s| s.damage == 73.0));
    assert!(!wall.is_hole(1));
    assert!(close(gap_of(&sim, id, 1).expect("gap").open, 0.714_4, 1e-3));
    assert_eq!(sim.physics().wall_bodies(id).len(), 1, "one run, no hole");
    for _ in 1..12 {
        sim.repair_wall_at(id, [-696.0, -248.0], 2.0, welder);
    }
    assert_eq!(sim.wall(id).expect("wall").sections[1].damage, 51.0);
    assert!(close(gap_of(&sim, id, 1).expect("gap").open, 0.338_3, 1e-3));
    for _ in 12..33 {
        sim.repair_wall_at(id, [-696.0, -248.0], 2.0, welder);
    }
    assert!(gap_of(&sim, id, 1).is_some(), "damage 9 ≥ 7.5");
    sim.repair_wall_at(id, [-696.0, -248.0], 2.0, welder);
    let wall = sim.wall(id).expect("wall");
    assert!(
        wall.sections
            .iter()
            .all(|s| s.damage == 7.0 && s.gap.is_none())
    );
    // Skill hook: only the target section has the attacker.
    let events = sim.drain_wall_events();
    let skill: f32 = events
        .iter()
        .filter_map(|e| match e {
            WallEvent::DamageChanged {
                diff,
                attacker: Some(_),
                ..
            } if *diff < 0.0 => Some(-diff * 0.1),
            _ => None,
        })
        .sum();
    assert!(close(skill, 6.8, 1e-4), "{skill}");
}

#[test]
fn repair_neighbour_rule() {
    // 5 sections: targeting the middle repairs only it; section 1 also
    // repairs section 0, section 3 also the last.
    let (mut sim, _) = sim_of(
        r#"<Structure ID="3" name="" identifier="glass" rect="-300,400,480,32" Indestructible="false"/>"#,
    );
    let id = EntityId(3);
    for i in 0..5 {
        sim.damage_wall_section(id, i, 50.0, None);
    }
    let damage = |sim: &Simulation| -> Vec<f32> {
        sim.wall(id)
            .expect("wall")
            .sections
            .iter()
            .map(|s| s.damage)
            .collect()
    };
    sim.repair_wall_at(id, [-300.0 + 240.0, 384.0], 10.0, None);
    assert_eq!(damage(&sim), vec![50.0, 50.0, 40.0, 50.0, 50.0]);
    sim.repair_wall_at(id, [-300.0 + 144.0, 384.0], 10.0, None);
    assert_eq!(damage(&sim), vec![40.0, 40.0, 40.0, 50.0, 50.0]);
    sim.repair_wall_at(id, [-300.0 + 336.0, 384.0], 10.0, None);
    assert_eq!(damage(&sim), vec![40.0, 40.0, 40.0, 40.0, 40.0]);
    assert_eq!(sim.repair_wall_at(id, [500.0, 384.0], 10.0, None), None);
}

#[test]
fn explosion_falloff_and_breach_strength() {
    // §14.5: UEX 120 px from section 3's centre.
    let (mut sim, _) = sim_of("");
    let totals = sim.damage_walls_in_range(&RangedDamage::new([-16.0, -382.0], 500.0, 150.0));
    assert_eq!(totals.len(), 1);
    let wall = sim.wall(SHELL).expect("wall");
    assert!(close(wall.sections[3].damage, 114.0, 1e-3));
    assert!(close(wall.damage_ratio(3), 0.57, 1e-5));
    assert!(close(
        gap_of(&sim, SHELL, 3).expect("gap").open,
        0.274_17,
        1e-4
    ));
    let events = sim.drain_wall_events();
    let b = breaches(&events);
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].section, 3);
    assert!(close(b[0].range, 137.08, 0.05));
    assert_eq!(b[0].stun, 0.5);
    // Beyond 3 × range from the wall's centre nothing is considered.
    let totals = sim.damage_walls_in_range(&RangedDamage::new([5000.0, 0.0], 500.0, 150.0));
    assert!(totals.is_empty());
    // Ignored submarines are skipped.
    let mut r = RangedDamage::new([-16.0, -382.0], 500.0, 150.0);
    r.ignored_subs = vec![0];
    assert!(sim.damage_walls_in_range(&r).is_empty());
}

#[test]
fn loaded_damage_creates_gaps_and_holes() {
    let prefabs = prefabs();
    let xml = r#"<Submarine name="Damaged" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,444,800,888"/>
  <Structure ID="2" name="" identifier="shell" rect="-352,-454,1091,96" flippedy="true" MaxHealth="200">
    <section i="3" damage="250"/>
    <Section i="0" damage="50"/>
    <section i="40" damage="10"/>
  </Structure>
</Submarine>"#;
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    // Bodies are built with the holes from the start.
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    assert_eq!(sim.physics().wall_bodies(SHELL).len(), 3);
    let wall = sim.wall(SHELL).expect("wall");
    assert_eq!(
        wall.sections[3].damage, 200.0,
        "clamped by the map-loaded pass"
    );
    assert!(wall.is_hole(3) && wall.has_damage);
    let gap = gap_of(&sim, SHELL, 3).expect("gap");
    assert_eq!(gap.links.len(), 1);
    assert!(gap_of(&sim, SHELL, 0).is_some());
    assert_eq!(sim.world().resource::<EntityOrder>().gaps.len(), 2);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.walls.len(), 1);
    assert_eq!(snapshot.walls[0].id, SHELL);
    assert_eq!(snapshot.walls[0].sections, vec![(0, 0.25), (3, 1.0)]);
}

#[test]
fn ai_sight_uses_the_minimum_at_rest() {
    let (mut sim, _) = sim_of("");
    sim.tick();
    let wall = sim.wall(SHELL).expect("wall");
    assert!(wall.ai_target);
    assert_eq!(wall.ai_sight, 1000.0);
}
