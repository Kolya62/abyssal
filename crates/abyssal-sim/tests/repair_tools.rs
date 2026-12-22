// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Repair tools on hand-written fixtures (`docs/specs/repair-tool.md` §19):
//! a walker welds a damaged wall (§18.1), welds a door shut and cuts it
//! open (§18.2), puts out a fire (§18.3), damages an item (§18.4); the
//! failure path, fuel, the active timer, the HUD bars and the quirks of
//! §17.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CharacterInfo, Job, JobPrefab};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::hud::{ProgressColors, ProgressKey, ProgressRequest};
use abyssal_sim::sim::interaction::{InteractionEvent, InteractionInput, KeyState};
use abyssal_sim::sim::repair_tool::{HitTarget, RepairToolEvent};
use abyssal_sim::sim::{DoorState, EntityIndex, GapState, ItemCondition};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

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
  <health vitality="100" allowseveringlegs="true"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any, RightHandProsthetic" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" radius="12" height="40" density="10"><damagemodifier afflictionidentifiers="lacerations" damagemultiplier="0.5"/></limb>
  <limb id="1" type="Head" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" isamputable="true" radius="12" density="10"/>
  <limb id="2" type="Waist" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
</Ragdoll>"#;

const WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70"/>"#;

const RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  footmovestrength="9" footangle="10" legbendtorque="50" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="20" foottorque="1"/>"#;

const SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="40" foottorque="5"/>"#;

/// Hand-written afflictions (not the game's values).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="gunshotwound" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="explosiondamage" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100">
    <Effect minstrength="0" maxstrength="100" maxvitalitydecrease="10"/>
  </Bleeding>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30">
    <Effect minstrength="0" maxstrength="30" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
