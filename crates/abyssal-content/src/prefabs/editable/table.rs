// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which properties of items and their components can be edited: names of the data format, types and
//! marks.
//!
//! Rules: `docs/specs/sub-editor/03-properties.md` Appendix A, with what the Home & Harbor components
//! add (`docs/specs/net-entity-events.md` §9.3).

use super::EditMark::{Editor, EditorsWhen, InGame, When};
use super::PropertyType::{Bool, Color, Enum, Float, Int, List, Point, Text, Vec2};
use super::{Condition, EditMark, Property, PropertyType};

const DIRECTIONS: &[(&str, i32)] = &[
    ("None", 0),
    ("Top", 1),
    ("Bottom", 2),
    ("Left", 3),
    ("Right", 4),
];
const SHAPES: &[(&str, i32)] = &[("Rectangle", 0), ("Circle", 1)];
/// Flags: several can be on.
const SENSOR_TARGETS: &[(&str, i32)] = &[
    ("Human", 1),
    ("Monster", 2),
    ("Wall", 4),
    ("Pet", 8),
    ("Submarine", 16),
    ("Outpost", 32),
];
const WAVES: &[(&str, i32)] = &[
    ("Pulse", 0),
    ("Sawtooth", 1),
    ("Sine", 2),
    ("Square", 3),
    ("Triangle", 4),
];
const TURRET_TEAMS: &[(&str, i32)] = &[
    ("OwnSub", 0),
    ("Team1", 1),
    ("Team2", 2),
    ("FriendlyNPC", 3),
    ("NoneTeam", 4),
];

/// A kind of component (or item) with its own properties.
pub(super) struct Kind {
    /// The element name in lower case.
    pub name: &'static str,
    /// The kind whose properties follow its own; empty: none.
    pub general: &'static str,
    /// Its own properties.
    pub own: &'static [Property],
}

const fn p(name: &'static str, value: PropertyType, mark: EditMark) -> Property {
    Property {
        name,
        value,
        mark,
        most: 0,
        saved: true,
    }
}

impl Property {
    const fn at_most(mut self, characters: usize) -> Self {
        self.most = characters;
        self
    }

    const fn unsaved(mut self) -> Self {
        self.saved = false;
        self
    }
}

/// Component kinds without properties of their own, and the kind whose they have. What is in neither
/// list has those of every component.
pub(super) const RELATIVES: &[(&str, &str)] = &[
    ("addercomponent", "arithmeticcomponent"),
    ("andcomponent", "booleanoperatorcomponent"),
    ("demultiplexercomponent", "connectionselectorcomponent"),
    ("dividecomponent", "arithmeticcomponent"),
    ("greatercomponent", "equalscomponent"),
    ("multiplexercomponent", "connectionselectorcomponent"),
    ("multiplycomponent", "arithmeticcomponent"),
    ("orcomponent", "booleanoperatorcomponent"),
    ("powerdistributor", "powertransfer"),
    ("sonartransducer", "powered"),
    ("sprayer", "rangedweapon"),
    ("subtractcomponent", "arithmeticcomponent"),
    ("throwable", "holdable"),
    ("xorcomponent", "booleanoperatorcomponent"),
];

