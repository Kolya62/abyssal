// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Grids: storage, the registry order, valid power links, flood fill, full
//! and incremental rebuilds, change flagging and wiring changes.
//! Rules: `docs/specs/power.md` §2.4–§2.5, §3.

use abyssal_core::collections::HashSet;

use super::slots::SlotList;
use super::{ConnId, GridIdx, PowerError, PowerNet, WireId};
use crate::EntityId;

/// A power grid (§2.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// Sequential id (ids have no influence on results, §2.4).
    pub id: u32,
    /// Member connections in flood-fill order.
    pub connections: Vec<ConnId>,
    /// Source groups by ascending priority, rebuilt every tick.
    pub(crate) sources: Vec<(i32, Vec<ConnId>)>,
    /// kW supplied this tick.
    pub power: f32,
    /// kW demanded this tick.
    pub load: f32,
    /// Power ÷ load (§4.6); kept between ticks.
    pub voltage: f32,
    slot: Option<usize>,
}

impl Grid {
    /// In the registry (not deleted).
    pub fn is_live(&self) -> bool {
        self.slot.is_some()
    }

    /// Registers `conn` as a source of priority `priority`.
    pub(crate) fn add_source(&mut self, priority: i32, conn: ConnId) {
        match self.sources.binary_search_by_key(&priority, |(p, _)| *p) {
            Ok(i) => self.sources[i].1.push(conn),
            Err(i) => self.sources.insert(i, (priority, vec![conn])),
        }
    }
}

/// Grid objects and the registry (§2.5). Deleted grids stay stored while a
/// connection still points at them (§3.4: members of a deleted grid keep
/// reading its frozen voltage).
#[derive(Debug, Default)]
pub struct Grids {
    arena: Vec<Option<Grid>>,
    free: Vec<usize>,
    registry: SlotList<GridIdx>,
    next_id: u32,
}

impl Grids {
    /// A new empty grid, not yet in the registry.
    fn create(&mut self) -> GridIdx {
        let grid = Grid {
            id: self.next_id,
            connections: Vec::new(),
            sources: Vec::new(),
            power: 0.0,
            load: 0.0,
            voltage: 0.0,
            slot: None,
        };
        self.next_id = self.next_id.wrapping_add(1);
        let index = match self.free.pop() {
            Some(i) => {
                self.arena[i] = Some(grid);
                i
            }
            None => {
                self.arena.push(Some(grid));
                self.arena.len() - 1
            }
        };
        GridIdx(index as u32)
    }

    /// The grid object.
    pub fn get(&self, g: GridIdx) -> Option<&Grid> {
        self.arena.get(g.0 as usize).and_then(Option::as_ref)
    }

    /// The grid object, mutable.
    pub fn get_mut(&mut self, g: GridIdx) -> Option<&mut Grid> {
        self.arena.get_mut(g.0 as usize).and_then(Option::as_mut)
    }

    fn insert(&mut self, g: GridIdx) {
        let slot = self.registry.insert(g);
        if let Some(grid) = self.get_mut(g) {
            grid.slot = Some(slot);
        }
    }

    /// Removes `g` from the registry; returns whether it was live.
    fn remove(&mut self, g: GridIdx) -> bool {
        let Some(slot) = self.get_mut(g).and_then(|grid| grid.slot.take()) else {
            return false;
        };
        self.registry.remove_slot(slot);
        true
    }

    /// True if `g` is in the registry.
    pub fn is_live(&self, g: GridIdx) -> bool {
        self.get(g).is_some_and(Grid::is_live)
    }

    /// Clears the registry (every grid becomes deleted).
    fn clear_registry(&mut self) {
        for g in self.registry.iter().collect::<Vec<_>>() {
            if let Some(grid) = self.get_mut(g) {
                grid.slot = None;
            }
        }
        self.registry.clear();
    }

    /// Live grids in registry order.
    pub fn live(&self) -> Vec<GridIdx> {
        self.registry.iter().collect()
    }

    /// Number of live grids.
    pub fn live_count(&self) -> usize {
        self.registry.len()
    }

    /// Frees deleted grids that nothing points at.
    fn sweep(&mut self, referenced: &HashSet<GridIdx>) {
        for i in 0..self.arena.len() {
            let g = GridIdx(i as u32);
            if self.arena[i].as_ref().is_some_and(|grid| !grid.is_live())
                && !referenced.contains(&g)
            {
                self.arena[i] = None;
                self.free.push(i);
            }
        }
    }
}

