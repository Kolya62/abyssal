// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The screen of the character editor: the panels at the left and at the
//! right, and the controls of the mode between them.
//! Rules: `docs/specs/character-editor/01-screen.md` §6, §7. Like the submarine editor's it knows nothing of the
//! character: the client tells it what to show ([`Facts`]) and does what the player wants ([`Action`]).

use crate::color::Color;
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// What the player wants.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// A switch of the Show panel, by its number in [`SHOW`].
    Show(usize, bool),
    /// A mode, by its number in [`MODES`], or none.
    Mode(Option<usize>),
    /// A switch of the options, by its number in [`OPTIONS`].
    Option(usize, bool),
    /// A switch of the sheet or the limbs, by its number in [`SHEET`].
    Sheet(usize, bool),
    /// The size of the sheet, from 0 to 1.
    Zoom(f32),
    /// Another species, by its number in the list.
    Species(usize),
    /// The species before or after this one.
    Step(i32),
    /// Another animation, by its number in the list.
    Animation(usize),
    /// The textures from the disk again.
    ReloadTextures,
    /// The body anew from its values.
    Recreate,
    /// Everything into its files.
    SaveAll,
    /// Everything from its files again.
    Reset,
    /// A copy of the character in a package of its own.
    Copy,
    /// The selected limbs or joints are not wanted.
    Delete,
    /// A copy of the selected limb.
    Duplicate,
}

/// The switches of the Show panel: the keys of their texts, and the keys that turn them.
pub const SHOW: [(&str, &str); 7] = [
    ("charactereditor.showparameters", "F1"),
    ("charactereditor.showspritesheet", "T"),
    ("charactereditor.showcolliders", "C"),
    ("charactereditor.editiktargets", "I"),
    ("charactereditor.drawskeleton", "N"),
    ("charactereditor.enablelights", "L"),
    ("charactereditor.drawdamagemodifiers", "M"),
];
/// The modes.
pub const MODES: [&str; 5] = [
    "charactereditor.editcharacter",
    "charactereditor.editragdoll",
    "charactereditor.editlimbs",
    "charactereditor.editjoints",
    "charactereditor.editanimations",
];
/// The options.
pub const OPTIONS: [&str; 5] = [
    "charactereditor.freeze",
    "charactereditor.autofreeze",
    "charactereditor.limbpairediting",
    "charactereditor.automove",
    "charactereditor.followcursor",
];
/// The switches of the sheet and the limbs.
pub const SHEET: [&str; 5] = [
    "charactereditor.lockspriteorigin",
    "charactereditor.lockspriteposition",
    "charactereditor.lockspritesize",
    "charactereditor.adjustcollider",
    "charactereditor.onlyshowselectedlimbs",
];

/// What the screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// The switches of the Show panel.
    pub show: [bool; 7],
    /// The mode.
    pub mode: Option<usize>,
    /// The options, and whether pairs of limbs can be edited.
    pub options: [bool; 5],
    /// It has pairs of limbs.
    pub pairs: bool,
    /// The switches of the sheet.
    pub sheet: [bool; 5],
    /// The size of the sheet, from 0 to 1.
    pub zoom: f32,
    /// The names of the species.
    pub species: Vec<String>,
    /// The one that is shown.
    pub current: Option<usize>,
    /// The names of its animations.
    pub animations: Vec<String>,
    /// The one that is shown.
    pub animation: Option<usize>,
    /// The mass of the whole body.
    pub mass: f32,
    /// Something is selected: a limb, or a joint.
    pub selected: [bool; 2],
}

/// A panel that can be pushed out of the window.
#[derive(Debug)]
struct Panel {
    frame: NodeId,
    toggle: NodeId,
    /// It is at the left.
    left: bool,
    open: bool,
    /// From 0, away, to 1, there.
    state: f32,
    /// Its place when it is there.
    place: [i32; 2],
}

/// The panels: those that show, that choose the mode and the tools at the left, then the character, the options
/// and the files at the right. These are the lowest of either side.
const TOOLS: usize = 2;
const FILES: usize = 5;

