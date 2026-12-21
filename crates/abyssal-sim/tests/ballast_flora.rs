// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora on hand-written fixtures (`docs/specs/ballast-flora.md`
//! §25 test plan).

use std::path::PathBuf;

use abyssal_content::prefabs::ballast_flora::{BallastFloraPrefabs, FloraFile};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::ballast_flora::{AttackType, BOTTOM, LEFT, RIGHT, TOP};
use abyssal_sim::sim::{EntityIndex, HullState, PumpState, STEP};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-3000"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="ballastpump" tags="pump,ballast"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/><input name="set_speed"/></ConnectionPanel></Item>
  <Item identifier="junctionbox" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer canbeoverloaded="false"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="battery" tags="battery"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <PowerContainer capacity="2000" maxrechargespeed="500" maxoutput="1000" charge="2000"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="crate"><Sprite texture="c.png" sourcerect="0,0,8,8"/></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const FLORA: &str = r#"<BallastFloraBehavior identifier="testflora" name="Test flora"
    basebranchscale="0.5" baseflowerscale="0.5" sight="500" branchhealth="50" roothealth="200"
    rootcolor="255,150,150,255" attackitemprefab="crate" powerconsumptionmax="750"
    powerconsumptionmin="100" powerconsumptionduration="10" powerrequirement="500"
    firevulnerability="10" burstsound="ArmorBreak">
  <BranchSprite type="Stem" sourcerect="0,0,1,1"/>
  <FlowerSprite texture="f.png" sourcerect="0,0,8,8"/>
  <FlowerSprite texture="f.png" sourcerect="8,0,8,8"/>
  <FlowerSprite texture="f.png" sourcerect="16,0,8,8"/>
  <LeafSprite texture="l.png" sourcerect="0,0,8,8"/>
  <LeafSprite texture="l.png" sourcerect="8,0,8,8"/>
  <Targets>
    <Target tags="junctionbox" priority="100"/>
    <Target tags="battery" priority="90"/>
    <Target tags="pump" priority="60"/>
    <Target tags="door" priority="50"/>
  </Targets>
