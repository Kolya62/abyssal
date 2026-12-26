// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The table of the properties the editor shows and writes, by kind.
//! Rules: `docs/specs/sub-editor/03-properties.md`, Appendix A (names, marks, ranges, defaults), and
//! `06-saving.md`, Appendix A (order: what only clients have comes first).

use super::{Kind, Property, Type, When};

/// `MapEntity`.
pub static MAP_ENTITY: Kind = Kind {
    name: "MapEntity",
    base: None,
    own: &[
        Property::new("DisallowedUpgrades", Type::Text, Some("")),
        Property::new("SpriteDepth", Type::Float, None)
            .range(0.001, 0.999)
            .decimals(3),
        Property::new("Scale", Type::Float, Some("1"))
            .range(0.01, 10.0)
            .decimals(3)
            .step(0.1),
        Property::new("HiddenInGame", Type::Bool, Some("False")),
    ],
};

/// `Item`.
pub static ITEM: Kind = Kind {
    name: "Item",
    base: Some(&MAP_ENTITY),
    own: &[
        Property::new("DescriptionTag", Type::Text, Some(""))
            .when(When::Server, false)
            .own(),
        Property::new("NonInteractable", Type::Bool, Some("False")).own(),
        Property::new("NonPlayerTeamInteractable", Type::Bool, Some("False")).own(),
        Property::new("AllowSwapping", Type::Bool, None)
            .when(When::Swappable, false)
            .own(),
        Property::new("Rotation", Type::Float, Some("0"))
            .when(When::Rotatable, false)
            .decimals(3)
            .step(0.1)
            .plus_minus(),
        Property::new("ImpactTolerance", Type::Float, Some("0"))
            .when(When::Impacts, false)
            .range(0.0, 100.0),
        Property::new("ImpactDamage", Type::Float, Some("0"))
            .when(When::Impacts, false)
            .range(0.0, 100.0),
        Property::new("ImpactDamageProbability", Type::Float, Some("1"))
            .when(When::Impacts, false)
            .range(0.0, 1.0),
        Property::new("Scale", Type::Float, Some("1"))
            .range(0.01, 10.0)
            .decimals(3)
            .step(0.1),
        Property::new("SpriteColor", Type::Color, Some("255,255,255,255")),
        Property::new("InventoryIconColor", Type::Color, Some("255,255,255,255"))
            .when(When::Pickable, false),
        Property::new("ContainerColor", Type::Color, Some("255,255,255,255"))
            .when(When::Pickable, false),
        Property::new("OffsetOnSelectedMultiplier", Type::Float, Some("1"))
            .when(When::Turret, false),
        Property::new("Condition", Type::Float, None).not_saved(),
        Property::new("InvulnerableToDamage", Type::Bool, Some("False")),
        Property::new("Tags", Type::Text, Some("")),
        Property::new("DisplaySideBySideWhenLinked", Type::Bool, Some("False")),
    ],
};

/// `Structure`.
pub static STRUCTURE: Kind = Kind {
    name: "Structure",
    base: Some(&MAP_ENTITY),
    own: &[
        Property::new("Indestructible", Type::Bool, Some("False")).when(When::HasBody, false),
        Property::new("DisableCollision", Type::Bool, Some("False"))
            .when(When::BodyByDefault, false),
        Property::new("CastShadow", Type::Bool, Some("False")).when(When::HasBody, false),
        Property::new("MaxHealth", Type::Float, Some("100"))
            .when(When::HasBody, false)
            .range(0.0, f32::MAX),
        Property::new("SpriteColor", Type::Color, Some("255,255,255,255")),
        Property::new("UseDropShadow", Type::Bool, Some("False")).when(When::HasBody, false),
        Property::new("DropShadowOffset", Type::Vector, Some("0,0")).when(When::HasBody, false),
        Property::new("Scale", Type::Float, Some("1"))
            .range(0.01, 10.0)
            .decimals(3)
            .step(0.1),
        Property::new("Rotation", Type::Float, Some("0"))
            .when(When::Rotatable, false)
            .decimals(3)
            .step(0.1)
            .plus_minus(),
        Property::new("TextureScale", Type::Vector, Some("1,1"))
            .range(0.01, 10.0)
            .decimals(3)
            .step(0.1)
            .not_saved(),
        Property::new("TextureOffset", Type::Vector, Some("0,0"))
            .step(1.0)
            .plus_minus(),
        Property::new("NoAITarget", Type::Bool, Some("False")),
    ],
};

/// `ItemComponent`.
pub static ITEM_COMPONENT: Kind = Kind {
    name: "ItemComponent",
    base: None,
    own: &[
        Property::new("PickingTime", Type::Float, Some("0")).not_saved(),
        Property::new("CanBePicked", Type::Bool, Some("False")).not_saved(),
        Property::new("LockGuiFramePosition", Type::Bool, Some("False")).when(When::Server, true),
        Property::new("GuiFrameOffset", Type::Point, Some("0,0")).when(When::Server, true),
        Property::new("AllowInGameEditing", Type::Bool, Some("True")).not_saved(),
        Property::new("Msg", Type::Text, Some("")).translated("ItemMsg"),
    ],
};

/// `Powered`.
pub static POWERED: Kind = Kind {
    name: "Powered",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MinVoltage", Type::Float, Some("0.5")).header("sp.powered.propertyheader"),
        Property::new("PowerConsumption", Type::Float, Some("0")),
        Property::new("VulnerableToEMP", Type::Bool, Some("True")),
    ],
};

