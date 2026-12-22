// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sonar interface shared by the navigation terminal and the sonar
//! monitor: the control box (passive / active, zoom, directional ping,
//! mineral scanner), the sonar view (background, directional ring, ping
//! circles, blips, sub outlines, sector lines, overlay, signal warning)
//! and, on a nav terminal, the steering graphics and mouse steering drawn
//! inside the view. Rules: `docs/specs/machine-interfaces.md` §6.2, §6.6,
//! §7, §8.

use std::f32::consts::{PI, TAU};

use super::frame::{item_frame_margin, item_frame_offset, normalize};
use super::model::{
    DockingView, LevelEnd, SonarAction, SonarMarker, SonarModel, SonarPortView, SteeringAction,
    SteeringView,
};
use super::sonar_ping::{
    ACTIVE_PING_STRENGTH, Blip, BlipKind, Jammed, Limit, PingGeometry, SECTOR, current_blips,
    distant_blips, drift_blip, line_blips, next_rand, noise_blips, point_blips,
};
use super::widgets::{indicator, light, named, sprite, xna};
use super::{Ctx, MachineAction};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, Icon};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

// Matches original behaviour: machine-interfaces.md §7.1 (border 0.2),
// §7.2 (zoom 1…4, ±15° button), §7.5 (blip fade), §7.6 (colours).
const BORDER: f32 = 0.2;
const ZOOM: (f32, f32) = (1.0, 4.0);
// `sonar-level-content.md` §3.7, §3.8 (s).
const JAM_INTERVAL: f32 = 0.2;
const DISTANT_INTERVAL: f32 = 10.0;
/// Built sonar interface.
#[derive(Debug, Clone)]
pub struct SonarUi {
    component: usize,
    view: NodeId,
    #[cfg_attr(not(test), allow(dead_code))]
    control: NodeId,
    mode_switch: NodeId,
    passive_light: NodeId,
    active_light: NodeId,
    zoom_slider: NodeId,
    directional_switch: NodeId,
    scanner_switch: Option<NodeId>,
    warning: NodeId,
    tip: Option<NodeId>,
    /// The pressure warning (§6.6, `sonar-level-content.md` §9).
    pressure_warning: Option<NodeId>,
    ice_warning: Option<NodeId>,
    /// The smallest port distance in this docking mode (∞ outside).
    docking_distance: f32,
    blips: Vec<Blip>,
    /// Last state of each ping slot (a lower state = a new ping).
    last_states: Vec<f32>,
    jammed: Jammed,
    /// Seconds until the jamming and the far creatures are looked at again.
    jam_timer: f32,
    distant_timer: f32,
    dragging_ring: bool,
    hover_button: bool,
    rng: u64,
    time: f64,
    nudge: Nudge,
    mouse: [f32; 2],
    texts: [String; 8],
}

fn rel_aspect(ui: &Ui) -> f32 {
    let (w, h) = ui.screen();
    if h == 0 {
        return 1.0;
    }
    (w as f32 / h as f32) / (16.0 / 9.0)
}

/// The keyboard steering state (§6.6): accumulation level c and the carried
/// nudge k, in steering-input units.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Nudge {
    c: f32,
    k: [f32; 2],
}

impl Nudge {
    /// One HUD update with the held direction `d` (each axis −1, 0, 1):
    /// the change to add to S and whether it sets the steering user.
    pub(crate) fn step(&mut self, d: [f32; 2], run: bool, dt: f32) -> Option<([f32; 2], bool)> {
        if run {
            *self = Self::default();
            return (d != [0.0, 0.0]).then_some(([d[0] * 200.0 * dt, d[1] * 200.0 * dt], false));
        }
        let step = 5.0 * dt;
        let held = d != [0.0, 0.0];
        self.c = if held {
            (self.c + step).clamp(0.0, 1.0)
        } else {
            (self.c - step).clamp(0.0, 1.0)
        };
        if held {
            let l = d[0].hypot(d[1]);
            self.k[0] += d[0] / l * 0.2 * self.c;
            self.k[1] += d[1] / l * 0.2 * self.c;
        }
        if self.k[0] * self.k[0] + self.k[1] * self.k[1] > 0.01 {
            let out = self.k;
            let f = (1.0 - step).clamp(0.0, 1.0);
            self.k = [self.k[0] * f, self.k[1] * f];
            Some((out, true))
        } else {
            None
        }
    }
}

/// FG-squircular mapping of a square point onto the disc (§6.6).
fn to_disc(v: [f32; 2]) -> [f32; 2] {
    let [x, y] = v;
    let l = x.hypot(y);
    if l <= 0.0 {
        return [0.0, 0.0];
    }
    let k = (x * x + y * y - x * x * y * y).max(0.0).sqrt() / l;
    [x * k, y * k]
}

fn gradient(t: f32, colors: &[Color]) -> Color {
    super::widgets::gradient(colors, t)
}

