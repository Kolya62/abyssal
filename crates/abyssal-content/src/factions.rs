// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Faction prefabs (`Factions` content) and the reputation values the tab
//! menu shows: the campaign data contract of the Reputation tab.
//! Rules: docs/specs/tab-menu.md §7.1–§7.3, §12.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_xml::{Element, color, values};

use crate::prefab_files::{PrefabSource, Shape, active};

/// The level type an [`AutomaticMission`] takes place in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomaticMissionPlace {
    /// Inside a location.
    Outpost,
    /// Between two locations.
    LocationConnection,
}

/// A mission a faction creates by itself (`missions.md` §4.6).
#[derive(Debug, Clone, PartialEq)]
pub struct AutomaticMission {
    /// `missiontag`: prefabs with it are the candidates.
    pub tag: String,
    /// `leveltype`.
    pub place: AutomaticMissionPlace,
    /// `minreputation`, `maxreputation`.
    pub reputation: [f32; 2],
    /// `minprobability`, `maxprobability` (default: `probability`).
    pub probability: [f32; 2],
    /// `MaxDistanceFromFactionOutpost` (`None` = unlimited).
    pub max_from_faction_outpost: Option<i32>,
    /// `MaxDistanceFromCurrentLocation`: 0 = the level being entered.
    pub max_from_current: i32,
    /// `DisallowBetweenOtherFactionOutposts`.
    pub only_between_own_outposts: bool,
}

impl AutomaticMission {
    fn read(el: &Element, faction: &str, errors: &mut Vec<String>) -> Self {
        let mut bad = |name: &str, e: String| {
            errors.push(format!(
                "faction \"{faction}\": AutomaticMission {name}: {e}"
            ));
        };
        let mut f = |name: &str, default: f32| match el.attr(name) {
            None => default,
            Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
                bad(name, e.to_string());
                default
            }),
        };
        let reputation = [f("minreputation", 0.0), f("maxreputation", 0.0)];
        let probability = f("probability", 0.0);
        let probability = [
            f("minprobability", probability),
            f("maxprobability", probability),
        ];
        let mut i = |name: &str| {
            let v = el.attr(name)?;
            values::parse_i32(v)
                .map_err(|e| bad(name, e.to_string()))
                .ok()
        };
        let max_from_faction_outpost = i("maxdistancefromfactionoutpost");
        let max_from_current = i("maxdistancefromcurrentlocation").unwrap_or(0);
        if reputation[0] > reputation[1] {
            bad("minreputation", "larger than maxreputation".to_owned());
        }
        Self {
            tag: el.attr("missiontag").unwrap_or("").trim().to_owned(),
            place: match el.attr("leveltype").map(str::trim) {
                Some(v) if v.eq_ignore_ascii_case("outpost") => AutomaticMissionPlace::Outpost,
                _ => AutomaticMissionPlace::LocationConnection,
            },
            reputation,
            probability,
            max_from_faction_outpost,
            max_from_current,
            only_between_own_outposts: el
                .attr("disallowbetweenotherfactionoutposts")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
        }
    }
}

/// An NPC a faction offers for hire (`campaign-map.md` §9.3).
#[derive(Debug, Clone, PartialEq)]
pub struct HireableNpc {
    /// NPC set (`from`, else `npcsetidentifier`).
    pub npc_set: String,
    /// NPC (`identifier`, else `npcidentifier`).
    pub npc: String,
    /// `minreputation` (0).
    pub min_reputation: f32,
}

