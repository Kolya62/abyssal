// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The conversation dialog of scripted events: an in-game message box with
//! a scrolling list of texts and option buttons, the continue arrow, the
//! event sprite beside it, appending follow-up conversations.
//! Rules: docs/specs/event-actions.md §5.6, docs/specs/npc-interactions.md
//! §8.

use std::path::Path;
use std::sync::Arc;

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::character::paint;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

use super::message_box::{Slide, rest_y};
use super::{Flash, RichText, draw_style_all, rich_block};

/// Matches original behaviour: appended text fades in over 0.5 s, option
/// buttons over 1 s, the list scrolls to the end over 0.5 s.
const TEXT_FADE: f32 = 0.5;
const BUTTON_FADE: f32 = 1.0;
const SCROLL_TIME: f32 = 0.5;
/// Matches original behaviour: the continue arrow fades in over 0.5 s,
/// slides in from 16 px above over 0.33 s after 0.5 s, fades out over
/// 0.33 s; the key works after 0.5 s.
const ARROW_FADE: f32 = 0.5;
const ARROW_SLIDE: f32 = 0.33;
const ARROW_KEY_DELAY: f32 = 0.5;
/// Matches original behaviour: the old event sprite fades by × 0.9 per
/// update; the new one fades in over 0.5 s.
const SPRITE_FADE: f32 = 0.5;

/// An event sprite resolved by the client.
#[derive(Debug, Clone, PartialEq)]
pub struct EventSprite {
    /// The texture.
    pub texture: Arc<Path>,
    /// Source rectangle (x, y, w, h).
    pub source: [f32; 4],
}

/// The speaker's head for the chat head column.
#[derive(Debug, Clone, PartialEq)]
pub struct Portrait {
    /// The texture.
    pub texture: Arc<Path>,
    /// Source rectangle.
    pub source: [f32; 4],
}

/// One conversation text with its options.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The action id (responses name it).
    pub action: u16,
    /// Rich text.
    pub text: String,
    /// Option labels.
    pub options: Vec<String>,
    /// Ending options (−1: the continue arrow closes the box).
    pub ending: Vec<i32>,
    /// The chat head (a speaker with character info and no event sprite).
    pub portrait: Option<Portrait>,
    /// The chosen option (buttons disabled).
    pub chosen: Option<usize>,
    /// Buttons disabled (a later text was appended, or an option chosen).
    pub disabled: bool,
    /// Greyed (a later text was appended).
    pub greyed: bool,
    /// Seconds since appended (fade-in); `None` = shown with the box.
    pub age: Option<f32>,
    /// The fade waits this long (the list had to scroll).
    pub delay: f32,
}

/// The continue arrow (no options).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arrow {
    /// The action whose option 0 it sends.
    pub action: u16,
    /// Seconds since created.
    pub age: f32,
    /// Fading out (`ContinueConversation`): seconds since.
    pub fading: Option<f32>,
    /// Key flash.
    pub flash: Option<Flash>,
}

/// The dialog box.
#[derive(Debug, Clone, PartialEq)]
pub struct ConversationBox {
    /// Texts in order.
    pub rows: Vec<Row>,
    /// 0 Regular, 1 Small, 2 Mission.
    pub dialog_type: u8,
    /// Keep the box open after the continue arrow.
    pub continue_conversation: bool,
    /// The background icon (event sprite) and its alpha.
    pub sprite: Option<(EventSprite, f32)>,
    /// The previous icon fading out.
    pub old_sprite: Option<(EventSprite, f32)>,
    /// The continue arrow.
    pub arrow: Option<Arrow>,
    /// The animation.
    pub slide: Slide,
    /// List scroll: (from, to, time) in px.
    pub scroll: (f32, f32, f32),
    /// Darken the screen.
    pub fade_to_black: bool,
    /// Its place among the in-game boxes (notifications included).
    pub order: u64,
}

/// What a click or key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// An option was chosen: (action, option); the box closes when `close`.
    Option {
        /// Action id.
        action: u16,
        /// Option index (0 for the continue arrow).
        option: i32,
        /// The box closes.
        close: bool,
    },
}

