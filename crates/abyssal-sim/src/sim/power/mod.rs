// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Electrical power: connections and wires, grids, the per-tick solve and
//! the power side of the item update.
//! Rules: `docs/specs/power.md` (order: `docs/specs/game-loop.md` §3, §6).
//!
//! The electrical network is a graph across items, so it lives in one
//! resource ([`PowerNet`]) with index arenas for items, connections, wires,
//! powered components and grids. Arenas keep the original's orders: items
//! and powered components in creation order (the powered list, §2.5),
//! connections in panel order, wire sets and the grid registry with the
//! runtime's slot reuse ([`slots::SlotList`]). Item condition is owned by
//! the ECS ([`super::ItemCondition`]); the net caches it once per tick and
//! writes its own changes back.

mod build;
mod device;
mod grid;
pub mod math;
pub mod slots;
mod solve;
mod update;

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Query, ResMut, Resource};
use bevy_ecs::schedule::Schedule;

pub use device::{
    Battery, ConsumerKind, Device, Distributor, MachineDraw, PowerGroup, PoweredKind, Range3,
    Reactor, Relay, Role, SignalCache, Transfer,
};
pub use grid::Grid;

use super::{ItemCondition, TickSet};
use crate::EntityId;
use grid::Grids;
use slots::SlotList;

/// One tick in seconds (the solve's dt).
const STEP: f32 = super::clock::STEP as f32;

/// Index of a connection in the net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnId(pub u32);

/// Index of a wire in the net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WireId(pub u32);

/// Index of a grid object (live or deleted) in the net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GridIdx(pub u32);

/// A connection of an item's connection panel (§2.1).
#[derive(Debug, Clone)]
pub struct Connection {
    /// Index of the owning item in the net.
    pub item: usize,
    /// Index among the item's connections (panel order).
    pub index: usize,
    /// Name (case preserved).
    pub name: String,
    /// An output (otherwise an input).
    pub is_output: bool,
    /// Carries power.
    pub is_power: bool,
    /// Maximum number of wires.
    pub max_wires: usize,
    /// Source priority (largest of the components listing it as output).
    pub priority: i32,
    grid: Option<GridIdx>,
    wires: SlotList<WireId>,
    recipients: Vec<ConnId>,
    recipients_dirty: bool,
}

/// A wire: two ends, each attached to a connection or free.
#[derive(Debug, Clone)]
pub struct Wire {
    /// The wire item's game id.
    pub id: EntityId,
    /// Connections at end 0 and end 1.
    pub ends: [Option<ConnId>; 2],
}

/// An item with connections or powered components.
#[derive(Debug, Clone)]
pub struct PowerItem {
    /// ECS entity.
    pub entity: Entity,
    /// Game id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Centre in sub-local coordinates.
    pub position: [f32; 2],
    /// Condition cached from [`ItemCondition`] for this tick.
    pub condition: f32,
    /// Maximum condition.
    pub max_condition: f32,
    /// Default max condition `M ÷ m` (the prefab's health, `repair.md`
    /// §2): repair-threshold tests use the percentage of it.
    pub default_max_condition: f32,
    /// The item's `Indestructible` and `Invulnerable` flags (`repair.md`
    /// §1.2): the condition setter refuses any write, or any decrease.
    pub guard: (bool, bool),
    /// Tagged `junctionbox` or `dock` (§3.1 rule 4).
    pub joins_any: bool,
    /// Has a `Repairable` component (overload damage, §7.3).
    pub repairable: bool,
    /// Disabled items do not run their item update.
    pub disabled: bool,
    /// Connections in panel order.
    pub connections: Vec<ConnId>,
    /// Powered components in component order (indices into the powered
    /// list).
    pub devices: Vec<usize>,
}

/// A signal a power component sent this tick (§12). The item loop sends
/// each one for real right after the component's update; the outbox keeps
/// a record of the tick's power signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalOut {
    /// Sending item.
    pub item: EntityId,
    /// Output connection name.
    pub connection: String,
    /// Value.
    pub value: String,
}

/// A fire a junction box started when it broke from overvoltage (§7.3
/// step 6). Drained by the fire system (`sim/fire.rs`) in the spawn stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireRequest {
    /// The broken item.
    pub item: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Sub-local position.
    pub position: [f32; 2],
}

/// Why a wiring change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PowerError {
    /// No such wire.
    #[error("no wire with id {0:?}")]
    NoWire(EntityId),
    /// No such item or connection.
    #[error("item {0:?} has no connection {1}")]
    NoConnection(EntityId, usize),
    /// Wire end index other than 0 or 1.
    #[error("wire end {0} does not exist")]
    BadEnd(usize),
    /// The connection is full.
    #[error("connection already has its maximum number of wires")]
    Full,
}