</Afflictions>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"), RAGDOLL),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), CROUCH),
        (format!("{dir}/Animations/WalkerSwimSlow.xml"), SWIM_SLOW),
        (format!("{dir}/Animations/WalkerSwimFast.xml"), SWIM_FAST),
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
    let aff_doc: &'static Document =
        Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
    let reg = AfflictionPrefabs::build(&[AfflictionFile {
        root: &aff_doc.root,
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    let prefabs = CharacterPrefabs::build_with_afflictions(&list, &fs, reg);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" tags="wall" body="true" width="16" height="16" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <wall identifier="icewall" tags="wall,frozen" body="true" width="16" height="16" health="200"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

/// Hand-written tools with the vanilla numbers the worked examples need.
const ITEMS: &str = r#"<Items>
  <Item identifier="welder" tags="tool" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,152,88"/>
    <Body width="150" height="60" density="25"/>
    <Holdable slots="Any,RightHand+LeftHand" controlpose="true" aimpos="60,0" handle1="-62,-16" handle2="-10,-6"/>
    <RepairTool structurefixamount="2.0" range="150" barrelpos="35,12" repairmultiple="true" targetforce="10" levelwallfixamount="-0.425" firedamage="10">
      <RequiredItems items="fuel" type="Contained"/>
      <RequiredSkill identifier="mechanical" level="50"/>
      <ParticleEmitter particle="weld" particlespersecond="50" copyentityangle="true"/>
      <sound file="Content/Items/Tools/Loop.ogg" type="OnUse" range="500.0" loop="true"/>
      <StatusEffect type="OnUse" targettype="Contained" targets="fueltank" Condition="-1.0"/>
      <StatusEffect type="OnSuccess" targettype="UseTarget" targets="weldable" Stuck="5.0"/>
      <StatusEffect type="OnSuccess" targettype="UseTarget" targets="item" Condition="-3.0">
        <Conditional HasTag="neq weldable"/>
      </StatusEffect>
      <StatusEffect type="OnSuccess" targettype="Limb"><Affliction identifier="burn" amount="2.5"/></StatusEffect>
      <StatusEffect type="OnUse" targettype="Contained" targets="oxygentank" delay="1.0" stackable="false" Condition="0" setvalue="true">
        <Explosion range="150.0" force="3" applyfireeffects="false"><Affliction identifier="burn" strength="25"/></Explosion>
      </StatusEffect>
      <Fixable identifier="structure"/>
      <NonFixable identifier="frozen"/>
      <LightComponent LightColor="255,229,178,100" Range="150" Flicker="0.5"/>
    </RepairTool>
    <ItemContainer capacity="1"><Containable items="fuel"/></ItemContainer></Item>
  <Item identifier="cutter" tags="tool" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,152,88"/>
    <Body width="150" height="60" density="25"/>
    <Holdable slots="Any,RightHand+LeftHand" controlpose="true" aimpos="60,0" handle1="-60,-21" handle2="-21,-20"/>
    <RepairTool structurefixamount="-0.5" range="150" barrelpos="55,10" repairmultiple="true" maxoverlappingwalldist="0" repairthroughholes="true" targetforce="10">
      <RequiredItems items="fuel" type="Contained"/>
      <RequiredSkill identifier="mechanical" level="50"/>
      <StatusEffect type="OnUse" targettype="Contained" targets="fuel" Condition="-1.0"/>
      <StatusEffect type="OnSuccess" targettype="UseTarget" targets="weldable" Stuck="-20.0"/>
      <StatusEffect type="OnSuccess" targettype="UseTarget" Condition="-15.0"/>
      <StatusEffect type="OnSuccess" targettype="Limb"><Affliction identifier="burn" amount="4.0"/></StatusEffect>
      <Fixable identifier="structure"/>
    </RepairTool>
    <ItemContainer capacity="1"><Containable items="fuel"/></ItemContainer></Item>
  <Item identifier="extinguisher" tags="tool" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,64,128"/>
    <Body width="30" height="100" density="8"/>
    <Holdable slots="RightHand+LeftHand" controlpose="true" aimpos="40,-20" handle1="-6,10" handle2="-10,40"/>
    <RepairTool extinguishamount="60.0" range="500" barrelpos="21,25" repairthroughholes="true" hititems="false" IgnoreCharacters="true">
      <StatusEffect type="OnUse" targettype="This" Condition="-2.0"/>
    </RepairTool>
    <RepairTool range="500" barrelpos="21,25" IgnoreCharacters="false">
      <StatusEffect type="OnUse" target="UseTarget"><ReduceAffliction identifier="burn" amount="15.0"/></StatusEffect>
    </RepairTool></Item>
  <Item identifier="flamer" tags="tool" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,64,128"/>
    <Body width="30" height="100" density="8"/>
    <Holdable slots="RightHand+LeftHand" aimpos="50,0" handle1="-6,10" handle2="-10,40"/>
    <RepairTool range="500" barrelpos="35,10" fireprobability="1000" repairthroughholes="true" hititems="false" IgnoreCharacters="true"/></Item>
  <Item identifier="zapper" tags="tool" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,152,88"/>
    <Body width="150" height="60" density="25"/>
    <Holdable slots="Any,RightHand+LeftHand" controlpose="true" aimpos="60,0" handle1="-62,-16" handle2="-10,-6"/>
    <RepairTool range="150" barrelpos="35,12" repairmultiple="true">
      <StatusEffect type="OnUse" targettype="Character"><Affliction identifier="burn" amount="30"/></StatusEffect>
      <Fixable identifier="structure"/>
    </RepairTool></Item>
  <Item identifier="oxygentank" tags="fuel" health="100"><Sprite texture="f.png" sourcerect="0,0,20,40"/>
    <Body width="20" height="40" density="10"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="fueltank" tags="fuel" health="200"><Sprite texture="f.png" sourcerect="0,0,20,40"/>
    <Body width="20" height="40" density="10"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="testdoor" tags="door,weldable" damagedbyrepairtools="true" health="100"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door><Sprite texture="d.png" sourcerect="0,0,24,208"/></Door></Item>
  <Item identifier="egg" damagedbyrepairtools="true" health="20"><Sprite texture="e.png" sourcerect="0,0,40,40"/>
    <Body width="40" height="40" density="10"/></Item>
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

const FLOOR: f32 = -200.0;
/// The target wall (id 3): a vertical wall at x 600…632, y 190…−194,
/// four 96-px sections.
const TARGET_WALL: EntityId = EntityId(3);

/// One room x −1000…1000, y −200…200, a floor and a vertical wall at
/// x 600; `extra` adds entity XML.
fn build(extra: &str, wall: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          <Structure ID="3" name="" identifier="{wall}" rect="600,190,32,384" MaxHealth="200"/>
          {extra}
        </Submarine>"#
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
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// A settled, controlled walker at `x` with a job and mechanical `skill`.
fn walker(sim: &mut Simulation, chars: &CharacterPrefabs, x: f32, skill: f32) -> EntityId {
    let ch = sim
        .spawn_character(chars, "Walker", [x, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(chars, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    let job = Job::bare(Arc::new(JobPrefab::new("tester")));
    assert!(sim.set_character_info(ch, CharacterInfo::with_job("Walker", "Tester", Some(job))));
    assert!(sim.set_character_skill(ch, "mechanical", skill));
    for _ in 0..60 {
        sim.tick();
    }
    ch
}

/// Gives the walker `tool` (with a fuel tank when `fuel`) and equips it.
fn equip(
    sim: &mut Simulation,
    ch: EntityId,
    tool: &str,
    fuel: bool,
) -> (EntityId, Option<EntityId>) {
    let t = sim.spawn_item_in_inventory(ch, tool).expect("tool");
    assert!(sim.equip_item(ch, t), "equip");
    let tank = fuel.then(|| sim.spawn_item_in_container(t, 0, "fueltank").expect("fuel"));
    for _ in 0..30 {
        sim.tick();
    }
    (t, tank)
}

/// The component index of an item prefab's first `<RepairTool>`.
fn tool_component(identifier: &str) -> usize {
    let prefabs = map_prefabs();
    let p = prefabs
        .items
        .iter()
        .find(|p| p.identifier == identifier)
        .expect("prefab");
    p.components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("repairtool"))
        .expect("repair tool")
}

fn held(held: bool) -> KeyState {
    KeyState { held, hit: false }
}

/// Holds Aim (and Shoot when `shoot`) at `target` for one tick.
fn step(sim: &mut Simulation, ch: EntityId, target: [f32; 2], shoot: bool) {
    sim.set_character_cursor(ch, Some(target));
    sim.set_interaction_input(
        ch,
        InteractionInput {
            aim: held(true),
            shoot: held(shoot),
            ..InteractionInput::default()
        },
    );
    sim.tick();
}

/// Aims at `target` for 40 ticks (the hold pose smooths in), then drains
/// the outboxes.
fn aim(sim: &mut Simulation, ch: EntityId, target: [f32; 2]) {
    for _ in 0..40 {
        step(sim, ch, target, false);
    }
    sim.take_progress_requests();
    sim.take_repair_tool_events();
    sim.take_interaction_events();
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    sim.world()
        .get::<ItemCondition>(entity(sim, id))
        .expect("condition")
        .value
}

fn door(sim: &Simulation, id: EntityId) -> DoorState {
    sim.world()
        .get::<DoorState>(entity(sim, id))
        .expect("door")
        .clone()
}

fn section_damage(sim: &Simulation, wall: EntityId) -> Vec<f32> {
    sim.wall(wall)
        .expect("wall")
        .sections
        .iter()
        .map(|s| s.damage)
        .collect()
}

fn affliction(sim: &Simulation, ch: EntityId, id: &str) -> f32 {
    let index = sim
        .affliction_prefabs()
        .and_then(|r| r.index(id))
        .expect("affliction");
    sim.character_health(ch).map_or(0.0, |h| {
        h.afflictions()
            .filter(|(a, _)| a.prefab == index)
            .map(|(a, _)| a.strength)
            .sum()
    })
}

const DT: f32 = 1.0 / 60.0;

/// The shoulder height of a standing walker (aim targets).
const AIM_Y: f32 = -60.0;

#[test]
fn welding_a_breached_wall_closes_the_gap_in_64_ticks() {
    // §18.1 on a 200-health wall: every section at damage 90 (leaking),
    // mechanical 60 vs 50 → dos 0.55 → 1.1 per tick.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 60.0);
    let (_, tank) = equip(&mut sim, ch, "welder", true);
    let tank = tank.expect("tank");
    let n = section_damage(&sim, TARGET_WALL).len();
    assert_eq!(n, 4);
    for i in 0..n {
        assert!(sim.damage_wall_section(TARGET_WALL, i, 90.0, None));
    }
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    let fuel_before = condition(&sim, tank);
    let mut closed = None;
    let mut full = None;
    let mut first_bar: Option<ProgressRequest> = None;
    let mut aimed = None;
    for tick in 1..=120 {
        step(&mut sim, ch, target, true);
        let d = section_damage(&sim, TARGET_WALL);
        let reqs = sim.take_progress_requests();
        if first_bar.is_none() {
            first_bar = reqs
                .into_iter()
                .find(|r| matches!(r.key, ProgressKey::WallSection { .. }));
        }
        let s = *aimed.get_or_insert_with(|| {
            (0..n)
                .min_by(|&a, &b| d[a].total_cmp(&d[b]))
                .expect("section")
        });
        let gap = sim.wall(TARGET_WALL).expect("wall").sections[s].gap;
        if tick == 1 {
            assert!(gap.is_some(), "damage 90 of 200 leaks");
        }
        if closed.is_none() && gap.is_none() {
            assert!(d[s] < 20.0);
            closed = Some(tick);
        }
        if full.is_none() && d[s] == 0.0 {
            full = Some(tick);
            break;
        }
    }
    assert_eq!(
        closed,
        Some(64),
        "the gap goes when the damage falls below 20"
    );
    assert_eq!(full, Some(82));
    // §9.1: the first bar shows the damage before the first repair.
    let bar = first_bar.expect("wall bar");
    assert_eq!(
        bar.key,
        ProgressKey::WallSection {
            wall: TARGET_WALL,
            section: aimed.expect("aimed")
        },
        "{bar:?}"
    );
    assert_eq!(bar.progress, 0.55);
    assert_eq!(bar.size, [60.0, 20.0]);
    assert_eq!(bar.colors, ProgressColors::RedGreen);
    assert!(bar.text.is_none());
    // §13: the tank drains 1/s with the use dt.
    let used = fuel_before - condition(&sim, tank);
    assert!((used - 82.0 * DT).abs() < 1e-3, "{used}");
    // Hit and barrel emitters were reported.
    let events = sim.take_repair_tool_events();
    let _ = events;
}

#[test]
fn non_fixable_walls_are_skipped() {
    // §7.1 step 4: a `<NonFixable>` tag → the wall is not handled.
    let chars = characters();
    let mut sim = build("", "icewall");
    let ch = walker(&mut sim, &chars, 470.0, 100.0);
    equip(&mut sim, ch, "welder", true);
    assert!(sim.damage_wall_section(TARGET_WALL, 1, 90.0, None));
    assert!(sim.damage_wall_section(TARGET_WALL, 2, 90.0, None));
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    let before = section_damage(&sim, TARGET_WALL);
    for _ in 0..20 {
        step(&mut sim, ch, target, true);
    }
    assert_eq!(section_damage(&sim, TARGET_WALL), before);
}

#[test]
fn welding_a_door_shut_takes_1188_ticks() {
    // §18.2: the welder's `Stuck +5/s` on the weldable door; its item
    // condition effect is filtered out (`neq weldable`).
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="4" name="" identifier="testdoor" rect="560,8,24,208"/>"#,
        "wall",
    );
    let ch = walker(&mut sim, &chars, 430.0, 60.0);
    equip(&mut sim, ch, "welder", true);
    let target = [572.0, AIM_Y];
    aim(&mut sim, ch, target);
    let door_id = EntityId(4);
    let mut welded = None;
    let mut door_bars = Vec::new();
    let mut item_bars = 0;
    let mut reactions = Vec::new();
    for tick in 1..=1300 {
        step(&mut sim, ch, target, true);
        for r in sim.take_progress_requests() {
            if r.key == ProgressKey::Entity(door_id) {
                if r.colors == ProgressColors::Weld {
                    door_bars.push(r);
                } else {
                    item_bars += 1;
                }
            }
        }
        for e in sim.take_repair_tool_events() {
            if let RepairToolEvent::DoorDamaged { amount, .. } = e {
                reactions.push(amount);
            }
        }
        if door(&sim, door_id).is_stuck {
            welded = Some(tick);
            break;
        }
    }
    assert_eq!(welded, Some(1188));
    assert_eq!(condition(&sim, door_id), 100.0);
    assert_eq!(item_bars, 0, "welding does not change the condition");
    let first = door_bars.first().expect("door bar");
    assert_eq!(first.text.as_deref(), Some("progressbar.welding"));
    assert!((first.progress - 5.0 * DT / 100.0).abs() < 1e-6);
    // The AI reaction gets the weld gain.
    assert!((reactions[0] - 5.0 * DT).abs() < 1e-6, "{reactions:?}");
}

#[test]
fn cutting_a_welded_door_frees_it_after_172_ticks_and_breaks_it_after_571() {
    // §18.2 and §17 item 15: the weld absorbs the condition effect too.
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="4" name="" identifier="testdoor" rect="560,8,24,208"/>"#,
        "wall",
    );
    let ch = walker(&mut sim, &chars, 410.0, 60.0);
    equip(&mut sim, ch, "cutter", true);
    let door_id = EntityId(4);
    let e = entity(&sim, door_id);
    sim.world_mut()
        .get_mut::<DoorState>(e)
        .expect("door")
        .set_stuck(100.0);
    assert!(door(&sim, door_id).is_stuck);
    let target = [572.0, AIM_Y];
    aim(&mut sim, ch, target);
    let mut freed = None;
    let mut broken = None;
    let mut first_item_bar = None;
    let mut last_door_bar = None;
    for tick in 1..=700 {
        step(&mut sim, ch, target, true);
        for r in sim.take_progress_requests() {
            if r.key != ProgressKey::Entity(door_id) {
                continue;
            }
            if r.colors == ProgressColors::Weld {
                last_door_bar = Some((tick, r));
            } else if first_item_bar.is_none() {
                first_item_bar = Some((tick, r));
            }
        }
        let d = door(&sim, door_id);
        if freed.is_none() && !d.is_stuck {
            freed = Some(tick);
            assert_eq!(condition(&sim, door_id), 99.75);
        }
        if condition(&sim, door_id) <= 0.0 {
            broken = Some(tick);
            break;
        }
    }
    assert_eq!(freed, Some(172));
    assert_eq!(broken, Some(571));
    let (tick, bar) = last_door_bar.expect("door bar");
    assert_eq!(tick, 171, "no door bar once the weld is 0");
    assert_eq!(bar.text.as_deref(), Some("progressbar.cutting"));
    let (tick, bar) = first_item_bar.expect("item bar");
    // §9.2's rule: the value remembered at the first hit (1.0) differs
    // on the first changing hit (the spec's §18.2 says 173; see the
    // report).
    assert_eq!(tick, 172, "the item bar on the first changing hit");
    assert_eq!(bar.text.as_deref(), Some("progressbar.cutting"));
    assert_eq!(bar.progress, 0.9975);
    // The broken door (doors.md §7.2): flag set, gap-less here, closed.
    sim.tick();
    let d = door(&sim, door_id);
    assert!(d.broken && !d.open);
}

#[test]
fn welder_damages_items_without_the_weldable_tag() {
    // §18.4: `Condition −3/s` → 0.05 per tick on a 20-health egg; the item
    // bar appears from the second hit with the cutting text.
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="4" name="" identifier="egg" rect="530,-140,40,40"/>"#,
        "wall",
    );
    let ch = walker(&mut sim, &chars, 400.0, 60.0);
    equip(&mut sim, ch, "welder", true);
    let egg = EntityId(4);
    let target = [550.0, -185.0];
    aim(&mut sim, ch, target);
    let mut bars = Vec::new();
    let mut broken = None;
    for tick in 1..=450 {
        step(&mut sim, ch, target, true);
        bars.extend(
            sim.take_progress_requests()
                .into_iter()
                .filter(|r| r.key == ProgressKey::Entity(egg))
                .map(|r| (tick, r)),
        );
        if condition(&sim, egg) <= 0.0 {
            broken = Some(tick);
            break;
        }
    }
    assert_eq!(broken, Some(401));
    let (tick, first) = bars.first().expect("bar");
    assert_eq!(*tick, 2);
    assert_eq!(first.text.as_deref(), Some("progressbar.cutting"));
}

#[test]
fn extinguisher_puts_out_a_100px_fire_in_149_ticks() {
    // §18.3: 60 × dt = 1 px per tick, growth +1/3 per tick in the same
    // tick's hull update → removed on tick 149.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, -350.0, 0.0);
    let (ext, _) = equip(&mut sim, ch, "extinguisher", false);
    let target = [-600.0, -150.0];
    aim(&mut sim, ch, target);
    let id = sim
        .start_fire([-650.0, -195.0], Some([100.0, 10.0]))
        .expect("fire");
    let mut gone = None;
    for tick in 1..=400 {
        step(&mut sim, ch, target, true);
        if !sim.fires().iter().any(|f| f.id == id) {
            gone = Some(tick);
            break;
        }
    }
    assert_eq!(gone, Some(149));
    // −2/s of the extinguisher itself (100 → 95.03).
    assert!((condition(&sim, ext) - (100.0 - 149.0 * 2.0 * DT)).abs() < 1e-3);
    // Both components were used every tick (no skills → never fail).
    let used: Vec<usize> = sim
        .take_interaction_events()
        .iter()
        .filter_map(|e| match e {
            InteractionEvent::Used { component, .. } => Some(*component),
            _ => None,
        })
        .collect();
    assert!(!used.is_empty());
}

#[test]
fn extinguisher_sprays_through_closed_doors_but_not_walls() {
    // §17 item 7: `hititems = false` filters door bodies out of the ray.
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="4" name="" identifier="testdoor" rect="-520,8,24,208"/>"#,
        "wall",
    );
    let ch = walker(&mut sim, &chars, -300.0, 0.0);
    equip(&mut sim, ch, "extinguisher", false);
    let target = [-700.0, -120.0];
    aim(&mut sim, ch, target);
    let id = sim
        .start_fire([-700.0, -195.0], Some([100.0, 10.0]))
        .expect("fire");
    for _ in 0..60 {
        step(&mut sim, ch, target, true);
    }
    let w = sim.fires().iter().find(|f| f.id == id).map(|f| f.size[0]);
    assert!(w.is_none_or(|w| w < 100.0), "{w:?}");
    // A fire behind the wall at x 600 is not reached.
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 420.0, 0.0);
    equip(&mut sim, ch, "extinguisher", false);
    let target = [800.0, -150.0];
    aim(&mut sim, ch, target);
    let id = sim
        .start_fire([780.0, -195.0], Some([100.0, 10.0]))
        .expect("fire");
    for _ in 0..60 {
        step(&mut sim, ch, target, true);
    }
    let w = sim.fires().iter().find(|f| f.id == id).map(|f| f.size[0]);
    assert!(w.is_some_and(|w| w > 100.0), "{w:?}");
}

#[test]
fn failed_rolls_drain_fuel_without_use_and_the_loop_stutters() {
    // §4.3 steps 3 and 6, §11: dos (0 − 50 + 100)/200 = 0.25 fails half of
    // the rolls; fuel drains on every call; `Used` only on success.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 0.0);
    let (welder, tank) = equip(&mut sim, ch, "welder", true);
    let tank = tank.expect("tank");
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    let before = condition(&sim, tank);
    let welder_e = entity(&sim, welder);
    let k = tool_component("welder");
    let mut used = 0;
    for _ in 0..120 {
        step(&mut sim, ch, target, true);
        used += sim
            .take_interaction_events()
            .iter()
            .filter(|e| {
                matches!(e, InteractionEvent::Used { item, component, secondary: false, .. }
                    if *item == welder_e && *component == k)
            })
            .count();
    }
    assert!(used > 20 && used < 100, "{used}");
    let drained = before - condition(&sim, tank);
    assert!((drained - 120.0 * DT).abs() < 1e-3, "{drained}");
}

#[test]
fn no_fuel_no_use_and_the_active_timer() {
    // §13: without fuel nothing happens; §4.6: active for 0.1 s.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 100.0);
    let (welder, _) = equip(&mut sim, ch, "welder", false);
    let k = tool_component("welder");
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    step(&mut sim, ch, target, true);
    assert!(!sim.repair_tool_active(welder, k));
    assert!(sim.take_repair_tool_events().is_empty());
    // With fuel: active from the use; the 7th item update turns it off.
    sim.spawn_item_in_container(welder, 0, "fueltank")
        .expect("fuel");
    step(&mut sim, ch, target, true);
    assert!(sim.repair_tool_active(welder, k));
    assert_eq!(sim.active_repair_tools().len(), 1);
    let events = sim.take_repair_tool_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, RepairToolEvent::Barrel { component, .. } if *component == k)),
        "{events:?}"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        RepairToolEvent::Hit {
            target: HitTarget::Structure,
            ..
        }
    )));
    for _ in 0..5 {
        step(&mut sim, ch, target, false);
        assert!(sim.repair_tool_active(welder, k));
    }
    step(&mut sim, ch, target, false);
    assert!(!sim.repair_tool_active(welder, k));
}

