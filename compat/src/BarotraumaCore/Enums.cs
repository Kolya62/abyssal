// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;

namespace Barotrauma
{
    /// <summary>Where something lies in what is around it. The values are part of the interface: they are built into mods.</summary>
    [Flags]
    public enum Alignment
    {
        CenterX = 1,
        Left = 2,
        Right = 4,
        CenterY = 8,
        Top = 16,
        Bottom = 32,
        TopLeft = Top | Left,
        TopCenter = Top | CenterX,
        TopRight = Top | Right,
        CenterLeft = CenterY | Left,
        Center = CenterY | CenterX,
        CenterRight = CenterY | Right,
        BottomLeft = Bottom | Left,
        BottomCenter = Bottom | CenterX,
        BottomRight = Bottom | Right,
        Any = Left | Right | Top | Bottom | Center,
    }
}

namespace Barotrauma.Networking
{
    /// <summary>Whether a message is sent again until it has come.</summary>
    public enum DeliveryMethod
    {
        Unreliable = 0,
        Reliable = 1,
    }
}
