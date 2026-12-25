// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The in-game info tab menu: opening and closing, the frame and tab
//! buttons, and the Crew, Mission, Reputation, Submarine and Character
//! tabs.
//! Rules: docs/specs/tab-menu.md.
//!
//! Like the other HUDs it does not know the simulation: the client fills a
//! [`TabMenuModel`] and passes the frame's keys; the menu owns its GUI
//! tree, rebuilt whenever a tab is selected (§3.3).

pub(crate) mod build;
mod campaign;
mod character;
pub mod model;
mod rename;
pub mod rules;
mod talents;
#[cfg(test)]
mod talents_tests;
mod teams;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tooltip_install_tests;
mod wallets;

use abyssal_core::collections::HashMap;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::hud::portrait::Portrait;
use crate::input::InputEvent;
use crate::rect::Rect;
use crate::screens::main_menu::MenuTexts;
use crate::style::State;
use crate::ui::{NodeId, Ui, UiEvent, UiResources, UiSound};

pub(crate) use campaign::{draw_bar, faction_list, tier_color};
pub use model::{
    CampaignView, FactionView, GameMode, JobView, LocationView, MemberTalents, MemberView,
    MissionEntry, MissionTabView, SkillView, SubTreeView, SubView, TabMenuModel, TalentTreeView,
    TalentView, UnlockNotice,
};
pub use rules::Tab;
pub use talents::TalentAction;
pub use wallets::{MoneyAction, MoneyView, WalletView};

/// One frame of input (bindings resolved by the client).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TabMenuInput {
    /// The `InfoTab` binding was hit.
    pub info_tab: bool,
    /// Escape was hit.
    pub escape: bool,
    /// A text box has the keyboard focus (after the global Escape chain
    /// released it, §2.3).
    pub text_focus: bool,
    /// The game is paused (no session update, §2.2).
    pub paused: bool,
    /// The HUD is disabled.
    pub hud_disabled: bool,
    /// The top-left `TabMenuButton` was clicked (§2.4).
    pub button: bool,
    /// Up arrow hit (crew list selection).
    pub up: bool,
    /// Down arrow hit.
    pub down: bool,
    /// Seconds since the last frame.
    pub dt: f32,
}

/// What a frame returns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabMenuOutput {
    /// UI sounds.
    pub sounds: Vec<UiSound>,
    /// The menu is open: it blocks gameplay input and the mouse (§2.5).
    pub open: bool,
    /// The menu was opened or closed this frame.
    pub toggled: bool,
    /// What the player did in the talent tree.
    pub talents: Vec<TalentAction>,
    /// What the player wants done with money.
    pub money: Vec<MoneyAction>,
}

