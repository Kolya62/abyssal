// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Property conditionals: parsing a `<Conditional>` element into
//! comparisons and evaluating them against targets.
//! Rules: `docs/specs/conditionals.md` §2 (format), §3 (operator words), §4
//! (one comparison against one target), §5 (value comparison), §6
//! (generic combination), §7 (item matching); `docs/specs/status-effects.md`
//! §5.7 (the status-effect combination with container handling).
//!
//! Evaluation is generic over a [`ConditionalEnv`], so the simulation
//! supplies the world and the unit tests supply mocks.

use abyssal_xml::Element;

use super::value::{invariant_f32, nearly_equal};
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;

/// A comparison operator (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    /// `e`, `eq`, `equals`, or no operator word.
    Equals,
    /// `ne`, `neq`, `notequals`, `!`, `!e`, `!eq`, `!equals`.
    NotEquals,
    /// `gt`, `greaterthan`.
    GreaterThan,
    /// `lt`, `lessthan`.
    LessThan,
    /// `gte`, `gteq`, `greaterthanequals`.
    GreaterThanEquals,
    /// `lte`, `lteq`, `lessthanequals`.
    LessThanEquals,
}

impl CompareOp {
    /// The operator of a lower-cased operator word.
    pub fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "e" | "eq" | "equals" => Self::Equals,
            "ne" | "neq" | "notequals" | "!" | "!e" | "!eq" | "!equals" => Self::NotEquals,
            "gt" | "greaterthan" => Self::GreaterThan,
            "lt" | "lessthan" => Self::LessThan,
            "gte" | "gteq" | "greaterthanequals" => Self::GreaterThanEquals,
            "lte" | "lteq" | "lessthanequals" => Self::LessThanEquals,
            _ => return None,
        })
    }

    /// Splits an attribute's text into operator and value (§3): the part
    /// before the first space decides; without an operator word the whole
    /// text is the value.
    pub fn split(text: &str) -> (Self, &str) {
        if let Some((head, rest)) = text.split_once(' ')
            && let Some(op) = Self::from_word(&head.to_lowercase())
        {
            return (op, rest);
        }
        (Self::Equals, text)
    }

    /// Compares two numbers (§5.1).
    pub fn numbers(self, actual: f32, value: f32) -> bool {
        match self {
            Self::Equals => nearly_equal(actual, value),
            Self::NotEquals => !nearly_equal(actual, value),
            Self::GreaterThan => actual > value,
            Self::LessThan => actual < value,
            Self::GreaterThanEquals => actual >= value,
            Self::LessThanEquals => actual <= value,
        }
    }

    /// Compares two ordered values with plain ordering (enums, §4.7).
    pub fn ordered(self, actual: i64, value: i64) -> bool {
        match self {
            Self::Equals => actual == value,
            Self::NotEquals => actual != value,
            Self::GreaterThan => actual > value,
            Self::LessThan => actual < value,
            Self::GreaterThanEquals => actual >= value,
            Self::LessThanEquals => actual <= value,
        }
    }

    fn is_ordering(self) -> bool {
        !matches!(self, Self::Equals | Self::NotEquals)
    }
}

/// How several conditionals or components combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogicOp {
    /// All must pass.
    #[default]
    And,
    /// One must pass.
    Or,
}

impl LogicOp {
    /// Parses `And` / `Or` ignoring case; anything else is `default`.
    pub fn parse(text: &str, default: Self) -> Self {
        let t = text.trim();
        if t.eq_ignore_ascii_case("and") {
            Self::And
        } else if t.eq_ignore_ascii_case("or") {
            Self::Or
        } else {
            default
        }
    }
}

/// What a comparison tests (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConditionKind {
    /// An affliction strength or a property value (§4.2).
    PropertyValueOrAffliction,
    /// A skill level (§4.3).
    SkillRequirement,
    /// The display name (§4.6).
    Name,
    /// The species name (§4.6).
    SpeciesName,
    /// The species group (§4.6).
    SpeciesGroup,
    /// Species or item tags (§4.4).
    HasTag,
    /// Tags of running duration/delayed effects (§4.5).
    HasStatusTag,
    /// Head preset tags (§4.6).
    HasSpecifierTag,
    /// The kind of entity (§4.6).
    EntityType,
    /// The limb type (§4.6).
    LimbType,
    /// The campaign's world hostility (§4.7).
    WorldHostility,
    /// The level's difficulty (§4.8).
    LevelDifficulty,
}