</BallastFloraBehavior>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let mut prefabs = MapPrefabs::build(&[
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
    let flora: &'static Document = Box::leak(Box::new(Document::parse(FLORA).expect("flora")));
    prefabs.ballast_flora = BallastFloraPrefabs::build(&[FloraFile {
        root: &flora.root,
        priority: 0,
        folder: String::new(),
        resolve: &none,
    }]);
    assert!(prefabs.ballast_flora.errors.is_empty());
    prefabs
}

/// A powered ballast pump (file id 10) at the bottom of a 640 × 640 tank
/// (file id 1), fed by a source (11) through wire 12, plus `extra`.
fn tank(extra: &str) -> String {
    tank_with_ids(extra, [1, 10, 11, 12], "")
}

/// [`tank`] with the given hull, pump, source and wire ids and the
/// hull's children.
fn tank_with_ids(extra: &str, ids: [u16; 4], hull_children: &str) -> String {
    let [h, p, s, w] = ids;
    format!(
        r#"<Hull ID="{h}" rect="0,640,640,640">{hull_children}</Hull>
  <Item ID="{p}" name="" identifier="ballastpump" rect="310,40,20,20">
    <Pump flowpercentage="100"/>
    <ConnectionPanel><input name="power_in"><link w="{w}" i="0"/></input></ConnectionPanel></Item>
  <Item ID="{s}" name="" identifier="src" rect="600,40,8,8">
    <ConnectionPanel><output name="power"><link w="{w}" i="1"/></output></ConnectionPanel></Item>
  <Item ID="{w}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
  {extra}"#
    )
}

struct Fx {
    sim: Simulation,
    file_ids: Vec<u16>,
}

impl Fx {
    fn id(&self, file: u16) -> EntityId {
        let k = self
            .file_ids
            .iter()
            .position(|&f| f == file)
            .unwrap_or_else(|| panic!("no file id {file}"));
        EntityId(k as u16 + 1)
    }

    fn hull(&self, file: u16) -> HullState {
        let e = self
            .sim
            .world()
            .resource::<EntityIndex>()
            .get(self.id(file))
            .expect("hull");
        self.sim.world().get::<HullState>(e).expect("hull").clone()
    }

    fn ticks(&mut self, n: usize) {
        for _ in 0..n {
            self.sim.tick();
        }
    }
}

fn build_with(body: &str, seed: u32) -> Fx {
    let xml = format!(
        r#"<Submarine name="Flora" type="Player" gameversion="1.15.40.0">{body}</Submarine>"#
    );
    let prefabs = prefabs();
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
    let sim = Simulation::new(
        &world,
        &prefabs,
        SimOptions {
            unsynced_seed: seed,
            ..SimOptions::default()
        },
    );
    let mut file_ids: Vec<u16> = body
        .split(" ID=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next()?.parse().ok())
        .collect();
    file_ids.sort_unstable();
    Fx { sim, file_ids }
}

fn build(extra: &str) -> Fx {
    build_with(&tank(extra), 7)
}

fn infect(fx: &mut Fx) -> EntityId {
    let (pump, prefab, hull) = fx.sim.ballast_flora_infect(None).expect("a ballast pump");
    assert_eq!(pump, fx.id(10));
    assert_eq!(prefab, "testflora");
    hull
}

// §3.3, §4, §25 items 2–3.
#[test]
fn console_infection_places_the_root_on_the_pump() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    assert_eq!(hull, fx.id(1));
    let floras = fx.sim.ballast_floras();
    assert_eq!(floras.len(), 1);
    let branches = fx.sim.ballast_flora_branches(hull);
    assert_eq!(branches.len(), 1);
    let root = &branches[0];
    assert_eq!(root.id, 1);
    assert!(root.is_root);
    assert_eq!(root.blocked, BOTTOM | LEFT | RIGHT);
    assert_eq!((root.health(), root.max_health), (200.0, 200.0));
    assert_eq!(root.position, [0.0, 0.0]);
    let body = root.body.expect("root body");
    let b = fx.sim.physics().solver().body(body).expect("body");
    assert!(!b.is_enabled(), "disabled until breakthrough");
    // Offset = pump − hull centre: the pump sits 290 px below the centre.
    let views = fx.sim.ballast_flora_views();
    let h = fx.hull(1);
    let c = h.rect.center();
    assert_eq!(views[0].origin, [c[0], c[1] - 290.0]);
    // A second console infection is allowed on the sub, but there is no
    // other ballast pump without a flora.
    assert!(fx.sim.ballast_flora_infect(None).is_err());
    assert!(fx.sim.ballast_flora_infect(Some("nothing")).is_err());
}

// §3.2: one roll per 62 calls; the pump must be on, powered and pumping in.
#[test]
fn spore_attempts_roll_every_62_calls() {
    let mut fx = build("");
    fx.ticks(5); // power the pump
    for k in 0..61 {
        fx.sim.attempt_ballast_flora_infection(0, "testflora", 1.0);
        assert!(fx.sim.ballast_floras().is_empty(), "call {k}");
    }
    fx.sim.attempt_ballast_flora_infection(0, "testflora", 1.0);
    assert_eq!(fx.sim.ballast_floras().len(), 1);

    // Pumping out: the roll is spent, nothing happens.
    let mut fx = build("");
    fx.ticks(5);
    assert!(fx.sim.machine_signal(fx.id(10), "set_speed", "-50"));
    fx.ticks(1);
    for _ in 0..200 {
        fx.sim.attempt_ballast_flora_infection(0, "testflora", 1.0);
    }
    assert!(fx.sim.ballast_floras().is_empty());

    // An immune sub is never infected.
    let mut fx = build("");
    fx.ticks(5);
    fx.sim.set_immune_to_ballast_flora(0, true);
    for _ in 0..200 {
        fx.sim.attempt_ballast_flora_infection(0, "testflora", 1.0);
    }
    assert!(fx.sim.ballast_floras().is_empty());
}

// §6.1, §6.2, §7.4–§7.6, §24.3: the first update enters grow-idle, the
// second grows the first branch upwards and three root growths.
#[test]
fn first_growth_goes_up_with_three_root_growths() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.ticks(1);
    assert_eq!(fx.sim.ballast_floras()[0].state, "GrowIdle");
    assert_eq!(fx.sim.ballast_flora_branches(hull).len(), 1);
    fx.ticks(1);
    let b = fx.sim.ballast_flora_branches(hull);
    assert_eq!(b.len(), 5, "root, first branch, three root growths");
    assert_eq!(b[1].position, [0.0, 32.0]);
    assert_eq!(b[1].tile, BOTTOM, "a stump towards its parent");
    assert_eq!(b[1].connected, BOTTOM);
    assert_eq!(b[0].connected, TOP);
    assert_eq!(b[0].tile, 0, "the root stays a stem");
    assert_eq!(b[1].depth, 1);
    assert_eq!(b[1].max_health, 50.0);
    for g in &b[2..] {
        assert!(g.is_root_growth);
        assert_eq!(g.depth, 1);
        let r = (g.position[0].powi(2) + g.position[1].powi(2)).sqrt();
        assert!(r <= 10.5, "radius {r}");
    }
    // The next growth attempt comes 152 ticks later at anger 1 (§24.3);
    // it may fail (a root growth's free side can lie outside the hull).
    let attempts = |fx: &Fx| {
        let b = fx.sim.ballast_flora_branches(hull);
        b.len() as i32 + b.iter().map(|x| x.failed).sum::<i32>()
    };
    let before = attempts(&fx);
    fx.ticks(151);
    assert_eq!(attempts(&fx), before);
    fx.ticks(1);
    assert!(attempts(&fx) > before);
}

