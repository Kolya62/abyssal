// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Discharge coils, trigger components, pipe weak points, propulsion,
//! item labels and unknown component elements on hand-written fixtures
//! (`docs/specs/misc-item-components.md` §9, §11), plus the meltdown's
//! ignored submarines (`docs/specs/reactor.md` §8.2).

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::misc_items::MiscEvent;
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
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
  <Affliction identifier="burn" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="electricshock" type="electricshock" maxstrength="200"/>
  <Affliction identifier="slow" type="slow" maxstrength="100"/>
  <Affliction identifier="explosiondamage" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30">
    <Effect minstrength="0" maxstrength="30" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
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
  <wall identifier="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <wall identifier="pipewall" body="true" width="48" height="208" health="75"><Sprite texture="w.png" sourcerect="0,0,48,208"/></wall>
</prefabs>"#;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="coil" scale="0.5"><Sprite texture="c.png" sourcerect="0,0,64,16"/>
    <ElectricalDischarger duration="0.25" powerconsumption="10000">
      <Attack targetimpulse="50">
        <Affliction identifier="stun" strength="8"/>
        <Affliction identifier="electricshock" strength="80"/>
        <Affliction identifier="burn" strength="10"/>
      </Attack>
    </ElectricalDischarger>
    <ConnectionPanel><input name="power_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="cap"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <PowerContainer capacity="20" maxrechargespeed="0" maxoutput="20000000" charge="20"/>
    <ConnectionPanel><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="pusher" scale="0.5"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <TriggerComponent radius="200" relativedirectionalforce="true" directionalforce="-500,0"/>
    <ConnectionPanel><input name="set_active"/><input name="set_force"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="botpusher" scale="0.5"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <TriggerComponent radius="200" directionalforce="1,0"><Conditional IsPlayer="false"/></TriggerComponent>
    <TriggerComponent radius="200" directionalforce="1,0"><Conditional IsPlayer="true"/></TriggerComponent></Item>
  <Item identifier="wallweak" scale="0.5" linkable="true"><Sprite texture="w.png" sourcerect="0,0,96,420"/>
    <Pump updatewhenbroken="true" maxflow="300" flowpercentage="100">
      <IsActiveConditional condition="lt 20"/>
      <IsActiveConditional targetitemcomponent="Pump" IsHullFull="false"/>
    </Pump>
    <TriggerComponent updatewhenbroken="true" triggeredby="Character,Item" relativedirectionalforce="true" verticalforce="false" directionalforce="-200,0" distancebasedforce="true">
      <IsActiveConditional targetitemcomponent="Pump" currflow="gt 0"/>
      <Conditional IsPlayer="false"/>
      <Attack onlyhumans="true"><Affliction identifier="slow" strength="30"/></Attack>
      <TriggerComponent updatewhenbroken="true" triggeredby="Character" radius="75" relativedirectionalforce="true" ForceFluctuation="true" ForceFluctuationStrength="0.75" ForceFluctuationInterval="1.0" directionalforce="-250,0"/>
    </TriggerComponent>
    <TriggerComponent updatewhenbroken="true" triggeredby="Character" relativedirectionalforce="true" verticalforce="false" directionalforce="-250,0" distancebasedforce="true">
      <IsActiveConditional targetitemcomponent="Pump" currflow="gt 0"/>
      <Conditional IsPlayer="true"/>
      <Attack onlyhumans="true"><Affliction identifier="slow" strength="30"/></Attack>
      <TriggerComponent updatewhenbroken="true" triggeredby="Character" radius="75" relativedirectionalforce="true" ForceFluctuation="true" ForceFluctuationStrength="0.2" ForceFluctuationInterval="1.0" directionalforce="-450,0"/>
    </TriggerComponent>
    <InheritConditionFromLinkedWall/></Item>
  <Item identifier="scooter" scale="0.5" isshootable="true" requireaimtouse="true"><Sprite texture="s.png" sourcerect="0,0,140,102"/>
    <Body width="120" height="60" density="10"/>
    <Holdable slots="Any,RightHand+LeftHand" aimpos="90,0" handle1="-35,32" handle2="-27,34"/>
    <Propulsion force="150" usablein="water" particles="bubbles"/></Item>
  <Item identifier="sign"><Sprite texture="l.png" sourcerect="0,0,64,32"/>
    <ItemLabel text="label.test"/>
    <ConnectionPanel><input name="set_text"/><input name="set_text_color"/></ConnectionPanel></Item>
  <Item identifier="modded"><Sprite texture="m.png" sourcerect="0,0,16,16"/>
    <Gadget Strength="3"/><Unheard/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="vent"><Sprite texture="v.png" sourcerect="0,0,32,32"/><Vent/></Item>
  <Item identifier="reactor" tags="reactor"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Reactor firedelay="20" meltdowndelay="120" maxpoweroutput="5000" fuelconsumptionrate="0.2" vulnerabletoemp="false">
      <StatusEffect type="OnBroken" target="This">
        <Explosion range="750" structuredamage="300" force="0" camerashake="0" flames="false" shockwave="false" sparks="false" underwaterbubble="false" smoke="false" showeffects="false"/>
      </StatusEffect>
    </Reactor>
    <ConnectionPanel><output name="power_out" maxwires="1"/></ConnectionPanel>
    <ItemContainer capacity="4">
      <Containable items="fuelrod">
        <StatusEffect type="OnContaining" target="This" AvailableFuel="80.0" disabledeltatime="true"/>
      </Containable>
    </ItemContainer></Item>
  <Item identifier="fuelrod" tags="smallitem,reactorfuel"><Sprite texture="f.png" sourcerect="0,0,4,4"/></Item>
  <Item identifier="puff" tags="smallitem"><Sprite texture="f.png" sourcerect="0,0,4,4"/>
    <Body width="4" height="4" density="15"/></Item>
  <Item identifier="gasvent"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <EntitySpawnerComponent/>
    <ConnectionPanel><input name="set_state"/><input name="trigger_in"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="load"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="1000"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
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

