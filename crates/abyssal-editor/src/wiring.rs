// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wires: which pins items have, laying a wire between two of them, and the
//! points it goes through.
//! Rules: `docs/specs/wiring.md` §9, `docs/specs/submarine-format.md` §3.3.3. What differs from the original is how a wire is laid: a click on an
//! item offers its pins, where the original opens its panel for a figure that holds the wire.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_sim::EntityKind;
use abyssal_xml::format::float_s;
use abyssal_xml::lossless::{RawElement, RawNode};

use crate::document::{EntityType, Handle};
use crate::history::{Edit, Label};
use crate::parts::part_mut;
use crate::session::Session;
use crate::shapes::Sort;

/// Wires go through points this far from each other.
pub const NODE_GRID: f32 = 8.0;
/// How near the mouse has to be to a point of a wire, and to a wire between two, in pixels.
const NODE: f32 = 10.0;
const LINE: f32 = 5.0;

/// A pin of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// Its name in the content.
    pub name: String,
    /// Its name in the texts, if it has one there.
    pub label: Option<String>,
    /// Something comes out of it.
    pub output: bool,
    /// Wires at it, and how many there can be.
    pub wires: [usize; 2],
}

/// What of a wire the mouse is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// One of its points.
    Node(Handle, usize),
    /// Between a point and the next.
    Line(Handle, usize),
}

/// A point where wires can go through.
#[must_use]
pub fn node(at: [f32; 2], free: bool) -> [f32; 2] {
    if free {
        return at.map(f32::round);
    }
    at.map(|v| (v / NODE_GRID).round() * NODE_GRID)
}

fn panel_of(prefab: &ItemPrefab) -> Option<usize> {
    prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("ConnectionPanel"))
}

fn is_pin(name: &str) -> bool {
    name.eq_ignore_ascii_case("input") || name.eq_ignore_ascii_case("output")
}

fn text_of(nodes: &[[f32; 2]]) -> String {
    let all: Vec<String> = nodes.iter().flatten().map(|v| float_s(*v)).collect();
    all.join(";")
}

impl Session {
    /// The pins of an item; none: nothing can be connected to it.
    #[must_use]
    pub fn pins(&self, item: Handle) -> Vec<Pin> {
        let Some(entity) = self
            .document()
            .get(item)
            .filter(|e| e.kind == EntityType::Item)
        else {
            return Vec::new();
        };
        let identifier = entity.element.attr("identifier").unwrap_or_default();
        let Some(prefab) = self
            .prefabs()
            .item(identifier.trim())
            .map(|i| &self.prefabs().items[i])
        else {
            return Vec::new();
        };
        let Some(panel) = panel_of(prefab) else {
            return Vec::new();
        };
        let used = |k: usize| {
            let own = crate::parts::place_of(&entity.element, prefab, panel)?;
            let (_, own) = entity.element.elements().find(|(i, _)| *i == own)?;
            let pins = own.elements().filter(|(_, e)| is_pin(e.name()));
            let (_, pin) = { pins }.nth(k)?;
            Some(pin.elements().filter(|(_, e)| e.is("link")).count())
        };
        let pins = { prefab.components[panel].element.children.iter() }.filter(|c| is_pin(&c.name));
        pins.enumerate()
            .map(|(k, def)| {
                let output = def.is("output");
                let usual = if output { "output" } else { "input" };
                let most = def
                    .attr("maxwires")
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(5);
                Pin {
                    name: def.attr("name").unwrap_or(usual).to_owned(),
                    label: def.attr("displayname").map(str::to_owned),
                    output,
                    wires: [used(k).unwrap_or(0), most],
                }
            })
            .collect()
    }

