// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The deconstructor interface: input queue and input, the activate
//! button with its no-power warning, the output, the info area and the
//! output preview. Rules: `docs/specs/fabricators.md` §9.

use std::sync::Arc;

use super::frame::item_frame_offset;
use super::widgets::{hline, named, text_setup, xna};
use super::{Ctx, DeconstructorModel, MachineAction, text};
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, InvKey};
use crate::rect::{Anchor, Rect, ScaleBasis};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

fn rel(w: f32, h: f32) -> Layout {
    Layout::rel(w, h)
}

/// Built deconstructor interface.
#[derive(Debug, Clone)]
pub struct DeconstructorUi {
    input_holder: NodeId,
    output_holder: NodeId,
    button: NodeId,
    no_power: NodeId,
    info: Option<NodeId>,
    preview: Option<NodeId>,
    entries: Vec<(String, NodeId, NodeId)>,
    /// The numbers on the entries, each after its shadow.
    counts: Vec<NodeId>,
    input: Option<InvKey>,
    output: Option<InvKey>,
    cancel_text: String,
    /// The words of an entry's count, with `[amount]`.
    quantity_text: String,
    highlights: Vec<(InvKey, usize, Color)>,
}

impl DeconstructorUi {
    /// The component a `UIHighlightAction` element id names
    /// (`event-actions.md` §11.6; `id` lower-cased).
    pub(crate) fn element(&self, id: &str) -> Option<NodeId> {
        (id == "deconstructbutton").then_some(self.button)
    }

