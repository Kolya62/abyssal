// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! HUD parts tied to the world and the top of the screen: timed-action
//! progress bars, the top-centre messages, name tags and health bars of
//! other characters, and the ranged weapon crosshair.
//! Rules: `docs/specs/character-hud.md` §10.4, §10.5, §12, §13.3.

use super::model::{CrosshairModel, HudCamera, MoodIcon, OtherCharacter, SprayModel};
use super::paint;
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::Rect;
use crate::ui::Ui;

/// A key of a progress bar (what it belongs to).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarKey {
    /// An entity.
    Entity(u16),
    /// A wall section.
    Section(u16, usize),
}

/// One HUD progress bar (§10.4).
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressBar {
    /// Key.
    pub key: BarKey,
    /// World position (drawn frame), relative to the parent sub's drawn
    /// position when it has one.
    pub position: [f32; 2],
    /// The parent submarine: C's sub when the bar was created (§10.4
    /// "Position frame").
    pub parent: Option<usize>,
    /// Progress 0–1.
    pub progress: f32,
    /// Empty colour.
    pub empty: Color,
    /// Full colour.
    pub full: Color,
    /// Text key and the looked-up text.
    pub text_key: Option<String>,
    /// Text shown.
    pub text: Option<String>,
    /// Size in screen px.
    pub size: [f32; 2],
    /// Fade timer.
    pub fade: f32,
}

/// A request for a bar (§10.4 "A request …").
#[derive(Debug, Clone, PartialEq)]
pub struct BarRequest {
    /// Key.
    pub key: BarKey,
    /// World position (drawn frame).
    pub position: [f32; 2],
    /// The controlled character's current submarine (the parent of a new
    /// bar).
    pub parent: Option<usize>,
    /// Progress.
    pub progress: f32,
    /// Empty colour.
    pub empty: Color,
    /// Full colour.
    pub full: Color,
    /// Text key.
    pub text_key: Option<String>,
    /// Size.
    pub size: [f32; 2],
}

/// The bars of the controlled character.
#[derive(Debug, Clone, Default)]
pub struct ProgressBars {
    /// Bars in creation order.
    pub bars: Vec<ProgressBar>,
}

impl ProgressBars {
    /// Creates or updates a bar. `lookup` finds a text; a missing key shows
    /// the raw value only when the bar is created (§10.4, quirk 9).
    ///
    /// `subs` are the submarines' drawn positions by index: the position is
    /// stored relative to the bar's parent sub, so the bar moves with it.
    pub fn request(
        &mut self,
        r: BarRequest,
        lookup: &dyn Fn(&str) -> Option<String>,
        subs: &[[f32; 2]],
    ) {
        let relative = |parent: Option<usize>| {
            let o = parent
                .and_then(|s| subs.get(s))
                .copied()
                .unwrap_or([0.0; 2]);
            [r.position[0] - o[0], r.position[1] - o[1]]
        };
        match self.bars.iter_mut().find(|b| b.key == r.key) {
            Some(b) => {
                b.empty = r.empty;
                b.full = r.full;
                if b.text_key != r.text_key {
                    b.text = r.text_key.as_deref().and_then(lookup);
                    b.text_key = r.text_key;
                }
                b.position = relative(b.parent);
                b.fade = b.fade.max(1.0);
                b.progress = r.progress.clamp(0.0, 1.0);
                b.size = r.size;
            }
            None => {
                let text = r
                    .text_key
                    .as_deref()
                    .map(|k| lookup(k).unwrap_or_else(|| k.to_owned()));
                self.bars.push(ProgressBar {
                    key: r.key,
                    position: relative(r.parent),
                    parent: r.parent,
                    progress: r.progress.clamp(0.0, 1.0),
                    empty: r.empty,
                    full: r.full,
                    text_key: r.text_key,
                    text,
                    size: r.size,
                    fade: 1.0,
                });
            }
        }
    }

