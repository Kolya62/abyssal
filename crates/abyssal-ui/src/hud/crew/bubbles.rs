// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Speech bubbles over characters and items.
//! Rules: docs/specs/chat.md §10.

use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::character::paint;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

/// One speech bubble (§10.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Bubble {
    /// The speaking entity.
    pub entity: u16,
    /// Plain text (tags removed), wrapped.
    pub text: String,
    /// Measured text size.
    pub size: [f32; 2],
    /// Seconds left.
    pub lifetime: f32,
    /// Colour.
    pub color: Color,
    /// Position (world px).
    pub position: [f32; 2],
    /// Previous position.
    pub previous: [f32; 2],
    /// Moving toward the desired position.
    pub moving: bool,
    /// Float-up amount.
    pub float_up: f32,
}

/// A textless bubble (§10.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Textless {
    /// The character.
    pub entity: u16,
    /// Colour.
    pub color: Color,
    /// Seconds left.
    pub lifetime: f32,
    /// Position (world px).
    pub position: [f32; 2],
    /// Position one tick before.
    pub previous: [f32; 2],
}

/// How far a textless bubble is below where a text would be: at the name tag, raised by 5 (§10.4).
const TEXTLESS_BELOW: f32 = 100.0 - 78.0 - 5.0;

/// Bubble duration for a text (§10.1): lerp(1, 8, min(len ÷ 100, 1)).
pub fn duration(text: &str) -> f32 {
    let t = (text.chars().count() as f32 / 100.0).min(1.0);
    1.0 + 7.0 * t
}

/// The speech bubbles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bubbles {
    /// Text bubbles, oldest first.
    pub bubbles: Vec<Bubble>,
    /// Textless bubbles.
    pub textless: Vec<Textless>,
}

