// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's place in the lobby: beginning one, loading one, leaving
//! it.
//! Rules: `docs/specs/net-lobby-screen.md` §5.1.

use std::sync::Arc;

use abyssal_config::CampaignSettings;
use abyssal_formats::save::SaveRecord;
use abyssal_formats::save::name::filter_save_name;

use super::model::{LobbyAction, LobbyContent, LobbyData};
use super::widgets::{named, px};
use crate::rect::Anchor;
use crate::screens::campaign_settings::SettingsList;
use crate::screens::load_game::missing_fresh;
use crate::screens::main_menu::MenuTexts;
use crate::screens::new_game::{group_thousands, random_seed};
use crate::screens::save_table::SaveTable;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The page with a new campaign.
const NEW: usize = 0;
/// The page with the saves.
const LOAD: usize = 1;

/// What a click asks the lobby for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum CampaignClick {
    /// Nothing.
    None,
    /// Load this save, after the checks.
    Load(Box<SaveRecord>),
}

/// The panel.
#[derive(Debug)]
pub(super) struct CampaignPanel {
    waiting: NodeId,
    running: NodeId,
    quit: NodeId,
    setup: NodeId,
    tabs: [NodeId; 2],
    pages: [NodeId; 2],
    page: usize,
    name: NodeId,
    seed: NodeId,
    settings: SettingsList,
    money: NodeId,
    /// The money of the settings, without the submarine's price.
    starting_money: i32,
    column: NodeId,
    table: Option<SaveTable>,
    load: NodeId,
    rollback: NodeId,
    saves: Option<Arc<Vec<SaveRecord>>>,
    chosen: Option<usize>,
}

