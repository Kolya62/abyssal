// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The window of the singularity reactor (Home & Harbor).
//!
//! Left: three warning lights; the sliders of the feeding and the
//! containment rate; instability as a bar of tiles and a number; the curves
//! of the containment field between the sliders of its amplitude and its
//! offset; the size of the singularity; four warning buttons. Right: the
//! switches, load and output over time, fuel used per minute. Beside it the
//! fuel window; a guide and an infographic. The arrow keys move the field's
//! sliders, the movement keys the others.
//!
//! Rules: `docs/specs/home-harbor/10-singularity.md`.

use super::frame::{item_frame_margin, item_frame_offset, normalize};
use super::reactor_parts::{Switches, fuel_window, help_button};
use super::widgets::{self, gradient, hline, indicator, light, text_setup, vline, xna};
use super::{Ctx, MachineAction, ReactorAction, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, Icon, InvKey};
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::message_box::MessageBox;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, TooltipPlacement, Ui, UiEvent};

/// Points of the curves of load and output, and the time between two (s).
const POINTS: usize = 25;
const EVERY: f32 = 0.25;
/// The curves of the field go up to this.
const FIELD_TOP: f32 = 200.0;
/// What a slider moves per second under a key (%), when running and when
/// crouching.
const KEY: [f32; 3] = [50.0, 200.0, 20.0];
/// Room between the tiles of a bar (px).
const TILE_GAP: f32 = 2.0;

/// Lines of the frames in this window.
const BRASS: Color = Color::rgba(144, 126, 83, 255);
const GREY: Color = Color::rgba(100, 100, 100, 255);
/// A tile that is off.
const DARK: Color = Color::rgba(50, 50, 50, 255);
/// From harmless to dangerous.
const DANGER: [Color; 4] = [
    Color::rgba(52, 126, 56, 255),
    Color::rgba(156, 136, 59, 255),
    Color::rgba(232, 128, 79, 255),
    Color::rgba(255, 0, 0, 255),
];

/// The warning buttons.
const WARNINGS: [&str; 4] = [
    "ReactorWarningStabilizerBroken",
    "ReactorWarningStabilizerDamage",
    "ReactorWarningLowFuel",
    "ReactorWarningOutputLow",
];

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SingularityModel {
    /// Feeding rate and the one it goes to (%).
    pub feeding: [f32; 2],
    /// Containment rate and the one it goes to (%).
    pub containment: [f32; 2],
    /// The most containment the stabilizers allow (%).
    pub most: f32,
    /// Output (kW).
    pub output: f32,
    /// Load of the grid (kW).
    pub load: f32,
    /// It is on.
    pub power_on: bool,
    /// It works on its own.
    pub automatic: bool,
    /// Strength of the singularity (0–100).
    pub strength: f32,
    /// Instability (1: the whole).
    pub instability: f32,
    /// The singularity is getting away.
    pub escaping: bool,
    /// The reactor is about to collapse.
    pub critical: bool,
    /// A stabilizer is broken.
    pub broken_stabilizer: bool,
    /// A stabilizer is dry.
    pub dry_stabilizer: bool,
    /// Fuel there is.
    pub fuel: f32,
    /// Fuel it uses in a minute (%).
    pub fuel_use: f32,
    /// Amplitude (0–1) and offset (−1–1) that are set.
    pub shape: [f32; 2],
    /// How badly the curves match (0–1).
    pub error: f32,
    /// The wanted curve and the own one, the newest point first.
    pub curves: [Vec<f32>; 2],
    /// Time since the last point, as a part of the time between two.
    pub since: f32,
    /// The fuel container.
    pub fuel_inventory: Option<InvKey>,
    /// The picture of a curve's line and of a tile.
    pub sprites: [Option<Icon>; 2],
}

/// The infographic while it is open.
#[derive(Debug, Clone)]
struct Guide {
    /// The covers and the button that closes it.
    nodes: Vec<NodeId>,
    canvas: NodeId,
    close: NodeId,
}

