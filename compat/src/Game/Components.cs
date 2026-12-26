// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Collections.Generic;
using System.Linq;
using System.Xml.Linq;
using Abyssal.Bridge;
using Abyssal.Compat;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;

namespace Barotrauma
{
    /// <summary>The view of the player. Mods get it with every update; there is one.</summary>
    public class Camera
    {
        internal static readonly Camera Only = new();

        public Vector2 WorldToScreen(Vector2 coords) => Sim.Point(Sim.Ask("camera.screen", coords));
        public Vector2 ScreenToWorld(Vector2 coords) => Sim.Point(Sim.Ask("camera.world", coords));
        public Vector2 Position => Sim.Point(Sim.Ask("camera.position"));
        public float Zoom => Sim.Number(Sim.Ask("camera.zoom"));

        /// <summary>Mods set it directly: fetched after every call.</summary>
        public float Shake;
    }
}

namespace Barotrauma.Items.Components
{
    /// <summary>What travels along a wire.</summary>
    public struct Signal
    {
        public string value;
        public int stepsTaken;
        public Character? sender;
        public Item? source;
        public float power;
        public float strength;

        public Signal(
            string value, int stepsTaken = 0, Character? sender = null, Item? source = null, float power = 0.0f,
            float strength = 1.0f) =>
            (this.value, this.stepsTaken, this.sender, this.source, this.power, this.strength) =
            (value, stepsTaken, sender, source, power, strength);

        public static bool operator ==(Signal a, Signal b) => a.Equals(b);
        public static bool operator !=(Signal a, Signal b) => !a.Equals(b);
        public override bool Equals(object? obj) =>
            obj is Signal b && (value, stepsTaken, sender, source) == (b.value, b.stepsTaken, b.sender, b.source)
            && MathF.Abs(power - b.power) < 0.0001f && MathF.Abs(strength - b.strength) < 0.0001f;
        public override int GetHashCode() => HashCode.Combine(value, stepsTaken, sender, source);
    }

    /// <summary>A place of an item where wires are fastened.</summary>
    public class Connection
    {
        public readonly string Name;
        public readonly bool IsOutput;
        public readonly bool IsPower;
        private readonly Item item;
        internal readonly int Index;

        // (name, output, power), in the order of the item's panel.
        private Connection(Item item, int index, object?[] of)
        {
            (this.item, Index) = (item, index);
            (Name, IsOutput, IsPower) = (Sim.Text(of[0]), Sim.Flag(of[1]), Sim.Flag(of[2]));
        }

        internal static List<Connection> Of(Item item) =>
            (Sim.Ask("connections", item.Thing) as object?[] ?? []).Select((c, i) => new Connection(item, i, (object?[])c!)).ToList();

        public Item Item => item;

        /// <summary>The wires that end here, as they are now.</summary>
        public IReadOnlyCollection<Wire> Wires =>
            Sim.All<Item>(Sim.Ask("connection.wires", item.Thing, Index)).Select(w => w.GetComponent<Wire>()).OfType<Wire>().ToList();

        public IEnumerable<Connection> Recipients =>
            Wires.Select(w => w.OtherConnection(this)).OfType<Connection>().ToList();

        public override string ToString() => $"Connection ({item.Name}, {Name})";
    }

    public partial class Wire : ItemComponent
    {
        internal Wire(Item item) : base(item) { }

        /// <summary>Where its other end is fastened.</summary>
        public Connection? OtherConnection(Connection? connection)
        {
            if (connection is null || Sim.Ask("wire.other", item.Thing, connection.Item.Thing, connection.Index) is not object?[] there) { return null; }
            return Sim.Of<Item>(there[0])?.Connections?.ElementAtOrDefault((int)Sim.Number(there[1]));
        }
    }

    /// <summary>A component that draws itself in the world.</summary>
    public interface IDrawableComponent
    {
#if CLIENT
        Vector2 DrawSize { get; }
        void Draw(SpriteBatch spriteBatch, bool editing, float itemDepth = -1, Color? overrideColor = null);
#endif
    }

