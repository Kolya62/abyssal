// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character ragdolls in hand-written submarines (`docs/specs/ragdoll.md`
//! §16 test plan).

use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::Vec2;
use abyssal_sim::sim::{CharacterEvent, CharacterSnapshot, HullState, Physics};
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

const DUMMY: &str = r#"<Character SpeciesName="Dummy" humanoid="true" deadbuoyancymultiplier="1.5">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

/// Capsule torso, circle head, rectangle arm; a revolute joint −30…60° and
/// a weld; two colliders (§16).
const DUMMY_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="40" impacttolerance="8" mainlimb="Torso">
  <collider radius="20" height="60"/>
  <collider radius="20" height="30" name="Crouch"/>
  <limb id="0" type="Torso" radius="15" height="40"/>
  <limb id="1" type="Head" radius="12"/>
  <limb id="2" type="LeftArm" width="10" height="40" pullpos="0,10"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
  <joint limb1="0" limb2="2" limb1anchor="0,20" limb2anchor="0,18" weldjoint="true"/>
</Ragdoll>"#;

const DUMMY_WALK: &str =
    r#"<DummyWalk animationtype="Walk" movementspeed="1" headposition="1.0" torsoposition="0.8"/>"#;

/// A creature that may not enter submarines.
const OUTSIDER: &str = r#"<Character SpeciesName="Outsider" humanoid="false">
  <health vitality="50"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const OUTSIDER_RAGDOLL: &str = r#"<Ragdoll canentersubmarine="False" canwalk="false" mainlimb="Torso">
  <collider radius="25"/>
  <limb id="0" type="Torso" radius="20"/>
  <limb id="1" type="Tail" width="40" height="10"/>
  <joint limb1="0" limb2="1" limb1anchor="-20,0" limb2anchor="20,0" lowerlimit="-45" upperlimit="45"/>
</Ragdoll>"#;

/// Human-sized collider and floor reach (vanilla human after its 0.5
/// scale: r 0.15 m, h 0.55 m, collider height from the floor 0.70 m,
/// impact tolerance 7.5, head 1.6 m above the floor), for falls.
/// Its OnImpact effect drains its hull's oxygen, to see the effect run.
const FALLER: &str = r#"<Character SpeciesName="Faller" humanoid="true">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <StatusEffect type="OnImpact" target="Hull" oxygen="-5000"/>
</Character>"#;

const FALLER_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="7.5" mainlimb="Torso">
  <collider radius="15" height="55"/>
  <limb id="0" type="Torso" radius="12" height="40"/>
  <limb id="1" type="Head" radius="10"/>
  <joint limb1="0" limb2="1" limb1anchor="0,32" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
</Ragdoll>"#;

const FALLER_WALK: &str = r#"<FallerWalk animationtype="Walk" movementspeed="1" headposition="1.6" torsoposition="1.25"/>"#;

