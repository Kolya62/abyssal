// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rows of a label and something to change a value with: the save dialog and
//! the panel of properties are made of them.
//! Rules: `docs/specs/sub-editor/03-properties.md` §2, `05-sub-info-and-load.md` §1. Values are texts as the file has them.

use crate::color::Color;
use crate::rect::{Anchor, Rect};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

/// A number of a field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    /// The least it may be.
    pub least: f32,
    /// The most.
    pub most: f32,
    /// What a button adds or takes.
    pub step: f32,
    /// Digits after the point; 0: a whole number.
    pub digits: u8,
}

impl Range {
    /// Whole numbers.
    #[must_use]
    pub fn whole(least: i32, most: i32) -> Self {
        Self {
            least: least as f32,
            most: most as f32,
            step: 1.0,
            digits: 0,
        }
    }

    fn text(&self, value: f32) -> String {
        let value = value.clamp(self.least, self.most);
        if self.digits == 0 {
            return (value.round() as i64).to_string();
        }
        let text = format!("{value:.*}", usize::from(self.digits));
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if text.is_empty() || text == "-0" {
            "0".to_owned()
        } else {
            text.to_owned()
        }
    }
}

/// How a value is changed.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// A tick box: `True` or `False`.
    Tick,
    /// A text of at most so many characters, in so many lines.
    Text(Option<usize>, u8),
    /// A number with buttons for less and more.
    Number(Range),
    /// Numbers side by side, each with a letter before it; the value has commas between them.
    Numbers(&'static [&'static str], Range),
    /// One of several: values and what is shown of them.
    Choice(Vec<(String, String)>),
    /// Some of several; the value has commas between them.
    Many(Vec<(String, String)>),
    /// It cannot be changed.
    Fixed,
}

/// A row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// What it is called.
    pub label: String,
    /// The tip over it.
    pub tip: String,
    /// How it is changed.
    pub field: Field,
    /// Its value; `None`: several things have different ones.
    pub value: Option<String>,
}

#[derive(Debug)]
struct Built {
    row: Row,
    /// The whole row.
    node: NodeId,
    /// The controls that change it, by the kind of the field.
    parts: Vec<NodeId>,
    /// The buttons of a number.
    steps: Option<[NodeId; 2]>,
    /// Time a button has been held.
    held: f32,
}

/// The list of ticks of a [`Field::Many`] while it is open.
#[derive(Debug)]
struct Popup {
    row: usize,
    frame: NodeId,
    ticks: Vec<NodeId>,
}

/// The rows of a dialog or a panel.
#[derive(Debug)]
pub struct Form {
    rows: Vec<Built>,
    popup: Option<Popup>,
    /// The height of a row.
    height: i32,
}

/// The part of the width that the label has, and that of a row with many numbers.
const LABEL: f32 = 0.55;
const SHORT: f32 = 0.34;

/// The height of a row: its controls with a little air.
#[must_use]
pub fn row_height(ui: &Ui) -> i32 {
    let styles = ["GUITextBoxNoIcon", "GUITickBox", "GUIDropDown"];
    let least = styles
        .iter()
        .filter_map(|s| ui.style_height(s))
        .max()
        .unwrap_or(24);
    least + (4.0 * ui.scale().scale).max(2.0) as i32
}

fn parts_of(value: &str) -> Vec<String> {
    let parts = value.split(',').map(str::trim).filter(|p| !p.is_empty());
    parts.map(str::to_owned).collect()
}

impl Form {
    /// Builds the rows below each other in `parent`, which is a group or the content of a list. `width`: of the rows.
    pub fn new(ui: &mut Ui, parent: NodeId, width: i32, rows: Vec<Row>) -> Self {
        let height = row_height(ui);
        let mut form = Self {
            rows: Vec::new(),
            popup: None,
            height,
        };
        for row in rows {
            let built = form.build(ui, parent, width, row);
            form.rows.push(built);
        }
        ui.recompute();
        form.show_all(ui);
        form
    }

