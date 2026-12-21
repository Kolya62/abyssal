// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Interaction prompts near the cursor: the focused-item overlay (circle
//! and texts), the focused character's hover texts and the interaction
//! labels of label mode.
//! Rules: `docs/specs/character-hud.md` §10.1–§10.3.

use super::layout::int;
use super::model::{FocusCharacter, FocusItem, HudCamera, LabelItem};
use super::paint;
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::rect::Rect;
use crate::ui::Ui;

// Matches original behaviour: XNA colours of the focus texts and circle.
const CYAN: Color = Color::rgba(0, 255, 255, 255);
const GRAY: Color = Color::rgba(128, 128, 128, 255);
const LIGHT_GRAY: Color = Color::rgba(211, 211, 211, 255);
const LIGHT_BLUE: Color = Color::rgba(173, 216, 230, 255);

/// The focus overlay timer of §10.1.
#[derive(Debug, Clone, Default)]
pub struct FocusOverlay {
    /// The overlay item (kept after the focus is lost, for fading).
    pub item: Option<u16>,
    /// Timer T (0 … 2).
    pub timer: f32,
    /// The overlay item's last model (drawn while fading out).
    last: Option<FocusItem>,
}

impl FocusOverlay {
    /// HUD update (§10.1): grow while something is focused, else fade.
    pub fn update(&mut self, focused: bool, dt: f32) {
        if self.item.is_none() {
            return;
        }
        if focused {
            self.timer = (self.timer + dt).min(2.0);
        } else {
            self.timer = (self.timer - dt).max(0.0);
            if self.timer <= 0.0 {
                self.item = None;
                self.last = None;
            }
        }
    }

    /// HUD draw part (§10.1): a new focus restarts at most at 1.
    pub fn follow(&mut self, focus: Option<&FocusItem>) {
        let id = focus.map(|f| f.item);
        if id.is_some() && id != self.item {
            self.timer = self.timer.min(1.0);
            self.item = id;
        }
        if let Some(f) = focus {
            self.last = Some(f.clone());
        }
    }

    /// The item drawn now.
    pub fn shown(&self) -> Option<&FocusItem> {
        self.last.as_ref().filter(|_| self.timer > 1.0)
    }
}

/// Circle size in px for timer T and the item rect (§10.1).
pub fn circle_size(t: f32, size: [f32; 2]) -> f32 {
    (1.5 * size[0].max(size[1])).clamp(45.0, 100.0) * ((t - 1.0) * 5.0).min(1.0)
}

/// Circle sheet frame for timer T: plays once in 1/3 s, then holds.
pub fn circle_frame(t: f32) -> u32 {
    (((t - 1.0) * 8.0 * 3.0) as i32).clamp(0, 7) as u32
}

/// One laid-out focus text line.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Text.
    pub text: String,
    /// Font slot.
    pub font: &'static str,
    /// Top-left.
    pub pos: [f32; 2],
    /// Colour (before the fade alpha).
    pub color: Color,
}

