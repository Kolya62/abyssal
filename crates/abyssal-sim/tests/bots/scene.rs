// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hand-written crew submarine of the bot tests: characters, items,
//! orders and helpers.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs, ItemTreatments};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
use abyssal_sim::sim::crew::{Order, OrderTarget};
use abyssal_sim::sim::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use bevy_ecs::entity::Entity;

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

const HUMAN: &str = r#"<Character SpeciesName="Human" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, OuterClothes, RightHand, LeftHand, Any, Any, Any, Any, Any, HealthInterface" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const HUMAN_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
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

const HUMAN_WALK: &str = r#"<HumanWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const HUMAN_RUN: &str = r#"<HumanRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const HUMAN_CROUCH: &str = r#"<HumanCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const HUMAN_SWIM_SLOW: &str = r#"<HumanSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const HUMAN_SWIM_FAST: &str = r#"<HumanSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

/// A monster without a mind: a slow target.
const BLOB: &str = r#"<Character SpeciesName="Blob" humanoid="false">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const BLOB_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="40" height="60"/>
  <limb id="0" type="Torso" radius="40" density="10"/>
  <limb id="1" type="Head" radius="20" density="10"/>
  <joint limb1="0" limb2="1" limb1anchor="30,0" limb2anchor="-14,0" lowerlimit="-30" upperlimit="30"/>
</Ragdoll>"#;

/// Hand-written afflictions (not the game's values).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000" treatmentthreshold="5">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" minvitalitydecrease="0" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="psychosis" type="psychosis" maxstrength="100"/>
  <AfflictionHusk identifier="huskinfection" type="alieninfection" targets="human" huskedspeciesname="[speciesname]husk"
    causespeechimpediment="true" dormantthreshold="50" activethreshold="75" transitionthreshold="100" maxstrength="100"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30">
    <Effect minstrength="0" maxstrength="30" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
  <Affliction identifier="organdamage" type="damage" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="gills" type="geneticmaterialbuff" maxstrength="100"/>
  <Affliction identifier="scales" type="geneticmaterialbuff" maxstrength="50"/>
  <Affliction identifier="itch" type="geneticmaterialdebuff" maxstrength="100"/>
</Afflictions>"#;

/// The characters: a human with health, a blob.
pub fn characters() -> CharacterPrefabs {
    characters_with(HUMAN)
}

