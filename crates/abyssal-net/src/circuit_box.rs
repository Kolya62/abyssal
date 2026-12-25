// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a circuit box says, both ways: a number for the operation, then its struct.
//!
//! Rules: `docs/specs/net-entity-events.md` §9.4.

use crate::codec::Codec;
use crate::error::{NetError, NetResult};
use crate::item_events::rest;
use crate::netstruct::{NetEnum, NetRead, NetSerialize, NetWrite, from_bytes, to_bytes};

/// The most elements of a list.
const MAX_LIST: i32 = u16::MAX as i32;

/// The numbers of the operations.
mod op {
    pub const ADD_COMPONENT: u8 = 2;
    pub const MOVE: u8 = 3;
    pub const ADD_WIRE: u8 = 4;
    pub const REMOVE_WIRES: u8 = 5;
    pub const SELECT_NODES: u8 = 6;
    pub const SELECT_WIRES: u8 = 7;
    pub const SELECTION: u8 = 8;
    pub const REMOVE_COMPONENTS: u8 = 9;
    pub const EDIT_LABEL: u8 = 10;
    pub const ADD_LABEL: u8 = 11;
    pub const REMOVE_LABELS: u8 = 12;
    pub const RESIZE_LABEL: u8 = 13;
    pub const RENAME_PINS: u8 = 14;
    pub const EVERYTHING: u8 = 15;
}

/// The input or the output node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinNode {
    /// The node with the box's inputs.
    Input,
    /// The node with its outputs.
    Output,
}

impl NetEnum for PinNode {
    const MIN: i32 = 0;
    const MAX: i32 = 1;
    fn to_i32(self) -> i32 {
        i32::from(self == Self::Output)
    }
    fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Input),
            1 => Some(Self::Output),
            _ => None,
        }
    }
}

fn write_list<T>(w: &mut NetWrite, list: &[T], write: impl Fn(&mut NetWrite, &T)) {
    let list = &list[..list.len().min(usize::from(u16::MAX))];
    w.write_array_len(list.len(), MAX_LIST);
    for v in list {
        write(w, v);
    }
}

fn read_list<T>(r: &mut NetRead, read: impl Fn(&mut NetRead) -> NetResult<T>) -> NetResult<Vec<T>> {
    let count = r.read_array_len(MAX_LIST)?;
    // Not reserved: a hostile count fails at the end of the message.
    let mut list = Vec::new();
    for _ in 0..count {
        list.push(read(r)?);
    }
    Ok(list)
}

fn write_ids(w: &mut NetWrite, ids: &[u16]) {
    write_list(w, ids, |w, &i| w.write_u16(i));
}

fn read_ids(r: &mut NetRead) -> NetResult<Vec<u16>> {
    read_list(r, |r| r.read_u16())
}

fn write_nodes(w: &mut NetWrite, nodes: &[PinNode]) {
    write_list(w, nodes, |w, &n| w.write_enum(n));
}

fn read_nodes(r: &mut NetRead) -> NetResult<Vec<PinNode>> {
    read_list(r, |r| r.read_enum())
}

fn write_place(w: &mut NetWrite, at: [f32; 2]) {
    w.write_f32(at[0]);
    w.write_f32(at[1]);
}

fn read_place(r: &mut NetRead) -> NetResult<[f32; 2]> {
    let at = [r.read_f32()?, r.read_f32()?];
    if at.iter().all(|v| v.is_finite()) {
        Ok(at)
    } else {
        Err(NetError::Malformed("a place that is no number".to_owned()))
    }
}

fn write_color(w: &mut NetWrite, [r, g, b]: [u8; 3]) {
    w.write_color_rgb(r, g, b);
}

fn read_color(r: &mut NetRead) -> NetResult<[u8; 3]> {
    let [red, green, blue, _] = r.read_color_rgb()?;
    Ok([red, green, blue])
}

/// Lists of ids are structs of one field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Ids(Vec<u16>);

impl NetSerialize for Ids {
    fn net_write(&self, w: &mut NetWrite) {
        write_ids(w, &self.0);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        read_ids(r).map(Self)
    }
}

/// One end of a wire.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WireEnd {
    /// The name of the connection.
    pub name: String,
    /// The component; `None`: a pin of the box.
    pub component: Option<u16>,
}

