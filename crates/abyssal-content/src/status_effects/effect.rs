// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading one `<StatusEffect>` (or `<StatusEffectOverride>`) element.
//! Rules: `docs/specs/status-effects.md` §2 (format, attribute
//! classification, children, afflictions, spawns, overrides, load errors),
//! §19 (D1–D3).

use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::action::{ActionType, TargetFlags};
use super::conditional::{Comparison, LogicOp, parse_conditional};
use super::value::PropertyValue;
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;

/// Lookups an effect needs while it loads. Identifiers compare ignoring
/// case.
pub trait EffectLoadContext {
    /// Canonical (lower-case) identifier of the affliction prefab with this
    /// identifier.
    fn affliction(&self, identifier: &str) -> Option<String>;
    /// Canonical identifier of the affliction whose display name is `name`.
    fn affliction_by_name(&self, name: &str) -> Option<String>;
    /// Whether some affliction prefab has this identifier or type.
    fn affliction_key_known(&self, key: &str) -> bool;
    /// Whether an item prefab with this identifier exists.
    fn item_prefab(&self, identifier: &str) -> bool;
    /// Identifier of an item prefab by display name or tag (legacy).
    fn item_by_name_or_tag(&self, name: &str) -> Option<String>;
}

/// A context that accepts every name (tests, content without registries).
#[derive(Debug, Clone, Copy, Default)]
pub struct AcceptAll;

impl EffectLoadContext for AcceptAll {
    fn affliction(&self, identifier: &str) -> Option<String> {
        Some(identifier.to_lowercase())
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        Some(name.to_lowercase())
    }
    fn affliction_key_known(&self, _: &str) -> bool {
        true
    }
    fn item_prefab(&self, _: &str) -> bool {
        true
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        Some(name.to_lowercase())
    }
}

/// Problems found while loading effects (§2.11): loading continues and the
/// faulty part is skipped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectIssues {
    /// Console errors.
    pub errors: Vec<String>,
    /// Console warnings.
    pub warnings: Vec<String>,
    /// "Safe errors" (logged once, e.g. an effect without targets, §2.3).
    pub safe_errors: Vec<String>,
}

impl EffectIssues {
    /// Appends another set.
    pub fn extend(&mut self, other: EffectIssues) {
        self.errors.extend(other.errors);
        self.warnings.extend(other.warnings);
        self.safe_errors.extend(other.safe_errors);
    }
}

/// How a delayed effect waits (§9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelayKind {
    /// A timer.
    Timer,
    /// Until a projectile reaches its user's cursor. Unsupported (decision
    /// D2): loaded with a warning and run as a timer.
    ReachCursor,
}

/// The delay of a delayed effect (§2.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Delay {
    /// Seconds.
    pub seconds: f32,
    /// Kind as written.
    pub kind: DelayKind,
}

/// One property effect: change the target property with this name (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyEffect {
    /// Lower-case property name.
    pub name: String,
    /// Value typed at load (§6.1).
    pub value: PropertyValue,
}

/// An affliction template (§2.6).
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionTemplate {
    /// Canonical affliction identifier.
    pub identifier: String,
    /// Strength (not clamped).
    pub strength: f32,
    /// Chance to apply.
    pub probability: f32,
    /// `multiplybymaxvitality`.
    pub multiply_by_max_vitality: bool,
    /// `dividebylimbcount`.
    pub divide_by_limb_count: bool,
    /// `penetration`.
    pub penetration: f32,
}

/// A `<ReduceAffliction>` entry (§2.6).
#[derive(Debug, Clone, PartialEq)]
pub struct ReduceAffliction {
    /// Affliction identifier or type, lower-case.
    pub key: String,
    /// Amount.
    pub amount: f32,
}

/// A `<RequiredAffliction>` (§4.12).
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredAffliction {
    /// Identifier or type, lower-case.
    pub key: String,
    /// Minimum strength.
    pub min_strength: f32,
}

/// Kind of a required-item rule (RelatedItem, §4.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelatedItemType {
    /// Always passes.
    None,
    /// The entity item's own inventory holds a match.
    Contained,
    /// The entity item's container matches.
    Container,
    /// The character has a match equipped.
    Equipped,
    /// The character's inventory holds a match.
    Picked,
    /// Missing or unknown type: always passes.
    Invalid,
}

/// A `<RequiredItem>` rule (§4.10).
#[derive(Debug, Clone, PartialEq)]
pub struct RequiredItem {
    /// Identifiers or tags, lower-case.
    pub identifiers: Vec<String>,
    /// Excluded identifiers or tags.
    pub excluded: Vec<String>,
    /// Rule type.
    pub kind: RelatedItemType,
    /// Inventory slot (−1 = any).
    pub target_slot: i32,
    /// Skip broken items (default true).
    pub exclude_broken: bool,
    /// Skip items at full condition.
    pub exclude_full_condition: bool,
    /// An empty inventory/slot passes.
    pub match_on_empty: bool,
    /// Requires emptiness.
    pub require_empty: bool,
    /// Variants of listed items match (default true).
    pub allow_variants: bool,
}

/// Where a spawned item goes (§2.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names are the data format's.
pub enum SpawnPosition {
    This,
    ThisInventory,
    SameInventory,
    ContainedInventory,
    Target,
}

/// How a spawned item is rotated (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names are the data format's.
pub enum SpawnRotation {
    None,
    This,
    Target,
    Limb,
    MainLimb,
    Collider,
    Random,
}

