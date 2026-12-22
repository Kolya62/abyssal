// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level generation content: parameter sets, biomes and cave parameter sets
//! (with their `[Serialize]` defaults, order-dependent clamps and numeric
//! ids), the parameter choice (`GetRandom`) and the cave pick.
//!
//! Rules: `docs/specs/level-generation.md` §2.2–§2.5; attribute value forms
//! `docs/specs/xml-reading.md` §2, §4; prefab overrides
//! `docs/specs/content-packages.md` §5.2.

use abyssal_core::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::math::{IPoint, Vec2, clamp, clamp_i};
use abyssal_core::random::{MtRandom, string_to_int, weighted_index};

use super::rng::LevelRng;

/// Level type of a parameter set or level data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LevelType {
    /// A route between two map locations.
    #[default]
    LocationConnection,
    /// A location's own level.
    Outpost,
}

impl LevelType {
    /// The enum name as written in saves.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LocationConnection => "LocationConnection",
            Self::Outpost => "Outpost",
        }
    }

    /// Parses the enum name ignoring case, or its numeric value.
    pub fn parse(v: &str) -> Option<Self> {
        let t = v.trim();
        if t.eq_ignore_ascii_case("locationconnection") || t == "0" {
            Some(Self::LocationConnection)
        } else if t.eq_ignore_ascii_case("outpost") || t == "1" {
            Some(Self::Outpost)
        } else {
            None
        }
    }
}

/// Identifier equality: ASCII case ignored, else full lower-casing.
pub fn id_eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || (a.to_lowercase() == b.to_lowercase())
}

/// The numeric id hash of an identifier (`xml-reading.md` §4.8), before
/// the collision bump.
pub fn identifier_hash(identifier: &str) -> u32 {
    abyssal_content::prefabs::recipes::identifier_hash(identifier)
}

/// Numeric ids in load order with the collision bump.
pub fn assign_numeric_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<u32> {
    let mut used = HashSet::default();
    ids.map(|id| {
        let mut n = identifier_hash(id);
        while !used.insert(n) {
            tracing::warn!("numeric id {n} of \"{id}\" collides; using the next one");
            n = n.wrapping_add(1);
        }
        n
    })
    .collect()
}

// ---- [Serialize] value forms (xml-reading.md §4) -------------------------------------------

fn ser_int(v: &str) -> Option<i32> {
    v.trim().parse::<i32>().ok()
}

fn ser_float(v: &str) -> Option<f32> {
    let t = v.trim();
    if t.is_empty()
        || t.chars()
            .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
        || t.contains(',')
    {
        return None;
    }
    t.parse::<f32>().ok()
}

fn ser_bool(v: &str) -> bool {
    values::parse_serialized_bool(v)
}

/// Point: two permissive components, a bad component is 0; another count
/// is an error and zero.
fn ser_point(v: &str, errors: &mut Vec<String>) -> IPoint {
    let parts: Vec<i32> = v
        .split(',')
        .map(|c| values::parse_i32(c).unwrap_or(0))
        .collect();
    match parts.as_slice() {
        [x, y] => IPoint::new(*x, *y),
        _ => {
            errors.push(format!("invalid point value {v:?}"));
            IPoint::default()
        }
    }
}

fn ser_vec2(v: &str, errors: &mut Vec<String>) -> Vec2 {
    match values::parse_vec2(v) {
        Ok([x, y]) => Vec2::new(x, y),
        Err(e) => {
            errors.push(e.to_string());
            Vec2::ZERO
        }
    }
}

// ---- parameter sets (§2.2) -----------------------------------------------------------------

