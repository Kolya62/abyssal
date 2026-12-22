// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine and the level on a hand-written submarine: depth damage
//! timers, the depth kill, impacts against level walls (direction, sound,
//! ranged damage), the first-10-seconds rule, the outside-bounds current
//! and the body creation order.
//!
//! Rules: `docs/specs/physics.md` §6.8 (test plan §6.8.8), §6.7.8;
//! `docs/specs/wall-damage.md` §4.5, §14.7, §14.8;
//! `docs/specs/level-generation.md` §26.

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::Vec2;
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::Physics;
use abyssal_sim::sim::characters::health::CauseOfDeathType;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup, RoundRules};
use abyssal_sim::sim::sub_level::{LevelSound, SubDepths};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const STRUCTURES: &str = r#"<prefabs>
  <shell identifier="shell" body="true" resizehorizontal="true" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></shell>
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

const SHELL: EntityId = EntityId(2);

/// One hull and a 1088-px shell wall under it (crush depth `crush`).
fn world(prefabs: &MapPrefabs, crush: f32) -> World {
    world_at(prefabs, crush, [0.0; 2])
}

/// [`world`] with the sub at world `position`.
fn world_at(prefabs: &MapPrefabs, crush: f32, position: [f32; 2]) -> World {
    let xml = format!(
        r#"<Submarine name="Deep" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,444,800,888"/>
  <Structure ID="2" name="" identifier="shell" rect="-352,-454,1088,96" MaxHealth="200" CrushDepth="{crush}"/>
</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, position)
        .expect("loads");
    world
}

/// A level whose parameter height puts world y = 0 at `depth` metres
/// outside a campaign (`level-generation.md` §25: (Hp + 80 000) ÷ 100).
fn level_at(depth: f32) -> LevelInfo {
    LevelInfo {
        width: 200_000.0,
        height: 100_000.0,
        params_height: depth * 100.0 - 80_000.0,
        bottom: -200_000.0,
        initial_depth: None,
    }
}

