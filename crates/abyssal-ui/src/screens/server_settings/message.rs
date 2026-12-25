// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The message of the day in the settings window: a text of several lines
//! that scrolls, with a counter.
//! Rules: `docs/specs/net-admin.md` §6.1.

use super::rows::{label, line, list_room};
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::widgets::{named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// The longest message.
const LONGEST: usize = 2000;

/// The message of the day.
#[derive(Debug)]
pub(super) struct Message {
    /// The list it scrolls in.
    pub list: NodeId,
    pub field: NodeId,
    /// "Click here", while it is empty.
    hint: NodeId,
    count: NodeId,
}

impl Message {
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, list: NodeId, w: i32) -> Self {
        let h = px(ui, 26.0);
        let head = line(ui, list, w, h);
        label(
            ui,
            head,
            [w - w / 3, h],
            &t.game("ServerMOTD"),
            "Font",
            None,
        );
        let count = ui.text(
            Some(head),
            Layout::abs(w / 3, h),
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_padding(count, [0.0; 4]);
        ui.set_focusable(count, false);
        let scroll = ui.list_box(Some(list), Layout::abs(w, px(ui, 130.0)), StyleRef::Default);
        ui.set_fixed_size(scroll, true);
        ui.set_list_selectable(scroll, false);
        let (_, w) = list_room(ui, scroll);
        let h = ui.rect(ui.list_content(scroll)).h;
        let field = ui.text_box(
            Some(ui.list_content(scroll)),
            Layout::abs(w, h),
            "",
            Alignment::TOP_LEFT,
            StyleRef::Named("GUITextBoxNoBorder"),
        );
        ui.set_fixed_size(field, true);
        ui.set_text_box_multiline(field);
        ui.set_text_box_max_len(field, Some(LONGEST));
        let hint = ui.text(
            Some(field),
            Layout::rel(1.0, 1.0),
            &t.game("ClickToWriteServerMessage"),
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(hint, None, true, None);
        let color = named(ui, "TextColorNormal").mul_alpha(0.6);
        ui.set_text_color(hint, color);
        ui.set_focusable(hint, false);
        Self {
            list: scroll,
            field,
            hint,
            count,
        }
    }

    /// Each update: the box is as high as its text, the list follows the
    /// caret, and the counter counts.
    pub fn update(&self, ui: &mut Ui, may_edit: bool) {
        let text = ui.text_box_text(self.field);
        let used = ui.keyboard_focus() == Some(self.field) || !text.is_empty();
        ui.set_visible(self.hint, !used && may_edit);
        let count = format!("{} / {}", text.encode_utf16().count(), LONGEST);
        ui.set_text(self.count, &count);
        let view = ui.rect(ui.list_content(self.list));
        let view_h = ui.rect(self.list).h.min(view.h.max(1));
        let wanted = (ui.text_box_height(self.field) + px(ui, 10.0)).max(view_h);
        let r = ui.rect(self.field);
        if r.h != wanted {
            ui.set_abs_size(self.field, [r.w, wanted]);
            ui.recompute();
        }
        if ui.keyboard_focus() != Some(self.field) || wanted <= view_h {
            return;
        }
        let (at, seen) = (ui.rect(self.field), ui.rect(self.list));
        if let Some([top, bottom]) = ui.caret_line() {
            let room = (wanted - view_h).max(1) as f32;
            let pressed = !ui.pressed_keys().is_empty();
            if pressed && bottom > seen.bottom() as f32 {
                let scroll = (bottom - at.y as f32 - view_h as f32 + 8.0) / room;
                ui.set_list_scroll(self.list, scroll.clamp(0.0, 1.0));
            } else if pressed && top < seen.y as f32 {
                let scroll = (top - at.y as f32 - 4.0) / room;
                ui.set_list_scroll(self.list, scroll.clamp(0.0, 1.0));
            }
        }
    }
}
