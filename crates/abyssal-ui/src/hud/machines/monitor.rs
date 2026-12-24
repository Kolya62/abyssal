// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The status monitor interface (`MiniMap`): mode buttons, the hull status
//! map with water, oxygen, breaches, doors and "you are here", the
//! electrical view, the item finder, zoom and pan, the hull tooltip and
//! the no-power warning. Rules: `docs/specs/status-monitor.md` §5–§13.

use std::sync::Arc;

use super::frame::{item_frame_margin, item_frame_offset};
use super::widgets::{named, xna};
use super::{Ctx, MonitorModel};
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::hud::inventory::HudTexts;
use crate::rect::{Anchor, Rect};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

// Matches original behaviour: status-monitor.md §1 colours.
const BASE: Color = Color::rgba(15, 178, 107, 255);
const WET: Color = Color::rgba(11, 122, 205, 255);
const DOOR: Color = Color::rgba(154, 213, 163, 255);
const ELECTRICAL: Color = Color::rgba(243, 162, 50, 255);
const WATER_FILL: Color = Color::rgba(17, 173, 179, 127);
const ZOOM_RANGE: (f32, f32) = (0.5, 10.0);

/// Modes (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    HullStatus,
    Electrical,
    ItemFinder,
    None,
}

/// "Colour × f": alpha only (§1).
fn times(c: Color, f: f32) -> Color {
    let a = (f32::from(c.a) * f).clamp(0.0, 255.0) as u8;
    Color::rgba(c.r, c.g, c.b, a)
}

/// Gradient over evenly spaced colours (§1).
fn gradient(t: f32, colors: &[Color]) -> Color {
    super::widgets::gradient(colors, t)
}

/// Built status monitor interface.
#[derive(Debug, Clone)]
pub struct MonitorUi {
    back: NodeId,
    #[cfg_attr(not(test), allow(dead_code))]
    row: NodeId,
    #[cfg_attr(not(test), allow(dead_code))]
    bottom: NodeId,
    map: NodeId,
    front: NodeId,
    buttons: [NodeId; 3],
    search_row: NodeId,
    search: NodeId,
    suggestions: NodeId,
    suggestion_items: Vec<(NodeId, usize)>,
    tooltip: NodeId,
    tooltip_lines: [NodeId; 4],
    mode: Mode,
    zoom: f32,
    pan: [f32; 2],
    drag_start: Option<[f32; 2]>,
    dragging: bool,
    last_mouse: [f32; 2],
    blips: Vec<[f32; 2]>,
    blip_phase: f32,
    chosen: Option<usize>,
    hovered: Option<usize>,
    texts: MonitorTexts,
    time: f64,
}

#[derive(Debug, Clone, Default)]
struct MonitorTexts {
    no_power: String,
    breach: String,
    air: String,
    air_none: String,
    water: String,
    water_none: String,
    battery: String,
    junction_power: String,
    junction_load: String,
    durability: String,
}