    /// <summary>The effects of a component for one kind of moment, without making a list of them.</summary>
    public readonly struct StatusEffectEnumerable(List<StatusEffect>? effects)
    {
        private static readonly List<StatusEffect> none = [];

        public Enumerator GetEnumerator() => new(effects ?? none);

        public struct Enumerator
        {
            private readonly List<StatusEffect> effects;
            private int at;

            internal Enumerator(List<StatusEffect> effects) => (this.effects, at) = (effects, -1);

            public readonly StatusEffect Current => effects[at];
            public bool MoveNext() => ++at < effects.Count;
        }
    }

    /// <summary>
    /// A part of an item that does something. Those of the game live in the simulation, and their objects here only ask it;
    /// those that plugins bring live here (docs/specs/plugins.md §4).
    /// </summary>
    public class ItemComponent : ISerializableEntity
    {
        internal Thing Thing;
        protected Item item;
        protected string name = "";
        private bool isActive;
        private bool parted;

        public readonly ContentXElement? originalElement;
        public bool WasUsed, WasSecondaryUsed;

        /// <summary>One of the game.</summary>
        internal ItemComponent(Item item)
        {
            this.item = item;
            SerializableProperties = new();
        }

        /// <summary>One of a plugin: its properties are set before the plugin's own constructor goes on.</summary>
        public ItemComponent(Item item, ContentXElement element)
        {
            (this.item, originalElement, name) = (item, element, element.Name.LocalName);
            Thing = Making;
            parted = true;
            SerializableProperties = SerializableProperty.DeserializeProperties(this, element.Element);
#if CLIENT
            if (element.Element.Elements().FirstOrDefault(e => e.Name.LocalName.Equals("guiframe", StringComparison.OrdinalIgnoreCase)) is { } frame)
            {
                ContentXElement of = new(frame);
                var color = frame.Attribute("color") is null ? null : (Color?)of.GetAttributeColor("color", Color.White);
                GuiFrame = new(RectTransform.Load(frame, GUI.Canvas, Anchor.Center), of.GetAttributeString("style", ""), color);
            }
#endif
        }

        /// <summary>What the component that is being made is called in the simulation: plugins do not pass it on.</summary>
        internal static Thing Making;

        public Item Item => item;
        public string Name => name;
        public Identifier Identifier => name.ToIdentifier();
        public Dictionary<Identifier, SerializableProperty> SerializableProperties { get; protected set; }

        /// <summary>Whether it is updated. The simulation keeps it, so that a component at rest costs nothing.</summary>
        public virtual bool IsActive
        {
            get => isActive;
            set
            {
                if (isActive == value) { return; }
                isActive = value;
                OnActiveStateChanged?.Invoke(value);
                TellStand();
            }
        }
        public Action<bool>? OnActiveStateChanged;

        public virtual bool UpdateWhenInactive => false;

