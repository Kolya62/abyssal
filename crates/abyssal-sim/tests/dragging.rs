// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Grabbing and dragging characters, CPR and health-interface treatment on
//! hand-written fixtures (`docs/specs/cpr-and-dragging.md` §11,
//! `docs/specs/medical-treatment.md` §11).

#[path = "dragging/mods.rs"]
mod mods;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::JointKind;
use abyssal_sim::sim::characters::{MovementInput, Ragdoll};
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::medical::TreatmentRefusal;
use abyssal_sim::sim::{EntityIndex, GameId};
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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true" specifierTags="true" needsair="true">
  <health vitality="100" usehealthwindow="true">
    <Limb name="Torso"/><Limb name="Head"/><Limb name="LeftArm"/><Limb name="RightArm"/>
    <Limb name="LeftLeg"/><Limb name="RightLeg"/>
  </health>
  <inventory slots="Card, RightHand, LeftHand, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" radius="12" height="40" density="10" healthindex="0"/>
  <limb id="1" type="Head" radius="12" density="10" healthindex="1"/>
  <limb id="2" type="Waist" radius="10" density="10" healthindex="0"/>
  <limb id="3" type="LeftThigh" width="14" height="40" density="10" healthindex="4"/>
  <limb id="4" type="LeftLeg" width="12" height="40" density="10" healthindex="4"/>
  <limb id="5" type="LeftFoot" width="20" height="8" density="10" pullpos="6,0" healthindex="4"/>
  <limb id="6" type="RightThigh" width="14" height="40" density="10" healthindex="5"/>
  <limb id="7" type="RightLeg" width="12" height="40" density="10" healthindex="5"/>
  <limb id="8" type="RightFoot" width="20" height="8" density="10" pullpos="6,0" healthindex="5"/>
  <limb id="9" type="LeftArm" width="15" height="30" density="12" healthindex="2"/>
  <limb id="10" type="LeftForearm" width="13" height="28" density="12" healthindex="2"/>
  <limb id="11" type="LeftHand" width="13" height="20" density="12" healthindex="2"/>
  <limb id="12" type="RightArm" width="15" height="30" density="12" healthindex="3"/>
  <limb id="13" type="RightForearm" width="13" height="28" density="12" healthindex="3"/>
  <limb id="14" type="RightHand" width="13" height="20" density="12" healthindex="3"/>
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

const WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

/// A non-humanoid eater (`animation.md` §16.8): a fast eater so bites come
/// often.
const EATER: &str = r#"<Character SpeciesName="Eater" humanoid="false" caneat="true" eatingspeed="200">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const EATER_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="25" height="60"/>
  <limb id="0" type="Torso" radius="20" density="20"/>
  <limb id="1" type="Head" radius="16" density="20" mouthpos="0,0"/>
  <limb id="2" type="Tail" width="40" height="14" density="20"/>
  <joint limb1="0" limb2="1" limb1anchor="20,0" limb2anchor="-14,0" lowerlimit="-30" upperlimit="30"/>
  <joint limb1="0" limb2="2" limb1anchor="-20,0" limb2anchor="18,0" lowerlimit="-45" upperlimit="45"/>
</Ragdoll>"#;

const EATER_SWIM_SLOW: &str = r#"<EaterSwimSlow animationtype="SwimSlow" movementspeed="3"
  steertorque="20" waveamplitude="10" wavelength="60" torsotorque="50" headtorque="30"
  tailtorque="40" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"/>"#;

const EATER_SWIM_FAST: &str = r#"<EaterSwimFast animationtype="SwimFast" movementspeed="6"
  steertorque="30" waveamplitude="15" wavelength="80" torsotorque="60" headtorque="40"
  tailtorque="50" headangle="90" torsoangle="90" tailangle="90" flip="false" mirror="false"/>"#;

/// Hand-written afflictions (not the game's values): `oxygenlow` lowers
/// vitality 1:1 so oxygen −40 leaves the character unconscious.
const AFFLICTIONS: &str = r#"<Afflictions>
  <CPRSettings revivechanceperskill="0.007" revivechanceexponent="2" revivechancemin="0.05"
    revivechancemax="0.5" stabilizationperskill="0.02" stabilizationmin="0.5" stabilizationmax="2"
    damageskillthreshold="50" damageskillmultiplier="0.05" insufficientskillaffliction="internaldamage"/>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" minvitalitydecrease="0" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

