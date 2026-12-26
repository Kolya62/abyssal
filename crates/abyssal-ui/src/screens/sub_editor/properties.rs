// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The panel at the right with the properties of what is selected.
//! Rules: `docs/specs/sub-editor/03-properties.md` §3, §4.2, §4.3.

use super::form::{Form, Row, row_height};
use crate::color::Color;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// A part of the panel, from top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// The name of the thing, or of a component; the first is larger.
    Title(String),
    /// The name of a part that can be taken away, with a button for it.
    Part(String),
    /// A title of some properties.
    Heading(String),
    /// A hint.
    Note(String),
    /// Properties.
    Rows(Vec<Row>),
    /// Buttons side by side: label, tip, whether it does something now.
    Buttons(Vec<(String, String, bool)>),
}

/// What the player did in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A row of a [`Piece::Rows`] has another value: the number of the piece among those, the row, the value.
    Value(usize, usize, String),
    /// A button was pressed.
    Button(usize),
}

/// Where the panel stands: at the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its width.
    pub width: i32,
    /// Where it begins.
    pub top: i32,
    /// Where it ends at the latest.
    pub bottom: i32,
    /// It has a frame, or it is a dark column down to its end.
    pub framed: bool,
}

/// The panel.
#[derive(Debug)]
pub struct PropertyPanel {
    frame: NodeId,
    list: NodeId,
    forms: Vec<Form>,
    buttons: Vec<NodeId>,
    pieces: Vec<Piece>,
}

/// The same pieces, whatever the values in them.
fn same_shape(a: &[Piece], b: &[Piece]) -> bool {
    let rows = |a: &[Row], b: &[Row]| {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, b)| a.label == b.label && a.field == b.field)
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Piece::Rows(a), Piece::Rows(b)) => rows(a, b),
            _ => a == b,
        })
}

impl PropertyPanel {
    /// Builds it. `top`: where the bar ends; `bottom`: what the entity menu leaves.
    pub fn new(ui: &mut Ui, pieces: Vec<Piece>, top: i32, bottom: i32) -> Self {
        let place = Place {
            width: ((ui.screen().0 as f32 * 0.3) as i32).max(400),
            top,
            bottom,
            framed: true,
        };
        Self::at(ui, pieces, place)
    }

