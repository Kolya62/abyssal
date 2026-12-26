// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.Loader;
using Abyssal.Bridge;
using Barotrauma;
using Barotrauma.LuaCs;
using Barotrauma.Networking;
using Barotrauma.Plugins;
using HarmonyLib;

namespace Abyssal.Compat;

/// <summary>Loads the C# mods of a round, calls them and ends them. It answers what the simulation asks.</summary>
public static class Mods
{
    /// <summary>A mod's own assemblies. Those of the game are ours, for all mods the same.</summary>
    private sealed class Context(string name, string folder) : AssemblyLoadContext(name, true)
    {
        protected override Assembly? Load(AssemblyName assemblyName)
        {
            var beside = Path.Combine(folder, assemblyName.Name + ".dll");
            return !IsOurs(assemblyName) && File.Exists(beside) ? LoadFromAssemblyPath(beside) : null;
        }

        /// <summary>Whether we have an assembly of this name ourselves.</summary>
        public static bool IsOurs(AssemblyName name) =>
            Default.Assemblies.Any(a => a.GetName().Name == name.Name) || Known(name);

        private static bool Known(AssemblyName name)
        {
            try { return Default.LoadFromAssemblyName(name) is not null; }
            catch (Exception e) when (e is FileNotFoundException or FileLoadException or BadImageFormatException) { return false; }
        }
    }

    private sealed record Loaded(string Name, Context Context, Assembly Assembly, ContentPackage Package)
    {
        public readonly List<IAssemblyPlugin> Plugins = [];
    }

    private static readonly List<Loaded> mods = [];

    /// <summary>The first call, by the bridge.</summary>
    public static void Connect() => Game.Answer = (what, values) =>
    {
        Sim.Calls++;
        try { return Answer(what, values); }
        finally { Sim.Calls--; }
    };

    private static object? Answer(string what, object?[] v)
    {
        switch (what)
        {
            case "start": return Start(v);
            case "refresh":
                Sim.Refresh(v);
                // Not when only a few things are told of.
                if (v.Length > 3)
                {
                    Submarine.MainSubs =
                        ((object?[])v[3]!).Select(Submarine.Of).Concat(new Submarine?[2]).Take(2).ToArray();
                }
                return null;
            case "event":
                return Called(Sim.Id(Setup.Services.Call((string)v[0]!, ((object?[])v[1]!).Select(Convert.Object).ToArray())));
            case "before": return Called(Patches.Before((string)v[0]!, (string)v[1]!, v[2], (object?[])v[3]!));
            case "after": return Called(Patches.After((string)v[0]!, (string)v[1]!, v[2], (object?[])v[3]!, v[4]));
#if CLIENT
            case "frame": return Called(Drawing.Frame(Sim.Number(v[0])));
#endif
            case "touched": return Called(Bodies.Touched(v));
            case "update":
                Timing.TotalTime = (double)v[0]!;
#if CLIENT
                PlayerInput.Read();
#endif
                CoroutineManager.Update(Guard);
                foreach (var hook in Plugin.Called<PluginOnPreUpdateDelegate>()) { Guard(() => hook(1.0f / 60.0f), "a hook before the update"); }
                Setup.Services.Advance();
                Setup.Services.Call("think");
                foreach (var hook in Plugin.Called<PluginOnPostUpdateDelegate>()) { Guard(() => hook(1.0f / 60.0f), "a hook after the update"); }
                return Called(null, true);
            case "later":
                Guard(() => Later.Call((int)Sim.Number(v[0]), Sim.Of<Item>(v[1])), "what was to happen later");
                return null;
            case "message":
                Setup.Services.Came((string)v[0]!, (int)Sim.Number(v[1]), Client.At(v[2]));
                return null;
            case "clients":
                if (GameMain.NetworkMember is { } member) { member.Clients = Client.Read((object?[])v[0]!); }
                if (GameMain.Client is { } client) { client.Me = v[1]; }
                return null;
            case "gui": 
                Guard(() => GUIComponent.At((int)Sim.Number(v[0]))?.Done((string)v[1]!, v[2]), "a window");
                return null;
            case "pause_menu":
                OpenPauseMenu(v);
                return null;
            case "component":
                return Called(Parts.Moment(v));
            case "component.saved": return Parts.Saved((Thing)v[0]!);
            case "command": return Called(Command((string)v[0]!, ((object?[])v[1]!).Select(Sim.Text).ToArray()), true);
            case "listens": return Setup.Services.Heard.Select(e => (object?)e).ToArray();
            case "end":
                End();
                return null;
            default: throw new ArgumentException($"nobody answers \"{what}\"");
        }
    }

