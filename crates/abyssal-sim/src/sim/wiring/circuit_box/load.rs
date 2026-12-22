// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building circuit boxes from loaded items: pins from the panel, then the
//! saved `<CircuitBox>` element (after the map has loaded, so the backing
//! items exist).
//! Rules: `docs/specs/circuit-box.md` §1, §2.1, §9.2.

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{
    BoxComponent, BoxLabel, BoxWire, CircuitBox, End, IoKind, IoNode, clamp_position, limits,
    rebuild_links,
};
use crate::sim::inventory::Inventories;
use crate::sim::power::PowerNet;
use crate::sim::wiring::{PanelState, WireState, WiringLibrary, entity, rules};
use crate::{EntityId, EntityKind};

fn parse_vec(v: Option<&str>) -> [f32; 2] {
    v.and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
        .unwrap_or([0.0; 2])
}

/// Pins in display order (§2.1): (inputs, outputs) as connection indices.
pub(super) fn pins(
    world: &World,
    id: EntityId,
    panel: Option<&PanelState>,
) -> (Vec<usize>, Vec<usize>) {
    let net = world.resource::<PowerNet>();
    let Some(index) = net.item_index(id) else {
        return (Vec::new(), Vec::new());
    };
    let mut rows: Vec<(i32, usize, bool)> = net.items()[index]
        .connections
        .iter()
        .enumerate()
        .filter_map(|(k, c)| {
            let conn = net.connections().get(c.0 as usize)?;
            let order = panel
                .and_then(|p| p.connections.get(k))
                .map_or(k as i32, |d| d.order);
            Some((order, k, conn.is_output))
        })
        .collect();
    rows.sort_by_key(|&(o, _, _)| o);
    let inputs = rows.iter().filter(|r| !r.2).map(|r| r.1).collect();
    let outputs = rows.iter().filter(|r| r.2).map(|r| r.1).collect();
    (inputs, outputs)
}

fn box_component(prefab: &ItemPrefab) -> Option<usize> {
    let mut all = prefab.components.iter();
    all.position(|c| c.name.eq_ignore_ascii_case("circuitbox"))
}

/// Gives an item with a circuit box component an empty box.
pub(super) fn create(
    world: &mut World,
    ent: Entity,
    id: EntityId,
    prefab: &ItemPrefab,
    saved: Option<&Element>,
) {
    let Some(k) = box_component(prefab) else {
        return;
    };
    let containers = prefab.inventory.containers.len();
    if containers == 0 {
        tracing::error!(
            "{}: a circuit box needs at least one item container",
            prefab.identifier
        );
    }
    let locked = saved
        .and_then(|el| el.attr("locked"))
        .or_else(|| prefab.components[k].element.attr("locked"))
        .is_some_and(abyssal_xml::values::parse_serialized_bool);
    let (inputs, outputs) = pins(world, id, world.get::<PanelState>(ent));
    world.entity_mut(ent).insert(CircuitBox {
        component: k,
        locked,
        temp_locked: false,
        inputs,
        outputs,
        input_node: IoNode {
            position: limits::INPUT_NODE,
            overrides: Vec::new(),
        },
        output_node: IoNode {
            position: limits::OUTPUT_NODE,
            overrides: Vec::new(),
        },
        components: Vec::new(),
        wires: Vec::new(),
        labels: Vec::new(),
        component_container: 0,
        wire_container: usize::from(containers > 1),
    });
}

/// Fills a box that came out of a save on its own, when its items are in it
/// (§9.2).
pub(crate) fn load_saved(world: &mut World, id: EntityId, el: &Element) {
    let Some(ent) = entity(world, id) else {
        return;
    };
    if world.get::<CircuitBox>(ent).is_some() {
        load_element(world, ent, id, el);
        rebuild_links(world);
    }
}

/// Builds every circuit box of the loaded submarines.
pub(crate) fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let mut boxes: Vec<(Entity, EntityId, Option<Element>)> = Vec::new();
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(it) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(it.prefab) else {
                continue;
            };
            let Some(ent) = entity(world, e.id) else {
                continue;
            };
            let Some(k) = box_component(prefab) else {
                continue;
            };
            let saved = it.components.get(k).and_then(Option::as_ref);
            create(world, ent, e.id, prefab, saved);
            boxes.push((ent, e.id, saved.cloned()));
        }
    }
    for (ent, id, saved) in boxes {
        if let Some(el) = saved {
            load_element(world, ent, id, &el);
        }
    }
    rebuild_links(world);
}

/// The item at (slot, stack index) of one of the box's containers.
fn backing(world: &World, id: EntityId, container: usize, value: &str) -> Option<EntityId> {
    let mut parts = value.split(',').map(|p| p.trim().parse::<usize>().ok());
    let (Some(Some(slot)), Some(Some(k))) = (parts.next(), parts.next()) else {
        return None;
    };
    let store = world.get_resource::<Inventories>()?;
    let inv = *store.owned_by(id).get(container)?;
    store.get(inv)?.slots.get(slot)?.get(k).copied()
}

fn end_of(el: &Element) -> Option<End> {
    let name = el.attr("name")?.to_owned();
    match el.attr("target").map(str::trim).filter(|t| !t.is_empty()) {
        None => Some(End::Pin(name)),
        Some(t) => Some(End::Component {
            id: t.parse().ok()?,
            name,
        }),
    }
}

