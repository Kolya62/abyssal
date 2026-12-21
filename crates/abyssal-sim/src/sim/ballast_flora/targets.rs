// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Targets: scanning from a branch, claiming and releasing items, the
//! ignore list, and the "claimed by ballast flora" test for the AI.
//!
//! Rules: `docs/specs/ballast-flora.md` §8 (scan, claim, contains, ignore
//! list), §13.2 (release), §14 (AI hook).

use bevy_ecs::prelude::{Entity, World};

use super::{Flora, Floras, IRect, TAG_MASK, origin};
use crate::physics::{category, to_sim};
use crate::sim::characters::CharacterStatics;
use crate::sim::power::{PowerNet, Role};
use crate::sim::{EntityIndex, EntityOrder, ItemRef, LocalRect, Physics, SubIndex};

/// The result of a scan (§8.1).
pub(super) enum Scan {
    /// Nothing to pursue (maybe a claim was made at once).
    Nothing,
    /// Pursue this item from the scanning branch.
    Pursue(Entity),
}

/// The item's world rect as an integer rectangle.
fn item_world_rect(world: &World, item: Entity) -> Option<IRect> {
    let r = world.get::<LocalRect>(item)?.0;
    let sub = world.get::<SubIndex>(item).map_or(0, |s| s.0);
    let o = crate::sim::weapons::sub_origin(world, sub);
    Some(IRect {
        x: (r.x as f32 + o[0]) as i32,
        y: (r.y as f32 + o[1]) as i32,
        w: r.w,
        h: r.h,
    })
}

/// §8.3: the branch cell moved by the origin's world position (truncated)
/// overlaps the item's world rect strictly.
pub(super) fn contains(world: &World, f: &Flora, branch: usize, item: Entity) -> bool {
    let o = origin(world, f);
    let cell = f.arena[branch]
        .rect
        .moved([o.world[0] as i32, o.world[1] as i32]);
    item_world_rect(world, item).is_some_and(|r| cell.intersects(&r))
}

/// The item's position in its submarine's frame.
fn item_local(world: &World, item: Entity) -> Option<[f32; 2]> {
    crate::sim::effects::target::item_local_position(world, item)
}

/// §8.1: scans for a target from a branch.
pub(super) fn scan(world: &mut World, f: &mut Flora, branch: usize) -> Scan {
    let o = origin(world, f);
    let p = f.arena[branch].position;
    let w = o.world_of(p);
    let sight = f.props.sight as f32;
    let items = world.resource::<EntityOrder>().items.clone();
    let mut best: Option<Entity> = None;
    let mut best_priority = 0i32;
    for item in items {
        if world.get::<ItemRef>(item).is_none() {
            continue;
        }
        if world.get::<SubIndex>(item).map(|s| s.0) != Some(f.sub) {
            continue;
        }
        let ip = crate::sim::effects::item_world_position(world, item);
        let (dx, dy) = (ip[0] - w[0], ip[1] - w[1]);
        if dx * dx + dy * dy > sight * sight {
            continue;
        }
        if is_claimed(world, item) || f.ignore.iter().any(|(e, _)| *e == item) {
            continue;
        }
        let tags = crate::sim::ai::items::item_tags(world, item);
        let Some(priority) = f
            .prefab
            .targets
            .iter()
            .find(|r| {
                r.priority > best_priority
                    && r.tags
                        .iter()
                        .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
            })
            .map(|r| r.priority)
        else {
            continue;
        };
        if !visible(world, f, branch, item) {
            continue;
        }
        best_priority = priority;
        best = Some(item);
    }
    let Some(best) = best else {
        return Scan::Nothing;
    };
    let list = f.list.clone();
    for i in list {
        let b = &f.arena[i];
        if b.health() > 0.0 && !b.is_root_growth && contains(world, f, i, best) {
            claim(world, f, best, Some(i));
            return Scan::Nothing;
        }
    }
    Scan::Pursue(best)
}

/// §8.1 step 2.4: two rays between the item and the branch (hidden space,
/// offset by ∓(16, 16)); a first hit on a submarine body, a structure or
/// another item blocks.
fn visible(world: &World, f: &Flora, branch: usize, item: Entity) -> bool {
    let Some(local) = item_local(world, item) else {
        return false;
    };
    let hidden = super::hidden_of_sub(world, f.sub);
    let item_hidden = [hidden[0] + local[0], hidden[1] + local[1]];
    let o = origin(world, f);
    let branch_hidden = o.hidden_of(f.arena[branch].position);
    for h in [-16.0f32, 16.0] {
        let a = [item_hidden[0] + h, item_hidden[1] + h];
        let b = [branch_hidden[0] + h, branch_hidden[1] + h];
        if blocked(world, a, b, item) {
            return false;
        }
    }
    true
}