fn characters() -> CharacterPrefabs {
    let files = [
        ("/Content/Characters/Dummy/Dummy.xml", DUMMY),
        (
            "/Content/Characters/Dummy/Ragdolls/DummyDefaultRagdoll.xml",
            DUMMY_RAGDOLL,
        ),
        (
            "/Content/Characters/Dummy/Animations/DummyWalk.xml",
            DUMMY_WALK,
        ),
        ("/Content/Characters/Outsider/Outsider.xml", OUTSIDER),
        (
            "/Content/Characters/Outsider/Ragdolls/OutsiderDefaultRagdoll.xml",
            OUTSIDER_RAGDOLL,
        ),
        ("/Content/Characters/Faller/Faller.xml", FALLER),
        (
            "/Content/Characters/Faller/Ragdolls/FallerDefaultRagdoll.xml",
            FALLER_RAGDOLL,
        ),
        (
            "/Content/Characters/Faller/Animations/FallerWalk.xml",
            FALLER_WALK,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| ((*p).to_owned(), (*c).to_owned()))
            .collect(),
    );
    let docs: Vec<&'static Document> = [DUMMY, OUTSIDER, FALLER]
        .iter()
        .map(|t| &*Box::leak(Box::new(Document::parse(t).expect("character"))))
        .collect();
    let list: Vec<CharacterFile<'_>> = docs
        .iter()
        .zip([files[0].0, files[3].0, files[5].0])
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
    assert!(prefabs.get("Dummy").and_then(|p| p.ragdoll).is_some());
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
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

fn sim_of(body: &str) -> Simulation {
    let prefabs = map_prefabs();
    let xml = format!(r#"<Submarine name="Bodies" gameversion="1.15.40.0">{body}</Submarine>"#);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// Two 400 × 300 rooms side by side (x −400…0 and 0…400, y −150…150)
/// with a floor under both and an open doorway in the lower half. The
/// hulls are centred on the origin, so loading does not move them.
fn rooms(left_water: f32, right_water: f32) -> Simulation {
    sim_of(&format!(
        r#"<Hull ID="1" rect="-400,150,400,300" water="{left_water}"/>
  <Hull ID="2" rect="0,150,400,300" water="{right_water}"/>
  <Gap ID="3" rect="-8,0,16,150" horizontal="true"/>
  <Structure ID="4" name="" identifier="wall" rect="-416,-150,832,32"/>"#
    ))
}

/// Two rooms on top of each other joined by an open hatch, floor below.
fn stacked() -> Simulation {
    sim_of(
        r#"<Hull ID="1" rect="-200,300,400,300"/>
  <Hull ID="2" rect="-200,0,400,300"/>
  <Gap ID="3" rect="-60,8,120,16" horizontal="false"/>
  <Structure ID="4" name="" identifier="wall" rect="-216,-300,432,32"/>"#,
    )
}

fn snap(sim: &Simulation, id: EntityId) -> CharacterSnapshot {
    sim.snapshot()
        .characters
        .into_iter()
        .find(|c| c.id == id)
        .expect("character in snapshot")
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

fn finite(c: &CharacterSnapshot) -> bool {
    let ok = |p: [f32; 2], r: f32| p[0].is_finite() && p[1].is_finite() && r.is_finite();
    ok(c.collider.position, c.collider.rotation)
        && c.limbs.iter().all(|l| ok(l.body.position, l.body.rotation))
}

#[test]
fn spawn_builds_the_bodies_and_enters_the_hull() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");
    // First free id after the five loaded entities (ids 1–4 + the sub).
    assert_eq!(id, EntityId(5));
    let c = snap(&sim, id);
    assert_eq!(c.species, "Dummy");
    assert_eq!(c.submarine, Some(0));
    assert_eq!(c.hull, Some(EntityId(1)));
    assert_eq!(c.limbs.len(), 3);
    // The world position survives the move into hidden space.
    assert!(
        (c.collider.position[0] + 200.0).abs() < 0.01,
        "{:?}",
        c.collider
    );
    assert!(c.collider.position[1].abs() < 0.01, "{:?}", c.collider);
    // The main limb (torso) sits on the collider; the head is placed by the
    // rest pose at the mid-limit angle (15°).
    let torso = c.limbs[0].body.position;
    assert!(
        (torso[0] + 200.0).abs() < 0.01 && torso[1].abs() < 0.01,
        "{torso:?}"
    );
    let head = &c.limbs[1].body;
    assert!((head.rotation - 15f32.to_radians()).abs() < 1e-5);
    let anchor = [-200.0, 35.0];
    let (s, co) = head.rotation.sin_cos();
    let expected = [
        anchor[0] - (co * 0.0 - s * -10.0),
        anchor[1] - (s * 0.0 + co * -10.0),
    ];
    assert!((head.position[0] - expected[0]).abs() < 0.05, "{head:?}");
    assert!((head.position[1] - expected[1]).abs() < 0.05, "{head:?}");
    // Bodies live in the sub's hidden space (far from the origin).
    let (_, rd) = sim.character(id).expect("character");
    let solver = sim.physics().solver();
    let p = solver.body(rd.colliders[0].body).expect("body").position();
    let h = sim.physics().hidden_position(0).expect("hidden");
    assert!((p.x * 100.0 - (h[0] - 200.0)).abs() < 0.5 && (p.y * 100.0 - h[1]).abs() < 0.5);
    // Second collider exists and is disabled (§2.3).
    assert!(
        !solver
            .body(rd.colliders[1].body)
            .expect("body")
            .is_enabled()
    );
    // Masses: capsule r 0.15 h 0.4 at density 10.
    let torso_mass = 10.0 * (0.3 * 0.4 + 2.0 * std::f32::consts::PI * 0.15 * 0.15);
    assert!(
        (rd.limbs[0].mass - torso_mass).abs() < 1e-3,
        "{}",
        rd.limbs[0].mass
    );
}

#[test]
fn ids_come_from_the_free_list() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let a = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("a");
    let b = sim
        .spawn_character(&prefabs, "Dummy", [-150.0, 0.0])
        .expect("b");
    assert_eq!(b.0, a.0 + 1);
    assert!(sim.remove_character(a));
    let c = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("c");
    assert_eq!(c, a, "the freed id is reused");
    assert!(matches!(
        sim.spawn_character(&prefabs, "Nobody", [-200.0, 0.0]),
        Err(abyssal_sim::sim::SpawnError::UnknownSpecies(_))
    ));
}

#[test]
fn a_dropped_character_settles_on_the_floor() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 50.0])
        .expect("spawn");
    run(&mut sim, 300);
    let c = snap(&sim, id);
    assert!(finite(&c));
    assert!(c.on_ground, "{c:?}");
    assert!(!c.in_water);
    // §6.5: the collider floats at floor + h/2 + r + CHFF = −150 + 30 + 20
    // + 40 = −60 px. Gravity acts after the levitation sets the velocity, so
    // it settles where (target − y) × 5 = 9.82 / 60: 3.3 px lower.
    let y = c.collider.position[1];
    assert!((y - -63.27).abs() < 0.5, "collider y {y}");
    // The standing animation holds the torso near its walk height (0.8 m
    // above the floor) and the head above it.
    let torso = c.limbs[0].body.position[1];
    assert!(torso > -100.0 && torso < -60.0, "torso at {torso}");
    assert!(c.limbs[1].body.position[1] > torso, "{:?}", c.limbs[1]);
    // Joint limits hold: head − torso angle within −30…60° (+ slop).
    let rel = c.limbs[1].body.rotation - c.limbs[0].body.rotation;
    assert!(
        rel > (-30f32 - 2.0).to_radians() && rel < (60f32 + 2.0).to_radians(),
        "joint angle {}",
        rel.to_degrees()
    );
    // The weld keeps the arm's angle.
    let weld = c.limbs[2].body.rotation - c.limbs[0].body.rotation;
    assert!(
        weld.abs() < 2f32.to_radians(),
        "weld angle {}",
        weld.to_degrees()
    );
}

