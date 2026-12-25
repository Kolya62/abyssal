// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The window with a server's settings: the server itself, the rounds,
//! rules against griefing with karma, and the bans.
//! Rules: `docs/specs/net-admin.md` §6.

mod bans;
mod karma;
mod message;
mod model;
mod rows;
mod side;
#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use model::{
    BanView, CargoItem, ServerSettingsAction, ServerSettingsContent, ServerSettingsData,
    SettingValue, SettingValues, WantedSettings,
};

use bans::{Bans, page};
use karma::Karma;
use message::Message;
use model::{GENERAL, GRIEFING, GRIEFING_TICKS, IDENTITY, PLAY_STYLES, RowSpec};
use rows::{Look, Row, drop, label, line, list_room};
use side::{Cargo, Monsters};

use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::widgets::{named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The tabs by the names in their keys.
const TABS: [&str; 4] = ["ServerIdentity", "General", "Antigriefing", "Banlist"];
/// The longest name.
const LONGEST: usize = 60;
/// The set of karma rules the player may change.
const CUSTOM: &str = "custom";
/// What disabled controls keep of their opacity: they stay readable.
const DIMMED: f32 = 0.8;

/// The box that asks for a new password.
#[derive(Debug)]
struct PasswordBox {
    frame: MessageBox,
    field: NodeId,
}

/// The window.
#[derive(Debug)]
pub struct ServerSettingsWindow {
    root: NodeId,
    blocker: NodeId,
    window: Rect,
    /// Where the tabs' pages lie.
    area: NodeId,
    tabs: [NodeId; 4],
    pages: [NodeId; 4],
    lists: [NodeId; 3],
    close: NodeId,
    content: Arc<ServerSettingsContent>,
    data: ServerSettingsData,
    name: NodeId,
    message: Message,
    password: NodeId,
    language: NodeId,
    language_base: Option<usize>,
    rows: Vec<Row>,
    karma: Karma,
    side_buttons: [NodeId; 2],
    monsters: Option<Monsters>,
    cargo: Option<Cargo>,
    bans: Bans,
    asking: Option<PasswordBox>,
}

fn small_note(ui: &mut Ui, list: NodeId, w: i32, text: &str) {
    let h = px(ui, 20.0);
    let row = line(ui, list, w, h);
    let id = label(ui, row, [w, h], text, "SmallFont", None);
    let color = named(ui, "Orange");
    ui.set_text_color(id, color);
}

/// A list without a border that fills a page: itself, its content and the width of that.
fn page_list(ui: &mut Ui, page: NodeId) -> (NodeId, NodeId, i32) {
    let list = ui.list_box(
        Some(page),
        Layout::rel(1.0, 1.0),
        StyleRef::Named("GUIListBoxNoBorder"),
    );
    ui.set_list_selectable(list, false);
    let gap = px(ui, 5.0);
    ui.set_list_spacing(list, gap);
    let (content, w) = list_room(ui, list);
    (list, content, w)
}

impl ServerSettingsWindow {
    /// Opens the window.
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: Arc<ServerSettingsContent>,
        data: &ServerSettingsData,
    ) -> Self {
        let canvas = ui.canvas();
        let root = ui.frame(Some(canvas), Layout::rel(1.0, 1.0), StyleRef::None);
        let full = Layout::rel(1.0, 1.0);
        let blocker = ui.button(
            Some(root),
            full,
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_click_silent(blocker);
        let area = ui.ui_rect();
        let w = (area.w / 2).max(400).min(area.w);
        let h = (area.h * 85 / 100).max(430).min(area.h);
        let window = ui.frame(
            Some(root),
            Layout::abs(w, h).anchor(Anchor::Center),
            StyleRef::Default,
        );
        ui.recompute();
        let window_rect = ui.rect(window);
        let edge = px(ui, 20.0);
        let (iw, ih) = (w - edge, h - edge);
        let inner = ui.group(
            Some(window),
            Layout::abs(iw, ih).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        let gap = (ih / 50).max(1);
        ui.set_group(inner, gap, 0.0, false);
        ui.recompute();
        let title_h = px(ui, 36.0);
        let title = ui.text(
            Some(inner),
            Layout::abs(iw, title_h),
            &t.game("serversettingsbutton"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.set_auto_scale(title, true, true);
        ui.set_focusable(title, false);
        let tab_h = (ih * 48 / 1000).max(px(ui, 24.0));
        let bar = ui.group(
            Some(inner),
            Layout::abs(iw, tab_h),
            true,
            Anchor::BottomLeft,
        );
        ui.set_fixed_size(bar, true);
        let tab_gap = iw / 100;
        ui.set_group(bar, tab_gap, 0.0, false);
        let tabs = TABS.map(|name| {
            let id = ui.button(
                Some(bar),
                Layout::abs((iw - 3 * tab_gap) / 4, tab_h),
                &t.game(&format!("ServerSettings{name}Tab")),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_auto_scale(id, true, false);
            id
        });
        let close_h = ui.style_height("GUIButton").unwrap_or(px(ui, 30.0));
        let area_h = (ih - title_h - tab_h - close_h - 3 * gap).max(1);
        let area = ui.frame(
            Some(inner),
            Layout::abs(iw, area_h),
            StyleRef::Named("InnerFrame"),
        );
        let foot = ui.frame(Some(inner), Layout::abs(iw, close_h), StyleRef::None);
        let close = ui.button(
            Some(foot),
            Layout::abs(iw / 4, close_h).anchor(Anchor::BottomRight),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(close, true, false);
        ui.recompute();
        let pages = TABS.map(|_| page(ui, area));

        let mut rows = Vec::new();
        let mut add = |ui: &mut Ui, list: NodeId, w: i32, spec: &RowSpec, look: Look| {
            let mark = data.without_effect.contains(&spec.setting);
            rows.push(Row::build(ui, t, list, w, *spec, look, mark));
        };
        let note = t.own("server-settings-without-effect", &[]);
        let marked = !data.without_effect.is_empty();

        // --- the server ---
        let (first, list, w) = page_list(ui, pages[0]);
        let field_h = ui.style_height("GUITextBox").unwrap_or(px(ui, 28.0));
        let row = line(ui, list, w, field_h);
        let half = [w - w / 2, field_h];
        label(ui, row, half, &t.game("ServerName"), "Font", None);
        let name = ui.text_box(
            Some(row),
            Layout::abs(w / 2, field_h),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(LONGEST));
        let message = Message::build(ui, t, list, w);
        add(
            ui,
            list,
            w,
            &RowSpec {
                setting: "PlayStyle",
                label: "ServerSettingsPlayStyle",
                tip: "",
                control: PLAY_STYLES,
            },
            Look::Plain,
        );
        let row = line(ui, list, w, field_h);
        label(ui, row, half, &t.game("Password"), "Font", None);
        let password = ui.button(
            Some(row),
            Layout::abs(w / 2, field_h),
            &t.game("ServerSettingsSetPassword"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(password, true, false);
        for spec in IDENTITY {
            add(ui, list, w, spec, Look::Plain);
        }
        let row = line(ui, list, w, field_h);
        label(ui, row, half, &t.game("Language"), "Font", None);
        let names: Vec<String> = content.languages.iter().map(|l| l.1.clone()).collect();
        let language = drop(ui, row, [w / 2, field_h], &names);
        ui.set_drop_down_list_size(language, 1.0, 5);

        // --- the rounds ---
        let (second, list, w) = page_list(ui, pages[1]);
        if marked {
            small_note(ui, list, w, &note);
        }
        for spec in GENERAL {
            add(ui, list, w, spec, Look::Plain);
        }
        let small = ui.style_height("GUIButtonSmall").unwrap_or(px(ui, 24.0));
        let row = line(ui, list, w, small + px(ui, 10.0));
        let side_gap = w / 20;
        ui.set_group(row, side_gap, 0.0, false);
        let mark = if marked { rows::MARK } else { "" };
        let side_buttons = [
            "ServerSettingsMonsterSpawns",
            "ServerSettingsAdditionalCargo",
        ];
        let side_buttons = side_buttons.map(|key| {
            let id = ui.button(
                Some(row),
                Layout::abs((w - side_gap) / 2, small),
                &format!("{}{mark}", t.game(key)),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmall"),
            );
            ui.set_auto_scale(id, true, false);
            id
        });

        // --- against griefing ---
        let (third, list, w) = page_list(ui, pages[2]);
        let lists = [first, second, third];
        if marked {
            small_note(ui, list, w, &note);
        }
        let ticks = Self::ticks(ui, list, w);
        for (i, spec) in GRIEFING_TICKS.iter().enumerate() {
            let (at, tw) = ticks.place(i);
            add(ui, at, tw, spec, Look::Small);
        }
        ticks.fit(ui);
        for spec in GRIEFING {
            add(ui, list, w, spec, Look::Plain);
        }
        let karma = Karma::build(ui, t, list, [w, area_h / 2], &content);
        ui.recompute();

        let bans = Bans::build(ui, pages[3]);
        let mut it = Self {
            root,
            blocker,
            window: window_rect,
            area,
            tabs,
            pages,
            lists,
            close,
            content,
            data: data.clone(),
            name,
            message,
            password,
            language,
            language_base: None,
            rows,
            karma,
            side_buttons,
            monsters: None,
            cargo: None,
            bans,
            asking: None,
        };
        it.sync(ui, t, None);
        if !data.may_edit {
            it.lock(ui);
        }
        it.select(ui, 0);
        it
    }

    /// The box with the tick boxes in two columns.
    fn ticks(ui: &mut Ui, list: NodeId, w: i32) -> Ticks {
        let frame = ui.list_box(Some(list), Layout::abs(w, 10), StyleRef::Default);
        ui.set_fixed_size(frame, true);
        ui.set_list_selectable(frame, false);
        ui.hide_list_scroll_bar(frame);
        ui.recompute();
        let content = ui.list_content(frame);
        let room = ui.rect(content).w;
        let gap = px(ui, 10.0);
        let row = ui.group(Some(content), Layout::abs(room, 10), true, Anchor::TopLeft);
        ui.set_fixed_size(row, true);
        ui.set_group(row, gap, 0.0, false);
        let column = (room - gap) / 2;
        let columns = [0, 1].map(|_| {
            let id = ui.group(Some(row), Layout::abs(column, 10), false, Anchor::TopLeft);
            ui.set_fixed_size(id, true);
            id
        });
        ui.recompute();
        Ticks {
            frame,
            row,
            columns,
            w: column,
            whole: w,
        }
    }

    /// Everything can be read, nothing changed: the player may not.
    fn lock(&self, ui: &mut Ui) {
        let mut roots: Vec<NodeId> = self.rows.iter().map(|r| r.root).collect();
        roots.extend(self.karma.rows.iter().map(|r| r.root));
        roots.extend([
            self.name,
            self.message.field,
            self.password,
            self.language,
            self.karma.drop,
        ]);
        for id in roots {
            ui.set_tree_enabled(id, false);
            ui.dim_disabled_tree(id, DIMMED);
        }
    }

    fn select(&mut self, ui: &mut Ui, tab: usize) {
        for (i, (&button, &page)) in self.tabs.iter().zip(&self.pages).enumerate() {
            ui.set_selected(button, i == tab);
            ui.set_visible(page, i == tab);
        }
        if tab != 1 {
            self.close_sides(ui);
        }
    }

    fn close_sides(&self, ui: &mut Ui) {
        let roots = [
            self.monsters.as_ref().map(Monsters::root),
            self.cargo.as_ref().map(Cargo::root),
        ];
        for root in roots.into_iter().flatten() {
            ui.set_visible(root, false);
        }
    }

    fn text_of(&self, setting: &str) -> &str {
        self.data.values.get(setting).map_or("", |v| v.text())
    }

    /// Shows the data; what the player has changed stays.
    fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, old: Option<&ServerSettingsData>) {
        for row in &mut self.rows {
            let Some(value) = self.data.values.get(row.setting()) else {
                continue;
            };
            if old.and_then(|o| o.values.get(row.setting())) != Some(value) {
                row.take(ui, t, value);
            }
        }
        let texts = [
            (self.name, "ServerName"),
            (self.message.field, "ServerMessageText"),
        ];
        for (field, setting) in texts {
            let text =
                |d: &ServerSettingsData| d.values.get(setting).map_or("", |v| v.text()).to_owned();
            let (new, before) = (text(&self.data), old.map(text));
            let touched = before.is_some_and(|b| ui.text_box_text(field) != b);
            if !touched && ui.text_box_text(field) != new {
                ui.set_text_box_text(field, &new);
            }
        }
        let wanted = self.text_of("Language");
        let at = { self.content.languages.iter() }.position(|l| l.0.eq_ignore_ascii_case(wanted));
        if at != self.language_base {
            let touched = ui.drop_down_selected(self.language) != self.language_base;
            if let Some(at) = at.filter(|_| !touched || old.is_none()) {
                ui.select_drop_down(self.language, at);
            }
            self.language_base = at;
        }
        self.sync_karma(ui, t, old);
        let edit = self.data.may_edit;
        if let Some(m) = &mut self.monsters {
            m.take(ui, &self.data.monsters);
        }
        if let Some(c) = &mut self.cargo {
            c.take(ui, &self.data.cargo, false);
        }
        for id in self.side_buttons {
            ui.set_enabled(id, !self.data.round_running);
        }
        if self.data.round_running {
            self.close_sides(ui);
        }
        ui.set_enabled(self.tabs[3], self.data.may_see_bans);
        let unban = edit && self.data.may_unban;
        self.bans.show(ui, t, &self.data.bans, unban);
    }

    fn sync_karma(&mut self, ui: &mut Ui, t: &dyn MenuTexts, old: Option<&ServerSettingsData>) {
        let same = |a: Option<&ServerSettingsData>, key: &str, b: &SettingValue| {
            a.and_then(|o| o.values.get(key)).is_some_and(|v| v == b)
        };
        for row in &mut self.karma.rows {
            if let Some(value) = self.data.values.get(row.setting())
                && !same(old, row.setting(), value)
            {
                row.take(ui, t, value);
            }
        }
        let wanted = self.text_of("KarmaPreset").to_owned();
        let at = { self.karma.names.iter() }.position(|n| n.eq_ignore_ascii_case(&wanted));
        if let Some(at) = at
            && (at != self.karma.base || old.is_none())
        {
            if ui.drop_down_selected(self.karma.drop) == Some(self.karma.base) || old.is_none() {
                ui.select_drop_down(self.karma.drop, at);
            }
            self.karma.base = at;
        }
        self.show_karma(ui);
    }

    fn row_value(&self, ui: &Ui, setting: &str) -> Option<SettingValue> {
        let row = self.rows.iter().find(|r| r.setting() == setting)?;
        row.value(ui)
    }

    /// The rules are there with karma on, and can be changed in the
    /// player's own set.
    fn show_karma(&self, ui: &mut Ui) {
        let on = { self.row_value(ui, "KarmaEnabled") }.is_some_and(|v| v.on());
        for id in [self.karma.drop, self.karma.list] {
            ui.set_visible(id, on);
        }
        let chosen = ui.drop_down_selected(self.karma.drop);
        let own = chosen.and_then(|i| self.karma.names.get(i));
        let edit = self.data.may_edit && own.is_some_and(|n| n == CUSTOM);
        for row in &self.karma.rows {
            ui.set_tree_enabled(row.root, edit);
            ui.dim_disabled_tree(row.root, DIMMED);
        }
    }

    /// Shows new data. What the player has changed and not sent stays.
    pub fn set_data(&mut self, ui: &mut Ui, t: &dyn MenuTexts, data: &ServerSettingsData) {
        if *data == self.data {
            return;
        }
        let old = std::mem::replace(&mut self.data, data.clone());
        self.sync(ui, t, Some(&old));
    }

    /// What the player has changed.
    fn wanted(&self, ui: &Ui) -> WantedSettings {
        if !self.data.may_edit {
            return WantedSettings::default();
        }
        let mut values: Vec<_> = self.rows.iter().filter_map(|r| r.changed(ui)).collect();
        let name = ui.text_box_text(self.name);
        if !name.trim().is_empty() && name != self.text_of("ServerName") {
            values.push(("ServerName", SettingValue::Text(name)));
        }
        let message = ui.text_box_text(self.message.field);
        if message != self.text_of("ServerMessageText") {
            values.push(("ServerMessageText", SettingValue::Text(message)));
        }
        let language = ui.drop_down_selected(self.language);
        if language != self.language_base
            && let Some(l) = language.and_then(|i| self.content.languages.get(i))
        {
            values.push(("Language", SettingValue::Text(l.0.clone())));
        }
        let preset = ui.drop_down_selected(self.karma.drop);
        let preset = preset.and_then(|i| self.karma.names.get(i));
        if let Some(name) = preset {
            // The set first: a server fills in its rules, and the player's changes come after.
            if !name.eq_ignore_ascii_case(self.text_of("KarmaPreset")) {
                values.push(("KarmaPreset", SettingValue::Text(name.clone())));
            }
            if name == CUSTOM {
                values.extend(self.karma.rows.iter().filter_map(|r| r.changed(ui)));
            }
        }
        WantedSettings {
            values,
            monsters: self.monsters.as_ref().and_then(|m| m.changed(ui)),
            cargo: self.cargo.as_ref().and_then(|c| c.changed(ui)),
        }
    }

    /// Sends what was changed and asks to be closed.
    pub fn leave(&self, ui: &Ui) -> Vec<ServerSettingsAction> {
        let wanted = self.wanted(ui);
        let change = (!wanted.is_empty()).then_some(ServerSettingsAction::Change(wanted));
        change
            .into_iter()
            .chain([ServerSettingsAction::Close])
            .collect()
    }

    /// Escape: closes the question for the password, or the window.
    pub fn escape(&mut self, ui: &mut Ui) -> Vec<ServerSettingsAction> {
        if let Some(b) = self.asking.take() {
            b.frame.close(ui);
            return Vec::new();
        }
        self.leave(ui)
    }

    /// Handles this update's events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        events: &[UiEvent],
    ) -> Vec<ServerSettingsAction> {
        let mut out = Vec::new();
        if let Some(cargo) = &self.cargo {
            cargo.update(ui);
        }
        self.message.update(ui, self.data.may_edit);
        for event in events {
            if self.asking.is_some() {
                out.extend(self.password_event(ui, event));
                continue;
            }
            match *event {
                UiEvent::Clicked(id) if id == self.close || id == self.blocker => {
                    return self.leave(ui);
                }
                UiEvent::Clicked(id) if id == self.password => self.ask_password(ui, t),
                UiEvent::Clicked(id) if self.side_buttons.contains(&id) => {
                    self.toggle_side(ui, t, id == self.side_buttons[1]);
                }
                UiEvent::Clicked(id) if self.tabs.contains(&id) => {
                    let tab = self.tabs.iter().position(|i| *i == id);
                    self.select(ui, tab.unwrap_or(0));
                }
                UiEvent::FocusLost(id) if id == self.name || id == self.message.field => {
                    if id == self.name && ui.text_box_text(id).trim().is_empty() {
                        let red = named(ui, "Red");
                        ui.flash(id, Some(red));
                        let name = self.text_of("ServerName").to_owned();
                        ui.set_text_box_text(id, &name);
                    }
                    let wanted = self.wanted(ui);
                    if !wanted.is_empty() {
                        out.push(ServerSettingsAction::Change(wanted));
                    }
                }
                UiEvent::Submitted(id) if id == self.name => ui.release_focus(),
                UiEvent::Chosen(id, set) if id == self.karma.drop => {
                    self.choose_karma(ui, t, set);
                }
                _ => {
                    if let Some(ban) = self.bans.event(ui, t, event) {
                        out.push(ServerSettingsAction::LiftBan(ban));
                    }
                }
            }
            for row in self.rows.iter_mut().chain(&mut self.karma.rows) {
                row.event(ui, t, event);
            }
            if let Some(cargo) = &mut self.cargo {
                cargo.event(ui, event);
            }
            if matches!(event, UiEvent::Toggled(..)) {
                self.show_karma(ui);
            }
        }
        out
    }

    /// The rules of the chosen set are shown at once.
    fn choose_karma(&mut self, ui: &mut Ui, t: &dyn MenuTexts, set: usize) {
        let name = self.karma.names.get(set);
        let values = { self.content.karma.iter() }.find(|k| Some(&k.0) == name);
        if let Some((_, values)) = values {
            for row in &mut self.karma.rows {
                if let Some(v) = values.get(row.setting()) {
                    row.show(ui, t, v);
                }
            }
        }
        self.show_karma(ui);
    }

    fn toggle_side(&mut self, ui: &mut Ui, t: &dyn MenuTexts, cargo: bool) {
        let place = [self.window, ui.rect(self.area)];
        let (content, edit) = (&self.content, self.data.may_edit);
        let root = if cargo {
            self.cargo.as_ref().map(Cargo::root)
        } else {
            self.monsters.as_ref().map(Monsters::root)
        };
        if let Some(root) = root {
            let shown = ui.is_visible(root);
            ui.set_visible(root, !shown);
        } else if cargo {
            let mut c = Cargo::build(ui, t, self.root, place, content, edit);
            c.take(ui, &self.data.cargo, true);
            self.cargo = Some(c);
        } else {
            let mut m = Monsters::build(ui, self.root, place, content, edit);
            m.take(ui, &self.data.monsters);
            self.monsters = Some(m);
        }
    }

    fn ask_password(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let buttons = [t.game("OK"), t.game("Cancel")];
        let size = [px(ui, 400.0), px(ui, 170.0)];
        let title = t.game("ServerSettingsSetPassword");
        let (frame, content) = MessageBox::build_custom(ui, &title, &buttons, [0.25, 0.1], size);
        ui.recompute();
        let h = ui.style_height("GUITextBox").unwrap_or(px(ui, 28.0));
        let w = ui.rect(content).w * 8 / 10;
        let field = ui.text_box(
            Some(content),
            Layout::abs(w, h).anchor(Anchor::TopCenter),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_masked(field, true);
        ui.recompute();
        ui.focus_text_box(field);
        self.asking = Some(PasswordBox { frame, field });
    }

    fn password_event(&mut self, ui: &mut Ui, event: &UiEvent) -> Option<ServerSettingsAction> {
        let asking = self.asking.as_ref()?;
        let answer = asking.frame.clicked(std::slice::from_ref(event));
        let entered = matches!(event, UiEvent::Submitted(id) if *id == asking.field);
        if answer.is_none() && !entered {
            return None;
        }
        let password = ui.text_box_text(asking.field);
        if let Some(b) = self.asking.take() {
            b.frame.close(ui);
        }
        (entered || answer == Some(0)).then_some(ServerSettingsAction::Password(password))
    }

    /// Removes the window.
    pub fn close(mut self, ui: &mut Ui) {
        if let Some(b) = self.asking.take() {
            b.frame.close(ui);
        }
        ui.release_focus();
        ui.remove(self.root);
    }

    /// The tabs, in order (for pictures of each).
    #[must_use]
    pub fn tabs(&self) -> [NodeId; 4] {
        self.tabs
    }

    /// The lists of the pages (for pictures of their ends).
    #[must_use]
    pub fn scrolled_lists(&self) -> Vec<NodeId> {
        let mut all = self.lists.to_vec();
        all.push(self.karma.list);
        all
    }

    /// The buttons that open the monsters and the additional cargo.
    #[must_use]
    pub fn side_buttons(&self) -> [NodeId; 2] {
        self.side_buttons
    }
}

/// The two columns of tick boxes.
struct Ticks {
    frame: NodeId,
    row: NodeId,
    columns: [NodeId; 2],
    /// The width of a column and of the frame.
    w: i32,
    whole: i32,
}

impl Ticks {
    /// The place of the `n`th tick box: they fill the lines from the left.
    fn place(&self, n: usize) -> (NodeId, i32) {
        (self.columns[n % 2], self.w)
    }

    fn fit(&self, ui: &mut Ui) {
        ui.recompute();
        let height = |ui: &Ui, id: &NodeId| {
            let rows = ui.children(*id);
            rows.iter().map(|r| ui.rect(*r).h).sum::<i32>()
        };
        let high = self.columns.iter().map(|c| height(ui, c)).max();
        let high = high.unwrap_or(0);
        for column in self.columns {
            ui.set_abs_size(column, [self.w, high]);
        }
        let room = ui.rect(self.row).w;
        ui.set_abs_size(self.row, [room, high]);
        // The list's own edges.
        let edge = px(ui, 16.0);
        ui.set_abs_size(self.frame, [self.whole, high + edge]);
        ui.recompute();
    }
}
