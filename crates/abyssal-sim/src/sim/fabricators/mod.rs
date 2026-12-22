// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fabricators and deconstructors: the per-fabricator recipe table,
//! ingredient gathering, the can-fabricate check, timing with power and
//! skills, completion (ingredients, outputs, quality, skill gain) and the
//! deconstructor's sequential and simultaneous modes.
//! Rules: `docs/specs/fabricators.md` §3–§4 (interfaces: §8–§9 in
//! `abyssal-ui`).
//!
//! Skills, talents and unlocked recipes are the character's
//! (`talents/03-abilities.md` §5, `05-stats-and-effects.md` §6). Traitors,
//! stolen flags and the network are hooks (§10).

pub mod logic;
pub(crate) mod run;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::recipes::{Deconstruct, Recipe};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::EntityIndex;
use crate::sim::inventory::InvId;
use crate::{EntityId, EntityKind};

pub use run::{FabricatorView, RecipeStatus};

/// Prefab facts fabrication needs, by item prefab index.
#[derive(Debug, Clone, Default)]
pub struct PrefabFacts {
    /// Identifier.
    pub identifier: String,
    /// Display-independent name (lower case, fallback candidate lookup).
    pub name: String,
    /// Tags.
    pub tags: Vec<String>,
    /// `health`.
    pub health: f32,
    /// Default price (0 without).
    pub price: i32,
    /// `maxstacksize`.
    pub max_stack: i32,
    /// Has a `<Quality>` component.
    pub has_quality: bool,
    /// `Condition` quality stat per level (max condition bonus).
    pub quality_condition: f32,
    /// Recipes.
    pub recipes: Arc<Vec<Recipe>>,
    /// `<Deconstruct>`.
    pub deconstruct: Option<Arc<Deconstruct>>,
}

/// Recipes and item facts of every prefab (§1, §2).
#[derive(Resource, Debug, Clone, Default)]
pub struct FabricationLibrary {
    /// Facts by prefab index.
    pub prefabs: Vec<PrefabFacts>,
    /// Prefab index by lower-case identifier.
    pub by_identifier: HashMap<String, usize>,
    /// Prefab indices by lower-case tag, in collection (load) order.
    pub by_tag: HashMap<String, Vec<usize>>,
    /// `SkillIncreasePerFabricatorRequiredSkill` (default 0.5; the
    /// install's `SkillSettings.xml` says 2).
    pub skill_gain_per_level: f32,
    /// `SingleRoundSkillGainMultiplier` outside campaigns (5).
    pub single_round_multiplier: f32,
}

impl FabricationLibrary {
    /// Builds the library from the prefabs.
    pub fn build(prefabs: &MapPrefabs) -> Self {
        let mut lib = Self {
            skill_gain_per_level: 0.5,
            single_round_multiplier: 5.0,
            ..Self::default()
        };
        for (i, p) in prefabs.items.iter().enumerate() {
            lib.by_identifier
                .entry(p.identifier.to_lowercase())
                .or_insert(i);
            for t in &p.tags {
                lib.by_tag.entry(t.to_lowercase()).or_default().push(i);
            }
            lib.prefabs.push(PrefabFacts {
                identifier: p.identifier.clone(),
                name: p.name.to_lowercase(),
                tags: p.tags.clone(),
                health: p.max_condition,
                price: p.default_price.unwrap_or(0),
                max_stack: p.inventory.max_stack_size,
                has_quality: p.has_quality,
                quality_condition: p.quality_condition,
                recipes: Arc::new(p.recipes.clone()),
                deconstruct: p.deconstruct.clone().map(Arc::new),
            });
        }
        lib
    }

    /// Candidate prefabs of a required item (§1.3).
    pub fn candidates(&self, r: &abyssal_content::prefabs::recipes::RequiredItem) -> Vec<usize> {
        match (&r.identifier, &r.tag) {
            (Some(id), _) => {
                let lower = id.to_lowercase();
                self.by_identifier
                    .get(&lower)
                    .copied()
                    .or_else(|| self.prefabs.iter().position(|p| p.name == lower))
                    .into_iter()
                    .collect()
            }
            (None, Some(tag)) => self
                .by_tag
                .get(&tag.to_lowercase())
                .cloned()
                .unwrap_or_default(),
            (None, None) => Vec::new(),
        }
    }

    /// A prefab index by identifier.
    pub fn prefab(&self, identifier: &str) -> Option<usize> {
        self.by_identifier.get(&identifier.to_lowercase()).copied()
    }
}

/// One recipe of a fabricator's table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableEntry {
    /// Target prefab index.
    pub prefab: usize,
    /// Index among the target's recipes.
    pub recipe: usize,
    /// Recipe hash.
    pub hash: u32,
    /// Candidate prefabs per required item.
    pub candidates: Vec<Vec<usize>>,
}

