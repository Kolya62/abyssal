// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turrets that find their targets and fire by themselves: those of a
//! Thalamus (`crate::sim::thalamus`) and those set to `AutoOperate`, such
//! as the ones of alien ruins.
//!
//! Rules: `docs/specs/turrets.md` §12.

use abyssal_core::collections::HashMap;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::Team;
use abyssal_content::prefabs::weapons::{AutoAim, TurretParams};
use abyssal_core::random::{range_f32, value};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::projectile::{Contacted, classify};
use super::turret::{Charging, params, to_rad, try_launch, with_turret, wrap_angle};
use super::{Weapon, item_world_position, to_space};
use crate::physics::category;
use crate::sim::characters::Character;
use crate::sim::effects::target::character_world_position;
use crate::sim::events::world::submarine_type;
use crate::sim::info::team_of;
use crate::sim::inventory::Placements;
use crate::sim::repair_tool::pick::{PickFilter, closest};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, GameId, Physics, SubIndex, TickCount, Unsynced};

// Matches original behaviour: `turrets.md` §12.
/// Submarines farther than this are no targets (px).
const SUB_RANGE: f32 = 10_000.0;
/// Seconds between line of sight checks.
const SIGHT_INTERVAL: f64 = 0.5;
/// How much a turret that winds up sticks to its target.
const WINDING_UP_PRIORITY: f32 = 10.0;

const DT: f32 = crate::sim::clock::STEP as f32;

/// What turrets know of a species.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SpeciesFacts {
    group: String,
    pub(super) priority: [f32; 2],
    pub(super) human: bool,
}

/// Species facts by lower-case identifier.
#[derive(Resource, Debug, Default)]
pub(crate) struct TurretSpecies(HashMap<String, SpeciesFacts>);

impl TurretSpecies {
    /// The facts of a species.
    pub(super) fn of(&self, species: &str) -> Option<&SpeciesFacts> {
        self.0.get(&species.to_lowercase())
    }

    /// Reads the facts of every species.
    pub(crate) fn new(characters: &CharacterPrefabs) -> Self {
        Self(
            characters
                .species
                .iter()
                .map(|p| {
                    let human = |s: &str| s.eq_ignore_ascii_case("human");
                    let facts = SpeciesFacts {
                        group: p.params.group.clone(),
                        priority: p.params.turret_priority,
                        human: human(&p.identifier) || human(&p.params.group),
                    };
                    (p.identifier.to_lowercase(), facts)
                })
                .collect(),
        )
    }
}

/// What a turret aims at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aim {
    Character(Entity),
    Item(Entity),
    Hull(Entity),
}

/// The auto-operate state of a turret.
#[derive(Component, Debug, Clone, Default)]
pub(crate) struct AutoState {
    wait: f32,
    random: f32,
    target: Option<Aim>,
    /// When the line of sight was checked, and whether what stands in it may
    /// be shot: in the world and in the target's submarine.
    sight: Option<(f64, Option<bool>, Option<bool>)>,
}

/// Who may operate the turret and whom it spares.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AutoRules<'a> {
    /// Fires without power.
    pub ignore_power: bool,
    /// Species or group it leaves alone (empty = the turret's own).
    pub friendly: &'a str,
    /// Fires at any team.
    pub ignore_team: bool,
}

pub(super) fn distance_squared(a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1]];
    d[0] * d[0] + d[1] * d[1]
}

/// The clockwise angle from `from` to `to`.
pub(super) fn angle_to(from: [f32; 2], to: [f32; 2]) -> f32 {
    -(to[1] - from[1]).atan2(to[0] - from[0])
}

/// The angle lies between the limits (§12 "aiming arc").
pub(super) fn in_arc(limits: [f32; 2], mut angle: f32) -> bool {
    use std::f32::consts::{PI, TAU};
    if !angle.is_finite() {
        return false;
    }
    let mid = (limits[0] + limits[1]) / 2.0;
    while mid - angle < -PI {
        angle -= TAU;
    }
    while mid - angle > PI {
        angle += TAU;
    }
    angle >= limits[0] && angle <= limits[1]
}

/// The smallest difference of two angles.
pub(super) fn between(a: f32, b: f32) -> f32 {
    let d = wrap_angle(a - b);
    d.min(std::f32::consts::TAU - d)
}

