// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Things done to a component and everything in it: enabling, and the
//! colours of what is disabled but must stay readable
//! (`docs/specs/net-lobby-screen.md` §7.1).

use super::*;

impl Ui {
    /// A component and everything below it, parents first.
    fn tree(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = vec![id];
        let mut at = 0;
        while let Some(&next) = out.get(at) {
            out.extend(self.children(next));
            at += 1;
        }
        out
    }

    /// Enables or disables a component with everything in it (layout groups
    /// stay as they are: they never react).
    pub fn set_tree_enabled(&mut self, id: NodeId, enabled: bool) {
        for id in self.tree(id) {
            if let Some(n) = self.node_mut(id)
                && !matches!(n.kind, Kind::Group(_))
            {
                n.enabled = enabled;
            }
        }
    }

    /// Disabled components in `id` look as usual with `alpha` × the opacity,
    /// instead of the style's grey.
    pub fn dim_disabled_tree(&mut self, id: NodeId, alpha: f32) {
        for id in self.tree(id) {
            let Some(n) = self.node_mut(id) else { continue };
            n.colors[4] = n.colors[0].mul_alpha(alpha);
            if let Kind::Text(block) = &mut n.kind {
                block.colors[4] = block.colors[0].mul_alpha(alpha);
            }
        }
    }

    /// Sets the text colours of a text block (or label): normal, hovered,
    /// selected (with the hovered selected one) and disabled.
    pub fn set_text_state_colors(&mut self, id: NodeId, colors: [Color; 4]) {
        let label = self.tick_box_label(id).unwrap_or_else(|| self.label_of(id));
        if let Some(Node {
            kind: Kind::Text(block),
            ..
        }) = self.node_mut(label)
        {
            let [normal, hover, selected, disabled] = colors;
            block.colors = [normal, hover, hover, selected, disabled, selected];
        }
    }

    /// Changes the relative size.
    pub fn set_rel_size(&mut self, id: NodeId, size: [f32; 2]) {
        if let Some(n) = self.node_mut(id) {
            n.t.relative = size;
        }
        self.compute(id);
    }

    /// Sets the padding of a button's label.
    pub fn set_text_padding_of_label(&mut self, id: NodeId, padding: [f32; 4]) {
        let label = self.label_of(id);
        self.set_text_padding(label, padding);
    }

    /// Sets a button's colour while nothing happens to it.
    pub fn set_normal_button_color(&mut self, id: NodeId, color: Color) {
        if let Some(Kind::Button { frame, .. }) = self.node(id).map(|n| &n.kind) {
            let frame = *frame;
            self.set_normal_color(frame, color);
        }
    }

    /// The keys pressed (and repeated) before the last update.
    pub fn pressed_keys(&self) -> &[Key] {
        &self.last_keys
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_tree_is_disabled_and_dimmed_as_a_whole() {
        let res = UiResources {
            styles: Arc::new(StyleRegistry::build(&[])),
            fonts: Arc::new(HashMap::default()),
            install_root: Arc::from(Path::new("/nonexistent")),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut ui = Ui::new(res, (800, 600)).expect("ui");
        let row = ui.group(None, Layout::rel(1.0, 1.0), true, Anchor::TopLeft);
        let button = ui.button(
            Some(row),
            Layout::rel(0.5, 1.0),
            "a",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_color(button, Color::WHITE);
        ui.set_text_color(button, Color::WHITE);
        ui.dim_disabled_tree(row, 0.5);
        ui.set_tree_enabled(row, false);
        assert!(!ui.is_enabled(button));
        let label = ui.label_of(button);
        assert!(!ui.is_enabled(label));
        assert_eq!(
            ui.state_colors(button).map(|c| (c[0].a, c[4].a)),
            Some((255, 127))
        );
        ui.set_tree_enabled(row, true);
        assert!(ui.is_enabled(button) && ui.is_enabled(label));
        ui.input(&InputEvent::Key {
            key: Key::Up,
            pressed: true,
            repeat: false,
            code: None,
        });
        ui.update(0.0);
        assert_eq!(ui.pressed_keys(), [Key::Up]);
        ui.update(0.0);
        assert!(ui.pressed_keys().is_empty());
    }

    /// An entry that rolls out of its list over a tab: the tab keeps its clicks. The layout check finds it otherwise,
    /// and an invisible part over a button, but no window that is open over the page.
    #[test]
    fn what_lies_over_a_button_is_found() {
        let res = UiResources {
            styles: Arc::new(StyleRegistry::build(&[])),
            fonts: Arc::new(HashMap::default()),
            install_root: Arc::from(Path::new("/nonexistent")),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut ui = Ui::new(res, (800, 600)).expect("ui");
        let canvas = ui.canvas();
        let page = ui.frame(Some(canvas), Layout::rel(1.0, 1.0), StyleRef::None);
        let at = |x, y, w, h| Layout::abs(w, h).offset(x, y);
        let words = Alignment::CENTER;
        let tab = ui.button(Some(page), at(0, 0, 100, 30), "tab", words, StyleRef::None);
        let list = ui.frame(Some(page), at(0, 40, 100, 200), StyleRef::None);
        ui.set_focusable(list, false);
        let entry = ui.button(
            Some(list),
            at(0, -40, 100, 60),
            "entry",
            words,
            StyleRef::None,
        );
        let hit = |ui: &mut Ui, x: f32, y: f32| {
            ui.input(&InputEvent::PointerMoved([x, y]));
            ui.update(0.0);
            ui.hovered_button()
        };
        assert_eq!(hit(&mut ui, 50.0, 15.0), Some(entry));
        assert_eq!(ui.mouse_problems().len(), 1, "{:?}", ui.mouse_problems());
        ui.set_mouse_in_parent(entry, true);
        assert_eq!(hit(&mut ui, 50.0, 15.0), Some(tab));
        assert_eq!(hit(&mut ui, 50.0, 50.0), Some(entry), "inside of its list");
        assert!(ui.mouse_problems().is_empty(), "{:?}", ui.mouse_problems());
        // A frame that nobody sees, on a page of its own: forgotten there.
        let other = ui.canvas();
        let forgotten = ui.frame(Some(other), at(0, 0, 200, 200), StyleRef::None);
        ui.update(0.0);
        assert_eq!(ui.mouse_problems().len(), 2, "{:?}", ui.mouse_problems());
        ui.set_focusable(forgotten, false);
        ui.update(0.0);
        assert!(ui.mouse_problems().is_empty());
    }
}
