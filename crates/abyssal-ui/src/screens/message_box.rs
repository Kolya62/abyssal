// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Message boxes: a dimmed screen, an inner frame with a header, a body and
//! a column of buttons. Rules: `docs/specs/gui-layout.md` §10.10.

use crate::rect::{Anchor, scale_i};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// A message box of the `Default` type.
#[derive(Debug, Clone)]
pub struct MessageBox {
    canvas: NodeId,
    inner: NodeId,
    /// Header and body.
    texts: Vec<NodeId>,
    buttons: Vec<NodeId>,
}

impl MessageBox {
    /// Builds a box on top of everything built so far. `min_size` is the
    /// minimum inner frame size (`None` = only the computed one).
    pub fn build(
        ui: &mut Ui,
        header: &str,
        body: &str,
        buttons: &[String],
        min_size: Option<[i32; 2]>,
    ) -> Self {
        let canvas = ui.canvas();
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let style = if ui
            .resources()
            .styles
            .style("GUIMessageBox.Default")
            .is_some()
        {
            "GUIMessageBox.Default"
        } else {
            "GUIMessageBox"
        };
        let dim = ui.frame(
            Some(canvas),
            Layout::rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named(style),
        );
        ui.set_own_page(dim);
        let width = 400.max(scale_i(400, ui.screen().0 as f32 / 1920.0));
        let width = min_size.map_or(width, |m| width.max(m[0]));
        let inner_style = ui
            .resources()
            .styles
            .style(style)
            .and_then(|s| s.child("GUIFrame"))
            .map(|s| s.name.clone());
        let inner = ui.frame(
            Some(dim),
            Layout::abs(width, 300).anchor(Anchor::Center),
            inner_style
                .as_deref()
                .map_or(StyleRef::Default, StyleRef::Named),
        );
        let content = ui.group(
            Some(inner),
            Layout::rel(0.9, 0.85).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(content, 5, 0.0, false);
        let head = ui.text(
            Some(content),
            Layout::rel(1.0, 0.0),
            header,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(head, Some("SubHeadingFont"), true, None);
        let header_h = ui.fit_text_height(head);
        // The frame gets its height below; the header keeps its own.
        ui.set_fixed_size(head, true);
        let mut texts = vec![head];
        let body_h = if body.is_empty() {
            0
        } else {
            let text = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                body,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(text, None, true, None);
            let h = ui.fit_text_height(text);
            ui.set_fixed_size(text, true);
            texts.push(text);
            h
        };
        let button_h = ui.style_height("GUIButton").unwrap_or(35);
        let count = buttons.len().max(1) as i32;
        let column_h = (button_h + 5) * count;
        let column = ui.group(
            Some(inner),
            Layout::abs(scale_i(width, 0.9), column_h)
                .anchor(Anchor::BottomCenter)
                .offset(0, scale_i(300, 0.075)),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, 5, 0.0, false);
        let ids = buttons
            .iter()
            .map(|label| {
                ui.button(
                    Some(column),
                    Layout::rel(0.6, 1.0 / count as f32).limits([0, 0], [i32::MAX, button_h]),
                    label,
                    Alignment::CENTER,
                    StyleRef::Default,
                )
            })
            .collect::<Vec<_>>();
        // Height (`gui-layout.md` §10.10): content h, frame max(h / 0.85,
        // h + 50 × y scale).
        let h = header_h + 5 + body_h + 5 + column_h + 20;
        let h = min_size.map_or(h, |m| h.max(m[1]));
        let frame_h = ((h as f32 / 0.85) as i32).max(h + scale_i(50, ui.scale().y_scale));
        ui.set_abs_size(inner, [width, frame_h]);
        // The button column sits at the bottom of the content area.
        let bottom_pad = (frame_h - scale_i(frame_h, 0.85)) / 2;
        ui.set_offset(column, [0, bottom_pad]);
        // Its height does not follow the box's.
        ui.set_abs_size(column, [scale_i(width, 0.9), column_h]);
        ui.set_fixed_size(column, true);
        // Wide labels make every button 95 % wide (§10.10).
        if ids.iter().any(|b| ui.text_width(*b) > ui.rect(*b).w as f32) {
            for b in &ids {
                let rect = ui.rect(column);
                ui.set_abs_size(*b, [scale_i(rect.w, 0.95), button_h]);
            }
        }
        Self {
            canvas,
            inner,
            texts,
            buttons: ids,
        }
    }

    /// The frame of the box, for components of the caller's own.
    pub(crate) fn inner(&self) -> NodeId {
        self.inner
    }

    /// Parts that stick out of the box, its texts out of their places, or
    /// the box out of the screen (`AGENTS.md` §5): the layout tests expect
    /// none.
    pub fn layout_problems(&self, ui: &Ui) -> Vec<String> {
        let mut out = Vec::new();
        let (r, screen) = (ui.rect(self.inner), ui.screen());
        if r.x < 0 || r.y < 0 || r.right() > screen.0 as i32 || r.bottom() > screen.1 as i32 {
            out.push(format!("the box {r:?} on a screen of {screen:?}"));
        }
        let mut above = r.y;
        for &id in self.texts.iter().chain(&self.buttons) {
            let (at, w) = (ui.rect(id), ui.text_width(id));
            if w > at.w as f32 + 1.0 {
                out.push(format!("{w} px of text in {at:?}"));
            }
            if at.x < r.x || at.right() > r.right() || at.y < above || at.bottom() > r.bottom() {
                out.push(format!("{at:?} outside {r:?} or over its neighbour"));
            }
            above = at.bottom();
        }
        out
    }

    /// A box sized relative to the screen (with a minimum size) whose
    /// content is built by the caller into [`MessageBox::content`]: header
    /// on top, buttons in a column at the bottom (`gui-layout.md` §10.10;
    /// used by `save-list.md` §3.10–3.11).
    pub fn build_custom(
        ui: &mut Ui,
        header: &str,
        buttons: &[String],
        relative: [f32; 2],
        min_size: [i32; 2],
    ) -> (Self, NodeId) {
        let canvas = ui.canvas();
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let style = if ui
            .resources()
            .styles
            .style("GUIMessageBox.Default")
            .is_some()
        {
            "GUIMessageBox.Default"
        } else {
            "GUIMessageBox"
        };
        let dim = ui.frame(
            Some(canvas),
            Layout::rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named(style),
        );
        ui.set_own_page(dim);
        let inner_style = ui
            .resources()
            .styles
            .style(style)
            .and_then(|s| s.child("GUIFrame"))
            .map(|s| s.name.clone());
        let inner = ui.frame(
            Some(dim),
            Layout::rel(relative[0] / full_w, relative[1])
                .anchor(Anchor::Center)
                .limits(min_size, [i32::MAX, i32::MAX]),
            inner_style
                .as_deref()
                .map_or(StyleRef::Default, StyleRef::Named),
        );
        let button_h = ui.style_height("GUIButton").unwrap_or(35);
        let count = buttons.len().max(1) as i32;
        let column_h = (button_h + 5) * count;
        let frame = ui.rect(inner);
        let content_h = scale_i(frame.h, 0.85) - column_h - 10;
        let content = ui.group(
            Some(inner),
            Layout::abs(scale_i(frame.w, 0.9), content_h.max(0))
                .anchor(Anchor::TopCenter)
                .offset(0, (frame.h - scale_i(frame.h, 0.85)) / 2),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(content, 5, 0.0, false);
        if !header.is_empty() {
            let head = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                header,
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_text_options(head, Some("SubHeadingFont"), true, None);
            ui.fit_text_height(head);
            ui.set_fixed_size(head, true);
        }
        let column = ui.group(
            Some(inner),
            Layout::abs(scale_i(frame.w, 0.9), column_h)
                .anchor(Anchor::BottomCenter)
                .offset(0, (frame.h - scale_i(frame.h, 0.85)) / 2),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(column, 5, 0.0, false);
        let ids = buttons
            .iter()
            .map(|label| {
                ui.button(
                    Some(column),
                    Layout::rel(0.6, 1.0 / count as f32).limits([0, 0], [i32::MAX, button_h]),
                    label,
                    Alignment::CENTER,
                    StyleRef::Default,
                )
            })
            .collect();
        (
            Self {
                canvas,
                inner,
                texts: Vec::new(),
                buttons: ids,
            },
            content,
        )
    }

    /// Changes the header of a box made by [`MessageBox::build`], for
    /// headers that run (dots); it must need no more lines than before.
    pub fn set_header(&self, ui: &mut Ui, header: &str) {
        if let Some(id) = self.texts.first() {
            ui.set_text(*id, header);
        }
    }

    /// Enables or disables a button.
    pub fn set_button_enabled(&self, ui: &mut Ui, index: usize, enabled: bool) {
        if let Some(b) = self.buttons.get(index) {
            ui.set_enabled(*b, enabled);
        }
    }

    /// The buttons, in order.
    pub fn buttons(&self) -> &[NodeId] {
        &self.buttons
    }

    /// The index of the button clicked in this update, if any.
    pub fn clicked(&self, events: &[UiEvent]) -> Option<usize> {
        events.iter().find_map(|e| match e {
            UiEvent::Clicked(id) => self.buttons.iter().position(|b| b == id),
            _ => None,
        })
    }

    /// Shows or hides the box (only the first open box is shown).
    pub fn set_visible(&self, ui: &mut Ui, visible: bool) {
        ui.set_visible(self.canvas, visible);
    }

    /// Removes the box.
    pub fn close(self, ui: &mut Ui) {
        ui.remove(self.canvas);
    }
}
