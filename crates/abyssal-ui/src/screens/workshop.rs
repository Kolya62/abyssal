// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The Workshop in the Mods tab: the bar that chooses between the installed
//! mods and the popular ones, the list of these, and what one of them is.
//! Rules: `docs/specs/workshop-menu.md` §3.1, §10.1, §16. It knows nothing of Steam: the client tells it what to show
//! ([`Facts`]) and does what the player wants ([`Action`]).

use std::path::Path;
use std::sync::Arc;

use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

/// What the player wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The tab with the popular mods is shown, or no longer.
    Shown(bool),
    /// Mods that suit these words; none: the popular ones.
    Search(String),
    /// Another page of the list, from 1.
    Page(u32),
    /// An item is looked at.
    Look(u64),
    /// Subscribe to an item, or end that.
    Subscribe(u64, bool),
    /// Download the newer version of an item.
    Update(u64),
    /// The item's page in the browser.
    Open(u64),
    /// The Workshop in the browser.
    Browse,
}

/// How an item is on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Status {
    /// The player is not subscribed to it.
    #[default]
    Not,
    /// It is on its way: the part that is there.
    Loading(f32),
    /// It is here.
    Here,
    /// It is here, but there is a newer version.
    Old,
}

/// An item of the list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Item {
    /// Its number.
    pub id: u64,
    /// Its title.
    pub title: String,
    /// What its maker says, without marks for looks.
    pub about: String,
    /// Short facts: subscribers, size, tags.
    pub facts: Vec<String>,
    /// Its picture and the picture's size, once it is there.
    pub picture: Option<(Arc<Path>, [i32; 2])>,
    /// How it is here.
    pub status: Status,
}

/// What the tab shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// The items of the page.
    pub items: Vec<Item>,
    /// The page and how many there are.
    pub page: (u32, u32),
    /// Instead of a list: that it is loading, or why there is none.
    pub notice: Option<String>,
}

/// A row of the list.
#[derive(Debug)]
struct Row {
    id: u64,
    node: NodeId,
    picture: NodeId,
    status: NodeId,
}

/// What is shown of the chosen item.
#[derive(Debug)]
struct Details {
    id: u64,
    frame: NodeId,
    picture: NodeId,
    status: NodeId,
    /// Subscribe or not, download the newer version, look at it in the browser.
    buttons: [NodeId; 3],
}

/// The bar and the tab with popular mods.
#[derive(Debug)]
pub struct WorkshopPage {
    tabs: [NodeId; 2],
    browse: NodeId,
    page: NodeId,
    search: NodeId,
    list: NodeId,
    notice: NodeId,
    turn: [NodeId; 2],
    number: NodeId,
    side: NodeId,
    rows: Vec<Row>,
    details: Option<Details>,
    facts: Facts,
    shown: bool,
}

fn sprite(picture: &(Arc<Path>, [i32; 2])) -> SpriteDef {
    SpriteDef {
        texture: Some(Arc::clone(&picture.0)),
        source: Some([0, 0, picture.1[0], picture.1[1]]),
        size: [1.0; 2],
        overrides: Vec::new(),
    }
}

fn button_height(ui: &Ui) -> i32 {
    ui.style_height("GUIButtonSmall")
        .unwrap_or(20)
        .max((24.0 * ui.scale().scale) as i32)
}

fn tab_height(ui: &Ui) -> i32 {
    ((34.0 * ui.scale().scale) as i32).max(26)
}

impl WorkshopPage {
    /// How much of the Mods tab the bar takes at the top.
    #[must_use]
    pub fn bar_height(ui: &Ui) -> i32 {
        tab_height(ui) + button_height(ui) + 8
    }

    /// Builds the bar and the hidden tab into the Mods tab's page.
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let r = ui.rect(parent);
        let (high, line) = (tab_height(ui), button_height(ui));
        let half = r.w / 2;
        let mut x = 0;
        let tabs = [
            "workshopmenutab.InstalledMods",
            "workshopmenutab.PopularMods",
        ]
        .map(|key| {
            let at = Layout::abs(half, high).offset(x, 0);
            x += half;
            let style = StyleRef::Named("GUITabButton");
            let id = ui.button(Some(parent), at, &t.game(key), Alignment::CENTER, style);
            ui.set_auto_scale(id, true, false);
            id
        });
        ui.set_selected(tabs[0], true);
        let at = Layout::abs(r.w, line).offset(0, high + 4);
        let small = StyleRef::Named("GUIButtonSmall");
        let text = t.game("FindModsButton");
        let browse = ui.button(Some(parent), at, &text, Alignment::CENTER, small);
        ui.set_auto_scale(browse, true, false);

