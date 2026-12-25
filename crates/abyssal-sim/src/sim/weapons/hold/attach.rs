// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Attaching holdables to walls.
//!
//! Rules: `docs/specs/holdable.md` §7.1 (use of an attachable), §8.1
//! (attach position), §8.2 (can it be attached), §8.3 (attaching), §8.5
//! (detaching), §11 (sounds: the attach is an item use, so `OnUse` effects
//! and sounds run), §14.7 (worked example).
//!
//! Not modelled (no data yet): level cells (outside a submarine the point is
//! only snapped), structures accepting attachments (`allowattachitems`),
//! multiplayer requests. Blueprints (`home-harbor/11-catalogs.md` §2, §3)
//! become the item they are for.

use abyssal_content::prefabs::weapons::AttachDef;
use bevy_ecs::prelude::{Entity, World};

use super::super::{Weapon, WeaponLibrary, gid, to_space};
use crate::physics::category;
use crate::sim::characters::Ragdoll;
use crate::sim::effects::target::{HullRects, character_world_position, sub_origin};
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::inventory::with_world_inventories;
use crate::sim::misc_items::furnishing::{Blueprint, Furnishing};
use crate::sim::net::{NetAction, actions};
use crate::sim::{EntityOrder, ItemRef, LocalRect, Physics, SubIndex};

/// Max attach distance (px): 0.95 × the default interact distance 120.
// Matches original behaviour: attach reach (`holdable.md` §13).
pub const MAX_ATTACH: f32 = 0.95 * 120.0;
/// Length of the floor ray (px).
pub const FLOOR_RAY: f32 = 2.0 * MAX_ATTACH;
/// Attach grid (px).
pub const GRID: f32 = 16.0;
/// Overlap tolerance per axis (px).
pub const OVERLAP_TOLERANCE: f32 = 4.0;

/// Which fixtures a placement ray hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RayKind {
    /// Walls (door fixtures skipped; sensors ignored when asked).
    Wall {
        /// Ignore sensors (`allowattachinsidedoors`).
        ignore_sensors: bool,
    },
    /// Walls and platforms, sensors ignored.
    WallOrPlatform,
}

/// The grid offset o of §8.1 step 4 for half the item size.
pub fn grid_offset(half: [f32; 2]) -> [f32; 2] {
    [-(half[0] % GRID), half[1] % GRID]
}

/// §8.1 step 7: snaps a point to the grid (round half to even), keeping y
/// for floor attachers. `s` is the submarine position.
pub fn snap(a: [f32; 2], half: [f32; 2], floor: bool, s: [f32; 2]) -> [f32; 2] {
    let o = grid_offset(half);
    let q = [a[0] + o[0] - s[0], a[1] + o[1] - s[1]];
    let x = (q[0] / GRID).round_ties_even() * GRID;
    let y = if floor {
        q[1]
    } else {
        (q[1] / GRID).round_ties_even() * GRID
    };
    [x - o[0] + s[0], y - o[1] + s[1]]
}

/// Rounds towards the user to the grid (§8.1 step 5.1).
fn towards(q: f32, m: f32) -> f32 {
    let g = q / GRID;
    let r = if m > 0.0 {
        g.floor()
    } else if m < 0.0 {
        g.ceil()
    } else {
        g.round_ties_even()
    };
    r * GRID
}

