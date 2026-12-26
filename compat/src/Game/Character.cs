// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Barotrauma.Networking;
using Microsoft.Xna.Framework;

namespace Barotrauma;

public partial class Character : Entity, ISerializableEntity
{
    public static readonly List<Character> CharacterList = new();

    // Mods read these directly: `Sim.Refresh` fills them in.
    public Hull? CurrentHull;
    public bool IsRagdolled;
    internal CharacterTeamType teamID;
    internal bool isDead;
    public readonly bool SpawnedByOutpostGenerator;

    public readonly AnimController AnimController;

    internal Character(Thing thing) : base(thing)
    {
        AnimController = new(this);
        CharacterHealth = new(this);
        SpeciesName = new(Sim.Text(Sim.Ask("identifier", thing)));
        SpawnedByOutpostGenerator = Sim.Flag(Sim.Ask("character.of_outpost", thing));
        Inventory = Sim.Flag(Sim.Ask("inventory.there", thing)) ? new(this) : null;
        Info = Sim.Flag(Sim.Ask("info.there", thing)) ? new(this) : null;
        var human = SpeciesName == "human";
        AIController = human ? new HumanAIController(this) : new EnemyAIController(this);
    }

    private object? Get(string property) => Sim.Ask("get", Thing, property);
    private float Number(string property) => Sim.Number(Get(property));
    private bool Is(string what) => Sim.Flag(Sim.Ask("character.is", Thing, what));

    public static Character? Controlled => Sim.Of<Character>(Sim.Ask("controlled"));

    public CharacterHealth CharacterHealth { get; }
    public CharacterInfo? Info { get; }
    public CharacterInventory? Inventory { get; }
    public virtual AIController? AIController { get; }
    public Identifier SpeciesName { get; }

    public string Name => Sim.Text(Sim.Ask("name", Thing));
    public string DisplayName => Name;
    public CharacterTeamType TeamID
    {
        get => teamID;
        set => Sim.Ask("team", Thing, teamID = value);
    }
    public CauseOfDeath? CauseOfDeath
    {
        get
        {
            if (Sim.Ask("character.cause_of_death", Thing) is not object?[] cause) { return null; }
            var prefab = cause[1] is double index ? AfflictionPrefab.At((int)index) : null;
            return new((CauseOfDeathType)(int)Sim.Number(cause[0]), prefab);
        }
    }

    public Item? SelectedItem
    {
        get => Sim.Of<Item>(Sim.Ask("character.selected", Thing));
        set => Sim.Ask("character.select", Thing, value?.Thing);
    }
    /// <summary>Whether its player's keys are kept from it. Mods set it directly: fetched after every call.</summary>
    public static bool DisableControls;
    public List<Order> CurrentOrders => Order.Of(this);
    public void SetOrder(Order order, bool isNewOrder, bool speak = true, bool force = false) => Order.Give(this, order);
    public bool IsDead => isDead;
    public bool IsHuman => SpeciesName == "human";
    public bool InWater => Is("in_water");
    public bool IsBot => Is("bot");
    public bool IsPlayer => Is("player");
    public bool IsClimbing => Is("climbing");
    public bool IsEscorted => Is("escorted");
    public bool IsHostileToPlayerTeam => Is("hostile_to_players");
    public bool IsOnPlayerTeam => TeamID is CharacterTeamType.Team1 or CharacterTeamType.Team2;
    public bool IsUnconscious => Is("unconscious");
    public bool IsIncapacitated => Is("incapacitated");

    public float Health => Vitality;
    public float Vitality => Number("vitality");
    public float Oxygen
    {
        get => Number("oxygen");
        set => Sim.Ask("set", Thing, "oxygen", value);
    }
    public float Bloodloss
    {
        get => Number("bloodloss");
        set => Sim.Ask("set", Thing, "bloodloss", value);
    }
    public float Stun
    {
        get => Number("stun");
        set => SetStun(value, true);
    }

    public Character? LastAttacker => Sim.Of<Character>(Sim.Ask("character.last_attacker", Thing));
    public Character? SelectedBy => Sim.Of<Character>(Sim.Ask("character.held_by", Thing));
    public Character? SelectedCharacter
    {
        get => Sim.Of<Character>(Sim.Ask("character.holds", Thing));
        set => Sim.Ask("character.hold", Thing, Sim.Id(value));
    }

    public float GetSkillLevel(Identifier skillIdentifier) =>
        Sim.Number(Sim.Ask("skill", Thing, skillIdentifier.Value));
    public bool HasAbilityFlag(AbilityFlags abilityFlag) =>
        Sim.Flag(Sim.Ask("character.flag", Thing, abilityFlag.ToString()));
    public bool HasTalent(Identifier identifier) =>
        Sim.Flag(Sim.Ask("character.talent", Thing, identifier.Value));
    /// <summary>Whether they are near enough to be examined; walls between them count when asked for.</summary>
    public bool CanInteractWith(
        Character c, float maxDist = 200.0f, bool checkVisibility = true, bool skipDistanceCheck = false) =>
        Sim.Flag(Sim.Ask("character.reaches", Thing, c.Thing, skipDistanceCheck ? -1.0f : maxDist, checkVisibility));

