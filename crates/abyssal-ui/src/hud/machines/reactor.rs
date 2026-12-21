// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The reactor interface: warning lights and buttons, the fission and
//! turbine meters with their sliders, the auto-temp switch, the power
//! button, the temperature meter with the boost buttons, the load/output
//! graph and the fuel window.
//! Rules: `docs/specs/machine-interfaces.md` §5, `docs/specs/reactor.md`
//! §6–§7.1.

use std::f32::consts::PI;

use super::frame::{item_frame_margin, item_frame_offset, normalize};
use super::widgets::{
    self, gradient, hline, indicator, light, named, scaled, text_setup, vline, xna,
};
use super::{Ctx, ReactorAction, ReactorModel, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, InvKey};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

// Matches original behaviour: meter and graph constants (§5.3).
const SECTOR_HALF_ANGLE: f32 = 1.35;
const GRAPH_SAMPLES: usize = 25;
const GRAPH_INTERVAL_MS: f32 = 500.0;
const KEY_RATE: f32 = 50.0;
const KEY_RATE_RUN: f32 = 200.0;
const KEY_RATE_CROUCH: f32 = 20.0;

/// Built reactor interface.
#[derive(Debug, Clone)]
pub struct ReactorUi {
    padded: NodeId,
    crit_heat: NodeId,
    crit_output: NodeId,
    crit_low: NodeId,
    fission_meter: NodeId,
    turbine_meter: NodeId,
    fission_slider: NodeId,
    turbine_slider: NodeId,
    /// LowTemp, LowOutput, LowFuel, Meltdown, Overheating, HighOutput,
    /// FuelOut, SCRAM.
    buttons: [NodeId; 8],
    auto_switch: NodeId,
    auto_light: NodeId,
    power_light: NodeId,
    power_button: NodeId,
    boost_up: NodeId,
    temp_meter: NodeId,
    boost_down: NodeId,
    load_text: NodeId,
    graph: NodeId,
    output_text: NodeId,
    fuel_area: NodeId,
    help: NodeId,
    frame: NodeId,
    /// The open infographic (§5.6): its nodes and close button.
    infographic: Option<(Vec<NodeId>, NodeId)>,
    info_texts: [String; 7],
    graph_timer: f32,
    out_graph: [f32; GRAPH_SAMPLES],
    load_graph: [f32; GRAPH_SAMPLES],
    fuel_inventory: Option<InvKey>,
    labels: (String, String, String),
    time: f64,
}

fn rel(w: f32, h: f32) -> Layout {
    Layout::rel(w, h)
}

fn group(ui: &mut Ui, parent: NodeId, layout: Layout, horizontal: bool, anchor: Anchor) -> NodeId {
    ui.group(Some(parent), layout, horizontal, anchor)
}

