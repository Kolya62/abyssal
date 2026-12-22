// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What an outpost's repair service measures and does: the damage of the
//! walls, the seconds of work the devices need, and putting both right.
//!
//! Rules: docs/specs/campaign-ui/03-upgrades-shipyard.md §5.1;
//! docs/specs/round-flow.md §5.4 step 2; docs/specs/wall-damage.md §4.5.

use bevy_ecs::prelude::Entity;

use super::{ItemRepair, damage};
use crate::EntityId;
use crate::sim::walls::{DamageFlags, WallState};
use crate::sim::{EntityOrder, ItemCondition, Simulation, SubIndex};

impl Simulation {
    /// The damage of every wall section of these submarines together.
    pub fn wall_damage_of(&self, subs: &[usize]) -> f32 {
        self.world()
            .resource::<EntityOrder>()
            .structures
            .iter()
            .filter_map(|&e| self.world().get::<WallState>(e))
            .filter(|w| subs.contains(&w.sub))
            .flat_map(|w| &w.sections)
            .map(|s| s.damage)
            .sum()
    }

    fn repairable_of(&self, subs: &[usize]) -> Vec<Entity> {
        let world = self.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .copied()
            .filter(|&e| {
                world
                    .get::<SubIndex>(e)
                    .is_some_and(|s| subs.contains(&s.0))
                    && world
                        .get::<ItemRepair>(e)
                        .is_some_and(|r| !r.units.is_empty())
            })
            .collect()
    }

    /// The seconds a skilled hand needs for the devices of these
    /// submarines.
    pub fn repair_seconds_of(&self, subs: &[usize]) -> f32 {
        let world = self.world();
        self.repairable_of(subs)
            .into_iter()
            .filter_map(|e| {
                let unit = world.get::<ItemRepair>(e)?.units.first()?;
                let c = world.get::<ItemCondition>(e)?;
                let missing = if c.max > 0.0 {
                    1.0 - c.value / c.max
                } else {
                    0.0
                };
                Some(unit.def.fix_duration_high_skill * missing)
            })
            .sum()
    }

    /// Takes the damage off every wall of these submarines, without sound
    /// or effect.
    pub fn repair_walls_of(&mut self, subs: &[usize]) {
        let sections: Vec<(EntityId, usize)> = self
            .world()
            .resource::<EntityOrder>()
            .structures
            .iter()
            .filter_map(|&e| self.world().get::<WallState>(e))
            .filter(|w| subs.contains(&w.sub))
            .flat_map(|w| {
                let damaged = w.sections.iter().enumerate();
                damaged
                    .filter(|(_, s)| s.damage > 0.0)
                    .map(|(i, _)| (w.id, i))
            })
            .collect();
        for (id, i) in sections {
            let quiet = DamageFlags {
                create_network_event: false,
                create_explosion_effect: false,
                ..DamageFlags::default()
            };
            self.set_wall_damage(id, i, 0.0, None, quiet);
        }
    }

    /// Puts every device of these submarines into full condition.
    pub fn repair_items_of(&mut self, subs: &[usize]) {
        for e in self.repairable_of(subs) {
            damage::restore(self.world_mut(), e);
        }
    }
}