/// Read-only view of the net used by component rules.
pub struct View<'a> {
    conns: &'a [Connection],
    grids: &'a Grids,
    items: &'a [PowerItem],
}

impl View<'_> {
    /// The connection.
    pub fn conn(&self, c: ConnId) -> Option<&Connection> {
        self.conns.get(c.0 as usize)
    }

    /// The grid object a connection points at (live or deleted).
    pub fn grid_idx(&self, c: ConnId) -> Option<GridIdx> {
        self.conn(c).and_then(|c| c.grid)
    }

    /// The grid a connection points at (live or deleted).
    pub fn grid(&self, c: ConnId) -> Option<&Grid> {
        self.grid_idx(c).and_then(|g| self.grids.get(g))
    }

    /// Cached condition of an item.
    pub fn condition(&self, item: usize) -> f32 {
        self.items.get(item).map_or(0.0, |i| i.condition)
    }

    /// Cached condition as a percentage of the default max condition
    /// (`repair.md` §2; can exceed 100 with a max-condition multiplier).
    pub fn default_condition_percent(&self, item: usize) -> f32 {
        self.items.get(item).map_or(0.0, |i| {
            if i.default_max_condition > 0.0 {
                i.condition / i.default_max_condition * 100.0
            } else {
                0.0
            }
        })
    }

    /// Cached condition ÷ max condition of an item (0 when the max is not
    /// positive).
    pub fn condition_ratio(&self, item: usize) -> f32 {
        self.items.get(item).map_or(0.0, |i| {
            if i.max_condition > 0.0 {
                i.condition / i.max_condition
            } else {
                0.0
            }
        })
    }
}

/// The electrical network of every loaded submarine.
#[derive(Resource, Debug, Default)]
pub struct PowerNet {
    items: Vec<PowerItem>,
    conns: Vec<Connection>,
    wires: Vec<Wire>,
    devices: Vec<Device>,
    grids: Grids,
    changed: SlotList<ConnId>,
    item_by_id: HashMap<EntityId, usize>,
    wire_by_id: HashMap<EntityId, WireId>,
    /// Signals sent by power components in this tick's item update (a
    /// record; they are delivered by the signal system).
    pub signals: Vec<SignalOut>,
    /// Fires requested in this tick's item update.
    pub fires: Vec<FireRequest>,
    /// Junction boxes that broke from overvoltage in this tick's item
    /// update: the zap sound and sparks hook (single player only, §7.3
    /// step 6). Drained by `sim::repair` into its events.
    pub zaps: Vec<EntityId>,
    /// The event manager's intensity (§7.3 step 6): the calmer the round,
    /// the more often a box that breaks catches fire.
    pub intensity: f32,
    /// Content problems found while building.
    pub issues: Vec<String>,
}

/// Read-only power state of one powered component after a tick.
#[derive(Debug, Clone, PartialEq)]
pub struct PoweredSnapshot {
    /// Game id of the item.
    pub id: EntityId,
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// Kind.
    pub kind: PoweredKind,
    /// Voltage as the component sees it.
    pub voltage: f32,
    /// Min voltage as read (0 for components that consume nothing).
    pub min_voltage: f32,
    /// Current consumption (kW; negative = providing). Junction boxes:
    /// their transfer load; batteries: minus their output plus their draw.
    pub power: f32,
    /// Battery charge and effective capacity.
    pub charge: Option<(f32, f32)>,
}

