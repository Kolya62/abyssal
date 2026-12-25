// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The circuit box editor view: the circuit area with its camera and grid,
//! labels, wires, component and input/output nodes, the component menu,
//! the wire picker, selection, dragging, wiring, resizing and the locked
//! banner.
//! Rules: `docs/specs/circuit-box.md` §8.
//!
//! The circuit area, the menu tiles and the wire picker are drawn by custom
//! layers and hit-tested here; the filter is a real text box.

use std::sync::Arc;

use super::frame::item_frame_margin;
use super::widgets::{line, measure, named, sprite};
use super::{Ctx, MachineAction};
use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::hud::inventory::{HudTexts, Icon};
use crate::rect::{Anchor, Rect};
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, MenuOption, NodeId, StyleRef, Ui, UiEvent};

// Matches original behaviour: editor sizes (`circuit-box.md` §2.8, §12).
const CONNECTOR: f32 = 32.0;
const ANCHOR_OFFSET: f32 = 24.0;
const HEADER: f32 = 48.0;
const PADDING: f32 = 64.0;
const WIRE_WIDTH: f32 = 10.0;
const KNOB: f32 = 16.0;
const GRID: f32 = 128.0;
const HALF_AREA: f32 = 4096.0;
const DRAG_THRESHOLD: f32 = 16.0;
const RECT_MIN: f32 = 12.0;
const RESIZE_BORDER: f32 = 32.0;
const ZOOM: [f32; 2] = [0.25, 2.0];
/// Camera speed with the movement keys (px/s at zoom 1).
const KEY_SPEED: f32 = 1200.0;
const MENU_SPEED: f32 = 5.0;
const NODE_ALPHA: f32 = 0.8;
const GHOST_ALPHA: f32 = 0.5;
const CURVE_SAMPLES: usize = 10;
const LABEL_MIN: [f32; 2] = [128.0, 8.0];

/// One end of a box wire (mirrors the simulation's).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BoxEnd {
    /// A pin, by connection name.
    Pin(String),
    /// A component connection.
    Component {
        /// Component id.
        id: u16,
        /// Connection name.
        name: String,
    },
}

/// A connector of a node.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxConnectorModel {
    /// Connection name.
    pub name: String,
    /// Label (display name).
    pub label: String,
    /// A source (right side).
    pub source: bool,
    /// Display order.
    pub order: i32,
    /// Screwed (wired).
    pub screwed: bool,
}

/// A component node.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxNodeModel {
    /// Component id.
    pub id: u16,
    /// Title (`circuitboxnode.<identifier>`).
    pub title: String,
    /// Header icon.
    pub icon: Option<Icon>,
    /// `signalcomponentcolor`.
    pub color: Color,
    /// Position (box plane, y up).
    pub position: [f32; 2],
    /// Connectors.
    pub connectors: Vec<BoxConnectorModel>,
}

/// A wire.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxWireModel {
    /// Wire id.
    pub id: u16,
    /// Source end.
    pub from: BoxEnd,
    /// Sink end.
    pub to: BoxEnd,
    /// Colour.
    pub color: Color,
}

/// A label.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxLabelModel {
    /// Label id.
    pub id: u16,
    /// Background colour.
    pub color: Color,
    /// Centre.
    pub position: [f32; 2],
    /// Size.
    pub size: [f32; 2],
    /// Header text (resolved).
    pub header: String,
    /// Body text (resolved).
    pub body: String,
}

/// A component menu tile.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxTileModel {
    /// Prefab index.
    pub prefab: usize,
    /// Display name.
    pub name: String,
    /// Inventory icon.
    pub icon: Option<Icon>,
    /// Icon colour.
    pub color: Color,
    /// Enabled (container not full and a resource exists).
    pub enabled: bool,
}

/// A wire picker entry.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxWirePrefabModel {
    /// Prefab index.
    pub prefab: usize,
    /// Name.
    pub name: String,
    /// Colour.
    pub color: Color,
    /// Icon.
    pub icon: Option<Icon>,
}

/// Texts of the view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BoxTexts {
    /// Abyssal's "Filter" (`circuit-box.md` §17 decision 1).
    pub filter: String,
    /// `CircuitBoxLocked`.
    pub locked: String,
    /// `circuitboxaddlabel`.
    pub add_label: String,
    /// `delete`.
    pub delete: String,
}

/// What the circuit box view shows (`circuit-box.md` §8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CircuitBoxModel {
    /// Locked.
    pub locked: bool,
    /// Input node position and pins (sources).
    pub input_node: [f32; 2],
    /// Input pins.
    pub inputs: Vec<BoxConnectorModel>,
    /// Output node position.
    pub output_node: [f32; 2],
    /// Output pins (sinks).
    pub outputs: Vec<BoxConnectorModel>,
    /// Component nodes.
    pub components: Vec<BoxNodeModel>,
    /// Wires.
    pub wires: Vec<BoxWireModel>,
    /// Labels.
    pub labels: Vec<BoxLabelModel>,
    /// Component menu tiles (ordered by name).
    pub tiles: Vec<BoxTileModel>,
    /// "used/capacity".
    pub indicator: String,
    /// Wire picker entries.
    pub wire_prefabs: Vec<BoxWirePrefabModel>,
    /// The selected wire prefab.
    pub selected_wire: Option<usize>,
    /// What other players have selected, in their colours.
    pub theirs: Vec<(BoxThing, Color)>,
    /// Texts.
    pub texts: BoxTexts,
}

/// Something in a circuit box that can be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxThing {
    /// A component.
    Component(u16),
    /// The input (true) or the output (false) node.
    Io(bool),
    /// A label.
    Label(u16),
    /// A wire.
    Wire(u16),
}

impl CircuitBoxModel {
    /// The colour of the other player who has selected it.
    fn theirs(&self, what: BoxThing) -> Option<Color> {
        let mut all = self.theirs.iter();
        all.find(|(w, _)| *w == what).map(|(_, color)| *color)
    }
}

/// A circuit box edit.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxAction {
    /// Add a component of a prefab at a position (§5.1).
    AddComponent {
        /// Prefab index.
        prefab: usize,
        /// Position.
        position: [f32; 2],
    },
    /// Remove components (§5.2).
    RemoveComponents(Vec<u16>),
    /// Move nodes (§5.3): components, input/output nodes (true = input),
    /// labels, by an amount.
    Move {
        /// Component ids.
        components: Vec<u16>,
        /// Input (true) / output (false) nodes.
        io: Vec<bool>,
        /// Label ids.
        labels: Vec<u16>,
        /// Amount.
        amount: [f32; 2],
    },
    /// Make a wire (§6.1) with a wire prefab.
    AddWire {
        /// One end.
        a: BoxEnd,
        /// The other end.
        b: BoxEnd,
        /// Wire prefab index.
        prefab: usize,
    },
    /// Remove wires (§6.3).
    RemoveWires(Vec<u16>),
    /// Add a label at a position (§7.1).
    AddLabel([f32; 2]),
    /// Remove labels.
    RemoveLabels(Vec<u16>),
    /// Resize a label: new centre and size.
    ResizeLabel {
        /// Label id.
        id: u16,
        /// Centre.
        position: [f32; 2],
        /// Size.
        size: [f32; 2],
    },
    /// Select a wire prefab (§6.1, global per client).
    SelectWirePrefab(usize),
    /// The player has selected these things and nothing else.
    Select(Vec<BoxThing>),
}

