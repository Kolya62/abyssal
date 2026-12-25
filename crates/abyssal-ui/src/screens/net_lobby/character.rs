// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lobby's panel of the player's own character: spectating, being
//! away, the name, the jobs, the look and, in PvP, the team.
//! Rules: `docs/specs/net-lobby-screen.md` §8.

use std::sync::Arc;

use super::jobs::Jobs;
use super::kept::Kept;
use super::model::{LobbyAction, LobbyContent, LobbyData, Team};
use super::widgets::{gap, named, px};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::new_game::{AppearanceMenu, sanitize_name};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Longest name.
const MAX_NAME_LEN: usize = 32;
/// Tells the lobby's portraits from other screens' (`HeadPainter::new`).
const PORTRAITS: u8 = 7;

/// Colours of the team buttons: coalition, no preference, separatists.
const TEAMS: [(Team, Color); 3] = [
    (Team::Team1, Color::rgba(0, 110, 150, 255)),
    (Team::None, Color::rgba(100, 100, 100, 255)),
    (Team::Team2, Color::rgba(150, 110, 0, 255)),
];

/// The colour a team's players are listed in.
pub(super) fn team_color(team: Team) -> Color {
    match team {
        Team::None => Color::WHITE,
        Team::Team1 => TEAMS[0].1,
        Team::Team2 => TEAMS[2].1,
    }
}

/// May a player of `mine` join `wanted` when the teams have so many
/// members and may differ by `threshold` (0: any)? (§8.5)
fn open_team(mine: Team, wanted: Team, counts: [i32; 2], threshold: i32) -> bool {
    if threshold <= 0 || mine == wanted {
        return true;
    }
    let (to, from) = match wanted {
        Team::Team1 => (0, 1),
        Team::Team2 => (1, 0),
        Team::None => return true,
    };
    let leaves = i32::from(mine != Team::None);
    (counts[to] + 1) - (counts[from] - leaves) <= threshold
}

/// Everything below the two tick boxes; built anew when spectating ends.
#[derive(Debug)]
struct Sheet {
    root: NodeId,
    name: NodeId,
    tabs: [NodeId; 2],
    pages: [NodeId; 2],
    jobs: Jobs,
    look: AppearanceMenu,
    team_buttons: [NodeId; 3],
    pending: NodeId,
}

/// The panel.
#[derive(Debug)]
pub(super) struct Character {
    spectate: NodeId,
    afk: NodeId,
    ticks: NodeId,
    area: NodeId,
    note: NodeId,
    sheet: Option<Sheet>,
    /// Instead of the sheet: the character of the campaign.
    kept: Option<Kept>,
    tab: usize,
}