#[test]
fn hard_landing_queues_an_impact_and_stuns() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, -40.0])
        .expect("spawn");
    run(&mut sim, 120);
    sim.take_character_events();
    // Collider bottom 20 px above the floor, then thrown down at 12 m/s.
    let (_, rd) = sim.character(id).expect("character");
    let body = rd.colliders[0].body;
    // Local centre: floor top −150 + 20 px gap + 50 px (half height + radius).
    let hy = sim.physics().hidden_position(0).expect("hidden")[1];
    {
        let mut physics = sim.world_mut().resource_mut::<Physics>();
        let solver = physics.0.solver_mut();
        let p = solver.body(body).expect("body").position();
        solver
            .set_transform(body, Vec2::new(p.x, (hy - 80.0) * 0.01), 0.0)
            .expect("transform");
        solver
            .set_linear_velocity(body, Vec2::new(0.0, -12.0))
            .expect("velocity");
    }
    let mut damage = None;
    for _ in 0..10 {
        sim.tick();
        for e in sim.take_character_events() {
            if let CharacterEvent::ImpactDamage { amount, limb, .. } = e {
                damage.get_or_insert((amount, limb));
            }
        }
    }
    // §8.3 worked example: T = 8, ~12 m/s → min((12 − 8) × 10, 10) = 10.
    let (amount, limb) = damage.expect("impact damage");
    assert!((amount - 10.0).abs() < 1e-4, "{amount}");
    assert_eq!(limb, None, "the collider took it");
    let (ch, _) = sim.character(id).expect("character");
    // Strongest impact ≈ 4.2 → humanoid stun min(0.5 × 4.2, 5) ≈ 2.1 s,
    // minus the ticks since.
    assert!(ch.stun > 1.8 && ch.stun < 2.3, "stun {}", ch.stun);
    assert!(sim.snapshot().characters[0].stun > 0.0);
}

#[test]
fn underwater_bodies_sink_slowly_and_dead_ones_float() {
    let prefabs = characters();
    // Both rooms full of water (no flow through the doorway).
    let mut sim = rooms(120_000.0, 120_000.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 50.0])
        .expect("spawn");
    // Unconscious: the ragdoll moves on its own (a conscious swimmer's
    // controller would lerp the collider velocity toward its movement,
    // `animation.md` §9 step 8).
    assert!(sim.set_character_incapacitated(id, true));
    run(&mut sim, 30);
    let c = snap(&sim, id);
    assert!(c.in_water, "{c:?}");
    assert!(c.limbs.iter().all(|l| l.in_water));
    // Buoyancy 9.6 vs gravity 9.82 and quadratic drag: slow sinking.
    let (_, rd) = sim.character(id).expect("character");
    let main = rd.main_limb().expect("main limb");
    let v = sim
        .physics()
        .solver()
        .body(rd.limbs[main].body)
        .expect("body")
        .linear_velocity();
    assert!(v.y < 0.0 && v.y > -1.0, "sinking at {}", v.y);
    // Awake and conscious, it treads water: the collider hovers.
    // (Unconsciousness left a 5 s stun, `ragdoll.md` §13 step 18.)
    assert!(sim.set_character_incapacitated(id, false));
    assert!(sim.set_character_stun(id, 0.0, true));
    run(&mut sim, 20);
    let (_, rd) = sim.character(id).expect("character");
    let v = sim
        .physics()
        .solver()
        .body(rd.colliders[0].body)
        .expect("body")
        .linear_velocity();
    assert!(v.y.abs() < 0.05, "hovering at {}", v.y);

    // A dead body with deadbuoyancymultiplier 1.5 in a half-full room rises
    // to the surface and stays there.
    let mut sim = rooms(60_000.0, 60_000.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, -100.0])
        .expect("spawn");
    assert!(sim.kill_character(id));
    run(&mut sim, 900);
    let c = snap(&sim, id);
    assert!(finite(&c));
    let surface = sim
        .world()
        .iter_entities()
        .filter_map(|e| e.get::<HullState>().map(|h| (h.rect.x, h.surface)))
        .find(|(x, _)| *x == -400)
        .map(|(_, s)| s)
        .expect("hull");
    let torso = c.limbs[0].body.position[1];
    assert!(
        (torso - surface).abs() < 40.0,
        "torso {torso}, surface {surface}"
    );
}

#[test]
fn falling_through_a_hatch_changes_the_hull() {
    let prefabs = characters();
    let mut sim = stacked();
    let id = sim
        .spawn_character(&prefabs, "Dummy", [0.0, 200.0])
        .expect("spawn");
    assert_eq!(snap(&sim, id).hull, Some(EntityId(1)));
    run(&mut sim, 240);
    let c = snap(&sim, id);
    assert_eq!(c.hull, Some(EntityId(2)));
    assert_eq!(c.submarine, Some(0));
    assert!(c.collider.position[1] < 0.0);
    assert!(finite(&c));
}

