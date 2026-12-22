// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The in-game inventory interface of the controlled character: character
//! slots, container windows of selected items, pop-up sub-inventories,
//! drag and drop, quick actions, equip buttons, number keys and tooltips.
//! Rules: `docs/specs/inventory-hud.md`.
//!
//! The interface does not know the simulation: the client fills a
//! [`HudModel`] every frame and implements [`InventoryBackend`], whose
//! calls run the simulation's inventory operations (§10).

mod draw;
pub mod equipment;
pub mod layout;
pub mod model;
#[cfg(test)]
mod tests;
mod tooltip;
pub mod turret;

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::inventory::slot;

use crate::color::Color;
use crate::rect::Rect;
use crate::ui::UiSound;
pub use draw::SMALL_SLOT;
pub(crate) use draw::glow;
pub use equipment::EquipmentLine;
use layout::{
    CharLayout, Grid, HudAreas, Metrics, SlotGeom, SubLayout, SubParams, character_positions,
    character_slot, inflate, int, intersects, item_grid, offset, union,
};
pub use model::{
    DropResult, FrameSpec, HealthPanel, HudAtlas, HudCharacter, HudContainer, HudEmbedded, HudItem,
    HudModel, HudTexts, HudWindow, Icon, Indicator, InvKey, InventoryBackend, ItemId, ItemMark,
    Planting, QuickKind, QuickResult, QuickUse,
};
pub use tooltip::{skill_lines, with_equipment};

/// One frame of mouse and keyboard input for the interface.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudInput {
    /// Mouse position in pixels.
    pub mouse: [f32; 2],
    /// Primary button held.
    pub primary_held: bool,
    /// Primary button pressed this frame.
    pub primary_down: bool,
    /// Primary button released this frame (a click).
    pub primary_clicked: bool,
    /// Secondary button held.
    pub secondary_held: bool,
    /// Secondary button released this frame.
    pub secondary_clicked: bool,
    /// `TakeHalfFromInventorySlot` held.
    pub take_half: bool,
    /// `TakeOneFromInventorySlot` held.
    pub take_one: bool,
    /// `ContextualCommand` held.
    pub contextual: bool,
    /// Inventory bindings hit this frame (slots 0–9).
    pub hotkeys: [bool; 10],
    /// Seconds since the last frame.
    pub dt: f32,
}

/// What a frame of the interface asks of the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HudOutput {
    /// The mouse is on the inventory (§8.2): the world must not see the
    /// mouse buttons.
    pub mouse_on_inventory: bool,
    /// The mouse is on a container window frame (a GUI component).
    pub mouse_on_window: bool,
    /// A drag was released: clear the character's inputs this frame.
    pub clear_inputs: bool,
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
    /// The container window asks to be closed (deselect the item).
    pub close_window: bool,
    /// An order about an item, given by a click on its icon (§5.6).
    pub order: Option<(ItemId, &'static str)>,
    /// The health window with its prosthesis panel is asked for (§8.6).
    pub open_prosthetics: bool,
}

/// A slot of a shown inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SlotRef {
    /// The inventory.
    pub inv: InvKey,
    /// Slot index.
    pub slot: usize,
}

/// A highlight flash (§5.8).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Flash {
    color: Color,
    fade_in: f32,
    fade_out: f32,
    scale_up: f32,
    elapsed: f32,
}

impl Flash {
    fn new(color: Color, fade_in: f32, fade_out: f32) -> Self {
        Self {
            color,
            fade_in,
            fade_out,
            scale_up: 0.5,
            elapsed: 0.0,
        }
    }

    fn total(&self) -> f32 {
        self.fade_in + self.fade_out
    }

    /// The highlight colour now (transparent → colour → transparent).
    fn current(&self) -> Color {
        let k = if self.elapsed < self.fade_in {
            self.elapsed / self.fade_in.max(1e-6)
        } else {
            1.0 - (self.elapsed - self.fade_in) / self.fade_out.max(1e-6)
        };
        Color::TRANSPARENT.lerp(self.color, k.clamp(0.0, 1.0))
    }
}

/// Equip button state (§6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ButtonState {
    #[default]
    None,
    Hover,
    Pressed,
}

/// A shown character inventory.
#[derive(Debug, Clone)]
struct CharView {
    owner: ItemId,
    inv: InvKey,
    types: Vec<u32>,
    layout: CharLayout,
    positions: Vec<[i32; 2]>,
    geoms: Vec<SlotGeom>,
    dirs: Vec<i32>,
    keys: Vec<Option<usize>>,
    hidden: Vec<bool>,
    locked: bool,
    /// The panel the health-interface slots are laid out for.
    panel: Option<HealthPanel>,
}

impl CharView {
    fn new(m: &Metrics, areas: &HudAreas, c: &HudCharacter, layout: CharLayout) -> Self {
        let mut v = Self {
            owner: c.owner,
            inv: c.inv,
            types: c.types.clone(),
            layout,
            positions: Vec::new(),
            geoms: Vec::new(),
            dirs: Vec::new(),
            keys: Vec::new(),
            hidden: hidden_slots(c, None),
            locked: c.locked,
            panel: None,
        };
        // Number keys: visible `Any` slots in index order (§8.8).
        let mut next = 0;
        v.keys = (0..v.types.len())
            .map(|i| {
                (v.types[i] == slot::ANY && !v.hidden[i]).then(|| {
                    next += 1;
                    next - 1
                })
            })
            .collect();
        v.relayout(m, areas);
        v
    }

    fn relayout(&mut self, m: &Metrics, areas: &HudAreas) {
        self.positions = character_positions(
            m,
            areas,
            &self.types,
            &self.hidden,
            self.layout,
            &self.positions,
        );
        if let Some(p) = &self.panel {
            layout::health_positions(m, p, &self.types, &mut self.positions);
        }
        let (geoms, dirs) = self.positions.iter().map(|&p| character_slot(m, p)).unzip();
        self.geoms = geoms;
        self.dirs = dirs;
    }

    /// Follows the model: visibility, lock and the open panel.
    fn sync(&mut self, m: &Metrics, areas: &HudAreas, c: &HudCharacter, model: &HudModel) {
        let panel = model.health_panel.as_ref().filter(|p| p.owner == c.owner);
        self.hidden = hidden_slots(c, panel);
        self.locked = c.locked;
        // The overlay changes with every frame of its animation.
        let place = |p: Option<&HealthPanel>| p.map(|p| (p.area, p.limbs.clone()));
        if place(self.panel.as_ref()) != place(panel) {
            self.panel = panel.cloned();
            self.relayout(m, areas);
        }
    }
}

/// Slot visibility of a character inventory (§2.10). `panel`: the open
/// prosthesis panel of this character.
pub fn hidden_slots(c: &HudCharacter, panel: Option<&HealthPanel>) -> Vec<bool> {
    (0..c.types.len())
        .map(|i| {
            let t = c.types[i];
            let items = c.slots.get(i).map_or(&[][..], Vec::as_slice);
            if layout::is_hand(t) && items.is_empty() {
                return true;
            }
            if layout::is_health(t) {
                return panel.is_none() || (c.dead && items.is_empty());
            }
            let Some(&first) = items.first() else {
                return false;
            };
            if t == slot::RIGHT_HAND && c.in_slot_type(first, slot::LEFT_HAND) {
                return true;
            }
            t != slot::ANY && c.in_slot_type(first, slot::ANY)
        })
        .collect()
}

/// The container window of the selected item.
#[derive(Debug, Clone)]
struct WindowView {
    item: ItemId,
    inv: InvKey,
    capacity: usize,
    frame: Rect,
    content: Rect,
    label: Option<(String, [i32; 2], f32)>,
    /// Container type line and tooltip (§4.5).
    type_line: Option<(String, String)>,
    /// Where the type line was drawn (tooltip hover).
    type_rect: Option<Rect>,
    buttons: Vec<(Rect, bool)>,
    grid: Grid,
    style: String,
    margin: [i32; 2],
    draggable: bool,
    screen: (i32, i32),
}