    /// Builds the contents (§9.1).
    #[allow(clippy::too_many_lines)]
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        m: &DeconstructorModel,
        title: &str,
        texts: &dyn HudTexts,
    ) -> Self {
        let t = |k: &str| text(texts, k);
        let g = ui.scale().scale;
        let off = item_frame_offset(ui);
        let padded = ui.group(
            Some(frame),
            rel(0.9, 0.88).anchor(Anchor::Center).offset(off[0], off[1]),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(padded, 0, 0.08, true);
        let title_id = ui.text(
            Some(padded),
            rel(1.0, 0.07).limits([0, (25.0 * g) as i32], [i32::MAX, i32::MAX]),
            title,
            Alignment::CENTER,
            StyleRef::Named("GUITextBlock"),
        );
        text_setup(ui, title_id, "SubHeadingFont", false, true, false);
        // Top: input queue and input.
        let top = ui.frame(Some(padded), rel(1.0, 0.375), StyleRef::None);
        ui.set_focusable(top, false);
        let labels = ui.group(
            Some(top),
            rel(0.95, 0.15).anchor(Anchor::TopCenter),
            true,
            Anchor::CenterLeft,
        );
        for (w, key, fallback) in [
            (0.43, "deconstructor.inputqueue", None),
            (0.57, "deconstructor.input", Some("uilabel.input")),
        ] {
            let lg = ui.group(Some(labels), rel(w, 1.0), true, Anchor::CenterLeft);
            ui.set_group(lg, 0, 0.05, true);
            let label = texts
                .text(key)
                .or_else(|| fallback.and_then(|f| texts.text(f)))
                .unwrap_or_else(|| key.to_owned());
            let l = ui.text(
                Some(lg),
                rel(0.0, 1.0),
                &label,
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            super::widgets::fit_width(ui, l, "Font", &label);
            hline(ui, lg, 1.0);
        }
        let input_row = ui.group(
            Some(top),
            rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            true,
            Anchor::BottomLeft,
        );
        ui.set_group(input_row, 0, 0.05, true);
        let input_holder = ui.custom(Some(input_row), rel(0.7, 1.0));
        let col = ui.group(Some(input_row), rel(0.4, 0.8), false, Anchor::CenterLeft);
        let button = ui.button(
            Some(col),
            rel(0.95, 0.8),
            &m.button_text,
            Alignment::CENTER,
            StyleRef::Named("DeviceButton"),
        );
        ui.set_auto_scale(button, true, false);
        let no_power = ui.text(
            Some(button),
            rel(1.0, 1.0),
            &t("DeconstructorNoPower"),
            Alignment::CENTER,
            StyleRef::Named("OuterGlow"),
        );
        ui.set_text_options(no_power, None, true, None);
        ui.set_auto_scale(no_power, true, false);
        ui.set_text_color(no_power, xna("Orange"));
        ui.set_color(no_power, Color::BLACK);
        ui.set_ignore_layout(no_power, true);
        ui.set_visible(no_power, false);
        ui.set_focusable(no_power, false);
        // Bottom: output and info area.
        let bottom = ui.frame(Some(padded), rel(1.0, 0.375), StyleRef::None);
        ui.set_focusable(bottom, false);
        let ol = ui.group(
            Some(bottom),
            rel(0.95, 0.15).anchor(Anchor::TopCenter),
            true,
            Anchor::CenterLeft,
        );
        ui.set_group(ol, 0, 0.05, true);
        let l = ui.text(
            Some(ol),
            rel(0.0, 1.0),
            &t("uilabel.output"),
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        super::widgets::fit_width(ui, l, "Font", &t("uilabel.output"));
        hline(ui, ol, 1.0);
        let out_row = ui.group(
            Some(bottom),
            rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            true,
            Anchor::BottomLeft,
        );
        ui.set_group(out_row, 0, 0.05, true);
        let output_holder = ui.custom(Some(out_row), rel(1.0 - m.info_area_width, 1.0));
        let info = (m.info_area_width > 0.0).then(|| {
            let area = ui.group(
                Some(out_row),
                rel(m.info_area_width, 0.8),
                false,
                Anchor::CenterLeft,
            );
            let i = ui.text(
                Some(area),
                rel(0.95, 0.95),
                &m.info_text,
                Alignment::TOP_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            ui.set_text_options(i, None, true, None);
            // Long texts shrink instead of leaving their place.
            ui.set_auto_scale(i, false, true);
            i
        });
        // Output preview (§9.3).
        let preview = m.show_output.then(|| {
            let pg = ui.group(Some(padded), rel(1.0, 0.25), false, Anchor::TopCenter);
            let hg = ui.group(Some(pg), rel(0.95, 0.2), true, Anchor::CenterLeft);
            let h = ui.text(
                Some(hg),
                rel(1.0, 1.0),
                &t("deconstructor.output"),
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            text_setup(ui, h, "SubHeadingFont", false, false, false);
            let lg = ui.group(Some(pg), rel(0.975, 0.8), true, Anchor::CenterLeft);
            // The entries stand side by side (§9.3).
            ui.group(Some(lg), rel(1.0, 1.0), true, Anchor::CenterLeft)
        });
        Self {
            input_holder,
            output_holder,
            button,
            no_power,
            info,
            preview,
            entries: Vec::new(),
            counts: Vec::new(),
            input: m.input,
            output: m.output,
            cancel_text: t("DeconstructorCancel"),
            quantity_text: texts
                .text("campaignstore.quantity")
                .unwrap_or_else(|| "[amount]".to_owned()),
            highlights: Vec::new(),
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.button]
    }

    /// The blocks whose texts change (layout tests).
    #[cfg(test)]
    pub(crate) fn texts(&self) -> Vec<(&'static str, NodeId)> {
        let info = self.info.map(|i| ("info", i));
        let counts = self.counts.iter().map(|&c| ("count", c));
        [("button", self.button)]
            .into_iter()
            .chain(info)
            .chain(counts)
            .collect()
    }

    /// Where the entries of the preview are (layout tests).
    #[cfg(test)]
    pub(crate) fn entry_rects(&self, ui: &Ui) -> Vec<Rect> {
        self.entries.iter().map(|e| ui.rect(e.1)).collect()
    }

    /// The input and output holders.
    pub fn embedded(&self, ui: &Ui) -> Vec<(InvKey, Rect)> {
        let mut v = Vec::new();
        if let Some(i) = self.input {
            v.push((i, ui.rect(self.input_holder)));
        }
        if let Some(o) = self.output {
            v.push((o, ui.rect(self.output_holder)));
        }
        v
    }

    /// Slot highlights requested since the last call.
    pub fn take_highlights(&mut self) -> Vec<(InvKey, usize, Color)> {
        std::mem::take(&mut self.highlights)
    }

    /// Rebuilds the preview entries that changed (§9.3).
    fn update_preview(&mut self, ui: &mut Ui, m: &DeconstructorModel) {
        let Some(row) = self.preview else { return };
        let wanted: Vec<String> = m
            .preview
            .iter()
            .map(|e| format!("{}#{}", e.identifier, e.amount))
            .collect();
        let have: Vec<String> = self.entries.iter().map(|e| e.0.clone()).collect();
        if wanted == have {
            return;
        }
        for (_, f, _) in self.entries.drain(..) {
            ui.remove(f);
        }
        self.counts.clear();
        // Abyssal: more than ten kinds share the row, where the original
        // scrolls.
        let width = 0.1f32.min(1.0 / m.preview.len().max(1) as f32);
        for e in &m.preview {
            let f = ui.frame(Some(row), rel(width, 1.0), StyleRef::None);
            ui.set_rich_tooltip(f, Some(e.tooltip.clone()));
            let icon = ui.custom(
                Some(f),
                rel(1.0, 1.0)
                    .basis(ScaleBasis::Smallest)
                    .anchor(Anchor::Center),
            );
            if e.identifier == "?" {
                let q = ui.text(
                    Some(f),
                    rel(1.0, 1.0),
                    "?",
                    Alignment::CENTER,
                    StyleRef::Named("GUITextBlock"),
                );
                ui.set_text_options(q, Some("LargeFont"), false, None);
            } else {
                // In the corner of the icon with its shadow, without the
                // style's padding: that left no room for the number.
                let count = self
                    .quantity_text
                    .replace("[amount]", &e.amount.to_string());
                for (away, color) in [(1, Color::BLACK), (0, Color::WHITE)] {
                    let c = ui.text(
                        Some(icon),
                        rel(1.0, 0.5)
                            .anchor(Anchor::BottomRight)
                            .offset(-away, -away),
                        &count,
                        Alignment::BOTTOM_RIGHT,
                        StyleRef::Named("GUITextBlock"),
                    );
                    ui.set_text_padding(c, [0.0; 4]);
                    ui.set_text_options(c, Some("Font"), false, None);
                    ui.set_auto_scale(c, true, false);
                    ui.set_text_color(c, color);
                    self.counts.push(c);
                }
            }
            self.entries
                .push((format!("{}#{}", e.identifier, e.amount), f, icon));
        }
        ui.recompute();
    }

    /// One frame (§9.4).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &DeconstructorModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        for ev in events {
            if let UiEvent::Clicked(id) = *ev
                && id == self.button
            {
                if !m.active
                    && !m.simultaneous
                    && let Some(slot) = m.non_deconstructable_slot
                {
                    // Refused: red border on the slot (§9.4).
                    if let Some(inv) = self.input {
                        self.highlights
                            .push((inv, slot, named(ui, "Red", xna("Red"))));
                    }
                } else {
                    ctx.actions
                        .push(MachineAction::Deconstruct(ctx.item, !m.active));
                }
            }
        }
        ui.set_enabled(self.button, m.active || m.button_enabled);
        if m.active {
            ui.set_text(self.button, &self.cancel_text);
        } else {
            ui.set_text(self.button, &m.button_text);
        }
        ui.set_visible(self.no_power, m.active && !m.powered);
        if let Some(i) = self.info {
            ui.set_text(i, if m.active { "" } else { &m.info_text });
        }
        self.update_preview(ui, m);
    }

    /// Progress overlay (§9.2) and preview icons.
    pub fn draw_overlay(
        &mut self,
        ui: &Ui,
        list: &mut UiDrawList,
        m: &DeconstructorModel,
        slots: &dyn Fn(InvKey) -> Vec<Rect>,
    ) {
        if let Some(inv) = self.input
            && m.active
        {
            let rects = slots(inv);
            let green = named(ui, "Green", Color::rgba(154, 213, 163, 255)).mul_alpha(0.5);
            let targets: Vec<Rect> = if m.simultaneous {
                rects
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| m.occupied.get(*k).copied().unwrap_or(false))
                    .map(|(_, r)| *r)
                    .collect()
            } else {
                rects.last().copied().into_iter().collect()
            };
            for r in targets {
                let h = r.h as f32 * m.progress.clamp(0.0, 1.0);
                list.rect(
                    [r.x as f32, r.bottom() as f32 - h, r.w as f32, h],
                    green.to_f32(),
                );
            }
        }
        let _ = &self.entries;
    }

    /// Preview icons (drawn with the frames).
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList, m: &DeconstructorModel) {
        let Some(k) = self.entries.iter().position(|e| e.2 == id) else {
            return;
        };
        let Some(e) = m.preview.get(k) else { return };
        let Some(i) = &e.icon else { return };
        let r = ui.rect(id);
        let (w, h) = (i.source[2], i.source[3]);
        let s = (r.w as f32 / w).min(r.h as f32 / h);
        let c = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
        list.quad(
            crate::draw::TextureKey::File(Arc::clone(&i.texture)),
            [c[0] - w * s / 2.0, c[1] - h * s / 2.0, w * s, h * s],
            Some(i.source),
            e.color.with_own_alpha().to_f32(),
        );
    }
}
