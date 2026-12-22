// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The navigation terminal's steering interface: the steering control box
//! (manual / autopilot switch, lights, maintain-position and destination
//! radio boxes), the status box (descent velocity, velocity, depth) and
//! the docking box. The steering graphics and mouse steering live inside
//! the sonar view (`sonar.rs`). Rules: `docs/specs/machine-interfaces.md`
//! §6.3–§6.5.

use super::frame::{item_frame_margin, item_frame_offset, limit_string, normalize};
use super::model::{LevelEnd, SteeringAction, SteeringDestination, SteeringModel};
use super::widgets::{indicator, light, named};
use super::{Ctx, MachineAction};
use crate::color::Color;
use crate::hud::inventory::HudTexts;
use crate::rect::{Anchor, ScaleBasis};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

// Matches original behaviour: machine-interfaces.md §6.2–§6.4 box sizes.
const BOX_W: f32 = 0.33;
const BOX_H: f32 = 0.32;
const DOCK_BUTTON_SPRITE: [f32; 2] = [149.0, 52.0];
/// Nudge distance at zoom 1 (px, §6.5).
const NUDGE: f32 = 500.0;
/// Directions of the nudge buttons (up, down, left, right; y up).
const NUDGE_DIRECTIONS: [[f32; 2]; 4] = [[0.0, 1.0], [0.0, -1.0], [-1.0, 0.0], [1.0, 0.0]];
/// The radio boxes' destinations, top to bottom.
const DESTINATIONS: [SteeringDestination; 3] = [
    SteeringDestination::Maintain,
    SteeringDestination::Level(LevelEnd::Start),
    SteeringDestination::Level(LevelEnd::End),
];

/// Built steering interface.
#[derive(Debug, Clone)]
pub struct SteeringUi {
    component: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    control: NodeId,
    switch: NodeId,
    manual_light: NodeId,
    auto_light: NodeId,
    radios: [NodeId; 3],
    status: NodeId,
    values: [NodeId; 3],
    docking: NodeId,
    dock_button: NodeId,
    nudges: [NodeId; 4],
    last: Option<(bool, bool)>,
    /// Dock / undock button texts and which one is shown.
    dock_texts: [String; 2],
    undock_shown: bool,
}

/// A box of the steering frame with its padded content area (§6.2).
fn boxed(ui: &mut Ui, frame: NodeId, layout: Layout, style: StyleRef<'_>) -> (NodeId, NodeId) {
    let b = ui.frame(Some(frame), layout, style);
    ui.recompute();
    let r = ui.rect(b);
    let m = item_frame_margin(ui);
    let o = item_frame_offset(ui);
    let padded = ui.frame(
        Some(b),
        Layout::abs(r.w - m[0], r.h - m[1])
            .anchor(Anchor::Center)
            .offset(o[0], o[1]),
        StyleRef::None,
    );
    ui.set_focusable(padded, false);
    (b, padded)
}

