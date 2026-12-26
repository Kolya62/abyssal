// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign settings: preset drop-down, tick boxes, carousels and number
//! inputs; in the window of the New Game panel and in the lobby of a server.
//! Rules: `docs/specs/campaign-setup.md` §5; `docs/specs/net-lobby-screen.md`
//! §5.1.

use std::sync::Arc;

use abyssal_config::campaign::{
    CampaignPresets, CampaignSettings, FLOAT_SETTINGS, MAX_MISSION_COUNT, MIN_MISSION_COUNT,
    PatdownProbability, StartingBalance, WorldHostility,
};
use abyssal_content::crew::StartItemSet;

use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// Text key of each multiplier (§2.2).
fn float_label(key: &str) -> &'static str {
    match key {
        "CrewVitalityMultiplier" => "campaignoption.maxvitalitymultipliercrew",
        "NonCrewVitalityMultiplier" => "campaignoption.maxvitalitymultipliernoncrew",
        "OxygenMultiplier" => "campaignoption.oxygensourcemultiplier",
        "FuelMultiplier" => "campaignoption.reactorfuelmultiplier",
        "MissionRewardMultiplier" => "campaignoption.missionrewardmultiplier",
        "ExperienceRewardMultiplier" => "campaignoption.experiencerewardmultiplier",
        "ShopPriceMultiplier" => "campaignoption.shoppricemultiplier",
        "ShipyardPriceMultiplier" => "campaignoption.shipyardpricemultiplier",
        _ => "campaignoption.repairfailmultiplier",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TickField {
    Tutorial,
    Radiation,
    HuskWarning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CarouselField {
    ItemSet,
    Balance,
    Hostility,
    Patdown,
}

#[derive(Debug, Clone, PartialEq)]
enum NumberField {
    Missions,
    Float(&'static str),
}

#[derive(Debug)]
enum Control {
    Tick {
        field: TickField,
        tick: NodeId,
    },
    Carousel {
        field: CarouselField,
        left: NodeId,
        right: NodeId,
        label: NodeId,
        options: Vec<String>,
        /// Options at the end that need Shift (`Hellish`).
        hidden_tail: usize,
        index: usize,
    },
    Number {
        field: NumberField,
        minus: NodeId,
        plus: NodeId,
        text: NodeId,
        min: f32,
        max: f32,
        step: f32,
        value: f32,
        int: bool,
        /// Seconds the minus (−) or plus (+) button has been held.
        held: f32,
    },
}

/// The open settings window.
#[derive(Debug)]
pub struct SettingsWindow {
    mb: MessageBox,
    list: SettingsList,
}

/// The controls of the settings.
#[derive(Debug)]
pub struct SettingsList {
    preset: NodeId,
    presets: Arc<CampaignPresets>,
    item_sets: Vec<String>,
    controls: Vec<Control>,
    base: CampaignSettings,
    step_time: f32,
    /// The least height of a row; 0 in the window, whose rows are a share of
    /// it and high enough.
    least: i32,
    content: NodeId,
    /// The width the rows were laid out for.
    width: i32,
    rows: Vec<Row>,
}

/// A row of the list.
#[derive(Debug, Clone, Copy)]
struct Row {
    row: NodeId,
    description: NodeId,
    container: NodeId,
    /// What takes the room between the buttons.
    middle: Option<NodeId>,
}

fn format_number(value: f32, int: bool) -> String {
    if int {
        format!("{}", value as i32)
    } else {
        format!("{value:.1}")
    }
}

impl SettingsWindow {
    /// Opens the window (§5.1).
    pub fn open(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        settings: &CampaignSettings,
        presets: Arc<CampaignPresets>,
        item_sets: &[StartItemSet],
    ) -> Self {
        let (mb, content) =
            MessageBox::build_custom(ui, "", &[t.game("OK")], [0.25, 0.5], [450, 350]);
        let group = ui.group(
            Some(content),
            Layout::rel(0.95, 0.8).anchor(Anchor::TopCenter),
            false,
            Anchor::TopCenter,
        );
        ui.recompute();
        let list = SettingsList::build(ui, t, group, settings, presets, item_sets, true);
        Self { mb, list }
    }

    /// Handles events; returns the new settings when OK was pressed.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        _t: &dyn MenuTexts,
        dt: f32,
    ) -> Option<CampaignSettings> {
        self.list.update(ui, events, dt);
        self.mb.clicked(events).map(|_| self.list.collect(ui))
    }

    /// Closes the window.
    pub fn close(self, ui: &mut Ui) {
        self.mb.close(ui);
    }

    /// Controls that reach over a side of the list (tests).
    #[cfg(test)]
    pub(crate) fn sticking_out(&self, ui: &Ui) -> Vec<String> {
        self.list.sticking_out(ui)
    }
}

impl SettingsList {
    /// Fills a group with the preset and the list. A server's campaign has
    /// no tutorial (`alone`).
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        group: NodeId,
        settings: &CampaignSettings,
        presets: Arc<CampaignPresets>,
        item_sets: &[StartItemSet],
        alone: bool,
    ) -> Self {
        let scale = ui.scale().scale;
        // In the lobby there is less room, but the letters are as large.
        let least = if alone {
            0
        } else {
            // The controls are 0.8 of a row.
            let control = ui.style_height("GUITextBoxNoIcon").unwrap_or(0);
            ((26.0 * scale) as i32).max(control * 5 / 4)
        };
        // §5.1 item 1: the preset row.
        let preset_row = ui.group(
            Some(group),
            Layout::rel(1.0, 0.14).limits([0, least], [i32::MAX; 2]),
            true,
            Anchor::CenterLeft,
        );
        let label = ui.text(
            Some(preset_row),
            Layout::rel(0.5, 1.0),
            &t.game("campaignsettingpreset"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        if !alone {
            ui.set_auto_scale(label, true, false);
        }
        ui.set_focusable(label, false);
        let mut entries = vec![t.game("karmapreset.custom")];
        entries.extend(presets.presets.iter().map(|p| {
            t.game_opt(&format!("preset.{}", p.preset_name))
                .unwrap_or_else(|| p.preset_name.clone())
        }));
        let selected = presets
            .presets
            .iter()
            .position(|p| p.preset_name.eq_ignore_ascii_case(&settings.preset_name))
            .map_or(0, |i| i + 1);
        let preset = ui.drop_down(
            Some(preset_row),
            Layout::rel(0.5, 1.0),
            &entries,
            Some(selected),
            StyleRef::Default,
        );
        let list = ui.list_box(Some(group), Layout::rel(1.0, 0.86), StyleRef::Default);
        ui.set_list_spacing(list, (5.0 * scale) as i32);
        ui.set_list_selectable(list, false);
        ui.recompute();
        let rows = ui.list_content(list);
        let font = if ui.rect(rows).w < 320 {
            "SmallFont"
        } else {
            "Font"
        };
        // Start item sets ordered by `order` (stable).
        let mut sets: Vec<&StartItemSet> = item_sets.iter().collect();
        sets.sort_by_key(|s| s.order);
        let item_sets: Vec<String> = sets.iter().map(|s| s.identifier.clone()).collect();

        let mut window = Self {
            least,
            content: rows,
            width: 0,
            rows: Vec::new(),
            preset,
            presets,
            item_sets,
            controls: Vec::new(),
            base: settings.clone(),
            step_time: 0.0,
        };
        let header = |ui: &mut Ui, key: &str| {
            let h = ui.text(
                Some(rows),
                Layout::rel(1.0, 0.055).limits([0, (28.0 * scale) as i32], [i32::MAX, i32::MAX]),
                &t.game(key),
                Alignment::BOTTOM_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(h, Some("SubHeadingFont"), false, None);
            if let Some(c) = ui.resources().styles.color("TextColorBright") {
                ui.set_text_color(h, c);
            }
            ui.set_focusable(h, false);
        };
        header(ui, "campaignsettingcategories.general");
        if alone {
            window.tick(
                ui,
                t,
                rows,
                font,
                TickField::Tutorial,
                "CampaignOption.EnableTutorial",
                "campaignoption.enabletutorial.tooltip",
            );
        }
        window.tick(
            ui,
            t,
            rows,
            font,
            TickField::Radiation,
            "CampaignOption.EnableRadiation",
            if window.presets.no_radiation {
                "campaignoption.enableradiation.dlcdisabledtooltip"
            } else {
                "campaignoption.enableradiation.tooltip"
            },
        );
        header(ui, "campaignsettingcategories.resources");
        let set_labels: Vec<String> = window
            .item_sets
            .iter()
            .map(|id| {
                t.game_opt(&format!("startitemset.{id}"))
                    .unwrap_or_else(|| format!("startitemset.{id}"))
            })
            .collect();
        window.carousel(
            ui,
            t,
            rows,
            font,
            CarouselField::ItemSet,
            "startitemset",
            "startitemsettooltip",
            set_labels,
            0,
        );
        let balances = StartingBalance::ALL
            .iter()
            .map(|b| t.game(&format!("startingfunds.{}", b.name().to_lowercase())))
            .collect();
        window.carousel(
            ui,
            t,
            rows,
            font,
            CarouselField::Balance,
            "startingfundsdescription",
            "startingfundstooltip",
            balances,
            0,
        );
        window.number(
            ui,
            t,
            rows,
            font,
            NumberField::Missions,
            "maxmissioncount",
            "maxmissioncounttooltip",
        );
        for key in [
            "MissionRewardMultiplier",
            "ExperienceRewardMultiplier",
            "ShopPriceMultiplier",
            "ShipyardPriceMultiplier",
        ] {
            let label = float_label(key);
            window.number(
                ui,
                t,
                rows,
                font,
                NumberField::Float(key),
                label,
                &format!("{label}.tooltip"),
            );
        }
        header(ui, "campaignsettingcategories.hazards");
        let hostility = WorldHostility::ALL
            .iter()
            .map(|h| t.game(&format!("worldhostility.{}", h.name().to_lowercase())))
            .collect();
        window.carousel(
            ui,
            t,
            rows,
            font,
            CarouselField::Hostility,
            "worldhostility",
            "worldhostility.tooltip",
            hostility,
            1,
        );
        for key in [
            "CrewVitalityMultiplier",
            "NonCrewVitalityMultiplier",
            "OxygenMultiplier",
            "FuelMultiplier",
            "RepairFailMultiplier",
        ] {
            let label = float_label(key);
            window.number(
                ui,
                t,
                rows,
                font,
                NumberField::Float(key),
                label,
                &format!("{label}.tooltip"),
            );
        }
        let patdown = PatdownProbability::ALL
            .iter()
            .map(|p| t.game(&format!("probability.{}", p.name().to_lowercase())))
            .collect();
        window.carousel(
            ui,
            t,
            rows,
            font,
            CarouselField::Patdown,
            "campaignoption.patdownprobability",
            "campaignoption.patdownprobability.tooltip",
            patdown,
            0,
        );
        window.tick(
            ui,
            t,
            rows,
            font,
            TickField::HuskWarning,
            "campaignoption.showhuskwarning",
            "campaignoption.showhuskwarning.tooltip",
        );
        let base = window.base.clone();
        window.load(ui, &base);
        window.settle(ui);
        window
    }

    /// A setting row: description and input container (§5.2).
    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        rows: NodeId,
        font: &'static str,
        label: &str,
        tooltip: &str,
        h: f32,
    ) -> NodeId {
        let row = ui.group(
            Some(rows),
            Layout::rel(1.0, 0.14).limits([0, self.least], [i32::MAX; 2]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_focusable(row, false);
        let description = ui.text(
            Some(row),
            Layout::rel(h, 1.0),
            &t.game(label),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(description, Some(font), true, None);
        ui.set_tooltip(description, Some(t.game(tooltip)));
        let container = ui.group(
            Some(row),
            Layout::rel(1.0 - h, 0.8),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(container, 0, 0.05, true);
        ui.set_fixed_size(container, true);
        self.rows.push(Row {
            row,
            description,
            container,
            middle: None,
        });
        container
    }

    /// Lays the rows out anew when the list has another width: a scroll bar
    /// takes some of it away.
    fn settle(&mut self, ui: &mut Ui) {
        let width = ui.rect(self.content).w;
        if width == self.width {
            return;
        }
        self.width = width;
        // The containers keep their size when a row changes its own (§5.2), but not this one: the
        // buttons would lie under the scroll bar.
        for r in &self.rows {
            ui.set_fixed_size(r.container, false);
        }
        ui.recompute();
        for r in &self.rows {
            ui.set_fixed_size(r.container, true);
            if self.least > 0 {
                ui.keep_words(r.description, 0.5);
                let text = ui.text_height(r.description).ceil() as i32;
                ui.set_limits(r.row, [0, text.max(self.least)], [i32::MAX; 2]);
            }
            // Stretching has changed its size.
            if let Some(middle) = r.middle {
                ui.set_rel_size(middle, [1.0, 1.0]);
            }
            ui.relayout_group(r.container);
        }
        ui.recompute();
    }

    /// Parts of the rows that reach over a side of the list or into each other (tests).
    #[cfg(test)]
    pub(crate) fn sticking_out(&self, ui: &Ui) -> Vec<String> {
        let list = ui.rect(self.content);
        let mut out = Vec::new();
        for (i, r) in self.rows.iter().enumerate() {
            let parts = ui.children(r.container);
            let mut end = ui.rect(r.description).right();
            for part in parts {
                let rect = ui.rect(part);
                if rect.x < end || rect.right() > list.right() {
                    out.push(format!("row {i}: {rect:?} after {end} in {list:?}"));
                }
                end = rect.right();
            }
        }
        out
    }

    fn set_middle(&mut self, middle: NodeId) {
        if let Some(row) = self.rows.last_mut() {
            row.middle = Some(middle);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tick(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        rows: NodeId,
        font: &'static str,
        field: TickField,
        label: &str,
        tooltip: &str,
    ) {
        let container = self.row(ui, t, rows, font, label, tooltip, 0.625);
        let holder = ui.group(
            Some(container),
            Layout::rel(0.375, 1.0),
            false,
            Anchor::Center,
        );
        let tick = ui.tick_box(
            Some(holder),
            Layout::rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            "",
            StyleRef::Default,
        );
        ui.set_ignore_layout(tick, true);
        ui.set_tooltip(tick, Some(t.game(tooltip)));
        let fixed = field == TickField::Radiation && self.presets.no_radiation;
        ui.set_enabled(tick, !fixed);
        self.controls.push(Control::Tick { field, tick });
    }

    /// A square button as tall as the container; fixed, so the stretching
    /// container shrinks only the middle control.
    fn square(ui: &mut Ui, parent: NodeId, style: &str) -> NodeId {
        let b = ui.button(
            Some(parent),
            Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named(style),
        );
        ui.set_fixed_size(b, true);
        b
    }

    #[allow(clippy::too_many_arguments)]
    fn carousel(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        rows: NodeId,
        font: &'static str,
        field: CarouselField,
        label: &str,
        tooltip: &str,
        options: Vec<String>,
        hidden_tail: usize,
    ) {
        let container = self.row(ui, t, rows, font, label, tooltip, 0.55);
        let left = Self::square(ui, container, "GUIButtonToggleLeft");
        let middle = ui.frame(Some(container), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(middle, false);
        self.set_middle(middle);
        let shown = ui.text_box(
            Some(middle),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUITextBoxNoIcon"),
        );
        ui.set_focusable(shown, false);
        let right = Self::square(ui, container, "GUIButtonToggleRight");
        self.controls.push(Control::Carousel {
            field,
            left,
            right,
            label: shown,
            options,
            hidden_tail,
            index: 0,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn number(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        rows: NodeId,
        font: &'static str,
        field: NumberField,
        label: &str,
        tooltip: &str,
    ) {
        let container = self.row(ui, t, rows, font, label, tooltip, 0.55);
        let minus = Self::square(ui, container, "GUIMinusButton");
        ui.set_click_sound(minus, UiSound::Decrease);
        let text = ui.text_box(
            Some(container),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUITextBoxNoIcon"),
        );
        ui.set_tooltip(text, Some(t.game(tooltip)));
        self.set_middle(text);
        let plus = Self::square(ui, container, "GUIPlusButton");
        ui.set_click_sound(plus, UiSound::Increase);
        let (min, max, step, int) = match &field {
            NumberField::Missions => (
                MIN_MISSION_COUNT as f32,
                MAX_MISSION_COUNT as f32,
                1.0,
                true,
            ),
            NumberField::Float(key) => FLOAT_SETTINGS
                .iter()
                .find(|f| f.key == *key)
                .map_or((0.2, 2.0, 0.1, false), |f| (f.min, f.max, f.step, false)),
        };
        self.controls.push(Control::Number {
            field,
            minus,
            plus,
            text,
            min,
            max,
            step,
            value: min,
            int,
            held: 0.0,
        });
    }

    /// Puts a settings value into the controls (presets: floats rounded
    /// to one decimal).
    fn load(&mut self, ui: &mut Ui, s: &CampaignSettings) {
        let item_index = self
            .item_sets
            .iter()
            .position(|i| i.eq_ignore_ascii_case(&s.start_item_set));
        for control in &mut self.controls {
            match control {
                Control::Tick { field, tick } => ui.set_ticked(
                    *tick,
                    match field {
                        TickField::Tutorial => s.tutorial_enabled,
                        TickField::Radiation => s.radiation_enabled && !self.presets.no_radiation,
                        TickField::HuskWarning => s.show_husk_warning,
                    },
                ),
                Control::Carousel {
                    field,
                    label,
                    options,
                    index,
                    ..
                } => {
                    let found = match field {
                        CarouselField::ItemSet => item_index,
                        CarouselField::Balance => StartingBalance::ALL
                            .iter()
                            .position(|b| *b == s.starting_balance),
                        CarouselField::Hostility => WorldHostility::ALL
                            .iter()
                            .position(|h| *h == s.world_hostility),
                        CarouselField::Patdown => PatdownProbability::ALL
                            .iter()
                            .position(|p| *p == s.patdown_probability),
                    };
                    // Not found → the second option (§5.1).
                    *index = found.unwrap_or(1).min(options.len().saturating_sub(1));
                    let text = options.get(*index).cloned().unwrap_or_default();
                    ui.set_text_box_text(*label, &text);
                }
                Control::Number {
                    field,
                    text,
                    value,
                    int,
                    ..
                } => {
                    *value = match field {
                        NumberField::Missions => s.max_mission_count as f32,
                        NumberField::Float(key) => s.get_float(key).unwrap_or(1.0),
                    };
                    ui.set_text_box_text(*text, &format_number(*value, *int));
                }
            }
        }
        self.refresh_buttons(ui);
    }

    fn refresh_buttons(&self, ui: &mut Ui) {
        for control in &self.controls {
            if let Control::Number {
                minus,
                plus,
                value,
                min,
                max,
                ..
            } = control
            {
                ui.set_enabled(*minus, *value > *min);
                ui.set_enabled(*plus, *value < *max);
            }
        }
    }

    /// The settings built from the controls (OK, §5.3).
    pub fn collect(&self, ui: &Ui) -> CampaignSettings {
        let mut s = self.base.clone();
        let preset = ui.drop_down_selected(self.preset).unwrap_or(0);
        s.preset_name = preset
            .checked_sub(1)
            .and_then(|i| self.presets.presets.get(i))
            .map(|p| p.preset_name.clone())
            .unwrap_or_default();
        for control in &self.controls {
            match control {
                Control::Tick { field, tick } => {
                    let on = ui.ticked(*tick);
                    match field {
                        TickField::Tutorial => s.tutorial_enabled = on,
                        TickField::Radiation => s.radiation_enabled = on,
                        TickField::HuskWarning => s.show_husk_warning = on,
                    }
                }
                Control::Carousel { field, index, .. } => match field {
                    CarouselField::ItemSet => {
                        if let Some(id) = self.item_sets.get(*index) {
                            s.start_item_set.clone_from(id);
                        }
                    }
                    CarouselField::Balance => {
                        s.starting_balance =
                            StartingBalance::ALL[*index % StartingBalance::ALL.len()];
                    }
                    CarouselField::Hostility => {
                        s.world_hostility = WorldHostility::ALL[*index % WorldHostility::ALL.len()];
                    }
                    CarouselField::Patdown => {
                        s.patdown_probability =
                            PatdownProbability::ALL[*index % PatdownProbability::ALL.len()];
                    }
                },
                Control::Number { field, value, .. } => match field {
                    NumberField::Missions => s.set_max_mission_count(*value as i32),
                    NumberField::Float(key) => s.set_float(key, *value),
                },
            }
        }
        s
    }

    /// Handles events. Returns whether the player has changed anything.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> bool {
        self.settle(ui);
        let mut chosen = false;
        let mut user_change = false;
        let shift = ui.modifiers().shift;
        for event in events {
            match *event {
                UiEvent::Chosen(id, index) if id == self.preset => {
                    if let Some(p) = index
                        .checked_sub(1)
                        .and_then(|i| self.presets.presets.get(i))
                    {
                        let mut values = p.clone();
                        for f in FLOAT_SETTINGS {
                            if let Some(v) = values.get_float(f.key) {
                                values.set_float(f.key, (v * 10.0).round() / 10.0);
                            }
                        }
                        self.load(ui, &values);
                        chosen = true;
                    }
                }
                UiEvent::Toggled(id, _)
                    if self
                        .controls
                        .iter()
                        .any(|c| matches!(c, Control::Tick { tick, .. } if *tick == id)) =>
                {
                    user_change = true;
                }
                UiEvent::Clicked(id) => {
                    for control in &mut self.controls {
                        match control {
                            Control::Carousel {
                                left,
                                right,
                                label,
                                options,
                                hidden_tail,
                                index,
                                ..
                            } if *left == id || *right == id => {
                                let count = options.len() as i64;
                                let limit = if shift {
                                    count
                                } else {
                                    count - *hidden_tail as i64
                                };
                                if limit > 0 {
                                    let delta = if *right == id { 1 } else { -1 };
                                    let next = (*index as i64 + delta).clamp(-1, limit);
                                    *index = next.rem_euclid(limit) as usize;
                                    let text = options.get(*index).cloned().unwrap_or_default();
                                    ui.set_text_box_text(*label, &text);
                                }
                                user_change = true;
                            }
                            Control::Number {
                                minus,
                                plus,
                                text,
                                value,
                                min,
                                max,
                                step,
                                int,
                                ..
                            } if *minus == id || *plus == id => {
                                let delta = if *plus == id { *step } else { -*step };
                                *value = (*value + delta).clamp(*min, *max);
                                ui.set_text_box_text(*text, &format_number(*value, *int));
                                user_change = true;
                            }
                            _ => {}
                        }
                    }
                }
                UiEvent::TextChanged(id) => {
                    for control in &mut self.controls {
                        if let Control::Number {
                            text, value, int, ..
                        } = control
                            && *text == id
                        {
                            let raw = ui.text_box_text(id);
                            let clean: String = raw
                                .chars()
                                .filter(|c| c.is_ascii_digit() || *c == '-' || (!*int && *c == '.'))
                                .collect();
                            if clean != raw {
                                ui.set_text_box_text(id, &clean);
                            }
                            if clean.is_empty() || clean == "-" {
                                *value = 0.0;
                            } else if let Ok(v) = clean.parse::<f32>() {
                                *value = v;
                            }
                            user_change = true;
                        }
                    }
                }
                UiEvent::FocusLost(id) | UiEvent::Submitted(id) => {
                    for control in &mut self.controls {
                        if let Control::Number {
                            text,
                            value,
                            min,
                            max,
                            int,
                            ..
                        } = control
                            && *text == id
                        {
                            *value = value.clamp(*min, *max);
                            ui.set_text_box_text(id, &format_number(*value, *int));
                        }
                    }
                    if matches!(event, UiEvent::Submitted(_)) {
                        ui.release_focus();
                    }
                }
                _ => {}
            }
        }
        // Held number buttons repeat every 60 Hz step after 0.5 s (§5.3).
        self.step_time += dt;
        let steps = (self.step_time * 60.0) as u32;
        self.step_time -= steps as f32 / 60.0;
        for control in &mut self.controls {
            if let Control::Number {
                minus,
                plus,
                text,
                value,
                min,
                max,
                step,
                int,
                held,
                ..
            } = control
            {
                let dir = if ui.is_pressed(*plus) {
                    *step
                } else if ui.is_pressed(*minus) {
                    -*step
                } else {
                    *held = 0.0;
                    continue;
                };
                *held += dt;
                if *held > 0.5 && steps > 0 {
                    *value = (*value + dir * steps as f32).clamp(*min, *max);
                    ui.set_text_box_text(*text, &format_number(*value, *int));
                    user_change = true;
                }
            }
        }
        if user_change {
            ui.select_drop_down(self.preset, 0);
        }
        self.refresh_buttons(ui);
        user_change || chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_display() {
        assert_eq!(format_number(1.3000001, false), "1.3");
        assert_eq!(format_number(4.0, true), "4");
    }

    #[test]
    fn the_window_gives_back_what_it_was_opened_with() {
        use crate::input::{InputEvent, MouseButton};
        use crate::screens::net_lobby::tests::{Keys, plain_ui};
        let mut ui = plain_ui((1920, 1080));
        let settings = CampaignSettings {
            preset_name: String::new(),
            radiation_enabled: true,
            max_mission_count: 7,
            oxygen_multiplier: 0.5,
            world_hostility: WorldHostility::High,
            ..CampaignSettings::default()
        };
        let presets = Arc::default();
        let mut window = SettingsWindow::open(&mut ui, &Keys, &settings, presets, &[]);
        assert!(window.list.rows.iter().all(|r| ui.rect(r.container).w > 0));
        let ok = window.mb.buttons()[0];
        ui.recompute();
        let [x, y] = ui.rect(ok).center();
        ui.input(&InputEvent::PointerMoved([x as f32, y as f32]));
        let mut answer = None;
        for pressed in [None, Some(true), Some(false), None] {
            if let Some(pressed) = pressed {
                let button = MouseButton::Left;
                ui.input(&InputEvent::Button { button, pressed });
            }
            let events = ui.update(0.016);
            let given = window.update(&mut ui, &events, &Keys, 0.016);
            answer = answer.or(given);
        }
        assert_eq!(answer, Some(settings));
        window.close(&mut ui);
    }
}
