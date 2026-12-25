// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's list of submarines and the preview of one of them.
//! Rules: `docs/specs/net-lobby-screen.md` §4.

use super::model::{LobbyAction, LobbyData, LobbySub, SubKey, SubStatus, Team};
use super::modes::{VOTES_WIDTH, votes_header, votes_of, votes_text};
use super::widgets::{SearchBox, named, px, sub_header};
use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::new_game::{compare_names, group_thousands, sub_window};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// What a click on a submarine asks the lobby for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SubClick {
    /// Nothing more.
    None,
    /// The player has no team yet (PvP).
    NeedTeam,
    /// Ask whether to take it although packages are missing.
    Packages {
        /// The submarine.
        sub: SubKey,
        /// For the second team.
        enemy: bool,
        /// The missing packages.
        missing: Vec<String>,
    },
    /// Tell the player this (text key) as well.
    Warn(&'static str),
}

#[derive(Debug)]
struct Row {
    /// Index into the lobby's submarines.
    index: usize,
    frame: NodeId,
    name: NodeId,
    class: NodeId,
    price: NodeId,
    votes: NodeId,
    /// Icon and votes of both teams.
    teams: [(NodeId, NodeId); 2],
}

/// The list and the preview.
#[derive(Debug)]
pub(super) struct Subs {
    votes_word: NodeId,
    search: SearchBox,
    list: NodeId,
    rows: Vec<Row>,
    width: i32,
    preview: NodeId,
    /// The previewed submarine and the button of its picture.
    previewed: Option<(SubKey, Option<NodeId>)>,
}

/// The shown name.
pub(super) fn display_name(t: &dyn MenuTexts, sub: &LobbySub) -> String {
    if sub.display_name.is_empty() {
        t.game_opt(&format!("Submarine.Name.{}", sub.key.name))
            .unwrap_or_else(|| sub.key.name.clone())
    } else {
        sub.display_name.clone()
    }
}

/// Marks a text red for a rich tool tip.
fn red(text: &str) -> String {
    format!("\u{2016}color:gui.Red\u{2016}{text}\u{2016}end\u{2016}")
}

/// What is wrong with the local copy of a submarine.
pub(super) fn warnings(t: &dyn MenuTexts, sub: &LobbySub) -> Vec<String> {
    let mut out = Vec::new();
    if !sub.missing_packages.is_empty() {
        out.push(t.game("ContentPackageMismatch"));
    }
    match sub.status {
        SubStatus::Installed => {}
        SubStatus::Mismatch => out.push(t.game("SubDoesntMatch")),
        SubStatus::Missing => out.push(t.game("SubNotFound")),
    }
    out
}

fn class_text(t: &dyn MenuTexts, sub: &LobbySub) -> String {
    if sub.shuttle {
        t.game("Shuttle")
    } else {
        t.game(&format!("submarineclass.{}", sub.class))
    }
}

/// The order of the rows (§4).
fn order(d: &LobbyData) -> Vec<usize> {
    let mut out: Vec<usize> = (0..d.subs.len()).collect();
    let price = |i: usize| {
        let s = &d.subs[i];
        i64::from(s.price) + if s.campaign_compatible { 0 } else { 100_000 }
    };
    let campaign = d.is_campaign();
    out.sort_by(|&a, &b| {
        let by_price = if campaign {
            price(a).cmp(&price(b))
        } else {
            std::cmp::Ordering::Equal
        };
        by_price.then_with(|| compare_names(&d.subs[a].key.name, &d.subs[b].key.name))
    });
    out
}

/// The submarine the list marks: that of my team in PvP.
fn marked(d: &LobbyData) -> Option<usize> {
    if d.is_pvp() && d.me.team == Team::Team2 {
        d.selected_enemy_sub
    } else {
        d.selected_sub
    }
}

