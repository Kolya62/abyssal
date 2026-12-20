// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The connection panel interface: connectors and labels, wires with their
//! plugs and labels, the held wire, hanging wires, hover and dragging.
//! Rules: `docs/specs/wiring.md` §5, §6.1–§6.4.
//!
//! Everything is drawn by one custom layer over the frame; the frame
//! itself is the component's `<GuiFrame>`.

use std::sync::Arc;

use super::widgets::{measure, named};
use super::{Ctx, MachineAction};
use crate::color::Color;
use crate::draw::{DrawCmd, UiDrawList};
use crate::hud::inventory::{HudTexts, ItemId};
use crate::rect::Rect;
use crate::style::State;
use crate::ui::{Layout, NodeId, Ui, UiEvent};

// Matches original behaviour: panel layout constants (`wiring.md` §12).
const CONNECTOR_INSET: f32 = 80.0;
const FIRST_ROW: f32 = 60.0;
const WIRE_INSET: f32 = 5.0;
const WIRE_FIRST_ROW: f32 = 30.0;
const WIRE_SPAN_INSET: f32 = 20.0;
const CONNECTOR_SIZE: f32 = 35.0;
const LABEL_GAP: f32 = 25.0;
const LABEL_PAD: [f32; 2] = [10.0, 3.0];
const WIRE_WIDTH: f32 = 12.0;
const WIRE_HOVER_EXTRA: f32 = 5.0;
const WIRE_SHORT: f32 = 30.0;
const CONNECTOR_RADIUS: f32 = 20.0;
const WIRE_END_RADIUS: f32 = 20.0;
const LINE_HOVER_SQ: f32 = 36.0;
const HELD_LENGTH: f32 = 150.0;
const HANGING_HEIGHT: f32 = 100.0;
const HANGING_SPREAD: f32 = 0.75;
const HANGING_LABEL_GAP: f32 = 20.0;
const OVERLAP_PAD: f32 = 15.0;
const HEIGHT_STEP: i32 = 10;
const LABEL_BOX: [f32; 2] = [100.0, 14.0];
const STEEL_BLUE: Color = Color::rgba(70, 130, 180, 255);
const LIGHT_GREEN: Color = Color::rgba(144, 238, 144, 255);

/// One wire on the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelWireModel {
    /// The wire item.
    pub wire: ItemId,
    /// Wire colour.
    pub color: Color,
    /// Far end label: "item (connection)", or empty.
    pub label: String,
    /// Effectively locked.
    pub locked: bool,
    /// The wire item is disabled.
    pub disabled: bool,
    /// Hidden (not listed).
    pub hidden: bool,
    /// `HiddenInGame` (skipped outside the editor).
    pub hidden_in_game: bool,
    /// May be dragged.
    pub can_drag: bool,
    /// May leave the panel into the inventory.
    pub can_take_off: bool,
}

/// One connection on the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelConnectionModel {
    /// Index in panel order (what actions name).
    pub index: usize,
    /// Label text (display name, upper case).
    pub label: String,
    /// Output (right side).
    pub output: bool,
    /// Power connection (red label).
    pub power: bool,
    /// Display order.
    pub order: i32,
    /// Wires in wire-set order.
    pub wires: Vec<PanelWireModel>,
}

/// What the connection panel shows (`wiring.md` §5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConnectionPanelModel {
    /// Connections in panel order.
    pub connections: Vec<PanelConnectionModel>,
    /// Hanging wires.
    pub hanging: Vec<PanelWireModel>,
    /// The held wire not connected here.
    pub held: Option<PanelWireModel>,
    /// The panel is effectively locked.
    pub locked: bool,
    /// The sub editor (hidden-in-game wires shown).
    pub editor: bool,
    /// Text of `ConnectionLocked`.
    pub locked_text: String,
}

/// Where a dragged wire end was released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewireTarget {
    /// On connector `index` (panel order) (§6.2).
    Connector(usize),
    /// Anywhere else on or off the panel (§6.3).
    Elsewhere,
    /// Outside the frame, into the inventory (§6.4); the connection the
    /// wire was drawn on, if any.
    TakeOff(Option<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    wire: ItemId,
    connection: Option<usize>,
    take_off: bool,
}

