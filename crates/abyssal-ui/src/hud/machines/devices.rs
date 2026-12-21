// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The small device interfaces: pump (§3), engine (§4), batteries and
//! supercapacitors (§9) and junction boxes / relays (§10) of
//! `docs/specs/machine-interfaces.md`.

use super::frame::{item_frame_margin, item_frame_offset, label_value, normalize};
use super::widgets::{gradient, indicator, light, named, text_setup, xna};
use super::{BatteryModel, Ctx, EngineModel, MachineAction, PumpModel, TransferModel, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::HudTexts;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

fn rel(w: f32, h: f32, a: Anchor) -> Layout {
    Layout::rel(w, h).anchor(a)
}

fn plain(ui: &mut Ui, parent: NodeId, l: Layout) -> NodeId {
    let id = ui.frame(Some(parent), l, StyleRef::None);
    ui.set_focusable(id, false);
    id
}

fn label(ui: &mut Ui, parent: NodeId, l: Layout, s: &str, align: Alignment) -> NodeId {
    let id = ui.text(Some(parent), l, s, align, StyleRef::Named("GUITextBlock"));
    text_setup(ui, id, "SubHeadingFont", false, false, false);
    id
}

/// The power button block shared by the pump (§3.2).
fn power_block(ui: &mut Ui, parent: NodeId, texts: &dyn HudTexts) -> (NodeId, NodeId) {
    let area = plain(ui, parent, rel(0.3, 1.0, Anchor::CenterLeft));
    let frame = ui.frame(
        Some(area),
        rel(0.9, 0.8, Anchor::Center),
        StyleRef::Named("PowerButtonFrame"),
    );
    let button = ui.button(
        Some(frame),
        rel(0.8, 0.75, Anchor::TopCenter).rel_offset(0.0, 0.1),
        "",
        Alignment::CENTER,
        StyleRef::Named("PowerButton"),
    );
    let light_area = plain(ui, area, rel(0.87, 0.2, Anchor::TopRight));
    let light = indicator(
        ui,
        light_area,
        rel(1.0, 1.0, Anchor::Center),
        &text(texts, "PowerLabel"),
        "IndicatorLightPower",
    );
    ui.set_focusable(light, false);
    text_setup(ui, light, "SubHeadingFont", false, true, false);
    (button, light)
}

/// The pump interface (§3).
#[derive(Debug, Clone)]
pub struct PumpUi {
    button: NodeId,
    power_light: NodeId,
    auto_light: NodeId,
    speed_text: NodeId,
    slider: NodeId,
    speed_label: String,
    flicker: f32,
    flicker_on: bool,
}

impl PumpUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        match id {
            "pumpspeedslider" => Some(self.slider),
            "powerbutton" => Some(self.button),
            _ => None,
        }
    }

    /// Builds the contents (§3.2).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &PumpModel, texts: &dyn HudTexts) -> Self {
        let padded = plain(
            ui,
            frame,
            rel(0.85, 0.65, Anchor::Center).rel_offset(0.0, 0.04),
        );
        let (button, power_light) = power_block(ui, padded, texts);
        let right = plain(ui, padded, rel(0.65, 1.0, Anchor::CenterRight));
        let auto_text = texts
            .text("PumpAutoControl")
            .unwrap_or_else(|| text(texts, "ReactorAutoControl"));
        let auto_light = indicator(
            ui,
            right,
            rel(1.0, 0.25, Anchor::TopLeft),
            &auto_text,
            "IndicatorLightYellow",
        );
        ui.set_enabled(auto_light, false);
        ui.set_tooltip(auto_light, Some(text(texts, "AutoControlTip")));
        text_setup(ui, auto_light, "SubHeadingFont", false, true, false);
        let slider_area = plain(ui, right, rel(1.0, 0.65, Anchor::BottomLeft));
        let speed_text = label(
            ui,
            slider_area,
            rel(1.0, 0.3, Anchor::TopLeft),
            "",
            Alignment::CENTER_LEFT,
        );
        ui.set_auto_scale(speed_text, true, false);
        let slider = ui.scroll_bar(
            Some(slider_area),
            rel(1.0, 0.35, Anchor::Center),
            StyleRef::Named("DeviceSlider"),
            true,
            0.1,
            0.05,
        );
        let labels = plain(ui, slider_area, rel(1.0, 0.25, Anchor::BottomCenter));
        let out = label(
            ui,
            labels,
            rel(0.5, 1.0, Anchor::CenterLeft),
            &text(texts, "PumpOut"),
            Alignment::CENTER_LEFT,
        );
        let inn = label(
            ui,
            labels,
            rel(0.5, 1.0, Anchor::CenterRight),
            &text(texts, "PumpIn"),
            Alignment::CENTER_RIGHT,
        );
        ui.recompute();
        normalize(ui, &[out, inn]);
        ui.set_scroll_value(slider, (m.flow + 100.0) / 200.0);
        Self {
            button,
            power_light,
            auto_light,
            speed_text,
            slider,
            speed_label: text(texts, "PumpSpeed"),
            flicker: 0.0,
            flicker_on: false,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.button, self.slider]
    }

    /// One frame (§3.3).
    pub fn update(&mut self, ui: &mut Ui, m: &PumpModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        for ev in events {
            match *ev {
                UiEvent::Moved(id, v) if id == self.slider => {
                    if let Some(flow) = pump_slider_value(v, m.flow) {
                        ctx.actions.push(MachineAction::PumpFlow(ctx.item, flow));
                    }
                }
                UiEvent::Clicked(id) if id == self.button => {
                    ctx.actions.push(MachineAction::PumpToggle(ctx.item));
                }
                _ => {}
            }
        }
        light(ui, self.auto_light, m.auto_controlled);
        ui.set_enabled(self.button, !m.active_locked);
        ui.set_enabled(self.slider, !m.speed_locked && m.active);
        let lit = if m.powered {
            self.flicker = 0.0;
            m.active
        } else if m.active {
            self.flicker += ctx.input.dt;
            if self.flicker > 1.0 {
                self.flicker = 0.0;
                self.flicker_on = !self.flicker_on;
            }
            self.flicker_on
        } else {
            false
        };
        light(ui, self.power_light, lit);
        if !ctx.input.primary_held {
            let pos = (m.flow + 100.0) / 200.0;
            if (ui.scroll_value(self.slider) - pos).abs() > 0.01 {
                ui.set_scroll_value(self.slider, pos);
            }
        }
        let value = format!("{} %", m.flow.round() as i32);
        ui.set_text(
            self.speed_text,
            &label_value(&self.speed_label, &value, ctx.language),
        );
    }
}

