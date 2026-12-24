// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing the map: tiles and fog, noise, radiation, connections and
//! locations with their icons, indicators and the read-outs.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §5.

use abyssal_content::campaign_map::MapLook;
use abyssal_core::perlin::{noise_map, noise01};

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::rect::{Rect, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::style::State;
use crate::ui::Ui;

use super::art::{Art, flicker, sized, sprite, tiled};
use super::fog::Tiles;
use super::model::{ConnectionModel, DepthWarning, LocationModel, MapModel, MissionMark};
use super::view::{View, dir, dist, inverse_lerp, lerp, lerp2, offset_limits};

const QUARTER: f32 = std::f32::consts::FRAC_PI_2;
/// XNA's light blue.
const LIGHT_BLUE: Color = Color::rgba(173, 216, 230, 255);

/// The tooltip under the mouse (§5.11).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Tip {
    pub target: Rect,
    pub text: String,
}

/// What drawing tells the next update.
#[derive(Debug, Clone, Default)]
pub(super) struct Drawn {
    pub tip: Option<Tip>,
    /// The mouse is on a notification bubble.
    pub on_bubble: bool,
    /// The mouse is on the mark of this location's shortcut.
    pub on_shortcut: Option<usize>,
}

/// The animated edge of the radiation (§5.3).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Radiation {
    /// Frame of the border sheet.
    pub frame: f32,
    /// Part of the last step that is not shown yet.
    pub hidden: f32,
}

/// Everything drawing reads.
pub(super) struct Scene<'a> {
    pub area: Rect,
    pub look: &'a MapLook,
    pub art: &'a Art,
    pub model: &'a MapModel,
    pub tiles: &'a Tiles,
    pub view: &'a View,
    pub radiation: Radiation,
    /// Positions of the moving mission icons.
    pub icons: &'a [(String, [usize; 2], f32)],
    /// Locations a visible news text is about.
    pub in_news: &'a [usize],
    /// The mouse, unless something covers the map there.
    pub mouse: Option<[f32; 2]>,
    /// Left edge of the location panel, when it is shown.
    pub panel: Option<i32>,
    /// The list of the shortcuts is open; the place that is looked at there.
    pub shortcuts: Option<Option<usize>>,
    pub texts: &'a dyn MenuTexts,
}

/// Width and colour of a connection (§5.4), before the zoom.
pub(super) fn connection_look(
    look: &MapLook,
    c: &ConnectionModel,
    [displayed, selected, hovered]: [Option<usize>; 3],
    zoom: f32,
) -> (Color, i32) {
    let mut color = rgba(if c.passed {
        look.connection_color
    } else {
        look.unvisited_color
    });
    let mut width = (look.connection_width * zoom) as i32;
    if c.loaded {
        color = rgba(look.highlighted_color);
        width = (width as f32 * 1.5) as i32;
    }
    let leads_to = |l: Option<usize>| {
        l != displayed
            && l.is_some_and(|l| c.ends.contains(&l))
            && displayed.is_some_and(|d| c.ends.contains(&d))
    };
    if leads_to(selected) || leads_to(hovered) {
        color = rgba(look.highlighted_color);
        width *= 2;
    }
    (color, width)
}

/// The highlight has not reached segment `i` of the drawn range yet (§5.4
/// "Selection sweep").
pub(super) fn beyond_sweep(
    i: usize,
    first: usize,
    last: usize,
    reversed: bool,
    sweep: f32,
) -> bool {
    let n = last.saturating_sub(first + 1);
    let u = if n == 0 {
        0.0
    } else {
        (i - first) as f32 / n as f32
    };
    (if reversed { 1.0 - u } else { u }) > sweep
}

/// Centre of icon `j` of `n` along a connection (§5.5).
pub(super) fn connection_icon(a: [f32; 2], b: [f32; 2], n: usize, j: usize, size: f32) -> [f32; 2] {
    let d = dir(a, b);
    let k = size * (j as f32 - (n as f32 - 1.0) / 2.0);
    let mid = lerp2(a, b, 0.5);
    [mid[0] + d[0] * k, mid[1] + d[1] * k]
}

/// Position of a mission icon at `u` of its way from `a` to `b`, beside the
/// connection when that has icons of its own (§5.6).
pub(super) fn mission_icon(a: [f32; 2], b: [f32; 2], u: f32, aside: bool, zoom: f32) -> [f32; 2] {
    let p = lerp2(a, b, lerp(0.15, 0.85, u));
    if !aside {
        return p;
    }
    let d = dir(a, b);
    let k = 15.0 * (1.0 - (0.5 - u).abs() * 2.0).max(0.0).sqrt() * zoom;
    [p[0] - d[1] * k, p[1] + d[0] * k]
}

pub(super) fn rgba(c: [u8; 4]) -> Color {
    Color::rgba(c[0], c[1], c[2], c[3])
}