    public List<Hull> GetVisibleHulls() => Sim.All<Hull>(Sim.Ask("character.visible_hulls", Thing));

    public void Speak(
        string message, ChatMessageType? messageType = null, float delay = 0.0f, Identifier identifier = default,
        float minDurationBetweenSimilar = 0.0f) =>
        Sim.Ask("say", Thing, message, delay, identifier.Value, minDurationBetweenSimilar);

    public void SetStun(float newStun, bool allowStunDecrease = false, bool isNetworkMessage = false) =>
        Sim.Ask("character.stun", Thing, newStun, allowStunDecrease);

    public void SetAllDamage(float damageAmount, float bleedingDamageAmount, float burnDamageAmount) =>
        Sim.Ask("character.set_all_damage", Thing, damageAmount, bleedingDamageAmount, burnDamageAmount);

    public void AddAttacker(Character character, float damage) =>
        Sim.Ask("character.add_attacker", Thing, character.Thing, damage);

    public void Kill(
        CauseOfDeathType causeOfDeath, Affliction? causeOfDeathAffliction, bool isNetworkMessage = false,
        bool log = true) => Sim.Ask("kill", Thing);

    // Patched by mods; the simulation calls the patches (`Patches`).
    public void Revive(bool removeAllInjuries = true, bool createNetworkEvent = false) =>
        Sim.Ask("character.revive", Thing, removeAllInjuries);

    public AttackResult DamageLimb(
        Vector2 worldPosition, Limb hitLimb, IEnumerable<Affliction> afflictions, float stun, bool playSound,
        Vector2 attackImpulse, Character? attacker = null, float damageMultiplier = 1, bool allowStacking = true,
        float penetration = 0f, bool shouldImplode = false, bool ignoreDamageOverlay = false,
        bool recalculateVitality = true, bool ignoreFriendlyFireRestrictions = false) => default;

    public void ApplyStatusEffects(
        ActionType actionType, float deltaTime, Limb? targetLimb = null, ISerializableEntity? useTarget = null) { }

    public void SpawnInventoryItems(Inventory inventory, ContentXElement itemData, bool createNetworkEvent = true) { }

    public override string ToString() => Name;
}

public class CauseOfDeath
{
    public readonly CauseOfDeathType Type;
    public readonly AfflictionPrefab? Affliction;

    internal CauseOfDeath(CauseOfDeathType type, AfflictionPrefab? affliction) => (Type, Affliction) = (type, affliction);
}

public class AIController
{
    public readonly Character Character;

    internal AIController(Character character) => Character = character;

    /// <summary>Lets the character react to an attack that has done no damage.</summary>
    public virtual void OnAttacked(Character attacker, AttackResult attackResult) =>
        Sim.Ask("ai.attacked", Character.Thing, attacker?.Thing);
}

public class EnemyAIController : AIController
{
    internal EnemyAIController(Character character) : base(character) { }

    /// <summary>What it attacks with now; not told yet.</summary>
    public Attack? ActiveAttack => null;
}

public class HumanAIController : AIController
{
    internal HumanAIController(Character character) : base(character) { }

    private void SpeakAboutIssues() { }
}

public class AIObjectiveRescueAll
{
    public static bool IsValidTarget(Character character) => false;
}

public class CharacterInfo
{
    public const int MaxCurrentOrders = 3;
    public static int HighestManualOrderPriority => MaxCurrentOrders;

    internal readonly Character Of;

    internal CharacterInfo(Character of) => Of = of;

    public string Name => Of.Name;
    public string DisplayName => Of.Name;
    public Job? Job => Sim.Ask("job", Of.Thing) is string ? new(Of) : null;

    public void IncreaseSkillLevel(
        Identifier skillIdentifier, float increase, bool gainedFromAbility = false, bool forceNotification = false) =>
        Sim.Ask("skill.raise", Of.Thing, skillIdentifier.Value, increase, gainedFromAbility);
}

public class Job
{
    private readonly Character of;

    internal Job(Character of) => this.of = of;

    public JobPrefab Prefab => JobPrefab.Named(Sim.Text(Sim.Ask("job", of.Thing)));
    public LocalizedString Name => Sim.Text(Sim.Ask("job.name", of.Thing));
    public float GetSkillLevel(Identifier skillIdentifier) =>
        Sim.Number(Sim.Ask("skill.base", of.Thing, skillIdentifier.Value));
}

public class JobPrefab : Prefab
{
    private static readonly Dictionary<Identifier, JobPrefab> known = new();

    private JobPrefab(Identifier identifier) : base(identifier) { }

    internal static JobPrefab Named(string name)
    {
        var identifier = name.ToIdentifier();
        if (!known.TryGetValue(identifier, out var found)) { known[identifier] = found = new(identifier); }
        return found;
    }
}