/// Parses the saved element (§9.2): broken children are reported and
/// skipped.
fn load_element(world: &mut World, ent: Entity, id: EntityId, el: &Element) {
    let Some(mut bx) = world.get::<CircuitBox>(ent).cloned() else {
        return;
    };
    for child in &el.children {
        let name = child.name.to_ascii_lowercase();
        match name.as_str() {
            "inputnode" | "outputnode" => {
                let kind = if name == "inputnode" {
                    IoKind::Input
                } else {
                    IoKind::Output
                };
                let node = bx.io_mut(kind);
                node.position = parse_vec(child.attr("pos"));
                node.overrides = child
                    .children
                    .iter()
                    .filter(|c| c.name == "ConnectionLabelOverride")
                    .filter_map(|c| Some((c.attr("name")?.to_owned(), c.attr("value")?.to_owned())))
                    .collect();
            }
            "component" => {
                let item = child
                    .attr("backingitemid")
                    .and_then(|v| backing(world, id, bx.component_container, v));
                let resource = child.attr("usedresource").unwrap_or_default();
                let known = world
                    .get_resource::<WiringLibrary>()
                    .is_some_and(|l| l.by_identifier.contains_key(&resource.to_lowercase()));
                let Some(item) = item.filter(|_| known) else {
                    tracing::error!(
                        "circuit box {}: component {:?} has no backing item or resource",
                        id.0,
                        child.attr("id")
                    );
                    continue;
                };
                bx.components.push(BoxComponent {
                    id: child
                        .attr("id")
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(limits::NO_ID),
                    item,
                    position: clamp_position(parse_vec(child.attr("position"))),
                    resource: resource.to_owned(),
                });
            }
            "wire" => {
                let prefab = child.attr("prefab").unwrap_or_default().to_owned();
                if !world
                    .get_resource::<WiringLibrary>()
                    .is_some_and(|l| l.by_identifier.contains_key(&prefab.to_lowercase()))
                {
                    tracing::error!("circuit box {}: unknown wire prefab {prefab:?}", id.0);
                    continue;
                }
                let backing_item = match child.attr("backingitemid").map(str::trim) {
                    Some(v) if !v.is_empty() => match backing(world, id, bx.wire_container, v) {
                        Some(b) => Some(b),
                        None => {
                            tracing::error!("circuit box {}: wire backing item {v} missing", id.0);
                            continue;
                        }
                    },
                    _ => None,
                };
                let from = child
                    .children
                    .iter()
                    .find(|c| c.is("from"))
                    .and_then(end_of);
                let to = child.children.iter().find(|c| c.is("to")).and_then(end_of);
                let (Some(from), Some(to)) = (from, to) else {
                    tracing::error!("circuit box {}: wire without ends", id.0);
                    continue;
                };
                let wire = BoxWire {
                    id: child
                        .attr("id")
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(limits::NO_ID),
                    from,
                    to,
                    backing: backing_item,
                    prefab,
                };
                let resolved = super::resolve_end(world, &bx, id, &wire.from).is_some()
                    && super::resolve_end(world, &bx, id, &wire.to).is_some();
                if !resolved {
                    tracing::error!("circuit box {}: wire {} has an unknown end", id.0, wire.id);
                    continue;
                }
                if let Some(b) = wire.backing {
                    connect_backing(world, &bx, id, &wire, b);
                }
                bx.wires.push(wire);
            }
            "label" => {
                let color = child
                    .attr("color")
                    .map_or([255; 4], abyssal_xml::color::parse_color_or_white);
                bx.labels.push(BoxLabel {
                    id: child
                        .attr("id")
                        .and_then(|v| v.trim().parse().ok())
                        .unwrap_or(limits::NO_ID),
                    color,
                    position: parse_vec(child.attr("position")),
                    size: parse_vec(child.attr("size")),
                    header: child.attr("header").unwrap_or_default().to_owned(),
                    body: child.attr("body").unwrap_or_default().to_owned(),
                });
            }
            _ => {}
        }
    }
    apply_overrides(world, id, &bx);
    if let Some(mut b) = world.get_mut::<CircuitBox>(ent) {
        *b = bx;
    }
}

/// Connects an internal wire's backing item end 0 = from, end 1 = to unless
/// it already is (§6.1 step 7, §9.2).
pub(super) fn connect_backing(
    world: &mut World,
    bx: &CircuitBox,
    id: EntityId,
    w: &BoxWire,
    b: EntityId,
) {
    if let Some(e) = entity(world, b)
        && let Some(mut ws) = world.get_mut::<WireState>(e)
    {
        ws.drop_on_connect = false;
    }
    let (Some(from), Some(to)) = (
        super::resolve_end(world, bx, id, &w.from),
        super::resolve_end(world, bx, id, &w.to),
    ) else {
        return;
    };
    let ends = rules::wire_ends(world, b);
    if ends[0] != Some(from.1) && ends[0].is_none() {
        rules::connect(world, b, 0, from.1, false);
    }
    if ends[1] != Some(to.1) && rules::wire_ends(world, b)[1].is_none() {
        rules::connect(world, b, 1, to.1, false);
    }
}

/// Pin label overrides become the outer connections' display overrides
/// (§7.2).
pub(super) fn apply_overrides(world: &mut World, id: EntityId, bx: &CircuitBox) {
    let names: Vec<String> = {
        let net = world.resource::<PowerNet>();
        let Some(index) = net.item_index(id) else {
            return;
        };
        net.items()[index]
            .connections
            .iter()
            .map(|c| net.connections()[c.0 as usize].name.clone())
            .collect()
    };
    let Some(e) = entity(world, id) else {
        return;
    };
    let Some(mut p) = world.get_mut::<PanelState>(e) else {
        return;
    };
    for (k, name) in names.iter().enumerate() {
        let value = bx
            .input_node
            .overrides
            .iter()
            .chain(&bx.output_node.overrides)
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone());
        if let Some(d) = p.connections.get_mut(k) {
            d.label_override = value;
        }
    }
}
