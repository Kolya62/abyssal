// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections;
using System.Collections.Generic;
using System.Linq;
using System.Xml.Linq;
using Abyssal.Compat;

namespace Barotrauma;

/// <summary>A pattern of the content other things are made of.</summary>
public abstract class Prefab
{
    public readonly Identifier Identifier;

    private protected Prefab(Identifier identifier) => Identifier = identifier;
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
        Name = World.Text(of[0]);
        Path = System.IO.Path.Combine(World.Text(of[1]), "filelist.xml");
        UgcId = of[2] is string number ? Option<ContentPackageId>.Some(new ContentPackageId.Workshop(number)) : Option.None;
        ModVersion = World.Text(of[3]);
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
