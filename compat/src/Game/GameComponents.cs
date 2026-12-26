// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// The components of the game as mods find them on items: their names, which one is a kind of which, and the properties content can
// set. The simulation has them; these only ask it. What a mod needs beyond that stands in Components.cs.

using System;
using System.Collections.Generic;
using Microsoft.Xna.Framework;

namespace Barotrauma.Items.Components
{
    internal static class GameComponents
    {
        public static readonly Dictionary<string, Func<Item, ItemComponent>> All = new(StringComparer.OrdinalIgnoreCase)
        {
            ["AdderComponent"] = i => new AdderComponent(i),
            ["AndComponent"] = i => new AndComponent(i),
            ["ArithmeticComponent"] = i => new ArithmeticComponent(i),
            ["BooleanOperatorComponent"] = i => new BooleanOperatorComponent(i),
            ["ButtonTerminal"] = i => new ButtonTerminal(i),
            ["CircuitBox"] = i => new CircuitBox(i),
            ["ColorComponent"] = i => new ColorComponent(i),
            ["ConcatComponent"] = i => new ConcatComponent(i),
            ["ConnectionPanel"] = i => new ConnectionPanel(i),
            ["Controller"] = i => new Controller(i),
            ["CustomInterface"] = i => new CustomInterface(i),
            ["DelayComponent"] = i => new DelayComponent(i),
            ["DivideComponent"] = i => new DivideComponent(i),
            ["DockingPort"] = i => new DockingPort(i),
            ["Door"] = i => new Door(i),
            ["ElectricalDischarger"] = i => new ElectricalDischarger(i),
            ["Engine"] = i => new Engine(i),
            ["EntitySpawnerComponent"] = i => new EntitySpawnerComponent(i),
            ["EqualsComponent"] = i => new EqualsComponent(i),
            ["ExponentiationComponent"] = i => new ExponentiationComponent(i),
            ["Fabricator"] = i => new Fabricator(i),
            ["FunctionComponent"] = i => new FunctionComponent(i),
            ["GeneticMaterial"] = i => new GeneticMaterial(i),
            ["GreaterComponent"] = i => new GreaterComponent(i),
            ["Growable"] = i => new Growable(i),
            ["Holdable"] = i => new Holdable(i),
            ["IdCard"] = i => new IdCard(i),
            ["ItemContainer"] = i => new ItemContainer(i),
            ["ItemLabel"] = i => new ItemLabel(i),
            ["Ladder"] = i => new Ladder(i),
            ["LevelResource"] = i => new LevelResource(i),
            ["LightComponent"] = i => new LightComponent(i),
            ["LinkedControllerCharacterComponent"] = i => new LinkedControllerCharacterComponent(i),
            ["MeleeWeapon"] = i => new MeleeWeapon(i),
            ["MemoryComponent"] = i => new MemoryComponent(i),
            ["MiniMap"] = i => new MiniMap(i),
            ["ModuloComponent"] = i => new ModuloComponent(i),
            ["MotionSensor"] = i => new MotionSensor(i),
            ["MultiplyComponent"] = i => new MultiplyComponent(i),
            ["NameTag"] = i => new NameTag(i),
            ["NotComponent"] = i => new NotComponent(i),
            ["OrComponent"] = i => new OrComponent(i),
            ["OscillatorComponent"] = i => new OscillatorComponent(i),
            ["OutpostTerminal"] = i => new OutpostTerminal(i),
            ["OxygenDetector"] = i => new OxygenDetector(i),
            ["OxygenGenerator"] = i => new OxygenGenerator(i),
            ["Pickable"] = i => new Pickable(i),
            ["Planter"] = i => new Planter(i),
            ["PowerContainer"] = i => new PowerContainer(i),
            ["PowerDistributor"] = i => new PowerDistributor(i),
            ["PowerTransfer"] = i => new PowerTransfer(i),
            ["Powered"] = i => new Powered(i),
            ["Projectile"] = i => new Projectile(i),
            ["Propulsion"] = i => new Propulsion(i),
            ["Pump"] = i => new Pump(i),
            ["Quality"] = i => new Quality(i),
            ["RangedWeapon"] = i => new RangedWeapon(i),
            ["Reactor"] = i => new Reactor(i),
            ["ReactorBase"] = i => new ReactorBase(i),
            ["RegExFindComponent"] = i => new RegExFindComponent(i),
            ["RelayComponent"] = i => new RelayComponent(i),
            ["RemoteController"] = i => new RemoteController(i),
            ["RepairTool"] = i => new RepairTool(i),
            ["Repairable"] = i => new Repairable(i),
            ["Rope"] = i => new Rope(i),
            ["Scanner"] = i => new Scanner(i),
            ["SignalCheckComponent"] = i => new SignalCheckComponent(i),
            ["SmokeDetector"] = i => new SmokeDetector(i),
            ["Sonar"] = i => new Sonar(i),
            ["SonarTransducer"] = i => new SonarTransducer(i),
            ["Sprayer"] = i => new Sprayer(i),
            ["StatusHUD"] = i => new StatusHUD(i),
            ["Steering"] = i => new Steering(i),
            ["StringComponent"] = i => new StringComponent(i),
            ["SubtractComponent"] = i => new SubtractComponent(i),
            ["Terminal"] = i => new Terminal(i),
            ["Throwable"] = i => new Throwable(i),
            ["TriggerComponent"] = i => new TriggerComponent(i),
            ["TrigonometricFunctionComponent"] = i => new TrigonometricFunctionComponent(i),
            ["Turret"] = i => new Turret(i),
            ["TurretAmmo"] = i => new TurretAmmo(i),
            ["Vent"] = i => new Vent(i),
            ["WaterDetector"] = i => new WaterDetector(i),
            ["Wearable"] = i => new Wearable(i),
            ["WifiComponent"] = i => new WifiComponent(i),
            ["Wire"] = i => new Wire(i),
            ["XorComponent"] = i => new XorComponent(i),
        };
    }

    public partial class ArithmeticComponent : ItemComponent
    {
        internal ArithmeticComponent(Item item) : base(item) { }
        public ArithmeticComponent(Item item, ContentXElement element) : base(item, element) { }

        public float ClampMax { get => Number("clampmax", 999999.0f); set => Give("clampmax", value); }
        public float ClampMin { get => Number("clampmin", -999999.0f); set => Give("clampmin", value); }
        public float TimeFrame { get => Number("timeframe"); set => Give("timeframe", value); }
    }

    public partial class AdderComponent : ArithmeticComponent
    {
        internal AdderComponent(Item item) : base(item) { }
        public AdderComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class BooleanOperatorComponent : ItemComponent
    {
        internal BooleanOperatorComponent(Item item) : base(item) { }
        public BooleanOperatorComponent(Item item, ContentXElement element) : base(item, element) { }

        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public float TimeFrame { get => Number("timeframe"); set => Give("timeframe", value); }
    }

    public partial class AndComponent : BooleanOperatorComponent
    {
        internal AndComponent(Item item) : base(item) { }
        public AndComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class ButtonTerminal : ItemComponent
    {
        internal ButtonTerminal(Item item) : base(item) { }
        public ButtonTerminal(Item item, ContentXElement element) : base(item, element) { }

        public string ActivatingItems { get => Word("activatingitems"); set => Give("activatingitems", value); }
    }

    public partial class CircuitBox : ItemComponent
    {
        internal CircuitBox(Item item) : base(item) { }
        public CircuitBox(Item item, ContentXElement element) : base(item, element) { }

        public bool Locked => Is("locked");
    }

    public partial class ColorComponent : ItemComponent
    {
        internal ColorComponent(Item item) : base(item) { }
        public ColorComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool UseHSV { get => Is("usehsv"); set => Give("usehsv", value); }
    }

    public partial class StringComponent : ItemComponent
    {
        internal StringComponent(Item item) : base(item) { }
        public StringComponent(Item item, ContentXElement element) : base(item, element) { }

        public float TimeFrame { get => Number("timeframe"); set => Give("timeframe", value); }
    }

    public partial class ConcatComponent : StringComponent
    {
        internal ConcatComponent(Item item) : base(item) { }
        public ConcatComponent(Item item, ContentXElement element) : base(item, element) { }

        public int MaxOutputLength { get => Whole("maxoutputlength", 256); set => Give("maxoutputlength", value); }
        public string Separator { get => Word("separator"); set => Give("separator", value); }
    }

    public partial class ConnectionPanel : ItemComponent
    {
        internal ConnectionPanel(Item item) : base(item) { }
        public ConnectionPanel(Item item, ContentXElement element) : base(item, element) { }

        public bool Locked { get => Is("locked"); set => Give("locked", value); }
    }

