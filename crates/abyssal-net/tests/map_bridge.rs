// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora, level objects and submarine layers between a server's and a client's simulation
//! (`docs/specs/net-client-simulation.md`, "The map").

mod stage;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::level_objects::{LevelObjectFile, LevelObjectPrefabs};
use abyssal_content::prefabs::ballast_flora::{BallastFloraPrefabs, FloraFile};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_net::event_dispatch::{Layout, Layouts, object_layout};
use abyssal_net::map_events::{HullEvent, LevelObjectEvent};
use abyssal_net::{BitReader, BitWriter, EntityEventBody};
use abyssal_physics::BodyHandle;
use abyssal_sim::physics::PhysicsScene;
use abyssal_sim::sim::ballast_flora::{AttackType, FloraEvent};
use abyssal_sim::sim::level::{LevelInfo, LevelRuntime, LevelSetup, MovingWall};
use abyssal_sim::sim::level_triggers::LevelObjectRecord;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use stage::{Listener, Stage};

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-3000"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="ballastpump" tags="pump,ballast"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="junctionbox" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer canbeoverloaded="false"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="egg"><Sprite texture="e.png" sourcerect="0,0,8,8"/><Body width="8" height="8" density="10"/></Item>
</Items>"#;

const FLORA: &str = r#"<BallastFloraBehavior identifier="testflora" name="Test flora"
    sight="500" branchhealth="50" roothealth="200" powerconsumptionmax="750"
    powerconsumptionmin="100" powerconsumptionduration="10" powerrequirement="500">
  <BranchSprite type="Stem" sourcerect="0,0,1,1"/>
  <FlowerSprite texture="f.png" sourcerect="0,0,8,8"/>
  <LeafSprite texture="l.png" sourcerect="0,0,8,8"/>
  <LeafSprite texture="l.png" sourcerect="8,0,8,8"/>
  <Targets><Target tags="junctionbox" priority="100"/></Targets>
</BallastFloraBehavior>"#;

/// A current whose strength chance decides, a plant that lights up by chance, a crystal that
/// breaks.
const OBJECTS: &str = r#"<LevelObjects>
  <Current><Trigger radius="500" triggeredby="Submarine" force="0,5" networksyncing="true"
      forcefluctuationstrength="0.8" forcefluctuationinterval="1"/></Current>
  <Plant><Trigger radius="100" triggeredby="Character" networksyncing="true" staytriggereddelay="5"
      randomtriggerinterval="1" randomtriggerprobability="1"/></Plant>
  <Crystal health="100" takelevelwalldamage="true" hidewhenbroken="true">
    <Trigger radius="100" triggeredby="Character"/></Crystal>
</LevelObjects>"#;

/// A tank with a powered ballast pump and a junction box, and an egg on a layer.
const TANK: &str = r#"<Submarine name="T" type="Player" gameversion="1.15.40.0" layerhiddenbydefault="nest">
  <Hull ID="1" rect="0,640,640,640"/>
  <Item ID="10" name="" identifier="ballastpump" rect="310,40,20,20"><Pump flowpercentage="0"/>
    <ConnectionPanel><input name="power_in"><link w="12" i="0"/></input></ConnectionPanel></Item>
  <Item ID="11" name="" identifier="src" rect="600,40,8,8">
    <ConnectionPanel><output name="power"><link w="12" i="1"/></output></ConnectionPanel></Item>
  <Item ID="12" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
  <Item ID="13" name="" identifier="junctionbox" rect="310,300,20,20"/>
  <Item ID="14" name="" identifier="egg" rect="100,40,8,8" layer="nest"/>
</Submarine>"#;

/// The entity that tells of the level's objects.
const MANAGER: u16 = 60_000;
/// The level.
const LEVEL: u16 = 60_001;

/// Walls of the level that only know where they are.
struct Walls(Arc<Mutex<Vec<MovingWall>>>);

impl LevelRuntime for Walls {
    fn update(&mut self, _: &mut PhysicsScene, _: &[Option<BodyHandle>], _: f32) {}

    fn moving_walls(&self, _: &PhysicsScene, _: &[Option<BodyHandle>]) -> Vec<MovingWall> {
        self.0.lock().expect("lock").clone()
    }

