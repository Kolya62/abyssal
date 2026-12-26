// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Projectiles: launching (shoot, internal launch, use), physical flight,
//! the next-tick impact handling, hitscan rays and sticking.
//!
//! Rules: `docs/specs/projectiles.md` §3 (spread index, damage range), §4
//! (launch paths), §5 (physical launch), §6 (collision categories), §7
//! (update), §8.3–§8.4 (max targets, impacts), §9 (hitscan), §10
//! (sticking). The contact filter of §8.1–§8.2 runs inside the physics
//! step ([`super::contacts`]).
//!
//! The water's forces on a flight are in [`crate::sim::item_bodies`].
//!
//! Not modelled (hooks): network events and lag compensation, the hit
//! limb's own attack effects (monster limbs), direct hits on level objects.

use abyssal_content::prefabs::weapons::ProjectileDef;
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use abyssal_physics::{
    Aabb, BodyDef, BodyHandle, BodyType, FixtureDef, FixtureHandle, JointHandle, Vec2,
    World as Solver,
};
use bevy_ecs::prelude::{Entity, World};

use super::attack::{self, Hit, HitKind, shape_extent};
use super::{
    CompiledAttack, DT, MAX_IMPACT_SPEED, MAX_LAUNCH_SPEED, OwnBody, Weapon, WeaponBodies,
    WeaponLibrary, gid, to_space, to_world,
};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY, category};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, PropBags, Target, Value, apply_component_effects};
use crate::sim::inventory::with_world_inventories;
use crate::sim::net::{NetAction, ProjectileShot, actions};
use crate::sim::walls::WallState;
use crate::sim::{ItemCondition, ItemRef, Physics, Unsynced};

/// Below this speed (m/s) the bullet flag is cleared (`projectiles.md` §2).
// Matches original behaviour: bullet-flag speed threshold.
pub const BULLET_SPEED: f32 = 5.0;
/// Removal delay after a hit with `RemoveOnHit` (s).
// Matches original behaviour: remove-on-hit delay.
pub const REMOVE_DELAY: f32 = 0.5;
/// Seconds a loader counts as in use after a shot.
const LOADER_IN_USE: f64 = 1.0;
/// Hitscan hits kept per space (the furthest are dropped).
// Matches original behaviour: hitscan hit list cap.
const MAX_HITSCAN_HITS: usize = 50;
/// Prismatic stick joint motor force.
// Matches original behaviour: prismatic stick joint (projectiles.md §2).
const STICK_MOTOR_FORCE: f32 = 30.0;

/// What a projectile contact or ray touched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Contacted {
    /// A limb of a character.
    Limb(Entity, usize),
    /// A character's collider.
    Collider(Entity),
    /// An item (its body, or its fixture on a submarine body).
    Item(Entity),
    /// A wall.
    Structure(Entity),
    /// A submarine's outer body (not an item fixture).
    Submarine(usize),
    /// A level cell; of an extra wall with its index in the level's list.
    Level(Option<usize>),
    /// A level object that shots can break (its index).
    LevelObject(usize),
    /// Anything else (the level's barriers, unknown bodies).
    Other,
}

/// A queued impact (§8.1 step 11), handled in the next item stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// The other body.
    pub body: BodyHandle,
    /// The other fixture.
    pub fixture: Option<FixtureHandle>,
    /// What it is.
    pub target: Contacted,
    /// The projectile's velocity at contact (m/s; zero for hitscan).
    pub velocity: Vec2,
    /// The projectile's position at contact (sim, its space).
    pub position: Vec2,
}

/// A stick joint (§10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stick {
    /// The joint.
    pub joint: JointHandle,
    /// The target body.
    pub target: BodyHandle,
    /// The target entity (limb → its character).
    pub entity: Option<Entity>,
    /// Unconditional stick time left (s).
    pub timer: f32,
    /// Prismatic (else weld).
    pub prismatic: bool,
    /// Max translation (m).
    pub max_translation: f32,
}

/// Runtime state of a `Projectile` component.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectileState {
    /// Spread pool index (§3).
    pub spread_index: u8,
    /// Active (flying fast or stuck).
    pub active: bool,
    /// The user (credited for hits).
    pub user: Option<Entity>,
    /// The attacker when there is no user.
    pub attacker: Option<Entity>,
    /// The launcher item.
    pub launcher: Option<Entity>,
    /// Damage multiplier of the attack (§3.1).
    pub damage_multiplier: f32,
    /// Bodies already hit.
    pub hits: Vec<BodyHandle>,
    /// Characters hit.
    pub characters_hit: i32,
    /// Walls and doors hit.
    pub structures_hit: i32,
    /// Bodies the projectile ignores.
    pub ignored: Vec<BodyHandle>,
    /// Impacts to handle next tick.
    pub impacts: Vec<Impact>,
    /// What the last impact hit: the use target of the OnActive effects
    /// (§7). A new launch does not forget it.
    pub last_target: Option<Target>,
    /// Launch position (world px) and space.
    pub launch: Option<([f32; 2], Option<usize>)>,
    /// Deactivation timer (s).
    pub deactivation: Option<f32>,
    /// Removal is pending.
    pub removal_pending: bool,
    /// Stick joint.
    pub stick: Option<Stick>,
    /// Last launch angle (rad).
    pub rotation: f32,
    /// Projectile collisions are on.
    pub collisions: bool,
    /// Max joint translation in sim units, once computed.
    pub max_translation: Option<f32>,
    /// Where a torpedo flies to (world px), and the time of its sway.
    pub tracked: Option<[f32; 2]>,
    /// The time of its sway (s).
    pub phase: f32,
}

impl ProjectileState {
    /// Fresh state with a spread index.
    pub fn new(spread_index: u8) -> Self {
        Self {
            spread_index,
            active: false,
            user: None,
            attacker: None,
            launcher: None,
            damage_multiplier: 1.0,
            hits: Vec::new(),
            characters_hit: 0,
            structures_hit: 0,
            ignored: Vec::new(),
            impacts: Vec::new(),
            last_target: None,
            launch: None,
            deactivation: None,
            removal_pending: false,
            stick: None,
            rotation: 0.0,
            collisions: false,
            max_translation: None,
            tracked: None,
            phase: 0.0,
        }
    }

    /// §8.3: characters ≥ `MaxCharactersToHit` (if > 0), walls ≥
    /// `MaxStructuresToHit` (if > 0), or all hits ≥ `MaxTargetsToHit`.
    pub fn max_reached(&self, def: &ProjectileDef) -> bool {
        (def.max_characters_to_hit > 0 && self.characters_hit >= def.max_characters_to_hit)
            || (def.max_structures_to_hit > 0 && self.structures_hit >= def.max_structures_to_hit)
            || self.hits.len() as i32 >= def.max_targets_to_hit
    }
}

/// Speed factor of an impact (§8.4 step 2): min(0.4 + 0.1 × remaining, 1).
pub fn speed_factor(max_targets: i32, hits_so_far: usize) -> f32 {
    let remaining = (max_targets - hits_so_far as i32).max(0);
    (0.4 + 0.1 * remaining as f32).min(1.0)
}

/// Launch speed of a physical projectile (§5 step 4): min(|impulse|, 60.8)
/// independent of the mass.
pub fn launch_speed(impulse: f32) -> f32 {
    impulse.abs().min(MAX_LAUNCH_SPEED)
}

/// Static spread angle of ray `i` of `n` (§4.3): radians(i − (n − 1) ÷ 2)
/// × spread, in that order.
pub fn static_spread(i: i32, n: i32, spread: f32) -> f32 {
    let offset = i as f32 - (n - 1) as f32 / 2.0;
    offset.to_radians() * spread
}

fn def_of(world: &World, e: Entity) -> Option<(ProjectileDef, Option<CompiledAttack>)> {
    let w = world.get::<Weapon>(e)?;
    Some((
        w.defs.defs.projectile.clone()?,
        w.defs.projectile_attack.clone(),
    ))
}

fn state(world: &World, e: Entity) -> Option<&ProjectileState> {
    world.get::<Weapon>(e)?.projectile.as_ref()
}

pub(super) fn with_state<R>(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut ProjectileState) -> R,
) -> Option<R> {
    let mut w = world.get_mut::<Weapon>(e)?;
    w.projectile.as_mut().map(f)
}

/// The space a world point belongs to: `sub`'s hidden space when it is
/// inside one of that sub's hulls, else world space.
pub fn space_at(world: &World, sub: Option<usize>, p: [f32; 2]) -> Option<usize> {
    let s = sub?;
    let h = crate::sim::effects::hull_at(world, p)?;
    let hs = world.get::<crate::sim::water::HullState>(h)?;
    (hs.sub == s).then_some(s)
}