        let top = Self::bar_height(ui);
        let at = Layout::abs(r.w * 98 / 100, r.h - top).anchor(Anchor::BottomCenter);
        let page = ui.frame(Some(parent), at, StyleRef::None);
        ui.set_focusable(page, false);
        ui.recompute();
        let p = ui.rect(page);
        let gap = 6;
        // The list at the left, what an item is at the right.
        let wide = p.w * 52 / 100;
        let field = ui.style_height("GUITextBox").unwrap_or(30);
        let at = Layout::abs(wide, field);
        let search = ui.text_box(
            Some(page),
            at,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(search, Some(60));
        ui.set_tooltip(search, Some(t.game("Search")).filter(|s| s != "Search"));
        let bottom = p.h - line - gap;
        let at = Layout::abs(wide, bottom - field - gap).offset(0, field + gap);
        let list = ui.list_box(Some(page), at, StyleRef::Default);
        ui.set_list_scroll_always(list, true);
        ui.set_list_select_sound(list, true);
        let at = Layout::abs(wide - 20, line * 3).offset(10, field + gap + 20);
        let notice = ui.text(Some(page), at, "", Alignment::CENTER, StyleRef::Default);
        ui.set_text_options(notice, None, true, None);
        ui.set_focusable(notice, false);
        let third = wide / 3;
        let mut turn = [("Previous", 0), ("Next", wide - third)].map(|(key, x)| {
            let at = Layout::abs(third, line).offset(x, bottom + gap);
            let id = ui.button(Some(page), at, &t.game(key), Alignment::CENTER, small);
            ui.set_auto_scale(id, true, false);
            ui.set_enabled(id, false);
            id
        });
        let [previous, next] = &mut turn;
        let turn = [*previous, *next];
        let at = Layout::abs(third, line).offset(third, bottom + gap);
        let number = ui.text(Some(page), at, "", Alignment::CENTER, StyleRef::Default);
        let at = Layout::abs(p.w - wide - 2 * gap, p.h).anchor(Anchor::TopRight);
        let side = ui.frame(Some(page), at, StyleRef::Named("InnerFrame"));
        ui.set_visible(page, false);
        Self {
            tabs,
            browse,
            page,
            search,
            list,
            notice,
            turn,
            number,
            side,
            rows: Vec::new(),
            details: None,
            facts: Facts::default(),
            shown: false,
        }
    }

    /// Whether the popular mods are shown and not the installed ones.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// The buttons for the installed mods and for the popular ones.
    #[must_use]
    pub fn tabs(&self) -> [NodeId; 2] {
        self.tabs
    }

    /// The items in the list.
    #[must_use]
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// The row of an item, for tests and hints.
    #[must_use]
    pub fn row(&self, id: u64) -> Option<NodeId> {
        self.rows.iter().find(|r| r.id == id).map(|r| r.node)
    }

    /// The buttons of the item that is looked at: subscribe, update, browser.
    #[must_use]
    pub fn buttons(&self) -> Option<[NodeId; 3]> {
        self.details.as_ref().map(|d| d.buttons)
    }

    /// Shows what is so now.
    pub fn set_facts(&mut self, ui: &mut Ui, t: &dyn MenuTexts, facts: Facts) {
        if facts == self.facts {
            return;
        }
        let same = |a: &Facts, b: &Facts| {
            let ids = |f: &Facts| f.items.iter().map(|i| i.id).collect::<Vec<_>>();
            ids(a) == ids(b)
        };
        let rebuilt = !same(&facts, &self.facts);
        self.facts = facts;
        if rebuilt {
            self.build_rows(ui);
            let chosen = self.details.as_ref().map(|d| d.id);
            let there = chosen.is_some_and(|id| self.facts.items.iter().any(|i| i.id == id));
            if !there {
                self.look(ui, t, self.facts.items.first().map(|i| i.id));
            }
        }
        let text = self.facts.notice.clone().unwrap_or_default();
        ui.set_text(self.notice, &text);
        ui.set_visible(self.notice, !text.is_empty());
        let (page, pages) = self.facts.page;
        ui.set_enabled(self.turn[0], page > 1);
        ui.set_enabled(self.turn[1], page < pages);
        let number = if pages > 0 {
            format!("{page} / {pages}")
        } else {
            String::new()
        };
        ui.set_text(self.number, &number);
        for item in &self.facts.items {
            let status = status_text(item.status, t);
            if let Some(row) = self.rows.iter().find(|r| r.id == item.id) {
                ui.set_text(row.status, &status);
                ui.set_text_color(row.status, status_color(item.status));
                ui.set_image_sprite(row.picture, item.picture.as_ref().map(sprite));
            }
            if let Some(d) = self.details.as_ref().filter(|d| d.id == item.id) {
                ui.set_text(d.status, &status);
                ui.set_text_color(d.status, status_color(item.status));
                ui.set_image_sprite(d.picture, item.picture.as_ref().map(sprite));
                let subscribed = item.status != Status::Not;
                let key = if subscribed {
                    "WorkshopItemUnsubscribe"
                } else {
                    "DownloadButton"
                };
                ui.set_text(d.buttons[0], &t.game(key));
                ui.set_enabled(d.buttons[1], item.status == Status::Old);
            }
        }
    }