impl MonitorUi {
    /// Builds the contents (§5.2).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &MonitorModel, texts: &dyn HudTexts) -> Self {
        let t = |k: &str| super::text(texts, k);
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let fr = ui.rect(frame);
        let inner = [fr.w - margin[0], fr.h - margin[1]];
        let back = ui.custom(
            Some(frame),
            Layout::abs(inner[0], inner[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
        );
        let padded = ui.frame(
            Some(frame),
            Layout::abs(inner[0], inner[1]).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        let map = ui.custom(Some(padded), Layout::rel(1.0, 1.0).anchor(Anchor::Center));
        ui.set_focusable(map, true);
        let g = ui.scale().scale;
        let row_h = (40.0 * g) as i32;
        let row = ui.group(
            Some(padded),
            Layout::rel(0.5, 0.15).limits([0, 0], [i32::MAX, row_h]),
            true,
            Anchor::TopLeft,
        );
        ui.set_focusable(row, true);
        let mut buttons = Vec::new();
        for (style, tip) in [
            (
                "StatusMonitorButton.HullStatus",
                "StatusMonitorButton.HullStatus.Tooltip",
            ),
            (
                "StatusMonitorButton.ElectricalView",
                "StatusMonitorButton.ElectricalView.Tooltip",
            ),
            (
                "StatusMonitorButton.ItemFinder",
                "StatusMonitorButton.ItemFinder.Tooltip",
            ),
        ] {
            let b = ui.button(
                Some(row),
                Layout::rel(0.25, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            ui.set_tooltip(b, Some(t(tip)));
            buttons.push(b);
        }
        let bottom = ui.frame(
            Some(padded),
            Layout::rel(0.5, 0.15)
                .anchor(Anchor::BottomCenter)
                .limits([0, 0], [i32::MAX, row_h]),
            StyleRef::None,
        );
        ui.set_focusable(bottom, false);
        let search_row = ui.group(
            Some(bottom),
            Layout::rel(1.5, 1.0).anchor(Anchor::Center),
            true,
            Anchor::Center,
        );
        let search = ui.text_box(
            Some(search_row),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.add_text_box_cross(search);
        ui.set_visible(search_row, false);
        let front = ui.custom(
            Some(frame),
            Layout::abs(inner[0], inner[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
        );
        ui.recompute();
        // The layers and the map sit between the two rows (§5.2 step 6).
        let cap = inner[1] - ui.rect(bottom).h - ui.rect(row).h;
        for id in [back, front, map] {
            ui.set_limits(id, [0, 0], [i32::MAX, cap.max(1)]);
        }
        // Canvas children: the hull tooltip and the search suggestions.
        let canvas = ui.canvas();
        let tooltip = ui.frame(
            Some(canvas),
            Layout::rel(0.13, 0.13).limits([250, 150], [i32::MAX, i32::MAX]),
            StyleRef::Named("GUIToolTip"),
        );
        ui.set_focusable(tooltip, false);
        let tg = ui.group(
            Some(tooltip),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(tg, 0, 0.05, true);
        let mut lines = Vec::new();
        for h in [0.4, 0.3, 0.3, 0.3] {
            let l = ui.text(
                Some(tg),
                Layout::rel(1.0, h),
                "",
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(l, Some("Font"), true, None);
            ui.set_focusable(l, false);
            lines.push(l);
        }
        ui.set_visible(tooltip, false);
        let suggestions = ui.list_box(
            Some(canvas),
            Layout::abs(10, 10),
            StyleRef::Named("GUIToolTip"),
        );
        ui.set_list_select_sound(suggestions, true);
        ui.set_visible(suggestions, false);
        let mut s = Self {
            back,
            row,
            bottom,
            map,
            front,
            buttons: [buttons[0], buttons[1], buttons[2]],
            search_row,
            search,
            suggestions,
            suggestion_items: Vec::new(),
            tooltip,
            tooltip_lines: [lines[0], lines[1], lines[2], lines[3]],
            mode: Mode::None,
            zoom: 1.0,
            pan: [0.0; 2],
            drag_start: None,
            dragging: false,
            last_mouse: [0.0; 2],
            blips: Vec::new(),
            blip_phase: 0.0,
            chosen: None,
            hovered: None,
            texts: MonitorTexts {
                no_power: t("SteeringNoPowerTip"),
                breach: t("MiniMapHullBreach"),
                air: t("MiniMapAirQuality"),
                air_none: t("MiniMapAirQualityUnavailable"),
                water: t("MiniMapWaterLevel"),
                water_none: t("MiniMapWaterLevelUnavailable"),
                battery: t("statusmonitor.battery.tooltip"),
                junction_power: texts
                    .text("statusmonitor.junctionpower.tooltip")
                    .unwrap_or_else(|| t("statusmonitor.junctioncurrent.tooltip")),
                junction_load: t("statusmonitor.junctionload.tooltip"),
                durability: t("statusmonitor.durability.tooltip"),
            },
            time: 0.0,
        };
        s.mode = s.default_mode(m);
        s
    }

    fn default_mode(&self, m: &MonitorModel) -> Mode {
        if m.enable[0] {
            Mode::HullStatus
        } else if m.enable[1] {
            Mode::Electrical
        } else if m.enable[2] {
            Mode::ItemFinder
        } else {
            Mode::None
        }
    }

    /// The hull status container's size (§6.2), for the blueprint bake.
    pub fn container_size(&self, ui: &Ui, m: &MonitorModel) -> [f32; 2] {
        let c = self.container(ui, m);
        [c[2], c[3]]
    }

    /// Named elements for layout tests.
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        vec![
            ("back", self.back),
            ("front", self.front),
            ("map", self.map),
            ("row", self.row),
            ("hull_button", self.buttons[0]),
            ("electrical_button", self.buttons[1]),
            ("finder_button", self.buttons[2]),
            ("bottom", self.bottom),
            ("search", self.search),
            ("search_row", self.search_row),
        ]
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut v = self.buttons.to_vec();
        v.push(self.search);
        v.push(self.map);
        v.push(self.suggestions);
        v
    }

    /// The hull status container inside the map (§6.2).
    fn container(&self, ui: &Ui, m: &MonitorModel) -> [f32; 4] {
        let p = ui.rect(self.map);
        let [_, _, w, h] = m.borders;
        if w <= 0.0 || h <= 0.0 || p.h <= 0 {
            return p.to_f32();
        }
        let a = w / h;
        let pa = p.w as f32 / p.h as f32;
        let scale = if pa > a { [a / pa, 1.0] } else { [1.0, pa / a] };
        let cw = (p.w as f32 * scale[0] * 0.9) as i32 as f32;
        let ch = (p.h as f32 * scale[1] * 0.9) as i32 as f32;
        [
            p.x as f32 + ((p.w as f32 - cw) / 2.0).trunc(),
            p.y as f32 + ((p.h as f32 - ch) / 2.0).trunc(),
            cw,
            ch,
        ]
    }

    /// A sub-local rectangle scaled into the container (§6.1).
    fn scaled(m: &MonitorModel, c: [f32; 4], r: [f32; 4]) -> [f32; 4] {
        let [bx, by, bw, bh] = m.borders;
        if bw <= 0.0 || bh <= 0.0 {
            return [c[0], c[1], 0.0, 0.0];
        }
        [
            c[0] + (r[0] - bx) / bw * c[2],
            c[1] + (by - r[1]) / bh * c[3],
            r[2] / bw * c[2],
            r[3] / bh * c[3],
        ]
    }

    /// The zoomed container for the electrical view and finder (§12).
    fn zoomed(&self, c: [f32; 4]) -> [f32; 4] {
        let cx = c[0] + c[2] / 2.0 + self.pan[0];
        let cy = c[1] + c[3] / 2.0 + self.pan[1];
        let w = c[2] * self.zoom;
        let h = c[3] * self.zoom;
        [cx - w / 2.0, cy - h / 2.0, w, h]
    }

    fn set_mode(&mut self, ui: &mut Ui, mode: Mode) {
        self.mode = mode;
        self.zoom = 1.0;
        self.pan = [0.0; 2];
        for (k, b) in self.buttons.iter().enumerate() {
            let selected = matches!(
                (k, mode),
                (0, Mode::HullStatus) | (1, Mode::Electrical) | (2, Mode::ItemFinder)
            );
            ui.set_selected(*b, selected);
        }
    }

    /// One frame (§8–§12).
    #[allow(clippy::too_many_lines)]
    pub fn update(&mut self, ui: &mut Ui, m: &MonitorModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        self.time = ctx.time;
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) => {
                    if let Some(k) = self.buttons.iter().position(|b| *b == id) {
                        let mode = [Mode::HullStatus, Mode::Electrical, Mode::ItemFinder][k];
                        self.set_mode(ui, mode);
                    }
                }
                UiEvent::TextChanged(id) if id == self.search => {
                    self.blips.clear();
                    self.chosen = None;
                    self.show_suggestions(ui, m);
                }
                UiEvent::Submitted(id) if id == self.search => {
                    let selected = ui
                        .list_selection(self.suggestions)
                        .first()
                        .and_then(|s| self.suggestion_items.iter().find(|x| x.0 == *s))
                        .map(|x| x.1);
                    if ui.is_visible(self.suggestions)
                        && let Some(k) = selected
                    {
                        self.choose(ui, m, k);
                    } else {
                        self.run_search(ui, m);
                    }
                }
                UiEvent::SelectionChanged(id) if id == self.suggestions => {
                    if let Some(k) = ui
                        .list_selection(id)
                        .first()
                        .and_then(|s| self.suggestion_items.iter().find(|x| x.0 == *s))
                        .map(|x| x.1)
                    {
                        self.choose(ui, m, k);
                    }
                }
                _ => {}
            }
        }
        // Mode buttons enabled by their properties; the default mode rule.
        for (k, b) in self.buttons.iter().enumerate() {
            ui.set_enabled(*b, m.enable[k]);
        }
        let current_enabled = match self.mode {
            Mode::HullStatus => m.enable[0],
            Mode::Electrical => m.enable[1],
            Mode::ItemFinder => m.enable[2],
            Mode::None => false,
        };
        if !current_enabled || self.mode == Mode::None {
            let mode = self.default_mode(m);
            if mode != self.mode || !self.buttons.iter().any(|b| ui.is_selected(*b)) {
                self.set_mode(ui, mode);
            }
        }
        ui.set_visible(self.search_row, self.mode == Mode::ItemFinder);
        if self.mode != Mode::ItemFinder {
            ui.set_visible(self.suggestions, false);
        }
        // Blip phase (§14).
        if self.blip_phase > 1.0 {
            self.blip_phase = 0.0;
        }
        self.blip_phase += ctx.input.dt;
        // Zoom and pan (§12).
        let mouse = ctx.input.mouse;
        let on_map = ui.mouse_on() == Some(self.map);
        if self.mode != Mode::HullStatus {
            if on_map && ctx.input.primary_down {
                self.drag_start = Some(mouse);
            }
            if !ctx.input.primary_held {
                self.drag_start = None;
                self.dragging = false;
            }
            if let Some(s) = self.drag_start {
                let d = [mouse[0] - s[0], mouse[1] - s[1]];
                let threshold = (64.0 * ui.scale().scale) as i32 as f32;
                if self.dragging || d[0] * d[0] + d[1] * d[1] > threshold {
                    self.dragging = true;
                    self.pan[0] += mouse[0] - self.last_mouse[0];
                    self.pan[1] += mouse[1] - self.last_mouse[1];
                }
            }
            if on_map && ctx.input.wheel != 0.0 {
                let z = (self.zoom + ctx.input.wheel * 120.0 / 1000.0 * self.zoom)
                    .clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
                let f = z / self.zoom;
                self.pan = [self.pan[0] * f, self.pan[1] * f];
                self.zoom = z;
            }
        }
        self.last_mouse = mouse;
        // Hover and tooltip (§9.1, §9.6, §10).
        ui.set_visible(self.tooltip, false);
        self.hovered = None;
        if !m.powered || !m.in_sub || !on_map {
            return;
        }
        let c = self.container(ui, m);
        let inside = |r: [f32; 4]| {
            mouse[0] >= r[0] && mouse[0] < r[0] + r[2] && mouse[1] >= r[1] && mouse[1] < r[1] + r[3]
        };
        match self.mode {
            Mode::HullStatus => {
                if let Some(d) = m.doors.iter().find(|d| {
                    let r = Self::scaled(m, c, d.rect);
                    inside(door_rect(r))
                }) {
                    let r = Self::scaled(m, c, d.rect);
                    let centre = [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
                    self.show_tooltip(ui, centre, &d.name, [("", None), ("", None), ("", None)]);
                    return;
                }
                let Some(k) = m
                    .hulls
                    .iter()
                    .position(|h| !h.distorted && inside(Self::scaled(m, c, h.rect)))
                else {
                    return;
                };
                self.hovered = Some(k);
                let h = &m.hulls[k];
                let group: Vec<usize> = if h.linked.is_empty() {
                    vec![k]
                } else {
                    h.linked.clone()
                };
                let mut bb = Self::scaled(m, c, m.hulls[group[0]].rect);
                for &g in &group[1..] {
                    let r = Self::scaled(m, c, m.hulls[g].rect);
                    let x1 = (bb[0] + bb[2]).max(r[0] + r[2]);
                    let y1 = (bb[1] + bb[3]).max(r[1] + r[3]);
                    bb[0] = bb[0].min(r[0]);
                    bb[1] = bb[1].min(r[1]);
                    bb[2] = x1 - bb[0];
                    bb[3] = y1 - bb[1];
                }
                let red = named(ui, "Red", xna("Red"));
                let light_green = xna("LightGreen");
                let breach = (h.breach > 0.1).then(|| (self.texts.breach.clone(), Some(red)));
                let air = match h.oxygen {
                    None => (self.texts.air_none.clone(), Some(red)),
                    Some(v) => (
                        super::frame::label_value(
                            &self.texts.air,
                            &format!("{}%", v.round_ties_even() as i32),
                            ctx.language,
                        ),
                        Some(red.lerp(light_green, v / 100.0)),
                    ),
                };
                let water = match h.water {
                    None => (self.texts.water_none.clone(), Some(red)),
                    Some(v) => (
                        super::frame::label_value(
                            &self.texts.water,
                            &format!("{}%", v.round_ties_even() as i32),
                            ctx.language,
                        ),
                        Some(light_green.lerp(red, v / 100.0)),
                    ),
                };
                let (b, bc) = breach.unwrap_or_default();
                self.show_tooltip(
                    ui,
                    [bb[0] + bb[2] / 2.0, bb[1] + bb[3] / 2.0],
                    &h.name,
                    [(&b, bc), (&air.0, air.1), (&water.0, water.1)],
                );
            }
            Mode::Electrical => {
                let z = self.zoomed(c);
                for d in &m.devices {
                    if d.icon.is_none() {
                        continue;
                    }
                    let r = Self::scaled(m, z, d.rect);
                    if !inside(r) {
                        continue;
                    }
                    let col = gradient(
                        d.durability as f32 / 100.0,
                        &[
                            named(ui, "Red", xna("Red")),
                            named(ui, "Orange", xna("Orange")),
                            named(ui, "Green", xna("Green")),
                            named(ui, "Green", xna("Green")),
                        ],
                    );
                    let l1 = d.junction.map_or(String::new(), |(p, _)| {
                        self.texts
                            .junction_power
                            .replace("[amount]", &p.to_string())
                    });
                    let l2 = if let Some(b) = d.battery {
                        self.texts.battery.replace("[amount]", &b.to_string())
                    } else if let Some((p, l)) = d.junction {
                        self.texts
                            .junction_load
                            .replace("[amount]", &p.to_string())
                            .replace("[load]", &l.to_string())
                    } else {
                        String::new()
                    };
                    let l3 = self
                        .texts
                        .durability
                        .replace("[amount]", &d.durability.to_string());
                    self.show_tooltip(
                        ui,
                        [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0],
                        &d.name,
                        [(&l1, None), (&l2, None), (&l3, Some(col))],
                    );
                    break;
                }
            }
            _ => {}
        }
    }

    fn show_tooltip(
        &mut self,
        ui: &mut Ui,
        at: [f32; 2],
        header: &str,
        lines: [(&str, Option<Color>); 3],
    ) {
        let normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        ui.set_text(self.tooltip_lines[0], header);
        ui.set_text_color(self.tooltip_lines[0], normal);
        for (k, (text, color)) in lines.iter().enumerate() {
            ui.set_text(self.tooltip_lines[k + 1], text);
            ui.set_text_color(self.tooltip_lines[k + 1], color.unwrap_or(normal));
        }
        ui.set_screen_offset(self.tooltip, [0, 0]);
        ui.set_anchor(self.tooltip, Anchor::TopLeft, Anchor::TopLeft);
        ui.recompute();
        let size = ui.rect(self.tooltip);
        let map = ui.rect(self.map);
        let mut x = at[0] as i32;
        let mut y = at[1] as i32;
        x = x.min(map.right());
        y = y.min(map.bottom());
        let (sw, sh) = (ui.screen().0 as i32, ui.screen().1 as i32);
        if x + size.w > sw {
            x -= size.w;
        }
        if y + size.h > sh {
            y -= size.h;
        }
        ui.set_screen_offset(self.tooltip, [x - size.x, y - size.y]);
        ui.set_visible(self.tooltip, true);
        ui.recompute();
    }

    /// Shows the suggestions matching the search text (§11.1).
    fn show_suggestions(&mut self, ui: &mut Ui, m: &MonitorModel) {
        for (id, _) in self.suggestion_items.drain(..) {
            ui.remove(id);
        }
        let text = ui.text_box_text(self.search).to_lowercase();
        let sr = ui.rect(self.search);
        let h = ui.rect(self.map).h.max(1) / 2;
        ui.set_screen_offset(self.suggestions, [0, 0]);
        ui.set_abs_size(self.suggestions, [sr.w, h]);
        ui.set_anchor(self.suggestions, Anchor::TopLeft, Anchor::TopLeft);
        ui.recompute();
        let base = ui.rect(self.suggestions);
        ui.set_screen_offset(self.suggestions, [sr.x - base.x, sr.y - h - base.y]);
        ui.recompute();
        if text.trim().is_empty() {
            ui.set_visible(self.suggestions, false);
            return;
        }
        let content = ui.list_content(self.suggestions);
        let row_h = (h / 4).max(1);
        for (k, e) in m.suggestions.iter().enumerate() {
            if !e.present || !e.name.to_lowercase().contains(text.trim()) {
                continue;
            }
            let f = ui.text(
                Some(content),
                Layout::abs(sr.w, row_h),
                &e.name,
                Alignment::CENTER_LEFT,
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_fixed_size(f, true);
            self.suggestion_items.push((f, k));
        }
        tracing::debug!(
            "item finder: {} suggestions for {text:?} ({} entries, {} present)",
            self.suggestion_items.len(),
            m.suggestions.len(),
            m.suggestions.iter().filter(|e| e.present).count()
        );
        // The first visible entry is selected (§11.1).
        ui.select_list_item(self.suggestions, 0);
        ui.set_visible(self.suggestions, !self.suggestion_items.is_empty());
    }

    fn choose(&mut self, ui: &mut Ui, m: &MonitorModel, k: usize) {
        self.chosen = Some(k);
        if let Some(e) = m.suggestions.get(k) {
            ui.set_text_box_text(self.search, &e.name);
        }
        ui.release_focus();
        ui.set_visible(self.suggestions, false);
        self.run_search(ui, m);
    }

    /// Search (§11.1): the chosen prefab, else the first whose name equals
    /// the text ignoring case; blips at the found items.
    fn run_search(&mut self, ui: &mut Ui, m: &MonitorModel) {
        let text = ui.text_box_text(self.search);
        let k = self.chosen.or_else(|| {
            m.suggestions
                .iter()
                .position(|e| e.name.eq_ignore_ascii_case(text.trim()))
        });
        let Some(k) = k else {
            ui.flash(self.search, Some(named(ui, "Red", xna("Red"))));
            return;
        };
        let key = &m.suggestions[k].key;
        let mut blips: Vec<[f32; 2]> = Vec::new();
        for (it, pos) in &m.finder_items {
            if it == key && !blips.contains(pos) {
                blips.push(*pos);
            }
        }
        self.blips = blips;
        ui.set_visible(self.suggestions, false);
    }

    /// Draws the back layer, the map and the front layer.
    #[allow(clippy::too_many_lines)]
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &MonitorModel,
    ) {
        let c = self.container(ui, m);
        let clip = ui.rect(self.map).to_f32();
        if id == self.back {
            list.clip(Some(clip));
            // The blueprint (§7.2): centred on the zoom container's centre
            // (hull status: the container's), scale 1 or the zoom; tint
            // alpha 25 in hull status and electrical view, 127 otherwise.
            if let Some(bp) = &m.blueprint {
                let alpha = if matches!(self.mode, Mode::ItemFinder | Mode::None) {
                    127
                } else {
                    25
                };
                let hull = self.mode == Mode::HullStatus;
                let z = if hull { 1.0 } else { self.zoom };
                let pan = if hull { [0.0; 2] } else { self.pan };
                let cx = c[0] + c[2] / 2.0 + pan[0];
                let cy = c[1] + c[3] / 2.0 + pan[1];
                // Baked for another container size (one frame after a
                // resize): scale to the current one.
                let k = if bp.container[0] > 0.0 {
                    c[2] / bp.container[0]
                } else {
                    1.0
                };
                let [iw, ih] = bp.image.size;
                let (w, h) = (iw as f32 * k * z, ih as f32 * k * z);
                list.quad(
                    TextureKey::Image(Arc::clone(&bp.image)),
                    [cx - w / 2.0, cy - h / 2.0, w, h],
                    None,
                    Color::rgba(255, 255, 255, alpha).to_f32(),
                );
            }
            if m.powered && m.in_sub && self.mode == Mode::HullStatus {
                let red = named(ui, "Red", xna("Red"));
                let green = named(ui, "Green", xna("Green"));
                for hl in m.hulls.iter().filter(|h| !h.distorted) {
                    let r = Self::scaled(m, c, hl.rect);
                    if let Some(w) = hl.fill_water.filter(|_| hl.water.is_some()) {
                        let w = w / 100.0;
                        if r[3] * w > 1.0 {
                            let top = r[1] + r[3] * (1.0 - w);
                            list.rect([r[0], top, r[2], r[3] * w], WATER_FILL.to_f32());
                            if (w - 1.0).abs() > 1e-3 {
                                list.rect(
                                    [r[0], top + 1.0, r[2], 1.0],
                                    times(xna("LightBlue"), 0.5).to_f32(),
                                );
                            }
                        }
                    }
                    if let Some(o) = hl.oxygen {
                        let col = times(red, 0.5).lerp(times(green, 0.3), o / 100.0);
                        list.rect(r, col.to_f32());
                    }
                }
            }
            if m.powered && m.in_sub && self.mode == Mode::ItemFinder {
                // Blips (§11.3): grow to an eighth of the container width in
                // 0.5 s, fade out between 0.25 s and 0.75 s.
                let z = self.zoomed(c);
                let phase = self.blip_phase;
                let a = 1.0 - ((phase - 0.25) * 2.0).clamp(0.0, 1.0);
                let col = times(named(ui, "Red", xna("Red")), a);
                let d = c[2] / 4.0 * phase.min(0.5);
                for b in &self.blips {
                    let rel = Self::scaled(m, [0.0, 0.0, c[2], c[3]], [b[0], b[1], 0.0, 0.0]);
                    let p = [z[0] + rel[0] * self.zoom, z[1] + rel[1] * self.zoom];
                    match &m.ping {
                        Some(sp) => list.quad(
                            TextureKey::File(Arc::clone(&sp.texture)),
                            [p[0] - d / 2.0, p[1] - d / 2.0, d, d],
                            Some(sp.source),
                            col.to_f32(),
                        ),
                        None => crate::paint::outline(
                            list,
                            Rect::new(
                                (p[0] - d / 2.0) as i32,
                                (p[1] - d / 2.0) as i32,
                                d as i32,
                                d as i32,
                            ),
                            col,
                            2,
                        ),
                    }
                }
            }
            list.clip(None);
        } else if id == self.map {
            if !m.in_sub {
                return;
            }
            list.clip(Some(clip));
            match self.mode {
                Mode::HullStatus => self.draw_hulls(ui, list, m, c),
                Mode::Electrical => self.draw_devices(ui, list, m, c),
                _ => {}
            }
            list.clip(None);
        } else if id == self.front {
            list.clip(Some(clip));
            if m.powered && m.in_sub && self.mode == Mode::HullStatus {
                self.draw_front(ui, list, m, c);
            }
            list.clip(None);
            if !m.powered {
                self.draw_no_power(ui, list);
            }
        }
    }

    fn draw_hulls(&self, ui: &mut Ui, list: &mut UiDrawList, m: &MonitorModel, c: [f32; 4]) {
        let language = ui.resources().language.clone();
        let slice = ui.scale().slice_scale;
        let styles = Arc::clone(&ui.resources().styles);
        let scan = styles
            .style("ScanLines")
            .and_then(|s| s.sprites_for(crate::style::State::None).next().cloned());
        let seamless = styles
            .style("ScanLinesSeamless")
            .and_then(|s| s.sprites_for(crate::style::State::None).next().cloned())
            .or_else(|| scan.clone());
        let red = named(ui, "Red", xna("Red"));
        let powered = m.powered;
        let hovered_group: Vec<usize> = self
            .hovered
            .map(|k| {
                let h = &m.hulls[k];
                if h.linked.is_empty() {
                    vec![k]
                } else {
                    h.linked.clone()
                }
            })
            .unwrap_or_default();
        let mut drawn_groups: Vec<Vec<usize>> = Vec::new();
        for (k, h) in m.hulls.iter().enumerate() {
            let r = Self::scaled(m, c, h.rect);
            let ri = Rect::new(
                r[0] as i32,
                r[1] as i32,
                r[2].ceil() as i32,
                r[3].ceil() as i32,
            );
            let neutral = times(if h.wet { WET } else { BASE }, 0.8);
            let (fill, border) = if !powered {
                (times(BASE, 0.1), times(BASE, 0.1))
            } else if h.distorted {
                let mut rng = fastrand::Rng::with_seed((self.time * 1000.0) as u64 + k as u64);
                (
                    Color::BLACK.lerp(Color::rgba(169, 169, 169, 127), rng.f32()),
                    times(neutral, 0.5),
                )
            } else {
                let border = neutral.lerp(red, h.breach.min(1.0));
                if hovered_group.contains(&k) {
                    (Color::WHITE, border.lerp(Color::WHITE, 0.5))
                } else {
                    (times(neutral, 0.8), border)
                }
            };
            // State colour × (A/255) for the scan-line sprite (§9.2).
            let draw_col = if fill == Color::WHITE {
                Color::WHITE
            } else {
                times(fill, f32::from(fill.a) / 255.0)
            };
            let sprite = if h.linked.is_empty() {
                &scan
            } else {
                &seamless
            };
            if let Some(sp) = sprite {
                crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    ri,
                    draw_col,
                    &language,
                    slice,
                    ui.textures(),
                );
            }
            if h.linked.is_empty() {
                crate::paint::outline(list, ri, border, 2);
            } else if !drawn_groups.iter().any(|g| g.contains(&k)) {
                let group = h.linked.clone();
                let rects: Vec<[f32; 4]> = group
                    .iter()
                    .map(|&g| Self::scaled(m, c, m.hulls[g].rect))
                    .collect();
                for (a, b) in outline_edges(&rects) {
                    super::widgets::line(list, None, a, b, 2.0, border);
                }
                drawn_groups.push(group);
            }
        }
        // Doors (§9.3).
        let door_col = if powered { DOOR } else { times(DOOR, 0.1) };
        for d in &m.doors {
            let r = door_rect(Self::scaled(m, c, d.rect));
            let ri = Rect::new(
                r[0] as i32,
                r[1] as i32,
                r[2].ceil() as i32,
                r[3].ceil() as i32,
            );
            if let Some(sp) = &scan {
                crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    ri,
                    times(door_col, f32::from(door_col.a) / 255.0),
                    &language,
                    slice,
                    ui.textures(),
                );
            }
            let th = (ri.w.min(ri.h) / 8).clamp(1, 2);
            crate::paint::outline(list, ri, door_col, th);
        }
    }

    fn draw_devices(&self, ui: &mut Ui, list: &mut UiDrawList, m: &MonitorModel, c: [f32; 4]) {
        let z = self.zoomed(c);
        for d in &m.devices {
            let Some(icon) = &d.icon else { continue };
            let r = Self::scaled(m, z, d.rect);
            let col = if !m.powered {
                times(ELECTRICAL, 0.1)
            } else {
                gradient(
                    d.durability as f32 / 100.0,
                    &[
                        named(ui, "Red", xna("Red")),
                        named(ui, "Orange", xna("Orange")),
                        named(ui, "Green", xna("Green")),
                        named(ui, "Green", xna("Green")),
                    ],
                )
            };
            let (w, h) = (icon.source[2], icon.source[3]);
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            let s = (r[2] / w).min(r[3] / h);
            let cx = r[0] + r[2] / 2.0;
            let cy = r[1] + r[3] / 2.0;
            list.quad(
                TextureKey::File(Arc::clone(&icon.texture)),
                [cx - w * s / 2.0, cy - h * s / 2.0, w * s, h * s],
                Some(icon.source),
                col.with_own_alpha().to_f32(),
            );
        }
    }

    fn draw_front(&self, ui: &mut Ui, list: &mut UiDrawList, m: &MonitorModel, c: [f32; 4]) {
        let language = ui.resources().language.clone();
        let slice = ui.scale().slice_scale;
        let styles = Arc::clone(&ui.resources().styles);
        // Breach glows (§9.5.1).
        if m.show_hull_integrity
            && let Some(glow) = styles.sprite("UIGlowSolidCircular")
        {
            let a = ((2.0 * std::f32::consts::PI * self.blip_phase).sin() + 1.5) * 0.5;
            for g in &m.gaps {
                if g.open <= 0.0 {
                    continue;
                }
                let r = Self::scaled(m, c, g.rect);
                let cx = r[0] + r[2] / 2.0;
                let cy = r[1] + r[3] / 2.0;
                let col = Color::rgba(255, 165, 0, 255).lerp(Color::rgba(255, 0, 0, 255), g.open);
                let col = times(col, a);
                let rr = Rect::new(
                    (cx - r[2]) as i32,
                    (cy - r[3]) as i32,
                    (r[2] * 2.0) as i32,
                    (r[3] * 2.0) as i32,
                );
                crate::paint::draw_ui_sprite(list, glow, rr, col, &language, slice, ui.textures());
            }
        }
        // You are here (§9.5.3).
        if let Some((k, p)) = m.you_are_here
            && let Some(h) = m.hulls.get(k)
            && let Some(dot) = styles.sprite("YouAreHereCircle")
        {
            let r = Self::scaled(m, c, h.rect);
            let fx = (p[0] - h.rect[0]) / h.rect[2].max(1.0) * r[2];
            let fy = (h.rect[1] - p[1]) / h.rect[3].max(1.0) * r[3];
            let d = ui.rect(self.map).w as f32 / 64.0;
            let rr = Rect::new(
                (r[0] + fx - d / 2.0) as i32,
                (r[1] + fy - d / 2.0) as i32,
                d as i32,
                d as i32,
            );
            let col = times(named(ui, "Red", xna("Red")), 0.8);
            crate::paint::draw_ui_sprite(list, dot, rr, col, &language, slice, ui.textures());
        }
    }

    /// The no-power warning (§13.1), centred by the default font's size.
    fn draw_no_power(&self, ui: &mut Ui, list: &mut UiDrawList) {
        let a = (self.time.sin().abs()) as f32;
        if a <= 0.0 {
            return;
        }
        let (Some(sub), Some(font)) = (ui.font("SubHeadingFont"), ui.font("Font")) else {
            return;
        };
        let text = self.texts.no_power.clone();
        let size_sub = ui
            .text_renderer()
            .measure(&sub, &text)
            .unwrap_or((0.0, 0.0));
        let size_font = ui
            .text_renderer()
            .measure(&font, &text)
            .unwrap_or((0.0, 0.0));
        let fr = ui.rect(self.back);
        let centre = [
            fr.x as f32 + fr.w as f32 / 2.0,
            fr.y as f32 + fr.h as f32 / 2.0 - 3.0,
        ];
        let pos = [centre[0] - size_font.0 / 2.0, centre[1] - size_font.1 / 2.0];
        list.rect(
            [pos[0], pos[1], size_sub.0, size_sub.1],
            Color::BLACK.mul_alpha(0.8).to_f32(),
        );
        let col = times(named(ui, "Orange", xna("Orange")), a);
        list.cmds.push(DrawCmd::Text {
            font: sub,
            text,
            origin: pos,
            color: col.to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
            colors: None,
        });
    }
}

/// The door frame: at least 8 px per axis, centred (§6.5).
fn door_rect(r: [f32; 4]) -> [f32; 4] {
    let w = r[2].max(8.0);
    let h = r[3].max(8.0);
    [
        r[0] + r[2] / 2.0 - w / 2.0,
        r[1] + r[3] / 2.0 - h / 2.0,
        w,
        h,
    ]
}

/// The outline of a group of rectangles (§6.4 outline polygon): corners
/// that occur an odd number of times, paired into horizontal and vertical
/// edges.
pub fn outline_edges(rects: &[[f32; 4]]) -> Vec<([f32; 2], [f32; 2])> {
    let key = |v: f32| (v * 4.0).round() as i64;
    let mut counts: Vec<((i64, i64), [f32; 2], u32)> = Vec::new();
    for r in rects {
        for p in [
            [r[0], r[1]],
            [r[0] + r[2], r[1]],
            [r[0], r[1] + r[3]],
            [r[0] + r[2], r[1] + r[3]],
        ] {
            let k = (key(p[0]), key(p[1]));
            match counts.iter_mut().find(|c| c.0 == k) {
                Some(c) => c.2 += 1,
                None => counts.push((k, p, 1)),
            }
        }
    }
    let pts: Vec<((i64, i64), [f32; 2])> = counts
        .into_iter()
        .filter(|c| c.2 % 2 == 1)
        .map(|c| (c.0, c.1))
        .collect();
    let mut edges = Vec::new();
    // Horizontal edges: same y, pairs in x order.
    let mut by_y = pts.clone();
    by_y.sort_by_key(|p| (p.0.1, p.0.0));
    for pair in by_y.chunks(2) {
        if let [a, b] = pair
            && a.0.1 == b.0.1
        {
            edges.push((a.1, b.1));
        }
    }
    let mut by_x = pts;
    by_x.sort_by_key(|p| (p.0.0, p.0.1));
    for pair in by_x.chunks(2) {
        if let [a, b] = pair
            && a.0.0 == b.0.0
        {
            edges.push((a.1, b.1));
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_of_two_stacked_rooms() {
        // Two rooms side by side form one rectangle: 4 edges.
        let e = outline_edges(&[[0.0, 0.0, 10.0, 10.0], [10.0, 0.0, 10.0, 10.0]]);
        assert_eq!(e.len(), 4);
        // An L shape: 6 corners, 6 edges.
        let e = outline_edges(&[[0.0, 0.0, 10.0, 10.0], [10.0, 0.0, 10.0, 20.0]]);
        assert_eq!(e.len(), 6);
    }

    #[test]
    fn colour_times_is_alpha_only() {
        assert_eq!(times(BASE, 0.8), Color::rgba(15, 178, 107, 204));
        assert_eq!(times(BASE, 0.1), Color::rgba(15, 178, 107, 25));
    }

    #[test]
    fn doors_are_at_least_eight_pixels() {
        assert_eq!(door_rect([10.0, 10.0, 2.0, 20.0]), [7.0, 10.0, 8.0, 20.0]);
    }
}
