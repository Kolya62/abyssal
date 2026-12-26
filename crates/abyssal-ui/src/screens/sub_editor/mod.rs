// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The screen of the submarine editor: the bar at the top, the panels under
//! it and the entity menu.
//! Rules: `docs/specs/sub-editor/01-screen.md` §4 to §8. It knows nothing of the document: the client tells it what to
//! show ([`Facts`]) and does what the player wants ([`Action`]).

pub mod files;
pub mod form;
pub mod menu;
pub mod properties;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};
use menu::{EntityMenu, Entry};

/// What the player wants.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Back to the main menu.
    Leave,
    /// The dialog for opening a submarine.
    Open,
    /// The dialog for saving.
    Save,
    /// A round with the submarine.
    Test,
    /// Place an entry of the menu.
    Place(usize),
    /// Editing, or wiring.
    Wiring(bool),
    /// Waypoints made by themselves.
    Waypoints,
    /// The tools for turning and scaling.
    Tools {
        /// Turning.
        rotate: bool,
        /// Scaling.
        scale: bool,
    },
    /// A switch of the visibility panel, by its number in [`SWITCHES`].
    Show(usize, bool),
    /// Show or hide a subcategory.
    ShowSubcategory(String, bool),
    /// Go to the state after so many commands.
    Jump(usize),
    /// Everything selected to the middle of its cell.
    Snap,
    /// The selection as an item assembly.
    SaveAssembly,
    /// Add the submarine of this number to this one.
    AddSubmarine(usize),
    /// A new layer.
    NewLayer,
    /// Take a layer away.
    DeleteLayer(String),
    /// Ask for another name of a layer.
    RenameLayer(String),
    /// Select what is in a layer.
    SelectLayer(String),
    /// New entities go into this layer.
    UseLayer(Option<String>),
    /// Show a layer or not.
    ShowLayer(String, bool),
    /// Select a layer as a whole or not.
    GroupLayer(String, bool),
}

/// The switches of the visibility panel: the keys of their texts, in order (`01-screen.md` §6).
pub const SWITCHES: [&str; 10] = [
    "ShowLighting",
    "ShowWalls",
    "ShowStructures",
    "ShowItems",
    "ShowWires",
    "ShowWaypoints",
    "ShowSpawnpoints",
    "ShowLinks",
    "ShowHulls",
    "ShowGaps",
];

/// A line of the count panel: how many there are and how many there should be at most.
pub const LIMITS: [usize; 5] = [5000, 2000, 500, 600, 100];
const COUNTS: [&str; 5] = [
    "Items",
    "Structures",
    "Walls",
    "SubEditorLights",
    "SubEditorShadowCastingLights",
];

/// What the screen shows of the submarine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// Its name.
    pub name: String,
    /// Items, structures, walls, lights, lights with shadows.
    pub counts: [usize; 5],
    /// The switches of the visibility panel.
    pub shown: [bool; 10],
    /// All subcategories: as they are written, their names, whether they are shown.
    pub subcategories: Vec<(String, String, bool)>,
    /// The layers: name, shown, selected as a whole.
    pub layers: Vec<(String, bool, bool)>,
    /// The layer new entities go into.
    pub layer: Option<String>,
    /// The commands, the oldest first, and how many count.
    pub history: (Vec<String>, usize),
    /// Something is selected.
    pub selected: bool,
    /// The sum of the volumes of all rooms and of the selected ones; `None`: no room is selected.
    pub volumes: Option<[f32; 2]>,
    /// Wires are being laid.
    pub wiring: bool,
}

/// The panels under the bar, of which one is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Panel {
    Visibility,
    Layers,
    Recent,
    History,
}

/// The screen.
#[derive(Debug)]
pub struct SubEditorUi {
    bar: NodeId,
    leave: NodeId,
    open: NodeId,
    save: NodeId,
    test: NodeId,
    panel_buttons: [(NodeId, Panel); 4],
    name: NodeId,
    editing: NodeId,
    wiring: NodeId,
    waypoints: NodeId,
    rotate: NodeId,
    scale: NodeId,
    layer: NodeId,
    counts: NodeId,
    values: Vec<NodeId>,
    /// The frame of the buttons for the selection, and the buttons: an assembly, the grid.
    snap: (NodeId, NodeId),
    assembly: NodeId,
    add: NodeId,
    volume: (NodeId, [NodeId; 2]),
    panel: Option<Panel>,
    visibility: (NodeId, Vec<NodeId>),
    subcategories: (NodeId, Vec<(NodeId, String)>),
    layers: (NodeId, NodeId),
    /// The rows of the layers: the row, its two boxes and the name.
    rows: Vec<(NodeId, NodeId, NodeId, String)>,
    layer_buttons: [NodeId; 4],
    recent: (NodeId, NodeId),
    /// What was placed before, the newest first.
    used: Vec<(NodeId, usize)>,
    history: (NodeId, NodeId, NodeId),
    steps: Vec<(NodeId, usize)>,
    /// The entity menu.
    pub menu: EntityMenu,
    facts: Facts,
}

