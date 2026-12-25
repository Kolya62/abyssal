// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The coordinate spaces of a use and the repair pass in one space: waking
//! resting ragdolls, the multi-hit walk or the single closest hit,
//! extinguishing along the ray and the fire chance.
//!
//! Rules: `docs/specs/repair-tool.md` §4.5 (spaces), §6 (the pass).

use abyssal_content::prefabs::repair_tool::{RepairToolDef, UsableIn};
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use abyssal_physics::{BodyHandle, FixtureHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::fix::{self, Kind, Owner};
use super::pick::{self, LastPick, PickFilter};
use super::ray::{self, Ray};
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::ItemFx;
use crate::sim::effects::triggers::item_in_water;
use crate::sim::fire::{self, FireStart, Fires};
use crate::sim::gardening::Tends;
use crate::sim::gardening::planter::{self, Planter, Supply};
use crate::sim::net::deeds::{self, What};
use crate::sim::water::HullState;
use crate::sim::weapons::{self, turret::Mount};
use crate::sim::{EntityOrder, ItemCondition, LocalRect, Physics, SubIndex, Unsynced, WallState};

// Matches original behaviour: repair-tool.md §1.
const OUTSIDE_SEARCH_FACTOR: f32 = 5.0;
const WAKE_BOX: f32 = 1000.0;
const EXTINGUISH_STEP: f32 = 0.1;
const FIRE_POSITION_FACTOR: f32 = 0.9;

/// Everything one use needs in its passes.
pub(crate) struct Ctx<'a> {
    /// The tool item.
    pub item: Entity,
    /// Its prefab.
    pub prefab: usize,
    /// Component index.
    pub k: usize,
    /// The tool.
    pub def: &'a RepairToolDef,
    /// The user.
    pub user: Option<Entity>,
    /// The turret the tool is part of.
    pub mount: Option<Mount>,
    /// Degree of success.
    pub dos: f32,
    /// Its fire damage now: an effect of its fuel may have changed it.
    pub fire_damage: f32,
    /// The use dt.
    pub dt: f32,
    /// The item's hull.
    pub hull: Option<Entity>,
    /// The barrel point (world px).
    pub barrel_world: [f32; 2],
    /// The barrel emitters' angle (rad).
    pub emit_angle: f32,
    /// The tool's world position (px).
    pub tool_world: [f32; 2],
    /// The tool frame's space.
    pub frame_space: Option<usize>,
}

/// §4.5: the passes of one use; returns the last pass's picked fraction.
pub(crate) fn run(world: &mut World, ctx: &Ctx<'_>, r: &Ray) -> f32 {
    let parent_sub = ctx
        .user
        .and_then(|u| world.get::<Ragdoll>(u).and_then(|rd| rd.sub))
        .or_else(|| {
            world
                .get::<SubIndex>(ctx.item)
                .map(|s| s.0)
                .filter(|_| ctx.frame_space.is_some())
        });
    if let Some(s) = parent_sub
        && ctx.hull.is_some()
    {
        let start = weapons::to_space(world, Some(s), r.world_start);
        let end = weapons::to_space(world, Some(s), r.world_end);
        return pass(world, ctx, r, Some(s), start, end, 1.0);
    }
    // Outside: characters first (they are in world space only).
    let mut max_fraction = 1.0;
    if !ctx.def.repair_multiple && !ctx.def.ignore_characters {
        let start = weapons::to_space(world, None, r.world_start);
        let end = weapons::to_space(world, None, r.world_end);
        let any = |_: &Solver, _: FixtureHandle| true;
        let filter = PickFilter {
            mask: Some(category::CHARACTER),
            ignore_sensors: true,
            ignored: &r.ignored,
            custom: &any,
            allow_inside: false,
        };
        if pick::pick_body(world, start, end, &filter).is_some() {
            max_fraction = world.resource::<LastPick>().fraction;
        }
    }
    let mut last = 1.0;
    let subs = world
        .get_resource::<Physics>()
        .map_or(0, |p| p.0.submarine_count());
    for s in 0..subs {
        if !sub_in_reach(
            world,
            s,
            ctx.tool_world,
            ctx.def.range * OUTSIDE_SEARCH_FACTOR,
        ) {
            continue;
        }
        let start = weapons::to_space(world, Some(s), r.world_start);
        let end = weapons::to_space(world, Some(s), r.world_end);
        last = pass(world, ctx, r, Some(s), start, end, max_fraction);
    }
    let start = weapons::to_space(world, None, r.world_start);
    let end = weapons::to_space(world, None, r.world_end);
    let _ = last;
    pass(world, ctx, r, None, start, end, 1.0)
}

