// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Boarding an enemy submarine in pods (`ship-command.md` §7).
//!
//! The course to the place to launch from is [`super::navigation`]'s; what
//! happens to a character inside of a pod `interaction.md` §9.4 step 6.

use bevy_ecs::prelude::{Entity, World};

use super::duties::dismiss_where;
use super::guns::reaches_area;
use super::navigation::rooms;
use super::{Command, id_of};
use crate::EntityId;
use crate::sim::ai::controller::{add_task, has_task, with_brain};
use crate::sim::ai::objective::{Kind, Objective};
use crate::sim::ai::objectives::carry::{MoveItem, Room};
use crate::sim::ai::objectives::goto::{GoTo, GoToTarget};
use crate::sim::ai::{conduct, items, nav};
use crate::sim::characters::Character;
use crate::sim::clock::STEP;
use crate::sim::crew::{Order, OrderTarget};
use crate::sim::info::{SubAccess, skill_level};
use crate::sim::interaction::Interactor;
use crate::sim::interaction::act::{Force, try_interact};
use crate::sim::weapons::{gunner, turret};
use crate::sim::{EntityOrder, Simulation, SubIndex};

// Matches original behaviour: `ship-command.md` §7.
const LAUNCHER: &str = "boardinglauncher";
const POD: &str = "boardingammo";
const PREPARE: &str = "prepareforboarding";
const MOST_BOARDERS: usize = 3;
const LEAST_CREW: usize = 2;
const LAUNCH_DELAY: f32 = 1.0;
const LONGEST_WAIT: f32 = 60.0;
/// The priority of loading the pod, and of walking to a loaded one.
const LOAD_PRIORITY: f32 = 70.0;
const WALK_PRIORITY: f32 = 3.0;

/// What the first boarder does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Nothing,
    /// It loads the pod or walks to it (its objective's number).
    Loading {
        launcher: Entity,
        loader: Entity,
        task: u64,
    },
    /// It sits in the pod; time to the launch (s).
    Inside {
        launcher: Entity,
        pod: Entity,
        target: usize,
        left: f32,
    },
}

/// The boarding attempt of a submarine.
#[derive(Debug, Clone)]
pub(super) struct Boarding {
    /// What pods are launched from.
    pub launchers: Vec<EntityId>,
    /// Who is going to board, in this order.
    pub pending: Vec<EntityId>,
    step: Step,
    /// How long it has been ready to launch (s).
    waited: f32,
}

impl Boarding {
    pub fn new(sim: &Simulation, sub: usize) -> Self {
        Self {
            launchers: usable(sim, sub, LAUNCHER)
                .into_iter()
                .filter(|&e| !items::has_tag(sim.world(), e, "hardpoint"))
                .filter_map(|e| id_of(sim.world(), e))
                .filter(|&i| sim.turret_state(i).is_some())
                .collect(),
            pending: Vec::new(),
            step: Step::Nothing,
            waited: 0.0,
        }
    }
}

/// Usable items with a tag in the submarine and what is connected to it.
fn usable(sim: &Simulation, sub: usize, tag: &str) -> Vec<Entity> {
    let world = sim.world();
    let subs = sim.connected_submarines(sub);
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| {
            let at = world.get::<SubIndex>(items::root_of(world, e));
            at.is_some_and(|s| subs.contains(&s.0))
                && items::has_tag(world, e, tag)
                && id_of(world, e).is_some_and(|i| sim.can_be_used(i))
        })
        .collect()
}

/// A circle (centre, radius) touches an area (centre, size).
fn touches(at: [f32; 2], radius: f32, centre: [f32; 2], size: [f32; 2]) -> bool {
    let d = |k: usize| ((at[k] - centre[k]).abs() - size[k] / 2.0).max(0.0);
    d(0).hypot(d(1)) <= radius
}

fn pod_in(world: &World, loader: Entity) -> Option<Entity> {
    items::contained(world, loader)
        .into_iter()
        .find(|&i| items::has_tag(world, i, POD))
}

impl Command {
    /// The submarine whose rooms a launcher points at.
    fn aimed_at(&self, world: &mut World, launcher: Entity, in_range: bool) -> Option<usize> {
        let gun = turret::gun(world, launcher)?;
        let at = items::world_pos(world, launcher)?;
        self.navigation
            .enemies()
            .iter()
            .copied()
            .filter(|&s| self.hostile(world, s))
            .find(|&s| {
                rooms(world, s).iter().any(|(centre, size, _)| {
                    (!in_range || touches(at, gun.range, *centre, *size))
                        && reaches_area(&gun, *centre, *size)
                })
            })
    }