/// The built window.
#[derive(Debug, Clone)]
pub struct SingularityUi {
    frame: NodeId,
    padded: NodeId,
    /// Escaping, critical output, critical condition.
    lights: [NodeId; 3],
    /// Feeding, containment, amplitude, offset.
    sliders: [NodeId; 4],
    blocked: NodeId,
    meters: [NodeId; 2],
    numbers: [NodeId; 2],
    size_label: NodeId,
    field: NodeId,
    warnings: [NodeId; 4],
    switches: Switches,
    lines: [NodeId; 3],
    graph: NodeId,
    fuel_window: NodeId,
    fuel_slots: NodeId,
    fuel_inventory: Option<InvKey>,
    dummies: NodeId,
    help: NodeId,
    guide: Option<Guide>,
    book: Option<MessageBox>,
    /// Texts: load, output, kW, fuel used, the two tool tips of the
    /// containment slider, the book, OK, closing the infographic.
    labels: [String; 9],
    tips: [String; 6],
    timer: f32,
    outputs: [f32; POINTS],
    loads: [f32; POINTS],
}

fn rel(w: f32, h: f32) -> Layout {
    Layout::rel(w, h)
}

fn column(ui: &mut Ui, parent: NodeId, layout: Layout, spacing: f32) -> NodeId {
    let id = ui.group(Some(parent), layout, false, Anchor::TopLeft);
    ui.set_group(id, 0, spacing, true);
    id
}

fn row(ui: &mut Ui, parent: NodeId, layout: Layout, spacing: f32) -> NodeId {
    let id = ui.group(Some(parent), layout, true, Anchor::TopLeft);
    ui.set_group(id, 0, spacing, true);
    id
}

fn bare(ui: &mut Ui, parent: NodeId, layout: Layout) -> NodeId {
    let id = ui.frame(Some(parent), layout, StyleRef::None);
    ui.set_focusable(id, false);
    id
}

fn styled(
    ui: &mut Ui,
    parent: NodeId,
    layout: Layout,
    style: &str,
    color: Option<Color>,
) -> NodeId {
    let id = ui.frame(Some(parent), layout, StyleRef::Named(style));
    if let Some(c) = color {
        ui.set_color(id, c);
    }
    ui.set_focusable(id, false);
    id
}

fn thin(ui: &mut Ui, parent: NodeId, layout: Layout) {
    let layout = layout.limits([0, 1], [i32::MAX, 1]);
    styled(ui, parent, layout, "FlatHorizontalLine", Some(BRASS));
}

/// The value of a slider between its ends, from what it sets: amplitude and
/// offset have their highest value at the top.
fn slot(k: usize, v: f32) -> f32 {
    match k {
        2 => 1.0 - v,
        3 => (1.0 - v) / 2.0,
        _ => v / 100.0,
    }
}

/// What the slider sets at this place.
fn chosen(k: usize, slot: f32) -> ReactorAction {
    match k {
        0 => ReactorAction::SetFission(slot * 100.0),
        1 => ReactorAction::SetContainment(slot * 100.0),
        2 => ReactorAction::SetAmplitude(1.0 - slot),
        _ => ReactorAction::SetOffset(1.0 - 2.0 * slot),
    }
}

/// A bar of tiles with its name on one side and its number on the other;
/// `mirrored`: the number is on the left. Returns bar, number and name.
fn meter(ui: &mut Ui, parent: NodeId, name: &str, color: Color, mirrored: bool) -> [NodeId; 3] {
    let area = bare(ui, parent, rel(1.0, 0.2));
    let area = row(ui, area, rel(0.7, 1.0).anchor(Anchor::Center), 0.02);
    let widths = if mirrored { [0.18, 0.82] } else { [0.82, 0.18] };
    let sides = widths.map(|w| column(ui, area, rel(w, 1.0), 0.0));
    let (bar_side, number_side) = if mirrored {
        (sides[1], sides[0])
    } else {
        (sides[0], sides[1])
    };
    let align = if mirrored {
        Alignment::BOTTOM_LEFT
    } else {
        Alignment::BOTTOM_RIGHT
    };
    let style = StyleRef::Named("GUITextBlock");
    let label = ui.text(Some(bar_side), rel(1.0, 0.5), name, align, style);
    ui.set_text_padding(label, [0.0, 0.0, 0.0, 2.0]);
    ui.set_focusable(label, false);
    ui.set_auto_scale(label, true, false);
    let bar = ui.custom(Some(bar_side), rel(1.0, 0.5));
    ui.set_focusable(bar, false);
    let frame = styled(
        ui,
        number_side,
        rel(1.0, 1.0),
        "InnerFrameBlank",
        Some(GREY),
    );
    let layout = rel(1.0, 1.0).anchor(Anchor::Center);
    let number = ui.text(Some(frame), layout, "100", Alignment::CENTER, style);
    text_setup(ui, number, "LargeFont", false, true, true);
    ui.set_text_padding(number, [0.0; 4]);
    ui.set_text_color(number, color);
    ui.set_focusable(number, false);
    [bar, number, label]
}