impl NetSerialize for WireEnd {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.name);
        w.write_option(self.component, |w, c| w.write_u16(c));
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            name: r.read_string()?,
            component: r.read_option(|r| r.read_u16())?,
        })
    }
}

/// A component that has been placed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlacedComponent {
    /// Its item.
    pub item: u16,
    /// The number of the prefab that was used up for it.
    pub resource: u32,
    /// Its number in the box.
    pub id: u16,
    /// Where it is.
    pub position: [f32; 2],
}

impl NetSerialize for PlacedComponent {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_u16(self.item);
        w.write_u32(self.resource);
        w.write_u16(self.id);
        write_place(w, self.position);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            item: r.read_u16()?,
            resource: r.read_u32()?,
            id: r.read_u16()?,
            position: read_place(r)?,
        })
    }
}

/// Nodes that are moved.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Moved {
    /// The components.
    pub components: Vec<u16>,
    /// The input and output nodes.
    pub nodes: Vec<PinNode>,
    /// The labels.
    pub labels: Vec<u16>,
    /// How far.
    pub amount: [f32; 2],
}

impl NetSerialize for Moved {
    fn net_write(&self, w: &mut NetWrite) {
        write_ids(w, &self.components);
        write_nodes(w, &self.nodes);
        write_ids(w, &self.labels);
        write_place(w, self.amount);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            components: read_ids(r)?,
            nodes: read_nodes(r)?,
            labels: read_ids(r)?,
            amount: read_place(r)?,
        })
    }
}

/// A wire somebody wants.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WantedWire {
    /// Its colour.
    pub color: [u8; 3],
    /// One end; in what a server says the source.
    pub start: WireEnd,
    /// The other end.
    pub end: WireEnd,
    /// The number of the wire's prefab.
    pub prefab: u32,
}

impl NetSerialize for WantedWire {
    fn net_write(&self, w: &mut NetWrite) {
        write_color(w, self.color);
        self.start.net_write(w);
        self.end.net_write(w);
        w.write_u32(self.prefab);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            color: read_color(r)?,
            start: WireEnd::net_read(r)?,
            end: WireEnd::net_read(r)?,
            prefab: r.read_u32()?,
        })
    }
}

/// A wire that has been made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MadeWire {
    /// What it is.
    pub wire: WantedWire,
    /// Its number in the box.
    pub id: u16,
    /// Its item, if it connects two components.
    pub item: Option<u16>,
}

impl NetSerialize for MadeWire {
    fn net_write(&self, w: &mut NetWrite) {
        self.wire.net_write(w);
        w.write_u16(self.id);
        w.write_option(self.item, |w, i| w.write_u16(i));
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            wire: WantedWire::net_read(r)?,
            id: r.read_u16()?,
            item: r.read_option(|r| r.read_u16())?,
        })
    }
}

/// What is written on a label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelText {
    /// Its number in the box.
    pub id: u16,
    /// Its colour.
    pub color: [u8; 3],
    /// Its header.
    pub header: String,
    /// Its text.
    pub body: String,
}

impl NetSerialize for LabelText {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_u16(self.id);
        write_color(w, self.color);
        w.write_string(&self.header);
        w.write_string(&self.body);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            id: r.read_u16()?,
            color: read_color(r)?,
            header: r.read_string()?,
            body: r.read_string()?,
        })
    }
}

/// The place and size of a label.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LabelSize {
    /// Its number in the box.
    pub id: u16,
    /// Its centre.
    pub position: [f32; 2],
    /// Its size.
    pub size: [f32; 2],
}

impl NetSerialize for LabelSize {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_u16(self.id);
        write_place(w, self.position);
        write_place(w, self.size);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            id: r.read_u16()?,
            position: read_place(r)?,
            size: read_place(r)?,
        })
    }
}

/// A label.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Label {
    /// Where it is.
    pub size: LabelSize,
    /// What is on it; its number is that of `size`.
    pub text: LabelText,
}

impl NetSerialize for Label {
    fn net_write(&self, w: &mut NetWrite) {
        self.size.net_write(w);
        write_color(w, self.text.color);
        w.write_string(&self.text.header);
        w.write_string(&self.text.body);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let size = LabelSize::net_read(r)?;
        let text = LabelText {
            id: size.id,
            color: read_color(r)?,
            header: r.read_string()?,
            body: r.read_string()?,
        };
        Ok(Self { size, text })
    }
}

