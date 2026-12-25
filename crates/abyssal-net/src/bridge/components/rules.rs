// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! When a server tells its clients the state of a component.
//!
//! Rules: `docs/specs/net-client-simulation.md`, "Item components" §2.

use abyssal_sim::{EntityId, Simulation};

use super::{component_parts, read::Reader};
use crate::codec::Quant;
use crate::item_events::*;

/// A client keeps its player's own change of a component for so long before it takes the server's
/// word for it again (s).
pub const CORRECTION_DELAY: f64 = 1.0;

/// How urgent the difference between what was told and what is now is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Urgency {
    /// There is none that clients have to hear of.
    #[default]
    Same,
    /// It is told when the value has settled ([`quiet_time`]).
    Settled,
    /// It is told, but not sooner than [`min_interval`] after the last time.
    Soon,
    /// It is told at once.
    Now,
}

/// Whether the server must create an event: `now` differs from what it `told` in a way that clients
/// have to hear of, at once or when [`min_interval`] and [`quiet_time`] are over.
#[must_use]
pub fn differs(kind: &ComponentKind, told: &ComponentState, now: &ComponentState) -> bool {
    urgency(kind, told, now) != Urgency::Same
}

/// Seconds between two events of a component whose change is not urgent.
#[must_use]
pub fn min_interval(kind: &ComponentKind) -> f64 {
    use ComponentKind as K;
    match kind {
        K::Steering | K::Sonar | K::TurretControlPanel => 0.1,
        K::Turret => 0.25,
        K::Reactor | K::SingularityReactor => 0.5,
        K::Pump
        | K::Engine
        | K::PowerDistributor { .. }
        | K::CustomInterface(_)
        | K::Planter
        | K::Growable { .. }
        | K::InfestableVent
        | K::Singularity => 1.0,
        _ => 0.0,
    }
}

/// Seconds a value must stay the same before it is told, for the values that flicker.
#[must_use]
pub fn quiet_time(kind: &ComponentKind) -> f64 {
    use ComponentKind as K;
    match kind {
        K::LightComponent | K::MemoryComponent | K::ConnectionSelector => 0.5,
        K::ItemLabel | K::LevelResource | K::Scanner => 0.1,
        _ => 0.0,
    }
}

/// Seconds after which the state is told again though nothing has changed.
#[must_use]
pub fn refresh_interval(kind: &ComponentKind) -> Option<f64> {
    match kind {
        ComponentKind::Pump => Some(5.0),
        ComponentKind::Reactor | ComponentKind::SingularityReactor => Some(10.5),
        _ => None,
    }
}

/// Whether a client holds the server's word for the component back for [`CORRECTION_DELAY`] after
/// its player has changed it.
#[must_use]
pub fn holds_back(kind: &ComponentKind) -> bool {
    use ComponentKind as K;
    matches!(
        kind,
        K::Engine
            | K::Pump
            | K::Steering
            | K::Sonar
            | K::Reactor
            | K::SingularityReactor
            | K::PowerContainer
            | K::PowerDistributor { .. }
            | K::Planter
            | K::CustomInterface(_)
            | K::TurretControlPanel
    )
}

/// The step a quantized value takes on the wire.
fn steps<const MIN: i32, const MAX: i32, const BITS: u32>(v: Quant<MIN, MAX, BITS>) -> i64 {
    let (min, max) = (MIN as f32, MAX as f32);
    let most = ((1u64 << BITS) - 1) as f32;
    (((v.0.clamp(min, max) - min) / (max - min)) * most) as i64
}

/// Whether two quantized values are more than a step apart: next to an edge the same value can fall
/// on either side of it.
fn apart<const MIN: i32, const MAX: i32, const BITS: u32>(
    a: Quant<MIN, MAX, BITS>,
    b: Quant<MIN, MAX, BITS>,
) -> bool {
    (steps(a) - steps(b)).abs() > 1
}

/// How far two quantized values are apart.
fn gap<const MIN: i32, const MAX: i32, const BITS: u32>(
    a: Quant<MIN, MAX, BITS>,
    b: Quant<MIN, MAX, BITS>,
) -> f32 {
    (a.0 - b.0).abs()
}

fn now_if(changed: bool) -> Urgency {
    if changed { Urgency::Now } else { Urgency::Same }
}

