// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using FarseerPhysics;
using FarseerPhysics.Common;
using FarseerPhysics.Dynamics;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>The solid body of a limb, an item or a submarine, in metres; or one a mod has made.</summary>
public class PhysicsBody
{
    /// <summary>What the simulation calls the owner: a thing, the number of a submarine, or that of a body of a mod.</summary>
    internal readonly object Owner;
    private readonly string kind;
    private readonly object? user;

    internal PhysicsBody(Limb limb) => (Owner, kind, user) = (limb.Thing, "body", limb);
    internal PhysicsBody(Item item) => (Owner, kind, user) = (item.Thing, "body", item);
    internal PhysicsBody(Submarine submarine) => (Owner, kind, user) = (submarine.Index, "hull", submarine);

    public Vector2 SimPosition => Sim.Point(Sim.Ask($"{kind}.position", Owner));
    public Vector2 Position => ConvertUnits.ToDisplayUnits(SimPosition);
    public Vector2 LinearVelocity
    {
        get => Sim.Point(Sim.Ask($"{kind}.velocity", Owner));
        set => Sim.Ask($"{kind}.set_velocity", Owner, value);
    }
    public float Rotation => Sim.Number(Sim.Ask($"{kind}.rotation", Owner));
    public float Mass => Sim.Number(Sim.Ask($"{kind}.mass", Owner));
    public bool Enabled => Sim.Ask($"{kind}.enabled", Owner) is not false;

    // Metres; a round body has a radius alone.
    private object?[] Size => Sim.Ask($"{kind}.size", Owner) as object?[] ?? [];
    public float Width => Sim.Number(Size.ElementAtOrDefault(0));
    public float Height => Sim.Number(Size.ElementAtOrDefault(1));
    public float Radius => Sim.Number(Size.ElementAtOrDefault(2));

    private Body? body;
    public Body FarseerBody => body ??= new() { UserData = user, Of = new Bodies.Keeper(this) };
    internal Body Body => FarseerBody;

    public bool SetTransform(Vector2 simPosition, float rotation, bool setPrevTransform = true) =>
        Sim.Flag(Sim.Ask($"{kind}.place", Owner, simPosition, rotation));
    public void ResetDynamics() => Sim.Ask($"{kind}.stop", Owner);
    public void ApplyLinearImpulse(Vector2 impulse) => Sim.Ask($"{kind}.impulse", Owner, impulse);
    public void ApplyForce(Vector2 force) => Sim.Ask($"{kind}.force", Owner, force);
}

/// <summary>Bodies mods look at, and those they make themselves.</summary>
internal static class Bodies
{
    /// <summary>The body of something of the simulation.</summary>
    internal sealed class Keeper(PhysicsBody of) : Body.IKeeper
    {
        public Vector2 Vector(string what) => what == "position" ? of.SimPosition : of.LinearVelocity;
        public float Number(string what) => what switch { "rotation" => of.Rotation, "mass" => of.Mass, _ => 0.0f };
        public void Set(string what, params object?[] values)
        {
            switch (what)
            {
                case "velocity": of.LinearVelocity = (Vector2)values[0]!; break;
                case "transform": of.SetTransform((Vector2)values[0]!, (float)values[1]!); break;
                case "rotation": of.SetTransform(of.SimPosition, (float)values[0]!); break;
                case "impulse": of.ApplyLinearImpulse((Vector2)values[0]!); break;
                case "force": of.ApplyForce((Vector2)values[0]!); break;
                default: break;
            }
        }
        // Things of the game keep the shapes they have.
        public Fixture Shape(Body body, Vertices vertices, float density, Category categories, Category collidesWith) => new() { Body = body };
        public void Filter(Fixture shape) { }
        public void Remove(Fixture shape) { }
    }

    /// <summary>A body of a mod: it is where the mod puts it, and touches what comes there.</summary>
    internal sealed class Own(int number) : Body.IKeeper
    {
        public readonly int Number = number;
        public readonly Dictionary<int, Fixture> Shapes = new();
        private static int lastShape;

        public Vector2 Vector(string what) => Sim.Point(Sim.Ask("own.get", Number, what));
        float Body.IKeeper.Number(string what) => Sim.Number(Sim.Ask("own.get", Number, what));
        public void Set(string what, params object?[] values) =>
            Sim.Ask("own.set", new object?[] { Number, what }.Concat(values).ToArray());
        public Fixture Shape(Body body, Vertices vertices, float density, Category categories, Category collidesWith)
        {
            var shape = new Fixture { Body = body, CollisionCategories = categories, CollidesWith = collidesWith };
            Shapes[++lastShape] = shape;
            Sim.Ask(
                "own.shape", Number, lastShape, vertices.Select(v => (object?)v).ToArray(), density, (int)categories, (int)collidesWith);
            return shape;
        }
        public void Filter(Fixture shape)
        {
            foreach (var (number, _) in Shapes.Where(s => s.Value == shape))
            {
                Sim.Ask("own.filter", Number, number, (int)shape.CollisionCategories, (int)shape.CollidesWith);
            }
        }
        public void Remove(Fixture shape)
        {
            foreach (var (number, _) in Shapes.Where(s => s.Value == shape).ToList())
            {
                Shapes.Remove(number);
                Sim.Ask("own.unshape", Number, number);
            }
        }
    }

    private static readonly Dictionary<int, Body> own = new();