    /// Lays a wire of the content's item number `wire` between the pins of two items, through `nodes`. `None`: a pin is full,
    /// or there is no such pin.
    pub fn connect(
        &mut self,
        wire: usize,
        ends: [(Handle, usize); 2],
        nodes: &[[f32; 2]],
    ) -> Option<Handle> {
        for (item, pin) in ends {
            let pins = self.pins(item);
            let [used, most] = pins.get(pin)?.wires;
            if used >= most {
                return None;
            }
        }
        let prefabs = std::sync::Arc::clone(self.prefabs());
        let prefab = prefabs.items.get(wire)?;
        let first = nodes.first()?;
        let mut element = RawElement::new("Item");
        element.set_attr("name", "");
        element.set_attr("identifier", prefab.identifier.clone());
        let size = prefab.size.map(|s| (s * prefab.scale) as i32);
        element.set_attr(
            "rect",
            format!(
                "{},{},{},{}",
                first[0] as i32, first[1] as i32, size[0], size[1]
            ),
        );
        if let Some(layer) = self.active_layer.clone() {
            element.set_attr("Layer", layer);
        }
        let mut own = RawElement::new("Wire");
        own.set_attr("nodes", text_of(nodes));
        element.push(own);
        let label = Label {
            key: "Undo.AddedItem",
            args: vec![("item", self.name(ends[0].0))],
        };
        let mut made = None;
        self.command(label, |edit: &mut Edit<'_>| {
            let Some(handle) = edit.add(EntityType::Item, element, &prefabs) else {
                return;
            };
            made = Some(handle);
            let Some(id) = edit.document().get(handle).and_then(|e| e.id()) else {
                return;
            };
            for (end, (item, pin)) in ends.into_iter().enumerate() {
                let of = edit.document().get(item).and_then(|e| {
                    let i = prefabs.item(e.element.attr("identifier")?.trim())?;
                    prefabs.items.get(i)
                });
                let Some((of, panel)) = of.and_then(|p| Some((p, panel_of(p)?))) else {
                    continue;
                };
                edit.change(item, |element| {
                    let Some(own) = part_mut(element, of, panel) else {
                        return;
                    };
                    // The pins are found by their order, so all of them have to be there.
                    let there = own.elements().filter(|(_, e)| is_pin(e.name())).count();
                    let defs = of.components[panel]
                        .element
                        .children
                        .iter()
                        .filter(|c| is_pin(&c.name));
                    for def in defs.skip(there) {
                        let mut pin = RawElement::new(&def.name);
                        if let Some(name) = def.attr("name") {
                            pin.set_attr("name", name);
                        }
                        own.push(pin);
                    }
                    let pins = own
                        .children_mut()
                        .iter_mut()
                        .filter_map(|c| match &mut c.node {
                            RawNode::Element(e) if is_pin(e.name()) => Some(e),
                            _ => None,
                        });
                    if let Some(pin) = { pins }.nth(pin) {
                        let mut link = RawElement::new("link");
                        link.set_attr("w", id.to_string());
                        link.set_attr("i", end.to_string());
                        pin.push(link);
                    }
                });
            }
        });
        made
    }

    /// The points of a wire.
    #[must_use]
    pub fn wire_nodes(&self, wire: Handle) -> Vec<[f32; 2]> {
        self.shapes()
            .get(wire)
            .map(|s| s.nodes.clone())
            .unwrap_or_default()
    }

    /// Gives a wire other points.
    pub fn set_wire_nodes(&mut self, wire: Handle, nodes: &[[f32; 2]]) {
        let label = Label {
            key: "Undo.MovedItem",
            args: vec![("item", self.name(wire))],
        };
        let text = text_of(nodes);
        self.command(label, |edit: &mut Edit<'_>| {
            edit.change(wire, |element| {
                for child in element.children_mut() {
                    if let RawNode::Element(e) = &mut child.node
                        && e.is("Wire")
                    {
                        e.set_attr("nodes", text.clone());
                    }
                }
            });
        });
    }

    /// What of the wires is under the mouse; `unit`: world units per pixel. Points count more than lines.
    #[must_use]
    pub fn wire_at(&self, at: [f32; 2], unit: f32) -> Option<On> {
        let mut best: Option<(On, f32)> = None;
        let wires = self
            .shapes()
            .all
            .iter()
            .filter(|s| s.sort == Sort::Wire && self.is_shown(s));
        for wire in wires {
            for (i, p) in wire.nodes.iter().enumerate() {
                let far = (p[0] - at[0]).hypot(p[1] - at[1]) / unit;
                if far < NODE && best.is_none_or(|(_, b)| far < b) {
                    best = Some((On::Node(wire.handle, i), far));
                }
            }
            for (i, ends) in wire.nodes.windows(2).enumerate() {
                let far = beside(ends[0], ends[1], at) / unit;
                if far < LINE && best.is_none_or(|(_, b)| far + LINE < b) {
                    best = Some((On::Line(wire.handle, i), far + LINE));
                }
            }
        }
        best.map(|(on, _)| on)
    }

    /// Items of the content that wires are made of, in the order of the picker (`wiring.md` §9).
    #[must_use]
    pub fn wires(&self) -> Vec<usize> {
        let all = self.prefabs().items.iter().enumerate();
        let mut wires: Vec<usize> = { all }
            .filter(|(_, p)| p.wire.is_some() && !p.editing.hidden)
            .filter(|(_, p)| p.tags.iter().any(|t| t.eq_ignore_ascii_case("wire")))
            .map(|(i, _)| i)
            .collect();
        wires.sort_by_key(|i| {
            let p = &self.prefabs().items[*i];
            let bought = p
                .prices
                .default
                .iter()
                .chain(&p.prices.pools)
                .any(|x| x.sold);
            (!bought, p.uint_id)
        });
        wires
    }

    /// The items a wire is connected to and the names of the pins, for tips.
    #[must_use]
    pub fn wire_ends(&self, wire: Handle) -> Vec<(Handle, String)> {
        let Some(id) = self.document().get(wire).and_then(|e| e.id()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entity in self
            .document()
            .entities()
            .iter()
            .filter(|e| e.kind == EntityType::Item)
        {
            for (_, panel) in entity
                .element
                .elements()
                .filter(|(_, e)| e.is("ConnectionPanel"))
            {
                for (_, pin) in panel.elements().filter(|(_, e)| is_pin(e.name())) {
                    let here = |e: &RawElement| {
                        e.attr("w").and_then(|w| w.trim().parse::<u16>().ok()) == Some(id)
                    };
                    if pin.elements().any(|(_, l)| l.is("link") && here(l)) {
                        out.push((
                            entity.handle,
                            pin.attr("name").unwrap_or_default().to_owned(),
                        ));
                    }
                }
            }
        }
        out
    }
}