/// Geometry of the panel for one frame (§5.2).
#[derive(Debug, Clone, PartialEq)]
pub struct PanelGeometry {
    /// Connector centres in drawing order: (model index, centre).
    pub connectors: Vec<(usize, [f32; 2])>,
    /// Wire start per (model connection index, wire position): start.
    pub wire_starts: Vec<Vec<[f32; 2]>>,
}

/// Connector and wire start positions (§5.2) for frame `r` at GUI scale
/// `s`. Connections are taken in display order per side.
pub fn geometry(r: Rect, s: f32, m: &ConnectionPanelModel) -> PanelGeometry {
    let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    let order = display_order(m);
    let count = |out: bool| {
        m.connections
            .iter()
            .filter(|c| c.output == out)
            .count()
            .max(1) as i32
    };
    let interval = |out: bool| ((h as i32 - (FIRST_ROW * s) as i32) / count(out)) as f32;
    let total_wires: usize = m.connections.iter().map(|c| c.wires.len()).sum();
    let wire_interval =
        ((h as i32 - (WIRE_SPAN_INSET * s) as i32) / total_wires.max(1) as i32) as f32;
    let mut next = [
        [x + CONNECTOR_INSET * s, y + FIRST_ROW * s],
        [x + w - CONNECTOR_INSET * s, y + FIRST_ROW * s],
    ];
    let mut wire_next = [
        [x + WIRE_INSET * s, y + WIRE_FIRST_ROW * s],
        [x + w - WIRE_INSET * s, y + WIRE_FIRST_ROW * s],
    ];
    let mut connectors = Vec::new();
    let mut wire_starts = vec![Vec::new(); m.connections.len()];
    for i in order {
        let c = &m.connections[i];
        let side = usize::from(c.output);
        connectors.push((i, next[side]));
        next[side][1] += interval(c.output);
        for _ in &c.wires {
            wire_starts[i].push(wire_next[side]);
            wire_next[side][1] += wire_interval;
        }
    }
    PanelGeometry {
        connectors,
        wire_starts,
    }
}