fn soon_if(changed: bool) -> Urgency {
    if changed {
        Urgency::Soon
    } else {
        Urgency::Same
    }
}

/// A timer that runs down alike on both sides: only its end and a new start count.
fn restarted(told: f32, now: f32) -> bool {
    (told > 0.0) != (now > 0.0) || now > told + 0.1
}

/// A counter that is told in steps of 0.1 s, and once more when it stands still.
fn counted(told: f32, now: f32) -> Urgency {
    if told == now {
        Urgency::Same
    } else if (told - now).abs() > 0.1 {
        Urgency::Now
    } else {
        Urgency::Settled
    }
}

/// How urgently clients have to hear of the difference (`net-client-simulation.md` §2).
#[must_use]
pub fn urgency(kind: &ComponentKind, told: &ComponentState, now: &ComponentState) -> Urgency {
    use ComponentState as S;
    match (told, now) {
        (S::Holdable(a), S::Holdable(b)) => {
            let hangs = |s: &HoldableState| s.attach.as_ref().is_some_and(|a| a.attached);
            now_if(a.picker != b.picker || hangs(a) != hangs(b))
        }
        (S::Door(a), S::Door(b)) => {
            let flags = |d: &DoorState| (d.open, d.broken, d.stuck, d.jammed, d.picker);
            now_if(flags(a) != flags(b))
        }
        (S::Planter(a), S::Planter(b)) => {
            if a.picker != b.picker || (b.picker == 0 && a.pick_completed != b.pick_completed) {
                return Urgency::Now;
            }
            soon_if(
                apart(a.water, b.water)
                    || apart(a.fertilizer, b.fertilizer)
                    || apart(a.salinity, b.salinity)
                    || apart(a.target_water, b.target_water),
            )
        }
        (S::Growable(a), S::Growable(b)) => {
            if vines_changed(a.chunk.as_ref(), b.chunk.as_ref()) {
                return Urgency::Now;
            }
            // Every part carries the health; the first tells it.
            let first = b.chunk.as_ref().is_none_or(|c| c.offset == 0);
            soon_if(first && apart(a.health, b.health))
        }
        (S::LevelResource(a), S::LevelResource(b)) | (S::Scanner(a), S::Scanner(b)) => {
            counted(*a, *b)
        }
        (S::ItemLabel(a), S::ItemLabel(b)) | (S::MemoryComponent(a), S::MemoryComponent(b)) => {
            settled_if(a != b)
        }
        (S::LightComponent(a), S::LightComponent(b)) => settled_if(a != b),
        (S::ConnectionSelector(a), S::ConnectionSelector(b)) => settled_if(a != b),
        (S::Deconstructor(a), S::Deconstructor(b)) => now_if(
            a.active != b.active || a.user != b.user || (b.active && b.progress < a.progress),
        ),
        (S::Fabricator(a), S::Fabricator(b)) => {
            let work = |f: &FabricatorState| (f.state, f.amount, f.remaining, f.recipe, f.user);
            now_if(
                work(a) != work(b)
                    || a.used_up != b.used_up
                    || (b.recipe != 0 && b.time_left > a.time_left + 0.1),
            )
        }
        (S::Pump(a), S::Pump(b)) => {
            if (a.hijacked, a.disabled) != (b.hijacked, b.disabled) {
                return Urgency::Now;
            }
            soon_if(a != b)
        }
        (S::Reactor(a), S::Reactor(b)) => {
            if (a.auto_temp, a.power_on) != (b.auto_temp, b.power_on) {
                return Urgency::Soon;
            }
            // Automatic control moves the rates alike on both sides.
            let turned = !b.auto_temp
                && (gap(a.fission, b.fission) > 1.0 || gap(a.turbine, b.turbine) > 1.0);
            soon_if(turned || boosted(a.boost.0, b.boost.0))
        }
        (S::SingularityReactor(a), S::SingularityReactor(b)) => {
            if a.singularity != b.singularity {
                return Urgency::Now;
            }
            let set = |r: &SingularityReactorState| (r.auto, r.power_on);
            let turned = !b.auto
                && (gap(a.feeding, b.feeding) > 1.0 || gap(a.containment, b.containment) > 1.0);
            let curves = gap(a.amplitude, b.amplitude) > 0.01
                || gap(a.offset, b.offset) > 0.01
                || gap(a.target_amplitude, b.target_amplitude) > 0.01
                || gap(a.target_offset, b.target_offset) > 0.01;
            soon_if(set(a) != set(b) || turned || curves)
        }
        (S::Steering(a), S::Steering(b)) => {
            use SteeringMode as M;
            let same = match (&a.mode, &b.mode) {
                // The velocity follows from the input on both sides.
                (M::Manual { input: x, .. }, M::Manual { input: y, .. }) => x == y,
                (x, y) => x == y,
            };
            soon_if(!same || a.user != b.user)
        }
        (S::Sonar(a), S::Sonar(b)) => soon_if(match (a, b) {
            (Some(a), Some(b)) => {
                a.mineral_scanner != b.mineral_scanner
                    || apart(a.zoom, b.zoom)
                    || match (a.ping_direction, b.ping_direction) {
                        (Some(x), Some(y)) => apart(x, y),
                        (x, y) => x.is_some() != y.is_some(),
                    }
            }
            (a, b) => a.is_some() != b.is_some(),
        }),
        (S::PowerContainer(a), S::PowerContainer(b)) => {
            now_if(a.recharge != b.recharge || gap(a.charge, b.charge) > 0.05)
        }
        (S::Repairable(a), S::Repairable(b)) => {
            let work = |r: &RepairableState| {
                (
                    r.fixer,
                    r.action,
                    r.tinkering_powers_devices,
                    r.tinkering_strength.to_bits(),
                )
            };
            now_if(
                work(a) != work(b)
                    || restarted(a.deterioration_timer, b.deterioration_timer)
                    || restarted(a.force_deterioration_timer, b.force_deterioration_timer),
            )
        }
        (S::TriggerComponent(a), S::TriggerComponent(b)) => now_if(apart(*a, *b)),
        (S::Turret(a), S::Turret(b)) => {
            // A tenth of a radian of a full turn; the range itself only the turret knows.
            const A_TENTH: f32 = 0.1 / std::f32::consts::TAU;
            soon_if(gap(a.rotation, b.rotation) > A_TENTH)
        }
        (S::InfestableVent(a), S::InfestableVent(b)) => {
            if a.infested != b.infested {
                return Urgency::Now;
            }
            soon_if(b.infested && (a.progress - b.progress).abs() > 1e-6)
        }
        (S::Singularity(a), S::Singularity(b)) => {
            if a.escaped.is_some() != b.escaped.is_some() {
                return Urgency::Now;
            }
            soon_if(b.escaped.is_some() || apart(a.strength, b.strength))
        }
        (S::TurretControlPanel(a), S::TurretControlPanel(b)) => {
            if a.firing != b.firing {
                return Urgency::Now;
            }
            soon_if(a.rotation != b.rotation)
        }
        // The first word sets the sway going; then it runs alike.
        (S::PropelledProjectile(a), S::PropelledProjectile(b)) => {
            let timer = |p: &PropelledState| match p.propulsion {
                Propulsion::Oscillation(t) => t,
                Propulsion::Tracking(_) => f32::INFINITY,
            };
            now_if(timer(b) < timer(a))
        }
        (S::Projectile(a), S::Projectile(b)) => {
            let target = |p: &Option<ProjectileState>| {
                p.as_ref().and_then(|p| p.stuck.as_ref()).map(|s| s.target)
            };
            now_if(target(a) != target(b))
        }
        (S::Rope(a), S::Rope(b)) => {
            let ends = |r: &Option<RopeEnds>| r.as_ref().map(|r| (r.target, r.source, r.limb));
            now_if(ends(a) != ends(b))
        }
        // Engine, distributor, interface: changes of circuits run alike, but nobody sees whose they are.
        _ if min_interval(kind) > 0.0 => soon_if(told != now),
        _ => now_if(told != now),
    }
}

