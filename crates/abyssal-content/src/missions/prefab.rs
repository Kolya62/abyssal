// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! One mission prefab: class, attributes, shared child elements and texts.
//! Rules: `docs/specs/missions.md` §2.2–§2.7.

use std::path::Path;

use abyssal_xml::{Element, color, values};

use crate::events::Issues;
use crate::events::actions::{
    ActionDef, Check, DataOp, Group, TeamId, descendant_indices, parse_data_check, parse_list,
};
use crate::package::{ContentPackage, PackageOrigin};

/// The runtime class of a mission (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MissionClass {
    /// Salvage (§7.1).
    Salvage,
    /// Monster (§7.2).
    Monster,
    /// Cargo (§7.3).
    Cargo,
    /// Beacon (§7.4).
    Beacon,
    /// Nest (§7.5).
    Nest,
    /// Mineral (§7.6).
    Mineral,
    /// Abandoned outpost (§7.7).
    AbandonedOutpost,
    /// Escort (§7.8).
    Escort,
    /// Submarine encounter (§7.9).
    SubmarineEncounter,
    /// Go-to (§7.12).
    GoTo,
    /// Alien ruin scan (§7.10).
    Scan,
    /// Eliminate targets (§7.11).
    EliminateTargets,
    /// End mission (§7.14).
    End,
    /// Custom (§7.13).
    Custom,
    /// PvP combat (§7.15).
    Combat,
}

impl MissionClass {
    /// The class table (§2.2), any case.
    fn lookup(key: &str) -> Option<Self> {
        Some(match key.to_ascii_lowercase().as_str() {
            "salvage" => Self::Salvage,
            "monster" => Self::Monster,
            "cargo" => Self::Cargo,
            "beacon" => Self::Beacon,
            "nest" => Self::Nest,
            "mineral" => Self::Mineral,
            "abandonedoutpost" => Self::AbandonedOutpost,
            "escort" => Self::Escort,
            "pirate" | "submarineencounter" => Self::SubmarineEncounter,
            "goto" => Self::GoTo,
            "scanalienruins" => Self::Scan,
            "eliminatetargets" => Self::EliminateTargets,
            "end" => Self::End,
            "custom" => Self::Custom,
            "combat" => Self::Combat,
            _ => return None,
        })
    }

    /// The class of an element: its name, else the legacy `type` rule.
    pub fn resolve(element: &str, mission_type: &str) -> Option<Self> {
        let lower = element.to_ascii_lowercase();
        let key = lower.strip_suffix("mission").unwrap_or(&lower);
        let legacy = match mission_type.to_ascii_lowercase().as_str() {
            "outpostdestroy" | "outpostrescue" => "abandonedoutpost".to_owned(),
            "clearalienruins" => "eliminatetargets".to_owned(),
            other => other.to_owned(),
        };
        Self::lookup(key).or_else(|| Self::lookup(&legacy))
    }
}

/// `CompletionCondition` values (`continuepathcondition`, `showendmessage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionCondition {
    /// `Always` or `True`.
    Always,
    /// `Never` or `False`.
    Never,
    /// `OnlyWhenCompleted`.
    OnlyWhenCompleted,
    /// `OnlyWhenFailed`.
    OnlyWhenFailed,
}

/// `failurecondition` values (§6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultCondition {
    /// `CrewEliminated`.
    CrewEliminated,
    /// `AnyoneFromCrewSurvived`.
    AnyoneFromCrewSurvived,
    /// `Never`.
    Never,
    /// `Always`.
    Always,
    /// `SubmarineIncapacitated`.
    SubmarineIncapacitated,
    /// `SubmarineNotIncapacitated`.
    SubmarineNotIncapacitated,
    /// `OutpostDestroyed`.
    OutpostDestroyed,
}

/// `forcerespawnmode` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespawnMode {
    /// `None`.
    None,
    /// `MidRound`.
    MidRound,
    /// `BetweenRounds`.
    BetweenRounds,
    /// `Permadeath`.
    Permadeath,
}

/// A connection type a mission is allowed in (§2.4); an identifier,
/// `any`, `anyoutpost` or empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedConnection {
    /// `from`.
    pub from: String,
    /// `to`.
    pub to: String,
}

