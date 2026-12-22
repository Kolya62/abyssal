// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Enemy AI data: the `<ai>` element of a species (`AIParams`), its
//! `<target>` entries, the latch, swarm and pet blocks, and the AI fields
//! of limb `<attack>` elements.
//!
//! Rules: docs/specs/ai-enemy.md §1.2–§1.3 (choosing the `ai` element and
//! its blocks), §2.1–§2.3 (attributes and defaults), §11.6 (entry reset
//! from XML), §15.1, §16.1, §17.1.

use abyssal_core::random::{MtRandom, range_i32, string_to_int, weighted_index};
use abyssal_xml::Element;

use super::pet::PetParams;
use super::ragdoll::LimbType;
use super::read::{Reader, XmlEnum};

/// The enemy AI states (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[allow(missing_docs)] // The names are the data format's.
pub enum AiState {
    #[default]
    Idle,
    Attack,
    Escape,
    Eat,
    Flee,
    Avoid,
    Aggressive,
    PassiveAggressive,
    Protect,
    Observe,
    Freeze,
    Follow,
    GoTo,
    FleeTo,
    Patrol,
    PlayDead,
    HideTo,
    Hiding,
}

impl XmlEnum for AiState {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Idle", Self::Idle),
        ("Attack", Self::Attack),
        ("Escape", Self::Escape),
        ("Eat", Self::Eat),
        ("Flee", Self::Flee),
        ("Avoid", Self::Avoid),
        ("Aggressive", Self::Aggressive),
        ("PassiveAggressive", Self::PassiveAggressive),
        ("Protect", Self::Protect),
        ("Observe", Self::Observe),
        ("Freeze", Self::Freeze),
        ("Follow", Self::Follow),
        ("GoTo", Self::GoTo),
        ("FleeTo", Self::FleeTo),
        ("Patrol", Self::Patrol),
        ("PlayDead", Self::PlayDead),
        ("HideTo", Self::HideTo),
        ("Hiding", Self::Hiding),
    ];
    const KIND: &'static str = "AIState";
}

impl AiState {
    /// Reads a name of the data format, ignoring case.
    pub fn parse(name: &str) -> Option<Self> {
        <Self as XmlEnum>::parse(name)
    }

    /// The data-format name.
    pub fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(_, s)| *s == self)
            .map_or("Idle", |(n, _)| n)
    }
}

/// Attack approach pattern (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub enum AttackPattern {
    #[default]
    Straight,
    Sweep,
    Circle,
}

impl XmlEnum for AttackPattern {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Straight", Self::Straight),
        ("Sweep", Self::Sweep),
        ("Circle", Self::Circle),
    ];
    const KIND: &'static str = "AttackPattern";
}

/// One `<target>` / `<targetpriority>` entry (§2.2).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // Fields mirror the attributes of §2.2.
pub struct TargetParams {
    pub tag: String,
    pub state: AiState,
    pub priority: f32,
    pub react_distance: f32,
    pub attack_distance: f32,
    pub timer: f32,
    pub ignore_contained: bool,
    pub ignore_inside: bool,
    pub ignore_outside: bool,
    pub ignore_target_inside: bool,
    pub ignore_target_outside: bool,
    pub ignore_if_not_in_same_sub: bool,
    pub ignore_incapacitated: bool,
    pub min_group_size: i32,
    pub max_group_size: i32,
    pub group_radius: f32,
    pub threshold: f32,
    pub threshold_min: f32,
    pub threshold_max: f32,
    pub perception_distance_multiplier: f32,
    pub max_perception_distance: f32,
    pub offset: [f32; 2],
    pub attack_pattern: AttackPattern,
    pub prioritize_sub_center: bool,
    pub sweep_distance: f32,
    pub sweep_strength: f32,
    pub sweep_speed: f32,
    pub circle_start_distance: f32,
    pub ignore_target_size: bool,
    pub circle_rotation_speed: f32,
    pub dynamic_circle_rotation_speed: bool,
    pub circle_random_rotation_factor: f32,
    pub circle_strike_distance_multiplier: f32,
    pub circle_max_random_offset: f32,
    /// `<conditional>` children (target and target-self comparisons).
    pub conditionals: Vec<Element>,
    /// The element (entry reset, §11.6); `None` for temporary entries.
    pub element: Option<Element>,
}