/// Does a submarine's border rect (its hulls and walls, world) meet the
/// circle around the tool?
fn sub_in_reach(world: &World, sub: usize, center: [f32; 2], radius: f32) -> bool {
    let o = weapons::sub_origin(world, sub);
    let order = world.resource::<EntityOrder>();
    let mut bounds: Option<[f32; 4]> = None;
    let mut add = |r: &crate::Rect| {
        let (l, t) = (r.x as f32, r.y as f32);
        let (rr, b) = (l + r.w as f32, t - r.h as f32);
        bounds = Some(match bounds {
            Some([a, bb, c, d]) => [a.min(l), bb.max(t), c.max(rr), d.min(b)],
            None => [l, t, rr, b],
        });
    };
    for &h in &order.hulls {
        if let Some(h) = world.get::<HullState>(h).filter(|h| h.sub == sub) {
            add(&h.rect);
        }
    }
    for &w in &order.structures {
        if let Some(w) = world.get::<WallState>(w).filter(|w| w.sub == sub) {
            for s in &w.sections {
                add(&s.rect);
            }
        }
    }
    let Some([l, t, r, b]) = bounds else {
        return false;
    };
    let c = [center[0] - o[0], center[1] - o[1]];
    let cx = c[0].clamp(l, r);
    let cy = c[1].clamp(b, t);
    let (dx, dy) = (c[0] - cx, c[1] - cy);
    dx * dx + dy * dy <= radius * radius
}

/// One repair pass (§6) in `space` from `start` to `end` (sim); returns
/// the picked fraction.
fn pass(
    world: &mut World,
    ctx: &Ctx<'_>,
    r: &Ray,
    space: Option<usize>,
    start: Vec2,
    end: Vec2,
    max_fraction: f32,
) -> f32 {
    let def = ctx.def;
    // §6.1.
    let mut mask = category::WALL
        | category::ITEM
        | category::LEVEL
        | category::REPAIRABLE_WALL
        | category::ITEM_BLOCKING;
    if !def.ignore_characters {
        mask |= category::CHARACTER;
    }
    // §6.2.
    if severs(world, ctx) {
        wake_ragdolls(world, ctx, space, start, end);
    }
    let last_fraction = if def.repair_multiple {
        multi(world, ctx, r, space, start, end, mask)
    } else {
        single(world, ctx, r, space, start, end, mask, max_fraction)
    };
    // §6.5.
    if def.extinguish_amount > 0.0 && ctx.hull.is_some() {
        let mut points = Vec::new();
        let mut x = 0.0f32;
        while x <= last_fraction {
            let p = start + x * (end - start);
            points.push(weapons::to_world(world, space, p));
            x += EXTINGUISH_STEP;
        }
        let (_, real) = fire::extinguish_real_at(world, &points, ctx.hull, def.extinguish_amount);
        if real > 0 {
            deeds::plain(world, ctx.user, What::Extinguished(real));
        }
    }
    water_plants(world, ctx, r, mask);
    // §6.7: authority only; drawn every pass.
    let authority = world.get_resource::<Fires>().is_none_or(|f| f.authority);
    if authority {
        let v = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 1.0);
        if v < def.fire_probability * ctx.dt && ctx.hull.is_some() {
            let p = start + (last_fraction * FIRE_POSITION_FACTOR) * (end - start);
            let point = weapons::to_world(world, space, p);
            let source = ctx.user.and_then(|u| weapons::gid(world, u));
            fire::start_fire(
                world,
                &FireStart {
                    hint: ctx.hull,
                    source,
                    ..FireStart::at(point)
                },
            );
        }
    }
    last_fraction
}