impl ConditionKind {
    fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "name" => Self::Name,
            "speciesname" => Self::SpeciesName,
            "speciesgroup" => Self::SpeciesGroup,
            "hastag" => Self::HasTag,
            "hasstatustag" => Self::HasStatusTag,
            "hasspecifiertag" => Self::HasSpecifierTag,
            "entitytype" => Self::EntityType,
            "limbtype" => Self::LimbType,
            "worldhostility" => Self::WorldHostility,
            "leveldifficulty" => Self::LevelDifficulty,
            "skillrequirement" => Self::SkillRequirement,
            _ => Self::PropertyValueOrAffliction,
        }
    }
}

/// Settings attributes that are not comparisons (§2.1). `itemcomponentcomparison`
/// is a setting **and** a comparison.
const SETTINGS: [&str; 7] = [
    "targetitemcomponent",
    "targetself",
    "targetcontainer",
    "targetgrandparent",
    "targetcontaineditem",
    "skillrequirement",
    "targetslot",
];

/// One comparison of a conditional element with the element's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    /// Attribute name, lower-cased (identifiers compare ignoring case).
    pub name: String,
    /// Kind.
    pub kind: ConditionKind,
    /// Operator.
    pub op: CompareOp,
    /// Value text after the operator word.
    pub value: String,
    /// The value as an invariant float.
    pub number: Option<f32>,
    /// The value split on `,` (no trimming), lower-cased.
    pub tags: Vec<String>,
    /// The value as a world hostility (Low … Hellish = 0 … 3).
    pub hostility: i64,
    /// `targetitemcomponent`: component element name, compared exactly.
    pub target_item_component: String,
    /// `targetself`.
    pub target_self: bool,
    /// `targetcontainer`.
    pub target_container: bool,
    /// `targetgrandparent`.
    pub target_grandparent: bool,
    /// `targetcontaineditem`.
    pub target_contained_item: bool,
    /// `itemcomponentcomparison` (default Or).
    pub item_component_comparison: LogicOp,
}

/// Parses `value` as a world hostility the way .NET enum parsing does:
/// leading white space skipped, a leading digit or sign reads an integer
/// (any value), a comma list of names ORs their values; failure → Low.
pub fn parse_hostility(value: &str) -> i64 {
    const NAMES: [&str; 4] = ["low", "medium", "high", "hellish"];
    let v = value.trim_start();
    if v.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '+') {
        return v.trim_end().parse::<i64>().unwrap_or(0);
    }
    let mut acc = 0i64;
    for part in v.split(',') {
        let p = part.trim().to_ascii_lowercase();
        match NAMES.iter().position(|n| *n == p) {
            Some(i) => acc |= i as i64,
            None => return 0,
        }
    }
    acc
}

/// Parses one conditional element into its comparisons (§2). Errors (an
/// empty value) are pushed to `errors`; the comparison is skipped.
pub fn parse_conditional(el: &Element, errors: &mut Vec<String>) -> Vec<Comparison> {
    let attr_bool = |name: &str| {
        el.attr(name)
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
    };
    let target_item_component = el.attr("targetitemcomponent").unwrap_or("").to_owned();
    let target_self = attr_bool("targetself");
    let target_container = attr_bool("targetcontainer");
    let target_grandparent = attr_bool("targetgrandparent");
    let target_contained_item = attr_bool("targetcontaineditem");
    let skill = attr_bool("skillrequirement");
    let item_component_comparison = el
        .attr("itemcomponentcomparison")
        .map_or(LogicOp::Or, |v| LogicOp::parse(v, LogicOp::Or));
    let mut out = Vec::new();
    for (name, text) in &el.attributes {
        let lower = name.to_ascii_lowercase();
        if SETTINGS.contains(&lower.as_str()) {
            continue;
        }
        let (op, value) = CompareOp::split(text);
        if value.trim().is_empty() {
            errors.push(format!(
                "conditional attribute \"{name}\" (line {}) has no value",
                el.line
            ));
            continue;
        }
        let kind = if skill {
            ConditionKind::SkillRequirement
        } else {
            ConditionKind::from_name(&lower)
        };
        out.push(Comparison {
            kind,
            op,
            value: value.to_owned(),
            number: invariant_f32(value),
            tags: value.split(',').map(str::to_lowercase).collect(),
            hostility: parse_hostility(value),
            target_item_component: target_item_component.clone(),
            target_self,
            target_container,
            target_grandparent,
            target_contained_item,
            item_component_comparison,
            name: lower,
        });
    }
    out
}