/// The "original" collision filter of a projectile's body (physics.md
/// §2.3): its `collisioncategory`/`collideswith`, else Character when it
/// can be damaged and is intact, else Item.
fn original_filter(world: &World, e: Entity) -> (u32, u32) {
    let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
        return (category::ITEM, category::DEFAULT_ITEM_COLLIDES_WITH);
    };
    let Some(f) = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.facts.get(prefab))
    else {
        return (category::ITEM, category::DEFAULT_ITEM_COLLIDES_WITH);
    };
    let Some(spec) = &f.body else {
        return (category::NONE, category::NONE);
    };
    if spec.ignore_collision {
        return (category::NONE, category::NONE);
    }
    let damageable = f.durability.damaged_by_projectiles
        || f.durability.damaged_by_melee_weapons
        || f.durability.damaged_by_repair_tools;
    let intact = world.get::<ItemCondition>(e).is_none_or(|c| c.value > 0.0);
    let mut cats = category::ITEM;
    let mut mask = category::DEFAULT_ITEM_COLLIDES_WITH;
    match spec.collision_category.as_deref() {
        Some(n) => {
            if let Some(c) = category::from_name(n) {
                cats = c;
            }
        }
        None if damageable && intact => {
            cats = category::CHARACTER;
            mask |= category::PROJECTILE;
        }
        None => {}
    }
    if let Some(list) = &spec.collides_with {
        mask = list
            .iter()
            .filter_map(|n| category::from_name(n))
            .fold(category::NONE, |a, b| a | b);
    }
    (cats, mask)
}

/// Sets the collision filter of every fixture of a body.
pub(crate) fn set_filter(solver: &mut Solver, body: BodyHandle, cats: u32, mask: u32) {
    let fixtures: Vec<FixtureHandle> = solver
        .body(body)
        .map(|b| b.fixtures().to_vec())
        .unwrap_or_default();
    for f in fixtures {
        let Some(cur) = solver.fixture(f).map(|x| *x.filter()) else {
            continue;
        };
        if cur.categories != cats || cur.mask != mask {
            let _ = solver.set_filter(
                f,
                abyssal_physics::Filter {
                    categories: cats,
                    mask,
                    group: cur.group,
                },
            );
        }
    }
}

/// §6: projectile collisions on or off.
pub(crate) fn set_projectile_collisions(world: &mut World, e: Entity, on: bool) {
    let Some(body) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let (orig_cats, orig_mask) = original_filter(world, e);
    let prefab = world.get::<ItemRef>(e).map(|r| r.prefab);
    let damageable_by_projectiles = prefab
        .and_then(|p| {
            world
                .get_resource::<WeaponLibrary>()?
                .facts
                .get(p)
                .map(|f| f.durability)
        })
        .is_some_and(|d| d.damaged_by_projectiles);
    let ignore_projectiles = world
        .get::<Weapon>(e)
        .and_then(|w| {
            w.defs
                .defs
                .projectile
                .as_ref()
                .map(|p| p.ignore_projectiles_while_active)
        })
        .unwrap_or(false);
    let (cats, mask) = if on {
        let extra = if damageable_by_projectiles && !ignore_projectiles {
            category::PROJECTILE
        } else {
            0
        };
        if orig_cats != 0 {
            (
                category::PROJECTILE,
                category::CHARACTER
                    | category::WALL
                    | category::LEVEL
                    | category::ITEM_BLOCKING
                    | extra,
            )
        } else if extra != 0 {
            (category::CHARACTER, extra)
        } else {
            (orig_cats, orig_mask)
        }
    } else if orig_cats != 0 && orig_mask != 0 {
        (orig_cats, orig_mask)
    } else {
        let damageable = prefab
            .and_then(|p| {
                world
                    .get_resource::<WeaponLibrary>()?
                    .facts
                    .get(p)
                    .map(|f| f.durability)
            })
            .is_some_and(|d| d.damaged_by_projectiles || d.damaged_by_melee_weapons);
        let intact = world.get::<ItemCondition>(e).is_some_and(|c| c.value > 0.0);
        if damageable && intact {
            (
                category::CHARACTER,
                category::WALL | category::LEVEL | category::PLATFORM | category::PROJECTILE,
            )
        } else {
            (category::ITEM, category::WALL | category::LEVEL)
        }
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        set_filter(physics.0.solver_mut(), body.handle, cats, mask);
    }
    let unsubscribe = !on;
    with_state(world, e, |s| {
        s.collisions = on;
        if unsubscribe {
            s.ignored.clear();
        }
    });
}

/// Creates (or moves) the item's own body at a pose in `space`.
pub(crate) fn ensure_body(
    world: &mut World,
    e: Entity,
    space: Option<usize>,
    position: Vec2,
    angle: f32,
) -> Option<OwnBody> {
    let id = gid(world, e)?;
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let facts = world
        .get_resource::<WeaponLibrary>()?
        .facts
        .get(prefab)?
        .clone();
    let spec = facts.body.clone()?;
    // The weapon's own body replaces the item's free body while it flies or
    // swings (`crate::sim::item_bodies`).
    crate::sim::item_bodies::remove_body(world, id);
    if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) {
        if b.space == space {
            let mut physics = world.get_resource_mut::<Physics>()?;
            let solver = physics.0.solver_mut();
            let _ = solver.set_transform(b.handle, position, angle);
            let _ = solver.set_enabled(b.handle, true, &mut abyssal_physics::NoListener);
            crate::sim::item_bodies::follow_own_body(world, e);
            return Some(b);
        }
        super::spawn::destroy_body(world, b.handle);
    }
    let scale = world
        .get_resource::<crate::sim::inventory::Placements>()
        .and_then(|p| p.0.get(&id).map(|p| p.scale))
        .unwrap_or(facts.scale);
    let shapes = crate::physics::body_shapes(
        spec.width * scale * DISPLAY_TO_SIM,
        spec.height * scale * DISPLAY_TO_SIM,
        spec.radius * scale * DISPLAY_TO_SIM,
        Vec2::ZERO,
    )
    .ok()?;
    let density = crate::physics::item_density(&spec, id);
    let (cats, mask) = original_filter(world, e);
    let body_type = match spec.body_type {
        abyssal_content::prefabs::ItemBodyType::Static => BodyType::Static,
        abyssal_content::prefabs::ItemBodyType::Kinematic => BodyType::Kinematic,
        abyssal_content::prefabs::ItemBodyType::Dynamic => BodyType::Dynamic,
    };
    let handle = {
        let mut physics = world.get_resource_mut::<Physics>()?;
        let solver = physics.0.solver_mut();
        let handle = solver
            .create_body(&BodyDef {
                body_type,
                position,
                angle,
                linear_damping: spec.linear_damping,
                angular_damping: spec.angular_damping,
                gravity_scale: if spec.gravity_scale.is_finite() {
                    spec.gravity_scale
                } else {
                    1.0
                },
                user_data: u64::from(id.0),
                ..BodyDef::default()
            })
            .ok()?;
        for shape in shapes {
            let fixture = FixtureDef::new(shape)
                .density(density)
                .friction(spec.friction)
                .restitution(spec.restitution)
                .filter(abyssal_physics::Filter {
                    categories: cats,
                    mask,
                    group: 0,
                })
                .events(true);
            if solver.create_fixture(handle, fixture).is_err() {
                let _ = solver.destroy_body(handle, &mut abyssal_physics::NoListener);
                return None;
            }
        }
        let _ = solver.set_body_events(handle, true);
        handle
    };
    let own = OwnBody { handle, space };
    world.resource_mut::<WeaponBodies>().0.insert(handle, e);
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.body = Some(own);
    }
    crate::sim::item_bodies::set_sub(world, e, space);
    crate::sim::item_bodies::follow_own_body(world, e);
    Some(own)
}

/// Takes the item out of its inventory without moving it (the launch drops
/// it, §5 step 3).
fn drop_silently(world: &mut World, e: Entity) {
    let Some(id) = gid(world, e) else {
        return;
    };
    let inside = world
        .get_resource::<crate::sim::inventory::Inventories>()
        .is_some_and(|s| s.parent(id).is_some());
    if inside {
        with_world_inventories(world, |s, f| s.drop_item(f, id, None, false, true));
    }
}

fn set_active(world: &mut World, e: Entity, on: bool) {
    let k = world
        .get::<Weapon>(e)
        .and_then(|w| w.defs.defs.projectile.as_ref().map(|p| p.component));
    let was = state(world, e).is_some_and(|s| s.active);
    with_state(world, e, |s| s.active = on);
    if on && !was {
        // Activation order decides rope vs projectile (`ropes.md` §1).
        crate::sim::ropes::projectile_activated(world, e);
    }
    if let Some(k) = k.filter(|_| on != was) {
        children_follow(world, e, k, on);
    }
    if let (Some(k), Some(mut bags)) = (k, world.get_resource_mut::<PropBags>()) {
        bags.0.insert(
            (Target::Component(e, k as u16), "isactive".to_owned()),
            Value::Bool(on),
        );
    }
}

/// Components nested in the projectile run only while it is active (a flak
/// bolt's motion sensor, `misc-item-components.md` §1.3).
fn children_follow(world: &mut World, e: Entity, projectile: usize, on: bool) {
    use crate::sim::signals::logic::LogicParts;
    let Some(prefab) = world.get::<ItemRef>(e).and_then(|r| {
        world
            .get_resource::<crate::sim::items::RuntimePrefabs>()?
            .0
            .get(r.prefab)
            .cloned()
    }) else {
        return;
    };
    let parents = crate::sim::misc_items::component_parents(&prefab);
    let inherits = |k: usize| {
        parents.get(k) == Some(&Some(projectile))
            && prefab.components[k]
                .element
                .attr("inheritparentisactive")
                .is_none_or(abyssal_xml::values::parse_serialized_bool)
    };
    if let Some(mut parts) = world.get_mut::<LogicParts>(e) {
        for s in parts.0.iter_mut().filter(|s| inherits(s.component)) {
            s.active = on;
        }
    }
    crate::sim::lights::parent_changed(world, e, projectile, on);
    crate::sim::misc_items::children_follow(world, e, projectile, on);
}

