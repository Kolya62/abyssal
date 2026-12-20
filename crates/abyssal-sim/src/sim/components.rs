// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Components and resources shared by the tick systems (ADR 0013).

use std::collections::HashMap;

use abyssal_core::random::MtRandom;
use bevy_ecs::prelude::{Component, Entity, Resource};

use crate::{EntityId, PhysicsScene, Rect};

/// The original's 16-bit entity id.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GameId(pub EntityId);

/// Index of the submarine the entity belongs to (load order).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubIndex(pub usize);

/// The entity's rectangle in its submarine's local space (top-left, Y up).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LocalRect(pub Rect);

/// Disabled entities (`IsDisabled`): present but inactive.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Disabled;

/// A structure and its prefab index.
#[derive(Component, Debug, Clone, Copy)]
pub struct StructureRef {
    /// Index into the structure prefabs.
    pub prefab: usize,
}

/// An item and its prefab index.
#[derive(Component, Debug, Clone, Copy)]
pub struct ItemRef {
    /// Index into the item prefabs.
    pub prefab: usize,
}

/// An item's condition (`game-loop.md` §3.4). The authoritative value:
/// systems that cache it (power) re-read it every tick.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ItemCondition {
    /// Current condition, 0 … `max`.
    pub value: f32,
    /// Maximum condition (prefab `health`).
    pub max: f32,
}

impl ItemCondition {
    /// The condition setter: clamps to [0, max] and ignores changes below
    /// 10⁻⁶ (and NaN). Returns true when the value crossed 0 (reached 0
    /// from above, or rose above 0 from 0), which flags the item's power
    /// connections (`power.md` §3.5).
    pub fn set(&mut self, value: f32) -> bool {
        if value.is_nan() {
            return false;
        }
        let v = value.clamp(0.0, self.max.max(0.0));
        if (v - self.value).abs() < 1e-6 {
            return false;
        }
        let was_broken = self.value <= 0.0;
        self.value = v;
        was_broken != (v <= 0.0)
    }

    /// Condition ÷ max condition (0 when the max is not positive).
    pub fn ratio(&self) -> f32 {
        if self.max > 0.0 {
            self.value / self.max
        } else {
            0.0
        }
    }
}

/// Maps game ids to ECS entities.
#[derive(Resource, Debug, Default)]
pub struct EntityIndex(pub HashMap<EntityId, Entity>);

impl EntityIndex {
    /// The entity with game id `id`.
    pub fn get(&self, id: EntityId) -> Option<Entity> {
        self.0.get(&id).copied()
    }
}

/// The original's entity lists, in creation order (`game-loop.md` §3).
#[derive(Resource, Debug, Default)]
pub struct EntityOrder {
    /// Hulls.
    pub hulls: Vec<Entity>,
    /// Gaps.
    pub gaps: Vec<Entity>,
    /// Structures.
    pub structures: Vec<Entity>,
    /// Items.
    pub items: Vec<Entity>,
    /// Characters (also the ragdoll list, `ragdoll.md` §1).
    pub characters: Vec<Entity>,
}

/// The physics scene of phase 3, stepped by [`crate::sim::TickSet::Physics`].
#[derive(Resource)]
pub struct Physics(pub PhysicsScene);

/// Ticks run so far.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct TickCount(pub u64);

/// The unsynced random stream (`game-loop.md` §8.1). Any generator is
/// allowed there; a seeded one keeps runs reproducible.
#[derive(Resource, Debug)]
pub struct Unsynced(pub MtRandom);