impl Subs {
    /// Builds the list into one column and the preview into another.
    pub fn build(ui: &mut Ui, parent: NodeId, beside: NodeId, t: &dyn MenuTexts) -> Self {
        let holder = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(holder, 0, 0.005, true);
        let header = sub_header(ui, holder, &t.game("Submarine"));
        let votes_word = votes_header(ui, header, t);
        let line = ui.style_height("GUITextBox").unwrap_or(px(ui, 30.0)).max(1);
        let row = Layout::rel(1.0, 0.05).limits([0, line], [i32::MAX, line]);
        let row = ui.frame(Some(holder), row, StyleRef::None);
        ui.set_focusable(row, false);
        let list = ui.list_box(Some(holder), Layout::rel(1.0, 0.93), StyleRef::Default);
        ui.set_list_select_sound(list, true);
        ui.recompute();
        let word = t.game("serverlog.filter");
        let search = SearchBox::build(ui, row, Layout::rel(1.0, 1.0), &word);
        let preview = ui.frame(Some(beside), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(preview, false);
        Self {
            votes_word,
            search,
            list,
            rows: Vec::new(),
            width: 0,
            preview,
            previewed: None,
        }
    }

    fn rebuild(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        let scroll = ui.list_scroll(self.list).0;
        for row in self.rows.drain(..) {
            ui.remove(row.frame);
        }
        let content = ui.list_content(self.list);
        let normal = named(ui, "TextColorNormal");
        let bad = named(ui, "Red");
        for index in order(d) {
            let sub = &d.subs[index];
            let frame = ui.frame(
                Some(content),
                Layout::rel(1.0, 0.1),
                StyleRef::Named("ListBoxElement"),
            );
            let text = |ui: &mut Ui, s: &str, align: Alignment, small: bool, color: Color| {
                let id = ui.text(
                    Some(frame),
                    Layout::rel(0.5, 1.0),
                    s,
                    align,
                    StyleRef::Default,
                );
                if small {
                    ui.set_text_options(id, Some("SmallFont"), false, None);
                    ui.set_text_padding(id, [0.0; 4]);
                }
                ui.set_text_color(id, color);
                ui.set_focusable(id, false);
                id
            };
            let warnings = warnings(t, sub);
            let color = sub.accent.unwrap_or(normal);
            let color = if warnings.is_empty() {
                color
            } else {
                color.mul_alpha(0.8)
            };
            let name = text(ui, "", Alignment::CENTER_LEFT, false, color);
            let unsuitable = d.is_campaign() && !sub.campaign_compatible;
            let class = text(
                ui,
                &class_text(t, sub),
                Alignment::CENTER_RIGHT,
                true,
                if unsuitable { bad } else { normal }.mul_alpha(0.8),
            );
            let dear = sub.price > d.starting_money;
            let price = text(
                ui,
                &t.game("currencyformat")
                    .replace("[credits]", &group_thousands(i64::from(sub.price))),
                Alignment::CENTER_RIGHT,
                true,
                if dear { bad } else { normal }.mul_alpha(0.8),
            );
            ui.set_visible(price, d.is_campaign());
            let votes = votes_text(ui, frame);
            let teams = ["CoalitionIcon", "SeparatistIcon"].map(|style| {
                let icon = ui.frame(Some(frame), Layout::rel(0.1, 1.0), StyleRef::Named(style));
                ui.set_focusable(icon, false);
                ui.set_visible(icon, d.is_pvp());
                let n = ui.text(
                    Some(icon),
                    Layout::rel(1.0, 1.0),
                    "",
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_padding(n, [0.0; 4]);
                ui.set_text_color(n, Color::WHITE);
                ui.set_focusable(n, false);
                (icon, n)
            });
            let about = sub.local.as_ref().map(|l| {
                t.game_opt(&format!("Submarine.Description.{}", l.info.name))
                    .unwrap_or_else(|| l.info.description.clone())
            });
            let tip: Vec<String> = about
                .into_iter()
                .chain([sub.package.clone()])
                .chain(warnings.iter().map(|w| red(w)))
                .filter(|s| !s.is_empty())
                .collect();
            ui.set_rich_tooltip(frame, (!tip.is_empty()).then(|| tip.join("\n")));
            self.rows.push(Row {
                index,
                frame,
                name,
                class,
                price,
                votes,
                teams,
            });
        }
        self.width = 0;
        self.fit(ui, t, d);
        self.filter(ui, t, d);
        ui.set_list_scroll(self.list, scroll);
    }

    /// Places the texts of the rows for the present width of the list.
    fn fit(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        for _ in 0..3 {
            ui.recompute();
            let width = ui.rect(ui.list_content(self.list)).w;
            if width == self.width {
                return;
            }
            self.width = width;
            let edge = px(ui, 10.0);
            let voting = d.settings.vote_subs && !d.is_pvp();
            // Abyssal: the class moves left of the votes, which the original
            // draws over it.
            let right = edge + if voting { px(ui, VOTES_WIDTH) } else { 0 };
            for row in &self.rows {
                let line = ui.text_height(row.class);
                let h = ((line * 2.3) as i32).max(ui.rect(self.list).h / 10).max(1);
                ui.set_limits(row.frame, [0, h], [i32::MAX, h]);
                let campaign = d.is_campaign();
                let class = ui.text_width(row.class).ceil() as i32 + 2;
                let price = ui.text_width(row.price).ceil() as i32 + 2;
                let column = class.max(if campaign { price } else { 0 }).min(width / 2);
                let place = |ui: &mut Ui, id: NodeId, h: i32, anchor: Anchor| {
                    ui.set_anchor(id, anchor, anchor);
                    ui.set_abs_size(id, [column, h]);
                    ui.set_offset(id, [right, 0]);
                };
                if campaign {
                    place(ui, row.class, h / 2, Anchor::BottomRight);
                    place(ui, row.price, h / 2, Anchor::TopRight);
                } else {
                    place(ui, row.class, h, Anchor::CenterRight);
                }
                let mut room = (width - right - column - edge / 2).min(width * 3 / 4);
                if d.is_pvp() {
                    let icon = (h * 9 / 10).min(room * 3 / 20);
                    room -= 2 * icon + edge / 2;
                    for (k, (id, _)) in row.teams.iter().enumerate() {
                        ui.set_anchor(*id, Anchor::CenterLeft, Anchor::CenterLeft);
                        ui.set_abs_size(*id, [icon, icon]);
                        ui.set_offset(*id, [room + k as i32 * icon, 0]);
                    }
                }
                ui.set_abs_size(row.name, [room.max(1), h]);
                if let Some(sub) = d.subs.get(row.index) {
                    ui.set_text_truncated(row.name, &display_name(t, sub));
                }
                let w = px(ui, VOTES_WIDTH);
                ui.set_abs_size(row.votes, [w, h]);
            }
        }
    }

    fn filter(&self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        let wanted = self.search.wanted(ui);
        for row in &self.rows {
            let shown = d.subs.get(row.index).is_some_and(|s| {
                wanted.is_empty() || display_name(t, s).to_lowercase().contains(&wanted)
            });
            ui.set_visible(row.frame, shown);
        }
    }

    fn mark(&self, ui: &mut Ui, index: Option<usize>) {
        let row = index.and_then(|i| self.rows.iter().position(|r| r.index == i));
        ui.select_list_item(self.list, row.unwrap_or(usize::MAX));
    }

    /// Brings the marked row into view.
    fn scroll_to(&self, ui: &mut Ui, index: usize) {
        ui.recompute();
        let area = ui.rect(ui.list_content(self.list));
        let Some(row) = self.rows.iter().find(|r| r.index == index) else {
            return;
        };
        let r = ui.rect(row.frame);
        let (at, hidden) = ui.list_scroll(self.list);
        if hidden <= 0 || (r.y >= area.y && r.bottom() <= area.bottom()) {
            return;
        }
        let top = r.y - area.y + (at * hidden as f32) as i32;
        let wanted = top - (area.h - r.h) / 2;
        ui.set_list_scroll(self.list, wanted as f32 / hidden as f32);
    }

    /// Shows a submarine in the preview.
    fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts, sub: Option<&LobbySub>) {
        for old in ui.children(self.preview) {
            ui.remove(old);
        }
        self.previewed = None;
        let Some(sub) = sub else { return };
        ui.recompute();
        let button = match &sub.local {
            Some(entry) => Some(sub_window(
                ui,
                self.preview,
                t,
                &entry.info,
                entry.vanilla,
                entry.preview.as_deref(),
            )),
            None => {
                self.show_header(ui, t, sub);
                None
            }
        };
        self.previewed = Some((sub.key.clone(), button));
    }

    /// The preview of a submarine without a local file.
    fn show_header(&self, ui: &mut Ui, t: &dyn MenuTexts, sub: &LobbySub) {
        let list = ui.list_box(
            Some(self.preview),
            Layout::rel(1.0, 0.5).anchor(Anchor::BottomCenter),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.recompute();
        let content = ui.list_content(list);
        let mut line = |s: &str, font: &'static str, color: Option<Color>| {
            let id = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                s,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some(font), true, None);
            ui.keep_words(id, 0.5);
            let h = ui.text_height(id).ceil() as i32;
            ui.set_limits(id, [0, h], [i32::MAX, h]);
            if let Some(c) = color {
                ui.set_text_color(id, c);
            }
            ui.set_focusable(id, false);
        };
        line(&display_name(t, sub), "LargeFont", None);
        line(&class_text(t, sub), "SubHeadingFont", None);
        let red = Color::rgba(255, 90, 90, 255);
        for warning in warnings(t, sub) {
            line(&warning, "Font", Some(red));
        }
    }

