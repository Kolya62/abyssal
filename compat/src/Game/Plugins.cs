// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Xml.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Barotrauma.Items.Components;
using HarmonyLib;
using Microsoft.Xna.Framework;

namespace Barotrauma
{
    /// <summary>What was called differently when it was saved. Nothing is here: things keep their numbers.</summary>
    public class IdRemap
    {
        public static readonly IdRemap DiscardId = new();
        public ushort GetOffsetId(int id) => (ushort)id;
    }

    [Flags]
    public enum CommandFlags
    {
        None = 0,
        DoNotRelayToServer = 1,
        Cheat = 2,
        IsClientSide = 4,
    }
}

namespace Barotrauma
{
    // The moments of a round. Those of the campaign, its map and the shops have no place that calls them yet.
    public delegate void PluginOnPreUpdateDelegate(float deltaTime);
    public delegate void PluginOnPostUpdateDelegate(float deltaTime);
    public delegate void PluginRoundStartedDelegate(GameSession gameSession);
    public delegate void PluginRoundEndedDelegate(GameSession gameSession);
}

/// <summary>What the game offers to plugins (docs/specs/plugins.md §3).</summary>
namespace Barotrauma.Plugins
{
    /// <summary>The beginning of every plugin: one object is made of each class that is one.</summary>
    public interface IBarotraumaPlugin : IDisposable
    {
        void Init();
        void OnContentLoaded();
    }

    public interface IPluginService;

    public interface IItemComponentRegistrar : IPluginService
    {
        void RegisterItemComponent<T>() where T : ItemComponent;
        void RegisterItemComponents(params Type[] types);
        void RegisterAllItemComponents();
        void AddItemComponentToItem(Identifier identifierOrTag, ContentXElement element);
    }

    public interface IDebugConsole : IPluginService
    {
        public delegate void OnCommandExecutedDelegate(string[] args);

        void NewMessage(string message, Color? color = null);
        void ThrowError(string message, Exception? exception = null);
        void AddWarning(string message);
        void RegisterCommand(
            string command, string helpMessage, CommandFlags flags, OnCommandExecutedDelegate onCommandExecuted,
            Func<string[][]>? getValidArgs = null);
        void DeregisterCommand(string command);
    }

    public interface ISimpleHookService : IPluginService
    {
        void RegisterHook<T>(T callback) where T : Delegate;
        void DeregisterHook<T>(T callback) where T : Delegate;
    }

    public interface IHarmonyProvider : IPluginService
    {
        Harmony GetHarmony();
        void PatchAll();
    }

    public interface IGameScreen : IPluginService
    {
        void RegisterResolutionChangeEvent(Identifier identifier, Action onResolutionChanged);
        void DeregisterResolutionChangeEvent(Identifier identifier);
    }

    public interface IContentPackageRetrievalService : IPluginService
    {
        ContentPackage ContentPackage { get; }
        bool IsDependencyPresent(Identifier dependencyIdentifier);
    }

    /// <summary>Gives a plugin its services; who asks is told by the assembly that calls.</summary>
    public class PluginServiceProvider
    {
        [MethodImpl(MethodImplOptions.NoInlining)]
        public static TService GetService<TService>() where TService : IPluginService
        {
            var plugin = Plugin.Of(Assembly.GetCallingAssembly())
                ?? throw new InvalidOperationException("only plugins have services");
            return new object[] { plugin.Services, plugin.Settings, plugin.Rest }.OfType<TService>().FirstOrDefault()
                ?? throw new ArgumentException($"there is no service {typeof(TService)}");
        }
    }

    /// <summary>A plugin that is loaded, and what it has registered.</summary>
    internal sealed class Plugin(ContentPackage package, Assembly assembly)
    {
        internal static readonly List<Plugin> All = [];

        public readonly ContentPackage Package = package;
        public readonly Assembly Assembly = assembly;
        public readonly List<Assembly> Assemblies = [assembly];
        public readonly List<IBarotraumaPlugin> Mains = [];
        public readonly Dictionary<string, Type> Components = new(StringComparer.OrdinalIgnoreCase);
        public readonly HashSet<Delegate> Hooks = [];
        public readonly Dictionary<Identifier, Action> Resolution = new();
        public readonly HashSet<string> Commands = [];

        private PluginServices? services;
        public PluginServices Services => services ??= new(this);
        private PluginSettings? settings;
        public PluginSettings Settings => settings ??= new(Package);
        private Unfinished? rest;
        public Unfinished Rest => rest ??= new(Services);
        public readonly ConditionalWeakTable<object, ExtraFields> Extra = [];

