// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a bot at a periscope learns from and about its turret: whether it
//! can fire, what it is loaded with, what to aim at, and whether a shot
//! would hit something it may shoot.
//!
//! Rules: `docs/specs/ai-objectives.md` §5.5. The objective that uses this
//! (loading, charging, speaking, pressing the trigger) is
//! `crate::sim::ai::objectives::gunnery`.

use abyssal_content::jobs::Team;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::weapons::TurretParams;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::auto_turret::{
    TurretSpecies, angle_to, between, distance_squared, first_in_line, in_arc, part_of, spared,
    unbreakable,
};
use super::projectile::Contacted;
use super::turret::{Charging, containers, device, firing_pose, has_power, links, params, to_rad};
use super::{MAX_VELOCITY, Weapon, gid, item_world_position, sub_origin};
use crate::sim::ai::{conduct, hulls, items};
use crate::sim::characters::ragdoll::velocity;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::target::character_world_position;
use crate::sim::info::{SubAccess, team_of};
use crate::sim::inventory::Inventories;
use crate::sim::level::{LevelRoute, LevelState};
use crate::sim::power::{PowerNet, Role};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition, ItemRef, Physics, TickCount};

// Matches original behaviour: `ai-objectives.md` §5.5.
/// Seconds between searches without and with a target.
const SEARCH: [f32; 2] = [1.0, 0.2];
/// Targets farther than this are forgotten (px).
const FORGET: f32 = 10_000.0;
/// Seconds a look out of another submarine stays valid.
const LOOK: f64 = 0.5;
/// How much a turret that winds up sticks to its target.
const WINDING_UP: f32 = 10.0;
/// The most a gunner aims ahead (m).
const AHEAD: f32 = 10.0;
/// The slowest projectile it aims ahead for (m/s).
const SLOWEST: f32 = 20.0;
/// Ice spires farther than this count only when the submarine heads for
/// them (px), and heading for them makes them this much closer.
const SPIRE_NEAR: f32 = 1000.0;
/// Side of the level's cell grid (px).
const CELL_GRID: f32 = 2000.0;
/// The least cosine of "heading for".
const SPIRE_HEADING: f32 = 0.5;

const DT: f32 = crate::sim::clock::STEP as f32;

/// An item kind turrets aim at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ItemTarget {
    pub(super) priority: [f32; 2],
    pub(super) range: f32,
}

/// The item kinds turrets aim at, by prefab index.
#[derive(Resource, Debug, Default)]
pub(crate) struct ItemTargets(Vec<Option<ItemTarget>>);

impl ItemTargets {
    /// Reads the turret target attributes of every item prefab.
    pub(crate) fn new(prefabs: &MapPrefabs) -> Self {
        let read = |p: &abyssal_content::prefabs::ItemPrefab| {
            let attr = |n: &str| {
                p.attributes
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(n))
                    .map(|(_, v)| v.trim())
            };
            let num = |n: &str, or: f32| attr(n).and_then(|v| v.parse().ok()).unwrap_or(or);
            attr("isaiturrettarget")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                .then(|| ItemTarget {
                    priority: [
                        num("aiturretpriority", 1.0),
                        num("aislowturretpriority", 1.0),
                    ],
                    range: num("aiturrettargetingmaxdistance", f32::INFINITY),
                })
        };
        Self(prefabs.items.iter().map(|p| read(p)).collect())
    }

    /// Some item kind is a target.
    pub(super) fn any(&self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    pub(super) fn of(&self, world: &World, item: Entity) -> Option<ItemTarget> {
        self.0.get(world.get::<ItemRef>(item)?.prefab).copied()?
    }
}

/// What a gunner aims at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// A character.
    Character(Entity),
    /// An item (a nest, an egg).
    Item(Entity),
}

/// What the turret's gunners remember, whoever they are.
#[derive(Component, Debug, Clone)]
pub(crate) struct Gunner {
    target: Option<Target>,
    search: f32,
    /// Speed of the loaded projectile (px/s); infinite when unknown.
    speed: f32,
    ammo: Option<usize>,
    look: Option<(Entity, bool, f64)>,
}

impl Default for Gunner {
    fn default() -> Self {
        Self {
            target: None,
            search: 0.0,
            speed: f32::INFINITY,
            ammo: None,
            look: None,
        }
    }
}

