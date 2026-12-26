// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using Microsoft.Xna.Framework;

namespace FarseerPhysics.Dynamics;

/// <summary>A body of the simulation, as far as mods look at it: whose it is.</summary>
public class Body
{
    public object? UserData;

    public Vector2 Position { get; init; }

    /// <summary>A point of the body in the world. Bodies here say only where their middle is.</summary>
    public Vector2 GetWorldPoint(Vector2 localPoint) => Position + localPoint;
}

/// <summary>A shape of a body.</summary>
public class Fixture
{
    public object? UserData;

    public Body? Body { get; init; }
}
