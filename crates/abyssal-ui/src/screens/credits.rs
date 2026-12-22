// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The credits: a list filled from `Content/Texts/Credits.xml` that scrolls
//! by itself. The main menu's panel and the end of the campaign show it.
//!
//! Rules: `docs/specs/main-menu.md` §5.7, `docs/specs/round-flow.md` §15.

use abyssal_xml::Element;

use super::xml_layout::{XmlContext, load_children};
use crate::ui::{Layout, NodeId, StyleRef, Ui};

/// Scroll speed of a file without one (px/s).
const DEFAULT_SPEED: f32 = 100.0;

/// The scrolling list.
#[derive(Debug, Clone, Copy)]
pub struct Credits {
    list: NodeId,
    speed: f32,
}

impl Credits {
    /// Builds the list over the whole of `parent`; `root` is the file's
    /// root element (without it the list is empty).
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        root: Option<&Element>,
        xml: &XmlContext<'_>,
    ) -> Self {
        let list = ui.list_box(Some(parent), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.hide_list_scroll_bar(list);
        ui.set_list_selectable(list, false);
        let mut speed = DEFAULT_SPEED;
        if let Some(root) = root {
            speed = root
                .attr("scrollspeed")
                .and_then(|v| abyssal_xml::values::parse_f32(v).ok())
                .unwrap_or(DEFAULT_SPEED);
            let spacing = root
                .attr("spacing")
                .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
                .unwrap_or(0);
            ui.set_list_spacing(list, spacing);
            let content = ui.list_content(list);
            load_children(ui, content, root, xml);
            for item in ui.children(content) {
                ui.set_focusable(item, false);
            }
        }
        Self { list, speed }
    }

    /// Back to the top.
    pub fn restart(&self, ui: &mut Ui) {
        ui.set_list_scroll(self.list, 0.0);
    }

    /// Jumps to the end.
    pub fn finish(&self, ui: &mut Ui) {
        ui.set_list_scroll(self.list, 1.0);
    }

    /// The end was reached.
    pub fn finished(&self, ui: &Ui) -> bool {
        ui.list_scroll(self.list).0 >= 1.0
    }

    /// Scrolls on by `dt` seconds.
    pub fn advance(&self, ui: &mut Ui, dt: f32) {
        let (position, hidden) = ui.list_scroll(self.list);
        // Matches original behaviour: the speed is a share of the whole
        // list, not of the hidden part.
        let total = hidden + ui.rect(self.list).h;
        // An empty list has nothing to wait for.
        let step = if hidden > 0 {
            self.speed * dt / total as f32
        } else {
            1.0
        };
        ui.set_list_scroll(self.list, (position + step).min(1.0));
    }
}
