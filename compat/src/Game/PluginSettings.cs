// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Reflection;
using System.Xml.Linq;
using Barotrauma.Networking;

namespace Barotrauma.Plugins;

#if CLIENT
public delegate void SettingOverrideUIDelegate(GUIFrame content);
#endif
public delegate bool SettingIsAllowedToSetDelegate(ISetting setting, Client? client);

public enum SettingSyncMode { NoSync, ClientPermissiveDesync, ServerAuthority }

/// <summary>A setting of a plugin (docs/specs/plugins.md §3.1).</summary>
public interface ISetting
{
    Identifier Identifier { get; }
    SettingSyncMode SyncMode { get; }
    SettingIsAllowedToSetDelegate IsAllowedToSet { get; }
    bool HasPendingChanges { get; }
    bool IsDirty { get; set; }
    bool ShowInUI { get; set; }
    void ResetToDefault();
    void Apply();
    void Revert();
    bool ShouldSave();
    void Load(XElement element);
    void Save(XElement element);
    void WriteMessage(IWriteMessage writeMessage);
    void ReadMessage(IReadMessage readMessage);
#if CLIENT
    void AddUI(GUIFrame content);
#endif
}

public interface ISettingsService : IPluginService
{
    ContentPackage ContentPackage { get; }
    string SaveFolder { get; }
#if CLIENT
    SettingOverrideUIDelegate? OverrideUI { get; set; }
#endif
    IEnumerable<ISetting> RegisteredSettings { get; }
    void RegisterSetting(ISetting setting);
    T? RetrieveSetting<T>(Identifier identifier) where T : ISetting;
    void Load();
    void Save();
}

/// <summary>What all settings have in common: a value, the one a player is about to choose, and what it is without either.</summary>
public abstract class BaseSetting<T> : ISetting where T : IEquatable<T>
{
    private T value;

    public BaseSetting(Identifier identifier, T defaultValue) =>
        (Identifier, DefaultValue, value, PendingValue) = (identifier, defaultValue, defaultValue, defaultValue);

    public Identifier Identifier { get; init; }
    public T DefaultValue { get; init; }
    public T PendingValue { get; protected set; }
    public T Value
    {
        get => value;
        set => PendingValue = this.value = value;
    }
    public SettingSyncMode SyncMode { get; set; }
    public SettingIsAllowedToSetDelegate IsAllowedToSet { get; set; } =
        (setting, client) => client is null || setting.SyncMode != SettingSyncMode.ServerAuthority;
    public bool IsDirty { get; set; }
    public bool ShowInUI { get; set; }
    public bool HasPendingChanges => !PendingValue.Equals(value);

    public virtual void ResetToDefault() => Value = DefaultValue;
    public virtual void Apply() => Set(PendingValue);
    public virtual void Revert() => PendingValue = value;
    public virtual void Set(T newValue)
    {
        if (newValue.Equals(value)) { return; }
        Value = newValue;
        IsDirty |= GameMain.NetworkMember is not null;
    }
    public bool ShouldSave() => !DefaultValue.Equals(value);

    public abstract void Load(XElement element);
    public abstract void Save(XElement element);
    public virtual void WriteMessage(IWriteMessage writeMessage) => throw new NotSupportedException($"the setting {Identifier} does not travel");
    public virtual void ReadMessage(IReadMessage readMessage) => throw new NotSupportedException($"the setting {Identifier} does not travel");

#if CLIENT
    protected GUIFrame? MainUI { get; set; }
    public void AddUI(GUIFrame content)
    {
        if (MainUI is null) { CreateUI(); }
        if (MainUI is { } own) { own.RectTransform.Parent = content.RectTransform; }
    }
    public virtual void CreateUI() { }
#endif

    /// <summary>A number or a word as settings files have it.</summary>
    private protected static void Write(XElement element, IFormattable value) =>
        element.SetAttributeValue("value", value.ToString(null, CultureInfo.InvariantCulture));
}

public abstract class NumberSetting<T> : BaseSetting<T> where T : struct, INumber<T>
{
    private protected NumberSetting(Identifier identifier, T defaultValue, LocalizedString label) : base(identifier, defaultValue) => Label = label;

    public T StepValue { get; set; } = T.One;
    public LocalizedString Label { get; set; }
    public LocalizedString? ToolTip { get; set; }

    public override void Load(XElement element)
    {
        if (T.TryParse(element.GetAttributeString("value", ""), CultureInfo.InvariantCulture, out var read)) { Value = read; }
    }
    public override void Save(XElement element) => Write(element, Value);
}

public class FloatSetting(Identifier identifier, float defaultValue, LocalizedString label) : NumberSetting<float>(identifier, defaultValue, label)
{
    public Microsoft.Xna.Framework.Vector2 Range { get; set; } = new(0.0f, 1.0f);
    public Func<float, string> LabelFunc { get; set; } = x => MathF.Round(x, 2).ToString(CultureInfo.InvariantCulture);
    public bool UseSlider { get; set; }
    public override void WriteMessage(IWriteMessage writeMessage) => writeMessage.WriteSingle(Value);
    public override void ReadMessage(IReadMessage readMessage) => Value = readMessage.ReadSingle();
}

public class IntSetting(Identifier identifier, int defaultValue, LocalizedString label) : NumberSetting<int>(identifier, defaultValue, label)
{
    public Microsoft.Xna.Framework.Point Range { get; set; } = new(int.MinValue, int.MaxValue);
    public override void WriteMessage(IWriteMessage writeMessage) => writeMessage.WriteInt32(Value);
    public override void ReadMessage(IReadMessage readMessage) => Value = readMessage.ReadInt32();
}

