// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Signals: the signal record, sending from a connection, the wire walk,
//! synchronous delivery, loop guards, deferred delivery, junction-box
//! pass-through and wireless transmission; plus the signal item
//! components.
//! Rules: `docs/specs/signals.md`, `docs/specs/signal-components.md`
//! (order: `docs/specs/game-loop.md` §3.3, §6.3).
//!
//! The wiring graph is the [`PowerNet`]'s (items, connections and wire sets
//! in their original orders). Delivery is a plain recursive call chain over
//! `&mut World`: a component's handler or update computes what it sends
//! while it holds its own state, releases it, and only then sends, so a
//! receiver can be re-entered by its own outputs as in the original.
//! Per-item state that the guards read (recipient trails, deferred sets)
//! lives in the [`SignalBus`] resource, indexed by the item's index in the
//! power net.

mod api;
pub mod generic;
pub(crate) mod interface_effects;
pub mod logic;
pub mod panels;
pub mod sensors;
pub mod text;
pub mod wifi;

use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::TickSet;
use super::items;
use super::power::{ConnId, PowerNet};
use crate::EntityId;

// Matches original behaviour: loop guard constants (signals.md §16).
const DUPLICATE_GUARD_STEPS: i32 = 5;
const DUPLICATE_GUARD_HITS: usize = 2;
const CHAIN_LIMIT: i32 = 10;

/// A signal (§2): a text value plus the facts that travel with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// The payload.
    pub value: String,
    /// Item sends in the current synchronous chain (§8.1).
    pub step: i32,
    /// The character responsible, if any.
    pub sender: Option<Entity>,
    /// The item where the chain started (index in the power net).
    pub source: Option<usize>,
    /// Unused by vanilla behaviour; kept for equality.
    pub power: f32,
    /// Wireless strength (§11.4).
    pub strength: f32,
    /// Game time at creation (filled on the first send when negative).
    pub created: f64,
}

impl Signal {
    /// A fresh signal: step count 0, no sender, no source yet, strength 1.
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            step: 0,
            sender: None,
            source: None,
            power: 0.0,
            strength: 1.0,
            created: -1.0,
        }
    }

    /// A fresh signal with a sender.
    pub fn from_sender(value: impl Into<String>, sender: Option<Entity>) -> Self {
        Self {
            sender,
            ..Self::new(value)
        }
    }

    /// This record with another value (forwarding: steps, sender, source
    /// and strength are carried along).
    pub fn with_value(&self, value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            ..self.clone()
        }
    }

    /// True when the value counts as "on" for most inputs (§7.2).
    pub fn is_true(&self) -> bool {
        self.value != "0"
    }

    /// The signal equality of §2 (mods): value (ordinal), step count,
    /// sender and source equal, power and strength nearly equal (§2.1);
    /// the creation time is not compared. The deferred sets use the
    /// structural `==` instead, which does compare it (§8.3).
    pub fn equals(&self, other: &Self) -> bool {
        self.value == other.value
            && self.step == other.step
            && self.sender == other.sender
            && self.source == other.source
            && logic::nearly_equal(self.power, other.power)
            && logic::nearly_equal(self.strength, other.strength)
    }
}

/// One walk of a connection, recorded when the log is on (test harness of
/// `signal-components.md` §27).
#[derive(Debug, Clone, PartialEq)]
pub struct SentSignal {
    /// Tick during which it was sent (ticks run before this one).
    pub tick: u64,
    /// Sending item.
    pub item: EntityId,
    /// Sending connection.
    pub connection: String,
    /// Value.
    pub value: String,
    /// Step count after the send's increment (0 for deferred deliveries).
    pub step: i32,
    /// Source item.
    pub source: Option<EntityId>,
    /// Delivered by the deferred stage.
    pub deferred: bool,
}

/// Counters for diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SignalStats {
    /// Connection walks (sends that passed the guards, deferred ones too).
    pub sends: u64,
    /// Deliveries into an item's components.
    pub deliveries: u64,
    /// Sends deferred by the chain limit.
    pub deferred: u64,
    /// Sends dropped by the duplicate guard or the deferred-set rule.
    pub dropped: u64,
}

/// A deferred delivery waiting for the deferred stage (§8.3).
#[derive(Debug, Clone)]
struct Pending {
    item: usize,
    conn: ConnId,
    signal: Signal,
    /// Ran up to its first yield.
    yielded: bool,
}