fn settled_if(changed: bool) -> Urgency {
    if changed {
        Urgency::Settled
    } else {
        Urgency::Same
    }
}

/// A boost was pressed: it fades by itself on both sides.
fn boosted(told: f32, now: f32) -> bool {
    now.abs() > told.abs() + 1.0 || (told * now < 0.0 && now.abs() > 1.0)
}

fn vines_changed(told: Option<&VineChunk>, now: Option<&VineChunk>) -> bool {
    match (told, now) {
        (Some(a), Some(b)) => a.offset != b.offset || a.vines != b.vines,
        (None, Some(_)) => true,
        // A plant loses no vines.
        (_, None) => false,
    }
}

/// What a server has told about one component, and when (`net-client-simulation.md` §2).
#[derive(Debug, Clone, Default)]
pub struct Told {
    /// Per part of the state; `None` until it was told.
    parts: Vec<Option<ComponentState>>,
    last: Option<f64>,
    /// The newest unsettled value of a part, and since when it is the same.
    waiting: Option<(usize, ComponentState, f64)>,
}

impl Told {
    /// Takes the present state as known: clients that build the same round know it.
    #[must_use]
    pub fn known(sim: &Simulation, item: EntityId, index: usize, kind: &ComponentKind) -> Self {
        let mut told = Self::default();
        if let Some(entity) = sim.net_entity(item) {
            let reader = Reader {
                sim,
                item,
                entity,
                index,
            };
            told.parts = (0..component_parts(sim, item, kind))
                .map(|p| reader.state(kind, p))
                .collect();
        }
        told
    }