/// A new item's projectile is not active, and neither is what it contains.
pub(crate) fn created(world: &mut World, e: Entity) {
    let k = world
        .get::<Weapon>(e)
        .and_then(|w| w.defs.defs.projectile.as_ref().map(|p| p.component));
    if let Some(k) = k {
        children_follow(world, e, k, false);
    }
}

/// The arguments of the OnActive effects when component `k` is the item's
/// projectile (§7): `Some(None)` while it runs none. The use target is what
/// the projectile last hit.
pub(crate) fn active_args(world: &World, e: Entity, k: usize) -> Option<Option<ApplyArgs>> {
    let w = world.get::<Weapon>(e)?;
    w.defs
        .defs
        .projectile
        .as_ref()
        .filter(|p| p.component == k)?;
    let s = w.projectile.as_ref()?;
    if !s.active || s.removal_pending {
        return Some(None);
    }
    Some(Some(ApplyArgs {
        user: s.user.and_then(|u| gid(world, u)),
        use_target: s
            .last_target
            .filter(|t| !crate::sim::effects::target::removed(world, *t)),
        ..ApplyArgs::new(DT)
    }))
}

/// A launch request (§4.1–§4.2).
#[derive(Debug, Clone)]
pub struct Launch {
    /// The user (credited for hits).
    pub user: Option<Entity>,
    /// The launcher item.
    pub launcher: Option<Entity>,
    /// Space of the launch.
    pub space: Option<usize>,
    /// Spawn position (sim, in `space`).
    pub position: Vec2,
    /// Body angle (rad).
    pub rotation: f32,
    /// Bodies to ignore.
    pub ignored: Vec<BodyHandle>,
    /// Attack damage multiplier.
    pub damage_multiplier: f32,
    /// Added to the projectile's own launch impulse.
    pub extra_impulse: f32,
}

/// "Shoot" (§4.1): the spawn is the barrel unless a wall lies between the
/// weapon position and the barrel; then the internal launch.
pub fn shoot(world: &mut World, e: Entity, weapon_pos: Vec2, mut launch: Launch) -> bool {
    let barrel = launch.position;
    let extent = def_body_extent(world, e).max(0.1);
    let blocked = world.get_resource::<Physics>().is_some_and(|physics| {
        let solver = physics.0.solver();
        let mut hit = false;
        let cats = category::WALL | category::LEVEL | category::ITEM_BLOCKING;
        solver.ray_cast_filtered(weapon_pos, barrel, cats, |f, _, _, _| {
            let Some(fx) = solver.fixture(f) else {
                return -1.0;
            };
            if fx.is_sensor() || launch.ignored.contains(&fx.body()) {
                return -1.0;
            }
            hit = true;
            0.0
        });
        hit
    });
    if blocked {
        let d = barrel - weapon_pos;
        let len = d.length();
        if len > 0.01 {
            let p = weapon_pos - super::scale(d, extent / len);
            if p.is_valid() {
                launch.position = p;
            }
        }
    }
    let shot = internal_launch(world, e, &launch);
    if shot && actions::tells(world) {
        note_shot(world, e, &launch);
    }
    shot
}

/// Clients repeat the shot from where it began.
fn note_shot(world: &mut World, e: Entity, launch: &Launch) {
    let (Some(item), Some((def, _)), Some(s)) = (gid(world, e), def_of(world, e), state(world, e))
    else {
        return;
    };
    let submarine = launch.space.and_then(|s| {
        let physics = world.get_resource::<Physics>()?;
        physics.0.submarine_ids().nth(s)
    });
    let shot = ProjectileShot {
        item,
        component: def.component,
        user: launch.user.and_then(|u| gid(world, u)),
        position: [launch.position.x, launch.position.y],
        rotation: launch.rotation,
        // The counter has moved on by one since.
        spread: s.spread_index.wrapping_sub(1),
        submarine,
    };
    actions::note(world, NetAction::ProjectileShot(shot));
}

fn def_body_extent(world: &World, e: Entity) -> f32 {
    world
        .get::<ItemRef>(e)
        .and_then(|r| {
            world
                .get_resource::<WeaponLibrary>()?
                .facts
                .get(r.prefab)
                .cloned()
        })
        .and_then(|f| {
            f.body
                .map(|b| shape_extent(b.width, b.height, b.radius) * f.scale * DISPLAY_TO_SIM)
        })
        .unwrap_or(0.0)
}

/// The internal launch (§4.2) followed by "use" (§4.3).
pub fn internal_launch(world: &mut World, e: Entity, launch: &Launch) -> bool {
    let Some((def, _)) = def_of(world, e) else {
        return false;
    };
    if state(world, e).is_some_and(|s| s.active || s.stick.is_some()) {
        return false;
    }
    if world
        .get::<ItemRef>(e)
        .and_then(|r| {
            world
                .get_resource::<WeaponLibrary>()?
                .facts
                .get(r.prefab)
                .map(|f| f.body.is_none())
        })
        .unwrap_or(true)
    {
        return false;
    }
    // The loader a turret's shell comes from wears (`turrets.md` §7.2
    // step 8).
    if launch
        .launcher
        .and_then(|l| world.get::<Weapon>(l))
        .is_some_and(|w| w.turret.is_some())
        && let Some(loader) = crate::sim::effects::container_item(world, e)
    {
        crate::sim::repair::mark_in_use(world, loader, LOADER_IN_USE);
    }
    let world_pos = to_world(world, launch.space, launch.position);
    with_state(world, e, |s| {
        s.user = launch.user;
        s.attacker = launch.user;
        s.launcher = launch.launcher;
        s.damage_multiplier = launch.damage_multiplier;
        s.ignored = launch.ignored.clone();
        s.launch = Some((world_pos, launch.space));
        s.rotation = launch.rotation;
    });
    use_projectile(world, e, &def, launch)
}

/// "Use" (§4.3): spread per ray, hitscan or physical launch, OnUse.
fn use_projectile(world: &mut World, e: Entity, def: &ProjectileDef, launch: &Launch) -> bool {
    let count = def.hit_scan_count.max(1);
    let initial = launch.rotation;
    for i in 0..count {
        let index = state(world, e).map_or(0, |s| s.spread_index);
        let angle = if def.static_spread {
            initial + static_spread(i, count, def.spread)
        } else {
            let v = world.resource::<WeaponLibrary>().spread(index);
            initial + (def.spread * v).to_radians()
        };
        with_state(world, e, |s| {
            s.spread_index = s.spread_index.wrapping_add(1)
        });
        if def.hitscan {
            if hitscan(world, e, def, launch, angle) {
                // Stopped after a hit with no targets left.
            }
        } else {
            let spread = if def.impulse_spread != 0.0 {
                let mut rng = world.resource_mut::<Unsynced>();
                range_f32(&mut rng.0, -def.impulse_spread, def.impulse_spread)
            } else {
                0.0
            };
            let impulse = (def.launch_impulse + launch.extra_impulse) * (1.0 + spread);
            physical_launch(world, e, def, launch.space, launch.position, angle, impulse);
            turn_to_launch_rotation(world, e, def, launch);
        }
        if world.get::<Weapon>(e).is_none() {
            return true;
        }
    }
    // §4.3 step 5: OnUse with the user.
    let user = launch.user.and_then(|u| gid(world, u));
    let args = ApplyArgs {
        character: launch.user,
        user,
        ..ApplyArgs::new(1.0)
    };
    apply_component_effects(world, e, def.component, ActionType::OnUse, &args);
    true
}

/// §4.4: how the body lies in its flight: along the weapon, not along the
/// spread shot, turned by `LaunchRotation` (syringes are drawn upright).
fn turn_to_launch_rotation(world: &mut World, e: Entity, def: &ProjectileDef, launch: &Launch) {
    let Some(body) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let angle = launch.rotation + def.launch_rotation.to_radians();
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let _ = physics
            .0
            .solver_mut()
            .set_transform(body.handle, launch.position, angle);
    }
}

/// The physical launch (§5).
fn physical_launch(
    world: &mut World,
    e: Entity,
    def: &ProjectileDef,
    space: Option<usize>,
    position: Vec2,
    angle: f32,
    impulse: f32,
) {
    crate::sim::ai::targets::raise_to_max(world, e, true);
    drop_silently(world, e);
    let Some(body) = ensure_body(world, e, space, position, angle) else {
        tracing::warn!("projectile {:?}: no body, not launched", gid(world, e));
        return;
    };
    with_state(world, e, |s| {
        s.hits.clear();
        s.characters_hit = 0;
        s.structures_hit = 0;
        s.rotation = angle;
    });
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        let _ = solver.set_linear_velocity(body.handle, Vec2::ZERO);
        let _ = solver.set_angular_velocity(body.handle, 0.0);
        let kinematic = solver
            .body(body.handle)
            .is_some_and(|b| b.body_type() == BodyType::Kinematic);
        let v = super::scale(super::dir(angle), impulse);
        if kinematic {
            let _ = solver.set_linear_velocity(body.handle, v);
        } else if v.length_squared() > 0.001 {
            // The body was reset: the launch speed is the impulse capped at
            // 60.8 m/s, whatever the mass (§5 step 4).
            let s = launch_speed(impulse);
            let _ = solver.set_linear_velocity(
                body.handle,
                super::scale(super::dir(angle), s * impulse.signum()),
            );
        }
        let _ = solver.set_bullet(body.handle, true);
        let _ = solver.set_awake(body.handle, true);
    }
    set_projectile_collisions(world, e, true);
    set_active(world, e, true);
    let deactivation = (def.deactivation_time > 0.0).then_some(def.deactivation_time);
    with_state(world, e, |s| s.deactivation = deactivation);
    super::guide::launched(world, e, def);
    let had_stick = state(world, e).and_then(|s| s.stick);
    if let Some(st) = had_stick {
        unstick_joint(world, st.joint);
        with_state(world, e, |s| s.stick = None);
        crate::sim::ropes::snap(world, e);
    }
    let world_pos = to_world(world, space, position);
    let event = (gid(world, e), world.get::<Weapon>(e).map(|w| w.prefab));
    if let (Some(item), Some(prefab)) = event {
        super::event(
            world,
            super::WeaponEvent::Launched {
                item,
                prefab,
                position: world_pos,
                angle,
            },
        );
    }
}