impl SingularityUi {
    /// Builds the contents inside `frame`.
    #[allow(clippy::too_many_lines)]
    pub fn build(ui: &mut Ui, frame: NodeId, m: &SingularityModel, texts: &dyn HudTexts) -> Self {
        let t = |k: &str| text(texts, k);
        let g = ui.scale().scale;
        let (margin, off) = (item_frame_margin(ui), item_frame_offset(ui));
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
        let left = column(ui, padded, rel(0.5, 1.0), 0.03);
        let right = column(ui, padded, rel(0.4, 1.0), 0.012);
        ui.set_focusable(right, true);

        // Warning lights.
        let top = ui.group(Some(left), rel(1.0, 0.2), true, Anchor::CenterLeft);
        ui.set_group(top, 0, 0.0, true);
        let highest = [i32::MAX, (50.0 * g) as i32];
        let lights = [
            (
                0.4,
                "ReactorWarningSingularityEscaping",
                "ReactorSingularityEscapingTip",
            ),
            (0.3, "ReactorWarningCriticalOutput", "ReactorOutputTip"),
            (
                0.3,
                "ReactorWarningCriticalCondition",
                "ReactorCriticalConditionTip",
            ),
        ]
        .map(|(w, name, tip)| {
            let layout = rel(w, 1.0).limits([0, 0], highest);
            let id = indicator(ui, top, layout, &t(name), "IndicatorLightRed");
            text_setup(ui, id, "SubHeadingFont", true, true, true);
            ui.set_enabled(id, false);
            ui.set_tooltip(id, Some(t(tip)));
            id
        });
        thin(ui, left, rel(1.0, 0.01));

        // The frame in the middle.
        let area = bare(ui, left, rel(1.0, 1.0));
        let inner = styled(
            ui,
            area,
            rel(0.9, 1.0).anchor(Anchor::Center),
            "InnerFrameBlank",
            Some(BRASS),
        );
        let content = column(ui, inner, rel(0.9, 0.92).anchor(Anchor::TopCenter), 0.03);
        let side = scale_i(40, g);
        let dummies = ui.button(
            Some(inner),
            Layout::abs(side, side)
                .anchor(Anchor::BottomRight)
                .offset(scale_i(5, g), scale_i(5, g)),
            "",
            Alignment::CENTER,
            StyleRef::Named("HelpIcon"),
        );
        ui.set_tooltip(dummies, Some(t("SingularityReactorForDummies.tooltip")));

        // Feeding and containment.
        let rates = bare(ui, content, rel(1.0, 0.15));
        let mut titles = Vec::new();
        let halves = [("ReactorFeedingRate", 0), ("ReactorContainmentRate", 1)].map(|(name, k)| {
            let mut layout = rel(0.49, 1.0);
            if k == 1 {
                layout = layout.anchor(Anchor::TopCenter).pivot(Anchor::TopLeft);
            }
            let half = ui.group(Some(rates), layout, false, Anchor::TopCenter);
            ui.set_group(half, 0, 0.0, true);
            let title = ui.text(
                Some(half),
                rel(0.9, 0.5).anchor(Anchor::TopCenter),
                &t(name),
                Alignment::CENTER,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, title, "SubHeadingFont", false, true, false);
            ui.set_tooltip(title, Some(t(&format!("{name}.tooltip"))));
            titles.push(title);
            let slider = ui.scroll_bar(
                Some(half),
                rel(1.0, 0.3).anchor(Anchor::TopCenter).rel_offset(0.0, 0.1),
                StyleRef::Named("DeviceSlider"),
                true,
                0.15,
                1.0 / 255.0,
            );
            ui.set_enabled(slider, false);
            slider
        });
        let blocked = ui.custom(Some(halves[1]), rel(0.97, 0.5).anchor(Anchor::Center));
        ui.set_focusable(blocked, false);
        thin(ui, content, rel(1.1, 0.01).rel_offset(-0.05, 0.0));

        // Instability, field, size.
        let middle = column(ui, content, rel(1.0, 0.7), 0.0);
        let instability = meter(
            ui,
            middle,
            &t("ReactorInstability"),
            xna("LightSteelBlue"),
            false,
        );
        let field_row = row(ui, middle, rel(1.0, 0.9), 0.0);
        let upright = |ui: &mut Ui, style: &str, at: Anchor| {
            let area = bare(ui, field_row, rel(0.2, 1.0));
            let picture = styled(ui, area, rel(1.0, 0.8).anchor(at), style, None);
            let slider = ui.scroll_bar(
                Some(area),
                rel(0.25, 1.0).anchor(at),
                StyleRef::Named("SmoothDeviceSlider"),
                false,
                0.15,
                1.0 / 255.0,
            );
            ui.set_enabled(slider, false);
            (picture, slider)
        };
        let (amplitude_picture, amplitude) =
            upright(ui, "SingularityAmplitudeSliderFrame", Anchor::CenterRight);
        let field_frame = styled(ui, field_row, rel(1.0, 0.9), "InnerFrameDark", None);
        let field = ui.custom(Some(field_frame), rel(0.85, 0.9).anchor(Anchor::Center));
        let (offset_picture, offset) =
            upright(ui, "SingularityOffsetSliderFrame", Anchor::CenterLeft);
        let size = meter(
            ui,
            middle,
            &t("ReactorSingularitySize"),
            xna("Goldenrod"),
            true,
        );

        // Warning buttons.
        let buttons = row(ui, left, rel(1.0, 0.18), 0.02);
        let warnings = WARNINGS.map(|k| {
            let b = ui.button(
                Some(buttons),
                rel(1.0, 1.0),
                &t(k),
                Alignment::CENTER,
                StyleRef::Named("IndicatorButton"),
            );
            ui.set_text_options(b, Some("SubHeadingFont"), true, None);
            ui.set_auto_scale(b, true, true);
            ui.set_tooltip(b, Some(t(&format!("{k}.tooltip"))));
            b
        });

        // The right column.
        ui.recompute();
        let lamp = ui.rect(lights[2]).h.max(1);
        let switches = Switches::build(ui, right, ui.rect(top).h, lamp, &t);
        hline(ui, right, 0.95);
        let bottom = row(ui, right, rel(1.0, 1.0), 0.02);
        ui.set_focusable(bottom, true);
        vline(ui, bottom);
        let graphs = column(ui, bottom, rel(0.9, 1.0), 0.02);
        let line = |ui: &mut Ui, color: &str, tip: &str| {
            let id = ui.text(
                Some(graphs),
                rel(1.0, 0.15),
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, id, "SubHeadingFont", false, true, false);
            ui.set_text_color(id, xna(color));
            ui.set_tooltip(id, Some(t(tip)));
            id
        };
        let load = line(ui, "LightSteelBlue", "ReactorTipLoad");
        let graph_frame = styled(ui, graphs, rel(1.0, 0.9), "InnerFrameRed", None);
        let graph = ui.custom(Some(graph_frame), rel(0.9, 0.98).anchor(Anchor::Center));
        let output = line(ui, "Goldenrod", "ReactorTipPower");
        // Ours: a line of its own, the original's runs over the output.
        let fuel_use = ui.text(
            Some(graphs),
            rel(1.0, 0.1),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_auto_scale(fuel_use, true, false);
        ui.set_focusable(fuel_use, false);

        let (window, fuel_slots) = fuel_window(ui, frame);
        let help = help_button(ui, frame);
        ui.set_tooltip(help, Some(t("infobutton")));
        switches.finish(ui);
        ui.recompute();
        // The pictures begin beside their sliders.
        for (picture, slider) in [(amplitude_picture, amplitude), (offset_picture, offset)] {
            let w = ui.rect(slider).w;
            ui.set_offset(picture, [w - 10, 0]);
        }
        ui.recompute();
        normalize(ui, &titles);
        // Ours: no word is torn, however long it is.
        ui.fit_words(&lights, 1.0);
        ui.fit_words(&warnings, 0.8);
        normalize(ui, &[instability[2], size[2]]);
        let out = Self {
            frame,
            padded,
            lights,
            sliders: [halves[0], halves[1], amplitude, offset],
            blocked,
            meters: [instability[0], size[0]],
            numbers: [instability[1], size[1]],
            size_label: size[2],
            field,
            warnings,
            switches,
            lines: [load, output, fuel_use],
            graph,
            fuel_window: window,
            fuel_slots,
            fuel_inventory: m.fuel_inventory,
            dummies,
            help,
            guide: None,
            book: None,
            labels: [
                t("ReactorLoad"),
                t("ReactorOutput"),
                t("kilowatt"),
                t("ReactorFuelUsage"),
                t("ReactorContainmentRate.tooltip"),
                t("ReactorContainmentRate.limited.tooltip"),
                t("SingularityReactorForDummies"),
                t("OK"),
                t("closeinfographic"),
            ],
            tips: [
                "feedingrate",
                "containmentrate",
                "power",
                "containmentfield",
                "singularitysize",
                "stabilizers",
            ]
            .map(|k| t(&format!("infographic.reactor.{k}"))),
            timer: 0.0,
            outputs: [0.0; POINTS],
            loads: [0.0; POINTS],
        };
        out.show(ui, m);
        out
    }

    /// The component a `UIHighlightAction` names.
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        match id {
            "autotempswitch" => Some(self.switches.auto_switch),
            "powerbutton" => Some(self.switches.power_button),
            "closebutton" => self.guide.as_ref().map(|g| g.close),
            _ => None,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut out = self.sliders.to_vec();
        out.extend([
            self.switches.auto_switch,
            self.switches.power_button,
            self.help,
            self.dummies,
        ]);
        out.extend(self.guide.as_ref().map(|g| g.close));
        out.extend(self.book.as_ref().map(MessageBox::inner));
        out
    }

    /// The place of the fuel.
    pub fn embedded(&self, ui: &Ui) -> Option<(InvKey, Rect)> {
        Some((self.fuel_inventory?, ui.rect(self.fuel_slots)))
    }

    /// The infographic is open.
    pub(crate) fn infographic_shown(&self) -> bool {
        self.guide.is_some()
    }

    /// The buttons that open the guide and the infographic.
    pub(crate) fn guide_buttons(&self) -> [NodeId; 2] {
        [self.dummies, self.help]
    }

    /// Named components (tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        let mut out = vec![
            ("padded", self.padded),
            ("feeding", self.sliders[0]),
            ("containment", self.sliders[1]),
            ("amplitude", self.sliders[2]),
            ("offset", self.sliders[3]),
            ("field", self.field),
            ("graph", self.graph),
            ("instability", self.meters[0]),
            ("size", self.meters[1]),
            ("dummies", self.dummies),
            ("help", self.help),
            ("fuel", self.fuel_slots),
            ("power_button", self.switches.power_button),
            ("power_light", self.switches.power_light),
        ];
        out.extend(self.guide.as_ref().map(|g| ("close", g.close)));
        out
    }

    /// Problems of the open guide (tests).
    #[cfg(test)]
    pub(crate) fn book_problems(&self, ui: &Ui) -> Option<Vec<String>> {
        Some(self.book.as_ref()?.layout_problems(ui))
    }

    /// What a slider shows: what it goes to while it can be moved, else what
    /// is.
    fn places(m: &SingularityModel) -> [f32; 4] {
        let feeding = m.feeding[usize::from(m.power_on && !m.automatic)];
        let containment = m.containment[usize::from(m.power_on)];
        [
            slot(0, feeding),
            slot(1, containment),
            slot(2, m.shape[0]),
            slot(3, m.shape[1]),
        ]
    }

    fn show(&self, ui: &mut Ui, m: &SingularityModel) {
        self.switches.show(ui, m.power_on, m.automatic);
        let manual = m.power_on && !m.automatic;
        let can = [manual, m.power_on, manual, manual];
        for ((s, can), at) in self.sliders.iter().zip(can).zip(Self::places(m)) {
            ui.set_enabled(*s, can);
            if !ui.scroll_dragging(*s) && (ui.scroll_value(*s) - at).abs() > 1e-4 {
                ui.set_scroll_value(*s, at);
            }
        }
        let limited = m.most < 100.0;
        let tip = &self.labels[if limited { 5 } else { 4 }];
        ui.set_tooltip(self.sliders[1], Some(tip.clone()));
    }

    /// One frame.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui,
        m: &SingularityModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let item = ctx.item;
        let mut act = |a: ReactorAction| ctx.actions.push(MachineAction::Reactor(item, a));
        act(ReactorAction::KeepActive);
        if let Some(b) = self.book.take() {
            if b.clicked(events).is_some() {
                b.close(ui);
            } else {
                self.book = Some(b);
            }
        }
        for ev in events {
            match *ev {
                UiEvent::Moved(id, v) => {
                    if let Some(k) = self.sliders.iter().position(|s| *s == id)
                        && m.power_on
                        && (k == 1 || !m.automatic)
                    {
                        act(chosen(k, v));
                    }
                }
                UiEvent::Clicked(id) if id == self.switches.power_button => {
                    act(ReactorAction::TogglePower);
                }
                UiEvent::Clicked(id) if id == self.switches.auto_switch => {
                    act(ReactorAction::ToggleAutoTemp);
                }
                UiEvent::Clicked(id) if id == self.help => self.open_guide(ui),
                UiEvent::Clicked(id) if self.guide.as_ref().is_some_and(|g| g.close == id) => {
                    if let Some(g) = self.guide.take() {
                        g.nodes.into_iter().for_each(|n| ui.remove(n));
                    }
                }
                UiEvent::Clicked(id) if id == self.dummies && self.book.is_none() => {
                    let ok = [self.labels[7].clone()];
                    self.book = Some(MessageBox::build(ui, "", &self.labels[6], &ok, None));
                }
                _ => {}
            }
        }

        // Keys, while the mouse is over the window.
        if ui.rect(self.padded).contains(ctx.input.mouse) {
            *ctx.disable_controls = true;
            if m.power_on && !m.automatic {
                let k = ctx.input.keys;
                let rate = KEY[if k.run { 1 } else { 2 * usize::from(k.crouch) }];
                let step = rate * ctx.input.dt / 100.0;
                let [l, r, u, d] = k.arrows;
                let axis = |plus: bool, minus: bool| f32::from(plus) - f32::from(minus);
                let by = [
                    axis(k.right && !r, k.left && !l),
                    axis(k.up && !u, k.down && !d),
                    axis(r, l) * 2.0,
                    axis(d, u) * 2.0,
                ];
                for (i, at) in Self::places(m).into_iter().enumerate() {
                    if by[i] != 0.0 && !ui.scroll_dragging(self.sliders[i]) {
                        let at = (at + by[i] * step).clamp(0.0, 1.0);
                        ctx.actions
                            .push(MachineAction::Reactor(item, chosen(i, at)));
                    }
                }
            }
        }
        self.show(ui, m);

        self.timer += ctx.input.dt;
        if self.timer > EVERY {
            self.timer = 0.0;
            for (list, v) in [(&mut self.outputs, m.output), (&mut self.loads, m.load)] {
                list.rotate_right(1);
                list[0] = v;
            }
        }
        let blink = ctx.time % 0.5 < 0.25 && m.power_on;
        for (id, on) in
            self.lights
                .into_iter()
                .zip([m.escaping, m.output > m.load * 1.5, m.critical])
        {
            light(ui, id, on && blink);
        }
        for (id, on) in self.warnings.into_iter().zip([
            m.broken_stabilizer,
            m.dry_stabilizer,
            m.fuel < m.feeding[0],
            m.fuel < m.feeding[0] * 0.01,
        ]) {
            ui.set_selected(id, on && blink);
        }
        for (id, part) in self
            .numbers
            .into_iter()
            .zip([m.instability, m.strength / 100.0])
        {
            ui.set_text(id, &format!("{}", (part * 100.0) as i32));
            let k = (part * DANGER.len() as f32).max(0.0) as usize;
            ui.set_text_color(id, DANGER[k.min(DANGER.len() - 1)]);
        }
        let kw = |s: &str, v: f32| s.replace("[kw]", &(v as i32).to_string());
        let used = self.labels[3].replace("[amount]", &format!("{:.1}", m.fuel_use));
        for (id, line) in self.lines.into_iter().zip([
            format!("{} {}", kw(&self.labels[0], m.load), self.labels[2]),
            format!("{} {}", kw(&self.labels[1], m.output), self.labels[2]),
            used,
        ]) {
            ui.set_text(id, &line);
        }
    }

    /// Opens the infographic: everything goes dark, arrows and tool tips
    /// tell what is what.
    pub(crate) fn open_guide(&mut self, ui: &mut Ui) {
        if self.guide.is_some() {
            return;
        }
        let g = ui.scale().scale;
        let (fr, fuel) = (ui.rect(self.frame), ui.rect(self.fuel_window));
        let dark = Color::rgba(0, 0, 0, 191);
        let mut nodes = Vec::new();
        for layout in [
            rel(1.0, 1.0),
            Layout::abs(fuel.w, fuel.h).offset(fuel.x - fr.x, fuel.y - fr.y),
        ] {
            let cover = ui.frame(Some(self.frame), layout, StyleRef::None);
            ui.set_color(cover, dark);
            ui.set_focusable(cover, false);
            nodes.push(cover);
        }
        let canvas = ui.custom(Some(self.frame), rel(1.0, 1.0));
        ui.set_focusable(canvas, false);
        nodes.push(canvas);
        let close = ui.button(
            Some(self.frame),
            Layout::abs(scale_i(200, g), scale_i(50, g))
                .anchor(Anchor::TopRight)
                .pivot(Anchor::BottomRight)
                .offset(0, -scale_i(50, g)),
            &self.labels[8],
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(close, true, false);
        nodes.push(close);
        ui.recompute();
        self.guide = Some(Guide {
            nodes,
            canvas,
            close,
        });
    }

    /// The arrows of the infographic and what they say.
    fn draw_guide(&self, ui: &mut Ui, list: &mut UiDrawList) {
        use Anchor::{BottomCenter, BottomLeft, BottomRight, CenterLeft, CenterRight, TopCenter};
        let side = scale_i(70, ui.scale().scale);
        let straight = widgets::style_icon(ui, "InfographicArrow", State::None);
        let curved = widgets::style_icon(ui, "InfographicArrowCurved", State::None);
        let arrow = |list: &mut UiDrawList, at: [i32; 2], icon: &Option<Icon>, turned: f32| {
            let Some(i) = icon else { return };
            let k = side as f32 / i.source[2].max(i.source[3]);
            let middle = [at[0], at[1]].map(|v| v as f32 + side as f32 / 2.0);
            widgets::sprite(list, i, middle, [k, k], turned, Color::WHITE);
        };
        // Beside the fuel, to the left of it.
        let fuel = ui.rect(self.fuel_window);
        arrow(list, [fuel.x - side, fuel.y], &curved, std::f32::consts::PI);
        let quarter = std::f32::consts::FRAC_PI_2;
        let targets = [
            // Where the arrow stands at its target, how it is turned, and
            // where the tool tip stands at the arrow.
            (self.sliders[0], TopCenter, 2.0, BottomRight, TopCenter),
            (self.sliders[1], TopCenter, 2.0, BottomLeft, TopCenter),
            (
                self.switches.power_button,
                BottomCenter,
                0.0,
                TopCenter,
                BottomCenter,
            ),
            (self.sliders[3], CenterRight, 3.0, CenterLeft, CenterRight),
            (self.size_label, BottomCenter, 0.0, TopCenter, BottomCenter),
            (self.warnings[0], BottomCenter, 0.0, TopCenter, BottomCenter),
        ];
        let mut tips = Vec::new();
        for (k, (target, at, turns, own, there)) in targets.into_iter().enumerate() {
            let p = at.point(ui.rect(target));
            let at = match at {
                TopCenter => [p[0] - side / 2, p[1] - side],
                CenterRight => [p[0], p[1] - side / 2],
                _ => [p[0] - side / 2, p[1]],
            };
            arrow(list, at, &straight, turns * quarter);
            let r = Rect::new(at[0], at[1], side, side);
            tips.push((r, &self.tips[k], TooltipPlacement::At(own, there)));
        }
        for (r, tip, place) in tips {
            ui.draw_tooltip_at(list, r, tip, place);
        }
    }

    /// Draws the bars, the curves and the infographic.
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &SingularityModel,
    ) {
        if self.switches.draw(ui, id, list) {
            return;
        }
        let r = ui.rect(id);
        let [line, tile] = &m.sprites;
        if id == self.meters[0] {
            bar(list, r, tile.as_ref(), m.instability);
        } else if id == self.meters[1] {
            bar(list, r, tile.as_ref(), m.strength / 100.0);
        } else if id == self.blocked {
            let free = (m.most / 100.0).clamp(0.0, 1.0);
            if free < 1.0 {
                let red = widgets::named(ui, "Red", Color::rgba(245, 105, 105, 255));
                let x = (r.x as f32 + r.w as f32 * free).trunc();
                let w = (r.w as f32 * (1.0 - free)).trunc();
                let at = [x, r.y as f32, w, r.h as f32];
                list.rect(at, red.mul_alpha(0.7).to_f32());
            }
        } else if id == self.field {
            self.draw_field(ui, list, m);
        } else if id == self.graph {
            let area = drawn(ui, r);
            let most = self.loads.iter().copied().fold(10_000.0, f32::max);
            let part = self.timer / EVERY;
            for (values, color) in [
                (&self.outputs, "Goldenrod"),
                (&self.loads, "LightSteelBlue"),
            ] {
                let color = xna(color);
                let look = (line.as_ref(), 5.0);
                curve(list, area, values, most, part, look, &|_| color);
            }
        } else if self.guide.as_ref().is_some_and(|g| g.canvas == id) {
            self.draw_guide(ui, list);
        }
    }

    fn draw_field(&self, ui: &Ui, list: &mut UiDrawList, m: &SingularityModel) {
        let area = drawn(ui, ui.rect(self.field));
        let [x, y, w, h] = area;
        let steps = [
            xna("LightGreen"),
            xna("Green"),
            xna("Yellow"),
            xna("Orange"),
            xna("Red"),
        ];
        let state = gradient(&steps, m.error);
        // Where the own curve can be.
        let middle = y + h / 2.0 - m.shape[1] * 0.5 * h / 2.0;
        let high = (h / 2.0 * m.shape[0]).max(2.0);
        let band = [x, (middle - high / 2.0).trunc(), w, high.trunc()];
        list.rect(band, state.mul_alpha(0.15).to_f32());
        let half = x + (w / 2.0).trunc();
        widgets::line(
            list,
            None,
            [half, y],
            [half, y + h],
            1.0,
            state.mul_alpha(0.5),
        );
        let [wanted, own] = &m.curves;
        let line = m.sprites[0].as_ref();
        let behind = wanted.len().saturating_sub(own.len());
        let pale = xna("LightGray").mul_alpha(0.25);
        let match_color = |i: usize| match i.checked_sub(behind).and_then(|k| own.get(k)) {
            Some(o) => gradient(&steps, (wanted[i] - o).abs() / 50.0),
            None => pale,
        };
        curve(
            list,
            area,
            wanted,
            FIELD_TOP,
            m.since,
            (line, 5.0),
            &match_color,
        );
        let green = xna("Green");
        let area = [x, y, (w / 2.0).trunc(), h];
        curve(list, area, own, FIELD_TOP, m.since, (line, 2.0), &|_| green);
    }
}