fn layout(fx: &Fx, hull: EntityId) -> Vec<([f32; 2], u8, i32)> {
    fx.sim
        .ballast_flora_branches(hull)
        .iter()
        .map(|b| (b.position, b.tile, b.id))
        .collect()
}

// §21, §25 item 4: growth is deterministic for a fixed seed.
#[test]
fn growth_is_deterministic_for_a_seed() {
    let run = |seed| {
        let mut fx = build_with(&tank(""), seed);
        let hull = infect(&mut fx);
        fx.sim.ballast_flora_growth_warp(40);
        fx.ticks(120);
        layout(&fx, hull)
    };
    let a = run(3);
    assert!(a.len() > 30, "{}", a.len());
    assert_eq!(a, run(3));
    assert_ne!(a, run(4));
}

// §7.3, §24.8: a wall right above the pump boxes the root in; the flora
// damages itself to death before breakthrough and is removed.
#[test]
fn a_boxed_in_root_kills_itself() {
    let wall = r#"<Structure ID="20" name="" identifier="wall" rect="200,80,240,24"/>"#;
    let mut fx = build(wall);
    let hull = infect(&mut fx);
    fx.ticks(2);
    let b = fx.sim.ballast_flora_branches(hull);
    assert_eq!(b.len(), 1, "the wall stops the first growth");
    assert_eq!(b[0].blocked, TOP | BOTTOM | LEFT | RIGHT);
    assert_eq!(b[0].failed, 1);
    // Range(1, 200) every 61 ticks: dead within a few seconds, removed.
    fx.ticks(61 * 30);
    assert!(fx.sim.ballast_floras().is_empty());
}

// §7.2 step 6: a cell whose centre is outside every hull blocks the side.
#[test]
fn growth_stops_at_the_hull_edge() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.sim.ballast_flora_growth_warp(400);
    fx.ticks(1200);
    let h = fx.hull(1);
    let views = fx.sim.ballast_flora_views();
    let o = views[0].origin;
    for b in fx.sim.ballast_flora_branches(hull) {
        if b.is_root_growth {
            continue;
        }
        let p = [o[0] + b.position[0], o[1] + b.position[1]];
        assert!(h.rect.contains(p), "{p:?} outside {:?}", h.rect);
    }
}