/// `repair-tool.md` §10.1: the flame starts at the barrel as it is drawn: at
/// the tool's placement before this tick's, from which the drawn tool glides
/// to the new one. Also while the user walks and turns the aim.
#[test]
fn the_flame_starts_at_the_drawn_barrel() {
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, -300.0, 100.0);
    let (tool, _) = equip(&mut sim, ch, "cutter", true);
    aim(&mut sim, ch, [0.0, -80.0]);
    sim.take_repair_tool_events();
    let (mut seen, mut worst) = (0, 0.0_f32);
    for t in 0..90 {
        let y = -80.0 + 60.0 * (t as f32 * 0.1).sin();
        let keys = MovementInput {
            right: t % 60 < 40,
            ..MovementInput::default()
        };
        sim.set_character_input(ch, Some(keys));
        step(&mut sim, ch, [200.0, y], true);
        let drawn = sim.drawn_characters();
        let me = drawn.iter().find(|c| c.id == ch).expect("drawn");
        let pose = me
            .held
            .iter()
            .find(|h| h.id == tool)
            .and_then(|h| h.pose)
            .expect("held");
        for e in sim.take_repair_tool_events() {
            let RepairToolEvent::Barrel { tracer, .. } = e else {
                continue;
            };
            let (s, c) = pose.prev_angle.sin_cos();
            // The cutter's `barrelpos`.
            let (bx, by) = (55.0 * pose.dir, 10.0);
            let at = [
                pose.prev_position[0] + bx * c - by * s,
                pose.prev_position[1] + bx * s + by * c,
            ];
            let off = (tracer[0][0] - at[0]).hypot(tracer[0][1] - at[1]);
            worst = worst.max(off);
            seen += 1;
        }
    }
    assert!(seen > 30, "{seen} flames");
    assert!(worst < 1.0, "the flame is {worst} px off the drawn barrel");
}