/// As [`characters`], but humans need air.
pub fn breathing_characters() -> CharacterPrefabs {
    characters_with(&HUMAN.replacen("<Character ", r#"<Character needsair="true" "#, 1))
}

fn characters_with(human_xml: &str) -> CharacterPrefabs {
    let human = "/Content/Characters/Human";
    let blob = "/Content/Characters/Blob";
    let files: Vec<(String, &str)> = vec![
        (format!("{human}/Human.xml"), human_xml),
        (format!("{blob}/Blob.xml"), BLOB),
        (
            format!("{human}/Ragdolls/HumanDefaultRagdoll.xml"),
            HUMAN_RAGDOLL,
        ),
        (format!("{human}/Animations/HumanWalk.xml"), HUMAN_WALK),
        (format!("{human}/Animations/HumanRun.xml"), HUMAN_RUN),
        (format!("{human}/Animations/HumanCrouch.xml"), HUMAN_CROUCH),
        (
            format!("{human}/Animations/HumanSwimSlow.xml"),
            HUMAN_SWIM_SLOW,
        ),
        (
            format!("{human}/Animations/HumanSwimFast.xml"),
            HUMAN_SWIM_FAST,
        ),
        (
            format!("{blob}/Ragdolls/BlobDefaultRagdoll.xml"),
            BLOB_RAGDOLL,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let list: Vec<CharacterFile<'static>> = files[..2]
        .iter()
        .map(|(path, xml)| CharacterFile {
            root: leaked(xml),
            priority: 0,
            package: "Test",
            file: path.trim_start_matches('/').to_owned(),
            path: PathBuf::from(path),
            vanilla: true,
        })
        .collect();
    let mut reg = AfflictionPrefabs::build(&[AfflictionFile {
        root: leaked(AFFLICTIONS),
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    let treatments: Vec<ItemTreatments> = leaked(ITEMS)
        .children
        .iter()
        .map(|i| ItemTreatments::read(i.attr("identifier").unwrap_or_default(), i, &mut Vec::new()))
        .collect();
    reg.set_treatments(&treatments);
    CharacterPrefabs::build_with_afflictions(&list, &fs, reg)
}

fn leaked(xml: &str) -> &'static abyssal_xml::Element {
    let doc: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("xml")));
    &doc.root
}

/// The orders of the game with the settings that matter to bots.
const ORDERS: &str = r#"<Orders>
  <Order identifier="dismissed" mustmanuallyassign="true"/>
  <Order identifier="ignorethis" mustsettarget="true" targetallcharacters="true"/>
  <Order identifier="deconstructthis" mustsettarget="true" targetallcharacters="true"/>
  <Order identifier="wait" category="movement"/>
  <Order identifier="follow" category="movement"/>
  <Order identifier="prepareforexpedition" category="movement" autodismiss="false"
    requireitems="deepdiving" targetitems="oxygensource,oxygensource"/>
  <Order identifier="prepareforboarding" category="movement" autodismiss="false"
    requireitems="deepdiving,weapon" targetitems="oxygensource,helmet" hidden="true"/>
  <Order identifier="findweapon" category="emergency" targetitems="weapon,tool,!stunner"/>
  <Order identifier="operateweapons" category="operate" mustsettarget="true" targetitems="turret"
    targetitemtype="Turret" usecontroller="true" controllertags="periscope" appropriateskill="weapons"/>
  <Order identifier="chargebatteries" options="charge,stopcharging"/>
  <Order identifier="rescue" category="emergency"/>
  <Order identifier="requestfirstaid" targetallcharacters="true" fadeouttime="20"/>
  <Order identifier="loaditems" category="maintenance" options="batterycells,oxygentanks,turretammo"
    targetitems="cellrecharger;tankrefiller;turretammosource"/>
  <Order identifier="refuelitems" targetitems="refuelableitem"/>
  <Order identifier="cleanupitems" category="maintenance"/>
  <Order identifier="deconstructitems" category="maintenance"/>
  <Order identifier="gardening" category="maintenance" targetitemtype="Planter"/>
  <Order identifier="inspectnoises" hidden="true"/>
  <Order identifier="findthieves" hidden="true"/>
  <Order identifier="escapehandcuffs" hidden="true"/>
  <Order identifier="exploreoutside" hidden="true"/>
  <Order identifier="operatereactor" category="operate" mustsettarget="true" targetitemtype="Reactor" options="powerup,shutdown"/>
  <Order identifier="fightintruders" category="emergency"/>
  <Order identifier="assaultenemy" category="emergency"/>
</Orders>"#;

const JOBS: &str = r#"<Jobs>
  <Job identifier="mechanic"><Skills><Skill identifier="mechanical" level="50" primary="true"/></Skills></Job>
  <Job identifier="gunner"><Skills><Skill identifier="weapons" level="90" primary="true"/></Skills></Job>
  <Job identifier="medicaldoctor"><Skills><Skill identifier="medical" level="80" primary="true"/></Skills>
    <AutonomousObjectives><Objective identifier="rescue"/></AutonomousObjectives></Job>
  <Job identifier="watchman"><Skills><Skill identifier="weapons" level="50" primary="true"/></Skills>
    <AutonomousObjectives><Objective identifier="inspectnoises"/></AutonomousObjectives></Job>
  <Job identifier="engineer"><Skills><Skill identifier="electrical" level="80" primary="true"/></Skills></Job>
  <Job identifier="porter"><Skills><Skill identifier="mechanical" level="50" primary="true"/></Skills>
    <AutonomousObjectives><Objective identifier="cleanupitems" ignoreatoutpost="true"/></AutonomousObjectives></Job>
  <Job identifier="convict"><Skills><Skill identifier="weapons" level="10" primary="true"/></Skills>
    <AutonomousObjectives><Objective identifier="escapehandcuffs"/></AutonomousObjectives></Job>
  <Job identifier="guard"><Skills><Skill identifier="weapons" level="50" primary="true"/></Skills></Job>
</Jobs>"#;

/// The items.
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="cabinet" tags="container" health="100"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="8" canbeselected="true"/></Item>
  <Item identifier="periscope" tags="periscope" isshootable="true" disableitemusagewhenselected="true">
    <Sprite texture="p.png" sourcerect="0,0,32,90"/>
    <Controller canbeselected="true" UserPos="0,0"/>
    <ConnectionPanel><output name="position_out"/><output name="trigger_out"/></ConnectionPanel></Item>
  <Item identifier="turret" tags="turret" linkable="true" health="100" focusonselected="true" offsetonselected="700"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret canbeselected="false" characterusable="false" barrelpos="50,50" rotationlimits="180,360"
      powerconsumption="100" reload="0.5" launchimpulse="40"
      springstiffnesslowskill="50" springstiffnesshighskill="50" springdampinglowskill="10" springdampinghighskill="10">
      <RequiredSkill identifier="weapons" level="50"/></Turret>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="loader" tags="turretammosource" linkable="true" health="100"><Sprite texture="l.png" sourcerect="0,0,60,60"/>
    <ItemContainer capacity="2" maxstacksize="1" canbeselected="true"><Containable items="shell"/></ItemContainer></Item>
  <Item identifier="finershell" tags="shell,smallitem" health="100" botpriority="2"><Sprite texture="s.png" sourcerect="0,0,20,8"/>
    <Body width="20" height="8" density="15"/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <Projectile><Attack><Affliction identifier="internaldamage" strength="40"/></Attack></Projectile></Item>
  <Item identifier="shell" tags="shell,smallitem" health="100"><Sprite texture="s.png" sourcerect="0,0,20,8"/>
    <Body width="20" height="8" density="15"/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <Projectile><Attack><Affliction identifier="internaldamage" strength="30"/></Attack></Projectile></Item>
  <Item identifier="capacitor" tags="battery" health="100"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <PowerContainer capacity="100" maxoutput="100000" maxrechargespeed="100" rechargespeed="50" charge="100" canbeselected="true"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="bandage" tags="medical,smallitem" health="100" useinhealthinterface="true">
    <Sprite texture="m.png" sourcerect="0,0,16,16"/>
    <PreferredContainer primary="medcabinet"/>
    <Body width="16" height="16" density="15"/>
    <SuitableTreatment identifier="internaldamage" suitability="30"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" range="100" reload="1" hitonlycharacters="true">
      <StatusEffect type="OnUse" target="This" Condition="-100"/>
      <StatusEffect type="OnUse" target="UseTarget"><ReduceAffliction identifier="internaldamage" strength="25"/></StatusEffect>
      <StatusEffect type="OnBroken" target="This"><Remove/></StatusEffect>
    </MeleeWeapon></Item>
  <Item identifier="medcabinet" tags="container,medcabinet" health="100"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="8" canbeselected="true"/></Item>
  <Item identifier="wrench" tags="tool,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <PreferredContainer primary="cabinet"/>
    <Deconstruct time="5"><Item identifier="scrap"/></Deconstruct>
    <Body width="20" height="20" density="15"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="scrap" tags="smallitem"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="beam" tags="tool" health="100"><Sprite texture="g.png" sourcerect="0,0,60,20"/>
    <PreferredContainer primary="cabinet"/>
    <Body width="60" height="20" density="15"/>
    <Holdable slots="RightHand+LeftHand"/></Item>
  <Item identifier="deconstructor" tags="deconstructor" linkable="true" health="100"><Sprite texture="d.png" sourcerect="0,0,100,100"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="1" canbeselected="true"/><ItemContainer capacity="5" canbeselected="true"/></Item>
  <Item identifier="popgun" tags="weapon,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="5"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5" controlpose="true"/>
    <RangedWeapon barrelpos="29,11" reload="0.3" spread="0" unskilledspread="0" combatpriority="60">
      <RequiredItems items="pellet" type="Contained"/></RangedWeapon>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true"><Containable items="pellet"/></ItemContainer></Item>
  <Item identifier="pellet" tags="smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="10" height="10" density="25"/><Pickable slots="Any"/>
    <Projectile launchimpulse="10"><Attack><Affliction identifier="internaldamage" strength="10"/></Attack></Projectile></Item>
  <Item identifier="club" tags="weapon,smallitem,provocativetohumanai" health="100"><Sprite texture="g.png" sourcerect="0,0,60,12"/>
    <AiTarget maxsoundrange="5000"/>
    <Body width="60" height="12" density="10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="40,5" range="100" reload="0.5" combatpriority="20">
      <Attack><Affliction identifier="internaldamage" strength="10"/></Attack></MeleeWeapon></Item>
  <Item identifier="stunstick" tags="weapon,smallitem,stunner" health="100"><Sprite texture="g.png" sourcerect="0,0,60,12"/>
    <Body width="60" height="12" density="10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" range="100" combatpriority="90"/></Item>
  <Item identifier="suit" tags="deepdiving,diving" health="100"><Sprite texture="g.png" sourcerect="0,0,40,80"/>
    <Body width="40" height="80" density="15"/>
    <Wearable slots="OuterClothes"><StatusEffect type="OnWearing" target="Character" PressureProtection="10000" setvalue="true"/></Wearable>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true"><Containable items="oxygensource,weldingfuel"/></ItemContainer></Item>
  <Item identifier="mask" tags="lightdiving,diving" health="100"><Sprite texture="g.png" sourcerect="0,0,30,30"/>
    <Body width="30" height="30" density="15"/><Wearable slots="Head"/>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true"><Containable items="oxygensource"/></ItemContainer></Item>
  <Item identifier="tank" tags="oxygensource,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,30"/>
    <Body width="16" height="30" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="fueltank" tags="weldingfuel,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,30"/>
    <Body width="16" height="30" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="cap" tags="helmet,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,16"/>
    <Body width="16" height="16" density="15"/><Wearable slots="Head,Any"/></Item>
  <Item identifier="scooter" tags="scooter" health="100"><Sprite texture="g.png" sourcerect="0,0,60,30"/>
    <Body width="60" height="30" density="10"/>
    <Holdable slots="RightHand+LeftHand,Any" controlpose="true"/>
    <Propulsion force="80" usablein="water"/>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true"><Containable items="mobilebattery"/></ItemContainer></Item>
  <Item identifier="cell" tags="mobilebattery,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,16"/>
    <Body width="16" height="16" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="tube" tags="boardinglauncher" linkable="true" health="100"><Sprite texture="t.png" sourcerect="0,0,80,80"/>
    <Turret barrelpos="40,80" rotationlimits="90,90" powerconsumption="0" reload="1" airange="500"
      canbeselected="false" characterusable="false" linkable="true"/></Item>
  <Item identifier="cradle" linkable="true" health="100"><Sprite texture="l.png" sourcerect="0,0,100,120"/>
    <ItemContainer capacity="1" maxstacksize="1" canbeselected="true"><Containable items="boardingammo"/></ItemContainer></Item>
  <Item identifier="pod" tags="boardingammo" health="100" allowdeselectwhenidling="false"><Sprite texture="p.png" sourcerect="0,0,200,100"/>
    <Body width="200" height="100" density="30"/>
    <Holdable slots="RightHand+LeftHand" aimable="false"/>
    <Projectile characterusable="false" launchimpulse="30" maxtargetstohit="3">
      <Attack structuredamage="100000"/>
      <StatusEffect type="OnActive" target="This" OnlyInside="true" Condition="0" setvalue="true" delay="0.1"/>
      <StatusEffect type="OnBroken" target="This"><Remove/></StatusEffect></Projectile>
    <Controller canbeselected="true" selectkey="Use" userpos="0,0" forceusertostayattached="true" selectingkickscharacterout="true"
      allowselectingwhenselectedbybot="false" allowselectingwhenselectedbyother="false">
      <StatusEffect type="OnActive" targettype="Character" pressureprotection="6500" setvalue="true"/></Controller></Item>
  <Item identifier="helm" tags="navterminal" health="100"><Sprite texture="h.png" sourcerect="0,0,100,100"/>
    <Steering canbeselected="true" powerconsumption="0" minvoltage="0"/><Sonar powerconsumption="0" minvoltage="0"/></Item>
  <Item identifier="pile" tags="reactor" health="100"><Sprite texture="r.png" sourcerect="0,0,100,100"/>
    <Reactor canbeselected="true"><RequiredSkill identifier="electrical" level="50"/></Reactor>
    <ConnectionPanel><RequiredSkill identifier="electrical" level="95"/><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="core" tags="reactor" health="100"><Sprite texture="r.png" sourcerect="0,0,100,100"/>
    <Reactor canbeselected="true"><RequiredSkill identifier="electrical" level="50"/></Reactor>
    <ItemContainer capacity="2" maxstacksize="1" canbeselected="true"><Containable items="reactorfuel"/></ItemContainer>
    <ConnectionPanel><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="rod" tags="reactorfuel,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,30"/>
    <Body width="16" height="30" density="15"/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="poorrod" tags="reactorfuel,smallitem" health="100" botpriority="0.5"><Sprite texture="g.png" sourcerect="0,0,16,30"/>
    <Body width="16" height="30" density="15"/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="pda" tags="smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,16,16"/>
    <Body width="16" height="16" density="15"/><Holdable slots="Any,RightHand,LeftHand"/>
    <RemoteController target="reactor" onlyinownsub="true" drawhudwhenequipped="true"/></Item>
  <Item identifier="hatchmark" tags="airlock"><Sprite texture="g.png" sourcerect="0,0,20,20"/></Item>
  <Item identifier="pot" tags="planter" scale="0.5" health="100"><Sprite texture="g.png" sourcerect="0,0,100,80"/>
    <Body width="100" height="80" density="25"/>
    <Holdable slots="RightHand+LeftHand" attachable="true" attachedbydefault="true" pickingtime="1"/>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true" drawinventory="false"><Containable items="seed"/></ItemContainer>
    <Planter canbeselected="true" canbepicked="true" pickingtime="1">
      <PlantSlot slot="0" offset="0,32" size="1"/><SuitableSeed items="seed"/></Planter>
    <ConnectionPanel><output name="water_%"/><output name="health_%"/></ConnectionPanel></Item>
  <Item identifier="beanseed" tags="seed,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body radius="8" density="10"/><Holdable slots="Any,RightHand,LeftHand"/>
    <Growable grownplantname="entityname.bean" growthspeed="0.5" maximumvines="8" productinterval="1"
      productspawnchance="0.5" seedspawnchance="0" healthpervine="10" toodrythreshold="0.1" overwaterthreshold="0.9"
      drynessdamage="5" underfertilizedthreshold="0.1" overfertilizedthreshold="0.9" underfertilizeddamage="5"
      waterusedpervine="0.001" fertilizerusedpervine="0.0005" flowerquantity="2" leafprobability="1">
      <ProducedItem identifier="bean" probabilityatmincondition="1" fertilizerconsumedperfruiting="0.1"/>
      <VineSprites><FlowerSprite texture="g.png" sourcerect="0,0,8,8"/><LeafSprite texture="g.png" sourcerect="0,0,8,8"/></VineSprites></Growable></Item>
  <Item identifier="treeseed" variantof="beanseed"><Growable minimumplantersize="2"/></Item>
  <Item identifier="bean" tags="smallitem"><Sprite texture="g.png" sourcerect="0,0,10,10"/>
    <Body radius="5" density="10"/><Pickable slots="Any"/></Item>
  <Item identifier="can" tags="wateringcan,smallitem,tool" health="100"><Sprite texture="g.png" sourcerect="0,0,40,40"/>
    <Body width="40" height="40" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="60,20" aimable="true"/>
    <RepairTool wateramount="10" range="100" barrelpos="18,0" usablein="air"/></Item>
  <Item identifier="sack" tags="fertilizer,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,40,40"/>
    <Body width="40" height="40" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="60,20" aimable="true"/>
    <RepairTool fertilizeramount="10" range="100" barrelpos="18,0"/></Item>
  <Item identifier="splicer" tags="geneticdevice,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/><Wearable slots="Any,HealthInterface"/>
    <ItemContainer capacity="2" maxstacksize="1" autoinject="true" autoinjectthreshold="Infinity" allowswappingcontaineditems="false">
      <Containable items="gene"/></ItemContainer></Item>
  <Item identifier="fishgene" tags="gene,smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Deconstruct time="1" requireddeconstructor="lab"><Item identifier="fishgene" requiredotheritem="gene"/></Deconstruct>
    <GeneticMaterial nameidentifier="character.fish" effect="gills" settaintedondeath="true" canbeuntainted="true"
      conditionincreaseonlowqualitycombine="4" conditionincreaseonhighqualitycombine="20" tooltipvaluemin="10" tooltipvaluemax="50">
      <RequiredSkill identifier="medical" level="30"/>
      <StatusEffect type="OnSevered" target="Character"><Affliction identifier="organdamage" amount="10"/></StatusEffect></GeneticMaterial>
    <Body width="20" height="20" density="15"/><Holdable slots="Any"/>
    <ItemContainer capacity="1" canbeselected="false" hideitems="true" allowaccess="false"><Containable items="gene"/></ItemContainer></Item>
  <Item identifier="crabgene" variantof="fishgene"><Deconstruct><Item identifier="crabgene"/></Deconstruct>
    <GeneticMaterial nameidentifier="character.crab" effect="scales"/></Item>
  <Item identifier="slime" tags="smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Deconstruct time="1" chooserandom="true" amount="1" requireddeconstructor="lab">
      <Item identifier="fishgene" requiredotheritem="reagent" outconditionmin="0.2" outconditionmax="0.4"/></Deconstruct>
    <Body width="20" height="20" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="reagent" tags="smallitem" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Deconstruct time="1"><Item identifier="scrap"/></Deconstruct>
    <Body width="20" height="20" density="15"/><Pickable slots="Any"/></Item>
  <Item identifier="lab" tags="lab" health="100"><Sprite texture="d.png" sourcerect="0,0,100,100"/>
    <Deconstructor canbeselected="true" powerconsumption="0" deconstructitemssimultaneously="true"/>
    <ItemContainer capacity="2" maxstacksize="1" canbeselected="true"/><ItemContainer capacity="3" maxstacksize="1" canbeselected="true"/></Item>
  <Item identifier="cuffs" tags="smallitem,handlocker" health="100"><Sprite texture="g.png" sourcerect="0,0,20,10"/>
    <Body width="20" height="10" density="15"/>
    <Wearable slots="Any,RightHand+LeftHand"><sprite texture="g.png" limb="RightHand"/>
      <StatusEffect type="OnWearing" target="Character" lockhands="true" setvalue="true"/></Wearable></Item>
  <Item identifier="lamp" tags="lamp" health="100"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/>
    <Holdable slots="Any,RightHand,LeftHand" attachable="true" attachedbydefault="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="chair" tags="chair"><Sprite texture="g.png" sourcerect="0,0,60,90"/>
    <Controller canbeselected="true" issecondaryitem="true" UserPos="0,0"/></Item>
</Items>"#;

/// The structures and items.
pub fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let walls = leaked(
        r#"<prefabs><wall identifier="wall" body="true" castshadow="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
    );
    let file = |root, kind| PrefabFile {
        root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    let prefabs = MapPrefabs::build(&[
        file(walls, PrefabKind::Structure),
        file(leaked(ITEMS), PrefabKind::Item),
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// The crew's submarine: one room 2000 px wide, 400 px high, floor at −200,
/// with waypoints along it and `items` in it.
pub fn deck(items: &str) -> Simulation {
    let points: String = (0..19)
        .map(|i| {
            let mut links = String::new();
            if i > 0 {
                links += &format!(r#" linkedto0="{}""#, 799 + i);
            }
            if i < 18 {
                links += &format!(r#" linkedto1="{}""#, 801 + i);
            }
            let (id, x) = (800 + i, i * 100 - 900);
            format!(r#"<WayPoint ID="{id}" x="{x}" y="-142" spawn="Path"{links}/>"#)
        })
        .collect();
    let xml = format!(
        r#"<Submarine name="Deck" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-1016,232,2032,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-1016,200,16,400"/>
      <Structure ID="5" name="" identifier="wall" rect="1000,200,16,400"/>
      {points}{items}
    </Submarine>"#
    );
    submarine(&xml)
}

/// Two rooms with an open doorway between them at x = 0.
pub fn two_rooms(items: &str) -> Simulation {
    let points: String = (0..19)
        .map(|i| {
            let mut links = String::new();
            if i > 0 {
                links += &format!(r#" linkedto0="{}""#, 799 + i);
            }
            if i < 18 {
                links += &format!(r#" linkedto1="{}""#, 801 + i);
            }
            let gap = if i == 9 { r#" gap="9""# } else { "" };
            // The one in the doorway stands in the left room.
            let (id, x) = (800 + i, if i == 9 { -26 } else { i * 100 - 900 });
            format!(r#"<WayPoint ID="{id}" x="{x}" y="-142" spawn="Path"{gap}{links}/>"#)
        })
        .collect();
    let xml = format!(
        r#"<Submarine name="Rooms" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,988,400"/>
      <Hull ID="8" rect="12,200,988,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-1016,232,2032,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-1016,200,16,400"/>
      <Structure ID="5" name="" identifier="wall" rect="1000,200,16,400"/>
      <Structure ID="6" name="" identifier="wall" rect="-12,200,24,192"/>
      <Gap ID="9" rect="-12,8,24,208" horizontal="true"/>
      {points}{items}
    </Submarine>"#
    );
    submarine(&xml)
}

/// Three rooms in a row, 600 px wide each, with open doorways: from −900
/// to 900.
pub fn three_rooms(items: &str) -> Simulation {
    let points: String = (0..17)
        .map(|i| {
            let mut links = String::new();
            if i > 0 {
                links += &format!(r#" linkedto0="{}""#, 799 + i);
            }
            if i < 16 {
                links += &format!(r#" linkedto1="{}""#, 801 + i);
            }
            let (x, gap) = match i {
                5 => (-326, r#" gap="21""#),
                11 => (326, r#" gap="22""#),
                i => (i * 100 - 800, ""),
            };
            let id = 800 + i;
            format!(r#"<WayPoint ID="{id}" x="{x}" y="-142" spawn="Path"{gap}{links}/>"#)
        })
        .collect();
    submarine(&format!(
        r#"<Submarine name="Three" gameversion="1.15.40.0">
      <Hull ID="1" rect="-900,200,588,400"/>
      <Hull ID="7" rect="-288,200,576,400"/>
      <Hull ID="8" rect="312,200,588,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-916,-200,1832,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-916,232,1832,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-916,200,16,400"/>
      <Structure ID="5" name="" identifier="wall" rect="900,200,16,400"/>
      <Structure ID="6" name="" identifier="wall" rect="-312,200,24,192"/>
      <Structure ID="9" name="" identifier="wall" rect="288,200,24,192"/>
      <Gap ID="21" rect="-312,8,24,208" horizontal="true"/>
      <Gap ID="22" rect="288,8,24,208" horizontal="true"/>
      {points}{items}
    </Submarine>"#
    ))
}

/// A submarine of the crew's team with jobs and orders.
pub fn submarine(xml: &str) -> Simulation {
    submarines(&[(xml, [0.0; 2])])
}

/// Several submarines, each with its place in the world.
pub fn submarines(list: &[(&str, [f32; 2])]) -> Simulation {
    let prefabs = map_prefabs();
    let mut world = World::new();
    for (xml, at) in list {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, *at)
            .expect("loads");
    }
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .team = Team::Team1;
    let content = CrewContent::build(
        &[JobsFile {
            root: leaked(JOBS),
            package: 0,
        }],
        &[],
        &[],
    );
    sim.set_crew_content(Arc::new(content), false, false);
    let mut p = OrderPrefabs::default();
    p.add_file(leaked(ORDERS));
    sim.set_order_prefabs(Arc::new(p));
    sim
}

/// A human of the crew's team; not a member of the crew.
pub fn human(sim: &mut Simulation, chars: &CharacterPrefabs, job: &str, x: f32) -> EntityId {
    let job = sim.crew_content().jobs.get(job).cloned().expect("job");
    let mut info = sim.create_info(chars, "Human", Some((job, 0)), "Bo");
    info.team = Team::Team1;
    sim.spawn_with_info(chars, info, [x, -100.0])
        .expect("spawn")
}

/// A bot of the crew.
pub fn bot(sim: &mut Simulation, chars: &CharacterPrefabs, job: &str, x: f32) -> EntityId {
    let id = human(sim, chars, job, x);
    assert!(sim.add_to_crew(id));
    id
}

/// Runs `n` ticks.
pub fn ticks(sim: &mut Simulation, n: u32) {
    for _ in 0..n {
        sim.tick();
    }
}

/// Runs until `f` holds, `n` ticks at most; whether it did.
pub fn until(sim: &mut Simulation, n: u32, mut f: impl FnMut(&mut Simulation) -> bool) -> bool {
    (0..n).any(|_| {
        sim.tick();
        f(sim)
    })
}

/// Gives an order, with an option and a target.
pub fn order(
    sim: &mut Simulation,
    who: EntityId,
    id: &str,
    option: &str,
    target: Option<EntityId>,
) {
    let prefab = sim.order_prefabs().get(id).cloned().expect("order");
    let mut o = Order::new(prefab);
    o.option = option.to_owned();
    o.target = target.map_or(OrderTarget::None, OrderTarget::Entity);
    assert!(sim.set_character_order(who, o, true));
}

/// The entity of an id.
pub fn entity(sim: &Simulation, id: EntityId) -> Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

/// The first item of a kind.
pub fn item(sim: &Simulation, identifier: &str) -> EntityId {
    let kind = sim.prefab_index(identifier).expect("prefab");
    let world = sim.world();
    let e = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .find(|&e| world.get::<ItemRef>(e).is_some_and(|r| r.prefab == kind))
        .expect("item");
    world.get::<GameId>(e).expect("id").0
}

/// The item's condition.
pub fn condition(sim: &Simulation, id: EntityId) -> Option<f32> {
    let e = sim.world().resource::<EntityIndex>().get(id)?;
    sim.world().get::<ItemCondition>(e).map(|c| c.value)
}

/// Wounds a character.
pub fn wound(sim: &mut Simulation, who: EntityId, kind: &str, strength: f32) {
    let prefab = sim
        .affliction_prefabs()
        .and_then(|r| r.index(kind))
        .expect("affliction");
    sim.damage_character(
        who,
        DamageTarget::Limb(0),
        &[AttackAffliction::new(prefab, strength)],
        0.0,
        1.0,
        None,
    );
}

/// The lines bots queued since the last call.
pub fn lines(sim: &mut Simulation) -> Vec<String> {
    sim.take_ai_lines()
        .into_iter()
        .map(|l| l.identifier)
        .collect()
}
