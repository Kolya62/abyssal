// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the power net from loaded records: wires, connections, powered
//! components with their properties, connection roles and the wiring of
//! connection panel links.
//! Rules: `docs/specs/power.md` §2.1–2.3, §6.3 (previous charge), §9
//! (power groups), §13.1; `docs/specs/submarine-format.md` §3.3.2, §3.3.3,
//! §6.2.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::Element;

use super::device::{ConsumerKind, Device, PoweredKind, Role};
use super::math::parse_serialized_f32;
use super::slots::SlotList;
use super::{ConnId, Connection, PowerItem, PowerNet, Wire, WireId};
use crate::entities::{EntityKind, WireLink};
use crate::sim::EntityIndex;
use crate::{EntityId, World};

impl PowerNet {
    /// Builds the net for every loaded submarine (items in creation order).
    pub fn build(records: &World, prefabs: &MapPrefabs, index: &EntityIndex) -> Self {
        let mut net = Self::default();
        for sub in &records.submarines {
            for e in &sub.entities {
                if let EntityKind::Item(it) = &e.kind
                    && prefabs
                        .items
                        .get(it.prefab)
                        .is_some_and(|p| p.wire.is_some())
                {
                    let w = WireId(net.wires.len() as u32);
                    net.wires.push(Wire {
                        id: e.id,
                        ends: [None; 2],
                    });
                    net.wire_by_id.insert(e.id, w);
                }
            }
        }
        let mut links: Vec<(ConnId, Vec<WireLink>)> = Vec::new();
        for (sub_index, sub) in records.submarines.iter().enumerate() {
            for e in &sub.entities {
                let EntityKind::Item(it) = &e.kind else {
                    continue;
                };
                let Some(prefab) = prefabs.items.get(it.prefab) else {
                    continue;
                };
                let Some(entity) = index.get(e.id) else {
                    continue;
                };
                net.push_item(sub_index, e, it, prefab, entity, &mut links);
            }
        }
        for (c, wires) in links {
            for link in wires {
                net.link_at_load(c, link);
            }
        }
        net
    }

