// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the campaign map reads from content: map generation parameters,
//! location types, biomes, the choice fields of level generation parameter
//! sets, factions and the end-location index of outpost parameter sets.
//!
//! Rules: `docs/specs/campaign-map.md` §2.

use abyssal_core::collections::HashMap;
use std::cmp::Ordering;
use std::sync::Arc;

use abyssal_content::factions::FactionPrefabs;
use abyssal_content::home_harbor::generators::Origin;
use abyssal_content::home_harbor::{HomeHarbor, ItemCatalog};
use abyssal_content::jobs::SkillSettings;
use abyssal_content::missions::MissionContent;
use abyssal_content::prefab_files::PrefabSource;
use abyssal_content::prefabs::item::ItemPrefab;
use abyssal_xml::{Element, values};

use crate::level::params::{ContentFile, LevelGenContent};

/// The numeric 32-bit id of a prefab identifier (`xml-reading.md` §4.8).
pub fn numeric_id(identifier: &str) -> u32 {
    abyssal_content::jobs::numeric_id(identifier)
}

/// Numeric ids in prefab order with the collision bump (`xml-reading.md` §4.8).
fn assign_numeric_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut taken: HashMap<u32, String> = HashMap::default();
    ids.map(|id| {
        let mut n = numeric_id(id);
        while let Some(other) = taken.get(&n) {
            if other.eq_ignore_ascii_case(id) {
                break;
            }
            tracing::warn!(
                "numeric id {n} of \"{id}\" is taken by \"{other}\"; using the next one"
            );
            n = n.wrapping_add(1);
        }
        taken.insert(n, id.to_owned());
        n
    })
    .collect()
}

/// Compares identifiers like the original's ordered enumeration (§2.7):
/// ordinal comparison of the upper-cased UTF-16 units.
pub fn cmp_identifier(a: &str, b: &str) -> Ordering {
    fn upper(s: &str) -> Vec<u16> {
        let mut out = Vec::with_capacity(s.len());
        for c in s.chars() {
            let mut up = c.to_uppercase();
            // Invariant upper-casing maps one character to one character;
            // keep the character when Rust would expand it.
            let u = match (up.next(), up.next()) {
                (Some(u), None) => u,
                _ => c,
            };
            let mut buf = [0u16; 2];
            out.extend_from_slice(u.encode_utf16(&mut buf));
        }
        out
    }
    upper(a).cmp(&upper(b))
}

pub use crate::level::params::{Biome, LevelGenerationParams, LevelType, id_eq};

pub(super) fn attr<'a>(el: &'a Element, name: &str) -> Option<&'a str> {
    el.attr(name)
}

pub(super) fn f32_attr(el: &Element, name: &str, default: f32, errors: &mut Vec<String>) -> f32 {
    match attr(el, name) {
        None => default,
        Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
            errors.push(format!("<{}> {name}: {e}", el.name));
            default
        }),
    }
}

pub(super) fn i32_attr(el: &Element, name: &str, default: i32, errors: &mut Vec<String>) -> i32 {
    match attr(el, name) {
        None => default,
        Some(v) => values::parse_i32(v).unwrap_or_else(|e| {
            errors.push(format!("<{}> {name}: {e}", el.name));
            default
        }),
    }
}

pub(super) fn bool_attr(el: &Element, name: &str, default: bool) -> bool {
    attr(el, name).map_or(default, |v| values::parse_bool(v).unwrap_or(false))
}

pub(super) fn point_attr(el: &Element, name: &str, default: [i32; 2]) -> [i32; 2] {
    match attr(el, name) {
        None => default,
        Some(v) => {
            let p = values::parse_vec2(v).unwrap_or([0.0, 0.0]);
            [p[0] as i32, p[1] as i32]
        }
    }
}

pub(super) fn id_list(el: &Element, name: &str) -> Vec<String> {
    attr(el, name)
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn int_list(el: &Element, name: &str) -> Option<Vec<i32>> {
    attr(el, name).map(|v| {
        values::identifier_list(v)
            .map(|s| values::parse_i32(s).unwrap_or(0))
            .collect()
    })
}

// ---- map generation parameters -------------------------------------------------------------

/// Jovian radiation parameters (§12).
#[derive(Debug, Clone, PartialEq)]
pub struct RadiationParams {
    /// `StartingRadiation`.
    pub starting_radiation: f32,
    /// `RadiationStep`.
    pub radiation_step: f32,
    /// `RadiationDamageDelay`.
    pub radiation_damage_delay: f32,
    /// `RadiationDamageAmount`.
    pub radiation_damage_amount: f32,
    /// `RadiationDamageMultipliedPerPixelDistance`.
    pub multiplied_per_pixel_distance: f32,
    /// `CriticalRadiationThreshold` (turns).
    pub critical_radiation_threshold: i32,
    /// `MinimumOutpostAmount`.
    pub minimum_outpost_amount: i32,
    /// `MaxRadiation` (−1 = none).
    pub max_radiation: f32,
}

impl RadiationParams {
    /// Reads a `<RadiationParams>` element. Missing attributes take the
    /// vanilla values of §12.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        Self {
            starting_radiation: f32_attr(el, "startingradiation", -200.0, errors),
            radiation_step: f32_attr(el, "radiationstep", 40.0, errors),
            radiation_damage_delay: f32_attr(el, "radiationdamagedelay", 10.0, errors),
            radiation_damage_amount: f32_attr(el, "radiationdamageamount", 1.0, errors),
            multiplied_per_pixel_distance: f32_attr(
                el,
                "radiationdamagemultipliedperpixeldistance",
                250.0,
                errors,
            ),
            critical_radiation_threshold: i32_attr(el, "criticalradiationthreshold", 10, errors),
            minimum_outpost_amount: i32_attr(el, "minimumoutpostamount", 3, errors),
            max_radiation: f32_attr(el, "maxradiation", -1.0, errors),
        }
    }
}

