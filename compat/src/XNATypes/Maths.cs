// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;

namespace Microsoft.Xna.Framework;

public static class MathHelper
{
    public const float Pi = MathF.PI, TwoPi = MathF.PI * 2.0f, PiOver2 = MathF.PI / 2.0f, PiOver4 = MathF.PI / 4.0f, E = MathF.E;

    public static float Clamp(float value, float min, float max) => value > max ? max : value < min ? min : value;
    public static int Clamp(int value, int min, int max) => value > max ? max : value < min ? min : value;
    public static float Lerp(float value1, float value2, float amount) => value1 + (value2 - value1) * amount;
    public static float Min(float value1, float value2) => value1 < value2 ? value1 : value2;
    public static int Min(int value1, int value2) => value1 < value2 ? value1 : value2;
    public static float Max(float value1, float value2) => value1 > value2 ? value1 : value2;
    public static int Max(int value1, int value2) => value1 > value2 ? value1 : value2;
    public static float Distance(float value1, float value2) => MathF.Abs(value1 - value2);
    public static float ToDegrees(float radians) => (float)(radians * (180.0 / Math.PI));
    public static float ToRadians(float degrees) => (float)(degrees * (Math.PI / 180.0));
    public static float SmoothStep(float value1, float value2, float amount)
    {
        var t = Clamp(amount, 0.0f, 1.0f);
        return Lerp(value1, value2, t * t * (3.0f - 2.0f * t));
    }
    public static float WrapAngle(float angle)
    {
        var wrapped = (float)Math.IEEERemainder(angle, TwoPi);
        return wrapped <= -Pi ? wrapped + TwoPi : wrapped > Pi ? wrapped - TwoPi : wrapped;
    }
}

public struct RectangleF : IEquatable<RectangleF>
{
    public float X, Y, Width, Height;

    public RectangleF(float x, float y, float width, float height) => (X, Y, Width, Height) = (x, y, width, height);
    public RectangleF(Vector2 location, Vector2 size) : this(location.X, location.Y, size.X, size.Y) { }

    public readonly float Left => X;
    public readonly float Right => X + Width;
    public readonly float Top => Y;
    public readonly float Bottom => Y + Height;
    public readonly Vector2 Center => new(X + Width / 2.0f, Y + Height / 2.0f);
    public readonly Vector2 Location => new(X, Y);
    public readonly Vector2 Size => new(Width, Height);

    public readonly bool Contains(Vector2 value) => X <= value.X && value.X < Right && Y <= value.Y && value.Y < Bottom;
    public readonly bool Contains(float x, float y) => Contains(new Vector2(x, y));
    public readonly bool Intersects(RectangleF b) => b.Left < Right && Left < b.Right && b.Top < Bottom && Top < b.Bottom;

    public static implicit operator RectangleF(Rectangle r) => new(r.X, r.Y, r.Width, r.Height);

    public readonly bool Equals(RectangleF other) => (X, Y, Width, Height) == (other.X, other.Y, other.Width, other.Height);
    public override readonly bool Equals(object? obj) => obj is RectangleF other && Equals(other);
    public override readonly int GetHashCode() => HashCode.Combine(X, Y, Width, Height);
}
