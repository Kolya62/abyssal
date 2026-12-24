// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list of places that a shortcut leads to (Home & Harbor).
//!
//! Rules: `docs/specs/home-harbor/03-ownership.md` §3.

use crate::color::Color;
use crate::hud::character::paint;
use crate::rect::{Anchor, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

use super::Custom;
use super::model::WayRow;

/// What the player did with the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Deed {
    /// A place is chosen: it comes into view.
    Chosen(usize),
    /// The party goes there.
    Taken(usize),
    /// The list is closed.
    Closed,
}

/// The open list.
#[derive(Debug, Clone)]
pub(super) struct Shortcuts {
    pub frame: NodeId,
    /// The row of each place.
    rows: Vec<(usize, NodeId)>,
    /// The list and the button that begins; `None`: only a text.
    parts: Option<(NodeId, NodeId)>,
    leave: NodeId,
    pub chosen: Option<usize>,
    /// Parts that are drawn by hand.
    pub custom: Vec<(NodeId, Custom)>,
    /// Texts and what they must stay in, for layout checks.
    pub texts: Vec<(NodeId, NodeId)>,
}

/// A place from the parent's top left corner.
fn at(x: i32, y: i32, w: i32, h: i32) -> Layout {
    Layout::abs(w.max(1), h.max(1)).offset(x, y)
}