impl TargetParams {
    /// Reads an entry from its element.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "target".to_owned(), errors);
        Self {
            tag: r.string("tag", "").trim().to_lowercase(),
            state: r.enumeration("state", AiState::Idle),
            priority: r.f32("priority", 0.0),
            react_distance: r.f32("reactdistance", 0.0),
            attack_distance: r.f32("attackdistance", 0.0),
            timer: r.f32("timer", 0.0),
            ignore_contained: r.bool("ignorecontained", false),
            ignore_inside: r.bool("ignoreinside", false),
            ignore_outside: r.bool("ignoreoutside", false),
            ignore_target_inside: r.bool("ignoretargetinside", false),
            ignore_target_outside: r.bool("ignoretargetoutside", false),
            ignore_if_not_in_same_sub: r.bool("ignoreifnotinsamesub", false),
            ignore_incapacitated: r.bool("ignoreincapacitated", false),
            min_group_size: r.i32("mingroupsize", 0),
            max_group_size: r.i32("maxgroupsize", 0),
            group_radius: r.f32("groupradius", 1500.0),
            threshold: r.f32("threshold", 0.0),
            threshold_min: r.f32("thresholdmin", -1.0),
            threshold_max: r.f32("thresholdmax", -1.0),
            perception_distance_multiplier: r.f32("perceptiondistancemultiplier", 1.0),
            max_perception_distance: r.f32("maxperceptiondistance", -1.0),
            offset: r.vec2("offset", [0.0; 2]),
            attack_pattern: r.enumeration("attackpattern", AttackPattern::Straight),
            prioritize_sub_center: r.bool("prioritizesubcenter", false),
            sweep_distance: r.f32("sweepdistance", 0.0),
            sweep_strength: r.f32("sweepstrength", 10.0),
            sweep_speed: r.f32("sweepspeed", 1.0),
            circle_start_distance: r.f32("circlestartdistance", 5000.0),
            ignore_target_size: r.bool("ignoretargetsize", false),
            circle_rotation_speed: r.f32("circlerotationspeed", 1.0),
            dynamic_circle_rotation_speed: r.bool("dynamiccirclerotationspeed", false),
            circle_random_rotation_factor: r.f32("circlerandomrotationfactor", 0.0),
            circle_strike_distance_multiplier: r.f32("circlestrikedistancemultiplier", 5.0),
            circle_max_random_offset: r.f32("circlemaxrandomoffset", 0.0),
            conditionals: el.children_named("conditional").cloned().collect(),
            element: Some(el.clone()),
        }
    }

    /// A temporary entry (§11.2): defaults with a tag, state and priority.
    pub fn temporary(tag: &str, state: AiState, priority: f32) -> Self {
        let el = Element {
            name: "target".to_owned(),
            ..Element::default()
        };
        let mut errors = Vec::new();
        let mut t = Self::read(&el, &mut errors);
        t.tag = tag.to_lowercase();
        t.state = state;
        t.priority = priority;
        t.element = None;
        t
    }
}

/// Which rays look for walls (§2.1 `walltargetingmethod`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WallTargeting {
    /// Toward the selected target.
    pub target: bool,
    /// Along the collider's heading.
    pub heading: bool,
    /// Along the steering.
    pub steering: bool,
}

/// `<ai>` attributes and targets (§2.1).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // Fields mirror the attributes of §2.1.
pub struct AiParams {
    pub combat_strength: f32,
    pub sight: f32,
    pub hearing: f32,
    pub max_perception_distance: f32,
    pub aggression_hurt: f32,
    pub aggression_greed: f32,
    pub flee_health_threshold: f32,
    pub attack_when_provoked: bool,
    pub avoid_gunfire: bool,
    pub damage_threshold: f32,
    pub avoid_time: f32,
    pub min_flee_time: f32,
    pub aggressive_boarding: bool,
    pub enforce_aggressive_behavior_for_missions: bool,
    pub target_outer_walls: bool,
    pub random_attack: bool,
    pub can_open_doors: bool,
    pub use_pathfinding_to_get_inside: bool,
    pub keep_doors_closed: bool,
    pub avoid_abyss: bool,
    pub stay_in_abyss: bool,
    pub patrol_flooded: bool,
    pub patrol_dry: bool,
    pub idle_stand_still_interval: [f32; 2],
    pub idle_stand_still_duration: [f32; 2],
    pub start_aggression: f32,
    pub max_aggression: f32,
    pub aggression_cumulation: f32,
    pub wall_targeting: WallTargeting,
    pub play_dead_probability: f32,
    /// `target` and `targetpriority` children in document order.
    pub targets: Vec<TargetParams>,
    /// A `petbehavior` child exists (the character is a pet).
    pub pet: bool,
}

