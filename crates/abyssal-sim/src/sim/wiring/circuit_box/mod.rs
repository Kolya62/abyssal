// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Circuit boxes: pins bridging the box's connection panel to signal
//! components stored inside it, internal and external wires, labels, the
//! editing rules, signal delivery through the box, loading and saving.
//! Rules: `docs/specs/circuit-box.md` (signal side: `signals.md` §10).
//!
//! The components inside are ordinary items (they update in the item list
//! like any other); internal wires are ordinary wire items. Only external
//! wires (those touching a pin) exist solely here: they become
//! [`BoxLinks`], rebuilt from every box's wire list whenever one changes.

mod edit;
mod load;
pub mod net;
mod signals;
mod spawn;
mod view;

use abyssal_core::collections::HashMap;

use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Resource, World};

pub use edit::CircuitBoxError;
pub use view::{
    BoxComponentView, BoxConnectorView, BoxLabelView, BoxPinView, BoxWireView, CircuitBoxView,
};

pub(crate) use load::{build, load_saved};
pub(crate) use signals::{deliver_into_box, walk_links};
pub(crate) use spawn::register_created;

use crate::EntityId;
use crate::sim::power::{ConnId, PowerNet};
use crate::sim::{EntityIndex, EntityOrder, GameId};

/// Matches original behaviour: circuit box constants (`circuit-box.md` §12).
pub mod limits {
    /// Input node start position.
    pub const INPUT_NODE: [f32; 2] = [-512.0, 0.0];
    /// Output node start position.
    pub const OUTPUT_NODE: [f32; 2] = [512.0, 0.0];
    /// Positions are clamped to ±this.
    pub const HALF_AREA: f32 = 4096.0;
    /// Default label size.
    pub const LABEL_SIZE: [f32; 2] = [256.0, 256.0];
    /// Minimum label size.
    pub const LABEL_MIN: [f32; 2] = [128.0, 8.0];
    /// Label header and body length.
    pub const LABEL_TEXT: usize = 255;
    /// Pin label override length.
    pub const OVERRIDE_TEXT: usize = 32;
    /// Ids are searched up to this value.
    pub const ID_SEARCH_MAX: u16 = 65533;
    /// "No id".
    pub const NO_ID: u16 = 65535;
    /// Default wire prefab.
    pub const DEFAULT_WIRE: &str = "redwire";
    /// The generic resource.
    pub const FPGA: &str = "fpgacircuit";
}

/// One end of a box wire (`circuit-box.md` §2.4).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum End {
    /// A pin, by its connection name.
    Pin(String),
    /// A component's connection.
    Component {
        /// Component id.
        id: u16,
        /// Connection name.
        name: String,
    },
}

/// The input or the output node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IoKind {
    /// The input node (box input pins).
    Input,
    /// The output node (box output pins).
    Output,
}

/// An input/output node (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct IoNode {
    /// Position (box plane, y up).
    pub position: [f32; 2],
    /// Pin label overrides: (connection name, text), in insertion order.
    pub overrides: Vec<(String, String)>,
}

/// A component node (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct BoxComponent {
    /// Box-internal id.
    pub id: u16,
    /// The backing item.
    pub item: EntityId,
    /// Position.
    pub position: [f32; 2],
    /// Identifier of the prefab consumed to place it.
    pub resource: String,
}

/// A box wire (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct BoxWire {
    /// Box-internal id.
    pub id: u16,
    /// Source side.
    pub from: End,
    /// Sink side.
    pub to: End,
    /// The backing wire item (internal wires only).
    pub backing: Option<EntityId>,
    /// Wire prefab identifier.
    pub prefab: String,
}

/// A text label (§2.5).
#[derive(Debug, Clone, PartialEq)]
pub struct BoxLabel {
    /// Box-internal id.
    pub id: u16,
    /// Background colour.
    pub color: [u8; 4],
    /// Centre.
    pub position: [f32; 2],
    /// Size.
    pub size: [f32; 2],
    /// Header (may be a text tag).
    pub header: String,
    /// Body (may be a text tag).
    pub body: String,
}

