// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item damage, deterioration and repair on hand-written fixtures
//! (`docs/specs/repair.md` §17): the §15 worked examples (pump wear ticks,
//! repair durations, junction box overload), the success roll, sabotage,
//! tinkering, the quick-time boost, stopping, and the condition model.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CharacterInfo, Job, JobPrefab};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::repair::{DamageSource, RepairAction, RepairError, RepairEvent, RepairStats};
use abyssal_sim::sim::{EntityIndex, ItemCondition};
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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true">
  <health vitality="100"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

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
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const WALKER_RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const WALKER_CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const WALKER_SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const WALKER_SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (
            format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"),
            WALKER_RAGDOLL,
        ),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALKER_WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), WALKER_RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), WALKER_CROUCH),
        (
            format!("{dir}/Animations/WalkerSwimSlow.xml"),
            WALKER_SWIM_SLOW,
        ),
        (
            format!("{dir}/Animations/WalkerSwimFast.xml"),
            WALKER_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(WALKER).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(&files[0].0),
        vanilla: true,
    }];
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// The Humpback pump's values (§4.4) on a pump without power draw.
const PUMP_REPAIRABLE: &str = r#"deteriorationspeed="0.125" mindeteriorationdelay="60" maxdeteriorationdelay="270" MinDeteriorationCondition="0"
      RepairThreshold="80" MaxStressDeteriorationMultiplier="6" StressDeteriorationThreshold="0.9"
      StressDeteriorationIncreaseSpeed="0.05" StressDeteriorationDecreaseSpeed="0.1"
      FixDurationLowSkill="25" FixDurationHighSkill="5""#;

fn items_xml() -> String {
    format!(
        r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="wrench" tags="smallitem,wrench"><Sprite texture="r.png" sourcerect="0,0,16,8"/>
    <Holdable slots="RightHand,LeftHand,Any"/></Item>
  <Item identifier="hardwrench" tags="smallitem,wrench" addedrepairspeedmultiplier="0.4"><Sprite texture="r.png" sourcerect="0,0,16,8"/>
    <Holdable slots="RightHand,LeftHand,Any"/></Item>
  <Item identifier="rock" tags="smallitem"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Holdable slots="RightHand,LeftHand,Any"/></Item>
  <Item identifier="pump"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <Pump powerconsumption="0" maxflow="1"/>
    <Repairable {PUMP_REPAIRABLE}>
      <RequiredSkill identifier="mechanical" level="55"/>
      <RequiredItem items="wrench" type="Equipped"/>
    </Repairable></Item>
  <Item identifier="fragilepump"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <Pump powerconsumption="0" maxflow="1"/>
    <Repairable {PUMP_REPAIRABLE} MinSabotageCondition="10">
      <RequiredSkill identifier="mechanical" level="55"/>
      <RequiredItem items="wrench" type="Equipped"/>
      <StatusEffect type="OnFailure" target="This" Condition="-10"/>
      <StatusEffect type="OnUse" target="This" Condition="-1"/>
    </Repairable></Item>
  <Item identifier="console"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <Powered powerconsumption="10" minvoltage="0.5" isactive="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel>
    <Repairable deteriorationspeed="1" mindeteriorationcondition="0">
      <RequiredSkill identifier="electrical" level="40"/>
      <StatusEffect type="OnFailure" target="This" Condition="-10"/>
    </Repairable></Item>
  <Item identifier="bare"><Sprite texture="b.png" sourcerect="0,0,40,40"/>
    <Repairable/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-100" canbeoverloaded="false"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="cons"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="40"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="jb" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer fireprobability="0"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel>
    <Repairable deteriorationspeed="0.1" MinDeteriorationCondition="0" mindeteriorationdelay="120" maxdeteriorationdelay="720"/></Item>
  <Item identifier="armored" indestructible="true"><Sprite texture="a.png" sourcerect="0,0,8,8"/><Repairable/></Item>
  <Item identifier="target" damagedbyprojectiles="true" damagedbyexplosions="true" itemdamagemultiplier="0.5" explosiondamagemultiplier="0.2" ondamagedthreshold="3"><Sprite texture="a.png" sourcerect="0,0,8,8"/>
    <ItemComponent><StatusEffect type="OnDamaged" target="This" Condition="-50"/></ItemComponent></Item>
</Items>"#
    )
}

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(&items_xml()).expect("items")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &walls().root,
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

