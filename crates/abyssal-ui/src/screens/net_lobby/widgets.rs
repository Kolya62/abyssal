// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building blocks of the multiplayer screens: headers, labelled sliders,
//! carousels, and the texts of times and percentages.
//! Rules: `docs/specs/net-lobby-screen.md` §1, §6, §7.

use crate::color::Color;
use crate::hud::character::paint;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// `v` scaled with the interface.
pub(crate) fn px(ui: &Ui, v: f32) -> i32 {
    (v * ui.scale().scale) as i32
}

/// A colour of the style files.
pub(crate) fn named(ui: &Ui, name: &str) -> Color {
    paint::named(ui, name, Color::WHITE)
}

/// `part` (0–1) as a percentage in the language's format.
pub(crate) fn percent(t: &dyn MenuTexts, part: f32) -> String {
    let n = (part * 100.0).round_ties_even() as i32;
    t.game("percentageformat")
        .replace("[value]", &n.to_string())
}

/// A time in hours, minutes and seconds; parts that are 0 are left out.
pub(crate) fn readable_time(t: &dyn MenuTexts, seconds: f32) -> String {
    abyssal_core::readable_time::readable_time(&|key| t.game(key), seconds)
}

/// `text` with one to three dots, one more each second.
pub(crate) fn dots(text: &str, time: f32) -> String {
    format!("{text}{}", ".".repeat(time as usize % 3 + 1))
}

/// A header above a list (§1).
pub(crate) fn sub_header(ui: &mut Ui, parent: NodeId, text: &str) -> NodeId {
    let min = px(ui, 28.0);
    let id = ui.text(
        Some(parent),
        Layout::rel(1.0, 0.055).limits([0, min], [i32::MAX; 2]),
        text,
        Alignment::BOTTOM_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some("SubHeadingFont"), false, None);
    let bright = named(ui, "TextColorBright");
    ui.set_text_color(id, bright);
    ui.set_auto_scale(id, true, false);
    ui.set_focusable(id, false);
    id
}

/// A text box with a clearing cross and a word in it that says what it is
/// for while it is empty and without focus.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SearchBox {
    /// The text box.
    pub field: NodeId,
    word: NodeId,
}

