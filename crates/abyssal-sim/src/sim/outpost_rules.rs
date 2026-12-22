// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What visitors may not do to an outpost: rewire its devices and take
//! them off the walls.
//!
//! Rules: docs/specs/outpost-generation.md §17.2.

use bevy_ecs::prelude::{Component, Entity, World};

use super::interaction::ItemInteract;
use super::wiring::PanelState;
use super::{EntityOrder, Simulation, SubIndex};

/// The item stays on its wall whoever wants to take it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Fastened;

/// An attached item may be taken off its wall (`inventory.md` §7.4).
pub(crate) fn detachable(world: &World, item: Entity) -> bool {
    world.get::<Fastened>(item).is_none()
        && !world
            .get::<PanelState>(item)
            .is_some_and(PanelState::effectively_locked)
}

impl Simulation {
    /// The submarine is an outpost of an outpost level (not one beside the
    /// exits of an ordinary level).
    pub fn is_the_outpost(&self, sub: usize) -> bool {
        let world = self.world();
        world
            .get_resource::<super::npcs::NpcState>()
            .is_some_and(|n| n.outpost_level)
            && world
                .get_resource::<super::info::SubAccess>()
                .and_then(|a| a.0.get(sub))
                .is_some_and(|s| s.outpost)
    }

    /// Secures the devices of an outpost and of what belongs to it: they
    /// stay on their walls, and unless `rewireable` their wires stay put.
    pub fn secure_outpost(&mut self, sub: usize, rewireable: bool) {
        let world = self.world_mut();
        let items = world.resource::<EntityOrder>().items.clone();
        for e in items {
            let own = world
                .get::<SubIndex>(e)
                .is_some_and(|s| s.0 == sub || super::ai::conduct::part_of(world, s.0, sub));
            if !own {
                continue;
            }
            if !rewireable && let Some(mut p) = world.get_mut::<PanelState>(e) {
                p.temp_locked = true;
            }
            let fastened = world.get::<ItemInteract>(e).is_some_and(|i| {
                i.attached && !i.components.iter().any(|c| c.name == "levelresource")
            });
            if fastened {
                world.entity_mut(e).insert(Fastened);
            }
        }
    }
}
