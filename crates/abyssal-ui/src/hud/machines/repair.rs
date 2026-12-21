// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The repair interface of a `Repairable` component: header, description,
//! required skills, the condition bar with the quick-time slider, and the
//! Repair, Sabotage and Tinker buttons.
//! Rules: `docs/specs/repair.md` §7.6, §8; frame and opening:
//! `docs/specs/machine-interfaces.md` §14.

use super::frame::label_value;
use super::widgets::{gradient, measure, named, scaled, text_setup, xna};
use super::{Ctx, MachineAction, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::HudTexts;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

// Matches original behaviour: the interface layout and the quick-time
// slider (repair.md §8).
const GROUP_SIZE: [f32; 2] = [0.8, 0.75];
const GROUP_SPACING: f32 = 0.05;
const HEADER: f32 = 0.15;
const BAR_ROW: f32 = 0.2;
const BAR_ROW_SPACING: f32 = 0.02;
const BUTTON_MIN_WIDTH: f32 = 1.2;
const EXTRA_ROW_SPACING: f32 = 5.0;
/// The quick-time cooldown (s, §7.6): the bar's flash runs over it.
const QTE_COOLDOWN: f32 = 0.5;
const BAR_WIDTH: f32 = 0.6;
const BUTTON_WIDTH: f32 = 0.4;
const EXTRA_ROW: f32 = 0.15;
const SLIDER_WIDTH: f32 = 2.0;
const SLIDER_EXTRA_HEIGHT: f32 = 10.0;
/// "Repairing" dots per second.
const DOT_RATE: f64 = 2.0;

/// A repair action as the interface knows it (`repair.md` §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepairUiAction {
    /// Nothing runs.
    #[default]
    None,
    /// Repair.
    Repair,
    /// Sabotage.
    Sabotage,
    /// Tinker.
    Tinker,
}

/// What the interface asks the client to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairRequest {
    /// Start an action (a button released, §7.2).
    Start(RepairUiAction),
    /// The repair button pressed down while repairing: a quick-time press
    /// (§7.6; the client decides success from its slider).
    QuickTimePress,
}

/// One required skill line.
#[derive(Debug, Clone, PartialEq)]
pub struct RepairSkillLine {
    /// Skill display name (`SkillName.<id>`).
    pub name: String,
    /// Required level (already × the skill multiplier, rounded).
    pub required: i32,
    /// The unrounded level × multiplier (red below it).
    pub required_exact: f32,
    /// The viewer's level.
    pub level: f32,
}

/// The client's quick-time slider state (§7.6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuickTimeView {
    /// Slider position 0…1 along the bar (`t ÷ 0.5`).
    pub position: f32,
    /// Cooldown left after a press (s, 0 = none).
    pub cooldown: f32,
    /// The last press succeeded (flash colour during the cooldown).
    pub last_success: bool,
}

impl Default for QuickTimeView {
    /// At rest: the right end of the bar, no cooldown.
    fn default() -> Self {
        Self {
            position: 1.0,
            cooldown: 0.0,
            last_success: false,
        }
    }
}

/// A `Repairable` for its interface (§8).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RepairModel {
    /// Title (resolved `header`).
    pub header: String,
    /// Description text (resolved).
    pub description: String,
    /// Required skills.
    pub skills: Vec<RepairSkillLine>,
    /// Condition `c`.
    pub condition: f32,
    /// Max condition `M`.
    pub max_condition: f32,
    /// Default max condition `M ÷ m`.
    pub default_max: f32,
    /// The current fixer's action (`None` without a fixer).
    pub action: RepairUiAction,
    /// The viewer is the fixer.
    pub viewer_is_fixer: bool,
    /// The viewer is a traitor.
    pub traitor: bool,
    /// The item is tinkerable for the viewer.
    pub tinkerable: bool,
    /// The viewer can tinker now.
    pub can_tinker: bool,
    /// `MinSabotageCondition` (percent).
    pub min_sabotage_condition: f32,
    /// The slider (`None`: at rest).
    pub quick_time: Option<QuickTimeView>,
}

