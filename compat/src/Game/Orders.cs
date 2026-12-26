// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using Abyssal.Compat;
using Barotrauma.Items.Components;
using Barotrauma.Networking;

namespace Barotrauma
{
    public enum OrderCategory { Emergency, Movement, Power, Maintenance, Operate }

    /// <summary>A kind of order.</summary>
    public class OrderPrefab : Prefab
    {
        public enum OrderTargetType { Entity, Position, WallSection }

        public static readonly PrefabCollection<OrderPrefab> Prefabs = new();
        public static readonly Identifier DismissalIdentifier = "dismissed".ToIdentifier();

        public readonly OrderCategory? Category;
        public readonly LocalizedString Name;
        public readonly ImmutableArray<Identifier> Options;
        private readonly string[] optionNames;
        public readonly bool MustSetTarget;
        public readonly bool Hidden;
        public bool TraitorModeOnly;
        private readonly string component;
        private readonly ImmutableArray<Identifier> targets;

        // (identifier, name, category, options, their names, needs a target, hidden, for traitors, component, target items, kind of target)
        private OrderPrefab(object?[] of) : base(Sim.Text(of[0]).ToIdentifier())
        {
            Name = Sim.Text(of[1]);
            Category = Enum.TryParse<OrderCategory>(Sim.Text(of[2]), true, out var category) ? category : null;
            Options = Words(of[3]).Select(w => w.ToIdentifier()).ToImmutableArray();
            optionNames = Words(of[4]);
            (MustSetTarget, Hidden, TraitorModeOnly) = (Sim.Flag(of[5]), Sim.Flag(of[6]), Sim.Flag(of[7]));
            component = Sim.Text(of[8]);
            targets = Words(of[9]).Select(w => w.ToIdentifier()).ToImmutableArray();
            TargetType = (OrderTargetType)(int)Sim.Number(of[10]);
        }
        private static string[] Words(object? list) => (list as object?[] ?? []).Select(Sim.Text).ToArray();

        internal static void Load() =>
            Prefabs.Fill((Sim.Ask("orders") as object?[] ?? []).OfType<object?[]>().Select(o => new OrderPrefab(o)).ToList());

        public OrderTargetType TargetType { get; }
        public bool HasOptions => Options.Length > 1;
        public bool IsDismissal => Identifier == DismissalIdentifier;
        public bool IsIgnoreOrder => Identifier.Value is "ignorethis" or "unignorethis";
        public bool IsDeconstructOrder => Identifier.Value is "deconstructthis" or "dontdeconstructthis";

        public LocalizedString GetOptionName(Identifier id) =>
            Options.IndexOf(id) is var i and >= 0 && i < optionNames.Length ? optionNames[i] : "";
        public LocalizedString GetOptionName(string id) => GetOptionName(id.ToIdentifier());

        public ItemComponent? GetTargetItemComponent(Item item) =>
            component.Length == 0 ? null : item.Components.Find(c => c.Name.Equals(component, StringComparison.OrdinalIgnoreCase));
        public List<Item> GetMatchingItems(
            Submarine? submarine, bool mustBelongToPlayerSubOrOutpost, CharacterTeamType? requiredTeam = null, Character? interactableFor = null,
            Identifier orderOption = default) => Item.ItemList
            .Where(i => submarine is null || i.Submarine == submarine)
            .Where(i => targets.Length > 0 ? targets.Contains(i.Prefab.Identifier) || targets.Any(i.HasTag) : GetTargetItemComponent(i) is not null)
            .ToList();

        public Order CreateInstance(OrderTargetType targetType, Character? orderGiver = null) => new(this, default, null, null, orderGiver);
    }

    /// <summary>An order that was given, or is to be.</summary>
    public class Order
    {
        public readonly OrderPrefab Prefab;
        public readonly Identifier Option;
        public readonly int ManualPriority;
        public readonly Entity? TargetEntity;
        public readonly ItemComponent? TargetItemComponent;
        public readonly Character? OrderGiver;

        public Order(OrderPrefab prefab, Entity? targetEntity, ItemComponent? targetItem, Character? orderGiver = null) :
            this(prefab, default, targetEntity, targetItem, orderGiver) { }
        public Order(OrderPrefab prefab, Identifier option, Entity? targetEntity, ItemComponent? targetItem, Character? orderGiver = null) :
            this(prefab, option, targetEntity, targetItem, orderGiver, 0) { }
        private Order(OrderPrefab prefab, Identifier option, Entity? target, ItemComponent? component, Character? giver, int priority) =>
            (Prefab, Option, TargetEntity, TargetItemComponent, OrderGiver, ManualPriority) = (prefab, option, target, component, giver, priority);

        public Identifier Identifier => Prefab.Identifier;
        public LocalizedString Name => Prefab.Name;
        public bool IsDismissal => Prefab.IsDismissal;

        public Order WithOption(Identifier option) => new(Prefab, option, TargetEntity, TargetItemComponent, OrderGiver, ManualPriority);
        public Order WithManualPriority(int newPriority) => new(Prefab, Option, TargetEntity, TargetItemComponent, OrderGiver, newPriority);
        public Order WithOrderGiver(Character? orderGiver) => new(Prefab, Option, TargetEntity, TargetItemComponent, orderGiver, ManualPriority);
        public Order WithTargetEntity(Entity? entity) => new(Prefab, Option, entity, TargetItemComponent, OrderGiver, ManualPriority);