/// Focus text lines of §10.1 (name, component lines, the contextual line)
/// laid out for `dir` (−1, 0, 1). `measure` gives a line's size in a
/// font.
#[allow(clippy::too_many_arguments)]
pub fn layout_texts(
    item_screen: [f32; 2],
    has_sprite: bool,
    circle: f32,
    dir: i32,
    g: f32,
    lines: &[(String, Color)],
    measure: &mut dyn FnMut(&'static str, &str) -> [f32; 2],
) -> Vec<TextLine> {
    let Some((first, first_color)) = lines.first() else {
        return Vec::new();
    };
    let n = lines.len() as f32;
    let h = measure("Font", first)[1];
    let hs = measure("SubHeadingFont:plain", first);
    let mut start = [item_screen[0], item_screen[1] - (n + 1.0) * h];
    if has_sprite {
        start[0] += int(0.4 * circle * dir as f32) as f32;
        start[1] -= int(0.4 * circle) as f32;
    }
    let mut out = Vec::new();
    let x = if dir == -1 {
        start[0] - hs[0]
    } else {
        start[0]
    };
    out.push(TextLine {
        text: first.clone(),
        font: "SubHeadingFont:plain",
        pos: [x, start[1]],
        color: *first_color,
    });
    start[0] += dir as f32 * 10.0 * g;
    let mut pen = [start[0], start[1] + hs[1]];
    for (text, color) in &lines[1..] {
        let size = measure("SmallFont", text);
        let x = if dir == -1 {
            int(start[0] - size[0]) as f32
        } else {
            pen[0]
        };
        out.push(TextLine {
            text: text.clone(),
            font: "SmallFont",
            pos: [x, pen[1]],
            color: *color,
        });
        pen[1] += h;
    }
    out
}

/// The focus text lines with their colours (§10.1 lines 1–3).
pub fn focus_lines(
    focus: &FocusItem,
    contextual_held: bool,
    contextual: &str,
    more: &str,
) -> Vec<(String, Color)> {
    let mut lines = vec![(focus.name.clone(), Color::rgba(228, 217, 167, 255))];
    let mut seen: Vec<&str> = Vec::new();
    for l in &focus.lines {
        if l.text.is_empty() || seen.contains(&l.text.as_str()) {
            continue;
        }
        seen.push(&l.text);
        lines.push((l.text.clone(), if l.visible { CYAN } else { GRAY }));
    }
    if contextual_held {
        lines.push((contextual.to_owned(), CYAN));
    } else {
        lines.push((more.to_owned(), LIGHT_GRAY.mul_alpha(0.7)));
    }
    lines
}

/// Draws the focus circle and texts (§10.1 draw).
#[allow(clippy::too_many_arguments)]
pub fn draw_focus(
    ui: &mut Ui,
    list: &mut UiDrawList,
    overlay: &FocusOverlay,
    camera: &HudCamera,
    own_x: f32,
    lines: &[(String, Color)],
    time: f32,
    text_color: Color,
) {
    let Some(f) = overlay.shown() else {
        return;
    };
    let t = overlay.timer;
    let screen = camera.to_screen(f.position);
    let size = circle_size(t, f.size);
    if size > 0.0
        && let Some((icon, columns, rows)) = paint::sheet_icon(ui, "FocusIndicator")
    {
        let [x, y, w, h] = icon.source;
        let (cw, ch) = (w / columns as f32, h / rows as f32);
        let frame = circle_frame(t).min(columns * rows - 1);
        let src = [
            x + (frame % columns) as f32 * cw,
            y + (frame / columns) as f32 * ch,
            cw,
            ch,
        ];
        let s = size / cw.max(1.0);
        let (dw, dh) = (cw * s, ch * s);
        list.cmds.push(DrawCmd::Rotated {
            texture: TextureKey::File(std::sync::Arc::clone(&icon.texture)),
            dst: [screen[0] - dw / 2.0, screen[1] - dh / 2.0, dw, dh],
            src: Some(src),
            color: LIGHT_BLUE.mul_alpha(0.3).to_f32(),
            rotation: time,
            pivot: screen,
        });
    }
    let alpha = ((t - 1.0) * 2.0).clamp(0.0, 1.0);
    let dir = (f.position[0] - own_x).signum() as i32;
    let dir = if f.position[0] == own_x { 0 } else { dir };
    let g = ui.scale().scale;
    let mut lines = lines.to_vec();
    if let Some(first) = lines.first_mut() {
        first.1 = text_color;
    }
    let laid = layout_texts(
        screen,
        f.has_sprite,
        size,
        dir,
        g,
        &lines,
        &mut |font, s| paint::measure(ui, font, s),
    );
    for l in laid {
        let c = l.color.mul_alpha(alpha);
        paint::text_with_background(
            ui,
            list,
            l.font,
            &l.text,
            l.pos,
            c,
            Color::BLACK.mul_alpha(0.7 * alpha),
            2.0,
        );
    }
}

/// Draws a focused character's hover texts (§10.2). `hints` are the
/// formatted green lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_hover_texts(
    ui: &mut Ui,
    list: &mut UiDrawList,
    camera: &HudCamera,
    own: [f32; 2],
    f: &FocusCharacter,
    hints: &[String],
    green: Color,
) {
    let d = [f.position[0] - own[0], f.position[1] - own[1]];
    let len = d[0].hypot(d[1]);
    let start = if len > 0.0 {
        let k = len.min(200.0) / len;
        [own[0] + d[0] * k, own[1] + d[1] * k]
    } else {
        own
    };
    let s = camera.to_screen(start);
    let t = paint::measure(ui, "Font", "T");
    let mut pen = [s[0] - t[0] / 2.0, s[1] - t[1]];
    let bg = Color::BLACK.mul_alpha(0.7);
    // Matches original behaviour: the name and title keep their case (the
    // SubHeading font otherwise forces upper case).
    let size = paint::text_with_background(
        ui,
        list,
        "SubHeadingFont:plain",
        &f.name,
        pen,
        f.name_color,
        bg,
        2.0,
    );
    pen[1] += size[1];
    if let Some(title) = &f.title {
        let size = paint::text_with_background(
            ui,
            list,
            "SubHeadingFont:plain",
            title,
            pen,
            f.name_color,
            bg,
            2.0,
        );
        pen[1] += size[1];
    }
    pen[0] += 10.0 * ui.scale().scale;
    let sub_t = paint::measure(ui, "SubHeadingFont", "T")[1];
    for (k, h) in hints.iter().enumerate() {
        // Hints on an opaque black background (the name's is × 0.7).
        paint::text_with_background(ui, list, "SmallFont", h, pen, green, Color::BLACK, 2.0);
        pen[1] += if k == 0 { sub_t } else { t[1] };
    }
}

