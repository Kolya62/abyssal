// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora prefabs (content type `BallastFlora`, package element
//! `MapCreature`) and the flora's serialisable properties.
//!
//! Rules: `docs/specs/ballast-flora.md` §1 (file, attributes, children),
//! §18.2 (property text when saving), `content-packages.md` §5.2 (generic
//! prefab files).

use std::sync::Arc;

use abyssal_xml::{Element, color, format, values};

use super::attrs::{str_or, vec2_or, vec4};
use super::particles::EmitterPrefab;
use super::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite, texture_path};
use crate::prefab_files::{Candidate, Shape};

/// One property value (§1.2 types).
#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    /// A 32-bit float.
    Float(f32),
    /// A 32-bit int.
    Int(i32),
    /// A boolean.
    Bool(bool),
    /// An RGBA colour.
    Color([u8; 4]),
    /// An identifier or string.
    Text(String),
}

/// The flora's serialisable properties (§1.2), in declaration order.
#[derive(Debug, Clone, PartialEq)]
pub struct FloraProperties {
    /// `BaseBranchScale`.
    pub base_branch_scale: f32,
    /// `BaseFlowerScale`.
    pub base_flower_scale: f32,
    /// `BaseLeafScale`.
    pub base_leaf_scale: f32,
    /// `FlowerProbability`.
    pub flower_probability: f32,
    /// `LeafProbability`.
    pub leaf_probability: f32,
    /// `PulseDelay`.
    pub pulse_delay: f32,
    /// `PulseInflateSpeed`.
    pub pulse_inflate_speed: f32,
    /// `PulseDeflateSpeed`.
    pub pulse_deflate_speed: f32,
    /// `BreakthroughPoint`.
    pub breakthrough_point: i32,
    /// `HasBrokenThrough`.
    pub has_broken_through: bool,
    /// `Sight`.
    pub sight: i32,
    /// `BranchHealth`.
    pub branch_health: i32,
    /// `RootHealth`.
    pub root_health: i32,
    /// `HealthRegenPerBranch`.
    pub health_regen_per_branch: f32,
    /// `MaxBranchHealthRegenDistance`.
    pub max_branch_health_regen_distance: i32,
    /// `RootColor`.
    pub root_color: [u8; 4],
    /// `PowerConsumptionMin`.
    pub power_consumption_min: f32,
    /// `PowerConsumptionMax`.
    pub power_consumption_max: f32,
    /// `PowerConsumptionDuration`.
    pub power_consumption_duration: f32,
    /// `PowerRequirement`.
    pub power_requirement: f32,
    /// `MaxAnger`.
    pub max_anger: f32,
    /// `MaxPowerCapacity`.
    pub max_power_capacity: f32,
    /// `AttackItemPrefab`.
    pub attack_item_prefab: String,
    /// `ExplosionResistance`.
    pub explosion_resistance: f32,
    /// `FireVulnerability`.
    pub fire_vulnerability: f32,
    /// `SubmergedWaterResistance`.
    pub submerged_water_resistance: f32,
    /// `BranchDepth`.
    pub branch_depth: f32,
    /// `BurstSound`.
    pub burst_sound: String,
    available_power: f32,
    anger: f32,
}

/// Property names in declaration order (§1.2), as the data format spells
/// them.
pub const PROPERTY_NAMES: [&str; 30] = [
    "BaseBranchScale",
    "BaseFlowerScale",
    "BaseLeafScale",
    "FlowerProbability",
    "LeafProbability",
    "PulseDelay",
    "PulseInflateSpeed",
    "PulseDeflateSpeed",
    "BreakthroughPoint",
    "HasBrokenThrough",
    "Sight",
    "BranchHealth",
    "RootHealth",
    "HealthRegenPerBranch",
    "MaxBranchHealthRegenDistance",
    "RootColor",
    "PowerConsumptionMin",
    "PowerConsumptionMax",
    "PowerConsumptionDuration",
    "PowerRequirement",
    "MaxAnger",
    "MaxPowerCapacity",
    "AttackItemPrefab",
    "ExplosionResistance",
    "FireVulnerability",
    "SubmergedWaterResistance",
    "BranchDepth",
    "BurstSound",
    "AvailablePower",
    "Anger",
];

