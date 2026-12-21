// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Sensing danger: visible hulls, connected hulls, hull safety, enemies.
//!
//! Rules: docs/specs/ai-core.md §3.3, docs/specs/ai-human.md §4.1 (visible
//! hulls with the duplicate quirk), §4.2 (safety formula), §4.5
//! (connected hulls with the counter quirk), §6.1 (friendliness, the parts
//! that exist: same character, team, species).
//!
//! Simplified: linked hulls (§4.1 step 3) are taken when their centre is
//! within 1000 px, without the gap visibility ray; dangerous items (§4.2
//! step 6) are not flagged yet; pressure protection = wearing a diving
//! suit.

use bevy_ecs::prelude::{Entity, World};

use crate::sim::EntityOrder;
use crate::sim::characters::Character;
use crate::sim::fire::HullFires;
use crate::sim::info::team_of;
use crate::sim::water::{GapState, HullState};
use abyssal_content::jobs::Team;

// Matches original behaviour: visible-hull distances (§4.1).
const GAP_DISTANCE: f32 = 500.0;
const HULL_DISTANCE: f32 = 1000.0;
const GAP_OPEN: f32 = 0.9;
/// Safe when the safety is above this (§4).
pub const SAFE: f32 = 40.0;

fn centre(h: &HullState) -> [f32; 2] {
    [
        h.rect.x as f32 + h.rect.w as f32 / 2.0,
        h.rect.y as f32 - h.rect.h as f32 / 2.0,
    ]
}

fn gap_centre(g: &GapState) -> [f32; 2] {
    [
        g.rect.x as f32 + g.rect.w as f32 / 2.0,
        g.rect.y as f32 - g.rect.h as f32 / 2.0,
    ]
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The connected-hull set with the counter-based "search depth" (§4.5):
/// a single counter grows for every discovered hull, and a hull's gaps are
/// expanded only while the counter ≤ depth (depth-first, gap-list order).
pub fn connected(world: &World, start: Entity, depth: usize, skip_closed: bool) -> Vec<Entity> {
    let mut out = vec![start];
    let mut counter = 0usize;
    expand(world, start, depth, skip_closed, &mut out, &mut counter);
    out
}

fn expand(
    world: &World,
    h: Entity,
    depth: usize,
    skip_closed: bool,
    out: &mut Vec<Entity>,
    counter: &mut usize,
) {
    let Some(hs) = world.get::<HullState>(h) else {
        return;
    };
    for &g in &hs.gaps {
        let Some(gs) = world.get::<GapState>(g) else {
            continue;
        };
        if skip_closed && gs.open <= 0.0 {
            continue;
        }
        for &other in &gs.links {
            if out.contains(&other) {
                continue;
            }
            out.push(other);
            *counter += 1;
            if *counter <= depth {
                expand(world, other, depth, skip_closed, out, counter);
            }
        }
    }
}

/// The visible hulls of a character at a host-frame position (§4.1).
pub fn visible(world: &World, hull: Option<Entity>, pos: [f32; 2]) -> Vec<Entity> {
    let Some(h) = hull else {
        return Vec::new();
    };
    let Some(hs) = world.get::<HullState>(h) else {
        return Vec::new();
    };
    let mut out = vec![h];
    let open_gap_near = |a: &HullState, other: Entity| {
        a.gaps.iter().any(|&g| {
            world.get::<GapState>(g).is_some_and(|gs| {
                gs.open > GAP_OPEN
                    && (other == h || gs.links.contains(&other))
                    && dist(gap_centre(gs), pos) < GAP_DISTANCE
            })
        })
    };
    let set = connected(world, h, 1, false);
    for &c in &set {
        let Some(cs) = world.get::<HullState>(c) else {
            continue;
        };
        if open_gap_near(hs, c) && dist(centre(cs), pos) < HULL_DISTANCE {
            out.push(c);
        }
    }
    // Editor-linked hulls (one room of several hulls).
    let mut queue = hs.linked.clone();
    let mut seen = vec![h];
    while let Some(l) = queue.pop() {
        if seen.contains(&l) {
            continue;
        }
        seen.push(l);
        let Some(ls) = world.get::<HullState>(l) else {
            continue;
        };
        queue.extend(ls.linked.iter().copied());
        if !set.contains(&l) && dist(centre(ls), pos) < HULL_DISTANCE {
            out.push(l);
        }
    }
    out
}

/// Friendly teams (`ai-human.md` §6.1 step 5): the same team; the player
/// teams and friendly NPCs are friendly to each other; team `None` (bandits,
/// monsters) treats friendly NPCs as friendly.
pub fn teams_friendly(a: Team, b: Team) -> bool {
    if a == b {
        return true;
    }
    match a {
        Team::Team1 | Team::Team2 | Team::None => b == Team::FriendlyNpc,
        Team::FriendlyNpc => matches!(b, Team::Team1 | Team::Team2),
    }
}

/// Friendliness of `a` toward `b` (§6.1). Steps without data yet (the
/// targeting-disabled timer, husk disguise, prisoners/escortees, pets)
/// are skipped.
pub fn friendly(world: &World, a: Entity, b: Entity) -> bool {
    // 1.
    if a == b {
        return true;
    }
    let ta = team_of(world, a);
    let tb = team_of(world, b);
    // 5.
    let same_team = ta == tb;
    if !same_team && !teams_friendly(ta, tb) {
        return false;
    }
    // 7.
    let sa = world.get::<Character>(a).map(|c| c.species.clone());
    let sb = world.get::<Character>(b).map(|c| c.species.clone());
    if sa != sb {
        return false;
    }
    // 8.
    if same_team {
        return true;
    }
    // 9. Per-bot hostile team lists (hidden by a ceasefire).
    if super::conduct::team_hostile(world, a, tb) || super::conduct::team_hostile(world, b, ta) {
        return false;
    }
    // 10. Campaign: a player-team character and an NPC with a human AI.
    if ta == Team::Team1 || tb == Team::Team1 {
        let npc = if ta == Team::Team1 { b } else { a };
        if crate::sim::npcs::has_human_ai(world, npc) {
            if crate::sim::npcs::friendly_outpost_level(world) {
                let service = crate::sim::npcs::interaction_type(world, npc);
                if service != crate::sim::npcs::InteractionType::None
                    && !service.disabled_by_hostility()
                {
                    return true;
                }
            }
            return !crate::sim::npcs::aggressive_due_to_faction(world, npc);
        }
    }
    // 11.
    true
}

/// Active (enabled, conscious) non-friendly characters in the hull.
pub fn enemies_in(world: &World, me: Entity, hull: Entity) -> Vec<Entity> {
    let chars = world
        .get_resource::<EntityOrder>()
        .map(|o| o.characters.clone())
        .unwrap_or_default();
    chars
        .into_iter()
        .filter(|&c| {
            world.get::<Character>(c).is_some_and(|ch| {
                ch.alive && !ch.incapacitated && !ch.removed && ch.enabled && ch.hull == Some(hull)
            }) && !friendly(world, me, c)
        })
        .collect()
}

/// The flags of a safety evaluation (§4.2).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SafetyFlags {
    /// Ignore water.
    pub water: bool,
    /// Ignore oxygen.
    pub oxygen: bool,
    /// Ignore fire.
    pub fire: bool,
    /// Ignore enemies.
    pub enemies: bool,
}

