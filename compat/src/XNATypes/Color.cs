// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;

namespace Microsoft.Xna.Framework;

/// <summary>Red, green, blue and how opaque it is, each from 0 to 255.</summary>
public partial struct Color : IEquatable<Color>
{
    public byte R { readonly get; set; }
    public byte G { readonly get; set; }
    public byte B { readonly get; set; }
    public byte A { readonly get; set; }

    public Color(int r, int g, int b, int a) => (R, G, B, A) = (Byte(r), Byte(g), Byte(b), Byte(a));
    public Color(int r, int g, int b) : this(r, g, b, 255) { }
    public Color(float r, float g, float b, float a) :
        this((int)(r * 255), (int)(g * 255), (int)(b * 255), (int)(a * 255)) { }
    public Color(float r, float g, float b) : this(r, g, b, 1.0f) { }

    // The named colours are those of the web standards.
    public static Color Transparent => default;
    public static Color Black => new(0, 0, 0);
    public static Color Gray => new(128, 128, 128);
    public static Color Green => new(0, 128, 0);
    public static Color Orange => new(255, 165, 0);
    public static Color Red => new(255, 0, 0);
    public static Color SkyBlue => new(135, 206, 235);
    public static Color White => new(255, 255, 255);
    public static Color Yellow => new(255, 255, 0);

    /// <summary>All four parts times a number.</summary>
    public static Color operator *(Color c, float by) =>
        new((int)(c.R * by), (int)(c.G * by), (int)(c.B * by), (int)(c.A * by));

    public static Color Lerp(Color a, Color b, float amount)
    {
        amount = Math.Clamp(amount, 0.0f, 1.0f);
        int Part(byte from, byte to) => (int)(from + (to - from) * amount);
        return new(Part(a.R, b.R), Part(a.G, b.G), Part(a.B, b.B), Part(a.A, b.A));
    }

    private static byte Byte(int value) => (byte)Math.Clamp(value, 0, 255);

    public static bool operator ==(Color a, Color b) => a.Equals(b);
    public static bool operator !=(Color a, Color b) => !a.Equals(b);
    public readonly bool Equals(Color other) => (R, G, B, A) == (other.R, other.G, other.B, other.A);
    public override readonly bool Equals(object? obj) => obj is Color other && Equals(other);
    public override readonly int GetHashCode() => R | G << 8 | B << 16 | A << 24;
    public override readonly string ToString() => $"{{R:{R} G:{G} B:{B} A:{A}}}";
}