impl Default for FloraProperties {
    fn default() -> Self {
        let mut p = Self {
            base_branch_scale: 0.0,
            base_flower_scale: 0.0,
            base_leaf_scale: 0.0,
            flower_probability: 0.0,
            leaf_probability: 0.0,
            pulse_delay: 0.0,
            pulse_inflate_speed: 0.0,
            pulse_deflate_speed: 0.0,
            breakthrough_point: 0,
            has_broken_through: false,
            sight: 0,
            branch_health: 0,
            root_health: 0,
            health_regen_per_branch: 0.0,
            max_branch_health_regen_distance: 0,
            root_color: [255; 4],
            power_consumption_min: 0.0,
            power_consumption_max: 0.0,
            power_consumption_duration: 0.0,
            power_requirement: 0.0,
            max_anger: 0.0,
            max_power_capacity: 0.0,
            attack_item_prefab: String::new(),
            explosion_resistance: 0.0,
            fire_vulnerability: 0.0,
            submerged_water_resistance: 0.0,
            branch_depth: 0.0,
            burst_sound: String::new(),
            available_power: 0.0,
            anger: 0.0,
        };
        p.reset();
        p
    }
}

/// The default of property `i` (declaration order).
fn default_value(i: usize) -> PropValue {
    use PropValue::{Bool, Color, Float, Int, Text};
    // Matches original behaviour: property defaults of §1.2.
    match i {
        0 => Float(0.25),
        1 => Float(0.25),
        2 => Float(0.5),
        3 => Float(0.33),
        4 => Float(0.7),
        5 => Float(3.0),
        6 => Float(3.0),
        7 => Float(1.0),
        8 => Int(32),
        9 => Bool(false),
        10 => Int(300),
        11 => Int(100),
        12 => Int(400),
        13 => Float(0.00025),
        14 => Int(30),
        15 => Color([255; 4]),
        16 => Float(300.0),
        17 => Float(3000.0),
        18 => Float(10.0),
        19 => Float(250.0),
        20 => Float(5.0),
        21 => Float(10000.0),
        22 => Text(String::new()),
        23 => Float(0.8),
        24 => Float(5.0),
        25 => Float(0.5),
        26 => Float(0.8),
        27 => Text(String::new()),
        28 => Float(0.0),
        _ => Float(1.0),
    }
}

impl FloraProperties {
    /// Every property back to its default, in declaration order, through
    /// the setters (§1.2: the stored power becomes `MaxPowerCapacity`).
    pub fn reset(&mut self) {
        for i in 0..PROPERTY_NAMES.len() {
            self.set(i, default_value(i));
        }
    }

    /// Defaults, then the element's attributes in document order (§1.2,
    /// §18.3 step 1). Unknown attributes are ignored; a value that does
    /// not parse leaves the property unchanged.
    pub fn from_element(el: &Element) -> Self {
        let mut p = Self::default();
        p.apply_attributes(el);
        p
    }

    /// Applies the element's attributes in document order.
    pub fn apply_attributes(&mut self, el: &Element) {
        for (name, value) in &el.attributes {
            self.apply(name, value);
        }
    }

    /// The index of a property name (case-insensitive).
    pub fn index_of(name: &str) -> Option<usize> {
        PROPERTY_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
    }

    /// Sets one property from attribute text. Returns false for unknown
    /// names and unparsable values.
    pub fn apply(&mut self, name: &str, value: &str) -> bool {
        let Some(i) = Self::index_of(name) else {
            return false;
        };
        let v = value.trim();
        let parsed = match default_value(i) {
            PropValue::Float(_) => format::parse_float_any(v).map(PropValue::Float),
            PropValue::Int(_) => values::parse_i32(v).ok().map(PropValue::Int),
            PropValue::Bool(_) => values::parse_bool(v).ok().map(PropValue::Bool),
            PropValue::Color(_) => color::parse_color(v, &|_| None).ok().map(PropValue::Color),
            PropValue::Text(_) => Some(PropValue::Text(value.to_owned())),
        };
        match parsed {
            Some(p) => {
                self.set(i, p);
                true
            }
            None => false,
        }
    }