/// How far a point is from a line between two others.
fn beside(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let length = (along[0] * along[0] + along[1] * along[1]).max(1e-6);
    let part = (((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / length).clamp(0.0, 1.0);
    let near = [a[0] + along[0] * part, a[1] + along[1] * part];
    (near[0] - p[0]).hypot(near[1] - p[1])
}

/// Whether the loader sees both ends of a wire connected.
#[must_use]
pub fn is_connected(session: &Session, wire: Handle) -> bool {
    let shape = session.shapes().get(wire);
    shape.is_some_and(|s| s.connected)
        && session
            .shapes()
            .world
            .submarines
            .first()
            .is_some_and(|sub| {
                sub.entities
                    .iter()
                    .any(|e| matches!(&e.kind, EntityKind::Item(i) if i.wire_links >= 2))
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{handle, session};

    #[test]
    fn a_second_wire_between_the_lamps() {
        let mut s = session();
        let (a, b) = (handle(&s, 3), handle(&s, 4));
        let cable = s.prefabs().item("cable").unwrap();
        let pins = s.pins(a);
        assert_eq!(
            (pins.len(), pins[0].name.as_str(), pins[0].wires),
            (1, "power", [1, 5])
        );
        assert!(s.pins(handle(&s, 6)).is_empty() && s.pins(handle(&s, 2)).is_empty());
        let nodes = [[8.0, -8.0], [8.0, 56.0], [168.0, -8.0]];
        let wire = s.connect(cable, [(a, 0), (b, 0)], &nodes).unwrap();
        assert!(is_connected(&s, wire));
        assert_eq!(s.wire_nodes(wire), nodes);
        assert_eq!(s.pins(b)[0].wires, [2, 5]);
        let ends = s.wire_ends(wire);
        assert_eq!(ends, [(a, "power".to_owned()), (b, "power".to_owned())]);
        // Its points are nearer than its lines.
        assert_eq!(s.wire_at([10.0, 54.0], 1.0), Some(On::Node(wire, 1)));
        assert_eq!(s.wire_at([9.0, 25.0], 1.0), Some(On::Line(wire, 0)));
        assert_eq!(s.wire_at([-60.0, 25.0], 1.0), None);
        s.set_wire_nodes(wire, &[[8.0, -8.0], [168.0, -8.0]]);
        assert_eq!(s.wire_nodes(wire).len(), 2);
        // Without the lamp the wire that is only at it goes; undoing brings all back.
        s.delete(&[a, b]);
        assert!(s.document().get(wire).is_none());
        assert!(s.undo() && s.undo() && s.undo());
        assert_eq!(s.pins(b)[0].wires, [1, 5]);
        assert!(s.connect(cable, [(a, 0), (b, 7)], &nodes).is_none());
    }

    #[test]
    fn a_new_lamp_has_no_pins_in_the_file_yet() {
        let mut s = session();
        let mut lamp = RawElement::new("Item");
        lamp.set_attr("name", "");
        lamp.set_attr("identifier", "lamp");
        lamp.set_attr("rect", "320,0,16,16");
        let new = s.place(EntityType::Item, lamp).unwrap();
        let cable = s.prefabs().item("cable").unwrap();
        let wire = s.connect(
            cable,
            [(new, 0), (handle(&s, 3), 0)],
            &[[328.0, -8.0], [8.0, -8.0]],
        );
        assert!(is_connected(&s, wire.unwrap()));
        assert_eq!(node([13.0, -13.0], false), [16.0, -16.0]);
        assert_eq!(node([13.4, -13.0], true), [13.0, -13.0]);
    }
}
