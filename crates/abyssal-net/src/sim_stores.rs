// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wires the simulation's physics scene into the `EntityPosition` apply seams (ADR 0033).
//!
//! `abyssal-net` sits above `abyssal-sim` in the §4 dependency direction, so the blanket
//! implementation of [`PhysicsBodyStore`] for [`abyssal_sim::PhysicsScene`] lives here (the trait is
//! local to `abyssal-net`, the type foreign — allowed by the orphan rule). The scene already keys
//! item bodies by entity id (`body`) and owns the solver world (`solver_mut`), so the mapping is a
//! direct delegation; this is what the game session calls to apply received submarine/item
//! positions.
//!
//! Item bodies are keyed by entity id in the scene's item-body map (`body`), and submarines by their
//! entity id too (`submarine_body_by_id`), so both resolve here. A character's collider body is
//! **not** owned by the scene (it is an ECS ragdoll body), so [`CharacterColliderStore`] is not
//! implemented for the scene; the character store will be an ECS-aware context (tracked in
//! `HANDOFF.md`).
//!
//! [`CharacterColliderStore`]: crate::CharacterColliderStore

use abyssal_physics::{BodyHandle, World};
use abyssal_sim::{EntityId, PhysicsScene};

use crate::body_sync::PhysicsBodyStore;

impl PhysicsBodyStore for PhysicsScene {
    fn physics_world(&mut self) -> &mut World {
        self.solver_mut()
    }

    fn body_handle(&self, entity_id: u16) -> Option<BodyHandle> {
        let id = EntityId(entity_id);
        // An item body, or a submarine body (submarines are keyed by load index internally).
        self.body(id).or_else(|| self.submarine_body_by_id(id))
    }
}
