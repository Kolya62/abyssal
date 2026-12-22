// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Prefab data of plants (`Growable`) and planters (`Planter`).
//! Rules: `docs/specs/growables.md` §2.

use std::path::Path;
use std::sync::Arc;

use abyssal_xml::{Element, color, values};

use super::attrs::{bool_or, f32_or, i32_or, str_or, vec2_or, vec4};
use super::ballast_flora::{BranchRegion, tile_type};
use super::sprite::{SpriteDef, TextureContext, parse_sprite, texture_path};
use crate::status_effects::{AcceptAll, ActionType, StatusEffectDef, parse_status_effect};

/// Salinity of seawater in percent (§2.3).
pub const SEAWATER: f32 = 3.5;

/// A plant property's value.
#[derive(Debug, Clone, PartialEq)]
pub enum PlantValue {
    /// `float`.
    Float(f32),
    /// `int`.
    Int(i32),
    /// `Vector2`.
    Vec2([f32; 2]),
    /// `Vector4`.
    Vec4([f32; 4]),
    /// `Color`.
    Color([u8; 4]),
    /// Text.
    Text(String),
}

/// A type a plant property can have.
trait PlantType: Clone {
    fn parse(text: &str) -> Option<Self>;
    fn wrap(&self) -> PlantValue;
    fn unwrap(value: &PlantValue) -> Option<Self>;
}

impl PlantType for f32 {
    fn parse(text: &str) -> Option<Self> {
        abyssal_xml::format::parse_float_any(text.trim())
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Float(*self)
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Float(f) => Some(*f),
            PlantValue::Int(i) => Some(*i as f32),
            _ => None,
        }
    }
}

impl PlantType for i32 {
    fn parse(text: &str) -> Option<Self> {
        values::parse_i32(text.trim()).ok()
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Int(*self)
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Int(i) => Some(*i),
            PlantValue::Float(f) => Some(*f as i32),
            _ => None,
        }
    }
}

impl PlantType for [f32; 2] {
    fn parse(text: &str) -> Option<Self> {
        values::parse_vec2(text).ok()
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Vec2(*self)
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Vec2(v) => Some(*v),
            _ => None,
        }
    }
}

impl PlantType for [f32; 4] {
    fn parse(text: &str) -> Option<Self> {
        Some(vec4(text))
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Vec4(*self)
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Vec4(v) => Some(*v),
            _ => None,
        }
    }
}

impl PlantType for [u8; 4] {
    fn parse(text: &str) -> Option<Self> {
        Some(color::parse_color_or_white(text))
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Color(*self)
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Color(c) => Some(*c),
            _ => None,
        }
    }
}

