// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using System.Xml.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Barotrauma.Items.Components;
using Microsoft.Xna.Framework;

namespace Barotrauma
{
    public partial class Item : MapEntity, ISerializableEntity
    {
        public static readonly List<Item> ItemList = new();

        // Mods read and write it directly: `Sim.Refresh` and `Sim.Written`.
        internal float condition;
        /// <summary>What the simulation has said last.</summary>
        internal float told;
        /// <summary>To be read only: what mods add to it is not told to the simulation.</summary>
        internal readonly HashSet<Identifier> tags = new();

        private List<ItemComponent>? components;

        /// <summary>Its solid body; <c>null</c>: it has none. A field of the game, so it is filled in at once.</summary>
        public PhysicsBody? body;

        public StatusEffectEnumerable GetStatusEffectsOfType(ActionType type) => new(null);
        /// <summary>Events of plugins do not travel yet: alone nobody has to hear of them.</summary>
        public void CreateClientEvent<T>(T ic) where T : ItemComponent, Networking.IClientSerializable { }
        public void CreateServerEvent<T>(T ic) where T : ItemComponent, Networking.IServerSerializable { }

        internal Item(Thing thing) : base(thing)
        {
            Prefab = ItemPrefab.At((int)Sim.Number(Sim.Ask("item.prefab", thing)))!;
            body = Sim.Flag(Sim.Ask("body.there", thing)) ? new(this) : null;
        }

        public ItemPrefab Prefab { get; }

        internal void Tell(string list)
        {
            tags.Clear();
            tags.UnionWith(list.Split(',', StringSplitOptions.RemoveEmptyEntries).ToIdentifiers());
        }

        public string Description
        {
            get => Sim.Text(Sim.Ask("get", Thing, "description"));
            set => Sim.Ask("set", Thing, "description", value);
        }

        public float Condition
        {
            get => Sim.Number(Sim.Ask("get", Thing, "condition"));
            set
            {
                Sim.Ask("set", Thing, "condition", value);
                condition = told = value;
            }
        }
        public string Tags
        {
            get => Sim.Text(Sim.Ask("item.tags", Thing));
            set
            {
                Sim.Ask("item.set_tags", Thing, value);
                Tell(value);
            }
        }
        public string DescriptionTag
        {
            get => Sim.Text(Sim.Ask("get", Thing, "descriptiontag"));
            set => Sim.Ask("set", Thing, "descriptiontag", value);
        }

        public Inventory? ParentInventory => Inventory.Of(Sim.Ask("item.holder", Thing));
        public ItemInventory? OwnInventory =>
            Sim.Flag(Sim.Ask("inventory.there", Thing)) ? Inventory.Of(Thing) as ItemInventory : null;
        public Entity? GetRootInventoryOwner() => Sim.Of<Entity>(Sim.Ask("item.root", Thing)) ?? this;

        public List<ItemComponent> Components => components ??= Sim.All<ItemComponent>(Sim.Ask("components", Thing));
        public T? GetComponent<T>() where T : ItemComponent
        {
            var found = Components.OfType<T>().FirstOrDefault();
            found?.Refresh();
            return found;
        }

        public bool HasTag(Identifier tag) => Sim.Flag(Sim.Ask("item.has_tag", Thing, tag.Value));
        public bool HasTag(string tag) => HasTag(tag.ToIdentifier());
        public void AddTag(string tag)
        {
            Sim.Ask("item.add_tag", Thing, tag);
            tags.Add(tag.ToIdentifier());
        }
        public void AddTag(Identifier tag) => AddTag(tag.Value);

        public void Drop(
            Character? dropper, bool createNetworkEvent = true, bool setTransform = true, bool ignoreStuckInHand = false) =>
            Sim.Ask("item.drop", Thing, dropper?.Thing);
        public void SendSignal(string signal, string connectionName) =>
            Sim.Ask("item.signal", Thing, connectionName, signal);
        public void SendSignal(Signal signal, string connectionName) => Sim.Ask(
            "item.signal", Thing, connectionName, signal.value, signal.sender?.Thing, signal.source?.Thing, signal.power,
            signal.strength, signal.stepsTaken);
        public void SendSignal(Signal signal, Connection connection) => SendSignal(signal, connection.Name);

        private List<Connection>? connections;
        /// <summary>Its places for wires; <c>null</c>: it has none.</summary>
        public List<Connection>? Connections
        {
            get
            {
                connections ??= Connection.Of(this);
                return connections.Count > 0 ? connections : null;
            }
        }
        public float Speed => Sim.Number(Sim.Ask("get", Thing, "speed"));
        public float MaxCondition => Sim.Number(Sim.Ask("get", Thing, "maxcondition"));

