// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a talent does, read from its element: ability groups with their
//! triggers, conditions and abilities, recipes and store items.
//! Rules: docs/specs/talents/03-abilities.md §1–§4,
//! docs/specs/talents/04-catalogue.md.
//!
//! A program is read once and shared; what an instance remembers lives in
//! the simulation. The errors are kept with it, because the original
//! reports them whenever a character gets the talent (§1.3).

use std::sync::Arc;

use abyssal_xml::{Element, values};

use super::stats::{AbilityFlag, ItemStat, StatType};
use crate::characters::LimbType;
use crate::characters::read::XmlEnum;
use crate::status_effects::{
    Comparison, EffectIssues, EffectLoadContext, StatusEffectDef, nearly_equal, parse_conditional,
    parse_status_effect,
};

macro_rules! triggers {
    ($($(#[$m:meta])* $v:ident),* $(,)?) => {
        /// What makes a talent act (§5), in the original's order.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        #[allow(missing_docs)]
        pub enum Trigger { $($(#[$m])* $v),* }

        impl Trigger {
            /// Every trigger.
            pub const ALL: &'static [Self] = &[$(Self::$v),*];

            /// The name in the data.
            pub fn name(self) -> &'static str {
                match self { $(Self::$v => stringify!($v)),* }
            }
        }
    };
}

triggers! {
    /// Never fires.
    Undefined,
    /// Acts when the talent is given to a body.
    None,
    OnAttack, OnAttackResult, OnAttacked, OnAttackedResult, OnGainSkillPoint,
    OnAllyGainSkillPoint, OnRepairComplete, OnItemFabricationSkillGain, OnItemFabricatedAmount,
    OnItemFabricatedIngredients, OnAllyItemFabricatedAmount, OnOpenItemContainer,
    OnUseRangedWeapon, OnReduceAffliction, OnAddDamageAffliction, OnRagdoll, OnRoundEnd,
    OnLootCharacter, OnAnyMissionCompleted, OnAllMissionsCompleted, OnGiveOrder,
    OnCrewKillCharacter, OnKillCharacter, OnDieToCharacter, OnAllyGainMissionExperience,
    OnGainMissionExperience, OnGainMissionMoney, OnCrewGainMissionReputation,
    OnLocationDiscovered, OnItemDeconstructed, OnItemDeconstructedByAlly,
    OnItemDeconstructedMaterial, OnItemDeconstructedInventory, OnStopTinkering, OnItemPicked,
    OnItemSelected, OnGeneticMaterialCombinedOrRefined, OnCrewGeneticMaterialCombinedOrRefined,
    AfterSubmarineAttacked, OnApplyTreatment, OnStatusEffectIdentifier, OnRepairedOutsideLeak,
    OnLocationVisited,
}

impl Trigger {
    /// The trigger's bit in a set of triggers.
    pub fn bit(self) -> u64 {
        1 << self as u8
    }

    /// A name of the data (letter case ignored).
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|t| t.name().eq_ignore_ascii_case(name))
    }
}

/// Which characters a condition means (§4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetType {
    /// Anybody.
    Any,
    /// Not friendly to the talent's owner.
    Enemy,
    /// Friendly.
    Ally,
    /// Not the owner.
    NotSelf,
    /// Alive.
    Alive,
    /// Neither a human nor a pet.
    Monster,
    /// In a submarine of the owner's team.
    InFriendlySubmarine,
}

/// The weapon kinds of an attack (C.2), as bits.
pub mod weapon {
    /// A melee weapon.
    pub const MELEE: u8 = 1;
    /// A projectile.
    pub const RANGED: u8 = 2;
    /// A projectile of a hand weapon.
    pub const HANDHELD_RANGED: u8 = 4;
    /// A projectile of a turret.
    pub const TURRET: u8 = 8;
    /// No item at all.
    pub const NO_WEAPON: u8 = 16;
}

/// Where a permanent stat's `[placeholder]` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placeholder {
    /// Nothing is replaced.
    #[default]
    None,
    /// The current location's name identifier.
    LocationName,
    /// The current location's number.
    LocationIndex,
}

/// Which item prefabs a condition means (C.11).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemFilter {
    /// Prefab identifiers.
    pub identifiers: Vec<String>,
    /// Tags; one is enough.
    pub tags: Vec<String>,
    /// Category flags, all needed (0 = any).
    pub category: u32,
}

impl ItemFilter {
    /// Whether a prefab passes.
    pub fn matches(&self, identifier: &str, tags: &[String], categories: u32) -> bool {
        let any = |list: &[String], x: &str| list.iter().any(|i| i.eq_ignore_ascii_case(x));
        categories & self.category == self.category
            && (self.identifiers.is_empty() || any(&self.identifiers, identifier))
            && (self.tags.is_empty() || tags.iter().any(|t| any(&self.tags, t)))
    }
}

/// The part a character condition's subclass tests (C.4–C.6, C.29, C.39).
#[derive(Debug, Clone, PartialEq)]
pub enum CharacterTest {
    /// Nothing more.
    Any,
    /// Not marked as looted with an identifier.
    NotLooted(String),
    /// Unconscious.
    Unconscious,
    /// A permanent stat has at least a value.
    PermanentStat {
        /// Stat type.
        stat: StatType,
        /// Identifier.
        identifier: String,
        /// Least value.
        min: f32,
        /// Placeholder rule.
        placeholder: Placeholder,
    },
    /// Nobody in the crew has a lower level.
    LowestLevel,
}

