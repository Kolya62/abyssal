// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The controlled character's HUD apart from the inventory grid: layout
//! areas, the portrait box, the health bar and status icons, the health
//! window, interaction prompts and labels near the cursor, progress bars,
//! top-centre messages, name tags and health bars of other characters, the
//! ranged weapon crosshair and the cursor.
//! Rules: `docs/specs/character-hud.md`.
//!
//! Like the inventory interface, the HUD does not know the simulation: the
//! client fills a [`CharHudModel`] every frame, calls [`CharacterHud::tick`]
//! once per simulation tick (timers of §4.1) and [`CharacterHud::update`]
//! once per frame (mouse), and draws the layers in the order of §4.3.

pub mod floating;
pub mod focus;
pub mod give_in;
pub mod health;
pub mod indicators;
pub mod layout;
pub mod limbs;
pub mod link_tool;
pub mod mission_bars;
pub mod model;
pub mod paint;
pub mod placing;
pub mod plant_info;
#[cfg(test)]
mod tests;
pub mod window;
pub mod world;

use std::sync::Arc;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HealthPanel, HudTexts};
use crate::rect::Rect;
use crate::style::{CursorKind, State};
use crate::ui::{TooltipPlacement, Ui, UiSound};

use focus::{FocusOverlay, Label};
use health::{EntryKind, HealthBar, StatusEntry};
pub use layout::HudLayout;
pub use model::*;
use window::{HealthWindow, WindowAction, WindowInput};
pub use world::{BarKey, BarRequest};
use world::{Messages, ProgressBars};

/// One frame of input.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CharHudInput {
    /// Mouse position.
    pub mouse: [f32; 2],
    /// Primary button pressed this frame.
    pub primary_down: bool,
    /// Primary button released this frame (a click).
    pub primary_clicked: bool,
    /// Secondary button released this frame.
    pub secondary_clicked: bool,
    /// Escape hit.
    pub escape: bool,
    /// `ContextualCommand` held.
    pub contextual: bool,
    /// Seconds since the last frame.
    pub dt: f32,
}

/// What a frame of the HUD asks of the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharHudOutput {
    /// The mouse is on a HUD component (the world must not see clicks).
    pub mouse_on_hud: bool,
    /// The cursor state the HUD wants (`Hand` over the portrait and bar).
    pub cursor: Option<CursorKind>,
    /// Hide the cursor this frame (crosshair, §13.2).
    pub hide_cursor: bool,
    /// Deselect the selected character (its window closed, §7.1).
    pub deselect_character: bool,
    /// Clear the selected item (own window opened, §7.1).
    pub clear_selected_item: bool,
    /// Window actions (treatments, CPR).
    pub actions: Vec<WindowAction>,
    /// UI sounds.
    pub sounds: Vec<UiSound>,
}

/// What the Health key did before the interaction update (§7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthKey {
    /// Nothing for the HUD: the interaction update gets the key.
    Pass,
    /// A window was closed (the interaction update must not see the key).
    Closed {
        /// The closed window belonged to the selected character.
        deselect: bool,
    },
    /// The own window was opened (the selected item is cleared).
    OpenedOwn,
}

/// The character HUD's state.
#[derive(Debug, Clone)]
pub struct CharacterHud {
    scales: (u32, u32, f32, f32),
    layout: HudLayout,
    bar_slice: i32,
    inventory_top: i32,
    bar: HealthBar,
    window: HealthWindow,
    window_open: bool,
    since_closed: f32,
    focus: FocusOverlay,
    labels: Vec<Label>,
    label_hover: Option<u16>,
    progress: ProgressBars,
    messages: Messages,
    time: f32,
    mouse: [f32; 2],
    hide_cursor: bool,
    bar_hover: bool,
    portrait_hover: bool,
    icon_hover: Option<(usize, Rect, bool)>,
    contextual: bool,
}

impl CharacterHud {
    /// A HUD for a `w`×`h` screen. `bar_slice` is the non-slice width of
    /// the `CharacterHealthBar` frame sprite ([`bar_slice_of`]).
    pub fn new(w: u32, h: u32, hud_scale: f32, inventory_scale: f32, bar_slice: i32) -> Self {
        let top = h as i32 - 30;
        Self {
            scales: (w, h, hud_scale, inventory_scale),
            layout: HudLayout::new(w, h, hud_scale, inventory_scale, top, bar_slice),
            bar_slice,
            inventory_top: top,
            bar: HealthBar::default(),
            window: HealthWindow::default(),
            window_open: false,
            since_closed: 10.0,
            focus: FocusOverlay::default(),
            labels: Vec::new(),
            label_hover: None,
            progress: ProgressBars::default(),
            messages: Messages::default(),
            time: 0.0,
            mouse: [0.0; 2],
            hide_cursor: false,
            bar_hover: false,
            portrait_hover: false,
            icon_hover: None,
            contextual: false,
        }
    }

