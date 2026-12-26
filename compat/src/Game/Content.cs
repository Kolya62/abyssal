// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using System.Xml.Linq;
using Abyssal.Compat;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>A pattern of the content other things are made of.</summary>
public abstract class Prefab
{
    public readonly Identifier Identifier;
    /// <summary>The file it is written in.</summary>
    public readonly ContentFile? ContentFile;

    private protected Prefab(Identifier identifier, ContentFile? file = null) => (Identifier, ContentFile) = (identifier, file);
}

/// <summary>A path as content writes it, and the file it leads to.</summary>
public sealed class ContentPath(string value, ContentPackage? package)
{
    public string Value { get; } = value;
    public string FullPath => System.IO.Path.GetFullPath(Value);
    public ContentPackage? ContentPackage { get; } = package;
    public bool IsNullOrEmpty() => string.IsNullOrEmpty(Value);
    public override string ToString() => Value;
}

public class ContentFile(ContentPackage package, ContentPath path)
{
    public readonly ContentPackage ContentPackage = package;
    public readonly ContentPath Path = path;
}

/// <summary>All prefabs of a kind, by their identifiers.</summary>
public class PrefabCollection<T> : IEnumerable<T> where T : Prefab
{
    private List<T> all = [];
    private Dictionary<Identifier, T> named = new();

    internal void Fill(List<T> prefabs)
    {
        all = prefabs;
        named = new();
        foreach (var prefab in prefabs) { named.TryAdd(prefab.Identifier, prefab); }
    }

    public T this[Identifier identifier] => named[identifier];
    public T this[string identifier] => named[identifier.ToIdentifier()];

    public bool ContainsKey(Identifier identifier) => named.ContainsKey(identifier);
    public bool ContainsKey(string identifier) => named.ContainsKey(identifier.ToIdentifier());
    public bool TryGet(Identifier identifier, out T? result) => named.TryGetValue(identifier, out result);
    public bool TryGet(string identifier, out T? result) => named.TryGetValue(identifier.ToIdentifier(), out result);
    public T? Find(Predicate<T> predicate) => all.Find(predicate);

    public IEnumerator<T> GetEnumerator() => all.GetEnumerator();
    IEnumerator IEnumerable.GetEnumerator() => GetEnumerator();
}

/// <summary>An element of a content file.</summary>
public class ContentXElement
{
    public readonly XElement Element;

    internal ContentXElement(XElement element) => Element = element;

    public XName Name => Element.Name;
    public IEnumerable<ContentXElement> Elements() => Element.Elements().Select(e => new ContentXElement(e));
    public string GetAttributeString(string key, string def) => Element.GetAttributeString(key, def);
    public Identifier GetAttributeIdentifier(string key, string def) => GetAttributeString(key, def).ToIdentifier();
    public bool GetAttributeBool(string key, bool def) => Read(key, def);
    public int GetAttributeInt(string key, int def) => Read(key, def);
    public float GetAttributeFloat(string key, float def) => Read(key, def);
    public Vector2 GetAttributeVector2(string key, in Vector2 def) => Read(key, def);
    public Point GetAttributePoint(string key, in Point def) => Read(key, def);
    public Color GetAttributeColor(string key, in Color def) => Read(key, def);
    public T GetAttributeEnum<T>(string key, in T def) where T : struct, Enum => Read(key, def);
    private T Read<T>(string key, T def) =>
        GetAttributeString(key, "") is { Length: > 0 } text && SerializableProperty.TryRead(text, typeof(T), out var value) ? (T)value! : def;

    public ContentXElement? GetChildElement(string name) =>
        Elements().FirstOrDefault(e => e.Name.LocalName.Equals(name, StringComparison.OrdinalIgnoreCase));

    public static implicit operator XElement?(ContentXElement? cxe) => cxe?.Element;
}

public static class XMLExtensions
{
    /// <summary>An attribute whose name is found whatever its case.</summary>
    public static string GetAttributeString(this XElement? element, string name, string defaultValue) =>
        element?.Attributes()
            .FirstOrDefault(a => a.Name.LocalName.Equals(name, StringComparison.OrdinalIgnoreCase))?.Value ?? defaultValue;
}

public abstract class ContentPackageId
{
    public abstract string StringRepresentation { get; }
    public override string ToString() => StringRepresentation;

    internal sealed class Workshop(string number) : ContentPackageId
    {
        public override string StringRepresentation => number;
        public override bool Equals(object? obj) => obj is Workshop other && other.StringRepresentation == number;
        public override int GetHashCode() => number.GetHashCode();
    }
}

public class ContentPackage
{
    public readonly Option<ContentPackageId> UgcId;
    public string Name { get; }
    /// <summary>The path of its file list.</summary>
    public string Path { get; }
    public string Dir => System.IO.Path.GetDirectoryName(Path) ?? "";
    public string ModVersion { get; }

    internal ContentPackage(object?[] of)
    {
        Name = Sim.Text(of[0]);
        Path = System.IO.Path.Combine(Sim.Text(of[1]), "filelist.xml");
        UgcId = of[2] is string number ? Option<ContentPackageId>.Some(new ContentPackageId.Workshop(number)) : Option.None;
        ModVersion = Sim.Text(of[3]);
    }
}

public static class ContentPackageManager
{
    public static class EnabledPackages
    {
        internal static List<ContentPackage> Packages = [];
        public static IEnumerable<ContentPackage> All => Packages;
        public static IEnumerable<ContentPackage> Regular => Packages.Skip(1);
    }
}