    public partial class Controller
    {
        public bool AllowPuttingInOtherCharacters { get => Is("allowputtinginothercharacters"); set => Give("allowputtinginothercharacters", value); }
        public bool AllowSelectingWhenSelectedByBot { get => Is("allowselectingwhenselectedbybot", true); set => Give("allowselectingwhenselectedbybot", value); }
        public bool AllowSelectingWhenSelectedByOther { get => Is("allowselectingwhenselectedbyother", true); set => Give("allowselectingwhenselectedbyother", value); }
        public bool CanBeSelectedByCharacters { get => Is("canbeselectedbycharacters", true); set => Give("canbeselectedbycharacters", value); }
        public bool DrawUserBehind { get => Is("drawuserbehind"); set => Give("drawuserbehind", value); }
        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public bool ForceUserToStayAttached { get => Is("forceusertostayattached"); set => Give("forceusertostayattached", value); }
        public bool HideAllItemComponentHUDs { get => Is("hideallitemcomponenthuds"); set => Give("hideallitemcomponenthuds", value); }
        public bool HideHUD { get => Is("hidehud", true); set => Give("hidehud", value); }
        public bool IsSecondaryItem => Is("issecondaryitem");
        public bool IsToggle { get => Is("istoggle"); set => Give("istoggle", value); }
        public string KickOutCharacterMsg { get => Word("kickoutcharactermsg"); set => Give("kickoutcharactermsg", value); }
        public bool NonInteractableWhenFlippedX { get => Is("noninteractablewhenflippedx"); set => Give("noninteractablewhenflippedx", value); }
        public bool NonInteractableWhenFlippedY { get => Is("noninteractablewhenflippedy"); set => Give("noninteractablewhenflippedy", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public string PutOtherCharacterMsg { get => Word("putothercharactermsg"); set => Give("putothercharactermsg", value); }
        public bool RequirePower { get => Is("requirepower"); set => Give("requirepower", value); }
        public bool SelectingKicksCharacterOut { get => Is("selectingkickscharacterout"); set => Give("selectingkickscharacterout", value); }
        public Identifier SpawnItemOnSelected => Named("spawnitemonselected");
        public bool State { get => Is("state"); set => Give("state", value); }
    }

    public partial class CustomInterface : ItemComponent
    {
        internal CustomInterface(Item item) : base(item) { }
        public CustomInterface(Item item, ContentXElement element) : base(item, element) { }

        public bool DisableWhenOperatedByOther { get => Is("disablewhenoperatedbyother"); set => Give("disablewhenoperatedbyother", value); }
        public string ElementStates { get => Word("elementstates"); set => Give("elementstates", value); }
        public bool IsEnabled { get => Is("isenabled", true); set => Give("isenabled", value); }
        public string Label { get => Word("label"); set => Give("label", value); }
        public string Labels { get => Word("labels"); set => Give("labels", value); }
        public bool ShowInsufficientPowerWarning { get => Is("showinsufficientpowerwarning"); set => Give("showinsufficientpowerwarning", value); }
        public string Signal { get => Word("signal"); set => Give("signal", value); }
        public string Signals { get => Word("signals"); set => Give("signals", value); }
    }

    public partial class DelayComponent : ItemComponent
    {
        internal DelayComponent(Item item) : base(item) { }
        public DelayComponent(Item item, ContentXElement element) : base(item, element) { }

        public float Delay { get => Number("delay", 1.0f); set => Give("delay", value); }
        public bool ResetWhenDifferentSignalReceived { get => Is("resetwhendifferentsignalreceived"); set => Give("resetwhendifferentsignalreceived", value); }
        public bool ResetWhenSignalReceived { get => Is("resetwhensignalreceived"); set => Give("resetwhensignalreceived", value); }
    }

    public partial class DivideComponent : ArithmeticComponent
    {
        internal DivideComponent(Item item) : base(item) { }
        public DivideComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class DockingPort : ItemComponent
    {
        internal DockingPort(Item item) : base(item) { }
        public DockingPort(Item item, ContentXElement element) : base(item, element) { }

        public bool ApplyEffectsOnDocking { get => Is("applyeffectsondocking", true); set => Give("applyeffectsondocking", value); }
        public Vector2 DistanceTolerance { get => Place("distancetolerance"); set => Give("distancetolerance", value); }
        public float DockedDistance { get => Number("dockeddistance", 32.0f); set => Give("dockeddistance", value); }
        public bool IsHorizontal { get => Is("ishorizontal", true); set => Give("ishorizontal", value); }
        public bool MainDockingPort { get => Is("maindockingport"); set => Give("maindockingport", value); }
        public bool WasDocked { get => Is("wasdocked"); set => Give("wasdocked", value); }
    }

    public partial class Door : Pickable
    {
        internal Door(Item item) : base(item) { }
        public Door(Item item, ContentXElement element) : base(item, element) { }

        public bool BotsShouldKeepOpen => Is("botsshouldkeepopen");
        public float ClosingSpeed => Number("closingspeed", 3.0f);
        public bool HasIntegratedButtons => Is("hasintegratedbuttons");
        public bool Impassable { get => Is("impassable"); set => Give("impassable", value); }
        public float OpeningSpeed => Number("openingspeed", 3.0f);
        public float Stuck { get => Number("stuck"); set => Give("stuck", value); }
        public float ToggleCoolDown => Number("togglecooldown", 1.0f);
        public bool ToggleWhenClicked => Is("togglewhenclicked", true);
        public bool UseBetweenOutpostModules => Is("usebetweenoutpostmodules", true);
    }

    public partial class ElectricalDischarger : Powered
    {
        internal ElectricalDischarger(Item item) : base(item) { }
        public ElectricalDischarger(Item item, ContentXElement element) : base(item, element) { }

        public float ChildArcVariance { get => Number("childarcvariance", 0.25f); set => Give("childarcvariance", value); }
        public float ChildArcVarianceAcrossStructures { get => Number("childarcvarianceacrossstructures", 0.05f); set => Give("childarcvarianceacrossstructures", value); }
        public float DischargeDuration { get => Number("dischargeduration", 0.25f); set => Give("dischargeduration", value); }
        public bool IgnoreUser { get => Is("ignoreuser"); set => Give("ignoreuser", value); }
        public float MainArcVariance { get => Number("mainarcvariance", 0.5f); set => Give("mainarcvariance", value); }
        public bool OutdoorsOnly { get => Is("outdoorsonly"); set => Give("outdoorsonly", value); }
        public float Range { get => Number("range", 500.0f); set => Give("range", value); }
        public float RangeMultiplierInWalls { get => Number("rangemultiplierinwalls", 25.0f); set => Give("rangemultiplierinwalls", value); }
        public float RaycastRange { get => Number("raycastrange"); set => Give("raycastrange", value); }
        public float Reload { get => Number("reload", 0.25f); set => Give("reload", value); }
    }

    public partial class Engine : Powered
    {
        internal Engine(Item item) : base(item) { }
        public Engine(Item item, ContentXElement element) : base(item, element) { }

        public bool AllowBackwardsThrust { get => Is("allowbackwardsthrust", true); set => Give("allowbackwardsthrust", value); }
        public bool DisablePropellerDamage { get => Is("disablepropellerdamage"); set => Give("disablepropellerdamage", value); }
        public bool DisablePropellerParticles { get => Is("disablepropellerparticles"); set => Give("disablepropellerparticles", value); }
        public float MaxForce { get => Number("maxforce", 500.0f); set => Give("maxforce", value); }
        public Vector2 PropellerPos { get => Place("propellerpos"); set => Give("propellerpos", value); }
        public bool RotationAffectsThrustDirection { get => Is("rotationaffectsthrustdirection", true); set => Give("rotationaffectsthrustdirection", value); }
    }

    public partial class EntitySpawnerComponent : ItemComponent
    {
        internal EntitySpawnerComponent(Item item) : base(item) { }
        public EntitySpawnerComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool AffectedByPvPSpawnMonstersSetting { get => Is("affectedbypvpspawnmonsterssetting"); set => Give("affectedbypvpspawnmonsterssetting", value); }
        public bool CanSpawn { get => Is("canspawn", true); set => Give("canspawn", value); }
        public Vector2 CrewAreaBounds { get => Place("crewareabounds"); set => Give("crewareabounds", value); }
        public Vector2 CrewAreaOffset { get => Place("crewareaoffset"); set => Give("crewareaoffset", value); }
        public float CrewAreaRadius { get => Number("crewarearadius", 500.0f); set => Give("crewarearadius", value); }
        public string ItemIdentifier { get => Word("itemidentifier"); set => Give("itemidentifier", value); }
        public int MaximumAmount { get => Whole("maximumamount", 8); set => Give("maximumamount", value); }
        public int MaximumAmountInArea { get => Whole("maximumamountinarea", 8); set => Give("maximumamountinarea", value); }
        public float MaximumAmountRangePadding { get => Number("maximumamountrangepadding", 500.0f); set => Give("maximumamountrangepadding", value); }
        public bool OnlySpawnWhenCrewInRange { get => Is("onlyspawnwhencrewinrange", true); set => Give("onlyspawnwhencrewinrange", value); }
        public bool PreloadCharacter { get => Is("preloadcharacter"); set => Give("preloadcharacter", value); }
        public Vector2 SpawnAmountRange { get => Place("spawnamountrange"); set => Give("spawnamountrange", value); }
        public Vector2 SpawnAreaBounds { get => Place("spawnareabounds"); set => Give("spawnareabounds", value); }
        public Vector2 SpawnAreaOffset { get => Place("spawnareaoffset"); set => Give("spawnareaoffset", value); }
        public float SpawnAreaRadius { get => Number("spawnarearadius", 500.0f); set => Give("spawnarearadius", value); }
        public Vector2 SpawnTimerRange { get => Place("spawntimerrange"); set => Give("spawntimerrange", value); }
        public string SpeciesName { get => Word("speciesname"); set => Give("speciesname", value); }
    }

    public partial class EqualsComponent : ItemComponent
    {
        internal EqualsComponent(Item item) : base(item) { }
        public EqualsComponent(Item item, ContentXElement element) : base(item, element) { }

        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public float TimeFrame { get => Number("timeframe"); set => Give("timeframe", value); }
        public string Value1 { get => Word("value1"); set => Give("value1", value); }
        public string Value2 { get => Word("value2"); set => Give("value2", value); }
    }

    public partial class ExponentiationComponent : ItemComponent
    {
        internal ExponentiationComponent(Item item) : base(item) { }
        public ExponentiationComponent(Item item, ContentXElement element) : base(item, element) { }

        public float Exponent { get => Number("exponent", 1.0f); set => Give("exponent", value); }
    }

    public partial class Fabricator
    {
        public int AmountToFabricate { get => Whole("amounttofabricate", 1); set => Give("amounttofabricate", value); }
        public float FabricationSpeed { get => Number("fabricationspeed", 1.0f); set => Give("fabricationspeed", value); }
        public float SkillRequirementMultiplier { get => Number("skillrequirementmultiplier", 1.0f); set => Give("skillrequirementmultiplier", value); }
    }

    public partial class FunctionComponent : ItemComponent
    {
        internal FunctionComponent(Item item) : base(item) { }
        public FunctionComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class GeneticMaterial : ItemComponent
    {
        internal GeneticMaterial(Item item) : base(item) { }
        public GeneticMaterial(Item item, ContentXElement element) : base(item, element) { }

        public bool CanBeUntainted => Is("canbeuntainted");
        public float ConditionIncreaseOnCombineMax { get => Number("conditionincreaseoncombinemax"); set => Give("conditionincreaseoncombinemax", value); }
        public float ConditionIncreaseOnCombineMin { get => Number("conditionincreaseoncombinemin"); set => Give("conditionincreaseoncombinemin", value); }
        public float ConditionIncreaseOnHighQualityCombine { get => Number("conditionincreaseonhighqualitycombine", 25.0f); set => Give("conditionincreaseonhighqualitycombine", value); }
        public float ConditionIncreaseOnLowQualityCombine { get => Number("conditionincreaseonlowqualitycombine", 3.0f); set => Give("conditionincreaseonlowqualitycombine", value); }
        public string Effect { get => Word("effect"); set => Give("effect", value); }
        public Identifier SelectedTaintedEffect => Named("selectedtaintedeffect");
        public bool SetTaintedOnDeath => Is("settaintedondeath");
        public bool Tainted { get => Is("tainted"); set => Give("tainted", value); }
        public Identifier TaintedEffect { get => Named("taintedeffect"); set => Give("taintedeffect", value); }
    }

    public partial class GreaterComponent : EqualsComponent
    {
        internal GreaterComponent(Item item) : base(item) { }
        public GreaterComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Growable : ItemComponent
    {
        internal Growable(Item item) : base(item) { }
        public Growable(Item item, ContentXElement element) : base(item, element) { }

        public float BaseFlowerScale { get => Number("baseflowerscale", 0.25f); set => Give("baseflowerscale", value); }
        public float BaseHealth { get => Number("basehealth", 100.0f); set => Give("basehealth", value); }
        public float BaseLeafScale { get => Number("baseleafscale", 0.5f); set => Give("baseleafscale", value); }
        public Color DeadTint { get => Paint("deadtint"); set => Give("deadtint", value); }
        public Vector2 DrawOffset => Place("drawoffset");
        public float DrynessDamage { get => Number("drynessdamage", 0.05f); set => Give("drynessdamage", value); }
        public float FertilizerUsedPerVine { get => Number("fertilizerusedpervine", 0.0008f); set => Give("fertilizerusedpervine", value); }
        public float FireVulnerability { get => Number("firevulnerability"); set => Give("firevulnerability", value); }
        public int FlowerQuantity { get => Whole("flowerquantity", 3); set => Give("flowerquantity", value); }
        public Color FlowerTint { get => Paint("flowertint"); set => Give("flowertint", value); }
        public float GrowthInterval { get => Number("growthinterval", 10.0f); set => Give("growthinterval", value); }
        public float Health { get => Number("health", 100.0f); set => Give("health", value); }
        public float HealthPerVine { get => Number("healthpervine", 12.0f); set => Give("healthpervine", value); }
        public float LeafProbability { get => Number("leafprobability", 0.33f); set => Give("leafprobability", value); }
        public Color LeafTint { get => Paint("leaftint"); set => Give("leaftint", value); }
        public Vector2 LinearProductAndSeedMultiplierBeforeFullyGrown { get => Place("linearproductandseedmultiplierbeforefullygrown"); set => Give("linearproductandseedmultiplierbeforefullygrown", value); }
        public float MaxFlowerRotation { get => Number("maxflowerrotation", 360.0f); set => Give("maxflowerrotation", value); }
        public float MaxFlowerScale { get => Number("maxflowerscale", 1.0f); set => Give("maxflowerscale", value); }
        public float MaxLeafRotation { get => Number("maxleafrotation", 360.0f); set => Give("maxleafrotation", value); }
        public float MaxLeafScale { get => Number("maxleafscale", 1.0f); set => Give("maxleafscale", value); }
        public int MaximumVines { get => Whole("maximumvines", 32); set => Give("maximumvines", value); }
        public float MinFlowerRotation { get => Number("minflowerrotation"); set => Give("minflowerrotation", value); }
        public float MinFlowerScale { get => Number("minflowerscale", 0.5f); set => Give("minflowerscale", value); }
        public float MinLeafRotation { get => Number("minleafrotation"); set => Give("minleafrotation", value); }
        public float MinLeafScale { get => Number("minleafscale", 0.5f); set => Give("minleafscale", value); }
        public int MinimumPlanterSize { get => Whole("minimumplantersize", 1); set => Give("minimumplantersize", value); }
        public float MutationProbability { get => Number("mutationprobability", 0.5f); set => Give("mutationprobability", value); }
        public float NotEnoughLightDamage { get => Number("notenoughlightdamage"); set => Give("notenoughlightdamage", value); }
        public float NotEnoughLightThreshold { get => Number("notenoughlightthreshold"); set => Give("notenoughlightthreshold", value); }
        public float OptimalHealthRecovery { get => Number("optimalhealthrecovery", 0.25f); set => Give("optimalhealthrecovery", value); }
        public Color OverfertilizedColor { get => Paint("overfertilizedcolor"); set => Give("overfertilizedcolor", value); }
        public float OverfertilizedDamage { get => Number("overfertilizeddamage", 0.05f); set => Give("overfertilizeddamage", value); }
        public float OverfertilizedThreshold { get => Number("overfertilizedthreshold", 1.0f); set => Give("overfertilizedthreshold", value); }
        public float OverwaterDamage { get => Number("overwaterdamage", 0.05f); set => Give("overwaterdamage", value); }
        public float OverwaterThreshold { get => Number("overwaterthreshold", 1.0f); set => Give("overwaterthreshold", value); }
        public Color OverwateredColor { get => Paint("overwateredcolor"); set => Give("overwateredcolor", value); }
        public float OxygenPerVine { get => Number("oxygenpervine", 15.0f); set => Give("oxygenpervine", value); }
        public float ProductInterval { get => Number("productinterval", 10.0f); set => Give("productinterval", value); }
        public float ProductSpawnChance { get => Number("productspawnchance", 0.01f); set => Give("productspawnchance", value); }
        public float RequiredVinePercentageForProducts { get => Number("requiredvinepercentageforproducts", 0.3f); set => Give("requiredvinepercentageforproducts", value); }
        public float SalinityEffect { get => Number("salinityeffect", -0.35f); set => Give("salinityeffect", value); }
        public float SaltAbsorption { get => Number("saltabsorption", 0.005f); set => Give("saltabsorption", value); }
        public float SeedSpawnChance { get => Number("seedspawnchance", 0.01f); set => Give("seedspawnchance", value); }
        public Color TooDryColor { get => Paint("toodrycolor"); set => Give("toodrycolor", value); }
        public float TooDryThreshold { get => Number("toodrythreshold", 0.2f); set => Give("toodrythreshold", value); }
        public float TooMuchLightDamage { get => Number("toomuchlightdamage"); set => Give("toomuchlightdamage", value); }
        public float TooMuchLightThreshold { get => Number("toomuchlightthreshold", 100.0f); set => Give("toomuchlightthreshold", value); }
        public Color UnderfertilizedColor { get => Paint("underfertilizedcolor"); set => Give("underfertilizedcolor", value); }
        public float UnderfertilizedDamage { get => Number("underfertilizeddamage", 0.05f); set => Give("underfertilizeddamage", value); }
        public float UnderfertilizedThreshold { get => Number("underfertilizedthreshold", 0.1f); set => Give("underfertilizedthreshold", value); }
        public float VineScale { get => Number("vinescale", 0.25f); set => Give("vinescale", value); }
        public int VineTileSize { get => Whole("vinetilesize", 32); set => Give("vinetilesize", value); }
        public Color VineTint { get => Paint("vinetint"); set => Give("vinetint", value); }
        public float WaterUsedPerVine { get => Number("waterusedpervine", 0.0015f); set => Give("waterusedpervine", value); }
    }

    public partial class Holdable
    {
        public Vector2 AimPos { get => Place("aimpos"); set => Give("aimpos", value); }
        public bool Aimable { get => Is("aimable", true); set => Give("aimable", value); }
        public bool AllowAttachInsideDoors { get => Is("allowattachinsidedoors", true); set => Give("allowattachinsidedoors", value); }
        public bool AllowAttachingInOtherTeamsSubs { get => Is("allowattachinginotherteamssubs", true); set => Give("allowattachinginotherteamssubs", value); }
        public bool AllowInGameFlipping { get => Is("allowingameflipping"); set => Give("allowingameflipping", value); }
        public bool AllowInGameSpriteDepthEditing { get => Is("allowingamespritedepthediting"); set => Give("allowingamespritedepthediting", value); }
        public Identifier AttachAsIdentifier { get => Named("attachasidentifier"); set => Give("attachasidentifier", value); }
        public string AttachTags { get => Word("attachtags"); set => Give("attachtags", value); }
        public bool Attachable { get => Is("attachable"); set => Give("attachable", value); }
        public bool Attached { get => Is("attached"); set => Give("attached", value); }
        public bool AttachedByDefault { get => Is("attachedbydefault", true); set => Give("attachedbydefault", value); }
        public bool AttachesToFloor { get => Is("attachestofloor"); set => Give("attachestofloor", value); }
        public float CameraAimOffset { get => Number("cameraaimoffset"); set => Give("cameraaimoffset", value); }
        public bool CanBeUnheld { get => Is("canbeunheld", true); set => Give("canbeunheld", value); }
        public bool CanPush { get => Is("canpush", true); set => Give("canpush", value); }
        public bool ControlPose { get => Is("controlpose"); set => Give("controlpose", value); }
        public bool DisableWhenRangedWeaponEquipped { get => Is("disablewhenrangedweaponequipped"); set => Give("disablewhenrangedweaponequipped", value); }
        public string DisallowAttachingOverTags { get => Word("disallowattachingovertags"); set => Give("disallowattachingovertags", value); }
        public float EquipRotationDegrees { get => Number("equiprotationdegrees", 90.0f); set => Give("equiprotationdegrees", value); }
        public float EquipRotationDuration { get => Number("equiprotationduration", 0.15f); set => Give("equiprotationduration", value); }
        public Vector2 HoldPos { get => Place("holdpos"); set => Give("holdpos", value); }
        public bool LimitedAttachable { get => Is("limitedattachable"); set => Give("limitedattachable", value); }
        public int MaxAttachedPerHull { get => Whole("maxattachedperhull", -1); set => Give("maxattachedperhull", value); }
        public int MaxAttachedPerOutpost { get => Whole("maxattachedperoutpost", -1); set => Give("maxattachedperoutpost", value); }
        public int MaxAttachedPerOutpostModule { get => Whole("maxattachedperoutpostmodule", -1); set => Give("maxattachedperoutpostmodule", value); }
        public int MaxAttachedPerSub { get => Whole("maxattachedpersub", -1); set => Give("maxattachedpersub", value); }
        public float MaxSpriteDepth { get => Number("maxspritedepth", 0.9f); set => Give("maxspritedepth", value); }
        public float MinSpriteDepth { get => Number("minspritedepth", 0.6f); set => Give("minspritedepth", value); }
        public string MsgWhenDropped { get => Word("msgwhendropped"); set => Give("msgwhendropped", value); }
        public bool Reattachable { get => Is("reattachable", true); set => Give("reattachable", value); }
        public float SpriteDepthWhenDropped { get => Number("spritedepthwhendropped", 0.55f); set => Give("spritedepthwhendropped", value); }
        public bool UseHandRotationForHoldAngle { get => Is("usehandrotationforholdangle"); set => Give("usehandrotationforholdangle", value); }
    }

    public partial class IdCard : Pickable
    {
        internal IdCard(Item item) : base(item) { }
        public IdCard(Item item, ContentXElement element) : base(item, element) { }

        public string Description { get => Word("description"); set => Give("description", value); }
        public int OwnerBeardIndex { get => Whole("ownerbeardindex", -1); set => Give("ownerbeardindex", value); }
        public int OwnerFaceAttachmentIndex { get => Whole("ownerfaceattachmentindex", -1); set => Give("ownerfaceattachmentindex", value); }
        public Color OwnerFacialHairColor { get => Paint("ownerfacialhaircolor"); set => Give("ownerfacialhaircolor", value); }
        public Color OwnerHairColor { get => Paint("ownerhaircolor"); set => Give("ownerhaircolor", value); }
        public int OwnerHairIndex { get => Whole("ownerhairindex", -1); set => Give("ownerhairindex", value); }
        public Identifier OwnerJobId { get => Named("ownerjobid"); set => Give("ownerjobid", value); }
        public int OwnerMoustacheIndex { get => Whole("ownermoustacheindex", -1); set => Give("ownermoustacheindex", value); }
        public string OwnerName { get => Word("ownername"); set => Give("ownername", value); }
        public string OwnerNameLocalized { get => Word("ownernamelocalized"); set => Give("ownernamelocalized", value); }
        public Vector2 OwnerSheetIndex { get => Place("ownersheetindex"); set => Give("ownersheetindex", value); }
        public Color OwnerSkinColor { get => Paint("ownerskincolor"); set => Give("ownerskincolor", value); }
        public string OwnerTags { get => Word("ownertags"); set => Give("ownertags", value); }
        public bool RestrictToSpecificSubmarine { get => Is("restricttospecificsubmarine", true); set => Give("restricttospecificsubmarine", value); }
        public int SubmarineSpecificID { get => Whole("submarinespecificid"); set => Give("submarinespecificid", value); }
    }

    public partial class ItemContainer : ItemComponent
    {
        internal ItemContainer(Item item) : base(item) { }
        public ItemContainer(Item item, ContentXElement element) : base(item, element) { }

        public bool AccessOnlyWhenBroken { get => Is("accessonlywhenbroken"); set => Give("accessonlywhenbroken", value); }
        public bool AllowAccess { get => Is("allowaccess", true); set => Give("allowaccess", value); }
        public bool AllowAccessWhenDropped { get => Is("allowaccesswhendropped", true); set => Give("allowaccesswhendropped", value); }
        public bool AllowDragAndDrop { get => Is("allowdraganddrop", true); set => Give("allowdraganddrop", value); }
        public bool AllowSwappingContainedItems { get => Is("allowswappingcontaineditems", true); set => Give("allowswappingcontaineditems", value); }
        public bool AutoFill { get => Is("autofill", true); set => Give("autofill", value); }
        public bool AutoInject { get => Is("autoinject"); set => Give("autoinject", value); }
        public float AutoInjectThreshold { get => Number("autoinjectthreshold", 0.5f); set => Give("autoinjectthreshold", value); }
        public bool AutoInteractWithContained { get => Is("autointeractwithcontained"); set => Give("autointeractwithcontained", value); }
        public string AutoInteractWithContainedTags { get => Word("autointeractwithcontainedtags"); set => Give("autointeractwithcontainedtags", value); }
        public int Capacity => Whole("capacity", 5);
        public string ContainableRestrictions { get => Word("containablerestrictions"); set => Give("containablerestrictions", value); }
        public bool DrawInventory { get => Is("drawinventory", true); set => Give("drawinventory", value); }
        public bool HideItems { get => Is("hideitems", true); set => Give("hideitems", value); }
        public Vector2 ItemInterval { get => Place("iteminterval"); set => Give("iteminterval", value); }
        public Vector2 ItemPos { get => Place("itempos"); set => Give("itempos", value); }
        public float ItemRotation { get => Number("itemrotation"); set => Give("itemrotation", value); }
        public int ItemsPerRow { get => Whole("itemsperrow", 100); set => Give("itemsperrow", value); }
        public bool ItemsUseInventoryPlacement { get => Is("itemsuseinventoryplacement"); set => Give("itemsuseinventoryplacement", value); }
        public int MaxStackSize { get => Whole("maxstacksize", 64); set => Give("maxstacksize", value); }
        public bool QuickUseMovesItemsInside { get => Is("quickusemovesitemsinside", true); set => Give("quickusemovesitemsinside", value); }
        public bool RemoveContainedItemsOnDeconstruct { get => Is("removecontaineditemsondeconstruct"); set => Give("removecontaineditemsondeconstruct", value); }
        public bool ShowContainerType { get => Is("showcontainertype"); set => Give("showcontainertype", value); }
        public bool ShowMergeButton { get => Is("showmergebutton", true); set => Give("showmergebutton", value); }
        public bool ShowSortButton { get => Is("showsortbutton", true); set => Give("showsortbutton", value); }
        public int SlotsPerRow { get => Whole("slotsperrow", 5); set => Give("slotsperrow", value); }
        public string SpawnWithId { get => Word("spawnwithid"); set => Give("spawnwithid", value); }
        public bool SpawnWithIdOnce { get => Is("spawnwithidonce"); set => Give("spawnwithidonce", value); }
        public bool SpawnWithIdWhenBroken { get => Is("spawnwithidwhenbroken"); set => Give("spawnwithidwhenbroken", value); }
    }

    public partial class ItemLabel : ItemComponent
    {
        internal ItemLabel(Item item) : base(item) { }
        public ItemLabel(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Ladder : ItemComponent
    {
        internal Ladder(Item item) : base(item) { }
        public Ladder(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class LevelResource : ItemComponent
    {
        internal LevelResource(Item item) : base(item) { }
        public LevelResource(Item item, ContentXElement element) : base(item, element) { }

        public float DeattachDuration { get => Number("deattachduration", 1.0f); set => Give("deattachduration", value); }
        public float DeattachTimer { get => Number("deattachtimer"); set => Give("deattachtimer", value); }
        public float RandomOffsetFromWall { get => Number("randomoffsetfromwall", 1.0f); set => Give("randomoffsetfromwall", value); }
    }

    public partial class LightComponent : Powered
    {
        internal LightComponent(Item item) : base(item) { }
        public LightComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool AlphaBlend { get => Is("alphablend", true); set => Give("alphablend", value); }
        public float BlinkFrequency { get => Number("blinkfrequency"); set => Give("blinkfrequency", value); }
        public bool CastShadows { get => Is("castshadows", true); set => Give("castshadows", value); }
        public bool DrawBehindSubs { get => Is("drawbehindsubs"); set => Give("drawbehindsubs", value); }
        public float Flicker { get => Number("flicker"); set => Give("flicker", value); }
        public float FlickerSpeed { get => Number("flickerspeed", 1.0f); set => Give("flickerspeed", value); }
        public bool IgnoreContinuousToggle { get => Is("ignorecontinuoustoggle"); set => Give("ignorecontinuoustoggle", value); }
        public bool IsOn { get => Is("ison"); set => Give("ison", value); }
        public Color LightColor { get => Paint("lightcolor"); set => Give("lightcolor", value); }
        public Vector2 LightOffset { get => Place("lightoffset"); set => Give("lightoffset", value); }
        public float PlantLight { get => Number("plantlight"); set => Give("plantlight", value); }
        public float PulseAmount { get => Number("pulseamount"); set => Give("pulseamount", value); }
        public float PulseFrequency { get => Number("pulsefrequency"); set => Give("pulsefrequency", value); }
        public float Range { get => Number("range", 100.0f); set => Give("range", value); }
        public string ZapSoundTag { get => Word("zapsoundtag"); set => Give("zapsoundtag", value); }
    }

    public partial class LinkedControllerCharacterComponent : ItemComponent
    {
        internal LinkedControllerCharacterComponent(Item item) : base(item) { }
        public LinkedControllerCharacterComponent(Item item, ContentXElement element) : base(item, element) { }

        public float MaxDeconstructTimeMultiplier { get => Number("maxdeconstructtimemultiplier", 0.5f); set => Give("maxdeconstructtimemultiplier", value); }
        public bool RemoveItemIfCharacterNull { get => Is("removeitemifcharacternull", true); set => Give("removeitemifcharacternull", value); }
    }

    public partial class MeleeWeapon
    {
        public bool AllowHitMultiple { get => Is("allowhitmultiple"); set => Give("allowhitmultiple", value); }
        public bool HitOnlyCharacters { get => Is("hitonlycharacters"); set => Give("hitonlycharacters", value); }
        public float Range { get => Number("range"); set => Give("range", value); }
        public float Reload { get => Number("reload", 0.5f); set => Give("reload", value); }
        public bool Swing { get => Is("swing", true); set => Give("swing", value); }
        public Vector2 SwingForce { get => Place("swingforce"); set => Give("swingforce", value); }
        public Vector2 SwingPos { get => Place("swingpos"); set => Give("swingpos", value); }
        public bool UsableWhenEmpty { get => Is("usablewhenempty"); set => Give("usablewhenempty", value); }
    }

    public partial class MemoryComponent : ItemComponent
    {
        internal MemoryComponent(Item item) : base(item) { }
        public MemoryComponent(Item item, ContentXElement element) : base(item, element) { }

        public int MaxValueLength { get => Whole("maxvaluelength", 200); set => Give("maxvaluelength", value); }
        public string Value { get => Word("value"); set => Give("value", value); }
        public bool Writeable { get => Is("writeable", true); set => Give("writeable", value); }
    }

    public partial class MiniMap : Powered
    {
        internal MiniMap(Item item) : base(item) { }
        public MiniMap(Item item, ContentXElement element) : base(item, element) { }

        public bool EnableElectricalView { get => Is("enableelectricalview", true); set => Give("enableelectricalview", value); }
        public bool EnableHullStatus { get => Is("enablehullstatus", true); set => Give("enablehullstatus", value); }
        public bool EnableItemFinder { get => Is("enableitemfinder", true); set => Give("enableitemfinder", value); }
        public bool RequireOxygenDetectors { get => Is("requireoxygendetectors", true); set => Give("requireoxygendetectors", value); }
        public bool RequireWaterDetectors { get => Is("requirewaterdetectors"); set => Give("requirewaterdetectors", value); }
        public bool ShowHullIntegrity { get => Is("showhullintegrity", true); set => Give("showhullintegrity", value); }
    }

    public partial class ModuloComponent : ItemComponent
    {
        internal ModuloComponent(Item item) : base(item) { }
        public ModuloComponent(Item item, ContentXElement element) : base(item, element) { }

        public float Modulus { get => Number("modulus", 1.0f); set => Give("modulus", value); }
    }

    public partial class MotionSensor : ItemComponent
    {
        internal MotionSensor(Item item) : base(item) { }
        public MotionSensor(Item item, ContentXElement element) : base(item, element) { }

        public Vector2 DetectOffset { get => Place("detectoffset"); set => Give("detectoffset", value); }
        public bool DetectOwnMotion { get => Is("detectownmotion", true); set => Give("detectownmotion", value); }
        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public bool IgnoreDead { get => Is("ignoredead"); set => Give("ignoredead", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public float MinimumVelocity { get => Number("minimumvelocity"); set => Give("minimumvelocity", value); }
        public bool MotionDetected { get => Is("motiondetected"); set => Give("motiondetected", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public float RangeX { get => Number("rangex"); set => Give("rangex", value); }
        public float RangeY { get => Number("rangey"); set => Give("rangey", value); }
        public string TargetCharacters { get => Word("targetcharacters"); set => Give("targetcharacters", value); }
        public float UpdateInterval { get => Number("updateinterval", 0.1f); set => Give("updateinterval", value); }
    }

    public partial class MultiplyComponent : ArithmeticComponent
    {
        internal MultiplyComponent(Item item) : base(item) { }
        public MultiplyComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class NameTag : ItemComponent
    {
        internal NameTag(Item item) : base(item) { }
        public NameTag(Item item, ContentXElement element) : base(item, element) { }

        public string WrittenName { get => Word("writtenname"); set => Give("writtenname", value); }
    }

    public partial class NotComponent : ItemComponent
    {
        internal NotComponent(Item item) : base(item) { }
        public NotComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool ContinuousOutput { get => Is("continuousoutput"); set => Give("continuousoutput", value); }
    }

    public partial class OrComponent : BooleanOperatorComponent
    {
        internal OrComponent(Item item) : base(item) { }
        public OrComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class OscillatorComponent : ItemComponent
    {
        internal OscillatorComponent(Item item) : base(item) { }
        public OscillatorComponent(Item item, ContentXElement element) : base(item, element) { }

        public float Frequency { get => Number("frequency", 1.0f); set => Give("frequency", value); }
    }

    public partial class OutpostTerminal : ItemComponent
    {
        internal OutpostTerminal(Item item) : base(item) { }
        public OutpostTerminal(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class OxygenDetector : ItemComponent
    {
        internal OxygenDetector(Item item) : base(item) { }
        public OxygenDetector(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class OxygenGenerator : Powered
    {
        internal OxygenGenerator(Item item) : base(item) { }
        public OxygenGenerator(Item item, ContentXElement element) : base(item, element) { }

        public float GeneratedAmount { get => Number("generatedamount", 400.0f); set => Give("generatedamount", value); }
    }

    public partial class Planter : Pickable
    {
        internal Planter(Item item) : base(item) { }
        public Planter(Item item, ContentXElement element) : base(item, element) { }

        public float CurrentWater { get => Number("currentwater"); set => Give("currentwater", value); }
        public float Fertilizer { get => Number("fertilizer"); set => Give("fertilizer", value); }
        public float FertilizerCapacity { get => Number("fertilizercapacity", 100.0f); set => Give("fertilizercapacity", value); }
        public bool HasLivingPlant { get => Is("haslivingplant"); set => Give("haslivingplant", value); }
        public float MaxWater { get => Number("maxwater", 100.0f); set => Give("maxwater", value); }
        public float Salinity { get => Number("salinity"); set => Give("salinity", value); }
        public float SaltAbsorptionRate { get => Number("saltabsorptionrate", 0.025f); set => Give("saltabsorptionrate", value); }
        public bool ShowTargetWaterLevel { get => Is("showtargetwaterlevel"); set => Give("showtargetwaterlevel", value); }
        public float TargetWaterLevel { get => Number("targetwaterlevel", 50.0f); set => Give("targetwaterlevel", value); }
        public bool WaterAboveTarget { get => Is("waterabovetarget"); set => Give("waterabovetarget", value); }
        public float WateringWhenFlooded { get => Number("wateringwhenflooded", 33.0f); set => Give("wateringwhenflooded", value); }
    }

    public partial class PowerContainer
    {
        public float Efficiency { get => Number("efficiency", 0.95f); set => Give("efficiency", value); }
        public bool ExponentialRechargeSpeed { get => Is("exponentialrechargespeed"); set => Give("exponentialrechargespeed", value); }
        public bool FlipIndicator { get => Is("flipindicator"); set => Give("flipindicator", value); }
        public Vector2 IndicatorPosition { get => Place("indicatorposition"); set => Give("indicatorposition", value); }
        public Vector2 IndicatorSize { get => Place("indicatorsize"); set => Give("indicatorsize", value); }
        public bool IsHorizontal { get => Is("ishorizontal"); set => Give("ishorizontal", value); }
        public float MaxRechargeSpeed { get => Number("maxrechargespeed", 10.0f); set => Give("maxrechargespeed", value); }
        public float RechargeSpeed { get => Number("rechargespeed"); set => Give("rechargespeed", value); }
    }

    public partial class PowerTransfer : Powered
    {
        internal PowerTransfer(Item item) : base(item) { }
        public PowerTransfer(Item item, ContentXElement element) : base(item, element) { }

        public bool CanBeOverloaded { get => Is("canbeoverloaded", true); set => Give("canbeoverloaded", value); }
        public float FireProbability { get => Number("fireprobability", 0.15f); set => Give("fireprobability", value); }
        public bool Overload { get => Is("overload"); set => Give("overload", value); }
        public float OverloadVoltage { get => Number("overloadvoltage", 2.0f); set => Give("overloadvoltage", value); }
        public string ZapSoundTag { get => Word("zapsoundtag"); set => Give("zapsoundtag", value); }
    }

    public partial class PowerDistributor : PowerTransfer
    {
        internal PowerDistributor(Item item) : base(item) { }
        public PowerDistributor(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Projectile
    {
        public bool DamageDoors { get => Is("damagedoors"); set => Give("damagedoors", value); }
        public bool DamageUser { get => Is("damageuser"); set => Give("damageuser", value); }
        public float DeactivationTime { get => Number("deactivationtime"); set => Give("deactivationtime", value); }
        public bool FriendlyFire { get => Is("friendlyfire", true); set => Give("friendlyfire", value); }
        public bool GoThroughLightTargets { get => Is("gothroughlighttargets"); set => Give("gothroughlighttargets", value); }
        public int HitScanCount { get => Whole("hitscancount", 1); set => Give("hitscancount", value); }
        public float HitScanMaxRange { get => Number("hitscanmaxrange", 50000.0f); set => Give("hitscanmaxrange", value); }
        public bool IgnoreProjectilesOfSameTypeWhileActive { get => Is("ignoreprojectilesofsametypewhileactive"); set => Give("ignoreprojectilesofsametypewhileactive", value); }
        public bool IgnoreProjectilesWhileActive { get => Is("ignoreprojectileswhileactive"); set => Give("ignoreprojectileswhileactive", value); }
        public float ImpulseSpread { get => Number("impulsespread"); set => Give("impulsespread", value); }
        public float JointBreakPoint { get => Number("jointbreakpoint", 1000.0f); set => Give("jointbreakpoint", value); }
        public float LaunchImpulse { get => Number("launchimpulse", 10.0f); set => Give("launchimpulse", value); }
        public float LaunchRotation { get => Number("launchrotation"); set => Give("launchrotation", value); }
        public float LightTargetMassThreshold { get => Number("lighttargetmassthreshold", -1.0f); set => Give("lighttargetmassthreshold", value); }
        public int MaxCharactersToHit { get => Whole("maxcharacterstohit", -1); set => Give("maxcharacterstohit", value); }
        public float MaxJointTranslation { get => Number("maxjointtranslation", -1.0f); set => Give("maxjointtranslation", value); }
        public int MaxStructuresToHit { get => Whole("maxstructurestohit", -1); set => Give("maxstructurestohit", value); }
        public int MaxTargetsToHit { get => Whole("maxtargetstohit", 1); set => Give("maxtargetstohit", value); }
        public bool Prismatic { get => Is("prismatic", true); set => Give("prismatic", value); }
        public bool RemoveOnHit { get => Is("removeonhit"); set => Give("removeonhit", value); }
        public float Spread { get => Number("spread"); set => Give("spread", value); }
        public bool StaticSpread { get => Is("staticspread"); set => Give("staticspread", value); }
        public float StickDuration { get => Number("stickduration"); set => Give("stickduration", value); }
        public bool StickToCharacters { get => Is("sticktocharacters"); set => Give("sticktocharacters", value); }
        public bool StickToDeflective { get => Is("sticktodeflective"); set => Give("sticktodeflective", value); }
        public bool StickToDoors { get => Is("sticktodoors"); set => Give("sticktodoors", value); }
        public bool StickToItems { get => Is("sticktoitems"); set => Give("sticktoitems", value); }
        public bool StickToLightTargets { get => Is("sticktolighttargets"); set => Give("sticktolighttargets", value); }
        public bool StickToStructures { get => Is("sticktostructures"); set => Give("sticktostructures", value); }
    }

    public partial class Propulsion : ItemComponent
    {
        internal Propulsion(Item item) : base(item) { }
        public Propulsion(Item item, ContentXElement element) : base(item, element) { }

        public bool ApplyToHands { get => Is("applytohands", true); set => Give("applytohands", value); }
        public Vector2 FixedForce { get => Place("fixedforce"); set => Give("fixedforce", value); }
        public float Force { get => Number("force"); set => Give("force", value); }
        public float MaxVelocity { get => Number("maxvelocity", 64.0f); set => Give("maxvelocity", value); }
        public string Particles { get => Word("particles"); set => Give("particles", value); }
    }

    public partial class Pump : Powered
    {
        internal Pump(Item item) : base(item) { }
        public Pump(Item item, ContentXElement element) : base(item, element) { }

        public bool CanCauseLethalPressure { get => Is("cancauselethalpressure"); set => Give("cancauselethalpressure", value); }
        public bool Disabled { get => Is("disabled"); set => Give("disabled", value); }
        public float FlowPercentage { get => Number("flowpercentage"); set => Give("flowpercentage", value); }
        public bool IsOn { get => Is("ison", true); set => Give("ison", value); }
        public float MaxFlow { get => Number("maxflow", 80.0f); set => Give("maxflow", value); }
    }

    public partial class Quality : ItemComponent
    {
        internal Quality(Item item) : base(item) { }
        public Quality(Item item, ContentXElement element) : base(item, element) { }

        public int QualityLevel { get => Whole("qualitylevel"); set => Give("qualitylevel", value); }
    }

    public partial class RangedWeapon : ItemComponent
    {
        internal RangedWeapon(Item item) : base(item) { }
        public RangedWeapon(Item item, ContentXElement element) : base(item, element) { }

        public float AIHoldAimTimer { get => Number("aiholdaimtimer"); set => Give("aiholdaimtimer", value); }
        public string BarrelPos { get => Word("barrelpos"); set => Give("barrelpos", value); }
        public float DualWieldAccuracyPenalty => Number("dualwieldaccuracypenalty");
        public float DualWieldReloadTimePenaltyMultiplier => Number("dualwieldreloadtimepenaltymultiplier");
        public bool HoldTrigger { get => Is("holdtrigger"); set => Give("holdtrigger", value); }
        public float LaunchImpulse { get => Number("launchimpulse"); set => Give("launchimpulse", value); }
        public float MaxChargeTime => Number("maxchargetime");
        public float Penetration => Number("penetration");
        public int ProjectileCount { get => Whole("projectilecount", 1); set => Give("projectilecount", value); }
        public float Reload { get => Number("reload", 1.0f); set => Give("reload", value); }
        public float ReloadNoSkill { get => Number("reloadnoskill", 1.0f); set => Give("reloadnoskill", value); }
        public float ReloadSkillRequirement { get => Number("reloadskillrequirement"); set => Give("reloadskillrequirement", value); }
        public float Spread { get => Number("spread"); set => Give("spread", value); }
        public float UnskilledSpread { get => Number("unskilledspread"); set => Give("unskilledspread", value); }
        public float WeaponDamageModifier => Number("weapondamagemodifier", 1.0f);
    }

    public partial class ReactorBase : Powered
    {
        internal ReactorBase(Item item) : base(item) { }
        public ReactorBase(Item item, ContentXElement element) : base(item, element) { }

        public bool AutoTemp { get => Is("autotemp"); set => Give("autotemp", value); }
        public float AvailableFuel { get => Number("availablefuel"); set => Give("availablefuel", value); }
        public float FuelConsumptionRate { get => Number("fuelconsumptionrate", 0.2f); set => Give("fuelconsumptionrate", value); }
        public bool LastUserWasPlayer => Is("lastuserwasplayer");
        public new float Load => Number("load");
        public float MaxPowerOutput { get => Number("maxpoweroutput", 10000.0f); set => Give("maxpoweroutput", value); }
        public bool PowerOn { get => Is("poweron"); set => Give("poweron", value); }
    }

    public partial class Reactor : ReactorBase
    {
        internal Reactor(Item item) : base(item) { }
        public Reactor(Item item, ContentXElement element) : base(item, element) { }

        public float CorrectTurbineOutput { get => Number("correctturbineoutput"); set => Give("correctturbineoutput", value); }
        public bool ExplosionDamagesOtherSubs { get => Is("explosiondamagesothersubs", true); set => Give("explosiondamagesothersubs", value); }
        public float FireDelay { get => Number("firedelay", 30.0f); set => Give("firedelay", value); }
        public float FissionRate { get => Number("fissionrate"); set => Give("fissionrate", value); }
        public float MeltdownDelay { get => Number("meltdowndelay", 120.0f); set => Give("meltdowndelay", value); }
        public float Temperature { get => Number("temperature"); set => Give("temperature", value); }
        public bool TemperatureCritical { get => Is("temperaturecritical"); set => Give("temperaturecritical", value); }
        public float TurbineOutput { get => Number("turbineoutput"); set => Give("turbineoutput", value); }
    }

    public partial class RegExFindComponent : ItemComponent
    {
        internal RegExFindComponent(Item item) : base(item) { }
        public RegExFindComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool ContinuousOutput { get => Is("continuousoutput", true); set => Give("continuousoutput", value); }
        public string Expression { get => Word("expression"); set => Give("expression", value); }
        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public bool OutputEmptyCaptureGroup { get => Is("outputemptycapturegroup"); set => Give("outputemptycapturegroup", value); }
        public bool UseCaptureGroup { get => Is("usecapturegroup"); set => Give("usecapturegroup", value); }
    }

    public partial class RelayComponent : PowerTransfer
    {
        internal RelayComponent(Item item) : base(item) { }
        public RelayComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool IsOn { get => Is("ison", true); set => Give("ison", value); }
        public float MaxPower { get => Number("maxpower", 1000.0f); set => Give("maxpower", value); }
    }

    public partial class RemoteController : ItemComponent
    {
        internal RemoteController(Item item) : base(item) { }
        public RemoteController(Item item, ContentXElement element) : base(item, element) { }

        public bool OnlyInOwnSub => Is("onlyinownsub");
        public float Range => Number("range", 10000.0f);
        public Identifier Target => Named("target");
    }

    public partial class RepairTool : ItemComponent
    {
        internal RepairTool(Item item) : base(item) { }
        public RepairTool(Item item, ContentXElement element) : base(item, element) { }

        public Vector2 BarrelPos { get => Place("barrelpos"); set => Give("barrelpos", value); }
        public float BarrelRotation { get => Number("barrelrotation"); set => Give("barrelrotation", value); }
        public float DeattachSpeed { get => Number("deattachspeed", 1.0f); set => Give("deattachspeed", value); }
        public bool DisallowUsingByCharacters { get => Is("disallowusingbycharacters"); set => Give("disallowusingbycharacters", value); }
        public float ExtinguishAmount { get => Number("extinguishamount"); set => Give("extinguishamount", value); }
        public float FertilizerAmount { get => Number("fertilizeramount"); set => Give("fertilizeramount", value); }
        public float FireDamage { get => Number("firedamage"); set => Give("firedamage", value); }
        public float FireProbability { get => Number("fireprobability"); set => Give("fireprobability", value); }
        public bool HitBrokenDoors { get => Is("hitbrokendoors"); set => Give("hitbrokendoors", value); }
        public bool HitItems { get => Is("hititems", true); set => Give("hititems", value); }
        public bool IgnoreCharacters { get => Is("ignorecharacters"); set => Give("ignorecharacters", value); }
        public float LevelWallFixAmount { get => Number("levelwallfixamount"); set => Give("levelwallfixamount", value); }
        public float MaxOverlappingWallDist { get => Number("maxoverlappingwalldist", 100.0f); set => Give("maxoverlappingwalldist", value); }
        public float Range { get => Number("range"); set => Give("range", value); }
        public bool RepairMultiple { get => Is("repairmultiple"); set => Give("repairmultiple", value); }
        public bool RepairMultipleWalls { get => Is("repairmultiplewalls", true); set => Give("repairmultiplewalls", value); }
        public bool RepairThroughHoles { get => Is("repairthroughholes"); set => Give("repairthroughholes", value); }
        public bool RepairThroughWalls { get => Is("repairthroughwalls"); set => Give("repairthroughwalls", value); }
        public float Spread { get => Number("spread"); set => Give("spread", value); }
        public float StructureFixAmount { get => Number("structurefixamount"); set => Give("structurefixamount", value); }
        public float TargetForce { get => Number("targetforce"); set => Give("targetforce", value); }
        public float UnskilledSpread { get => Number("unskilledspread"); set => Give("unskilledspread", value); }
        public float WaterAmount { get => Number("wateramount"); set => Give("wateramount", value); }
    }

    public partial class Repairable : ItemComponent
    {
        internal Repairable(Item item) : base(item) { }
        public Repairable(Item item, ContentXElement element) : base(item, element) { }

        public bool CauseDeterioration { get => Is("causedeterioration"); set => Give("causedeterioration", value); }
        public float DeteriorationSpeed { get => Number("deteriorationspeed"); set => Give("deteriorationspeed", value); }
        public float FixDurationHighSkill { get => Number("fixdurationhighskill", 10.0f); set => Give("fixdurationhighskill", value); }
        public float FixDurationLowSkill { get => Number("fixdurationlowskill", 100.0f); set => Give("fixdurationlowskill", value); }
        public float MaxDeteriorationDelay { get => Number("maxdeteriorationdelay"); set => Give("maxdeteriorationdelay", value); }
        public float MaxStressDeteriorationMultiplier { get => Number("maxstressdeteriorationmultiplier", 1.0f); set => Give("maxstressdeteriorationmultiplier", value); }
        public float MinDeteriorationCondition { get => Number("mindeteriorationcondition", 50.0f); set => Give("mindeteriorationcondition", value); }
        public float MinDeteriorationDelay { get => Number("mindeteriorationdelay"); set => Give("mindeteriorationdelay", value); }
        public float MinSabotageCondition { get => Number("minsabotagecondition"); set => Give("minsabotagecondition", value); }
        public float RepairThreshold { get => Number("repairthreshold", 80.0f); set => Give("repairthreshold", value); }
        public float SabotageDeteriorationDuration { get => Number("sabotagedeteriorationduration", 60.0f); set => Give("sabotagedeteriorationduration", value); }
        public float SkillRequirementMultiplier { get => Number("skillrequirementmultiplier", 1.0f); set => Give("skillrequirementmultiplier", value); }
        public float StressDeteriorationDecreaseSpeed { get => Number("stressdeteriorationdecreasespeed", 0.1f); set => Give("stressdeteriorationdecreasespeed", value); }
        public float StressDeteriorationIncreaseSpeed { get => Number("stressdeteriorationincreasespeed", 0.1f); set => Give("stressdeteriorationincreasespeed", value); }
        public float StressDeteriorationThreshold { get => Number("stressdeteriorationthreshold", 0.5f); set => Give("stressdeteriorationthreshold", value); }
    }

    public partial class Rope : ItemComponent
    {
        internal Rope(Item item) : base(item) { }
        public Rope(Item item, ContentXElement element) : base(item, element) { }

        public float BarrelLengthMultiplier { get => Number("barrellengthmultiplier", 0.9f); set => Give("barrellengthmultiplier", value); }
        public bool IncreaseForceForEscapingTargets { get => Is("increaseforceforescapingtargets", true); set => Give("increaseforceforescapingtargets", value); }
        public bool LerpForces { get => Is("lerpforces"); set => Give("lerpforces", value); }
        public float MaxAngle { get => Number("maxangle", 360.0f); set => Give("maxangle", value); }
        public float MaxLength { get => Number("maxlength", 1000.0f); set => Give("maxlength", value); }
        public float MinPullDistance { get => Number("minpulldistance", 200.0f); set => Give("minpulldistance", value); }
        public float ProjectilePullForce { get => Number("projectilepullforce"); set => Give("projectilepullforce", value); }
        public float SnapAnimDuration { get => Number("snapanimduration", 1.0f); set => Give("snapanimduration", value); }
        public bool SnapOnCollision { get => Is("snaponcollision", true); set => Give("snaponcollision", value); }
        public bool SnapWhenNotAimed { get => Is("snapwhennotaimed", true); set => Give("snapwhennotaimed", value); }
        public bool SnapWhenWeaponFiredAgain { get => Is("snapwhenweaponfiredagain", true); set => Give("snapwhenweaponfiredagain", value); }
        public float SourcePullForce { get => Number("sourcepullforce"); set => Give("sourcepullforce", value); }
        public float TargetMinMass { get => Number("targetminmass", 30.0f); set => Give("targetminmass", value); }
        public float TargetPullForce { get => Number("targetpullforce"); set => Give("targetpullforce", value); }
    }

    public partial class Scanner : ItemComponent
    {
        internal Scanner(Item item) : base(item) { }
        public Scanner(Item item, ContentXElement element) : base(item, element) { }

        public bool AlwaysDisplayProgressBar { get => Is("alwaysdisplayprogressbar", true); set => Give("alwaysdisplayprogressbar", value); }
        public float ScanDuration { get => Number("scanduration", 1.0f); set => Give("scanduration", value); }
        public float ScanRadius { get => Number("scanradius", 1.0f); set => Give("scanradius", value); }
        public float ScanTimer { get => Number("scantimer"); set => Give("scantimer", value); }
    }

    public partial class SignalCheckComponent : ItemComponent
    {
        internal SignalCheckComponent(Item item) : base(item) { }
        public SignalCheckComponent(Item item, ContentXElement element) : base(item, element) { }

        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
        public string TargetSignal { get => Word("targetsignal"); set => Give("targetsignal", value); }
    }

    public partial class SmokeDetector : ItemComponent
    {
        internal SmokeDetector(Item item) : base(item) { }
        public SmokeDetector(Item item, ContentXElement element) : base(item, element) { }

        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
    }

    public partial class Sonar : Powered
    {
        internal Sonar(Item item) : base(item) { }
        public Sonar(Item item, ContentXElement element) : base(item, element) { }

        public bool CenterOnTransducers { get => Is("centerontransducers"); set => Give("centerontransducers", value); }
        public bool DetectSubmarineWalls { get => Is("detectsubmarinewalls"); set => Give("detectsubmarinewalls", value); }
        public bool HasMineralScanner { get => Is("hasmineralscanner"); set => Give("hasmineralscanner", value); }
        public float Range { get => Number("range", 10000.0f); set => Give("range", value); }
        public bool UseMineralScanner { get => Is("usemineralscanner", true); set => Give("usemineralscanner", value); }
        public bool UseTransducers { get => Is("usetransducers"); set => Give("usetransducers", value); }
    }

    public partial class SonarTransducer : Powered
    {
        internal SonarTransducer(Item item) : base(item) { }
        public SonarTransducer(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Sprayer : RangedWeapon
    {
        internal Sprayer(Item item) : base(item) { }
        public Sprayer(Item item, ContentXElement element) : base(item, element) { }

        public float CleanStrength { get => Number("cleanstrength", 10.0f); set => Give("cleanstrength", value); }
        public float Range { get => Number("range"); set => Give("range", value); }
        public float SprayStrength { get => Number("spraystrength", 1.0f); set => Give("spraystrength", value); }
    }

    public partial class StatusHUD : ItemComponent
    {
        internal StatusHUD(Item item) : base(item) { }
        public StatusHUD(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Steering : Powered
    {
        internal Steering(Item item) : base(item) { }
        public Steering(Item item, ContentXElement element) : base(item, element) { }

        public bool AutoPilot { get => Is("autopilot"); set => Give("autopilot", value); }
        public float DockingAssistThreshold { get => Number("dockingassistthreshold", 1000.0f); set => Give("dockingassistthreshold", value); }
        public float NeutralBallastLevel { get => Number("neutralballastlevel", 0.5f); set => Give("neutralballastlevel", value); }
    }

    public partial class SubtractComponent : ArithmeticComponent
    {
        internal SubtractComponent(Item item) : base(item) { }
        public SubtractComponent(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class Terminal : ItemComponent
    {
        internal Terminal(Item item) : base(item) { }
        public Terminal(Item item, ContentXElement element) : base(item, element) { }

        public bool AutoHideScrollbar { get => Is("autohidescrollbar"); set => Give("autohidescrollbar", value); }
        public bool AutoScrollToBottom { get => Is("autoscrolltobottom", true); set => Give("autoscrolltobottom", value); }
        public string LineStartSymbol { get => Word("linestartsymbol"); set => Give("linestartsymbol", value); }
        public bool Readonly { get => Is("readonly"); set => Give("readonly", value); }
        public Color TextColor { get => Paint("textcolor"); set => Give("textcolor", value); }
        public bool UseMonospaceFont { get => Is("usemonospacefont"); set => Give("usemonospacefont", value); }
        public string WelcomeMessage { get => Word("welcomemessage"); set => Give("welcomemessage", value); }
        public bool WelcomeMessageDisplayed { get => Is("welcomemessagedisplayed"); set => Give("welcomemessagedisplayed", value); }
    }

    public partial class Throwable : Holdable
    {
        internal Throwable(Item item) : base(item) { }
        public Throwable(Item item, ContentXElement element) : base(item, element) { }

        public float ThrowForce { get => Number("throwforce", 1.0f); set => Give("throwforce", value); }
    }

    public partial class TriggerComponent : ItemComponent
    {
        internal TriggerComponent(Item item) : base(item) { }
        public TriggerComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool ApplyEffectsToCharactersInsideSub { get => Is("applyeffectstocharactersinsidesub"); set => Give("applyeffectstocharactersinsidesub", value); }
        public Vector2 BodyOffset { get => Place("bodyoffset"); set => Give("bodyoffset", value); }
        public Vector2 DirectionalForce { get => Place("directionalforce"); set => Give("directionalforce", value); }
        public bool DistanceBasedForce { get => Is("distancebasedforce"); set => Give("distancebasedforce", value); }
        public float Force { get => Number("force"); set => Give("force", value); }
        public bool ForceFluctuation { get => Is("forcefluctuation"); set => Give("forcefluctuation", value); }
        public float ForceFluctuationFrequency { get => Number("forcefluctuationfrequency", 1.0f); set => Give("forcefluctuationfrequency", value); }
        public float ForceFluctuationInterval { get => Number("forcefluctuationinterval", 0.01f); set => Give("forcefluctuationinterval", value); }
        public float ForceFluctuationStrength { get => Number("forcefluctuationstrength", 1.0f); set => Give("forcefluctuationstrength", value); }
        public float Height { get => Number("height"); set => Give("height", value); }
        public bool HorizontalForce { get => Is("horizontalforce", true); set => Give("horizontalforce", value); }
        public float MaxVelocity { get => Number("maxvelocity"); set => Give("maxvelocity", value); }
        public bool MoveOutsideSub { get => Is("moveoutsidesub"); set => Give("moveoutsidesub", value); }
        public float Radius { get => Number("radius"); set => Give("radius", value); }
        public bool RelativeDirectionalForce { get => Is("relativedirectionalforce"); set => Give("relativedirectionalforce", value); }
        public bool VerticalForce { get => Is("verticalforce", true); set => Give("verticalforce", value); }
        public float Width { get => Number("width"); set => Give("width", value); }
    }

    public partial class TrigonometricFunctionComponent : ItemComponent
    {
        internal TrigonometricFunctionComponent(Item item) : base(item) { }
        public TrigonometricFunctionComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool UseRadians { get => Is("useradians"); set => Give("useradians", value); }
    }

    public partial class Turret
    {
        public float AICurrentTargetPriorityMultiplier => Number("aicurrenttargetprioritymultiplier", 1.1f);
        public bool AIKeepAimingWhenProjectilesActive => Is("aikeepaimingwhenprojectilesactive");
        public int AIMaxActiveProjectiles { get => Whole("aimaxactiveprojectiles", -1); set => Give("aimaxactiveprojectiles", value); }
        public float AIMinAimDistance { get => Number("aiminaimdistance", -1.0f); set => Give("aiminaimdistance", value); }
        public float AIRange { get => Number("airange", 3500.0f); set => Give("airange", value); }
        public bool AimDelay { get => Is("aimdelay"); set => Give("aimdelay", value); }
        public bool AllowAutoOperateWithWiring { get => Is("allowautooperatewithwiring"); set => Give("allowautooperatewithwiring", value); }
        public bool AlternatingFiringOffset { get => Is("alternatingfiringoffset"); set => Give("alternatingfiringoffset", value); }
        public bool AutoOperate { get => Is("autooperate"); set => Give("autooperate", value); }
        public Vector2 BarrelPos { get => Place("barrelpos"); set => Give("barrelpos", value); }
        public float BaseRotation { get => Number("baserotation"); set => Give("baserotation", value); }
        public float DamageMultiplier { get => Number("damagemultiplier", 1.0f); set => Give("damagemultiplier", value); }
        public float DelayBetweenBursts { get => Number("delaybetweenbursts"); set => Give("delaybetweenbursts", value); }
        public Vector2 FiringOffset { get => Place("firingoffset"); set => Give("firingoffset", value); }
        public float FiringRotationSpeedModifier { get => Number("firingrotationspeedmodifier", 1.0f); set => Give("firingrotationspeedmodifier", value); }
        public Vector2 FixedFiringPos { get => Place("fixedfiringpos"); set => Give("fixedfiringpos", value); }
        public Identifier FriendlyTag => Named("friendlytag");
        public Color HudTint { get => Paint("hudtint"); set => Give("hudtint", value); }
        public float LaunchImpulse { get => Number("launchimpulse"); set => Give("launchimpulse", value); }
        public bool LaunchWithoutProjectile { get => Is("launchwithoutprojectile"); set => Give("launchwithoutprojectile", value); }
        public bool LaunchWithoutRequiredItemsInLoaders { get => Is("launchwithoutrequireditemsinloaders", true); set => Give("launchwithoutrequireditemsinloaders", value); }
        public int MaxActiveProjectiles { get => Whole("maxactiveprojectiles", -1); set => Give("maxactiveprojectiles", value); }
        public float MaxAngleOffset => Number("maxangleoffset", 10.0f);
        public float MaxChargeTime => Number("maxchargetime");
        public int ProjectileCount { get => Whole("projectilecount", 1); set => Give("projectilecount", value); }
        public float RandomAimAmount { get => Number("randomaimamount"); set => Give("randomaimamount", value); }
        public float RandomAimMaxTime { get => Number("randomaimmaxtime"); set => Give("randomaimmaxtime", value); }
        public float RandomAimMinTime { get => Number("randomaimmintime"); set => Give("randomaimmintime", value); }
        public bool RandomMovement { get => Is("randommovement"); set => Give("randommovement", value); }
        public float RecoilTime { get => Number("recoiltime", 0.1f); set => Give("recoiltime", value); }
        public float Reload { get => Number("reload", 5.0f); set => Give("reload", value); }
        public float ReloadWhenOutOfPower { get => Number("reloadwhenoutofpower"); set => Give("reloadwhenoutofpower", value); }
        public float RetractionDelay { get => Number("retractiondelay"); set => Give("retractiondelay", value); }
        public float RetractionDurationMultiplier { get => Number("retractiondurationmultiplier", 1.0f); set => Give("retractiondurationmultiplier", value); }
        public Vector2 RotationLimits { get => Place("rotationlimits"); set => Give("rotationlimits", value); }
        public float RotationSpeedHighSkill => Number("rotationspeedhighskill", 5.0f);
        public float RotationSpeedLowSkill => Number("rotationspeedlowskill", 1.0f);
        public int ShotsPerBurst { get => Whole("shotsperburst", 1); set => Give("shotsperburst", value); }
        public bool SingleChargedShot { get => Is("singlechargedshot"); set => Give("singlechargedshot", value); }
        public float Spread { get => Number("spread"); set => Give("spread", value); }
        public float SpringDampingHighSkill => Number("springdampinghighskill", 10.0f);
        public float SpringDampingLowSkill => Number("springdampinglowskill", 50.0f);
        public float SpringStiffnessHighSkill => Number("springstiffnesshighskill", 2.0f);
        public float SpringStiffnessLowSkill => Number("springstiffnesslowskill", 5.0f);
        public bool TargetCharacters { get => Is("targetcharacters", true); set => Give("targetcharacters", value); }
        public bool TargetHumans { get => Is("targethumans", true); set => Give("targethumans", value); }
        public bool TargetItems { get => Is("targetitems", true); set => Give("targetitems", value); }
        public bool TargetMonsters { get => Is("targetmonsters", true); set => Give("targetmonsters", value); }
        public bool TargetSubmarines { get => Is("targetsubmarines", true); set => Give("targetsubmarines", value); }
    }

    public partial class TurretAmmo : ItemComponent
    {
        internal TurretAmmo(Item item) : base(item) { }
        public TurretAmmo(Item item, ContentXElement element) : base(item, element) { }

        public float DischargeDurationMultiplier { get => Number("dischargedurationmultiplier", 1.0f); set => Give("dischargedurationmultiplier", value); }
        public float DischargeRangeMultiplier { get => Number("dischargerangemultiplier", 1.0f); set => Give("dischargerangemultiplier", value); }
        public float DischargeRaycastRangeMultiplier { get => Number("dischargeraycastrangemultiplier", 1.0f); set => Give("dischargeraycastrangemultiplier", value); }
        public float DischargeWallRangeMultiplier { get => Number("dischargewallrangemultiplier", 1.0f); set => Give("dischargewallrangemultiplier", value); }
        public float MaxChargeTimeMultiplier { get => Number("maxchargetimemultiplier", 1.0f); set => Give("maxchargetimemultiplier", value); }
        public float PowerConsumptionMultiplier { get => Number("powerconsumptionmultiplier", 1.0f); set => Give("powerconsumptionmultiplier", value); }
        public float ReloadMultiplier { get => Number("reloadmultiplier", 1.0f); set => Give("reloadmultiplier", value); }
        public float StructureFixAmountMultiplier { get => Number("structurefixamountmultiplier", 1.0f); set => Give("structurefixamountmultiplier", value); }
    }

    public partial class Vent : ItemComponent
    {
        internal Vent(Item item) : base(item) { }
        public Vent(Item item, ContentXElement element) : base(item, element) { }

        public float FixedOxygenConsumptionFromOtherVents { get => Number("fixedoxygenconsumptionfromothervents"); set => Give("fixedoxygenconsumptionfromothervents", value); }
        public string LinkWithOtherVentsIdOrTag { get => Word("linkwithotherventsidortag"); set => Give("linkwithotherventsidortag", value); }
        public float MaxOxygenFlowToOtherVents { get => Number("maxoxygenflowtoothervents"); set => Give("maxoxygenflowtoothervents", value); }
        public bool ShouldOxygenFlowToHull { get => Is("shouldoxygenflowtohull"); set => Give("shouldoxygenflowtohull", value); }
    }

    public partial class WaterDetector : ItemComponent
    {
        internal WaterDetector(Item item) : base(item) { }
        public WaterDetector(Item item, ContentXElement element) : base(item, element) { }

        public string FalseOutput { get => Word("falseoutput"); set => Give("falseoutput", value); }
        public int MaxOutputLength { get => Whole("maxoutputlength", 200); set => Give("maxoutputlength", value); }
        public string Output { get => Word("output"); set => Give("output", value); }
    }

    public partial class Wearable
    {
        public bool AllowUseWhenWorn { get => Is("allowusewhenworn"); set => Give("allowusewhenworn", value); }
    }

    public partial class WifiComponent : ItemComponent
    {
        internal WifiComponent(Item item) : base(item) { }
        public WifiComponent(Item item, ContentXElement element) : base(item, element) { }

        public bool AllowCrossTeamCommunication { get => Is("allowcrossteamcommunication"); set => Give("allowcrossteamcommunication", value); }
        public int Channel { get => Whole("channel"); set => Give("channel", value); }
        public bool DiscardDuplicateChatMessages { get => Is("discardduplicatechatmessages"); set => Give("discardduplicatechatmessages", value); }
        public bool LinkToChat { get => Is("linktochat"); set => Give("linktochat", value); }
        public float MinChatMessageInterval { get => Number("minchatmessageinterval", 1.0f); set => Give("minchatmessageinterval", value); }
        public float Range { get => Number("range", 20000.0f); set => Give("range", value); }
    }

    public partial class Wire
    {
        public bool DropOnConnect { get => Is("droponconnect", true); set => Give("droponconnect", value); }
        public bool HiddenInGame { get => Is("hiddeningame"); set => Give("hiddeningame", value); }
        public float MaxLength { get => Number("maxlength", 5000.0f); set => Give("maxlength", value); }
        public bool NoAutoLock { get => Is("noautolock"); set => Give("noautolock", value); }
        public bool UseSpriteDepth { get => Is("usespritedepth"); set => Give("usespritedepth", value); }
        public float Width { get => Number("width", 0.3f); set => Give("width", value); }
    }

    public partial class XorComponent : BooleanOperatorComponent
    {
        internal XorComponent(Item item) : base(item) { }
        public XorComponent(Item item, ContentXElement element) : base(item, element) { }
    }
}