/// A battery that feeds a turret.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Feed {
    /// The battery's item.
    pub item: Entity,
    /// Its charge.
    pub charge: f32,
    /// Its recharge speed ÷ the fastest.
    pub recharge: f32,
}

/// The turret can fire right now (power and shots under way), and whether
/// its gunner goes on aiming when it cannot.
pub(crate) fn readiness(world: &mut World, turret: Entity) -> Option<(bool, bool)> {
    let p = params(world, turret)?;
    let shots = world
        .get::<Weapon>(turret)?
        .turret
        .as_ref()?
        .active_projectiles
        .clone();
    let most = |n: i32| n >= 0 && shots.len() as i32 >= n;
    let ready =
        !most(p.max_active_projectiles) && !most(p.auto.max_active) && has_power(world, turret, &p);
    let keep = p.auto.keep_aiming
        && shots.iter().any(|&s| {
            world
                .get::<Weapon>(s)
                .and_then(|w| w.projectile.as_ref())
                .is_some_and(|s| s.active && s.deactivation.is_some_and(|t| t > 0.0))
        });
    Some((ready, keep))
}

/// The batteries wired directly to the turret whose output is on, broken
/// ones included.
pub(crate) fn feeds(world: &mut World, turret: Entity) -> Vec<Feed> {
    let Some(d) = params(world, turret).and_then(|p| device(world, turret, p.component)) else {
        return Vec::new();
    };
    let mut net = world.resource_mut::<PowerNet>();
    net.wired_batteries(d)
        .into_iter()
        .filter_map(|b| {
            let dev = &net.devices()[b];
            let Role::Battery(bt) = &dev.role else {
                return None;
            };
            (!bt.output_disabled).then(|| Feed {
                item: net.items()[dev.item].entity,
                charge: bt.charge(),
                recharge: bt.recharge_speed() / bt.max_recharge_speed().max(1.0),
            })
        })
        .collect()
}

/// The containers a gunner loads: the turret itself when it is an
/// ammunition source, then its linked loaders.
pub(crate) fn loaders(world: &World, turret: Entity) -> Vec<Entity> {
    let own = items::has_tag(world, turret, "turretammosource").then_some(turret);
    own.into_iter()
        .chain(links(world, turret))
        .filter(|&l| containers(world, l))
        .collect()
}

/// The loaders linked to a turret, without the turret itself.
pub(crate) fn linked_loaders(world: &World, turret: Entity) -> Vec<Entity> {
    let all = links(world, turret).into_iter();
    all.filter(|&l| containers(world, l)).collect()
}

/// Counts the usable ammunition in the turret's loaders and learns the
/// projectile's speed from it.
pub(crate) fn ammunition(world: &mut World, turret: Entity) -> usize {
    let Some(p) = params(world, turret) else {
        return 0;
    };
    let mut st = world.get::<Gunner>(turret).cloned().unwrap_or_default();
    let mut count = 0;
    for l in loaders(world, turret) {
        let usable: Vec<Entity> = items::contained(world, l)
            .into_iter()
            .filter(|&i| world.get::<ItemCondition>(i).is_some_and(|c| c.value > 0.0))
            .collect();
        let first = usable.first().copied();
        let kind = first.and_then(|i| world.get::<ItemRef>(i).map(|r| r.prefab));
        if kind != st.ammo {
            st.speed = f32::INFINITY;
        }
        st.ammo = kind;
        if let Some(v) = first.and_then(|i| projectile_speed(world, i, &p)) {
            st.speed = v;
        }
        count += usable.len();
    }
    world.entity_mut(turret).insert(st);
    count
}

/// How fast the projectile `ammo` is or holds flies (`turrets.md` §12.3).
fn projectile_speed(world: &World, ammo: Entity, p: &TurretParams) -> Option<f32> {
    let of = |i: Entity| {
        let def = world.get::<Weapon>(i)?.defs.defs.projectile.as_ref()?;
        let mass = body_mass(world, i)?;
        Some((def.hitscan, def.launch_impulse, mass))
    };
    let (hitscan, impulse, mass) =
        of(ammo).or_else(|| items::contained(world, ammo).first().and_then(|&i| of(i)))?;
    (!hitscan && mass > 0.0)
        .then(|| ((impulse + p.launch_impulse) / mass).clamp(SLOWEST, MAX_VELOCITY) * 100.0)
}