/// The kind of a conditional target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// A character.
    Character,
    /// A limb.
    Limb,
    /// An item.
    Item,
    /// An item component.
    Component,
    /// A structure.
    Structure,
    /// Anything else (hulls, gaps, emitter properties).
    Other,
}

/// A property value as conditionals read it (§5.2).
#[derive(Debug, Clone, PartialEq)]
pub enum PropRead {
    /// A float property.
    Float(f32),
    /// An int property.
    Int(i32),
    /// A bool property.
    Bool(bool),
    /// Any other value, by its text form (strings, identifiers as written,
    /// enum member names, vector and colour text forms, other integer-like
    /// types).
    Text(String),
    /// A reference property holding nothing.
    Null,
}

/// Who owns the inventory an item is in (`status-effects.md` §5.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryOwner<T> {
    /// Not in an inventory.
    NoInventory,
    /// An item's container.
    Item(T),
    /// A character's inventory.
    Character(T),
    /// Something else, or nothing.
    Other,
}

/// The world as conditionals see it.
pub trait ConditionalEnv {
    /// A target handle.
    type T: Copy + PartialEq;
    /// Kind of a target.
    fn kind(&self, t: Self::T) -> TargetKind;
    /// The character behind a target: itself, or the limb's character.
    fn character_of(&self, t: Self::T) -> Option<Self::T>;
    /// Whether an affliction prefab with this identifier exists (lower-case).
    fn affliction_exists(&self, id: &str) -> bool;
    /// Strength of the first affliction with this identifier in the
    /// character's collection (0 if none); `None` when it has no health.
    fn affliction_strength(&self, character: Self::T, id: &str) -> Option<f32>;
    /// A readable property of the target by lower-case name (`None` = the
    /// target has no such property).
    fn property(&self, t: Self::T, name: &str) -> Option<PropRead>;
    /// A property of the character's ragdoll / animation controller.
    fn ragdoll_property(&self, character: Self::T, name: &str) -> Option<PropRead>;
    /// Effective skill level.
    fn skill_level(&self, character: Self::T, skill: &str) -> f32;
    /// Whether the character's species has the tag (lower-case).
    fn species_has_tag(&self, character: Self::T, tag: &str) -> bool;
    /// Whether the item has the tag (instance or prefab, lower-case).
    fn item_has_tag(&self, item: Self::T, tag: &str) -> bool;
    /// Whether a running duration or delayed entry with this effect tag
    /// holds the target (lower-case tag).
    fn has_status_tag(&self, t: Self::T, tag: &str) -> bool;
    /// Display name (§4.6 Name).
    fn display_name(&self, t: Self::T) -> Option<String>;
    /// Head preset tags of a character with info (`None` without info).
    fn specifier_tags(&self, character: Self::T) -> Option<Vec<String>>;
    /// Species name.
    fn species_name(&self, character: Self::T) -> String;
    /// Species group (may be empty).
    fn species_group(&self, character: Self::T) -> String;
    /// Limb type of a limb target.
    fn limb_type(&self, t: Self::T) -> Option<LimbType>;
    /// The campaign's world hostility, `None` outside a campaign.
    fn world_hostility(&self) -> Option<i64>;
    /// The loaded level's difficulty.
    fn level_difficulty(&self) -> Option<f32>;
    /// Items contained in a target (§4.1).
    fn contained_items(&self, t: Self::T) -> Vec<Self::T>;
    /// The item of an item or component target.
    fn item_of(&self, t: Self::T) -> Option<Self::T>;
    /// Element name of a component target.
    fn component_name(&self, t: Self::T) -> Option<String>;
    /// Who owns the inventory an item is in.
    fn inventory_owner(&self, item: Self::T) -> InventoryOwner<Self::T>;
    /// The item whose inventory holds the item (character inventories do
    /// not count).
    fn container_item(&self, item: Self::T) -> Option<Self::T>;
    /// The item and its components in order (`status-effects.md` §4.11).
    fn property_objects(&self, item: Self::T) -> Vec<Self::T>;
    /// Components of an item with exactly this element name.
    fn components_named(&self, item: Self::T, name: &str) -> Vec<Self::T>;
    /// Reports an evaluation error (logged, not fatal).
    fn report(&self, message: &str);
}

fn compare_number(c: &Comparison, actual: f32) -> bool {
    match c.number {
        Some(v) => c.op.numbers(actual, v),
        None => c.op == CompareOp::NotEquals,
    }
}