/// A label of label mode (§10.3), stored in world space.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The item.
    pub item: u16,
    /// Prefab (same-prefab labels may overlap).
    pub prefab: usize,
    /// Text.
    pub text: String,
    /// Top-left (world).
    pub top_left: [f32; 2],
    /// Size in world-at-zoom-1 px (screen size / zoom at creation).
    pub size: [f32; 2],
    /// Item position when the label was made (world).
    pub origin: [f32; 2],
    /// Settled by the overlap removal.
    pub settled: bool,
}

impl Label {
    /// Centre (world).
    pub fn center(&self) -> [f32; 2] {
        [
            self.top_left[0] + self.size[0] / 2.0,
            self.top_left[1] - self.size[1] / 2.0,
        ]
    }

    fn intersects(&self, o: &Label) -> bool {
        let (ax0, ay0) = (self.top_left[0], self.top_left[1] - self.size[1]);
        let (bx0, by0) = (o.top_left[0], o.top_left[1] - o.size[1]);
        ax0 < bx0 + o.size[0]
            && bx0 < ax0 + self.size[0]
            && ay0 < by0 + o.size[1]
            && by0 < ay0 + self.size[1]
    }
}

/// Builds a label's rectangle (§10.3 "Label rectangle"): measured text
/// size / g, top-left at the item shifted left by half the width and down
/// by half the height, inflated by 4 / g, back in world coordinates.
pub fn make_label(item: &LabelItem, text_size: [f32; 2], g: f32, camera: &HudCamera) -> Label {
    let size = [text_size[0] / g, text_size[1] / g];
    let s = camera.to_screen(item.position);
    let m = 4.0 / g;
    let tl = [s[0] - size[0] / 2.0 - m, s[1] + size[1] / 2.0 - m];
    let full = [size[0] + 2.0 * m, size[1] + 2.0 * m];
    let world = camera.to_world(tl);
    let z = camera.zoom.max(f32::EPSILON);
    Label {
        item: item.item,
        prefab: item.prefab,
        text: item.name.clone(),
        top_left: world,
        size: [full[0] / z, full[1] / z],
        origin: item.position,
        settled: false,
    }
}

