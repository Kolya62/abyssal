// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who does what (`ship-command.md` §3).

use abyssal_content::orders::OrderPrefab;
use bevy_ecs::prelude::{Entity, World};

use super::guns::reaches_point;
use super::{Command, State, active, distance, id_of};
use crate::EntityId;
use crate::sim::ai::hulls::friendly;
use crate::sim::ai::objective::Kind;
use crate::sim::ai::objectives::loops::{LoopKind, leak_severity, valid_target};
use crate::sim::ai::objectives::tasks::repair_target_valid;
use crate::sim::ai::{HumanAis, conduct, items};
use crate::sim::crew::{CrewState, CurrentOrders, Order, OrderTarget};
use crate::sim::doors::DoorState;
use crate::sim::power::{PowerNet, PoweredKind};
use crate::sim::water::GapState;
use crate::sim::weapons::{gunner, turret};
use crate::sim::{EntityOrder, ItemCondition, ReactorState, Simulation, SteeringState, SubIndex};

/// §6: the loaders of the guns get the best ammunition aboard. Bots only
/// choose when a loader is empty, so the submarine would start with whatever
/// it was built with.
fn choose_ammunition(world: &mut World, me: Entity, guns: &[EntityId], connected: &[usize]) {
    let mut aboard: Vec<Entity> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&i| conduct::sub_of(world, i).is_some_and(|s| connected.contains(&s)))
        .collect();
    for &gun in guns {
        let Some(gun) = items::entity_of(world, gun) else {
            continue;
        };
        for loader in gunner::linked_loaders(world, gun) {
            let Some(&loaded) = items::contained(world, loader).first() else {
                continue;
            };
            let accepted = gunner::accepts(world, loader);
            let worth = items::bot_priority(world, loaded);
            let better = aboard.iter().position(|&i| {
                items::bot_priority(world, i) > worth
                    && accepted.iter().any(|a| items::matches(world, i, a))
            });
            if let Some(better) = better {
                let better = aboard.remove(better);
                items::drop_item(world, me, loaded);
                items::contain(world, me, loader, better);
            }
        }
    }
}

// Matches original behaviour: `ship-command.md` §3.
const MAX_IMPORTANCE: f32 = 100.0;
const LEAST_IMPORTANCE: f32 = 10.0;
const DEVOTION: f32 = 5.0;
const UNSUITED: f32 = 7.5;
const POWER_UP: f32 = 40.0;
const STEER: f32 = 70.0;
/// A leak worse than this makes the leaks at least this important.
const LARGE_LEAK: f32 = 50.0;
const REPAIRS_COUNTED: usize = 10;
const GUN_RANGE: f32 = 10_000.0;
const GUN_REDUNDANCY: f32 = 0.8;
const REDUNDANCY: f32 = 0.5;

/// A kind of work with its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Power up a reactor.
    Reactor(EntityId),
    /// Steer at a navigation terminal.
    Steer(EntityId),
    /// Man a turret.
    Gun(EntityId),
    /// Fix leaks.
    Leaks,
    /// Repair devices.
    Repairs,
}

impl Work {
    /// Order identifier and option.
    pub fn order(self) -> (&'static str, &'static str) {
        match self {
            Self::Reactor(_) => ("operatereactor", "powerup"),
            Self::Steer(_) => ("steer", "navigatetactical"),
            Self::Gun(_) => ("operateweapons", ""),
            Self::Leaks => ("fixleaks", ""),
            Self::Repairs => ("repairsystems", ""),
        }
    }

    /// The order's target.
    pub fn target(self) -> Option<EntityId> {
        match self {
            Self::Reactor(i) | Self::Steer(i) | Self::Gun(i) => Some(i),
            Self::Leaks | Self::Repairs => None,
        }
    }

    fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    fn redundancy(self) -> f32 {
        match self {
            Self::Gun(_) => GUN_REDUNDANCY,
            _ => REDUNDANCY,
        }
    }

    fn shared(self) -> bool {
        matches!(self, Self::Leaks | Self::Repairs)
    }

    fn is_order(self, o: &Order) -> bool {
        let (id, option) = self.order();
        o.identifier().eq_ignore_ascii_case(id)
            && o.option.eq_ignore_ascii_case(option)
            && o.target_entity() == self.target()
    }
}

/// One piece of work.
#[derive(Debug, Clone)]
pub(super) struct Duty {
    pub work: Work,
    pub importance: f32,
    redundancy: f32,
    /// Who was told to do it.
    pub who: Option<EntityId>,
}