    /// One tick (§4.1 step 2e): bars with an expired fade are removed, the
    /// others fade.
    pub fn tick(&mut self, dt: f32) {
        self.bars.retain(|b| b.fade > 0.0);
        for b in &mut self.bars {
            b.fade -= dt;
        }
    }

    /// Draws every bar (§10.4 drawing).
    /// `subs`: the submarines' drawn positions by index (parents).
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, camera: &HudCamera, subs: &[[f32; 2]]) {
        for b in &self.bars {
            let alpha = b.fade.clamp(0.0, 1.0);
            let p = bar_anchor(b, camera, subs);
            let [w, h] = b.size;
            paint::outline(
                list,
                [p[0], p[1], w, h],
                Color::WHITE.mul_alpha(alpha * 0.8),
                1.0,
            );
            let fill = b.empty.lerp(b.full, b.progress).mul_alpha(alpha);
            list.rect(fill_rect(p, b.size, b.progress), fill.to_f32());
            if let Some(t) = &b.text {
                let size = paint::measure(ui, "SmallFont", t);
                let o = [p[0] + w / 2.0 - size[0] / 2.0, p[1] - 1.2 * size[1]];
                paint::text(
                    ui,
                    list,
                    "SmallFont",
                    t,
                    [o[0] - 1.0, o[1] - 1.0],
                    Color::BLACK.mul_alpha(alpha),
                    1.0,
                );
                paint::text(
                    ui,
                    list,
                    "SmallFont",
                    t,
                    o,
                    Color::WHITE.mul_alpha(alpha),
                    1.0,
                );
            }
        }
    }
}

/// The screen top-left corner of a bar's outline (§10.4): the world point
/// (x − w/2, y + h/2) with the size at draw time (100 × 20 → (x − 50,
/// y + 10)) plus the parent sub's drawn position.
pub fn bar_anchor(b: &ProgressBar, camera: &HudCamera, subs: &[[f32; 2]]) -> [f32; 2] {
    let o = b
        .parent
        .and_then(|s| subs.get(s))
        .copied()
        .unwrap_or([0.0; 2]);
    let [w, h] = b.size;
    camera.to_screen([
        b.position[0] + o[0] - w / 2.0,
        b.position[1] + o[1] + h / 2.0,
    ])
}

/// The filled part of a bar whose outline's top-left corner is `anchor`
/// (screen px): at (int(ax) + 2, int(ay + 2)), int((w − 4) × progress)
/// wide and int(h) − 4 high, truncated toward zero (§10.4).
pub fn fill_rect(anchor: [f32; 2], size: [f32; 2], progress: f32) -> [f32; 4] {
    [
        anchor[0].trunc() + 2.0,
        (anchor[1] + 2.0).trunc(),
        ((size[0] - 4.0) * progress).trunc(),
        size[1].trunc() - 4.0,
    ]
}

/// One top-centre message (§10.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Text.
    pub text: String,
    /// Colour.
    pub color: Color,
    /// Lifetime (s).
    pub lifetime: f32,
    /// Time left.
    pub timer: f32,
    /// Position relative to the area's right edge.
    pub pos: f32,
    /// Measured width (filled on first update).
    pub width: Option<f32>,
}

/// The message queue: only the first message is updated and drawn.
#[derive(Debug, Clone, Default)]
pub struct Messages {
    /// Messages in order.
    pub list: Vec<Message>,
}

impl Messages {
    /// Adds a message (lifetime clamp(len / 5, 3, 10) s by default);
    /// returns false for a duplicate (no sound then).
    pub fn add(&mut self, text: &str, color: Color, lifetime: Option<f32>) -> bool {
        if self.list.iter().any(|m| m.text == text) {
            return false;
        }
        let lifetime =
            lifetime.unwrap_or_else(|| (text.chars().count() as f32 / 5.0).clamp(3.0, 10.0));
        self.list.push(Message {
            text: text.to_owned(),
            color,
            lifetime,
            timer: lifetime,
            pos: 0.0,
            width: None,
        });
        true
    }