    fn build(&self, ui: &mut Ui, parent: NodeId, width: i32, row: Row) -> Built {
        let lines = match row.field {
            Field::Text(_, lines) => i32::from(lines.max(1)),
            _ => 1,
        };
        let high = self.height * lines;
        let node = ui.frame(Some(parent), Layout::abs(width, high), StyleRef::None);
        ui.set_focusable(node, false);
        // A text of many lines has the whole width, many numbers more than one.
        let label = match &row.field {
            _ if lines > 1 => 0,
            Field::Numbers(names, _) if names.len() > 2 => (width as f32 * SHORT) as i32,
            _ => (width as f32 * LABEL) as i32,
        };
        if label > 0 {
            let at = Layout::abs(label - 4, high).anchor(Anchor::CenterLeft);
            let id = ui.text(
                Some(node),
                at,
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), false, None);
            ui.set_auto_scale(id, true, false);
            ui.set_text(id, &row.label);
            let tip = if row.tip.is_empty() {
                row.label.clone()
            } else {
                format!("{}\n{}", row.label, row.tip)
            };
            ui.set_tooltip(id, Some(tip));
            ui.set_focusable(id, true);
        }
        let (left, wide) = (label, width - label);
        let inner = high - (4.0 * ui.scale().scale).max(2.0) as i32;
        let at = |x: i32, w: i32| {
            Layout::abs(w, inner)
                .anchor(Anchor::CenterLeft)
                .offset(left + x, 0)
        };
        let mut parts = Vec::new();
        let mut steps = None;
        let text = |ui: &mut Ui, at: Layout, align: Alignment| {
            let style = StyleRef::Named("GUITextBoxNoIcon");
            let id = ui.text_box(Some(node), at, "", align, style);
            if let Some((block, _)) = ui.text_box_parts(id) {
                ui.set_text_options(block, Some("SmallFont"), false, None);
                ui.set_text_padding(block, [5.0, 0.0, 5.0, 0.0]);
            }
            id
        };
        match &row.field {
            Field::Tick => {
                parts.push(ui.tick_box(Some(node), at(0, inner), "", StyleRef::Default));
            }
            Field::Text(most, lines) => {
                let id = text(
                    ui,
                    at(0, wide),
                    if *lines > 1 {
                        Alignment::TOP_LEFT
                    } else {
                        Alignment::CENTER_LEFT
                    },
                );
                ui.set_text_box_max_len(id, *most);
                if *lines > 1 {
                    ui.set_text_box_multiline(id);
                }
                parts.push(id);
            }
            Field::Number(_) => {
                let side = inner;
                let minus = ui.button(
                    Some(node),
                    at(0, side),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("GUIMinusButton"),
                );
                ui.set_click_sound(minus, UiSound::Decrease);
                parts.push(text(
                    ui,
                    at(side + 2, wide - 2 * side - 4),
                    Alignment::CENTER,
                ));
                let plus = ui.button(
                    Some(node),
                    at(wide - side, side),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("GUIPlusButton"),
                );
                ui.set_click_sound(plus, UiSound::Increase);
                steps = Some([minus, plus]);
            }
            Field::Numbers(names, _) => {
                let each = wide / names.len().max(1) as i32;
                let sign = (18.0 * ui.scale().scale).max(13.0) as i32;
                for (i, name) in names.iter().enumerate() {
                    let x = i as i32 * each;
                    let id = ui.text(
                        Some(node),
                        at(x, sign),
                        name,
                        Alignment::CENTER,
                        StyleRef::Default,
                    );
                    ui.set_text_options(id, Some("SmallFont"), false, None);
                    ui.set_text_padding(id, [0.0; 4]);
                    let last = if i + 1 == names.len() { 0 } else { 4 };
                    parts.push(text(
                        ui,
                        at(x + sign, each - sign - last),
                        Alignment::CENTER,
                    ));
                }
            }
            Field::Choice(all) => {
                let shown: Vec<String> = all.iter().map(|(_, s)| s.clone()).collect();
                let id = ui.drop_down(Some(node), at(0, wide), &shown, None, StyleRef::Default);
                ui.set_drop_down_list_size(id, 1.0, all.len());
                if let Some((button, _)) = ui.drop_down_parts(id) {
                    ui.set_text_options(button, Some("SmallFont"), false, None);
                }
                parts.push(id);
            }
            Field::Many(_) => {
                let style = StyleRef::Named("GUIDropDown");
                let id = ui.button(Some(node), at(0, wide), "", Alignment::CENTER_LEFT, style);
                ui.set_text_options(id, Some("SmallFont"), false, None);
                parts.push(id);
            }
            Field::Fixed => {
                let id = ui.text(
                    Some(node),
                    at(0, wide),
                    "",
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some("SmallFont"), false, None);
                parts.push(id);
            }
        }
        for id in &parts {
            let tip = (!row.tip.is_empty()).then(|| row.tip.clone());
            ui.set_tooltip(*id, tip);
        }
        Built {
            row,
            node,
            parts,
            steps,
            held: 0.0,
        }
    }

    fn show_all(&self, ui: &mut Ui) {
        for i in 0..self.rows.len() {
            self.show(ui, i);
        }
    }

    /// Puts a row's value into its controls.
    fn show(&self, ui: &mut Ui, i: usize) {
        let built = &self.rows[i];
        let value = built.row.value.as_deref();
        let part = built.parts.first().copied();
        let Some(part) = part else { return };
        match &built.row.field {
            Field::Tick => ui.set_ticked(
                part,
                value.is_some_and(|v| v.trim().eq_ignore_ascii_case("true")),
            ),
            Field::Text(..) => ui.set_text_box_text(part, value.unwrap_or_default()),
            Field::Number(range) => {
                let number = value.and_then(|v| v.trim().parse::<f32>().ok());
                ui.set_text_box_text(part, &number.map_or_else(String::new, |n| range.text(n)));
            }
            Field::Numbers(_, range) => {
                let numbers = value.map(|v| {
                    v.split(',')
                        .map(|p| p.trim().parse::<f32>().ok())
                        .collect::<Vec<_>>()
                });
                for (k, id) in built.parts.iter().enumerate() {
                    let number = numbers.as_ref().and_then(|n| n.get(k).copied().flatten());
                    ui.set_text_box_text(*id, &number.map_or_else(String::new, |n| range.text(n)));
                }
            }
            Field::Choice(all) => {
                let place = all
                    .iter()
                    .position(|(v, _)| value.is_some_and(|w| v.eq_ignore_ascii_case(w.trim())));
                if let Some(place) = place {
                    ui.select_drop_down(part, place);
                }
            }
            Field::Many(all) => {
                let on = parts_of(value.unwrap_or_default());
                let shown = { on.iter() }.map(|v| {
                    let known = all.iter().find(|(k, _)| k.eq_ignore_ascii_case(v));
                    known.map_or(v.as_str(), |(_, s)| s.as_str())
                });
                let shown: Vec<&str> = shown.collect();
                ui.set_text_truncated(part, &shown.join(", "));
            }
            Field::Fixed => ui.set_text_truncated(part, value.unwrap_or_default()),
        }
    }

    /// Gives a row another value from outside.
    pub fn set_value(&mut self, ui: &mut Ui, row: usize, value: Option<String>) {
        if let Some(built) = self.rows.get_mut(row)
            && built.row.value != value
        {
            built.row.value = value;
            self.show(ui, row);
        }
    }

    /// The value of a row.
    #[must_use]
    pub fn value(&self, row: usize) -> Option<&str> {
        self.rows.get(row)?.row.value.as_deref()
    }

    /// Whether someone types into one of the rows.
    #[must_use]
    pub fn typing(&self, ui: &Ui) -> bool {
        let focus = ui.keyboard_focus();
        focus.is_some_and(|f| self.rows.iter().any(|r| r.parts.contains(&f)))
    }

    fn read(&self, ui: &Ui, i: usize) -> Option<String> {
        let built = &self.rows[i];
        let number = |id: &NodeId| {
            ui.text_box_text(*id)
                .trim()
                .replace(',', ".")
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
        };
        match &built.row.field {
            Field::Text(..) => Some(ui.text_box_text(built.parts[0])),
            Field::Number(range) => Some(range.text(number(&built.parts[0])?)),
            Field::Numbers(_, range) => {
                let all: Option<Vec<String>> = built
                    .parts
                    .iter()
                    .map(|p| Some(range.text(number(p)?)))
                    .collect();
                Some(all?.join(","))
            }
            _ => None,
        }
    }

    /// One frame: the rows that have another value now, and the values.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> Vec<(usize, String)> {
        let mut out: Vec<(usize, String)> = Vec::new();
        for event in events {
            match *event {
                UiEvent::Toggled(id, on) => {
                    let text = if on { "True" } else { "False" };
                    let place =
                        |r: &Built| matches!(r.row.field, Field::Tick) && r.parts.contains(&id);
                    if let Some(i) = self.rows.iter().position(place) {
                        out.push((i, text.to_owned()));
                    } else if let Some((i, value)) = self.ticked(ui, id) {
                        out.push((i, value));
                    }
                }
                UiEvent::Submitted(id) => {
                    if self.rows.iter().any(|r| r.parts.contains(&id))
                        && ui.keyboard_focus() == Some(id)
                    {
                        // Losing the focus is what counts.
                        ui.release_focus();
                    }
                }
                UiEvent::Chosen(id, place) => {
                    let row = self.rows.iter().position(|r| r.parts.first() == Some(&id));
                    if let Some(i) = row
                        && let Field::Choice(all) = &self.rows[i].row.field
                        && let Some((value, _)) = all.get(place)
                    {
                        out.push((i, value.clone()));
                    }
                }
                UiEvent::Clicked(id) => {
                    let row = self.rows.iter().position(|r| r.parts.first() == Some(&id));
                    if let Some(i) = row
                        && matches!(self.rows[i].row.field, Field::Many(_))
                    {
                        let open = self.popup.as_ref().is_some_and(|p| p.row == i);
                        self.close(ui);
                        if !open {
                            self.open(ui, i);
                        }
                    }
                    if let Some((i, way)) = self.step_of(id) {
                        out.extend(self.step(i, way));
                    }
                }
                UiEvent::FocusLost(id) => {
                    if let Some(i) = self.rows.iter().position(|r| r.parts.contains(&id)) {
                        match self.read(ui, i) {
                            Some(value) => out.push((i, value)),
                            // Not a number: what was there comes back.
                            None => self.show(ui, i),
                        }
                    }
                }
                UiEvent::MouseClicked { on, .. } => {
                    let within = |p: &Popup| {
                        on.is_some_and(|on| {
                            is_within(ui, on, p.frame) || is_within(ui, on, self.rows[p.row].node)
                        })
                    };
                    if self.popup.as_ref().is_some_and(|p| !within(p)) {
                        self.close(ui);
                    }
                }
                _ => {}
            }
        }
        // A held button goes on.
        for i in 0..self.rows.len() {
            let Some(steps) = self.rows[i].steps else {
                continue;
            };
            let held = steps
                .iter()
                .position(|b| ui.is_pressed(*b) && ui.primary_held());
            let Some(way) = held else {
                self.rows[i].held = 0.0;
                continue;
            };
            self.rows[i].held += dt;
            if self.rows[i].held > 0.5 {
                self.rows[i].held -= 0.05;
                out.extend(self.step(i, if way == 0 { -1.0 } else { 1.0 }));
            }
        }
        out.retain(|(i, value)| self.rows[*i].row.value.as_ref() != Some(value));
        for (i, value) in &out {
            self.rows[*i].row.value = Some(value.clone());
            self.show(ui, *i);
        }
        out
    }

    fn step_of(&self, id: NodeId) -> Option<(usize, f32)> {
        self.rows.iter().enumerate().find_map(|(i, r)| {
            let way = r.steps?.iter().position(|b| *b == id)?;
            Some((i, if way == 0 { -1.0 } else { 1.0 }))
        })
    }

    fn step(&self, i: usize, way: f32) -> Option<(usize, String)> {
        let Field::Number(range) = &self.rows[i].row.field else {
            return None;
        };
        let now = self.rows[i]
            .row
            .value
            .as_deref()
            .and_then(|v| v.trim().parse::<f32>().ok());
        Some((
            i,
            range.text(now.unwrap_or(range.least.max(0.0)) + way * range.step),
        ))
    }

    /// Opens the ticks of a row, below it or above.
    fn open(&mut self, ui: &mut Ui, i: usize) {
        let Field::Many(all) = self.rows[i].row.field.clone() else {
            return;
        };
        let place: Rect = ui.rect(self.rows[i].parts[0]);
        let screen = ui.screen().1 as i32;
        let canvas = ui.canvas();
        let high = (self.height * (all.len() as i32).clamp(1, 10)) + 12;
        let below = place.y + place.h + high <= screen;
        let y = if below {
            place.y + place.h
        } else {
            (place.y - high).max(0)
        };
        let at = Layout::abs(place.w, high.min(screen)).offset(place.x, y);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
        let at = Layout::abs(place.w - 8, high.min(screen) - 8).anchor(Anchor::Center);
        let list = ui.list_box(Some(frame), at, StyleRef::Default);
        ui.recompute();
        let content = ui.list_content(list);
        let width = ui.rect(content).w;
        let on = parts_of(self.rows[i].row.value.as_deref().unwrap_or_default());
        let ticks = { all.iter() }
            .map(|(value, shown)| {
                let at = Layout::abs(width, self.height);
                let id = ui.tick_box(Some(content), at, shown, StyleRef::Default);
                if let Some(label) = ui.tick_box_label(id) {
                    ui.set_text_options(label, Some("SmallFont"), false, None);
                    ui.set_auto_scale(label, true, false);
                }
                ui.set_ticked(id, on.iter().any(|o| o.eq_ignore_ascii_case(value)));
                id
            })
            .collect();
        self.popup = Some(Popup {
            row: i,
            frame,
            ticks,
        });
    }

    /// Closes the ticks.
    pub fn close(&mut self, ui: &mut Ui) {
        if let Some(popup) = self.popup.take() {
            ui.remove(popup.frame);
        }
    }

    /// Whether the ticks of a row are open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }

    /// The value of the row whose ticks have changed.
    fn ticked(&self, ui: &Ui, id: NodeId) -> Option<(usize, String)> {
        let popup = self.popup.as_ref().filter(|p| p.ticks.contains(&id))?;
        let Field::Many(all) = &self.rows[popup.row].row.field else {
            return None;
        };
        let on = popup.ticks.iter().zip(all).filter(|(t, _)| ui.ticked(**t));
        let on: Vec<&str> = on.map(|(_, (value, _))| value.as_str()).collect();
        Some((popup.row, on.join(",")))
    }

    /// Marks a row that something is wrong with.
    pub fn flash(&self, ui: &mut Ui, row: usize, color: Color) {
        if let Some(part) = self.rows.get(row).and_then(|r| r.parts.first()) {
            ui.flash(*part, Some(color));
        }
    }

    /// Shows a row or not.
    pub fn set_visible(&self, ui: &mut Ui, row: usize, visible: bool) {
        if let Some(built) = self.rows.get(row) {
            ui.set_visible(built.node, visible);
        }
    }
}

