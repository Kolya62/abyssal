// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the question after death opens beside itself: the skills that are lost, the bots to go on as, a
//! new character.
//!
//! Rules: docs/specs/net-campaign.md §14.5.

use std::sync::Arc;

use abyssal_content::characters::appearance::HeadChoice;
use abyssal_core::collections::HashMap;

use super::{SkillLoss, normal, red};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint::{self, icon_fit};
use crate::hud::inventory::Icon;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::crew_hiring::Person;
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::new_character::NewCharacter;
use crate::screens::net_lobby::{LobbyContent, MyCharacter};
use crate::screens::new_game::HeadPainter;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Height of somebody in the list, as in the hiring window (`02-crew-hiring.md` §2.3).
const ROW_HEIGHT: f32 = 55.0;

/// Something drawn by hand.
#[derive(Debug, Clone)]
pub(super) enum Picture {
    Head(HeadChoice),
    Icon(Icon, Color),
}

impl Picture {
    pub fn draw(&self, heads: &mut HeadPainter, list: &mut UiDrawList, at: Rect) {
        match self {
            Self::Head(head) => heads.draw(list, *head, at.to_f32(), 1.0),
            Self::Icon(icon, color) => icon_fit(list, icon, at.to_f32(), *color, 1.0),
        }
    }
}

/// The open panel.
#[derive(Debug)]
pub(super) enum Panel {
    Skills(SkillsPanel),
    Bots(BotsPanel),
    New(Box<NewPanel>),
}

impl Panel {
    pub fn frame(&self) -> NodeId {
        match self {
            Self::Skills(p) => p.frame,
            Self::Bots(p) => p.frame,
            Self::New(p) => p.frame,
        }
    }

    pub fn close(self, ui: &mut Ui) {
        let frame = self.frame();
        if let Self::New(p) = self {
            p.character.close(ui);
        }
        ui.remove(frame);
    }

    /// Escape: closes what it has opened itself; false when there is nothing.
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        match self {
            Self::New(p) => p.character.escape(ui),
            _ => false,
        }
    }

    /// For tests.
    pub fn part(&self, what: &str) -> Option<NodeId> {
        match (self, what) {
            (Self::Skills(p), "cancel") => Some(p.close),
            (Self::Bots(p), _) => p.part(what),
            (Self::New(p), "cancel") => Some(p.cancel),
            (Self::New(p), "apply") => Some(p.apply),
            _ => None,
        }
    }
}

/// A frame right of the question, as wide as it and `tall` times as high, but inside the screen; and
/// the part of it that is filled.
fn beside(ui: &mut Ui, question: NodeId, tall: f32, inside: f32) -> [NodeId; 2] {
    let q = ui.rect(question);
    let (sw, sh) = ui.screen();
    let h = scale_i(q.h, tall).min(sh as i32);
    let w = q.w.min(sw as i32 - q.right());
    let y = (q.y + (q.h - h) / 2).clamp(0, sh as i32 - h);
    let frame = ui.frame(
        None,
        Layout::abs(w, h).offset(q.right(), y),
        StyleRef::Default,
    );
    let inner = ui.frame(
        Some(frame),
        Layout::rel(0.9, inside).anchor(Anchor::Center),
        StyleRef::None,
    );
    ui.set_focusable(inner, false);
    ui.recompute();
    [frame, inner]
}