/// A container grid inside a machine interface.
#[derive(Debug, Clone)]
struct EmbeddedView {
    inv: InvKey,
    area: Rect,
    capacity: usize,
    grid: Grid,
}

/// Movable sub-inventory window state (§3.5).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Movable {
    handle: Rect,
    original: [i32; 2],
    saved: [i32; 2],
    placed: bool,
    queued: bool,
}

/// An open sub-inventory (§3.2, §8.9).
#[derive(Debug, Clone)]
struct OpenSub {
    parent: SlotRef,
    item: ItemId,
    inv: InvKey,
    open: f32,
    hide_timer: f32,
    equipped: bool,
    hiding: bool,
    layout: Option<SubLayout>,
    hover: Rect,
    background: Option<Rect>,
    movable: Option<Movable>,
}

/// The selected slot (§1.2).
#[derive(Debug, Clone, PartialEq)]
struct Selected {
    slot: SlotRef,
    item: Option<ItemId>,
    is_sub: bool,
}

/// Who consumes a double click (§8.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Actor {
    Own,
    Grabbed,
}

/// Double-click detection (`gui-layout.md` §6).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct DoubleClick {
    press: [f32; 2],
    timer: f32,
}

impl DoubleClick {
    fn update(&mut self, input: &HudInput, screen_h: i32) -> bool {
        self.timer = (self.timer + input.dt).min(1.0e6);
        if input.primary_down {
            self.press = input.mouse;
        }
        if !input.primary_clicked {
            return false;
        }
        let d = ((input.mouse[0] - self.press[0]).powi(2)
            + (input.mouse[1] - self.press[1]).powi(2))
        .sqrt();
        let limit = (15.0 * screen_h as f32 / 1080.0).max(10.0);
        let mut double = false;
        if self.timer < 0.4 && d < limit {
            double = true;
            self.timer = 0.4;
        } else if self.timer < 0.4 {
            self.press = input.mouse;
        }
        if !double && d < limit {
            self.timer = 0.0;
        }
        double
    }
}

/// The inventory interface state (§1.2).
#[derive(Debug, Clone)]
pub struct InventoryHud {
    m: Metrics,
    scales: (u32, u32, f32, f32),
    areas: HudAreas,
    own: Option<CharView>,
    grabbed: Option<CharView>,
    window: Option<WindowView>,
    embedded: Vec<EmbeddedView>,
    subs: Vec<OpenSub>,
    selected: Option<Selected>,
    dragged: Vec<ItemId>,
    dragging_slot: Option<SlotRef>,
    double_clicked: Vec<ItemId>,
    double_actor: Option<Actor>,
    flashes: HashMap<SlotRef, Flash>,
    hovered: Vec<SlotRef>,
    equip_states: HashMap<SlotRef, ButtonState>,
    equip_tooltips: HashMap<SlotRef, String>,
    hovered_equip: Option<SlotRef>,
    mouse_on_inventory: bool,
    mouse: [f32; 2],
    double: DoubleClick,
    time: f32,
    window_drag: Option<[f32; 2]>,
    frame_offsets: HashMap<ItemId, [i32; 2]>,
    sub_drag: Option<usize>,
    button_hover: Option<usize>,
    contextual: bool,
    drop_glow: Option<SlotRef>,
    frame_border_cap: Option<[i32; 2]>,
}

/// The item inventory a slot reference belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotOwner {
    Own,
    Grabbed,
    Window,
    Embedded(usize),
    Sub(usize),
}

impl InventoryHud {
    /// A new interface for a `w`×`h` screen and the scale settings.
    pub fn new(w: u32, h: u32, hud_scale: f32, inventory_scale: f32) -> Self {
        let m = Metrics::new(w, h, hud_scale, inventory_scale);
        Self {
            areas: HudAreas::new(&m, m.h - 30),
            m,
            scales: (w, h, hud_scale, inventory_scale),
            own: None,
            grabbed: None,
            window: None,
            embedded: Vec::new(),
            subs: Vec::new(),
            selected: None,
            dragged: Vec::new(),
            dragging_slot: None,
            double_clicked: Vec::new(),
            double_actor: None,
            flashes: HashMap::default(),
            hovered: Vec::new(),
            equip_states: HashMap::default(),
            equip_tooltips: HashMap::default(),
            hovered_equip: None,
            mouse_on_inventory: false,
            mouse: [0.0; 2],
            double: DoubleClick {
                press: [0.0; 2],
                timer: f32::MAX,
            },
            time: 0.0,
            window_drag: None,
            frame_offsets: HashMap::default(),
            sub_drag: None,
            button_hover: None,
            contextual: false,
            drop_glow: None,
            frame_border_cap: None,
        }
    }

    /// Changes the screen size or scales (§2.13): slots are rebuilt.
    pub fn resize(&mut self, w: u32, h: u32, hud_scale: f32, inventory_scale: f32) {
        if self.scales == (w, h, hud_scale, inventory_scale) {
            return;
        }
        self.scales = (w, h, hud_scale, inventory_scale);
        self.m = Metrics::new(w, h, hud_scale, inventory_scale);
        self.areas = HudAreas::new(&self.m, self.m.h - 30);
        self.own = None;
        self.grabbed = None;
        self.window = None;
        self.embedded.clear();
        for s in &mut self.subs {
            if let Some(mv) = &mut s.movable {
                mv.saved = mv.original;
                mv.queued = true;
                mv.placed = false;
            }
        }
    }

    /// The geometry used now.
    pub fn metrics(&self) -> &Metrics {
        &self.m
    }

    /// The HUD areas (inventory top, item HUD area).
    pub fn areas(&self) -> &HudAreas {
        &self.areas
    }

    /// Items being dragged.
    pub fn dragged(&self) -> &[ItemId] {
        &self.dragged
    }

    /// Drops every drag without moving anything: the dragged items and a
    /// dragged inventory (opening the pause menu, `pause-menu.md` §3.1).
    pub fn cancel_drag(&mut self) {
        self.dragged.clear();
        self.dragging_slot = None;
        self.sub_drag = None;
        self.window_drag = None;
    }

    /// The mouse was on the inventory in the last update.
    pub fn mouse_on_inventory(&self) -> bool {
        self.mouse_on_inventory
    }

    /// The cursor the inventory asks for (§8.10), `None` when the mouse
    /// is not on it: dragging while items or a window are dragged, move
    /// over a movable handle, hand over a hovered slot or equip button.
    pub fn cursor_kind(&self) -> Option<crate::style::CursorKind> {
        use crate::style::CursorKind;
        if !self.dragged.is_empty() || self.window_drag.is_some() {
            return Some(CursorKind::Dragging);
        }
        if !self.mouse_on_inventory {
            return None;
        }
        if self.sub_drag.is_some() {
            return Some(CursorKind::Move);
        }
        if self.selected.is_some() || self.hovered_equip.is_some() {
            return Some(CursorKind::Hand);
        }
        Some(CursorKind::Default)
    }

    /// Items whose sub-inventory is open and kept open while equipped, by
    /// slot index (*take from container*, `inventory.md` §12.3).
    pub fn open_equipped(&self) -> Vec<ItemId> {
        let mut out: Vec<(usize, ItemId)> = self
            .subs
            .iter()
            .filter(|s| s.equipped)
            .map(|s| (s.parent.slot, s.item))
            .collect();
        out.sort_by_key(|e| e.0);
        out.into_iter().map(|e| e.1).collect()
    }

    /// The selected slot.
    pub fn selected_slot(&self) -> Option<SlotRef> {
        self.selected.as_ref().map(|s| s.slot)
    }

    /// Open sub-inventories: (parent slot, container item).
    pub fn open_subs(&self) -> Vec<(SlotRef, ItemId)> {
        self.subs.iter().map(|s| (s.parent, s.item)).collect()
    }

    /// The current rect of a shown slot (with its draw offset).
    pub fn slot_rect(&self, s: SlotRef) -> Option<Rect> {
        self.geom(s).map(|(g, off, _)| offset(g.rect, off))
    }