/// §1: the duties of a submarine.
pub(super) fn create(sim: &Simulation, sub: usize, crew: usize) -> Vec<Duty> {
    let world = sim.world();
    let connected = sim.connected_submarines(sub);
    let find = |tag: &str, everywhere: bool| -> Vec<EntityId> {
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .copied()
            .filter(|&e| {
                world
                    .get::<SubIndex>(e)
                    .is_some_and(|s| s.0 == sub || (everywhere && connected.contains(&s.0)))
                    && items::has_tag(world, e, tag)
                    && !items::has_tag(world, e, "hardpoint")
            })
            .filter_map(|e| id_of(world, e))
            .filter(|&i| sim.can_be_used(i))
            .collect()
    };
    let is = |i: &EntityId, f: fn(&World, Entity) -> bool| {
        items::entity_of(world, *i).is_some_and(|e| f(world, e))
    };
    let mut work = Vec::new();
    work.extend(
        find("reactor", false)
            .into_iter()
            .find(|i| is(i, |w, e| w.get::<ReactorState>(e).is_some()))
            .map(Work::Reactor),
    );
    work.extend(
        find("navterminal", false)
            .into_iter()
            .find(|i| is(i, |w, e| w.get::<SteeringState>(e).is_some()))
            .map(Work::Steer),
    );
    work.extend(
        find("turret", true)
            .into_iter()
            .filter(|i| sim.turret_state(*i).is_some())
            .map(Work::Gun),
    );
    work.extend(std::iter::repeat_n(Work::Leaks, (crew / 2).max(2)));
    work.extend(std::iter::repeat_n(Work::Repairs, (crew / 3).max(2)));
    work.into_iter()
        .map(|work| Duty {
            work,
            importance: 0.0,
            redundancy: 1.0,
            who: None,
        })
        .collect()
}

/// §3 step 1.
fn leaks(world: &World, me: Entity, sub: usize) -> f32 {
    let kind = LoopKind::FixLeaks { prioritized: None };
    let mut list: Vec<f32> = world
        .resource::<EntityOrder>()
        .gaps
        .iter()
        .filter(|&&g| valid_target(world, me, Some(sub), &kind, g, &[]))
        .map(|&g| leak_severity(world, g))
        .collect();
    list.sort_by(|a, b| b.total_cmp(a));
    let worst = &list[..list.len().min(3)];
    if worst.is_empty() {
        return 0.0;
    }
    let mean = worst.iter().sum::<f32>() / worst.len() as f32;
    if worst[0] > LARGE_LEAK {
        mean.max(LARGE_LEAK)
    } else {
        mean
    }
}

/// How urgent a broken device is.
fn repair_priority(world: &World, e: Entity) -> f32 {
    let kinds = |f: fn(&PoweredKind) -> bool| {
        id_of(world, e).is_some_and(|i| {
            world.get_resource::<PowerNet>().is_some_and(|n| {
                let item = n.item_index(i);
                n.devices()
                    .iter()
                    .any(|d| Some(d.item) == item && f(&d.kind()))
            })
        })
    };
    if world.get::<ReactorState>(e).is_some() || kinds(|k| matches!(k, PoweredKind::Transfer)) {
        50.0
    } else if items::has_tag(world, e, "turretammosource") {
        30.0
    } else if kinds(|k| matches!(k, PoweredKind::Battery)) {
        25.0
    } else if world.get::<DoorState>(e).is_some_and(|d| {
        d.gap
            .and_then(|g| world.get::<GapState>(g))
            .is_some_and(GapState::is_room_to_room)
    }) {
        2.0
    } else {
        10.0
    }
}

/// §3 step 2.
fn repairs(world: &World, me: Entity, subs: &[usize]) -> f32 {
    let share = |e: Entity| {
        world.get::<ItemCondition>(e).map_or(1.0, |c| {
            (c.value / c.max.max(f32::MIN_POSITIVE)).clamp(0.0, 1.0)
        })
    };
    // Matches original behaviour: every item is listed twice.
    let mut list: Vec<(Entity, f32)> = Vec::new();
    for &e in &world.resource::<EntityOrder>().items {
        let Some(sub) = world.get::<SubIndex>(e).map(|s| s.0) else {
            continue;
        };
        if !subs.contains(&sub) || !repair_target_valid(world, me, sub, e, None, true) {
            continue;
        }
        let s = share(e);
        list.push((e, s));
        let at = list.iter().position(|(_, x)| *x > s).unwrap_or(list.len());
        list.insert(at, (e, s));
    }
    list.iter()
        .take(REPAIRS_COUNTED)
        .map(|&(e, s)| repair_priority(world, e) * (1.0 - s))
        .sum()
}