impl PlantType for String {
    fn parse(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
    fn wrap(&self) -> PlantValue {
        PlantValue::Text(self.clone())
    }
    fn unwrap(value: &PlantValue) -> Option<Self> {
        match value {
            PlantValue::Text(t) => Some(t.clone()),
            _ => None,
        }
    }
}

macro_rules! plant_props {
    ($($(#[$doc:meta])* $field:ident: $ty:ty = $default:expr, $name:literal;)*) => {
        /// The properties of a plant (§2.1) but its health: a saved seed or
        /// a status effect can give each plant its own.
        #[derive(Debug, Clone, PartialEq)]
        pub struct PlantProps {
            $($(#[$doc])* pub $field: $ty,)*
        }

        impl Default for PlantProps {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        impl PlantProps {
            /// Sets a property from attribute text; false for other names
            /// and texts that are no such value.
            pub fn set_text(&mut self, name: &str, text: &str) -> bool {
                $(if name.eq_ignore_ascii_case($name) {
                    let Some(v) = <$ty as PlantType>::parse(text) else {
                        return false;
                    };
                    self.$field = v;
                    return true;
                })*
                false
            }

            /// Reads a property by name (any case).
            pub fn get(&self, name: &str) -> Option<PlantValue> {
                $(if name.eq_ignore_ascii_case($name) {
                    return Some(PlantType::wrap(&self.$field));
                })*
                None
            }

            /// Writes a property by name; false for other names and types.
            pub fn set(&mut self, name: &str, value: &PlantValue) -> bool {
                $(if name.eq_ignore_ascii_case($name) {
                    let Some(v) = <$ty as PlantType>::unwrap(value) else {
                        return false;
                    };
                    self.$field = v;
                    return true;
                })*
                false
            }
        }
    };
}

// Matches original behaviour: names and defaults of growables.md §2.1.
plant_props! {
    /// Seconds of optimal growth between two steps.
    growth_interval: f32 = 10.0, "growthinterval";
    /// Seconds between product rolls.
    product_interval: f32 = 10.0, "productinterval";
    /// Maximum health without vines.
    base_health: f32 = 100.0, "basehealth";
    /// Maximum health per vine.
    health_per_vine: f32 = 12.0, "healthpervine";
    /// Health regained per second in optimal conditions.
    optimal_recovery: f32 = 0.25, "optimalhealthrecovery";
    /// Health per second in seawater.
    salinity_effect: f32 = -0.35, "salinityeffect";
    /// Salinity removed per second.
    salt_absorption: f32 = 0.005, "saltabsorption";
    /// Water fraction below which it is too dry.
    too_dry: f32 = 0.2, "toodrythreshold";
    /// Health lost per second when too dry.
    dryness_damage: f32 = 0.05, "drynessdamage";
    /// Water fraction above which it is too wet.
    overwater: f32 = 1.0, "overwaterthreshold";
    /// Health lost per second when too wet.
    overwater_damage: f32 = 0.05, "overwaterdamage";
    /// Water used per second and vine.
    water_per_vine: f32 = 0.0015, "waterusedpervine";
    /// Fertilizer fraction below which it starves.
    underfertilized: f32 = 0.1, "underfertilizedthreshold";
    /// Health lost per second then.
    underfertilized_damage: f32 = 0.05, "underfertilizeddamage";
    /// Fertilizer fraction above which there is too much.
    overfertilized: f32 = 1.0, "overfertilizedthreshold";
    /// Health lost per second then.
    overfertilized_damage: f32 = 0.05, "overfertilizeddamage";
    /// Fertilizer used per second and vine.
    fertilizer_per_vine: f32 = 0.0008, "fertilizerusedpervine";
    /// Plant light below which it is too dark.
    not_enough_light: f32 = 0.0, "notenoughlightthreshold";
    /// Health lost per second then.
    not_enough_light_damage: f32 = 0.0, "notenoughlightdamage";
    /// Plant light above which it is too bright.
    too_much_light: f32 = 100.0, "toomuchlightthreshold";
    /// Health lost per second then.
    too_much_light_damage: f32 = 0.0, "toomuchlightdamage";
    /// Hull oxygen per second and vine.
    oxygen_per_vine: f32 = 15.0, "oxygenpervine";
    /// Health lost to each nearby fire every 10 s.
    fire_vulnerability: f32 = 0.0, "firevulnerability";
    /// Smallest slot it fits in.
    minimum_planter_size: i32 = 1, "minimumplantersize";
    /// Chance of a seed per roll.
    seed_chance: f32 = 0.01, "seedspawnchance";
    /// Chance of a product per roll.
    product_chance: f32 = 0.01, "productspawnchance";
    /// Vine fraction needed for either.
    required_vines_for_products: f32 = 0.3, "requiredvinepercentageforproducts";
    /// Chance multiplier from no vines to all.
    product_multiplier: [f32; 2] = [0.0, 1.0], "linearproductandseedmultiplierbeforefullygrown";
    /// Never used.
    mutation_probability: f32 = 0.5, "mutationprobability";
    /// Vines of a grown plant.
    maximum_vines: i32 = 32, "maximumvines";
    /// Grid spacing in px.
    tile_size: i32 = 32, "vinetilesize";
    /// Weights of growing up, left, down and right.
    growth_weights: [f32; 4] = [1.0; 4], "growthweights";
    /// Vines with a flower.
    flower_quantity: i32 = 3, "flowerquantity";
    /// Chance of a leaf per vine.
    leaf_probability: f32 = 0.33, "leafprobability";
    /// Vine sprite scale.
    vine_scale: f32 = 0.25, "vinescale";
    /// Flower sprite scale.
    base_flower_scale: f32 = 0.25, "baseflowerscale";
    /// Leaf sprite scale.
    base_leaf_scale: f32 = 0.5, "baseleafscale";
    /// Smallest random flower scale.
    min_flower_scale: f32 = 0.5, "minflowerscale";
    /// Largest random flower scale.
    max_flower_scale: f32 = 1.0, "maxflowerscale";
    /// Smallest random leaf scale.
    min_leaf_scale: f32 = 0.5, "minleafscale";
    /// Largest random leaf scale.
    max_leaf_scale: f32 = 1.0, "maxleafscale";
    /// Smallest random flower rotation (degrees).
    min_flower_rotation: f32 = 0.0, "minflowerrotation";
    /// Largest random flower rotation.
    max_flower_rotation: f32 = 360.0, "maxflowerrotation";
    /// Smallest random leaf rotation.
    min_leaf_rotation: f32 = 0.0, "minleafrotation";
    /// Largest random leaf rotation.
    max_leaf_rotation: f32 = 360.0, "maxleafrotation";
    /// Flower colour.
    flower_tint: [u8; 4] = [255; 4], "flowertint";
    /// Leaf colour.
    leaf_tint: [u8; 4] = [255; 4], "leaftint";
    /// Vine colour.
    vine_tint: [u8; 4] = [255; 4], "vinetint";
    /// Colour of dead vines and leaves.
    dead_tint: [u8; 4] = color::parse_color_or_white("0.26,0.27,0.29,1"), "deadtint";
    /// Overlay colour when too dry.
    too_dry_color: [u8; 4] = color::parse_color_or_white("1,1,0.88,1"), "toodrycolor";
    /// Overlay colour when too wet.
    overwatered_color: [u8; 4] = color::parse_color_or_white("1,0.65,0,1"), "overwateredcolor";
    /// Overlay colour when starved.
    underfertilized_color: [u8; 4] = color::parse_color_or_white("0.56,0.93,0.56,1"), "underfertilizedcolor";
    /// Overlay colour when overfed.
    overfertilized_color: [u8; 4] = color::parse_color_or_white("0.55,0.27,0.07,1"), "overfertilizedcolor";
    /// Drawing offset of the whole plant (not saved).
    draw_offset: [f32; 2] = [0.0; 2], "drawoffset";
}

/// Something a plant bears (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ProducedItem {
    /// Item prefab identifier.
    pub identifier: String,
    /// Weights at no health and at full health.
    pub weight: [f32; 2],
    /// Fertilizer used up by one.
    pub fertilizer: f32,
    /// Effects of type `OnProduceSpawned`.
    pub effects: Vec<Arc<StatusEffectDef>>,
}

/// The pictures of a plant's vines (§2.2).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VineSprites {
    /// `vineatlas`.
    pub atlas: Option<Arc<Path>>,
    /// `decayatlas`.
    pub decay: Option<Arc<Path>>,
    /// Atlas region by tile type.
    pub regions: [Option<BranchRegion>; 16],
    /// Flower variants (`None`: the picture is missing).
    pub flowers: Vec<Option<SpriteDef>>,
    /// Leaf variants.
    pub leaves: Vec<Option<SpriteDef>>,
}

/// A `Growable` component.
#[derive(Debug, Clone, PartialEq)]
pub struct GrowableDef {
    /// Component index.
    pub component: usize,
    /// Starting properties, old attributes converted.
    pub props: PlantProps,
    /// `health` (100).
    pub health: f32,
    /// `grownplantname`: text key of the plant's name.
    pub plant_name: Option<String>,
    /// What it bears.
    pub products: Vec<ProducedItem>,
    /// Pictures; `None`: it is not drawn.
    pub sprites: Option<Box<VineSprites>>,
    /// What is wrong with it.
    pub warnings: Vec<String>,
}

fn positive(el: &Element, name: &str) -> Option<f32> {
    Some(f32_or(el, name, 0.0)).filter(|&v| v > 0.0)
}

impl GrowableDef {
    /// Reads the component; `item` names it in warnings.
    pub fn parse(el: &Element, component: usize, item: &str, ctx: TextureContext<'_>) -> Self {
        let mut warnings = Vec::new();
        let mut warn = |text: String| warnings.push(format!("plant \"{item}\": {text}"));
        let mut p = PlantProps::default();
        for (name, value) in &el.attributes {
            p.set_text(name, value);
        }
        // §2.1: attributes of older versions.
        if let Some(v) = positive(el, "hardiness") {
            warn("\"hardiness\" is replaced by the separate damage attributes".into());
            p.dryness_damage = v;
            p.overwater_damage = v;
            p.underfertilized_damage = v;
            p.overfertilized_damage = v;
        }
        if let Some(v) = positive(el, "growthspeed") {
            p.growth_interval = 1.0 / v;
        }
        if let Some(v) = positive(el, "waterusedpersecond") {
            warn("\"waterusedpersecond\" is replaced by \"waterusedpervine\"".into());
            p.water_per_vine = v * p.maximum_vines as f32;
        }
        p.product_chance = f32_or(el, "productrate", p.product_chance);
        p.seed_chance = f32_or(el, "seedrate", p.seed_chance);
        if p.too_dry > p.overwater {
            warn("it is too dry and too wet at the same time".into());
        }
        if p.underfertilized > p.overfertilized {
            warn("it has too little and too much fertilizer at the same time".into());
        }
        if p.base_health + p.health_per_vine <= 0.0 {
            warn("its maximum health is not above 0".into());
        }
        let mut products = Vec::new();
        for c in el.children_named("produceditem") {
            products.push(ProducedItem::parse(c, &mut warn));
        }
        let sprites = el
            .child("vinesprites")
            .map(|v| Box::new(VineSprites::parse(v, &p, ctx, &mut warn)));
        if sprites.is_none() {
            warn("no <VineSprites>: it is invisible".into());
        }
        // §D2.
        let most = (p.maximum_vines - 1).max(0);
        if p.flower_quantity > most {
            warn(format!(
                "{} flowers do not fit on {} vines",
                p.flower_quantity, p.maximum_vines
            ));
            p.flower_quantity = most;
        }
        Self {
            component,
            health: f32_or(el, "health", 100.0),
            plant_name: el
                .attr("grownplantname")
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty()),
            props: p,
            products,
            sprites,
            warnings,
        }
    }

    /// Flower and leaf variants.
    pub fn foliage_variants(&self) -> [i32; 2] {
        self.sprites
            .as_ref()
            .map_or([0; 2], |s| [s.flowers.len() as i32, s.leaves.len() as i32])
    }
}

impl ProducedItem {
    fn parse(el: &Element, warn: &mut impl FnMut(String)) -> Self {
        let mut weight = [
            f32_or(el, "probabilityatmincondition", 0.0),
            f32_or(el, "probabilityatmaxcondition", 1.0),
        ];
        if let Some(old) = positive(el, "probability")
            && weight == [0.0, 1.0]
        {
            weight = [old; 2];
        }
        let mut effects = Vec::new();
        for s in el.children_named("statuseffect") {
            let (def, _) = parse_status_effect(s, &AcceptAll, false);
            if def.action == ActionType::OnProduceSpawned {
                effects.push(Arc::new(def));
            } else {
                warn("effects of products must be of type OnProduceSpawned".into());
            }
        }
        Self {
            identifier: str_or(el, "identifier").trim().to_owned(),
            weight,
            fertilizer: f32_or(el, "fertilizerconsumedperfruiting", 0.0),
            effects,
        }
    }
}

impl VineSprites {
    fn parse(
        el: &Element,
        props: &PlantProps,
        ctx: TextureContext<'_>,
        warn: &mut impl FnMut(String),
    ) -> Self {
        let mut atlas = |name: &str| -> Option<Arc<Path>> {
            let raw = str_or(el, name).trim();
            if raw.is_empty() {
                return None;
            }
            let path = texture_path(raw, ctx.folder, true);
            let found = (ctx.resolve)(&path);
            if found.is_none() {
                warn(format!("texture \"{path}\" not found"));
            }
            found.map(|p| Arc::from(p.as_path()))
        };
        let mut out = Self {
            atlas: atlas("vineatlas"),
            decay: atlas("decayatlas"),
            ..Self::default()
        };
        for c in &el.children {
            if c.is("vinesprite") {
                let name = str_or(c, "type").trim();
                // Matches original behaviour: the names of older versions
                // say the opposite (§2.2).
                let tile = match name.to_ascii_lowercase().as_str() {
                    "verticallane" => Some(10),
                    "horizontallane" => Some(5),
                    _ => tile_type(name),
                };
                let Some(tile) = tile else {
                    warn(format!("unknown vine sprite type \"{name}\""));
                    continue;
                };
                let slot = &mut out.regions[usize::from(tile)];
                if slot.is_some() {
                    warn(format!("two vine sprites of type \"{name}\""));
                    continue;
                }
                *slot = Some(BranchRegion {
                    source: vec4(str_or(c, "sourcerect")),
                    origin: vec2_or(c, "origin", [0.5; 2]),
                });
            } else if c.is("flowersprite") || c.is("leafsprite") {
                let sprite = parse_sprite(c, ctx, true)
                    .map_err(|e| warn(e.to_string()))
                    .ok();
                if c.is("flowersprite") {
                    out.flowers.push(sprite);
                } else {
                    out.leaves.push(sprite);
                }
            }
        }
        let needed = if props.maximum_vines <= 1 { 1 } else { 16 };
        let missing: Vec<String> = out.regions[..needed]
            .iter()
            .enumerate()
            .filter(|(_, r)| r.is_none())
            .map(|(i, _)| i.to_string())
            .collect();
        if !missing.is_empty() {
            warn(format!(
                "no vine sprites for the types {}",
                missing.join(", ")
            ));
        }
        out
    }
}

/// A place for a plant (§2.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlantSlot {
    /// Offset from the planter's centre (px, Y up).
    pub offset: [f32; 2],
    /// Size (1 = small).
    pub size: i32,
}

impl Default for PlantSlot {
    fn default() -> Self {
        Self {
            offset: [0.0; 2],
            size: 1,
        }
    }
}

/// A `Planter` component.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanterDef {
    /// Component index.
    pub component: usize,
    /// `maxwater`.
    pub max_water: f32,
    /// `wateringwhenflooded` (per second).
    pub flooding: f32,
    /// `fertilizercapacity`.
    pub fertilizer_capacity: f32,
    /// `saltabsorptionrate` (per second in water).
    pub salt_rate: f32,
    /// `showtargetwaterlevel`.
    pub show_target: bool,
    /// Water, fertilizer, salinity and wanted water (%) at the start.
    pub start: [f32; 4],
    /// `pickingtime`: seconds of planting, uprooting and emptying.
    pub work_time: f32,
    /// Places by slot number.
    pub slots: Vec<PlantSlot>,
    /// `<SuitableSeed>` rules.
    pub seeds: Vec<super::inventory::ContainableDef>,
    /// What is wrong with it.
    pub warnings: Vec<String>,
}

impl PlanterDef {
    /// Reads the component; `item` names it in warnings.
    pub fn parse(el: &Element, component: usize, item: &str) -> Self {
        let mut warnings = Vec::new();
        let mut found: Vec<(i32, PlantSlot)> = el
            .children_named("plantslot")
            .map(|s| {
                (
                    i32_or(s, "slot", 0),
                    PlantSlot {
                        offset: vec2_or(s, "offset", [0.0; 2]),
                        size: i32_or(s, "size", 1),
                    },
                )
            })
            .collect();
        found.sort_by_key(|s| s.0);
        // §2.3: numbers from 0 without a gap; what follows a gap is lost.
        let mut slots = Vec::new();
        for (n, slot) in found {
            if usize::try_from(n) == Ok(slots.len()) {
                slots.push(slot);
            } else {
                warnings.push(format!(
                    "planter \"{item}\": plant slot {n} is twice there or after a gap"
                ));
            }
        }
        let mut errors = Vec::new();
        let seeds = el
            .children_named("suitableseed")
            .filter_map(|s| super::inventory::parse_containable(s, &mut errors))
            .collect();
        warnings.extend(
            errors
                .into_iter()
                .map(|e| format!("planter \"{item}\": {e}")),
        );
        Self {
            component,
            max_water: f32_or(el, "maxwater", 100.0),
            flooding: f32_or(el, "wateringwhenflooded", 33.0),
            fertilizer_capacity: f32_or(el, "fertilizercapacity", 100.0),
            salt_rate: f32_or(el, "saltabsorptionrate", 0.025),
            show_target: bool_or(el, "showtargetwaterlevel", false),
            start: [
                f32_or(el, "currentwater", 0.0),
                f32_or(el, "fertilizer", 0.0),
                f32_or(el, "salinity", 0.0),
                f32_or(el, "targetwaterlevel", 50.0),
            ],
            work_time: f32_or(el, "pickingtime", 0.0),
            slots,
            seeds,
            warnings,
        }
    }