/// Signal state that is not owned by one component (§8): recipient trails
/// and deferred sets per item, the deferred queue, and diagnostics.
#[derive(Resource, Debug, Default)]
pub struct SignalBus {
    trails: Vec<Vec<ConnId>>,
    deferred_sets: Vec<Vec<(Signal, ConnId)>>,
    pending: Vec<Pending>,
    in_deferred_stage: bool,
    /// Game time of the current tick (s).
    pub time: f64,
    /// Ticks run before the current one.
    pub tick: u64,
    /// Totals since the simulation started.
    pub stats: SignalStats,
    /// Every walk, when enabled (`Some`).
    pub log: Option<Vec<SentSignal>>,
    /// Wifi components in creation order: (item entity, logic slot, item
    /// index in the power net) (§11.2).
    pub wifi: Vec<(Entity, usize, usize)>,
    /// The last signal each wire carried, for the client's debug wiring
    /// view (`wiring.md` §5.9, §7.10): wire item → signal.
    pub wire_signals: abyssal_core::collections::HashMap<EntityId, WireSignal>,
}

/// The last signal a wire carried (`wiring.md` §7.10 signal dots).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WireSignal {
    /// Game time it was sent (s).
    pub time: f64,
    /// Its value.
    pub value: String,
    /// It went from end 0 to end 1.
    pub from_first_end: bool,
}

impl SignalBus {
    /// A bus for `items` power-net items.
    pub fn new(items: usize) -> Self {
        Self {
            trails: vec![Vec::new(); items],
            deferred_sets: vec![Vec::new(); items],
            ..Self::default()
        }
    }

    /// The recipient trail of item `item` (§8.2).
    pub fn trail(&self, item: usize) -> &[ConnId] {
        self.trails.get(item).map_or(&[], Vec::as_slice)
    }

    fn trail_mut(&mut self, item: usize) -> &mut Vec<ConnId> {
        if self.trails.len() <= item {
            self.trails.resize(item + 1, Vec::new());
        }
        &mut self.trails[item]
    }

    /// Number of deliveries waiting for the deferred stage.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// §8.3 steps 2–3.
    fn defer(&mut self, item: usize, conn: ConnId, signal: Signal) {
        if self.deferred_sets.len() <= item {
            self.deferred_sets.resize(item + 1, Vec::new());
        }
        let set = &mut self.deferred_sets[item];
        let duplicate = set.iter().any(|(s, c)| {
            *c == conn
                && s.source == signal.source
                && s.value == signal.value
                && s.sender == signal.sender
        });
        if duplicate {
            self.stats.dropped += 1;
            return;
        }
        set.push((signal.clone(), conn));
        self.stats.deferred += 1;
        self.pending.push(Pending {
            item,
            conn,
            signal,
            // A coroutine started inside the deferred stage has already run
            // up to its first yield in that same pass (game-loop.md §1.6).
            yielded: self.in_deferred_stage,
        });
    }
}

/// Sends `signal` from item `item`'s connection named `name` (§5.1): the
/// first connection with that exact name; nothing happens without one.
pub fn send_named(world: &mut World, item: usize, name: &str, mut signal: Signal) {
    let Some(conn) = world
        .resource::<PowerNet>()
        .item_connection_named(item, name)
    else {
        return;
    };
    if signal.source.is_none() {
        signal.source = Some(item);
    }
    send(world, item, conn, signal);
}

/// Sends `signal` from item `item` through connection `conn` (§5.2): trail
/// clearing, step count, duplicate guard, chain limit, then the walk.
pub fn send(world: &mut World, item: usize, conn: ConnId, mut signal: Signal) {
    {
        let mut bus = world.resource_mut::<SignalBus>();
        bus.trail_mut(item).clear();
        signal.step += 1;
        if signal.step > DUPLICATE_GUARD_STEPS
            && let Some(source) = signal.source
        {
            let hits = bus.trail(source).iter().filter(|&&c| c == conn).count();
            if hits > DUPLICATE_GUARD_HITS {
                bus.stats.dropped += 1;
                return;
            }
        }
        if signal.step > CHAIN_LIMIT {
            signal.step = 0;
            bus.defer(item, conn, signal);
            return;
        }
        if signal.created < 0.0 {
            signal.created = bus.time;
        }
    }
    // Sender-side connection effects (§5.2 step 6).
    if !signal.value.is_empty() && signal.value != "0" {
        crate::sim::effects::connection_effects(world, item, conn, true);
    }
    if signal.source.is_none() {
        signal.source = Some(item);
    }
    walk(world, conn, &signal, false);
}

