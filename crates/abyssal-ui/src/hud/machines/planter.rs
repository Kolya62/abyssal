// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The planter interface: the seed slot and what grows, the meters of
//! water, fertilizer and salt, the wanted water level, what the plant
//! thinks of its light and health, and the buttons to pull it out and to
//! pour everything out. Rules: `docs/specs/growables.md` §15.

use super::frame::item_frame_offset;
use super::widgets::{named, sprite, text_setup, xna};
use super::{Ctx, MachineAction, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, Icon};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// How a level suits the plant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Supply {
    /// Good, or nothing grows here.
    #[default]
    Fine,
    /// Too little.
    Low,
    /// Too much.
    High,
}

/// How a plant takes the salt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Salt {
    /// Hardly any.
    None,
    /// It does nothing.
    #[default]
    Neutral,
    /// The plant likes it.
    Good,
    /// It harms.
    Bad,
}

/// The plant a planter interface speaks of.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanterPlant {
    /// Its name.
    pub name: String,
    /// Icon of the seed.
    pub icon: Option<Icon>,
    /// Colour of the icon.
    pub icon_color: Color,
    /// Description of the seed.
    pub description: String,
    /// Dead.
    pub decayed: bool,
    /// It has all its vines.
    pub grown: bool,
    /// Number of vines.
    pub vines: usize,
    /// Share of the vines it will have.
    pub vine_fraction: f32,
    /// Health 0…1.
    pub health: f32,
    /// The conditions are optimal.
    pub optimal: bool,
    /// How the light suits it.
    pub light: Supply,
}

/// A planter for its interface (§15).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlanterModel {
    /// Water, fertilizer and salt 0…1.
    pub levels: [f32; 3],
    /// How the water suits the plant.
    pub water: Supply,
    /// How the fertilizer does.
    pub fertilizer: Supply,
    /// How the salt does.
    pub salt: Salt,
    /// Wanted water in percent, for planters that show it.
    pub target: Option<f32>,
    /// It has power.
    pub powered: bool,
    /// What grows.
    pub plant: Option<PlanterPlant>,
    /// Anything to pour out.
    pub can_empty: bool,
    /// Somebody is working on it.
    pub busy: bool,
    /// Taking the plant is theft.
    pub forbidden: bool,
    /// The small inventory slot sprite.
    pub slot: Option<Icon>,
    /// A seed that fits is being dragged.
    pub seed_dragged: bool,
}

/// The phases of growth in words (§15.2).
const PHASES: [&str; 6] = [
    "planter.plant.phase.budding",
    "planter.plant.phase.earlygrowing",
    "planter.plant.phase.midgrowing",
    "planter.plant.phase.almostgrown",
    "planter.plant.phase.fullygrown",
    "planter.plant.phase.decayed",
];
/// Levels of health, each improving and deteriorating.
const HEALTH: [&str; 5] = ["excellent", "good", "poor", "critical", "dying"];
/// Seconds until a change of health is put into words.
const EVALUATION: f32 = 5.0;

/// The phase of a plant.
fn phase(p: &PlanterPlant) -> usize {
    if p.decayed {
        5
    } else if p.grown {
        4
    } else if p.vines <= 1 {
        0
    } else if p.vine_fraction < 0.33 {
        1
    } else if p.vine_fraction < 0.67 {
        2
    } else {
        3
    }
}

/// The index of a plant's state of health.
fn health_index(p: &PlanterPlant) -> usize {
    let h = p.health * 100.0;
    let level = match h {
        h if h > 80.0 => 0,
        h if h > 60.0 => 1,
        h if h > 40.0 => 2,
        h if h > 20.0 => 3,
        _ => 4,
    };
    level * 2 + usize::from(!p.optimal)
}

