// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Circuit boxes between the simulation and the wire: what has changed in one, how a client's
//! follows, and what a player asks for.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Circuit boxes"), `docs/specs/circuit-box.md` §3.

use abyssal_sim::sim::wiring::circuit_box::net::{BoxItems, BoxRequest, BoxSelection};
use abyssal_sim::sim::wiring::circuit_box::{
    BoxComponent, BoxLabel, BoxWire, CircuitBox, End, IoKind, IoNode, clamp_position,
};
use abyssal_sim::{EntityId, Simulation};

use crate::circuit_box::{
    BoxNews, BoxWish, Everything, Label, LabelSize, LabelText, MadeWire, Moved, PinNames, PinNode,
    PlacedComponent, SelectNodes, SelectWires, Selection, WantedLabel, WantedWire, WireEnd,
};

/// The colour of new labels.
const LABEL_COLOR: [u8; 3] = [0, 0, 255];
/// The header of new labels: a text's name.
const LABEL_HEADER: &str = "label";

fn node_to_wire(kind: IoKind) -> PinNode {
    match kind {
        IoKind::Input => PinNode::Input,
        IoKind::Output => PinNode::Output,
    }
}

fn node_of(node: PinNode) -> IoKind {
    match node {
        PinNode::Input => IoKind::Input,
        PinNode::Output => IoKind::Output,
    }
}

fn end_to_wire(end: &End) -> WireEnd {
    match end {
        End::Pin(name) => WireEnd {
            name: name.clone(),
            component: None,
        },
        End::Component { id, name } => WireEnd {
            name: name.clone(),
            component: Some(*id),
        },
    }
}

fn end_of(end: &WireEnd) -> End {
    let name = end.name.clone();
    match end.component {
        None => End::Pin(name),
        Some(id) => End::Component { id, name },
    }
}

fn rgb(c: [u8; 4]) -> [u8; 3] {
    [c[0], c[1], c[2]]
}

fn placed(sim: &Simulation, c: &BoxComponent) -> PlacedComponent {
    PlacedComponent {
        item: c.item.0,
        resource: sim.wiring_prefab_number(&c.resource).unwrap_or(0),
        id: c.id,
        position: c.position,
    }
}

fn wanted_wire(sim: &Simulation, a: &End, b: &End, prefab: &str) -> WantedWire {
    WantedWire {
        // Matches original behaviour: nobody looks at it; the wire's prefab has the colour.
        color: [255; 3],
        start: end_to_wire(a),
        end: end_to_wire(b),
        prefab: sim.wiring_prefab_number(prefab).unwrap_or(0),
    }
}

fn made(sim: &Simulation, w: &BoxWire) -> MadeWire {
    MadeWire {
        wire: wanted_wire(sim, &w.from, &w.to, &w.prefab),
        id: w.id,
        item: w.backing.map(|b| b.0),
    }
}

fn size_of(l: &BoxLabel) -> LabelSize {
    LabelSize {
        id: l.id,
        position: l.position,
        size: l.size,
    }
}

fn text_of(l: &BoxLabel) -> LabelText {
    LabelText {
        id: l.id,
        color: rgb(l.color),
        header: l.header.clone(),
        body: l.body.clone(),
    }
}

fn label(l: &BoxLabel) -> Label {
    Label {
        size: size_of(l),
        text: text_of(l),
    }
}

fn names(kind: IoKind, node: &IoNode) -> PinNames {
    PinNames {
        node: node_to_wire(kind),
        names: node.overrides.clone(),
    }
}

/// All that is in a box.
#[must_use]
pub fn everything(sim: &Simulation, bx: &CircuitBox) -> BoxNews {
    BoxNews::Everything(Box::new(Everything {
        components: bx.components.iter().map(|c| placed(sim, c)).collect(),
        wires: bx.wires.iter().map(|w| made(sim, w)).collect(),
        labels: bx.labels.iter().map(label).collect(),
        names: vec![
            names(IoKind::Input, &bx.input_node),
            names(IoKind::Output, &bx.output_node),
        ],
        input: bx.input_node.position,
        output: bx.output_node.position,
    }))
}

/// Nodes that have moved equally far are told together.
#[derive(Default)]
struct Moves(Vec<Moved>);

