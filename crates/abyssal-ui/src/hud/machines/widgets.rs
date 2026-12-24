// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shared widgets of the machine interfaces: the drag handle with its
//! icon and settings button, indicator lights, digital displays and
//! colour helpers. Rules: `docs/specs/machine-interfaces.md` §2.2, §2.8.

use super::MachineInput;
use super::frame::{GuiFrameDef, clamp_into, item_frame_margin, overlaps};
use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::rect::{Anchor, Rect};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// What a drag handle did this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragResult {
    /// Nothing.
    None,
    /// The frame moved to a valid place (offset stored).
    Moved,
    /// A drop at an invalid place was refused (revert, flash, sound).
    Refused,
}

/// A frame's drag handle (§2.2).
#[derive(Debug, Clone)]
pub struct DragHandle {
    /// The handle covering the frame (`None`: not draggable).
    pub handle: Option<NodeId>,
    /// The drag icon.
    pub icon: Option<NodeId>,
    /// The settings button.
    pub settings: Option<NodeId>,
    drag: Option<Drag>,
}

#[derive(Debug, Clone, Copy)]
struct Drag {
    start_mouse: [f32; 2],
    start_offset: [i32; 2],
    valid: bool,
}

impl DragHandle {
    /// Adds the handle as the frame's first children.
    pub fn build(ui: &mut Ui, frame: NodeId, def: &GuiFrameDef, locked: bool) -> Self {
        if !def.draggable {
            return Self {
                handle: None,
                icon: None,
                settings: None,
                drag: None,
            };
        }
        let handle = ui.frame(Some(frame), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_color(handle, Color::TRANSPARENT);
        ui.set_enabled(handle, !locked);
        let margin = item_frame_margin(ui);
        let (mut icon, mut settings) = (None, None);
        if !def.hide_drag_icons {
            let m = margin[1] / 4;
            let fw = ui.rect(frame).w;
            let i = ui.image(
                Some(handle),
                Layout::abs(fw, m)
                    .anchor(Anchor::TopCenter)
                    .offset(0, m / 2)
                    .limits([0, m], [i32::MAX, i32::MAX]),
                StyleRef::Named("GUIDragIndicatorHorizontal"),
            );
            ui.set_focusable(i, false);
            icon = Some(i);
            let b = (margin[1] as f32 * 0.4) as i32;
            let s = ui.button(
                Some(handle),
                Layout::abs(b, b)
                    .anchor(Anchor::TopLeft)
                    .offset(b / 4, b / 4)
                    .limits([b, b], [i32::MAX, i32::MAX]),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSettings"),
            );
            settings = Some(s);
        }
        Self {
            handle: Some(handle),
            icon,
            settings,
            drag: None,
        }
    }

    /// Runs one frame of dragging. `interactive_on`: the mouse is on a
    /// control (presses there do not start a drag). `frames`: every
    /// interface frame of the item (validation).
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ui: &mut Ui,
        frame: NodeId,
        frame_rect: Rect,
        offset: &mut [i32; 2],
        locked: bool,
        input: &MachineInput,
        interactive_on: bool,
        drag_area: Rect,
        frames: &[(NodeId, Rect, bool)],
    ) -> DragResult {
        let Some(handle) = self.handle else {
            return DragResult::None;
        };
        ui.set_enabled(handle, !locked);
        if locked {
            self.drag = None;
            return DragResult::None;
        }
        let Some(d) = self.drag else {
            let on_frame = ui.mouse_on().is_some_and(|m| {
                let mut cur = Some(m);
                while let Some(c) = cur {
                    if c == frame {
                        return true;
                    }
                    cur = ui.node_parent(c);
                }
                false
            });
            if input.primary_down && frame_rect.contains(input.mouse) && on_frame && !interactive_on
            {
                self.drag = Some(Drag {
                    start_mouse: input.mouse,
                    start_offset: *offset,
                    valid: true,
                });
            }
            return DragResult::None;
        };
        if input.primary_held {
            let want = [
                d.start_offset[0] + (input.mouse[0] - d.start_mouse[0]) as i32,
                d.start_offset[1] + (input.mouse[1] - d.start_mouse[1]) as i32,
            ];
            let base = Rect::new(
                frame_rect.x - offset[0],
                frame_rect.y - offset[1],
                frame_rect.w,
                frame_rect.h,
            );
            let moved = Rect::new(base.x + want[0], base.y + want[1], base.w, base.h);
            let c = clamp_into(moved, drag_area);
            let new = [c.x - base.x, c.y - base.y];
            if new != *offset {
                ui.set_screen_offset(frame, new);
                ui.recompute();
            }
            // Validation: the drag icon must not cover another frame.
            let icon = self
                .icon
                .map_or(Rect::new(c.x, c.y, c.w, 14), |i| ui.rect(i));
            let w = ui.screen().0 as f32;
            let h = ui.screen().1 as f32;
            let valid = !frames.iter().any(|&(other, r, visible)| {
                other != frame
                    && visible
                    && !(r.w as f32 >= 0.9 * w && r.h as f32 >= 0.9 * h)
                    && overlaps(icon, r)
            });
            if !valid && d.valid {
                ui.flash(frame, None);
            }
            self.drag = Some(Drag { valid, ..d });
            if valid && new != *offset {
                *offset = new;
                return DragResult::Moved;
            }
            *offset = new;
            return DragResult::None;
        }
        self.drag = None;
        if !d.valid {
            *offset = d.start_offset;
            ui.set_screen_offset(frame, *offset);
            ui.recompute();
            ui.flash(frame, None);
            return DragResult::Refused;
        }
        DragResult::Moved
    }
}

