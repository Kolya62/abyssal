// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>Angles and directions. Up is negative on the screen and positive in the world: the caller knows which.</summary>
public static class MathUtils
{
    public static float VectorToAngle(Vector2 vector) => MathF.Atan2(vector.Y, vector.X);
    public static Vector2 RotatedUnitXRadians(float radians) => new(MathF.Cos(radians), MathF.Sin(radians));
    public static Vector2 RotatedUnitYRadians(float radians) => new(-MathF.Sin(radians), MathF.Cos(radians));
    public static float WrapAnglePi(float angle) => MathHelper.WrapAngle(angle);
    public static float WrapAngleTwoPi(float angle)
    {
        var wrapped = angle % MathHelper.TwoPi;
        return wrapped < 0.0f ? wrapped + MathHelper.TwoPi : wrapped;
    }
    public static float GetShortestAngle(float from, float to) => MathHelper.WrapAngle(to - from);
    /// <summary>Goes a part of the way to an angle, the shorter way round.</summary>
    public static float CurveAngle(float from, float to, float step) =>
        step <= 0.0f || from == to ? from : step >= 1.0f ? to : WrapAnglePi(from + GetShortestAngle(from, to) * step);
    public static Vector2 RotatePoint(Vector2 point, float radians)
    {
        var (sin, cos) = MathF.SinCos(radians);
        return new(point.X * cos - point.Y * sin, point.X * sin + point.Y * cos);
    }
    public static bool IsValid(float value) => float.IsFinite(value);
    public static bool IsValid(Vector2 vector) => float.IsFinite(vector.X) && float.IsFinite(vector.Y);
    public static bool NearlyEqual(float a, float b, float epsilon = 0.0001f) => MathF.Abs(a - b) <= epsilon;
}