        [Serialize(false, IsPropertySaveable.No)] public bool UpdateWhenBroken { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool CanBePicked { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool CanBeSelected { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool CanBeCombined { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool RemoveOnCombined { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool CharacterUsable { get; set; }
        [Serialize(true, IsPropertySaveable.No)] public bool AllowInGameEditing { get; set; }
        [Serialize(false, IsPropertySaveable.No)] public bool DrawHudWhenEquipped { get; protected set; }
        [Serialize(0.0f, IsPropertySaveable.No)] public float PickingTime { get; set; }
        [Serialize("", IsPropertySaveable.Yes)] public string Msg { get; set; } = "";
        public virtual float OffsetOnSelectedMultiplier => 1.0f;
        public bool Drawable { get; set; } = true;
        public float Speed => item.Speed;

        /// <summary>Its window, when its element describes one.</summary>
        public GUIFrame? GuiFrame { get; set; }

        internal void TellStand()
        {
            if (parted) { Sim.Ask("component.stand", Thing, isActive, UpdateWhenInactive, UpdateWhenBroken); }
        }

        // --- what the simulation calls, and plugins write anew ---

        public virtual void OnItemLoaded() { }
        public virtual void OnMapLoaded() { }
        public virtual void Update(float deltaTime, Camera cam) => ApplyStatusEffects(ActionType.OnActive, deltaTime);
        public virtual void UpdateBroken(float deltaTime, Camera cam) { }
        public virtual bool Use(float deltaTime, Character? character = null) => CharacterUsable || character is null;
        public virtual bool SecondaryUse(float deltaTime, Character? character = null) => false;
        public virtual bool Pick(Character picker) => false;
        public virtual bool Select(Character character) => CanBeSelected;
        public virtual void Drop(Character? dropper, bool setTransform = true) { }
        public virtual void Equip(Character character) { }
        public virtual void Unequip(Character character) { }
        public virtual void Move(Vector2 amount, bool ignoreContacts = false) { }
        public virtual void FlipX(bool relativeToSub) { }
        public virtual void FlipY(bool relativeToSub) { }
        public virtual void OnItemBroken() { }
        public virtual void OnInventoryChanged() { }
        public virtual void OnScaleChanged() { }
        public virtual void Clone(ItemComponent original) { }
        public virtual float GetSkillMultiplier() => 1.0f;

        public virtual void ReceiveSignal(Signal signal, Connection connection)
        {
            var on = signal.value != "0";
            switch (connection.Name)
            {
                case "activate" or "use" or "trigger_in" when on: item.Use(1.0f, signal.sender); break;
                case "toggle" when on: IsActive = !IsActive; break;
                case "set_active" or "set_state": IsActive = on; break;
                default: break;
            }
        }

        public virtual void Load(ContentXElement? componentElement, bool usePrefabValues, IdRemap idRemap, bool isItemSwap)
        {
            if (!usePrefabValues) { SerializableProperty.Read(this, SerializableProperties, componentElement?.Element); }
        }

        public virtual XElement Save(XElement parentElement)
        {
            var element = new XElement(name);
            SerializableProperty.SerializeProperties(this, element);
            parentElement.Add(element);
            return element;
        }

        public virtual void Reset() =>
            SerializableProperties = SerializableProperty.DeserializeProperties(this, originalElement?.Element);

        public void Remove()
        {
            RemoveComponentSpecific();
            if (GuiFrame is { } frame) { frame.RectTransform.Parent = null; }
        }
        public void ShallowRemove() => ShallowRemoveComponentSpecific();
        protected virtual void ShallowRemoveComponentSpecific() => RemoveComponentSpecific();
        protected virtual void RemoveComponentSpecific() { }

        public void ApplyStatusEffects(
            ActionType type, float deltaTime, Character? character = null, Limb? targetLimb = null, Entity? useTarget = null,
            Character? user = null, Vector2? worldPosition = null, float afflictionMultiplier = 1.0f) =>
            Sim.Ask("component.effects", Thing, type, deltaTime, character?.Thing, useTarget?.Thing, user?.Thing);

        // --- the interface ---

        protected virtual bool ShouldDrawHUDComponentSpecific(Character character) => true;
        public bool ShouldDrawHUD(Character character) => ShouldDrawHUDComponentSpecific(character);
        public virtual void DrawHUD(SpriteBatch spriteBatch, Character character) { }
        public virtual void AddToGUIUpdateList(int order = 0) => GuiFrame?.AddToGUIUpdateList(order: order);
        public void UpdateHUD(Character character, float deltaTime, Camera cam) => UpdateHUDComponentSpecific(character, deltaTime, cam);
        public virtual void UpdateHUDComponentSpecific(Character character, float deltaTime, Camera cam) { }
        protected virtual void OnResolutionChanged() { }
        protected virtual void CreateGUI() { }

        // --- those of the game ---

        internal static ItemComponent Make(string name, Item item, Thing thing)
        {
            var component = GameComponents.All.TryGetValue(name, out var make) ? make(item) : new ItemComponent(item);
            (component.Thing, component.name) = (thing, name);
            return component;
        }

        /// <summary>Fills in the fields mods read directly.</summary>
        internal virtual void Refresh() { }

        // What the simulation or content says of a property of one of the game's components; else what it is when nothing is written.
        private T Told<T>(string property, T otherwise) => Sim.Ask("component.get", Thing, property) switch
        {
            T value => value,
            double number when typeof(T).IsPrimitive => (T)System.Convert.ChangeType(number, typeof(T), System.Globalization.CultureInfo.InvariantCulture),
            string text when SerializableProperty.TryRead(text, typeof(T), out var read) => (T)read!,
            object?[] { Length: 4 } c when typeof(T) == typeof(Color) =>
                (T)(object)new Color((int)Sim.Number(c[0]), (int)Sim.Number(c[1]), (int)Sim.Number(c[2]), (int)Sim.Number(c[3])),
            _ => otherwise,
        };
        private protected float Number(string property, float otherwise = 0.0f) => Told(property, otherwise);
        private protected int Whole(string property, int otherwise = 0) => Told(property, otherwise);
        private protected bool Is(string property, bool otherwise = false) => Told(property, otherwise);
        private protected string Word(string property) => Told(property, "");
        private protected Identifier Named(string property) => Word(property).ToIdentifier();
        private protected Vector2 Place(string property) => Told(property, Vector2.Zero);
        private protected Color Paint(string property) => Told(property, Color.White);
        private protected void Give(string property, object? value) => Sim.Ask("set", Thing, property, value);

        private protected Character? Who(string what) => Sim.Of<Character>(Sim.Ask(what, Thing));
    }

    public partial class Pickable : ItemComponent
    {
        internal Pickable(Item item) : base(item) { }
        public Pickable(Item item, ContentXElement element) : base(item, element) { }

        /// <summary>Mods read it directly: filled in when the component is asked for.</summary>
        protected Character? picker;
        public Character? Picker => picker = Who("component.picker");
        internal override void Refresh() => picker = Who("component.picker");
    }

    public partial class Holdable : Pickable
    {
        internal Holdable(Item item) : base(item) { }
        public Holdable(Item item, ContentXElement element) : base(item, element) { }
    }

    public partial class MeleeWeapon : Holdable
    {
        internal MeleeWeapon(Item item) : base(item) { }
    }

    public partial class Wearable : Pickable
    {
        private List<DamageModifier>? modifiers;

        internal Wearable(Item item) : base(item) { }

        public IEnumerable<DamageModifier> DamageModifiers => modifiers ??=
            (Sim.Ask("component.modifiers", Thing) as object?[] ?? []).Cast<object?[]>().Select(m => new DamageModifier
            {
                DamageMultiplier = Sim.Number(m[0]),
                AfflictionIdentifiers = Sim.Text(m[1]),
                AfflictionTypes = Sim.Text(m[2]),
            }).ToList();
    }

    public partial class Projectile : ItemComponent
    {
        internal Projectile(Item item) : base(item) { }

        public Character? User => Who("component.user");
        public Submarine? LaunchSub;
        public Attack Attack => attack ??= new(Sim.Ask("projectile.attack", item.Thing));
        private Attack? attack;
        public bool Hitscan => Sim.Flag(Sim.Ask("projectile.hitscan", item.Thing));
        internal override void Refresh() => LaunchSub = Submarine.Of(Sim.Ask("projectile.sub", item.Thing));

        // Patched by mods; the simulation calls the patches.
        private bool HandleProjectileCollision(
            FarseerPhysics.Dynamics.Fixture target, Vector2 collisionNormal, Vector2 velocity) => default;
    }

    public partial class Controller : ItemComponent
    {
        internal Controller(Item item) : base(item) { }

        public Character? User => Who("component.user");

        // Patched by mods; the simulation calls the patches.
        public override void Update(float deltaTime, Camera cam) { }
    }

    public partial class Fabricator : ItemComponent
    {
        internal Fabricator(Item item) : base(item) { }
    }

    public partial class Turret : Powered
    {
        internal Turret(Item item) : base(item) { }

        public float Rotation => Sim.Number(Sim.Ask("turret.rotation", item.Thing));
        public Character? User => Sim.Of<Character>(Sim.Ask("turret.user", item.Thing));
    }

    /// <summary>A component that takes power out of the grid, or gives some.</summary>
    public partial class Powered : ItemComponent
    {
        protected Connection? powerIn, powerOut;

        internal Powered(Item item) : base(item) { }
        public Powered(Item item, ContentXElement element) : base(item, element)
        {
            Sim.Ask("powered.new", Thing);
            Sim.Ask("powered.consumption", Thing, consumption);
        }

        private float consumption, least = 0.5f, voltage = 1.0f;

        [Editable, Serialize(0.5f, IsPropertySaveable.Yes)]
        public float MinVoltage
        {
            get => powerIn is null ? 0.0f : least;
            set => least = value;
        }

        [Editable, Serialize(0.0f, IsPropertySaveable.Yes)]
        public virtual float PowerConsumption
        {
            get => consumption;
            set
            {
                consumption = value;
            }
        }

        [Serialize(false, IsPropertySaveable.Yes)] public virtual bool VulnerableToEMP { get; set; }

        public virtual float CurrPowerConsumption { get => consumption; set => PowerConsumption = value; }
        public virtual float RelativeVoltage => Voltage;

        /// <summary>How much of the power it wants there is. Without a connection for power it has all it needs.</summary>
        public float Voltage
        {
            get => powerIn is null ? 1.0f : Sim.Ask("powered.voltage", Thing) is double told ? (float)told : voltage;
            set => voltage = MathF.Max(0.0f, value);
        }
        public virtual bool HasPower => Voltage >= MinVoltage;

        public override void OnItemLoaded()
        {
            foreach (var connection in item.Connections ?? [])
            {
                if (connection.IsPower && connection.IsOutput) { powerOut ??= connection; }
                else if (connection.IsPower) { powerIn ??= connection; }
            }
        }

        public virtual float GetCurrentPowerConsumption(Connection? connection = null) =>
            connection is not null && connection != powerIn ? -1.0f : IsActive ? PowerConsumption : 0.0f;

        public virtual void GridResolved(Connection? conn) { }

        /// <summary>What the simulation was told last of the power it wants; the net shares it out in the next tick.</summary>
        private float wanted = float.NaN;
        internal void TellPower()
        {
            var now = MathF.Max(0.0f, GetCurrentPowerConsumption(powerIn));
            if (now == wanted || !float.IsFinite(now)) { return; }
            wanted = now;
            Sim.Ask("powered.consumption", Thing, now);
        }
        internal void HearPower()
        {
            if (powerIn is not null) { GridResolved(powerIn); }
        }

        /// <summary>The batteries whose output is wired straight to its power input.</summary>
        public IEnumerable<PowerContainer> GetDirectlyConnectedBatteries() =>
            (powerIn?.Recipients ?? []).Where(r => r.IsPower && r.IsOutput)
                .Select(r => r.Item.GetComponent<PowerContainer>()).OfType<PowerContainer>().ToList();
    }

    /// <summary>A battery or a supercapacitor.</summary>
    public partial class PowerContainer : Powered
    {
        internal PowerContainer(Item item) : base(item) { }

        public float Charge
        {
            get => Sim.Number(Sim.Ask("battery", item.Thing, "charge"));
            set => Sim.Ask("battery.set", item.Thing, value);
        }
        public float Capacity => Sim.Number(Sim.Ask("battery", item.Thing, "capacity"));
        public float MaxOutPut => Sim.Number(Sim.Ask("battery", item.Thing, "output"));
        public float ChargePercentage => Capacity <= 0.0f ? 0.0f : 100.0f * Charge / Capacity;
    }

    // What mods most often ask of the game's machines while they run; what content can set stands in GameComponents.cs.

    public partial class Door
    {
        public bool IsOpen
        {
            get => Is("isopen");
            set => Give("isopen", value);
        }
        public bool IsClosed => !IsOpen;
        public float OpenState => Number("openstate");
        public bool IsStuck => Is("isstuck");
    }

    public partial class Steering
    {
        public bool MaintainPos
        {
            get => Is("maintainpos");
            set => Give("maintainpos", value);
        }
        public bool LevelStartSelected => Is("levelstartselected");
        public bool LevelEndSelected => Is("levelendselected");
    }

    public partial class Reactor
    {
        public float TargetFissionRate
        {
            get => Number("targetfissionrate");
            set => Give("targetfissionrate", value);
        }
        public float TargetTurbineOutput
        {
            get => Number("targetturbineoutput");
            set => Give("targetturbineoutput", value);
        }
    }

    public partial class Pump
    {
        public float CurrFlow => Number("currflow");
    }

    public partial class DockingPort
    {
        public bool Docked => Is("docked");
    }

    public partial class ItemContainer
    {
        public ItemInventory? Inventory => item.OwnInventory as ItemInventory;
    }
}