const SQUARE: f32 = 0.9;

fn square() -> Layout {
    Layout::rel(SQUARE, SQUARE).basis(ScaleBasis::BothHeight)
}

fn bar_button(ui: &mut Ui, bar: NodeId, style: &str, tip: String) -> NodeId {
    let style = StyleRef::Named(style);
    let id = ui.button(Some(bar), square(), "", Alignment::CENTER, style);
    ui.set_tooltip(id, Some(tip));
    id
}

fn bar_line(ui: &mut Ui, bar: NodeId) {
    ui.frame(
        Some(bar),
        Layout::rel(0.005, 0.9),
        StyleRef::Named("VerticalLine"),
    );
}

fn bar_box(ui: &mut Ui, bar: NodeId, style: &str, tip: String) -> NodeId {
    let id = ui.tick_box(Some(bar), square(), "", StyleRef::Named(style));
    ui.set_tooltip(id, Some(tip));
    id
}

/// A panel under the bar with a list or a group in it.
fn panel(ui: &mut Ui, size: [f32; 2], min: [i32; 2]) -> NodeId {
    let canvas = ui.canvas();
    let at = Layout::rel(size[0], size[1]).limits(min, [i32::MAX; 2]);
    let id = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
    ui.set_visible(id, false);
    id
}

impl SubEditorUi {
    /// Builds the screen. `entries`: what can be placed; `menu_key`: the name of the key that opens the menu.
    pub fn new(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        entries: Vec<Entry>,
        subcategories: &[(String, String, bool)],
        subs: &[String],
        menu_key: &str,
    ) -> Self {
        let s = ui.scale().scale;
        let canvas = ui.canvas();
        let menu = EntityMenu::new(ui, t, entries, menu_key);
        let at = Layout::rel(1.0, 0.01).limits([0, (42.0 * s).max(35.0) as i32], [i32::MAX; 2]);
        let bar = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrameTop"));
        let at = Layout::rel(0.98, 0.8).anchor(Anchor::Center);
        let row = ui.group(Some(bar), at, true, Anchor::CenterLeft);
        ui.set_group(row, 0, 0.005, false);
        let with_key = |text: String, key: &str| format!("{text}\n{key}");
        let leave = bar_button(ui, row, "GUIButtonToggleLeft", t.game("back"));
        bar_line(ui, row);
        let open = bar_button(ui, row, "OpenButton", t.game("OpenSubButton"));
        bar_line(ui, row);
        let tip = with_key(t.game("SaveSubButton"), "Ctrl + S");
        let save = bar_button(ui, row, "SaveButton", tip);
        bar_line(ui, row);
        let test = bar_button(ui, row, "TestButton", t.game("TestSubButton"));
        bar_line(ui, row);
        let two = |a: &str, b: &str| format!("{}\n{}", t.game(a), t.game(b));
        let tip = two("SubEditorVisibilityButton", "SubEditorVisibilityToolTip");
        let show = bar_button(ui, row, "SetupVisibilityButton", tip);
        let tip = two("editor.layer.button", "editor.layer.tooltip");
        let layers_button = bar_button(ui, row, "EditorLayerButton", tip);
        let recent_button =
            bar_button(ui, row, "RecentlyUsedButton", t.game("PreviouslyUsedLabel"));
        let tip = t.game("Editor.UndoHistoryButton");
        let history_button = bar_button(ui, row, "UndoHistoryButton", tip);
        bar_line(ui, row);
        let at = Layout::rel(0.2, 0.9);
        let name = ui.text(Some(row), at, "", Alignment::CENTER_LEFT, StyleRef::Default);
        ui.set_text_options(name, Some("LargeFont"), false, None);
        let at = Layout::rel(0.14, 0.9);
        let add = ui.drop_down(Some(row), at, subs, None, StyleRef::Default);
        ui.set_drop_down_list_size(add, 1.5, 10);
        if let Some((button, _)) = ui.drop_down_parts(add) {
            ui.set_text(button, &t.game("AddSubButton"));
            ui.set_auto_scale(button, true, false);
        }
        ui.set_tooltip(add, Some(t.game("AddSubToolTip")));
        bar_line(ui, row);
        let tip = with_key(t.game("SubEditorEditingMode"), "Ctrl + 1");
        let editing = bar_box(ui, row, "EditSubButton", tip);
        let tip = with_key(two("WiringModeButton", "WiringModeToolTip"), "Ctrl + 2");
        let wiring = bar_box(ui, row, "WiringModeButton", tip);
        bar_line(ui, row);
        let tip = two("GenerateWaypointsButton", "GenerateWaypointsToolTip");
        let waypoints = bar_button(ui, row, "GenerateWaypointsButton", tip);
        bar_line(ui, row);
        let tip = t.game("SubEditor.RotateToggleToolTip");
        let rotate = bar_box(ui, row, "SubEditorRotateToggle", tip);
        let tip = t.game("SubEditor.ScaleToggleToolTip");
        let scale = bar_box(ui, row, "SubEditorScaleToggle", tip);
        let at = Layout::rel(0.13, 1.0);
        let layer = ui.text(Some(row), at, "", Alignment::CENTER, StyleRef::Default);
        ui.set_auto_scale(layer, true, false);
        ui.recompute();
        let top = ui.rect(bar).h;

        let (counts, values) = build_counts(ui, t, top);
        let (snap, assembly) = {
            let below = top + ui.rect(counts).h + (10.0 * s) as i32;
            let line = ui.style_height("GUIButton").unwrap_or(37);
            let rim = (12.0 * s).max(9.0) as i32;
            let size = [((250.0 * s) as i32).max(190), line * 2 + rim * 5 / 2];
            let at = Layout::abs(size[0], size[1]).offset((10.0 * s) as i32, below);
            let frame = ui.frame(Some(canvas), at, StyleRef::Named("InnerFrame"));
            let grid = { t.game_opt("subeditor.snaptogrid") }
                .unwrap_or_else(|| t.game("spriteeditor.snaptogrid"));
            let texts = [t.game("SaveItemAssembly"), grid];
            let mut y = rim;
            let buttons = texts.map(|text| {
                let at = Layout::abs(size[0] - 2 * rim, line)
                    .anchor(Anchor::TopCenter)
                    .offset(0, y);
                y += line + rim / 2;
                let id = ui.button(Some(frame), at, &text, Alignment::CENTER, StyleRef::Default);
                ui.set_auto_scale(id, true, false);
                id
            });
            ui.set_visible(frame, false);
            ((frame, buttons[1]), buttons[0])
        };
        let volume = {
            let width = ((300.0 * s) as i32).max(300);
            let at = Layout::abs(width, ((86.0 * s) as i32).max(85)).offset(0, top);
            let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIToolTip"));
            let lines = [0, 1].map(|_| {
                let at = Layout::abs(width - 24, 0).anchor(Anchor::TopCenter);
                let id = ui.text(Some(frame), at, " ", Alignment::TOP_LEFT, StyleRef::Default);
                ui.set_text_options(id, Some("SmallFont"), true, None);
                ui.set_text_padding(id, [0.0; 4]);
                id
            });
            ui.set_visible(frame, false);
            (frame, lines)
        };
        let (visibility, boxes, subs) = {
            // It ends above the entity menu and the button that opens it.
            let bottom = ui.rect(menu.frame()).y - (30.0 * s) as i32;
            build_visibility(ui, t, subcategories, bottom - top)
        };
        let (layers, layer_buttons) = build_layers(ui, t);
        let recent = {
            let frame = panel(ui, [0.1, 0.2], [200, 200]);
            let at = Layout::rel(0.9, 0.9).anchor(Anchor::Center);
            let list = ui.list_box(Some(frame), at, StyleRef::Default);
            (frame, list)
        };
        let history = {
            let frame = panel(ui, [0.15, 0.2], [200, 200]);
            let at = Layout::rel(0.925, 0.9).anchor(Anchor::Center);
            let list = ui.list_box(Some(frame), at, StyleRef::Default);
            let text = t.game("editor.undounavailable");
            let notice = ui.text(Some(frame), at, &text, Alignment::CENTER, StyleRef::Default);
            ui.set_text_options(notice, Some("SubHeadingFont"), true, None);
            ui.set_text_color(notice, Color::rgba(255, 165, 0, 255));
            ui.set_visible(notice, false);
            (frame, list, notice)
        };
        let mut screen = Self {
            bar,
            leave,
            open,
            save,
            test,
            panel_buttons: [
                (show, Panel::Visibility),
                (layers_button, Panel::Layers),
                (recent_button, Panel::Recent),
                (history_button, Panel::History),
            ],
            name,
            editing,
            wiring,
            waypoints,
            rotate,
            scale,
            layer,
            counts,
            values,
            snap,
            assembly,
            add,
            volume,
            panel: None,
            visibility: (visibility, boxes),
            subcategories: subs,
            layers,
            rows: Vec::new(),
            layer_buttons,
            recent,
            used: Vec::new(),
            history,
            steps: Vec::new(),
            menu,
            facts: Facts::default(),
        };
        screen.show_facts(ui, t, &Facts::default(), true);
        screen
    }

