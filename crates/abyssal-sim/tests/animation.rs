// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Animation controllers on hand-written characters
//! (`docs/specs/animation.md` §21 test plan): a small humanoid standing,
//! walking, running, turning, crouching, swimming and climbing, and a small
//! fish swimming.

use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs, LimbType};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::{Animator, LadderGrip, MovementInput, Ragdoll};
use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::sim::{CharacterEvent, CharacterSnapshot, EntityIndex};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

/// A small humanoid: torso, head, waist, two thigh/shin/foot chains, two
/// upper-arm/forearm/hand chains, a standing and a crouching collider.
/// Proportions: feet at 0, knees 0.5 m, hips 0.9 m, torso 1.25 m, head
/// 1.72 m.
const WALKER_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" radius="12" height="40" density="10"/>
  <limb id="1" type="Head" radius="12" density="10"/>
  <limb id="2" type="Waist" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
</Ragdoll>"#;

const WALKER_WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70"/>"#;

const WALKER_RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const WALKER_CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" extraheadanglewhenstationary="0.2"
  extratorsoanglewhenstationary="0.4" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const WALKER_SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1" fixedheadangle="false"/>"#;

const WALKER_SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5" fixedheadangle="false"/>"#;

/// A swimmer that turns: horizontal sprites, one tail that turns with the
/// sheet and a leg that only mirrors (`flip="false"`).
const TURNER: &str = r#"<Character SpeciesName="Turner" humanoid="false">
  <health vitality="50"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const TURNER_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="25" height="60"/>
  <limb id="0" type="Torso" radius="20" density="10" flip="true"/>
  <limb id="1" type="Tail" width="40" height="14" density="10" flip="true"/>
  <limb id="2" type="RightLeg" width="16" height="6" density="5" flip="false"/>
  <joint limb1="0" limb2="1" limb1anchor="-20,0" limb2anchor="18,0" limitenabled="false"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-18" limb2anchor="0,3" limitenabled="false"/>
</Ragdoll>"#;

const TURNER_SWIM_FAST: &str = r#"<TurnerSwimFast animationtype="SwimFast" movementspeed="6"
  steertorque="20" waveamplitude="0" wavelength="60" torsotorque="50" headtorque="30"
  torsoangle="90" flip="true" flipdelay="0" flipcooldown="1" mirror="true" mirrorlerp="true"/>"#;

const TURNER_SWIM: &str = r#"<TurnerSwimSlow animationtype="SwimSlow" movementspeed="3"
  steertorque="20" waveamplitude="0" wavelength="60" torsotorque="50" headtorque="30"
  torsoangle="90" flip="true" flipdelay="0" flipcooldown="1" mirror="true" mirrorlerp="true"/>"#;

const FISH: &str = r#"<Character SpeciesName="Finny" humanoid="false">
  <health vitality="50"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

/// A small fish laid out along +x (head to the right): torso, head, two
/// tail limbs, one fin foot. Its collider turns −90° to swim right.
const FISH_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="25" height="60"/>
  <limb id="0" type="Torso" radius="20" density="10"/>
  <limb id="1" type="Head" radius="16" density="10"/>
  <limb id="2" type="Tail" width="40" height="14" density="10"/>
  <limb id="3" type="Tail" width="40" height="10" density="10"/>
  <limb id="4" type="RightFoot" width="16" height="6" density="5"/>
  <joint limb1="0" limb2="1" limb1anchor="20,0" limb2anchor="-14,0" lowerlimit="-30" upperlimit="30"/>
  <joint limb1="0" limb2="2" limb1anchor="-20,0" limb2anchor="18,0" lowerlimit="-45" upperlimit="45"/>
  <joint limb1="2" limb2="3" limb1anchor="-18,0" limb2anchor="18,0" lowerlimit="-45" upperlimit="45"/>
  <joint limb1="0" limb2="4" limb1anchor="0,-18" limb2anchor="0,3" lowerlimit="-30" upperlimit="30"/>
</Ragdoll>"#;

const FISH_SWIM_SLOW: &str = r#"<FinnySwimSlow animationtype="SwimSlow" movementspeed="3"
  steertorque="20" waveamplitude="10" wavelength="60" torsotorque="50" headtorque="30"
  tailtorque="40" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"
  footangles="4:1.2" foottorque="5"/>"#;