/// The pump slider rule (§3.3): the flow for a slider position, `None`
/// when it is within 0.1 of the current flow.
pub fn pump_slider_value(position: f32, flow: f32) -> Option<f32> {
    let v = position * 200.0 - 100.0;
    ((v - flow).abs() >= 0.1).then_some(v)
}

/// The engine interface (§4).
#[derive(Debug, Clone)]
pub struct EngineUi {
    powered: NodeId,
    auto_light: NodeId,
    force_text: NodeId,
    slider: NodeId,
    force_label: String,
    percentage: String,
}

impl EngineUi {
    /// Builds the contents (§4.2).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &EngineModel, texts: &dyn HudTexts) -> Self {
        let padded = plain(
            ui,
            frame,
            rel(0.85, 0.65, Anchor::Center).rel_offset(0.0, 0.04),
        );
        let lights = plain(ui, padded, rel(1.0, 0.38, Anchor::TopLeft));
        let powered = indicator(
            ui,
            lights,
            Layout::rel(0.45, 0.8)
                .anchor(Anchor::Center)
                .pivot(Anchor::CenterRight)
                .rel_offset(-0.05, 0.0),
            &text(texts, "EnginePowered"),
            "IndicatorLightGreen",
        );
        ui.set_focusable(powered, false);
        let auto_text = texts
            .text("PumpAutoControl")
            .unwrap_or_else(|| text(texts, "ReactorAutoControl"));
        let auto_light = indicator(
            ui,
            lights,
            Layout::rel(0.45, 0.8)
                .anchor(Anchor::Center)
                .pivot(Anchor::CenterLeft)
                .rel_offset(0.05, 0.0),
            &auto_text,
            "IndicatorLightYellow",
        );
        ui.set_enabled(auto_light, false);
        ui.set_tooltip(auto_light, Some(text(texts, "AutoControlTip")));
        for l in [powered, auto_light] {
            text_setup(ui, l, "SubHeadingFont", true, false, false);
        }
        let slider_area = plain(ui, padded, rel(1.0, 0.6, Anchor::BottomLeft));
        let force_text = label(
            ui,
            slider_area,
            rel(1.0, 0.3, Anchor::TopCenter),
            "",
            Alignment::CENTER,
        );
        ui.set_auto_scale(force_text, true, false);
        let slider = ui.scroll_bar(
            Some(slider_area),
            rel(0.95, 0.45, Anchor::Center),
            StyleRef::Named("DeviceSlider"),
            true,
            0.1,
            0.05,
        );
        let labels = plain(ui, slider_area, rel(1.0, 0.25, Anchor::BottomCenter));
        let back = if m.min_thrust < 0.0 {
            "EngineBackwards"
        } else {
            "EngineOff"
        };
        let b = label(
            ui,
            labels,
            rel(0.4, 1.0, Anchor::CenterLeft),
            &text(texts, back),
            Alignment::CENTER_LEFT,
        );
        let f = label(
            ui,
            labels,
            rel(0.4, 1.0, Anchor::CenterRight),
            &text(texts, "EngineForwards"),
            Alignment::CENTER_RIGHT,
        );
        ui.recompute();
        normalize(ui, &[b, f]);
        normalize(ui, &[powered, auto_light]);
        ui.set_scroll_value(slider, engine_position(m.target_force, m.min_thrust));
        Self {
            powered,
            auto_light,
            force_text,
            slider,
            force_label: text(texts, "EngineForce"),
            percentage: texts
                .text("percentageformat")
                .unwrap_or_else(|| "[value]%".to_owned()),
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.slider]
    }

    /// One frame (§4.3).
    pub fn update(&mut self, ui: &mut Ui, m: &EngineModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        for ev in events {
            if let UiEvent::Moved(id, v) = *ev
                && id == self.slider
            {
                let value = m.min_thrust + (100.0 - m.min_thrust) * v;
                if (value - m.target_force).abs() >= 0.01 {
                    ctx.actions
                        .push(MachineAction::EngineForce(ctx.item, value));
                }
            }
        }
        light(ui, self.powered, m.powered);
        light(ui, self.auto_light, m.locked);
        ui.set_enabled(self.slider, !m.locked);
        if !ctx.input.primary_held {
            let pos = engine_position(m.target_force, m.min_thrust);
            if (ui.scroll_value(self.slider) - pos).abs() * (100.0 - m.min_thrust) > 0.01 {
                ui.set_scroll_value(self.slider, pos);
            }
        }
        let value = self
            .percentage
            .replace("[value]", &(m.target_force.round() as i32).to_string());
        ui.set_text(self.force_text, &format!("{}: {value}", self.force_label));
    }
}