/// A `<SpawnItem>` entry (§2.7).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnItem {
    /// Prefab identifier (lower-case).
    pub identifier: String,
    /// Where.
    pub position: SpawnPosition,
    /// `spawnifinventoryfull`.
    pub spawn_if_inventory_full: bool,
    /// `spawnifnotininventory`.
    pub spawn_if_not_in_inventory: bool,
    /// `spawnifcantbecontained` (default true).
    pub spawn_if_cant_be_contained: bool,
    /// Launch impulse.
    pub impulse: f32,
    /// Condition fraction 0…1.
    pub condition: f32,
    /// `inheritcondition`.
    pub inherit_condition: bool,
    /// Rotation in degrees.
    pub rotation: f32,
    /// Minimum count.
    pub min_count: i32,
    /// Maximum count.
    pub max_count: i32,
    /// Probability.
    pub probability: f32,
    /// Position spread (px).
    pub spread: f32,
    /// Aim spread (degrees).
    pub aim_spread: f32,
    /// `equip`.
    pub equip: bool,
    /// Rotation rule.
    pub rotation_type: SpawnRotation,
    /// `inheriteventtags`.
    pub inherit_event_tags: bool,
}

/// A `<SpawnCharacter>` entry (§2.8).
#[derive(Debug, Clone, PartialEq)]
pub struct SpawnCharacter {
    /// Species identifier.
    pub species: String,
    /// Count.
    pub count: i32,
    /// `transferbuffs`.
    pub transfer_buffs: bool,
    /// `transferafflictions`.
    pub transfer_afflictions: bool,
    /// `transferinventory`.
    pub transfer_inventory: bool,
    /// `totalmaxcount`.
    pub total_max_count: i32,
    /// `stun`.
    pub stun: i32,
    /// `afflictiononspawn`.
    pub affliction_on_spawn: String,
    /// `afflictionstrength`.
    pub affliction_strength: i32,
    /// `transfercontrol`.
    pub transfer_control: bool,
    /// `removepreviouscharacter`.
    pub remove_previous_character: bool,
    /// `spread`.
    pub spread: f32,
    /// `offset`.
    pub offset: [f32; 2],
    /// `inheriteventtags`.
    pub inherit_event_tags: bool,
    /// `inheritteam`.
    pub inherit_team: bool,
    /// `forcefriendlywithgroup`.
    pub force_friendly_with_group: String,
}

/// `<Use>` children (§11.3): the count and the last child's attributes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UseItem {
    /// Number of `<Use>` children.
    pub count: u32,
    /// `itemcomponent`.
    pub item_component: String,
    /// `dependeditemcomponent`.
    pub depended_item_component: String,
    /// `getuserfromparentinventory`.
    pub get_user_from_parent_inventory: bool,
}

/// An `<AITrigger>` (§2.9).
#[derive(Debug, Clone, PartialEq)]
pub struct AiTrigger {
    /// AI state name.
    pub state: String,
    /// Seconds (0 = permanent).
    pub duration: f32,
    /// Probability.
    pub probability: f32,
    /// Minimum damage of the last hit.
    pub min_damage: f32,
    /// `allowtooverride`.
    pub allow_to_override: bool,
    /// `allowtobeoverridden`.
    pub allow_to_be_overridden: bool,
}

/// A `<GiveSkill>` (§11.6).
#[derive(Debug, Clone, PartialEq)]
pub struct GiveSkill {
    /// Skill identifier (`randomskill` = a random job skill).
    pub skill: String,
    /// Amount.
    pub amount: f32,
    /// `triggertalents`.
    pub trigger_talents: bool,
    /// `usedeltatime`.
    pub use_delta_time: bool,
    /// `proportional`.
    pub proportional: bool,
    /// `alwayshownotification`.
    pub always_show_notification: bool,
}

/// A `<TriggerAnimation>` (§11.6).
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerAnimation {
    /// Animation type.
    pub kind: String,
    /// Animation file.
    pub file: String,
    /// Priority.
    pub priority: f32,
    /// Species for which failures are reported.
    pub expected_species: Vec<String>,
}

/// A `<ForceSay>` (§11.6).
#[derive(Debug, Clone, PartialEq)]
pub struct ForceSay {
    /// Text identifier (fallback: the text itself).
    pub message: String,
    /// `sayinradio`.
    pub in_radio: bool,
    /// `evenifcantspeak`.
    pub even_if_cant_speak: bool,
}

/// A `<GiveTalentInfo>` (§11.6).
#[derive(Debug, Clone, PartialEq)]
pub struct GiveTalentInfo {
    /// Talent identifiers.
    pub talents: Vec<String>,
    /// Give one at random.
    pub give_random: bool,
}

/// A `<TriggerEvent>` (§11.8).
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerEvent {
    /// Event prefab identifier (empty with inline events only).
    pub identifier: String,
    /// Inline `<ScriptedEvent>` children.
    pub inline: Vec<Element>,
}

