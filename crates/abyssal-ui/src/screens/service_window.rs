// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the windows of the campaign interface share: opening, input,
//! closing with Escape or the secondary mouse button, the dark frame around
//! a tab, the balance in the corner and money texts.
//!
//! Rules: `docs/specs/campaign-ui/README.md` S1–S5.

use crate::UiDrawList;
use crate::color::Color;
use crate::input::{InputEvent, Key};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

pub use crate::screens::store::currency;

// Matches original behaviour: `campaign-ui/README.md` S3.
const NARROW: (f32, f32) = (1.4, 650.0);
const PANEL_WIDTH: f32 = 560.0;

/// A window with its own GUI tree.
pub struct ServiceWindow {
    /// The components.
    pub ui: Ui,
    open: bool,
    screen: (u32, u32),
    resized: bool,
    escape: bool,
    wheel: f32,
}

impl std::fmt::Debug for ServiceWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceWindow")
            .field("open", &self.open)
            .field("screen", &self.screen)
            .finish_non_exhaustive()
    }
}

/// What the player did in one update.
#[derive(Debug, Default)]
pub struct Input {
    /// Component events.
    pub events: Vec<UiEvent>,
    /// Escape was pressed while no text box was being typed in.
    pub escape: bool,
    /// The secondary mouse button was clicked.
    pub secondary: bool,
    /// Notches of the mouse wheel, up is positive.
    pub wheel: f32,
}