    fn tell_moving_walls(
        &mut self,
        _: &mut PhysicsScene,
        _: &[Option<BodyHandle>],
        told: &[MovingWall],
    ) {
        *self.0.lock().expect("lock") = told.to_vec();
    }
}

fn none(_: &str) -> Option<PathBuf> {
    None
}

fn leak(xml: &str) -> &'static Document {
    Box::leak(Box::new(Document::parse(xml).expect("xml")))
}

struct Scene {
    prefabs: Arc<MapPrefabs>,
    objects: Arc<LevelObjectPrefabs>,
    world: World,
}

impl Scene {
    fn new() -> Self {
        let mut prefabs = MapPrefabs::build(&[PrefabFile {
            root: &leak(ITEMS).root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }]);
        assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
        prefabs.ballast_flora = BallastFloraPrefabs::build(&[FloraFile {
            root: &leak(FLORA).root,
            priority: 0,
            folder: String::new(),
            resolve: &none,
        }]);
        assert!(prefabs.ballast_flora.errors.is_empty());
        let mut world = World::new();
        world
            .load_submarine(&leak(TANK).root, &prefabs, [0.0; 2])
            .expect("loads");
        let objects = LevelObjectPrefabs::build(&[LevelObjectFile {
            root: &leak(OBJECTS).root,
            priority: 0,
            resolve: &none,
        }]);
        Self {
            prefabs: Arc::new(prefabs),
            objects: Arc::new(objects),
            world,
        }
    }

    /// The simulation both sides start with: the tank, and one object of each kind far below.
    fn sim(&self) -> Simulation {
        let mut options = SimOptions::default();
        options.physics.level_height = 100_000.0;
        let info = LevelInfo {
            width: 200_000.0,
            height: 100_000.0,
            params_height: 100_000.0,
            bottom: -200_000.0,
            initial_depth: None,
        };
        let level = LevelSetup {
            info,
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        };
        let mut sim = Simulation::with_level(&self.world, &self.prefabs, options, Some(level));
        let record = |(i, name): (usize, &str)| {
            let is = |p: &abyssal_content::level_objects::LevelObjectPrefab| {
                p.identifier.eq_ignore_ascii_case(name)
            };
            let position = [5000.0 * (i + 1) as f32, -8000.0];
            LevelObjectRecord {
                prefab: self.objects.prefabs.iter().position(is).expect("prefab"),
                position,
                scale: 1.0,
                rotation: 0.0,
                triggers: vec![position],
            }
        };
        let names = ["Current", "Plant", "Crystal"];
        let records: Vec<_> = names.into_iter().enumerate().map(record).collect();
        sim.add_level_objects(&self.objects, &records);
        sim
    }

    fn layouts(&self, layouts: &mut Layouts) {
        let of = |name: &str| {
            let mut all = self.objects.prefabs.iter();
            let prefab = all.find(|p| p.identifier.eq_ignore_ascii_case(name));
            object_layout(prefab.expect("prefab"))
        };
        let objects = ["Current", "Plant", "Crystal"].map(of);
        layouts.insert(MANAGER, Layout::LevelObjects(Arc::new(objects)));
        layouts.insert(LEVEL, Layout::Level(2));
    }

    fn stage(&self) -> Stage {
        let content = stage::content(&self.prefabs, CharacterPrefabs::default());
        Stage::new(content, &self.world, &|| self.sim(), &|l| self.layouts(l))
    }
}

/// What can be seen of a branch.
struct Seen {
    id: i32,
    place: [f32; 2],
    /// Its shape and its connected sides.
    shape: [u8; 2],
    /// Flower and leaf.
    foliage: [i32; 2],
    health: f32,
}

impl Seen {
    /// The wire only has whole cells. What grows around the root lies between them, and so does all
    /// that grows from it.
    fn in_a_cell(&self) -> bool {
        self.place.iter().all(|v| v % 32.0 == 0.0)
    }
}

fn seen(sim: &Simulation, hull: EntityId) -> Vec<Seen> {
    let branches = sim.ballast_flora_branches(hull);
    let see = |b: &abyssal_sim::sim::ballast_flora::Branch| Seen {
        id: b.id,
        place: b.position,
        shape: [b.tile, b.connected],
        foliage: [b.flower.variant, b.leaf.variant],
        health: b.health(),
    };
    branches.iter().map(see).collect()
}

