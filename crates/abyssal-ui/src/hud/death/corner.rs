// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The controls right of the line about respawns, for a player without a character.
//!
//! Rules: docs/specs/net-campaign.md §14.5.

use crate::rect::{Anchor, Rect};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// What there is to choose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChoiceView {
    /// The room for the controls.
    pub place: Rect,
    /// To come back in this round: whether that is chosen, and what it costs (percent).
    pub back: Option<(bool, i32)>,
    /// To go on as a bot.
    pub bots: bool,
    /// To hire somebody to go on as.
    pub hire: bool,
}

/// What the player has done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Click {
    Bots,
    Hire,
    Return(bool),
}

#[derive(Debug)]
struct Built {
    row: NodeId,
    bots: Option<NodeId>,
    hire: Option<NodeId>,
    back: Option<NodeId>,
}

#[derive(Debug, Default)]
pub(super) struct Corner {
    built: Option<(ChoiceView, Built)>,
}

impl Corner {
    pub fn show(&mut self, ui: &mut Ui, view: Option<&ChoiceView>, t: &dyn MenuTexts) {
        // Only the tick changes by itself.
        let same = |a: &ChoiceView, b: &ChoiceView| {
            let plain = |v: &ChoiceView| ChoiceView {
                back: v.back.map(|(_, percent)| (false, percent)),
                ..*v
            };
            plain(a) == plain(b)
        };
        if let (Some((old, built)), Some(new)) = (&mut self.built, view)
            && same(old, new)
        {
            if let (Some(id), Some((on, _))) = (built.back, new.back)
                && old.back != new.back
            {
                ui.set_ticked(id, on);
            }
            *old = *new;
            return;
        }
        if let Some((_, built)) = self.built.take() {
            ui.remove(built.row);
        }
        self.built = view.map(|v| (*v, Built::new(ui, v, t)));
    }

    fn parts(&self) -> impl Iterator<Item = NodeId> {
        let built = self.built.as_ref().map(|(_, b)| [b.bots, b.hire, b.back]);
        built.into_iter().flatten().flatten()
    }

    pub fn mouse_on(&self, ui: &Ui) -> bool {
        let pointer = ui.pointer();
        self.parts()
            .any(|id| pointer.is_some_and(|p| ui.rect(id).contains(p)))
    }

    pub fn event(&self, ui: &Ui, events: &[UiEvent]) -> Option<Click> {
        let (_, built) = self.built.as_ref()?;
        let clicked =
            |id: Option<NodeId>| id.is_some_and(|id| events.contains(&UiEvent::Clicked(id)));
        if clicked(built.bots) {
            return Some(Click::Bots);
        }
        if clicked(built.hire) {
            return Some(Click::Hire);
        }
        let back = built.back?;
        let toggled = |e: &UiEvent| matches!(e, UiEvent::Toggled(id, _) if *id == back);
        events
            .iter()
            .any(toggled)
            .then(|| Click::Return(ui.ticked(back)))
    }

    /// For tests.
    pub fn part(&self, what: &str) -> Option<NodeId> {
        let (_, built) = self.built.as_ref()?;
        match what {
            "bots" => built.bots,
            "corner-hire" => built.hire,
            _ => built.back,
        }
    }
}

impl Built {
    fn new(ui: &mut Ui, view: &ChoiceView, t: &dyn MenuTexts) -> Self {
        let r = view.place;
        let row = ui.frame(None, Layout::abs(r.w, r.h).offset(r.x, r.y), StyleRef::None);
        ui.set_focusable(row, false);
        let count = [view.bots, view.hire, view.back.is_some()];
        let count = count.into_iter().filter(|on| *on).count().max(1) as i32;
        let gap = r.h / 10;
        let w = (r.w - gap * (count - 1)) / count;
        let h = r.h * 9 / 10;
        let mut x = 0;
        let mut next = || {
            // Higher than the style wants its buttons: some words need two lines.
            let place = Layout::abs(w, h)
                .anchor(Anchor::CenterLeft)
                .offset(x, 0)
                .limits([w, h], [w, h]);
            x += w + gap;
            place
        };
        let button = |ui: &mut Ui, on: bool, key: &str, next: &mut dyn FnMut() -> Layout| {
            on.then(|| {
                let id = ui.button(
                    Some(row),
                    next(),
                    &t.game(key),
                    Alignment::CENTER,
                    StyleRef::Named("GUIButtonSmall"),
                );
                ui.set_text_options(id, None, true, None);
                id
            })
        };
        let bots = button(
            ui,
            view.bots,
            "takeoverbotquestionprompttakeoverbot",
            &mut next,
        );
        let hire = button(ui, view.hire, "npctitle.hrmanager", &mut next);
        let back = view.back.map(|(on, percent)| {
            let words = t.game("respawnquestionpromptrespawn");
            let id = ui.tick_box(Some(row), next(), &words, StyleRef::Default);
            if let Some(label) = ui.tick_box_label(id) {
                ui.set_text_options(label, None, true, None);
            }
            let tip = t.game("respawnquestionprompt");
            ui.set_tooltip(id, Some(tip.replace("[percentage]", &percent.to_string())));
            ui.set_ticked(id, on);
            id
        });
        ui.recompute();
        // Long words get smaller letters, long sentences more lines.
        let all: Vec<NodeId> = [bots, hire, back].into_iter().flatten().collect();
        ui.fit_words(&all, 1.0);
        Self {
            row,
            bots,
            hire,
            back,
        }
    }
}