fn half_white(c: Color) -> Color {
    c.lerp(Color::WHITE, 0.5)
}

fn angle(d: [f32; 2]) -> f32 {
    d[1].atan2(d[0])
}

struct Painter<'a, 'b> {
    s: &'b Scene<'a>,
    ui: &'b mut Ui,
    list: &'b mut UiDrawList,
    out: Drawn,
    arrow: Option<Icon>,
    zoom: f32,
}

/// Draws the map area.
pub(super) fn draw(ui: &mut Ui, list: &mut UiDrawList, scene: &Scene<'_>) -> Drawn {
    let arrow = paint::slot_icon(ui, "Arrow");
    let mut p = Painter {
        s: scene,
        ui,
        list,
        out: Drawn::default(),
        arrow,
        zoom: scene.view.zoom,
    };
    p.list.clip(Some(scene.area.to_f32()));
    let strength = p.tiles();
    p.noise();
    let radiated = p.radiation();
    if scene.look.show_locations {
        for c in &scene.model.connections {
            if !c.ends.iter().all(|&e| p.unknown(e)) {
                p.connection(c);
            }
        }
        for i in 0..scene.model.locations.len() {
            p.location(i);
        }
        for i in 0..scene.model.locations.len() {
            p.location_indicator(i);
        }
    }
    p.read_outs(strength);
    if p.out.tip.is_none() && scene.view.hovered.is_none() {
        p.out.tip = radiated;
    }
    p.out
}

impl Painter<'_, '_> {
    fn style(&mut self, name: &str) -> Option<(Icon, Color, Color)> {
        let sprite = paint::style_sprite(self.ui, name, State::None)?;
        let icon = paint::slot_icon_of(self.ui, &sprite)?;
        let s = self.ui.resources().styles.style(name)?;
        Some((icon, s.color, s.hover_color))
    }

    /// Not discovered and under fog: not drawn.
    fn unknown(&self, location: usize) -> bool {
        self.s.tiles.in_fog(location)
            && self
                .s
                .model
                .locations
                .get(location)
                .is_none_or(|l| !l.discovered)
    }

    /// `at` is nearer to the mouse than the tooltip so far (§5.11).
    fn preferred(&self, at: [f32; 2]) -> bool {
        let Some(mouse) = self.s.mouse else {
            return false;
        };
        self.out.tip.as_ref().is_none_or(|t| {
            let c = t.target.center().map(|v| v as f32);
            dist(at, mouse) < dist(c, mouse)
        })
    }

    fn mouse_near(&self, at: [f32; 2], radius: f32) -> bool {
        self.s.mouse.is_some_and(|m| dist(m, at) < radius)
    }

    fn tip(&mut self, target: Rect, text: String) {
        self.out.tip = Some(Tip { target, text });
    }

    /// A tooltip beside a point (30 × 30 at it).
    fn tip_at(&mut self, at: [f32; 2], text: String) {
        self.tip(Rect::new(at[0] as i32, at[1] as i32, 30, 30), text);
    }

    // ---- background ------------------------------------------------------

    /// Tiles and fog (§5.1). Returns the noise strength of the moment.
    fn tiles(&mut self) -> f32 {
        let (s, z) = (self.s, self.zoom);
        let r = s.area;
        let t = s.view.time * 0.01;
        let strength = noise01(t, t * 0.5, t * 0.2) as f32;
        let noise_scale = noise01(t * 5.0, t * 2.0, 0.0) as f32 * 5.0;
        let size = s.tiles.size;
        let c = r.center();
        let o = s.view.view_offset();
        let range = |k: usize, origin: i32, len: i32| {
            let top_left = c[k] as f32 + o[k] - origin as f32;
            let first = (-top_left / size[k]).floor() as i32 - 1;
            let last = ((-top_left + len as f32) / size[k]).ceil() as i32;
            first..=last
        };
        let noise = self.noise_sprite();
        let scale = s.look.tile_scale * z;
        for x in range(0, r.x, r.w) {
            for y in range(1, r.y, r.h) {
                let at = s.view.screen(r, [x as f32 * size[0], y as f32 * size[1]]);
                let area = [at[0], at[1], size[0] * z, size[1] * z];
                if at[0] > r.right() as f32
                    || at[1] > r.bottom() as f32
                    || at[0] + area[2] < r.x as f32
                    || at[1] + area[3] < r.y as f32
                {
                    continue;
                }
                let ([column, _], fog) = s.tiles.cell(x, y);
                let biome = s.model.columns.get(column).map_or("", |b| b);
                if let Some(tile) = s.art.tile(biome, column) {
                    let color = rgba(s.look.tile_color);
                    sprite(self.list, tile, at, [0.0; 2], [scale; 2], 0.0, color);
                }
                if !fog {
                    continue;
                }
                let white = Color::WHITE.mul_alpha(strength);
                if let Some(f) = &s.art.fog {
                    sprite(self.list, f, at, [0.0; 2], [scale; 2], 0.0, white);
                }
                if let Some(n) = &noise {
                    flicker(self.list, n, area, noise_scale, white.mul_alpha(0.2));
                }
            }
        }
        strength
    }