/// What one decision looks at.
struct Outlook {
    leaks: f32,
    repairs: f32,
    aboard: bool,
    connected: Vec<usize>,
}

impl Command {
    /// §3 step 4, before redundancy.
    fn importance(&self, world: &mut World, work: Work, o: &Outlook) -> f32 {
        if o.aboard && work != Work::Leaks {
            return 0.0;
        }
        let item = work.target().and_then(|t| items::entity_of(world, t));
        let broken = item
            .and_then(|e| world.get::<ItemCondition>(e))
            .is_some_and(|c| c.value <= 0.0);
        let value = match work {
            Work::Leaks => o.leaks,
            Work::Repairs => o.repairs,
            Work::Reactor(id) => {
                let output = world
                    .get_resource::<PowerNet>()
                    .and_then(|n| n.first_device(id))
                    .map_or(0.0, |d| -d.curr_consumption);
                if !broken && item.is_some() && output < f32::EPSILON {
                    POWER_UP
                } else {
                    0.0
                }
            }
            Work::Steer(id) => {
                let power = item
                    .and_then(|e| world.get::<SteeringState>(e))
                    .is_some_and(|s| {
                        let net = world.resource::<PowerNet>();
                        net.device_of(id, s.component)
                            .is_some_and(|d| net.has_power(d))
                    });
                if self.navigation.state == State::Stationary || broken || !power {
                    0.0
                } else {
                    STEER
                }
            }
            Work::Gun(_) => item.map_or(0.0, |e| self.gun_importance(world, e, o)),
        };
        value.clamp(0.0, MAX_IMPORTANCE)
    }

    fn gun_importance(&self, world: &mut World, e: Entity, o: &Outlook) -> f32 {
        let (Some(gun), Some(at)) = (turret::gun(world, e), items::world_pos(world, e)) else {
            return 0.0;
        };
        let mut list: Vec<f32> = self
            .hostiles
            .iter()
            .filter_map(|&c| items::entity_of(world, c))
            .filter_map(|c| {
                let p = crate::sim::effects::target::character_world_position(world, c)?;
                let d = distance(p, at);
                let too_late = conduct::sub_of(world, c).is_some_and(|s| o.connected.contains(&s));
                if d > GUN_RANGE || too_late {
                    return None;
                }
                let near = (MAX_IMPORTANCE - d / 100.0).clamp(10.0, 50.0);
                Some(if reaches_point(&gun, at, p) {
                    near
                } else {
                    near * 0.1
                })
            })
            .collect();
        list.sort_by(|a, b| b.total_cmp(a));
        let sum: f32 = list.iter().take(3).sum();
        let threat = if sum > 0.0 {
            sum.max(LEAST_IMPORTANCE)
        } else {
            0.0
        };
        if gun.powered {
            threat
        } else {
            // Somebody has to see to its batteries.
            threat.max(LEAST_IMPORTANCE / GUN_REDUNDANCY)
        }
    }

    /// Free to go on with an order (§3 step 4).
    fn free(world: &World, e: Entity, connected: &[usize]) -> bool {
        active(world, e)
            && !world
                .get::<crate::sim::characters::Ragdoll>(e)
                .is_some_and(|r| r.hands_locked())
            && conduct::sub_of(world, e).is_none_or(|s| connected.contains(&s))
    }

    fn attended(world: &World, d: &Duty, connected: &[usize]) -> bool {
        d.who
            .and_then(|c| items::entity_of(world, c))
            .is_some_and(|e| {
                Self::free(world, e, connected)
                    && world
                        .get::<CurrentOrders>(e)
                        .and_then(|o| o.0.first())
                        .is_some_and(|o| d.work.is_order(o))
            })
    }

