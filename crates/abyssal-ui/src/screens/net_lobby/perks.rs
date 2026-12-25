// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's page of disembark perks, behind the second tab of the general settings.
//!
//! Rules: `docs/specs/net-lobby-screen.md` §7.2, `docs/specs/net-pvp.md` §5.

use super::model::{LobbyAction, LobbyContent, LobbyData, LobbyPerk, Team};
use super::widgets::{named, px};
use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, SelectMode, StyleRef, Ui, UiEvent};

/// Opacity of a perk nobody can choose now.
const FAINT: f32 = 0.1;

/// The page.
#[derive(Debug)]
pub(super) struct PerksPage {
    page: NodeId,
    list: NodeId,
    /// The names of the categories.
    headings: Vec<NodeId>,
    /// The perks' rows: the entry of the list, the number, the name and the cost.
    rows: Vec<(NodeId, u32, [NodeId; 2])>,
    footer: NodeId,
    /// Covers the list: there is nothing to choose.
    nothing: NodeId,
    /// Covers the list: first a team.
    first_a_team: NodeId,
    teams: [NodeId; 2],
}

/// The team whose perks the player sees: 0 or 1.
fn team(d: &LobbyData) -> Option<usize> {
    match d.me.team {
        _ if !d.is_pvp() => Some(0),
        Team::Team1 => Some(0),
        Team::Team2 => Some(1),
        Team::None => None,
    }
}

/// Without the perks that need another one that is not there.
fn without_orphans(content: &LobbyContent, mut chosen: Vec<u32>) -> Vec<u32> {
    let perk = |n: u32| content.perks.iter().find(|p| p.number == n);
    loop {
        let has = |id: &str| {
            { chosen.iter().filter_map(|n| perk(*n)) }
                .any(|p| p.identifier.eq_ignore_ascii_case(id))
        };
        let stays = |n: &u32| perk(*n).is_some_and(|p| p.prerequisite.as_deref().is_none_or(has));
        let kept: Vec<u32> = chosen.iter().copied().filter(stays).collect();
        if kept.len() == chosen.len() {
            return kept;
        }
        chosen = kept;
    }
}

/// Whether a perk can be chosen beside the `chosen` ones.
fn open(perk: &LobbyPerk, chosen: &[&LobbyPerk], useless: bool) -> bool {
    let has = |id: &str| { chosen.iter() }.any(|p| p.identifier.eq_ignore_ascii_case(id));
    !(useless && perk.needs_submarine)
        && perk.prerequisite.as_deref().is_none_or(has)
        && !perk.exclusive.iter().any(|id| has(id))
}

fn cover(ui: &mut Ui, page: NodeId) -> NodeId {
    let id = ui.frame(
        Some(page),
        Layout::rel(1.0, 1.0),
        StyleRef::Named("GUIBackgroundBlocker"),
    );
    ui.set_ignore_layout(id, true);
    ui.set_visible(id, false);
    id
}

/// A text in the middle of a cover.
fn notice(ui: &mut Ui, parent: NodeId, height: f32, text: &str, font: &'static str) {
    let at = if height < 1.0 {
        Alignment::BOTTOM_CENTER
    } else {
        Alignment::CENTER
    };
    let id = ui.text(
        Some(parent),
        Layout::rel(1.0, height),
        text,
        at,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some(font), true, None);
    let red = named(ui, "Red");
    ui.set_text_color(id, red);
    ui.set_focusable(id, false);
    ui.fit_words(&[id], 1.0);
}

/// A text that nearly vanishes when it is disabled.
fn faint_when_off(ui: &mut Ui, id: NodeId) {
    let usual = named(ui, "TextColorNormal");
    ui.set_text_state_colors(id, [usual, usual, usual, Color::WHITE.mul_alpha(FAINT)]);
}