    /// <summary>Mods make bodies through the physics' own class.</summary>
    internal static void Connect()
    {
        World.Only.Make = (position, rotation, kind) =>
        {
            var number = (int)Sim.Number(Sim.Ask("own.new", position, rotation, (int)kind));
            return own[number] = new Body { Of = new Own(number) };
        };
        World.Only.Gone = body =>
        {
            if (body.Of is Own keeper && own.Remove(keeper.Number)) { Sim.Ask("own.remove", keeper.Number); }
        };
    }

    internal static void Forget() => own.Clear();

    /// <summary>
    /// Something has touched a shape of a mod, or has let go: (body, shape, whether it touches, the other thing, where, which way).
    /// The answer: whether it is to be held up.
    /// </summary>
    internal static object? Touched(object?[] v)
    {
        if (!own.TryGetValue((int)Sim.Number(v[0]), out var body)
            || !((Own)body.Of!).Shapes.TryGetValue((int)Sim.Number(v[1]), out var shape)) { return true; }
        var other = Sim.Of<object>(v[3]) switch
        {
            Item item => item.body?.FarseerBody,
            Limb limb => limb.body.FarseerBody,
            _ => Submarine.Of(v[3])?.PhysicsBody.FarseerBody,
        };
        // The level's rock has a body without an owner.
        other ??= new();
        var theirs = new Fixture { Body = other, UserData = other.UserData };
        FarseerPhysics.Dynamics.Contacts.Contact contact = new()
        {
            FixtureA = shape, FixtureB = theirs, Point = Sim.Point(v[4]), Normal = Sim.Point(v[5]),
        };
        if (Sim.Flag(v[2])) { return shape.OnCollision?.Invoke(shape, theirs, contact) ?? true; }
        shape.OnSeparation?.Invoke(shape, theirs, contact);
        return null;
    }
}

public enum SubmarineType { Player, Outpost, OutpostModule, Wreck, BeaconStation, AIControlled, Ruin }

public class SubmarineInfo
{
    private readonly int index;
    internal SubmarineInfo(int index) => this.index = index;

    public string Name => Sim.Text(Sim.Ask("submarine.name", index));
    public LocalizedString DisplayName => Name;
    public SubmarineType Type => (SubmarineType)(int)Sim.Number(Sim.Ask("submarine.type", index));
    public bool IsPlayer => Type == SubmarineType.Player;
    public bool IsOutpost => Type == SubmarineType.Outpost;
    public bool IsWreck => Type == SubmarineType.Wreck;
    public bool IsBeacon => Type == SubmarineType.BeaconStation;
}

public class SubmarineBody
{
    public readonly PhysicsBody Body;
    private readonly Submarine of;
    internal SubmarineBody(Submarine of) => (this.of, Body) = (of, new(of));

    public Vector2 Velocity
    {
        get => of.Velocity;
        set => of.Velocity = value;
    }
    public Rectangle Borders => of.Borders;
}

public class Submarine : Entity
{
    private static readonly Dictionary<int, Submarine> known = new();
    internal readonly int Index;

    private Submarine(int index)
    {
        Index = index;
        Info = new(index);
        SubBody = new(this);
    }

    /// <summary>The main submarine of each team. Read anew for every call of a mod.</summary>
    public static Submarine?[] MainSubs = new Submarine?[2];
    public static Submarine? MainSub => MainSubs[0];

    /// <summary>All that are there: the crew's, outposts, wrecks, …</summary>
    public static List<Submarine> Loaded =>
        Enumerable.Range(0, (int)Sim.Number(Sim.Ask("submarines"))).Select(i => Of((double)i)!).ToList();

    internal static Submarine? Of(object? index)
    {
        if (index is not double number) { return null; }
        var i = (int)number;
        if (!known.TryGetValue(i, out var found)) { known[i] = found = new(i); }
        return found;
    }
    internal static void Forget() => known.Clear();

    public SubmarineInfo Info { get; }
    public SubmarineBody SubBody { get; }
    public PhysicsBody PhysicsBody => SubBody.Body;

    public CharacterTeamType TeamID => (CharacterTeamType)(int)Sim.Number(Sim.Ask("submarine.team", Index));
    public override Vector2 WorldPosition => Sim.Point(Sim.Ask("submarine.position", Index));
    public override Vector2 Position => WorldPosition;
    /// <summary>Metres a second.</summary>
    public Vector2 Velocity
    {
        get => PhysicsBody.LinearVelocity;
        set => PhysicsBody.LinearVelocity = value;
    }
    /// <summary>The box around it, from its middle.</summary>
    public Rectangle Borders => Sim.Box(Sim.Ask("submarine.borders", Index));
    public Rectangle WorldBorders
    {
        get
        {
            var (box, at) = (Borders, WorldPosition);
            return new(box.X + (int)at.X, box.Y + (int)at.Y, box.Width, box.Height);
        }
    }
    /// <summary>Its outline, in pixels from its middle.</summary>
    public List<Vector2> HullVertices => (Sim.Ask("submarine.outline", Index) as object?[] ?? []).Select(Sim.Point).ToList();
    public IEnumerable<Submarine> DockedTo => (Sim.Ask("submarine.docked", Index) as object?[] ?? []).Select(Of).OfType<Submarine>().ToList();
    public IEnumerable<Submarine> GetConnectedSubs() => DockedTo.Prepend(this);

    public List<Item> GetItems(bool alsoFromConnectedSubs)
    {
        var all = alsoFromConnectedSubs ? GetConnectedSubs().ToHashSet() : [this];
        return Item.ItemList.Where(i => i.Submarine is { } on && all.Contains(on)).ToList();
    }

    public void SetPosition(Vector2 position, List<Submarine>? checkd = null, bool forceUndockFromStaticSubmarines = true) =>
        Sim.Ask("submarine.place", Index, position);
}