/// Normalised slider position of an engine force.
fn engine_position(force: f32, min: f32) -> f32 {
    ((force - min) / (100.0 - min)).clamp(0.0, 1.0)
}

/// A digital display (§2.8): (group, value text).
fn digital_display(
    ui: &mut Ui,
    parent: NodeId,
    l: Layout,
    left: &str,
    unit: &str,
    tooltip: &str,
) -> (NodeId, NodeId, NodeId, NodeId) {
    let g = ui.group(Some(parent), l, true, Anchor::CenterLeft);
    ui.set_group(g, 5, 0.0, true);
    ui.set_focusable(g, true);
    ui.set_tooltip(g, Some(tooltip.to_owned()));
    let left_id = ui.text(
        Some(g),
        Layout::rel(0.4, 1.0),
        left,
        Alignment::CENTER_RIGHT,
        StyleRef::Named("GUITextBlock"),
    );
    ui.set_text_options(left_id, Some("LargeFont"), false, None);
    ui.set_text_color(left_id, named(ui, "TextColorBright", Color::WHITE));
    let bg = ui.frame(
        Some(g),
        Layout::rel(0.55, 0.8),
        StyleRef::Named("DigitalFrameDark"),
    );
    let value = ui.text(
        Some(bg),
        Layout::rel(0.9, 0.95).anchor(Anchor::Center),
        "8888",
        Alignment::CENTER_RIGHT,
        StyleRef::Named("GUITextBlock"),
    );
    ui.set_text_options(value, Some("DigitalFont"), false, None);
    ui.set_text_color(value, named(ui, "TextColorDark", Color::rgba(0, 0, 0, 230)));
    let unit_id = ui.text(
        Some(g),
        Layout::rel(0.0, 1.0),
        unit,
        Alignment::CENTER_RIGHT,
        StyleRef::Named("GUITextBlock"),
    );
    ui.set_text_options(unit_id, Some("Font"), false, None);
    ui.set_text_padding(unit_id, [0.0; 4]);
    ui.set_text_color(
        unit_id,
        named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255)),
    );
    let w = ui.text_width(unit_id).ceil() as i32;
    ui.set_limits(unit_id, [w, 0], [i32::MAX, i32::MAX]);
    for c in [left_id, bg, value, unit_id] {
        ui.set_focusable(c, false);
    }
    (g, left_id, value, unit_id)
}