    /// Adds one item (its connections and powered components) when it has
    /// any; returns its index. Saved links are collected into `links`.
    pub(crate) fn push_item(
        &mut self,
        sub_index: usize,
        e: &crate::MapEntity,
        it: &crate::entities::Item,
        prefab: &abyssal_content::prefabs::ItemPrefab,
        entity: bevy_ecs::prelude::Entity,
        links: &mut Vec<(ConnId, Vec<WireLink>)>,
    ) -> Option<usize> {
        let net = self;
        let kinds: Vec<(usize, PoweredKind)> = prefab
            .components
            .iter()
            .enumerate()
            .filter_map(|(k, c)| PoweredKind::from_element(&c.name).map(|p| (k, p)))
            .collect();
        if kinds.is_empty() && it.connections.is_empty() {
            return None;
        }
        let item_index = net.items.len();
        let max_condition = prefab.max_condition;
        let mut item = PowerItem {
            entity,
            id: e.id,
            sub: sub_index,
            position: e.rect.center(),
            condition: it.condition / 100.0 * max_condition,
            max_condition,
            default_max_condition: max_condition,
            guard: (false, false),
            joins_any: it
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("junctionbox") || t.eq_ignore_ascii_case("dock")),
            repairable: prefab
                .components
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case("repairable")),
            disabled: e.disabled,
            connections: Vec::new(),
            devices: Vec::new(),
        };
        for (k, rec) in it.connections.iter().enumerate() {
            let c = ConnId(net.conns.len() as u32);
            net.conns.push(Connection {
                item: item_index,
                index: k,
                name: rec.name.clone(),
                is_output: rec.output,
                is_power: rec.power,
                max_wires: rec.max_wires,
                priority: 0,
                grid: None,
                wires: SlotList::default(),
                recipients: Vec::new(),
                recipients_dirty: true,
            });
            item.connections.push(c);
            if !rec.wires.is_empty() {
                links.push((c, rec.wires.clone()));
            }
        }
        for (k, kind) in kinds {
            let mut dev = Device::new(item_index, k, kind);
            for (name, value) in &prefab.components[k].element.attributes {
                dev.apply_attribute(name, value);
            }
            dev.finish_construction();
            let saved = it.components.get(k).and_then(Option::as_ref);
            if let Some(el) = saved {
                for (name, value) in &el.attributes {
                    dev.apply_attribute(name, value);
                }
            }
            if matches!(
                kind,
                PoweredKind::Consumer(
                    ConsumerKind::Pump | ConsumerKind::OxygenGenerator | ConsumerKind::Engine
                )
            ) {
                dev.machine.repair_threshold = repair_threshold(prefab, it);
            }
            net.assign_roles(&mut dev, &item, &prefab.identifier);
            if let Role::Distributor(_, dist) = &mut dev.role {
                dist.groups = vec![Default::default(); dev.power_outs.len()];
                let source = saved.unwrap_or(&prefab.components[k].element);
                apply_power_groups(&mut dist.groups, source);
            }
            item.devices.push(net.devices.len());
            net.devices.push(dev);
        }
        net.item_by_id.insert(e.id, item_index);
        net.items.push(item);
        Some(item_index)
    }

    /// A component of a mod takes power like any consumer (`plugins.md` §4). Its place among the devices.
    pub(crate) fn push_mod_device(
        &mut self,
        item_index: usize,
        component: usize,
        element: &Element,
    ) -> Option<usize> {
        let kind = PoweredKind::Consumer(ConsumerKind::Plain);
        let mut dev = Device::new(item_index, component, kind);
        for (name, value) in &element.attributes {
            dev.apply_attribute(name, value);
        }
        dev.finish_construction();
        let item = self.items.get(item_index)?.clone();
        self.assign_roles(&mut dev, &item, "a component of a mod");
        let place = self.devices.len();
        self.devices.push(dev);
        self.items[item_index].devices.push(place);
        Some(place)
    }

    /// Registers a wire item created after loading (no ends yet).
    pub fn register_wire(&mut self, id: EntityId) -> WireId {
        if let Some(&w) = self.wire_by_id.get(&id) {
            return w;
        }
        let w = WireId(self.wires.len() as u32);
        self.wires.push(Wire {
            id,
            ends: [None; 2],
        });
        self.wire_by_id.insert(id, w);
        w
    }

    /// Connection roles of a powered component (§2.3).
    fn assign_roles(&mut self, dev: &mut Device, item: &PowerItem, identifier: &str) {
        let transfer = dev.is_transfer();
        for &c in &item.connections {
            let conn = &mut self.conns[c.0 as usize];
            if !conn.is_power {
                continue;
            }
            if transfer {
                match conn.name.as_str() {
                    "power_in" => dev.power_in = Some(c),
                    "power" => {
                        dev.power_in = Some(c);
                        dev.power_outs.push(c);
                    }
                    _ if conn.is_output => {
                        dev.power_outs.push(c);
                        conn.priority = conn.priority.max(dev.priority);
                    }
                    _ => {}
                }
            } else if conn.is_output {
                if conn.name == "power_in" {
                    self.issues.push(format!(
                        "{identifier}: output connection named power_in used as a power output"
                    ));
                }
                dev.power_outs.push(c);
                conn.priority = conn.priority.max(dev.priority);
            } else {
                if conn.name == "power_out" {
                    self.issues.push(format!(
                        "{identifier}: input connection named power_out used as a power input"
                    ));
                }
                dev.power_in = Some(c);
            }
        }
        if dev.kind() == PoweredKind::Transfer
            && let Some(pin) = dev.power_in
            && !dev.power_outs.contains(&pin)
            && !dev.power_outs.is_empty()
        {
            self.issues.push(format!(
                "{identifier}: a power transfer component has separate power inputs and outputs"
            ));
        }
    }

    /// Connects a saved link (§6.2 of `submarine-format.md`): the given end,
    /// or the first free one when absent or taken.
    fn link_at_load(&mut self, c: ConnId, link: WireLink) {
        let Some(&w) = self.wire_by_id.get(&link.wire) else {
            return;
        };
        let ends = self.wires[w.0 as usize].ends;
        let wanted = link.end.map(usize::from);
        let end = match wanted {
            Some(e) if ends[e].is_none() || ends[e] == Some(c) => Some(e),
            _ => ends.iter().position(Option::is_none),
        };
        match end {
            Some(e) => {
                self.attach(w, e, c);
            }
            None => self.issues.push(format!(
                "wire {} has no free end for a connection",
                link.wire.0
            )),
        }
    }
}

/// `RepairThreshold` when the `Repairable` element does not set it
/// (`pumps-vents-oxygen.md` §3.6).
// Matches original behaviour: Repairable's declared RepairThreshold default.
const DEFAULT_REPAIR_THRESHOLD: f32 = 80.0;

/// The item's repair threshold in percent: `RepairThreshold` of its first
/// `Repairable` component (`pumps-vents-oxygen.md` §3.6, §5.4): the prefab
/// value or 80, then a legacy prefab attribute, then the saved value.
/// `None` without a `Repairable`.
fn repair_threshold(
    prefab: &abyssal_content::prefabs::ItemPrefab,
    item: &crate::entities::Item,
) -> Option<f32> {
    let k = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("repairable"))?;
    let read = |el: &Element| el.attr("repairthreshold").and_then(parse_serialized_f32);
    let element = &prefab.components[k].element;
    let mut threshold = read(element).unwrap_or(DEFAULT_REPAIR_THRESHOLD);
    // Only the first legacy attribute present is consulted; an unparsable
    // value leaves the threshold alone.
    if let Some(legacy) = element
        .attr("showrepairuithreshold")
        .or_else(|| element.attr("airepairthreshold"))
        && let Some(v) = parse_serialized_f32(legacy)
    {
        threshold = v;
    }
    let saved = item
        .components
        .get(k)
        .and_then(Option::as_ref)
        .and_then(read);
    Some(saved.unwrap_or(threshold))
}

/// `<PowerGroup name ratio>` children matched to groups by index (§9).
fn apply_power_groups(groups: &mut [super::PowerGroup], element: &Element) {
    for (group, child) in groups.iter_mut().zip(element.children_named("powergroup")) {
        if let Some(name) = child.attr("name") {
            group.name = Some(name.to_owned());
        }
        if let Some(v) = child.attr("ratio").and_then(parse_serialized_f32) {
            group.set_ratio(v);
        }
    }
}
