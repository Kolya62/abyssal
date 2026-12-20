// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the circuit box editor view shows.
//! Rules: `docs/specs/circuit-box.md` §8.

use super::{BoxLabel, CircuitBox, End, box_entity};
use crate::EntityId;
use crate::sim::inventory::Inventories;
use crate::sim::power::PowerNet;
use crate::sim::wiring::{PanelState, WiringLibrary, entity};
use crate::sim::{ItemRef, Simulation};

/// A pin.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxPinView {
    /// Connection name.
    pub name: String,
    /// Display name text tag.
    pub tag: Option<String>,
    /// Fallback text tag.
    pub fallback: Option<String>,
    /// Label override (pin rename).
    pub label_override: Option<String>,
    /// A wire touches it (screwed, §8.3.1).
    pub screwed: bool,
}

/// A component connector.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxConnectorView {
    /// Connection name.
    pub name: String,
    /// Output (a source inside the box).
    pub output: bool,
    /// Display order.
    pub order: i32,
    /// Display name text tag.
    pub tag: Option<String>,
    /// Fallback text tag.
    pub fallback: Option<String>,
    /// Has wires, box links or is fed (screwed).
    pub screwed: bool,
}

/// A component node.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxComponentView {
    /// Component id.
    pub id: u16,
    /// Backing item.
    pub item: EntityId,
    /// Its prefab index.
    pub prefab: usize,
    /// Position.
    pub position: [f32; 2],
    /// Connectors in panel order.
    pub connectors: Vec<BoxConnectorView>,
}

/// A wire.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxWireView {
    /// Wire id.
    pub id: u16,
    /// Source end.
    pub from: End,
    /// Sink end.
    pub to: End,
    /// Wire prefab index.
    pub prefab: Option<usize>,
    /// Colour (the prefab's sprite colour).
    pub color: [u8; 4],
}

/// A label.
pub type BoxLabelView = BoxLabel;

/// The editor view of a box.
#[derive(Debug, Clone, PartialEq)]
pub struct CircuitBoxView {
    /// The box item.
    pub item: EntityId,
    /// Locked (§3).
    pub locked: bool,
    /// Input node position.
    pub input_node: [f32; 2],
    /// Output node position.
    pub output_node: [f32; 2],
    /// Input pins in display order.
    pub inputs: Vec<BoxPinView>,
    /// Output pins in display order.
    pub outputs: Vec<BoxPinView>,
    /// Components.
    pub components: Vec<BoxComponentView>,
    /// Wires.
    pub wires: Vec<BoxWireView>,
    /// Labels.
    pub labels: Vec<BoxLabelView>,
    /// Items in the component container.
    pub used: usize,
    /// Component container capacity.
    pub capacity: usize,
}

fn touches(bx: &CircuitBox, end: &End) -> bool {
    bx.wires.iter().any(|w| &w.from == end || &w.to == end)
}

impl Simulation {
    /// The circuit box editor view of item `id` (`circuit-box.md` §8).
    pub fn circuit_box_view(&self, id: EntityId) -> Option<CircuitBoxView> {
        let world = self.world();
        let e = box_entity(world, id)?;
        let bx = world.get::<CircuitBox>(e)?;
        let net = world.resource::<PowerNet>();
        let panel = world.get::<PanelState>(e);
        let index = net.item_index(id)?;
        let lib = world.get_resource::<WiringLibrary>();
        let pin = |k: usize| {
            let c = *net.items()[index].connections.get(k)?;
            let name = net.connections()[c.0 as usize].name.clone();
            let d = panel.and_then(|p| p.connections.get(k));
            Some(BoxPinView {
                screwed: touches(bx, &End::Pin(name.clone())),
                tag: d.and_then(|d| d.tag.clone()),
                fallback: d.and_then(|d| d.fallback.clone()),
                label_override: d.and_then(|d| d.label_override.clone()),
                name,
            })
        };
        let components = bx
            .components
            .iter()
            .filter_map(|c| {
                let ce = entity(world, c.item)?;
                let prefab = world.get::<ItemRef>(ce)?.prefab;
                let ci = net.item_index(c.item)?;
                let cp = world.get::<PanelState>(ce);
                let connectors = net.items()[ci]
                    .connections
                    .iter()
                    .enumerate()
                    .map(|(k, &conn)| {
                        let x = &net.connections()[conn.0 as usize];
                        let d = cp.and_then(|p| p.connections.get(k));
                        BoxConnectorView {
                            name: x.name.clone(),
                            output: x.is_output,
                            order: d.map_or(k as i32, |d| d.order),
                            tag: d.and_then(|d| d.tag.clone()),
                            fallback: d.and_then(|d| d.fallback.clone()),
                            screwed: net.has_wires(conn)
                                || touches(
                                    bx,
                                    &End::Component {
                                        id: c.id,
                                        name: x.name.clone(),
                                    },
                                ),
                        }
                    })
                    .collect();
                Some(BoxComponentView {
                    id: c.id,
                    item: c.item,
                    prefab,
                    position: c.position,
                    connectors,
                })
            })
            .collect();
        let wires = bx
            .wires
            .iter()
            .map(|w| {
                let prefab =
                    lib.and_then(|l| l.by_identifier.get(&w.prefab.to_lowercase()).copied());
                let color = prefab
                    .and_then(|p| lib.and_then(|l| l.prefabs.get(&p)))
                    .map_or([255; 4], |p| p.sprite_color);
                BoxWireView {
                    id: w.id,
                    from: w.from.clone(),
                    to: w.to.clone(),
                    prefab,
                    color,
                }
            })
            .collect();
        let (used, capacity) = world
            .get_resource::<Inventories>()
            .and_then(|s| {
                let inv = s.get(*s.owned_by(id).get(bx.component_container)?)?;
                Some((inv.all_items().len(), inv.slots.len()))
            })
            .unwrap_or((0, 0));
        Some(CircuitBoxView {
            item: id,
            locked: bx.is_locked(),
            input_node: bx.input_node.position,
            output_node: bx.output_node.position,
            inputs: bx.inputs.iter().filter_map(|&k| pin(k)).collect(),
            outputs: bx.outputs.iter().filter_map(|&k| pin(k)).collect(),
            components,
            wires,
            labels: bx.labels.clone(),
            used,
            capacity,
        })
    }

    /// The circuit-box component prefabs (`circuit-box.md` §8.4).
    pub fn circuit_box_component_prefabs(&self) -> Vec<usize> {
        self.world()
            .get_resource::<WiringLibrary>()
            .map(|l| l.components.clone())
            .unwrap_or_default()
    }
}
