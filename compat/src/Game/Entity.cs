// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Microsoft.Xna.Framework;

namespace Barotrauma;

public interface ISerializableEntity
{
    string Name { get; }
}

/// <summary>Something with a number in the round.</summary>
public abstract class Entity
{
    internal readonly Thing Thing;

    /// <summary>Its number, which is the same on a server and its clients.</summary>
    public readonly ushort ID;

    public static EntitySpawner Spawner = new();

    internal Entity(Thing thing)
    {
        Thing = thing;
        ID = (ushort)World.Number(World.Ask("entity.id", thing));
    }

    public bool Removed { get; internal set; }
    public bool IdFreed => Removed;
    public virtual Vector2 WorldPosition => World.Point(World.Ask("position", Thing));
    public Vector2 DrawPosition => WorldPosition;
    public Submarine? Submarine => Submarine.Of(World.Ask("submarine", Thing));

    public static Entity? FindEntityByID(ushort ID) => World.Of<Entity>(World.Ask("entity.find", ID));

    public virtual void Remove() => World.Ask("remove", Thing);
}

public abstract class MapEntity : Entity
{
    internal MapEntity(Thing thing) : base(thing) { }

    public virtual string Name => World.Text(World.Ask("name", Thing));

    public virtual float Scale
    {
        get => World.Number(World.Ask("get", Thing, "scale"));
        set => World.Ask("set", Thing, "scale", value);
    }
}

/// <summary>Things that scripts want made or removed. It happens after the tick.</summary>
public class EntitySpawner
{
    public void AddEntityToRemoveQueue(Entity? entity, Action<Entity>? onRemoved = null)
    {
        if (entity is null || entity.Removed) { return; }
        World.Ask("remove.later", entity.Thing);
        onRemoved?.Invoke(entity);
    }

    public void AddItemToRemoveQueue(Item? item) => AddEntityToRemoveQueue(item);

    public void AddItemToSpawnQueue(
        ItemPrefab itemPrefab, Vector2 worldPosition, float? condition = null, int? quality = null,
        Action<Item>? onSpawned = null) =>
        World.Ask("spawn", itemPrefab.Index, worldPosition, condition, quality, Later.Keep(onSpawned));

    public void AddItemToSpawnQueue(
        ItemPrefab itemPrefab, Inventory inventory, float? condition = null, int? quality = null,
        Action<Item>? onSpawned = null, bool spawnIfInventoryFull = true, bool ignoreLimbSlots = false,
        InvSlotType slot = InvSlotType.None) =>
        World.Ask("spawn", itemPrefab.Index, World.Id(inventory.Owner), condition, quality, Later.Keep(onSpawned));
}

public class Hull : MapEntity
{
    public static readonly List<Hull> HullList = new();

    internal Hull(Thing thing) : base(thing) => HullList.Add(this);

    public float WaterPercentage => World.Number(World.Ask("get", Thing, "waterpercentage"));
    public float WaterVolume => World.Number(World.Ask("get", Thing, "watervolume"));
    public float Oxygen => World.Number(World.Ask("get", Thing, "oxygen"));
}

public class Submarine
{
    private static readonly Dictionary<int, Submarine> known = new();
    internal readonly int Index;

    private Submarine(int index) => Index = index;

    /// <summary>The main submarine of each team. Read anew for every call of a mod.</summary>
    public static Submarine?[] MainSubs = new Submarine?[2];
    public static Submarine? MainSub => MainSubs[0];

    internal static Submarine? Of(object? index)
    {
        if (index is not double number) { return null; }
        var i = (int)number;
        if (!known.TryGetValue(i, out var found)) { known[i] = found = new(i); }
        return found;
    }

    public Vector2 WorldPosition => World.Point(World.Ask("submarine.position", Index));
    public Vector2 DrawPosition => WorldPosition;
}

/// <summary>What waits to be called back by the simulation.</summary>
internal static class Later
{
    private static readonly Dictionary<int, Delegate> waiting = new();
    private static int next;

    public static object? Keep(Delegate? function)
    {
        if (function is null) { return null; }
        waiting[++next] = function;
        return next;
    }

    public static void Call(int number, params object?[] values)
    {
        if (waiting.Remove(number, out var function)) { function.DynamicInvoke(values); }
    }

    public static void Forget() => waiting.Clear();
}
