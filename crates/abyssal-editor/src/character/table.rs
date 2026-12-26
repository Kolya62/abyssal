// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The fields of character, ragdoll and animation files, by element, in the
//! order the panel lists them.
//! Rules: `docs/specs/character-editor/fields.md` §A, §C. Made from the tables there; change both together.

use super::field::Field;
use crate::catalogue::Type;

const LIMBS: [&str; 19] = [
    "None",
    "LeftHand",
    "RightHand",
    "LeftArm",
    "RightArm",
    "LeftForearm",
    "RightForearm",
    "LeftLeg",
    "RightLeg",
    "LeftFoot",
    "RightFoot",
    "Head",
    "Torso",
    "Tail",
    "Legs",
    "RightThigh",
    "LeftThigh",
    "Waist",
    "Jaw",
];
const ENTER: [&str; 3] = ["False", "True", "Partial"];
const BODIES: [&str; 3] = ["Static", "Kinematic", "Dynamic"];
const EASING: [&str; 6] = [
    "Linear",
    "Smooth",
    "Smoother",
    "EaseIn",
    "EaseOut",
    "Exponential",
];
/// The types of animation files.
pub const MOVES: [&str; 6] = [
    "NotDefined",
    "Walk",
    "Run",
    "SwimSlow",
    "SwimFast",
    "Crouch",
];
const CURVES: [&str; 4] = ["None", "Sine", "Noise", "Circle"];
const BLEND: [&str; 3] = ["Add", "Multiply", "Override"];
const SOUNDS: [&str; 6] = ["Idle", "Attack", "Die", "Damage", "Happy", "Unhappy"];
const HITS: [&str; 3] = ["Distance", "Contact", "None"];
const CONTEXTS: [&str; 6] = ["Any", "Water", "Ground", "Inside", "Outside", "NotDefined"];
const AFTER: [&str; 13] = [
    "FallBack",
    "FallBackUntilCanAttack",
    "PursueIfCanAttack",
    "Pursue",
    "Eat",
    "FollowThrough",
    "FollowThroughWithoutObstacleAvoidance",
    "FollowThroughUntilCanAttack",
    "IdleUntilCanAttack",
    "Reverse",
    "ReverseUntilCanAttack",
    "Wait",
    "WaitUntilCanAttack",
];
const TARGETS: [&str; 4] = ["Any", "Character", "Structure", "Item"];
const STATES: [&str; 18] = [
    "Idle",
    "Attack",
    "Escape",
    "Eat",
    "Flee",
    "Avoid",
    "Aggressive",
    "PassiveAggressive",
    "Protect",
    "Observe",
    "Freeze",
    "Follow",
    "GoTo",
    "FleeTo",
    "Patrol",
    "PlayDead",
    "HideTo",
    "Hiding",
];
const PATTERNS: [&str; 3] = ["Straight", "Sweep", "Circle"];
const WALLS: [&str; 3] = ["Target", "Heading", "Steering"];
const IDLE: [&str; 5] = ["Patrol", "Passive", "StayInHull", "Active", "Undefined"];

