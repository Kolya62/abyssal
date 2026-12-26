// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using FarseerPhysics.Dynamics;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>What a bite, a blow or a shot does.</summary>
public class Attack
{
    // (cool-down, damage to walls, how much of its impact goes to the submarine)
    internal Attack(object? of)
    {
        var parts = of as object?[] ?? [];
        CoolDown = Sim.Number(parts.ElementAtOrDefault(0));
        StructureDamage = Sim.Number(parts.ElementAtOrDefault(1));
        SubmarineImpactMultiplier = parts.Length > 2 ? Sim.Number(parts[2]) : 1.0f;
    }

    public float CoolDown { get; }
    public float StructureDamage { get; }
    public float SubmarineImpactMultiplier { get; }
    public IEnumerable<StatusEffect> StatusEffects => [];
}

public class Explosion
{
    public readonly Attack Attack = new(null);
}

/// <summary>An affliction: one a character has, whose strength the simulation knows, or a new one of a mod's.</summary>
public class Affliction
{
    public readonly AfflictionPrefab Prefab;
    public Character? Source;

    private readonly Character? of;
    private readonly double number;
    private float strength;

    internal Affliction(AfflictionPrefab prefab, float strength, Character? source = null) =>
        (Prefab, this.strength, Source) = (prefab, strength, source);

    internal Affliction(AfflictionPrefab prefab, float strength, Character of, double number) :
        this(prefab, strength) => (this.of, this.number) = (of, number);

    internal static Affliction Make(AfflictionPrefab prefab, float strength, Character? of, double number) =>
        prefab.Type == "bleeding"
            ? of is null ? new AfflictionBleeding(prefab, strength) : new AfflictionBleeding(prefab, strength, of, number)
            : of is null ? new(prefab, strength) : new(prefab, strength, of, number);

    public Identifier Identifier => Prefab.Identifier;
    public string Name => Prefab.Name.Value;

    public float Strength
    {
        get => strength;
        set
        {
            strength = value;
            if (of is not null) { Sim.Ask("affliction.set", of.Thing, number, value); }
        }
    }

    /// <summary>The simulation says how strong it is.</summary>
    internal void Tell(float now) => strength = now;

    public virtual void Update(CharacterHealth characterHealth, Limb? targetLimb, float deltaTime) { }

    public override string ToString() => $"{Name} ({Strength})";
}

public class AfflictionBleeding : Affliction
{
    internal AfflictionBleeding(AfflictionPrefab prefab, float strength) : base(prefab, strength) { }
    internal AfflictionBleeding(AfflictionPrefab prefab, float strength, Character of, double number) :
        base(prefab, strength, of, number) { }

    public override void Update(CharacterHealth characterHealth, Limb? targetLimb, float deltaTime) { }
}

public class AfflictionPrefab : Prefab
{
    public static readonly PrefabCollection<AfflictionPrefab> Prefabs = new();
    private static List<AfflictionPrefab> all = [];

    public readonly string Type;
    public readonly LocalizedString Name;
    public readonly LocalizedString CauseOfDeathDescription;
    public readonly bool LimbSpecific;
    public readonly LimbType IndicatorLimb;
    public readonly float ShowInHealthScannerThreshold;
    public readonly float MaxStrength;
    internal readonly int Index;

    private AfflictionPrefab(int index, object?[] of) : base(Sim.Text(of[0]).ToIdentifier())
    {
        Index = index;
        Type = Sim.Text(of[1]);
        Name = Sim.Text(of[2]);
        CauseOfDeathDescription = Sim.Text(of[3]);
        LimbSpecific = Sim.Flag(of[4]);
        IndicatorLimb = Enum.TryParse<LimbType>(Sim.Text(of[5]), true, out var limb) ? limb : LimbType.None;
        ShowInHealthScannerThreshold = Sim.Number(of[6]);
        MaxStrength = Sim.Number(of[7]);
    }

    internal static void Load(object?[] prefabs)
    {
        all = prefabs.Select((of, i) => new AfflictionPrefab(i, (object?[])of!)).ToList();
        Prefabs.Fill(all);
    }

    internal static AfflictionPrefab? At(int index) => index >= 0 && index < all.Count ? all[index] : null;

    public Affliction Instantiate(float strength, Character? source = null)
    {
        var made = Affliction.Make(this, strength, null, 0);
        made.Source = source;
        return made;
    }
}

/// <summary>What an attack has done, or is about to do.</summary>
public struct AttackResult
{
    public float Damage;
    public readonly List<Affliction> Afflictions;
    public Limb? HitLimb;
    public readonly List<DamageModifier>? AppliedDamageModifiers;

    public AttackResult(float damage, List<DamageModifier>? appliedDamageModifiers = null)
    {
        Damage = damage;
        Afflictions = [];
        AppliedDamageModifiers = appliedDamageModifiers;
    }

    public AttackResult(List<Affliction> afflictions, Limb? hitLimb, List<DamageModifier>? appliedDamageModifiers = null)
    {
        HitLimb = hitLimb;
        Afflictions = afflictions;
        AppliedDamageModifiers = appliedDamageModifiers;
        Damage = afflictions.Sum(a => a.Strength);
    }
}