const FISH_SWIM_FAST: &str = r#"<FinnySwimFast animationtype="SwimFast" movementspeed="6"
  steertorque="30" waveamplitude="15" wavelength="80" torsotorque="60" headtorque="40"
  tailtorque="50" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker/Walker.xml"), WALKER),
        (
            format!("{dir}/Walker/Ragdolls/WalkerDefaultRagdoll.xml"),
            WALKER_RAGDOLL,
        ),
        (
            format!("{dir}/Walker/Animations/WalkerWalk.xml"),
            WALKER_WALK,
        ),
        (format!("{dir}/Walker/Animations/WalkerRun.xml"), WALKER_RUN),
        (
            format!("{dir}/Walker/Animations/WalkerCrouch.xml"),
            WALKER_CROUCH,
        ),
        (
            format!("{dir}/Walker/Animations/WalkerSwimSlow.xml"),
            WALKER_SWIM_SLOW,
        ),
        (
            format!("{dir}/Walker/Animations/WalkerSwimFast.xml"),
            WALKER_SWIM_FAST,
        ),
        (format!("{dir}/Finny/Finny.xml"), FISH),
        (
            format!("{dir}/Finny/Ragdolls/FinnyDefaultRagdoll.xml"),
            FISH_RAGDOLL,
        ),
        (
            format!("{dir}/Finny/Animations/FinnySwimSlow.xml"),
            FISH_SWIM_SLOW,
        ),
        (
            format!("{dir}/Finny/Animations/FinnySwimFast.xml"),
            FISH_SWIM_FAST,
        ),
        (format!("{dir}/Turner/Turner.xml"), TURNER),
        (
            format!("{dir}/Turner/Ragdolls/TurnerDefaultRagdoll.xml"),
            TURNER_RAGDOLL,
        ),
        (
            format!("{dir}/Turner/Animations/TurnerSwimSlow.xml"),
            TURNER_SWIM,
        ),
        (
            format!("{dir}/Turner/Animations/TurnerSwimFast.xml"),
            TURNER_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let docs: Vec<(&'static Document, String)> = [
        (WALKER, &files[0].0),
        (FISH, &files[7].0),
        (TURNER, &files[11].0),
    ]
    .iter()
    .map(|(t, p)| {
        (
            &*Box::leak(Box::new(Document::parse(t).expect("character"))),
            (*p).clone(),
        )
    })
    .collect();
    let list: Vec<CharacterFile<'_>> = docs
        .iter()
        .map(|(d, path)| CharacterFile {
            root: &d.root,
            priority: 0,
            package: "Test",
            file: path.trim_start_matches('/').to_owned(),
            path: PathBuf::from(path),
            vanilla: true,
        })
        .collect();
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <stairsright identifier="stairs" stairdirection="Right" width="400" height="200"><Sprite texture="s.png" sourcerect="0,0,400,200"/></stairsright>
</prefabs>"#;

fn map_prefabs() -> MapPrefabs {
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

/// One wide room (x −1000…1000, y −200…200, floor at −200) with `water`
/// px² of water.
fn hall(water: f32) -> Simulation {
    hall_with(water, "")
}

/// [`hall`] with more structures.
fn hall_with(water: f32, extra: &str) -> Simulation {
    let prefabs = map_prefabs();
    let xml = format!(
        r#"<Submarine name="Hall" gameversion="1.15.40.0">
  <Hull ID="1" rect="-1000,200,2000,400" water="{water}"/>
  <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>{extra}
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn snap(sim: &Simulation, id: EntityId) -> CharacterSnapshot {
    sim.snapshot()
        .characters
        .into_iter()
        .find(|c| c.id == id)
        .expect("character in snapshot")
}

fn limb(c: &CharacterSnapshot, t: LimbType) -> [f32; 2] {
    c.limbs
        .iter()
        .find(|l| l.limb_type == t)
        .map(|l| l.body.position)
        .expect("limb")
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

fn finite(c: &CharacterSnapshot) -> bool {
    c.limbs
        .iter()
        .all(|l| l.body.position.iter().all(|v| v.is_finite()) && l.body.rotation.is_finite())
}

/// Head above torso above waist above knees above feet, everything near
/// the collider horizontally.
fn upright(c: &CharacterSnapshot) -> Result<(), String> {
    let order = [
        LimbType::Head,
        LimbType::Torso,
        LimbType::Waist,
        LimbType::LeftLeg,
        LimbType::LeftFoot,
    ];
    let ys: Vec<f32> = order.iter().map(|&t| limb(c, t)[1]).collect();
    if ys.windows(2).any(|w| w[0] <= w[1]) {
        return Err(format!("not upright: {order:?} at {ys:?}"));
    }
    for l in &c.limbs {
        let dx = (l.body.position[0] - c.collider.position[0]).abs();
        if dx > 80.0 {
            return Err(format!("limb {} is {dx:.0} px from the collider", l.index));
        }
    }
    Ok(())
}

const FLOOR: f32 = -200.0;

fn walker(sim: &mut Simulation, x: f32) -> EntityId {
    let prefabs = characters();
    sim.spawn_character(&prefabs, "Walker", [x, FLOOR + 115.0])
        .expect("spawn")
}

fn input(f: impl FnOnce(&mut MovementInput)) -> Option<MovementInput> {
    let mut i = MovementInput::default();
    f(&mut i);
    Some(i)
}

#[test]
fn a_human_stands_still_in_pose() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 300);
    let c = snap(&sim, id);
    assert!(finite(&c));
    assert!(c.on_ground && !c.in_water, "{c:?}");
    // The collider floats with its bottom 0.70 m above the floor.
    let bottom = c.collider.position[1] - 15.0 - 25.0;
    assert!(
        (bottom - (FLOOR + 70.0)).abs() < 5.0,
        "collider bottom {bottom}"
    );
    for l in &c.limbs {
        eprintln!(
            "standing {:?}: ({:.1}, {:.1}) {:.2} rad",
            l.limb_type,
            l.body.position[0],
            l.body.position[1] - FLOOR,
            l.body.rotation
        );
    }
    upright(&c).unwrap_or_else(|e| panic!("{e}"));
    let torso = limb(&c, LimbType::Torso)[1] - FLOOR;
    let head = limb(&c, LimbType::Head)[1] - FLOOR;
    assert!(
        (torso - 125.0).abs() < 15.0,
        "torso {torso} px above the floor"
    );
    assert!(
        (head - 170.0).abs() < 15.0,
        "head {head} px above the floor"
    );
    // The arms hang.
    for t in [LimbType::LeftHand, LimbType::RightHand] {
        let y = limb(&c, t)[1] - FLOOR;
        assert!(y < torso && y > 50.0, "{t:?} {y} px above the floor");
    }
    for t in [LimbType::LeftFoot, LimbType::RightFoot] {
        let y = limb(&c, t)[1] - FLOOR;
        assert!(y > -2.0 && y < 25.0, "{t:?} {y} px above the floor");
    }
    // Standing still does not drift or advance the cycle.
    assert!(c.collider.position[0].abs() < 5.0, "{:?}", c.collider);
    let (_, rd) = sim.character(id).expect("c");
    assert_eq!(rd.anim.walk_pos, 0.0);
}

#[test]
fn a_human_walks_right_and_steps() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, -600.0);
    run(&mut sim, 60);
    assert!(sim.set_character_input(id, input(|i| i.right = true)));
    let x0 = snap(&sim, id).collider.position[0];
    let mut steps = Vec::new();
    for _ in 0..180 {
        sim.tick();
        for e in sim.take_character_events() {
            if let CharacterEvent::Step { limb, .. } = e {
                steps.push(limb);
            }
        }
    }
    let c = snap(&sim, id);
    assert!(finite(&c));
    let dx = c.collider.position[0] - x0;
    // 3 s at 1.5 m/s, minus the start-up (35 % of the gap per tick).
    assert!(dx > 420.0 && dx < 450.0, "walked {dx} px");
    let (_, rd) = sim.character(id).expect("c");
    assert!((rd.movement.x - 1.5).abs() < 1e-3, "{:?}", rd.movement);
    // 3° per tick per m/s: −0.0785 rad per tick at full speed.
    assert!(
        rd.anim.walk_pos < -13.0 && rd.anim.walk_pos > -14.2,
        "phase {}",
        rd.anim.walk_pos
    );
    assert_eq!(rd.dir, 1.0);
    // A step every half cycle (π), alternating feet (left id 5, right id
    // 8), right first.
    assert_eq!(steps.len(), 4, "{steps:?}");
    assert_eq!(steps[0], 8);
    assert!(steps.windows(2).all(|w| w[0] != w[1]), "{steps:?}");
    upright(&c).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn running_is_faster_and_turning_flips() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    assert!(sim.set_character_input(
        id,
        input(|i| {
            i.left = true;
            i.run = true;
        })
    ));
    let x0 = snap(&sim, id).collider.position[0];
    run(&mut sim, 60);
    let c = snap(&sim, id);
    assert_eq!(c.dir, -1.0, "turned left");
    let dx = x0 - c.collider.position[0];
    assert!(dx > 300.0, "ran {dx} px in 1 s");
    let (_, rd) = sim.character(id).expect("c");
    assert!(rd.movement.x < -3.9, "{:?}", rd.movement);
    assert!(finite(&c));
    upright(&c).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn crouching_switches_the_collider_and_lowers_the_body() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 120);
    let torso0 = limb(&snap(&sim, id), LimbType::Torso)[1];
    assert!(sim.set_character_input(id, input(|i| i.crouch = true)));
    run(&mut sim, 120);
    let (_, rd) = sim.character(id).expect("c");
    assert_eq!(rd.active_collider, 1);
    assert!(rd.anim.crouching);
    let c = snap(&sim, id);
    let torso = limb(&c, LimbType::Torso)[1];
    // Crouch torso height 1.0 − 0.2 stationary drop vs 1.25 standing.
    assert!(torso < torso0 - 30.0, "torso {torso0} → {torso}");
    assert!(sim.set_character_input(id, input(|_| {})));
    run(&mut sim, 60);
    assert_eq!(sim.character(id).expect("c").1.active_collider, 0);
}