/// The turret may fire at this character (§12 step 4 filters).
fn may_shoot(
    world: &World,
    own: Option<usize>,
    c: Entity,
    aim: &AutoAim,
    r: &AutoRules<'_>,
) -> bool {
    let Some(species) = world.get::<Character>(c).map(|c| c.species.to_lowercase()) else {
        return false;
    };
    let facts = world
        .get_resource::<TurretSpecies>()
        .and_then(|s| s.0.get(&species));
    let friendly = if r.friendly.is_empty() {
        &aim.friendly_tag
    } else {
        r.friendly
    };
    if !friendly.is_empty()
        && (species.eq_ignore_ascii_case(friendly)
            || facts.is_some_and(|f| f.group.eq_ignore_ascii_case(friendly)))
    {
        return false;
    }
    if !r.ignore_team && friendly_team(world, own, &aim.team, team_of(world, c)) {
        return false;
    }
    if facts.is_some_and(|f| f.human) {
        aim.humans
    } else {
        aim.monsters
    }
}

/// The turret of submarine `own` is on good terms with a team; `setting` =
/// its `FriendlyTeamType`.
fn friendly_team(world: &World, own: Option<usize>, setting: &str, team: Team) -> bool {
    let mine = match setting.to_lowercase().as_str() {
        "team1" => Team::Team1,
        "team2" => Team::Team2,
        "friendlynpc" => Team::FriendlyNpc,
        "noneteam" => Team::None,
        _ => own.map_or(Team::None, |s| crate::sim::ai::conduct::sub_team(world, s)),
    };
    crate::sim::ai::hulls::teams_friendly(mine, team)
}

/// Whether the turret may fire at a submarine (§12 step 8).
fn sub_allowed(
    world: &World,
    own: Option<usize>,
    s: usize,
    aim: &AutoAim,
    r: &AutoRules<'_>,
) -> bool {
    if Some(s) == own || wreckage(world, s) {
        return false;
    }
    let team = crate::sim::ai::conduct::sub_team(world, s);
    let friend = friendly_team(world, own, &aim.team, team);
    let outpost = world
        .get_resource::<crate::sim::info::SubAccess>()
        .and_then(|a| a.0.get(s))
        .is_some_and(|x| x.outpost);
    if outpost {
        // The outposts beside an ordinary level's exits are scenery.
        let scenery = world
            .get_resource::<crate::sim::level::LevelRoute>()
            .is_some_and(|l| l.connection);
        if scenery || team == Team::None || friend {
            return false;
        }
    }
    r.ignore_team || !friend
}

/// Level structures nobody fires at.
fn wreckage(world: &World, sub: usize) -> bool {
    submarine_type(world, sub).is_some_and(|t| {
        ["wreck", "beaconstation", "ruin"]
            .iter()
            .any(|x| t.eq_ignore_ascii_case(x))
    })
}

/// Submarines nobody fires at: level structures and outposts.
pub(super) fn spared(world: &World, sub: usize) -> bool {
    submarine_type(world, sub).is_some_and(|t| {
        ["wreck", "beaconstation", "ruin", "outpost", "outpostmodule"]
            .iter()
            .any(|x| t.eq_ignore_ascii_case(x))
    })
}