/// A circuit box (`circuit-box.md` §2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct CircuitBox {
    /// Index of the `CircuitBox` component.
    pub component: usize,
    /// `Locked`.
    pub locked: bool,
    /// Temporarily locked (lock all default wires; not saved).
    pub temp_locked: bool,
    /// Input pins: connection indices (panel order) in display order.
    pub inputs: Vec<usize>,
    /// Output pins likewise.
    pub outputs: Vec<usize>,
    /// The input node.
    pub input_node: IoNode,
    /// The output node.
    pub output_node: IoNode,
    /// Component nodes.
    pub components: Vec<BoxComponent>,
    /// Wires.
    pub wires: Vec<BoxWire>,
    /// Labels.
    pub labels: Vec<BoxLabel>,
    /// The component container (index among the item's containers).
    pub component_container: usize,
    /// The wire container.
    pub wire_container: usize,
}

impl CircuitBox {
    /// Locked or temporarily locked (§3).
    pub fn is_locked(&self) -> bool {
        self.locked || self.temp_locked
    }

    /// The component with id `id`.
    pub fn component_by_id(&self, id: u16) -> Option<&BoxComponent> {
        self.components.iter().find(|c| c.id == id)
    }

    /// The node of a kind.
    pub fn io(&self, kind: IoKind) -> &IoNode {
        match kind {
            IoKind::Input => &self.input_node,
            IoKind::Output => &self.output_node,
        }
    }

    /// The node of a kind, mutable.
    pub fn io_mut(&mut self, kind: IoKind) -> &mut IoNode {
        match kind {
            IoKind::Input => &mut self.input_node,
            IoKind::Output => &mut self.output_node,
        }
    }
}

/// The smallest free id in a space (§2.6), `None` when exhausted.
pub fn free_id(used: impl Iterator<Item = u16>) -> Option<u16> {
    let mut taken: Vec<u16> = used.collect();
    taken.sort_unstable();
    taken.dedup();
    let mut candidate = 0u16;
    for t in taken {
        if t == candidate {
            if candidate == limits::ID_SEARCH_MAX {
                return None;
            }
            candidate += 1;
        } else if t > candidate {
            break;
        }
    }
    (candidate <= limits::ID_SEARCH_MAX).then_some(candidate)
}

/// Clamps a position to the playable area (§2.3).
pub fn clamp_position(p: [f32; 2]) -> [f32; 2] {
    let h = limits::HALF_AREA;
    [p[0].clamp(-h, h), p[1].clamp(-h, h)]
}

/// A box link of a connection (`signals.md` §10, `circuit-box.md` §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoxLink {
    /// The box item sends through its outer (output pin) connection.
    Send {
        /// The box (index in the power net).
        item: usize,
        /// The outer connection.
        outer: ConnId,
    },
    /// An input pin: re-deliver to everything it feeds.
    Pin {
        /// The box's outer input connection.
        input: ConnId,
    },
}

/// What an input pin feeds (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Feed {
    /// An output pin: the box sends through its outer connection.
    Send {
        /// The box (index in the power net).
        item: usize,
        /// The outer connection.
        outer: ConnId,
    },
    /// A component connection: direct delivery.
    Deliver {
        /// The component item (index in the power net).
        item: usize,
        /// Its connection.
        conn: ConnId,
    },
}

/// Box links and pin feeds of every box, rebuilt from their wire lists.
#[derive(Resource, Debug, Default, Clone)]
pub struct BoxLinks {
    pub(crate) links: HashMap<ConnId, Vec<BoxLink>>,
    pub(crate) feeds: HashMap<ConnId, Vec<Feed>>,
}

impl BoxLinks {
    /// Number of box links on a connection.
    pub fn link_count(&self, c: ConnId) -> usize {
        self.links.get(&c).map_or(0, Vec::len)
    }