/// The junction box / relay interface (§10).
#[derive(Debug, Clone)]
pub struct TransferUi {
    powered: NodeId,
    high: NodeId,
    low: NodeId,
    power_value: NodeId,
    load_value: NodeId,
}

impl TransferUi {
    /// Builds the contents (§10.2).
    pub fn build(ui: &mut Ui, frame: NodeId, _m: &TransferModel, texts: &dyn HudTexts) -> Self {
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let fr = ui.rect(frame);
        let content = plain(
            ui,
            frame,
            Layout::abs(fr.w - margin[0], fr.h - margin[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
        );
        let lights = ui.group(
            Some(content),
            rel(0.4, 1.0, Anchor::CenterLeft),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(lights, 0, 0.0, true);
        let mk = |ui: &mut Ui, key: &str, style: &str, tip: Option<&str>| {
            let id = indicator(ui, lights, Layout::rel(1.0, 0.33), &text(texts, key), style);
            ui.set_enabled(id, false);
            if let Some(t) = tip {
                ui.set_tooltip(id, Some(text(texts, t)));
            }
            id
        };
        let powered = mk(ui, "PowerTransferPowered", "IndicatorLightGreen", None);
        let high = mk(
            ui,
            "PowerTransferHighVoltage",
            "IndicatorLightRed",
            Some("PowerTransferTipOvervoltage"),
        );
        let low = mk(
            ui,
            "PowerTransferLowVoltage",
            "IndicatorLightRed",
            Some("PowerTransferTipLowvoltage"),
        );
        let col = plain(ui, content, rel(0.58, 1.0, Anchor::CenterRight));
        let kw = text(texts, "kilowatt");
        let (_, pl, pv, pu) = digital_display(
            ui,
            col,
            rel(1.0, 0.5, Anchor::TopLeft),
            &text(texts, "PowerTransferPowerLabel"),
            &kw,
            &text(texts, "PowerTransferTipPower"),
        );
        let (_, ll, lv, lu) = digital_display(
            ui,
            col,
            rel(1.0, 0.5, Anchor::BottomLeft),
            &text(texts, "PowerTransferLoadLabel"),
            &kw,
            &text(texts, "PowerTransferTipLoad"),
        );
        ui.recompute();
        normalize(ui, &[powered, high, low]);
        normalize(ui, &[pl, ll]);
        normalize(ui, &[pu, lu]);
        // The value texts (placeholder "8888") are scaled to their height
        // (§2.8: max((height − 10) ÷ line height, 0.1)), then normalized in
        // both directions so the digits also fit the frame's width.
        let line = ui
            .font("DigitalFont")
            .and_then(|f| ui.text_renderer().measure(&f, "8").ok())
            .map_or(0.0, |(_, h)| h);
        let mut value_scale = f32::INFINITY;
        for v in [pv, lv] {
            let r = ui.rect(v);
            let by_height = if line > 0.0 {
                ((r.h as f32 - 10.0) / line).max(0.1)
            } else {
                1.0
            };
            let width = ui
                .font("DigitalFont")
                .and_then(|f| ui.text_renderer().measure(&f, "8888").ok())
                .map_or(0.0, |(w, _)| w);
            let by_width = if width > 0.0 {
                (r.w as f32 / width).max(0.1)
            } else {
                by_height
            };
            value_scale = value_scale.min(by_height.min(by_width));
        }
        for v in [pv, lv] {
            ui.freeze_text_scale(v, value_scale);
        }
        Self {
            powered,
            high,
            low,
            power_value: pv,
            load_value: lv,
        }
    }

    /// One frame (§10.3).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &TransferModel,
        _events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let lights = transfer_lights(m, ctx.time);
        light(ui, self.powered, lights[0]);
        light(ui, self.high, lights[1]);
        light(ui, self.low, lights[2]);
        ui.set_text(self.power_value, &(m.power.round() as i32).to_string());
        ui.set_text(self.load_value, &(m.load.round() as i32).to_string());
    }
}

/// Powered, high-voltage and low-voltage lights (§10.3).
pub fn transfer_lights(m: &TransferModel, time: f64) -> [bool; 3] {
    let powered = m.active && m.voltage > 0.0;
    let blink = (time % 0.5) < 0.25;
    [
        powered,
        blink && powered && m.voltage > 1.2,
        blink && powered && m.voltage < 0.8,
    ]
}

/// The battery / supercapacitor interface (§9).
#[derive(Debug, Clone)]
pub struct BatteryUi {
    rate_value: NodeId,
    slider: NodeId,
    warning: Option<NodeId>,
    charge_value: NodeId,
    bar: NodeId,
    kw: String,
    kwmin: String,
}

impl BatteryUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        (id == "rechargespeedslider").then_some(self.slider)
    }

