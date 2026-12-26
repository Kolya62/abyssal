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

        // Mods read and write it directly: `World.Refresh` and `World.Written`.
        internal float condition;
        /// <summary>What the simulation has said last.</summary>
        internal float told;
        /// <summary>To be read only: what mods add to it is not told to the simulation.</summary>
        internal readonly HashSet<Identifier> tags = new();

        private List<ItemComponent>? components;

        internal Item(Thing thing) : base(thing) =>
            Prefab = ItemPrefab.At((int)World.Number(World.Ask("item.prefab", thing)))!;

        public ItemPrefab Prefab { get; }

        internal void Tell(string list)
        {
            tags.Clear();
            tags.UnionWith(list.Split(',', StringSplitOptions.RemoveEmptyEntries).ToIdentifiers());
        }

        public string Description
        {
            get => World.Text(World.Ask("get", Thing, "description"));
            set => World.Ask("set", Thing, "description", value);
        }

        public float Condition
        {
            get => World.Number(World.Ask("get", Thing, "condition"));
            set
            {
                World.Ask("set", Thing, "condition", value);
                condition = told = value;
            }
        }
        public string Tags
        {
            get => World.Text(World.Ask("item.tags", Thing));
            set
            {
                World.Ask("item.set_tags", Thing, value);
                Tell(value);
            }
        }
        public string DescriptionTag
        {
            get => World.Text(World.Ask("get", Thing, "descriptiontag"));
            set => World.Ask("set", Thing, "descriptiontag", value);
        }

        public Inventory? ParentInventory => Inventory.Of(World.Ask("item.holder", Thing));
        public ItemInventory? OwnInventory =>
            World.Flag(World.Ask("inventory.there", Thing)) ? Inventory.Of(Thing) as ItemInventory : null;
        public Entity? GetRootInventoryOwner() => World.Of<Entity>(World.Ask("item.root", Thing)) ?? this;

        public List<ItemComponent> Components => components ??= World.All<ItemComponent>(World.Ask("components", Thing));
        public T? GetComponent<T>() where T : ItemComponent
        {
            var found = Components.OfType<T>().FirstOrDefault();
            found?.Refresh();
            return found;
        }

        public bool HasTag(Identifier tag) => World.Flag(World.Ask("item.has_tag", Thing, tag.Value));
        public bool HasTag(string tag) => HasTag(tag.ToIdentifier());
        public void AddTag(string tag)
        {
            World.Ask("item.add_tag", Thing, tag);
            tags.Add(tag.ToIdentifier());
        }
        public void AddTag(Identifier tag) => AddTag(tag.Value);

        public void Drop(
            Character? dropper, bool createNetworkEvent = true, bool setTransform = true, bool ignoreStuckInHand = false) =>
            World.Ask("item.drop", Thing, dropper?.Thing);
        public void SendSignal(string signal, string connectionName) =>
            World.Ask("item.signal", Thing, connectionName, signal);

        // Patched by mods; the simulation calls the patches.
        public void Use(
            float deltaTime, Character? user = null, Limb? targetLimb = null, Entity? useTarget = null,
            Character? userForOnUsedEvent = null) { }
        public void ApplyTreatment(Character user, Character character, Limb targetLimb) { }
        public bool IsStuckInHandSlot => World.Flag(World.Ask("item.stuck", Thing));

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

        private ItemPrefab(int index, object?[] of) : base(World.Text(of[0]).ToIdentifier())
        {
            Index = index;
            Name = World.Text(of[1]);
            maxStackSize = (int)World.Number(of[2]);
            maxStackSizeCharacterInventory = (int)World.Number(of[3]);
            maxStackSizeHoldableOrWearableInventory = (int)World.Number(of[4]);
            told = Sizes;
        }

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
                World.Ask("prefab.stack", prefab.Index, every, character, holdable);
            }
        }

        public LocalizedString Name { get; }
        public int MaxStackSize => maxStackSize;
        public int MaxStackSizeCharacterInventory => Own(maxStackSizeCharacterInventory);
        public int MaxStackSizeHoldableOrWearableInventory => Own(maxStackSizeHoldableOrWearableInventory);
        private int Own(int size) => size < 0 ? maxStackSize : size;

        public ContentXElement ConfigElement =>
            element ??= new(XElement.Parse(World.Text(World.Ask("prefab.element", Index))));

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
            var entity = World.Of<Entity>(owner);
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
        public IEnumerable<Item> AllItems => World.All<Item>(World.Ask("inventory.items", Owner.Thing));
        public IEnumerable<Item> AllItemsMod => AllItems;

        public Item? GetItemAt(int index) => World.Of<Item>(World.Ask("inventory.at", Owner.Thing, index));
        public int FindIndex(Item? item) =>
            item is null ? -1 : (int)World.Number(World.Ask("inventory.index", Owner.Thing, item.Thing));
        public virtual bool IsFull(bool takeStacksIntoAccount = false) =>
            World.Flag(World.Ask("inventory.full", Owner.Thing, takeStacksIntoAccount));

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
            World.Flag(World.Ask(
                "inventory.put", Owner.Thing, item.Thing, null, user?.Thing,
                allowedSlots?.Select(s => (object?)s).ToArray()));

        public virtual bool TryPutItem(
            Item item, int i, bool allowSwapping, bool allowCombine, Character? user, bool createNetworkEvent = true,
            bool ignoreCondition = false, bool triggerOnInsertedEffects = true, bool ignoreIsStuckInHandSlot = false,
            bool allowReplacingIntactLimb = false) =>
            World.Flag(World.Ask("inventory.put", Owner.Thing, item.Thing, i, user?.Thing, null));

        // Patched by mods. The interface draws slots by itself.
        public static void DrawSlot(
            Microsoft.Xna.Framework.Graphics.SpriteBatch spriteBatch, Inventory inventory, VisualSlot slot, Item item,
            int slotIndex, bool drawItem = true, InvSlotType type = InvSlotType.Any) { }

        public virtual void RemoveItem(Item item) => World.Ask("item.drop", item.Thing, null);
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
            (World.Ask("inventory.slots", Owner.Thing) as object?[] ?? []).Select(s => (InvSlotType)(int)World.Number(s)).ToArray();

        public Item? GetItemInLimbSlot(InvSlotType limbSlot)
        {
            var index = Array.IndexOf(SlotTypes, limbSlot);
            return index < 0 ? null : GetItemAt(index);
        }

        public bool IsInLimbSlot(Item item, InvSlotType limbSlot) =>
            SlotTypes.Where((type, i) => type == limbSlot && GetItemAt(i) == item).Any();

        // Patched by mods; the simulation calls the patches.
        public bool CanBePutInSlot(Item item, int i, bool ignoreCondition = false, bool allowReplacingIntactLimb = false) =>
            World.Flag(World.Ask("inventory.fits", Owner.Thing, item.Thing, i));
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

        protected StatusEffect(ContentXElement element, string parentDebugName) => Element = element.Element;

        public static StatusEffect Load(ContentXElement element, string parentDebugName) => new(element, parentDebugName);
    }
}