    fn noise_sprite(&mut self) -> Option<Icon> {
        // The radiation slot holds the noise texture in vanilla.
        paint::slot_icon(self.ui, "Radiation")
    }

    /// The flicker over the map (§5.2).
    fn noise(&mut self) {
        let Some(n) = self.noise_sprite() else {
            return;
        };
        let r = self.s.area.to_f32();
        let t = self.s.view.time * 0.01;
        // Whole-number coordinates always read the same cell (quirk).
        let strength = 1.0 + noise_map().sample(0.0, 0.0);
        let scale = noise01(t * 5.0, t * 2.0, 0.0) as f32 * 5.0;
        for (scale, color) in static_layers(strength, scale) {
            flicker(self.list, &n, r, scale, color);
        }
    }

    /// The radiation front (§5.3); returns its tooltip.
    fn radiation(&mut self) -> Option<Tip> {
        let (s, z) = (self.s, self.zoom);
        let look = s.look.radiation.as_ref()?;
        let amount = s.model.radiation?.amount - s.radiation.hidden;
        let c = s.area.center().map(|v| v as f32);
        let half = [s.area.w as f32 / 2.0 * z, s.area.h as f32 / 2.0 * z];
        let o = s.view.offset;
        let top_left = [c[0] + o[0] * z - half[0], c[1] + o[1] * z - half[1]];
        let bottom = c[1] + s.model.size[1] * z;
        let size = [amount * z + half[0], bottom - top_left[1]];
        if size[0] < 0.0 {
            return None;
        }
        if let Some(n) = self.noise_sprite() {
            let [x, y] = top_left;
            // Only the part on screen.
            let (left, top) = (x.max(s.area.x as f32), y.max(s.area.y as f32));
            let right = (x + size[0]).min(s.area.right() as f32);
            let low = (y + size[1]).min(s.area.bottom() as f32);
            let start = [(left - x) / z, (top - y) / z];
            let part = [left, top, right - left, low - top];
            tiled(self.list, &n, part, start, z, rgba(look.area_color));
        }
        let edge = top_left[0] + size[0];
        if let Some((sheet, columns, rows)) = paint::sheet_icon(self.ui, "RadiationAnimSpriteSheet")
        {
            let (w, h) = (
                sheet.source[2] / columns as f32,
                sheet.source[3] / rows as f32,
            );
            let last = (columns * rows) as i32 - 1;
            let step = (h / 2.0 * z).max(1.0);
            let mut y = 0.0;
            let mut even = false;
            while y <= size[1] {
                let at = [edge, top_left[1] + y];
                y += step;
                // Every other frame runs backwards.
                let f = if even {
                    s.radiation.frame
                } else {
                    (last + 2) as f32 - s.radiation.frame
                };
                even = !even;
                if at[1] > s.area.bottom() as f32 || at[1] + h * z < s.area.y as f32 {
                    continue;
                }
                let f = (f.floor() as i32).clamp(0, last);
                let frame = cell(&sheet, f, columns as i32, w, h);
                let tint = rgba(look.border_tint);
                sprite(self.list, &frame, at, [0.5, 0.0], [z; 2], 0.0, tint);
            }
        }
        let m = s.mouse.filter(|m| m[0] <= edge)?;
        let level = ((edge - m[0]) / (look.multiplied_per_distance * z)) as i32 + 1;
        let g = 18.0 * self.ui.scale().scale;
        Some(Tip {
            target: Rect::new((m[0] + g) as i32, (m[1] + g) as i32, 0, 0),
            text: s
                .texts
                .game("RadiationTooltip")
                .replace("[jovianmultiplier]", &level.min(4).to_string()),
        })
    }

    // ---- connections -----------------------------------------------------

