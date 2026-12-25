// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The job page of the player's character: three slots of preferred jobs,
//! the list to choose from, the preview of an item set and the window
//! about a job.
//! Rules: `docs/specs/net-lobby-screen.md` §8.1.

use std::sync::Arc;

use super::model::{JobChoice, JobItemView, LobbyContent, LobbyJob};
use super::widgets::{named, px};
use crate::color::Color;
use crate::hud::inventory::SMALL_SLOT;
use crate::hud::machines::frame::label_value;
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent, UiSound};

/// Preferred jobs.
const SLOTS: usize = 3;
/// Jobs per row of the choice, and rows visible at once.
const PER_ROW: usize = 3;
const MAX_ROWS: usize = 4;
/// Items per row of the preview.
const ITEMS_PER_ROW: usize = 5;

/// A job (index into the content) and its item set.
type Pick = (usize, usize);

/// Puts a job into a slot (§8.1): another slot with that job takes what the
/// slot had, and filled slots move up. Returns the next empty slot that can
/// be chosen.
fn put(slots: &mut [Option<Pick>; SLOTS], at: usize, pick: Pick) -> Option<usize> {
    if at >= SLOTS {
        return None;
    }
    let other = (0..SLOTS).find(|&i| i != at && slots[i].is_some_and(|s| s.0 == pick.0));
    if let Some(other) = other {
        slots[other] = slots[at];
    }
    slots[at] = Some(pick);
    close_gaps(slots);
    slots.iter().position(Option::is_none)
}

/// Filled slots first, in their order.
fn close_gaps(slots: &mut [Option<Pick>; SLOTS]) {
    slots.sort_by_key(Option::is_none);
}

/// The parts of a job's card: in a slot or in the choice.
#[derive(Debug, Clone, Default)]
struct Card {
    /// Number buttons, one per item set.
    variants: Vec<NodeId>,
    info: Option<NodeId>,
    remove: Option<NodeId>,
}

fn job_name(t: &dyn MenuTexts, job: &LobbyJob) -> String {
    t.game(&format!("JobName.{}", job.identifier))
}

