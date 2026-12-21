// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons on hand-written fixtures (`docs/specs/handheld-weapons.md` §9,
//! `projectiles.md` §16, `attacks-and-explosions.md` §13, `turrets.md`
//! §18): a controlled walker aims and shoots a hitscan gun at a dummy and
//! at a wall, a physical spear hits a wall in the next tick, explosions
//! fall off with distance and push limbs, an item takes explosion damage,
//! a turret fires through its `trigger_in`.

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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true">
  <health vitality="100" allowseveringlegs="true"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any, RightHandProsthetic, Bag" accessiblewhenalive="true"/>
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
</prefabs>"#;

const ITEMS: &str = r#"<Items>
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
/// The target wall (id 3): a vertical wall at x 600…632.
const TARGET_WALL: EntityId = EntityId(3);

/// One room x −1000…1000, y −200…200, a floor and a vertical wall at x 600;
/// `extra` adds entity XML.
fn build(extra: &str) -> Simulation {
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

fn held(held: bool) -> KeyState {
    KeyState { held, hit: false }
}

/// Gives the walker a gun with `rounds` of `ammo` and equips it.
fn arm(sim: &mut Simulation, ch: EntityId, gun: &str, ammo: &str, rounds: usize) -> EntityId {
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
fn aim_at(sim: &mut Simulation, ch: EntityId, target: [f32; 2], ticks: usize) {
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
fn shoot(sim: &mut Simulation, ch: EntityId, target: [f32; 2], ticks: usize) -> Vec<WeaponEvent> {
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

fn rounds_left(sim: &Simulation, gun: EntityId) -> usize {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(gun)
        .iter()
        .filter_map(|&i| store.get(i))
        .map(|i| i.all_items().len())
        .sum()
}

fn wall_damage(sim: &Simulation, id: EntityId) -> f32 {
    sim.wall(id)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
}

#[test]
fn aimed_hitscan_gun_damages_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    let gun = arm(&mut sim, shooter, "gun", "round", 3);
    assert_eq!(rounds_left(&sim, gun), 3);
    let at = sim.character(dummy).map(|(_, rd)| rd.sub).expect("dummy");
    let _ = at;
    let torso = {
        let snap = sim.snapshot();
        let c = snap
            .characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy");
        c.collider.position
    };
    // Without aiming nothing happens.
    sim.set_character_cursor(shooter, Some(torso));
    sim.set_interaction_input(
        shooter,
        InteractionInput {
            shoot: held(true),
            ..InteractionInput::default()
        },
    );
    sim.tick();
    assert_eq!(rounds_left(&sim, gun), 3);
    aim_at(&mut sim, shooter, torso, 30);
    let events = shoot(&mut sim, shooter, torso, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Impact { damage, .. } if *damage > 0.0)),
        "{events:?}"
    );
    assert_eq!(rounds_left(&sim, gun), 2);
    let gsw = affliction(&sim, dummy, "gunshotwound");
    assert!((gsw - 24.0).abs() < 1e-3, "gunshot wound {gsw}");
    assert!(affliction(&sim, dummy, "bleeding") > 0.0);
    // Reload 0.5 s: holding the trigger fires again after 30 ticks.
    shoot(&mut sim, shooter, torso, 20);
    assert_eq!(rounds_left(&sim, gun), 2);
    shoot(&mut sim, shooter, torso, 15);
    assert_eq!(rounds_left(&sim, gun), 1);
    assert!(affliction(&sim, dummy, "gunshotwound") > 40.0);
}

#[test]
fn hitscan_round_damages_a_wall() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 300.0, true);
    arm(&mut sim, shooter, "gun", "round", 1);
    assert_eq!(wall_damage(&sim, TARGET_WALL), 0.0);
    aim_at(&mut sim, shooter, [700.0, -100.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -100.0], 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    let d = wall_damage(&sim, TARGET_WALL);
    // Structure damage 10 on every section the 15 px circle touches.
    assert!(d >= 10.0, "wall damage {d}");
}

#[test]
fn physical_spear_hits_the_wall_next_tick() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "spear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -80.0], 1);
    let launched = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    // The spear flies at impulse 20 + 5 = 25 m/s.
    let p0 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    sim.tick();
    let p1 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    let speed = (p1[0] - p0[0]).hypot(p1[1] - p0[1]) * 60.0 / 100.0;
    assert!((speed - 25.0).abs() < 1.5, "speed {speed} m/s");
    let mut hit = false;
    for _ in 0..120 {
        sim.tick();
        if wall_damage(&sim, TARGET_WALL) > 0.0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "the spear never damaged the wall");
    assert!(wall_damage(&sim, TARGET_WALL) >= 15.0);
}