fn walls() -> &'static Document {
    Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls"),
    ))
}

const FLOOR: f32 = -200.0;

/// A room (hull 1, floor 2) with `body` items (ids from 3).
fn room(body: &str, seed: u32) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0"><Hull ID="1" rect="-1000,200,2000,400"/><Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>{body}</Submarine>"#
    );
    let prefabs = map_prefabs();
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
    Simulation::new(
        &world,
        &prefabs,
        SimOptions {
            unsynced_seed: seed,
            ..SimOptions::default()
        },
    )
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let e = sim.world().resource::<EntityIndex>().get(id).expect("item");
    sim.world()
        .get::<ItemCondition>(e)
        .expect("condition")
        .value
}

fn percent(sim: &Simulation, id: EntityId) -> f32 {
    sim.repair_progress(id).expect("repairable").fill * 100.0
}

/// A walker standing at x = 60 with `tool` in its right hand.
fn repairer(sim: &mut Simulation, tool: Option<&str>) -> (EntityId, Option<EntityId>) {
    let chars = characters();
    assert!(chars.errors.is_empty(), "{:?}", chars.errors);
    let ch = sim
        .spawn_character(&chars, "Walker", [60.0, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(&chars, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    // A job without skills: skill levels come from `set_character_skill`.
    let job = Job::bare(Arc::new(JobPrefab::new("tester")));
    assert!(sim.set_character_info(ch, CharacterInfo::with_job("Walker", "Tester", Some(job))));
    let tool = tool.map(|t| {
        let item = sim.spawn_item_in_inventory(ch, t).expect("tool");
        assert!(sim.equip_item(ch, item));
        item
    });
    for _ in 0..30 {
        sim.tick();
    }
    (ch, tool)
}

fn completed(events: &[RepairEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, RepairEvent::Completed { .. }))
}

/// §15.2: a powered, active pump with a 120 s delay drawn.
fn pump_wear_ticks(flow: u32) -> (u64, u64, u64) {
    let mut sim = room(
        &format!(
            r#"<Item ID="3" name="" identifier="pump" rect="-200,-120,40,40"><Pump flowpercentage="{flow}" IsOn="True"/></Item>"#
        ),
        1,
    );
    let pump = EntityId(3);
    sim.item_repair_mut(pump).expect("repairable").units[0].deterioration_timer = 120.0;
    let (mut first, mut below, mut broken) = (None, None, None);
    for _ in 0..70_000 {
        sim.tick();
        let t = sim.ticks();
        let c = condition(&sim, pump);
        if first.is_none() && c < 100.0 {
            first = Some(t);
        }
        if below.is_none() && percent(&sim, pump) < 80.0 {
            below = Some(t);
        }
        if c <= 0.0 {
            broken = Some(t);
            break;
        }
    }
    (
        first.expect("wears"),
        below.expect("below 80"),
        broken.expect("breaks"),
    )
}

#[test]
fn pump_wear_at_full_flow_matches_15_2() {
    assert_eq!(pump_wear_ticks(100), (7220, 8820, 15_210));
}

#[test]
fn pump_wear_at_half_flow_matches_15_2() {
    assert_eq!(pump_wear_ticks(50), (14_410, 24_000, 62_400));
}

/// A pump with flow 1 % (not > 1) or switched off is not in use: no wear,
/// and the delay does not count down.
#[test]
fn idle_pump_does_not_wear() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="-200,-120,40,40"><Pump flowpercentage="1" IsOn="True"/></Item>
           <Item ID="4" name="" identifier="pump" rect="200,-120,40,40"><Pump flowpercentage="100" IsOn="False"/></Item>"#,
        1,
    );
    for id in [3, 4] {
        sim.item_repair_mut(EntityId(id)).expect("repairable").units[0].deterioration_timer = 0.0;
    }
    for _ in 0..600 {
        sim.tick();
    }
    assert_eq!(condition(&sim, EntityId(3)), 100.0);
    assert_eq!(condition(&sim, EntityId(4)), 100.0);
    // The switched-off pump at 100 % builds no stress either (inactive).
    let r = sim.item_repair(EntityId(4)).expect("repairable");
    assert_eq!(r.units[0].stress_multiplier, 1.0);
    let r = sim.item_repair(EntityId(3)).expect("repairable");
    assert_eq!(r.units[0].tick_counter, 0, "60 steps ran");
}