impl Moves {
    fn by(&mut self, from: [f32; 2], to: [f32; 2]) -> Option<&mut Moved> {
        let amount = [to[0] - from[0], to[1] - from[1]];
        if amount == [0.0; 2] {
            return None;
        }
        let at = self.0.iter().position(|m| m.amount == amount);
        let at = at.unwrap_or_else(|| {
            self.0.push(Moved {
                amount,
                ..Moved::default()
            });
            self.0.len() - 1
        });
        self.0.get_mut(at)
    }
}

/// What has to be said to make `told` what is there `now`.
#[must_use]
pub fn changes(sim: &Simulation, told: &CircuitBox, now: &CircuitBox) -> Vec<BoxNews> {
    let mut news = Vec::new();
    let gone = |all: Vec<u16>, tell: fn(Vec<u16>) -> BoxNews| (!all.is_empty()).then(|| tell(all));

    let wires = { told.wires.iter() }
        .filter(|w| !now.wires.contains(w))
        .map(|w| w.id);
    news.extend(gone(wires.collect(), BoxNews::WiresRemoved));
    // A number can be given away again.
    let same = |a: &BoxComponent, b: &BoxComponent| (a.id, a.item) == (b.id, b.item);
    let components = { told.components.iter() }
        .filter(|c| !now.components.iter().any(|n| same(c, n)))
        .map(|c| c.id);
    news.extend(gone(components.collect(), BoxNews::ComponentsRemoved));

    let mut moves = Moves::default();
    for c in &now.components {
        match told.components.iter().find(|t| same(t, c)) {
            None => news.push(BoxNews::ComponentPlaced(placed(sim, c))),
            Some(t) => {
                if let Some(m) = moves.by(t.position, c.position) {
                    m.components.push(c.id);
                }
            }
        }
    }
    for kind in [IoKind::Input, IoKind::Output] {
        if let Some(m) = moves.by(told.io(kind).position, now.io(kind).position) {
            m.nodes.push(node_to_wire(kind));
        }
    }
    news.extend(moves.0.into_iter().map(BoxNews::Moved));

    let new_wires = now.wires.iter().filter(|w| !told.wires.contains(w));
    news.extend(new_wires.map(|w| BoxNews::WireMade(made(sim, w))));

    let labels = { told.labels.iter() }
        .filter(|l| !now.labels.iter().any(|n| n.id == l.id))
        .map(|l| l.id);
    news.extend(gone(labels.collect(), BoxNews::LabelsRemoved));
    for l in &now.labels {
        let Some(t) = told.labels.iter().find(|t| t.id == l.id) else {
            news.push(BoxNews::LabelAdded(label(l)));
            continue;
        };
        if size_of(t) != size_of(l) {
            news.push(BoxNews::LabelResized(size_of(l)));
        }
        if text_of(t) != text_of(l) {
            news.push(BoxNews::LabelEdited(text_of(l)));
        }
    }
    for kind in [IoKind::Input, IoKind::Output] {
        let (t, n) = (&told.io(kind).overrides, &now.io(kind).overrides);
        if t != n {
            // A name that is taken back is an empty one.
            let lost = t.iter().filter(|(pin, _)| !n.iter().any(|(p, _)| p == pin));
            let mut names = names(kind, now.io(kind));
            let blank = lost.map(|(pin, _)| (pin.clone(), String::new()));
            names.names.extend(blank);
            news.push(BoxNews::PinsRenamed(names));
        }
    }
    news
}

/// Who has selected what, with everything that is in the box.
#[must_use]
pub fn selection_news(bx: &CircuitBox, selected: &BoxSelection) -> BoxNews {
    fn who<T: PartialEq + Copy>(list: &[(T, EntityId)], what: T) -> Option<u16> {
        list.iter().find(|(i, _)| *i == what).map(|(_, by)| by.0)
    }
    let by = |list: &[(u16, EntityId)], id: u16| (id, who(list, id));
    let nodes = [IoKind::Input, IoKind::Output];
    BoxNews::Selection(Selection {
        components: { bx.components.iter() }
            .map(|c| by(&selected.components, c.id))
            .collect(),
        wires: { bx.wires.iter() }
            .map(|w| by(&selected.wires, w.id))
            .collect(),
        nodes: { nodes.into_iter() }
            .map(|k| (node_to_wire(k), who(&selected.nodes, k)))
            .collect(),
        labels: { bx.labels.iter() }
            .map(|l| by(&selected.labels, l.id))
            .collect(),
    })
}