    /// Updates the first message (§10.5).
    pub fn update(&mut self, area_w: f32, dt: f32, measure: &mut dyn FnMut(&str) -> f32) {
        let Some(m) = self.list.first_mut() else {
            return;
        };
        let tw = *m.width.get_or_insert_with(|| measure(&m.text));
        m.timer -= dt;
        if tw > area_w {
            let k = 1.0 - (m.timer / m.lifetime).clamp(0.0, 1.0);
            m.pos = -(area_w + tw) * k;
        } else if m.timer > 1.0 {
            let target = -(area_w / 2.0 + tw / 2.0);
            m.pos += (target - m.pos) * (10.0 * dt).min(1.0);
        } else {
            let target = -(area_w + tw);
            m.pos += (target - m.pos) * 10.0 * dt;
        }
        if m.timer <= 0.0 {
            self.list.remove(0);
        }
    }

    /// Draws the first message clipped to the area.
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, area: Rect) {
        let Some(m) = self.list.first() else {
            return;
        };
        let size = paint::measure(ui, "LargeFont", &m.text);
        let x = area.right() as f32 + m.pos;
        let y = area.y as f32 + area.h as f32 / 2.0 - size[1] / 2.0;
        list.clip(Some(area.to_f32()));
        paint::text(
            ui,
            list,
            "LargeFont",
            &m.text,
            [x + 1.0, y + 1.0],
            Color::BLACK,
            1.0,
        );
        paint::text(ui, list, "LargeFont", &m.text, [x, y], m.color, 1.0);
        list.clip(None);
    }
}

// Matches original behaviour: §12.3 HUD info height and bar size.
pub(super) const HUD_INFO_HEIGHT: f32 = 78.0;

/// Draws name tags and health bars of other characters (§12.3).
pub fn draw_others(
    ui: &mut Ui,
    list: &mut UiDrawList,
    others: &[OtherCharacter],
    camera: &HudCamera,
    cursor_world: [f32; 2],
    red: Color,
    green: Color,
) {
    let zoom = camera.zoom.max(f32::EPSILON);
    for o in others {
        let pos = [o.position[0], o.position[1] + HUD_INFO_HEIGHT];
        let d = (cursor_world[0] - o.position[0]).hypot(cursor_world[1] - o.position[1]);
        // Characters offering a campaign interaction keep full alpha.
        let alpha = if o.interaction {
            1.0
        } else {
            (1.0 - (d - 100.0) / 200.0).clamp(0.2, 1.0)
        };
        let tag = o.name.as_ref().map(|n| match &o.title {
            Some(t) => format!("{n}\n{t}"),
            None => n.clone(),
        });
        if let Some(name) = tag.as_ref().filter(|_| !o.focused && zoom > 0.4) {
            let size = paint::measure(ui, "Font", name);
            let world = [pos[0], pos[1] + 5.0 + 5.0 / zoom];
            let s = camera.to_screen(world);
            let at = [
                (s[0] - size[0] / 2.0).round(),
                (s[1] - size[1] / 2.0).round(),
            ];
            paint::text(
                ui,
                list,
                "Font",
                name,
                [at[0] + 1.0, at[1] + 1.0],
                Color::BLACK,
                1.0,
            );
            paint::text(
                ui,
                list,
                "Font",
                name,
                at,
                o.name_color
                    .mul_alpha(if o.clear_name { 1.0 } else { alpha }),
                1.0,
            );
        }
        if let Some(mood) = o.mood.as_ref().filter(|_| zoom > 0.4) {
            draw_mood(ui, list, camera, mood, alpha);
        }
        if let Some(v) = o.health.filter(|_| o.alive) {
            let a = alpha;
            let tl = camera.to_screen([pos[0] - 50.0, pos[1]]);
            let (w, h) = (100.0 * zoom, 15.0 * zoom);
            paint::outline(
                list,
                [tl[0], tl[1], w, h],
                Color::from_unit(0.5, 0.57, 0.6, a),
                (1.0f32).max(zoom).min(2.0),
            );
            let inner_w = (96.0 * v).trunc() * zoom;
            let c = red.lerp(green, v).mul_alpha(0.8 * a);
            list.rect(
                [tl[0] + 2.0 * zoom, tl[1] + 2.0 * zoom, inner_w, 11.0 * zoom],
                c.to_f32(),
            );
        }
    }
}

