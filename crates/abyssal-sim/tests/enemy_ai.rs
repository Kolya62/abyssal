// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Enemy AI on hand-written fixtures (`docs/specs/ai-enemy.md` §23):
//! target selection, state transitions, attack timing, fleeing, latching
//! data, and AI targets raised by an active sonar and a powered light
//! (`docs/specs/ai-core.md` §4.7.3, `docs/specs/sonar.md` §4).

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::ai::enemy::EnemyState;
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

/// A fish monster: bites characters with its head, rams walls with its
/// tail; flees below 30 % health; avoids stronger monsters.
const BITER: &str = r#"<Character SpeciesName="Biter" humanoid="false">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <ai combatstrength="100" fleehealththreshold="30" aggressionhurt="100" aggressiongreed="10" minfleetime="20">
    <target tag="stronger" state="Avoid" priority="200" reactdistance="2000"/>
    <target tag="human" state="Attack" priority="80"/>
    <target tag="sonar" state="Attack" priority="5" ignoreinside="true"/>
    <target tag="searchlight" state="Attack" priority="1" ignoreinside="true"/>
    <target tag="room" state="Attack" priority="30"/>
    <target tag="wall" state="Attack" priority="15"/>
  </ai>
</Character>"#;

/// The same body, much stronger.
const SHARK: &str = r#"<Character SpeciesName="Shark" humanoid="false">
  <health vitality="500"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <ai combatstrength="500"/>
</Character>"#;

const FISH_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="25" height="60"/>
  <limb id="0" type="Torso" radius="20" density="10"/>
  <limb id="1" type="Head" radius="16" density="10">
    <attack context="Any" targettype="Character" range="120" damagerange="100" duration="0.25" cooldown="2" afterattack="FallBack">
      <Affliction identifier="internaldamage" strength="10"/>
    </attack>
  </limb>
  <limb id="2" type="Tail" width="40" height="14" density="10">
    <attack context="Any" targettype="Structure" range="100" damagerange="80" duration="0.5" cooldown="3" structuredamage="20" itemdamage="10"/>
  </limb>
  <joint limb1="0" limb2="1" limb1anchor="20,0" limb2anchor="-14,0" lowerlimit="-30" upperlimit="30"/>
  <joint limb1="0" limb2="2" limb1anchor="-20,0" limb2anchor="18,0" lowerlimit="-45" upperlimit="45"/>
</Ragdoll>"#;

const SWIM_SLOW: &str = r#"<FishSwimSlow animationtype="SwimSlow" movementspeed="3"
  steertorque="20" waveamplitude="10" wavelength="60" torsotorque="50" headtorque="30"
  tailtorque="40" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"/>"#;

const SWIM_FAST: &str = r#"<FishSwimFast animationtype="SwimFast" movementspeed="6"
  steertorque="30" waveamplitude="15" wavelength="80" torsotorque="60" headtorque="40"
  tailtorque="50" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"/>"#;

/// A human (species `human`: the target tag).
const HUMAN: &str = r#"<Character SpeciesName="Human" humanoid="true" visibility="150" noise="150">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const HUMAN_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="7.5" mainlimb="Torso">
  <collider radius="15" height="55"/>
  <limb id="0" type="Torso" radius="12" height="40"/>
  <limb id="1" type="Head" radius="10"/>
  <joint limb1="0" limb2="1" limb1anchor="0,32" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
</Ragdoll>"#;

const HUMAN_SWIM: &str = r#"<HumanSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