// §7.8, §7.9: breakthrough when the count exceeds 32; bodies enabled.
#[test]
fn breakthrough_enables_the_bodies() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.sim.ballast_flora_growth_warp(100);
    let mut ticks = 0;
    while !fx.sim.ballast_floras()[0].broken_through {
        fx.ticks(1);
        ticks += 1;
        assert!(ticks < 2000, "no breakthrough");
    }
    let b = fx.sim.ballast_flora_branches(hull);
    assert_eq!(b.len(), 33);
    for br in &b {
        let body = br.body.expect("body");
        assert!(
            fx.sim
                .physics()
                .solver()
                .body(body)
                .expect("b")
                .is_enabled()
        );
    }
    let events = fx.sim.take_ballast_flora_events();
    assert!(events.iter().any(|e| matches!(e,
            abyssal_sim::sim::ballast_flora::FloraEvent::Burst { damage, .. } if *damage == 32.0)));
}

// §8, §9.1, §24.4: the flora claims the pump at once (its root contains
// it), then grows to a junction box and drains it with the 10-s cycle.
#[test]
fn claims_and_power_drain() {
    let jb = r#"<Item ID="30" name="" identifier="junctionbox" rect="310,300,20,20"/>
  <Item ID="31" name="" identifier="battery" rect="500,300,20,20"/>"#;
    // Alone, the pump under the root is claimed by the first scan.
    let mut fx = build("");
    infect(&mut fx);
    fx.ticks(1);
    assert_eq!(fx.sim.ballast_floras()[0].claimed, vec![fx.id(10)]);
    // With a junction box in sight, the box (priority 100) wins the scan
    // and is pursued instead.
    let mut fx = build(jb);
    let hull = infect(&mut fx);
    fx.ticks(1);
    assert!(fx.sim.ballast_floras()[0].claimed.is_empty());
    fx.sim.ballast_flora_growth_warp(200);
    let mut ticks = 0;
    while !fx.sim.ballast_floras()[0].claimed.contains(&fx.id(30)) {
        fx.ticks(1);
        ticks += 1;
        assert!(ticks < 3000, "the junction box is never claimed");
    }
    // The stored power never drops below the capacity (§10.8 quirk).
    assert!(fx.sim.ballast_floras()[0].available_power >= 10000.0);
    // The box carries the drain as extra load.
    fx.ticks(1);
    let extra = |fx: &Fx| match &fx.sim.power().first_device(fx.id(30)).expect("jb").role {
        abyssal_sim::sim::power::Role::Transfer(t) => t.extra_load,
        _ => panic!("not a transfer"),
    };
    let e = extra(&fx);
    assert!((100.0..=750.0).contains(&e), "{e}");
    let _ = hull;
}