#[test]
fn teleports_between_hulls_and_spaces_keep_world_positions() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-300.0, 0.0])
        .expect("spawn");
    // Room to room in the same submarine.
    assert!(sim.teleport_character(id, [200.0, 0.0]));
    let c = snap(&sim, id);
    assert_eq!(c.hull, Some(EntityId(2)));
    assert_eq!(c.submarine, Some(0));
    assert!((c.collider.position[0] - 200.0).abs() < 0.05);
    // Out of the submarine: world space.
    assert!(sim.teleport_character(id, [2000.0, 3000.0]));
    let c = snap(&sim, id);
    assert_eq!((c.hull, c.submarine), (None, None));
    assert!(c.in_water || !c.on_ground);
    let (_, rd) = sim.character(id).expect("character");
    let p = sim
        .physics()
        .solver()
        .body(rd.colliders[0].body)
        .expect("body")
        .position();
    assert!(
        (p.x - 20.0).abs() < 1e-3 && (p.y - 30.0).abs() < 1e-3,
        "{p:?}"
    );
    // Outside, every limb counts as in water.
    run(&mut sim, 2);
    let c = snap(&sim, id);
    assert!(c.in_water && c.limbs.iter().all(|l| l.in_water));
    // Back in: hidden space again.
    assert!(sim.teleport_character(id, [-200.0, 0.0]));
    let c = snap(&sim, id);
    assert_eq!(c.submarine, Some(0));
    assert!((c.collider.position[0] + 200.0).abs() < 0.05 && c.collider.position[1].abs() < 0.05);
}

#[test]
fn creatures_that_cannot_enter_are_pushed_out() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Outsider", [-200.0, 0.0])
        .expect("spawn");
    let c = snap(&sim, id);
    assert_eq!((c.hull, c.submarine), (None, None));
    // Pushed out of the room along +y (unit y when at the centre): the room
    // is 300 px high, so the collider lands 150 + 32 px above its centre.
    assert!(
        (c.collider.position[1] - 182.0).abs() < 0.5,
        "{:?}",
        c.collider
    );
}

#[test]
fn flipping_twice_is_the_identity() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    let before = sim.character(id).expect("c").1.joints.clone();
    assert!(sim.flip_character(id));
    {
        let (_, rd) = sim.character(id).expect("c");
        assert_eq!(rd.dir, -1.0);
        let j = rd.joints[0].as_ref().expect("joint");
        assert!((j.lower - (-60f32).to_radians()).abs() < 1e-6);
        assert!((j.upper - 30f32.to_radians()).abs() < 1e-6);
        assert_eq!(j.anchor_a.x, -before[0].as_ref().expect("j").anchor_a.x);
        // The arm flips by default (`flip` true): its pull anchor mirrors.
        assert_eq!(rd.limbs[2].dir, -1.0);
        assert!((rd.limbs[2].pull_anchor.x).abs() < 1e-6);
    }
    assert!(sim.flip_character(id));
    let (_, rd) = sim.character(id).expect("c");
    assert_eq!(rd.dir, 1.0);
    for (a, b) in rd.joints.iter().zip(&before) {
        let (a, b) = (a.as_ref().expect("a"), b.as_ref().expect("b"));
        assert_eq!(
            (a.lower, a.upper, a.anchor_a, a.anchor_b),
            (b.lower, b.upper, b.anchor_a, b.anchor_b)
        );
    }
}

#[test]
fn severing_disables_the_joint_and_frees_the_limb() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    let limbs = sim.sever_joint(id, 0).expect("severed");
    assert_eq!(limbs, vec![1], "the head");
    assert!(sim.sever_joint(id, 0).is_none(), "already severed");
    let (_, rd) = sim.character(id).expect("c");
    assert!(rd.limbs[1].severed && !rd.limbs[2].severed);
    let j = rd.joints[0].as_ref().expect("joint");
    assert!(
        !sim.physics()
            .solver()
            .joint(j.handle)
            .expect("joint")
            .is_enabled()
    );
    let events = sim.take_character_events();
    assert!(matches!(
        events.as_slice(),
        [CharacterEvent::Severed { joint: 0, .. }]
    ));
    run(&mut sim, 60);
    assert!(finite(&snap(&sim, id)));
}

#[test]
fn simple_physics_glues_limbs_to_the_collider() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    assert!(sim.set_simple_physics(id, true));
    run(&mut sim, 30);
    let c = snap(&sim, id);
    assert!(c.simple_physics);
    for l in &c.limbs {
        assert!(!l.body.enabled);
        let d = (l.body.position[0] - c.collider.position[0])
            .hypot(l.body.position[1] - c.collider.position[1]);
        // Glued before the step; the collider moves during it.
        assert!(d < 2.0, "limb {} {d}", l.index);
    }
    assert!(sim.set_simple_physics(id, false));
    let c = snap(&sim, id);
    assert!(c.limbs.iter().all(|l| l.body.enabled));
}

#[test]
fn stunned_characters_go_limp_and_recover() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    run(&mut sim, 60);
    assert!(sim.set_character_stun(id, 1.0, false));
    run(&mut sim, 2);
    {
        let (_, rd) = sim.character(id).expect("c");
        assert!(!rd.levitating);
        assert!(
            !sim.physics()
                .solver()
                .body(rd.colliders[0].body)
                .expect("b")
                .is_enabled()
        );
    }
    run(&mut sim, 90);
    let (ch, rd) = sim.character(id).expect("c");
    assert_eq!(ch.stun, 0.0);
    assert!(rd.levitating);
    assert!(
        sim.physics()
            .solver()
            .body(rd.colliders[0].body)
            .expect("b")
            .is_enabled()
    );
}

#[test]
fn crouch_collider_switch() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    run(&mut sim, 60);
    let y0 = snap(&sim, id).collider.position[1];
    assert!(sim.switch_collider(id, 1));
    let c = snap(&sim, id);
    // Box parts' bottoms aligned: centre lower by (60 − 30) / 2 px.
    assert!((c.collider.position[1] - (y0 - 15.0)).abs() < 0.01);
    assert!(!sim.switch_collider(id, 1), "unchanged");
    assert!(sim.switch_collider(id, 0), "room above");
}