fn characters(health: bool) -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"), RAGDOLL),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), CROUCH),
        (format!("{dir}/Animations/WalkerSwimSlow.xml"), SWIM_SLOW),
        (format!("{dir}/Animations/WalkerSwimFast.xml"), SWIM_FAST),
        ("/Content/Characters/Eater/Eater.xml".to_owned(), EATER),
        (
            "/Content/Characters/Eater/Ragdolls/EaterDefaultRagdoll.xml".to_owned(),
            EATER_RAGDOLL,
        ),
        (
            "/Content/Characters/Eater/Animations/EaterSwimSlow.xml".to_owned(),
            EATER_SWIM_SLOW,
        ),
        (
            "/Content/Characters/Eater/Animations/EaterSwimFast.xml".to_owned(),
            EATER_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let list: Vec<CharacterFile> = [0usize, 7]
        .into_iter()
        .map(|k| {
            let doc: &'static Document =
                Box::leak(Box::new(Document::parse(files[k].1).expect("character")));
            CharacterFile {
                root: &doc.root,
                priority: 0,
                package: "Test",
                file: files[k].0.trim_start_matches('/').to_owned(),
                path: PathBuf::from(&files[k].0),
                vanilla: true,
            }
        })
        .collect();
    let prefabs = if health {
        let aff: &'static Document =
            Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
        let reg = AfflictionPrefabs::build(&[AfflictionFile {
            root: &aff.root,
            priority: 0,
            file: "afflictions.xml".to_owned(),
        }]);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        CharacterPrefabs::build_with_afflictions(&list, &fs, reg)
    } else {
        CharacterPrefabs::build(&list, &fs)
    };
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

/// Hand-written treatment items shaped like the vanilla ones (values ours).
const ITEMS: &str = r#"<Items>
  <Item identifier="testbandage" tags="smallitem,medical" useinhealthinterface="true">
    <Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" HitOnlyCharacters="true" reload="1.0">
      <RequiredSkill identifier="medical" level="40"/>
      <StatusEffect type="OnUse" target="This" Condition="-100.0" setvalue="true"/>
      <StatusEffect statuseffecttags="medical" type="OnSuccess" target="This, Limb" duration="20.0">
        <ReduceAffliction type="bleeding" amount="1.5"/>
      </StatusEffect>
      <StatusEffect statuseffecttags="medical" type="OnFailure" target="This, Limb" duration="20.0">
        <ReduceAffliction type="bleeding" amount="1.125"/>
      </StatusEffect>
      <StatusEffect type="OnBroken" target="This"><Remove/></StatusEffect>
    </MeleeWeapon>
  </Item>
  <Item identifier="testsyringe" tags="smallitem,medical,syringe" useinhealthinterface="true">
    <Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" HitOnlyCharacters="true" reload="1.0">
      <RequiredSkill identifier="medical" level="20"/>
      <StatusEffect type="OnSuccess" target="This" Condition="-100.0" setvalue="true"/>
      <StatusEffect type="OnSuccess" target="UseTarget" duration="2.0">
        <ReduceAffliction identifier="internaldamage" amount="5"/>
      </StatusEffect>
      <StatusEffect type="OnFailure" target="This" Condition="-100.0" setvalue="true"/>
      <StatusEffect type="OnFailure" target="UseTarget" duration="2.0">
        <ReduceAffliction identifier="internaldamage" amount="5"/>
      </StatusEffect>
      <StatusEffect type="OnBroken" target="This"><Remove/></StatusEffect>
    </MeleeWeapon>
    <Projectile characterusable="false" launchimpulse="18" inheritstatuseffectsfrom="MeleeWeapon"
      inheritrequiredskillsfrom="MeleeWeapon"/>
  </Item>
  <Item identifier="twohanded" tags="smallitem,medical" useinhealthinterface="true"
      useinhealthinterfaceminhandsrequired="3">
    <Sprite texture="t.png" sourcerect="0,0,8,8"/>
    <Holdable slots="Any,RightHand,LeftHand" characterusable="false"/>
  </Item>
  <Item identifier="wrench" tags="smallitem,tool"><Sprite texture="r.png" sourcerect="0,0,16,8"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
</Items>"#;

const JOBS: &str = r#"<Jobs>
  <Job identifier="medic">
    <Skills><Skill identifier="medical" level="40,40" primary="true"/></Skills>
  </Job>
</Jobs>"#;

const FLOOR: f32 = -200.0;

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

/// One room x −1000…1000, y −200…200 with a floor at y = −200.
fn room() -> Simulation {
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
    </Submarine>"#;
    let prefabs = map_prefabs();
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let jobs = Document::parse(JOBS).expect("jobs");
    let settings =
        Document::parse(r#"<SkillSettings SkillIncreasePerCprRevive="40"/>"#).expect("settings");
    let content = CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[(&settings.root, 0)],
        &[],
    );
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    sim.set_crew_content(Arc::new(content), false, false);
    sim
}

/// A walker at `x`; `controlled` gives it a movement input; `medic` gives
/// it the medic job (medical 40).
fn walker(
    sim: &mut Simulation,
    chars: &CharacterPrefabs,
    x: f32,
    controlled: bool,
    medic: bool,
) -> EntityId {
    let at = [x, FLOOR + 115.0];
    let ch = if medic {
        let job = sim.crew_content().jobs.get("medic").cloned().expect("job");
        let info = sim.create_info(chars, "Walker", Some((job, 0)), "Medic");
        sim.spawn_with_info(chars, info, at).expect("spawn")
    } else {
        sim.spawn_character(chars, "Walker", at).expect("spawn")
    };
    // `spawn_with_info` creates the inventory already.
    let _ = sim.create_character_inventory(chars, ch, "");
    if controlled {
        assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    }
    ch
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

fn collider(sim: &Simulation, ch: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .expect("character")
        .collider
        .position
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

/// The pull joint of a limb type: enabled and max force.
fn pull_joint(
    sim: &Simulation,
    ch: EntityId,
    t: abyssal_content::characters::LimbType,
) -> (bool, f32) {
    let rd = sim
        .world()
        .get::<Ragdoll>(entity(sim, ch))
        .expect("ragdoll");
    let l = rd.limb_of_type(t).expect("limb");
    let j = rd.limbs[l].pull_joint.expect("pull joint");
    let joint = sim.physics().solver().joint(j).expect("joint");
    let force = match joint.kind() {
        JointKind::Mouse(m) => m.max_force(),
        _ => 0.0,
    };
    (joint.is_enabled(), force)
}

fn selected(sim: &Simulation, ch: EntityId) -> Option<EntityId> {
    sim.interaction(ch).and_then(|v| v.selected_character)
}

fn affliction(sim: &Simulation, ch: EntityId, id: &str, limb_health: Option<usize>) -> f32 {
    let reg = sim.affliction_prefabs().expect("registry");
    sim.character_health(ch)
        .expect("health")
        .afflictions()
        .filter(|(a, l)| reg.prefabs[a.prefab].identifier == id && *l == limb_health)
        .map(|(a, _)| a.strength)
        .sum()
}

// ---------------------------------------------------------------------------
// Predicates and the relation (§1, §2).

#[test]
fn draggable_predicate_table() {
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -100.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    // Conscious, not stunned: no.
    assert!(!sim.can_drag_character(h, t));
    // A stun of exactly 1 s does not knock down; 1.01 s does (§10 quirk 7).
    sim.set_character_stun(t, 1.0 + 1.0 / 60.0, true);
    sim.tick();
    assert!(!sim.can_drag_character(h, t), "stun 1.0 after one tick");
    sim.set_character_stun(t, 1.2, true);
    sim.tick();
    assert!(sim.can_drag_character(h, t), "stun > 1 s");
    sim.set_character_stun(t, 0.0, true);
    run(&mut sim, 2);
    assert!(!sim.can_drag_character(h, t));
    // Incapacitated or dead: yes.
    sim.set_character_incapacitated(t, true);
    sim.tick();
    assert!(sim.can_drag_character(h, t));
    sim.set_character_incapacitated(t, false);
    sim.kill_character(t);
    sim.tick();
    assert!(sim.can_drag_character(h, t));
    // A holder without hands cannot drag.
    for limb in [11usize, 14] {
        sim.try_sever_limb(h, limb, 1.0, -1.0, false, false);
    }
    assert!(!sim.can_drag_character(h, t));
}

#[test]
fn grab_key_selects_and_releases() {
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.set_character_incapacitated(t, true);
    run(&mut sim, 60);
    let at = collider(&sim, t);
    let press = |sim: &mut Simulation, grab: bool| {
        let mut input = InteractionInput::default();
        if grab {
            input.grab = KeyState {
                held: true,
                hit: true,
            };
        }
        sim.set_character_cursor(h, Some(at));
        sim.set_interaction_input(h, input);
        sim.tick();
        sim.set_interaction_input(h, InteractionInput::default());
    };
    for _ in 0..4 {
        press(&mut sim, false);
    }
    assert_eq!(
        sim.interaction(h).and_then(|v| v.focused_character),
        Some(t)
    );
    press(&mut sim, true);
    assert_eq!(selected(&sim, h), Some(t), "Grab selects (§2.1 step 2)");
    assert_eq!(sim.selected_by(t), Some(h));
    press(&mut sim, true);
    assert_eq!(selected(&sim, h), None, "Grab again releases (§2.1 step 1)");
    assert_eq!(sim.selected_by(t), None);
}

#[test]
fn bookkeeping_with_two_holders() {
    let chars = characters(false);
    let mut sim = room();
    let a = walker(&mut sim, &chars, -60.0, false, false);
    let b = walker(&mut sim, &chars, 60.0, false, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.set_character_incapacitated(t, true);
    run(&mut sim, 30);
    sim.set_selected_character(a, Some(t));
    sim.set_selected_character(b, Some(t));
    assert_eq!(sim.selected_by(t), Some(b));
    sim.set_selected_character(b, None);
    assert_eq!(sim.selected_by(t), Some(a), "the other holder takes over");
    sim.set_selected_character(a, None);
    assert_eq!(sim.selected_by(t), None);
}

#[test]
fn reach_check_releases_far_targets() {
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -100.0, true, false);
    let near = walker(&mut sim, &chars, 0.0, false, false);
    let far = walker(&mut sim, &chars, 400.0, false, false);
    for c in [near, far] {
        sim.set_character_incapacitated(c, true);
    }
    run(&mut sim, 60);
    sim.set_selected_character(h, Some(near));
    run(&mut sim, 5);
    assert_eq!(selected(&sim, h), Some(near), "100 px: kept");
    sim.set_selected_character(h, Some(far));
    sim.tick();
    assert_eq!(selected(&sim, h), None, "500 px and no limb within 2 m");
}

// ---------------------------------------------------------------------------
// The drag step (§3).

#[test]
fn drag_pulls_forearms_with_the_drag_forces() {
    use abyssal_content::characters::LimbType as L;
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.set_character_incapacitated(t, true);
    run(&mut sim, 90);
    sim.set_selected_character(h, Some(t));
    sim.tick();
    // §3.3 step 2.6 (forearm branch): hands and forearms at 5000.
    for limb in [L::LeftHand, L::RightHand] {
        assert_eq!(pull_joint(&sim, h, limb), (true, 5000.0), "{limb:?}");
    }
    for limb in [L::LeftForearm, L::RightForearm] {
        assert_eq!(pull_joint(&sim, t, limb), (true, 5000.0), "{limb:?}");
    }
    // Severed forearms: the torso is pulled at 200 (§3.3 steps 2.1, 2.6).
    sim.try_sever_limb(t, 10, 1.0, -1.0, false, false);
    sim.try_sever_limb(t, 13, 1.0, -1.0, false, false);
    sim.tick();
    assert_eq!(pull_joint(&sim, t, L::Torso), (true, 200.0));
    // `release` resets the joints of a target without input (§2.2).
    sim.set_selected_character(h, None);
    assert!(!pull_joint(&sim, t, L::Torso).0);
}

#[test]
fn dragging_limits_the_holders_speed() {
    let chars = characters(false);
    // Walking away alone.
    let mut free = room();
    let h0 = walker(&mut free, &chars, -60.0, true, false);
    let t0 = walker(&mut free, &chars, 0.0, false, false);
    free.set_character_incapacitated(t0, true);
    run(&mut free, 90);
    free.set_character_input(
        h0,
        Some(MovementInput {
            left: true,
            run: true,
            ..MovementInput::default()
        }),
    );
    run(&mut free, 120);
    let gap_free = collider(&free, t0)[0] - collider(&free, h0)[0];
    // Walking away while dragging: no running, × clamp(1.5 − d, 0, 1).
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.set_character_incapacitated(t, true);
    run(&mut sim, 90);
    sim.set_selected_character(h, Some(t));
    sim.set_character_input(
        h,
        Some(MovementInput {
            left: true,
            run: true,
            ..MovementInput::default()
        }),
    );
    run(&mut sim, 120);
    let start = -60.0f32;
    let moved = start - collider(&sim, h)[0];
    let gap = (collider(&sim, t)[0] - collider(&sim, h)[0]).abs();
    assert!(gap_free > 300.0, "alone the walker runs off: {gap_free}");
    assert!(gap < 150.0, "the holder cannot outpace the target: {gap}");
    assert!(moved > 20.0, "but it does move: {moved}");
    assert_eq!(selected(&sim, h), Some(t));
}

#[test]
fn climbing_releases_a_conscious_target() {
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 60);
    sim.set_selected_character(h, Some(t));
    sim.tick();
    assert_eq!(selected(&sim, h), Some(t), "treating a conscious character");
    let p = collider(&sim, h);
    sim.set_character_ladder(
        h,
        Some(abyssal_sim::sim::characters::LadderGrip {
            left: p[0] - 20.0,
            top: p[1] + 200.0,
            width: 40.0,
            height: 400.0,
            sub: None,
        }),
    );
    run(&mut sim, 3);
    assert_eq!(selected(&sim, h), None, "§3.2 step 1");
}

// ---------------------------------------------------------------------------
// CPR (§4).

/// A medic holding an unconscious walker (vitality −20, oxygen −40) in an
/// aired room.
fn cpr_scene(skill: f32) -> (Simulation, EntityId, EntityId) {
    let chars = characters(true);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, true);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    assert!(sim.set_character_skill(h, "medical", skill));
    run(&mut sim, 60);
    // Unconscious from damage (vitality −20), short of breath.
    assert!(sim.apply_affliction(t, "internaldamage", 120.0, Some(0), false));
    sim.set_character_oxygen(t, -40.0);
    sim.tick();
    sim.set_selected_character(h, Some(t));
    (sim, h, t)
}

#[test]
fn cpr_start_and_stop_rules() {
    let (mut sim, h, t) = cpr_scene(30.0);
    let unconscious = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == t)
        .and_then(|c| c.health.clone())
        .is_some_and(|h| h.unconscious);
    assert!(
        unconscious,
        "internal damage 120 makes the fixture unconscious"
    );
    assert!(sim.toggle_cpr(h));
    sim.tick();
    assert!(sim.doing_cpr(h));
    // The button toggles it off again.
    assert!(!sim.toggle_cpr(h));
    sim.tick();
    assert!(!sim.doing_cpr(h));
    // Holding nobody: refused; an invalid CPR stops in the per-tick check.
    sim.set_selected_character(h, None);
    assert!(!sim.toggle_cpr(h));
    sim.set_cpr(h, true);
    sim.tick();
    assert!(!sim.doing_cpr(h), "§4.2 step 1");
}

