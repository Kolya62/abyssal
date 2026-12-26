// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

#if CLIENT
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Barotrauma;
using Barotrauma.Items.Components;
using Barotrauma.Plugins;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;

namespace Abyssal.Compat;

/// <summary>
/// Lets mods draw one picture of the screen, and packs what they have drawn for the renderer
/// (docs/specs/plugins.md §7.5). The other end is <c>csharp/drawing.rs</c>.
/// </summary>
internal static class Drawing
{
    /// <summary>What the renderer has of each picture and each image a mod has made.</summary>
    private static readonly Dictionary<int, int> told = new();
    private static readonly HashSet<ItemComponent> failed = [];

    internal static void Forget()
    {
        told.Clear();
        failed.Clear();
        GUIComponent.Shown.Clear();
    }

    /// <summary>
    /// Another picture is to be drawn: (seconds since the last one). The answer: the windows that are shown, what components draw
    /// over the screen, what controls draw as (control, strokes), what is drawn in the world, and images that are new.
    /// </summary>
    internal static object?[] Frame(float seconds)
    {
        GUIComponent.Shown.Clear();
        // A press belongs to one tick and to one picture: there may be several ticks between two pictures, or none.
        PlayerInput.Read();
        SpriteBatch over = new(), world = new();
        var camera = Camera.Only;
        var me = Character.Controlled;
        var parts = Parts.All.ToList();
        if (me is not null)
        {
            var selected = me.SelectedItem;
            foreach (var part in parts)
            {
                if (part.Item != selected || !part.ShouldDrawHUD(me)) { continue; }
                Try(part, () =>
                {
                    part.AddToGUIUpdateList();
                    part.UpdateHUD(me, seconds, camera);
                    part.DrawHUD(over, me);
                });
            }
        }
        foreach (var part in parts)
        {
            // Matches original behaviour: a component draws itself in the world while it is told to be drawable.
            if (part is IDrawableComponent drawn && part.Drawable) { Try(part, () => drawn.Draw(world, false)); }
        }
        List<object?> own = [];
        foreach (var root in GUIComponent.Shown.ToList())
        {
            root.Go(seconds, (control, batch) => own.Add(new object?[] { control.Number, Pack(batch.Strokes) }));
        }
        List<object?> images = [];
        foreach (var batch in new[] { over, world }) { News(batch.Strokes, images); }
        foreach (var strokes in recent) { News(strokes, images); }
        recent.Clear();
        return
        [
            GUIComponent.Shown.Select(s => (object?)(double)s.Number).ToArray(), Pack(over.Strokes), own.ToArray(), Pack(world.Strokes),
            images.ToArray(),
        ];
    }

    private static void Try(ItemComponent part, Action act)
    {
        if (failed.Contains(part)) { return; }
        try { act(); }
        catch (Exception e)
        {
            failed.Add(part);
            Sim.Ask("log", $"[C# ERROR] {part.Name} of {part.Item} cannot be drawn: {e}", true);
        }
    }

    /// <summary>What has been packed for this picture; its images are looked through at the end.</summary>
    private static readonly List<List<Stroke>> recent = [];

    /// <summary>Images the renderer does not have yet, or not as they are now: (number, version, width, height, colours or strokes).</summary>
    private static void News(List<Stroke> strokes, List<object?> images)
    {
        foreach (var image in strokes.Select(s => s.Texture).OfType<Texture2D>().Distinct())
        {
            if (told.TryGetValue(image.Number, out var known) && known == image.Version) { continue; }
            told[image.Number] = image.Version;
            object? on = image.File;
            if (image is RenderTarget2D target)
            {
                News(target.Strokes, images);
                on = new object?[] { Pack(target.Strokes, false) };
            }
            else if (image.Colors is { } colors)
            {
                var bytes = new byte[colors.Length * 4];
                for (var i = 0; i < colors.Length; i++)
                {
                    (bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2], bytes[i * 4 + 3]) = (colors[i].R, colors[i].G, colors[i].B, colors[i].A);
                }
                on = bytes;
            }
            images.Add(new object?[] { image.Number, image.Version, image.Width, image.Height, on });
        }
    }

    private static byte[] Pack(List<Stroke> strokes, bool look = true)
    {
        if (look) { recent.Add(strokes); }
        using MemoryStream bytes = new(strokes.Count * 64);
        using BinaryWriter to = new(bytes);
        foreach (var s in strokes)
        {
            to.Write((byte)((s.Text is null ? 0 : 1) | (s.Source is null ? 0 : 2) | (int)s.Effects << 2));
            to.Write(s.Texture?.Number ?? 0);
            to.Write(s.Position.X);
            to.Write(s.Position.Y);
            if (s.Source is { } from)
            {
                to.Write((float)from.X);
                to.Write((float)from.Y);
                to.Write((float)from.Width);
                to.Write((float)from.Height);
            }
            to.Write([s.Color.R, s.Color.G, s.Color.B, s.Color.A]);
            to.Write(s.Rotation);
            to.Write(s.Origin.X);
            to.Write(s.Origin.Y);
            to.Write(s.Scale.X);
            to.Write(s.Scale.Y);
            to.Write(s.Depth);
            if (s.Text is not null)
            {
                Text(s.Font ?? "Font");
                Text(s.Text);
            }
        }
        to.Flush();
        return bytes.ToArray();

        void Text(string text)
        {
            var written = System.Text.Encoding.UTF8.GetBytes(text);
            to.Write(written.Length);
            to.Write(written);
        }
    }
}
#endif