    /// Writes property `i` through its setter.
    fn set(&mut self, i: usize, v: PropValue) {
        let f = |v: &PropValue| match v {
            PropValue::Float(x) => *x,
            PropValue::Int(x) => *x as f32,
            _ => 0.0,
        };
        let n = |v: &PropValue| match v {
            PropValue::Int(x) => *x,
            PropValue::Float(x) => *x as i32,
            _ => 0,
        };
        match i {
            0 => self.base_branch_scale = f(&v),
            1 => self.base_flower_scale = f(&v),
            2 => self.base_leaf_scale = f(&v),
            3 => self.flower_probability = f(&v),
            4 => self.leaf_probability = f(&v),
            5 => self.pulse_delay = f(&v),
            6 => self.pulse_inflate_speed = f(&v),
            7 => self.pulse_deflate_speed = f(&v),
            8 => self.breakthrough_point = n(&v),
            9 => self.has_broken_through = matches!(v, PropValue::Bool(true)),
            10 => self.sight = n(&v),
            11 => self.branch_health = n(&v),
            12 => self.root_health = n(&v),
            13 => self.health_regen_per_branch = f(&v),
            14 => self.max_branch_health_regen_distance = n(&v),
            15 => {
                if let PropValue::Color(c) = v {
                    self.root_color = c;
                }
            }
            16 => self.power_consumption_min = f(&v),
            17 => self.power_consumption_max = f(&v),
            18 => self.power_consumption_duration = f(&v),
            19 => self.power_requirement = f(&v),
            20 => self.max_anger = f(&v),
            21 => self.max_power_capacity = f(&v),
            22 => {
                if let PropValue::Text(t) = v {
                    self.attack_item_prefab = t.trim().to_owned();
                }
            }
            23 => self.explosion_resistance = f(&v),
            24 => self.fire_vulnerability = f(&v),
            25 => self.submerged_water_resistance = f(&v),
            26 => self.branch_depth = f(&v),
            27 => {
                if let PropValue::Text(t) = v {
                    self.burst_sound = t;
                }
            }
            28 => self.set_available_power(f(&v)),
            _ => self.set_anger(f(&v)),
        }
    }

    /// The current value of property `i`.
    pub fn get(&self, i: usize) -> PropValue {
        use PropValue::{Bool, Color, Float, Int, Text};
        match i {
            0 => Float(self.base_branch_scale),
            1 => Float(self.base_flower_scale),
            2 => Float(self.base_leaf_scale),
            3 => Float(self.flower_probability),
            4 => Float(self.leaf_probability),
            5 => Float(self.pulse_delay),
            6 => Float(self.pulse_inflate_speed),
            7 => Float(self.pulse_deflate_speed),
            8 => Int(self.breakthrough_point),
            9 => Bool(self.has_broken_through),
            10 => Int(self.sight),
            11 => Int(self.branch_health),
            12 => Int(self.root_health),
            13 => Float(self.health_regen_per_branch),
            14 => Int(self.max_branch_health_regen_distance),
            15 => Color(self.root_color),
            16 => Float(self.power_consumption_min),
            17 => Float(self.power_consumption_max),
            18 => Float(self.power_consumption_duration),
            19 => Float(self.power_requirement),
            20 => Float(self.max_anger),
            21 => Float(self.max_power_capacity),
            22 => Text(self.attack_item_prefab.clone()),
            23 => Float(self.explosion_resistance),
            24 => Float(self.fire_vulnerability),
            25 => Float(self.submerged_water_resistance),
            26 => Float(self.branch_depth),
            27 => Text(self.burst_sound.clone()),
            28 => Float(self.available_power),
            _ => Float(self.anger),
        }
    }

    /// The saved attributes (§18.2 step 1): every property that differs
    /// from its default, in declaration order, as S text.
    pub fn saved_attributes(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (i, name) in PROPERTY_NAMES.iter().enumerate() {
            let v = self.get(i);
            if v == default_value(i) {
                continue;
            }
            let text = match v {
                PropValue::Float(x) => format::float_s(x),
                PropValue::Int(x) => x.to_string(),
                PropValue::Bool(b) => format::bool_s(b).to_owned(),
                PropValue::Color(c) => format!("{},{},{},{}", c[0], c[1], c[2], c[3]),
                PropValue::Text(t) => t,
            };
            out.push(((*name).to_owned(), text));
        }
        out
    }

    /// Stored power (`AvailablePower`).
    pub fn available_power(&self) -> f32 {
        self.available_power
    }

    /// Stored power setter (§10.8): stores max(value, `MaxPowerCapacity`).
    // Matches original behaviour: the capacity acts as a floor (§22 item 2).
    pub fn set_available_power(&mut self, value: f32) {
        self.available_power = value.max(self.max_power_capacity);
    }

