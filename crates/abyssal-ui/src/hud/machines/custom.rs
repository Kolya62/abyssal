// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The custom interface: buttons, tick boxes and text inputs of a
//! `CustomInterface` component, shown only when wired.
//! Rules: `docs/specs/machine-interfaces.md` §12.

use super::frame::{item_frame_margin, item_frame_offset, normalize};
use super::{Ctx, CustomElementKind, CustomModel, MachineAction};
use crate::hud::inventory::HudTexts;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Built custom interface.
#[derive(Debug, Clone)]
pub struct CustomUi {
    frame: NodeId,
    container: NodeId,
    widgets: Vec<NodeId>,
    visible: Vec<bool>,
}

impl CustomUi {
    /// Builds the contents (§12.1).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &CustomModel, texts: &dyn HudTexts) -> Self {
        let margin = item_frame_margin(ui);
        let off = item_frame_offset(ui);
        let fr = ui.rect(frame);
        let container = ui.group(
            Some(frame),
            Layout::abs(fr.w - margin[0], fr.h - margin[1])
                .anchor(Anchor::Center)
                .offset(off[0], off[1]),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(container, 0, 0.05, false);
        let max_h = (65.0 * ui.scale().y_scale) as i32;
        let mut widgets = Vec::new();
        let mut labels = Vec::new();
        let n = m.elements.len().max(1);
        let h = (1.0 / n as f32).min(1.0);
        for (k, e) in m.elements.iter().enumerate() {
            let label = if e.label.trim().is_empty() {
                texts
                    .text("connection.signaloutx")
                    .unwrap_or_else(|| "Signal out [num]".to_owned())
                    .replace("[num]", &(k + 1).to_string())
            } else {
                texts.text(&e.label).unwrap_or_else(|| e.label.clone())
            };
            let id = match e.kind {
                CustomElementKind::Button => {
                    let b = ui.button(
                        Some(container),
                        Layout::rel(1.0, h).limits([0, 0], [i32::MAX, max_h]),
                        &label,
                        Alignment::CENTER,
                        StyleRef::Named("DeviceButton"),
                    );
                    ui.set_text_options(b, None, label.contains(' '), None);
                    b
                }
                CustomElementKind::TickBox => {
                    let t = ui.tick_box(
                        Some(container),
                        Layout::rel(1.0, h),
                        &label,
                        StyleRef::Default,
                    );
                    ui.set_ticked(t, e.state);
                    t
                }
                CustomElementKind::Text => {
                    let row = ui.group(
                        Some(container),
                        Layout::rel(1.0, h),
                        true,
                        Anchor::CenterLeft,
                    );
                    ui.set_group(row, 0, 0.02, false);
                    ui.text(
                        Some(row),
                        Layout::rel(0.5, 1.0),
                        &label,
                        Alignment::CENTER_LEFT,
                        StyleRef::Named("GUITextBlock"),
                    );
                    let tb = ui.text_box(
                        Some(row),
                        Layout::rel(0.5, 1.0),
                        &e.signal,
                        Alignment::CENTER_LEFT,
                        StyleRef::Named("GUITextBoxNoIcon"),
                    );
                    ui.set_text_box_max_len(tb, Some(200));
                    row
                }
            };
            labels.push(id);
            widgets.push(id);
        }
        normalize(ui, &labels);
        let mut c = Self {
            frame,
            container,
            widgets,
            visible: Vec::new(),
        };
        c.apply_visibility(ui, m);
        c
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        self.widgets.clone()
    }

    /// Visibility and layout (§12.3).
    fn apply_visibility(&mut self, ui: &mut Ui, m: &CustomModel) {
        let visible: Vec<bool> = m.elements.iter().map(|e| e.visible).collect();
        if visible == self.visible {
            return;
        }
        self.visible = visible.clone();
        let count = visible.iter().filter(|v| **v).count();
        for (w, v) in self.widgets.iter().zip(&visible) {
            ui.set_visible(*w, *v);
            ui.set_ignore_layout(*w, !*v);
        }
        ui.set_visible(self.frame, count > 0);
        let anchor = if count > 1 {
            Anchor::TopCenter
        } else {
            Anchor::Center
        };
        let h = if count > 0 {
            (1.0 / count as f32).min(1.0)
        } else {
            1.0
        };
        let fr = ui.rect(self.container);
        for (w, v) in self.widgets.iter().zip(&visible) {
            if *v {
                ui.set_abs_size(*w, [fr.w, (fr.h as f32 * h) as i32]);
            }
        }
        // Rebuild the group settings: stretch with more than two visible.
        ui.set_group(self.container, 0, 0.05, count > 2);
        let _ = anchor;
        ui.relayout_group(self.container);
    }

    /// One frame (§12.3).
    pub fn update(&mut self, ui: &mut Ui, m: &CustomModel, events: &[UiEvent], ctx: &mut Ctx<'_>) {
        self.apply_visibility(ui, m);
        for w in &self.widgets {
            ui.set_enabled(*w, m.enabled);
        }
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) => {
                    if let Some(k) = self.widgets.iter().position(|w| *w == id) {
                        ctx.actions
                            .push(MachineAction::InterfaceElement(ctx.item, k, None));
                    }
                }
                UiEvent::Toggled(id, on) => {
                    if let Some(k) = self.widgets.iter().position(|w| *w == id) {
                        ctx.actions.push(MachineAction::InterfaceElement(
                            ctx.item,
                            k,
                            Some(on.to_string()),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
}