    pub fn sync(&mut self, ui: &mut Ui, t: &dyn MenuTexts, old: Option<&LobbyData>, d: &LobbyData) {
        let rebuild = old.is_none_or(|o| {
            o.subs.len() != d.subs.len()
                || o.subs.iter().zip(&d.subs).any(|(a, b)| !a.same_entry(b))
                || o.mode() != d.mode()
                || o.starting_money != d.starting_money
                || o.settings.vote_subs != d.settings.vote_subs
        });
        if rebuild {
            self.rebuild(ui, t, d);
        }
        let voting = d.settings.vote_subs;
        for row in &self.rows {
            let Some(sub) = d.subs.get(row.index) else {
                continue;
            };
            let votes = if voting && !d.is_pvp() {
                votes_of(sub.votes)
            } else {
                String::new()
            };
            ui.set_text(row.votes, &votes);
            let of_team = [
                (sub.votes, d.selected_sub),
                (sub.votes_team2, d.selected_enemy_sub),
            ];
            for ((icon, n), (votes, chosen)) in row.teams.into_iter().zip(of_team) {
                let lit = if voting {
                    votes > 0
                } else {
                    chosen == Some(row.index)
                };
                ui.set_enabled(icon, lit);
                let shown = if voting {
                    votes_of(votes)
                } else {
                    String::new()
                };
                ui.set_text(n, &shown);
            }
        }
        let now = marked(d);
        let key = |d: &LobbyData| marked(d).and_then(|i| d.subs.get(i)).map(|s| s.key.clone());
        let moved = old.is_none_or(|o| key(o) != key(d));
        if rebuild || moved {
            if voting && !moved {
                // The player's own vote stays marked.
                let mine = self.previewed.as_ref().map(|p| p.0.clone());
                let mine = d.subs.iter().position(|s| Some(&s.key) == mine.as_ref());
                self.mark(ui, mine.or(now));
            } else {
                self.mark(ui, now);
            }
            if moved && let Some(i) = now {
                self.scroll_to(ui, i);
            }
        }
        // The preview follows the server's choice, or shows the same
        // submarine again when its file has come.
        let shown = self.previewed.as_ref().map(|p| p.0.clone());
        let wanted = if moved {
            now.and_then(|i| d.subs.get(i))
        } else if rebuild {
            d.subs
                .iter()
                .find(|s| Some(&s.key) == shown.as_ref())
                .or_else(|| now.and_then(|i| d.subs.get(i)))
        } else {
            None
        };
        if rebuild || moved {
            self.show(ui, t, wanted);
        }
        ui.set_visible(self.votes_word, voting);
        ui.set_enabled(
            self.list,
            !d.campaign_running && (voting || d.may.select_sub),
        );
    }

    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> SubClick {
        match *event {
            UiEvent::TextChanged(id) if id == self.search.field => {
                self.filter(ui, t, d);
                ui.set_list_scroll(self.list, 0.0);
            }
            UiEvent::Clicked(id) => {
                if let Some((key, Some(button))) = &self.previewed
                    && *button == id
                {
                    out.push(LobbyAction::PreviewSub(key.clone()));
                }
            }
            UiEvent::Chosen(id, position) if id == self.list => {
                let row = self.rows.get(position).map(|r| r.index);
                if let Some((index, sub)) = row.and_then(|i| d.subs.get(i).map(|s| (i, s))) {
                    return self.chosen(ui, t, index, sub, d, out);
                }
            }
            _ => {}
        }
        SubClick::None
    }

