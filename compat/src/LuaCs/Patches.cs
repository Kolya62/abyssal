// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Xml.Linq;
using Abyssal.Bridge;
using Barotrauma;
using Barotrauma.Items.Components;
using Barotrauma.LuaCs;
using Barotrauma.LuaCs.Compatibility;
using Barotrauma.Networking;
using FarseerPhysics.Dynamics;
using HarmonyLib;
using Microsoft.Xna.Framework;
using MoonSharp.Interpreter;

namespace Abyssal.Compat;

/// <summary>
/// The patches of mods. Harmony keeps them for us, but nobody in the simulation calls the methods they belong to: it
/// says when such a method would run, and the prefixes and postfixes are called here.
/// </summary>
internal static class Patches
{
    private static readonly Dictionary<(string, string), MethodBase> methods = new();

    /// <summary>The patched methods of this side of the game: the other may run in the same program.</summary>
    internal static List<MethodBase> Ours() =>
        Harmony.GetAllPatchedMethods().Where(m => m.DeclaringType?.Assembly == typeof(Item).Assembly).ToList();

    /// <summary>All patched methods, for the simulation: (type, method, before, after).</summary>
    public static object?[] All()
    {
        methods.Clear();
        var all = new Dictionary<(string, string), (bool Before, bool After)>();
        foreach (var method in Ours())
        {
            var info = Harmony.GetPatchInfo(method);
            var key = (method.DeclaringType?.FullName ?? "", method.Name);
            methods[key] = method;
            var known = all.GetValueOrDefault(key);
            all[key] = (known.Before || info.Prefixes.Count > 0, known.After || info.Postfixes.Count + info.Finalizers.Count > 0);
        }
        foreach (var own in LuaCsSetup.Instance.Services.Patches)
        {
            var key = (own.Type, own.Method);
            var known = all.GetValueOrDefault(key);
            var before = own.When == ILuaCsHook.HookMethodType.Before;
            all[key] = (known.Before || before, known.After || !before);
        }
        return all.Select(p => (object?)new object?[] { p.Key.Item1, p.Key.Item2, p.Value.Before, p.Value.After }).ToArray();
    }

    /// <summary>
    /// Calls what comes before a method. The answer: whether the method is left out, its value then, and the arguments
    /// that have changed as (name, value).
    /// </summary>
    public static object?[] Before(string type, string method, object? instance, object?[] named)
    {
        var call = new Call(type, method, instance, named, null);
        var runs = true;
        foreach (var patch in Of(type, method, i => i.Prefixes))
        {
            Mods.Guard(() => runs &= call.Run(patch.PatchMethod) is not false, call.Name);
        }
        foreach (var own in Own(type, method, ILuaCsHook.HookMethodType.Before))
        {
            Mods.Guard(() => runs &= !call.Run(own), call.Name);
        }
        return [!runs, Sim.Id(call.Result), call.Changes()];
    }

    /// <summary>Calls what comes after a method. The answer: whether its value has changed, and the new one.</summary>
    public static object?[] After(string type, string method, object? instance, object?[] named, object? result)
    {
        var call = new Call(type, method, instance, named, result);
        var before = call.Result;
        foreach (var patch in Of(type, method, i => i.Postfixes).Concat(Of(type, method, i => i.Finalizers)))
        {
            Mods.Guard(() => call.Run(patch.PatchMethod), call.Name);
        }
        foreach (var own in Own(type, method, ILuaCsHook.HookMethodType.After))
        {
            Mods.Guard(() => call.Run(own), call.Name);
        }
        return [!Equals(before, call.Result), Sim.Id(call.Result)];
    }

    private static IEnumerable<Patch> Of(string type, string method, Func<HarmonyLib.Patches, IEnumerable<Patch>> which) =>
        methods.TryGetValue((type, method), out var found) && Harmony.GetPatchInfo(found) is { } info
            ? which(info).OrderByDescending(p => p.priority).ThenBy(p => p.index)
            : [];

    private static IEnumerable<LuaCsPatchFunc> Own(string type, string method, ILuaCsHook.HookMethodType when) =>
        LuaCsSetup.Instance.Services.Patches
            .Where(p => (p.Type, p.Method, p.When) == (type, method, when)).Select(p => p.Function).ToArray();

    /// <summary>One call of a method, as its patches see it.</summary>
    private sealed class Call
    {
        public readonly string Name;
        public object? Result;
        private readonly object? instance;
        private readonly Dictionary<string, object?> arguments = new();
        private readonly Dictionary<string, object?> sent;
        private object? state;

        public Call(string type, string method, object? instance, object?[] named, object? result)
        {
            Name = $"a patch of {type}.{method}";
            var known = methods.GetValueOrDefault((type, method));
            this.instance = Convert.Self(instance, known?.DeclaringType);
            foreach (var pair in named.Cast<object?[]>())
            {
                var name = (string)pair[0]!;
                var parameter = known?.GetParameters().FirstOrDefault(p => p.Name == name);
                arguments[name] = Convert.To(pair[1], parameter?.ParameterType ?? typeof(object));
            }
            sent = arguments.ToDictionary(a => a.Key, a => Sim.Id(a.Value));
            Result = Convert.To(result, (known as MethodInfo)?.ReturnType ?? typeof(object));
        }

