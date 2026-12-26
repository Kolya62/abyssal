// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using Abyssal.Bridge;
using Barotrauma;
using Barotrauma.Items.Components;
using Microsoft.Xna.Framework;

namespace Abyssal.Compat;

/// <summary>
/// The things of the simulation as objects: one object for each thing as long as it lives, so that mods can compare and
/// keep them. Everything they say comes from the simulation (<see cref="Ask"/>).
/// </summary>
internal static class Sim
{
    private static readonly Dictionary<Thing, object> known = new();

    /// <summary>The items the mods have been given in this call: only into these can they have written, or into ones they keep.</summary>
    private static readonly HashSet<Item> given = new();

    /// <summary>How many calls of the simulation are under way: what a mod does may make it call again.</summary>
    public static int Calls;

    /// <summary>Asks the simulation about a thing.</summary>
    public static object? Ask(string what, params object?[] values) => Bridge.Game.Ask(what, values);

    /// <summary>The object of a thing. An unknown kind has none.</summary>
    public static object? Object(Thing thing)
    {
        if (known.TryGetValue(thing, out var found))
        {
            if (found is Item item) { given.Add(item); }
            return found;
        }
        object? made = thing.Kind switch
        {
            ThingKind.Item => new Item(thing),
            ThingKind.Character => new Character(thing),
            ThingKind.Hull => new Hull(thing),
            // A character makes its limbs itself.
            ThingKind.Limb => Of<Character>(thing with { Kind = ThingKind.Character, Part = 0 })
                ?.AnimController.Limbs.FirstOrDefault(l => l.Thing == thing),
            ThingKind.Component => Component(thing),
            _ => null,
        };
        if (made is not null) { known[thing] = made; }
        if (made is Item fresh) { given.Add(fresh); }
        return made;
    }

    /// <summary>An object that was made elsewhere is that of its thing from now on.</summary>
    public static T Keep<T>(Thing thing, T made) where T : class
    {
        known[thing] = made;
        return made;
    }

    private static ItemComponent Component(Thing thing)
    {
        var item = Of<Item>(thing with { Kind = ThingKind.Item, Part = 0 })!;
        var name = Text(Ask("component.name", thing));
        return ItemComponent.Make(name, item, thing);
    }

    /// <summary>The value as an object of the wanted type, if it is a thing.</summary>
    public static T? Of<T>(object? value) where T : class => value switch
    {
        Thing thing => Object(thing) as T,
        _ => value as T,
    };

    public static List<T> All<T>(object? values) where T : class =>
        values is object?[] all ? all.Select(Of<T>).OfType<T>().ToList() : [];

    public static float Number(object? value) => value is double number ? (float)number : 0.0f;
    public static bool Flag(object? value) => value is true;
    public static string Text(object? value) => value as string ?? "";
    public static Rectangle Box(object? value) => value is object?[] { Length: 4 } of
        ? new((int)Number(of[0]), (int)Number(of[1]), (int)Number(of[2]), (int)Number(of[3])) : default;
    public static Vector2 Point(object? value) => value is Vector2 at ? at : Vector2.Zero;

    /// <summary>What the simulation calls an object of ours.</summary>
    public static object? Id(object? of) => of switch
    {
        Entity entity => entity.Thing,
        Limb limb => limb.Thing,
        ItemComponent component => component.Thing,
        Identifier identifier => identifier.Value,
        Affliction affliction => new Strength(affliction.Prefab.Index, affliction.Strength),
        // One that was never filled in has no list.
        AttackResult result => new Bridge.Attack(Strengths(result.Afflictions ?? []), result.Damage),
        IEnumerable<Affliction> all => Strengths(all),
        Barotrauma.Networking.ChatMessage line => new object?[] { line.SenderName, line.Text, (double)line.Type, line.Sender?.Thing },
        _ => of,
    };

    /// <summary>Calls code of a mod. What goes wrong is written down, and the others go on.</summary>
    public static void Guard(Action act, string where)
    {
        try { act(); }
        catch (Exception e)
        {
            var inner = e is System.Reflection.TargetInvocationException { InnerException: { } cause } ? cause : e;
            Ask("log", $"[C# ERROR] in {where}: {inner}", true);
        }
    }

    /// <summary>Afflictions as they are now: what mods are given may be written to.</summary>
    public static object?[] Strengths(IEnumerable<Affliction> all) => all.Select(Id).ToArray();

    /// <summary>A round is over: nothing of it is remembered.</summary>
    public static void Forget()
    {
        known.Clear();
        given.Clear();
        Character.CharacterList.Clear();
        Item.ItemList.Clear();
        Hull.HullList.Clear();
    }

    /// <summary>
    /// Fills in the fields mods read directly. The simulation says what has changed since the last time: characters
    /// as (thing, room, team, dead, ragdolled, afflictions), items as (thing, condition, tags), and what has gone.
    /// </summary>
    public static void Refresh(object?[] news)
    {
        foreach (var gone in (object?[])news[0]!)
        {
            if (gone is Thing thing && known.Remove(thing, out var old) && old is Entity entity)
            {
                entity.Removed = true;
                if (entity is Character character) { Character.CharacterList.Remove(character); }
                if (entity is Item item) { Item.ItemList.Remove(item); }
            }
        }
        foreach (object?[] now in ((object?[])news[1]!).Cast<object?[]>())
        {
            if (Of<Character>(now[0]) is not { } character) { continue; }
            if (!Character.CharacterList.Contains(character))
            {
                Character.CharacterList.Add(character);
                foreach (var hook in Barotrauma.Plugins.Plugin.Called<PluginOnCharacterCreated>()) { Guard(() => hook(character), "a hook for a new character"); }
            }
            character.CurrentHull = Of<Hull>(now[1]);
            character.teamID = (CharacterTeamType)(int)Number(now[2]);
            character.isDead = Flag(now[3]);
            character.IsRagdolled = Flag(now[4]);
            // Only when they have changed.
            if (now[5] is object?[] afflictions) { character.CharacterHealth.Tell(afflictions); }
        }
        foreach (object?[] now in ((object?[])news[2]!).Cast<object?[]>())
        {
            var isNew = now[0] is Thing thing && !known.ContainsKey(thing);
            if (Of<Item>(now[0]) is not { } item) { continue; }
            if (isNew) { Item.ItemList.Add(item); }
            // What a mod has written and nobody has fetched yet stays.
            var wrote = item.condition != item.told;
            item.told = Number(now[1]);
            if (!wrote || isNew) { item.condition = item.told; }
            if (now[2] is string tags) { item.Tell(tags); }
        }
    }

    /// <summary>
    /// What mods have written into fields, for the simulation: (thing, field, value). There are thousands of items and
    /// many calls in a tick: after most calls only the items the mods were given are looked at, and all of them once a tick.
    /// </summary>
    public static List<object?> Written(bool all)
    {
        var written = new List<object?>();
        if (Camera.Only.Shake != 0.0f)
        {
            written.Add(new object?[] { null, "shake", Camera.Only.Shake });
            Camera.Only.Shake = 0.0f;
        }
        if (Character.DisableControls)
        {
            written.Add(new object?[] { null, "disable_controls", true });
            Character.DisableControls = false;
        }
        foreach (var item in all ? (IEnumerable<Item>)Item.ItemList : given)
        {
            if (item.condition != item.told)
            {
                written.Add(new object?[] { item.Thing, "condition", item.condition });
                item.told = item.condition;
            }
        }
        // The call around this one is not over yet.
        if (Calls <= 1) { given.Clear(); }
        return written;
    }
}