    /// The current equip button rect of a character slot.
    pub fn equip_rect(&self, s: SlotRef) -> Option<Rect> {
        let (g, off, dir) = self.geom(s)?;
        Some(self.m.equip_button(g.rect, dir, off))
    }

    /// The container window's frame.
    pub fn window_frame(&self) -> Option<Rect> {
        self.window.as_ref().map(|w| w.frame)
    }

    // ---- lookups ----

    fn owner_of(&self, inv: InvKey) -> Option<SlotOwner> {
        if self.own.as_ref().is_some_and(|v| v.inv == inv) {
            return Some(SlotOwner::Own);
        }
        if self.grabbed.as_ref().is_some_and(|v| v.inv == inv) {
            return Some(SlotOwner::Grabbed);
        }
        if self.window.as_ref().is_some_and(|w| w.inv == inv) {
            return Some(SlotOwner::Window);
        }
        if let Some(i) = self.embedded.iter().position(|e| e.inv == inv) {
            return Some(SlotOwner::Embedded(i));
        }
        self.subs
            .iter()
            .position(|s| s.inv == inv && s.layout.is_some())
            .map(SlotOwner::Sub)
    }

    /// Geometry, draw offset and direction of a shown slot.
    fn geom(&self, s: SlotRef) -> Option<(SlotGeom, [f32; 2], i32)> {
        match self.owner_of(s.inv)? {
            SlotOwner::Own | SlotOwner::Grabbed => {
                let v = if self.own.as_ref().is_some_and(|v| v.inv == s.inv) {
                    self.own.as_ref()?
                } else {
                    self.grabbed.as_ref()?
                };
                Some((*v.geoms.get(s.slot)?, [0.0; 2], *v.dirs.get(s.slot)?))
            }
            SlotOwner::Window => {
                let w = self.window.as_ref()?;
                Some((*w.grid.slots.get(s.slot)?, [0.0; 2], -1))
            }
            SlotOwner::Embedded(i) => {
                let e = self.embedded.get(i)?;
                Some((*e.grid.slots.get(s.slot)?, [0.0; 2], -1))
            }
            SlotOwner::Sub(i) => {
                let sub = &self.subs[i];
                let l = sub.layout.as_ref()?;
                Some((*l.slots.get(s.slot)?, l.draw_offset, -1))
            }
        }
    }