/// A named UI colour (`gui.*` slots and style colours), else `fallback`.
pub fn named(ui: &Ui, name: &str, fallback: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(fallback)
}

/// An XNA framework colour by name.
pub fn xna(name: &str) -> Color {
    crate::color::xna_color(name).unwrap_or(Color::WHITE)
}

/// XNA's colour × scalar: every channel scaled (alpha too), clamped.
/// The draw list blends straight alpha: to make a colour of it that much
/// transparent use [`Color::mul_alpha`].
pub fn scaled(c: Color, k: f32) -> Color {
    let k = k.max(0.0);
    let f = |v: u8| (f32::from(v) * k).clamp(0.0, 255.0) as u8;
    Color::rgba(f(c.r), f(c.g), f(c.b), f(c.a))
}

/// Gradient over evenly spaced colours (`t` 0…1).
pub fn gradient(colors: &[Color], t: f32) -> Color {
    match colors.len() {
        0 => Color::WHITE,
        1 => colors[0],
        n => {
            let t = t.clamp(0.0, 1.0) * (n - 1) as f32;
            let i = (t.floor() as usize).min(n - 2);
            colors[i].lerp(colors[i + 1], t - i as f32)
        }
    }
}

/// An indicator light (§2.8): a tick box with an `IndicatorLight*` style
/// whose label uses `SubHeadingFont` in `TextColorNormal`.
pub fn indicator(ui: &mut Ui, parent: NodeId, layout: Layout, label: &str, style: &str) -> NodeId {
    let id = ui.tick_box(Some(parent), layout, label, StyleRef::Named(style));
    if let Some(l) = ui.tick_box_label(id) {
        ui.set_text_options(l, Some("SubHeadingFont"), false, None);
        let c = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        ui.set_text_color(l, c);
        // Labels shrink to fit (they are normalized per group, §2.8).
        ui.set_auto_scale(l, true, false);
    }
    id
}

/// Lights an indicator (selected = lit) without an event.
pub fn light(ui: &mut Ui, id: NodeId, lit: bool) {
    if ui.ticked(id) != lit {
        ui.set_ticked(id, lit);
    }
}

/// Sets a label of a tick box or a text block's font, alignment and
/// auto-scaling.
pub fn text_setup(
    ui: &mut Ui,
    id: NodeId,
    font: &'static str,
    wrap: bool,
    auto_h: bool,
    auto_v: bool,
) {
    let label = ui.tick_box_label(id).unwrap_or(id);
    ui.set_text_options(label, Some(font), wrap, None);
    if auto_h || auto_v {
        ui.set_auto_scale(label, auto_h, auto_v);
    }
}

/// The width of `text` in a font slot at scale 1 (0 without the font).
pub fn measure(ui: &mut Ui, font: &'static str, text: &str) -> f32 {
    let Some(f) = ui.font(font) else { return 0.0 };
    ui.text_renderer().measure(&f, text).map_or(0.0, |(w, _)| w)
}