    /// Screen or scale change (§2.1): areas recomputed, icons rebuilt.
    pub fn resize(&mut self, w: u32, h: u32, hud_scale: f32, inventory_scale: f32) {
        if self.scales == (w, h, hud_scale, inventory_scale) {
            return;
        }
        self.scales = (w, h, hud_scale, inventory_scale);
        self.inventory_top = h as i32 - 30;
        self.relayout();
        self.labels.clear();
    }

    /// The inventory's top changed (§2.1).
    pub fn set_inventory_top(&mut self, top: i32) {
        if top != self.inventory_top {
            self.inventory_top = top;
            self.relayout();
        }
    }

    fn relayout(&mut self) {
        let (w, h, s, i) = self.scales;
        self.layout = HudLayout::new(w, h, s, i, self.inventory_top, self.bar_slice);
    }

    /// The layout areas.
    pub fn layout(&self) -> &HudLayout {
        &self.layout
    }

    /// Is a health window open (inventory Right layout, §7.1)?
    pub fn window_open(&self) -> bool {
        self.window_open
    }

    /// Whose health window is open.
    pub fn window_owner(&self) -> Option<u16> {
        self.window.owner.filter(|_| self.window_open)
    }

    /// The open window's frame.
    pub fn window_frame(&self) -> Option<Rect> {
        self.window_open.then_some(self.window.frame)
    }

    /// The open window's limb health a treatment lands on: the hovered
    /// one, else the selected one (`medical-treatment.md` §2.2: with the
    /// mouse used, the hovered limb becomes the selected one).
    pub fn window_limb(&self, use_mouse: bool) -> Option<usize> {
        if !self.window_open {
            return None;
        }
        if use_mouse {
            self.window.hovered.or(self.window.selected)
        } else {
            self.window.selected
        }
    }

    /// Opens the window of a character with its prosthesis panel on
    /// (`inventory-hud.md` §8.6). `own`: the controlled character.
    pub fn open_panel(&mut self, own: u16, owner: u16) {
        if self.window_owner() != Some(owner) {
            self.open(owner, owner != own);
        }
        self.window.set_panel(true, true);
    }

    /// The open prosthesis panel, for the inventory interface that draws
    /// its slots.
    pub fn health_panel(&self, model: &CharHudModel) -> Option<HealthPanel> {
        let owner = self.window_owner()?;
        let of = |h: &&HudHealth| h.character == owner;
        let health = [&model.own, &model.selected].into_iter().flatten();
        self.window.panel_slots(health.into_iter().find(of)?)
    }

    /// The open health window.
    pub fn window(&self) -> Option<&HealthWindow> {
        self.window_open.then_some(&self.window)
    }

    fn open(&mut self, owner: u16, left: bool) {
        self.window.open(owner, left);
        self.window_open = true;
    }

    /// Closes the window; true when it was the selected character's.
    pub fn close_window(&mut self, own: Option<u16>) -> bool {
        if !self.window_open {
            return false;
        }
        self.window_open = false;
        self.since_closed = 0.0;
        self.window.owner.is_some() && self.window.owner != own
    }

    /// The Health key before the interaction update (§7.1, own health HUD
    /// update first).
    pub fn health_key(&mut self, model: &CharHudModel) -> HealthKey {
        let Some(own) = &model.own else {
            return HealthKey::Pass;
        };
        if !model.allow_input {
            return HealthKey::Pass;
        }
        if self.window_open {
            let deselect = self.close_window(Some(own.character));
            return HealthKey::Closed { deselect };
        }
        if model.focus_character.is_none() && own.uses_window {
            self.open(own.character, false);
            return HealthKey::OpenedOwn;
        }
        HealthKey::Pass
    }

    /// After the simulation tick: the interaction update may have selected
    /// a character with the Health key (its window opens) or deselected one
    /// (its window closes).
    pub fn after_interaction(
        &mut self,
        own: Option<u16>,
        selected: Option<u16>,
        previous: Option<u16>,
        health_passed: bool,
        uses_window: bool,
    ) {
        if health_passed
            && selected.is_some()
            && selected != previous
            && !self.window_open
            && uses_window
            && let Some(s) = selected
        {
            self.open(s, true);
        }
        if self.window_open
            && let Some(o) = self.window.owner
            && Some(o) != own
            && Some(o) != selected
        {
            self.window_open = false;
            self.since_closed = 0.0;
        }
    }