fn sim_with(
    world: &World,
    prefabs: &MapPrefabs,
    info: LevelInfo,
    bodies: &[LevelBodySpec],
) -> Simulation {
    Simulation::with_level(
        world,
        prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info,
            bodies,
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

fn shell_damage(sim: &Simulation) -> f32 {
    sim.wall(SHELL)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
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

fn session() -> RoundRules {
    RoundRules {
        session: true,
        test_mode: false,
    }
}

fn is_pressure(s: &LevelSound) -> bool {
    matches!(s, LevelSound::Pressure { .. })
}

fn is_strain(s: &LevelSound) -> bool {
    matches!(s, LevelSound::WallStrain { .. })
}

/// §6.8.5 without a session: both timers start at 10 s, so the pressure
/// sound and the first wall pass come in update 600 (τ = −1.95e-5); 500 m
/// past the wall's crush depth every wall passes (ratio 1) and takes
/// lerp(50, 500, 1) = 500 at its centre (a hole); both timers are then
/// redrawn in [5, 10).
#[test]
fn depth_damage_timers_start_at_ten_seconds() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    assert_eq!(sim.world().resource::<SubDepths>().crush[0], 3500.0);
    for _ in 0..599 {
        sim.tick();
    }
    assert!(sim.drain_level_sounds().is_empty());
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(sim.take_level_camera_shakes().is_empty());
    sim.tick();
    let sounds = sim.drain_level_sounds();
    assert!(
        sounds
            .iter()
            .any(|s| matches!(s, LevelSound::Pressure { gain, .. } if (*gain - 3.0).abs() < 1e-4))
    );
    assert!(
        sounds
            .iter()
            .any(|s| matches!(s, LevelSound::WallStrain { structure, .. } if *structure == SHELL))
    );
    let wall = sim.wall(SHELL).unwrap();
    assert!(
        wall.sections.iter().any(|s| s.damage >= 200.0),
        "the centre section is a hole: {:?}",
        wall.sections.iter().map(|s| s.damage).collect::<Vec<_>>()
    );
    // Every wall that passed the draw shakes lerp(10, 50, 1) = 50.
    assert_eq!(sim.take_level_camera_shakes(), vec![(0, 50.0)]);
    let d = sim.world().resource::<SubDepths>();
    for t in [d.sound_timers[0], d.damage_timers[0]] {
        assert!((5.0..10.0).contains(&t), "timer {t}");
    }
    // Nothing more for at least 5 s.
    for _ in 0..299 {
        sim.tick();
    }
    assert!(sim.drain_level_sounds().is_empty());
}

/// §6.8.5 timeline in a session: the pressure sound is not gated (update
/// 600); the wall pass waits for round duration > 60 (update 3601) with the
/// damage timer still falling, not reset.
#[test]
fn the_sixty_second_grace_gates_only_the_wall_pass() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    sim.set_round_rules(session());
    for _ in 0..599 {
        sim.tick();
    }
    assert!(sim.drain_level_sounds().is_empty());
    sim.tick();
    let sounds = sim.drain_level_sounds();
    assert!(sounds.iter().any(is_pressure));
    assert!(!sounds.iter().any(is_strain));
    for _ in 600..3600 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(!sim.drain_level_sounds().iter().any(is_strain));
    let timer = sim.world().resource::<SubDepths>().damage_timers[0];
    assert!(timer < -49.0, "the damage timer keeps falling: {timer}");
    sim.tick();
    assert!(shell_damage(&sim) > 0.0, "first wall pass at update 3601");
    assert!(sim.drain_level_sounds().iter().any(is_strain));
    let timer = sim.world().resource::<SubDepths>().damage_timers[0];
    assert!((5.0..10.0).contains(&timer), "timer {timer}");
}

/// §6.8.5 steps 1–2: above the cosmetic depth both timers are frozen; in
/// the test mode nothing runs; at cosmetic depth but not past the crush
/// depth only the pressure sound (and no damage).
#[test]
fn no_depth_damage_above_cosmetic_depth_or_in_test_mode() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(2900.0), &[]);
    for _ in 0..700 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(sim.drain_level_sounds().is_empty());
    let d = sim.world().resource::<SubDepths>();
    assert_eq!((d.sound_timers[0], d.damage_timers[0]), (10.0, 10.0));
    // Test mode: nothing at all.
    let mut sim = sim_with(&w, &prefabs, level_at(4000.0), &[]);
    sim.set_round_rules(RoundRules {
        session: false,
        test_mode: true,
    });
    for _ in 0..700 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(sim.drain_level_sounds().is_empty());
    // Cosmetic depth, not past crush depth.
    let mut sim = sim_with(&w, &prefabs, level_at(3200.0), &[]);
    for _ in 0..600 {
        sim.tick();
    }
    assert_eq!(shell_damage(&sim), 0.0);
    let sounds = sim.drain_level_sounds();
    assert!(sounds.iter().any(is_pressure));
    assert!(!sounds.iter().any(is_strain));
}

/// §6.8.4: world y −1 000 000 exactly → nothing; −1 000 000.5 → the body
/// is stopped and disabled, every character in the sub is killed
/// (Pressure) and disabled (an unkillable one only disabled); later ticks
/// still run the depth damage on the disabled body.
#[test]
fn depth_kill_disables_the_body_and_the_crew() {
    let prefabs = prefabs();
    let chars = characters();
    let w = world_at(&prefabs, 3500.0, [0.0, -1_000_000.0]);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[]);
    sim.tick();
    let body = sim.physics().submarine_body(0).unwrap();
    assert!(sim.physics().solver().body(body).unwrap().is_enabled());

    let w = world_at(&prefabs, 3500.0, [0.0, -1_000_000.5]);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[]);
    let spawn = |sim: &mut Simulation| {
        sim.spawn_character(&chars, "Dummy", [0.0, -1_000_000.5])
            .expect("spawns")
    };
    // `a` and `b` skip their own update (disabled), so the sub kills them;
    // `c` is enabled and dies in its own update first.
    let (a, b, c) = (spawn(&mut sim), spawn(&mut sim), spawn(&mut sim));
    for id in [a, b] {
        sim.set_character_enabled(id, false);
    }
    sim.character_health_mut(b).unwrap().unkillable = true;
    sim.world_mut()
        .resource_mut::<Physics>()
        .0
        .set_submarine_velocity(0, Vec2::new(1.0, 2.0));
    sim.tick();
    let body = sim.physics().submarine_body(0).unwrap();
    let solver = sim.physics().solver();
    let b0 = solver.body(body).unwrap();
    assert!(!b0.is_enabled());
    assert_eq!(b0.linear_velocity(), Vec2::ZERO);
    for id in [a, c] {
        let h = sim.character_health(id).unwrap();
        assert!(h.dead, "{id:?} dead");
        assert_eq!(
            h.cause_of_death.as_ref().map(|c| c.kind),
            Some(CauseOfDeathType::Pressure)
        );
    }
    assert!(!sim.character_health(b).unwrap().dead, "unkillable");
    for id in [a, b, c] {
        let (ch, _) = sim.character(id).unwrap();
        assert!(!ch.enabled, "{id:?} disabled");
    }
    // Depth damage keeps running on the disabled body (≈ 10 500 m).
    for _ in 0..600 {
        sim.tick();
    }
    assert!(sim.drain_level_sounds().iter().any(is_strain));
    assert!(shell_damage(&sim) > 0.0);
}