/// Fabrication state (§3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FabState {
    /// Idle.
    #[default]
    Stopped,
    /// Fabricating.
    Active,
    /// Paused for low voltage.
    Paused,
}

/// A `Fabricator` component (§3).
#[derive(Component, Debug, Clone)]
pub struct FabricatorState {
    /// Component index.
    pub component: usize,
    /// Fewer than two containers: never updated.
    pub disabled: bool,
    /// `fabricationspeed`.
    pub speed: f32,
    /// `skillrequirementmultiplier`.
    pub skill_multiplier: f32,
    /// `amounttofabricate` (1..99).
    pub amount_to_fabricate: i32,
    /// `createbuttontext`.
    pub create_text: String,
    /// `fabricationlimitreachedtext`.
    pub limit_text: String,
    /// Interface switches (sort, available-only, categories).
    pub interface: [bool; 3],
    /// The recipe table in ascending signed-hash order (§3.2).
    pub table: Arc<Vec<TableEntry>>,
    /// Limits by hash.
    pub limits: HashMap<u32, i32>,
    /// Hashes in the order their limits were created.
    pub limit_order: Vec<u32>,
    /// State.
    pub state: FabState,
    /// The recipe being fabricated.
    pub recipe: Option<u32>,
    /// The user.
    pub user: Option<Entity>,
    /// Required time (s).
    pub required_time: f32,
    /// Time until ready (s).
    pub time_until_ready: f32,
    /// Progress 0…1.
    pub progress: f32,
    /// Amount still to fabricate.
    pub amount_remaining: i32,
    /// Ingredients moved into the input for this run.
    pub chosen: Vec<EntityId>,
    /// Available ingredients by prefab (first appearance order), each in
    /// §3.6 order.
    pub available: Vec<(usize, Vec<EntityId>)>,
    /// Inventories ingredients come from besides the input.
    pub linked: Vec<InvId>,
    /// Ingredient refresh timer (s).
    pub refresh_timer: f32,
}

/// A `Deconstructor` component (§4).
#[derive(Component, Debug, Clone)]
pub struct DeconstructorState {
    /// Component index.
    pub component: usize,
    /// Fewer than two containers.
    pub disabled: bool,
    /// `deconstructionspeed`.
    pub speed: f32,
    /// `deconstructitemssimultaneously`.
    pub simultaneous: bool,
    /// `activatebuttontext`.
    pub button_text: String,
    /// `infotext`.
    pub info_text: String,
    /// `infoareawidth`.
    pub info_area_width: f32,
    /// `showoutput`.
    pub show_output: bool,
    /// Active.
    pub active: bool,
    /// The user.
    pub user: Option<Entity>,
    /// Progress timer (s).
    pub timer: f32,
    /// Progress 0…1.
    pub progress: f32,
    /// User speed multiplier (talent stat; 1).
    pub user_speed: f32,
}

/// Something fabrication did that other systems handle (hooks).
#[derive(Debug, Clone, PartialEq)]
pub enum FabricationEvent {
    /// A character gains skill from fabricating (`character-info.md`
    /// skill gain rule applies).
    SkillGain {
        /// The character.
        character: EntityId,
        /// Skill identifier.
        skill: String,
        /// Gain before the character's divisor.
        amount: f32,
    },
    /// An item was fabricated ("item fabricated" event hook).
    Fabricated {
        /// The fabricator.
        fabricator: EntityId,
        /// The new item.
        item: EntityId,
        /// The user.
        user: Option<EntityId>,
    },
    /// An item was deconstructed.
    Deconstructed {
        /// The deconstructor.
        deconstructor: EntityId,
        /// Prefab identifier of the processed item.
        identifier: String,
        /// Outputs spawned.
        outputs: Vec<EntityId>,
    },
    /// Server log line.
    Log(String),
}

/// Events of the last ticks (drained by the client).
#[derive(Resource, Debug, Default, Clone)]
pub struct FabricationEvents(pub Vec<FabricationEvent>);

fn read_attrs(el: &Element, saved: Option<&Element>, mut f: impl FnMut(&str, &str)) {
    for e in std::iter::once(el).chain(saved) {
        for (n, v) in &e.attributes {
            f(&n.to_ascii_lowercase(), v.trim());
        }
    }
}

fn parse_f32(v: &str) -> Option<f32> {
    abyssal_xml::values::parse_f32(v).ok()
}

fn parse_bool(v: &str) -> Option<bool> {
    abyssal_xml::values::parse_bool(v).ok()
}