    /// One simulation tick of HUD timers (§4.1 steps 2a, 2d, 2e).
    /// `attacked`: the controlled character took an attack this tick
    /// (§6.4).
    pub fn tick(
        &mut self,
        ui: &Ui,
        model: &CharHudModel,
        texts: &dyn HudTexts,
        attacked: bool,
        dt: f32,
    ) {
        self.since_closed += dt;
        self.progress.tick(dt);
        let Some(own) = &model.own else {
            self.bar = HealthBar::default();
            if self.window_open {
                self.window_open = false;
            }
            return;
        };
        if attacked {
            self.bar.attacked();
        }
        let icons = !self.window_open && model.selected.is_none();
        let reg = Arc::clone(&model.afflictions);
        let has_icon = |p: usize| model.affliction_icons.contains_key(&p);
        let lines = &model.lines;
        let tooltip = |e: &StatusEntry| -> String {
            let Some(p) = reg.prefabs.get(e.prefab) else {
                return String::new();
            };
            let c = health::icon_color(ui, p, e.strength);
            let name = match e.kind {
                EntryKind::Pressure if !lines.pressure_warning.is_empty() => {
                    lines.pressure_warning.clone()
                }
                EntryKind::OxygenLow if !lines.oxygen_warning.is_empty() => {
                    lines.oxygen_warning.clone()
                }
                _ => window::affliction_name(p, texts),
            };
            let mut tip = format!("‖color:{},{},{},{}‖{name}‖color:end‖", c.r, c.g, c.b, c.a);
            if e.kind == EntryKind::Displayed && p.show_description_in_tooltip {
                let d = window::affliction_description(p, e.strength, true, texts);
                if !d.is_empty() {
                    tip.push('\n');
                    tip.push_str(&d);
                }
            }
            tip
        };
        self.bar.tick(ui, &reg, own, &has_icon, &tooltip, icons, dt);
        if !own.alive {
            return;
        }
        self.focus.update(model.focus.is_some(), dt);
        if self.window_open && !model.allow_input && self.window.owner == Some(own.character) {
            self.close_window(Some(own.character));
        }
    }

    /// Adds a top-centre message (§10.5) with the `UIMessage` sound.
    pub fn message(&mut self, text: &str, color: Color) -> Option<UiSound> {
        self.messages
            .add(text, color, None)
            .then_some(UiSound::UiMessage)
    }

    /// Adds a top-centre message (§10.5) without a sound; `lifetime`: by
    /// the text's length when `None`.
    pub fn line(&mut self, text: &str, color: Color, lifetime: Option<f32>) {
        self.messages.add(text, color, lifetime);
    }

    /// A progress bar request of the controlled character (§10.4); `subs`
    /// are the submarines' drawn positions by index.
    pub fn request_bar(
        &mut self,
        r: BarRequest,
        lookup: &dyn Fn(&str) -> Option<String>,
        subs: &[[f32; 2]],
    ) {
        self.progress.request(r, lookup, subs);
    }

    /// The progress bars (tests, debugging).
    pub fn progress_bars(&self) -> &ProgressBars {
        &self.progress
    }

    /// The item whose label is under the cursor (label-mode focus, §10.3).
    pub fn label_focus(&self) -> Option<u16> {
        self.label_hover
    }

