// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The original's GUI framework, reimplemented: anchored rectangles, component
//! styles from UI style files, sprites, text blocks, buttons and the game's
//! screens.
//!
//! The GUI runs on the client thread and produces a [`UiDrawList`] each
//! update; the render thread draws it with [`UiRenderer`]
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

mod color;
mod color_names;
pub mod console;
mod draw;
mod gpu;
pub mod hud;
mod input;
pub mod paint;
mod rect;
pub mod screens;
mod style;
mod text;
mod ui;

pub use color::{Color, parse_color, xna_color};
pub use draw::{DrawCmd, GuiWarm, TextureKey, UiDrawList, UiImage, repeat};
pub use gpu::UiRenderer;
pub use input::{InputEvent, Key, Modifiers, MouseButton};
pub use rect::{Anchor, Offsets, Rect, ScaleBasis};
pub use style::{
    ComponentStyle, CursorKind, CursorSprite, Fallback, SpriteDef, SpriteSheet, State,
    StyleRegistry, StyleSource, Transition, UiSprite,
};
pub use text::Alignment;
pub use ui::{
    Clipboard, DragMode, Layout, MemoryClipboard, MenuOption, NodeId, ScaleMode, SelectMode,
    StyleRef, TooltipPlacement, Ui, UiEvent, UiResources, UiSound,
};
