// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hand-written characters, items and helpers of the weapon tests.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::weapons::WeaponEvent;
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

pub const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true">
  <health vitality="100" allowseveringlegs="true"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any, RightHandProsthetic, Bag" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

pub const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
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

pub const WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70"/>"#;

pub const RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  footmovestrength="9" footangle="10" legbendtorque="50" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

pub const CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

pub const SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="20" foottorque="1"/>"#;

pub const SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="40" foottorque="5"/>"#;

/// Hand-written afflictions (not the game's values).
pub const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="gunshotwound" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="explosiondamage" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="lacerations" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="blunttrauma" type="damage" limbspecific="true" maxstrength="200">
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
  <Affliction identifier="guarded" type="talentbuff" isbuff="true" maxstrength="10"/>
</Afflictions>"#;

pub fn characters() -> CharacterPrefabs {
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

pub const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

pub const ITEMS: &str = r#"<Items>
  <Item identifier="gun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="25"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="29,11" reload="0.5" spread="0" unskilledspread="0">
      <RequiredItems items="ammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" maxstacksize="6" hideitems="true"><Containable items="ammo"/></ItemContainer></Item>
  <Item identifier="pistol" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="25"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5" handle1="-25,-7"/>
    <RangedWeapon barrelpos="29,11" reload="0.5"/>
    <ItemContainer capacity="1" maxstacksize="6" hideitems="true"><Containable items="ammo"/></ItemContainer></Item>
  <Item identifier="round" tags="smallitem,ammo" scale="0.5" maxstacksize="32"><Sprite texture="r.png" sourcerect="0,0,21,7"/>
    <Body width="29" height="10" density="30"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" hitscan="true" removeonhit="true">
      <Attack structuredamage="10" targetforce="10" itemdamage="10">
        <Affliction identifier="gunshotwound" strength="24"/>
        <Affliction identifier="bleeding" strength="16"/>
      </Attack>
    </Projectile></Item>
  <Item identifier="speargun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,100,40"/>
    <Body width="100" height="30" density="20"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="40,0" reload="1.75" launchimpulse="5">
      <RequiredItems items="spearammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" hideitems="true"><Containable items="spearammo"/></ItemContainer></Item>
  <Item identifier="spear" tags="smallitem,spearammo" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,320,20"/>
    <Body width="320" height="20" density="6"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="20" sticktostructures="true">
      <Attack structuredamage="15" targetforce="20" itemdamage="15">
        <Affliction identifier="gunshotwound" strength="35"/>
      </Attack>
    </Projectile></Item>
  <Item identifier="club" tags="weapon"><Sprite texture="c.png" sourcerect="0,0,120,20"/>
    <Body width="120" height="20" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="45,10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="45,10" reload="1">
      <Attack structuredamage="8" itemdamage="8" targetimpulse="10">
        <Affliction identifier="gunshotwound" strength="10"/>
      </Attack>
    </MeleeWeapon></Item>
  <Item identifier="crate" damagedbyexplosions="true" explosiondamagemultiplier="0.5"><Sprite texture="c.png" sourcerect="0,0,40,40"/></Item>
  <Item identifier="battery"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <PowerContainer capacity="20" maxrechargespeed="0" maxoutput="20000000" charge="20"/>
    <ConnectionPanel><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="bolt" tags="bolt"><Sprite texture="b.png" sourcerect="0,0,170,10"/>
    <Body width="170" height="10" density="20"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="0">
      <Attack structuredamage="20" itemdamage="10"/>
    </Projectile></Item>
  <Item identifier="loader" linkable="true"><Sprite texture="l.png" sourcerect="0,0,60,60"/>
    <ItemContainer capacity="1"><Containable items="bolt"/></ItemContainer></Item>
  <Item identifier="turret"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret barrelpos="50,50" firingoffset="0,-60" reload="0.25" launchimpulse="40" rotationlimits="0,360" powerconsumption="1000"/>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="torpedo" tags="bolt"><Sprite texture="b.png" sourcerect="0,0,170,10"/>
    <Body width="170" height="10" density="20"/>
    <Pickable slots="Any"/>
    <PropelledProjectile characterusable="false" launchimpulse="5" trackingspeed="180" acceleration="10" maxspeed="12" deactivationtime="5">
      <Attack structuredamage="20" itemdamage="10"/>
    </PropelledProjectile></Item>
  <Item identifier="torpedoturret"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret barrelpos="50,50" firingoffset="0,-60" reload="0.25" launchimpulse="0" rotationlimits="0,360" powerconsumption="0">
      <LineDrawer range="4000" stopatcursor="true" blockedbycharacters="true"/></Turret>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="dartgun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,100,40"/>
    <Body width="100" height="30" density="20"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="40,0" reload="1"><RequiredItems items="dartammo" type="Contained"/></RangedWeapon>
    <ItemContainer capacity="1" hideitems="true"><Containable items="dartammo"/></ItemContainer></Item>
  <Item identifier="dart" tags="smallitem,dartammo" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,60,20"/>
    <Body width="60" height="20" density="10"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="6"><Attack structuredamage="1"/></Projectile></Item>
  <Item identifier="lamp" scale="0.5"><Sprite texture="l.png" sourcerect="0,0,40,20"/>
    <Body width="40" height="20" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" holdpos="30,-50" aimpos="60,0" handle1="-20,0"/></Item>
  <Item identifier="torch" scale="0.5"><Sprite texture="l.png" sourcerect="0,0,40,20"/>
    <Body width="40" height="20" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand,Head" holdpos="30,-50" aimpos="60,0" handle1="-20,0">
      <LightComponent range="300" IsOn="true"/>
    </Holdable></Item>
  <Item identifier="vest"><Sprite texture="v.png" sourcerect="0,0,32,32"/>
    <Wearable slots="Any,Card"><sprite texture="v.png" limb="Torso" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="Head" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="Waist" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftThigh" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftLeg" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftFoot" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightThigh" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightLeg" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightFoot" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftArm" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftForearm" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="LeftHand" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightArm" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightForearm" sourcerect="0,0,8,8"/><sprite texture="v.png" limb="RightHand" sourcerect="0,0,8,8"/>
      <damagemodifier afflictionidentifiers="gunshotwound" damagemultiplier="0.5" deflectprojectiles="true"/>
    </Wearable></Item>
  <Item identifier="hookarm"><Sprite texture="h.png" sourcerect="0,0,16,16"/>
    <Body width="16" height="16" density="10"/>
    <Wearable slots="Any,RightHandProsthetic" prostheticslimbtypes="RightForearm,RightHand"><sprite texture="h.png" limb="RightForearm" sourcerect="0,0,8,8"/></Wearable></Item>
  <Item identifier="scope"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <Controller><limbposition limb="RightHand" position="0,0"/></Controller></Item>
  <Item identifier="lever"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <Controller><limbposition limb="RightHand" position="0,0" allowusinglimb="true"/></Controller></Item>
  <Item identifier="locker"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <ItemContainer capacity="4" canbeselected="true"/></Item>
  <Item identifier="bunk"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <Controller issecondaryitem="true"><limbposition limb="LeftHand" position="0,0"/></Controller></Item>
  <Item identifier="twohander" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="25"/>
    <Holdable slots="Any,RightHand+LeftHand" holdpos="40,-10" aimpos="45,-10" handle1="-30,-15" handle2="26,5"/></Item>
  <Item identifier="heavygun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,200,60"/>
    <Body width="190" height="50" density="25"/>
    <Holdable slots="RightHand+LeftHand" controlpose="true" holdpos="40,-20" aimpos="50,-5" handle1="-30,-10" handle2="25,8" holdangle="-25"/>
    <Wearable slots="Bag" canbeselected="false" canbepicked="true" pickkey="Select"/>
    <RangedWeapon barrelpos="90,15" reload="0.5" spread="0" unskilledspread="0">
      <RequiredItems items="ammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" maxstacksize="6" hideitems="false"><Containable items="ammo"/></ItemContainer></Item>
  <Item identifier="testflare" scale="0.5"><Sprite texture="f.png" sourcerect="0,0,20,40"/>
    <Body width="20" height="40" density="10"/>
    <Throwable slots="Any,RightHand,LeftHand" holdangle="90" throwforce="2.0" aimpos="35,-10" DisableWhenRangedWeaponEquipped="true"/></Item>
  <Item identifier="testpipe" scale="0.5" isshootable="true" requireaimtouse="true"><Sprite texture="p.png" sourcerect="0,0,20,10"/>
    <Body width="20" height="10" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimable="false" aimpos="28,10" handle1="10,-5" swingwhenusing="true">
      <StatusEffect type="OnSecondaryUse" target="Contained" Condition="-4.0" disabledeltatime="false">
        <RequiredItem items="testtobacco" type="Contained"/>
      </StatusEffect>
    </Holdable>
    <ItemContainer hideitems="true" capacity="1" maxstacksize="1" canbeselected="false"><Containable items="testtobacco"/></ItemContainer></Item>
  <Item identifier="testtobacco" tags="smallitem,testtobacco" maxstacksize="32"><Sprite texture="t.png" sourcerect="0,0,10,10"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="panel" scale="0.5"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Body width="31" height="25" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" attachable="true" aimpos="85,-10" pickkey="Use"/></Item>
</Items>"#;

pub fn map_prefabs() -> MapPrefabs {
    map_prefabs_with("")
}

/// The fixture prefabs and more items (`<Item>` elements).
pub fn map_prefabs_with(more: &str) -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let items: &'static Document = Box::leak(Box::new(
        Document::parse(&ITEMS.replace("</Items>", &format!("{more}</Items>"))).expect("items"),
    ));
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