#[test]
fn snapshots_report_previous_transforms() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 100.0])
        .expect("spawn");
    run(&mut sim, 5);
    let c = snap(&sim, id);
    // Falling: the previous transform (captured before this tick's step) is
    // above the current one. (The limbs are held by the pull joints of the
    // standing animation while airborne, `animation.md` §6.5.)
    assert!(c.collider.prev_position[1] > c.collider.position[1]);
}

#[test]
fn frozen_skips_the_update_and_single_player_clears_it() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    assert!(sim.set_character_frozen(id, true));
    {
        let (_, rd) = sim.character(id).expect("c");
        let b = sim
            .physics()
            .solver()
            .body(rd.colliders[0].body)
            .expect("b");
        assert!(rd.frozen && b.ignores_gravity());
        assert!((b.linear_damping() - 90.0).abs() < 1e-3);
    }
    sim.tick();
    let (_, rd) = sim.character(id).expect("c");
    assert!(!rd.frozen, "single player clears it every tick");
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::characters::CharacterSession>()
        .multiplayer = true;
    assert!(sim.set_character_frozen(id, true));
    run(&mut sim, 3);
    assert!(sim.character(id).expect("c").1.frozen);
}

#[test]
fn simple_physics_switches_by_distance() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    // Indoors: 2000 px by default (`character-params.md` §2).
    sim.set_simple_physics_reference(Some([-200.0 + 2100.0, 0.0]));
    sim.tick();
    assert!(snap(&sim, id).simple_physics);
    // Off again only below 90 %.
    sim.set_simple_physics_reference(Some([-200.0 + 1850.0, 0.0]));
    sim.tick();
    assert!(snap(&sim, id).simple_physics);
    sim.set_simple_physics_reference(Some([-200.0 + 1700.0, 0.0]));
    sim.tick();
    assert!(!snap(&sim, id).simple_physics);
}

#[test]
fn gap_flow_pushes_and_stuns_once() {
    let prefabs = characters();
    // Left room full, right room empty: water rushes through the doorway.
    let mut sim = rooms(120_000.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-80.0, -90.0])
        .expect("spawn");
    let x0 = snap(&sim, id).limbs[0].body.position[0];
    let mut stuns = 0;
    let mut was = false;
    for _ in 0..60 {
        sim.tick();
        let stunned = sim.character(id).expect("c").0.stun > 0.0;
        stuns += usize::from(stunned && !was);
        was = stunned;
    }
    assert_eq!(stuns, 1, "one flow stun");
    let x1 = snap(&sim, id).limbs[0].body.position[0];
    assert!(x1 > x0 + 20.0, "pushed toward the doorway: {x0} → {x1}");
}

#[test]
fn falling_into_water_makes_a_wave() {
    let prefabs = characters();
    let mut sim = rooms(60_000.0, 60_000.0);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 40.0])
        .expect("spawn");
    // A corpse: the collider is handed over at once and nothing resets the
    // limbs' velocities afterwards.
    assert!(sim.kill_character(id));
    sim.tick();
    let bodies: Vec<_> = {
        let (_, rd) = sim.character(id).expect("c");
        rd.limbs.iter().map(|l| l.body).collect()
    };
    {
        let mut physics = sim.world_mut().resource_mut::<Physics>();
        for b in bodies {
            physics
                .0
                .solver_mut()
                .set_linear_velocity(b, Vec2::new(0.0, -8.0))
                .expect("velocity");
        }
    }
    let wave = |sim: &Simulation| {
        sim.world()
            .iter_entities()
            .filter_map(|e| {
                e.get::<HullState>()
                    .map(|h| (h.rect.x, h.velocities.clone()))
            })
            .find(|(x, _)| *x == -400)
            .map(|(_, v)| v.iter().map(|v| v.abs()).sum::<f32>())
            .expect("hull")
    };
    assert_eq!(wave(&sim), 0.0);
    run(&mut sim, 10);
    assert!(wave(&sim) > 0.0, "the splash moved the surface");
}

/// One 400 × 300 room (x −200…200, y −150…150) with a floor; with
/// `doorway`, an outside gap in the lower half of its right wall
/// (`physics.md` §6.7).
fn room_with_exit(doorway: bool) -> Simulation {
    let gap = if doorway {
        r#"<Gap ID="3" rect="200,0,16,150" horizontal="true"/>"#
    } else {
        ""
    };
    sim_of(&format!(
        r#"<Hull ID="1" rect="-200,150,400,300"/>
  {gap}
  <Structure ID="4" name="" identifier="wall" rect="-216,-150,432,32"/>"#
    ))
}

#[test]
fn touching_the_hull_next_to_a_doorway_enters_the_submarine() {
    let prefabs = characters();
    let mut sim = room_with_exit(true);
    // Collider (radius 20) overlaps the hull's right edge; its centre is
    // outside, beside the doorway.
    let id = sim
        .spawn_character(&prefabs, "Dummy", [212.0, -60.0])
        .expect("spawn");
    assert_eq!(snap(&sim, id).submarine, None);
    run(&mut sim, 1);
    let c = snap(&sim, id);
    assert_eq!(c.submarine, Some(0), "{c:?}");
    assert!(finite(&c));
    // The entry keeps the world position (no jump to the hull centre).
    assert!(
        (c.collider.position[0] - 212.0).abs() < 5.0,
        "{:?}",
        c.collider
    );
}