/// §15.3: repairing a pump from 40 % with a plain wrench takes 738 / 558
/// / 378 ticks at mechanical 0 / 50 / 100 (no effects: no roll).
#[test]
fn repair_duration_matches_15_3() {
    for (skill, ticks) in [(0.0, 738), (50.0, 558), (100.0, 378)] {
        let mut sim = room(
            r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
            1,
        );
        let pump = EntityId(3);
        let (ch, _) = repairer(&mut sim, Some("wrench"));
        assert!(sim.set_character_skill(ch, "Mechanical", skill));
        assert!(sim.set_item_condition(pump, 40.0));
        assert!(sim.select_item(ch, Some(pump)));
        sim.take_repair_events();
        sim.request_repair(ch, pump, RepairAction::Repair)
            .expect("request");
        let mut n = 0;
        loop {
            sim.tick();
            n += 1;
            let events = sim.take_repair_events();
            if completed(&events) {
                break;
            }
            assert!(n < 2000, "skill {skill}: no completion");
        }
        assert_eq!(n, ticks, "skill {skill}");
        // Full = nearly equal to the max (relative 10⁻⁴).
        assert!(condition(&sim, pump) > 99.99);
        let progress = sim.repair_progress(pump).expect("progress");
        assert_eq!(progress.fixer, None);
        assert_eq!(
            sim.interaction(ch).expect("interaction").selected,
            None,
            "completion clears the selection"
        );
        let delay = sim.item_repair(pump).expect("r").units[0].deterioration_timer;
        assert!((60.0..=270.0).contains(&delay), "new delay {delay}");
    }
}

/// §7.3: a hardened wrench (0.4) at skill 50 repairs in 399 ticks; it is
/// chosen over a plain wrench in the other hand.
#[test]
fn best_tool_speeds_up_repairs() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    let hard = sim.spawn_item_in_inventory(ch, "hardwrench").expect("tool");
    assert!(sim.equip_item(ch, hard));
    assert!(sim.set_character_skill(ch, "mechanical", 50.0));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    sim.take_repair_events();
    sim.request_repair(ch, pump, RepairAction::Repair)
        .expect("request");
    let mut n = 0;
    while !completed(&sim.take_repair_events()) {
        sim.tick();
        n += 1;
        assert!(n < 2000);
    }
    assert_eq!(n, 399);
}

/// §7.2: the success roll applies OnFailure then OnUse and starts
/// nothing; with enough skill it always succeeds (OnUse only).
#[test]
fn success_roll_and_failure_effects() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="fragilepump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        7,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_item_condition(pump, 50.0));
    assert!(sim.select_item(ch, Some(pump)));
    // Skill 0: d = 0.225, failure chance 55 %. Count outcomes.
    let (mut failed, mut started) = (0, 0);
    for _ in 0..200 {
        let before = condition(&sim, pump);
        match sim.start_repair(ch, pump, RepairAction::Repair) {
            Ok(()) => {
                started += 1;
                assert!(
                    (condition(&sim, pump) - (before - 1.0)).abs() < 1e-4,
                    "OnUse only"
                );
                assert!(sim.stop_repair(ch, pump));
            }
            Err(RepairError::Failed) => {
                failed += 1;
                assert!(
                    (condition(&sim, pump) - (before - 11.0)).abs() < 1e-4,
                    "OnFailure and OnUse"
                );
            }
            Err(e) => panic!("{e}"),
        }
        assert!(sim.set_item_condition(pump, 50.0));
    }
    assert_eq!(failed + started, 200);
    assert!((80..=140).contains(&failed), "55 % failures: {failed}");
    // Skill 100: d = 0.725 > 0.5, never fails.
    assert!(sim.set_character_skill(ch, "mechanical", 100.0));
    for _ in 0..50 {
        sim.start_repair(ch, pump, RepairAction::Repair)
            .expect("no failure above d = 0.5");
        assert!(sim.stop_repair(ch, pump));
    }
    // Re-requesting the same action does not roll again.
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    assert!(sim.set_character_skill(ch, "mechanical", -1000.0));
    let before = condition(&sim, pump);
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("same fixer, same action");
    assert_eq!(condition(&sim, pump), before);
}

