// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The terminal interface: history list with its filler, divider and
//! input box. Rules: `docs/specs/machine-interfaces.md` §13.

use super::frame::{item_frame_margin, item_frame_offset};
use super::widgets::hline;
use super::{Ctx, MachineAction, TerminalModel};
use crate::color::Color;
use crate::hud::inventory::HudTexts;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

// Matches original behaviour: history cap and input length (§13.2).
const MAX_LINES: usize = 60;
const MAX_INPUT: usize = 200;

/// Built terminal interface.
#[derive(Debug, Clone)]
pub struct TerminalUi {
    history: NodeId,
    filler: Option<NodeId>,
    input: Option<NodeId>,
    lines: Vec<NodeId>,
    shown: usize,
    focus_pending: bool,
}

impl TerminalUi {
    /// Builds the contents (§13.2).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &TerminalModel, _texts: &dyn HudTexts) -> Self {
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let k = m.margin_multiplier;
        let fr = ui.rect(frame);
        let group = ui.group(
            Some(frame),
            Layout::abs(
                fr.w - (margin[0] as f32 * k) as i32,
                fr.h - (margin[1] as f32 * k) as i32,
            )
            .anchor(Anchor::Center)
            .offset((off[0] as f32 * k) as i32, (off[1] as f32 * k) as i32),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(group, 0, 0.02, true);
        let history = ui.list_box(Some(group), Layout::rel(1.0, 0.9), StyleRef::None);
        ui.set_list_selectable(history, false);
        let (filler, input) = if m.readonly {
            // Read-only: no filler, divider or input (quirk: the filler is
            // hidden too, so the first lines appear at the top).
            (None, None)
        } else {
            let content = ui.list_content(history);
            let filler = ui.text(
                Some(content),
                Layout::rel(1.0, 1.0),
                "",
                Alignment::TOP_LEFT,
                StyleRef::None,
            );
            ui.set_focusable(filler, false);
            hline(ui, group, 0.9);
            let input = ui.text_box(
                Some(group),
                Layout::rel(1.0, 0.1),
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_box_max_len(input, Some(MAX_INPUT));
            ui.set_text_color(input, m.text_color);
            (Some(filler), Some(input))
        };
        Self {
            history,
            filler,
            input,
            lines: Vec::new(),
            shown: 0,
            focus_pending: true,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        let mut v = vec![self.history];
        v.extend(self.input);
        v
    }

    fn add_line(&mut self, ui: &mut Ui, text: &str, color: Color, m: &TerminalModel) {
        let content = ui.list_content(self.history);
        let w = ui.rect(content).w.max(1);
        let id = ui.text(
            Some(content),
            Layout::abs(w, 0).anchor(Anchor::TopCenter),
            &format!("{}{text}", m.line_start),
            Alignment::TOP_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        let font = if m.monospace {
            "MonospacedFont"
        } else {
            "Font"
        };
        ui.set_text_options(id, Some(font), true, None);
        ui.set_text_color(id, color);
        ui.set_focusable(id, false);
        let h = ui.fit_text_height(id);
        ui.set_fixed_size(id, true);
        self.lines.push(id);
        if self.lines.len() > MAX_LINES {
            let old = self.lines.remove(0);
            ui.remove(old);
        }
        // The filler shrinks by the new line's height.
        if let Some(f) = self.filler {
            let fh = ui.rect(f).h;
            if fh - h <= 0 {
                ui.remove(f);
                self.filler = None;
            } else {
                ui.set_abs_size(f, [w, fh - h]);
                ui.set_fixed_size(f, true);
            }
        }
    }

    /// One frame (§13.2).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &TerminalModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        if self.focus_pending {
            self.focus_pending = false;
            if let Some(i) = self.input {
                ui.focus_text_box(i);
            }
        }
        while self.shown < m.lines.len() {
            let (text, color) = m.lines[self.shown].clone();
            self.add_line(ui, &text, color, m);
            self.shown += 1;
        }
        if self.shown > m.lines.len() {
            // The history was cut: show it again from the start.
            for l in self.lines.drain(..) {
                ui.remove(l);
            }
            self.shown = 0;
        }
        for ev in events {
            if let UiEvent::Submitted(id) = *ev
                && Some(id) == self.input
            {
                let text = ui.text_box_text(id);
                if !text.is_empty() {
                    ctx.actions.push(MachineAction::TerminalInput(
                        ctx.item,
                        text.chars().take(MAX_INPUT).collect(),
                    ));
                }
                ui.set_text_box_text(id, "");
                ui.focus_text_box(id);
            }
        }
        if m.auto_scroll {
            ui.set_list_scroll(self.history, 1.0);
        }
    }
}