/// One loaded status effect.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusEffectDef {
    /// Line of the element (diagnostics).
    pub line: u32,
    /// When it runs.
    pub action: ActionType,
    /// Target types.
    pub targets: TargetFlags,
    /// Target identifier filter, lower-case.
    pub target_identifiers: Vec<String>,
    /// Limb filter.
    pub target_limbs: Vec<LimbType>,
    /// Inventory slot filter for Contained targets.
    pub target_slot: i32,
    /// Component filter as written.
    pub target_item_component: String,
    /// Client-only emitter retargeting.
    pub target_particle_emitter: String,
    /// Contained reaches nested contents.
    pub target_contained_recursively: bool,
    /// Nearby radius (px).
    pub range: f32,
    /// Position offset (px).
    pub offset: [f32; 2],
    /// Offset follows the item transform.
    pub offset_copies_entity_transform: bool,
    /// Random displacement bound (px).
    pub random_offset: f32,
    /// Duration (s); > 0 makes it a duration effect.
    pub duration: f32,
    /// Delay of a delayed effect.
    pub delay: Option<Delay>,
    /// Interval (s).
    pub interval: f32,
    /// Random first interval.
    pub randomize_initial_interval: bool,
    /// Total time budget (s).
    pub lifetime: f32,
    /// Runs once.
    pub one_shot: bool,
    /// Values per application instead of per second.
    pub disable_delta_time: bool,
    /// Assign instead of add.
    pub set_value: bool,
    /// Duration/delay entries stack.
    pub stackable: bool,
    /// Single-target re-application resets the entry.
    pub reset_duration_when_reapplied: bool,
    /// Re-check conditions for list entries every tick.
    pub check_conditional_always: bool,
    /// How the conditionals combine.
    pub conditional_comparison: LogicOp,
    /// Tags of this effect (`HasStatusTag`), lower-case.
    pub tags: Vec<String>,
    /// Target must be inside a hull.
    pub only_inside: bool,
    /// Target must be outside hulls.
    pub only_outside: bool,
    /// Nearby targets share the effect position's hull.
    pub only_shared_hull: bool,
    /// OnDamaged only when the attacker is a player.
    pub only_player_triggered: bool,
    /// Runs on broken items too.
    pub allow_when_broken: bool,
    /// OnDamaged filter.
    pub required_afflictions: Vec<RequiredAffliction>,
    /// Sever probability 0…1.
    pub sever_limbs_probability: f32,
    /// Has `<SeverLimb>` / `<BreakLimb>`.
    pub sever_limbs: bool,
    /// Max severings (−1 = no limit).
    pub sever_count: i32,
    /// Beheading allowed.
    pub allow_beheading: bool,
    /// `<HideLimb>` duration.
    pub hide_limb: Option<f32>,
    /// `multiplyafflictionsbymaxvitality`.
    pub multiply_afflictions_by_max_vitality: bool,
    /// `ignorefriendlyfirerestrictions`.
    pub ignore_friendly_fire_restrictions: bool,
    /// `cangivemedicalskill`.
    pub can_give_medical_skill: bool,
    /// `randomcondition` (min, max).
    pub random_condition: [f32; 2],
    /// Pick one spawn item entry at random.
    pub spawn_item_randomly: bool,
    /// Pick one spawn character entry at random.
    pub spawn_character_randomly: bool,
    /// Scripted event tags: targets, entity, user.
    pub event_tags: [String; 3],
    /// Recipes unlocked.
    pub unlock_recipes: Vec<String>,
    /// Override identifier.
    pub identifier: String,
    /// Loaded as `<StatusEffectOverride>`.
    pub is_override: bool,
    /// **[client]** sound on required-item failure.
    pub play_sound_on_required_item_failure: bool,
    /// **[client]** force sounds.
    pub force_play_sounds: bool,
    /// Property effects in attribute order.
    pub property_effects: Vec<PropertyEffect>,
    /// `<Explosion>` children (explosion definitions, owned by the attack
    /// spec).
    pub explosions: Vec<Element>,
    /// `<Fire size>` (0 = none).
    pub fire_size: f32,
    /// `<Use>` children.
    pub use_item: Option<UseItem>,
    /// `<Remove>` / `<RemoveItem>`.
    pub remove_items: bool,
    /// `<DropContainedItems>`.
    pub drop_contained_items: bool,
    /// `<DropItem>`.
    pub drop_items: bool,
    /// `<RemoveCharacter moveitemstocontainer>`.
    pub remove_character: Option<String>,
    /// Required items.
    pub required_items: Vec<RequiredItem>,
    /// Conditionals in document order.
    pub conditionals: Vec<Comparison>,
    /// Affliction templates.
    pub afflictions: Vec<AfflictionTemplate>,
    /// Reductions.
    pub reduce_afflictions: Vec<ReduceAffliction>,
    /// Item spawns.
    pub spawn_items: Vec<SpawnItem>,
    /// Character spawns.
    pub spawn_characters: Vec<SpawnCharacter>,
    /// `<AddTag>` tags.
    pub add_tags: Vec<String>,
    /// `<RemoveTag>` tags.
    pub remove_tags: Vec<String>,
    /// Scripted events to trigger.
    pub trigger_events: Vec<TriggerEvent>,
    /// Talents to give.
    pub give_talent_infos: Vec<GiveTalentInfo>,
    /// `<RefundTalents>` count.
    pub refund_talents: u32,
    /// AI triggers.
    pub ai_triggers: Vec<AiTrigger>,
    /// Talent trigger identifiers.
    pub talent_triggers: Vec<String>,
    /// Scripted event targets (event identifier, tag).
    pub event_targets: Vec<(String, String)>,
    /// Experience amounts.
    pub give_experience: Vec<i32>,
    /// Skill increases.
    pub give_skills: Vec<GiveSkill>,
    /// Temporary animations.
    pub trigger_animations: Vec<TriggerAnimation>,
    /// Forced speech.
    pub force_say: Vec<ForceSay>,
    /// `<LuaHook>` and `<Hook>` children: events for mods (`lua-mods.md`
    /// §4.1).
    pub mod_hooks: Vec<Arc<Element>>,
    /// **[client]** `<Sound>` children.
    pub sounds: Vec<Element>,
    /// **[client]** `<ParticleEmitter>` children.
    pub particle_emitters: Vec<Element>,
    /// `<SteamTimelineEvent>` children (ignored, decision D3).
    pub steam_timeline_events: u32,
}