#[test]
fn explosion_falls_off_and_pushes() {
    let chars = characters();
    let mut sim = build(r#"<Item ID="10" name="" identifier="crate" rect="-420,-150,40,40"/>"#);
    let near = walker(&mut sim, &chars, -200.0, false);
    let far = walker(&mut sim, &chars, 200.0, false);
    let centre = [-200.0, FLOOR + 60.0];
    let vel_before = sim
        .character(near)
        .map(|(_, rd)| rd.limbs.len())
        .unwrap_or(0);
    assert!(vel_before > 0);
    assert!(sim.explode_at(
        r#"<Explosion range="500" force="5" structuredamage="20" itemdamage="100">
             <Affliction identifier="explosiondamage" strength="150"/>
           </Explosion>"#,
        centre,
        None,
    ));
    let a = affliction(&sim, near, "explosiondamage");
    let b = affliction(&sim, far, "explosiondamage");
    assert!(a > 0.0, "near {a}");
    assert!(b > 0.0 && b < a, "far {b} near {a}");
    // Divided over the limbs in range: the whole body never gets more
    // than the undivided strength.
    assert!(a <= 150.0 + 1e-3, "{a}");
    // The floor below the centre takes structure damage, falling off.
    let floor = sim.wall(EntityId(2)).expect("floor");
    let damaged: Vec<f32> = floor.sections.iter().map(|s| s.damage).collect();
    assert!(damaged.iter().any(|&d| d > 0.0));
    // Item damage × explosion damage multiplier × falloff.
    let crate_id = item_id(&sim, "crate");
    let crate_condition = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(crate_id)
        .and_then(|e| sim.world().get::<abyssal_sim::sim::ItemCondition>(e))
        .map(|c| c.value)
        .expect("crate");
    assert!(
        crate_condition < 100.0 && crate_condition > 50.0,
        "crate {crate_condition}"
    );
    // The client hears about it.
    let events = sim.take_weapon_events();
    assert!(events.iter().any(|e| matches!(e, WeaponEvent::Exploded(_))));
}

#[test]
fn turret_fires_through_trigger_in() {
    let chars = characters();
    let _ = &chars;
    // Turret 10, loader 11 (linked) with a bolt, battery 12 wired to the
    // turret's power_in.
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="turret" rect="-100,150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,0,60,60" linked="10"/>
           <Item ID="12" name="" identifier="battery" rect="-500,0,32,32">
             <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
           <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
    );
    let turret = item_id(&sim, "turret");
    let loader = item_id(&sim, "loader");
    let bolt = sim
        .spawn_item_in_container(loader, 0, "bolt")
        .expect("bolt");
    for _ in 0..5 {
        sim.tick();
    }
    let st = sim.turret_state(turret).expect("turret");
    assert!(
        (st.rotation - std::f32::consts::PI).abs() < 1e-4,
        "{}",
        st.rotation
    );
    sim.take_weapon_events();
    // A sender-less trigger (a circuit): the generic use fires.
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    let events = sim.take_weapon_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        sim.projectiles().iter().any(|p| p.0 == bolt),
        "the bolt flies"
    );
}

/// `turrets.md` §13 (Abyssal timing note): a turret fired while its barrel
/// turns reports its launch particles at the barrel pose drawn after the
/// tick (the rotation of the same tick's item stage), not at the pose of
/// the moment it fired.
#[test]
fn rotating_turret_reports_its_shot_at_the_drawn_barrel() {
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="turret" rect="-100,150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,0,60,60" linked="10"/>
           <Item ID="12" name="" identifier="battery" rect="-500,0,32,32">
             <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
           <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
    );
    let turret = item_id(&sim, "turret");
    let loader = item_id(&sim, "loader");
    sim.spawn_item_in_container(loader, 0, "bolt")
        .expect("bolt");
    for _ in 0..5 {
        sim.tick();
    }
    // Turn from 180° towards 300° and let the barrel pick up speed.
    assert!(sim.deliver_signal(turret, "position_in", "300"));
    for _ in 0..10 {
        sim.tick();
    }
    sim.take_weapon_events();
    let at_shot = sim.turret_view(turret).expect("turret").rotation;
    // Fired before the next tick's item stage turns the barrel (like a
    // periscope shot in the character stage).
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    sim.tick();
    let drawn = sim.turret_view(turret).expect("turret");
    assert!(
        (drawn.rotation - at_shot).abs() > 1e-3,
        "the barrel turned during the tick: {at_shot} → {}",
        drawn.rotation
    );
    let (position, angle) = sim
        .take_weapon_events()
        .into_iter()
        .find_map(|e| match e {
            WeaponEvent::Fired {
                item,
                position,
                angle,
                ..
            } if item == turret => Some((position, angle)),
            _ => None,
        })
        .expect("the turret fired");
    // Shot direction = −firing rotation (§3.1); the tip is `firingoffset`
    // "0,−60" = 60 px along the barrel from the pivot (§3.2, scale 1).
    assert!(
        (angle + drawn.rotation).abs() < 1e-4,
        "angle {angle}, drawn barrel {}",
        drawn.rotation
    );
    let tip = [
        drawn.pivot[0] + 60.0 * drawn.rotation.cos(),
        drawn.pivot[1] - 60.0 * drawn.rotation.sin(),
    ];
    assert!(
        (position[0] - tip[0]).abs() < 1e-2 && (position[1] - tip[1]).abs() < 1e-2,
        "shot at {position:?}, drawn barrel tip {tip:?}"
    );
}

