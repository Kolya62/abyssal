// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The information box of the location under the mouse.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §6.2.

use crate::color::Color;
use crate::hud::character::paint;
use crate::hud::inventory::Icon;
use crate::hud::tab_menu::rules::{ReputationTier, format_reputation};
use crate::hud::tab_menu::tier_color;
use crate::rect::{Anchor, Rect, scale_i};
use crate::screens::harbor::LogLine;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

use super::Custom;
use super::column::Column;
use super::model::LocationModel;
use super::outpost::{Log, OutpostModel};

/// Content size relative to the box.
const CONTENT: [f32; 2] = [0.9, 0.95];

/// Parts that are drawn by hand.
type Drawn = Vec<(NodeId, Custom)>;

/// The box and the parts the screen draws itself.
#[derive(Debug, Clone)]
pub(super) struct Overlay {
    pub location: usize,
    pub canvas: NodeId,
    pub frame: NodeId,
    pub custom: Vec<(NodeId, Custom)>,
    /// Texts, for layout checks.
    pub texts: Vec<NodeId>,
    pivot: Anchor,
    /// The button of the log, its lines, and the open log.
    log_button: Option<NodeId>,
    lines: Vec<LogLine>,
    log: Option<Log>,
}

impl Overlay {
    /// Builds the box of a location.
    pub fn build(
        ui: &mut Ui,
        index: usize,
        l: &LocationModel,
        outpost: Option<&OutpostModel>,
        t: &dyn MenuTexts,
    ) -> Self {
        let g = ui.scale().scale;
        // The widest unwrapped text decides the width.
        let mut width = scale_i(450, g).max(scale_i(350, g)) as f32;
        for (s, font) in [(&l.name, "LargeFont"), (&l.type_name, "SubHeadingFont")] {
            let shown = match paint::font(ui, font) {
                Some(f) if f.force_uppercase => s.to_uppercase(),
                _ => s.clone(),
            };
            // A line as wide as its block would wrap.
            width = width.max(paint::measure(ui, font, &shown)[0].ceil() + 2.0);
        }
        // A box wider than the screen would hide the text's end.
        width = width.min(ui.screen().0 as f32 * CONTENT[0]);
        let width = width as i32;
        let canvas = ui.canvas();
        let frame = ui.frame(
            Some(canvas),
            Layout::abs(width, 1),
            StyleRef::Named("GUIToolTip"),
        );
        ui.set_fixed_size(frame, true);
        if let Some(s) = ui.resources().styles.style("GUIToolTip") {
            let c = s.color.mul_alpha(0.8);
            ui.set_color(frame, c);
        }
        ui.set_overlay(frame, true);
        let content = ui.frame(Some(frame), Layout::abs(width, 1), StyleRef::None);
        ui.set_color(content, Color::TRANSPARENT);
        ui.set_focusable(content, false);
        ui.set_fixed_size(content, true);
        let mut custom = Vec::new();
        let log_button = outpost.map(|_| super::outpost::log_button(ui, content, width, t));
        let mut col = Column::new(ui, content, width);
        if outpost.is_some_and(|o| o.owned) {
            super::outpost::plate(&mut col, t);
        }
        // Not under the button of the log.
        let room = if outpost.is_some() {
            scale_i(width, 0.16)
        } else {
            0
        };
        col.padded(&l.name, "LargeFont", None, [0, room], 0);
        if !l.type_name.is_empty() {
            col.text(&l.type_name, "SubHeadingFont", None);
        }
        if l.low_population && !l.type_blocked {
            let orange = paint::named(col.ui, "Orange", Color::rgba(255, 165, 0, 255));
            let s = t.game("location.insufficientpopulation");
            col.text(&s, "Font", Some(orange));
        }
        col.space(10);
        if !l.description.is_empty() {
            let mut slot = None;
            col.row(&l.description, |ui, row, size| {
                if let Some(icon) = &l.description_icon {
                    slot = Some((icon_slot(ui, row, size), icon.clone()));
                }
            });
            if let Some((id, icon)) = slot {
                custom.push((id, Custom::Icon(icon, Color::WHITE)));
            }
        }
        for s in &l.sub_tiers {
            col.row(s, |ui, row, size| {
                let i = ui.image(
                    Some(row),
                    Layout::abs(size, size).anchor(Anchor::CenterLeft),
                    StyleRef::Named("LocationOverlaySubmarineIcon"),
                );
                ui.set_focusable(i, false);
            });
        }
        col.space(10);
        if let Some(f) = &l.faction {
            let c = f.color;
            let name = format!("‖color:{},{},{},{}‖{}‖end‖", c.r, c.g, c.b, c.a, f.name);
            let s = t
                .game("reputationgainnotification")
                .replace("[value]", "")
                .replace("[reputationname]", &name);
            col.text(s.trim_end(), "Font", None);
            col.space(10);
            let [value, n, min, max] = f.reputation;
            let h = scale_i(25, g);
            let bar = col.ui.custom(
                Some(content),
                Layout::abs(scale_i(width, 0.57), h).offset(0, col.y),
            );
            custom.push((bar, Custom::Reputation { n, min, max }));
            let s = reputation_text(col.ui, value, n, t);
            let id = col.ui.text(
                Some(content),
                Layout::abs(scale_i(width, 0.38), h)
                    .anchor(Anchor::TopRight)
                    .offset(0, col.y),
                &s,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            col.ui.set_text_padding(id, [0.0; 4]);
            col.ui.set_auto_scale(id, true, false);
            col.ui.set_fixed_size(id, true);
            col.ui.set_fixed_size(bar, true);
            col.ui.set_focusable(id, false);
            col.texts.push(id);
            col.y += h;
            col.space(20);
        }
        if let Some(o) = outpost {
            super::outpost::status(&mut col, &mut custom, o, t);
            col.space(8);
        }
        let Column { y, texts, .. } = col;
        // Room for the bar's numbers, which hang below it.
        let size = [
            (width as f32 / CONTENT[0]) as i32,
            (y as f32 / CONTENT[1]) as i32,
        ];
        ui.set_abs_size(frame, size);
        ui.set_abs_size(content, [width, y]);
        ui.set_offset(content, [(size[0] - width) / 2, (size[1] - y) / 2]);
        if let Some(f) = &l.faction
            && let Some(icon) = &f.icon
        {
            let corner = ui.custom(
                Some(frame),
                Layout::rel(0.25, 0.5)
                    .anchor(Anchor::BottomRight)
                    .rel_offset(0.05, 0.05),
            );
            ui.move_to_first(corner);
            custom.push((corner, Custom::Icon(icon.clone(), f.color.mul_alpha(0.5))));
        }
        Self {
            location: index,
            canvas,
            frame,
            custom,
            texts,
            pivot: Anchor::TopLeft,
            log_button,
            lines: outpost.map(|o| o.log.clone()).unwrap_or_default(),
            log: None,
        }
    }

    /// The mouse is on the box or on the log.
    pub fn under_mouse(&self, ui: &Ui) -> bool {
        ui.mouse_is_on(self.frame) || self.log.as_ref().is_some_and(|l| ui.mouse_is_on(l.frame))
    }

    /// Opens and closes the log; returns what is drawn anew and what no
    /// longer.
    pub fn clicked(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
    ) -> (Drawn, Drawn) {
        let hit = |id: Option<NodeId>| id.is_some_and(|id| events.contains(&UiEvent::Clicked(id)));
        if !hit(self.log_button) && !hit(self.log.as_ref().map(|l| l.close)) {
            return (Vec::new(), Vec::new());
        }
        if let Some(old) = self.log.take() {
            ui.remove(old.frame);
            self.custom.retain(|c| !old.custom.contains(c));
            self.texts.retain(|x| !old.texts.contains(x));
            return (Vec::new(), old.custom);
        }
        let beside = ui.rect(self.frame);
        let log = Log::build(ui, self.canvas, beside, &self.lines, t);
        let new = log.custom.clone();
        self.custom.extend(new.iter().cloned());
        self.texts.extend(&log.texts);
        self.log = Some(log);
        (new, Vec::new())
    }

    /// The button of the log and the open log (tests).
    pub fn log(&self) -> (Option<NodeId>, Option<NodeId>) {
        (self.log_button, self.log.as_ref().map(|l| l.frame))
    }

    /// Puts the box beside the location (§6.2 "Placement"). The side it
    /// changed to stays for the box's life.
    pub fn place(&mut self, ui: &mut Ui, at: [f32; 2], area: Rect) {
        use Anchor::{BottomLeft, BottomRight, CenterLeft, CenterRight, TopLeft, TopRight};
        let size = ui.rect(self.frame);
        let gap = scale_i(25, ui.scale().scale);
        let mut offset = [at[0] as i32 + gap, at[1] as i32 + gap];
        if matches!(self.pivot, BottomLeft | BottomRight) {
            offset[1] = at[1] as i32 - gap;
        }
        if matches!(self.pivot, TopRight | BottomRight) {
            offset[0] = at[0] as i32 - gap;
        }
        let corner = |pivot: Anchor| {
            let p = pivot.pivot_offset([size.w, size.h]);
            [offset[0] + p[0], offset[1] + p[1]]
        };
        let tall = size.h > offset[1];
        if corner(self.pivot)[1] + size.h > area.bottom() {
            self.pivot = if tall { CenterLeft } else { BottomLeft };
        }
        if corner(self.pivot)[0] + size.w > area.right() {
            self.pivot = match self.pivot {
                TopLeft => TopRight,
                _ if tall => CenterRight,
                _ => BottomRight,
            };
        }
        let [x, y] = corner(self.pivot);
        // The original lets a tall box leave the window; its text must stay
        // readable (AGENTS.md §5).
        let (w, h) = ui.screen();
        let x = x.min(w as i32 - size.w).max(0);
        let y = y.min(h as i32 - size.h).max(0);
        ui.set_offset(self.frame, [x, y]);
        ui.recompute();
    }
}

/// An empty square at the left of a text row for an icon.
fn icon_slot(ui: &mut Ui, row: NodeId, size: i32) -> NodeId {
    ui.custom(
        Some(row),
        Layout::abs(size, size).anchor(Anchor::CenterLeft),
    )
}

/// Draws an icon fitted into a rectangle.
pub(super) fn draw_icon(list: &mut crate::UiDrawList, icon: &Icon, r: Rect, color: Color) {
    paint::icon_fit(list, icon, r.to_f32(), color, 1.0);
}

/// The coloured formatted reputation (`tab-menu.md` §7.5).
fn reputation_text(ui: &Ui, value: f32, normalized: f32, t: &dyn MenuTexts) -> String {
    let name = t.game(ReputationTier::of(normalized).key());
    let c = tier_color(ui, normalized);
    let s = format_reputation(&t.game("reputationformat"), &name, value);
    format!("‖color:{},{},{}‖{s}‖end‖", c.r, c.g, c.b)
}