impl Bubbles {
    /// Shows a bubble (§10.1). `anchor` = the desired position now;
    /// `speech_bubbles` = the setting; items always get a text bubble.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        entity: u16,
        text: &str,
        color: Color,
        anchor: [f32; 2],
        speech_bubbles: bool,
    ) {
        if !speech_bubbles {
            self.show_textless(entity, color, 1.0, anchor);
            return;
        }
        self.textless.retain(|t| t.entity != entity);
        let plain = strip(text);
        let width = (300.0 * ui.scale().scale) as i32 as f32;
        let wrapped = paint::font(ui, "SmallFont")
            .and_then(|f| ui.text_renderer().wrap(&f, &plain, width).ok())
            .unwrap_or(plain);
        let size = paint::measure(ui, "SmallFont", &wrapped);
        self.bubbles.push(Bubble {
            entity,
            text: wrapped,
            size,
            lifetime: duration(text),
            color,
            position: anchor,
            previous: anchor,
            moving: false,
            float_up: 0.0,
        });
    }

    /// Shows that somebody speaks, without words (§10.4), e.g. through voice chat.
    pub fn show_textless(&mut self, entity: u16, color: Color, duration: f32, anchor: [f32; 2]) {
        if self.bubbles.iter().any(|b| b.entity == entity) {
            return;
        }
        if let Some(t) = self.textless.iter_mut().find(|t| t.entity == entity) {
            t.color = color;
            t.lifetime = t.lifetime.max(duration);
            return;
        }
        let position = [anchor[0], anchor[1] - TEXTLESS_BELOW];
        self.textless.push(Textless {
            entity,
            color,
            lifetime: duration,
            position,
            previous: position,
        });
    }

    /// One tick (§10.3). `anchor(entity)` = the desired position now, or
    /// `None` when the entity is gone.
    pub fn update(&mut self, dt: f32, anchor: &dyn Fn(u16) -> Option<[f32; 2]>) {
        self.textless.retain_mut(|t| {
            t.lifetime -= dt;
            t.previous = t.position;
            match anchor(t.entity) {
                Some([x, y]) => t.position = [x, y - TEXTLESS_BELOW],
                None => return false,
            }
            t.lifetime > 0.0
        });
        let n = self.bubbles.len();
        let mut keep = vec![true; n];
        for i in (0..n).rev() {
            let b = &mut self.bubbles[i];
            b.lifetime -= dt;
            let Some(desired) = anchor(b.entity) else {
                keep[i] = false;
                continue;
            };
            if b.lifetime <= 0.0 {
                keep[i] = false;
                continue;
            }
            b.previous = b.position;
            let d = [desired[0] - b.position[0], desired[1] - b.position[1]];
            let dist = d[0].hypot(d[1]);
            if dist < 1.0 {
                b.moving = false;
            } else if dist > 100.0 || b.moving {
                let speed = (5.0 * dist).clamp(0.0, 1000.0) * dt;
                b.position[0] += d[0] / dist * speed;
                b.position[1] += d[1] / dist * speed * 0.1;
                b.moving = true;
            }
            b.float_up += 5.0 * dt;
            // Newer overlapping bubbles push this older one up.
            let (older, newer) = self.bubbles.split_at_mut(i + 1);
            let b = &mut older[i];
            for o in newer.iter() {
                if (b.position[0] - o.position[0]).abs() < (b.size[0] + o.size[0]) / 2.0
                    && (b.position[1] + b.float_up - o.position[1] - o.float_up).abs()
                        < (b.size[1] + o.size[1]) / 2.0 + 10.0
                {
                    b.float_up += 50.0 * dt;
                }
            }
        }
        let mut k = 0;
        self.bubbles.retain(|_| {
            let r = keep[k];
            k += 1;
            r
        });
    }

    /// Draws the bubbles in world space (§10.3, §10.4): `project` maps a
    /// world point to the screen, `zoom` scales them.
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        alpha: f32,
        zoom: f32,
        mouse: [f32; 2],
        project: &dyn Fn([f32; 2]) -> [f32; 2],
    ) {
        self.draw_textless(ui, list, alpha, zoom, project);
        let g = ui.scale().scale;
        let pad = (15.0 * g) as i32 as f32;
        for b in &self.bubbles {
            let p = [
                b.previous[0] + (b.position[0] - b.previous[0]) * alpha,
                b.previous[1] + (b.position[1] - b.previous[1]) * alpha + b.float_up,
            ];
            let s = project(p);
            let len = b.size[0].hypot(b.size[1]) * zoom;
            let dm = (mouse[0] - s[0]).hypot(mouse[1] - s[1]);
            let near = if dm < len { (dm / len).max(0.5) } else { 1.0 };
            let fade = b.lifetime.min(1.0) * near;
            let w = (b.size[0] + pad) * zoom;
            let h = (b.size[1] + pad) * zoom;
            let rect = Rect::new(
                (s[0] - w / 2.0) as i32,
                (s[1] - h / 2.0) as i32,
                w as i32,
                h as i32,
            );
            let color = b.color.mul_alpha(fade);
            if let Some(sprite) = ui
                .resources()
                .styles
                .sprite("SpeechBubbleIconSliced")
                .cloned()
            {
                paint::ui_sprite(ui, list, &sprite, rect, color);
            } else {
                super::draw_style(
                    ui,
                    list,
                    "SpeechBubbleIconSliced",
                    State::None,
                    rect,
                    Some(color),
                );
            }
            if let Some(f) = paint::font(ui, "SmallFont") {
                list.cmds.push(DrawCmd::Text {
                    font: f,
                    text: b.text.clone(),
                    origin: [s[0] - b.size[0] * zoom / 2.0, s[1] - b.size[1] * zoom / 2.0],
                    color: color.to_f32(),
                    scale: zoom,
                    align: abyssal_font::LineAlign::Left,
                    colors: None,
                });
            }
        }
    }
}

impl Bubbles {
    /// The icon over those who speak without words: it shrinks and fades in its last second.
    fn draw_textless(
        &self,
        ui: &Ui,
        list: &mut UiDrawList,
        alpha: f32,
        zoom: f32,
        project: &dyn Fn([f32; 2]) -> [f32; 2],
    ) {
        let sprite = ui.resources().styles.sprite("SpeechBubbleIcon");
        let Some((texture, source)) =
            sprite.and_then(|s| Some((s.sprite.texture.clone()?, s.sprite.source?)))
        else {
            return;
        };
        for t in &self.textless {
            let left = t.lifetime.min(1.0);
            let at =
                project([0, 1].map(|k| t.previous[k] + (t.position[k] - t.previous[k]) * alpha));
            let size = [source[2], source[3]].map(|s| s as f32 * left * zoom);
            list.quad(
                TextureKey::File(texture.clone()),
                [
                    at[0] - size[0] / 2.0,
                    at[1] - size[1] / 2.0,
                    size[0],
                    size[1],
                ],
                Some(source.map(|v| v as f32)),
                t.color.mul_alpha(left).to_f32(),
            );
        }
    }
}

fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        if c == '‖' {
            inside = !inside;
        } else if !inside {
            out.push(c);
        }
    }
    out
}