#[test]
fn melee_swing_hits_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let fighter = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    let club = sim.spawn_item_in_inventory(fighter, "club").expect("club");
    assert!(sim.equip_item(fighter, club));
    for _ in 0..70 {
        sim.tick();
    }
    let torso = {
        let snap = sim.snapshot();
        snap.characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy")
            .collider
            .position
    };
    // Wind up with Aim (16 ticks), then swing with Shoot.
    let mut swung = false;
    let mut hit = false;
    for t in 0..80 {
        sim.set_character_cursor(fighter, Some(torso));
        sim.set_interaction_input(
            fighter,
            InteractionInput {
                aim: held(true),
                shoot: held(t >= 20),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        for e in sim.take_weapon_events() {
            match e {
                WeaponEvent::Swing { .. } => swung = true,
                WeaponEvent::Impact { .. } => hit = true,
                _ => {}
            }
        }
    }
    assert!(swung, "no swing");
    assert!(hit, "the swing hit nothing");
    assert!(affliction(&sim, dummy, "gunshotwound") > 0.0);
}

/// `holdable.md` §6.2: a held gun sits with its `handle1` at the holding
/// hand (handle × item scale, mirrored with the facing, rotated with the
/// item's angle *before* the placement, so a few px off while the rotation
/// is still smoothing); while aiming it points at the cursor and the
/// snapshot carries the pose the view draws.
#[test]
fn held_gun_handle_sits_in_the_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let gun = arm(&mut sim, ch, "pistol", "round", 0);
    let check = |sim: &Simulation, aiming_at: Option<[f32; 2]>| {
        let snap = sim.snapshot();
        let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
        let held = c.held.iter().find(|h| h.id == gun).expect("held gun");
        assert!(held.right_hand);
        let pose = held.pose.expect("placed");
        let hand = c
            .limbs
            .iter()
            .find(|l| l.limb_type == abyssal_content::characters::LimbType::RightHand)
            .expect("hand");
        // The handle point (−25, −7) px × 0.5, mirrored when facing left.
        let x = -25.0 * 0.5 * pose.dir;
        let y = -7.0 * 0.5;
        let (s, k) = pose.angle.sin_cos();
        let handle = [
            pose.position[0] + x * k - y * s,
            pose.position[1] + x * s + y * k,
        ];
        let d = (handle[0] - hand.body.position[0]).hypot(handle[1] - hand.body.position[1]);
        assert!(
            d < 6.0,
            "handle {handle:?} vs hand {:?}",
            hand.body.position
        );
        if let Some(t) = aiming_at {
            // Facing right, the body angle is the direction to the target
            // from the aim source; the gun lies on that line's side.
            let a = (t[1] - pose.position[1]).atan2(t[0] - pose.position[0]);
            assert!((a - pose.angle).abs() < 0.2, "angle {} vs {a}", pose.angle);
        }
    };
    check(&sim, None);
    let target = [300.0, FLOOR + 400.0];
    for _ in 0..30 {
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
    check(&sim, Some(target));
}

/// `holdable.md` §6: a plain holdable (no weapon component) is placed in
/// the hand like a weapon: it gets a pose for drawing.
#[test]
fn plain_holdable_gets_a_pose() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.equip_item(ch, lamp));
    for _ in 0..30 {
        sim.tick();
    }
    let snap = sim.snapshot();
    let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
    let held = c.held.iter().find(|h| h.id == lamp).expect("held");
    let pose = held.pose.expect("placed");
    // Hold pose: the item is in front of the body, below the shoulder.
    assert!(pose.position[0] > c.collider.position[0] - 50.0);
    // The hold position pulls the hand: the right hand is disabled for the
    // stance code, so the lamp hangs at about the hold angle 0.
    assert!(pose.angle.is_finite());
}

