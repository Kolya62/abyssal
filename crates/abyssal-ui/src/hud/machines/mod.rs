// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The interfaces of machines ("item HUDs"): the frame machinery every
//! interface shares and the code-built contents of the reactor, the
//! fabricator and deconstructor, pumps, engines, junction boxes and
//! batteries. Rules: `docs/specs/machine-interfaces.md`,
//! `docs/specs/fabricators.md` §8–§9.
//!
//! Like the inventory interface, this does not know the simulation: the
//! client fills a [`MachineModel`] every frame and applies the
//! [`MachineAction`]s an update returns. The interfaces are built with
//! their own [`Ui`] tree (styles, layout groups, sliders, buttons).
//! Containers inside an interface (fuel window, fabricator holders) are
//! drawn by the inventory interface in the rectangles
//! [`MachineHud::embedded`] reports.

mod catalog;
mod circuit_box;
mod connection_panel;
mod custom;
mod deconstructor;
mod devices;
mod fabricator;
pub mod frame;
pub(crate) mod gun_panel;
mod model;
pub(crate) mod monitor;
pub(crate) mod planter;
mod reactor;
mod reactor_parts;
mod repair;
pub mod singularity;
mod sonar;
mod sonar_ping;
mod steering;
mod terminal;
#[cfg(test)]
mod tests;
mod widgets;

use abyssal_core::collections::HashMap;

pub use catalog::{CatalogModel, Material as CatalogMaterial, Shelf, Ware, WareState};
pub use circuit_box::{
    BoxAction, BoxConnectorModel, BoxEnd, BoxLabelModel, BoxNodeModel, BoxTexts, BoxThing,
    BoxTileModel, BoxWireModel, BoxWirePrefabModel, CircuitBoxModel,
};
pub use connection_panel::{
    ConnectionPanelModel, PanelConnectionModel, PanelGeometry, PanelWireModel, RewireTarget,
};
pub use frame::{GuiFrameDef, HudProps};
pub use gun_panel::{DeviceSound, GunPanelModel, LaunchModel};
pub use model::*;
pub use planter::{PlanterModel, PlanterPlant, Salt as PlanterSalt, Supply as PlanterSupply};
pub use repair::{
    QuickTimeView, RepairModel, RepairRequest, RepairSkillLine, RepairUiAction,
    bar_color as repair_bar_color, fill_color as repair_fill_color,
    overlay_text as repair_overlay_text, skill_text as repair_skill_text,
    slider_color as repair_slider_color, slider_rect,
};
pub use singularity::SingularityModel;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::{HudTexts, InvKey, ItemId};
use crate::input::InputEvent;
use crate::rect::Rect;
use crate::ui::{MenuOption, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

/// Mouse and keyboard input of one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MachineInput {
    /// Mouse position.
    pub mouse: [f32; 2],
    /// Primary button held.
    pub primary_held: bool,
    /// Primary button pressed this frame.
    pub primary_down: bool,
    /// Secondary button released this frame.
    pub secondary_clicked: bool,
    /// Escape hit this frame.
    pub escape: bool,
    /// Movement keys held (reactor and steering keyboard control).
    pub keys: MachineKeys,
    /// Mouse wheel notches this frame.
    pub wheel: f32,
    /// Seconds since the last frame.
    pub dt: f32,
    /// Shift, Control, Alt held.
    pub modifiers: [bool; 3],
    /// Middle button held (circuit box panning).
    pub middle_held: bool,
    /// Delete (or Ctrl + D) hit this frame (circuit box removal).
    pub delete: bool,
    /// The mouse is on an inventory slot or drags an item: the press is the
    /// inventory's and does not move the window.
    pub on_inventory: bool,
}

/// Movement bindings held this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MachineKeys {
    /// Left.
    pub left: bool,
    /// Right.
    pub right: bool,
    /// Up.
    pub up: bool,
    /// Down.
    pub down: bool,
    /// Run.
    pub run: bool,
    /// Crouch.
    pub crouch: bool,
    /// The arrow keys themselves: left, right, up, down.
    pub arrows: [bool; 4],
}

/// What a frame of the interfaces asks of the client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MachineOutput {
    /// Changes to apply to the simulation.
    pub actions: Vec<MachineAction>,
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
    /// The mouse is on a GUI component of an interface.
    pub mouse_on_ui: bool,
    /// The close rule fired (§2.6); the client closes unless the mouse is
    /// on the inventory.
    pub close: bool,
    /// Character controls are disabled (the mouse is over a reactor or
    /// steering area, §2.6).
    pub disable_controls: bool,
}

/// One built interface.
struct Open {
    component: usize,
    frame: NodeId,
    handle: widgets::DragHandle,
    panel: Panel,
    offset: [i32; 2],
    allow_overlap: bool,
    locked: bool,
    close_outside: bool,
    /// The offset and the lock as the item has them (`GuiFrameOffset`,
    /// `LockGuiFramePosition`): another player can change them.
    told: ([i32; 2], bool),
    /// The player has moved it and still holds the button.
    moving: bool,
    /// `LinkUIToComponent`: the open interface whose screen offset this
    /// frame copies (§2.4 step 4).
    link: Option<usize>,
}