impl StatusEffectDef {
    /// Whether the effect has a duration.
    pub fn has_duration(&self) -> bool {
        self.duration > 0.0
    }

    /// Whether one of its property effects lowers an item's condition
    /// (`status-effects.md` §4.2 step 6).
    pub fn lowers_condition(&self) -> bool {
        self.property_effects.iter().any(|p| {
            p.name == "condition"
                && p.value
                    .number()
                    .is_some_and(|v| if self.set_value { v <= 0.0 } else { v < 0.0 })
        }) || self.random_condition[0] < 0.0
            || self.random_condition[1] < 0.0
    }
}

/// Attribute names never classified as property effects (§2.4 step 1).
const SKIPPED: [&str; 18] = [
    "type",
    "target",
    "targettype",
    "targetnames",
    "targets",
    "targetidentifiers",
    "targettags",
    "severlimbs",
    "allowbeheading",
    "targetlimb",
    "delay",
    "interval",
    "allowedafflictions",
    "requiredafflictions",
    "conditionalcomparison",
    "comparison",
    "sound",
    "oneshot",
];

/// Names of the effect class's public fields in 1.15.40.0 (§2.4 step 5).
const PUBLIC_FIELDS: [&str; 29] = [
    "identifier",
    "isoverride",
    "targetslot",
    "propertyeffects",
    "durationlist",
    "checkconditionalalways",
    "stackable",
    "resetdurationwhenreapplied",
    "interval",
    "randomizeinitialinterval",
    "targetcontainedrecursively",
    "refundtalents",
    "givetalentinfos",
    "unlockrecipes",
    "firesize",
    "targetlimbs",
    "severlimbsprobability",
    "severlimbscount",
    "sourcebody",
    "onlyinside",
    "onlyoutside",
    "onlysamehull",
    "onlywhendamagedbyplayer",
    "allowwhenbroken",
    "attackmultiplier",
    "ignorefriendlyfirerestrictions",
    "reduceaffliction",
    "cangivemedicalskill",
    "duration",
];

/// Lenient attribute access (`xml-reading.md` §4).
struct A<'a>(&'a Element);

impl<'a> A<'a> {
    fn raw(&self, name: &str) -> Option<&'a str> {
        self.0.attr(name)
    }
    fn first(&self, names: &[&str]) -> Option<&'a str> {
        names.iter().find_map(|n| self.0.attr(n))
    }
    fn f32(&self, name: &str, default: f32) -> f32 {
        self.raw(name)
            .map_or(default, |v| values::parse_f32(v).unwrap_or(default))
    }
    fn i32(&self, name: &str, default: i32) -> i32 {
        self.raw(name)
            .map_or(default, |v| values::parse_i32(v).unwrap_or(default))
    }
    /// A present value that is not a bool reads as false.
    fn bool(&self, name: &str, default: bool) -> bool {
        self.raw(name)
            .map_or(default, |v| values::parse_bool(v).unwrap_or(false))
    }
    fn vec2(&self, name: &str) -> [f32; 2] {
        self.raw(name)
            .map_or([0.0; 2], |v| values::parse_vec2(v).unwrap_or([0.0; 2]))
    }
    fn string(&self, name: &str) -> &'a str {
        self.raw(name).unwrap_or("")
    }
    fn ids(&self, value: Option<&str>) -> Vec<String> {
        value
            .map(|v| values::identifier_list(v).map(str::to_lowercase).collect())
            .unwrap_or_default()
    }
}

fn related_type(text: &str) -> Option<RelatedItemType> {
    Some(match text.trim().to_ascii_lowercase().as_str() {
        "none" => RelatedItemType::None,
        "contained" => RelatedItemType::Contained,
        "container" => RelatedItemType::Container,
        "equipped" => RelatedItemType::Equipped,
        "picked" => RelatedItemType::Picked,
        "invalid" => RelatedItemType::Invalid,
        _ => return None,
    })
}

/// Reads a `<RequiredItem>` (RelatedItem, §4.10); `None` when it lists no
/// identifiers (error).
pub fn parse_required_item(el: &Element, issues: &mut EffectIssues) -> Option<RequiredItem> {
    let a = A(el);
    let identifiers = a.ids(a.first(&["items", "identifiers", "identifier", "item"]));
    if identifiers.is_empty() {
        issues.errors.push(format!(
            "a required item (line {}) lists no identifiers",
            el.line
        ));
        return None;
    }
    let kind = match a.raw("type") {
        Some(t) => related_type(t).unwrap_or_else(|| {
            issues.errors.push(format!(
                "unknown required item type \"{t}\" (line {})",
                el.line
            ));
            RelatedItemType::Invalid
        }),
        None => {
            issues.errors.push(format!(
                "a required item (line {}) has no type; it always passes",
                el.line
            ));
            RelatedItemType::Invalid
        }
    };
    Some(RequiredItem {
        identifiers,
        excluded: a.ids(a.first(&["excludeditems", "excludedidentifiers"])),
        kind,
        target_slot: a.i32("targetslot", -1),
        exclude_broken: a.bool("excludebroken", true),
        exclude_full_condition: a.bool("excludefullcondition", false),
        match_on_empty: a.bool("matchonempty", false),
        require_empty: a.bool("requireempty", false),
        allow_variants: a.bool("allowvariants", true),
    })
}

fn spawn_position(text: &str) -> Option<SpawnPosition> {
    Some(match text.trim().to_ascii_lowercase().as_str() {
        "this" => SpawnPosition::This,
        "thisinventory" => SpawnPosition::ThisInventory,
        "sameinventory" => SpawnPosition::SameInventory,
        "containedinventory" => SpawnPosition::ContainedInventory,
        "target" => SpawnPosition::Target,
        _ => return None,
    })
}

