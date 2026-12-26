// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Collections.Immutable;
using Abyssal.Compat;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>A text for the player, already in their language.</summary>
public class LocalizedString : IComparable
{
    public static readonly LocalizedString EmptyString = new("");

    private readonly string text;
    private readonly bool found;

    internal LocalizedString(string text, bool found = true) => (this.text, this.found) = (text, found);

    public string Value => text;
    public bool Loaded => found;
    public int Length => text.Length;

    /// <summary>Another text when this one is not among the texts of the game.</summary>
    public LocalizedString Fallback(LocalizedString fallback, bool useDefaultLanguageIfFound = true) =>
        found ? this : fallback;

    public LocalizedString Replace(string find, string replace) => new(text.Replace(find, replace), found);

    public static implicit operator LocalizedString(string? str) => new(str ?? "");
    public static implicit operator LocalizedString(char chr) => new(chr.ToString());
    public static LocalizedString operator +(LocalizedString left, LocalizedString right) => new(left.text + right.text);
    public static LocalizedString operator +(LocalizedString left, object right) => new(left.text + right);
    public static bool operator ==(LocalizedString? left, LocalizedString? right) => left?.text == right?.text;
    public static bool operator !=(LocalizedString? left, LocalizedString? right) => !(left == right);

    public override bool Equals(object? obj) => obj is LocalizedString other && other.text == text;
    public override int GetHashCode() => text.GetHashCode();
    public int CompareTo(object? obj) => string.CompareOrdinal(text, obj?.ToString());
    public override string ToString() => text;
}

/// <summary>A text with colours in it (<c>‖color:255,0,0‖red‖end‖</c>).</summary>
public class RichString
{
    private readonly LocalizedString text;

    private RichString(LocalizedString text) => this.text = text;

    public static RichString Rich(LocalizedString str, Func<string, string>? postProcess = null) =>
        new(postProcess is null ? str : new(postProcess(str.Value)));
    public static RichString ColorizeText(LocalizedString str, Color color) =>
        new($"‖color:{color.R},{color.G},{color.B},{color.A}‖{str.Value}‖end‖");

    public static implicit operator RichString(string? str) => new(str ?? "");
    public static implicit operator RichString(LocalizedString? str) => new(str ?? LocalizedString.EmptyString);
    public static implicit operator LocalizedString(RichString? str) => str?.text ?? LocalizedString.EmptyString;

    public override string ToString() => text.Value;
}

public static class LocalizedStringExtensions
{
    public static bool IsNullOrEmpty(this LocalizedString? s) => string.IsNullOrEmpty(s?.Value);
}

public static class StringExtensions
{
    public static bool IsNullOrWhiteSpace(this LocalizedString? s) => string.IsNullOrWhiteSpace(s?.Value);
}

public readonly record struct LanguageIdentifier(Identifier Value)
{
    public override string ToString() => Value.Value;
}

public class TextPack
{
    public readonly record struct Text(string String, bool IsUnspecifiedVariant = false, TextPack? TextPack = null);

    public readonly LanguageIdentifier Language;
    public ImmutableDictionary<Identifier, ImmutableArray<Text>> Texts { get; }

    internal TextPack(LanguageIdentifier language, ImmutableDictionary<Identifier, ImmutableArray<Text>> texts) =>
        (Language, Texts) = (language, texts);
}

public static class TextManager
{
    public static readonly LanguageIdentifier DefaultLanguage = new("English".ToIdentifier());
    /// <summary>Left empty: the texts themselves stay with the game, which <see cref="Get(Identifier)"/> asks.</summary>
    public static readonly ConcurrentDictionary<LanguageIdentifier, ImmutableList<TextPack>> TextPacks = new();

    public static LocalizedString Get(Identifier tag) =>
        World.Ask("text", tag.Value) is string text ? new(text) : new(tag.Value, false);
    public static LocalizedString Get(string tag) => Get(tag.ToIdentifier());
    public static bool ContainsTag(string tag) => World.Ask("text", tag) is string;
}
