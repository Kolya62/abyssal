// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The money of a multiplayer crew in the tab menu: everybody's in the crew
//! list, a selected player's wallet with salary and transfers below their
//! page, and the salary of new characters beside the bank's balance.
//!
//! Rules: docs/specs/net-campaign.md §6.6.

use crate::color::Color;
use crate::hud::character::paint;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::new_game::group_thousands;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};

use super::TabMenu;
use super::build::{limit, plain, text};
use super::model::{MemberView, TabMenuModel};

/// From this much on the list only says that it is a lot.
const TOO_MUCH: i32 = 1_000_000;
/// Longest amount that can be typed.
const DIGITS: usize = 10;

/// A player's money.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WalletView {
    /// Money.
    pub money: i32,
    /// The share of rewards, in percent.
    pub salary: i32,
}

/// What the money of a crew is about, besides the bank's balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MoneyView {
    /// The salary of new characters.
    pub default_salary: i32,
    /// This player may use the bank and set salaries.
    pub manages: bool,
    /// The most somebody may ask the bank for who may not use it.
    pub most_to_ask_for: i32,
}

/// What the player wants done with money. No character is the bank, or new
/// characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoneyAction {
    /// Move money.
    Transfer {
        /// Who pays.
        from: Option<u16>,
        /// Who gets it.
        to: Option<u16>,
        /// How much.
        amount: i32,
    },
    /// Set a salary.
    Salary {
        /// Whose.
        of: Option<u16>,
        /// Percent.
        salary: i32,
    },
    /// Everybody gets the salary of new characters.
    ResetSalaries,
}

/// A salary's slider with its label.
#[derive(Debug, Clone, Copy)]
struct Salary {
    of: Option<u16>,
    slider: NodeId,
    label: NodeId,
    shown: i32,
}

/// The drawer for moving money.
#[derive(Debug)]
struct Drawer {
    /// Names and amounts: the page's player at the left, the other side.
    amounts: [NodeId; 2],
    arrow: NodeId,
    input: NodeId,
    reset: NodeId,
    confirm: NodeId,
}

/// The wallet below a player's page.
#[derive(Debug)]
struct Page {
    of: u16,
    money: NodeId,
    toggle: NodeId,
    drawer: Option<Drawer>,
}

/// What the current build holds of the money.
#[derive(Debug, Default)]
pub(super) struct Built {
    /// The amounts in the crew list.
    cells: Vec<(NodeId, u16)>,
    salaries: Vec<Salary>,
    reset_salaries: Option<NodeId>,
    page: Option<Page>,
    /// The money everything was drawn with.
    seen: Vec<(u16, WalletView)>,
}

impl Built {
    /// The rows of the crew list are made anew.
    pub(super) fn forget_cells(&mut self) {
        self.cells.clear();
    }
}

/// What stays over a rebuild.
#[derive(Debug, Default)]
pub(super) struct State {
    open: bool,
    /// The page's player pays, else gets.
    sends: bool,
    /// A slider that is being moved.
    moved: Option<(Option<u16>, i32)>,
    pub(super) actions: Vec<MoneyAction>,
}

/// An amount with the currency.
fn currency(t: &dyn MenuTexts, amount: i32) -> String {
    t.game("currencyformat")
        .replace("[credits]", &group_thousands(i64::from(amount)))
}

/// What everybody else's salary is together.
fn others(model: &TabMenuModel, of: u16) -> i32 {
    let others = model.crew.iter().filter(|m| m.id != of && m.alive);
    others.filter_map(|m| m.wallet).map(|w| w.salary).sum()
}

/// The share of a reward a salary gives when everybody else's are `others`.
fn real_share(salary: i32, others: i32) -> i32 {
    let sum = salary + others;
    if sum <= 0 {
        return 0;
    }
    (salary as f32 / sum.max(100) as f32 * 100.0) as i32
}