/// `holdable.md` §4.1, `light-component.md` §4.2, §5.3: a light nested
/// in a holdable shines only while the holdable is equipped in one of its
/// own slots (hand, head), not in the hotbar or on the floor; an unpowered
/// light fades in to 1.
#[test]
fn holdable_child_light_follows_the_equip() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let torch = sim.spawn_item_in_inventory(ch, "torch").expect("torch");
    let lit = |sim: &Simulation| {
        sim.item_lights()
            .into_iter()
            .find(|l| l.item == torch)
            .expect("light")
    };
    for _ in 0..10 {
        sim.tick();
    }
    assert!(!lit(&sim).enabled, "dark in the hotbar");
    assert!(sim.hold_item(ch, torch));
    for _ in 0..44 {
        sim.tick();
    }
    let l = lit(&sim);
    assert!(l.enabled, "lit in the hand");
    // 44 updates of 10 % toward 1 (§15): ≥ 0.98.
    assert!(l.brightness > 0.97, "{l:?}");
    assert!(sim.drop_item(torch, Some(ch)));
    for _ in 0..5 {
        sim.tick();
    }
    assert!(!lit(&sim).enabled, "dark on the floor");
}

/// `item_bodies`: an item spawned loose in a hull gets a free body and
/// falls to the floor.
#[test]
fn spawned_loose_item_has_a_body_and_falls() {
    let mut sim = build("");
    let id = sim
        .spawn_item_at("lamp", [0.0, 100.0], Some(0))
        .expect("spawned");
    assert!(sim.physics().body(id).is_some(), "free body");
    let y0 = sim
        .physics()
        .item_transform(id)
        .expect("transform")
        .position[1];
    for _ in 0..120 {
        sim.tick();
    }
    let y1 = sim
        .physics()
        .item_transform(id)
        .expect("transform")
        .position[1];
    assert!(y1 < y0 - 100.0, "fell from {y0} to {y1}");
    assert!(y1 > FLOOR - 20.0, "rests on the floor: {y1}");
}

/// `inventory.md` §8.3: an item spawned into an inventory has no body;
/// dropping it gives it one, at the hand.
#[test]
fn dropped_item_gets_a_body_at_the_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.equip_item(ch, lamp));
    sim.tick();
    assert!(sim.physics().body(lamp).is_none());
    assert!(sim.drop_item(lamp, Some(ch)));
    assert!(sim.physics().body(lamp).is_some(), "body after the drop");
    let p = sim
        .physics()
        .item_transform(lamp)
        .expect("transform")
        .position;
    assert!(
        (p[0] + 300.0).abs() < 80.0,
        "dropped near the walker: {p:?}"
    );
}

/// A projectile that came to rest is an ordinary item again and can be
/// picked up (`item_bodies::adopt_weapon_body`).
#[test]
fn landed_dart_can_be_picked_up_again() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "dartgun", "dart", 1);
    let target = [150.0, FLOOR - 50.0];
    aim_at(&mut sim, shooter, target, 30);
    let events = shoot(&mut sim, shooter, target, 1);
    let dart = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    let mut adopted = false;
    for _ in 0..600 {
        sim.set_interaction_input(shooter, InteractionInput::default());
        sim.tick();
        if sim.physics().body(dart).is_some() {
            adopted = true;
            break;
        }
    }
    assert!(adopted, "the dart never came to rest");
    assert!(sim.projectiles().iter().all(|p| p.0 != dart));
    assert!(
        sim.try_interact(shooter, dart, abyssal_sim::sim::interaction::Force::Select),
        "picked up"
    );
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(dart).is_some(), "in an inventory");
}

/// `holdable.md` §7.1, §8: Use with Aim attaches an attachable holdable
/// at the snapped attach position; it loses its body and leaves the hand.
#[test]
fn attachable_holdable_attaches_to_the_wall() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let panel = sim.spawn_item_in_inventory(ch, "panel").expect("panel");
    assert!(sim.equip_item(ch, panel));
    sim.tick();
    let target = [-250.0, FLOOR + 120.0];
    for t in 0..10 {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                use_key: held(t >= 5),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    let view = sim.item_draw_state(panel).expect("view");
    assert!(view.attached, "attached");
    assert!(
        sim.physics().body(panel).is_none(),
        "no body while attached"
    );
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(panel).is_none(), "left the hand");
}

/// `physics.md` §6.5: a projectile leaving every hull of its submarine
/// moves to world space without a jump in its world position.
#[test]
fn dart_leaving_the_hull_moves_to_world_space() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -900.0, true);
    arm(&mut sim, shooter, "dartgun", "dart", 1);
    let target = [-1400.0, FLOOR + 150.0];
    aim_at(&mut sim, shooter, target, 30);
    let events = shoot(&mut sim, shooter, target, 1);
    let dart = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    let space = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(dart)
            .expect("dart");
        world
            .get::<abyssal_sim::sim::weapons::Weapon>(e)
            .and_then(|w| w.body)
            .map(|b| b.space)
    };
    assert_eq!(space(&sim), Some(Some(0)));
    let mut last = sim.projectiles().iter().find(|p| p.0 == dart).map(|p| p.2);
    let mut left = false;
    for _ in 0..60 {
        sim.set_interaction_input(shooter, InteractionInput::default());
        sim.tick();
        let Some(p) = sim.projectiles().iter().find(|p| p.0 == dart).map(|p| p.2) else {
            break;
        };
        if let Some(l) = last {
            assert!(
                (p[0] - l[0]).hypot(p[1] - l[1]) < 100.0,
                "jump {l:?} → {p:?}"
            );
        }
        last = Some(p);
        if space(&sim) == Some(None) {
            left = true;
            assert!(p[0] < -1000.0, "outside the hull: {p:?}");
            break;
        }
    }
    assert!(left, "the dart never left the sub's space");
}