/// The built contents of an interface.
enum Panel {
    Reactor(Box<reactor::ReactorUi>),
    Fabricator(Box<fabricator::FabricatorUi>),
    Deconstructor(Box<deconstructor::DeconstructorUi>),
    Pump(Box<devices::PumpUi>),
    Engine(Box<devices::EngineUi>),
    Transfer(Box<devices::TransferUi>),
    Battery(Box<devices::BatteryUi>),
    Terminal(Box<terminal::TerminalUi>),
    Custom(Box<custom::CustomUi>),
    Monitor(Box<monitor::MonitorUi>),
    Steering(Box<steering::SteeringUi>),
    Sonar(Box<sonar::SonarUi>),
    Connections(Box<connection_panel::ConnectionPanelUi>),
    CircuitBox(Box<circuit_box::CircuitBoxUi>),
    Repair(Box<repair::RepairUi>),
    Planter(Box<planter::PlanterUi>),
    Guns(Box<gun_panel::GunPanelUi>),
    Launch(Box<gun_panel::LaunchUi>),
    Catalog(Box<catalog::CatalogUi>),
    Singularity(Box<singularity::SingularityUi>),
}

/// Shared state a panel's update reads and writes.
pub(crate) struct Ctx<'a> {
    pub item: ItemId,
    pub input: &'a MachineInput,
    pub time: f64,
    pub actions: &'a mut Vec<MachineAction>,
    pub disable_controls: &'a mut bool,
    pub language: &'a str,
}

/// A game text with the tag as fallback.
pub(crate) fn text(texts: &dyn HudTexts, tag: &str) -> String {
    texts.text(tag).unwrap_or_else(|| tag.to_owned())
}

/// The interfaces of the controlled character's selected item.
pub struct MachineHud {
    ui: Ui,
    open: Vec<Open>,
    key: Option<(ItemId, Vec<(usize, u8)>)>,
    screen: (u32, u32),
    time: f64,
    /// The player's own frame offsets by (item, component), each with the one the item had then:
    /// when the item has another one, that counts (`GuiFrameOffset`).
    offsets: HashMap<(ItemId, usize), ([i32; 2], [i32; 2])>,
    /// The same for locked frames (`LockGuiFramePosition`).
    locks: HashMap<(ItemId, usize), (bool, bool)>,
    rng: fastrand::Rng,
    settings_menu: Option<(usize, NodeId)>,
    /// Launch computers whose lid is open.
    lids: Vec<ItemId>,
}

impl std::fmt::Debug for MachineHud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MachineHud")
            .field("open", &self.open.len())
            .finish_non_exhaustive()
    }
}

