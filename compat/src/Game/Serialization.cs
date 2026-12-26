// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Reflection;
using System.Xml.Linq;
using Abyssal.Compat;
using Microsoft.Xna.Framework;

namespace Barotrauma;

/// <summary>Whether a property is written into submarines and saves.</summary>
public enum IsPropertySaveable
{
    Yes,
    No,
}

/// <summary>Marks a property that the content's elements can set.</summary>
[AttributeUsage(AttributeTargets.Property)]
public sealed class Serialize : Attribute
{
    public readonly object? DefaultValue;
    public readonly IsPropertySaveable IsSaveable;
    public readonly Identifier TranslationTextTag;
    public bool AlwaysUseInstanceValues;
    public string Description;

    public Serialize(
        object? defaultValue, IsPropertySaveable isSaveable, string description = "", string translationTextTag = "",
        bool alwaysUseInstanceValues = false)
    {
        (DefaultValue, IsSaveable, Description) = (defaultValue, isSaveable, description);
        TranslationTextTag = translationTextTag.ToIdentifier();
        AlwaysUseInstanceValues = alwaysUseInstanceValues;
    }
}

/// <summary>A property that can be changed in the submarine editor.</summary>
[AttributeUsage(AttributeTargets.Property)]
public class Editable : Attribute
{
    public int MaxLength;
    public int DecimalCount = 1;
    public int MinValueInt = int.MinValue, MaxValueInt = int.MaxValue;
    public float MinValueFloat = float.MinValue, MaxValueFloat = float.MaxValue;
    public float ValueStep;
    public bool ReadOnly;
    public bool TransferToSwappedItem;

    public Editable(int maxLength = int.MaxValue) => MaxLength = maxLength;
    public Editable(int minValue, int maxValue) => (MinValueInt, MaxValueInt) = (minValue, maxValue);
    public Editable(float minValue, float maxValue, int decimals = 1) =>
        (MinValueFloat, MaxValueFloat, DecimalCount) = (minValue, maxValue, decimals);
}

/// <summary>A property that can be changed in a round too.</summary>
[AttributeUsage(AttributeTargets.Property)]
public sealed class InGameEditable : Editable
{
    public InGameEditable() { }
}

/// <summary>A property that the content's elements can set, of one class.</summary>
public sealed class SerializableProperty
{
    private static readonly Dictionary<Type, Dictionary<Identifier, SerializableProperty>> known = new();

    public readonly string Name;
    public readonly Type PropertyType;
    public readonly PropertyInfo PropertyInfo;
    public readonly Attribute[] Attributes;

    private SerializableProperty(PropertyInfo property)
    {
        (Name, PropertyType, PropertyInfo) = (property.Name, property.PropertyType, property);
        Attributes = property.GetCustomAttributes().ToArray();
    }

    public T? GetAttribute<T>() where T : Attribute => Attributes.OfType<T>().FirstOrDefault();
    public object? GetValue(object parentObject) => PropertyInfo.GetValue(parentObject);

    /// <summary>All properties of an object that have a <see cref="Serialize"/>, by their names in any case.</summary>
    public static Dictionary<Identifier, SerializableProperty> GetProperties(object of)
    {
        var type = of.GetType();
        if (!known.TryGetValue(type, out var found))
        {
            const BindingFlags every = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance;
            found = new();
            foreach (var property in type.GetProperties(every))
            {
                if (property.GetCustomAttribute<Serialize>() is null) { continue; }
                // A private setter belongs to the class that declares it.
                var own = property.DeclaringType?.GetProperty(property.Name, every) ?? property;
                found[property.Name.ToIdentifier()] = new(own);
            }
            known[type] = found;
        }
        return found;
    }

    /// <summary>A mod has gone: its classes may come again changed.</summary>
    internal static void Forget() => known.Clear();

    /// <summary>Sets the value a text means; <c>false</c>: it means none of this type.</summary>
    public bool TrySetValue(object parentObject, string? value)
    {
        if (value is null || !TryRead(value, PropertyType, out var read)) { return false; }
        return Set(parentObject, read);
    }

    public bool TrySetValue(object parentObject, object? value)
    {
        if (value is string text) { return TrySetValue(parentObject, text); }
        if (value is null) { return !PropertyType.IsValueType && Set(parentObject, null); }
        if (PropertyType.IsInstanceOfType(value)) { return Set(parentObject, value); }
        return value is IConvertible && PropertyType.IsPrimitive
            && Set(parentObject, System.Convert.ChangeType(value, PropertyType, CultureInfo.InvariantCulture));
    }

    private bool Set(object of, object? value)
    {
        if (!PropertyInfo.CanWrite) { return false; }
        PropertyInfo.SetValue(of, value);
        return true;
    }

