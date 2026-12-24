// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the windows of all reactors have: the switch of the automatic
//! control, the power button, the fuel window and the help button.
//! Rules: `docs/specs/machine-interfaces.md` §5.2.

use super::frame::{item_frame_margin, item_frame_offset};
use super::widgets::{self, indicator, light, vline};
use crate::UiDrawList;
use crate::hud::character::paint::{style_sprite, ui_sprite};
use crate::rect::Anchor;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiSound};

/// The largest scale of the label over the power button.
const LARGEST_LABEL: f32 = 0.8;
/// Pixels between the lamp and its label.
const LABEL_GAP: i32 = 4;

/// The switch of the automatic control and the power button, with their
/// lights.
#[derive(Debug, Clone, Copy)]
pub(super) struct Switches {
    pub auto_switch: NodeId,
    pub auto_light: NodeId,
    pub power_light: NodeId,
    pub power_button: NodeId,
    /// Around the power button and its light.
    frame: NodeId,
    /// The width of the light's label at its font's size.
    letters: f32,
}

impl Switches {
    /// Builds them as a row of height `row` at the top of a column; the
    /// automatic control's light is at most `lamp` high.
    pub fn build(
        ui: &mut Ui,
        column: NodeId,
        row: i32,
        lamp: i32,
        t: &dyn Fn(&str) -> String,
    ) -> Self {
        let layout = Layout::rel(1.0, 0.25).limits([0, row], [i32::MAX, row]);
        let area = ui.group(Some(column), layout, true, Anchor::CenterLeft);
        ui.set_group(area, 0, 0.02, true);
        vline(ui, area);
        let auto_switch = ui.button(
            Some(area),
            Layout::rel(0.15, 0.9),
            "",
            Alignment::CENTER,
            StyleRef::Named("SwitchVertical"),
        );
        ui.set_click_sound(auto_switch, UiSound::UiSwitch);
        ui.set_enabled(auto_switch, false);
        let auto_light = indicator(
            ui,
            area,
            Layout::rel(0.4, 1.0).limits([0, 0], [i32::MAX, lamp]),
            &t("ReactorAutoTemp").replace(' ', "\n"),
            "IndicatorLightYellow",
        );
        ui.set_focusable(auto_light, false);
        ui.set_tooltip(auto_light, Some(t("ReactorTipAutoTemp")));
        vline(ui, area);
        let power_area = ui.frame(Some(area), Layout::rel(0.4, 1.0), StyleRef::None);
        ui.set_focusable(power_area, false);
        // Ours (user, 2026-12-24): the original squeezes the lamp and its
        // label into the width of the button and onto the upper line of its
        // frame, where nobody can read it. Here the frame is as wide as the
        // label, and all three stand inside it: lamp and label over the
        // button.
        // Their sizes come with the first layout, see `finish`.
        let label = t("PowerLabel");
        let letters = widgets::measure(ui, "SubHeadingFont", &label.to_uppercase());
        let frame = ui.custom(Some(power_area), Layout::abs(1, 1).anchor(Anchor::Center));
        let power_light = indicator(
            ui,
            frame,
            Layout::abs(1, 1).anchor(Anchor::TopCenter),
            &label,
            "IndicatorLightPower",
        );
        ui.set_focusable(power_light, false);
        if let Some(l) = ui.tick_box_label(power_light) {
            ui.set_text_padding(l, [LABEL_GAP as f32, 0.0, 0.0, 0.0]);
        }
        let power_button = ui.button(
            Some(frame),
            Layout::abs(1, 1).anchor(Anchor::BottomCenter),
            "",
            Alignment::CENTER,
            StyleRef::Named("PowerButton"),
        );
        Self {
            auto_switch,
            auto_light,
            power_light,
            power_button,
            frame,
            letters,
        }
    }