/// The icon of a pet's mood beside its head (`pets.md` §9).
fn draw_mood(ui: &mut Ui, list: &mut UiDrawList, camera: &HudCamera, mood: &MoodIcon, alpha: f32) {
    // Matches original behaviour: the same width at every zoom, the offset
    // in world units.
    const WIDTH: f32 = 30.0;
    const OFFSET: [f32; 2] = [-35.0, 25.0];
    let Some(style) = ui.resources().styles.style(mood.style).cloned() else {
        return;
    };
    let sprite = style.sprites_for(crate::style::State::None).next().cloned();
    let Some(icon) = sprite.and_then(|s| paint::slot_icon_of(ui, &s)) else {
        return;
    };
    let at = camera.to_screen([mood.head[0] + OFFSET[0], mood.head[1] + OFFSET[1]]);
    let h = WIDTH * icon.source[3] / icon.source[2].max(1.0);
    paint::icon_quad(
        list,
        &icon,
        [at[0] - WIDTH / 2.0, at[1] - h / 2.0, WIDTH, h],
        style.color.mul_alpha(alpha),
    );
}

/// The crosshair's screen state (§13.3 HUD update).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrosshairPlace {
    /// Crosshair position.
    pub position: [f32; 2],
    /// Crosshair scale.
    pub scale: f32,
    /// Pointer scale.
    pub pointer_scale: f32,
}

/// The crosshair maths of §13.3.
pub fn place_crosshair(
    c: &CrosshairModel,
    camera: &HudCamera,
    mouse: [f32; 2],
    crosshair_size: Option<[f32; 2]>,
) -> CrosshairPlace {
    let zoom = camera.zoom;
    let mut out = CrosshairPlace {
        position: mouse,
        scale: zoom,
        pointer_scale: zoom,
    };
    if let Some(size) = crosshair_size {
        let b = camera.to_screen(c.barrel);
        let dir = [c.rotation.cos(), -c.rotation.sin()];
        let m = (b[0] - mouse[0]).hypot(b[1] - mouse[1]);
        let p = [
            (b[0] + dir[0] * m).clamp(0.0, camera.screen[0]),
            (b[1] + dir[1] * m).clamp(0.0, camera.screen[1]),
        ];
        out.position = p;
        if !c.pointer_at_cursor_scale {
            let at_range = c.spread.sin() * (b[0] - p[0]).hypot(b[1] - p[1]);
            let min = size[0].min(size[1]).max(1.0);
            out.pointer_scale = (at_range / min).clamp(0.1, 10.0);
        }
    }
    out.scale *= c.scale;
    if c.pointer_at_cursor_scale {
        out.pointer_scale = out.scale;
    }
    out
}

/// Draws the mark of a sprayer on the wall (§13.4): the crosshair as wide
/// as three sections, the pointer as wide as the sections it covers.
pub fn draw_spray(list: &mut UiDrawList, camera: &HudCamera, s: &SprayModel) {
    let at = camera.to_screen(s.center);
    let across = [3.0, f32::from(s.across)];
    for (icon, across) in [&s.crosshair, &s.pointer].into_iter().zip(across) {
        let Some(icon) = icon else {
            continue;
        };
        let w = across * s.section * camera.zoom;
        let h = w * icon.source[3] / icon.source[2].max(1.0);
        let dst = [at[0] - icon.origin[0] * w, at[1] - icon.origin[1] * h, w, h];
        paint::icon_quad(list, icon, dst, Color::WHITE);
    }
}

