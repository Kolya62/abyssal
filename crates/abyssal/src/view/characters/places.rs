// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Characters behind or in front of what they climb, sit in or lie in.
//!
//! Rules: docs/specs/character-rendering.md §4.3.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::interaction::Holding;
use abyssal_sim::{EntityId, Simulation, World};

/// Distance to what a character is drawn behind or in front of.
const GAP: f32 = 0.000_1;
/// Distance to the back of a ladder.
const LADDER_GAP: f32 = 0.01;
/// Items of the same depth are kept apart by up to this much
/// (`map-entity-prefabs.md` §5.2): behind an item is behind all of that.
const TIES: f32 = 0.000_11;

/// A machine whose user takes a pose in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    /// Depth of its sprite.
    pub depth: f32,
    /// `drawuserbehind`.
    pub user_behind: bool,
}

/// Where a character is.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// On a ladder.
    Ladder {
        /// Depth of its sprite.
        depth: f32,
        /// Depth of the sprite behind the climber.
        back: f32,
        /// The character is at its left side.
        left: bool,
    },
    /// In machines, the primary one first.
    Machines(Vec<Machine>),
}

impl Place {
    /// What is added to the depths of the limbs.
    pub fn offset(&self, limbs: &[Option<f32>]) -> f32 {
        let known = || limbs.iter().flatten().copied();
        let min = known().fold(1.0, f32::min);
        let max = known().fold(0.0, f32::max);
        match self {
            // Matches original behaviour: at the left side in front of a
            // ladder's back nothing is ever moved.
            Self::Ladder {
                back, left: true, ..
            } if max > *back => (back - LADDER_GAP - max).max(0.0),
            Self::Ladder {
                depth, left: true, ..
            } => (depth + TIES + GAP - min).max(-min),
            Self::Ladder { back, .. } => (back + LADDER_GAP - min).max(0.0),
            Self::Machines(list) => list.iter().fold(0.0, |_, m| {
                if m.depth <= max || m.user_behind {
                    (m.depth + TIES + GAP - min).max(-min)
                } else {
                    (m.depth - GAP - max).max(0.0)
                }
            }),
        }
    }
}

/// Where every character is.
pub fn places(sim: &Simulation, prefabs: &MapPrefabs, records: &World) -> HashMap<EntityId, Place> {
    let depth = |id: EntityId, prefab: usize| {
        let mut subs = records.submarines.iter();
        let own = subs.find_map(|s| s.entity(id)).and_then(|e| e.sprite_depth);
        let sprite = prefabs.items.get(prefab).and_then(|p| p.sprite.as_ref());
        own.or(sprite.map(|s| s.depth))
    };
    let place = |h: Holding| match h {
        Holding::Ladder { item, prefab, left } => {
            let ladder = prefabs.items.get(prefab)?.ladder.as_ref()?;
            Some(Place::Ladder {
                depth: depth(item, prefab)?,
                back: ladder.depth,
                left,
            })
        }
        Holding::Machines(list) => {
            let machines = list.into_iter().filter_map(|m| {
                Some(Machine {
                    depth: depth(m.item, m.prefab)?,
                    user_behind: m.user_behind,
                })
            });
            Some(Place::Machines(machines.collect()))
        }
    };
    let all = sim.holdings().into_iter();
    all.filter_map(|(c, h)| Some((c, place(h)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMBS: [Option<f32>; 3] = [Some(0.1), None, Some(0.12)];

    fn drawn(place: &Place) -> (f32, f32) {
        let o = place.offset(&LIMBS);
        (0.1 + o, 0.12 + o)
    }

    fn machine(depth: f32, user_behind: bool) -> Place {
        Place::Machines(vec![Machine { depth, user_behind }])
    }

    #[test]
    fn seats_hide_their_user_when_they_say_so() {
        // A machine far behind: its user is just in front of it.
        let (_, back) = drawn(&machine(0.6, false));
        assert!(back < 0.6 && back > 0.599);
        // The same one draws its user behind.
        let (front, _) = drawn(&machine(0.6, true));
        assert!(front > 0.6 && front < 0.601, "{front}");
        // One in front of the limbs always does.
        let (front, _) = drawn(&machine(0.05, false));
        assert!(front > 0.05 && front < 0.051, "{front}");
        // The secondary one decides last.
        let both = Place::Machines(vec![
            Machine {
                depth: 0.6,
                user_behind: true,
            },
            Machine {
                depth: 0.3,
                user_behind: false,
            },
        ]);
        let (_, back) = drawn(&both);
        assert!(back < 0.3 && back > 0.299);
        assert_eq!(Place::Machines(Vec::new()).offset(&LIMBS), 0.0);
    }

    #[test]
    fn climbers_are_between_the_rungs_and_the_back() {
        let ladder = |back, left| Place::Ladder {
            depth: 0.3,
            back,
            left,
        };
        let (front, _) = drawn(&ladder(0.5, false));
        assert!((front - 0.51).abs() < 1e-5);
        let (front, _) = drawn(&ladder(0.5, true));
        assert!(front > 0.3 && front < 0.301);
        assert_eq!(ladder(0.05, true).offset(&LIMBS), 0.0);
    }
}