/// §7.2 step 3.3: an electrical item without power never fails; with
/// power it rolls.
#[test]
fn unpowered_electrical_items_are_safe() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="console" rect="40,-120,40,40"/>"#,
        3,
    );
    let console = EntityId(3);
    let (ch, _) = repairer(&mut sim, None);
    assert!(sim.set_item_condition(console, 50.0));
    assert!(sim.select_item(ch, Some(console)));
    // Skill 0 against 40: d = 0.3, but voltage 0 < 0.1.
    for _ in 0..100 {
        sim.start_repair(ch, console, RepairAction::Repair)
            .expect("safe");
        assert!(sim.stop_repair(ch, console));
    }
    assert_eq!(condition(&sim, console), 50.0);
}

/// §16.1: without required items and with empty hands the divisor is 0:
/// no progress at all; any held item makes it work.
#[test]
fn empty_hands_quirk() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="bare" rect="40,-120,40,40"/>"#,
        1,
    );
    let item = EntityId(3);
    let (ch, _) = repairer(&mut sim, None);
    assert!(sim.set_item_condition(item, 40.0));
    assert!(sim.select_item(ch, Some(item)));
    sim.request_repair(ch, item, RepairAction::Repair)
        .expect("request");
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(condition(&sim, item), 40.0);
    assert_eq!(
        sim.repair_progress(item).expect("p").fixer,
        Some(ch),
        "still repairing"
    );
    let rock = sim.spawn_item_in_inventory(ch, "rock").expect("rock");
    assert!(sim.equip_item(ch, rock));
    // No skills: s = 1, F = 10 s (defaults 100 / 10): 10 points per second.
    for _ in 0..60 {
        sim.tick();
    }
    assert!(
        (condition(&sim, item) - 50.0).abs() < 0.1,
        "{}",
        condition(&sim, item)
    );
}

/// §7.7: deselecting the item stops the repair at the next update; a
/// stopped item resumes wearing.
#[test]
fn deselecting_stops_the_repair() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    sim.request_repair(ch, pump, RepairAction::Repair)
        .expect("request");
    for _ in 0..30 {
        sim.tick();
    }
    let mid = condition(&sim, pump);
    assert!(mid > 40.0);
    assert!(sim.select_item(ch, None));
    sim.tick();
    let events = sim.take_repair_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, RepairEvent::Stopped { .. })),
        "{events:?}"
    );
    assert_eq!(sim.repair_progress(pump).expect("p").fixer, None);
    let now = condition(&sim, pump);
    sim.tick();
    assert_eq!(condition(&sim, pump), now);
    // Another character cannot take over while someone is fixing.
    assert!(sim.select_item(ch, Some(pump)));
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    let (other, _) = repairer(&mut sim, Some("wrench"));
    assert_eq!(
        sim.request_repair(other, pump, RepairAction::Repair),
        Err(RepairError::Busy)
    );
}

/// §7.10: sabotage lowers the condition at the repair speed down to the
/// minimum, then forces deterioration for 60 s at ≥ 1/s; a non-traitor's
/// sabotage becomes a repair.
#[test]
fn sabotage_and_forced_deterioration() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="fragilepump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    let mut stats = RepairStats::default();
    assert!(sim.set_character_skill(ch, "mechanical", 100.0));
    assert!(sim.set_repair_stats(ch, stats.clone()));
    assert!(sim.select_item(ch, Some(pump)));
    // Not a traitor: a repair (full already: nothing happens).
    sim.start_repair(ch, pump, RepairAction::Sabotage)
        .expect("start");
    assert_eq!(
        sim.repair_progress(pump).expect("p").action,
        RepairAction::Repair
    );
    assert!(sim.stop_repair(ch, pump));
    stats.traitor = true;
    assert!(sim.set_repair_stats(ch, stats));
    sim.start_repair(ch, pump, RepairAction::Sabotage)
        .expect("start");
    let mut n = 0;
    while sim.repair_progress(pump).expect("p").fixer.is_some() {
        sim.tick();
        n += 1;
        assert!(n < 2000);
    }
    // 99 (OnUse −1) → 10 at 100 ÷ 10.5 per second ≈ 9.3 s.
    assert!((540..=570).contains(&n), "{n}");
    assert!((condition(&sim, pump) - 10.0).abs() < 1e-3);
    let r = sim.item_repair(pump).expect("r").units[0].clone();
    assert!((r.forced_timer - 60.0).abs() < 0.1, "{}", r.forced_timer);
    assert_eq!(r.deterioration_timer, 0.0);
    // Forced wear needs the percentage above MinDeteriorationCondition (0):
    // max(0.125, 1) per second.
    for _ in 0..60 {
        sim.tick();
    }
    assert!(
        (condition(&sim, pump) - 9.0).abs() < 0.05,
        "{}",
        condition(&sim, pump)
    );
}

