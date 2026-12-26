// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using FarseerPhysics.Common;
using FarseerPhysics.Dynamics.Contacts;
using Microsoft.Xna.Framework;

namespace FarseerPhysics
{
    /// <summary>The game measures in pixels, its physics in metres.</summary>
    public static class ConvertUnits
    {
        public const float Ratio = 100.0f;

        public static float ToDisplayUnits(float simUnits) => simUnits * Ratio;
        public static Vector2 ToDisplayUnits(Vector2 simUnits) => simUnits * Ratio;
        public static float ToSimUnits(float displayUnits) => displayUnits / Ratio;
        public static Vector2 ToSimUnits(Vector2 displayUnits) => displayUnits / Ratio;
    }

    public enum BodyType { Static, Kinematic, Dynamic }
}

namespace FarseerPhysics.Common
{
    public class Vertices : List<Vector2>
    {
        public Vertices() { }
        public Vertices(int capacity) : base(capacity) { }
        public Vertices(IEnumerable<Vector2> vertices) : base(vertices) { }
    }

    public struct FixedArray2<T>
    {
        private T first, second;

        public T this[int index]
        {
            readonly get => index == 0 ? first : second;
            set
            {
                if (index == 0) { first = value; } else { second = value; }
            }
        }
    }
}

namespace FarseerPhysics.Dynamics.Contacts
{
    /// <summary>Two shapes that touch: where, and which way.</summary>
    public class Contact
    {
        public Vector2 Normal { get; init; }
        public Vector2 Point { get; init; }
        public Fixture? FixtureA { get; init; }
        public Fixture? FixtureB { get; init; }

        public void GetWorldManifold(out Vector2 normal, out FixedArray2<Vector2> points)
        {
            normal = Normal;
            points = new() { [0] = Point, [1] = Point };
        }
    }
}

namespace FarseerPhysics.Dynamics
{
    public delegate bool OnCollisionEventHandler(Fixture sender, Fixture other, Contact contact);
    public delegate void OnSeparationEventHandler(Fixture sender, Fixture other, Contact? contact);

    /// <summary>What may touch what: a bit for each kind.</summary>
    [Flags]
    public enum Category
    {
        None = 0, All = int.MaxValue,
        Cat1 = 0x1, Cat2 = 0x2, Cat3 = 0x4, Cat4 = 0x8, Cat5 = 0x10, Cat6 = 0x20, Cat7 = 0x40, Cat8 = 0x80, Cat9 = 0x100,
        Cat10 = 0x200, Cat11 = 0x400, Cat12 = 0x800, Cat13 = 0x1000, Cat14 = 0x2000, Cat15 = 0x4000, Cat16 = 0x8000,
        Cat17 = 0x10000, Cat18 = 0x20000, Cat19 = 0x40000, Cat20 = 0x80000, Cat21 = 0x100000, Cat22 = 0x200000,
        Cat23 = 0x400000, Cat24 = 0x800000, Cat25 = 0x1000000, Cat26 = 0x2000000, Cat27 = 0x4000000, Cat28 = 0x8000000,
        Cat29 = 0x10000000, Cat30 = 0x20000000, Cat31 = 0x40000000,
    }

    /// <summary>
    /// A body of the simulation, or one a mod has made. It says and does nothing by itself: <see cref="Of"/> does, which the stand-in
    /// for the game gives it.
    /// </summary>
    public class Body
    {
        /// <summary>What a body can be asked and told; the names are those of its members.</summary>
        public interface IKeeper
        {
            Vector2 Vector(string what);
            float Number(string what);
            void Set(string what, params object?[] values);
            Fixture Shape(Body body, Vertices vertices, float density, Category categories, Category collidesWith);
            void Filter(Fixture shape);
            void Remove(Fixture shape);
        }

        private readonly Vector2 fixedPosition;

        public object? UserData;
        public IKeeper? Of { get; init; }
        public World World { get; init; } = World.Only;

        public Vector2 Position
        {
            get => Of?.Vector("position") ?? fixedPosition;
            init => fixedPosition = value;
        }
        public float Rotation
        {
            get => Of?.Number("rotation") ?? 0.0f;
            set => Of?.Set("rotation", value);
        }
        public Vector2 LinearVelocity
        {
            get => Of?.Vector("velocity") ?? Vector2.Zero;
            set => Of?.Set("velocity", value);
        }
        public float AngularVelocity
        {
            get => Of?.Number("spin") ?? 0.0f;
            set => Of?.Set("spin", value);
        }
        public float Mass => Of?.Number("mass") ?? 1.0f;

        public void SetTransform(Vector2 position, float rotation) => Of?.Set("transform", position, rotation);
        public void ApplyLinearImpulse(Vector2 impulse) => Of?.Set("impulse", impulse);
        public void ApplyForce(Vector2 force) => Of?.Set("force", force);

        /// <summary>A point of the body in the world.</summary>
        public Vector2 GetWorldPoint(Vector2 localPoint) => Position + Turned(localPoint, Rotation);
        public Vector2 GetLocalPoint(Vector2 worldPoint) => Turned(worldPoint - Position, -Rotation);

        private static Vector2 Turned(Vector2 point, float radians)
        {
            if (radians == 0.0f) { return point; }
            var (sin, cos) = MathF.SinCos(radians);
            return new(point.X * cos - point.Y * sin, point.X * sin + point.Y * cos);
        }

        public Fixture CreatePolygon(
            Vertices vertices, float density, Category collisionCategory = Category.Cat1, Category collidesWith = Category.All) =>
            Of?.Shape(this, vertices, density, collisionCategory, collidesWith) ?? new Fixture { Body = this };
        public void Remove(Fixture fixture) => Of?.Remove(fixture);
    }

    /// <summary>A shape of a body.</summary>
    public class Fixture
    {
        public object? UserData;
        public OnCollisionEventHandler? OnCollision;
        public OnSeparationEventHandler? OnSeparation;

        public Body? Body { get; init; }
        private Category categories = Category.Cat1, collidesWith = Category.All;

        public Category CollisionCategories
        {
            get => categories;
            set
            {
                categories = value;
                Body?.Of?.Filter(this);
            }
        }
        public Category CollidesWith
        {
            get => collidesWith;
            set
            {
                collidesWith = value;
                Body?.Of?.Filter(this);
            }
        }
    }

    /// <summary>All bodies. Mods make their own here.</summary>
    public class World
    {
        public static readonly World Only = new();

        /// <summary>Makes a body: (position, rotation, kind). Set by the stand-in for the game.</summary>
        public Func<Vector2, float, BodyType, Body>? Make { get; set; }
        public Action<Body>? Gone { get; set; }

        /// <summary>Whether the bodies are being moved right now. Mods are never called then.</summary>
        public bool IsLocked => false;

        public Body CreateBody(Vector2 position = default, float rotation = 0.0f, BodyType bodyType = BodyType.Static, bool findNewContacts = true) =>
            Make?.Invoke(position, rotation, bodyType) ?? new Body { Position = position };
        public void Remove(Body body) => Gone?.Invoke(body);
    }
}