fn selection_of(told: &Selection) -> BoxSelection {
    let ids = |list: &[(u16, Option<u16>)]| {
        let selected = list.iter().filter_map(|&(i, by)| Some((i, EntityId(by?))));
        selected.collect()
    };
    BoxSelection {
        components: ids(&told.components),
        wires: ids(&told.wires),
        nodes: { told.nodes.iter() }
            .filter_map(|&(n, by)| Some((node_of(n), EntityId(by?))))
            .collect(),
        labels: ids(&told.labels),
    }
}

fn component_of(sim: &Simulation, c: &PlacedComponent) -> BoxComponent {
    let resource = sim.wiring_prefab_of_number(c.resource);
    BoxComponent {
        id: c.id,
        item: EntityId(c.item),
        position: clamp_position(c.position),
        resource: resource.map(|(_, name)| name).unwrap_or_default(),
    }
}

fn wire_of(sim: &Simulation, w: &MadeWire) -> BoxWire {
    let prefab = sim.wiring_prefab_of_number(w.wire.prefab);
    BoxWire {
        id: w.id,
        from: end_of(&w.wire.start),
        to: end_of(&w.wire.end),
        backing: w.item.map(EntityId),
        prefab: prefab.map(|(_, name)| name).unwrap_or_default(),
    }
}

fn label_of(l: &Label) -> BoxLabel {
    let [r, g, b] = l.text.color;
    BoxLabel {
        id: l.size.id,
        color: [r, g, b, 255],
        position: l.size.position,
        size: l.size.size,
        header: l.text.header.clone(),
        body: l.text.body.clone(),
    }
}

fn rename(bx: &mut CircuitBox, told: &PinNames) {
    let node = bx.io_mut(node_of(told.node));
    for (pin, name) in &told.names {
        node.overrides.retain(|(p, _)| p != pin);
        if !name.trim().is_empty() {
            node.overrides.push((pin.clone(), name.clone()));
        }
    }
}

/// Makes the change in a copy of a box.
fn change(sim: &Simulation, bx: &mut CircuitBox, news: &BoxNews) {
    let touches = |w: &BoxWire, ids: &[u16]| {
        [&w.from, &w.to]
            .iter()
            .any(|end| matches!(end, End::Component { id, .. } if ids.contains(id)))
    };
    match news {
        // The server may say the same again.
        BoxNews::ComponentPlaced(c) => {
            bx.components.retain(|k| k.id != c.id);
            bx.components.push(component_of(sim, c));
        }
        BoxNews::Moved(m) => {
            let to = |p: [f32; 2]| clamp_position([p[0] + m.amount[0], p[1] + m.amount[1]]);
            let moved = { bx.components.iter_mut() }.filter(|c| m.components.contains(&c.id));
            moved.for_each(|c| c.position = to(c.position));
            for &node in &m.nodes {
                let node = bx.io_mut(node_of(node));
                node.position = to(node.position);
            }
            let moved = { bx.labels.iter_mut() }.filter(|l| m.labels.contains(&l.id));
            moved.for_each(|l| l.position = to(l.position));
        }
        BoxNews::WireMade(w) => {
            bx.wires.retain(|k| k.id != w.id);
            bx.wires.push(wire_of(sim, w));
        }
        BoxNews::WiresRemoved(ids) => bx.wires.retain(|w| !ids.contains(&w.id)),
        BoxNews::ComponentsRemoved(ids) => {
            bx.components.retain(|c| !ids.contains(&c.id));
            bx.wires.retain(|w| !touches(w, ids));
        }
        BoxNews::LabelEdited(t) => {
            if let Some(l) = bx.labels.iter_mut().find(|l| l.id == t.id) {
                let [r, g, b] = t.color;
                l.color = [r, g, b, l.color[3]];
                (l.header, l.body) = (t.header.clone(), t.body.clone());
            }
        }
        BoxNews::LabelAdded(l) => {
            bx.labels.retain(|k| k.id != l.size.id);
            bx.labels.push(label_of(l));
        }
        BoxNews::LabelsRemoved(ids) => bx.labels.retain(|l| !ids.contains(&l.id)),
        BoxNews::LabelResized(s) => {
            if let Some(l) = bx.labels.iter_mut().find(|l| l.id == s.id) {
                (l.position, l.size) = (s.position, s.size);
            }
        }
        BoxNews::PinsRenamed(names) => rename(bx, names),
        BoxNews::Everything(all) => {
            bx.components = { all.components.iter() }
                .map(|c| component_of(sim, c))
                .collect();
            bx.wires = all.wires.iter().map(|w| wire_of(sim, w)).collect();
            bx.labels = all.labels.iter().map(label_of).collect();
            (bx.input_node.position, bx.output_node.position) = (all.input, all.output);
            for names in &all.names {
                bx.io_mut(node_of(names.node)).overrides.clear();
                rename(bx, names);
            }
        }
        BoxNews::Selection(_) => {}
    }
}

