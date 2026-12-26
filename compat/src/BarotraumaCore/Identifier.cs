// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;

namespace Barotrauma;

/// <summary>A name of the content, for which upper and lower case are the same.</summary>
public readonly struct Identifier : IComparable, IEquatable<Identifier>
{
    private const StringComparison Same = StringComparison.OrdinalIgnoreCase;

    public static readonly Identifier Empty = default;

    private readonly string? text;

    public Identifier(string? str) => text = str;

    /// <summary>As it was written; never null.</summary>
    public string Value => text ?? "";
    public bool IsEmpty => Value.Length == 0;

    public Identifier IfEmpty(in Identifier id) => IsEmpty ? id : this;
    public Identifier Replace(in Identifier subStr, in Identifier newStr) => Replace(subStr.Value, newStr.Value);
    public Identifier Replace(string subStr, string newStr) => new(Value.Replace(subStr, newStr, Same));
    public Identifier Remove(Identifier subStr) => Remove(subStr.Value);
    public Identifier Remove(string subStr) => Replace(subStr, "");
    public bool StartsWith(string str) => Value.StartsWith(str, Same);
    public bool StartsWith(Identifier id) => StartsWith(id.Value);
    public bool EndsWith(string str) => Value.EndsWith(str, Same);
    public bool EndsWith(Identifier id) => EndsWith(id.Value);
    public bool Contains(string str) => Value.Contains(str, Same);
    public bool Contains(in Identifier id) => Contains(id.Value);

    public bool Equals(Identifier other) => string.Equals(Value, other.Value, Same);
    public override bool Equals(object? obj) => obj switch
    {
        Identifier other => Equals(other),
        string other => string.Equals(Value, other, Same),
        _ => false,
    };
    public override int GetHashCode() => StringComparer.OrdinalIgnoreCase.GetHashCode(Value);
    public int CompareTo(object? obj) => string.Compare(Value, obj?.ToString(), Same);
    public override string ToString() => Value;

    public static bool operator ==(in Identifier a, in Identifier b) => a.Equals(b);
    public static bool operator !=(in Identifier a, in Identifier b) => !a.Equals(b);
    public static bool operator ==(in Identifier a, string? b) => string.Equals(a.Value, b ?? "", Same);
    public static bool operator !=(in Identifier a, string? b) => !(a == b);
    public static bool operator ==(string? a, in Identifier b) => b == a;
    public static bool operator !=(string? a, in Identifier b) => !(b == a);
}

public static class IdentifierExtensions
{
    public static Identifier ToIdentifier(this string? s) => new(s);
    public static Identifier ToIdentifier<T>(this T t) where T : notnull => new(t.ToString());
    public static IEnumerable<Identifier> ToIdentifiers(this IEnumerable<string> strings) =>
        strings.Select(s => new Identifier(s));
    public static Identifier[] ToIdentifiers(this string[] strings) =>
        Array.ConvertAll(strings, s => new Identifier(s));
}
