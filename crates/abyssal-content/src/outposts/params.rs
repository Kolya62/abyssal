// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost and ruin generation parameters (`OutpostConfig` /
//! `RuinConfig` content) and location types (`LocationTypes`, only what
//! outposts read).
//!
//! Rules: `docs/specs/outpost-generation.md` §2.1, §2.5.

use abyssal_xml::{Element, values};

use super::modules::{Sides, id_eq};
use super::npcs::{NpcEntry, read_collection};

/// The level type a parameter set is restricted to (`leveltype`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelType {
    /// `LocationConnection`.
    LocationConnection,
    /// `Outpost`.
    Outpost,
}

/// One `ModuleCount` entry (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleCount {
    /// `flag` (else `moduletype`).
    pub flag: String,
    /// `count`.
    pub count: i32,
    /// `order`.
    pub order: i32,
    /// `mindifficulty`.
    pub min_difficulty: f32,
    /// `maxdifficulty`.
    pub max_difficulty: f32,
    /// `probability`.
    pub probability: f32,
    /// `outpostsidetoattachto`.
    pub side: Sides,
    /// `requiredownwardsvisibility`.
    pub require_downwards_visibility: bool,
    /// `requiredfaction`.
    pub required_faction: String,
}

impl ModuleCount {
    /// A filler entry (flag `none`, count 1, §6 step 5).
    pub fn filler() -> Self {
        Self {
            flag: "none".to_owned(),
            count: 1,
            order: 0,
            min_difficulty: 0.0,
            max_difficulty: 100.0,
            probability: 1.0,
            side: Sides::NONE,
            require_downwards_visibility: false,
            required_faction: String::new(),
        }
    }
}

/// One parameter set (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct OutpostGenerationParams {
    /// `identifier`.
    pub identifier: String,
    /// `name` (default the identifier).
    pub name: String,
    /// Prefab numeric id (`xml-reading.md` §4.8).
    pub numeric_id: u32,
    /// A `RuinConfig` entry.
    pub is_ruin: bool,
    /// `ismissionready` (ruins).
    pub is_mission_ready: bool,
    /// `allowedlocationtypes` (kept as given).
    pub allowed_location_types: Vec<String>,
    /// `allowedgamemodes`.
    pub allowed_game_modes: Vec<String>,
    /// `leveltype`.
    pub level_type: Option<LevelType>,
    /// `forcetoendlocationindex`.
    pub force_to_end_location_index: i32,
    /// `preferreddifficulty`.
    pub preferred_difficulty: i32,
    /// `totalmodulecount`.
    pub total_module_count: i32,
    /// `appendtoreachtotalmodulecount`.
    pub append_to_reach_total: bool,
    /// `minhallwaylength`.
    pub min_hallway_length: f32,
    /// `alwaysgeneratehallways`.
    pub always_generate_hallways: bool,
    /// `alwaysdestructible`.
    pub always_destructible: bool,
    /// `alwaysrewireable`.
    pub always_rewireable: bool,
    /// `allowstealing`.
    pub allow_stealing: bool,
    /// `enableaitargetforallstructures`.
    pub enable_ai_target_for_all_structures: bool,
    /// `spawncrewinsideoutpost`.
    pub spawn_crew_inside_outpost: bool,
    /// `lockunuseddoors`.
    pub lock_unused_doors: bool,
    /// `removeunusedgaps`.
    pub remove_unused_gaps: bool,
    /// `drawbehindsubs`.
    pub draw_behind_subs: bool,
    /// `minwaterpercentage`.
    pub min_water_percentage: f32,
    /// `maxwaterpercentage`.
    pub max_water_percentage: f32,
    /// `replaceinradiation`.
    pub replace_in_radiation: String,
    /// `alwaysshowstructuresonsonar`.
    pub always_show_structures_on_sonar: bool,
    /// `outpostfilepath`.
    pub outpost_file_path: String,
    /// `outposttag`.
    pub outpost_tag: String,
    /// `entrancetag`.
    pub entrance_tag: String,
    /// `generatefulloutpostinsteadofentrance`.
    pub generate_full_outpost_instead_of_entrance: bool,
    /// `spawnnpcs`.
    pub spawn_npcs: bool,
    /// `triggerevents`.
    pub trigger_events: Vec<String>,
    /// Module counts in file order.
    pub module_counts: Vec<ModuleCount>,
    /// NPC collections, each in its sorted order (§2.4.1).
    pub npc_collections: Vec<Vec<NpcEntry>>,
}