    fn frame_of(&self, panel: Panel) -> NodeId {
        match panel {
            Panel::Visibility => self.visibility.0,
            Panel::Layers => self.layers.0,
            Panel::Recent => self.recent.0,
            Panel::History => self.history.0,
        }
    }

    /// The buttons that open the panels: visibility, layers, used before, history.
    #[must_use]
    pub fn panel_button(&self, number: usize) -> NodeId {
        self.panel_buttons[number.min(3)].0
    }

    /// Where the panel of the counts ends.
    #[must_use]
    pub fn below_counts(&self, ui: &Ui) -> i32 {
        let r = ui.rect(self.counts);
        r.y + r.h + 10
    }

    /// The bar at the top.
    #[must_use]
    pub fn bar(&self) -> NodeId {
        self.bar
    }

    /// Opens a panel under its button, or closes it.
    fn toggle_panel(&mut self, ui: &mut Ui, panel: Panel, button: NodeId) {
        let was = self.panel.take();
        if let Some(open) = was {
            let frame = self.frame_of(open);
            ui.set_visible(frame, false);
        }
        if was != Some(panel) {
            let (counts, snap) = (ui.rect(self.counts), ui.rect(self.snap.0));
            let left = (counts.x + counts.w)
                .max(snap.x + snap.w)
                .max(ui.rect(button).x);
            let frame = self.frame_of(panel);
            let most = ui.screen().0 as i32 - ui.rect(frame).w;
            ui.set_offset(frame, [left.min(most.max(0)), ui.rect(self.bar).h]);
            ui.set_visible(frame, true);
            self.panel = Some(panel);
        }
    }