#[test]
fn a_human_swims_in_water() {
    // Full room.
    let mut sim = hall(2000.0 * 400.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 30);
    assert!(snap(&sim, id).in_water);
    assert!(sim.set_character_input(id, input(|i| i.right = true)));
    let x0 = snap(&sim, id).collider.position[0];
    let leg0 = sim.character(id).expect("c").1.anim.leg_cycle;
    run(&mut sim, 180);
    let c = snap(&sim, id);
    assert!(finite(&c));
    let (_, rd) = sim.character(id).expect("c");
    assert!(rd.anim.swimming);
    let dx = c.collider.position[0] - x0;
    assert!(dx > 100.0, "swam {dx} px");
    assert!(rd.anim.leg_cycle > leg0 + 10.0, "legs kick");
    // The collider steers its head along the motion (−90° = facing right).
    let a = c.collider.rotation;
    assert!(a < -0.5 && a > -2.5, "collider angle {a}");
}

#[test]
fn a_human_climbs_a_ladder() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    let y0 = snap(&sim, id).collider.position[1];
    let ladder = LadderGrip {
        left: -20.0,
        top: 190.0,
        width: 40.0,
        height: 358.0,
        sub: None,
    };
    assert!(sim.set_character_ladder(id, Some(ladder)));
    assert!(sim.set_character_input(id, input(|i| i.up = true)));
    run(&mut sim, 90);
    let c = snap(&sim, id);
    assert!(finite(&c));
    let (_, rd) = sim.character(id).expect("c");
    assert!(rd.anim.state.climbing());
    assert!(
        c.collider.position[1] > y0 + 30.0,
        "climbed {y0} → {}",
        c.collider.position[1]
    );
    // Sideways input lets go.
    assert!(sim.set_character_input(id, input(|i| i.left = true)));
    run(&mut sim, 2);
    assert!(!sim.character(id).expect("c").1.anim.state.climbing());
}