/// A reputation reward (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct ReputationReward {
    /// A faction, or `location` = the origin's faction.
    pub identifier: String,
    /// `amount`.
    pub amount: f32,
    /// `amountforopposingfaction`.
    pub opposing_amount: f32,
}

/// A campaign metadata reward (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct DataReward {
    /// Metadata key.
    pub identifier: String,
    /// The value text (converted like `SetDataAction` values).
    pub value: String,
    /// The operation.
    pub operation: DataOp,
}

/// An event a mission state triggers (§2.4, §6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerEvent {
    /// `eventidentifier`.
    pub event_identifier: String,
    /// `eventtag`.
    pub event_tag: String,
    /// `state`.
    pub state: i32,
    /// `probability`.
    pub probability: f32,
    /// `delay` (s).
    pub delay: f32,
    /// `campaignonly`.
    pub campaign_only: bool,
}

/// Event actions run at the end of a mission (§2.4).
#[derive(Debug, Clone, Default)]
pub struct ResultActions {
    /// `CampaignOnly` of the last element.
    pub campaign_only: bool,
    /// The actions of every element, in order.
    pub actions: Group,
}

/// A `message` child: header and text tags (§2.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageDef {
    /// `header`.
    pub header: String,
    /// `text`.
    pub text: String,
}

/// A sprite of the client presentation (§2.7).
#[derive(Debug, Clone, PartialEq)]
pub struct MissionSprite {
    /// The sprite element; `texture` is the resolved file path when the file
    /// was found.
    pub element: Element,
    /// `color` (`None` = not written).
    pub color: Option<[u8; 4]>,
}

/// The campaign map icon (§2.7).
#[derive(Debug, Clone, PartialEq)]
pub struct MapIcon {
    /// The sprite (colour default white).
    pub sprite: MissionSprite,
    /// `scale`.
    pub scale: f32,
    /// `rotate`.
    pub rotate: bool,
    /// `pulsate`.
    pub pulsate: bool,
    /// `showoffscreenindicator`.
    pub off_screen_indicator: bool,
}

/// Attributes for the round and the level (§2.3 "Level and round effects").
#[derive(Debug, Clone, PartialEq)]
pub struct LevelEffects {
    /// `requirecave`.
    pub require_cave: bool,
    /// `requireruin`.
    pub require_ruin: bool,
    /// `requirewreck` (or a thalamus wreck).
    pub require_wreck: bool,
    /// `requirethalamuswreck`.
    pub require_thalamus_wreck: bool,
    /// `requirebeaconstation`.
    pub require_beacon_station: bool,
    /// `spawnbeaconstationinmiddle`.
    pub beacon_station_in_middle: bool,
    /// `loadsubmarines`.
    pub load_submarines: bool,
    /// `allowoutpostnpcs`.
    pub allow_outpost_npcs: bool,
    /// `forceoutpostgenerationparameters`.
    pub force_outpost_params: String,
    /// `forceoutpostgenerationparametersinmissionmode`.
    pub force_outpost_params_mission_mode: String,
    /// `allowoutpostselectionfromtag`.
    pub outpost_selection_tag: String,
    /// `allowoutpostselectionprocedurallygenerated`.
    pub outpost_selection_generated: bool,
    /// `forcedestructibleoutposts`.
    pub force_destructible_outposts: bool,
    /// `forceallowstealing`.
    pub force_allow_stealing: bool,
    /// `forceoutpostfactioninmissionmode`.
    pub force_outpost_faction_mission_mode: String,
    /// `forceoutpostteaminmissionmode`.
    pub force_outpost_team_mission_mode: Option<TeamId>,
    /// `giveidcardtagstoeveryoneinmissionmode`.
    pub id_card_tags_mission_mode: Vec<String>,
    /// `forcerespawnmode`.
    pub force_respawn_mode: Option<RespawnMode>,
    /// `forcerespawninsideoutpost`.
    pub force_respawn_inside_outpost: bool,
    /// `forceteam1spawninsidesub`, `forceteam2spawninsidesub`.
    pub force_team_spawn_inside_sub: [bool; 2],
    /// `disallowleavinglocation`.
    pub disallow_leaving_location: bool,
    /// `disallowsaving`.
    pub disallow_saving: bool,
    /// `unhideentitysubcategories`.
    pub unhide_subcategories: Vec<String>,
}