/// Launches an item spawned by a status effect from a world point (§4.5).
pub(crate) fn launch_spawned(
    world: &mut World,
    e: Entity,
    user: Option<Entity>,
    space: Option<usize>,
    position: [f32; 2],
    angle: f32,
) {
    let ignored = if world
        .get::<Weapon>(e)
        .and_then(|w| w.defs.defs.projectile.as_ref().map(|p| p.damage_user))
        .unwrap_or(false)
    {
        Vec::new()
    } else {
        user.map(|u| character_bodies(world, u)).unwrap_or_default()
    };
    let p = to_space(world, space, position);
    internal_launch(
        world,
        e,
        &Launch {
            user,
            launcher: None,
            space,
            position: p,
            rotation: angle,
            ignored,
            damage_multiplier: 1.0,
            extra_impulse: 0.0,
        },
    );
}

/// Launches a new projectile from a world point without a user (missions).
pub(crate) fn launch_loose(
    world: &mut World,
    e: Entity,
    position: [f32; 2],
    angle: f32,
    impulse: f32,
) {
    let p = to_space(world, None, position);
    internal_launch(
        world,
        e,
        &Launch {
            user: None,
            launcher: None,
            space: None,
            position: p,
            rotation: angle,
            ignored: Vec::new(),
            damage_multiplier: 1.0,
            extra_impulse: impulse,
        },
    );
}

/// Every physics body of a character (limbs and colliders).
pub fn character_bodies(world: &World, ch: Entity) -> Vec<BodyHandle> {
    world.get::<Ragdoll>(ch).map_or_else(Vec::new, |rd| {
        rd.limbs
            .iter()
            .map(|l| l.body)
            .chain(rd.colliders.iter().map(|c| c.body))
            .collect()
    })
}

/// Classifies a fixture for the contact filter and impacts.
pub(crate) fn classify(
    world: &World,
    solver: &Solver,
    fixture: FixtureHandle,
) -> (BodyHandle, Contacted) {
    let subs: abyssal_core::collections::HashMap<BodyHandle, usize> = world
        .get_resource::<Physics>()
        .map(|p| {
            (0..p.0.submarine_count())
                .filter_map(|i| p.0.submarine_body(i).map(|b| (b, i)))
                .collect()
        })
        .unwrap_or_default();
    classify_in(world, solver, fixture, &subs)
}

/// [`classify`] with the submarine bodies given (inside the step).
pub(crate) fn classify_in(
    world: &World,
    solver: &Solver,
    fixture: FixtureHandle,
    subs: &abyssal_core::collections::HashMap<BodyHandle, usize>,
) -> (BodyHandle, Contacted) {
    let Some(f) = solver.fixture(fixture) else {
        return (BodyHandle::default(), Contacted::Other);
    };
    let body = f.body();
    if let Some(&s) = subs.get(&body) {
        // An item's fixture on the submarine body counts as that item.
        let id = EntityId(f.user_data as u16);
        if let Some(e) = super::entity_of(world, id)
            && world.get::<ItemRef>(e).is_some()
        {
            return (body, Contacted::Item(e));
        }
        return (body, Contacted::Submarine(s));
    }
    if let Some(&e) = world
        .get_resource::<WeaponBodies>()
        .and_then(|b| b.0.get(&body))
    {
        return (body, Contacted::Item(e));
    }
    let Some(b) = solver.body(body) else {
        return (body, Contacted::Other);
    };
    // Tagged bodies (level cells, flora branches) are no entity.
    match b.user_data & crate::level_bodies::TAG_MASK {
        0 => {}
        crate::level_bodies::LEVEL_CELL_TAG => return (body, Contacted::Level(None)),
        crate::level_bodies::LEVEL_WALL_TAG => {
            let index = (b.user_data & !crate::level_bodies::TAG_MASK) as usize;
            return (body, Contacted::Level(Some(index)));
        }
        _ => {
            let object = crate::sim::level_triggers::object_of(b.user_data)
                .filter(|&o| crate::sim::level_triggers::breakable(world, o));
            return (
                body,
                object.map_or(Contacted::Other, Contacted::LevelObject),
            );
        }
    }
    let id = EntityId(b.user_data as u16);
    let Some(e) = super::entity_of(world, id) else {
        return (body, Contacted::Other);
    };
    if let Some(rd) = world.get::<Ragdoll>(e) {
        if let Some(i) = rd.limbs.iter().position(|l| l.body == body) {
            return (body, Contacted::Limb(e, i));
        }
        if rd.colliders.iter().any(|c| c.body == body) {
            return (body, Contacted::Collider(e));
        }
        return (body, Contacted::Other);
    }
    if world.get::<ItemRef>(e).is_some() {
        return (body, Contacted::Item(e));
    }
    if world.get::<WallState>(e).is_some() {
        return (body, Contacted::Structure(e));
    }
    (body, Contacted::Other)
}

/// The update of an active projectile (§7, §10).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(w) = world
        .get::<Weapon>(e)
        .filter(|w| w.defs.defs.projectile.is_some())
    else {
        return;
    };
    // Most rounds just lie there: ask that before copying anything.
    if w.projectile
        .as_ref()
        .is_none_or(|s| !s.active && s.impacts.is_empty())
    {
        // A projectile at rest becomes an ordinary item that can be picked
        // up again (`crate::sim::item_bodies`).
        if resting(world, e) {
            crate::sim::item_bodies::adopt_weapon_body(world, e);
        }
        return;
    }
    let Some(def) = w.defs.defs.projectile.clone() else {
        return;
    };
    // Deactivation timer.
    let expired = with_state(world, e, |s| match s.deactivation.as_mut() {
        Some(t) => {
            *t -= DT;
            if *t < 0.0 {
                s.deactivation = None;
                true
            } else {
                false
            }
        }
        None => false,
    })
    .unwrap_or(false);
    if expired {
        set_projectile_collisions(world, e, false);
    }
    // Impacts queued during the last step.
    let impacts = with_state(world, e, |s| std::mem::take(&mut s.impacts)).unwrap_or_default();
    for imp in impacts {
        handle_impact(world, e, &def, &imp, false);
        if world.get::<Weapon>(e).is_none() {
            return;
        }
    }
    let Some(body) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let (bullet, speed, dynamic) = world
        .get_resource::<Physics>()
        .and_then(|p| {
            p.0.solver().body(body.handle).map(|b| {
                (
                    b.is_bullet(),
                    b.linear_velocity().length(),
                    b.body_type() == BodyType::Dynamic,
                )
            })
        })
        .unwrap_or((false, 0.0, false));
    let mut bullet = bullet;
    if dynamic && bullet && speed < BULLET_SPEED {
        bullet = false;
        if let Some(mut p) = world.get_resource_mut::<Physics>() {
            let _ = p.0.solver_mut().set_bullet(body.handle, false);
        }
    }
    let stuck = state(world, e).is_some_and(|s| s.stick.is_some());
    if !stuck {
        update_space(world, e);
    }
    if !stuck && !bullet && state(world, e).is_some_and(|s| s.active) {
        set_active(world, e, false);
        let timer_running = state(world, e).is_some_and(|s| s.deactivation.is_some());
        if timer_running || state(world, e).is_some_and(|s| s.collisions) {
            set_projectile_collisions(world, e, false);
        }
    }
    update_stick(world, e);
    // The engine runs until the time is over or it is stuck somewhere.
    let runs = state(world, e).is_some_and(|s| {
        let over = def.deactivation_time > 0.0 && s.deactivation.is_none();
        s.active && s.stick.is_none() && !over
    });
    if let Some(p) = def.propulsion.as_ref().filter(|_| runs && !def.hitscan) {
        super::guide::fly(world, e, p);
    }
}

/// `physics.md` §6.5: a flying item whose position leaves every hull of
/// its submarine moves to world space (its body by + the sub's offset,
/// velocity unchanged); one entering a hull of a submarine moves into that
/// sub's hidden space.
pub(crate) fn update_space(world: &mut World, e: Entity) {
    let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let Some(p) = world
        .get_resource::<Physics>()
        .and_then(|ph| ph.0.solver().body(b.handle).map(|x| x.position()))
    else {
        return;
    };
    let wp = to_world(world, b.space, p);
    let Some(rects) = world
        .get_resource::<crate::sim::effects::target::HullRects>()
        .map(|r| r.0.clone())
    else {
        return;
    };
    let inside = |sub: usize| {
        let o = super::sub_origin(world, sub);
        crate::sim::machines::hulls::find_item_hull(&rects, sub, [wp[0] - o[0], wp[1] - o[1]])
            .is_some()
    };
    let new_space = match b.space {
        Some(s) if inside(s) => return,
        _ => {
            let mut subs: Vec<usize> = rects.iter().map(|h| h.sub).collect();
            subs.dedup();
            subs.into_iter().find(|&s| inside(s))
        }
    };
    if new_space == b.space {
        return;
    }
    move_to_space(world, e, new_space);
}