/// The mass an item's body has once it flies.
fn body_mass(world: &World, item: Entity) -> Option<f32> {
    let facts = world
        .get_resource::<super::WeaponLibrary>()?
        .facts
        .get(world.get::<ItemRef>(item)?.prefab)?;
    let spec = facts.body.as_ref()?;
    let k = super::item_scale(world, item) * crate::physics::DISPLAY_TO_SIM;
    let (w, h, r) = (spec.width * k, spec.height * k, spec.radius * k);
    let round = std::f32::consts::PI * r * r;
    // A box, else a circle with a length.
    let area = if r > 0.0 {
        round + 2.0 * r * w.max(h)
    } else {
        w * h
    };
    Some(area * crate::physics::item_density(spec, gid(world, item)?))
}

/// Where a gunner aims this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Aim {
    /// The point (world px).
    pub at: [f32; 2],
    /// The enemy character this tick's search chose.
    pub enemy: Option<Entity>,
    /// It had a target before this tick.
    pub had_target: bool,
    /// The target is an ice spire.
    pub spire: bool,
    /// The target is nearer than bots may aim.
    pub too_close: bool,
    /// The barrel points at it.
    pub on_target: bool,
    /// A shot now would hit something it may shoot.
    pub clear: bool,
}

/// The gunner's own facts.
struct Post<'a> {
    me: Entity,
    turret: Entity,
    p: &'a TurretParams,
    at: [f32; 2],
    limits: [f32; 2],
    rotation: f32,
    winding: bool,
    sub: Option<usize>,
    range: f32,
}

impl Post<'_> {
    fn in_arc(&self, to: [f32; 2]) -> bool {
        in_arc(self.limits, angle_to(self.at, to))
    }

    /// How much more the current target counts.
    fn loyalty(&self) -> f32 {
        if self.winding {
            WINDING_UP
        } else {
            self.p.auto.current_priority
        }
    }
}

fn priority_of(world: &World, c: Entity) -> [f32; 2] {
    // An effect can turn the fast turrets' interest off and on (bosses).
    let mut priority = species_priority(world, c);
    let written = world
        .get_resource::<crate::sim::effects::PropBags>()
        .and_then(|b| {
            let key = (
                crate::sim::effects::Target::Character(c),
                "aiturretpriority".to_owned(),
            );
            b.0.get(&key)?.as_f32()
        });
    if let Some(p) = written {
        priority[0] = p;
    }
    priority
}

fn species_priority(world: &World, c: Entity) -> [f32; 2] {
    world
        .get::<Character>(c)
        .and_then(|ch| {
            world
                .get_resource::<TurretSpecies>()?
                .of(&ch.species)
                .map(|f| f.priority)
        })
        .unwrap_or([1.0; 2])
}

fn is_human(world: &World, c: Entity) -> bool {
    world
        .get::<Character>(c)
        .is_some_and(|c| c.species.eq_ignore_ascii_case("human"))
}

/// The target still exists and may be aimed at.
pub(super) fn valid(world: &World, t: Target) -> bool {
    match t {
        Target::Character(c) => {
            world
                .get::<Character>(c)
                .is_some_and(|ch| ch.enabled && !ch.removed && ch.alive)
                && priority_of(world, c)[0] > 0.0
        }
        Target::Item(i) => {
            world.get::<ItemCondition>(i).is_some_and(|c| c.value > 0.0)
                && world
                    .get_resource::<ItemTargets>()
                    .and_then(|t| t.of(world, i))
                    .is_some_and(|t| t.priority[0] > 0.0)
                && !world
                    .get::<crate::sim::interaction::ItemInteract>(i)
                    .is_some_and(|x| x.hidden)
                && part_of(world, i).is_none()
                && !items::in_container(world, i)
                && items::root_of(world, i) == i
        }
    }
}

fn place(world: &World, t: Target) -> Option<[f32; 2]> {
    match t {
        Target::Character(c) => character_world_position(world, c),
        Target::Item(i) => Some(item_world_position(world, i)),
    }
}

/// The gunner's side is on good terms with a team.
fn friendly_team(world: &World, me: Entity, team: Team) -> bool {
    if conduct::team_hostile(world, me, team)
        || (team == Team::Team1 && crate::sim::npcs::aggressive_due_to_faction(world, me))
    {
        return false;
    }
    hulls::teams_friendly(team_of(world, me), team)
}

