// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The box that warns of a round whose perks do not fit its submarines, with the time that is left
//! to stop it. Rules: `docs/specs/net-pvp.md` §5.2.

use crate::color::Color;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::widgets::{named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// A perk that does nothing in the round.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UselessPerk {
    /// Its shown name.
    pub name: String,
    /// The shown name of what it is listed under.
    pub category: String,
    /// The submarine it has nothing to do on.
    pub submarine: String,
}

/// The box.
#[derive(Debug)]
pub struct StartWarningBox {
    frame: MessageBox,
    bar: NodeId,
    label: NodeId,
    cancel: NodeId,
    seconds: f32,
    /// What the label says now.
    shown: Option<i32>,
}

fn lines(ui: &mut Ui, parent: NodeId, words: &str) -> i32 {
    let id = ui.text(
        Some(parent),
        Layout::rel(1.0, 0.0),
        words,
        Alignment::TOP_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, None, true, None);
    ui.set_focusable(id, false);
    let h = ui.fit_text_height(id);
    ui.set_fixed_size(id, true);
    h
}

impl StartWarningBox {
    /// Builds the box over everything built before; the round begins in `seconds`.
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, perks: &[UselessPerk], seconds: f32) -> Self {
        let aspect = ui.screen().0 as f32 / ui.screen().1.max(1) as f32;
        let narrow = 1.0 - (1.4 - aspect).max(0.0);
        let (frame, content) = MessageBox::build_custom(
            ui,
            &t.game("warning"),
            &[t.game("Cancel")],
            [0.3 / narrow.max(0.4), 0.4],
            [px(ui, 400.0), px(ui, 300.0)],
        );
        ui.recompute();
        let room = ui.rect(content);
        let title = ui.children(content).first().map_or(0, |id| ui.rect(*id).h);
        let body = lines(ui, content, &t.game("startgamewarning"));
        let bar_h = px(ui, 30.0);
        let list = ui.list_box(Some(content), Layout::abs(room.w, 10), StyleRef::Default);
        ui.set_fixed_size(list, true);
        ui.set_list_selectable(list, false);
        // Four parts with 5 px between them.
        let rest = room.h - title - body - bar_h - 3 * 5;
        ui.set_abs_size(list, [room.w, rest.max(px(ui, 40.0))]);
        ui.recompute();
        let inside = ui.list_content(list);
        for p in perks {
            let words = t
                .game("startgamewarningformat")
                .replace("[category]", &p.category)
                .replace("[perk]", &p.name)
                .replace("[submarine]", &p.submarine);
            lines(ui, inside, &words);
        }
        let bar = ui.progress_bar(Some(content), Layout::abs(room.w, bar_h), StyleRef::Default);
        ui.set_fixed_size(bar, true);
        let label = ui.text(
            Some(bar),
            Layout::rel(1.0, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_color(label, Color::WHITE);
        ui.set_auto_scale(label, true, true);
        ui.set_focusable(label, false);
        let cancel = frame.buttons()[0];
        let mut warning = Self {
            frame,
            bar,
            label,
            cancel,
            seconds: seconds.max(0.1),
            shown: None,
        };
        warning.show(ui, t, seconds);
        ui.recompute();
        warning
    }

    /// Shows how much time is left.
    pub fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts, left: f32) {
        let left = left.max(0.0);
        let orange = named(ui, "Orange");
        ui.set_progress(self.bar, (left / self.seconds).min(1.0), Some(orange));
        let whole = left as i32;
        if self.shown != Some(whole) {
            self.shown = Some(whole);
            let words = t.game("startggamewarningprogress");
            ui.set_text(self.label, &words.replace("[seconds]", &whole.to_string()));
        }
    }

    /// Whether the player stops the round.
    #[must_use]
    pub fn stops(&self, events: &[UiEvent]) -> bool {
        events.contains(&UiEvent::Clicked(self.cancel))
    }

    /// Removes the box.
    pub fn close(self, ui: &mut Ui) {
        self.frame.close(ui);
    }
}