impl PerksPage {
    /// Builds the page below the tabs; it is not shown yet.
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts, content: &LobbyContent) -> Self {
        let page = ui.group(
            Some(parent),
            Layout::rel(1.0, 0.934),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(page, 0, 0.0, true);
        // From the start: what is laid out together shares its room for good.
        ui.set_ignore_layout(page, true);
        let list = ui.list_box(Some(page), Layout::rel(1.0, 0.945), StyleRef::Default);
        ui.set_list_select_mode(list, SelectMode::Multiple);
        let least = px(ui, 28.0);
        let footer = ui.text(
            Some(page),
            Layout::rel(1.0, 0.055).limits([0, least], [i32::MAX; 2]),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::None,
        );
        ui.set_text_options(footer, Some("SubHeadingFont"), false, None);
        ui.set_color(footer, Color::BLACK.mul_alpha(0.8));
        ui.set_focusable(footer, false);
        ui.recompute();
        let (mut rows, mut headings) = (Vec::new(), Vec::new());
        let mut category = "";
        for perk in &content.perks {
            if perk.category != category {
                category = &perk.category;
                headings.push(Self::heading(ui, list, &perk.category_name));
            }
            let row = Self::row(ui, list, perk);
            rows.push((row.0, perk.number, row.1));
        }
        let nothing = cover(ui, page);
        notice(
            ui,
            nothing,
            1.0,
            &t.game("noperksavailable"),
            "SubHeadingFont",
        );
        let first_a_team = cover(ui, page);
        let halves = ui.group(
            Some(first_a_team),
            Layout::rel(1.0, 1.0),
            false,
            Anchor::TopLeft,
        );
        notice(
            ui,
            halves,
            0.3,
            &t.game("disembarkpointselectteam"),
            "LargeFont",
        );
        let buttons = ui.group(Some(halves), Layout::rel(1.0, 0.7), true, Anchor::TopLeft);
        let teams = ["CoalitionButton", "SeparatistButton"].map(|style| {
            ui.button(
                Some(buttons),
                Layout::rel(0.5, 0.5),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            )
        });
        ui.set_visible(page, false);
        Self {
            page,
            list,
            headings,
            rows,
            footer,
            nothing,
            first_a_team,
            teams,
        }
    }

    fn heading(ui: &mut Ui, list: NodeId, text: &str) -> NodeId {
        let content = ui.list_content(list);
        let frame = ui.frame(Some(content), Layout::rel(1.0, 0.15), StyleRef::None);
        ui.set_focusable(frame, false);
        let id = ui.text(
            Some(frame),
            Layout::rel(1.0, 1.0),
            text,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some("SubHeadingFont"), true, None);
        ui.set_focusable(id, false);
        ui.fit_words(&[id], 1.0);
        faint_when_off(ui, id);
        id
    }

    fn row(ui: &mut Ui, list: NodeId, perk: &LobbyPerk) -> (NodeId, [NodeId; 2]) {
        let content = ui.list_content(list);
        let row = ui.frame(
            Some(content),
            Layout::rel(1.0, 0.1),
            StyleRef::Named("ListBoxElement"),
        );
        let about = perk.description.clone();
        ui.set_tooltip(row, Some(about).filter(|a| !a.is_empty()));
        let inner = ui.group(Some(row), Layout::rel(1.0, 1.0), true, Anchor::CenterLeft);
        ui.set_group(inner, 0, 0.0, true);
        let cost = perk.cost.to_string();
        let parts = [
            (0.8, perk.name.as_str(), Alignment::CENTER_LEFT),
            (0.2, cost.as_str(), Alignment::CENTER_RIGHT),
        ];
        let texts = parts.map(|(w, text, at)| {
            let id = ui.text(
                Some(inner),
                Layout::rel(w, 1.0),
                text,
                at,
                StyleRef::Default,
            );
            ui.set_text_options(id, None, true, None);
            ui.set_focusable(id, false);
            faint_when_off(ui, id);
            id
        });
        ui.recompute();
        ui.fit_words(&texts, 1.0);
        (row, texts)
    }

    /// Shows the page or hides it.
    pub fn show(&self, ui: &mut Ui, shown: bool) {
        ui.set_visible(self.page, shown);
        ui.set_ignore_layout(self.page, !shown);
    }

    /// Puts the present choice into the page.
    pub fn sync(&self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent, d: &LobbyData) {
        let team = team(d);
        let chosen: &[u32] = team.map_or(&[], |k| &d.perks.chosen[k]);
        let known: Vec<&LobbyPerk> = { content.perks.iter() }
            .filter(|p| chosen.contains(&p.number))
            .collect();
        let may = team.is_some() && d.perks.may_choose;
        ui.set_enabled(self.list, may);
        for id in &self.headings {
            ui.set_enabled(*id, may);
        }
        let (mut any, mut left) = (false, d.perks.allowance);
        let mut selected = Vec::new();
        for (row, number, texts) in &self.rows {
            let Some(perk) = content.perks.iter().find(|p| p.number == *number) else {
                continue;
            };
            let open = open(perk, &known, d.perks.useless);
            any |= open;
            ui.set_enabled(*row, open);
            for id in texts {
                ui.set_enabled(*id, open && may);
            }
            if chosen.contains(number) {
                selected.push(*row);
                if !(d.perks.useless && perk.needs_submarine) {
                    left -= perk.cost;
                }
            }
        }
        ui.set_list_selection(self.list, &selected);
        ui.set_visible(self.nothing, !any);
        ui.set_visible(self.first_a_team, any && team.is_none());
        ui.set_visible(self.footer, team.is_some());
        let text = t.game("disembarkpointleft");
        ui.set_text(self.footer, &text.replace("[amount]", &left.to_string()));
        let color = if left < 0 { "Red" } else { "TextColorBright" };
        let color = named(ui, color);
        ui.set_text_color(self.footer, color);
    }

    /// A click on a perk or a team.
    pub fn event(
        &self,
        ui: &mut Ui,
        content: &LobbyContent,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) {
        match *event {
            UiEvent::Clicked(id) => {
                let picked = self.teams.iter().position(|b| *b == id);
                let picked = picked.map(|k| [Team::Team1, Team::Team2][k]);
                out.extend(picked.map(LobbyAction::Team));
            }
            UiEvent::SelectionChanged(id) if id == self.list => {
                let Some(team) = team(d).filter(|_| d.perks.may_choose) else {
                    return;
                };
                let rows = ui.list_selection(id);
                let numbers = { self.rows.iter() }
                    .filter(|r| rows.contains(&r.0))
                    .map(|r| r.1)
                    .collect();
                let perks = without_orphans(content, numbers);
                out.push(LobbyAction::Perks { team, perks });
            }
            _ => {}
        }
    }

    /// The row of a perk, the buttons of the teams and the covers (tests).
    #[cfg(test)]
    pub fn parts(&self, number: u32) -> (NodeId, [NodeId; 2], [NodeId; 2]) {
        let row = self.rows.iter().find(|r| r.1 == number);
        (
            row.expect("every perk has a row").0,
            self.teams,
            [self.nothing, self.first_a_team],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content() -> LobbyContent {
        let perk = |number: u32, id: &str, needs: Option<&str>, not: &[&str]| LobbyPerk {
            identifier: id.to_owned(),
            number,
            cost: 2,
            prerequisite: needs.map(str::to_owned),
            exclusive: not.iter().map(|s| (*s).to_owned()).collect(),
            needs_submarine: true,
            ..LobbyPerk::default()
        };
        LobbyContent {
            perks: vec![
                perk(1, "one", None, &[]),
                perk(2, "two", Some("One"), &[]),
                perk(3, "three", Some("two"), &[]),
                perk(4, "gun", None, &["cannon"]),
                perk(5, "cannon", None, &["gun"]),
            ],
            ..LobbyContent::default()
        }
    }

    #[test]
    fn what_needs_another_perk_goes_with_it() {
        let c = content();
        assert_eq!(without_orphans(&c, vec![1, 2, 3, 4]), [1, 2, 3, 4]);
        assert_eq!(without_orphans(&c, vec![2, 3, 4]), [4]);
        assert_eq!(without_orphans(&c, vec![1, 3]), [1]);
    }

    #[test]
    fn some_perks_exclude_each_other() {
        let c = content();
        let p = &c.perks;
        assert!(open(&p[0], &[], false) && !open(&p[0], &[], true));
        assert!(!open(&p[1], &[], false) && open(&p[1], &[&p[0]], false));
        assert!(!open(&p[4], &[&p[3]], false));
    }
}