fn spawn_rotation(text: &str) -> Option<SpawnRotation> {
    Some(match text.trim().to_ascii_lowercase().as_str() {
        "none" => SpawnRotation::None,
        "this" | "fixed" => SpawnRotation::This,
        "target" => SpawnRotation::Target,
        "limb" => SpawnRotation::Limb,
        "mainlimb" => SpawnRotation::MainLimb,
        "collider" => SpawnRotation::Collider,
        "random" => SpawnRotation::Random,
        _ => return None,
    })
}

fn parse_spawn_item(
    el: &Element,
    ctx: &dyn EffectLoadContext,
    issues: &mut EffectIssues,
) -> Option<SpawnItem> {
    let a = A(el);
    let identifier = match a.first(&["identifier", "identifiers"]).map(str::trim) {
        Some(id) if !id.is_empty() => {
            if !ctx.item_prefab(id) {
                issues.errors.push(format!(
                    "spawn item (line {}): unknown item prefab \"{id}\"",
                    el.line
                ));
                return None;
            }
            id.to_lowercase()
        }
        _ => match a.raw("name") {
            Some(name) => {
                issues.errors.push(format!(
                    "spawn item (line {}): use identifiers instead of names",
                    el.line
                ));
                ctx.item_by_name_or_tag(name.trim())?
            }
            None => {
                issues
                    .errors
                    .push(format!("spawn item (line {}) has no identifier", el.line));
                return None;
            }
        },
    };
    let count = a.i32("count", 1);
    let min_count = a.i32("mincount", count);
    let max_count = a.i32("maxcount", count);
    if min_count > max_count {
        // Decision D1: the spawn aborts the application at run time; the
        // load reports it too.
        issues.warnings.push(format!(
            "spawn item \"{identifier}\" (line {}): mincount {min_count} > maxcount {max_count}",
            el.line
        ));
    }
    let rotation = a.f32("rotation", 0.0);
    let position = match a.raw("spawnposition") {
        Some(t) => spawn_position(t).unwrap_or_else(|| {
            issues.errors.push(format!(
                "spawn item (line {}): unknown spawn position \"{t}\"",
                el.line
            ));
            SpawnPosition::This
        }),
        None => SpawnPosition::This,
    };
    let default_rotation = if rotation != 0.0 {
        SpawnRotation::This
    } else {
        SpawnRotation::Target
    };
    let rotation_type = match a.raw("rotationtype") {
        Some(t) => spawn_rotation(t).unwrap_or_else(|| {
            issues.errors.push(format!(
                "spawn item (line {}): unknown rotation type \"{t}\"",
                el.line
            ));
            default_rotation
        }),
        None => default_rotation,
    };
    Some(SpawnItem {
        identifier,
        position,
        spawn_if_inventory_full: a.bool("spawnifinventoryfull", false),
        spawn_if_not_in_inventory: a.bool("spawnifnotininventory", false),
        spawn_if_cant_be_contained: a.bool("spawnifcantbecontained", true),
        impulse: first_f32(el, &["impulse", "launchimpulse", "speed"], 0.0),
        condition: a.f32("condition", 1.0).clamp(0.0, 1.0),
        inherit_condition: a.bool("inheritcondition", false),
        rotation,
        min_count,
        max_count,
        probability: a.f32("probability", 1.0),
        spread: a.f32("spread", 0.0),
        aim_spread: a.f32("aimspread", 0.0),
        equip: a.bool("equip", false),
        rotation_type,
        inherit_event_tags: a.bool("inheriteventtags", false),
    })
}

fn parse_spawn_character(el: &Element, issues: &mut EffectIssues) -> Option<SpawnCharacter> {
    let a = A(el);
    let species = a.string("speciesname").trim();
    if species.is_empty() {
        issues.errors.push(format!(
            "spawn character (line {}) has no species name",
            el.line
        ));
        return None;
    }
    Some(SpawnCharacter {
        species: species.to_owned(),
        count: a.i32("count", 1),
        transfer_buffs: a.bool("transferbuffs", false),
        transfer_afflictions: a.bool("transferafflictions", false),
        transfer_inventory: a.bool("transferinventory", false),
        total_max_count: a.i32("totalmaxcount", 0),
        stun: a.i32("stun", 0),
        affliction_on_spawn: a.string("afflictiononspawn").to_owned(),
        affliction_strength: a.i32("afflictionstrength", 1),
        transfer_control: a.bool("transfercontrol", false),
        remove_previous_character: a.bool("removepreviouscharacter", false),
        spread: a.f32("spread", 0.0),
        offset: a.vec2("offset"),
        inherit_event_tags: a.bool("inheriteventtags", false),
        inherit_team: a.bool("inheritteam", false),
        force_friendly_with_group: a.string("forcefriendlywithgroup").to_owned(),
    })
}

fn parse_affliction(
    el: &Element,
    ctx: &dyn EffectLoadContext,
    issues: &mut EffectIssues,
) -> Option<AfflictionTemplate> {
    let a = A(el);
    let identifier = match a.raw("identifier") {
        Some(id) => match ctx.affliction(id.trim()) {
            Some(c) => c,
            None => {
                issues.errors.push(format!(
                    "affliction (line {}): unknown affliction \"{}\"",
                    el.line,
                    id.trim()
                ));
                return None;
            }
        },
        None => {
            let name = a.string("name");
            issues.errors.push(format!(
                "affliction (line {}): use identifiers instead of names",
                el.line
            ));
            ctx.affliction_by_name(name.trim())?
        }
    };
    let strength = first_f32(el, &["amount", "strength"], 1.0);
    Some(AfflictionTemplate {
        identifier,
        strength,
        probability: a.f32("probability", 1.0),
        multiply_by_max_vitality: a.bool("multiplybymaxvitality", false),
        divide_by_limb_count: a.bool("dividebylimbcount", false),
        penetration: a.f32("penetration", 0.0),
    })
}