impl PowerNet {
    /// Recipients of `c` (§2.1), recomputed when its wires changed.
    pub(crate) fn recipients(&mut self, c: ConnId) -> &[ConnId] {
        let i = c.0 as usize;
        if self.conns[i].recipients_dirty {
            let list: Vec<ConnId> = self.conns[i]
                .wires
                .iter()
                .filter_map(|w| {
                    let ends = self.wires.get(w.0 as usize)?.ends;
                    if ends[0] == Some(c) { ends[1] } else { ends[0] }
                })
                .collect();
            self.conns[i].recipients = list;
            self.conns[i].recipients_dirty = false;
        }
        &self.conns[i].recipients
    }

    fn has_recipients(&mut self, c: ConnId) -> bool {
        !self.recipients(c).is_empty()
    }

    /// Valid power link between two wired connections (§3.1).
    pub(crate) fn valid_link(&self, a: ConnId, b: ConnId) -> bool {
        let (Some(ca), Some(cb)) = (self.conns.get(a.0 as usize), self.conns.get(b.0 as usize))
        else {
            return false;
        };
        if !ca.is_power || !cb.is_power {
            return false;
        }
        let (Some(ia), Some(ib)) = (self.items.get(ca.item), self.items.get(cb.item)) else {
            return false;
        };
        if !(ia.condition > 0.0 && ib.condition > 0.0) {
            return false;
        }
        // Rule 3 ("can transfer") is always true in vanilla: nothing can
        // change it, so there is no state for it.
        ia.joins_any || ib.joins_any || ca.is_output != cb.is_output
    }

    /// Flood fill from `start` into a new grid (§3.2); the caller inserts it.
    fn flood_fill(&mut self, start: ConnId) -> GridIdx {
        let g = self.grids.create();
        let mut stack = vec![start];
        while let Some(c) = stack.pop() {
            self.conns[c.0 as usize].grid = Some(g);
            if let Some(grid) = self.grids.get_mut(g) {
                grid.connections.push(c);
            }
            let recipients = self.recipients(c).to_vec();
            for r in recipients {
                let rg = self.conns[r.0 as usize].grid;
                if rg == Some(g) || rg.is_some_and(|x| self.grids.is_live(x)) {
                    continue;
                }
                if !self.valid_link(c, r) {
                    continue;
                }
                self.conns[r.0 as usize].grid = Some(g);
                stack.push(r);
            }
        }
        g
    }

    fn fill_and_insert(&mut self, start: ConnId) {
        let g = self.flood_fill(start);
        self.grids.insert(g);
    }

    /// Full rebuild (§3.3).
    pub(crate) fn full_rebuild(&mut self) {
        for d in 0..self.devices.len() {
            let dev = &self.devices[d];
            let conns: Vec<ConnId> = dev
                .power_in
                .iter()
                .chain(&dev.power_outs)
                .copied()
                .collect();
            for c in conns {
                self.conns[c.0 as usize].grid = None;
            }
        }
        self.grids.clear_registry();
        for d in 0..self.devices.len() {
            let item = self.devices[d].item;
            if self.items.get(item).is_none_or(|i| i.condition <= 0.0) {
                continue;
            }
            let pin = self.devices[d].power_in;
            let outs = self.devices[d].power_outs.clone();
            if let Some(pin) = pin
                && !outs.contains(&pin)
                && self.conns[pin.0 as usize].grid.is_none()
                && self.has_recipients(pin)
            {
                self.fill_and_insert(pin);
            }
            for o in outs {
                if self.conns[o.0 as usize].grid.is_none() && self.has_recipients(o) {
                    self.fill_and_insert(o);
                }
            }
        }
    }

    /// Incremental rebuild from the changed set (§3.4).
    pub(crate) fn incremental_rebuild(&mut self) {
        let changed: Vec<ConnId> = self.changed.iter().collect();
        for &c in &changed {
            if let Some(g) = self.conns[c.0 as usize].grid {
                self.grids.remove(g);
                self.conns[c.0 as usize].grid = None;
            }
        }
        for &c in &changed {
            let item = self.conns[c.0 as usize].item;
            if self.conns[c.0 as usize].grid.is_none()
                && self.has_recipients(c)
                && self.items.get(item).is_some_and(|i| i.condition > 0.0)
            {
                self.fill_and_insert(c);
            }
        }
    }