/// The server says something of a circuit box.
pub fn apply_box_news(sim: &mut Simulation, item: EntityId, news: &BoxNews) {
    if let BoxNews::Selection(told) = news {
        sim.net_set_box_selection(item, selection_of(told));
        return;
    }
    let Some(mut bx) = sim.circuit_box(item).cloned() else {
        tracing::debug!("item {} is no circuit box", item.0);
        return;
    };
    change(sim, &mut bx, news);
    sim.net_put_circuit_box(item, bx);
}

/// What the player asks for, as messages: a selection takes two.
#[must_use]
pub fn wishes(sim: &Simulation, who: EntityId, request: &BoxRequest) -> Vec<BoxWish> {
    let nodes = |list: &[IoKind]| list.iter().copied().map(node_to_wire).collect();
    let one = match request {
        BoxRequest::AddComponent { prefab, position } => {
            let Some(number) = sim.wiring_prefab_number_of(*prefab) else {
                return Vec::new();
            };
            BoxWish::PlaceComponent(number, *position)
        }
        BoxRequest::RemoveComponents(ids) => BoxWish::RemoveComponents(ids.clone()),
        BoxRequest::Move {
            components,
            nodes: moved,
            labels,
            amount,
        } => BoxWish::Move(Moved {
            components: components.clone(),
            nodes: nodes(moved),
            labels: labels.clone(),
            amount: *amount,
        }),
        BoxRequest::AddWire { a, b, prefab } => BoxWish::MakeWire(wanted_wire(sim, a, b, prefab)),
        BoxRequest::RemoveWires(ids) => BoxWish::RemoveWires(ids.clone()),
        BoxRequest::AddLabel { position, color } => BoxWish::AddLabel(WantedLabel {
            position: *position,
            color: rgb(*color),
            header: LABEL_HEADER.to_owned(),
            body: String::new(),
        }),
        BoxRequest::EditLabel {
            label,
            color,
            header,
            body,
        } => BoxWish::EditLabel(LabelText {
            id: *label,
            color: *color,
            header: header.clone(),
            body: body.clone(),
        }),
        BoxRequest::ResizeLabel {
            label,
            position,
            size,
        } => BoxWish::ResizeLabel(LabelSize {
            id: *label,
            position: *position,
            size: *size,
        }),
        BoxRequest::RemoveLabels(ids) => BoxWish::RemoveLabels(ids.clone()),
        BoxRequest::RenamePins { node, names } => BoxWish::RenamePins(PinNames {
            node: node_to_wire(*node),
            names: names.clone(),
        }),
        BoxRequest::Select(items) => {
            return vec![
                BoxWish::SelectNodes(SelectNodes {
                    components: items.components.clone(),
                    nodes: nodes(&items.nodes),
                    labels: items.labels.clone(),
                    overwrite: true,
                    character: who.0,
                }),
                BoxWish::SelectWires(SelectWires {
                    wires: items.wires.clone(),
                    overwrite: true,
                    character: who.0,
                }),
            ];
        }
    };
    vec![one]
}

/// What `who` has selected of a box.
fn selected_by(selection: &BoxSelection, who: EntityId) -> BoxItems {
    fn of<T: Copy>(list: &[(T, EntityId)], who: EntityId) -> Vec<T> {
        let own = list.iter().filter(|(_, by)| *by == who);
        own.map(|(i, _)| *i).collect()
    }
    BoxItems {
        components: of(&selection.components, who),
        nodes: of(&selection.nodes, who),
        labels: of(&selection.labels, who),
        wires: of(&selection.wires, who),
    }
}

