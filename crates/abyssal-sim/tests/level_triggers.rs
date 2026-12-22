// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level object triggers on hand-written fixtures: a current pushes a
//! submarine, spores infect its running ballast pump, plants set each other
//! off, a trap fires once.
//!
//! Rules: `docs/specs/level-objects.md` §3, §5.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::level_objects::{LevelObjectFile, LevelObjectPrefabs};
use abyssal_content::prefabs::ballast_flora::{BallastFloraPrefabs, FloraFile};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::sim::level_triggers::LevelObjectRecord;
use abyssal_sim::{SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-3000"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="ballastpump" tags="pump,ballast"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const FLORA: &str = r#"<BallastFloraBehavior identifier="testflora" name="Test flora">
  <BranchSprite type="Stem" sourcerect="0,0,1,1"/>
</BallastFloraBehavior>"#;

/// A wide body-less object per rule, sizes at scale 1.
const OBJECTS: &str = r#"<LevelObjects>
  <Current><Trigger radius="3000" triggeredby="Submarine" force="0,5" forcemode="Acceleration"
      forcevelocitylimit="200" camerashake="2"/></Current>
  <Spores><Trigger radius="3000" triggeredby="Submarine" infectidentifier="testflora"
      infectionchance="1"/></Spores>
  <Glow><Trigger radius="100" triggeredby="Character, OtherTrigger" staytriggereddelay="5"
      tags="glow" triggerothersdistance="1500" allowedothertriggertags="glow"/></Glow>
  <Trap><Trigger radius="100" triggeredby="Character" staytriggereddelay="1000" triggeronce="true">
      <Attack><Affliction identifier="blunttrauma" strength="30"/></Attack></Trigger></Trap>
</LevelObjects>"#;

/// A 640 × 640 tank on a floor wall with a powered, running ballast pump.
const TANK: &str = r#"<Submarine name="T" gameversion="1.15.40.0">
  <Hull ID="1" rect="0,640,640,640"/>
  <Structure ID="2" name="" identifier="wall" rect="0,0,640,16"/>
  <Item ID="10" name="" identifier="ballastpump" rect="310,40,20,20"><Pump flowpercentage="100"/>
    <ConnectionPanel><input name="power_in"><link w="12" i="0"/></input></ConnectionPanel></Item>
  <Item ID="11" name="" identifier="src" rect="600,40,8,8">
    <ConnectionPanel><output name="power"><link w="12" i="1"/></output></ConnectionPanel></Item>
  <Item ID="12" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
</Submarine>"#;

fn none(_: &str) -> Option<PathBuf> {
    None
}

fn leak(xml: &str) -> &'static Document {
    Box::leak(Box::new(Document::parse(xml).expect("xml")))
}