/// `ArithmeticComponent`.
pub static ARITHMETIC_COMPONENT: Kind = Kind {
    name: "ArithmeticComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("ClampMax", Type::Float, Some("999999"))
            .in_game()
            .range(-999999.0, 999999.0)
            .own(),
        Property::new("ClampMin", Type::Float, Some("-999999"))
            .in_game()
            .range(-999999.0, 999999.0)
            .own(),
        Property::new("TimeFrame", Type::Float, Some("0"))
            .in_game()
            .decimals(2)
            .own(),
    ],
};

/// `BooleanOperatorComponent`.
pub static BOOLEAN_OPERATOR_COMPONENT: Kind = Kind {
    name: "BooleanOperatorComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("TimeFrame", Type::Float, Some("0"))
            .in_game()
            .decimals(2)
            .own(),
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
    ],
};

/// `ButtonTerminal`.
pub static BUTTON_TERMINAL: Kind = Kind {
    name: "ButtonTerminal",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Signals", Type::TextList, Some("")).own(),
        Property::new("ActivatingItems", Type::Text, Some("")).own(),
    ],
};

/// `CircuitBox`.
pub static CIRCUIT_BOX: Kind = Kind {
    name: "CircuitBox",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("Locked", Type::Bool, Some("False"))],
};

/// `ColorComponent`.
pub static COLOR_COMPONENT: Kind = Kind {
    name: "ColorComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("UseHSV", Type::Bool, Some("False"))
        .in_game()
        .own()],
};

/// `ConcatComponent`.
pub static CONCAT_COMPONENT: Kind = Kind {
    name: "ConcatComponent",
    base: Some(&STRING_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("256")).not_saved(),
        Property::new("Separator", Type::Text, Some(""))
            .in_game()
            .not_saved(),
    ],
};

/// `ConnectionPanel`.
pub static CONNECTION_PANEL: Kind = Kind {
    name: "ConnectionPanel",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("Locked", Type::Bool, Some("False")).own()],
};

/// `ConnectionSelectorComponent`.
pub static CONNECTION_SELECTOR_COMPONENT: Kind = Kind {
    name: "ConnectionSelectorComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("SelectedConnection", Type::Int, Some("0"))
            .in_game()
            .own(),
        Property::new("WrapAround", Type::Bool, Some("True"))
            .in_game()
            .own(),
        Property::new("SkipEmptyConnections", Type::Bool, Some("True"))
            .in_game()
            .own(),
    ],
};

/// `Controller`.
pub static CONTROLLER: Kind = Kind {
    name: "Controller",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("IsToggle", Type::Bool, Some("False"))
            .not_saved()
            .own(),
        Property::new("Output", Type::Text, Some("1"))
            .when(When::HasPanel, true)
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .when(When::ToggleController, true)
            .own(),
        Property::new("State", Type::Bool, Some("False"))
            .when(When::ToggleController, false)
            .not_saved()
            .own(),
    ],
};

/// `Deconstructor`.
pub static DECONSTRUCTOR: Kind = Kind {
    name: "Deconstructor",
    base: Some(&POWERED),
    own: &[Property::new("DeconstructionSpeed", Type::Float, Some("1")).range(0.1, 1000.0)],
};

/// `DelayComponent`.
pub static DELAY_COMPONENT: Kind = Kind {
    name: "DelayComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Delay", Type::Float, Some("1"))
            .in_game()
            .range(0.0, 60.0)
            .decimals(2)
            .own(),
        Property::new("ResetWhenSignalReceived", Type::Bool, Some("False"))
            .in_game()
            .own(),
        Property::new(
            "ResetWhenDifferentSignalReceived",
            Type::Bool,
            Some("False"),
        )
        .in_game()
        .own(),
    ],
};

/// `DockingPort`.
pub static DOCKING_PORT: Kind = Kind {
    name: "DockingPort",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MainDockingPort", Type::Bool, Some("False")),
        Property::new("ApplyEffectsOnDocking", Type::Bool, Some("True")).not_saved(),
        Property::new(
            "ForceDockingDirection",
            Type::Choice(&["None", "Top", "Bottom", "Left", "Right"]),
            Some("None"),
        )
        .not_saved(),
    ],
};

/// `Door`.
pub static DOOR: Kind = Kind {
    name: "Door",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("OpeningSpeed", Type::Float, Some("3")),
        Property::new("ClosingSpeed", Type::Float, Some("3")),
        Property::new("ToggleCoolDown", Type::Float, Some("1")),
        Property::new("IsOpen", Type::Bool, Some("False")),
        Property::new("ToggleWhenClicked", Type::Bool, Some("True"))
            .when(When::IntegratedButtons, false)
            .not_saved(),
        Property::new("UseBetweenOutpostModules", Type::Bool, Some("True")).own(),
        Property::new("BotsShouldKeepOpen", Type::Bool, Some("False"))
            .not_saved()
            .own(),
    ],
};

