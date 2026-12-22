// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Doors that refuse to open: a rattle and a sound.
//! Rules: `docs/specs/doors.md` §5.3 (failure).

use abyssal_core::collections::HashMap;

use abyssal_core::perlin::noise01;
use abyssal_sim::EntityId;
use abyssal_sim::sim::interaction::InteractionEvent;
use abyssal_sim::sim::{GameId, Simulation};

// Matches original behaviour: doors.md §1.4 (failure shake).
const TIME: f32 = 1.0;
const STRENGTH: f32 = 5.0;
const SPEED: f32 = 10.0;

/// The doors that rattle, with the time left (s).
#[derive(Debug, Default)]
pub struct DoorShakes(HashMap<EntityId, f32>);

impl DoorShakes {
    /// One tick. Answers with the doors that began to rattle: each makes
    /// its failure sound. A door that rattles already does not start again.
    pub fn tick(
        &mut self,
        sim: &Simulation,
        events: &[InteractionEvent],
        dt: f32,
    ) -> Vec<EntityId> {
        let failed = events.iter().filter_map(|e| match e {
            InteractionEvent::DoorFailed { item, .. } => sim.world().get::<GameId>(*item),
            _ => None,
        });
        self.advance(failed.map(|g| g.0), dt)
    }

    fn advance(&mut self, failed: impl Iterator<Item = EntityId>, dt: f32) -> Vec<EntityId> {
        self.0.retain(|_, left| {
            *left -= dt;
            *left > 0.0
        });
        let mut started = Vec::new();
        for id in failed {
            if let std::collections::hash_map::Entry::Vacant(slot) = self.0.entry(id) {
                slot.insert(TIME);
                started.push(id);
            }
        }
        started
    }

    /// How far a door's leaf is off its place (px, y up).
    pub fn offset(&self, id: EntityId) -> [f32; 2] {
        let Some(&left) = self.0.get(&id) else {
            return [0.0; 2];
        };
        let t = f64::from(left * SPEED);
        let reach = STRENGTH.min(left * SPEED) * 2.0;
        [0.0, 0.5].map(|z| (noise01(t, t, z) as f32 - 0.5) * reach)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_door_rattles_once_at_a_time_and_calms_down() {
        let door = EntityId(7);
        let mut s = DoorShakes::default();
        let fail = || std::iter::once(door);
        assert_eq!(s.advance(fail(), 0.1), [door]);
        assert!(s.advance(fail(), 0.5).is_empty(), "still rattling");
        let [x, y] = s.offset(door);
        assert!(x.hypot(y) > 0.0 && x.abs().max(y.abs()) <= STRENGTH);
        assert!(s.advance(std::iter::empty(), 0.6).is_empty());
        assert_eq!(s.offset(door), [0.0; 2]);
        assert_eq!(s.advance(fail(), 0.1), [door]);
    }
}