fn parse_reduction(
    el: &Element,
    ctx: &dyn EffectLoadContext,
    issues: &mut EffectIssues,
) -> Option<ReduceAffliction> {
    let a = A(el);
    let amount = first_f32(el, &["amount", "strength", "reduceamount"], 1.0);
    let key = match a.first(&["identifier", "type"]) {
        Some(k) => {
            let k = k.trim().to_lowercase();
            if !ctx.affliction_key_known(&k) {
                issues.errors.push(format!(
                    "reduce affliction (line {}): no affliction has the identifier or type \"{k}\"",
                    el.line
                ));
                return None;
            }
            k
        }
        None => {
            issues.errors.push(format!(
                "reduce affliction (line {}): use identifiers instead of names",
                el.line
            ));
            a.string("name").trim().to_lowercase()
        }
    };
    Some(ReduceAffliction { key, amount })
}

/// Loads one `<StatusEffect>` element (`is_override` false) or one
/// `<StatusEffectOverride>` (`is_override` true).
pub fn parse_status_effect(
    el: &Element,
    ctx: &dyn EffectLoadContext,
    is_override: bool,
) -> (StatusEffectDef, EffectIssues) {
    let mut issues = EffectIssues::default();
    let a = A(el);
    let line = el.line;
    // Type.
    let action = if is_override {
        if a.raw("type").is_some() {
            issues.warnings.push(format!(
                "status effect override (line {line}): the type of an override is ignored"
            ));
        }
        ActionType::Undefined
    } else {
        match a.raw("type") {
            Some(t) => ActionType::parse(t).unwrap_or_else(|| {
                issues
                    .errors
                    .push(format!("status effect (line {line}): unknown type \"{t}\""));
                ActionType::OnActive
            }),
            None => ActionType::OnActive,
        }
    };
    // Targets.
    let mut targets = TargetFlags::NONE;
    if is_override {
        targets = TargetFlags::UNDEFINED;
    } else {
        if let Some(list) = a.first(&["target", "targettype"]) {
            for name in values::identifier_list(list) {
                match TargetFlags::parse_one(name) {
                    Some(f) => targets = targets.with(f),
                    None => issues.errors.push(format!(
                        "status effect (line {line}): unknown target type \"{name}\""
                    )),
                }
            }
        }
        if targets.is_empty() {
            issues.safe_errors.push(format!(
                "status effect (line {line}) has no target types; it reaches nothing"
            ));
        }
    }
    let target_identifiers =
        a.ids(a.first(&["targetnames", "targets", "targetidentifiers", "targettags"]));
    let target_limbs: Vec<LimbType> = a
        .first(&["targetlimb", "targetlimbs"])
        .map(|v| {
            values::identifier_list(v)
                .filter_map(LimbType::parse)
                .collect()
        })
        .unwrap_or_default();
    let duration = a.f32("duration", 0.0);
    let set_value = a.bool("setvalue", false);
    // Delay (§2.2).
    let delay = if a.raw("delay").is_some() || a.raw("delaytype").is_some() {
        let kind = match a.raw("delaytype") {
            None => DelayKind::Timer,
            Some(t) if t.trim().eq_ignore_ascii_case("timer") => DelayKind::Timer,
            Some(t) if t.trim().eq_ignore_ascii_case("reachcursor") => {
                // Decision D2: unsupported, like the original; logged.
                issues.warnings.push(format!(
                    "status effect (line {line}): delay type ReachCursor is not supported; it runs as a timer"
                ));
                DelayKind::ReachCursor
            }
            Some(t) => {
                issues.errors.push(format!(
                    "status effect (line {line}): unknown delay type \"{t}\""
                ));
                DelayKind::Timer
            }
        };
        Some(Delay {
            seconds: a.f32("delay", 1.0),
            kind,
        })
    } else {
        None
    };
    let tags: Vec<String> = a.ids(a.first(&["statuseffecttags", "tags"]));
    if a.raw("sound").is_some() {
        issues.errors.push(format!(
            "status effect (line {line}): sounds must be child elements, not an attribute"
        ));
    }
    // §2.4 classification.
    let nearby = targets.nearby();
    let mut property_effects = Vec::new();
    for (name, value) in &el.attributes {
        let lower = name.to_ascii_lowercase();
        if SKIPPED.contains(&lower.as_str()) {
            continue;
        }
        let name = match lower.as_str() {
            "range" if !is_override && nearby => continue,
            "tags" => {
                if duration <= 0.0 || set_value {
                    if targets.any(TargetFlags::USE_TARGET) {
                        issues.warnings.push(format!(
                            "status effect (line {line}): \"tags\" sets the use target's tags; use statuseffecttags for the effect's own tags"
                        ));
                    }
                    "tags".to_owned()
                } else {
                    continue;
                }
            }
            "settags" => "tags".to_owned(),
            n if PUBLIC_FIELDS.contains(&n) => continue,
            _ => lower,
        };
        property_effects.push(PropertyEffect {
            name,
            value: PropertyValue::parse(value),
        });
    }
    let mut def = StatusEffectDef {
        line,
        action,
        targets,
        target_identifiers,
        target_limbs,
        target_slot: a.i32("targetslot", -1),
        target_item_component: a.string("targetitemcomponent").to_owned(),
        target_particle_emitter: a.string("targetparticleemitter").to_owned(),
        target_contained_recursively: a.bool("targetcontainedrecursively", false),
        range: a.f32("range", 0.0),
        offset: a.vec2("offset"),
        offset_copies_entity_transform: a.bool("offsetcopiesentitytransform", false),
        random_offset: a.f32("randomoffset", 0.0),
        duration,
        delay,
        interval: a.f32("interval", 0.0),
        randomize_initial_interval: a.bool("randomizeinitialinterval", false),
        lifetime: a.f32("lifetime", 0.0),
        one_shot: a.bool("oneshot", false),
        disable_delta_time: a.bool("disabledeltatime", false),
        set_value,
        stackable: a.bool("stackable", true),
        reset_duration_when_reapplied: a.bool("resetdurationwhenreapplied", true),
        check_conditional_always: a.bool("checkconditionalalways", false),
        conditional_comparison: a
            .first(&["conditionalcomparison", "comparison"])
            .map_or(LogicOp::Or, |v| LogicOp::parse(v, LogicOp::Or)),
        tags,
        only_inside: a.bool("onlyinside", false),
        only_outside: a.bool("onlyoutside", false),
        only_shared_hull: a.bool("onlysharedhull", false),
        only_player_triggered: ["onlyplayertriggered", "onlywhendamagedbyplayer"]
            .into_iter()
            .find(|n| el.attr(n).is_some())
            .is_some_and(|n| a.bool(n, false)),
        allow_when_broken: a.bool("allowwhenbroken", false),
        required_afflictions: a
            .ids(a.first(&["requiredafflictions", "allowedafflictions"]))
            .into_iter()
            .map(|key| RequiredAffliction {
                key,
                min_strength: 0.0,
            })
            .collect(),
        sever_limbs_probability: 0.0,
        sever_limbs: false,
        sever_count: -1,
        allow_beheading: a.bool("allowbeheading", true),
        hide_limb: None,
        multiply_afflictions_by_max_vitality: a.bool("multiplyafflictionsbymaxvitality", false),
        ignore_friendly_fire_restrictions: a.bool("ignorefriendlyfirerestrictions", false),
        can_give_medical_skill: a.bool("cangivemedicalskill", true),
        random_condition: a.vec2("randomcondition"),
        spawn_item_randomly: a.bool("spawnitemrandomly", false),
        spawn_character_randomly: a.bool("spawncharacterrandomly", false),
        event_tags: [
            non_empty_or(a.string("eventtargettag"), "statuseffecttarget"),
            non_empty_or(a.string("evententitytag"), "statuseffectentity"),
            non_empty_or(a.string("eventusertag"), "statuseffectuser"),
        ],
        unlock_recipes: a.ids(a.first(&["unlockrecipes", "unlockrecipe"])),
        identifier: a.string("identifier").trim().to_lowercase(),
        is_override,
        play_sound_on_required_item_failure: a.bool("playsoundonrequireditemfailure", false),
        force_play_sounds: a.bool("forceplaysounds", false),
        property_effects,
        explosions: Vec::new(),
        fire_size: 0.0,
        use_item: None,
        remove_items: false,
        drop_contained_items: false,
        drop_items: false,
        remove_character: None,
        required_items: Vec::new(),
        conditionals: Vec::new(),
        afflictions: Vec::new(),
        reduce_afflictions: Vec::new(),
        spawn_items: Vec::new(),
        spawn_characters: Vec::new(),
        add_tags: Vec::new(),
        remove_tags: Vec::new(),
        trigger_events: Vec::new(),
        give_talent_infos: Vec::new(),
        refund_talents: 0,
        ai_triggers: Vec::new(),
        talent_triggers: Vec::new(),
        event_targets: Vec::new(),
        give_experience: Vec::new(),
        give_skills: Vec::new(),
        trigger_animations: Vec::new(),
        force_say: Vec::new(),
        sounds: Vec::new(),
        mod_hooks: Vec::new(),
        particle_emitters: Vec::new(),
        steam_timeline_events: 0,
    };
    if is_override && def.identifier.is_empty() {
        issues.errors.push(format!(
            "status effect override (line {line}) has no identifier; it is ignored"
        ));
    }
    let explicit_beheading = el.attr("allowbeheading").map(|_| def.allow_beheading);
    let mut child_beheading: Option<bool> = None;
    for child in &el.children {
        let c = A(child);
        match child.name.to_ascii_lowercase().as_str() {
            "explosion" => def.explosions.push(child.clone()),
            "fire" => def.fire_size = c.f32("size", 10.0),
            "use" | "useitem" => {
                let u = def.use_item.get_or_insert_with(UseItem::default);
                u.count += 1;
                u.item_component = c.string("itemcomponent").to_owned();
                u.depended_item_component = c.string("dependeditemcomponent").to_owned();
                u.get_user_from_parent_inventory = c.bool("getuserfromparentinventory", false);
            }
            "remove" | "removeitem" => def.remove_items = true,
            "dropcontaineditems" => def.drop_contained_items = true,
            "dropitem" => def.drop_items = true,
            "removecharacter" => {
                def.remove_character = Some(c.string("moveitemstocontainer").trim().to_owned());
            }
            "severlimb" | "breaklimb" => {
                def.sever_limbs = true;
                def.sever_count = c.i32("count", -1);
                if child.attr("allowbeheading").is_some() {
                    child_beheading = Some(c.bool("allowbeheading", true));
                }
            }
            "hidelimb" => def.hide_limb = Some(c.f32("duration", 0.0)),
            "requireditem" | "requireditems" => {
                if let Some(r) = parse_required_item(child, &mut issues) {
                    def.required_items.push(r);
                }
            }
            "requiredaffliction" | "requiredafflictions" => {
                let min = c.f32("minstrength", 0.0);
                for key in c.ids(c.first(&["identifier", "type"])) {
                    def.required_afflictions.push(RequiredAffliction {
                        key,
                        min_strength: min,
                    });
                }
            }
            "conditional" => {
                let mut errs = Vec::new();
                def.conditionals.extend(parse_conditional(child, &mut errs));
                issues.errors.extend(errs);
            }
            "affliction" => {
                if let Some(t) = parse_affliction(child, ctx, &mut issues) {
                    def.afflictions.push(t);
                }
            }
            "reduceaffliction" => {
                if let Some(r) = parse_reduction(child, ctx, &mut issues) {
                    def.reduce_afflictions.push(r);
                }
            }
            "spawnitem" => {
                if let Some(s) = parse_spawn_item(child, ctx, &mut issues) {
                    def.spawn_items.push(s);
                }
            }
            "spawncharacter" => {
                if let Some(s) = parse_spawn_character(child, &mut issues) {
                    def.spawn_characters.push(s);
                }
            }
            "addtag" => {
                let t = c.string("tag").trim();
                if !t.is_empty() {
                    def.add_tags.push(t.to_lowercase());
                }
            }
            "removetag" => {
                let t = c.string("tag").trim();
                if !t.is_empty() {
                    def.remove_tags.push(t.to_lowercase());
                }
            }
            "triggerevent" => def.trigger_events.push(TriggerEvent {
                identifier: c.string("identifier").trim().to_lowercase(),
                inline: child
                    .children
                    .iter()
                    .filter(|e| e.is("scriptedevent"))
                    .cloned()
                    .collect(),
            }),
            "givetalentinfo" => {
                let talents = c.ids(c.raw("talentidentifiers"));
                if !talents.is_empty() {
                    def.give_talent_infos.push(GiveTalentInfo {
                        talents,
                        give_random: c.bool("giverandom", false),
                    });
                }
            }
            "refundtalents" => def.refund_talents += 1,
            "aitrigger" => def.ai_triggers.push(AiTrigger {
                state: non_empty_or(c.string("state"), "Idle"),
                duration: c.f32("duration", 0.0),
                probability: c.f32("probability", 1.0),
                min_damage: c.f32("mindamage", 0.0),
                allow_to_override: c.bool("allowtooverride", true),
                allow_to_be_overridden: c.bool("allowtobeoverridden", true),
            }),
            "talenttrigger" => def
                .talent_triggers
                .push(c.string("effectidentifier").trim().to_lowercase()),
            "eventtarget" => def.event_targets.push((
                c.string("eventidentifier").trim().to_lowercase(),
                c.string("tag").trim().to_lowercase(),
            )),
            "giveexperience" => def.give_experience.push(c.i32("amount", 0)),
            "giveskill" => def.give_skills.push(GiveSkill {
                skill: c.string("skillidentifier").trim().to_lowercase(),
                amount: c.f32("amount", 0.0),
                trigger_talents: c.bool("triggertalents", true),
                use_delta_time: c.bool("usedeltatime", false),
                proportional: c.bool("proportional", false),
                always_show_notification: c.bool("alwayshownotification", false),
            }),
            "triggeranimation" => def.trigger_animations.push(TriggerAnimation {
                kind: c.string("type").trim().to_owned(),
                file: c
                    .first(&["filename", "file", "path"])
                    .unwrap_or("")
                    .trim()
                    .to_owned(),
                priority: c.f32("priority", 0.0),
                expected_species: c.ids(c.raw("expectedspecies")),
            }),
            "forcesay" => def.force_say.push(ForceSay {
                message: c.string("message").to_owned(),
                in_radio: c.bool("sayinradio", false),
                even_if_cant_speak: c.bool("evenifcantspeak", false),
            }),
            "luahook" | "hook" => def.mod_hooks.push(Arc::new(child.clone())),
            "sound" => def.sounds.push(child.clone()),
            "particleemitter" => def.particle_emitters.push(child.clone()),
            "steamtimelineevent" => {
                for attr in ["title", "description", "icon"] {
                    if c.string(attr).trim().is_empty() {
                        issues.errors.push(format!(
                            "steam timeline event (line {}) has no {attr}",
                            child.line
                        ));
                    }
                }
                // Decision D3: ignored until a Steam layer exists.
                def.steam_timeline_events += 1;
            }
            // Anything else is offered to plugins in the original and
            // otherwise ignored silently.
            _ => {}
        }
    }
    if let (Some(e), Some(ch)) = (explicit_beheading, child_beheading)
        && e != ch
    {
        issues.errors.push(format!(
            "status effect (line {line}): conflicting allowbeheading values; the child's wins"
        ));
    }
    if let Some(ch) = child_beheading {
        def.allow_beheading = ch;
    }
    let sever_default = if def.sever_limbs { 1.0 } else { 0.0 };
    def.sever_limbs_probability = ["severlimbs", "severlimbsprobability"]
        .into_iter()
        .find(|n| el.attr(n).is_some())
        .map_or(sever_default, |n| a.f32(n, sever_default))
        .clamp(0.0, 1.0);
    (def, issues)
}

/// The float of the first present attribute among `names`.
fn first_f32(el: &Element, names: &[&str], default: f32) -> f32 {
    names
        .iter()
        .find(|n| el.attr(n).is_some())
        .map_or(default, |n| A(el).f32(n, default))
}

fn non_empty_or(value: &str, default: &str) -> String {
    let v = value.trim();
    if v.is_empty() {
        default.to_owned()
    } else {
        v.to_owned()
    }
}