/// Attributes for what the client shows (§2.3 "Presentation", §2.7).
#[derive(Debug, Clone, PartialEq)]
pub struct Presentation {
    /// `showsonarlabels`.
    pub sonar_labels: bool,
    /// `showstartmessage`.
    pub start_message: bool,
    /// `showstartmessagewhenhidden`.
    pub start_message_when_hidden: bool,
    /// `showendmessage`.
    pub end_message: CompletionCondition,
    /// `showcompletionstate`.
    pub completion_state: bool,
    /// `showonmap`.
    pub on_map: bool,
    /// `showarrivaltime`.
    pub arrival_time: bool,
    /// `showprogressbar`.
    pub progress_bar: bool,
    /// `showprogressinnumbers`.
    pub progress_in_numbers: bool,
    /// `maxprogressstate`.
    pub max_progress_state: i32,
    /// `displaytargethudicons`.
    pub target_hud_icons: bool,
    /// `hudiconmaxdistance`.
    pub hud_icon_max_distance: f32,
    /// `progressbarcolor` (`None` = the style's blue).
    pub progress_bar_color: Option<[u8; 4]>,
    /// `Icon`.
    pub icon: Option<MissionSprite>,
    /// `MapIcon`.
    pub map_icon: Option<MapIcon>,
    /// `HudIcon`.
    pub hud_icon: Option<MissionSprite>,
    /// `Portrait` children.
    pub portraits: Vec<MissionSprite>,
    /// `OverrideMusic`: (state, music type).
    pub override_music: Vec<(i32, String)>,
}

/// The package a prefab comes from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MissionPackage {
    /// Package name.
    pub name: String,
    /// The vanilla core package (mission names get no package line).
    pub vanilla: bool,
    /// The accent colour the UI shows for the package (a rich-text colour).
    pub accent_color: String,
}

impl MissionPackage {
    /// The facts of a loaded package. Local and Workshop packages have fixed
    /// accent colours (`content-packages.md` §3 `accentcolor`).
    pub fn of(package: &ContentPackage) -> Self {
        Self {
            name: package.name.clone(),
            vanilla: package.origin == PackageOrigin::Vanilla,
            accent_color: match package.origin {
                PackageOrigin::Local => "gui.TextColorBright".to_owned(),
                PackageOrigin::Vanilla | PackageOrigin::Dlc => package
                    .accent_color
                    .clone()
                    .unwrap_or_else(|| "MediumPurple".to_owned()),
                _ => "MediumPurple".to_owned(),
            },
        }
    }
}