impl RepairModel {
    /// Bar fill `c ÷ (M ÷ m)` (above 1 after a boosted repair).
    pub fn fill(&self) -> f32 {
        if self.default_max > 0.0 {
            self.condition / self.default_max
        } else {
            0.0
        }
    }

    /// Condition percentage relative to the default max.
    pub fn percent(&self) -> f32 {
        self.fill() * 100.0
    }

    fn full(&self) -> bool {
        self.condition >= self.max_condition
    }

    fn viewer_action(&self) -> RepairUiAction {
        if self.viewer_is_fixer {
            self.action
        } else {
            RepairUiAction::None
        }
    }

    /// The Repair button is enabled: no action runs or the viewer is the
    /// fixer, and the item is not full (§8).
    pub fn repair_enabled(&self) -> bool {
        (self.action == RepairUiAction::None || self.viewer_is_fixer) && !self.full()
    }

    /// The Sabotage button: (visible, enabled) — traitors only; enabled
    /// when no action runs (or the viewer runs another one) and the
    /// percentage is above the sabotage minimum (§8).
    pub fn sabotage_state(&self) -> (bool, bool) {
        let free = self.action == RepairUiAction::None
            || (self.viewer_is_fixer && self.action != RepairUiAction::Sabotage);
        (
            self.traitor,
            self.traitor && free && self.percent() > self.min_sabotage_condition,
        )
    }

    /// The Tinker button: (visible, enabled) — visible when tinkerable,
    /// enabled when the viewer can tinker and is not tinkering (§8).
    pub fn tinker_state(&self) -> (bool, bool) {
        (
            self.tinkerable,
            self.tinkerable && self.can_tinker && self.viewer_action() != RepairUiAction::Tinker,
        )
    }
}

/// The bar's fill colour (§8 step 1): 3-stop gradient `gui.Red` →
/// `gui.Orange` → `gui.Green` at the clamped fill (above the default max
/// the bar is full and green; only the "N%" overlay tells).
pub fn fill_color(ui: &Ui, fill: f32) -> Color {
    gradient(
        &[
            named(ui, "Red", xna("Red")),
            named(ui, "Orange", xna("Orange")),
            named(ui, "Green", xna("Green")),
        ],
        fill.clamp(0.0, 1.0),
    )
}

/// The overlay text above the default max (§8 step 5): "N%" with N =
/// round(c ÷ default max × 100); none at or below it.
pub fn overlay_text(m: &RepairModel) -> Option<String> {
    (m.condition > m.default_max).then(|| format!("{}%", m.percent().round() as i32))
}

/// An action label with 1–3 dots, two steps per second (§8 step 6).
pub fn repairing_label(base: &str, time: f64) -> String {
    let dots = 1 + ((time * DOT_RATE).floor() as i64).rem_euclid(3) as usize;
    format!("{base}{}", ".".repeat(dots))
}

/// The slider colour (§8 step 2): during the cooldown `gui.Green` after a
/// successful press, else `gui.Red` × 0.5 (all channels); otherwise
/// lerp(white, `gui.Green`, 0.5) when a press would succeed (judged by
/// c ÷ M), else white.
pub fn slider_color(ui: &Ui, m: &RepairModel, q: &QuickTimeView) -> Color {
    let green = named(ui, "Green", xna("Green"));
    if q.cooldown > 0.0 {
        return if q.last_success {
            green
        } else {
            scaled(named(ui, "Red", xna("Red")), 0.5)
        };
    }
    let ratio = if m.max_condition > 0.0 {
        m.condition / m.max_condition
    } else {
        0.0
    };
    if q.position <= ratio {
        Color::WHITE.lerp(green, 0.5)
    } else {
        Color::WHITE
    }
}

