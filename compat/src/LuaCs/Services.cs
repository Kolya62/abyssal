// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Compat;
using Barotrauma;
using Barotrauma.LuaCs;
using Barotrauma.LuaCs.Compatibility;
using Barotrauma.Networking;
using Microsoft.Xna.Framework;

namespace Abyssal.Compat
{
    /// <summary>All the services mods ask for, in one object: they have no state apart from each other.</summary>
    internal sealed class Services :
        IEventService, ILuaCsTimer, INetworkingService, ILoggerService, IPluginManagementService, IConfigService,
        ILuaScriptManagementService
    {
        private readonly record struct Listener(string Name, LuaCsFunc Function);
        private readonly record struct Waiting(double At, LuaCsAction Action);
        internal readonly record struct OwnPatch(
            string Name, string Type, string Method, LuaCsPatchFunc Function, ILuaCsHook.HookMethodType When);

        private readonly Dictionary<string, List<Listener>> events = new(StringComparer.OrdinalIgnoreCase);
        private readonly List<Waiting> timers = [];
        private readonly Dictionary<string, LuaCsAction> receivers = new();
        private int unnamed;

        internal readonly List<OwnPatch> Patches = [];
        internal readonly Dictionary<string, (LuaCsAction Run, bool Cheat)> Commands = new(StringComparer.OrdinalIgnoreCase);

        public bool IsDisposed => false;
        public void Dispose() { }

        // --- events ---

        /// <summary>The events somebody listens to: the simulation does not call for others.</summary>
        internal IEnumerable<string> Heard => events.Where(e => e.Value.Count > 0).Select(e => e.Key);

        public void Add(string eventName, string identifier, LuaCsFunc callback, object? owner = null)
        {
            if (!events.TryGetValue(eventName, out var listeners)) { events[eventName] = listeners = []; }
            listeners.RemoveAll(l => l.Name == identifier);
            listeners.Add(new(identifier, callback));
        }
        public void Add(string eventName, LuaCsFunc callback, object? owner = null) =>
            Add(eventName, $"unnamed {++unnamed}", callback, owner);
        public void Remove(string eventName, string identifier) =>
            events.GetValueOrDefault(eventName)?.RemoveAll(l => l.Name == identifier);

        public object? Call(string eventName, params object?[] args)
        {
            object? answer = null;
            foreach (var listener in events.GetValueOrDefault(eventName)?.ToArray() ?? [])
            {
                Mods.Guard(() => answer = listener.Function(args) ?? answer, $"the event {eventName}");
            }
            return answer;
        }
        public T? Call<T>(string eventName, params object?[] args) => Call(eventName, args) is T value ? value : default;

        // --- patches by name ---

        public string Patch(
            string identifier, string className, string methodName, string[]? parameterTypes, LuaCsPatchFunc patch,
            ILuaCsHook.HookMethodType hookType = ILuaCsHook.HookMethodType.Before)
        {
            RemovePatch(identifier, className, methodName, hookType);
            Patches.Add(new(identifier, className, methodName, patch, hookType));
            return identifier;
        }
        public string Patch(
            string identifier, string className, string methodName, LuaCsPatchFunc patch,
            ILuaCsHook.HookMethodType hookType = ILuaCsHook.HookMethodType.Before) =>
            Patch(identifier, className, methodName, null, patch, hookType);
        public bool RemovePatch(
            string identifier, string className, string methodName, ILuaCsHook.HookMethodType hookType) =>
            Patches.RemoveAll(p => (p.Name, p.Type, p.Method, p.When) == (identifier, className, methodName, hookType)) > 0;

        // --- time ---

        public void Clear() => timers.Clear();
        public void Wait(LuaCsAction action, int millisecondDelay) =>
            timers.Add(new(Timing.TotalTime + millisecondDelay / 1000.0, action));
        public void NextFrame(LuaCsAction action) => Wait(action, 0);

        internal void Advance()
        {
            var due = timers.Where(t => t.At <= Timing.TotalTime).OrderBy(t => t.At).ToList();
            timers.RemoveAll(due.Contains);
            foreach (var timer in due) { Mods.Guard(() => timer.Action(), "a timer"); }
        }

        // --- the other side ---

        public IWriteMessage Start() => Start("");
        public IWriteMessage Start(string netId) => new Message((int)World.Number(World.Ask("message.new", netId)));
        public void Receive(string netId, LuaCsAction action)
        {
            if (receivers.TryAdd(netId, action)) { World.Ask("message.listen", netId); }
            receivers[netId] = action;
        }
#if SERVER
        public void Send(
            IWriteMessage mesage, NetworkConnection? connection = null,
            DeliveryMethod deliveryMethod = DeliveryMethod.Reliable) =>
            World.Ask("message.send", ((Message)mesage).Number, (connection as Connection)?.Of.SessionId,
                deliveryMethod == DeliveryMethod.Reliable);
#else
        public void Send(IWriteMessage mesage, DeliveryMethod deliveryMethod = DeliveryMethod.Reliable) =>
            World.Ask("message.send", ((Message)mesage).Number, null, deliveryMethod == DeliveryMethod.Reliable);
#endif
        internal void Came(string name, int message, Client? sender)
        {
            if (receivers.TryGetValue(name, out var action))
            {
                Mods.Guard(() => action(new Message(message), sender), $"the message {name}");
            }
        }

        // --- words ---

        public void Log(
            string message, Color? color = null,
            ServerLog.MessageType messageType = ServerLog.MessageType.ServerMessage) => World.Ask("log", message, false);
        public void LogMessage(string message, Color? serverColor = null, Color? clientColor = null) => Log(message);
        public void LogWarning(string message) => World.Ask("log", message, true);
        public void LogError(string message) => World.Ask("log", message, true);

        // --- plugins ---

        public bool TryGetPackageForPlugin<TPlugin>(out ContentPackage? ownerPackage)
        {
            ownerPackage = Mods.PackageOf(typeof(TPlugin).Assembly);
            return ownerPackage is not null;
        }
        public Type? GetType(
            string typeName, bool isByRefType = false, bool includeInterfaces = false, bool includeDefaultContext = true) =>
            Mods.TypeNamed(typeName);
    }
}