#[test]
fn cpr_pumps_on_tick_62_and_damages_low_skill() {
    let (mut sim, h, t) = cpr_scene(30.0);
    assert!(sim.toggle_cpr(h));
    // Ticks 1…61: no pump yet.
    run(&mut sim, 61);
    assert!(sim.doing_cpr(h));
    assert_eq!(affliction(&sim, t, "internaldamage", Some(0)), 120.0);
    // Tick 62: the first pump deals (50 − 30) × 0.05 = 1 internal damage.
    sim.tick();
    let d = affliction(&sim, t, "internaldamage", Some(0));
    assert!((d - 121.0).abs() < 1e-3, "{d}");
    // Next pump 61 ticks later (tick 123).
    run(&mut sim, 60);
    assert!((affliction(&sim, t, "internaldamage", Some(0)) - 121.0).abs() < 1e-3);
    sim.tick();
    assert!((affliction(&sim, t, "internaldamage", Some(0)) - 122.0).abs() < 1e-3);
}

#[test]
fn cpr_skill_50_does_no_damage_and_raises_oxygen() {
    let (mut sim, h, t) = cpr_scene(50.0);
    let before = sim.character_health(t).expect("health").oxygen(false);
    assert!(sim.toggle_cpr(h));
    run(&mut sim, 125);
    assert_eq!(affliction(&sim, t, "internaldamage", Some(0)), 120.0);
    let after = sim.character_health(t).expect("health").oxygen(false);
    // +0.5/s (CPR) + 1.0/s (stabilisation) against the unconscious loss,
    // or a revive (oxygen ≥ 10): either way oxygen rose.
    assert!(after > before, "{before} → {after}");
    // Without CPR the same patient does not gain any.
    let (mut idle, _, t2) = cpr_scene(50.0);
    let b2 = idle.character_health(t2).expect("health").oxygen(false);
    run(&mut idle, 125);
    let a2 = idle.character_health(t2).expect("health").oxygen(false);
    assert!(a2 <= b2 && after - before > 1.0, "{b2} → {a2}");
}

