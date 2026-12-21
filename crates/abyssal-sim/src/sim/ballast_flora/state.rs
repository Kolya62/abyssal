// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The flora's state machine: grow idle, grow to target and the defence
//! state.
//!
//! Rules: `docs/specs/ballast-flora.md` §6 (mechanics, grow idle, grow to
//! target), §10.8 (growth speed), §11 (defence).
//!
//! The grow-idle update can start a pursuit from inside its own update. As
//! in the original, the rest of that update (ignore list, timer reset)
//! still runs on the idle state, which becomes the "last" state: the
//! pursuit is entered when the update returns.

use abyssal_core::random;
use bevy_ecs::prelude::{Entity, World};

use super::targets::{self, Scan};
use super::{DT, Flora, SIDES, origin, rng};
use crate::sim::doors::DoorState;
use crate::sim::machines::PumpState;
use crate::sim::power::PowerNet;
use crate::sim::water::{GapState, HullState};

// Matches original behaviour: growth timer reset, failure limit and the
// defence timings (§6.2, §11).
const GROW_INTERVAL: f32 = 5.0;
const MAX_FAILED: i32 = 8;
const DEFENCE_TIME: f32 = 10.0;
const DROWN_FILL: f32 = 95.0;

/// Status of a state (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Running,
    Terminate,
    ReturnToLast,
}

/// One state of the machine.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum State {
    /// §6.2.
    GrowIdle {
        /// Growth timer.
        timer: f32,
    },
    /// §6.3.
    GrowToTarget {
        timer: f32,
        target: Entity,
        branches: Vec<usize>,
        finished: bool,
    },
    /// §11.2.
    Defend(Defend),
}

/// The defence state (§11.2).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Defend {
    branch: usize,
    pumps: Vec<Entity>,
    doors: Vec<Entity>,
    attacker: Option<Entity>,
    timer: f32,
    targets: Vec<Entity>,
    jammed: Vec<Entity>,
    drowning: bool,
    filled: bool,
    finished: bool,
}

impl State {
    /// Debug name.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::GrowIdle { .. } => "GrowIdle",
            Self::GrowToTarget { .. } => "GrowToTarget",
            Self::Defend(_) => "DefendWithPump",
        }
    }

    fn status(&self, world: &World, f: &Flora) -> Status {
        match self {
            Self::GrowIdle { .. } => Status::Running,
            Self::GrowToTarget { finished, .. } => {
                if *finished {
                    Status::Terminate
                } else {
                    Status::Running
                }
            }
            Self::Defend(d) => {
                let hull = f.arena[d.branch].hull;
                if d.finished || hull.is_none_or(|h| world.get_entity(h).is_err()) || d.timer < 0.0
                {
                    Status::ReturnToLast
                } else {
                    Status::Running
                }
            }
        }
    }

    /// Enter; returns true when the enter itself entered another state
    /// (which the outer entry then discards, §6.1).
    fn enter(&mut self, world: &mut World, f: &mut Flora) -> bool {
        match self {
            Self::GrowIdle { .. } => {
                let list = f.list.clone();
                for i in list {
                    if !f.arena[i].can_grow_more() {
                        continue;
                    }
                    if let Scan::Pursue(_) = targets::scan(world, f, i) {
                        // The nested grow-to-target enter does nothing.
                        return true;
                    }
                }
                false
            }
            Self::GrowToTarget { .. } => false,
            Self::Defend(d) => {
                d.enter(world, f);
                false
            }
        }
    }

    fn exit(&mut self, world: &mut World) {
        if let Self::Defend(d) = self {
            d.exit(world);
        }
    }
}

/// §6.1: enters `s`.
pub(super) fn enter(world: &mut World, f: &mut Flora, mut s: State) {
    f.last = f.current.take();
    if let Some(l) = f.last.as_mut() {
        l.exit(world);
    }
    if s.enter(world, f) {
        // The nested entry ran with no current state: "last" became none.
        f.last = None;
    }
    f.current = Some(s);
}

/// §6.1 machine update (§5 step 7).
pub(super) fn update_machine(world: &mut World, f: &mut Flora) {
    let Some(mut s) = f.current.take() else {
        enter(world, f, State::GrowIdle { timer: 0.0 });
        return;
    };
    let pursuit = update_state(world, f, &mut s);
    f.current = Some(s);
    if let Some((target, starter)) = pursuit {
        enter(
            world,
            f,
            State::GrowToTarget {
                timer: 0.0,
                target,
                branches: vec![starter],
                finished: false,
            },
        );
    }
    let status = match f.current.as_ref() {
        Some(s) => s.status(world, f),
        None => return,
    };
    match status {
        Status::Running => {}
        Status::ReturnToLast
            if f.last
                .as_ref()
                .is_some_and(|l| l.status(world, f) == Status::Running) =>
        {
            if let Some(l) = f.last.take() {
                enter(world, f, l);
            }
        }
        _ => enter(world, f, State::GrowIdle { timer: 0.0 }),
    }
}

