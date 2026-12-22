// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The full-screen picture of a submarine that can be moved and zoomed.
//!
//! Rules: `docs/specs/tab-menu.md` §5.1a.

use std::path::Path;
use std::sync::Arc;

use abyssal_formats::sub_info::SubInfo;

use super::main_menu::MenuTexts;
use super::new_game::{fill_specs, sub_display_name};
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey};
use crate::hud::character::paint;
use crate::rect::{Anchor, Rect};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};
use crate::{InputEvent, MouseButton, UiDrawList, UiResources};

// Matches original behaviour: the numbers of tab-menu.md §5.1a.
const WATER: [f32; 4] = [0.051, 0.149, 0.271, 1.0];
const SHADE: Color = Color::rgba(0, 0, 0, 165);
const FIRST_ZOOM: f32 = 0.7;
const MAX_ZOOM: f32 = 2.0;
const KEY_SPEED: f32 = 20.0 * 60.0;
const FOLLOW: f32 = 10.0;
/// Zoom per notch of the wheel, in parts of the zoom.
const NOTCH: f32 = 120.0 / 1000.0;

/// A sprite of the picture; places in world units, Y down.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewSprite {
    /// The texture file (`None`: plain white).
    pub texture: Option<Arc<Path>>,
    /// The point it turns about.
    pub pivot: [f32; 2],
    /// Top left corner from there, before turning.
    pub offset: [f32; 2],
    /// Size.
    pub size: [f32; 2],
    /// Rotation, clockwise.
    pub rotation: f32,
    /// Source rectangle in texels (negative sizes mirror).
    pub src: [f32; 4],
    /// Straight RGBA.
    pub color: [f32; 4],
}

/// Rooms that belong together: x, y, width, height, Y down.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRoom {
    /// The name shown under the mouse.
    pub name: String,
    /// Its hulls.
    pub hulls: Vec<[f32; 4]>,
}

/// What the picture shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewPicture {
    /// Back to front.
    pub sprites: Vec<PreviewSprite>,
    /// The named rooms.
    pub rooms: Vec<PreviewRoom>,
    /// Closed doors.
    pub doors: Vec<[f32; 4]>,
    /// Smallest and largest corner of everything but the wires.
    pub bounds: [[f32; 2]; 2],
}

/// The movement keys held down.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PreviewKeys {
    /// Right minus left, down minus up.
    pub direction: [f32; 2],
    /// Shift.
    pub fast: bool,
    /// Control.
    pub slow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    centre: [f32; 2],
    zoom: f32,
    wanted: f32,
    least: f32,
    speed: [f32; 2],
}

impl View {
    /// The whole picture in the middle of a screen.
    fn of(p: &PreviewPicture, screen: [f32; 2]) -> Self {
        let [lo, hi] = p.bounds;
        let m = ((hi[0] - lo[0]) / screen[0]).max((hi[1] - lo[1]) / screen[1]);
        let m = if m.is_finite() && m > 0.0 { m } else { 1.0 };
        let zoom = (FIRST_ZOOM / m).min(MAX_ZOOM);
        Self {
            centre: [0, 1].map(|i| (lo[i] + hi[i]) / 2.0),
            zoom,
            wanted: zoom,
            least: (0.4 / m).min(0.1),
            speed: [0.0; 2],
        }
    }

    fn to_screen(self, p: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| (p[i] - self.centre[i]) * self.zoom + screen[i] / 2.0)
    }

    fn to_world(self, p: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| (p[i] - screen[i] / 2.0) / self.zoom + self.centre[i])
    }
}

/// The preview; it exists while it is open.
pub struct SubPreviewUi {
    ui: Ui,
    screen: [f32; 2],
    behind: NodeId,
    area: NodeId,
    title: NodeId,
    close: NodeId,
    specs: NodeId,
    rows: NodeId,
    waiting: String,
    picture: Option<PreviewPicture>,
    view: Option<View>,
    wheel: f32,
    middle: bool,
    mouse: [f32; 2],
}

impl std::fmt::Debug for SubPreviewUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubPreviewUi")
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}