#[test]
fn cpr_continues_on_a_dead_target() {
    let (mut sim, h, t) = cpr_scene(50.0);
    assert!(sim.toggle_cpr(h));
    sim.tick();
    sim.kill_character(t);
    run(&mut sim, 5);
    assert!(sim.doing_cpr(h), "§10 quirk 1");
}

// ---------------------------------------------------------------------------
// Treatment (medical-treatment.md §2, §9).

fn item_of(sim: &mut Simulation, ch: EntityId, identifier: &str) -> EntityId {
    sim.spawn_item_in_inventory(ch, identifier)
        .expect("item fits")
}

fn exists(sim: &Simulation, id: EntityId) -> bool {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .is_some_and(|e| sim.world().get::<GameId>(e).is_some())
}

#[test]
fn bandage_on_a_bleeding_arm() {
    // §9.1 without the natural decay: skill 40 vs 40 → DoS 0.5 → always
    // OnSuccess; −1.5/s on the left arm for 20 s; the bandage is used up.
    let chars = characters(true);
    let mut sim = room();
    let healer = walker(&mut sim, &chars, -60.0, true, true);
    let patient = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    let arm = 9; // LeftArm, limb health 2.
    assert!(sim.apply_affliction(patient, "bleeding", 20.0, Some(arm), false));
    let bandage = item_of(&mut sim, healer, "testbandage");
    assert_eq!(sim.carried_item(healer, "TestBandage"), Some(bandage));
    sim.set_selected_character(healer, Some(patient));
    let before = affliction(&sim, patient, "bleeding", Some(2));
    assert!(before > 19.0);
    sim.treat_limb_health(healer, patient, bandage, Some(2))
        .expect("treated");
    run(&mut sim, 60);
    let after = affliction(&sim, patient, "bleeding", Some(2));
    assert!(
        (before - after - 1.5).abs() < 0.1,
        "−1.5 per second: {before} → {after}"
    );
    assert!(
        !exists(&sim, bandage),
        "OnUse breaks it, OnBroken removes it"
    );
    run(&mut sim, 60 * 13);
    assert_eq!(affliction(&sim, patient, "bleeding", Some(2)), 0.0);
}

