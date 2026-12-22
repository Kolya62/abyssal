// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What scripted events show: tutorial message boxes, the conversation
//! dialog, interaction icons and bubbles (tutorial icons, `Talk` NPCs).
//! The client feeds it the simulation's event messages and the frame's
//! input; it answers with conversation responses and UI sounds.
//!
//! Rules: docs/specs/tutorial-runtime.md §4, docs/specs/event-actions.md
//! §5.6, §10.33, §11.4, docs/specs/npc-interactions.md §6–§8,
//! docs/specs/gui-layout.md §10.10, docs/specs/character-hud.md §11.1,
//! §11.6.
//!
//! Message boxes of each type are shown one at a time, oldest first
//! (`gui-layout.md` §10.10): the tutorial boxes form one queue, the
//! conversation dialogs and the notifications (type `InGame`) another,
//! default-style boxes a third.

pub mod conversation;
pub mod markers;
pub mod message_box;
pub mod video_panel;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::hud::character::paint;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::{Ui, UiSound};

pub use conversation::{ConversationBox, EventSprite, Portrait, Row};
pub use message_box::{CloseOn, TutorialBox};

/// Matches original behaviour: the default flash lasts 1.5 s
/// (`gui-layout.md` §4.5).
pub const FLASH_TIME: f32 = 1.5;

/// A running flash (`gui-layout.md` §4.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    /// Colour.
    pub color: Color,
    /// Seconds left.
    pub left: f32,
    /// Total duration.
    pub duration: f32,
}

/// Draws a flash over `rect`: the `UIGlow` sprite in the flash colour ×
/// sin((t mod cycle) ÷ cycle × 0.8π).
pub fn draw_flash(ui: &mut Ui, list: &mut UiDrawList, rect: Rect, f: Flash) {
    let cycles = f.duration.trunc().max(1.0);
    let cycle = f.duration / cycles;
    if cycle <= 0.0 || f.left <= 0.0 {
        return;
    }
    let intensity = ((f.left % cycle) / cycle * 0.8 * std::f32::consts::PI).sin();
    let color = f.color.mul_alpha(intensity.max(0.0));
    match ui.resources().styles.sprite("UIGlow").cloned() {
        Some(sprite) => paint::ui_sprite(ui, list, &sprite, rect, color),
        None => list.rect(rect.to_f32(), color.with_own_alpha().to_f32()),
    }
}

/// Draws every sprite of a style for a state (styles such as
/// `UIToggleButton` stack a frame and an arrow).
pub fn draw_style_all(
    ui: &mut Ui,
    list: &mut UiDrawList,
    style: &str,
    state: State,
    rect: Rect,
    color: Option<Color>,
) {
    let Some(st) = ui.resources().styles.style(style).cloned() else {
        return;
    };
    let c = color.unwrap_or(match state {
        State::Hover | State::HoverSelected => st.hover_color,
        State::Pressed => st.pressed_color,
        State::Selected => st.selected_color,
        State::None => st.color,
    });
    let mut sprites: Vec<_> = st.sprites_for(state).cloned().collect();
    if sprites.is_empty() {
        sprites = st.sprites_for(State::None).cloned().collect();
    }
    for s in sprites {
        paint::ui_sprite(ui, list, &s, rect, c);
    }
}

/// A wrapped rich text block.
#[derive(Debug, Clone, PartialEq)]
pub struct RichText {
    /// Wrapped plain text.
    pub wrapped: String,
    /// Plain text and colour ranges (`texts.md` §4).
    pub plain: String,
    /// Ranges.
    pub ranges: Vec<crate::text::RichRange>,
    /// Block size (width = the wrap width, height = the text's).
    pub size: [i32; 2],
    /// Top-left of the text, relative to the caller's base.
    pub origin: [i32; 2],
}

/// Wraps rich `text` in `font` to `width` px (the `GUITextBlock` padding
/// inside).
pub fn wrap_rich(ui: &mut Ui, font: &str, text: &str, width: i32) -> RichText {
    let (plain, ranges) = crate::text::parse_rich(text);
    let pad = ui
        .resources()
        .styles
        .style("GUITextBlock")
        .map_or([0.0; 4], |s| s.padding);
    let inner = (width as f32 - pad[0] - pad[2]).max(1.0);
    let wrapped = paint::font(ui, font)
        .and_then(|f| ui.text_renderer().wrap(&f, &plain, inner).ok())
        .unwrap_or_else(|| plain.clone());
    let h = paint::measure(ui, font, &wrapped)[1] + pad[1] + pad[3];
    RichText {
        wrapped,
        plain,
        ranges,
        size: [width, h.ceil() as i32],
        origin: [pad[0] as i32, pad[1] as i32],
    }
}

