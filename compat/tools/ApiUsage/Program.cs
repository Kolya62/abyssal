// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// What a built C# mod asks of the game: the types and members it refers to, with their signatures, and the
// methods it patches. Only the tables of its references and attributes are read, never its code.
//
// ApiUsage <mod.dll> [assembly ...]          lists what it asks of these assemblies
// ApiUsage <mod.dll> --against <folder>      lists what the assemblies in the folder do not have

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.IO;
using System.Linq;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;

namespace Abyssal.Tools;

/// <summary>Writes types as C# would, without what cannot be written so.</summary>
internal sealed class Names : ISignatureTypeProvider<string, object?>, ICustomAttributeTypeProvider<string>
{
    /// <summary>Types of other assemblies, and whether signatures take them for values (structures, enumerations) or for objects.</summary>
    public readonly Dictionary<string, bool> Values = new(StringComparer.Ordinal);

    public string GetArrayType(string element, ArrayShape shape) =>
        element + "[" + new string(',', shape.Rank - 1) + "]";
    public string GetByReferenceType(string element) => "ref " + element;
    public string GetFunctionPointerType(MethodSignature<string> signature) => "delegate*";
    public string GetGenericInstantiation(string generic, ImmutableArray<string> arguments) =>
        generic + "<" + string.Join(", ", arguments) + ">";
    public string GetGenericMethodParameter(object? context, int index) => "!!" + index;
    public string GetGenericTypeParameter(object? context, int index) => "!" + index;
    public string GetModifiedType(string modifier, string unmodified, bool isRequired) => unmodified;
    public string GetPinnedType(string element) => element;
    public string GetPointerType(string element) => element + "*";
    public string GetPrimitiveType(PrimitiveTypeCode code) => code.ToString();
    public string GetSZArrayType(string element) => element + "[]";
    public string GetTypeFromDefinition(MetadataReader r, TypeDefinitionHandle handle, byte kind) =>
        Of(r, handle);
    public string GetTypeFromReference(MetadataReader r, TypeReferenceHandle handle, byte kind)
    {
        var name = Of(r, handle);
        if (kind is (byte)SignatureTypeKind.ValueType or (byte)SignatureTypeKind.Class)
        {
            Values[name] = kind == (byte)SignatureTypeKind.ValueType;
        }
        return name;
    }
    public string GetTypeFromSpecification(MetadataReader r, object? context, TypeSpecificationHandle handle, byte kind) =>
        r.GetTypeSpecification(handle).DecodeSignature(this, context);
    public string GetSystemType() => "System.Type";
    public bool IsSystemType(string type) => type == "System.Type";
    public string GetTypeFromSerializedName(string name) => name.Split(',')[0];
    // Enumerations of other assemblies: all that are used here have the size of an int.
    public PrimitiveTypeCode GetUnderlyingEnumType(string type) => PrimitiveTypeCode.Int32;

    public static string Of(MetadataReader r, EntityHandle handle)
    {
        switch (handle.Kind)
        {
            case HandleKind.TypeReference:
                var reference = r.GetTypeReference((TypeReferenceHandle)handle);
                return Join(r, reference.Namespace, reference.Name, reference.ResolutionScope);
            case HandleKind.TypeDefinition:
                var definition = r.GetTypeDefinition((TypeDefinitionHandle)handle);
                return Join(r, definition.Namespace, definition.Name, definition.GetDeclaringType());
            case HandleKind.TypeSpecification:
                return r.GetTypeSpecification((TypeSpecificationHandle)handle).DecodeSignature(new Names(), null);
            default:
                return "?";
        }
    }

    private static string Join(MetadataReader r, StringHandle space, StringHandle name, EntityHandle outer)
    {
        var own = r.GetString(name);
        if (!outer.IsNil && outer.Kind is HandleKind.TypeReference or HandleKind.TypeDefinition && !outer.IsNil)
        {
            return Of(r, outer) + "+" + own;
        }
        return space.IsNil ? own : r.GetString(space) + "." + own;
    }
}

internal static class Program
{
    /// <summary>The assembly a type comes from.</summary>
    private static string Home(MetadataReader r, EntityHandle handle)
    {
        while (true)
        {
            if (handle.Kind == HandleKind.TypeSpecification)
            {
                // `List<Item>`: that of the open type.
                var blob = r.GetBlobReader(r.GetTypeSpecification((TypeSpecificationHandle)handle).Signature);
                if (blob.ReadByte() != 0x15) { return ""; }
                blob.ReadByte();
                handle = blob.ReadTypeHandle();
                continue;
            }
            if (handle.Kind != HandleKind.TypeReference) { return ""; }
            var scope = r.GetTypeReference((TypeReferenceHandle)handle).ResolutionScope;
            if (scope.Kind == HandleKind.AssemblyReference)
            {
                return r.GetString(r.GetAssemblyReference((AssemblyReferenceHandle)scope).Name);
            }
            handle = scope;
        }
    }

    private static string Open(string type) => type.Split('<')[0];

