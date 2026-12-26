// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Shows the windows scripts of mods build in the pause menu, and tells the
//! scripts what the player does with them (`docs/specs/lua-mods.md` §11).

use abyssal_core::collections::HashMap;
use abyssal_modding::windows::{Deed, Kind, PauseMenu, Place, Widget, WidgetId, Windows};
use abyssal_modding::{csharp, lua};
use abyssal_sim::sim::Simulation;
use abyssal_ui::screens::message_box::MessageBox;
use abyssal_ui::{
    Alignment, Anchor, Color, Layout, NodeId, Offsets, StyleRef, Ui, UiEvent, UiSound,
};

use bevy_ecs::prelude::{Mut, World};

use super::pause::PauseView;

/// The fonts scripts can name.
const FONTS: [&str; 8] = [
    "Font",
    "SmallFont",
    "LargeFont",
    "SubHeadingFont",
    "MonospacedFont",
    "HotkeyFont",
    "DigitalFont",
    "UnscaledSmallFont",
];

/// Whose windows these are: scripts or C# mods, each with controls of its own.
pub trait Source {
    /// What the source calls when the player does something.
    type Function: Clone;
    /// The controls.
    fn windows(world: &mut World) -> Option<Mut<'_, Windows<Self::Function>>>;
    /// The player has done something.
    fn used(world: &mut World, used: Used);
    /// The pause menu has opened or closed.
    fn pause_menu(world: &mut World, open: bool);
}

/// Lua scripts.
#[derive(Debug, Default)]
pub struct Scripts;

impl Source for Scripts {
    type Function = lua::Kept;
    fn windows(world: &mut World) -> Option<Mut<'_, Windows<Self::Function>>> {
        lua::windows(world)
    }
    fn used(world: &mut World, (widget, deed, value, typed): Used) {
        lua::widget_used(world, widget, deed, value, typed);
    }
    fn pause_menu(world: &mut World, open: bool) {
        lua::pause_menu(world, open);
    }
}

/// C# mods.
#[derive(Debug, Default)]
pub struct Plugins;

impl Source for Plugins {
    type Function = ();
    fn windows(world: &mut World) -> Option<Mut<'_, Windows<()>>> {
        csharp::windows(world)
    }
    fn used(world: &mut World, (widget, deed, value, typed): Used) {
        csharp::widget_used(world, widget, deed, value, typed);
    }
    fn pause_menu(world: &mut World, open: bool) {
        csharp::pause_menu(world, open);
    }
}

/// The controls of the mods of one source in the pause menu.
#[derive(Debug)]
pub struct ModWindows<S> {
    source: std::marker::PhantomData<S>,
    nodes: HashMap<WidgetId, NodeId>,
    /// The parts of number boxes, and whose they are.
    parts: HashMap<NodeId, (WidgetId, Part)>,
    boxes: HashMap<WidgetId, MessageBox>,
    /// The lines drop-downs show.
    lines: HashMap<WidgetId, Vec<String>>,
    /// The place to type in that had the keyboard at the last look.
    typing: Option<NodeId>,
    /// The pause menu was open at the last look.
    open: bool,
}

/// What a number box is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Field,
    Plus,
    Minus,
}

/// What the player has done to which control: a value, and what they have typed.
pub type Used = (WidgetId, Deed, f32, Option<String>);

fn anchor(name: &str) -> Anchor {
    match name {
        "TopCenter" => Anchor::TopCenter,
        "TopRight" => Anchor::TopRight,
        "CenterLeft" => Anchor::CenterLeft,
        "Center" => Anchor::Center,
        "CenterRight" => Anchor::CenterRight,
        "BottomLeft" => Anchor::BottomLeft,
        "BottomCenter" => Anchor::BottomCenter,
        "BottomRight" => Anchor::BottomRight,
        _ => Anchor::TopLeft,
    }
}

fn alignment(name: &str) -> Alignment {
    match name {
        "TopLeft" => Alignment::TOP_LEFT,
        "Top" | "TopCenter" => Alignment::TOP_CENTER,
        "TopRight" => Alignment::TOP_RIGHT,
        "Center" => Alignment::CENTER,
        "Right" | "CenterRight" => Alignment::CENTER_RIGHT,
        "BottomLeft" => Alignment::BOTTOM_LEFT,
        "Bottom" | "BottomCenter" => Alignment::BOTTOM_CENTER,
        "BottomRight" => Alignment::BOTTOM_RIGHT,
        _ => Alignment::CENTER_LEFT,
    }
}