/// The recipe table of a fabricator item (§3.2): suitable recipes with
/// candidates for every ingredient, unique hashes, ascending by the hash
/// as a signed integer. Limits are drawn with `limit`.
pub fn recipe_table(
    lib: &FabricationLibrary,
    identifier: &str,
    tags: &[String],
    limit: &mut dyn FnMut(i32, i32) -> i32,
    errors: &mut Vec<String>,
) -> (Vec<TableEntry>, HashMap<u32, i32>, Vec<u32>) {
    let mut table: Vec<TableEntry> = Vec::new();
    let mut limits = HashMap::default();
    let mut order = Vec::new();
    for (p, facts) in lib.prefabs.iter().enumerate() {
        for (k, r) in facts.recipes.iter().enumerate() {
            if !r.suitable_for(identifier, tags) {
                continue;
            }
            let candidates: Vec<Vec<usize>> = r.items.iter().map(|i| lib.candidates(i)).collect();
            if candidates.iter().any(Vec::is_empty) {
                errors.push(format!(
                    "fabricator \"{identifier}\": could not find the ingredient of a recipe of \"{}\"",
                    facts.identifier
                ));
                continue;
            }
            if let Some(other) = table.iter().find(|e| e.hash == r.hash) {
                errors.push(format!(
                    "fabricator \"{identifier}\": duplicate recipe in \"{}\"",
                    lib.prefabs[other.prefab].identifier
                ));
                continue;
            }
            if r.limit_max >= 0 {
                limits.insert(r.hash, limit(r.limit_min, r.limit_max));
                order.push(r.hash);
            }
            table.push(TableEntry {
                prefab: p,
                recipe: k,
                hash: r.hash,
                candidates,
            });
        }
    }
    // Matches original behaviour: the immutable dictionary enumerates by
    // the key's hash code (the uint's bits as an int).
    table.sort_by_key(|e| e.hash as i32);
    (table, limits, order)
}

/// An item that was being made when the game was saved (§3.16).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HalfMade {
    /// The fabricator.
    fabricator: Entity,
    /// Identifier of the item.
    item: String,
    /// Time until it is ready (s).
    left: f32,
    /// Time it takes (s).
    required: f32,
}