/// Character file root (the Character element; for an override file its first child).
pub static CHARACTER: [Field; 52] = [
    Field::new("SpeciesName", Type::Identifier, ""),
    Field::new("Tags", Type::Text, ""),
    Field::new("SpeciesTranslationOverride", Type::Identifier, ""),
    Field::new("DisplayName", Type::Text, ""),
    Field::new("Group", Type::Identifier, ""),
    Field::new("Humanoid", Type::Bool, "False").read_only(),
    Field::new("HasInfo", Type::Bool, "False").read_only(),
    Field::new("CanInteract", Type::Bool, "False"),
    Field::new("CanClimb", Type::Bool, "True"),
    Field::new("ForceSlowClimbing", Type::Bool, "False"),
    Field::new("Husk", Type::Bool, "False"),
    Field::new("HuskedSpecies", Type::Identifier, ""),
    Field::new("NonHuskedSpecies", Type::Identifier, ""),
    Field::new("UseHuskAppendage", Type::Bool, "False"),
    Field::new("NeedsAir", Type::Bool, "False"),
    Field::new("NeedsWater", Type::Bool, "False"),
    Field::new("UseHumanAI", Type::Bool, "False").hidden(),
    Field::new("HumanAIIdleBehavior", Type::Choice(&IDLE), "Undefined"),
    Field::new("ForceOffensiveCombatBehavior", Type::Bool, "False").read_only(),
    Field::new("IsMachine", Type::Bool, "False"),
    Field::new("CanSpeak", Type::Bool, "False").not_saved(),
    Field::new("ShowHealthBar", Type::Bool, "True"),
    Field::new("UseBossHealthBar", Type::Bool, "False"),
    Field::new("Noise", Type::Float, "100").range(0.0, 100000.0),
    Field::new("Visibility", Type::Float, "100").range(0.0, 100000.0),
    Field::new("BloodDecal", Type::Identifier, "blood"),
    Field::new("BleedParticleAir", Type::Text, "blooddrop"),
    Field::new("BleedParticleWater", Type::Text, "waterblood"),
    Field::new("BleedParticleMultiplier", Type::Float, "1"),
    Field::new("CanEat", Type::Bool, "True"),
    Field::new("EatingSpeed", Type::Float, "10")
        .range(1.0, 1000.0)
        .step(1.0),
    Field::new("UsePathFinding", Type::Bool, "True"),
    Field::new("PathFinderPriority", Type::Float, "1").range(0.0, 1.0),
    Field::new("HideInSonar", Type::Bool, "False"),
    Field::new("HideInThermalGoggles", Type::Bool, "False"),
    Field::new("SonarDisruption", Type::Float, "0"),
    Field::new("DistantSonarRange", Type::Float, "0"),
    Field::new("DisableDistance", Type::Float, "25000").range(10000.0, 100000.0),
    Field::new("SimplePhysicsDistanceIndoors", Type::Float, "2000").range(10000.0, 100000.0),
    Field::new("SimplePhysicsDistanceOutdoors", Type::Float, "10000").range(10000.0, 100000.0),
    Field::new("SimplePhysicsDistanceOffscreen", Type::Float, "-1"),
    Field::new("SoundInterval", Type::Float, "10").range(1.0, 100.0),
    Field::new("DrawLast", Type::Bool, "False"),
    Field::new("AITurretPriority", Type::Float, "1"),
    Field::new("AISlowTurretPriority", Type::Float, "1"),
    Field::new("DeconstructTimeMultiplier", Type::Float, "1").range(0.01, 100.0),
    Field::new("DeadBuoyancyMultiplier", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("DespawnContainer", Type::Identifier, ""),
    Field::new("MusicType", Type::Identifier, "monster"),
    Field::new("MusicCommonness", Type::Float, "1"),
    Field::new("MusicRangeMultiplier", Type::Float, "1"),
    Field::new("UnlockKillAchievementForWholeCrew", Type::Bool, "False").hidden(),
];

/// Health.
pub static HEALTH: [Field; 17] = [
    Field::new("Vitality", Type::Float, "100").range(1.0, 10000.0),
    Field::new("DoesBleed", Type::Bool, "True"),
    Field::new("CrushDepth", Type::Float, "Infinity").range(0.0, f32::INFINITY),
    Field::new("UseHealthWindow", Type::Bool, "False").hidden(),
    Field::new("BleedingReduction", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("BurnReduction", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("ConstantHealthRegeneration", Type::Float, "0")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("HealthRegenerationWhenEating", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("StunImmunity", Type::Bool, "False"),
    Field::new("PoisonImmunity", Type::Bool, "False"),
    Field::new("PoisonVulnerability", Type::Float, "1").range(0.0, 1000.0),
    Field::new("EmpVulnerability", Type::Float, "0"),
    Field::new("ApplyMovementPenalties", Type::Bool, "True"),
    Field::new("DieFromBeheading", Type::Bool, "True"),
    Field::new("AllowSeveringLegs", Type::Bool, "False"),
    Field::new("ApplyAfflictionColors", Type::Bool, "False"),
    Field::new("Immunities", Type::Text, ""),
];

/// Ai.
pub static AI: [Field; 30] = [
    Field::new("CombatStrength", Type::Float, "1"),
    Field::new("Sight", Type::Float, "1").range(0.0, 10.0),
    Field::new("Hearing", Type::Float, "1").range(0.0, 10.0),
    Field::new("MaxPerceptionDistance", Type::Float, "-1"),
    Field::new("AggressionHurt", Type::Float, "100").range(-1000.0, 1000.0),
    Field::new("AggressionGreed", Type::Float, "10").range(0.0, 1000.0),
    Field::new("FleeHealthThreshold", Type::Float, "0").range(0.0, 100.0),
    Field::new("AttackWhenProvoked", Type::Bool, "False"),
    Field::new("AvoidGunfire", Type::Bool, "False"),
    Field::new("DamageThreshold", Type::Float, "0").range(0.0, 1000.0),
    Field::new("AvoidTime", Type::Float, "3").range(0.0, 100.0),
    Field::new("MinFleeTime", Type::Float, "20").range(0.0, 100.0),
    Field::new("AggressiveBoarding", Type::Bool, "False"),
    Field::new("EnforceAggressiveBehaviorForMissions", Type::Bool, "True"),
    Field::new("TargetOuterWalls", Type::Bool, "True"),
    Field::new("RandomAttack", Type::Bool, "False"),
    Field::new("CanOpenDoors", Type::Bool, "False"),
    Field::new("UsePathFindingToGetInside", Type::Bool, "False"),
    Field::new("KeepDoorsClosed", Type::Bool, "False"),
    Field::new("AvoidAbyss", Type::Bool, "True"),
    Field::new("StayInAbyss", Type::Bool, "False"),
    Field::new("PatrolFlooded", Type::Bool, "False"),
    Field::new("PatrolDry", Type::Bool, "False"),
    Field::new("IdleStandStillInterval", Type::Vector, "0,0"),
    Field::new("IdleStandStillDuration", Type::Vector, "0,0"),
    Field::new("StartAggression", Type::Float, "0"),
    Field::new("MaxAggression", Type::Float, "100"),
    Field::new("AggressionCumulation", Type::Float, "0"),
    Field::new("WallTargetingMethod", Type::Choice(&WALLS), "Target"),
    Field::new("PlayDeadProbability", Type::Float, "0"),
];

/// Ai → target.
pub static TARGET: [Field; 34] = [
    Field::new("Tag", Type::Identifier, ""),
    Field::new("State", Type::Choice(&STATES), "Idle"),
    Field::new("Priority", Type::Float, "0")
        .range(0.0, 1000.0)
        .digits(0)
        .step(1.0),
    Field::new("ReactDistance", Type::Float, "0")
        .range(0.0, f32::INFINITY)
        .digits(0)
        .step(10.0),
    Field::new("AttackDistance", Type::Float, "0")
        .range(0.0, f32::INFINITY)
        .digits(0)
        .step(10.0),
    Field::new("Timer", Type::Float, "0"),
    Field::new("IgnoreContained", Type::Bool, "False"),
    Field::new("IgnoreInside", Type::Bool, "False"),
    Field::new("IgnoreOutside", Type::Bool, "False"),
    Field::new("IgnoreTargetInside", Type::Bool, "False"),
    Field::new("IgnoreTargetOutside", Type::Bool, "False"),
    Field::new("IgnoreIfNotInSameSub", Type::Bool, "False"),
    Field::new("IgnoreIncapacitated", Type::Bool, "False"),
    Field::new("MinGroupSize", Type::Int, "0").range(0.0, 100.0),
    Field::new("MaxGroupSize", Type::Int, "0").range(0.0, 100.0),
    Field::new("GroupRadius", Type::Float, "1500")
        .range(0.0, 20000.0)
        .digits(0)
        .step(10.0),
    Field::new("Threshold", Type::Float, "0"),
    Field::new("ThresholdMin", Type::Float, "-1"),
    Field::new("ThresholdMax", Type::Float, "-1"),
    Field::new("PerceptionDistanceMultiplier", Type::Float, "1"),
    Field::new("MaxPerceptionDistance", Type::Float, "-1"),
    Field::new("Offset", Type::Vector, "0.0, 0.0"),
    Field::new("AttackPattern", Type::Choice(&PATTERNS), "Straight"),
    Field::new("PrioritizeSubCenter", Type::Bool, "False"),
    Field::new("SweepDistance", Type::Float, "0")
        .range(0.0, 10000.0)
        .digits(0)
        .step(1.0),
    Field::new("SweepStrength", Type::Float, "10")
        .range(0.0, 100.0)
        .step(1.0),
    Field::new("SweepSpeed", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.1),
    Field::new("CircleStartDistance", Type::Float, "5000").range(0.0, 20000.0),
    Field::new("IgnoreTargetSize", Type::Bool, "False").hidden(),
    Field::new("CircleRotationSpeed", Type::Float, "1").range(0.0, 100.0),
    Field::new("DynamicCircleRotationSpeed", Type::Bool, "False"),
    Field::new("CircleRandomRotationFactor", Type::Float, "0").range(0.0, 1.0),
    Field::new("CircleStrikeDistanceMultiplier", Type::Float, "5").range(0.0, 10.0),
    Field::new("CircleMaxRandomOffset", Type::Float, "0").range(0.0, 50.0),
];

/// Bloodemitter, gibemitter, damageemitter.
pub static EMITTER: [Field; 12] = [
    Field::new("Particle", Type::Text, ""),
    Field::new("AngleMin", Type::Float, "0")
        .range(-360.0, 360.0)
        .digits(0),
    Field::new("AngleMax", Type::Float, "0")
        .range(-360.0, 360.0)
        .digits(0),
    Field::new("ScaleMin", Type::Float, "1")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("ScaleMax", Type::Float, "1")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("VelocityMin", Type::Float, "0")
        .range(0.0, 10000.0)
        .digits(0),
    Field::new("VelocityMax", Type::Float, "0")
        .range(0.0, 10000.0)
        .digits(0),
    Field::new("EmitInterval", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("ParticlesPerSecond", Type::Int, "0").range(0.0, 1000.0),
    Field::new("ParticleAmount", Type::Int, "0").range(0.0, 1000.0),
    Field::new("HighQualityCollisionDetection", Type::Bool, "False"),
    Field::new("CopyEntityAngle", Type::Bool, "False"),
];

/// Sound (character file).
pub static SOUND: [Field; 5] = [
    Field::new("File", Type::Text, ""),
    Field::new("State", Type::Choice(&SOUNDS), "Idle"),
    Field::new("Range", Type::Float, "1000").range(0.0, 10000.0),
    Field::new("Volume", Type::Float, "1").range(0.0, 2.0),
    Field::new("Tags", Type::Text, ""),
];

/// Inventory.
pub static INVENTORY: [Field; 3] = [
    Field::new("Slots", Type::Text, "Any, Any"),
    Field::new("AccessibleWhenAlive", Type::Bool, "False"),
    Field::new("Commonness", Type::Float, "1").range(0.0, 1.0),
];

/// Inventory → item.
pub static INVENTORY_ITEM: [Field; 1] = [Field::new("Identifier", Type::Text, "")];

/// Ragdoll file root.
pub static RAGDOLL: [Field; 13] = [
    Field::new("Texture", Type::Text, ""),
    Field::new("Color", Type::Color, "255,255,255,255"),
    Field::new("SpritesheetOrientation", Type::Float, "0"),
    Field::new("LimbScale", Type::Float, "1")
        .range(0.1, 2.0)
        .digits(3),
    Field::new("JointScale", Type::Float, "1")
        .range(0.1, 2.0)
        .digits(3),
    Field::new("TextureScale", Type::Float, "1")
        .hidden()
        .not_saved(),
    Field::new("SourceRectScale", Type::Float, "1")
        .hidden()
        .not_saved(),
    Field::new("ColliderHeightFromFloor", Type::Float, "45").range(0.0, 1000.0),
    Field::new("ImpactTolerance", Type::Float, "50").range(0.0, 1000.0),
    Field::new("CanEnterSubmarine", Type::Choice(&ENTER), "True"),
    Field::new("CanWalk", Type::Bool, "True"),
    Field::new("Draggable", Type::Bool, "True"),
    Field::new("MainLimb", Type::Choice(&LIMBS), "Torso"),
];

/// Collider.
pub static COLLIDER: [Field; 5] = [
    Field::new("Name", Type::Text, ""),
    Field::new("Radius", Type::Float, "0").range(0.0, 2048.0),
    Field::new("Height", Type::Float, "0").range(0.0, 2048.0),
    Field::new("Width", Type::Float, "0").range(0.0, 2048.0),
    Field::new("BodyType", Type::Choice(&BODIES), "Dynamic"),
];

/// Limb.
pub static LIMB: [Field; 58] = [
    Field::new("Name", Type::Text, ""),
    Field::new("ID", Type::Int, "-1").read_only(),
    Field::new("Type", Type::Choice(&LIMBS), "None"),
    Field::new("SecondaryType", Type::Choice(&LIMBS), "None"),
    Field::new("Notes", Type::Text, ""),
    Field::new("Scale", Type::Float, "1").digits(2),
    Field::new("Flip", Type::Bool, "True"),
    Field::new("MirrorVertically", Type::Bool, "False"),
    Field::new("MirrorHorizontally", Type::Bool, "False"),
    Field::new("Hide", Type::Bool, "False"),
    Field::new("SpriteOrientation", Type::Float, "NaN")
        .digits(0)
        .step(90.0),
    Field::new("InheritLimbDepth", Type::Choice(&LIMBS), "None").hidden(),
    Field::new("SteerForce", Type::Float, "0").range(0.0, 500.0),
    Field::new("Radius", Type::Float, "0").range(0.0, 2048.0),
    Field::new("Height", Type::Float, "0").range(0.0, 2048.0),
    Field::new("Width", Type::Float, "0").range(0.0, 2048.0),
    Field::new("Density", Type::Float, "10")
        .range(0.01, 100.0)
        .digits(2),
    Field::new("IgnoreCollisions", Type::Bool, "False"),
    Field::new("AngularDamping", Type::Float, "7"),
    Field::new("AttackPriority", Type::Float, "1").range(0.1, 10.0),
    Field::new("PullPos", Type::Vector, "0, 0"),
    Field::new("StepOffset", Type::Vector, "0, 0"),
    Field::new("RefJoint", Type::Int, "-1"),
    Field::new("MouthPos", Type::Vector, "0, 0")
        .range(-10.0, 10.0)
        .digits(2),
    Field::new("EatTorque", Type::Float, "50"),
    Field::new("EatImpulse", Type::Float, "2"),
    Field::new("ConstantTorque", Type::Float, "0"),
    Field::new("ConstantAngle", Type::Float, "0"),
    Field::new("IgnoreConstantAngle", Type::Bool, "False"),
    Field::new("OnlyApplyConstantTorqueWhenMoving", Type::Bool, "False"),
    Field::new("AttackForceMultiplier", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("MinSeveranceDamage", Type::Float, "1")
        .range(0.0, 1000.0)
        .digits(0),
    Field::new("MinSeveranceDamageBelowZeroVitality", Type::Float, "-1")
        .range(0.0, 1000.0)
        .digits(0),
    Field::new("CanBeSeveredAlive", Type::Bool, "True"),
    Field::new("IsAmputable", Type::Bool, "False"),
    Field::new("SeveredFadeOutTime", Type::Float, "10")
        .range(0.0, 100.0)
        .step(1.0),
    Field::new("ApplyTailAngle", Type::Bool, "False"),
    Field::new("ApplySineMovement", Type::Bool, "False"),
    Field::new("SineFrequencyMultiplier", Type::Float, "1")
        .digits(2)
        .step(0.1),
    Field::new("SineAmplitudeMultiplier", Type::Float, "1")
        .digits(2)
        .step(0.1),
    Field::new("BlinkFrequency", Type::Float, "0").step(1.0),
    Field::new("BlinkDurationIn", Type::Float, "0.2")
        .range(0.01, 10.0)
        .digits(2)
        .step(1.0),
    Field::new("BlinkDurationOut", Type::Float, "0.5")
        .range(0.01, 10.0)
        .digits(2)
        .step(1.0),
    Field::new("BlinkHoldTime", Type::Float, "0")
        .digits(2)
        .step(1.0),
    Field::new("BlinkRotationIn", Type::Float, "0")
        .digits(0)
        .step(1.0),
    Field::new("BlinkRotationOut", Type::Float, "45")
        .digits(0)
        .step(1.0),
    Field::new("BlinkForce", Type::Float, "50"),
    Field::new("OnlyBlinkInWater", Type::Bool, "False"),
    Field::new("UseTextureOffsetForBlinking", Type::Bool, "False"),
    Field::new("BlinkTextureOffsetIn", Type::Vector, "0.5, 0.5")
        .range(0.0, 1.0)
        .digits(2),
    Field::new("BlinkTextureOffsetOut", Type::Vector, "0.5, 0.5")
        .range(0.0, 1.0)
        .digits(2),
    Field::new("BlinkTransitionIn", Type::Choice(&EASING), "Linear"),
    Field::new("BlinkTransitionOut", Type::Choice(&EASING), "Linear"),
    Field::new("HealthIndex", Type::Int, "0").hidden(),
    Field::new("Friction", Type::Float, "0.3").hidden(),
    Field::new("Restitution", Type::Float, "0.05").hidden(),
    Field::new("CanEnterSubmarine", Type::Bool, "True"),
    Field::new("InheritHiding", Type::Choice(&LIMBS), "None"),
];

/// Sprite, deformablesprite, decorativesprite (common sprite fields).
pub static SPRITE: [Field; 8] = [
    Field::new("SourceRect", Type::Rect, "0, 0, 0, 0"),
    Field::new("Origin", Type::Vector, "0.5, 0.5").digits(3),
    Field::new("Depth", Type::Float, "0")
        .range(0.0, 1.0)
        .digits(3),
    Field::new("Texture", Type::Text, ""),
    Field::new("IgnoreTint", Type::Bool, "False"),
    Field::new("Color", Type::Color, "255,255,255,255"),
    Field::new("DeadColor", Type::Color, "255,255,255,255"),
    Field::new("DeadColorTime", Type::Float, "0").range(0.0, 10.0),
];

/// Joint.
pub static JOINT: [Field; 16] = [
    Field::new("Name", Type::Text, ""),
    Field::new("Limb1", Type::Int, "-1"),
    Field::new("Limb2", Type::Int, "-1"),
    Field::new("Limb1Anchor", Type::Vector, "1.0, 1.0"),
    Field::new("Limb2Anchor", Type::Vector, "1.0, 1.0"),
    Field::new("CanBeSevered", Type::Bool, "True"),
    Field::new("CanBeSeveredAlive", Type::Bool, "True"),
    Field::new("SeveranceProbabilityModifier", Type::Float, "0")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.1),
    Field::new("BreakSound", Type::Text, "gore"),
    Field::new("LimitEnabled", Type::Bool, "True"),
    Field::new("UpperLimit", Type::Float, "0"),
    Field::new("LowerLimit", Type::Float, "0"),
    Field::new("Stiffness", Type::Float, "0.25"),
    Field::new("Scale", Type::Float, "1").digits(2),
    Field::new("WeldJoint", Type::Bool, "False")
        .read_only()
        .not_saved(),
    Field::new("ClockWiseRotation", Type::Bool, "False"),
];

/// Limb → sound.
pub static LIMB_SOUND: [Field; 2] = [
    Field::new("Tag", Type::Text, ""),
    Field::new("Volume", Type::Float, "1"),
];

/// Limb → lightsource.
pub static LIGHT: [Field; 11] = [
    Field::new("Color", Type::Color, "255,255,255,255"),
    Field::new("Range", Type::Float, "100").range(0.0, 2048.0),
    Field::new("Scale", Type::Float, "1")
        .range(0.01, 100.0)
        .digits(2)
        .step(0.1),
    Field::new("Offset", Type::Vector, "0, 0")
        .range(-1000.0, 1000.0)
        .step(1.0),
    Field::new("Rotation", Type::Float, "0")
        .range(-360.0, 360.0)
        .digits(0)
        .step(1.0),
    Field::new("Directional", Type::Bool, "False").hidden(),
    Field::new("Flicker", Type::Float, "0").not_saved(),
    Field::new("FlickerSpeed", Type::Float, "1").not_saved(),
    Field::new("PulseFrequency", Type::Float, "0"),
    Field::new("PulseAmount", Type::Float, "0")
        .range(0.0, 1.0)
        .digits(2),
    Field::new("BlinkFrequency", Type::Float, "0"),
];

/// Lightsource → lighttexture.
pub static LIGHT_TEXTURE: [Field; 3] = [
    Field::new(
        "Texture",
        Type::Text,
        "Content/Lights/pointlight_bright.png",
    ),
    Field::new("Origin", Type::Vector, "0.5, 0.5").digits(2),
    Field::new("Size", Type::Vector, "1.0, 1.0").digits(2),
];

/// Limb → attack.
pub static ATTACK: [Field; 54] = [
    Field::new("Context", Type::Choice(&CONTEXTS), "Any"),
    Field::new("TargetType", Type::Flags(&TARGETS), "Any"),
    Field::new("TargetLimbType", Type::Choice(&LIMBS), "None"),
    Field::new("HitDetectionType", Type::Choice(&HITS), "Distance"),
    Field::new("AfterAttack", Type::Choice(&AFTER), "FallBack"),
    Field::new("AfterAttackDelay", Type::Float, "0"),
    Field::new("AfterAttackSecondary", Type::Choice(&AFTER), "FallBack"),
    Field::new("AfterAttackSecondaryDelay", Type::Float, "0"),
    Field::new("Reverse", Type::Bool, "False"),
    Field::new("SnapRopeOnNewAttack", Type::Bool, "True"),
    Field::new("Retreat", Type::Bool, "False"),
    Field::new("Range", Type::Float, "0").range(0.0, 10000.0),
    Field::new("DamageRange", Type::Float, "0").range(0.0, 10000.0),
    Field::new("MinRange", Type::Float, "0").range(0.0, 10000.0),
    Field::new("MinPreferredRange", Type::Float, "100").range(0.0, 10000.0),
    Field::new("Duration", Type::Float, "0.25")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("CoolDown", Type::Float, "5")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("SecondaryCoolDown", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2),
    Field::new("CoolDownRandomFactor", Type::Float, "0")
        .range(0.0, 1.0)
        .digits(2),
    Field::new("FullSpeedAfterAttack", Type::Bool, "False"),
    Field::new("StructureDamage", Type::Float, "0").range(0.0, 10000.0),
    Field::new("CreateWallDamageProjectiles", Type::Bool, "False"),
    Field::new("EmitStructureDamageParticles", Type::Bool, "True"),
    Field::new("ItemDamage", Type::Float, "0").range(0.0, 1000.0),
    Field::new("Penetration", Type::Float, "0").range(0.0, 1.0),
    Field::new("LevelWallDamage", Type::Float, "0").range(0.0, 1000.0),
    Field::new("Ranged", Type::Bool, "False"),
    Field::new("AvoidFriendlyFire", Type::Bool, "False"),
    Field::new("RequiredAngle", Type::Float, "20"),
    Field::new("RequiredAngleToShoot", Type::Float, "0"),
    Field::new("AimRotationTorque", Type::Float, "0"),
    Field::new("AimWithLimbs", Type::Text, ""),
    Field::new("SwayAmount", Type::Float, "0"),
    Field::new("SwayFrequency", Type::Float, "5"),
    Field::new("Stun", Type::Float, "0").hidden().not_saved(),
    Field::new("OnlyHumans", Type::Bool, "False"),
    Field::new("ApplyForceOnLimbs", Type::Text, ""),
    Field::new("Force", Type::Float, "0").range(-1000.0, 1000.0),
    Field::new("RootForceWorldStart", Type::Vector, "0.0, 0.0"),
    Field::new("RootForceWorldMiddle", Type::Vector, "0.0, 0.0"),
    Field::new("RootForceWorldEnd", Type::Vector, "0.0, 0.0"),
    Field::new("RootTransitionEasing", Type::Choice(&EASING), "Linear"),
    Field::new("Torque", Type::Float, "0").range(-10000.0, 10000.0),
    Field::new("ApplyForcesOnlyOnce", Type::Bool, "False"),
    Field::new("TargetImpulse", Type::Float, "0").range(-1000.0, 1000.0),
    Field::new("TargetImpulseWorld", Type::Vector, "0.0, 0.0"),
    Field::new("TargetForce", Type::Float, "0").range(-1000.0, 1000.0),
    Field::new("TargetForceWorld", Type::Vector, "0.0, 0.0"),
    Field::new("SubmarineImpactMultiplier", Type::Float, "1").range(0.0, 100.0),
    Field::new("SeverLimbsProbability", Type::Float, "0").range(0.0, 10.0),
    Field::new("Priority", Type::Float, "0").range(0.0, 100.0),
    Field::new("PriorityIgnoresDistance", Type::Bool, "False"),
    Field::new("Blink", Type::Bool, "False"),
    Field::new("StructureSoundType", Type::Text, "StructureBlunt"),
];

/// Attack → affliction.
pub static AFFLICTION: [Field; 5] = [
    Field::new("Strength", Type::Float, "0"),
    Field::new("Identifier", Type::Identifier, ""),
    Field::new("Probability", Type::Float, "1").range(0.0, 1.0),
    Field::new("DivideByLimbCount", Type::Bool, "True"),
    Field::new("MultiplyByMaxVitality", Type::Bool, "False"),
];

/// Limb → damagemodifier.
pub static DAMAGE_MODIFIER: [Field; 8] = [
    Field::new("DamageMultiplier", Type::Float, "1")
        .digits(2)
        .not_saved(),
    Field::new("ProbabilityMultiplier", Type::Float, "1")
        .range(0.0, 1.0)
        .digits(2)
        .not_saved(),
    Field::new("ArmorSector", Type::Vector, "0.0,360").not_saved(),
    Field::new("DeflectProjectiles", Type::Bool, "False").not_saved(),
    Field::new("AfflictionIdentifiers", Type::Text, ""),
    Field::new("AfflictionTypes", Type::Text, ""),
    Field::new("DamageSound", Type::Text, "").not_saved(),
    Field::new("DamageParticle", Type::Text, "").not_saved(),
];

/// Decorativesprite (extra fields, shown in a second block).
pub static DECORATIVE_SPRITE: [Field; 18] = [
    Field::new("BlinkFrequency", Type::Float, "0"),
    Field::new("Offset", Type::Vector, "0,0"),
    Field::new("RandomOffset", Type::Vector, "0,0"),
    Field::new("OffsetAnim", Type::Choice(&CURVES), "None").not_saved(),
    Field::new("OffsetAnimSpeed", Type::Float, "0"),
    Field::new("ScaleAnim", Type::Choice(&CURVES), "None").not_saved(),
    Field::new("ScaleAnimAmount", Type::Vector, "0,0"),
    Field::new("ScaleAnimSpeed", Type::Float, "0"),
    Field::new("FlipHorizontally", Type::Bool, "False"),
    Field::new("FlipVertically", Type::Bool, "False"),
    Field::new("RotationSpeed", Type::Float, "0"),
    Field::new("Rotation", Type::Float, "0"),
    Field::new("RandomRotation", Type::Vector, "0,0"),
    Field::new("Scale", Type::Float, "1"),
    Field::new("RandomScale", Type::Vector, "0,0"),
    Field::new("RotationAnim", Type::Choice(&CURVES), "None").not_saved(),
    Field::new("RandomGroupID", Type::Int, "0")
        .read_only()
        .not_saved(),
    Field::new("Color", Type::Color, "255,255,255,255"),
];

/// Deformablesprite → spritedeformation (all types).
pub static DEFORMATION: [Field; 10] = [
    Field::new("Sync", Type::Int, "-1").range(-1.0, 100.0),
    Field::new("Type", Type::Text, "").hidden().not_saved(),
    Field::new("BlendMode", Type::Choice(&BLEND), "Add"),
    Field::new("Strength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.01),
    Field::new("MaxRotation", Type::Float, "90").range(0.0, 90.0),
    Field::new("UseMovementSine", Type::Bool, "False"),
    Field::new("StopWhenHostIsDead", Type::Bool, "False"),
    Field::new("OnlyInWater", Type::Bool, "False"),
    Field::new("SineOffset", Type::Float, "0"),
    Field::new("Resolution", Type::Point, "2,2").hidden(),
];

/// Spritedeformation type="custom".
pub static DEFORMATION_CUSTOM: [Field; 2] = [
    Field::new("Frequency", Type::Float, "0").range(0.0, 10.0),
    Field::new("Amplitude", Type::Float, "1").range(0.0, 10.0),
];

/// Spritedeformation type="inflate".
pub static DEFORMATION_INFLATE: [Field; 2] = [
    Field::new("Frequency", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2)
        .step(1.0),
    Field::new("Scale", Type::Float, "1")
        .range(0.01, 10.0)
        .digits(2)
        .step(0.1),
];

/// Spritedeformation type="noise".
pub static DEFORMATION_NOISE: [Field; 3] = [
    Field::new("Frequency", Type::Float, "0")
        .range(0.0, 100.0)
        .digits(2)
        .step(1.0),
    Field::new("Amplitude", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.01),
    Field::new("ChangeSpeed", Type::Float, "0")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.01),
];

/// Spritedeformation type="reacttotriggerers".
pub static DEFORMATION_REACT: [Field; 4] = [
    Field::new("Falloff", Type::Float, "0").range(0.0, 1.0),
    Field::new("MaxDeformation", Type::Float, "1").range(0.0, 10.0),
    Field::new("ReactionSpeed", Type::Float, "10").range(0.0, 10.0),
    Field::new("RecoverSpeed", Type::Float, "0.05").range(0.0, 10.0),
];

/// Animation files, all types.
pub static ANIMATION: [Field; 10] = [
    Field::new("AnimationType", Type::Choice(&MOVES), "NotDefined").under("General"),
    Field::new("MovementSpeed", Type::Float, "1")
        .range(0.0, 20.0)
        .digits(2)
        .step(0.1)
        .under("Movement"),
    Field::new("CycleSpeed", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2)
        .step(0.01),
    Field::new("HeadAngle", Type::Float, "NaN")
        .range(-360.0, 360.0)
        .under("Orientation"),
    Field::new("TorsoAngle", Type::Float, "NaN").range(-360.0, 360.0),
    Field::new("HeadTorque", Type::Float, "50")
        .range(0.0, 1000.0)
        .step(1.0),
    Field::new("TorsoTorque", Type::Float, "50")
        .range(0.0, 1000.0)
        .step(1.0),
    Field::new("FootTorque", Type::Float, "25")
        .range(0.0, 1000.0)
        .step(1.0)
        .under("Legs"),
    Field::new("ArmIKStrength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2)
        .under("Arms"),
    Field::new("HandIKStrength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
];

/// Animation files, grounded types (Walk, Run, Crouch; humanoid and fish).
pub static GROUNDED: [Field; 15] = [
    Field::new("StepSize", Type::Vector, "1.0, 1.0")
        .digits(2)
        .step(0.01)
        .under("Legs"),
    Field::new("HeadPosition", Type::Float, "0")
        .digits(2)
        .step(0.1)
        .under("Standing"),
    Field::new("TorsoPosition", Type::Float, "0")
        .digits(2)
        .step(0.1),
    Field::new("StepLiftHeadMultiplier", Type::Float, "1")
        .range(0.0, 2.0)
        .step(0.1)
        .under("Step lift"),
    Field::new("StepLiftAmount", Type::Float, "0")
        .range(0.0, 100.0)
        .step(0.1),
    Field::new("StepLiftOffset", Type::Float, "0.5")
        .range(-1.0, 1.0)
        .digits(2)
        .step(0.1),
    Field::new("StepLiftFrequency", Type::Float, "2")
        .range(0.0, 10.0)
        .step(0.1),
    Field::new("BackwardsMovementMultiplier", Type::Float, "0.75")
        .range(0.1, 0.99)
        .digits(2)
        .under("Movement"),
    Field::new("ClimbSpeed", Type::Float, "1")
        .range(0.1, 10.0)
        .digits(2),
    Field::new("SlideSpeed", Type::Float, "2")
        .range(0.1, 10.0)
        .digits(2),
    Field::new("ClimbBodyMoveForce", Type::Float, "10.5").range(0.1, 100.0),
    Field::new("ClimbBodyMoveDistance", Type::Float, "1").range(0.0, 10.0),
    Field::new("ClimbHandMoveForce", Type::Float, "5.2").range(0.1, 100.0),
    Field::new("ClimbFootMoveForce", Type::Float, "10").range(0.1, 100.0),
    Field::new("ClimbStepHeight", Type::Float, "30").range(0.1, 100.0),
];

/// Animation files, swim types (SwimSlow, SwimFast; humanoid and fish).
pub static SWIM: [Field; 2] = [
    Field::new("SteerTorque", Type::Float, "25")
        .range(0.0, 1000.0)
        .step(1.0),
    Field::new("LegTorque", Type::Float, "25")
        .range(0.0, 1000.0)
        .step(1.0),
];

/// Animation files, humanoid grounded (Walk, Run, Crouch).
pub static HUMAN_GROUNDED: [Field; 15] = [
    Field::new("GetUpForce", Type::Float, "0.3")
        .range(0.0, 1.0)
        .digits(2)
        .under("Standing"),
    Field::new("HeadLeanAmount", Type::Float, "0.25").digits(2),
    Field::new("TorsoLeanAmount", Type::Float, "0.25").digits(2),
    Field::new("FootMoveStrength", Type::Float, "15")
        .range(0.0, 100.0)
        .under("Legs"),
    Field::new("FootLiftHorizontalFactor", Type::Float, "0")
        .range(0.0, 1.0)
        .digits(2)
        .step(0.1),
    Field::new("StepSizeWhenStanding", Type::Vector, "0,0")
        .digits(2)
        .step(0.01),
    Field::new("FootAngle", Type::Float, "0").range(-360.0, 360.0),
    Field::new("FootMoveOffset", Type::Vector, "0.0, 0.0").digits(2),
    Field::new("LegBendTorque", Type::Float, "10").range(0.0, 100.0),
    Field::new("HandMoveAmount", Type::Vector, "0.4, 0.15")
        .digits(2)
        .under("Arms"),
    Field::new("HandMoveOffset", Type::Vector, "-0.15, 0.0").digits(2),
    Field::new("HandClampY", Type::Float, "-1").digits(2),
    Field::new("ArmMoveStrength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("HandMoveStrength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("FixedHeadAngle", Type::Bool, "True").under("Other"),
];

/// Animation files, humanoid Crouch only.
pub static HUMAN_CROUCH: [Field; 3] = [
    Field::new("MoveDownAmountWhenStationary", Type::Float, "0")
        .range(0.0, 2.0)
        .digits(2),
    Field::new("ExtraHeadAngleWhenStationary", Type::Float, "0").range(-360.0, 360.0),
    Field::new("ExtraTorsoAngleWhenStationary", Type::Float, "0").range(-360.0, 360.0),
];

/// Animation files, humanoid swim.
pub static HUMAN_SWIM: [Field; 9] = [
    Field::new("LegMoveAmount", Type::Float, "0.5")
        .digits(2)
        .under("Legs"),
    Field::new("LegCycleLength", Type::Float, "5"),
    Field::new("FootAngle", Type::Float, "0").range(-360.0, 360.0),
    Field::new("HandMoveAmount", Type::Vector, "0.5, 0.1")
        .digits(2)
        .under("Arms"),
    Field::new("HandCycleSpeed", Type::Float, "5"),
    Field::new("HandMoveOffset", Type::Vector, "0.0, 0.0").digits(2),
    Field::new("ArmMoveStrength", Type::Float, "1")
        .range(0.0, 20.0)
        .digits(2),
    Field::new("HandMoveStrength", Type::Float, "1")
        .range(0.0, 10.0)
        .digits(2),
    Field::new("FixedHeadAngle", Type::Bool, "True").under("Other"),
];

/// Animation files, fish grounded (Walk, Run).
pub static FISH_GROUNDED: [Field; 11] = [
    Field::new("Flip", Type::Bool, "True"),
    Field::new("FlipCooldown", Type::Float, "1"),
    Field::new("FlipDelay", Type::Float, "0.5"),
    Field::new("HeadMoveForce", Type::Float, "10").range(0.0, 100.0),
    Field::new("TorsoMoveForce", Type::Float, "10").range(0.0, 100.0),
    Field::new("FootMoveForce", Type::Float, "8").range(0.0, 100.0),
    Field::new("TailTorque", Type::Float, "50")
        .range(0.0, 1000.0)
        .step(1.0),
    Field::new("LegTorque", Type::Float, "0").range(0.0, 1000.0),
    Field::new("ColliderStandAngle", Type::Float, "0").range(-360.0, 360.0),
    Field::new("FootAngles", Type::Text, "null"),
    Field::new("TailAngle", Type::Float, "NaN").range(-360.0, 360.0),
];

/// Animation files, fish swim.
pub static FISH_SWIM: [Field; 14] = [
    Field::new("UseSineMovement", Type::Bool, "False"),
    Field::new("Flip", Type::Bool, "True"),
    Field::new("FlipCooldown", Type::Float, "1"),
    Field::new("FlipDelay", Type::Float, "0.5"),
    Field::new("Mirror", Type::Bool, "True"),
    Field::new("MirrorLerp", Type::Bool, "True"),
    Field::new("WaveAmplitude", Type::Float, "5"),
    Field::new("WaveLength", Type::Float, "10"),
    Field::new("RotateTowardsMovement", Type::Bool, "True"),
    Field::new("TailTorque", Type::Float, "50")
        .range(0.0, 2000.0)
        .step(1.0),
    Field::new("TailTorqueMultiplier", Type::Float, "1").range(1.0, 100.0),
    Field::new("FootAngles", Type::Text, "null"),
    Field::new("UpdateAnimationWhenNotMoving", Type::Bool, "False"),
    Field::new("TailAngle", Type::Float, "NaN").range(-360.0, 360.0),
];