        // Patched by mods; the simulation calls the patches.
        public void Use(
            float deltaTime, Character? user = null, Limb? targetLimb = null, Entity? useTarget = null,
            Character? userForOnUsedEvent = null) { }
        public void ApplyTreatment(Character user, Character character, Limb targetLimb) { }
        public bool IsStuckInHandSlot => Sim.Flag(Sim.Ask("item.stuck", Thing));

        public override string ToString() => $"{Name} (ID: {ID})";
    }

    public class ItemPrefab : Prefab
    {
        public static readonly PrefabCollection<ItemPrefab> Prefabs = new();
        private static List<ItemPrefab> all = [];
        internal readonly int Index;
        private ContentXElement? element;

        // Mods change them; `Changed` tells the simulation once the mods have loaded.
        internal int maxStackSize;
        internal int maxStackSizeCharacterInventory;
        internal int maxStackSizeHoldableOrWearableInventory;
        private (int, int, int) told;

        // (identifier, name, three sizes of a stack, its package, its file)
        private ItemPrefab(int index, object?[] of) : base(Sim.Text(of[0]).ToIdentifier(), FileOf(of))
        {
            Index = index;
            Name = Sim.Text(of[1]);
            maxStackSize = (int)Sim.Number(of[2]);
            maxStackSizeCharacterInventory = (int)Sim.Number(of[3]);
            maxStackSizeHoldableOrWearableInventory = (int)Sim.Number(of[4]);
            told = Sizes;
        }

        private static ContentFile? FileOf(object?[] of) =>
            of.Length > 6 && of[5] is double package && ContentPackageManager.EnabledPackages.Packages.ElementAtOrDefault((int)package) is { } from
                ? new(from, new(Sim.Text(of[6]), from)) : null;

        private (int, int, int) Sizes =>
            (maxStackSize, maxStackSizeCharacterInventory, maxStackSizeHoldableOrWearableInventory);

        internal static void Load(object?[] prefabs)
        {
            all = prefabs.Select((of, i) => new ItemPrefab(i, (object?[])of!)).ToList();
            Prefabs.Fill(all);
        }

        internal static ItemPrefab? At(int index) => index >= 0 && index < all.Count ? all[index] : null;

        internal static void Changed()
        {
            foreach (var prefab in all.Where(p => p.told != p.Sizes))
            {
                prefab.told = prefab.Sizes;
                var (every, character, holdable) = prefab.told;
                Sim.Ask("prefab.stack", prefab.Index, every, character, holdable);
            }
        }

        public LocalizedString Name { get; }
        public int MaxStackSize => maxStackSize;
        public int MaxStackSizeCharacterInventory => Own(maxStackSizeCharacterInventory);
        public int MaxStackSizeHoldableOrWearableInventory => Own(maxStackSizeHoldableOrWearableInventory);
        private int Own(int size) => size < 0 ? maxStackSize : size;

        public ContentXElement ConfigElement =>
            element ??= new(XElement.Parse(Sim.Text(Sim.Ask("prefab.element", Index))));

        public static ItemPrefab? Find(string? name, Identifier identifier) =>
            Prefabs.TryGet(identifier, out var found) ? found : all.Find(p => name is not null && p.Name.Value == name);
        public static ItemPrefab? GetItemPrefab(string identifierOrName) =>
            Find(identifierOrName, identifierOrName.ToIdentifier());
    }

    public class FabricationRecipe
    {
        public ItemPrefab? TargetItem { get; internal set; }
    }

    /// <summary>The slots of a character or an item.</summary>
    public class Inventory
    {
        public class SlotReference
        {
            public Inventory? ParentInventory;
            public Item? Item;
            public int SlotIndex;

            // Patched by mods. Tooltips are the interface's own here.
            public void RefreshTooltip() { }
        }

        private static readonly Dictionary<Entity, Inventory> known = new();

        public readonly Entity Owner;

        private protected Inventory(Entity owner) => Owner = owner;

        internal static Inventory? Of(object? owner)
        {
            var entity = Sim.Of<Entity>(owner);
            switch (entity)
            {
                case Character character:
                    return character.Inventory;
                case Item item:
                    if (!known.TryGetValue(item, out var found)) { known[item] = found = new ItemInventory(item); }
                    return found;
                default:
                    return null;
            }
        }