/// A condition's test (catalogue part C).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub enum ConditionKind {
    Affliction {
        ids: Vec<String>,
    },
    AttackData {
        item: String,
        tags: Vec<String>,
        weapons: u8,
        ignore_harmless: bool,
        ignore_own: bool,
    },
    AttackResult {
        targets: Vec<TargetType>,
        afflictions: Vec<String>,
    },
    Character {
        targets: Vec<TargetType>,
        conditionals: Vec<Comparison>,
        ability_target: bool,
        test: CharacterTest,
    },
    EvasiveManeuvers,
    GeneHarvester,
    /// The submarine type as written, `None` = not given.
    InSubmarine(Option<String>),
    /// `Some(true)` melee, `Some(false)` ranged.
    IsAiming {
        melee: Option<bool>,
        hitting_counts: bool,
    },
    Item(ItemFilter),
    ItemIsStatic,
    Location {
        has_outpost: Option<bool>,
        types: Vec<String>,
        positive_reputation: bool,
    },
    Mission {
        types: Vec<String>,
        affiliated: bool,
    },
    ReduceAffliction {
        types: Vec<String>,
        identifier: String,
    },
    Skill(String),
    StatusEffectIdentifier(String),
    AboveVitality(f32),
    AlliesAboveVitality(f32),
    AllyHasTalent(String),
    AllyNearby {
        distance: f32,
        wanted: bool,
    },
    Coauthor(String),
    CrewMemberUnconscious,
    Crouched,
    HasAffliction {
        id: String,
        min: f32,
    },
    HasDifferentJobs(i32),
    HasItem {
        tags: Vec<String>,
        all: bool,
    },
    LevelEquals(i32),
    LevelAtLeast(i32),
    LevelAtMost(i32),
    HasSkill {
        skill: String,
        min: f32,
    },
    HasStatusTag(String),
    HasTalent(String),
    HasVelocity(f32),
    HoldingItem(Vec<String>),
    InFriendlySubmarine,
    InHull,
    InWater,
    LevelsBehindHighest(i32),
    NearbyCharacterCount {
        distance: f32,
        count: i32,
        targets: Vec<TargetType>,
    },
    NoCrewDied {
        assistants_dont_count: bool,
    },
    OnMission,
    Ragdolled,
    Running,
    ServerRandom(f32),
    ShipFlooded(f32),
}

impl ConditionKind {
    /// Needs an ability object (§4.1). Those that fall back to the talent's
    /// owner do not.
    pub fn needs_object(&self) -> bool {
        matches!(
            self,
            Self::Affliction { .. }
                | Self::AttackData { .. }
                | Self::AttackResult { .. }
                | Self::EvasiveManeuvers
                | Self::GeneHarvester
                | Self::Item(_)
                | Self::ItemIsStatic
                | Self::Location { .. }
                | Self::Mission { .. }
                | Self::ReduceAffliction { .. }
                | Self::Skill(_)
                | Self::StatusEffectIdentifier(_)
        )
    }
}

/// One condition.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// `invert`.
    pub invert: bool,
    /// The test.
    pub kind: ConditionKind,
}

/// The status effects of an ability and whom they reach (A.1).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct Effects {
    pub list: Vec<Arc<StatusEffectDef>>,
    pub to_self: bool,
    pub to_selected: bool,
    pub nearby_self: bool,
    pub nearby_allies: bool,
    pub nearby_enemies: bool,
    pub set_user: bool,
}

/// Which characters get the status effects of an ability (A.1–A.8, A.51).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub enum Reach {
    /// The object's character, the selected one or the owner.
    Target,
    Allies {
        allow_self: bool,
        max_distance: f32,
        same_room: bool,
        jobs: Vec<String>,
    },
    Apprenticeship {
        invert: bool,
    },
    Attacker,
    LastOrdered,
    NearestAlly {
        max_distance: f32,
    },
    RandomAlly {
        max_distance: f32,
        any_sub: bool,
        allow_self: bool,
    },
    NonHumans {
        max_distance: f32,
    },
    TandemFire {
        max_distance: f32,
        tag: String,
    },
}

/// An affliction an attack gets from a talent (A.26).
#[derive(Debug, Clone, PartialEq)]
pub struct AddedAffliction {
    /// Identifier, lower case.
    pub identifier: String,
    /// Strength.
    pub strength: f32,
    /// Probability.
    pub probability: f32,
}

/// A permanent stat change (A.17).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct PermanentStat {
    pub identifier: String,
    pub stat: StatType,
    pub value: f32,
    pub max: f32,
    pub allies: bool,
    pub remove_on_death: bool,
    pub on_unlock: bool,
    pub set: bool,
    pub placeholder: Placeholder,
    pub ability_target: bool,
}

/// An item stat (A.14, A.15).
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct GivenItemStat {
    pub stat: ItemStat,
    pub value: f32,
    pub stackable: bool,
    pub save: bool,
}

