// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Texts stacked in a column of fixed width whose height follows from them.

use crate::color::Color;
use crate::hud::character::paint;
use crate::rect::scale_i;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// A column being filled from the top.
pub(super) struct Column<'a> {
    pub ui: &'a mut Ui,
    pub frame: NodeId,
    /// Where the next part starts.
    pub y: i32,
    pub width: i32,
    /// Every text so far.
    pub texts: Vec<NodeId>,
}

impl<'a> Column<'a> {
    pub fn new(ui: &'a mut Ui, frame: NodeId, width: i32) -> Self {
        Self {
            ui,
            frame,
            y: 0,
            width,
            texts: Vec::new(),
        }
    }

    /// Leaves room (pixels before the GUI scale).
    pub fn space(&mut self, px: i32) {
        self.y += scale_i(px, self.ui.scale().scale);
    }

    /// A wrapped rich text with room at its left and right.
    pub fn padded(
        &mut self,
        s: &str,
        font: &'static str,
        color: Option<Color>,
        [left, right]: [i32; 2],
        min_height: i32,
    ) -> NodeId {
        let id = self.ui.text(
            Some(self.frame),
            Layout::abs(self.width, 0).offset(0, self.y),
            s,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        self.ui
            .set_text_padding(id, [left as f32, 0.0, right as f32, 0.0]);
        self.ui.set_text_options(id, Some(font), true, None);
        if let Some(c) = color {
            self.ui.set_text_color(id, c);
        }
        self.ui.set_focusable(id, false);
        let h = self.ui.fit_text_height(id).max(min_height);
        self.ui.set_abs_size(id, [self.width, h]);
        // The column's own height is known only at the end.
        self.ui.set_fixed_size(id, true);
        self.y += h;
        self.texts.push(id);
        id
    }

    /// A wrapped rich text.
    pub fn text(&mut self, s: &str, font: &'static str, color: Option<Color>) -> NodeId {
        self.padded(s, font, color, [0; 2], 0)
    }

    /// A small text beside a square icon, which `icon` adds to the text.
    pub fn row(&mut self, s: &str, icon: impl FnOnce(&mut Ui, NodeId, i32)) {
        let size = (paint::measure(self.ui, "SmallFont", "T")[1] * 1.5) as i32;
        let right = self.width - scale_i(self.width, 0.9);
        let id = self.padded(s, "SmallFont", None, [size + 5, right], size);
        icon(self.ui, id, size);
    }
}