/// Sizes a text block to its text's width ("sized to its text").
pub fn fit_width(ui: &mut Ui, id: NodeId, font: &'static str, text: &str) {
    // The block is exactly as wide as its text (no padding).
    ui.set_text_padding(id, [0.0; 4]);
    let mut w = measure(ui, font, text).ceil() as i32 + 1;
    if w <= 1 {
        // No font: an estimate keeps the label readable.
        w = (text.chars().count() as f32 * 9.0 * ui.scale().scale) as i32;
    }
    ui.set_limits(id, [w, 0], [w, i32::MAX]);
}

/// A horizontal line (`HorizontalLine`, fixed height 2).
pub fn hline(ui: &mut Ui, parent: NodeId, w: f32) -> NodeId {
    let id = ui.frame(
        Some(parent),
        Layout::rel(w, 0.01)
            .anchor(Anchor::Center)
            .limits([0, 2], [i32::MAX, 2]),
        StyleRef::Named("HorizontalLine"),
    );
    ui.set_focusable(id, false);
    id
}

/// A vertical line (`VerticalLine`, fixed width 2).
pub fn vline(ui: &mut Ui, parent: NodeId) -> NodeId {
    let id = ui.frame(
        Some(parent),
        Layout::rel(0.01, 1.0).limits([2, 0], [2, i32::MAX]),
        StyleRef::Named("VerticalLine"),
    );
    ui.set_focusable(id, false);
    id
}

/// The picture of a style in a state.
pub fn style_icon(ui: &Ui, style: &str, state: State) -> Option<Icon> {
    let style = ui.resources().styles.style(style)?;
    let sprite = &style.sprites_for(state).next()?.sprite;
    let [x, y, w, h] = sprite.source?.map(|v| v as f32);
    Some(Icon {
        texture: std::sync::Arc::clone(sprite.texture.as_ref()?),
        source: [x, y, w, h],
        origin: [0.5; 2],
    })
}

/// Draws a sprite centred on its origin at `pos` with a uniform scale,
/// rotation (clockwise rad) and colour.
pub fn sprite(
    list: &mut crate::draw::UiDrawList,
    icon: &Icon,
    pos: [f32; 2],
    scale: [f32; 2],
    rotation: f32,
    color: Color,
) {
    let [_, _, w, h] = icon.source;
    let o = [icon.origin[0] * w * scale[0], icon.origin[1] * h * scale[1]];
    let dst = [pos[0] - o[0], pos[1] - o[1], w * scale[0], h * scale[1]];
    let texture = crate::draw::TextureKey::File(std::sync::Arc::clone(&icon.texture));
    if rotation == 0.0 {
        list.quad(
            texture,
            dst,
            Some(icon.source),
            color.with_own_alpha().to_f32(),
        );
    } else {
        list.cmds.push(crate::draw::DrawCmd::Rotated {
            texture,
            dst,
            src: Some(icon.source),
            color: color.with_own_alpha().to_f32(),
            rotation,
            pivot: pos,
        });
    }
}

/// Draws a line between two points as a rotated quad of `icon` (or a
/// white quad) of `width` pixels. The colour is taken as it is: a
/// transparent one is not made more transparent by its own alpha.
pub fn line(
    list: &mut crate::draw::UiDrawList,
    icon: Option<&Icon>,
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    color: Color,
) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    if len <= 0.0 {
        return;
    }
    let angle = d[1].atan2(d[0]);
    let dst = [a[0], a[1] - width / 2.0, len, width];
    let (texture, src) = match icon {
        Some(i) => (
            crate::draw::TextureKey::File(std::sync::Arc::clone(&i.texture)),
            Some(i.source),
        ),
        None => (crate::draw::TextureKey::White, None),
    };
    list.cmds.push(crate::draw::DrawCmd::Rotated {
        texture,
        dst,
        src,
        color: color.to_f32(),
        rotation: angle,
        pivot: a,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_and_scaling() {
        let c = gradient(
            &[Color::rgba(0, 0, 0, 255), Color::rgba(200, 0, 0, 255)],
            0.5,
        );
        assert_eq!(c.r, 100);
        assert_eq!(
            scaled(Color::rgba(200, 100, 50, 200), 0.5),
            Color::rgba(100, 50, 25, 100)
        );
        assert_eq!(scaled(Color::WHITE, -1.0), Color::TRANSPARENT);
    }
}