/// `ElectricalDischarger`.
pub static ELECTRICAL_DISCHARGER: Kind = Kind {
    name: "ElectricalDischarger",
    base: Some(&POWERED),
    own: &[
        Property::new("ElectricityScale", Type::Vector, Some("1,1"))
            .decimals(2)
            .not_saved(),
        Property::new(
            "ElectricityScaleRandomMultiplier",
            Type::Vector,
            Some("0.5,2"),
        )
        .decimals(2)
        .not_saved(),
        Property::new("ElectricityColor1", Type::Color, Some("173,216,230,255")),
        Property::new("ElectricityColor2", Type::Color, Some("255,255,255,255")),
        Property::new("SparkParticleSize", Type::Vector, Some("0.3,0.3")).not_saved(),
        Property::new("SmokeParticleSize", Type::Vector, Some("1,1")).not_saved(),
        Property::new(
            "SparkParticleColorMultiplier",
            Type::Color,
            Some("255,255,255,255"),
        )
        .not_saved(),
        Property::new("SparkParticleInterval", Type::Float, Some("50")).not_saved(),
        Property::new("SparkParticleLifetime", Type::Float, Some("0")).not_saved(),
        Property::new("Range", Type::Float, Some("500"))
            .range(0.0, 5000.0)
            .not_saved(),
        Property::new("RangeMultiplierInWalls", Type::Float, Some("25"))
            .range(0.0, 1000.0)
            .not_saved(),
        Property::new("RaycastRange", Type::Float, Some("0"))
            .range(0.0, 5000.0)
            .not_saved(),
        Property::new("DischargeDuration", Type::Float, Some("0.25"))
            .range(0.0, 60.0)
            .decimals(2)
            .step(0.1)
            .not_saved(),
        Property::new("Reload", Type::Float, Some("0.25"))
            .range(0.0, 60.0)
            .decimals(2)
            .step(0.1)
            .not_saved(),
        Property::new("MainArcVariance", Type::Float, Some("0.5"))
            .range(0.0, 1.0)
            .decimals(2)
            .step(0.01)
            .not_saved(),
        Property::new("ChildArcVariance", Type::Float, Some("0.25"))
            .range(0.0, 1.0)
            .decimals(2)
            .step(0.01)
            .not_saved(),
        Property::new(
            "ChildArcVarianceAcrossStructures",
            Type::Float,
            Some("0.05"),
        )
        .range(0.0, 1.0)
        .decimals(2)
        .step(0.01)
        .not_saved(),
        Property::new("OutdoorsOnly", Type::Bool, Some("False")),
    ],
};

/// `Engine`.
pub static ENGINE: Kind = Kind {
    name: "Engine",
    base: Some(&POWERED),
    own: &[
        Property::new("MaxForce", Type::Float, Some("500")).range(0.0, 10000000.0),
        Property::new("PropellerPos", Type::Vector, Some("0,0")),
        Property::new("DisablePropellerDamage", Type::Bool, Some("False")),
        Property::new("DisablePropellerParticles", Type::Bool, Some("False")),
        Property::new("RotationAffectsThrustDirection", Type::Bool, Some("True")).own(),
    ],
};

/// `EntitySpawnerComponent`.
pub static ENTITY_SPAWNER_COMPONENT: Kind = Kind {
    name: "EntitySpawnerComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("ItemIdentifier", Type::Text, Some("")),
        Property::new("SpeciesName", Type::Text, Some("")),
        Property::new("OnlySpawnWhenCrewInRange", Type::Bool, Some("True")),
        Property::new(
            "CrewAreaShape",
            Type::Choice(&["Rectangle", "Circle"]),
            Some("Rectangle"),
        ),
        Property::new("CrewAreaBounds", Type::Vector, Some("500,500"))
            .range(0.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("CrewAreaRadius", Type::Float, Some("500"))
            .range(0.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("CrewAreaOffset", Type::Vector, Some("0,0"))
            .range(-2_147_483_648.0, 2_147_483_647.0)
            .step(10.0),
        Property::new(
            "SpawnAreaShape",
            Type::Choice(&["Rectangle", "Circle"]),
            Some("Rectangle"),
        ),
        Property::new("SpawnAreaBounds", Type::Vector, Some("500,500"))
            .range(0.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("SpawnAreaRadius", Type::Float, Some("500"))
            .range(0.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("SpawnAreaOffset", Type::Vector, Some("0,0"))
            .range(-2_147_483_648.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("SpawnTimerRange", Type::Vector, Some("10,40"))
            .range(-2_147_483_648.0, 2_147_483_647.0)
            .step(1.0),
        Property::new("SpawnAmountRange", Type::Vector, Some("1,3"))
            .range(1.0, 2_147_483_647.0)
            .decimals(0)
            .step(1.0),
        Property::new("MaximumAmount", Type::Int, Some("8")).range(0.0, 2_147_483_647.0),
        Property::new("MaximumAmountInArea", Type::Int, Some("8")).range(0.0, 2_147_483_647.0),
        Property::new("MaximumAmountRangePadding", Type::Float, Some("500"))
            .range(0.0, 2_147_483_647.0)
            .step(10.0),
        Property::new("PreloadCharacter", Type::Bool, Some("False")),
        Property::new(
            "AffectedByPvPSpawnMonstersSetting",
            Type::Bool,
            Some("False"),
        ),
    ],
};

/// `EqualsComponent`.
pub static EQUALS_COMPONENT: Kind = Kind {
    name: "EqualsComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
        Property::new("Value1", Type::Text, Some(""))
            .in_game()
            .own(),
        Property::new("Value2", Type::Text, Some(""))
            .in_game()
            .own(),
        Property::new("TimeFrame", Type::Float, Some("0"))
            .in_game()
            .decimals(2)
            .own(),
    ],
};

/// `ExponentiationComponent`.
pub static EXPONENTIATION_COMPONENT: Kind = Kind {
    name: "ExponentiationComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("Exponent", Type::Float, Some("1"))
        .in_game()
        .not_saved()
        .own()],
};

/// `Fabricator`.
pub static FABRICATOR: Kind = Kind {
    name: "Fabricator",
    base: Some(&POWERED),
    own: &[Property::new("FabricationSpeed", Type::Float, Some("1")).range(0.1, 1000.0)],
};

/// `Holdable`.
pub static HOLDABLE: Kind = Kind {
    name: "Holdable",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("DisallowAttachingOverTags", Type::Text, Some("")),
        Property::new("EquipRotationDegrees", Type::Float, Some("90")).not_saved(),
        Property::new("EquipRotationDuration", Type::Float, Some("0.15")).not_saved(),
        Property::new("SpriteDepthWhenDropped", Type::Float, Some("0.55"))
            .when(When::Attachable, false)
            .range(0.0, 0.999)
            .decimals(3)
            .not_saved(),
        Property::new("MsgWhenDropped", Type::Text, Some("")).translated("ItemMsg"),
        Property::new("CanBeUnheld", Type::Bool, Some("True")),
    ],
};

/// `ItemContainer`.
pub static ITEM_CONTAINER: Kind = Kind {
    name: "ItemContainer",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("ContainableRestrictions", Type::Text, Some("")),
        Property::new("AutoFill", Type::Bool, Some("True")),
    ],
};