    fn build_rows(&mut self, ui: &mut Ui) {
        for row in self.rows.drain(..) {
            ui.remove(row.node);
        }
        ui.recompute();
        let content = ui.list_content(self.list);
        let wide = ui.rect(content).w;
        let high = ((64.0 * ui.scale().scale) as i32).max(48);
        for item in &self.facts.items {
            let at = Layout::abs(wide, high);
            let style = StyleRef::Named("ListBoxElement");
            let node = ui.frame(Some(content), at, style);
            let side = high - 8;
            let at = Layout::abs(side, side)
                .anchor(Anchor::CenterLeft)
                .offset(4, 0);
            let empty = SpriteDef {
                texture: None,
                source: None,
                size: [1.0; 2],
                overrides: Vec::new(),
            };
            let picture = ui.image_sprite(Some(node), at, empty, ScaleMode::SmallestExtent);
            ui.set_image_sprite(picture, None);
            ui.set_focusable(picture, false);
            let room = wide - side - 18;
            let mut line = |y: i32, high: i32, font: &'static str| {
                let at = Layout::abs(room, high).offset(side + 12, y);
                let id = ui.text(
                    Some(node),
                    at,
                    "",
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some(font), false, None);
                ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
                ui.set_focusable(id, false);
                id
            };
            let title = line(3, high * 2 / 5, "SubHeadingFont");
            let facts = line(3 + high * 2 / 5, high / 4, "SmallFont");
            let status = line(3 + high * 13 / 20, high / 4, "SmallFont");
            ui.recompute();
            ui.set_text_truncated(title, &item.title);
            let first = item.facts.first().cloned().unwrap_or_default();
            ui.set_text_truncated(facts, &first);
            self.rows.push(Row {
                id: item.id,
                node,
                picture,
                status,
            });
        }
        ui.set_list_scroll(self.list, 0.0);
    }

    /// Shows what an item is.
    fn look(&mut self, ui: &mut Ui, t: &dyn MenuTexts, id: Option<u64>) {
        if let Some(old) = self.details.take() {
            ui.remove(old.frame);
        }
        let found = id.and_then(|id| self.facts.items.iter().find(|i| i.id == id));
        let Some(item) = found.cloned() else {
            return;
        };
        let r = ui.rect(self.side);
        let (rim, line) = (8, button_height(ui));
        let inner = r.w - 2 * rim;
        let at = Layout::abs(inner, r.h - 2 * rim).anchor(Anchor::Center);
        let frame = ui.frame(Some(self.side), at, StyleRef::None);
        ui.set_focusable(frame, false);
        let mut y = 0;
        let mut row = |high: i32| {
            let at = Layout::abs(inner, high).offset(0, y);
            y += high + 3;
            at
        };
        let title = ui.text(
            Some(frame),
            row(line * 3 / 2),
            &item.title,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), false, None);
        ui.recompute();
        ui.set_text_truncated(title, &item.title);
        // The whole of a title that is cut.
        ui.set_tooltip(title, Some(item.title.clone()));
        let empty = SpriteDef {
            texture: None,
            source: None,
            size: [1.0; 2],
            overrides: Vec::new(),
        };
        let picture = ui.image_sprite(
            Some(frame),
            row(r.h * 28 / 100),
            empty,
            ScaleMode::SmallestExtent,
        );
        ui.set_image_sprite(picture, item.picture.as_ref().map(sprite));
        for fact in &item.facts {
            let side = Alignment::CENTER_LEFT;
            let id = ui.text(Some(frame), row(line * 4 / 5), "", side, StyleRef::Default);
            ui.set_text_options(id, Some("SmallFont"), false, None);
            ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
            ui.recompute();
            ui.set_text_truncated(id, fact);
        }
        let side = Alignment::CENTER_LEFT;
        let status = ui.text(Some(frame), row(line * 4 / 5), "", side, StyleRef::Default);
        ui.set_text_options(status, Some("SmallFont"), false, None);
        ui.set_text_padding(status, [2.0, 0.0, 2.0, 0.0]);
        // The buttons at the bottom, and the words of its maker between them and the facts.
        let foot = r.h - 2 * rim;
        let mut up = foot;
        let small = StyleRef::Named("GUIButtonSmall");
        let keys = [
            "WorkshopShowItemInSteam",
            "WorkshopItemUpdate",
            "DownloadButton",
        ];
        let [open, update, subscribe] = keys.map(|key| {
            up -= line + 4;
            let at = Layout::abs(inner, line).offset(0, up);
            let id = ui.button(Some(frame), at, &t.game(key), Alignment::CENTER, small);
            ui.set_auto_scale(id, true, false);
            id
        });
        let at = Layout::abs(inner, (up - y - 8).max(line)).offset(0, y);
        let list = ui.list_box(Some(frame), at, StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let content = ui.list_content(list);
        let wide = ui.rect(content).w - 6;
        for part in item.about.split('\n') {
            let side = Alignment::TOP_LEFT;
            let part = if part.trim().is_empty() { " " } else { part };
            let id = ui.text(
                Some(content),
                Layout::abs(wide, 0),
                part,
                side,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), true, None);
            ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
            let high = ui.fit_text_height(id);
            ui.set_abs_size(id, [wide, high]);
        }
        self.details = Some(Details {
            id: item.id,
            frame,
            picture,
            status,
            buttons: [subscribe, update, open],
        });
    }

    /// One frame: what the player wants. `installed`: the part of the page with the installed mods.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
        installed: NodeId,
    ) -> Vec<Action> {
        let mut out = Vec::new();
        for event in events {
            match event {
                UiEvent::Clicked(id) if self.tabs.contains(id) => {
                    let shown = *id == self.tabs[1];
                    if shown != self.shown {
                        self.shown = shown;
                        ui.set_visible(self.page, shown);
                        ui.set_visible(installed, !shown);
                        ui.set_selected(self.tabs[0], !shown);
                        ui.set_selected(self.tabs[1], shown);
                        out.push(Action::Shown(shown));
                    }
                }
                UiEvent::Clicked(id) if *id == self.browse => out.push(Action::Browse),
                UiEvent::Clicked(id) if self.turn.contains(id) => {
                    let page = self.facts.page.0;
                    let next = *id == self.turn[1];
                    out.push(Action::Page(if next {
                        page + 1
                    } else {
                        page.saturating_sub(1)
                    }));
                }
                UiEvent::Clicked(id) => {
                    let Some(d) = &self.details else { continue };
                    let item = self.facts.items.iter().find(|i| i.id == d.id);
                    let subscribed = item.is_some_and(|i| i.status != Status::Not);
                    let all = [
                        Action::Subscribe(d.id, !subscribed),
                        Action::Update(d.id),
                        Action::Open(d.id),
                    ];
                    let i = d.buttons.iter().position(|b| b == id);
                    out.extend(i.and_then(|i| all.into_iter().nth(i)));
                }
                UiEvent::Submitted(id) if *id == self.search => {
                    out.push(Action::Search(
                        ui.text_box_text(self.search).trim().to_owned(),
                    ));
                }
                UiEvent::SelectionChanged(id) if *id == self.list => {
                    let chosen = ui.list_selection(self.list);
                    let row = self.rows.iter().find(|r| chosen.contains(&r.node));
                    if let Some(id) = row.map(|r| r.id) {
                        self.look(ui, t, Some(id));
                        // The new page of the item gets its words with the next facts.
                        let facts = std::mem::take(&mut self.facts);
                        self.facts.items.clone_from(&facts.items);
                        self.set_facts(ui, t, facts);
                        out.push(Action::Look(id));
                    }
                }
                _ => {}
            }
        }
        out
    }
}

fn status_text(status: Status, t: &dyn MenuTexts) -> String {
    match status {
        Status::Not => String::new(),
        Status::Loading(part) if part > 0.0 => {
            format!(
                "{} {:.0} %",
                t.game("WorkshopItemDownloading"),
                part * 100.0
            )
        }
        Status::Loading(_) => t.game("WorkshopItemDownloadPending"),
        Status::Here => t.game("WorkshopItemInstalled"),
        Status::Old => t.game("WorkshopItemUpdate"),
    }
}

fn status_color(status: Status) -> Color {
    match status {
        Status::Not | Status::Here => Color::rgba(155, 213, 163, 255),
        Status::Loading(_) => Color::WHITE,
        Status::Old => Color::rgba(255, 165, 0, 255),
    }
}