    /// One frame of input and the per-frame state (§6.2 hover, §5 click,
    /// §7.1 closing, §7.5–§7.8 window input, §10.5 messages, §13.3).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        model: &CharHudModel,
        input: &CharHudInput,
    ) -> CharHudOutput {
        let mut out = CharHudOutput::default();
        self.time += input.dt;
        self.mouse = input.mouse;
        self.contextual = input.contextual;
        let l = self.layout;
        // Messages (only the first moves).
        let area_w = l.messages.w as f32;
        let mut measure = |s: &str| paint::measure(ui, "LargeFont", s)[0];
        self.messages.update(area_w, input.dt, &mut measure);
        // Crosshair: the cursor hiding of the §13.3 draw (the crosshair
        // draws exactly when the cursor is hidden). Its placement waits for
        // the draw, where the model is in this frame's camera and barrel
        // pose (`draw_prompts`).
        self.hide_cursor = false;
        if let Some(c) = &model.crosshair
            && c.active
        {
            self.hide_cursor = (c.crosshair.is_some() || c.pointer.is_some())
                && !model.mouse_on_inventory
                && !model.paused;
        } else if model.spray.is_some() {
            // §13.4: the mark on the wall stands for the cursor.
            self.hide_cursor = !model.mouse_on_inventory && !model.paused;
        }
        out.hide_cursor = self.hide_cursor;
        let Some(own) = &model.own else {
            self.window_open = false;
            return out;
        };
        let lock = if model.hud_locked { l.portrait.h } else { 0 };
        let bar_rect = Rect::new(
            l.health_bar.x,
            l.health_bar.y + lock,
            l.health_bar.w,
            l.health_bar.h,
        );
        // Status icons under the mouse.
        self.icon_hover = None;
        let row = l.affliction_row();
        let row = Rect::new(row.x, row.y + lock, row.w, row.h);
        let spacing = layout::int(5.0 * l.g);
        let show_icons = !self.window_open && model.selected.is_none();
        if show_icons {
            let plus = !self.bar.hidden_row.is_empty();
            let (plus_rect, rects) = health::row_rects(row, plus, self.bar.row.len(), spacing);
            for (k, r) in rects.iter().enumerate() {
                if r.contains(input.mouse) {
                    self.icon_hover = Some((k, *r, false));
                }
            }
            let hidden_row =
                Rect::new(row.x, row.y - row.h - layout::int(10.0 * l.g), row.w, row.h);
            let (_, hidden_rects) =
                health::row_rects(hidden_row, false, self.bar.hidden_row.len(), spacing);
            let on_plus = plus_rect.is_some_and(|r| r.contains(input.mouse));
            // The button, the hidden icons and what lies between them, so that
            // the mouse can cross the gap.
            let on_hidden = self.bar.hidden_shown
                && plus_rect
                    .is_some_and(|p| health::hover_area(p, &hidden_rects).contains(input.mouse));
            self.bar.hidden_shown = plus && (on_plus || on_hidden);
            if self.bar.hidden_shown {
                for (k, r) in hidden_rects.iter().enumerate() {
                    if r.contains(input.mouse) {
                        self.icon_hover = Some((k, *r, true));
                    }
                }
            }
            if on_plus {
                out.mouse_on_hud = true;
            }
        }
        // §6.2: the bar's hover state and click.
        let alive = own.alive && model.stun <= 0.1;
        let on_bar = show_icons && (bar_rect.contains(input.mouse) || self.icon_hover.is_some());
        self.bar_hover = alive
            && model.allow_input
            && own.uses_window
            && !model.hud_locked
            && on_bar
            && !model.slot_selected;
        if self.bar_hover {
            out.cursor = Some(CursorKind::Hand);
            out.mouse_on_hud = true;
            if input.primary_clicked {
                if self.window_open {
                    self.close_window(Some(own.character));
                } else {
                    self.open(own.character, false);
                    out.clear_selected_item = true;
                }
                out.sounds.push(UiSound::Select);
            }
        }
        // §5: the portrait.
        self.portrait_hover = alive
            && !self.window_open
            && model.selected.is_none()
            && !model.hud_locked
            && l.info.contains(input.mouse);
        if self.portrait_hover {
            out.cursor = Some(CursorKind::Hand);
            out.mouse_on_hud = true;
            if input.primary_clicked
                && !model.dragging
                && self.since_closed >= 0.2
                && own.uses_window
                && !self.bar_hover
            {
                self.open(own.character, false);
                out.clear_selected_item = true;
                out.sounds.push(UiSound::Select);
            }
        }
        // §7: the open window.
        if self.window_open {
            let owner = self.window.owner;
            let target = if owner == Some(own.character) {
                Some(own)
            } else {
                model
                    .selected
                    .as_ref()
                    .filter(|s| Some(s.character) == owner)
            };
            let Some(target) = target else {
                self.window_open = false;
                return out;
            };
            let left = owner != Some(own.character);
            self.window.left = left;
            let frame = l.health_window(left);
            self.window.frame = frame;
            self.window.tick_height = window::tick_height(ui);
            let on_window = frame.contains(input.mouse);
            if on_window {
                out.mouse_on_hud = true;
            }
            let actions = self.window.update(
                model,
                target,
                WindowInput {
                    mouse: input.mouse,
                    clicked: input.primary_clicked && on_window,
                    pressed: input.primary_down,
                },
                input.dt,
            );
            for a in &actions {
                match a {
                    WindowAction::Treat { .. } => out.sounds.push(UiSound::Select),
                    WindowAction::Panel => out.sounds.push(UiSound::TickBox),
                    WindowAction::Cpr => {}
                }
            }
            if self.window.tick.is_some_and(|r| r.contains(input.mouse)) {
                out.cursor = Some(CursorKind::Hand);
            }
            out.actions.extend(actions);
            let outside = !on_window
                && !model.mouse_on_inventory
                && !self.bar_hover
                && !self.portrait_hover
                && (input.primary_down || input.secondary_clicked);
            if (input.escape || outside) && self.close_window(Some(own.character)) {
                out.deselect_character = true;
            }
        }
        out
    }

    // ---- drawing (§4.3, §4.4) ----

    /// World-space parts drawn before the HUD: name tags and health bars of
    /// other characters (§12, WR step 14).
    pub fn draw_world(&mut self, ui: &mut Ui, list: &mut UiDrawList, model: &CharHudModel) {
        let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
        let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
        let cursor = model.camera.to_world(self.mouse);
        world::draw_others(ui, list, &model.others, &model.camera, cursor, red, green);
    }

    /// §4.4 steps 2–4 and 6: focus overlay and texts or the labels, the
    /// hover texts, progress bars and the crosshair. Returns nothing; the
    /// label under the cursor is [`CharacterHud::label_focus`].
    pub fn draw_prompts(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        texts: &dyn HudTexts,
    ) {
        let _ = texts;
        let Some(own) = &model.own else {
            self.label_hover = None;
            return;
        };
        let can = own.alive && !model.incapacitated && model.stun <= 0.0;
        let aiming_sprayer = false;
        self.label_hover = None;
        if can && !aiming_sprayer {
            match &model.labels {
                Some(items) => {
                    self.sync_labels(ui, model, items);
                    let normal = paint::named(ui, "gui.InteractionLabelColor", Color::WHITE);
                    let hover = paint::named(
                        ui,
                        "gui.InteractionLabelHoverColor",
                        Color::rgba(0, 255, 255, 255),
                    );
                    let positions =
                        |id: u16| items.iter().find(|i| i.item == id).map(|i| i.position);
                    let labels = self.labels.clone();
                    self.label_hover = focus::draw_labels(
                        ui,
                        list,
                        &labels,
                        &positions,
                        &model.camera,
                        self.mouse,
                        normal,
                        hover,
                    );
                }
                None => {
                    self.labels.clear();
                    if let Some(f) = &model.focus_character {
                        let mut hints = Vec::new();
                        if f.can_play {
                            hints.push(model.lines.play_hint.clone());
                        }
                        if f.can_grab {
                            hints.push(model.lines.grab_hint.clone());
                        }
                        if f.can_heal {
                            hints.push(model.lines.heal_hint.clone());
                        }
                        if let Some(h) = &f.hint {
                            hints.push(h.clone());
                        }
                        let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
                        focus::draw_hover_texts(
                            ui,
                            list,
                            &model.camera,
                            model.own_position,
                            f,
                            &hints,
                            green,
                        );
                    }
                    self.focus.follow(model.focus.as_ref());
                    if let Some(f) = self.focus.shown().cloned() {
                        let lines = focus::focus_lines(
                            &f,
                            self.contextual,
                            &model.lines.contextual,
                            &model.lines.more,
                        );
                        let normal = paint::named(
                            ui,
                            "gui.TextColorNormal",
                            Color::rgba(228, 217, 167, 255),
                        );
                        focus::draw_focus(
                            ui,
                            list,
                            &self.focus,
                            &model.camera,
                            model.own_position[0],
                            &lines,
                            self.time,
                            normal,
                        );
                    }
                }
            }
            self.progress
                .draw(ui, list, &model.camera, &model.sub_positions);
        }
        // Pass B: the held weapon's crosshair (§13.3). Placed here, not in
        // the update: the crosshair is a point on the barrel line and the
        // pointer is the cursor, so both must come from the same frame
        // (this frame's camera and the barrel after this frame's ticks) or
        // the crosshair trails the pointer whenever the view moves.
        if let Some(c) = &model.crosshair
            && self.hide_cursor
        {
            let size = c.crosshair.as_ref().map(|i| [i.source[2], i.source[3]]);
            let place = world::place_crosshair(c, &model.camera, self.mouse, size);
            world::draw_crosshair(list, c, &place, self.mouse);
        }
        if let Some(s) = model.spray.as_ref().filter(|_| self.hide_cursor) {
            world::draw_spray(list, &model.camera, s);
        }
    }

    fn sync_labels(&mut self, ui: &mut Ui, model: &CharHudModel, items: &[LabelItem]) {
        let same = self.labels.len() == items.len()
            && items
                .iter()
                .all(|i| self.labels.iter().any(|l| l.item == i.item));
        let moved = self.labels.iter().any(|l| {
            items.iter().find(|i| i.item == l.item).is_some_and(|i| {
                (i.position[0] - l.origin[0]).hypot(i.position[1] - l.origin[1]) > 150.0
            })
        });
        if same && !moved {
            return;
        }
        let g = self.layout.g;
        let mut labels: Vec<Label> = items
            .iter()
            .map(|i| {
                let size = paint::measure(ui, "SubHeadingFont:plain", &i.name);
                focus::make_label(i, size, g, &model.camera)
            })
            .collect();
        focus::remove_overlaps(&mut labels, model.own_position);
        self.labels = labels;
    }

    /// §4.4 step 7: the portrait box (when no window is open and nothing is
    /// selected) — draw before the own inventory.
    pub fn draw_portrait(&mut self, ui: &mut Ui, list: &mut UiDrawList, model: &CharHudModel) {
        let Some(own) = &model.own else {
            return;
        };
        if !own.alive
            || model.stun > 0.1
            || self.window_open
            || model.selected.is_some()
            || model.hud_locked
        {
            return;
        }
        let l = self.layout;
        let info = l.info;
        if let Some(sprite) = paint::style_sprite(ui, "InfoAreaPortraitBG", State::None) {
            let language = ui.resources().language.clone();
            if let Some(r) = crate::paint::resolve(&sprite.sprite, &language, ui.textures()) {
                paint::texture_quad(
                    list,
                    &r.texture,
                    r.source.to_f32(),
                    info.to_f32(),
                    Color::WHITE,
                );
            }
        }
        if let Some((icon, color)) = &own.job_icon {
            let r = [
                (info.x + layout::int(0.05 * info.w as f32)) as f32,
                (info.y + layout::int(0.1 * info.h as f32)) as f32,
                layout::int(info.w as f32 / 2.0) as f32,
                layout::int(0.7 * info.h as f32) as f32,
            ];
            paint::icon_fit(list, icon, r, *color, 1.0);
        }
        if let Some(head) = &own.head {
            let p = l.portrait;
            let [_, _, w, h] = head.source;
            if w > 0.0 && h > 0.0 {
                let s = (p.w as f32 / w).min(p.h as f32 / h);
                let c = [
                    p.x as f32 + p.w as f32 / 2.0 - 12.0 * l.g,
                    p.y as f32 + p.h as f32 / 2.0,
                ];
                let (dw, dh) = (w * s, h * s);
                // Flipped horizontally: a negative source width.
                let [sx, sy, sw, sh] = head.source;
                paint::texture_quad(
                    list,
                    &head.texture,
                    [sx + sw, sy, -sw, sh],
                    [c[0] - dw / 2.0, c[1] - dh / 2.0, dw, dh],
                    Color::WHITE,
                );
            }
        }
        if self.portrait_hover
            && let Some(glow) = ui.resources().styles.sprite("UIGlow").cloned()
        {
            let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
            paint::ui_sprite(ui, list, &glow, info, green.mul_alpha(0.5));
        }
    }

    /// §4.4 step 9: the portrait tooltip.
    pub fn draw_portrait_tooltip(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
    ) {
        let Some(own) = &model.own else {
            return;
        };
        if !self.portrait_hover {
            return;
        }
        let tip = match &own.job_name {
            Some(j) => format!("{} ({j})", own.name),
            None => own.name.clone(),
        };
        tooltip_bottom_right(
            ui,
            list,
            &tip,
            [self.layout.portrait.x, self.layout.portrait.bottom()],
        );
    }

    /// The health HUD in the GUI pass (§4.2 item 4): the health bar and
    /// icons, or the open health window.
    pub fn draw_health(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        texts: &dyn HudTexts,
    ) {
        let Some(own) = &model.own else {
            return;
        };
        if self.window_open {
            let owner = self.window.owner;
            let target = if owner == Some(own.character) {
                Some(own)
            } else {
                model
                    .selected
                    .as_ref()
                    .filter(|s| Some(s.character) == owner)
            };
            if let Some(target) = target {
                let left = owner != Some(own.character);
                let frame = self.layout.health_window(left);
                self.window
                    .draw(ui, list, model, target, texts, frame, !left, self.mouse);
            }
            return;
        }
        if model.selected.is_some() {
            return;
        }
        self.draw_bar(ui, list, model, own);
    }

    fn draw_bar(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        own: &HudHealth,
    ) {
        let l = self.layout;
        let lock = if model.hud_locked { l.portrait.h } else { 0 };
        let r = Rect::new(
            l.health_bar.x,
            l.health_bar.y + lock,
            l.health_bar.w,
            l.health_bar.h,
        );
        let size = health::bar_size(
            self.bar.displayed,
            own.max_vitality,
            own.min_vitality,
            own.alive,
        );
        let mut color = health::bar_color(ui, self.bar.displayed, own.max_vitality, own.alive);
        if self.bar_hover {
            color = color.scale(2.0);
            color.a = 255;
        }
        let scaled = |k: f32| {
            let h = layout::int(r.h as f32 * k);
            Rect::new(r.x, r.bottom() - h, r.w, h)
        };
        if own.vitality > 0.0 && own.alive {
            let shadow_color =
                paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255)).lerp(Color::BLACK, 0.5);
            paint::progress_bar(
                ui,
                list,
                "CharacterHealthBar",
                scaled(self.bar.shadow_scale),
                self.bar.shadow,
                shadow_color,
                Color::WHITE,
                false,
            );
        }
        paint::progress_bar(
            ui,
            list,
            "CharacterHealthBar",
            scaled(self.bar.bar_scale),
            size,
            color,
            Color::WHITE,
            true,
        );
        // Status icons.
        let row = l.affliction_row();
        let row = Rect::new(row.x, row.y + lock, row.w, row.h);
        let spacing = layout::int(5.0 * l.g);
        let plus = !self.bar.hidden_row.is_empty();
        let (plus_rect, rects) = health::row_rects(row, plus, self.bar.row.len(), spacing);
        if let Some(pr) = plus_rect {
            let hover = pr.contains(self.mouse);
            let state = if hover { State::Hover } else { State::None };
            let st = ui.resources().styles.style("GUIButtonCircular").cloned();
            for sprite in st
                .as_ref()
                .map(|s| s.sprites_for(state).cloned().collect::<Vec<_>>())
                .unwrap_or_default()
            {
                let c =
                    st.as_ref().map_or(
                        Color::WHITE,
                        |s| if hover { s.hover_color } else { s.color },
                    );
                paint::ui_sprite(ui, list, &sprite, pr, c);
            }
            let t = format!("+{}", self.bar.hidden_row.len());
            let ts = paint::measure(ui, "SubHeadingFont", &t);
            let tc = health::button_text_color(st.as_deref());
            paint::text(
                ui,
                list,
                "SubHeadingFont",
                &t,
                [
                    pr.x as f32 + (pr.w as f32 - ts[0]) / 2.0,
                    pr.y as f32 + (pr.h as f32 - ts[1]) / 2.0,
                ],
                tc,
                1.0,
            );
        }
        let icons = Arc::clone(&model.affliction_icons);
        let draw_icons = |ui: &mut Ui,
                          list: &mut UiDrawList,
                          set: &[health::StatusIcon],
                          rects: &[Rect],
                          hidden: bool,
                          hover: Option<(usize, Rect, bool)>,
                          time: f32,
                          g: f32| {
            for (k, (icon, r)) in set.iter().zip(rects).enumerate() {
                let hovered = hover.is_some_and(|(i, _, h)| i == k && h == hidden);
                let mut c = icon.color;
                if hovered {
                    c = c.lerp(Color::WHITE, 0.5);
                }
                if icon.flash > 0.0 {
                    let infl = 15.0 * g;
                    if let Some(glow) = paint::slot_icon(ui, "UIGlowCircular") {
                        let k = (icon.flash / 1.5).clamp(0.0, 1.0);
                        let red = paint::named(ui, "gui.Red", Color::rgba(255, 0, 0, 255));
                        paint::icon_quad(
                            list,
                            &glow,
                            [
                                r.x as f32 - infl,
                                r.y as f32 - infl,
                                r.w as f32 + 2.0 * infl,
                                r.h as f32 + 2.0 * infl,
                            ],
                            red.mul_alpha(k),
                        );
                    }
                }
                let Some(sprite) = icons.get(&icon.prefab) else {
                    continue;
                };
                let pulse = if icon.flash > 0.5 {
                    let t = (1.5 - icon.flash).clamp(0.0, 1.0);
                    1.0 + 0.2 * (std::f32::consts::PI * t).sin()
                } else {
                    1.0
                };
                let [_, _, w, h] = sprite.source;
                if w <= 0.0 || h <= 0.0 {
                    continue;
                }
                let s = (r.w as f32 / w).min(r.h as f32 / h) * pulse;
                let (dw, dh) = (w * s, h * s);
                // Anchored bottom-centre.
                let dst = [
                    r.x as f32 + (r.w as f32 - dw) / 2.0,
                    r.bottom() as f32 - dh,
                    dw,
                    dh,
                ];
                paint::icon_quad(list, sprite, dst, c);
                let _ = time;
            }
        };
        let row_icons = self.bar.row.clone();
        draw_icons(
            ui,
            list,
            &row_icons,
            &rects,
            false,
            self.icon_hover,
            self.time,
            l.g,
        );
        if self.bar.hidden_shown {
            let hidden_row =
                Rect::new(row.x, row.y - row.h - layout::int(10.0 * l.g), row.w, row.h);
            let (_, hidden_rects) =
                health::row_rects(hidden_row, false, self.bar.hidden_row.len(), spacing);
            let hidden = self.bar.hidden_row.clone();
            draw_icons(
                ui,
                list,
                &hidden,
                &hidden_rects,
                true,
                self.icon_hover,
                self.time,
                l.g,
            );
        }
    }

    /// Tooltips of the health HUD (after the GUI pass, GL §7): the window's,
    /// the status icon's or the health bar's.
    pub fn draw_health_tooltips(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        model: &CharHudModel,
        texts: &dyn HudTexts,
    ) {
        let Some(own) = &model.own else {
            return;
        };
        if self.window_open {
            let owner = self.window.owner;
            let target = if owner == Some(own.character) {
                Some(own)
            } else {
                model
                    .selected
                    .as_ref()
                    .filter(|s| Some(s.character) == owner)
            };
            if let Some(t) = target {
                self.window.draw_tooltips(
                    ui,
                    list,
                    model,
                    t,
                    texts,
                    owner == Some(own.character),
                    &model.lines.primary_mouse,
                );
            }
            return;
        }
        if let Some((k, r, hidden)) = self.icon_hover {
            let set = if hidden {
                &self.bar.hidden_row
            } else {
                &self.bar.row
            };
            if let Some(icon) = set.get(k) {
                let tip = icon.tooltip.clone();
                ui.draw_tooltip_at(list, r, &tip, TooltipPlacement::BelowCenter);
            }
            return;
        }
        if self.bar_hover && model.selected.is_none() {
            let l = self.layout;
            ui.draw_tooltip_at(
                list,
                l.health_bar,
                &model.lines.health_tooltip,
                TooltipPlacement::BelowCenter,
            );
        }
    }

    /// §4.3 step 6e: the top-centre message.
    pub fn draw_messages(&mut self, ui: &mut Ui, list: &mut UiDrawList) {
        let area = self.layout.messages;
        self.messages.draw(ui, list, area);
    }

    /// Hide the cursor this frame (§13.2).
    pub fn cursor_hidden(&self) -> bool {
        self.hide_cursor
    }
}