        /// <summary>Calls a method of Harmony's kind: its parameters say by their names what they want.</summary>
        public object? Run(MethodInfo patch)
        {
            var parameters = patch.GetParameters();
            var values = parameters.Select(p => p.Name switch
            {
                "__instance" => instance,
                "__result" => Convert.To(Result, p.ParameterType),
                "__state" => state,
                { } field when field.StartsWith("___", StringComparison.Ordinal) =>
                    instance is null ? null : Traverse.Create(instance).Field(field[3..]).GetValue(),
                { } name => Convert.To(arguments.GetValueOrDefault(name), p.ParameterType),
                null => null,
            }).ToArray();
            var answer = patch.Invoke(null, values);
            for (var i = 0; i < parameters.Length; i++)
            {
                if (!parameters[i].ParameterType.IsByRef) { continue; }
                switch (parameters[i].Name)
                {
                    case "__result": Result = values[i]; break;
                    case "__state": state = values[i]; break;
                    case { } name when arguments.ContainsKey(name): arguments[name] = values[i]; break;
                    default: break;
                }
            }
            return answer;
        }

        /// <summary>Calls a method of LuaCs' kind; whether the patched method is to be left out.</summary>
        public bool Run(LuaCsPatchFunc patch)
        {
            var table = new LuaPatcherService.ParameterTable(new(arguments), Result);
            var answer = patch(instance!, table);
            foreach (var (name, value) in table.Values) { arguments[name] = value; }
            if (table.Changed) { Result = table.Given; }
            else if (answer is not null && !answer.IsNil()) { Result = answer.ToObject(); }
            return table.PreventExecution;
        }

        /// <summary>The arguments that are not what they were; also lists that mods have written into.</summary>
        public object?[] Changes() => arguments
            .Select(a => (Name: a.Key, Now: Sim.Id(a.Value)))
            .Where(a => !Convert.Same(a.Now, sent.GetValueOrDefault(a.Name)))
            .Select(a => (object?)new object?[] { a.Name, a.Now }).ToArray();
    }
}

/// <summary>Turns what the simulation says into what mods know.</summary>
internal static class Convert
{
    public static object? Object(object? value) => value switch
    {
        Thing thing => Sim.Object(thing),
        HealthOf health => Sim.Of<Character>(health.Character)?.CharacterHealth,
        BodyOf body => Sim.Of<Character>(body.Character)?.AnimController,
        Bridge.Attack attack => new AttackResult(Afflictions(attack.Afflictions), null),
        ElementText element => new ContentXElement(XElement.Parse(element.Xml)),
        Strength strength => AfflictionPrefab.At(strength.Prefab)?.Instantiate(strength.Amount),
        object?[] list when list.Length > 0 && list.All(v => v is Strength) => Afflictions(list),
        object?[] list => list.Select(Object).ToList(),
        _ => value,
    };

    /// <summary>What a method belongs to: the simulation names the character where the original has a part of it.</summary>
    public static object? Self(object? value, Type? type)
    {
        var given = Object(value);
        if (type == typeof(ChatBox)) { return GameMain.GameSession.CrewManager?.ChatBox; }
        if (type is null || given is not Character character || type.IsInstanceOfType(given)) { return given; }
        return type.IsAssignableTo(typeof(AIController)) ? character.AIController
            : type.IsAssignableTo(typeof(CharacterHealth)) ? character.CharacterHealth
            : type.IsAssignableTo(typeof(Ragdoll)) ? character.AnimController
            : given;
    }

    /// <summary>Whether two values for the simulation are the same.</summary>
    public static bool Same(object? a, object? b) => (a, b) switch
    {
        (Bridge.Attack x, Bridge.Attack y) => Same(x.Afflictions, y.Afflictions),
        (object?[] x, object?[] y) => x.Length == y.Length && x.Zip(y).All(p => Same(p.First, p.Second)),
        _ => Equals(a, b),
    };

    private static List<Affliction> Afflictions(object?[] all) => all.Select(Object).OfType<Affliction>().ToList();

    /// <summary>The value as a parameter of this type takes it.</summary>
    public static object? To(object? value, Type type)
    {
        if (type.IsByRef) { type = type.GetElementType()!; }
        var plain = Nullable.GetUnderlyingType(type) ?? type;
        var given = Object(value);
        if (given is null) { return type.IsValueType && plain == type && type != typeof(void) ? Activator.CreateInstance(type) : null; }
        if (plain.IsInstanceOfType(given)) { return given; }
        if (plain == typeof(Identifier)) { return new Identifier(given.ToString()); }
        if (plain == typeof(Fixture)) { return new Fixture { UserData = given, Body = new Body { UserData = given } }; }
        if (given is double number)
        {
            if (plain.IsEnum) { return Enum.ToObject(plain, (int)number); }
            if (plain.IsPrimitive) { return System.Convert.ChangeType(number, plain, System.Globalization.CultureInfo.InvariantCulture); }
        }
        if (plain == typeof(ChatMessage) && given is List<object?> { Count: 4 } line)
        {
            return ChatMessage.Create((string?)line[0] ?? "", (string?)line[1] ?? "", (ChatMessageType)(int)Sim.Number(line[2]), line[3] as Entity);
        }
        if (given is string text && plain.IsEnum && Enum.TryParse(plain, text, true, out var named)) { return named; }
        if (given is List<object?> none && none.Count == 0 && plain.IsAssignableFrom(typeof(List<Affliction>)))
        {
            return new List<Affliction>();
        }
        return type.IsValueType ? Activator.CreateInstance(type) : null;
    }
}