namespace Barotrauma.Items.Components
{
    /// <summary>A part of an item that does something.</summary>
    public class ItemComponent : ISerializableEntity
    {
        internal Thing Thing;
        protected Item item;

        public ItemComponent(Item item, ContentXElement? element) => this.item = item;

        public Item Item => item;
        public virtual string Name { get; private set; } = "";

        private static readonly Dictionary<string, Func<Item, ItemComponent>> made =
            new(StringComparer.OrdinalIgnoreCase)
            {
                ["Controller"] = i => new Controller(i),
                ["Fabricator"] = i => new Fabricator(i),
                ["Holdable"] = i => new Holdable(i),
                ["MeleeWeapon"] = i => new MeleeWeapon(i),
                ["Pickable"] = i => new Pickable(i),
                ["Projectile"] = i => new Projectile(i),
                ["Wearable"] = i => new Wearable(i),
            };

        internal static ItemComponent Make(string name, Item item, Thing thing)
        {
            var component = made.TryGetValue(name, out var make) ? make(item) : new ItemComponent(item, null);
            (component.Thing, component.Name) = (thing, name);
            return component;
        }

        /// <summary>Fills in the fields mods read directly.</summary>
        internal virtual void Refresh() { }

        private protected Character? Who(string what) => World.Of<Character>(World.Ask(what, Thing));
    }

    public class Pickable : ItemComponent
    {
        internal Pickable(Item item) : base(item, null) { }

        /// <summary>Mods read it directly: filled in when the component is asked for.</summary>
        protected Character? picker;
        public Character? Picker => picker = Who("component.picker");
        internal override void Refresh() => picker = Who("component.picker");
    }

    public class Holdable : Pickable
    {
        internal Holdable(Item item) : base(item) { }
    }

    public class MeleeWeapon : Holdable
    {
        internal MeleeWeapon(Item item) : base(item) { }
    }

    public class Wearable : Pickable
    {
        private List<DamageModifier>? modifiers;

        internal Wearable(Item item) : base(item) { }

        public IEnumerable<DamageModifier> DamageModifiers => modifiers ??=
            (World.Ask("component.modifiers", Thing) as object?[] ?? []).Cast<object?[]>().Select(m => new DamageModifier
            {
                DamageMultiplier = World.Number(m[0]),
                AfflictionIdentifiers = World.Text(m[1]),
                AfflictionTypes = World.Text(m[2]),
            }).ToList();
    }

    public class Projectile : ItemComponent
    {
        internal Projectile(Item item) : base(item, null) { }

        public Character? User => Who("component.user");

        // Patched by mods; the simulation calls the patches.
        private bool HandleProjectileCollision(
            FarseerPhysics.Dynamics.Fixture target, Vector2 collisionNormal, Vector2 velocity) => default;
    }

    public class Controller : ItemComponent
    {
        internal Controller(Item item) : base(item, null) { }

        public Character? User => Who("component.user");

        // Patched by mods; the simulation calls the patches.
        public void Update(float deltaTime, object? cam) { }
    }

    public class Fabricator : ItemComponent
    {
        internal Fabricator(Item item) : base(item, null) { }
    }
}