/// Whether a gunner shoots at submarine `sub`, with or without an enemy in
/// it.
fn may_hit(world: &World, me: Entity, sub: usize, enemy: Option<Entity>) -> bool {
    let info = world.get_resource::<SubAccess>().and_then(|a| a.0.get(sub));
    if info.is_some_and(|s| s.outpost) && !attacks_outpost(world, me, sub) {
        return false;
    }
    // A friendly submarine is fair game only while an enemy commands it.
    !friendly_team(world, me, conduct::sub_team(world, sub))
        || enemy.is_some_and(|e| {
            conduct::sub_of(world, e) == Some(sub)
                && crate::sim::ship_command::commanded_by(world, e) == Some(sub)
        })
}

fn attacks_outpost(world: &World, me: Entity, sub: usize) -> bool {
    // The outposts beside an ordinary level's exits are scenery.
    if world
        .get_resource::<LevelRoute>()
        .is_some_and(|r| r.connection)
    {
        return false;
    }
    let team = conduct::sub_team(world, sub);
    team != Team::None && !friendly_team(world, me, team)
}

/// §5.5 step 5, characters: the best one's target and the "distance" later
/// candidates have to beat.
fn search(world: &World, post: &Post<'_>, st: &mut Gunner) -> (Option<Entity>, f32) {
    let order = world.resource::<EntityOrder>();
    let slow = usize::from(items::has_tag(world, post.turret, "slowturret"));
    let mut best = FORGET * FORGET;
    let mut enemy = None;
    let reach = post.range * post.range;
    let own_sub = conduct::sub_of(world, post.me);
    for &c in &order.characters {
        if c == post.me || !valid(world, Target::Character(c)) {
            continue;
        }
        let mut priority = priority_of(world, c)[slow];
        if priority <= 0.0 {
            continue;
        }
        let Some(ch) = world.get::<Character>(c) else {
            continue;
        };
        if ch.incapacitated {
            priority *= 0.5;
        }
        let sub = world.get::<Ragdoll>(c).and_then(|r| r.sub);
        if own_sub.is_some()
            && (sub == own_sub || sub.is_some_and(|s| !may_hit(world, post.me, s, Some(c))))
        {
            continue;
        }
        if (!is_human(world, c) && ch.hull.is_some())
            || hulls::friendly(world, post.me, c)
            || crate::sim::ai::objectives::combat::handcuffed(world, c)
        {
            continue;
        }
        let Some(q) = character_world_position(world, c) else {
            continue;
        };
        let d = distance_squared(q, post.at);
        if d > best || (d < reach && !post.in_arc(q)) {
            continue;
        }
        if st.target == Some(Target::Character(c)) {
            priority *= post.loyalty();
        }
        enemy = Some(c);
        // The square is weighed, later ones are compared unweighed (quirk).
        best = d / priority;
        st.target = Some(Target::Character(c));
    }
    if let Some(kinds) = world
        .get_resource::<ItemTargets>()
        .filter(|k| k.0.iter().any(Option::is_some))
    {
        for &i in &order.items {
            let Some(kind) = kinds.of(world, i) else {
                continue;
            };
            let mut priority = kind.priority[slow];
            if priority <= 0.0 || !valid(world, Target::Item(i)) {
                continue;
            }
            let q = item_world_position(world, i);
            let d = distance_squared(post.at, q);
            if d > best || d > reach || d >= kind.range * kind.range || !post.in_arc(q) {
                continue;
            }
            if st.target == Some(Target::Item(i)) {
                priority *= post.loyalty();
            }
            best = d / priority;
            enemy = None;
            st.target = Some(Target::Item(i));
        }
    }
    (enemy, best)
}