/// `character-health.md` §5.5.1: a worn item's damage modifiers apply to
/// the limbs its sprites name (hitscan rounds have no penetration here).
#[test]
fn worn_armour_halves_gunshot_wounds() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    let vest = sim.spawn_item_in_inventory(dummy, "vest").expect("vest");
    assert!(sim.equip_item(dummy, vest), "worn");
    arm(&mut sim, shooter, "gun", "round", 1);
    let torso = {
        let snap = sim.snapshot();
        snap.characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy")
            .collider
            .position
    };
    aim_at(&mut sim, shooter, torso, 30);
    shoot(&mut sim, shooter, torso, 1);
    let gsw = affliction(&sim, dummy, "gunshotwound");
    assert!((gsw - 12.0).abs() < 1e-3, "gunshot wound {gsw}");
}

/// `character-health.md` §5.5.1: a limb's own modifiers come first, then
/// the worn ones on the limb types their sprites name.
#[test]
fn limb_modifier_lists_combine_own_and_worn() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let counts = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(ch)
            .expect("walker");
        let c = world
            .get::<abyssal_sim::sim::characters::Character>(e)
            .expect("character");
        (
            c.armour[0].len(),
            c.armour[1].len(),
            c.armour[0][0].identifiers.clone(),
        )
    };
    assert_eq!(counts(&sim), (1, 0, vec!["lacerations".to_owned()]));
    let vest = sim.spawn_item_in_inventory(ch, "vest").expect("vest");
    assert!(sim.equip_item(ch, vest));
    sim.tick();
    let (torso, head, first) = counts(&sim);
    assert_eq!((torso, head), (2, 1));
    assert_eq!(first, vec!["lacerations".to_owned()], "own first");
}

/// The limb index of a type in the walker fixture (ids = indices).
const RIGHT_FOREARM: usize = 13;
const RIGHT_HAND: usize = 14;
const RIGHT_ELBOW: usize = 12;
const HEAD: usize = 1;

fn severed(sim: &Simulation, ch: EntityId, limb: usize) -> bool {
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(ch)
        .expect("character");
    world
        .get::<abyssal_sim::sim::characters::Ragdoll>(e)
        .is_some_and(|rd| rd.limbs[limb].severed)
}

fn plan(
    sim: &Simulation,
    ch: EntityId,
    alive: bool,
    vitality: f32,
    a: abyssal_sim::sim::characters::sever::Attempt,
    r: f32,
) -> Option<Vec<usize>> {
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(ch)
        .expect("character");
    let rd = world
        .get::<abyssal_sim::sim::characters::Ragdoll>(e)
        .expect("ragdoll");
    abyssal_sim::sim::characters::sever::planned_breaks(rd, alive, vitality, true, &a, r)
}

/// `prosthetics.md` §2.1 on the human-like fixture (§1.3 data).
#[test]
fn severance_attempt_rules() {
    use abyssal_sim::sim::characters::sever::Attempt;
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let hit = |limb: usize, p: f32, d: f32, by_damage: bool, beheading: bool| Attempt {
        limb,
        probability: p,
        damage: d,
        allow_beheading: beheading,
        by_damage,
        attacker: None,
    };
    // Alive, by damage: the elbow with q = p × 0.1.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 40.0, true, true),
            0.19
        ),
        Some(vec![RIGHT_ELBOW])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 40.0, true, true),
            0.21
        ),
        Some(vec![])
    );
    // Threshold 30, 10 below zero vitality; d ≤ 0 skips the test.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 20.0, true, true),
            0.0
        ),
        None
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            -5.0,
            hit(RIGHT_FOREARM, 2.0, 20.0, true, true),
            0.0
        ),
        Some(vec![RIGHT_ELBOW])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 1.0, -1.0, false, true),
            1.0
        ),
        Some(vec![RIGHT_ELBOW])
    );
    // A hand alone cannot be cut off alive (the wrist is blocked).
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_HAND, 10.0, 40.0, true, true),
            0.0
        ),
        Some(vec![])
    );
    // Dead: every joint, no modifier.
    assert_eq!(
        plan(
            &sim,
            ch,
            false,
            -200.0,
            hit(RIGHT_HAND, 1.0, 40.0, true, true),
            0.5
        ),
        Some(vec![13])
    );
    // The head: amputable alive, the neck modifier 0 blocks damage; no
    // beheading → nothing; deliberately → the neck.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 10.0, 40.0, true, true),
            0.0
        ),
        Some(vec![])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 1.0, -1.0, false, false),
            0.0
        ),
        None
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 1.0, -1.0, false, true),
            0.5
        ),
        Some(vec![0])
    );
    // An upper arm cannot be severed alive (limb level).
    assert_eq!(
        plan(&sim, ch, true, 100.0, hit(12, 1.0, -1.0, false, true), 0.0),
        None
    );
}