/// The request a client's message stands for. The original's server looks at who has sent it, not at
/// the character it names.
fn request_of(
    sim: &Simulation,
    who: EntityId,
    item: EntityId,
    wish: &BoxWish,
) -> Option<BoxRequest> {
    let nodes = |list: &[PinNode]| list.iter().copied().map(node_of).collect();
    let selected = || selected_by(&sim.circuit_box_selection(item), who);
    fn joined<T: Clone>(old: Vec<T>, new: &[T], overwrite: bool) -> Vec<T> {
        let mut all = if overwrite { Vec::new() } else { old };
        all.extend_from_slice(new);
        all
    }
    Some(match wish {
        BoxWish::PlaceComponent(number, position) => BoxRequest::AddComponent {
            prefab: sim.wiring_prefab_of_number(*number)?.0,
            position: *position,
        },
        BoxWish::Move(m) => BoxRequest::Move {
            components: m.components.clone(),
            nodes: nodes(&m.nodes),
            labels: m.labels.clone(),
            amount: m.amount,
        },
        BoxWish::MakeWire(w) => BoxRequest::AddWire {
            a: end_of(&w.start),
            b: end_of(&w.end),
            prefab: sim.wiring_prefab_of_number(w.prefab)?.1,
        },
        BoxWish::RemoveWires(ids) => BoxRequest::RemoveWires(ids.clone()),
        BoxWish::RemoveComponents(ids) => BoxRequest::RemoveComponents(ids.clone()),
        BoxWish::EditLabel(t) => BoxRequest::EditLabel {
            label: t.id,
            color: t.color,
            header: t.header.clone(),
            body: t.body.clone(),
        },
        BoxWish::AddLabel(l) => {
            let [r, g, b] = l.color;
            BoxRequest::AddLabel {
                position: l.position,
                color: [r, g, b, 255],
            }
        }
        BoxWish::RemoveLabels(ids) => BoxRequest::RemoveLabels(ids.clone()),
        BoxWish::ResizeLabel(s) => BoxRequest::ResizeLabel {
            label: s.id,
            position: s.position,
            size: s.size,
        },
        BoxWish::RenamePins(p) => BoxRequest::RenamePins {
            node: node_of(p.node),
            names: p.names.clone(),
        },
        BoxWish::SelectNodes(s) => {
            let old = selected();
            let chosen: Vec<IoKind> = nodes(&s.nodes);
            BoxRequest::Select(BoxItems {
                components: joined(old.components, &s.components, s.overwrite),
                nodes: joined(old.nodes, &chosen, s.overwrite),
                labels: joined(old.labels, &s.labels, s.overwrite),
                wires: old.wires,
            })
        }
        BoxWish::SelectWires(s) => {
            let old = selected();
            BoxRequest::Select(BoxItems {
                wires: joined(old.wires, &s.wires, s.overwrite),
                ..old
            })
        }
    })
}

/// Does what a player who is at the box asks for. `equipped`: they have the tools it takes, which
/// moving and selecting do without.
pub fn serve_box_wish(
    sim: &mut Simulation,
    who: EntityId,
    item: EntityId,
    wish: &BoxWish,
    equipped: bool,
) {
    let free = matches!(
        wish,
        BoxWish::Move(_) | BoxWish::SelectNodes(_) | BoxWish::SelectWires(_)
    );
    if !free && !equipped {
        tracing::debug!("character {} lacks the tools for item {}", who.0, item.0);
        return;
    }
    let Some(request) = request_of(sim, who, item, wish) else {
        tracing::debug!("character {} wants something unknown in {}", who.0, item.0);
        return;
    };
    if let Err(why) = sim.net_change_circuit_box(who, item, &request) {
        tracing::debug!("circuit box {}: {why}", item.0);
        return;
    }
    // The name and colour a new label comes with are the original's own.
    if let BoxWish::AddLabel(l) = wish
        && (l.header != LABEL_HEADER || !l.body.is_empty() || l.color != LABEL_COLOR)
        && let Some(new) = sim.circuit_box(item).and_then(|b| b.labels.last())
    {
        let id = new.id;
        if let Err(why) = sim.circuit_box_edit_label(item, id, l.color, &l.header, &l.body) {
            tracing::debug!("circuit box {}: {why}", item.0);
        }
    }
}
