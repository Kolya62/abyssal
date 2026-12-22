// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hint box at the top right: an icon, a text, two tick boxes and a
//! button to dismiss it. When which hint appears is the client's business.
//!
//! Rules: docs/specs/hints.md §4.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::events::message_box::{Slide, box_width};
use crate::hud::machines::frame::item_frame_margin;
use crate::input::InputEvent;
use crate::rect::Anchor;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent, UiResources, UiSound};

// Matches original behaviour: hints.md §4.
const WIDTH: f32 = 1.25;
const SIDE: f32 = 64.0;
const TOP_BUTTONS: f32 = 50.0;
const ICON_WIDTH: f32 = 0.15;
const ICON_HEIGHT: f32 = 40.0;
const FLASH: f32 = 0.75;
/// XNA `Orange`.
const ORANGE: Color = Color::rgba(255, 165, 0, 255);

/// The texts every hint box shares.
#[derive(Debug, Clone, Default)]
pub struct HintTexts {
    /// `hintmessagebox.dontshowagain` and its tooltip.
    pub dont_show: [String; 2],
    /// `hintmessagebox.disablehints` and its tooltip.
    pub disable: [String; 2],
    /// `hintmessagebox.dismiss`.
    pub dismiss: String,
}

/// What the player did with the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintAction {
    /// "Don't show again" was ticked or unticked.
    DontShowAgain(bool),
    /// "Disable hints" was ticked or unticked.
    DisableHints(bool),
}

struct Nodes {
    frame: NodeId,
    dont_show: NodeId,
    disable: NodeId,
    dismiss: NodeId,
}

/// The box.
pub struct HintBox {
    ui: Ui,
    texts: HintTexts,
    nodes: Option<Nodes>,
    slide: Slide,
    flash: Option<(Color, f32)>,
    /// Text, icon and its colour, to lay the box out again.
    shown: (String, Option<(SpriteDef, Color)>),
}

