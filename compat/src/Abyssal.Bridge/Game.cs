// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;

namespace Abyssal.Bridge;

/// <summary>
/// The way to the simulation and back. Either side asks with one block of bytes and gets one back; what is in
/// them is in <see cref="Wire"/>. All of it happens on the thread of the simulation.
/// </summary>
public static unsafe class Game
{
    // A player who hosts a server runs the mods of both in one program, each on a thread of its own: what belongs to a
    // side belongs to its thread.

    /// <summary>What a request of the simulation's calls. Set by the assembly that stands for the game.</summary>
    [ThreadStatic] public static Func<string, object?[], object?>? Answer;

    private static delegate* unmanaged<byte*, int, byte**, int> ask;
    /// <summary>The last answer: the simulation reads it before it asks again.</summary>
    [ThreadStatic] private static byte[]? given;
    [ThreadStatic] private static GCHandle pinned;

    /// <summary>Asks the simulation for something or tells it to do something.</summary>
    public static object? Ask(string what, params object?[] values)
    {
        if (ask is null) { throw new InvalidOperationException("the game is not there"); }
        var request = Wire.Pack(what, values);
        byte[] answer;
        fixed (byte* bytes = request)
        {
            byte* back;
            var length = ask(bytes, request.Length, &back);
            answer = new ReadOnlySpan<byte>(back, length).ToArray();
        }
        using var reader = new BinaryReader(new MemoryStream(answer, false));
        return Wire.Read(reader);
    }

    /// <summary>Loads the assembly that answers for one side of the game; its class <c>Mods</c> connects itself.</summary>
    private static object? Load(string assembly)
    {
        var mods = Assembly.Load(assembly).GetType("Abyssal.Compat.Mods", true)!;
        return mods.GetMethod("Connect")!.Invoke(null, null);
    }

    /// <summary>The first call of the simulation: how it is asked.</summary>
    [UnmanagedCallersOnly]
    public static void Connect(delegate* unmanaged<byte*, int, byte**, int> how) => ask = how;

    /// <summary>
    /// A request of the simulation. The answer is a list: whether it went well, then the value, or what went
    /// wrong. No exception may leave this method.
    /// </summary>
    [UnmanagedCallersOnly]
    public static int Request(byte* bytes, int length, byte** answer)
    {
        byte[] packed;
        try
        {
            var (what, values) = Wire.Unpack(new ReadOnlySpan<byte>(bytes, length).ToArray());
            var value = what switch
            {
                // For tests of the bridge itself: the way there and back again.
                "bridge.echo" => Ask(what, values),
                "bridge.load" => Load((string)values[0]!),
                _ => Answer?.Invoke(what, values),
            };
            packed = Wire.Pack(new object?[] { true, value });
        }
        catch (Exception e)
        {
            packed = Wire.Pack(new object?[] { false, e.ToString() });
        }
        if (pinned.IsAllocated) { pinned.Free(); }
        given = packed;
        pinned = GCHandle.Alloc(given, GCHandleType.Pinned);
        *answer = (byte*)pinned.AddrOfPinnedObject();
        return given.Length;
    }
}
