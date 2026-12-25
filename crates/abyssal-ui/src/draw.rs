// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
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
    /// An image made at run time (e.g. the status monitor's baked
    /// blueprint), identified by its id.
    Image(Arc<UiImage>),
    /// A playing video's current picture, by the id given when it started
    /// (`docs/adr/0022-video-playback.md`); not drawn until the render
    /// thread has registered the video.
    Video(u64),
}

/// RGBA8 pixels (straight alpha) made at run time. Two images are the same
/// texture iff their ids are equal: give every distinct content a new id.
#[derive(Debug, Clone)]
pub struct UiImage {
    /// Identity of the content.
    pub id: u64,
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// Row-major RGBA8 pixels.
    pub rgba: Vec<u8>,
}

impl PartialEq for UiImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for UiImage {}

impl std::hash::Hash for UiImage {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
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
    /// A textured quad rotated about a pivot (sprites drawn with a
    /// rotation, e.g. meter pointers).
    Rotated {
        /// The texture.
        texture: TextureKey,
        /// Destination rectangle before the rotation: x, y, width, height.
        dst: [f32; 4],
        /// Source rectangle in texture pixels (`None` = whole texture).
        src: Option<[f32; 4]>,
        /// Tint, straight RGBA.
        color: [f32; 4],
        /// Rotation in radians, clockwise on screen.
        rotation: f32,
        /// Pivot of the rotation in pixels.
        pivot: [f32; 2],
    },
    /// A textured quad blended as "2× multiply" (destination × 2 × source):
    /// grey 0.5 keeps the destination, darker darkens, brighter brightens
    /// (approximated). The health window's limb silhouette and highlights
    /// (`character-hud.md` §7.4).
    Multiply {
        /// The texture.
        texture: TextureKey,
        /// Destination rectangle in pixels.
        dst: [f32; 4],
        /// Source rectangle in texture pixels (`None` = whole texture).
        src: Option<[f32; 4]>,
        /// Tint, straight RGBA.
        color: [f32; 4],
    },
    /// A texture repeated over a rectangle from a start point the renderer
    /// picks anew in every frame it draws: static that flickers as fast as
    /// the screen, not as the GUI is rebuilt (`campaign-ui/01` §5.2).
    Noise {
        /// The texture.
        texture: TextureKey,
        /// The repeated part in texture pixels: x, y, width, height.
        source: [f32; 4],
        /// Destination rectangle in pixels.
        dst: [f32; 4],
        /// Pixels per texture pixel.
        scale: f32,
        /// Tint, straight RGBA.
        color: [f32; 4],
    },
    /// Clip everything after this to a rectangle in pixels (`None`: no clip).
    Clip(Option<[f32; 4]>),
    /// Draw everything after this additively (XNA's additive blend: source ×
    /// source alpha + destination) or, with `false`, normally again.
    Additive(bool),
}

/// Splits `area` into repetitions of `source` (both x, y, width, height),
/// drawn `scale` pixels per texel and starting `start` texels into it. Gives
/// each part's destination and source rectangle.
pub fn repeat(
    source: [f32; 4],
    [x, y, w, h]: [f32; 4],
    start: [f32; 2],
    scale: f32,
    mut part: impl FnMut([f32; 4], [f32; 4]),
) {
    let [sx, sy, sw, sh] = source;
    // Noise scales come close to zero now and then: keep the count of
    // repetitions sane.
    let scale = scale.max(0.25);
    if sw < 1.0 || sh < 1.0 {
        return;
    }
    let mut top = 0.0;
    let mut v = start[1].rem_euclid(sh);
    while top < h {
        let part_h = (sh - v).min((h - top) / scale);
        let mut left = 0.0;
        let mut u = start[0].rem_euclid(sw);
        while left < w {
            let part_w = (sw - u).min((w - left) / scale);
            part(
                [x + left, y + top, part_w * scale, part_h * scale],
                [sx + u, sy + v, part_w, part_h],
            );
            left += (part_w * scale).max(0.5);
            u = 0.0;
        }
        top += (part_h * scale).max(0.5);
        v = 0.0;
    }
}

/// What the render thread should get ready before the GUI needs it
/// (`docs/adr/0027-interface-hitches.md`): texture files to load in the
/// background and fonts warmed up in the background. Two are the same iff
/// they are the same objects.
#[derive(Debug, Clone)]
pub struct GuiWarm {
    /// Texture files, in load order.
    pub textures: Arc<[Arc<Path>]>,
    /// Faces rasterised ahead of use.
    pub fonts: Option<Arc<abyssal_font::FontWarmup>>,
    /// For a round; else for the menus. Large pictures of the one are not
    /// kept during the other.
    pub round: bool,
}

impl PartialEq for GuiWarm {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.textures, &other.textures)
            && match (&self.fonts, &other.fonts) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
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
    /// Resources to get ready in the background (the newest one counts).
    pub warm: Option<GuiWarm>,
}

impl UiDrawList {
    /// An empty list for a screen of `screen` pixels.
    pub fn new(screen: (u32, u32)) -> Self {
        Self {
            screen,
            clear: [0.0, 0.0, 0.0, 1.0],
            cmds: Vec::new(),
            warm: None,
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

    /// Makes the commands from number `from` on more transparent.
    pub fn fade_from(&mut self, from: usize, alpha: f32) {
        for cmd in self.cmds.iter_mut().skip(from) {
            match cmd {
                DrawCmd::Text { color, colors, .. } => {
                    color[3] *= alpha;
                    if let Some(all) = colors {
                        let faded = |c: &[f32; 4]| [c[0], c[1], c[2], c[3] * alpha];
                        *all = all.iter().map(faded).collect();
                    }
                }
                DrawCmd::Quad { color, .. }
                | DrawCmd::Rotated { color, .. }
                | DrawCmd::Multiply { color, .. }
                | DrawCmd::Noise { color, .. } => color[3] *= alpha,
                DrawCmd::Clip(_) | DrawCmd::Additive(_) => {}
            }
        }
    }

    /// Draws the following commands additively (`true`) or normally.
    pub fn additive(&mut self, on: bool) {
        self.cmds.push(DrawCmd::Additive(on));
    }

    /// Sets the clip rectangle for the following commands.
    pub fn clip(&mut self, clip: Option<[f32; 4]>) {
        self.cmds.push(DrawCmd::Clip(clip));
    }

    /// Clips to the part of `r` inside the clip rectangle in force; returns
    /// that one, to be set again afterwards.
    pub fn clip_inside(&mut self, r: [f32; 4]) -> Option<[f32; 4]> {
        let outer = self.cmds.iter().rev().find_map(|c| match c {
            DrawCmd::Clip(c) => Some(*c),
            _ => None,
        });
        let outer = outer.flatten();
        let inside = outer.map_or(r, |o| {
            let (x, y) = (r[0].max(o[0]), r[1].max(o[1]));
            let right = (r[0] + r[2]).min(o[0] + o[2]);
            let bottom = (r[1] + r[3]).min(o[1] + o[3]);
            [x, y, (right - x).max(0.0), (bottom - y).max(0.0)]
        });
        self.clip(Some(inside));
        outer
    }
}