    /// Builds it at a place.
    pub fn at(ui: &mut Ui, pieces: Vec<Piece>, place: Place) -> Self {
        let Place {
            width, top, bottom, ..
        } = place;
        let s = ui.scale().scale;
        let canvas = ui.canvas();
        let line = ui
            .style_height("GUIButtonSmall")
            .unwrap_or(20)
            .max((24.0 * s).max(22.0) as i32);
        // All heights are known before anything is built: what is in a list keeps its share of the list's size.
        let mut first = true;
        let heights: Vec<i32> = { pieces.iter() }
            .map(|piece| match piece {
                Piece::Title(_) if std::mem::take(&mut first) => line * 2,
                Piece::Title(_) | Piece::Part(_) => line * 3 / 2,
                Piece::Heading(_) | Piece::Note(_) => line,
                Piece::Rows(rows) => rows.len() as i32 * row_height(ui),
                Piece::Buttons(_) => line * 3 / 2,
            })
            .collect();
        let pad = (28.0 * s).max(20.0) as i32;
        let most = (bottom - top - if place.framed { 6 } else { 0 }).max(120);
        let fits = if place.framed {
            (heights.iter().sum::<i32>() + pad + 8).clamp(60, most)
        } else {
            most
        };
        let at = Layout::abs(width, fits)
            .anchor(Anchor::TopRight)
            .offset(0, top);
        let style = if place.framed {
            StyleRef::Named("GUIFrame")
        } else {
            StyleRef::None
        };
        let frame = ui.frame(Some(canvas), at, style);
        if !place.framed {
            ui.set_color(frame, Color::rgba(20, 20, 20, 255));
        }
        let inner = (width as f32 * 0.95) as i32;
        let at = Layout::abs(inner, fits - pad).anchor(Anchor::Center);
        let list = ui.list_box(Some(frame), at, StyleRef::None);
        ui.set_list_selectable(list, false);
        // Its place is kept from the beginning, or the rows would be too wide once it comes.
        ui.set_list_scroll_always(list, heights.iter().sum::<i32>() > fits - pad);
        ui.recompute();
        let content = ui.list_content(list);
        let wide = ui.rect(content).w;
        let (mut forms, mut buttons) = (Vec::new(), Vec::new());
        let mut first = true;
        for (piece, &high) in pieces.iter().zip(&heights) {
            let words = match piece {
                Piece::Title(t) if std::mem::take(&mut first) => {
                    Some((t, "LargeFont", Color::WHITE))
                }
                Piece::Title(t) | Piece::Part(t) => Some((t, "SubHeadingFont", Color::WHITE)),
                Piece::Heading(t) => Some((t, "SubHeadingFont", Color::rgba(228, 217, 167, 255))),
                Piece::Note(t) => Some((t, "SmallFont", Color::rgba(255, 165, 0, 255))),
                _ => None,
            };
            if let Some((text, font, color)) = words {
                let part = matches!(piece, Piece::Part(_));
                let (parent, room) = if part {
                    // The button at the right end of the row.
                    let row = ui.frame(Some(content), Layout::abs(wide, high), StyleRef::None);
                    let side = line * 5 / 6;
                    let at = Layout::abs(side, side)
                        .anchor(Anchor::CenterRight)
                        .offset(4, 0);
                    let style = StyleRef::Named("GUICancelButton");
                    let id = ui.button(Some(row), at, "", Alignment::CENTER, style);
                    ui.set_normal_button_color(id, Color::rgba(245, 105, 105, 255));
                    buttons.push(id);
                    (row, wide - side - 8)
                } else {
                    (content, wide)
                };
                let id = ui.text(
                    Some(parent),
                    Layout::abs(room, high),
                    text,
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some(font), false, None);
                ui.set_text_color(id, color);
                ui.set_auto_scale(id, true, false);
                continue;
            }
            match piece {
                Piece::Rows(rows) => {
                    let form = Form::new(ui, content, wide, rows.clone());
                    forms.push(form);
                }
                Piece::Buttons(all) => {
                    let row = ui.frame(Some(content), Layout::abs(wide, high), StyleRef::None);
                    // Long words get more room than short ones.
                    let weight = |label: &str| label.chars().count() as i32 + 4;
                    let total: i32 = all.iter().map(|(l, ..)| weight(l)).sum();
                    let mut x = 0;
                    for (label, tip, on) in all {
                        let each = wide * weight(label) / total.max(1);
                        let at = Layout::abs(each - 6, line)
                            .anchor(Anchor::CenterLeft)
                            .offset(x + 3, 0);
                        x += each;
                        let id = ui.button(
                            Some(row),
                            at,
                            label,
                            Alignment::CENTER,
                            StyleRef::Named("GUIButtonSmall"),
                        );
                        ui.set_text_padding_of_label(id, [4.0, 0.0, 4.0, 0.0]);
                        ui.set_auto_scale(id, true, false);
                        ui.set_tooltip(id, Some(tip.clone()).filter(|t| !t.is_empty()));
                        ui.set_enabled(id, *on);
                        buttons.push(id);
                    }
                }
                _ => {}
            }
        }
        Self {
            frame,
            list,
            forms,
            buttons,
            pieces,
        }
    }

    /// Whether it shows these pieces; other values are put into the rows that nobody edits.
    pub fn refresh(&mut self, ui: &mut Ui, pieces: &[Piece]) -> bool {
        if !same_shape(&self.pieces, pieces) {
            return false;
        }
        if self.pieces == pieces {
            return true;
        }
        let rows = pieces.iter().filter_map(|p| match p {
            Piece::Rows(rows) => Some(rows),
            _ => None,
        });
        for (form, rows) in self.forms.iter_mut().zip(rows) {
            if form.typing(ui) {
                continue;
            }
            for (i, row) in rows.iter().enumerate() {
                form.set_value(ui, i, row.value.clone());
            }
        }
        self.pieces = pieces.to_vec();
        true
    }

    /// Whether someone types into it.
    #[must_use]
    pub fn typing(&self, ui: &Ui) -> bool {
        self.forms.iter().any(|f| f.typing(ui) || f.is_open())
    }

    /// How far its list is scrolled.
    #[must_use]
    pub fn scroll(&self, ui: &Ui) -> f32 {
        ui.list_scroll(self.list).0
    }

    /// Scrolls its list.
    pub fn set_scroll(&mut self, ui: &mut Ui, value: f32) {
        ui.set_list_scroll(self.list, value);
    }

    /// The panel itself.
    #[must_use]
    pub fn frame(&self) -> NodeId {
        self.frame
    }

    /// One frame.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> Vec<Change> {
        let mut out = Vec::new();
        for (i, form) in self.forms.iter_mut().enumerate() {
            let changed = form.update(ui, events, dt).into_iter();
            out.extend(changed.map(|(row, value)| Change::Value(i, row, value)));
        }
        for event in events {
            if let UiEvent::Clicked(id) = event {
                let button = self.buttons.iter().position(|b| b == id);
                out.extend(button.map(Change::Button));
            }
        }
        out
    }

    /// Takes it off the screen.
    pub fn close(mut self, ui: &mut Ui) {
        for form in &mut self.forms {
            form.close(ui);
        }
        ui.remove(self.frame);
    }
}