    /// `Anger`.
    pub fn anger(&self) -> f32 {
        self.anger
    }

    /// Anger setter: clamped to [1, `MaxAnger`] (upper bound first).
    pub fn set_anger(&mut self, value: f32) {
        let v = if value > self.max_anger {
            self.max_anger
        } else {
            value
        };
        self.anger = if v < 1.0 { 1.0 } else { v };
    }
}

/// One target rule (§1.3 `Targets`).
#[derive(Debug, Clone, PartialEq)]
pub struct TargetRule {
    /// Lower-cased tags.
    pub tags: Vec<String>,
    /// Priority.
    pub priority: i32,
}

/// A branch atlas region of one tile type (§1.3 `BranchSprite`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchRegion {
    /// Source rectangle in the atlas (x, y, w, h).
    pub source: [f32; 4],
    /// Relative origin.
    pub origin: [f32; 2],
}

/// Tile type names and values (`growables.md` §7.5).
pub const TILE_TYPES: [(&str, u8); 16] = [
    ("Stem", 0),
    ("StumpTop", 1),
    ("StumpLeft", 2),
    ("TurnTopLeft", 3),
    ("StumpBottom", 4),
    ("VerticalLine", 5),
    ("TurnBottomLeft", 6),
    ("TSectionLeft", 7),
    ("StumpRight", 8),
    ("TurnTopRight", 9),
    ("HorizontalLine", 10),
    ("TSectionTop", 11),
    ("TurnBottomRight", 12),
    ("TSectionRight", 13),
    ("TSectionBottom", 14),
    ("CrossJunction", 15),
];

/// The value of a tile type name (case-insensitive).
pub fn tile_type(name: &str) -> Option<u8> {
    TILE_TYPES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
        .map(|(_, v)| *v)
}

/// A ballast flora prefab.
#[derive(Debug, Clone, PartialEq)]
pub struct BallastFloraPrefab {
    /// Identifier as written.
    pub identifier: String,
    /// `name` attribute (display name fallback).
    pub name: String,
    /// The prefab element (its attributes are applied at creation, §4
    /// step 1).
    pub element: Element,
    /// Properties after applying the prefab element.
    pub properties: FloraProperties,
    /// Branch atlas texture (`branchatlas`).
    pub branch_atlas: Option<Arc<std::path::Path>>,
    /// Decay atlas texture (`decayatlas`).
    pub decay_atlas: Option<Arc<std::path::Path>>,
    /// Atlas region per tile type value (first entry per type wins).
    pub branch_regions: [Option<BranchRegion>; 16],
    /// Flower variants.
    pub flowers: Vec<SpriteDef>,
    /// Damage overlays per flower variant.
    pub damaged_flowers: Vec<SpriteDef>,
    /// Flowers drawn before breakthrough.
    pub hidden_flowers: Vec<SpriteDef>,
    /// Leaf variants.
    pub leaves: Vec<SpriteDef>,
    /// Damage overlays per leaf variant.
    pub damaged_leaves: Vec<SpriteDef>,
    /// Number of `FlowerSprite` elements (flower variant count).
    pub flower_variants: i32,
    /// Number of `LeafSprite` elements (leaf variant count).
    pub leaf_variants: i32,
    /// Damage particle emitters.
    pub damage_particles: Vec<EmitterPrefab>,
    /// Death particle emitters.
    pub death_particles: Vec<EmitterPrefab>,
    /// Target rules in order.
    pub targets: Vec<TargetRule>,
}

impl BallastFloraPrefab {
    /// The text key of the display name (the identifier, `texts.md`).
    pub fn name_key(&self) -> &str {
        &self.identifier
    }