impl Character {
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts) -> Self {
        let whole = ui.group(Some(parent), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        ui.set_group(whole, 0, 0.0, true);
        let line = ui.style_height("GUITickBox").unwrap_or(px(ui, 30.0)).max(1);
        let ticks = ui.group(
            Some(whole),
            Layout::rel(1.0, 0.0).limits([0, line], [i32::MAX, line]),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(ticks, 0, 0.0, true);
        let tick = |ui: &mut Ui, w: f32, key: &str| {
            let id = ui.tick_box(
                Some(ticks),
                Layout::rel(w, 1.0),
                &t.game(key),
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            id
        };
        let spectate = tick(ui, 0.6, "spectatebutton");
        let afk = tick(ui, 0.4, "afkbutton");
        ui.set_tooltip(afk, Some(t.game("afkbutton.tooltip")));
        let area = ui.frame(Some(whole), Layout::rel(1.0, 0.9), StyleRef::None);
        ui.set_focusable(area, false);
        let note = ui.text(
            Some(area),
            Layout::rel(1.0, 1.0),
            &t.game("PlayingAsSpectator"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(note, None, true, None);
        ui.set_visible(note, false);
        Self {
            spectate,
            afk,
            ticks,
            area,
            note,
            sheet: None,
            kept: None,
            tab: 0,
        }
    }

    fn build_sheet(
        &self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        d: &LobbyData,
    ) -> Sheet {
        let root = ui.group(
            Some(self.area),
            Layout::rel(1.0, 1.0),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(root, 0, 0.0, true);
        let name = ui.text_box(
            Some(root),
            Layout::rel(1.0, 0.065),
            &d.me.name,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(MAX_NAME_LEN));
        gap(ui, root, 1.0, 0.006);
        let row = ui.group(Some(root), Layout::rel(1.0, 0.07), true, Anchor::TopLeft);
        ui.set_group(row, 0, 0.02, true);
        let tabs = ["JobPreferences", "CharacterAppearance"].map(|key| {
            ui.button(
                Some(row),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUITabButton"),
            )
        });
        let holder = ui.frame(Some(root), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(holder, false);
        let teams = ui.group(
            Some(root),
            Layout::rel(1.0, 0.04).limits([0, px(ui, 30.0)], [i32::MAX; 2]),
            true,
            Anchor::TopLeft,
        );
        ui.set_visible(teams, d.is_pvp());
        ui.set_ignore_layout(teams, !d.is_pvp());
        let middle = if d.settings.pvp_players_choose {
            "PvP.PickRandom"
        } else {
            "teampreference.nopreference"
        };
        let names = ["teampreference.team1", middle, "teampreference.team2"];
        let mut i = 0;
        let team_buttons = TEAMS.map(|(_, color)| {
            let b = ui.button(
                Some(teams),
                Layout::rel([0.3, 0.4, 0.3][i], 1.0),
                &t.game(names[i]),
                Alignment::CENTER,
                StyleRef::None,
            );
            i += 1;
            let dark = color.lerp(Color::BLACK, 0.7).mul_alpha(0.7);
            let [hover, selected] = [0.95, 0.8].map(|a| color.mul_alpha(a));
            let off = color.mul_alpha(0.25);
            ui.set_state_colors(b, [dark, hover, selected, selected, off]);
            let white = Color::WHITE;
            let grey = Color::rgba(128, 128, 128, 255);
            ui.set_text_state_colors(b, [white, white, white, grey]);
            ui.set_auto_scale(b, true, false);
            b
        });
        // The pages need their size: portraits and cards are measured.
        ui.recompute();
        ui.recompute();
        for tab in tabs {
            ui.set_auto_scale(tab, true, false);
        }
        // One scale for both words.
        let scale = tabs.map(|b| ui.text_scale(b));
        for tab in tabs {
            ui.freeze_text_scale(tab, scale[0].min(scale[1]));
        }
        let pages = [(); 2].map(|()| {
            let page = ui.frame(
                Some(holder),
                Layout::rel(1.0, 1.0),
                StyleRef::Named("GUIFrameListBox"),
            );
            ui.set_focusable(page, false);
            page
        });
        ui.recompute();
        let mut look = AppearanceMenu::build(
            ui,
            pages[1],
            t,
            content.art.as_ref().map(Arc::clone),
            &d.me.appearance,
            PORTRAITS,
        );
        let place = Layout::rel(1.0, 0.4)
            .anchor(Anchor::TopCenter)
            .rel_offset(0.0, 0.025);
        look.portrait(ui, pages[0], place);
        let mut jobs = Jobs::build(ui, pages[0]);
        jobs.set(ui, t, content, &d.me.jobs);

        let pending = ui.frame(
            Some(self.area),
            Layout::rel(1.0, 0.065)
                .anchor(Anchor::BottomCenter)
                .rel_offset(0.0, 0.03),
            StyleRef::Named("OuterGlow"),
        );
        ui.set_color(pending, Color::BLACK);
        ui.set_focusable(pending, false);
        let words = ui.text(
            Some(pending),
            Layout::rel(1.0, 1.0),
            &t.game("tabmenu.characterchangespending"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let orange = named(ui, "Orange");
        ui.set_text_color(words, orange);
        ui.set_text_options(words, None, true, None);
        ui.set_focusable(words, false);
        ui.keep_words(words, 0.6);
        let h = (ui.text_height(words) * 1.3) as i32;
        ui.set_limits(pending, [0, h], [i32::MAX; 2]);
        Sheet {
            root,
            name,
            tabs,
            pages,
            jobs,
            look,
            team_buttons,
            pending,
        }
    }

    fn show_tab(&mut self, ui: &mut Ui, tab: usize) {
        self.tab = tab;
        let Some(s) = &mut self.sheet else { return };
        for i in 0..2 {
            ui.set_selected(s.tabs[i], i == tab);
            ui.set_visible(s.pages[i], i == tab);
        }
        if tab != 0 {
            s.jobs.close(ui);
        }
    }

    /// Only the character, without the tick boxes above it.
    pub fn without_ticks(self, ui: &mut Ui) -> Self {
        ui.set_visible(self.ticks, false);
        ui.set_ignore_layout(self.ticks, true);
        ui.set_rel_size(self.area, [1.0, 1.0]);
        self
    }

    /// Escape: closes what the jobs opened; false when that is nothing.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if let Some(kept) = &mut self.kept {
            return kept.escape(ui);
        }
        self.sheet.as_mut().is_some_and(|s| s.jobs.escape(ui))
    }

    /// Removes the sheet and what it opened over the lobby.
    pub fn close(&mut self, ui: &mut Ui) {
        if let Some(mut s) = self.sheet.take() {
            s.jobs.close(ui);
            ui.remove(s.root);
            ui.remove(s.pending);
        }
        if let Some(kept) = self.kept.take() {
            kept.close(ui);
        }
    }

    fn show_sheet(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        d: &LobbyData,
        spectate: bool,
    ) {
        // Whoever is dead for good only watches anyway, and is told why.
        let dead = d.me.kept.as_ref().is_some_and(|k| k.dead.is_some());
        let spectate = spectate && !dead;
        ui.set_visible(self.note, spectate);
        if spectate {
            self.close(ui);
        } else if let Some(c) = &d.me.kept {
            if !self.kept.as_ref().is_some_and(|k| k.shows(c)) {
                self.close(ui);
                ui.recompute();
                self.kept = Some(Kept::build(ui, self.area, t, content, c));
            }
        } else if self.kept.is_some() {
            self.close(ui);
            self.show_sheet(ui, t, content, d, spectate);
        } else if self.sheet.is_none() {
            ui.recompute();
            self.sheet = Some(self.build_sheet(ui, t, content, d));
            self.show_tab(ui, self.tab);
        }
    }

    pub fn sync(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        old: Option<&LobbyData>,
        d: &LobbyData,
    ) {
        let me = &d.me;
        let was = old.map(|o| &o.me);
        if was.is_none_or(|w| w.spectate != me.spectate) {
            ui.set_ticked(self.spectate, me.spectate);
        }
        if was.is_none_or(|w| w.afk != me.afk) {
            ui.set_ticked(self.afk, me.afk);
        }
        ui.set_visible(self.spectate, d.owner || d.settings.allow_spectating);
        let dead = me.kept.as_ref().is_some_and(|k| k.dead.is_some());
        ui.set_enabled(self.spectate, !dead);
        ui.set_visible(self.afk, d.owner || d.settings.allow_afk);
        // The team row and its words belong to the mode.
        let mode = |d: &LobbyData| (d.is_pvp(), d.settings.pvp_players_choose);
        if old.is_some_and(|o| mode(o) != mode(d)) {
            self.close(ui);
        }
        let spectate = ui.ticked(self.spectate);
        let fresh = self.sheet.is_none();
        self.show_sheet(ui, t, content, d, spectate);
        let Some(s) = &mut self.sheet else { return };
        if !fresh {
            if was.is_none_or(|w| w.name != me.name) && ui.keyboard_focus() != Some(s.name) {
                ui.set_text_box_text(s.name, &me.name);
            }
            if was.is_none_or(|w| w.jobs != me.jobs) && s.jobs.jobs(content) != me.jobs {
                s.jobs.set(ui, t, content, &me.jobs);
            }
            if was.is_none_or(|w| w.appearance != me.appearance) {
                s.look.set(ui, t, &me.appearance);
            }
        }
        ui.set_visible(s.pending, me.changes_pending);
        if d.is_pvp() {
            let limit = if d.settings.pvp_players_choose {
                d.settings.pvp_balance_threshold
            } else {
                0
            };
            let open = |team| open_team(me.team, team, d.team_sizes, limit);
            let both = open(Team::Team1) && open(Team::Team2);
            for ((team, _), b) in TEAMS.into_iter().zip(s.team_buttons) {
                let on = if team == Team::None { both } else { open(team) };
                ui.set_enabled(b, on);
                let tip =
                    (!on && team != Team::None).then(|| t.game("PvP.TeamDisabledBecauseBalance"));
                ui.set_tooltip(b, tip);
                let chosen =
                    team == me.team && !(team == Team::None && d.settings.pvp_players_choose);
                ui.set_selected(b, chosen);
            }
        }
    }

    /// Unticks "away"; true if it was ticked.
    pub fn back(&self, ui: &mut Ui) -> bool {
        let away = ui.ticked(self.afk) && ui.is_visible(self.afk);
        if away {
            ui.set_ticked(self.afk, false);
            let green = named(ui, "Green");
            ui.flash(self.afk, Some(green));
        }
        away
    }

    /// Flashes the two teams: one has to be chosen first.
    pub fn flash_teams(&self, ui: &mut Ui) {
        if let Some(s) = &self.sheet {
            for b in [s.team_buttons[0], s.team_buttons[2]] {
                ui.flash(b, None);
            }
        }
    }

    /// Handles one event; true when a new name was accepted.
    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        event: &UiEvent,
        d: &LobbyData,
        out: &mut Vec<LobbyAction>,
    ) -> bool {
        match *event {
            UiEvent::Toggled(id, on) if id == self.spectate => {
                self.show_sheet(ui, t, content, d, on);
                out.push(LobbyAction::Spectate(on));
                return false;
            }
            UiEvent::Toggled(id, on) if id == self.afk => {
                out.push(LobbyAction::Afk(on));
                return false;
            }
            _ => {}
        }
        if let Some(kept) = &mut self.kept {
            kept.event(ui, t, event, out);
        }
        let Some(s) = &mut self.sheet else {
            return false;
        };
        if s.jobs.event(ui, t, content, event) {
            out.push(LobbyAction::Jobs(s.jobs.jobs(content)));
            return false;
        }
        if s.look.handle(ui, t, event) {
            return false;
        }
        match *event {
            UiEvent::Clicked(id) => {
                if let Some(tab) = s.tabs.iter().position(|b| *b == id) {
                    self.show_tab(ui, tab);
                } else if let Some(i) = s.team_buttons.iter().position(|b| *b == id) {
                    let mut i = i;
                    if TEAMS[i].0 == Team::None && d.settings.pvp_players_choose {
                        i = if fastrand::bool() { 0 } else { 2 };
                        ui.flash(s.team_buttons[i], Some(TEAMS[i].1));
                    }
                    for (k, b) in s.team_buttons.into_iter().enumerate() {
                        ui.set_selected(b, k == i);
                    }
                    if TEAMS[i].0 != d.me.team {
                        out.push(LobbyAction::Team(TEAMS[i].0));
                    }
                }
            }
            UiEvent::Submitted(id) if id == s.name => ui.release_focus(),
            UiEvent::FocusLost(id) if id == s.name => {
                let name = sanitize_name(&ui.text_box_text(id));
                if name.trim().is_empty() {
                    ui.set_text_box_text(id, &d.me.name);
                } else {
                    ui.set_text_box_text(id, &name);
                    if name != d.me.name {
                        out.push(LobbyAction::Name(name));
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    pub fn update(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        out: &mut Vec<LobbyAction>,
    ) {
        let Some(s) = &mut self.sheet else { return };
        s.jobs.update(ui, t, content);
        if let Some(look) = s.look.update(ui) {
            out.push(LobbyAction::Appearance(Box::new(look)));
        }
    }

    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        if let Some(kept) = &self.kept {
            kept.draw_custom(ui, id, list);
        }
        if let Some(s) = &self.sheet {
            s.look.draw_custom(ui, id, list);
        }
    }

    /// The page to show again after the lobby was rebuilt.
    pub fn tab(&self) -> usize {
        self.tab
    }

    /// Shows a page again.
    pub fn restore_tab(&mut self, ui: &mut Ui, tab: usize) {
        self.show_tab(ui, tab.min(1));
    }

    /// Spectate and away (tests).
    #[cfg(test)]
    pub fn ticks(&self) -> [NodeId; 2] {
        [self.spectate, self.afk]
    }

    /// Name box, page tabs, team buttons (tests).
    #[cfg(test)]
    pub fn parts(&self) -> Option<(NodeId, [NodeId; 2], [NodeId; 3])> {
        let s = self.sheet.as_ref()?;
        Some((s.name, s.tabs, s.team_buttons))
    }

    /// The character of the campaign (tests).
    pub fn kept(&self) -> Option<&Kept> {
        self.kept.as_ref()
    }

    /// The jobs and the look (tests).
    #[cfg(test)]
    pub fn sheet(&self) -> Option<(&Jobs, &AppearanceMenu)> {
        self.sheet.as_ref().map(|s| (&s.jobs, &s.look))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_stay_balanced() {
        let open = |mine, wanted, counts| open_team(mine, wanted, counts, 1);
        assert!(open(Team::None, Team::Team1, [0, 0]));
        assert!(!open(Team::None, Team::Team1, [1, 0]));
        assert!(open(Team::None, Team::Team2, [1, 0]));
        // Changing sides takes one from the other team: 2–1 → 1–2.
        assert!(open(Team::Team1, Team::Team2, [2, 1]));
        assert!(!open(Team::Team1, Team::Team2, [1, 1]));
        assert!(open(Team::Team1, Team::Team1, [5, 0]));
        assert!(open_team(Team::None, Team::Team1, [9, 0], 0));
    }
}