/// A text drawn over the circuit area: font, text, origin, colour.
type AreaText = (
    Option<Arc<abyssal_font::ResolvedFont>>,
    String,
    [f32; 2],
    Color,
);

/// A node in the box plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum NodeRef {
    Label(u16),
    Component(u16),
    Io(bool),
}

impl NodeRef {
    fn thing(self) -> BoxThing {
        match self {
            Self::Label(id) => BoxThing::Label(id),
            Self::Component(id) => BoxThing::Component(id),
            Self::Io(input) => BoxThing::Io(input),
        }
    }
}

/// A node's laid-out geometry (world, y up).
#[derive(Debug, Clone, PartialEq)]
struct NodeGeom {
    node: NodeRef,
    /// Body rectangle: left, bottom, width, height (header above it).
    body: [f32; 4],
    color: Color,
    /// Connectors: end, centre, source.
    connectors: Vec<(BoxEnd, [f32; 2], bool)>,
}

impl NodeGeom {
    /// The node rectangle including the header: left, bottom, w, h.
    fn full(&self) -> [f32; 4] {
        let b = self.body;
        [b[0], b[1], b[2], b[3] + HEADER]
    }
}

fn contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

/// Lays out a node with connectors (§8.3.1): `lens` gives the connector
/// length (32 + int(8·s) + label width) per connector.
fn node_geom(
    node: NodeRef,
    position: [f32; 2],
    color: Color,
    connectors: &[(BoxEnd, bool, i32, f32)],
) -> NodeGeom {
    let (src, snk): (Vec<_>, Vec<_>) = connectors.iter().partition(|c| c.1);
    let longest = |v: &[&(BoxEnd, bool, i32, f32)]| v.iter().map(|c| c.3).fold(0.0f32, f32::max);
    let w = longest(&snk) + PADDING + longest(&src);
    let h = PADDING + CONNECTOR * src.len().max(snk.len()) as f32;
    let body = [position[0] - w / 2.0, position[1] - h / 2.0, w, h];
    let mut out = Vec::new();
    for (side, list) in [(true, &src), (false, &snk)] {
        let mut sorted: Vec<&(BoxEnd, bool, i32, f32)> = list.to_vec();
        sorted.sort_by_key(|c| c.2);
        let n = sorted.len() as f32;
        for (k, c) in sorted.iter().enumerate() {
            let x = if side {
                position[0] + (w / 2.0 - CONNECTOR)
            } else {
                position[0] - (w / 2.0 - CONNECTOR)
            };
            let down = CONNECTOR * k as f32 - 16.0 * n + 16.0;
            out.push((c.0.clone(), [x, position[1] - down], side));
        }
    }
    NodeGeom {
        node,
        body,
        color,
        connectors: out,
    }
}

/// The anchor of a connector (§8.3.2): 24 beyond its outer edge.
fn anchor(centre: [f32; 2], source: bool) -> [f32; 2] {
    let d = CONNECTOR / 2.0 + ANCHOR_OFFSET;
    if source {
        [centre[0] + d, centre[1]]
    } else {
        [centre[0] - d, centre[1]]
    }
}

/// The square-line points of a wire from `start` to `end` (§8.3.2):
/// (p0…p5, backwards).
pub fn square_line(start: [f32; 2], end: [f32; 2]) -> ([[f32; 2]; 6], bool) {
    let mut p = [start, start, start, end, end, end];
    let mut backwards = false;
    p[2][0] = (start[0] + (end[0] - start[0]) / 2.0).max(start[0] + KNOB);
    p[3][0] = p[2][0];
    if p[2][0] <= start[0] + KNOB {
        backwards = true;
        p[1][0] += KNOB;
        p[2][1] += (p[4][1] - p[1][1]) / 2.0;
    }
    if p[3][0] >= end[0] - KNOB {
        backwards = true;
        p[4][0] -= KNOB;
        p[3][0] = p[4][0];
        p[3][1] = p[2][1];
    }
    (p, backwards)
}