fn flags(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

impl AiParams {
    /// Reads `<ai>` (§2.1).
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "ai".to_owned(), errors);
        let method = flags(&r.string("walltargetingmethod", "Target"));
        let p = Self {
            combat_strength: r.f32("combatstrength", 1.0),
            sight: r.f32("sight", 1.0),
            hearing: r.f32("hearing", 1.0),
            max_perception_distance: r.f32("maxperceptiondistance", -1.0),
            aggression_hurt: r.f32("aggressionhurt", 100.0),
            aggression_greed: r.f32("aggressiongreed", 10.0),
            flee_health_threshold: r.f32("fleehealththreshold", 0.0),
            attack_when_provoked: r.bool("attackwhenprovoked", false),
            avoid_gunfire: r.bool("avoidgunfire", false),
            damage_threshold: r.f32("damagethreshold", 0.0),
            avoid_time: r.f32("avoidtime", 3.0),
            min_flee_time: r.f32("minfleetime", 20.0),
            aggressive_boarding: r.bool("aggressiveboarding", false),
            enforce_aggressive_behavior_for_missions: r
                .bool("enforceaggressivebehaviorformissions", true),
            target_outer_walls: r.bool("targetouterwalls", true),
            random_attack: r.bool("randomattack", false),
            can_open_doors: r.bool("canopendoors", false),
            use_pathfinding_to_get_inside: r.bool("usepathfindingtogetinside", false),
            keep_doors_closed: r.bool("keepdoorsclosed", false),
            avoid_abyss: r.bool("avoidabyss", true),
            stay_in_abyss: r.bool("stayinabyss", false),
            patrol_flooded: r.bool("patrolflooded", false),
            patrol_dry: r.bool("patroldry", false),
            idle_stand_still_interval: r.vec2("idlestandstillinterval", [0.0; 2]),
            idle_stand_still_duration: r.vec2("idlestandstillduration", [0.0; 2]),
            start_aggression: r.f32("startaggression", 0.0),
            max_aggression: r.f32("maxaggression", 100.0),
            aggression_cumulation: r.f32("aggressioncumulation", 0.0),
            wall_targeting: WallTargeting {
                target: method.iter().any(|m| m == "target"),
                heading: method.iter().any(|m| m == "heading"),
                steering: method.iter().any(|m| m == "steering"),
            },
            play_dead_probability: r.f32("playdeadprobability", 0.0),
            targets: Vec::new(),
            pet: el.child("petbehavior").is_some(),
        };
        let mut p = p;
        for c in &el.children {
            if c.is("target") || c.is("targetpriority") {
                let t = TargetParams::read(c, errors);
                if t.tag == "room" && t.ignore_target_inside {
                    errors.push(
                        "ai: target \"room\" with ignoretargetinside can never match".to_owned(),
                    );
                }
                p.targets.push(t);
            }
        }
        p
    }
}

/// `<latchonto>` (§15.1).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct LatchParams {
    pub attach_to_walls: bool,
    pub attach_to_sub: bool,
    pub attach_to_characters: bool,
    pub min_deattach_speed: f32,
    pub max_deattach_speed: f32,
    pub max_attach_duration: f32,
    pub cooldown: f32,
    pub damage_on_detach: f32,
    pub detach_stun: f32,
    pub local_attach_pos: [f32; 2],
    pub attach_limb_rotation: f32,
    pub weld: bool,
    pub freeze_when_latched: bool,
    /// Limb name or limb type; empty = the main limb.
    pub attach_limb: String,
}