impl SteeringUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        match id {
            "steeringmodeswitch" => Some(self.switch),
            "maintainpostickbox" => Some(self.radios[0]),
            _ => None,
        }
    }

    /// Builds the contents (§6.3–§6.4).
    #[allow(clippy::too_many_lines)]
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        component: usize,
        m: &SteeringModel,
        texts: &dyn HudTexts,
    ) -> Self {
        let t = |k: &str| super::text(texts, k);
        // Steering control box: centre right, 1 − 2 × 0.32 high.
        let (control, padded) = boxed(
            ui,
            frame,
            Layout::rel(BOX_W, 1.0 - 2.0 * BOX_H).anchor(Anchor::CenterRight),
            StyleRef::Named("ItemUI"),
        );
        let mode = ui.frame(Some(padded), Layout::rel(1.0, 0.4), StyleRef::None);
        ui.set_focusable(mode, false);
        let switch = ui.button(
            Some(mode),
            Layout::rel(0.2, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Named("SwitchVertical"),
        );
        ui.set_click_sound(switch, UiSound::UiSwitch);
        let right = ui.frame(
            Some(mode),
            Layout::rel(0.8, 0.8)
                .anchor(Anchor::CenterLeft)
                .rel_offset(0.2, 0.0),
            StyleRef::None,
        );
        ui.set_focusable(right, false);
        let manual_light = indicator(
            ui,
            right,
            Layout::rel(1.0, 0.45),
            &t("SteeringManual"),
            "IndicatorLightRedSmall",
        );
        let auto_light = indicator(
            ui,
            right,
            Layout::rel(1.0, 0.45).anchor(Anchor::BottomLeft),
            &t("SteeringAutoPilot"),
            "IndicatorLightRedSmall",
        );
        for l in [manual_light, auto_light] {
            ui.set_enabled(l, false);
        }
        let ap_box = ui.frame(
            Some(padded),
            Layout::rel(0.75, 0.62).anchor(Anchor::BottomCenter),
            StyleRef::Named("OutlineFrame"),
        );
        let ap = ui.frame(
            Some(ap_box),
            Layout::rel(0.92, 0.88).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(ap, false);
        ui.recompute();
        let ap_rect = ui.rect(ap);
        let limit = (0.75 * ap_rect.w as f32) as i32 as f32;
        let max_h = ap_rect.h / 3;
        let names = [
            t("SteeringMaintainPos"),
            m.level_names[0].clone().unwrap_or_default(),
            m.level_names[1]
                .clone()
                .filter(|_| !m.outpost_level)
                .unwrap_or_default(),
        ];
        let mut radios = Vec::new();
        for (k, anchor) in [Anchor::TopCenter, Anchor::Center, Anchor::BottomCenter]
            .into_iter()
            .enumerate()
        {
            let r = ui.tick_box(
                Some(ap),
                Layout::rel(1.0, 0.333)
                    .anchor(anchor)
                    .limits([0, 0], [i32::MAX, max_h.max(1)]),
                "",
                StyleRef::Named("GUIRadioButton"),
            );
            if let Some(l) = ui.tick_box_label(r) {
                ui.set_text_options(l, Some("SmallFont"), false, None);
                ui.set_auto_scale(l, false, true);
                let font = ui.font("SmallFont");
                let text = match font {
                    Some(f) => {
                        let renderer = ui.text_renderer();
                        limit_string(&names[k], limit, &mut |s| {
                            renderer.measure(&f, s).map_or(0.0, |m| m.0)
                        })
                    }
                    None => names[k].clone(),
                };
                ui.set_text(l, &text);
            }
            radios.push(r);
        }
        // The end destination shows only with an end location.
        ui.set_visible(radios[2], m.level_names[1].is_some());
        let labels: Vec<NodeId> = radios
            .iter()
            .filter_map(|r| ui.tick_box_label(*r))
            .collect();
        normalize(ui, &labels);
        let light_labels: Vec<NodeId> = [manual_light, auto_light]
            .iter()
            .filter_map(|l| ui.tick_box_label(*l))
            .collect();
        normalize(ui, &light_labels);

        // Status box: bottom right, 2.5 % in from the right edge.
        let (status, spad) = boxed(
            ui,
            frame,
            Layout::rel(BOX_W, BOX_H)
                .anchor(Anchor::BottomRight)
                .rel_offset(0.025, 0.0),
            StyleRef::Named("ItemUI"),
        );
        let rows = [
            ("DescentVelocity", "KilometersPerHour"),
            ("Velocity", "KilometersPerHour"),
            ("Depth", "Meter"),
        ];
        let mut values = Vec::new();
        let mut columns: [Vec<NodeId>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for (k, (label, unit)) in rows.iter().enumerate() {
            let row = ui.frame(
                Some(spad),
                Layout::rel(1.0, 0.333)
                    .anchor(Anchor::TopCenter)
                    .rel_offset(0.0, [0.0, 0.343, 0.686][k]),
                StyleRef::None,
            );
            ui.set_focusable(row, false);
            let g = ui.group(Some(row), Layout::rel(1.0, 1.0), true, Anchor::CenterLeft);
            ui.set_group(g, 0, 0.01, true);
            let text = t(label);
            let left = ui.text(
                Some(g),
                Layout::rel(0.45, 1.0),
                &text,
                Alignment::CENTER_RIGHT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(left, Some("SubHeadingFont"), text.contains(' '), None);
            ui.set_text_color(
                left,
                named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255)),
            );
            let centre = ui.text(
                Some(g),
                Layout::rel(0.15, 1.0),
                &t(unit),
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(centre, Some("Font"), false, None);
            ui.set_text_padding(centre, [0.0; 4]);
            ui.set_text_color(
                centre,
                named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255)),
            );
            let cell = ui.frame(Some(g), Layout::rel(0.4, 0.8), StyleRef::None);
            ui.set_focusable(cell, false);
            let digital = ui.frame(
                Some(cell),
                Layout::rel(1.0, 1.0),
                StyleRef::Named("DigitalFrameDark"),
            );
            let value = ui.text(
                Some(digital),
                Layout::rel(0.85, 0.85).anchor(Anchor::Center),
                "",
                Alignment::CENTER_RIGHT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(value, Some("DigitalFont"), false, None);
            ui.set_text_color(value, named(ui, "TextColorDark", Color::rgba(0, 0, 0, 230)));
            for id in [left, centre, digital, value] {
                ui.set_focusable(id, false);
            }
            columns[0].push(left);
            columns[1].push(centre);
            columns[2].push(value);
            values.push(value);
        }
        ui.recompute();
        for c in &columns {
            normalize(ui, c);
        }

        // Docking box (§6.4): shown in docking mode instead of the status.
        let docking = ui.frame(
            Some(frame),
            Layout::rel(BOX_W, BOX_H)
                .basis(ScaleBasis::Smallest)
                .anchor(Anchor::BottomRight)
                .rel_offset(0.075, -0.05),
            StyleRef::None,
        );
        ui.set_focusable(docking, false);
        let dock_text = texts
            .text("label.navterminaldock")
            .unwrap_or_else(|| t("captain.dock"));
        let undock_text = texts
            .text("label.navterminalundock")
            .unwrap_or_else(|| t("captain.undock"));
        let dock_button = ui.button(
            Some(docking),
            Layout::rel(0.6, 0.6).anchor(Anchor::Center),
            &dock_text,
            Alignment::CENTER,
            StyleRef::Named("PowerButton"),
        );
        ui.set_text_options(dock_button, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(dock_button, true, false);
        let g = ui.scale().scale;
        let k = 0.6 * g * 1.1;
        let (bw, bh) = (
            (DOCK_BUTTON_SPRITE[0] * k) as i32,
            (DOCK_BUTTON_SPRITE[1] * k) as i32,
        );
        let mut nudges = Vec::new();
        for (style, anchor, size) in [
            ("DockingButtonUp", Anchor::TopCenter, [bw, bh]),
            ("DockingButtonDown", Anchor::BottomCenter, [bw, bh]),
            ("DockingButtonLeft", Anchor::CenterLeft, [bh, bw]),
            ("DockingButtonRight", Anchor::CenterRight, [bh, bw]),
        ] {
            let b = ui.button(
                Some(docking),
                Layout::abs(size[0], size[1]).anchor(anchor),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            nudges.push(b);
        }
        ui.set_visible(docking, false);
        let mut s = Self {
            component,
            control,
            switch,
            manual_light,
            auto_light,
            radios: [radios[0], radios[1], radios[2]],
            status,
            values: [values[0], values[1], values[2]],
            docking,
            dock_button,
            nudges: [nudges[0], nudges[1], nudges[2], nudges[3]],
            last: None,
            dock_texts: [dock_text, undock_text],
            undock_shown: false,
        };
        s.refresh(ui, m, false);
        s
    }

    /// The labels of the steering control box and the docking button.
    #[cfg(test)]
    pub(crate) fn texts(&self, ui: &Ui) -> Vec<(&'static str, NodeId)> {
        let [maintain, start, end] = self.radios;
        [
            ("manual", self.manual_light),
            ("autopilot", self.auto_light),
            ("maintain", maintain),
            ("start", start),
            ("end", end),
            ("dock", self.dock_button),
        ]
        .into_iter()
        .map(|(n, id)| (n, ui.tick_box_label(id).unwrap_or(id)))
        .collect()
    }

    /// Named elements for layout tests.
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        vec![
            ("steering_box", self.control),
            ("steering_switch", self.switch),
            ("manual_light", self.manual_light),
            ("autopilot_light", self.auto_light),
            ("maintain_radio", self.radios[0]),
            ("start_radio", self.radios[1]),
            ("end_radio", self.radios[2]),
            ("status_box", self.status),
            ("docking_box", self.docking),
            ("dock_button", self.dock_button),
            ("nudge_up", self.nudges[0]),
        ]
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut v = vec![self.switch, self.dock_button];
        v.extend(self.radios);
        v.extend(self.nudges);
        v
    }

    /// The enabled states and lights (§6.3), refreshed when the autopilot
    /// flag or `DisableControls` changes.
    fn refresh(&mut self, ui: &mut Ui, m: &SteeringModel, disabled: bool) {
        if self.last == Some((m.autopilot, disabled)) {
            return;
        }
        self.last = Some((m.autopilot, disabled));
        ui.set_selected(self.switch, m.autopilot);
        light(ui, self.auto_light, m.autopilot);
        light(ui, self.manual_light, !m.autopilot);
        ui.set_enabled(self.switch, !disabled);
        for r in self.radios {
            ui.set_enabled(r, !disabled && m.autopilot);
        }
    }

    /// One frame: events, enabled states, radio boxes and the status values.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &SteeringModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let disabled = *ctx.disable_controls || m.disabled;
        let item = ctx.item;
        let k = self.component;
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) if id == self.switch => {
                    ctx.actions.push(MachineAction::Steering(
                        item,
                        k,
                        SteeringAction::Autopilot(!m.autopilot),
                    ));
                }
                UiEvent::Clicked(id) if id == self.dock_button => {
                    ctx.actions.push(MachineAction::Steering(
                        item,
                        k,
                        SteeringAction::ToggleDocking,
                    ));
                }
                // One group: a click on the selected box (toggled off
                // here) changes nothing; the mirroring below ticks it again.
                UiEvent::Toggled(id, true) => {
                    if let Some(i) = self.radios.iter().position(|r| *r == id) {
                        ctx.actions.push(MachineAction::Steering(
                            item,
                            k,
                            SteeringAction::Destination(DESTINATIONS[i]),
                        ));
                    }
                }
                UiEvent::Clicked(id) => {
                    if let Some(i) = self.nudges.iter().position(|n| *n == id) {
                        let by = NUDGE / if m.zoom > 0.0 { m.zoom } else { 1.0 };
                        let d = NUDGE_DIRECTIONS[i];
                        ctx.actions.push(MachineAction::Steering(
                            item,
                            k,
                            SteeringAction::Nudge([d[0] * by, d[1] * by]),
                        ));
                    }
                }
                _ => {}
            }
        }
        self.refresh(ui, m, disabled);
        // Radio boxes mirror the state (one group).
        let selected = [
            m.maintain_pos,
            m.level_selected[0] && !m.maintain_pos,
            m.level_selected[1] && !m.maintain_pos,
        ];
        for (r, on) in self.radios.iter().zip(selected) {
            if ui.ticked(*r) != on {
                ui.set_ticked(*r, on);
            }
        }
        // Status values (§6.4).
        let texts = [
            format!("{:.1}", m.status[0]),
            format!("{:.1}", m.status[1]),
            format!("{}", m.status[2] as i32),
        ];
        for (v, t) in self.values.iter().zip(texts) {
            ui.set_text(*v, &t);
        }
        // §6.4: outside docking mode a docked port shows the undock button.
        let undock = !m.docking_mode && m.docking_undock;
        if undock != self.undock_shown {
            self.undock_shown = undock;
            let text = &self.dock_texts[usize::from(undock)];
            ui.set_text(self.dock_button, text);
        }
        let shown = m.docking_mode || undock;
        ui.set_visible(self.docking, shown);
        ui.set_visible(self.status, !shown);
    }
}
