// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where a creature may go in a level, and the way back when it has left
//! that zone: monsters of the open water stay out of the abyss, those of
//! the abyss stay in it, and nobody swims far past the level's sides.
//!
//! Rules: docs/specs/ai-enemy.md §13.6.

use abyssal_content::characters::ai::{AiParams, AiState};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::Enemy;
use crate::level_forces::OUTSIDE_MARGIN;
use crate::sim::ai::body::Body;
use crate::sim::level::LevelState;
use crate::sim::{STEP, Simulation};

// Matches original behaviour: ai-enemy.md §13.6.
const RETURN_TIME: f32 = 5.0;
const RETURN_WEIGHT: f32 = 10.0;
const AVOID: f32 = 15.0;

/// The abyss of the loaded level (world y, px); absent without a level and
/// in the last biome, where creatures may go anywhere.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct AbyssRange {
    /// Its upper end.
    pub start: f32,
    /// Its lower end.
    pub end: f32,
}

/// The direction back into the allowed zone; `None` inside it.
pub fn way_back(params: &AiParams, abyss: AbyssRange, width: f32, p: [f32; 2]) -> Option<Vec2> {
    // The sides count more than the depth.
    if p[0] < -OUTSIDE_MARGIN {
        return Some(Vec2::new(1.0, 0.0));
    }
    if p[0] > width + OUTSIDE_MARGIN {
        return Some(Vec2::new(-1.0, 0.0));
    }
    let up = Some(Vec2::new(0.0, 1.0));
    if params.avoid_abyss {
        return up.filter(|_| p[1] < abyss.start);
    }
    if params.stay_in_abyss {
        if p[1] > abyss.start {
            return Some(Vec2::new(0.0, -1.0));
        }
        return up.filter(|_| p[1] < abyss.end);
    }
    None
}

/// The direction back into the zone of a creature from a world point.
pub fn outside_zone(world: &World, en: &Enemy, p: [f32; 2]) -> Option<Vec2> {
    let abyss = *world.get_resource::<AbyssRange>()?;
    let width = world.get_resource::<LevelState>()?.info.width;
    way_back(&en.params, abyss, width, p)
}

/// Brings a creature that has left its zone back: it does nothing else for
/// some seconds. One that attacks somebody is not called back.
pub(super) fn keep_inside(world: &mut World, body: &Body, en: &mut Enemy) {
    if en.steering.indoor
        || !world.contains_resource::<LevelState>()
        || (en.state == AiState::Attack && en.return_timer <= 0.0)
    {
        return;
    }
    if let Some(dir) = outside_zone(world, en, body.world) {
        en.return_dir = dir;
        en.return_timer = RETURN_TIME * super::rand(world, 0.75, 1.25);
    }
    if en.return_timer > 0.0 {
        en.return_timer -= STEP as f32;
        en.steering.reset();
        en.steering.manual(RETURN_WEIGHT * en.return_dir);
        en.avoid(world, body, AVOID);
    }
}

/// A target outside the zone may be chosen only by a creature it (or, for
/// somebody of the player's crew, another one of them) has hurt lately.
pub(super) fn may_target(world: &World, en: &Enemy, body: &Body, t: Entity, p: [f32; 2]) -> bool {
    let sub = super::perception::sub_of(world, t);
    if (sub.is_some() && sub == body.sub) || outside_zone(world, en, p).is_none() {
        return true;
    }
    let crew =
        |e: Entity| crate::sim::info::team_of(world, e) == abyssal_content::jobs::Team::Team1;
    let theirs = match super::perception::character_behind(world, t) {
        Some(c) => crew(c),
        None => sub.is_some_and(|s| super::perception::player_sub(world, s)),
    };
    en.attackers
        .iter()
        .any(|&(a, damage)| damage > 0.0 && (a == t || (theirs && crew(a))))
}

impl Simulation {
    /// Sets where the level's abyss lies (`None`: creatures are not kept
    /// in or out of it, as in the last biome).
    pub fn set_abyss(&mut self, abyss: Option<AbyssRange>) {
        match abyss {
            Some(a) => self.world_mut().insert_resource(a),
            None => {
                self.world_mut().remove_resource::<AbyssRange>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_abyss_keeps_its_own_and_nobody_else() {
        let read = |text: &str| {
            let doc = abyssal_xml::Document::parse(text).unwrap();
            AiParams::read(&doc.root, &mut Vec::new())
        };
        let abyss = AbyssRange {
            start: -20_000.0,
            end: -70_000.0,
        };
        let back = |p: &AiParams, at: [f32; 2]| {
            way_back(p, abyss, 100_000.0, at).map(|v| (v.x as i32, v.y as i32))
        };
        let shallow = read("<ai/>");
        assert_eq!(back(&shallow, [500.0, 0.0]), None);
        assert_eq!(back(&shallow, [500.0, -20_001.0]), Some((0, 1)));
        // Beside the level the way back is sideways.
        assert_eq!(back(&shallow, [-30_001.0, -20_001.0]), Some((1, 0)));
        assert_eq!(back(&shallow, [130_001.0, 0.0]), Some((-1, 0)));
        let deep = read(r#"<ai avoidabyss="false" stayinabyss="true"/>"#);
        assert_eq!(back(&deep, [500.0, 0.0]), Some((0, -1)));
        assert_eq!(back(&deep, [500.0, -30_000.0]), None);
        assert_eq!(back(&deep, [500.0, -70_001.0]), Some((0, 1)));
        // `avoidabyss` wins over `stayinabyss`.
        let both = read(r#"<ai stayinabyss="true"/>"#);
        assert_eq!(back(&both, [500.0, 0.0]), None);
        let free = read(r#"<ai avoidabyss="false"/>"#);
        assert_eq!(back(&free, [500.0, -90_000.0]), None);
    }
}