        /// <summary>
        /// The classes of an assembly. One that refers to something of the game we do not have is left out and told of once; the rest
        /// of the plugin goes on without it.
        /// </summary>
        public static Type[] Types(Assembly assembly, string whose)
        {
            if (types.TryGetValue(assembly, out var known)) { return known; }
            try { known = assembly.GetTypes(); }
            catch (ReflectionTypeLoadException e)
            {
                known = e.Types.OfType<Type>().ToArray();
                foreach (var why in e.LoaderExceptions.OfType<Exception>().Select(x => x.Message).Distinct())
                {
                    Sim.Ask("log", $"[{whose}] a class is left out: {why}", true);
                }
            }
            return types[assembly] = known;
        }
        private static readonly Dictionary<Assembly, Type[]> types = new();
        internal static void Forget()
        {
            types.Clear();
            All.Clear();
        }

        public static Plugin? Of(Assembly assembly) => All.Find(p => p.Assemblies.Contains(assembly));

        /// <summary>The class of a component's element, of the plugin that was first to register the name.</summary>
        public static Type? Component(string name) =>
            All.Select(p => p.Components.GetValueOrDefault(name)).FirstOrDefault(t => t is not null);

        public static IEnumerable<T> Called<T>() where T : Delegate => All.SelectMany(p => p.Hooks).OfType<T>().ToList();
    }

    /// <summary>All services of a plugin in one object: they have nothing apart from each other.</summary>
    internal sealed class PluginServices(Plugin plugin) :
        IItemComponentRegistrar, IDebugConsole, ISimpleHookService, IHarmonyProvider, IGameScreen, IContentPackageRetrievalService
    {
        private Harmony? harmony;

        // --- components ---

        public void RegisterItemComponent<T>() where T : ItemComponent => RegisterItemComponents(typeof(T));
        public void RegisterItemComponents(params Type[] types)
        {
            foreach (var type in types)
            {
                if (!typeof(ItemComponent).IsAssignableFrom(type)) { throw new ArgumentException($"{type} is no item component"); }
                plugin.Components[type.Name] = type;
            }
        }
        public void RegisterAllItemComponents() => RegisterItemComponents(
            Plugin.Types(plugin.Assembly, plugin.Package.Name).Where(t => !t.IsAbstract && typeof(ItemComponent).IsAssignableFrom(t)).ToArray());
        public void AddItemComponentToItem(Identifier identifierOrTag, ContentXElement element) =>
            AddWarning($"components cannot be added to other items yet ({identifierOrTag})");

        // --- the console ---

        private string Signed(string message) => $"[{plugin.Package.Name}] {message}";
        public void NewMessage(string message, Color? color = null) => Sim.Ask("log", Signed(message), false);
        public void ThrowError(string message, Exception? exception = null) =>
            Sim.Ask("log", Signed(exception is null ? message : $"{message}: {exception}"), true);
        public void AddWarning(string message) => Sim.Ask("log", Signed(message), true);
        public void RegisterCommand(
            string command, string helpMessage, CommandFlags flags, IDebugConsole.OnCommandExecutedDelegate onCommandExecuted,
            Func<string[][]>? getValidArgs = null)
        {
            DeregisterCommand(command);
            plugin.Commands.Add(command);
            DebugConsole.commands.Add(new(command, helpMessage, args => onCommandExecuted(args)));
        }
        public void DeregisterCommand(string command)
        {
            if (plugin.Commands.Remove(command)) { DebugConsole.commands.RemoveAll(c => c.Names.Contains(command.ToIdentifier())); }
        }

        // --- moments ---

        public void RegisterHook<T>(T callback) where T : Delegate => plugin.Hooks.Add(callback);
        public void DeregisterHook<T>(T callback) where T : Delegate => plugin.Hooks.Remove(callback);
        public void RegisterResolutionChangeEvent(Identifier identifier, Action onResolutionChanged) =>
            plugin.Resolution[identifier] = onResolutionChanged;
        public void DeregisterResolutionChangeEvent(Identifier identifier) => plugin.Resolution.Remove(identifier);

        // --- the rest ---

        public Harmony GetHarmony() => harmony ??= new($"plugin {plugin.Package.Name}");
        public void PatchAll() => GetHarmony().PatchAll(plugin.Assembly);

        public ContentPackage ContentPackage => plugin.Package;
        public bool IsDependencyPresent(Identifier dependencyIdentifier) =>
            ContentPackageManager.EnabledPackages.All.Any(p =>
                p.Name.ToIdentifier() == dependencyIdentifier
                || (p.UgcId.TryUnwrap(out var id) && id.StringRepresentation.ToIdentifier() == dependencyIdentifier));
    }

    /// <summary>The components of plugins in a round: making and calling them for the simulation.</summary>
    internal static class Parts
    {
        private static readonly Dictionary<Thing, ItemComponent> all = new();
        /// <summary>Those that have failed, once is enough.</summary>
        private static readonly HashSet<ItemComponent> broken = [];