/// A custom-drawn component.
#[derive(Debug, Clone)]
pub(crate) enum Custom {
    /// A head portrait: top-left aligned (§4.5) or centred (§8.2).
    Head { head: Portrait, centred: bool },
    /// An icon fitted and centred in its rectangle.
    Icon { icon: Icon, color: Color },
    /// A location's picture: covers its rectangle, the rest is cut (§6.2).
    Cover { icon: Icon },
    /// A faction's background portrait (§7.4).
    Portrait { icon: Icon, color: Color },
    /// The reputation bar (§7.5).
    Bar { normalized: f32, min: f32, max: f32 },
    /// The experience bar (§8.4).
    Progress { value: f32 },
    /// The sprite of a style in the style's colour (§8.3 corner icons).
    Style(&'static str),
    /// A talent's icon on its button.
    Talent {
        icon: Icon,
        color: Color,
        button: NodeId,
    },
    /// How long a button has been held (`gui-layout.md` §10.4).
    Hold { part: f32 },
}

/// What the current build holds.
#[derive(Debug, Default)]
struct Built {
    tabs: Vec<(Tab, NodeId)>,
    holder: Option<NodeId>,
    /// The holder height before the first layout (§3.4).
    holder_build_h: i32,
    custom: HashMap<NodeId, Custom>,
    crew_list: Option<NodeId>,
    /// The lists of two teams instead of it.
    teams: Vec<teams::TeamList>,
    /// Row, character, alive at build.
    rows: Vec<(NodeId, u16, bool)>,
    /// The job and name column widths (§4.2).
    columns: (i32, i32),
    /// The width of the wallets' column (0: there is none).
    wallet_column: i32,
    panel: Option<NodeId>,
    manage: Option<(NodeId, u16)>,
    preview: Option<NodeId>,
    /// The character the Talents tab shows.
    talents_of: Option<u16>,
    /// The Talents tab was built for the controlled character.
    talents_for_controlled: bool,
    /// The talent area.
    talents: Option<talents::Area>,
    /// The root of the showcase popups.
    popups: Option<NodeId>,
    /// Wallets and salaries.
    money: wallets::Built,
    /// The button for another name, and whose.
    rename: Option<(NodeId, u16)>,
}

/// The info tab menu.
pub struct TabMenu {
    ui: Ui,
    open: bool,
    selected: Tab,
    built: Built,
    screen: (u32, u32),
    resized: bool,
    /// A mouse button was clicked or the wheel moved since the last frame.
    pointer_used: bool,
    actions: Vec<TalentAction>,
    money: wallets::State,
    /// Characters whose reset the player put off, and the refund points
    /// they had then: a new point asks again.
    declined: HashMap<u16, i32>,
    /// The submarine's picture was clicked (§5.1a).
    preview_wanted: bool,
    /// The question for another name.
    renaming: Option<rename::RenameBox>,
}

impl std::fmt::Debug for TabMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TabMenu")
            .field("open", &self.open)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl TabMenu {
    /// A closed menu with its own GUI tree.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            open: false,
            selected: Tab::Crew,
            built: Built::default(),
            screen,
            resized: false,
            pointer_used: false,
            actions: Vec::new(),
            money: wallets::State::default(),
            declined: HashMap::default(),
            preview_wanted: false,
            renaming: None,
        })
    }

    /// The full-screen preview of the submarine was asked for (once).
    pub fn take_preview(&mut self) -> bool {
        std::mem::take(&mut self.preview_wanted)
    }

    /// The GUI tree (tests, measurements).
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
            && self.screen != (*w, *h)
        {
            self.screen = (*w, *h);
            self.ui.resize((*w, *h));
            self.resized = true;
        }
        self.pointer_used |= matches!(
            ev,
            InputEvent::Button { pressed: false, .. } | InputEvent::Wheel(_)
        );
        self.ui.input(ev);
    }

    /// The menu is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The selected tab (kept across openings, §1).
    pub fn selected(&self) -> Tab {
        self.selected
    }

    /// The tab buttons present in the current build, in order.
    pub fn tab_buttons(&self) -> Vec<(Tab, Rect)> {
        self.built
            .tabs
            .iter()
            .map(|(t, id)| (*t, self.ui.rect(*id)))
            .collect()
    }

    /// The talent buttons of the current build with their identifiers, and
    /// the Reset and Apply buttons.
    pub fn talent_buttons(&self) -> Vec<(String, Rect)> {
        let Some(a) = &self.built.talents else {
            return Vec::new();
        };
        let named = |n: &str, id| (n.to_owned(), self.ui.rect(id));
        a.slots
            .iter()
            .map(|s| named(&s.talent.identifier, s.button))
            .chain([
                named("reset", a.footer.reset),
                named("apply", a.footer.apply),
            ])
            .collect()
    }

    /// The selected-character panel, if one is shown (§4.4).
    pub fn panel(&self) -> Option<Rect> {
        self.built.panel.map(|p| self.ui.rect(p))
    }

    /// Toggles the menu (§2.1): opens it unless the mode is a tutorial or
    /// a conversation is open; otherwise closes it. Returns the new state.
    pub fn toggle(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) -> bool {
        if self.open {
            self.close();
        } else if model.mode != GameMode::Tutorial && !model.conversation_open {
            self.open = true;
            self.selected = rules::opening_tab(self.selected, model.level_loaded);
            self.built.talents_of = None;
            self.build(model, t);
        }
        self.open
    }

    /// Closes the menu (round end, toggle); the selected tab stays.
    pub fn close(&mut self) {
        self.open = false;
        self.renaming = None;
        self.ui.clear();
        self.built = Built::default();
    }

    /// Selects a tab and rebuilds the whole frame (§3.3).
    pub fn select(&mut self, tab: Tab, model: &TabMenuModel, t: &dyn MenuTexts) {
        self.selected = tab;
        self.built.talents_of = None;
        if self.open {
            self.build(model, t);
        }
    }

    /// One frame (§2.2, §2.5).
    pub fn update(
        &mut self,
        model: &TabMenuModel,
        input: &TabMenuInput,
        t: &dyn MenuTexts,
    ) -> TabMenuOutput {
        let mut out = TabMenuOutput::default();
        let was_open = self.open;
        if input.hud_disabled || input.paused {
            out.open = self.open;
            return out;
        }
        if input.button {
            self.toggle(model, t);
        } else if !self.open {
            if input.info_tab && !input.text_focus {
                self.toggle(model, t);
            }
        } else {
            if std::mem::take(&mut self.resized) {
                self.build(model, t);
            }
            self.menu_update(model, t);
            self.update_money(model, t);
            self.update_talents(model, input, t);
            let events = self.ui.update(input.dt);
            self.handle_events(&events, model, t);
            self.hold_talents(input.dt);
            self.arrow_keys(input, model, t);
            let typing = input.text_focus || self.has_text_focus();
            if input.escape && self.renaming.is_some() {
                self.close_rename();
            } else if (input.info_tab || input.escape) && !typing {
                self.toggle(model, t);
            }
        }
        if self.open && !was_open {
            self.ui.update(0.0);
        }
        out.talents = std::mem::take(&mut self.actions);
        out.money = std::mem::take(&mut self.money.actions);
        out.sounds = self.ui.take_sounds();
        out.open = self.open;
        out.toggled = self.open != was_open;
        out
    }

    /// The menu's own update (§2.5): Talents rebuild after a character
    /// switch (§2.6), the crew refresh on the Crew tab (§4.6).
    fn menu_update(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        if self.selected == Tab::Talents
            && self.built.talents_for_controlled
            && self.built.talents_of != model.controlled
        {
            self.build(model, t);
            return;
        }
        if self.selected == Tab::Crew
            && self.built.crew_list.is_some()
            && self
                .built
                .rows
                .iter()
                .any(|(_, id, alive)| model.member(*id).is_some_and(|m| m.alive) != *alive)
        {
            self.refresh_rows(model, t);
        }
        if self.selected == Tab::Crew && !self.built.teams.is_empty() && self.teams_changed(model) {
            self.fill_teams(model);
        }
    }

    fn handle_events(&mut self, events: &[UiEvent], model: &TabMenuModel, t: &dyn MenuTexts) {
        for ev in events {
            if self.rename_event(ev, model, t) || self.money_event(ev, model, t) {
                continue;
            }
            match ev {
                UiEvent::Clicked(id) => {
                    if let Some((tab, _)) = self.built.tabs.iter().find(|(_, b)| b == id) {
                        let tab = *tab;
                        self.select(tab, model, t);
                        return;
                    }
                    if let Some((m, c)) = self.built.manage
                        && m == *id
                    {
                        self.show_talents_in_holder(c, model, t);
                        return;
                    }
                    if self.talent_click(*id, model, t) {
                        continue;
                    }
                    if self.built.preview == Some(*id) {
                        self.preview_wanted = true;
                    }
                }
                UiEvent::Chosen(list, index) if Some(*list) == self.built.crew_list => {
                    if let Some(&(_, id, _)) = self.built.rows.get(*index) {
                        self.show_panel(id, model, t);
                    }
                }
                UiEvent::Chosen(list, index) => {
                    if let Some(id) = self.team_choice(*list, *index) {
                        self.show_panel(id, model, t);
                    }
                }
                _ => {}
            }
        }
    }

    fn arrow_keys(&mut self, input: &TabMenuInput, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(list) = self.built.crew_list else {
            return;
        };
        if !(input.up || input.down) || self.built.rows.is_empty() {
            return;
        }
        let selection = self.ui.list_selection(list);
        let current = selection
            .first()
            .and_then(|s| self.built.rows.iter().position(|(r, _, _)| r == s));
        let Some(i) = current else { return };
        let next = if input.up {
            i.checked_sub(1)
        } else {
            (i + 1 < self.built.rows.len()).then_some(i + 1)
        };
        if let Some(n) = next {
            self.ui.select_list_item(list, n);
            self.ui.push_sound(UiSound::Select);
            let id = self.built.rows[n].1;
            self.show_panel(id, model, t);
        }
    }

    /// Adds a custom-drawn child filling `parent` (drawn after the
    /// parent's earlier children).
    fn add_custom(&mut self, parent: NodeId, c: Custom) -> NodeId {
        let id = self
            .ui
            .custom(Some(parent), crate::ui::Layout::rel(1.0, 1.0));
        self.built.custom.insert(id, c);
        id
    }

    /// Draws the menu (blocker, frame, tabs) and its tool tips.
    pub fn draw(&mut self, list: &mut UiDrawList, model: &TabMenuModel) {
        if !self.open {
            return;
        }
        let custom = std::mem::take(&mut self.built.custom);
        self.ui.draw_layers(list, &mut |ui, id, list| {
            if let Some(c) = custom.get(&id) {
                draw_custom(ui, list, c, ui.rect(id));
            }
        });
        self.built.custom = custom;
        self.draw_talents(list);
        // The talent dot on the Talents button (§3.5).
        if model.talent_dot()
            && let Some((_, b)) = self.built.tabs.iter().find(|(t, _)| *t == Tab::Talents)
        {
            let button = self.ui.rect(*b);
            self.dot(list, button);
        }
        self.ui.draw_tooltip_layer(list);
    }

    /// Draws the three top-left buttons above the blocker (§2.5 GUI order):
    /// `rects` and `selected` from the crew HUD; the tab button is drawn
    /// selected (§2.4); `command_disabled` dims the command button. The
    /// talent dot sits on the tab button when C has talent points.
    pub fn draw_top_buttons(
        &mut self,
        list: &mut UiDrawList,
        rects: [Rect; 3],
        selected: [bool; 3],
        command_disabled: bool,
        talent_dot: bool,
    ) {
        if !self.open {
            // The crew HUD draws the buttons; the dot is this menu's.
            if talent_dot && rects[2].w > 0 {
                self.dot(list, rects[2]);
            }
            return;
        }
        let mouse = self.ui.mouse_pos();
        let styles = ["CrewListToggleButton", "CommandButton", "TabMenuButton"];
        for (i, r) in rects.iter().enumerate() {
            let sel = selected[i] || i == 2;
            let state = match (r.contains(mouse), sel) {
                (true, true) => State::HoverSelected,
                (true, false) => State::Hover,
                (false, true) => State::Selected,
                _ => State::None,
            };
            let color = (i == 1 && command_disabled).then(|| {
                self.ui
                    .resources()
                    .styles
                    .style(styles[i])
                    .map_or(Color::WHITE, |s| s.disabled_color)
            });
            crate::hud::crew::draw_style(&mut self.ui, list, styles[i], state, *r, color);
        }
        if talent_dot {
            self.dot(list, rects[2]);
        }
    }

    /// The talent dot on a button (§3.5).
    fn dot(&mut self, list: &mut UiDrawList, button: Rect) {
        crate::hud::crew::draw_style(
            &mut self.ui,
            list,
            "TalentPointNotification",
            State::None,
            rules::dot_rect(button),
            None,
        );
    }
}