impl HireableNpc {
    fn read(el: &Element, faction: &str, errors: &mut Vec<String>) -> Self {
        let id = |names: [&str; 2]| {
            names
                .iter()
                .find_map(|n| el.attr(n))
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        Self {
            npc_set: id(["from", "npcsetidentifier"]),
            npc: id(["identifier", "npcidentifier"]),
            min_reputation: el.attr("minreputation").map_or(0.0, |v| {
                values::parse_f32(v).unwrap_or_else(|e| {
                    errors.push(format!(
                        "faction \"{faction}\": Hireable minreputation: {e}"
                    ));
                    0.0
                })
            }),
        }
    }
}

/// One `<Faction>` (§7.2).
#[derive(Debug, Clone, PartialEq)]
pub struct FactionPrefab {
    /// `identifier` as written.
    pub identifier: String,
    /// `menuorder` (0).
    pub menu_order: i32,
    /// `startoutpost` (false).
    pub start_outpost: bool,
    /// `minreputation` (−100).
    pub min_reputation: f32,
    /// `maxreputation` (100).
    pub max_reputation: f32,
    /// `initialreputation` (0).
    pub initial_reputation: f32,
    /// `reputationrecoverythreshold` (0).
    pub recovery_threshold: f32,
    /// `reputationrecoveryperworldstep` (0).
    pub recovery_per_world_step: f32,
    /// `controlledoutpostpercentage` (0).
    pub controlled_outpost_percentage: f32,
    /// `secondarycontrolledoutpostpercentage` (0).
    pub secondary_controlled_outpost_percentage: f32,
    /// `opposingfaction` (empty).
    pub opposing_faction: String,
    /// `<AutomaticMission>` children in order (`missions.md` §4.6).
    pub automatic_missions: Vec<AutomaticMission>,
    /// `<Hireable>` children in order (`campaign-map.md` §9.3).
    pub hireables: Vec<HireableNpc>,
    /// `name` attribute (else the text `faction.<id>`).
    pub name: Option<String>,
    /// `description` attribute (else `faction.<id>.description`).
    pub description: Option<String>,
    /// `shortdescription` attribute (else `faction.<id>.shortdescription`).
    pub short_description: Option<String>,
    /// `<icon>` sprite element.
    pub icon: Option<Element>,
    /// The icon's `color` (white by default).
    pub icon_color: [u8; 4],
    /// `<iconsmall>` sprite element.
    pub icon_small: Option<Element>,
    /// `<portrait>` (background portrait) sprite element.
    pub portrait: Option<Element>,
}

impl FactionPrefab {
    fn read(el: &Element, identifier: String, errors: &mut Vec<String>) -> Self {
        let mut f = |name: &str, default: f32| match el.attr(name) {
            None => default,
            Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
                errors.push(format!("faction \"{identifier}\": {name}: {e}"));
                default
            }),
        };
        let min_reputation = f("minreputation", -100.0);
        let max_reputation = f("maxreputation", 100.0);
        let initial_reputation = f("initialreputation", 0.0);
        let recovery_threshold = f("reputationrecoverythreshold", 0.0);
        let recovery_per_world_step = f("reputationrecoveryperworldstep", 0.0);
        let controlled_outpost_percentage = f("controlledoutpostpercentage", 0.0);
        let secondary_controlled_outpost_percentage =
            f("secondarycontrolledoutpostpercentage", 0.0);
        let menu_order = match el.attr("menuorder") {
            None => 0,
            Some(v) => values::parse_i32(v).unwrap_or_else(|e| {
                errors.push(format!("faction \"{identifier}\": menuorder: {e}"));
                0
            }),
        };
        let start_outpost = el
            .attr("startoutpost")
            .is_some_and(|v| values::parse_bool(v).unwrap_or(false));
        let automatic_missions = el
            .children_named("automaticmission")
            .map(|c| AutomaticMission::read(c, &identifier, errors))
            .collect();
        let hireables = el
            .children_named("hireable")
            .map(|c| HireableNpc::read(c, &identifier, errors))
            .collect();
        let text = |name: &str| el.attr(name).map(str::to_owned);
        let icon = el.child("icon").cloned();
        let icon_color = icon
            .as_ref()
            .and_then(|i| i.attr("color"))
            .map_or([255; 4], color::parse_color_or_white);
        Self {
            menu_order,
            start_outpost,
            min_reputation,
            max_reputation,
            initial_reputation,
            recovery_threshold,
            recovery_per_world_step,
            controlled_outpost_percentage,
            secondary_controlled_outpost_percentage,
            automatic_missions,
            hireables,
            opposing_faction: el.attr("opposingfaction").unwrap_or("").trim().to_owned(),
            name: text("name"),
            description: text("description"),
            short_description: text("shortdescription"),
            icon,
            icon_color,
            icon_small: el.child("iconsmall").cloned(),
            portrait: el.child("portrait").cloned(),
            identifier,
        }
    }

    /// The text key of the name (`faction.<id>`), used when the prefab has
    /// no `name` attribute; the original falls back to "Unnamed".
    pub fn name_key(&self) -> String {
        format!("faction.{}", self.identifier)
    }

    /// The text key of the description.
    pub fn description_key(&self) -> String {
        format!("faction.{}.description", self.identifier)
    }

    /// The text key of the short description.
    pub fn short_description_key(&self) -> String {
        format!("faction.{}.shortdescription", self.identifier)
    }

    /// The campaign metadata key holding the reputation value (§7.2).
    pub fn reputation_key(&self) -> String {
        format!("reputation.faction.{}", self.identifier)
    }

    /// The reputation value from a stored metadata value: the initial value
    /// when absent, never above the maximum (§7.2).
    pub fn reputation_value(&self, stored: Option<f32>) -> f32 {
        stored
            .unwrap_or(self.initial_reputation)
            .min(self.max_reputation)
    }

    /// The normalised reputation (value − min) / (max − min) (§7.2).
    pub fn normalized(&self, value: f32) -> f32 {
        let range = self.max_reputation - self.min_reputation;
        if range == 0.0 {
            return 0.0;
        }
        (value - self.min_reputation) / range
    }
}