impl TabMenu {
    /// Where the crew list has somebody, for tests.
    pub fn row_at(&self, id: u16) -> Option<[f32; 2]> {
        let row = self.built.rows.iter().find(|(_, i, _)| *i == id)?;
        Some(self.middle(row.0))
    }

    /// Where the drawer for money is opened and closed, for tests.
    pub fn drawer_at(&self) -> Option<[f32; 2]> {
        Some(self.middle(self.built.money.page.as_ref()?.toggle))
    }

    /// Where an amount is typed and where it is confirmed, for tests.
    pub fn transfer_at(&self) -> Option<[[f32; 2]; 2]> {
        let drawer = self.built.money.page.as_ref()?.drawer.as_ref()?;
        Some([drawer.input, drawer.confirm].map(|id| self.middle(id)))
    }

    fn middle(&self, id: NodeId) -> [f32; 2] {
        self.ui.rect(id).center().map(|v| v as f32)
    }

    /// The money column of the crew list: the amount or that it is a lot.
    pub(super) fn wallet_cell(
        &mut self,
        row: NodeId,
        size: [i32; 2],
        m: &MemberView,
        t: &dyn MenuTexts,
    ) {
        let ui = &mut self.ui;
        let cell = ui.group(
            Some(row),
            Layout::abs(size[0], size[1]),
            true,
            Anchor::CenterLeft,
        );
        let Some(wallet) = m.wallet else { return };
        ui.set_tooltip(cell, Some(t.game("walletdescription")));
        // Not a style but a sprite alone.
        let small = ui.resources().styles.sprite("CrewWalletIconSmall");
        let small = small.map(|s| s.sprite.clone());
        let place = Layout::abs(size[1], size[1]);
        if let Some(sprite) = small {
            let icon = ui.image_sprite(Some(cell), place, sprite, ScaleMode::SmallestExtent);
            ui.set_focusable(icon, false);
        } else {
            plain(ui, cell, place);
        }
        let amount = text(
            ui,
            cell,
            Layout::abs((size[0] - size[1]).max(1), size[1]),
            &shown_in_list(wallet.money, t),
            Alignment::CENTER_RIGHT,
            "Font",
        );
        ui.set_auto_scale(amount, true, false);
        ui.set_focusable(amount, false);
        self.built.money.cells.push((amount, m.id));
    }