/// Creates the component states of the loaded items; what was being made is
/// returned for [`resume`].
pub(crate) fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &MapPrefabs,
) -> Vec<HalfMade> {
    let mut half_made = Vec::new();
    let lib = FabricationLibrary::build(prefabs);
    world.insert_resource(FabricationEvents::default());
    let index: HashMap<EntityId, Entity> = world.resource::<EntityIndex>().0.clone();
    let mut tables: HashMap<String, Arc<Vec<TableEntry>>> = HashMap::default();
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let (Some(prefab), Some(&entity)) = (prefabs.items.get(item.prefab), index.get(&e.id))
            else {
                continue;
            };
            let containers = prefab.inventory.containers.len();
            for (k, def) in prefab.components.iter().enumerate() {
                let saved = item.components.get(k).and_then(Option::as_ref);
                match def.name.to_ascii_lowercase().as_str() {
                    "fabricator" => {
                        let mut errors = Vec::new();
                        let mut limit = |lo: i32, hi: i32| {
                            let mut rng = world.resource_mut::<super::Unsynced>();
                            // Uniform integer in [lo, hi] (unsynced, §3.2).
                            abyssal_core::random::range_i32(&mut rng.0, lo, hi.max(lo) + 1)
                        };
                        let (table, limits, order) = recipe_table(
                            &lib,
                            &prefab.identifier,
                            &prefab.tags,
                            &mut limit,
                            &mut errors,
                        );
                        for err in errors {
                            tracing::error!("{err}");
                        }
                        let table = tables
                            .entry(prefab.identifier.to_lowercase())
                            .or_insert_with(|| Arc::new(table))
                            .clone();
                        let mut s = FabricatorState {
                            component: k,
                            disabled: containers < 2,
                            speed: 1.0,
                            skill_multiplier: 1.0,
                            amount_to_fabricate: 1,
                            create_text: "FabricatorCreate".to_owned(),
                            limit_text: "vendingmachine.outofstock".to_owned(),
                            interface: [true; 3],
                            table,
                            limits,
                            limit_order: order,
                            state: FabState::Stopped,
                            recipe: None,
                            user: None,
                            required_time: 0.0,
                            time_until_ready: 0.0,
                            progress: 0.0,
                            amount_remaining: 0,
                            chosen: Vec::new(),
                            available: Vec::new(),
                            linked: Vec::new(),
                            refresh_timer: 0.0,
                        };
                        if s.disabled {
                            tracing::error!(
                                "fabricator \"{}\" must have two ItemContainer components",
                                prefab.identifier
                            );
                        }
                        read_attrs(&def.element, saved, |n, v| match n {
                            "fabricationspeed" => s.speed = parse_f32(v).unwrap_or(s.speed),
                            "skillrequirementmultiplier" => {
                                s.skill_multiplier = parse_f32(v).unwrap_or(s.skill_multiplier);
                            }
                            "amounttofabricate" => {
                                s.amount_to_fabricate = parse_f32(v)
                                    .map_or(1, |f| f as i32)
                                    .clamp(1, logic::MAX_AMOUNT);
                            }
                            "createbuttontext" => s.create_text = v.to_owned(),
                            "fabricationlimitreachedtext" => s.limit_text = v.to_owned(),
                            "showsortbydropdown" => {
                                s.interface[0] = parse_bool(v).unwrap_or(true);
                            }
                            "showavailableonlytickbox" => {
                                s.interface[1] = parse_bool(v).unwrap_or(true);
                            }
                            "showcategorybuttons" => {
                                s.interface[2] = parse_bool(v).unwrap_or(true);
                            }
                            _ => {}
                        });
                        world.entity_mut(entity).insert(s);
                        crate::sim::items::insert_part(
                            world,
                            entity,
                            k,
                            crate::sim::items::Part::Fabricator,
                        );
                        let text = |n: &str| saved.and_then(|e| e.attr(n));
                        let time = |n: &str| text(n).and_then(parse_f32).unwrap_or(0.0);
                        if let Some(item) = text("fabricateditemidentifier")
                            && !item.is_empty()
                        {
                            half_made.push(HalfMade {
                                fabricator: entity,
                                item: item.to_owned(),
                                left: time("savedtimeuntilready"),
                                required: time("savedrequiredtime"),
                            });
                        }
                    }
                    "deconstructor" => {
                        let mut s = DeconstructorState {
                            component: k,
                            disabled: containers < 2,
                            speed: 1.0,
                            simultaneous: false,
                            button_text: "DeconstructorDeconstruct".to_owned(),
                            info_text: String::new(),
                            info_area_width: 0.0,
                            show_output: true,
                            active: false,
                            user: None,
                            timer: 0.0,
                            progress: 0.0,
                            user_speed: 1.0,
                        };
                        read_attrs(&def.element, saved, |n, v| match n {
                            "deconstructionspeed" => s.speed = parse_f32(v).unwrap_or(s.speed),
                            "deconstructitemssimultaneously" => {
                                s.simultaneous = parse_bool(v).unwrap_or(false);
                            }
                            "activatebuttontext" => s.button_text = v.to_owned(),
                            "infotext" => s.info_text = v.to_owned(),
                            "infoareawidth" => {
                                s.info_area_width = parse_f32(v).unwrap_or(0.0);
                            }
                            "showoutput" => s.show_output = parse_bool(v).unwrap_or(true),
                            _ => {}
                        });
                        // It goes on with what is in it, from the start.
                        s.active = saved
                            .and_then(|e| e.attr("isactive"))
                            .is_some_and(|v| parse_bool(v).unwrap_or(false));
                        world.entity_mut(entity).insert(s);
                        crate::sim::items::insert_part(
                            world,
                            entity,
                            k,
                            crate::sim::items::Part::Deconstructor,
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    world.insert_resource(lib);
    half_made
}

/// Goes on making what was half made when the game was saved, for nobody in
/// particular (§3.16). Needs the finished world.
pub(crate) fn resume(world: &mut World, half_made: Vec<HalfMade>) {
    for h in half_made {
        let recipe = world.get::<FabricatorState>(h.fabricator).and_then(|s| {
            let lib = world.resource::<FabricationLibrary>();
            s.table
                .iter()
                .find(|t| {
                    let p = lib.prefabs.get(t.prefab);
                    p.is_some_and(|p| p.identifier.eq_ignore_ascii_case(&h.item))
                })
                .map(|t| t.hash)
        });
        let Some(hash) = recipe else {
            tracing::error!("a fabricator cannot go on making \"{}\"", h.item);
            continue;
        };
        if run::start(world, h.fabricator, hash, None)
            && let Some(mut s) = world.get_mut::<FabricatorState>(h.fabricator)
        {
            s.time_until_ready = h.left;
            s.required_time = h.required;
        }
    }
}

/// Fabricators have no system of their own any more.
pub fn add_systems(_schedule: &mut Schedule) {
    // Fabricators and deconstructors update inside the unified item loop
    // at their component's place (`sim/items.rs`, `Part::Fabricator`,
    // `Part::Deconstructor`; `game-loop.md` §3.3 step 5).
}