#[test]
fn touching_the_hull_away_from_a_doorway_collides() {
    let prefabs = characters();
    let mut sim = room_with_exit(false);
    let id = sim
        .spawn_character(&prefabs, "Dummy", [212.0, -60.0])
        .expect("spawn");
    run(&mut sim, 10);
    let c = snap(&sim, id);
    assert_eq!(c.submarine, None, "{c:?}");
    // The hull fixture pushes the collider out of the room.
    assert!(c.collider.position[0] >= 215.0, "{:?}", c.collider);
}

#[test]
fn creatures_that_cannot_enter_collide_at_a_doorway() {
    let prefabs = characters();
    let mut sim = room_with_exit(true);
    let id = sim
        .spawn_character(&prefabs, "Outsider", [218.0, -60.0])
        .expect("spawn");
    run(&mut sim, 10);
    assert_eq!(snap(&sim, id).submarine, None);
}

/// A 400 × 800 room (x −200…200, y −400…400) with a floor at y −400.
fn shaft() -> Simulation {
    sim_of(
        r#"<Hull ID="1" rect="-200,400,400,800"/>
  <Structure ID="2" name="" identifier="wall" rect="-216,-400,432,32"/>"#,
    )
}

/// One tick of a fall.
#[derive(Debug, Clone, Copy)]
struct FallTick {
    /// Collider centre height above the floor (m) after the tick.
    height: f32,
    /// Collider vertical velocity (m/s) after the tick.
    vy: f32,
    on_ground: bool,
    /// Impact damage reported during the tick.
    damage: Option<(f32, Option<usize>)>,
    /// Oxygen of the room after the tick.
    oxygen: f32,
}

/// Spawns a `Faller` whose collider centre is `drop` m above its standing
/// height (1.125 m above the floor), sets every body to an almost zero
/// downward velocity (an exactly zero one reads as "stuck", §6.5) and
/// records `ticks` ticks.
fn fall(drop: f32, ticks: usize, prepare: impl FnOnce(&mut Simulation, EntityId)) -> Vec<FallTick> {
    let prefabs = characters();
    let mut sim = shaft();
    let floor = -400.0;
    let id = sim
        .spawn_character(&prefabs, "Faller", [0.0, floor + 112.5 + drop * 100.0])
        .expect("spawn");
    {
        let (_, rd) = sim.character(id).expect("character");
        let bodies: Vec<_> = rd
            .colliders
            .iter()
            .map(|c| c.body)
            .chain(rd.limbs.iter().map(|l| l.body))
            .collect();
        let mut physics = sim.world_mut().resource_mut::<Physics>();
        let solver = physics.0.solver_mut();
        for b in bodies {
            solver
                .set_linear_velocity(b, Vec2::new(0.0, -1e-4))
                .expect("velocity");
        }
    }
    prepare(&mut sim, id);
    let mut out = Vec::new();
    for _ in 0..ticks {
        sim.tick();
        let damage = sim
            .take_character_events()
            .into_iter()
            .find_map(|e| match e {
                CharacterEvent::ImpactDamage { amount, limb, .. } => Some((amount, limb)),
                _ => None,
            });
        let (_, rd) = sim.character(id).expect("character");
        let vy = sim
            .physics()
            .solver()
            .body(rd.colliders[rd.active_collider].body)
            .expect("body")
            .linear_velocity()
            .y;
        let c = snap(&sim, id);
        let oxygen = sim
            .world()
            .iter_entities()
            .find_map(|e| e.get::<HullState>().map(|h| h.oxygen))
            .expect("hull");
        out.push(FallTick {
            height: (c.collider.position[1] - floor) * 0.01,
            vy,
            on_ground: c.on_ground,
            damage,
            oxygen,
        });
    }
    out
}

/// The impact damage a fall should deal (§8.3 step 4): the closing speed is
/// the collider's (or, ragdolled, the main limb's) fastest downward speed
/// before the touch, the floor normal points up.
fn expected_fall_damage(trace: &[FallTick], tolerance: f32) -> f32 {
    let speed = trace
        .iter()
        .take_while(|t| t.damage.is_none())
        .map(|t| -t.vy)
        .fold(0.0f32, f32::max);
    ((speed - tolerance) * 10.0).min(10.0)
}

/// `ragdoll.md` §6.5, §8.3 example E: a conscious human dropping one deck
/// (2.56 m) is back on the ground before the collider reaches the floor;
/// the levitation then sets the collider's fall speed to (target − y) × 5,
/// so the collider never touches the floor and nothing is hurt.
#[test]
fn a_one_deck_fall_does_not_hurt() {
    let trace = fall(2.56, 180, |_, _| {});
    assert!(trace.iter().all(|t| t.damage.is_none()), "{trace:?}");
    // No impact, no OnImpact effects.
    let first = trace.first().expect("ticks").oxygen;
    let last_oxygen = trace.last().expect("ticks").oxygen;
    assert!((first - last_oxygen).abs() < 1.0, "{first} → {last_oxygen}");
    let landed = trace
        .iter()
        .position(|t| t.on_ground)
        .expect("back on the ground");
    // Before the levitation took over it was falling below the tolerance.
    assert!(trace[landed - 1].vy > -7.5, "{:?}", trace[landed - 1]);
    // Caught at once: (target − y) × 5 with y at most 0.1 m above the
    // reach of the floor check.
    assert!(trace[landed].vy > -1.0, "{:?}", trace[landed]);
    // Collider bottom 0.425 m below its centre: it never comes near the
    // floor (it floats at 1.125 m).
    let lowest = trace.iter().map(|t| t.height).fold(f32::MAX, f32::min);
    assert!(lowest > 1.0, "the collider came down to {lowest} m");
    let last = trace.last().expect("ticks");
    assert!((last.height - 1.125).abs() < 0.05, "{last:?}");
}