/// The screen.
#[derive(Debug)]
pub struct CharacterEditorUi {
    panels: [Panel; 6],
    show: Vec<NodeId>,
    modes: Vec<NodeId>,
    options: Vec<NodeId>,
    species: NodeId,
    steps: [NodeId; 2],
    mass: NodeId,
    buttons: Vec<(NodeId, Action)>,
    /// The controls of the sheet: their frame, the slider, the switches.
    sheet: (NodeId, NodeId, Vec<NodeId>),
    /// The choice of an animation: its frame and the list.
    animation: (NodeId, NodeId),
    /// The buttons for limbs and joints: their frame, and both.
    limbs: (NodeId, NodeId, NodeId),
    facts: Facts,
    /// The screen's width that the parameters take at the right.
    covered: i32,
}

/// The heights and the width of everything, for this size of the window.
struct Sizes {
    width: i32,
    line: i32,
    title: i32,
    button: i32,
    rim: i32,
    gap: i32,
}

impl Sizes {
    fn of(ui: &Ui) -> Self {
        let s = ui.scale().scale;
        Self {
            width: ((ui.screen().0 as f32 * 0.15) as i32)
                .max((250.0 * s) as i32)
                .max(210),
            line: ui
                .style_height("GUITickBox")
                .unwrap_or(20)
                .max((26.0 * s) as i32),
            title: (40.0 * s).max(28.0) as i32,
            button: (28.0 * s).max(20.0) as i32,
            rim: (14.0 * s).max(10.0) as i32,
            gap: (8.0 * s).max(5.0) as i32,
        }
    }
}

/// A frame at one of the sides with a list of rows in it.
struct Side<'a> {
    ui: &'a mut Ui,
    sizes: &'a Sizes,
    frame: NodeId,
    y: i32,
}

impl Side<'_> {
    fn new<'a>(ui: &'a mut Ui, sizes: &'a Sizes, high: i32) -> Side<'a> {
        let canvas = ui.canvas();
        let at = Layout::abs(sizes.width, high + 2 * sizes.rim);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
        Side {
            y: sizes.rim,
            ui,
            sizes,
            frame,
        }
    }

    fn at(&mut self, high: i32) -> Layout {
        let at = Layout::abs(self.sizes.width - 2 * self.sizes.rim, high)
            .anchor(Anchor::TopCenter)
            .offset(0, self.y);
        self.y += high;
        at
    }

    fn title(&mut self, text: &str) {
        let at = self.at(self.sizes.title);
        let id = self.ui.text(
            Some(self.frame),
            at,
            text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        self.ui.set_text_options(id, Some("LargeFont"), false, None);
        self.ui.set_text_padding(id, [0.0; 4]);
        self.ui.set_auto_scale(id, true, true);
    }

    fn tick(&mut self, text: &str) -> NodeId {
        let at = self.at(self.sizes.line);
        let id = self
            .ui
            .tick_box(Some(self.frame), at, text, StyleRef::Default);
        if let Some(label) = self.ui.tick_box_label(id) {
            self.ui.set_auto_scale(label, true, false);
        }
        id
    }

    fn button(&mut self, text: &str) -> NodeId {
        let at = self.at(self.sizes.button);
        let style = StyleRef::Named("GUIButtonSmall");
        let id = self
            .ui
            .button(Some(self.frame), at, text, Alignment::CENTER, style);
        self.ui.set_text_padding_of_label(id, [4.0, 0.0, 4.0, 0.0]);
        self.ui.set_auto_scale(id, true, false);
        self.y += 2;
        id
    }
}