#[test]
fn self_treatment_through_the_health_window() {
    let chars = characters(true);
    let mut sim = room();
    let me = walker(&mut sim, &chars, 0.0, true, true);
    run(&mut sim, 30);
    assert!(sim.apply_affliction(me, "bleeding", 10.0, Some(12), false));
    let bandage = item_of(&mut sim, me, "testbandage");
    // §10 quirk 8: no selection needed for oneself.
    sim.treat_limb_health(me, me, bandage, Some(3))
        .expect("treated");
    run(&mut sim, 120);
    let left = affliction(&sim, me, "bleeding", Some(3));
    assert!((left - 7.0).abs() < 0.2, "{left}");
}

#[test]
fn syringe_applies_once_through_two_components() {
    // §4.2 / §9.2: the MeleeWeapon breaks the item in its conditional list;
    // its OnUse list and the Projectile's inherited lists are skipped.
    let chars = characters(true);
    let mut sim = room();
    let healer = walker(&mut sim, &chars, -60.0, true, true);
    let patient = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    assert!(sim.apply_affliction(patient, "internaldamage", 30.0, Some(0), false));
    let syringe = item_of(&mut sim, healer, "testsyringe");
    sim.set_selected_character(healer, Some(patient));
    sim.treat_limb_health(healer, patient, syringe, None)
        .expect("treated");
    run(&mut sim, 180);
    let left = affliction(&sim, patient, "internaldamage", Some(0));
    assert!((left - 20.0).abs() < 0.5, "one 2 s entry of −5/s: {left}");
    assert!(!exists(&sim, syringe));
}