    /// Step 1: who boards; false when nobody can.
    pub(super) fn gather_boarders(&mut self, sim: &mut Simulation) -> bool {
        self.boarding.pending.clear();
        let world = sim.world();
        let mut able: Vec<(EntityId, f32)> = self
            .crew
            .iter()
            .filter(|&&c| c != self.commander)
            .filter_map(|&c| Some((c, items::entity_of(world, c)?)))
            .filter(|&(_, e)| {
                world
                    .get::<Character>(e)
                    .is_some_and(|c| c.alive && !c.removed && !c.incapacitated)
                    && conduct::sub_of(world, e) == Some(self.sub)
            })
            .map(|(c, e)| (c, skill_level(world, e, "weapons")))
            .collect();
        let pods = usable(sim, self.sub, POD).len();
        if able.len() < LEAST_CREW || pods == 0 {
            self.end_boarding(sim);
            return false;
        }
        let count = (able.len() / 3).min(pods).min(MOST_BOARDERS);
        able.sort_by(|a, b| b.1.total_cmp(&a.1));
        self.boarding.pending = able.into_iter().take(count).map(|(c, _)| c).collect();
        for c in self.boarding.pending.clone() {
            self.order_boarder(sim, c, PREPARE, "", None);
        }
        true
    }

    fn order_boarder(
        &self,
        sim: &mut Simulation,
        c: EntityId,
        kind: &str,
        option: &str,
        target: Option<EntityId>,
    ) {
        let Some(prefab) = sim.order_prefabs().get(kind).cloned() else {
            tracing::warn!("there is no order \"{kind}\": nobody is told to board");
            return;
        };
        let mut order = Order::new(prefab);
        order.option = option.to_owned();
        order.giver = Some(self.commander);
        order.target = target.map_or(OrderTarget::None, OrderTarget::Entity);
        sim.set_character_order(c, order, true);
    }

    /// Step 2: the first boarder goes to a pod.
    pub(super) fn send_boarder(&mut self, sim: &mut Simulation) {
        self.boarding.waited = 0.0;
        self.boarding.step = Step::Nothing;
        let launchers: Vec<Entity> = self
            .boarding
            .launchers
            .iter()
            .filter_map(|&l| items::entity_of(sim.world(), l))
            .collect();
        let launcher = launchers
            .into_iter()
            .find(|&l| self.aimed_at(sim.world_mut(), l, false).is_some());
        let boarder = self
            .boarding
            .pending
            .first()
            .and_then(|&c| items::entity_of(sim.world(), c));
        let (Some(launcher), Some(boarder)) = (launcher, boarder) else {
            self.end_boarding(sim);
            return;
        };
        let loaders = gunner::loaders(sim.world(), launcher);
        let Some(&loader) = loaders.first() else {
            return;
        };
        let loaded = loaders.iter().any(|&l| pod_in(sim.world(), l).is_some());
        let kind = if loaded {
            let world = sim.world();
            let near = GoTo::item_close_enough(world, loader, 0.0);
            let mut g = GoTo::new(GoToTarget::Entity(loader), near);
            g.priority = Some(WALK_PRIORITY);
            Kind::GoTo(Box::new(g))
        } else {
            let Some(pod) = self.pod_for(sim, boarder) else {
                self.end_boarding(sim);
                return;
            };
            let mut m = MoveItem::fetching(pod, loader, true);
            m.room = Some(Room::default());
            Kind::MoveItem(Box::new(m))
        };
        let task = add_task(sim.world_mut(), boarder, |uid| {
            let mut o = Objective::new(uid, "board", kind);
            o.base_priority = LOAD_PRIORITY;
            o
        });
        if let Some(task) = task {
            self.boarding.step = Step::Loading {
                launcher,
                loader,
                task,
            };
        }
    }

    /// The closest pod a boarder can get.
    fn pod_for(&self, sim: &Simulation, boarder: Entity) -> Option<Entity> {
        let world = sim.world();
        let at = items::world_pos(world, boarder)?;
        let far = |e: Entity| {
            items::world_pos(world, e).map_or(f32::INFINITY, |p| (p[0] - at[0]).hypot(p[1] - at[1]))
        };
        usable(sim, self.sub, POD)
            .into_iter()
            .filter(|&p| {
                let holder = items::root_of(world, p);
                holder == boarder
                    || (world.get::<Character>(holder).is_none()
                        && nav::interactable(world, boarder, p))
            })
            .min_by(|&a, &b| far(a).total_cmp(&far(b)))
    }