/// `ragdoll.md` §9.5 and `prosthetics.md` §2.3: a broken elbow severs the
/// forearm and hand; the hand's item drops.
#[test]
fn severed_forearm_drops_the_held_item() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let gun = arm(&mut sim, ch, "gun", "round", 0);
    assert!(sim.try_sever_limb(ch, RIGHT_FOREARM, 1.0, -1.0, true, false));
    assert!(severed(&sim, ch, RIGHT_FOREARM) && severed(&sim, ch, RIGHT_HAND));
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(gun).is_none(), "the gun dropped");
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12"));
}

/// Beheading kills (`ragdoll.md` §3.4).
#[test]
fn beheading_kills() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    assert!(sim.try_sever_limb(ch, HEAD, 1.0, -1.0, true, false));
    assert!(sim.character_health(ch).is_some_and(|h| h.dead));
}

/// `prosthetics.md` §5.2–§5.5: a prosthesis is refused over an intact
/// limb, fits after the loss (limbs back), and removing it severs them
/// again; the install effects are reported.
#[test]
fn prosthesis_fit_and_removal() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let hook = sim.spawn_item_in_inventory(ch, "hookarm").expect("hook");
    let inv = sim
        .inventories()
        .and_then(|s| s.character_inventory(ch))
        .expect("inventory");
    let slot = sim
        .character_slot_types(ch)
        .iter()
        .position(|&t| t == abyssal_content::prefabs::inventory::slot::RIGHT_HAND_PROSTHETIC)
        .expect("prosthetic slot");
    let opts = abyssal_sim::sim::inventory::PutOptions::default();
    assert!(
        !sim.put_item_at(inv, slot, hook, opts),
        "refused over an intact limb"
    );
    assert!(sim.try_sever_limb(ch, RIGHT_FOREARM, 1.0, -1.0, true, false));
    assert!(
        sim.put_item_at(inv, slot, hook, opts),
        "fits after the loss"
    );
    sim.tick();
    assert!(!severed(&sim, ch, RIGHT_FOREARM) && !severed(&sim, ch, RIGHT_HAND));
    assert!(
        sim.prosthetic_events()
            .iter()
            .any(|e| matches!(e, abyssal_sim::sim::characters::prosthetics::ProstheticEvent::Fitted { item, .. } if *item == hook))
    );
    // Saved: the elbow and the wrist touch replaced limbs.
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12,13"));
    // The hand holds items again.
    let gun = sim.spawn_item_in_inventory(ch, "gun").expect("gun");
    assert!(sim.equip_item(ch, gun), "the prosthetic hand holds");
    // Removing it: limbs severed again (restored state: "disable sever
    // effects", no blood, `ragdoll.md` §9.5), the gun drops.
    let _ = sim.take_character_events();
    assert!(sim.drop_item(hook, Some(ch)));
    sim.tick();
    assert!(severed(&sim, ch, RIGHT_FOREARM) && severed(&sim, ch, RIGHT_HAND));
    let flags: Vec<bool> = sim
        .take_character_events()
        .iter()
        .filter_map(|e| match e {
            abyssal_sim::sim::CharacterEvent::Severed {
                disable_effects, ..
            } => Some(*disable_effects),
            _ => None,
        })
        .collect();
    assert!(!flags.is_empty() && flags.iter().all(|&f| f), "{flags:?}");
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(gun).is_none(), "the hand's item dropped");
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12,13"));
}