#[test]
fn a_fish_swims_forward() {
    let mut sim = hall(0.0);
    let prefabs = characters();
    // Open water far from the submarine.
    let id = sim
        .spawn_character(&prefabs, "Finny", [0.0, -5000.0])
        .expect("spawn");
    run(&mut sim, 10);
    assert!(sim.set_target_movement(id, [3.0, 0.0]));
    let x0 = snap(&sim, id).collider.position[0];
    run(&mut sim, 300);
    let c = snap(&sim, id);
    assert!(finite(&c));
    assert!(c.in_water && c.submarine.is_none());
    let dx = c.collider.position[0] - x0;
    eprintln!("fish: {dx:.0} px, collider {:?}", c.collider);
    // 5 s at up to 3 m/s.
    assert!(dx > 1000.0 && dx < 1600.0, "swam {dx} px");
    // Heading right: collider at −90°, torso (main limb) near the collider
    // and pointing along the motion.
    let a = c.collider.rotation;
    assert!(
        (a + std::f32::consts::FRAC_PI_2).abs() < 0.3,
        "collider angle {a}"
    );
    let torso = limb(&c, LimbType::Torso);
    let d = (torso[0] - c.collider.position[0]).hypot(torso[1] - c.collider.position[1]);
    assert!(d < 40.0, "torso {d} px from the collider");
    let head = limb(&c, LimbType::Head);
    assert!(head[0] > torso[0], "head leads: {head:?} vs {torso:?}");
    let (_, rd) = sim.character(id).expect("c");
    assert!(rd.anim.walk_pos > 0.0 && rd.anim.walk_pos < std::f32::consts::TAU);
}