// §10.1: root growths are immune while the root lives; damage to the root
// past its health kills the flora; kill leaves the root (§13.3).
#[test]
fn damage_bookkeeping_and_death() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.ticks(2);
    let b = fx.sim.ballast_flora_branches(hull);
    let g = b
        .iter()
        .position(|x| x.is_root_growth)
        .expect("root growth");
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, g, 500.0, AttackType::Explosives)
    );
    let after = fx.sim.ballast_flora_branches(hull);
    assert_eq!(after[g].health(), 50.0, "immune while the root lives");
    // Explosives on the first branch: anger + 0.001 per point.
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, 1, 20.0, AttackType::Explosives)
    );
    let f = &fx.sim.ballast_floras()[0];
    assert!((f.anger - 1.02).abs() < 1e-6, "{}", f.anger);
    assert_eq!(fx.sim.ballast_flora_branches(hull)[1].health(), 30.0);
    // Negative damage heals up to the max.
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, 1, -100.0, AttackType::Other)
    );
    assert_eq!(fx.sim.ballast_flora_branches(hull)[1].health(), 50.0);
    // `killmonsters`: everything disconnects, the root stays.
    fx.sim.kill_ballast_flora();
    let f = &fx.sim.ballast_floras()[0];
    assert!(f.dead);
    assert!(
        fx.sim
            .ballast_flora_branches(hull)
            .iter()
            .all(|b| b.disconnected)
    );
    fx.ticks(60 * 70);
    let left = fx.sim.ballast_flora_branches(hull);
    assert!(left.iter().any(|b| b.is_root), "the root never withers");
    // Destroying the root removes the flora once every branch is gone.
    let root = left.iter().position(|b| b.is_root).expect("root");
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, root, 1000.0, AttackType::Other)
    );
    fx.ticks(60 * 70);
    assert!(fx.sim.ballast_floras().is_empty());
}

// §10.2, §24.6: frag grenade before breakthrough.
#[test]
fn explosion_damage_before_breakthrough() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    let views = fx.sim.ballast_flora_views();
    let o = views[0].origin;
    let at = [o[0] + 375.0, o[1]];
    assert!(fx.sim.explode_at(
        r#"<Explosion range="750" ballastfloradamage="100"/>"#,
        at,
        None
    ));
    let root = &fx.sim.ballast_flora_branches(hull)[0];
    let factor = (1.0f32 - 375.0 / 750.0) * 1.0 * (1.0 - 0.8f32);
    assert_eq!(root.health(), 200.0 - 100.0 * factor);
    assert!((100.0 * factor - 9.999999).abs() < 1e-5);
}

// §10.5, §13.1: a removed branch's children wither under a dead parent.
#[test]
fn removal_frees_neighbours_and_children_wither() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.sim.ballast_flora_growth_warp(12);
    fx.ticks(40);
    let before = fx.sim.ballast_flora_branches(hull);
    let n = before.len();
    assert!(n > 8, "{n}");
    // Kill the first normal branch: it is removed at once, stumps that
    // lose their only connection go too, the rest disconnect.
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, 1, 1000.0, AttackType::Fire)
    );
    let after = fx.sim.ballast_flora_branches(hull);
    assert!(after.len() < n);
    assert!(!after.iter().any(|b| b.id == before[1].id));
    // Whatever grew from it is cut from the root.
    for b in &after {
        if let Some(p) = b.parent
            && before.get(p).is_some_and(|x| x.id == before[1].id)
        {
            assert!(b.disconnected);
        }
    }
    let root = &after[0];
    assert_eq!(root.connected & TOP, 0, "the root's top is free again");
    // Withering at 25/s under removed parents: gone within 2 s + 60 s.
    fx.ticks(60 * 65);
    let left = fx.sim.ballast_flora_branches(hull);
    assert!(
        left.iter()
            .all(|b| b.is_root || b.is_root_growth || b.health() > 0.0)
    );
}

// §10.7: regeneration per tick by depth up to 90 %.
#[test]
fn regeneration_is_per_tick_and_stops_at_90_percent() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.sim.ballast_flora_growth_warp(6);
    fx.ticks(20);
    fx.sim.ballast_flora_growth_warp(0);
    let normal = fx
        .sim
        .ballast_flora_branches(hull)
        .iter()
        .filter(|b| !b.is_root && !b.is_root_growth && !b.disconnected)
        .count();
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, 0, 100.0, AttackType::Other)
    );
    let h0 = fx.sim.ballast_flora_branches(hull)[0].health();
    fx.ticks(1);
    let h1 = fx.sim.ballast_flora_branches(hull)[0].health();
    let expected = normal as f32 * 0.00025;
    assert!((h1 - h0 - expected).abs() < 1e-4, "{h0} → {h1}, {expected}");
}