impl CampaignPanel {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts, content: &LobbyContent) -> Self {
        let whole = |ui: &mut Ui| {
            let f = ui.frame(Some(parent), Layout::rel(1.0, 1.0), StyleRef::None);
            ui.set_focusable(f, false);
            f
        };
        let waiting = ui.text(
            Some(parent),
            Layout::rel(0.8, 0.5).anchor(Anchor::Center),
            &t.game("campaignstarting"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(waiting, Some("SubHeadingFont"), true, None);
        ui.set_focusable(waiting, false);

        let running = whole(ui);
        let middle = ui.group(
            Some(running),
            Layout::rel(0.9, 0.5).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(middle, 0, 0.05, true);
        let title = ui.text(
            Some(middle),
            Layout::rel(1.0, 0.3),
            &t.game("gamemode.multiplayercampaign"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), true, None);
        ui.set_focusable(title, false);
        let quit = button(ui, middle, Layout::rel(1.0, 0.3), &t.game("quitbutton"));

        let setup = whole(ui);
        let column = ui.group(Some(setup), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(column, 0, 0.0, true);
        let tab_h = px(ui, 24.0);
        let row = ui.group(
            Some(column),
            Layout::rel(1.0, 0.07).limits([0, tab_h], [i32::MAX; 2]),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(row, 0, 0.02, true);
        let tabs = ["NewCampaign", "LoadCampaign"].map(|key| {
            let b = ui.button(
                Some(row),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_auto_scale(b, true, false);
            b
        });
        let frame = ui.frame(
            Some(column),
            Layout::rel(1.0, 0.93),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_focusable(frame, false);
        ui.recompute();
        let pages = [(); 2].map(|()| {
            let page = ui.frame(
                Some(frame),
                Layout::rel(0.95, 0.95).anchor(Anchor::Center),
                StyleRef::None,
            );
            ui.set_focusable(page, false);
            page
        });

        let new = ui.group(
            Some(pages[NEW]),
            Layout::rel(1.0, 1.0),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(new, 0, 0.025, true);
        let line_h = ui.style_height("GUITextBox").unwrap_or(0).max(px(ui, 24.0));
        let width = ui.rect(new).w;
        let labelled = |ui: &mut Ui, key: &str, text: &str| {
            let line = ui.group(
                Some(new),
                Layout::abs(width, line_h),
                true,
                Anchor::CenterLeft,
            );
            ui.set_fixed_size(line, true);
            let label = ui.text(
                Some(line),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_auto_scale(label, true, false);
            ui.set_focusable(label, false);
            ui.text_box(
                Some(line),
                Layout::rel(0.5, 1.0),
                text,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            )
        };
        let name = labelled(ui, "SaveName", "");
        let seed = labelled(ui, "MapSeed", &random_seed());
        let list = ui.group(Some(new), Layout::rel(1.0, 0.6), false, Anchor::TopLeft);
        ui.set_group(list, 0, 0.0, true);
        let money_h = px(ui, 24.0);
        let money = ui.text(
            Some(new),
            Layout::abs(width, money_h),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_fixed_size(money, true);
        ui.set_text_options(money, Some("SmallFont"), false, None);
        ui.set_auto_scale(money, true, false);
        let green = named(ui, "Green");
        ui.set_text_color(money, green);
        ui.set_focusable(money, false);
        ui.recompute();
        let settings = CampaignSettings {
            preset_name: String::new(),
            tutorial_enabled: false,
            ..CampaignSettings::default()
        };
        let settings = SettingsList::build(
            ui,
            t,
            list,
            &settings,
            Arc::clone(&content.presets),
            &content.item_sets,
            false,
        );

        let button_h = ui.style_height("GUIButton").unwrap_or(px(ui, 30.0));
        let page_h = ui.rect(pages[LOAD]).h;
        let saves = ui.group(
            Some(pages[LOAD]),
            Layout::abs(width, (page_h - button_h - px(ui, 6.0)).max(1)),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(saves, 0, 0.03, true);
        let half = |anchor| Layout::abs(width * 45 / 100, button_h).anchor(anchor);
        let load = button(
            ui,
            pages[LOAD],
            half(Anchor::BottomRight),
            &t.game("LoadButton"),
        );
        let rollback = button(
            ui,
            pages[LOAD],
            half(Anchor::BottomLeft),
            &t.game("rollbackbutton"),
        );
        ui.set_tooltip(rollback, Some(t.game("backuptooltip")));

        let mut it = Self {
            waiting,
            running,
            quit,
            setup,
            tabs,
            pages,
            page: NEW,
            name,
            seed,
            settings,
            money,
            starting_money: 0,
            column: saves,
            table: None,
            load,
            rollback,
            saves: None,
            chosen: None,
        };
        it.turn(ui, NEW);
        it
    }

    fn turn(&mut self, ui: &mut Ui, page: usize) {
        self.page = page;
        for (i, (tab, shown)) in self.tabs.into_iter().zip(self.pages).enumerate() {
            ui.set_selected(tab, i == page);
            ui.set_visible(shown, i == page);
        }
    }

    pub fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent, d: &LobbyData) {
        let here = d.is_campaign();
        let setting_up = d.setting_up();
        let running = here && d.campaign_running && d.may_set_up;
        ui.set_visible(self.setup, setting_up);
        ui.set_visible(self.running, running);
        ui.set_visible(self.waiting, here && !setting_up && !running);
        let same = match (&self.saves, &d.saves) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.saves.clone_from(&d.saves);
            self.fill(ui, t, content);
        }
        self.show_money(ui, t, content, d);
    }

    /// Shows the saves the server has offered.
    fn fill(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent) {
        for old in ui.children(self.column) {
            ui.remove(old);
        }
        self.chosen = None;
        let mut table = SaveTable::build(ui, t, self.column, true);
        ui.recompute();
        let saves = self.saves.as_deref().map_or(&[][..], Vec::as_slice);
        table.fill(ui, t, saves, &content.packages, content.utc_offset);
        self.table = Some(table);
        self.refresh(ui);
    }

    fn refresh(&self, ui: &mut Ui) {
        ui.set_enabled(self.load, self.chosen.is_some());
        ui.set_visible(self.rollback, self.chosen.is_some());
    }

    fn show_money(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        d: &LobbyData,
    ) {
        self.starting_money = content.presets.initial_money(&self.settings.collect(ui));
        let sub = d.selected_sub.and_then(|i| d.subs.get(i));
        let left = (self.starting_money - sub.map_or(0, |s| s.price)).max(0);
        let text = t
            .game("campaignstartingmoney")
            .replace("[money]", &group_thousands(i64::from(left)));
        ui.set_text(self.money, &text);
    }

    /// The money a new campaign with the present settings begins with.
    pub fn starting_money(&self) -> i32 {
        self.starting_money
    }

    /// The start button of the lobby belongs to this panel now.
    pub fn starts(&self, d: &LobbyData) -> bool {
        d.setting_up() && self.page == NEW
    }

    /// The new campaign as chosen; `None` without a name, which then
    /// flashes.
    pub fn new_campaign(&self, ui: &mut Ui) -> Option<LobbyAction> {
        let name = ui.text_box_text(self.name).trim().to_owned();
        if name.is_empty() {
            let red = named(ui, "Red");
            ui.flash(self.name, Some(red));
            return None;
        }
        Some(LobbyAction::NewCampaign {
            name,
            seed: ui.text_box_text(self.seed),
            settings: Box::new(self.settings.collect(ui)),
        })
    }

    /// The save with this path on the server.
    pub fn save(&self, path: &str) -> Option<&SaveRecord> {
        let saves = self.saves.as_deref()?;
        saves.iter().find(|r| r.path.to_string_lossy() == path)
    }

    /// The packages that want a new campaign and that the save lacks.
    pub fn missing(content: &LobbyContent, save: &SaveRecord) -> Vec<String> {
        missing_fresh(&save.packages, &content.packages)
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> CampaignClick {
        if let UiEvent::Clicked(id) = *event
            && id == self.quit
        {
            out.push(LobbyAction::QuitCampaign);
        }
        if !d.setting_up() {
            return CampaignClick::None;
        }
        if let Some(chosen) = self.table.as_mut().and_then(|x| x.event(ui, event)) {
            self.chosen = Some(chosen);
            self.refresh(ui);
        }
        let saves = self.saves.as_deref();
        let save = saves.zip(self.chosen).and_then(|(s, i)| s.get(i));
        match *event {
            UiEvent::Clicked(id) if id == self.tabs[NEW] => self.turn(ui, NEW),
            UiEvent::Clicked(id) if id == self.tabs[LOAD] => self.turn(ui, LOAD),
            UiEvent::Clicked(id) if id == self.load => {
                if let Some(save) = save {
                    return CampaignClick::Load(Box::new(save.clone()));
                }
            }
            UiEvent::Clicked(id) if id == self.rollback => {
                if let Some(save) = save {
                    let path = save.path.to_string_lossy().into_owned();
                    out.push(LobbyAction::RequestBackups(path));
                }
            }
            UiEvent::TextChanged(id) if id == self.name => {
                let text = ui.text_box_text(id);
                let clean = filter_save_name(&text);
                if clean != text {
                    ui.set_text_box_text(id, &clean);
                }
            }
            _ => {}
        }
        CampaignClick::None
    }

    /// Each update, with all its events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        d: &LobbyData,
        events: &[UiEvent],
        dt: f32,
    ) {
        if !d.setting_up() {
            return;
        }
        if self.settings.update(ui, events, dt) {
            self.show_money(ui, t, content, d);
        }
        if let Some(table) = &self.table {
            table.update(ui);
        }
    }

    /// Tabs; name and seed; load, rollback and quit (tests).
    #[cfg(test)]
    pub fn parts(&self) -> ([NodeId; 2], [NodeId; 2], [NodeId; 3]) {
        (
            self.tabs,
            [self.name, self.seed],
            [self.load, self.rollback, self.quit],
        )
    }

    /// Which of the three faces is shown: waiting, a campaign, setting one up (tests).
    #[cfg(test)]
    pub fn face(&self, ui: &Ui) -> [bool; 3] {
        [self.waiting, self.running, self.setup].map(|id| ui.is_visible(id))
    }

    /// The list of saves (tests).
    #[cfg(test)]
    pub fn list(&self) -> Option<NodeId> {
        self.table.as_ref().map(SaveTable::list)
    }
}

fn button(ui: &mut Ui, parent: NodeId, layout: Layout, text: &str) -> NodeId {
    let b = ui.button(
        Some(parent),
        layout,
        text,
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_auto_scale(b, true, false);
    b
}