/// `attacks-and-explosions.md` §9.3 step 6: an explosion with a sever
/// probability cuts knees and elbows of a living human-like character.
#[test]
fn explosion_severs_elbows_and_knees() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    // Survives 15 × 35 damage: max vitality 1000.
    sim.character_health_mut(ch)
        .expect("health")
        .prefab_health_multiplier = 10.0;
    sim.tick();
    let at = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .expect("walker")
        .collider
        .position;
    assert!(sim.explode_at(
        r#"<Explosion range="300" distancefalloff="false" severlimbsprobability="100"><Affliction identifier="explosiondamage" strength="35" dividebylimbcount="false"/></Explosion>"#,
        at,
        None,
    ));
    let lost: Vec<usize> = (0..15).filter(|&l| severed(&sim, ch, l)).collect();
    // 35 per limb ≥ the threshold 30; the character survives.
    let h = sim.character_health(ch).expect("health");
    assert!(!h.dead, "vitality {}", h.vitality);
    assert!(!lost.is_empty(), "nothing severed");
    // Only elbows and knees break alive: forearms/hands and shins/feet.
    for l in &lost {
        assert!([4, 5, 7, 8, 10, 11, 13, 14].contains(l), "limb {l} severed");
    }
}

/// `holdable.md` §6.9 table: which selections let a character aim.
#[test]
fn selected_controllers_and_aiming() {
    use abyssal_sim::sim::weapons::hold::{can_aim, using_controller};
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="scope" rect="-320,-150,32,32"/>
           <Item ID="11" name="" identifier="lever" rect="-280,-150,32,32"/>
           <Item ID="12" name="" identifier="locker" rect="-240,-150,32,32"/>
           <Item ID="13" name="" identifier="bunk" rect="-200,-150,32,32"/>"#,
    );
    let ch = walker(&mut sim, &chars, -300.0, true);
    let id = |sim: &Simulation, i: &str| item_id(sim, i);
    let (scope, lever, locker, bunk) = (
        id(&sim, "scope"),
        id(&sim, "lever"),
        id(&sim, "locker"),
        id(&sim, "bunk"),
    );
    let check = |sim: &mut Simulation, primary: Option<EntityId>, secondary: Option<EntityId>| {
        assert!(sim.select_item(ch, primary));
        let world = sim.world_mut();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(ch)
            .expect("walker");
        let sec = secondary.and_then(|s| world.resource::<abyssal_sim::sim::EntityIndex>().get(s));
        world
            .get_mut::<abyssal_sim::sim::interaction::Interactor>(e)
            .expect("interactor")
            .secondary = sec;
        let world = sim.world();
        (can_aim(world, e), using_controller(world, e))
    };
    assert_eq!(
        check(&mut sim, None, None),
        (true, false),
        "nothing selected"
    );
    assert_eq!(
        check(&mut sim, Some(lever), None),
        (true, false),
        "lever allows"
    );
    assert_eq!(
        check(&mut sim, Some(scope), None),
        (false, true),
        "periscope forbids"
    );
    assert_eq!(
        check(&mut sim, Some(locker), None),
        (false, false),
        "no controller"
    );
    assert_eq!(
        check(&mut sim, None, Some(bunk)),
        (true, true),
        "bed: hanging pose"
    );
}

/// `holdable.md` §10 / §16 15d: the drop hand is decided while the item is
/// still in the slots: two-handed items drop at the left hand.
#[test]
fn two_handed_items_drop_at_the_left_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let item = sim.spawn_item_in_inventory(ch, "twohander").expect("item");
    assert!(sim.equip_item(ch, item));
    for _ in 0..10 {
        sim.tick();
    }
    let hands = |sim: &Simulation| {
        let snap = sim.snapshot();
        let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
        let pos = |t: abyssal_content::characters::LimbType| {
            c.limbs
                .iter()
                .find(|l| l.limb_type == t)
                .map(|l| l.body.position)
                .expect("limb")
        };
        (
            pos(abyssal_content::characters::LimbType::LeftHand),
            pos(abyssal_content::characters::LimbType::RightHand),
        )
    };
    let (left, right) = hands(&sim);
    let hooks_before = sim.inventory_hooks().len();
    let _ = hooks_before;
    assert!(sim.drop_item(item, Some(ch)));
    let left_flag = sim.inventory_hooks().iter().any(|e| {
        matches!(e, abyssal_sim::sim::inventory::InventoryEvent::Dropped { item: i, left_hand: true, .. } if *i == item)
    });
    assert!(left_flag, "dropped from the left hand");
    let p = sim.physics().item_transform(item).expect("body").position;
    let dl = (p[0] - left[0]).hypot(p[1] - left[1]);
    let dr = (p[0] - right[0]).hypot(p[1] - right[1]);
    assert!(dl < 40.0, "near the left hand: {dl} (right {dr})");
}

/// `holdable.md` §2.1, `handheld-weapons.md` §5.2: a throwable without
/// `characterusable` is character-usable (holdable default): its use
/// succeeds (flares light up through `OnUse`).
#[test]
fn throwable_use_succeeds_by_default() {
    use abyssal_sim::sim::interaction::InteractionEvent;
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let flare = sim.spawn_item_in_inventory(ch, "testflare").expect("flare");
    assert!(sim.equip_item(ch, flare));
    sim.tick();
    sim.take_interaction_events();
    let mut used = false;
    for _ in 0..3 {
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                use_key: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        used |= sim.take_interaction_events().iter().any(|e| {
            matches!(
                e,
                InteractionEvent::Used {
                    secondary: false,
                    ..
                }
            )
        });
    }
    assert!(used, "the throwable's use succeeded");
}

