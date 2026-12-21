// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console's `explosion` (`debug-console.md` §10.4, §16 item 10b): a
//! code-built explosion gives a character in range only `internaldamage`,
//! not divided by the limb count (`attacks-and-explosions.md` §7).

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::weapons::{ExplosionDef, code_built_explosion};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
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
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Affliction identifier="explosiondamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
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

const FLOOR: f32 = -200.0;

fn build() -> Simulation {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let items: &'static Document = Box::leak(Box::new(Document::parse("<Items/>").expect("items")));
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
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
        </Submarine>"#;
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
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

#[test]
fn console_explosion_xml_has_one_undivided_internal_damage() {
    let doc = Document::parse(&code_built_explosion(
        500.0, 10.0, 50.0, 20.0, 100.0, 0.0, 50.0,
    ))
    .expect("xml");
    let mut errors = Vec::new();
    let def = ExplosionDef::parse(&doc.root, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    let a = &def.attack.afflictions;
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].identifier, "internaldamage");
    assert_eq!((a[0].strength, a[0].probability), (50.0, 1.0));
    assert!(!a[0].divide_by_limb_count);
    assert_eq!(def.attack.level_wall_damage, Some(20.0));
    assert_eq!(def.attack.sever_limbs_probability, 1.0);
    assert!(!def.flash && !def.play_tinnitus && !def.apply_fire_effects);
    // No affliction at all for damage ≤ 0.
    let doc = Document::parse(&code_built_explosion(
        500.0, 10.0, 0.0, 20.0, 100.0, 0.0, 50.0,
    ))
    .expect("xml");
    let def = ExplosionDef::parse(&doc.root, &mut errors);
    assert!(def.attack.afflictions.is_empty());
}

#[test]
fn console_explosion_hurts_every_limb_with_internal_damage_only() {
    let chars = characters();
    let mut sim = build();
    let ch = sim
        .spawn_character(&chars, "Walker", [0.0, FLOOR + 115.0])
        .expect("spawn");
    for _ in 0..60 {
        sim.tick();
    }
    let damage = 50.0;
    let xml = code_built_explosion(500.0, 0.0, damage, 0.0, 0.0, 0.0, 0.0);
    assert!(sim.explode_at(&xml, [0.0, FLOOR + 60.0], None));
    let internal = affliction(&sim, ch, "internaldamage");
    // Every limb in range gets damage × its distance factor: far more in
    // total than the undivided strength a divided affliction would give.
    assert!(internal > 3.0 * damage, "internal damage {internal}");
    for other in ["explosiondamage", "bleeding", "burn", "stun"] {
        assert_eq!(affliction(&sim, ch, other), 0.0, "{other}");
    }
}