    fn connection(&mut self, c: &ConnectionModel) {
        let (s, z) = (self.s, self.zoom);
        let r = s.area;
        let n = c.line.len();
        // The first and last segments lie under the location icons.
        let (first, last) = if n > 2 { (1, n - 1) } else { (0, n) };
        let line = &c.line[first..last];
        let (Some(a), Some(b)) = (line.first(), line.last()) else {
            return;
        };
        let (a, b) = (s.view.screen(r, a[0]), s.view.screen(r, b[1]));
        let selected = s.model.selected;
        let at = [s.model.displayed, selected, s.view.hovered];
        let (color, width) = connection_look(s.look, c, at, z);
        let is_selected = selected.is_some_and(|l| c.ends.contains(&l))
            && s.model.selected_connection.is_some_and(|k| {
                s.model
                    .connections
                    .get(k)
                    .is_some_and(|x| std::ptr::eq(x, c))
            });
        let reversed = s.model.displayed == Some(c.ends[1]);
        let icon = if c.passed {
            &s.art.passed
        } else {
            &s.art.connection
        };
        let known = |e: usize| s.model.locations.get(e).is_some_and(|l| l.visited);
        let fades = !c.ends.iter().any(|&e| known(e));
        for (k, seg) in line.iter().enumerate() {
            let i = first + k;
            let (p, q) = (s.view.screen(r, seg[0]), s.view.screen(r, seg[1]));
            if !r.contains(p) && !r.contains(q) {
                continue;
            }
            let Some(icon) = icon else { continue };
            let alpha = if fades && self.unknown(c.ends[0]) {
                i as f32 / n as f32
            } else if fades && self.unknown(c.ends[1]) {
                1.0 - i as f32 / n as f32
            } else {
                1.0
            };
            let (mut color, mut width) = (color, width);
            if is_selected && beyond_sweep(i, first, last, reversed, s.view.sweep) {
                width /= 2;
                color = rgba(if c.passed {
                    s.look.connection_color
                } else {
                    s.look.unvisited_color
                });
            }
            let scale = [
                (dist(p, q) - z) / icon.source[2],
                width as f32 / icon.source[3],
            ];
            let turn = angle(dir(p, q));
            let color = color.mul_alpha(alpha);
            sprite(self.list, icon, p, [0.0, 0.5], scale, turn, color);
        }
        let icons = self.connection_icons(c, a, b);
        for m in &c.missions {
            self.mission(m, c, a, b, icons > 0);
        }
        for m in c.missions.iter().filter(|m| m.pulsate) {
            if let Some(icon) = s.art.mission.clone() {
                let w = 18.0;
                self.off_screen(&icon, w, m.color, lerp2(a, b, 0.5));
            }
        }
    }

    /// Beacon, lock, hunting grounds and depth warning (§5.5). Returns how
    /// many there are.
    fn connection_icons(&mut self, c: &ConnectionModel, a: [f32; 2], b: [f32; 2]) -> usize {
        let t = self.s.texts;
        let mut icons: Vec<(&str, f32, Option<String>)> = Vec::new();
        if let Some(active) = c.beacon {
            let (style, key) = if active {
                ("BeaconStationActive", "BeaconStationActiveTooltip")
            } else {
                ("BeaconStationInactive", "BeaconStationInactiveTooltip")
            };
            icons.push((style, 28.0, Some(t.game(key))));
        }
        if c.locked {
            // Without a tooltip the lock only takes its place.
            icons.push(("LockedLocationConnection", 28.0, c.lock_tooltip.clone()));
        }
        if c.hunting_grounds {
            let tip = t.game("HuntingGroundsTooltip");
            icons.push(("HuntingGrounds", 28.0, Some(tip)));
        }
        if let Some((warning, initial, crush)) = c.depth {
            let (style, key) = match warning {
                DepthWarning::High => ("CrushDepthWarningHighIcon", "crushdepthwarninghigh"),
                DepthWarning::Low => ("CrushDepthWarningLowIcon", "crushdepthwarninglow"),
            };
            let orange = |v: i32| format!("‖color:gui.orange‖{v}‖end‖");
            let tip = t
                .game(key)
                .replace("[initialdepth]", &orange(initial))
                .replace("[submarinecrushdepth]", &orange(crush));
            icons.push((style, 32.0, Some(tip)));
        }
        let n = icons.len();
        let drawn = icons
            .into_iter()
            .filter_map(|(s, w, tip)| Some((s, w, tip?)));
        for (j, (style, size, tip)) in drawn.enumerate() {
            let size = (size * self.zoom).trunc();
            let at = connection_icon(a, b, n, j, size);
            let Some((icon, color, hover)) = self.style(style) else {
                continue;
            };
            let on = self.mouse_near(at, size) && self.preferred(at);
            let color = if on { hover } else { color }.mul_alpha(0.7);
            sized(self.list, &icon, at, size, color);
            if on {
                let corner = [at[0] - size / 2.0, at[1] - size / 2.0];
                let side = size as i32;
                let target = Rect::new(corner[0] as i32, corner[1] as i32, side, side);
                self.tip(target, tip);
            }
        }
        n
    }