/// The server's flora and a client's look alike, but for damage up to `damage`.
fn assert_alike(server: &Simulation, client: &Simulation, hull: EntityId, damage: f32) {
    let (a, b) = (seen(server, hull), seen(client, hull));
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(&b) {
        assert_eq!((a.id, a.foliage), (b.id, b.foliage));
        let off = (a.health - b.health).abs();
        assert!(off <= damage, "{}: {} {}", a.id, a.health, b.health);
        for i in 0..2 {
            assert!((a.place[i] - b.place[i]).abs() < 32.0, "{}", a.id);
        }
        if a.in_a_cell() {
            assert_eq!((a.place, a.shape), (b.place, b.shape), "{}", a.id);
        }
    }
    let (a, b) = (server.ballast_floras(), client.ballast_floras());
    let state = |f: &abyssal_sim::sim::ballast_flora::FloraSummary| {
        (f.broken_through, f.dead, f.claimed.clone(), f.root_growths)
    };
    assert_eq!(a.iter().map(state).collect::<Vec<_>>(), {
        b.iter().map(state).collect::<Vec<_>>()
    });
}

fn infected(scene: &Scene) -> (Stage, EntityId) {
    let mut stage = scene.stage();
    let (_, _, hull) = stage.server.ballast_flora_infect(None).expect("a pump");
    (stage, hull)
}

#[test]
fn a_flora_grows_on_the_client_as_on_the_server() {
    let scene = Scene::new();
    let (mut stage, hull) = infected(&scene);
    stage.pass();
    assert_eq!(seen(&stage.client.sim, hull).len(), 1, "the root");
    stage.server.ballast_flora_growth_warp(200);
    stage.play(5.0);
    assert!(seen(&stage.server, hull).len() > 30);
    assert_alike(&stage.server, &stage.client.sim, hull, 1.0);
    // It has taken hold of the junction box, which carries its load on both sides.
    let claimed = stage.client.sim.ballast_floras()[0].claimed.clone();
    assert_eq!(claimed.len(), 1);
    let load = |sim: &Simulation| {
        let box_ = sim.power().first_device(claimed[0]).expect("a box");
        match &box_.role {
            abyssal_sim::sim::power::Role::Transfer(t) => t.extra_load,
            _ => panic!("not a transfer"),
        }
    };
    let [a, b] = [&stage.server, &stage.client.sim].map(load);
    assert!(a > 0.0 && (a - b).abs() < 10.0, "{a} {b}");
    // The branches unfold, and it grows only when the server says so.
    let before = seen(&stage.client.sim, hull).len();
    for _ in 0..600 {
        stage.client.sim.tick();
    }
    assert_eq!(seen(&stage.client.sim, hull).len(), before);
    let views = stage.client.sim.ballast_flora_views();
    assert!(views[0].branches.iter().all(|b| b.steps == (1.0, 1.0)));
    // Somebody who comes late sees the same.
    let start = {
        let mut start = Layouts::new(&stage::content(&scene.prefabs, CharacterPrefabs::default()));
        start.add_submarine(&scene.world.submarines[0]);
        scene.layouts(&mut start);
        start
    };
    let late: Listener = stage.latecomer(&scene.world, &|| scene.sim(), &start);
    assert_alike(&stage.server, &late.sim, hull, 1.0);
}