impl SubPreviewUi {
    /// Opens it for `sub`; its picture follows with
    /// [`SubPreviewUi::set_picture`].
    pub fn open(
        res: UiResources,
        screen: (u32, u32),
        t: &dyn MenuTexts,
        sub: &SubInfo,
        vanilla: bool,
    ) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(res, screen)?;
        let full = Layout::rel(1.0, 1.0);
        let blocker = ui.frame(None, full, StyleRef::Named("GUIBackgroundBlocker"));
        let none = StyleRef::None;
        let behind = ui.button(Some(blocker), full, "", Alignment::CENTER, none);
        let centred = Layout::rel(0.9, 0.9).anchor(Anchor::Center);
        let frame = ui.frame(Some(blocker), centred, StyleRef::Default);
        ui.recompute();
        let r = ui.rect(frame);
        let edge = (100.0 * ui.scale().scale) as i32;
        let area = Layout::abs(r.w - edge, r.h - edge).anchor(Anchor::Center);
        let area = ui.custom(Some(frame), area);
        ui.set_focusable(area, true);
        let bar = ui.frame(Some(area), Layout::rel(1.0, 0.07), none);
        ui.set_color(bar, SHADE);
        let row = Layout::rel(0.97, 5.0 / 7.0).anchor(Anchor::Center);
        let row = ui.group(Some(bar), row, true, Anchor::CenterLeft);
        ui.recompute();
        let r = ui.rect(row);
        // Abyssal: the button is as wide as its word needs.
        let title = ui.text(
            Some(row),
            Layout::abs(0, r.h),
            &sub_display_name(t, sub),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        let close = ui.button(
            Some(row),
            Layout::abs(0, r.h),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let word = ui.text_width(close).ceil() as i32 + (24.0 * ui.scale().scale) as i32;
        let w = ((r.w as f32 * 0.05) as i32).max(word);
        ui.set_abs_size(close, [w, r.h]);
        ui.set_abs_size(title, [r.w - w, r.h]);
        // Abyssal: a small screen's bar is lower than the letters.
        let [wide, high] = ui.text_size(title);
        let fit = (r.h as f32 / high.max(1.0)).min((r.w - w) as f32 / wide.max(1.0));
        ui.set_text_scale(title, fit.min(1.0));
        ui.set_focusable(title, true);
        let a = ui.rect(area);
        let at = [a.w as f32 * 0.015, a.h as f32 * 0.07].map(|v| v as i32);
        let place = Layout::rel(0.4, 0.93).offset(at[0], at[1]);
        // The shade ends with the texts. It lies beside the list: resizing
        // the list or what holds it would scale the rows.
        let specs = ui.frame(Some(area), place, none);
        ui.set_color(specs, Color::TRANSPARENT);
        let shade = ui.frame(Some(specs), Layout::rel(1.0, 1.0), none);
        ui.set_color(shade, SHADE);
        ui.recompute();
        let r = ui.rect(specs);
        let rows = ui.list_box(Some(specs), Layout::abs(r.w, r.h), none);
        ui.set_list_selectable(rows, false);
        ui.set_list_spacing(rows, (5.0 * ui.scale().scale) as i32);
        ui.recompute();
        let content = ui.list_content(rows);
        fill_specs(&mut ui, content, t, sub, vanilla, "Font");
        ui.recompute();
        let lines = ui.children(content);
        let bottom = lines.iter().map(|&n| ui.rect(n).bottom()).max();
        let bar_bottom = r.y;
        let high = bottom.map_or(0, |b| b - bar_bottom + (10.0 * ui.scale().scale) as i32);
        let most = a.bottom() - bar_bottom;
        ui.set_abs_size(shade, [r.w, high.clamp(0, most.max(0))]);
        ui.set_visible(specs, false);
        ui.recompute();
        let waiting = t.game_opt("generatingsubmarinepreview");
        Ok(Self {
            ui,
            screen: [screen.0 as f32, screen.1 as f32],
            behind,
            area,
            title,
            close,
            specs,
            rows,
            waiting: waiting.unwrap_or_else(|| t.game("loading")),
            picture: None,
            view: None,
            wheel: 0.0,
            middle: false,
            mouse: [0.0; 2],
        })
    }

    /// The submarine is read.
    pub fn set_picture(&mut self, picture: PreviewPicture) {
        self.view = Some(View::of(&picture, self.screen));
        self.picture = Some(picture);
    }

    /// Input.
    pub fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::Resized(w, h) => {
                self.ui.resize((*w, *h));
                self.screen = [*w as f32, *h as f32];
            }
            InputEvent::Wheel(lines) => self.wheel += lines,
            InputEvent::Button {
                button: MouseButton::Middle,
                pressed,
            } => self.middle = *pressed,
            _ => {}
        }
        self.ui.input(ev);
    }

    /// One frame; `true` = it was closed (`escape`: that key was pressed).
    pub fn update(&mut self, dt: f32, keys: PreviewKeys, escape: bool) -> bool {
        let events = self.ui.update(dt);
        let clicked = |id| events.contains(&UiEvent::Clicked(id));
        if escape || clicked(self.behind) || clicked(self.close) {
            return true;
        }
        let on = self.ui.mouse_on();
        self.ui.set_visible(self.specs, on == Some(self.title));
        let mouse = self.ui.mouse_pos();
        let moved = [0, 1].map(|i| mouse[i] - self.mouse[i]);
        self.mouse = mouse;
        let wheel = std::mem::take(&mut self.wheel);
        let Some(v) = &mut self.view else {
            return false;
        };
        let pace = KEY_SPEED / v.zoom
            * if keys.fast { 2.0 } else { 1.0 }
            * if keys.slow { 0.5 } else { 1.0 };
        for i in 0..2 {
            v.speed[i] += (keys.direction[i] - v.speed[i]) * (dt * FOLLOW).min(1.0);
            v.centre[i] += v.speed[i] * pace * dt;
        }
        if on == Some(self.area) {
            let held = v.to_world(mouse, self.screen);
            v.wanted = (v.wanted + wheel * NOTCH * v.zoom).clamp(v.least, MAX_ZOOM);
            v.zoom += (v.wanted - v.zoom) * (dt * FOLLOW).min(1.0);
            let now = v.to_world(mouse, self.screen);
            for i in 0..2 {
                v.centre[i] += held[i] - now[i];
                if self.middle || self.ui.primary_held() {
                    v.centre[i] -= moved[i] / v.zoom;
                }
            }
        }
        false
    }

    /// The sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<crate::UiSound> {
        self.ui.take_sounds()
    }

    /// Draws it; `cursor`: nothing above it draws one.
    pub fn draw(&mut self, list: &mut UiDrawList, cursor: bool) {
        let area = self.area;
        let (view, screen, waiting) = (self.view, self.screen, self.waiting.clone());
        let hover = self.ui.mouse_on() == Some(area);
        let mouse = self.ui.mouse_pos();
        let picture = self.picture.as_ref();
        let mut part = |ui: &mut Ui, id: NodeId, list: &mut UiDrawList| {
            if id != area {
                return;
            }
            let r = ui.rect(area);
            let grown = Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2);
            list.rect(grown.to_f32(), [0.0, 0.0, 0.0, 1.0]);
            let inner = Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2).to_f32();
            let outer = list.clip_inside(inner);
            list.rect(inner, WATER);
            match (picture, view) {
                (Some(p), Some(v)) => {
                    draw_picture(list, p, v, screen, inner);
                    draw_marks(ui, list, p, v, screen, hover.then_some(mouse));
                }
                _ => {
                    let size = paint::measure(ui, "Font", &waiting);
                    let at = [0, 1].map(|i| inner[i] + (inner[i + 2] - size[i]) / 2.0);
                    paint::text(
                        ui,
                        list,
                        "Font",
                        &waiting,
                        at.map(f32::round),
                        Color::WHITE,
                        1.0,
                    );
                }
            }
            list.clip(outer);
        };
        if cursor {
            self.ui.draw_with(list, &mut part);
        } else {
            self.ui.draw_layers(list, &mut part);
        }
    }

    /// What does not fit (`AGENTS.md` §5): the layout tests expect nothing.
    pub fn layout_problems(&mut self) -> Vec<String> {
        self.ui.set_visible(self.specs, true);
        self.ui.recompute();
        let mut out = Vec::new();
        let area = self.ui.rect(self.area);
        let specs = self.ui.rect(self.specs);
        if specs.bottom() > area.bottom() || specs.right() > area.right() {
            out.push(format!("the specs {specs:?} leave {area:?}"));
        }
        let content = self.ui.list_content(self.rows);
        for row in self.ui.children(content) {
            let r = self.ui.rect(row);
            if r.bottom() > area.bottom() {
                out.push(format!("{r:?} below {area:?}"));
            }
        }
        let mut ids = vec![self.title, self.close];
        let mut open = self.ui.children(content);
        while let Some(id) = open.pop() {
            open.extend(self.ui.children(id));
            ids.push(id);
        }
        for id in ids {
            let (r, [w, h]) = (self.ui.rect(id), self.ui.text_size(id));
            if w > r.w as f32 + 1.0 || h > r.h as f32 + 1.0 {
                out.push(format!("{w} × {h} px of text in {r:?}"));
            }
        }
        out
    }

    /// The specs are shown.
    pub fn specs_shown(&self) -> bool {
        self.ui.is_visible(self.specs)
    }
}