    /// Number of things an outer input connection's pin feeds.
    pub fn feed_count(&self, c: ConnId) -> usize {
        self.feeds.get(&c).map_or(0, Vec::len)
    }
}

/// A box wire end resolved to a connection: (item index in the net,
/// connection, is a source).
pub(crate) fn resolve_end(
    world: &World,
    bx: &CircuitBox,
    box_id: EntityId,
    end: &End,
) -> Option<(usize, ConnId, bool)> {
    let net = world.resource::<PowerNet>();
    match end {
        End::Pin(name) => {
            let item = net.item_index(box_id)?;
            let c = net.items()[item].connections.iter().copied().find(|&c| {
                net.connections()
                    .get(c.0 as usize)
                    .is_some_and(|x| &x.name == name)
            })?;
            let output = net.connections()[c.0 as usize].is_output;
            let listed = if output { &bx.outputs } else { &bx.inputs };
            let index = net.connections()[c.0 as usize].index;
            listed.contains(&index).then_some((item, c, !output))
        }
        End::Component { id, name } => {
            let comp = bx.component_by_id(*id)?;
            let item = net.item_index(comp.item)?;
            let c = net.item_connection_named(item, name)?;
            Some((item, c, net.connections()[c.0 as usize].is_output))
        }
    }
}

/// Rebuilds [`BoxLinks`] from every box's wires (§4.1).
pub(crate) fn rebuild_links(world: &mut World) {
    let mut out = BoxLinks::default();
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        let (Some(bx), Some(id)) = (
            world.get::<CircuitBox>(e),
            world.get::<GameId>(e).map(|g| g.0),
        ) else {
            continue;
        };
        for w in &bx.wires {
            let (Some(from), Some(to)) = (
                resolve_end(world, bx, id, &w.from),
                resolve_end(world, bx, id, &w.to),
            ) else {
                continue;
            };
            match (&w.from, &w.to) {
                (End::Pin(_), End::Component { .. }) => {
                    out.feeds.entry(from.1).or_default().push(Feed::Deliver {
                        item: to.0,
                        conn: to.1,
                    });
                    out.links
                        .entry(to.1)
                        .or_default()
                        .push(BoxLink::Pin { input: from.1 });
                }
                (End::Component { .. }, End::Pin(_)) => {
                    out.links.entry(from.1).or_default().push(BoxLink::Send {
                        item: to.0,
                        outer: to.1,
                    });
                }
                (End::Pin(_), End::Pin(_)) => {
                    out.feeds.entry(from.1).or_default().push(Feed::Send {
                        item: to.0,
                        outer: to.1,
                    });
                    out.links.entry(from.1).or_default().push(BoxLink::Send {
                        item: to.0,
                        outer: to.1,
                    });
                }
                (End::Component { .. }, End::Component { .. }) => {}
            }
        }
    }
    world.insert_resource(out);
}

/// The box entity of item `id`.
pub(crate) fn box_entity(world: &World, id: EntityId) -> Option<bevy_ecs::prelude::Entity> {
    let e = world.resource::<EntityIndex>().get(id)?;
    world.get::<CircuitBox>(e).is_some().then_some(e)
}

/// Formats a vector as `x,y` (invariant, shortest round trip).
pub(crate) fn vec_text(v: [f32; 2]) -> String {
    format!(
        "{},{}",
        super::save::format_float(v[0]),
        super::save::format_float(v[1])
    )
}