/// The active `MapGenerationParameters` prefab (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct MapGenerationParams {
    /// `DifficultyZones`.
    pub difficulty_zones: i32,
    /// `Width`.
    pub width: i32,
    /// `Height`.
    pub height: i32,
    /// `VoronoiSiteInterval`.
    pub voronoi_site_interval: [i32; 2],
    /// `VoronoiSiteVariance`.
    pub voronoi_site_variance: [i32; 2],
    /// `MinConnectionDistance`.
    pub min_connection_distance: f32,
    /// `MinLocationDistance`.
    pub min_location_distance: f32,
    /// `SmallLevelConnectionLength`.
    pub small_level_connection_length: f32,
    /// `LargeLevelConnectionLength`.
    pub large_level_connection_length: f32,
    /// `HuntingGroundsDifficultyThreshold`.
    pub hunting_grounds_difficulty_threshold: f32,
    /// `MaxHuntingGroundsProbability`.
    pub max_hunting_grounds_probability: f32,
    /// `GateCount`, indexed by the 1-based zone of a border's left side.
    pub gate_count: Vec<i32>,
    /// `ConnectionIndicatorIterationMultiplier`.
    pub connection_indicator_iteration_multiplier: f32,
    /// `ConnectionIndicatorDisplacementMultiplier`.
    pub connection_indicator_displacement_multiplier: f32,
    /// `<RadiationParams>`, if present.
    pub radiation: Option<RadiationParams>,
    /// Add the zone border sites of §4.3 (not read from content; always true
    /// for 1.15.40.0). The 1.13.4.0 save of §15.3 is reproduced only without
    /// them, so the install diagnostic switches them off.
    pub border_sites: bool,
}

impl Default for MapGenerationParams {
    fn default() -> Self {
        Self {
            difficulty_zones: 6,
            width: 8000,
            height: 500,
            voronoi_site_interval: [20, 20],
            voronoi_site_variance: [5, 5],
            min_connection_distance: 10.0,
            min_location_distance: 5.0,
            small_level_connection_length: 20.0,
            large_level_connection_length: 200.0,
            hunting_grounds_difficulty_threshold: 25.0,
            max_hunting_grounds_probability: 0.3,
            gate_count: vec![1; 6],
            connection_indicator_iteration_multiplier: 0.1,
            connection_indicator_displacement_multiplier: 0.1,
            radiation: None,
            border_sites: true,
        }
    }
}

impl MapGenerationParams {
    /// Reads the parameter element (attribute names case-insensitive).
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let d = Self::default();
        let difficulty_zones = i32_attr(el, "difficultyzones", d.difficulty_zones, errors);
        let gate_count = int_list(el, "gatecount")
            .unwrap_or_else(|| vec![1; usize::try_from(difficulty_zones).unwrap_or(0)]);
        Self {
            difficulty_zones,
            width: i32_attr(el, "width", d.width, errors),
            height: i32_attr(el, "height", d.height, errors),
            voronoi_site_interval: point_attr(el, "voronoisiteinterval", d.voronoi_site_interval),
            voronoi_site_variance: point_attr(el, "voronoisitevariance", d.voronoi_site_variance),
            min_connection_distance: f32_attr(
                el,
                "minconnectiondistance",
                d.min_connection_distance,
                errors,
            ),
            min_location_distance: f32_attr(
                el,
                "minlocationdistance",
                d.min_location_distance,
                errors,
            ),
            small_level_connection_length: f32_attr(
                el,
                "smalllevelconnectionlength",
                d.small_level_connection_length,
                errors,
            ),
            large_level_connection_length: f32_attr(
                el,
                "largelevelconnectionlength",
                d.large_level_connection_length,
                errors,
            ),
            hunting_grounds_difficulty_threshold: f32_attr(
                el,
                "huntinggroundsdifficultythreshold",
                d.hunting_grounds_difficulty_threshold,
                errors,
            ),
            max_hunting_grounds_probability: f32_attr(
                el,
                "maxhuntinggroundsprobability",
                d.max_hunting_grounds_probability,
                errors,
            ),
            gate_count,
            connection_indicator_iteration_multiplier: f32_attr(
                el,
                "connectionindicatoriterationmultiplier",
                d.connection_indicator_iteration_multiplier,
                errors,
            ),
            connection_indicator_displacement_multiplier: f32_attr(
                el,
                "connectionindicatordisplacementmultiplier",
                d.connection_indicator_displacement_multiplier,
                errors,
            ),
            radiation: el
                .children
                .iter()
                .find(|c| c.is("radiationparams"))
                .map(|c| RadiationParams::parse(c, errors)),
            border_sites: true,
        }
    }

    /// Zone width: `Width / DifficultyZones` in integer division, as a float (§1).
    pub fn zone_width(&self) -> f32 {
        if self.difficulty_zones == 0 {
            return self.width as f32;
        }
        self.width.wrapping_div(self.difficulty_zones) as f32
    }

    /// `zone(x)`: `floor(x / zw) + 1` clamped to `1…DifficultyZones` (§1).
    pub fn zone(&self, x: f32) -> i32 {
        let z = (x / self.zone_width()).floor() as i32 + 1;
        z.clamp(1, self.difficulty_zones.max(1))
    }

    /// `GateCount[zone]`; a list too short gives 1 with an error (§2.1).
    pub fn gate_count_at(&self, zone: i32) -> i32 {
        match usize::try_from(zone)
            .ok()
            .and_then(|z| self.gate_count.get(z))
        {
            Some(n) => *n,
            None => {
                tracing::error!("map: GateCount has no entry for zone {zone}; using 1");
                1
            }
        }
    }
}