impl LatchParams {
    /// Reads `<latchonto>`; the max detach speed is raised to the min.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "latchonto".to_owned(), errors);
        let min = r.f32("mindeattachspeed", 5.0);
        let max = r.f32("maxdeattachspeed", 8.0).max(min);
        Self {
            attach_to_walls: r.bool("attachtowalls", false),
            attach_to_sub: r.bool("attachtosub", false),
            attach_to_characters: r.bool("attachtocharacters", false),
            min_deattach_speed: min,
            max_deattach_speed: max,
            max_attach_duration: r.f32("maxattachduration", -1.0),
            cooldown: r.f32("cooldown", 2.0),
            damage_on_detach: r.f32("damageondetach", 0.0),
            detach_stun: r.f32("detachstun", 0.0),
            local_attach_pos: r.vec2("localattachpos", [0.0; 2]),
            attach_limb_rotation: r.f32("attachlimbrotation", 0.0),
            weld: r.bool("weld", true),
            freeze_when_latched: r.bool("freezewhenlatched", false),
            attach_limb: r.string("attachlimb", ""),
        }
    }
}

/// `<swarmbehavior>` (§16.1).
#[derive(Debug, Clone, PartialEq)]
pub struct SwarmParams {
    /// Minimum distance to the closest member (px).
    pub min_dist_from_closest: f32,
    /// Maximum distance from the centre (px).
    pub max_dist_from_center: f32,
    /// Cohesion, stored ÷ 10.
    pub cohesion: f32,
    /// Always active.
    pub force_active: bool,
}

impl SwarmParams {
    /// Reads the swarm element.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "swarmbehavior".to_owned(), errors);
        Self {
            min_dist_from_closest: r.f32("mindistfromclosest", 10.0),
            max_dist_from_center: r.f32("maxdistfromcenter", 1000.0),
            cohesion: r.f32("cohesion", 1.0) / 10.0,
            force_active: r.bool("forceactive", false),
        }
    }
}

/// What the enemy controller takes from the chosen `ai` element (§1.2) and
/// the parameters from the first one (§1.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EnemyAiDef {
    /// Parameters of the **first** `ai` element; `None` without any.
    pub params: Option<AiParams>,
    /// Latch block of the chosen element.
    pub latch: Option<LatchParams>,
    /// Swarm block of the chosen element.
    pub swarm: Option<SwarmParams>,
    /// Pet block of the chosen element.
    pub pet: Option<PetParams>,
    /// Content errors.
    pub errors: Vec<String>,
}

fn load_block(def: &mut EnemyAiDef, el: &Element) {
    let name = el.name.to_lowercase();
    match name.as_str() {
        "latchonto" => def.latch = Some(LatchParams::read(el, &mut def.errors)),
        "swarm" | "swarmbehavior" => def.swarm = Some(SwarmParams::read(el, &mut def.errors)),
        "petbehavior" => def.pet = Some(PetParams::read(el, &mut def.errors)),
        _ => {}
    }
}

/// Chooses the `ai` element of a character's main element (§1.2) with a
/// generator seeded from `seed` (`random.md` §6.2) and reads its blocks.
pub fn choose(main: &Element, seed: &str) -> EnemyAiDef {
    let mut def = EnemyAiDef::default();
    let ais: Vec<&Element> = main.children_named("ai").collect();
    let Some(first) = ais.first() else {
        def.errors.push("no AI element".to_owned());
        return def;
    };
    def.params = Some(AiParams::read(first, &mut def.errors));
    let mut rng = MtRandom::new(string_to_int(seed)).unwrap_or_else(|_| MtRandom::from_u32(0));
    let chosen = if ais.len() == 1 {
        ais[0]
    } else {
        let weights: Vec<f32> = ais
            .iter()
            .map(|a| {
                a.attr("commonness")
                    .and_then(|v| v.trim().parse::<f32>().ok())
                    .unwrap_or(1.0)
            })
            .collect();
        ais[weighted_index(&mut rng, &weights).unwrap_or(0)]
    };
    for c in &chosen.children {
        if c.is("chooserandom") {
            if !c.children.is_empty() {
                let n = c.children.len() as i32;
                let i = range_i32(&mut rng, 0, n).clamp(0, n - 1) as usize;
                load_block(&mut def, &c.children[i]);
            }
        } else {
            load_block(&mut def, c);
        }
    }
    def
}

/// Attack contexts (§2.3, §8.2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub enum AttackContext {
    #[default]
    Any,
    Water,
    Ground,
    Inside,
    Outside,
    NotDefined,
}