/// The non-slice width of a style's `GUIFrame` sprite (§2.2 health bar
/// width): sprite width − slice width.
pub fn bar_slice_of(ui: &Ui, style: &str) -> i32 {
    let Some(st) = ui.resources().styles.style(style) else {
        return 0;
    };
    let Some(f) = st.child("GUIFrame") else {
        return 0;
    };
    let Some(sprite) = f.sprites_for(State::None).next() else {
        return 0;
    };
    match (sprite.sprite.source, sprite.slice) {
        (Some([_, _, w, _]), Some([x0, _, x1, _])) => w - (x1 - x0),
        _ => 0,
    }
}

/// A `GUIToolTip` box whose bottom-right corner is at `corner` (§5).
fn tooltip_bottom_right(ui: &mut Ui, list: &mut UiDrawList, tip: &str, corner: [i32; 2]) {
    let Some(style) = ui.resources().styles.style("GUIToolTip").cloned() else {
        return;
    };
    let size = paint::measure(ui, "SmallFont", tip);
    let [pl, pt, pr, pb] = style.padding;
    let w = (size[0] + 2.0 * pl + pr) as i32;
    let h = (size[1] + 2.0 * pt + pb) as i32;
    let r = Rect::new(corner[0] - w, corner[1] - h, w, h);
    if let Some(sprite) = style.sprites_for(State::None).next().cloned() {
        paint::ui_sprite(ui, list, &sprite, r, style.color);
    }
    paint::text(
        ui,
        list,
        "SmallFont",
        tip,
        [r.x as f32 + 2.0 * pl, r.y as f32 + 2.0 * pt],
        style.text_color,
        1.0,
    );
}