// ---- location types ------------------------------------------------------------------------

/// The team of a location type's outpost (`outpostteam`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutpostTeam {
    /// `None` (also the result of a failed parse, the enum's zero value).
    None,
    /// `Team1`.
    Team1,
    /// `Team2`.
    Team2,
    /// `FriendlyNPC` (default).
    FriendlyNpc,
}

impl From<OutpostTeam> for abyssal_content::jobs::Team {
    fn from(t: OutpostTeam) -> Self {
        match t {
            OutpostTeam::None => Self::None,
            OutpostTeam::Team1 => Self::Team1,
            OutpostTeam::Team2 => Self::Team2,
            OutpostTeam::FriendlyNpc => Self::FriendlyNpc,
        }
    }
}

/// `BiomeGate` of a location type (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiomeGate {
    /// May be a gate.
    Allow,
    /// Never a gate.
    Deny,
    /// Forced as the gate where the type can appear.
    Force,
}

/// A fixed faction of a location type: empty = random, `None` = none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactionSpec {
    /// Attribute empty or missing: random faction.
    Random,
    /// `None`: no faction.
    NoFaction,
    /// A faction identifier.
    Named(String),
}

impl FactionSpec {
    fn parse(v: Option<&str>) -> Self {
        match v.map(str::trim) {
            None | Some("") => Self::Random,
            Some(v) if v.eq_ignore_ascii_case("none") => Self::NoFaction,
            Some(v) => Self::Named(v.to_owned()),
        }
    }

    /// True when the type names a faction (`None` included).
    pub fn is_fixed(&self) -> bool {
        !matches!(self, Self::Random)
    }
}

/// One area setting of a location type (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct AreaSetting {
    /// Zone setting (1-based zone).
    pub zone: Option<i32>,
    /// Biome setting (identifier).
    pub biome: Option<String>,
    /// `mincount` (or `count`).
    pub min_count: Option<i32>,
    /// `maxcount` (or `count`).
    pub max_count: Option<i32>,
    /// `commonness`.
    pub commonness: f32,
    /// `desiredposition`.
    pub desired_position: Option<f32>,
}

impl AreaSetting {
    /// Both counts present and at least one positive (§2.2).
    pub fn has_counts(&self) -> bool {
        matches!((self.min_count, self.max_count), (Some(a), Some(b)) if a > 0 || b > 0)
    }

    /// True if the setting is for `zone` (zone setting) or `biome` (biome setting).
    pub fn matches(&self, zone: i32, biome: Option<&str>) -> bool {
        match (&self.biome, self.zone) {
            (Some(b), _) => biome.is_some_and(|x| id_eq(b, x)),
            (None, Some(z)) => z == zone,
            (None, None) => false,
        }
    }
}