impl XmlEnum for AttackContext {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Any", Self::Any),
        ("Water", Self::Water),
        ("Ground", Self::Ground),
        ("Inside", Self::Inside),
        ("Outside", Self::Outside),
        ("NotDefined", Self::NotDefined),
    ];
    const KIND: &'static str = "AttackContext";
}

/// Hit detection (§9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub enum HitDetection {
    #[default]
    Distance,
    Contact,
    None,
}

impl XmlEnum for HitDetection {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Distance", Self::Distance),
        ("Contact", Self::Contact),
        ("None", Self::None),
    ];
    const KIND: &'static str = "HitDetection";
}

/// After-attack behaviours (§8.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub enum AfterAttack {
    #[default]
    FallBack,
    FallBackUntilCanAttack,
    FollowThrough,
    FollowThroughUntilCanAttack,
    FollowThroughWithoutObstacleAvoidance,
    IdleUntilCanAttack,
    Pursue,
    PursueIfCanAttack,
    Reverse,
    ReverseUntilCanAttack,
    Eat,
    Wait,
    WaitUntilCanAttack,
}

impl XmlEnum for AfterAttack {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("FallBack", Self::FallBack),
        ("FallBackUntilCanAttack", Self::FallBackUntilCanAttack),
        ("FollowThrough", Self::FollowThrough),
        (
            "FollowThroughUntilCanAttack",
            Self::FollowThroughUntilCanAttack,
        ),
        (
            "FollowThroughWithoutObstacleAvoidance",
            Self::FollowThroughWithoutObstacleAvoidance,
        ),
        ("IdleUntilCanAttack", Self::IdleUntilCanAttack),
        ("Pursue", Self::Pursue),
        ("PursueIfCanAttack", Self::PursueIfCanAttack),
        ("Reverse", Self::Reverse),
        ("ReverseUntilCanAttack", Self::ReverseUntilCanAttack),
        ("Eat", Self::Eat),
        ("Wait", Self::Wait),
        ("WaitUntilCanAttack", Self::WaitUntilCanAttack),
    ];
    const KIND: &'static str = "AIBehaviorAfterAttack";
}

/// Target type flags (§2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetTypes {
    /// `Any` (or nothing written).
    pub any: bool,
    /// `Character`.
    pub character: bool,
    /// `Structure`.
    pub structure: bool,
    /// `Item`.
    pub item: bool,
}

impl TargetTypes {
    /// Parses a comma-separated flag list.
    pub fn parse(value: &str) -> Self {
        let f = flags(value);
        let character = f.iter().any(|s| s == "character");
        let structure = f.iter().any(|s| s == "structure");
        let item = f.iter().any(|s| s == "item");
        Self {
            any: f.iter().any(|s| s == "any") || !(character || structure || item),
            character,
            structure,
            item,
        }
    }
}

/// The AI fields of a limb `<attack>` (§2.3).
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)] // Fields mirror the attributes of §2.3.
pub struct LimbAttackAi {
    pub context: AttackContext,
    pub target_type: TargetTypes,
    pub target_limb_type: LimbType,
    pub hit_detection: HitDetection,
    pub range: f32,
    pub damage_range: f32,
    pub duration: f32,
    pub cooldown: f32,
    pub secondary_cooldown: f32,
    pub cooldown_random_factor: f32,
    pub after_attack: AfterAttack,
    pub after_attack_delay: f32,
    pub after_attack_secondary: AfterAttack,
    pub after_attack_secondary_delay: f32,
    pub reverse: bool,
    pub retreat: bool,
    pub snap_rope_on_new_attack: bool,
    pub full_speed_after_attack: bool,
    pub ranged: bool,
    pub min_range: f32,
    pub min_preferred_range: f32,
    pub required_angle: f32,
    pub required_angle_to_shoot: f32,
    pub avoid_friendly_fire: bool,
    /// `aimrotationtorque`: how hard the aiming limbs turn to the target.
    pub aim_rotation_torque: f32,
    /// `swayamount`, `swayfrequency`: a held weapon sways while aiming.
    pub sway_amount: f32,
    pub sway_frequency: f32,
    /// `aimwithlimbs` (ragdoll limb indices; the old `rotationlimbindex`
    /// counts as one).
    pub aim_with_limbs: Vec<i32>,
    pub priority: f32,
    pub priority_ignores_distance: bool,
    pub blink: bool,
    pub root_force_world_start: [f32; 2],
    pub root_force_world_middle: [f32; 2],
    pub root_force_world_end: [f32; 2],
    pub root_transition_easing: String,
    pub force: f32,
    pub torque: f32,
    pub apply_force_on_limbs: Vec<i32>,
    pub apply_forces_only_once: bool,
    pub submarine_impact_multiplier: f32,
    /// `<conditional>` children.
    pub conditionals: Vec<Element>,
}

