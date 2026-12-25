// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The rules of karma in the settings window: the choice of a set and the
//! list of its rules.
//! Rules: `docs/specs/net-admin.md` §6.4.

use super::model::{KARMA, RowSpec, ServerSettingsContent};
use super::rows::{Look, Row, control, drop, line, list_room};
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::widgets::px;
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// The rules of karma.
#[derive(Debug)]
pub(super) struct Karma {
    pub drop: NodeId,
    /// The names of the sets in the drop-down.
    pub names: Vec<String>,
    pub base: usize,
    pub list: NodeId,
    pub rows: Vec<Row>,
}

impl Karma {
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        list: NodeId,
        [w, h]: [i32; 2],
        content: &ServerSettingsContent,
    ) -> Self {
        let line_h = ui.style_height("GUIDropDown").unwrap_or(px(ui, 28.0));
        let row = line(ui, list, w, line_h);
        let holder = control(ui, row, w, line_h);
        let names: Vec<String> = content.karma.iter().map(|k| k.0.clone()).collect();
        let shown = |name: &String| {
            let text = t.game_opt(&format!("KarmaPreset.{name}"));
            text.unwrap_or_else(|| name.clone())
        };
        let texts: Vec<String> = names.iter().map(shown).collect();
        let drop = drop(ui, holder, [w, line_h], &texts);
        let scroll = ui.list_box(Some(list), Layout::abs(w, h), StyleRef::Default);
        ui.set_fixed_size(scroll, true);
        ui.set_list_selectable(scroll, false);
        let gap = px(ui, 8.0);
        ui.set_list_spacing(scroll, gap);
        ui.set_list_padding(scroll, [gap; 4]);
        let (inner, inner_w) = list_room(ui, scroll);
        let known = |spec: &&RowSpec| t.game_opt(spec.label).is_some();
        let rows = { KARMA.iter().filter(known) }
            .map(|spec| Row::build(ui, t, inner, inner_w, *spec, Look::Small, false))
            .collect();
        Self {
            drop,
            names,
            base: 0,
            list: scroll,
            rows,
        }
    }
}
