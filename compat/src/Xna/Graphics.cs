// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// What mods refer to in order to draw. Abyssal draws by itself: these calls are accepted and do nothing.

namespace Microsoft.Xna.Framework.Graphics
{
    public class GraphicsDevice { }
    public class Effect { }
    public class SamplerState { }
    public class DepthStencilState { }
    public class RasterizerState { }

    public class BlendState
    {
        public static readonly BlendState AlphaBlend = new();
        public static readonly BlendState NonPremultiplied = new();
    }

    public class Texture2D
    {
        public int Width { get; init; }
        public int Height { get; init; }
    }

    public enum SpriteSortMode { Deferred, Immediate, Texture, BackToFront, FrontToBack }

    public class SpriteBatch
    {
        public void Begin(
            SpriteSortMode sortMode = SpriteSortMode.Deferred, BlendState? blendState = null,
            SamplerState? samplerState = null, DepthStencilState? depthStencilState = null,
            RasterizerState? rasterizerState = null, Effect? effect = null, Matrix? transformMatrix = null) { }
        public void Draw(Texture2D texture, Rectangle destinationRectangle, Color color) { }
        public void End() { }
    }
}

namespace Microsoft.Xna.Framework.Input
{
    /// <summary>Keys by the numbers Windows gives them.</summary>
    public enum Keys
    {
        None = 0, Back = 8, Tab = 9, Enter = 13, Escape = 27, Space = 32, Left = 37, Up = 38, Right = 39, Down = 40,
        Delete = 46,
    }
}