/// `holdable.md` §7.2, `status-effects.md`: aiming with a pipe runs its
/// holdable's `OnSecondaryUse` effects; a `Contained` requirement and a
/// `Contained` target burn the tobacco at −4 per second (the captain's
/// pipe of the install).
#[test]
fn pipe_smokes_its_tobacco() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let pipe = sim.spawn_item_in_inventory(ch, "testpipe").expect("pipe");
    assert!(sim.equip_item(ch, pipe));
    let tobacco = sim
        .spawn_item_in_container(pipe, 0, "testtobacco")
        .expect("tobacco");
    let condition = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(tobacco)
            .expect("tobacco");
        world
            .get::<abyssal_sim::sim::ItemCondition>(e)
            .map(|c| c.value)
            .expect("condition")
    };
    let before = condition(&sim);
    for _ in 0..60 {
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    let after = condition(&sim);
    assert!(
        (before - after - 4.0).abs() < 0.1,
        "tobacco {before} → {after}"
    );
}

/// Slots of the walker's inventory holding `item`.
fn slots_of(sim: &Simulation, ch: EntityId, item: EntityId) -> Vec<usize> {
    let s = sim.inventories().expect("inventories");
    let inv = s.character_inventory(ch).expect("inventory");
    s.get(inv).expect("inventory").find_all(item)
}

fn held_items(sim: &Simulation, ch: EntityId) -> Vec<EntityId> {
    sim.inventories().expect("inventories").held_items(ch)
}

/// `inventory.md` §6.4 step 6, §6.10, §12.3: a two-handed gun that also
/// has `<Wearable slots="Bag">` (vanilla heavy guns) spawns into the empty
/// bag slot, and spawning it equipped keeps it worn there (not held). The
/// player's equip action takes it into both hands, where it fires.
#[test]
fn two_handed_gun_with_a_bag_wearable_is_held_by_the_equip_action() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    // Walker slots: 1 right hand, 2 left hand, 6 bag.
    let gun = sim
        .spawn_item_in_inventory(shooter, "heavygun")
        .expect("gun");
    assert_eq!(
        slots_of(&sim, shooter, gun),
        vec![6],
        "into the empty bag slot"
    );
    assert!(sim.equip_item(shooter, gun), "already where §6.10 puts it");
    assert_eq!(slots_of(&sim, shooter, gun), vec![6], "worn, not held");
    assert!(held_items(&sim, shooter).is_empty());
    assert!(sim.hold_item(shooter, gun), "the equip action holds it");
    assert_eq!(slots_of(&sim, shooter, gun), vec![1, 2], "both hands");
    assert_eq!(held_items(&sim, shooter), vec![gun]);
    for _ in 0..3 {
        assert!(sim.spawn_item_in_container(gun, 0, "round").is_some());
    }
    for _ in 0..120 {
        sim.tick();
    }
    let torso = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == dummy)
        .map(|c| c.collider.position)
        .expect("dummy");
    aim_at(&mut sim, shooter, torso, 30);
    let events = shoot(&mut sim, shooter, torso, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert_eq!(rounds_left(&sim, gun), 2);
    assert!(affliction(&sim, dummy, "gunshotwound") > 0.0);
}

/// `inventory.md` §7.1, §7.3: picking the gun up from the floor uses its
/// `Holdable` first (component order), so it goes straight into both
/// hands; `hold_item` on a loose gun does the same, and a held one-handed
/// item does not stop it (§12.3: occupied hands are freed).
#[test]
fn loose_two_handed_gun_is_picked_into_both_hands() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let gun = sim.spawn_item_in_inventory(ch, "heavygun").expect("gun");
    assert!(sim.drop_item(gun, Some(ch)));
    assert!(slots_of(&sim, ch, gun).is_empty());
    assert!(sim.pick_item(ch, gun), "picked");
    assert_eq!(slots_of(&sim, ch, gun), vec![1, 2], "both hands");
    assert!(sim.drop_item(gun, Some(ch)));
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.hold_item(ch, lamp));
    assert!(sim.hold_item(ch, gun), "the lamp makes room");
    assert_eq!(slots_of(&sim, ch, gun), vec![1, 2]);
    let lamp_slots = slots_of(&sim, ch, lamp);
    assert!(
        lamp_slots.iter().all(|&k| k == 3 || k == 4),
        "the lamp went to a general slot: {lamp_slots:?}"
    );
}