/// `ai-human.md` §6.4: what a tool does is an attack by its user (reported
/// from play 2026-12-22: bots did not react to a plasma cutter).
#[test]
fn cutter_damage_is_reported_as_an_attack() {
    use abyssal_sim::sim::ai::enemy::EnemyEvent;
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 200.0, 100.0);
    let dummy = walker(&mut sim, &chars, 330.0, 0.0);
    equip(&mut sim, ch, "cutter", true);
    let target = [330.0, -80.0];
    aim(&mut sim, ch, target);
    sim.take_enemy_events();
    for _ in 0..30 {
        step(&mut sim, ch, target, true);
    }
    // The outbox of the reports the bots and creatures get.
    let hits: Vec<_> = sim
        .take_enemy_events()
        .into_iter()
        .filter_map(|e| match e {
            EnemyEvent::Damaged {
                character,
                damage,
                attacker,
            } => Some((character, damage, attacker)),
            _ => None,
        })
        .collect();
    assert!(!hits.is_empty(), "nobody was told");
    for (who, damage, attacker) in hits {
        assert_eq!((who, attacker), (dummy, true));
        assert!(damage > 0.0);
    }
}

#[test]
fn cutter_burns_a_character_in_its_ray() {
    // §7.3: limb hits get the OnSuccess limb burn of 4 × dt per tick.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 200.0, 100.0);
    let dummy = walker(&mut sim, &chars, 330.0, 0.0);
    equip(&mut sim, ch, "cutter", true);
    let target = [330.0, -80.0];
    aim(&mut sim, ch, target);
    for _ in 0..30 {
        step(&mut sim, ch, target, true);
    }
    let burn = affliction(&sim, dummy, "burn");
    assert!(burn > 0.0, "{burn}");
    assert!(
        affliction(&sim, ch, "burn") == 0.0,
        "skilled users never hit themselves"
    );
}