/// One mission prefab (§2).
#[derive(Debug, Clone)]
pub struct MissionPrefab {
    /// `identifier`.
    pub identifier: String,
    /// Numeric id (`xml-reading.md` §4.8), the sort key of weighted picks.
    pub numeric_id: u32,
    /// The package.
    pub package: MissionPackage,
    /// `None`: the class is unknown and the mission cannot be created.
    pub class: Option<MissionClass>,
    /// `textidentifier`.
    pub text_identifier: String,
    /// `tags`, as written.
    pub tags: Vec<String>,
    /// `type`.
    pub mission_type: String,
    /// `name`.
    pub name: String,
    /// `description`.
    pub description: String,
    /// `successmessage`.
    pub success_message: String,
    /// `failuremessage`.
    pub failure_message: String,
    /// `neutralresultmessage`.
    pub neutral_message: String,
    /// `sonarlabel`.
    pub sonar_label: String,
    /// `sonaricon`.
    pub sonar_icon: String,
    /// `progressbarlabel`.
    pub progress_bar_label: String,
    /// `achievementidentifier`.
    pub achievement: String,
    /// `mapnotificationonunlock`.
    pub map_notification: String,
    /// `commonness`.
    pub commonness: i32,
    /// `difficulty` (1…4).
    pub difficulty: Option<i32>,
    /// `minleveldifficulty`, `maxleveldifficulty` after clamping.
    pub level_difficulty: [i32; 2],
    /// `campaignonly`.
    pub campaign_only: bool,
    /// `multiplayeronly`.
    pub multiplayer_only: bool,
    /// `singleplayeronly`.
    pub singleplayer_only: bool,
    /// `requiredlocationfaction`.
    pub required_location_faction: String,
    /// `requireddestinationfaction`.
    pub required_destination_faction: String,
    /// `issideobjective`.
    pub side_objective: bool,
    /// `showinmenusafterreachingstate`.
    pub show_in_menus_after_state: i32,
    /// `showinmenus`.
    pub show_in_menus: bool,
    /// `allowothermissionsinlevel`.
    pub allow_other_missions: bool,
    /// `allowmultipleinsamelevel`.
    pub allow_multiple: bool,
    /// `disallowmissionsofsametype`.
    pub disallow_same_type: bool,
    /// `allowreplacingwithmissionofsametype`.
    pub replaceable_by_same_type: bool,
    /// `replaceothermissionsinlevel`.
    pub replace_others: bool,
    /// `allowreplacingwithothermissions`.
    pub replaceable_by_others: bool,
    /// `timelimitworldsteps`.
    pub time_limit: i32,
    /// `completewhentimelimitreached`.
    pub complete_on_time_limit: bool,
    /// `continuepathcondition`.
    pub continue_path: CompletionCondition,
    /// `discoverpathasprogressing`.
    pub discover_path: bool,
    /// `blocklocationtypechanges`.
    pub block_type_changes: bool,
    /// `reward`.
    pub reward: i32,
    /// The `reward` attribute exists.
    pub reward_defined: bool,
    /// `experiencemultiplier`.
    pub experience_multiplier: f32,
    /// `additionalexperiencegain`.
    pub additional_experience: f32,
    /// `allowretry`.
    pub allow_retry: bool,
    /// `failurecondition`.
    pub failure_condition: ResultCondition,
    /// `wincondition` (submarine encounters, §7.9).
    pub win_condition: ResultCondition,
    /// `submarineincapacitatedwhencrewbelowthreshold`,
    /// `submarineincapacitatedwhensubfloodedthreshold`.
    pub incapacitated_thresholds: [f32; 2],
    /// `outpostdestroyedwhennpcsbelowthreshold`,
    /// `outpostdestroyedwhenfloodedthreshold`.
    pub outpost_destroyed_thresholds: [f32; 2],
    /// Level and round effects.
    pub level: LevelEffects,
    /// Client presentation.
    pub presentation: Presentation,
    /// `message` children.
    pub messages: Vec<MessageDef>,
    /// Allowed location types.
    pub allowed_locations: Vec<String>,
    /// Allowed connection types.
    pub allowed_connections: Vec<AllowedConnection>,
    /// The last `LocationTypeChange` child (`campaign-map.md` §9.4 rule).
    pub location_type_change: Option<Element>,
    /// Reputation rewards.
    pub reputation_rewards: Vec<ReputationReward>,
    /// Data rewards.
    pub data_rewards: Vec<DataReward>,
    /// Trigger events.
    pub trigger_events: Vec<TriggerEvent>,
    /// `ActionsOnComplete` / `ActionsOnSuccess`.
    pub on_complete: ResultActions,
    /// `ActionsOnFailure`.
    pub on_failure: ResultActions,
    /// `CompleteCheckDataAction` (the first one): an extra completion
    /// condition (§6.6 step 1).
    pub complete_check: Option<Check>,
    /// The whole (merged) element: class-specific attributes and children
    /// (§7), `Characters`, `CompleteCheckDataAction`.
    pub element: Element,
}

/// Attribute reading that reports malformed values (§2.1: they fail the
/// package in the original).
struct Attrs<'a, 'b> {
    el: &'a Element,
    id: &'a str,
    issues: &'b mut Issues,
}

impl Attrs<'_, '_> {
    fn bad(&mut self, name: &str, value: &str) {
        self.issues.error(format!(
            "mission \"{}\": invalid value \"{value}\" of {name}",
            self.id
        ));
    }