/// The bar colour after step 2 (§8): during the cooldown the 3-stop
/// gradient (fill colour, slider colour, white) at cooldown ÷ 0.5, so the
/// bar flashes white and settles back; else the fill colour.
pub fn bar_color(ui: &Ui, m: &RepairModel, q: &QuickTimeView) -> Color {
    let base = fill_color(ui, m.fill());
    if q.cooldown > 0.0 {
        gradient(
            &[base, slider_color(ui, m, q), Color::WHITE],
            q.cooldown / QTE_COOLDOWN,
        )
    } else {
        base
    }
}

/// The built repair interface.
#[derive(Debug, Clone)]
pub struct RepairUi {
    skills: Vec<NodeId>,
    bar: NodeId,
    overlay: NodeId,
    slider: NodeId,
    repair: NodeId,
    sabotage: NodeId,
    tinker: NodeId,
    group: NodeId,
    extra: NodeId,
    #[cfg_attr(not(test), allow(dead_code))]
    named: Vec<(&'static str, NodeId)>,
    texts: Labels,
    /// Visibility of (Sabotage, Tinker) last applied to the layout.
    extra_shown: Option<(bool, bool)>,
}

#[derive(Debug, Clone)]
struct Labels {
    repair: String,
    repairing: String,
    sabotage: String,
    sabotaging: String,
    tinker: String,
    tinkering: String,
}

/// A text child that starts at its text height and stretches with the
/// group (§8 tree).
fn text_block(
    ui: &mut Ui,
    parent: NodeId,
    s: &str,
    font: &'static str,
    wrap: bool,
    align: Alignment,
) -> NodeId {
    let id = ui.text(
        Some(parent),
        Layout::rel(1.0, 0.0),
        s,
        align,
        StyleRef::Named("GUITextBlock"),
    );
    text_setup(ui, id, font, wrap, false, false);
    ui.fit_text_height(id);
    id
}

/// "   - <skill>: <level>" with the language's punctuation rule (§8).
pub fn skill_text(line: &RepairSkillLine, language: &str) -> String {
    format!(
        "   - {}",
        label_value(&line.name, &line.required.to_string(), language)
    )
}

impl RepairUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        (id == "repairbutton")
            .then(|| {
                self.named
                    .iter()
                    .find(|(n, _)| *n == "repair")
                    .map(|(_, n)| *n)
            })
            .flatten()
    }

    /// Builds the contents (§8 tree).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &RepairModel, texts: &dyn HudTexts) -> Self {
        let group = ui.group(
            Some(frame),
            Layout::rel(GROUP_SIZE[0], GROUP_SIZE[1]).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(group, 0, GROUP_SPACING, true);
        ui.recompute();
        let header = ui.text(
            Some(group),
            Layout::rel(1.0, HEADER),
            &m.header,
            Alignment::TOP_CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, header, "LargeFont", false, false, false);
        let description = text_block(
            ui,
            group,
            &m.description,
            "SmallFont",
            true,
            Alignment::CENTER_LEFT,
        );
        let heading = text_block(
            ui,
            group,
            &text(texts, "RequiredRepairSkills"),
            "SubHeadingFont",
            false,
            Alignment::CENTER_LEFT,
        );
        let mut named = vec![
            ("header", header),
            ("description", description),
            ("skills_heading", heading),
        ];
        let mut skills = Vec::new();
        for line in &m.skills {
            let id = text_block(
                ui,
                group,
                &skill_text(line, ""),
                "SmallFont",
                false,
                Alignment::CENTER_LEFT,
            );
            skills.push(id);
        }
        let row = ui.group(
            Some(group),
            Layout::rel(1.0, BAR_ROW),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(row, 0, BAR_ROW_SPACING, true);
        let bar = ui.progress_bar(
            Some(row),
            Layout::rel(BAR_WIDTH, 1.0),
            StyleRef::Named("DeviceProgressBar"),
        );
        let overlay = ui.text(
            Some(bar),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, overlay, "SubHeadingFont", false, false, false);
        ui.set_focusable(overlay, false);
        ui.set_ignore_layout(overlay, true);
        let slider = ui.custom(Some(bar), Layout::rel(1.0, 1.0).anchor(Anchor::Center));
        ui.set_ignore_layout(slider, true);
        let labels = Labels {
            repair: text(texts, "RepairButton"),
            repairing: text(texts, "Repairing"),
            sabotage: text(texts, "SabotageButton"),
            sabotaging: text(texts, "Sabotaging"),
            tinker: text(texts, "TinkerButton"),
            tinkering: text(texts, "Tinkering"),
        };
        let repair = ui.button(
            Some(row),
            Layout::rel(BUTTON_WIDTH, 1.0).anchor(Anchor::TopCenter),
            &labels.repair,
            Alignment::CENTER,
            StyleRef::Default,
        );
        // Min width 1.2 × the text's width; the text squeezes horizontally
        // when it does not fit. The row keeps the button's min size.
        let min_w = (BUTTON_MIN_WIDTH * measure(ui, "Font", &labels.repair)).ceil() as i32;
        ui.set_limits(repair, [min_w, 0], [i32::MAX, i32::MAX]);
        ui.set_limits(row, [min_w, 0], [i32::MAX, i32::MAX]);
        ui.set_auto_scale(repair, true, false);
        let extra = ui.group(
            Some(group),
            Layout::rel(1.0, EXTRA_ROW),
            true,
            Anchor::CenterLeft,
        );
        let spacing = (EXTRA_ROW_SPACING * ui.scale().scale) as i32;
        ui.set_group(extra, spacing, 0.0, true);
        let sabotage = ui.button(
            Some(extra),
            Layout::rel(1.0, 1.0),
            &labels.sabotage,
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        let tinker = ui.button(
            Some(extra),
            Layout::rel(1.0, 1.0),
            &labels.tinker,
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        named.extend([
            ("bar", bar),
            ("repair", repair),
            ("extra", extra),
            ("sabotage", sabotage),
            ("tinker", tinker),
        ]);
        ui.recompute();
        let mut out = Self {
            skills,
            bar,
            overlay,
            slider,
            repair,
            sabotage,
            tinker,
            group,
            extra,
            named,
            texts: labels,
            extra_shown: None,
        };
        out.refresh(ui, m, 0.0, "");
        out
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.repair, self.sabotage, self.tinker]
    }

    /// Named elements (layout tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        self.named.clone()
    }

    /// Sabotage and Tinker take part in the layout only while visible; the
    /// extra row is visible (and laid out) when either is.
    fn extra_visibility(&mut self, ui: &mut Ui, sabotage: bool, tinker: bool) {
        if self.extra_shown == Some((sabotage, tinker)) {
            return;
        }
        self.extra_shown = Some((sabotage, tinker));
        for (id, v) in [(self.sabotage, sabotage), (self.tinker, tinker)] {
            ui.set_visible(id, v);
            ui.set_ignore_layout(id, !v);
        }
        let any = sabotage || tinker;
        ui.set_visible(self.extra, any);
        ui.set_ignore_layout(self.extra, !any);
        ui.relayout_group(self.extra);
        ui.relayout_group(self.group);
        ui.recompute();
    }

    /// Writes the state of the model into the widgets (§8 steps 1, 5–7).
    fn refresh(&mut self, ui: &mut Ui, m: &RepairModel, time: f64, language: &str) {
        let red = named(ui, "Red", xna("Red"));
        let normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        for (id, line) in self.skills.iter().zip(&m.skills) {
            ui.set_text(*id, &skill_text(line, language));
            let below = line.level < line.required_exact;
            ui.set_text_color(*id, if below { red } else { normal });
        }
        let q = m.quick_time.unwrap_or_default();
        ui.set_progress(
            self.bar,
            m.fill().clamp(0.0, 1.0),
            Some(bar_color(ui, m, &q)),
        );
        match overlay_text(m) {
            Some(t) => {
                ui.set_text(self.overlay, &t);
                ui.set_visible(self.overlay, true);
            }
            None => ui.set_visible(self.overlay, false),
        }
        let action = m.viewer_action();
        ui.set_enabled(self.repair, m.repair_enabled());
        let label = if action == RepairUiAction::Repair {
            repairing_label(&self.texts.repairing, time)
        } else {
            self.texts.repair.clone()
        };
        ui.set_text(self.repair, &label);
        let (sabotage_visible, enabled) = m.sabotage_state();
        ui.set_enabled(self.sabotage, enabled);
        let label = if action == RepairUiAction::Sabotage {
            repairing_label(&self.texts.sabotaging, time)
        } else {
            self.texts.sabotage.clone()
        };
        ui.set_text(self.sabotage, &label);
        let (tinker_visible, enabled) = m.tinker_state();
        ui.set_enabled(self.tinker, enabled);
        let label = if action == RepairUiAction::Tinker {
            repairing_label(&self.texts.tinkering, time)
        } else {
            self.texts.tinker.clone()
        };
        ui.set_text(self.tinker, &label);
        self.extra_visibility(ui, sabotage_visible, tinker_visible);
    }

    /// One frame (§7.6, §8).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        component: usize,
        m: &RepairModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let item = ctx.item;
        let push = |ctx: &mut Ctx<'_>, request: RepairRequest| {
            ctx.actions.push(MachineAction::Repair {
                item,
                component,
                request,
            });
        };
        // Button-down on the enabled Repair or Sabotage button while the
        // viewer repairs: a quick-time press (§7.6).
        let repairing = m.viewer_action() == RepairUiAction::Repair;
        let hovered = ui.hovered_button();
        let pressed = (hovered == Some(self.repair) && m.repair_enabled())
            || (hovered == Some(self.sabotage) && m.sabotage_state().1);
        if repairing && ctx.input.primary_down && pressed {
            push(ctx, RepairRequest::QuickTimePress);
        }
        for ev in events {
            let UiEvent::Clicked(id) = *ev else { continue };
            let action = if id == self.repair && !repairing && m.repair_enabled() {
                RepairUiAction::Repair
            } else if id == self.sabotage && m.sabotage_state().1 {
                RepairUiAction::Sabotage
            } else if id == self.tinker && m.tinker_state().1 {
                RepairUiAction::Tinker
            } else {
                continue;
            };
            push(ctx, RepairRequest::Start(action));
        }
        self.refresh(ui, m, ctx.time, ctx.language);
    }

    /// The quick-time slider (§8 step 4), drawn on top whether or not
    /// anyone repairs (at rest it sits at the right end).
    pub fn draw_custom(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList, m: &RepairModel) {
        if id != self.slider {
            return;
        }
        let q = m.quick_time.unwrap_or_default();
        let rect = slider_rect(self.inner(ui), q.position);
        list.rect(rect, slider_color(ui, m, &q).to_f32());
    }

    /// The bar's full-fill area: the bar minus its style padding (the fill
    /// sprite's slice borders are not subtracted, see the status).
    fn inner(&self, ui: &Ui) -> [f32; 4] {
        let bar = ui.rect(self.bar);
        let fill = ui.children(self.bar).first().map_or(bar, |&f| ui.rect(f));
        let pad = (fill.x - bar.x).max(0);
        [
            fill.x as f32,
            fill.y as f32,
            (bar.w - 2 * pad).max(0) as f32,
            fill.h as f32,
        ]
    }
}