    /// <summary>The answer after code of mods has run: its value, and what it has written into fields.</summary>
    private static object?[] Called(object? value, bool all = false) => [value, Sim.Written(all).ToArray()];

    private static LuaCsSetup Setup => LuaCsSetup.Instance;

    /// <summary>Calls code of a mod. What goes wrong is written down, and the others go on.</summary>
    internal static void Guard(Action act, string where) => Sim.Guard(act, where);

    internal static ContentPackage? PackageOf(Assembly assembly) =>
        mods.Find(m => m.Assembly == assembly)?.Package;

    internal static Type? TypeNamed(string name) =>
        mods.Select(m => m.Assembly).Append(typeof(Item).Assembly).Select(a => a.GetType(name)).FirstOrDefault(t => t is not null);

    /// <summary>
    /// Starts the mods of a round: (packages, libraries as (package, path), server, multiplayer, language, item prefabs,
    /// affliction prefabs). The answer: patched methods, the events listened to, and commands.
    /// </summary>
    private static object?[] Start(object?[] v)
    {
        End();
        var packages = ((object?[])v[0]!).Select(p => new ContentPackage((object?[])p!)).ToList();
        ContentPackageManager.EnabledPackages.Packages = packages;
        var (server, multiplayer) = (Sim.Flag(v[2]), Sim.Flag(v[3]));
        GameMain.Client = multiplayer && !server ? new GameClient() : null;
#if SERVER
        GameMain.NetworkMember = GameMain.Server = new GameServer();
#else
        GameMain.NetworkMember = GameMain.Client;
#endif
        GameSettings.Load(Sim.Text(v[4]));
        ItemPrefab.Load((object?[])v[5]!);
        AfflictionPrefab.Load((object?[])v[6]!);
        OrderPrefab.Load();
        Bodies.Connect();
        foreach (object?[] library in ((object?[])v[1]!).Cast<object?[]>())
        {
            var (package, path) = (packages[(int)Sim.Number(library[0])], Sim.Text(library[1]));
            Guard(() => Load(package, path), package.Name);
        }
        foreach (object?[] files in ((object?[])v[7]!).Cast<object?[]>())
        {
            var package = packages[(int)Sim.Number(files[0])];
            var paths = ((object?[])files[1]!).Select(Sim.Text).ToArray();
            Guard(() => LoadPlugin(package, paths), package.Name);
        }
        void Each(Action<IAssemblyPlugin> act)
        {
            foreach (var mod in mods)
            {
                foreach (var plugin in mod.Plugins) { Guard(() => act(plugin), mod.Name); }
            }
        }
        Each(p => p.PreInitPatching());
        Each(p => p.Initialize());
        Each(p => p.OnLoadCompleted());
        foreach (var plugin in Plugin.All.ToList())
        {
            foreach (var main in plugin.Mains) { Guard(main.OnContentLoaded, plugin.Package.Name); }
        }
        foreach (var hook in Plugin.Called<PluginRoundStartedDelegate>()) { Guard(() => hook(GameMain.GameSession), "a hook for the start of a round"); }
        ItemPrefab.Changed();
        var commands = Setup.Services.Commands.Keys.Concat(DebugConsole.commands.SelectMany(c => c.Names).Select(n => n.Value));
        return [Patches.All(), Setup.Services.Heard.Select(e => (object?)e).ToArray(), commands.Select(c => (object?)c).ToArray(),
            Plugin.All.SelectMany(p => p.Components.Keys).Select(c => (object?)c).ToArray()];
    }

    /// <summary>Loads a plugin of the game's own system (docs/specs/plugins.md §2): the first file is the plugin, the others come with it.</summary>
    private static void LoadPlugin(ContentPackage package, string[] paths)
    {
        // Our own assemblies stand in the place of some that are plugins themselves.
        if (Context.IsOurs(AssemblyName.GetAssemblyName(paths[0]))) { return; }
        var context = new Context(package.Name, Path.GetDirectoryName(paths[0])!);
        var assemblies = paths.Select(context.LoadFromAssemblyPath).ToList();
        var plugin = new Plugin(package, assemblies[0]);
        plugin.Assemblies.AddRange(assemblies.Skip(1));
        contexts.Add(context);
        foreach (var type in assemblies.SelectMany(a => Plugin.Types(a, package.Name)).Where(t => !t.IsAbstract && typeof(IBarotraumaPlugin).IsAssignableFrom(t)))
        {
            plugin.Mains.Add((IBarotraumaPlugin)Activator.CreateInstance(type, true)!);
        }
        Plugin.All.Add(plugin);
        try
        {
            foreach (var main in plugin.Mains) { main.Init(); }
        }
        catch
        {
            // It is not there at all, rather than by halves.
            Plugin.All.Remove(plugin);
            throw;
        }
    }

