// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the talent area of the Character tab does: the selection, showcase
//! popups, Apply, Reset and the reset popup, and showing the state of
//! every stage and talent.
//! Rules: docs/specs/talents/06-ui.md; layout docs/specs/tab-menu.md §8.

use std::sync::Arc;

use abyssal_content::jobs::CharacterInfo;
use abyssal_content::talents::record::IdentifierSet;
use abyssal_content::talents::rules::StageState;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::machines::frame::normalize;
use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiSound};

use super::build::text;
use super::model::{TabMenuModel, TalentTreeView, TalentView};
use super::{Custom, TabMenu, TabMenuInput};

/// Seconds the confirm button of the reset popup is held (§4.2).
const HOLD: f32 = 1.5;
/// Seconds the reset popup flies to the Reset button (§4.2).
const FLY: f32 = 0.25;

/// Icon colour of a locked talent (`tab-menu.md` §8.3).
pub const LOCKED_ICON: Color = Color {
    r: 100,
    g: 100,
    b: 100,
    a: 225,
};
/// Icon colour of a talent that can be selected.
const AVAILABLE_ICON: Color = Color {
    r: 240,
    g: 255,
    b: 255,
    a: 225,
};

/// What the player asked for; the client carries it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalentAction {
    /// Unlock talents, in this order.
    Unlock {
        /// Character id.
        character: u16,
        /// Talent identifiers.
        talents: Vec<String>,
    },
    /// Spend a refund point: all talents are given back.
    Reset {
        /// Character id.
        character: u16,
    },
    /// Give the own character another name.
    Rename {
        /// Character id.
        character: u16,
        /// The name.
        name: String,
    },
}

/// The corner style and the background colour of a stage
/// (`tab-menu.md` §8.3).
pub(super) fn stage_look(s: StageState) -> (&'static str, Color) {
    match s {
        StageState::Invalid | StageState::Locked => {
            ("TalentTreeLocked", Color::rgba(48, 48, 48, 255))
        }
        StageState::Unlocked => ("TalentTreePurchased", Color::rgba(24, 37, 31, 255)),
        StageState::Available => ("TalentTreeUnlocked", Color::rgba(50, 47, 33, 255)),
        StageState::Highlighted => ("TalentTreeAvailable", Color::rgba(50, 47, 33, 255)),
    }
}

/// One option row.
#[derive(Debug, Clone)]
pub(super) struct Row {
    /// Sub-tree identifier and stage index.
    pub subtree: String,
    pub stage: usize,
    pub background: NodeId,
    pub glow: NodeId,
    /// The custom component of the corner icon.
    pub corner: NodeId,
}

/// One talent button.
#[derive(Debug, Clone)]
pub(super) struct Slot {
    pub button: NodeId,
    /// The icon's custom component.
    pub icon: Option<NodeId>,
    /// Index into the rows.
    pub row: usize,
    pub talent: TalentView,
}

/// The popup with the talents of a showcase (§2.2).
#[derive(Debug, Clone)]
pub(super) struct Popup {
    pub showcase: String,
    pub frame: NodeId,
    closing: bool,
}

impl Popup {
    pub fn new(showcase: &str, frame: NodeId) -> Self {
        Self {
            showcase: showcase.to_owned(),
            frame,
            closing: false,
        }
    }
}

/// The question before a reset (§4.2).
#[derive(Debug, Clone)]
struct Question {
    blocker: NodeId,
    frame: NodeId,
    confirm: NodeId,
    /// Shows how long it has been held.
    bar: NodeId,
    later: NodeId,
    held: f32,
}

/// The parts of the footer.
#[derive(Debug, Clone)]
pub(super) struct Footer {
    /// The custom component of the experience bar.
    pub bar: NodeId,
    pub experience: NodeId,
    pub points: NodeId,
    pub reset: NodeId,
    pub apply: NodeId,
    /// The Reset button says "refund".
    pub refund: bool,
}

/// What the next update does first, once the model shows the result of an
/// action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Refresh,
    /// After a reset nothing is selected.
    Clear,
}

/// The built talent area.
#[derive(Debug, Clone)]
pub(super) struct Area {
    who: u16,
    /// The frame of the tree.
    pub node: Option<NodeId>,
    pub tree: Option<TalentTreeView>,
    selection: IdentifierSet,
    pub rows: Vec<Row>,
    pub slots: Vec<Slot>,
    pub popups: Vec<Popup>,
    /// The list of skills.
    pub skills: NodeId,
    pub footer: Footer,
    question: Option<Question>,
    fly: Option<(Rect, f32)>,
    pending: Option<Pending>,
    /// The experience shown.
    experience: i32,
}