#[test]
fn a_flora_is_hurt_and_dies_on_the_client_when_the_server_says_so() {
    let scene = Scene::new();
    let (mut stage, hull) = infected(&scene);
    stage.server.ballast_flora_growth_warp(60);
    stage.play(3.0);
    let find = |sim: &Simulation, id: i32| {
        let branches = sim.ballast_flora_branches(hull);
        branches.iter().position(|b| b.id == id)
    };
    // A tool on the client shows damage and does none.
    let branches = stage.server.ballast_flora_branches(hull);
    let last = branches.iter().rfind(|b| !b.is_root_growth).expect("one");
    let id = last.id;
    let client = &mut stage.client.sim;
    client.take_ballast_flora_events();
    let k = find(client, id).expect("the branch");
    client.damage_ballast_flora_branch(hull, k, 500.0, AttackType::Fire);
    assert_eq!(client.ballast_flora_branches(hull)[k].health(), 50.0);
    client.tick();
    let events = client.take_ballast_flora_events();
    let sparks = |e: &FloraEvent| matches!(e, FloraEvent::Damage { .. });
    assert!(events.iter().any(sparks), "{events:?}");
    // The server's word counts.
    let k = find(&stage.server, id).expect("the branch");
    let server = &mut stage.server;
    server.damage_ballast_flora_branch(hull, k, 20.0, AttackType::Fire);
    stage.play(1.1);
    let k = find(&stage.client.sim, id).expect("the branch");
    let health = stage.client.sim.ballast_flora_branches(hull)[k].health();
    assert!((25.0..=40.0).contains(&health), "{health}");
    // A branch burns away; what hangs on it goes with it as on the server.
    let k = find(&stage.server, id).expect("the branch");
    let server = &mut stage.server;
    server.damage_ballast_flora_branch(hull, k, 500.0, AttackType::Fire);
    stage.pass();
    assert_eq!(find(&stage.client.sim, id), None);
    let events = stage.client.sim.take_ballast_flora_events();
    let falls = |e: &FloraEvent| matches!(e, FloraEvent::Death { .. });
    assert!(events.iter().any(falls), "{events:?}");
    assert_alike(&stage.server, &stage.client.sim, hull, 1.0);
    // Without its root it is dead, withers and is gone.
    let server = &mut stage.server;
    server.damage_ballast_flora_branch(hull, 0, 500.0, AttackType::Fire);
    stage.play(2.0);
    assert!(stage.client.sim.ballast_floras()[0].dead);
    assert_alike(&stage.server, &stage.client.sim, hull, f32::INFINITY);
    let mut seconds = 0;
    while !stage.server.ballast_floras().is_empty() {
        stage.play(10.0);
        seconds += 10;
        assert!(seconds < 600, "it never withers");
    }
    assert!(stage.client.sim.ballast_floras().is_empty());
    // The next one is another one.
    let (_, _, again) = stage.server.ballast_flora_infect(None).expect("a pump");
    assert_eq!(again, hull);
    stage.play(1.0);
    assert_alike(&stage.server, &stage.client.sim, hull, 1.0);
}

/// The parent of a new branch goes over the wire twice: by its id, and by its place in the list,
/// which is where an original client looks for it.
#[test]
fn a_new_branch_names_the_place_of_its_parent() {
    let scene = Scene::new();
    let (mut stage, _) = infected(&scene);
    stage.server.ballast_flora_growth_warp(80);
    stage.play(3.0);
    let mut list = vec![1];
    let mut grown = 0;
    for (_, event) in &stage.client.heard {
        let EntityEventBody::Hull(HullEvent::Flora(event)) = event else {
            continue;
        };
        use abyssal_net::map_events::FloraChange as F;
        match &event.change {
            F::Branch(b) => {
                let place = usize::try_from(b.parent_index).expect("a parent");
                assert_eq!(list[place], b.parent);
                list.push(b.id);
                grown += 1;
            }
            F::BranchRemoved(id) => list.retain(|b| b != id),
            _ => {}
        }
    }
    assert!(grown > 20, "{grown}");
}

#[test]
fn level_objects_follow_the_servers_chance() {
    let scene = Scene::new();
    let mut stage = scene.stage();
    let plant = |sim: &Simulation| sim.level_objects()[1].triggered[0];
    let current = |sim: &Simulation| sim.net_level_object(0).expect("the current").triggers[0];
    // By itself a client decides neither how strong a current is nor when a plant lights up.
    for _ in 0..180 {
        stage.client.sim.tick();
    }
    assert!(!plant(&stage.client.sim));
    assert_eq!(current(&stage.client.sim).fluctuation, 1.0);
    let mut told = 0;
    for _ in 0..50 {
        stage.play(0.1);
        let here = current(&stage.client.sim).fluctuation;
        let there = current(&stage.server).fluctuation;
        assert!((here - there).abs() < 1.0 / 128.0, "{here} {there}");
        told += usize::from(here < 1.0);
    }
    assert!(told > 25, "{told}");
    assert!(plant(&stage.server) && plant(&stage.client.sim));
    // Not more often than twice a second for each.
    let of = |event: &EntityEventBody, n: i32| match event {
        EntityEventBody::LevelObject(e) => e.object == n,
        _ => false,
    };
    let heard = stage.client.heard.iter();
    let count = heard.filter(|(_, e)| of(e, 0)).count();
    assert!((3..=10).contains(&count), "{count}");
}