/// §7.11: tinkering needs the ability, boosts the pump, damages the item
/// and ends with its duration.
#[test]
fn tinkering() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.select_item(ch, Some(pump)));
    assert_eq!(
        sim.start_repair(ch, pump, RepairAction::Tinker),
        Err(RepairError::Unavailable)
    );
    let stats = RepairStats {
        can_tinker: true,
        tinkering_duration: 1.0,
        tinkering_strength: 0.5,
        tinkering_damage: 10.0,
        ..RepairStats::default()
    };
    assert!(sim.set_repair_stats(ch, stats));
    sim.start_repair(ch, pump, RepairAction::Tinker)
        .expect("tinker");
    sim.tick();
    let u = sim.item_repair(pump).expect("r").units[0].clone();
    assert!(u.is_tinkering);
    assert_eq!(u.tinkering_strength, 1.5);
    let e = sim.world().resource::<EntityIndex>().get(pump).expect("e");
    let p = sim
        .world()
        .get::<abyssal_sim::sim::PumpState>(e)
        .expect("pump");
    assert_eq!(p.tinkering, Some(1.5));
    for _ in 0..70 {
        sim.tick();
    }
    assert_eq!(sim.repair_progress(pump).expect("p").fixer, None);
    // 10 ÷ 100 × 100 = 10 points per second for one second.
    assert!(
        (condition(&sim, pump) - 90.0).abs() < 0.2,
        "{}",
        condition(&sim, pump)
    );
    let p = sim
        .world()
        .get::<abyssal_sim::sim::PumpState>(e)
        .expect("pump");
    assert_eq!(p.tinkering, None);
}

/// §7.6: a successful press adds 3 × d; presses only count for the fixer
/// while repairing.
#[test]
fn quick_time_boost() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_character_skill(ch, "mechanical", 50.0));
    assert!(sim.set_item_condition(pump, 40.0));
    assert_eq!(
        sim.repair_boost(ch, pump, true),
        Err(RepairError::Unavailable)
    );
    assert!(sim.select_item(ch, Some(pump)));
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    sim.repair_boost(ch, pump, true).expect("boost");
    assert!((condition(&sim, pump) - (40.0 + 3.0 * 0.475)).abs() < 1e-4);
    // A failed press on a pump without OnFailure effects changes nothing.
    sim.repair_boost(ch, pump, false).expect("boost");
    assert!((condition(&sim, pump) - (40.0 + 3.0 * 0.475)).abs() < 1e-4);
}

/// §15.1 / §5.1: an overloaded junction box breaks once the 5 s grace
/// period is over, statistically as the rules predict; the zap hook fires
/// and the snapshot shows it broken.
#[test]
fn overloaded_junction_box_breaks() {
    let body = r#"<Item ID="3" name="" identifier="src" rect="0,0,8,8"><ConnectionPanel><input name="x"><link w="10" i="0"/></input></ConnectionPanel></Item>
        <Item ID="4" name="" identifier="jb" rect="0,0,8,8"><ConnectionPanel><input name="x"><link w="10" i="1"/><link w="11" i="0"/></input></ConnectionPanel></Item>
        <Item ID="5" name="" identifier="cons" rect="0,0,8,8"><ConnectionPanel><input name="x"><link w="11" i="1"/></input></ConnectionPanel></Item>
        <Item ID="10" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
        <Item ID="11" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#;
    let trials = 40;
    let mut total = 0.0f64;
    for seed in 0..trials {
        let mut sim = room(body, seed + 100);
        let jb = EntityId(4);
        let mut broke = None;
        for _ in 0..60 * 200 {
            sim.tick();
            if condition(&sim, jb) <= 0.0 {
                broke = Some(sim.ticks());
                break;
            }
        }
        let t = broke.expect("breaks") as f64 / 60.0 - 5.0;
        assert!(t > 0.0, "no damage during the grace period");
        total += t;
        let events = sim.take_repair_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, RepairEvent::Zap { item } if *item == jb)),
            "zap hook"
        );
        let snap = sim.snapshot();
        let r = snap.repairs.iter().find(|r| r.id == jb).expect("snapshot");
        assert!(r.broken && r.needs_repair && r.icon);
    }
    // The spec's 15.8 s is the mean-rate estimate (§5.1); the expected
    // break time of the random process is ≈ 18.6 s (Monte Carlo of the
    // same rules). These 40 fixed seeds give 19.5 s.
    let mean = total / f64::from(trials);
    assert!(
        (15.0..24.0).contains(&mean),
        "mean time to break {mean:.1} s"
    );
}