impl ServiceWindow {
    /// A closed window.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            open: false,
            screen,
            resized: false,
            escape: false,
            wheel: 0.0,
        })
    }

    /// The window is shown.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Shows the window; the caller builds it.
    pub fn open(&mut self) {
        self.open = true;
        self.escape = false;
    }

    /// Hides the window and drops its components.
    pub fn close(&mut self) {
        self.open = false;
        self.ui.clear();
    }

    /// The window size changed since the last call: build again.
    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    /// Takes an event of the game window. The size and the pointer are
    /// followed while closed too.
    pub fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::Resized(w, h) if *w > 0 && *h > 0 && self.screen != (*w, *h) => {
                self.screen = (*w, *h);
                self.ui.resize(self.screen);
                self.resized = true;
            }
            InputEvent::PointerMoved(_) => {}
            _ if !self.open => return,
            InputEvent::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => self.escape = true,
            InputEvent::Wheel(n) => self.wheel += *n,
            _ => {}
        }
        self.ui.input(ev);
    }

    /// Runs the components for one frame.
    pub fn update(&mut self, dt: f32) -> Input {
        let typing = self.ui.keyboard_focus().is_some();
        let events = self.ui.update(dt);
        Input {
            escape: std::mem::take(&mut self.escape) && !typing,
            wheel: std::mem::take(&mut self.wheel),
            secondary: events
                .iter()
                .any(|e| matches!(e, UiEvent::SecondaryClicked(_))),
            events,
        }
    }

    /// The sounds of the last frames.
    pub fn sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the window, its tooltip and the mouse cursor; `custom` draws
    /// the components made with [`Ui::custom`].
    pub fn draw(
        &mut self,
        list: &mut UiDrawList,
        custom: &mut dyn FnMut(&mut Ui, NodeId, &mut UiDrawList),
    ) {
        if !self.open {
            return;
        }
        self.ui.draw_layers(list, custom);
        self.ui.draw_tooltip_layer(list);
        let (pos, kind) = (self.ui.mouse_pos(), self.ui.cursor_kind());
        self.ui.draw_cursor_at(list, pos, kind);
    }

    /// Clears the window and builds the frame of a tab over the whole
    /// screen. Everything of the tab goes into it.
    pub fn begin(&mut self) -> NodeId {
        let ui = &mut self.ui;
        ui.clear();
        let canvas = ui.canvas();
        // Wider than the UI rectangle on very wide windows.
        let full = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let root = ui.frame(
            Some(canvas),
            Layout::rel(full, 1.0).anchor(Anchor::Center),
            StyleRef::Named("InnerGlow"),
        );
        ui.set_color(root, Color::BLACK);
        let tab = ui.frame(Some(root), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_color(tab, Color::BLACK.scale(0.9));
        tab
    }

    /// Clears the window and builds an invisible frame over the whole
    /// screen: the game stays visible around what goes into it.
    pub fn begin_bare(&mut self) -> NodeId {
        let ui = &mut self.ui;
        ui.clear();
        let canvas = ui.canvas();
        let root = ui.frame(Some(canvas), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(root, false);
        root
    }

    /// The glow and the container most tabs put into their frame.
    pub fn container(&mut self, tab: NodeId) -> NodeId {
        let ui = &mut self.ui;
        glow(ui, tab);
        let c = ui.frame(
            Some(tab),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(c, false);
        ui.recompute();
        c
    }
}

/// The dark glow behind a window or a dialog.
pub fn glow(ui: &mut Ui, parent: NodeId) -> NodeId {
    let g = ui.frame(
        Some(parent),
        Layout::rel(1.25, 1.25).anchor(Anchor::Center),
        StyleRef::Named("OuterGlow"),
    );
    ui.set_color(g, Color::BLACK.scale(0.7));
    g
}

/// The widest a side panel of the crew and clinic tabs gets.
pub fn panel_width(ui: &Ui) -> i32 {
    let (w, h) = ui.screen();
    let width = if (w as f32 / h.max(1) as f32) < NARROW.0 {
        NARROW.1
    } else {
        PANEL_WIDTH
    };
    ((ui.scale().x_scale * width) as i32).max(1)
}

/// The balance element (S2): label and amount at the right end of a row of
/// `height` (relative). Returns the amount's text block.
pub fn balance(ui: &mut Ui, parent: NodeId, height: f32, amount: i32, t: &dyn MenuTexts) -> NodeId {
    let row = ui.group(
        Some(parent),
        Layout::rel(1.0, height),
        true,
        Anchor::TopRight,
    );
    let max = (120.0 * ui.resources().text_scale * ui.scale().scale) as i32;
    let column = ui.group(
        Some(row),
        Layout::rel(1.0, 1.0).limits([0, 0], [max.max(1), i32::MAX]),
        false,
        Anchor::TopRight,
    );
    ui.set_group(column, 0, 0.005, false);
    let label = ui.text(
        Some(column),
        Layout::rel(1.0, 0.5),
        &t.game("campaignstore.balance"),
        Alignment::BOTTOM_RIGHT,
        StyleRef::Default,
    );
    ui.set_text_options(label, Some("Font"), false, Some(true));
    ui.set_auto_scale(label, true, true);
    let value = ui.text(
        Some(column),
        Layout::rel(1.0, 0.5),
        &currency(t, amount),
        Alignment::TOP_RIGHT,
        StyleRef::Default,
    );
    ui.set_text_options(value, Some("SubHeadingFont"), false, None);
    ui.set_text_color(value, Color::WHITE);
    ui.set_auto_scale(value, true, true);
    ui.set_text_scale(value, 1.1);
    value
}

/// The heading of the crew and clinic tabs in its row: the personnel icon
/// and the title in large letters.
pub fn heading(ui: &mut Ui, row: NodeId, title: &str, upper: bool) {
    ui.recompute();
    let r = ui.rect(row);
    let icon = r.h.min(r.w / 4);
    let gap = r.w / 200;
    ui.set_group(row, gap, 0.0, false);
    ui.image(
        Some(row),
        Layout::abs(icon, icon),
        StyleRef::Named("CrewManagementHeaderIcon"),
    );
    let text = ui.text(
        Some(row),
        Layout::abs(r.w - icon - gap, r.h),
        title,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(text, Some("LargeFont"), false, upper.then_some(true));
    ui.set_auto_scale(text, true, true);
    ui.set_focusable(text, false);
}

/// Rows are as wide as a list is when they are made. When `rows` of them,
/// each with its gap `height` high, will not fit, the scroll bar gets its
/// place before that, so that it does not cut them off.
pub fn make_room_for_bar(ui: &mut Ui, list: NodeId, rows: usize, height: i32) {
    let room = ui.rect(ui.list_content(list)).h;
    if rows as i32 * height > room {
        ui.set_list_scroll_always(list, true);
        ui.recompute();
    }
}

/// Shrinks the labels of buttons side by side to the smallest scale any of
/// them needs, so that they look alike.
pub fn same_scale(ui: &mut Ui, buttons: &[NodeId]) {
    for b in buttons {
        ui.set_auto_scale(*b, true, false);
    }
    ui.recompute();
    let least = buttons
        .iter()
        .map(|b| ui.text_scale(*b))
        .fold(f32::INFINITY, f32::min);
    if least.is_finite() {
        for b in buttons {
            ui.freeze_text_scale(*b, least);
        }
    }
}