/// Fills a button with a job's card (emptied first).
fn fill_card(
    ui: &mut Ui,
    parent: NodeId,
    t: &dyn MenuTexts,
    job: &LobbyJob,
    variant: usize,
    in_slot: bool,
) -> Card {
    clear(ui, parent);
    let inner = Layout::rel(0.85, 0.85).anchor(Anchor::Center);
    let inner = ui.frame(Some(parent), inner, StyleRef::None);
    ui.set_focusable(inner, false);
    let outfit = job
        .variants
        .get(variant)
        .or_else(|| job.variants.first())
        .and_then(|v| v.outfit.clone());
    let pictured = outfit.is_some();
    if let Some(outfit) = outfit {
        let image = ui.image_sprite(
            Some(inner),
            Layout::rel(1.0, 0.7).anchor(Anchor::Center),
            outfit,
            ScaleMode::SmallestExtent,
        );
        ui.set_focusable(image, false);
    }
    let glow = ui.frame(
        Some(parent),
        Layout::rel(1.0, 0.35).anchor(Anchor::BottomCenter),
        StyleRef::Named("OuterGlow"),
    );
    ui.set_color(glow, Color::BLACK);
    ui.set_focusable(glow, false);
    let place = if !pictured {
        Layout::rel(1.0, 1.0).anchor(Anchor::Center)
    } else if in_slot {
        Layout::rel(0.55, 0.3).anchor(Anchor::BottomCenter)
    } else {
        Layout::rel(0.95, 0.3).anchor(Anchor::BottomCenter)
    };
    let name = ui.text(
        Some(parent),
        place,
        &job_name(t, job),
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_text_padding(name, [0.0; 4]);
    ui.set_text_options(name, None, true, None);
    ui.keep_words(name, 0.75);
    if in_slot && pictured && ui.text_scale(name) < 0.8 {
        // Abyssal: a long word gets the slot's whole width above the two
        // buttons (the original makes it tiny between them).
        ui.recompute();
        let r = ui.rect(parent);
        let up = r.h * 3 / 40 + r.w * 3 / 20;
        ui.set_abs_size(name, [r.w * 19 / 20, (r.h * 7 / 20 - up).max(px(ui, 16.0))]);
        ui.set_offset(name, [0, up]);
        ui.freeze_text_scale(name, 1.0);
        ui.keep_words(name, 0.5);
    }
    if ui.text_line_count(name) > 1 {
        ui.set_text_align(name, Alignment::BOTTOM_CENTER);
    }
    let bright = job.color.lerp(Color::WHITE, 0.5);
    ui.set_text_state_colors(name, [job.color, bright, job.color, job.color]);
    ui.set_focusable(name, false);

    // Matches original behaviour: number buttons 0.18 high, 1.3 sizes apart.
    let count = job.variants.len();
    let variants = (0..count)
        .map(|i| {
            let x = 0.18 * 1.3 * (i as f32 - (count as f32 - 1.0) / 2.0);
            let b = ui.button(
                Some(parent),
                Layout::rel(0.18, 0.18)
                    .basis(ScaleBasis::BothHeight)
                    .anchor(Anchor::TopCenter)
                    .rel_offset(x, 0.02),
                &(i + 1).to_string(),
                Alignment::CENTER,
                StyleRef::Named("JobVariantButton"),
            );
            ui.set_selected(b, i == variant);
            b
        })
        .collect();
    let mut corner = |style: &str, anchor: Anchor| {
        in_slot.then(|| {
            ui.button(
                Some(parent),
                Layout::rel(0.15, 0.15)
                    .basis(ScaleBasis::BothWidth)
                    .anchor(anchor)
                    .rel_offset(0.075, 0.075),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            )
        })
    };
    Card {
        info: corner("GUIButtonInfo", Anchor::BottomLeft),
        remove: corner("GUICancelButton", Anchor::BottomRight),
        variants,
    }
}

/// Removes what a caller put into a button; its own parts stay.
fn clear(ui: &mut Ui, button: NodeId) {
    for old in ui.children(button).into_iter().skip(2) {
        ui.remove(old);
    }
}

/// The open list of jobs.
#[derive(Debug)]
struct Choice {
    canvas: NodeId,
    frame: NodeId,
    /// Button, job and shown item set, parts.
    cards: Vec<(NodeId, Pick, Card)>,
}

/// The preview of an item set.
#[derive(Debug)]
struct ItemsTip {
    canvas: NodeId,
    frame: NodeId,
    pick: Pick,
}

/// The window about a job.
#[derive(Debug)]
struct JobWindow {
    canvas: NodeId,
    behind: NodeId,
    close: NodeId,
}

/// The page.
#[derive(Debug)]
pub(super) struct Jobs {
    /// The page's frame; the choice opens left of it.
    page: NodeId,
    row: NodeId,
    buttons: [NodeId; SLOTS],
    cards: [Card; SLOTS],
    slots: [Option<Pick>; SLOTS],
    selected: Option<usize>,
    choice: Option<Choice>,
    tip: Option<ItemsTip>,
    window: Option<JobWindow>,
}

impl Jobs {
    /// Builds the slots into the lower part of `page`.
    pub fn build(ui: &mut Ui, page: NodeId) -> Self {
        let place = Layout::rel(1.0, 0.6).anchor(Anchor::BottomCenter);
        let back = ui.frame_part(Some(page), place, "GUIListBox", "GUIFrame");
        ui.set_focusable(back, false);
        let edge = px(ui, 10.0);
        ui.recompute();
        let r = ui.rect(back);
        let row = ui.group(
            Some(back),
            Layout::abs((r.w - edge).max(1), (r.h - edge).max(1)).anchor(Anchor::Center),
            true,
            Anchor::TopLeft,
        );
        let buttons = [(); SLOTS].map(|()| {
            let b = ui.button(
                Some(row),
                Layout::rel(1.0 / SLOTS as f32, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::Named("ListBoxElementSquare"),
            );
            ui.set_click_silent(b);
            b
        });
        Self {
            page,
            row,
            buttons,
            cards: Default::default(),
            slots: [None; SLOTS],
            selected: None,
            choice: None,
            tip: None,
            window: None,
        }
    }

    /// The jobs, the most wanted first.
    pub fn jobs(&self, content: &LobbyContent) -> Vec<JobChoice> {
        self.slots
            .iter()
            .flatten()
            .filter_map(|&(job, variant)| {
                Some(JobChoice {
                    identifier: content.jobs.get(job)?.identifier.clone(),
                    variant,
                })
            })
            .collect()
    }

    /// Shows these jobs (unknown ones are left out).
    pub fn set(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        jobs: &[JobChoice],
    ) {
        let mut slots = [None; SLOTS];
        let known = jobs.iter().filter_map(|j| {
            let at = content
                .jobs
                .iter()
                .position(|k| k.identifier.eq_ignore_ascii_case(&j.identifier))?;
            let last = content.jobs[at].variants.len().saturating_sub(1);
            Some((at, j.variant.min(last)))
        });
        for (slot, pick) in slots.iter_mut().zip(known) {
            *slot = Some(pick);
        }
        self.slots = slots;
        self.show_all(ui, t, content);
    }

    fn show_all(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent) {
        ui.recompute();
        for i in 0..SLOTS {
            self.show(ui, t, content, i);
        }
    }

    fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent, i: usize) {
        let button = self.buttons[i];
        let job = self.slots[i].and_then(|(job, v)| content.jobs.get(job).map(|j| (j, v)));
        if let Some((job, variant)) = job {
            ui.set_focusable(button, true);
            self.cards[i] = fill_card(ui, button, t, job, variant, true);
            return;
        }
        clear(ui, button);
        self.cards[i] = Card::default();
        let first = self.slots.iter().position(Option::is_none) == Some(i);
        ui.set_focusable(button, first);
        let mut line = |s: &str, place: Layout, font: &'static str, alpha: f32| {
            let id = ui.text(Some(button), place, s, Alignment::CENTER, StyleRef::Default);
            ui.set_text_options(id, Some(font), true, None);
            ui.keep_words(id, 0.5);
            let color = if alpha < 1.0 {
                Color::WHITE.mul_alpha(alpha)
            } else {
                named(ui, "TextColorNormal")
            };
            ui.set_text_color(id, color);
            ui.set_focusable(id, false);
        };
        let number = (i + 1).to_string();
        let dim = if first { 0.5 } else { 0.15 };
        line(&number, Layout::rel(1.0, 0.6), "LargeFont", dim);
        if first {
            line(
                &t.game("clicktoselectjob"),
                Layout::rel(1.0, 0.4).anchor(Anchor::BottomCenter),
                "SmallFont",
                1.0,
            );
        }
    }

    fn select(&mut self, ui: &mut Ui, slot: Option<usize>) {
        self.selected = slot;
        for (i, b) in self.buttons.into_iter().enumerate() {
            ui.set_selected(b, slot == Some(i));
        }
    }

    fn close_choice(&mut self, ui: &mut Ui) {
        if let Some(c) = self.choice.take() {
            ui.remove(c.canvas);
        }
        self.select(ui, None);
    }

    /// Escape: closes the window or the list of jobs; false when neither is
    /// open.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if let Some(w) = self.window.take() {
            ui.remove(w.canvas);
            return true;
        }
        let open = self.choice.is_some();
        self.close_choice(ui);
        open
    }

    /// Closes whatever lies over the lobby.
    pub fn close(&mut self, ui: &mut Ui) {
        self.close_choice(ui);
        for canvas in [
            self.tip.take().map(|t| t.canvas),
            self.window.take().map(|w| w.canvas),
        ]
        .into_iter()
        .flatten()
        {
            ui.remove(canvas);
        }
    }

    fn open_choice(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent) {
        if self.choice.is_some() || content.jobs.is_empty() {
            return;
        }
        let chosen = |job: usize| self.slots.iter().flatten().find(|s| s.0 == job);
        let mut picks: Vec<Pick> = (0..content.jobs.len())
            .map(|j| chosen(j).copied().unwrap_or((j, 0)))
            .collect();
        picks.sort_by_key(|p| chosen(p.0).is_some());
        let side = px(ui, 150.0);
        let rows = picks.len().div_ceil(PER_ROW).min(MAX_ROWS) as i32;
        let page = ui.rect(self.page);
        let top = ui.rect(self.row).y;
        let w = page.w.min(page.x).max(1);
        let edge = px(ui, 10.0);
        let h = ((side * rows + 2 * edge) as f32 / 0.95) as i32;
        // Abyssal: a long list stays on the screen.
        let y = top.min(ui.screen().1 as i32 - h).max(0);
        let canvas = ui.canvas();
        let frame = ui.frame(
            Some(canvas),
            Layout::abs(w, h).offset(page.x - w, y),
            StyleRef::Named("GUIFrameListBox"),
        );
        let list = ui.list_box(
            Some(frame),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            StyleRef::Named("GUIFrameListBox"),
        );
        ui.set_list_selectable(list, false);
        ui.set_list_padding(list, [edge; 4]);
        let into = ui.list_content(list);
        let mut cards = Vec::new();
        for picks in picks.chunks(PER_ROW) {
            let row = ui.group(
                Some(into),
                Layout::rel(1.0, 0.1).limits([0, side], [i32::MAX, side]),
                true,
                Anchor::TopLeft,
            );
            for &pick in picks {
                let b = ui.button(
                    Some(row),
                    Layout::rel(1.0 / PER_ROW as f32, 1.0),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("ListBoxElementSquare"),
                );
                ui.set_click_silent(b);
                cards.push((b, pick, Card::default()));
            }
        }
        ui.recompute();
        ui.recompute();
        for (b, pick, card) in &mut cards {
            *card = fill_card(ui, *b, t, &content.jobs[pick.0], pick.1, false);
        }
        self.choice = Some(Choice {
            canvas,
            frame,
            cards,
        });
    }

    fn open_window(&mut self, ui: &mut Ui, t: &dyn MenuTexts, job: &LobbyJob) {
        let canvas = ui.canvas();
        let full = ui.screen();
        let whole = Layout::abs(full.0 as i32, full.1 as i32);
        let blocker = ui.frame(Some(canvas), whole, StyleRef::Named("GUIBackgroundBlocker"));
        let behind = ui.button(
            Some(blocker),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        let (x, y) = (full.0 as f32 / 1920.0, full.1 as f32 / 1080.0);
        let size = [(500.0 * x) as i32, (400.0 * y) as i32];
        let frame = ui.frame(
            Some(blocker),
            Layout::abs(size[0], size[1]).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let inner = Layout::rel(0.9, 0.9).anchor(Anchor::Center);
        let inner = ui.frame(Some(frame), inner, StyleRef::None);
        let title = ui.text(
            Some(inner),
            Layout::rel(1.0, 0.1),
            &job_name(t, job),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.set_auto_scale(title, true, true);
        let button_h = ui.style_height("GUIButton").unwrap_or(px(ui, 37.0));
        let r = ui.rect(inner);
        let top = r.h / 10;
        let list = ui.list_box(
            Some(inner),
            Layout::abs(r.w, (r.h - top - button_h - px(ui, 8.0)).max(1)).offset(0, top),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        ui.set_list_spacing(list, px(ui, 5.0));
        // The bar's room is kept, so that the wrapping holds.
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let into = ui.list_content(list);
        let line = |ui: &mut Ui, s: &str, font: &'static str| {
            let id = ui.text(
                Some(into),
                Layout::rel(1.0, 0.0),
                s,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some(font), true, None);
            let h = ui.text_height(id).ceil() as i32;
            ui.set_limits(id, [0, h], [i32::MAX, h]);
            ui.set_focusable(id, false);
        };
        let about = format!("JobDescription.{}", job.identifier);
        line(ui, &t.game_opt(&about).unwrap_or_default(), "SmallFont");
        line(ui, &t.game("Skills"), "LargeFont");
        let language = ui.resources().language.clone();
        for (skill, [from, to]) in &job.skills {
            let levels = if to > from {
                format!("{from} - {to}")
            } else {
                from.to_string()
            };
            let name = t.game(&format!("SkillName.{skill}"));
            let text = label_value(&name, &levels, &language);
            line(ui, &format!("   - {text}"), "SmallFont");
        }
        let close = ui.button(
            Some(inner),
            Layout::rel(0.25, 0.05).anchor(Anchor::BottomRight),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(close, true, false);
        self.window = Some(JobWindow {
            canvas,
            behind,
            close,
        });
    }

    fn close_tip(&mut self, ui: &mut Ui) {
        if let Some(tip) = self.tip.take() {
            ui.remove(tip.canvas);
        }
    }

    fn open_tip(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        pick: Pick,
        over: Rect,
    ) {
        self.close_tip(ui);
        let Some(set) = content
            .jobs
            .get(pick.0)
            .and_then(|j| j.variants.get(pick.1))
        else {
            return;
        };
        let canvas = ui.canvas();
        let w = px(ui, 400.0);
        let frame = ui.frame(
            Some(canvas),
            Layout::abs(w, px(ui, 180.0)),
            StyleRef::Named("GUIToolTip"),
        );
        let edge = px(ui, 10.0);
        let title = ui.text(
            Some(frame),
            Layout::abs(w - 2 * edge, 0)
                .anchor(Anchor::TopCenter)
                .offset(0, edge),
            &t.game("startingequipmentname")
                .replace("[number]", &(pick.1 + 1).to_string()),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("SubHeadingFont"), false, None);
        let mut y = edge + ui.fit_text_height(title) + px(ui, 15.0);
        let space = px(ui, 5.0);
        let per_row = ITEMS_PER_ROW as i32;
        let side = px(ui, 72.0).min((w - 2 * edge - space * (per_row - 1)) / per_row);
        // Each kind of item once, with how many there are of it.
        let mut kinds: Vec<JobItemView> = Vec::new();
        for item in &set.items {
            match kinds.iter_mut().find(|k| k.name == item.name) {
                Some(kind) => kind.count += item.count,
                None => kinds.push(item.clone()),
            }
        }
        for items in kinds.chunks(ITEMS_PER_ROW) {
            let n = items.len() as i32;
            let mut x = (w - n * side - (n - 1) * space) / 2;
            for item in items {
                let place = Layout::abs(side, side).offset(x, y);
                let slot = match &content.inventory_atlas {
                    Some(atlas) => ui.image_sprite(
                        Some(frame),
                        place,
                        SpriteDef {
                            texture: Some(Arc::clone(atlas)),
                            source: Some(SMALL_SLOT.map(|v| v as i32)),
                            size: [1.0, 1.0],
                            overrides: Vec::new(),
                        },
                        ScaleMode::SmallestExtent,
                    ),
                    None => ui.frame(Some(frame), place, StyleRef::None),
                };
                if let Some(icon) = &item.icon {
                    ui.image_sprite(
                        Some(slot),
                        Layout::rel(0.9, 0.9).anchor(Anchor::Center),
                        icon.clone(),
                        ScaleMode::SmallestExtent,
                    );
                }
                if item.count > 1 {
                    let count = ui.text(
                        Some(slot),
                        Layout::rel(1.0, 1.0),
                        &format!("x{}", item.count),
                        Alignment::BOTTOM_RIGHT,
                        StyleRef::Default,
                    );
                    ui.set_text_padding(count, [0.0, 0.0, 5.0, 0.0]);
                    ui.set_text_color(count, Color::WHITE);
                }
                x += side + space;
            }
            y += side + space;
        }
        let h = px(ui, 180.0).max(y + edge);
        ui.set_abs_size(frame, [w, h]);
        ui.set_abs_size(title, [w - 2 * edge, ui.rect(title).h]);
        let right = over.right() - w;
        let x = if right < 0 { over.x } else { right };
        ui.set_offset(frame, [x, (over.y - h).max(0)]);
        ui.recompute();
        let mut open = vec![frame];
        while let Some(id) = open.pop() {
            open.extend(ui.children(id));
            ui.set_focusable(id, false);
        }
        self.tip = Some(ItemsTip {
            canvas,
            frame,
            pick,
        });
    }

    /// Handles a click; true when the jobs changed.
    pub fn event(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: &LobbyContent,
        event: &UiEvent,
    ) -> bool {
        let UiEvent::Clicked(id) = *event else {
            return false;
        };
        if let Some(w) = &self.window {
            if id == w.close || id == w.behind {
                ui.remove(w.canvas);
                self.window = None;
            }
            return false;
        }
        for i in 0..SLOTS {
            let card = self.cards[i].clone();
            if let Some(v) = card.variants.iter().position(|b| *b == id) {
                let Some((job, old)) = self.slots[i] else {
                    continue;
                };
                self.slots[i] = Some((job, v));
                self.show(ui, t, content, i);
                return v != old;
            }
            if card.info == Some(id) {
                if let Some(job) = self.slots[i].and_then(|s| content.jobs.get(s.0)) {
                    self.open_window(ui, t, job);
                }
                return false;
            }
            if card.remove == Some(id) {
                self.slots[i] = None;
                close_gaps(&mut self.slots);
                self.close_choice(ui);
                self.close_tip(ui);
                self.show_all(ui, t, content);
                return true;
            }
            // Not a click on one of the card's own buttons.
            if self.buttons[i] == id && ui.hovered_button() == Some(id) {
                ui.push_sound(UiSound::Select);
                self.select(ui, Some(i));
                self.open_choice(ui, t, content);
                return false;
            }
        }
        let Some(choice) = &mut self.choice else {
            return false;
        };
        for (button, pick, card) in &mut choice.cards {
            if let Some(v) = card.variants.iter().position(|b| *b == id) {
                pick.1 = v;
                *card = fill_card(ui, *button, t, &content.jobs[pick.0], v, false);
                return false;
            }
            if *button == id && ui.hovered_button() == Some(id) {
                ui.push_sound(UiSound::Select);
                let (pick, at) = (*pick, self.selected.unwrap_or(0));
                match put(&mut self.slots, at, pick) {
                    Some(next) => self.select(ui, Some(next)),
                    None => self.close_choice(ui),
                }
                self.show_all(ui, t, content);
                return true;
            }
        }
        false
    }

    /// Each update: a press beside the choice closes it, and the preview
    /// of the item set whose number the mouse is on.
    pub fn update(&mut self, ui: &mut Ui, t: &dyn MenuTexts, content: &LobbyContent) {
        if let Some(c) = &self.choice
            && ui.primary_held()
            && !ui.mouse_is_on(c.frame)
        {
            self.close_choice(ui);
        }
        let on = ui.hovered_button();
        let slots = (0..SLOTS).map(|i| (self.buttons[i], self.slots[i], &self.cards[i]));
        let list = self.choice.iter().flat_map(|c| &c.cards);
        let list = list.map(|(b, pick, card)| (*b, Some(*pick), card));
        let hovered = slots.chain(list).find_map(|(button, pick, card)| {
            let v = card.variants.iter().position(|b| Some(*b) == on)?;
            Some((ui.rect(button), (pick?.0, v)))
        });
        if let Some((over, pick)) = hovered {
            if self.tip.as_ref().is_none_or(|t| t.pick != pick) {
                self.open_tip(ui, t, content, pick, over);
            }
        } else if let Some(tip) = &self.tip {
            let (r, margin) = (ui.rect(tip.frame), px(ui, 60.0));
            let near = Rect::new(
                r.x - margin,
                r.y - margin,
                r.w + 2 * margin,
                r.h + 2 * margin,
            );
            if !near.contains(ui.mouse_pos()) {
                self.close_tip(ui);
            }
        }
    }

    /// Slots, then the parts of their cards: numbers, info, remove (tests).
    #[cfg(test)]
    pub fn slot(&self, i: usize) -> (NodeId, Vec<NodeId>, Option<NodeId>, Option<NodeId>) {
        let c = &self.cards[i];
        (self.buttons[i], c.variants.clone(), c.info, c.remove)
    }

    /// The open choice: button, job and numbers of each card (tests).
    #[cfg(test)]
    pub fn choice(&self) -> Option<Vec<(NodeId, usize, Vec<NodeId>)>> {
        self.choice.as_ref().map(|c| {
            c.cards
                .iter()
                .map(|(b, p, card)| (*b, p.0, card.variants.clone()))
                .collect()
        })
    }

    /// The previewed item set and the window's closing button (tests).
    #[cfg(test)]
    pub fn overlays(&self) -> (Option<Pick>, Option<NodeId>) {
        (
            self.tip.as_ref().map(|t| t.pick),
            self.window.as_ref().map(|w| w.close),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choosing_a_job_swaps_moves_up_and_goes_on() {
        let mut s = [None; SLOTS];
        assert_eq!(put(&mut s, 0, (4, 1)), Some(1));
        assert_eq!(s, [Some((4, 1)), None, None]);
        // Into the last slot: it moves up.
        assert_eq!(put(&mut s, 2, (5, 0)), Some(2));
        assert_eq!(s, [Some((4, 1)), Some((5, 0)), None]);
        // A job of another slot: they swap.
        assert_eq!(put(&mut s, 0, (5, 1)), Some(2));
        assert_eq!(s, [Some((5, 1)), Some((4, 1)), None]);
        assert_eq!(put(&mut s, 2, (6, 0)), None);
        // The only job into an empty slot: one entry stays.
        let mut s = [Some((1, 0)), None, None];
        assert_eq!(put(&mut s, 1, (1, 2)), Some(1));
        assert_eq!(s, [Some((1, 2)), None, None]);
        assert_eq!(put(&mut s, 9, (1, 2)), None);
    }
}