    /// One pass over the work (§3).
    pub(super) fn decide(&mut self, sim: &mut Simulation) {
        let Some(me) = items::entity_of(sim.world(), self.commander) else {
            return;
        };
        let connected = sim.connected_submarines(self.sub);
        if !std::mem::replace(&mut self.armed, true) {
            choose_ammunition(sim.world_mut(), me, &self.guns, &connected);
        }
        let docked = sim.docked_to(self.sub);
        let world = sim.world();
        let outlook = Outlook {
            leaks: leaks(world, me, self.sub),
            repairs: repairs(world, me, &connected),
            aboard: self.hostiles.iter().any(|&c| {
                items::entity_of(world, c)
                    .and_then(|e| conduct::sub_of(world, e))
                    .is_some_and(|s| s == self.sub || docked.contains(&s))
            }),
            connected,
        };
        let mut free: Vec<EntityId> = self
            .crew
            .iter()
            .copied()
            .filter(|c| !self.boarding.pending.contains(c))
            .filter(|&c| {
                items::entity_of(world, c).is_some_and(|e| {
                    Self::free(world, e, &outlook.connected)
                        && conduct::sub_of(world, e) == Some(self.sub)
                        && friendly(world, me, e)
                })
            })
            .collect();
        let taken: Vec<bool> = self
            .duties
            .iter()
            .map(|d| Self::attended(world, d, &outlook.connected))
            .collect();
        let mut open: Vec<usize> = Vec::new();
        for i in 0..self.duties.len() {
            let work = self.duties[i].work;
            let others = (0..self.duties.len())
                .filter(|&k| k != i && taken[k] && self.duties[k].work.same_kind(work))
                .count();
            let redundancy = work.redundancy().powi(others as i32);
            let value = self.importance(sim.world_mut(), work, &outlook);
            let d = &mut self.duties[i];
            d.redundancy = redundancy;
            d.importance = value * redundancy;
            if !taken[i] {
                give_up(sim, d);
                open.push(i);
            }
        }
        self.sort(&mut open);
        while !open.is_empty() {
            let i = open.remove(0);
            match self.best_for(sim, i, &free) {
                Some(c) => {
                    if !self.give(sim, i, c) {
                        continue;
                    }
                    free.retain(|x| *x != c);
                    let work = self.duties[i].work;
                    for &k in &open {
                        let d = &mut self.duties[k];
                        if d.work.same_kind(work) {
                            d.redundancy *= work.redundancy();
                            d.importance *= work.redundancy();
                        }
                    }
                    self.sort(&mut open);
                }
                None => self.dismiss_one(sim, &outlook.connected),
            }
        }
    }

    /// Most important first; equal ones keep their order.
    fn sort(&self, list: &mut [usize]) {
        list.sort_by(|&a, &b| {
            self.duties[b]
                .importance
                .total_cmp(&self.duties[a].importance)
        });
    }

    fn prefab(sim: &Simulation, work: Work) -> Option<std::sync::Arc<OrderPrefab>> {
        sim.order_prefabs().get(work.order().0).cloned()
    }

    /// §3 step 5: who should do it.
    fn best_for(&self, sim: &Simulation, i: usize, free: &[EntityId]) -> Option<EntityId> {
        let d = &self.duties[i];
        if d.importance < LEAST_IMPORTANCE || self.missing.contains(d.work.order().0) {
            return None;
        }
        let prefab = Self::prefab(sim, d.work)?;
        let list = sorted_for(sim, &prefab, d.work, free);
        let present = |c: EntityId| self.duties.iter().find(|d| d.who == Some(c));
        let idle = list.iter().filter(|&&c| present(c).is_none()).count();
        let mut best = None;
        let mut most = 0.0;
        for c in list {
            let mut value = d.importance;
            if !suited(sim, c, &prefab) {
                value *= 0.75;
            }
            if let Some(now) = present(c) {
                if now.work.same_kind(d.work) && d.work.shared() {
                    continue;
                }
                let guns = matches!((now.work, d.work), (Work::Gun(_), Work::Gun(_)));
                if guns && idle <= 1 {
                    value /= d.redundancy;
                }
                if !Self::prefab(sim, now.work).is_some_and(|p| suited(sim, c, &p)) {
                    value += UNSUITED;
                }
                value -= DEVOTION;
                if value < now.importance {
                    continue;
                }
            }
            if value > most {
                most = value;
                best = Some(c);
            }
        }
        best
    }

    /// §3.1; false when the crew's AI cannot do it (§10).
    fn give(&mut self, sim: &mut Simulation, i: usize, c: EntityId) -> bool {
        let work = self.duties[i].work;
        let Some(prefab) = Self::prefab(sim, work) else {
            return false;
        };
        // Whatever it did before is somebody else's now.
        for d in &mut self.duties {
            if d.who == Some(c) {
                d.who = None;
            }
        }
        self.duties[i].who = Some(c);
        if sim
            .character_orders(c)
            .first()
            .is_some_and(|o| work.is_order(o))
        {
            return true;
        }
        let mut order = Order::new(prefab);
        order.option = work.order().1.to_owned();
        order.giver = Some(self.commander);
        order.target = work.target().map_or(OrderTarget::None, OrderTarget::Entity);
        sim.set_character_order(c, order, true);
        if understood(sim, c, work) {
            return true;
        }
        self.duties[i].who = None;
        dismiss(sim, c, work);
        let kind = work.order().0;
        if self.missing.insert(kind.to_owned()) {
            tracing::warn!("the crew's AI cannot carry out \"{kind}\" yet: nobody does it");
        }
        false
    }