    /// Whether the planter takes this seed (§4.2 step 1).
    pub fn suits(&self, seed: &super::inventory::InventoryDef, tags: &[String]) -> bool {
        self.seeds
            .iter()
            .any(|s| s.matches(&seed.identifier, tags, seed.variant_of.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn plant(xml: &str) -> GrowableDef {
        let doc = Document::parse(xml).expect("xml");
        let resolve = |p: &str| Some(std::path::PathBuf::from(p));
        let ctx = TextureContext {
            folder: "Mod",
            resolve: &resolve,
        };
        GrowableDef::parse(&doc.root, 2, "test", ctx)
    }

    #[test]
    fn old_attributes_are_converted() {
        let d = plant(
            r#"<Growable growthspeed="0.005" waterusedpersecond="0.01" maximumvines="10"
                 hardiness="0.4" productrate="0.2" seedrate="0.1"/>"#,
        );
        let p = &d.props;
        assert!((p.growth_interval - 200.0).abs() < 1e-3);
        assert!((p.water_per_vine - 0.1).abs() < 1e-6);
        assert_eq!(
            [
                p.dryness_damage,
                p.overwater_damage,
                p.underfertilized_damage,
                p.overfertilized_damage
            ],
            [0.4; 4]
        );
        assert_eq!([p.product_chance, p.seed_chance], [0.2, 0.1]);
        assert_eq!(p.flower_quantity, 3);
    }

    #[test]
    fn contradictions_and_too_many_flowers_are_reported() {
        let d = plant(
            r#"<Growable toodrythreshold="0.9" overwaterthreshold="0.5" flowerquantity="9"
                 underfertilizedthreshold="0.9" overfertilizedthreshold="0.5"
                 basehealth="-20" maximumvines="4"/>"#,
        );
        assert_eq!(d.props.flower_quantity, 3);
        assert_eq!(d.warnings.len(), 5, "{:?}", d.warnings);
    }

    #[test]
    fn products_and_sprites() {
        let d = plant(
            r#"<Growable maximumvines="1" flowerquantity="0">
                 <ProducedItem identifier="a" probability="0.6" fertilizerconsumedperfruiting="2"/>
                 <ProducedItem identifier="b" probabilityatmincondition="0.7">
                   <StatusEffect type="OnProduceSpawned" target="This" condition="50"/>
                   <StatusEffect type="OnUse" target="This" condition="50"/>
                 </ProducedItem>
                 <VineSprites vineatlas="v.png">
                   <VineSprite type="stem" sourcerect="1,2,3,4"/>
                   <VineSprite type="VerticalLane" sourcerect="9,9,9,9"/>
                   <LeafSprite texture="l.png" sourcerect="0,0,8,8"/>
                 </VineSprites>
               </Growable>"#,
        );
        assert_eq!(d.products[0].weight, [0.6; 2]);
        assert_eq!(d.products[1].weight, [0.7, 1.0]);
        assert_eq!(d.products[1].effects.len(), 1);
        let s = d.sprites.as_ref().expect("sprites");
        assert_eq!(s.regions[0].expect("stem").source, [1.0, 2.0, 3.0, 4.0]);
        assert!(s.regions[10].is_some());
        assert_eq!(d.foliage_variants(), [0, 1]);
        assert_eq!(d.warnings.len(), 1, "{:?}", d.warnings);
    }

    #[test]
    fn planter_slots_need_no_order_but_no_gaps() {
        let doc = Document::parse(
            r#"<Planter pickingtime="5">
                 <PlantSlot slot="1" offset="4,5" size="2"/>
                 <PlantSlot offset="0,32"/>
                 <PlantSlot slot="3"/>
                 <SuitableSeed items="seed"/>
               </Planter>"#,
        )
        .expect("xml");
        let p = PlanterDef::parse(&doc.root, 0, "pot");
        assert_eq!(p.slots.len(), 2);
        assert_eq!(p.slots[1].size, 2);
        assert_eq!(p.warnings.len(), 1);
        let mut seed = super::super::inventory::InventoryDef::default();
        assert!(!p.suits(&seed, &[]));
        seed.identifier = "x".into();
        assert!(p.suits(&seed, &["Seed".into()]));
    }
}
