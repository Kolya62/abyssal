// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Context menus: a popup list of options at the mouse, closed when the
//! mouse leaves it or an option is chosen. Sub-menus and label entries are
//! not implemented (nothing uses them yet).
//! Rules: `docs/specs/gui-layout.md` §10.12.

use super::*;

/// One option of a context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuOption {
    /// Text shown.
    pub label: String,
    /// Disabled options are grey and cannot be chosen.
    pub enabled: bool,
    /// Tooltip (shown for disabled options too, unlike the original).
    pub tooltip: Option<String>,
}

impl MenuOption {
    /// An enabled option without a tooltip.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            enabled: true,
            tooltip: None,
        }
    }
}

/// The open menu.
#[derive(Debug, Clone)]
pub(super) struct Menu {
    root: NodeId,
    list: NodeId,
    options: Vec<MenuOption>,
}

/// The mouse may be this far outside the menu before it closes.
const CLOSE_MARGIN: i32 = 20;

impl Ui {
    /// Opens a context menu at the mouse, replacing any open one. Returns
    /// the menu's id, which [`UiEvent::MenuChosen`] carries.
    pub fn open_context_menu(&mut self, header: &str, options: Vec<MenuOption>) -> NodeId {
        self.close_context_menu();
        let canvas = self.canvas();
        // Built large first so measuring is not affected by wrapping or
        // clipping, then sized (§10.12 geometry).
        let root = self.add(Some(canvas), Layout::abs(2000, 2000), Kind::Frame);
        let style = self.style_for(StyleRef::Named("GUIToolTip"), "GUIFrame");
        self.apply_style(root, style);
        if let Some(n) = self.node_mut(root) {
            n.overlay = true;
        }

        let header_block = (!header.trim().is_empty()).then(|| {
            let t = self.text(
                Some(root),
                Layout::abs(1000, 200),
                header,
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            self.set_text_options(t, Some("SubHeadingFont"), false, None);
            self.set_text_padding(t, [8.0; 4]);
            t
        });
        let list = self.list_box(Some(root), Layout::abs(1000, 200), StyleRef::None);
        self.hide_list_scroll_bar(list);
        self.set_list_select_sound(list, true);
        let content = self.list_content(list);
        let mut blocks = Vec::new();
        for option in &options {
            let t = self.text(
                Some(content),
                Layout::abs(1000, 200),
                &option.label,
                Alignment::CENTER_LEFT,
                StyleRef::Named("GUITextBlock"),
            );
            self.set_text_options(t, Some("SmallFont"), false, None);
            if let Some(n) = self.node_mut(t) {
                n.focusable = true;
                n.enabled = option.enabled;
            }
            // Abyssal: disabled options may explain themselves (the original
            // gives them no tooltip; `workshop-menu.md` §12 decision).
            self.set_tooltip(t, option.tooltip.clone());
            blocks.push(t);
        }

        // Geometry (§10.12 steps 1–6, with the clamped row height).
        let pad = |ui: &Self, id: NodeId| {
            ui.node(id)
                .and_then(|n| n.style.as_ref())
                .map_or(0.0, |s| s.padding[0] + s.padding[2])
        };
        let mut rows = Vec::new();
        let mut w = 0;
        for b in &blocks {
            let tw = self.text_width(*b);
            // The intended max(1.2 × text, 18 × scale) is clamped back to the
            // text height by the block's max height (§10.12 step 3).
            let th = self.text_height(*b).trunc() as i32;
            let ow = (tw + pad(self, *b)).trunc() as i32;
            w = w.max(ow + 8);
            rows.push(th);
        }
        let header_h = header_block.map_or(0, |h| {
            let hw = (self.text_width(h) + 16.0).trunc() as i32;
            w = w.max(hw);
            (self.text_height(h) + 16.0).ceil() as i32
        });
        let list_h: i32 = rows.iter().sum::<i32>() + 8;
        let (sw, sh) = (self.screen.0 as i32, self.screen.1 as i32);
        let h = header_h + list_h;
        let [mx, my] = self.mouse.pos.map(|v| v as i32);
        let mut x = mx;
        let mut y = my;
        if y + h > sh {
            y -= h;
        }
        if x + w > sw {
            x -= w;
        }
        let canvas_rect = self.rect(canvas);
        self.set_abs_size(root, [w, h]);
        if let Some(n) = self.node_mut(root) {
            n.t.anchor = Anchor::TopLeft;
            n.t.pivot = Anchor::TopLeft;
            n.t.offsets.absolute = [x - canvas_rect.x, y - canvas_rect.y];
        }
        if let Some(hb) = header_block {
            self.set_abs_size(hb, [w, header_h]);
        }
        // List padding: 4 px, no top padding under a header. Abyssal keeps
        // the options inside the list (the original lets them overflow by
        // 8 px, §10.12 consequences).
        let top = if header_block.is_some() { 0 } else { 4 };
        self.set_abs_size(list, [w - 8, list_h - 4 - top]);
        if let Some(n) = self.node_mut(list) {
            n.t.offsets.absolute = [4, header_h + top];
        }
        for (b, rh) in blocks.iter().zip(&rows) {
            // The list's content size is updated only by its next layout,
            // so the rows keep their pixel size.
            self.set_abs_size(*b, [w - 8, *rh]);
            self.set_fixed_size(*b, true);
        }
        self.recompute();
        self.context_menu = Some(Menu {
            root,
            list,
            options,
        });
        root
    }

    /// True while a context menu is open.
    pub fn context_menu_open(&self) -> bool {
        self.context_menu.is_some()
    }

    /// Closes the open context menu, if any.
    pub fn close_context_menu(&mut self) {
        if let Some(menu) = self.context_menu.take() {
            self.remove(menu.root);
        }
    }

    /// Closes the menu when the mouse is more than 20 px outside it
    /// (§10.12 "Close check").
    pub(super) fn check_context_menu(&mut self) {
        let Some(menu) = &self.context_menu else {
            return;
        };
        let r = self.rect(menu.root);
        let grown = Rect {
            x: r.x - CLOSE_MARGIN,
            y: r.y - CLOSE_MARGIN,
            w: r.w + 2 * CLOSE_MARGIN,
            h: r.h + 2 * CLOSE_MARGIN,
        };
        if !grown.contains(self.mouse.pos) {
            self.close_context_menu();
        }
    }

    /// Turns a click on an enabled option into [`UiEvent::MenuChosen`]
    /// and closes the menu (§10.12 "Choosing").
    pub(super) fn context_menu_events(&mut self) {
        let Some(menu) = self.context_menu.clone() else {
            return;
        };
        let chosen = self.events.iter().find_map(|e| match *e {
            UiEvent::Chosen(list, index) if list == menu.list => Some(index),
            _ => None,
        });
        let Some(index) = chosen else { return };
        self.events
            .retain(|e| !matches!(*e, UiEvent::Chosen(list, _) if list == menu.list));
        if menu.options.get(index).is_some_and(|o| o.enabled) {
            self.close_context_menu();
            self.events.push(UiEvent::MenuChosen(menu.root, index));
        }
    }

    /// Measured height of a text block's (or label's) laid-out text,
    /// scaled (every wrapped line).
    pub fn text_height(&self, id: NodeId) -> f32 {
        match self.node(self.label_of(id)).map(|n| &n.kind) {
            Some(Kind::Text(block)) => block.layout.as_ref().map_or(0.0, |l| l.size[1] * l.scale),
            _ => 0.0,
        }
    }
}