/// Model indices in display order (stable).
fn display_order(m: &ConnectionPanelModel) -> Vec<usize> {
    let mut v: Vec<usize> = (0..m.connections.len()).collect();
    v.sort_by_key(|&i| m.connections[i].order);
    v
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// Squared distance from `p` to the segment `a`–`b`.
fn segment_dist2(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 <= 0.0 {
        return dist2(a, p);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
    dist2([a[0] + d[0] * t, a[1] + d[1] * t], p)
}

/// The end of a wire line: 30·s short of the connector along the line.
fn line_end(start: [f32; 2], connector: [f32; 2], s: f32) -> [f32; 2] {
    let d = [connector[0] - start[0], connector[1] - start[1]];
    let len = d[0].hypot(d[1]);
    if len <= WIRE_SHORT * s {
        return start;
    }
    let k = (len - WIRE_SHORT * s) / len;
    [start[0] + d[0] * k, start[1] + d[1] * k]
}

/// The built connection panel interface.
#[derive(Debug, Clone)]
pub struct ConnectionPanelUi {
    frame: NodeId,
    layer: NodeId,
    drag: Option<Drag>,
    hovered: Option<ItemId>,
    mouse: [f32; 2],
}

impl ConnectionPanelUi {
    /// Builds the interface: the draw layer and the label overlap growth
    /// (§5.1).
    pub fn build(
        ui: &mut Ui,
        frame: NodeId,
        m: &ConnectionPanelModel,
        _texts: &dyn HudTexts,
    ) -> Self {
        grow_for_labels(ui, frame, m);
        let layer = ui.custom(Some(frame), Layout::rel(1.0, 1.0));
        ui.recompute();
        Self {
            frame,
            layer,
            drag: None,
            hovered: None,
            mouse: [0.0; 2],
        }
    }

    /// Controls that take presses (the whole frame: wires and connectors
    /// are everywhere).
    pub fn controls(&self) -> Vec<NodeId> {
        vec![self.layer]
    }

    fn visible(w: &PanelWireModel, m: &ConnectionPanelModel) -> bool {
        !w.hidden && (m.editor || !w.hidden_in_game)
    }

    /// Hover and drag handling (§5.4–§5.6, §6.1–§6.4).
    pub fn update(
        &mut self,
        ui: &mut Ui,
        m: &ConnectionPanelModel,
        _events: &[UiEvent],
        ctx: &mut Ctx<'_>,
    ) {
        let r = ui.rect(self.frame);
        let s = ui.scale().scale;
        let mouse = ctx.input.mouse;
        self.mouse = mouse;
        let g = geometry(r, s, m);
        // A dragged wire that disappeared is forgotten.
        if let Some(d) = self.drag
            && !Self::all_wires(m).any(|w| w.wire == d.wire)
        {
            self.drag = None;
        }
        // Hover (§5.4, §5.5): with a held wire only that one.
        self.hovered = None;
        if self.drag.is_none() {
            if let Some(h) = &m.held {
                let a = [r.x as f32 + r.w as f32 / 2.0, (r.y + r.h) as f32];
                let b = [a[0], a[1] - HELD_LENGTH * s];
                if h.can_drag
                    && (segment_dist2(a, b, mouse) < LINE_HOVER_SQ
                        || dist2(b, mouse) < WIRE_END_RADIUS.powi(2))
                {
                    self.hovered = Some(h.wire);
                }
            } else {
                for (i, c) in m.connections.iter().enumerate() {
                    let Some(&(_, conn)) = g.connectors.iter().find(|(k, _)| *k == i) else {
                        continue;
                    };
                    for (k, w) in c.wires.iter().enumerate() {
                        if !Self::visible(w, m) || !w.can_drag {
                            continue;
                        }
                        let start = g.wire_starts[i][k];
                        let end = line_end(start, conn, s);
                        let between =
                            mouse[0] > start[0].min(end[0]) && mouse[0] < start[0].max(end[0]);
                        let label_box = if c.output {
                            [start[0] + 10.0, start[1] - 5.0]
                        } else {
                            [start[0] - 10.0 - LABEL_BOX[0], start[1] - 5.0]
                        };
                        let in_label = mouse[0] >= label_box[0]
                            && mouse[0] <= label_box[0] + LABEL_BOX[0]
                            && mouse[1] >= label_box[1]
                            && mouse[1] <= label_box[1] + LABEL_BOX[1];
                        if (between && segment_dist2(start, end, mouse) < LINE_HOVER_SQ)
                            || dist2(conn, mouse) < WIRE_END_RADIUS.powi(2)
                            || in_label
                        {
                            self.hovered = Some(w.wire);
                        }
                    }
                }
                for (k, w) in m.hanging.iter().enumerate() {
                    if !Self::visible(w, m) || !w.can_drag {
                        continue;
                    }
                    let x = hanging_x(r, m.hanging.len(), k);
                    let a = [x, (r.y + r.h) as f32 - HANGING_HEIGHT * s];
                    let b = [x, (r.y + r.h) as f32];
                    if segment_dist2(a, b, mouse) < LINE_HOVER_SQ {
                        self.hovered = Some(w.wire);
                    }
                }
            }
        }
        // Start a drag (§6.1).
        if ctx.input.primary_down
            && self.drag.is_none()
            && !m.locked
            && let Some(w) = self.hovered
        {
            let connection = m
                .connections
                .iter()
                .find(|c| c.wires.iter().any(|x| x.wire == w))
                .map(|c| c.index);
            let take_off = Self::all_wires(m)
                .find(|x| x.wire == w)
                .is_some_and(|x| x.can_take_off);
            self.drag = Some(Drag {
                wire: w,
                connection,
                take_off,
            });
        }
        // Release (§6.2–§6.4).
        if let Some(d) = self.drag
            && !ctx.input.primary_held
        {
            self.drag = None;
            let on = g
                .connectors
                .iter()
                .find(|(_, c)| dist2(*c, mouse) < (CONNECTOR_RADIUS * s).powi(2))
                .map(|(i, _)| m.connections[*i].index);
            let target = match on {
                Some(i) => RewireTarget::Connector(i),
                None if d.take_off && !r.contains(mouse) => RewireTarget::TakeOff(d.connection),
                None => RewireTarget::Elsewhere,
            };
            ctx.actions.push(MachineAction::Rewire {
                item: ctx.item,
                wire: d.wire,
                target,
            });
        }
    }

    fn all_wires(m: &ConnectionPanelModel) -> impl Iterator<Item = &PanelWireModel> {
        m.connections
            .iter()
            .flat_map(|c| c.wires.iter())
            .chain(&m.hanging)
            .chain(m.held.as_ref())
    }

    /// Draws the panel (§5.2–§5.7) when `id` is its layer.
    pub fn draw_custom(
        &mut self,
        ui: &mut Ui,
        id: NodeId,
        list: &mut UiDrawList,
        m: &ConnectionPanelModel,
    ) {
        if id != self.layer {
            return;
        }
        let r = ui.rect(self.frame);
        let s = ui.scale().scale;
        let g = geometry(r, s, m);
        let language = ui.resources().language.clone();
        let slice = ui.scale().slice_scale;
        let styles = Arc::clone(&ui.resources().styles);
        let first = |name: &str, state: State| {
            styles
                .style(name)
                .and_then(|st| st.sprites_for(state).next().cloned())
        };
        let label_bg = first("ConnectionPanelLabel", State::None);
        let connector = first("ConnectionPanelConnection", State::None);
        let connector_hover = first("ConnectionPanelConnection", State::Hover);
        let plug = first("ConnectionPanelConnector", State::None);
        let wire_sprite = first("ConnectionPanelWire", State::None);
        let screw = first("ConnectionPanelScrew", State::None);
        let red = named(ui, "Red", Color::rgba(255, 0, 0, 255));
        let bright = named(ui, "TextColorBright", Color::WHITE);
        let normal = named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
        let dim = named(ui, "TextColorDim", Color::rgba(150, 150, 150, 255));
        let highlight = named(ui, "TextColorHighlight", Color::WHITE);
        let small = ui.font("SmallFont");
        let regular = ui.font("Font");
        let mouse = self.mouse;
        let inside = r.contains(mouse);
        let held_alpha = if m.held.is_some() { 0.5 } else { 1.0 };
        let dragged = self.drag.map(|d| d.wire);
        let text = |list: &mut UiDrawList,
                    font: &Option<Arc<abyssal_font::ResolvedFont>>,
                    t: &str,
                    at: [f32; 2],
                    c: Color| {
            if let Some(f) = font {
                list.cmds.push(DrawCmd::Text {
                    font: Arc::clone(f),
                    text: t.to_owned(),
                    origin: at,
                    color: c.to_f32(),
                    scale: 1.0,
                    align: abyssal_font::LineAlign::Left,
                    colors: None,
                });
            }
        };
        let size = CONNECTOR_SIZE * s;
        let draw_sprite_at = |list: &mut UiDrawList,
                              ui: &mut Ui,
                              sp: &Option<crate::style::UiSprite>,
                              centre: [f32; 2],
                              side: f32,
                              color: Color| {
            if let Some(sp) = sp {
                let rect = Rect::new(
                    (centre[0] - side / 2.0) as i32,
                    (centre[1] - side / 2.0) as i32,
                    side as i32,
                    side as i32,
                );
                crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    rect,
                    color,
                    &language,
                    slice,
                    ui.textures(),
                );
            }
        };
        // Pass 1: connectors and labels (§5.3).
        for &(i, c) in &g.connectors {
            let conn = &m.connections[i];
            let tw = measure(ui, "SmallFont", &conn.label);
            let th = 14.0 * s;
            let tx = if conn.output {
                c[0] - LABEL_GAP * s - tw
            } else {
                c[0] + LABEL_GAP * s
            };
            let ty = c[1] - th / 2.0;
            let bg = Rect::new(
                (tx - (LABEL_PAD[0] * s).trunc()) as i32,
                (ty - (LABEL_PAD[1] * s).trunc()) as i32,
                (tw + 2.0 * (LABEL_PAD[0] * s).trunc()) as i32,
                (th + 2.0 * (LABEL_PAD[1] * s).trunc()) as i32,
            );
            if let Some(sp) = &label_bg {
                let tint = if conn.power { red } else { STEEL_BLUE };
                crate::paint::draw_ui_sprite(list, sp, bg, tint, &language, slice, ui.textures());
            }
            text(
                list,
                &small,
                &conn.label,
                [tx, ty + 1.0],
                Color::rgba(0, 0, 0, 204),
            );
            text(list, &small, &conn.label, [tx, ty], bright);
            draw_sprite_at(list, ui, &connector, c, size, Color::WHITE);
        }
        // Pass 2: wires (§5.4).
        for &(i, c) in &g.connectors {
            let conn = &m.connections[i];
            let mut any_visible = false;
            for (k, w) in conn.wires.iter().enumerate() {
                let start = g.wire_starts[i][k];
                if !Self::visible(w, m) || (dragged == Some(w.wire) && inside) {
                    continue;
                }
                any_visible = true;
                let end = line_end(start, c, s);
                let hovered = self.hovered == Some(w.wire);
                if hovered {
                    super::widgets::line(
                        list,
                        None,
                        start,
                        end,
                        (WIRE_WIDTH + WIRE_HOVER_EXTRA) * s,
                        LIGHT_GREEN,
                    );
                }
                let mut col = w.color;
                col.a = (f32::from(col.a) * held_alpha) as u8;
                draw_wire(
                    list,
                    ui,
                    &wire_sprite,
                    start,
                    end,
                    WIRE_WIDTH * s,
                    col,
                    &language,
                    slice,
                );
                if let Some(p) = &plug {
                    let angle =
                        (c[1] - start[1]).atan2(c[0] - start[0]) + std::f32::consts::FRAC_PI_2;
                    draw_rotated(
                        list,
                        ui,
                        p,
                        c,
                        WIRE_WIDTH * s,
                        angle,
                        Color::WHITE,
                        &language,
                    );
                }
                let mut label = if w.disabled {
                    String::new()
                } else {
                    w.label.clone()
                };
                if w.locked || w.disabled {
                    if !label.is_empty() {
                        label.push('\n');
                    }
                    label.push_str(&m.locked_text);
                }
                if !label.is_empty() {
                    let lw = measure(ui, "SmallFont", label.lines().next().unwrap_or(""));
                    let lines = label.lines().count().max(1) as f32;
                    let lh = 14.0 * s * lines;
                    let lx = if conn.output {
                        start[0] + 10.0
                    } else {
                        start[0] - 10.0 - lw
                    };
                    let ly = start[1] - 5.0;
                    list.rect(
                        [lx - 3.0, ly - 3.0, lw + 6.0, lh + 6.0],
                        [0.0, 0.0, 0.0, 0.9],
                    );
                    let color = if w.locked {
                        dim
                    } else if hovered {
                        highlight
                    } else {
                        normal
                    };
                    text(list, &small, &label, [lx, ly], color);
                }
            }
            if dist2(c, mouse) < (CONNECTOR_RADIUS * s).powi(2) {
                draw_sprite_at(list, ui, &connector_hover, c, size, Color::WHITE);
            }
            if any_visible && conn.wires.iter().any(|w| Some(w.wire) != dragged) {
                draw_sprite_at(list, ui, &screw, c, size, Color::WHITE);
            }
        }
        // The held wire (§5.5).
        if let Some(h) = &m.held
            && !(dragged == Some(h.wire) && inside)
        {
            let a = [r.x as f32 + r.w as f32 / 2.0, (r.y + r.h) as f32];
            let b = [a[0], a[1] - HELD_LENGTH * s];
            if self.hovered == Some(h.wire) {
                super::widgets::line(
                    list,
                    None,
                    a,
                    b,
                    (WIRE_WIDTH + WIRE_HOVER_EXTRA) * s,
                    LIGHT_GREEN,
                );
            }
            draw_wire(
                list,
                ui,
                &wire_sprite,
                a,
                b,
                WIRE_WIDTH * s,
                h.color,
                &language,
                slice,
            );
            if let Some(p) = &plug {
                draw_rotated(list, ui, p, b, WIRE_WIDTH * s, 0.0, Color::WHITE, &language);
            }
            if !h.label.is_empty() {
                text(list, &small, &h.label, [b[0] + 10.0, b[1] - 5.0], normal);
            }
        }
        // Hanging wires (§5.7).
        let n = m.hanging.len();
        for (k, w) in m.hanging.iter().enumerate() {
            if !Self::visible(w, m) || (dragged == Some(w.wire) && inside) {
                continue;
            }
            let x = hanging_x(r, n, k);
            let a = [x, (r.y + r.h) as f32 - HANGING_HEIGHT * s];
            let b = [x, (r.y + r.h) as f32];
            if self.hovered == Some(w.wire) {
                super::widgets::line(
                    list,
                    None,
                    a,
                    b,
                    (WIRE_WIDTH + WIRE_HOVER_EXTRA) * s,
                    LIGHT_GREEN,
                );
            }
            draw_wire(
                list,
                ui,
                &wire_sprite,
                a,
                b,
                WIRE_WIDTH * s,
                w.color,
                &language,
                slice,
            );
            if !w.label.is_empty() {
                // Rotated 45° below the frame; drawn level (text rotation
                // is not available in the draw list).
                text(
                    list,
                    &regular,
                    &w.label,
                    [b[0], b[1] + HANGING_LABEL_GAP * s],
                    Color::WHITE,
                );
            }
        }
        // The dragged wire inside the frame (§5.6).
        if let Some(d) = self.drag
            && inside
            && let Some(w) = Self::all_wires(m).find(|w| w.wire == d.wire)
        {
            let a = [r.x as f32 + r.w as f32 / 2.0, (r.y + r.h) as f32 - 10.0];
            draw_wire(
                list,
                ui,
                &wire_sprite,
                a,
                mouse,
                WIRE_WIDTH * s,
                w.color,
                &language,
                slice,
            );
            if let Some(p) = &plug {
                let angle = (mouse[1] - a[1]).atan2(mouse[0] - a[0]) + std::f32::consts::FRAC_PI_2;
                draw_rotated(
                    list,
                    ui,
                    p,
                    mouse,
                    WIRE_WIDTH * s,
                    angle,
                    Color::WHITE,
                    &language,
                );
            }
        }
        // Front overlay (§5.1).
        if let Some(st) = styles.style("ConnectionPanelFront") {
            for sp in st.sprites_for(State::None) {
                crate::paint::draw_ui_sprite(
                    list,
                    sp,
                    r,
                    Color::WHITE,
                    &language,
                    slice,
                    ui.textures(),
                );
            }
        }
    }
}

/// x of hanging wire `k` of `n` (§5.7).
fn hanging_x(r: Rect, n: usize, k: usize) -> f32 {
    let step = HANGING_SPREAD * r.w as f32 / n.max(1) as f32;
    r.x as f32 + r.w as f32 / 2.0 - step * (n as f32 - 1.0) / 2.0 + step * k as f32
}

/// A wire line with the wire sprite (or plain colour) as a rotated
/// rectangle.
#[allow(clippy::too_many_arguments)]
fn draw_wire(
    list: &mut UiDrawList,
    ui: &mut Ui,
    sprite: &Option<crate::style::UiSprite>,
    a: [f32; 2],
    b: [f32; 2],
    width: f32,
    color: Color,
    language: &str,
    _slice: f32,
) {
    let icon = sprite.as_ref().and_then(|sp| {
        let res = crate::paint::resolve(&sp.sprite, language, ui.textures())?;
        Some(crate::hud::inventory::Icon {
            texture: res.texture,
            source: res.source.to_f32(),
            origin: [0.5; 2],
        })
    });
    super::widgets::line(list, icon.as_ref(), a, b, width, color);
}

/// A style sprite centred at `pos`, scaled to `width` across, rotated.
#[allow(clippy::too_many_arguments)]
fn draw_rotated(
    list: &mut UiDrawList,
    ui: &mut Ui,
    sp: &crate::style::UiSprite,
    pos: [f32; 2],
    width: f32,
    angle: f32,
    color: Color,
    language: &str,
) {
    let Some(res) = crate::paint::resolve(&sp.sprite, language, ui.textures()) else {
        return;
    };
    let icon = crate::hud::inventory::Icon {
        texture: res.texture,
        source: res.source.to_f32(),
        origin: [0.5; 2],
    };
    let k = width / res.source.w.max(1) as f32;
    super::widgets::sprite(list, &icon, pos, [k, k], angle, color);
}

/// Label overlap growth (§5.1): widen until the label backgrounds of the
/// two sides do not overlap, then grow the height in 10 px steps until the
/// connector intervals fit a connector.
fn grow_for_labels(ui: &mut Ui, frame: NodeId, m: &ConnectionPanelModel) {
    ui.recompute();
    let r = ui.rect(frame);
    let s = ui.scale().scale;
    let centre = r.x as f32 + r.w as f32 / 2.0;
    let g = geometry(r, s, m);
    let mut right_in = centre;
    let mut left_out = centre;
    for &(i, c) in &g.connectors {
        let conn = &m.connections[i];
        let tw = measure(ui, "SmallFont", &conn.label) + 2.0 * (LABEL_PAD[0] * s).trunc();
        if conn.output {
            left_out = left_out.min(c[0] - LABEL_GAP * s - tw);
        } else {
            right_in = right_in.max(c[0] + LABEL_GAP * s + tw);
        }
    }
    let mut w = r.w;
    if left_out < right_in {
        w += (right_in - left_out) as i32 + (OVERLAP_PAD * s) as i32;
    }
    let mut h = r.h;
    let rows = |out: bool| {
        m.connections
            .iter()
            .filter(|c| c.output == out)
            .count()
            .max(1) as i32
    };
    let fits = |h: i32| {
        let ok = |out| ((h - (FIRST_ROW * s) as i32) / rows(out)) as f32 >= CONNECTOR_SIZE * s;
        ok(false) && ok(true)
    };
    while !fits(h) && h < 4 * r.h.max(1) {
        h += HEIGHT_STEP;
    }
    if w != r.w || h > r.h {
        let (sw, sh) = ui.screen();
        let w = w.min((sw as f32 * 0.9) as i32);
        let h = h.min((sh as f32 * 0.9) as i32);
        ui.set_limits(frame, [w, h], [w.max(r.w), h.max(r.h)]);
        ui.recompute();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(index: usize, output: bool, order: i32, wires: usize) -> PanelConnectionModel {
        PanelConnectionModel {
            index,
            label: String::new(),
            output,
            power: false,
            order,
            wires: (0..wires)
                .map(|k| PanelWireModel {
                    wire: (index * 10 + k) as ItemId,
                    color: Color::WHITE,
                    label: String::new(),
                    locked: false,
                    disabled: false,
                    hidden: false,
                    hidden_in_game: false,
                    can_drag: true,
                    can_take_off: false,
                })
                .collect(),
        }
    }

    /// `wiring.md` §13.1 step 3: a door panel at (760, 365) 400 × 350.
    #[test]
    fn door_panel_layout() {
        let m = ConnectionPanelModel {
            connections: vec![
                conn(0, false, 0, 0),
                conn(1, false, 1, 1),
                conn(2, true, 0, 0),
                conn(3, true, 1, 0),
                conn(4, true, 2, 0),
            ],
            ..Default::default()
        };
        let g = geometry(Rect::new(760, 365, 400, 350), 1.0, &m);
        let at = |i: usize| g.connectors.iter().find(|(k, _)| *k == i).map(|(_, c)| *c);
        assert_eq!(at(0), Some([840.0, 425.0]));
        assert_eq!(at(1), Some([840.0, 570.0]));
        assert_eq!(at(2), Some([1080.0, 425.0]));
        assert_eq!(at(3), Some([1080.0, 521.0]));
        assert_eq!(at(4), Some([1080.0, 617.0]));
        // One wire: starts at the first wire row of its side.
        assert_eq!(g.wire_starts[1], vec![[765.0, 395.0]]);
    }

    /// §13.1 step 1: the detector's one output and its wire start.
    #[test]
    fn detector_panel_layout() {
        let m = ConnectionPanelModel {
            connections: vec![conn(0, true, 0, 1)],
            ..Default::default()
        };
        let g = geometry(Rect::new(760, 365, 400, 350), 1.0, &m);
        assert_eq!(g.connectors[0].1, [1080.0, 425.0]);
        assert_eq!(g.wire_starts[0], vec![[1155.0, 395.0]]);
        assert_eq!(hanging_x(Rect::new(760, 365, 400, 350), 1, 0), 960.0);
        // The line ends 30 px short of the connector.
        let e = line_end([1155.0, 395.0], [1080.0, 425.0], 1.0);
        assert!((dist2(e, [1080.0, 425.0]).sqrt() - 30.0).abs() < 1e-3);
    }

    /// Display order sorts per side; hidden wires still take slots (§5.2).
    #[test]
    fn display_order_and_wire_intervals() {
        let m = ConnectionPanelModel {
            connections: vec![
                conn(0, false, 1, 1),
                conn(1, false, -1, 1),
                conn(2, true, 0, 2),
            ],
            ..Default::default()
        };
        let g = geometry(Rect::new(0, 0, 400, 350), 1.0, &m);
        assert_eq!(g.connectors[0].0, 1);
        // Wire interval int((350 − 20) / 4) = 82.
        assert_eq!(g.wire_starts[1], vec![[5.0, 30.0]]);
        assert_eq!(g.wire_starts[0], vec![[5.0, 112.0]]);
        assert_eq!(g.wire_starts[2], vec![[395.0, 30.0], [395.0, 112.0]]);
    }
}