    /// The salary of new characters (`defaultsalary`) at the left of the
    /// balance.
    pub(super) fn default_salary(&mut self, row: NodeId, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(money) = model.campaign.as_ref().and_then(|c| c.money) else {
            return;
        };
        let label = text(
            &mut self.ui,
            row,
            Layout::rel(0.27, 1.0),
            &t.game("defaultsalary"),
            Alignment::CENTER,
            "Font",
        );
        // Long words take a second line instead of tiny letters; the slider leaves them room.
        self.ui.recompute();
        if self.ui.text_width(label) > self.ui.rect(label).w as f32 * 0.8 {
            self.ui
                .set_text_options(label, Some("SmallFont"), true, None);
        }
        self.ui.set_text_padding(label, [0.0; 4]);
        self.ui.set_auto_scale(label, true, true);
        self.salary(row, [0.3, 0.13], None, money.default_salary, model, t);
        let reset = self.ui.button(
            Some(row),
            Layout::rel(0.29, 1.0),
            &t.game("ResetSalaries"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        self.ui.set_auto_scale(reset, true, false);
        self.ui.set_enabled(reset, money.manages);
        self.built.money.reset_salaries = Some(reset);
    }

    /// A salary's slider and its number.
    fn salary(
        &mut self,
        parent: NodeId,
        shares: [f32; 2],
        of: Option<u16>,
        salary: i32,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        let manages = { model.campaign.as_ref().and_then(|c| c.money) }.is_some_and(|m| m.manages);
        let slider = self.ui.scroll_bar(
            Some(parent),
            Layout::rel(shares[0], 1.0),
            StyleRef::Named("GUISlider"),
            true,
            0.1,
            0.01,
        );
        self.ui.set_scroll_value(slider, salary as f32 / 100.0);
        self.ui.set_enabled(slider, manages);
        let label = text(
            &mut self.ui,
            parent,
            Layout::rel(shares[1], 1.0),
            "",
            Alignment::CENTER,
            "Font",
        );
        self.ui.set_text_padding(label, [0.0; 4]);
        let shown = Salary {
            of,
            slider,
            label,
            shown: salary,
        };
        self.write_salary(shown, salary, model, t);
        self.built.money.salaries.push(shown);
    }

    /// Writes a salary: orange, with the real share, if all together are
    /// more than there is.
    fn write_salary(&mut self, s: Salary, salary: i32, model: &TabMenuModel, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let number = t
            .game("percentageformat")
            .replace("[value]", &salary.to_string());
        ui.set_text(s.label, &number);
        let mut color = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let mut tooltip = None;
        if let Some(of) = s.of {
            let others = others(model, of);
            if salary + others > 100 {
                color = paint::named(ui, "Orange", Color::rgba(229, 180, 85, 255));
                tooltip = Some(
                    t.game("crewwallet.salary.over100toolitp")
                        .replace("[sum]", &(salary + others).to_string())
                        .replace("[newvalue]", &real_share(salary, others).to_string()),
                );
            }
        }
        ui.set_text_color(s.label, color);
        ui.set_rich_tooltip(s.label, tooltip);
    }

    /// The wallet below a player's page.
    pub(super) fn wallet_page(
        &mut self,
        panel: NodeId,
        m: &MemberView,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) {
        let Some(wallet) = m.wallet else { return };
        let ui = &mut self.ui;
        let frame = ui.frame(
            Some(panel),
            Layout::rel(1.0, 0.35).rel_offset(0.0, 1.02),
            StyleRef::Default,
        );
        let layout = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.8).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let header = ui.group(Some(layout), Layout::rel(1.0, 0.33), true, Anchor::TopLeft);
        ui.set_tooltip(header, Some(t.game("walletdescription")));
        let icon = ui.image(
            Some(header),
            Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight),
            StyleRef::Named("CrewWalletIconLarge"),
        );
        ui.set_focusable(icon, false);
        ui.recompute();
        let left = ui.rect(header).w - ui.rect(icon).w;
        let half = Layout::abs((left / 2).max(1), ui.rect(header).h);
        let title = text(
            ui,
            header,
            half,
            &t.game("crewwallet.wallet"),
            Alignment::CENTER_LEFT,
            "LargeFont",
        );
        ui.set_auto_scale(title, true, true);
        let money = text(
            ui,
            header,
            half,
            &currency(t, wallet.money),
            Alignment::CENTER_RIGHT,
            "SubHeadingFont",
        );
        ui.set_auto_scale(money, true, false);
        let salary = text(
            ui,
            layout,
            Layout::rel(1.0, 0.33),
            &t.game("crewwallet.salary"),
            Alignment::BOTTOM_LEFT,
            "SubHeadingFont",
        );
        ui.set_auto_scale(salary, true, true);
        ui.set_tooltip(salary, Some(t.game("crewwallet.salary.tooltip")));
        let row = ui.group(
            Some(layout),
            Layout::rel(1.0, 0.33),
            true,
            Anchor::CenterLeft,
        );
        self.salary(row, [0.8, 0.2], Some(m.id), wallet.salary, model, t);
        let ui = &mut self.ui;
        let toggle = ui.button(
            Some(frame),
            Layout::rel(0.5, 0.2)
                .anchor(Anchor::BottomCenter)
                .pivot(Anchor::TopCenter),
            "",
            Alignment::CENTER,
            StyleRef::Named("UIToggleButtonVertical"),
        );
        ui.set_tooltip(toggle, Some(t.game("crewwallet.transfer.tooltip")));
        let drawer = self.money.open.then(|| self.drawer(frame, m, model, t));
        self.built.money.page = Some(Page {
            of: m.id,
            money,
            toggle,
            drawer,
        });
        self.write_drawer(model, t);
    }