/// Draws the crosshair and the pointer (§13.3 draw).
pub fn draw_crosshair(
    list: &mut UiDrawList,
    c: &CrosshairModel,
    place: &CrosshairPlace,
    mouse: [f32; 2],
) {
    let white = if c.reloading {
        Color::WHITE.mul_alpha(0.2)
    } else {
        Color::WHITE
    };
    if let Some(icon) = &c.crosshair {
        let [_, _, w, h] = icon.source;
        let (dw, dh) = (w * place.scale, h * place.scale);
        let p = place.position;
        let dst = [
            p[0] - icon.origin[0] * dw,
            p[1] - icon.origin[1] * dh,
            dw,
            dh,
        ];
        paint::icon_quad(list, icon, dst, white);
    }
    if let Some(icon) = &c.pointer {
        let [_, _, w, h] = icon.source;
        let (dw, dh) = (w * place.pointer_scale, h * place.pointer_scale);
        let dst = [
            mouse[0] - icon.origin[0] * dw,
            mouse[1] - icon.origin[1] * dh,
            dw,
            dh,
        ];
        paint::icon_quad(list, icon, dst, Color::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_bar_lifecycle() {
        let mut bars = ProgressBars::default();
        let req = |p: f32, key: Option<&str>| BarRequest {
            key: BarKey::Entity(5),
            position: [0.0; 2],
            parent: None,
            progress: p,
            empty: Color::BLACK,
            full: Color::WHITE,
            text_key: key.map(str::to_owned),
            size: [100.0, 20.0],
        };
        let lookup = |k: &str| (k == "known").then(|| "Known".to_owned());
        bars.request(req(0.5, Some("missing")), &lookup, &[]);
        assert_eq!(bars.bars[0].text.as_deref(), Some("missing"));
        bars.request(req(1.5, Some("other")), &lookup, &[]);
        // The update path has no raw fallback (quirk 9), progress clamps.
        assert_eq!(bars.bars[0].text, None);
        assert_eq!(bars.bars[0].progress, 1.0);
        for _ in 0..30 {
            bars.tick(1.0 / 60.0);
        }
        assert_eq!(bars.bars.len(), 1);
        for _ in 0..40 {
            bars.tick(1.0 / 60.0);
        }
        assert!(bars.bars.is_empty());
    }

    #[test]
    fn progress_bar_draw_rectangle_and_parent_sub() {
        // §10.4 / §24 test 13: a 60 × 20 bar at world (500, 300), camera
        // centred there at zoom 1 on 1920 × 1080.
        let mut bars = ProgressBars::default();
        let r = BarRequest {
            key: BarKey::Section(90, 3),
            position: [500.0, 300.0],
            parent: Some(0),
            progress: 0.5,
            empty: Color::BLACK,
            full: Color::WHITE,
            text_key: None,
            size: [60.0, 20.0],
        };
        let lookup = |_: &str| None;
        let subs = [[100.0, 0.0]];
        bars.request(r.clone(), &lookup, &subs);
        let mut camera = HudCamera {
            position: [500.0, 300.0],
            zoom: 1.0,
            screen: [1920.0, 1080.0],
            ..HudCamera::default()
        };
        let b = &bars.bars[0];
        let a = bar_anchor(b, &camera, &subs);
        assert_eq!(a, [930.0, 530.0]);
        assert_eq!(fill_rect(a, b.size, b.progress), [932.0, 532.0, 28.0, 16.0]);
        camera.zoom = 2.0;
        assert_eq!(bar_anchor(b, &camera, &subs), [900.0, 520.0]);
        camera.zoom = 1.0;
        // The parent sub moves (40, 0): the bar is drawn 40 px further
        // right, also between requests.
        let moved = [[140.0, 0.0]];
        assert_eq!(bar_anchor(b, &camera, &moved), [970.0, 530.0]);
        // A later request with C in another sub keeps the bar's parent.
        bars.request(
            BarRequest {
                parent: None,
                position: [540.0, 300.0],
                ..r
            },
            &lookup,
            &moved,
        );
        assert_eq!(bars.bars[0].parent, Some(0));
        assert_eq!(bar_anchor(&bars.bars[0], &camera, &moved), [970.0, 530.0]);
        // One request then none: alpha 1, then fading, removed.
        let mut n = 0;
        while !bars.bars.is_empty() {
            bars.tick(1.0 / 60.0);
            n += 1;
        }
        assert_eq!(n, 62);
    }

    #[test]
    fn messages_queue_and_centre() {
        let mut m = Messages::default();
        assert!(m.add("UNAUTHORIZED ACCESS", Color::WHITE, None));
        assert!(!m.add("UNAUTHORIZED ACCESS", Color::WHITE, None));
        assert!(m.add("second", Color::WHITE, None));
        assert_eq!(m.list[0].lifetime, 3.8);
        assert_eq!(m.list[1].lifetime, 3.0);
        let mut w = |_: &str| 200.0;
        for _ in 0..60 {
            m.update(640.0, 1.0 / 60.0, &mut w);
        }
        // Eased to the centre: −(320 + 100).
        assert!((m.list[0].pos + 420.0).abs() < 0.5, "{}", m.list[0].pos);
        assert_eq!(m.list[1].pos, 0.0, "only the first one moves");
        for _ in 0..(3.8f32 * 60.0) as usize {
            m.update(640.0, 1.0 / 60.0, &mut w);
        }
        assert_eq!(m.list.len(), 1);
        assert_eq!(m.list[0].text, "second");
        // Too wide: linear scroll.
        let mut m = Messages::default();
        m.add("x", Color::WHITE, Some(4.0));
        let mut wide = |_: &str| 1000.0;
        for _ in 0..120 {
            m.update(640.0, 1.0 / 60.0, &mut wide);
        }
        assert!((m.list[0].pos + 1640.0 * 0.5).abs() < 1.0);
    }

    #[test]
    fn crosshair_worked_example() {
        // §13.3: harpoon, mouse 400 px from the barrel, zoom 1.
        let camera = HudCamera::default();
        let barrel_screen = [960.0, 540.0];
        let c = CrosshairModel {
            crosshair: None,
            pointer: None,
            scale: 0.2,
            barrel: camera.to_world(barrel_screen),
            rotation: 0.0,
            spread: 1.0f32.to_radians(),
            reloading: false,
            active: true,
            pointer_at_cursor_scale: false,
        };
        let mouse = [1360.0, 540.0];
        let p = place_crosshair(&c, &camera, mouse, Some([256.0, 256.0]));
        assert!((p.position[0] - 1360.0).abs() < 1e-3);
        assert!((p.scale - 0.2).abs() < 1e-6);
        assert!((p.pointer_scale - 0.1).abs() < 1e-6, "clamped");
        let un = CrosshairModel {
            spread: 10.0f32.to_radians(),
            ..c.clone()
        };
        let p = place_crosshair(&un, &camera, mouse, Some([256.0, 256.0]));
        assert!(
            (p.pointer_scale * 256.0 - 69.46).abs() < 0.1,
            "{}",
            p.pointer_scale * 256.0
        );
        // A turret's crosshair: along the barrel at the cursor's distance,
        // the pointer at the crosshair scale.
        let turret = CrosshairModel {
            spread: 0.0,
            pointer_at_cursor_scale: true,
            scale: 1.0,
            rotation: std::f32::consts::FRAC_PI_2,
            ..c
        };
        let p = place_crosshair(&turret, &camera, mouse, Some([256.0, 256.0]));
        assert!((p.position[0] - 960.0).abs() < 1e-3 && (p.position[1] - 140.0).abs() < 1e-3);
        assert!((p.pointer_scale - 1.0).abs() < 1e-6);
    }

    /// A crosshair sheet cell (hand-written fixture: 256 × 256 cells, the
    /// default centre origin).
    fn cell(x: f32, y: f32, w: f32, h: f32) -> crate::hud::inventory::Icon {
        crate::hud::inventory::Icon {
            texture: std::sync::Arc::from(std::path::Path::new("crosshairs.png")),
            source: [x, y, w, h],
            origin: [0.5, 0.5],
        }
    }

    /// The centres of the drawn quads, in drawing order.
    fn quad_centres(list: &UiDrawList) -> Vec<[f32; 2]> {
        list.cmds
            .iter()
            .filter_map(|c| match c {
                crate::draw::DrawCmd::Quad { dst, .. } => {
                    Some([dst[0] + dst[2] / 2.0, dst[1] + dst[3] / 2.0])
                }
                _ => None,
            })
            .collect()
    }

    /// §13.3: with the barrel line through the cursor (a settled aim) the
    /// crosshair and the pointer are drawn concentric at the cursor, for
    /// every vanilla `crosshairscale`, zoom, spread and aim direction, and
    /// for sprites of different sizes.
    #[test]
    fn a_settled_aim_draws_crosshair_and_pointer_concentric() {
        let mouse = [1310.0, 377.0];
        for zoom in [0.8f32, 1.0, 1.3, 2.0] {
            let camera = HudCamera {
                position: [5000.0, -3000.0],
                zoom,
                screen: [1920.0, 1080.0],
                ..HudCamera::default()
            };
            for barrel_screen in [[960.0f32, 540.0], [1500.0, 700.0], [100.0, 90.0]] {
                // World y is up: the aim angle from the barrel to the cursor.
                let barrel = camera.to_world(barrel_screen);
                let target = camera.to_world(mouse);
                let rotation = (target[1] - barrel[1]).atan2(target[0] - barrel[0]);
                for (scale, spread, cross, pointer) in [
                    (
                        0.15f32,
                        0.0f32,
                        cell(0.0, 256.0, 256.0, 256.0),
                        cell(256.0, 256.0, 256.0, 256.0),
                    ),
                    (
                        0.2,
                        10.0,
                        cell(0.0, 256.0, 256.0, 256.0),
                        cell(256.0, 256.0, 256.0, 256.0),
                    ),
                    (
                        0.22,
                        6.0,
                        cell(256.0, 0.0, 256.0, 256.0),
                        cell(0.0, 0.0, 256.0, 256.0),
                    ),
                    (
                        0.5,
                        50.0,
                        cell(0.0, 0.0, 120.0, 64.0),
                        cell(0.0, 0.0, 33.0, 77.0),
                    ),
                ] {
                    let c = CrosshairModel {
                        crosshair: Some(cross),
                        pointer: Some(pointer),
                        scale,
                        barrel,
                        rotation,
                        spread: spread.to_radians(),
                        reloading: false,
                        active: true,
                        pointer_at_cursor_scale: false,
                    };
                    let size = c.crosshair.as_ref().map(|i| [i.source[2], i.source[3]]);
                    let place = place_crosshair(&c, &camera, mouse, size);
                    let mut list = UiDrawList::new((1920, 1080));
                    draw_crosshair(&mut list, &c, &place, mouse);
                    let centres = quad_centres(&list);
                    assert_eq!(centres.len(), 2);
                    for q in centres {
                        assert!(
                            (q[0] - mouse[0]).abs() < 0.01 && (q[1] - mouse[1]).abs() < 0.01,
                            "zoom {zoom}, barrel {barrel_screen:?}, scale {scale}: {q:?}"
                        );
                    }
                }
            }
        }
    }
}