#[test]
fn refused_treatments() {
    let chars = characters(true);
    let mut sim = room();
    let healer = walker(&mut sim, &chars, -60.0, true, true);
    let patient = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    let wrench = item_of(&mut sim, healer, "wrench");
    assert_eq!(
        sim.treat_limb_health(healer, patient, wrench, None),
        Err(TreatmentRefusal::NotTreatment)
    );
    let big = item_of(&mut sim, healer, "twohanded");
    assert_eq!(
        sim.treat_limb_health(healer, patient, big, None),
        Err(TreatmentRefusal::Hands { required: 3 })
    );
    let bandage = item_of(&mut sim, healer, "testbandage");
    sim.kill_character(patient);
    sim.tick();
    assert_eq!(
        sim.treat_limb_health(healer, patient, bandage, Some(2)),
        Err(TreatmentRefusal::Dead)
    );
    assert!(exists(&sim, bandage), "a refused bandage stays");
}

#[test]
fn health_key_reach_and_window_rules() {
    let chars = characters(true);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -100.0, true, false);
    let near = walker(&mut sim, &chars, 0.0, false, false);
    let far = walker(&mut sim, &chars, 200.0, false, false);
    run(&mut sim, 60);
    // Friendly (same species and team), within 160 px; not the far one.
    assert!(sim.can_heal_character(h, near));
    assert!(!sim.can_heal_character(h, far));
    assert!(!sim.can_heal_character(h, h));
}