fn draw_picture(
    list: &mut UiDrawList,
    p: &PreviewPicture,
    v: View,
    screen: [f32; 2],
    inside: [f32; 4],
) {
    for s in &p.sprites {
        let pivot = v.to_screen(s.pivot, screen);
        let at = [0, 1].map(|i| pivot[i] + s.offset[i] * v.zoom);
        let size = s.size.map(|n| n * v.zoom);
        // A circle about the pivot holds the turned sprite.
        let reach = |i: usize| s.offset[i].abs().max((s.offset[i] + s.size[i]).abs());
        let reach = reach(0).hypot(reach(1)) * v.zoom;
        let far = (0..2)
            .any(|i| pivot[i] + reach < inside[i] || pivot[i] - reach > inside[i] + inside[i + 2]);
        if far {
            continue;
        }
        let (texture, src) = match &s.texture {
            Some(path) => (TextureKey::File(Arc::clone(path)), Some(s.src)),
            None => (TextureKey::White, None),
        };
        let dst = [at[0], at[1], size[0], size[1]];
        list.cmds.push(if s.rotation == 0.0 {
            DrawCmd::Quad {
                texture,
                dst,
                src,
                color: s.color,
            }
        } else {
            DrawCmd::Rotated {
                texture,
                dst,
                src,
                color: s.color,
                rotation: s.rotation,
                pivot,
            }
        });
    }
}