fn layout(place: &Place) -> Layout {
    Layout {
        relative: place.relative,
        absolute: place.absolute,
        anchor: anchor(&place.anchor),
        pivot: place.pivot.as_deref().map(anchor),
        min: place.min.unwrap_or([0; 2]),
        max: place.max.unwrap_or([i32::MAX; 2]),
        offsets: Offsets {
            relative: place.offset,
            absolute: place.shift,
            ..Offsets::default()
        },
        ..Layout::rel(1.0, 1.0)
    }
}

/// Makes a control.
fn make<F>(ui: &mut Ui, parent: NodeId, widget: &Widget<F>) -> NodeId {
    let (parent, at) = (Some(parent), layout(&widget.place));
    let style = widget
        .style
        .as_deref()
        .map_or(StyleRef::Default, StyleRef::Named);
    let align = alignment(&widget.align);
    match widget.kind {
        Kind::Group { horizontal } => ui.group(parent, at, horizontal, Anchor::TopLeft),
        // Mods write their texts for one language; a longer one gets smaller instead of
        // being cut off.
        Kind::Text => {
            let id = ui.text(parent, at, &widget.text, align, style);
            ui.set_auto_scale(id, !widget.wrap, false);
            id
        }
        Kind::Button => {
            let id = ui.button(parent, at, &widget.text, align, style);
            ui.set_auto_scale(id, true, false);
            id
        }
        Kind::TickBox => ui.tick_box(parent, at, &widget.text, style),
        Kind::Slider => ui.scroll_bar(parent, at, style, true, 0.1, 0.0),
        Kind::List => ui.list_box(parent, at, style),
        Kind::TextBox => {
            let id = ui.text_box(parent, at, &widget.text, align, style);
            if widget.wrap {
                ui.set_text_box_multiline(id);
            }
            id
        }
        Kind::DropDown => ui.drop_down(parent, at, &widget.entries, widget.chosen, style),
        Kind::Image => ui.image(parent, at, style),
        Kind::Number => ui.group(parent, at, true, Anchor::CenterLeft),
        // What is on it comes with each picture.
        Kind::Own => {
            let id = ui.custom(parent, at);
            ui.set_focusable(id, true);
            id
        }
        // Boxes are made elsewhere, and the others stand for what is there.
        Kind::Frame | Kind::Content | Kind::PauseMenu | Kind::MessageBox | Kind::BoxButton => {
            ui.frame(parent, at, style)
        }
    }
}

/// Fills a number box: the number, and two buttons above one another.
fn make_number(ui: &mut Ui, root: NodeId) -> [(NodeId, Part); 3] {
    let r = ui.rect(root);
    // Matches original behaviour: how wide the buttons are.
    let buttons = (r.h as f32 / r.w.max(1) as f32).clamp(0.1, 0.25);
    let field = ui.text_box(
        Some(root),
        Layout::rel(1.0 - buttons, 1.0),
        "",
        Alignment::CENTER_LEFT,
        StyleRef::Named("GUITextBoxNoIcon"),
    );
    let column = ui.group(
        Some(root),
        Layout::rel(buttons, 1.0),
        false,
        Anchor::TopCenter,
    );
    let mut button = |style, sound| {
        let button = ui.button(
            Some(column),
            Layout::rel(1.0, 0.5),
            "",
            Alignment::CENTER,
            StyleRef::Named(style),
        );
        ui.set_click_sound(button, sound);
        button
    };
    let plus = button("GUIPlusButton", UiSound::Increase);
    let minus = button("GUIMinusButton", UiSound::Decrease);
    [
        (field, Part::Field),
        (plus, Part::Plus),
        (minus, Part::Minus),
    ]
}