/// A location type as the map uses it (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct LocationTypeDef {
    /// `identifier`, else the element name.
    pub identifier: String,
    /// Prefab numeric id.
    pub numeric_id: u32,
    /// `hasoutpost`.
    pub has_outpost: bool,
    /// `outpostteam`.
    pub outpost_team: OutpostTeam,
    /// Its outposts have resources (Home & Harbor).
    pub has_resources: bool,
    /// `BiomeGate`.
    pub biome_gate: BiomeGate,
    /// `ForceAsStartOutpost`.
    pub force_as_start_outpost: bool,
    /// `AllowInRandomLevels`.
    pub allow_in_random_levels: bool,
    /// `DisallowLocationTypeChanges`.
    pub disallow_location_type_changes: bool,
    /// `AlwaysRefuseAutoDocking`.
    pub refuse_docking: bool,
    /// `RefuseAutoDockingOnFirstVisit`.
    pub refuse_docking_first: bool,
    /// `AutoDockingRefuseText`: a text key, or the text itself.
    pub docking_refuse_text: Option<String>,
    /// `beaconstationchance`.
    pub beacon_station_chance: f32,
    /// `Faction`.
    pub faction: FactionSpec,
    /// `SecondaryFaction`.
    pub secondary_faction: FactionSpec,
    /// `missionidentifiers`.
    pub mission_identifiers: Vec<String>,
    /// `missiontags`.
    pub mission_tags: Vec<String>,
    /// `MissionDestinationPreferability` (`missions.md` §4.4).
    pub mission_destination_preferability: f32,
    /// `TryToGuaranteeAsMissionDestination` (`missions.md` §4.4).
    pub guarantee_as_mission_destination: bool,
    /// `forcedstoreidentifiers`.
    pub forced_store_identifiers: Vec<String>,
    /// `forceoutpostgenerationparams`.
    pub force_outpost_generation_params: Option<String>,
    /// `ReplaceInRadiation`.
    pub replace_in_radiation: Option<String>,
    /// `ReplaceKilledCharactersAfter`.
    pub replace_killed_characters_after: i32,
    /// `InsufficientPopulationThreshold`.
    pub insufficient_population_threshold: f32,
    /// `allowclaimingwhenpopulationlow` (Home & Harbor).
    pub claimable: bool,
    /// Forced name identifier (`ForceLocationName`, legacy `name`).
    pub forced_name: Option<String>,
    /// `nameidentifiers` (default: the type identifier).
    pub name_identifiers: Vec<String>,
    /// Legacy `namefile`.
    pub name_file: Option<String>,
    /// `ForceLocationTypeName`.
    pub force_type_name: Option<String>,
    /// Area settings in list order (legacy attributes first).
    pub area_settings: Vec<AreaSetting>,
    /// `<ChangeTo>` rules: the number of `<Modifier>` / `<Requirement>`
    /// children of each, in order (what the map's save layout needs).
    pub change_rule_modifiers: Vec<usize>,
    /// The `<ChangeTo>` rules (§9.4).
    pub change_rules: Vec<super::type_change::ChangeRule>,
    /// `<Store>` settings (`store.md` §2.2).
    pub store: crate::store::StoreSettings,
    /// `IgnoreGenericEvents` (`events.md` §4.4).
    pub ignore_generic_events: bool,
    /// `EventLocationType` (`events.md` §4.4).
    pub event_location_type: Option<String>,
    /// `BackgroundMusicLocationType`: whose music plays here
    /// (`world-audio.md` §14.1 rule 3).
    pub background_music: Option<String>,
    /// `IsValidForAnyOutpostEventOrMission` (legacy `IsAnyOutpost`, default
    /// `hasoutpost`; `events.md` §4.4).
    pub valid_for_any_outpost: bool,
    /// `SellSubmarinesSoldByAnyFaction` (true): its shipyard sells the
    /// submarines no faction keeps for itself.
    pub sells_common_subs: bool,
    /// `<Hireable>` jobs in order (§9.3).
    pub hireables: Vec<HireableJob>,
}

/// A job a location type offers for hire (§9.3).
#[derive(Debug, Clone, PartialEq)]
pub struct HireableJob {
    /// Job identifier.
    pub job: String,
    /// `commonness` (1).
    pub commonness: f32,
    /// `AlwaysAvailableIfMissingFromCrew` (false).
    pub always_if_missing: bool,
}

impl LocationTypeDef {
    /// True if the type has an outpost with team `FriendlyNPC`.
    pub fn friendly_outpost(&self) -> bool {
        self.has_outpost && self.outpost_team == OutpostTeam::FriendlyNpc
    }

    /// Gate-capable: has an outpost, is not `abandoned` and not `Deny` (§2.2).
    pub fn gate_capable(&self) -> bool {
        self.has_outpost
            && !self.identifier.eq_ignore_ascii_case("abandoned")
            && self.biome_gate != BiomeGate::Deny
    }

    /// True if any area setting has counts.
    pub fn has_counts(&self) -> bool {
        self.area_settings.iter().any(AreaSetting::has_counts)
    }

    /// Commonness of the first area setting matching the zone or biome (§3.4).
    pub fn commonness_for(&self, zone: i32, biome: Option<&str>) -> Option<f32> {
        self.area_settings
            .iter()
            .find(|s| s.matches(zone, biome))
            .map(|s| s.commonness)
    }

