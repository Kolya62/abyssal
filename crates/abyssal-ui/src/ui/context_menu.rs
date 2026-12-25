// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Context menus: a popup list of options at the mouse, closed when the
//! mouse leaves it or an option is chosen. An option may have a menu of its
//! own beside it. Label entries are not implemented (nothing uses them).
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
    /// The options of the menu that opens beside this one while the mouse is
    /// on it; those have no menus of their own.
    pub options: Vec<MenuOption>,
}

impl MenuOption {
    /// An enabled option without a tooltip.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            enabled: true,
            tooltip: None,
            options: Vec::new(),
        }
    }
}

/// The open menu.
#[derive(Debug, Clone)]
pub(super) struct Menu {
    root: NodeId,
    list: NodeId,
    options: Vec<MenuOption>,
    /// The open menu of an option, and which option that is.
    sub: Option<(usize, Box<Menu>)>,
}

/// The mouse may be this far outside the menu before it closes.
const CLOSE_MARGIN: i32 = 20;
/// Between an option and its menu.
const SUB_GAP: i32 = 4;

impl Ui {
    /// Opens a context menu at the mouse, replacing any open one. Returns
    /// the menu's id, which [`UiEvent::MenuChosen`] carries.
    pub fn open_context_menu(&mut self, header: &str, options: Vec<MenuOption>) -> NodeId {
        self.close_context_menu();
        let [mx, my] = self.mouse.pos.map(|v| v as i32);
        let menu = self.build_context_menu(header, options, [mx, my]);
        let root = menu.root;
        self.context_menu = Some(menu);
        root
    }

    fn build_context_menu(
        &mut self,
        header: &str,
        options: Vec<MenuOption>,
        [mx, my]: [i32; 2],
    ) -> Menu {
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
        Menu {
            root,
            list,
            options,
            sub: None,
        }
    }

    /// True while a context menu is open.
    pub fn context_menu_open(&self) -> bool {
        self.context_menu.is_some()
    }

    /// Where an option of the open context menu lies.
    pub fn context_menu_option(&self, index: usize) -> Option<Rect> {
        let items = self.list_items(self.context_menu.as_ref()?.list);
        items.get(index).map(|&id| self.rect(id))
    }

    /// Where an option of the menu beside the open one lies.
    pub fn context_sub_menu_option(&self, index: usize) -> Option<Rect> {
        let (_, sub) = self.context_menu.as_ref()?.sub.as_ref()?;
        let items = self.list_items(sub.list);
        items.get(index).map(|&id| self.rect(id))
    }

    /// Closes the open context menu, if any.
    pub fn close_context_menu(&mut self) {
        if let Some(menu) = self.context_menu.take() {
            if let Some((_, sub)) = menu.sub {
                self.remove(sub.root);
            }
            self.remove(menu.root);
        }
    }

    /// Whether the mouse is at most 20 px outside a menu.
    fn mouse_near(&self, menu: &Menu) -> bool {
        let r = self.rect(menu.root);
        let grown = Rect {
            x: r.x - CLOSE_MARGIN,
            y: r.y - CLOSE_MARGIN,
            w: r.w + 2 * CLOSE_MARGIN,
            h: r.h + 2 * CLOSE_MARGIN,
        };
        grown.contains(self.mouse.pos)
    }

    /// Closes the menu when the mouse has left it and the one beside it
    /// (§10.12 "Close check"), and opens and closes the one beside it.
    pub(super) fn check_context_menu(&mut self) {
        let Some(mut menu) = self.context_menu.take() else {
            return;
        };
        let items = self.list_items(menu.list);
        let on = |ui: &Self, i: usize| {
            let item = items.get(i).map(|&id| ui.rect(id));
            item.is_some_and(|r| r.contains(ui.mouse.pos))
        };
        let leaves = |ui: &Self, (i, sub): &(usize, Box<Menu>)| !(ui.mouse_near(sub) || on(ui, *i));
        if let Some((_, sub)) = menu.sub.take_if(|s| leaves(self, s)) {
            self.remove(sub.root);
        }
        if menu.sub.is_none() && !self.mouse_near(&menu) {
            self.context_menu = Some(menu);
            self.close_context_menu();
            return;
        }
        if menu.sub.is_none() {
            let opens =
                |(i, o): &(usize, &MenuOption)| o.enabled && !o.options.is_empty() && on(self, *i);
            let found = { menu.options.iter().enumerate() }.find(opens);
            if let Some((i, option)) = found {
                let r = self.rect(items[i]);
                let place = [r.right() + SUB_GAP, r.y];
                let sub = self.build_context_menu("", option.options.clone(), place);
                menu.sub = Some((i, Box::new(sub)));
            }
        }
        // The option whose menu is open stays marked.
        let marked = menu.sub.as_ref().map_or(usize::MAX, |s| s.0);
        self.select_list_item(menu.list, marked);
        self.context_menu = Some(menu);
    }

    /// Turns a click on an enabled option into [`UiEvent::MenuChosen`] or
    /// [`UiEvent::SubMenuChosen`] and closes the menu (§10.12 "Choosing").
    pub(super) fn context_menu_events(&mut self) {
        let Some(menu) = &self.context_menu else {
            return;
        };
        let (list, root) = (menu.list, menu.root);
        let sub = menu.sub.as_ref().map(|(i, sub)| (*i, sub.list));
        let mut chosen = None;
        self.events.retain(|e| {
            let UiEvent::Chosen(from, index) = *e else {
                return true;
            };
            if from == list {
                chosen = Some((None, index));
            } else if let Some((i, _)) = sub.filter(|s| s.1 == from) {
                chosen = Some((Some(i), index));
            } else {
                return true;
            }
            false
        });
        let Some((parent, index)) = chosen else {
            return;
        };
        let options = match (parent, &menu.sub) {
            (Some(_), Some((_, sub))) => &sub.options,
            _ => &menu.options,
        };
        let event = match parent {
            Some(i) => UiEvent::SubMenuChosen(root, i, index),
            None => UiEvent::MenuChosen(root, index),
        };
        if { options.get(index) }.is_some_and(|o| o.enabled && o.options.is_empty()) {
            self.close_context_menu();
            self.events.push(event);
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