/// A label somebody wants.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WantedLabel {
    /// Where.
    pub position: [f32; 2],
    /// Its colour.
    pub color: [u8; 3],
    /// Its header.
    pub header: String,
    /// Its text.
    pub body: String,
}

impl NetSerialize for WantedLabel {
    fn net_write(&self, w: &mut NetWrite) {
        write_place(w, self.position);
        write_color(w, self.color);
        w.write_string(&self.header);
        w.write_string(&self.body);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            position: read_place(r)?,
            color: read_color(r)?,
            header: r.read_string()?,
            body: r.read_string()?,
        })
    }
}

/// The names given to pins of a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinNames {
    /// Which node.
    pub node: PinNode,
    /// The connections and their names.
    pub names: Vec<(String, String)>,
}

impl NetSerialize for PinNames {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_enum(self.node);
        write_list(w, &self.names, |w, (pin, name)| {
            w.write_string(pin);
            w.write_string(name);
        });
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            node: r.read_enum()?,
            names: read_list(r, |r| Ok((r.read_string()?, r.read_string()?)))?,
        })
    }
}

/// What somebody selects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectNodes {
    /// The components.
    pub components: Vec<u16>,
    /// The input and output nodes.
    pub nodes: Vec<PinNode>,
    /// The labels.
    pub labels: Vec<u16>,
    /// Instead of the nodes they had selected.
    pub overwrite: bool,
    /// Who.
    pub character: u16,
}

impl NetSerialize for SelectNodes {
    fn net_write(&self, w: &mut NetWrite) {
        write_ids(w, &self.components);
        write_nodes(w, &self.nodes);
        write_ids(w, &self.labels);
        w.write_bool(self.overwrite);
        w.write_u16(self.character);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            components: read_ids(r)?,
            nodes: read_nodes(r)?,
            labels: read_ids(r)?,
            overwrite: r.read_bool()?,
            character: r.read_u16()?,
        })
    }
}

/// Which wires somebody selects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectWires {
    /// The wires.
    pub wires: Vec<u16>,
    /// Instead of the wires they had selected.
    pub overwrite: bool,
    /// Who.
    pub character: u16,
}

impl NetSerialize for SelectWires {
    fn net_write(&self, w: &mut NetWrite) {
        write_ids(w, &self.wires);
        w.write_bool(self.overwrite);
        w.write_u16(self.character);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            wires: read_ids(r)?,
            overwrite: r.read_bool()?,
            character: r.read_u16()?,
        })
    }
}

type Selected<T> = Vec<(T, Option<u16>)>;

fn write_selected<T: Copy>(w: &mut NetWrite, list: &Selected<T>, write: impl Fn(&mut NetWrite, T)) {
    write_list(w, list, |w, &(what, who)| {
        write(w, what);
        w.write_option(who, |w, c| w.write_u16(c));
    });
}

fn read_selected<T>(
    r: &mut NetRead,
    read: impl Fn(&mut NetRead) -> NetResult<T>,
) -> NetResult<Selected<T>> {
    read_list(r, |r| Ok((read(r)?, r.read_option(|r| r.read_u16())?)))
}

/// Everything in a box, and who has selected it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// The components.
    pub components: Selected<u16>,
    /// The wires.
    pub wires: Selected<u16>,
    /// The input and output nodes.
    pub nodes: Selected<PinNode>,
    /// The labels.
    pub labels: Selected<u16>,
}

impl NetSerialize for Selection {
    fn net_write(&self, w: &mut NetWrite) {
        write_selected(w, &self.components, NetWrite::write_u16);
        write_selected(w, &self.wires, NetWrite::write_u16);
        write_selected(w, &self.nodes, |w, n| w.write_enum(n));
        write_selected(w, &self.labels, NetWrite::write_u16);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            components: read_selected(r, |r| r.read_u16())?,
            wires: read_selected(r, |r| r.read_u16())?,
            nodes: read_selected(r, |r| r.read_enum())?,
            labels: read_selected(r, |r| r.read_u16())?,
        })
    }
}

/// All that is in a box.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Everything {
    /// The components.
    pub components: Vec<PlacedComponent>,
    /// The wires.
    pub wires: Vec<MadeWire>,
    /// The labels.
    pub labels: Vec<Label>,
    /// The names of the pins.
    pub names: Vec<PinNames>,
    /// Where the input node is.
    pub input: [f32; 2],
    /// Where the output node is.
    pub output: [f32; 2],
}

