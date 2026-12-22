// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Swarms: membership, activity and steering.
//!
//! Rules: docs/specs/ai-enemy.md §16.2 (membership, activity), §16.3
//! (steering). Target sharing (§16.4) is part of the value formula
//! ([`super::perception`]).

use abyssal_content::characters::ai::AiState;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::{Enemy, EnemyAis};
use crate::sim::ai::body::Body;
use crate::sim::characters::{Character, Ragdoll};

/// The swarm's steering from member positions (§16.3): returns the vector
/// to add, in metres (positions in px). `own` = this member's position,
/// `members` = every active member's (position, target movement).
pub fn steering(
    own: [f32; 2],
    members: &[([f32; 2], Vec2)],
    min_dist: f32,
    max_dist: f32,
    cohesion: f32,
) -> Vec2 {
    if members.len() < 2 {
        return Vec2::ZERO;
    }
    let n = members.len() as f32;
    let centre = [
        members.iter().map(|m| m.0[0]).sum::<f32>() / n,
        members.iter().map(|m| m.0[1]).sum::<f32>() / n,
    ];
    let mut closest: Option<([f32; 2], f32)> = None;
    for (p, _) in members {
        let d = (p[0] - own[0]).hypot(p[1] - own[1]);
        if p == &own {
            continue;
        }
        if closest.is_none_or(|(_, c)| d < c) {
            closest = Some((*p, d));
        }
    }
    let mut out = Vec2::ZERO;
    // Matches original behaviour: the push is the distance itself, the pull
    // a tenth of the excess, both in metres.
    if let Some((p, d)) = closest
        && d < min_dist
    {
        let v = Vec2::new((own[0] - p[0]) * 0.01, (own[1] - p[1]) * 0.01);
        out += if v.length_squared() < 0.0001 {
            Vec2::new(-1.0, 0.0)
        } else {
            v
        };
    } else {
        let dc = (centre[0] - own[0]).hypot(centre[1] - own[1]);
        if dc > max_dist {
            let mut v = Vec2::new(centre[0] - own[0], centre[1] - own[1]);
            v.normalize();
            out += ((dc - max_dist) * 0.01 / 10.0) * v;
        }
    }
    if cohesion > 0.0 {
        let mut avg = Vec2::ZERO;
        for (_, tm) in members {
            avg += *tm;
        }
        out += (cohesion / n) * avg;
    }
    out
}

/// §16.2–§16.3: refresh the members and steer.
pub fn update(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    let Some(def) = en.swarm_def.clone() else {
        return;
    };
    if en.swarm.is_empty() {
        return;
    }
    // Members that died, were removed or flee leave for good.
    let ais = world.resource::<EnemyAis>();
    en.swarm.retain(|&m| {
        let ok = world
            .get::<Character>(m)
            .is_some_and(|c| c.alive && !c.removed);
        let fleeing = m != e && ais.0.get(&m).is_some_and(|o| o.state == AiState::Flee);
        ok && !fleeing && (m == e || ais.0.contains_key(&m))
    });
    let active_self = def.force_active || (en.state == AiState::Idle && body.hull.is_none());
    if !active_self {
        return;
    }
    let mut members = Vec::new();
    for &m in &en.swarm {
        let active = if m == e {
            true
        } else {
            ais.0.get(&m).is_some_and(|o| {
                o.swarm_def.as_ref().is_some_and(|d| d.force_active)
                    || (o.state == AiState::Idle && o.inside_hint.is_none())
            })
        };
        if !active {
            continue;
        }
        let Some(p) = crate::sim::ai::items::world_pos(world, m) else {
            continue;
        };
        let tm = world
            .get::<Ragdoll>(m)
            .map_or(Vec2::ZERO, |r| r.target_movement);
        members.push((p, tm));
    }
    let v = steering(
        body.world,
        &members,
        def.min_dist_from_closest,
        def.max_dist_from_center,
        def.cohesion,
    );
    en.steering.manual(v);
}