/// Moves the item's own body to `new_space`, where it stays in the same
/// place of the world.
fn move_to_space(world: &mut World, e: Entity, new_space: Option<usize>) {
    let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let Some(p) = world
        .get_resource::<Physics>()
        .and_then(|ph| ph.0.solver().body(b.handle).map(|x| x.position()))
    else {
        return;
    };
    let target = to_space(world, new_space, to_world(world, b.space, p));
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let angle = solver.body(b.handle).map_or(0.0, |x| x.angle());
    if solver.set_transform(b.handle, target, angle).is_err() {
        return;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(e)
        && let Some(own) = w.body.as_mut()
    {
        own.space = new_space;
    }
    crate::sim::item_bodies::set_sub(world, e, new_space);
    crate::sim::item_bodies::follow_own_body(world, e);
}

/// An inactive, unstuck projectile whose own body is (nearly) at rest.
fn resting(world: &World, e: Entity) -> bool {
    let Some(w) = world.get::<Weapon>(e) else {
        return false;
    };
    let Some(b) = w.body else {
        return false;
    };
    if w.projectile
        .as_ref()
        .is_none_or(|s| s.stick.is_some() || s.active || s.removal_pending)
    {
        return false;
    }
    world.get_resource::<Physics>().is_some_and(|p| {
        p.0.solver()
            .body(b.handle)
            .is_some_and(|x| x.linear_velocity().length() < REST_SPEED)
    })
}

/// Below this speed (m/s) a landed projectile counts as at rest.
const REST_SPEED: f32 = 0.1;

/// Handles one impact (§8.4). Returns true when it counts as a hit that
/// stops a hitscan ray.
pub(crate) fn handle_impact(
    world: &mut World,
    e: Entity,
    def: &ProjectileDef,
    imp: &Impact,
    hitscan: bool,
) -> bool {
    use crate::sim::scripting::{Arg, PROJECTILE_COLLISION, after, before};
    let this = |_: &World| {
        let target = match imp.target {
            Contacted::Limb(c, l) => Arg::Thing(Target::Limb(c, l as u16)),
            Contacted::Item(i) => Arg::Thing(Target::Item(i)),
            _ => Arg::Nil,
        };
        let args = vec![
            ("target", target),
            // Contacts do not keep it.
            ("collisionNormal", Arg::Nil),
            ("velocity", Arg::Vector([imp.velocity.x, imp.velocity.y])),
        ];
        let component = Target::Component(e, def.component as u16);
        (Arg::Thing(component), args)
    };
    if let Some(Err(instead)) = before(world, PROJECTILE_COLLISION, this) {
        return instead == Arg::Bool(true);
    }
    let own = own_impact(world, e, def, imp, hitscan);
    after(world, PROJECTILE_COLLISION, Arg::Bool(own), this) == Arg::Bool(true)
}

fn own_impact(
    world: &mut World,
    e: Entity,
    def: &ProjectileDef,
    imp: &Impact,
    hitscan: bool,
) -> bool {
    let Some(s) = state(world, e).cloned() else {
        return false;
    };
    if s.ignored.contains(&imp.body) {
        return false;
    }
    if let Contacted::Collider(c) = imp.target
        && !world.get::<Ragdoll>(c).is_some_and(|r| r.simple_physics)
    {
        return false;
    }
    if let Contacted::Limb(ch, _) = imp.target
        && super::contacts::spared(world, e, def, s.user, ch)
    {
        return false;
    }
    // A device on the outside of a submarine is hit through its hull body.
    let outer = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.submarine_of_body(imp.body));
    if let Contacted::Item(i) = imp.target
        && let Some(sub) = outer
    {
        let own = |x: Entity| world.get::<crate::sim::SubIndex>(x).map(|s| s.0) == Some(sub);
        if own(i) && s.launcher.is_some_and(own) {
            return false;
        }
    }
    let last_target = match imp.target {
        _ if outer.is_some() => None,
        Contacted::Limb(c, _) | Contacted::Collider(c) => Some(Target::Character(c)),
        Contacted::Item(i) => Some(Target::Item(i)),
        Contacted::Structure(w) => Some(Target::Structure(w)),
        Contacted::Submarine(_)
        | Contacted::Level(_)
        | Contacted::LevelObject(_)
        | Contacted::Other => None,
    };
    with_state(world, e, |s| s.last_target = last_target);
    let Some(attack) = world
        .get::<Weapon>(e)
        .and_then(|w| w.defs.projectile_attack.clone())
    else {
        // No attack: only effects and sticking.
        return impact_effects_and_motion(world, e, def, imp, hitscan, None, 0.0, &s);
    };
    let space = world
        .get::<Weapon>(e)
        .and_then(|w| w.body.map(|b| b.space))
        .flatten();
    let at = to_world(world, space, imp.position);
    let penetration = s
        .launcher
        .and_then(|l| world.get::<Weapon>(l))
        .and_then(|w| w.defs.defs.ranged.as_ref().map(|r| r.penetration))
        .unwrap_or(0.0);
    let hit = Hit {
        attack: &attack,
        multiplier: s.damage_multiplier,
        attacker: s.user.or(s.attacker),
        source: Some(e),
        penetration,
        dt: 1.0,
    };
    let (kind, outcome) = match imp.target {
        Contacted::Submarine(_) => {
            // Hitscan rays in world space find the wall in the sub's own
            // space instead; a physical projectile reached the hull.
            if hitscan {
                return false;
            }
            (HitKind::Other, attack::Outcome::default())
        }
        Contacted::Limb(ch, limb) => {
            let ok = world.get::<Character>(ch).is_some_and(|c| !c.removed)
                && world
                    .get::<Ragdoll>(ch)
                    .is_some_and(|r| r.limbs.get(limb).is_some_and(|l| !l.severed));
            if !ok {
                return false;
            }
            let id = gid(world, ch).unwrap_or(EntityId(0));
            let o = attack::attack_limb(world, &hit, ch, limb, at);
            (
                HitKind::Limb {
                    character: id,
                    limb,
                },
                o,
            )
        }
        Contacted::Collider(ch) => {
            let id = gid(world, ch).unwrap_or(EntityId(0));
            let o = attack::attack_character(world, &hit, ch, at);
            (
                HitKind::Limb {
                    character: id,
                    limb: 0,
                },
                o,
            )
        }
        Contacted::Item(item) => {
            let Some(prefab) = world.get::<ItemRef>(item).map(|r| r.prefab) else {
                return false;
            };
            let facts = world.resource::<WeaponLibrary>().facts.get(prefab).cloned();
            let damaged = facts.as_ref().is_some_and(|f| {
                f.durability.damaged_by_projectiles || (f.door && def.damage_doors)
            });
            let intact = world
                .get::<ItemCondition>(item)
                .is_some_and(|c| c.value > 0.0);
            let o = if damaged && intact {
                attack::attack_item(world, &hit, item, at)
            } else {
                attack::Outcome::default()
            };
            (HitKind::Item(gid(world, item).unwrap_or(EntityId(0))), o)
        }
        Contacted::Structure(wall) => {
            let o = attack::attack_structure(world, &hit, wall, at);
            (
                HitKind::Structure(gid(world, wall).unwrap_or(EntityId(0))),
                o,
            )
        }
        Contacted::Level(wall) => {
            let amount = attack.def.level_wall_damage() * s.damage_multiplier;
            if let Some(wall) = wall.filter(|_| amount != 0.0) {
                let touched = touched_point(world, e, imp).unwrap_or(at);
                crate::sim::sub_level::hit_level_wall(world, wall, touched, amount);
            }
            (HitKind::Other, attack::Outcome::default())
        }
        Contacted::LevelObject(o) => {
            let amount = attack.def.level_wall_damage() * s.damage_multiplier;
            let damage = crate::sim::level_triggers::strike(world, o, amount);
            (
                HitKind::Other,
                attack::Outcome {
                    damage,
                    ..attack::Outcome::default()
                },
            )
        }
        Contacted::Other => (HitKind::Other, attack::Outcome::default()),
    };
    let attacker_id = hit.attacker.and_then(|a| gid(world, a));
    if let (Some(item), Some(prefab)) = (gid(world, e), world.get::<Weapon>(e).map(|w| w.prefab)) {
        super::event(
            world,
            super::WeaponEvent::Impact {
                item,
                prefab,
                position: at,
                target: kind,
                damage: outcome.damage,
                limb_sound: outcome.limb_sound.clone(),
                user: attacker_id,
            },
        );
    }
    let damage = outcome.damage;
    impact_effects_and_motion(world, e, def, imp, hitscan, Some(outcome), damage, &s)
}