/// §12 step 4: the target of this tick.
fn find_target(
    world: &World,
    e: Entity,
    at: [f32; 2],
    p: &TurretParams,
    limits: [f32; 2],
    current: Option<Aim>,
    rules: &AutoRules<'_>,
) -> Option<Aim> {
    let order = world.resource::<EntityOrder>();
    let own = world.get::<SubIndex>(e).map(|s| s.0);
    let reach = p.ai_range * p.ai_range;
    let mut best = reach;
    let mut target = None;
    let slow = world
        .get::<GameId>(e)
        .and_then(|g| world.get_resource::<Placements>()?.0.get(&g.0))
        .is_some_and(|x| x.tags.iter().any(|t| t.eq_ignore_ascii_case("slowturret")));
    let winding = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref())
        .is_some_and(|t| t.charging == Charging::WindingUp);
    let loyalty = if winding {
        WINDING_UP_PRIORITY
    } else {
        p.auto.current_priority
    };
    if p.auto.characters {
        for &c in &order.characters {
            let Some(ch) = world.get::<Character>(c) else {
                continue;
            };
            if !ch.enabled || ch.removed || !ch.alive {
                continue;
            }
            let priority = world
                .get_resource::<TurretSpecies>()
                .and_then(|s| s.0.get(&ch.species.to_lowercase()))
                .map_or([1.0; 2], |f| f.priority);
            let mut priority = if priority[0] <= 0.0 {
                0.0
            } else {
                priority[usize::from(slow)]
            };
            if priority <= 0.0 || !may_shoot(world, own, c, &p.auto, rules) {
                continue;
            }
            let Some(q) = character_world_position(world, c) else {
                continue;
            };
            let d = distance_squared(at, q);
            if d > best || !in_arc(limits, angle_to(at, q)) {
                continue;
            }
            target = Some(Aim::Character(c));
            if target == current {
                priority *= loyalty;
            }
            best = d / priority;
        }
    }
    if p.auto.items
        && let Some(kinds) = world
            .get_resource::<super::gunner::ItemTargets>()
            .filter(|k| k.any())
    {
        for &i in &order.items {
            let Some(kind) = kinds.of(world, i) else {
                continue;
            };
            let mut priority = kind.priority[usize::from(slow)];
            if priority <= 0.0 || !super::gunner::valid(world, super::gunner::Target::Item(i)) {
                continue;
            }
            let q = item_world_position(world, i);
            let d = distance_squared(at, q);
            if d > best || d > reach || d >= kind.range * kind.range {
                continue;
            }
            if !in_arc(limits, angle_to(at, q)) {
                continue;
            }
            target = Some(Aim::Item(i));
            if target == current {
                priority *= loyalty;
            }
            best = d / priority;
        }
    }
    let inside = match target {
        Some(Aim::Character(c)) => world
            .get::<crate::sim::characters::Ragdoll>(c)
            .is_some_and(|r| r.sub.is_some()),
        // Only items outside are targets.
        Some(Aim::Item(_)) => false,
        _ => true,
    };
    if p.auto.submarines && (target.is_none() || inside) {
        let physics = world.get_resource::<Physics>()?;
        let mut nearest = SUB_RANGE * SUB_RANGE;
        let mut sub = None;
        for s in 0..physics.0.submarine_count() {
            if Some(s) == own {
                continue;
            }
            if !rules.ignore_team
                && own.is_some_and(|o| {
                    let team = |s| crate::sim::ai::conduct::sub_team(world, s);
                    crate::sim::ai::hulls::teams_friendly(team(o), team(s))
                })
            {
                continue;
            }
            let Some(q) = physics.0.submarine_world_position(s) else {
                continue;
            };
            let d = distance_squared(at, q);
            if d <= nearest {
                nearest = d;
                sub = Some(s);
            }
        }
        if let Some(s) = sub {
            let o = super::sub_origin(world, s);
            let mut best = reach;
            for &h in &order.hulls {
                let Some(hull) = world.get::<HullState>(h).filter(|x| x.sub == s) else {
                    continue;
                };
                let c = hull.rect.center();
                let d = distance_squared(at, [o[0] + c[0], o[1] + c[1]]);
                if d <= best {
                    best = d;
                    target = Some(Aim::Hull(h));
                }
            }
        }
    }
    target
}

/// Where a target is, and its submarine.
fn place(world: &World, t: Aim) -> Option<([f32; 2], Option<usize>)> {
    match t {
        Aim::Character(c) => Some((
            character_world_position(world, c)?,
            world.get::<crate::sim::characters::Ragdoll>(c)?.sub,
        )),
        Aim::Item(i) => Some((item_world_position(world, i), None)),
        Aim::Hull(h) => {
            let hull = world.get::<HullState>(h)?;
            let o = super::sub_origin(world, hull.sub);
            let c = hull.rect.center();
            Some(([o[0] + c[0], o[1] + c[1]], Some(hull.sub)))
        }
    }
}

