// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Whose characters are players'. Alone it is the controlled one; on a server nobody is controlled,
//! and the session names the clients' characters.
//!
//! Rules: `docs/specs/net-missions.md` §6.

use bevy_ecs::prelude::{Entity, Resource, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::crew::CrewState;
use crate::sim::weapons::entity_of;

/// The characters of a server's clients.
#[derive(Resource, Debug, Default)]
struct ClientCharacters(Vec<EntityId>);

/// The players' characters.
#[must_use]
pub fn players(world: &World) -> Vec<Entity> {
    let clients = world.get_resource::<ClientCharacters>();
    let own = world
        .get_resource::<CrewState>()
        .and_then(|c| c.controlled)
        .into_iter();
    own.chain(clients.into_iter().flat_map(|c| c.0.iter().copied()))
        .filter_map(|id| entity_of(world, id))
        .collect()
}

/// [`Simulation::session_crew`].
pub(crate) fn session_crew(world: &World) -> Vec<EntityId> {
    let mut crew = world
        .get_resource::<CrewState>()
        .map(|c| c.members.clone())
        .unwrap_or_default();
    if let Some(clients) = world.get_resource::<ClientCharacters>() {
        for c in &clients.0 {
            if !crew.contains(c) {
                crew.push(*c);
            }
        }
    }
    crew
}

/// Whether a player controls this character.
#[must_use]
pub fn is_player(world: &World, e: Entity) -> bool {
    players(world).contains(&e)
}

impl Simulation {
    /// Names the characters of a server's clients.
    pub fn set_client_characters(&mut self, mut characters: Vec<EntityId>) {
        // The order must not depend on who joined when.
        characters.sort_unstable();
        let mut known = self.world_mut().get_resource_or_init::<ClientCharacters>();
        if known.0 != characters {
            known.0 = characters;
        }
    }

    /// The players' characters: the controlled one, on a server those of the clients.
    #[must_use]
    pub fn players(&self) -> Vec<EntityId> {
        let clients = self.world().get_resource::<ClientCharacters>();
        let clients = clients.into_iter().flat_map(|c| c.0.iter().copied());
        self.controlled().into_iter().chain(clients).collect()
    }

    /// Everybody whose talents and deeds count for the campaign: the crew list, and on a server the
    /// clients' characters, who are not in it.
    #[must_use]
    pub fn session_crew(&self) -> Vec<EntityId> {
        session_crew(self.world())
    }
}