    /// Notes that a state was sent without having been asked for by [`Self::news`], such as the
    /// state of an action or the answer to a request.
    pub fn note(&mut self, part: usize, state: ComponentState, now: f64) {
        if self.parts.len() <= part {
            self.parts.resize(part + 1, None);
        }
        self.parts[part] = Some(state);
        self.last = Some(now);
    }

    /// Forgets what was told: the next [`Self::news`] tells everything. A client's request is
    /// answered like this, also when it was refused.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// The states to send now, `now` in seconds. They count as told.
    pub fn news(
        &mut self,
        sim: &Simulation,
        item: EntityId,
        index: usize,
        kind: &ComponentKind,
        now: f64,
    ) -> Vec<ComponentState> {
        let Some(entity) = sim.net_entity(item) else {
            return Vec::new();
        };
        let reader = Reader {
            sim,
            item,
            entity,
            index,
        };
        self.compare(&reader, kind, now)
    }

    fn compare(
        &mut self,
        reader: &Reader<'_>,
        kind: &ComponentKind,
        now: f64,
    ) -> Vec<ComponentState> {
        let count = super::read::parts(reader.sim, reader.entity, kind);
        let since = self.last.map_or(f64::INFINITY, |t| now - t);
        let refresh = self.last.is_some() && refresh_interval(kind).is_some_and(|i| since >= i);
        let mut news = Vec::new();
        // A wire ends after the part that is read.
        let mut rest = matches!(kind, ComponentKind::Wire) && count < self.parts.len();
        self.parts.truncate(count);
        self.parts.resize(count, None);
        for part in 0..count {
            let Some(state) = reader.state(kind, part) else {
                continue;
            };
            let urgency = match &self.parts[part] {
                None => Urgency::Now,
                Some(told) => urgency(kind, told, &state),
            };
            let due = match urgency {
                Urgency::Now => true,
                Urgency::Soon => since >= min_interval(kind),
                Urgency::Settled => self.settled(part, &state, now, kind),
                Urgency::Same => {
                    if self.waiting.as_ref().is_some_and(|w| w.0 == part) {
                        self.waiting = None;
                    }
                    false
                }
            };
            // The end of a wire that lost whole parts is its last one.
            let cut = rest && part + 1 == count;
            if due || refresh || cut || (rest && !news.is_empty()) {
                rest = matches!(kind, ComponentKind::Wire);
                self.parts[part] = Some(state.clone());
                news.push(state);
            }
        }
        if !news.is_empty() {
            self.last = Some(now);
        }
        news
    }

    /// Whether the value has stayed the same for long enough.
    fn settled(
        &mut self,
        part: usize,
        state: &ComponentState,
        now: f64,
        k: &ComponentKind,
    ) -> bool {
        let since = match &self.waiting {
            Some((p, s, since)) if *p == part && s == state => *since,
            _ => {
                self.waiting = Some((part, state.clone(), now));
                now
            }
        };
        let settled = now - since >= quiet_time(k);
        if settled {
            self.waiting = None;
        }
        settled
    }
}
