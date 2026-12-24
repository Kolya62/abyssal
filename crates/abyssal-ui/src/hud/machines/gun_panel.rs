// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Two devices of Home & Harbor: the control panel of turrets (a knob to
//! turn them, a button to fire, how far they are charged) and the button
//! under a lid that launches the rocket.
//! Rules: `docs/specs/home-harbor/08-devices.md` §5, §6.

use std::f32::consts::{PI, TAU};

use super::widgets::{named, sprite};
use super::{Ctx, MachineAction};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::Icon;
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// How far the knob turns between two of its sounds (rad).
const CLICK: f32 = 0.1;
/// How long the rocket's button stays down before it launches (s).
const LAUNCH_DELAY: f64 = 0.5;
/// How long the background of the rocket's button takes to change (s).
const FADE: f64 = 0.5;
/// How fast the arrow on its lid glows (rad/s).
const GLOW: f64 = 4.0;

/// What the control panel of turrets shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GunPanelModel {
    /// Text above.
    pub label: String,
    /// Text on the button.
    pub button: String,
    /// Where the knob points (degrees, clockwise, 0 is up).
    pub rotation: f32,
    /// The panel has a place for the state of the batteries.
    pub shows_battery: bool,
    /// How far the turrets are charged (0-1), and one of them can fire.
    pub charge: Option<(f32, bool)>,
    /// The button can be pressed.
    pub ready: bool,
    /// The knob and what is behind it.
    pub knob: [Option<Icon>; 2],
}

/// The control panel of turrets.
#[derive(Debug, Clone)]
pub struct GunPanelUi {
    #[cfg(test)]
    label: NodeId,
    knob: NodeId,
    button: NodeId,
    battery: Option<NodeId>,
    /// Where the drawn knob points (rad), and where it clicked last.
    angle: f32,
    clicked: f32,
    held: bool,
}

fn fitted(list: &mut UiDrawList, icon: Option<&Icon>, r: Rect, rotation: f32, color: Color) {
    let Some(icon) = icon else { return };
    let icon = Icon {
        origin: [0.5; 2],
        ..icon.clone()
    };
    let [_, _, w, h] = icon.source;
    let k = (r.w as f32 / w.max(1.0)).min(r.h as f32 / h.max(1.0));
    let centre = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
    sprite(list, &icon, centre, [k, k], rotation, color);
}

/// The shortest way from one angle to another.
fn way(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

impl GunPanelUi {
    /// Builds the contents.
    pub fn build(ui: &mut Ui, frame: NodeId, m: &GunPanelModel) -> Self {
        let column = Layout::rel(0.85, 0.71).anchor(Anchor::Center);
        let column = column.rel_offset(0.0, 0.04);
        let column = ui.group(Some(frame), column, false, Anchor::TopLeft);
        ui.set_group(column, 0, 0.05, true);
        let label = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            &m.label,
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        // One line: a second one would push the battery out of the frame at
        // 1280x720. A long name gets smaller instead.
        ui.set_text_options(label, Some("SubHeadingFont"), false, None);
        ui.recompute();
        // A fifth more than the letters keeps them off the frame and the knob.
        let h = (ui.fit_text_height(label) as f32 * 1.2) as i32;
        ui.set_limits(label, [0, h], [i32::MAX, h]);
        ui.set_auto_scale(label, true, false);
        let row = Layout::rel(1.0, 1.0);
        let row = ui.group(Some(column), row, true, Anchor::CenterLeft);
        ui.set_group(row, 0, 0.05, true);
        let knob = ui.custom(Some(row), Layout::rel(0.4, 1.0));
        ui.set_focusable(knob, true);
        let side = Layout::rel(0.6, 0.75);
        let place = if m.shows_battery {
            Anchor::TopCenter
        } else {
            Anchor::Center
        };
        let side = ui.group(Some(row), side, false, place);
        ui.set_group(side, 0, 0.1, m.shows_battery);
        let button = ui.button(
            Some(side),
            Layout::rel(1.0, 0.5),
            &m.button,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_click_silent(button);
        // A long word of a translation gets smaller, not cut.
        ui.set_auto_scale(button, true, true);
        let battery = m.shows_battery.then(|| {
            let bar = Layout::rel(1.0, 0.3).limits([100, 20], [i32::MAX; 2]);
            ui.progress_bar(Some(side), bar, StyleRef::Named("DeviceProgressBar"))
        });
        ui.recompute();
        let angle = m.rotation.to_radians();
        Self {
            #[cfg(test)]
            label,
            knob,
            button,
            battery,
            angle,
            clicked: angle,
            held: false,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.knob, self.button]
    }

    /// One frame.
    pub fn update(&mut self, ui: &mut Ui, component: usize, m: &GunPanelModel, ctx: &mut Ctx<'_>) {
        ui.set_enabled(self.button, m.ready);
        if let Some(bar) = self.battery {
            ui.set_visible(bar, m.charge.is_some());
            if let Some((rate, any)) = m.charge {
                let green = named(ui, "Green", Color::rgba(154, 213, 163, 255));
                let red = named(ui, "Red", Color::rgba(199, 90, 90, 255));
                ui.set_progress(bar, rate, Some(if any { green } else { red }));
            }
        }
        let held = m.ready && ui.primary_held() && ui.is_pressed(self.button);
        if held && !self.held {
            ui.push_sound(UiSound::Select);
        }
        self.held = held;
        let work = MachineAction::GunPanel(ctx.item, component, held);
        ctx.actions.push(work);
        if ui.primary_held() && ui.mouse_is_on(self.knob) {
            let (r, mouse) = (ui.rect(self.knob), ui.mouse_pos());
            let from = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
            let angle = (mouse[1] - from[1]).atan2(mouse[0] - from[0]) + PI / 2.0;
            let to = angle.rem_euclid(TAU).to_degrees();
            if (to - m.rotation).abs() > 1e-3 {
                let turn = MachineAction::GunPanelTurn(ctx.item, component, to);
                ctx.actions.push(turn);
            }
        }
        // The drawn knob goes half of the way in each 60th of a second.
        let part = 1.0 - 0.5f32.powf(ctx.input.dt * 60.0);
        self.angle += way(self.angle, m.rotation.to_radians()) * part;
        if way(self.clicked, self.angle).abs() > CLICK {
            self.clicked = self.angle;
            let click = MachineAction::DeviceSound(ctx.item, component, DeviceSound::Knob);
            ctx.actions.push(click);
        }
    }

    /// Draws the knob.
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList, m: &GunPanelModel) {
        if id != self.knob {
            return;
        }
        let r = ui.rect(id);
        let light = match (ui.mouse_is_on(id), ui.primary_held()) {
            (true, true) => 150,
            (true, false) => 255,
            _ => 220,
        };
        let [knob, back] = &m.knob;
        fitted(list, back.as_ref(), r, 0.0, Color::WHITE);
        let color = Color::rgba(light, light, light, 255);
        fitted(list, knob.as_ref(), r, self.angle, color);
    }

    /// The blocks with text (layout tests).
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(&'static str, NodeId)> {
        vec![("label", self.label), ("button", self.button)]
    }

    /// The knob and the button (tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        let mut out = vec![("knob", self.knob), ("button", self.button)];
        out.push(("label", self.label));
        out.extend(self.battery.map(|b| ("battery", b)));
        out
    }
}

