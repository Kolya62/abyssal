// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hand-written test content for the campaign map (campaign-map.md §15.1):
//! a small map with three zones, three biomes (one end biome with two end
//! locations), six location types, three factions, level parameter sets
//! per type and biome, and English texts.

use abyssal_xml::Document;

use super::content::{MapContent, MapContentFiles};
use super::names::SimpleTexts;

pub const PARAMS: &str = r#"<MapGenerationParameters DifficultyZones="3" GateCount="1,1,1" Width="1200"
  Height="300" VoronoiSiteInterval="200,100" VoronoiSiteVariance="0,0" MinLocationDistance="20"
  MinConnectionDistance="10" SmallLevelConnectionLength="100" LargeLevelConnectionLength="500">
  <RadiationParams startingradiation="-100" criticalradiationthreshold="4"/>
</MapGenerationParameters>"#;

pub const TYPES: &str = r#"<locationtypes>
  <None hasoutpost="false" nameidentifiers="generic" BiomeGate="Deny">
    <AreaSettings zone="1" commonness="1"/>
    <AreaSettings zone="2" commonness="2"/>
    <AreaSettings zone="3" commonness="0"/>
  </None>
  <Outpost nameidentifiers="generic" BiomeGate="Allow" beaconstationchance="0.5">
    <AreaSettings zone="1" commonness="1.5"/>
    <AreaSettings zone="2" commonness="1"/>
    <ChangeTo type="City"><Modifier RequiredLocations="City"/></ChangeTo>
    <ChangeTo type="None"/>
  </Outpost>
  <City nameidentifiers="city" BiomeGate="Allow">
    <AreaSettings zone="1" count="1" commonness="0"/>
    <AreaSettings zone="2" commonness="0.5"/>
  </City>
  <Capital ForceLocationName="locationname.capital" faction="alpha" BiomeGate="Allow">
    <AreaSettings zone="2" count="1" desiredposition="0.5"/>
  </Capital>
  <Abandoned outpostteam="None" nameidentifiers="generic" BiomeGate="Deny" missiontags="abandonedoutpost">
    <AreaSettings zone="2" commonness="0.5"/>
  </Abandoned>
  <EndLocation ForceLocationName="endname" BiomeGate="Deny">
    <AreaSettings zone="3" commonness="1"/>
  </EndLocation>
</locationtypes>"#;

pub const LEVELS: &str = r#"<LevelGenerationParameters>
  <Biomes>
    <Biome identifier="shallows" AllowedZones="1" mindifficulty="0" maxdifficulty="30"/>
    <Biome identifier="deeps" oldidentifier="thedeep" AllowedZones="2" mindifficulty="30" maxdifficulty="60"/>
    <Biome identifier="abyssend" AllowedZones="3" endbiome="true" endbiomelocationcount="2"/>
  </Biomes>
  <ShallowsA identifier="shallowsa" biomes="shallows" minwidth="10000" maxwidth="20000" height="8000" initialdepthmin="1000" initialdepthmax="3000"/>
  <ShallowsB identifier="shallowsb" biomes="shallows" commonness="50" minwidth="12000" maxwidth="22000"/>
  <ShallowsOutpost identifier="shallowsoutpost" type="Outpost" biomes="shallows" minwidth="6000" maxwidth="9000" height="6000" initialdepthmin="500" initialdepthmax="1500"/>
  <DeepsA identifier="deepsa" biomes="deeps" minwidth="20000" maxwidth="40000"/>
  <DeepsB identifier="deepsb" biomes="deeps" minwidth="30000" maxwidth="50000" maxleveldifficulty="40"/>
  <DeepsTransition identifier="deepstransition" biomes="deeps" transitionfrompreviousbiome="true" commonness="10"/>
  <DeepsOutpost identifier="deepsoutpost" type="Outpost" biomes="deeps"/>
  <EndA identifier="enda" biomes="abyssend"/>
  <EndOutpost identifier="endoutpost" type="Outpost" biomes="abyssend" minwidth="60000" maxwidth="60000"/>
  <AnyOutpost identifier="anyoutpost" type="Outpost" biomes="any" commonness="0"/>
  <PvP identifier="pvpset" biomes="shallows" ispvplevel="true"/>
</LevelGenerationParameters>"#;

pub const FACTIONS: &str = r#"<Factions>
  <Faction identifier="alpha" controlledoutpostpercentage="60" startoutpost="true"/>
  <Faction identifier="beta" controlledoutpostpercentage="40"/>
  <Faction identifier="gamma" secondarycontrolledoutpostpercentage="50"/>
</Factions>"#;

pub const OUTPOSTS: &str = r#"<OutpostGenerationParameters>
  <OutpostConfig identifier="endoutpost1" ForceToEndLocationIndex="0"/>
  <OutpostConfig identifier="endoutpost2" ForceToEndLocationIndex="1"/>
</OutpostGenerationParameters>"#;

fn parse(xml: &str) -> Document {
    Document::parse(xml).expect("fixture parses")
}

/// The fixture content.
pub fn content() -> MapContent {
    let docs = [
        parse(PARAMS),
        parse(TYPES),
        parse(LEVELS),
        parse(FACTIONS),
        parse(OUTPOSTS),
    ];
    MapContent::build(&MapContentFiles {
        map_params: vec![&docs[0].root],
        location_types: vec![&docs[1].root],
        level_params: vec![&docs[2].root],
        cave_params: Vec::new(),
        factions: vec![&docs[3].root],
        outpost_configs: vec![&docs[4].root],
    })
}

/// English texts: 12 generic names, 6 city names, formats for `Outpost`
/// (2) and `City` (1), and the forced names.
pub fn texts() -> SimpleTexts {
    let mut t = SimpleTexts::default();
    for i in 0..12 {
        t.add_english(&format!("LocationName.generic.{i}"), &format!("Generic{i}"));
    }
    for i in 0..6 {
        t.add_english(&format!("LocationName.city.{i}"), &format!("City{i}"));
    }
    t.add_english("LocationNameFormat.Outpost", "[name] Outpost");
    t.add_english("LocationNameFormat.Outpost", "Station [name]");
    t.add_english("LocationNameFormat.City", "[name] City");
    t.add_english("locationname.capital", "The Capital");
    t.add_english("endname", "The End");
    t
}

/// True if `a` is `b` advanced by `n` raw draws.
pub fn advanced_by(
    a: &abyssal_core::random::MtRandom,
    b: &abyssal_core::random::MtRandom,
    n: usize,
) -> bool {
    let mut b = b.clone();
    for _ in 0..n {
        b.raw();
    }
    let mut a = a.clone();
    (0..4).all(|_| a.raw() == b.raw())
}