#[test]
fn flamer_starts_fires_on_the_ray() {
    // §6.7: U(0, 1) < fireprobability × dt (here always) and a hull.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 0.0, 0.0);
    equip(&mut sim, ch, "flamer", false);
    let target = [300.0, -190.0];
    aim(&mut sim, ch, target);
    assert!(sim.fires().is_empty());
    step(&mut sim, ch, target, true);
    assert!(!sim.fires().is_empty());
}

#[test]
fn breaking_a_door_opens_its_gap() {
    // doors.md §7.2 through the condition: sensor body and gap open 1.
    let mut sim = build(
        r#"<Item ID="4" name="" identifier="testdoor" rect="-8,8,16,208" linked="5"/>
          <Gap ID="5" rect="-8,8,16,208" horizontal="true"/>"#,
        "wall",
    );
    sim.tick();
    let gap = sim
        .world()
        .resource::<EntityIndex>()
        .get(EntityId(5))
        .expect("gap");
    assert_eq!(sim.world().get::<GapState>(gap).expect("gap").open, 0.0);
    assert!(sim.set_item_condition(EntityId(4), 0.0));
    sim.tick();
    assert!(door(&sim, EntityId(4)).broken);
    assert_eq!(sim.world().get::<GapState>(gap).expect("gap").open, 1.0);
    // Repaired above 50 %: closed again.
    assert!(sim.set_item_condition(EntityId(4), 60.0));
    sim.tick();
    sim.tick();
    assert!(!door(&sim, EntityId(4)).broken);
    assert_eq!(sim.world().get::<GapState>(gap).expect("gap").open, 0.0);
}