/// Fire damage range of a fire of width `w` (`fire.md` §1.1).
pub fn fire_range(w: f32) -> f32 {
    (10.0 * w.max(0.0).sqrt()).min(250.0)
}

/// Hull safety 0…100 (§4.2). `pos` = the character (host frame px);
/// `protected` = protected from pressure.
pub fn safety(
    world: &World,
    me: Entity,
    hull: Option<Entity>,
    visible: Option<&[Entity]>,
    pos: [f32; 2],
    protected: bool,
    flags: SafetyFlags,
) -> f32 {
    let Some(h) = hull else {
        return if protected { 100.0 } else { 0.0 };
    };
    let Some(hs) = world.get::<HullState>(h) else {
        return 100.0;
    };
    if hs.lethal > 0.0 && !protected {
        return 0.0;
    }
    let fo = if flags.oxygen {
        1.0
    } else {
        let volume = hs.volume();
        let pct = if volume > 0.0 {
            hs.oxygen / volume * 100.0
        } else {
            0.0
        };
        lerp(0.39, 1.0, ((pct - 30.0) / 40.0).clamp(0.0, 1.0))
    };
    let fw = if flags.water || protected {
        1.0
    } else {
        let list: Vec<Entity> = visible.map_or_else(|| vec![h], <[Entity]>::to_vec);
        let (mut water, mut volume) = (0.0, 0.0);
        for v in list {
            if let Some(s) = world.get::<HullState>(v) {
                water += s.water;
                volume += s.volume();
            }
        }
        let r = if volume > 0.0 { water / volume } else { 0.0 };
        lerp(1.0, 0.2, r.clamp(0.0, 1.0))
    };
    let ff = if flags.fire {
        1.0
    } else {
        let mut sum = 0.0;
        let mut hulls = vec![h];
        hulls.extend(hs.linked.iter().copied());
        for hh in hulls {
            let (Some(f), Some(s)) = (world.get::<HullFires>(hh), world.get::<HullState>(hh))
            else {
                continue;
            };
            if f.real.is_empty() {
                continue;
            }
            let inside = f
                .real
                .iter()
                .any(|fs| in_damage_box(fs.position, fs.size, pos));
            if inside {
                sum += 1.0;
            } else {
                let width = (s.rect.w as f32).max(1.0);
                sum += 0.5 * f.real.len() as f32
                    + f.real.iter().map(|fs| fire_range(fs.size[0])).sum::<f32>() / width;
            }
        }
        1.0 - sum.clamp(0.0, 1.0)
    };
    let fe = if flags.enemies {
        1.0
    } else {
        let mut count = 0.0;
        match visible {
            None => {
                let mut hulls = vec![h];
                hulls.extend(hs.linked.iter().copied());
                for hh in hulls {
                    count += enemies_in(world, me, hh).len() as f32;
                }
            }
            Some(list) => {
                for &v in list {
                    let w = if v == h || hs.linked.contains(&v) {
                        1.0
                    } else {
                        0.25
                    };
                    count += w * enemies_in(world, me, v).len() as f32;
                }
            }
        }
        1.0 - (0.9 * count).clamp(0.0, 1.0)
    };
    (100.0 * fo * fw * ff * fe).clamp(0.0, 100.0)
}

/// The fire's character damage box (top-left position, size; `fire.md`
/// §9.1 with margin = the damage range).
pub fn in_damage_box(position: [f32; 2], size: [f32; 2], p: [f32; 2]) -> bool {
    let r = fire_range(size[0]);
    let (left, top) = (position[0], position[1]);
    p[0] >= left - r && p[0] <= left + size[0] + r && p[1] >= top - size[1] - r && p[1] <= top + r
}

/// Linear interpolation.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
