// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The outpost power-up at the end of level generation: the outpost's
//! reactors are switched on with automatic temperature, then its powered
//! items run a fixed number of power and item steps so the outpost starts
//! the round lit, powered and with its reactor warmed up.
//! Rules: `docs/specs/outpost-generation.md` §17.

use abyssal_core::collections::HashSet;

use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::reactor::ReactorState;
use crate::sim::components::{EntityOrder, SubIndex};
use crate::sim::power::PowerNet;
use crate::sim::{GameId, Simulation, TickSet};

// Matches original behaviour: 600 fixed steps of power solve + item updates
// (§17).
const POWER_UP_STEPS: usize = 600;

/// While present, the item stage updates only these items (the power-up's
/// captured list, §17).
#[derive(Resource, Debug, Default)]
pub(crate) struct ItemLoopOnly(pub HashSet<Entity>);

/// The stages the power-up runs: draw inputs and the power solve, the item
/// loop, and the deferred signals the items send.
fn power_up_schedule() -> Schedule {
    let mut schedule = Schedule::default();
    schedule.set_executor(bevy_ecs::schedule::SingleThreadedExecutor::new());
    schedule.configure_sets(TickSet::Power.before(TickSet::Items));
    schedule.configure_sets(TickSet::Items.before(TickSet::Deferred));
    crate::sim::power::add_systems(&mut schedule);
    super::add_systems(&mut schedule);
    crate::sim::items::add_systems(&mut schedule);
    crate::sim::signals::add_systems(&mut schedule);
    schedule
}

/// What [`Simulation::power_up_outpost`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PowerUpReport {
    /// Reactors switched on.
    pub reactors: usize,
    /// Powered items updated in each step.
    pub items: usize,
}

impl Simulation {
    /// Powers up the outpost submarine `sub` (`outpost-generation.md` §17):
    /// its reactors on with automatic temperature, then 600 steps of the
    /// power solve followed by updates of the sub's powered items, captured
    /// before the first step. Other subs' items do not update; the round
    /// clock does not advance.
    pub fn power_up_outpost(&mut self, sub: usize) -> PowerUpReport {
        let world = &mut self.world;
        let mut report = PowerUpReport::default();
        let mut reactors = world.query::<(&SubIndex, &mut ReactorState)>();
        for (s, mut r) in reactors.iter_mut(world) {
            if s.0 == sub {
                r.power_on = true;
                r.auto_temp = true;
                report.reactors += 1;
            }
        }
        let items = powered_items(world, sub);
        report.items = items.len();
        if items.is_empty() {
            return report;
        }
        world.insert_resource(ItemLoopOnly(items));
        let mut schedule = power_up_schedule();
        for _ in 0..POWER_UP_STEPS {
            schedule.run(world);
        }
        world.remove_resource::<ItemLoopOnly>();
        report
    }
}

/// The sub's items with a powered component, in item order.
fn powered_items(world: &mut World, sub: usize) -> HashSet<Entity> {
    let order = world.resource::<EntityOrder>().items.clone();
    let net = world.resource::<PowerNet>();
    order
        .into_iter()
        .filter(|&e| {
            world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub)
                && world
                    .get::<GameId>(e)
                    .is_some_and(|id| net.first_device(id.0).is_some())
        })
        .collect()
}
