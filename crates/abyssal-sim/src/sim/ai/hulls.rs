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

/// Hulls that count as airlocks (`ai-human.md` §14.4).
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub struct Airlocks(pub abyssal_core::collections::HashSet<Entity>);

/// Finds the airlocks: hulls named so, and (quirk) every hull when an item
/// tagged `airlock` lies **outside** of it.
pub(crate) fn find_airlocks(world: &mut World) {
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    let tagged: Vec<Option<Entity>> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .filter(|&&i| super::items::has_tag(world, i, "airlock"))
        .map(|&i| super::objectives::item_hull(world, i))
        .collect();
    let named = |h: Entity| {
        world
            .get_resource::<super::HullNames>()
            .and_then(|n| n.0.get(&h))
            .is_some_and(|n| n.to_lowercase().contains("airlock"))
    };
    let found = hulls
        .into_iter()
        .filter(|&h| named(h) || tagged.iter().any(|t| *t != Some(h)))
        .collect();
    world.insert_resource(Airlocks(found));
}

/// The hull is an airlock.
pub fn is_airlock(world: &World, hull: Entity) -> bool {
    world
        .get_resource::<Airlocks>()
        .is_some_and(|a| a.0.contains(&hull))
}

/// The hull has a door to the outside that is open or that `character` may
/// open (`ai-human.md` §14.4).
pub fn leads_outside(world: &World, hull: Entity, character: Entity) -> bool {
    let gaps = match world.get::<HullState>(hull) {
        Some(h) => h.gaps.clone(),
        None => return false,
    };
    let to_sea = |g: Entity| {
        world
            .get::<GapState>(g)
            .is_some_and(|s| !s.is_room_to_room())
    };
    let gaps: Vec<Entity> = gaps.into_iter().filter(|&g| to_sea(g)).collect();
    if gaps.is_empty() {
        return false;
    }
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .filter(|&&i| {
            world
                .get::<crate::sim::DoorState>(i)
                .and_then(|d| d.gap)
                .is_some_and(|g| gaps.contains(&g))
        })
        .any(|&d| {
            super::nav::door_traversable(world, d)
                || super::nav::door_has_access(world, character, d)
        })
}

/// How far sound and news travel from one place to another through the
/// rooms (px): through the gaps' centres, every closed door on the way
/// counting `closed` times (`fire.md` §9.4). `None` = no way at all.
pub fn distance_through(
    world: &World,
    from: (Entity, [f32; 2]),
    to: (Entity, [f32; 2]),
    closed: f32,
) -> Option<f32> {
    let gap = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    // Dijkstra over gaps; few enough for a plain list.
    let mut open = vec![(0.0f32, from.0, from.1)];
    let mut seen: Vec<Entity> = Vec::new();
    let mut best: Option<f32> = None;
    while let Some(k) = (0..open.len()).min_by(|&a, &b| open[a].0.total_cmp(&open[b].0)) {
        let (d, hull, at) = open.swap_remove(k);
        if best.is_some_and(|b| d >= b) {
            break;
        }
        if hull == to.0 {
            let whole = d + gap(at, to.1);
            best = Some(best.map_or(whole, |b| b.min(whole)));
        }
        if seen.contains(&hull) {
            continue;
        }
        seen.push(hull);
        let Some(state) = world.get::<HullState>(hull) else {
            continue;
        };
        for &g in &state.gaps {
            let (Some(gs), Some(p)) = (
                world.get::<GapState>(g),
                super::objectives::gap_world(world, g),
            ) else {
                continue;
            };
            let factor = if gs.open <= 0.0 { closed } else { 1.0 };
            for &next in gs.links.iter().filter(|&&l| l != hull) {
                if world.get::<HullState>(next).is_some() {
                    open.push((d + gap(at, p) * factor, next, p));
                }
            }
        }
    }
    best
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

/// Same species or group, or made a friend of the other's group.
pub fn same_kind(world: &World, a: Entity, b: Entity) -> bool {
    let species = |e: Entity| world.get::<Character>(e).map(|c| c.species.as_str());
    let (Some(sa), Some(sb)) = (species(a), species(b)) else {
        return false;
    };
    if sa.eq_ignore_ascii_case(sb) {
        return true;
    }
    let same = |x: &str, y: &str| !x.is_empty() && x.eq_ignore_ascii_case(y);
    let group = |s: &str| crate::sim::effects::species_group(world, s);
    let (ga, gb) = (group(sa), group(sb));
    let friend = |e: Entity| {
        world
            .get::<crate::sim::spawner::FriendOfGroup>(e)
            .map_or("", |f| f.0.as_str())
    };
    same(&ga, &gb) || same(&ga, friend(b)) || same(friend(a), friend(b))
}

/// `e` is a husk species.
fn is_husk(world: &World, e: Entity) -> bool {
    world
        .get::<super::enemy::Creature>(e)
        .is_some_and(|c| c.husk)
}

/// Husks take `e` for one of them (the affliction type of the husk cult's
/// gear).
fn disguised_as_husk(world: &World, e: Entity) -> bool {
    use crate::sim::characters::health::{AfflictionRegistry, Healths};
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return false;
    };
    let (Some(h), Some(reg)) = (
        world.get_resource::<Healths>().and_then(|h| h.0.get(&id)),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return false;
    };
    h.afflictions()
        .any(|(a, _)| a.strength > 0.0 && reg.0.prefabs[a.prefab].is_type("disguiseashusk"))
}