    /// Grid maintenance at the start of the solve (§4.1 phase 2).
    pub(crate) fn maintain(&mut self) {
        let rebuilt = if self.grids.live_count() == 0 {
            self.full_rebuild();
            true
        } else if !self.changed.is_empty() {
            self.incremental_rebuild();
            true
        } else {
            false
        };
        self.changed.clear();
        if rebuilt {
            let referenced: HashSet<GridIdx> = self.conns.iter().filter_map(|c| c.grid).collect();
            self.grids.sweep(&referenced);
        }
    }

    /// Adds a power connection to the changed set (non-power connections are
    /// never flagged, see `power.md` §16).
    pub(crate) fn flag(&mut self, c: ConnId) {
        if self.conns.get(c.0 as usize).is_some_and(|c| c.is_power) {
            self.changed.insert_unique(c);
        }
    }

    /// Flags every power connection of an item and their recipients (§3.5
    /// condition row).
    pub(crate) fn flag_item(&mut self, item: usize) {
        let conns = self.items[item].connections.clone();
        for c in conns {
            if !self.conns[c.0 as usize].is_power {
                continue;
            }
            self.flag(c);
            let recipients = self.recipients(c).to_vec();
            for r in recipients {
                self.flag(r);
            }
        }
    }

    /// Connections reachable from `c` through wires, continuing through
    /// connections of active, unbroken junction-box-like items: the
    /// signal pass-through set as far as power uses it (§7.5).
    fn pass_through(&mut self, c: ConnId) -> Vec<ConnId> {
        let mut seen = vec![c];
        let mut stack = vec![c];
        while let Some(x) = stack.pop() {
            let recipients = self.recipients(x).to_vec();
            for r in recipients {
                if seen.contains(&r) {
                    continue;
                }
                seen.push(r);
                if self.passes_signals(self.conns[r.0 as usize].item) {
                    stack.push(r);
                }
            }
        }
        seen.remove(0);
        seen
    }

    /// The item can forward signals through junction-box chains: condition
    /// above 0 and an active junction-box-like component (§7.5).
    pub(crate) fn passes_signals(&self, item: usize) -> bool {
        let Some(it) = self.items.get(item) else {
            return false;
        };
        it.condition > 0.0
            && it.devices.iter().any(|&d| {
                self.devices
                    .get(d)
                    .is_some_and(|d| d.is_transfer() && d.is_active())
            })
    }

    fn is_transfer_item(&self, item: usize) -> bool {
        self.items.get(item).is_some_and(|it| {
            it.devices
                .iter()
                .any(|&d| self.devices.get(d).is_some_and(|d| d.is_transfer()))
        })
    }

    /// Flags a connection and, for a junction-box-like item, its
    /// pass-through set (§3.5 wire rows).
    fn flag_wire_end(&mut self, c: ConnId) {
        self.flag(c);
        if self.is_transfer_item(self.conns[c.0 as usize].item) {
            for r in self.pass_through(c) {
                self.flag(r);
            }
        }
    }

    /// Flags every power connection of a junction-box-like item and their
    /// pass-through sets (§3.5 junction-box row).
    pub(crate) fn flag_transfer_item(&mut self, item: usize) {
        let conns = self.items[item].connections.clone();
        for c in conns {
            if self.conns[c.0 as usize].is_power {
                self.flag(c);
                for r in self.pass_through(c) {
                    self.flag(r);
                }
            }
        }
    }

    fn mark_recipients_dirty(&mut self, wire: WireId) {
        if let Some(w) = self.wires.get(wire.0 as usize) {
            for c in w.ends.into_iter().flatten() {
                self.conns[c.0 as usize].recipients_dirty = true;
            }
        }
    }

    /// Attaches end `end` of a wire to connection `c` without any grid
    /// bookkeeping (loading, §6.2 of `submarine-format.md`).
    pub(crate) fn attach(&mut self, wire: WireId, end: usize, c: ConnId) -> bool {
        let conn = &mut self.conns[c.0 as usize];
        if !conn.wires.insert_unique(wire) {
            return false;
        }
        if let Some(w) = self.wires.get_mut(wire.0 as usize) {
            w.ends[end] = Some(c);
        }
        self.mark_recipients_dirty(wire);
        true
    }