    fn int(&mut self, name: &str, default: i32) -> i32 {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_i32(v).unwrap_or_else(|_| {
                self.bad(name, v);
                default
            }),
        }
    }

    fn float(&mut self, name: &str, default: f32) -> f32 {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_f32(v.trim()).unwrap_or_else(|_| {
                self.bad(name, v);
                default
            }),
        }
    }

    fn flag(&mut self, name: &str, default: bool) -> bool {
        match self.el.attr(name) {
            None => default,
            Some(v) => values::parse_bool(v).unwrap_or_else(|_| {
                self.bad(name, v);
                default
            }),
        }
    }

    fn text(&self, name: &str) -> String {
        self.el.attr(name).unwrap_or("").trim().to_owned()
    }

    fn list(&self, name: &str) -> Vec<String> {
        self.el
            .attr(name)
            .map(|v| values::identifier_list(v).map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// An enum attribute by name (any case).
    fn choice<T: Copy>(&mut self, name: &str, table: &[(&str, T)], default: T) -> T {
        let Some(v) = self.el.attr(name) else {
            return default;
        };
        match table.iter().find(|(n, _)| n.eq_ignore_ascii_case(v.trim())) {
            Some((_, t)) => *t,
            None => {
                self.bad(name, v);
                default
            }
        }
    }
}

const COMPLETION: [(&str, CompletionCondition); 6] = [
    ("Always", CompletionCondition::Always),
    ("Never", CompletionCondition::Never),
    ("OnlyWhenCompleted", CompletionCondition::OnlyWhenCompleted),
    ("OnlyWhenFailed", CompletionCondition::OnlyWhenFailed),
    ("True", CompletionCondition::Always),
    ("False", CompletionCondition::Never),
];

const RESULTS: [(&str, ResultCondition); 7] = [
    ("CrewEliminated", ResultCondition::CrewEliminated),
    (
        "AnyoneFromCrewSurvived",
        ResultCondition::AnyoneFromCrewSurvived,
    ),
    ("Never", ResultCondition::Never),
    ("Always", ResultCondition::Always),
    (
        "SubmarineIncapacitated",
        ResultCondition::SubmarineIncapacitated,
    ),
    (
        "SubmarineNotIncapacitated",
        ResultCondition::SubmarineNotIncapacitated,
    ),
    ("OutpostDestroyed", ResultCondition::OutpostDestroyed),
];

const RESPAWN: [(&str, RespawnMode); 4] = [
    ("None", RespawnMode::None),
    ("MidRound", RespawnMode::MidRound),
    ("BetweenRounds", RespawnMode::BetweenRounds),
    ("Permadeath", RespawnMode::Permadeath),
];

/// How a prefab finds its texture files.
pub struct SpriteFiles<'a> {
    /// Folder of the file that defines the prefab (a variant: of the
    /// parent's file), for bare file names.
    pub folder: &'a str,
    /// Content path → existing file.
    pub resolve: &'a dyn Fn(&str) -> Option<std::path::PathBuf>,
}

impl SpriteFiles<'_> {
    fn sprite(&self, el: &Element) -> MissionSprite {
        let mut element = el.clone();
        let raw = el.attr("texture").unwrap_or("").trim().replace('\\', "/");
        let wanted = if raw.contains('/') || self.folder.is_empty() {
            raw
        } else {
            format!("{}/{raw}", self.folder)
        };
        if let Some(path) = (self.resolve)(&wanted) {
            set_attr(&mut element, "texture", &path);
        }
        MissionSprite {
            element,
            color: el.attr("color").map(color::parse_color_or_white),
        }
    }
}

fn set_attr(el: &mut Element, name: &str, value: &Path) {
    let value = value.to_string_lossy().into_owned();
    match el
        .attributes
        .iter_mut()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        Some(a) => a.1 = value,
        None => el.attributes.push((name.to_owned(), value)),
    }
}