/// One level generation parameter set (§2.2): the attributes generation
/// reads. Rendering-only attributes (colours, sprites) live in
/// `abyssal_content::levels`.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // fields are named after the data-format attributes
pub struct LevelGenerationParams {
    /// `identifier`, else the element name.
    pub identifier: String,
    /// `oldidentifier`.
    pub old_identifier: Option<String>,
    /// Numeric id (`xml-reading.md` §4.8), assigned by the registry.
    pub numeric_id: u32,
    /// `biomes` without `any`.
    pub biomes: Vec<String>,
    /// `biomes` contained `any`.
    pub any_biome: bool,
    pub level_type: LevelType,
    pub is_pvp_level: bool,
    pub commonness: f32,
    pub transition_from_previous_biome: bool,
    pub min_level_difficulty: f32,
    pub max_level_difficulty: f32,
    pub start_position: Vec2,
    pub end_position: Vec2,
    pub force_outpost_position: Vec2,
    pub create_hole_next_to_end: bool,
    pub bottom_hole_probability: f32,
    pub min_width: i32,
    pub max_width: i32,
    pub height: i32,
    pub initial_depth_min: i32,
    pub initial_depth_max: i32,
    pub no_level_geometry: bool,
    pub voronoi_site_interval: IPoint,
    pub voronoi_site_variance: IPoint,
    pub cell_subdivision_length: f32,
    pub cell_rounding_amount: f32,
    pub cell_irregularity: f32,
    pub min_tunnel_radius: i32,
    pub side_tunnel_count: IPoint,
    pub side_tunnel_variance: f32,
    pub min_side_tunnel_radius: IPoint,
    pub main_path_node_interval_range: IPoint,
    pub main_path_variance: f32,
    pub level_object_amount: i32,
    pub background_creature_amount: i32,
    pub cave_count: i32,
    pub floating_ice_chunk_count: i32,
    pub island_count: i32,
    pub ice_spire_count: i32,
    pub create_hole_to_abyss: bool,
    pub abyss_island_count: i32,
    pub abyss_island_size_min: IPoint,
    pub abyss_island_size_max: IPoint,
    pub abyss_island_cave_probability: f32,
    pub sea_floor_depth: i32,
    pub sea_floor_variance: i32,
    pub mountain_count_min: i32,
    pub mountain_count_max: i32,
    pub mountain_height_min: i32,
    pub mountain_height_max: i32,
    pub ruin_count: i32,
    pub min_ruin_count: i32,
    pub max_ruin_count: i32,
    pub ruin_spawn_probability: f32,
    pub min_wreck_count: i32,
    pub max_wreck_count: i32,
    pub min_corpse_count: i32,
    pub max_corpse_count: i32,
    pub husk_probability: f32,
    pub thalamus_probability: f32,
    pub wreck_hull_flooding_chance: f32,
    pub wreck_flooding_hull_min_water_percentage: f32,
    pub wreck_flooding_hull_max_water_percentage: f32,
    pub force_beacon_station: String,
    /// `ItemCount`: cap of the resources at path points
    /// (`level-resources.md` §1.1; so are the next seven).
    pub item_count: i32,
    pub resource_interval_range: IPoint,
    pub cave_resource_interval_range: IPoint,
    pub resource_cluster_size_range: IPoint,
    pub resource_spawn_chance: f32,
    pub cave_resource_spawn_chance: f32,
    pub abyss_resource_clusters_min: i32,
    pub abyss_resource_clusters_max: i32,
    pub wall_texture_size: f32,
    pub wall_edge_texture_width: f32,
    pub wall_edge_expand_outwards_amount: f32,
    pub wall_edge_expand_inwards_amount: f32,
    pub wall_texture_expand_inwards_amount: f32,
    /// `WallColor` (RGBA; render meshes §19).
    pub wall_color: [u8; 4],
}

impl Default for LevelGenerationParams {
    /// Every `[Serialize]` default of §2.2.
    fn default() -> Self {
        Self {
            identifier: String::new(),
            old_identifier: None,
            numeric_id: 0,
            biomes: Vec::new(),
            any_biome: false,
            level_type: LevelType::LocationConnection,
            is_pvp_level: false,
            commonness: 100.0,
            transition_from_previous_biome: false,
            min_level_difficulty: 0.0,
            max_level_difficulty: 100.0,
            start_position: Vec2::new(0.0, 0.0),
            end_position: Vec2::new(1.0, 0.0),
            force_outpost_position: Vec2::ZERO,
            create_hole_next_to_end: true,
            bottom_hole_probability: 0.4,
            min_width: 100_000,
            max_width: 100_000,
            height: 50_000,
            initial_depth_min: 80_000,
            initial_depth_max: 80_000,
            no_level_geometry: false,
            voronoi_site_interval: IPoint::new(3000, 3000),
            voronoi_site_variance: IPoint::new(700, 700),
            cell_subdivision_length: 5000.0,
            cell_rounding_amount: 0.5,
            cell_irregularity: 0.1,
            min_tunnel_radius: 6500,
            side_tunnel_count: IPoint::new(0, 1),
            side_tunnel_variance: 0.5,
            min_side_tunnel_radius: IPoint::new(2000, 6000),
            main_path_node_interval_range: IPoint::new(5000, 10000),
            main_path_variance: 0.5,
            level_object_amount: 1000,
            background_creature_amount: 80,
            cave_count: 5,
            floating_ice_chunk_count: 0,
            island_count: 0,
            ice_spire_count: 0,
            create_hole_to_abyss: true,
            abyss_island_count: 5,
            abyss_island_size_min: IPoint::new(4000, 7000),
            abyss_island_size_max: IPoint::new(8000, 10000),
            abyss_island_cave_probability: 0.5,
            sea_floor_depth: -300_000,
            sea_floor_variance: 1000,
            mountain_count_min: 0,
            mountain_count_max: 0,
            mountain_height_min: 1000,
            mountain_height_max: 5000,
            ruin_count: 1,
            min_ruin_count: 0,
            max_ruin_count: 0,
            ruin_spawn_probability: 1.0,
            min_wreck_count: 1,
            max_wreck_count: 1,
            min_corpse_count: 1,
            max_corpse_count: 5,
            husk_probability: 0.0,
            thalamus_probability: 0.0,
            wreck_hull_flooding_chance: 0.5,
            wreck_flooding_hull_min_water_percentage: 0.1,
            wreck_flooding_hull_max_water_percentage: 1.0,
            force_beacon_station: String::new(),
            item_count: 100,
            resource_interval_range: IPoint::new(19_200, 38_400),
            cave_resource_interval_range: IPoint::new(9_600, 19_200),
            resource_cluster_size_range: IPoint::new(3, 6),
            resource_spawn_chance: 0.3,
            cave_resource_spawn_chance: 1.0,
            abyss_resource_clusters_min: 10,
            abyss_resource_clusters_max: 40,
            wall_texture_size: 2048.0,
            wall_edge_texture_width: 2048.0,
            wall_edge_expand_outwards_amount: 120.0,
            wall_edge_expand_inwards_amount: 1000.0,
            wall_texture_expand_inwards_amount: 1000.0,
            wall_color: [255; 4],
        }
    }
}