/// §1.1–§1.2: invulnerable and indestructible items; tiny writes are
/// stored; the repair multiplier is part of the max condition.
#[test]
fn condition_model() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="bare" rect="40,-120,40,40" InvulnerableToDamage="true"/>
           <Item ID="4" name="" identifier="armored" rect="40,-120,8,8"/>
           <Item ID="5" name="" identifier="bare" rect="40,-120,40,40" HealthMultiplier="2" MaxRepairConditionMultiplier="1.5" conditionpercentage="50"/>"#,
        1,
    );
    assert!(sim.set_item_condition(EntityId(3), 10.0));
    assert_eq!(condition(&sim, EntityId(3)), 100.0, "invulnerable");
    assert!(sim.set_item_condition(EntityId(4), 10.0));
    assert_eq!(condition(&sim, EntityId(4)), 100.0, "indestructible");
    // M = 100 × 2 × 1.5 = 300; 50 % = 150; relative to the default max
    // (200): 75 %.
    assert_eq!(condition(&sim, EntityId(5)), 150.0);
    assert!((percent(&sim, EntityId(5)) - 75.0).abs() < 1e-4);
    // Many tiny writes (below the 10⁻⁶ relative tolerance) accumulate.
    assert!(sim.set_item_condition(EntityId(5), 1.0));
    let mut c = 1.0f32;
    for _ in 0..1000 {
        c -= 5e-7;
        assert!(sim.set_item_condition(EntityId(5), c));
    }
    assert_eq!(condition(&sim, EntityId(5)), c);
    assert!(c < 0.9996);
    // A drop from below 10⁻⁶ to 0 stores 0 without the broken transition.
    assert!(sim.set_item_condition(EntityId(5), 5e-7));
    assert!(sim.set_item_condition(EntityId(5), 0.0));
    assert_eq!(condition(&sim, EntityId(5)), 0.0);
}

/// §1.4, §5.5: attacks pass only through the matching flag, scaled by the
/// item damage multiplier; OnDamaged at the threshold.
#[test]
fn attacks_on_items() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="target" rect="40,-120,8,8"/>
           <Item ID="4" name="" identifier="pump" rect="100,-120,40,40"/>"#,
        1,
    );
    assert_eq!(sim.damage_item(EntityId(3), DamageSource::Melee, 10.0), 0.0);
    assert_eq!(
        sim.damage_item(EntityId(4), DamageSource::Explosion, 10.0),
        0.0
    );
    // 4 × 0.5 = 2 < 3: no OnDamaged.
    assert_eq!(
        sim.damage_item(EntityId(3), DamageSource::Projectile, 4.0),
        2.0
    );
    assert_eq!(condition(&sim, EntityId(3)), 98.0);
    // 6 × 0.5 = 3 ≥ 3: OnDamaged (−50).
    sim.damage_item(EntityId(3), DamageSource::Projectile, 6.0);
    assert_eq!(condition(&sim, EntityId(3)), 45.0);
    // §5.4: an explosion's 20 × `explosiondamagemultiplier` 0.2 = 4 is
    // written directly: no `itemdamagemultiplier` 0.5, and no OnDamaged
    // although 4 ≥ the threshold 3.
    assert_eq!(
        sim.damage_item(EntityId(3), DamageSource::Explosion, 20.0),
        4.0
    );
    assert_eq!(condition(&sim, EntityId(3)), 41.0);
}

