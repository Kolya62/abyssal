// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using Microsoft.Xna.Framework;

namespace Abyssal.Bridge;

/// <summary>What kinds of things of the world there are. The numbers are the other side's.</summary>
public enum ThingKind : byte
{
    Item = 0,
    Component = 1,
    Character = 2,
    Limb = 3,
    Hull = 4,
    Structure = 5,
    /// <summary>Of an object the simulation has no thing for; it travels as nothing.</summary>
    None = 255,
}

/// <summary>A thing of the world by its number; <c>Part</c> is the component or the limb.</summary>
public readonly record struct Thing(ThingKind Kind, ulong Id, ushort Part);

/// <summary>An affliction by the place of its prefab, and how strong it is.</summary>
public readonly record struct Strength(int Prefab, float Amount);

/// <summary>The health of a character: for mods it is an object of its own.</summary>
public readonly record struct HealthOf(Thing Character);

/// <summary>The body of a character.</summary>
public readonly record struct BodyOf(Thing Character);

/// <summary>What an attack has done.</summary>
public sealed record Attack(object?[] Afflictions, float Damage);

/// <summary>An element of the content as text.</summary>
public readonly record struct ElementText(string Xml);

/// <summary>
/// Writes values the way the other side reads them (<c>abyssal-modding/src/csharp/wire.rs</c>): one byte for the
/// kind, then the value, numbers with the lowest byte first.
/// </summary>
public static class Wire
{
    private enum Tag : byte
    {
        Nothing = 0,
        False = 1,
        True = 2,
        Number = 3,
        Text = 4,
        Point = 5,
        Thing = 6,
        List = 7,
        Strength = 8,
        Bytes = 9,
        Health = 10,
        Body = 11,
        Attack = 12,
        Element = 13,
    }

    public static void Write(BinaryWriter to, object? value)
    {
        switch (value)
        {
            case null:
                to.Write((byte)Tag.Nothing);
                break;
            case bool flag:
                to.Write((byte)(flag ? Tag.True : Tag.False));
                break;
            case string text:
                to.Write((byte)Tag.Text);
                Block(to, Encoding.UTF8.GetBytes(text));
                break;
            case Vector2 at:
                to.Write((byte)Tag.Point);
                to.Write(at.X);
                to.Write(at.Y);
                break;
            case Thing { Kind: ThingKind.None }:
                to.Write((byte)Tag.Nothing);
                break;
            case Thing thing:
                to.Write((byte)Tag.Thing);
                to.Write((byte)thing.Kind);
                to.Write(thing.Id);
                to.Write(thing.Part);
                break;
            case Strength strength:
                to.Write((byte)Tag.Strength);
                to.Write(strength.Prefab);
                to.Write(strength.Amount);
                break;
            case HealthOf health:
                to.Write((byte)Tag.Health);
                Write(to, health.Character);
                break;
            case BodyOf body:
                to.Write((byte)Tag.Body);
                Write(to, body.Character);
                break;
            case Attack attack:
                to.Write((byte)Tag.Attack);
                Write(to, attack.Afflictions);
                to.Write(attack.Damage);
                break;
            case ElementText element:
                to.Write((byte)Tag.Element);
                Block(to, Encoding.UTF8.GetBytes(element.Xml));
                break;
            case byte[] bytes:
                to.Write((byte)Tag.Bytes);
                Block(to, bytes);
                break;
            case IReadOnlyCollection<object?> list:
                to.Write((byte)Tag.List);
                to.Write(list.Count);
                foreach (var one in list) { Write(to, one); }
                break;
            case Enum or IConvertible:
                to.Write((byte)Tag.Number);
                to.Write(Convert.ToDouble(value, System.Globalization.CultureInfo.InvariantCulture));
                break;
            default:
                throw new ArgumentException($"{value.GetType()} cannot be passed on");
        }
    }

    public static object? Read(BinaryReader from)
    {
        var tag = (Tag)from.ReadByte();
        switch (tag)
        {
            case Tag.Nothing: return null;
            case Tag.False: return false;
            case Tag.True: return true;
            case Tag.Number: return from.ReadDouble();
            case Tag.Text: return Encoding.UTF8.GetString(from.ReadBytes(from.ReadInt32()));
            case Tag.Point: return new Vector2(from.ReadSingle(), from.ReadSingle());
            case Tag.Thing: return new Thing((ThingKind)from.ReadByte(), from.ReadUInt64(), from.ReadUInt16());
            case Tag.Strength: return new Strength(from.ReadInt32(), from.ReadSingle());
            case Tag.Bytes: return from.ReadBytes(from.ReadInt32());
            case Tag.Health: return new HealthOf((Thing)Read(from)!);
            case Tag.Body: return new BodyOf((Thing)Read(from)!);
            case Tag.Attack: return new Attack(Read(from) as object?[] ?? [], from.ReadSingle());
            case Tag.Element: return new ElementText(Encoding.UTF8.GetString(from.ReadBytes(from.ReadInt32())));
            case Tag.List:
                var list = new object?[from.ReadInt32()];
                for (var i = 0; i < list.Length; i++) { list[i] = Read(from); }
                return list;
            default: throw new InvalidDataException($"no value begins with {tag}");
        }
    }

    private static void Block(BinaryWriter to, byte[] bytes)
    {
        to.Write(bytes.Length);
        to.Write(bytes);
    }

    /// <summary>A request: what is wanted, and the values it needs.</summary>
    public static byte[] Pack(string what, IReadOnlyCollection<object?> values)
    {
        using var memory = new MemoryStream();
        using var writer = new BinaryWriter(memory);
        Write(writer, what);
        Write(writer, values);
        return memory.ToArray();
    }

    public static byte[] Pack(object? value)
    {
        using var memory = new MemoryStream();
        using var writer = new BinaryWriter(memory);
        Write(writer, value);
        return memory.ToArray();
    }

    public static (string What, object?[] Values) Unpack(byte[] request)
    {
        using var reader = new BinaryReader(new MemoryStream(request, false));
        var what = Read(reader) as string ?? throw new InvalidDataException("a request without a name");
        return (what, Read(reader) as object?[] ?? []);
    }
}