/// Gives a control what the script has set.
fn dress<F>(ui: &mut Ui, id: NodeId, widget: &Widget<F>) {
    let color = |c: Option<[u8; 4]>| c.map(|[r, g, b, a]| Color::rgba(r, g, b, a));
    match widget.kind {
        Kind::Text => {
            let font = widget.font.as_deref().unwrap_or("Font");
            let font = FONTS.into_iter().find(|f| *f == font).unwrap_or("Font");
            ui.set_text_options(id, Some(font), widget.wrap, None);
            ui.set_text(id, &widget.text);
            if let Some(color) = color(widget.text_color) {
                ui.set_text_color(id, color);
            }
        }
        Kind::Button => ui.set_text(id, &widget.text),
        Kind::TickBox => ui.set_ticked(id, widget.ticked),
        Kind::Slider => {
            ui.set_scroll_step(id, widget.step);
            ui.set_scroll_value(id, widget.value);
        }
        Kind::TextBox => {
            if ui.text_box_text(id) != widget.text {
                ui.set_text_box_text(id, &widget.text);
            }
        }
        Kind::DropDown => {
            if let Some(chosen) = widget.chosen {
                ui.select_drop_down(id, chosen);
            }
        }
        Kind::List => ui.set_list_scroll(id, widget.value),
        Kind::Group { .. } => {
            ui.set_group(id, widget.spacing.1, widget.spacing.0, widget.stretch);
        }
        _ => {}
    }
    if let Some(color) = color(widget.color) {
        ui.set_color(id, color);
    }
    ui.set_tooltip(id, widget.tooltip.clone());
    ui.set_visible(id, widget.visible);
    if matches!(
        widget.kind,
        Kind::Button | Kind::TickBox | Kind::Slider | Kind::TextBox | Kind::DropDown
    ) {
        ui.set_enabled(id, widget.enabled);
    }
}

impl<S> Default for ModWindows<S> {
    fn default() -> Self {
        Self {
            source: std::marker::PhantomData,
            nodes: HashMap::default(),
            parts: HashMap::default(),
            boxes: HashMap::default(),
            lines: HashMap::default(),
            typing: None,
            open: false,
        }
    }
}

impl<S: Source> ModWindows<S> {
    fn widget(&self, node: NodeId) -> Option<WidgetId> {
        { self.nodes.iter().find(|(_, n)| **n == node) }.map(|(w, _)| *w)
    }

    /// What an event of the interface means to the scripts.
    fn read(&self, sim: &mut Simulation, ui: &mut Ui, event: &UiEvent) -> Option<Used> {
        let (node, deed, value) = match *event {
            UiEvent::Clicked(n) => (n, Deed::Clicked, 0.0),
            UiEvent::Toggled(n, on) => (n, Deed::Ticked, f32::from(u8::from(on))),
            UiEvent::Moved(n, value) => (n, Deed::Moved, value),
            UiEvent::Chosen(n, line) => (n, Deed::Chosen, line as f32),
            UiEvent::TextChanged(n) => (n, Deed::Typed, 0.0),
            UiEvent::Submitted(n) => (n, Deed::Entered, 0.0),
            // Only number boxes take what has been typed then.
            UiEvent::FocusLost(n) => (n, Deed::Focused, 0.0),
            _ => return None,
        };
        if let Some((widget, part)) = self.parts.get(&node) {
            return self.number(sim, ui, (*widget, *part), node, deed);
        }
        if matches!(event, UiEvent::FocusLost(_)) {
            return None;
        }
        let typed = (deed == Deed::Typed).then(|| ui.text_box_text(node));
        Some((self.widget(node)?, deed, value, typed))
    }

    /// A number box: its buttons, and a number that has been typed.
    fn number(
        &self,
        sim: &mut Simulation,
        ui: &mut Ui,
        (id, part): (WidgetId, Part),
        node: NodeId,
        deed: Deed,
    ) -> Option<Used> {
        let mut windows = S::windows(sim.world_mut())?;
        let widget = windows.note(id)?;
        let value = match (part, deed) {
            (Part::Plus, Deed::Clicked) => widget.value + widget.number_step(),
            (Part::Minus, Deed::Clicked) => widget.value - widget.number_step(),
            (Part::Field, Deed::Entered) => {
                ui.release_focus();
                return None;
            }
            (Part::Field, Deed::Focused) => {
                let text = ui.text_box_text(node);
                // What is no number changes nothing.
                let typed = text.trim().replace(',', ".").parse::<f32>().ok();
                typed.filter(|v| v.is_finite()).unwrap_or(widget.value)
            }
            _ => return None,
        };
        let value = value.max(widget.range[0]).min(widget.range[1]);
        let same = value == widget.value;
        widget.value = value;
        let text = widget.number_text();
        let field = { self.parts.iter() }.find(|(_, p)| **p == (id, Part::Field));
        if let Some((field, _)) = field {
            ui.set_text_box_text(*field, &text);
        }
        (!same).then_some((id, Deed::Moved, value, None))
    }