fn characters() -> CharacterPrefabs {
    let d = "/Content/Characters";
    let files: Vec<(String, &str)> = vec![
        (format!("{d}/Biter/Biter.xml"), BITER),
        (
            format!("{d}/Biter/Ragdolls/BiterDefaultRagdoll.xml"),
            FISH_RAGDOLL,
        ),
        (format!("{d}/Biter/Animations/BiterSwimSlow.xml"), SWIM_SLOW),
        (format!("{d}/Biter/Animations/BiterSwimFast.xml"), SWIM_FAST),
        (format!("{d}/Shark/Shark.xml"), SHARK),
        (
            format!("{d}/Shark/Ragdolls/SharkDefaultRagdoll.xml"),
            FISH_RAGDOLL,
        ),
        (format!("{d}/Shark/Animations/SharkSwimSlow.xml"), SWIM_SLOW),
        (format!("{d}/Shark/Animations/SharkSwimFast.xml"), SWIM_FAST),
        (format!("{d}/Human/Human.xml"), HUMAN),
        (
            format!("{d}/Human/Ragdolls/HumanDefaultRagdoll.xml"),
            HUMAN_RAGDOLL,
        ),
        (
            format!("{d}/Human/Animations/HumanSwimSlow.xml"),
            HUMAN_SWIM,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let roots = [(0usize, BITER), (4, SHARK), (8, HUMAN)];
    let docs: Vec<(&'static Document, usize)> = roots
        .iter()
        .map(|(i, t)| {
            (
                &*Box::leak(Box::new(Document::parse(t).expect("character"))),
                *i,
            )
        })
        .collect();
    let list: Vec<CharacterFile<'_>> = docs
        .iter()
        .map(|(d, i)| CharacterFile {
            root: &d.root,
            priority: 0,
            package: "Test",
            file: files[*i].0.trim_start_matches('/').to_owned(),
            path: PathBuf::from(&files[*i].0),
            vanilla: true,
        })
        .collect();
    let aff: &'static Document =
        Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
    let reg = AfflictionPrefabs::build(&[AfflictionFile {
        root: &aff.root,
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    let prefabs = CharacterPrefabs::build_with_afflictions(&list, &fs, reg);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" tags="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

/// A pinging sonar (no power needed) with the nav terminal's AI target,
/// and a searchlight-like lamp with the searchlight's AI target.
const ITEMS: &str = r#"<Items>
  <Item identifier="pinger"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Sonar powerconsumption="0"/>
    <aitarget sightrange="200" soundrange="8000" staticsight="true" fadeouttime="5"/>
  </Item>
  <Item identifier="lamp" tags="searchlight"><Sprite texture="l.png" sourcerect="0,0,8,8"/>
    <LightComponent range="600" powerconsumption="0" IsOn="true"/>
    <aitarget maxsightrange="3000"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/></ConnectionPanel>
  </Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// One 1000 × 1000 room centred on the origin, with `items` inside.
fn sim_with(items: &str) -> Simulation {
    let prefabs = map_prefabs();
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000"/>{items}</Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

fn position(sim: &Simulation, id: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == id)
        .map_or([f32::NAN; 2], |c| c.collider.position)
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn ticks(sim: &mut Simulation, n: u32) {
    for _ in 0..n {
        sim.tick();
    }
}

/// The id of the only item of the sub.
fn item_id(sim: &Simulation, _identifier: &str) -> EntityId {
    let world = sim.world();
    let order = world.resource::<abyssal_sim::sim::EntityOrder>();
    order
        .items
        .iter()
        .find_map(|&e| world.get::<abyssal_sim::sim::GameId>(e).map(|g| g.0))
        .expect("an item")
}

/// A human, then (after its sight range has built up, `ai-core.md`
/// §4.7.1) a biter 150 px away.
fn biter_and_human(chars: &CharacterPrefabs, sim: &mut Simulation) -> (EntityId, EntityId) {
    let human = sim
        .spawn_character(chars, "Human", [5150.0, 0.0])
        .expect("human");
    ticks(sim, 180);
    let p = position(sim, human);
    let biter = sim
        .spawn_character(chars, "Biter", [p[0] - 150.0, p[1]])
        .expect("biter");
    (biter, human)
}

/// §6: an outside monster picks the human (human Attack 80) and attacks
/// it; the bite starts the cooldown with its random part (factor 0 →
/// exactly 2 s) and does damage.
#[test]
fn monster_targets_and_bites_a_human() {
    let chars = characters();
    let mut sim = sim_with("");
    let (biter, human) = biter_and_human(&chars, &mut sim);
    let before = sim.character_health(human).expect("health").vitality;
    let mut bitten_at = None;
    let mut attacked = false;
    for t in 0..600u32 {
        sim.tick();
        attacked |= sim.enemy_state(biter) == Some(EnemyState::Attack)
            && sim.enemy_target(biter) == Some(human);
        let en = sim.enemy_ai(biter).expect("controller");
        if bitten_at.is_none() && en.limbs.iter().any(|l| l.cooldown > 1.9) {
            bitten_at = Some(t);
        }
    }
    assert!(attacked, "Attack with the human selected");
    let after = sim.character_health(human).expect("health").vitality;
    assert!(bitten_at.is_some(), "the head bite executed");
    assert!(after < before, "the bite did damage: {before} → {after}");
}

/// §4.3 Avoid: a stronger monster within the react distance makes the
/// biter escape; it moves away.
#[test]
fn stronger_monster_makes_it_escape() {
    let chars = characters();
    let mut sim = sim_with("");
    let biter = sim
        .spawn_character(&chars, "Biter", [5000.0, 0.0])
        .expect("biter");
    let shark = sim
        .spawn_character(&chars, "Shark", [5200.0, 0.0])
        .expect("shark");
    sim.set_enemy_ai_enabled(true);
    let start = dist(position(&sim, biter), position(&sim, shark));
    let mut escaped = false;
    for _ in 0..300 {
        sim.tick();
        escaped |= sim.enemy_state(biter) == Some(EnemyState::Escape);
    }
    assert!(escaped, "Avoid → Escape");
    let end = dist(position(&sim, biter), position(&sim, shark));
    assert!(end > start, "it got away: {start} → {end}");
}

/// §10 step 7 and §12.4: hit below the flee threshold → Flee and it moves
/// away from the attacker.
#[test]
fn low_health_monster_flees() {
    let chars = characters();
    let mut sim = sim_with("");
    let (biter, human) = biter_and_human(&chars, &mut sim);
    ticks(&mut sim, 30);
    // 80 internal damage from the human: health 20 % < 30 %.
    let hit = sim.damage_character(
        biter,
        abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
        &[abyssal_sim::sim::characters::health::AttackAffliction::new(
            sim.affliction_prefabs()
                .and_then(|r| r.index("internaldamage"))
                .expect("affliction"),
            80.0,
        )],
        0.0,
        1.0,
        Some(human),
    );
    assert!(hit.is_some());
    sim.report_ai_attack(biter, Some(human), 80.0);
    let a = dist(position(&sim, biter), position(&sim, human));
    ticks(&mut sim, 10);
    assert_eq!(sim.enemy_state(biter), Some(EnemyState::Flee));
    assert_eq!(sim.enemy_target(biter), Some(human));
    let b = dist(position(&sim, biter), position(&sim, human));
    assert!(b > a, "flees: {a} → {b}");
    // Out of the human's sight the cause is no longer perceived: Idle
    // without a target (§12.4).
    ticks(&mut sim, 300);
    assert_eq!(sim.enemy_state(biter), Some(EnemyState::Idle));
    assert_eq!(sim.enemy_target(biter), None);
}

/// Sonar: an active ping raises the sonar's AI target sound range and a
/// monster out of sight range starts pursuing it; passive sonar does not.
/// After the pings stop the sound fades at max ÷ fade-out per second.
#[test]
fn active_ping_draws_a_monster_passive_does_not() {
    let chars = characters();
    for active in [false, true] {
        let mut sim = sim_with(r#"<Item ID="2" name="" identifier="pinger" rect="0,0,8,8"/>"#);
        let pinger = item_id(&sim, "pinger");
        let biter = sim
            .spawn_character(&chars, "Biter", [0.0, -3000.0])
            .expect("biter");
        sim.sonar_mut(pinger).expect("sonar").active = active;
        let start = position(&sim, biter);
        ticks(&mut sim, 240);
        let sound = sim.ai_target(pinger).expect("target").sound;
        if active {
            assert_eq!(sim.enemy_target(biter), Some(pinger), "heard the ping");
            assert_eq!(sim.enemy_state(biter), Some(EnemyState::Attack));
            assert!(sound > 3000.0, "sound range {sound}");
            ticks(&mut sim, 120);
            let closer = position(&sim, biter);
            assert!(dist(closer, [0.0, 0.0]) < dist(start, [0.0, 0.0]) - 100.0);
            // Stop pinging: the last ping expires, then the range fades.
            sim.sonar_mut(pinger).expect("sonar").active = false;
            ticks(&mut sim, 130);
            let s0 = sim.ai_target(pinger).expect("target").sound;
            ticks(&mut sim, 60);
            let s1 = sim.ai_target(pinger).expect("target").sound;
            assert!(
                (s0 - s1 - 1600.0).abs() < 2.0 || s1 == 0.0,
                "fade 8000/5 per second: {s0} → {s1}"
            );
        } else {
            assert_eq!(sound, 0.0, "passive sonar is silent");
            assert_eq!(sim.enemy_target(biter), None, "nothing heard");
            assert_eq!(sim.enemy_state(biter), Some(EnemyState::Idle));
        }
    }
}

/// Lights: a lit searchlight raises its AI target's sight to its maximum
/// and a monster beyond the hull's sight range targets it; switched off,
/// it does not.
#[test]
fn lit_searchlight_draws_a_monster_unlit_does_not() {
    let chars = characters();
    for on in [true, false] {
        let mut sim = sim_with(&format!(
            r#"<Item ID="2" name="" identifier="lamp" rect="0,0,8,8"><LightComponent IsOn="{on}"/></Item>"#
        ));
        let lamp = item_id(&sim, "lamp");
        let biter = sim
            .spawn_character(&chars, "Biter", [0.0, -2500.0])
            .expect("biter");
        ticks(&mut sim, 180);
        let sight = sim.ai_target(lamp).expect("target").sight;
        if on {
            assert_eq!(sight, 3000.0, "lit: max sight");
            assert_eq!(sim.enemy_target(biter), Some(lamp));
            assert_eq!(sim.enemy_state(biter), Some(EnemyState::Attack));
        } else {
            assert_eq!(sight, 0.0, "unlit: nothing to see");
            assert_eq!(sim.enemy_target(biter), None);
        }
    }
}

/// §3 step 9 and the debug switch: with the enemy AI off the monster
/// keeps no target.
#[test]
fn disabled_enemy_ai_does_nothing() {
    let chars = characters();
    let mut sim = sim_with("");
    sim.set_enemy_ai_enabled(false);
    let biter = sim
        .spawn_character(&chars, "Biter", [5000.0, 0.0])
        .expect("biter");
    sim.spawn_character(&chars, "Human", [5200.0, 0.0])
        .expect("human");
    ticks(&mut sim, 120);
    assert_eq!(sim.enemy_target(biter), None);
    sim.set_enemy_ai_enabled(true);
    ticks(&mut sim, 120);
    assert!(sim.enemy_target(biter).is_some());
}

/// Debug targeting restriction: monsters ignore player characters.
#[test]
fn restriction_ignores_players() {
    let chars = characters();
    let mut sim = sim_with("");
    let (biter, human) = biter_and_human(&chars, &mut sim);
    ticks(&mut sim, 60);
    assert_eq!(sim.enemy_target(biter), Some(human));
    // The player takes control of the human; monsters now ignore it.
    sim.set_character_input(
        human,
        Some(abyssal_sim::sim::characters::MovementInput::default()),
    );
    sim.set_monster_restrictions(abyssal_sim::sim::ai::enemy::restrictions::PLAYER_CHARACTERS);
    ticks(&mut sim, 120);
    assert_eq!(sim.enemy_target(biter), None);
}

/// `ai-enemy.md` §15.8 and `physics.md` §6.4: a creature welded to the sub
/// the way a latch welds it (body B = the sub, infinite mass inside the
/// joint) transfers no force: the sub moves exactly as without it, while
/// the sub's drag grows by the creature's mass ÷ 5000 per limb joint.
#[test]
fn latch_weld_pushes_nothing_and_adds_drag() {
    use abyssal_physics::{JointDef, JointKindDef, Vec2, WeldJointDef};
    let chars = characters();
    let options = SimOptions {
        physics: abyssal_sim::SceneOptions {
            submarine_forces: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let sub_velocity = |latched: bool| {
        let prefabs = map_prefabs();
        // 7 % water: neutral buoyancy (`physics.md` §6.4), the sub at rest.
        let xml = r#"<Submarine name="Room" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000" water="70000"/></Submarine>"#;
        let doc = Document::parse(xml).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, options);
        sim.set_enemy_ai_enabled(false);
        let biter = sim
            .spawn_character(&chars, "Biter", [0.0, -800.0])
            .expect("biter");
        sim.tick();
        let (limb, collider, mass) = {
            let (_, rd) = sim.character(biter).expect("biter");
            (
                rd.limbs[0].body,
                rd.collider().expect("collider").body,
                rd.mass,
            )
        };
        let base = sim.physics().submarine_drag(0);
        if latched {
            let mut physics = sim.world_mut().resource_mut::<abyssal_sim::sim::Physics>();
            let solver = physics.0.solver_mut();
            let sub = solver
                .bodies()
                .find(|&b| solver.body(b).is_some_and(|b| b.mass() > 1000.0))
                .expect("sub body");
            for a in [limb, collider] {
                let p = solver.body(a).expect("body").position();
                let lb = solver.body(sub).expect("sub").local_point(p);
                solver
                    .create_joint(&JointDef::new(
                        a,
                        sub,
                        JointKindDef::Weld(WeldJointDef {
                            local_anchor_a: Vec2::ZERO,
                            local_anchor_b: lb,
                            reference_angle: 0.0,
                            frequency_hz: 10.0,
                            damping_ratio: 0.5,
                            body_b_infinite_mass: true,
                        }),
                    ))
                    .expect("joint");
            }
        }
        sim.tick();
        let drag = sim.physics().submarine_drag(0);
        // The creature pulls hard on the joint every tick.
        for _ in 0..120 {
            {
                let mut physics = sim.world_mut().resource_mut::<abyssal_sim::sim::Physics>();
                let solver = physics.0.solver_mut();
                solver
                    .set_linear_velocity(limb, Vec2::new(5.0, -5.0))
                    .expect("velocity");
            }
            sim.tick();
        }
        let v = sim.physics().submarine_velocity(0);
        (v, base, drag, mass)
    };
    let (free, base, drag_free, mass) = sub_velocity(false);
    let (held, _, drag_held, _) = sub_velocity(true);
    assert_eq!(drag_free, base, "no joint: base drag");
    assert_eq!(base, (0.01, 0.05));
    let extra = mass / 5000.0;
    assert!(
        (drag_held.0 - (0.01 + extra)).abs() < 1e-6 && (drag_held.1 - (0.05 + extra)).abs() < 1e-6,
        "one limb joint adds mass/5000: {drag_held:?} (mass {mass})"
    );
    assert!(
        (free - held).length() < 1e-5,
        "the weld transfers nothing: {free:?} vs {held:?}"
    );
}