/// `ItemLabel`.
pub static ITEM_LABEL: Kind = Kind {
    name: "ItemLabel",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Text", Type::Text, Some(""))
            .longest(100)
            .translated("Label.")
            .own(),
        Property::new("IgnoreLocalization", Type::Bool, Some("False")),
        Property::new("TextColor", Type::Color, Some("0,0,0,255")).own(),
        Property::new("TextScale", Type::Float, Some("1"))
            .range(0.0, 10.0)
            .own(),
        Property::new("Scrollable", Type::Bool, Some("False")),
    ],
};

/// `LightComponent`.
pub static LIGHT_COMPONENT: Kind = Kind {
    name: "LightComponent",
    base: Some(&POWERED),
    own: &[
        Property::new("Range", Type::Float, Some("100"))
            .range(0.0, 2048.0)
            .own(),
        Property::new("CastShadows", Type::Bool, Some("True")).own(),
        Property::new("DrawBehindSubs", Type::Bool, Some("False")).own(),
        Property::new("IsOn", Type::Bool, Some("False")).own(),
        Property::new("Flicker", Type::Float, Some("0")).not_saved(),
        Property::new("FlickerSpeed", Type::Float, Some("1")).not_saved(),
        Property::new("PulseFrequency", Type::Float, Some("0")),
        Property::new("PulseAmount", Type::Float, Some("0"))
            .range(0.0, 1.0)
            .decimals(2),
        Property::new("BlinkFrequency", Type::Float, Some("0")),
        Property::new("LightColor", Type::Color, Some("255,255,255,255"))
            .in_game()
            .fallback("connection.setcolor")
            .own(),
    ],
};

/// `MeleeWeapon`.
pub static MELEE_WEAPON: Kind = Kind {
    name: "MeleeWeapon",
    base: Some(&HOLDABLE),
    own: &[
        Property::new("Swing", Type::Bool, Some("True")).not_saved(),
        Property::new("SwingPos", Type::Vector, Some("2,0")).not_saved(),
        Property::new("SwingForce", Type::Vector, Some("3,-1")).not_saved(),
    ],
};

/// `MemoryComponent`.
pub static MEMORY_COMPONENT: Kind = Kind {
    name: "MemoryComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxValueLength", Type::Int, Some("200")).not_saved(),
        Property::new("Value", Type::Text, Some("")).in_game().own(),
        Property::new("Writeable", Type::Bool, Some("True")).own(),
    ],
};

/// `MiniMap`.
pub static MINI_MAP: Kind = Kind {
    name: "MiniMap",
    base: Some(&POWERED),
    own: &[
        Property::new("RequireWaterDetectors", Type::Bool, Some("False")),
        Property::new("RequireOxygenDetectors", Type::Bool, Some("True")),
        Property::new("ShowHullIntegrity", Type::Bool, Some("True")),
        Property::new("EnableHullStatus", Type::Bool, Some("True")),
        Property::new("EnableElectricalView", Type::Bool, Some("True")),
        Property::new("EnableItemFinder", Type::Bool, Some("True")),
    ],
};

/// `ModuloComponent`.
pub static MODULO_COMPONENT: Kind = Kind {
    name: "ModuloComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("Modulus", Type::Float, Some("1"))
        .in_game()
        .not_saved()
        .own()],
};

/// `MotionSensor`.
pub static MOTION_SENSOR: Kind = Kind {
    name: "MotionSensor",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new(
            "Target",
            Type::Flags(&["Human", "Monster", "Wall", "Pet", "Submarine", "Outpost"]),
            Some("Human, Monster, Wall, Pet"),
        )
        .in_game()
        .own(),
        Property::new("TargetCharacters", Type::Text, Some("")).own(),
        Property::new("IgnoreDead", Type::Bool, Some("False"))
            .in_game()
            .own(),
        Property::new("RangeX", Type::Float, Some("0"))
            .in_game()
            .own(),
        Property::new("RangeY", Type::Float, Some("0"))
            .in_game()
            .own(),
        Property::new("DetectOffset", Type::Vector, Some("0,0")).in_game(),
        Property::new("UpdateInterval", Type::Float, Some("0.1"))
            .range(0.1, 100.0)
            .decimals(2)
            .own(),
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
        Property::new("MinimumVelocity", Type::Float, Some("0"))
            .in_game()
            .decimals(3)
            .own(),
    ],
};