/// §6.6: planters under the spray get water and fertilizer, and the one a
/// bot is tending in any case.
fn water_plants(world: &mut World, ctx: &Ctx<'_>, r: &Ray, mask: u32) {
    let def = ctx.def;
    let wrong_place = def.usable_in == UsableIn::Air && item_in_water(world, ctx.item);
    let supply = Supply {
        water: if wrong_place {
            0.0
        } else {
            def.water_amount * ctx.dt
        },
        fertilizer: def.fertilizer_amount * ctx.dt,
    };
    let Some(sub) = world.get::<SubIndex>(ctx.item).map(|s| s.0) else {
        return;
    };
    if supply.water <= 0.0 && supply.fertilizer <= 0.0 {
        return;
    }
    let tended = ctx
        .user
        .and_then(|u| world.get::<Tends>(u))
        .filter(|t| t.tool == ctx.item)
        .map(|t| t.planter);
    let planters: Vec<Entity> = world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&p| {
            world.get::<Planter>(p).is_some()
                && world.get::<SubIndex>(p).map(|s| s.0) == Some(sub)
                && planter::placed(world, p)
                && (tended == Some(p) || under_spray(world, p, sub, r, def.range, mask))
        })
        .collect();
    for p in planters {
        planter::supply(world, p, supply, ctx.user);
    }
}

/// The planter is below the spray point, within range, with nothing between.
fn under_spray(world: &World, planter: Entity, sub: usize, r: &Ray, range: f32, mask: u32) -> bool {
    let Some(rect) = world.get::<LocalRect>(planter).map(|r| r.0) else {
        return false;
    };
    let o = weapons::sub_origin(world, sub);
    let (left, top) = (o[0] + rect.x as f32, o[1] + rect.y as f32);
    let [x, y] = r.world_start;
    if x <= left || x >= left + rect.w as f32 || top >= y || y - top > range {
        return false;
    }
    let any = |_: &Solver, _: FixtureHandle| true;
    let filter = PickFilter {
        mask: Some(mask),
        ignore_sensors: true,
        ignored: &r.ignored,
        custom: &any,
        allow_inside: false,
    };
    let from = weapons::to_space(world, Some(sub), r.world_start);
    let to = weapons::to_space(
        world,
        Some(sub),
        weapons::item_world_position(world, planter),
    );
    world
        .get_resource::<Physics>()
        .is_none_or(|p| pick::closest(p.0.solver(), from, to, &filter).0.is_none())
}

/// The tool's OnUse/OnSuccess effects can sever limbs (§6.2).
fn severs(world: &World, ctx: &Ctx<'_>) -> bool {
    let any = |fx: &ItemFx, list: &[u32]| {
        list.iter().any(|&i| {
            fx.effects.effects.get(i as usize).is_some_and(|d| {
                matches!(d.action, ActionType::OnUse | ActionType::OnSuccess)
                    && d.sever_limbs_probability > 0.0
            })
        })
    };
    let own = world.get::<ItemFx>(ctx.item);
    if own.is_some_and(|fx| {
        let c = fx.effects.components.get(ctx.k);
        c.is_some_and(|c| any(fx, &c.effects))
    }) {
        return true;
    }
    let ammo = ctx.mount.and_then(|m| m.ammo);
    ammo.and_then(|a| world.get::<ItemFx>(a))
        .is_some_and(|fx| fx.effects.components.iter().any(|c| any(fx, &c.hits)))
}

