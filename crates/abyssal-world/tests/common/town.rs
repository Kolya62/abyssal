// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A town with a personnel manager, for tests of the services.

use std::sync::Arc;

use abyssal_content::jobs::names::{NameTable, SpeciesNames};
use abyssal_content::outposts::OutpostContent;
use abyssal_formats::save::session::MetaValue;
use abyssal_world::map::{Location, MapContent, MapContentFiles};
use abyssal_world::round::RoundContent;
use abyssal_world::session::GameSession;
use abyssal_xml::Document;

use super::{characters_with, content_with, session};

const HUMAN: &str = r#"<Character SpeciesName="human" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const TYPES: &str = r#"<locationtypes>
  <Town hasoutpost="true" nameidentifiers="generic">
    <Hireable identifier="mechanic" commonness="1" AlwaysAvailableIfMissingFromCrew="true"/>
  </Town>
  <Village hasoutpost="true" nameidentifiers="generic"/>
  <Ending hasoutpost="false" nameidentifiers="generic">
    <AreaSettings biome="testend" commonness="1"/>
  </Ending>
</locationtypes>"#;

const LEVELS: &str = r#"<LevelGenerationParameters>
  <Biomes><Biome identifier="testbiome"/><Biome identifier="testend" endbiome="true"/></Biomes>
</LevelGenerationParameters>"#;

const FACTIONS: &str = r#"<Factions>
  <Faction identifier="alpha">
    <Hireable npcsetidentifier="set" npcidentifier="guard" minreputation="20"/>
    <Hireable from="set" identifier="veteran" minreputation="50"/>
    <Hireable from="set" identifier="nobody"/>
  </Faction>
</Factions>"#;

const NPCS: &str = r#"<NPCSets><NPCSet identifier="set">
  <npc identifier="guard" job="mechanic" basesalary="100" experiencepoints="500">
    <itemset commonness="1"><item identifier="cap" equip="true"/><item identifier="idcard" equip="true" tags="id_guard"/></itemset>
  </npc>
  <npc identifier="veteran" job="mechanic"/>
</NPCSet></NPCSets>"#;

const NAMES: &str = r#"<names format="[firstname] [lastname]">
  <firstname value="Ada"/><firstname value="Eve"/><firstname value="Kim"/>
  <lastname value="One"/><lastname value="Two"/><lastname value="Three"/>
</names>"#;

/// A place with people for hire, of its own and of a faction.
pub fn town() -> RoundContent {
    let mut c = content_with(characters_with("human", HUMAN));
    let doc = |t: &str| Document::parse(t).unwrap().root;
    let (types, factions, levels) = (doc(TYPES), doc(FACTIONS), doc(LEVELS));
    c.map = Arc::new(MapContent::build(&MapContentFiles {
        location_types: vec![&types],
        factions: vec![&factions],
        level_params: vec![&levels],
        ..MapContentFiles::default()
    }));
    let mut outposts = OutpostContent::default();
    outposts.npc_sets.add_file(&doc(NPCS));
    c.outposts = Arc::new(outposts);
    let crew = Arc::make_mut(&mut c.crew);
    crew.names.insert(
        "human".to_owned(),
        SpeciesNames::Table(NameTable::read(&doc(NAMES))),
    );
    c
}

/// A folder for the saves of a test.
pub struct Folder(pub std::path::PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let d =
            std::env::temp_dir().join(format!("abyssal-services-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A campaign there with this much money and the crew Ann and Bo.
pub fn visit(dir: &Folder, money: i32) -> GameSession {
    let mut s = session();
    s.save_path = dir.0.join("Town.save");
    s.load_path = s.save_path.clone();
    let mut l = Location::new("Town", [0.0, 0.0]);
    l.faction = Some("alpha".to_owned());
    s.map.locations = vec![l, Location::new("Village", [50.0, 0.0])];
    let c = s.campaign_mut().unwrap();
    c.wallet.set_balance(money);
    c.metadata
        .set("reputation.faction.alpha", MetaValue::Float(19.5));
    for r in &mut c.crew.characters {
        r.species_name = "human".to_owned();
    }
    s
}