    /// Builds the contents (§9.2).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &BatteryModel, texts: &dyn HudTexts) -> Self {
        let padded = plain(ui, frame, rel(0.75, 0.75, Anchor::Center));
        let upper = plain(ui, padded, rel(1.0, 0.4, Anchor::TopCenter));
        let lower = plain(ui, padded, rel(1.0, 0.6, Anchor::BottomCenter));
        let rate_row = plain(ui, upper, rel(1.0, 0.4, Anchor::TopLeft));
        let rl = label(
            ui,
            rate_row,
            rel(0.4, 1.0, Anchor::CenterLeft),
            &text(texts, "rechargerate"),
            Alignment::CENTER_LEFT,
        );
        let _ = rl;
        let rate_value = ui.text(
            Some(rate_row),
            rel(0.6, 1.0, Anchor::CenterRight),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        let holder = ui.frame(
            Some(upper),
            rel(0.9, 0.4, Anchor::BottomCenter),
            StyleRef::Named("GUIFrame"),
        );
        let warning =
            (m.warning[0] > 0.0).then(|| ui.custom(Some(holder), rel(0.95, 0.9, Anchor::Center)));
        let slider = ui.scroll_bar(
            Some(holder),
            rel(1.0, 1.0, Anchor::Center),
            StyleRef::Named("DeviceSliderSeeThrough"),
            true,
            0.15,
            0.1,
        );
        let charge_row = plain(ui, lower, rel(1.0, 0.4, Anchor::TopLeft));
        let cl = label(
            ui,
            charge_row,
            rel(0.4, 1.0, Anchor::CenterLeft),
            &text(texts, "charge"),
            Alignment::CENTER_LEFT,
        );
        ui.set_tooltip(cl, Some(text(texts, "PowerTransferTipPower")));
        let charge_value = ui.text(
            Some(charge_row),
            rel(0.6, 1.0, Anchor::CenterRight),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        let bar = ui.progress_bar(
            Some(lower),
            rel(1.1, 0.5, Anchor::BottomCenter).rel_offset(0.0, 0.1),
            StyleRef::Named("DeviceProgressBar"),
        );
        let ratio = if m.max_recharge_speed > 0.0 {
            m.recharge_speed / m.max_recharge_speed
        } else {
            0.0
        };
        ui.set_scroll_value(slider, ratio);
        Self {
            rate_value,
            slider,
            warning,
            charge_value,
            bar,
            kw: text(texts, "kilowatt"),
            kwmin: text(texts, "kilowattminute"),
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.slider]
    }

    /// One frame (§9.3).
    pub fn update(&mut self, ui: &mut Ui, m: &BatteryModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        for ev in events {
            if let UiEvent::Moved(id, v) = *ev
                && id == self.slider
            {
                let speed = m.max_recharge_speed * v;
                if (speed - m.recharge_speed).abs() >= 0.1 {
                    ctx.actions
                        .push(MachineAction::RechargeSpeed(ctx.item, speed));
                }
            }
        }
        let ratio = if m.max_recharge_speed > 0.0 {
            m.recharge_speed / m.max_recharge_speed
        } else {
            0.0
        };
        if !ui.scroll_dragging(self.slider) && (ui.scroll_value(self.slider) - ratio).abs() > 0.01 {
            ui.set_scroll_value(self.slider, ratio);
        }
        ui.set_text(
            self.rate_value,
            &format!(
                "{} {} ({} %)",
                m.consumption.round() as i32,
                self.kw,
                (ratio * 100.0).round() as i32
            ),
        );
        let fill = if m.capacity <= 0.0 {
            1.0
        } else {
            m.charge / m.capacity
        };
        ui.set_text(
            self.charge_value,
            &format!(
                "{}/{} {} ({} %)",
                m.charge.round() as i32,
                m.capacity as i32,
                self.kwmin,
                (fill * 100.0).round() as i32
            ),
        );
        let c = gradient(&[xna("Red"), xna("Orange"), xna("Green")], fill);
        ui.set_progress(self.bar, fill.clamp(0.0, 1.0), Some(c));
    }

    /// The recharge warning fill (§9.3).
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &BatteryModel,
    ) {
        if Some(id) != self.warning {
            return;
        }
        let r = ui.rect(id);
        let orange = named(ui, "Orange", xna("Orange"));
        let red = named(ui, "Red", xna("Red"));
        for (level, color) in [(m.warning[0], orange), (m.warning[1], red)] {
            if level <= 0.0 {
                continue;
            }
            let x = r.x as f32 + r.w as f32 * level;
            list.rect(
                [x, r.y as f32, r.right() as f32 - x, r.h as f32],
                color.with_own_alpha().to_f32(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pump_slider_threshold_and_steps() {
        assert_eq!(pump_slider_value(0.5, 0.0), None);
        assert_eq!(pump_slider_value(0.55, 0.0), Some(10.0));
        assert_eq!(pump_slider_value(0.0, -99.95), None);
        assert_eq!(pump_slider_value(1.0, 50.0), Some(100.0));
    }

    #[test]
    fn engine_positions() {
        assert!((engine_position(0.0, -100.0) - 0.5).abs() < 1e-6);
        assert!((engine_position(50.0, 0.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn junction_box_lights() {
        let m = TransferModel {
            active: true,
            voltage: 1.3,
            ..TransferModel::default()
        };
        assert_eq!(transfer_lights(&m, 0.1), [true, true, false]);
        assert_eq!(transfer_lights(&m, 0.3), [true, false, false]);
        let low = TransferModel { voltage: 0.5, ..m };
        assert_eq!(transfer_lights(&low, 0.1), [true, false, true]);
        let off = TransferModel { voltage: 0.0, ..m };
        assert_eq!(transfer_lights(&off, 0.1), [false, false, false]);
    }
}