public class BooleanSetting(Identifier identifier, bool defaultValue, LocalizedString label) : BaseSetting<bool>(identifier, defaultValue)
{
    public LocalizedString Label { get; set; } = label;
    public LocalizedString? ToolTip { get; set; }
    public override void Load(XElement element)
    {
        if (bool.TryParse(element.GetAttributeString("value", ""), out var read)) { Value = read; }
    }
    public override void Save(XElement element) => element.SetAttributeValue("value", Value);
    public override void WriteMessage(IWriteMessage writeMessage) => writeMessage.WriteBoolean(Value);
    public override void ReadMessage(IReadMessage readMessage) => Value = readMessage.ReadBoolean();
}

public class StringSetting(Identifier identifier, string defaultValue, LocalizedString label) : BaseSetting<string>(identifier, defaultValue)
{
    public LocalizedString Label { get; set; } = label;
    public LocalizedString? ToolTip { get; set; }
    public int MaxSize { get; set; } = 128;
    public override void Load(XElement element) => Value = element.GetAttributeString("value", DefaultValue);
    public override void Save(XElement element) => element.SetAttributeValue("value", Value);
    public override void WriteMessage(IWriteMessage writeMessage) => writeMessage.WriteString(Value);
    public override void ReadMessage(IReadMessage readMessage) => Value = readMessage.ReadString();
}

/// <summary>Settings that lie in a file of the plugin's own.</summary>
internal sealed class PluginSettings(ContentPackage package) : ISettingsService
{
    private readonly List<ISetting> all = [];
    private readonly string name = string.Concat(package.Name.Select(c => Path.GetInvalidFileNameChars().Contains(c) || c is '/' or '\\' or ':' ? '_' : c));

    public ContentPackage ContentPackage => package;
    public string SaveFolder => Directory.CreateDirectory(Path.Combine(SaveUtil.DefaultSaveFolder, "ModData", name)).FullName;
    private string File => Path.Combine(SaveFolder, $"{name}Settings.xml");
#if CLIENT
    public SettingOverrideUIDelegate? OverrideUI { get; set; }
#endif
    public IEnumerable<ISetting> RegisteredSettings => all;

    public void RegisterSetting(ISetting setting)
    {
        if (all.Exists(s => s.Identifier == setting.Identifier)) { throw new ArgumentException($"there is a setting {setting.Identifier} already"); }
        all.Add(setting);
    }

    public T? RetrieveSetting<T>(Identifier identifier) where T : ISetting => all.Find(s => s.Identifier == identifier) switch
    {
        null => default,
        T found => found,
        _ => throw new ArgumentException($"the setting {identifier} is of another kind"),
    };

    public void Load()
    {
        foreach (var setting in all) { setting.ResetToDefault(); }
        if (!System.IO.File.Exists(File) || XDocument.Load(File).Root is not { } root) { return; }
        foreach (var element in root.Elements())
        {
            all.Find(s => s.Identifier == element.GetAttributeString("identifier", "").ToIdentifier())?.Load(element);
        }
    }

    public void Save()
    {
        XElement root = new("Settings");
        foreach (var setting in all.Where(s => s.ShouldSave()))
        {
            XElement element = new("Setting", new XAttribute("identifier", setting.Identifier.Value));
            setting.Save(element);
            root.Add(element);
        }
        new XDocument(root).Save(File);
    }
}

/// <summary>Values a plugin hangs on objects of the game (docs/specs/plugins.md §5).</summary>
public static class ExtraFieldExtensions
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static ExtraFields GetExtraFields(this object obj) => GetExtraFields(obj, Assembly.GetCallingAssembly());
    public static ExtraFields GetExtraFields(object obj, Assembly callingAssembly)
    {
        ArgumentNullException.ThrowIfNull(obj);
        var plugin = Plugin.Of(callingAssembly) ?? throw new InvalidOperationException("only plugins have extra fields");
        return plugin.Extra.GetOrCreateValue(obj);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    public static T? GetExtraField<T>(this object obj, string key) => GetExtraFields(obj, Assembly.GetCallingAssembly()).Get<T>(key);
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static bool TryGetExtraField<T>(this object obj, string key, out T? value) =>
        GetExtraFields(obj, Assembly.GetCallingAssembly()).TryGet(key, out value);
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static T GetOrAddExtraField<T>(this object obj, string key, T defaultValue)
    {
        var fields = GetExtraFields(obj, Assembly.GetCallingAssembly());
        if (!fields.TryGet<T>(key, out var found)) { fields.Set(key, found = defaultValue); }
        return found!;
    }
    [MethodImpl(MethodImplOptions.NoInlining)]
    public static void SetExtraField<T>(this object obj, string key, T value) =>
        GetExtraFields(obj, Assembly.GetCallingAssembly()).Set(key, value);
}

public sealed class ExtraFields
{
    private readonly Dictionary<string, object?> all = new();

    public void Set<T>(string key, T value) => all[key] = value;
    public bool TryGet<T>(string key, out T? value)
    {
        var there = all.TryGetValue(key, out var found) && found is T;
        value = there ? (T)found! : default;
        return there;
    }
    public T? Get<T>(string key) => !all.TryGetValue(key, out var found) || found is null ? default
        : found is T value ? value
        : throw new InvalidCastException($"the field {key} is a {found.GetType()}, not a {typeof(T)}");
}