/// Growth speed (§10.8): the timer step, spending stored power.
fn growth_step(f: &mut Flora) -> f32 {
    let anger = f.props.anger();
    let load = f.props.power_requirement * anger * DT;
    let stored = f.props.available_power();
    if stored > load {
        f.props.set_available_power(stored - load);
        anger * 2.0 * DT
    } else {
        DT
    }
}

/// Updates the current state; returns a pursuit the grow-idle update
/// started (target, starter branch).
fn update_state(world: &mut World, f: &mut Flora, s: &mut State) -> Option<(Entity, usize)> {
    match s {
        State::GrowIdle { timer } => {
            if *timer > 0.0 {
                *timer -= growth_step(f);
                return None;
            }
            let pursuit = grow_idle(world, f);
            targets::advance_ignore(f);
            *timer = if f.growth_warps > 0 {
                0.0
            } else {
                GROW_INTERVAL
            };
            pursuit
        }
        State::GrowToTarget {
            timer,
            target,
            branches,
            finished,
        } => {
            if *timer > 0.0 {
                *timer -= growth_step(f);
                return None;
            }
            grow_to_target(world, f, *target, branches, finished);
            targets::advance_ignore(f);
            *timer = if f.growth_warps > 0 {
                0.0
            } else {
                GROW_INTERVAL
            };
            None
        }
        State::Defend(d) => {
            d.update(world, f);
            None
        }
    }
}