/// §8.4 steps 4–14 after the damage.
#[allow(clippy::too_many_arguments)]
fn impact_effects_and_motion(
    world: &mut World,
    e: Entity,
    def: &ProjectileDef,
    imp: &Impact,
    hitscan: bool,
    outcome: Option<attack::Outcome>,
    _damage: f32,
    s: &ProjectileState,
) -> bool {
    let space = world
        .get::<Weapon>(e)
        .and_then(|w| w.body.map(|b| b.space))
        .flatten();
    let at = to_world(world, space, imp.position);
    let outer = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.submarine_of_body(imp.body));
    // 5. Skill roll (unsynced): OnSuccess unless the roll fails.
    let user = s.user;
    let success = match user {
        Some(u) => {
            let d = super::degree_of_success(world, e, def.component, Some(u));
            let roll = {
                let mut rng = world.resource_mut::<Unsynced>();
                range_f32(&mut rng.0, 0.0, 0.5)
            };
            roll <= d
        }
        None => true,
    };
    let conditional = if success {
        ActionType::OnSuccess
    } else {
        ActionType::OnFailure
    };
    // 7. Status effects.
    let user_id = user.and_then(|u| gid(world, u));
    let args = match imp.target {
        Contacted::Limb(ch, limb) => ApplyArgs {
            character: Some(ch),
            user: user_id,
            limb: Some(Target::Limb(ch, limb as u16)),
            use_target: Some(Target::Character(ch)),
            position: Some(at),
            ..ApplyArgs::new(1.0)
        },
        Contacted::Collider(ch) => ApplyArgs {
            character: Some(ch),
            user: user_id,
            use_target: Some(Target::Character(ch)),
            position: Some(at),
            ..ApplyArgs::new(1.0)
        },
        Contacted::Item(i) if outer.is_none() => ApplyArgs {
            user: user_id,
            use_target: Some(Target::Item(i)),
            position: Some(at),
            ..ApplyArgs::new(1.0)
        },
        Contacted::Structure(w) => ApplyArgs {
            user: user_id,
            use_target: Some(Target::Structure(w)),
            position: Some(at),
            ..ApplyArgs::new(1.0)
        },
        _ => ApplyArgs {
            user: user_id,
            position: Some(at),
            ..ApplyArgs::new(1.0)
        },
    };
    apply_component_effects(world, e, def.component, conditional, &args);
    if world.get::<Weapon>(e).is_none() {
        return true;
    }
    apply_component_effects(world, e, def.component, ActionType::OnImpact, &args);
    if world.get::<Weapon>(e).is_none() {
        return true;
    }
    // Hit counters (the contact filter counted a flying projectile's).
    let is_char = matches!(imp.target, Contacted::Limb(..) | Contacted::Collider(_));
    let is_struct = super::contacts::is_structure(world, imp.target);
    if hitscan {
        with_state(world, e, |st| {
            if !st.hits.contains(&imp.body) {
                st.hits.push(imp.body);
            }
            st.characters_hit += i32::from(is_char);
            st.structures_hit += i32::from(is_struct);
        });
    }
    let hits_now = state(world, e).map_or(0, |st| st.hits.len());
    let remaining_before = if hitscan {
        hits_now.saturating_sub(1)
    } else {
        hits_now
    };
    let mut factor = speed_factor(
        def.max_targets_to_hit,
        remaining_before.max(hits_now.saturating_sub(1)),
    );
    if def.max_targets_to_hit > 1 && is_char {
        factor = 1.0;
    }
    // 8. Impulse on the target body; its speed clamped to 32 m/s.
    let projectile_mass = world
        .get::<Weapon>(e)
        .and_then(|w| w.body)
        .and_then(|b| {
            world
                .get_resource::<Physics>()?
                .0
                .solver()
                .body(b.handle)
                .map(|b| b.mass())
        })
        .unwrap_or(0.0);
    if !hitscan && imp.velocity.length_squared() > 0.0 && projectile_mass > 0.0 {
        let target_dynamic = world
            .get_resource::<Physics>()
            .and_then(|p| {
                p.0.solver()
                    .body(imp.body)
                    .map(|b| b.body_type() == BodyType::Dynamic)
            })
            .unwrap_or(false);
        if target_dynamic && let Some(mut physics) = world.get_resource_mut::<Physics>() {
            let solver = physics.0.solver_mut();
            if let Some(centre) = solver.body(imp.body).map(|b| b.world_center()) {
                let push = super::scale(imp.velocity, projectile_mass);
                let _ = solver.apply_linear_impulse(imp.body, push, centre);
            }
            attack::clamp_speed(solver, imp.body, MAX_IMPACT_SPEED);
        }
    }
    // 9.
    let reached = state(world, e).is_some_and(|st| st.max_reached(def));
    if (reached || matches!(imp.target, Contacted::Level(_))) && !hitscan {
        set_projectile_collisions(world, e, false);
    }
    // 10. Deflection: the round bounces and does not stick. Only limbs
    // carry modifiers that deflect.
    let deflected = outcome.is_some_and(|o| o.deflected) && !def.stick_to_deflective;
    // 11. Sticking.
    let target_mass = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.solver().body(imp.body).map(|b| b.mass()))
        .unwrap_or(0.0);
    let threshold = if def.light_target_mass_threshold < 0.0 {
        projectile_mass * 0.5
    } else {
        def.light_target_mass_threshold
    };
    let remaining = (def.max_targets_to_hit - hits_now as i32).max(0);
    let stuck = state(world, e).is_some_and(|st| st.stick.is_some());
    let structure_target = matches!(imp.target, Contacted::Structure(_));
    let door = matches!(imp.target, Contacted::Item(i) if world.get::<crate::sim::doors::DoorState>(i).is_some());
    let a = remaining == 0 && !stuck && def.stick_to_structures && structure_target;
    let b = (def.stick_to_light_targets || target_mass >= threshold)
        && (def.does_stick
            || (def.stick_to_characters && is_char)
            || (matches!(imp.target, Contacted::Item(_))
                && outer.is_none()
                && if door {
                    def.stick_to_doors
                } else {
                    def.stick_to_items
                }));
    if deflected {
        scale_velocity(world, e, if def.max_targets_to_hit > 1 { 0.8 } else { 0.1 });
    } else if (a || b) && !hitscan {
        stick_to(world, e, def, imp);
        scale_velocity(world, e, factor);
        return true;
    } else {
        scale_velocity(world, e, factor);
    }
    // 14. Remove on hit.
    if def.remove_on_hit && !state(world, e).is_some_and(|st| st.removal_pending) {
        with_state(world, e, |st| st.removal_pending = true);
        if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body)
            && let Some(mut physics) = world.get_resource_mut::<Physics>()
        {
            let _ = physics.0.solver_mut().set_enabled(
                b.handle,
                false,
                &mut abyssal_physics::NoListener,
            );
        }
        hide(world, e);
        super::queue_removal(world, e, REMOVE_DELAY);
    }
    true
}

/// A used-up projectile waiting for its removal is neither seen nor within
/// reach, and nothing of it falls to the floor.
fn hide(world: &mut World, e: Entity) {
    if let Some(mut ii) = world.get_mut::<crate::sim::interaction::ItemInteract>(e) {
        ii.hidden = true;
    }
    if let Some(id) = gid(world, e) {
        crate::sim::item_bodies::remove_body(world, id);
    }
}

/// Where a projectile touches the body it hit (world px): along its flight
/// line, one tick and its own length around the contact position.
fn touched_point(world: &World, e: Entity, imp: &Impact) -> Option<[f32; 2]> {
    let space = world
        .get::<Weapon>(e)
        .and_then(|w| w.body.map(|b| b.space))
        .flatten();
    let mut d = imp.velocity;
    let speed = d.length();
    if speed < 1e-4 {
        return None;
    }
    d.normalize();
    let reach = super::scale(d, speed * DT + def_body_extent(world, e));
    let solver = world.get_resource::<Physics>()?.0.solver();
    let mut point = None;
    solver.ray_cast_filtered(
        imp.position - reach,
        imp.position + reach,
        category::LEVEL,
        |f, p, _, fraction| {
            if solver.fixture(f).is_none_or(|x| x.body() != imp.body) {
                return -1.0;
            }
            point = Some(p);
            fraction
        },
    );
    point.map(|p| to_world(world, space, p))
}

fn scale_velocity(world: &mut World, e: Entity, k: f32) {
    let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        if let Some(v) = solver.body(b.handle).map(|x| x.linear_velocity()) {
            let _ = solver.set_linear_velocity(b.handle, super::scale(v, k));
        }
    }
}