/// The sampled curve of a wire: two quadratic Béziers of 10 samples each
/// (§8.3.2 step 5).
pub fn wire_curve(start: [f32; 2], end: [f32; 2]) -> Vec<[f32; 2]> {
    let (p, _) = square_line(start, end);
    let c = [(p[2][0] + p[3][0]) / 2.0, (p[2][1] + p[3][1]) / 2.0];
    let quad = |a: [f32; 2], ctrl: [f32; 2], b: [f32; 2], t: f32| {
        let u = 1.0 - t;
        [
            u * u * a[0] + 2.0 * u * t * ctrl[0] + t * t * b[0],
            u * u * a[1] + 2.0 * u * t * ctrl[1] + t * t * b[1],
        ]
    };
    let mut out = Vec::new();
    for (a, ctrl, b) in [(p[1], p[2], c), (c, p[3], p[4])] {
        for i in 0..CURVE_SAMPLES {
            let t = i as f32 / (CURVE_SAMPLES - 1) as f32;
            let q = quad(a, ctrl, b, t);
            if out.last() != Some(&q) {
                out.push(q);
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Gesture {
    None,
    /// Pressed on a connector.
    Wiring(BoxEnd, [f32; 2], bool),
    /// Pressed on nodes: the move set.
    Dragging(Vec<NodeRef>),
    /// Pressed on a label's border: (label, borders left/right/bottom).
    Resizing(u16, [bool; 3]),
    /// Rectangle selection from a screen point.
    Rect([f32; 2]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Camera {
    position: [f32; 2],
    zoom: f32,
}

/// The built circuit box view.
#[derive(Debug, Clone)]
pub struct CircuitBoxUi {
    frame: NodeId,
    area: NodeId,
    menu: NodeId,
    tiles: NodeId,
    toggle: NodeId,
    filter: NodeId,
    indicator: NodeId,
    picker: NodeId,
    frame_origin: [i32; 2],
    camera: Camera,
    menu_state: f32,
    menu_open: bool,
    selected: Vec<NodeRef>,
    selected_wires: Vec<u16>,
    /// The selection as it was last said.
    said: Vec<BoxThing>,
    held: Option<usize>,
    press: Option<[f32; 2]>,
    press_screen: [f32; 2],
    gesture: Gesture,
    active: bool,
    mouse: [f32; 2],
    world_mouse: [f32; 2],
    prev_primary: bool,
    prev_middle: [f32; 2],
    /// Camera speed from the movement keys, −1…1 per axis.
    drift: [f32; 2],
    context: Option<(NodeId, Vec<ContextChoice>)>,
    text_lens: abyssal_core::collections::HashMap<String, f32>,
    tile_scroll: f32,
}

#[derive(Debug, Clone, PartialEq)]
enum ContextChoice {
    AddLabel([f32; 2]),
    Delete(Vec<NodeRef>, Vec<u16>),
}

impl CircuitBoxUi {
    /// Builds the view (§8.1, §8.4, §8.6).
    pub fn build(ui: &mut Ui, frame: NodeId, m: &CircuitBoxModel, _texts: &dyn HudTexts) -> Self {
        let area = ui.custom(Some(frame), Layout::rel(0.97, 0.95).anchor(Anchor::Center));
        ui.set_clip_children(area, true);
        let menu = ui.frame(
            Some(area),
            Layout::rel(1.0, 0.4).anchor(Anchor::BottomCenter),
            StyleRef::Named("InnerFrame"),
        );
        let group = ui.group(
            Some(menu),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(group, 0, 0.02, true);
        let header = ui.group(Some(group), Layout::rel(1.0, 0.2), true, Anchor::CenterLeft);
        ui.set_group(header, 0, 0.0, true);
        let _spacer = ui.custom(Some(header), Layout::rel(0.33, 1.0));
        let filter_label = ui.text(
            Some(header),
            Layout::rel(0.05, 1.0),
            &m.texts.filter,
            Alignment::CENTER_LEFT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_focusable(filter_label, false);
        let filter = ui.text_box(
            Some(header),
            Layout::rel(0.28, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let indicator = ui.text(
            Some(header),
            Layout::rel(0.33, 1.0),
            &m.indicator,
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(indicator, Some("SubHeadingFont"), false, None);
        ui.set_focusable(indicator, false);
        super::widgets::hline(ui, group, 0.5);
        let tiles = ui.custom(
            Some(group),
            Layout::rel(0.95, 0.65).anchor(Anchor::TopCenter),
        );
        ui.set_clip_children(tiles, true);
        let toggle = ui.button(
            Some(area),
            Layout::abs(300, 30).anchor(Anchor::BottomCenter),
            "",
            Alignment::CENTER,
            StyleRef::Named("UIToggleButtonVertical"),
        );
        // The wire picker: left of the frame, top aligned (§8.6).
        let fr = ui.rect(frame);
        let s = ui.scale().scale;
        let gap = (8.0 * s) as i32;
        let pw = (120.0 * s) as i32;
        let ph = (378.0 * s) as i32;
        let canvas = ui.canvas();
        let picker = ui.frame(
            Some(canvas),
            Layout::abs(pw, ph).offset(fr.x - gap - pw, fr.y),
            StyleRef::Named("InnerFrame"),
        );
        ui.recompute();
        let _ = item_frame_margin(ui);
        Self {
            frame,
            area,
            menu,
            tiles,
            toggle,
            filter,
            indicator,
            picker,
            frame_origin: [fr.x, fr.y],
            camera: Camera {
                position: [0.0; 2],
                zoom: 1.0,
            },
            menu_state: 1.0,
            menu_open: true,
            selected: Vec::new(),
            selected_wires: Vec::new(),
            said: Vec::new(),
            held: None,
            press: None,
            press_screen: [0.0; 2],
            gesture: Gesture::None,
            active: false,
            mouse: [0.0; 2],
            world_mouse: [0.0; 2],
            prev_primary: false,
            prev_middle: [0.0; 2],
            drift: [0.0; 2],
            context: None,
            text_lens: abyssal_core::collections::HashMap::default(),
            tile_scroll: 0.0,
        }
    }

    /// Controls that take presses.
    pub fn controls(&self) -> Vec<NodeId> {
        vec![
            self.area,
            self.menu,
            self.toggle,
            self.filter,
            self.picker,
            self.tiles,
        ]
    }

    fn to_screen(&self, r: Rect, p: [f32; 2]) -> [f32; 2] {
        let c = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
        [
            c[0] + (p[0] - self.camera.position[0]) * self.camera.zoom,
            c[1] - (p[1] - self.camera.position[1]) * self.camera.zoom,
        ]
    }

    fn to_world(&self, r: Rect, p: [f32; 2]) -> [f32; 2] {
        let c = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
        [
            self.camera.position[0] + (p[0] - c[0]) / self.camera.zoom,
            self.camera.position[1] - (p[1] - c[1]) / self.camera.zoom,
        ]
    }

    fn text_len(&mut self, ui: &mut Ui, label: &str) -> f32 {
        if let Some(&w) = self.text_lens.get(label) {
            return w;
        }
        let w = measure(ui, "SubHeadingFont", label);
        self.text_lens.insert(label.to_owned(), w);
        w
    }

    fn connector_len(&mut self, ui: &mut Ui, label: &str) -> f32 {
        let s = ui.scale().scale;
        CONNECTOR + (8.0 * s).trunc() + self.text_len(ui, label)
    }

    /// Every node's geometry, in drawing order (labels, components, I/O).
    fn layout(&mut self, ui: &mut Ui, m: &CircuitBoxModel) -> Vec<NodeGeom> {
        let mut out = Vec::new();
        for l in &m.labels {
            out.push(NodeGeom {
                node: NodeRef::Label(l.id),
                body: [
                    l.position[0] - l.size[0] / 2.0,
                    l.position[1] - l.size[1] / 2.0,
                    l.size[0],
                    (l.size[1] - HEADER).max(0.0),
                ],
                color: l.color,
                connectors: Vec::new(),
            });
        }
        for c in &m.components {
            let conns: Vec<(BoxEnd, bool, i32, f32)> = c
                .connectors
                .iter()
                .map(|x| {
                    let len = self.connector_len(ui, &x.label);
                    (
                        BoxEnd::Component {
                            id: c.id,
                            name: x.name.clone(),
                        },
                        x.source,
                        x.order,
                        len,
                    )
                })
                .collect();
            out.push(node_geom(
                NodeRef::Component(c.id),
                c.position,
                c.color,
                &conns,
            ));
        }
        let green = named(ui, "Green", Color::rgba(0, 255, 0, 255));
        let red = named(ui, "Red", Color::rgba(255, 0, 0, 255));
        for (input, pos, pins, color) in [
            (true, m.input_node, &m.inputs, green),
            (false, m.output_node, &m.outputs, red),
        ] {
            let conns: Vec<(BoxEnd, bool, i32, f32)> = pins
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let len = self.connector_len(ui, &p.label);
                    (BoxEnd::Pin(p.name.clone()), input, k as i32, len)
                })
                .collect();
            out.push(node_geom(NodeRef::Io(input), pos, color, &conns));
        }
        out
    }

    fn end_anchor(geoms: &[NodeGeom], end: &BoxEnd) -> Option<[f32; 2]> {
        geoms
            .iter()
            .flat_map(|g| g.connectors.iter())
            .find(|(e, _, _)| e == end)
            .map(|(_, c, s)| anchor(*c, *s))
    }

    fn connector_at(geoms: &[NodeGeom], p: [f32; 2]) -> Option<(BoxEnd, [f32; 2], bool)> {
        // Input pins, output pins, then node connectors in node order.
        let order = geoms
            .iter()
            .filter(|g| matches!(g.node, NodeRef::Io(true)))
            .chain(
                geoms
                    .iter()
                    .filter(|g| matches!(g.node, NodeRef::Io(false))),
            )
            .chain(
                geoms
                    .iter()
                    .filter(|g| matches!(g.node, NodeRef::Component(_))),
            );
        for g in order {
            for (e, c, s) in &g.connectors {
                let half = CONNECTOR / 2.0;
                if (p[0] - c[0]).abs() <= half && (p[1] - c[1]).abs() <= half {
                    return Some((e.clone(), *c, *s));
                }
            }
        }
        None
    }

    fn wire_at(geoms: &[NodeGeom], m: &CircuitBoxModel, p: [f32; 2]) -> Option<u16> {
        let free = |w: &&BoxWireModel| m.theirs(BoxThing::Wire(w.id)).is_none();
        for w in m.wires.iter().rev().filter(free) {
            let (Some(a), Some(b)) = (
                Self::end_anchor(geoms, &w.from),
                Self::end_anchor(geoms, &w.to),
            ) else {
                continue;
            };
            let pts = wire_curve(a, b);
            if pts
                .windows(2)
                .any(|s| seg_dist(s[0], s[1], p) <= WIRE_WIDTH / 2.0)
            {
                return Some(w.id);
            }
        }
        None
    }

    /// Updates the view (§8.1, §8.4–§8.6).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &CircuitBoxModel,
        events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let input = ctx.input;
        let dt = input.dt;
        // Menu slide and toggle (§8.4).
        for ev in events {
            match *ev {
                UiEvent::Clicked(id) if id == self.toggle && !m.locked => {
                    self.menu_open = !self.menu_open;
                }
                UiEvent::MenuChosen(menu, option) => {
                    if let Some((id, choices)) = self.context.take()
                        && id == menu
                        && let Some(choice) = choices.get(option)
                    {
                        match choice {
                            ContextChoice::AddLabel(p) => {
                                push(ctx, BoxAction::AddLabel(*p));
                            }
                            ContextChoice::Delete(nodes, wires) => {
                                self.delete(ctx, nodes, wires);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let target = if self.menu_open && !m.locked {
            1.0
        } else {
            0.0
        };
        if self.menu_state < target {
            self.menu_state = (self.menu_state + MENU_SPEED * dt).min(target);
        } else {
            self.menu_state = (self.menu_state - MENU_SPEED * dt).max(target);
        }
        let menu_h = ui.rect(self.menu).h as f32;
        let off = ((menu_h - 10.0) * (1.0 - self.menu_state)) as i32;
        ui.set_screen_offset(self.menu, [0, off]);
        ui.set_screen_offset(self.toggle, [0, -(ui.rect(self.menu).h - off)]);
        ui.set_visible(self.picker, !m.locked);
        // The picker follows the frame when it is dragged.
        let fr = ui.rect(self.frame);
        ui.set_screen_offset(
            self.picker,
            [fr.x - self.frame_origin[0], fr.y - self.frame_origin[1]],
        );
        ui.set_text(self.indicator, &m.indicator);
        let r = ui.rect(self.area);
        let mouse = input.mouse;
        self.mouse = mouse;
        let menu_r = ui.rect(self.menu);
        let picker_r = ui.rect(self.picker);
        // Wire picker and tiles take clicks first.
        if input.primary_down && picker_r.contains(mouse) && !m.locked {
            let row = (picker_r.h as f32 / m.wire_prefabs.len().max(1) as f32).min(48.0);
            let k = ((mouse[1] - picker_r.y as f32) / row) as usize;
            if let Some(w) = m.wire_prefabs.get(k) {
                push(ctx, BoxAction::SelectWirePrefab(w.prefab));
            }
            return;
        }
        let tiles_r = ui.rect(self.tiles);
        if menu_r.contains(mouse) && self.menu_state > 0.0 {
            if tiles_r.contains(mouse) {
                self.tile_scroll = (self.tile_scroll - input.wheel * 40.0).max(0.0);
                if input.primary_down
                    && let Some(t) = self.tile_at(ui, m, mouse)
                    && t.enabled
                {
                    self.held = Some(t.prefab);
                }
            }
            return;
        }
        self.say_selection(ctx, m);
        let on_area = r.contains(mouse);
        if on_area {
            *ctx.disable_controls = true;
        }
        let world = self.to_world(r, mouse);
        self.world_mouse = world;
        // Camera (§8.1): wheel zoom about the cursor, middle or Alt+primary
        // pan.
        if on_area && input.wheel != 0.0 {
            let z = (self.camera.zoom * (1.0 + 0.1 * input.wheel)).clamp(ZOOM[0], ZOOM[1]);
            self.camera.zoom = z;
            let after = self.to_world(r, mouse);
            self.camera.position[0] += world[0] - after[0];
            self.camera.position[1] += world[1] - after[1];
        }
        let alt = input.modifiers[2];
        if (input.middle_held || (alt && input.primary_held)) && on_area {
            let d = [
                mouse[0] - self.prev_middle[0],
                mouse[1] - self.prev_middle[1],
            ];
            self.camera.position[0] -= d[0] / self.camera.zoom;
            self.camera.position[1] += d[1] / self.camera.zoom;
        }
        self.prev_middle = mouse;
        // Matches original behaviour: the free camera follows the movement
        // keys, twice as fast with Shift, half as fast with Control.
        let k = input.keys;
        let free = on_area && ui.keyboard_focus().is_none();
        let axis = |plus: bool, minus: bool| f32::from(plus && free) - f32::from(minus && free);
        let wanted = [axis(k.right, k.left), axis(k.up, k.down)];
        let [shift, ctrl, _] = input.modifiers;
        let faster = if shift { 2.0 } else { 1.0 };
        let pace = faster * if ctrl { 0.5 } else { 1.0 };
        let step = KEY_SPEED * pace / self.camera.zoom * input.dt;
        for (i, target) in wanted.into_iter().enumerate() {
            self.drift[i] += (target - self.drift[i]) * (input.dt * 10.0).min(1.0);
            self.camera.position[i] += self.drift[i] * step;
        }
        self.camera.position = [
            self.camera.position[0].clamp(-HALF_AREA, HALF_AREA),
            self.camera.position[1].clamp(-HALF_AREA, HALF_AREA),
        ];
        let geoms = self.layout(ui, m);
        let shift = input.modifiers[0];
        // Press snapshot (§8.5).
        if input.primary_down && on_area && !alt {
            self.press = Some(world);
            self.press_screen = mouse;
            self.gesture = Gesture::None;
            if self.held.is_none() {
                let connector = Self::connector_at(&geoms, world);
                let pressed: Vec<NodeRef> = geoms
                    .iter()
                    .filter(|g| contains(g.full(), world))
                    .map(|g| g.node)
                    .filter(|n| m.theirs(n.thing()).is_none())
                    .collect();
                let border = geoms.iter().rev().find_map(|g| match g.node {
                    NodeRef::Label(id) => {
                        let f = g.full();
                        let left = (world[0] - f[0]).abs() < RESIZE_BORDER / 2.0;
                        let right = (world[0] - (f[0] + f[2])).abs() < RESIZE_BORDER / 2.0;
                        let bottom = (world[1] - f[1]).abs() < RESIZE_BORDER / 2.0;
                        let inside = world[1] >= f[1] - RESIZE_BORDER / 2.0
                            && world[1] <= f[1] + f[3]
                            && world[0] >= f[0] - RESIZE_BORDER / 2.0
                            && world[0] <= f[0] + f[2] + RESIZE_BORDER / 2.0;
                        (inside && (left || right || bottom)).then_some((id, [left, right, bottom]))
                    }
                    _ => None,
                });
                let border = border.filter(|(id, _)| m.theirs(BoxThing::Label(*id)).is_none());
                if let Some((e, c, s)) = connector {
                    self.gesture = Gesture::Wiring(e, c, s);
                } else if let Some((id, b)) = border {
                    self.gesture = Gesture::Resizing(id, b);
                } else if let Some(&top) = pressed.last() {
                    let set = if self.selected.iter().any(|s| pressed.contains(s)) {
                        self.selected.clone()
                    } else {
                        vec![top]
                    };
                    self.gesture = Gesture::Dragging(set);
                } else {
                    self.gesture = Gesture::Rect(mouse);
                }
            }
        }
        if let Some(p) = self.press {
            let moved =
                ((world[0] - p[0]).powi(2) + (world[1] - p[1]).powi(2)).sqrt() > DRAG_THRESHOLD;
            self.active = moved && !m.locked;
        }
        // Release (§8.5 click).
        if self.prev_primary
            && !input.primary_held
            && let Some(p) = self.press.take()
        {
            let amount = [world[0] - p[0], world[1] - p[1]];
            let gesture = std::mem::replace(&mut self.gesture, Gesture::None);
            let active = std::mem::take(&mut self.active);
            if let Some(prefab) = self.held.take() {
                if on_area && !m.locked {
                    push(
                        ctx,
                        BoxAction::AddComponent {
                            prefab,
                            position: world,
                        },
                    );
                }
            } else {
                match gesture {
                    Gesture::Resizing(id, b) if active => {
                        if let Some(l) = m.labels.iter().find(|l| l.id == id) {
                            let (pos, size) = resized(l, b, amount);
                            push(
                                ctx,
                                BoxAction::ResizeLabel {
                                    id,
                                    position: pos,
                                    size,
                                },
                            );
                        }
                    }
                    Gesture::Dragging(set) if active => {
                        push(ctx, move_action(&set, amount));
                    }
                    Gesture::Wiring(from, _, _) if active => {
                        if let Some((to, _, _)) = Self::connector_at(&geoms, world)
                            && let Some(prefab) = m.selected_wire
                        {
                            push(
                                ctx,
                                BoxAction::AddWire {
                                    a: from,
                                    b: to,
                                    prefab,
                                },
                            );
                        }
                    }
                    Gesture::Rect(start) => {
                        let a = self.to_world(r, start);
                        let (w, h) = ((world[0] - a[0]).abs(), (world[1] - a[1]).abs());
                        if w >= RECT_MIN / self.camera.zoom && h >= RECT_MIN / self.camera.zoom {
                            let sel = [a[0].min(world[0]), a[1].min(world[1]), w, h];
                            let hit: Vec<NodeRef> = geoms
                                .iter()
                                .filter(|g| intersects(g.full(), sel))
                                .map(|g| g.node)
                                .filter(|n| m.theirs(n.thing()).is_none())
                                .collect();
                            if !shift {
                                self.selected.clear();
                            }
                            self.selected.extend(hit);
                        } else {
                            self.click_select(&geoms, m, world, shift);
                        }
                    }
                    _ => self.click_select(&geoms, m, world, shift),
                }
            }
        }
        self.prev_primary = input.primary_held;
        // Context menu (§8.6).
        if input.secondary_clicked && on_area {
            let mut options = vec![MenuOption {
                enabled: !m.locked,
                ..MenuOption::new(m.texts.add_label.clone())
            }];
            let mut choices = vec![ContextChoice::AddLabel(world)];
            let wire = Self::wire_at(&geoms, m, world);
            let node = geoms
                .iter()
                .rev()
                .filter(|g| m.theirs(g.node.thing()).is_none())
                .find(|g| contains(g.full(), world) && !matches!(g.node, NodeRef::Io(_)))
                .map(|g| g.node);
            if wire.is_some() || node.is_some() {
                let (nodes, wires) = match (node, wire) {
                    (_, Some(w)) => (
                        Vec::new(),
                        if self.selected_wires.contains(&w) {
                            self.selected_wires.clone()
                        } else {
                            vec![w]
                        },
                    ),
                    (Some(n), None) => (
                        if self.selected.contains(&n) {
                            self.selected
                                .iter()
                                .copied()
                                .filter(|x| std::mem::discriminant(x) == std::mem::discriminant(&n))
                                .collect()
                        } else {
                            vec![n]
                        },
                        Vec::new(),
                    ),
                    (None, None) => (Vec::new(), Vec::new()),
                };
                options.push(MenuOption {
                    enabled: !m.locked,
                    ..MenuOption::new(m.texts.delete.clone())
                });
                choices.push(ContextChoice::Delete(nodes, wires));
            }
            let id = ui.open_context_menu("", options);
            self.context = Some((id, choices));
        }
        // Delete key / Ctrl + D (§8.5).
        if input.delete && ui.keyboard_focus().is_none() && !m.locked {
            let nodes = self.selected.clone();
            let wires = self.selected_wires.clone();
            self.delete(ctx, &nodes, &wires);
        }
    }

    fn delete(&mut self, ctx: &mut Ctx<'_>, nodes: &[NodeRef], wires: &[u16]) {
        let comps: Vec<u16> = nodes
            .iter()
            .filter_map(|n| match n {
                NodeRef::Component(id) => Some(*id),
                _ => None,
            })
            .collect();
        let labels: Vec<u16> = nodes
            .iter()
            .filter_map(|n| match n {
                NodeRef::Label(id) => Some(*id),
                _ => None,
            })
            .collect();
        if !comps.is_empty() {
            push(ctx, BoxAction::RemoveComponents(comps));
        }
        if !wires.is_empty() {
            push(ctx, BoxAction::RemoveWires(wires.to_vec()));
        }
        if !labels.is_empty() {
            push(ctx, BoxAction::RemoveLabels(labels));
        }
        self.selected.retain(|n| !nodes.contains(n));
        self.selected_wires.retain(|w| !wires.contains(w));
    }

    /// Says what is selected when that has changed, without what is gone or what somebody else was
    /// faster to select.
    fn say_selection(&mut self, ctx: &mut Ctx<'_>, m: &CircuitBoxModel) {
        self.selected.retain(|n| m.theirs(n.thing()).is_none());
        self.selected_wires
            .retain(|&w| m.theirs(BoxThing::Wire(w)).is_none());
        self.selected.retain(|n| match n {
            NodeRef::Component(id) => m.components.iter().any(|c| c.id == *id),
            NodeRef::Label(id) => m.labels.iter().any(|l| l.id == *id),
            NodeRef::Io(_) => true,
        });
        self.selected_wires
            .retain(|w| m.wires.iter().any(|x| x.id == *w));
        let nodes = self.selected.iter().map(|n| n.thing());
        let wires = self.selected_wires.iter().map(|&w| BoxThing::Wire(w));
        let now: Vec<BoxThing> = nodes.chain(wires).collect();
        if now != self.said {
            self.said.clone_from(&now);
            push(ctx, BoxAction::Select(now));
        }
    }

    fn click_select(
        &mut self,
        geoms: &[NodeGeom],
        m: &CircuitBoxModel,
        world: [f32; 2],
        shift: bool,
    ) {
        let wire = Self::wire_at(geoms, m, world);
        let top = geoms
            .iter()
            .rev()
            .filter(|g| contains(g.full(), world) && m.theirs(g.node.thing()).is_none())
            .find(|g| !(matches!(g.node, NodeRef::Label(_)) && wire.is_some()))
            .map(|g| g.node);
        if !shift {
            self.selected.clear();
        }
        if let Some(n) = top {
            if !self.selected.contains(&n) {
                self.selected.push(n);
            }
        } else if let Some(w) = wire {
            if !shift {
                self.selected_wires.clear();
            }
            if !self.selected_wires.contains(&w) {
                self.selected_wires.push(w);
            }
            return;
        }
        if !shift {
            self.selected_wires.clear();
        }
    }

    fn tile_rects(&self, ui: &Ui, m: &CircuitBoxModel) -> Vec<(usize, Rect)> {
        let r = ui.rect(self.tiles);
        let side = ((r.w as f32 * 0.1) as i32).max(50);
        let per_row = (r.w / side).max(1);
        let filter = ui.text_box_text(self.filter).to_lowercase();
        m.tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                filter.trim().is_empty() || t.name.to_lowercase().contains(filter.trim())
            })
            .enumerate()
            .map(|(k, (i, _))| {
                let k = k as i32;
                (
                    i,
                    Rect::new(
                        r.x + (k % per_row) * side,
                        r.y + (k / per_row) * side - self.tile_scroll as i32,
                        side,
                        side,
                    ),
                )
            })
            .collect()
    }

    fn tile_at<'m>(
        &self,
        ui: &Ui,
        m: &'m CircuitBoxModel,
        p: [f32; 2],
    ) -> Option<&'m BoxTileModel> {
        self.tile_rects(ui, m)
            .into_iter()
            .find(|(_, r)| r.contains(p))
            .and_then(|(i, _)| m.tiles.get(i))
    }

    /// Draws the area, the tiles or the picker when `id` is one of them.
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &CircuitBoxModel,
    ) {
        if id == self.area {
            self.draw_area(ui, list, m);
        } else if id == self.tiles {
            self.draw_tiles(ui, list, m);
        }
        if id == self.area {
            self.draw_picker(ui, list, m);
        }
    }

    fn draw_tiles(&self, ui: &mut Ui, list: &mut UiDrawList, m: &CircuitBoxModel) {
        let font = ui.font("SmallFont");
        let grey = Color::rgba(64, 64, 64, 204);
        for (i, r) in self.tile_rects(ui, m) {
            let t = &m.tiles[i];
            list.rect(r.to_f32(), [0.0, 0.0, 0.0, 0.35]);
            crate::paint::outline(list, r, Color::rgba(120, 120, 120, 255), 1);
            if let Some(icon) = &t.icon {
                let k = ((r.h as f32 * 0.6) / icon.source[2].max(icon.source[3])).min(1.5);
                let c = if t.enabled { t.color } else { grey };
                sprite(
                    list,
                    icon,
                    [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 * 0.4],
                    [k, k],
                    0.0,
                    c,
                );
            }
            if let Some(f) = &font {
                list.cmds.push(DrawCmd::Text {
                    font: Arc::clone(f),
                    text: t.name.chars().take(14).collect(),
                    origin: [
                        r.x as f32 + r.w as f32 / 2.0,
                        r.y as f32 + r.h as f32 * 0.75,
                    ],
                    color: Color::WHITE.to_f32(),
                    scale: 1.0,
                    align: abyssal_font::LineAlign::Center,
                    colors: None,
                });
            }
        }
    }

    fn draw_picker(&self, ui: &mut Ui, list: &mut UiDrawList, m: &CircuitBoxModel) {
        if m.locked {
            return;
        }
        let r = ui.rect(self.picker);
        list.clip(Some(r.to_f32()));
        let font = ui.font("SmallFont");
        let row = (r.h as f32 / m.wire_prefabs.len().max(1) as f32).min(48.0);
        for (k, w) in m.wire_prefabs.iter().enumerate() {
            let y = r.y as f32 + row * k as f32;
            if m.selected_wire == Some(w.prefab) {
                list.rect([r.x as f32, y, r.w as f32, row], [1.0, 1.0, 1.0, 0.2]);
            }
            if let Some(icon) = &w.icon {
                let k = (row * 0.8 / icon.source[2].max(icon.source[3])).min(1.0);
                sprite(
                    list,
                    icon,
                    [r.x as f32 + row / 2.0, y + row / 2.0],
                    [k, k],
                    0.0,
                    w.color,
                );
            }
            if let Some(f) = &font {
                list.cmds.push(DrawCmd::Text {
                    font: Arc::clone(f),
                    text: w.name.clone(),
                    origin: [r.x as f32 + row, y + row / 2.0 - 7.0],
                    color: Color::WHITE.to_f32(),
                    scale: 1.0,
                    align: abyssal_font::LineAlign::Left,
                    colors: None,
                });
            }
        }
        list.clip(None);
    }

    fn draw_area(&mut self, ui: &mut Ui, list: &mut UiDrawList, m: &CircuitBoxModel) {
        let r = ui.rect(self.area);
        let z = self.camera.zoom;
        let s = ui.scale().scale;
        list.clip(Some(r.to_f32()));
        list.rect(r.to_f32(), [0.05, 0.06, 0.07, 0.95]);
        // Out-of-bounds tint and the grid (§8.2).
        let red = named(ui, "Red", Color::rgba(255, 0, 0, 255));
        let tint = Color::rgba(red.r, red.g, red.b, 84).to_f32();
        let tl = self.to_screen(r, [-HALF_AREA, HALF_AREA]);
        let br = self.to_screen(r, [HALF_AREA, -HALF_AREA]);
        let (x0, y0, x1, y1) = (
            r.x as f32,
            r.y as f32,
            (r.x + r.w) as f32,
            (r.y + r.h) as f32,
        );
        if tl[0] > x0 {
            list.rect([x0, y0, tl[0] - x0, y1 - y0], tint);
        }
        if br[0] < x1 {
            list.rect([br[0], y0, x1 - br[0], y1 - y0], tint);
        }
        if tl[1] > y0 {
            list.rect(
                [tl[0].max(x0), y0, br[0].min(x1) - tl[0].max(x0), tl[1] - y0],
                tint,
            );
        }
        if br[1] < y1 {
            list.rect(
                [
                    tl[0].max(x0),
                    br[1],
                    br[0].min(x1) - tl[0].max(x0),
                    y1 - br[1],
                ],
                tint,
            );
        }
        let grid_c = [1.0, 1.0, 1.0, 0.05];
        let w0 = self.to_world(r, [x0, y1]);
        let w1 = self.to_world(r, [x1, y0]);
        let mut gx = (w0[0] / GRID).floor() * GRID;
        while gx <= w1[0] {
            let sx = self.to_screen(r, [gx, 0.0])[0];
            list.rect([sx, y0, 1.0, y1 - y0], grid_c);
            gx += GRID;
        }
        let mut gy = (w0[1] / GRID).floor() * GRID;
        while gy <= w1[1] {
            let sy = self.to_screen(r, [0.0, gy])[1];
            list.rect([x0, sy, x1 - x0, 1.0], grid_c);
            gy += GRID;
        }
        let geoms = self.layout(ui, m);
        let styles = Arc::clone(&ui.resources().styles);
        let language = ui.resources().language.clone();
        let slice = ui.scale().slice_scale;
        let frame_sp = styles
            .style("CircuitBoxFrame")
            .and_then(|st| st.sprites_for(State::None).next().cloned());
        let top_sp = styles
            .style("CircuitBoxTop")
            .and_then(|st| st.sprites_for(State::None).next().cloned());
        let yellow = named(ui, "Yellow", Color::rgba(255, 255, 0, 255));
        let blue = named(ui, "Blue", Color::rgba(0, 0, 255, 255));
        let text_normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let large = ui.font("LargeFont");
        let regular = ui.font("Font");
        let sub = ui.font("SubHeadingFont");
        let screen_rect = |a: &Self, w: [f32; 4]| {
            let p = a.to_screen(r, [w[0], w[1] + w[3]]);
            Rect::new(
                p[0] as i32,
                p[1] as i32,
                (w[2] * z) as i32,
                (w[3] * z) as i32,
            )
        };
        let ghost = |n: NodeRef| -> Option<[f32; 2]> {
            match (&self.gesture, self.active, self.press) {
                (Gesture::Dragging(set), true, Some(p)) if set.contains(&n) => {
                    Some([self.world_mouse[0] - p[0], self.world_mouse[1] - p[1]])
                }
                _ => None,
            }
        };
        let mut texts: Vec<AreaText> = Vec::new();
        let draw_node = |me: &Self,
                         ui: &mut Ui,
                         list: &mut UiDrawList,
                         g: &NodeGeom,
                         color: Color,
                         offset: [f32; 2]| {
            let body = [
                g.body[0] + offset[0],
                g.body[1] + offset[1],
                g.body[2],
                g.body[3],
            ];
            let header = [body[0], body[1] + body[3] - 1.0, body[2], HEADER + 1.0];
            let br = screen_rect(me, body);
            let hr = screen_rect(me, header);
            match &frame_sp {
                Some(sp) => crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    br,
                    color,
                    &language,
                    slice,
                    ui.textures(),
                ),
                None => list.rect(br.to_f32(), color.to_f32()),
            }
            match &top_sp {
                Some(sp) => crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    hr,
                    color,
                    &language,
                    slice,
                    ui.textures(),
                ),
                None => list.rect(hr.to_f32(), color.to_f32()),
            }
        };
        let alpha = |c: Color, k: f32| Color::rgba(c.r, c.g, c.b, (f32::from(c.a) * k) as u8);
        let highlight = |own: bool, what: BoxThing| {
            if own { Some(yellow) } else { m.theirs(what) }
        };
        // 1. Labels.
        for g in geoms.iter().filter(|g| matches!(g.node, NodeRef::Label(_))) {
            if let Some(color) = highlight(self.selected.contains(&g.node), g.node.thing()) {
                let f = g.full();
                let inf = (8.0 * s).trunc() / z;
                let sr = screen_rect(
                    self,
                    [f[0] - inf, f[1] - inf, f[2] + 2.0 * inf, f[3] + 2.0 * inf],
                );
                list.rect(sr.to_f32(), alpha(color, NODE_ALPHA).to_f32());
            }
            draw_node(self, ui, list, g, g.color, [0.0; 2]);
            if let NodeRef::Label(id) = g.node
                && let Some(l) = m.labels.iter().find(|l| l.id == id)
            {
                let f = g.full();
                let p = self.to_screen(r, [f[0] + 8.0, f[1] + f[3] - 8.0]);
                texts.push((large.clone(), l.header.clone(), p, Color::WHITE));
                let p = self.to_screen(r, [f[0] + 8.0, f[1] + f[3] - HEADER - 8.0]);
                texts.push((regular.clone(), l.body.clone(), p, Color::WHITE));
            }
        }
        // 2. Wires.
        for w in &m.wires {
            let (Some(a), Some(b)) = (
                Self::end_anchor(&geoms, &w.from),
                Self::end_anchor(&geoms, &w.to),
            ) else {
                continue;
            };
            let own = self.selected_wires.contains(&w.id);
            if let Some(color) = highlight(own, BoxThing::Wire(w.id)) {
                self.draw_curve(list, r, a, b, WIRE_WIDTH + 10.0, color);
            }
            self.draw_curve(list, r, a, b, WIRE_WIDTH, w.color);
        }
        // 3–4. Component and I/O nodes.
        for g in geoms
            .iter()
            .filter(|g| !matches!(g.node, NodeRef::Label(_)))
        {
            if let Some(color) = highlight(self.selected.contains(&g.node), g.node.thing()) {
                let f = g.full();
                let inf = (8.0 * s).trunc() / z;
                let sr = screen_rect(
                    self,
                    [f[0] - inf, f[1] - inf, f[2] + 2.0 * inf, f[3] + 2.0 * inf],
                );
                list.rect(sr.to_f32(), alpha(color, NODE_ALPHA).to_f32());
            }
            draw_node(self, ui, list, g, alpha(g.color, NODE_ALPHA), [0.0; 2]);
            if let NodeRef::Component(id) = g.node
                && let Some(c) = m.components.iter().find(|c| c.id == id)
            {
                let f = g.full();
                let top_left = self.to_screen(r, [f[0], f[1] + f[3]]);
                let mut tx = top_left[0] + 8.0 * z;
                if let Some(icon) = &c.icon {
                    let k = HEADER * z / icon.source[2].min(icon.source[3]).max(1.0);
                    sprite(
                        list,
                        icon,
                        [
                            top_left[0] + HEADER * z / 2.0,
                            top_left[1] + HEADER * z / 2.0,
                        ],
                        [k, k],
                        0.0,
                        Color::WHITE,
                    );
                    tx = top_left[0] + HEADER * z + 8.0 * z;
                }
                texts.push((
                    large.clone(),
                    c.title.clone(),
                    [tx, top_left[1] + HEADER * z / 2.0 - 12.0],
                    text_normal,
                ));
            }
            // Connectors.
            let connectors: Vec<(BoxEnd, [f32; 2], bool)> = g.connectors.clone();
            for (e, c, src) in connectors {
                let p = self.to_screen(r, c);
                let half = CONNECTOR * z / 2.0;
                let knob = Rect::new(
                    (p[0] - half) as i32,
                    (p[1] - half) as i32,
                    (CONNECTOR * z) as i32,
                    (CONNECTOR * z) as i32,
                );
                list.rect(
                    knob.to_f32(),
                    alpha(Color::rgba(40, 70, 150, 255), NODE_ALPHA).to_f32(),
                );
                crate::paint::outline(list, knob, Color::rgba(200, 200, 200, 255), 1);
                let hover = ((self.world_mouse[0] - c[0]).abs() <= CONNECTOR / 2.0)
                    && ((self.world_mouse[1] - c[1]).abs() <= CONNECTOR / 2.0);
                if hover {
                    crate::paint::outline(list, knob, yellow, 2);
                }
                let (label, screwed) = label_of(m, &e);
                if screwed {
                    let inner = Rect::new(
                        knob.x + knob.w / 3,
                        knob.y + knob.h / 3,
                        knob.w / 3,
                        knob.h / 3,
                    );
                    list.rect(inner.to_f32(), [0.8, 0.8, 0.8, 1.0]);
                }
                let tw = match self.text_lens.get(&label) {
                    Some(&w) => w,
                    None => measure(ui, "SubHeadingFont", &label),
                } * z;
                let gap = (8.0 * s).trunc() * z;
                let tx = if src {
                    p[0] - half - gap - tw
                } else {
                    p[0] + half + gap
                };
                texts.push((sub.clone(), label, [tx, p[1] - 9.0 * z], text_normal));
            }
        }
        // 5. Drag ghosts.
        for g in &geoms {
            if let Some(off) = ghost(g.node) {
                draw_node(self, ui, list, g, alpha(g.color, GHOST_ALPHA), off);
            }
        }
        // 6. Resize outline.
        if let (Gesture::Resizing(id, b), true, Some(p)) = (&self.gesture, self.active, self.press)
            && let Some(l) = m.labels.iter().find(|l| l.id == *id)
        {
            let (pos, size) = resized(
                l,
                *b,
                [self.world_mouse[0] - p[0], self.world_mouse[1] - p[1]],
            );
            let rr = screen_rect(
                self,
                [
                    pos[0] - size[0] / 2.0,
                    pos[1] - size[1] / 2.0,
                    size[0],
                    size[1],
                ],
            );
            crate::paint::outline(list, rr, yellow, 1);
        }
        // 7. The dragged wire.
        if let (Gesture::Wiring(_, c, src), true) = (&self.gesture, self.active) {
            let (a, b) = if *src {
                (*c, self.world_mouse)
            } else {
                (self.world_mouse, *c)
            };
            self.draw_curve(list, r, a, b, WIRE_WIDTH, yellow);
        }
        for (font, t, p, c) in texts {
            if let Some(f) = font
                && !t.is_empty()
            {
                list.cmds.push(DrawCmd::Text {
                    font: f,
                    text: t,
                    origin: p,
                    color: c.to_f32(),
                    scale: z.clamp(0.5, 1.5),
                    align: abyssal_font::LineAlign::Left,
                    colors: None,
                });
            }
        }
        // HUD layer (§8.8): selection rectangle, held component, banner.
        if let Gesture::Rect(start) = self.gesture
            && self.press.is_some()
        {
            let a = start;
            let b = self.mouse;
            let rr = Rect::new(
                a[0].min(b[0]) as i32,
                a[1].min(b[1]) as i32,
                (a[0] - b[0]).abs() as i32,
                (a[1] - b[1]).abs() as i32,
            );
            crate::paint::outline(list, rr, blue, 1);
        }
        if let Some(prefab) = self.held
            && let Some(t) = m.tiles.iter().find(|t| t.prefab == prefab)
            && let Some(icon) = &t.icon
        {
            sprite(list, icon, self.mouse, [z; 2], 0.0, Color::WHITE);
        }
        if m.locked
            && let Some(f) = &large
        {
            let tw = measure(ui, "LargeFont", &m.texts.locked);
            let at = [
                r.x as f32 + (r.w as f32 - tw) / 2.0,
                r.y as f32 + r.h as f32 * 0.05,
            ];
            list.rect(
                [at[0] - 8.0, at[1] - 8.0, tw + 16.0, 40.0],
                [0.0, 0.0, 0.0, 0.8],
            );
            list.cmds.push(DrawCmd::Text {
                font: Arc::clone(f),
                text: m.texts.locked.clone(),
                origin: at,
                color: red.to_f32(),
                scale: 1.0,
                align: abyssal_font::LineAlign::Left,
                colors: None,
            });
        }
        list.clip(None);
    }

    fn draw_curve(
        &self,
        list: &mut UiDrawList,
        r: Rect,
        a: [f32; 2],
        b: [f32; 2],
        width: f32,
        color: Color,
    ) {
        let pts = wire_curve(a, b);
        let (p, backwards) = square_line(a, b);
        let z = self.camera.zoom;
        let mut segs: Vec<([f32; 2], [f32; 2])> = pts.windows(2).map(|w| (w[0], w[1])).collect();
        if backwards {
            segs.push((p[0], p[1]));
            segs.push((p[4], p[5]));
        } else {
            segs.push((a, p[1]));
            segs.push((p[4], b));
        }
        for (x, y) in segs {
            line(
                list,
                None,
                self.to_screen(r, x),
                self.to_screen(r, y),
                width * z,
                color,
            );
        }
    }
}

fn push(ctx: &mut Ctx<'_>, a: BoxAction) {
    ctx.actions.push(MachineAction::CircuitBox(ctx.item, a));
}

fn move_action(set: &[NodeRef], amount: [f32; 2]) -> BoxAction {
    let mut components = Vec::new();
    let mut io = Vec::new();
    let mut labels = Vec::new();
    for n in set {
        match *n {
            NodeRef::Component(id) => components.push(id),
            NodeRef::Io(input) => io.push(input),
            NodeRef::Label(id) => labels.push(id),
        }
    }
    BoxAction::Move {
        components,
        io,
        labels,
        amount,
    }
}

/// The label after resizing by `amount` on borders left/right/bottom: new
/// centre and size (≥ 128 × 8).
fn resized(l: &BoxLabelModel, b: [bool; 3], amount: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let mut left = l.position[0] - l.size[0] / 2.0;
    let mut right = l.position[0] + l.size[0] / 2.0;
    let top = l.position[1] + l.size[1] / 2.0;
    let mut bottom = l.position[1] - l.size[1] / 2.0;
    if b[0] {
        left = (left + amount[0]).min(right - LABEL_MIN[0]);
    }
    if b[1] {
        right = (right + amount[0]).max(left + LABEL_MIN[0]);
    }
    if b[2] {
        bottom = (bottom + amount[1]).min(top - LABEL_MIN[1] - HEADER);
    }
    (
        [(left + right) / 2.0, (top + bottom) / 2.0],
        [right - left, top - bottom],
    )
}

fn intersects(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] <= b[0] + b[2] && b[0] <= a[0] + a[2] && a[1] <= b[1] + b[3] && b[1] <= a[1] + a[3]
}

fn seg_dist(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((a[0] + d[0] * t - p[0]).powi(2) + (a[1] + d[1] * t - p[1]).powi(2)).sqrt()
}

fn label_of(m: &CircuitBoxModel, e: &BoxEnd) -> (String, bool) {
    match e {
        BoxEnd::Pin(name) => m
            .inputs
            .iter()
            .chain(&m.outputs)
            .find(|p| &p.name == name)
            .map_or((name.clone(), false), |p| (p.label.clone(), p.screwed)),
        BoxEnd::Component { id, name } => m
            .components
            .iter()
            .find(|c| c.id == *id)
            .and_then(|c| c.connectors.iter().find(|x| &x.name == name))
            .map_or((name.clone(), false), |x| (x.label.clone(), x.screwed)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_line_forward_and_backwards() {
        let (p, back) = square_line([0.0, 0.0], [200.0, 100.0]);
        assert!(!back);
        assert_eq!(p[2], [100.0, 0.0]);
        assert_eq!(p[3], [100.0, 100.0]);
        // Target behind the start: knobs and a middle height.
        let (p, back) = square_line([0.0, 0.0], [-100.0, 100.0]);
        assert!(back);
        assert_eq!(p[1], [16.0, 0.0]);
        assert_eq!(p[2], [16.0, 50.0]);
        assert_eq!(p[4], [-116.0, 100.0]);
        assert_eq!(p[3], [-116.0, 50.0]);
    }

    #[test]
    fn curve_samples_and_ends() {
        let c = wire_curve([0.0, 0.0], [200.0, 100.0]);
        assert_eq!(c.first(), Some(&[0.0, 0.0]));
        assert_eq!(c.last(), Some(&[200.0, 100.0]));
        // Two halves of 10 samples sharing the centre.
        assert_eq!(c.len(), 19);
    }

    #[test]
    fn node_size_and_connectors() {
        let conns = vec![
            (BoxEnd::Pin("a".into()), false, 0, 100.0),
            (BoxEnd::Pin("b".into()), false, 1, 80.0),
            (BoxEnd::Pin("c".into()), true, 0, 60.0),
        ];
        let g = node_geom(NodeRef::Component(0), [0.0, 300.0], Color::WHITE, &conns);
        // width = 100 + 64 + 60, height = 64 + 32 × 2.
        assert_eq!(g.body[2], 224.0);
        assert_eq!(g.body[3], 128.0);
        let src = g.connectors.iter().find(|c| c.2).expect("source");
        assert_eq!(src.1, [224.0 / 2.0 - 32.0, 300.0]);
        let sinks: Vec<_> = g.connectors.iter().filter(|c| !c.2).map(|c| c.1).collect();
        // n = 2: k = 0 → down −16, k = 1 → +16.
        assert_eq!(sinks, vec![[-80.0, 316.0], [-80.0, 284.0]]);
        assert_eq!(anchor(src.1, true), [80.0 + 16.0 + 24.0, 300.0]);
    }

    #[test]
    fn label_resize_clamps() {
        let l = BoxLabelModel {
            id: 0,
            color: Color::WHITE,
            position: [0.0, 0.0],
            size: [256.0, 256.0],
            header: String::new(),
            body: String::new(),
        };
        let (_, size) = resized(&l, [false, true, false], [-500.0, 0.0]);
        assert_eq!(size[0], 128.0);
        let (pos, size) = resized(&l, [false, false, true], [0.0, -64.0]);
        assert_eq!(size[1], 320.0);
        assert_eq!(pos[1], -32.0);
    }
}