/// §8.3 example E above the threshold (≈ 2.96 m): the character is on the
/// ground again only when falling faster than the tolerance, the
/// levitation is skipped and the collider hits the floor; the damage is
/// min((impact − 7.5) × 10, 10), taken by the collider.
#[test]
fn a_fall_above_the_threshold_hurts() {
    for drop in [3.0, 3.5] {
        let trace = fall(drop, 180, |_, _| {});
        let hits: Vec<_> = trace.iter().filter_map(|t| t.damage).collect();
        assert_eq!(hits.len(), 1, "drop {drop}: {hits:?}");
        let (amount, limb) = hits[0];
        assert_eq!(limb, None, "the collider took it");
        let expected = expected_fall_damage(&trace, 7.5);
        assert!(
            (amount - expected).abs() < 1e-4,
            "drop {drop}: {amount} vs {expected}"
        );
        // No smooth ramp: just above the threshold it is already the cap.
        assert!((amount - 10.0).abs() < 1e-4, "drop {drop}: {amount}");
        // §8.3 step 4: the OnImpact effects run with the damage (delta
        // time 1): the room loses 5000 oxygen in that tick.
        let hit = trace.iter().position(|t| t.damage.is_some()).expect("hit");
        let drained = trace[hit - 1].oxygen - trace[hit].oxygen;
        assert!((drained - 5000.0).abs() < 1.0, "drop {drop}: {drained}");
        let lowest = trace.iter().map(|t| t.height).fold(f32::MAX, f32::min);
        assert!(lowest < 0.45, "drop {drop}: the collider reached the floor");
    }
}

/// §5 step 12, `physics.md`: gravity (0, −9.82), no air drag on the
/// collider. After a 2 m drop the speed is √(2 × 9.82 × 2) ≈ 6.27 m/s
/// (the solver's semi-implicit Euler steps are a little slower).
#[test]
fn free_fall_speed_after_two_metres() {
    let trace = fall(2.56, 60, |_, _| {});
    let start = 1.125 + 2.56;
    let i = trace
        .iter()
        .position(|t| start - t.height >= 2.0)
        .expect("fell 2 m");
    let (a, b) = (trace[i - 1], trace[i]);
    let f = (start - 2.0 - a.height) / (b.height - a.height);
    let speed = -(a.vy + (b.vy - a.vy) * f);
    let ideal = (2.0f32 * 9.82 * 2.0).sqrt();
    assert!((speed - ideal).abs() < 0.1, "{speed} vs {ideal}");
    // Gravity is applied once per step: 9.82 / 60 per tick.
    let dv = trace[10].vy - trace[11].vy;
    assert!((dv - 9.82 / 60.0).abs() < 1e-4, "{dv}");
}

/// §8.3 example B: a stunned human (the ragdoll controls movement, the
/// collider is disabled) uses half the tolerance (3.75) and its limbs'
/// first touches count, with the main limb's speed. A drop the conscious
/// human shrugs off hurts.
#[test]
fn a_stunned_fall_uses_half_the_tolerance_and_limb_contacts() {
    let conscious = fall(0.1, 120, |_, _| {});
    assert!(conscious.iter().all(|t| t.damage.is_none()));
    let trace = fall(0.1, 120, |sim, id| {
        assert!(sim.set_character_stun(id, 5.0, false));
    });
    let hits: Vec<_> = trace.iter().filter_map(|t| t.damage).collect();
    assert_eq!(hits.len(), 1, "{hits:?}");
    let (amount, limb) = hits[0];
    assert!(limb.is_some(), "a limb took it");
    let expected = expected_fall_damage(&trace, 3.75);
    // Impact ≈ 4.2 m/s: below the full tolerance, above half of it.
    assert!(expected > 0.0 && expected < 10.0, "{expected}");
    assert!((amount - expected).abs() < 1e-3, "{amount} vs {expected}");
}

/// The rooms of [`rooms`] with a `blood` decal prefab (`decals.md` §7).
fn rooms_with_blood() -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let decals = Document::parse(
        r#"<prefabs><blood lifetime="6000"><sprite texture="a.png" sourcerect="0,0,128,128"/></blood></prefabs>"#,
    )
    .expect("decals");
    let mut prefabs = map_prefabs();
    prefabs.decals = abyssal_content::prefabs::decals::DecalPrefabs::build(&[
        abyssal_content::prefabs::decals::DecalFile {
            root: &decals.root,
            priority: 0,
            resolve: &none,
        },
    ]);
    let doc = Document::parse(
        r#"<Submarine name="Bodies" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,150,400,300"/>
  <Hull ID="2" rect="0,150,400,300"/>
  <Gap ID="3" rect="-8,0,16,150" horizontal="true"/>
  <Structure ID="4" name="" identifier="wall" rect="-416,-150,832,32"/></Submarine>"#,
    )
    .expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