fn prefabs() -> MapPrefabs {
    let part = |xml, kind| PrefabFile {
        root: &leak(xml).root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    let mut prefabs = MapPrefabs::build(&[
        part(ITEMS, PrefabKind::Item),
        part(STRUCTURES, PrefabKind::Structure),
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs.ballast_flora = BallastFloraPrefabs::build(&[FloraFile {
        root: &leak(FLORA).root,
        priority: 0,
        folder: String::new(),
        resolve: &none,
    }]);
    prefabs
}

/// In-memory character files; lookups ignore case.
struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const DUMMY: &str = r#"<Character SpeciesName="Dummy" humanoid="true">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const DUMMY_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="40" impacttolerance="8" mainlimb="Torso">
  <collider radius="20" height="60"/>
  <limb id="0" type="Torso" radius="15" height="40"/>
  <limb id="1" type="Head" radius="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
</Ragdoll>"#;

const DUMMY_WALK: &str =
    r#"<DummyWalk animationtype="Walk" movementspeed="1" headposition="1.0" torsoposition="0.8"/>"#;

/// Hand-written afflictions (not the game's values).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="blunttrauma" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Dummy";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Dummy.xml"), DUMMY),
        (
            format!("{dir}/Ragdolls/DummyDefaultRagdoll.xml"),
            DUMMY_RAGDOLL,
        ),
        (format!("{dir}/Animations/DummyWalk.xml"), DUMMY_WALK),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(DUMMY).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(&files[0].0),
        vanilla: true,
    }];
    let aff: &'static Document =
        Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
    let reg = AfflictionPrefabs::build(&[AfflictionFile {
        root: &aff.root,
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    let prefabs = CharacterPrefabs::build_with_afflictions(&list, &fs, reg);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// The tank with objects (prefab name, position).
fn sim_with(objects: &[(&str, [f32; 2])]) -> Simulation {
    let prefabs = prefabs();
    let mut world = World::new();
    world
        .load_submarine(&leak(TANK).root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut options = SimOptions::default();
    options.physics.level_height = 100_000.0;
    let mut sim = Simulation::with_level(
        &world,
        &prefabs,
        options,
        Some(LevelSetup {
            info: LevelInfo {
                width: 200_000.0,
                height: 100_000.0,
                params_height: 100_000.0,
                bottom: -200_000.0,
                initial_depth: None,
            },
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        }),
    );
    let library = Arc::new(LevelObjectPrefabs::build(&[LevelObjectFile {
        root: &leak(OBJECTS).root,
        priority: 0,
        resolve: &none,
    }]));
    let records: Vec<LevelObjectRecord> = objects
        .iter()
        .map(|(name, p)| LevelObjectRecord {
            prefab: library
                .prefabs
                .iter()
                .position(|x| x.identifier.eq_ignore_ascii_case(name))
                .expect("prefab"),
            position: *p,
            scale: 1.0,
            rotation: 0.0,
            triggers: vec![*p],
        })
        .collect();
    sim.add_level_objects(&library, &records);
    sim
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

#[test]
fn a_current_carries_a_submarine_up_to_its_limit() {
    let mut still = sim_with(&[]);
    let mut pushed = sim_with(&[("Current", [320.0, 320.0])]);
    run(&mut still, 120);
    run(&mut pushed, 120);
    let y = |s: &Simulation| s.physics().submarine_world_position(0).expect("sub")[1];
    assert!(pushed.level_objects()[0].triggered[0]);
    assert!(
        y(&pushed) > y(&still) + 50.0,
        "{} {}",
        y(&pushed),
        y(&still)
    );
    // Out of reach nothing happens.
    let mut far = sim_with(&[("Current", [20_000.0, 0.0])]);
    run(&mut far, 120);
    assert!(!far.level_objects()[0].triggered[0]);
    assert_eq!(y(&far), y(&still));
    let flow = pushed.level_object_flow(0, [320.0, 320.0]);
    assert!(flow[1] > 0.0, "{flow:?}");
}

#[test]
fn spores_infect_a_running_ballast_pump() {
    let mut sim = sim_with(&[("Spores", [320.0, 320.0])]);
    // The first attempt comes after one second in the cloud.
    run(&mut sim, 30);
    assert!(sim.ballast_floras().is_empty());
    run(&mut sim, 60);
    let floras = sim.ballast_floras();
    assert_eq!(floras.len(), 1);
    assert_eq!(floras[0].prefab, "testflora");
    // Not a submarine that is immune, nor one outside the cloud.
    let mut sim = sim_with(&[("Spores", [320.0, 320.0])]);
    sim.set_immune_to_ballast_flora(0, true);
    run(&mut sim, 200);
    assert!(sim.ballast_floras().is_empty());
    let mut sim = sim_with(&[("Spores", [9000.0, 320.0])]);
    run(&mut sim, 200);
    assert!(sim.ballast_floras().is_empty());
}

#[test]
fn plants_set_each_other_off_and_fade() {
    let at = |x: f32| ("Glow", [x, -8000.0]);
    // The third is out of reach of the first but not of the second.
    let mut sim = sim_with(&[at(5000.0), at(6000.0), at(7400.0), at(12_000.0)]);
    let on = |s: &Simulation| -> Vec<bool> {
        s.level_objects().iter().map(|o| o.triggered[0]).collect()
    };
    run(&mut sim, 5);
    assert_eq!(on(&sim), [false; 4]);
    let characters = characters();
    let id = sim
        .spawn_character(&characters, "Dummy", [5000.0, -8000.0])
        .expect("spawns");
    run(&mut sim, 5);
    assert_eq!(on(&sim), [true, true, true, false]);
    assert!(sim.teleport_character(id, [40_000.0, -8000.0]));
    run(&mut sim, 60);
    assert_eq!(on(&sim), [true, true, true, false], "they stay on");
    run(&mut sim, 300);
    assert_eq!(on(&sim), [false; 4]);
}

/// §6.3: how far what is in a trigger moved since it came in.
#[test]
fn what_moves_through_a_plant_pushes_it() {
    let mut sim = sim_with(&[("Glow", [5000.0, -8000.0])]);
    let id = sim
        .spawn_character(&characters(), "Dummy", [5000.0, -8000.0])
        .expect("spawns");
    run(&mut sim, 5);
    assert!(sim.teleport_character(id, [5030.0, -8000.0]));
    run(&mut sim, 1);
    let objects = sim.level_objects();
    let [push] = objects[0].pushes.as_slice() else {
        panic!("one push expected: {objects:?}");
    };
    assert_eq!(push.at, [5000.0, -8000.0]);
    assert!((push.moved[0] - 30.0).abs() < 5.0, "{push:?}");
    assert!(sim.teleport_character(id, [40_000.0, -8000.0]));
    run(&mut sim, 5);
    assert!(sim.level_objects()[0].pushes.is_empty());
}

#[test]
fn a_trap_hurts_once_and_stays_sprung() {
    let mut sim = sim_with(&[("Trap", [5000.0, -8000.0])]);
    let characters = characters();
    let id = sim
        .spawn_character(&characters, "Dummy", [5000.0, -8000.0])
        .expect("spawns");
    run(&mut sim, 5);
    let hurt = |s: &Simulation| s.character_health(id).expect("health").vitality_read();
    let once = hurt(&sim);
    assert!(once < 100.0, "{once}");
    assert!(sim.level_objects()[0].triggered[0]);
    run(&mut sim, 60);
    assert!((hurt(&sim) - once).abs() < 1.0, "{} {once}", hurt(&sim));
    assert!(sim.level_objects()[0].triggered[0]);
}