/// Rooms, doors and the name under the mouse.
fn draw_marks(
    ui: &mut Ui,
    list: &mut UiDrawList,
    p: &PreviewPicture,
    v: View,
    screen: [f32; 2],
    mouse: Option<[f32; 2]>,
) {
    let at = mouse.map(|m| v.to_world(m, screen));
    let place = |r: &[f32; 4]| {
        let [x, y] = v.to_screen([r[0], r[1]], screen);
        [x, y, r[2] * v.zoom, r[3] * v.zoom]
    };
    let inside =
        |r: &[f32; 4]| at.is_some_and(|m| (0..2).all(|i| m[i] >= r[i] && m[i] < r[i] + r[i + 2]));
    let outline = |list: &mut UiDrawList, room: &PreviewRoom, w: f32, color: Color| {
        for r in room.hulls.iter().map(place) {
            paint::outline(list, r, color, w);
        }
    };
    let (under, others): (Vec<_>, Vec<_>) =
        (p.rooms.iter()).partition(|room| room.hulls.iter().any(inside));
    // Matches original behaviour: pure blue and red.
    for room in others {
        outline(list, room, 2.0, Color::rgba(0, 0, 255, 255));
    }
    for &room in &under {
        outline(list, room, 4.0, Color::rgba(255, 0, 0, 255));
    }
    let green = ui.resources().styles.color("Green").unwrap_or(Color::WHITE);
    for door in &p.doors {
        list.rect(place(door), green.mul_alpha(0.5).to_f32());
    }
    for (room, m) in under.iter().zip(mouse) {
        let size = paint::measure(ui, "Font", &room.name);
        let back = [m[0] + 10.0, m[1], size[0] + 30.0, size[1] + 30.0];
        list.rect(back, [0.0, 0.0, 0.0, 1.0]);
        let at = [back[0] + 15.0, back[1] + 15.0].map(f32::round);
        paint::text(ui, list, "Font", &room.name, at, Color::WHITE, 1.0);
    }
}