/// §4.1: the last-active window (status effects' `CauseDeterioration`,
/// fabricators, turret loaders) makes an idle item wear for its duration.
#[test]
fn last_active_window() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="-200,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    sim.item_repair_mut(pump).expect("repairable").units[0].deterioration_timer = 0.0;
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(condition(&sim, pump), 100.0, "idle");
    assert!(sim.mark_item_in_use(pump, 1.0));
    for _ in 0..180 {
        sim.tick();
    }
    // 0.125 per second for one second, in 1/6 s steps.
    let lost = 100.0 - condition(&sim, pump);
    assert!((0.1..=0.15).contains(&lost), "{lost}");
}

/// §7.1, §8: the interface's should-draw rule and its contents: nothing on
/// an intact item, the interface below the threshold with the tool held,
/// the skill line with the viewer's level, and the fixer's own interface
/// while it repairs above the threshold.
#[test]
fn interface_should_draw_rule() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, tool) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_character_skill(ch, "mechanical", 30.0));
    let shown = |sim: &Simulation| sim.repair_interfaces(ch, pump)[0].shown;
    assert!(!shown(&sim), "not selected");
    assert!(sim.select_item(ch, Some(pump)));
    assert!(!shown(&sim), "intact");
    assert!(sim.set_item_condition(pump, 40.0));
    let v = &sim.repair_interfaces(ch, pump)[0];
    assert!(v.shown && v.needs_repair);
    assert_eq!(v.component, 1);
    assert_eq!(v.skills.len(), 1);
    assert_eq!(v.skills[0].identifier, "mechanical");
    assert_eq!(v.skills[0].required, 55);
    assert_eq!(v.skills[0].level, 30.0);
    assert_eq!((v.condition, v.default_max), (40.0, 100.0));
    assert!(!v.traitor && !v.tinkerable);
    // Without the tool: nothing.
    let wrench = tool.expect("wrench");
    assert!(sim.drop_item(wrench, Some(ch)));
    assert!(sim.select_item(ch, Some(pump)));
    assert!(!shown(&sim), "no tool");
    let wrench = sim.spawn_item_in_inventory(ch, "wrench").expect("wrench");
    assert!(sim.equip_item(ch, wrench));
    assert!(sim.select_item(ch, Some(pump)));
    // Above the threshold only the fixer sees it, until full.
    assert!(sim.set_item_condition(pump, 85.0));
    assert!(!shown(&sim), "above the threshold");
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    let v = &sim.repair_interfaces(ch, pump)[0];
    assert!(v.shown && v.viewer_is_fixer && v.action == RepairAction::Repair);
}

/// The interface's buttons (§7.2, §7.6): a Repair request on the component
/// starts at the next update and repairs to full; a quick-time press boosts
/// only the fixer.
#[test]
fn interface_buttons_repair() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_character_skill(ch, "mechanical", 50.0));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    let k = sim.repair_interfaces(ch, pump)[0].component;
    assert_eq!(
        sim.component_repair_boost(ch, pump, k, true),
        Err(RepairError::Unavailable),
        "no boost before repairing"
    );
    sim.request_component_repair(ch, pump, k, RepairAction::Repair)
        .expect("request");
    sim.tick();
    let v = &sim.repair_interfaces(ch, pump)[0];
    assert!(v.viewer_is_fixer, "started by the request");
    let before = condition(&sim, pump);
    sim.component_repair_boost(ch, pump, k, true)
        .expect("boost");
    assert!((condition(&sim, pump) - (before + 3.0 * 0.475)).abs() < 1e-4);
    let mut n = 0;
    while !completed(&sim.take_repair_events()) {
        sim.tick();
        n += 1;
        assert!(n < 1000, "no completion");
    }
    assert!(condition(&sim, pump) > 99.99);
    assert!(
        !sim.repair_interfaces(ch, pump)[0].shown,
        "completion deselects: the interface closes"
    );
}

