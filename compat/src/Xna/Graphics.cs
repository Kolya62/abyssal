// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// What mods refer to in order to draw. Pictures of their own are kept here; what they draw is written down and goes to the
// renderer, which draws it like its own (ADR 0040). Shaders and pictures drawn into by the card do nothing.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace Microsoft.Xna.Framework
{
    public class Game
    {
        public Graphics.GraphicsDevice GraphicsDevice { get; } = new();
    }
}

namespace Microsoft.Xna.Framework.Graphics
{
    /// <summary>There is one card, so all of these are the same.</summary>
    public class GraphicsDevice
    {
        /// <summary>The picture that is drawn into now; <c>null</c>: the screen.</summary>
        public static RenderTarget2D? Target { get; private set; }

        /// <summary>What is drawn into a picture is kept until it is drawn anew.</summary>
        public void SetRenderTarget(RenderTarget2D? renderTarget)
        {
            Target = renderTarget;
            renderTarget?.Begin();
        }
        public void Clear(Color color)
        {
            if (Target is not { } target) { return; }
            target.Begin();
            if (color.A > 0) { target.Strokes.Add(new(null, default, null, color, 0.0f, default, new(target.Width, target.Height), 0, 0.0f)); }
        }
    }
    public class Effect { }
    public class SamplerState
    {
        public static readonly SamplerState LinearClamp = new(), LinearWrap = new(), PointClamp = new(), PointWrap = new();
    }
    public class DepthStencilState
    {
        public static readonly DepthStencilState None = new(), Default = new();
    }
    public class RasterizerState
    {
        public static readonly RasterizerState CullNone = new();
    }

    public class BlendState
    {
        public static readonly BlendState AlphaBlend = new(), NonPremultiplied = new(), Additive = new(), Opaque = new();
    }

    [Flags]
    public enum SpriteEffects { None = 0, FlipHorizontally = 1, FlipVertically = 2 }

    public abstract class GraphicsResource : IDisposable
    {
        private static readonly GraphicsDevice device = new();

        public GraphicsDevice GraphicsDevice => device;
        public bool IsDisposed { get; private set; }
        public void Dispose() => IsDisposed = true;
    }

    public class Texture2D : GraphicsResource
    {
        private static int last;

        /// <summary>What the renderer calls it.</summary>
        public readonly int Number = ++last;
        /// <summary>The file it is of, if it is of one.</summary>
        public string? File { get; init; }
        /// <summary>Its colours, row by row, when a mod has made it.</summary>
        public Color[]? Colors { get; private set; }
        /// <summary>Grows whenever something else is on it.</summary>
        public int Version { get; protected set; }
        public int Width { get; init; }
        public int Height { get; init; }
        public Rectangle Bounds => new(0, 0, Width, Height);

        public Texture2D() { }
        public Texture2D(GraphicsDevice graphicsDevice, int width, int height) => (Width, Height) = (width, height);

        public void SetData<T>(T[] data) where T : struct
        {
            // Colours, or their bytes in any other form.
            var bytes = MemoryMarshal.AsBytes(data.AsSpan());
            var colors = new Color[Math.Max(0, Width * Height)];
            for (var i = 0; i < colors.Length && i * 4 + 3 < bytes.Length; i++)
            {
                colors[i] = new(bytes[i * 4], bytes[i * 4 + 1], bytes[i * 4 + 2], bytes[i * 4 + 3]);
            }
            Colors = colors;
            Version++;
        }
        public void GetData<T>(T[] data) where T : struct
        {
            if (data is Color[] colors && Colors is { } own) { Array.Copy(own, colors, Math.Min(own.Length, colors.Length)); }
        }
        public void SaveAsPng(System.IO.Stream stream, int width, int height) =>
            throw new NotSupportedException("pictures cannot be written here");
    }

    public class RenderTarget2D : Texture2D
    {
        /// <summary>What has been drawn into it.</summary>
        public readonly List<Stroke> Strokes = [];

        public RenderTarget2D(GraphicsDevice graphicsDevice, int width, int height) : base(graphicsDevice, width, height) { }

        internal void Begin()
        {
            Strokes.Clear();
            Version++;
        }
    }

    public enum SpriteSortMode { Deferred, Immediate, Texture, BackToFront, FrontToBack }