impl PowerNet {
    fn view(&self) -> View<'_> {
        View {
            conns: &self.conns,
            grids: &self.grids,
            items: &self.items,
        }
    }

    /// Items with connections or powered components, in creation order.
    pub fn items(&self) -> &[PowerItem] {
        &self.items
    }

    /// Every connection.
    pub fn connections(&self) -> &[Connection] {
        &self.conns
    }

    /// Every wire.
    pub fn wires(&self) -> &[Wire] {
        &self.wires
    }

    /// The powered list (§2.5).
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    /// The powered list, mutable (for systems that set consumer state).
    pub fn devices_mut(&mut self) -> &mut [Device] {
        &mut self.devices
    }

    /// Index of the item with game id `id`.
    pub fn item_index(&self, id: EntityId) -> Option<usize> {
        self.item_by_id.get(&id).copied()
    }

    /// The powered component `component` (prefab component index) of item
    /// `id`.
    pub fn device_of(&self, id: EntityId, component: usize) -> Option<&Device> {
        let item = self.items.get(self.item_index(id)?)?;
        item.devices
            .iter()
            .filter_map(|&d| self.devices.get(d))
            .find(|d| d.component == component)
    }

    fn device_index(&self, id: EntityId, component: usize) -> Option<usize> {
        let item = self.items.get(self.item_index(id)?)?;
        item.devices.iter().copied().find(|&d| {
            self.devices
                .get(d)
                .is_some_and(|d| d.component == component)
        })
    }

    /// Mutable access to a powered component by item id and prefab component
    /// index.
    pub fn device_of_mut(&mut self, id: EntityId, component: usize) -> Option<&mut Device> {
        let d = self.device_index(id, component)?;
        self.devices.get_mut(d)
    }

    /// The first powered component of item `id`.
    pub fn first_device(&self, id: EntityId) -> Option<&Device> {
        let item = self.items.get(self.item_index(id)?)?;
        item.devices.first().and_then(|&d| self.devices.get(d))
    }

    /// The voltage a powered component sees (§4.2).
    pub fn voltage(&self, device: &Device) -> f32 {
        device.voltage(&self.view())
    }

    /// Number of wires on an item's connection (by name, case ignored).
    pub fn connection_wire_count(&self, id: EntityId, name: &str) -> usize {
        let Some(item) = self.item_index(id) else {
            return 0;
        };
        self.conns
            .iter()
            .filter(|c| c.item == item && c.name.eq_ignore_ascii_case(name))
            .map(|c| c.wires.len())
            .sum()
    }

    /// Power and load of the grid a connection belongs to (interfaces).
    pub fn connection_grid(&self, c: ConnId) -> Option<(f32, f32, f32)> {
        self.view().grid(c).map(|g| (g.power, g.load, g.voltage))
    }

    /// "Has power" of a powered component (§5.2).
    pub fn has_power(&self, device: &Device) -> bool {
        device.has_power(&self.view())
    }

    /// Relative voltage of a powered component (§5.2).
    pub fn relative_voltage(&self, device: &Device) -> f32 {
        device.relative_voltage(&self.view())
    }

    /// Number of live grids.
    pub fn grid_count(&self) -> usize {
        self.grids.live_count()
    }

    /// Live grids in registry order.
    pub fn grids(&self) -> Vec<&Grid> {
        self.grids
            .live()
            .into_iter()
            .filter_map(|g| self.grids.get(g))
            .collect()
    }

    /// The grid a connection points at (live or deleted).
    pub fn grid_of(&self, conn: ConnId) -> Option<&Grid> {
        let g = self.conns.get(conn.0 as usize)?.grid?;
        self.grids.get(g)
    }

    /// Connection `index` of item `id`.
    pub fn connection_id(&self, id: EntityId, index: usize) -> Option<ConnId> {
        self.items
            .get(self.item_index(id)?)?
            .connections
            .get(index)
            .copied()
    }

    /// The connection of item `id` named `name` (first match).
    pub fn connection_named(&self, id: EntityId, name: &str) -> Option<ConnId> {
        let item = self.items.get(self.item_index(id)?)?;
        item.connections
            .iter()
            .copied()
            .find(|&c| self.conns.get(c.0 as usize).is_some_and(|c| c.name == name))
    }

    /// The first connection of item index `item` named `name` (§3.2 of
    /// `signals.md`: case-sensitive, first match wins).
    pub fn item_connection_named(&self, item: usize, name: &str) -> Option<ConnId> {
        self.items
            .get(item)?
            .connections
            .iter()
            .copied()
            .find(|&c| self.conns.get(c.0 as usize).is_some_and(|c| c.name == name))
    }

    /// The wires on a connection, by the ids of their items.
    pub fn wires_on(&self, conn: ConnId) -> Vec<EntityId> {
        let own = { self.conns.get(conn.0 as usize) }.map(|c| c.wires.iter());
        { own.into_iter().flatten() }
            .filter_map(|w| self.wires.get(w.0 as usize).map(|w| w.id))
            .collect()
    }

    /// Index of the item owning `conn`.
    pub fn connection_owner(&self, conn: ConnId) -> Option<usize> {
        self.conns.get(conn.0 as usize).map(|c| c.item)
    }

    /// Any wire is connected to the item.
    pub fn item_wired(&self, item: EntityId) -> bool {
        self.item_index(item).is_some_and(|i| {
            self.conns
                .iter()
                .any(|c| c.item == i && !c.wires.is_empty())
        })
    }

    /// The far ends of `conn`'s wires in wire-set order with their items,
    /// skipping unconnected ends (`signals.md` §6).
    pub fn far_ends(&self, conn: ConnId) -> Vec<(ConnId, usize)> {
        let Some(c) = self.conns.get(conn.0 as usize) else {
            return Vec::new();
        };
        c.wires
            .iter()
            .filter_map(|w| {
                let ends = self.wires.get(w.0 as usize)?.ends;
                let other = if ends[0] == Some(conn) {
                    ends[1]
                } else {
                    ends[0]
                }?;
                Some((other, self.conns.get(other.0 as usize)?.item))
            })
            .collect()
    }

    /// The wires from `from` to `to`: (wire item, `from` is the wire's
    /// first end).
    pub fn wires_between(&self, from: ConnId, to: ConnId) -> Vec<(EntityId, bool)> {
        let Some(c) = self.conns.get(from.0 as usize) else {
            return Vec::new();
        };
        c.wires
            .iter()
            .filter_map(|w| {
                let wire = self.wires.get(w.0 as usize)?;
                match wire.ends {
                    [Some(a), Some(b)] if a == from && b == to => Some((wire.id, true)),
                    [Some(a), Some(b)] if b == from && a == to => Some((wire.id, false)),
                    _ => None,
                }
            })
            .collect()
    }

    /// True when `conn` has at least one wire ("connected to something",
    /// `signals.md` §3.3; circuit-box links do not exist yet).
    pub fn has_wires(&self, conn: ConnId) -> bool {
        self.conns
            .get(conn.0 as usize)
            .is_some_and(|c| !c.wires.is_empty())
    }

    /// The two ends of wire item `id` (`None` for unknown wires).
    pub fn wire_ends(&self, id: EntityId) -> Option<[Option<ConnId>; 2]> {
        let w = self.wire_by_id.get(&id)?;
        self.wires.get(w.0 as usize).map(|w| w.ends)
    }

    /// True if item `id` is a registered wire.
    pub fn is_wire(&self, id: EntityId) -> bool {
        self.wire_by_id.contains_key(&id)
    }

    /// Wire item ids of a connection in wire-set order.
    pub fn connection_wire_ids(&self, conn: ConnId) -> Vec<EntityId> {
        let Some(c) = self.conns.get(conn.0 as usize) else {
            return Vec::new();
        };
        c.wires
            .iter()
            .filter_map(|w| self.wires.get(w.0 as usize).map(|w| w.id))
            .collect()
    }

    /// The connection holds `max_wires` wires or more.
    pub fn connection_full(&self, conn: ConnId) -> bool {
        self.conns
            .get(conn.0 as usize)
            .is_none_or(|c| c.wires.len() >= c.max_wires)
    }

    /// Disconnects every wire end on item `id`'s connections and marks it
    /// disabled (the item was removed). Returns the (wire, end) pairs that
    /// were disconnected.
    pub fn detach_item(&mut self, id: EntityId) -> Vec<(EntityId, usize)> {
        let Some(i) = self.item_index(id) else {
            return Vec::new();
        };
        let conns = self.items[i].connections.clone();
        let mut out = Vec::new();
        for c in conns {
            for wire in self.connection_wire_ids(c) {
                if let Some(ends) = self.wire_ends(wire) {
                    for (end, at) in ends.iter().enumerate() {
                        if *at == Some(c) && self.disconnect_wire(wire, end).is_ok() {
                            out.push((wire, end));
                        }
                    }
                }
            }
        }
        self.items[i].disabled = true;
        out
    }

    /// Drops the id → item mapping of a removed item, so an item that
    /// reuses the id later is not mistaken for it.
    pub fn forget_item(&mut self, id: EntityId) {
        self.item_by_id.remove(&id);
    }

    /// Game id of the item owning `conn`.
    pub fn connection_item(&self, conn: ConnId) -> Option<EntityId> {
        let c = self.conns.get(conn.0 as usize)?;
        self.items.get(c.item).map(|i| i.id)
    }

    /// How much the batteries wired directly to a device's power-in could
    /// give at once (§5.4).
    pub fn direct_battery_power(&mut self, device: usize) -> f32 {
        let Some(pin) = self.devices.get(device).and_then(|d| d.power_in) else {
            return 0.0;
        };
        let recipients = self.recipients(pin).to_vec();
        let mut sum = 0.0f32;
        for r in recipients {
            let Some(c) = self.conns.get(r.0 as usize) else {
                continue;
            };
            if !(c.is_power && c.is_output) {
                continue;
            }
            let Some(item) = self.items.get(c.item) else {
                continue;
            };
            if item.condition <= 0.0 {
                continue;
            }
            for &d in &item.devices {
                if let Some(Role::Battery(b)) = self.devices.get(d).map(|d| &d.role)
                    && !b.output_disabled
                {
                    sum += b.direct_output();
                }
            }
        }
        sum
    }

    /// The batteries wired directly to a device's power-in, whatever their
    /// state: device indices in recipient order.
    pub fn wired_batteries(&mut self, device: usize) -> Vec<usize> {
        let Some(pin) = self.devices.get(device).and_then(|d| d.power_in) else {
            return Vec::new();
        };
        let recipients = self.recipients(pin).to_vec();
        let mut out = Vec::new();
        for r in recipients {
            let Some(c) = self.conns.get(r.0 as usize) else {
                continue;
            };
            let Some(item) = self.items.get(c.item).filter(|_| c.is_power && c.is_output) else {
                continue;
            };
            for &d in &item.devices {
                if matches!(self.devices.get(d).map(|d| &d.role), Some(Role::Battery(_)))
                    && !out.contains(&d)
                {
                    out.push(d);
                }
            }
        }
        out
    }

    /// The batteries wired directly to a device's power-in whose item is
    /// intact and whose output is enabled (`turrets.md` §10.2): device
    /// indices in recipient order.
    pub fn direct_batteries(&mut self, device: usize) -> Vec<usize> {
        let Some(pin) = self.devices.get(device).and_then(|d| d.power_in) else {
            return Vec::new();
        };
        let recipients = self.recipients(pin).to_vec();
        let mut out = Vec::new();
        for r in recipients {
            let Some(c) = self.conns.get(r.0 as usize) else {
                continue;
            };
            if !(c.is_power && c.is_output) {
                continue;
            }
            let Some(item) = self.items.get(c.item) else {
                continue;
            };
            if item.condition <= 0.0 {
                continue;
            }
            for &d in &item.devices {
                if let Some(Role::Battery(b)) = self.devices.get(d).map(|d| &d.role)
                    && !b.output_disabled
                    && !out.contains(&d)
                {
                    out.push(d);
                }
            }
        }
        out
    }

    /// Read-only state of every powered component in powered-list order.
    pub fn snapshot(&self) -> Vec<PoweredSnapshot> {
        let view = self.view();
        self.devices
            .iter()
            .filter_map(|d| {
                let item = self.items.get(d.item)?;
                let power = match &d.role {
                    Role::Transfer(t) | Role::Distributor(t, _) => t.transfer_load,
                    Role::Relay(t, _) => t.transfer_load,
                    Role::Battery(b) => d.curr_consumption - b.current_output,
                    _ => d.curr_consumption,
                };
                Some(PoweredSnapshot {
                    id: item.id,
                    component: d.component,
                    kind: d.kind(),
                    voltage: d.voltage(&view),
                    min_voltage: d.min_voltage(),
                    power,
                    charge: match &d.role {
                        Role::Battery(b) => Some((b.charge(), b.effective_capacity())),
                        _ => None,
                    },
                })
            })
            .collect()
    }

    /// Re-reads item conditions; a value that crossed 0 since the last tick
    /// flags the item's power connections (`game-loop.md` §3.4) for writers
    /// that did not report the change.
    fn sync_conditions(
        &mut self,
        mut read: impl FnMut(Entity) -> Option<(f32, f32, (bool, bool))>,
    ) {
        for i in 0..self.items.len() {
            let Some((value, max, guard)) = read(self.items[i].entity) else {
                continue;
            };
            self.items[i].guard = guard;
            let was_alive = self.items[i].condition > 0.0;
            self.items[i].condition = value;
            self.items[i].max_condition = max;
            if was_alive != (value > 0.0) {
                self.flag_item(i);
            }
        }
    }

    /// Reports that item `id`'s condition crossed 0 (the setter's flagging,
    /// §3.5 row 4). `value` is the new condition.
    pub fn condition_changed(&mut self, id: EntityId, value: f32) {
        let Some(i) = self.item_index(id) else {
            return;
        };
        let was_alive = self.items[i].condition > 0.0;
        self.items[i].condition = value;
        if was_alive != (value > 0.0) {
            self.flag_item(i);
        }
    }
}

/// Registers the power solve in [`TickSet::Power`]. The power components'
/// part of the item update runs in the unified item loop
/// (`sim/items.rs`).
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(solve_power.in_set(TickSet::Power));
}

pub(crate) fn solve_power(
    mut net: ResMut<PowerNet>,
    conditions: Query<(&ItemCondition, Option<&super::repair::Durability>)>,
) {
    net.sync_conditions(|e| {
        conditions.get(e).ok().map(|(c, d)| {
            let guard = d.map_or((false, false), |d| (d.indestructible, d.invulnerable));
            (c.value, c.max, guard)
        })
    });
    net.solve(STEP);
}