    fn chosen(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        index: usize,
        sub: &LobbySub,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> SubClick {
        let back = |ui: &mut Ui| self.mark(ui, marked(d));
        if d.is_pvp() && d.me.team == Team::None {
            back(ui);
            return SubClick::NeedTeam;
        }
        if d.settings.vote_subs {
            out.push(LobbyAction::VoteSub(sub.key.clone()));
            self.show(ui, t, Some(sub));
            return SubClick::None;
        }
        if !d.may.select_sub || marked(d) == Some(index) {
            back(ui);
            return SubClick::None;
        }
        let enemy = d.is_pvp() && d.me.team == Team::Team2;
        if !sub.missing_packages.is_empty() {
            back(ui);
            return SubClick::Packages {
                sub: sub.key.clone(),
                enemy,
                missing: sub.missing_packages.clone(),
            };
        }
        out.push(LobbyAction::SelectSub {
            sub: sub.key.clone(),
            enemy,
        });
        if d.is_campaign() && !sub.campaign_compatible {
            SubClick::Warn("campaignsubincompatible")
        } else if d.is_campaign() && sub.price > d.starting_money {
            SubClick::Warn("campaignsubtooexpensive")
        } else {
            SubClick::None
        }
    }

    pub fn update(&mut self, ui: &mut Ui, t: &dyn MenuTexts, d: &LobbyData) {
        self.search.update(ui);
        self.fit(ui, t, d);
    }

    /// Search box, list and the rows in list order with their submarines'
    /// indices (tests).
    #[cfg(test)]
    pub fn parts(&self) -> (NodeId, NodeId, Vec<(usize, NodeId)>) {
        let rows = self.rows.iter().map(|r| (r.index, r.frame)).collect();
        (self.search.field, self.list, rows)
    }

    /// The previewed submarine and the button of its picture (tests).
    #[cfg(test)]
    pub fn previewed(&self) -> Option<&(SubKey, Option<NodeId>)> {
        self.previewed.as_ref()
    }
}