/// What an ability does (catalogue part A).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub enum AbilityKind {
    ApplyStatusEffects(Effects, Reach),
    ApplyForce {
        force: f32,
        max_velocity: f32,
        affliction: String,
        limbs: Vec<LimbType>,
    },
    GainSimultaneousSkill {
        skill: String,
        ignore_ability_gain: bool,
        allies: bool,
    },
    GiveAffliction {
        id: String,
        strength: f32,
        by_skill: String,
        set: bool,
    },
    GiveExperience {
        amount: i32,
        level: i32,
    },
    GiveFlag(AbilityFlag),
    GiveItemStat(GivenItemStat),
    GiveItemStatToTags(GivenItemStat, Vec<String>),
    GiveMoney {
        amount: i32,
        scaling_stat: String,
    },
    GivePermanentStat(PermanentStat),
    GiveReputation {
        faction: String,
        amount: f32,
    },
    GiveResistance {
        id: String,
        multiplier: f32,
    },
    GiveStat {
        stat: StatType,
        value: f32,
    },
    GiveTalentPoints {
        amount: i32,
        allies: bool,
    },
    IncreaseSkill {
        skill: String,
        increase: f32,
    },
    MarkAsLooted(String),
    ModifyAffliction {
        ids: Vec<String>,
        replace_with: String,
        added: f32,
    },
    ModifyAttackData {
        afflictions: Vec<AddedAffliction>,
        multiplier: f32,
        penetration: f32,
        implode: bool,
    },
    ModifyFlag(AbilityFlag),
    ModifyResistance {
        id: String,
        multiplier: f32,
    },
    ModifyStat {
        stat: StatType,
        value: f32,
    },
    ModifyStatToFlooding {
        stat: StatType,
        max: f32,
    },
    ModifyStatToLevel {
        stat: StatType,
        per_level: f32,
        max_level: i32,
    },
    ModifyStatToSkill {
        stat: StatType,
        max: f32,
        skill: String,
    },
    ModifyValue {
        added: f32,
        multiply: f32,
    },
    PutItem {
        item: String,
        amount: i32,
    },
    ReduceAffliction {
        id: String,
        amount: f32,
    },
    RemoveRandomIngredient(Option<ItemFilter>),
    ReplaceAffliction {
        id: String,
        new: String,
        multiplier: f32,
    },
    ResetPermanentStat(String),
    SetMetadataInt {
        key: String,
        value: i32,
    },
    SpawnItemsToContainer {
        effects: Vec<Arc<StatusEffectDef>>,
        chance: f32,
        once: bool,
    },
    UpgradeSubmarine {
        prefab: String,
        category: String,
        level: i32,
        on_unlock: bool,
    },
    AlienHoarder {
        per_item: f32,
        max: f32,
        tags: Vec<String>,
    },
    Apprenticeship {
        ignore_ability_gain: bool,
    },
    AtmosMachine {
        added: f32,
        tags: Vec<String>,
        max_count: i32,
    },
    BountyHunter(f32),
    ByTheBook {
        money: i32,
        experience: i32,
        max: i32,
    },
    InsurancePolicy(i32),
    Multitasker,
    PsychoClown {
        stat: StatType,
        max: f32,
        min: f32,
        affliction: String,
    },
    RegenerateLoot {
        chance: f32,
        per_item: f32,
    },
    UnlockApprenticeshipTalentTree,
    WarStories {
        stat: String,
        item: String,
        thresholds: [f32; 4],
    },
}

/// One ability.
#[derive(Debug, Clone, PartialEq)]
pub struct Ability {
    /// `requiresalive`: the owner must live.
    pub requires_alive: bool,
    /// The element's name (messages).
    pub name: String,
    /// What it does.
    pub kind: AbilityKind,
}

/// What starts a group (§2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GroupStart {
    /// `<AbilityGroupEffect>`: a trigger.
    Trigger(Trigger),
    /// `<AbilityGroupInterval>`: time.
    Interval {
        /// Seconds between two runs (0 = every update).
        interval: f32,
        /// How long the conditions must hold first.
        delay: f32,
    },
}

/// One ability group.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// What starts it.
    pub start: GroupStart,
    /// How often it may run.
    pub max_triggers: i32,
    /// All must match.
    pub conditions: Vec<Condition>,
    /// Abilities when they do.
    pub main: Vec<Ability>,
    /// Abilities when they do not.
    pub fallback: Vec<Ability>,
}

/// Everything a talent does.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TalentProgram {
    /// Groups in file order.
    pub groups: Vec<Group>,
    /// Item identifiers whose recipes are unlocked.
    pub recipes: Vec<String>,
    /// Item tags the stores sell to the owner.
    pub store_tags: Vec<String>,
    /// Console errors of every construction.
    pub errors: Vec<String>,
    /// Console warnings of every construction.
    pub warnings: Vec<String>,
}

/// An element's attributes with the defaults of the data readers.
struct Attrs<'a>(&'a Element);

impl Attrs<'_> {
    fn text(&self, name: &str) -> String {
        self.0.attr(name).unwrap_or("").trim().to_owned()
    }
    /// The first attribute that is given.
    fn first(&self, names: [&str; 2]) -> String {
        let v = names.iter().find_map(|n| self.0.attr(n));
        v.unwrap_or("").trim().to_owned()
    }
    fn f32(&self, name: &str, default: f32) -> f32 {
        let v = self.0.attr(name).and_then(|v| values::parse_f32(v).ok());
        v.unwrap_or(default)
    }
    fn i32(&self, name: &str, default: i32) -> i32 {
        let v = self.0.attr(name).and_then(|v| values::parse_i32(v).ok());
        v.unwrap_or(default)
    }
    fn bool(&self, name: &str, default: bool) -> bool {
        let v = self.0.attr(name).and_then(|v| values::parse_bool(v).ok());
        v.unwrap_or(default)
    }
    fn list(&self, name: &str) -> Vec<String> {
        let v = self.0.attr(name).unwrap_or("");
        values::identifier_list(v).map(str::to_owned).collect()
    }
}

struct Reader<'a> {
    talent: &'a str,
    ctx: &'a dyn EffectLoadContext,
    out: TalentProgram,
}

impl TalentProgram {
    /// Reads the program of a talent.
    pub fn read(talent: &str, el: &Element, ctx: &dyn EffectLoadContext) -> Self {
        let mut r = Reader {
            talent,
            ctx,
            out: Self::default(),
        };
        for c in &el.children {
            match c.name.to_ascii_lowercase().as_str() {
                "abilitygroupeffect" => r.group(c, false),
                "abilitygroupinterval" => r.group(c, true),
                "addedrecipe" => match Attrs(c).text("itemidentifier") {
                    id if id.is_empty() => r.error("a recipe without an item identifier"),
                    id => r.out.recipes.push(id),
                },
                "addedstoreitem" => match Attrs(c).text("itemtag") {
                    tag if tag.is_empty() => r.error("a store item without a tag"),
                    tag => r.out.store_tags.push(tag),
                },
                _ => {}
            }
        }
        r.out
    }

    /// The triggers the program waits for.
    pub fn triggers(&self) -> u64 {
        self.groups
            .iter()
            .filter_map(|g| match g.start {
                GroupStart::Trigger(t) => Some(t.bit()),
                GroupStart::Interval { .. } => None,
            })
            .fold(0, |a, b| a | b)
    }
}

