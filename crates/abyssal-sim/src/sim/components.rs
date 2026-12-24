// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Components and resources shared by the tick systems (ADR 0013).

use abyssal_core::collections::HashMap;

use abyssal_core::random::MtRandom;
use bevy_ecs::prelude::{Component, Entity, Resource};

use crate::{EntityId, PhysicsScene, Rect};

/// The original's 16-bit entity id.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GameId(pub EntityId);

/// The submarine index of an entity outside every submarine where a plain
/// index is stored; such an entity has no [`SubIndex`] and its rectangle is
/// in world coordinates.
pub const NO_SUB: usize = usize::MAX;

/// Index of the submarine the entity belongs to (load order).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubIndex(pub usize);

/// The entity's rectangle in its submarine's local space (top-left, Y up).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LocalRect(pub Rect);

/// The item was made during the round (or at its start): it is in no
/// document the round was loaded from, though its id can be there, left by
/// an item that is gone.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct MadeLater;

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
    /// The condition setter (`repair.md` §1.2 steps 2, 5–8): a non-finite
    /// value is ignored; otherwise the value is stored clamped to
    /// [0, max]. When the unclamped value is nearly equal to the previous
    /// condition (relative tolerance 10⁻⁶, absolute when one side is 0)
    /// the bookkeeping is skipped. Returns true when the value crossed 0
    /// (reached 0 from above, or rose above 0 from 0), which flags the
    /// item's power connections (`power.md` §3.5) and runs OnBroken.
    ///
    /// The original compares with the last *recorded* condition, which a
    /// skipped write does not advance; this compares with the previous
    /// stored value (the same for every write that is not itself below the
    /// tolerance).
    pub fn set(&mut self, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let old = self.value;
        let v = value.clamp(0.0, self.max.max(0.0));
        self.value = v;
        if nearly_equal(value, old, CONDITION_TOLERANCE) {
            return false;
        }
        (old <= 0.0) != (v <= 0.0)
    }

    /// Full condition (`repair.md` §1.1): nearly equal to the max with a
    /// relative tolerance of 10⁻⁴.
    pub fn is_full(&self) -> bool {
        nearly_equal(self.value, self.max, FULL_TOLERANCE)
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

// Matches original behaviour: condition setter and full-condition
// tolerances (`repair.md` §1.1, §1.2, §14).
const CONDITION_TOLERANCE: f32 = 1e-6;
const FULL_TOLERANCE: f32 = 1e-4;

/// Relative float comparison (`repair.md` §1.1): exact equality, or both
/// sides near 0, or |a − b| ÷ (|a| + |b|) below `epsilon`; absolute when one
/// side is 0.
pub fn nearly_equal(a: f32, b: f32, epsilon: f32) -> bool {
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 || (a.abs() + b.abs()) < f32::MIN_POSITIVE {
        return diff < epsilon;
    }
    diff / (a.abs() + b.abs()) < epsilon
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
