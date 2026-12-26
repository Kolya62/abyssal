// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// Points, vectors and rectangles under the names mods know them by. The y axis of a rectangle points down
// here, as on the screen.

using System;
using System.Globalization;

namespace Microsoft.Xna.Framework;

/// <summary>A place in whole numbers.</summary>
public struct Point : IEquatable<Point>
{
    public int X;
    public int Y;

    public Point(int x, int y) => (X, Y) = (x, y);
    public Point(int value) : this(value, value) { }

    public static Point Zero => default;

    public static Point operator +(Point a, Point b) => new(a.X + b.X, a.Y + b.Y);
    public static Point operator -(Point a, Point b) => new(a.X - b.X, a.Y - b.Y);
    public static Point operator *(Point a, Point b) => new(a.X * b.X, a.Y * b.Y);
    public static Point operator /(Point a, Point b) => new(a.X / b.X, a.Y / b.Y);
    public static bool operator ==(Point a, Point b) => a.Equals(b);
    public static bool operator !=(Point a, Point b) => !a.Equals(b);

    public readonly bool Equals(Point other) => X == other.X && Y == other.Y;
    public override readonly bool Equals(object? obj) => obj is Point other && Equals(other);
    public override readonly int GetHashCode() => HashCode.Combine(X, Y);
    public override readonly string ToString() => $"{{X:{X} Y:{Y}}}";
    public readonly Vector2 ToVector2() => new(X, Y);
}

/// <summary>A place or a direction.</summary>
public struct Vector2 : IEquatable<Vector2>
{
    public float X;
    public float Y;

    public Vector2(float x, float y) => (X, Y) = (x, y);
    public Vector2(float value) : this(value, value) { }

    public static Vector2 Zero => default;
    public static Vector2 One => new(1, 1);
    public static Vector2 UnitX => new(1, 0);
    public static Vector2 UnitY => new(0, 1);

    public static implicit operator Vector2((float X, float Y) pair) => new(pair.X, pair.Y);

    public static Vector2 operator +(Vector2 a, Vector2 b) => new(a.X + b.X, a.Y + b.Y);
    public static Vector2 operator -(Vector2 a, Vector2 b) => new(a.X - b.X, a.Y - b.Y);
    public static Vector2 operator -(Vector2 a) => new(-a.X, -a.Y);
    public static Vector2 operator *(Vector2 a, Vector2 b) => new(a.X * b.X, a.Y * b.Y);
    public static Vector2 operator *(Vector2 a, float by) => new(a.X * by, a.Y * by);
    public static Vector2 operator *(float by, Vector2 a) => a * by;
    public static Vector2 operator /(Vector2 a, Vector2 b) => new(a.X / b.X, a.Y / b.Y);
    public static Vector2 operator /(Vector2 a, float by) => new(a.X / by, a.Y / by);
    public static bool operator ==(Vector2 a, Vector2 b) => a.Equals(b);
    public static bool operator !=(Vector2 a, Vector2 b) => !a.Equals(b);

    public static Vector2 Transform(Vector2 a, Matrix by) =>
        new(a.X * by.M11 + a.Y * by.M21 + by.M41, a.X * by.M12 + a.Y * by.M22 + by.M42);
    public readonly float LengthSquared() => X * X + Y * Y;
    public readonly float Length() => MathF.Sqrt(LengthSquared());

    /// <summary>Makes it one long. One without a length has no direction either: it becomes NaN, as mods check for.</summary>
    public void Normalize() => this = Normalize(this);

    public static Vector2 Normalize(Vector2 a) => a * (1.0f / a.Length());
    public static float Dot(Vector2 a, Vector2 b) => a.X * b.X + a.Y * b.Y;
    public static float DistanceSquared(Vector2 a, Vector2 b) => (a - b).LengthSquared();
    public static float Distance(Vector2 a, Vector2 b) => (a - b).Length();
    public static Vector2 Lerp(Vector2 a, Vector2 b, float amount) => a + (b - a) * amount;
    public static Vector2 Min(Vector2 a, Vector2 b) => new(MathF.Min(a.X, b.X), MathF.Min(a.Y, b.Y));
    public static Vector2 Max(Vector2 a, Vector2 b) => new(MathF.Max(a.X, b.X), MathF.Max(a.Y, b.Y));

    public readonly Point ToPoint() => new((int)X, (int)Y);
    public readonly bool Equals(Vector2 other) => X == other.X && Y == other.Y;
    public override readonly bool Equals(object? obj) => obj is Vector2 other && Equals(other);
    public override readonly int GetHashCode() => HashCode.Combine(X, Y);
    public override readonly string ToString() =>
        string.Create(CultureInfo.InvariantCulture, $"{{X:{X} Y:{Y}}}");
}

public struct Vector3 : IEquatable<Vector3>
{
    public float X, Y, Z;

    public Vector3(float x, float y, float z) => (X, Y, Z) = (x, y, z);
    public Vector3(float value) : this(value, value, value) { }
    public Vector3(Vector2 value, float z) : this(value.X, value.Y, z) { }

    public static Vector3 Zero => default;
    public static Vector3 One => new(1.0f);

