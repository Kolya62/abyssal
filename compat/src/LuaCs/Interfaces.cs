// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Reflection;
using Barotrauma.LuaCs.Compatibility;
using Barotrauma.LuaCs.Events;
using Barotrauma.Networking;
using Microsoft.Xna.Framework;
using MoonSharp.Interpreter;

namespace Barotrauma
{
    public delegate void LuaCsAction(params object?[] args);
    public delegate object? LuaCsFunc(params object?[] args);
    public delegate DynValue? LuaCsPatchFunc(object self, LuaCs.LuaPatcherService.ParameterTable ptable);
}

namespace Barotrauma.LuaCs.Events
{
    public interface IEvent
    {
        bool IsLuaRunner() => false;
    }

    public interface IEvent<out T> : IEvent where T : class, IEvent<T> { }

    // The life of a plugin: before anything else, once it is loaded, once all of them are.
    public interface IEventPluginPreInitialize : IEvent<IEventPluginPreInitialize>
    {
        void PreInitPatching();
    }

    public interface IEventPluginInitialize : IEvent<IEventPluginInitialize>
    {
        void Initialize();
    }

    public interface IEventPluginLoadCompleted : IEvent<IEventPluginLoadCompleted>
    {
        void OnLoadCompleted();
    }
}

namespace Barotrauma.LuaCs.Compatibility
{
    public interface ILuaCsShim { }

    public interface ILuaCsHook : ILuaPatcher, ILuaCsShim
    {
        public enum HookMethodType { Before, After }

        void Add(string eventName, string identifier, LuaCsFunc callback, object? owner = null);
        void Add(string eventName, LuaCsFunc callback, object? owner = null);
        void Remove(string eventName, string identifier);
        object? Call(string eventName, params object?[] args);
        T? Call<T>(string eventName, params object?[] args);
    }

    public interface ILuaCsTimer : ILuaCsShim
    {
        void Clear();
        void Wait(LuaCsAction action, int millisecondDelay);
        void NextFrame(LuaCsAction action);
    }

    public interface ILuaCsNetworking : ILuaCsShim
    {
        void Receive(string netId, LuaCsAction action);
        IWriteMessage Start();
#if SERVER
        void Send(IWriteMessage mesage, NetworkConnection? connection = null, DeliveryMethod deliveryMethod = DeliveryMethod.Reliable);
#else
        void Send(IWriteMessage mesage, DeliveryMethod deliveryMethod = DeliveryMethod.Reliable);
#endif
    }
}

namespace Barotrauma.LuaCs
{
    public interface IService : IDisposable
    {
        bool IsDisposed { get; }
    }

    public interface IReusableService : IService { }

    /// <summary>A plugin of a mod. There is one object of each such class while the round lasts.</summary>
    public interface IAssemblyPlugin :
        IDisposable, IEventPluginPreInitialize, IEventPluginInitialize, IEventPluginLoadCompleted { }

    public interface ILuaPatcher : IReusableService
    {
        string Patch(
            string identifier, string className, string methodName, string[]? parameterTypes, LuaCsPatchFunc patch,
            ILuaCsHook.HookMethodType hookType = ILuaCsHook.HookMethodType.Before);
        string Patch(
            string identifier, string className, string methodName, LuaCsPatchFunc patch,
            ILuaCsHook.HookMethodType hookType = ILuaCsHook.HookMethodType.Before);
        bool RemovePatch(string identifier, string className, string methodName, ILuaCsHook.HookMethodType hookType);
    }

    public interface IEventService : ILuaCsHook { }
    public interface IConfigService : IReusableService { }
    public interface ILuaScriptManagementService : IReusableService { }

    public interface INetworkingService : IReusableService, ILuaCsNetworking
    {
        IWriteMessage Start(string netId);
    }

    public interface ILoggerService : IReusableService
    {
        void Log(string message, Color? color = null, ServerLog.MessageType messageType = ServerLog.MessageType.ServerMessage);
        void LogMessage(string message, Color? serverColor = null, Color? clientColor = null);
        void LogWarning(string message);
        void LogError(string message);
    }

    public interface IPluginManagementService : IReusableService
    {
        bool TryGetPackageForPlugin<TPlugin>(out ContentPackage? ownerPackage);
        Type? GetType(
            string typeName, bool isByRefType = false, bool includeInterfaces = false, bool includeDefaultContext = true);
    }

    public class LuaPatcherService
    {
        /// <summary>The arguments of a patched method by their names, and its value.</summary>
        public class ParameterTable
        {
            private readonly Dictionary<string, object?> values;
            internal object? Given;
            internal bool Changed;

            internal ParameterTable(Dictionary<string, object?> values, object? original) =>
                (this.values, OriginalReturnValue) = (values, original);

            public object? this[string paramName]
            {
                get => values.TryGetValue(paramName, out var value)
                    ? value
                    : throw new ArgumentException($"there is no parameter \"{paramName}\"");
                set => values[paramName] = value;
            }

            public object? OriginalReturnValue { get; }
            public object? ReturnValue
            {
                get => Changed ? Given : OriginalReturnValue;
                set => (Given, Changed) = (value, true);
            }
            /// <summary>The method itself is left out.</summary>
            public bool PreventExecution { get; set; }

            internal IReadOnlyDictionary<string, object?> Values => values;
        }
    }
}