fn clamp01(v: Vec2) -> Vec2 {
    Vec2::new(clamp(v.x, 0.0, 1.0), clamp(v.y, 0.0, 1.0))
}

impl LevelGenerationParams {
    /// Reads a parameter set element: defaults first, then every attribute
    /// in document order (so clamps see the values set so far, §2.2).
    /// Problems are pushed to `errors`.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut p = Self {
            identifier: el
                .attr("identifier")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&el.name)
                .to_owned(),
            old_identifier: el
                .attr("oldidentifier")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            ..Self::default()
        };
        if let Some(list) = el.attr("biomes") {
            for b in values::identifier_list(list) {
                if b.eq_ignore_ascii_case("any") {
                    p.any_biome = true;
                } else {
                    p.biomes.push(b.to_owned());
                }
            }
        }
        for (name, value) in &el.attributes {
            p.apply(&name.to_ascii_lowercase(), value, errors);
        }
        p
    }

    fn apply(&mut self, name: &str, v: &str, errors: &mut Vec<String>) {
        macro_rules! int {
            ($field:ident) => {
                if let Some(n) = ser_int(v) {
                    self.$field = n;
                }
            };
        }
        macro_rules! float {
            ($field:ident) => {
                if let Some(n) = ser_float(v) {
                    self.$field = n;
                }
            };
        }
        match name {
            "type" => match LevelType::parse(v) {
                Some(t) => self.level_type = t,
                None => errors.push(format!("{}: invalid Type {v:?}", self.identifier)),
            },
            "ispvplevel" => self.is_pvp_level = ser_bool(v),
            "commonness" => float!(commonness),
            "transitionfrompreviousbiome" => self.transition_from_previous_biome = ser_bool(v),
            "minleveldifficulty" => float!(min_level_difficulty),
            "maxleveldifficulty" => float!(max_level_difficulty),
            "startposition" => self.start_position = clamp01(ser_vec2(v, errors)),
            "endposition" => self.end_position = clamp01(ser_vec2(v, errors)),
            "forceoutpostposition" => self.force_outpost_position = clamp01(ser_vec2(v, errors)),
            "createholenexttoend" => self.create_hole_next_to_end = ser_bool(v),
            "bottomholeprobability" => {
                if let Some(n) = ser_float(v) {
                    self.bottom_hole_probability = clamp(n, 0.0, 1.0);
                }
            }
            "minwidth" | "maxwidth" | "height" => {
                if let Some(n) = ser_int(v) {
                    let n = clamp_i(n, 2000, 1_000_000);
                    match name {
                        "minwidth" => self.min_width = n,
                        "maxwidth" => self.max_width = n,
                        _ => self.height = n,
                    }
                }
            }
            "initialdepthmin" => {
                if let Some(n) = ser_int(v) {
                    self.initial_depth_min = n.max(0);
                }
            }
            "initialdepthmax" => {
                if let Some(n) = ser_int(v) {
                    self.initial_depth_max = n.max(self.initial_depth_min);
                }
            }
            "nolevelgeometry" => self.no_level_geometry = ser_bool(v),
            "voronoisiteinterval" => {
                let p = ser_point(v, errors);
                self.voronoi_site_interval = IPoint::new(
                    clamp_i(p.x, 100, self.min_width / 2),
                    clamp_i(p.y, 100, self.height / 2),
                );
            }
            "voronoisitevariance" => {
                let p = ser_point(v, errors);
                self.voronoi_site_variance = IPoint::new(
                    clamp_i(p.x, 0, self.voronoi_site_interval.x),
                    clamp_i(p.y, 0, self.voronoi_site_interval.y),
                );
            }
            "cellsubdivisionlength" => {
                if let Some(n) = ser_float(v) {
                    self.cell_subdivision_length = n.max(10.0);
                }
            }
            "cellroundingamount" => {
                if let Some(n) = ser_float(v) {
                    self.cell_rounding_amount = clamp(n, 0.0, 1.0);
                }
            }
            "cellirregularity" => {
                if let Some(n) = ser_float(v) {
                    self.cell_irregularity = clamp(n, 0.0, 1.0);
                }
            }
            "mintunnelradius" => int!(min_tunnel_radius),
            "sidetunnelcount" => self.side_tunnel_count = ser_point(v, errors),
            "sidetunnelvariance" => float!(side_tunnel_variance),
            "minsidetunnelradius" => self.min_side_tunnel_radius = ser_point(v, errors),
            "mainpathnodeintervalrange" => {
                let p = ser_point(v, errors);
                let half = self.min_width / 2;
                let x = clamp_i(p.x, 100, half);
                self.main_path_node_interval_range = IPoint::new(x, clamp_i(p.y, x, half));
            }
            "mainpathvariance" => float!(main_path_variance),
            "levelobjectamount" => int!(level_object_amount),
            "backgroundcreatureamount" => int!(background_creature_amount),
            "cavecount" => {
                if let Some(n) = ser_int(v) {
                    self.cave_count = clamp_i(n, 0, 100);
                }
            }
            "floatingicechunkcount" => int!(floating_ice_chunk_count),
            "islandcount" => int!(island_count),
            "icespirecount" => int!(ice_spire_count),
            "createholetoabyss" => self.create_hole_to_abyss = ser_bool(v),
            "abyssislandcount" => int!(abyss_island_count),
            "abyssislandsizemin" => self.abyss_island_size_min = ser_point(v, errors),
            "abyssislandsizemax" => self.abyss_island_size_max = ser_point(v, errors),
            "abyssislandcaveprobability" => float!(abyss_island_cave_probability),
            "seafloordepth" => {
                if let Some(n) = ser_int(v) {
                    self.sea_floor_depth = clamp_i(n, -1_000_000, 0);
                }
            }
            "seafloorvariance" => int!(sea_floor_variance),
            "mountaincountmin" | "mountaincountmax" | "mountainheightmin" | "mountainheightmax" => {
                if let Some(n) = ser_int(v) {
                    let n = n.max(0);
                    match name {
                        "mountaincountmin" => self.mountain_count_min = n,
                        "mountaincountmax" => self.mountain_count_max = n,
                        "mountainheightmin" => self.mountain_height_min = n,
                        _ => self.mountain_height_max = n,
                    }
                }
            }
            "ruincount" => int!(ruin_count),
            "minruincount" => int!(min_ruin_count),
            "maxruincount" => int!(max_ruin_count),
            "ruinspawnprobability" => float!(ruin_spawn_probability),
            "minwreckcount" => int!(min_wreck_count),
            "maxwreckcount" => int!(max_wreck_count),
            "mincorpsecount" => int!(min_corpse_count),
            "maxcorpsecount" => int!(max_corpse_count),
            "huskprobability" => float!(husk_probability),
            "thalamusprobability" => float!(thalamus_probability),
            "wreckhullfloodingchance" => float!(wreck_hull_flooding_chance),
            "wreckfloodinghullminwaterpercentage" => {
                float!(wreck_flooding_hull_min_water_percentage)
            }
            "wreckfloodinghullmaxwaterpercentage" => {
                float!(wreck_flooding_hull_max_water_percentage)
            }
            "forcebeaconstation" => self.force_beacon_station = v.to_owned(),
            "itemcount" => int!(item_count),
            "resourceintervalrange" => self.resource_interval_range = ser_point(v, errors),
            "caveresourceintervalrange" => {
                self.cave_resource_interval_range = ser_point(v, errors);
            }
            "resourceclustersizerange" => {
                self.resource_cluster_size_range = ser_point(v, errors);
            }
            "resourcespawnchance" => float!(resource_spawn_chance),
            "caveresourcespawnchance" => float!(cave_resource_spawn_chance),
            "abyssresourceclustersmin" => int!(abyss_resource_clusters_min),
            "abyssresourceclustersmax" => int!(abyss_resource_clusters_max),
            "walltexturesize" => float!(wall_texture_size),
            "walledgetexturewidth" => float!(wall_edge_texture_width),
            "walledgeexpandoutwardsamount" => float!(wall_edge_expand_outwards_amount),
            "walledgeexpandinwardsamount" => float!(wall_edge_expand_inwards_amount),
            "walltextureexpandinwardsamount" => float!(wall_texture_expand_inwards_amount),
            "wallcolor" => self.wall_color = abyssal_xml::color::parse_color_or_white(v),
            _ => {}
        }
    }

    /// True if the set lists `biome` by identifier (letter case ignored).
    pub fn lists_biome(&self, biome: &str) -> bool {
        self.biomes.iter().any(|b| id_eq(b, biome))
    }

    /// `LevelGenParams` check value: the numeric id as a signed int.
    pub fn check_value(&self) -> i32 {
        self.numeric_id as i32
    }
}