        public string GetChatMessage(
            string targetCharacterName, string targetRoomName, bool givingOrderToSelf, Identifier orderOption = default, bool isNewOrder = true) =>
            orderOption.IsEmpty ? Name.Value : $"{Name.Value}: {Prefab.GetOptionName(orderOption).Value}";

        internal static void Give(Character? character, Order order) => Sim.Ask(
            "order.give", character?.Thing, order.Identifier.Value, order.Option.Value, order.TargetEntity?.Thing, order.OrderGiver?.Thing,
            order.ManualPriority);

        internal static List<Order> Of(Character character) =>
            (Sim.Ask("character.orders", character.Thing) as object?[] ?? []).OfType<object?[]>()
                .Where(o => OrderPrefab.Prefabs.ContainsKey(Sim.Text(o[0])))
                .Select(o => new Order(
                    OrderPrefab.Prefabs[Sim.Text(o[0])], Sim.Text(o[1]).ToIdentifier(), Sim.Of<Entity>(o[2]), null, Sim.Of<Character>(o[3]), (int)Sim.Number(o[4])))
                .ToList();
    }

    // --- the interface ---

    public class ChatBox
    {
        public void AddMessage(ChatMessage message) =>
            Sim.Ask("chat", message.SenderName, message.Text, message.Type, null, null);
    }

    public abstract class Screen
    {
        internal static readonly GameScreen Game = new();
        public static Screen? Selected => Game;
        public virtual Camera Cam => Camera.Only;
    }
    public class GameScreen : Screen { }

    /// <summary>What the player does with mouse and keys. Read once a tick.</summary>
    public static class PlayerInput
    {
        private static object?[] now = [];
        private static bool Is(int i) => Sim.Flag(now.ElementAtOrDefault(i));

        // (mouse, left just down, left held, left just up, right just down, right held, right just up, wheel, keys)
        internal static void Read() => now = Sim.Ask("input") as object?[] ?? [];

        public static Microsoft.Xna.Framework.Vector2 MousePosition => Sim.Point(now.ElementAtOrDefault(0));
        public static bool PrimaryMouseButtonDown() => Is(1);
        public static bool PrimaryMouseButtonHeld() => Is(2);
        public static bool PrimaryMouseButtonReleased() => Is(3);
        public static bool PrimaryMouseButtonClicked() => Is(3);
        public static bool SecondaryMouseButtonDown() => Is(4);
        public static bool SecondaryMouseButtonHeld() => Is(5);
        public static bool SecondaryMouseButtonReleased() => Is(6);
        public static bool SecondaryMouseButtonClicked() => Is(6);
        public static int ScrollWheelSpeed => (int)Sim.Number(now.ElementAtOrDefault(7));
        public static bool MouseWheelUpClicked() => ScrollWheelSpeed > 0;
        public static bool MouseWheelDownClicked() => ScrollWheelSpeed < 0;
        public static Microsoft.Xna.Framework.Input.KeyboardState GetKeyboardState =>
            new((now.ElementAtOrDefault(8) as object?[] ?? []).Select(k => (Microsoft.Xna.Framework.Input.Keys)(int)Sim.Number(k)).ToHashSet());
        public static bool KeyDown(Microsoft.Xna.Framework.Input.Keys key) => GetKeyboardState.IsKeyDown(key);
    }

    public static class SoundPlayer
    {
        public static Sounds.SoundChannel? PlaySound(
            Sounds.Sound sound, Microsoft.Xna.Framework.Vector2 position, float? volume = null, float? range = null, float? freqMult = null,
            Hull? hullGuess = null, bool ignoreMuffling = false, bool forceMuffling = false)
        {
            Sim.Ask("sound.play", sound.File, position, volume ?? sound.BaseGain, range ?? sound.BaseFar, freqMult ?? 1.0f);
            return new();
        }
    }
}

namespace Barotrauma.Sounds
{
    public class Sound
    {
        internal readonly string File;
        internal Sound(string file) => File = file;

        public string Filename => File;
        public float BaseGain = 1.0f;
        public float BaseNear = 100.0f, BaseFar = 3000.0f;
    }

    public class SoundChannel
    {
        public bool IsPlaying => false;
        public void FadeOutAndDispose() { }
        public void Dispose() { }
    }

    public class SoundManager
    {
        public Sound LoadSound(string filename, bool stream = false) => new(filename);
    }
}

namespace Barotrauma.Networking
{
    public interface INetSerializable { }

    public interface IClientSerializable : INetSerializable
    {
#if CLIENT
        void ClientEventWrite(IWriteMessage msg, NetEntityEvent.IData? extraData = null);
#else
        void ServerEventRead(IReadMessage msg, Client c);
#endif
    }

    public interface IServerSerializable : INetSerializable
    {
#if CLIENT
        void ClientEventRead(IReadMessage msg, float sendingTime);
#else
        void ServerEventWrite(IWriteMessage msg, Client c, NetEntityEvent.IData? extraData = null);
#endif
    }

    public abstract class NetEntityEvent
    {
        public interface IData { }
    }
}