impl std::fmt::Debug for HintBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HintBox")
            .field("open", &self.nodes.is_some())
            .field("slide", &self.slide)
            .finish_non_exhaustive()
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl HintBox {
    /// An empty HUD layer.
    pub fn new(
        resources: UiResources,
        size: (u32, u32),
        texts: HintTexts,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(resources, size)?,
            texts,
            nodes: None,
            slide: Slide::default(),
            flash: None,
            shown: Default::default(),
        })
    }

    /// Shows a hint; the icon defaults to an orange "i".
    pub fn open(&mut self, text: &str, icon: Option<(SpriteDef, Color)>) {
        let color = icon.as_ref().map_or(ORANGE, |(_, c)| *c);
        self.shown = (text.to_owned(), icon);
        self.slide = Slide::default();
        self.flash = Some((color, FLASH));
        self.build();
        self.ui.push_sound(UiSound::UiMessage);
    }

    /// A hint is open; one that slides out is not.
    pub fn is_open(&self) -> bool {
        self.nodes.is_some() && !self.slide.closing
    }

    /// Anything of the box is on the screen, also while it slides out.
    pub fn visible(&self) -> bool {
        self.nodes.is_some()
    }

    /// The middle of the button that hides the box, for tests.
    pub fn dismiss_at(&self) -> Option<[f32; 2]> {
        let r = self.ui.rect(self.nodes.as_ref()?.dismiss);
        Some([(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32])
    }

    /// Closes the box.
    pub fn close(&mut self) {
        self.slide.closing = true;
    }

    /// Removes the box at once.
    pub fn clear(&mut self) {
        self.nodes = None;
        self.ui.clear();
    }

    /// The pointer is over the box.
    pub fn mouse_on(&self) -> bool {
        let Some(n) = &self.nodes else { return false };
        self.ui
            .pointer()
            .is_some_and(|p| self.ui.rect(n.frame).contains(p))
    }

    /// A window event.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.ui.resize((*w, *h));
            if self.nodes.is_some() {
                self.build();
            }
        }
        self.ui.input(ev);
    }

    fn build(&mut self) {
        let ui = &mut self.ui;
        ui.clear();
        let g = ui.scale();
        let screen = ui.screen();
        let spacing = item_frame_margin(ui).map(|m| m / 5);
        let width = box_width(screen.0, WIDTH);
        let inner = width - 2 * spacing[0];
        let icon_width = (inner as f32 * ICON_WIDTH) as i32;
        let gap = (inner as f32 * 0.02) as i32;
        let text_width = inner - icon_width - gap;
        let frame = ui.frame_part(
            None,
            Layout::abs(width, 100).anchor(Anchor::TopRight),
            "GUIMessageBox.Hint",
            "GUIFrame",
        );
        let label = ui.text(
            Some(frame),
            Layout::abs(text_width, 0),
            &self.shown.0,
            Alignment(Alignment::LEFT.0 | Alignment::CENTER_Y.0),
            StyleRef::Default,
        );
        ui.set_text_options(label, None, true, None);
        let text_height = ui.fit_text_height(label);
        let icon_height = (g.y_scale * ICON_HEIGHT) as i32;
        let top = (spacing[1] + text_height + spacing[1]).max(icon_height);
        let icon_box = Layout::abs(icon_width, icon_height);
        let icon = match &self.shown.1 {
            Some((sprite, color)) => {
                let id = ui.image_sprite(
                    Some(frame),
                    icon_box,
                    sprite.clone(),
                    ScaleMode::SmallestExtent,
                );
                ui.set_color(id, *color);
                id
            }
            None => {
                let id = ui.image(Some(frame), icon_box, StyleRef::Named("GUIButtonInfo"));
                ui.set_color(id, ORANGE);
                id
            }
        };
        let bottom_width = (inner as f32 * 0.9) as i32;
        let left = spacing[0] + (inner - bottom_width) / 2;
        let ticks_width = (bottom_width as f32 * 0.67) as i32;
        let tick = |ui: &mut Ui, [label, tip]: &[String; 2]| {
            let id = ui.tick_box(
                Some(frame),
                Layout::abs(ticks_width, 0),
                label,
                StyleRef::Default,
            );
            ui.set_tooltip(id, Some(tip.clone()));
            id
        };
        let dont_show = tick(ui, &self.texts.dont_show);
        let disable = tick(ui, &self.texts.disable);
        ui.recompute();
        let row = ui.rect(dont_show).h.max(1);
        let bottom = row * 2;
        let height = spacing[1] * 3 + top + bottom;
        ui.set_abs_size(frame, [width, height]);
        let row_top = height - spacing[1] - bottom;
        let dismiss = ui.button(
            Some(frame),
            Layout::abs((bottom_width as f32 * 0.33) as i32, 0),
            &self.texts.dismiss,
            Alignment(Alignment::CENTER_X.0 | Alignment::CENTER_Y.0),
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_abs_size(label, [text_width, text_height]);
        ui.set_abs_size(icon, [icon_width, icon_height]);
        ui.set_abs_size(dont_show, [ticks_width, row]);
        ui.set_abs_size(disable, [ticks_width, row]);
        ui.recompute();
        let button = ui.rect(dismiss);
        let middle = |h: i32| spacing[1] + (top - h) / 2;
        for (id, at) in [
            (icon, [spacing[0], middle(icon_height)]),
            (label, [spacing[0] + icon_width + gap, middle(text_height)]),
            (dont_show, [left, row_top]),
            (disable, [left, row_top + row]),
            (
                dismiss,
                [
                    left + bottom_width - button.w,
                    row_top + (bottom - button.h) / 2,
                ],
            ),
        ] {
            ui.set_offset(id, at);
        }
        self.nodes = Some(Nodes {
            frame,
            dont_show,
            disable,
            dismiss,
        });
        self.place();
    }

    /// The slide: in from above, out to the right.
    fn place(&mut self) {
        let Some(n) = &self.nodes else { return };
        let g = self.ui.scale().scale;
        let r = self.ui.rect(n.frame);
        let side = (SIDE * g) as i32;
        let rest = (TOP_BUTTONS * g) as i32 + side;
        let open = self.slide.open;
        let at = if self.slide.closing {
            let t = smooth(open - 1.0);
            [side as f32 + (-r.w - side) as f32 * t, rest as f32]
        } else {
            let t = smooth(open);
            [side as f32, -r.h as f32 + (rest + r.h) as f32 * t]
        };
        // Offsets from a right anchor count to the left.
        self.ui.set_offset(n.frame, at.map(|v| v as i32));
    }

    /// One frame.
    pub fn update(&mut self, dt: f32) -> Vec<HintAction> {
        let mut out = Vec::new();
        if self.nodes.is_none() {
            return out;
        }
        if self.slide.update(dt) {
            self.clear();
            return out;
        }
        self.flash = self
            .flash
            .map(|(c, left)| (c, left - dt))
            .filter(|(_, left)| *left > 0.0);
        self.place();
        let events = self.ui.update(dt);
        let Some(n) = &self.nodes else { return out };
        for e in events {
            match e {
                UiEvent::Clicked(id) if id == n.dismiss => self.slide.closing = true,
                UiEvent::Toggled(id, on) if id == n.dont_show => {
                    out.push(HintAction::DontShowAgain(on));
                }
                UiEvent::Toggled(id, on) if id == n.disable => {
                    out.push(HintAction::DisableHints(on));
                }
                _ => {}
            }
        }
        out
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the box without a cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let Some(n) = &self.nodes else { return };
        let rect = self.ui.rect(n.frame);
        self.ui.draw_layers(list, &mut |_, _, _| {});
        if let Some((color, left)) = self.flash {
            let flash = crate::hud::events::Flash {
                color,
                left,
                duration: FLASH,
            };
            crate::hud::events::draw_flash(&mut self.ui, list, rect, flash);
        }
        self.ui.draw_tooltip_layer(list);
    }

    /// Texts that do not fit, for layout checks (at rest).
    pub fn text_problems(&mut self) -> Vec<String> {
        self.slide = Slide {
            open: 1.0,
            closing: false,
        };
        self.place();
        self.ui.update(0.0);
        self.ui.text_problems()
    }
}