/// §3 step 7.1, `animation.md` §12.1: while fixing, the fixer is in the
/// UsingItem state with both hands pulled toward the item (within reach);
/// stopping ends the pose. Bots start through the same entry point.
#[test]
fn fix_animation_targets_the_item() {
    use abyssal_content::characters::LimbType;
    use abyssal_sim::sim::characters::{AnimState, Ragdoll, anim};
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_character_skill(ch, "mechanical", 0.0));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    for _ in 0..20 {
        sim.tick();
    }
    let e = sim.world().resource::<EntityIndex>().get(ch).expect("ch");
    let rd = sim.world().get::<Ragdoll>(e).expect("ragdoll");
    assert_eq!(rd.anim.state, AnimState::UsingItem);
    let solver = sim.physics().solver();
    // The pump's centre (60, −140) in metres; the hand target sits up to
    // 100 × ((c ÷ M) mod 0.1) px above it, clamped to the arm's reach.
    let item = [0.6f32, -1.4f32];
    for t in [LimbType::RightHand, LimbType::LeftHand] {
        let i = rd.limb_of_type(t).expect("hand");
        let limb = &rd.limbs[i];
        assert!(anim::pull_enabled(solver, limb), "{t:?} pulled");
        let target = anim::pull_target(solver, limb).expect("target");
        let torso = rd.limb_of_type(LimbType::Torso).expect("torso");
        let torso = solver.body(rd.limbs[torso].body).expect("body").position();
        let to_item = |p: abyssal_physics::Vec2| (p.x - item[0]).hypot(p.y - item[1]);
        assert!(
            to_item(target) < to_item(torso),
            "{t:?}: target {target:?} reaches toward the item"
        );
    }
    assert!(sim.stop_repair(ch, pump));
    let rd = sim.world().get::<Ragdoll>(e).expect("ragdoll");
    assert_eq!(rd.anim.state, AnimState::None, "the pose ends");
}

/// §3 step 7.1: movement is never allowed while fixing: walking input is
/// overridden (the fixer stops and faces the item), and a fixer out of
/// arm reach is walked toward the item.
#[test]
fn fixing_allows_no_movement() {
    use abyssal_sim::sim::characters::Ragdoll;
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    // Walking left, away from the pump: the fix animation zeroes it and
    // faces the item (it is within reach).
    assert!(sim.set_character_input(
        ch,
        Some(MovementInput {
            left: true,
            ..MovementInput::default()
        })
    ));
    for _ in 0..3 {
        sim.tick();
    }
    let e = sim.world().resource::<EntityIndex>().get(ch).expect("ch");
    let rd = sim.world().get::<Ragdoll>(e).expect("ragdoll");
    assert_eq!(rd.target_movement.x, 0.0, "stopped");
    assert_eq!(
        sim.repair_progress(pump).expect("p").fixer,
        Some(ch),
        "still fixing"
    );
}

/// `character-hud.md` §11.4: the broken-item list holds items below the
/// icon threshold (half the repair threshold) with a clear line from the
/// character, at any distance; interactability is a separate flag test.
#[test]
fn broken_item_markers_and_interactable_flag() {
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="-600,-120,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, None);
    assert!(sim.set_item_condition(pump, 50.0));
    assert!(sim.broken_item_markers(ch).is_empty(), "above 40 %");
    assert!(sim.set_item_condition(pump, 30.0));
    let list = sim.broken_item_markers(ch);
    assert_eq!(list.len(), 1, "660 px away, no distance check");
    assert_eq!(list[0].id, pump);
    assert_eq!(list[0].position, [-580.0, -140.0]);
    assert!(sim.item_interactable_by(ch, pump));
    assert!(!sim.item_interactable_by(ch, EntityId(999)));
}

/// `animation.md` §12.1 (audit M9): the repairer of a machine on the floor
/// crouches; the machine's place counts, not where the hand ends up.
#[test]
fn a_low_machine_is_repaired_crouching() {
    use abyssal_sim::sim::characters::Ragdoll;
    let mut sim = room(
        r#"<Item ID="3" name="" identifier="pump" rect="40,-160,40,40"><Pump flowpercentage="0" IsOn="True"/></Item>"#,
        1,
    );
    let pump = EntityId(3);
    let (ch, _) = repairer(&mut sim, Some("wrench"));
    assert!(sim.set_character_skill(ch, "mechanical", 0.0));
    assert!(sim.set_item_condition(pump, 40.0));
    assert!(sim.select_item(ch, Some(pump)));
    sim.start_repair(ch, pump, RepairAction::Repair)
        .expect("start");
    for _ in 0..20 {
        sim.tick();
    }
    let e = sim.world().resource::<EntityIndex>().get(ch).expect("ch");
    let rd = sim.world().get::<Ragdoll>(e).expect("ragdoll");
    let y = rd
        .collider_pose(sim.physics().solver())
        .expect("c")
        .position
        .y;
    assert!(rd.anim.crouching, "stands {:.2} m above it", y + 1.8);
}