// ---------------------------------------------------------------------------
// Severing release (cpr-and-dragging.md §11 test 10).

#[test]
fn severing_a_hand_releases_the_hold() {
    let chars = characters(false);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.set_character_incapacitated(t, true);
    run(&mut sim, 60);
    let wrench = item_of(&mut sim, h, "wrench");
    assert!(sim.equip_item(h, wrench));
    let held = |sim: &Simulation| {
        let store = sim.inventories().expect("inventories");
        store
            .character_inventory(h)
            .and_then(|i| store.get(i))
            .is_some_and(|i| i.contains(wrench))
    };
    assert!(held(&sim));
    // Severing the left forearm (the left hand goes with it) releases.
    sim.set_selected_character(h, Some(t));
    sim.tick();
    assert!(sim.try_sever_limb(h, 10, 1.0, -1.0, false, false));
    assert_eq!(selected(&sim, h), None, "left forearm and hand cut off");
    // One hand left: holding works again until any later sever.
    sim.set_selected_character(h, Some(t));
    run(&mut sim, 3);
    assert_eq!(selected(&sim, h), Some(t));
    // Quirk: an unrelated sever (the left upper arm) releases too: the hand
    // lost earlier is still among the limbs cut off from the main limb.
    assert!(sim.try_sever_limb(h, 9, 1.0, -1.0, false, false));
    assert_eq!(selected(&sim, h), None, "unrelated sever after a lost hand");
    // The other hand alone: released, and its item drops.
    sim.set_selected_character(h, Some(t));
    run(&mut sim, 1);
    let had = held(&sim);
    assert!(sim.try_sever_limb(h, 14, 1.0, -1.0, false, false));
    assert_eq!(selected(&sim, h), None);
    assert!(had && !held(&sim), "the right hand's item dropped");
}

// ---------------------------------------------------------------------------
// Eating a dead body (animation.md §21 test 13).

#[test]
fn eating_a_dead_body_changes_no_health() {
    use abyssal_sim::sim::characters::CharacterEvent;
    use abyssal_sim::sim::characters::health::HealthEvent;
    let chars = characters(true);
    let mut sim = room();
    let body = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    let carried = sim
        .spawn_item_in_inventory(body, "wrench")
        .expect("something in its pockets");
    assert!(sim.apply_affliction(body, "bleeding", 30.0, Some(0), false));
    sim.kill_character(body);
    // A flooded room: a fish out of water cannot move and so cannot hold
    // anyone (`interaction.md` §7.2 forced deselection).
    {
        let world = sim.world_mut();
        let mut q = world.query::<&mut abyssal_sim::sim::HullState>();
        for mut h in q.iter_mut(world) {
            let v = h.volume();
            h.set_water(0.9 * v);
        }
    }
    run(&mut sim, 60);
    let at = collider(&sim, body);
    let eater = sim
        .spawn_character(&chars, "Eater", [at[0] + 30.0, at[1]])
        .expect("eater");
    sim.tick();
    let before: Vec<(String, f32, Option<usize>)> = {
        let reg = sim.affliction_prefabs().expect("registry");
        sim.character_health(body)
            .expect("health")
            .afflictions()
            .map(|(a, l)| (reg.prefabs[a.prefab].identifier.clone(), a.strength, l))
            .collect()
    };
    sim.take_health_events();
    sim.take_character_events();
    sim.set_selected_character(eater, Some(body));
    let snapshot_of = |sim: &Simulation| -> Option<Vec<(String, f32, Option<usize>)>> {
        let reg = sim.affliction_prefabs()?;
        Some(
            sim.character_health(body)?
                .afflictions()
                .map(|(a, l)| (reg.prefabs[a.prefab].identifier.clone(), a.strength, l))
                .collect(),
        )
    };
    let mut hits = 0;
    let mut severed = 0;
    for _ in 0..600 {
        sim.tick();
        if let Some(now) = snapshot_of(&sim) {
            assert_eq!(before, now, "eating never admits its hits");
        }
        if selected(&sim, eater).is_none() {
            break;
        }
        hits += sim
            .take_health_events()
            .iter()
            .filter(|e| matches!(e, HealthEvent::LimbHit { .. }))
            .count();
        severed += sim
            .take_character_events()
            .iter()
            .filter(|e| matches!(e, CharacterEvent::Severed { .. }))
            .count();
    }
    assert!(hits > 0, "cosmetic hits are reported");
    assert!(severed > 0, "bites sever joints");
    // With nothing severable left the body is eaten up: removed, released.
    assert_eq!(selected(&sim, eater), None);
    // The eater is lighter: it leaves what the body carried (audit M22).
    assert!(exists(&sim, carried), "the wrench is left behind");
}

