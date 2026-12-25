// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server list: filters, the servers the caller knows, a panel about
//! the selected one, and joining by address. Also the boxes shown while
//! joining ([`JoinBox`]).
//!
//! Like the lobby it knows nothing of the network: the caller fills
//! [`ServerListData`] and carries out the [`ServerListAction`]s.
//! Rules: `docs/specs/net-lobby-screen.md`, parts B and C.

mod direct;
mod info;
mod joining;
mod model;
#[cfg(test)]
mod tests;

pub use joining::{JoinAnswer, JoinBox};
pub use model::{
    DEFAULT_PORT, SelectionMode, ServerAddress, ServerEntry, ServerFilters, ServerListAction,
    ServerListData, ServerPackage,
};

use direct::{DirectJoin, Entered};
use model::{Column, MODES};

use crate::color::Color;
use crate::hud::character::paint::gradient;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::host_server::PlayStyle;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::banner::set_favorite;
use crate::screens::net_lobby::widgets::{SearchBox, gap, named, px};
use crate::text::Alignment;
use crate::ui::{Layout, MenuOption, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// Width of the filters and of the info panel.
const SIDE: f32 = 0.2;
/// Longest player name.
const MAX_NAME_LEN: usize = 32;
/// Seconds until the servers may be asked again.
const REFRESH_INTERVAL: f32 = 3.0;
/// Ping whose colour is the worst one.
const WORST_PING: f32 = 200.0;
/// Unknown ping.
const DARK_RED: Color = Color::rgba(139, 0, 0, 255);

/// Which servers are listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Favorites,
    Recent,
}

impl Tab {
    const ALL: [Self; 3] = [Self::All, Self::Favorites, Self::Recent];

    fn key(self) -> &'static str {
        match self {
            Self::All => "ServerListTab.All",
            Self::Favorites => "ServerListTab.Favorites",
            Self::Recent => "ServerListTab.Recent",
        }
    }

    fn holds(self, s: &ServerEntry) -> bool {
        match self {
            Self::All => true,
            Self::Favorites => s.favorite,
            Self::Recent => s.recent,
        }
    }
}

/// The filters that are plain yes or no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    SameVersion,
    NoPassword,
    HideFull,
    HideEmpty,
    Style(usize),
    Mode(usize),
}

impl Filter {
    fn value(self, f: &mut ServerFilters) -> &mut bool {
        match self {
            Self::SameVersion => &mut f.same_version,
            Self::NoPassword => &mut f.no_password,
            Self::HideFull => &mut f.hide_full,
            Self::HideEmpty => &mut f.hide_empty,
            Self::Style(i) => &mut f.play_styles[i],
            Self::Mode(i) => &mut f.modes[i],
        }
    }
}

#[derive(Debug)]
struct Row {
    address: ServerAddress,
    frame: NodeId,
    name: NodeId,
}

/// The screen.
#[derive(Debug)]
pub struct ServerListScreen {
    root: NodeId,
    data: ServerListData,
    name: NodeId,
    tabs: [NodeId; 3],
    tab: Tab,
    filters: ServerFilters,
    ticks: Vec<(Filter, NodeId)>,
    search: SearchBox,
    /// Left panel, its button, the list's column, the info panel's button
    /// and the info panel.
    columns: [NodeId; 5],
    area: NodeId,
    folded: [bool; 2],
    headers: Vec<(Column, NodeId, NodeId)>,
    header_row: NodeId,
    list: NodeId,
    note: NodeId,
    /// Why Steam's servers are not there, below the list.
    notice: NodeId,
    rows: Vec<Row>,
    /// Width the rows were made for.
    width: i32,
    sort: (Column, bool),
    selected: Option<ServerAddress>,
    info: NodeId,
    favorite: Option<NodeId>,
    /// Back, refresh, direct join, join.
    buttons: [NodeId; 4],
    wait: f32,
    direct: Option<DirectJoin>,
    error: Option<MessageBox>,
    menu: Option<(NodeId, ServerAddress)>,
}