/// Two small buttons side by side at the bottom of `inner`; returns them and what is left above.
fn two_buttons(
    ui: &mut Ui,
    inner: NodeId,
    t: &dyn MenuTexts,
    keys: [&str; 2],
) -> ([NodeId; 2], i32) {
    let r = ui.rect(inner);
    let h = ui.style_height("GUIButtonSmall").unwrap_or(24);
    let h = h.max(scale_i(r.h, 0.08));
    let anchors = [Anchor::BottomLeft, Anchor::BottomRight];
    let mut i = 0;
    let buttons = keys.map(|key| {
        let id = ui.button(
            Some(inner),
            Layout::abs(scale_i(r.w, 0.475), h).anchor(anchors[i]),
            &t.game(key),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(id, true, false);
        i += 1;
        id
    });
    (buttons, r.h - h - scale_i(r.h, 0.05))
}

// ---- skills ----

#[derive(Debug)]
pub(super) struct SkillsPanel {
    frame: NodeId,
    close: NodeId,
}

impl SkillsPanel {
    pub fn build(ui: &mut Ui, question: NodeId, skills: &[SkillLoss], t: &dyn MenuTexts) -> Self {
        let [frame, inner] = beside(ui, question, 1.0, 0.85);
        let whole = ui.rect(inner);
        let close_h = ui.style_height("GUIButtonSmall").unwrap_or(24);
        let bright = paint::named(ui, "TextColorBright", Color::WHITE);
        let widths = [0.4, 0.3, 0.3].map(|s| scale_i(whole.w, s));
        let keys = [
            "Skills",
            "deathprompt.SkillsLostHeader",
            "deathprompt.respawnnow",
        ];
        // Every line has its place, or the columns would come apart when a word is wrapped.
        let lines = skills.len() as i32 + 2;
        let line = ((whole.h - close_h) / lines.max(1)).max(1);
        let mut x = 0;
        let mut heads = Vec::new();
        for (key, w) in keys.iter().zip(widths) {
            let id = ui.text(
                Some(inner),
                Layout::abs(w, line * 3 / 2).offset(x, 0),
                &t.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SubHeadingFont"), true, None);
            ui.set_text_color(id, bright);
            ui.keep_words(id, 0.5);
            heads.push(id);
            x += w;
        }
        let scale = heads.iter().map(|h| ui.text_scale(*h)).fold(1.0, f32::min);
        for head in heads {
            ui.freeze_text_scale(head, scale);
        }
        for (i, skill) in skills.iter().enumerate() {
            let y = line * 3 / 2 + line * i as i32;
            let number =
                |(left, change): (i32, i32)| format!("{left} ({})", red(&change.to_string()));
            let words = [
                skill.name.clone(),
                number(skill.left[0]),
                number(skill.left[1]),
            ];
            let mut x = 0;
            for (k, (text, w)) in words.iter().zip(widths).enumerate() {
                let id = ui.text(
                    Some(inner),
                    Layout::abs(w, line).offset(x, y),
                    text,
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_auto_scale(id, true, true);
                if k == 0 {
                    ui.set_tooltip(id, skill.tip.clone());
                }
                x += w;
            }
        }
        let close = ui.button(
            Some(inner),
            Layout::abs(widths[0], close_h).anchor(Anchor::BottomLeft),
            &t.game("Close"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_auto_scale(close, true, false);
        ui.recompute();
        Self { frame, close }
    }

    pub fn closed(&self, events: &[UiEvent]) -> bool {
        events.contains(&UiEvent::Clicked(self.close))
    }
}

// ---- bots ----

/// The bots a player can go on as.
#[derive(Debug)]
pub(super) struct BotsPanel {
    frame: NodeId,
    list: NodeId,
    rows: Vec<(NodeId, usize)>,
    shown: Arc<Vec<Person>>,
    chosen: Option<usize>,
    cancel: NodeId,
    select: NodeId,
}

impl BotsPanel {
    pub fn beside(
        ui: &mut Ui,
        question: NodeId,
        bots: &Arc<Vec<Person>>,
        pictures: &mut HashMap<NodeId, Picture>,
        t: &dyn MenuTexts,
    ) -> Self {
        let parts = beside(ui, question, 1.0, 0.9);
        Self::fill(ui, parts, bots, pictures, t)
    }

    /// In the middle of the screen, as large as beside the question.
    pub fn centred(
        ui: &mut Ui,
        bots: &Arc<Vec<Person>>,
        pictures: &mut HashMap<NodeId, Picture>,
        t: &dyn MenuTexts,
    ) -> Self {
        let place = Layout::rel(super::FRAME, super::FRAME).anchor(Anchor::Center);
        let frame = ui.frame(None, place, StyleRef::Default);
        let inner = Layout::rel(0.9, 0.9).anchor(Anchor::Center);
        let inner = ui.frame(Some(frame), inner, StyleRef::None);
        ui.set_focusable(inner, false);
        ui.recompute();
        Self::fill(ui, [frame, inner], bots, pictures, t)
    }

    fn fill(
        ui: &mut Ui,
        [frame, inner]: [NodeId; 2],
        bots: &Arc<Vec<Person>>,
        pictures: &mut HashMap<NodeId, Picture>,
        t: &dyn MenuTexts,
    ) -> Self {
        let ([cancel, select], room) = two_buttons(ui, inner, t, ["Cancel", "inputtype.select"]);
        let w = ui.rect(inner).w;
        let list = ui.list_box(Some(inner), Layout::abs(w, room), StyleRef::Default);
        ui.set_list_spacing(list, 1);
        ui.recompute();
        let mut panel = Self {
            frame,
            list,
            rows: Vec::new(),
            shown: Arc::clone(bots),
            chosen: None,
            cancel,
            select,
        };
        panel.show(ui, pictures, t);
        panel
    }

    fn show(&mut self, ui: &mut Ui, pictures: &mut HashMap<NodeId, Picture>, t: &dyn MenuTexts) {
        for (row, _) in self.rows.drain(..) {
            ui.remove(row);
        }
        let content = ui.list_content(self.list);
        let h = (ui.scale().y_scale * ROW_HEIGHT) as i32;
        if self.shown.is_empty() {
            let r = ui.rect(content);
            let none = ui.text(
                Some(content),
                Layout::abs(r.w, r.h),
                &t.game("deathprompt.nobotsavailable"),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(none, None, true, None);
            ui.set_fixed_size(none, true);
            ui.set_focusable(none, false);
            self.rows.push((none, usize::MAX));
        }
        for p in self.shown.iter() {
            let row = person(ui, content, h, p, pictures);
            self.rows.push((row, p.id));
        }
        ui.recompute();
        let kept = self.rows.iter().find(|(_, id)| Some(*id) == self.chosen);
        self.chosen = kept.map(|(_, id)| *id);
        if let Some((row, _)) = kept {
            ui.set_list_selection(self.list, &[*row]);
        }
        ui.set_enabled(self.select, self.chosen.is_some());
    }

    /// Shows the bots there are now.
    pub fn follow(
        &mut self,
        ui: &mut Ui,
        bots: &Arc<Vec<Person>>,
        pictures: &mut HashMap<NodeId, Picture>,
        t: &dyn MenuTexts,
    ) {
        if self.shown != *bots {
            self.shown = Arc::clone(bots);
            self.show(ui, pictures, t);
        }
    }

    /// `Some(None)`: closed; `Some(Some(id))`: this one.
    pub fn event(&mut self, ui: &mut Ui, events: &[UiEvent]) -> Option<Option<usize>> {
        let selected = ui.list_selection(self.list);
        let chosen = self.rows.iter().find(|(row, _)| selected.contains(row));
        self.chosen = chosen.map(|(_, id)| *id).filter(|id| *id != usize::MAX);
        ui.set_enabled(self.select, self.chosen.is_some());
        if events.contains(&UiEvent::Clicked(self.cancel)) {
            return Some(None);
        }
        let taken = events.contains(&UiEvent::Clicked(self.select));
        self.chosen.filter(|_| taken).map(Some)
    }

    pub fn close(self, ui: &mut Ui) {
        ui.remove(self.frame);
    }

    pub fn frame(&self) -> NodeId {
        self.frame
    }

    pub fn row(&self, id: usize) -> Option<NodeId> {
        { self.rows.iter() }
            .find(|(_, i)| *i == id)
            .map(|(row, _)| *row)
    }

    pub fn part(&self, what: &str) -> Option<NodeId> {
        match what {
            "cancel" => Some(self.cancel),
            "select" => Some(self.select),
            _ => None,
        }
    }
}

/// Somebody in the list: head, name, job, best skill.
fn person(
    ui: &mut Ui,
    content: NodeId,
    h: i32,
    p: &Person,
    pictures: &mut HashMap<NodeId, Picture>,
) -> NodeId {
    let w = ui.rect(content).w.max(1);
    let row = ui.frame(
        Some(content),
        Layout::abs(w, h),
        StyleRef::Named("ListBoxElement"),
    );
    ui.set_fixed_size(row, true);
    let edge = scale_i(h, 0.1);
    let side = h - 2 * edge;
    let head = ui.custom(Some(row), Layout::abs(side, side).offset(edge, edge));
    ui.set_focusable(head, false);
    if let Some(h) = p.head {
        pictures.insert(head, Picture::Head(h));
    }
    let x = side + 2 * edge;
    let skill_w = side * 2;
    let room = (w - x - skill_w - edge).max(1);
    let mut words = |text: &str, y: i32, align, font: Option<&'static str>, color: Color| {
        let id = ui.text(
            Some(row),
            Layout::abs(room, side / 2).offset(x, y),
            text,
            align,
            StyleRef::Default,
        );
        ui.set_text_options(id, font, false, None);
        ui.set_text_color(id, color);
        ui.set_text_truncated(id, text);
        ui.set_focusable(id, false);
    };
    let plain = Color::WHITE;
    let color = p.job_color.unwrap_or(plain);
    words(&p.name, edge, Alignment::BOTTOM_LEFT, None, color);
    let under = p.title.as_deref().unwrap_or(&p.job);
    let y = edge + side / 2;
    words(under, y, Alignment::TOP_LEFT, Some("SmallFont"), plain);
    if let Some(level) = p.skill {
        let x = w - skill_w - edge;
        let text = ui.text(
            Some(row),
            Layout::abs(side, side).offset(x, edge),
            &(level as i32).to_string(),
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_padding(text, [0.0; 4]);
        let color = normal(ui);
        ui.set_text_color(text, color);
        ui.set_focusable(text, false);
        let small = scale_i(side, 0.8);
        let icon = ui.custom(
            Some(row),
            Layout::abs(small, small)
                .offset(x + side + (side - small) / 2, edge + (side - small) / 2),
        );
        ui.set_focusable(icon, false);
        if let Some((i, c)) = &p.skill_icon {
            pictures.insert(icon, Picture::Icon(i.clone(), *c));
        }
    }
    row
}

// ---- a new character ----

#[derive(Debug)]
pub(super) struct NewPanel {
    frame: NodeId,
    character: NewCharacter,
    cancel: NodeId,
    apply: NodeId,
}

impl NewPanel {
    pub fn build(
        ui: &mut Ui,
        question: NodeId,
        content: Arc<LobbyContent>,
        me: MyCharacter,
        t: &dyn MenuTexts,
    ) -> Self {
        let [frame, inner] = beside(ui, question, 1.5, 0.9);
        let ([cancel, apply], room) = two_buttons(ui, inner, t, ["Cancel", "ApplySettingsYes"]);
        let w = ui.rect(inner).w;
        let place = ui.frame(Some(inner), Layout::abs(w, room), StyleRef::None);
        ui.set_focusable(place, false);
        ui.recompute();
        let character = NewCharacter::build(ui, place, t, content, me);
        Self {
            frame,
            character,
            cancel,
            apply,
        }
    }

    /// `Some(None)`: closed; `Some(Some(me))`: this one.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
    ) -> Option<Option<MyCharacter>> {
        if let Some(me) = self.character.update(ui, t, events) {
            return Some(Some(me));
        }
        if events.contains(&UiEvent::Clicked(self.apply)) {
            self.character.ask(ui, t);
        }
        events
            .contains(&UiEvent::Clicked(self.cancel))
            .then_some(None)
    }

    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        self.character.draw_custom(ui, id, list);
    }
}
