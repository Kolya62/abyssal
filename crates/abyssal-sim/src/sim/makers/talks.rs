// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What people at some workstations talk about: an event of the game that
//! runs while somebody works there, with them as its speakers.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §2.

use abyssal_core::collections::HashMap;
use bevy_ecs::prelude::{Entity, Resource};

use super::{Book, Makers};
use crate::sim::Simulation;
use crate::sim::events::EventManager;

/// The running events by workstation.
#[derive(Resource, Debug, Default)]
struct Talks(HashMap<Entity, u64>);

/// Starts and ends the talks, and tells them who speaks.
pub(super) fn update(sim: &mut Simulation) {
    let world = sim.world_mut();
    let Some(book) = world.get_resource::<Book>() else {
        return;
    };
    let mut wanted: Vec<(Entity, [String; 2], Vec<Entity>)> = Vec::new();
    for &e in &book.items {
        let parts = world.get::<Makers>(e).into_iter().flat_map(|m| &m.0);
        for m in parts {
            if let Some((event, tag)) = m.def.station().and_then(|s| s.talk.clone()) {
                wanted.push((e, [event, tag], m.workers.clone()));
            }
        }
    }
    if wanted.is_empty() {
        return;
    }
    let Some(mut events) = world.remove_resource::<EventManager>() else {
        return;
    };
    let mut talks = world.remove_resource::<Talks>().unwrap_or_default();
    talks.0.retain(|e, _| wanted.iter().any(|w| w.0 == *e));
    for (station, [event, tag], speakers) in &wanted {
        let now = talks.0.get(station).copied();
        match events.keep_talk(sim, now, (event, tag), speakers) {
            Some(uid) => talks.0.insert(*station, uid),
            None => talks.0.remove(station),
        };
    }
    let world = sim.world_mut();
    world.insert_resource(talks);
    world.insert_resource(events);
}
