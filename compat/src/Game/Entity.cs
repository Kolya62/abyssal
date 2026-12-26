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

/// <summary>Something that has a place. In metres its place is that in its submarine.</summary>
public interface ISpatialEntity
{
    Vector2 Position { get; }
    Vector2 WorldPosition { get; }
    Vector2 SimPosition { get; }
    Submarine? Submarine { get; }
}

/// <summary>Something with a number in the round.</summary>
public abstract class Entity : ISpatialEntity
{
    internal readonly Thing Thing;

    /// <summary>Its number, which is the same on a server and its clients.</summary>
    public readonly ushort ID;

    public static EntitySpawner Spawner = new();

    internal Entity(Thing thing)
    {
        Thing = thing;
        ID = (ushort)Sim.Number(Sim.Ask("entity.id", thing));
    }
    /// <summary>One the simulation has no thing for: a submarine, the level.</summary>
    private protected Entity() => Thing = new(ThingKind.None, 0, 0);

    public bool Removed { get; internal set; }
    public bool IdFreed => Removed;
    public virtual Vector2 WorldPosition => Sim.Point(Sim.Ask("position", Thing));
    public virtual Vector2 Position => Submarine is { } sub ? WorldPosition - sub.WorldPosition : WorldPosition;
    public virtual Vector2 SimPosition => FarseerPhysics.ConvertUnits.ToSimUnits(Position);
    public Vector2 DrawPosition => WorldPosition;
    public Submarine? Submarine => Submarine.Of(Sim.Ask("submarine", Thing));

    public static Entity? FindEntityByID(ushort ID) => Sim.Of<Entity>(Sim.Ask("entity.find", ID));

    public virtual void Remove() => Sim.Ask("remove", Thing);
}

public abstract class MapEntity : Entity
{
    internal MapEntity(Thing thing) : base(thing) { }

    public virtual string Name => Sim.Text(Sim.Ask("name", Thing));

    /// <summary>Its place, from the upper left corner: where its submarine was built, and in the world.</summary>
    public virtual Rectangle Rect => Sim.Box(Sim.Ask("rect", Thing, false));
    public virtual Rectangle WorldRect => Sim.Box(Sim.Ask("rect", Thing, true));
    public override Vector2 Position => new(Rect.X + Rect.Width / 2.0f, Rect.Y - Rect.Height / 2.0f);

    public virtual float Scale
    {
        get => Sim.Number(Sim.Ask("get", Thing, "scale"));
        set => Sim.Ask("set", Thing, "scale", value);
    }
}

/// <summary>Things that scripts want made or removed. It happens after the tick.</summary>
public class EntitySpawner
{
    public void AddEntityToRemoveQueue(Entity? entity, Action<Entity>? onRemoved = null)
    {
        if (entity is null || entity.Removed) { return; }
        Sim.Ask("remove.later", entity.Thing);
        onRemoved?.Invoke(entity);
    }

    public void AddItemToRemoveQueue(Item? item) => AddEntityToRemoveQueue(item);

    public void AddItemToSpawnQueue(
        ItemPrefab itemPrefab, Vector2 worldPosition, float? condition = null, int? quality = null,
        Action<Item>? onSpawned = null) =>
        Sim.Ask("spawn", itemPrefab.Index, worldPosition, condition, quality, Later.Keep(onSpawned));

    public void AddItemToSpawnQueue(
        ItemPrefab itemPrefab, Inventory inventory, float? condition = null, int? quality = null,
        Action<Item>? onSpawned = null, bool spawnIfInventoryFull = true, bool ignoreLimbSlots = false,
        InvSlotType slot = InvSlotType.None) =>
        Sim.Ask("spawn", itemPrefab.Index, Sim.Id(inventory.Owner), condition, quality, Later.Keep(onSpawned));
}

public class Hull : MapEntity
{
    public static readonly List<Hull> HullList = new();

    internal Hull(Thing thing) : base(thing) => HullList.Add(this);

    public float WaterPercentage => Sim.Number(Sim.Ask("get", Thing, "waterpercentage"));
    public float WaterVolume => Sim.Number(Sim.Ask("get", Thing, "watervolume"));
    public float Oxygen => Sim.Number(Sim.Ask("get", Thing, "oxygen"));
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