/// `NameTag`.
pub static NAME_TAG: Kind = Kind {
    name: "NameTag",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("WrittenName", Type::Text, Some(""))
        .in_game()
        .longest(32)
        .not_saved()
        .own()],
};

/// `NotComponent`.
pub static NOT_COMPONENT: Kind = Kind {
    name: "NotComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("ContinuousOutput", Type::Bool, Some("False"))
        .in_game()
        .own()],
};

/// `OscillatorComponent`.
pub static OSCILLATOR_COMPONENT: Kind = Kind {
    name: "OscillatorComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new(
            "OutputType",
            Type::Choice(&["Pulse", "Sawtooth", "Sine", "Square", "Triangle"]),
            Some("Pulse"),
        )
        .in_game()
        .own(),
        Property::new("Frequency", Type::Float, Some("1"))
            .in_game()
            .decimals(2)
            .own(),
    ],
};

/// `OxygenGenerator`.
pub static OXYGEN_GENERATOR: Kind = Kind {
    name: "OxygenGenerator",
    base: Some(&POWERED),
    own: &[Property::new("GeneratedAmount", Type::Float, Some("400")).own()],
};

/// `Planter`.
pub static PLANTER: Kind = Kind {
    name: "Planter",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("CurrentWater", Type::Float, Some("0")),
        Property::new("Fertilizer", Type::Float, Some("0")),
    ],
};

/// `PowerContainer`.
pub static POWER_CONTAINER: Kind = Kind {
    name: "PowerContainer",
    base: Some(&POWERED),
    own: &[
        Property::new("MaxOutPut", Type::Float, Some("10")),
        Property::new("Capacity", Type::Float, Some("10")),
        Property::new("Charge", Type::Float, Some("0")),
        Property::new("MaxRechargeSpeed", Type::Float, Some("10")),
        Property::new("RechargeSpeed", Type::Float, Some("0")),
        Property::new("Efficiency", Type::Float, Some("0.95"))
            .range(0.0, 1.0)
            .decimals(2),
        Property::new("FlipIndicator", Type::Bool, Some("False")),
    ],
};

/// `PowerTransfer`.
pub static POWER_TRANSFER: Kind = Kind {
    name: "PowerTransfer",
    base: Some(&POWERED),
    own: &[
        Property::new("CanBeOverloaded", Type::Bool, Some("True")),
        Property::new("OverloadVoltage", Type::Float, Some("2")).range(1.0, f32::MAX),
        Property::new("FireProbability", Type::Float, Some("0.15")).range(0.0, 1.0),
    ],
};

/// `Propulsion`.
pub static PROPULSION: Kind = Kind {
    name: "Propulsion",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Force", Type::Float, Some("0"))
            .range(-1000.0, 1000.0)
            .not_saved(),
        Property::new("FixedForce", Type::Vector, Some("0,0")).not_saved(),
        Property::new("MaxVelocity", Type::Float, Some("64"))
            .range(0.0, 64.0)
            .not_saved(),
    ],
};

/// `Pump`.
pub static PUMP: Kind = Kind {
    name: "Pump",
    base: Some(&POWERED),
    own: &[
        Property::new("MaxFlow", Type::Float, Some("80"))
            .not_saved()
            .own(),
        Property::new("IsOn", Type::Bool, Some("True")).own(),
    ],
};

/// `Quality`.
pub static QUALITY: Kind = Kind {
    name: "Quality",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("QualityLevel", Type::Int, Some("0")).range(0.0, 3.0)],
};

/// `RangedWeapon`.
pub static RANGED_WEAPON: Kind = Kind {
    name: "RangedWeapon",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("Penetration", Type::Float, Some("0")).range(0.0, 1.0)],
};

/// `Reactor`.
pub static REACTOR: Kind = Kind {
    name: "Reactor",
    base: Some(&REACTOR_BASE),
    own: &[
        Property::new("MeltdownDelay", Type::Float, Some("120")).range(0.0, f32::MAX),
        Property::new("FireDelay", Type::Float, Some("30")).range(0.0, f32::MAX),
        Property::new("ExplosionDamagesOtherSubs", Type::Bool, Some("True")),
    ],
};

/// `ReactorBase`.
pub static REACTOR_BASE: Kind = Kind {
    name: "ReactorBase",
    base: Some(&POWERED),
    own: &[
        Property::new("MaxPowerOutput", Type::Float, Some("10000"))
            .range(0.0, f32::MAX)
            .own(),
        Property::new("FuelConsumptionRate", Type::Float, Some("0.2"))
            .range(0.0, 1000.0)
            .decimals(3),
    ],
};

/// `RegExFindComponent`.
pub static REG_EX_FIND_COMPONENT: Kind = Kind {
    name: "RegExFindComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("UseCaptureGroup", Type::Bool, Some("False"))
            .in_game()
            .own(),
        Property::new("OutputEmptyCaptureGroup", Type::Bool, Some("False"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
        Property::new("ContinuousOutput", Type::Bool, Some("True"))
            .in_game()
            .own(),
        Property::new("Expression", Type::Text, Some(""))
            .in_game()
            .own(),
    ],
};

/// `RelayComponent`.
pub static RELAY_COMPONENT: Kind = Kind {
    name: "RelayComponent",
    base: Some(&POWER_TRANSFER),
    own: &[
        Property::new("MaxPower", Type::Float, Some("1000")),
        Property::new("IsOn", Type::Bool, Some("True"))
            .in_game()
            .own(),
    ],
};

/// `RepairTool`.
pub static REPAIR_TOOL: Kind = Kind {
    name: "RepairTool",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("BarrelRotation", Type::Float, Some("0"))
        .range(0.0, 360.0)
        .min_max()
        .not_saved()],
};