/// The part of a graph's rectangle that is drawn on.
fn drawn(ui: &Ui, r: Rect) -> [f32; 4] {
    let low = scale_i(5, ui.scale().y_scale);
    [r.x as f32, r.y as f32, r.w as f32, (r.h - low) as f32]
}

/// A bar of tiles, lit up to `fill` (0–1).
fn bar(list: &mut UiDrawList, r: Rect, tile: Option<&Icon>, fill: f32) {
    let Some(tile) = tile else { return };
    let [_, _, tw, th] = tile.source;
    let (w, h) = (r.w as f32, r.h as f32);
    let count = ((w + TILE_GAP) / (tw * h / th + TILE_GAP)).floor().max(1.0);
    let k = (w - TILE_GAP * (count - 1.0)) / (count * tw);
    for i in 0..count as usize {
        let x = i as f32 * (tw * k + TILE_GAP);
        let lit = x + tw * k <= w * fill + 0.5;
        let step = (x / w * DANGER.len() as f32) as usize;
        let color = if lit {
            DANGER[step.min(DANGER.len() - 1)]
        } else {
            DARK
        };
        let at = [
            r.x as f32 + x + tile.origin[0] * tw * k,
            r.y as f32 + h / 2.0 + (tile.origin[1] - 0.5) * th * k,
        ];
        widgets::sprite(list, tile, at, [k, k], 0.0, color);
    }
}

/// A curve that runs to the left; `values` are the newest first, `part` is
/// how much of the time until the next has passed.
fn curve(
    list: &mut UiDrawList,
    area: [f32; 4],
    values: &[f32],
    most: f32,
    part: f32,
    (icon, width): (Option<&Icon>, f32),
    color: &dyn Fn(usize) -> Color,
) {
    let n = values.len();
    if n < 3 {
        return;
    }
    let [x, y, w, h] = area;
    list.clip(Some(area));
    let step = w / (n - 2) as f32;
    let height = |v: f32| y + h - v / most * h;
    let mut last = [
        x + w,
        height(values[1] + (values[0] - values[1]) * part.clamp(0.0, 1.0)),
    ];
    for (i, v) in values.iter().enumerate().skip(1) {
        let p = [x + w - (part - 1.0 + i as f32) * step, height(*v)];
        widgets::line(list, icon, last, p, width, color(i));
        last = p;
    }
    list.clip(None);
}
