// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The simulation's live ECS world as a networked-position store (ADR 0033).
//!
//! [`GameWorld`] wraps the running `Simulation`'s `bevy_ecs` world (`abyssal_sim::sim::EcsWorld`)
//! and implements the [`PhysicsBodyStore`] and [`CharacterColliderStore`] seams, so the game session
//! applies received `EntityPosition` updates straight onto the live world. This is the runtime-world
//! context the character path needed: a character's collider is an ECS `Ragdoll` body, resolved
//! `id → EntityIndex → Entity → Ragdoll.collider().body`, while item and submarine bodies come from
//! the `Physics` scene resource.
//!
//! Construct one per apply pass from `simulation.world_mut()`, use it with
//! [`apply_entity_physics_position`](crate::apply_entity_physics_position) /
//! [`apply_entity_character_position`](crate::apply_entity_character_position), then drop it.

use abyssal_physics::{BodyHandle, World};
use abyssal_sim::EntityId;
use abyssal_sim::sim::{EcsWorld, EntityIndex, Physics, Ragdoll};

use crate::body_sync::{CharacterColliderStore, PhysicsBodyStore};

/// A borrow of the simulation's live ECS world, exposing it as the networked-position stores.
///
/// The `Physics` and `EntityIndex` resources are always inserted when a `Simulation` is built, so
/// [`PhysicsBodyStore::physics_world`] never fails to find the physics world.
pub struct GameWorld<'a> {
    world: &'a mut EcsWorld,
}

impl<'a> GameWorld<'a> {
    /// Wraps a simulation's ECS world (`simulation.world_mut()`).
    pub fn new(world: &'a mut EcsWorld) -> Self {
        Self { world }
    }
}

impl PhysicsBodyStore for GameWorld<'_> {
    fn physics_world(&mut self) -> &mut World {
        // The `Physics` resource is inserted for every built `Simulation`.
        self.world
            .resource_mut::<Physics>()
            .into_inner()
            .0
            .solver_mut()
    }

    fn body_handle(&self, entity_id: u16) -> Option<BodyHandle> {
        let physics = self.world.get_resource::<Physics>()?;
        let id = EntityId(entity_id);
        // An item body, or a submarine body (both keyed by entity id in the scene).
        physics
            .0
            .body(id)
            .or_else(|| physics.0.submarine_body_by_id(id))
    }
}

impl CharacterColliderStore for GameWorld<'_> {
    fn character_collider_handle(&self, entity_id: u16) -> Option<BodyHandle> {
        // id → entity (the shared id registry) → the character's active collider body.
        let entity = self
            .world
            .get_resource::<EntityIndex>()?
            .get(EntityId(entity_id))?;
        let ragdoll = self.world.get::<Ragdoll>(entity)?;
        Some(ragdoll.collider()?.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstream::BitWriter;
    use crate::replication::{EntityPositionHeader, EntityPositionUpdate, PhysicsBodyState};
    use crate::{apply_entity_character_position, apply_entity_physics_position};
    use abyssal_content::prefabs::MapPrefabs;
    use abyssal_sim::{SimOptions, Simulation, World as Records};

    fn physics_body_update(entity_id: u16) -> EntityPositionUpdate {
        let state = PhysicsBodyState {
            sim_position: [1.0, 2.0],
            awake: true,
            fixed_rotation: false,
            rotation: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
        };
        let mut w = BitWriter::new();
        state.write(&mut w);
        EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: true,
                prefab_uint_id: 0,
                entity_id,
            },
            body: w.finish(),
        }
    }

    /// The game-world context wires onto a real (empty) `Simulation`: the `Physics`/`EntityIndex`
    /// resources are present (so `physics_world` does not panic), and an id with no body resolves to
    /// "not found" rather than an error, on both the physics and character paths.
    #[test]
    fn game_world_wires_onto_a_real_simulation() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());

        let mut game = GameWorld::new(sim.world_mut());
        // Resources resolve on the live world.
        assert_eq!(game.body_handle(123), None);
        assert_eq!(game.character_collider_handle(123), None);
        let _ = game.physics_world(); // present, no panic

        // Dispatch of an unknown id is graceful on both paths.
        let update = physics_body_update(123);
        assert_eq!(apply_entity_physics_position(&mut game, &update), Ok(false));
        assert_eq!(
            apply_entity_character_position(&mut game, &update),
            Ok(None)
        );
    }
}