/// Draws a rich block at `base` + its origin.
pub fn rich_block(ui: &mut Ui, list: &mut UiDrawList, t: &RichText, base: [i32; 2], color: Color) {
    if t.wrapped.is_empty() || color.a == 0 {
        return;
    }
    let Some(font) = paint::font(ui, "Font") else {
        return;
    };
    let colors = ui.rich_text_colors(&t.plain, &t.ranges, &t.wrapped, color);
    let pad = ui
        .resources()
        .styles
        .style("GUITextBlock")
        .map_or([0.0; 4], |s| s.padding);
    list.cmds.push(DrawCmd::Text {
        font,
        text: t.wrapped.clone(),
        origin: [
            (base[0] + t.origin[0]) as f32 + pad[0],
            (base[1] + t.origin[1]) as f32 + pad[1],
        ],
        color: color.to_f32(),
        scale: 1.0,
        align: abyssal_font::LineAlign::Left,
        colors,
    });
}

/// The frame's input for the event HUD.
pub struct EventInput<'a> {
    /// Seconds since the last frame.
    pub dt: f32,
    /// Pointer position.
    pub mouse: [f32; 2],
    /// The primary button went down this frame.
    pub clicked: bool,
    /// The close key (`Use`, else `Select` when `Use` is a mouse button)
    /// was hit this frame (`tutorial-runtime.md` §4.2).
    pub close_key: bool,
    /// Whether a binding is held (`CloseOnInput`).
    pub input_held: &'a dyn Fn(&str) -> bool,
    /// Whether a world close condition holds (kind 2–6, value).
    pub condition: &'a dyn Fn(u8, &str) -> bool,
    /// Top of the lower inventory area (`character-hud.md` §2).
    pub inventory_top: i32,
}

/// What the event HUD did this frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventOutput {
    /// Conversation responses: (action, option).
    pub responses: Vec<(u16, i32)>,
    /// The conversation box was closed by the player (the simulation must
    /// forget it).
    pub conversation_closed: bool,
    /// UI sounds.
    pub sounds: Vec<UiSound>,
    /// The pointer is over a box (no world clicks).
    pub mouse_on_ui: bool,
    /// A conversation box exists (controls are locked, `npc-interactions.md`
    /// §8.4).
    pub conversation_open: bool,
}

/// The event HUD's state.
#[derive(Debug, Default)]
pub struct EventHud {
    /// Tutorial boxes in creation order (only the first is shown).
    pub tutorial: Vec<TutorialBox>,
    /// Conversation dialogs in creation order (only the first is shown).
    pub dialogs: Vec<ConversationBox>,
    /// Notifications in creation order. They share a queue with the dialogs:
    /// only the oldest box of both is shown.
    pub notices: Vec<TutorialBox>,
    /// The order given to the next in-game box.
    next_order: u64,
    /// The tooltip of the close button: (rect, text).
    tooltip: Option<(Rect, String)>,
    /// Display name of the close key (`None`: both bindings are mouse
    /// buttons, no key and no tooltip).
    pub close_key_name: Option<String>,
    /// The localized `Close` text.
    pub close_text: String,
    layouts: Vec<message_box::TutorialLayout>,
    notice_layout: Option<message_box::TutorialLayout>,
    geometry: Option<conversation::DialogGeometry>,
    mouse: [f32; 2],
}

impl EventHud {
    /// Opens a tutorial box (it waits behind earlier ones).
    pub fn open_box(&mut self, b: TutorialBox) {
        self.tutorial.push(b);
    }

    /// Opens a notification ([`TutorialBox::notification`]): it waits behind
    /// older notifications and an open dialog.
    pub fn notify(&mut self, mut b: TutorialBox) {
        b.in_game.get_or_insert_default().order = self.order();
        self.notices.push(b);
    }

    fn order(&mut self) -> u64 {
        self.next_order += 1;
        self.next_order
    }

    /// The oldest in-game box is a notification (else a dialog, if any).
    fn notice_first(&self) -> bool {
        let notice = self.notices.first().and_then(|b| b.in_game.as_ref());
        match (notice, self.dialogs.first()) {
            (Some(n), Some(d)) => n.order < d.order,
            (n, _) => n.is_some(),
        }
    }

    /// `MessageBoxAction type="close"`: closes every box with the tag,
    /// shown or queued.
    pub fn close_tag(&mut self, tag: &str) {
        for b in &mut self.tutorial {
            if b.tag.eq_ignore_ascii_case(tag) {
                b.close();
            }
        }
    }