/// `Repairable`.
pub static REPAIRABLE: Kind = Kind {
    name: "Repairable",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("DeteriorationSpeed", Type::Float, Some("0"))
            .range(0.0, 100.0)
            .decimals(2),
        Property::new("MinDeteriorationDelay", Type::Float, Some("0"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("MaxDeteriorationDelay", Type::Float, Some("0"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("MinDeteriorationCondition", Type::Float, Some("50")).range(0.0, 100.0),
        Property::new("RepairThreshold", Type::Float, Some("80")).range(0.0, 100.0),
        Property::new("MaxStressDeteriorationMultiplier", Type::Float, Some("1"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("StressDeteriorationThreshold", Type::Float, Some("0.5"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("StressDeteriorationIncreaseSpeed", Type::Float, Some("0.1"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("StressDeteriorationDecreaseSpeed", Type::Float, Some("0.1"))
            .range(0.0, 1000.0)
            .decimals(2),
        Property::new("FixDurationLowSkill", Type::Float, Some("100")).range(0.0, 100.0),
        Property::new("FixDurationHighSkill", Type::Float, Some("10")).range(0.0, 100.0),
    ],
};

/// `SignalCheckComponent`.
pub static SIGNAL_CHECK_COMPONENT: Kind = Kind {
    name: "SignalCheckComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
        Property::new("TargetSignal", Type::Text, Some(""))
            .in_game()
            .own(),
    ],
};

/// `SmokeDetector`.
pub static SMOKE_DETECTOR: Kind = Kind {
    name: "SmokeDetector",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
    ],
};

/// `Sonar`.
pub static SONAR: Kind = Kind {
    name: "Sonar",
    base: Some(&POWERED),
    own: &[
        Property::new("UseTransducers", Type::Bool, Some("False")).not_saved(),
        Property::new("CenterOnTransducers", Type::Bool, Some("False")).not_saved(),
        Property::new("HasMineralScanner", Type::Bool, Some("False")).not_saved(),
    ],
};

/// `Steering`.
pub static STEERING: Kind = Kind {
    name: "Steering",
    base: Some(&POWERED),
    own: &[
        Property::new("NeutralBallastLevel", Type::Float, Some("0.5"))
            .range(0.0, 1.0)
            .decimals(4),
    ],
};

/// `StringComponent`.
pub static STRING_COMPONENT: Kind = Kind {
    name: "StringComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("TimeFrame", Type::Float, Some("0"))
        .in_game()
        .decimals(2)
        .own()],
};

/// `Terminal`.
pub static TERMINAL: Kind = Kind {
    name: "Terminal",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("WelcomeMessage", Type::Text, Some(""))
            .in_game()
            .translated("terminalwelcomemsg.")
            .own(),
        Property::new("UseMonospaceFont", Type::Bool, Some("False")).own(),
        Property::new("TextColor", Type::Color, Some("50,205,50,255")).own(),
        Property::new("LineStartSymbol", Type::Text, Some("> ")),
        Property::new("Readonly", Type::Bool, Some("False")),
    ],
};

/// `TriggerComponent`.
pub static TRIGGER_COMPONENT: Kind = Kind {
    name: "TriggerComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Force", Type::Float, Some("0")).own(),
        Property::new("DirectionalForce", Type::Vector, Some("0,0")).own(),
        Property::new("RelativeDirectionalForce", Type::Bool, Some("False")).own(),
        Property::new("VerticalForce", Type::Bool, Some("True")).own(),
        Property::new("HorizontalForce", Type::Bool, Some("True")).own(),
        Property::new("DistanceBasedForce", Type::Bool, Some("False")).own(),
        Property::new("ForceFluctuation", Type::Bool, Some("False")).own(),
        Property::new("Radius", Type::Float, Some("0")),
        Property::new("Width", Type::Float, Some("0")),
        Property::new("Height", Type::Float, Some("0")),
        Property::new("BodyOffset", Type::Vector, Some("0,0")),
    ],
};

/// `TrigonometricFunctionComponent`.
pub static TRIGONOMETRIC_FUNCTION_COMPONENT: Kind = Kind {
    name: "TrigonometricFunctionComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new("UseRadians", Type::Bool, Some("False"))
        .in_game()
        .own()],
};

/// `Turret`.
pub static TURRET: Kind = Kind {
    name: "Turret",
    base: Some(&POWERED),
    own: &[
        Property::new("RecoilDistance", Type::Float, Some("0"))
            .range(0.0, f32::MAX)
            .not_saved(),
        Property::new("SpinningBarrelDistance", Type::Float, Some("0"))
            .range(0.0, f32::MAX)
            .not_saved(),
        Property::new("Reload", Type::Float, Some("5"))
            .range(0.0, 1000.0)
            .decimals(3)
            .not_saved(),
        Property::new("ShotsPerBurst", Type::Int, Some("1"))
            .range(1.0, 100.0)
            .not_saved(),
        Property::new("DelayBetweenBursts", Type::Float, Some("0"))
            .range(0.0, 1000.0)
            .decimals(3)
            .not_saved(),
        Property::new("RetractionDurationMultiplier", Type::Float, Some("1"))
            .range(0.0, 10.0)
            .decimals(2)
            .step(0.1)
            .not_saved(),
        Property::new("RecoilTime", Type::Float, Some("0.1"))
            .range(0.0, 10.0)
            .decimals(2)
            .step(0.1)
            .not_saved(),
        Property::new("RetractionDelay", Type::Float, Some("0"))
            .range(0.0, 1000.0)
            .decimals(2)
            .step(0.1)
            .not_saved(),
        Property::new("RotationLimits", Type::Vector, Some("0,0"))
            .min_max()
            .own(),
        Property::new("SpringStiffnessLowSkill", Type::Float, Some("5"))
            .range(0.0, 1000.0)
            .decimals(2)
            .not_saved(),
        Property::new("SpringStiffnessHighSkill", Type::Float, Some("2"))
            .range(0.0, 1000.0)
            .decimals(2)
            .not_saved(),
        Property::new("SpringDampingLowSkill", Type::Float, Some("50"))
            .range(0.0, 1000.0)
            .decimals(2)
            .not_saved(),
        Property::new("SpringDampingHighSkill", Type::Float, Some("10"))
            .range(0.0, 1000.0)
            .decimals(2)
            .not_saved(),
        Property::new("RotationSpeedLowSkill", Type::Float, Some("1"))
            .range(0.0, 100.0)
            .decimals(2)
            .not_saved(),
        Property::new("RotationSpeedHighSkill", Type::Float, Some("5"))
            .range(0.0, 100.0)
            .decimals(2)
            .not_saved(),
        Property::new("HudTint", Type::Color, Some("0,0,0,0")).follows_swap(),
        Property::new("AutoOperate", Type::Bool, Some("False"))
            .follows_swap()
            .header("sp.turret.AutoOperate.propertyheader"),
        Property::new("AllowAutoOperateWithWiring", Type::Bool, Some("False")).follows_swap(),
        Property::new("RandomAimAmount", Type::Float, Some("0")).follows_swap(),
        Property::new("RandomAimMinTime", Type::Float, Some("0")).follows_swap(),
        Property::new("RandomAimMaxTime", Type::Float, Some("0")).follows_swap(),
        Property::new("RandomMovement", Type::Bool, Some("False")).follows_swap(),
        Property::new("AimDelay", Type::Bool, Some("False")).follows_swap(),
        Property::new("TargetCharacters", Type::Bool, Some("True")).follows_swap(),
        Property::new("TargetMonsters", Type::Bool, Some("True")).follows_swap(),
        Property::new("TargetHumans", Type::Bool, Some("True")).follows_swap(),
        Property::new("TargetSubmarines", Type::Bool, Some("True")).follows_swap(),
        Property::new("TargetItems", Type::Bool, Some("True")).follows_swap(),
        Property::new("FriendlyTag", Type::Identifier, Some("")).follows_swap(),
        Property::new(
            "FriendlyTeamType",
            Type::Choice(&["OwnSub", "Team1", "Team2", "FriendlyNPC", "NoneTeam"]),
            Some("OwnSub"),
        )
        .follows_swap(),
        Property::new("BarrelPos", Type::Vector, Some("0,0"))
            .decimals(0)
            .step(1.0)
            .not_saved(),
        Property::new("MaxChargeTime", Type::Float, Some("0"))
            .step(1.0)
            .not_saved(),
        Property::new("FiringOffset", Type::Vector, Some("0,0"))
            .decimals(0)
            .step(1.0)
            .not_saved(),
        Property::new("AlternatingFiringOffset", Type::Bool, Some("False")).not_saved(),
        Property::new("LaunchImpulse", Type::Float, Some("0")).not_saved(),
        Property::new("Spread", Type::Float, Some("0")).not_saved(),
    ],
};

/// `Vent`.
pub static VENT: Kind = Kind {
    name: "Vent",
    base: Some(&ITEM_COMPONENT),
    own: &[Property::new(
        "LinkWithOtherVentsIdOrTag",
        Type::Text,
        Some(""),
    )],
};

/// `WaterDetector`.
pub static WATER_DETECTOR: Kind = Kind {
    name: "WaterDetector",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("MaxOutputLength", Type::Int, Some("200")).not_saved(),
        Property::new("Output", Type::Text, Some("1"))
            .in_game()
            .own(),
        Property::new("FalseOutput", Type::Text, Some("0"))
            .in_game()
            .own(),
    ],
};

/// `WifiComponent`.
pub static WIFI_COMPONENT: Kind = Kind {
    name: "WifiComponent",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Range", Type::Float, Some("20000"))
            .not_saved()
            .own(),
        Property::new("Channel", Type::Int, Some("0"))
            .in_game()
            .own(),
        Property::new("AllowCrossTeamCommunication", Type::Bool, Some("False")).own(),
        Property::new("LinkToChat", Type::Bool, Some("False"))
            .when(When::WifiChat, true)
            .not_saved()
            .own(),
        Property::new("MinChatMessageInterval", Type::Float, Some("1")),
        Property::new("DiscardDuplicateChatMessages", Type::Bool, Some("False")),
    ],
};