/// The point on an enemy to aim at: its closest limb, ahead of it when the
/// shot takes time. `None` when it is out of range. Also its velocity (m/s).
fn point_on(
    world: &World,
    post: &Post<'_>,
    st: &Gunner,
    c: Entity,
    mut best: f32,
) -> Option<([f32; 2], [f32; 2])> {
    let rd = world.get::<Ragdoll>(c)?;
    let solver = world.get_resource::<Physics>()?.0.solver();
    let mut at = character_world_position(world, c)?;
    let main = rd.main_limb();
    for (k, l) in rd.limbs.iter().enumerate() {
        if l.severed || l.hidden {
            continue;
        }
        let Some(b) = solver.body(l.body) else {
            continue;
        };
        let q = super::to_world(world, rd.sub, b.position());
        if !post.in_arc(q) {
            continue;
        }
        let d = distance_squared(q, post.at);
        if d < best {
            best = if Some(k) == main { d * 0.5 } else { d };
            at = q;
        }
    }
    let mut v = [0.0; 2];
    if st.speed.is_finite() {
        let time = best.sqrt() / st.speed;
        let w = rd.collider().map(|c| velocity(solver, c.body))?;
        v = [w.x, w.y];
        let ahead = [v[0] * time, v[1] * time];
        let long = ahead[0].hypot(ahead[1]);
        let k = if long > AHEAD { AHEAD / long } else { 1.0 };
        // The better the gunner, the farther ahead it aims.
        let skill = super::degree_of_success(world, post.turret, post.p.component, Some(post.me));
        at = [
            at[0] + ahead[0] * k * 100.0 * skill,
            at[1] + ahead[1] * k * 100.0 * skill,
        ];
    }
    (best <= post.range * post.range).then_some((at, v))
}

/// §5.5 step 5, last part: the ice spire that is closest or in the way.
fn spire(world: &World, post: &Post<'_>) -> Option<[f32; 2]> {
    let level = world.get_resource::<LevelState>()?;
    let sub = post.sub?;
    let physics = world.get_resource::<Physics>()?;
    let v = physics.0.submarine_body(sub).map_or([0.0; 2], |b| {
        let v = velocity(physics.0.solver(), b);
        [v.x, v.y]
    });
    let speed = v[0].hypot(v[1]);
    let centre = sub_origin(world, sub);
    let (sin, cos) = post.rotation.sin_cos();
    let line = [post.at[0] + cos * post.range, post.at[1] - sin * post.range];
    let cells = level
        .runtime
        .as_ref()?
        .cells_near(post.at, (post.range / CELL_GRID).ceil() as i32);
    let edges = cells
        .cells
        .iter()
        .filter(|c| c.damaging)
        .flat_map(|c| &cells.edges[c.edges.clone()]);
    let mut best = post.range;
    let mut found = None;
    for &[a, b] in edges {
        let mut q = closest_on(a, b, post.at);
        if !post.in_arc(q) {
            match crossing(a, b, post.at, line).filter(|&q| post.in_arc(q)) {
                Some(x) => q = x,
                None => continue,
            }
        }
        let mut d = (q[0] - post.at[0]).hypot(q[1] - post.at[1]);
        // One pixel into the ice, so that the ray meets it.
        let k = 1.0 / d.max(1.0);
        q = [
            q[0] + (q[0] - post.at[0]) * k,
            q[1] + (q[1] - post.at[1]) * k,
        ];
        if d > post.p.ai_range + SPIRE_NEAR {
            continue;
        }
        let to = [q[0] - centre[0], q[1] - centre[1]];
        let heading = if speed > 1e-4 {
            (v[0] * to[0] + v[1] * to[1]) / (speed * to[0].hypot(to[1]).max(f32::EPSILON))
        } else {
            0.0
        };
        if heading < SPIRE_HEADING && d > SPIRE_NEAR {
            continue;
        }
        d -= SPIRE_NEAR * ((heading - SPIRE_HEADING) / (1.0 - SPIRE_HEADING)).clamp(0.0, 1.0);
        if d <= best {
            best = d;
            found = Some(q);
        }
    }
    found
}