    fn mission(
        &mut self,
        m: &MissionMark,
        c: &ConnectionModel,
        a: [f32; 2],
        b: [f32; 2],
        aside: bool,
    ) {
        let (s, z) = (self.s, self.zoom);
        let Some(icon) = m.icon.as_ref().or(s.art.mission.as_ref()) else {
            return;
        };
        let u = match m.moves_to {
            None => 0.5,
            Some(_) => {
                let known = s
                    .icons
                    .iter()
                    .find(|(id, l, _)| *id == m.mission && *l == m.locations);
                match known {
                    Some((_, _, u)) => *u,
                    None if m.ended => return,
                    None => 0.0,
                }
            }
        };
        let (from, to) = if c.ends[0] == m.locations[1] {
            (b, a)
        } else {
            (a, b)
        };
        let at = mission_icon(from, to, u, aside, z);
        let width = icon.source[2] * m.scale * z;
        let mut color = m.color;
        if !m.name.is_empty() && s.view.hovered.is_none() && self.mouse_near(at, width) {
            color = half_white(color);
            let text = self.mission_tip(m);
            self.tip_at(at, text);
        }
        let d = dir(from, to);
        let turn = angle(d) + QUARTER;
        let scale = m.scale * z;
        sprite(self.list, icon, at, icon.origin, [scale; 2], turn, color);
        if !m.rotate
            && let Some(arrow) = &self.arrow
        {
            let at = [at[0] + d[0] * width * 0.5, at[1] + d[1] * width * 0.5];
            sprite(
                self.list,
                arrow,
                at,
                arrow.origin,
                [0.5 * z; 2],
                turn,
                color,
            );
        }
    }

    fn mission_tip(&self, m: &MissionMark) -> String {
        let t = self.s.texts;
        let mut out = m.name.clone();
        if !m.destination.is_empty() {
            out.push('\n');
            out.push_str(
                &t.game("missiontooltip.destination")
                    .replace("[location]", &m.destination),
            );
        }
        match m.arrives_in {
            Some(n) if n > 0 => {
                let key = if n == 1 {
                    "timeonmission.valuesingular"
                } else {
                    "timeonmission.valueplural"
                };
                let time = t.game(key).replace("[worldsteps]", &n.to_string());
                out.push('\n');
                out.push_str(&t.game("missionmapicon.arrivingin").replace("[time]", &time));
            }
            Some(_) => {
                out.push('\n');
                out.push_str(&t.game("missionmapicon.arrivingin0"));
            }
            None => {}
        }
        out
    }

    // ---- locations -------------------------------------------------------

    fn location(&mut self, i: usize) {
        let (s, z) = (self.s, self.zoom);
        let m = s.model;
        let l = &m.locations[i];
        if self.unknown(i) || l.later_end {
            return;
        }
        let at = s.view.screen(s.area, l.position);
        let Some(symbol) = &l.symbol else { return };
        let half = symbol.source[2] / 2.0;
        // Matches original behaviour: the width stands for the height too.
        let bounds = Rect::new(
            (at[0] - half) as i32,
            (at[1] - half) as i32,
            symbol.source[2] as i32,
            symbol.source[3] as i32,
        );
        if s.area.intersect(bounds).is_empty() {
            return;
        }
        let is_displayed = m.displayed == Some(i);
        let near = m
            .connections
            .iter()
            .any(|c| c.ends.contains(&i) && m.displayed.is_some_and(|d| c.ends.contains(&d)));
        let mut color = if l.visited { l.color } else { Color::WHITE };
        if !near {
            color = color.mul_alpha(0.5);
        }
        let mut f = if is_displayed { 1.2 } else { 1.0 };
        if s.view.hovered == Some(i) {
            f *= 1.2;
        }
        if l.end {
            f *= 2.0;
        }
        let yellow = paint::named(self.ui, "Yellow", Color::rgba(255, 255, 0, 255));
        let mut pulse = 1.0;
        if s.in_news.contains(&i) {
            pulse = ((s.view.time * 2.0).sin() as f32 + 0.5).max(1.0);
            f *= pulse;
        }
        let glow = (pulse - 1.0) * 4.0;
        color = color.lerp(yellow, glow.min(1.0));
        let size = s.look.icon_size * z;
        sized(self.list, symbol, at, size * f, color);
        if let Some(faction) = &l.faction
            && let Some(icon) = faction.small_icon.as_ref().or(faction.icon.as_ref())
        {
            let at = [at[0] - 20.0 * z, at[1] + 20.0 * z];
            let color = faction.color.lerp(yellow, glow.min(1.0));
            sized(self.list, icon, at, size * f * 0.7, color);
        }
        let indicator = rgba(s.look.indicator_color);
        if is_displayed {
            let party = s.view.indicator.unwrap_or(l.position);
            let at = s.view.screen(s.area, party);
            if let (Some(to), Some(arrow)) =
                (m.selected.and_then(|d| m.locations.get(d)), &self.arrow)
            {
                let d = dir(party, to.position);
                let at = [at[0] + d[0] * size * 0.6, at[1] + d[1] * size * 0.6];
                sprite(
                    self.list,
                    arrow,
                    at,
                    arrow.origin,
                    [0.5 * z, z],
                    angle(d) + QUARTER,
                    indicator,
                );
            }
            if let Some(i) = &s.art.current {
                sized(self.list, i, at, size * 0.8, indicator);
            }
        }
        if m.selected == Some(i)
            && let Some(icon) = &s.art.selected
        {
            sized(self.list, icon, at, size * 1.7, indicator);
        }
        if l.shortcut {
            self.shortcut(i, l, at);
        }
        self.bubble(i, l, at, pulse);
        if s.shortcuts == Some(Some(i))
            && let Some(icon) = &s.art.selected
        {
            sized(self.list, icon, at, size * 1.7, LIGHT_BLUE.mul_alpha(0.5));
        }
    }