#[test]
fn severing_bleeds_unless_state_is_restored() {
    // `ragdoll.md` §9.5 step 5, `decals.md` §7: a new sever leaves blood;
    // restoring saved `severedjoints` (and prosthesis removal) passes
    // "disable sever effects" and leaves none.
    let prefabs = characters();
    let mut sim = rooms_with_blood();
    let id = sim
        .spawn_character(&prefabs, "Dummy", [-200.0, 0.0])
        .expect("spawn");
    run(&mut sim, 10);
    let hull = snap(&sim, id).hull.expect("in a hull");
    let decals = |sim: &Simulation| sim.hull_decals(hull).map_or(0, |d| d.list.len());
    assert_eq!(decals(&sim), 0);
    sim.sever_joint(id, 0).expect("severed");
    run(&mut sim, 1);
    assert_eq!(decals(&sim), 1, "a new sever bleeds");
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .expect("entity");
    abyssal_sim::sim::characters::prosthetics::load_severed_joints(sim.world_mut(), e, "1");
    run(&mut sim, 1);
    assert_eq!(decals(&sim), 1, "restored state does not bleed");
    let flags: Vec<bool> = sim
        .take_character_events()
        .iter()
        .filter_map(|ev| match ev {
            CharacterEvent::Severed {
                disable_effects, ..
            } => Some(*disable_effects),
            _ => None,
        })
        .collect();
    assert_eq!(flags, vec![false, true]);
}

#[test]
fn character_net_state_reads_the_control_state() {
    use abyssal_sim::sim::characters::MovementInput;
    use abyssal_sim::sim::interaction::InteractionInput;

    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");

    // Mark the character controlled (so interaction input is honoured), then set some state.
    assert!(sim.set_character_input(
        id,
        Some(MovementInput {
            crouch: true,
            ..MovementInput::default()
        })
    ));
    assert!(sim.set_character_cursor(id, Some([10.0, 20.0])));
    assert!(sim.set_character_incapacitated(id, true));
    let mut keys = InteractionInput::default();
    keys.aim.held = true;
    keys.attack.held = true;
    assert!(sim.set_interaction_input(id, keys));

    // The read accessor reflects what was set (no tick needed — it reads the live components).
    let state = sim.character_net_state(id).expect("net state");
    assert!(state.aim);
    assert!(state.attack);
    assert!(!state.shoot);
    assert!(!state.use_tool);
    assert!(state.crouch);
    assert!(state.incapacitated);
    assert_eq!(state.cursor, Some([10.0, 20.0]));
    assert_eq!(state.selected_item, None);
    assert_eq!(state.selected_character, None);
    assert!(!state.cpr);

    // An unknown id has no net state.
    assert!(sim.character_net_state(EntityId(9999)).is_none());
}

#[test]
fn networked_apply_setters_update_the_character() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");

    // Absolute facing, both ways.
    assert!(sim.set_character_dir(id, false));
    assert!(!sim.character_net_state(id).unwrap().facing_right);
    assert!(sim.set_character_dir(id, true));
    assert!(sim.character_net_state(id).unwrap().facing_right);

    // Action keys land on the interaction input.
    assert!(sim.set_character_action_keys(id, true, false, true, false));
    let s = sim.character_net_state(id).unwrap();
    assert!(s.aim && s.use_tool && !s.shoot && !s.attack);

    // Secondary selection: clearing is accepted; an unknown character id is rejected.
    assert!(sim.set_secondary_item(id, None));
    assert_eq!(sim.character_net_state(id).unwrap().secondary_item, None);
    assert!(!sim.set_secondary_item(EntityId(9999), None));
}

#[test]
fn a_network_remote_character_keeps_its_networked_movement_through_a_tick() {
    use abyssal_sim::sim::characters::MovementInput;

    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    sim.set_multiplayer(true);

    // A network-remote character: empty movement keys, but a networked target movement + facing.
    let remote = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");
    assert!(sim.set_character_input(remote, Some(MovementInput::default())));
    assert!(sim.set_character_net_remote(remote, true));
    assert!(sim.set_target_movement(remote, [3.0, 0.0]));
    assert!(sim.set_character_dir(remote, false));

    // A normal controlled character with the same empty keys, for contrast.
    let local = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");
    assert!(sim.set_character_input(local, Some(MovementInput::default())));
    assert!(sim.set_target_movement(local, [3.0, 0.0]));

    sim.tick();

    // The remote character kept its networked movement (control did not re-derive it from keys)
    // and its networked facing.
    let r = sim.character_net_state(remote).unwrap();
    assert!(
        (r.target_movement[0] - 3.0).abs() < 0.5,
        "remote target_movement {:?}",
        r.target_movement
    );
    assert!(!r.facing_right);

    // The normal controlled character's target movement was re-derived from its empty keys → ~zero.
    let l = sim.character_net_state(local).unwrap();
    assert!(
        l.target_movement[0].abs() < 0.5,
        "local target_movement {:?}",
        l.target_movement
    );
}

#[test]
fn character_aim_reference_is_near_the_character() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    let id = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");
    let aim = sim.character_aim_reference(id).expect("aim reference");
    // Finite, and within a character's reach of the spawn position (world px): the shoulder is a
    // fraction of the collider height from the collider centre.
    assert!(aim[0].is_finite() && aim[1].is_finite());
    assert!((aim[0] + 200.0).abs() < 100.0, "aim x {:?}", aim);
    assert!(aim[1].abs() < 100.0, "aim y {:?}", aim);
    // Unknown id has no aim reference.
    assert!(sim.character_aim_reference(EntityId(9999)).is_none());
}

#[test]
fn character_ids_lists_spawned_characters() {
    let prefabs = characters();
    let mut sim = rooms(0.0, 0.0);
    assert!(sim.character_ids().is_empty());
    let id = sim
        .spawn_character(&prefabs, "dummy", [-200.0, 0.0])
        .expect("spawns");
    assert_eq!(sim.character_ids(), vec![id]);
}