pub(super) const KINDS: &[Kind] = &[
    Kind {
        name: "item",
        general: "mapentity",
        own: &[
            p("DescriptionTag", Text, EditorsWhen),
            p("NonInteractable", Bool, Editor),
            p("NonPlayerTeamInteractable", Bool, Editor),
            p("AllowSwapping", Bool, EditorsWhen),
            p("Rotation", Float, EditorsWhen),
            p("ImpactTolerance", Float, EditorsWhen),
            p("ImpactDamage", Float, EditorsWhen),
            p("ImpactDamageProbability", Float, EditorsWhen),
            p("SpriteColor", Color, Editor),
            p("InventoryIconColor", Color, EditorsWhen),
            p("ContainerColor", Color, EditorsWhen),
            p("OffsetOnSelectedMultiplier", Float, EditorsWhen),
            p("Condition", Float, Editor).unsaved(),
            p("InvulnerableToDamage", Bool, Editor),
            p("Tags", Text, Editor),
            p("DisplaySideBySideWhenLinked", Bool, Editor),
        ],
    },
    Kind {
        name: "mapentity",
        general: "",
        own: &[
            p("DisallowedUpgrades", Text, Editor),
            p("SpriteDepth", Float, Editor),
            p("Scale", Float, Editor),
            p("HiddenInGame", Bool, Editor),
        ],
    },
    Kind {
        name: "itemcomponent",
        general: "",
        own: &[
            p("PickingTime", Float, Editor).unsaved(),
            p("CanBePicked", Bool, Editor).unsaved(),
            p("LockGuiFramePosition", Bool, When(Condition::Server)),
            p("GuiFrameOffset", Point, When(Condition::Server)),
            p("AllowInGameEditing", Bool, Editor).unsaved(),
            p("Msg", Text, Editor),
        ],
    },
    Kind {
        name: "powered",
        general: "itemcomponent",
        own: &[
            p("MinVoltage", Float, Editor),
            p("PowerConsumption", Float, Editor),
            p("VulnerableToEMP", Bool, Editor),
        ],
    },
    Kind {
        name: "arithmeticcomponent",
        general: "itemcomponent",
        own: &[
            p("ClampMax", Float, InGame),
            p("ClampMin", Float, InGame),
            p("TimeFrame", Float, InGame),
        ],
    },
    Kind {
        name: "booleanoperatorcomponent",
        general: "itemcomponent",
        own: &[
            p("TimeFrame", Float, InGame),
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
        ],
    },
    Kind {
        name: "buttonterminal",
        general: "itemcomponent",
        own: &[
            p("Signals", List, Editor),
            p("ActivatingItems", Text, Editor),
        ],
    },
    Kind {
        name: "circuitbox",
        general: "itemcomponent",
        own: &[p("Locked", Bool, Editor)],
    },
    Kind {
        name: "colorcomponent",
        general: "itemcomponent",
        own: &[p("UseHSV", Bool, InGame)],
    },
    Kind {
        name: "concatcomponent",
        general: "stringcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Separator", Text, InGame).unsaved(),
        ],
    },
    Kind {
        name: "connectionpanel",
        general: "itemcomponent",
        own: &[p("Locked", Bool, Editor)],
    },
    Kind {
        name: "connectionselectorcomponent",
        general: "itemcomponent",
        own: &[
            p("SelectedConnection", Int, InGame),
            p("WrapAround", Bool, InGame),
            p("SkipEmptyConnections", Bool, InGame),
        ],
    },
    Kind {
        name: "controller",
        general: "itemcomponent",
        own: &[
            p("IsToggle", Bool, Editor).unsaved(),
            p("Output", Text, When(Condition::HasPanel)),
            p("FalseOutput", Text, When(Condition::ToggleController)),
            p("State", Bool, EditorsWhen).unsaved(),
        ],
    },
    Kind {
        name: "deconstructor",
        general: "powered",
        own: &[p("DeconstructionSpeed", Float, Editor)],
    },
    Kind {
        name: "delaycomponent",
        general: "itemcomponent",
        own: &[
            p("Delay", Float, InGame),
            p("ResetWhenSignalReceived", Bool, InGame),
            p("ResetWhenDifferentSignalReceived", Bool, InGame),
        ],
    },
    Kind {
        name: "dockingport",
        general: "itemcomponent",
        own: &[
            p("MainDockingPort", Bool, Editor),
            p("ApplyEffectsOnDocking", Bool, Editor).unsaved(),
            p("ForceDockingDirection", Enum(DIRECTIONS), Editor).unsaved(),
        ],
    },
    Kind {
        name: "door",
        general: "itemcomponent",
        own: &[
            p("OpeningSpeed", Float, Editor),
            p("ClosingSpeed", Float, Editor),
            p("ToggleCoolDown", Float, Editor),
            p("IsOpen", Bool, Editor),
            p("ToggleWhenClicked", Bool, EditorsWhen).unsaved(),
            p("UseBetweenOutpostModules", Bool, Editor),
            p("BotsShouldKeepOpen", Bool, Editor).unsaved(),
        ],
    },
    Kind {
        name: "electricaldischarger",
        general: "powered",
        own: &[
            p("Range", Float, Editor).unsaved(),
            p("RangeMultiplierInWalls", Float, Editor).unsaved(),
            p("RaycastRange", Float, Editor).unsaved(),
            p("DischargeDuration", Float, Editor).unsaved(),
            p("Reload", Float, Editor).unsaved(),
            p("MainArcVariance", Float, Editor).unsaved(),
            p("ChildArcVariance", Float, Editor).unsaved(),
            p("ChildArcVarianceAcrossStructures", Float, Editor).unsaved(),
            p("OutdoorsOnly", Bool, Editor),
            p("ElectricityScale", Vec2, Editor).unsaved(),
            p("ElectricityScaleRandomMultiplier", Vec2, Editor).unsaved(),
            p("ElectricityColor1", Color, Editor),
            p("ElectricityColor2", Color, Editor),
            p("SparkParticleSize", Vec2, Editor).unsaved(),
            p("SmokeParticleSize", Vec2, Editor).unsaved(),
            p("SparkParticleColorMultiplier", Color, Editor).unsaved(),
            p("SparkParticleInterval", Float, Editor).unsaved(),
            p("SparkParticleLifetime", Float, Editor).unsaved(),
        ],
    },
    Kind {
        name: "engine",
        general: "powered",
        own: &[
            p("MaxForce", Float, Editor),
            p("PropellerPos", Vec2, Editor),
            p("DisablePropellerDamage", Bool, Editor),
            p("DisablePropellerParticles", Bool, Editor),
            p("RotationAffectsThrustDirection", Bool, Editor),
        ],
    },
    Kind {
        name: "entityspawnercomponent",
        general: "itemcomponent",
        own: &[
            p("ItemIdentifier", Text, Editor),
            p("SpeciesName", Text, Editor),
            p("OnlySpawnWhenCrewInRange", Bool, Editor),
            p("CrewAreaShape", Enum(SHAPES), Editor),
            p("CrewAreaBounds", Vec2, Editor),
            p("CrewAreaRadius", Float, Editor),
            p("CrewAreaOffset", Vec2, Editor),
            p("SpawnAreaShape", Enum(SHAPES), Editor),
            p("SpawnAreaBounds", Vec2, Editor),
            p("SpawnAreaRadius", Float, Editor),
            p("SpawnAreaOffset", Vec2, Editor),
            p("SpawnTimerRange", Vec2, Editor),
            p("SpawnAmountRange", Vec2, Editor),
            p("MaximumAmount", Int, Editor),
            p("MaximumAmountInArea", Int, Editor),
            p("MaximumAmountRangePadding", Float, Editor),
            p("PreloadCharacter", Bool, Editor),
            p("AffectedByPvPSpawnMonstersSetting", Bool, Editor),
        ],
    },
    Kind {
        name: "equalscomponent",
        general: "itemcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
            p("Value1", Text, InGame),
            p("Value2", Text, InGame),
            p("TimeFrame", Float, InGame),
        ],
    },
    Kind {
        name: "exponentiationcomponent",
        general: "itemcomponent",
        own: &[p("Exponent", Float, InGame).unsaved()],
    },
    Kind {
        name: "fabricator",
        general: "powered",
        own: &[p("FabricationSpeed", Float, Editor)],
    },
    Kind {
        name: "holdable",
        general: "itemcomponent",
        own: &[
            p("DisallowAttachingOverTags", Text, Editor),
            p("EquipRotationDegrees", Float, Editor).unsaved(),
            p("EquipRotationDuration", Float, Editor).unsaved(),
            p("SpriteDepthWhenDropped", Float, EditorsWhen).unsaved(),
            p("MsgWhenDropped", Text, Editor),
            p("CanBeUnheld", Bool, Editor),
        ],
    },
    Kind {
        name: "itemcontainer",
        general: "itemcomponent",
        own: &[
            p("ContainableRestrictions", Text, Editor),
            p("AutoFill", Bool, Editor),
        ],
    },
    Kind {
        name: "itemlabel",
        general: "itemcomponent",
        own: &[
            p("Text", Text, Editor).at_most(100),
            p("IgnoreLocalization", Bool, Editor),
            p("TextColor", Color, Editor),
            p("TextScale", Float, Editor),
            p("Scrollable", Bool, Editor),
        ],
    },
    Kind {
        name: "lightcomponent",
        general: "powered",
        own: &[
            p("Range", Float, Editor),
            p("CastShadows", Bool, Editor),
            p("DrawBehindSubs", Bool, Editor),
            p("IsOn", Bool, Editor),
            p("Flicker", Float, Editor).unsaved(),
            p("FlickerSpeed", Float, Editor).unsaved(),
            p("PulseFrequency", Float, Editor),
            p("PulseAmount", Float, Editor),
            p("BlinkFrequency", Float, Editor),
            p("LightColor", Color, InGame),
        ],
    },
    Kind {
        name: "linedrawer",
        general: "powered",
        own: &[
            p("BlockedByCharacters", Bool, Editor),
            p("BlockedByWalls", Bool, Editor),
            p("IsOn", Bool, Editor),
            p("Color", Color, Editor),
        ],
    },
    Kind {
        name: "meleeweapon",
        general: "holdable",
        own: &[
            p("Swing", Bool, Editor).unsaved(),
            p("SwingPos", Vec2, Editor).unsaved(),
            p("SwingForce", Vec2, Editor).unsaved(),
        ],
    },
    Kind {
        name: "memorycomponent",
        general: "itemcomponent",
        own: &[
            p("MaxValueLength", Int, Editor).unsaved(),
            p("Value", Text, InGame),
            p("Writeable", Bool, Editor),
        ],
    },
    Kind {
        name: "minimap",
        general: "powered",
        own: &[
            p("RequireWaterDetectors", Bool, Editor),
            p("RequireOxygenDetectors", Bool, Editor),
            p("ShowHullIntegrity", Bool, Editor),
            p("EnableHullStatus", Bool, Editor),
            p("EnableElectricalView", Bool, Editor),
            p("EnableItemFinder", Bool, Editor),
        ],
    },
    Kind {
        name: "modulocomponent",
        general: "itemcomponent",
        own: &[p("Modulus", Float, InGame).unsaved()],
    },
    Kind {
        name: "motionsensor",
        general: "itemcomponent",
        own: &[
            p("Target", Enum(SENSOR_TARGETS), InGame),
            p("TargetCharacters", Text, Editor),
            p("IgnoreDead", Bool, InGame),
            p("RangeX", Float, InGame),
            p("RangeY", Float, InGame),
            p("DetectOffset", Vec2, InGame),
            p("UpdateInterval", Float, Editor),
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
            p("MinimumVelocity", Float, InGame),
        ],
    },
    Kind {
        name: "nametag",
        general: "itemcomponent",
        own: &[p("WrittenName", Text, InGame).at_most(32).unsaved()],
    },
    Kind {
        name: "notcomponent",
        general: "itemcomponent",
        own: &[p("ContinuousOutput", Bool, InGame)],
    },
    Kind {
        name: "oscillatorcomponent",
        general: "itemcomponent",
        own: &[
            p("OutputType", Enum(WAVES), InGame),
            p("Frequency", Float, InGame),
        ],
    },
    Kind {
        name: "oxygengenerator",
        general: "powered",
        own: &[p("GeneratedAmount", Float, Editor)],
    },
    Kind {
        name: "planter",
        general: "itemcomponent",
        own: &[
            p("CurrentWater", Float, Editor),
            p("Fertilizer", Float, Editor),
        ],
    },
    Kind {
        name: "positionaldistortioncomponent",
        general: "itemcomponent",
        own: &[
            p("DistortAmount", Float, Editor),
            p("Radius", Float, Editor),
        ],
    },
    Kind {
        name: "powercontainer",
        general: "powered",
        own: &[
            p("MaxOutPut", Float, Editor),
            p("Capacity", Float, Editor),
            p("Charge", Float, Editor),
            p("MaxRechargeSpeed", Float, Editor),
            p("RechargeSpeed", Float, Editor),
            p("Efficiency", Float, Editor),
            p("FlipIndicator", Bool, Editor),
        ],
    },
    Kind {
        name: "powertransfer",
        general: "powered",
        own: &[
            p("CanBeOverloaded", Bool, Editor),
            p("OverloadVoltage", Float, Editor),
            p("FireProbability", Float, Editor),
        ],
    },
    Kind {
        name: "propulsion",
        general: "itemcomponent",
        own: &[
            p("Force", Float, Editor).unsaved(),
            p("FixedForce", Vec2, Editor).unsaved(),
            p("MaxVelocity", Float, Editor).unsaved(),
        ],
    },
    Kind {
        name: "pump",
        general: "powered",
        own: &[
            p("MaxFlow", Float, Editor).unsaved(),
            p("IsOn", Bool, Editor),
        ],
    },
    Kind {
        name: "quality",
        general: "itemcomponent",
        own: &[p("QualityLevel", Int, Editor)],
    },
    Kind {
        name: "rangedweapon",
        general: "itemcomponent",
        own: &[p("Penetration", Float, Editor)],
    },
    Kind {
        name: "reactor",
        general: "reactorbase",
        own: &[
            p("MeltdownDelay", Float, Editor),
            p("FireDelay", Float, Editor),
            p("ExplosionDamagesOtherSubs", Bool, Editor),
        ],
    },
    Kind {
        name: "reactorbase",
        general: "powered",
        own: &[
            p("MaxPowerOutput", Float, Editor),
            p("FuelConsumptionRate", Float, Editor),
        ],
    },
    Kind {
        name: "regexfindcomponent",
        general: "itemcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("UseCaptureGroup", Bool, InGame),
            p("OutputEmptyCaptureGroup", Bool, InGame),
            p("FalseOutput", Text, InGame),
            p("ContinuousOutput", Bool, InGame),
            p("Expression", Text, InGame),
        ],
    },
    Kind {
        name: "relaycomponent",
        general: "powertransfer",
        own: &[p("MaxPower", Float, Editor), p("IsOn", Bool, InGame)],
    },
    Kind {
        name: "repairtool",
        general: "itemcomponent",
        own: &[p("BarrelRotation", Float, Editor).unsaved()],
    },
    Kind {
        name: "repairable",
        general: "itemcomponent",
        own: &[
            p("DeteriorationSpeed", Float, Editor),
            p("MinDeteriorationDelay", Float, Editor),
            p("MaxDeteriorationDelay", Float, Editor),
            p("MinDeteriorationCondition", Float, Editor),
            p("RepairThreshold", Float, Editor),
            p("MaxStressDeteriorationMultiplier", Float, Editor),
            p("StressDeteriorationThreshold", Float, Editor),
            p("StressDeteriorationIncreaseSpeed", Float, Editor),
            p("StressDeteriorationDecreaseSpeed", Float, Editor),
            p("FixDurationLowSkill", Float, Editor),
            p("FixDurationHighSkill", Float, Editor),
        ],
    },
    Kind {
        name: "signalcheckcomponent",
        general: "itemcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
            p("TargetSignal", Text, InGame),
        ],
    },
    Kind {
        name: "singularitycomponent",
        general: "itemcomponent",
        own: &[
            p("Strength", Float, Editor),
            p("MinScale", Float, Editor),
            p("MaxScale", Float, Editor),
            p("MinWanderSpeed", Float, Editor),
            p("MaxWanderSpeed", Float, Editor),
            p("MinChangeDirectionSpeed", Float, Editor),
            p("MaxChangeDirectionSpeed", Float, Editor),
            p("WallAvoidanceDistance", Float, Editor),
            p("MinWallAvoidanceStrength", Float, Editor),
            p("MaxWallAvoidanceStrength", Float, Editor),
        ],
    },
    Kind {
        name: "singularityreactor",
        general: "reactorbase",
        own: &[
            p("EscapeContainmentDelay", Float, Editor),
            p("SingularityEscapeMinInstability", Float, Editor),
            p("SingularityStrengthDamageThreshold", Float, Editor),
            p("MinStabilizerDamage", Float, Editor),
            p("MaxStabilizerDamage", Float, Editor),
            p("ExplosionDamagesOtherSubs", Bool, Editor),
            p("SingularityOffset", Point, Editor),
        ],
    },
    Kind {
        name: "smokedetector",
        general: "itemcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
        ],
    },
    Kind {
        name: "sonar",
        general: "powered",
        own: &[
            p("UseTransducers", Bool, Editor).unsaved(),
            p("CenterOnTransducers", Bool, Editor).unsaved(),
            p("HasMineralScanner", Bool, Editor).unsaved(),
        ],
    },
    Kind {
        name: "steering",
        general: "powered",
        own: &[p("NeutralBallastLevel", Float, Editor)],
    },
    Kind {
        name: "stringcomponent",
        general: "itemcomponent",
        own: &[p("TimeFrame", Float, InGame)],
    },
    Kind {
        name: "terminal",
        general: "itemcomponent",
        own: &[
            p("WelcomeMessage", Text, InGame),
            p("UseMonospaceFont", Bool, Editor),
            p("TextColor", Color, Editor),
            p("LineStartSymbol", Text, Editor),
            p("Readonly", Bool, Editor),
        ],
    },
    Kind {
        name: "triggercomponent",
        general: "itemcomponent",
        own: &[
            p("Force", Float, Editor),
            p("DirectionalForce", Vec2, Editor),
            p("RelativeDirectionalForce", Bool, Editor),
            p("VerticalForce", Bool, Editor),
            p("HorizontalForce", Bool, Editor),
            p("DistanceBasedForce", Bool, Editor),
            p("ForceFluctuation", Bool, Editor),
            p("Radius", Float, Editor),
            p("Width", Float, Editor),
            p("Height", Float, Editor),
            p("BodyOffset", Vec2, Editor),
        ],
    },
    Kind {
        name: "trigonometricfunctioncomponent",
        general: "itemcomponent",
        own: &[p("UseRadians", Bool, InGame)],
    },
    Kind {
        name: "turret",
        general: "powered",
        own: &[
            p("Reload", Float, Editor).unsaved(),
            p("ShotsPerBurst", Int, Editor).unsaved(),
            p("DelayBetweenBursts", Float, Editor).unsaved(),
            p("RetractionDurationMultiplier", Float, Editor).unsaved(),
            p("RecoilTime", Float, Editor).unsaved(),
            p("RetractionDelay", Float, Editor).unsaved(),
            p("RotationLimits", Vec2, Editor),
            p("SpringStiffnessLowSkill", Float, Editor).unsaved(),
            p("SpringStiffnessHighSkill", Float, Editor).unsaved(),
            p("SpringDampingLowSkill", Float, Editor).unsaved(),
            p("SpringDampingHighSkill", Float, Editor).unsaved(),
            p("RotationSpeedLowSkill", Float, Editor).unsaved(),
            p("RotationSpeedHighSkill", Float, Editor).unsaved(),
            p("HudTint", Color, Editor),
            p("AutoOperate", Bool, Editor),
            p("AllowAutoOperateWithWiring", Bool, Editor),
            p("RandomAimAmount", Float, Editor),
            p("RandomAimMinTime", Float, Editor),
            p("RandomAimMaxTime", Float, Editor),
            p("RandomMovement", Bool, Editor),
            p("AimDelay", Bool, Editor),
            p("TargetCharacters", Bool, Editor),
            p("TargetMonsters", Bool, Editor),
            p("TargetHumans", Bool, Editor),
            p("TargetSubmarines", Bool, Editor),
            p("TargetItems", Bool, Editor),
            p("FriendlyTag", Text, Editor),
            p("FriendlyTeamType", Enum(TURRET_TEAMS), Editor),
            p("BarrelPos", Vec2, Editor).unsaved(),
            p("MaxChargeTime", Float, Editor).unsaved(),
            p("FiringOffset", Vec2, Editor).unsaved(),
            p("AlternatingFiringOffset", Bool, Editor).unsaved(),
            p("LaunchImpulse", Float, Editor).unsaved(),
            p("Spread", Float, Editor).unsaved(),
            p("RecoilDistance", Float, Editor).unsaved(),
            p("SpinningBarrelDistance", Float, Editor).unsaved(),
        ],
    },
    Kind {
        name: "turretcontrolpanel",
        general: "itemcomponent",
        own: &[
            p("ButtonText", Text, Editor),
            p("UILabel", Text, Editor),
            p("ShowBatteryState", Bool, Editor),
            p("DisableFiringButtonIfOutOfPower", Bool, Editor),
        ],
    },
    Kind {
        name: "vent",
        general: "itemcomponent",
        own: &[p("LinkWithOtherVentsIdOrTag", Text, Editor)],
    },
    Kind {
        name: "waterdetector",
        general: "itemcomponent",
        own: &[
            p("MaxOutputLength", Int, Editor).unsaved(),
            p("Output", Text, InGame),
            p("FalseOutput", Text, InGame),
        ],
    },
    Kind {
        name: "wificomponent",
        general: "itemcomponent",
        own: &[
            p("Range", Float, Editor).unsaved(),
            p("Channel", Int, InGame),
            p("AllowCrossTeamCommunication", Bool, Editor),
            p("LinkToChat", Bool, When(Condition::LinksToChat)).unsaved(),
            p("MinChatMessageInterval", Float, Editor),
            p("DiscardDuplicateChatMessages", Bool, Editor),
        ],
    },
    Kind {
        name: "wire",
        general: "itemcomponent",
        own: &[
            p("Width", Float, Editor).unsaved(),
            p("NoAutoLock", Bool, Editor),
            p("UseSpriteDepth", Bool, Editor),
        ],
    },
];