    /// `type="clear"`: drops every message box at once, conversation
    /// dialogs included (no animation). True when a dialog was dropped.
    pub fn clear(&mut self) -> bool {
        self.tutorial.clear();
        self.notices.clear();
        let had = !self.dialogs.is_empty();
        self.dialogs.clear();
        had
    }

    /// A conversation text: appended to the open dialog, else a new
    /// dialog (`event-actions.md` §5.6 steps 4–5). A dialog that is
    /// closing does not take more text.
    #[allow(clippy::too_many_arguments)]
    pub fn conversation(
        &mut self,
        row: Row,
        sprite: Option<EventSprite>,
        dialog_type: u8,
        continue_conversation: bool,
        hide_close: bool,
        fade_to_black: bool,
    ) {
        let open = self.dialogs.iter_mut().rev().find(|d| !d.slide.closing);
        match open {
            // A new event sprite on a box without one starts a new box.
            Some(d) if !(sprite.is_some() && d.sprite.is_none()) => {
                d.append(row, continue_conversation, hide_close);
                if sprite.is_some() {
                    d.set_sprite(sprite);
                }
                d.fade_to_black = fade_to_black;
            }
            other => {
                if let Some(d) = other {
                    d.slide.closing = true;
                }
                let mut d =
                    ConversationBox::new(row, dialog_type, continue_conversation, hide_close);
                d.set_sprite(sprite);
                d.fade_to_black = fade_to_black;
                d.order = self.order();
                self.dialogs.push(d);
            }
        }
    }

    /// The simulation closed the dialog showing action `id`.
    pub fn close_conversation(&mut self, id: u16) {
        for d in &mut self.dialogs {
            if d.actions().any(|a| a == id) {
                d.slide.closing = true;
            }
        }
    }

    /// The darkening of the last dialog is on.
    pub fn fade_to_black(&self) -> bool {
        self.dialogs.last().is_some_and(|d| d.fade_to_black)
    }

    /// Advances the boxes and handles the frame's input.
    pub fn update(&mut self, ui: &mut Ui, input: &EventInput<'_>) -> EventOutput {
        let mut out = EventOutput::default();
        self.tooltip = None;
        self.mouse = input.mouse;
        // Tutorial boxes: only the first is shown and updated.
        self.layouts.clear();
        if let Some(b) = self.tutorial.first_mut() {
            match update_box(ui, b, input, &mut out) {
                Some((layout, close)) => {
                    self.set_close_tooltip(close, input.mouse);
                    self.layouts.push(layout);
                }
                None => {
                    self.tutorial.remove(0);
                }
            }
        }
        // The oldest in-game box: a notification or a dialog.
        self.notice_layout = None;
        let notice_first = self.notice_first();
        if notice_first && let Some(b) = self.notices.first_mut() {
            match update_box(ui, b, input, &mut out) {
                Some((layout, close)) => {
                    self.set_close_tooltip(close, input.mouse);
                    self.notice_layout = Some(layout);
                }
                None => {
                    self.notices.remove(0);
                }
            }
        }
        // The conversation dialog.
        self.geometry = None;
        out.conversation_open = !self.dialogs.is_empty();
        if !notice_first && let Some(d) = self.dialogs.first_mut() {
            let mut geo = conversation::geometry(ui, d, input.inventory_top, &mut |ui, t, w| {
                wrap_rich(ui, "Font", t, w)
            });
            if geo.frame.contains(input.mouse) {
                out.mouse_on_ui = true;
            }
            let mut choice = None;
            if !d.slide.closing && d.slide.open > 0.0 {
                if input.clicked {
                    if let Some(r) = geo.arrow
                        && r.contains(input.mouse)
                    {
                        choice = d.press_arrow();
                    } else if let Some((ri, bi)) = geo.button_at(input.mouse)
                        && ri + 1 == d.rows.len()
                    {
                        choice = d.choose(bi);
                    }
                    if choice.is_some() {
                        out.sounds.push(UiSound::Select);
                    }
                } else if input.close_key && d.arrow_key_ready() {
                    if let Some(a) = &mut d.arrow {
                        a.flash = Some(message_box::green_flash(ui));
                    }
                    choice = d.press_arrow();
                }
            }
            if let Some(conversation::Choice::Option {
                action,
                option,
                close,
            }) = choice
            {
                out.responses.push((action, option));
                if close {
                    out.conversation_closed = true;
                }
            }
            if d.update(input.dt) {
                self.dialogs.remove(0);
            } else {
                geo = conversation::geometry(ui, d, input.inventory_top, &mut |ui, t, w| {
                    wrap_rich(ui, "Font", t, w)
                });
                self.geometry = Some(geo);
            }
        }
        out
    }