impl MachineHud {
    /// A HUD for a screen of `screen` pixels.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            open: Vec::new(),
            key: None,
            screen,
            time: 0.0,
            offsets: HashMap::default(),
            locks: HashMap::default(),
            rng: fastrand::Rng::with_seed(0x6d61_6368),
            settings_menu: None,
            lids: Vec::new(),
        })
    }

    /// `UIHighlightAction` (`event-actions.md` §11.6): flashes the
    /// components of the open interfaces that `id` (lower-cased element
    /// id) names, orange for 1.5 s, unless their flash is still running.
    /// True when something matched.
    pub fn highlight_element(&mut self, id: &str) -> bool {
        let found: Vec<NodeId> = self
            .open
            .iter()
            .filter_map(|o| match &o.panel {
                Panel::Reactor(p) => p.element(id),
                Panel::Singularity(p) => p.element(id),
                Panel::Sonar(p) => p.element(id),
                Panel::Steering(p) => p.element(id),
                Panel::Repair(p) => p.element(id),
                Panel::Deconstructor(p) => p.element(id),
                Panel::Pump(p) => p.element(id),
                Panel::Battery(p) => p.element(id),
                _ => None,
            })
            .collect();
        let orange = Color::rgba(255, 165, 0, 255);
        for n in &found {
            if !self.ui.is_flashing(*n) {
                self.ui.flash(*n, Some(orange));
            }
        }
        !found.is_empty()
    }

    /// What to press next to buy something from the open catalog (tests of
    /// the client).
    pub fn next_purchase(&self) -> Option<Rect> {
        self.open.iter().find_map(|o| match &o.panel {
            Panel::Catalog(p) => p.next_purchase(&self.ui),
            _ => None,
        })
    }

    /// The buttons of an open singularity reactor that open the guide and
    /// the infographic.
    pub fn guide_buttons(&self) -> Option<[Rect; 2]> {
        self.open.iter().find_map(|o| match &o.panel {
            Panel::Singularity(p) => Some(p.guide_buttons().map(|n| self.ui.rect(n))),
            _ => None,
        })
    }

    /// Problems of the guide of an open singularity reactor.
    #[cfg(test)]
    pub(crate) fn book_problems(&self) -> Vec<String> {
        let mut all = self.open.iter();
        let found = all.find_map(|o| match &o.panel {
            Panel::Singularity(p) => p.book_problems(&self.ui),
            _ => None,
        });
        found.unwrap_or_default()
    }

    /// The open reactor interface: its item and whether its infographic
    /// overlay is shown (`tutorial-runtime.md` §4.5).
    pub fn reactor_infographic(&self) -> Option<(ItemId, bool)> {
        let (item, _) = self.key.as_ref()?;
        self.open.iter().find_map(|o| match &o.panel {
            Panel::Reactor(p) => Some((*item, p.infographic_shown())),
            Panel::Singularity(p) => Some((*item, p.infographic_shown())),
            _ => None,
        })
    }

    /// Opens the infographic of the open reactor interface (an event wrote
    /// `TriggerInfographic`); false when no reactor interface is open.
    pub fn show_reactor_infographic(&mut self) -> bool {
        for o in &mut self.open {
            if let Panel::Reactor(p) = &mut o.panel {
                p.show_infographic(&mut self.ui);
                return true;
            }
            if let Panel::Singularity(p) = &mut o.panel {
                p.open_guide(&mut self.ui);
                return true;
            }
        }
        false
    }

    /// The open fabricator interface: its item and the selected recipe's
    /// target item identifier (`SelectedItemIdentifier`).
    pub fn fabricator_selection(
        &self,
        model: Option<&MachineModel>,
    ) -> Option<(ItemId, Option<String>)> {
        let model = model?;
        self.open.iter().find_map(|o| {
            let Panel::Fabricator(p) = &o.panel else {
                return None;
            };
            let pm = model.panels.iter().find(|pm| pm.component == o.component)?;
            let PanelKind::Fabricator(m) = &pm.kind else {
                return None;
            };
            Some((model.item, p.selected_target(m)))
        })
    }

    /// The seed slot of the open planter interface: its item and the square
    /// a seed is dropped on (`growables.md` §15.3).
    pub fn seed_slot(&self) -> Option<(ItemId, Rect)> {
        let (item, _) = self.key.as_ref()?;
        self.open.iter().find_map(|o| match &o.panel {
            Panel::Planter(p) => Some((*item, p.seed_slot(&self.ui))),
            _ => None,
        })
    }

    /// The GUI tree (tests, the client's measurements).
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            if self.screen != (*w, *h) {
                tracing::debug!("machine interfaces: resize to {w}×{h}");
                self.key = None;
            }
            self.screen = (*w, *h);
            self.ui.resize((*w, *h));
        }
        self.ui.input(ev);
    }

    /// Is any interface open?
    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// The frame rectangles of the open interfaces.
    pub fn frames(&self) -> Vec<Rect> {
        self.open
            .iter()
            .filter(|o| self.ui.is_visible(o.frame))
            .map(|o| self.ui.rect(o.frame))
            .collect()
    }

    /// Containers drawn inside the interfaces: (inventory, target rect).
    pub fn embedded(&self) -> Vec<(InvKey, Rect)> {
        let mut out = Vec::new();
        for o in &self.open {
            match &o.panel {
                Panel::Reactor(r) => out.extend(r.embedded(&self.ui)),
                Panel::Singularity(r) => out.extend(r.embedded(&self.ui)),
                Panel::Fabricator(f) => out.extend(f.embedded(&self.ui)),
                Panel::Deconstructor(d) => out.extend(d.embedded(&self.ui)),
                _ => {}
            }
        }
        out
    }

    fn panel_key(model: &MachineModel) -> (ItemId, Vec<(usize, u8)>) {
        (
            model.item,
            model
                .panels
                .iter()
                .map(|p| (p.component, p.kind.tag()))
                .collect(),
        )
    }

    fn build(&mut self, model: &MachineModel, texts: &dyn HudTexts) {
        let _hitch = tracing::trace_span!(target: "abyssal::hitch", "layout").entered();
        self.ui.clear();
        self.open.clear();
        self.settings_menu = None;
        let canvas = self.ui.canvas();
        for p in &model.panels {
            let style = p
                .frame
                .style
                .as_deref()
                .map_or(StyleRef::None, StyleRef::Named);
            let frame = self.ui.frame(Some(canvas), p.frame.layout(), style);
            if let Some(c) = p.frame.color {
                self.ui.set_color(frame, c);
            }
            if p.frame.style.is_none() {
                self.ui.set_focusable(frame, false);
            }
            self.ui.recompute();
            let locked = self
                .locks
                .get(&(model.item, p.component))
                .filter(|(_, told)| *told == p.props.lock_position)
                .map_or(p.props.lock_position, |(own, _)| *own);
            let handle = widgets::DragHandle::build(&mut self.ui, frame, &p.frame, locked);
            let panel =
                match &p.kind {
                    PanelKind::Reactor(m) => Panel::Reactor(Box::new(reactor::ReactorUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Fabricator(m) => {
                        Panel::Fabricator(Box::new(fabricator::FabricatorUi::build(
                            &mut self.ui,
                            frame,
                            m,
                            &model.title,
                            texts,
                        )))
                    }
                    PanelKind::Deconstructor(m) => {
                        Panel::Deconstructor(Box::new(deconstructor::DeconstructorUi::build(
                            &mut self.ui,
                            frame,
                            m,
                            &model.title,
                            texts,
                        )))
                    }
                    PanelKind::Pump(m) => Panel::Pump(Box::new(devices::PumpUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Engine(m) => Panel::Engine(Box::new(devices::EngineUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Transfer(m) => Panel::Transfer(Box::new(
                        devices::TransferUi::build(&mut self.ui, frame, m, texts),
                    )),
                    PanelKind::Battery(m) => Panel::Battery(Box::new(devices::BatteryUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Terminal(m) => Panel::Terminal(Box::new(
                        terminal::TerminalUi::build(&mut self.ui, frame, m, texts),
                    )),
                    PanelKind::Steering(m) => Panel::Steering(Box::new(
                        steering::SteeringUi::build(&mut self.ui, frame, p.component, m, texts),
                    )),
                    PanelKind::Sonar(m) => Panel::Sonar(Box::new(sonar::SonarUi::build(
                        &mut self.ui,
                        frame,
                        p.component,
                        m,
                        texts,
                    ))),
                    PanelKind::Monitor(m) => Panel::Monitor(Box::new(monitor::MonitorUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Custom(m) => Panel::Custom(Box::new(custom::CustomUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::ConnectionPanel(m) => Panel::Connections(Box::new(
                        connection_panel::ConnectionPanelUi::build(&mut self.ui, frame, m, texts),
                    )),
                    PanelKind::CircuitBox(m) => Panel::CircuitBox(Box::new(
                        circuit_box::CircuitBoxUi::build(&mut self.ui, frame, m, texts),
                    )),
                    PanelKind::Planter(m) => Panel::Planter(Box::new(planter::PlanterUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                    PanelKind::Singularity(m) => {
                        let ui = &mut self.ui;
                        let panel = singularity::SingularityUi::build(ui, frame, m, texts);
                        Panel::Singularity(Box::new(panel))
                    }
                    PanelKind::GunPanel(m) => {
                        let panel = gun_panel::GunPanelUi::build(&mut self.ui, frame, m);
                        Panel::Guns(Box::new(panel))
                    }
                    PanelKind::Catalog(m) => {
                        let panel = catalog::CatalogUi::build(&mut self.ui, frame, m, texts);
                        Panel::Catalog(Box::new(panel))
                    }
                    PanelKind::Launch(m) => {
                        let open = self.lids.contains(&model.item);
                        let panel = gun_panel::LaunchUi::build(&mut self.ui, frame, m, open);
                        Panel::Launch(Box::new(panel))
                    }
                    PanelKind::Repair(m) => Panel::Repair(Box::new(repair::RepairUi::build(
                        &mut self.ui,
                        frame,
                        m,
                        texts,
                    ))),
                };
            let offset = self
                .offsets
                .get(&(model.item, p.component))
                .filter(|(_, told)| *told == p.props.frame_offset)
                .map_or(p.props.frame_offset, |(own, _)| *own);
            self.open.push(Open {
                component: p.component,
                frame,
                handle,
                panel,
                offset,
                allow_overlap: p.props.allow_ui_overlap,
                locked,
                close_outside: p.props.close_by_clicking_outside,
                told: (p.props.frame_offset, p.props.lock_position),
                moving: false,
                link: None,
            });
        }
        // Resolve `LinkUIToComponent` by the linked component's element
        // name among the open interfaces.
        for (i, p) in model.panels.iter().enumerate() {
            let Some(name) = &p.props.link_ui_to_component else {
                continue;
            };
            let target = model
                .panels
                .iter()
                .position(|q| q.kind.element_name().eq_ignore_ascii_case(name));
            if let (Some(o), Some(t)) = (self.open.get_mut(i), target)
                && t != i
            {
                o.link = Some(t);
            }
        }
        self.layout(model, false);
    }

    /// The active-HUD layout (§2.4): saved offsets, clamping and overlap
    /// prevention inside the item HUD area.
    fn layout(&mut self, model: &MachineModel, ignore_locks: bool) {
        let (w, h) = (self.screen.0 as i32, self.screen.1 as i32);
        let screen = Rect::new(0, 0, w, h);
        let mut moving: Vec<usize> = Vec::new();
        let mut rects: Vec<Rect> = Vec::new();
        for (i, o) in self.open.iter_mut().enumerate() {
            if o.link.is_some() {
                continue;
            }
            self.ui.set_screen_offset(o.frame, [0, 0]);
            self.ui.recompute();
            let base = self.ui.rect(o.frame);
            let near_full = base.w as f32 >= 0.9 * w as f32 && base.h as f32 >= 0.9 * h as f32;
            if o.allow_overlap || (o.locked && !ignore_locks) || near_full {
                let moved = Rect::new(base.x + o.offset[0], base.y + o.offset[1], base.w, base.h);
                let c = frame::clamp_into(moved, screen);
                o.offset = [c.x - base.x, c.y - base.y];
                self.ui.set_screen_offset(o.frame, o.offset);
            } else {
                moving.push(i);
                rects.push(Rect::new(
                    base.x + o.offset[0],
                    base.y + o.offset[1],
                    base.w,
                    base.h,
                ));
            }
        }
        let rng = &mut self.rng;
        frame::prevent_overlap(&mut rects, model.hud_area, &model.disallowed, &mut || {
            let a = rng.f32() * std::f32::consts::TAU;
            [a.cos(), a.sin()]
        });
        for (k, &i) in moving.iter().enumerate() {
            let o = &mut self.open[i];
            self.ui.set_screen_offset(o.frame, [0, 0]);
            self.ui.recompute();
            let base = self.ui.rect(o.frame);
            o.offset = [rects[k].x - base.x, rects[k].y - base.y];
            self.ui.set_screen_offset(o.frame, o.offset);
        }
        self.sync_links();
        self.ui.recompute();
    }

    /// Linked frames copy the screen offset of their component (§2.4 step 4).
    fn sync_links(&mut self) {
        for i in 0..self.open.len() {
            let Some(t) = self.open[i].link else { continue };
            let Some(offset) = self.open.get(t).map(|o| o.offset) else {
                continue;
            };
            if self.open[i].offset != offset {
                self.open[i].offset = offset;
                self.ui.set_screen_offset(self.open[i].frame, offset);
            }
        }
    }

    /// Runs one frame: (re)builds the interfaces of the model, updates the
    /// widgets and returns what the client must do.
    pub fn update(
        &mut self,
        input: &MachineInput,
        model: Option<&MachineModel>,
        texts: &dyn HudTexts,
    ) -> MachineOutput {
        let mut out = MachineOutput::default();
        self.time += f64::from(input.dt);
        let Some(model) = model.filter(|m| !m.panels.is_empty()) else {
            if !self.open.is_empty() {
                self.ui.clear();
                self.open.clear();
                self.key = None;
            }
            return out;
        };
        let key = Self::panel_key(model);
        if self.key.as_ref() != Some(&key) {
            tracing::debug!("machine interfaces built for item {}", model.item);
            self.build(model, texts);
            self.key = Some(key);
        }
        let events = self.ui.update(input.dt);
        if !events.is_empty() {
            tracing::debug!("machine interface events: {events:?}");
        }
        out.sounds.extend(self.ui.take_sounds());
        let mut disable = false;
        let time = self.time;
        for o in &mut self.open {
            let Some(pm) = model.panels.iter().find(|p| p.component == o.component) else {
                continue;
            };
            let mut ctx = Ctx {
                item: model.item,
                input,
                time,
                actions: &mut out.actions,
                disable_controls: &mut disable,
                language: &model.language,
            };
            match (&mut o.panel, &pm.kind) {
                (Panel::Reactor(p), PanelKind::Reactor(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Singularity(p), PanelKind::Singularity(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Fabricator(p), PanelKind::Fabricator(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Deconstructor(p), PanelKind::Deconstructor(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Pump(p), PanelKind::Pump(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx)
                }
                (Panel::Engine(p), PanelKind::Engine(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Transfer(p), PanelKind::Transfer(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Battery(p), PanelKind::Battery(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Terminal(p), PanelKind::Terminal(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Custom(p), PanelKind::Custom(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Monitor(p), PanelKind::Monitor(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Steering(p), PanelKind::Steering(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Sonar(p), PanelKind::Sonar(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Connections(p), PanelKind::ConnectionPanel(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::CircuitBox(p), PanelKind::CircuitBox(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Repair(p), PanelKind::Repair(m)) => {
                    p.update(&mut self.ui, o.component, m, &events, &mut ctx);
                }
                (Panel::Planter(p), PanelKind::Planter(m)) => {
                    p.update(&mut self.ui, m, &events, &mut ctx);
                }
                (Panel::Guns(p), PanelKind::GunPanel(m)) => {
                    p.update(&mut self.ui, o.component, m, &mut ctx);
                }
                (Panel::Catalog(p), PanelKind::Catalog(m)) => {
                    p.update(&mut self.ui, o.component, m, &events, &mut ctx);
                }
                (Panel::Launch(p), PanelKind::Launch(m)) => {
                    p.update(o.component, m, &events, &mut ctx);
                    if p.is_open() && !self.lids.contains(&model.item) {
                        self.lids.push(model.item);
                    }
                }
                _ => {}
            }
        }
        out.disable_controls = disable;
        self.update_handles(input, model, &events, &mut out);
        self.sync_links();
        out.mouse_on_ui = self.ui.mouse_on().is_some();
        // The close rule (§2.6) over every frame that closes by clicks
        // outside it; the client adds "not on the inventory".
        let close_input = frame::CloseInput {
            escape: input.escape,
            mouse_on_ui: out.mouse_on_ui,
            mouse_on_inventory: false,
            primary_down: input.primary_down,
            secondary_clicked: input.secondary_clicked,
            mouse: input.mouse,
        };
        let frames: Vec<Rect> = self.frames();
        // Escape always closes; a press outside closes only when it is
        // outside every frame of the item.
        let outside_all = !frames.iter().any(|f| f.contains(input.mouse));
        out.close = input.escape
            || (outside_all
                && self.open.iter().any(|o| {
                    o.close_outside
                        && self.ui.is_visible(o.frame)
                        && frame::wants_close(self.ui.rect(o.frame), &close_input)
                }));
        out
    }

    /// Tells where the player has let go of a window, and moves what another player has moved.
    fn follow_windows(
        &mut self,
        input: &MachineInput,
        model: &MachineModel,
        out: &mut MachineOutput,
    ) {
        let mut moved = false;
        for o in &mut self.open {
            if o.moving && !input.primary_held {
                o.moving = false;
                let action = MachineAction::MoveWindow(model.item, o.component, o.offset);
                out.actions.push(action);
            }
            let panel = model.panels.iter().find(|p| p.component == o.component);
            let Some(props) = panel.map(|p| &p.props) else {
                continue;
            };
            if o.told.0 != props.frame_offset && !o.moving {
                o.told.0 = props.frame_offset;
                moved |= o.offset != props.frame_offset;
                o.offset = props.frame_offset;
            }
            if o.told.1 != props.lock_position {
                o.told.1 = props.lock_position;
                o.locked = props.lock_position;
            }
        }
        if moved {
            self.layout(model, true);
        }
    }

    /// Drag handles and their settings menus (§2.2).
    fn update_handles(
        &mut self,
        input: &MachineInput,
        model: &MachineModel,
        events: &[UiEvent],
        out: &mut MachineOutput,
    ) {
        // Settings menu choices.
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) => {
                    if let Some(i) = self.open.iter().position(|o| o.handle.settings == Some(id)) {
                        let o = &self.open[i];
                        self.settings_menu = Some((i, id));
                        out.sounds.push(UiSound::PopupMenu);
                        let texts_reset = model.texts.reset_position.clone();
                        let texts_lock = if o.locked {
                            model.texts.unlock_position.clone()
                        } else {
                            model.texts.lock_position.clone()
                        };
                        self.ui.open_context_menu(
                            "",
                            vec![MenuOption::new(texts_reset), MenuOption::new(texts_lock)],
                        );
                    }
                }
                UiEvent::MenuChosen(_, option) => {
                    if let Some((i, _)) = self.settings_menu.take() {
                        if option == 0 {
                            for o in &mut self.open {
                                o.offset = [0, 0];
                                let key = (model.item, o.component);
                                self.offsets.insert(key, (o.offset, o.told.0));
                                out.actions.push(MachineAction::MoveWindow(
                                    model.item,
                                    o.component,
                                    o.offset,
                                ));
                            }
                            self.layout(model, true);
                        } else if let Some(o) = self.open.get_mut(i) {
                            o.locked = !o.locked;
                            let key = (model.item, o.component);
                            self.locks.insert(key, (o.locked, o.told.1));
                            self.offsets.insert(key, (o.offset, o.told.0));
                            let (item, k) = key;
                            out.actions
                                .push(MachineAction::MoveWindow(item, k, o.offset));
                            out.actions
                                .push(MachineAction::LockWindow(item, k, o.locked));
                        }
                    }
                }
                _ => {}
            }
        }
        self.follow_windows(input, model, out);
        // Dragging.
        let hud_area = model.hud_area;
        let frames: Vec<(NodeId, Rect, bool)> = self
            .open
            .iter()
            .map(|o| (o.frame, self.ui.rect(o.frame), self.ui.is_visible(o.frame)))
            .collect();
        for i in 0..self.open.len() {
            let interactive_on = input.on_inventory
                || self.ui.mouse_on().is_some_and(|m| {
                    self.open[i].panel_interactive(&self.ui, m)
                        || Some(m) == self.open[i].handle.settings
                });
            let o = &mut self.open[i];
            let frame_rect = self.ui.rect(o.frame);
            let r = o.handle.update(
                &mut self.ui,
                o.frame,
                frame_rect,
                &mut o.offset,
                o.locked,
                input,
                interactive_on,
                hud_area,
                &frames,
            );
            match r {
                widgets::DragResult::None => {}
                widgets::DragResult::Moved => {
                    let key = (model.item, o.component);
                    self.offsets.insert(key, (o.offset, o.told.0));
                    o.moving = true;
                }
                widgets::DragResult::Refused => {
                    out.sounds.push(UiSound::PickItemFail);
                }
            }
        }
    }

    /// Draws the frames and their contents (before the container slots).
    pub fn draw(&mut self, list: &mut UiDrawList, model: Option<&MachineModel>) {
        if self.open.is_empty() {
            return;
        }
        let Some(model) = model else { return };
        let time = self.time;
        let open = &mut self.open;
        let frames: Vec<NodeId> = open.iter().map(|o| o.frame).collect();
        self.ui.draw_layers(list, &mut |ui, id, list| {
            for o in open.iter_mut() {
                let Some(pm) = model.panels.iter().find(|p| p.component == o.component) else {
                    continue;
                };
                match (&mut o.panel, &pm.kind) {
                    (Panel::Reactor(p), PanelKind::Reactor(m)) => {
                        p.draw_custom(ui, id, list, m, time);
                    }
                    (Panel::Singularity(p), PanelKind::Singularity(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Battery(p), PanelKind::Battery(m)) => p.draw_custom(ui, id, list, m),
                    (Panel::Deconstructor(p), PanelKind::Deconstructor(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Monitor(p), PanelKind::Monitor(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Sonar(p), PanelKind::Sonar(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Connections(p), PanelKind::ConnectionPanel(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::CircuitBox(p), PanelKind::CircuitBox(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Repair(p), PanelKind::Repair(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Planter(p), PanelKind::Planter(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Guns(p), PanelKind::GunPanel(m)) => {
                        p.draw_custom(ui, id, list, m);
                    }
                    (Panel::Catalog(p), PanelKind::Catalog(m)) => {
                        p.draw_custom(ui, id, list, m, time);
                    }
                    (Panel::Launch(p), PanelKind::Launch(m)) => {
                        p.draw_custom(ui, id, list, m, time);
                    }
                    _ => {}
                }
            }
        });
        if let Some(text) = &model.in_use {
            self.draw_in_use(list, &frames, text);
        }
    }

    /// The "item in use" warning (§2.5): a text block under the merged
    /// rectangle of the frames (lower than the screen), as wide as it
    /// (inset by W/4 on each side when wider than W/2), int(50 × GUI scale)
    /// high.
    fn draw_in_use(&mut self, list: &mut UiDrawList, frames: &[NodeId], text: &str) {
        let (w, h) = (self.screen.0 as i32, self.screen.1 as i32);
        let mut merged: Option<Rect> = None;
        for &f in frames {
            let r = self.ui.rect(f);
            if r.h >= h {
                continue;
            }
            merged = Some(match merged {
                None => r,
                Some(m) => {
                    let (x0, y0) = (m.x.min(r.x), m.y.min(r.y));
                    let (x1, y1) = (m.right().max(r.right()), m.bottom().max(r.bottom()));
                    Rect::new(x0, y0, x1 - x0, y1 - y0)
                }
            });
        }
        let Some(mut m) = merged.filter(|m| m.w > 0 && m.h > 0) else {
            return;
        };
        if m.w > w / 2 {
            m = Rect::new(m.x + w / 4, m.y, m.w - w / 2, m.h);
        }
        let g = self.ui.scale().scale;
        let block = Rect::new(m.x, m.bottom(), m.w, (50.0 * g) as i32);
        let Some(font) = self.ui.font("Font") else {
            return;
        };
        let size = self
            .ui
            .text_renderer()
            .measure(&font, text)
            .unwrap_or((0.0, 0.0));
        let color = widgets::named(&self.ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        list.cmds.push(crate::draw::DrawCmd::Text {
            font,
            text: text.to_owned(),
            origin: [
                block.x as f32 + (block.w as f32 - size.0) / 2.0,
                block.y as f32 + (block.h as f32 - size.1) / 2.0,
            ],
            color: color.to_f32(),
            scale: 1.0,
            align: abyssal_font::LineAlign::Left,
            colors: None,
        });
    }

    /// The hull status container size of item `item`'s open status monitor
    /// (`status-monitor.md` §6.2), for baking its blueprint.
    pub fn monitor_container(&self, _item: ItemId, model: &MachineModel) -> Option<[f32; 2]> {
        self.open.iter().find_map(|o| {
            let pm = model.panels.iter().find(|p| p.component == o.component)?;
            match (&o.panel, &pm.kind) {
                (Panel::Monitor(p), PanelKind::Monitor(m)) => Some(p.container_size(&self.ui, m)),
                _ => None,
            }
        })
    }

    /// Draws what lies over the container slots (progress fills, ghost
    /// icons); `slots` gives the slot rectangles of an embedded container.
    pub fn draw_overlays(
        &mut self,
        list: &mut UiDrawList,
        model: Option<&MachineModel>,
        slots: &dyn Fn(InvKey) -> Vec<Rect>,
    ) {
        let Some(model) = model else { return };
        let time = self.time;
        for o in &mut self.open {
            let Some(pm) = model.panels.iter().find(|p| p.component == o.component) else {
                continue;
            };
            match (&mut o.panel, &pm.kind) {
                (Panel::Fabricator(p), PanelKind::Fabricator(m)) => {
                    p.draw_overlay(&mut self.ui, list, m, slots, time);
                }
                (Panel::Deconstructor(p), PanelKind::Deconstructor(m)) => {
                    p.draw_overlay(&self.ui, list, m, slots);
                }
                (Panel::Planter(p), PanelKind::Planter(m)) => {
                    p.draw_overlay(&mut self.ui, list, m);
                }
                _ => {}
            }
        }
    }

    /// Draws the tooltip of the mouse-on component (last).
    pub fn draw_tooltip(&mut self, list: &mut UiDrawList) {
        if !self.open.is_empty() {
            self.ui.draw_tooltip_layer(list);
        }
    }

    /// Requests slot highlights the overlays want (fabricator ingredient
    /// highlights, refused starts): (inventory, slot, colour).
    pub fn take_highlights(&mut self) -> Vec<(InvKey, usize, Color)> {
        let mut out = Vec::new();
        for o in &mut self.open {
            if let Panel::Fabricator(p) = &mut o.panel {
                out.extend(p.take_highlights());
            }
            if let Panel::Deconstructor(p) = &mut o.panel {
                out.extend(p.take_highlights());
            }
        }
        out
    }
}

#[cfg(test)]
impl MachineHud {
    /// Every shown text of the nav terminal's interfaces: name, the
    /// element it must stay in, and the text's size (tests).
    #[cfg(test)]
    pub(crate) fn debug_texts(&self) -> Vec<(String, Rect, [f32; 2])> {
        let mut out = Vec::new();
        for o in &self.open {
            let texts = match &o.panel {
                Panel::Steering(p) => p.texts(&self.ui),
                Panel::Sonar(p) => p.texts(),
                Panel::Planter(p) => p.texts(),
                Panel::Guns(p) => p.texts(),
                Panel::Catalog(p) => p.texts(),
                Panel::Deconstructor(p) => p.texts(),
                _ => continue,
            };
            for (name, id) in texts {
                out.push((name.to_owned(), self.ui.rect(id), self.ui.text_size(id)));
            }
        }
        out
    }

    /// The text of a named element of the open planter or deconstructor
    /// interface (tests).
    #[cfg(test)]
    pub(crate) fn debug_words(&self, name: &str) -> Option<String> {
        self.open.iter().find_map(|o| {
            let texts = match &o.panel {
                Panel::Planter(p) => p.texts(),
                Panel::Guns(p) => p.texts(),
                Panel::Catalog(p) => p.texts(),
                Panel::Deconstructor(p) => p.texts(),
                _ => return None,
            };
            let (_, id) = texts.into_iter().find(|(n, _)| *n == name)?;
            self.ui.words(id)
        })
    }

    /// The parts of the open catalog (tests).
    #[cfg(test)]
    pub(crate) fn catalog_parts(&self) -> Vec<(String, NodeId)> {
        let parts = self.open.iter().filter_map(|o| match &o.panel {
            Panel::Catalog(p) => Some(p.named()),
            _ => None,
        });
        parts.flatten().collect()
    }

    /// The interaction state of a named element of the open sonar or
    /// steering interfaces (tests).
    #[cfg(test)]
    pub(crate) fn debug_state(&self, name: &str) -> Option<crate::style::State> {
        for o in &self.open {
            let named = match &o.panel {
                Panel::Steering(p) => p.named(),
                Panel::Sonar(p) => p.named(),
                _ => continue,
            };
            if let Some((_, id)) = named.into_iter().find(|(n, _)| *n == name) {
                return self.ui.state_of(id);
            }
        }
        None
    }

    /// Named rectangles of the open interfaces (layout tests): the frame,
    /// the drag icon and settings button, and the panel's own names.
    pub(crate) fn debug_rects(&self) -> Vec<(String, Rect)> {
        let mut out = Vec::new();
        for o in &self.open {
            out.push(("frame".to_owned(), self.ui.rect(o.frame)));
            if let Some(i) = o.handle.icon {
                out.push(("drag_icon".to_owned(), self.ui.rect(i)));
            }
            if let Some(s) = o.handle.settings {
                out.push(("settings".to_owned(), self.ui.rect(s)));
            }
            if let Panel::Reactor(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
                if let Some(c) = r.infographic_close() {
                    out.push(("infographic_close".to_owned(), self.ui.rect(c)));
                }
            }
            let light = match &o.panel {
                Panel::Reactor(r) => r.named(),
                Panel::Singularity(r) => r.named(),
                _ => Vec::new(),
            };
            let light = light.into_iter().find(|(n, _)| *n == "power_light");
            if let Some(f) = light.and_then(|(_, id)| self.ui.node_parent(id)) {
                out.push(("power_frame".to_owned(), self.ui.rect(f)));
                if let Some(row) = self.ui.node_parent(f) {
                    out.push(("power_row".to_owned(), self.ui.rect(row)));
                }
            }
            if let Panel::Singularity(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Fabricator(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Monitor(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Steering(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Sonar(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Repair(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Planter(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Guns(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
            if let Panel::Catalog(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n, self.ui.rect(id)));
                }
            }
            if let Panel::Launch(r) = &o.panel {
                for (n, id) in r.named() {
                    out.push((n.to_owned(), self.ui.rect(id)));
                }
            }
        }
        out
    }
}

impl Open {
    /// Is `node` (the mouse-on component) an interactive control of this
    /// interface (the drag handle ignores presses on them)?
    fn panel_interactive(&self, ui: &Ui, node: NodeId) -> bool {
        let controls = match &self.panel {
            Panel::Reactor(p) => p.controls(),
            Panel::Singularity(p) => p.controls(),
            Panel::Fabricator(p) => p.controls(),
            Panel::Deconstructor(p) => p.controls(),
            Panel::Pump(p) => p.controls(),
            Panel::Engine(p) => p.controls(),
            Panel::Transfer(_) => Vec::new(),
            Panel::Battery(p) => p.controls(),
            Panel::Terminal(p) => p.controls(),
            Panel::Custom(p) => p.controls(),
            Panel::Monitor(p) => p.controls(),
            Panel::Steering(p) => p.controls(),
            Panel::Sonar(p) => p.controls(),
            Panel::Connections(p) => p.controls(),
            Panel::CircuitBox(p) => p.controls(),
            Panel::Repair(p) => p.controls(),
            Panel::Planter(p) => p.controls(),
            Panel::Guns(p) => p.controls(),
            Panel::Launch(p) => p.controls(),
            Panel::Catalog(p) => p.controls(),
        };
        let mut cur = Some(node);
        while let Some(c) = cur {
            if controls.contains(&c) {
                return true;
            }
            cur = ui.node_parent(c);
        }
        false
    }
}