#[test]
fn a_crystal_breaks_when_the_server_says_so() {
    let scene = Scene::new();
    let mut stage = scene.stage();
    let blast = r#"<Explosion range="500" levelwalldamage="60"/>"#;
    let at = [15_000.0, -8000.0];
    let state = |sim: &Simulation| {
        let hidden = sim.level_objects()[2].hidden;
        (sim.net_level_object(2).expect("the crystal").health, hidden)
    };
    stage.client.sim.explode_at(blast, at, None);
    assert_eq!(state(&stage.client.sim), (1.0, false));
    stage.server.explode_at(blast, at, None);
    stage.play(1.0);
    let (health, hidden) = state(&stage.client.sim);
    assert!((health - 0.4).abs() < 0.01 && !hidden, "{health}");
    stage.server.explode_at(blast, at, None);
    stage.play(1.0);
    assert_eq!(state(&stage.server), (0.0, true));
    assert_eq!(state(&stage.client.sim), (0.0, true));
}

#[test]
fn moving_walls_are_told_every_five_seconds() {
    let scene = Scene::new();
    let mut stage = scene.stage();
    let wall = |x: f32, phase: f32| MovingWall {
        position: [x, -20.0],
        phase,
    };
    let there = Arc::new(Mutex::new(vec![wall(1.0, 0.5), wall(2.0, 6.0)]));
    let here = Arc::new(Mutex::new(vec![wall(9.0, 0.0), wall(9.0, 0.0)]));
    let server = Box::new(Walls(Arc::clone(&there)));
    stage.server.set_level_runtime(server);
    let client = Box::new(Walls(Arc::clone(&here)));
    stage.client.sim.set_level_runtime(client);
    stage.play(11.0);
    let told = here.lock().expect("lock").clone();
    for (a, b) in there.lock().expect("lock").iter().zip(&told) {
        assert_eq!(a.position, b.position);
        // 16 bits for the whole circle.
        assert!((a.phase - b.phase).abs() < 1e-3, "{a:?} {b:?}");
    }
    let of_level = |(id, _): &&(u16, EntityEventBody)| *id == LEVEL;
    let count = stage.client.heard.iter().filter(of_level).count();
    assert!((2..=3).contains(&count), "{count}");
}

#[test]
fn a_layer_shows_on_the_client() {
    let scene = Scene::new();
    let mut stage = scene.stage();
    let egg = scene.world.submarines[0].entities[5].id;
    assert!(stage.client.sim.hidden_by_layer(egg));
    assert!(stage.server.set_layer("nest", true));
    stage.pass();
    assert!(!stage.client.sim.hidden_by_layer(egg));
    assert!(stage.client.sim.physics().has_item_body(egg));
    assert!(stage.server.set_layer("nest", false));
    stage.pass();
    assert!(stage.client.sim.hidden_by_layer(egg));
}

/// The state of an object without synced parts is just its number.
#[test]
fn an_object_event_has_only_what_its_prefab_sends() {
    let scene = Scene::new();
    let sizes = [("Current", 10), ("Plant", 18), ("Crystal", 10)];
    let layouts: Vec<_> = { sizes.iter() }
        .map(|(name, _)| {
            let mut all = scene.objects.prefabs.iter();
            let prefab = all.find(|p| p.identifier.eq_ignore_ascii_case(name));
            object_layout(prefab.expect("prefab"))
        })
        .collect();
    let sim = scene.sim();
    for (k, (name, bits)) in sizes.iter().enumerate() {
        let state = sim.net_level_object(k).expect("an object");
        let event = abyssal_net::bridge::map::level_object_event(k, &layouts[k], &state);
        let Some(EntityEventBody::LevelObject(event)) = event else {
            panic!("no event of an object");
        };
        let mut w = BitWriter::new();
        event.write(&layouts, &mut w).expect("writes");
        // Two bits for a number up to three.
        assert_eq!(w.len_bits(), *bits, "{name}");
        let bytes = w.finish();
        let read = LevelObjectEvent::read(&layouts, &mut BitReader::new(&bytes));
        assert_eq!(read.expect("reads").object, event.object);
    }
}