        internal static void Forget() => known.Clear();

        /// <summary>What is in it, each once. A copy: it may change while a mod goes through it.</summary>
        public IEnumerable<Item> AllItems => Sim.All<Item>(Sim.Ask("inventory.items", Owner.Thing));
        public IEnumerable<Item> AllItemsMod => AllItems;

        public Item? GetItemAt(int index) => Sim.Of<Item>(Sim.Ask("inventory.at", Owner.Thing, index));
        public int FindIndex(Item? item) =>
            item is null ? -1 : (int)Sim.Number(Sim.Ask("inventory.index", Owner.Thing, item.Thing));
        public virtual bool IsFull(bool takeStacksIntoAccount = false) =>
            Sim.Flag(Sim.Ask("inventory.full", Owner.Thing, takeStacksIntoAccount));

        public Item? FindItemByIdentifier(Identifier identifier, bool recursive = false) =>
            FindItem(i => i.Prefab.Identifier == identifier, recursive);
        public Item? FindItemByTag(Identifier tag, bool recursive = false) => FindItem(i => i.HasTag(tag), recursive);
        public Item? FindItem(Func<Item, bool> predicate, bool recursive)
        {
            foreach (var item in AllItems)
            {
                if (predicate(item)) { return item; }
                if (recursive && item.OwnInventory?.FindItem(predicate, true) is { } inside) { return inside; }
            }
            return null;
        }

        public virtual bool TryPutItem(
            Item item, Character? user, IEnumerable<InvSlotType>? allowedSlots = null, bool createNetworkEvent = true,
            bool ignoreCondition = false, bool triggerOnInsertedEffects = true, bool ignoreIsStuckInHandSlot = false,
            bool allowReplacingIntactLimb = false) =>
            Sim.Flag(Sim.Ask(
                "inventory.put", Owner.Thing, item.Thing, null, user?.Thing,
                allowedSlots?.Select(s => (object?)s).ToArray()));

        public virtual bool TryPutItem(
            Item item, int i, bool allowSwapping, bool allowCombine, Character? user, bool createNetworkEvent = true,
            bool ignoreCondition = false, bool triggerOnInsertedEffects = true, bool ignoreIsStuckInHandSlot = false,
            bool allowReplacingIntactLimb = false) =>
            Sim.Flag(Sim.Ask("inventory.put", Owner.Thing, item.Thing, i, user?.Thing, null));

        // Patched by mods. The interface draws slots by itself.
        public static void DrawSlot(
            Microsoft.Xna.Framework.Graphics.SpriteBatch spriteBatch, Inventory inventory, VisualSlot slot, Item item,
            int slotIndex, bool drawItem = true, InvSlotType type = InvSlotType.Any) { }

        public virtual void RemoveItem(Item item) => Sim.Ask("item.drop", item.Thing, null);
    }

    public class ItemInventory : Inventory
    {
        internal ItemInventory(Item owner) : base(owner) { }
    }

    public class CharacterInventory : Inventory
    {
        private InvSlotType[]? types;

        internal CharacterInventory(Character owner) : base(owner) { }

        public InvSlotType[] SlotTypes => types ??=
            (Sim.Ask("inventory.slots", Owner.Thing) as object?[] ?? []).Select(s => (InvSlotType)(int)Sim.Number(s)).ToArray();

        public Item? GetItemInLimbSlot(InvSlotType limbSlot)
        {
            var index = Array.IndexOf(SlotTypes, limbSlot);
            return index < 0 ? null : GetItemAt(index);
        }

        public bool IsInLimbSlot(Item item, InvSlotType limbSlot) =>
            SlotTypes.Where((type, i) => type == limbSlot && GetItemAt(i) == item).Any();

        // Patched by mods; the simulation calls the patches.
        public bool CanBePutInSlot(Item item, int i, bool ignoreCondition = false, bool allowReplacingIntactLimb = false) =>
            Sim.Flag(Sim.Ask("inventory.fits", Owner.Thing, item.Thing, i));
    }

    public class VisualSlot
    {
        public Rectangle Rect;
        public Vector2 DrawOffset;
    }

    /// <summary>An effect of the content, made by a mod of an element of its own.</summary>
    public class StatusEffect
    {
        internal readonly XElement Element;
        public IEnumerable<Explosion> Explosions => [];

        protected StatusEffect(ContentXElement element, string parentDebugName) => Element = element.Element;

        public static StatusEffect Load(ContentXElement element, string parentDebugName) => new(element, parentDebugName);
    }
}