    /// <summary>Default values first, then what the element says.</summary>
    public static Dictionary<Identifier, SerializableProperty> DeserializeProperties(object of, XElement? element = null)
    {
        var all = GetProperties(of);
        foreach (var property in all.Values) { property.TrySetValue(of, property.GetAttribute<Serialize>()!.DefaultValue); }
        Read(of, all, element);
        return all;
    }

    internal static void Read(object of, Dictionary<Identifier, SerializableProperty> all, XElement? element)
    {
        foreach (var attribute in element?.Attributes() ?? [])
        {
            if (all.TryGetValue(attribute.Name.LocalName.ToIdentifier(), out var property)
                && !property.TrySetValue(of, attribute.Value))
            {
                Sim.Ask("log", $"\"{attribute.Value}\" is no value for {property.Name} of {element!.Name}", true);
            }
        }
    }

    /// <summary>Writes the values that are kept.</summary>
    public static void SerializeProperties(object of, XElement element)
    {
        foreach (var property in GetProperties(of).Values)
        {
            if (property.GetAttribute<Serialize>()!.IsSaveable != IsPropertySaveable.Yes) { continue; }
            if (property.GetValue(of) is { } value && Text(value) is { } text) { element.SetAttributeValue(property.Name, text); }
        }
    }

    private static string? Text(object value) => value switch
    {
        string or bool or Enum or Identifier or LocalizedString => value.ToString(),
        float number => number.ToString("G", CultureInfo.InvariantCulture),
        IFormattable number when value.GetType().IsPrimitive => number.ToString(null, CultureInfo.InvariantCulture),
        Point p => string.Create(CultureInfo.InvariantCulture, $"{p.X},{p.Y}"),
        Vector2 v => string.Create(CultureInfo.InvariantCulture, $"{v.X},{v.Y}"),
        Vector3 v => string.Create(CultureInfo.InvariantCulture, $"{v.X},{v.Y},{v.Z}"),
        Vector4 v => string.Create(CultureInfo.InvariantCulture, $"{v.X},{v.Y},{v.Z},{v.W}"),
        Rectangle r => string.Create(CultureInfo.InvariantCulture, $"{r.X},{r.Y},{r.Width},{r.Height}"),
        Color c => $"{c.R},{c.G},{c.B},{c.A}",
        string[] all => string.Join(';', all),
        Identifier[] all => string.Join(';', all.Select(i => i.Value)),
        _ => null,
    };

    /// <summary>The value of a type that a text means.</summary>
    internal static bool TryRead(string text, Type type, out object? value)
    {
        value = null;
        var trimmed = text.Trim();
        if (type == typeof(string)) { value = text; }
        else if (type == typeof(Identifier)) { value = text.ToIdentifier(); }
        else if (type == typeof(LocalizedString)) { value = (LocalizedString)text; }
        else if (type == typeof(bool)) { value = trimmed.Equals("true", StringComparison.OrdinalIgnoreCase); }
        else if (type.IsEnum) { return Enum.TryParse(type, trimmed, true, out value); }
        else if (type == typeof(string[])) { value = text.Split(';', ','); }
        else if (type == typeof(Identifier[])) { value = text.Split(';', ',').ToIdentifiers().ToArray(); }
        else if (type.IsPrimitive)
        {
            if (!double.TryParse(trimmed, NumberStyles.Float, CultureInfo.InvariantCulture, out var number)) { return false; }
            try { value = System.Convert.ChangeType(number, type, CultureInfo.InvariantCulture); }
            catch (OverflowException) { return false; }
        }
        else
        {
            var parts = new List<float>();
            foreach (var part in trimmed.Split(','))
            {
                if (!float.TryParse(part.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out var number)) { return false; }
                parts.Add(number);
            }
            float At(int i, float missing = 0.0f) => i < parts.Count ? parts[i] : missing;
            if (type == typeof(Vector2)) { value = new Vector2(At(0), At(1)); }
            else if (type == typeof(Point)) { value = new Point((int)At(0), (int)At(1)); }
            else if (type == typeof(Vector3)) { value = new Vector3(At(0), At(1), At(2)); }
            else if (type == typeof(Vector4)) { value = new Vector4(At(0), At(1), At(2), At(3)); }
            else if (type == typeof(Rectangle)) { value = new Rectangle((int)At(0), (int)At(1), (int)At(2), (int)At(3)); }
            else if (type == typeof(Color)) { value = new Color((byte)At(0), (byte)At(1), (byte)At(2), (byte)At(3, 255.0f)); }
        }
        return value is not null;
    }
}