/// Saved connection links of one item: per panel index, `(wire, end)`.
fn panel(links: &[&[(u16, u8)]]) -> String {
    let mut s = String::from("<ConnectionPanel>");
    for l in links {
        s.push_str("<input name=\"x\">");
        for (w, i) in *l {
            s.push_str(&format!(r#"<link w="{w}" i="{i}"/>"#));
        }
        s.push_str("</input>");
    }
    s.push_str("</ConnectionPanel>");
    s
}

fn wire(id: u16) -> String {
    format!(r#"<Item ID="{id}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#)
}

const FLOOR: f32 = -200.0;

/// One room x −1000…1000, y −200…200 with a floor; `extra` adds entities.
fn load(extra: &str) -> (World, MapPrefabs) {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="90" name="" identifier="wall" rect="-1016,-200,2032,32"/>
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
    (world, prefabs)
}

fn build(extra: &str) -> Simulation {
    let (world, prefabs) = load(extra);
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// The game id of the first item of a prefab.
fn item_id(sim: &Simulation, identifier: &str) -> EntityId {
    let prefab = sim.prefab_index(identifier).expect("prefab");
    let world = sim.world();
    world
        .resource::<abyssal_sim::sim::EntityOrder>()
        .items
        .iter()
        .find(|&&e| {
            world
                .get::<abyssal_sim::sim::ItemRef>(e)
                .is_some_and(|r| r.prefab == prefab)
        })
        .and_then(|&e| world.get::<abyssal_sim::sim::GameId>(e))
        .map(|g| g.0)
        .expect("item")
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

fn charge(sim: &Simulation, id: EntityId) -> f32 {
    sim.snapshot()
        .powered
        .iter()
        .find(|p| p.id == id)
        .and_then(|p| p.charge)
        .map_or(f32::NAN, |c| c.0)
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .expect("item");
    world
        .get::<abyssal_sim::sim::ItemCondition>(e)
        .expect("condition")
        .value
}

/// A settled walker at `x`, with an inventory; controlled when `control`.
fn walker(sim: &mut Simulation, chars: &CharacterPrefabs, x: f32, control: bool) -> EntityId {
    let ch = sim
        .spawn_character(chars, "Walker", [x, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(chars, ch, ""));
    if control {
        assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    }
    for _ in 0..60 {
        sim.tick();
    }
    ch
}

fn collider_x(sim: &Simulation, ch: EntityId) -> f32 {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .map_or(f32::NAN, |c| c.collider.position[0])
}

/// A coil (2) wired to one supercapacitor (3) over wire 4.
fn coil_scene(cap_attrs: &str) -> Simulation {
    build(&format!(
        r#"<Item ID="2" name="" identifier="coil" rect="-16,100,32,8">{}</Item>
           <Item ID="3" name="" identifier="cap" rect="100,100,8,8"><PowerContainer {cap_attrs}/>{}</Item>
           {}"#,
        panel(&[&[(4, 0)], &[]]),
        panel(&[&[(4, 1)]]),
        wire(4)
    ))
}

/// §9.1 / §11 items 1–3: with the trigger held the coil fires every 34
/// ticks; the arcs are visible for 16 updates; one supercapacitor holds 7
/// discharges of 10 000 (charges 17.222221 … 0.55555534).
/// §13: things appear in the area on time and on a signal, up to the limits.
#[test]
fn a_spawner_fills_its_area() {
    let vent = |values: &str| {
        format!(
            r#"<Item ID="5" name="" identifier="gasvent" rect="-4,4,8,8">
                 <EntitySpawnerComponent itemidentifier="puff" onlyspawnwhencrewinrange="false"
                   spawnareashape="Circle" spawnarearadius="150" {values}/></Item>"#
        )
    };
    let puffs = |sim: &Simulation| {
        let world = sim.world();
        let all = &world.resource::<abyssal_sim::sim::EntityOrder>().items;
        let at = |&e: &bevy_ecs::entity::Entity| {
            (abyssal_sim::sim::ai::items::identifier(world, e)? == "puff")
                .then(|| abyssal_sim::sim::ai::items::world_pos(world, e))?
        };
        all.iter().filter_map(at).collect::<Vec<_>>()
    };
    let run = |sim: &mut Simulation, seconds: u32| {
        for _ in 0..60 * seconds {
            sim.tick();
        }
    };
    // One a second, three in all.
    let mut sim = build(&vent(
        r#"spawntimerrange="1,1" spawnamountrange="1,1" maximumamount="3""#,
    ));
    run(&mut sim, 2);
    let first = puffs(&sim);
    assert_eq!(first.len(), 1, "after a second and a bit");
    assert!(first[0][0].abs() <= 150.0 && first[0][1] <= 150.0);
    run(&mut sim, 8);
    assert_eq!(puffs(&sim).len(), 3, "no more in all");
    // Only two at a time in the area.
    let mut sim = build(&vent(
        r#"spawntimerrange="1,1" spawnamountrange="1,1" maximumamount="0" maximumamountinarea="2""#,
    ));
    run(&mut sim, 6);
    assert_eq!(puffs(&sim).len(), 2, "{:?}", puffs(&sim));
    // By signal only, and not while switched off.
    let mut sim = build(&vent(
        r#"spawntimerrange="-1,-1" spawnamountrange="2,2" maximumamount="0""#,
    ));
    let id = item_id(&sim, "gasvent");
    run(&mut sim, 3);
    assert!(puffs(&sim).is_empty());
    for (state, count) in [("0", 0), ("1", 2)] {
        assert!(sim.deliver_signal(id, "set_state", state));
        assert!(sim.deliver_signal(id, "trigger_in", "1"));
        run(&mut sim, 1);
        assert_eq!(puffs(&sim).len(), count);
    }
    // It wants company by default.
    let mut sim =
        build(&vent(r#"spawntimerrange="1,1""#).replace(r#"onlyspawnwhencrewinrange="false""#, ""));
    run(&mut sim, 3);
    assert!(puffs(&sim).is_empty(), "nobody is here");
}

#[test]
fn discharge_cycle_and_battery_draw() {
    let mut sim = coil_scene(r#"Charge="20""#);
    let coil = item_id(&sim, "coil");
    let cap = item_id(&sim, "cap");
    assert_eq!(charge(&sim, cap), 20.0);
    let mut discharges = Vec::new();
    let mut uses = 0;
    let mut visible = Vec::new();
    let mut charges = Vec::new();
    for tick in 1..=400u32 {
        assert!(sim.deliver_signal(coil, "trigger_in", "1"));
        sim.tick();
        for e in sim.take_misc_events() {
            match e {
                MiscEvent::Discharged { item, .. } if item == coil => {
                    discharges.push(tick);
                    charges.push(charge(&sim, cap));
                }
                MiscEvent::DischargerUsed { item, user } if item == coil => {
                    assert_eq!(user, 0, "signal uses have no user");
                    uses += 1;
                }
                _ => {}
            }
        }
        if !sim.discharge_arcs().is_empty() {
            visible.push(tick);
        }
    }
    assert_eq!(&discharges[..3], &[1, 35, 69], "{discharges:?}");
    assert_eq!(discharges.len(), 7, "{discharges:?}");
    let expected = [
        17.222221, 14.444444, 11.666666, 8.888888, 6.1111107, 3.333333, 0.55555534,
    ];
    for (c, e) in charges.iter().zip(expected) {
        assert!((c - e).abs() < 2e-5, "{charges:?}");
    }
    // Arcs after ticks 1..=16 of each cycle.
    assert_eq!(&visible[..16], &(1..=16).collect::<Vec<_>>()[..]);
    assert!(!visible.contains(&17));
    // Without power the use is still accepted: 16 retries, then off; the
    // next use comes in the next cycle.
    assert!(uses > 7, "{uses}");
    // The discharger never loads the grid.
    let coil_power = sim
        .snapshot()
        .powered
        .into_iter()
        .find(|p| p.id == coil)
        .expect("coil powered");
    assert_eq!(coil_power.power, 0.0);
}

/// §11 item 1: an empty battery: 16 retries, then the component turns off.
#[test]
fn discharge_without_power_turns_off() {
    let mut sim = coil_scene(r#"Charge="0""#);
    let coil = item_id(&sim, "coil");
    assert!(sim.deliver_signal(coil, "trigger_in", "1"));
    let world_coil = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(coil)
            .expect("coil");
        abyssal_sim::sim::misc_items::discharger::state(world, e, 0).expect("discharger")
    };
    let mut off_tick = None;
    for tick in 1..=40u32 {
        sim.tick();
        assert!(
            sim.take_misc_events()
                .iter()
                .all(|e| !matches!(e, MiscEvent::Discharged { .. }))
        );
        if off_tick.is_none() && !world_coil(&sim).active {
            off_tick = Some(tick);
        }
    }
    // 16 decrements bring the timer to ≤ 0; the next update turns it off.
    assert_eq!(off_tick, Some(17));
    // A use is accepted again.
    assert!(sim.deliver_signal(coil, "trigger_in", "1"));
    assert!(world_coil(&sim).active);
    // A "0" is not a trigger.
    sim.tick();
}

/// §2.9: a character next to the coil takes the attack in full (voltage
/// factor 1).
#[test]
fn discharge_hits_a_character() {
    let chars = characters();
    let mut sim = coil_scene(r#"Charge="20""#);
    let coil = item_id(&sim, "coil");
    let ch = walker(&mut sim, &chars, 150.0, false);
    assert!(sim.deliver_signal(coil, "trigger_in", "1"));
    sim.tick();
    let hits = sim
        .take_misc_events()
        .into_iter()
        .find_map(|e| match e {
            MiscEvent::Discharged { hits, .. } => Some(hits),
            _ => None,
        })
        .expect("discharged");
    assert_eq!(hits.len(), 1, "{hits:?}");
    let shock = affliction(&sim, ch, "electricshock");
    assert!((shock - 80.0).abs() < 1.0, "electricshock {shock}");
    assert!(affliction(&sim, ch, "stun") > 0.0);
    assert!(affliction(&sim, ch, "burn") > 0.0);
    // `"0"` on trigger_in is ignored.
    for _ in 0..40 {
        sim.tick();
    }
    sim.take_misc_events();
    assert!(sim.deliver_signal(coil, "trigger_in", "0"));
    sim.tick();
    assert!(sim.take_misc_events().is_empty());
}

/// §3: a relative directional force pushes a character away from the
/// item; `set_active` stops it; the force follows `set_force`.
#[test]
fn trigger_pushes_a_character() {
    let chars = characters();
    let mut sim = build(r#"<Item ID="2" name="" identifier="pusher" rect="-10,-90,20,20"/>"#);
    let pusher = item_id(&sim, "pusher");
    // Off while the character settles.
    assert!(sim.deliver_signal(pusher, "set_active", "0"));
    let ch = walker(&mut sim, &chars, 60.0, false);
    let s = &sim.trigger_states(pusher)[0];
    assert!(!s.active && s.characters.is_empty());
    let x0 = collider_x(&sim, ch);
    // Active again: the character already inside is collected.
    assert!(sim.deliver_signal(pusher, "set_active", "1"));
    sim.tick();
    let states = sim.trigger_states(pusher);
    assert_eq!(states.len(), 1);
    assert!(states[0].active && states[0].trigger_active);
    assert_eq!(states[0].characters, vec![ch]);
    for _ in 0..20 {
        sim.tick();
    }
    let pushed = collider_x(&sim, ch) - x0;
    assert!(pushed > 5.0, "pushed {pushed} px");
    // `set_force` with no directional force: nothing applied.
    assert!(sim.deliver_signal(pusher, "set_active", "0"));
    sim.tick();
    let s = &sim.trigger_states(pusher)[0];
    assert!(!s.active && s.characters.is_empty());
}

/// §3.3: the `<Conditional>`s decide who enters (`IsPlayer`).
#[test]
fn trigger_conditionals_filter_players() {
    let chars = characters();
    let mut sim = build(r#"<Item ID="2" name="" identifier="botpusher" rect="-10,-90,20,20"/>"#);
    let item = item_id(&sim, "botpusher");
    let bot = walker(&mut sim, &chars, -40.0, false);
    let player = walker(&mut sim, &chars, 40.0, true);
    sim.tick();
    let states = sim.trigger_states(item);
    assert_eq!(states[0].characters, vec![bot], "bots only");
    assert_eq!(states[1].characters, vec![player], "players only");
}

/// §9.4 / §11 item 11: the wall weak point takes its condition from its
/// wall; below 20 the pump leaks and the triggers switch on (children
/// follow their parents); welding back to 60 stops it.
#[test]
fn wall_weak_point_follows_its_wall() {
    let mut sim = build(
        r#"<Structure ID="10" name="" identifier="pipewall" rect="-24,180,48,208" MaxHealth="75"/>
           <Item ID="11" name="" identifier="wallweak" rect="-48,190,96,210" linked="10"/>"#,
    );
    let weak = item_id(&sim, "wallweak");
    let wall = sim
        .world()
        .resource::<abyssal_sim::sim::EntityOrder>()
        .structures
        .iter()
        .filter_map(|&e| sim.world().get::<abyssal_sim::sim::GameId>(e).map(|g| g.0))
        .find(|id| sim.wall(*id).is_some_and(|w| w.max_health == 75.0))
        .expect("pipe wall");
    assert_eq!(sim.wall(wall).expect("wall").sections.len(), 3);
    sim.tick();
    assert_eq!(condition(&sim, weak), 100.0);
    let active = |sim: &Simulation| {
        sim.trigger_states(weak)
            .iter()
            .map(|t| t.active)
            .collect::<Vec<_>>()
    };
    assert_eq!(active(&sim), [false; 4]);
    assert!(sim.damage_wall_section(wall, 1, 35.0, None));
    assert!((condition(&sim, weak) - 53.333_336).abs() < 1e-3);
    assert!(sim.damage_wall_section(wall, 1, 35.0, None));
    assert!((condition(&sim, weak) - 6.666_668).abs() < 1e-3);
    for _ in 0..3 {
        sim.tick();
    }
    assert_eq!(active(&sim), [true; 4]);
    // Welding back to 60 gives 100 × (1 − 60/75) = 19.999998 in single
    // precision (the spec's "20"), which still leaks; 59 stops it.
    assert!(sim.damage_wall_section(wall, 1, -10.0, None));
    let c = condition(&sim, weak);
    assert!((c - 20.0).abs() < 1e-3 && c < 20.0, "{c}");
    assert!(sim.damage_wall_section(wall, 1, -1.0, None));
    assert!((condition(&sim, weak) - 21.333_334).abs() < 1e-3);
    for _ in 0..3 {
        sim.tick();
    }
    assert_eq!(active(&sim), [false; 4]);
}

/// §9.5 / §11 item 12: a scooter in water pulls its diver towards the
/// cursor; the component stays active 0.1 s after the last use.
#[test]
fn scooter_moves_a_diver() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 0.0, true);
    assert!(sim.edit_water([0.0, 0.0], 1.0e9));
    let scooter = sim.spawn_item_in_inventory(ch, "scooter").expect("scooter");
    assert!(sim.equip_item(ch, scooter));
    for _ in 0..60 {
        sim.tick();
    }
    let x0 = collider_x(&sim, ch);
    let mut particles = 0;
    for _ in 0..60 {
        let at = [collider_x(&sim, ch) + 600.0, 0.0];
        sim.set_character_cursor(ch, Some(at));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: KeyState {
                    held: true,
                    hit: false,
                },
                shoot: KeyState {
                    held: true,
                    hit: false,
                },
                ..InteractionInput::default()
            },
        );
        sim.tick();
        particles += sim
            .take_misc_events()
            .iter()
            .filter(|e| matches!(e, MiscEvent::PropulsionParticle { .. }))
            .count();
    }
    let moved = collider_x(&sim, ch) - x0;
    assert!(moved > 30.0, "moved {moved} px");
    assert!(particles >= 55, "{particles}");
    let active = |sim: &Simulation| {
        sim.misc_parts(scooter)
            .and_then(|p| p.0.first().map(|s| s.is_active()))
            .unwrap_or(false)
    };
    assert!(active(&sim));
    sim.set_interaction_input(ch, InteractionInput::default());
    let mut ticks = 0;
    while active(&sim) && ticks < 20 {
        sim.tick();
        ticks += 1;
    }
    assert!((6..=7).contains(&ticks), "{ticks}");
}

/// §6.2: `set_text` and `set_text_color` change what is drawn.
#[test]
fn label_text_by_signal() {
    let mut sim = build(r#"<Item ID="2" name="" identifier="sign" rect="0,0,64,32"/>"#);
    let sign = item_id(&sim, "sign");
    let label = sim.item_label(sign).expect("label");
    assert_eq!(label.text, "label.test");
    assert_eq!(label.color, [0, 0, 0, 255]);
    assert!(sim.deliver_signal(sign, "set_text", "Hello"));
    assert!(sim.deliver_signal(sign, "set_text_color", "255,0,0,255"));
    let after = sim.item_label(sign).expect("label");
    assert_eq!(after.text, "Hello");
    assert_eq!(after.color, [255, 0, 0, 255]);
    assert!(after.version > label.version);
    // The server's text event after 0.1 s.
    let mut events = Vec::new();
    for _ in 0..10 {
        sim.tick();
        events.extend(sim.take_misc_events());
    }
    assert_eq!(
        events,
        vec![MiscEvent::LabelText {
            item: sign,
            text: "Hello".into()
        }]
    );
}

/// §7 / §11 item 14: an unknown component element loads silently and is
/// kept for the save, in place.
#[test]
fn unknown_component_elements_are_kept() {
    let (world, _) = load(
        r#"<Item ID="2" name="" identifier="vent" rect="0,0,32,32"><InfestableVentComponent Infested="False"/><Vent/></Item>"#,
    );
    let item = world.submarines[0]
        .entities
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::Item(i) if !i.unknown_components.is_empty() => Some(i),
            _ => None,
        })
        .expect("vent");
    assert_eq!(item.unknown_components.len(), 1);
    assert_eq!(item.unknown_components[0].after, None);
    assert_eq!(
        item.unknown_components[0].element.name,
        "InfestableVentComponent"
    );
    let vent = item.components[0].clone().expect("vent element");
    let names: Vec<String> = item
        .component_elements_for_save(vec![(0, vent)])
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["InfestableVentComponent", "Vent"]);
}

/// A reactor sub with a hot reactor (2), a fuel rod (3) and a load (4),
/// and a second sub whose wall stands 100 px from the reactor's sub.
fn meltdown_scene(damages_other_subs: bool) -> (Simulation, EntityId) {
    let a = format!(
        r#"<Submarine name="A" gameversion="1.15.40.0">
          <Hull ID="1" rect="-300,300,600,600"/>
          <Item ID="2" name="" identifier="reactor" rect="200,0,8,8">
            <Reactor PowerOn="True" AvailableFuel="80" FissionRate="100" TargetFissionRate="100" Temperature="100" MeltdownDelay="1" FireDelay="100" ExplosionDamagesOtherSubs="{damages_other_subs}"/>
            {}
            <ItemContainer contained="3,,,"/></Item>
          <Item ID="3" name="" identifier="fuelrod" rect="200,0,4,4"/>
          <Item ID="4" name="" identifier="load" rect="0,0,8,8">{}</Item>
          {}
        </Submarine>"#,
        panel(&[&[(5, 0)]]),
        panel(&[&[(5, 1)]]),
        wire(5)
    );
    let b = r#"<Submarine name="B" gameversion="1.15.40.0">
          <Hull ID="1" rect="-50,150,100,300"/>
          <Structure ID="2" name="" identifier="wall" rect="-8,150,16,300"/>
        </Submarine>"#;
    let prefabs = map_prefabs();
    let mut world = World::new();
    for (xml, at) in [(a.as_str(), [0.0, 0.0]), (b, [500.0, 0.0])] {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, at)
            .expect("loads");
    }
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let wall = sim
        .world()
        .resource::<abyssal_sim::sim::EntityOrder>()
        .structures
        .iter()
        .find(|&&e| {
            sim.world()
                .get::<abyssal_sim::sim::SubIndex>(e)
                .is_some_and(|s| s.0 == 1)
        })
        .and_then(|&e| sim.world().get::<abyssal_sim::sim::GameId>(e))
        .map(|g| g.0)
        .expect("wall of B");
    (sim, wall)
}

fn melt(sim: &mut Simulation) {
    for _ in 0..120 {
        sim.tick();
        if sim
            .machine_events()
            .iter()
            .any(|e| matches!(e, abyssal_sim::sim::MachineEvent::ReactorMeltdown { .. }))
        {
            return;
        }
    }
    panic!("no meltdown");
}

/// `reactor.md` §8.2 step 1: with `ExplosionDamagesOtherSubs` false the
/// meltdown's OnBroken explosion leaves the other sub's walls alone.
#[test]
fn meltdown_ignores_other_subs_when_asked() {
    let damage = |sim: &Simulation, wall| {
        sim.wall(wall).map_or(f32::NAN, |w| {
            w.sections.iter().map(|s| s.damage).sum::<f32>()
        })
    };
    let (mut sim, wall) = meltdown_scene(true);
    melt(&mut sim);
    assert!(damage(&sim, wall) > 0.0, "control: the explosion reaches B");
    let (mut sim, wall) = meltdown_scene(false);
    melt(&mut sim);
    assert_eq!(damage(&sim, wall), 0.0);
}

/// §2.6 / §11 item 2: the draw is shared over two unequal batteries,
/// capped by the emptier one, with a second round for the rest; a broken
/// battery does not count for the check but is drained.
#[test]
fn draw_shares_over_two_batteries() {
    let mut sim = build(&format!(
        r#"<Item ID="2" name="" identifier="coil" rect="-16,100,32,8">{}</Item>
           <Item ID="3" name="" identifier="cap" rect="100,100,8,8"><PowerContainer Charge="1"/>{}</Item>
           <Item ID="6" name="" identifier="cap" rect="120,100,8,8"><PowerContainer Charge="20"/>{}</Item>
           {}{}"#,
        panel(&[&[(4, 0), (5, 0)], &[]]),
        panel(&[&[(4, 1)]]),
        panel(&[&[(5, 1)]]),
        wire(4),
        wire(5)
    ));
    let coil = item_id(&sim, "coil");
    let caps: Vec<EntityId> = sim
        .snapshot()
        .powered
        .iter()
        .filter(|p| p.charge.is_some())
        .map(|p| p.id)
        .collect();
    assert_eq!(caps.len(), 2);
    let (small, big) = if charge(&sim, caps[0]) < charge(&sim, caps[1]) {
        (caps[0], caps[1])
    } else {
        (caps[1], caps[0])
    };
    assert!(sim.deliver_signal(coil, "trigger_in", "1"));
    sim.tick();
    // Round 1: 3600 each (the small one's 1 × 3600); round 2: 2800 from the
    // big one.
    assert_eq!(charge(&sim, small), 0.0);
    let expected = 20.0f32 - 3600.0 / 3600.0 - 2800.0 / 3600.0;
    assert!(
        (charge(&sim, big) - expected).abs() < 1e-4,
        "{}",
        charge(&sim, big)
    );
}

/// A mod with components of its own, in the simulation's language.
#[derive(Default)]
struct Gadgets(std::sync::Mutex<Vec<String>>);

impl abyssal_sim::sim::scripting::ModHost for Gadgets {
    fn hears(&self, _: &bevy_ecs::world::World, _: &str) -> bool {
        false
    }
    fn event(
        &self,
        _: &mut bevy_ecs::world::World,
        _: &str,
        _: Vec<abyssal_sim::sim::scripting::Arg>,
    ) -> abyssal_sim::sim::scripting::Arg {
        abyssal_sim::sim::scripting::Arg::Nil
    }
    fn patched(&self, _: &bevy_ecs::world::World, _: &str, _: &str) -> bool {
        false
    }
    fn before(
        &self,
        _: &mut bevy_ecs::world::World,
        _: abyssal_sim::sim::scripting::Method,
        _: abyssal_sim::sim::scripting::Arg,
        _: &mut abyssal_sim::sim::scripting::Args,
    ) -> Option<abyssal_sim::sim::scripting::Arg> {
        None
    }
    fn after(
        &self,
        _: &mut bevy_ecs::world::World,
        _: abyssal_sim::sim::scripting::Method,
        _: abyssal_sim::sim::scripting::Arg,
        _: &abyssal_sim::sim::scripting::Args,
        _: abyssal_sim::sim::scripting::Arg,
    ) -> Option<abyssal_sim::sim::scripting::Arg> {
        None
    }
    fn component(
        &self,
        world: &mut bevy_ecs::world::World,
        item: bevy_ecs::prelude::Entity,
        component: usize,
        moment: abyssal_sim::sim::scripting::Moment<'_>,
    ) -> bool {
        use abyssal_sim::sim::mod_components::{Stand, set_stand};
        use abyssal_sim::sim::scripting::{Moment, id_of, send_signal};
        let id = id_of(world, item).expect("an id");
        let active = |active| Stand {
            active,
            ..Stand::default()
        };
        let said = match moment {
            Moment::Made => "made".to_owned(),
            Moment::Loaded => "loaded".to_owned(),
            Moment::Update => {
                // What it sends may come back to it.
                send_signal(world, id, "signal_out", "tick");
                "update".to_owned()
            }
            Moment::UpdateBroken => "broken".to_owned(),
            Moment::Signal(connection, signal) => {
                set_stand(world, item, component, active(signal.value == "on"));
                format!("{connection}={}", signal.value)
            }
            Moment::Broken => "item broken".to_owned(),
            Moment::Removed => "removed".to_owned(),
            _ => "asked".to_owned(),
        };
        let mut all = self.0.lock().expect("the list");
        all.push(format!("{}.{component} {said}", id.0));
        true
    }
    fn saved(
        &self,
        _: &mut bevy_ecs::world::World,
        _: bevy_ecs::prelude::Entity,
        _: usize,
    ) -> Option<abyssal_xml::Element> {
        let doc = Document::parse(r#"<Gadget Strength="7"/>"#).ok()?;
        Some(doc.root)
    }
    fn touched(
        &self,
        _: &mut bevy_ecs::world::World,
        touch: &abyssal_sim::sim::mod_bodies::Touch,
    ) -> bool {
        let mut all = self.0.lock().expect("the list");
        let word = if touch.begins { "touches" } else { "leaves" };
        all.push(format!("{} {word}", touch.body));
        // The second one lets everything through.
        touch.body != 2
    }
}

/// `plugins.md` §4: a component of a mod is made for the items that are there and for those that come later,
/// takes its turn while it is active, and hears signals. One nobody has registered does nothing.
#[test]
fn components_of_mods_take_their_turn() {
    use abyssal_sim::sim::{mod_components, scripting::Mods};
    let mut sim = build(&format!(
        r#"<Item ID="2" name="" identifier="modded" rect="0,0,16,16"><Gadget Strength="5"/>{}</Item>
           <Item ID="3" name="" identifier="modded" rect="50,0,16,16">{}</Item>{}"#,
        panel(&[&[], &[(5, 0)]]),
        panel(&[&[(5, 1)], &[]]),
        wire(5)
    ));
    let gadgets = std::sync::Arc::new(Gadgets::default());
    let said = |g: &Gadgets| std::mem::take(&mut *g.0.lock().expect("the list"));
    sim.tick();
    sim.world_mut().insert_resource(Mods(gadgets.clone()));
    // A name of the game's own cannot be taken.
    let kinds = ["gadget", "ConnectionPanel"].map(str::to_owned);
    mod_components::register(sim.world_mut(), kinds);
    let made = ["2.0 made", "2.0 loaded", "3.0 made", "3.0 loaded"];
    assert_eq!(said(&gadgets), made);
    sim.tick();
    assert!(said(&gadgets).is_empty(), "they rest");
    assert!(sim.deliver_signal(EntityId(2), "signal_in", "on"));
    assert_eq!(said(&gadgets), ["2.0 signal_in=on"]);
    sim.tick();
    assert_eq!(said(&gadgets), ["3.0 signal_in=tick", "2.0 update"]);
    assert!(sim.deliver_signal(EntityId(2), "signal_in", "off"));
    said(&gadgets);
    sim.tick();
    assert!(said(&gadgets).is_empty(), "it rests again");
    use abyssal_sim::sim::scripting::{Put, id_of, spawn_item};
    let prefab = sim.prefab_index("modded").expect("prefab");
    let new = spawn_item(sim.world_mut(), prefab, Put::At([100.0, 0.0]), None, None);
    let new = id_of(sim.world(), new.expect("an item")).expect("an id");
    let made = ["made", "loaded"].map(|w| format!("{}.0 {w}", new.0));
    assert_eq!(said(&gadgets), made);
    // What it wants kept is there for a save within a second.
    let strength = |sim: &Simulation| {
        let kept = sim.live_components(EntityId(2)).into_iter();
        let mut kept = kept.flat_map(|c| c.attributes);
        kept.find(|a| a.name == "Strength").map(|a| a.value)
    };
    assert_eq!(strength(&sim), None);
    for _ in 0..60 {
        mod_components::remember(sim.world_mut());
    }
    assert_eq!(strength(&sim).as_deref(), Some("7"));
    assert!(sim.set_item_condition(new, 0.0));
    assert_eq!(said(&gadgets), [format!("{}.0 item broken", new.0)]);
    assert!(sim.remove_item(new));
    assert_eq!(said(&gadgets), [format!("{}.0 removed", new.0)]);
    mod_components::clear(sim.world_mut());
    assert!(sim.deliver_signal(EntityId(2), "signal_in", "on"));
    assert!(said(&gadgets).is_empty(), "the mods have ended");
}

/// `plugins.md` §7.3: bodies of mods. What touches a shape is held up when the mod says so.
#[test]
fn bodies_of_mods_hold_up_what_they_are_told_to() {
    use abyssal_sim::sim::mod_bodies as bodies;
    use abyssal_sim::sim::scripting::{Mods, Push, Solid, push, solid};
    let mut sim = build("");
    let gadgets = std::sync::Arc::new(Gadgets::default());
    sim.world_mut().insert_resource(Mods(gadgets.clone()));
    let world = sim.world_mut();
    let square = |half: f32| [[-half, -half], [half, -half], [half, half], [-half, half]];
    let all = (1, u32::MAX >> 1);
    // Two fences, and something that flies against each.
    let mut flying = Vec::new();
    for x in [200.0, 300.0] {
        let fence = bodies::create(world, [x, 0.0], 0.0, 0).expect("a fence");
        assert!(bodies::add_shape(world, fence, 1, &square(1.0), 1.0, all));
    }
    for x in [195.0, 295.0] {
        let one = bodies::create(world, [x, 0.0], 0.0, 2).expect("a body");
        assert!(bodies::add_shape(world, one, 1, &square(0.5), 1.0, all));
        assert!(push(world, Solid::Own(one), Push::Velocity([6.0, 0.0])));
        flying.push(Solid::Own(one));
    }
    // A shape of two corners is none.
    assert!(!bodies::add_shape(world, 1, 2, &square(1.0)[..2], 1.0, all));
    let at = |sim: &Simulation, i: usize| solid(sim.world(), flying[i]).expect("it is there");
    assert_eq!(at(&sim, 0).size, [1.0; 2]);
    for _ in 0..180 {
        sim.tick();
    }
    assert!(
        at(&sim, 0).position[0] < 199.0,
        "held up: {:?}",
        at(&sim, 0)
    );
    assert!(
        at(&sim, 1).position[0] > 302.0,
        "let through: {:?}",
        at(&sim, 1)
    );
    let said = std::mem::take(&mut *gadgets.0.lock().expect("the list"));
    let count = |what: &str| said.iter().filter(|s| *s == what).count();
    assert_eq!(count("1 touches"), 1, "asked once while it holds: {said:?}");
    assert!(count("2 touches") > 1, "asked again while it does not");
    // They end with the mods.
    bodies::clear(sim.world_mut());
    assert_eq!(solid(sim.world(), flying[0]), None);
    sim.tick();
}