    fn wire_index(&self, wire: EntityId) -> Result<WireId, PowerError> {
        self.wire_by_id
            .get(&wire)
            .copied()
            .ok_or(PowerError::NoWire(wire))
    }

    /// Connects end `end` (0 or 1) of `wire` to connection `index` of item
    /// `item`, with the immediate grid bookkeeping of §3.5 row 1. An end that
    /// is already connected is disconnected first.
    pub fn connect_wire(
        &mut self,
        wire: EntityId,
        end: usize,
        item: EntityId,
        index: usize,
    ) -> Result<(), PowerError> {
        if end > 1 {
            return Err(PowerError::BadEnd(end));
        }
        let w = self.wire_index(wire)?;
        let c = self
            .connection_id(item, index)
            .ok_or(PowerError::NoConnection(item, index))?;
        if self.wires[w.0 as usize].ends[end] == Some(c) {
            return Ok(());
        }
        let conn = &self.conns[c.0 as usize];
        if conn.wires.len() >= conn.max_wires {
            return Err(PowerError::Full);
        }
        if self.wires[w.0 as usize].ends[end].is_some() {
            self.disconnect_wire(wire, end)?;
        }
        self.attach(w, end, c);
        let other = self.wires[w.0 as usize].ends[1 - end];
        if let Some(o) = other {
            if self.valid_link(c, o) {
                let (gc, go) = (self.conns[c.0 as usize].grid, self.conns[o.0 as usize].grid);
                match (gc, go) {
                    (None, Some(g)) => self.join(c, g),
                    (Some(g), None) => self.join(o, g),
                    _ => {}
                }
            }
            self.flag_wire_end(c);
            self.flag_wire_end(o);
        } else {
            self.flag_wire_end(c);
        }
        Ok(())
    }

    fn join(&mut self, c: ConnId, g: GridIdx) {
        self.conns[c.0 as usize].grid = Some(g);
        if let Some(grid) = self.grids.get_mut(g) {
            grid.connections.push(c);
        }
    }

    /// `c` leaves its grid; an emptied grid is deleted from the registry.
    fn leave(&mut self, c: ConnId) {
        let Some(g) = self.conns[c.0 as usize].grid.take() else {
            return;
        };
        if let Some(grid) = self.grids.get_mut(g) {
            grid.connections.retain(|&x| x != c);
            if grid.connections.is_empty() {
                self.grids.remove(g);
            }
        }
    }

    /// Disconnects end `end` of `wire`, with the immediate grid bookkeeping
    /// of §3.5 row 2 (using the recipient lists as last computed).
    pub fn disconnect_wire(&mut self, wire: EntityId, end: usize) -> Result<(), PowerError> {
        if end > 1 {
            return Err(PowerError::BadEnd(end));
        }
        let w = self.wire_index(wire)?;
        let Some(this) = self.wires[w.0 as usize].ends[end] else {
            return Ok(());
        };
        let other = self.wires[w.0 as usize].ends[1 - end];
        if let Some(o) = other {
            let (ct, co) = (&self.conns[this.0 as usize], &self.conns[o.0 as usize]);
            if ct.is_power && co.is_power && ct.grid.is_some() {
                let (nt, no) = (ct.recipients.len(), co.recipients.len());
                match (nt > 1, no > 1) {
                    (true, true) => {}
                    (true, false) => self.leave(o),
                    (false, true) => self.leave(this),
                    (false, false) => {
                        if let Some(g) = self.conns[this.0 as usize].grid
                            && self.grids.get(g).is_some_and(|g| g.connections.len() == 2)
                        {
                            self.grids.remove(g);
                            self.conns[this.0 as usize].grid = None;
                            self.conns[o.0 as usize].grid = None;
                        }
                    }
                }
            }
        }
        self.mark_recipients_dirty(w);
        self.conns[this.0 as usize].wires.remove(w);
        self.wires[w.0 as usize].ends[end] = None;
        self.flag_wire_end(this);
        if let Some(o) = other {
            self.flag_wire_end(o);
        }
        Ok(())
    }
}