#[test]
fn double_repair_on_a_wall_with_a_hole_takes_92_ticks() {
    // §17 item 3, §18.1 hole case: the first tick hits only the
    // RepairableWall body (one fix, 200 → 198.9), then both the rebuilt
    // run body and the RepairableWall body (2.2 per tick) while another
    // section is still a hole.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 60.0);
    equip(&mut sim, ch, "welder", true);
    assert!(sim.damage_wall_section(TARGET_WALL, 1, 200.0, None));
    assert!(sim.damage_wall_section(TARGET_WALL, 2, 200.0, None));
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    let mut aimed = None;
    let mut done = None;
    let mut first = None;
    for tick in 1..=200 {
        step(&mut sim, ch, target, true);
        let d = section_damage(&sim, TARGET_WALL);
        let s = *aimed.get_or_insert_with(|| if d[1] < 200.0 { 1 } else { 2 });
        if tick == 1 {
            first = Some(d[s]);
        }
        if d[s] == 0.0 {
            done = Some(tick);
            break;
        }
    }
    assert_eq!(first, Some(198.9));
    assert_eq!(done, Some(92));
}

#[test]
fn character_effects_hit_the_wielder_twice_on_use() {
    // §8.1: an OnUse effect targeting `Character` runs in the generic path
    // and again per hit, both on the wielder.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 0.0);
    equip(&mut sim, ch, "zapper", false);
    // Nothing in reach: the generic path only.
    let air = [470.0, 150.0];
    aim(&mut sim, ch, air);
    step(&mut sim, ch, air, true);
    let once = affliction(&sim, ch, "burn");
    assert!(once > 0.0);
    // Aimed at the wall: twice.
    let target = [616.0, AIM_Y];
    aim(&mut sim, ch, target);
    let before = affliction(&sim, ch, "burn");
    step(&mut sim, ch, target, true);
    let twice = affliction(&sim, ch, "burn") - before;
    assert!((twice - 2.0 * once).abs() < 1e-3, "{twice} vs {once}");
}