/// A static level floor under the shell wall: top at display y −600.
fn level_floor() -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([0.0, -10.0], LEVEL_CELL_TAG);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[-20.0, -4.0], [20.0, -4.0], [20.0, 4.0], [-20.0, 4.0]]),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    spec
}

fn drive(sim: &mut Simulation, v: Vec2, ticks: usize) -> Option<LevelSound> {
    for _ in 0..ticks {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, v);
        sim.tick();
        let hit = sim
            .drain_level_sounds()
            .into_iter()
            .find(|s| matches!(s, LevelSound::Collision { .. }));
        if hit.is_some() {
            return hit;
        }
    }
    None
}

/// §6.8.1 example: v (3, −4) onto a floor (n = (0, 1)) → w = 4, impact 12;
/// the crew is thrown **toward the floor** (Δv (0, −6) clamped to
/// (0, −5)); ranged damage range 600, damage 36 at the contact; sound
/// `StructureBlunt`, D = 120, range lerp(2000, 10 000, 4.5) = 38 000, the
/// shell's tags; ice particles with w₀ = 4 and n.
#[test]
fn floor_impact_example() {
    let prefabs = prefabs();
    let chars = characters();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_floor()]);
    let crew = sim
        .spawn_character(&chars, "Dummy", [0.0, 0.0])
        .expect("spawns");
    let sound = drive(&mut sim, Vec2::new(3.0, -4.0), 60).expect("a collision");
    assert_eq!(
        sound,
        LevelSound::Collision {
            position: match sound {
                LevelSound::Collision { position, .. } => position,
                _ => unreachable!(),
            },
            damage: 120.0,
            range: 38_000.0,
            slash: false,
            structure: Some(SHELL),
        }
    );
    let impacts = sim.take_camera_impacts();
    let hit = impacts
        .iter()
        .find(|i| i.character == crew)
        .expect("the crew was knocked");
    assert_eq!(hit.impact, 12.0);
    assert_eq!(hit.impulse, [0.0, -5.0], "toward the floor");
    assert!(shell_damage(&sim) > 0.0);
    let ice = sim.take_level_ice_impacts();
    assert_eq!(ice.len(), 1);
    assert_eq!(ice[0].speed, 4.0);
    assert_eq!(ice[0].normal, [0.0, 1.0]);
    let (ch, _) = sim.character(crew).unwrap();
    assert!(ch.knockback_cooldown > 4.9);
}

/// §6.7.6 steps 3–5: a diver between the sinking submarine and the floor
/// slows it down and is crushed; what is hurt comes off the dead body.
#[test]
fn a_limb_between_the_submarine_and_the_floor_is_crushed() {
    let prefabs = prefabs();
    let chars = characters();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_floor()]);
    let diver = sim
        .spawn_character(&chars, "Dummy", [100.0, -560.0])
        .expect("spawns");
    let mut dead = false;
    for _ in 0..90 {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, Vec2::new(0.0, -2.0));
        sim.tick();
        if !sim.character_alive(diver) {
            dead = true;
            break;
        }
    }
    assert!(dead, "crushed");
    let v = sim.physics().submarine_velocity(0);
    assert!(v.y > -1.9, "slowed down: {v:?}");
    assert_eq!(sim.severed_joints(diver).as_deref(), Some("0"));
}