pub const FLOOR: f32 = -200.0;
/// The target wall (id 3): a vertical wall at x 600…632.
pub const TARGET_WALL: EntityId = EntityId(3);

/// One room x −1000…1000, y −200…200, a floor and a vertical wall at x 600;
/// `extra` adds entity XML.
pub fn build(extra: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          <Structure ID="3" name="" identifier="wall" rect="600,190,32,384"/>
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

/// A settled walker at `x`, with an inventory; controlled when `control`.
pub fn walker(sim: &mut Simulation, chars: &CharacterPrefabs, x: f32, control: bool) -> EntityId {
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

pub fn held(held: bool) -> KeyState {
    KeyState { held, hit: false }
}

/// Gives the walker a gun with `rounds` of `ammo` and equips it.
pub fn arm(sim: &mut Simulation, ch: EntityId, gun: &str, ammo: &str, rounds: usize) -> EntityId {
    let g = sim.spawn_item_in_inventory(ch, gun).expect("gun");
    assert!(sim.equip_item(ch, g), "equip");
    for _ in 0..rounds {
        assert!(
            sim.spawn_item_in_container(g, 0, ammo).is_some(),
            "load {ammo}"
        );
    }
    // Equipping imposes min(reload, 1 s) before the first shot (§3.2).
    for _ in 0..120 {
        sim.tick();
    }
    g
}

/// Holds Aim at `target` for `ticks` ticks: the gun is raised and its
/// rotation smoothed towards the target before a shot (`holdable.md` §6.4;
/// a shot uses the rotation of the last placement).
pub fn aim_at(sim: &mut Simulation, ch: EntityId, target: [f32; 2], ticks: usize) {
    for _ in 0..ticks {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    sim.take_weapon_events();
}

/// Aims at `target` and holds the trigger for `ticks` ticks.
pub fn shoot(
    sim: &mut Simulation,
    ch: EntityId,
    target: [f32; 2],
    ticks: usize,
) -> Vec<WeaponEvent> {
    let mut events = Vec::new();
    for _ in 0..ticks {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                shoot: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        events.extend(sim.take_weapon_events());
    }
    events
}

/// The game id of the first item of a prefab (ids are remapped at load).
pub fn item_id(sim: &Simulation, identifier: &str) -> EntityId {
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

pub fn affliction(sim: &Simulation, ch: EntityId, id: &str) -> f32 {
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

pub fn rounds_left(sim: &Simulation, gun: EntityId) -> usize {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(gun)
        .iter()
        .filter_map(|&i| store.get(i))
        .map(|i| i.all_items().len())
        .sum()
}

pub fn wall_damage(sim: &Simulation, id: EntityId) -> f32 {
    sim.wall(id)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
}