// ---- biomes (§2.4) -------------------------------------------------------------------------

/// A biome: the fields level generation, level data and the campaign map
/// use (§2.4; `campaign-map.md` §2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Biome {
    /// `identifier` (else `name`).
    pub identifier: String,
    /// `oldidentifier`.
    pub old_identifier: Option<String>,
    /// Numeric id.
    pub numeric_id: u32,
    /// `endbiome`.
    pub is_end_biome: bool,
    /// `endbiomelocationcount` (at least 1).
    pub end_biome_location_count: i32,
    /// `AllowedZones` (default 1–9).
    pub allowed_zones: Vec<i32>,
    /// `MinDifficulty`.
    pub min_difficulty: f32,
    /// `MaxDifficulty`.
    pub max_difficulty: f32,
    /// `ExperienceFromMissionRewards`: experience per mark of a mission's
    /// reward (`missions.md` §2.8, §6.6).
    pub mission_experience: f32,
}

impl Biome {
    /// Reads a biome element.
    pub fn parse(el: &Element, errors: &mut Vec<String>) -> Self {
        let identifier = match el
            .attr("identifier")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(i) => i.to_owned(),
            None => {
                errors.push(format!("biome on line {} has no identifier", el.line));
                el.attr("name").unwrap_or("").trim().to_owned()
            }
        };
        let mut f = |n: &str, d: f32| match el.attr(n) {
            None => d,
            Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
                errors.push(format!("<{}> {n}: {e}", el.name));
                d
            }),
        };
        let min_difficulty = f("mindifficulty", 0.0);
        let max_difficulty = f("maxdifficulty", 100.0);
        // Matches original behaviour: the default grows with the biome's
        // minimum difficulty (`missions.md` §2.8).
        let mission_experience = f(
            "experiencefrommissionrewards",
            0.09 + min_difficulty * 0.25 / 100.0,
        );
        let end_biome_location_count = match el.attr("endbiomelocationcount") {
            None => 1,
            Some(v) => values::parse_i32(v).unwrap_or_else(|e| {
                errors.push(format!("<{}> endbiomelocationcount: {e}", el.name));
                1
            }),
        }
        .max(1);
        let allowed_zones = el.attr("allowedzones").map_or_else(
            || (1..=9).collect(),
            |v| {
                values::identifier_list(v)
                    .map(|s| values::parse_i32(s).unwrap_or(0))
                    .collect()
            },
        );
        Self {
            identifier,
            old_identifier: el
                .attr("oldidentifier")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            numeric_id: 0,
            is_end_biome: el
                .attr("endbiome")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
            end_biome_location_count,
            allowed_zones,
            min_difficulty,
            max_difficulty,
            mission_experience,
        }
    }

    /// True for this identifier or the old identifier.
    pub fn is(&self, id: &str) -> bool {
        id_eq(&self.identifier, id) || self.old_identifier.as_deref().is_some_and(|o| id_eq(o, id))
    }

    /// `MaxDifficulty − 0.1` (float), the "adjusted max".
    pub fn adjusted_max_difficulty(&self) -> f32 {
        self.max_difficulty - 0.1
    }

    /// Largest allowed zone.
    pub fn max_zone(&self) -> i32 {
        self.allowed_zones.iter().copied().max().unwrap_or(0)
    }
}