    /// Draws the frame of the power button, if `id` is it.
    ///
    /// Its picture is cut for a square: in a wider place its lower border
    /// would be drawn below the place. So it is stretched as a whole.
    pub fn draw(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList) -> bool {
        if id != self.frame {
            return false;
        }
        let style = "PowerButtonFrame";
        let color = ui.resources().styles.style(style).map(|s| s.color);
        if let Some((mut s, color)) = style_sprite(ui, style, State::None).zip(color) {
            (s.slice, s.tile, s.maintain_aspect) = (None, false, false);
            let r = ui.rect(id);
            ui_sprite(ui, list, &s, r, color);
        }
        true
    }

    /// The frame of the power button as high as its row and as wide as the
    /// label.
    fn size_power(&self, ui: &mut Ui) {
        ui.recompute();
        let Some(room) = ui.node_parent(self.frame).map(|p| ui.rect(p)) else {
            return;
        };
        let high = (room.h as f32 * 0.96) as i32;
        let part = |of: f32| (high as f32 * of) as i32;
        let (lamp, edge) = (part(0.28), part(0.1).max(4));
        let left = room.w - 2 * edge - lamp - LABEL_GAP;
        let scale = (left as f32 / self.letters.max(1.0)).min(LARGEST_LABEL);
        let wide = lamp + LABEL_GAP + (self.letters * scale).ceil() as i32 + 2;
        let across = (wide + 2 * edge).max(high).min(room.w);
        ui.set_abs_size(self.frame, [across, high]);
        ui.set_abs_size(self.power_light, [wide, lamp]);
        ui.set_offset(self.power_light, [0, part(0.07)]);
        let side = part(0.56);
        ui.set_abs_size(self.power_button, [side, side]);
        ui.set_offset(self.power_button, [0, part(0.06)]);
        ui.recompute();
    }

    /// After the first layout: the switch is at most 0.4 × its height wide.
    pub fn finish(&self, ui: &mut Ui) {
        let h = ui.rect(self.auto_switch).h;
        ui.set_limits(
            self.auto_switch,
            [0, 0],
            [(h as f32 * 0.4) as i32, i32::MAX],
        );
        self.size_power(ui);
    }

    /// Shows what is on.
    pub fn show(&self, ui: &mut Ui, power: bool, automatic: bool) {
        light(ui, self.power_light, power);
        ui.set_selected(self.auto_switch, automatic);
        ui.set_enabled(self.auto_switch, power);
        light(ui, self.auto_light, automatic && power);
    }
}

/// The window for the fuel, to the left of the frame: it and the place of
/// its slots.
pub(super) fn fuel_window(ui: &mut Ui, frame: NodeId) -> (NodeId, NodeId) {
    let (margin, off) = (item_frame_margin(ui), item_frame_offset(ui));
    let window = ui.frame(
        Some(frame),
        Layout::rel(0.1, 0.75)
            .anchor(Anchor::TopLeft)
            .pivot(Anchor::TopRight)
            .rel_offset(-0.02, 0.0)
            .limits([85, 220], [i32::MAX, i32::MAX]),
        StyleRef::Named("ItemUI"),
    );
    ui.recompute();
    let r = ui.rect(window);
    let inner = ui.group(
        Some(window),
        Layout::abs(r.w - margin[0], r.h - margin[1])
            .anchor(Anchor::Center)
            .offset(off[0], off[1]),
        false,
        Anchor::TopCenter,
    );
    ui.set_group(inner, 0, 0.0, true);
    let slots = ui.custom(Some(inner), Layout::rel(1.0, 0.9));
    (window, slots)
}

/// The button of the infographic, in the corner of the frame.
pub(super) fn help_button(ui: &mut Ui, frame: NodeId) -> NodeId {
    let side = (item_frame_margin(ui)[1] as f32 * 0.4) as i32;
    let id = ui.button(
        Some(frame),
        Layout::abs(side, side)
            .anchor(Anchor::TopRight)
            .offset(side / 4, side / 4)
            .limits([side, side], [i32::MAX, i32::MAX]),
        "",
        Alignment::CENTER,
        StyleRef::Named("HelpIcon"),
    );
    ui.recompute();
    id
}
