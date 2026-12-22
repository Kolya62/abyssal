// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Jovian radiation inside a round: everybody alive on the radiated part of
//! the way between two locations is irradiated, the more the deeper.
//!
//! Rules: `docs/specs/campaign-map.md` §12 "In a level".

use abyssal_sim::EntityId;

use crate::map::content::RadiationParams;
use crate::round::{RoundContent, RoundView};

/// The affliction, and what stands in for it when content lacks it.
const AFFLICTIONS: [&str; 2] = ["jovianradiation", "radiationsickness"];
// Matches original behaviour: the affliction works in steps of 25.
const STEP_STRENGTH: f32 = 25.0;
const TICKS_PER_SECOND: f32 = 60.0;

/// The ends of the level: x in the level (px) and x on the map.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Way {
    level: [f32; 2],
    map: [f32; 2],
}

impl Way {
    /// The map x of a position in the level.
    fn map_x(&self, x: f32) -> f32 {
        let length = self.level[1] - self.level[0];
        let t = if length == 0.0 {
            0.0
        } else {
            ((x - self.level[0]) / length).clamp(0.0, 1.0)
        };
        self.map[0] + (self.map[1] - self.map[0]) * t
    }
}

/// The strength one application adds at `depth` map units inside the
/// radiation; `decay` = the affliction's own change per second.
fn dose(params: &RadiationParams, depth: f32, current: f32, decay: f32) -> Option<f32> {
    if depth <= 0.0 {
        return None;
    }
    let most = (depth / params.multiplied_per_pixel_distance).ceil() * STEP_STRENGTH;
    let room = most - current;
    // The dose of the whole period, on top of what decays meanwhile.
    let add = (params.radiation_damage_amount - decay) * params.radiation_damage_delay;
    (room > 0.0).then_some(add.min(room))
}

/// The per-tick update.
pub(super) fn update(round: &mut RoundView<'_>, content: &RoundContent) {
    let Some(params) = content.map.params.radiation.as_ref() else {
        return;
    };
    let period = (params.radiation_damage_delay * TICKS_PER_SECOND) as u64 + 1;
    if !round.campaign.ticks.is_multiple_of(period) {
        return;
    }
    let (Some(session), Some(level)) = (round.session.as_deref(), round.level.level.as_ref())
    else {
        return;
    };
    let map = &session.map;
    let Some(amount) = map
        .radiation
        .as_ref()
        .filter(|r| r.enabled)
        .map(|r| r.amount)
    else {
        return;
    };
    let x = |i: Option<usize>| i.and_then(|i| map.locations.get(i)).map(|l| l.position[0]);
    let ends = &round.campaign.level;
    // Only the way between two locations; an outpost level protects.
    let (Some(start), Some(end)) = (x(ends.start), x(ends.end)) else {
        return;
    };
    if amount <= start && amount <= end {
        return;
    }
    let way = Way {
        level: [level.start.x as f32, level.end.x as f32],
        map: [start, end],
    };
    let Some((identifier, decay)) = round.sim.affliction_prefabs().and_then(|reg| {
        AFFLICTIONS.iter().find_map(|id| {
            let p = reg.get(id)?;
            Some((*id, p.effects.first().map_or(0.0, |e| e.strength_change)))
        })
    }) else {
        return;
    };
    let mut doses: Vec<(EntityId, f32)> = Vec::new();
    for c in round.sim.character_briefs() {
        if !c.alive || c.removed {
            continue;
        }
        let Some(h) = round.sim.character_health(c.id) else {
            continue;
        };
        let current = round
            .sim
            .affliction_prefabs()
            .map_or(0.0, |reg| h.strength_of(reg, Some(identifier), false));
        let depth = amount - way.map_x(c.position[0]);
        if let Some(d) = dose(params, depth, current, decay) {
            doses.push((c.id, d));
        }
    }
    for (id, d) in doses {
        round.sim.apply_affliction(id, identifier, d, None, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> RadiationParams {
        RadiationParams {
            starting_radiation: -200.0,
            radiation_step: 40.0,
            radiation_damage_delay: 10.0,
            radiation_damage_amount: 1.0,
            multiplied_per_pixel_distance: 250.0,
            critical_radiation_threshold: 10,
            minimum_outpost_amount: 3,
            max_radiation: -1.0,
        }
    }

    #[test]
    fn the_dose_grows_in_steps_with_the_depth() {
        let p = params();
        assert_eq!(dose(&p, 0.0, 0.0, -1.0), None, "not in it");
        // (1 + 1) × 10 s, at most 25 in the first 250 map units.
        assert_eq!(dose(&p, 10.0, 0.0, -1.0), Some(20.0));
        assert_eq!(dose(&p, 10.0, 20.0, -1.0), Some(5.0));
        assert_eq!(dose(&p, 10.0, 25.0, -1.0), None);
        assert_eq!(dose(&p, 251.0, 25.0, -1.0), Some(20.0));
    }

    #[test]
    fn the_way_maps_level_to_map() {
        let w = Way {
            level: [1000.0, 9000.0],
            map: [200.0, 300.0],
        };
        assert_eq!(w.map_x(0.0), 200.0);
        assert_eq!(w.map_x(5000.0), 250.0);
        assert_eq!(w.map_x(99_000.0), 300.0);
    }
}