impl Area {
    pub fn new(who: u16, skills: NodeId, footer: Footer) -> Self {
        Self {
            who,
            node: None,
            tree: None,
            selection: IdentifierSet::default(),
            rows: Vec::new(),
            slots: Vec::new(),
            popups: Vec::new(),
            skills,
            footer,
            question: None,
            fly: None,
            pending: None,
            experience: 0,
        }
    }

    fn info(&self, model: &TabMenuModel) -> Option<Arc<CharacterInfo>> {
        let member = model.member(self.who)?;
        Some(Arc::clone(&member.talents.as_ref()?.info))
    }

    fn unlocked(&self, info: &CharacterInfo) -> IdentifierSet {
        let mut out = IdentifierSet::default();
        for t in info.talents.in_tree(self.tree.as_ref().map(|t| &*t.rules)) {
            out.insert(t);
        }
        out
    }

    /// How many selected talents are not unlocked yet (k).
    fn spending(&self, info: &CharacterInfo) -> usize {
        let owned = &info.talents.unlocked;
        self.selection.iter().filter(|t| !owned.contains(t)).count()
    }
}

/// Offset of a showcase popup above its icon (§2.2).
pub(super) fn popup_place(button: Rect, popup: [i32; 2]) -> [i32; 2] {
    let x = button.x as f32 - popup[0] as f32 / 2.0 + button.w as f32 / 2.0;
    [x as i32, button.y - popup[1]]
}

/// The progress line of a talent with a tracked stat, with its blank line
/// (`tab-menu.md` §8.3).
pub(super) fn progress_line(
    talent: &TalentView,
    info: Option<&CharacterInfo>,
    t: &dyn MenuTexts,
) -> String {
    let Some(((stat, max), info)) = talent.tracked.as_ref().zip(info) else {
        return String::new();
    };
    let none = abyssal_content::talents::stats::StatType::None;
    let value = info.talents.saved.matching(none, stat);
    let line = if value < *max {
        t.game("talentprogress")
            .replace("[amount]", &(value.round_ties_even() as i32).to_string())
            .replace("[max]", &max.to_string())
    } else {
        t.game("talentprogresscompleted")
    };
    format!("\n\n{line}")
}

impl TabMenu {
    /// Fills the finished talent area for the first time (§2, §4.2).
    pub(super) fn talents_built(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(a) = &mut self.built.talents else {
            return;
        };
        if let Some(info) = a.info(model) {
            a.selection = a.unlocked(&info);
            let points = info.talents.refund_points;
            let declined = self.declined.get(&a.who).copied().unwrap_or(0);
            if points > declined {
                self.ask_reset(&info, t);
            }
        }
        self.refresh_talents(model, t);
        self.update_buttons(model, t);
    }

    /// Shows the state of everything (§5.1).
    pub(super) fn refresh_talents(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(mut a) = self.built.talents.take() else {
            return;
        };
        if let Some(info) = a.info(model) {
            self.show_state(&mut a, &info, t);
            if let Some(m) = model.member(a.who) {
                self.fill_skills(a.skills, m);
            }
        }
        self.built.talents = Some(a);
    }