    /// Reads one location type element.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let identifier = attr(el, "identifier")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&el.name)
            .to_owned();
        let outpost_team = match attr(el, "outpostteam").map(str::trim) {
            None => OutpostTeam::FriendlyNpc,
            Some(v) if v.eq_ignore_ascii_case("friendlynpc") => OutpostTeam::FriendlyNpc,
            Some(v) if v.eq_ignore_ascii_case("team1") => OutpostTeam::Team1,
            Some(v) if v.eq_ignore_ascii_case("team2") => OutpostTeam::Team2,
            Some(v) => {
                if !v.eq_ignore_ascii_case("none") {
                    errors.push(format!(
                        "location type \"{identifier}\": invalid outpostteam {v:?}"
                    ));
                }
                OutpostTeam::None
            }
        };
        let biome_gate = match attr(el, "biomegate").map(str::trim) {
            Some(v) if v.eq_ignore_ascii_case("allow") => BiomeGate::Allow,
            Some(v) if v.eq_ignore_ascii_case("deny") => BiomeGate::Deny,
            Some(v) if v.eq_ignore_ascii_case("force") => BiomeGate::Force,
            other => {
                if let Some(v) = other {
                    errors.push(format!(
                        "location type \"{identifier}\": invalid BiomeGate {v:?}"
                    ));
                }
                if bool_attr(el, "allowasbiomegate", true) {
                    BiomeGate::Allow
                } else {
                    BiomeGate::Deny
                }
            }
        };
        let forced_name = attr(el, "forcelocationname")
            .or_else(|| attr(el, "name"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mut name_identifiers = id_list(el, "nameidentifiers");
        if name_identifiers.is_empty() {
            name_identifiers.push(identifier.clone());
        }
        let opt = |n: &str| {
            attr(el, n)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let mut area_settings: Vec<AreaSetting> = Vec::new();
        read_per_zone(el, "commonnessperzone", &identifier, errors, |zone, v| {
            if v <= 0.0 {
                return;
            }
            match area_settings
                .iter_mut()
                .find(|s| s.biome.is_none() && s.zone == Some(zone))
            {
                Some(s) => s.commonness = v,
                None => area_settings.push(AreaSetting {
                    zone: Some(zone),
                    biome: None,
                    min_count: None,
                    max_count: None,
                    commonness: v,
                    desired_position: None,
                }),
            }
        });
        read_per_zone(el, "mincountperzone", &identifier, errors, |zone, v| {
            let n = v as i32;
            if n <= 0 {
                return;
            }
            match area_settings
                .iter_mut()
                .find(|s| s.biome.is_none() && s.zone == Some(zone))
            {
                Some(s) => {
                    s.min_count = Some(n);
                    s.max_count = Some(n);
                }
                None => area_settings.push(AreaSetting {
                    zone: Some(zone),
                    biome: None,
                    min_count: Some(n),
                    max_count: Some(n),
                    commonness: 0.0,
                    desired_position: None,
                }),
            }
        });
        let mut change_rule_modifiers = Vec::new();
        let mut change_rules = Vec::new();
        for child in &el.children {
            if child.is("areasettings") {
                if let Some(s) = parse_area_setting(child, &identifier, errors) {
                    area_settings.push(s);
                }
            } else if child.is("changeto") {
                change_rules.push(super::type_change::ChangeRule::parse(
                    &identifier,
                    child,
                    errors,
                ));
                change_rule_modifiers.push(
                    child
                        .children
                        .iter()
                        .filter(|c| c.is("modifier") || c.is("requirement"))
                        .count(),
                );
            }
        }
        Self {
            numeric_id: 0,
            has_outpost: bool_attr(el, "hasoutpost", true),
            outpost_team,
            has_resources: bool_attr(el, "hasresources", true),
            biome_gate,
            force_as_start_outpost: bool_attr(el, "forceasstartoutpost", false),
            allow_in_random_levels: bool_attr(el, "allowinrandomlevels", true),
            disallow_location_type_changes: bool_attr(el, "disallowlocationtypechanges", false),
            refuse_docking: bool_attr(el, "alwaysrefuseautodocking", false),
            refuse_docking_first: bool_attr(el, "refuseautodockingonfirstvisit", false),
            docking_refuse_text: attr(el, "autodockingrefusetext")
                .filter(|t| !t.is_empty())
                .map(str::to_owned),
            beacon_station_chance: f32_attr(el, "beaconstationchance", 0.0, errors),
            faction: FactionSpec::parse(attr(el, "faction")),
            secondary_faction: FactionSpec::parse(attr(el, "secondaryfaction")),
            mission_identifiers: id_list(el, "missionidentifiers"),
            mission_tags: id_list(el, "missiontags"),
            mission_destination_preferability: f32_attr(
                el,
                "missiondestinationpreferability",
                1.0,
                errors,
            ),
            guarantee_as_mission_destination: bool_attr(
                el,
                "trytoguaranteeasmissiondestination",
                false,
            ),
            forced_store_identifiers: id_list(el, "forcedstoreidentifiers"),
            force_outpost_generation_params: opt("forceoutpostgenerationparams"),
            replace_in_radiation: opt("replaceinradiation"),
            replace_killed_characters_after: i32_attr(
                el,
                "replacekilledcharactersafter",
                5,
                errors,
            ),
            claimable: bool_attr(el, "allowclaimingwhenpopulationlow", true),
            insufficient_population_threshold: f32_attr(
                el,
                "insufficientpopulationthreshold",
                0.25,
                errors,
            ),
            forced_name,
            name_identifiers,
            name_file: opt("namefile"),
            force_type_name: opt("forcelocationtypename"),
            area_settings,
            change_rule_modifiers,
            change_rules,
            store: crate::store::StoreSettings::parse_type(el),
            ignore_generic_events: bool_attr(el, "ignoregenericevents", false),
            event_location_type: opt("eventlocationtype"),
            background_music: opt("backgroundmusiclocationtype"),
            sells_common_subs: bool_attr(el, "sellsubmarinessoldbyanyfaction", true),
            hireables: el
                .children
                .iter()
                .filter(|c| c.is("hireable"))
                .map(|c| HireableJob {
                    job: attr(c, "identifier").unwrap_or("").trim().to_owned(),
                    commonness: f32_attr(c, "commonness", 1.0, errors),
                    always_if_missing: bool_attr(c, "alwaysavailableifmissingfromcrew", false),
                })
                .collect(),
            valid_for_any_outpost: bool_attr(
                el,
                "isvalidforanyoutposteventormission",
                bool_attr(el, "isanyoutpost", bool_attr(el, "hasoutpost", true)),
            ),
            identifier,
        }
    }
}

/// Reads a legacy `"z: v, …"` attribute; a malformed entry stops reading it.
fn read_per_zone(
    el: &Element,
    name: &str,
    type_id: &str,
    errors: &mut Vec<String>,
    mut f: impl FnMut(i32, f32),
) {
    let Some(text) = attr(el, name) else { return };
    for entry in text.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let parsed = entry.split_once(':').and_then(|(z, v)| {
            let z = values::parse_i32(z.trim()).ok()?;
            let v = values::parse_f32(v.trim()).ok()?;
            Some((z, v))
        });
        match parsed {
            Some((z, v)) => f(z, v),
            None => {
                errors.push(format!(
                    "location type \"{type_id}\": malformed {name} entry {entry:?}"
                ));
                return;
            }
        }
    }
}

fn parse_area_setting(
    el: &Element,
    type_id: &str,
    errors: &mut Vec<String>,
) -> Option<AreaSetting> {
    let biome = attr(el, "biome")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let zone = attr(el, "zone")
        .map(|v| values::parse_i32(v).unwrap_or(0))
        .filter(|z| *z != 0);
    if biome.is_some() == zone.is_some() {
        errors.push(format!(
            "location type \"{type_id}\": an area setting needs exactly one of biome or zone"
        ));
        return None;
    }
    let count = |name: &str, errors: &mut Vec<String>| -> Option<i32> {
        attr(el, name).map(|v| {
            if v.contains(',') {
                errors.push(format!(
                    "location type \"{type_id}\": {name} {v:?} contains a comma"
                ));
            }
            values::parse_i32(v).unwrap_or(0)
        })
    };
    let (min_count, max_count) = match count("count", errors) {
        Some(n) => (Some(n), Some(n)),
        None => (count("mincount", errors), count("maxcount", errors)),
    };
    if let (Some(a), Some(b)) = (min_count, max_count)
        && a <= 0
        && b <= 0
    {
        tracing::warn!("location type \"{type_id}\": area setting with no positive count skipped");
        return None;
    }
    Some(AreaSetting {
        zone,
        biome,
        min_count,
        max_count,
        commonness: f32_attr(el, "commonness", 0.0, errors),
        desired_position: attr(el, "desiredposition").and_then(|v| values::parse_f32(v).ok()),
    })
}

// ---- biomes and level parameter sets ---------------------------------------------------------

// Biomes and level generation parameter sets are level generation's
// (`crate::level::params`, one implementation for both; §2.3, §2.5).

// ---- factions and outposts -----------------------------------------------------------------

/// A faction as the map uses it (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct FactionDef {
    /// Identifier.
    pub identifier: String,
    /// `controlledoutpostpercentage`.
    pub primary_percentage: f32,
    /// `secondarycontrolledoutpostpercentage`.
    pub secondary_percentage: f32,
    /// `startoutpost`.
    pub start_outpost: bool,
    /// `initialreputation`.
    pub initial_reputation: f32,
    /// `minreputation` (`store.md` §4.3).
    pub min_reputation: f32,
    /// `maxreputation`.
    pub max_reputation: f32,
    /// `menuorder`.
    pub menu_order: i32,
    /// `reputationrecoverythreshold` (`reputation.md` §4.6).
    pub recovery_threshold: f32,
    /// `reputationrecoveryperworldstep` (0 = no recovery).
    pub recovery_per_world_step: f32,
    /// `opposingfaction` (empty = none; `missions.md` §6.6).
    pub opposing_faction: String,
    /// `name` (else the text `faction.<id>`).
    pub name: Option<String>,
    /// The icon's colour.
    pub icon_color: [u8; 4],
    /// Missions the faction creates by itself (`missions.md` §4.6).
    pub automatic_missions: Vec<abyssal_content::factions::AutomaticMission>,
    /// NPCs the faction offers for hire (§9.3).
    pub hireables: Vec<abyssal_content::factions::HireableNpc>,
}