public class DamageModifier
{
    public float DamageMultiplier { get; internal set; }
    public string AfflictionIdentifiers { get; internal set; } = "";
    public string AfflictionTypes { get; internal set; } = "";
}

public class CharacterHealth
{
    /// <summary>What belongs to one part of the body.</summary>
    public class LimbHealth
    {
        internal readonly int Index;
        internal LimbHealth(int index) => Index = index;
    }

    public readonly Character Character;
    private readonly List<LimbHealth> limbs = [];

    internal CharacterHealth(Character character) => Character = character;

    /// <summary>Whose health window the player looks at.</summary>
    public static CharacterHealth? OpenHealthWindow
    {
        get => Sim.Of<Character>(Sim.Ask("health.window"))?.CharacterHealth;
        set => Sim.Ask("health.open_window", value?.Character.Thing);
    }

    /// <summary>
    /// All of them with the part each is on. Mods read it directly: it is brought up to date before mods are called and
    /// whenever a method here asks the simulation. An affliction stays the same object as long as it lasts.
    /// </summary>
    internal readonly Dictionary<Affliction, LimbHealth?> afflictions = new();
    private readonly Dictionary<double, Affliction> numbered = new();

    private LimbHealth Part(int index)
    {
        while (limbs.Count <= index) { limbs.Add(new(limbs.Count)); }
        return limbs[index];
    }

    /// <summary>What the simulation says of all of them: (number, prefab, strength, part of the body or −1).</summary>
    internal void Tell(object?[] all)
    {
        afflictions.Clear();
        var there = new HashSet<double>();
        foreach (object?[] one in all.Cast<object?[]>())
        {
            if (AfflictionPrefab.At((int)Sim.Number(one[1])) is not { } prefab || one[0] is not double number) { continue; }
            if (!numbered.TryGetValue(number, out var affliction))
            {
                numbered[number] = affliction = Affliction.Make(prefab, 0, Character, number);
            }
            affliction.Tell(Sim.Number(one[2]));
            var part = (int)Sim.Number(one[3]);
            afflictions[affliction] = part < 0 ? null : Part(part);
            there.Add(number);
        }
        foreach (var gone in numbered.Keys.Where(n => !there.Contains(n)).ToList()) { numbered.Remove(gone); }
    }

    private IEnumerable<(Affliction Affliction, int Limb)> Read()
    {
        Tell(Sim.Ask("afflictions", Character.Thing) as object?[] ?? []);
        return afflictions.Select(a => (a.Key, a.Value?.Index ?? -1)).ToList();
    }

    public float MaxVitality => Sim.Number(Sim.Ask("get", Character.Thing, "maxvitality"));
    public float Vitality => Character.Vitality;

    public IReadOnlyCollection<Affliction> GetAllAfflictions() => Read().Select(a => a.Affliction).ToList();
    public IEnumerable<Affliction> GetAllAfflictions(Func<Affliction, bool> limbHealthFilter) =>
        GetAllAfflictions().Where(limbHealthFilter);

    public Affliction? GetAffliction(string identifier, bool allowLimbAfflictions = true) =>
        GetAffliction(identifier.ToIdentifier(), allowLimbAfflictions);
    public Affliction? GetAffliction(Identifier identifier, bool allowLimbAfflictions = true) =>
        Read().FirstOrDefault(a => a.Affliction.Identifier == identifier && (allowLimbAfflictions || a.Limb < 0)).Affliction;
    public Affliction? GetAffliction(Identifier identifier, Limb limb) =>
        Read().FirstOrDefault(a => a.Affliction.Identifier == identifier && a.Limb == limb.HealthIndex).Affliction;

    public float GetAfflictionStrengthByIdentifier(Identifier afflictionIdentifier, bool allowLimbAfflictions = true) =>
        GetAffliction(afflictionIdentifier, allowLimbAfflictions)?.Strength ?? 0.0f;

    public Limb? GetAfflictionLimb(Affliction affliction)
    {
        var index = Read().Where(a => a.Affliction.Prefab == affliction.Prefab).Select(a => a.Limb).FirstOrDefault(-1);
        return index < 0 ? null : Character.AnimController.Limbs.FirstOrDefault(l => l.HealthIndex == index);
    }

    public float GetResistance(AfflictionPrefab afflictionPrefab, LimbType limbType) =>
        Sim.Number(Sim.Ask("resistance", Character.Thing, afflictionPrefab.Index, limbType));

    public void ApplyAffliction(
        Limb? targetLimb, Affliction affliction, bool allowStacking = true, bool ignoreUnkillability = false,
        bool recalculateVitality = true) =>
        Sim.Ask("afflict", Character.Thing, affliction.Prefab.Index, affliction.Strength, targetLimb?.Thing, allowStacking);

    public void ReduceAfflictionOnAllLimbs(
        Identifier afflictionIdOrType, float amount, ActionType? treatmentAction = null, Character? attacker = null) =>
        Sim.Ask("relieve", Character.Thing, afflictionIdOrType.Value, amount, null);