/// §6.2 grow (idle version).
fn grow_idle(world: &mut World, f: &mut Flora) -> Option<(Entity, usize)> {
    let candidates: Vec<usize> = f
        .list
        .iter()
        .copied()
        .filter(|&i| {
            let b = &f.arena[i];
            !b.disconnected && b.failed <= MAX_FAILED && b.can_grow_more()
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let weights: Vec<f32> = candidates
        .iter()
        .map(|&i| f.arena[i].depth as f32)
        .collect();
    let pick = random::weighted_index(rng(world), &weights)?;
    let parent = candidates[pick];
    let occupied = f.arena[parent].occupied();
    let free: Vec<u8> = SIDES
        .iter()
        .copied()
        .filter(|s| occupied & s == 0)
        .collect();
    let n = i32::try_from(free.len()).unwrap_or(0);
    let k = random::range_i32(rng(world), 0, n);
    let side = usize::try_from(k)
        .ok()
        .and_then(|k| free.get(k).copied())
        .unwrap_or(0);
    super::growth::grow(world, f, parent, side, false, None);
    match targets::scan(world, f, parent) {
        Scan::Pursue(item) => Some((item, parent)),
        Scan::Nothing => None,
    }
}

/// §6.3 grow (pursuit version).
fn grow_to_target(
    world: &mut World,
    f: &mut Flora,
    target: Entity,
    branches: &mut Vec<usize>,
    finished: &mut bool,
) {
    if branches.iter().any(|&b| f.arena[b].removed) {
        targets::ignore(f, target, 10);
        *finished = true;
        return;
    }
    if world.get_entity(target).is_err() {
        *finished = true;
        return;
    }
    let target_world = crate::sim::effects::item_world_position(world, target);
    let mut any = false;
    let list = branches.clone();
    for b in list {
        let (pos, ok) = {
            let br = &f.arena[b];
            (
                br.position,
                br.failed <= MAX_FAILED && !br.disconnected && br.can_grow_more(),
            )
        };
        if !ok {
            continue;
        }
        let o = origin(world, f);
        let w = o.world_of(pos);
        let dx = (w[0] - target_world[0]) as i32;
        let dy = (w[1] - target_world[1]) as i32;
        let side = if dx.abs() > dy.abs() {
            if dx > 0 { super::LEFT } else { super::RIGHT }
        } else if dy > 0 {
            super::BOTTOM
        } else {
            super::TOP
        };
        if f.arena[b].occupied() & side != 0 {
            continue;
        }
        let Some(new) = super::growth::grow(world, f, b, side, false, None) else {
            continue;
        };
        any = true;
        branches.push(new);
        if targets::contains(world, f, new, target) {
            targets::claim(world, f, target, Some(new));
            *finished = true;
            return;
        }
    }
    if !any {
        targets::ignore(f, target, 1);
        *finished = true;
    }
}

/// §11.1: a fire hit may start the defence.
pub(super) fn defence_check(
    world: &mut World,
    f: &mut Flora,
    branch: usize,
    attacker: Option<Entity>,
) {
    if f.defence_cooldown > 0.0 {
        return;
    }
    if matches!(f.current, Some(State::Defend(_))) {
        f.defence_cooldown = 10.0;
        return;
    }
    let mut pumps = Vec::new();
    let mut doors = Vec::new();
    for &item in &f.claimed {
        if world.get::<PumpState>(item).is_some() {
            pumps.push(item);
        }
        if world.get::<DoorState>(item).is_some() {
            doors.push(item);
        }
    }
    let d = Defend {
        branch,
        pumps,
        doors,
        attacker,
        timer: DEFENCE_TIME,
        targets: Vec::new(),
        jammed: Vec::new(),
        drowning: false,
        filled: false,
        finished: false,
    };
    enter(world, f, State::Defend(d));
    f.defence_cooldown = 180.0;
}

/// Drives a pump: target level 100 if it has one, else flow 100 %.
fn drive(world: &mut World, pump: Entity) {
    if let Some(mut p) = world.get_mut::<PumpState>(pump) {
        if p.target_level.is_some() {
            p.target_level = Some(100.0);
        } else {
            p.set_flow(100.0);
        }
    }
}

fn pump_powered(world: &World, pump: Entity) -> bool {
    let (Some(p), Some(id)) = (world.get::<PumpState>(pump), super::gid(world, pump)) else {
        return false;
    };
    let Some(net) = world.get_resource::<PowerNet>() else {
        return false;
    };
    net.device_of(id, p.component)
        .is_some_and(|d| d.is_active() && net.has_power(d))
}

impl Defend {
    fn enter(&mut self, world: &mut World, f: &Flora) {
        let hull = f.arena[self.branch].hull;
        self.targets.clear();
        for &p in &self.pumps {
            if world.get::<PumpState>(p).and_then(|s| s.hull) == hull && hull.is_some() {
                self.targets.push(p);
            }
        }
        for &p in &self.targets.clone() {
            drive(world, p);
            if let Some(mut s) = world.get_mut::<PumpState>(p) {
                s.hijacked = true;
            }
        }
        if self.targets.is_empty() || !self.targets.iter().any(|&p| pump_powered(world, p)) {
            self.finished = true;
            return;
        }
        let Some(h) = hull else { return };
        let Some(attacker) = self.attacker else {
            return;
        };
        let attacker_hull = world
            .get::<crate::sim::characters::Ragdoll>(attacker)
            .and_then(|rd| rd.hull);
        if attacker_hull != Some(h) {
            return;
        }
        for &door in &self.doors.clone() {
            let gap = world.get::<DoorState>(door).and_then(|d| d.gap);
            let links = gap
                .and_then(|g| world.get::<GapState>(g))
                .is_some_and(|g| g.links.contains(&h));
            if !links {
                continue;
            }
            if let Some(mut d) = world.get_mut::<DoorState>(door) {
                d.set_state(false);
                d.jammed = true;
            }
            self.jammed.push(door);
        }
        self.drowning = true;
    }

    fn update(&mut self, world: &mut World, f: &Flora) {
        for &p in &self.targets.clone() {
            drive(world, p);
        }
        if self.drowning && !self.filled {
            let hull = f.arena[self.branch].hull;
            let full = hull
                .and_then(|h| world.get::<HullState>(h))
                .is_none_or(|h| h.water_percentage() >= DROWN_FILL);
            if full {
                self.filled = true;
                self.timer += DEFENCE_TIME;
            }
        }
        self.timer -= DT;
    }

    fn exit(&mut self, world: &mut World) {
        for &p in &self.targets {
            if let Some(mut s) = world.get_mut::<PumpState>(p) {
                s.hijacked = false;
            }
        }
        for &d in &self.jammed {
            if let Some(mut s) = world.get_mut::<DoorState>(d) {
                s.jammed = false;
            }
        }
    }
}

/// Calls the current state's exit (kill, §13.3).
pub(super) fn exit_current(world: &mut World, f: &mut Flora) {
    if let Some(s) = f.current.as_mut() {
        s.exit(world);
    }
}