fn f(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

fn i(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

fn b(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

fn s(el: &Element, name: &str) -> String {
    el.attr(name).unwrap_or("").trim().to_owned()
}

fn ids(el: &Element, name: &str) -> Vec<String> {
    el.attr(name)
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default()
}

impl OutpostGenerationParams {
    /// Reads one `OutpostConfig` / `RuinConfig` element. Warnings go to
    /// `errors`.
    pub fn parse(el: &Element, is_ruin: bool, errors: &mut Vec<String>) -> Self {
        let identifier = s(el, "identifier");
        let level_type = match el.attr("leveltype").map(str::trim) {
            None | Some("") => None,
            Some(v) if v.eq_ignore_ascii_case("locationconnection") => {
                Some(LevelType::LocationConnection)
            }
            Some(v) if v.eq_ignore_ascii_case("outpost") => Some(LevelType::Outpost),
            Some(v) => {
                errors.push(format!("{identifier}: invalid level type \"{v}\""));
                None
            }
        };
        let mut module_counts = Vec::new();
        let mut npc_collections = Vec::new();
        for child in &el.children {
            if child.is("modulecount") {
                let flag = child
                    .attr("flag")
                    .or_else(|| child.attr("moduletype"))
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                let mut mc = ModuleCount {
                    flag,
                    count: i(child, "count", 0),
                    order: i(child, "order", 0),
                    min_difficulty: f(child, "mindifficulty", 0.0),
                    max_difficulty: f(child, "maxdifficulty", 100.0),
                    probability: f(child, "probability", 1.0),
                    side: child
                        .attr("outpostsidetoattachto")
                        .and_then(Sides::parse)
                        .unwrap_or(Sides::NONE),
                    require_downwards_visibility: b(child, "requiredownwardsvisibility", false),
                    required_faction: s(child, "requiredfaction"),
                };
                if module_counts.is_empty() {
                    if mc.probability < 1.0 {
                        errors.push(format!(
                            "{identifier}: the first module count ({}) must have a probability of 1",
                            mc.flag
                        ));
                        mc.probability = 1.0;
                    }
                } else if mc.probability <= 0.0 {
                    errors.push(format!(
                        "{identifier}: module count {} has a probability of 0 or less",
                        mc.flag
                    ));
                }
                module_counts.push(mc);
            } else if child.is("npcs") {
                npc_collections.push(read_collection(child));
            }
        }
        Self {
            name: el
                .attr("name")
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(&identifier)
                .to_owned(),
            numeric_id: 0,
            is_ruin,
            is_mission_ready: b(el, "ismissionready", true),
            allowed_location_types: ids(el, "allowedlocationtypes"),
            allowed_game_modes: ids(el, "allowedgamemodes"),
            level_type,
            force_to_end_location_index: i(el, "forcetoendlocationindex", -1),
            preferred_difficulty: i(el, "preferreddifficulty", -1),
            total_module_count: i(el, "totalmodulecount", 10),
            append_to_reach_total: b(el, "appendtoreachtotalmodulecount", true),
            min_hallway_length: f(el, "minhallwaylength", 200.0),
            always_generate_hallways: b(el, "alwaysgeneratehallways", true),
            always_destructible: b(el, "alwaysdestructible", false),
            always_rewireable: b(el, "alwaysrewireable", false),
            allow_stealing: b(el, "allowstealing", false),
            enable_ai_target_for_all_structures: b(el, "enableaitargetforallstructures", false),
            spawn_crew_inside_outpost: b(el, "spawncrewinsideoutpost", true),
            lock_unused_doors: b(el, "lockunuseddoors", true),
            remove_unused_gaps: b(el, "removeunusedgaps", true),
            draw_behind_subs: b(el, "drawbehindsubs", false),
            min_water_percentage: f(el, "minwaterpercentage", 0.0),
            max_water_percentage: f(el, "maxwaterpercentage", 0.0),
            replace_in_radiation: s(el, "replaceinradiation"),
            always_show_structures_on_sonar: b(el, "alwaysshowstructuresonsonar", false),
            outpost_file_path: s(el, "outpostfilepath"),
            outpost_tag: s(el, "outposttag"),
            entrance_tag: s(el, "entrancetag"),
            generate_full_outpost_instead_of_entrance: b(
                el,
                "generatefulloutpostinsteadofentrance",
                false,
            ),
            spawn_npcs: b(el, "spawnnpcs", true),
            trigger_events: ids(el, "triggerevents"),
            module_counts,
            npc_collections,
            identifier,
        }
    }

    /// Allowed for a game mode preset (`None` = no game mode: all).
    pub fn allows_game_mode(&self, mode: Option<&str>) -> bool {
        mode.is_none_or(|m| {
            self.allowed_game_modes.is_empty()
                || self.allowed_game_modes.iter().any(|g| id_eq(g, m))
        })
    }

    /// The allowed types contain `t` (`any` matches all).
    pub fn allows_location_type(&self, t: &str) -> bool {
        self.allowed_location_types
            .iter()
            .any(|a| id_eq(a, t) || id_eq(a, "any"))
    }
}

/// The team an outpost belongs to (`outpostteam`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutpostTeam {
    /// No team.
    None,
    /// Team 1.
    Team1,
    /// Team 2.
    Team2,
    /// Friendly NPCs (default).
    #[default]
    FriendlyNpc,
}

/// What outposts read of a location type (§2.5).
#[derive(Debug, Clone, PartialEq)]
pub struct LocationType {
    /// `identifier`.
    pub identifier: String,
    /// Prefab numeric id.
    pub numeric_id: u32,
    /// `hasoutpost`.
    pub has_outpost: bool,
    /// `outpostteam`.
    pub outpost_team: OutpostTeam,
    /// `forceoutpostgenerationparams`.
    pub force_outpost_generation_params: Option<String>,
    /// `UseOutpostModulesOfLocationType`.
    pub module_alias: Option<String>,
    /// `hideentitysubcategories`.
    pub hide_entity_subcategories: Vec<String>,
    /// `ReplaceKilledCharactersAfter`.
    pub replace_killed_characters_after: i32,
    /// `faction` (the default primary faction of the type).
    pub faction: String,
}

impl LocationType {
    /// Reads a location type element.
    pub fn parse(el: &Element) -> Self {
        let opt = |n: &str| {
            el.attr(n)
                .map(str::trim)
                .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("none"))
                .map(str::to_owned)
        };
        let outpost_team = match el
            .attr("outpostteam")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "none" => OutpostTeam::None,
            "team1" => OutpostTeam::Team1,
            "team2" => OutpostTeam::Team2,
            _ => OutpostTeam::FriendlyNpc,
        };
        Self {
            identifier: s(el, "identifier"),
            numeric_id: 0,
            has_outpost: b(el, "hasoutpost", true),
            outpost_team,
            force_outpost_generation_params: opt("forceoutpostgenerationparams"),
            module_alias: opt("useoutpostmodulesoflocationtype"),
            hide_entity_subcategories: ids(el, "hideentitysubcategories"),
            replace_killed_characters_after: i(el, "replacekilledcharactersafter", 5),
            faction: s(el, "faction"),
        }
    }

    /// The reference module rules read.
    pub fn module_ref(&self) -> super::modules::LocationTypeRef<'_> {
        super::modules::LocationTypeRef {
            identifier: &self.identifier,
            module_alias: self.module_alias.as_deref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn parameters_and_counts() {
        let doc = Document::parse(
            r#"<OutpostConfig identifier="p" totalmodulecount="4" leveltype="Bogus">
              <ModuleCount flag="airlock" count="1" probability="0.5"/>
              <modulecount moduletype="a" count="2" order="1" OutpostSideToAttachTo="Left, Bottom"/>
              <modulecount flag="b" probability="0"/>
              <npcs><npc from="s" identifier="x"/></npcs>
            </OutpostConfig>"#,
        )
        .unwrap();
        let mut errors = Vec::new();
        let p = OutpostGenerationParams::parse(&doc.root, false, &mut errors);
        assert!(p.is_mission_ready, "ruins suit missions unless they say no");
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert_eq!(p.name, "p");
        assert_eq!(p.level_type, None);
        assert_eq!(p.module_counts[0].probability, 1.0);
        assert_eq!(p.module_counts[1].flag, "a");
        assert_eq!(p.module_counts[1].side, Sides(10));
        assert!(p.append_to_reach_total && p.always_generate_hallways);
        assert_eq!(p.npc_collections.len(), 1);
        assert!(p.allows_game_mode(Some("sandbox")) && p.allows_game_mode(None));
        let lt = LocationType::parse(
            &Document::parse(r#"<Abandoned identifier="Abandoned" outpostteam="None" hideentitysubcategories="a,b"/>"#)
                .unwrap()
                .root,
        );
        assert_eq!(lt.outpost_team, OutpostTeam::None);
        assert!(lt.has_outpost);
        assert_eq!(lt.hide_entity_subcategories, vec!["a", "b"]);
    }
}