impl MissionPrefab {
    /// Reads a (merged) prefab element. The numeric id is assigned by the
    /// collection.
    pub fn parse(
        el: &Element,
        identifier: &str,
        package: MissionPackage,
        files: &SpriteFiles<'_>,
        issues: &mut Issues,
    ) -> Self {
        let mission_type = el.attr("type").unwrap_or("").trim().to_owned();
        let class = MissionClass::resolve(&el.name, &mission_type);
        if class.is_none() {
            issues.error(format!(
                "mission \"{identifier}\": no mission class for <{}> of type \"{mission_type}\"",
                el.name
            ));
        }
        let mut a = Attrs {
            el,
            id: identifier,
            issues,
        };
        let show_after = a.int("showinmenusafterreachingstate", -1);
        let show_in_menus = a.flag("showinmenus", show_after == -1);
        let legacy_side = a.flag("sideobjective", false);
        let (min, max) = (
            a.int("minleveldifficulty", 0),
            a.int("maxleveldifficulty", 100),
        );
        // The clamp order of the original (§2.3): a maximum below the
        // minimum pulls the minimum down.
        let min = min.min(max.min(100)).max(0);
        let max = max.max(min).min(100);
        let require_thalamus_wreck = a.flag("requirethalamuswreck", false);
        let level = LevelEffects {
            require_cave: a.flag("requirecave", false),
            require_ruin: a.flag("requireruin", false),
            require_wreck: a.flag("requirewreck", false) || require_thalamus_wreck,
            require_thalamus_wreck,
            require_beacon_station: a.flag("requirebeaconstation", false),
            beacon_station_in_middle: a.flag("spawnbeaconstationinmiddle", false),
            load_submarines: a.flag("loadsubmarines", true),
            allow_outpost_npcs: a.flag("allowoutpostnpcs", true),
            force_outpost_params: a.text("forceoutpostgenerationparameters"),
            force_outpost_params_mission_mode: a
                .text("forceoutpostgenerationparametersinmissionmode"),
            outpost_selection_tag: a.text("allowoutpostselectionfromtag"),
            outpost_selection_generated: a
                .flag("allowoutpostselectionprocedurallygenerated", false),
            force_destructible_outposts: a.flag("forcedestructibleoutposts", false),
            force_allow_stealing: a.flag("forceallowstealing", false),
            force_outpost_faction_mission_mode: a.text("forceoutpostfactioninmissionmode"),
            force_outpost_team_mission_mode: el
                .attr("forceoutpostteaminmissionmode")
                .map(|v| TeamId::parse(v).unwrap_or(TeamId::FriendlyNpc)),
            id_card_tags_mission_mode: a.list("giveidcardtagstoeveryoneinmissionmode"),
            force_respawn_mode: el
                .attr("forcerespawnmode")
                .map(|_| a.choice("forcerespawnmode", &RESPAWN, RespawnMode::MidRound)),
            force_respawn_inside_outpost: a.flag("forcerespawninsideoutpost", false),
            force_team_spawn_inside_sub: [
                a.flag("forceteam1spawninsidesub", false),
                a.flag("forceteam2spawninsidesub", false),
            ],
            disallow_leaving_location: a.flag("disallowleavinglocation", false),
            disallow_saving: a.flag("disallowsaving", false),
            unhide_subcategories: a.list("unhideentitysubcategories"),
        };
        let presentation = Presentation {
            sonar_labels: a.flag("showsonarlabels", true),
            start_message: a.flag("showstartmessage", true),
            start_message_when_hidden: a.flag("showstartmessagewhenhidden", false),
            end_message: a.choice(
                "showendmessage",
                &COMPLETION,
                if show_in_menus {
                    CompletionCondition::Always
                } else {
                    CompletionCondition::Never
                },
            ),
            completion_state: a.flag("showcompletionstate", true),
            on_map: a.flag("showonmap", false),
            arrival_time: a.flag("showarrivaltime", true),
            progress_bar: a.flag("showprogressbar", false),
            progress_in_numbers: a.flag("showprogressinnumbers", false),
            max_progress_state: a.int("maxprogressstate", 1),
            target_hud_icons: a.flag("displaytargethudicons", false),
            hud_icon_max_distance: a.float("hudiconmaxdistance", 1000.0),
            progress_bar_color: el.attr("progressbarcolor").map(color::parse_color_or_white),
            icon: None,
            map_icon: None,
            hud_icon: None,
            portraits: Vec::new(),
            override_music: Vec::new(),
        };
        let mut prefab = Self {
            identifier: identifier.to_owned(),
            numeric_id: crate::jobs::numeric_id(identifier),
            package,
            class,
            text_identifier: el
                .attr("textidentifier")
                .map_or(identifier, str::trim)
                .to_owned(),
            tags: a.list("tags"),
            mission_type,
            name: a.text("name"),
            description: a.text("description"),
            success_message: a.text("successmessage"),
            failure_message: a.text("failuremessage"),
            neutral_message: a.text("neutralresultmessage"),
            sonar_label: a.text("sonarlabel"),
            sonar_icon: a.text("sonaricon"),
            progress_bar_label: a.text("progressbarlabel"),
            achievement: a.text("achievementidentifier"),
            map_notification: a.text("mapnotificationonunlock"),
            commonness: a.int("commonness", 1),
            difficulty: el
                .attr("difficulty")
                .map(|_| a.int("difficulty", 1).clamp(1, 4)),
            level_difficulty: [min, max],
            campaign_only: a.flag("campaignonly", false),
            multiplayer_only: a.flag("multiplayeronly", false),
            singleplayer_only: a.flag("singleplayeronly", false),
            required_location_faction: a.text("requiredlocationfaction"),
            required_destination_faction: a.text("requireddestinationfaction"),
            side_objective: a.flag("issideobjective", legacy_side),
            show_in_menus_after_state: show_after,
            show_in_menus,
            allow_other_missions: a.flag("allowothermissionsinlevel", true),
            allow_multiple: a.flag("allowmultipleinsamelevel", false),
            disallow_same_type: a.flag("disallowmissionsofsametype", false),
            replaceable_by_same_type: a.flag("allowreplacingwithmissionofsametype", false),
            replace_others: a.flag("replaceothermissionsinlevel", false),
            replaceable_by_others: a.flag("allowreplacingwithothermissions", false),
            time_limit: a.int("timelimitworldsteps", -1),
            complete_on_time_limit: a.flag("completewhentimelimitreached", false),
            continue_path: a.choice(
                "continuepathcondition",
                &COMPLETION,
                CompletionCondition::OnlyWhenCompleted,
            ),
            discover_path: a.flag("discoverpathasprogressing", false),
            block_type_changes: a.flag("blocklocationtypechanges", false),
            reward: a.int("reward", 1),
            reward_defined: el.attr("reward").is_some(),
            experience_multiplier: a.float("experiencemultiplier", 1.0),
            additional_experience: a.float("additionalexperiencegain", 0.0),
            allow_retry: a.flag("allowretry", false),
            failure_condition: a.choice("failurecondition", &RESULTS, ResultCondition::Never),
            // Combat missions have values of their own (`missions.md` §7.13).
            win_condition: if class == Some(MissionClass::Combat) {
                ResultCondition::CrewEliminated
            } else {
                a.choice("wincondition", &RESULTS, ResultCondition::CrewEliminated)
            },
            incapacitated_thresholds: [
                a.float("submarineincapacitatedwhencrewbelowthreshold", 0.2),
                a.float("submarineincapacitatedwhensubfloodedthreshold", 0.5),
            ],
            outpost_destroyed_thresholds: [
                a.float("outpostdestroyedwhennpcsbelowthreshold", 0.1),
                a.float("outpostdestroyedwhenfloodedthreshold", 0.8),
            ],
            level,
            presentation,
            messages: Vec::new(),
            allowed_locations: Vec::new(),
            allowed_connections: Vec::new(),
            location_type_change: None,
            reputation_rewards: Vec::new(),
            data_rewards: Vec::new(),
            trigger_events: Vec::new(),
            on_complete: ResultActions::default(),
            on_failure: ResultActions::default(),
            complete_check: None,
            element: el.clone(),
        };
        if !prefab.level.load_submarines && class != Some(MissionClass::Combat) {
            issues.warn(format!(
                "mission \"{identifier}\": LoadSubmarines is off on a mission that is not combat"
            ));
        }
        prefab.read_children(el, files, issues);
        prefab
    }