/// One hitscan ray (§9). Returns true when max targets were reached.
fn hitscan(world: &mut World, e: Entity, def: &ProjectileDef, launch: &Launch, angle: f32) -> bool {
    drop_silently(world, e);
    set_active(world, e, true);
    with_state(world, e, |s| s.rotation = angle);
    let length = def
        .hit_scan_max_range
        .min(abyssal_content::prefabs::weapons::HITSCAN_MAX_RANGE)
        * DISPLAY_TO_SIM;
    let start = launch.position;
    let direction = super::dir(angle);
    let end = start + super::scale(direction, length);
    let ignored = state(world, e)
        .map(|s| s.ignored.clone())
        .unwrap_or_default();
    // Ray casts in the item's space, then world and the other subs.
    let mut hits = cast_space(world, e, launch.space, start, end, &ignored);
    let subs = world
        .get_resource::<Physics>()
        .map_or(0, |p| p.0.submarine_count());
    let world_start = to_world(world, launch.space, start);
    let world_end = to_world(world, launch.space, end);
    if launch.space.is_some() {
        let ws = to_space(world, None, world_start);
        let we = to_space(world, None, world_end);
        // Level cells count only where the ray is outside (§9 step 4).
        hits.extend(
            cast_space(world, e, None, ws, we, &ignored)
                .into_iter()
                .filter(|h| {
                    !matches!(h.target, Contacted::Level(_))
                        || crate::sim::effects::hull_at(world, to_world(world, None, h.point))
                            .is_none()
                }),
        );
    }
    for s in 0..subs {
        if Some(s) == launch.space {
            continue;
        }
        let ss = to_space(world, Some(s), world_start);
        let se = to_space(world, Some(s), world_end);
        hits.extend(cast_space(world, e, Some(s), ss, se, &ignored));
    }
    hits.sort_by(|a, b| a.fraction.total_cmp(&b.fraction));
    let mut reached = false;
    let mut last_point = None;
    let total = hits.len();
    for (n, h) in hits.into_iter().enumerate() {
        let imp = Impact {
            body: h.body,
            fixture: Some(h.fixture),
            target: h.target,
            velocity: Vec2::ZERO,
            position: h.point,
        };
        // Put the item at the hit point (in the hit's space).
        let point_world = to_world(world, h.space, h.point);
        with_state(world, e, |_| {});
        let counted = {
            let saved_space = world.get::<Weapon>(e).and_then(|w| w.body.map(|b| b.space));
            // Impacts read the position in the projectile's space; hitscan
            // items have no body, so give the space through the event.
            let _ = saved_space;
            handle_impact_at(world, e, def, &imp, h.space)
        };
        if world.get::<Weapon>(e).is_none() {
            last_point = Some(point_world);
            reached = true;
            break;
        }
        if counted {
            last_point = Some(point_world);
            if state(world, e).is_some_and(|s| s.max_reached(def)) || n + 1 == total {
                reached = state(world, e).is_some_and(|s| s.max_reached(def));
                break;
            }
        }
    }
    // Client tracer.
    let visual_end = last_point.unwrap_or_else(|| {
        let d = 2000.0f32.min(length * SIM_TO_DISPLAY);
        [
            world_start[0] + direction.x * d,
            world_start[1] + direction.y * d,
        ]
    });
    if let Some(prefab) = world.get::<Weapon>(e).map(|w| w.prefab) {
        super::event(
            world,
            super::WeaponEvent::Tracer {
                prefab,
                start: world_start,
                end: visual_end,
                angle,
            },
        );
    }
    if !reached && world.get::<Weapon>(e).is_some() {
        // The projectile is lost.
        with_state(world, e, |s| s.removal_pending = true);
        hide(world, e);
        super::queue_removal(world, e, 0.0);
    }
    reached
}

/// [`handle_impact`] for a hitscan hit in `space` (the item has no body).
fn handle_impact_at(
    world: &mut World,
    e: Entity,
    def: &ProjectileDef,
    imp: &Impact,
    space: Option<usize>,
) -> bool {
    // Hitscan items carry the hit space in their holding pose so positions
    // convert correctly.
    let world_pos = to_world(world, space, imp.position);
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.hold.pose = Some(super::hold::HeldPose {
            space: None,
            position: Vec2::new(world_pos[0] * DISPLAY_TO_SIM, world_pos[1] * DISPLAY_TO_SIM),
            angle: 0.0,
            aim_source: Vec2::ZERO,
            dir: 1.0,
            aiming: false,
        });
    }
    let imp_world = Impact {
        position: Vec2::new(world_pos[0] * DISPLAY_TO_SIM, world_pos[1] * DISPLAY_TO_SIM),
        ..*imp
    };
    handle_impact(world, e, def, &imp_world, true)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct RayHit {
    body: BodyHandle,
    fixture: FixtureHandle,
    pub(super) target: Contacted,
    point: Vec2,
    pub(super) fraction: f32,
    space: Option<usize>,
}

/// One hitscan ray cast in one space (§9 step 4).
pub(super) fn cast_space(
    world: &World,
    e: Entity,
    space: Option<usize>,
    start: Vec2,
    end: Vec2,
    ignored: &[BodyHandle],
) -> Vec<RayHit> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let solver = physics.0.solver();
    let own_body = world
        .get::<Weapon>(e)
        .and_then(|w| w.body.map(|b| b.handle));
    let accept = |fixture: FixtureHandle| -> Option<(BodyHandle, Contacted)> {
        let f = solver.fixture(fixture)?;
        if f.filter().categories == 0 {
            return None;
        }
        let body = f.body();
        // Of the triggers only those of breakable level objects stop a shot.
        if f.is_sensor()
            && !solver.body(body).is_some_and(|b| {
                crate::sim::level_triggers::object_of(b.user_data)
                    .is_some_and(|o| crate::sim::level_triggers::breakable(world, o))
            })
        {
            return None;
        }
        if ignored.contains(&body) || Some(body) == own_body {
            return None;
        }
        let (body, target) = classify(world, solver, fixture);
        match target {
            // A device on the outside of a submarine stops the ray, whatever
            // it is (§9 step 4 filters items by their own bodies only).
            Contacted::Item(_) if physics.0.submarine_of_body(body).is_some() => {
                if space.is_some() {
                    return None;
                }
            }
            Contacted::Item(i) => {
                if i == e {
                    return None;
                }
                let prefab = world.get::<ItemRef>(i)?.prefab;
                let facts = world.get_resource::<WeaponLibrary>()?.facts.get(prefab)?;
                let broken = world
                    .get::<ItemCondition>(i)
                    .is_some_and(|c| c.value <= 0.0);
                if broken || !(facts.durability.damaged_by_projectiles || facts.door) {
                    return None;
                }
            }
            Contacted::Submarine(s) => {
                // Hulls of the sub body are no obstacles; only its walls.
                let id = EntityId(f.user_data as u16);
                let wall = super::entity_of(world, id)
                    .is_some_and(|w| world.get::<WallState>(w).is_some());
                if !wall || space.is_some() {
                    return None;
                }
                let _ = s;
            }
            // Submarine spaces hold no level.
            Contacted::Level(_) | Contacted::LevelObject(_) if space.is_some() => return None,
            _ => {
                let cats = f.filter().categories;
                let solid = category::CHARACTER
                    | category::WALL
                    | category::LEVEL
                    | category::ITEM_BLOCKING;
                if cats & solid == 0 {
                    return None;
                }
            }
        }
        Some((body, target))
    };
    let mut out: Vec<RayHit> = Vec::new();
    // Fixtures containing the start point.
    let aabb = Aabb {
        lower_bound: Vec2::new(start.x - 0.001, start.y - 0.001),
        upper_bound: Vec2::new(start.x + 0.001, start.y + 0.001),
    };
    let mut inside = Vec::new();
    solver.query_aabb(&aabb, |fx| {
        inside.push(fx);
        true
    });
    for fx in inside {
        let Some(f) = solver.fixture(fx) else {
            continue;
        };
        let Some(b) = solver.body(f.body()) else {
            continue;
        };
        if !f.shape().test_point(b.transform(), start) {
            continue;
        }
        if let Some((body, target)) = accept(fx) {
            out.push(RayHit {
                body,
                fixture: fx,
                target,
                point: start,
                fraction: 0.0,
                space,
            });
        }
    }
    let cats = category::CHARACTER
        | category::WALL
        | category::LEVEL
        | category::ITEM_BLOCKING
        | category::PROJECTILE
        | category::LAG_COMPENSATION;
    solver.ray_cast_filtered(start, end, cats, |fx, point, _, fraction| {
        if let Some((body, target)) = accept(fx) {
            if out.iter().any(|h| h.fixture == fx) {
                return 1.0;
            }
            out.push(RayHit {
                body,
                fixture: fx,
                target,
                point,
                fraction,
                space,
            });
            if out.len() > MAX_HITSCAN_HITS {
                let (i, _) = out
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.fraction.total_cmp(&b.1.fraction))
                    .unwrap_or((0, &out[0]));
                out.remove(i);
            }
        }
        1.0
    });
    out
}