/// `Wire`.
pub static WIRE: Kind = Kind {
    name: "Wire",
    base: Some(&ITEM_COMPONENT),
    own: &[
        Property::new("Width", Type::Float, Some("0.3"))
            .range(0.01, 10.0)
            .decimals(2)
            .not_saved(),
        Property::new("NoAutoLock", Type::Bool, Some("False")).own(),
        Property::new("UseSpriteDepth", Type::Bool, Some("False")),
    ],
};

/// The kinds of the components the game has, by the names of their types.
pub static COMPONENTS: &[(&str, &Kind)] = &[
    ("AdderComponent", &ARITHMETIC_COMPONENT),
    ("AndComponent", &BOOLEAN_OPERATOR_COMPONENT),
    ("ArithmeticComponent", &ARITHMETIC_COMPONENT),
    ("BooleanOperatorComponent", &BOOLEAN_OPERATOR_COMPONENT),
    ("ButtonTerminal", &BUTTON_TERMINAL),
    ("CircuitBox", &CIRCUIT_BOX),
    ("ColorComponent", &COLOR_COMPONENT),
    ("ConcatComponent", &CONCAT_COMPONENT),
    ("ConnectionPanel", &CONNECTION_PANEL),
    (
        "ConnectionSelectorComponent",
        &CONNECTION_SELECTOR_COMPONENT,
    ),
    ("Controller", &CONTROLLER),
    ("CustomInterface", &ITEM_COMPONENT),
    ("Deconstructor", &DECONSTRUCTOR),
    ("DelayComponent", &DELAY_COMPONENT),
    ("DemultiplexerComponent", &CONNECTION_SELECTOR_COMPONENT),
    ("DivideComponent", &ARITHMETIC_COMPONENT),
    ("DockingPort", &DOCKING_PORT),
    ("Door", &DOOR),
    ("ElectricalDischarger", &ELECTRICAL_DISCHARGER),
    ("Engine", &ENGINE),
    ("EntitySpawnerComponent", &ENTITY_SPAWNER_COMPONENT),
    ("EqualsComponent", &EQUALS_COMPONENT),
    ("ExponentiationComponent", &EXPONENTIATION_COMPONENT),
    ("Fabricator", &FABRICATOR),
    ("FunctionComponent", &ITEM_COMPONENT),
    ("GeneticMaterial", &ITEM_COMPONENT),
    ("GreaterComponent", &EQUALS_COMPONENT),
    ("Growable", &ITEM_COMPONENT),
    ("Holdable", &HOLDABLE),
    ("IdCard", &ITEM_COMPONENT),
    ("ItemContainer", &ITEM_CONTAINER),
    ("ItemLabel", &ITEM_LABEL),
    ("Ladder", &ITEM_COMPONENT),
    ("LevelResource", &ITEM_COMPONENT),
    ("LightComponent", &LIGHT_COMPONENT),
    ("LinkedControllerCharacterComponent", &ITEM_COMPONENT),
    ("MeleeWeapon", &MELEE_WEAPON),
    ("MemoryComponent", &MEMORY_COMPONENT),
    ("MiniMap", &MINI_MAP),
    ("ModuloComponent", &MODULO_COMPONENT),
    ("MotionSensor", &MOTION_SENSOR),
    ("MultiplexerComponent", &CONNECTION_SELECTOR_COMPONENT),
    ("MultiplyComponent", &ARITHMETIC_COMPONENT),
    ("NameTag", &NAME_TAG),
    ("NotComponent", &NOT_COMPONENT),
    ("OrComponent", &BOOLEAN_OPERATOR_COMPONENT),
    ("OscillatorComponent", &OSCILLATOR_COMPONENT),
    ("OutpostTerminal", &ITEM_COMPONENT),
    ("OxygenDetector", &ITEM_COMPONENT),
    ("OxygenGenerator", &OXYGEN_GENERATOR),
    ("Pickable", &ITEM_COMPONENT),
    ("Planter", &PLANTER),
    ("PowerContainer", &POWER_CONTAINER),
    ("PowerDistributor", &POWER_TRANSFER),
    ("PowerTransfer", &POWER_TRANSFER),
    ("Powered", &POWERED),
    ("Projectile", &ITEM_COMPONENT),
    ("Propulsion", &PROPULSION),
    ("Pump", &PUMP),
    ("Quality", &QUALITY),
    ("RangedWeapon", &RANGED_WEAPON),
    ("Reactor", &REACTOR),
    ("ReactorBase", &REACTOR_BASE),
    ("RegExFindComponent", &REG_EX_FIND_COMPONENT),
    ("RelayComponent", &RELAY_COMPONENT),
    ("RemoteController", &ITEM_COMPONENT),
    ("RepairTool", &REPAIR_TOOL),
    ("Repairable", &REPAIRABLE),
    ("Rope", &ITEM_COMPONENT),
    ("Scanner", &ITEM_COMPONENT),
    ("SelectiveColliderComponent", &ITEM_COMPONENT),
    ("SignalCheckComponent", &SIGNAL_CHECK_COMPONENT),
    ("SmokeDetector", &SMOKE_DETECTOR),
    ("Sonar", &SONAR),
    ("SonarTransducer", &POWERED),
    ("Sprayer", &RANGED_WEAPON),
    ("StatusHUD", &ITEM_COMPONENT),
    ("Steering", &STEERING),
    ("StringComponent", &STRING_COMPONENT),
    ("SubtractComponent", &ARITHMETIC_COMPONENT),
    ("SwappableProsthetic", &ITEM_COMPONENT),
    ("Terminal", &TERMINAL),
    ("Throwable", &HOLDABLE),
    ("TriggerComponent", &TRIGGER_COMPONENT),
    (
        "TrigonometricFunctionComponent",
        &TRIGONOMETRIC_FUNCTION_COMPONENT,
    ),
    ("Turret", &TURRET),
    ("TurretAmmo", &ITEM_COMPONENT),
    ("Vent", &VENT),
    ("WaterDetector", &WATER_DETECTOR),
    ("Wearable", &ITEM_COMPONENT),
    ("WifiComponent", &WIFI_COMPONENT),
    ("Wire", &WIRE),
    ("XorComponent", &BOOLEAN_OPERATOR_COMPONENT),
];