impl CharacterEditorUi {
    /// Builds the screen.
    pub fn new(ui: &mut Ui, t: &dyn MenuTexts, facts: &Facts) -> Self {
        let sizes = Sizes::of(ui);
        let mut buttons = Vec::new();
        let ticks = |ui: &mut Ui, title: &str, keys: &[(&str, &str)]| {
            let mut side = Side::new(ui, &sizes, sizes.title + keys.len() as i32 * sizes.line);
            side.title(&t.game(title));
            let all: Vec<NodeId> = { keys.iter() }
                .map(|(key, short)| {
                    let id = side.tick(&t.game(key));
                    if !short.is_empty() {
                        side.ui
                            .set_tooltip(id, Some(format!("{}\n{short}", t.game(key))));
                    }
                    id
                })
                .collect();
            (side.frame, all)
        };
        let (show_frame, show) = ticks(ui, "charactereditor.minormodestitle", &SHOW);
        let numbers = ["1", "2", "3", "4", "5"];
        let modes: Vec<(&str, &str)> = MODES.into_iter().zip(numbers).collect();
        let (edit_frame, modes) = ticks(ui, "charactereditor.modespanel", &modes);
        let options = OPTIONS.map(|key| (key, ""));
        let (option_frame, options) = ticks(ui, "charactereditor.optionspanel", &options);

        let tools = {
            let mut side = Side::new(ui, &sizes, 2 * (sizes.button + 2));
            let all = [
                ("charactereditor.reloadtextures", "", Action::ReloadTextures),
                (
                    "charactereditor.recreateragdoll",
                    "charactereditor.recreateragdolltooltip",
                    Action::Recreate,
                ),
            ];
            for (key, tip, action) in all {
                let id = side.button(&t.game(key));
                side.ui.set_tooltip(id, t.game_opt(tip));
                buttons.push((id, action));
            }
            side.frame
        };

        let drop = ui.style_height("GUIDropDown").unwrap_or(30);
        let (character, species, steps) = {
            let mut side = Side::new(
                ui,
                &sizes,
                sizes.title + drop + 2 * sizes.gap + sizes.button,
            );
            side.title(&t.game("charactereditor.characterpanel"));
            let at = side.at(drop);
            let list = side.ui.drop_down(
                Some(side.frame),
                at,
                &facts.species,
                facts.current,
                StyleRef::Default,
            );
            side.ui.set_drop_down_list_size(list, 1.0, 12);
            side.y += sizes.gap;
            let half = (sizes.width - 2 * sizes.rim - sizes.gap) / 2;
            let texts = [
                "charactereditor.previouscharacter",
                "charactereditor.nextcharacter",
            ];
            let mut x = sizes.rim;
            let steps = texts.map(|key| {
                let at = Layout::abs(half, sizes.button).offset(x, side.y);
                x += half + sizes.gap;
                let style = StyleRef::Named("GUIButtonSmall");
                let id =
                    side.ui
                        .button(Some(side.frame), at, &t.game(key), Alignment::CENTER, style);
                side.ui.set_text_padding_of_label(id, [3.0, 0.0, 3.0, 0.0]);
                side.ui.set_auto_scale(id, true, false);
                id
            });
            (side.frame, list, steps)
        };

        let files = {
            let some = [
                (
                    "editor.saveall",
                    Some(Color::rgba(155, 213, 163, 255)),
                    Action::SaveAll,
                ),
                (
                    "charactereditor.resetbutton",
                    Some(Color::rgba(245, 105, 105, 255)),
                    Action::Reset,
                ),
                ("charactereditor.copycharacter", None, Action::Copy),
            ];
            let mut side = Side::new(
                ui,
                &sizes,
                sizes.title + 3 * (sizes.button + 2) + 2 * sizes.gap,
            );
            side.title(&t.game("charactereditor.fileeditpanel"));
            for (i, (key, color, action)) in some.into_iter().enumerate() {
                if i > 0 {
                    side.y += sizes.gap;
                }
                let id = side.button(&t.game(key));
                if let Some(color) = color {
                    side.ui.set_normal_button_color(id, color);
                }
                side.ui
                    .set_tooltip(id, t.game_opt(&format!("{key}tooltip")));
                buttons.push((id, action));
            }
            side.frame
        };

        let canvas = ui.canvas();
        let mass = {
            let at = Layout::abs(sizes.width, sizes.line).anchor(Anchor::TopRight);
            let id = ui.text(Some(canvas), at, " ", Alignment::CENTER, StyleRef::Default);
            ui.set_auto_scale(id, true, false);
            id
        };
        let sheet = Self::build_sheet(ui, t, &sizes);
        let animation = Self::build_animation(ui, t, &sizes, facts);
        let limbs = Self::build_limbs(ui, t, &sizes, &mut buttons);

        let frames = [
            show_frame,
            edit_frame,
            tools,
            character,
            option_frame,
            files,
        ];
        let panels = Self::stand(ui, frames, &sizes);
        let mut screen = Self {
            panels,
            show,
            modes,
            options,
            species,
            steps,
            mass,
            buttons,
            sheet,
            animation,
            limbs,
            facts: facts.clone(),
            covered: 0,
        };
        screen.show_facts(ui, t);
        screen
    }