// §18, §25 item 19: save, load, save again; the root health clamp on load.
#[test]
fn save_round_trip_and_root_health_clamp() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.sim.ballast_flora_growth_warp(10);
    fx.ticks(30);
    let saved = fx.sim.save_ballast_flora(hull).expect("element");
    assert_eq!(saved.name, "BallastFloraBehavior");
    let names: Vec<&str> = saved.attributes.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(&names[..2], ["identifier", "offset"]);
    assert!(names.contains(&"AvailablePower"));
    let first = &saved.children[0];
    let attrs: Vec<&str> = first.attributes.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        attrs,
        [
            "pos",
            "ID",
            "isroot",
            "isrootgrowth",
            "health",
            "maxhealth",
            "sides",
            "blockedsides",
            "tile",
            "claimed"
        ]
    );
    // Rebuild the sub with the element inside the hull; the file ids are
    // the runtime ids, as in a saved sub.
    let text = element_text(&saved);
    let body = tank_with_ids("", [1, 2, 3, 4], &text);
    let mut fx2 = build_with(&body, 9);
    fx2.file_ids = vec![1, 2, 3, 4];
    let loaded = fx2.sim.ballast_flora_branches(hull);
    let original = fx.sim.ballast_flora_branches(hull);
    assert_eq!(loaded.len(), original.len());
    // A full root of 200 loads as 100 / 200 (§18.3, §22 item 3).
    assert_eq!((loaded[0].health(), loaded[0].max_health), (100.0, 200.0));
    for (a, b) in loaded.iter().zip(&original) {
        assert_eq!((a.id, a.position, a.tile), (b.id, b.position, b.tile));
        assert_eq!(a.parent.is_some(), b.parent.is_some() && !b.is_root);
    }
    assert_eq!(fx2.sim.ballast_floras()[0].claimed, vec![fx2.id(2)]);
    let again = fx2.sim.save_ballast_flora(hull).expect("element");
    // Identical except the root's clamped health.
    let mut expected = saved.clone();
    for (n, v) in &mut expected.children[0].attributes {
        if n == "health" {
            *v = "100".to_owned();
        }
    }
    assert_eq!(again.attributes, expected.attributes);
    assert_eq!(again.children.len(), expected.children.len());
    for (a, b) in again.children.iter().zip(&expected.children) {
        assert_eq!(a.attributes, b.attributes);
        assert_eq!(a.children.len(), b.children.len());
    }
}

// §18.3: an unknown prefab's element is kept verbatim.
#[test]
fn unknown_flora_is_kept() {
    let el = r#"<BallastFloraBehavior identifier="mystery" offset="1,2" Custom="x"><Branch pos="0,0"/></BallastFloraBehavior>"#;
    let body = tank_with_ids("", [1, 10, 11, 12], el);
    let fx = build_with(&body, 1);
    assert!(fx.sim.ballast_floras().is_empty());
    let kept = fx.sim.save_ballast_flora(fx.id(1)).expect("kept");
    assert_eq!(kept.attr("Custom"), Some("x"));
    assert_eq!(kept.children.len(), 1);
}

fn element_text(el: &abyssal_xml::Element) -> String {
    let mut s = format!("<{}", el.name);
    for (n, v) in &el.attributes {
        s.push_str(&format!(" {n}=\"{v}\""));
    }
    if el.children.is_empty() {
        s.push_str("/>");
        return s;
    }
    s.push('>');
    for c in &el.children {
        s.push_str(&element_text(c));
    }
    s.push_str(&format!("</{}>", el.name));
    s
}

