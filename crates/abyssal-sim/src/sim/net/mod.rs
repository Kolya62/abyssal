// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The simulation's part in a multiplayer round: which side this machine plays, and the accessors
//! the network layer needs and nothing else does.
//!
//! Rules: ADR 0033, `docs/specs/net-client-simulation.md`.
//!
//! The simulation knows nothing about messages. A server's simulation runs like a single-player
//! one. A client's runs only what can be predicted (movement, water, machines); whatever decides
//! something — damage, the AI, spawning, wear — waits for the server.

pub mod actions;
pub mod characters;
pub mod crew;
pub mod death;
pub mod deeds;
pub mod hulls;
pub mod inventories;
pub mod items;
pub mod machines;
pub mod overview;
pub mod panels;
pub mod players;
pub mod properties;
pub mod shuttle;
pub mod spawns;
pub mod stains;

/// An entity of the simulation's world, and what it is made of.
pub use bevy_ecs::prelude::{Component, Entity};
use bevy_ecs::prelude::{Resource, World};

pub use actions::{NetAction, PlanterWork, ProjectileShot};

use super::Simulation;
use super::characters::health::Healths;
use super::decals::DecalRegistry;
use super::fire::Fires;

/// The side this machine plays in a round.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NetRole {
    /// Single player: everything is decided here.
    #[default]
    Alone,
    /// The server of a multiplayer round: everything is decided here, for everyone.
    Server,
    /// A client: the server decides.
    Client,
}

/// Whether the server decides instead of this simulation.
#[must_use]
pub fn is_client(world: &World) -> bool {
    world
        .get_resource::<NetRole>()
        .is_some_and(|r| *r == NetRole::Client)
}

/// The change under way comes from the server.
#[derive(Resource, Debug, Default)]
struct Told(bool);

/// Whether this simulation must leave a decision to the server: it is a client's, and the server
/// has not just told it to do this.
#[must_use]
pub fn must_wait(world: &World) -> bool {
    is_client(world) && !world.get_resource::<Told>().is_some_and(|t| t.0)
}

impl Simulation {
    /// Does something the server has decided: within `f` a client's simulation may do what it
    /// otherwise waits for.
    pub fn as_told<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before =
            std::mem::replace(&mut self.world_mut().get_resource_or_init::<Told>().0, true);
        let result = f(self);
        self.world_mut().get_resource_or_init::<Told>().0 = before;
        result
    }

    /// Sets the side this simulation plays (before its first tick).
    pub fn set_net_role(&mut self, role: NetRole) {
        self.set_multiplayer(role != NetRole::Alone);
        let mut wiring = self.wiring_settings();
        wiring.multiplayer = role != NetRole::Alone;
        self.set_wiring_settings(wiring);
        self.set_event_role(role);
        let world = self.world_mut();
        world.insert_resource(role);
        world.resource_mut::<Fires>().authority = role != NetRole::Client;
        if let Some(mut decals) = world.get_resource_mut::<DecalRegistry>() {
            decals.authority = role != NetRole::Client;
        }
        if let Some(mut healths) = world.get_resource_mut::<Healths>() {
            for h in healths.0.values_mut() {
                h.told_when_dead = role == NetRole::Client;
            }
        }
    }

    /// The side this simulation plays.
    #[must_use]
    pub fn net_role(&self) -> NetRole {
        self.world()
            .get_resource::<NetRole>()
            .copied()
            .unwrap_or_default()
    }
}