#[test]
fn a_human_falls_prone_when_stunned_and_gets_up() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    assert!(sim.set_character_stun(id, 1.0, false));
    run(&mut sim, 60);
    let c = snap(&sim, id);
    let head = limb(&c, LimbType::Head)[1] - FLOOR;
    assert!(head < 120.0, "fell: head {head} px above the floor");
    run(&mut sim, 240);
    let c = snap(&sim, id);
    assert!(finite(&c));
    let head = limb(&c, LimbType::Head)[1] - FLOOR;
    assert!(head > 150.0, "stood up: head {head} px above the floor");
}

/// Writes the animation state between ticks.
fn anim(sim: &mut Simulation, id: EntityId, f: impl FnOnce(&mut Animator)) {
    let e = sim.world().resource::<EntityIndex>().get(id).expect("e");
    let mut rd = sim.world_mut().get_mut::<Ragdoll>(e).expect("ragdoll");
    f(&mut rd.anim);
}

/// Aim held during a flip lock counts as aiming (`animation.md` §6.6), so
/// no weapon is needed here.
fn hold_aim(sim: &mut Simulation, id: EntityId) {
    anim(sim, id, |a| a.flip_lock_until = 1e9);
    let mut i = InteractionInput::default();
    i.aim.held = true;
    assert!(sim.set_interaction_input(id, i));
}

/// The body angle of a limb.
fn angle(c: &CharacterSnapshot, t: LimbType) -> f32 {
    c.limbs
        .iter()
        .find(|l| l.limb_type == t)
        .map(|l| l.body.rotation)
        .expect("limb")
}