/// An outpost parameter set's end-location index (§2.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutpostEndIndex {
    /// Parameter set identifier.
    pub identifier: String,
    /// `ForceToEndLocationIndex` (−1 = none).
    pub force_to_end_location_index: i32,
}

// ---- the whole content -----------------------------------------------------------------------

/// Everything the map reads from content.
#[derive(Debug, Clone, Default)]
pub struct MapContent {
    /// The active map generation parameters.
    pub params: MapGenerationParams,
    /// Location types in collection (load) order.
    pub location_types: Vec<LocationTypeDef>,
    /// Biomes, level generation and cave parameter sets (collection
    /// order), shared with level generation.
    pub level: LevelGenContent,
    /// Factions in collection (load) order.
    pub factions: Vec<FactionDef>,
    /// Outpost parameter sets' end indices in collection order.
    pub outpost_end_indices: Vec<OutpostEndIndex>,
    /// Mission prefabs (loaded separately, [`MapContent::with_missions`]).
    pub missions: Arc<MissionContent>,
    /// The Home & Harbor DLC's own data; empty without it
    /// ([`MapContent::with_home_harbor`]).
    pub home_harbor: Arc<HomeHarbor>,
    /// The generators of items, by where a save says they stand.
    pub generators: Arc<Vec<(Origin, Element)>>,
    /// How skills grow ([`MapContent::with_skills`]).
    pub skills: SkillSettings,
    /// Content errors.
    pub errors: Vec<String>,
}

/// The root elements of the content files the map reads, in load order.
#[derive(Debug, Clone, Default)]
pub struct MapContentFiles<'a> {
    /// `MapGenerationParameters` files.
    pub map_params: Vec<&'a Element>,
    /// `LocationTypes` files.
    pub location_types: Vec<&'a Element>,
    /// `LevelGenerationParameters` files.
    pub level_params: Vec<&'a Element>,
    /// `CaveGenerationParameters` files.
    pub cave_params: Vec<&'a Element>,
    /// `Factions` files.
    pub factions: Vec<&'a Element>,
    /// `OutpostConfig` files.
    pub outpost_configs: Vec<&'a Element>,
}