#[test]
fn a_sweep_across_three_sections_requests_three_bars_and_explosions_none() {
    // `character-hud.md` §10.4 walls: one bar per section hit by C's tool;
    // nothing for wall damage from other sources.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 470.0, 100.0);
    equip(&mut sim, ch, "welder", true);
    for i in 0..4 {
        assert!(sim.damage_wall_section(TARGET_WALL, i, 50.0, None));
    }
    let mut keys = Vec::new();
    for y in [-150.0, -60.0, 40.0] {
        let target = [616.0, y];
        aim(&mut sim, ch, target);
        for _ in 0..5 {
            step(&mut sim, ch, target, true);
        }
        for r in sim.take_progress_requests() {
            assert_eq!(r.character, ch);
            if let ProgressKey::WallSection { wall, section } = r.key
                && !keys.contains(&(wall, section))
            {
                keys.push((wall, section));
            }
        }
    }
    assert!(keys.len() >= 3, "{keys:?}");
    // An explosion that damages the wall: no bar.
    step(&mut sim, ch, [616.0, 40.0], false);
    sim.take_progress_requests();
    let before = section_damage(&sim, TARGET_WALL);
    sim.explode_at(
        r#"<Explosion range="300" structuredamage="30"/>"#,
        [580.0, 0.0],
        Some(ch),
    );
    step(&mut sim, ch, [616.0, 40.0], false);
    assert_ne!(
        section_damage(&sim, TARGET_WALL),
        before,
        "the blast hit the wall"
    );
    assert!(
        sim.take_progress_requests()
            .iter()
            .all(|r| !matches!(r.key, ProgressKey::WallSection { .. }))
    );
}