/// Built planter interface.
#[derive(Debug, Clone)]
pub struct PlanterUi {
    slot: NodeId,
    name: NodeId,
    meters: [NodeId; 3],
    target: Option<(NodeId, NodeId)>,
    /// The slider is being dragged.
    dragging: bool,
    light: NodeId,
    health: NodeId,
    power: NodeId,
    uproot: NodeId,
    empty: NodeId,
    forbidden: [NodeId; 2],
    #[cfg(test)]
    labels: Vec<NodeId>,
    /// The state of health that was put into words, and the time until the
    /// next one is.
    told: Option<usize>,
    evaluating: Option<f32>,
    words: Words,
}

/// The texts of the interface.
#[derive(Debug, Clone)]
struct Words {
    empty_slot: String,
    phases: Vec<String>,
    health: Vec<String>,
    evaluating: String,
    light: [String; 3],
}

impl PlanterUi {
    /// Builds the contents (§15.1).
    #[allow(clippy::too_many_lines)]
    pub fn build(ui: &mut Ui, frame: NodeId, m: &PlanterModel, texts: &dyn HudTexts) -> Self {
        let t = |k: &str| text(texts, k);
        let g = ui.scale().scale;
        let off = item_frame_offset(ui);
        let padded = ui.frame(
            Some(frame),
            Layout::rel(0.85, 0.825)
                .anchor(Anchor::Center)
                .offset(off[0], off[1])
                .rel_offset(0.0, 0.01),
            StyleRef::None,
        );
        ui.set_focusable(padded, false);
        let column = ui.group(Some(padded), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(column, 0, 0.04, true);
        let row = ui.group(
            Some(column),
            Layout::rel(1.0, 0.24),
            true,
            Anchor::CenterLeft,
        );
        let slot = ui.custom(Some(row), Layout::rel(0.25, 1.0));
        ui.set_focusable(slot, true);
        let words = |ui: &mut Ui, parent, l, font, align| {
            let id = ui.text(Some(parent), l, "", align, StyleRef::Named("GUITextBlock"));
            text_setup(ui, id, font, true, false, false);
            // Long texts shrink instead of leaving their place.
            ui.set_auto_scale(id, false, true);
            id
        };
        let name = words(
            ui,
            row,
            Layout::rel(0.75, 1.0),
            "Font",
            Alignment::CENTER_LEFT,
        );
        let spacer = |ui: &mut Ui, h: f32| {
            let id = ui.frame(Some(column), Layout::rel(1.0, h), StyleRef::None);
            ui.set_focusable(id, false);
        };
        spacer(ui, 0.018);
        let mut labels = Vec::new();
        let mut small = |ui: &mut Ui, parent, w: f32, s: &str, align| {
            let id = ui.text(
                Some(parent),
                Layout::rel(w, 1.0),
                s,
                align,
                StyleRef::Named("GUITextBlock"),
            );
            // Long words shrink instead of leaving their column.
            text_setup(ui, id, "SmallFont", false, true, false);
            labels.push(id);
            id
        };
        let block = ui.group(Some(column), Layout::rel(1.0, 0.35), false, Anchor::TopLeft);
        ui.set_group(block, 0, 0.03, true);
        let meters = ["water", "fertilizer", "salinity"].map(|what| {
            let row = ui.group(Some(block), Layout::rel(1.0, 0.3), true, Anchor::CenterLeft);
            ui.set_group(row, 0, 0.02, false);
            let label = t(&format!("planter.info.{what}"));
            small(ui, row, 0.3, &label, Alignment::CENTER_RIGHT);
            ui.progress_bar(Some(row), Layout::rel(0.5, 1.0), StyleRef::Default)
        });
        let target = m.target.map(|v| {
            let row = ui.group(
                Some(column),
                Layout::rel(1.0, 0.12),
                true,
                Anchor::CenterLeft,
            );
            ui.set_group(row, 0, 0.02, false);
            small(
                ui,
                row,
                0.3,
                &t("hydroponic.waterlevel"),
                Alignment::CENTER_RIGHT,
            );
            let bar = ui.scroll_bar(
                Some(row),
                Layout::rel(0.5, 0.9),
                StyleRef::Named("DeviceSliderSeeThrough"),
                true,
                0.1,
                0.0,
            );
            ui.set_scroll_value(bar, v / 100.0);
            let value = small(ui, row, 0.16, "", Alignment::CENTER_LEFT);
            (bar, value)
        });
        spacer(ui, 0.018);
        let light = words(
            ui,
            column,
            Layout::rel(1.0, 0.15),
            "SmallFont",
            Alignment::CENTER,
        );
        let health = words(
            ui,
            column,
            Layout::rel(1.0, 0.3),
            "SmallFont",
            Alignment::CENTER,
        );
        let power = words(
            ui,
            column,
            Layout::rel(1.0, 0.25),
            "SmallFont",
            Alignment::CENTER,
        );
        ui.set_text(power, &t("planter.powerhint"));
        spacer(ui, 0.05);
        let buttons = ui.group(Some(column), Layout::rel(1.0, 0.28), false, Anchor::Center);
        ui.set_group(buttons, 0, 0.12, true);
        let red = named(ui, "Red", Color::rgba(245, 105, 105, 255));
        let hand = ui
            .resources()
            .styles
            .style("InventorySlot.LeftHand")
            .and_then(|s| s.sprites_for(State::None).next())
            .map(|s| s.sprite.clone());
        let pair = ["planter.uproot", "planter.makeempty"].map(|key| {
            let b = ui.button(
                Some(buttons),
                Layout::rel(0.6, 0.5),
                &t(key),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmall"),
            );
            ui.set_auto_scale(b, true, false);
            ui.set_tooltip(b, Some(t(&format!("{key}.tooltip"))));
            let place = Layout::rel(1.5, 1.5)
                .basis(ScaleBasis::Smallest)
                .anchor(Anchor::CenterLeft)
                .offset((-15.0 * g) as i32, 0);
            let icon = match &hand {
                Some(h) => ui.image_sprite(Some(b), place, h.clone(), ScaleMode::SmallestExtent),
                None => ui.image(Some(b), place, StyleRef::None),
            };
            ui.set_button_colors(icon, red, red.lerp(Color::WHITE, 0.5), red);
            ui.set_tooltip(icon, Some(t("planter.uproot.forbidden")));
            ui.set_visible(icon, false);
            (b, icon)
        });
        let told = |level: &str, trend: &str| t(&format!("planter.plant.health.{level}.{trend}"));
        let words = Words {
            empty_slot: t("planter.emptyseedslot.tooltip"),
            phases: PHASES.iter().map(|k| t(k)).collect(),
            health: HEALTH
                .iter()
                .flat_map(|l| [told(l, "improving"), told(l, "deteriorating")])
                .collect(),
            evaluating: t("planter.plant.evaluating"),
            light: ["neutral", "notenough", "toomuch"].map(|k| t(&format!("planter.light.{k}"))),
        };
        Self {
            slot,
            name,
            meters,
            target,
            dragging: false,
            light,
            health,
            power,
            uproot: pair[0].0,
            empty: pair[1].0,
            forbidden: [pair[0].1, pair[1].1],
            #[cfg(test)]
            labels,
            told: None,
            evaluating: None,
            words,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut c = vec![self.uproot, self.empty];
        c.extend(self.target.map(|t| t.0));
        c
    }

    /// The square of the seed slot (§15.3).
    pub fn seed_slot(&self, ui: &Ui) -> Rect {
        let r = ui.rect(self.slot);
        let side = r.w.min(r.h);
        Rect::new(r.right() - side, r.y + (r.h - side) / 2, side, side)
    }

    /// One frame (§15.2).
    pub fn update(&mut self, ui: &mut Ui, m: &PlanterModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) if id == self.uproot => {
                    ctx.actions.push(MachineAction::Uproot(ctx.item));
                }
                UiEvent::Clicked(id) if id == self.empty => {
                    ctx.actions.push(MachineAction::EmptyPlanter(ctx.item));
                }
                _ => {}
            }
        }
        self.update_target(ui, m, events, ctx);
        let normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let orange = named(ui, "Orange", xna("Orange"));
        let red = named(ui, "Red", Color::rgba(245, 105, 105, 255));
        // Meters.
        let supply = |s: Supply, fine: &str| match s {
            Supply::Fine => xna(fine),
            Supply::Low => red,
            Supply::High => orange,
        };
        let colors = [
            supply(m.water, "LightBlue"),
            supply(m.fertilizer, "LightGreen"),
            match m.salt {
                Salt::None => xna("DarkGray"),
                Salt::Neutral => xna("LightBlue"),
                Salt::Good => xna("LightGreen"),
                Salt::Bad => red,
            },
        ];
        for (k, bar) in self.meters.into_iter().enumerate() {
            ui.set_progress(bar, m.levels[k], Some(colors[k]));
        }
        // What grows.
        let plant = m.plant.as_ref();
        let (title, color) = match plant {
            None => (self.words.empty_slot.clone(), normal),
            Some(p) => (
                self.words.phases[phase(p)].replace("[plantname]", &p.name),
                if p.decayed {
                    named(ui, "TextColorDark", Color::rgba(0, 0, 0, 230))
                } else {
                    normal
                },
            ),
        };
        ui.set_text(self.name, &title);
        ui.set_text_color(self.name, color);
        ui.set_tooltip(
            self.slot,
            Some(plant.map_or_else(|| self.words.empty_slot.clone(), |p| p.description.clone())),
        );
        ui.set_visible(self.light, plant.is_some());
        ui.set_visible(self.health, plant.is_some());
        ui.set_visible(self.power, !m.powered);
        ui.set_visible(self.uproot, plant.is_some());
        ui.set_enabled(self.uproot, !m.busy);
        ui.set_enabled(self.empty, m.can_empty && !m.busy);
        for icon in self.forbidden {
            ui.set_visible(icon, plant.is_some() && m.forbidden);
        }
        let Some(p) = plant else {
            self.told = None;
            self.evaluating = None;
            return;
        };
        let light = match p.light {
            _ if p.decayed => "",
            Supply::Fine => &self.words.light[0],
            Supply::Low => &self.words.light[1],
            Supply::High => &self.words.light[2],
        };
        ui.set_text(self.light, light);
        let bad = p.light != Supply::Fine;
        ui.set_text_color(self.light, if bad { orange } else { normal });
        let (words, color) = self.evaluate(p, ctx.input.dt);
        ui.set_text(self.health, &words);
        let color = match color {
            Tone::Bright => named(ui, "TextColorBright", Color::WHITE),
            Tone::Bad => red,
            Tone::Worrying => orange,
            Tone::Normal => normal,
        };
        ui.set_text_color(self.health, color);
    }

    /// The health in words: a change is put into words after a while.
    fn evaluate(&mut self, p: &PlanterPlant, dt: f32) -> (String, Tone) {
        let now = health_index(p);
        match &mut self.evaluating {
            Some(left) => {
                *left -= dt;
                if *left <= 0.0 {
                    self.evaluating = None;
                    self.told = Some(now);
                }
            }
            None if self.told != Some(now) => self.evaluating = Some(EVALUATION),
            None => {}
        }
        if self.evaluating.is_some() {
            return (self.words.evaluating.clone(), Tone::Bright);
        }
        if p.decayed {
            let words = self.words.phases[5].replace("[plantname]", &p.name);
            return (words, Tone::Bad);
        }
        let tone = if p.health < 0.5 || !p.optimal {
            Tone::Worrying
        } else {
            Tone::Normal
        };
        (self.words.health[now].clone(), tone)
    }

    /// The slider of the wanted water level: it counts when it is let go,
    /// or at once when the bar jumps to a click.
    fn update_target(
        &mut self,
        ui: &mut Ui,
        m: &PlanterModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let (Some((bar, label)), Some(now)) = (self.target, m.target) else {
            return;
        };
        let held = ui.scroll_dragging(bar);
        if held {
            self.dragging = true;
        } else if std::mem::take(&mut self.dragging)
            || events
                .iter()
                .any(|e| matches!(e, UiEvent::Moved(id, _) if *id == bar))
        {
            let v = ui.scroll_value(bar) * 100.0;
            ctx.actions.push(MachineAction::PlanterTarget(ctx.item, v));
        } else {
            ui.set_scroll_value(bar, now / 100.0);
        }
        let shown = ui.scroll_value(bar) * 100.0;
        ui.set_text(label, &format!("{} %", shown.round()));
    }

    /// The seed slot (§15.3).
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList, m: &PlanterModel) {
        if id != self.slot {
            return;
        }
        let r = self.seed_slot(ui);
        let side = r.w as f32;
        let centre = [r.x as f32 + side / 2.0, r.y as f32 + side / 2.0];
        let square = |icon: &Icon, size: f32| {
            let k = size / icon.source[2].max(icon.source[3]).max(1.0);
            [k, k]
        };
        if let Some(s) = &m.slot {
            let s = Icon {
                origin: [0.5; 2],
                ..s.clone()
            };
            let k = side / s.source[2].max(1.0);
            sprite(list, &s, centre, [k, k], 0.0, Color::WHITE);
        }
        if let Some(p) = &m.plant
            && let Some(i) = &p.icon
        {
            let size = side - (8.0 * ui.scale().scale).trunc();
            sprite(list, i, centre, square(i, size), 0.0, p.icon_color);
        }
    }

    /// The glow of an empty slot under a seed that fits.
    pub fn draw_overlay(&self, ui: &mut Ui, list: &mut UiDrawList, m: &PlanterModel) {
        let r = self.seed_slot(ui);
        if m.plant.is_none() && m.seed_dragged && r.contains(ui.mouse_pos()) {
            let green = named(ui, "Green", Color::rgba(154, 213, 163, 255));
            crate::hud::inventory::glow(ui, list, r, green);
        }
    }

    /// Named elements (layout tests).
    #[cfg(test)]
    pub(crate) fn named(&self) -> Vec<(&'static str, NodeId)> {
        let mut out = vec![
            ("slot", self.slot),
            ("plant", self.name),
            ("water", self.meters[0]),
            ("fertilizer", self.meters[1]),
            ("salt", self.meters[2]),
            ("light", self.light),
            ("health", self.health),
            ("power", self.power),
            ("uproot", self.uproot),
            ("empty", self.empty),
        ];
        out.extend(self.target.map(|t| ("target", t.0)));
        out
    }

    /// The blocks with text (layout tests).
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(&'static str, NodeId)> {
        let mut out: Vec<(&'static str, NodeId)> =
            self.labels.iter().map(|&l| ("label", l)).collect();
        out.extend(
            self.named().into_iter().filter(|(n, _)| {
                ["plant", "light", "health", "power", "uproot", "empty"].contains(n)
            }),
        );
        out
    }
}

/// The colour of the words about health.
enum Tone {
    Bright,
    Bad,
    Worrying,
    Normal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_growth_and_health() {
        let p = |f: f32, vines| PlanterPlant {
            vine_fraction: f,
            vines,
            health: 1.0,
            optimal: true,
            ..PlanterPlant::default()
        };
        let phases = [(0.02, 1), (0.2, 5), (0.5, 12), (0.9, 20)].map(|(f, v)| phase(&p(f, v)));
        assert_eq!(phases, [0, 1, 2, 3]);
        let mut x = p(0.5, 5);
        x.grown = true;
        assert_eq!((phase(&x), health_index(&x)), (4, 0));
        x.decayed = true;
        assert_eq!(phase(&x), 5);
        x.health = 0.5;
        x.optimal = false;
        assert_eq!(health_index(&x), 5);
        x.health = 0.1;
        assert_eq!(health_index(&x), 9);
    }
}