/// The closest point of a segment.
fn closest_on(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> [f32; 2] {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l = d[0] * d[0] + d[1] * d[1];
    if l <= 0.0 {
        return a;
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l).clamp(0.0, 1.0);
    [a[0] + d[0] * t, a[1] + d[1] * t]
}

/// Where two segments cross.
fn crossing(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<[f32; 2]> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < f32::EPSILON {
        return None;
    }
    let ac = [c[0] - a[0], c[1] - a[1]];
    let t = (ac[0] * s[1] - ac[1] * s[0]) / den;
    let u = (ac[0] * r[1] - ac[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
        .then(|| [a[0] + r[0] * t, a[1] + r[1] * t])
}

/// §5.5 step 8: what a shot would hit is fair game. `empty` = what hitting
/// nothing means.
fn fair(
    world: &World,
    post: &Post<'_>,
    hit: Option<Contacted>,
    empty: bool,
    enemy: Option<Entity>,
) -> bool {
    let own = part_of(world, post.turret);
    let sub_ok = |s: Option<usize>| {
        s.is_none_or(|s| {
            let scenery = spared(world, s)
                && !world
                    .get_resource::<SubAccess>()
                    .and_then(|a| a.0.get(s))
                    .is_some_and(|i| i.outpost);
            Some(s) != own && !scenery && may_hit(world, post.me, s, enemy)
        })
    };
    match hit {
        None => empty,
        Some(Contacted::Limb(c, _) | Contacted::Collider(c)) => !hulls::friendly(world, post.me, c),
        Some(Contacted::Structure(x)) => !unbreakable(world, x) && sub_ok(part_of(world, x)),
        Some(Contacted::Item(x)) => sub_ok(part_of(world, x)),
        Some(Contacted::Submarine(s)) => sub_ok(Some(s)),
        Some(Contacted::Level(Some(w))) => world
            .get_resource::<LevelState>()
            .and_then(|l| l.runtime.as_ref())
            .is_some_and(|r| r.damage_on_touch(w) > 0.0),
        Some(Contacted::Level(None) | Contacted::LevelObject(_) | Contacted::Other) => false,
    }
}

/// The gunner `me` at `turret` looks for a target and points at it; `None`
/// when there is nothing to shoot at.
pub(crate) fn aim(world: &mut World, turret: Entity, me: Entity) -> Option<Aim> {
    let p = params(world, turret)?;
    let (limits, rotation, winding, sight) =
        world.get::<Weapon>(turret)?.turret.as_ref().map(|t| {
            let winding = t.charging == Charging::WindingUp;
            (t.limits, t.rotation, winding, t.sight)
        })?;
    let post = Post {
        me,
        turret,
        at: item_world_position(world, turret),
        limits,
        rotation,
        winding,
        sub: part_of(world, turret),
        range: p.ai_range * sight,
        p: &p,
    };
    let now = world.resource::<TickCount>().0 as f64 * crate::sim::clock::STEP;
    let mut st = world.get::<Gunner>(turret).cloned().unwrap_or_default();
    st.search -= DT;
    let had_target = st.target.is_some();
    if let Some(t) = st.target {
        let near = place(world, t).is_some_and(|q| {
            let d = distance_squared(post.at, q);
            let range = match t {
                Target::Character(_) => f32::INFINITY,
                Target::Item(i) => world
                    .get_resource::<ItemTargets>()
                    .and_then(|k| k.of(world, i))
                    .map_or(0.0, |k| k.range),
            };
            d <= FORGET * FORGET && (range.is_infinite() || d < range * range)
        });
        if !near || !valid(world, t) {
            st.target = None;
            st.search = SEARCH[1];
        }
    }
    let mut enemy = None;
    let mut best = FORGET * FORGET;
    if st.search <= 0.0 {
        (enemy, best) = search(world, &post, &mut st);
        st.search = SEARCH[usize::from(st.target.is_some())];
    }
    let mut at = st.target.and_then(|t| place(world, t));
    let mut moving = [0.0; 2];
    let mut is_spire = false;
    if let Some(Target::Character(c)) = st.target {
        let place = world.get::<Ragdoll>(c).and_then(|r| r.sub.zip(r.hull));
        let room = place.filter(|(s, _)| Some(*s) != post.sub).map(|(_, h)| h);
        let seen = room.is_none() || {
            let old = st
                .look
                .filter(|(who, _, t)| *who == c && *t >= now - LOOK)
                .map(|(_, seen, _)| seen);
            old.unwrap_or_else(|| {
                let seen = conduct::sees(world, c, turret);
                st.look = Some((c, seen, now));
                seen
            })
        };
        if let (false, Some(h)) = (seen, room) {
            at = room_point(world, h, now);
        } else {
            match point_on(world, &post, &st, c, best) {
                Some((q, v)) => (at, moving) = (Some(q), v),
                None => {
                    st.search = SEARCH[1];
                    st.target = None;
                    enemy = None;
                    at = None;
                }
            }
        }
    } else if at.is_none() {
        at = spire(world, &post);
        is_spire = at.is_some();
    }
    let target = st.target;
    world.entity_mut(turret).insert(st);
    let mut at = at?;
    let mut too_close = false;
    let min = p.auto.min_distance;
    if min >= 0.0 && distance_squared(at, post.at) < min * min {
        too_close = true;
        let d = [at[0] - post.at[0], at[1] - post.at[1]];
        let k = min / d[0].hypot(d[1]).max(1.0);
        at = [post.at[0] + d[0] * k, post.at[1] + d[1] * k];
    }
    let mut off = to_rad(p.max_angle_offset);
    if p.max_charge_time > 0.0 && winding && p.firing_rotation_speed_modifier > 0.0 {
        off *= 2.0;
    }
    let on_target = between(angle_to(post.at, at), rotation) <= off;
    let clear = on_target
        && !too_close
        && clear_shot(
            world,
            &post,
            target.and_then(|t| place(world, t)),
            moving,
            enemy,
            target,
        );
    Some(Aim {
        at,
        enemy,
        had_target,
        spire: is_spire,
        too_close,
        on_target,
        clear,
    })
}

/// §5.5 step 8.
fn clear_shot(
    world: &World,
    post: &Post<'_>,
    target_at: Option<[f32; 2]>,
    moving: [f32; 2],
    enemy: Option<Entity>,
    target: Option<Target>,
) -> bool {
    let Some(pose) = firing_pose(world, post.turret, post.p) else {
        return false;
    };
    let (sin, cos) = post.rotation.sin_cos();
    let from = pose.position;
    let to = [from[0] + cos * post.range, from[1] - sin * post.range];
    // Aiming ahead of something that crosses the line of fire, the shot
    // meets nothing yet.
    let speed = moving[0].hypot(moving[1]);
    let empty = target_at.is_some_and(|a| {
        let b = [
            a[0] + moving[0] * AHEAD * 100.0,
            a[1] + moving[1] * AHEAD * 100.0,
        ];
        speed * speed > 0.001
            && crossing(from, to, a, b).is_some()
            && ((cos * moving[0] - sin * moving[1]) / speed).abs() < 0.5
    });
    let who = match target {
        Some(Target::Character(c)) => Some(c),
        _ => None,
    };
    let outside = first_in_line(world, post.turret, None, from, to);
    match enemy
        .and_then(|e| world.get::<Ragdoll>(e))
        .and_then(|r| r.sub)
    {
        Some(s) => {
            let inside = first_in_line(world, post.turret, Some(s), from, to);
            fair(world, post, inside, empty, who) && fair(world, post, outside, true, who)
        }
        None => fair(world, post, outside, empty, who),
    }
}

/// Somewhere in the room of an enemy that does not show itself, wandering
/// slowly.
fn room_point(world: &World, hull: Entity, now: f64) -> Option<[f32; 2]> {
    let h = world.get::<HullState>(hull)?;
    let map = abyssal_core::perlin::noise_map();
    let (a, b) = ((now * 0.01) as f32, (now * 0.005) as f32);
    let o = sub_origin(world, h.sub);
    let c = h.rect.center();
    Some([
        o[0] + c[0] + h.rect.w as f32 * (map.sample(a, b) - 0.5),
        o[1] + c[1] + h.rect.h as f32 * (map.sample(b, a) - 0.5),
    ])
}

/// The identifiers a loader takes.
pub(crate) fn accepts(world: &World, loader: Entity) -> Vec<String> {
    let (Some(id), Some(store)) = (gid(world, loader), world.get_resource::<Inventories>()) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for &inv in store.owned_by(id) {
        for slot in 0..store.get(inv).map_or(0, |i| i.slots.len()) {
            for c in store.slot_containables(inv, slot).unwrap_or_default() {
                for i in &c.identifiers {
                    if !out.contains(i) {
                        out.push(i.clone());
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments() {
        assert_eq!(closest_on([0.0; 2], [10.0, 0.0], [4.0, 3.0]), [4.0, 0.0]);
        assert_eq!(closest_on([0.0; 2], [10.0, 0.0], [14.0, 3.0]), [10.0, 0.0]);
        assert_eq!(closest_on([1.0; 2], [1.0; 2], [9.0; 2]), [1.0; 2]);
        let x = crossing([0.0, -5.0], [0.0, 5.0], [-4.0, 1.0], [4.0, 1.0]);
        assert_eq!(x, Some([0.0, 1.0]));
        assert_eq!(
            crossing([0.0, 2.0], [0.0, 5.0], [-4.0, 1.0], [4.0, 1.0]),
            None
        );
        assert_eq!(crossing([0.0; 2], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]), None);
    }
}