    /// The drawer below the wallet.
    fn drawer(
        &mut self,
        above: NodeId,
        m: &MemberView,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) -> Drawer {
        let manages = manages(model);
        let ui = &mut self.ui;
        let frame = ui.frame(
            Some(above),
            Layout::rel(0.85, 1.1)
                .anchor(Anchor::BottomCenter)
                .pivot(Anchor::TopCenter)
                .rel_offset(0.0, -0.2),
            StyleRef::Default,
        );
        let layout = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.85).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        let main = plain(ui, layout, Layout::rel(1.0, 0.5));
        let other = match other_side(model, m.id) {
            Some(id) => model.member(id).map(|m| m.name.clone()).unwrap_or_default(),
            None => t.game("crewwallet.bank"),
        };
        let side = |ui: &mut Ui, name: &str, anchor: Anchor, align: [Alignment; 2]| {
            let column = ui.group(
                Some(main),
                Layout::rel(0.38, 1.0).anchor(anchor),
                false,
                Anchor::TopLeft,
            );
            let half = Layout::rel(1.0, 0.5);
            // A long name is shortened, in the capitals this font shows.
            ui.recompute();
            let width = ui.rect(column).w as f32;
            let name = limit(ui, "SubHeadingFont", &name.to_uppercase(), width);
            let name = text(ui, column, half, &name, align[0], "SubHeadingFont");
            ui.set_text_padding(name, [0.0; 4]);
            let amount = text(ui, column, half, "", align[1], "Font");
            ui.set_text_padding(amount, [0.0; 4]);
            ui.set_auto_scale(amount, true, false);
            amount
        };
        let left = [Alignment::CENTER_LEFT, Alignment::TOP_LEFT];
        let right = [Alignment::CENTER_RIGHT, Alignment::TOP_RIGHT];
        let amounts = [
            side(ui, &m.name, Anchor::TopLeft, left),
            side(ui, &other, Anchor::TopRight, right),
        ];
        let arrow = ui.button(
            Some(main),
            Layout::rel(0.8, 0.8)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::Center),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIButtonTransferArrow"),
        );
        // Without the bank one can only give to somebody else.
        let turns = manages || model.controlled == Some(m.id);
        ui.set_enabled(arrow, turns);
        let input = ui.text_box(
            Some(layout),
            Layout::rel(0.5, 0.25),
            "",
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(input, Some(DIGITS));
        let buttons = ui.group(
            Some(layout),
            Layout::rel(0.75, 0.25),
            true,
            Anchor::CenterLeft,
        );
        let [reset, confirm] = ["reset", "confirm"].map(|key| {
            let b = ui.button(
                Some(buttons),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonFreeScale"),
            );
            ui.set_auto_scale(b, true, false);
            b
        });
        Drawer {
            amounts,
            arrow,
            input,
            reset,
            confirm,
        }
    }

    fn typed(&self) -> i32 {
        let drawer = self
            .built
            .money
            .page
            .as_ref()
            .and_then(|p| p.drawer.as_ref());
        drawer
            .map(|d| self.ui.text_box_text(d.input))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .map_or(0, |v| v.clamp(0, i64::from(i32::MAX)) as i32)
    }

    /// Writes the amounts as they are, or as they would be.
    fn write_drawer(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let typed = self.typed();
        let Some(page) = &self.built.money.page else {
            return;
        };
        let Some((d, me)) = page.drawer.as_ref().zip(model.member(page.of)) else {
            return;
        };
        let own = me.wallet.map_or(0, |w| w.money);
        let side = other_side(model, page.of);
        let other = money_of(model, side);
        let sends = self.money.sends;
        let most = most(model, side, sends, [own, other]);
        let amount = typed.min(most);
        let ui = &mut self.ui;
        if typed != amount {
            ui.set_text_box_text(d.input, &amount.to_string());
        }
        let change = if sends { -amount } else { amount };
        let normal = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let gains = paint::named(ui, "Blue", Color::rgba(132, 176, 220, 255));
        let loses = paint::named(ui, "Red", Color::rgba(231, 76, 60, 255));
        for (id, now, change) in [(d.amounts[0], own, change), (d.amounts[1], other, -change)] {
            ui.set_text(id, &currency(t, now.saturating_add(change)));
            ui.set_text_color(
                id,
                match change {
                    0 => normal,
                    c if c > 0 => gains,
                    _ => loses,
                },
            );
        }
        let asks = side.is_none() && !sends && !manages(model);
        let key = if asks {
            "crewwallet.requestmoney"
        } else {
            "confirm"
        };
        ui.set_text(d.confirm, &t.game(key));
        ui.set_enabled(d.confirm, amount > 0);
        ui.set_enabled(d.reset, amount > 0);
        let never = asks && model_money(model).most_to_ask_for <= 0;
        ui.set_enabled(d.input, !never);
        ui.set_tooltip(
            d.input,
            never.then(|| t.game("wallettransferrequestdisabled")),
        );
        ui.set_selected(d.arrow, sends);
    }

    /// Money that has changed since the last frame.
    pub(super) fn update_money(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let now: Vec<_> = { model.crew.iter() }
            .filter_map(|m| Some((m.id, m.wallet?)))
            .collect();
        let new_salary = model.campaign.as_ref().and_then(|c| c.money);
        let salary_of = |of: Option<u16>| match of {
            Some(id) => { now.iter() }
                .find(|(i, _)| *i == id)
                .map(|(_, w)| w.salary),
            None => new_salary.map(|m| m.default_salary),
        };
        // A slider in the player's hand stays there.
        if self.money.moved.is_none() {
            for i in 0..self.built.money.salaries.len() {
                let s = self.built.money.salaries[i];
                if let Some(salary) = salary_of(s.of).filter(|v| *v != s.shown) {
                    self.ui.set_scroll_value(s.slider, salary as f32 / 100.0);
                    self.write_salary(s, salary, model, t);
                    self.built.money.salaries[i].shown = salary;
                }
            }
        }
        if now == self.built.money.seen {
            return;
        }
        for (node, id) in &self.built.money.cells {
            if let Some((_, w)) = now.iter().find(|(i, _)| i == id) {
                self.ui.set_text(*node, &shown_in_list(w.money, t));
            }
        }
        if let Some(p) = &self.built.money.page
            && let Some((_, w)) = now.iter().find(|(i, _)| *i == p.of)
        {
            self.ui.set_text(p.money, &currency(t, w.money));
        }
        self.built.money.seen = now;
        self.write_drawer(model, t);
    }

    /// An event of the money's controls. True if it was one.
    pub(super) fn money_event(
        &mut self,
        ev: &UiEvent,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) -> bool {
        match ev {
            UiEvent::Moved(id, value) => {
                let s = { self.built.money.salaries.iter() }.find(|s| s.slider == *id);
                let Some(s) = s.copied() else { return false };
                let salary = (value * 100.0).round() as i32;
                self.money.moved = Some((s.of, salary));
                self.write_salary(s, salary, model, t);
                true
            }
            UiEvent::MouseClicked { .. } => {
                // The slider has been let go.
                if let Some((of, salary)) = self.money.moved.take() {
                    let salaries = &mut self.built.money.salaries;
                    let s = salaries.iter_mut().find(|s| s.of == of);
                    if let Some(s) = s.filter(|s| s.shown != salary) {
                        s.shown = salary;
                        let action = MoneyAction::Salary { of, salary };
                        self.money.actions.push(action);
                    }
                }
                false
            }
            UiEvent::TextChanged(id) => {
                let ours = |p: &Page| p.drawer.as_ref().is_some_and(|d| d.input == *id);
                let ours = self.built.money.page.as_ref().is_some_and(ours);
                if ours {
                    let text = self.ui.text_box_text(*id);
                    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                    if digits != text {
                        self.ui.set_text_box_text(*id, &digits);
                    }
                    self.write_drawer(model, t);
                }
                ours
            }
            UiEvent::Clicked(id) => self.money_click(*id, model, t),
            _ => false,
        }
    }

    fn money_click(&mut self, id: NodeId, model: &TabMenuModel, t: &dyn MenuTexts) -> bool {
        if self.built.money.reset_salaries == Some(id) {
            self.money.actions.push(MoneyAction::ResetSalaries);
            return true;
        }
        let Some(page) = &self.built.money.page else {
            return false;
        };
        let of = page.of;
        if page.toggle == id {
            self.money.open = !self.money.open;
            self.show_panel(of, model, t);
            return true;
        }
        let Some(d) = &page.drawer else { return false };
        let (input, arrow, reset, confirm) = (d.input, d.arrow, d.reset, d.confirm);
        if id == arrow {
            self.money.sends = !self.money.sends;
        } else if id == reset {
            self.ui.set_text_box_text(input, "");
        } else if id == confirm {
            let amount = self.typed();
            let other = other_side(model, of);
            let (from, to) = if self.money.sends {
                (Some(of), other)
            } else {
                (other, Some(of))
            };
            if amount > 0 {
                let action = MoneyAction::Transfer { from, to, amount };
                self.money.actions.push(action);
            }
            self.money.open = false;
            self.show_panel(of, model, t);
            return true;
        } else {
            return false;
        }
        self.write_drawer(model, t);
        true
    }

    /// A page opens: whoever may not use the bank begins with what they can
    /// do there.
    pub(super) fn open_wallet(&mut self, of: u16, model: &TabMenuModel) {
        self.built.money.page = None;
        self.built.money.salaries.retain(|s| s.of.is_none());
        if !manages(model) && model.controlled != Some(of) {
            // Only giving is possible.
            self.money.sends = false;
        }
    }
}

