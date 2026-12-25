// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A hand-written human and a leech that bites and hangs on to things.

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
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
        let files = self.0.iter().map(|(p, _)| PathBuf::from(p));
        files.filter(|p| p.parent() == Some(dir)).collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let file = self.0.iter().find(|(p, _)| Path::new(p) == path);
        let (_, text) = file.ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const LEECH: &str = r#"<Character SpeciesName="Leech" humanoid="false">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <ai combatstrength="100"><target tag="human" state="Attack" priority="80" reactdistance="1000" attackdistance="600"/>
    <latchonto attachtowalls="true" attachtosub="true" attachtocharacters="true"/></ai>
</Character>"#;

const LEECH_RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso" spritesheetorientation="90">
  <collider radius="25" height="60"/>
  <limb id="0" type="Torso" radius="20" density="10"/>
  <limb id="1" type="Head" radius="16" density="10">
    <attack context="Any" targettype="Character" range="120" damagerange="100" duration="0.25" cooldown="2" afterattack="FallBack">
      <Affliction identifier="internaldamage" strength="10"/>
    </attack>
  </limb>
  <joint limb1="0" limb2="1" limb1anchor="20,0" limb2anchor="-14,0" lowerlimit="-30" upperlimit="30"/>
</Ragdoll>"#;

const SWIM: &str = r#"<Swim animationtype="KIND" movementspeed="3" steertorque="20" waveamplitude="10"
  wavelength="60" torsotorque="50" headtorque="30" tailtorque="40" headangle="90" torsoangle="90"
  tailangle="90" flip="false" mirror="false"/>"#;

const HUMAN: &str = r#"<Character SpeciesName="Human" humanoid="true" visibility="150" noise="150">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const HUMAN_RAGDOLL: &str = r#"<Ragdoll colliderheightfromfloor="70" impacttolerance="7.5" mainlimb="Torso">
  <collider radius="15" height="55"/>
  <limb id="0" type="Torso" radius="12" height="40"/>
  <limb id="1" type="Head" radius="10"/>
  <joint limb1="0" limb2="1" limb1anchor="0,32" limb2anchor="0,-10" lowerlimit="-30" upperlimit="60"/>
</Ragdoll>"#;

const HUMAN_SWIM: &str = r#"<HumanSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" headangle="20" torsoangle="0" headtorque="10" torsotorque="40"/>"#;

const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

pub fn characters() -> CharacterPrefabs {
    let species = [("Leech", LEECH), ("Human", HUMAN)];
    let mut files: Vec<(String, String)> = Vec::new();
    let mut add = |name: &str, path: &str, text: &str| {
        let path = format!("/Content/Characters/{name}/{path}");
        files.push((path, text.to_owned()));
    };
    for (name, text) in species {
        add(name, &format!("{name}.xml"), text);
    }
    add("Leech", "Ragdolls/LeechDefaultRagdoll.xml", LEECH_RAGDOLL);
    for kind in ["SwimSlow", "SwimFast"] {
        let path = format!("Animations/Leech{kind}.xml");
        add("Leech", &path, &SWIM.replace("KIND", kind));
    }
    add("Human", "Ragdolls/HumanDefaultRagdoll.xml", HUMAN_RAGDOLL);
    add("Human", "Animations/HumanSwimSlow.xml", HUMAN_SWIM);
    let list = species.map(|(name, text)| {
        let path = format!("/Content/Characters/{name}/{name}.xml");
        let root: &'static Document =
            Box::leak(Box::new(Document::parse(text).expect("character")));
        CharacterFile {
            root: &root.root,
            priority: 0,
            package: "Test",
            file: path.trim_start_matches('/').to_owned(),
            path: PathBuf::from(path),
            vanilla: true,
        }
    });
    let afflictions: &'static Document =
        Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
    let afflictions = AfflictionPrefabs::build(&[AfflictionFile {
        root: &afflictions.root,
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    let prefabs = CharacterPrefabs::build_with_afflictions(&list, &MemFs(files), afflictions);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}