/// §6.2: resting ragdolls near the tool with a limb ahead of the ray
/// start within range are woken so their bodies take part in the cast.
fn wake_ragdolls(world: &mut World, ctx: &Ctx<'_>, space: Option<usize>, start: Vec2, end: Vec2) {
    let dir = end - start;
    let range = ctx.def.range * DISPLAY_TO_SIM;
    let tool = ctx.tool_world;
    let ray_start = weapons::to_world(world, space, start);
    let chars = world.resource::<EntityOrder>().characters.clone();
    let mut wake: Vec<BodyHandle> = Vec::new();
    let Some(physics) = world.get_resource::<Physics>() else {
        return;
    };
    let solver = physics.0.solver();
    for c in chars {
        let (Some(ch), Some(rd)) = (world.get::<Character>(c), world.get::<Ragdoll>(c)) else {
            continue;
        };
        if !ch.enabled || ch.removed {
            continue;
        }
        let resting = rd
            .limbs
            .iter()
            .all(|l| solver.body(l.body).is_none_or(|b| !b.is_awake()));
        if !resting {
            continue;
        }
        let limb_world = |b: BodyHandle| {
            solver
                .body(b)
                .map(|b| weapons::to_world(world, rd.sub, b.position()))
        };
        let Some(m) = rd.limbs.first().and_then(|l| limb_world(l.body)) else {
            continue;
        };
        if (m[0] - tool[0]).abs() > WAKE_BOX || (m[1] - tool[1]).abs() > WAKE_BOX {
            continue;
        }
        let near = rd.limbs.iter().any(|l| {
            limb_world(l.body).is_some_and(|p| {
                let d = Vec2::new(
                    (p[0] - tool[0]) * DISPLAY_TO_SIM,
                    (p[1] - tool[1]) * DISPLAY_TO_SIM,
                );
                let ahead = [p[0] - ray_start[0], p[1] - ray_start[1]];
                d.length_squared() < range * range && ahead[0] * dir.x + ahead[1] * dir.y > 0.0
            })
        });
        if near {
            wake.extend(rd.limbs.iter().map(|l| l.body));
        }
    }
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        for b in wake {
            let _ = solver.set_awake(b, true);
        }
    }
}

/// §6.3 multi-hit walk; returns `lastFraction`.
fn multi(
    world: &mut World,
    ctx: &Ctx<'_>,
    r: &Ray,
    space: Option<usize>,
    start: Vec2,
    end: Vec2,
    mask: u32,
) -> f32 {
    let def = ctx.def;
    let item = ctx.item;
    let custom = |solver: &Solver, fx: FixtureHandle| {
        if !ray::not_submarine_body(world, solver, fx, space) {
            return false;
        }
        let Some(f) = solver.fixture(fx) else {
            return false;
        };
        let special = f.is_sensor() || f.filter().categories & category::REPAIRABLE_WALL != 0;
        match fix::owner_of(world, solver, f.body()) {
            Owner::Structure(_) if special && def.repair_through_holes => false,
            // Vine tiles only for tools with fire damage (§6.3 step 1).
            Owner::FloraBranch(_) => def.fire_damage > 0.0,
            Owner::Unknown if special => false,
            Owner::Item(e) if e == item => false,
            _ => true,
        }
    };
    let filter = PickFilter {
        mask: Some(mask),
        ignore_sensors: false,
        ignored: &r.ignored,
        custom: &custom,
        allow_inside: true,
    };
    let (hits, last) = {
        let Some(physics) = world.get_resource::<Physics>() else {
            return 1.0;
        };
        let prev = world
            .get_resource::<LastPick>()
            .copied()
            .unwrap_or_default();
        pick::all(physics.0.solver(), start, end, &filter, prev)
    };
    world.insert_resource(last);
    let mut bodies: Vec<BodyHandle> = Vec::new();
    for b in &hits.bodies {
        if !bodies.contains(b) {
            bodies.push(*b);
        }
    }
    let mut last_fraction = last.fraction;
    let mut last_type: Option<Kind> = None;
    let mut hit_characters: Vec<Entity> = Vec::new();
    for body in bodies {
        let owner = match world.get_resource::<Physics>() {
            Some(p) => fix::owner_of(world, p.0.solver(), body),
            None => break,
        };
        let kind = owner.kind();
        if !def.repair_through_walls
            && kind.is_some()
            && kind != last_type
            && matches!(last_type, Some(Kind::Item | Kind::Structure))
        {
            break;
        }
        if !def.repair_multiple_walls
            && (matches!(owner, Owner::Structure(_))
                || matches!(owner, Owner::Item(e) if world.get::<crate::sim::DoorState>(e).is_some()))
        {
            break;
        }
        if let Owner::Limb(c, _) | Owner::Character(c) = owner {
            if hit_characters.contains(&c) {
                continue;
            }
            hit_characters.push(c);
        }
        let f = hits.dist(body);
        if !def.repair_through_walls
            && last_type == Some(Kind::Structure)
            && def.range * (f - last_fraction) > def.max_overlapping_wall_dist
        {
            break;
        }
        let picked = start + f * (end - start);
        if fix::fix_body(world, ctx, space, owner, picked) {
            last_fraction = f;
            if kind.is_some() {
                last_type = kind;
            }
        }
    }
    last_fraction
}