    /// <summary>The load contexts of plugins, to be unloaded with them.</summary>
    private static readonly List<Context> contexts = [];

    private static void Load(ContentPackage package, string path)
    {
        var context = new Context(package.Name, Path.GetDirectoryName(path)!);
        var assembly = context.LoadFromAssemblyPath(path);
        var mod = new Loaded(package.Name, context, assembly, package);
        mods.Add(mod);
        foreach (var type in assembly.GetTypes())
        {
            if (type.IsAbstract || !typeof(IAssemblyPlugin).IsAssignableFrom(type)) { continue; }
            var plugin = (IAssemblyPlugin)Activator.CreateInstance(type, true)!;
            // Services are given to the properties that ask for them by their types.
            foreach (var property in type.GetProperties(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance))
            {
                if (property.CanWrite && property.PropertyType.IsInterface && property.PropertyType.IsInstanceOfType(Setup.Services))
                {
                    property.SetValue(plugin, Setup.Services);
                }
            }
            mod.Plugins.Add(plugin);
        }
    }

    private static object? Command(string name, string[] words)
    {
        if (Setup.Services.Commands.TryGetValue(name, out var command))
        {
            Guard(() => command.Run(new object?[] { words }), $"the command {name}");
            return true;
        }
        var own = DebugConsole.commands.Find(c => c.Names.Contains(name.ToIdentifier()));
        if (own is null) { return false; }
        Guard(() => own.Run?.Invoke(words), $"the command {name}");
        return true;
    }

    /// <summary>The pause menu has opened, with the numbers of its parts from the outside in, or closed.</summary>
    private static void OpenPauseMenu(object?[] parts)
    {
        GUI.PauseMenu?.ForgetIt();
        GUI.PauseMenu = null;
        RectTransform? parent = null;
        foreach (object?[] part in parts.Cast<object?[]>())
        {
            // (number, number of the one around it); the last one holds the buttons.
            parent = part[1] is double outer ? GUIComponent.At((int)outer)?.RectTransform : null;
            var (number, place) = ((int)Sim.Number(part[0]), new RectTransform(Microsoft.Xna.Framework.Vector2.One, parent));
            if (part == parts[^1]) { _ = new GUILayoutGroup(number, place); }
            else
            {
                var frame = new GUIFrame(number, place);
                GUI.PauseMenu ??= frame;
            }
        }
        Patches.After("Barotrauma.GUI", "TogglePauseMenu", null, [], null);
    }

    /// <summary>Ends all mods: the round is over.</summary>
    private static void End()
    {
        foreach (var mod in mods)
        {
            foreach (var plugin in mod.Plugins) { Guard(plugin.Dispose, mod.Name); }
        }
        foreach (var hook in Plugin.Called<PluginRoundEndedDelegate>()) { Guard(() => hook(GameMain.GameSession), "a hook for the end of a round"); }
        foreach (var plugin in Plugin.All)
        {
            foreach (var main in plugin.Mains) { Guard(main.Dispose, plugin.Package.Name); }
        }
        Plugin.Forget();
        Parts.Forget();
        CoroutineManager.Forget();
#if CLIENT
        Drawing.Forget();
#endif
        Bodies.Forget();
        Submarine.Forget();
        Level.Forget();
        SerializableProperty.Forget();
        // What a mod has left behind is taken away.
        foreach (var method in Patches.Ours())
        {
            foreach (var owner in Harmony.GetPatchInfo(method)?.Owners.ToList() ?? []) { new Harmony(owner).Unpatch(method, HarmonyPatchType.All, owner); }
        }
        foreach (var mod in mods) { mod.Context.Unload(); }
        foreach (var context in contexts) { context.Unload(); }
        contexts.Clear();
        mods.Clear();
        Setup.Services = new();
        DebugConsole.commands.Clear();
        Later.Forget();
        Inventory.Forget();
        GUIComponent.Forget();
        GUI.PauseMenu = null;
        Sim.Forget();
    }
}