    /// Reads a prefab element (§1.2, §1.3). Warnings (duplicate branch
    /// sprites, sprites without texture) go to `warnings`.
    pub fn parse(
        el: &Element,
        identifier: String,
        ctx: TextureContext<'_>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let atlas = |name: &str| {
            let raw = str_or(el, name).trim();
            if raw.is_empty() {
                return None;
            }
            let path = texture_path(raw, ctx.folder, true);
            (ctx.resolve)(&path).map(|p| Arc::from(p.as_path()))
        };
        let mut p = Self {
            name: str_or(el, "name").to_owned(),
            element: Element {
                children: Vec::new(),
                ..el.clone()
            },
            properties: FloraProperties::from_element(el),
            branch_atlas: atlas("branchatlas"),
            decay_atlas: atlas("decayatlas"),
            branch_regions: [None; 16],
            flowers: Vec::new(),
            damaged_flowers: Vec::new(),
            hidden_flowers: Vec::new(),
            leaves: Vec::new(),
            damaged_leaves: Vec::new(),
            flower_variants: 0,
            leaf_variants: 0,
            damage_particles: Vec::new(),
            death_particles: Vec::new(),
            targets: Vec::new(),
            identifier,
        };
        let id = p.identifier.clone();
        let mut sprite_errors = Vec::new();
        let mut sprite =
            |child: &Element, list: &mut Vec<SpriteDef>| match parse_sprite(child, ctx, true) {
                Ok(s) => list.push(s),
                Err(e) => sprite_errors.push(format!("ballast flora \"{id}\": {e}")),
            };
        let mut flowers = Vec::new();
        let mut damaged_flowers = Vec::new();
        let mut hidden_flowers = Vec::new();
        let mut leaves = Vec::new();
        let mut damaged_leaves = Vec::new();
        for child in &el.children {
            match child.name.to_ascii_lowercase().as_str() {
                "branchsprite" => {
                    let name = child.attr("type").unwrap_or("Stem");
                    let Some(t) = tile_type(name) else {
                        warnings.push(format!(
                            "ballast flora \"{}\": unknown branch sprite type \"{name}\"",
                            p.identifier
                        ));
                        continue;
                    };
                    let region = BranchRegion {
                        source: child.attr("sourcerect").map(vec4).unwrap_or([0.0; 4]),
                        origin: vec2_or(child, "origin", [0.5, 0.5]),
                    };
                    let slot = &mut p.branch_regions[usize::from(t)];
                    if slot.is_some() {
                        // The original throws when a flora of this prefab
                        // is created on a client; Abyssal keeps the first.
                        warnings.push(format!(
                            "ballast flora \"{}\": a second branch sprite of type \"{name}\" \
                             (the original would fail to create the flora)",
                            p.identifier
                        ));
                    } else {
                        *slot = Some(region);
                    }
                }
                "flowersprite" => {
                    p.flower_variants += 1;
                    sprite(child, &mut flowers);
                }
                "damagedflowersprite" => sprite(child, &mut damaged_flowers),
                "hiddenflowersprite" => sprite(child, &mut hidden_flowers),
                "leafsprite" => {
                    p.leaf_variants += 1;
                    sprite(child, &mut leaves);
                }
                "damagedleafsprite" => sprite(child, &mut damaged_leaves),
                "damageparticle" => p.damage_particles.push(EmitterPrefab::parse(child)),
                "deathparticle" => p.death_particles.push(EmitterPrefab::parse(child)),
                "targets" => {
                    for t in &child.children {
                        p.targets.push(TargetRule {
                            tags: t
                                .attr("tags")
                                .map(|v| {
                                    values::identifier_list(v)
                                        .map(|s| s.trim().to_ascii_lowercase())
                                        .filter(|s| !s.is_empty())
                                        .collect()
                                })
                                .unwrap_or_default(),
                            priority: t
                                .attr("priority")
                                .and_then(|v| values::parse_i32(v).ok())
                                .unwrap_or(0),
                        });
                    }
                }
                _ => {}
            }
        }
        warnings.extend(sprite_errors);
        p.flowers = flowers;
        p.damaged_flowers = damaged_flowers;
        p.hidden_flowers = hidden_flowers;
        p.leaves = leaves;
        p.damaged_leaves = damaged_leaves;
        p
    }
}

/// One `BallastFlora` / `MapCreature` file of an enabled package.
pub struct FloraFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index (lower wins for overrides).
    pub priority: usize,
    /// Folder of the file as a content path (for bare texture names).
    pub folder: String,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

/// The active ballast flora prefabs.
#[derive(Debug, Clone, Default)]
pub struct BallastFloraPrefabs {
    /// Prefabs in first-definition order.
    pub prefabs: Vec<Arc<BallastFloraPrefab>>,
    /// Errors that refuse the package (§1.1), with the package index.
    pub errors: Vec<(usize, String)>,
    /// Warnings, with the package index.
    pub warnings: Vec<(usize, String)>,
}