    /// Tells the scripts how what is typed lies on the screen, and where lists stand.
    fn note_writing(&self, sim: &mut Simulation, ui: &mut Ui) {
        let typing = ui.keyboard_focus();
        let caret = ui.caret_line();
        let Some(mut windows) = S::windows(sim.world_mut()) else {
            return;
        };
        for (id, node) in &self.nodes {
            let Some(widget) = windows.note(*id) else {
                continue;
            };
            match widget.kind {
                Kind::List => widget.value = ui.list_scroll(*node).0,
                Kind::Text => widget.writing.size = ui.text_size(*node),
                Kind::TextBox => {
                    let height = ui.text_box_height(*node) as f32;
                    widget.writing.size = [ui.rect(*node).w as f32, height];
                    if let Some([top, bottom]) = caret.filter(|_| typing == Some(*node)) {
                        (widget.writing.caret, widget.writing.line) = (top, bottom - top);
                    }
                }
                _ => {}
            }
        }
    }

    /// Tells the scripts what the player has done.
    fn tell(&mut self, sim: &mut Simulation, ui: &mut Ui, events: &[UiEvent]) {
        self.note_writing(sim, ui);
        let mut used: Vec<Used> = Vec::new();
        for event in events {
            used.extend(self.read(sim, ui, event));
        }
        let typing = ui.keyboard_focus();
        if typing != self.typing {
            self.typing = typing;
            let whose = typing.and_then(|n| self.widget(n));
            used.extend(whose.map(|w| (w, Deed::Focused, 0.0, None)));
        }
        for used in used {
            S::used(sim.world_mut(), used);
        }
    }

    /// Brings the pause menu and the scripts together: once for every picture,
    /// after the menu's own update, whose events these are.
    pub fn frame(&mut self, sim: &mut Simulation, pause: &mut PauseView, events: &[UiEvent]) {
        if S::windows(sim.world_mut()).is_none() {
            return;
        }
        self.tell(sim, pause.ui_mut(), events);
        if let Some(mut windows) = S::windows(sim.world_mut())
            && std::mem::take(&mut windows.toggle_pause)
        {
            pause.toggle();
        }
        let open = pause.menu_open();
        if open != self.open {
            *self = Self {
                open,
                ..Self::default()
            };
            let screen = pause.ui().screen();
            if let Some(mut windows) = S::windows(sim.world_mut()) {
                windows.screen = [screen.0 as i32, screen.1 as i32];
            }
            S::pause_menu(sim.world_mut(), open);
        }
        if open {
            self.show(sim, pause);
        }
    }

    /// Makes and changes what scripts have made and changed in the pause menu.
    fn show(&mut self, sim: &mut Simulation, pause: &mut PauseView) {
        let Some((root, column)) = pause.menu_parts() else {
            return;
        };
        let Some(mut windows) = S::windows(sim.world_mut()) else {
            return;
        };
        let Some(menu) = windows.pause_menu() else {
            return;
        };
        let ui = pause.ui_mut();
        if self.bring(&mut windows, ui, Some((menu, root, column)), root) {
            pause.grow_menu();
        }
    }

    /// Shows the windows outside of the pause menu, on an interface of their own that lies in `root`.
    pub fn show_apart(
        &mut self,
        sim: &mut Simulation,
        ui: &mut Ui,
        root: NodeId,
        events: &[UiEvent],
    ) {
        if S::windows(sim.world_mut()).is_none() {
            return;
        }
        self.tell(sim, ui, events);
        if let Some(mut windows) = S::windows(sim.world_mut()) {
            let screen = ui.screen();
            windows.screen = [screen.0 as i32, screen.1 as i32];
            self.bring(&mut windows, ui, None, root);
        }
    }