/// The attach position of §8.1 for a user inside a submarine, in a frame
/// where the submarine position is `s` (px). `ray(from, to, kind)` returns
/// the fraction of the closest hit. (0,0) = unusable (a floor attacher
/// without floor).
#[allow(clippy::too_many_arguments)]
pub fn position_inside(
    user: [f32; 2],
    cursor: [f32; 2],
    s: [f32; 2],
    half: [f32; 2],
    snapping: bool,
    allow_inside_doors: bool,
    floor: bool,
    rect_height: f32,
    mut ray: impl FnMut([f32; 2], [f32; 2], RayKind) -> Option<f32>,
) -> [f32; 2] {
    // 3.
    let mut m = [cursor[0] - user[0], cursor[1] - user[1]];
    let len = m[0].hypot(m[1]);
    if len > MAX_ATTACH {
        m = [m[0] / len * MAX_ATTACH, m[1] / len * MAX_ATTACH];
    }
    let mut a = [user[0] + m[0], user[1] + m[1]];
    let o = grid_offset(half);
    let sign = |v: f32| {
        if v > 0.0 {
            1.0
        } else if v < 0.0 {
            -1.0
        } else {
            0.0
        }
    };
    // 5.1. The ray is padded by half the item along m.
    let local_user = [user[0] - s[0], user[1] - s[1]];
    let end = [
        local_user[0] + m[0] + half[0] * sign(m[0]),
        local_user[1] + m[1] + half[1] * sign(m[1]),
    ];
    if let Some(f) = ray(
        local_user,
        end,
        RayKind::Wall {
            ignore_sensors: allow_inside_doors,
        },
    ) {
        a = [user[0] + m[0] * f, user[1] + m[1] * f];
        if snapping {
            let q = [a[0] + o[0] - s[0], a[1] + o[1] - s[1]];
            a = [
                towards(q[0], m[0]) - o[0] + s[0],
                towards(q[1], m[1]) - o[1] + s[1],
            ];
        }
    }
    // 5.2. Push out of walls and platforms on the four sides.
    let mut correction = [0.0f32; 2];
    for d in [[-1.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, -1.0]] {
        let from = [a[0] - s[0], a[1] - s[1]];
        let to = [from[0] + d[0] * half[0], from[1] + d[1] * half[1]];
        if let Some(f) = ray(from, to, RayKind::WallOrPlatform) {
            correction[0] -= half[0] * d[0] * (1.0 - f);
            correction[1] -= half[1] * d[1] * (1.0 - f);
        }
    }
    a = [a[0] + correction[0], a[1] + correction[1]];
    // 5.3.
    if floor {
        let from = [a[0] - s[0], a[1] - s[1]];
        let to = [from[0], from[1] - FLOOR_RAY];
        match ray(from, to, RayKind::WallOrPlatform) {
            Some(f) => {
                a = [
                    from[0] + s[0],
                    from[1] - FLOOR_RAY * f + rect_height / 2.0 + s[1],
                ];
            }
            None => return [0.0, 0.0],
        }
    }
    // 7.
    if snapping { snap(a, half, floor, s) } else { a }
}

/// The attach position (world px) of `item` aimed by `user` (§8.1); without
/// the grid while they hold the key for interaction labels.
pub fn attach_position(world: &World, user: Entity, item: Entity) -> Option<[f32; 2]> {
    let def = super::holdable_def(world, item)?;
    let rect = world.get::<LocalRect>(item)?.0;
    let half = [rect.w as f32 / 2.0, rect.h as f32 / 2.0];
    let u = character_world_position(world, user)?;
    let cursor = world
        .get::<crate::sim::characters::Character>(user)
        .and_then(|c| c.cursor)
        .unwrap_or(u);
    let rd = world.get::<Ragdoll>(user)?;
    let snapping = !world
        .get::<Interactor>(user)
        .is_some_and(|i| i.input.label_mode);
    let Some(sub) = rd.sub else {
        // Outside without a level: the clamped point, snapped.
        let mut m = [cursor[0] - u[0], cursor[1] - u[1]];
        let len = m[0].hypot(m[1]);
        if len > MAX_ATTACH {
            m = [m[0] / len * MAX_ATTACH, m[1] / len * MAX_ATTACH];
        }
        let at = [u[0] + m[0], u[1] + m[1]];
        let floor = def.attach.attaches_to_floor;
        return Some(if snapping {
            snap(at, half, floor, [0.0; 2])
        } else {
            at
        });
    };
    let s = sub_origin(world, sub);
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let to_solver = |p: [f32; 2]| to_space(world, Some(sub), [p[0] + s[0], p[1] + s[1]]);
    let ray = |from: [f32; 2], to: [f32; 2], kind: RayKind| -> Option<f32> {
        let (mask, ignore_sensors) = match kind {
            RayKind::Wall { ignore_sensors } => (category::WALL, ignore_sensors),
            RayKind::WallOrPlatform => (category::WALL | category::PLATFORM, true),
        };
        let mut best: Option<f32> = None;
        solver.ray_cast_filtered(to_solver(from), to_solver(to), mask, |fh, _, _, f| {
            let Some(fx) = solver.fixture(fh) else {
                return -1.0;
            };
            if ignore_sensors && fx.is_sensor() {
                return -1.0;
            }
            let door = solver.body(fx.body()).is_some_and(|b| {
                u16::try_from(b.user_data)
                    .ok()
                    .and_then(|id| physics.0.door_body_enabled(crate::EntityId(id)))
                    .is_some()
            });
            if door && matches!(kind, RayKind::Wall { .. }) {
                return -1.0;
            }
            best = Some(best.map_or(f, |b: f32| b.min(f)));
            f
        });
        best
    };
    Some(position_inside(
        u,
        cursor,
        s,
        half,
        snapping,
        def.attach.allow_inside_doors,
        def.attach.attaches_to_floor,
        rect.h as f32,
        ray,
    ))
}