impl BallastFloraPrefabs {
    /// Builds the registry (§1.1): root `BallastFloraBehavior` or the
    /// `BallastFloraBehaviors` container, `Override`, `Clear`; any other
    /// element is an error.
    pub fn build(files: &[FloraFile<'_>]) -> Self {
        let mut out = Self::default();
        let sources: Vec<crate::prefab_files::PrefabSource<'_>> = files
            .iter()
            .map(|f| crate::prefab_files::PrefabSource {
                root: f.root,
                priority: f.priority,
            })
            .collect();
        let shape = Shape {
            plural: &["ballastflorabehaviors"],
            prefab: "ballastflorabehavior",
            id_attr: "identifier",
        };
        let active: Vec<Candidate<'_>> =
            crate::prefab_files::active(&sources, shape, &mut out.errors);
        for c in active {
            // The file the element came from (for bare texture names).
            let file = files
                .iter()
                .find(|f| f.priority == c.priority && contains(f.root, c.element))
                .or_else(|| files.iter().find(|f| f.priority == c.priority));
            let Some(file) = file else { continue };
            let ctx = TextureContext {
                folder: &file.folder,
                resolve: file.resolve,
            };
            let mut warnings = Vec::new();
            let prefab = BallastFloraPrefab::parse(c.element, c.identifier, ctx, &mut warnings);
            out.warnings
                .extend(warnings.into_iter().map(|w| (c.priority, w)));
            out.prefabs.push(Arc::new(prefab));
        }
        out
    }

    /// A prefab by identifier (case-insensitive).
    pub fn get(&self, identifier: &str) -> Option<&Arc<BallastFloraPrefab>> {
        self.prefabs
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(identifier.trim()))
    }

    /// The index of a prefab by identifier.
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.prefabs
            .iter()
            .position(|p| p.identifier.eq_ignore_ascii_case(identifier.trim()))
    }
}

/// Whether `needle` is `root` or one of its descendants (by address).
fn contains(root: &Element, needle: &Element) -> bool {
    std::ptr::eq(root, needle) || root.children.iter().any(|c| contains(c, needle))
}