impl LimbAttackAi {
    /// Reads the AI fields of an attack element (case duplicates: the later
    /// attribute wins).
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, "attack".to_owned(), errors);
        let limbs = r
            .string("applyforceonlimbs", "")
            .split(',')
            .filter_map(|s| s.trim().parse::<i32>().ok())
            .collect();
        let mut aim_with_limbs: Vec<i32> = r
            .string("aimwithlimbs", "")
            .split(',')
            .filter_map(|s| s.trim().parse::<i32>().ok())
            .collect();
        aim_with_limbs.extend(
            el.attr("rotationlimbindex")
                .and_then(|v| v.trim().parse::<i32>().ok())
                .filter(|&i| i > -1),
        );
        Self {
            context: r.enumeration("context", AttackContext::Any),
            target_type: TargetTypes::parse(&r.string("targettype", "Any")),
            target_limb_type: r.enumeration("targetlimbtype", LimbType::None),
            hit_detection: r.enumeration("hitdetectiontype", HitDetection::Distance),
            range: r.f32("range", 0.0),
            damage_range: r.f32("damagerange", 0.0),
            duration: r.f32("duration", 0.25),
            cooldown: r.f32("cooldown", 5.0),
            secondary_cooldown: r.f32("secondarycooldown", 0.0),
            cooldown_random_factor: r.f32("cooldownrandomfactor", 0.0),
            after_attack: r.enumeration("afterattack", AfterAttack::FallBack),
            after_attack_delay: r.f32("afterattackdelay", 0.0),
            after_attack_secondary: r.enumeration("afterattacksecondary", AfterAttack::FallBack),
            after_attack_secondary_delay: r.f32("afterattacksecondarydelay", 0.0),
            reverse: r.bool("reverse", false),
            retreat: r.bool("retreat", false),
            snap_rope_on_new_attack: r.bool("snapropeonnewattack", true),
            full_speed_after_attack: r.bool("fullspeedafterattack", false),
            ranged: r.bool("ranged", false),
            min_range: r.f32("minrange", 0.0),
            min_preferred_range: r.f32("minpreferredrange", 100.0),
            required_angle: r.f32("requiredangle", 20.0),
            required_angle_to_shoot: r.f32("requiredangletoshoot", 0.0),
            avoid_friendly_fire: r.bool("avoidfriendlyfire", false),
            aim_rotation_torque: r.f32("aimrotationtorque", 0.0),
            sway_amount: r.f32("swayamount", 0.0),
            sway_frequency: r.f32("swayfrequency", 5.0),
            aim_with_limbs,
            priority: r.f32("priority", 0.0),
            priority_ignores_distance: r.bool("priorityignoresdistance", false),
            blink: r.bool("blink", false),
            root_force_world_start: r.vec2("rootforceworldstart", [0.0; 2]),
            root_force_world_middle: r.vec2("rootforceworldmiddle", [0.0; 2]),
            root_force_world_end: r.vec2("rootforceworldend", [0.0; 2]),
            root_transition_easing: r.string("roottransitioneasing", "Linear"),
            force: r.f32("force", 0.0),
            torque: r.f32("torque", 0.0),
            apply_force_on_limbs: limbs,
            apply_forces_only_once: r.bool("applyforcesonlyonce", false),
            submarine_impact_multiplier: r.f32("submarineimpactmultiplier", 1.0),
            conditionals: el.children_named("conditional").cloned().collect(),
        }
    }

    /// The root-motion end force is longer than 1 (§8.2).
    pub fn root_motion(&self) -> bool {
        let e = self.root_force_world_end;
        (e[0] * e[0] + e[1] * e[1]).sqrt() > 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    #[test]
    fn defaults_and_case_insensitive_names() {
        let doc = Document::parse(
            r#"<Character><AI CombatStrength="100" avoidgunfire="True" DamageThreshold="10">
                 <target tag="Human" state="attack" priority="80"/>
                 <targetpriority tag="wall" state="Attack" priority="15"/>
                 <chooserandom><latchonto attachtosub="true"/><latchonto attachtosub="false"/></chooserandom>
                 <SwarmBehavior cohesion="0.5"/>
               </AI></Character>"#,
        )
        .unwrap();
        let d = choose(&doc.root, "seed");
        let p = d.params.as_ref().unwrap();
        assert_eq!(p.combat_strength, 100.0);
        assert!(p.avoid_gunfire);
        assert_eq!(p.damage_threshold, 10.0);
        assert_eq!(p.sight, 1.0);
        assert_eq!(p.avoid_time, 3.0);
        assert_eq!(p.min_flee_time, 20.0);
        assert!(p.target_outer_walls && p.avoid_abyss);
        assert!(p.wall_targeting.target && !p.wall_targeting.heading);
        assert_eq!(p.targets.len(), 2);
        assert_eq!(p.targets[0].tag, "human");
        assert_eq!(p.targets[0].state, AiState::Attack);
        assert_eq!(p.targets[0].group_radius, 1500.0);
        assert_eq!(p.targets[1].tag, "wall");
        assert!(d.latch.is_some(), "one chooserandom branch is loaded");
        let s = d.swarm.unwrap();
        assert!((s.cohesion - 0.05).abs() < 1e-6);
        assert_eq!(s.min_dist_from_closest, 10.0);
    }

    #[test]
    fn first_ai_element_gives_the_targets() {
        let doc = Document::parse(
            r#"<C><ai sight="2"><target tag="a"/></ai><ai sight="3" commonness="100"><target tag="b"/><latchonto/></ai></C>"#,
        )
        .unwrap();
        let d = choose(&doc.root, "x");
        assert_eq!(d.params.as_ref().unwrap().sight, 2.0);
        assert_eq!(d.params.as_ref().unwrap().targets[0].tag, "a");
    }

    #[test]
    fn chooserandom_is_deterministic_per_seed() {
        let doc = Document::parse(
            r#"<C><ai><chooserandom><latchonto attachtosub="true"/><latchonto attachtosub="false"/></chooserandom></ai></C>"#,
        )
        .unwrap();
        let a = choose(&doc.root, "abc");
        let b = choose(&doc.root, "abc");
        assert_eq!(a.latch, b.latch);
        let mut seen = [false; 2];
        for s in 0..40 {
            let d = choose(&doc.root, &format!("seed{s}"));
            seen[usize::from(d.latch.unwrap().attach_to_sub)] = true;
        }
        assert_eq!(seen, [true, true], "both branches occur");
    }

    #[test]
    fn no_ai_element_is_an_error() {
        let doc = Document::parse("<C/>").unwrap();
        let d = choose(&doc.root, "x");
        assert!(d.params.is_none());
        assert_eq!(d.errors.len(), 1);
    }

    #[test]
    fn attack_fields_and_later_duplicate() {
        let doc = Document::parse(
            r#"<attack context="Ground" targettype="Character, Item" range="100" AfterAttackDelay="0.5" afterattackdelay="0" afterattack="ReverseUntilCanAttack" rootforceworldend="10,-50" targetlimbtype="Torso"/>"#,
        )
        .unwrap();
        let mut e = Vec::new();
        let a = LimbAttackAi::read(&doc.root, &mut e);
        assert_eq!(a.context, AttackContext::Ground);
        assert!(a.target_type.character && a.target_type.item && !a.target_type.any);
        assert_eq!(
            a.after_attack_delay, 0.0,
            "later duplicate wins (§22 item 24)"
        );
        assert_eq!(a.after_attack, AfterAttack::ReverseUntilCanAttack);
        assert_eq!(a.cooldown, 5.0);
        assert_eq!(a.duration, 0.25);
        assert!(a.root_motion());
        assert_eq!(a.target_limb_type, LimbType::Torso);
        let d = LimbAttackAi::read(&Document::parse("<attack/>").unwrap().root, &mut e);
        assert!(d.target_type.any);
        assert_eq!(d.hit_detection, HitDetection::Distance);
    }
}