    /// The volumes of rooms stand to the right of everything at the left (§4.3).
    fn place_volumes(&self, ui: &mut Ui) {
        let open = self.panel.map(|p| self.frame_of(p));
        let parts = [
            Some(self.counts),
            Some(self.snap.0).filter(|s| ui.is_visible(*s)),
            open,
        ];
        let right = parts
            .into_iter()
            .flatten()
            .map(|id| ui.rect(id).right())
            .max();
        let top = ui.rect(self.bar).h;
        ui.set_offset(self.volume.0, [right.unwrap_or(0) + 8, top]);
    }

    /// The panels that stand beside each other; none may lie on another.
    #[must_use]
    pub fn panels(&self) -> Vec<NodeId> {
        let open = self.panel.map(|p| self.frame_of(p));
        let all = [self.counts, self.snap.0, self.volume.0, self.menu.frame()];
        all.into_iter().chain(open).collect()
    }

    /// The parts that stick out of their frames on purpose.
    #[must_use]
    pub fn free_parts(&self) -> Vec<NodeId> {
        // The menu slides out of the window at the bottom.
        vec![self.menu.toggle(), self.menu.frame()]
    }

    /// Notes that an entry was placed: it comes to the top of the used ones (§5.6).
    pub fn note_used(&mut self, ui: &mut Ui, entry: usize) {
        if let Some(place) = self.used.iter().position(|(_, e)| *e == entry) {
            let (node, _) = self.used.remove(place);
            ui.remove(node);
        }
        let name = self.menu.entry(entry).map(|e| e.name.clone());
        let content = ui.list_content(self.recent.1);
        let node = row_text(ui, content, &name.unwrap_or_default());
        ui.move_to_first(node);
        self.used.insert(0, (node, entry));
    }

    /// Shows what is so now; only what is different is made anew.
    pub fn set_facts(&mut self, ui: &mut Ui, t: &dyn MenuTexts, facts: &Facts) {
        if *facts != self.facts {
            self.show_facts(ui, t, facts, false);
        }
    }