impl ServerListScreen {
    /// Builds the screen over everything built so far (the main menu's
    /// background stays visible around it).
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, data: &ServerListData) -> Self {
        let root = ui.canvas();
        let least = ui.screen().1 as i32;
        let menu = ui.frame(
            Some(root),
            Layout::rel(0.95, 0.85)
                .anchor(Anchor::Center)
                .limits([least, 0], [i32::MAX; 2]),
            StyleRef::Default,
        );
        let padded = ui.group(
            Some(menu),
            Layout::rel(0.98, 0.98).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(padded, 0, 0.02, true);
        let top = ui.group(Some(padded), Layout::rel(1.0, 0.15), false, Anchor::TopLeft);
        ui.set_group(top, 0, 0.0, true);
        let bottom = ui.group(Some(padded), Layout::rel(1.0, 0.85), false, Anchor::TopLeft);
        ui.set_group(bottom, 0, 0.0, true);

        // Top: title, name, tabs.
        let title = ui.text(
            Some(top),
            Layout::rel(1.0, 0.33),
            &t.game("JoinServer"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, Some(true));
        ui.set_text_padding(title, [0.0; 4]);
        ui.set_auto_scale(title, true, true);
        let row = ui.group(Some(top), Layout::rel(1.0, 0.33), true, Anchor::BottomLeft);
        ui.set_group(row, 0, 0.01, false);
        let who = ui.group(Some(row), Layout::rel(SIDE, 1.0), false, Anchor::BottomLeft);
        let tab_row = ui.group(
            Some(row),
            Layout::rel(1.0 - SIDE - 0.01, 0.5),
            true,
            Anchor::BottomLeft,
        );

        // Bottom: the three panels and the buttons.
        let area = ui.frame(Some(bottom), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(area, false);
        gap(ui, bottom, 1.0, 0.02);
        let button_h = ui.style_height("GUIButton").unwrap_or(px(ui, 37.0)).max(1);
        let bar = ui.group(
            Some(bottom),
            Layout::rel(1.0, 0.075).limits([0, button_h * 6 / 5], [i32::MAX; 2]),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(bar, 0, 0.02, true);
        let buttons = [
            "Back",
            "ServerListRefresh",
            "serverlistdirectjoin",
            "ServerListJoin",
        ]
        .map(|key| {
            let b = ui.button(
                Some(bar),
                Layout::rel(0.25, 0.9),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            b
        });
        ui.recompute();

        // The name box, its label above it (a group from the bottom up).
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);
        let r = ui.rect(who);
        let label = ui.text(
            Some(who),
            Layout::abs(r.w, (r.h - line).max(1)),
            &t.game("YourName"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(label, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(label, true, true);
        ui.set_ignore_layout(label, true);
        let name = ui.text_box(
            Some(who),
            Layout::abs(r.w, line),
            &data.player_name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(MAX_NAME_LEN));
        let tabs = Tab::ALL.map(|tab| {
            let b = ui.button(
                Some(tab_row),
                Layout::rel(0.33, 1.0),
                &t.game(tab.key()),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            );
            ui.set_auto_scale(b, true, false);
            b
        });

        // The panels; their places are set by `arrange`.
        let dark = Color::rgba(12, 14, 15, 255).mul_alpha(0.5);
        let mut panel = |color: Color| {
            let id = ui.frame(Some(area), Layout::rel(SIDE, 1.0), StyleRef::None);
            ui.set_color(id, color);
            ui.set_focusable(id, false);
            id
        };
        let [left, middle, right] = [dark, Color::TRANSPARENT, dark].map(&mut panel);
        let handle_h = px(ui, 150.0);
        let mut handle = || {
            ui.button(
                Some(area),
                Layout::rel(0.01, 1.0).limits([20, 0], [i32::MAX, handle_h]),
                "",
                Alignment::CENTER,
                StyleRef::Named("UIToggleButton"),
            )
        };
        let [fold_left, fold_right] = [handle(), handle()];
        let columns = [left, fold_left, middle, fold_right, right];
        ui.recompute();

        // Filters.
        let r = ui.rect(left);
        let title = ui.text(
            Some(left),
            Layout::abs(r.w, line),
            &t.game("FilterServers"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), false, None);
        ui.set_auto_scale(title, true, false);
        let word = format!("{}...", t.game("Search"));
        let search = SearchBox::build(ui, left, Layout::abs(r.w, line).offset(0, line), &word);
        let five = px(ui, 5.0);
        let list = ui.list_box(
            Some(left),
            Layout::abs(r.w * 49 / 50, r.h - 2 * line - five).anchor(Anchor::BottomLeft),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.set_list_spacing(list, five);
        let ticks = Self::build_filters(ui, t, list, data.filters);

        // The list with its column headers.
        let header_row = ui.group(
            Some(middle),
            Layout::rel(1.0, 0.05),
            true,
            Anchor::BottomLeft,
        );
        let total: f32 = Column::ALL.iter().map(|c| c.width()).sum();
        let headers = Column::ALL
            .into_iter()
            .map(|c| {
                let b = ui.button(
                    Some(header_row),
                    Layout::rel(c.width() / total, 1.0),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("GUIButtonSmall"),
                );
                ui.set_text_options(b, None, false, Some(true));
                ui.set_text_padding_of_label(b, [2.0, 0.0, 2.0, 0.0]);
                let words = t.game(c.key());
                ui.set_tooltip(b, Some(words));
                let faint = Color::WHITE.mul_alpha(0.5);
                ui.set_normal_button_color(b, faint);
                let arrow = ui.frame(
                    Some(b),
                    Layout::rel(0.5, 0.3)
                        .basis(ScaleBasis::BothHeight)
                        .anchor(Anchor::BottomCenter),
                    StyleRef::Named("GUIButtonVerticalArrow"),
                );
                ui.set_focusable(arrow, false);
                ui.set_visible(arrow, false);
                (c, b, arrow)
            })
            .collect();
        let list = ui.list_box(Some(middle), Layout::rel(1.0, 0.9), StyleRef::Default);
        ui.set_list_select_sound(list, true);
        let note = ui.text(
            Some(middle),
            Layout::rel(0.9, 0.5).anchor(Anchor::Center),
            "",
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(note, None, true, None);
        ui.set_focusable(note, false);
        let notice = ui.text(
            Some(middle),
            Layout::abs(1, 1).anchor(Anchor::BottomLeft),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(notice, None, true, None);
        ui.set_auto_scale(notice, true, true);
        ui.set_focusable(notice, false);
        let info = ui.list_box(Some(right), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(info, false);
        ui.set_list_scroll_always(info, true);
        ui.set_list_padding(info, [px(ui, 10.0); 4]);
        ui.set_list_spacing(info, five);

        let mut it = Self {
            root,
            data: data.clone(),
            name,
            tabs,
            tab: Tab::All,
            filters: data.filters,
            ticks,
            search,
            columns,
            area,
            folded: [false; 2],
            headers,
            header_row,
            list,
            note,
            notice,
            rows: Vec::new(),
            width: 0,
            sort: (Column::Name, true),
            selected: None,
            info,
            favorite: None,
            buttons,
            wait: 0.0,
            direct: None,
            error: None,
            menu: None,
        };
        it.arrange(ui);
        it.show_tab(ui, t, Tab::All);
        it
    }

    fn build_filters(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        list: NodeId,
        mut filters: ServerFilters,
    ) -> Vec<(Filter, NodeId)> {
        let content = ui.list_content(list);
        let header = |ui: &mut Ui, key: &str| {
            let h = px(ui, 28.0);
            let id = ui.text(
                Some(content),
                Layout::rel(1.0, 0.05).limits([0, h], [i32::MAX, h]),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SubHeadingFont"), false, None);
            ui.set_auto_scale(id, true, false);
            ui.set_focusable(id, false);
        };
        let mut ticks = Vec::new();
        let mut tick = |ui: &mut Ui, filter: Filter, words: String, tip: Option<String>| {
            let id = ui.tick_box(
                Some(content),
                Layout::rel(1.0, 0.05),
                &words,
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            ui.set_tooltip(id, tip);
            ui.set_ticked(id, *filter.value(&mut filters));
            ticks.push((filter, id));
        };
        for (filter, key) in [
            (Filter::SameVersion, "FilterSameVersion"),
            (Filter::NoPassword, "FilterPassword"),
            (Filter::HideFull, "FilterFullServers"),
            (Filter::HideEmpty, "FilterEmptyServers"),
        ] {
            tick(ui, filter, t.game(key), None);
        }
        header(ui, "ServerSettingsPlayStyle");
        for (i, style) in PlayStyle::ALL.into_iter().enumerate() {
            let name = style.name();
            let tip = t.game(&format!("servertagdescription.{name}"));
            let words = t.game(&format!("servertag.{name}"));
            tick(ui, Filter::Style(i), words, Some(tip));
        }
        header(ui, "gamemode");
        for (i, mode) in MODES.into_iter().enumerate() {
            tick(
                ui,
                Filter::Mode(i),
                t.game(&format!("GameMode.{mode}")),
                None,
            );
        }
        ticks
    }

    /// Places the panels: folded ones are gone, the list has the rest.
    fn arrange(&mut self, ui: &mut Ui) {
        ui.recompute();
        let r = ui.rect(self.area);
        let [left, fold_left, middle, fold_right, right] = self.columns;
        let side = (r.w as f32 * SIDE) as i32;
        let handle = ui.rect(fold_left);
        let known = self.selected.is_some();
        let shown = [!self.folded[0], !self.folded[1] && known];
        let from = if shown[0] { side } else { 0 };
        let to = r.w - if shown[1] { side } else { 0 };
        let y = (r.h - handle.h) / 2;
        ui.set_visible(left, shown[0]);
        ui.set_visible(right, shown[1]);
        ui.set_offset(right, [r.w - side, 0]);
        ui.set_offset(fold_left, [from, y]);
        ui.set_offset(fold_right, [to - handle.w, y]);
        ui.set_offset(middle, [from + handle.w, 0]);
        let w = (to - from - 2 * handle.w).max(1);
        ui.set_abs_size(middle, [w, r.h]);
        ui.set_enabled(fold_right, known);
        for (id, open, points_left) in [(fold_left, shown[0], true), (fold_right, shown[1], false)]
        {
            for part in ui.children(id) {
                ui.set_flip_horizontal(part, open == points_left);
            }
        }
        // Headers above the rows, without the list's edge and scroll bar.
        let head = (r.h / 20)
            .max(15)
            .max(ui.rect(self.header_row).h.min(r.h / 12));
        ui.set_abs_size(self.header_row, [w, head]);
        // Two lines for the notice, if there is one.
        let said = !self.data.notice.is_empty();
        let foot = if said { px(ui, 48.0).min(r.h / 6) } else { 0 };
        ui.set_visible(self.notice, said);
        ui.set_abs_size(self.notice, [w, foot.max(1)]);
        ui.set_text(self.notice, &self.data.notice);
        ui.set_anchor(self.list, Anchor::BottomLeft, Anchor::BottomLeft);
        ui.set_offset(self.list, [0, foot]);
        ui.set_abs_size(self.list, [w, r.h - head - foot]);
        self.width = 0;
    }

    fn entry(&self, address: &ServerAddress) -> Option<&ServerEntry> {
        self.data.servers.iter().find(|s| s.address == *address)
    }

    fn show_tab(&mut self, ui: &mut Ui, t: &dyn MenuTexts, tab: Tab) {
        self.tab = tab;
        for (k, b) in Tab::ALL.into_iter().zip(self.tabs) {
            ui.set_selected(b, k == tab);
        }
        self.select(ui, t, None);
        self.refill(ui, t, true);
        ui.set_list_scroll(self.list, 0.0);
    }

    /// Selects a server and shows its panel.
    fn select(&mut self, ui: &mut Ui, t: &dyn MenuTexts, address: Option<ServerAddress>) {
        let was = self.selected.is_some();
        self.selected = address;
        if was != self.selected.is_some() {
            self.folded[1] = false;
            self.arrange(ui);
        }
        ui.set_enabled(self.buttons[3], self.selected.is_some());
        self.show_info(ui, t);
    }

    fn show_info(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let content = ui.list_content(self.info);
        for old in ui.children(content) {
            ui.remove(old);
        }
        self.favorite = None;
        ui.set_list_scroll(self.info, 0.0);
        let Some(s) = self.selected.as_ref().and_then(|a| self.entry(a)) else {
            return;
        };
        ui.recompute();
        self.favorite = Some(info::fill(ui, self.info, t, s));
    }

    /// Brings the rows in line with the data. `all`: build every row anew.
    fn refill(&mut self, ui: &mut Ui, t: &dyn MenuTexts, all: bool) {
        let mut listed: Vec<&ServerEntry> = self
            .data
            .servers
            .iter()
            .filter(|s| self.tab.holds(s) && !s.is_broken())
            .collect();
        let (column, ascending) = self.sort;
        let ours = self.data.version;
        listed.sort_by(|a, b| column.compare(a, b, ascending, ours));
        let gone: Vec<Row> = self
            .rows
            .extract_if(.., |r| all || listed.iter().all(|s| s.address != r.address))
            .collect();
        for row in gone {
            ui.remove(row.frame);
        }
        ui.recompute();
        let content = ui.list_content(self.list);
        let mut rows = Vec::new();
        for s in &listed {
            match self.rows.iter().position(|r| r.address == s.address) {
                Some(i) => rows.push(self.rows.swap_remove(i)),
                None => rows.push(Self::build_row(ui, t, content, s, ours)),
            }
        }
        self.rows = rows;
        let order = self.rows.iter().map(|r| r.frame).collect();
        ui.set_children_order(content, order);
        self.width = 0;
        self.fit(ui, t);
        self.filter(ui, t);
        self.mark(ui);
        for (c, _, arrow) in &self.headers {
            ui.set_visible(*arrow, *c == column);
            ui.set_flip_vertical(*arrow, !ascending);
        }
    }

    fn build_row(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: NodeId,
        s: &ServerEntry,
        ours: [u32; 4],
    ) -> Row {
        let frame = ui.frame(
            Some(content),
            Layout::rel(1.0, 0.06).limits([0, 35], [i32::MAX; 2]),
            StyleRef::Named("ListBoxElement"),
        );
        let compatible = s.compatible(ours);
        let bright = if !s.answered {
            0.8
        } else if !compatible {
            0.5
        } else {
            1.0
        };
        let total: f32 = Column::ALL.iter().map(|c| c.width()).sum();
        let mut x = 0.0;
        let mut name = frame;
        for c in Column::ALL {
            let w = c.width() / total;
            let cell = ui.frame(
                Some(frame),
                Layout::rel(w, 1.0).rel_offset(x, 0.0),
                StyleRef::None,
            );
            x += w;
            ui.set_focusable(cell, false);
            let tick = |ui: &mut Ui, style: StyleRef<'_>, size: f32, on: bool| {
                let id = ui.tick_box(
                    Some(cell),
                    Layout::rel(size, size)
                        .basis(ScaleBasis::BothHeight)
                        .anchor(Anchor::Center),
                    "",
                    style,
                );
                ui.set_ticked(id, on);
                // Clicks and the tool tip belong to the row.
                ui.set_focusable(id, false);
            };
            let text = |ui: &mut Ui, words: &str, align: Alignment, color: Color| {
                let id = ui.text(
                    Some(cell),
                    Layout::rel(0.95, 0.95).anchor(Anchor::Center),
                    words,
                    align,
                    StyleRef::Named("GUIServerListTextBox"),
                );
                ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
                ui.set_color(id, Color::TRANSPARENT);
                ui.set_text_color(id, color);
                ui.set_focusable(id, false);
                id
            };
            let normal = named(ui, "TextColorNormal").mul_alpha(bright);
            match c {
                Column::Compatible => {
                    tick(ui, StyleRef::Default, 0.95, s.answered && compatible);
                }
                Column::Password => tick(
                    ui,
                    StyleRef::Named("GUIServerListPasswordTickBox"),
                    0.6,
                    s.has_password,
                ),
                Column::Name => {
                    let color = if s.dlc {
                        named(ui, "DlcServerColor").mul_alpha(bright)
                    } else if s.tags.modded {
                        named(ui, "ModdedServerColor").mul_alpha(bright)
                    } else {
                        normal
                    };
                    name = text(ui, "", Alignment::CENTER_LEFT, color);
                }
                Column::Started => tick(ui, StyleRef::Default, 0.95, s.game_started),
                Column::Players => {
                    let words = format!("{}/{}", s.players, s.max_players);
                    let id = text(ui, &words, Alignment::CENTER_RIGHT, normal);
                    ui.set_auto_scale(id, true, false);
                }
                Column::Ping => {
                    let (words, color) = match s.ping {
                        Some(ping) => {
                            let colors = ["Green", "Orange", "Red"].map(|c| named(ui, c));
                            let part = ping as f32 / WORST_PING;
                            (ping.to_string(), gradient(part, &colors))
                        }
                        None => ("?".to_owned(), DARK_RED),
                    };
                    let id = text(ui, &words, Alignment::CENTER_RIGHT, color);
                    ui.set_auto_scale(id, true, false);
                }
            }
        }
        ui.set_tooltip(frame, Some(row_tip(t, s, compatible)));
        Row {
            address: s.address.clone(),
            frame,
            name,
        }
    }

    /// Shortened texts for the present width.
    fn fit(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        for _ in 0..3 {
            ui.recompute();
            let area = ui.rect(ui.list_content(self.list));
            if area.w == self.width {
                return;
            }
            self.width = area.w;
            let list = ui.rect(self.list);
            let head = ui.rect(self.header_row);
            ui.set_offset(self.header_row, [area.x - list.x, 0]);
            ui.set_abs_size(self.header_row, [area.w, head.h]);
            ui.relayout_group(self.header_row);
            ui.recompute();
            for (c, b, _) in &self.headers {
                ui.set_text_truncated(*b, &t.game(c.key()).to_uppercase());
            }
            for row in &self.rows {
                if let Some(s) = self.entry(&row.address) {
                    ui.set_text_truncated(row.name, &s.name);
                }
            }
        }
    }

    fn filter(&self, ui: &mut Ui, t: &dyn MenuTexts) {
        let search = self.search.wanted(ui);
        let mut any = false;
        for row in &self.rows {
            let shown = self
                .entry(&row.address)
                .is_some_and(|s| self.filters.show(s, &search, self.data.version));
            ui.set_visible(row.frame, shown);
            any |= shown;
        }
        let note = if any {
            ""
        } else if !self.rows.is_empty() {
            "NoMatchingServers"
        } else if self.data.refreshing {
            "RefreshingServerList"
        } else {
            "NoServers"
        };
        let words = if note.is_empty() {
            String::new()
        } else {
            t.game(note)
        };
        ui.set_text(self.note, &words);
        ui.set_visible(self.note, !any);
    }

    fn mark(&self, ui: &mut Ui) {
        let row = self
            .selected
            .as_ref()
            .and_then(|a| self.rows.iter().position(|r| r.address == *a));
        ui.select_list_item(self.list, row.unwrap_or(usize::MAX));
    }

    /// Shows new data: rows of servers that did not change stay, as do the
    /// selection, the scroll position and what was typed.
    pub fn set_data(&mut self, ui: &mut Ui, t: &dyn MenuTexts, data: &ServerListData) {
        if *data == self.data {
            return;
        }
        let old = std::mem::replace(&mut self.data, data.clone());
        if old.player_name != data.player_name && ui.keyboard_focus() != Some(self.name) {
            ui.set_text_box_text(self.name, &data.player_name);
        }
        if old.notice != data.notice {
            self.arrange(ui);
        }
        let before = |a: &ServerAddress| old.servers.iter().find(|s| s.address == *a);
        let changed = |a: &ServerAddress| before(a) != self.entry(a);
        let stale: Vec<Row> = {
            let data_changed: Vec<bool> = self
                .rows
                .iter()
                .map(|r| old.version != data.version || changed(&r.address))
                .collect();
            let mut it = data_changed.into_iter();
            self.rows
                .extract_if(.., |_| it.next().unwrap_or(true))
                .collect()
        };
        for row in stale {
            ui.remove(row.frame);
        }
        let selected = self.selected.clone();
        let info_changed = selected
            .as_ref()
            .is_some_and(|a| before(a) != self.entry(a));
        if selected.as_ref().is_some_and(|a| self.entry(a).is_none()) {
            self.select(ui, t, None);
        } else if info_changed {
            let at = ui.list_scroll(self.info).0;
            self.show_info(ui, t);
            ui.recompute();
            ui.set_list_scroll(self.info, at);
        }
        let at = ui.list_scroll(self.list).0;
        self.refill(ui, t, false);
        ui.set_list_scroll(self.list, at);
    }

    /// The data shown now.
    pub fn data(&self) -> &ServerListData {
        &self.data
    }

    /// The caller could not find a typed host (`address` as typed): says so
    /// and lets the player correct it.
    pub fn address_failed(&mut self, ui: &mut Ui, t: &dyn MenuTexts, address: &str) {
        let body = t
            .game("invalidipaddress")
            .replace("[serverip]:[port]", address);
        if let Some(old) = self.error.take() {
            old.close(ui);
        }
        let buttons = [t.game("OK")];
        self.error = Some(MessageBox::build(
            ui,
            &t.game("error"),
            &body,
            &buttons,
            None,
        ));
    }

    /// Escape: closes the box on top; false when none is open.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if let Some(b) = self.error.take() {
            b.close(ui);
        } else if let Some(d) = self.direct.take() {
            d.close(ui);
        } else {
            return false;
        }
        true
    }

    /// Shows or hides the screen without its boxes.
    pub fn set_visible(&self, ui: &mut Ui, visible: bool) {
        ui.set_visible(self.root, visible);
    }

    /// Removes the screen and its boxes.
    pub fn close(mut self, ui: &mut Ui) {
        while self.escape(ui) {}
        if self.menu.take().is_some() {
            ui.close_context_menu();
        }
        ui.release_focus();
        ui.remove(self.root);
    }

    /// A name is needed to join; without one the box asks for it.
    fn has_name(&self, ui: &mut Ui) -> bool {
        if ui.text_box_text(self.name).trim().is_empty() {
            ui.flash(self.name, None);
            ui.focus_text_box(self.name);
            ui.push_sound(UiSound::PickItemFail);
            return false;
        }
        true
    }

    fn join_selected(&self, ui: &mut Ui, out: &mut Vec<ServerListAction>) {
        let Some(s) = self.selected.as_ref().and_then(|a| self.entry(a)) else {
            return;
        };
        if self.has_name(ui) {
            out.push(ServerListAction::Join {
                address: s.address.clone(),
                name: s.name.clone(),
            });
        }
    }

    /// Handles this update's events ([`Ui::update`]) and returns what the
    /// player did.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        dt: f32,
        t: &dyn MenuTexts,
    ) -> Vec<ServerListAction> {
        let mut out = Vec::new();
        for event in events {
            if let Some(b) = &self.error {
                if b.clicked(std::slice::from_ref(event)).is_some() {
                    if let Some(b) = self.error.take() {
                        b.close(ui);
                    }
                    if let Some(d) = &self.direct {
                        d.refuse(ui);
                    }
                }
                continue;
            }
            if self.direct.is_some() {
                self.direct_event(ui, t, event, &mut out);
                if !matches!(event, UiEvent::FocusLost(_)) {
                    continue;
                }
            }
            self.event(ui, t, event, &mut out);
        }
        self.search.update(ui);
        self.fit(ui, t);
        self.wait = (self.wait - dt).max(0.0);
        ui.set_enabled(self.buttons[1], self.wait <= 0.0);
        out
    }

    fn direct_event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<ServerListAction>,
    ) {
        let entered = self.direct.as_ref().and_then(|d| d.event(ui, event));
        match entered {
            None => return,
            Some(Entered::Bad(text)) => return self.address_failed(ui, t, &text),
            Some(Entered::Cancel) => {}
            Some(Entered::Join(address)) => out.push(ServerListAction::Join {
                address,
                name: String::new(),
            }),
            Some(Entered::Favorite(address)) => {
                // Known servers keep their name.
                let name = self
                    .entry(&address)
                    .map_or_else(|| "Server".to_owned(), |s| s.name.clone());
                out.push(ServerListAction::Favorite {
                    address,
                    name,
                    on: true,
                });
                self.show_tab(ui, t, Tab::Favorites);
            }
        }
        if let Some(d) = self.direct.take() {
            d.close(ui);
        }
    }

    fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        out: &mut Vec<ServerListAction>,
    ) {
        match *event {
            UiEvent::Clicked(id) => self.clicked(ui, t, id, out),
            UiEvent::Toggled(id, on) if Some(id) == self.favorite => {
                set_favorite(ui, id, t, on);
                if let Some(s) = self.selected.as_ref().and_then(|a| self.entry(a)) {
                    out.push(ServerListAction::Favorite {
                        address: s.address.clone(),
                        name: s.name.clone(),
                        on,
                    });
                }
            }
            UiEvent::Toggled(id, on) => {
                if let Some((filter, _)) = self.ticks.iter().find(|x| x.1 == id) {
                    *filter.value(&mut self.filters) = on;
                    self.filter(ui, t);
                    out.push(ServerListAction::Filters(self.filters));
                }
            }
            UiEvent::TextChanged(id) if id == self.search.field => self.filter(ui, t),
            UiEvent::TextChanged(id) if id == self.name => {
                out.push(ServerListAction::PlayerName(ui.text_box_text(id)));
            }
            UiEvent::Submitted(id) if id == self.name || id == self.search.field => {
                ui.release_focus();
            }
            UiEvent::Chosen(id, index) if id == self.list => {
                let address = self.rows.get(index).map(|r| r.address.clone());
                if address != self.selected {
                    self.select(ui, t, address);
                }
            }
            UiEvent::MouseClicked { double: true, .. } => {
                let on = self.selected.as_ref().and_then(|a| {
                    let row = self.rows.iter().find(|r| r.address == *a)?;
                    ui.mouse_is_on(row.frame).then_some(())
                });
                if on.is_some() {
                    self.join_selected(ui, out);
                }
            }
            UiEvent::SecondaryClicked(Some(_)) => {
                let row = self.rows.iter().find(|r| ui.mouse_is_on(r.frame));
                let server = row.and_then(|r| self.entry(&r.address));
                let Some((address, favorite)) = server.map(|s| (s.address.clone(), s.favorite))
                else {
                    return;
                };
                let key = if favorite {
                    "removefromfavorites"
                } else {
                    "addtofavorites"
                };
                let menu = ui.open_context_menu("", vec![MenuOption::new(t.game(key))]);
                self.menu = Some((menu, address));
            }
            UiEvent::MenuChosen(menu, _) => {
                let mine = self.menu.take_if(|m| m.0 == menu);
                if let Some(s) = mine.as_ref().and_then(|m| self.entry(&m.1)) {
                    out.push(ServerListAction::Favorite {
                        address: s.address.clone(),
                        name: s.name.clone(),
                        on: !s.favorite,
                    });
                }
            }
            _ => {}
        }
    }

    fn clicked(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        id: NodeId,
        out: &mut Vec<ServerListAction>,
    ) {
        if let Some(i) = self.tabs.iter().position(|b| *b == id) {
            return self.show_tab(ui, t, Tab::ALL[i]);
        }
        if let Some((column, _, _)) = self.headers.iter().find(|h| h.1 == id) {
            let again = self.sort.0 == *column;
            self.sort = (*column, !again || !self.sort.1);
            return self.refill(ui, t, false);
        }
        let [_, fold_left, _, fold_right, _] = self.columns;
        if id == fold_left || id == fold_right {
            let side = usize::from(id == fold_right);
            self.folded[side] = !self.folded[side];
            return self.arrange(ui);
        }
        match self.buttons.iter().position(|b| *b == id) {
            Some(0) => out.push(ServerListAction::Back),
            Some(1) => {
                self.wait = REFRESH_INTERVAL;
                out.push(ServerListAction::Refresh);
            }
            Some(2) if self.has_name(ui) => {
                self.direct = Some(DirectJoin::open(ui, t, self.data.steam));
            }
            Some(3) => self.join_selected(ui, out),
            _ => {}
        }
    }

    /// Texts that are cut off, stick out or run into a neighbour, as of the
    /// last update (`AGENTS.md` §5); the layout tests expect none.
    pub fn layout_problems(&self, ui: &Ui) -> Vec<String> {
        ui.text_problems()
    }
}

/// What the tool tip of a row says.
fn row_tip(t: &dyn MenuTexts, s: &ServerEntry, compatible: bool) -> String {
    let mut lines = vec![s.name.clone(), s.address.to_string()];
    if !s.answered {
        lines.push(t.game("ServerOffline"));
        return lines.join("\n");
    }
    if !compatible {
        let version = s.version.map(|v| v.to_string()).join(".");
        lines.push(
            t.game("ServerListIncompatibleVersion")
                .replace("[version]", &version),
        );
    }
    if s.has_password {
        lines.push(t.game("ServerListHasPassword"));
    }
    lines.push(t.game(if s.game_started {
        "ServerListRoundStarted"
    } else {
        "ServerListRoundNotStarted"
    }));
    if let Some(p) = s.packages.iter().find(|p| !p.installed) {
        lines.push(
            t.game("ServerListIncompatibleContentPackageWorkshopAvailable")
                .replace("[contentpackage]", &p.name),
        );
    }
    lines.join("\n")
}
