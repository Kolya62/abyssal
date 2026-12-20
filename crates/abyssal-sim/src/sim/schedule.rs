// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The tick schedule: system sets in the original's order.
//! Rules: ADR 0011, ADR 0013, `docs/specs/game-loop.md` §2–§3, §11.

use bevy_ecs::schedule::{IntoScheduleConfigs, Schedule, SingleThreadedExecutor, SystemSet};

/// The stages of one tick, in the order they run.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TickSet {
    /// Incoming network messages applied, scripting pre-update hooks.
    NetworkApply,
    /// Correction smoothing of network-corrected bodies.
    BodySmoothing,
    /// Round timer, events, game mode, missions.
    Session,
    /// The level (level objects, level walls).
    Level,
    /// Characters in list order (health, control, AI decision).
    Characters,
    /// Delayed, then duration status effects.
    StatusEffects,
    /// Previous transforms captured for interpolation.
    CapturePrevious,
    /// Hulls in list order (oxygen, waves, pressure).
    Hulls,
    /// Structures.
    Structures,
    /// Gaps in shuffled order with throttling.
    Gaps,
    /// Power grids solved.
    Power,
    /// Items in list order with synchronous signals.
    Items,
    /// Queued spawns and removals.
    SpawnQueue,
    /// Animation, ragdolls and submarine bodies.
    Animation,
    /// One physics step.
    Physics,
    /// Post-step animation.
    PostPhysics,
    /// Network writing (wall-clock rate).
    NetworkWrite,
    /// Deferred work and scripting post-update hooks.
    Deferred,
}

impl TickSet {
    /// Every set in tick order.
    pub const ORDER: [TickSet; 18] = [
        TickSet::NetworkApply,
        TickSet::BodySmoothing,
        TickSet::Session,
        TickSet::Level,
        TickSet::Characters,
        TickSet::StatusEffects,
        TickSet::CapturePrevious,
        TickSet::Hulls,
        TickSet::Structures,
        TickSet::Gaps,
        TickSet::Power,
        TickSet::Items,
        TickSet::SpawnQueue,
        TickSet::Animation,
        TickSet::Physics,
        TickSet::PostPhysics,
        TickSet::NetworkWrite,
        TickSet::Deferred,
    ];
}

/// An empty tick schedule with the sets chained in [`TickSet::ORDER`] and
/// the single-threaded executor (ADR 0013).
pub fn tick_schedule() -> Schedule {
    let mut schedule = Schedule::default();
    schedule.set_executor(SingleThreadedExecutor::new());
    for pair in TickSet::ORDER.windows(2) {
        schedule.configure_sets(pair[0].before(pair[1]));
    }
    schedule
}