pub(crate) fn draw_custom(ui: &mut Ui, list: &mut UiDrawList, c: &Custom, r: Rect) {
    match c {
        Custom::Head { head, centred } => {
            let mut at = r.to_f32();
            if !centred {
                let [w, h] = head.fitted([at[2], at[3]]);
                (at[2], at[3]) = (w, h);
            }
            head.draw(list, at, false, 1.0);
        }
        Custom::Icon { icon, color } => {
            paint::icon_fit(list, icon, r.to_f32(), *color, 1.0);
        }
        Custom::Cover { icon } => {
            let [_, _, w, h] = icon.source;
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let k = (r.w as f32 / w).max(r.h as f32 / h);
            let (dw, dh) = (w * k, h * k);
            let x = r.x as f32 + (r.w as f32 - dw) / 2.0;
            let y = r.y as f32 + (r.h as f32 - dh) / 2.0;
            let outer = list.clip_inside(r.to_f32());
            paint::icon_quad(list, icon, [x, y, dw, dh], Color::WHITE);
            list.clip(outer);
        }
        Custom::Portrait { icon, color } => {
            let [_, _, w, h] = icon.source;
            if w <= 0.0 {
                return;
            }
            let k = r.w as f32 / w;
            let (dw, dh) = (w * k, h * k);
            let cx = r.x as f32 + r.w as f32 / 2.0;
            let cy = r.y as f32 + r.h as f32 / 2.0;
            let outer = list.clip_inside(r.to_f32());
            paint::icon_quad(list, icon, [cx - dw / 2.0, cy - dh / 2.0, dw, dh], *color);
            list.clip(outer);
        }
        Custom::Bar {
            normalized,
            min,
            max,
        } => draw_bar(ui, list, r, *normalized, *min, *max),
        Custom::Style(name) => {
            let color = ui.resources().styles.style(name).map(|s| s.color);
            if let Some(s) = paint::style_sprite(ui, name, State::None) {
                paint::ui_sprite(ui, list, &s, r, color.unwrap_or(Color::WHITE));
            }
        }
        Custom::Talent {
            icon,
            color,
            button,
        } => {
            let locked = talents::LOCKED_ICON;
            let c = if !ui.is_enabled(*button) {
                locked.scale(0.5)
            } else if ui.is_pressed(*button) {
                locked
            } else if ui.hovered_button() == Some(*button) {
                color.lerp(Color::WHITE, 0.7)
            } else {
                *color
            };
            paint::icon_fit(list, icon, r.to_f32(), c, 1.0);
        }
        Custom::Hold { part } => {
            if *part > 0.0 {
                let c = if *part < 1.0 {
                    paint::named(ui, "gui.Yellow", Color::rgba(255, 255, 0, 255))
                } else {
                    paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255))
                };
                let w = r.w as f32 * part;
                list.rect(
                    [r.x as f32, r.y as f32, w, r.h as f32],
                    c.scale(0.33).to_f32(),
                );
            }
        }
        Custom::Progress { value } => {
            let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
            paint::progress_bar(
                ui,
                list,
                "GUIProgressBar",
                r,
                *value,
                green,
                Color::WHITE,
                true,
            );
        }
    }
}