/// Overlap removal of §10.3: sort by distance of the centre from `from`;
/// repeatedly move the first unsettled label that intersects another 10
/// units away from `from`; finally mark all settled.
pub fn remove_overlaps(labels: &mut [Label], from: [f32; 2]) {
    let dist = |l: &Label| {
        let c = l.center();
        (c[0] - from[0]).hypot(c[1] - from[1])
    };
    labels.sort_by(|a, b| {
        dist(a)
            .partial_cmp(&dist(b))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let n = labels.len();
    let max = (n * n).max(100);
    for _ in 0..max {
        let mut moved = false;
        'outer: for i in 0..n {
            if labels[i].settled {
                continue;
            }
            for j in 0..n {
                if i == j {
                    continue;
                }
                let same = labels[i].prefab == labels[j].prefab && {
                    let (a, b) = (labels[i].origin, labels[j].origin);
                    (a[0] - b[0]).hypot(a[1] - b[1]) <= 1.0
                };
                if !same && labels[i].intersects(&labels[j]) {
                    let c = labels[i].center();
                    let d = [c[0] - from[0], c[1] - from[1]];
                    let len = d[0].hypot(d[1]);
                    let u = if len > 0.0 {
                        [d[0] / len, d[1] / len]
                    } else {
                        [0.0, 1.0]
                    };
                    labels[i].top_left[0] += u[0] * 10.0;
                    labels[i].top_left[1] += u[1] * 10.0;
                    moved = true;
                    break 'outer;
                }
            }
        }
        if !moved {
            break;
        }
    }
    for l in labels.iter_mut() {
        l.settled = true;
    }
}

/// A label's screen rect.
pub fn label_screen(l: &Label, camera: &HudCamera) -> [f32; 4] {
    let s = camera.to_screen(l.top_left);
    [s[0], s[1], l.size[0] * camera.zoom, l.size[1] * camera.zoom]
}

/// Draws the labels (§10.3 drawing); returns the hovered label's item.
#[allow(clippy::too_many_arguments)]
pub fn draw_labels(
    ui: &mut Ui,
    list: &mut UiDrawList,
    labels: &[Label],
    positions: &dyn Fn(u16) -> Option<[f32; 2]>,
    camera: &HudCamera,
    mouse: [f32; 2],
    normal: Color,
    hover: Color,
) -> Option<u16> {
    let rects: Vec<[f32; 4]> = labels.iter().map(|l| label_screen(l, camera)).collect();
    let hovered = rects.iter().position(|r| {
        mouse[0] >= r[0] && mouse[0] < r[0] + r[2] && mouse[1] >= r[1] && mouse[1] < r[1] + r[3]
    });
    let g = ui.scale().scale;
    let zoom = camera.zoom;
    let background =
        paint::style_sprite(ui, "InteractionLabelBackground", crate::style::State::None).or_else(
            || {
                ui.resources()
                    .styles
                    .sprite("InteractionLabelBackground")
                    .cloned()
            },
        );
    let draw_line = |list: &mut UiDrawList, k: usize, color: Color| {
        let Some(p) = positions(labels[k].item) else {
            return;
        };
        let target = camera.to_screen(p);
        let r = rects[k];
        let d = (g * zoom).max(1.0);
        let (x0, y0, x1, y1) = (r[0] + d, r[1] + d, r[0] + r[2] - d, r[1] + r[3] - d);
        if target[0] >= x0 && target[0] <= x1 && target[1] >= y0 && target[1] <= y1 {
            return;
        }
        let from = [target[0].clamp(x0, x1), target[1].clamp(y0, y1)];
        paint::line(list, from, target, 2.0, color.mul_alpha(0.5));
    };
    let order: Vec<usize> = (0..labels.len()).filter(|&k| Some(k) != hovered).collect();
    for &k in &order {
        draw_line(list, k, normal);
    }
    let draw_box = |ui: &mut Ui, list: &mut UiDrawList, k: usize, color: Color| {
        let r = rects[k];
        if let Some(bg) = &background {
            paint::ui_sprite(
                ui,
                list,
                bg,
                Rect::new(r[0] as i32, r[1] as i32, r[2] as i32, r[3] as i32),
                color.mul_alpha(0.7),
            );
        }
        let inset = 4.0 * zoom / g;
        paint::text(
            ui,
            list,
            "SubHeadingFont:plain",
            &labels[k].text,
            [r[0] + inset, r[1] + inset],
            color,
            zoom / g,
        );
    };
    for &k in &order {
        draw_box(ui, list, k, normal);
    }
    if let Some(h) = hovered {
        draw_line(list, h, hover);
        draw_box(ui, list, h, hover);
    }
    hovered.map(|k| labels[k].item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_timer_and_circle() {
        let mut o = FocusOverlay::default();
        let f = FocusItem {
            item: 7,
            position: [0.0; 2],
            size: [40.0, 20.0],
            has_sprite: true,
            name: "Cabinet".into(),
            lines: Vec::new(),
        };
        o.follow(Some(&f));
        for _ in 0..90 {
            o.update(true, 1.0 / 60.0);
        }
        assert!(o.timer > 1.4 && o.timer < 1.6);
        assert!(o.shown().is_some());
        // 1.5 × 40 = 60, fully grown after 0.2 s.
        assert_eq!(circle_size(1.5, f.size), 60.0);
        assert!((circle_size(1.1, f.size) - 30.0).abs() < 1e-3);
        assert_eq!(circle_size(1.5, [10.0, 10.0]), 45.0);
        assert_eq!(circle_frame(1.0), 0);
        assert_eq!(circle_frame(1.2), 4);
        assert_eq!(circle_frame(1.9), 7);
        // Another item restarts at most at 1.
        let g = FocusItem { item: 8, ..f };
        o.follow(Some(&g));
        assert_eq!(o.timer, 1.0);
        for _ in 0..200 {
            o.update(false, 1.0 / 60.0);
        }
        assert!(o.item.is_none() && o.shown().is_none());
    }

    #[test]
    fn texts_mirror_left_of_the_character() {
        let lines = vec![
            ("Door".to_owned(), Color::WHITE),
            ("[E] Open".to_owned(), CYAN),
        ];
        let mut m = |font: &'static str, s: &str| {
            let w = s.len() as f32
                * if font.starts_with("SubHeadingFont") {
                    10.0
                } else {
                    7.0
                };
            [
                w,
                if font.starts_with("SubHeadingFont") {
                    20.0
                } else {
                    14.0
                },
            ]
        };
        let right = layout_texts([500.0, 500.0], true, 60.0, 1, 1.0, &lines, &mut m);
        // start = (500 + 24, 500 − 3 × 14 − 24) = (524, 434).
        assert_eq!(right[0].pos, [524.0, 434.0]);
        assert_eq!(right[1].pos, [534.0, 454.0]);
        let left = layout_texts([500.0, 500.0], true, 60.0, -1, 1.0, &lines, &mut m);
        assert_eq!(left[0].pos, [476.0 - 40.0, 434.0]);
        assert_eq!(left[1].pos, [466.0 - 56.0, 454.0]);
        let above = layout_texts([500.0, 500.0], false, 60.0, 0, 1.0, &lines, &mut m);
        assert_eq!(above[0].pos, [500.0, 458.0]);
        assert_eq!(above[1].pos, [500.0, 478.0]);
    }

    #[test]
    fn labels_do_not_overlap_after_removal() {
        let camera = HudCamera::default();
        let items: Vec<LabelItem> = (0..6)
            .map(|k| LabelItem {
                item: k,
                prefab: k as usize,
                position: [k as f32 * 15.0, 0.0],
                name: format!("Item {k}"),
            })
            .collect();
        let mut labels: Vec<Label> = items
            .iter()
            .map(|i| make_label(i, [80.0, 20.0], 1.0, &camera))
            .collect();
        remove_overlaps(&mut labels, [0.0, -200.0]);
        for (i, a) in labels.iter().enumerate() {
            assert!(a.settled);
            for b in &labels[i + 1..] {
                assert!(!a.intersects(b), "{a:?} {b:?}");
            }
        }
        // Deterministic.
        let mut again: Vec<Label> = items
            .iter()
            .map(|i| make_label(i, [80.0, 20.0], 1.0, &camera))
            .collect();
        remove_overlaps(&mut again, [0.0, -200.0]);
        assert_eq!(labels, again);
    }

    #[test]
    fn same_prefab_labels_may_overlap() {
        let camera = HudCamera::default();
        let a = LabelItem {
            item: 1,
            prefab: 3,
            position: [0.0, 0.0],
            name: "Lamp".into(),
        };
        let b = LabelItem {
            item: 2,
            ..a.clone()
        };
        let mut labels = vec![
            make_label(&a, [40.0, 20.0], 1.0, &camera),
            make_label(&b, [40.0, 20.0], 1.0, &camera),
        ];
        remove_overlaps(&mut labels, [0.0, -100.0]);
        assert_eq!(labels[0].top_left, labels[1].top_left);
    }
}
