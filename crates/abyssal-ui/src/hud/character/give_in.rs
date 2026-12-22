// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The button with which an incapacitated player gives in instead of
//! waiting for help.
//!
//! Rules: `docs/specs/character-hud.md` §9.

use crate::style::CursorKind;
use crate::{
    Alignment, Anchor, InputEvent, Layout, NodeId, Rect, StyleRef, Ui, UiDrawList, UiEvent,
    UiResources, UiSound,
};

const STYLE: &str = "GUIButtonLarge";
/// Size and distance from the top, as shares of the screen.
const SIZE: [f32; 2] = [0.1, 0.02];
const TOP: f32 = 0.01;
const LEAST: [i32; 2] = [150, 20];

/// The button at the top of the screen.
pub struct GiveInUi {
    ui: Ui,
    button: NodeId,
    shown: bool,
}

impl std::fmt::Debug for GiveInUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GiveInUi")
            .field("shown", &self.shown)
            .finish_non_exhaustive()
    }
}

impl GiveInUi {
    /// The hidden button; `text`: `GiveInButton`, `help`:
    /// `GiveInHelpSingleplayer`.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        text: &str,
        help: &str,
    ) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(res, screen)?;
        let canvas = ui.canvas();
        let style = if ui.resources().styles.style(STYLE).is_some() {
            StyleRef::Named(STYLE)
        } else {
            StyleRef::Default
        };
        let button = ui.button(
            Some(canvas),
            Layout::rel(SIZE[0], SIZE[1])
                .anchor(Anchor::TopCenter)
                .rel_offset(0.0, TOP),
            text,
            Alignment::CENTER,
            style,
        );
        ui.set_limits(button, LEAST, [i32::MAX, i32::MAX]);
        ui.set_auto_scale(button, true, false);
        ui.set_tooltip(button, Some(help.to_owned()));
        ui.set_visible(button, false);
        ui.recompute();
        Ok(Self {
            ui,
            button,
            shown: false,
        })
    }

    /// Shows or hides the button.
    pub fn show(&mut self, shown: bool) {
        if self.shown != shown {
            self.shown = shown;
            self.ui.set_visible(self.button, shown);
        }
    }

    /// The height the button takes at the top (px), 0 while it is hidden:
    /// the end-round button and the boss bars move down for it.
    pub fn height(&self) -> i32 {
        if self.shown { self.rect().h } else { 0 }
    }

    /// Where the button is.
    pub fn rect(&self) -> Rect {
        self.ui.rect(self.button)
    }

    /// Size of its text as drawn (px).
    pub fn text_size(&self) -> [f32; 2] {
        self.ui.text_size(self.button)
    }

    /// Input; true when the button took it.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev {
            self.ui.resize((*w, *h));
            return false;
        }
        // It may appear under a resting mouse.
        if !self.shown && !matches!(ev, InputEvent::PointerMoved(_) | InputEvent::PointerLeft) {
            return false;
        }
        self.ui.input(ev);
        self.mouse_on_ui() && matches!(ev, InputEvent::Button { .. })
    }

    /// One frame: the button was clicked.
    pub fn update(&mut self, dt: f32) -> bool {
        self.ui.update(dt).contains(&UiEvent::Clicked(self.button)) && self.shown
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// The mouse is on the button.
    pub fn mouse_on_ui(&self) -> bool {
        self.shown && self.ui.mouse_on().is_some()
    }

    /// The cursor it asks for.
    pub fn cursor_kind(&self) -> Option<CursorKind> {
        self.mouse_on_ui().then(|| self.ui.cursor_kind())
    }

    /// Draws it with its tool tip.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.ui.draw_layers(list, &mut |_, _, _| {});
        self.ui.draw_tooltip_layer(list);
    }
}