/// The hull rect (world px, x, top y, w, h) containing a world point.
fn hull_rect_at(world: &World, p: [f32; 2]) -> Option<(Entity, [f32; 4])> {
    let rects = world.get_resource::<HullRects>()?;
    rects.0.iter().find_map(|h| {
        let o = sub_origin(world, h.sub);
        let r = h.rect;
        let (x, y) = (r.x as f32 + o[0], r.y as f32 + o[1]);
        let inside = x <= p[0] && p[0] <= x + r.w as f32 && y - r.h as f32 <= p[1] && p[1] <= y;
        inside.then_some((h.entity, [x, y, r.w as f32, r.h as f32]))
    })
}

/// Why an item cannot be attached somewhere (§8.2).
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// It is not made for that, or there is no place for it.
    NoPlace,
    /// These things are in the way.
    InTheWay(Vec<Entity>),
    /// The submarine or outpost belongs to another team.
    OtherTeam,
    /// There are as many as there may be: how many there are, how many there
    /// may be, and where.
    Enough(i32, i32, Bounds),
}

/// Where there are enough of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bounds {
    /// In the submarine.
    Submarine,
    /// In the outpost.
    Outpost,
    /// In the module of the outpost.
    Module,
    /// In the room.
    Hull,
    /// By the talents of the user; none at all: they lack the training.
    Talent,
}

/// The submarine is an outpost.
pub(crate) fn is_outpost(world: &World, sub: usize) -> bool {
    let all = world.get_resource::<crate::sim::info::SubAccess>();
    all.and_then(|a| a.0.get(sub)).is_some_and(|s| s.outpost)
}

/// The items of a kind that are up, or stand somewhere.
pub(crate) struct Standing<'w> {
    world: &'w World,
    all: Vec<Entity>,
}

impl<'w> Standing<'w> {
    /// Those of an item prefab without `except`.
    pub(crate) fn new(world: &'w World, prefab: usize, except: Option<Entity>) -> Self {
        let items = &world.resource::<EntityOrder>().items;
        let counts = |e: &Entity| {
            Some(*e) != except
                && world.get::<ItemRef>(*e).is_some_and(|r| r.prefab == prefab)
                && crate::sim::misc_items::furnishing::stands(world, *e)
        };
        let all = items.iter().copied().filter(counts).collect();
        Self { world, all }
    }

    pub(crate) fn in_sub(&self, sub: usize) -> i32 {
        let here = |e: &&Entity| self.world.get::<SubIndex>(**e).is_some_and(|s| s.0 == sub);
        self.all.iter().filter(here).count() as i32
    }

    fn in_rooms(&self, rooms: &dyn Fn(Entity) -> bool) -> i32 {
        let here = |e: &&Entity| {
            let p = super::super::item_world_position(self.world, **e);
            hull_rect_at(self.world, p).is_some_and(|(h, _)| rooms(h))
        };
        self.all.iter().filter(here).count() as i32
    }