namespace Barotrauma
{
    /// <summary>Where mods find the services.</summary>
    public class LuaCsSetup
    {
        internal Services Services = new();

        public static LuaCsSetup Instance { get; } = new();

        public LuaGame Game { get; } = new();
        public ILuaCsHook Hook => Services;
        public ILuaCsTimer Timer => Services;
        public IEventService EventService => Services;
        public INetworkingService Networking => Services;
        public INetworkingService NetworkingService => Services;
        public ILoggerService Logger => Services;
        public IConfigService ConfigService => Services;
        public IPluginManagementService PluginManagementService => Services;
        public ILuaScriptManagementService LuaScriptManagementService => Services;
    }

    public static class LuaCsLogger
    {
        public static void Log(
            string message, Color? color = null,
            ServerLog.MessageType messageType = ServerLog.MessageType.ServerMessage) => World.Ask("log", message, false);
        public static void LogError(string message) => World.Ask("log", message, true);
        public static void LogMessage(string message, Color? serverColor = null, Color? clientColor = null) => Log(message);
    }
}

namespace Barotrauma.LuaCs
{
    public class LuaGame
    {
        public void AddCommand(
            string name, string help, LuaCsAction onExecute, LuaCsFunc? getValidArgs = null, bool isCheat = false)
        {
            foreach (var one in name.Split('|')) { LuaCsSetup.Instance.Services.Commands[one.Trim()] = (onExecute, isCheat); }
        }

        public static void Explode(
            Vector2 pos, float range = 100, float force = 30, float damage = 30, float structureDamage = 30,
            float itemDamage = 30, float empStrength = 0, float ballastFloraStrength = 0) =>
            World.Ask("explode", pos, range, force, damage, structureDamage, itemDamage, empStrength, ballastFloraStrength);

        public static void SendMessage(string msg, ChatMessageType? messageType = null, Client? sender = null, Character? character = null) =>
            World.Ask("chat", "", msg, messageType ?? ChatMessageType.Server, null, null);
        public static void SendDirectChatMessage(ChatMessage chatMessage, Client client) => chatMessage.Send(client);
        public static void SendDirectChatMessage(
            string sendername, string text, Character? sender, ChatMessageType messageType = ChatMessageType.Private,
            Client? client = null, string iconStyle = "") =>
            World.Ask("chat", sendername, text, messageType, null, client?.SessionId);
    }
}