/// Collects prefab elements: `<Override>` children replace an existing
/// prefab with the same identifier, a second base definition is an error.
fn collect_prefabs<T>(
    roots: &[&Element],
    mut parse: impl FnMut(&Element, &mut Vec<String>) -> Option<T>,
    id: impl Fn(&T) -> &str,
    errors: &mut Vec<String>,
) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    fn walk<T>(
        el: &Element,
        is_override: bool,
        parse: &mut impl FnMut(&Element, &mut Vec<String>) -> Option<T>,
        id: &impl Fn(&T) -> &str,
        out: &mut Vec<T>,
        errors: &mut Vec<String>,
    ) {
        for child in &el.children {
            if child.is("override") {
                walk(child, true, parse, id, out, errors);
                continue;
            }
            if child.is("clear") {
                errors.push("<Clear> in a map content file is not supported yet".to_owned());
                continue;
            }
            let Some(item) = parse(child, errors) else {
                continue;
            };
            match out.iter().position(|o| id_eq(id(o), id(&item))) {
                Some(i) if is_override => out[i] = item,
                Some(_) => errors.push(format!(
                    "\"{}\" is defined twice; try overriding",
                    id(&item)
                )),
                None => out.push(item),
            }
        }
    }
    for root in roots {
        walk(root, root.is("override"), &mut parse, &id, &mut out, errors);
    }
    out
}