    /// The mark of a shortcut below its location, and the location's name
    /// while the list is open.
    fn shortcut(&mut self, i: usize, l: &LocationModel, at: [f32; 2]) {
        let (s, z) = (self.s, self.zoom);
        let (style, tip) = if l.visited {
            (
                "ShortcutIndicatorVisited",
                "locationshortcut.mapicon.tooltip",
            )
        } else {
            (
                "ShortcutIndicatorUnvisited",
                "locationshortcut.mapicon.undiscovered.tooltip",
            )
        };
        let Some((icon, color, hover)) = self.style(style) else {
            return;
        };
        let mark = [at[0] + 20.0 * z, at[1] + 20.0 * z];
        let scale = 0.875 * z;
        let size = icon.source[2].max(icon.source[3]) * scale;
        let on = self.mouse_near(mark, size / 2.0) && self.preferred(mark);
        let mut color = if on { hover } else { color };
        if s.model.current == Some(i) {
            // Brighter where the party is.
            let up = |v: u8| (f32::from(v) * 1.66).min(255.0) as u8;
            color = Color::rgba(up(color.r), up(color.g), up(color.b), up(color.a));
        }
        sized(self.list, &icon, mark, size, color);
        if on {
            self.out.on_shortcut = Some(i);
            let text = s.texts.game(tip);
            self.tip_at(mark, text);
        }
        if s.shortcuts.is_some() {
            let [w, h] = paint::measure(self.ui, "Font", &l.name);
            let pad = scale_i(5, self.ui.scale().scale) as f32;
            let [x, y] = [at[0] - w / 2.0, at[1] - 45.0 - h / 2.0];
            let back = [x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad];
            self.list.rect(back, Color::BLACK.mul_alpha(0.75).to_f32());
            let color = if l.owned { l.color } else { Color::WHITE };
            if let Some(font) = paint::font(self.ui, "Font") {
                self.list
                    .text(font, l.name.as_str(), [x, y], color.to_f32());
            }
        }
    }

    /// The notification bubble (§5.8).
    fn bubble(&mut self, i: usize, l: &LocationModel, at: [f32; 2], pulse: f32) {
        let (s, z) = (self.s, self.zoom);
        let change = l.type_change.as_ref().zip(s.art.type_change.as_ref());
        let names: Vec<&String> = l
            .missions_towards
            .iter()
            .chain(&l.missions_inside)
            .collect();
        let missions = (s.model.current != Some(i) && !names.is_empty())
            .then_some(s.art.mission.as_ref())
            .flatten();
        let style = match (&change, &missions) {
            (None, None) => return,
            (Some(_), Some(_)) => "MapIconBubbleTwoIcons",
            _ => "MapIconBubbleSingleIcon",
        };
        let scale = 0.6 * z;
        let bubble = self.style(style);
        let [w, h] = bubble
            .as_ref()
            .map_or([100.0, 50.0], |(i, ..)| [i.source[2], i.source[3]])
            .map(|v| v * scale);
        let top_left = [
            at[0] - w / 2.0,
            at[1] - s.look.icon_size * 0.5 * z - h / 2.0,
        ];
        if let Some(m) = s.mouse {
            let inside = |k: usize, len: f32| m[k] > top_left[k] && m[k] < top_left[k] + len;
            self.out.on_bubble |= inside(0, w) && inside(1, h);
        }
        if let Some((icon, color, _)) = &bubble {
            sprite(self.list, icon, top_left, [0.0; 2], [scale; 2], 0.0, *color);
        }
        let slot = |x: f32| [top_left[0] + x * w, top_left[1] + 0.4 * h];
        let (one, two) = if change.is_some() && missions.is_some() {
            (slot(0.25), slot(0.75))
        } else {
            (slot(0.5), slot(0.5))
        };
        let height = h / 2.0;
        let draw = |p: &mut Self, icon: &Icon, at: [f32; 2], color: Color| {
            let k = height / icon.source[3].max(1.0);
            sprite(p.list, icon, at, icon.origin, [k; 2], 0.0, color);
        };
        if let Some((text, icon)) = change {
            let red = paint::named(self.ui, "Red", Color::rgba(255, 0, 0, 255));
            let yellow = paint::named(self.ui, "Yellow", Color::rgba(255, 255, 0, 255));
            let mut color = red.lerp(yellow, pulse - 1.0);
            if self.mouse_near(one, height / 2.0) && self.preferred(one) {
                color = half_white(color);
                self.tip_at(one, text.clone());
            }
            draw(self, icon, one, color);
        }
        if let Some(icon) = missions {
            let mut color = l.missions_accent.unwrap_or(rgba(s.look.indicator_color));
            if self.mouse_near(two, height / 2.0) && self.preferred(two) {
                color = half_white(color);
                let b = paint::named(self.ui, "TextColorBright", Color::WHITE);
                let title = s.texts.game("mission");
                let mut text = format!("‖color:{},{},{}‖{title}‖end‖", b.r, b.g, b.b);
                for n in names {
                    text.push_str("\n- ");
                    text.push_str(&n.replace('\n', " "));
                }
                self.tip_at(two, text);
            }
            draw(self, icon, two, color);
        }
    }