fn compare_prop<E: ConditionalEnv>(env: &E, c: &Comparison, p: PropRead) -> bool {
    let ne = c.op == CompareOp::NotEquals;
    match p {
        PropRead::Float(f) => compare_number(c, f),
        PropRead::Int(i) => compare_number(c, i as f32),
        _ if c.op.is_ordering() => {
            env.report(&format!(
                "couldn't compare property \"{}\" with an ordering operator",
                c.name
            ));
            false
        }
        PropRead::Bool(b) => {
            let wanted = c.value.len() == 4 && c.value.eq_ignore_ascii_case("true");
            (b == wanted) != ne
        }
        PropRead::Text(s) => (s == c.value) != ne,
        PropRead::Null => c.value.eq_ignore_ascii_case("null") != ne,
    }
}

/// One comparison against one target (§4), `None` = no target.
pub fn matches<E: ConditionalEnv>(env: &E, c: &Comparison, target: Option<E::T>) -> bool {
    if c.target_contained_item {
        let Some(t) = target else {
            return false;
        };
        return env
            .contained_items(t)
            .into_iter()
            .any(|i| matches_direct(env, c, Some(i)));
    }
    matches_direct(env, c, target)
}

fn matches_direct<E: ConditionalEnv>(env: &E, c: &Comparison, target: Option<E::T>) -> bool {
    let ne = c.op == CompareOp::NotEquals;
    let ch = target.and_then(|t| env.character_of(t));
    let eq_only = |eq: bool| eq != ne;
    match c.kind {
        ConditionKind::PropertyValueOrAffliction => {
            if env.affliction_exists(&c.name) {
                return match ch.and_then(|ch| env.affliction_strength(ch, &c.name)) {
                    Some(s) => compare_number(c, s),
                    None => ne,
                };
            }
            if let Some(t) = target
                && let Some(p) = env.property(t, &c.name)
            {
                return compare_prop(env, c, p);
            }
            if let Some(ch) = ch {
                if let Some(p) = env.property(ch, &c.name) {
                    return compare_prop(env, c, p);
                }
                if let Some(p) = env.ragdoll_property(ch, &c.name) {
                    return compare_prop(env, c, p);
                }
            }
            ne
        }
        ConditionKind::SkillRequirement => match ch {
            Some(ch) => compare_number(c, env.skill_level(ch, &c.name)),
            None => ne,
        },
        ConditionKind::HasTag => {
            let count = if let Some(ch) = ch {
                c.tags.iter().filter(|t| env.species_has_tag(ch, t)).count()
            } else if let Some(t) = target.filter(|t| env.kind(*t) == TargetKind::Item) {
                c.tags.iter().filter(|g| env.item_has_tag(t, g)).count()
            } else {
                return ne;
            };
            if ne {
                count == 0
            } else {
                count == c.tags.len()
            }
        }
        ConditionKind::HasStatusTag => {
            let Some(t) = target else {
                return ne;
            };
            let all = c.tags.iter().all(|g| env.has_status_tag(t, g));
            if ne { !all } else { all }
        }
        ConditionKind::Name => eq_only(
            target
                .and_then(|t| env.display_name(t))
                .is_some_and(|n| n == c.value),
        ),
        ConditionKind::HasSpecifierTag => eq_only(
            target
                .filter(|t| env.kind(*t) == TargetKind::Character)
                .and_then(|t| env.specifier_tags(t))
                .is_some_and(|tags| c.tags.iter().all(|g| tags.iter().any(|t| t == g))),
        ),
        ConditionKind::SpeciesName => {
            eq_only(ch.is_some_and(|ch| env.species_name(ch).eq_ignore_ascii_case(&c.value)))
        }
        ConditionKind::SpeciesGroup => eq_only(ch.is_some_and(|ch| {
            let g = env.species_group(ch);
            !g.is_empty() && !c.value.is_empty() && g.eq_ignore_ascii_case(&c.value)
        })),
        ConditionKind::EntityType => {
            let kind = target.map(|t| env.kind(t));
            let eq = match c.value.to_lowercase().as_str() {
                "character" => kind == Some(TargetKind::Character),
                "limb" => kind == Some(TargetKind::Limb),
                "item" => kind == Some(TargetKind::Item),
                "structure" => kind == Some(TargetKind::Structure),
                "null" => target.is_none(),
                _ => false,
            };
            eq_only(eq)
        }
        ConditionKind::LimbType => {
            let want = LimbType::parse(&c.value);
            eq_only(
                target
                    .and_then(|t| env.limb_type(t))
                    .is_some_and(|l| Some(l) == want),
            )
        }
        ConditionKind::WorldHostility => match env.world_hostility() {
            Some(h) => c.op.ordered(h, c.hostility),
            None => false,
        },
        ConditionKind::LevelDifficulty => match env.level_difficulty() {
            Some(d) => compare_number(c, d),
            None => false,
        },
    }
}