    fn show_facts(&mut self, ui: &mut Ui, t: &dyn MenuTexts, facts: &Facts, all: bool) {
        let old = std::mem::replace(&mut self.facts, facts.clone());
        if all || old.name != facts.name {
            let name = if facts.name.is_empty() {
                t.game("unspecifiedsubfilename")
            } else {
                facts.name.clone()
            };
            ui.set_text_truncated(self.name, &name);
        }
        for (i, (&count, &limit)) in facts.counts.iter().zip(&LIMITS).enumerate() {
            let text = if i < 3 {
                count.to_string()
            } else {
                format!("{count}/{limit}")
            };
            ui.set_text(self.values[i], &text);
            ui.set_text_color(self.values[i], count_color(count, limit));
        }
        for (&id, &on) in self.visibility.1.iter().zip(&facts.shown) {
            ui.set_ticked(id, on);
        }
        for (id, name) in &self.subcategories.1 {
            let shown = facts.subcategories.iter().find(|(n, ..)| n == name);
            ui.set_ticked(*id, shown.is_none_or(|(_, _, on)| *on));
        }
        if all || old.layers != facts.layers {
            self.show_layers(ui);
        }
        let text = facts.layer.as_ref().map_or_else(String::new, |layer| {
            t.game("editor.layer.editinglayer")
                .replace("[layer]", layer)
        });
        ui.set_text(self.layer, &text);
        for (row, _, _, name) in &self.rows {
            ui.set_selected(*row, facts.layer.as_ref() == Some(name));
        }
        for button in &self.layer_buttons[1..] {
            ui.set_enabled(*button, facts.layer.is_some());
        }
        if all || old.history != facts.history {
            self.show_history(ui, t);
        }
        ui.set_visible(self.history.2, facts.wiring);
        ui.set_visible(self.history.1, !facts.wiring);
        ui.set_ticked(self.editing, !facts.wiring);
        ui.set_ticked(self.wiring, facts.wiring);
        ui.set_visible(self.snap.0, facts.selected && !facts.wiring);
        ui.set_visible(self.volume.0, facts.volumes.is_some());
        if let Some([total, selected]) = facts.volumes {
            let line = |key: &str, v: f32| format!("{}:\n{}", t.game(key), v as i64);
            ui.set_text(self.volume.1[0], &line("TotalHullVolume", total));
            let mut text = line("SelectedHullVolume", selected);
            if selected > 0.0 && total > 0.0 {
                // Matches original behaviour: the share of the volume that has to be ballast.
                let level = 0.07 * total / selected;
                let note = if level < 1.0 {
                    t.game("OptimalBallastLevel")
                        .replace("[value]", &format!("{level:.4}"))
                } else {
                    t.game("InsufficientBallast")
                };
                text = format!("{text} ({note})");
            }
            ui.set_text(self.volume.1[1], &text);
            // Both texts below each other, and a rim around them.
            let rim = 10;
            let heights = self.volume.1.map(|id| ui.fit_text_height(id));
            ui.set_offset(self.volume.1[0], [0, rim]);
            ui.set_offset(self.volume.1[1], [0, rim + heights[0] + rim / 2]);
            let width = ui.rect(self.volume.0).w;
            let wide = width - 24;
            ui.set_abs_size(
                self.volume.0,
                [width, heights[0] + heights[1] + rim * 5 / 2],
            );
            for (id, high) in self.volume.1.into_iter().zip(heights) {
                ui.set_abs_size(id, [wide, high]);
            }
        }
    }

    fn show_layers(&mut self, ui: &mut Ui) {
        for (row, ..) in self.rows.drain(..) {
            ui.remove(row);
        }
        let content = ui.list_content(self.layers.1);
        let height = ui.style_height("GUITickBox").unwrap_or(30) + 4;
        let width = ui.rect(content).w;
        for (name, shown, grouped) in &self.facts.layers {
            let at = Layout::abs(width, height);
            let row = ui.button(
                Some(content),
                at,
                "",
                Alignment::CENTER,
                StyleRef::Named("ListBoxElement"),
            );
            // A box in the middle of its column.
            let side = height - 4;
            let mut boxes = [COLUMNS[0] / 2.0, COLUMNS[0] + COLUMNS[1] / 2.0].map(|middle| {
                let x = (width as f32 * middle) as i32 - side / 2;
                let at = Layout::abs(side, side)
                    .anchor(Anchor::CenterLeft)
                    .offset(x, 0);
                ui.tick_box(Some(row), at, "", StyleRef::Default)
            });
            ui.set_ticked(boxes[0], *shown);
            ui.set_ticked(boxes[1], *grouped);
            let at = Layout::rel(COLUMNS[2], 1.0).anchor(Anchor::CenterRight);
            let text = ui.text(Some(row), at, "", Alignment::CENTER_LEFT, StyleRef::Default);
            ui.set_focusable(text, false);
            ui.recompute();
            ui.set_text_truncated(text, name);
            let [a, b] = std::mem::replace(&mut boxes, [row; 2]);
            self.rows.push((row, a, b, name.clone()));
        }
    }