    /// In a room and those that belong to it.
    pub(crate) fn in_hull(&self, hull: Entity) -> i32 {
        let linked = crate::sim::minimap::linked_hulls(self.world, hull);
        self.in_rooms(&|h| h == hull || linked.contains(&h))
    }

    pub(crate) fn in_module(&self, module: usize) -> i32 {
        let known = self.world.get_resource::<Furnishing>();
        self.in_rooms(&|h| known.and_then(|k| k.modules.get(&h)) == Some(&module))
    }
}

/// Whether the item can be attached at `p` (§8.2, with the limitations of
/// the module docs).
pub fn can_attach(world: &World, user: Entity, item: Entity, p: [f32; 2]) -> bool {
    check(world, user, item, p).is_ok()
}

/// [`can_attach`], and why not.
pub fn check(world: &World, user: Entity, item: Entity, p: [f32; 2]) -> Result<(), Refusal> {
    let def = super::holdable_def(world, item).ok_or(Refusal::NoPlace)?;
    let a = &def.attach;
    if !a.attachable || !a.reattachable {
        return Err(Refusal::NoPlace);
    }
    let u = character_world_position(world, user).ok_or(Refusal::NoPlace)?;
    // The item's current hull is the holder's.
    let hull = hull_rect_at(world, u);
    if a.attaches_to_floor && (hull.is_none() || p == [0.0, 0.0]) {
        return Err(Refusal::NoPlace);
    }
    // 4. Overlap with disallowed items (and doors).
    if !a.disallow_over_tags.is_empty() || !a.allow_inside_doors {
        let found = overlaps(world, item, p);
        if !found.is_empty() {
            return Err(Refusal::InTheWay(found));
        }
    }
    let sub = world.get::<Ragdoll>(user).and_then(|r| r.sub);
    // 5.1. Submarines of other teams.
    if let Some(s) = sub.filter(|_| !a.allow_in_other_teams_subs)
        && crate::sim::ai::conduct::sub_team(world, s) != crate::sim::info::team_of(world, user)
    {
        return Err(Refusal::OtherTeam);
    }
    // 5.2–5.4. How many there may be, by the item it becomes.
    let own = world.get::<ItemRef>(item).map(|r| r.prefab);
    let becomes = world.get::<Blueprint>(item).map(|b| b.places.0);
    let most = [
        a.max_per_sub,
        a.max_per_hull,
        a.max_per_outpost,
        a.max_per_outpost_module,
    ];
    if let Some(prefab) = becomes.or(own).filter(|_| most.iter().any(|m| *m >= 0)) {
        let there = Standing::new(world, prefab, Some(item));
        let within = |now: i32, most: i32, what: Bounds| {
            if most >= 0 && now >= most {
                Err(Refusal::Enough(now, most, what))
            } else {
                Ok(())
            }
        };
        if let Some(s) = sub {
            let (most, what) = if is_outpost(world, s) {
                (a.max_per_outpost, Bounds::Outpost)
            } else {
                (a.max_per_sub, Bounds::Submarine)
            };
            within(there.in_sub(s), most, what)?;
        }
        let room = hull_rect_at(world, p).or(hull).map(|(h, _)| h);
        if a.max_per_hull >= 0 {
            let room = room.ok_or(Refusal::NoPlace)?;
            within(there.in_hull(room), a.max_per_hull, Bounds::Hull)?;
        }
        let known = world.get_resource::<Furnishing>();
        if let Some(&m) = room.and_then(|h| known?.modules.get(&h)) {
            within(there.in_module(m), a.max_per_outpost_module, Bounds::Module)?;
        }
    }
    // 5.5. As many as the user's talents allow in this submarine.
    if a.limited_attachable {
        let (now, most) = attach_limit(world, user, item);
        if now >= most {
            return Err(Refusal::Enough(now, most, Bounds::Talent));
        }
    }
    // 6. Strictly inside the current hull. 7. No structures accept
    // attachments and no level cells: no.
    let inside = hull.is_some_and(|(_, r)| {
        r[0] < p[0] && p[0] < r[0] + r[2] && r[1] - r[3] < p[1] && p[1] < r[1]
    });
    if inside {
        Ok(())
    } else {
        Err(Refusal::NoPlace)
    }
}