impl NetSerialize for Everything {
    fn net_write(&self, w: &mut NetWrite) {
        write_list(w, &self.components, |w, c| c.net_write(w));
        write_list(w, &self.wires, |w, c| c.net_write(w));
        write_list(w, &self.labels, |w, l| l.net_write(w));
        write_list(w, &self.names, |w, n| n.net_write(w));
        write_place(w, self.input);
        write_place(w, self.output);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            components: read_list(r, PlacedComponent::net_read)?,
            wires: read_list(r, MadeWire::net_read)?,
            labels: read_list(r, Label::net_read)?,
            names: read_list(r, PinNames::net_read)?,
            input: read_place(r)?,
            output: read_place(r)?,
        })
    }
}

/// What a server says of a circuit box.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxNews {
    /// A component has been placed.
    ComponentPlaced(PlacedComponent),
    /// Nodes have been moved.
    Moved(Moved),
    /// A wire has been made.
    WireMade(MadeWire),
    /// Wires are gone.
    WiresRemoved(Vec<u16>),
    /// Who has selected what.
    Selection(Selection),
    /// Components are gone.
    ComponentsRemoved(Vec<u16>),
    /// A label has been written on.
    LabelEdited(LabelText),
    /// There is a new label.
    LabelAdded(Label),
    /// Labels are gone.
    LabelsRemoved(Vec<u16>),
    /// A label has another size.
    LabelResized(LabelSize),
    /// Pins have other names.
    PinsRenamed(PinNames),
    /// All that is in the box.
    Everything(Box<Everything>),
}

/// What a client asks of a circuit box.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxWish {
    /// Place a component: the number of its prefab and where.
    PlaceComponent(u32, [f32; 2]),
    /// Move nodes.
    Move(Moved),
    /// Make a wire.
    MakeWire(WantedWire),
    /// Remove wires.
    RemoveWires(Vec<u16>),
    /// Select nodes.
    SelectNodes(SelectNodes),
    /// Select wires.
    SelectWires(SelectWires),
    /// Remove components.
    RemoveComponents(Vec<u16>),
    /// Write on a label.
    EditLabel(LabelText),
    /// Add a label.
    AddLabel(WantedLabel),
    /// Remove labels.
    RemoveLabels(Vec<u16>),
    /// Resize a label.
    ResizeLabel(LabelSize),
    /// Rename pins.
    RenamePins(PinNames),
}

struct PrefabAt(u32, [f32; 2]);

impl NetSerialize for PrefabAt {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_u32(self.0);
        write_place(w, self.1);
    }
    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self(r.read_u32()?, read_place(r)?))
    }
}

fn unknown(number: u8) -> NetError {
    NetError::Malformed(format!("no circuit box operation {number} here"))
}

fn ids(list: &[u16]) -> Vec<u8> {
    to_bytes(&Ids(list.to_vec()))
}

fn ids_of(data: &[u8]) -> NetResult<Vec<u16>> {
    from_bytes::<Ids>(data).map(|i| i.0)
}

impl BoxNews {
    fn parts(&self) -> (u8, Vec<u8>) {
        match self {
            Self::ComponentPlaced(v) => (op::ADD_COMPONENT, to_bytes(v)),
            Self::Moved(v) => (op::MOVE, to_bytes(v)),
            Self::WireMade(v) => (op::ADD_WIRE, to_bytes(v)),
            Self::WiresRemoved(v) => (op::REMOVE_WIRES, ids(v)),
            Self::Selection(v) => (op::SELECTION, to_bytes(v)),
            Self::ComponentsRemoved(v) => (op::REMOVE_COMPONENTS, ids(v)),
            Self::LabelEdited(v) => (op::EDIT_LABEL, to_bytes(v)),
            Self::LabelAdded(v) => (op::ADD_LABEL, to_bytes(v)),
            Self::LabelsRemoved(v) => (op::REMOVE_LABELS, ids(v)),
            Self::LabelResized(v) => (op::RESIZE_LABEL, to_bytes(v)),
            Self::PinsRenamed(v) => (op::RENAME_PINS, to_bytes(v)),
            Self::Everything(v) => (op::EVERYTHING, to_bytes(&**v)),
        }
    }