    /// Puts the panels above each other at both sides, from the bottom up, with a button beside each.
    fn stand(ui: &mut Ui, frames: [NodeId; 6], sizes: &Sizes) -> [Panel; 6] {
        ui.recompute();
        let (w, h) = (ui.screen().0 as i32, ui.screen().1 as i32);
        let wide = (sizes.width as f32 * 0.08) as i32;
        let below = |ui: &Ui, i: usize| -> i32 {
            let last = if i <= TOOLS { TOOLS } else { FILES };
            (i..=last).map(|k| ui.rect(frames[k]).h + sizes.gap).sum()
        };
        let place = [0, 1, 2, 3, 4, 5].map(|i| {
            let left = i <= TOOLS;
            let x = if left { 0 } else { w - sizes.width };
            [x, h - below(ui, i)]
        });
        let mut i = 0;
        frames.map(|frame| {
            let left = i <= TOOLS;
            let high = ui.rect(frame).h;
            let (a, b) = if left {
                (Anchor::CenterRight, Anchor::CenterLeft)
            } else {
                (Anchor::CenterLeft, Anchor::CenterRight)
            };
            let at = Layout::abs(wide.max(14), high * 9 / 10).anchor(a).pivot(b);
            let style = StyleRef::Named("UIToggleButton");
            let toggle = ui.button(Some(frame), at, "", Alignment::CENTER, style);
            ui.set_offset(frame, place[i]);
            ui.set_flip_horizontal(toggle, !left);
            let panel = Panel {
                frame,
                toggle,
                left,
                open: true,
                state: 1.0,
                place: place[i],
            };
            i += 1;
            panel
        })
    }

    fn build_sheet(ui: &mut Ui, t: &dyn MenuTexts, sizes: &Sizes) -> (NodeId, NodeId, Vec<NodeId>) {
        let canvas = ui.canvas();
        let wide = sizes.width * 5 / 4;
        let rows = SHEET.len() as i32 + 2;
        let high = rows * sizes.line + sizes.rim;
        // Beside the panels at the left, at the bottom.
        let x = sizes.width + sizes.width / 8;
        let at = Layout::abs(wide, high)
            .anchor(Anchor::BottomLeft)
            .offset(x, sizes.gap);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("InnerFrame"));
        let inner = wide - sizes.rim;
        let mut y = sizes.rim / 2;
        let mut row = || {
            let at = Layout::abs(inner, sizes.line)
                .anchor(Anchor::TopCenter)
                .offset(0, y);
            y += sizes.line;
            at
        };
        let text = format!("{}:", t.game("charactereditor.spritesheetzoom"));
        let id = ui.text(
            Some(frame),
            row(),
            &text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_padding(id, [2.0, 0.0, 2.0, 0.0]);
        ui.set_auto_scale(id, true, false);
        let slider = ui.scroll_bar(
            Some(frame),
            row(),
            StyleRef::Named("GUISlider"),
            true,
            0.2,
            0.01,
        );
        let ticks = SHEET.map(|key| {
            let id = ui.tick_box(Some(frame), row(), &t.game(key), StyleRef::Default);
            if let Some(label) = ui.tick_box_label(id) {
                ui.set_auto_scale(label, true, false);
            }
            id
        });
        ui.set_visible(frame, false);
        (frame, slider, ticks.to_vec())
    }

    fn build_animation(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        sizes: &Sizes,
        facts: &Facts,
    ) -> (NodeId, NodeId) {
        let canvas = ui.canvas();
        let drop = ui.style_height("GUIDropDown").unwrap_or(30);
        let wide = sizes.width * 2;
        let at = Layout::abs(wide, drop + sizes.rim)
            .anchor(Anchor::TopCenter)
            .offset(0, sizes.gap);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("InnerFrame"));
        let half = wide / 2 - sizes.rim;
        let at = Layout::abs(half, drop)
            .anchor(Anchor::CenterLeft)
            .offset(sizes.rim / 2, 0);
        let text = t.game("charactereditor.selectedanimation");
        let id = ui.text(
            Some(frame),
            at,
            &text,
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_auto_scale(id, true, false);
        let at = Layout::abs(half, drop)
            .anchor(Anchor::CenterRight)
            .offset(sizes.rim / 2, 0);
        let list = ui.drop_down(
            Some(frame),
            at,
            &facts.animations,
            facts.animation,
            StyleRef::Default,
        );
        ui.set_drop_down_list_size(list, 1.0, 5);
        ui.set_visible(frame, false);
        (frame, list)
    }