/// The active faction prefabs in load order.
#[derive(Debug, Clone, Default)]
pub struct FactionPrefabs {
    /// Factions in prefab (load) order.
    pub factions: Vec<Arc<FactionPrefab>>,
    /// Content errors, with the package priority they belong to.
    pub errors: Vec<(usize, String)>,
}

impl FactionPrefabs {
    /// Builds the prefabs from `Factions` files (root `Factions`, a single
    /// `Faction`, `Override`, `Clear`; `content-packages.md` §5.2).
    pub fn build(files: &[PrefabSource<'_>]) -> Self {
        let mut out = Self::default();
        let shape = Shape {
            plural: &["factions"],
            prefab: "faction",
            id_attr: "identifier",
        };
        for c in active(files, shape, &mut out.errors) {
            let mut errors = Vec::new();
            let prefab = FactionPrefab::read(c.element, c.identifier, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (c.priority, e)));
            out.factions.push(Arc::new(prefab));
        }
        out
    }

    /// A faction by identifier (letter case ignored).
    pub fn get(&self, identifier: &str) -> Option<&Arc<FactionPrefab>> {
        self.factions
            .iter()
            .find(|f| f.identifier.eq_ignore_ascii_case(identifier))
    }
}

/// Builds the faction prefabs from the load reports.
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> FactionPrefabs {
    FactionPrefabs::build(&crate::prefab_files::sources(reports, "factions"))
}

/// One faction's reputation in a campaign.
#[derive(Debug, Clone, PartialEq)]
pub struct FactionReputation {
    /// The prefab.
    pub prefab: Arc<FactionPrefab>,
    /// The current value.
    pub value: f32,
}

impl FactionReputation {
    /// The normalised value (§7.2).
    pub fn normalized(&self) -> f32 {
        self.prefab.normalized(self.value)
    }
}

/// What the Reputation tab reads of a campaign (§7.1, §12): the factions in
/// prefab order with their values, and the values captured at round start.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CampaignReputation {
    /// Factions in prefab order.
    pub factions: Vec<FactionReputation>,
    /// Values at round start by lower-case identifier.
    pub round_start: HashMap<String, f32>,
}