    /// <summary>A member with its signature, the same way for a reference and for a definition.</summary>
    private static string Method(string name, MethodSignature<string> s) =>
        $"{(s.Header.IsInstance ? "" : "static ")}{s.ReturnType} {name}{(s.GenericParameterCount > 0 ? "`" + s.GenericParameterCount : "")}({string.Join(", ", s.ParameterTypes)})";

    private static SortedDictionary<string, SortedSet<string>> Asked(MetadataReader r, Func<string, bool> of)
    {
        var asked = new SortedDictionary<string, SortedSet<string>>(StringComparer.Ordinal);
        SortedSet<string> At(string type)
        {
            if (!asked.TryGetValue(type, out var set)) { asked[type] = set = new(StringComparer.Ordinal); }
            return set;
        }
        foreach (var handle in r.TypeReferences)
        {
            var home = Home(r, handle);
            if (of(home)) { At(home + "!" + Names.Of(r, handle)); }
        }
        foreach (var handle in r.MemberReferences)
        {
            var member = r.GetMemberReference(handle);
            var home = Home(r, member.Parent);
            if (!of(home)) { continue; }
            var name = r.GetString(member.Name);
            var text = member.GetKind() == MemberReferenceKind.Method
                ? Method(name, member.DecodeMethodSignature(new Names(), null))
                : member.DecodeFieldSignature(new Names(), null) + " " + name;
            At(home + "!" + Open(Names.Of(r, member.Parent))).Add(text);
        }
        return asked;
    }

    /// <summary>Which types all signatures take for values, those of variables too: a mix-up there ends the program.</summary>
    private static Dictionary<string, bool> Kinds(MetadataReader r)
    {
        var names = new Names();
        for (var i = 1; i <= r.GetTableRowCount(TableIndex.StandAloneSig); i++)
        {
            var signature = r.GetStandaloneSignature(MetadataTokens.StandaloneSignatureHandle(i));
            if (signature.GetKind() == StandaloneSignatureKind.LocalVariables) { signature.DecodeLocalSignature(names, null); }
        }
        foreach (var handle in r.MemberReferences)
        {
            var member = r.GetMemberReference(handle);
            if (member.GetKind() == MemberReferenceKind.Method) { member.DecodeMethodSignature(names, null); }
            else { member.DecodeFieldSignature(names, null); }
        }
        foreach (var handle in r.FieldDefinitions) { r.GetFieldDefinition(handle).DecodeSignature(names, null); }
        foreach (var handle in r.MethodDefinitions) { r.GetMethodDefinition(handle).DecodeSignature(names, null); }
        for (var i = 1; i <= r.GetTableRowCount(TableIndex.TypeSpec); i++)
        {
            r.GetTypeSpecification(MetadataTokens.TypeSpecificationHandle(i)).DecodeSignature(names, null);
        }
        return names.Values;
    }

    /// <summary>What an assembly has: its types with their members, and the type each comes from.</summary>
    private static void Had(string path, Dictionary<string, HashSet<string>> had, Dictionary<string, string> above)
    {
        using var file = new PEReader(File.OpenRead(path));
        if (!file.HasMetadata) { return; }
        var r = file.GetMetadataReader();
        var home = r.GetString(r.GetAssemblyDefinition().Name);
        foreach (var handle in r.TypeDefinitions)
        {
            var type = r.GetTypeDefinition(handle);
            var name = Names.Of(r, handle);
            var set = new HashSet<string>(StringComparer.Ordinal);
            foreach (var m in type.GetMethods())
            {
                var method = r.GetMethodDefinition(m);
                set.Add(Method(r.GetString(method.Name), method.DecodeSignature(new Names(), null)));
            }
            foreach (var f in type.GetFields())
            {
                var field = r.GetFieldDefinition(f);
                set.Add(field.DecodeSignature(new Names(), null) + " " + r.GetString(field.Name));
            }
            had[home + "!" + name] = set;
            if (!type.BaseType.IsNil)
            {
                var from = type.BaseType.Kind == HandleKind.TypeDefinition ? home : Home(r, type.BaseType);
                above[home + "!" + name] = (from.Length == 0 ? home : from) + "!" + Open(Names.Of(r, type.BaseType));
            }
        }
        // Types that have moved to another assembly are found there.
        foreach (var handle in r.ExportedTypes)
        {
            var type = r.GetExportedType(handle);
            if (type.Implementation.Kind != HandleKind.AssemblyReference) { continue; }
            var there = r.GetString(r.GetAssemblyReference((AssemblyReferenceHandle)type.Implementation).Name);
            var name = r.GetString(type.Namespace) + "." + r.GetString(type.Name);
            above[home + "!" + name] = there + "!" + name;
            had.TryAdd(home + "!" + name, new());
        }
    }

    private static void Patches(MetadataReader r)
    {
        foreach (var handle in r.CustomAttributes)
        {
            var attribute = r.GetCustomAttribute(handle);
            if (attribute.Constructor.Kind != HandleKind.MemberReference) { continue; }
            var of = Names.Of(r, r.GetMemberReference((MemberReferenceHandle)attribute.Constructor).Parent);
            if (!of.StartsWith("HarmonyLib.Harmony", StringComparison.Ordinal)) { continue; }
            var where = attribute.Parent.Kind switch
            {
                HandleKind.TypeDefinition => Names.Of(r, attribute.Parent),
                HandleKind.MethodDefinition => Where(r, (MethodDefinitionHandle)attribute.Parent),
                _ => attribute.Parent.Kind.ToString(),
            };
            var value = attribute.DecodeValue(new Names());
            static string Show(object? v) => v is ImmutableArray<CustomAttributeTypedArgument<string>> all
                ? "[" + string.Join(", ", all.Select(a => Show(a.Value))) + "]"
                : v?.ToString() ?? "null";
            Console.WriteLine($"  {of["HarmonyLib.".Length..]}({string.Join(", ", value.FixedArguments.Select(a => Show(a.Value)))})  on {where}");
        }
    }

    /// <summary>The methods that attributes name: (type, method).</summary>
    private static IEnumerable<(string Type, string Method)> Targets(MetadataReader r)
    {
        foreach (var handle in r.CustomAttributes)
        {
            var attribute = r.GetCustomAttribute(handle);
            if (attribute.Constructor.Kind != HandleKind.MemberReference) { continue; }
            var of = Names.Of(r, r.GetMemberReference((MemberReferenceHandle)attribute.Constructor).Parent);
            if (of != "HarmonyLib.HarmonyPatch") { continue; }
            var values = attribute.DecodeValue(new Names()).FixedArguments;
            if (values.Length >= 2 && values[0].Value is string type && values[1].Value is string method)
            {
                yield return (type.Split(',')[0], method);
            }
        }
    }

    private static string Where(MetadataReader r, MethodDefinitionHandle handle)
    {
        var method = r.GetMethodDefinition(handle);
        var parameters = method.GetParameters().Select(p => r.GetString(r.GetParameter(p).Name));
        return $"{Names.Of(r, method.GetDeclaringType())}.{r.GetString(method.Name)}({string.Join(", ", parameters)})";
    }

    private static int Main(string[] args)
    {
        if (args.Length == 0)
        {
            Console.Error.WriteLine("ApiUsage <mod.dll> [assembly ...] | <mod.dll> --against <folder>");
            return 2;
        }
        using var file = new PEReader(File.OpenRead(args[0]));
        var r = file.GetMetadataReader();
        if (args.Length == 3 && args[1] == "--against")
        {
            var (had, above) = (new Dictionary<string, HashSet<string>>(), new Dictionary<string, string>());
            foreach (var path in Directory.GetFiles(args[2], "*.dll").Order(StringComparer.Ordinal)) { Had(path, had, above); }
            var homes = had.Keys.Select(k => k.Split('!')[0]).ToHashSet();
            var (missing, all) = (0, 0);
            // Also names that no assembly in the folder has.
            foreach (var (type, members) in Asked(r, h => h.Length > 0 && !h.StartsWith("System", StringComparison.Ordinal)))
            {
                all += 1 + members.Count;
                if (!homes.Contains(type.Split('!')[0]) || !had.ContainsKey(type))
                {
                    Console.WriteLine($"{type}: the type and {members.Count} members");
                    missing += 1 + members.Count;
                    continue;
                }
                foreach (var member in members)
                {
                    var (at, found) = (type, false);
                    while (!found && had.TryGetValue(at, out var set))
                    {
                        found = set.Contains(member);
                        if (!above.TryGetValue(at, out at!)) { break; }
                    }
                    if (!found) { Console.WriteLine($"{type}: {member}"); missing++; }
                }
            }
            foreach (var (name, value) in Kinds(r))
            {
                var ours = had.Keys.FirstOrDefault(k => k.EndsWith("!" + name, StringComparison.Ordinal));
                // Types that have moved to another assembly are looked at there.
                if (ours is null || !above.TryGetValue(ours, out var from) || from.EndsWith("!" + name, StringComparison.Ordinal)) { continue; }
                if (value != (from is "System.Runtime!System.ValueType" or "System.Runtime!System.Enum"))
                {
                    Console.WriteLine($"{ours}: it should be {(value ? "a structure or an enumeration" : "a class")}");
                    missing++;
                }
            }
            foreach (var (type, method) in Targets(r))
            {
                all++;
                var there = had.FirstOrDefault(h => h.Key.EndsWith("!" + type, StringComparison.Ordinal)).Value;
                if (there is null || !there.Any(m => m.Contains($" {method}(") || m.Contains($"et_{method}(")))
                {
                    Console.WriteLine($"{type}: {method}, which is patched");
                    missing++;
                }
            }
            Console.WriteLine($"{missing} of {all} missing");
            return missing == 0 ? 0 : 1;
        }
        var wanted = args.Skip(1).ToHashSet();
        foreach (var (type, members) in Asked(r, h => wanted.Count == 0 ? h.Length > 0 : wanted.Contains(h)))
        {
            Console.WriteLine(type);
            foreach (var member in members) { Console.WriteLine("  " + member); }
        }
        Console.WriteLine("patches:");
        Patches(r);
        return 0;
    }
}
