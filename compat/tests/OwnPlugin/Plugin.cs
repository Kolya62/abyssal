// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// A plugin of the game's own system with a component for each thing they can do. What it finds is written to the console; the test
// `crates/abyssal-modding/tests/own_plugin_install.rs` reads it there.

using System;
using System.Collections.Generic;
using System.Linq;
using Barotrauma;
using Barotrauma.Items.Components;
using Barotrauma.Plugins;
using FarseerPhysics;
using FarseerPhysics.Common;
using FarseerPhysics.Dynamics;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;

namespace OwnPlugin;

public sealed class Main : IBarotraumaPlugin
{
    internal static IDebugConsole Console = null!;
    internal static int Ticks;

    public void Init()
    {
        Console = PluginServiceProvider.GetService<IDebugConsole>();
        PluginServiceProvider.GetService<IItemComponentRegistrar>().RegisterAllItemComponents();
        PluginServiceProvider.GetService<ISimpleHookService>().RegisterHook<PluginOnPostUpdateDelegate>(_ => Ticks++);
        Console.RegisterCommand("ownplugin", "says how many ticks have passed", CommandFlags.DoNotRelayToServer, args =>
            Say(args.Length > 0 && args[0] == "machines" ? Machines() : $"command {string.Join('+', args)} after {(Ticks > 0 ? "some" : "no")} ticks"));
        // Kept in a file of the plugin's own.
        var settings = PluginServiceProvider.GetService<ISettingsService>();
        FloatSetting volume = new("volume".ToIdentifier(), 0.5f, "Volume");
        settings.RegisterSetting(volume);
        settings.RegisterSetting(new BooleanSetting("loud".ToIdentifier(), false, "Loud"));
        volume.Set(0.25f);
        settings.Save();
        volume.ResetToDefault();
        settings.Load();
        // Values on objects of the game; services that do little still answer.
        this.SetExtraField("count", 3);
        PluginServiceProvider.GetService<IGameNetwork>().RegisterAllStaticHandlers();
        PluginServiceProvider.GetService<ISimpleHookService>().RegisterHook<PluginRoundStartedDelegate>(_ => Say("round started"));
        Say($"init {settings.RetrieveSetting<FloatSetting>("volume".ToIdentifier())!.Value} {this.GetExtraField<int>("count")} {this.GetExtraField<int>("none")}");
    }
    public void OnContentLoaded() => Say("content loaded");
    public void Dispose() { }

    /// <summary>What the plugin finds of the game's own components: one that content describes, one that is running.</summary>
    internal static string Machines()
    {
        T? First<T>() where T : ItemComponent => Item.ItemList.Select(i => i.GetComponent<T>()).FirstOrDefault(c => c is not null);
        var (steering, light, door, sonar) = (First<Steering>(), First<LightComponent>(), First<Door>(), First<Sonar>());
        if (steering is null || light is null || door is null || sonar is null) { return "something is missing"; }
        var was = steering.AutoPilot;
        steering.AutoPilot = !was;
        var turned = steering.AutoPilot != was;
        steering.AutoPilot = was;
        return $"sonar {(sonar.Range > 1000.0f ? "far" : "near")}, light {(light.Range > 0.0f ? "shines" : "dark")}, door {(door.IsClosed ? "closed" : "open")}, steering {(turned ? "obeys" : "is deaf")}";
    }

    internal static void Say(string what) => Console.NewMessage($"own: {what}");
}

public enum Mood { Calm, Angry }

/// <summary>Properties of every kind, signals in and out, and time.</summary>
public class OwnAdder(Item item, ContentXElement element) : ItemComponent(item, element)
{
    [Serialize(2.0f, IsPropertySaveable.Yes)] public float Step { get; set; }
    [Serialize("none", IsPropertySaveable.Yes), Editable] public string Word { get; set; } = "";
    [Serialize("1,2", IsPropertySaveable.No)] public Vector2 Place { get; set; }
    [Serialize("255,0,0,255", IsPropertySaveable.No)] public Color Paint { get; set; }
    [Serialize(Mood.Calm, IsPropertySaveable.No)] public Mood Mood { get; set; }
    private float sum;
    private int updates;

    public override void OnItemLoaded() =>
        Main.Say($"adder {Step} {Word} {Place.X}/{Place.Y} {Paint.G} {Mood} with {item.Connections?.Count ?? 0} connections");

    public override void ReceiveSignal(Signal signal, Connection connection)
    {
        if (connection.Name != "number_in") { return; }
        sum += float.Parse(signal.value) * Step;
        IsActive = true;
        Main.Say($"sum {sum}");
        item.SendSignal(new Signal(sum.ToString()), "sum_out");
    }

    public override void Update(float deltaTime, Camera cam)
    {
        if (++updates < 3) { return; }
        Main.Say($"rests after {updates}");
        updates = 0;
        IsActive = false;
    }
}