    fn build_limbs(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        sizes: &Sizes,
        buttons: &mut Vec<(NodeId, Action)>,
    ) -> (NodeId, NodeId, NodeId) {
        let canvas = ui.canvas();
        let high = 2 * (sizes.button + 2) + sizes.rim;
        let at = Layout::abs(sizes.width, high)
            .anchor(Anchor::BottomCenter)
            .offset(0, sizes.gap);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("InnerFrame"));
        let some = [
            ("charactereditor.deleteselected", Action::Delete),
            ("charactereditor.duplicatelimb", Action::Duplicate),
        ];
        let mut y = sizes.rim / 2;
        let made = some.map(|(key, action)| {
            let at = Layout::abs(sizes.width - sizes.rim, sizes.button)
                .anchor(Anchor::TopCenter)
                .offset(0, y);
            y += sizes.button + 2;
            let style = StyleRef::Named("GUIButtonSmall");
            let id = ui.button(Some(frame), at, &t.game(key), Alignment::CENTER, style);
            ui.set_auto_scale(id, true, false);
            buttons.push((id, action));
            id
        });
        ui.set_visible(frame, false);
        (frame, made[0], made[1])
    }

    /// Where the panels at the left end, with the buttons beside them.
    #[must_use]
    pub fn left_edge(&self, ui: &Ui) -> i32 {
        let left = self.panels.iter().filter(|p| p.left);
        left.map(|p| ui.rect(p.toggle).right())
            .max()
            .unwrap_or(0)
            .max(0)
    }

    /// The frame with the controls of the sheet.
    #[must_use]
    pub fn sheet_controls(&self) -> NodeId {
        self.sheet.0
    }

    /// The room the parameters take at the right: they lie over the panels there.
    pub fn cover(&mut self, ui: &mut Ui, wide: i32) {
        if self.covered == wide {
            return;
        }
        self.covered = wide;
        for panel in self.panels.iter().filter(|p| !p.left) {
            ui.set_visible(panel.frame, wide == 0);
        }
        ui.set_visible(self.mass, wide == 0);
        self.arrange(ui);
    }

    /// What stands in the middle stands in the middle of what is free.
    fn arrange(&self, ui: &mut Ui) {
        let screen = ui.screen().0 as i32;
        let right = if self.covered > 0 {
            screen - self.covered
        } else {
            screen - ui.rect(self.panels[FILES].frame).w
        };
        let left = ui.rect(self.sheet.0).right();
        let y = 8;
        // Between the controls of the sheet and the panels at the right.
        let wide = ui.rect(self.limbs.0).w;
        let middle = (left + right) / 2 - screen / 2;
        let most = right - wide / 2 - screen / 2 - y;
        ui.set_offset(self.limbs.0, [middle.min(most), y]);
        let wide = ui.rect(self.animation.0).w;
        let free = self.left_edge(ui);
        let middle = (free + right) / 2 - screen / 2;
        ui.set_offset(
            self.animation.0,
            [middle.min(right - wide / 2 - screen / 2), y],
        );
    }

    /// The parts that stick out of their frames on purpose: the buttons beside the panels.
    #[must_use]
    pub fn free_parts(&self) -> Vec<NodeId> {
        self.panels.iter().map(|p| p.toggle).collect()
    }

    /// The parts that stand beside each other; none may lie on another.
    #[must_use]
    pub fn parts(&self) -> Vec<NodeId> {
        let middle = [self.sheet.0, self.animation.0, self.limbs.0, self.mass];
        self.panels.iter().map(|p| p.frame).chain(middle).collect()
    }

    /// Shows what is so now.
    pub fn set_facts(&mut self, ui: &mut Ui, t: &dyn MenuTexts, facts: &Facts) {
        if *facts != self.facts {
            self.facts = facts.clone();
            self.show_facts(ui, t);
        }
    }

    fn show_facts(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        let f = &self.facts;
        for (&id, on) in self.show.iter().zip(f.show) {
            ui.set_ticked(id, on);
        }
        for (i, &id) in self.modes.iter().enumerate() {
            ui.set_ticked(id, f.mode == Some(i));
        }
        for (&id, on) in self.options.iter().zip(f.options) {
            ui.set_ticked(id, on);
        }
        ui.set_enabled(self.options[2], f.pairs);
        for (&id, on) in self.sheet.2.iter().zip(f.sheet) {
            ui.set_ticked(id, on);
        }
        if !ui.scroll_dragging(self.sheet.1) {
            ui.set_scroll_value(self.sheet.1, f.zoom);
        }
        if let Some(i) = f
            .current
            .filter(|i| ui.drop_down_selected(self.species) != Some(*i))
        {
            ui.select_drop_down(self.species, i);
        }
        if let Some(i) = f
            .animation
            .filter(|i| ui.drop_down_selected(self.animation.1) != Some(*i))
        {
            ui.select_drop_down(self.animation.1, i);
        }
        let mass =
            { t.game("charactereditor.totalmass") }.replace("[mass]", &format!("{:.0}", f.mass));
        ui.set_text(self.mass, &mass);
        ui.set_visible(self.sheet.0, f.show[1]);
        ui.set_visible(self.animation.0, f.mode == Some(4));
        ui.set_visible(self.limbs.0, matches!(f.mode, Some(2 | 3)));
        ui.set_enabled(self.limbs.1, f.selected.contains(&true));
        ui.set_enabled(self.limbs.2, f.selected[0]);
        self.arrange(ui);
    }

    /// One frame: what the player wants.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent], dt: f32) -> Vec<Action> {
        let mut out = Vec::new();
        let at = |all: &[NodeId], id: &NodeId| all.iter().position(|n| n == id);
        for event in events {
            match event {
                UiEvent::Clicked(id) => {
                    let one = self.buttons.iter().find(|(n, _)| n == id);
                    out.extend(one.map(|(_, a)| a.clone()));
                    out.extend(
                        at(&self.steps, id).map(|i| Action::Step(if i == 0 { -1 } else { 1 })),
                    );
                    if let Some(p) = self.panels.iter_mut().find(|p| p.toggle == *id) {
                        p.open = !p.open;
                        ui.set_flip_horizontal(p.toggle, p.left != p.open);
                    }
                }
                UiEvent::Toggled(id, on) => {
                    out.extend(at(&self.show, id).map(|i| Action::Show(i, *on)));
                    out.extend(at(&self.modes, id).map(|i| Action::Mode(on.then_some(i))));
                    out.extend(at(&self.options, id).map(|i| Action::Option(i, *on)));
                    out.extend(at(&self.sheet.2, id).map(|i| Action::Sheet(i, *on)));
                }
                UiEvent::Moved(id, value) if *id == self.sheet.1 => out.push(Action::Zoom(*value)),
                UiEvent::Chosen(id, i) if *id == self.species && self.facts.current != Some(*i) => {
                    out.push(Action::Species(*i));
                }
                UiEvent::Chosen(id, i)
                    if *id == self.animation.1 && self.facts.animation != Some(*i) =>
                {
                    out.push(Action::Animation(*i));
                }
                _ => {}
            }
        }
        for p in &mut self.panels {
            let aim = f32::from(u8::from(p.open));
            if (p.state - aim).abs() < f32::EPSILON {
                continue;
            }
            let step = 5.0 * dt;
            p.state = if p.open {
                (p.state + step).min(1.0)
            } else {
                (p.state - step).max(0.0)
            };
            let smooth = p.state * p.state * (3.0 - 2.0 * p.state);
            let away = ((1.0 - smooth) * ui.rect(p.frame).w as f32) as i32;
            let x = if p.left {
                p.place[0] - away
            } else {
                p.place[0] + away
            };
            ui.set_offset(p.frame, [x, p.place[1]]);
        }
        out
    }

    /// Takes the screen away.
    pub fn close(self, ui: &mut Ui) {
        for id in self.parts() {
            ui.remove(id);
        }
    }
}