/// How many items of this kind are attached in the user's submarine, and
/// how many the user may attach (0 without the talent).
fn attach_limit(world: &World, user: Entity, item: Entity) -> (i32, i32) {
    let now = attached_here(world, user, item);
    (now, may_attach(world, user, item))
}

fn may_attach(world: &World, user: Entity, item: Entity) -> i32 {
    let id = crate::sim::events::world::item_identifier(world, item).unwrap_or_default();
    let stat = abyssal_content::talents::stats::StatType::MaxAttachableCount;
    crate::sim::talents::saved_stat(world, user, stat, &id) as i32
}

/// How many are attached in the user's submarine.
fn attached_here(world: &World, user: Entity, item: Entity) -> i32 {
    let prefab = world.get::<ItemRef>(item).map(|r| r.prefab);
    let sub = world.get::<Ragdoll>(user).and_then(|r| r.sub);
    let items = &world.resource::<EntityOrder>().items;
    items
        .iter()
        .filter(|&&e| e != item && world.get::<ItemRef>(e).map(|r| r.prefab) == prefab)
        .filter(|&&e| world.get::<SubIndex>(e).map(|s| s.0) == sub)
        .filter(|&&e| world.get::<ItemInteract>(e).is_some_and(|i| i.attached))
        .count() as i32
}

/// §8.2 step 4: any other item with a disallowed tag or identifier (or a
/// door when doors block) overlaps the item placed at `p`.
fn overlaps(world: &World, item: Entity, p: [f32; 2]) -> Vec<Entity> {
    let Some(def) = super::holdable_def(world, item) else {
        return Vec::new();
    };
    let Some(rect) = world.get::<LocalRect>(item).map(|r| r.0) else {
        return Vec::new();
    };
    let scale = super::super::item_scale(world, item);
    let size = if def.attach.disallow_over_size != [0.0; 2] {
        [
            def.attach.disallow_over_size[0] * scale,
            def.attach.disallow_over_size[1] * scale,
        ]
    } else {
        [rect.w as f32, rect.h as f32]
    };
    let half = [
        (size[0] / 2.0 - OVERLAP_TOLERANCE).max(0.0),
        (size[1] / 2.0 - OVERLAP_TOLERANCE).max(0.0),
    ];
    let Some(lib) = world.get_resource::<WeaponLibrary>() else {
        return Vec::new();
    };
    let tags = &def.attach.disallow_over_tags;
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .copied()
        .filter(|&e| e != item)
        .filter(|&e| {
            let Some(f) = world
                .get::<ItemRef>(e)
                .and_then(|r| lib.facts.get(r.prefab))
            else {
                return false;
            };
            let tagged = tags
                .iter()
                .any(|t| f.identifier.eq_ignore_ascii_case(t) || f.tags.contains(t));
            let door = f.door && !def.attach.allow_inside_doors;
            if !tagged && !door {
                return false;
            }
            // Holdables count only while attached.
            if world
                .get::<Weapon>(e)
                .is_some_and(|w| w.defs.defs.holdable().is_some())
                && !world.get::<ItemInteract>(e).is_some_and(|i| i.attached)
            {
                return false;
            }
            let Some(r) = world.get::<LocalRect>(e).map(|r| r.0) else {
                return false;
            };
            let o = world
                .get::<SubIndex>(e)
                .map_or([0.0; 2], |s| sub_origin(world, s.0));
            let (x0, y1) = (r.x as f32 + o[0], r.y as f32 + o[1]);
            let (x1, y0) = (x0 + r.w as f32, y1 - r.h as f32);
            !(p[0] + half[0] < x0
                || p[0] - half[0] > x1
                || p[1] + half[1] < y0
                || p[1] - half[1] > y1)
        })
        .collect()
}