fn shown_in_list(money: i32, t: &dyn MenuTexts) -> String {
    if money >= TOO_MUCH {
        t.game("crewwallet.balance.toomuchtoshow")
    } else {
        currency(t, money)
    }
}

fn model_money(model: &TabMenuModel) -> MoneyView {
    let money = model.campaign.as_ref().and_then(|c| c.money);
    money.unwrap_or_default()
}

fn manages(model: &TabMenuModel) -> bool {
    model_money(model).manages
}

/// The other side of a transfer on somebody's page: the bank, or oneself.
fn other_side(model: &TabMenuModel, page: u16) -> Option<u16> {
    let me = model.controlled;
    me.filter(|me| !manages(model) && *me != page)
}

fn money_of(model: &TabMenuModel, whose: Option<u16>) -> i32 {
    match whose {
        Some(id) => { model.member(id).and_then(|m| m.wallet) }.map_or(0, |w| w.money),
        None => {
            { model.campaign.as_ref() }.map_or(0, |c| c.bank.clamp(0, i64::from(i32::MAX)) as i32)
        }
    }
}

/// The most that can be moved; `have`: the page's player and the other side.
fn most(model: &TabMenuModel, side: Option<u16>, sends: bool, have: [i32; 2]) -> i32 {
    if sends {
        return have[0];
    }
    let money = model_money(model);
    if side.is_none() && !money.manages {
        have[1].min(money.most_to_ask_for).max(0)
    } else {
        have[1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salaries_beyond_a_hundred_percent_are_shares() {
        assert_eq!(real_share(20, 30), 20);
        assert_eq!(real_share(50, 150), 25);
        assert_eq!(real_share(0, 0), 0);
    }
}