/// Two rooms above each other, joined by an open hatch; `lower` and `upper`
/// are their water volumes.
fn shaft(lower: f32, upper: f32) -> Simulation {
    let prefabs = map_prefabs();
    let xml = format!(
        r#"<Submarine name="Shaft" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,0,400,400" water="{lower}"/>
  <Hull ID="2" rect="-200,416,400,416" water="{upper}"/>
  <Gap ID="3" rect="-100,8,200,16" horizontal="false"/>
  <Structure ID="4" name="" identifier="wall" rect="-216,-400,432,32"/>
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// `animation.md` §9 step 1 (audit M3): under a ceiling with an open hatch
/// into a flooded room the surface is the upper room's: the swimmer gets
/// through.
#[test]
fn a_swimmer_leaves_a_flooded_room_through_the_hatch() {
    let mut sim = shaft(400.0 * 400.0, 400.0 * 416.0);
    let prefabs = characters();
    let id = sim
        .spawn_character(&prefabs, "Walker", [0.0, -150.0])
        .expect("spawn");
    run(&mut sim, 30);
    assert!(sim.set_character_input(id, input(|i| i.up = true)));
    run(&mut sim, 420);
    let y = snap(&sim, id).collider.position[1];
    assert!(y > 60.0, "stuck under the hatch at {y}");
}

/// §9 step 3 (M5, M15): aiming in water turns the body to the cursor, also
/// while floating still.
#[test]
fn aiming_in_water_turns_the_body_to_the_cursor() {
    let mut sim = hall(2000.0 * 400.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    assert!(sim.set_character_input(id, input(|_| {})));
    hold_aim(&mut sim, id);
    let mut angles = Vec::new();
    for up in [300.0, -300.0] {
        for _ in 0..240 {
            let p = snap(&sim, id).collider.position;
            assert!(sim.set_character_cursor(id, Some([p[0] + 300.0, p[1] + up])));
            sim.tick();
        }
        angles.push(snap(&sim, id).collider.rotation);
    }
    // 45° and −45° to the cursor, less the 45° offset.
    let quarter = std::f32::consts::FRAC_PI_4;
    assert!((angles[0]).abs() < 0.35, "{angles:?}");
    assert!((angles[1] + 2.0 * quarter).abs() < 0.35, "{angles:?}");
}

/// §15 step 4 (M10): turning while crouched mirrors the legs left–right
/// about the torso, whatever its lean.
#[test]
fn turning_while_crouched_mirrors_the_legs() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    assert!(sim.set_character_input(id, input(|i| i.crouch = true)));
    run(&mut sim, 120);
    let before = snap(&sim, id);
    let lean = angle(&before, LimbType::Torso);
    assert!(lean.abs() > 0.2, "the crouched torso leans: {lean}");
    assert!(sim.set_character_facing(id, -1.0));
    sim.tick();
    let after = snap(&sim, id);
    assert_eq!(after.dir, -1.0);
    let (a, b) = (
        limb(&before, LimbType::Torso),
        limb(&after, LimbType::Torso),
    );
    for t in [LimbType::LeftThigh, LimbType::RightThigh, LimbType::LeftLeg] {
        let (p, q) = (limb(&before, t), limb(&after, t));
        let (dx, dy) = (p[0] - a[0] + q[0] - b[0], p[1] - a[1] - q[1] + b[1]);
        assert!(
            dx.hypot(dy) < 12.0,
            "{t:?}: {p:?} → {q:?}, torso {a:?} → {b:?}"
        );
    }
}

/// §4.3 (M21): the crouch flag follows the key in the air too.
#[test]
fn the_crouch_key_works_in_the_air() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    assert!(sim.set_character_input(id, input(|i| i.crouch = true)));
    run(&mut sim, 30);
    assert!(sim.teleport_character(id, [0.0, 100.0]));
    run(&mut sim, 2);
    assert!(!snap(&sim, id).on_ground);
    assert!(sim.set_character_input(id, input(|_| {})));
    run(&mut sim, 2);
    let (_, rd) = sim.character(id).expect("c");
    assert!(!rd.on_ground && !rd.anim.crouching);
}

/// §4.1 (M28): who holds on to a rope does not run.
#[test]
fn a_rope_in_the_hands_forbids_running() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    let running = input(|i| {
        i.right = true;
        i.run = true;
    });
    assert!(sim.set_character_input(id, running));
    sim.tick();
    assert_eq!(sim.character(id).expect("c").1.target_movement.x, 4.0);
    anim(&mut sim, id, |a| a.hand.rope = true);
    sim.tick();
    assert_eq!(sim.character(id).expect("c").1.target_movement.x, 1.5);
}

/// §10 step 6 (M19): with both feet lost the body stays at the ladder.
#[test]
fn a_climber_without_feet_stays_at_the_ladder() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 60.0);
    run(&mut sim, 30);
    for joint in [4, 7] {
        assert!(sim.sever_joint(id, joint).is_some());
    }
    let ladder = LadderGrip {
        left: -20.0,
        top: 190.0,
        width: 40.0,
        height: 358.0,
        sub: None,
    };
    assert!(sim.set_character_ladder(id, Some(ladder)));
    assert!(sim.set_character_input(id, input(|_| {})));
    run(&mut sim, 60);
    let x = snap(&sim, id).collider.position[0];
    assert!(x.abs() < 25.0, "pulled to the ladder: {x}");
}