/// The first hit of a visibility ray (`CheckVisibility`): level, wall and
/// repairable-wall fixtures; sensors, platforms, stairs, hull fixtures and
/// branch bodies ignored.
fn blocked(world: &World, a: [f32; 2], b: [f32; 2], target: Entity) -> bool {
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let scene = &physics.0;
    let solver = scene.solver();
    let index = world.get_resource::<EntityIndex>();
    let statics = world.get_resource::<CharacterStatics>();
    let (start, end) = (to_sim(a), to_sim(b));
    let d = end - start;
    if d.x * d.x + d.y * d.y < 1e-8 {
        return false;
    }
    let mut best: Option<(abyssal_physics::FixtureHandle, f32)> = None;
    solver.ray_cast_filtered(
        start,
        end,
        category::WALL | category::REPAIRABLE_WALL | category::LEVEL,
        |fx, _, _, fraction| {
            let Some(f) = solver.fixture(fx) else {
                return -1.0;
            };
            let cats = f.filter().categories;
            if f.is_sensor() || cats & (category::PLATFORM | category::STAIRS) != 0 {
                return -1.0;
            }
            let hull_fixture = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&crate::EntityId(u)))
            });
            if hull_fixture {
                return -1.0;
            }
            let body_data = solver.body(f.body()).map_or(0, |b| b.user_data);
            if body_data & TAG_MASK == super::FLORA_TAG {
                return -1.0;
            }
            if best.is_none_or(|(_, bf)| fraction < bf) {
                best = Some((fx, fraction));
            }
            fraction
        },
    );
    let Some((fx, _)) = best else {
        return false;
    };
    let Some(fixture) = solver.fixture(fx) else {
        return false;
    };
    let body = fixture.body();
    if scene.submarine_of_body(body).is_some() {
        // An item's fixture on the submarine body counts as that item.
        let id = crate::EntityId(fixture.user_data as u16);
        if fixture.user_data & TAG_MASK == 0
            && let Some(e) = index.and_then(|i| i.get(id))
            && world.get::<ItemRef>(e).is_some()
        {
            return e != target;
        }
        return true;
    }
    let data = solver.body(body).map_or(0, |b| b.user_data);
    if data & TAG_MASK != 0 {
        return false;
    }
    let Some(e) = u16::try_from(data)
        .ok()
        .and_then(|id| index.and_then(|i| i.get(crate::EntityId(id))))
    else {
        return false;
    };
    if world.get::<ItemRef>(e).is_some() {
        return e != target;
    }
    world.get::<crate::sim::StructureRef>(e).is_some()
}

/// Claimed by any flora (`Infector` set).
fn is_claimed(world: &World, item: Entity) -> bool {
    world
        .get_resource::<Floras>()
        .is_some_and(|f| f.infectors.contains_key(&item))
}

/// §8.2: claims `item` with `branch` (none while loading without one).
pub(super) fn claim(world: &mut World, f: &mut Flora, item: Entity, branch: Option<usize>) {
    if let Some(mut floras) = world.get_resource_mut::<Floras>() {
        floras.infectors.insert(item, (f.hull, branch));
    }
    if let Some(id) = super::gid(world, item)
        && let Some(net) = world.get_resource::<PowerNet>()
        && let Some(idx) = net.item_index(id)
    {
        for d in net.devices() {
            if d.item != idx {
                continue;
            }
            let key = (id, d.component);
            let list = match d.role {
                Role::Transfer(_) | Role::Relay(..) | Role::Distributor(..) => &mut f.claimed_boxes,
                Role::Battery(_) => &mut f.claimed_batteries,
                _ => continue,
            };
            if !list.contains(&key) {
                list.push(key);
            }
        }
    }
    if !f.claimed.contains(&item) {
        f.claimed.push(item);
    }
    if let Some(b) = branch {
        f.arena[b].claimed = Some(item);
    }
}

/// §13.2: releases a claim.
pub(super) fn release(world: &mut World, f: &mut Flora, item: Entity) {
    if !f.ignore.iter().any(|(e, _)| *e == item) {
        f.ignore.push((item, 10));
    }
    f.claimed.retain(|&e| e != item);
    if let Some(mut floras) = world.get_resource_mut::<Floras>() {
        floras.infectors.remove(&item);
    }
    for b in &mut f.arena {
        if b.claimed == Some(item) {
            b.claimed = None;
        }
    }
    if let Some(id) = super::gid(world, item) {
        f.claimed_boxes.retain(|(i, _)| *i != id);
        f.claimed_batteries.retain(|(i, _)| *i != id);
    }
}

/// §8.4: advances the ignore list by one growth step.
pub(super) fn advance_ignore(f: &mut Flora) {
    f.ignore.retain_mut(|(_, v)| {
        if *v <= 0 {
            false
        } else {
            *v -= 1;
            true
        }
    });
}

/// Adds an item to the ignore list unless it is there.
pub(super) fn ignore(f: &mut Flora, item: Entity, steps: i32) {
    if !f.ignore.iter().any(|(e, _)| *e == item) {
        f.ignore.push((item, steps));
    }
}

/// "Claimed by ballast flora" for the AI (§14): the item is in the claimed
/// set of the flora rooted in the item's **current** hull.
pub(crate) fn claimed_by_flora(world: &World, item: Entity) -> bool {
    let Some(floras) = world.get_resource::<Floras>() else {
        return false;
    };
    if floras.list.is_empty() {
        return false;
    }
    let Some(hull) = crate::sim::effects::target::item_hull(world, item) else {
        return false;
    };
    floras
        .list
        .iter()
        .find(|f| f.hull == hull)
        .is_some_and(|f| f.claimed.contains(&item))
}

/// The hull holds a flora root or a living branch of a flora of `sub`
/// (`ai-objectives.md` §3.1).
pub(crate) fn hull_has_flora(world: &World, hull: Entity, sub: usize) -> bool {
    let Some(floras) = world.get_resource::<Floras>() else {
        return false;
    };
    floras.list.iter().any(|f| {
        f.hull == hull
            || (f.sub == sub
                && f.branches()
                    .any(|b| b.hull == Some(hull) && b.health() > 0.0 && !b.removed))
    })
}

/// The report rule (§14): a broken-through flora of `sub` with more than
/// two living branches in `hull`.
pub(crate) fn hull_needs_report(world: &World, hull: Entity, sub: usize) -> bool {
    let Some(floras) = world.get_resource::<Floras>() else {
        return false;
    };
    floras.list.iter().any(|f| {
        f.sub == sub
            && f.props.has_broken_through
            && f.branches()
                .filter(|b| b.hull == Some(hull) && b.health() > 0.0 && !b.removed)
                .count()
                > 2
    })
}