/// Friendliness of `a` toward `b` (§6.1): of a human by all its rules, of
/// a creature by team and kind only. Steps without data yet (the
/// targeting-disabled timer, prisoners) are skipped.
pub fn friendly(world: &World, a: Entity, b: Entity) -> bool {
    // 1.
    if a == b {
        return true;
    }
    if world.get::<super::enemy::Creature>(a).is_some() {
        let teams = [a, b].map(|e| team_of(world, e));
        return teams_friendly(teams[0], teams[1]) && same_kind(world, a, b);
    }
    // A quiet beast in a pen, unless it means `a`.
    if crate::sim::makers::animals::is_quiet(world, b, a) {
        return true;
    }
    // 3.
    if is_husk(world, b) {
        return disguised_as_husk(world, a);
    }
    // 4. Hostile escortees.
    if super::conduct::is_hostile_escortee(world, a)
        && super::conduct::is_hostile_escortee(world, b)
    {
        return true;
    }
    let ta = team_of(world, a);
    let tb = team_of(world, b);
    // 5.
    let same_team = ta == tb;
    if !same_team && !teams_friendly(ta, tb) {
        return false;
    }
    // 6. Bandits have no friends among pets of others.
    if crate::sim::talents::is_pet(world, b) {
        return same_team || ta != Team::None;
    }
    // 7.
    if !same_kind(world, a, b) {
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

/// [`enemies_in`] without the handcuffed ones: these are no threat (§4.2,
/// §14.5).
pub fn threats_in(world: &World, me: Entity, hull: Entity) -> Vec<Entity> {
    let mut list = enemies_in(world, me, hull);
    list.retain(|&c| !super::objectives::combat::handcuffed(world, c));
    list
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
                    count += threats_in(world, me, hh).len() as f32;
                }
            }
            Some(list) => {
                for &v in list {
                    let w = if v == h || hs.linked.contains(&v) {
                        1.0
                    } else {
                        0.25
                    };
                    count += w * threats_in(world, me, v).len() as f32;
                }
            }
        }
        1.0 - (0.9 * count).clamp(0.0, 1.0)
    };
    // 6. Gas and the like.
    if world
        .get_resource::<DangerousRooms>()
        .is_some_and(|d| d.rooms.contains(&h))
    {
        return 0.0;
    }
    (100.0 * fo * fw * ff * fe).clamp(0.0, 100.0)
}

/// Rooms with a dangerous item in them (§4.2 step 6).
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub struct DangerousRooms {
    /// By item prefab: `isdangerous`.
    prefabs: Vec<bool>,
    rooms: Vec<Entity>,
}

impl DangerousRooms {
    /// Which item prefabs are dangerous.
    pub(crate) fn new(prefabs: &abyssal_content::prefabs::MapPrefabs) -> Self {
        let dangerous = |p: &abyssal_content::prefabs::ItemPrefab| {
            p.attributes.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("isdangerous") && v.trim().eq_ignore_ascii_case("true")
            })
        };
        Self {
            prefabs: prefabs.items.iter().map(|p| dangerous(p)).collect(),
            rooms: Vec::new(),
        }
    }
}

/// Finds the dangerous items, once per tick before the crew decides: by
/// prefab, unless an effect has written the item's own flag.
pub(crate) fn find_dangerous_rooms(world: &mut World) {
    use crate::sim::effects::{PropBags, Target, Value};
    let Some(d) = world.get_resource::<DangerousRooms>() else {
        return;
    };
    let mut items: Vec<Entity> = Vec::new();
    if let Some(order) = world.get_resource::<EntityOrder>() {
        let by_prefab = |e: &Entity| {
            world
                .get::<crate::sim::ItemRef>(*e)
                .is_some_and(|r| d.prefabs.get(r.prefab).copied().unwrap_or(false))
        };
        items.extend(order.items.iter().copied().filter(by_prefab));
    }
    if let Some(bags) = world.get_resource::<PropBags>() {
        for ((t, name), v) in &bags.0 {
            if name != "isdangerous" {
                continue;
            }
            if let (Target::Item(e), Value::Bool(on)) = (*t, v) {
                items.retain(|i| *i != e);
                if *on && world.get_entity(e).is_ok() {
                    items.push(e);
                }
            }
        }
    }
    let mut rooms: Vec<Entity> = items
        .into_iter()
        .filter_map(|e| super::objectives::item_hull(world, e))
        .collect();
    rooms.sort_unstable();
    rooms.dedup();
    if let Some(mut d) = world.get_resource_mut::<DangerousRooms>() {
        d.rooms = rooms;
    }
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