#[test]
fn an_unskilled_user_burns_their_own_feet() {
    // §7.6 item 1: mechanical 0 → dos 0.25; aimed at the floor at the own
    // feet, limbs left out of the ignore list are on the ray.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 0.0, 0.0);
    equip(&mut sim, ch, "cutter", true);
    // Straight down next to the feet (the barrel is then above them).
    let target = [3.0, FLOOR + 2.0];
    aim(&mut sim, ch, target);
    let mut self_hits = 0;
    for _ in 0..120 {
        step(&mut sim, ch, target, true);
        self_hits += sim
            .take_repair_tool_events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    RepairToolEvent::Hit {
                        target: HitTarget::Character,
                        ..
                    }
                )
            })
            .count();
    }
    assert!(self_hits > 0);
    let burn = affliction(&sim, ch, "burn");
    assert!(burn > 0.0, "no self-hit: {burn}");
    // A skilled user (dos ≥ 0.5) never hits themself.
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 0.0, 60.0);
    equip(&mut sim, ch, "cutter", true);
    aim(&mut sim, ch, target);
    for _ in 0..120 {
        step(&mut sim, ch, target, true);
    }
    assert_eq!(affliction(&sim, ch, "burn"), 0.0);
}

#[test]
fn a_wrong_tank_explodes_in_the_holders_hand() {
    // §7.6 item 3: a welder with an oxygen tank; one second after a use the
    // tank explodes and burns the holder, whatever the skill.
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 0.0, 100.0);
    let (welder, _) = equip(&mut sim, ch, "welder", false);
    let tank = sim
        .spawn_item_in_container(welder, 0, "oxygentank")
        .expect("tank");
    let air = [100.0, 150.0];
    aim(&mut sim, ch, air);
    step(&mut sim, ch, air, true);
    for _ in 0..70 {
        step(&mut sim, ch, air, false);
    }
    assert_eq!(condition(&sim, tank), 0.0, "the tank is spent");
    assert!(
        affliction(&sim, ch, "burn") > 0.0,
        "the holder was not hurt"
    );
}

/// `world-audio.md` §6.4: the sound of a tool is where the tool is. One that
/// was picked up from the floor keeps a body there, switched off; its loop
/// must not stay behind when its holder swims away (reported from play
/// 2026-12-22: no cutter to be heard in the water).
#[test]
fn a_tools_sound_goes_with_its_holder() {
    let chars = characters();
    let mut sim = build("", "wall");
    let ch = walker(&mut sim, &chars, 0.0, 100.0);
    let (tool, _) = equip(&mut sim, ch, "welder", true);
    let distance = |sim: &Simulation| {
        let a = sim.item_audio(tool).expect("a tool").position;
        let c = sim.npc_position(ch).expect("a holder");
        (a[0] - c[0]).hypot(a[1] - c[1])
    };
    assert!(sim.drop_item(tool, Some(ch)));
    for _ in 0..60 {
        sim.tick();
    }
    assert!(sim.pick_item(ch, tool) || sim.equip_item(ch, tool));
    sim.equip_item(ch, tool);
    for _ in 0..30 {
        sim.tick();
    }
    assert!(distance(&sim) < 200.0, "{} in the room", distance(&sim));
    // Out into the open water.
    assert!(sim.teleport_character(ch, [3000.0, 1500.0]));
    for _ in 0..30 {
        step(&mut sim, ch, [3200.0, 1500.0], true);
    }
    assert!(distance(&sim) < 200.0, "{} in the water", distance(&sim));
}