/// The use of an attachable holdable (§7.1 step 3, single player): with Aim
/// held and the rules met, the item is dropped, moved to the attach point
/// and attached. Returns whether the use succeeded (then the item's
/// `OnUse` effects and sounds run).
pub(crate) fn use_attachable(world: &mut World, user: Entity, item: Entity) -> bool {
    let aim = world
        .get::<Interactor>(user)
        .is_some_and(|i| i.input.aim.held);
    if !aim {
        return false;
    }
    let Some(p) = attach_position(world, user, item) else {
        return false;
    };
    if let Err(why) = check(world, user, item, p) {
        let said = match why {
            Refusal::OtherTeam => Some((0, 0, None)),
            Refusal::Enough(now, most, what) => Some((now, most, Some(what))),
            Refusal::NoPlace | Refusal::InTheWay(_) => None,
        };
        if let Some((user, (attached, limit, bounds))) = gid(world, user).zip(said) {
            let e = super::super::WeaponEvent::AttachRefused {
                user,
                attached,
                limit,
                bounds,
            };
            super::super::event(world, e);
        }
        return false;
    }
    if actions::asks(world)
        && let Some(iid) = gid(world, item)
    {
        let space = world.get::<Ragdoll>(user).and_then(|rd| rd.sub);
        let at = to_space(world, space, p);
        let asked = NetAction::Attach {
            item: iid,
            position: [at.x, at.y],
        };
        actions::note(world, asked);
        return false;
    }
    put_up(world, user, item, p)
}

/// Takes an item out of the hands of `user` and attaches it at `p` (world px), without asking
/// whether it may be there.
pub(crate) fn put_up(world: &mut World, user: Entity, item: Entity, p: [f32; 2]) -> bool {
    let (Some(iid), uid) = (gid(world, item), gid(world, user)) else {
        return false;
    };
    with_world_inventories(world, |s, f| s.drop_item(f, iid, uid, false, true));
    if world.get::<Blueprint>(item).is_some() {
        let sub = sub_at(world, item, p);
        let rules = super::holdable_def(world, item).map(|d| d.attach);
        let Some(new) = crate::sim::misc_items::furnishing::put_up(world, item, p, sub) else {
            return false;
        };
        note_choices(world, new, rules.as_ref());
        if super::holdable_def(world, new).is_some_and(|d| d.attach.attachable) {
            attach_at(world, new, p);
            note_attached(world, new, uid);
        } else {
            place_at(world, new, p, sub);
        }
        return true;
    }
    attach_at(world, item, p);
    note_attached(world, item, uid);
    let rules = super::holdable_def(world, item).map(|d| d.attach);
    note_choices(world, item, rules.as_ref());
    true
}

/// Clients hear what the player has chosen for an item that hangs now: how far back it is and
/// whether it is mirrored.
fn note_choices(world: &mut World, item: Entity, rules: Option<&AttachDef>) {
    let (true, Some(rules), Some(id)) = (actions::tells(world), rules, gid(world, item)) else {
        return;
    };
    if rules.depth_editing {
        crate::sim::net::properties::note_property(world, id, None, "SpriteDepth");
    }
    if rules.flipping {
        actions::note(world, NetAction::Mirrored { item: id });
    }
}

/// Clients hear who put the item up.
fn note_attached(world: &mut World, item: Entity, by: Option<crate::EntityId>) {
    if actions::tells(world)
        && let (Some(item), Some(by)) = (gid(world, item), by)
    {
        actions::note(world, NetAction::Attached { item, by });
    }
}

/// The submarine whose room is at `p`, else the item's.
fn sub_at(world: &World, item: Entity, p: [f32; 2]) -> usize {
    hull_rect_at(world, p)
        .and_then(|(h, _)| world.get::<SubIndex>(h).map(|s| s.0))
        .or_else(|| world.get::<SubIndex>(item).map(|s| s.0))
        .unwrap_or(0)
}

/// Moves the item's rect to `p` (world px) in submarine `sub`; it has no
/// body there.
fn place_at(world: &mut World, item: Entity, p: [f32; 2], sub: usize) {
    let o = sub_origin(world, sub);
    if let Some(mut r) = world.get_mut::<LocalRect>(item) {
        let (w, h) = (r.0.w, r.0.h);
        r.0.x = (p[0] - o[0] - w as f32 / 2.0).round() as i32;
        r.0.y = (p[1] - o[1] + h as f32 / 2.0).round() as i32;
    }
    world.entity_mut(item).insert(SubIndex(sub));
    if let Some(id) = gid(world, item) {
        crate::sim::item_bodies::remove_body(world, id);
    }
}