/// The first thing in the line of fire of turret `e` in one space: walls,
/// characters, items, level and projectiles, but nothing of the turret's own
/// (§12 step 8).
pub(super) fn first_in_line(
    world: &World,
    e: Entity,
    space: Option<usize>,
    from: [f32; 2],
    to: [f32; 2],
) -> Option<Contacted> {
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let custom = |solver: &abyssal_physics::World, fx: abyssal_physics::FixtureHandle| {
        let Some(f) = solver.fixture(fx) else {
            return false;
        };
        if f.filter().mask == 0 {
            return false;
        }
        // Hulls' fixtures on the submarine body.
        if let Ok(id) = u16::try_from(f.user_data)
            && let Some(x) = super::entity_of(world, crate::EntityId(id))
            && world.get::<HullState>(x).is_some()
        {
            return false;
        }
        if let (_, Contacted::Item(i)) = classify(world, solver, fx) {
            let mine = world
                .get::<Weapon>(e)
                .and_then(|w| w.turret.as_ref())
                .is_some_and(|t| t.active_projectiles.contains(&i));
            let turret = world.get::<Weapon>(i).is_some_and(|w| w.turret.is_some());
            return i != e && !turret && !mine;
        }
        true
    };
    let filter = PickFilter {
        mask: Some(
            category::WALL
                | category::CHARACTER
                | category::ITEM
                | category::LEVEL
                | category::PROJECTILE,
        ),
        ignore_sensors: true,
        ignored: &[],
        custom: &custom,
        allow_inside: true,
    };
    let (a, b): (Vec2, Vec2) = (to_space(world, space, from), to_space(world, space, to));
    let (hit, _) = closest(solver, a, b, &filter);
    Some(classify(world, solver, hit?.fixture).1)
}

/// The submarine a hit item or wall belongs to.
pub(super) fn part_of(world: &World, x: Entity) -> Option<usize> {
    world.get::<SubIndex>(x).map(|s| s.0)
}

/// A wall no shot damages.
pub(super) fn unbreakable(world: &World, wall: Entity) -> bool {
    world
        .get::<crate::sim::WallState>(wall)
        .is_some_and(|w| w.indestructible)
}

/// §12 step 8, the ray: `None` = nothing in the way, else whether what it
/// hits may be shot.
fn sight(
    world: &World,
    e: Entity,
    space: Option<usize>,
    from: [f32; 2],
    to: [f32; 2],
    aim: &AutoAim,
    rules: &AutoRules<'_>,
) -> Option<bool> {
    let own_sub = part_of(world, e);
    let sub_ok = |s: Option<usize>| s.is_none_or(|s| sub_allowed(world, own_sub, s, aim, rules));
    Some(match first_in_line(world, e, space, from, to)? {
        Contacted::Limb(c, _) | Contacted::Collider(c) => may_shoot(world, own_sub, c, aim, rules),
        Contacted::Structure(x) => !unbreakable(world, x) && sub_ok(part_of(world, x)),
        Contacted::Item(x) => sub_ok(part_of(world, x)),
        Contacted::Submarine(s) => aim.submarines && sub_ok(Some(s)),
        // Level walls and anything else.
        _ => false,
    })
}

/// The segment meets a rectangle (world px; y = top).
fn crosses(from: [f32; 2], to: [f32; 2], r: [f32; 4]) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (a, d, lo, hi) in [
        (from[0], to[0] - from[0], r[0], r[0] + r[2]),
        (from[1], to[1] - from[1], r[1] - r[3], r[1]),
    ] {
        if d.abs() < f32::EPSILON {
            if a < lo || a > hi {
                return false;
            }
            continue;
        }
        let (x, y) = ((lo - a) / d, (hi - a) / d);
        t0 = t0.max(x.min(y));
        t1 = t1.min(x.max(y));
    }
    t0 <= t1
}

/// One tick of a turret that operates itself (§12).
pub(crate) fn operate(world: &mut World, e: Entity, rules: &AutoRules<'_>) {
    let Some(p) = params(world, e) else { return };
    let Some((limits, rotation, winding)) = with_turret(world, e, |t| {
        t.user = None;
        (t.limits, t.rotation, t.charging == Charging::WindingUp)
    }) else {
        return;
    };
    let mut st = world.get::<AutoState>(e).cloned().unwrap_or_default();
    if st.wait > 0.0 {
        st.wait -= DT;
        world.entity_mut(e).insert(st);
        return;
    }
    let at = item_world_position(world, e);
    let target = find_target(world, e, at, &p, limits, st.target, rules);
    let mut turn = None;
    if target.is_none() && p.auto.random_movement {
        let rng = &mut world.resource_mut::<Unsynced>().0;
        st.wait = if value(rng) < 0.98 {
            0.0
        } else {
            range_f32(rng, 1.0, 2.0)
        };
        turn = Some(range_f32(rng, limits[0], limits[1]));
    } else if p.auto.aim_delay && p.auto.random_amount > 0.0 {
        if st.random < 0.0 {
            let rng = &mut world.resource_mut::<Unsynced>().0;
            st.random = range_f32(rng, p.auto.random_time[0], p.auto.random_time[1]);
            st.wait = range_f32(rng, 0.25, 1.0);
            let off = to_rad(p.auto.random_amount);
            let by = range_f32(rng, -off, off);
            let now = world
                .get::<Weapon>(e)
                .and_then(|w| w.turret.as_ref())
                .map_or(0.0, |t| t.target);
            turn = Some(wrap_angle(now + by));
        } else {
            st.random -= DT;
        }
    }
    if let Some(a) = turn {
        with_turret(world, e, |t| t.target = a);
        world.entity_mut(e).insert(st);
        return;
    }
    if target.is_some() {
        st.target = target;
    }
    let shoot = target.is_some_and(|t| {
        aim_and_check(
            world,
            e,
            &mut st,
            t,
            at,
            &p,
            rules,
            Facing {
                limits,
                rotation,
                winding,
            },
        )
    });
    world.entity_mut(e).insert(st);
    if shoot {
        try_launch(world, e, None, rules.ignore_power);
    }
}