/// §6.4 single-hit; returns the picked fraction.
#[allow(clippy::too_many_arguments)]
fn single(
    world: &mut World,
    ctx: &Ctx<'_>,
    r: &Ray,
    space: Option<usize>,
    start: Vec2,
    end: Vec2,
    mask: u32,
    max_fraction: f32,
) -> f32 {
    let def = ctx.def;
    let item = ctx.item;
    let custom = |solver: &Solver, fx: FixtureHandle| {
        if !ray::not_submarine_body(world, solver, fx, space) {
            return false;
        }
        let Some(f) = solver.fixture(fx) else {
            return false;
        };
        let special = f.is_sensor() || f.filter().categories & category::REPAIRABLE_WALL != 0;
        match fix::owner_of(world, solver, f.body()) {
            Owner::Structure(_) if special && def.repair_through_holes => false,
            Owner::FloraBranch(_) => def.fire_damage > 0.0,
            Owner::Item(e) if e == item => false,
            Owner::Item(e) => {
                if !def.hit_items {
                    return false;
                }
                let broken = world
                    .get::<ItemCondition>(e)
                    .is_some_and(|c| c.value <= 0.0);
                !broken || (def.hit_broken_doors && world.get::<crate::sim::DoorState>(e).is_some())
            }
            Owner::Unknown => false,
            _ => true,
        }
    };
    let filter = PickFilter {
        mask: Some(mask),
        ignore_sensors: false,
        ignored: &r.ignored,
        custom: &custom,
        allow_inside: true,
    };
    let d = end - start;
    let (hit, last) = if d.length_squared() < 0.0001 {
        (None, None)
    } else {
        match world.get_resource::<Physics>() {
            Some(p) => {
                let (h, l) = pick::closest(p.0.solver(), start, end, &filter);
                (h, Some(l))
            }
            None => (None, None),
        }
    };
    if let Some(l) = last {
        world.insert_resource(l);
    }
    let last = world
        .get_resource::<LastPick>()
        .copied()
        .unwrap_or_default();
    if last.fraction <= max_fraction
        && let Some(h) = hit
    {
        let owner = match world.get_resource::<Physics>() {
            Some(p) => fix::owner_of(world, p.0.solver(), h.body),
            None => Owner::Unknown,
        };
        fix::fix_body(world, ctx, space, owner, last.position);
    }
    last.fraction
}