impl ConversationBox {
    /// A new box for the first text.
    pub fn new(row: Row, dialog_type: u8, continue_conversation: bool, hide_close: bool) -> Self {
        let mut b = Self {
            rows: Vec::new(),
            dialog_type,
            continue_conversation,
            sprite: None,
            old_sprite: None,
            arrow: None,
            slide: Slide::default(),
            scroll: (0.0, 0.0, SCROLL_TIME),
            fade_to_black: false,
            order: 0,
        };
        b.push_row(row, hide_close);
        b
    }

    fn push_row(&mut self, row: Row, hide_close: bool) {
        self.arrow = (row.options.is_empty() && !hide_close).then_some(Arrow {
            action: row.action,
            age: 0.0,
            fading: None,
            flash: None,
        });
        self.rows.push(row);
    }

    /// The action ids shown.
    pub fn actions(&self) -> impl Iterator<Item = u16> + '_ {
        self.rows.iter().map(|r| r.action)
    }

    /// Appends a follow-up conversation (`event-actions.md` §5.6 step 4):
    /// earlier rows lose their buttons and turn grey; the new text fades
    /// in.
    pub fn append(&mut self, mut row: Row, continue_conversation: bool, hide_close: bool) {
        for r in &mut self.rows {
            r.disabled = true;
            r.greyed = true;
        }
        row.age = Some(0.0);
        self.continue_conversation = continue_conversation;
        self.push_row(row, hide_close);
    }

    /// Sets the background icon; a different one replaces the old (which
    /// fades out).
    pub fn set_sprite(&mut self, sprite: Option<EventSprite>) {
        let same = match (&self.sprite, &sprite) {
            (Some((a, _)), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.old_sprite = self.sprite.take();
        self.sprite = sprite.map(|s| (s, 0.0));
    }

    /// Advances fades, scrolling and the slide; true once the box is gone.
    pub fn update(&mut self, dt: f32) -> bool {
        for r in &mut self.rows {
            if let Some(a) = &mut r.age {
                *a += dt;
            }
        }
        if let Some(a) = &mut self.arrow {
            a.age += dt;
            if let Some(f) = &mut a.fading {
                *f += dt;
            }
            if let Some(f) = &mut a.flash {
                f.left -= dt;
            }
            if a.flash.is_some_and(|f| f.left <= 0.0) {
                a.flash = None;
            }
        }
        if self
            .arrow
            .is_some_and(|a| a.fading.is_some_and(|f| f >= ARROW_SLIDE))
        {
            self.arrow = None;
        }
        if let Some((_, a)) = &mut self.sprite {
            *a = (*a + dt / SPRITE_FADE).min(1.0);
        }
        if let Some((_, a)) = &mut self.old_sprite {
            *a *= 0.9;
        }
        if self.old_sprite.as_ref().is_some_and(|(_, a)| *a < 0.01) {
            self.old_sprite = None;
        }
        self.scroll.2 += dt;
        self.slide.update(dt)
    }

    /// Clicking option `i` of the last row (`event-actions.md` §5.6 step 7):
    /// every button of the box is disabled, the chosen one shows selected;
    /// an ending option closes the box.
    pub fn choose(&mut self, i: usize) -> Option<Choice> {
        let row = self.rows.last_mut()?;
        if row.disabled || i >= row.options.len() {
            return None;
        }
        row.chosen = Some(i);
        row.disabled = true;
        let close = row.ending.contains(&(i as i32));
        let action = row.action;
        if close {
            self.slide.closing = true;
        }
        Some(Choice::Option {
            action,
            option: i as i32,
            close,
        })
    }

    /// Pressing the continue arrow: option 0, then the box closes, or with
    /// `ContinueConversation` only the arrow fades out.
    pub fn press_arrow(&mut self) -> Option<Choice> {
        let a = self.arrow.as_mut().filter(|a| a.fading.is_none())?;
        let action = a.action;
        let close = !self.continue_conversation;
        if close {
            self.slide.closing = true;
        } else {
            a.fading = Some(0.0);
        }
        Some(Choice::Option {
            action,
            option: 0,
            close,
        })
    }

    /// The arrow takes the key (0.5 s after it appeared, not fading).
    pub fn arrow_key_ready(&self) -> bool {
        self.slide.fully_open()
            && self
                .arrow
                .is_some_and(|a| a.fading.is_none() && a.age >= ARROW_KEY_DELAY)
    }
}

/// The dialog's inner frame size (`npc-interactions.md` §8.1).
pub fn box_size(screen: (u32, u32), dialog_type: u8, y_scale: f32) -> [i32; 2] {
    let (rel_h, min_h) = if dialog_type == 0 {
        (0.2, 256)
    } else {
        (0.15, 128)
    };
    let w = ((screen.0 as f32 * 0.3) as i32).max(512);
    let h = ((screen.1 as f32 * rel_h) as i32).max(min_h);
    [w, h.max((100.0 * y_scale) as i32)]
}

/// A laid-out row.
#[derive(Debug, Clone)]
pub struct RowLayout {
    /// The chat head square.
    pub portrait: Option<Rect>,
    /// The text block (origin relative to the list content's top-left).
    pub text: RichText,
    /// Option buttons: rect and wrapped label.
    pub buttons: Vec<(Rect, RichText)>,
    /// Row height.
    pub height: i32,
}

/// Lays out the rows in a list `width` px wide (`event-actions.md` §5.6
/// step 6): optional chat head of 15 % of the row width, then a column
/// (spacing 5 × g) with the text and one button per option (90 % wide,
/// min height 1.2 × the label height, the `ListBoxElement` padding).
pub fn layout_rows(
    rows: &[Row],
    width: i32,
    g: f32,
    padding: [f32; 4],
    wrap: &mut dyn FnMut(&str, i32) -> RichText,
) -> Vec<RowLayout> {
    let spacing = (5.0 * g) as i32;
    let mut y = 0;
    let mut out = Vec::new();
    for r in rows {
        let head = r.portrait.as_ref().map(|_| (width as f32 * 0.15) as i32);
        let col_x = head.unwrap_or(0);
        let col_w = width - col_x;
        let mut text = wrap(&r.text, col_w);
        text.origin = [col_x, y];
        let mut cy = y + text.size[1];
        let mut buttons = Vec::new();
        for o in &r.options {
            let bw = (col_w as f32 * 0.9) as i32;
            let inner = bw - (padding[0] + padding[2]) as i32;
            let mut label = wrap(o, inner);
            let bh = ((label.size[1] as f32 * 1.2) as i32)
                .max(label.size[1] + (padding[1] + padding[3]) as i32);
            cy += spacing;
            let rect = Rect::new(col_x, cy, bw, bh);
            label.origin = [col_x + padding[0] as i32, cy + (bh - label.size[1]) / 2];
            buttons.push((rect, label));
            cy += bh;
        }
        let height = (cy - y).max(head.unwrap_or(0));
        out.push(RowLayout {
            portrait: head.map(|s| Rect::new(0, y, s, s)),
            text,
            buttons,
            height,
        });
        y += height;
    }
    out
}

/// Geometry of a dialog this frame.
#[derive(Debug, Clone)]
pub struct DialogGeometry {
    /// Inner frame.
    pub frame: Rect,
    /// The list content area.
    pub content: Rect,
    /// Rows (relative to `content`, before scrolling).
    pub rows: Vec<RowLayout>,
    /// Scroll offset (px, subtracted from row y).
    pub scroll: i32,
    /// The continue arrow.
    pub arrow: Option<Rect>,
}

impl DialogGeometry {
    /// The option button under `p`: (row index, option).
    pub fn button_at(&self, p: [f32; 2]) -> Option<(usize, usize)> {
        if !self.content.contains(p) {
            return None;
        }
        for (ri, r) in self.rows.iter().enumerate() {
            for (bi, (b, _)) in r.buttons.iter().enumerate() {
                if self.at(*b).contains(p) {
                    return Some((ri, bi));
                }
            }
        }
        None
    }

    /// A content-relative rect on screen.
    pub fn at(&self, r: Rect) -> Rect {
        Rect::new(
            self.content.x + r.x,
            self.content.y + r.y - self.scroll,
            r.w,
            r.h,
        )
    }
}

/// Computes the geometry of `b` on a `screen` with the lower inventory
/// top at `inventory_top`.
pub fn geometry(
    ui: &mut Ui,
    b: &mut ConversationBox,
    inventory_top: i32,
    wrap: &mut dyn FnMut(&mut Ui, &str, i32) -> RichText,
) -> DialogGeometry {
    let (sw, sh) = ui.screen();
    let sc = ui.scale();
    let g = sc.scale;
    let size = box_size((sw, sh), b.dialog_type, sc.y_scale);
    let rest = rest_y(inventory_top, size[1], g);
    let frame = super::message_box::frame_rect(&b.slide, size, [sw as f32, sh as f32], rest);
    let pad = (16.0 * g) as i32;
    let list = Rect::new(
        frame.x + pad,
        frame.y + pad,
        size[0] - 2 * pad,
        size[1] - 2 * pad,
    );
    let list_pad = ui
        .resources()
        .styles
        .style("GUIListBox")
        .map_or([5.0; 4], |s| s.padding);
    // Matches original behaviour: the scroll bar's thickness is kept free.
    let bar = ((25.0 + 25.0 * g) / 2.0).min((list.h / 3) as f32) as i32;
    let content = Rect::new(
        list.x + list_pad[0] as i32,
        list.y + list_pad[1] as i32,
        list.w - bar - (list_pad[0] + list_pad[2]) as i32,
        list.h - (list_pad[1] + list_pad[3]) as i32,
    );
    let padding = ui
        .resources()
        .styles
        .style("ListBoxElement")
        .map_or([10.0, 5.0, 10.0, 5.0], |s| s.padding);
    let rows = layout_rows(&b.rows, content.w, g, padding, &mut |t, w| wrap(ui, t, w));
    let total: i32 = rows.iter().map(|r| r.height).sum();
    let target = (total - content.h).max(0) as f32;
    if (b.scroll.1 - target).abs() > 0.5 {
        let now = scroll_now(b.scroll);
        b.scroll = (now, target, 0.0);
        if let Some(last) = b.rows.last_mut()
            && last.age.is_some_and(|a| a < 0.1)
        {
            last.delay = SCROLL_TIME;
        }
    }
    let scroll = scroll_now(b.scroll) as i32;
    let arrow = b.arrow.map(|a| {
        let s = ((24.0 * g) as i32).max(24);
        let slide = if a.age < ARROW_FADE {
            16.0 * g
        } else {
            16.0 * g * (1.0 - smooth_step(((a.age - ARROW_FADE) / ARROW_SLIDE).min(1.0)))
        };
        Rect::new(
            frame.right() - (48.0 * g) as i32 - s,
            frame.bottom() - (16.0 * g) as i32 - s - slide as i32,
            s,
            s,
        )
    });
    DialogGeometry {
        frame,
        content,
        rows,
        scroll,
        arrow,
    }
}

fn scroll_now((from, to, t): (f32, f32, f32)) -> f32 {
    from + (to - from) * smooth_step((t / SCROLL_TIME).clamp(0.0, 1.0))
}

/// Draws the dialog.
pub fn draw(
    ui: &mut Ui,
    list: &mut UiDrawList,
    b: &ConversationBox,
    geo: &DialogGeometry,
    mouse: [f32; 2],
    rest_top: i32,
) {
    let g = ui.scale().scale;
    let frame = geo.frame;
    // The event sprite: natural size, left edge at frame left − width ÷
    // 1.25, centred on the resting top edge, fading in with the slide.
    let slide_alpha = smooth_step(b.slide.open.clamp(0.0, 1.0));
    for (s, a) in [&b.old_sprite, &b.sprite].into_iter().flatten() {
        let [_, _, w, h] = s.source;
        let x = frame.x as f32 - w / 1.25;
        let y = rest_top as f32 - h / 2.0 + (frame.y - rest_top) as f32;
        list.quad(
            TextureKey::File(Arc::clone(&s.texture)),
            [x, y, w, h],
            Some(s.source),
            Color::WHITE.mul_alpha(a * slide_alpha).to_f32(),
        );
    }
    // Shadow: black × 0.7 `OuterGlow`, 2 × padding larger on each side.
    let pad = (16.0 * g) as i32;
    let shadow = Rect::new(
        frame.x - 2 * pad,
        frame.y - 2 * pad,
        frame.w + 4 * pad,
        frame.h + 4 * pad,
    );
    draw_style_all(
        ui,
        list,
        "OuterGlow",
        State::None,
        shadow,
        Some(Color::BLACK.mul_alpha(0.7)),
    );
    draw_style_all(ui, list, "DialogBox", State::None, frame, None);
    let text_color = ui
        .resources()
        .styles
        .style("DialogBox")
        .map_or(Color::rgba(228, 217, 167, 255), |s| s.text_color);
    let green = paint::named(ui, "Green", Color::rgba(0, 255, 0, 255));
    let grey = Color::rgba(169, 169, 169, 255).mul_alpha(0.8);
    let el = ui.resources().styles.style("ListBoxElement").cloned();
    list.clip(Some(geo.content.to_f32()));
    for (row, rl) in b.rows.iter().zip(&geo.rows) {
        let (text_alpha, button_alpha) = match row.age {
            None => (1.0, 1.0),
            Some(a) => {
                let a = (a - row.delay).max(0.0);
                ((a / TEXT_FADE).min(1.0), (a / BUTTON_FADE).min(1.0))
            }
        };
        if let (Some(p), Some(r)) = (&row.portrait, rl.portrait) {
            let r = geo.at(r);
            let fit = (r.w as f32 / p.source[2]).min(r.h as f32 / p.source[3]);
            let (w, h) = (p.source[2] * fit, p.source[3] * fit);
            list.quad(
                TextureKey::File(Arc::clone(&p.texture)),
                [
                    r.x as f32 + (r.w as f32 - w) / 2.0,
                    r.y as f32 + (r.h as f32 - h) / 2.0,
                    w,
                    h,
                ],
                Some(p.source),
                Color::WHITE.mul_alpha(text_alpha).to_f32(),
            );
        }
        let color = if row.greyed { grey } else { text_color };
        rich_block(
            ui,
            list,
            &rl.text,
            [geo.content.x, geo.content.y - geo.scroll],
            color.mul_alpha(text_alpha),
        );
        for (i, (rect, label)) in rl.buttons.iter().enumerate() {
            let r = geo.at(*rect);
            let state = if row.chosen == Some(i) {
                State::Selected
            } else if !row.disabled && r.contains(mouse) {
                State::Hover
            } else {
                State::None
            };
            let fill = el.as_ref().map_or(Color::WHITE, |s| match state {
                State::Hover | State::HoverSelected => s.hover_color,
                State::Selected => s.selected_color,
                State::Pressed => s.pressed_color,
                State::None => s.color,
            });
            draw_style_all(
                ui,
                list,
                "ListBoxElement",
                state,
                r,
                Some(fill.mul_alpha(button_alpha)),
            );
            let c = if row.disabled && row.chosen != Some(i) {
                Color::rgba(169, 169, 169, 255)
            } else {
                green
            };
            rich_block(
                ui,
                list,
                label,
                [geo.content.x, geo.content.y - geo.scroll],
                c.mul_alpha(button_alpha),
            );
        }
    }
    list.clip(None);
    if let (Some(a), Some(r)) = (b.arrow, geo.arrow) {
        let alpha = match a.fading {
            Some(f) => 1.0 - (f / ARROW_SLIDE).min(1.0),
            None => (a.age / ARROW_FADE).min(1.0),
        };
        let st = if r.contains(mouse) {
            State::Hover
        } else {
            State::None
        };
        // Bounce (`gui-layout.md` §2.7): after 3 s, up 15 × g × j with j
        // rising by 4/s to 0.5 and back.
        let cycle = a.age % 3.0;
        let bounce = if a.age >= 3.0 && cycle < 0.25 {
            let j = if cycle < 0.125 {
                cycle * 4.0
            } else {
                (0.25 - cycle) * 4.0
            };
            (j * 15.0 * g) as i32
        } else {
            0
        };
        let r = Rect::new(r.x, r.y - bounce, r.w, r.h);
        let start = list.cmds.len();
        let color = ui
            .resources()
            .styles
            .style("GUIButtonVerticalArrow")
            .map_or(Color::WHITE, |s| {
                if st == State::Hover {
                    s.hover_color
                } else {
                    s.color
                }
            });
        draw_style_all(
            ui,
            list,
            "GUIButtonVerticalArrow",
            st,
            r,
            Some(color.mul_alpha(alpha)),
        );
        // Flipped vertically: sample the source bottom to top.
        for cmd in &mut list.cmds[start..] {
            if let DrawCmd::Quad {
                src: Some([_, y, _, h]),
                ..
            } = cmd
            {
                *y += *h;
                *h = -*h;
            }
        }
        if let Some(f) = a.flash {
            super::draw_flash(ui, list, r, f);
        }
    }
}