/// Moves the item's rect to `p` (world px) in the hull's submarine and
/// attaches it (§8.3): no body, `attached` set, pose cleared.
pub(crate) fn attach_at(world: &mut World, item: Entity, p: [f32; 2]) {
    let sub = sub_at(world, item, p);
    attach_in(world, item, p, sub);
}

/// As [`attach_at`], in this submarine.
pub(crate) fn attach_in(world: &mut World, item: Entity, p: [f32; 2], sub: usize) {
    place_at(world, item, p, sub);
    if let Some(mut ii) = world.get_mut::<ItemInteract>(item) {
        ii.attached = true;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(item) {
        w.hold.pose = None;
        w.hold.rotation = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_example_signal_component() {
        // §14.7: 16 × 16 rect, user at (1000, 500), cursor 300 px right, no
        // wall: (1112, 504).
        let p = position_inside(
            [1000.0, 500.0],
            [1300.0, 500.0],
            [0.0; 2],
            [8.0, 8.0],
            true,
            true,
            false,
            16.0,
            |_, _, _| None,
        );
        assert_eq!(p, [1112.0, 504.0]);
        assert_eq!(grid_offset([8.0, 8.0]), [-8.0, 8.0]);
    }

    #[test]
    fn wall_hit_rounds_towards_the_user() {
        // A wall half way along the padded ray: A = U + m × f, then floor
        // to the grid when m.x > 0.
        let p = position_inside(
            [1000.0, 500.0],
            [1300.0, 500.0],
            [0.0; 2],
            [8.0, 8.0],
            true,
            true,
            false,
            16.0,
            |_, _, k| matches!(k, RayKind::Wall { .. }).then_some(0.5),
        );
        // A = 1057; q = 1049 → floor(65.56) × 16 = 1040; − o → 1048.
        assert_eq!(p[0], 1048.0);
    }

    #[test]
    fn floor_attacher_without_floor_is_unusable() {
        let p = position_inside(
            [1000.0, 500.0],
            [1050.0, 500.0],
            [0.0; 2],
            [8.0, 8.0],
            true,
            true,
            true,
            16.0,
            |_, _, _| None,
        );
        assert_eq!(p, [0.0, 0.0]);
        // With a floor 100 px below: hit point + half the rect height.
        let p = position_inside(
            [1000.0, 500.0],
            [1050.0, 500.0],
            [0.0; 2],
            [8.0, 8.0],
            true,
            true,
            true,
            16.0,
            |from, to, _| (from[1] - to[1] > 100.0).then_some(100.0 / FLOOR_RAY),
        );
        assert_eq!(p, [1048.0, 408.0]);
    }

    #[test]
    fn snapping_rounds_half_to_even() {
        // q/16 = 0.5 → 0, 1.5 → 2.
        assert_eq!(snap([8.0, 0.0], [0.0, 0.0], false, [0.0; 2])[0], 0.0);
        assert_eq!(snap([24.0, 0.0], [0.0, 0.0], false, [0.0; 2])[0], 32.0);
        // Floor attachers keep y.
        assert_eq!(snap([0.0, 13.0], [0.0, 0.0], true, [0.0; 2])[1], 13.0);
    }

    #[test]
    fn side_correction_pushes_out_of_walls() {
        // A wall touching the right side at a quarter of the half width.
        let p = position_inside(
            [1000.0, 500.0],
            [1300.0, 500.0],
            [0.0; 2],
            [8.0, 8.0],
            false,
            true,
            false,
            16.0,
            |from, to, k| (k == RayKind::WallOrPlatform && to[0] > from[0]).then_some(0.25),
        );
        // 1114 − 8 × 0.75 = 1108.
        assert_eq!(p, [1108.0, 500.0]);
    }
}