impl CampaignReputation {
    /// Reads every faction's value through the campaign metadata
    /// (`reputation.faction.<id>`, §7.2).
    pub fn from_metadata(prefabs: &FactionPrefabs, metadata: &dyn Fn(&str) -> Option<f32>) -> Self {
        Self {
            factions: prefabs
                .factions
                .iter()
                .map(|p| FactionReputation {
                    value: p.reputation_value(metadata(&p.reputation_key())),
                    prefab: Arc::clone(p),
                })
                .collect(),
            round_start: HashMap::default(),
        }
    }

    /// Captures the current values as the round-start snapshot (when the
    /// round summary is created at round start, §7.1).
    pub fn capture_round_start(&mut self) {
        self.round_start = self
            .factions
            .iter()
            .map(|f| (f.prefab.identifier.to_lowercase(), f.value))
            .collect();
    }

    /// The round-start value of a faction; a faction missing from the
    /// snapshot logs a warning and uses its current value (§7.1).
    pub fn round_start_value(&self, faction: &FactionReputation) -> f32 {
        match self
            .round_start
            .get(&faction.prefab.identifier.to_lowercase())
        {
            Some(v) => *v,
            None => {
                tracing::warn!(
                    "no round-start reputation for faction \"{}\"",
                    faction.prefab.identifier
                );
                faction.value
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    // A hand-written two-faction file (tab-menu.md §14 fixtures).
    const FACTIONS: &str = r#"<Factions>
        <Faction identifier="guild" initialreputation="5" minreputation="-50" maxreputation="50"
                 reputationrecoverythreshold="-10" reputationrecoveryperworldstep="2" menuorder="1"
                 startoutpost="true" opposingfaction="raiders" name="The Guild">
          <Icon texture="icons.png" sourcerect="0,0,10,10" color="10,20,30,255"/>
          <Portrait texture="p.png" sourcerect="0,0,100,40"/>
        </Faction>
        <Faction identifier="raiders"/>
      </Factions>"#;

    fn prefabs() -> FactionPrefabs {
        let doc = Document::parse(FACTIONS).unwrap();
        FactionPrefabs::build(&[PrefabSource {
            root: &doc.root,
            priority: 0,
        }])
    }

    #[test]
    fn faction_attributes_and_defaults() {
        let p = prefabs();
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let g = p.get("GUILD").unwrap();
        assert_eq!(g.menu_order, 1);
        assert!(g.start_outpost);
        assert_eq!((g.min_reputation, g.max_reputation), (-50.0, 50.0));
        assert_eq!(g.initial_reputation, 5.0);
        assert_eq!(g.recovery_threshold, -10.0);
        assert_eq!(g.recovery_per_world_step, 2.0);
        assert_eq!(g.opposing_faction, "raiders");
        assert_eq!(g.name.as_deref(), Some("The Guild"));
        assert_eq!(g.icon_color, [10, 20, 30, 255]);
        assert!(g.portrait.is_some());
        let r = p.get("raiders").unwrap();
        assert_eq!(r.menu_order, 0);
        assert_eq!((r.min_reputation, r.max_reputation), (-100.0, 100.0));
        assert_eq!(r.initial_reputation, 0.0);
        assert_eq!(r.icon_color, [255; 4]);
        assert_eq!(r.name_key(), "faction.raiders");
        assert_eq!(r.reputation_key(), "reputation.faction.raiders");
    }

    #[test]
    fn reputation_from_metadata_and_round_start() {
        let p = prefabs();
        let metadata = |key: &str| (key == "reputation.faction.raiders").then_some(250.0);
        let mut c = CampaignReputation::from_metadata(&p, &metadata);
        // Initial value when absent; capped at the maximum.
        assert_eq!(c.factions[0].value, 5.0);
        assert_eq!(c.factions[1].value, 100.0);
        assert!((c.factions[0].normalized() - 0.55).abs() < 1e-6);
        // Missing snapshot: the current value (no change shown).
        assert_eq!(c.round_start_value(&c.factions[0].clone()), 5.0);
        c.capture_round_start();
        c.factions[0].value = 8.0;
        assert_eq!(c.round_start_value(&c.factions[0].clone()), 5.0);
    }
}