// ---- cave parameters (§2.5) ----------------------------------------------------------------

/// One cave parameter set (§2.5).
#[derive(Debug, Clone, PartialEq)]
pub struct CaveGenerationParams {
    /// `identifier`.
    pub identifier: String,
    /// Numeric id.
    pub numeric_id: u32,
    /// `Commonness`.
    pub commonness: f32,
    /// `MinWidth`.
    pub min_width: i32,
    /// `MaxWidth`.
    pub max_width: i32,
    /// `MinHeight`.
    pub min_height: i32,
    /// `MaxHeight`.
    pub max_height: i32,
    /// `MinBranchCount`.
    pub min_branch_count: i32,
    /// `MaxBranchCount`.
    pub max_branch_count: i32,
    /// `LevelObjectAmount`.
    pub level_object_amount: i32,
    /// `DestructibleWallRatio`.
    pub destructible_wall_ratio: f32,
    /// `overridecommonness` entries: lower-cased level type key → value;
    /// the first entry per key wins.
    pub override_commonness: Vec<(String, f32)>,
}

impl Default for CaveGenerationParams {
    fn default() -> Self {
        Self {
            identifier: String::new(),
            numeric_id: 0,
            commonness: 1.0,
            min_width: 8000,
            max_width: 10000,
            min_height: 8000,
            max_height: 10000,
            min_branch_count: 2,
            max_branch_count: 4,
            level_object_amount: 50,
            destructible_wall_ratio: 0.1,
            override_commonness: Vec::new(),
        }
    }
}

impl CaveGenerationParams {
    /// Reads a `Cave` element (attributes in document order, §2.5).
    pub fn parse(el: &Element) -> Self {
        let mut p = Self {
            identifier: el.attr("identifier").unwrap_or("").trim().to_owned(),
            ..Self::default()
        };
        for (name, v) in &el.attributes {
            match name.to_ascii_lowercase().as_str() {
                "commonness" => {
                    if let Some(n) = ser_float(v) {
                        p.commonness = n;
                    }
                }
                "minwidth" => {
                    if let Some(n) = ser_int(v) {
                        p.min_width = n.max(1000);
                    }
                }
                "maxwidth" => {
                    if let Some(n) = ser_int(v) {
                        p.max_width = n.max(p.min_width);
                    }
                }
                "minheight" => {
                    if let Some(n) = ser_int(v) {
                        p.min_height = n.max(1000);
                    }
                }
                "maxheight" => {
                    if let Some(n) = ser_int(v) {
                        p.max_height = n.max(p.min_height);
                    }
                }
                "minbranchcount" => {
                    if let Some(n) = ser_int(v) {
                        p.min_branch_count = n.max(0);
                    }
                }
                "maxbranchcount" => {
                    if let Some(n) = ser_int(v) {
                        p.max_branch_count = n.max(p.min_branch_count);
                    }
                }
                "levelobjectamount" => {
                    if let Some(n) = ser_int(v) {
                        p.level_object_amount = n;
                    }
                }
                "destructiblewallratio" => {
                    if let Some(n) = ser_float(v) {
                        p.destructible_wall_ratio = n;
                    }
                }
                _ => {}
            }
        }
        for child in el.children_named("overridecommonness") {
            let key = child.attr("leveltype").unwrap_or("").trim().to_lowercase();
            let value = child
                .attr("commonness")
                .and_then(|v| values::parse_f32(v).ok())
                .unwrap_or(1.0);
            if !p.override_commonness.iter().any(|(k, _)| *k == key) {
                p.override_commonness.push((key, value));
            }
        }
        p
    }

    fn override_for(&self, key: &str) -> Option<f32> {
        let key = key.to_lowercase();
        self.override_commonness
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    }