    /// One tick of the first boarder's way into the pod and out.
    pub(super) fn board(&mut self, sim: &mut Simulation) {
        let boarder = self
            .boarding
            .pending
            .first()
            .and_then(|&c| items::entity_of(sim.world(), c));
        match self.boarding.step {
            Step::Nothing => {}
            Step::Loading {
                launcher,
                loader,
                task,
            } => {
                let Some(b) = boarder else {
                    self.end_boarding(sim);
                    return;
                };
                if has_task(sim.world(), b, task) {
                    return;
                }
                let pod = pod_in(sim.world(), loader);
                let target = self.aimed_at(sim.world_mut(), launcher, true);
                let (Some(pod), Some(target)) = (pod, target) else {
                    self.end_boarding(sim);
                    return;
                };
                try_interact(sim.world_mut(), b, pod, Force::Use);
                // Or it would get out again.
                with_brain(sim.world_mut(), b, |brain| brain.pause = LAUNCH_DELAY);
                self.boarding.step = Step::Inside {
                    launcher,
                    pod,
                    target,
                    left: LAUNCH_DELAY,
                };
            }
            Step::Inside {
                launcher,
                pod,
                target,
                left,
            } => {
                if left > STEP as f32 {
                    self.boarding.step = Step::Inside {
                        launcher,
                        pod,
                        target,
                        left: left - STEP as f32,
                    };
                    return;
                }
                self.boarding.step = Step::Nothing;
                if let Some(b) = boarder {
                    self.launch(sim, b, launcher, pod, target);
                }
            }
        }
    }

    fn launch(
        &mut self,
        sim: &mut Simulation,
        boarder: Entity,
        launcher: Entity,
        pod: Entity,
        target: usize,
    ) {
        let world = sim.world_mut();
        if world.get_entity(launcher).is_err() || world.get_entity(pod).is_err() {
            return;
        }
        let inside = |w: &World| {
            w.get::<Interactor>(boarder)
                .is_some_and(|i| i.selected == Some(pod))
        };
        if !inside(world) {
            try_interact(world, boarder, pod, Force::Use);
        }
        turret::try_launch(world, launcher, None, false);
        with_brain(world, boarder, |brain| brain.fearless = true);
        let Some(&c) = self.boarding.pending.first() else {
            return;
        };
        dismiss_where(sim, c, |o| o.identifier() == PREPARE);
        match self.reactor_to_blow_up(sim, target) {
            Some(r) => self.order_boarder(sim, c, "operatereactor", "blowup", Some(r)),
            None => self.order_boarder(sim, c, "assaultenemy", "", None),
        }
        self.boarding.pending.remove(0);
        if self.boarding.pending.is_empty() {
            self.end_boarding(sim);
        } else {
            self.send_boarder(sim);
        }
    }

    /// The reactor of an outpost connected to the target, if nobody has it.
    fn reactor_to_blow_up(&self, sim: &Simulation, target: usize) -> Option<EntityId> {
        let world = sim.world();
        let access = world.get_resource::<SubAccess>()?;
        let outpost = sim
            .connected_submarines(target)
            .into_iter()
            .find(|&s| access.0.get(s).is_some_and(|i| i.outpost))?;
        let reactor = usable(sim, outpost, "reactor")
            .into_iter()
            .filter(|&e| world.get::<crate::sim::ReactorState>(e).is_some())
            .find_map(|e| id_of(world, e))?;
        let taken = self.crew.iter().any(|&c| {
            items::entity_of(world, c).is_some_and(|e| super::active(world, e))
                && sim
                    .character_orders(c)
                    .iter()
                    .any(|o| o.option == "blowup" && o.target_entity() == Some(reactor))
        });
        (!taken).then_some(reactor)
    }

    /// Step 3: it takes too long; `dt` = the time since the last look.
    pub(super) fn wait_for_launch(&mut self, sim: &mut Simulation, dt: f32) {
        self.boarding.waited += dt;
        if self.boarding.waited >= LONGEST_WAIT {
            self.end_boarding(sim);
        }
    }

    /// The attempt is over. The original also starts a cooldown, which
    /// never has an effect (§4.1).
    pub(super) fn end_boarding(&mut self, sim: &mut Simulation) {
        for c in std::mem::take(&mut self.boarding.pending) {
            dismiss_where(sim, c, |o| o.identifier() == PREPARE);
        }
        self.navigation.look_again();
        self.boarding.step = Step::Nothing;
        self.boarding.waited = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::touches;

    #[test]
    fn rooms_in_range() {
        let room = ([1000.0, 0.0], [400.0, 200.0]);
        assert!(touches([0.0, 0.0], 800.0, room.0, room.1), "its edge");
        assert!(!touches([0.0, 0.0], 799.0, room.0, room.1));
        assert!(touches([1000.0, 50.0], 0.0, room.0, room.1), "inside");
    }
}