        /// <summary>Those that work.</summary>
        public static IEnumerable<ItemComponent> All => all.Values.Where(p => !broken.Contains(p));

        public static void Forget()
        {
            all.Clear();
            broken.Clear();
        }

        /// <summary>What a component does may fail: it is told once, and the component rests from then on.</summary>
        private static void Try(ItemComponent part, string what, Action act)
        {
            if (broken.Contains(part)) { return; }
            try { act(); }
            catch (Exception e)
            {
                var cause = e is TargetInvocationException { InnerException: { } inner } ? inner : e;
                broken.Add(part);
                Sim.Ask("log", $"[C# ERROR] {part.Name} of {part.Item} ({what}): {cause}", true);
                Sim.Ask("component.stand", part.Thing, false, false, false);
            }
        }

        /// <summary>
        /// Something happens to a component: (component, moment, …). To make it come its element and what was saved of it; to hear a
        /// signal come connection, value, sender, source, power, strength and steps.
        /// </summary>
        public static bool Moment(object?[] v)
        {
            var thing = (Thing)v[0]!;
            var what = Sim.Text(v[1]);
            if (what == "made")
            {
                Make(thing, Sim.Text(v[2]), v[3] as string);
                return true;
            }
            if (!all.TryGetValue(thing, out var part)) { return false; }
            const float step = 1.0f / 60.0f;
            var agreed = false;
            var who = what is "signal" ? null : Sim.Of<Character>(v.ElementAtOrDefault(2));
            switch (what)
            {
                case "loaded": Try(part, what, part.OnItemLoaded); break;
                case "map": Try(part, what, part.OnMapLoaded); break;
                case "update" or "broken":
                    // The net has shared the power out before; what it wants now counts for the next tick.
                    if (part is Powered hears) { Try(part, "its power", hears.HearPower); }
                    Try(part, what, () =>
                    {
                        if (what == "update") { part.Update(step, Camera.Only); }
                        else { part.UpdateBroken(step, Camera.Only); }
                    });
                    if (part is Powered wants) { Try(part, "its power", wants.TellPower); }
                    break;
                case "signal":
                    var name = Sim.Text(v[2]);
                    if (part.Item.Connections?.Find(c => c.Name == name) is { } connection)
                    {
                        Signal signal = new(
                            Sim.Text(v[3]), (int)Sim.Number(v[8]), Sim.Of<Character>(v[4]), Sim.Of<Item>(v[5]),
                            Sim.Number(v[6]), Sim.Number(v[7]));
                        Try(part, $"the signal {name}", () => part.ReceiveSignal(signal, connection));
                    }
                    break;
                case "use": Try(part, what, () => agreed = part.Use(step, who)); break;
                case "secondary_use": Try(part, what, () => agreed = part.SecondaryUse(step, who)); break;
                case "select": Try(part, what, () => agreed = part.Select(who!)); break;
                case "pick": Try(part, what, () => agreed = part.Pick(who!)); break;
                case "equip": Try(part, what, () => part.Equip(who!)); break;
                case "unequip": Try(part, what, () => part.Unequip(who!)); break;
                case "drop": Try(part, what, () => part.Drop(who)); break;
                case "item_broken": Try(part, what, part.OnItemBroken); break;
                case "removed":
                    Try(part, what, part.Remove);
                    all.Remove(thing);
                    break;
                default: throw new ArgumentException($"nothing is known of \"{what}\"");
            }
            return agreed;
        }

        private static void Make(Thing thing, string element, string? saved)
        {
            var xml = XElement.Parse(element);
            var name = xml.Name.LocalName;
            if (Plugin.Component(name) is not { } type || Sim.Of<Item>(thing with { Kind = ThingKind.Item, Part = 0 }) is not { } item) { return; }
            ItemComponent.Making = thing;
            try
            {
                var part = (ItemComponent)Activator.CreateInstance(
                    type, BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance, null, [item, new ContentXElement(xml)], null)!;
                if (saved is not null) { part.Load(new(XElement.Parse(saved)), false, IdRemap.DiscardId, false); }
                all[thing] = Sim.Keep(thing, part);
                part.TellStand();
            }
            catch (Exception e)
            {
                var cause = e is TargetInvocationException { InnerException: { } inner } ? inner : e;
                Sim.Ask("log", $"[C# ERROR] {name} of {item} cannot be made: {cause}", true);
            }
        }

        /// <summary>What a component wants kept in a submarine or a save, as text.</summary>
        public static string? Saved(Thing thing) =>
            all.TryGetValue(thing, out var part) && !broken.Contains(part)
                ? part.Save(new XElement("Item")).ToString(SaveOptions.DisableFormatting) : null;
    }
}
