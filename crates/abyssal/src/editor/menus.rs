// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The menus of the secondary mouse button.
//! Rules: `docs/specs/sub-editor/01-screen.md` §10.

use abyssal_editor::document::Handle;
use abyssal_editor::tool::Input;
use abyssal_ui::{MenuOption, NodeId, UiEvent};

use super::Editor;
use abyssal_ui::screens::main_menu::MenuTexts;

/// What an option does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Does {
    /// Nothing: a line between others, or a hint.
    Nothing,
    Cut,
    Copy,
    Paste,
    Delete,
    /// Into a layer; empty: out of all.
    Layer(String),
    NewLayer,
    SelectLayers,
    Grid,
    SelectSame,
}

/// The open menu.
#[derive(Debug, Clone)]
pub struct Menu {
    id: NodeId,
    /// What it is about.
    targets: Vec<Handle>,
    /// Where it was opened, in the world.
    at: [f32; 2],
    does: Vec<(Does, Vec<Does>)>,
}

impl Editor {
    /// Opens the menu for what is under the mouse, or else for the selection.
    pub(super) fn open_menu(&mut self, input: &Input) {
        let hovered = self
            .tool
            .hovered()
            .or_else(|| self.session.under(input.at).first().copied());
        let targets: Vec<Handle> = match hovered.filter(|h| !self.session.selection.contains(*h)) {
            Some(one) => vec![one],
            None => self.session.selection.iter().collect(),
        };
        let some = !targets.is_empty();
        let t = |key: &str| self.texts.game(key);
        let option = |label: String, enabled: bool| {
            let mut option = MenuOption::new(label);
            option.enabled = enabled;
            option
        };
        let mut all: Vec<(MenuOption, Does, Vec<Does>)> = Vec::new();
        if input.shift {
            all.push((option(t("SubEditor.ToggleGrid"), true), Does::Grid, vec![]));
            all.push((
                option(t("Editor.SelectSame"), some),
                Does::SelectSame,
                vec![],
            ));
        } else {
            let layered = targets.iter().any(|h| self.layer_of(*h).is_some());
            let active = self.session.active_layer.clone();
            all.push((option(t("editor.cut"), some), Does::Cut, vec![]));
            all.push((
                option(t("editor.copytoclipboard"), some),
                Does::Copy,
                vec![],
            ));
            all.push((
                option(t("editor.paste"), self.session.can_paste()),
                Does::Paste,
                vec![],
            ));
            all.push((option(t("delete"), some), Does::Delete, vec![]));
            all.push((option(String::new(), false), Does::Nothing, vec![]));
            let to = active.clone().unwrap_or_default();
            let may = some && active.is_some();
            all.push((
                option(t("editor.layer.movetoactivelayer"), may),
                Does::Layer(to),
                vec![],
            ));
            let out = option(t("editor.layer.removefromlayer"), layered);
            all.push((out, Does::Layer(String::new()), vec![]));
            // One level deep: the layers stand below what else can be done with them.
            let mut layers = option(t("editor.layeroptions"), some);
            let mut within = vec![Does::NewLayer, Does::SelectLayers];
            layers.options = vec![
                option(t("editor.layer.createlayer"), some),
                option(t("editor.layer.selectall"), layered),
                option(t("editor.layer.nolayer"), layered),
            ];
            within.push(Does::Layer(String::new()));
            for layer in self.session.layers.all() {
                layers.options.push(option(layer.name.clone(), some));
                within.push(Does::Layer(layer.name.clone()));
            }
            all.push((layers, Does::Nothing, within));
            let hint =
                t("editortip.shiftforextraoptions").replace("[button]", &t("Input.RightMouse"));
            all.push((option(hint, false), Does::Nothing, vec![]));
        }
        let mut options = Vec::new();
        let mut does = Vec::new();
        for (option, what, within) in all {
            options.push(option);
            does.push((what, within));
        }
        let id = self.ui.open_context_menu("", options);
        self.menu = Some(Menu {
            id,
            targets,
            at: input.at,
            does,
        });
    }

    fn layer_of(&self, handle: Handle) -> Option<String> {
        let layer = &self.session.shapes().get(handle)?.layer;
        (!layer.trim().is_empty()).then(|| layer.clone())
    }

    /// Does what was chosen in the menu.
    pub(super) fn choose(&mut self, events: &[UiEvent]) {
        let Some(menu) = self.menu.take() else { return };
        let mut chosen = None;
        for event in events {
            match event {
                UiEvent::MenuChosen(id, i) if *id == menu.id => {
                    chosen = menu.does.get(*i).map(|(d, _)| d.clone());
                }
                UiEvent::SubMenuChosen(id, i, k) if *id == menu.id => {
                    chosen = menu.does.get(*i).and_then(|(_, d)| d.get(*k).cloned());
                }
                _ => {}
            }
        }
        let Some(what) = chosen else {
            self.menu = self.ui.context_menu_open().then_some(menu);
            return;
        };
        let targets = &menu.targets;
        match what {
            Does::Nothing => {}
            Does::Cut => {
                self.session.copy(targets);
                self.session.delete(targets);
            }
            Does::Copy => self.session.copy(targets),
            Does::Paste => self.session.paste(menu.at),
            Does::Delete => self.session.delete(targets),
            Does::Layer(name) => self.session.set_layer(targets, &name),
            Does::NewLayer => self.new_layer(targets),
            Does::SelectLayers => {
                let layers: Vec<String> =
                    targets.iter().filter_map(|h| self.layer_of(*h)).collect();
                for layer in layers {
                    for handle in self.session.of_layer(&layer) {
                        self.session.selection.add(handle);
                    }
                }
            }
            Does::Grid => self.grid = !self.grid,
            Does::SelectSame => self.session.select_same(targets),
        }
    }
}