impl ReactorUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        match id {
            "autotempswitch" => Some(self.auto_switch),
            "powerbutton" => Some(self.power_button),
            "fissionrateslider" => Some(self.fission_slider),
            "turbineoutputslider" => Some(self.turbine_slider),
            "closebutton" => self.infographic.as_ref().map(|(_, c)| *c),
            _ => None,
        }
    }

    /// Builds the contents inside `frame` (§5.2).
    #[allow(clippy::too_many_lines)]
    pub fn build(ui: &mut Ui, frame: NodeId, m: &ReactorModel, texts: &dyn HudTexts) -> Self {
        let t = |k: &str| text(texts, k);
        let g = ui.scale().scale;
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let fr = ui.rect(frame);
        let padded = ui.group(
            Some(frame),
            Layout::abs(fr.w - margin[0], fr.h - margin[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(padded, 0, 0.012, true);
        ui.set_focusable(padded, true);

        // Left column.
        let left = group(ui, padded, rel(0.5, 1.0), false, Anchor::TopLeft);
        ui.set_group(left, 0, 0.012, true);
        let top_left = group(ui, left, rel(1.0, 0.2), true, Anchor::CenterLeft);
        ui.set_group(top_left, 0, 0.0, true);
        let max_light = [i32::MAX, (40.0 * g) as i32];
        let red = |ui: &mut Ui, w: f32, label: &str, tip: &str| {
            let id = indicator(
                ui,
                top_left,
                rel(w, 1.0).limits([0, 0], max_light),
                label,
                "IndicatorLightRed",
            );
            ui.set_enabled(id, false);
            ui.set_tooltip(id, Some(tip.to_owned()));
            id
        };
        let crit_heat = red(
            ui,
            0.3,
            &t("ReactorWarningCriticalTemp"),
            &t("ReactorHeatTip"),
        );
        let crit_output = red(
            ui,
            0.3,
            &t("ReactorWarningCriticalOutput"),
            &t("ReactorOutputTip"),
        );
        let crit_low = red(
            ui,
            0.4,
            &t("ReactorWarningCriticalLowTemp"),
            &t("ReactorTempTip"),
        );
        hline(ui, left, 1.0);
        let meter_area = ui.frame(Some(left), rel(1.0, 0.56), StyleRef::None);
        ui.set_focusable(meter_area, false);
        let mut halves = Vec::new();
        for (i, (title, tip)) in [
            ("ReactorFissionRate", "ReactorTipFissionRate"),
            ("ReactorTurbineOutput", "ReactorTipTurbineOutput"),
        ]
        .into_iter()
        .enumerate()
        {
            let half = if i == 0 {
                ui.frame(Some(meter_area), rel(0.49, 1.0), StyleRef::None)
            } else {
                ui.frame(
                    Some(meter_area),
                    rel(0.49, 1.0)
                        .anchor(Anchor::TopCenter)
                        .pivot(Anchor::TopLeft),
                    StyleRef::None,
                )
            };
            ui.set_focusable(half, false);
            let title_id = ui.text(
                Some(half),
                rel(0.9, 0.15).anchor(Anchor::TopCenter),
                &t(title),
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, title_id, "SubHeadingFont", false, true, false);
            let meter = ui.custom(
                Some(half),
                rel(1.0, 0.605)
                    .anchor(Anchor::TopCenter)
                    .rel_offset(0.0, 0.17),
            );
            ui.set_focusable(meter, true);
            ui.set_tooltip(meter, Some(t(tip)));
            let slider = ui.scroll_bar(
                Some(half),
                rel(1.0, 0.125)
                    .anchor(Anchor::TopCenter)
                    .rel_offset(0.0, 0.795),
                StyleRef::Named("DeviceSlider"),
                true,
                0.15,
                1.0 / 255.0,
            );
            ui.set_enabled(slider, false);
            halves.push((title_id, meter, slider));
        }
        let button_area = group(ui, left, rel(1.0, 0.2), false, Anchor::TopLeft);
        ui.set_group(button_area, 0, 0.02, true);
        let keys = [
            "ReactorWarningLowTemp",
            "ReactorWarningLowOutput",
            "ReactorWarningLowFuel",
            "ReactorWarningMeltdown",
            "ReactorWarningOverheating",
            "ReactorWarningHighOutput",
            "ReactorWarningFuelOut",
            "ReactorWarningSCRAM",
        ];
        let mut buttons = Vec::new();
        let mut button_labels = Vec::new();
        for row_keys in keys.chunks(4) {
            let row = group(ui, button_area, rel(1.0, 0.5), true, Anchor::TopLeft);
            ui.set_group(row, 0, 0.01, true);
            for k in row_keys {
                let label = t(k);
                let b = ui.button(
                    Some(row),
                    rel(0.25, 1.0),
                    &label,
                    Alignment::CENTER,
                    StyleRef::Named("IndicatorButton"),
                );
                ui.set_focusable(b, false);
                ui.set_text_options(b, Some("SubHeadingFont"), false, None);
                ui.set_auto_scale(b, true, false);
                buttons.push(b);
                button_labels.push(label);
            }
        }

        // Right column.
        let right = group(ui, padded, rel(0.4, 1.0), false, Anchor::TopLeft);
        ui.set_group(right, 0, 0.012, true);
        ui.set_focusable(right, true);
        ui.recompute();
        let row_h = ui.rect(top_left).h;
        let top_right = group(
            ui,
            right,
            rel(1.0, 0.25).limits([0, row_h], [i32::MAX, row_h]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(top_right, 0, 0.02, true);
        vline(ui, top_right);
        let auto_switch = ui.button(
            Some(top_right),
            rel(0.15, 0.9),
            "",
            Alignment::CENTER,
            StyleRef::Named("SwitchVertical"),
        );
        ui.set_click_sound(auto_switch, UiSound::UiSwitch);
        ui.set_enabled(auto_switch, false);
        let heat_h = ui.rect(crit_heat).h;
        let auto_label = t("ReactorAutoTemp").replace(' ', "\n");
        let auto_light = indicator(
            ui,
            top_right,
            rel(0.4, 1.0).limits([0, 0], [i32::MAX, heat_h.max(1)]),
            &auto_label,
            "IndicatorLightYellow",
        );
        ui.set_focusable(auto_light, false);
        ui.set_tooltip(auto_light, Some(t("ReactorTipAutoTemp")));
        vline(ui, top_right);
        let power_area = ui.frame(Some(top_right), rel(0.4, 1.0), StyleRef::None);
        ui.set_focusable(power_area, false);
        let power_frame = ui.frame(
            Some(power_area),
            rel(0.9, 0.9)
                .anchor(Anchor::Center)
                .basis(ScaleBasis::BothHeight),
            StyleRef::Named("PowerButtonFrame"),
        );
        let power_light = indicator(
            ui,
            power_frame,
            rel(0.87, 0.3)
                .anchor(Anchor::TopCenter)
                .pivot(Anchor::Center),
            &t("PowerLabel"),
            "IndicatorLightPower",
        );
        ui.set_focusable(power_light, false);
        if let Some(l) = ui.tick_box_label(power_light) {
            ui.set_text_padding(l, [5.0, 0.0, 0.0, 0.0]);
        }
        let power_button = ui.button(
            Some(power_frame),
            rel(0.8, 0.75)
                .anchor(Anchor::BottomCenter)
                .rel_offset(0.0, 0.1),
            "",
            Alignment::CENTER,
            StyleRef::Named("PowerButton"),
        );
        hline(ui, right, 0.95);
        let bottom_right = group(ui, right, rel(1.0, 1.0), true, Anchor::TopLeft);
        ui.set_group(bottom_right, 0, 0.02, true);
        ui.set_focusable(bottom_right, true);
        vline(ui, bottom_right);
        let temp_col = group(ui, bottom_right, rel(0.1, 1.0), false, Anchor::TopLeft);
        // The meter takes the height the two square buttons leave (the
        // original's stretch result, §5.4); sized after the first layout.
        ui.set_group(temp_col, 0, 0.01, false);
        let boost_up = ui.button(
            Some(temp_col),
            rel(1.0, 1.0).basis(ScaleBasis::BothWidth),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIPlusButton"),
        );
        ui.set_tooltip(boost_up, Some(t("reactor.temperatureboostup")));
        let temp_meter = ui.custom(Some(temp_col), rel(1.0, 0.5));
        let boost_down = ui.button(
            Some(temp_col),
            rel(1.0, 1.0).basis(ScaleBasis::BothWidth),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIMinusButton"),
        );
        ui.set_tooltip(boost_down, Some(t("reactor.temperatureboostdown")));
        let graph_col = group(ui, bottom_right, rel(0.9, 1.0), false, Anchor::TopLeft);
        ui.set_group(graph_col, 0, 0.02, true);
        let load_text = ui.text(
            Some(graph_col),
            rel(1.0, 0.15),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, load_text, "SubHeadingFont", false, false, false);
        ui.set_text_color(load_text, xna("LightSteelBlue"));
        ui.set_tooltip(load_text, Some(t("ReactorTipLoad")));
        let graph_frame = ui.frame(
            Some(graph_col),
            rel(1.0, 0.9),
            StyleRef::Named("InnerFrameRed"),
        );
        let graph = ui.custom(Some(graph_frame), rel(0.9, 0.98).anchor(Anchor::Center));
        let output_text = ui.text(
            Some(graph_col),
            rel(1.0, 0.15),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, output_text, "SubHeadingFont", false, false, false);
        ui.set_text_color(output_text, xna("Goldenrod"));
        ui.set_tooltip(output_text, Some(t("ReactorTipPower")));

        // Fuel window, left of the frame.
        let fuel = ui.frame(
            Some(frame),
            rel(0.1, 0.75)
                .anchor(Anchor::TopLeft)
                .pivot(Anchor::TopRight)
                .rel_offset(-0.02, 0.0)
                .limits([85, 220], [i32::MAX, i32::MAX]),
            StyleRef::Named("ItemUI"),
        );
        ui.recompute();
        let fw = ui.rect(fuel);
        let fuel_group = ui.group(
            Some(fuel),
            Layout::abs(fw.w - margin[0], fw.h - margin[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(fuel_group, 0, 0.0, true);
        let fuel_area = ui.custom(Some(fuel_group), rel(1.0, 0.9));

        // Help button (infographic, §5.6).
        let b = (margin[1] as f32 * 0.4) as i32;
        let help = ui.button(
            Some(frame),
            Layout::abs(b, b)
                .anchor(Anchor::TopRight)
                .offset(b / 4, b / 4)
                .limits([b, b], [i32::MAX, i32::MAX]),
            "",
            Alignment::CENTER,
            StyleRef::Named("HelpIcon"),
        );
        ui.recompute();
        // The auto-temp switch is at most 0.4 × its height wide.
        let sh = ui.rect(auto_switch).h;
        ui.set_limits(auto_switch, [0, 0], [(sh as f32 * 0.4) as i32, i32::MAX]);
        let col = ui.rect(temp_col);
        let spacing = (col.h as f32 * 0.01) as i32;
        let meter_h = col.h - ui.rect(boost_up).h - ui.rect(boost_down).h - 2 * spacing;
        ui.set_abs_size(temp_meter, [col.w, meter_h.max(1)]);
        ui.relayout_group(temp_col);
        ui.recompute();

        // A button label wraps only with a space and when it is wider
        // than 1.5 × its area (§5.2).
        if let Some(font) = ui.font("SubHeadingFont") {
            for (b, label) in buttons.iter().zip(&button_labels) {
                let w = ui
                    .text_renderer()
                    .measure(&font, label)
                    .map_or(0.0, |(w, _)| w);
                if label.contains(' ') && w > 1.5 * ui.rect(*b).w as f32 {
                    ui.set_text_options(*b, None, true, None);
                }
            }
        }
        // Normalized label groups (§5.2).
        normalize(ui, &[halves[0].0, halves[1].0]);
        normalize(ui, &buttons);
        normalize(ui, &[crit_heat, crit_output, crit_low, auto_light]);
        let mut r = Self {
            padded,
            crit_heat,
            crit_output,
            crit_low,
            fission_meter: halves[0].1,
            turbine_meter: halves[1].1,
            fission_slider: halves[0].2,
            turbine_slider: halves[1].2,
            buttons: [
                buttons[0], buttons[1], buttons[2], buttons[3], buttons[4], buttons[5], buttons[6],
                buttons[7],
            ],
            auto_switch,
            auto_light,
            power_light,
            power_button,
            boost_up,
            temp_meter,
            boost_down,
            load_text,
            graph,
            output_text,
            fuel_area,
            help,
            frame,
            infographic: None,
            info_texts: [
                t("infographic.reactor.fuelslots"),
                t("infographic.reactor.fissionrate"),
                t("infographic.reactor.temperature"),
                t("infographic.reactor.automaticcontrol"),
                t("infographic.reactor.power"),
                t("infographic.reactor.load"),
                t("closeinfographic"),
            ],
            graph_timer: 0.0,
            out_graph: [0.0; GRAPH_SAMPLES],
            load_graph: [0.0; GRAPH_SAMPLES],
            fuel_inventory: m.fuel_inventory,
            labels: (t("ReactorLoad"), t("ReactorOutput"), t("kilowatt")),
            time: 0.0,
        };
        // On item load both slider positions come from the targets.
        ui.set_scroll_value(r.fission_slider, m.target_fission / 100.0);
        ui.set_scroll_value(r.turbine_slider, m.target_turbine / 100.0);
        r.refresh_state(ui, m);
        r
    }

    /// Named components for layout tests.
    #[cfg(test)]
    pub fn named(&self) -> Vec<(&'static str, NodeId)> {
        vec![
            ("padded", self.padded),
            ("crit_heat", self.crit_heat),
            ("crit_output", self.crit_output),
            ("crit_low", self.crit_low),
            ("fission_meter", self.fission_meter),
            ("turbine_meter", self.turbine_meter),
            ("fission_slider", self.fission_slider),
            ("turbine_slider", self.turbine_slider),
            ("button0", self.buttons[0]),
            ("button4", self.buttons[4]),
            ("auto_switch", self.auto_switch),
            ("power_button", self.power_button),
            ("boost_up", self.boost_up),
            ("temp_meter", self.temp_meter),
            ("boost_down", self.boost_down),
            ("load_text", self.load_text),
            ("graph", self.graph),
            ("output_text", self.output_text),
            ("fuel_area", self.fuel_area),
            ("help", self.help),
        ]
    }

    /// Controls that take presses (the drag handle ignores them).
    pub fn controls(&self) -> Vec<NodeId> {
        vec![
            self.fission_slider,
            self.turbine_slider,
            self.auto_switch,
            self.power_button,
            self.boost_up,
            self.boost_down,
            self.help,
        ]
        .into_iter()
        .chain(self.infographic.as_ref().map(|(_, c)| *c))
        .collect()
    }

    /// The fuel window's inventory area.
    pub fn embedded(&self, ui: &Ui) -> Vec<(InvKey, Rect)> {
        self.fuel_inventory
            .map(|inv| (inv, ui.rect(self.fuel_area)))
            .into_iter()
            .collect()
    }

    /// UI state refresh when `PowerOn` or `AutoTemp` change (§5.3).
    fn refresh_state(&mut self, ui: &mut Ui, m: &ReactorModel) {
        light(ui, self.power_light, m.power_on);
        ui.set_selected(self.auto_switch, m.auto_temp);
        ui.set_enabled(self.auto_switch, m.power_on);
        light(ui, self.auto_light, m.auto_temp && m.power_on);
        let manual = m.power_on && !m.auto_temp;
        ui.set_enabled(self.fission_slider, manual);
        ui.set_enabled(self.turbine_slider, manual);
    }

    /// One frame (HUD update, §5.3).
    /// Opens the infographic (§5.6; no-op when shown): a 0.75 black cover
    /// over the frame and the fuel window, arrows (`InfographicArrow`,
    /// int(70 × GUI scale)) at the fuel window, the boost-down button, the
    /// auto-temp switch, the power button, the sliders and the graph, with
    /// their tooltips, and the close button.
    fn open_infographic(&mut self, ui: &mut Ui) {
        if self.infographic.is_some() {
            return;
        }
        let g = ui.scale().scale;
        let fr = ui.rect(self.frame);
        let mut nodes = Vec::new();
        let cover = ui.frame(Some(self.frame), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_color(cover, Color::rgba(0, 0, 0, 191));
        ui.set_focusable(cover, false);
        nodes.push(cover);
        let fuel = ui.rect(self.fuel_area);
        let dim = ui.frame(
            Some(self.frame),
            Layout::abs(fuel.w, fuel.h).offset(fuel.x - fr.x, fuel.y - fr.y),
            StyleRef::None,
        );
        ui.set_color(dim, Color::rgba(0, 0, 0, 191));
        ui.set_focusable(dim, false);
        nodes.push(dim);
        let size = (70.0 * g) as i32;
        // Matches original behaviour: the arrows' targets and texts of
        // §5.6; the arrow points down at the top centre of its target, the
        // tooltip sits above it (placement within the target, derived).
        let targets = [
            (self.fuel_area, Some(0)),
            (self.buttons[0], Some(1)),
            (self.boost_down, Some(2)),
            (self.auto_switch, Some(3)),
            (self.power_button, Some(4)),
            (self.fission_slider, None),
            (self.turbine_slider, None),
            (self.graph, Some(5)),
        ];
        for (target, tip) in targets {
            let r = ui.rect(target);
            let ax = r.x + r.w / 2 - size / 2 - fr.x;
            let ay = r.y - size - fr.y;
            let arrow = ui.frame(
                Some(self.frame),
                Layout::abs(size, size).offset(ax, ay),
                StyleRef::Named("InfographicArrow"),
            );
            ui.set_focusable(arrow, false);
            nodes.push(arrow);
            if let Some(k) = tip {
                let w = (250.0 * g) as i32;
                let h = (60.0 * g) as i32;
                let t = ui.text(
                    Some(self.frame),
                    Layout::abs(w, h).offset(ax + size / 2 - w / 2, ay - h),
                    &self.info_texts[k],
                    Alignment::CENTER,
                    StyleRef::Named("GUIToolTip"),
                );
                ui.set_text_options(t, Some("Font"), true, None);
                ui.set_focusable(t, false);
                nodes.push(t);
            }
        }
        let close = ui.button(
            Some(self.frame),
            Layout::abs((200.0 * g) as i32, (50.0 * g) as i32)
                .anchor(Anchor::TopRight)
                .pivot(Anchor::BottomRight)
                .offset(0, -(50.0 * g) as i32),
            &self.info_texts[6],
            Alignment::CENTER,
            StyleRef::Default,
        );
        nodes.push(close);
        ui.recompute();
        self.infographic = Some((nodes, close));
    }

    /// The infographic overlay is shown (`IsInfographicVisible`,
    /// `tutorial-runtime.md` §4.5).
    pub(crate) fn infographic_shown(&self) -> bool {
        self.infographic.is_some()
    }

    /// Opens the infographic for an event's `TriggerInfographic`.
    pub(crate) fn show_infographic(&mut self, ui: &mut Ui) {
        self.open_infographic(ui);
    }

    /// Closes the infographic.
    fn close_infographic(&mut self, ui: &mut Ui) {
        if let Some((nodes, _)) = self.infographic.take() {
            for n in nodes {
                ui.remove(n);
            }
        }
    }

    /// The open infographic's close button (tests).
    #[cfg(test)]
    pub(crate) fn infographic_close(&self) -> Option<NodeId> {
        self.infographic.as_ref().map(|(_, c)| *c)
    }

    pub fn update(&mut self, ui: &mut Ui, m: &ReactorModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        let item = ctx.item;
        self.time = ctx.time;
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) if id == self.help => self.open_infographic(ui),
                UiEvent::Clicked(id)
                    if self
                        .infographic
                        .as_ref()
                        .is_some_and(|(_, close)| *close == id) =>
                {
                    self.close_infographic(ui);
                }
                UiEvent::Moved(id, v)
                    if id == self.fission_slider && m.power_on && !m.auto_temp =>
                {
                    ctx.actions.push(super::MachineAction::Reactor(
                        item,
                        ReactorAction::SetFission(v * 100.0),
                    ));
                }
                UiEvent::Moved(id, v)
                    if id == self.turbine_slider && m.power_on && !m.auto_temp =>
                {
                    ctx.actions.push(super::MachineAction::Reactor(
                        item,
                        ReactorAction::SetTurbine(v * 100.0),
                    ));
                }
                UiEvent::Clicked(id) if id == self.power_button => {
                    ctx.actions.push(super::MachineAction::Reactor(
                        item,
                        ReactorAction::TogglePower,
                    ));
                }
                UiEvent::Clicked(id) if id == self.auto_switch => {
                    ctx.actions.push(super::MachineAction::Reactor(
                        item,
                        ReactorAction::ToggleAutoTemp,
                    ));
                }
                UiEvent::Clicked(id) if id == self.boost_up || id == self.boost_down => {
                    ctx.actions.push(super::MachineAction::Reactor(
                        item,
                        ReactorAction::Boost(id == self.boost_up),
                    ));
                }
                _ => {}
            }
        }
        ctx.actions.push(super::MachineAction::Reactor(
            item,
            ReactorAction::KeepActive,
        ));
        self.refresh_state(ui, m);

        // Graph samples every 500 ms (the reactor update hook).
        self.graph_timer += ctx.input.dt * 1000.0;
        if self.graph_timer > GRAPH_INTERVAL_MS {
            self.out_graph.rotate_right(1);
            self.out_graph[0] = m.output;
            self.load_graph.rotate_right(1);
            self.load_graph[0] = m.load;
            self.graph_timer = 0.0;
        }

        // Sliders show the actual values while off or automatic.
        let manual = m.power_on && !m.auto_temp;
        let mut fission = m.target_fission;
        let mut turbine = m.target_turbine;
        // Keyboard control (reactor.md §7.1) over the padded area.
        let over = ui.rect(self.padded).contains(ctx.input.mouse);
        if over {
            *ctx.disable_controls = true;
        }
        if over && manual {
            let k = ctx.input.keys;
            let rate = if k.run {
                KEY_RATE_RUN
            } else if k.crouch {
                KEY_RATE_CROUCH
            } else {
                KEY_RATE
            };
            let step = rate * ctx.input.dt;
            let df = f32::from(u8::from(k.right)) - f32::from(u8::from(k.left));
            let dt = f32::from(u8::from(k.up)) - f32::from(u8::from(k.down));
            if df != 0.0 {
                fission = (fission + df * step).clamp(0.0, 100.0);
                ctx.actions.push(super::MachineAction::Reactor(
                    item,
                    ReactorAction::SetFission(fission),
                ));
            }
            if dt != 0.0 {
                turbine = (turbine + dt * step).clamp(0.0, 100.0);
                ctx.actions.push(super::MachineAction::Reactor(
                    item,
                    ReactorAction::SetTurbine(turbine),
                ));
            }
        }
        let (fs, ts) = if manual {
            (fission / 100.0, turbine / 100.0)
        } else {
            (m.fission_rate / 100.0, m.turbine_output / 100.0)
        };
        if !ui.scroll_dragging(self.fission_slider)
            && (ui.scroll_value(self.fission_slider) - fs).abs() > 0.01 / 100.0
        {
            ui.set_scroll_value(self.fission_slider, fs);
        }
        if !ui.scroll_dragging(self.turbine_slider)
            && (ui.scroll_value(self.turbine_slider) - ts).abs() > 0.01 / 100.0
        {
            ui.set_scroll_value(self.turbine_slider, ts);
        }

        // Lights and buttons.
        let phase = (ctx.time % 0.5) < 0.25 && m.power_on;
        let state = ReactorLights::compute(m, phase);
        light(ui, self.crit_heat, state.critical_heat);
        light(ui, self.crit_low, state.critical_low);
        light(ui, self.crit_output, state.critical_output);
        for (b, on) in self.buttons.iter().zip(state.buttons) {
            ui.set_selected(*b, on);
        }
        let (load, output, kw) = &self.labels;
        ui.set_text(
            self.load_text,
            &format!(
                "{} {kw}",
                load.replace("[kw]", &(m.load as i32).to_string())
            ),
        );
        ui.set_text(
            self.output_text,
            &format!(
                "{} {kw}",
                output.replace("[kw]", &(m.output as i32).to_string())
            ),
        );
    }

    /// Draws the meters, the temperature meter and the graph.
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &ReactorModel,
        _time: f64,
    ) {
        let s = &m.sprites;
        if id == self.fission_meter {
            let r = ui.rect(id);
            let mut value = m.fission_rate;
            if value > m.allowed_fission[1] - 5.0 {
                let t = f64::from(self.graph_timer / GRAPH_INTERVAL_MS);
                let noise = abyssal_core::perlin::noise01(t * 0.5, t * 0.1, 0.0) as f32;
                value += (noise - 0.5) * (m.target_fission - m.allowed_fission[1]).min(10.0);
            }
            draw_meter(
                ui,
                list,
                r,
                s.fission_meter.as_ref(),
                s,
                m.optimal_fission,
                m.allowed_fission,
                value,
                true,
            );
        } else if id == self.turbine_meter {
            let r = ui.rect(id);
            let (opt, all) = if m.optimal_turbine[0] > 100.0 {
                ([92.0, 110.0], [85.0, 110.0])
            } else {
                (m.optimal_turbine, m.allowed_turbine)
            };
            draw_meter(
                ui,
                list,
                r,
                s.turbine_meter.as_ref(),
                s,
                opt,
                all,
                m.turbine_output,
                false,
            );
        } else if id == self.temp_meter {
            self.draw_temperature(ui, list, m);
        } else if id == self.graph {
            self.draw_graph(ui, list, m);
        }
    }

    fn draw_temperature(&self, ui: &mut Ui, list: &mut UiDrawList, m: &ReactorModel) {
        let r = ui.rect(self.temp_meter);
        let s = &m.sprites;
        let ys = ui.scale().y_scale;
        if let Some(f) = &s.temp_frame {
            let sc = [r.w as f32 / f.source[2], r.h as f32 / f.source[3]];
            let top_left = top_left(f);
            widgets::sprite(
                list,
                &top_left,
                [r.x as f32, r.y as f32],
                sc,
                0.0,
                Color::WHITE,
            );
        }
        let inset = (5.0 * ys) as i32;
        if let Some(bar) = &s.temp_bar {
            let k = r.w as f32 / bar.source[2];
            let bh = bar.source[3] * k;
            let limit = (r.bottom() + inset) as f32 - r.h as f32 * m.temperature / 100.0;
            let mut y = (r.bottom() - inset) as f32 - bh;
            let colors = [xna("Blue"), xna("LightBlue"), xna("Orange"), xna("Red")];
            while y > limit && y >= r.y as f32 - bh {
                let ratio = 1.0 - (y - r.y as f32) / r.h as f32;
                let c = gradient(&colors, ratio);
                widgets::sprite(
                    list,
                    bar,
                    [r.x as f32 + r.w as f32 / 2.0, y + bar.origin[1] * bh],
                    [k, k],
                    0.0,
                    c,
                );
                y -= bh + 2.0;
            }
        }
        let height = |v: f32| r.bottom() as f32 - r.h as f32 * v / 100.0;
        let blink = scaled(xna("Red"), ((self.time * 5.0).sin() * 0.7) as f32);
        if m.temperature > m.optimal_temperature[1] {
            let y = height(m.optimal_temperature[1]);
            list.rect(
                [
                    r.x as f32,
                    r.y as f32,
                    r.w as f32,
                    (y - r.y as f32).max(0.0),
                ],
                blink.to_f32(),
            );
        }
        if m.temperature < m.optimal_temperature[0] {
            let y = height(m.optimal_temperature[0]);
            list.rect(
                [r.x as f32, y, r.w as f32, (r.bottom() as f32 - y).max(0.0)],
                blink.to_f32(),
            );
        }
        if let Some(ind) = &s.temp_range {
            let k = r.w as f32 / ind.source[2];
            let cx = r.x as f32 + r.w as f32 / 2.0;
            for v in m.optimal_temperature {
                widgets::sprite(list, ind, [cx, height(v)], [k, k], 0.0, Color::WHITE);
            }
        }
    }

    fn draw_graph(&self, ui: &mut Ui, list: &mut UiDrawList, m: &ReactorModel) {
        let r = ui.rect(self.graph);
        let ys = ui.scale().y_scale;
        let area = [
            r.x as f32,
            r.y as f32,
            r.w as f32,
            (r.h - (5.0 * ys) as i32) as f32,
        ];
        list.clip(Some(area));
        let max = self.load_graph.iter().copied().fold(10_000.0_f32, f32::max);
        let step = area[2] / (GRAPH_SAMPLES - 2) as f32;
        let offset = self.graph_timer / GRAPH_INTERVAL_MS * step;
        let line = m.sprites.graph_line.as_ref();
        for (values, color) in [
            (&self.out_graph, xna("Goldenrod")),
            (&self.load_graph, xna("LightSteelBlue")),
        ] {
            let y = |v: f32| area[1] + area[3] - (v / max).clamp(0.0, 1.0) * area[3];
            let mut prev = [area[0] + area[2], y(values[0])];
            for (i, v) in values.iter().enumerate().skip(1) {
                let p = [area[0] + area[2] - i as f32 * step - offset, y(*v)];
                widgets::line(list, line, prev, p, 5.0, color);
                prev = p;
            }
        }
        list.clip(None);
    }
}

/// A sprite drawn from its top-left corner.
fn top_left(i: &crate::hud::inventory::Icon) -> crate::hud::inventory::Icon {
    let mut i = i.clone();
    i.origin = [0.0, 0.0];
    i
}

/// The meter of §5.3 for one rectangle.
#[allow(clippy::too_many_arguments)]
fn draw_meter(
    ui: &Ui,
    list: &mut UiDrawList,
    r: Rect,
    meter: Option<&crate::hud::inventory::Icon>,
    s: &super::ReactorSprites,
    optimal: [f32; 2],
    allowed: [f32; 2],
    value: f32,
    clip: bool,
) {
    let Some(meter) = meter else { return };
    let (sw, sh) = (meter.source[2], meter.source[3]);
    let k = (r.w as f32 / sw).min(r.h as f32 / sh);
    let origin_y = meter.origin[1] * sh;
    let pos = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + origin_y * k];
    let pivot = [pos[0], pos[1] - 30.0 * k];
    let angle = |v: f32| -SECTOR_HALF_ANGLE + 2.0 * SECTOR_HALF_ANGLE * v;
    let norm = |v: [f32; 2]| {
        [
            (v[0] / 100.0).clamp(0.0, 0.95),
            (v[1] / 100.0).clamp(0.0, 1.0),
        ]
    };
    let (o, a) = (norm(optimal), norm(allowed));
    let outer = clip.then(|| r.to_f32());
    if clip {
        list.clip(outer);
    }
    if let Some(sector) = &s.sector {
        let sc = [0.95 * k, 0.95 * k];
        if (o[0] - o[1]).abs() < f32::EPSILON {
            widgets::sprite(
                list,
                sector,
                pivot,
                sc,
                PI / 2.0,
                named(ui, "Red", xna("Red")),
            );
        } else {
            let limit = pivot[1] + (sh - origin_y) * k - 3.0;
            let mut area = [0.0, -10_000.0, ui.screen().0 as f32, limit + 10_000.0];
            if let Some(c) = outer {
                let x0 = area[0].max(c[0]);
                let y0 = area[1].max(c[1]);
                let x1 = (area[0] + area[2]).min(c[0] + c[2]);
                let y1 = (area[1] + area[3]).min(c[1] + c[3]);
                area = [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)];
            }
            list.clip(Some(area));
            let green = Color::rgba(74, 238, 104, 255);
            let mid = (angle(a[0]) + angle(a[1])) / 2.0;
            widgets::sprite(list, sector, pivot, sc, PI / 2.0 + mid, green);
            widgets::sprite(list, sector, pivot, sc, angle(o[0]), xna("Orange"));
            widgets::sprite(list, sector, pivot, sc, angle(a[0]), xna("Red"));
            widgets::sprite(list, sector, pivot, sc, PI + angle(o[1]), xna("Orange"));
            widgets::sprite(list, sector, pivot, sc, PI + angle(a[1]), xna("Red"));
            list.clip(outer);
        }
    }
    widgets::sprite(list, meter, pos, [k, k], 0.0, Color::WHITE);
    if let Some(p) = &s.pointer {
        let v = (value / 100.0).clamp(0.0, 1.0);
        widgets::sprite(
            list,
            p,
            pivot,
            [k, k],
            -SECTOR_HALF_ANGLE + 2.0 * SECTOR_HALF_ANGLE * v,
            Color::WHITE,
        );
    }
    if clip {
        list.clip(None);
    }
}

/// The light and button conditions of §5.3.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ReactorLights {
    /// Critical heat light.
    pub critical_heat: bool,
    /// Critical low temperature light.
    pub critical_low: bool,
    /// Critical output light.
    pub critical_output: bool,
    /// Buttons: LowTemp, LowOutput, LowFuel, Meltdown, Overheating,
    /// HighOutput, FuelOut, SCRAM.
    pub buttons: [bool; 8],
}

impl ReactorLights {
    /// Evaluates every condition; `phase` = blink phase on and power on.
    pub fn compute(m: &ReactorModel, phase: bool) -> Self {
        let t = m.temperature;
        let (out, load) = (m.output, m.load);
        let meltdown = m.meltdown_timer > 0.5 * m.meltdown_delay || (m.condition <= 0.0 && phase);
        Self {
            critical_heat: phase && t > m.allowed_temperature[1],
            critical_low: phase && t < m.allowed_temperature[0],
            critical_output: phase && out > 1.5 * load,
            buttons: [
                phase && t < m.optimal_temperature[0],
                phase && out < 0.9 * load,
                phase && m.previous_fuel < m.fission_rate,
                meltdown,
                phase && t > m.optimal_temperature[1],
                phase && out > 1.1 * load,
                phase && m.previous_fuel < m.fission_rate * 0.01,
                t > 0.1 && !m.power_on,
            ],
        }
    }
}