/// Builds the registry from loaded package files (content types
/// `BallastFlora` and `MapCreature`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> BallastFloraPrefabs {
    type Resolver<'a> = Box<dyn Fn(&str) -> Option<std::path::PathBuf> + 'a>;
    let resolvers: Vec<Resolver<'_>> = selected
        .iter()
        .map(|owner| {
            let f: Resolver<'_> = Box::new(move |raw: &str| {
                let wanted = crate::ContentPath::new(raw)
                    .resolve(owner, install_root, installed)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            });
            f
        })
        .collect();
    let mut files = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("ballastflora")
                && !entry.kind.eq_ignore_ascii_case("mapcreature")
            {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let raw = entry.path.raw().replace('\\', "/");
            let folder = raw.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
            files.push(FloraFile {
                root: &doc.root,
                priority: report.package,
                folder,
                resolve: resolvers[report.package].as_ref(),
            });
        }
    }
    BallastFloraPrefabs::build(&files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn build(docs: &[(&Document, usize)]) -> BallastFloraPrefabs {
        let files: Vec<FloraFile<'_>> = docs
            .iter()
            .map(|(d, p)| FloraFile {
                root: &d.root,
                priority: *p,
                folder: "Content/Flora".to_owned(),
                resolve: &none,
            })
            .collect();
        BallastFloraPrefabs::build(&files)
    }

    const FLORA: &str = r#"<BallastFloraBehavior identifier="weed" name="Weed" sight="500" branchhealth="50"
        roothealth="200" rootcolor="255,150,150,255" attackitemprefab="toxin" maxpowercapacity="10000">
        <BranchSprite type="Stem" sourcerect="0,0,1,1"/>
        <BranchSprite type="CrossJunction" sourcerect="1,2,3,4" origin="0,1"/>
        <BranchSprite type="crossjunction" sourcerect="9,9,9,9"/>
        <FlowerSprite texture="f.png" sourcerect="0,0,8,8"/>
        <FlowerSprite sourcerect="0,0,8,8"/>
        <LeafSprite texture="l.png" sourcerect="0,0,8,8"/>
        <DamageParticle particle="goo" particlespersecond="2"/>
        <DeathParticle particle="goo" particleamount="3"/>
        <Targets><Target tags="junctionbox" priority="100"/><Target tags="battery,pump" priority="90"/></Targets>
        <Targets><Any tags="door" priority="50"/></Targets>
    </BallastFloraBehavior>"#;

    #[test]
    fn attributes_children_and_targets() {
        let doc = Document::parse(FLORA).unwrap();
        let reg = build(&[(&doc, 0)]);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        let p = reg.get("WEED").unwrap();
        assert_eq!(p.name, "Weed");
        let props = &p.properties;
        assert_eq!(props.sight, 500);
        assert_eq!(props.branch_health, 50);
        assert_eq!(props.root_health, 200);
        assert_eq!(props.root_color, [255, 150, 150, 255]);
        assert_eq!(props.base_branch_scale, 0.25, "default");
        // §1.2: the reset makes the stored power equal to the capacity.
        assert_eq!(props.available_power(), 10000.0);
        assert_eq!(props.anger(), 1.0);
        assert_eq!(p.flower_variants, 2, "counted even without a texture");
        assert_eq!(p.flowers.len(), 1);
        assert_eq!(p.leaf_variants, 1);
        let cross = p.branch_regions[15].unwrap();
        assert_eq!(cross.source, [1.0, 2.0, 3.0, 4.0], "first entry wins");
        assert_eq!(cross.origin, [0.0, 1.0]);
        assert!(
            reg.warnings
                .iter()
                .any(|(_, w)| w.contains("second branch")),
            "{:?}",
            reg.warnings
        );
        let rules: Vec<(Vec<String>, i32)> = p
            .targets
            .iter()
            .map(|t| (t.tags.clone(), t.priority))
            .collect();
        assert_eq!(
            rules,
            [
                (vec!["junctionbox".to_owned()], 100),
                (vec!["battery".to_owned(), "pump".to_owned()], 90),
                (vec!["door".to_owned()], 50),
            ],
            "several Targets append, children of any name"
        );
        assert_eq!(p.damage_particles.len(), 1);
        assert_eq!(p.death_particles[0].particle_amount, 3);
    }

    #[test]
    fn root_names_override_and_invalid_elements() {
        let a = Document::parse(FLORA).unwrap();
        let b = Document::parse(
            r#"<BallastFloraBehaviors>
                <BallastFloraBehavior identifier="other"/>
                <Override><BallastFloraBehavior identifier="weed" sight="10"/></Override>
            </BallastFloraBehaviors>"#,
        )
        .unwrap();
        let reg = build(&[(&b, 0), (&a, 1)]);
        assert_eq!(reg.prefabs.len(), 2);
        assert_eq!(reg.get("weed").unwrap().properties.sight, 10);
        // Item-style plural/singular names are invalid (§1.1).
        let bad = Document::parse(r#"<MapCreatures><MapCreature identifier="x"/></MapCreatures>"#)
            .unwrap();
        let reg = build(&[(&bad, 0)]);
        assert!(reg.prefabs.is_empty());
        assert_eq!(reg.errors.len(), 1, "{:?}", reg.errors);
    }

    #[test]
    fn setters_and_saved_attributes() {
        let mut p = FloraProperties::default();
        p.set_anger(9.0);
        assert_eq!(p.anger(), 5.0);
        p.set_anger(-3.0);
        assert_eq!(p.anger(), 1.0);
        p.set_available_power(3.0);
        assert_eq!(p.available_power(), 10000.0, "floored at the capacity");
        // The stored power always differs from its default 0 (§18.2).
        assert_eq!(
            p.saved_attributes(),
            [("AvailablePower".to_owned(), "10000".to_owned())]
        );
        assert!(p.apply("sight", "500"));
        assert!(p.apply("HASBROKENTHROUGH", "true"));
        assert!(p.apply("rootcolor", "255,150,150,255"));
        assert!(p.apply("anger", "2.5"));
        assert!(!p.apply("sight", "lots"));
        assert!(!p.apply("nonsense", "1"));
        let saved = p.saved_attributes();
        assert_eq!(
            saved,
            [
                ("HasBrokenThrough".to_owned(), "True".to_owned()),
                ("Sight".to_owned(), "500".to_owned()),
                ("RootColor".to_owned(), "255,150,150,255".to_owned()),
                ("AvailablePower".to_owned(), "10000".to_owned()),
                ("Anger".to_owned(), "2.5".to_owned()),
            ]
        );
    }

    #[test]
    fn tile_type_names() {
        assert_eq!(tile_type("stumpbottom"), Some(4));
        assert_eq!(tile_type("CrossJunction"), Some(15));
        assert_eq!(tile_type("x"), None);
    }
}
