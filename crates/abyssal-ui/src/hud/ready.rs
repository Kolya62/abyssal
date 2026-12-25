// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ready check: the button beside the one that ends the round, the question with its time, and the
//! list of who has said what. Whether there is one is the client's business.
//!
//! Rules: docs/specs/net-campaign.md §9.1.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::input::InputEvent;
use crate::rect::{Anchor, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

// Matches original behaviour: places and sizes.
/// The button that ends the round, whose neighbour this one is.
const END_WIDTH: f32 = 450.0;
const BUTTON: [f32; 2] = [50.0, 40.0];
const BUTTON_GAP: f32 = 16.0;
/// Edge and height of the area of the buttons at the top.
const PADDING: f32 = 11.0;
const TOP_BUTTONS: f32 = 50.0;
/// How far the boxes are from the corner.
const CORNER: f32 = 64.0;
/// The question and the list: share of the screen, and at least this many px.
const QUESTION: ([f32; 2], [i32; 2]) = ([0.2, 0.15], [300, 200]);
const RESULTS: ([f32; 2], [i32; 2]) = ([0.2, 0.3], [300, 400]);
const ROW_SHARE: f32 = 0.15;

/// Somebody who is asked.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadyPerson {
    /// Name.
    pub name: String,
    /// Colour of their job.
    pub color: Option<Color>,
    /// Icon of their job.
    pub icon: Option<Icon>,
    /// What they have said.
    pub ready: Option<bool>,
}

/// A ready check as the player sees it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadyView {
    /// Another number for another check.
    pub number: u64,
    /// The question.
    pub question: String,
    /// How much of the time has passed, 0 to 1.
    pub time: f32,
    /// The player has answered.
    pub answered: bool,
    /// It is over.
    pub over: bool,
    /// Everybody who is asked.
    pub people: Vec<ReadyPerson>,
}

/// The button.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReadyButton {
    /// Seconds until it can be used again.
    pub wait: f32,
    /// How many seconds that is at most.
    pub longest: f32,
    /// How far the button that ends the round is moved down.
    pub shift: i32,
}

/// What the player has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyAction {
    /// Asks everybody.
    Ask,
    /// Answers.
    Answer(bool),
}

#[derive(Debug)]
struct Question {
    frame: NodeId,
    timer: NodeId,
    buttons: [NodeId; 2],
}

#[derive(Debug)]
struct Results {
    frame: NodeId,
    close: NodeId,
    /// Everybody's two marks: ready, not ready.
    marks: Vec<[NodeId; 2]>,
    icons: Vec<(NodeId, Icon, Color)>,
}

/// The ready check on the screen.
pub struct ReadyHud {
    ui: Ui,
    button: Option<(NodeId, [Color; 5])>,
    question: Option<Question>,
    results: Option<Results>,
    wait: Option<MessageBox>,
    /// The check that is shown, and whether its list was closed.
    shown: Option<u64>,
    closed: bool,
}

impl std::fmt::Debug for ReadyHud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadyHud")
            .field("question", &self.question)
            .field("results", &self.results)
            .finish_non_exhaustive()
    }
}

/// Between white and the style's red.
fn warmth(red: Color, share: f32) -> Color {
    let share = share.clamp(0.0, 1.0);
    let mix = |to: u8| (255.0 + (f32::from(to) - 255.0) * share) as u8;
    Color::rgba(mix(red.r), mix(red.g), mix(red.b), 255)
}

