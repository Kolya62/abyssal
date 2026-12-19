// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Draw lists: what the GUI wants drawn this tick, as plain data.

use std::path::Path;
use std::sync::Arc;

use abyssal_font::{LineAlign, ResolvedFont};

/// A texture as the GUI names it: a file of the install or a mod, or the
/// built-in solid white texture used for filled rectangles.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TextureKey {
    /// A solid white pixel, tinted by the quad colour.
    White,
    /// An image file (already resolved to a real path).
    File(Arc<Path>),
}

/// One drawing command, executed in order.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawCmd {
    /// A textured quad.
    Quad {
        /// The texture.
        texture: TextureKey,
        /// Destination rectangle in pixels: x, y, width, height.
        dst: [f32; 4],
        /// Source rectangle in texture pixels: x, y, width, height.
        /// `None` = the whole texture.
        src: Option<[f32; 4]>,
        /// Tint, straight RGBA.
        color: [f32; 4],
    },
    /// A text run.
    Text {
        /// The font slot resolved for the language and screen.
        font: Arc<ResolvedFont>,
        /// The text, already wrapped; may contain `\n`.
        text: String,
        /// Pen origin in pixels (top of the first line; x is where lines
        /// start, or their centre/right end with `align`).
        origin: [f32; 2],
        /// Straight RGBA colour.
        color: [f32; 4],
        /// Text scale.
        scale: f32,
        /// Per-line alignment around `origin`.
        align: LineAlign,
        /// Colour per glyph (rich text), else `color` for all.
        colors: Option<Arc<[[f32; 4]]>>,
    },
    /// Clip everything after this to a rectangle in pixels (`None`: no clip).
    Clip(Option<[f32; 4]>),
}

/// Everything the GUI draws in one frame, back to front.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiDrawList {
    /// Size of the screen the list was laid out for.
    pub screen: (u32, u32),
    /// Background colour the frame is cleared to.
    pub clear: [f32; 4],
    /// The commands, in drawing order.
    pub cmds: Vec<DrawCmd>,
}

impl UiDrawList {
    /// An empty list for a screen of `screen` pixels.
    pub fn new(screen: (u32, u32)) -> Self {
        Self {
            screen,
            clear: [0.0, 0.0, 0.0, 1.0],
            cmds: Vec::new(),
        }
    }

    /// Adds a filled rectangle.
    pub fn rect(&mut self, dst: [f32; 4], color: [f32; 4]) {
        self.cmds.push(DrawCmd::Quad {
            texture: TextureKey::White,
            dst,
            src: None,
            color,
        });
    }

    /// Adds a textured quad.
    pub fn quad(
        &mut self,
        texture: TextureKey,
        dst: [f32; 4],
        src: Option<[f32; 4]>,
        color: [f32; 4],
    ) {
        self.cmds.push(DrawCmd::Quad {
            texture,
            dst,
            src,
            color,
        });
    }

    /// Adds a left-aligned, unscaled text run.
    pub fn text(
        &mut self,
        font: Arc<ResolvedFont>,
        text: impl Into<String>,
        origin: [f32; 2],
        color: [f32; 4],
    ) {
        self.cmds.push(DrawCmd::Text {
            font,
            text: text.into(),
            origin,
            color,
            scale: 1.0,
            align: LineAlign::Left,
            colors: None,
        });
    }

    /// Sets the clip rectangle for the following commands.
    pub fn clip(&mut self, clip: Option<[f32; 4]>) {
        self.cmds.push(DrawCmd::Clip(clip));
    }
}