/// <summary>Wants power while it is told to.</summary>
public class OwnEater : Powered
{
    private bool hungry;
    public OwnEater(Item item, ContentXElement element) : base(item, element) => IsActive = true;
    public override float GetCurrentPowerConsumption(Connection? connection = null) => connection == powerIn && hungry ? 100.0f : 0.0f;
    public override void ReceiveSignal(Signal signal, Connection connection) => hungry = signal.value == "1";
}

/// <summary>Goes wrong in its first turn.</summary>
public class OwnThrower : ItemComponent
{
    public OwnThrower(Item item, ContentXElement element) : base(item, element) => IsActive = true;
    public override void Update(float deltaTime, Camera cam) => throw new InvalidOperationException("on purpose");
}

/// <summary>Holds things up in the open water.</summary>
public class OwnFence(Item item, ContentXElement element) : ItemComponent(item, element)
{
    [Serialize(true, IsPropertySaveable.No)] public bool Holds { get; set; }
    private Body? body;
    private int touches;

    public override void OnItemLoaded()
    {
        body = GameMain.World.CreateBody(ConvertUnits.ToSimUnits(item.WorldPosition), 0.0f, BodyType.Static);
        Vertices box = [new(-3.0f, -0.5f), new(3.0f, -0.5f), new(3.0f, 0.5f), new(-3.0f, 0.5f)];
        var shape = body.CreatePolygon(box, 1.0f, Category.Cat1, Category.All);
        shape.OnCollision += (self, other, contact) =>
        {
            contact.GetWorldManifold(out var normal, out _);
            if (++touches == 1) { Main.Say($"fence {(Holds ? "holds" : "lets through")} {other.Body?.UserData?.GetType().Name ?? "rock"}, up {normal.Y:0}"); }
            return Holds;
        };
        shape.OnSeparation += (_, _, _) => Main.Say("fence is left");
    }
    protected override void RemoveComponentSpecific()
    {
        if (body is not null) { GameMain.World.Remove(body); }
    }
}

/// <summary>A window with a control of its own, and a mark in the world.</summary>
public class OwnShower : ItemComponent, IDrawableComponent
{
    public OwnShower(Item item, ContentXElement element) : base(item, element) => CreateGUI();

    public Vector2 DrawSize => new(10.0f, 10.0f);

    protected override void CreateGUI()
    {
        GUILayoutGroup column = new(new(new Vector2(0.9f, 0.9f), GuiFrame!.RectTransform, Anchor.Center));
        _ = new GUITextBlock(new(new Vector2(1.0f, 0.2f), column.RectTransform), "Own plugin");
        _ = new GUIButton(new(new Vector2(1.0f, 0.2f), column.RectTransform), "Press", style: "GUIButtonSmall")
        {
            OnClicked = (_, _) =>
            {
                Main.Say("pressed");
                return true;
            },
        };
        _ = new Map(new(new Vector2(1.0f, 0.6f), column.RectTransform));
    }

    public override void DrawHUD(SpriteBatch spriteBatch, Character character) =>
        GUI.DrawString(spriteBatch, new(10.0f, 10.0f), "over the screen", Color.White);

    public void Draw(SpriteBatch spriteBatch, bool editing, float itemDepth = -1, Color? overrideColor = null) =>
        GUI.DrawRectangle(spriteBatch, new Vector2(item.WorldPosition.X - 5.0f, -item.WorldPosition.Y - 5.0f), DrawSize, Color.Lime, true);

    private sealed class Map(RectTransform place) : GUIComponent(null!, place)
    {
        private readonly RenderTarget2D picture = new(GameMain.Instance.GraphicsDevice, 64, 64);
        private bool drawn;

        protected override void Update(float deltaTime)
        {
            if (PlayerInput.PrimaryMouseButtonDown()) { Main.Say($"map pressed at {PlayerInput.MousePosition.X:0}"); }
        }

        protected override void Draw(SpriteBatch spriteBatch)
        {
            if (!drawn)
            {
                drawn = true;
                SpriteBatch apart = new(GameMain.Instance.GraphicsDevice);
                GameMain.Instance.GraphicsDevice.SetRenderTarget(picture);
                GameMain.Instance.GraphicsDevice.Clear(Color.Black);
                apart.Begin();
                GUI.DrawLine(apart, Vector2.Zero, new(64.0f, 64.0f), Color.Red, width: 2.0f);
                apart.End();
                GameMain.Instance.GraphicsDevice.SetRenderTarget(null);
            }
            spriteBatch.Draw(picture, Rect, Color.White);
            spriteBatch.DrawCircle(new(Rect.X + Rect.Width / 2.0f, Rect.Y + Rect.Height / 2.0f), 20.0f, 12, Color.Yellow);
        }
    }
}