/// The slider rectangle for the bar's inner area and a position 0…1:
/// 2 px wide at x = inner.x + trunc(position × inner.width), 5 px above
/// it and 10 px taller (§8 step 4).
pub fn slider_rect(inner: [f32; 4], position: f32) -> [f32; 4] {
    [
        inner[0] + (inner[2] * position.clamp(0.0, 1.0)).trunc(),
        inner[1] - SLIDER_EXTRA_HEIGHT / 2.0,
        SLIDER_WIDTH,
        inner[3] + SLIDER_EXTRA_HEIGHT,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> RepairModel {
        RepairModel {
            header: "Pump".into(),
            condition: 40.0,
            max_condition: 100.0,
            default_max: 100.0,
            min_sabotage_condition: 0.0,
            ..RepairModel::default()
        }
    }

    #[test]
    fn repair_button_rules() {
        let mut m = model();
        assert!(m.repair_enabled(), "nobody works, not full");
        m.action = RepairUiAction::Repair;
        assert!(!m.repair_enabled(), "someone else repairs");
        m.viewer_is_fixer = true;
        assert!(m.repair_enabled(), "the viewer repairs");
        m.condition = 100.0;
        assert!(!m.repair_enabled(), "full");
    }

    #[test]
    fn sabotage_and_tinker_rules() {
        let mut m = model();
        assert_eq!(m.sabotage_state(), (false, false), "not a traitor");
        m.traitor = true;
        assert_eq!(m.sabotage_state(), (true, true));
        m.min_sabotage_condition = 40.0;
        assert_eq!(m.sabotage_state(), (true, false), "at the minimum");
        m.min_sabotage_condition = 0.0;
        m.action = RepairUiAction::Repair;
        assert_eq!(m.sabotage_state(), (true, false), "another character works");
        m.viewer_is_fixer = true;
        assert_eq!(
            m.sabotage_state(),
            (true, true),
            "the viewer runs another action"
        );
        m.action = RepairUiAction::Sabotage;
        assert_eq!(m.sabotage_state(), (true, false), "already sabotaging");

        let mut m = model();
        assert_eq!(m.tinker_state(), (false, false));
        m.tinkerable = true;
        assert_eq!(m.tinker_state(), (true, false), "exhausted");
        m.can_tinker = true;
        assert_eq!(m.tinker_state(), (true, true));
        m.viewer_is_fixer = true;
        m.action = RepairUiAction::Tinker;
        assert_eq!(m.tinker_state(), (true, false), "already tinkering");
    }

    #[test]
    fn overlay_and_dots() {
        let mut m = model();
        assert_eq!(overlay_text(&m), None);
        m.condition = 100.0;
        assert_eq!(overlay_text(&m), None, "at the default max");
        m.max_condition = 110.0;
        m.condition = 104.6;
        assert_eq!(overlay_text(&m).as_deref(), Some("105%"));
        assert_eq!(repairing_label("Repairing", 0.0), "Repairing.");
        assert_eq!(repairing_label("Repairing", 0.5), "Repairing..");
        assert_eq!(repairing_label("Repairing", 1.0), "Repairing...");
        assert_eq!(repairing_label("Repairing", 1.5), "Repairing.");
    }

    #[test]
    fn slider_geometry() {
        let r = slider_rect([100.0, 50.0, 200.0, 20.0], 0.5);
        assert_eq!(r, [200.0, 45.0, 2.0, 30.0]);
        // trunc(0.3333 × 200) = 66.
        assert_eq!(slider_rect([100.0, 50.0, 200.0, 20.0], 1.0 / 3.0)[0], 166.0);
        assert_eq!(slider_rect([100.0, 50.0, 200.0, 20.0], 1.0)[0], 300.0);
        assert_eq!(
            QuickTimeView::default().position,
            1.0,
            "rests at the right end"
        );
    }

    #[test]
    fn skill_line_text() {
        let line = RepairSkillLine {
            name: "Mechanical".into(),
            required: 55,
            required_exact: 55.0,
            level: 0.0,
        };
        assert_eq!(skill_text(&line, "English"), "   - Mechanical: 55");
        assert_eq!(skill_text(&line, "French"), "   - Mechanical\u{a0}: 55");
    }
}