    fn read_children(&mut self, el: &Element, files: &SpriteFiles<'_>, issues: &mut Issues) {
        let indices = descendant_indices(el);
        let id = self.identifier.clone();
        for c in &el.children {
            let mut a = Attrs {
                el: c,
                id: &id,
                issues: &mut *issues,
            };
            match c.name.to_ascii_lowercase().as_str() {
                "message" => self.messages.push(MessageDef {
                    header: a.text("header"),
                    text: a.text("text"),
                }),
                "locationtype" | "connectiontype" => match c.attr("identifier") {
                    Some(t) => self.allowed_locations.push(t.trim().to_owned()),
                    None => self.allowed_connections.push(AllowedConnection {
                        from: a.text("from"),
                        to: a.text("to"),
                    }),
                },
                "locationtypechange" => self.location_type_change = Some(c.clone()),
                "reputation" | "reputationreward" => {
                    self.reputation_rewards.push(ReputationReward {
                        identifier: a.text("identifier"),
                        amount: a.float("amount", 0.0),
                        opposing_amount: a.float("amountforopposingfaction", 0.0),
                    });
                }
                "metadata" => {
                    let identifier = a.text("identifier");
                    let value = c.attr("value").unwrap_or("").to_owned();
                    if identifier.is_empty() || value.trim().is_empty() {
                        continue;
                    }
                    // The operation name needs its exact spelling (§2.4).
                    let operation = match c.attr("operation").map(str::trim) {
                        None | Some("" | "Set") => DataOp::Set,
                        Some("Multiply") => DataOp::Multiply,
                        Some("Add") => DataOp::Add,
                        Some(other) => {
                            a.bad("operation", other);
                            continue;
                        }
                    };
                    self.data_rewards.push(DataReward {
                        identifier,
                        value,
                        operation,
                    });
                }
                "triggerevent" => {
                    let e = TriggerEvent {
                        event_identifier: a.text("eventidentifier"),
                        event_tag: a.text("eventtag"),
                        state: a.int("state", 0),
                        probability: a.float("probability", 1.0),
                        delay: a.float("delay", 0.0),
                        campaign_only: a.flag("campaignonly", false),
                    };
                    self.trigger_events.push(e);
                }
                name @ ("actionsoncomplete" | "actionsonsuccess" | "actionsonfailure") => {
                    let campaign_only = a.flag("campaignonly", false);
                    let list = if name == "actionsonfailure" {
                        &mut self.on_failure
                    } else {
                        &mut self.on_complete
                    };
                    list.campaign_only = campaign_only;
                    list.actions
                        .extend(parse_list(c.children.iter(), &indices, issues));
                }
                "completecheckdataaction" if self.complete_check.is_none() => {
                    self.complete_check = parse_data_check(c, issues);
                }
                "icon" => self.presentation.icon = Some(files.sprite(c)),
                "hudicon" => self.presentation.hud_icon = Some(files.sprite(c)),
                "portrait" => self.presentation.portraits.push(files.sprite(c)),
                "mapicon" => {
                    self.presentation.map_icon = Some(MapIcon {
                        scale: a.float("scale", 0.5),
                        rotate: a.flag("rotate", false),
                        pulsate: a.flag("pulsate", false),
                        off_screen_indicator: a.flag("showoffscreenindicator", false),
                        sprite: files.sprite(c),
                    });
                }
                "overridemusic" => {
                    let entry = (a.int("state", 0), a.text("type"));
                    self.presentation.override_music.push(entry);
                }
                _ => {}
            }
        }
    }

    /// The prefab has this tag.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
    }

    /// Same mission type.
    pub fn same_type(&self, other: &Self) -> bool {
        self.mission_type.eq_ignore_ascii_case(&other.mission_type)
    }

    /// Never offered as a choice: selected when available (§3.4).
    pub fn selected_automatically(&self) -> bool {
        !self.show_in_menus || self.side_objective
    }

    /// Allowed at a level difficulty (inclusive, §2.6).
    pub fn allows_difficulty(&self, difficulty: f32) -> bool {
        difficulty >= self.level_difficulty[0] as f32
            && difficulty <= self.level_difficulty[1] as f32
    }

    /// The icon colour (white by default).
    pub fn icon_color(&self) -> [u8; 4] {
        self.presentation
            .icon
            .as_ref()
            .and_then(|i| i.color)
            .unwrap_or([255; 4])
    }

    /// Every action run by this mission's result, for support reports.
    pub fn result_actions(&self) -> Vec<&ActionDef> {
        let mut all = Vec::new();
        for a in self
            .on_complete
            .actions
            .iter()
            .chain(&self.on_failure.actions)
        {
            a.walk(0, &mut all);
        }
        all.into_iter().map(|(a, _)| a).collect()
    }
}