    /// Commonness in a level (§2.5): `abyss` = for an abyss island cave.
    pub fn commonness_in(&self, params: &LevelGenerationParams, biome: &str, abyss: bool) -> f32 {
        if !params.identifier.is_empty() {
            let key = if abyss { "abyss" } else { &params.identifier };
            if let Some(v) = self.override_for(key) {
                return v;
            }
        }
        self.override_for(biome).unwrap_or(self.commonness)
    }
}

/// Picks cave parameters (§2.5) from sets sorted by numeric id: the first
/// without a draw when every commonness ≤ 0, else a weighted pick.
pub fn pick_cave(
    caves: &[Arc<CaveGenerationParams>],
    params: &LevelGenerationParams,
    biome: &str,
    abyss: bool,
    rng: &mut LevelRng<'_>,
) -> Option<Arc<CaveGenerationParams>> {
    let mut sorted: Vec<&Arc<CaveGenerationParams>> = caves.iter().collect();
    sorted.sort_by_key(|c| c.numeric_id);
    let weights: Vec<f32> = sorted
        .iter()
        .map(|c| c.commonness_in(params, biome, abyss))
        .collect();
    if weights.iter().all(|w| *w <= 0.0) {
        return sorted.first().map(|c| Arc::clone(c));
    }
    rng.weighted(&weights, "cave.params")
        .map(|i| Arc::clone(sorted[i]))
}

// ---- registry ------------------------------------------------------------------------------

/// The level generation content of the enabled packages.
#[derive(Debug, Clone, Default)]
pub struct LevelGenContent {
    /// Parameter sets in prefab (first definition) order.
    pub params: Vec<Arc<LevelGenerationParams>>,
    /// Biomes in prefab order.
    pub biomes: Vec<Arc<Biome>>,
    /// Cave parameter sets in prefab order.
    pub caves: Vec<Arc<CaveGenerationParams>>,
    /// Content errors with the package priority.
    pub errors: Vec<(usize, String)>,
}

/// One content file: its root element and the package priority (0 =
/// highest).
#[derive(Debug, Clone, Copy)]
pub struct ContentFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package priority (lower index = higher priority).
    pub priority: usize,
}

struct Candidate<'a> {
    el: &'a Element,
    priority: usize,
    is_override: bool,
    key: String,
}