/// A sub moving into a level wall at 5 m/s: impact 15, the crew is thrown
/// toward the wall (+x), sound range lerp(2000, 10 000, 6) = 50 000.
#[test]
fn a_sub_driven_into_a_level_wall_throws_the_crew_toward_it() {
    let prefabs = prefabs();
    let chars = characters();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_box()]);
    assert!(sim.level_bodies()[0].is_some());
    let crew = sim
        .spawn_character(&chars, "Dummy", [0.0, 0.0])
        .expect("spawns");
    let sound = drive(&mut sim, Vec2::new(5.0, 0.0), 60).expect("a collision");
    let LevelSound::Collision {
        damage,
        range,
        slash,
        structure,
        ..
    } = sound
    else {
        unreachable!()
    };
    assert_eq!((damage, range, slash), (150.0, 50_000.0, false));
    assert_eq!(structure, Some(SHELL));
    assert!(shell_damage(&sim) > 0.0, "impact damage on the shell");
    let impacts = sim.take_camera_impacts();
    let hit = impacts
        .iter()
        .find(|i| i.character == crew)
        .expect("knocked");
    assert_eq!(hit.impulse, [5.0, 0.0]);
}

/// §6.7.8: in a session's first 10 s level impacts are dropped (no
/// damage, no sound, no ice).
#[test]
fn level_impacts_wait_for_ten_seconds_of_a_session() {
    let prefabs = prefabs();
    let w = world(&prefabs, 3500.0);
    let mut sim = sim_with(&w, &prefabs, level_at(500.0), &[level_box()]);
    sim.set_round_rules(session());
    assert!(drive(&mut sim, Vec2::new(5.0, 0.0), 60).is_none());
    assert_eq!(shell_damage(&sim), 0.0);
    assert!(sim.take_level_ice_impacts().is_empty());
}

/// §6.8.2: at x = −90 000 the current is 0.5 × 60 000 = 30 000 N whatever
/// the mass: one step adds 30 000 / M / 60 to v.x.
#[test]
fn outside_bounds_current_is_mass_independent() {
    let prefabs = prefabs();
    let w = world_at(&prefabs, 3500.0, [-90_000.0, 0.0]);
    let mut options = SimOptions::default();
    options.physics.submarine_forces = true;
    let mut sim = Simulation::with_level(
        &w,
        &prefabs,
        options,
        Some(LevelSetup {
            info: level_at(500.0),
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        }),
    );
    let mass = sim.physics().submarine_mass(0);
    sim.tick();
    let v = sim.physics().submarine_velocity(0);
    let expected = 30_000.0 / mass / 60.0;
    assert!(
        (v.x - expected).abs() < expected * 1e-3,
        "v.x {} vs {expected}",
        v.x
    );
    assert_eq!(sim.take_level_camera_shakes(), vec![(0, 3.0)]);
}

/// A static level box right of the shell wall's end (x 736): display x
/// 800…1200, y −800…−200.
fn level_box() -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([9.0, -5.0], LEVEL_CELL_TAG);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[-1.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-1.0, 3.0]]),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    spec
}

/// §26: the level bodies come after the main sub's bodies and before a
/// sub generation loaded after them.
#[test]
fn level_bodies_are_created_in_the_original_order() {
    let prefabs = prefabs();
    let mut w = world(&prefabs, 3500.0);
    // A second copy as a "ruin" loaded after the first level body.
    let xml = r#"<Submarine name="Ruin" gameversion="1.15.40.0">
  <Hull ID="1" rect="-100,100,200,200"/>
</Submarine>"#;
    let doc = Document::parse(xml).expect("ruin");
    w.load_submarine(&doc.root, &prefabs, [20_000.0, 0.0])
        .expect("loads");
    let bodies = [level_box(), level_box()];
    let sim = Simulation::with_level(
        &w,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info: level_at(500.0),
            bodies: &bodies,
            submarine_slots: &[(1, 1)],
            waypoints: &[],
        }),
    );
    let physics = sim.physics();
    let main = physics.submarine_body(0).unwrap();
    let ruin = physics.submarine_body(1).unwrap();
    let l0 = sim.level_bodies()[0].unwrap();
    let l1 = sim.level_bodies()[1].unwrap();
    let order: Vec<_> = physics.solver().bodies().collect();
    let pos = |h| order.iter().position(|&b| b == h).unwrap();
    assert!(pos(main) < pos(l0));
    assert!(pos(l0) < pos(ruin));
    assert!(pos(ruin) < pos(l1));
}