    fn slot_items<'a>(&self, model: &'a HudModel, s: SlotRef) -> &'a [ItemId] {
        let from = |slots: &'a [Vec<ItemId>]| slots.get(s.slot).map_or(&[][..], Vec::as_slice);
        if let Some(c) = model.own.as_ref().filter(|c| c.inv == s.inv) {
            return from(&c.slots);
        }
        if let Some(c) = model.grabbed.as_ref().filter(|c| c.inv == s.inv) {
            return from(&c.slots);
        }
        if let Some(e) = model.embedded.iter().find(|e| e.container.inv == s.inv) {
            return from(&e.container.slots);
        }
        model
            .items
            .values()
            .filter_map(|i| i.container.as_ref())
            .find(|c| c.inv == s.inv)
            .map_or(&[][..], |c| from(&c.slots))
    }

    fn container_of_inv<'a>(&self, model: &'a HudModel, inv: InvKey) -> Option<&'a HudContainer> {
        if let Some(e) = model.embedded.iter().find(|e| e.container.inv == inv) {
            return Some(&e.container);
        }
        model
            .items
            .values()
            .filter_map(|i| i.container.as_ref())
            .find(|c| c.inv == inv)
    }

    fn character_view(&self, inv: InvKey) -> Option<&CharView> {
        self.own
            .as_ref()
            .filter(|v| v.inv == inv)
            .or_else(|| self.grabbed.as_ref().filter(|v| v.inv == inv))
    }

    // ---- update ----

    /// Runs one frame of input (§8). `gui_mouse_on`: another GUI component
    /// is under the mouse.
    pub fn update(
        &mut self,
        input: &HudInput,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
    ) -> HudOutput {
        let mut out = HudOutput::default();
        self.time += input.dt;
        self.mouse = input.mouse;
        let double = self.double.update(input, self.m.h);
        self.contextual = input.contextual;
        for f in self.flashes.values_mut() {
            f.elapsed += input.dt;
        }
        self.flashes.retain(|_, f| f.elapsed < f.total());
        self.sync_views(model);
        self.hovered.clear();
        self.hovered_equip = None;

        // §8.4: drags lose items the character can no longer reach and end
        // when their items are gone.
        self.dragged
            .retain(|&i| model.items.contains_key(&i) && backend.can_interact(i));
        if self.dragged.is_empty() {
            self.dragging_slot = None;
        }

        // Mouse on the inventory (§8.2), computed from this frame's
        // geometry (the original reads last frame's flag).
        let (on_inventory, on_sub_hover) = self.compute_mouse_on(model, input.mouse);
        self.mouse_on_inventory = on_inventory;
        out.mouse_on_inventory = on_inventory;
        out.mouse_on_window = self
            .window
            .as_ref()
            .is_some_and(|w| w.frame.contains(input.mouse));

        // Container window: its buttons, frame drag and slot updates (tick
        // step 8, before the characters).
        self.update_window(input, model, backend, &mut out, double, on_sub_hover);
        self.update_embedded(input, model, double);

        // Own inventory (§8.3–§8.11).
        if let Some(own) = &model.own {
            if own.locked {
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|s| s.slot.inv == own.inv)
                {
                    self.selected = None;
                }
                self.subs.clear();
            } else {
                self.update_character(Actor::Own, input, model, backend, &mut out, double);
            }
        } else {
            self.subs.clear();
            self.selected = None;
            self.dragged.clear();
            self.dragging_slot = None;
        }
        if model.grabbed.is_some() && !model.grabbed.as_ref().is_some_and(|g| g.locked) {
            self.update_character(Actor::Grabbed, input, model, backend, &mut out, double);
        }

        if self.dragged.is_empty()
            && input.primary_clicked
            && let Some(s) = &self.selected
        {
            out.order = self.offered_order(model, s.slot);
        }

        // Drag release (§8.5).
        if !self.dragged.is_empty() && !input.primary_held {
            self.release(model, backend, &mut out);
        }
        // A selection that no longer passes the selection test is cleared;
        // a selection the mouse left is dropped too (the slot updates keep
        // the hovered one).
        if let Some(s) = &self.selected
            && (self.geom(s.slot).is_none() || !self.hovered.contains(&s.slot))
        {
            self.selected = None;
        }
        // The drop target glow of the hovered slot (§5.1 step 5).
        self.drop_glow = None;
        if let (Some(&first), Some(sel)) = (self.dragged.first(), &self.selected) {
            let s = sel.slot;
            let into_item = self.slot_items(model, s).first().copied().is_some_and(|x| {
                model
                    .items
                    .get(&x)
                    .and_then(|i| i.container.as_ref())
                    .is_some_and(|c| c.allow_drag_and_drop && c.draw_inventory)
                    && backend.container_can_take(x, first)
            });
            if backend.can_put(s.inv, s.slot, first) || into_item {
                self.drop_glow = Some(s);
            }
        }
        out
    }

    /// Creates, rebuilds or drops the shown inventories to match the model.
    fn sync_views(&mut self, model: &HudModel) {
        match &model.own {
            Some(c) => {
                let rebuild = self
                    .own
                    .as_ref()
                    .is_none_or(|v| v.owner != c.owner || v.types != c.types || v.inv != c.inv);
                if rebuild {
                    let layout = self.own.as_ref().map_or(CharLayout::Default, |v| v.layout);
                    self.own = Some(CharView::new(&self.m, &self.areas, c, layout));
                    self.update_inventory_top();
                }
                if let Some(v) = &mut self.own {
                    v.sync(&self.m, &self.areas, c, model);
                }
            }
            None => self.own = None,
        }
        match &model.grabbed {
            Some(c) => {
                let rebuild = self
                    .grabbed
                    .as_ref()
                    .is_none_or(|v| v.owner != c.owner || v.types != c.types || v.inv != c.inv);
                if rebuild {
                    self.grabbed = Some(CharView::new(&self.m, &self.areas, c, CharLayout::Left));
                }
                if let Some(v) = &mut self.grabbed {
                    v.sync(&self.m, &self.areas, c, model);
                }
            }
            None => self.grabbed = None,
        }
        // Containers inside machine interfaces (§3.1 with a target rect).
        let stale = self.embedded.len() != model.embedded.len()
            || self.embedded.iter().zip(&model.embedded).any(|(v, e)| {
                v.inv != e.container.inv
                    || v.area != e.area
                    || v.capacity != e.container.slots.len()
            });
        if stale {
            self.embedded = model
                .embedded
                .iter()
                .map(|e| EmbeddedView {
                    inv: e.container.inv,
                    area: e.area,
                    capacity: e.container.slots.len(),
                    grid: item_grid(
                        &self.m,
                        e.container.slots.len(),
                        e.container.slots_per_row,
                        Some(e.area),
                    ),
                })
                .collect();
        }
        // The window of the selected item's container.
        let wanted = model.window.as_ref().and_then(|w| {
            let item = model.items.get(&w.item)?;
            let c = item.container.as_ref()?;
            c.draw_inventory.then_some((w, c))
        });
        match wanted {
            Some((w, c)) => {
                let stale = self.window.as_ref().is_none_or(|v| {
                    v.item != w.item
                        || v.inv != c.inv
                        || v.capacity != c.slots.len()
                        || v.screen != (self.m.w, self.m.h)
                });
                if stale {
                    self.window = None;
                    self.window = Some(self.build_window(w, c));
                }
            }
            None => {
                self.window = None;
                self.window_drag = None;
            }
        }
    }

    /// The layout of the own inventory follows the health window and the
    /// grabbed character (§2.3); applied after drawing.
    fn wanted_layout(model: &HudModel) -> CharLayout {
        if model.health_window_open || model.grabbed.is_some() {
            CharLayout::Right
        } else {
            CharLayout::Default
        }
    }

    /// Applies a pending layout change (called after the inventory was
    /// drawn, so the first frame after a change shows the old positions).
    fn apply_layout(&mut self, layout: CharLayout) {
        let Some(v) = &mut self.own else { return };
        if v.layout == layout {
            return;
        }
        v.layout = layout;
        v.relayout(&self.m, &self.areas);
        if layout == CharLayout::Default {
            self.update_inventory_top();
        }
    }

    fn update_inventory_top(&mut self) {
        let Some(v) = &self.own else { return };
        if v.layout != CharLayout::Default {
            return;
        }
        let Some(first) = v.geoms.first() else { return };
        let top = self.m.equip_button(first.rect, v.dirs[0], [0.0; 2]).y - int(15.0 * self.m.g);
        if top != self.areas.inventory_top {
            self.areas = HudAreas::new(&self.m, top);
            if let Some(g) = &mut self.grabbed {
                g.relayout(&self.m, &self.areas);
            }
            self.window = None;
        }
    }

    // ---- §8.2 mouse on inventory ----

    /// Is `mouse` on a slot of any shown inventory, or is an item dragged?
    pub fn mouse_on_slot(&self, model: &HudModel, mouse: [f32; 2]) -> bool {
        self.compute_mouse_on(model, mouse).0
    }

    fn compute_mouse_on(&self, model: &HudModel, mouse: [f32; 2]) -> (bool, bool) {
        if model.own.is_none() {
            return (false, false);
        }
        if self
            .subs
            .iter()
            .any(|s| s.layout.is_some() && s.hover.contains(mouse))
        {
            return (true, true);
        }
        if !self.dragged.is_empty() || self.sub_drag.is_some() || self.window_drag.is_some() {
            return (true, false);
        }
        for (view, c) in [
            (self.own.as_ref(), model.own.as_ref()),
            (self.grabbed.as_ref(), model.grabbed.as_ref()),
        ] {
            let (Some(v), Some(c)) = (view, c) else {
                continue;
            };
            for i in 0..v.geoms.len() {
                if v.hidden.get(i).copied().unwrap_or(true) {
                    continue;
                }
                if v.geoms[i].interact.contains(mouse) {
                    return (true, false);
                }
                let filled = c.slots.get(i).is_some_and(|s| !s.is_empty());
                if filled
                    && !layout::is_health(v.types[i])
                    && self
                        .m
                        .equip_button(v.geoms[i].rect, v.dirs[i], [0.0; 2])
                        .contains(mouse)
                {
                    return (true, false);
                }
            }
        }
        if let Some(w) = &self.window
            && w.grid.slots.iter().any(|g| {
                g.interact.contains(mouse)
                    || self.m.equip_button(g.rect, -1, [0.0; 2]).contains(mouse)
            })
        {
            return (true, false);
        }
        if self
            .embedded
            .iter()
            .any(|e| e.grid.slots.iter().any(|g| g.interact.contains(mouse)))
        {
            return (true, false);
        }
        (false, false)
    }

    // ---- §8.3 slot update ----

    /// The take rule of §8.4 applied to a slot's interactable items.
    fn take(input: &HudInput, items: &[ItemId]) -> Vec<ItemId> {
        if input.take_half {
            items[items.len() / 2..].to_vec()
        } else if input.take_one {
            items.first().copied().into_iter().collect()
        } else {
            items.to_vec()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn slot_update(
        &mut self,
        s: SlotRef,
        interact: Rect,
        is_sub: bool,
        locked: bool,
        actor: Actor,
        input: &HudInput,
        model: &HudModel,
        double: bool,
    ) {
        let items = self.slot_items(model, s).to_vec();
        let mut mouse_on = interact.contains(input.mouse)
            && !locked
            && self.mouse_on_inventory
            && !(input.primary_held && input.secondary_held);
        if let Some(sel) = &self.selected
            && sel.slot != s
        {
            if sel.is_sub && !is_sub {
                mouse_on = false;
            } else if is_sub && !sel.is_sub && mouse_on {
                self.selected = None;
            }
        }
        let other_selected = self.selected.as_ref().is_some_and(|sel| sel.slot != s);
        if !mouse_on
            || !(!self.dragged.is_empty() || !other_selected)
            || self.sub_drag.is_some()
            || self.window_drag.is_some()
        {
            return;
        }
        self.hovered.push(s);
        let first = items.first().copied();
        let reselect = match &self.selected {
            None => true,
            Some(sel) => (!sel.is_sub && is_sub) || (sel.slot == s && sel.item != first),
        };
        if reselect {
            self.selected = Some(Selected {
                slot: s,
                item: first,
                is_sub,
            });
        }
        let interactable: Vec<ItemId> = items
            .iter()
            .copied()
            .filter(|i| {
                model
                    .items
                    .get(i)
                    .is_some_and(|x| x.interactable && !x.stuck_in_hand)
            })
            .collect();
        if interactable.is_empty() {
            return;
        }
        if self.dragged.is_empty() {
            // The icon of an order takes the click (§5.6).
            if self.offered_order(model, s).is_some() {
                return;
            }
            if input.primary_down {
                self.dragging_slot = Some(s);
                self.dragged = Self::take(input, &interactable);
            }
        } else if !input.primary_held && double {
            self.double_clicked = Self::take(input, &interactable);
            self.double_actor = Some(actor);
        }
    }

    // ---- character inventory update ----

    fn update_character(
        &mut self,
        actor: Actor,
        input: &HudInput,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
        out: &mut HudOutput,
        double: bool,
    ) {
        let (view, chr) = match actor {
            Actor::Own => (self.own.clone(), model.own.as_ref()),
            Actor::Grabbed => (self.grabbed.clone(), model.grabbed.as_ref()),
        };
        let (Some(view), Some(chr)) = (view, chr) else {
            return;
        };
        // Slot updates for visible slots.
        for i in 0..view.geoms.len() {
            if view.hidden.get(i).copied().unwrap_or(true) {
                continue;
            }
            let s = SlotRef {
                inv: view.inv,
                slot: i,
            };
            self.slot_update(
                s,
                view.geoms[i].interact,
                false,
                chr.locked,
                actor,
                input,
                model,
                double,
            );
        }
        // Sub-inventories (§8.9).
        self.update_subs(actor, &view, chr, input, model, double);
        // Double clicks registered for this inventory (§8.6).
        if self.double_actor == Some(actor) && !self.double_clicked.is_empty() {
            let items = std::mem::take(&mut self.double_clicked);
            self.double_actor = None;
            let (who, selector) = match actor {
                Actor::Own => (chr.owner, None),
                Actor::Grabbed => (chr.owner, model.own.as_ref().map(|o| o.owner)),
            };
            self.run_quick(
                who,
                selector,
                &items,
                QuickKind::DoubleClick,
                model,
                backend,
                out,
            );
        }
        // Equip buttons (§6.4).
        self.update_equip_buttons(actor, &view, chr, input, model, backend, out);
        // Number keys, own inventory only (§8.8).
        if actor == Actor::Own {
            for i in 0..view.geoms.len() {
                let Some(k) = view.keys.get(i).copied().flatten() else {
                    continue;
                };
                if k >= 10 || !input.hotkeys[k] {
                    continue;
                }
                let items: Vec<ItemId> = chr.slots[i]
                    .iter()
                    .copied()
                    .filter(|x| !self.dragged.contains(x))
                    .collect();
                if items.is_empty() {
                    continue;
                }
                self.run_quick(
                    chr.owner,
                    None,
                    &items,
                    QuickKind::Hotkey,
                    model,
                    backend,
                    out,
                );
            }
        }
    }

    /// Runs a quick action and its interface effects (§8.6).
    #[allow(clippy::too_many_arguments)]
    fn run_quick(
        &mut self,
        actor: ItemId,
        selector: Option<ItemId>,
        items: &[ItemId],
        kind: QuickKind,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
        out: &mut HudOutput,
    ) {
        let open = self.open_equipped();
        let result = backend.quick_use(actor, selector, items, kind, &open);
        match result.action {
            None | Some(QuickUse::None) => {}
            // Matches original behaviour: *drop* returns at once, nothing
            // happens (inventory-hud.md §14 quirk 1); treatment goes to the
            // health window without a sound here.
            Some(QuickUse::Drop) => return,
            Some(QuickUse::UseTreatment) => {
                // §8.6: the health window takes it, the mouse position
                // ignored (`medical-treatment.md` §2.2).
                for &item in items {
                    if backend.treat(item, None) {
                        break;
                    }
                }
                return;
            }
            Some(action) => {
                if action == QuickUse::OpenProstheticInterface {
                    out.open_prosthetics = true;
                }
                if result.moved.is_empty() {
                    // As in the original, opening the panel sounds so too.
                    out.sounds.push(UiSound::PickItemFail);
                } else {
                    out.sounds.push(UiSound::PickItem);
                    let green = Color::rgba(154, 213, 163, 255);
                    for &item in &result.moved {
                        for (inv, k) in backend.slots_of(item) {
                            if self.owner_of(inv).is_some() {
                                self.flash(SlotRef { inv, slot: k }, Flash::new(green, 0.1, 0.4));
                            }
                        }
                    }
                    for &c in &result.receivers {
                        for (inv, k) in backend.slots_of(c) {
                            self.flash(SlotRef { inv, slot: k }, Flash::new(green, 0.1, 0.4));
                        }
                    }
                }
            }
        }
        let _ = model;
        self.dragged.clear();
        self.dragging_slot = None;
    }

    fn flash(&mut self, s: SlotRef, f: Flash) {
        self.flashes.insert(s, f);
    }

    #[allow(clippy::too_many_arguments)]
    fn update_equip_buttons(
        &mut self,
        actor: Actor,
        view: &CharView,
        chr: &HudCharacter,
        input: &HudInput,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
        out: &mut HudOutput,
    ) {
        let selector = match actor {
            Actor::Own => None,
            Actor::Grabbed => model.own.as_ref().map(|o| o.owner),
        };
        for i in 0..view.geoms.len() {
            // The health window covers the buttons of its slots.
            if view.hidden.get(i).copied().unwrap_or(true) || layout::is_health(view.types[i]) {
                continue;
            }
            let Some(&first) = chr.slots.get(i).and_then(|s| s.first()) else {
                continue;
            };
            let Some(item) = model.items.get(&first) else {
                continue;
            };
            if !show_equip_button(item, chr) {
                continue;
            }
            let s = SlotRef {
                inv: view.inv,
                slot: i,
            };
            let rect = self
                .m
                .equip_button(view.geoms[i].rect, view.dirs[i], [0.0; 2]);
            let hovered = rect.contains(input.mouse)
                && !(input.primary_held && input.secondary_held)
                && self.dragged.is_empty();
            if !hovered {
                self.equip_states.insert(s, ButtonState::None);
                continue;
            }
            self.hovered_equip = Some(s);
            self.equip_states.insert(s, ButtonState::Hover);
            let open = self.open_equipped();
            let choice =
                backend.quick_choice(chr.owner, selector, first, QuickKind::EquipButton, &open);
            if choice == QuickUse::Drop {
                // The tooltip keeps its previous text (§14 quirk 2).
                continue;
            }
            self.equip_tooltips
                .insert(s, equip_tooltip_key(choice, item, chr, model));
            if input.primary_held {
                self.equip_states.insert(s, ButtonState::Pressed);
            }
            if input.primary_clicked {
                let items = vec![first];
                self.run_quick(
                    chr.owner,
                    selector,
                    &items,
                    QuickKind::EquipButton,
                    model,
                    backend,
                    out,
                );
            }
        }
    }

    // ---- sub-inventories (§3.2, §3.3, §8.9) ----

    fn hover_available(&self, item: &HudItem, chr: &HudCharacter, model: &HudModel) -> bool {
        let keep = item
            .container
            .as_ref()
            .is_some_and(|c| c.keep_open_when_equipped);
        !(keep && model.grabbed.is_none() && chr.has_equipped(item.id))
    }

    fn update_subs(
        &mut self,
        actor: Actor,
        view: &CharView,
        chr: &HudCharacter,
        input: &HudInput,
        model: &HudModel,
        double: bool,
    ) {
        // 1. Clean the open set.
        let dragged = self.dragged.clone();
        self.subs.retain(|s| {
            let items = if s.parent.inv == view.inv {
                chr.slots.get(s.parent.slot).map(Vec::as_slice)
            } else {
                model
                    .items
                    .values()
                    .filter_map(|i| i.container.as_ref())
                    .find(|c| c.inv == s.parent.inv)
                    .and_then(|c| c.slots.get(s.parent.slot).map(Vec::as_slice))
            };
            items.is_some_and(|i| i.contains(&s.item)) && !dragged.contains(&s.item)
        });
        // 2. Lay out every open entry; mark those the mouse left.
        for idx in 0..self.subs.len() {
            if !self.belongs_to(idx, view.inv) {
                continue;
            }
            self.layout_sub(idx, model, input.dt);
            let available = model
                .items
                .get(&self.subs[idx].item)
                .is_some_and(|i| self.hover_available(i, chr, model))
                && !self.subs[idx].equipped;
            let sub = &mut self.subs[idx];
            if available && !sub.hover.contains(input.mouse) {
                sub.hiding = true;
            } else {
                sub.hiding = false;
                sub.hide_timer = sub.hide_timer.max(1.0);
            }
        }
        // Slot updates inside open sub-inventories (only when not
        // animating).
        for idx in 0..self.subs.len() {
            if !self.belongs_to(idx, view.inv) {
                continue;
            }
            let sub = &self.subs[idx];
            if !(sub.open >= 0.99 || sub.open < 0.01) {
                continue;
            }
            let Some(l) = sub.layout.clone() else {
                continue;
            };
            let inv = sub.inv;
            let locked = self.container_of_inv(model, inv).is_some_and(|c| c.locked);
            for (k, g) in l.slots.iter().enumerate() {
                let s = SlotRef { inv, slot: k };
                self.slot_update(
                    s,
                    offset(g.interact, l.draw_offset),
                    true,
                    locked,
                    actor,
                    input,
                    model,
                    double,
                );
            }
        }
        // 3. Show the selected slot's container.
        if let Some(sel) = self.selected.clone()
            && (sel.slot.inv == view.inv
                || self
                    .subs
                    .iter()
                    .enumerate()
                    .any(|(i, s)| s.inv == sel.slot.inv && self.belongs_to(i, view.inv)))
            && let Some(item) = self.slot_items(model, sel.slot).first().copied()
            && let Some(x) = model.items.get(&item)
            && x.container.as_ref().is_some_and(|c| c.draw_inventory)
            && self.hover_available(x, chr, model)
            && !self
                .subs
                .iter()
                .any(|s| s.parent == sel.slot && s.item == item)
        {
            self.show(sel.slot, item, false, model);
        }
        // 4. Hide the marked ones.
        for s in &mut self.subs {
            if s.hiding {
                s.hide_timer -= input.dt;
            }
        }
        self.subs.retain(|s| s.hide_timer >= 0.25);
        // 5. Kept-open equipped containers.
        if actor == Actor::Own && model.grabbed.is_none() {
            let own_inv = view.inv;
            let other_chars: Vec<InvKey> = model.grabbed.iter().map(|g| g.inv).collect();
            self.subs.retain(|s| !other_chars.contains(&s.parent.inv));
            let held_keep: Vec<ItemId> = chr
                .slots
                .iter()
                .zip(&chr.types)
                .filter(|(_, t)| layout::is_hand(**t))
                .filter_map(|(s, _)| s.first().copied())
                .filter(|i| {
                    model
                        .items
                        .get(i)
                        .and_then(|x| x.container.as_ref())
                        .is_some_and(|c| c.keep_open_when_equipped)
                })
                .collect();
            let mut distinct = held_keep.clone();
            distinct.dedup();
            let two_different = distinct.len() > 1;
            for i in 0..view.geoms.len() {
                if view.hidden.get(i).copied().unwrap_or(true) {
                    continue;
                }
                let Some(&item) = chr.slots.get(i).and_then(|s| s.first()) else {
                    continue;
                };
                let Some(x) = model.items.get(&item) else {
                    continue;
                };
                let keep = x
                    .container
                    .as_ref()
                    .is_some_and(|c| c.keep_open_when_equipped && c.draw_inventory);
                if !keep || !chr.has_equipped(item) || two_different || self.dragged.contains(&item)
                {
                    continue;
                }
                let s = SlotRef {
                    inv: own_inv,
                    slot: i,
                };
                if self.subs.iter().any(|o| o.parent == s && o.item == item) {
                    continue;
                }
                // Only one slot of a held item opens it.
                if self.subs.iter().any(|o| o.item == item) {
                    continue;
                }
                self.show(s, item, true, model);
            }
        }
    }

    /// Is open entry `idx` (transitively) a pop-up of inventory `inv`?
    fn belongs_to(&self, idx: usize, inv: InvKey) -> bool {
        let mut parent = self.subs[idx].parent.inv;
        for _ in 0..16 {
            if parent == inv {
                return true;
            }
            match self.subs.iter().find(|s| s.inv == parent) {
                Some(p) => parent = p.parent.inv,
                None => return false,
            }
        }
        false
    }

    /// Shows a sub-inventory (§8.9 *Show*).
    fn show(&mut self, parent: SlotRef, item: ItemId, equipped: bool, model: &HudModel) {
        let Some(x) = model.items.get(&item) else {
            return;
        };
        let Some(c) = x.container.as_ref() else {
            return;
        };
        let movable = c.movable_frame && c.keep_open_when_equipped;
        let mut sub = OpenSub {
            parent,
            item,
            inv: c.inv,
            open: if equipped { 1.0 } else { 0.0 },
            hide_timer: 1.0,
            equipped,
            hiding: false,
            layout: None,
            hover: Rect::default(),
            background: None,
            movable: (movable && equipped).then_some(Movable {
                handle: Rect::default(),
                original: [0, 0],
                saved: [0, 0],
                placed: false,
                queued: true,
            }),
        };
        self.subs.push(sub.clone());
        let idx = self.subs.len() - 1;
        self.layout_sub(idx, model, 0.0);
        sub = self.subs[idx].clone();
        if equipped
            && !movable
            && self
                .subs
                .iter()
                .enumerate()
                .any(|(i, o)| i != idx && intersects(o.hover, sub.hover))
        {
            self.subs.pop();
            return;
        }
        let hover = sub.hover;
        let mut i = 0;
        while i < self.subs.len() {
            if i != idx
                && i < self.subs.len()
                && intersects(self.subs[i].hover, hover)
                && !self.subs[i].equipped
            {
                self.subs.remove(i);
                continue;
            }
            i += 1;
        }
    }

    /// Lays out open entry `idx` and advances its open state (§3.2, §3.3).
    fn layout_sub(&mut self, idx: usize, model: &HudModel, dt: f32) {
        let parent = self.subs[idx].parent;
        let Some((pg, poff, dir)) = self.geom(parent) else {
            return;
        };
        let item = self.subs[idx].item;
        let Some(c) = model.items.get(&item).and_then(|x| x.container.as_ref()) else {
            return;
        };
        let parent_rect = offset(pg.rect, poff);
        let parent_equip = self.m.equip_button(pg.rect, dir, poff);
        let in_default = self
            .character_view(parent.inv)
            .is_none_or(|v| v.layout == CharLayout::Default);
        {
            let sub = &mut self.subs[idx];
            if sub.movable.is_some() && in_default {
                sub.open = 1.0;
                sub.hide_timer = sub.hide_timer.max(1.0);
            } else if sub.hide_timer >= 0.5 {
                sub.open = (sub.open + 8.0 * dt).min(1.0);
            } else {
                sub.open = (sub.open - 5.0 * dt).max(0.0);
            }
        }
        let sub = &self.subs[idx];
        let moved = sub
            .movable
            .filter(|mv| mv.placed && in_default)
            .map(|mv| [mv.saved[0] - mv.original[0], mv.saved[1] - mv.original[1]]);
        let l = layout::sub_inventory(
            &self.m,
            &SubParams {
                parent: parent_rect,
                parent_equip,
                dir,
                capacity: c.slots.len(),
                slots_per_row: c.slots_per_row,
                open: sub.open,
                moved,
            },
        );
        let pad = 5.0 * self.m.u;
        let grid = Grid {
            slots: l.slots.clone(),
            padding: [pad, pad + self.m.ih as f32, pad, pad],
        };
        let background = grid.background(l.draw_offset);
        let mut movable = sub.movable;
        if let Some(mv) = &mut movable
            && in_default
        {
            if mv.queued {
                if let Some(bg) = background {
                    mv.handle = Rect::new(
                        bg.x,
                        bg.y - int(40.0 * self.m.u),
                        bg.w,
                        int(40.0 * self.m.u),
                    );
                    let c = mv.handle.center();
                    mv.original = c;
                    mv.saved = c;
                    mv.queued = false;
                    mv.placed = true;
                }
            } else if let Some(bg) = background {
                mv.handle.x = bg.x;
                mv.handle.y = bg.y - mv.handle.h;
            }
        }
        // Hover area (§3.3).
        let movable_mode = movable.is_some_and(|m| m.placed) && in_default;
        let mut hover = if movable_mode {
            let bg = background.unwrap_or(parent_rect);
            movable.map_or(bg, |m| union(bg, m.handle))
        } else {
            union(parent_rect, parent_equip)
        };
        for g in &l.slots {
            hover = union(hover, offset(g.interact, l.draw_offset));
        }
        if dir > 0 && hover.y < parent_rect.y {
            let bottom = hover.bottom();
            hover.y = parent_rect.y;
            hover.h = bottom - hover.y;
        }
        let hover = inflate(hover, int(10.0 * self.m.u), int(10.0 * self.m.u));
        let sub = &mut self.subs[idx];
        sub.layout = Some(l);
        sub.background = background;
        sub.movable = movable;
        sub.hover = hover;
    }

    // ---- container window (§4) ----

    fn build_window(&self, w: &HudWindow, c: &HudContainer) -> WindowView {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "layout").entered();
        let m = &self.m;
        let capacity = c.slots.len();
        let screen = Rect::new(0, 0, m.w, m.h);
        let Some(spec) = &w.frame else {
            let grid = item_grid(m, capacity, c.slots_per_row, None);
            return WindowView {
                item: w.item,
                inv: c.inv,
                capacity,
                frame: screen,
                content: screen,
                label: None,
                type_line: None,
                type_rect: None,
                buttons: Vec::new(),
                grid,
                style: String::new(),
                margin: [0, 0],
                draggable: false,
                screen: (m.w, m.h),
            };
        };
        let ui_w = abyssal_font::GuiScale::new(m.w as u32, m.h as u32, 1.0, 1.0).ui_width as i32;
        let parent = Rect::new(0, 0, ui_w, m.h);
        let size = crate::rect::size_from_relative(
            [parent.w, parent.h],
            spec.relative_size,
            crate::rect::ScaleBasis::Normal,
            spec.min_size,
            spec.max_size,
        );
        let mut frame = crate::rect::place(
            parent,
            spec.anchor,
            spec.pivot,
            size,
            crate::rect::Offsets {
                absolute: spec.absolute_offset,
                relative: spec.relative_offset,
                screen: [0, 0],
            },
        );
        if let Some(o) = self.frame_offsets.get(&w.item) {
            frame.x += o[0];
            frame.y += o[1];
        }
        frame = clamp_into(frame, self.areas.item_hud);
        let margin = window_margin(m, self.frame_border_cap);
        let content = Rect::new(
            frame.x + (frame.w - (frame.w - margin[0])) / 2,
            frame.y + (frame.h - (frame.h - margin[1])) / 2 + int(3.0 * m.slice),
            frame.w - margin[0],
            frame.h - margin[1],
        );
        let size = int(28.0 * m.slice).min(31);
        let row_h = size - 2 * (size / 6);
        let mut buttons = Vec::new();
        if capacity > 1 {
            let spacing = (size / 4) / 2;
            let mut x = content.right();
            for (show, sort) in [(w.merge_button, false), (w.sort_button, true)] {
                if !show {
                    continue;
                }
                x -= row_h;
                buttons.push((Rect::new(x, content.y + size / 6, row_h, row_h), sort));
                x -= spacing;
            }
        }
        let label = (!w.label.is_empty()).then(|| (w.label.clone(), [content.x, content.y], 0.0));
        let label_h = if label.is_some() { int(24.0 * m.g) } else { 0 };
        let inv_h =
            (content.h as f32 * (1.0 - label_h as f32 / content.h.max(1) as f32).max(0.5)) as i32;
        let inv_area = Rect::new(content.x, content.bottom() - inv_h, content.w, inv_h);
        let grid = item_grid(m, capacity, c.slots_per_row, Some(inv_area));
        WindowView {
            item: w.item,
            inv: c.inv,
            capacity,
            frame,
            content,
            label,
            type_line: w.container_type.clone().filter(|_| !w.label.is_empty()),
            type_rect: None,
            buttons,
            grid,
            style: spec.style.clone(),
            margin,
            draggable: spec.draggable,
            screen: (m.w, m.h),
        }
    }

    /// Re-lays the window's inventory area once the label height is known
    /// (the label is measured with the font while drawing).
    /// Remembers where the type line was drawn.
    fn set_type_rect(&mut self, r: Option<Rect>) {
        if let Some(w) = &mut self.window {
            w.type_rect = r;
        }
    }

    /// The window's container type tooltip under the mouse (§4.5).
    fn type_tooltip(&self) -> Option<(Rect, String)> {
        let w = self.window.as_ref()?;
        let r = w.type_rect?;
        let (_, tip) = w.type_line.as_ref()?;
        (!tip.is_empty() && r.contains(self.mouse)).then(|| (r, tip.clone()))
    }

    fn set_label_height(&mut self, height: i32) {
        let Some(w) = &mut self.window else { return };
        let Some(label) = &mut w.label else { return };
        if (label.2 - height as f32).abs() < 0.5 {
            return;
        }
        label.2 = height as f32;
        let content = w.content;
        let fraction = (height as f32 / content.h.max(1) as f32).min(1.0);
        let inv_h = (content.h as f32 * (1.0 - fraction).max(0.5)) as i32;
        let inv_area = Rect::new(content.x, content.bottom() - inv_h, content.w, inv_h);
        w.grid = item_grid(&self.m, w.capacity, w.grid_slots_per_row(), Some(inv_area));
    }

    fn update_window(
        &mut self,
        input: &HudInput,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
        out: &mut HudOutput,
        double: bool,
        on_sub_hover: bool,
    ) {
        let Some(w) = self.window.clone() else { return };
        // Buttons (sort and merge, §4.2 step 5, §4.4).
        self.button_hover = None;
        for (i, (r, sort)) in w.buttons.iter().enumerate() {
            if r.contains(input.mouse) && self.dragged.is_empty() {
                self.button_hover = Some(i);
                if input.primary_clicked {
                    if *sort {
                        backend.sort(w.item);
                    } else {
                        backend.merge(w.item);
                    }
                    out.sounds.push(UiSound::Select);
                }
            }
        }
        // Dragging the frame (§4.3).
        if let Some(start) = self.window_drag {
            if input.primary_held {
                let dx = (input.mouse[0] - start[0]) as i32;
                let dy = (input.mouse[1] - start[1]) as i32;
                if dx != 0 || dy != 0 {
                    let o = self.frame_offsets.entry(w.item).or_insert([0, 0]);
                    o[0] += dx;
                    o[1] += dy;
                    self.window_drag = Some(input.mouse);
                    self.window = None;
                    if let Some(win) = &model.window
                        && let Some(c) = model
                            .items
                            .get(&win.item)
                            .and_then(|i| i.container.as_ref())
                    {
                        self.window = Some(self.build_window(win, c));
                    }
                }
            } else {
                self.window_drag = None;
            }
        } else if w.draggable
            && input.primary_down
            && w.frame.contains(input.mouse)
            && !on_sub_hover
            && self.dragged.is_empty()
            && self.button_hover.is_none()
            && !w
                .grid
                .slots
                .iter()
                .any(|g| g.interact.contains(input.mouse))
        {
            self.window_drag = Some(input.mouse);
        }
        // Close by clicking outside the frame (`interaction.md` §14.3).
        if !out.mouse_on_inventory
            && !w.frame.contains(input.mouse)
            && !model.other_frames.iter().any(|f| f.contains(input.mouse))
            && (input.primary_down || input.secondary_clicked)
            && self.dragged.is_empty()
        {
            out.close_window = true;
        }
        let Some(w) = self.window.clone() else { return };
        let locked = self
            .container_of_inv(model, w.inv)
            .is_some_and(|c| c.locked);
        for (k, g) in w.grid.slots.iter().enumerate() {
            let s = SlotRef {
                inv: w.inv,
                slot: k,
            };
            self.slot_update(
                s,
                g.interact,
                false,
                locked,
                Actor::Own,
                input,
                model,
                double,
            );
        }
    }

    fn update_embedded(&mut self, input: &HudInput, model: &HudModel, double: bool) {
        for i in 0..self.embedded.len() {
            let e = self.embedded[i].clone();
            let locked = self
                .container_of_inv(model, e.inv)
                .is_some_and(|c| c.locked);
            for (k, g) in e.grid.slots.iter().enumerate() {
                let s = SlotRef {
                    inv: e.inv,
                    slot: k,
                };
                self.slot_update(
                    s,
                    g.interact,
                    false,
                    locked,
                    Actor::Own,
                    input,
                    model,
                    double,
                );
            }
        }
    }

    /// The slot rectangles of a container drawn inside a machine
    /// interface (overlays draw over them).
    pub fn embedded_slots(&self, inv: InvKey) -> Vec<Rect> {
        self.embedded
            .iter()
            .find(|e| e.inv == inv)
            .map(|e| e.grid.slots.iter().map(|g| g.rect).collect())
            .unwrap_or_default()
    }

    /// Starts a highlight flash on a slot (machine overlays: ingredient
    /// and output highlights, refused starts).
    pub fn flash_slot(&mut self, s: SlotRef, color: Color, fade_in: f32, fade_out: f32) {
        if self.flashes.get(&s).is_none_or(|f| f.elapsed >= f.total()) {
            self.flash(s, Flash::new(color, fade_in, fade_out));
        }
    }

    /// Is a slot's highlight flash running?
    pub fn slot_flashing(&self, s: SlotRef) -> bool {
        self.flashes.contains_key(&s)
    }

    // ---- §8.5 release ----

    fn release(
        &mut self,
        model: &HudModel,
        backend: &mut dyn InventoryBackend,
        out: &mut HudOutput,
    ) {
        out.clear_inputs = true;
        let dragged = std::mem::take(&mut self.dragged);
        let source = self.dragging_slot.take();
        // The selection test runs during the release (§8.3): a slot the
        // mouse is no longer on does not take the drop.
        let mouse = self.mouse;
        let selected = self.selected.clone().filter(|s| {
            self.geom(s.slot)
                .is_some_and(|(g, off, _)| offset(g.interact, off).contains(mouse))
        });
        // Step 1: the open health window (the portrait drop is a hook).
        if selected.is_none() && model.health_window_open {
            for &item in &dragged {
                if backend.treat(item, Some(mouse)) {
                    if let Some(src) = source {
                        let green = Color::rgba(154, 213, 163, 255);
                        self.flash(src, Flash::new(green, 0.1, 0.4));
                    }
                    return;
                }
            }
        }
        // Step 2: the seed slot of an open planter interface.
        if selected.is_none()
            && let Some(p) = &model.planting
            && p.slot.is_some_and(|r| r.contains(mouse))
        {
            if backend.put_into(&dragged[..1], p.planter) > 0 {
                out.sounds.push(UiSound::PickItem);
            }
            return;
        }
        let Some(sel) = selected else {
            // Step 3: outside drop.
            let to_world = !model.has_selected_item && !model.health_window_open;
            let first = dragged[0];
            if to_world {
                if let Some((target, _)) = model.focused_item
                    && backend.container_can_take(target, first)
                {
                    if backend.put_into(&dragged, target) > 0 {
                        out.sounds.push(UiSound::PickItem);
                    }
                    return;
                }
                if let Some((ch, _)) = model.focused_character
                    && model.own.as_ref().is_none_or(|o| o.owner != ch)
                    && backend.can_give_to(ch, first)
                    && backend.character_can_take(ch, first)
                {
                    if backend.put_into(&dragged, ch) > 0 {
                        out.sounds.push(UiSound::PickItem);
                    }
                    return;
                }
            }
            backend.drop_to_floor(&dragged);
            out.sounds.push(UiSound::DropItem);
            return;
        };
        // Step 4: dropped back where it was.
        let in_slot = self.slot_items(model, sel.slot);
        if dragged.iter().any(|d| in_slot.contains(d)) {
            return;
        }
        // Step 5: slot drop.
        let result = backend.drop_on_slot(&dragged, sel.slot.inv, sel.slot.slot);
        let white = Color::WHITE;
        let red = Color::rgba(245, 105, 105, 255);
        if result.redirected {
            if !result.moved.is_empty() {
                // Matches original behaviour: white for every slot now
                // holding the item, then red on the slot dropped on
                // (inventory-hud.md §14 quirk 10).
                self.flash(sel.slot, Flash::new(white, 0.1, 0.4));
                self.flash(sel.slot, Flash::new(red, 0.1, 0.9));
                out.sounds.push(UiSound::PickItem);
            } else {
                self.flash(sel.slot, Flash::new(red, 0.1, 0.9));
                out.sounds.push(UiSound::PickItemFail);
            }
        } else if result.moved.is_empty() {
            self.flash(sel.slot, Flash::new(red, 0.1, 0.9));
            out.sounds.push(UiSound::PickItemFail);
        } else {
            let source_inv = source.map(|s| s.inv);
            let target = sel.slot.inv;
            self.subs
                .retain(|s| Some(s.parent.inv) != source_inv && s.parent.inv != target);
            self.flash(sel.slot, Flash::new(white, 0.1, 0.4));
            // The sound of an installed prosthesis stands for this one
            // (§8.7).
            if !result.installed {
                out.sounds.push(UiSound::PickItem);
            }
        }
        // Keep a sub-inventory that took the drop open.
        if let Some(sub) = self.subs.iter_mut().find(|s| s.inv == sel.slot.inv) {
            sub.hide_timer = 2.0;
        }
    }
}