/// Sounds of these devices that the item's data gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceSound {
    /// The knob of a control panel turns.
    Knob,
    /// The lid of the rocket's button opens.
    Lid,
    /// The rocket's button goes down.
    Press,
    /// The rocket launches.
    Launch,
}

/// What the rocket's button shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LaunchModel {
    /// What it says under the mouse.
    pub tooltip: String,
    /// It was pressed before.
    pub launched: bool,
}

/// The rocket's button.
#[derive(Debug, Clone)]
pub struct LaunchUi {
    back: NodeId,
    button: NodeId,
    open: bool,
    /// When it launches, once pressed.
    pressed: Option<f64>,
}

impl LaunchUi {
    /// Builds the contents; `open`: somebody has opened the lid before.
    pub fn build(ui: &mut Ui, frame: NodeId, m: &LaunchModel, open: bool) -> Self {
        let back = ui.custom(Some(frame), Layout::rel(1.0, 1.0));
        let place = Layout::rel(0.6, 0.6).anchor(Anchor::Center);
        let place = place.basis(ScaleBasis::Smallest);
        let button = ui.custom(Some(frame), place);
        ui.set_focusable(button, true);
        ui.set_tooltip(button, Some(m.tooltip.clone()));
        ui.recompute();
        Self {
            back,
            button,
            open: open || m.launched,
            pressed: None,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.button]
    }

    /// The lid is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// One frame.
    pub fn update(
        &mut self,
        component: usize,
        m: &LaunchModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let (item, time) = (ctx.item, ctx.time);
        let mut sound = |s| {
            ctx.actions
                .push(MachineAction::DeviceSound(item, component, s))
        };
        let on =
            |e: &UiEvent| matches!(e, UiEvent::MouseClicked { on, .. } if *on == Some(self.button));
        if events.iter().any(on) {
            if !self.open {
                self.open = true;
                sound(DeviceSound::Lid);
            } else if self.pressed.is_none() && !m.launched {
                self.pressed = Some(time + LAUNCH_DELAY);
                sound(DeviceSound::Press);
                sound(DeviceSound::Launch);
            }
        }
        // The button is seen going down before the panel closes.
        if self.pressed.is_some_and(|at| time >= at) && !m.launched {
            self.pressed = Some(f64::MAX);
            ctx.actions.push(MachineAction::Launch(item, component));
        }
    }

    /// Draws the background and the button.
    pub fn draw_custom(
        &self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &LaunchModel,
        time: f64,
    ) {
        let r = ui.rect(id);
        let mut draw = |ui: &mut Ui, style: &str, state: State, alpha: f32| {
            let color = Color::rgba(255, 255, 255, (alpha.clamp(0.0, 1.0) * 255.0) as u8);
            let icon = super::widgets::style_icon(ui, style, state);
            fitted(list, icon.as_ref(), r, 0.0, color);
        };
        if id == self.back {
            // Both pictures are whole in the middle of the change, so that
            // nothing shines through.
            let cycle = (time / FADE % 2.0) as f32;
            let x = if cycle < 1.0 { cycle } else { 2.0 - cycle };
            let t = x * x * (3.0 - 2.0 * x);
            draw(ui, "LaunchButtonBackground", State::None, 2.0 * (1.0 - t));
            draw(ui, "LaunchButtonBackgroundAlt", State::None, 2.0 * t);
        } else if id == self.button && !self.open {
            draw(ui, "LaunchButtonClosed", State::None, 1.0);
            let glow = ((time * GLOW).sin() as f32 + 1.0) / 2.0;
            draw(ui, "LaunchButtonClosedGlow", State::None, glow);
        } else if id == self.button {
            let state = match (ui.mouse_is_on(id), ui.primary_held()) {
                _ if m.launched || self.pressed.is_some() => State::Pressed,
                (true, true) => State::Pressed,
                (true, false) => State::Hover,
                _ => State::None,
            };
            draw(ui, "LaunchButton", state, 1.0);
        }
    }

    /// The button (tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        vec![("button", self.button)]
    }
}