impl Reader<'_> {
    fn error(&mut self, text: impl std::fmt::Display) {
        self.out
            .errors
            .push(format!("talent \"{}\": {text}", self.talent));
    }

    fn warning(&mut self, text: impl std::fmt::Display) {
        self.out
            .warnings
            .push(format!("talent \"{}\": {text}", self.talent));
    }

    fn issues(&mut self, issues: EffectIssues) {
        for e in issues.errors.into_iter().chain(issues.safe_errors) {
            self.error(e);
        }
        for w in issues.warnings {
            self.warning(w);
        }
    }

    fn group(&mut self, el: &Element, interval: bool) {
        let a = Attrs(el);
        let start = if interval {
            GroupStart::Interval {
                interval: a.f32("interval", 0.0),
                delay: a.f32("effectdelay", 0.0),
            }
        } else {
            let name = a.text("abilityeffecttype");
            let trigger = if name.is_empty() {
                Some(Trigger::None)
            } else {
                Trigger::parse(&name).filter(|t| *t != Trigger::Undefined)
            };
            if trigger.is_none() {
                self.error(format!("\"{name}\" is not an ability effect type"));
            }
            GroupStart::Trigger(trigger.unwrap_or(Trigger::Undefined))
        };
        let none = start == GroupStart::Trigger(Trigger::None);
        let mut g = Group {
            start,
            max_triggers: a.i32("maxtriggercount", i32::MAX),
            conditions: Vec::new(),
            main: Vec::new(),
            fallback: Vec::new(),
        };
        for c in &el.children {
            match c.name.to_ascii_lowercase().as_str() {
                "abilities" => g.main.extend(self.abilities(c, none)),
                "fallbackabilities" => g.fallback.extend(self.abilities(c, none)),
                "condition" | "conditions" => {
                    for x in &c.children {
                        // One that cannot be made ends the list (§1.2).
                        let Some(condition) = self.condition(x) else {
                            break;
                        };
                        g.conditions.push(condition);
                    }
                }
                other => self.error(format!("unknown element <{other}> in an ability group")),
            }
        }
        if start == GroupStart::Trigger(Trigger::OnDieToCharacter)
            && g.main.iter().any(|a| a.requires_alive)
        {
            self.warning("an ability that needs a living owner waits for the owner's death");
        }
        self.out.groups.push(g);
    }

    fn abilities(&mut self, el: &Element, none: bool) -> Vec<Ability> {
        el.children
            .iter()
            .filter_map(|c| {
                let kind = self.ability(c, none);
                if kind.is_none() {
                    self.error(format!("no ability is called <{}>", c.name));
                }
                Some(Ability {
                    requires_alive: Attrs(c).bool("requiresalive", true),
                    name: c.name.clone(),
                    kind: kind?,
                })
            })
            .collect()
    }

    fn stat(&mut self, el: &Element) -> StatType {
        let name = Attrs(el).text("stattype");
        if name.is_empty() {
            return StatType::None;
        }
        StatType::parse_talent(&name).unwrap_or_else(|| {
            self.error(format!("\"{name}\" is not a stat type"));
            StatType::None
        })
    }

    fn flag(&mut self, el: &Element) -> Option<AbilityFlag> {
        let name = Attrs(el).text("flagtype");
        let flag = AbilityFlag::parse(&name);
        if flag.is_none() {
            self.error(format!("\"{name}\" is not an ability flag"));
        }
        flag
    }

    /// An identifier the ability cannot do without.
    fn needed(&mut self, el: &Element, names: [&str; 2]) -> String {
        let v = Attrs(el).first(names);
        if v.is_empty() {
            self.error(format!("<{}> has no {}", el.name, names[0]));
        }
        v
    }

    fn item_stat(&mut self, el: &Element) -> GivenItemStat {
        let a = Attrs(el);
        GivenItemStat {
            stat: ItemStat::parse_talent(&a.text("stattype")).unwrap_or(ItemStat::None),
            value: a.f32("value", 0.0),
            stackable: a.bool("stackable", true),
            save: a.bool("save", false),
        }
    }

    fn resistance(&mut self, el: &Element) -> (String, f32) {
        let id = self.needed(el, ["resistanceid", "resistance"]);
        let multiplier = Attrs(el).f32("multiplier", 1.0);
        if nearly_equal(multiplier, 1.0) {
            self.warning(format!("<{}> with the multiplier 1 does nothing", el.name));
        }
        (id, multiplier)
    }

    fn placeholder(&self, el: &Element) -> Placeholder {
        match Attrs(el).text("placeholder").to_ascii_lowercase().as_str() {
            "locationname" => Placeholder::LocationName,
            "locationindex" => Placeholder::LocationIndex,
            _ => Placeholder::None,
        }
    }

    fn effects(&mut self, el: &Element) -> Vec<Arc<StatusEffectDef>> {
        let Some(list) = el.child("statuseffects") else {
            self.error(format!("<{}> has no <StatusEffects>", el.name));
            return Vec::new();
        };
        list.children
            .iter()
            .map(|c| {
                let (def, issues) = parse_status_effect(c, self.ctx, false);
                self.issues(issues);
                Arc::new(def)
            })
            .collect()
    }

    fn apply(&mut self, el: &Element, reach: Reach) -> AbilityKind {
        let list = self.effects(el);
        let a = Attrs(el);
        AbilityKind::ApplyStatusEffects(
            Effects {
                list,
                to_self: a.bool("applytoself", false),
                to_selected: a.bool("applytoselected", false),
                nearby_self: a.bool("nearbycharactersappliestoself", true),
                nearby_allies: a.bool("nearbycharactersappliestoallies", true),
                nearby_enemies: a.bool("nearbycharactersappliestoenemies", true),
                set_user: a.bool("setuser", true),
            },
            reach,
        )
    }

    fn filter(&mut self, el: &Element) -> ItemFilter {
        let a = Attrs(el);
        let f = ItemFilter {
            identifiers: a.list("identifiers"),
            tags: a.list("tags"),
            category: match el.attr("category") {
                Some(_) => crate::prefabs::recipes::parse_categories(el),
                None => 0,
            },
        };
        if f == ItemFilter::default() {
            self.error("an item condition without identifiers, tags or a category");
        }
        f
    }

    fn ability(&mut self, el: &Element, none: bool) -> Option<AbilityKind> {
        use AbilityKind as K;
        let a = Attrs(el);
        let distance = a.f32("maxdistance", f32::MAX);
        let lower = el.name.to_ascii_lowercase();
        Some(match lower.strip_prefix("characterability")? {
            "applystatuseffects" => self.apply(el, Reach::Target),
            "applystatuseffectstoallies" => {
                let reach = Reach::Allies {
                    allow_self: a.bool("allowself", true),
                    max_distance: distance,
                    same_room: a.bool("insameroom", false),
                    jobs: a.list("jobs"),
                };
                self.apply(el, reach)
            }
            "applystatuseffectstoapprenticeship" => {
                let invert = a.bool("invert", false);
                self.apply(el, Reach::Apprenticeship { invert })
            }
            "applystatuseffectstoattacker" => self.apply(el, Reach::Attacker),
            "applystatuseffectstolastorderedcharacter" => self.apply(el, Reach::LastOrdered),
            "applystatuseffectstonearestally" => self.apply(
                el,
                Reach::NearestAlly {
                    max_distance: distance,
                },
            ),
            "applystatuseffectstorandomally" => {
                let reach = Reach::RandomAlly {
                    max_distance: distance,
                    // Matches original behaviour: the flag is read the
                    // other way round.
                    any_sub: a.bool("mustbeonsamesub", true),
                    allow_self: a.bool("allowself", true),
                };
                self.apply(el, reach)
            }
            "applystatuseffecttononhumans" => self.apply(
                el,
                Reach::NonHumans {
                    max_distance: distance,
                },
            ),
            "tandemfire" => {
                let reach = Reach::TandemFire {
                    max_distance: distance,
                    tag: a.text("tag"),
                };
                self.apply(el, reach)
            }
            "applyforce" => {
                let mut limbs = Vec::new();
                for name in a.list("limbtypes") {
                    match LimbType::parse(&name) {
                        Some(l) => limbs.push(l),
                        None => self.error(format!("\"{name}\" is not a limb type")),
                    }
                }
                K::ApplyForce {
                    force: a.f32("force", 0.0),
                    max_velocity: a.f32("maxvelocity", 10.0),
                    affliction: a.text("afflictionidentifier"),
                    limbs,
                }
            }
            "gainsimultaneousskill" => K::GainSimultaneousSkill {
                skill: self.needed(el, ["skillidentifier"; 2]),
                ignore_ability_gain: a.bool("ignoreabilityskillgain", true),
                allies: a.bool("targetallies", false),
            },
            "giveaffliction" => K::GiveAffliction {
                id: self.needed(el, ["afflictionid", "affliction"]),
                strength: a.f32("strength", 0.0),
                by_skill: a.text("multiplystrengthbyskill"),
                set: a.bool("setvalue", false),
            },
            "giveexperience" => {
                let (amount, level) = (a.i32("amount", 0), a.i32("level", 0));
                if amount == 0 && level == 0 {
                    self.error("<GiveExperience> gives neither an amount nor a level");
                } else if amount > 0 && level > 0 {
                    self.error("<GiveExperience> gives both an amount and a level");
                }
                K::GiveExperience { amount, level }
            }
            "giveflag" => K::GiveFlag(self.flag(el)?),
            "modifyflag" => K::ModifyFlag(self.flag(el)?),
            "giveitemstat" => K::GiveItemStat(self.item_stat(el)),
            "giveitemstattotags" => K::GiveItemStatToTags(self.item_stat(el), a.list("tags")),
            "givemoney" => {
                let amount = a.i32("amount", 0);
                if amount == 0 {
                    self.error("<GiveMoney> gives nothing");
                }
                K::GiveMoney {
                    amount,
                    scaling_stat: a.text("scalingstatidentifier"),
                }
            }
            "givepermanentstat" => K::GivePermanentStat(PermanentStat {
                identifier: self.needed(el, ["statidentifier"; 2]),
                stat: self.stat(el),
                value: a.f32("value", 0.0),
                max: a.f32("maxvalue", f32::MAX),
                allies: a.bool("targetallies", false),
                remove_on_death: a.bool("removeondeath", false),
                on_unlock: a.bool("giveonaddingfirsttime", none),
                set: a.bool("setvalue", false),
                placeholder: self.placeholder(el),
                ability_target: a.bool("targetabilitytarget", false),
            }),
            "givereputation" => {
                let amount = a.f32("amount", 0.0);
                if amount == 0.0 {
                    self.error("<GiveReputation> gives nothing");
                }
                K::GiveReputation {
                    faction: self.needed(el, ["identifier"; 2]),
                    amount,
                }
            }
            "giveresistance" => {
                let (id, multiplier) = self.resistance(el);
                K::GiveResistance { id, multiplier }
            }
            "modifyresistance" => {
                let (id, multiplier) = self.resistance(el);
                K::ModifyResistance { id, multiplier }
            }
            "givestat" => K::GiveStat {
                stat: self.stat(el),
                value: a.f32("value", 0.0),
            },
            "modifystat" => K::ModifyStat {
                stat: self.stat(el),
                value: a.f32("value", 0.0),
            },
            "givetalentpoints" | "givetalentpointstoallies" => {
                let amount = a.i32("amount", 0);
                if amount == 0 {
                    self.error(format!("<{}> gives nothing", el.name));
                }
                K::GiveTalentPoints {
                    amount,
                    allies: lower.ends_with("toallies"),
                }
            }
            "increaseskill" => {
                let increase = a.f32("skillincrease", 0.0);
                if nearly_equal(increase, 0.0) {
                    self.warning("<IncreaseSkill> gives nothing");
                }
                K::IncreaseSkill {
                    skill: self.needed(el, ["skillidentifier"; 2]),
                    increase,
                }
            }
            "markaslooted" => K::MarkAsLooted(self.needed(el, ["identifier"; 2])),
            "modifyaffliction" => K::ModifyAffliction {
                ids: a.list("afflictionidentifiers"),
                replace_with: a.text("replacewith"),
                added: a.f32("addedmultiplier", 0.0),
            },
            "modifyattackdata" => K::ModifyAttackData {
                afflictions: self.added_afflictions(el),
                multiplier: a.f32("addeddamagemultiplier", 0.0),
                penetration: a.f32("addedpenetration", 0.0),
                implode: a.bool("implode", false),
            },
            "modifystattoflooding" => K::ModifyStatToFlooding {
                stat: self.stat(el),
                max: a.f32("maxvalue", 0.0),
            },
            "modifystattolevel" => K::ModifyStatToLevel {
                stat: self.stat(el),
                per_level: a.f32("statperlevel", 0.0),
                max_level: a.i32("maxlevel", i32::MAX),
            },
            "modifystattoskill" => K::ModifyStatToSkill {
                stat: self.stat(el),
                max: a.f32("maxvalue", 0.0),
                skill: a.text("skillidentifier"),
            },
            "modifyvalue" => {
                let (added, multiply) = (a.f32("addedvalue", 0.0), a.f32("multiplyvalue", 1.0));
                if nearly_equal(added, 0.0) && nearly_equal(multiply, 1.0) {
                    self.error("<ModifyValue> changes nothing");
                }
                K::ModifyValue { added, multiply }
            }
            "putitem" => K::PutItem {
                item: self.needed(el, ["itemidentifier"; 2]),
                amount: a.i32("amount", 1),
            },
            "reduceaffliction" => K::ReduceAffliction {
                id: self.needed(el, ["afflictionid", "affliction"]),
                amount: a.f32("amount", 0.0),
            },
            "removerandomingredient" => {
                let filter = el.child("abilityconditionitem").cloned();
                K::RemoveRandomIngredient(filter.map(|f| self.filter(&f)))
            }
            "replaceaffliction" => K::ReplaceAffliction {
                id: self.needed(el, ["afflictionid", "affliction"]),
                new: a.first(["newafflictionid", "newaffliction"]),
                multiplier: a.f32("strengthmultiplier", 1.0),
            },
            "resetpermanentstat" => K::ResetPermanentStat(self.needed(el, ["statidentifier"; 2])),
            "setmetadataint" => K::SetMetadataInt {
                key: self.needed(el, ["identifier"; 2]),
                value: a.i32("value", 0),
            },
            "spawnitemstocontainer" => K::SpawnItemsToContainer {
                effects: self.effects(el),
                chance: a.f32("randomchance", 1.0),
                once: a.bool("oncepercontainer", false),
            },
            "upgradesubmarine" => K::UpgradeSubmarine {
                prefab: a.text("upgradeprefab"),
                category: a.text("upgradecategory"),
                level: a.i32("level", 1),
                on_unlock: a.bool("giveonaddingfirsttime", none),
            },
            "alienhoarder" => K::AlienHoarder {
                per_item: a.f32("addeddamagemultiplierperitem", 0.0),
                // Matches original behaviour: the attribute has three d's.
                max: a.f32("maxaddedddamagemultiplier", f32::MAX),
                tags: a.list("tags"),
            },
            "apprenticeship" => K::Apprenticeship {
                ignore_ability_gain: a.bool("ignoreabilityskillgain", true),
            },
            "atmosmachine" => K::AtmosMachine {
                added: a.f32("addedvalue", 0.0),
                tags: a.list("tags"),
                max_count: a.i32("maxmultiplycount", i32::MAX),
            },
            "bountyhunter" => K::BountyHunter(a.f32("vitalitypercentage", 0.0)),
            "bythebook" => K::ByTheBook {
                money: a.i32("moneyamount", 0),
                experience: a.i32("experienceamount", 0),
                max: a.i32("max", 0),
            },
            "insurancepolicy" => K::InsurancePolicy(a.i32("moneypermission", 0)),
            "multitasker" => K::Multitasker,
            "psychoclown" => K::PsychoClown {
                stat: self.stat(el),
                max: a.f32("maxvalue", 0.0),
                min: a.f32("minvalue", 0.0),
                affliction: a.text("afflictionidentifier"),
            },
            "regenerateloot" => K::RegenerateLoot {
                chance: a.f32("randomchance", 1.0),
                per_item: a.f32("randomchanceperitem", 1.0),
            },
            "unlockapprenticeshiptalenttree" => K::UnlockApprenticeshipTalentTree,
            "warstories" => {
                let item = a.text("item");
                if !self.ctx.item_prefab(&item) {
                    self.error(format!("no item is called \"{item}\""));
                }
                K::WarStories {
                    stat: self.needed(el, ["target"; 2]),
                    item,
                    thresholds: [
                        a.f32("normalqualitythreshold", 4.0),
                        a.f32("goodqualitythreshold", 10.0),
                        a.f32("excellentqualitythreshold", 20.0),
                        a.f32("masterworkqualitythreshold", 30.0),
                    ],
                }
            }
            _ => return None,
        })
    }

    fn added_afflictions(&mut self, el: &Element) -> Vec<AddedAffliction> {
        let Some(list) = el.child("afflictions") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for c in &list.children {
            let a = Attrs(c);
            let id = a.text("identifier");
            match self.ctx.affliction(&id) {
                Some(identifier) => out.push(AddedAffliction {
                    identifier,
                    strength: a.f32("amount", a.f32("strength", 1.0)),
                    probability: a.f32("probability", 1.0),
                }),
                None => self.error(format!("no affliction is called \"{id}\"")),
            }
        }
        out
    }

    fn targets(&mut self, el: &Element, names: [&str; 2]) -> Vec<TargetType> {
        use TargetType as T;
        let list = names.iter().find_map(|n| el.attr(n)).unwrap_or("");
        let mut out = Vec::new();
        for name in values::identifier_list(list) {
            out.push(match name.to_ascii_lowercase().as_str() {
                "any" => T::Any,
                "enemy" => T::Enemy,
                "ally" => T::Ally,
                "notself" => T::NotSelf,
                "alive" => T::Alive,
                "monster" => T::Monster,
                "infriendlysubmarine" => T::InFriendlySubmarine,
                _ => {
                    self.error(format!("\"{name}\" is not a target type"));
                    T::Any
                }
            });
        }
        out
    }

    /// A condition on a character (C.4 and what builds on it).
    fn character(&mut self, el: &Element, test: CharacterTest) -> ConditionKind {
        let targets = self.targets(el, ["targettypes", "targettype"]);
        let mut errors = Vec::new();
        let conditionals: Vec<_> = el
            .children_named("conditional")
            .flat_map(|c| parse_conditional(c, &mut errors))
            .collect();
        for e in errors {
            self.error(e);
        }
        if test == CharacterTest::Any && targets.is_empty() && conditionals.is_empty() {
            self.error("a character condition without target types or conditionals");
        }
        let own = matches!(test, CharacterTest::PermanentStat { .. });
        ConditionKind::Character {
            targets,
            conditionals,
            ability_target: Attrs(el).bool("targetabilitytarget", !own),
            test,
        }
    }

    fn weapons(&mut self, el: &Element) -> u8 {
        let mut flags = 0;
        for name in Attrs(el).list("weapontype") {
            flags |= match name.to_ascii_lowercase().as_str() {
                "any" => 0,
                "melee" => weapon::MELEE,
                "ranged" => weapon::RANGED,
                "handheldranged" => weapon::HANDHELD_RANGED,
                "turret" => weapon::TURRET,
                "noweapon" => weapon::NO_WEAPON,
                _ => {
                    self.error(format!("\"{name}\" is not a weapon type"));
                    0
                }
            };
        }
        flags
    }

    fn condition(&mut self, el: &Element) -> Option<Condition> {
        use ConditionKind as K;
        let a = Attrs(el);
        let lower = el.name.to_ascii_lowercase();
        let kind = match lower.strip_prefix("abilitycondition").unwrap_or("") {
            "affliction" => K::Affliction {
                ids: a.list("afflictions"),
            },
            "attackdata" => K::AttackData {
                item: a.text("itemidentifier"),
                tags: a.list("tags"),
                weapons: self.weapons(el),
                ignore_harmless: a.bool("ignorenonharmfulattacks", false),
                ignore_own: a.bool("ignoreownattacks", false),
            },
            "attackresult" => K::AttackResult {
                targets: self.targets(el, ["targettypes"; 2]),
                afflictions: a.list("afflictions"),
            },
            "character" => self.character(el, CharacterTest::Any),
            "characternotlooted" => {
                self.character(el, CharacterTest::NotLooted(a.text("identifier")))
            }
            "characterunconcious" => self.character(el, CharacterTest::Unconscious),
            "lowestlevel" => self.character(el, CharacterTest::LowestLevel),
            "haspermanentstat" => {
                let test = CharacterTest::PermanentStat {
                    identifier: self.needed(el, ["statidentifier"; 2]),
                    stat: self.stat(el),
                    min: a.f32("min", 0.0),
                    placeholder: self.placeholder(el),
                };
                self.character(el, test)
            }
            "evasivemaneuvers" => K::EvasiveManeuvers,
            "geneharvester" => K::GeneHarvester,
            // The second one is its old name.
            "insubmarine" | "iteminsubmarine" => {
                K::InSubmarine(el.attr("submarinetype").map(|v| v.trim().to_lowercase()))
            }
            "isaiming" => K::IsAiming {
                melee: match a.text("weapontype").as_str() {
                    "melee" => Some(true),
                    "ranged" => Some(false),
                    _ => None,
                },
                hitting_counts: a.bool("hittingcountsasaiming", false),
            },
            "item" => K::Item(self.filter(el)),
            "itemisstatic" => K::ItemIsStatic,
            "location" => K::Location {
                has_outpost: el
                    .attr("hasoutpost")
                    .and_then(|v| values::parse_bool(v).ok()),
                types: a.list("locationtype"),
                positive_reputation: a.bool("ispositivereputation", false),
            },
            "mission" => K::Mission {
                types: a.list("missiontype"),
                affiliated: a.bool("isaffiliated", false),
            },
            "reduceaffliction" => K::ReduceAffliction {
                types: a.list("allowedtypes"),
                identifier: a.text("identifier"),
            },
            "skill" => K::Skill(a.text("skillidentifier")),
            "statuseffectidentifier" => K::StatusEffectIdentifier(a.text("effectidentifier")),
            "abovevitality" => K::AboveVitality(a.f32("vitalitypercentage", 0.0)),
            "alliesabovevitality" => K::AlliesAboveVitality(a.f32("vitalitypercentage", 0.0)),
            "allyhastalent" => K::AllyHasTalent(a.text("identifier")),
            "allynearby" => K::AllyNearby {
                distance: a.f32("distance", 10.0),
                wanted: !a
                    .text("truthywhen")
                    .eq_ignore_ascii_case("nocharactermatches"),
            },
            "coauthor" => K::Coauthor(a.text("jobidentifier")),
            "crewmemberunconscious" => K::CrewMemberUnconscious,
            "crouched" => K::Crouched,
            "hasaffliction" => K::HasAffliction {
                id: a.text("afflictionidentifier"),
                min: a.f32("minimumpercentage", 0.0),
            },
            "hasdifferentjobs" => K::HasDifferentJobs(a.i32("amount", 0)),
            "hasitem" => K::HasItem {
                tags: a.list("tags"),
                all: a.bool("requireall", false),
            },
            "haslevel" => {
                let level = |name: &str| match a.i32(name, 0) {
                    0 => None,
                    n => Some(n),
                };
                let kind = level("levelequals")
                    .map(K::LevelEquals)
                    .or_else(|| level("minlevel").map(K::LevelAtLeast))
                    .or_else(|| level("maxlevel").map(K::LevelAtMost));
                let Some(kind) = kind else {
                    self.error("a level condition without a level");
                    return None;
                };
                kind
            }
            "hasskill" => K::HasSkill {
                skill: a.text("skillidentifier"),
                min: a.f32("minvalue", 0.0),
            },
            "hasstatustag" => {
                let tag = a.text("tag");
                if tag.is_empty() {
                    self.warning("a status tag condition without a tag");
                }
                K::HasStatusTag(tag)
            }
            "hastalent" => K::HasTalent(a.text("identifier")),
            "hasvelocity" => K::HasVelocity(a.f32("velocity", 0.0)),
            "holdingitem" => K::HoldingItem(a.list("tags")),
            "infriendlysubmarine" => K::InFriendlySubmarine,
            "inhull" => K::InHull,
            "inwater" => K::InWater,
            "levelsbehindhighest" => K::LevelsBehindHighest(a.i32("levelsbehind", 0)),
            "nearbycharactercount" => K::NearbyCharacterCount {
                distance: a.f32("distance", 10.0),
                count: a.i32("count", 1),
                targets: self.targets(el, ["targettypes"; 2]),
            },
            "nocrewdied" => K::NoCrewDied {
                assistants_dont_count: a.bool("assistantsdontcount", true),
            },
            "onmission" => K::OnMission,
            "ragdolled" => K::Ragdolled,
            "running" => K::Running,
            "serverrandom" => K::ServerRandom(a.f32("randomchance", 1.0)),
            "shipflooded" => K::ShipFlooded(a.f32("floodpercentage", 0.0)),
            _ => {
                self.error(format!("no ability condition is called <{}>", el.name));
                return None;
            }
        };
        Some(Condition {
            invert: a.bool("invert", false),
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status_effects::AcceptAll;

    fn read(xml: &str) -> TalentProgram {
        let doc = abyssal_xml::Document::parse(xml).expect("fixture");
        TalentProgram::read("t", &doc.root, &AcceptAll)
    }

    #[test]
    fn groups_and_what_they_wait_for() {
        let p = read(
            r#"<Talent identifier="t">
              <Icon/><AddedRecipe itemidentifier="bomb"/><AddedRecipe/>
              <AddedStoreItem itemtag="genes"/>
              <AbilityGroupEffect abilityeffecttype="onattack" maxtriggercount="2">
                <Conditions>
                  <AbilityConditionItemInSubmarine submarinetype="Wreck" invert="true"/>
                  <AbilityConditionHasLevel/>
                  <AbilityConditionInWater/>
                </Conditions>
                <Abilities><CharacterAbilityModifyValue multiplyvalue="1.5"/>
                  <CharacterAbilityNonsense/></Abilities>
                <FallbackAbilities><CharacterAbilityGivePermanentStat statidentifier="x"
                  stattype="medicalItemDurationMultiplier"/></FallbackAbilities>
              </AbilityGroupEffect>
              <AbilityGroupEffect><Abilities>
                <CharacterAbilityGivePermanentStat statidentifier="y" value="2" maxvalue="3"/></Abilities>
              </AbilityGroupEffect>
              <AbilityGroupEffect abilityeffecttype="OnTuesday"/>
              <AbilityGroupInterval interval="0.9" effectdelay="2"><Odd/></AbilityGroupInterval>
            </Talent>"#,
        );
        assert_eq!((p.recipes.len(), p.store_tags.len()), (1, 1));
        assert_eq!(p.groups.len(), 4);
        let g = &p.groups[0];
        assert_eq!(g.start, GroupStart::Trigger(Trigger::OnAttack));
        assert_eq!((g.max_triggers, g.main.len(), g.fallback.len()), (2, 1, 1));
        // The level condition cannot be made: it and what follows are gone.
        assert_eq!(
            g.conditions,
            [Condition {
                invert: true,
                kind: ConditionKind::InSubmarine(Some("wreck".into()))
            }]
        );
        let stat = |g: &Group, main: bool| {
            let list = if main { &g.main } else { &g.fallback };
            match &list[0].kind {
                AbilityKind::GivePermanentStat(p) => p.clone(),
                other => panic!("{other:?}"),
            }
        };
        let s = stat(g, false);
        assert_eq!(s.stat, StatType::BuffItemApplyingMultiplier);
        assert!(!s.on_unlock, "only by default in a group without a trigger");
        let s = stat(&p.groups[1], true);
        assert!(s.on_unlock && s.max == 3.0 && s.stat == StatType::None);
        assert_eq!(p.groups[2].start, GroupStart::Trigger(Trigger::Undefined));
        assert_eq!(
            p.groups[3].start,
            GroupStart::Interval {
                interval: 0.9,
                delay: 2.0
            }
        );
        // Recipe, level condition, ability, effect type, element.
        assert_eq!(p.errors.len(), 5, "{:#?}", p.errors);
        assert!(p.triggers() & Trigger::OnAttack.bit() != 0);
    }

    #[test]
    fn trigger_numbers_fit_a_set() {
        assert_eq!(Trigger::ALL.len(), 45);
        assert_eq!(Trigger::OnLocationVisited.bit(), 1 << 44);
        assert_eq!(
            Trigger::parse(" ondietocharacter "),
            Some(Trigger::OnDieToCharacter)
        );
    }

    #[test]
    fn item_filters_need_the_category_and_one_tag() {
        let f = ItemFilter {
            identifiers: vec![],
            tags: vec!["ore".into(), "gem".into()],
            category: 2,
        };
        assert!(f.matches("x", &["GEM".into()], 3));
        assert!(!f.matches("x", &["gem".into()], 1) && !f.matches("x", &[], 2));
    }
}