#[test]
fn bite_boundary_needs_a_previous_fraction_above_half() {
    use abyssal_sim::sim::characters::drag::bite;
    assert!(bite(1.01, 0.02), "0.99 → 1.01");
    assert!(bite(2.2, 0.3), "1.9 → 2.2");
    assert!(!bite(1.01, 0.6), "0.41 → 1.01: previous fraction below 0.5");
    assert!(!bite(1.0, 0.5), "previous fraction exactly 0.5");
    assert!(!bite(0.6, 0.02), "no integer crossed");
    assert!(!bite(1.6, 0.2), "fraction above 0.5 now");
}

/// `ragdoll.md` §9.4 (audit M33): a corpse at rest wakes when somebody takes
/// hold of it.
#[test]
fn a_corpse_at_rest_wakes_when_grabbed() {
    let chars = characters(true);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    run(&mut sim, 30);
    let damage = sim
        .affliction_prefabs()
        .and_then(|r| r.index("internaldamage"))
        .expect("affliction");
    sim.damage_character(
        t,
        abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
        &[abyssal_sim::sim::characters::health::AttackAffliction::new(
            damage, 5000.0,
        )],
        0.0,
        1.0,
        None,
    );
    let awake = |sim: &Simulation| {
        let rd = sim.world().get::<Ragdoll>(entity(sim, t)).expect("ragdoll");
        let solver = sim.physics().solver();
        rd.limbs
            .iter()
            .any(|l| solver.body(l.body).is_some_and(|b| b.is_enabled()))
    };
    let rested = (0..1800).any(|_| {
        sim.tick();
        !awake(&sim)
    });
    assert!(rested, "the corpse comes to rest");
    sim.set_selected_character(h, Some(t));
    run(&mut sim, 3);
    assert!(awake(&sim), "it wakes in the hands");
}

/// `level-ruins-wrecks.md` §6 step 5.9: the money a body carries goes to the
/// bank when the player takes hold of it, once.
#[test]
fn a_body_gives_up_its_money() {
    use abyssal_sim::sim::campaign::CampaignEvent;
    use abyssal_sim::sim::events::CampaignRequest;
    use abyssal_sim::sim::purse::Purse;
    let chars = characters(true);
    let mut sim = room();
    let h = walker(&mut sim, &chars, -60.0, true, false);
    let t = walker(&mut sim, &chars, 0.0, false, false);
    sim.fill_purse(t, [10, 50]);
    let e = entity(&sim, t);
    let carried = sim.world().get::<Purse>(e).expect("purse").money;
    assert!((10..50).contains(&carried), "{carried}");
    let grab = |sim: &mut Simulation| -> Vec<i32> {
        sim.set_selected_character(h, Some(t));
        sim.tick();
        sim.set_selected_character(h, None);
        sim.take_campaign_events()
            .into_iter()
            .filter_map(|e| match e {
                CampaignEvent::Request(CampaignRequest::Money { amount, .. }) => Some(amount),
                _ => None,
            })
            .collect()
    };
    assert_eq!(grab(&mut sim), [], "the living keep theirs");
    assert!(sim.kill_character(t));
    assert_eq!(grab(&mut sim), [carried]);
    assert_eq!(grab(&mut sim), []);
}

/// `character-hud.md` §9: who gives in dies at once of what ails it most.
#[test]
fn giving_in_ends_it() {
    let chars = characters(true);
    let mut sim = room();
    let me = walker(&mut sim, &chars, 0.0, true, false);
    run(&mut sim, 10);
    assert!(sim.character_brief(me).is_some_and(|b| b.alive));
    sim.give_in(me);
    run(&mut sim, 2);
    assert!(sim.character_brief(me).is_some_and(|b| !b.alive));
}