    fn show_state(&mut self, a: &mut Area, info: &CharacterInfo, t: &dyn MenuTexts) {
        let rules = a.tree.as_ref().map(|t| Arc::clone(&t.rules));
        a.experience = info.experience;
        let all = rules.as_ref().is_none_or(|r| r.all_unlocked(info));
        let (have, need, ratio) = info.level_progress();
        let (label, value) = if all {
            (String::new(), 1.0)
        } else {
            (format!("{have} / {need}"), ratio)
        };
        self.built
            .custom
            .insert(a.footer.bar, Custom::Progress { value });
        self.ui.set_text(a.footer.experience, &label);
        a.selection = match &rules {
            Some(r) => r.check_selection(info, &a.selection),
            None => IdentifierSet::default(),
        };
        let left = info.available_talent_points(rules.as_deref()).to_string();
        let spending = a.spending(info);
        let points = if all {
            let line = t.game("talentmenu.alltalentsunlocked");
            format!("‖color:128,128,128‖{line}‖color:end‖")
        } else if spending > 0 {
            let c = paint::named(&self.ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            let used = format!("‖color:{},{},{}‖-{spending}‖color:end‖", c.r, c.g, c.b);
            t.game("talentmenu.points.spending")
                .replace("[amount]", &left)
                .replace("[used]", &used)
        } else {
            t.game("talentmenu.points").replace("[amount]", &left)
        };
        self.ui.set_text(a.footer.points, &points);
        let Some(rules) = rules else {
            return;
        };
        for r in &a.rows {
            let state = rules.stage_state(info, &r.subtree, r.stage, &a.selection);
            let (corner, background) = stage_look(state);
            self.ui.set_color(r.background, background);
            self.ui
                .set_visible(r.glow, state == StageState::Highlighted);
            self.built.custom.insert(r.corner, Custom::Style(corner));
        }
        let green = paint::named(&self.ui, "gui.Green", Color::rgba(0, 255, 0, 255));
        let orange = paint::named(&self.ui, "gui.Orange", Color::rgba(255, 165, 0, 255));
        for s in &a.slots {
            let id = &s.talent.identifier;
            let row = &a.rows[s.row];
            let stage = rules
                .subtrees
                .iter()
                .find(|x| x.identifier.eq_ignore_ascii_case(&row.subtree))
                .and_then(|x| x.stages.get(row.stage));
            let (state, own) = match (&s.talent.showcase, stage.and_then(|x| x.showcase(id))) {
                (Some(_), Some(c)) => (rules.showcase_state(info, c, &a.selection), None),
                _ => (
                    rules.talent_state(info, id, &a.selection),
                    s.talent.color_override,
                ),
            };
            let color = match state {
                StageState::Invalid | StageState::Locked => LOCKED_ICON,
                StageState::Unlocked => own.unwrap_or(green),
                StageState::Highlighted => own.unwrap_or(orange),
                StageState::Available => own.unwrap_or(AVAILABLE_ICON),
            };
            if let Some(Custom::Talent { color: shown, .. }) =
                s.icon.and_then(|i| self.built.custom.get_mut(&i))
            {
                *shown = color;
            }
        }
    }

    /// The menu's own update of the talent area (§5.2), before its GUI
    /// handles the frame's input.
    pub(super) fn update_talents(
        &mut self,
        model: &TabMenuModel,
        input: &TabMenuInput,
        t: &dyn MenuTexts,
    ) {
        let used = std::mem::take(&mut self.pointer_used);
        let Some(a) = &mut self.built.talents else {
            return;
        };
        if let Some((_, time)) = &mut a.fly {
            *time += input.dt;
            if *time >= FLY {
                a.fly = None;
            }
        }
        let gained = model.controlled == Some(a.who)
            && a.info(model).is_some_and(|i| i.experience != a.experience);
        let pending = a.pending.take();
        if pending == Some(Pending::Clear) {
            a.selection.clear();
        }
        let mouse = self.ui.mouse_pos();
        for p in &mut a.popups {
            if std::mem::take(&mut p.closing) {
                self.ui.set_visible(p.frame, false);
            }
            let outside = used && !self.ui.rect(p.frame).contains(mouse);
            p.closing = self.ui.is_visible(p.frame) && (input.escape || input.info_tab || outside);
        }
        if gained || pending.is_some() {
            self.refresh_talents(model, t);
        }
        self.update_buttons(model, t);
    }

    /// Enables, names and flashes Apply and Reset (§3, §4.1).
    fn update_buttons(&mut self, model: &TabMenuModel, t: &dyn MenuTexts) {
        let Some(a) = &mut self.built.talents else {
            return;
        };
        let ui = &mut self.ui;
        let (mut spending, mut refund) = (0, false);
        if let Some(info) = a.info(model) {
            spending = a.spending(&info);
            refund = info.talents.refund_points > 0;
        }
        let f = &mut a.footer;
        ui.set_enabled(f.apply, spending > 0);
        ui.set_enabled(f.reset, spending > 0 || refund);
        let orange = ui.resources().styles.color("Orange");
        let orange = Some(orange.unwrap_or(Color::rgba(255, 165, 0, 255)));
        let refund = refund && spending == 0;
        if refund && !ui.is_flashing(f.reset) {
            ui.flash(f.reset, orange);
        }
        if refund != f.refund {
            f.refund = refund;
            ui.set_text(f.reset, &t.game(if refund { "refund" } else { "reset" }));
            normalize(ui, &[f.reset, f.apply]);
        }
        if spending > 0 && !ui.is_flashing(f.apply) {
            ui.flash(f.apply, orange);
        }
    }

    /// Counts how long the confirm button is held.
    pub(super) fn hold_talents(&mut self, dt: f32) {
        let area = self.built.talents.as_mut();
        if let Some(q) = area.and_then(|a| a.question.as_mut()) {
            if self.ui.is_pressed(q.confirm) {
                q.held += dt;
            } else {
                q.held = 0.0;
            }
            let part = (q.held / HOLD).min(1.0);
            self.built.custom.insert(q.bar, Custom::Hold { part });
        }
    }

    /// A click in the talent area (§2.1, §3, §4). False: not one of its
    /// buttons.
    pub(super) fn talent_click(
        &mut self,
        id: NodeId,
        model: &TabMenuModel,
        t: &dyn MenuTexts,
    ) -> bool {
        let Some(a) = &mut self.built.talents else {
            return false;
        };
        let info = a.info(model);
        if id == a.footer.apply {
            if let Some((info, tree)) = info.zip(a.tree.as_ref()) {
                let owned = &info.talents.unlocked;
                let new = tree.rules.check_selection(&info, &a.selection);
                self.actions.push(TalentAction::Unlock {
                    character: a.who,
                    talents: new
                        .iter()
                        .filter(|t| !owned.contains(t))
                        .map(str::to_owned)
                        .collect(),
                });
                a.pending = Some(Pending::Refresh);
            }
            return true;
        }
        if id == a.footer.reset {
            if let Some(info) = info {
                if info.talents.refund_points > 0 && a.spending(&info) == 0 {
                    self.ask_reset(&info, t);
                } else {
                    a.selection = a.unlocked(&info);
                    self.refresh_talents(model, t);
                }
            }
            return true;
        }
        if let Some(q) = a.question.clone() {
            if id == q.confirm {
                if q.held >= HOLD && info.is_some() {
                    self.ui.push_sound(UiSound::Select);
                    self.actions.push(TalentAction::Reset { character: a.who });
                    a.pending = Some(Pending::Clear);
                    a.question = None;
                    self.ui.set_visible(q.blocker, false);
                }
                return true;
            }
            if id == q.later {
                a.fly = Some((self.ui.rect(q.frame), 0.0));
                let green = paint::named(&self.ui, "gui.Green", Color::rgba(0, 255, 0, 255));
                self.ui.flash(a.footer.reset, Some(green));
                a.question = None;
                self.ui.set_visible(q.blocker, false);
                if let Some(info) = info {
                    self.declined.insert(a.who, info.talents.refund_points);
                }
                return true;
            }
        }
        let Some(slot) = a.slots.iter().find(|s| s.button == id).cloned() else {
            return false;
        };
        if slot.talent.showcase.is_some() {
            let button = self.ui.rect(id);
            for p in &mut a.popups {
                let open = p.showcase.eq_ignore_ascii_case(&slot.talent.identifier);
                self.ui.set_visible(p.frame, open);
                p.closing = false;
                if open {
                    let r = self.ui.rect(p.frame);
                    let place = popup_place(button, [r.w, r.h]);
                    self.ui.set_screen_offset(p.frame, place);
                }
            }
            self.ui.recompute();
            return true;
        }
        let row = &a.rows[slot.row];
        let rules = a.tree.as_ref().map(|t| Arc::clone(&t.rules));
        if let Some((info, rules)) = info.zip(rules)
            && let Some(stage) = rules
                .subtrees
                .iter()
                .find(|s| s.identifier.eq_ignore_ascii_case(&row.subtree))
                .and_then(|s| s.stages.get(row.stage))
            && rules.click(&info, stage, &slot.talent.identifier, &mut a.selection)
        {
            self.refresh_talents(model, t);
        }
        true
    }

    /// Opens the reset popup (`tab-menu.md` §8.3).
    fn ask_reset(&mut self, info: &CharacterInfo, t: &dyn MenuTexts) {
        let Some(a) = &mut self.built.talents else {
            return;
        };
        let Some(area) = a.node else { return };
        let ui = &mut self.ui;
        if let Some(old) = a.question.take() {
            ui.set_visible(old.blocker, false);
        }
        let before = info.talents.reset_count.min(info.level());
        let blocker = ui.frame(
            Some(area),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        let frame = ui.frame(
            Some(blocker),
            Layout::rel(0.6, 0.8).anchor(Anchor::Center),
            StyleRef::Default,
        );
        ui.recompute();
        // The same margin on every side, 5 % of the shorter one.
        let r = ui.rect(frame);
        let margin = 0.05 * r.w.min(r.h) as f32;
        let inner = |side: i32| 1.0 - margin / side.max(1) as f32;
        let column = ui.group(
            Some(frame),
            Layout::rel(inner(r.w), inner(r.h)).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let line = |ui: &mut Ui, h: f32, s: &str, align, font, wrap| {
            let id = text(ui, column, Layout::rel(1.0, h), s, align, font);
            ui.set_text_options(id, Some(font), wrap, None);
            ui.set_focusable(id, false);
            id
        };
        let header = t.game("talentresetheader");
        let header = line(
            ui,
            0.15,
            &header,
            Alignment::CENTER,
            "SubHeadingFont",
            false,
        );
        let share = if before > 0 { 0.25 } else { 0.5 };
        let prompt = t.game("talentresetprompt");
        let left = Alignment::CENTER_LEFT;
        let mut wrapped = vec![line(ui, share, &prompt, left, "Font", true)];
        if before > 0 {
            let warning = t
                .game("talentresetpromptwarning")
                .replace("[count]", &before.to_string());
            let id = line(ui, 0.25, &warning, left, "Font", true);
            let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
            ui.set_text_color(id, red);
            wrapped.push(id);
        }
        let buttons = ui.group(
            Some(column),
            Layout::rel(1.0, 0.35),
            true,
            Anchor::CenterLeft,
        );
        let button = |ui: &mut Ui, key: &str| {
            ui.button(
                Some(buttons),
                Layout::rel(0.5, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            )
        };
        let confirm = button(ui, "holdtoconfirm");
        let later = button(ui, "decidelater");
        ui.set_click_silent(confirm);
        ui.recompute();
        // User rule: a long translation shrinks instead of sticking out.
        ui.set_auto_scale(header, true, false);
        for id in wrapped {
            shrink_to_height(ui, id);
        }
        normalize(ui, &[confirm, later]);
        let bar = ui.custom(Some(confirm), Layout::rel(1.0, 1.0));
        ui.recompute();
        self.built.custom.insert(bar, Custom::Hold { part: 0.0 });
        a.question = Some(Question {
            blocker,
            frame,
            confirm,
            bar,
            later,
            held: 0.0,
        });
    }

    /// The flying frame of a declined reset.
    pub(super) fn draw_talents(&mut self, list: &mut UiDrawList) {
        let Some(a) = &self.built.talents else {
            return;
        };
        let Some((from, time)) = a.fly else { return };
        let to = self.ui.rect(a.footer.reset);
        let k = (time / FLY).clamp(0.0, 1.0);
        let at = |a: i32, b: i32| (a as f32 + (b - a) as f32 * k) as i32;
        let r = Rect::new(
            at(from.x, to.x),
            at(from.y, to.y),
            at(from.w, to.w),
            at(from.h, to.h),
        );
        if let Some(s) = paint::style_sprite(&self.ui, "GUIFrame", State::None) {
            paint::ui_sprite(&mut self.ui, list, &s, r, Color::WHITE);
        }
    }

    /// The selected talents (tests).
    #[cfg(test)]
    pub(super) fn talent_selection(&self) -> Vec<String> {
        let a = self.built.talents.as_ref();
        a.map(|a| a.selection.iter().map(str::to_owned).collect())
            .unwrap_or_default()
    }

    /// The reset popup's buttons, confirm and later (tests).
    #[cfg(test)]
    pub(super) fn question_buttons(&self) -> Option<[NodeId; 2]> {
        let q = self.built.talents.as_ref()?.question.as_ref()?;
        Some([q.confirm, q.later])
    }
}

/// Makes a wrapped text smaller until it is not higher than its place.
fn shrink_to_height(ui: &mut Ui, id: NodeId) {
    for step in 0..10 {
        if ui.text_size(id)[1] <= ui.rect(id).h as f32 {
            break;
        }
        ui.set_text_scale(id, 0.95 - 0.05 * step as f32);
    }
}