impl Shortcuts {
    /// Fills `frame`, which must have its size already. `here`: the name of
    /// the current location.
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        here: &str,
        ways: &[WayRow],
        t: &dyn MenuTexts,
    ) -> Self {
        let g = ui.scale().scale;
        let size = ui.rect(frame);
        let edge = scale_i(18, g);
        let gap = scale_i(8, g);
        let wide = size.w - 2 * edge;
        let mut texts = Vec::new();
        let title_h = scale_i(44, g);
        let place = at(edge, edge, wide, title_h);
        let title = ui.text(
            Some(frame),
            place,
            here,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.set_auto_scale(title, true, true);
        texts.push((title, frame));
        let mut y = edge + title_h + gap;
        let button_h = ui.style_height("GUIButton").unwrap_or(30);
        let lowest = size.h - edge - button_h;

        let key = if ways.is_empty() {
            "locationshortcut.firstdiscovered"
        } else {
            "locationshortcut.listheading"
        };
        let place = at(edge, y, wide, 10);
        let about = ui.text(
            Some(frame),
            place,
            &t.game(key).replace("\\n", "\n"),
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(about, Some("Font"), true, None);
        ui.set_text_padding(about, [0.0; 4]);
        let h = ui.fit_text_height(about);
        ui.set_abs_size(about, [wide, h]);
        texts.push((about, frame));
        y += h + gap;
        let button = |ui: &mut Ui, y: i32, key: &str| {
            let label = t.game(key);
            let place = at(edge, y, wide, button_h);
            let align = Alignment::CENTER;
            let id = ui.button(Some(frame), place, &label, align, StyleRef::Default);
            ui.set_auto_scale(id, true, false);
            id
        };
        if ways.is_empty() {
            return Self {
                frame,
                rows: Vec::new(),
                parts: None,
                leave: button(ui, lowest, "ok"),
                chosen: None,
                custom: Vec::new(),
                texts,
            };
        }
        let go = button(ui, lowest, "locationshortcuts.takeshortcut");
        ui.set_enabled(go, false);
        let leave = button(ui, lowest - button_h - gap, "cancel");
        let low = lowest - button_h - 2 * gap;
        let place = at(edge, y, wide, low - y);
        let list = ui.list_box(Some(frame), place, StyleRef::Default);
        ui.set_list_spacing(list, scale_i(5, g));
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let content = ui.list_content(list);
        let w = ui.rect(content).w;
        let row_h = scale_i(32, g);
        let grey = Color::rgba(211, 211, 211, 255);
        let mut rows = Vec::new();
        let mut custom = Vec::new();
        let mut own = false;
        for r in ways {
            // The player's own places come first, above a line.
            if own && r.color.is_none() {
                let line = StyleRef::Named("HorizontalLine");
                let line = ui.frame(Some(content), Layout::abs(w * 4 / 5, 2), line);
                ui.set_focusable(line, false);
            }
            own = r.color.is_some();
            let style = StyleRef::Named("ListBoxElement");
            let row = ui.frame(Some(content), Layout::abs(w, row_h), style);
            let pad = scale_i(4, g);
            let side = row_h - 2 * pad;
            if let Some((icon, color)) = &r.icon {
                let spot = ui.custom(Some(row), at(pad, pad, side, side));
                ui.set_tooltip(spot, Some(r.kind.clone()));
                custom.push((spot, Custom::Icon(icon.clone(), *color)));
            }
            let far = format!("({})", r.distance);
            let far_w = paint::measure(ui, "Font", &far)[0].ceil() as i32 + 2;
            let far_w = far_w.min(w / 3);
            let place = at(w - pad - far_w, 0, far_w, row_h);
            let align = Alignment::CENTER_RIGHT;
            let far = ui.text(Some(row), place, &far, align, StyleRef::Default);
            ui.set_text_padding(far, [0.0; 4]);
            ui.set_auto_scale(far, true, false);
            ui.set_text_color(far, grey);
            let left = 2 * pad + side;
            let place = at(left, 0, w - left - far_w - 2 * pad, row_h);
            let align = Alignment::CENTER_LEFT;
            let name = ui.text(Some(row), place, &r.name, align, StyleRef::Default);
            ui.set_text_padding(name, [0.0; 4]);
            ui.set_auto_scale(name, true, false);
            if let Some(c) = r.color {
                ui.set_text_color(name, c);
            }
            for id in [name, far] {
                ui.set_focusable(id, false);
                texts.push((id, row));
            }
            rows.push((r.to, row));
        }
        Self {
            frame,
            rows,
            parts: Some((list, go)),
            leave,
            chosen: None,
            custom,
            texts,
        }
    }

    /// Chooses a place in the list.
    pub fn choose(&mut self, ui: &mut Ui, to: usize) {
        let Some((list, go)) = self.parts else { return };
        let content = ui.list_content(list);
        let Some(row) = self.rows.iter().find(|r| r.0 == to).map(|r| r.1) else {
            return;
        };
        let at = ui.children(content).iter().position(|c| *c == row);
        if let Some(k) = at {
            ui.select_list_item(list, k);
        }
        self.chosen = Some(to);
        ui.set_enabled(go, true);
    }

    /// The place under the mouse, else the chosen one.
    pub fn looked_at(&self, ui: &Ui) -> Option<usize> {
        let on = |r: &&(usize, NodeId)| ui.mouse_is_on(r.1);
        self.rows.iter().find(on).map(|r| r.0).or(self.chosen)
    }

    /// What the player did.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent]) -> Option<Deed> {
        for e in events {
            match e {
                UiEvent::Clicked(id) if *id == self.leave => return Some(Deed::Closed),
                UiEvent::Clicked(id) if self.parts.is_some_and(|p| p.1 == *id) => {
                    return self.chosen.map(Deed::Taken);
                }
                UiEvent::SelectionChanged(id) if self.parts.is_some_and(|p| p.0 == *id) => {
                    let now = ui.list_selection(*id);
                    let picked = |r: &&(usize, NodeId)| now.contains(&r.1);
                    let to = self.rows.iter().find(picked).map(|r| r.0);
                    if let Some(to) = to.filter(|to| self.chosen != Some(*to)) {
                        self.choose(ui, to);
                        return Some(Deed::Chosen(to));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The panel's anchor in the map's container.
    pub fn layout() -> Layout {
        Layout::rel(0.25, 0.55)
            .anchor(Anchor::CenterRight)
            .rel_offset(0.02, 0.02)
    }

    /// The row of a place and the buttons to go and to leave (tests).
    pub fn places(&self, to: usize) -> [Option<NodeId>; 3] {
        let row = self.rows.iter().find(|r| r.0 == to).map(|r| r.1);
        [row, self.parts.map(|p| p.1), Some(self.leave)]
    }
}