    /// The close button's tooltip while the mouse is on it.
    fn set_close_tooltip(&mut self, close: Option<Rect>, mouse: [f32; 2]) {
        if let (Some(c), Some(key)) = (close, &self.close_key_name)
            && c.contains(mouse)
        {
            self.tooltip = Some((c, format!("{} ({key})", self.close_text)));
        }
    }

    /// Draws the shown boxes (after the HUD, before the cursor).
    pub fn draw(&mut self, ui: &mut Ui, list: &mut UiDrawList, inventory_top: i32) {
        let (sw, sh) = ui.screen();
        let screen = [sw as f32, sh as f32];
        let g = ui.scale().scale;
        let mouse = self.mouse;
        if let (Some(d), Some(geo)) = (self.dialogs.first(), &self.geometry) {
            let size = conversation::box_size((sw, sh), d.dialog_type, ui.scale().y_scale);
            let rest = message_box::rest_y(inventory_top, size[1], g) as i32;
            conversation::draw(ui, list, d, geo, mouse, rest);
        }
        let shown = [
            (self.notices.first(), self.notice_layout.as_ref()),
            (self.tutorial.first(), self.layouts.first()),
        ];
        for (b, layout) in shown {
            let (Some(b), Some(layout)) = (b, layout) else {
                continue;
            };
            let rest = message_box::rest_y(inventory_top, layout.size[1], g);
            let frame = message_box::frame_rect(&b.slide, layout.size, screen, rest);
            let hover = layout
                .close
                .is_some_and(|r| Rect::new(frame.x + r.x, frame.y + r.y, r.w, r.h).contains(mouse));
            message_box::draw_tutorial(ui, list, b, layout, frame, hover);
        }
    }

    /// Draws the close button's tooltip (front layer).
    pub fn draw_tooltip(&self, ui: &mut Ui, list: &mut UiDrawList) {
        if let Some((r, t)) = &self.tooltip {
            ui.draw_tooltip_at(list, *r, t, crate::ui::TooltipPlacement::BelowCenter);
        }
    }

    /// The tutorial box shown now (tests, objective rows).
    pub fn shown_box(&self) -> Option<&TutorialBox> {
        self.tutorial.first()
    }
}

/// One frame of a shown tutorial or in-game box: input, conditions and the
/// slide. Returns the layout and the close button on screen, or `None` once
/// the box is gone.
fn update_box(
    ui: &mut Ui,
    b: &mut TutorialBox,
    input: &EventInput<'_>,
    out: &mut EventOutput,
) -> Option<(message_box::TutorialLayout, Option<Rect>)> {
    let screen = ui.screen();
    let sc = ui.scale();
    let layout = message_box::tutorial_layout(b, screen, sc.y_scale, &mut |t, w| {
        wrap_rich(ui, "Font", t, w)
    });
    let rest = message_box::rest_y(input.inventory_top, layout.size[1], sc.scale);
    let area = [screen.0 as f32, screen.1 as f32];
    let frame = message_box::frame_rect(&b.slide, layout.size, area, rest);
    let hovered = frame.contains(input.mouse);
    out.mouse_on_ui |= hovered;
    let close = layout
        .close
        .map(|r| Rect::new(frame.x + r.x, frame.y + r.y, r.w, r.h));
    if !b.slide.closing {
        // Notifications close by themselves.
        let expired = b.slide.fully_open()
            && !hovered
            && b.in_game.as_mut().is_some_and(|g| {
                g.shown += input.dt;
                g.shown >= message_box::IN_GAME_TIME
            });
        if expired {
            b.close();
        } else if let Some(c) = close
            && input.clicked
            && c.contains(input.mouse)
        {
            out.sounds.push(UiSound::Select);
            b.close();
        } else if close.is_some() && input.close_key && b.slide.fully_open() {
            // The key presses the button (no sound) and flashes it.
            b.button_flash = Some(message_box::green_flash(ui));
            b.close();
        } else if let Some(cond) = &b.close_on {
            let fired = match cond {
                CloseOn::Input(name) => (input.input_held)(name),
                CloseOn::World(kind, value) => (input.condition)(*kind, value),
            };
            if fired {
                b.flash = Some(message_box::green_flash(ui));
                b.close();
            }
        }
    }
    for f in [&mut b.flash, &mut b.button_flash].into_iter().flatten() {
        f.left -= input.dt;
    }
    (!b.slide.update(input.dt)).then_some((layout, close))
}

/// Shared texture handle type of the markers.
pub type Texture = Arc<std::path::Path>;