    fn of_parts(number: u8, data: &[u8]) -> NetResult<Self> {
        Ok(match number {
            op::ADD_COMPONENT => Self::ComponentPlaced(from_bytes(data)?),
            op::MOVE => Self::Moved(from_bytes(data)?),
            op::ADD_WIRE => Self::WireMade(from_bytes(data)?),
            op::REMOVE_WIRES => Self::WiresRemoved(ids_of(data)?),
            op::SELECTION => Self::Selection(from_bytes(data)?),
            op::REMOVE_COMPONENTS => Self::ComponentsRemoved(ids_of(data)?),
            op::EDIT_LABEL => Self::LabelEdited(from_bytes(data)?),
            op::ADD_LABEL => Self::LabelAdded(from_bytes(data)?),
            op::REMOVE_LABELS => Self::LabelsRemoved(ids_of(data)?),
            op::RESIZE_LABEL => Self::LabelResized(from_bytes(data)?),
            op::RENAME_PINS => Self::PinsRenamed(from_bytes(data)?),
            op::EVERYTHING => Self::Everything(Box::new(from_bytes(data)?)),
            n => return Err(unknown(n)),
        })
    }

    pub(crate) fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        code_parts(self, Self::parts, Self::of_parts, c)
    }
}

impl BoxWish {
    fn parts(&self) -> (u8, Vec<u8>) {
        match self {
            Self::PlaceComponent(prefab, at) => {
                (op::ADD_COMPONENT, to_bytes(&PrefabAt(*prefab, *at)))
            }
            Self::Move(v) => (op::MOVE, to_bytes(v)),
            Self::MakeWire(v) => (op::ADD_WIRE, to_bytes(v)),
            Self::RemoveWires(v) => (op::REMOVE_WIRES, ids(v)),
            Self::SelectNodes(v) => (op::SELECT_NODES, to_bytes(v)),
            Self::SelectWires(v) => (op::SELECT_WIRES, to_bytes(v)),
            Self::RemoveComponents(v) => (op::REMOVE_COMPONENTS, ids(v)),
            Self::EditLabel(v) => (op::EDIT_LABEL, to_bytes(v)),
            Self::AddLabel(v) => (op::ADD_LABEL, to_bytes(v)),
            Self::RemoveLabels(v) => (op::REMOVE_LABELS, ids(v)),
            Self::ResizeLabel(v) => (op::RESIZE_LABEL, to_bytes(v)),
            Self::RenamePins(v) => (op::RENAME_PINS, to_bytes(v)),
        }
    }

    fn of_parts(number: u8, data: &[u8]) -> NetResult<Self> {
        Ok(match number {
            op::ADD_COMPONENT => {
                let PrefabAt(prefab, at) = from_bytes(data)?;
                Self::PlaceComponent(prefab, at)
            }
            op::MOVE => Self::Move(from_bytes(data)?),
            op::ADD_WIRE => Self::MakeWire(from_bytes(data)?),
            op::REMOVE_WIRES => Self::RemoveWires(ids_of(data)?),
            op::SELECT_NODES => Self::SelectNodes(from_bytes(data)?),
            op::SELECT_WIRES => Self::SelectWires(from_bytes(data)?),
            op::REMOVE_COMPONENTS => Self::RemoveComponents(ids_of(data)?),
            op::EDIT_LABEL => Self::EditLabel(from_bytes(data)?),
            op::ADD_LABEL => Self::AddLabel(from_bytes(data)?),
            op::REMOVE_LABELS => Self::RemoveLabels(ids_of(data)?),
            op::RESIZE_LABEL => Self::ResizeLabel(from_bytes(data)?),
            op::RENAME_PINS => Self::RenamePins(from_bytes(data)?),
            n => return Err(unknown(n)),
        })
    }

    pub(crate) fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        code_parts(self, Self::parts, Self::of_parts, c)
    }
}

fn code_parts<T, C: Codec>(
    value: &mut T,
    parts: impl Fn(&T) -> (u8, Vec<u8>),
    of_parts: impl Fn(u8, &[u8]) -> NetResult<T>,
    c: &mut C,
) -> NetResult<()> {
    let (mut number, mut data) = if C::READING {
        (0, Vec::new())
    } else {
        parts(value)
    };
    c.u8(&mut number)?;
    rest(&mut data, c)?;
    if C::READING {
        *value = of_parts(number, &data)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