/// The wire walk of §6: every far end in wire-set order, depth-first.
fn walk(world: &mut World, conn: ConnId, signal: &Signal, deferred: bool) {
    let (owner, ends, entry) = {
        let net = world.resource::<PowerNet>();
        let owner = net.connection_owner(conn);
        let ends = net.far_ends(conn);
        let entry = world.resource::<SignalBus>().log.is_some().then(|| {
            (
                owner.and_then(|o| net.items().get(o)).map(|i| i.id),
                net.connections()
                    .get(conn.0 as usize)
                    .map(|c| c.name.clone())
                    .unwrap_or_default(),
                signal.source.and_then(|s| net.items().get(s)).map(|i| i.id),
            )
        });
        (owner, ends, entry)
    };
    {
        let mut bus = world.resource_mut::<SignalBus>();
        bus.stats.sends += 1;
        let tick = bus.tick;
        if let Some((Some(item), connection, source)) = entry
            && let Some(log) = bus.log.as_mut()
        {
            log.push(SentSignal {
                tick,
                item,
                connection,
                value: signal.value.clone(),
                step: signal.step,
                source,
                deferred,
            });
        }
    }
    for (r, r_item) in ends {
        if Some(r_item) == owner {
            continue;
        }
        if let Some(source) = signal.source {
            let mut bus = world.resource_mut::<SignalBus>();
            let trail = bus.trail_mut(source);
            if trail.last() == Some(&r) {
                continue;
            }
            trail.push(r);
        }
        // The wires to that recipient remember the signal (client debug
        // wiring, `wiring.md` §7.10).
        let wires = world.resource::<PowerNet>().wires_between(conn, r);
        {
            let mut bus = world.resource_mut::<SignalBus>();
            let time = bus.time;
            for (wire, from_first_end) in wires {
                let last = bus.wire_signals.entry(wire).or_default();
                last.time = time;
                // Keeps its buffer: wires carry signals every tick.
                last.value.clone_from(&signal.value);
                last.from_first_end = from_first_end;
            }
        }
        items::deliver(world, r_item, r, signal, false);
    }
    // Circuit-box links after the wires (§6 step 3, §10).
    super::wiring::circuit_box::walk_links(world, conn, signal);
}

/// The reachability set of a junction-box connection (§9.2): the
/// connection, then a depth-first walk over recipients with condition > 0,
/// continuing through items that pass signals.
fn reach_set(net: &PowerNet, start: ConnId) -> Vec<(ConnId, usize)> {
    fn visit(net: &PowerNet, c: ConnId, set: &mut Vec<(ConnId, usize)>) {
        for (r, item) in net.far_ends(c) {
            if set.iter().any(|(x, _)| *x == r) {
                continue;
            }
            if net.items().get(item).is_none_or(|i| i.condition <= 0.0) {
                continue;
            }
            set.push((r, item));
            if net.passes_signals(item) {
                visit(net, r, set);
            }
        }
    }
    let Some(owner) = net.connection_owner(start) else {
        return Vec::new();
    };
    let mut set = vec![(start, owner)];
    visit(net, start, &mut set);
    set
}

/// Junction-box pass-through (§9.3) of a signal delivered into connection
/// `conn` of the box `item`.
pub(crate) fn junction_pass_through(world: &mut World, item: usize, conn: ConnId, signal: &Signal) {
    let set = {
        let net = world.resource::<PowerNet>();
        let ok = net.items().get(item).is_some_and(|i| i.condition > 0.0)
            && net
                .connections()
                .get(conn.0 as usize)
                .is_some_and(|c| !c.is_power && c.name.starts_with("signal"));
        if !ok {
            return;
        }
        reach_set(net, conn)
    };
    for (x, x_item) in set {
        if x_item == item || Some(x_item) == signal.source {
            continue;
        }
        if let Some(source) = signal.source {
            world.resource_mut::<SignalBus>().trail_mut(source).push(x);
        }
        // Receiver-side connection effects (delta time 1) need status
        // effects, which do not exist yet.
        items::deliver(world, x_item, x, signal, true);
    }
}

/// The deferred stage (§8.3, `game-loop.md` §1.6): coroutines that have
/// yielded once deliver directly over their connection.
pub(crate) fn run_deferred(world: &mut World) {
    let pending = {
        let mut bus = world.resource_mut::<SignalBus>();
        bus.in_deferred_stage = true;
        std::mem::take(&mut bus.pending)
    };
    let mut waiting = Vec::new();
    for p in pending {
        if !p.yielded {
            waiting.push(Pending { yielded: true, ..p });
            continue;
        }
        {
            let mut bus = world.resource_mut::<SignalBus>();
            if let Some(set) = bus.deferred_sets.get_mut(p.item)
                && let Some(k) = set.iter().position(|(s, c)| *c == p.conn && *s == p.signal)
            {
                set.remove(k);
            }
        }
        walk(world, p.conn, &p.signal, true);
    }
    let mut bus = world.resource_mut::<SignalBus>();
    let started = std::mem::take(&mut bus.pending);
    waiting.extend(started);
    bus.pending = waiting;
    bus.in_deferred_stage = false;
}

/// Registers the deferred stage.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(run_deferred.in_set(TickSet::Deferred));
}