    /// §3 step 5, "nobody won".
    fn dismiss_one(&mut self, sim: &mut Simulation, connected: &[usize]) {
        let done = self
            .duties
            .iter()
            .position(|d| d.importance <= 0.0 && Self::attended(sim.world(), d, connected));
        if let Some(d) = done.and_then(|i| self.duties.get_mut(i))
            && let Some(c) = d.who.take()
        {
            dismiss(sim, c, d.work);
        }
    }
}

/// The duty's character no longer does it; its order goes too.
fn give_up(sim: &mut Simulation, d: &mut Duty) {
    if let Some(c) = d.who.take() {
        dismiss(sim, c, d.work);
    }
}

fn dismiss(sim: &mut Simulation, c: EntityId, work: Work) {
    dismiss_where(sim, c, |o| work.is_order(o));
}

/// Takes the first order like this back.
pub(super) fn dismiss_where(sim: &mut Simulation, c: EntityId, which: impl Fn(&Order) -> bool) {
    let alive = items::entity_of(sim.world(), c).is_some_and(|e| {
        sim.world()
            .get::<crate::sim::characters::Character>(e)
            .is_some_and(|c| c.alive && !c.removed)
    });
    if !alive {
        return;
    }
    let Some(order) = sim.character_orders(c).into_iter().find(|o| which(o)) else {
        return;
    };
    let Some(prefab) = sim
        .world()
        .resource::<CrewState>()
        .prefabs
        .dismissal()
        .cloned()
    else {
        return;
    };
    let mut dismissal = Order::new(prefab);
    dismissal.option = order.dismissal_option();
    dismissal.manual_priority = order.manual_priority;
    dismissal.giver = order.giver;
    sim.set_character_order(c, dismissal, true);
}

/// The character's AI made an objective of the order that it knows.
fn understood(sim: &Simulation, c: EntityId, work: Work) -> bool {
    let world = sim.world();
    items::entity_of(world, c)
        .and_then(|e| world.get_resource::<HumanAis>()?.0.get(&e))
        .is_some_and(|a| {
            a.manager
                .orders
                .iter()
                .any(|(o, x)| work.is_order(o) && !matches!(x.kind, Kind::Unsupported))
        })
}

fn has_job(sim: &Simulation, c: EntityId, jobs: &[String]) -> bool {
    sim.member_state(c)
        .and_then(|m| m.job)
        .is_some_and(|j| jobs.iter().any(|x| x.eq_ignore_ascii_case(&j)))
}

fn suited(sim: &Simulation, c: EntityId, prefab: &OrderPrefab) -> bool {
    has_job(sim, c, &prefab.appropriate_jobs)
}

/// The order of candidates (`ai-human.md` §12.6).
fn sorted_for(
    sim: &Simulation,
    prefab: &OrderPrefab,
    work: Work,
    list: &[EntityId],
) -> Vec<EntityId> {
    let player = sim
        .controlled()
        .and_then(|c| sim.member_state(c))
        .map(|m| m.sub);
    let mut keys: Vec<_> = list
        .iter()
        .map(|&c| {
            let orders = sim.character_orders(c);
            let sub = sim.member_state(c).and_then(|m| m.sub);
            let operates = work.target().is_some()
                && orders.iter().any(|o| {
                    o.identifier() == prefab.identifier && o.target_entity() == work.target()
                });
            let flags = [
                player.is_none_or(|p| p == sub),
                operates,
                suited(sim, c, prefab),
                !orders.iter().any(|o| o.identifier() == prefab.identifier),
                has_job(sim, c, &prefab.preferred_jobs),
            ];
            let busy = sim.ai_objective(c).map_or(0.0, |o| o.priority);
            let skill = prefab
                .appropriate_skill
                .as_deref()
                .map_or(0.0, |s| sim.skill_level(c, s));
            (c, flags, busy, skill)
        })
        .collect();
    keys.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then(a.2.total_cmp(&b.2))
            .then(b.3.total_cmp(&a.3))
    });
    keys.into_iter().map(|k| k.0).collect()
}