impl ReadyHud {
    /// Without anything to see.
    pub fn new(resources: UiResources, size: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(resources, size)?,
            button: None,
            question: None,
            results: None,
            wait: None,
            shown: None,
            closed: false,
        })
    }

    fn forget(&mut self) {
        self.ui.clear();
        self.button = None;
        self.question = None;
        self.results = None;
        self.wait = None;
    }

    /// The pointer is over one of its parts.
    #[must_use]
    pub fn mouse_on(&self) -> bool {
        let parts = [
            self.button.as_ref().map(|(b, _)| *b),
            self.question.as_ref().map(|q| q.frame),
            self.results.as_ref().map(|r| r.frame),
        ];
        let pointer = self.ui.pointer();
        let over = |id: NodeId| pointer.is_some_and(|p| self.ui.rect(id).contains(p));
        self.wait.is_some() || parts.into_iter().flatten().any(over)
    }

    /// A window event. Returns whether it belongs to the ready check alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.ui.resize((*w, *h));
            self.forget();
        }
        self.ui.input(ev);
        self.mouse_on() && matches!(ev, InputEvent::Button { pressed: true, .. })
    }

    /// One frame; returns what the player has done.
    pub fn frame(
        &mut self,
        dt: f32,
        button: Option<ReadyButton>,
        check: Option<&ReadyView>,
        t: &dyn MenuTexts,
    ) -> Option<ReadyAction> {
        self.show_button(button, t);
        self.show_check(check, t);
        let events = self.ui.update(dt);
        if let Some(wait) = &self.wait
            && wait.clicked(&events).is_some()
            && let Some(wait) = self.wait.take()
        {
            wait.close(&mut self.ui);
        }
        let clicked = |id: NodeId| events.contains(&UiEvent::Clicked(id));
        if self.results.as_ref().is_some_and(|r| clicked(r.close)) {
            self.closed = true;
            self.close_results();
        }
        if let Some(q) = &self.question {
            let [yes, no] = q.buttons.map(clicked);
            if yes || no {
                self.close_question();
                return Some(ReadyAction::Answer(yes));
            }
        }
        let (button, (id, _)) = button.zip(self.button.as_ref())?;
        if !clicked(*id) {
            return None;
        }
        if button.wait > 0.0 {
            let left = (button.wait as i32).to_string();
            let text = t.game("readycheck.pleasewait").replace("[seconds]", &left);
            let close = [t.game("Close")];
            let title = t.game("ReadyCheck.Title");
            self.wait = Some(MessageBox::build(&mut self.ui, &title, &text, &close, None));
            return None;
        }
        Some(ReadyAction::Ask)
    }

    fn show_button(&mut self, button: Option<ReadyButton>, t: &dyn MenuTexts) {
        let Some(b) = button else {
            if let Some((id, _)) = self.button.take() {
                self.ui.remove(id);
            }
            return;
        };
        let ui = &mut self.ui;
        let s = ui.scale();
        let (id, colors) = match &self.button {
            Some(known) => *known,
            None => {
                let size = BUTTON.map(|v| (v * s.scale) as i32);
                let id = ui.button(
                    None,
                    Layout::abs(size[0], size[1]),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("RepairBuyButton"),
                );
                ui.set_tooltip(id, Some(t.game("ReadyCheck.Tooltip")));
                let colors = ui.state_colors(id).unwrap_or([Color::WHITE; 5]);
                self.button = Some((id, colors));
                (id, colors)
            }
        };
        let middle = ui.screen().0 as i32 / 2;
        let x = middle + (END_WIDTH * s.x_scale) as i32 / 2 + (BUTTON_GAP * s.scale) as i32;
        let line = ((PADDING + TOP_BUTTONS / 2.0) * s.scale) as i32;
        let y = line - (BUTTON[1] * s.scale) as i32 / 2 + b.shift;
        ui.set_offset(id, [x, y]);
        let red = paint::named(ui, "Red", Color::rgba(245, 105, 105, 255));
        let share = if b.longest > 0.0 {
            b.wait / b.longest
        } else {
            0.0
        };
        let normal = if share > 0.0 {
            warmth(red, share)
        } else {
            colors[0]
        };
        ui.set_state_colors(id, [normal, colors[1], colors[2], colors[3], colors[4]]);
        ui.recompute();
    }

    fn close_question(&mut self) {
        if let Some(q) = self.question.take() {
            self.ui.remove(q.frame);
        }
    }

    fn close_results(&mut self) {
        if let Some(r) = self.results.take() {
            self.ui.remove(r.frame);
        }
    }

    fn show_check(&mut self, check: Option<&ReadyView>, t: &dyn MenuTexts) {
        let number = check.map(|c| c.number);
        if self.shown != number {
            self.shown = number;
            self.closed = false;
            self.close_question();
            self.close_results();
        }
        let Some(check) = check else { return };
        if check.answered || check.over {
            self.close_question();
        } else if self.question.is_none() {
            self.ask(check, t);
        }
        if let Some(q) = &self.question {
            self.ui
                .set_progress(q.timer, check.time.clamp(0.0, 1.0), None);
        }
        // It stays after the end, until the player closes it.
        if check.answered && !self.closed && self.results.is_none() && !check.over {
            self.list(check, t);
        }
        if let Some(r) = &self.results {
            for ([yes, no], p) in r.marks.iter().zip(&check.people) {
                self.ui.set_visible(*yes, p.ready == Some(true));
                self.ui.set_visible(*no, p.ready == Some(false));
            }
        }
    }

    /// A box in the corner, at least `needed` px high: its frame, and a column inside.
    fn corner(&mut self, (share, least): ([f32; 2], [i32; 2]), title: &str) -> [NodeId; 2] {
        let ui = &mut self.ui;
        let (w, h) = ui.screen();
        let size = [
            least[0].max((w as f32 * share[0]) as i32),
            least[1].max((h as f32 * share[1]) as i32),
        ];
        let away = (CORNER * ui.scale().scale) as i32;
        let frame = ui.frame(
            None,
            Layout::abs(size[0], size[1])
                .anchor(Anchor::TopRight)
                .offset(away, away),
            StyleRef::Default,
        );
        let column = ui.group(
            Some(frame),
            Layout::rel(0.9, 0.85).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(column, 5, 0.0, false);
        let head = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            title,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(head, Some("SubHeadingFont"), true, None);
        ui.fit_text_height(head);
        ui.set_fixed_size(head, true);
        [frame, column]
    }

    fn ask(&mut self, check: &ReadyView, t: &dyn MenuTexts) {
        let [frame, column] = self.corner(QUESTION, &t.game("ReadyCheck.Title"));
        let ui = &mut self.ui;
        let body = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            &check.question,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(body, None, true, None);
        ui.fit_text_height(body);
        ui.set_fixed_size(body, true);
        let whole = ui.rect(column);
        let bar = scale_i(whole.h, 0.125).max(8);
        let line = ui.group(
            Some(column),
            Layout::abs(whole.w, bar),
            false,
            Anchor::Center,
        );
        let timer = ui.progress_bar(Some(line), Layout::rel(0.8, 1.0), StyleRef::Default);
        ui.set_fixed_size(line, true);
        let orange = paint::named(ui, "Orange", Color::rgba(255, 164, 71, 255));
        ui.set_progress(timer, 0.0, Some(orange));
        let height = ui.style_height("GUIButton").unwrap_or(35);
        let buttons = ["Yes", "No"].map(|key| {
            let b = ui.button(
                Some(column),
                Layout::abs(scale_i(whole.w, 0.6), height),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(b, true, false);
            ui.set_fixed_size(b, true);
            b
        });
        ui.relayout_group(column);
        ui.recompute();
        for b in buttons {
            let r = ui.rect(b);
            let x = whole.x + (whole.w - r.w) / 2;
            ui.set_screen_offset(b, [x - r.x, 0]);
        }
        // The original's box is too low for a long question.
        let bottom = ui.rect(buttons[1]).bottom();
        let [r, inner] = [ui.rect(frame), ui.rect(column)];
        let more = bottom - inner.bottom();
        if more > 0 {
            ui.set_fixed_size(column, true);
            ui.set_abs_size(frame, [r.w, r.h + more]);
            ui.set_abs_size(column, [inner.w, inner.h + more]);
        }
        ui.recompute();
        self.question = Some(Question {
            frame,
            timer,
            buttons,
        });
    }

    fn list(&mut self, check: &ReadyView, t: &dyn MenuTexts) {
        let [frame, column] = self.corner(RESULTS, &t.game("ReadyCheck.Title"));
        let ui = &mut self.ui;
        let whole = ui.rect(column);
        let height = ui.style_height("GUIButton").unwrap_or(35);
        let list = ui.list_box(
            Some(column),
            Layout::abs(whole.w, scale_i(whole.h, 0.8) - height),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.relayout_group(column);
        ui.recompute();
        let content = ui.list_content(list);
        let room = ui.rect(content);
        // The original's list is as high as the box allows without its button.
        let row = scale_i(scale_i(whole.h, 0.8), ROW_SHARE);
        let (mut marks, mut icons) = (Vec::new(), Vec::new());
        for p in &check.people {
            let line = ui.frame(
                Some(content),
                Layout::abs(room.w, row),
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_fixed_size(line, true);
            let color = p.color.unwrap_or(Color::WHITE);
            if let Some(icon) = &p.icon {
                let at = ui.custom(Some(line), Layout::abs(row, row));
                icons.push((at, icon.clone(), color));
            }
            let name = ui.text(
                Some(line),
                Layout::abs(room.w - 2 * row, row).offset(row, 0),
                &p.name,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(name, true, false);
            ui.set_text_color(name, color);
            marks.push(["MissionCompletedIcon", "MissionFailedIcon"].map(|style| {
                let id = ui.image(
                    Some(line),
                    Layout::abs(row, row).offset(room.w - row, 0),
                    StyleRef::Named(style),
                );
                ui.set_visible(id, false);
                id
            }));
        }
        let close = ui.button(
            Some(frame),
            Layout::abs(scale_i(whole.w, 0.6), height)
                .anchor(Anchor::BottomCenter)
                .offset(0, scale_i(ui_height(ui, frame), 0.075)),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(close, true, false);
        ui.recompute();
        self.results = Some(Results {
            frame,
            close,
            marks,
            icons,
        });
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws everything without a cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let icons = self.results.as_ref().map(|r| r.icons.clone());
        let icons = icons.unwrap_or_default();
        self.ui.draw_layers(list, &mut |ui, id, list| {
            if let Some((_, icon, color)) = icons.iter().find(|(i, ..)| *i == id) {
                paint::icon_fit(list, icon, ui.rect(id).to_f32(), *color, 1.0);
            }
        });
        self.ui.draw_tooltip_layer(list);
    }

    /// Whether the question is on the screen: it ticks.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.question.is_some()
    }

    /// Where the button is, for tests.
    #[must_use]
    pub fn button_at(&self) -> Option<[f32; 2]> {
        self.button.as_ref().map(|(b, _)| self.middle(*b))
    }

    /// Where an answer is given, for tests.
    #[must_use]
    pub fn answer_at(&self, yes: bool) -> Option<[f32; 2]> {
        let [y, n] = self.question.as_ref()?.buttons;
        Some(self.middle(if yes { y } else { n }))
    }

    /// Where the list is closed, for tests.
    #[must_use]
    pub fn close_at(&self) -> Option<[f32; 2]> {
        self.results.as_ref().map(|r| self.middle(r.close))
    }

    fn middle(&self, id: NodeId) -> [f32; 2] {
        let r = self.ui.rect(id);
        [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]
    }

    /// Texts and buttons that do not fit, for layout checks.
    pub fn text_problems(&mut self) -> Vec<String> {
        self.ui.update(0.0);
        let mut out = self.ui.text_problems();
        let ui = &self.ui;
        let mut inside = |frame: NodeId, parts: &[NodeId]| {
            let r = ui.rect(frame);
            for p in parts.iter().map(|p| ui.rect(*p)) {
                if p.x < r.x || p.right() > r.right() || p.y < r.y || p.bottom() > r.bottom() {
                    out.push(format!("{p:?} outside the box {r:?}"));
                }
            }
        };
        if let Some(q) = &self.question {
            inside(q.frame, &[q.timer, q.buttons[0], q.buttons[1]]);
        }
        if let Some(r) = &self.results {
            inside(r.frame, &[r.close]);
        }
        out
    }
}

fn ui_height(ui: &Ui, id: NodeId) -> i32 {
    ui.rect(id).h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_cools_down_from_red_to_white() {
        let red = Color::rgba(245, 105, 105, 255);
        assert_eq!(warmth(red, 0.0), Color::rgba(255, 255, 255, 255));
        assert_eq!(warmth(red, 1.0), red);
        assert_eq!(warmth(red, 7.0), red);
        assert_eq!(warmth(red, 0.5), Color::rgba(250, 180, 180, 255));
    }
}