    public static Vector3 operator +(Vector3 a, Vector3 b) => new(a.X + b.X, a.Y + b.Y, a.Z + b.Z);
    public static Vector3 operator -(Vector3 a, Vector3 b) => new(a.X - b.X, a.Y - b.Y, a.Z - b.Z);
    public static Vector3 operator *(Vector3 a, float b) => new(a.X * b, a.Y * b, a.Z * b);
    public static bool operator ==(Vector3 a, Vector3 b) => a.Equals(b);
    public static bool operator !=(Vector3 a, Vector3 b) => !a.Equals(b);

    public bool Equals(Vector3 other) => (X, Y, Z) == (other.X, other.Y, other.Z);
    public override bool Equals(object? obj) => obj is Vector3 other && Equals(other);
    public override int GetHashCode() => HashCode.Combine(X, Y, Z);
}

/// <summary>Four numbers: the borders around something, for example.</summary>
public struct Vector4 : IEquatable<Vector4>
{
    public float X;
    public float Y;
    public float Z;
    public float W;

    public Vector4(float x, float y, float z, float w) => (X, Y, Z, W) = (x, y, z, w);

    public static Vector4 Zero => default;
    public static bool operator ==(Vector4 a, Vector4 b) => a.Equals(b);
    public static bool operator !=(Vector4 a, Vector4 b) => !a.Equals(b);

    public readonly bool Equals(Vector4 other) => X == other.X && Y == other.Y && Z == other.Z && W == other.W;
    public override readonly bool Equals(object? obj) => obj is Vector4 other && Equals(other);
    public override readonly int GetHashCode() => HashCode.Combine(X, Y, Z, W);
    public override readonly string ToString() =>
        string.Create(CultureInfo.InvariantCulture, $"{{X:{X} Y:{Y} Z:{Z} W:{W}}}");
}

/// <summary>A rectangle in whole numbers.</summary>
public struct Rectangle : IEquatable<Rectangle>
{
    public int X;
    public int Y;
    public int Width;
    public int Height;

    public Rectangle(int x, int y, int width, int height) => (X, Y, Width, Height) = (x, y, width, height);
    public Rectangle(Point location, Point size) : this(location.X, location.Y, size.X, size.Y) { }

    public static Rectangle Empty => default;

    public readonly int Left => X;
    public readonly int Top => Y;
    public readonly int Right => X + Width;
    public readonly int Bottom => Y + Height;
    public readonly Point Center => new(X + Width / 2, Y + Height / 2);

    public Point Location
    {
        readonly get => new(X, Y);
        set => (X, Y) = (value.X, value.Y);
    }

    public Point Size
    {
        readonly get => new(Width, Height);
        set => (Width, Height) = (value.X, value.Y);
    }

    public readonly bool Contains(Point p) => p.X >= Left && p.X < Right && p.Y >= Top && p.Y < Bottom;
    public readonly bool Contains(Vector2 p) => p.X >= Left && p.X < Right && p.Y >= Top && p.Y < Bottom;
    public readonly bool Intersects(Rectangle o) =>
        o.Left < Right && Left < o.Right && o.Top < Bottom && Top < o.Bottom;

    public static bool operator ==(Rectangle a, Rectangle b) => a.Equals(b);
    public static bool operator !=(Rectangle a, Rectangle b) => !a.Equals(b);

    public readonly bool Equals(Rectangle other) => Location == other.Location && Size == other.Size;
    public override readonly bool Equals(object? obj) => obj is Rectangle other && Equals(other);
    public override readonly int GetHashCode() => HashCode.Combine(X, Y, Width, Height);
    public override readonly string ToString() => $"{{X:{X} Y:{Y} Width:{Width} Height:{Height}}}";
}

/// <summary>A change of coordinates. Mods only pass it on.</summary>
public struct Matrix
{
    // Only what turns and moves in the plane; the rest is that of the identity.
    public float M11, M12, M21, M22, M41, M42;

    public static Matrix Identity => new() { M11 = 1.0f, M22 = 1.0f };
    public static Matrix CreateTranslation(float x, float y, float z) => Identity with { M41 = x, M42 = y };
    public static Matrix CreateTranslation(Vector3 position) => CreateTranslation(position.X, position.Y, position.Z);
    public static Matrix CreateScale(float scale) => new() { M11 = scale, M22 = scale };
    public static Matrix CreateRotationZ(float radians)
    {
        var (sin, cos) = MathF.SinCos(radians);
        return new() { M11 = cos, M12 = sin, M21 = -sin, M22 = cos };
    }

    public static Matrix operator *(Matrix a, Matrix b) => new()
    {
        M11 = a.M11 * b.M11 + a.M12 * b.M21, M12 = a.M11 * b.M12 + a.M12 * b.M22,
        M21 = a.M21 * b.M11 + a.M22 * b.M21, M22 = a.M21 * b.M12 + a.M22 * b.M22,
        M41 = a.M41 * b.M11 + a.M42 * b.M21 + b.M41, M42 = a.M41 * b.M12 + a.M42 * b.M22 + b.M42,
    };
}