/// §16.6 and `ragdoll.md` §11 (M11, M12, M14): a turning swimmer jumps with
/// its bodies and glides in the picture; its leg mirrors without the half
/// turn of the sheet, and the body keeps up with its collider.
#[test]
fn a_turning_swimmer_mirrors_and_glides() {
    let mut sim = hall(0.0);
    let id = sim
        .spawn_character(&characters(), "Turner", [0.0, -5000.0])
        .expect("spawn");
    run(&mut sim, 10);
    assert!(sim.set_target_movement(id, [3.0, 0.0]));
    run(&mut sim, 200);
    let c = snap(&sim, id);
    assert_eq!(c.dir, 1.0);
    // The point that pulls the main limb keeps up with the collider (5 px
    // per tick): it goes on from its last place, not from the limb.
    let (_, rd) = sim.character(id).expect("c");
    let main = &rd.limbs[rd.main_limb().expect("main")];
    let target = abyssal_sim::sim::characters::anim::pull_target(sim.physics().solver(), main)
        .expect("pull target");
    let behind = (target.x * 100.0 - c.collider.position[0])
        .hypot(target.y * 100.0 - c.collider.position[1]);
    assert!(behind < 12.0, "the pull target trails by {behind} px");
    assert!(sim.set_target_movement(id, [-3.0, 0.0]));
    let mut before = snap(&sim, id);
    let turned = (0..200).any(|_| {
        before = snap(&sim, id);
        sim.tick();
        snap(&sim, id).dir < 0.0
    });
    assert!(turned, "it turns");
    let bodies = |sim: &Simulation| abyssal_sim::sim::characters::snapshot(sim.world())[0].clone();
    let apart = |sim: &Simulation| {
        let (drawn, body) = (snap(sim, id), bodies(sim));
        let (a, b) = (limb(&drawn, LimbType::Tail), limb(&body, LimbType::Tail));
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    let wrap = |a: f32| {
        (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
    };
    let leg = wrap(angle(&bodies(&sim), LimbType::RightLeg) + angle(&before, LimbType::RightLeg));
    assert!(
        leg.abs() < 1.5,
        "the leg's angle is negated, not turned: {leg}"
    );
    let first = apart(&sim);
    assert!(first > 20.0, "the drawn tail starts where it was: {first}");
    run(&mut sim, 12);
    let later = apart(&sim);
    assert!(later < 0.2 * first, "{first} → {later}");
}

/// §12.2 (M6): a crouched body that rests aims from a lower point.
#[test]
fn a_crouched_character_aims_from_lower_down() {
    let mut sim = hall(0.0);
    let id = walker(&mut sim, 0.0);
    run(&mut sim, 60);
    let above = |sim: &Simulation| {
        let (_, rd) = sim.character(id).expect("c");
        let solver = sim.physics().solver();
        let (_, at, _) =
            abyssal_sim::sim::weapons::hold::aim_source_in(rd, solver).expect("aim source");
        at.y - rd.collider_pose(solver).expect("collider").position.y
    };
    assert!((above(&sim) - 0.25).abs() < 1e-4);
    assert!(sim.set_character_input(id, input(|i| i.crouch = true)));
    run(&mut sim, 60);
    // Half the crouch collider, less 0.15 and the 0.2 of the stance.
    assert!((above(&sim) - (0.1 - 0.35)).abs() < 1e-4, "{}", above(&sim));
    assert!(sim.set_character_input(
        id,
        input(|i| {
            i.crouch = true;
            i.right = true;
        })
    ));
    run(&mut sim, 2);
    assert!((above(&sim) - (0.1 - 0.15)).abs() < 1e-4, "{}", above(&sim));
}

/// `ragdoll.md` §6.3 (M29): stairs count only under the feet, not when the
/// character falls over them.
#[test]
fn stairs_count_only_when_stood_on() {
    let mut sim = hall_with(
        0.0,
        r#"<Structure ID="3" name="" identifier="stairs" rect="-200,0,400,200"/>"#,
    );
    let id = walker(&mut sim, -600.0);
    run(&mut sim, 10);
    assert!(sim.teleport_character(id, [-60.0, 190.0]));
    let mut stood = false;
    for _ in 0..240 {
        sim.tick();
        let (_, rd) = sim.character(id).expect("c");
        if !rd.on_ground {
            assert_eq!(rd.stairs, None, "in the air");
        }
        stood |= rd.on_ground && rd.stairs.is_some();
    }
    let at = snap(&sim, id).collider.position;
    assert!(stood, "it lands on the stairs: {at:?}");
}

/// §10 step 9 (M27): on a ladder outside a moving submarine the climber is
/// carried along.
#[test]
fn a_moving_submarine_carries_an_outside_climber() {
    let rise = |sub: Option<usize>| {
        let mut sim = hall(0.0);
        let id = sim
            .spawn_character(&characters(), "Walker", [3000.0, 0.0])
            .expect("spawn");
        let ladder = LadderGrip {
            left: 2980.0,
            top: 1000.0,
            width: 40.0,
            height: 2000.0,
            sub,
        };
        assert!(sim.set_character_ladder(id, Some(ladder)));
        assert!(sim.set_character_input(id, input(|_| {})));
        for _ in 0..30 {
            sim.world_mut()
                .resource_mut::<abyssal_sim::sim::Physics>()
                .0
                .set_submarine_velocity(0, abyssal_physics::Vec2::new(0.0, 1.0));
            sim.tick();
        }
        snap(&sim, id).collider.position[1]
    };
    let (with, without) = (rise(Some(0)), rise(None));
    assert!(with > without + 20.0, "{with} against {without}");
}