    fn show_history(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        for (row, _) in self.steps.drain(..) {
            ui.remove(row);
        }
        let content = ui.list_content(self.history.1);
        let (names, done) = &self.facts.history;
        let first = (t.game("undo.beginning"), 0);
        let steps = names.iter().enumerate().map(|(i, n)| (n.clone(), i + 1));
        let all: Vec<(String, usize)> = std::iter::once(first).chain(steps).collect();
        for (text, number) in all.into_iter().rev() {
            let row = row_text(ui, content, &text);
            let tip = if number == 0 {
                t.game("undo.beginningtooltip")
            } else {
                text
            };
            ui.set_tooltip(row, Some(tip));
            if number == *done {
                ui.set_text_color(row, Color::rgba(0, 200, 80, 255));
            }
            self.steps.push((row, number));
        }
    }

    /// One frame: what the player wants.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
        dt: f32,
    ) -> Vec<Action> {
        let mut out = Vec::new();
        self.place_volumes(ui);
        let placed = self.menu.update(ui, events, t, !self.facts.wiring, dt);
        out.extend(placed.map(Action::Place));
        let name_of = |id: NodeId| self.rows.iter().find(|r| r.0 == id).map(|r| r.3.clone());
        let mut toggled = None;
        for event in events {
            match event {
                UiEvent::Clicked(id) => {
                    let one = [
                        (self.leave, Action::Leave),
                        (self.open, Action::Open),
                        (self.save, Action::Save),
                        (self.test, Action::Test),
                        (self.waypoints, Action::Waypoints),
                        (self.snap.1, Action::Snap),
                        (self.assembly, Action::SaveAssembly),
                        (self.layer_buttons[0], Action::NewLayer),
                    ];
                    out.extend(one.into_iter().find(|(n, _)| n == id).map(|(_, a)| a));
                    toggled = { self.panel_buttons.iter() }
                        .find(|(b, _)| b == id)
                        .map(|(b, p)| (*p, *b))
                        .or(toggled);
                    if let Some(layer) = self.facts.layer.clone() {
                        let [_, delete, rename, select] = self.layer_buttons;
                        if *id == delete {
                            out.push(Action::DeleteLayer(layer));
                        } else if *id == rename {
                            out.push(Action::RenameLayer(layer));
                        } else if *id == select {
                            out.push(Action::SelectLayer(layer));
                        }
                    }
                    if let Some(name) = name_of(*id) {
                        let chosen = Some(name).filter(|n| self.facts.layer.as_ref() != Some(n));
                        out.push(Action::UseLayer(chosen));
                    }
                }
                UiEvent::Toggled(id, on) => {
                    let switch = self.visibility.1.iter().position(|n| n == id);
                    out.extend(switch.map(|i| Action::Show(i, *on)));
                    let subs = &self.subcategories.1;
                    let sub = subs.iter().find(|(n, _)| n == id);
                    out.extend(sub.map(|(_, n)| Action::ShowSubcategory(n.clone(), *on)));
                    for (_, shown, grouped, name) in &self.rows {
                        if id == shown {
                            out.push(Action::ShowLayer(name.clone(), *on));
                        } else if id == grouped {
                            out.push(Action::GroupLayer(name.clone(), *on));
                        }
                    }
                    if *id == self.editing || *id == self.wiring {
                        out.push(Action::Wiring(*id == self.wiring && *on));
                    }
                    if *id == self.rotate || *id == self.scale {
                        let (rotate, scale) = (ui.ticked(self.rotate), ui.ticked(self.scale));
                        out.push(Action::Tools { rotate, scale });
                    }
                }
                UiEvent::Chosen(id, i) if *id == self.add => out.push(Action::AddSubmarine(*i)),
                UiEvent::SelectionChanged(id) if *id == self.recent.1 => {
                    let chosen = ui.list_selection(*id);
                    let used = self.used.iter().find(|(n, _)| chosen.contains(n));
                    if let Some((_, entry)) = used {
                        out.push(Action::Place(*entry));
                        ui.push_sound(UiSound::PickItem);
                    }
                    ui.set_list_selection(self.recent.1, &[]);
                }
                UiEvent::SelectionChanged(id) if *id == self.history.1 => {
                    let chosen = ui.list_selection(*id);
                    let step = self.steps.iter().find(|(n, _)| chosen.contains(n));
                    out.extend(step.map(|(_, number)| Action::Jump(*number)));
                    ui.set_list_selection(self.history.1, &[]);
                }
                _ => {}
            }
        }
        if let Some((panel, button)) = toggled {
            self.toggle_panel(ui, panel, button);
        }
        out
    }

    /// Draws a part that is no control of the toolkit.
    pub fn draw_part(&self, ui: &mut Ui, id: NodeId, list: &mut UiDrawList) {
        self.menu.draw_part(ui, id, list);
    }
}