impl SonarUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        match id {
            "passivesonarindicator" => Some(self.passive_light),
            "activesonarindicator" => Some(self.active_light),
            "sonarmodeswitch" => Some(self.mode_switch),
            "directionalsonarframe" => Some(self.directional_switch),
            _ => None,
        }
    }

    /// Builds the contents: with steering the §6.2 layout, else the sonar
    /// monitor layout of §8.2.
    #[allow(clippy::too_many_lines)]
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        component: usize,
        m: &SonarModel,
        texts: &dyn HudTexts,
    ) -> Self {
        let t = |k: &str| super::text(texts, k);
        let with_steering = m.steering.is_some();
        let ratio = rel_aspect(ui);
        let (w, h) = ui.screen();
        let box_size = if with_steering {
            Layout::rel(0.33, 0.32)
        } else {
            let b = Layout::rel(0.46, 0.4);
            if w as f32 / h.max(1) as f32 >= 16.0 / 9.0 - 1e-3 {
                b.limits(
                    [0, 0],
                    [
                        (380.0 * w as f32 / 1920.0) as i32,
                        (300.0 * h as f32 / 1080.0) as i32,
                    ],
                )
            } else {
                b
            }
        };
        let (view_layout, box_layout) = if with_steering || m.right_layout {
            let s = 1.09 * ratio.min(1.0);
            (
                Layout::rel(s, s)
                    .basis(ScaleBasis::Smallest)
                    .anchor(Anchor::CenterLeft),
                box_size.anchor(Anchor::TopRight).rel_offset(0.025, 0.0),
            )
        } else {
            let mut v = Layout::rel(0.7, 0.7)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::BottomRight);
            if ratio > 0.75 {
                v = v.rel_offset(0.13 * ratio, 0.0);
            }
            (v, box_size.anchor(Anchor::BottomLeft))
        };
        let view = ui.custom(Some(frame), view_layout);
        ui.set_focusable(view, false);
        let control = ui.frame(Some(frame), box_layout, StyleRef::Named("ItemUI"));
        ui.recompute();
        let cr = ui.rect(control);
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let padded = ui.frame(
            Some(control),
            Layout::abs(cr.w - margin[0], cr.h - margin[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        let scanner = m.mineral_scanner[0];
        let area_h = if scanner { 0.4694 * 0.8 } else { 0.4694 };
        let mode_area = ui.frame(
            Some(padded),
            Layout::rel(1.0, area_h).anchor(Anchor::TopCenter),
            StyleRef::None,
        );
        ui.set_focusable(mode_area, false);
        let mode_switch = ui.button(
            Some(mode_area),
            Layout::rel(0.2, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Named("SwitchVertical"),
        );
        ui.set_click_sound(mode_switch, UiSound::UiSwitch);
        let right = ui.frame(
            Some(mode_area),
            Layout::rel(0.7, 0.8)
                .anchor(Anchor::CenterLeft)
                .rel_offset(0.2, 0.0),
            StyleRef::None,
        );
        ui.set_focusable(right, false);
        let passive_light = indicator(
            ui,
            right,
            Layout::rel(1.0, 0.45),
            &t("SonarPassive"),
            "IndicatorLightRedSmall",
        );
        ui.set_tooltip(passive_light, Some(t("SonarTipPassive")));
        let active_light = indicator(
            ui,
            right,
            Layout::rel(1.0, 0.45).anchor(Anchor::BottomLeft),
            &t("SonarActive"),
            "IndicatorLightRedSmall",
        );
        ui.set_tooltip(active_light, Some(t("SonarTipActive")));
        for l in [passive_light, active_light] {
            ui.set_enabled(l, false);
        }
        let lower_h = if scanner { 0.4694 * 1.2 } else { 0.4694 };
        let lower = ui.frame(
            Some(padded),
            Layout::rel(1.0, lower_h).anchor(Anchor::BottomCenter),
            StyleRef::None,
        );
        ui.set_focusable(lower, false);
        let row_h = if scanner { 0.45 * 2.0 / 3.0 } else { 0.45 };
        let zoom_row = ui.frame(
            Some(lower),
            Layout::rel(1.0, row_h).anchor(Anchor::TopCenter),
            StyleRef::None,
        );
        ui.set_focusable(zoom_row, false);
        let zoom_label = ui.text(
            Some(zoom_row),
            Layout::rel(0.3, 0.6).anchor(Anchor::CenterLeft),
            &t("SonarZoom"),
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(zoom_label, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(zoom_label, true, false);
        ui.set_text_color(
            zoom_label,
            named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255)),
        );
        let zoom_slider = ui.scroll_bar(
            Some(zoom_row),
            Layout::rel(0.5, 0.8)
                .anchor(Anchor::CenterLeft)
                .rel_offset(0.35, 0.0),
            StyleRef::Named("DeviceSlider"),
            true,
            0.15,
            0.0,
        );
        let divider = ui.frame(
            Some(padded),
            Layout::rel(0.8, 0.01)
                .anchor(Anchor::Center)
                .rel_offset(0.0, if scanner { -0.1 } else { 0.0 })
                .limits([0, 2], [i32::MAX, 2]),
            StyleRef::Named("HorizontalLine"),
        );
        ui.set_focusable(divider, false);
        let dir_row = ui.frame(
            Some(lower),
            Layout::rel(1.0, row_h).anchor(if scanner {
                Anchor::Center
            } else {
                Anchor::BottomCenter
            }),
            StyleRef::None,
        );
        ui.set_focusable(dir_row, false);
        let directional_switch = ui.button(
            Some(dir_row),
            Layout::rel(0.3, 0.8).anchor(Anchor::CenterLeft),
            "",
            Alignment::CENTER,
            StyleRef::Named("SwitchHorizontal"),
        );
        let dir_label = ui.text(
            Some(dir_row),
            Layout::rel(0.7, 1.0).anchor(Anchor::CenterRight),
            &t("SonarDirectionalPing"),
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(dir_label, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(dir_label, true, false);
        ui.set_text_color(
            dir_label,
            named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255)),
        );
        let mut labels: Vec<NodeId> = [passive_light, active_light]
            .iter()
            .filter_map(|l| ui.tick_box_label(*l))
            .collect();
        labels.push(zoom_label);
        labels.push(dir_label);
        let scanner_switch = scanner.then(|| {
            let row = ui.frame(
                Some(lower),
                Layout::rel(1.0, row_h).anchor(Anchor::BottomCenter),
                StyleRef::None,
            );
            ui.set_focusable(row, false);
            let s = ui.button(
                Some(row),
                Layout::rel(0.3, 0.8).anchor(Anchor::CenterLeft),
                "",
                Alignment::CENTER,
                StyleRef::Named("SwitchHorizontal"),
            );
            let l = ui.text(
                Some(row),
                Layout::rel(0.7, 1.0).anchor(Anchor::CenterRight),
                &t("SonarMineralScanner"),
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(l, Some("SubHeadingFont"), false, None);
            labels.push(l);
            s
        });
        ui.recompute();
        normalize(ui, &labels);
        // Signal warning (§8.2): a quarter of the view, centred, above the
        // centre.
        let warning = ui.text(
            Some(view),
            Layout::rel(1.0, 0.25)
                .anchor(Anchor::Center)
                .pivot(Anchor::BottomCenter),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(warning, Some("LargeFont"), false, None);
        ui.set_focusable(warning, false);
        ui.set_visible(warning, false);
        // The steering tip (§6.6), a child of the steering area.
        let tip = with_steering.then(|| {
            let tip = ui.text(
                Some(view),
                Layout::rel(0.5, 0.1)
                    .anchor(Anchor::BottomCenter)
                    .pivot(Anchor::TopCenter),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUIToolTip"),
            );
            ui.set_text_options(tip, Some("Font"), true, None);
            ui.set_auto_scale(tip, true, false);
            ui.set_focusable(tip, false);
            ui.set_visible(tip, false);
            tip
        });
        // The pressure warning (§6.6): a child of the steering area, red
        // `SubHeadingFont`, centred, on a black × 0.8 background.
        let pressure_warning = with_steering.then(|| {
            let w = ui.text(
                Some(view),
                Layout::rel(0.5, 0.25)
                    .anchor(Anchor::Center)
                    .pivot(Anchor::TopCenter),
                "",
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(w, Some("SubHeadingFont"), false, None);
            let red = named(ui, "Red", xna("Red"));
            ui.set_text_color(w, red);
            ui.set_color(w, Color::rgba(0, 0, 0, 204));
            ui.set_focusable(w, false);
            ui.set_visible(w, false);
            w
        });
        // The ice spire warning (§6.6): the same rectangle and colours,
        // wrapping.
        let ice_warning = with_steering.then(|| {
            let w = ui.text(
                Some(view),
                Layout::rel(0.5, 0.25)
                    .anchor(Anchor::Center)
                    .pivot(Anchor::TopCenter),
                &t("NavTerminalIceSpireWarning"),
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(w, Some("SubHeadingFont"), true, None);
            let red = named(ui, "Red", xna("Red"));
            ui.set_text_color(w, red);
            ui.set_color(w, Color::rgba(0, 0, 0, 204));
            ui.set_focusable(w, false);
            ui.set_visible(w, false);
            w
        });
        let mut s = Self {
            component,
            view,
            control,
            mode_switch,
            passive_light,
            active_light,
            zoom_slider,
            directional_switch,
            scanner_switch,
            warning,
            tip,
            pressure_warning,
            ice_warning,
            docking_distance: f32::MAX,
            blips: Vec::new(),
            last_states: Vec::new(),
            jammed: Jammed::default(),
            jam_timer: 0.0,
            distant_timer: 0.0,
            dragging_ring: false,
            hover_button: false,
            rng: 0x9E37_79B9_7F4A_7C15,
            time: 0.0,
            nudge: Nudge::default(),
            mouse: [0.0; 2],
            texts: [
                t("SonarNoSignal"),
                t("SonarSignalWeak"),
                t("SteeringNoPowerTip"),
                t("SteeringAutoPilotMaintainPosTip"),
                t("SteeringDepthWarning"),
                t("SteeringDepthWarningLow"),
                t("SteeringAutoPilotLocationTip"),
                t("meterformat"),
            ],
        };
        // On load the slider is set from the zoom.
        ui.set_scroll_value(
            s.zoom_slider,
            ((m.zoom - ZOOM.0) / (ZOOM.1 - ZOOM.0)).clamp(0.0, 1.0),
        );
        s.refresh_mode(ui, m);
        s
    }

    /// The new blips of a frame (`sonar-level-content.md` §3.1 steps 9 to
    /// 15).
    fn make_blips(&mut self, m: &SonarModel, radius: f32, dt: f32) {
        let mut state = self.rng;
        let mut rand = || next_rand(&mut state);
        let blips = &mut self.blips;
        let view = PingGeometry {
            center: m.center,
            source: m.center,
            scale: radius / m.range.max(1.0) * m.zoom,
            radius,
            prev: 0.0,
            current: 0.0,
            range: m.range,
            zoom: m.zoom,
            strength: ACTIVE_PING_STRENGTH,
            limit: Limit::Display(None),
        };
        let reach: Vec<f32> = m.pings.iter().map(|p| m.range * p.state / m.zoom).collect();
        current_blips(&m.currents, m.center, &reach, blips, &mut rand);
        drift_blip(m.drift, m.center, m.range, blips, &mut rand);
        self.jam_timer -= dt;
        for (i, p) in m.pings.iter().enumerate() {
            let prev = if p.state < self.last_states[i] {
                0.0
            } else {
                self.last_states[i]
            };
            self.last_states[i] = p.state;
            if self.jam_timer <= 0.0 {
                let far = reach[i] / m.zoom;
                self.jammed
                    .rebuild(m.center, &m.jammers, far, m.pings.len(), blips, &mut rand);
            }
            let geo = PingGeometry {
                prev: radius * prev / m.zoom,
                current: radius * p.state / m.zoom,
                range: m.range / m.zoom,
                limit: Limit::Display(p.directional.then_some(p.direction)),
                ..view
            };
            // Submarines and the level before the point blips (§4.1).
            for line in &m.lines {
                line_blips(line, &geo, &self.jammed, blips, &mut rand);
            }
            point_blips(&m.contacts, &geo, blips, &mut rand);
        }
        if self.jam_timer <= 0.0 {
            self.jam_timer = JAM_INTERVAL;
        }
        self.distant_timer -= dt;
        if self.distant_timer <= 0.0 {
            self.distant_timer = DISTANT_INTERVAL;
            distant_blips(&m.distant, &view, m.range, blips, &mut rand);
        }
        // Passive pings, unless a ping of the active mode runs.
        if !(m.active && m.pings.iter().any(|p| p.current)) {
            if m.pings.is_empty() {
                self.jammed.clear();
            }
            for n in &m.noises {
                noise_blips(n, &view, &m.contacts, &self.jammed, blips, &mut rand);
            }
        }
        self.rng = state;
    }

    fn rand(&mut self) -> f32 {
        next_rand(&mut self.rng)
    }

    /// The steering texts over the view.
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(&'static str, NodeId)> {
        [("tip", self.tip), ("ice", self.ice_warning)]
            .into_iter()
            .filter_map(|(n, id)| Some((n, id?)))
            .collect()
    }

    /// Named elements for layout tests.
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        vec![
            ("sonar_view", self.view),
            ("sonar_box", self.control),
            ("sonar_switch", self.mode_switch),
            ("passive_light", self.passive_light),
            ("active_light", self.active_light),
            ("zoom_slider", self.zoom_slider),
            ("directional_switch", self.directional_switch),
        ]
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut v = vec![
            self.mode_switch,
            self.zoom_slider,
            self.directional_switch,
            self.view,
        ];
        v.extend(self.scanner_switch);
        v
    }

    /// Mode refresh (§7.2): switch, lights, directional and scanner
    /// switches.
    fn refresh_mode(&mut self, ui: &mut Ui, m: &SonarModel) {
        ui.set_selected(self.mode_switch, m.active);
        light(ui, self.passive_light, !m.active);
        light(ui, self.active_light, m.active);
        ui.set_selected(self.directional_switch, m.directional);
        if let Some(s) = self.scanner_switch {
            ui.set_selected(s, m.mineral_scanner[1]);
        }
    }

    /// View geometry: centre, half width, display radius R.
    fn geometry(&self, ui: &Ui) -> ([f32; 2], f32, f32) {
        let r = ui.rect(self.view);
        let half = r.w as f32 / 2.0;
        (
            [r.x as f32 + half, r.y as f32 + r.h as f32 / 2.0],
            half,
            half * (1.0 - BORDER),
        )
    }

    /// The directional ring's inner radius (§7.2).
    fn ring_inner(&self, ui: &Ui, m: &SonarModel) -> f32 {
        let (_, half, _) = self.geometry(ui);
        let view_w = half * 2.0;
        match (&m.sprites.directional_button[0], &m.sprites.background) {
            (Some(b), Some(bg)) if bg.source[2] > 0.0 => half - b.source[2] * view_w / bg.source[2],
            _ => half,
        }
    }

    /// One frame (§7.2, §7.3, §7.5, §6.6 mouse and keys).
    #[allow(clippy::too_many_lines)]
    pub fn update(&mut self, ui: &mut Ui, m: &SonarModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        self.time = ctx.time;
        self.mouse = ctx.input.mouse;
        let dt = ctx.input.dt;
        let item = ctx.item;
        let k = self.component;
        let act = |a: SonarAction, ctx: &mut Ctx<'_>| {
            ctx.actions.push(MachineAction::Sonar(item, k, a));
        };
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) if id == self.mode_switch => {
                    act(SonarAction::Active(!m.active), ctx);
                }
                UiEvent::Clicked(id) if id == self.directional_switch => {
                    act(SonarAction::Directional(!m.directional), ctx);
                }
                UiEvent::Clicked(id) if Some(id) == self.scanner_switch => {
                    act(SonarAction::MineralScanner(!m.mineral_scanner[1]), ctx);
                }
                UiEvent::Moved(id, v) if id == self.zoom_slider => {
                    act(
                        SonarAction::Zoom(ZOOM.0 + (ZOOM.1 - ZOOM.0) * v.clamp(0.0, 1.0)),
                        ctx,
                    );
                }
                _ => {}
            }
        }
        self.refresh_mode(ui, m);
        let target = ((m.zoom - ZOOM.0) / (ZOOM.1 - ZOOM.0)).clamp(0.0, 1.0);
        if (ui.scroll_value(self.zoom_slider) - target).abs() > 1e-3
            && !ui.scroll_dragging(self.zoom_slider)
        {
            ui.set_scroll_value(self.zoom_slider, target);
        }
        let (centre, half, radius) = self.geometry(ui);
        let mouse = ctx.input.mouse;
        let d = [mouse[0] - centre[0], mouse[1] - centre[1]];
        let dist = d[0].hypot(d[1]);
        let view_rect = ui.rect(self.view);
        let in_view = view_rect.contains(mouse);
        // The view takes the mouse only inside its inscribed circle.
        ui.set_focusable(self.view, dist <= half);
        // Wheel zoom over the view (§7.2): wheel delta ÷ 1000 on the slider.
        if in_view && ctx.input.wheel != 0.0 {
            let v = (ui.scroll_value(self.zoom_slider) + ctx.input.wheel * 120.0 / 1000.0)
                .clamp(0.0, 1.0);
            ui.set_scroll_value(self.zoom_slider, v);
            act(SonarAction::Zoom(ZOOM.0 + (ZOOM.1 - ZOOM.0) * v), ctx);
        }
        // Docking mode zooms in as the ports come closer (§7.9).
        match &m.docking {
            Some(d) => {
                let now = (d.target[0] - d.source[0]).hypot(d.target[1] - d.source[1]);
                if let Some(v) = docking_zoom_step(self.docking_distance, now, d.threshold) {
                    act(
                        SonarAction::Zoom(m.zoom.max(ZOOM.0 + (ZOOM.1 - ZOOM.0) * v)),
                        ctx,
                    );
                }
                self.docking_distance = self.docking_distance.min(now);
            }
            None => self.docking_distance = f32::MAX,
        }
        // Directional ring drag (§7.2).
        let inner = self.ring_inner(ui, m);
        let angle_of = |v: [f32; 2]| (-v[1]).atan2(v[0]).rem_euclid(TAU);
        let dir_angle = m.direction[1].atan2(m.direction[0]).rem_euclid(TAU);
        let on_ring = m.directional && dist >= inner && dist <= half;
        let on_button = on_ring && {
            let diff = (angle_of(d) - dir_angle + PI).rem_euclid(TAU) - PI;
            diff.abs() <= SECTOR
        };
        self.hover_button = on_button;
        if ctx.input.primary_down && on_button {
            self.dragging_ring = true;
        }
        if !ctx.input.primary_held {
            self.dragging_ring = false;
        }
        if self.dragging_ring && dist > 0.0 {
            let a = angle_of(d);
            act(SonarAction::Direction([a.cos(), a.sin()]), ctx);
        }
        // Blips age and spawn (§7.5).
        let fade_speed = 0.5 + (2.0 - 0.5) * m.distortion.clamp(0.0, 1.0);
        for b in &mut self.blips {
            b.fade -= dt * fade_speed;
            b.pos[0] += b.velocity[0] * dt;
            b.pos[1] += b.velocity[1] * dt;
        }
        // Explosions near the transducer centre (`sonar-level-content.md`
        // §7): disruption blips, and an expanding ring with EMP.
        for &(pos, a, damaging, emp) in &m.explosions {
            if !(damaging || emp > 0.0) {
                continue;
            }
            let d = (pos[0] - m.center[0]).hypot(pos[1] - m.center[1]);
            if d > m.range {
                continue;
            }
            let n = ((a / 100.0) as i32).clamp(0, 50);
            for _ in 0..n {
                let ang = self.rand() * TAU;
                let len = self.rand() * a;
                let scale = 0.5 + self.rand() * 0.5;
                self.blips.push(Blip::new(
                    [pos[0] + ang.cos() * len, pos[1] + ang.sin() * len],
                    1.0,
                    scale,
                    BlipKind::Disruption,
                ));
            }
            if emp > 0.0 {
                let count = ((n as f32 * emp) as i32).clamp(10, 50);
                for _ in 0..count {
                    let ang = self.rand() * TAU;
                    let v = [ang.cos(), ang.sin()];
                    let speed = ((4000.0 + self.rand() * 2000.0) / 1000.0).floor() * 1000.0;
                    let fade = 1.9 + self.rand() * 0.2;
                    let scale = 1.0 + self.rand() * 0.5;
                    let mut b = Blip::new(pos, fade, scale, BlipKind::LongRange);
                    b.velocity = [v[0] * speed, v[1] * speed];
                    b.rotation = Some((-v[1]).atan2(v[0]));
                    b.size = [0.5, 4.0];
                    self.blips.push(b);
                }
            }
        }
        self.blips.retain(|b| b.fade > 0.0);
        if self.last_states.len() < m.pings.len() {
            self.last_states.resize(m.pings.len(), 0.0);
        }
        // A sonar using transducers with none connected makes no blips
        // (§7.5): its signal reads 0.
        if m.signal > 0.0 {
            self.make_blips(m, radius, dt);
        }
        self.last_states.truncate(m.pings.len());
        // Signal warning (§7.4 step 9).
        if m.signal <= 0.5 {
            let (text, color) = if m.signal <= 0.0 {
                (&self.texts[0], xna("Red"))
            } else {
                (&self.texts[1], xna("Orange"))
            };
            let text = text.clone();
            ui.set_text(self.warning, &text);
            ui.set_text_color(self.warning, color);
            ui.set_visible(self.warning, true);
        } else {
            ui.set_visible(self.warning, false);
        }
        // Steering (§6.6, §7.3).
        if let Some(sv) = &m.steering {
            self.update_steering(ui, m, sv, ctx, centre, half, radius, inner);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_steering(
        &mut self,
        ui: &mut Ui,
        m: &SonarModel,
        sv: &SteeringView,
        ctx: &mut Ctx<'_>,
        centre: [f32; 2],
        half: f32,
        radius: f32,
        inner: f32,
    ) {
        let item = ctx.item;
        let k = sv.component;
        // Tip (§6.6).
        if let Some(tip) = self.tip {
            if !sv.powered {
                ui.set_text(tip, &self.texts[2]);
                ui.set_visible(tip, true);
            } else if sv.autopilot {
                let text = match &sv.destination {
                    None => self.texts[3].clone(),
                    Some((end, name)) => {
                        // Matches original behaviour: literal names without
                        // a location.
                        let name = name.as_deref().unwrap_or(match end {
                            LevelEnd::Start => "Start",
                            LevelEnd::End => "End",
                        });
                        self.texts[6].replace("[locationname]", name)
                    }
                };
                ui.set_text(tip, &text);
                ui.set_visible(tip, true);
            } else {
                ui.set_visible(tip, false);
            }
        }
        if !sv.powered {
            // Without power the warnings freeze in their last state.
            return;
        }
        // Warnings: on during 0.8 s of every second.
        let blink = self.time.rem_euclid(1.0) < 0.8;
        if let Some(w) = self.ice_warning {
            ui.set_visible(w, blink && sv.ice_spire && sv.pressure.is_none());
        }
        if let Some(w) = self.pressure_warning {
            match sv.pressure.filter(|_| blink) {
                Some(p) => {
                    let text = if p.damage_depth {
                        self.texts[4].clone()
                    } else {
                        self.texts[5].replace("[crushdepth]", &(p.crush_depth as i32).to_string())
                    };
                    ui.set_text(w, &text);
                    ui.set_visible(w, true);
                }
                None => ui.set_visible(w, false),
            }
        }
        let mouse = ctx.input.mouse;
        let view = ui.rect(self.view);
        let inside = view.contains(mouse);
        if inside {
            *ctx.disable_controls = true;
        }
        // Steer radius coupling (§7.3).
        let steer_radius = if m.directional && self.dragging_ring {
            -1.0
        } else if ctx.input.primary_down || !ctx.input.primary_held {
            inner
        } else {
            half
        };
        let off = [mouse[0] - centre[0], centre[1] - mouse[1]];
        if inside
            && ctx.input.primary_held
            && off[0].hypot(off[1]) < steer_radius
            && ui.keyboard_focus().is_none()
        {
            if sv.autopilot && sv.destination.is_none() {
                let scale = m.range / m.zoom / radius.max(1.0);
                ctx.actions.push(MachineAction::Steering(
                    item,
                    k,
                    SteeringAction::Position([
                        sv.sub_position[0] + off[0] * scale,
                        sv.sub_position[1] + off[1] * scale,
                    ]),
                ));
            } else {
                ctx.actions
                    .push(MachineAction::Steering(item, k, SteeringAction::Input(off)));
            }
        }
        // Keyboard steering (§6.6): manual mode, character controls off
        // (the mouse is over the steering area), no text focus.
        if inside && !sv.autopilot && ui.keyboard_focus().is_none() {
            let keys = ctx.input.keys;
            let d = [
                f32::from(u8::from(keys.right)) - f32::from(u8::from(keys.left)),
                f32::from(u8::from(keys.up)) - f32::from(u8::from(keys.down)),
            ];
            if let Some((delta, user)) = self.nudge.step(d, keys.run, ctx.input.dt) {
                ctx.actions.push(MachineAction::Steering(
                    item,
                    k,
                    SteeringAction::Keys(delta, user),
                ));
            }
        } else {
            self.nudge = Nudge::default();
        }
    }

    /// Draws the sonar view (§7.4) and the steering graphics (§6.6).
    #[allow(clippy::too_many_lines)]
    pub fn draw_custom(&mut self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList, m: &SonarModel) {
        if id != self.view {
            return;
        }
        let (centre, half, radius) = self.geometry(ui);
        let view_w = half * 2.0;
        let white = Color::WHITE;
        let fit = |icon: &Icon| view_w / icon.source[2].max(1.0);
        // 1. Background.
        if let Some(bg) = &m.sprites.background {
            sprite(list, bg, centre, [fit(bg); 2], 0.0, white);
        }
        let dir_angle = (-m.direction[1]).atan2(m.direction[0]);
        // 2. Directional ring.
        if m.directional {
            if let Some(b) = &m.sprites.directional_background {
                sprite(list, b, centre, [fit(b); 2], 0.0, white);
            }
            let idx = if self.dragging_ring {
                2
            } else if self.hover_button {
                1
            } else {
                0
            };
            if let (Some(b), Some(bg)) = (&m.sprites.directional_button[idx], &m.sprites.background)
            {
                let k = view_w / bg.source[2].max(1.0);
                sprite(list, b, centre, [k, k], dir_angle, white);
            }
        }
        // 3. The current ping's circle only (§7.4 step 3).
        for p in m.pings.iter().filter(|p| p.current) {
            let a = (1.0 - p.state).clamp(0.0, 1.0);
            let c = white.mul_alpha(a);
            if p.directional {
                if let Some(s) = &m.sprites.directional_ping {
                    let k = radius / s.source[2].max(1.0) * p.state;
                    let pa = (-p.direction[1]).atan2(p.direction[0]);
                    sprite(list, s, centre, [k, k], pa, c);
                }
            } else if let Some(s) = &m.sprites.ping {
                let k = 2.0 * radius / s.source[2].max(1.0) * p.state;
                sprite(list, s, centre, [k, k], 0.0, c);
            }
        }
        // 4. Signal strength.
        let s = m.signal;
        let scale = radius / m.range.max(1.0) * m.zoom;
        let to_screen = |p: [f32; 2]| {
            [
                centre[0] + (p[0] - m.center[0]) * scale,
                centre[1] - (p[1] - m.center[1]) * scale,
            ]
        };
        // 5. Blips, additively blended (§7.4 step 5): overlapping blips add
        // up towards white, which makes walls and ice spires glow.
        if let Some(blip) = &m.sprites.blip {
            list.additive(true);
            let palettes = BlipKind::palettes();
            let d = m.distortion;
            let mut killed = Vec::new();
            // The draw's random numbers are new every frame (MI §7.6: the
            // distortion mirror and the second sprite's offset), from the
            // client-only generator.
            let mut rng = self.rng;
            let mut rand = || next_rand(&mut rng);
            for (i, b) in self.blips.iter().enumerate() {
                let strength = (b.fade / 2.0 * s).clamp(0.0, 1.0);
                let mut p = to_screen(b.pos);
                // Distortion mirrors each axis when U(0.5, 2) < d.
                if 0.5 + rand() * 1.5 < d {
                    p[0] = 2.0 * centre[0] - p[0];
                }
                if 0.5 + rand() * 1.5 < d {
                    p[1] = 2.0 * centre[1] - p[1];
                }
                let dv = [p[0] - centre[0], p[1] - centre[1]];
                if dv[0].hypot(dv[1]) > radius {
                    killed.push(i);
                    continue;
                }
                let k = (strength + 3.0) * b.scale * 0.08 * m.zoom.sqrt() * (view_w / 700.0);
                let col = gradient(strength, &palettes[b.kind as usize]).mul_alpha(b.alpha);
                let rot = b.rotation.unwrap_or_else(|| dv[1].atan2(dv[0]));
                sprite(
                    list,
                    blip,
                    p,
                    [b.size[0] * k * 0.5, b.size[1] * k * 0.5],
                    rot,
                    col,
                );
                // Second sprite (MI §7.6): the full uniform scale, no
                // rotation, offset U(0, 1) px outward and U(−scale, scale) px
                // across — the soft glow that makes blips look large.
                let len = dv[0].hypot(dv[1]).max(f32::EPSILON);
                let dir = [dv[0] / len, dv[1] / len];
                let normal = [dir[1], -dir[0]];
                let along = rand();
                let across = (rand() * 2.0 - 1.0) * k;
                let jp = [
                    p[0] + dir[0] * along + normal[0] * across,
                    p[1] + dir[1] * along + normal[1] * across,
                ];
                sprite(list, blip, jp, [k, k], 0.0, col.mul_alpha(0.5));
            }
            self.rng = rng;
            list.additive(false);
            // Blips outside the display are killed.
            for i in killed.into_iter().rev() {
                self.blips.swap_remove(i);
            }
        }
        // 6. The docking indicator and the docking ports (§7.7), then the
        // connected subs' hull outlines (clipped to the display).
        if let Some(d) = &m.docking {
            let lines = docking_lines(d, m.center, scale, radius, m.zoom, self.time);
            for l in lines {
                let at = |p: [f32; 2]| [centre[0] + p[0], centre[1] + p[1]];
                if let Some((a, b)) = clip_to_circle(at(l.a), at(l.b), centre, radius) {
                    let c = match l.kind {
                        DockingLineKind::Guide => times(Color::WHITE, 0.2),
                        DockingLineKind::Ready => xna("Green"),
                        DockingLineKind::Indicator => times(xna("Green"), 0.8),
                    };
                    // Matches original behaviour: with the line sprite every
                    // width is the sprite's.
                    super::widgets::line(list, m.sprites.line.as_ref(), a, b, 4.0, c);
                }
            }
        }
        for p in &m.ports {
            let Some(strip) = port_strip(p, m.center, scale, radius, m.zoom) else {
                continue;
            };
            let at = |p: [f32; 2]| [centre[0] + p[0], centre[1] + p[1]];
            let ([a, b], [c, d]) = (strip.back.map(at), strip.front.map(at));
            let (wide, thin) = ((m.zoom * 5.0).trunc(), (m.zoom * 2.5).trunc());
            super::widgets::line(list, None, a, b, wide, times(Color::BLACK, s * 0.5));
            super::widgets::line(list, None, c, d, thin, times(xna("Green"), s));
        }
        let outline = times(xna("LightBlue"), s * 0.5);
        for poly in &m.outlines {
            for i in 0..poly.len() {
                let a = to_screen(poly[i]);
                let b = to_screen(poly[(i + 1) % poly.len()]);
                if let Some((a, b)) = clip_to_circle(a, b, centre, radius) {
                    super::widgets::line(list, m.sprites.line.as_ref(), a, b, 4.0, outline);
                }
            }
        }
        // 7. Directional sector lines.
        if m.directional && m.active {
            let c = times(xna("LightCyan"), 0.2);
            for sgn in [-1.0f32, 1.0] {
                let a = dir_angle + sgn * SECTOR;
                let end = [centre[0] + a.cos() * radius, centre[1] + a.sin() * radius];
                super::widgets::line(list, m.sprites.line.as_ref(), centre, end, 3.0, c);
            }
        }
        // 8. Overlay.
        if let Some(o) = &m.sprites.overlay {
            sprite(list, o, centre, [fit(o); 2], 0.0, white);
        }
        // 10. Markers (§7.8), only with a usable signal.
        if s > 0.5 {
            for marker in &m.markers {
                // Jamming hides the scanner's finds behind it.
                let to = [
                    marker.position[0] - m.center[0],
                    marker.position[1] - m.center[1],
                ];
                let d = to[0].hypot(to[1]).max(f32::EPSILON);
                if marker.label_on_hover && self.jammed.blanks([to[0] / d, to[1] / d]) {
                    continue;
                }
                self.draw_marker(ui, list, m, marker, centre, radius);
            }
        }
        // Steering graphics (§6.6), above the sonar picture.
        if let Some(sv) = &m.steering
            && sv.powered
        {
            self.draw_steering(ui, list, m, sv, centre, radius);
        }
    }

    /// One marker (§7.8): the icon, and beside it the name and distance.
    fn draw_marker(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        m: &SonarModel,
        marker: &SonarMarker,
        centre: [f32; 2],
        radius: f32,
    ) {
        let place = marker_place(m, marker, centre, radius, self.mouse);
        let at = place.position;
        match &marker.icon {
            Some(i) => sprite(list, i, at, [1.0; 2], 0.0, Color::WHITE),
            None => {
                let red = named(ui, "Red", xna("Red"));
                let r = Rect::new(at[0] as i32 - 3, at[1] as i32 - 3, 6, 6);
                crate::paint::outline(list, r, red, 2);
            }
        }
        let Some(font) = ui.font("SmallFont").filter(|_| place.alpha > 0.0) else {
            return;
        };
        let renderer = ui.text_renderer();
        let name = renderer
            .wrap(&font, &marker.label, MARKER_WRAP)
            .unwrap_or_else(|_| marker.label.clone());
        let meters =
            self.texts[7].replace("[meters]", &((place.distance / 100.0) as i32).to_string());
        let text = format!("{name}\n{meters}");
        let (w, h) = renderer.measure(&font, &text).unwrap_or((0.0, 0.0));
        let left = marker_label_left(at[0], w, ui.rect(self.view).x as f32);
        let strength = (1.5 - place.distance / 50_000.0).clamp(0.5, 1.0);
        list.rect(
            [left - 2.0, at[1] - 2.0, w + 4.0, h + 4.0],
            times(Color::BLACK, strength * 0.8 * place.alpha).to_f32(),
        );
        list.cmds.push(crate::draw::DrawCmd::Text {
            font,
            text,
            origin: [left, at[1]],
            color: times(xna("LightBlue"), strength * place.alpha).to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
            colors: None,
        });
    }

    fn draw_steering(
        &self,
        ui: &Ui,
        list: &mut UiDrawList,
        m: &SonarModel,
        sv: &SteeringView,
        origin: [f32; 2],
        radius: f32,
    ) {
        let [indicator, maintain, maintain_origin] = &sv.sprites;
        let draw_arrow =
            |list: &mut UiDrawList, v: [f32; 2], len_px: f32, y_scale: f32, c: Color| {
                let d = to_disc([v[0] / 100.0, v[1] / 100.0]);
                let p = [origin[0] + d[0] * len_px, origin[1] - d[1] * len_px];
                let dv = [p[0] - origin[0], p[1] - origin[1]];
                let len = dv[0].hypot(dv[1]);
                match indicator {
                    Some(s) if len > 0.0 => {
                        let rot = dv[1].atan2(dv[0]);
                        sprite(
                            list,
                            s,
                            origin,
                            [len / s.source[2].max(1.0), y_scale],
                            rot,
                            c,
                        );
                    }
                    _ => super::widgets::line(list, None, origin, p, 2.0, c),
                }
                p
            };
        // Target velocity, gray, 90 px.
        draw_arrow(list, sv.target_velocity, 90.0, 0.7, xna("Gray"));
        if !sv.autopilot {
            let p = draw_arrow(list, sv.input, 100.0, 1.0, Color::WHITE);
            let view = ui.rect(self.view);
            let inset = Rect::new(view.x + 20, view.y + 20, view.w - 40, view.h - 40);
            if inset.contains(self.mouse) {
                let red = named(ui, "Red", xna("Red"));
                crate::paint::outline(
                    list,
                    Rect::new(p[0] as i32 - 4, p[1] as i32 - 4, 8, 8),
                    red,
                    2,
                );
            }
        } else if let Some(pos) = sv.maintain {
            let scale = radius / m.range.max(1.0) * m.zoom;
            let mut off = [
                (pos[0] - sv.sub_position[0]) * scale,
                -(pos[1] - sv.sub_position[1]) * scale,
            ];
            let max = (ui.rect(self.view).w - 40) as f32 / 2.0;
            let l = off[0].hypot(off[1]);
            if l > max && l > 0.0 {
                off = [off[0] / l * max, off[1] / l * max];
            }
            let orange = named(ui, "Orange", xna("Orange"));
            let pulse = 0.5 + ((5.0 * self.time).sin() as f32 + 1.0) / 4.0;
            if let Some(s) = maintain {
                sprite(
                    list,
                    s,
                    [origin[0] + off[0], origin[1] + off[1]],
                    [0.5 * m.zoom; 2],
                    0.0,
                    orange.mul_alpha(pulse),
                );
            }
            if let Some(s) = maintain_origin {
                sprite(list, s, origin, [0.5 * m.zoom; 2], 0.0, orange);
            }
        }
    }
}

/// "Colour × f": alpha only.
fn times(c: Color, f: f32) -> Color {
    c.mul_alpha(f.clamp(0.0, 1.0))
}

/// Clips a segment to a circle; `None` when it lies outside.
fn clip_to_circle(a: [f32; 2], b: [f32; 2], c: [f32; 2], r: f32) -> Option<([f32; 2], [f32; 2])> {
    let inside = |p: [f32; 2]| (p[0] - c[0]).hypot(p[1] - c[1]) <= r;
    let (ia, ib) = (inside(a), inside(b));
    if ia && ib {
        return Some((a, b));
    }
    let d = [b[0] - a[0], b[1] - a[1]];
    let f = [a[0] - c[0], a[1] - c[1]];
    let qa = d[0] * d[0] + d[1] * d[1];
    if qa <= 0.0 {
        return None;
    }
    let qb = 2.0 * (f[0] * d[0] + f[1] * d[1]);
    let qc = f[0] * f[0] + f[1] * f[1] - r * r;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < 0.0 {
        return None;
    }
    let sq = disc.sqrt();
    let t1 = ((-qb - sq) / (2.0 * qa)).clamp(0.0, 1.0);
    let t2 = ((-qb + sq) / (2.0 * qa)).clamp(0.0, 1.0);
    if t2 <= t1 {
        return None;
    }
    let at = |t: f32| [a[0] + d[0] * t, a[1] + d[1] * t];
    Some((at(t1), at(t2)))
}

/// The two lines of a docking port relative to the display's centre (px,
/// y down).
#[derive(Debug, Clone, Copy, PartialEq)]
struct PortStrip {
    /// The dark backing, longer by the zoom at both ends.
    back: [[f32; 2]; 2],
    /// The green strip.
    front: [[f32; 2]; 2],
}

/// The strip of a port (§7.7): across its docking direction, one port size
/// to each side; `None` when the port lies outside the display.
fn port_strip(
    p: &SonarPortView,
    center: [f32; 2],
    scale: f32,
    radius: f32,
    zoom: f32,
) -> Option<PortStrip> {
    let at = [
        (p.position[0] - center[0]) * scale,
        -(p.position[1] - center[1]) * scale,
    ];
    if at[0].hypot(at[1]) > radius {
        return None;
    }
    let ends = |half: f32| {
        let d = if p.horizontal {
            [0.0, half]
        } else {
            [half, 0.0]
        };
        [[at[0] - d[0], at[1] - d[1]], [at[0] + d[0], at[1] + d[1]]]
    };
    let half = p.size[usize::from(p.horizontal)] * scale;
    Some(PortStrip {
        back: ends(half + zoom),
        front: ends(half),
    })
}

/// Which colour a line of the docking indicator has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DockingLineKind {
    /// Faint white.
    Guide,
    /// The centre line when ready.
    Ready,
    /// The approach sector or the ready cross.
    Indicator,
}

/// A line of the docking indicator relative to the display's centre.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DockingLine {
    a: [f32; 2],
    b: [f32; 2],
    kind: DockingLineKind,
}

/// The docking indicator (§7.7), not clipped; `time` in seconds.
fn docking_lines(
    d: &DockingView,
    center: [f32; 2],
    scale: f32,
    radius: f32,
    zoom: f32,
    time: f64,
) -> Vec<DockingLine> {
    use DockingLineKind::{Guide, Indicator, Ready};
    let place = |p: [f32; 2]| [(p[0] - center[0]) * scale, -(p[1] - center[1]) * scale];
    let (source, target) = (place(d.source), place(d.target));
    let away = [source[0] - target[0], source[1] - target[1]];
    let length = away[0].hypot(away[1]);
    let mut out = Vec::new();
    if length <= 0.0 {
        return out;
    }
    let dir = [away[0] / length, away[1] / length];
    let gap = [d.target[0] - d.source[0], d.target[1] - d.source[1]];
    let ready = gap[0].abs() < d.tolerance[0] && gap[1].abs() < d.tolerance[1];
    let near = (gap[0].hypot(gap[1]) / d.threshold.max(1.0)).clamp(0.0, 1.0);
    let sector = (10.0 + 35.0 * near).to_radians();
    let middle = sector.cos() * radius;
    // From the target, turned by `angle` from the centre line.
    let ray = |angle: f32, len: f32| {
        let (sin, cos) = angle.sin_cos();
        [
            target[0] + (dir[0] * cos - dir[1] * sin) * len,
            target[1] + (dir[0] * sin + dir[1] * cos) * len,
        ]
    };
    let mut push = |a, b, kind| out.push(DockingLine { a, b, kind });
    push(target, ray(0.0, middle), if ready { Ready } else { Guide });
    push(target, ray(sector, radius), Guide);
    push(target, ray(-sector, radius), Guide);
    let across = [-dir[1] * 3.0, dir[0] * 3.0];
    let step = 0.1 * zoom.max(1.0);
    for i in 0..10 {
        let z = i as f32 * step;
        if z >= 1.0 {
            break;
        }
        let p = ray(0.0, middle * z);
        push(
            [p[0] + across[0], p[1] + across[1]],
            [p[0] - across[0], p[1] - across[1]],
            Guide,
        );
    }
    if ready {
        let half = (time * 5.0).sin() as f32 * radius * 0.75;
        let mid = [(source[0] + target[0]) / 2.0, (source[1] + target[1]) / 2.0];
        push([mid[0], mid[1] + half], [mid[0], mid[1] - half], Indicator);
        push([mid[0] + half, mid[1]], [mid[0] - half, mid[1]], Indicator);
    } else {
        let inner = sector * 0.75;
        let len = middle / inner.cos();
        push(target, ray(inner, len), Indicator);
        push(target, ray(-inner, len), Indicator);
    }
    out
}

/// The zoom slider position docking mode asks for when the ports' distance
/// falls from `before` to `now` (§7.9).
fn docking_zoom_step(before: f32, now: f32, threshold: f32) -> Option<f32> {
    [(1.0, 0.25), (0.75, 0.5), (0.5, 0.25)]
        .into_iter()
        .find(|(k, _)| before > threshold * k && now <= threshold * k)
        .map(|(_, slider)| slider)
}

/// Widest line of a marker's name (px).
const MARKER_WRAP: f32 = 150.0;

/// Where a marker is drawn, how visible its label is and the distance it
/// shows (px).
#[derive(Debug, Clone, Copy, PartialEq)]
struct MarkerPlace {
    position: [f32; 2],
    alpha: f32,
    distance: f32,
}

/// How near (px) the mouse must be for a label that shows on hover (§7.8).
const LABEL_HOVER: f32 = 5.0;

/// The place of a marker (§7.8): inside the display at its scaled offset,
/// farther ones on the rim; whole pixels. Labels inside fade out towards
/// the centre unless the mouse is near.
fn marker_place(
    m: &SonarModel,
    marker: &SonarMarker,
    centre: [f32; 2],
    radius: f32,
    mouse: [f32; 2],
) -> MarkerPlace {
    let d = [
        marker.position[0] - m.center[0],
        marker.position[1] - m.center[1],
    ];
    let linear = d[0].hypot(d[1]);
    let scale = radius / m.range.max(1.0) * m.zoom;
    let shown = linear * scale;
    let radius = if marker.inner_rim {
        radius * 0.95
    } else {
        radius
    };
    let k = if shown > radius { radius / shown } else { 1.0 } * scale;
    let position = [
        (centre[0] + d[0] * k).trunc(),
        (centre[1] - d[1] * k).trunc(),
    ];
    let mut alpha = 1.0;
    if shown < radius {
        alpha = (shown / radius - 0.4).max(0.0);
        let near = (mouse[0] - position[0]).hypot(mouse[1] - position[1]);
        if near < 150.0 {
            alpha += (150.0 - near) / 150.0;
        }
    }
    if marker.label_on_hover
        && (mouse[0] - position[0]).hypot(mouse[1] - position[1]) >= LABEL_HOVER
    {
        alpha = 0.0;
    }
    MarkerPlace {
        position,
        alpha: alpha.min(1.0),
        distance: marker.path_distance.map_or(linear, |p| p.max(linear)),
    }
}

/// The left edge of a marker's label of width `w` for a marker at `x` in a
/// frame starting at `frame_left`. Matches original behaviour: the label
/// goes to the marker's left whenever it stays on the screen, because the
/// test compares with the frame's **left** edge.
fn marker_label_left(x: f32, w: f32, frame_left: f32) -> f32 {
    if x + w + 10.0 > frame_left && x - w > 0.0 {
        x - w
    } else {
        x + 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §7.7: the strip lies across the docking direction: upright for a
    /// port that docks sideways, flat for a hatch at the top or bottom.
    #[test]
    fn docking_port_strips() {
        let port = |horizontal| SonarPortView {
            position: [1000.0, 500.0],
            size: [100.0, 300.0],
            horizontal,
        };
        let s = port_strip(&port(true), [0.0; 2], 0.1, 300.0, 2.0).expect("shown");
        assert_eq!(s.front, [[100.0, -80.0], [100.0, -20.0]]);
        assert_eq!(s.back, [[100.0, -82.0], [100.0, -18.0]]);
        let s = port_strip(&port(false), [0.0; 2], 0.1, 300.0, 1.0).expect("shown");
        assert_eq!(s.front, [[90.0, -50.0], [110.0, -50.0]]);
        assert_eq!(s.back, [[89.0, -50.0], [111.0, -50.0]]);
        // Outside the display.
        assert!(port_strip(&port(true), [0.0; 2], 0.1, 100.0, 1.0).is_none());
    }

    /// §7.7: the approach sector narrows with the distance; within the
    /// tolerance the cross replaces it.
    #[test]
    fn docking_indicator_lines() {
        use DockingLineKind::{Guide, Indicator, Ready};
        let mut d = DockingView {
            source: [0.0, -1000.0],
            target: [0.0, 0.0],
            tolerance: [50.0, 50.0],
            threshold: 1000.0,
        };
        let count = |l: &[DockingLine], k| l.iter().filter(|x| x.kind == k).count();
        let l = docking_lines(&d, [0.0; 2], 0.1, 200.0, 1.0, 0.0);
        // Centre, two edges, ten ticks; two sector lines.
        assert_eq!((count(&l, Guide), count(&l, Indicator)), (13, 2));
        // The own port is below (y down on the screen); 45° at the threshold.
        let middle = 45f32.to_radians().cos() * 200.0;
        assert!((l[0].b[1] - middle).abs() < 1e-3 && l[0].b[0].abs() < 1e-3);
        assert!((l[1].b[0].abs() - middle).abs() < 1e-3);
        // Closer: narrower.
        d.source = [0.0, -100.0];
        let l = docking_lines(&d, [0.0; 2], 0.1, 200.0, 2.0, 0.0);
        let angle = 13.5f32.to_radians();
        assert!((l[1].b[0].abs() - angle.sin() * 200.0).abs() < 1e-2);
        assert_eq!(count(&l, Guide), 3 + 5, "ticks every 0.1 × zoom");
        // Ready: the green centre line and the pulsing cross.
        d.source = [10.0, -40.0];
        let t = std::f64::consts::FRAC_PI_2 / 5.0;
        let l = docking_lines(&d, [0.0; 2], 0.1, 200.0, 1.0, t);
        assert_eq!(l[0].kind, Ready);
        let cross: Vec<_> = l.iter().filter(|x| x.kind == Indicator).collect();
        assert_eq!(cross.len(), 2);
        assert!((cross[0].a[1] - cross[0].b[1] - 300.0).abs() < 1e-3);
        // Ports at the same place: nothing (no direction).
        d.source = d.target;
        assert!(docking_lines(&d, [0.0; 2], 0.1, 200.0, 1.0, 0.0).is_empty());
    }

    #[test]
    fn docking_zoom_steps() {
        let step = |a, b| docking_zoom_step(a, b, 1000.0);
        assert_eq!(step(f32::MAX, 990.0), Some(0.25));
        assert_eq!(step(990.0, 800.0), None);
        assert_eq!(step(800.0, 750.0), Some(0.5));
        assert_eq!(step(750.0, 400.0), Some(0.25));
        assert_eq!(step(400.0, 300.0), None);
    }

    /// §7.8: positions on the display and on the rim, the label's alpha,
    /// distance and side.
    #[test]
    fn markers_are_placed_and_faded() {
        let m = SonarModel {
            range: 10_000.0,
            zoom: 1.0,
            ..SonarModel::default()
        };
        let marker = |p: [f32; 2], path| SonarMarker {
            position: p,
            path_distance: path,
            ..SonarMarker::default()
        };
        let far = [9999.0; 2];
        // Radius 300 px for 10 000 px of world.
        let p = marker_place(&m, &marker([5000.0, 0.0], None), [400.0; 2], 300.0, far);
        assert_eq!(p.position, [550.0, 400.0]);
        assert!((p.alpha - 0.1).abs() < 1e-5 && p.distance == 5000.0);
        // The mouse on it shows the label fully.
        let p = marker_place(
            &m,
            &marker([5000.0, 0.0], None),
            [400.0; 2],
            300.0,
            [550.0, 400.0],
        );
        assert_eq!(p.alpha, 1.0);
        // Beyond the range: on the rim (up = smaller y), path distance.
        let p = marker_place(
            &m,
            &marker([0.0, 40_000.0], Some(60_000.0)),
            [400.0; 2],
            300.0,
            far,
        );
        assert_eq!(p.position, [400.0, 100.0]);
        assert_eq!((p.alpha, p.distance), (1.0, 60_000.0));
        // A path distance is never shorter than the straight line.
        let p = marker_place(
            &m,
            &marker([0.0, 40_000.0], Some(10.0)),
            [400.0; 2],
            300.0,
            far,
        );
        assert_eq!(p.distance, 40_000.0);
        // The label: left of the marker, or right when it would leave the
        // screen.
        assert_eq!(marker_label_left(500.0, 100.0, 300.0), 400.0);
        assert_eq!(marker_label_left(80.0, 100.0, 0.0), 90.0);
    }

    /// §6.6 worked example (60 Hz, f32, S starts at 0, holding Right).
    #[test]
    fn keyboard_nudge_worked_example() {
        let dt = (1.0f64 / 60.0) as f32;
        let run = |updates: usize, release_after: Option<usize>| {
            let mut n = Nudge::default();
            let mut s = 0.0f32;
            let mut trace = Vec::new();
            for u in 1..=updates {
                let held = release_after.is_none_or(|r| u <= r);
                let d = if held { [1.0, 0.0] } else { [0.0, 0.0] };
                if let Some((delta, _)) = n.step(d, false, dt) {
                    s = (s + delta[0]).clamp(-100.0, 100.0);
                }
                trace.push(s);
            }
            (trace, n)
        };
        let (t, _) = run(59, None);
        assert_eq!(t[1], 0.0, "updates 1–2 apply nothing");
        assert!((t[2] - 0.1).abs() < 1e-3, "update 3: {}", t[2]);
        assert!((t[11] - 4.85).abs() < 0.01, "update 12: {}", t[11]);
        assert_eq!(t[58], 100.0, "update 59");
        assert!(t[57] < 100.0, "update 58: {}", t[57]);
        // Released after 30 updates: S rolls on to 57.7.
        let (t, _) = run(400, Some(30));
        assert!((t[29] - 35.7).abs() < 0.1, "update 30: {}", t[29]);
        assert!((t[399] - 57.7).abs() < 0.1, "coasted to {}", t[399]);
        // A 2-update tap stores k = 0.05 (never applied).
        let (t, n) = run(10, Some(2));
        assert_eq!(t[9], 0.0);
        assert!((n.k[0] - 0.05).abs() < 1e-4, "{:?}", n.k);
    }

    #[test]
    fn squircular_disc_mapping() {
        assert_eq!(to_disc([1.0, 0.0]), [1.0, 0.0]);
        let d = to_disc([1.0, 1.0]);
        // (1, 1) → length 1 on the disc.
        assert!((d[0].hypot(d[1]) - 1.0).abs() < 1e-6);
        assert_eq!(to_disc([0.0, 0.0]), [0.0, 0.0]);
    }

    #[test]
    fn segments_clip_to_the_display() {
        let c = [0.0, 0.0];
        assert!(clip_to_circle([20.0, 0.0], [30.0, 0.0], c, 10.0).is_none());
        let (a, b) = clip_to_circle([-20.0, 0.0], [20.0, 0.0], c, 10.0).expect("cut");
        assert!((a[0] + 10.0).abs() < 1e-4 && (b[0] - 10.0).abs() < 1e-4);
    }
}