impl SearchBox {
    pub fn build(ui: &mut Ui, parent: NodeId, layout: Layout, word: &str) -> Self {
        let field = ui.text_box(
            Some(parent),
            layout,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.add_text_box_cross(field);
        let (frame, icon) = ui.text_box_parts(field).unwrap_or((field, None));
        if let Some(icon) = icon {
            ui.set_visible(icon, false);
        }
        let word = ui.text(
            Some(frame),
            Layout::rel(0.85, 1.0),
            word,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_auto_scale(word, true, false);
        let color = named(ui, "TextColorNormal").mul_alpha(0.6);
        ui.set_text_color(word, color);
        ui.set_focusable(word, false);
        Self { field, word }
    }

    /// What was typed, in lower case.
    pub fn wanted(self, ui: &Ui) -> String {
        ui.text_box_text(self.field).to_lowercase()
    }

    /// Each update: the word shows only in an unused box.
    pub fn update(self, ui: &mut Ui) {
        let used =
            ui.keyboard_focus() == Some(self.field) || !ui.text_box_text(self.field).is_empty();
        ui.set_visible(self.word, !used);
    }
}

/// An empty, invisible component that keeps room.
pub(crate) fn gap(ui: &mut Ui, parent: NodeId, w: f32, h: f32) -> NodeId {
    let id = ui.frame(Some(parent), Layout::rel(w, h), StyleRef::None);
    ui.set_focusable(id, false);
    id
}

/// Makes `row` as high as the wrapped text of `label` needs, at least
/// `least`, and keeps whole words in the label.
pub(crate) fn fit_row(ui: &mut Ui, row: NodeId, label: NodeId, least: i32) {
    ui.keep_words(label, 0.7);
    let h = (ui.text_height(label).ceil() as i32).max(least).max(1);
    ui.set_limits(row, [0, h], [i32::MAX, h]);
    ui.relayout_group(row);
}

/// A slider with a value beside it and, usually, a header line above
/// (§6). Reports when released.
#[derive(Debug, Clone)]
pub(crate) struct Slider {
    /// The whole.
    pub root: NodeId,
    /// The scroll bar.
    pub bar: NodeId,
    /// The value.
    pub label: NodeId,
    header: Option<NodeId>,
    line: i32,
    range: [f32; 2],
    step: f32,
    moved: bool,
}

/// What a slider is made of.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SliderSpec<'a> {
    /// Text key of the header (empty: none).
    pub header: &'a str,
    /// Text key of the tool tip (empty: none).
    pub tooltip: &'a str,
    /// Values at both ends.
    pub range: [f32; 2],
    /// Smallest change of the value.
    pub step: f32,
}

impl Slider {
    /// Builds it into a list.
    pub fn build(ui: &mut Ui, parent: NodeId, t: &dyn MenuTexts, spec: SliderSpec<'_>) -> Self {
        let root = ui.group(Some(parent), Layout::rel(1.0, 0.1), false, Anchor::TopLeft);
        let header = (!spec.header.is_empty()).then(|| {
            let header = ui.text(
                Some(root),
                Layout::rel(1.0, 0.0),
                &t.game(spec.header),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(header, None, true, None);
            ui.set_focusable(header, false);
            header
        });
        let row = ui.group(Some(root), Layout::rel(1.0, 0.5), true, Anchor::CenterLeft);
        ui.set_group(row, 0, 0.05, true);
        let indent = ui.custom(Some(row), Layout::abs(px(ui, 5.0), 1));
        ui.set_fixed_size(indent, true);
        let span = spec.range[1] - spec.range[0];
        let bar = ui.scroll_bar(
            Some(row),
            Layout::rel(0.5, 1.0),
            StyleRef::Named("GUISlider"),
            true,
            0.1,
            if span > 0.0 { spec.step / span } else { 0.0 },
        );
        // The slider's style has a fixed height; without one a text line's.
        let line = ui.style_height("GUISlider").unwrap_or(px(ui, 22.0)).max(1);
        ui.set_limits(row, [0, line], [i32::MAX, line]);
        let label = ui.text(
            Some(row),
            Layout::rel(0.5, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(label, Some("SmallFont"), false, None);
        ui.set_auto_scale(label, true, false);
        ui.set_focusable(label, false);
        if !spec.tooltip.is_empty() {
            ui.set_tooltip(bar, Some(t.game(spec.tooltip)));
        }
        let it = Self {
            root,
            bar,
            label,
            header,
            line,
            range: spec.range,
            step: spec.step,
            moved: false,
        };
        it.fit(ui);
        it
    }

    /// A line `w` wide with the value at the left and the slider in the last
    /// third.
    pub fn beside(ui: &mut Ui, parent: NodeId, spec: SliderSpec<'_>, w: i32) -> Self {
        let line = ui.style_height("GUISlider").unwrap_or(px(ui, 22.0)).max(1);
        // Room for two short lines of text.
        let high = line.max(px(ui, 28.0));
        let root = ui.group(Some(parent), Layout::abs(w, high), true, Anchor::CenterLeft);
        ui.set_fixed_size(root, true);
        let label = ui.text(
            Some(root),
            Layout::abs(w * 65 / 100, high),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(label, Some("SmallFont"), false, None);
        ui.set_text_padding(label, [0.0; 4]);
        ui.set_auto_scale(label, true, false);
        ui.set_focusable(label, false);
        let blank = ui.custom(Some(root), Layout::abs(w * 5 / 100, 1));
        ui.set_fixed_size(blank, true);
        let span = spec.range[1] - spec.range[0];
        let bar = ui.scroll_bar(
            Some(root),
            Layout::abs(w * 30 / 100, line),
            StyleRef::Named("GUISlider"),
            true,
            0.1,
            if span > 0.0 { spec.step / span } else { 0.0 },
        );
        Self {
            root,
            bar,
            label,
            header: None,
            line: high,
            range: spec.range,
            step: spec.step,
            moved: false,
        }
    }

    /// The header's lines for the present width.
    pub fn fit(&self, ui: &mut Ui) {
        let mut high = self.line;
        if let Some(header) = self.header {
            ui.keep_words(header, 0.7);
            let h = ui.text_height(header).ceil() as i32;
            ui.set_limits(header, [0, h], [i32::MAX, h]);
            high += h;
        }
        ui.set_limits(self.root, [0, high], [i32::MAX, high]);
        ui.relayout_group(self.root);
    }

    /// Changes the shown value: on one line, or on two in readable letters
    /// when it is too long for that.
    pub fn show(&self, ui: &mut Ui, text: &str) {
        ui.set_text_options(self.label, None, false, None);
        ui.set_auto_scale(self.label, true, false);
        ui.set_text(self.label, text);
        if ui.text_scale(self.label) < 0.75 {
            ui.set_text_options(self.label, None, true, None);
            ui.fit_words(&[self.label], 1.0);
        }
    }

    /// Position of the bar, 0–1.
    pub fn position(&self, ui: &Ui) -> f32 {
        ui.scroll_value(self.bar)
    }

    /// The value, a whole number of steps from the lower end.
    pub fn value(&self, ui: &Ui) -> f32 {
        let [from, to] = self.range;
        let raw = self.position(ui) * (to - from);
        let steps = if self.step > 0.0 {
            (raw / self.step).round() * self.step
        } else {
            raw
        };
        (from + steps).clamp(from.min(to), to.max(from))
    }

    /// Moves the bar to a value, unless the player holds it.
    pub fn set(&self, ui: &mut Ui, value: f32) {
        let [from, to] = self.range;
        if !ui.scroll_dragging(self.bar) && to != from {
            ui.set_scroll_value(self.bar, (value - from) / (to - from));
        }
    }

    /// Notes a movement; true if it was this slider's.
    pub fn moved(&mut self, event: &UiEvent) -> bool {
        let mine = matches!(event, UiEvent::Moved(id, _) if *id == self.bar);
        self.moved |= mine;
        mine
    }

    /// True once after the player let go of a moved bar.
    pub fn released(&mut self, ui: &Ui) -> bool {
        if self.moved && !ui.scroll_dragging(self.bar) {
            self.moved = false;
            return true;
        }
        false
    }
}

/// `<` value `>` (§6).
#[derive(Debug, Clone)]
pub(crate) struct Carousel {
    /// The control without its label.
    pub root: NodeId,
    left: NodeId,
    /// The shown value.
    pub shown: NodeId,
    right: NodeId,
    /// Shown texts and tool tips.
    values: Vec<(String, String)>,
    index: usize,
}

impl Carousel {
    /// Builds the control; it shows the first value.
    pub fn build(ui: &mut Ui, parent: NodeId, w: f32, values: Vec<(String, String)>) -> Self {
        let root = ui.group(Some(parent), Layout::rel(w, 1.0), true, Anchor::CenterLeft);
        ui.set_group(root, 0, 0.05, true);
        let arrow = |ui: &mut Ui, style: &str| {
            ui.button(
                Some(root),
                Layout::rel(0.15, 1.0),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            )
        };
        let left = arrow(ui, "GUIButtonToggleLeft");
        let shown = ui.text(
            Some(root),
            Layout::rel(0.7, 1.0),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUITextBox"),
        );
        ui.set_text_padding(shown, [5.0, 0.0, 5.0, 0.0]);
        ui.set_auto_scale(shown, true, false);
        let right = arrow(ui, "GUIButtonToggleRight");
        let mut it = Self {
            root,
            left,
            shown,
            right,
            values,
            index: 0,
        };
        it.select(ui, 0);
        it
    }

    /// The number of the shown value.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Shows a value (nothing happens when there is none of this number).
    pub fn select(&mut self, ui: &mut Ui, index: usize) {
        if let Some((text, tip)) = self.values.get(index) {
            self.index = index;
            ui.set_text(self.shown, text);
            ui.set_tooltip(self.shown, (!tip.is_empty()).then(|| tip.clone()));
        }
    }

    /// A click on an arrow: shows the next allowed value; both ends are
    /// joined.
    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent, allowed: &dyn Fn(usize) -> bool) -> bool {
        let n = self.values.len();
        let step = match *event {
            UiEvent::Clicked(id) if id == self.left => n.saturating_sub(1),
            UiEvent::Clicked(id) if id == self.right => 1,
            _ => return false,
        };
        if n < 2 {
            return false;
        }
        let next = (1..=n)
            .map(|k| (self.index + k * step) % n)
            .find(|&i| allowed(i));
        match next {
            Some(i) if i != self.index => {
                self.select(ui, i);
                true
            }
            _ => false,
        }
    }

    /// The arrows (tests).
    #[cfg(test)]
    pub fn arrows(&self) -> [NodeId; 2] {
        [self.left, self.right]
    }
}

/// `−` number `+` (whole numbers).
#[derive(Debug, Clone)]
pub(crate) struct Number {
    minus: NodeId,
    /// The box with the number.
    pub field: NodeId,
    plus: NodeId,
    most: u32,
}

impl Number {
    /// Builds it `w` px wide and `h` px high, showing 0.
    pub fn build(ui: &mut Ui, parent: NodeId, w: i32, h: i32, most: u32) -> Self {
        let root = ui.group(Some(parent), Layout::abs(w, h), true, Anchor::CenterLeft);
        ui.set_fixed_size(root, true);
        let button = |ui: &mut Ui, style: &str, sound: UiSound| {
            let b = ui.button(
                Some(root),
                Layout::abs(h, h),
                "",
                Alignment::CENTER,
                StyleRef::Named(style),
            );
            ui.set_click_sound(b, sound);
            b
        };
        let minus = button(ui, "GUIMinusButton", UiSound::Decrease);
        let field = ui.text_box(
            Some(root),
            Layout::abs((w - 2 * h).max(1), h),
            "0",
            Alignment::CENTER,
            StyleRef::Named("GUITextBoxNoIcon"),
        );
        let plus = button(ui, "GUIPlusButton", UiSound::Increase);
        Self {
            minus,
            field,
            plus,
            most,
        }
    }

    /// The number; what is none counts as 0.
    pub fn value(&self, ui: &Ui) -> u32 {
        let text = ui.text_box_text(self.field);
        text.trim().parse().unwrap_or(0).min(self.most)
    }

    /// Clicks on the buttons, and typed numbers put right.
    pub fn event(&self, ui: &mut Ui, event: &UiEvent) {
        let now = self.value(ui);
        let next = match *event {
            UiEvent::Clicked(id) if id == self.minus => now.saturating_sub(1),
            UiEvent::Clicked(id) if id == self.plus => (now + 1).min(self.most),
            UiEvent::FocusLost(id) if id == self.field => now,
            UiEvent::Submitted(id) if id == self.field => return ui.release_focus(),
            _ => return,
        };
        ui.set_text_box_text(self.field, &next.to_string());
    }

    /// The buttons (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> [NodeId; 2] {
        [self.minus, self.plus]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Formats;

    impl MenuTexts for Formats {
        fn game(&self, key: &str) -> String {
            match key {
                "percentageformat" => "[value] %".into(),
                "timeformathours" => "[hours] h".into(),
                "timeformatminutes" => "[minutes] m".into(),
                "timeformatseconds" => "[seconds] s".into(),
                _ => key.into(),
            }
        }
        fn own(&self, key: &str, _: &[(&str, &str)]) -> String {
            key.into()
        }
    }

    #[test]
    fn times_leave_out_what_is_zero() {
        let time = |s: f32| readable_time(&Formats, s);
        assert_eq!(time(0.0), "0 s");
        assert_eq!(time(59.9), "59 s");
        assert_eq!(time(60.0), "1 m");
        assert_eq!(time(95.0), "1 m 35 s");
        assert_eq!(time(3600.0), "1 h");
        assert_eq!(time(3661.0), "1 h 1 m 1 s");
    }

    #[test]
    fn percentages_round_to_even() {
        assert_eq!(percent(&Formats, 0.125), "12 %");
        assert_eq!(percent(&Formats, 1.0), "100 %");
    }

    #[test]
    fn dots_run_from_one_to_three() {
        let at = |t| dots("x", t);
        assert_eq!(
            [at(0.0), at(1.5), at(2.0), at(3.0)],
            ["x.", "x..", "x...", "x."]
        );
    }
}