    /// Points to a location outside the view (§5.9).
    fn location_indicator(&mut self, i: usize) {
        let s = self.s;
        let l = &s.model.locations[i];
        if self.unknown(i) {
            return;
        }
        let at = s.view.screen(s.area, l.position);
        if s.shortcuts == Some(Some(i))
            && let Some(icon) = &l.symbol
        {
            let color = l.faction.as_ref().map_or(l.color, |f| f.color);
            self.off_screen(icon, 42.0, color, at);
        } else if l.off_screen_indicator {
            if let Some(icon) = &l.symbol {
                self.off_screen(icon, 42.0, l.color, at);
            }
        } else if !l.missions_inside.is_empty()
            && let Some(icon) = &s.art.mission
        {
            let color = l.inside_accent.unwrap_or(rgba(s.look.indicator_color));
            self.off_screen(icon, 18.0, color, at);
        }
    }

    /// An icon `width` wide at the map's edge with an arrow outwards, when
    /// `at` lies beyond that edge.
    fn off_screen(&mut self, icon: &Icon, width: f32, color: Color, at: [f32; 2]) {
        let s = self.s;
        if s.art.mission.is_none() {
            return;
        }
        let g = self.ui.scale().scale;
        let margin = scale_i(40, g);
        let left = s.area.x + margin;
        let right = s.panel.unwrap_or(s.area.right() - margin);
        let inside = scale_i(60, g);
        let (x, side) = if at[0] > right as f32 {
            (right - inside, 1.0)
        } else if at[0] < left as f32 {
            (left + inside, -1.0)
        } else {
            return;
        };
        let width = width * self.zoom;
        let at = [x as f32, at[1]];
        sized(self.list, icon, at, width, color);
        if let Some(arrow) = &self.arrow {
            let at = [at[0] + side * width, at[1]];
            let turn = QUARTER * side;
            sprite(self.list, arrow, at, arrow.origin, [0.5; 2], turn, color);
        }
    }

    // ---- read-outs -------------------------------------------------------

    /// The graph, the numbers and the position bar (§5.10).
    fn read_outs(&mut self, strength: f32) {
        let (s, r) = (self.s, self.s.area);
        let g = self.ui.scale().scale;
        if let Some((sheet, columns, rows, frames)) = &s.art.graph {
            let (w, h) = (
                sheet.source[2] / *columns as f32,
                sheet.source[3] / *rows as f32,
            );
            let i = (s.view.time * 5.0) as i64 % i64::from(*frames);
            let mut frame = cell(sheet, i as i32, *columns, w, h);
            // Upside down.
            frame.source[1] += h;
            frame.source[3] = -h;
            let y = r.bottom() as f32 - (h + 30.0) * g;
            let dst = [r.x as f32, y, w * g, h * g];
            paint::icon_quad(self.list, &frame, dst, Color::WHITE);
        }
        let color = rgba(s.look.indicator_color).mul_alpha(s.view.hud);
        let flicker = fastrand::f32() * 0.04 - 0.02;
        let own = |k: &str| s.texts.own(k, &[]);
        let flux = format!("{} {}", own("map-flux"), (strength + flicker) * 500.0);
        let position = format!(
            "{} {}   {} {}",
            own("map-latitude"),
            -s.view.offset[1] / 100.0,
            own("map-longitude"),
            -s.view.offset[0] / 100.0
        );
        let top = (r.y + scale_i(5, g)) as f32;
        for (text, x) in [
            (flux, r.right() - scale_i(170, g)),
            (position, r.x + scale_i(5, g)),
        ] {
            let at = [x as f32, top];
            paint::text(self.ui, self.list, "SmallFont", &text, at, color, 1.0);
        }
        let (w, h) = (scale_i(300, g), scale_i(10, g));
        let bar = Rect::new(r.center()[0] - w / 2, r.y + scale_i(10, g) - h / 2, w, h);
        self.list
            .rect(bar.to_f32(), Color::BLACK.mul_alpha(0.8).to_f32());
        paint::outline(self.list, bar.to_f32(), color, 1.0);
        let area = [r.w as f32, r.h as f32];
        let (min, max) = offset_limits(area, self.zoom, s.model.size);
        let at = 1.0 - inverse_lerp(min[0], max[0], s.view.offset[0]).clamp(0.0, 1.0);
        let marker = [
            bar.x as f32 + at * w as f32,
            bar.y as f32,
            scale_i(5, g) as f32,
            h as f32,
        ];
        self.list.rect(marker, color.to_f32());
    }
}

