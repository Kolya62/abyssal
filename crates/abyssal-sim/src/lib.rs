// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game world: map entities (structures, items, hulls, gaps,
//! waypoints) and the submarines that hold them.
//!
//! Phase 3 covers loading submarines with the original's entity ids
//! (`docs/specs/submarine-format.md`) and the first physics layer
//! ([`physics`], `docs/specs/physics.md` §3, §6); the other simulation
//! systems come later (`docs/ARCHITECTURE.md` §8).

pub mod entities;
pub mod ids;
pub mod legacy;
pub mod level_bodies;
pub mod level_forces;
pub mod outpost;
pub mod physics;
pub mod renumber;
pub mod sim;
pub mod submarine;
mod submarine_edit;
pub mod upgrades;

/// Vectors of the physics world, e.g. what steering works with.
pub use abyssal_physics::Vec2;
pub use entities::{EntityKind, MapEntity, Rect};
pub use ids::{EntityId, EntityIds, IdError, IdRemap};
pub use physics::{ItemTransform, PhysicsScene, SceneOptions};
pub use sim::{SimOptions, SimSnapshot, Simulation};
pub use submarine::{LoadError, Submarine, World, draw_wearables, wearable_draws};
pub use submarine_edit::flip_x;