/// Moves a frame inside an area (no resizing).
fn clamp_into(r: Rect, area: Rect) -> Rect {
    let mut r = r;
    if r.right() > area.right() {
        r.x = area.right() - r.w;
    }
    if r.x < area.x {
        r.x = area.x;
    }
    if r.bottom() > area.bottom() {
        r.y = area.bottom() - r.h;
    }
    if r.y < area.y {
        r.y = area.y;
    }
    r
}

/// The item frame margin (§4.2 step 1): (int(50 s), int(56 s)) capped by
/// the style sprite's border sizes.
fn window_margin(m: &Metrics, cap: Option<[i32; 2]>) -> [i32; 2] {
    let base = [int(50.0 * m.slice), int(56.0 * m.slice)];
    match cap {
        Some(c) => [base[0].min(c[0]), base[1].min(c[1])],
        None => base,
    }
}

impl WindowView {
    fn grid_slots_per_row(&self) -> usize {
        // Recover the row length from the first row's slot count.
        let first_y = self.grid.slots.first().map_or(0, |g| g.rect.y);
        self.grid
            .slots
            .iter()
            .take_while(|g| g.rect.y == first_y)
            .count()
            .max(1)
    }
}

/// Is the equip button shown for this item in this inventory (§6.4)?
fn show_equip_button(item: &HudItem, chr: &HudCharacter) -> bool {
    if !item.has_equip_choice() {
        return false;
    }
    let in_hand =
        chr.in_slot_type(item.id, slot::RIGHT_HAND) || chr.in_slot_type(item.id, slot::LEFT_HAND);
    !(in_hand && item.cannot_be_unheld)
}