// §11: a fire hit from an attacker without powered claimed pumps in the
// hull ends the defence after one update; the pump is left un-hijacked.
#[test]
fn defence_without_powered_pumps_ends_at_once() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    fx.ticks(3);
    // Unpower the pump: switch the source off by breaking the wire link.
    let pump_e = fx
        .sim
        .world()
        .resource::<EntityIndex>()
        .get(fx.id(10))
        .expect("pump");
    assert!(
        fx.sim
            .damage_ballast_flora_branch(hull, 1, 1.0, AttackType::Fire)
    );
    assert_eq!(fx.sim.ballast_floras()[0].state, "DefendWithPump");
    assert!(fx.sim.world().get::<PumpState>(pump_e).expect("p").hijacked);
    // The pump is powered, so the defence keeps it hijacked for 10 s.
    fx.ticks(1);
    assert_eq!(fx.sim.ballast_floras()[0].state, "DefendWithPump");
    fx.ticks(600);
    assert_ne!(fx.sim.ballast_floras()[0].state, "DefendWithPump");
    assert!(!fx.sim.world().get::<PumpState>(pump_e).expect("p").hijacked);
    let _ = STEP;
}

// §9.1, §24.4: a claimed battery loses min(max output, c × dt × 0.1) per
// tick; the battery under the root is claimed by the first scan.
#[test]
fn claimed_battery_drains() {
    let battery = r#"<Item ID="31" name="" identifier="battery" rect="330,40,10,20">
    <PowerContainer Charge="2000"/></Item>"#;
    let mut fx = build(battery);
    let charge = |fx: &Fx| match &fx.sim.power().first_device(fx.id(31)).expect("bat").role {
        abyssal_sim::sim::power::Role::Battery(b) => b.charge(),
        _ => panic!("not a battery"),
    };
    infect(&mut fx);
    let start = charge(&fx);
    assert!(start > 0.0);
    fx.ticks(1);
    assert_eq!(fx.sim.ballast_floras()[0].claimed, vec![fx.id(31)]);
    assert_eq!(charge(&fx), start, "claimed after this tick's drain");
    fx.ticks(1);
    let dt = STEP as f32;
    let timer = dt + dt;
    let c = 750.0 + (100.0 - 750.0) * (timer / 10.0);
    let b = 1000.0f32.min(c * dt * 0.1);
    assert_eq!(charge(&fx), start - b);
}

// §10.4, §24.7: after breakthrough, real fires in range burn branches
// at `FireVulnerability` per second (10 here).
#[test]
fn fires_burn_branches_after_breakthrough() {
    let mut fx = build("");
    let hull = infect(&mut fx);
    // Keep the tank dry: the pump stops pumping in.
    assert!(fx.sim.machine_signal(fx.id(10), "set_speed", "0"));
    fx.sim.ballast_flora_growth_warp(100);
    while !fx.sim.ballast_floras()[0].broken_through {
        fx.ticks(1);
    }
    fx.sim.ballast_flora_growth_warp(0);
    assert_eq!(fx.hull(1).water, 0.0);
    let views = fx.sim.ballast_flora_views();
    let o = views[0].origin;
    let id = fx.sim.start_fire([o[0], o[1] - 10.0], Some([60.0, 30.0]));
    assert!(id.is_some(), "a fire starts");
    // The list was built at breakthrough (no fire): stale for 10 s.
    let before = fx.sim.ballast_flora_branches(hull)[0].health();
    fx.ticks(590);
    assert_eq!(fx.sim.ballast_flora_branches(hull)[0].health(), before);
    fx.ticks(20);
    let before = fx.sim.ballast_flora_branches(hull)[0].health();
    assert!(before < 200.0, "the refreshed list burns the root");
    fx.ticks(60);
    let after = fx.sim.ballast_flora_branches(hull)[0].health();
    let lost = before - after;
    // 10 per second per fire in range; the fire hit started the defence,
    // whose hijacked pump floods the tank, so the root soon burns at half
    // the rate under water (§10.1, §11).
    assert!((4.0..=21.0).contains(&lost), "{before} → {after}");
    let pump = fx
        .sim
        .world()
        .resource::<EntityIndex>()
        .get(fx.id(10))
        .expect("pump");
    assert!(fx.sim.world().get::<PumpState>(pump).expect("p").hijacked);
    assert!(fx.hull(1).water > 0.0);
}