    /// <summary>One thing that is drawn: a part of a picture, or a filled shape when there is none.</summary>
    public readonly record struct Stroke(
        Texture2D? Texture, Vector2 Position, Rectangle? Source, Color Color, float Rotation, Vector2 Origin, Vector2 Scale,
        SpriteEffects Effects, float Depth, string? Text = null, string? Font = null);

    public class SpriteBatch
    {
        /// <summary>What has been drawn on the screen since it was fetched last.</summary>
        public readonly List<Stroke> Strokes = [];
        private Matrix? moved;

        /// <summary>One thing more, where the picture is that is drawn into now.</summary>
        public void Add(Stroke stroke)
        {
            if (moved is { } by)
            {
                var (turned, grown) = (MathF.Atan2(by.M12, by.M11), MathF.Sqrt(by.M11 * by.M11 + by.M12 * by.M12));
                stroke = stroke with
                {
                    Position = Vector2.Transform(stroke.Position, by), Rotation = stroke.Rotation + turned, Scale = stroke.Scale * grown,
                };
            }
            (GraphicsDevice.Target?.Strokes ?? Strokes).Add(stroke);
        }

        public GraphicsDevice GraphicsDevice { get; } = new();

        public SpriteBatch() { }
        public SpriteBatch(GraphicsDevice graphicsDevice) => GraphicsDevice = graphicsDevice;

        public void Begin(
            SpriteSortMode sortMode = SpriteSortMode.Deferred, BlendState? blendState = null,
            SamplerState? samplerState = null, DepthStencilState? depthStencilState = null,
            RasterizerState? rasterizerState = null, Effect? effect = null, Matrix? transformMatrix = null) => moved = transformMatrix;
        public void End() => moved = null;

        public void Draw(Texture2D texture, Rectangle destinationRectangle, Color color) =>
            Draw(texture, destinationRectangle, null, color);
        public void Draw(Texture2D texture, Rectangle destinationRectangle, Rectangle? sourceRectangle, Color color)
        {
            var from = sourceRectangle ?? texture.Bounds;
            if (from.Width <= 0 || from.Height <= 0) { return; }
            Vector2 scale = new(destinationRectangle.Width / (float)from.Width, destinationRectangle.Height / (float)from.Height);
            Draw(texture, new Vector2(destinationRectangle.X, destinationRectangle.Y), sourceRectangle, color, 0.0f, Vector2.Zero, scale, SpriteEffects.None, 0.0f);
        }
        public void Draw(Texture2D texture, Vector2 position, Color color) =>
            Draw(texture, position, null, color, 0.0f, Vector2.Zero, 1.0f, SpriteEffects.None, 0.0f);
        public void Draw(
            Texture2D texture, Vector2 position, Rectangle? sourceRectangle, Color color, float rotation, Vector2 origin, float scale,
            SpriteEffects effects, float layerDepth) =>
            Draw(texture, position, sourceRectangle, color, rotation, origin, new Vector2(scale, scale), effects, layerDepth);
        public void Draw(
            Texture2D texture, Vector2 position, Rectangle? sourceRectangle, Color color, float rotation, Vector2 origin, Vector2 scale,
            SpriteEffects effects, float layerDepth) =>
            Add(new(texture, position, sourceRectangle, color, rotation, origin, scale, effects, layerDepth));
    }
}

namespace Microsoft.Xna.Framework.Input
{
    /// <summary>Keys by the numbers Windows gives them.</summary>
    public enum Keys
    {
        None = 0, Back = 8, Tab = 9, Enter = 13, Pause = 19, CapsLock = 20, Escape = 27, Space = 32, PageUp = 33, PageDown = 34,
        End = 35, Home = 36, Left = 37, Up = 38, Right = 39, Down = 40, Insert = 45, Delete = 46,
        D0 = 48, D1, D2, D3, D4, D5, D6, D7, D8, D9,
        A = 65, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
        NumPad0 = 96, NumPad1, NumPad2, NumPad3, NumPad4, NumPad5, NumPad6, NumPad7, NumPad8, NumPad9,
        F1 = 112, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
        LeftShift = 160, RightShift = 161, LeftControl = 162, RightControl = 163, LeftAlt = 164, RightAlt = 165,
    }

    public readonly struct KeyboardState(HashSet<Keys>? held)
    {
        public bool IsKeyDown(Keys key) => held is not null && held.Contains(key);
        public bool IsKeyUp(Keys key) => !IsKeyDown(key);
    }
}
