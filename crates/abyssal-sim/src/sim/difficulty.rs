// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's difficulty settings that act inside a round: vitality of
//! the crew and of everybody else, how long oxygen and reactor fuel last,
//! the harm of a failed repair, and the world hostility and level
//! difficulty that status effects can ask for.
//!
//! Rules: docs/specs/character-health.md §4.1 (campaign multiplier),
//! docs/specs/repair.md §1.1 (max condition) and §7.2 (failure effects),
//! docs/specs/conditionals.md §4.7–§4.8.

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use crate::sim::Simulation;
use crate::sim::components::ItemCondition;
use crate::sim::repair::Durability;

/// The settings; without a campaign the defaults change nothing.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct CampaignRules {
    /// Vitality factor of the player teams.
    pub crew_vitality: f32,
    /// Vitality factor of everybody else, monsters included.
    pub other_vitality: f32,
    /// Max condition factor of oxygen sources.
    pub oxygen: f32,
    /// Max condition factor of reactor fuel.
    pub fuel: f32,
    /// Factor of a failed repair's afflictions, stun excepted.
    pub repair_fail: f32,
    /// World hostility, low 0 to hellish 3; `None` outside campaigns.
    pub hostility: Option<i64>,
    /// The level's difficulty; `None` without a level.
    pub level_difficulty: Option<f32>,
    /// How likely a guard searches a visitor, at the best and the worst
    /// reputation; `None` outside campaigns.
    pub pat_down: Option<[f32; 2]>,
    /// A husk infection gives itself away while it is dormant.
    pub husk_warning: bool,
}

impl Default for CampaignRules {
    fn default() -> Self {
        Self {
            crew_vitality: 1.0,
            other_vitality: 1.0,
            oxygen: 1.0,
            fuel: 1.0,
            repair_fail: 1.0,
            hostility: None,
            level_difficulty: None,
            pat_down: None,
            husk_warning: true,
        }
    }
}

/// The settings in force.
pub fn rules(world: &World) -> CampaignRules {
    world
        .get_resource::<CampaignRules>()
        .copied()
        .unwrap_or_default()
}

/// The vitality factor of a character of `team`.
pub(crate) fn vitality(rules: &CampaignRules, team: Team) -> f32 {
    if matches!(team, Team::Team1 | Team::Team2) {
        rules.crew_vitality
    } else {
        rules.other_vitality
    }
}

/// Gives a new item its campaign share of the max condition; its condition
/// percentage stays.
pub(crate) fn scale_item(world: &mut World, e: Entity) {
    let r = rules(world);
    let tagged = |tag: &str| crate::sim::ai::items::has_tag(world, e, tag);
    let mut factor = 1.0;
    if r.oxygen != 1.0 && tagged("oxygensource") {
        factor *= r.oxygen;
    }
    if r.fuel != 1.0 && tagged("reactorfuel") {
        factor *= r.fuel;
    }
    if factor == 1.0 {
        return;
    }
    if let Some(mut d) = world.get_mut::<Durability>(e) {
        d.health_multiplier *= factor;
    }
    if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
        c.max *= factor;
        c.value *= factor;
    }
}

impl Simulation {
    /// Sets the campaign's difficulty. Call it once, when the submarines are
    /// loaded and before the round creates anything else: loaded items are
    /// scaled here, later ones when they are created.
    pub fn set_campaign_rules(&mut self, rules: CampaignRules) {
        self.world_mut().insert_resource(rules);
        let items = self
            .world()
            .resource::<crate::sim::EntityOrder>()
            .items
            .clone();
        for e in items {
            scale_item(self.world_mut(), e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vitality_depends_on_the_side() {
        let r = CampaignRules {
            crew_vitality: 0.5,
            other_vitality: 2.0,
            ..CampaignRules::default()
        };
        assert_eq!(vitality(&r, Team::Team1), 0.5);
        assert_eq!(vitality(&r, Team::Team2), 0.5);
        assert_eq!(vitality(&r, Team::FriendlyNpc), 2.0);
        assert_eq!(vitality(&r, Team::None), 2.0);
    }
}