    public void ReduceAfflictionOnLimb(
        Limb targetLimb, Identifier afflictionIdOrType, float amount, ActionType? treatmentAction = null,
        Character? attacker = null) =>
        Sim.Ask("relieve", Character.Thing, afflictionIdOrType.Value, amount, targetLimb.Thing);

    // Patched by mods; the simulation calls the patches.
    public void RecalculateVitality() => Sim.Ask("health.recalculate", Character.Thing);
    public void ApplyDamage(
        Limb hitLimb, AttackResult attackResult, bool allowStacking = true, bool recalculateVitality = true)
    {
        foreach (var affliction in attackResult.Afflictions)
        {
            ApplyAffliction(hitLimb, affliction, allowStacking, false, recalculateVitality);
        }
    }

    private void InitProjSpecific(ContentXElement element, Character character) { }
    public void AddToGUIUpdateList() { }
    private void UpdateBleedingProjSpecific(AfflictionBleeding affliction, Limb targetLimb, float deltaTime) { }
}

public class Limb : ISpatialEntity
{
    internal readonly Thing Thing;
    public readonly Character character;
    public readonly LimbType type;
    public readonly PhysicsBody body;

    internal Limb(Thing thing, Character of)
    {
        (Thing, character) = (thing, of);
        type = (LimbType)(int)Sim.Number(Sim.Ask("limb.type", thing));
        HealthIndex = (int)Sim.Number(Sim.Ask("limb.health", thing));
        body = new(this);
    }

    public int HealthIndex { get; }
    public bool IsSevered
    {
        get => Sim.Flag(Sim.Ask("limb.severed", Thing));
        set
        {
            if (value) { Sim.Ask("limb.sever", Thing); }
        }
    }
    public Vector2 WorldPosition => Sim.Point(Sim.Ask("position", Thing));
    public Submarine? Submarine => character.Submarine;
    public Vector2 Position => body.Position;
    public Vector2 SimPosition => body.SimPosition;
    public Vector2 LinearVelocity => body.LinearVelocity;
    public float Mass => body.Mass;
    /// <summary>How it attacks; only the limbs of monsters do.</summary>
    public readonly Attack? attack = null;
}

/// <summary>What holds two limbs together. Mods only look whether it still does.</summary>
public class LimbJoint
{
    public readonly Limb LimbA;
    public readonly Limb LimbB;

    internal LimbJoint(Limb a, Limb b) => (LimbA, LimbB) = (a, b);

    public bool IsSevered
    {
        get => LimbA.IsSevered || LimbB.IsSevered;
        set => LimbB.IsSevered = value;
    }

    // Where the two meet is not told: the middle of each limb stands for it.
    public Body BodyA => LimbA.body.Body;
    public Body BodyB => LimbB.body.Body;
    public Vector2 LocalAnchorA => Vector2.Zero;
    public Vector2 LocalAnchorB => Vector2.Zero;
}

public abstract class Ragdoll
{
    private readonly Character character;
    private Limb[]? limbs;
    /// <summary>Mods read it directly. A body keeps its limbs, so it is filled in once.</summary>
    public readonly LimbJoint[] LimbJoints;

    private protected Ragdoll(Character character)
    {
        this.character = character;
        LimbJoints = ReadJoints();
    }

    public Character Character => character;
    public Limb[] Limbs => limbs ??= (Sim.Ask("limbs", character.Thing) as object?[] ?? [])
        .OfType<Thing>().Select(l => Sim.Keep(l, new Limb(l, character))).ToArray();
    /// <summary>What it stands and swims with; here that is the body of its main limb.</summary>
    public PhysicsBody Collider => MainLimb.body;
    public Limb MainLimb => GetLimb(LimbType.Torso) ?? Limbs[0];
    public Vector2 TargetMovement => Sim.Point(Sim.Ask("character.movement", character.Thing));

    private LimbJoint[] ReadJoints()
    {
        var pairs = Sim.Ask("joints", character.Thing) as object?[] ?? [];
        // The limbs belong to this very character, which is not known by its number before it is made.
        return pairs.Cast<object?[]>()
            .Select(p => new LimbJoint(Own((Thing)p[0]!), Own((Thing)p[1]!))).ToArray();
        Limb Own(Thing limb) => Limbs.First(l => l.Thing == limb);
    }

    public Limb? GetLimb(
        LimbType limbType, bool excludeSevered = true, bool excludeLimbsWithSecondaryType = false,
        bool useSecondaryType = false) =>
        Limbs.FirstOrDefault(l => l.type == limbType && !(excludeSevered && l.IsSevered));

    public bool HasIntactLimb(LimbType limbType) => GetLimb(limbType) is not null;
}

public class AnimController : Ragdoll
{
    internal AnimController(Character character) : base(character) { }

    // Patched by mods; the simulation calls the patches.
    protected float GetAimWobble(Limb rightHand, Limb leftHand, Item heldItem) => 0.0f;
}