/// Frame `i` of a sheet.
fn cell(sheet: &Icon, i: i32, columns: i32, w: f32, h: f32) -> Icon {
    let (x, y) = (i % columns, i / columns);
    Icon {
        source: [
            sheet.source[0] + x as f32 * w,
            sheet.source[1] + y as f32 * h,
            w,
            h,
        ],
        ..sheet.clone()
    }
}

/// Texture scale and colour of the three layers of static (§5.2). The
/// strength is above 1 and white cannot get whiter, so the factor of 5 % is
/// a step of its own.
fn static_layers(strength: f32, scale: f32) -> [(f32, Color); 3] {
    let white = Color::WHITE.mul_alpha(strength).mul_alpha(0.05);
    let dark = Color::rgba(20, 20, 20, 25);
    [(strength, white), (strength * 2.0, dark), (scale, white)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured in two screenshots of the original (2026-12-22): without the
    /// tile art the static has a mean of 12.4 and a deviation of 5.1–5.2.
    #[test]
    fn static_is_as_bright_as_in_the_original() {
        let layers = static_layers(1.0 + noise_map().sample(0.0, 0.0), 2.5);
        assert_eq!(layers[0].1.a, 12);
        // The texture's mean grey is 129.6.
        let mean = layers.iter().fold(0.0, |below, (_, c)| {
            let a = f32::from(c.a) / 255.0;
            129.6 * f32::from(c.r) / 255.0 * a + below * (1.0 - a)
        });
        assert!((mean - 12.4).abs() < 0.5, "{mean}");
    }

    fn look() -> MapLook {
        MapLook {
            connection_width: 6.0,
            connection_color: [1, 0, 0, 255],
            unvisited_color: [2, 0, 0, 255],
            highlighted_color: [3, 0, 0, 255],
            ..MapLook::default()
        }
    }

    #[test]
    fn connection_colours_and_widths() {
        // §13.2, displayed location 0.
        let c = |passed, loaded| ConnectionModel {
            ends: [0, 1],
            passed,
            loaded,
            ..ConnectionModel::default()
        };
        let of = |c: &ConnectionModel, selected, hovered| {
            let (color, w) = connection_look(&look(), c, [Some(0), selected, hovered], 1.0);
            (color.r, w)
        };
        assert_eq!(of(&c(true, false), None, None), (1, 6));
        assert_eq!(of(&c(false, false), None, None), (2, 6));
        assert_eq!(of(&c(false, true), None, None), (3, 9));
        assert_eq!(of(&c(false, false), Some(1), None), (3, 12));
        assert_eq!(of(&c(false, false), Some(2), Some(1)), (3, 12));
        assert_eq!(of(&c(false, true), Some(1), Some(1)), (3, 18));
        assert_eq!(of(&c(false, false), None, Some(0)), (2, 6), "itself");
        let far = ConnectionModel {
            ends: [1, 2],
            ..c(false, false)
        };
        assert_eq!(of(&far, Some(1), None), (2, 6), "not from here");
    }

    #[test]
    fn the_highlight_runs_from_the_party() {
        let half = |reversed| -> Vec<usize> {
            (1..6)
                .filter(|&i| beyond_sweep(i, 1, 6, reversed, 0.5))
                .collect()
        };
        assert_eq!(half(false), [4, 5]);
        assert_eq!(half(true), [1, 2]);
        assert!(!beyond_sweep(0, 0, 1, false, 0.0), "a single segment");
    }

    #[test]
    fn connection_icons_are_centred() {
        let (a, b) = ([0.0, 10.0], [200.0, 10.0]);
        let x = |n: usize| -> Vec<f32> {
            (0..n)
                .map(|j| connection_icon(a, b, n, j, 28.0)[0])
                .collect()
        };
        assert_eq!(x(1), [100.0]);
        assert_eq!(x(2), [86.0, 114.0]);
        assert_eq!(x(3), [72.0, 100.0, 128.0]);
        assert_eq!(x(4), [58.0, 86.0, 114.0, 142.0]);
    }

    #[test]
    fn mission_icons_run_beside_other_icons() {
        // §13.3: from the second location (800) to the first (400).
        let p = mission_icon([800.0, 300.0], [400.0, 300.0], 0.25, true, 1.0);
        assert!(
            (p[0] - 670.0).abs() < 0.01 && (p[1] - 289.39).abs() < 0.01,
            "{p:?}"
        );
        let p = mission_icon([800.0, 300.0], [400.0, 300.0], 0.25, false, 1.0);
        assert!((p[0] - 670.0).abs() < 0.01 && p[1] == 300.0);
    }
}