    /// The windows themselves, without what is in them.
    pub fn outer(&self, sim: &mut Simulation) -> Vec<(WidgetId, NodeId)> {
        let Some(windows) = S::windows(sim.world_mut()) else {
            return Vec::new();
        };
        let outer = |id: &WidgetId| windows.get(*id).is_some_and(|w| w.parent.is_none());
        { self.nodes.iter() }
            .filter(|(id, _)| outer(id))
            .map(|(id, node)| (*id, *node))
            .collect()
    }

    /// The place of a control on the interface.
    pub fn node(&self, widget: WidgetId) -> Option<NodeId> {
        self.nodes.get(&widget).copied()
    }

    /// Makes and changes what is new. Whether there is more in the pause menu's list than before.
    fn bring(
        &mut self,
        windows: &mut Windows<S::Function>,
        ui: &mut Ui,
        menu: Option<(PauseMenu, NodeId, NodeId)>,
        outside: NodeId,
    ) -> bool {
        let in_menu = menu.is_some();
        let (removed, changed) = (windows.take_removed(in_menu), windows.take_changed(in_menu));
        if removed.is_empty() && changed.is_empty() {
            return false;
        }
        for id in removed {
            if let Some(shown) = self.boxes.remove(&id) {
                shown.close(ui);
            } else if let Some(node) = self.nodes.remove(&id) {
                ui.remove(node);
            }
            self.lines.remove(&id);
            self.parts.retain(|_, (whose, _)| *whose != id);
        }
        let mut added = Vec::new();
        for id in changed {
            let Some(widget) = windows.get(id) else {
                continue;
            };
            if widget.kind == Kind::MessageBox {
                if !self.boxes.contains_key(&id) {
                    let labels: Vec<String> = { widget.children.iter() }
                        .filter_map(|c| Some(windows.get(*c)?.text.clone()))
                        .collect();
                    let shown = MessageBox::build(ui, &widget.title, &widget.text, &labels, None);
                    let buttons = shown.buttons().iter().copied();
                    self.nodes
                        .extend(widget.children.iter().copied().zip(buttons));
                    self.boxes.insert(id, shown);
                }
                continue;
            }
            if widget.kind == Kind::BoxButton {
                continue;
            }
            if widget.kind == Kind::PauseMenu {
                if let Some((menu, root, column)) = menu {
                    let frame = windows.get(menu.list).and_then(|w| w.parent);
                    let node = if id == menu.list {
                        column
                    } else if Some(id) == frame {
                        // The frame around the buttons.
                        ui.parent(column).unwrap_or(root)
                    } else {
                        root
                    };
                    self.nodes.insert(id, node);
                }
                continue;
            }
            if widget.kind == Kind::DropDown
                && self.lines.insert(id, widget.entries.clone()).as_ref() != Some(&widget.entries)
                && let Some(old) = self.nodes.remove(&id)
            {
                // Its lines are given when it is made.
                ui.remove(old);
            }
            let node = match self.nodes.get(&id) {
                Some(node) => *node,
                None => {
                    let outer = match widget.parent {
                        Some(p) => self.nodes.get(&p).copied(),
                        None => (!in_menu).then_some(outside),
                    };
                    let Some(parent) = outer else {
                        continue;
                    };
                    let node = if widget.kind == Kind::Content {
                        ui.list_content(parent)
                    } else {
                        make(ui, parent, widget)
                    };
                    self.nodes.insert(id, node);
                    if widget.kind == Kind::Number {
                        ui.recompute();
                        for (node, part) in make_number(ui, node) {
                            self.parts.insert(node, (id, part));
                        }
                    }
                    if menu.is_some_and(|(m, ..)| widget.parent == Some(m.list)) {
                        added.push(node);
                    }
                    node
                }
            };
            if widget.kind != Kind::Content {
                dress(ui, node, widget);
            }
            for (node, (_, part)) in self.parts.iter().filter(|(_, (w, _))| *w == id) {
                ui.set_enabled(*node, widget.enabled);
                if *part == Part::Field {
                    ui.set_text_box_text(*node, &widget.number_text());
                }
            }
        }
        ui.recompute();
        for (id, node) in &self.nodes {
            if let Some(widget) = windows.note(*id) {
                let r = ui.rect(*node);
                widget.shown = Some([r.x, r.y, r.w, r.h]);
            }
        }
        !added.is_empty()
    }
}