/// How the barrel stands.
#[derive(Debug, Clone, Copy)]
struct Facing {
    limits: [f32; 2],
    rotation: f32,
    winding: bool,
}

/// §12 steps 7–8: turns to the target; true when the turret may fire.
#[allow(clippy::too_many_arguments)]
fn aim_and_check(
    world: &mut World,
    e: Entity,
    st: &mut AutoState,
    target: Aim,
    at: [f32; 2],
    p: &TurretParams,
    rules: &AutoRules<'_>,
    facing: Facing,
) -> bool {
    let Some((to, sub)) = place(world, target) else {
        return false;
    };
    let angle = angle_to(at, to);
    with_turret(world, e, |t| t.target = wrap_angle(angle));
    match target {
        Aim::Hull(h) => {
            let Some((r, s)) = world.get::<HullState>(h).map(|h| (h.rect, h.sub)) else {
                return false;
            };
            let o = super::sub_origin(world, s);
            let rect = [o[0] + r.x as f32, o[1] + r.y as f32, r.w as f32, r.h as f32];
            let (sin, cos) = facing.rotation.sin_cos();
            let end = [at[0] + cos * p.ai_range, at[1] - sin * p.ai_range];
            if !crosses(at, end, rect) {
                return false;
            }
        }
        Aim::Character(_) | Aim::Item(_) => {
            let mut off = to_rad(p.max_angle_offset);
            if p.max_charge_time > 0.0 && facing.winding && p.firing_rotation_speed_modifier > 0.0 {
                off *= 2.0;
            }
            if !in_arc(facing.limits, angle) || between(angle, facing.rotation) > off {
                return false;
            }
        }
    }
    let now = world.resource::<TickCount>().0 as f64 * crate::sim::clock::STEP;
    if st.sight.is_none_or(|(t, _, _)| t < now - SIGHT_INTERVAL) {
        let outside = sight(world, e, None, at, to, &p.auto, rules);
        let inside = sub.and_then(|s| sight(world, e, Some(s), at, to, &p.auto, rules));
        st.sight = Some((now, outside, inside));
    }
    let (_, outside, inside) = st.sight.unwrap_or_default();
    if sub.is_some() {
        outside.unwrap_or(true) && inside.unwrap_or(false)
    } else {
        outside.unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI, TAU};

    #[test]
    fn arcs_and_angles() {
        // Limits 180–360° clockwise: the upper half (y up).
        let up = [PI, TAU];
        assert!(in_arc(up, angle_to([0.0; 2], [0.0, 10.0])));
        assert!(!in_arc(up, angle_to([0.0; 2], [0.0, -10.0])));
        assert!(in_arc([1.5 * PI, 1.5 * PI + 0.01], -FRAC_PI_2));
        assert!((between(0.1, TAU - 0.1) - 0.2).abs() < 1e-5);
        assert!(!in_arc(up, f32::NAN));
    }

    #[test]
    fn firing_lines_and_rooms() {
        let r = [100.0, 50.0, 100.0, 100.0];
        assert!(crosses([0.0; 2], [300.0, 0.0], r));
        assert!(!crosses([0.0; 2], [90.0, 0.0], r), "too short");
        assert!(!crosses([0.0; 2], [300.0, 200.0], r));
        assert!(crosses([0.0; 2], [300.0, 60.0], r));
        assert!(!crosses([0.0, 60.0], [300.0, 60.0], r));
        assert!(crosses([150.0, 0.0], [150.0, 0.0], r), "inside");
    }
}