/// The equip button tooltip text tag and its `[equippeditem]` (§6.4); the
/// text is resolved while drawing.
fn equip_tooltip_key(
    choice: QuickUse,
    item: &HudItem,
    chr: &HudCharacter,
    model: &HudModel,
) -> String {
    if choice == QuickUse::None {
        return String::new();
    }
    let held = chr
        .slots
        .iter()
        .zip(&chr.types)
        .filter(|(_, t)| layout::is_hand(**t))
        .find_map(|(s, _)| s.first().copied())
        .and_then(|h| model.items.get(&h))
        .map_or_else(|| item.name.clone(), |h| h.name.clone());
    format!("QuickUseAction.{}\u{1f}{held}", choice.tag())
}

/// The three-stop gradient of the indicators (§5.3).
pub fn gradient(v: f32, styles: &crate::style::StyleRegistry) -> Color {
    let get = |n: &str, d: Color| styles.color(n).unwrap_or(d);
    let empty = get("ColorInventoryEmpty", Color::rgba(245, 105, 105, 255));
    let half = get("ColorInventoryHalf", Color::rgba(243, 162, 50, 255));
    let full = get("ColorInventoryFull", Color::rgba(96, 222, 146, 255));
    let v = v.clamp(0.0, 1.0);
    if v < 0.5 {
        empty.lerp(half, v * 2.0)
    } else {
        half.lerp(full, (v - 0.5) * 2.0)
    }
}