/// `CheckConditionals` (§6): the target used directly.
pub fn check_conditionals<E: ConditionalEnv>(
    env: &E,
    target: Option<E::T>,
    list: &[Comparison],
    op: LogicOp,
) -> bool {
    match op {
        LogicOp::And => list.iter().all(|c| matches(env, c, target)),
        LogicOp::Or => list.is_empty() || list.iter().any(|c| matches(env, c, target)),
    }
}

/// Item matching (`Item.ConditionalMatches`, §7).
pub fn item_matches<E: ConditionalEnv>(env: &E, item: E::T, c: &Comparison) -> bool {
    let mut item = item;
    if c.target_container {
        let Some(container) = env.container_item(item) else {
            return false;
        };
        item = container;
        if c.target_grandparent {
            let Some(g) = env.container_item(item) else {
                return false;
            };
            item = g;
        }
    }
    if c.target_item_component.is_empty() {
        return matches(env, c, Some(item));
    }
    let comps = env.components_named(item, &c.target_item_component);
    match c.item_component_comparison {
        LogicOp::Or => comps.iter().any(|&t| matches(env, c, Some(t))),
        LogicOp::And => !comps.is_empty() && comps.iter().all(|&t| matches(env, c, Some(t))),
    }
}

/// Combines item matching over a list with short-circuiting (component
/// active states, wearable sprites, §8.1).
pub fn item_matches_all<E: ConditionalEnv>(
    env: &E,
    item: E::T,
    list: &[Comparison],
    op: LogicOp,
) -> bool {
    match op {
        LogicOp::And => list.iter().all(|c| item_matches(env, item, c)),
        LogicOp::Or => list.iter().any(|c| item_matches(env, item, c)),
    }
}

fn component_filter<E: ConditionalEnv>(env: &E, c: &Comparison, t: E::T) -> bool {
    c.target_item_component.is_empty()
        || (env.kind(t) == TargetKind::Component
            && env.component_name(t).as_deref() == Some(c.target_item_component.as_str()))
}

/// One conditional of a status effect over its target list
/// (`status-effects.md` §5.7 step 4): `None` = no result (skipped).
pub fn effect_conditional<E: ConditionalEnv>(
    env: &E,
    c: &Comparison,
    targets: &[E::T],
) -> Option<bool> {
    if !c.target_container {
        return Some(
            targets
                .iter()
                .any(|&t| component_filter(env, c, t) && matches(env, c, Some(t))),
        );
    }
    let item = targets.iter().find_map(|&t| env.item_of(t))?;
    let mut owner = match env.inventory_owner(item) {
        InventoryOwner::NoInventory => return Some(c.op == CompareOp::NotEquals),
        o => o,
    };
    if c.target_grandparent
        && let InventoryOwner::Item(i) = owner
    {
        owner = env.inventory_owner(i);
    }
    match owner {
        InventoryOwner::Item(i) => {
            if c.kind == ConditionKind::HasTag {
                Some(matches(env, c, Some(i)))
            } else {
                Some(
                    env.property_objects(i)
                        .into_iter()
                        .any(|t| component_filter(env, c, t) && matches(env, c, Some(t))),
                )
            }
        }
        InventoryOwner::Character(ch) => Some(matches(env, c, Some(ch))),
        InventoryOwner::NoInventory | InventoryOwner::Other => None,
    }
}

/// A status effect's conditionals over its target list with the effect's
/// operator and short-circuiting (`status-effects.md` §5.7 step 3).
pub fn effect_conditions_pass<E: ConditionalEnv>(
    env: &E,
    list: &[Comparison],
    op: LogicOp,
    targets: &[E::T],
) -> bool {
    if list.is_empty() {
        return true;
    }
    for c in list {
        match (op, effect_conditional(env, c, targets)) {
            (LogicOp::Or, Some(true)) => return true,
            (LogicOp::And, Some(false)) => return false,
            _ => {}
        }
    }
    op == LogicOp::And
}