/// A box for a text of many lines, which scrolls in its frame.
#[derive(Debug, Clone, Copy)]
pub struct TextArea {
    frame: NodeId,
    /// The box itself.
    pub field: NodeId,
}

impl TextArea {
    /// Builds it. `most`: the longest text.
    pub fn new(ui: &mut Ui, parent: NodeId, layout: Layout, text: &str, most: usize) -> Self {
        let frame = ui.list_box(Some(parent), layout, StyleRef::Default);
        ui.set_list_selectable(frame, false);
        ui.set_list_scroll_always(frame, true);
        ui.recompute();
        let content = ui.list_content(frame);
        let room = ui.rect(content);
        let at = Layout::abs(room.w, room.h);
        // The other styles of boxes are one line high, whatever the layout says.
        let style = StyleRef::Named("GUITextBoxNoBorder");
        let field = ui.text_box(Some(content), at, "", Alignment::TOP_LEFT, style);
        ui.set_fixed_size(field, true);
        ui.set_text_box_multiline(field);
        ui.set_text_box_max_len(field, Some(most));
        if let Some((block, _)) = ui.text_box_parts(field) {
            ui.set_text_options(block, Some("SmallFont"), true, None);
        }
        ui.set_text_box_text(field, text);
        let area = Self { frame, field };
        area.grow(ui);
        area
    }

    /// Makes the box as high as its text; to be called when the text has changed.
    pub fn grow(&self, ui: &mut Ui) {
        let now = ui.rect(self.field);
        let room = ui
            .rect(ui.list_content(self.frame))
            .h
            .min(ui.rect(self.frame).h);
        let wanted = (ui.text_box_height(self.field) + 10).max(room);
        if now.h != wanted {
            ui.set_abs_size(self.field, [now.w, wanted]);
            ui.recompute();
        }
    }
}

fn is_within(ui: &Ui, node: NodeId, of: NodeId) -> bool {
    let mut at = Some(node);
    while let Some(id) = at {
        if id == of {
            return true;
        }
        at = ui.node_parent(id);
    }
    false
}