/// Green, orange towards the limit, red above it (§4.2).
fn count_color(count: usize, limit: usize) -> Color {
    let (green, orange) = ([0, 200, 80], [255, 165, 0]);
    if count > limit {
        return Color::rgba(243, 86, 86, 255);
    }
    let part = count as f32 / limit as f32;
    let mix = |i: usize| {
        let (a, b) = (green[i] as f32, orange[i] as f32);
        (a + (b - a) * part) as u8
    };
    Color::rgba(mix(0), mix(1), mix(2), 255)
}

/// A line of a list with a text that may be cut.
fn row_text(ui: &mut Ui, content: NodeId, text: &str) -> NodeId {
    let height = (20.0 * ui.scale().scale).max(18.0) as i32;
    let width = ui.rect(content).w;
    let at = Layout::abs(width, height);
    let row = ui.text(
        Some(content),
        at,
        "",
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(row, Some("SmallFont"), false, None);
    ui.set_focusable(row, true);
    ui.recompute();
    ui.set_text_truncated(row, text);
    row
}

fn build_counts(ui: &mut Ui, t: &dyn MenuTexts, top: i32) -> (NodeId, Vec<NodeId>) {
    let s = ui.scale().scale;
    let canvas = ui.canvas();
    let height = (24.0 * s).max(20.0) as i32;
    let labels = COUNTS.map(|key| t.game(key));
    // Wide enough for the longest label and a number beside it.
    let mut widest = 0.0_f32;
    if let Some(font) = ui.font("SmallFont") {
        for label in &labels {
            let width = ui
                .text_renderer()
                .measure(&font, label)
                .unwrap_or_default()
                .0;
            widest = widest.max(width);
        }
    }
    let number = ui.font("Font").map_or(0.0, |font| {
        let size = ui
            .text_renderer()
            .measure(&font, "0000/000")
            .unwrap_or_default();
        size.0
    });
    let widths = [widest + 10.0, number + 10.0].map(|w| w as i32);
    let pad = (6.0 * s) as i32;
    let width = (widths[0] + widths[1] + 2 * pad).max(170);
    let at = Layout::abs(width, height * COUNTS.len() as i32 + 2 * pad).offset(0, top);
    let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
    let mut values = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        let y = pad + i as i32 * height;
        let at = Layout::abs(widths[0], height).offset(pad, y);
        let id = ui.text(
            Some(frame),
            at,
            label,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(id, Some("SmallFont"), false, None);
        ui.set_auto_scale(id, true, false);
        let at = Layout::abs(widths[1], height)
            .anchor(Anchor::TopRight)
            .offset(pad, y);
        let id = ui.text(
            Some(frame),
            at,
            "",
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_auto_scale(id, true, false);
        values.push(id);
    }
    (frame, values)
}

type Boxes = (NodeId, Vec<(NodeId, String)>);

/// `most`: the height there is for it.
fn build_visibility(
    ui: &mut Ui,
    t: &dyn MenuTexts,
    subcategories: &[(String, String, bool)],
    most: i32,
) -> (NodeId, Vec<NodeId>, Boxes) {
    let s = ui.scale().scale;
    let line = ui.style_height("GUITickBox").unwrap_or(30);
    let rim = (12.0 * s).max(9.0) as i32;
    let rows = SWITCHES.len() as i32 + 1;
    // The list takes what is left, but not more than ten of its rows.
    let list_height = (most - rows * line - 2 * rim).clamp(2 * line, 10 * line);
    let width = ((288.0 * s) as i32).max(220);
    let size = [width, rows * line + list_height + 2 * rim];
    let canvas = ui.canvas();
    let at = Layout::abs(size[0], size[1]);
    let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
    let inner = width - 2 * rim;
    let label = |ui: &mut Ui, parent: NodeId, at: Layout, text: &str, font: &'static str| {
        let id = ui.tick_box(Some(parent), at, text, StyleRef::Default);
        if let Some(label) = ui.tick_box_label(id) {
            ui.set_text_options(label, Some(font), false, None);
            ui.set_auto_scale(label, true, false);
        }
        id
    };
    let mut y = rim;
    let mut boxes = Vec::new();
    for key in SWITCHES {
        let at = Layout::abs(inner, line).offset(rim, y);
        boxes.push(label(ui, frame, at, &t.game(key), "Font"));
        y += line;
    }
    let at = Layout::abs(inner, line).offset(rim, y);
    let title = t.game("subcategories");
    let title = ui.text(
        Some(frame),
        at,
        &title,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(title, Some("SubHeadingFont"), false, None);
    let at = Layout::abs(inner, list_height).offset(rim, y + line);
    let list = ui.list_box(Some(frame), at, StyleRef::Default);
    ui.recompute();
    let content = ui.list_content(list);
    let wide = ui.rect(content).w;
    let subs = { subcategories.iter() }
        .map(|(key, name, _)| {
            let at = Layout::abs(wide, line);
            (label(ui, content, at, name, "SmallFont"), key.clone())
        })
        .collect();
    ui.set_visible(frame, false);
    (frame, boxes, (list, subs))
}

/// The parts of the width that the columns of the layers have.
const COLUMNS: [f32; 3] = [0.25, 0.31, 0.44];

fn build_layers(ui: &mut Ui, t: &dyn MenuTexts) -> ((NodeId, NodeId), [NodeId; 4]) {
    let s = ui.scale().scale;
    let (button, line) = (
        ui.style_height("GUIButton").unwrap_or(37),
        ui.style_height("GUITickBox").unwrap_or(30),
    );
    let rim = (14.0 * s).max(10.0) as i32;
    let size = [((480.0 * s) as i32).max(340), ((430.0 * s) as i32).max(320)];
    let canvas = ui.canvas();
    let at = Layout::abs(size[0], size[1]);
    let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
    let inner = size[0] - 2 * rim;
    let gap = (6.0 * s).max(4.0) as i32;
    let high = size[1] - 2 * rim - line - 2 * (button + gap);
    let at = Layout::abs(inner, high).offset(rim, rim + line);
    let list = ui.list_box(Some(frame), at, StyleRef::Default);
    ui.set_list_scroll_always(list, true);
    ui.recompute();
    // The titles stand over the columns, whatever the list keeps for its scroll bar.
    let (at_list, content) = (ui.rect(frame), ui.list_content(list));
    let content = ui.rect(content);
    let mut x = (content.x - at_list.x) as f32;
    for (part, key) in COLUMNS.into_iter().zip([
        "editor.layer.headervisible",
        "editor.layer.headerlink",
        "name",
    ]) {
        let wide = content.w as f32 * part;
        let at = Layout::abs(wide as i32, line).offset(x as i32, rim);
        x += wide;
        let text = t.game(key);
        let align = if key == "name" {
            Alignment::CENTER_LEFT
        } else {
            Alignment::CENTER
        };
        let id = ui.text(Some(frame), at, &text, align, StyleRef::Default);
        ui.set_text_options(id, Some("SmallFont"), false, None);
        ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
        ui.set_auto_scale(id, true, false);
        ui.set_tooltip(id, Some(text));
    }
    let half = (inner - gap) / 2;
    let mut buttons = Vec::new();
    for (i, key) in [
        "editor.layer.newlayer",
        "editor.layer.deletelayer",
        "editor.layer.renamelayer",
        "editor.layer.selectlayer",
    ]
    .iter()
    .enumerate()
    {
        let (column, row) = ((i % 2) as i32, (i / 2) as i32);
        let y = rim + line + high + gap + row * (button + gap);
        let at = Layout::abs(half, button).offset(rim + column * (half + gap), y);
        let style = StyleRef::Named("GUIButtonFreeScale");
        let id = ui.button(Some(frame), at, &t.game(key), Alignment::CENTER, style);
        ui.set_text_padding_of_label(id, [5.0, 0.0, 5.0, 0.0]);
        ui.set_auto_scale(id, true, false);
        buttons.push(id);
    }
    ui.set_visible(frame, false);
    let buttons = [buttons[0], buttons[1], buttons[2], buttons[3]];
    ((frame, list), buttons)
}