/// The active element per identifier (`content-packages.md` §5.2).
fn resolve<'a>(
    candidates: Vec<Candidate<'a>>,
    floor: Option<usize>,
    what: &str,
    errors: &mut Vec<(usize, String)>,
) -> Vec<(&'a Element, usize)> {
    let mut order: Vec<String> = Vec::new();
    let mut chosen: HashMap<String, Candidate<'a>> = HashMap::default();
    for c in candidates {
        if floor.is_some_and(|f| c.priority < f) {
            continue;
        }
        match chosen.get(&c.key) {
            None => {
                order.push(c.key.clone());
                chosen.insert(c.key.clone(), c);
            }
            Some(existing) => {
                if c.is_override {
                    if !existing.is_override || c.priority < existing.priority {
                        chosen.insert(c.key.clone(), c);
                    }
                } else if !existing.is_override {
                    errors.push((
                        c.priority,
                        format!("{what} \"{}\" already exists; try overriding", c.key),
                    ));
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|k| chosen.remove(&k).map(|c| (c.el, c.priority)))
        .collect()
}

impl LevelGenContent {
    /// Builds the registry from `LevelGenerationParameters` files and
    /// `CaveGenerationParameters` files.
    pub fn build(level_files: &[ContentFile<'_>], cave_files: &[ContentFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut sets = Vec::new();
        let mut biomes = Vec::new();
        let mut floor: Option<usize> = None;
        for f in level_files {
            let mut clears = false;
            for child in &f.root.children {
                collect_level_child(
                    child,
                    f.priority,
                    false,
                    &mut sets,
                    &mut biomes,
                    &mut clears,
                );
            }
            if clears {
                floor = Some(floor.map_or(f.priority, |x| x.max(f.priority)));
            }
        }
        let mut errors = Vec::new();
        let mut params: Vec<LevelGenerationParams> =
            resolve(sets, floor, "level generation parameters", &mut errors)
                .into_iter()
                .map(|(el, prio)| {
                    let mut e = Vec::new();
                    let p = LevelGenerationParams::parse(el, &mut e);
                    errors.extend(e.into_iter().map(|m| (prio, m)));
                    p
                })
                .collect();
        let ids = assign_numeric_ids(params.iter().map(|p| p.identifier.as_str()));
        for (p, id) in params.iter_mut().zip(ids) {
            p.numeric_id = id;
        }
        let mut biome_list: Vec<Biome> = resolve(biomes, floor, "biome", &mut errors)
            .into_iter()
            .map(|(el, prio)| {
                let mut e = Vec::new();
                let b = Biome::parse(el, &mut e);
                errors.extend(e.into_iter().map(|m| (prio, m)));
                b
            })
            .collect();
        let ids = assign_numeric_ids(biome_list.iter().map(|b| b.identifier.as_str()));
        for (b, id) in biome_list.iter_mut().zip(ids) {
            b.numeric_id = id;
        }
        let mut caves = Vec::new();
        let mut cave_floor: Option<usize> = None;
        for f in cave_files {
            let mut clears = false;
            collect_caves(f.root, f.priority, false, &mut caves, &mut clears);
            if clears {
                cave_floor = Some(cave_floor.map_or(f.priority, |x| x.max(f.priority)));
            }
        }
        let mut cave_list: Vec<CaveGenerationParams> =
            resolve(caves, cave_floor, "cave generation parameters", &mut errors)
                .into_iter()
                .map(|(el, _)| CaveGenerationParams::parse(el))
                .collect();
        let ids = assign_numeric_ids(cave_list.iter().map(|c| c.identifier.as_str()));
        for (c, id) in cave_list.iter_mut().zip(ids) {
            c.numeric_id = id;
        }
        out.params = params.into_iter().map(Arc::new).collect();
        out.biomes = biome_list.into_iter().map(Arc::new).collect();
        out.caves = cave_list.into_iter().map(Arc::new).collect();
        out.errors = errors;
        out
    }

    /// Builds the registry from loaded packages.
    pub fn from_reports(reports: &[abyssal_content::PackageLoadReport]) -> Self {
        let mut level = Vec::new();
        let mut cave = Vec::new();
        for report in reports {
            for (entry, result) in &report.files {
                let is_level = entry.kind.eq_ignore_ascii_case("levelgenerationparameters");
                let is_cave = entry.kind.eq_ignore_ascii_case("cavegenerationparameters");
                if !is_level && !is_cave {
                    continue;
                }
                let Ok(loaded) = result else { continue };
                let Some(doc) = &loaded.document else {
                    continue;
                };
                let file = ContentFile {
                    root: &doc.root,
                    priority: report.package,
                };
                if is_level {
                    level.push(file);
                } else {
                    cave.push(file);
                }
            }
        }
        Self::build(&level, &cave)
    }

    /// The parameter set with this identifier or old identifier.
    /// (Identifiers are tried first, then old identifiers.)
    pub fn params(&self, identifier: &str) -> Option<&Arc<LevelGenerationParams>> {
        self.params
            .iter()
            .find(|p| id_eq(&p.identifier, identifier))
            .or_else(|| {
                self.params.iter().find(|p| {
                    p.old_identifier
                        .as_deref()
                        .is_some_and(|o| id_eq(o, identifier))
                })
            })
    }

    /// The biome with this identifier or old identifier (identifiers are
    /// tried first).
    pub fn biome(&self, identifier: &str) -> Option<&Arc<Biome>> {
        self.biomes
            .iter()
            .find(|b| id_eq(&b.identifier, identifier))
            .or_else(|| self.biomes.iter().find(|b| b.is(identifier)))
    }

    /// Parameter sets sorted by numeric id.
    pub fn params_by_numeric_id(&self) -> Vec<&Arc<LevelGenerationParams>> {
        let mut v: Vec<_> = self.params.iter().collect();
        v.sort_by_key(|p| p.numeric_id);
        v
    }

    /// Biomes sorted by numeric id.
    pub fn biomes_by_numeric_id(&self) -> Vec<&Arc<Biome>> {
        let mut v: Vec<_> = self.biomes.iter().collect();
        v.sort_by_key(|b| b.numeric_id);
        v
    }
}

fn collect_level_child<'a>(
    el: &'a Element,
    priority: usize,
    is_override: bool,
    sets: &mut Vec<Candidate<'a>>,
    biomes: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
) {
    if el.is("override") {
        for c in &el.children {
            collect_level_child(c, priority, true, sets, biomes, clears);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if el.is("biomes") {
        for b in &el.children {
            let id = b
                .attr("identifier")
                .or_else(|| b.attr("name"))
                .unwrap_or("")
                .trim()
                .to_lowercase();
            biomes.push(Candidate {
                el: b,
                priority,
                is_override,
                key: id,
            });
        }
    } else {
        let id = el
            .attr("identifier")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&el.name)
            .to_lowercase();
        sets.push(Candidate {
            el,
            priority,
            is_override,
            key: id,
        });
    }
}

fn collect_caves<'a>(
    el: &'a Element,
    priority: usize,
    is_override: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
) {
    if el.is("override") {
        for c in &el.children {
            collect_caves(c, priority, true, out, clears);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if el.is("cavegenerationparameters") {
        for c in &el.children {
            collect_caves(c, priority, is_override, out, clears);
        }
    } else if el.is("cave") {
        let id = el.attr("identifier").unwrap_or("").trim().to_lowercase();
        if !id.is_empty() {
            out.push(Candidate {
                el,
                priority,
                is_override,
                key: id,
            });
        }
    }
}

// ---- GetRandom (§2.3) ----------------------------------------------------------------------

/// Why no parameter set could be chosen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChoiceError {
    /// No parameter sets are loaded.
    #[error("no level generation parameters are loaded")]
    NoParameters,
    /// The weighted pick returned nothing (no candidates, or no positive
    /// weight).
    #[error("no suitable level generation parameters for biome \"{0}\"")]
    NoneSuitable(String),
    /// The level seed hashes to `int.MinValue` (the original throws).
    #[error("seed hash cannot seed the generator")]
    Seed,
}

/// The inputs of the parameter choice (§2.3).
#[derive(Debug, Clone, Copy)]
pub struct ChoiceRequest<'a> {
    /// Level type.
    pub level_type: LevelType,
    /// Level difficulty.
    pub difficulty: f32,
    /// Biome id (may be empty or `Random`).
    pub biome: &'a str,
    /// Only PvP sets.
    pub pvp_only: bool,
    /// The two locations' biomes differ.
    pub transition: bool,
}

/// The synced stream as the parameter choice uses it: the level
/// generator's [`LevelRng`] or the campaign map's plain generator.
pub trait ParamStream {
    /// Replaces the synced streams by `MT(SH(seed))` (`random.md` §6.1).
    fn reseed_with(&mut self, seed: &str) -> Result<(), ChoiceError>;
    /// Weighted selection (`random.md` §3.5): `None` without a draw for an
    /// empty list.
    fn weighted_pick(&mut self, weights: &[f32]) -> Option<usize>;
}

impl ParamStream for LevelRng<'_> {
    fn reseed_with(&mut self, seed: &str) -> Result<(), ChoiceError> {
        self.set_seed(seed);
        self.reset().map_err(|_| ChoiceError::Seed)
    }

    fn weighted_pick(&mut self, weights: &[f32]) -> Option<usize> {
        self.weighted(weights, "params.pick")
    }
}

impl ParamStream for MtRandom {
    fn reseed_with(&mut self, seed: &str) -> Result<(), ChoiceError> {
        *self = MtRandom::new(string_to_int(seed)).map_err(|_| ChoiceError::Seed)?;
        Ok(())
    }

    fn weighted_pick(&mut self, weights: &[f32]) -> Option<usize> {
        weighted_index(self, weights)
    }
}

/// `GetRandom` (§2.3; `campaign-map.md` §5.3): reseeds the synced stream
/// with `seed` and picks a parameter set. Errors of the original that do
/// not stop the choice are pushed to `warnings`.
pub fn choose_params(
    content: &LevelGenContent,
    rng: &mut impl ParamStream,
    seed: &str,
    req: ChoiceRequest<'_>,
    warnings: &mut Vec<String>,
) -> Result<Arc<LevelGenerationParams>, ChoiceError> {
    rng.reseed_with(seed)?;
    if content.params.is_empty() {
        return Err(ChoiceError::NoParameters);
    }
    let sorted = content.params_by_numeric_id();
    let mut cands: Vec<&Arc<LevelGenerationParams>> = sorted
        .iter()
        .copied()
        .filter(|p| {
            p.level_type == req.level_type
                && (p.any_biome || !p.biomes.is_empty())
                && !p.biomes.iter().any(|b| b.eq_ignore_ascii_case("none"))
        })
        .collect();
    let commonness = |list: &[&Arc<LevelGenerationParams>]| -> Vec<f32> {
        list.iter().map(|p| p.commonness).collect()
    };
    if req.transition {
        let trans: Vec<_> = cands
            .iter()
            .copied()
            .filter(|p| p.transition_from_previous_biome && p.lists_biome(req.biome))
            .collect();
        if !trans.is_empty() {
            return rng
                .weighted_pick(&commonness(&trans))
                .map(|i| Arc::clone(trans[i]))
                .ok_or_else(|| ChoiceError::NoneSuitable(req.biome.to_owned()));
        }
    } else {
        cands.retain(|p| !p.transition_from_previous_biome);
    }
    if req.pvp_only {
        if cands.iter().any(|p| p.is_pvp_level) {
            cands.retain(|p| p.is_pvp_level);
        } else {
            warnings.push("no PvP level generation parameters; using all".to_owned());
        }
    } else {
        cands.retain(|p| !p.is_pvp_level);
    }
    let random_biome = req.biome.is_empty() || req.biome.eq_ignore_ascii_case("random");
    if random_biome {
        cands.retain(|p| {
            if p.any_biome {
                return true;
            }
            let all_end = p.biomes.iter().all(|b| match content.biome(b) {
                Some(biome) => biome.is_end_biome,
                None => {
                    warnings.push(format!(
                        "level generation parameters list unknown biome \"{b}\""
                    ));
                    false
                }
            });
            !all_end
        });
    } else {
        let is_end = content.biome(req.biome).is_some_and(|b| b.is_end_biome);
        if is_end && cands.iter().any(|p| p.lists_biome(req.biome)) {
            cands.retain(|p| p.lists_biome(req.biome));
        } else {
            cands.retain(|p| p.any_biome || p.lists_biome(req.biome));
        }
    }
    if cands.is_empty() {
        warnings.push(format!(
            "no level generation parameters for biome \"{}\" and type {}",
            req.biome,
            req.level_type.as_str()
        ));
        if !random_biome {
            cands = sorted
                .iter()
                .copied()
                .filter(|p| p.level_type == req.level_type)
                .collect();
            if cands.is_empty() {
                cands = sorted.clone();
            }
        }
    }
    let in_range: Vec<_> = cands
        .iter()
        .copied()
        .filter(|p| {
            p.min_level_difficulty <= req.difficulty && req.difficulty <= p.max_level_difficulty
        })
        .collect();
    if !in_range.is_empty() {
        cands = in_range;
    } else if !cands.is_empty() {
        warnings.push(format!(
            "no level generation parameters for difficulty {}; ignoring the difficulty",
            req.difficulty
        ));
    }
    rng.weighted_pick(&commonness(&cands))
        .map(|i| Arc::clone(cands[i]))
        .ok_or_else(|| ChoiceError::NoneSuitable(req.biome.to_owned()))
}