impl MapContent {
    /// Builds the content from root elements in load order.
    pub fn build<'a>(files: &MapContentFiles<'a>) -> Self {
        let mut errors = Vec::new();
        let params = match files.map_params.last() {
            Some(root) => {
                let el = if root.is("override") {
                    root.children.first().unwrap_or(*root)
                } else {
                    *root
                };
                MapGenerationParams::parse(el, &mut errors)
            }
            None => {
                errors.push("no map generation parameters".to_owned());
                MapGenerationParams::default()
            }
        };
        let mut location_types = collect_prefabs(
            &files.location_types,
            |el, e| Some(LocationTypeDef::parse(el, e)),
            |t| t.identifier.as_str(),
            &mut errors,
        );
        let ids = assign_numeric_ids(location_types.iter().map(|t| t.identifier.as_str()));
        for (t, id) in location_types.iter_mut().zip(ids) {
            t.numeric_id = id;
        }

        // Load order = priority order of the files given here.
        let file = |(i, root): (usize, &&'a Element)| ContentFile { root, priority: i };
        let level_files: Vec<ContentFile<'_>> =
            files.level_params.iter().enumerate().map(file).collect();
        let cave_files: Vec<ContentFile<'_>> =
            files.cave_params.iter().enumerate().map(file).collect();
        let level = LevelGenContent::build(&level_files, &cave_files);
        errors.extend(level.errors.iter().map(|(_, e)| e.clone()));

        let sources: Vec<PrefabSource<'_>> = files
            .factions
            .iter()
            .enumerate()
            .map(|(i, root)| PrefabSource { root, priority: i })
            .collect();
        let prefabs = FactionPrefabs::build(&sources);
        errors.extend(prefabs.errors.iter().map(|(_, e)| e.clone()));
        let factions = prefabs
            .factions
            .iter()
            .map(|f| FactionDef {
                identifier: f.identifier.clone(),
                primary_percentage: f.controlled_outpost_percentage,
                secondary_percentage: f.secondary_controlled_outpost_percentage,
                start_outpost: f.start_outpost,
                initial_reputation: f.initial_reputation,
                min_reputation: f.min_reputation,
                max_reputation: f.max_reputation,
                menu_order: f.menu_order,
                recovery_threshold: f.recovery_threshold,
                recovery_per_world_step: f.recovery_per_world_step,
                opposing_faction: f.opposing_faction.clone(),
                name: f.name.clone(),
                icon_color: f.icon_color,
                automatic_missions: f.automatic_missions.clone(),
                hireables: f.hireables.clone(),
            })
            .collect();

        let outpost_end_indices = collect_prefabs(
            &files.outpost_configs,
            |el, e| {
                let identifier = attr(el, "identifier")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?;
                Some(OutpostEndIndex {
                    identifier: identifier.to_owned(),
                    force_to_end_location_index: i32_attr(el, "forcetoendlocationindex", -1, e),
                })
            },
            |o| o.identifier.as_str(),
            &mut errors,
        );

        for e in &errors {
            tracing::warn!("map content: {e}");
        }
        Self {
            params,
            location_types,
            level,
            factions,
            outpost_end_indices,
            missions: Arc::default(),
            home_harbor: Arc::default(),
            generators: Arc::default(),
            skills: SkillSettings::default(),
            errors,
        }
    }

    /// Builds the content from the load reports (load order).
    pub fn from_reports(reports: &[abyssal_content::PackageLoadReport]) -> Self {
        let roots = |kind: &str| -> Vec<&Element> {
            let mut out = Vec::new();
            for report in reports {
                for (entry, result) in &report.files {
                    if !entry.kind.eq_ignore_ascii_case(kind) {
                        continue;
                    }
                    if let Ok(loaded) = result
                        && let Some(doc) = &loaded.document
                    {
                        out.push(&doc.root);
                    }
                }
            }
            out
        };
        let mut content = Self::build(&MapContentFiles {
            map_params: roots("mapgenerationparameters"),
            location_types: roots("locationtypes"),
            level_params: Vec::new(),
            cave_params: Vec::new(),
            factions: roots("factions"),
            outpost_configs: roots("outpostconfig"),
        });
        // Level content with the packages' real priorities.
        content.level = LevelGenContent::from_reports(reports);
        content
            .errors
            .extend(content.level.errors.iter().map(|(_, e)| e.clone()));
        content
    }

    /// How skills grow.
    #[must_use]
    pub fn with_skills(mut self, skills: SkillSettings) -> Self {
        self.skills = skills;
        self
    }

    /// Adds the DLC's data, with the generators of `items`.
    #[must_use]
    pub fn with_home_harbor(mut self, mut data: HomeHarbor, items: &[Arc<ItemPrefab>]) -> Self {
        if data.resources.is_empty() {
            return self;
        }
        let names = items.iter();
        data.items = ItemCatalog::new(names.map(|i| (i.identifier.as_str(), i.tags.as_slice())));
        let mut generators = Vec::new();
        for item in items {
            let mut seen: Vec<&str> = Vec::new();
            for c in &item.components {
                let same = seen.iter().filter(|n| n.eq_ignore_ascii_case(&c.name));
                let index = same.count() as i32;
                seen.push(&c.name);
                if let Some(e) = c.element.child("resourcegenerator") {
                    let origin = Origin {
                        item: item.identifier.clone(),
                        component: c.name.clone(),
                        index,
                    };
                    generators.push((origin, e.clone()));
                }
            }
        }
        self.home_harbor = Arc::new(data);
        self.generators = Arc::new(generators);
        self
    }

    /// The definition of a saved generator.
    pub(crate) fn generator(&self, origin: &Origin) -> Option<Element> {
        let same = |o: &Origin| {
            id_eq(&o.item, &origin.item)
                && id_eq(&o.component, &origin.component)
                && o.index == origin.index
        };
        let found = self.generators.iter().find(|(o, _)| same(o));
        found.map(|(_, e)| e.clone())
    }

    /// The content with these mission prefabs.
    pub fn with_missions(mut self, missions: MissionContent) -> Self {
        self.missions = Arc::new(missions);
        self
    }

    /// A location type by identifier.
    pub fn location_type(&self, id: &str) -> Option<&LocationTypeDef> {
        self.location_types
            .iter()
            .find(|t| id_eq(&t.identifier, id))
    }

    /// Index of a location type by identifier.
    pub fn location_type_index(&self, id: &str) -> Option<usize> {
        self.location_types
            .iter()
            .position(|t| id_eq(&t.identifier, id))
    }

    /// A biome by identifier or old identifier.
    pub fn biome(&self, id: &str) -> Option<&Biome> {
        self.level.biome(id).map(|b| &**b)
    }

    /// A level parameter set by identifier or old identifier.
    pub fn level_params_by_id(&self, id: &str) -> Option<&LevelGenerationParams> {
        self.level.params(id).map(|p| &**p)
    }

    /// A faction by identifier.
    pub fn faction(&self, id: &str) -> Option<&FactionDef> {
        self.factions.iter().find(|f| id_eq(&f.identifier, id))
    }

    /// Location type indices in identifier order (§2.7).
    pub fn types_by_identifier(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.location_types.len()).collect();
        v.sort_by(|a, b| {
            cmp_identifier(
                &self.location_types[*a].identifier,
                &self.location_types[*b].identifier,
            )
        });
        v
    }

    /// Biome indices in identifier order (§2.7).
    pub fn biomes_by_identifier(&self) -> Vec<usize> {
        let biomes = &self.level.biomes;
        let mut v: Vec<usize> = (0..biomes.len()).collect();
        v.sort_by(|a, b| cmp_identifier(&biomes[*a].identifier, &biomes[*b].identifier));
        v
    }

    /// Biome indices in numeric-id order.
    pub fn biomes_by_numeric_id(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.level.biomes.len()).collect();
        v.sort_by_key(|i| self.level.biomes[*i].numeric_id);
        v
    }

    /// Location type indices in numeric-id order.
    pub fn types_by_numeric_id(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.location_types.len()).collect();
        v.sort_by_key(|i| self.location_types[*i].numeric_id);
        v
    }

    /// Faction indices in identifier order (§2.7).
    pub fn factions_by_identifier(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.factions.len()).collect();
        v.sort_by(|a, b| {
            cmp_identifier(&self.factions[*a].identifier, &self.factions[*b].identifier)
        });
        v
    }

    /// Biome at map x for location creation (§3.2): zone index clamped to
    /// `1…DifficultyZones − 1`, first biome in identifier order allowing it.
    pub fn biome_at(&self, x: f32) -> Option<usize> {
        let p = &self.params;
        let z = ((x / p.zone_width()).floor() as i32 + 1).clamp(1, (p.difficulty_zones - 1).max(1));
        self.biomes_by_identifier()
            .into_iter()
            .find(|i| self.level.biomes[*i].allowed_zones.contains(&z))
    }

    /// The first end biome in numeric-id order.
    pub fn end_biome(&self) -> Option<usize> {
        self.biomes_by_numeric_id()
            .into_iter()
            .find(|i| self.level.biomes[*i].is_end_biome)
    }
}