/// The saved `<CircuitBox>` element contents (§9.1), with `Locked`.
pub(crate) fn save_element(world: &World, id: EntityId) -> Option<Element> {
    let e = box_entity(world, id)?;
    let bx = world.get::<CircuitBox>(e)?;
    let el = |name: &str, attrs: Vec<(&str, String)>, children: Vec<Element>| Element {
        name: name.into(),
        attributes: attrs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        children,
        text: None,
        tail: None,
        line: 0,
    };
    let io = |name: &str, n: &IoNode| {
        el(
            name,
            vec![("pos", vec_text(n.position))],
            n.overrides
                .iter()
                .map(|(k, v)| {
                    el(
                        "ConnectionLabelOverride",
                        vec![("name", k.clone()), ("value", v.clone())],
                        Vec::new(),
                    )
                })
                .collect(),
        )
    };
    let slot_of = |item: EntityId, container: usize| -> Option<String> {
        let store = world.get_resource::<crate::sim::inventory::Inventories>()?;
        let inv = *store.owned_by(id).get(container)?;
        let i = store.get(inv)?;
        i.slots.iter().enumerate().find_map(|(s, stack)| {
            stack
                .iter()
                .position(|&x| x == item)
                .map(|k| format!("{s},{k}"))
        })
    };
    let mut children = vec![
        io("InputNode", &bx.input_node),
        io("OutputNode", &bx.output_node),
    ];
    for c in &bx.components {
        // A backing item outside its container cannot be addressed
        // (§9.1): the component is left out rather than failing the save.
        let Some(slot) = slot_of(c.item, bx.component_container) else {
            tracing::error!(
                "circuit box {}: component {} is not in its container",
                id.0,
                c.id
            );
            continue;
        };
        children.push(el(
            "Component",
            vec![
                ("id", c.id.to_string()),
                ("position", vec_text(c.position)),
                ("backingitemid", slot),
                ("usedresource", c.resource.clone()),
            ],
            Vec::new(),
        ));
    }
    let end_el = |name: &str, end: &End| match end {
        End::Pin(n) => el(
            name,
            vec![("name", n.clone()), ("target", String::new())],
            Vec::new(),
        ),
        End::Component { id, name: n } => el(
            name,
            vec![("name", n.clone()), ("target", id.to_string())],
            Vec::new(),
        ),
    };
    for w in &bx.wires {
        let backing = match w.backing {
            Some(b) => match slot_of(b, bx.wire_container) {
                Some(s) => s,
                None => {
                    tracing::error!(
                        "circuit box {}: wire {} is not in its container",
                        id.0,
                        w.id
                    );
                    continue;
                }
            },
            None => String::new(),
        };
        children.push(el(
            "Wire",
            vec![
                ("id", w.id.to_string()),
                ("backingitemid", backing),
                ("prefab", w.prefab.clone()),
            ],
            vec![end_el("From", &w.from), end_el("To", &w.to)],
        ));
    }
    for l in &bx.labels {
        children.push(el(
            "Label",
            vec![
                ("id", l.id.to_string()),
                ("color", color_text(l.color)),
                ("position", vec_text(l.position)),
                ("size", vec_text(l.size)),
                ("header", l.header.clone()),
                ("body", l.body.clone()),
            ],
            Vec::new(),
        ));
    }
    Some(el(
        "CircuitBox",
        vec![("Locked", if bx.locked { "True" } else { "False" }.into())],
        children,
    ))
}

/// `#RRGGBB`, plus `AA` only when alpha < 255 (§9.1).
pub fn color_text(c: [u8; 4]) -> String {
    if c[3] < 255 {
        format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])
    } else {
        format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_smallest_free() {
        assert_eq!(free_id([].into_iter()), Some(0));
        assert_eq!(free_id([0, 1, 2, 4].into_iter()), Some(3));
        assert_eq!(free_id([1, 2].into_iter()), Some(0));
        let all = 0..=limits::ID_SEARCH_MAX;
        assert_eq!(free_id(all), None);
    }

    #[test]
    fn colours_and_clamping() {
        assert_eq!(color_text([0x7E, 0xD3, 0xE0, 255]), "#7ED3E0");
        assert_eq!(color_text([1, 2, 3, 4]), "#01020304");
        assert_eq!(clamp_position([5000.0, -5000.0]), [4096.0, -4096.0]);
    }
}