/// Creates a stick joint to the target body (§10).
fn stick_to(world: &mut World, e: Entity, def: &ProjectileDef, imp: &Impact) {
    if state(world, e).is_some_and(|s| s.stick.is_some()) {
        return;
    }
    let Some(body) = world.get::<Weapon>(e).and_then(|w| w.body) else {
        return;
    };
    let max_translation = match state(world, e).and_then(|s| s.max_translation) {
        Some(m) => m,
        None => {
            let mut px = def.max_joint_translation;
            if px < 0.0 {
                let prefab = world.get::<ItemRef>(e).map(|r| r.prefab);
                let f = prefab
                    .and_then(|p| world.get_resource::<WeaponLibrary>()?.facts.get(p).cloned());
                px = f.map_or(0.0, |f| f.size[0] / 2.0 * f.scale);
            }
            let m = px.min(1000.0) * DISPLAY_TO_SIM;
            with_state(world, e, |s| s.max_translation = Some(m));
            m
        }
    };
    let entity = match imp.target {
        Contacted::Limb(c, _) | Contacted::Collider(c) => Some(c),
        Contacted::Item(i) | Contacted::Structure(i) => Some(i),
        _ => None,
    };
    // A wall of a submarine the projectile is not in: joined to that
    // submarine's hull, it travels with it.
    let hull = match imp.target {
        Contacted::Structure(w) => world
            .get::<crate::sim::SubIndex>(w)
            .map(|s| s.0)
            .filter(|&s| body.space != Some(s))
            .and_then(|s| world.get_resource::<Physics>()?.0.submarine_body(s)),
        _ => None,
    };
    let (target, entity) = match hull {
        Some(h) => (h, None),
        None => (imp.body, entity),
    };
    let joint = {
        let Some(mut physics) = world.get_resource_mut::<Physics>() else {
            return;
        };
        let solver = physics.0.solver_mut();
        let _ = solver.set_linear_velocity(body.handle, Vec2::ZERO);
        let _ = solver.set_angular_velocity(body.handle, 0.0);
        let (Some(a), Some(b)) = (solver.body(target), solver.body(body.handle)) else {
            return;
        };
        let p = b.position();
        let axis = super::dir(b.angle());
        let anchor_a = a.local_point(p);
        let axis_a = a.local_vector(axis);
        let reference = b.angle() - a.angle();
        let kind = if def.prismatic {
            abyssal_physics::JointKindDef::Prismatic(abyssal_physics::PrismaticJointDef {
                local_anchor_a: anchor_a,
                local_anchor_b: Vec2::ZERO,
                local_axis_a: axis_a,
                reference_angle: reference,
                enable_limit: true,
                // `projectiles.md` §10: the limits are never set, so both
                // stay 0 and the slide is locked.
                lower_translation: 0.0,
                upper_translation: 0.0,
                enable_motor: true,
                max_motor_force: STICK_MOTOR_FORCE,
                motor_speed: 0.0,
            })
        } else {
            abyssal_physics::JointKindDef::Weld(abyssal_physics::WeldJointDef {
                local_anchor_a: anchor_a,
                local_anchor_b: Vec2::ZERO,
                reference_angle: reference,
                frequency_hz: 10.0,
                damping_ratio: 0.5,
                body_b_infinite_mass: false,
            })
        };
        let mut jd = abyssal_physics::JointDef::new(target, body.handle, kind);
        jd.breakpoint = def.joint_break_point;
        match solver.create_joint(&jd) {
            Ok(j) => j,
            Err(err) => {
                tracing::warn!("stick joint failed: {err}");
                return;
            }
        }
    };
    with_state(world, e, |s| {
        s.stick = Some(Stick {
            joint,
            target,
            entity,
            timer: def.stick_duration,
            prismatic: def.prismatic,
            max_translation,
        });
    });
    set_active(world, e, true);
}

/// Where a server says a projectile sticks (`net-client-simulation.md`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToldStick {
    /// The space it is in.
    pub space: Option<usize>,
    /// Where (sim, in that space).
    pub position: Vec2,
    /// The axis it is stuck along.
    pub axis: Vec2,
    /// The body it sticks to, and what that is.
    pub target: Option<(BodyHandle, Contacted)>,
}

/// A projectile sticks to something, or to nothing, because a server says so.
pub(crate) fn told_stuck(world: &mut World, e: Entity, stuck: Option<ToldStick>) {
    let Some(at) = stuck else {
        unstick(world, e);
        return;
    };
    let Some((def, _)) = def_of(world, e) else {
        return;
    };
    if let Some(st) = state(world, e).and_then(|s| s.stick) {
        if at.target.is_some_and(|(body, _)| body == st.target) {
            return;
        }
        unstick_joint(world, st.joint);
        with_state(world, e, |s| s.stick = None);
    }
    let angle = at.axis.y.atan2(at.axis.x);
    let Some(own) = ensure_body(world, e, at.space, at.position, angle) else {
        return;
    };
    if let Some((body, target)) = at.target {
        let hit = Impact {
            body,
            fixture: None,
            target,
            velocity: Vec2::ZERO,
            position: at.position,
        };
        stick_to(world, e, &def, &hit);
    } else if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        // Nothing here to stick to: it rests where it is.
        let _ = physics
            .0
            .solver_mut()
            .set_linear_velocity(own.handle, Vec2::ZERO);
    }
}

/// Removes a stick joint if it still exists.
pub(crate) fn unstick_joint(world: &mut World, joint: JointHandle) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        if solver.joint(joint).is_some() {
            let _ = solver.destroy_joint(joint);
        }
    }
}

/// The stuck update (§10).
fn update_stick(world: &mut World, e: Entity) {
    let Some(st) = state(world, e).and_then(|s| s.stick) else {
        return;
    };
    if st.timer > 0.0 {
        with_state(world, e, |s| {
            if let Some(x) = s.stick.as_mut() {
                x.timer -= DT;
            }
        });
        return;
    }
    // A limb that went through an opening takes the projectile along.
    if let Some(sub) = st
        .entity
        .and_then(|c| world.get::<Ragdoll>(c))
        .map(|r| r.sub)
        && world
            .get::<Weapon>(e)
            .and_then(|w| w.body)
            .is_some_and(|b| b.space != sub)
    {
        move_to_space(world, e, sub);
    }
    let target_removed = match st.entity {
        Some(t) => {
            world.get_entity(t).is_err() || world.get::<Character>(t).is_some_and(|c| c.removed)
        }
        None => false,
    };
    let (broken, slid) = world
        .get_resource::<Physics>()
        .map(|p| {
            let solver = p.0.solver();
            match solver.joint(st.joint) {
                Some(j) => {
                    let t = solver.prismatic_joint_translation(st.joint).unwrap_or(0.0);
                    (
                        !j.is_enabled(),
                        st.prismatic && t.abs() > st.max_translation,
                    )
                }
                None => (true, false),
            }
        })
        .unwrap_or((true, false));
    if target_removed || broken || slid {
        unstick(world, e);
    }
}

/// §10 Unstick.
fn unstick(world: &mut World, e: Entity) {
    if let Some(st) = state(world, e).and_then(|s| s.stick) {
        unstick_joint(world, st.joint);
        with_state(world, e, |s| s.stick = None);
        // Unsticking snaps a rope (`ropes.md` §7.2).
        crate::sim::ropes::snap(world, e);
        let bullet = world
            .get::<Weapon>(e)
            .and_then(|w| w.body)
            .and_then(|b| {
                world
                    .get_resource::<Physics>()?
                    .0
                    .solver()
                    .body(b.handle)
                    .map(|x| x.is_bullet())
            })
            .unwrap_or(false);
        if !bullet {
            set_active(world, e, false);
            if state(world, e).is_some_and(|s| s.deactivation.is_some()) {
                set_projectile_collisions(world, e, false);
            }
        }
    }
}

/// The item was put into an inventory: a stuck or flying projectile comes
/// loose and its own body goes away (§10: dropping by a character unsticks,
/// and an item is dropped from where it was before it is put anywhere).
pub(crate) fn picked_up(world: &mut World, e: Entity) {
    let Some(w) = world.get::<Weapon>(e) else {
        return;
    };
    if w.melee.is_some() {
        return;
    }
    let Some(body) = w.body else {
        return;
    };
    if w.projectile.is_some() {
        unstick(world, e);
        set_active(world, e, false);
        with_state(world, e, |s| {
            s.impacts.clear();
            s.deactivation = None;
            s.collisions = false;
            s.ignored.clear();
        });
    }
    super::spawn::destroy_body(world, body.handle);
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.body = None;
        if let Some(t) = w.throwable.as_mut() {
            t.in_flight = false;
            t.ignored.clear();
        }
    }
}

/// Damage range default (§3): the body's max extent in px (× scale).
pub fn default_damage_range(width: f32, height: f32, radius: f32, scale: f32) -> f32 {
    shape_extent(width * scale, height * scale, radius * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_factors() {
        // projectiles.md §16 item 4: max targets 3 → 0.6, 0.5, 0.4 with the
        // current hit counted.
        assert!((speed_factor(3, 1) - 0.6).abs() < 1e-6);
        assert!((speed_factor(3, 2) - 0.5).abs() < 1e-6);
        assert!((speed_factor(3, 3) - 0.4).abs() < 1e-6);
        // §8.6: railgun, 4 hits of 20 → 1.
        assert_eq!(speed_factor(20, 4), 1.0);
        // §8.5: coilgun bolt with one target → 0.4.
        assert!((speed_factor(1, 1) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn launch_speeds() {
        // §16 item 2: 80 → 60.8 for any mass; 20 → 20.
        assert!((launch_speed(80.0) - 60.8).abs() < 1e-4);
        assert_eq!(launch_speed(20.0), 20.0);
        assert_eq!(launch_speed(25.0), 25.0);
    }

    #[test]
    fn static_spread_angles() {
        // §16 item 7: 3 rays, spread 10 → −10°, 0°, +10°.
        let a: Vec<f32> = (0..3).map(|i| static_spread(i, 3, 10.0)).collect();
        assert!((a[0] - (-10f32).to_radians()).abs() < 1e-6);
        assert_eq!(a[1], 0.0);
        assert!((a[2] - 10f32.to_radians()).abs() < 1e-6);
        // Computed as radians(offset) × spread.
        assert_eq!(a[0], (-1.0f32).to_radians() * 10.0);
    }

    #[test]
    fn damage_range_default() {
        // §16 item 1: rectangle 85 × 5 px → 42.57 px.
        let r = default_damage_range(85.0, 5.0, 0.0, 1.0);
        assert!((r - 42.57).abs() < 0.01, "{r}");
        assert_eq!(default_damage_range(0.0, 0.0, 7.0, 1.0), 7.0);
    }
}
