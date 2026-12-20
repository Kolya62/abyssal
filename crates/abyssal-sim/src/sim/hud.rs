// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Requests the simulation makes of the controlled character's HUD: the
//! timed-action progress bars over world objects (repair tools on walls and
//! items, welding and cutting doors, detaching resources, scanners,
//! planters). The client turns them into bars.
//!
//! Rules: `docs/specs/character-hud.md` §10.4 (the callers' table). Timed
//! picks and item health bars from weapon hits are derived on the client
//! from [`crate::sim::interaction::InteractionView::picking`] and
//! [`crate::sim::weapons::WeaponEvent::Impact`]; everything else is sent
//! here by the component that runs the action.

use bevy_ecs::prelude::{Resource, World};

use crate::EntityId;
use crate::sim::Simulation;

/// What a bar belongs to: one bar per key and character (§10.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProgressKey {
    /// An item, character or other entity.
    Entity(EntityId),
    /// A wall section (`structure id × 1000 + section` in the original).
    WallSection {
        /// The wall.
        wall: EntityId,
        /// Section index.
        section: usize,
    },
}

/// The colours of a bar (empty → full), as the callers of §10.4 choose
/// them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProgressColors {
    /// `gui.Red` → `gui.Green` (picking, repairing, detaching, scanning).
    RedGreen,
    /// `DarkGray` × 0.5 → `White` (welding and cutting doors).
    Weld,
    /// `HealthBarColorLow` → `HealthBarColorHigh` (item and flora health).
    Health,
    /// Explicit colours (0–255 RGBA).
    Custom([u8; 4], [u8; 4]),
}

/// One request: creates the bar or updates it (§10.4).
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressRequest {
    /// The character whose HUD shows it (requests for characters other
    /// than the controlled one are ignored by the client).
    pub character: EntityId,
    /// What the bar belongs to.
    pub key: ProgressKey,
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Progress 0–1 (clamped by the client).
    pub progress: f32,
    /// Colours.
    pub colors: ProgressColors,
    /// Text key shown above the bar (looked up by the client; a missing
    /// key shows the raw value at creation), `None` for no text.
    pub text: Option<String>,
    /// Bar size in screen px (100 × 20 by default, 60 × 20 for repair
    /// tools and welding).
    pub size: [f32; 2],
}

impl ProgressRequest {
    /// A red-to-green bar of the default size without text.
    pub fn new(character: EntityId, key: ProgressKey, position: [f32; 2], progress: f32) -> Self {
        Self {
            character,
            key,
            position,
            progress,
            colors: ProgressColors::RedGreen,
            text: None,
            size: [100.0, 20.0],
        }
    }
}

/// Outbox of [`ProgressRequest`]s, drained by
/// [`Simulation::take_progress_requests`].
#[derive(Resource, Debug, Default)]
pub struct HudProgress(pub Vec<ProgressRequest>);

/// Most requests kept when nobody drains them.
const BACKLOG: usize = 1024;

/// Sends a progress request from inside the tick (component code).
pub fn request_progress(world: &mut World, request: ProgressRequest) {
    let mut out = world.get_resource_or_insert_with(HudProgress::default);
    out.0.push(request);
    if out.0.len() > BACKLOG {
        out.0.drain(..BACKLOG / 2);
    }
}

impl Simulation {
    /// Sends a progress request (tools, tests, scripted actions).
    pub fn request_progress(&mut self, request: ProgressRequest) {
        request_progress(self.world_mut(), request);
    }

    /// Drains the progress requests since the last call, oldest first.
    pub fn take_progress_requests(&mut self) -> Vec<ProgressRequest> {
        self.world_mut()
            .get_resource_mut::<HudProgress>()
            .map(|mut p| std::mem::take(&mut p.0))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_queue_and_drain() {
        let mut world = World::new();
        for i in 0..(BACKLOG + 10) {
            request_progress(
                &mut world,
                ProgressRequest::new(
                    EntityId(1),
                    ProgressKey::Entity(EntityId(2)),
                    [0.0, 0.0],
                    i as f32,
                ),
            );
        }
        let n = world.resource::<HudProgress>().0.len();
        assert!(n <= BACKLOG && n > BACKLOG / 2, "{n}");
    }
}
