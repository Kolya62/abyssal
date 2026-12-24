// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons: attacks, explosions, projectiles, handheld ranged and melee
//! weapons, throwables and turrets, plus the runtime item spawner they need.
//!
//! Rules: `docs/specs/attacks-and-explosions.md`, `docs/specs/projectiles.md`,
//! `docs/specs/handheld-weapons.md`, `docs/specs/turrets.md` (each has an
//! "Implementation status (Abyssal)" section listing what is done and what
//! is a hook).
//!
//! Design: every item whose prefab has a weapon component gets a
//! [`Weapon`] component with the per-component runtime state; the prefab
//! data lives once in the [`WeaponLibrary`]. Bodies the weapons create at
//! runtime (launched projectiles, swinging melee weapons, thrown items) are
//! owned by this module like ragdolls own theirs: the handles are kept in
//! [`OwnBody`] and [`WeaponBodies`], and the physics step runs the contact
//! filters of [`contacts`] next to the character handler. Item use goes
//! through [`item_use`]; status-effect actions the weapons need
//! (explosions, `<Use>`, `<Remove>`, `<SpawnItem>`) are routed here from the
//! effect hooks ([`effect_hook`]). What the client draws and plays is
//! reported as [`WeaponEvent`]s.
//!
//! Spaces: a body lives in the hidden space of a submarine (`Some(sub)`)
//! or in world space (`None`), like characters (`physics.md` §6.5).

pub mod attack;
pub mod auto_turret;
pub mod contacts;
pub mod explosion;
pub mod guide;
pub(crate) mod gunner;
pub mod hold;
pub mod item_use;
pub mod melee;
pub mod projectile;
pub mod ranged;
pub mod spawn;
pub mod throwable;
pub mod turret;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::repairable::ItemDurabilityDef;
use abyssal_content::prefabs::weapons::WeaponDefs;
use abyssal_content::prefabs::{BodyDef as ItemBodySpec, MapPrefabs};
use abyssal_content::status_effects::{StatusEffectDef, parse_status_effect};
use abyssal_core::random::{GameRng, MtRandom};
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::characters::health::LimbSound;
use super::effects::{EffectHook, HookKind};
use super::{EntityIndex, EntityOrder, GameId, ItemRef, Physics, Simulation, SubIndex, TickSet};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY};

/// One tick (s).
pub const DT: f32 = super::clock::STEP as f32;
/// Velocity cap of item bodies (m/s).
// Matches original behaviour: max velocity of physics bodies (`physics.md` §6.6).
pub const MAX_VELOCITY: f32 = 64.0;
/// Launch speed cap of physical projectiles: 0.95 × 64 (`projectiles.md` §2).
pub const MAX_LAUNCH_SPEED: f32 = 0.95 * MAX_VELOCITY;
/// Speed cap of a target after a projectile's impact impulse: 0.5 × 64.
pub const MAX_IMPACT_SPEED: f32 = 0.5 * MAX_VELOCITY;

/// An attack with its status effects compiled.
#[derive(Debug, Clone)]
pub struct CompiledAttack {
    /// The data.
    pub def: abyssal_content::prefabs::weapons::AttackDef,
    /// Its `<StatusEffect>` children.
    pub effects: Vec<Arc<StatusEffectDef>>,
    /// Base of the effect state keys (one key per effect).
    pub key_base: u64,
}

/// The weapon data of one item prefab.
#[derive(Debug)]
pub struct PrefabWeapons {
    /// Component data.
    pub defs: WeaponDefs,
    /// The projectile's attack.
    pub projectile_attack: Option<CompiledAttack>,
    /// The melee weapon's attack.
    pub melee_attack: Option<CompiledAttack>,
}

/// What the spawner and the damage rules need of every item prefab.
#[derive(Debug, Clone)]
pub struct PrefabFacts {
    /// Identifier.
    pub identifier: String,
    /// Tags (lower-case).
    pub tags: Vec<String>,
    /// Sprite size (unscaled px).
    pub size: [f32; 2],
    /// Prefab scale.
    pub scale: f32,
    /// `<Body>`.
    pub body: Option<ItemBodySpec>,
    /// Damage attributes.
    pub durability: ItemDurabilityDef,
    /// `damagedbycontaineditemexplosions`.
    pub damaged_by_contained_explosions: bool,
    /// The item is a door.
    pub door: bool,
    /// `fireproof`.
    pub fireproof: bool,
    /// The prefab may be flipped horizontally (held items mirror with the
    /// holder, `holdable.md` §5.1 step 7).
    pub can_flip_x: bool,
    /// The damage modifiers of its wearables per sprite
    /// (`character-health.md` §5.5.1).
    pub worn: Arc<Vec<super::characters::armour::WornModifiers>>,
    /// What each quality level adds (`<QualityStat>`).
    pub quality: Vec<abyssal_content::prefabs::repair_tool::QualityStat>,
    /// The blow of an engine's propeller (`engine-steering.md` §4.5).
    pub propeller: Option<Arc<CompiledAttack>>,
    /// Status effects of its custom interface, per element
    /// (`signal-components.md` §25.3).
    pub interface: Arc<Vec<Vec<Arc<StatusEffectDef>>>>,
}

/// Prefab data of the weapons, by item prefab index.
#[derive(Resource, Debug)]
pub struct WeaponLibrary {
    /// Weapon components; `None` for prefabs without any.
    pub prefabs: Vec<Option<Arc<PrefabWeapons>>>,
    /// Spawn and damage facts of every prefab.
    pub facts: Vec<PrefabFacts>,
    /// Lower-case identifier → prefab index.
    pub by_identifier: HashMap<String, usize>,
    /// The spread pool (`random.md` §6.2): 256 floats in [−0.5, 0.5).
    pub spread_pool: Vec<f32>,
}

impl WeaponLibrary {
    /// The weapon data of a prefab.
    pub fn weapons(&self, prefab: usize) -> Option<&Arc<PrefabWeapons>> {
        self.prefabs.get(prefab)?.as_ref()
    }

    /// The pool value at `index` (modulo 256).
    pub fn spread(&self, index: u8) -> f32 {
        self.spread_pool
            .get(usize::from(index))
            .copied()
            .unwrap_or(0.0)
    }
}

/// What an item's quality adds to a stat of its (0 without quality): the
/// value of the prefab's `<QualityStat>` times the level.
pub(crate) fn quality_modifier(world: &World, item: Entity, stat: &str) -> f32 {
    let level = world
        .get::<crate::sim::fabricators::run::ItemQuality>(item)
        .map_or(0, |q| q.0.clamp(0, 3));
    if level == 0 {
        return 0.0;
    }
    let value = world
        .get::<ItemRef>(item)
        .and_then(|r| world.get_resource::<WeaponLibrary>()?.facts.get(r.prefab))
        .and_then(|f| f.quality.iter().find(|q| q.stat.eq_ignore_ascii_case(stat)))
        .map_or(0.0, |q| q.value);
    value * level as f32
}

/// The spread pool: an `MtRandom` seeded 0, 256 × (float(NextDouble) −
/// 0.5) with the subtraction in single precision (`random.md` §6.2).
pub fn spread_pool() -> Vec<f32> {
    let mut rng = MtRandom::from_u32(0);
    (0..256).map(|_| rng.next_double() as f32 - 0.5).collect()
}

/// The global spread counter (`projectiles.md` §3): every projectile
/// component takes its value at construction and increments it (wrapping).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct SpreadCounter(pub u8);

/// A body created by the weapons at runtime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OwnBody {
    /// The body.
    pub handle: BodyHandle,
    /// Its space: a submarine's hidden space, or world space.
    pub space: Option<usize>,
}

/// Bodies owned by the weapons, by handle (contact filters look up their
/// item here).
#[derive(Resource, Debug, Default)]
pub struct WeaponBodies(pub HashMap<BodyHandle, Entity>);

/// The runtime state of an item's weapon components.
#[derive(Component, Debug, Clone)]
pub struct Weapon {
    /// Prefab index.
    pub prefab: usize,
    /// Prefab data.
    pub defs: Arc<PrefabWeapons>,
    /// `RangedWeapon` state.
    pub ranged: Option<ranged::RangedState>,
    /// `MeleeWeapon` state.
    pub melee: Option<melee::MeleeState>,
    /// `Throwable` state.
    pub throwable: Option<throwable::ThrowState>,
    /// `Projectile` state.
    pub projectile: Option<projectile::ProjectileState>,
    /// `Turret` state.
    pub turret: Option<turret::TurretState>,
    /// Holding state (who holds it, equip timer, last pose).
    pub hold: hold::HoldState,
    /// A body this module created for the item.
    pub body: Option<OwnBody>,
}

impl Weapon {
    /// Fresh state for an item of `prefab` (the projectile takes the next
    /// spread index).
    pub fn new(prefab: usize, defs: Arc<PrefabWeapons>, counter: &mut SpreadCounter) -> Self {
        let projectile = defs.defs.projectile.as_ref().map(|_| {
            let index = counter.0;
            counter.0 = counter.0.wrapping_add(1);
            projectile::ProjectileState::new(index)
        });
        Self {
            prefab,
            ranged: defs
                .defs
                .ranged
                .as_ref()
                .map(|_| ranged::RangedState::default()),
            melee: defs
                .defs
                .melee
                .as_ref()
                .map(|_| melee::MeleeState::default()),
            throwable: defs
                .defs
                .throwable
                .as_ref()
                .map(|_| throwable::ThrowState::default()),
            turret: defs.defs.turret.as_ref().map(turret::TurretState::new),
            projectile,
            hold: hold::HoldState::default(),
            body: None,
            defs,
        }
    }
}

/// What happened this tick, for the client (particles, sounds, drawing).
#[derive(Debug, Clone, PartialEq)]
pub enum WeaponEvent {
    /// A weapon fired (`OnUse` sound and muzzle particles of the component).
    Fired {
        /// The weapon item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index (ranged weapon or turret).
        component: usize,
        /// World position of the barrel (px). Turrets: the firing point
        /// moved to the barrel's pose at the end of the tick, where it is
        /// drawn (`turrets.md` §13; the projectile left from the launch-time
        /// point).
        position: [f32; 2],
        /// Firing angle (rad, counter-clockwise, Y up); turrets: at the end
        /// of the tick, like `position`.
        angle: f32,
    },
    /// A hitscan ray (tracer particles of the projectile's emitters).
    Tracer {
        /// The projectile's prefab.
        prefab: usize,
        /// Ray start (world px).
        start: [f32; 2],
        /// Visual end (world px).
        end: [f32; 2],
        /// Angle (rad).
        angle: f32,
    },
    /// A physical projectile was launched.
    Launched {
        /// The projectile item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// World position (px).
        position: [f32; 2],
        /// Angle (rad).
        angle: f32,
    },
    /// A projectile or melee weapon hit something.
    Impact {
        /// The projectile or weapon item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// World position (px).
        position: [f32; 2],
        /// What was hit.
        target: attack::HitKind,
        /// Damage dealt.
        damage: f32,
        /// Character hits: the limb damage sound (`world-audio.md` §8.5).
        limb_sound: Option<LimbSound>,
        /// The character credited for the hit (the melee user or the
        /// projectile's shooter): the item health bar is shown to it
        /// (`character-hud.md` §10.4).
        user: Option<EntityId>,
    },
    /// An explosion (client particles, flash, camera shake).
    Exploded(explosion::ExplosionEvent),
    /// A limb was hurt by a monster's attack or an explosion that plays
    /// damage sounds (`world-audio.md` §8.5).
    LimbSound {
        /// World position (px).
        position: [f32; 2],
        /// What is heard.
        sound: LimbSound,
    },
    /// An explosion hurt a character's head: its ears ring.
    Tinnitus {
        /// The character.
        character: EntityId,
        /// How loud (0–1).
        volume: f32,
    },
    /// A melee swing started.
    Swing {
        /// The weapon item.
        item: EntityId,
        /// The user.
        user: EntityId,
    },
    /// A throwable left the hand.
    Thrown {
        /// The item.
        item: EntityId,
        /// The thrower.
        thrower: EntityId,
    },
    /// A turret refused a launch attempt (`turret-hud.md` §8.1: the
    /// client's low-power, no-ammo and broken-loader flashes).
    LaunchRefused {
        /// The turret.
        item: EntityId,
        /// The character passed to the attempt (a periscope's user), if
        /// any.
        user: Option<EntityId>,
        /// Why.
        kind: LaunchRefusal,
    },
    /// The rules or the user's talents do not allow another item of this
    /// kind there (`holdable.md` §8.2).
    AttachRefused {
        /// The character.
        user: EntityId,
        /// How many are attached.
        attached: i32,
        /// How many may be (by talents 0: it takes training).
        limit: i32,
        /// Where; `None`: the submarine is another team's.
        bounds: Option<hold::attach::Bounds>,
    },
}

/// Why a turret refused to launch (`turrets.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchRefusal {
    /// The directly wired batteries cannot cover a shot (§7.1).
    LowPower,
    /// No projectile, or the loaders miss required items (§7.2);
    /// `loader_broken`: a linked loader with condition ≤ 0 was met in this
    /// iteration's loader search.
    NoAmmo {
        /// A broken loader was met.
        loader_broken: bool,
    },
}

/// The event outbox (drained by [`Simulation::take_weapon_events`]).
#[derive(Resource, Debug, Default)]
pub struct WeaponEvents(pub Vec<WeaponEvent>);

impl WeaponEvents {
    fn push(&mut self, e: WeaponEvent) {
        self.0.push(e);
        // Bound the backlog when nobody drains it.
        if self.0.len() > 4096 {
            self.0.drain(..2048);
        }
    }
}

/// Pushes a client event.
pub(crate) fn event(world: &mut World, e: WeaponEvent) {
    if let Some(mut out) = world.get_resource_mut::<WeaponEvents>() {
        out.push(e);
    }
}

/// Queued removals and spawns (`game-loop.md` §3.7: processed in
/// `TickSet::SpawnQueue`).
#[derive(Resource, Debug, Default)]
pub struct SpawnQueue {
    /// Items to remove and the seconds left before they go.
    pub removals: Vec<(Entity, f32)>,
    /// Item spawns requested by status effects.
    pub spawns: Vec<spawn::SpawnRequest>,
}

/// Builds the weapon library and gives every loaded item with weapon
/// components its [`Weapon`]. Runs after the effects exist.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    world.insert_resource(gunner::ItemTargets::new(prefabs));
    let mut lib = WeaponLibrary {
        prefabs: Vec::with_capacity(prefabs.items.len()),
        facts: Vec::with_capacity(prefabs.items.len()),
        by_identifier: HashMap::default(),
        spread_pool: spread_pool(),
    };
    for (index, p) in prefabs.items.iter().enumerate() {
        lib.by_identifier
            .entry(p.identifier.to_lowercase())
            .or_insert(index);
        let attr = |name: &str| {
            p.attributes
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        };
        lib.facts.push(PrefabFacts {
            identifier: p.identifier.clone(),
            tags: p.tags.iter().map(|t| t.to_lowercase()).collect(),
            size: p.size,
            scale: p.scale,
            body: p.body.clone(),
            durability: ItemDurabilityDef::from_prefab(p),
            damaged_by_contained_explosions: attr("damagedbycontaineditemexplosions")
                .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
                == Some(true),
            door: p.door.is_some(),
            fireproof: p.fireproof,
            can_flip_x: p.can_flip[0],
            worn: Arc::new(worn_modifiers(p)),
            quality: abyssal_content::prefabs::repair_tool::quality_stats(&p.components),
            propeller: super::machines::propeller::attack_of(p, index),
            interface: Arc::default(),
        });
    }
    let mut errors = 0usize;
    let mut compiled = Vec::with_capacity(prefabs.items.len());
    {
        let ctx = LibraryContext(&lib);
        for (index, p) in prefabs.items.iter().enumerate() {
            let defs = WeaponDefs::parse(p);
            // Plain holdables (tools, extinguishers, flashlights) get the
            // holding state too, so every held item has a pose.
            if defs.is_empty() && defs.holdables.is_empty() {
                compiled.push(None);
                continue;
            }
            for e in &defs.errors {
                errors += 1;
                tracing::debug!("weapons of item \"{}\": {e}", p.identifier);
            }
            // Damage range default (projectiles.md §3, handheld §4.1): the
            // body's max extent in px; melee weapons 10 px without a body.
            let extent = p
                .body
                .as_ref()
                .map(|b| projectile::default_damage_range(b.width, b.height, b.radius, p.scale));
            let compile = |a: &abyssal_content::prefabs::weapons::AttackDef,
                           kind: u64,
                           fallback: f32| {
                let effects = a
                    .status_effects
                    .iter()
                    .map(|el| {
                        let (def, issues) = parse_status_effect(el, &ctx, false);
                        for e in issues.errors {
                            tracing::debug!("attack status effect of \"{}\": {e}", p.identifier);
                        }
                        Arc::new(def)
                    })
                    .collect();
                let mut def = a.clone();
                if def.damage_range <= 0.0 {
                    def.damage_range = extent.unwrap_or(fallback);
                }
                CompiledAttack {
                    def,
                    effects,
                    key_base: (index as u64) << 24 | kind << 16,
                }
            };
            let projectile_attack = defs
                .projectile
                .as_ref()
                .and_then(|pr| pr.attack.as_ref())
                .map(|a| compile(a, 1, 0.0));
            let melee_attack = defs
                .melee
                .as_ref()
                .and_then(|m| m.attack.as_ref())
                .map(|a| compile(a, 2, 10.0));
            compiled.push(Some(Arc::new(PrefabWeapons {
                defs,
                projectile_attack,
                melee_attack,
            })));
        }
    }
    lib.prefabs = compiled;
    let interfaces: Vec<_> = prefabs
        .items
        .iter()
        .map(|p| super::signals::interface_effects::parse(p, &LibraryContext(&lib)))
        .collect();
    for (facts, list) in lib.facts.iter_mut().zip(interfaces) {
        facts.interface = Arc::new(list);
    }
    if errors > 0 {
        tracing::warn!("{errors} weapon load errors in item prefabs (see debug log)");
    }
    let mut counter = SpreadCounter::default();
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
            continue;
        };
        if let Some(Some(defs)) = lib.prefabs.get(prefab) {
            let w = Weapon::new(prefab, defs.clone(), &mut counter);
            world.entity_mut(e).insert(w);
            guide::mark(world, e, &defs.defs);
            projectile::created(world, e);
        }
    }
    turret::map_loaded(world, records, prefabs);
    world.insert_resource(lib);
    world.insert_resource(counter);
    world.insert_resource(WeaponBodies::default());
    world.insert_resource(WeaponEvents::default());
    world.insert_resource(SpawnQueue::default());
    world.insert_resource(explosion::ExplosionDepth::default());
    world.insert_resource(hold::HoldQueue::default());
}

/// The worn modifiers of a prefab: each wearable with modifiers, once per
/// sprite with a limb type.
fn worn_modifiers(
    p: &abyssal_content::prefabs::ItemPrefab,
) -> Vec<super::characters::armour::WornModifiers> {
    let mut out = Vec::new();
    for w in &p.wearables {
        if w.damage_modifiers.is_empty() {
            continue;
        }
        let mods = Arc::new(w.damage_modifiers.iter().cloned().map(Arc::new).collect());
        for s in &w.sprites {
            if let Some(limb) = s.limb {
                out.push(super::characters::armour::WornModifiers {
                    component: w.component,
                    limb,
                    depth: s.sprite.depth,
                    modifiers: Arc::clone(&mods),
                });
            }
        }
    }
    out
}

/// Registers the weapon systems: the handheld weapons and projectiles in
/// the item stage, the spawn queue, the held poses after the step, and the
/// turret shots' client poses at the very end of the tick (after deferred
/// signals, which may fire turrets too).
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems((
        update_weapons.in_set(TickSet::Items),
        process_spawn_queue.in_set(TickSet::SpawnQueue),
        (hold::place_held_items, super::item_bodies::follow_flights)
            .chain()
            .in_set(TickSet::PostPhysics),
        turret::anchor_shots
            .in_set(TickSet::Deferred)
            .after(super::signals::run_deferred),
    ));
}

/// The weapon part of the item stage: every item with a [`Weapon`] in list
/// order (ranged and melee reload, throwables, projectiles: impacts,
/// deactivation, sticking). Turrets update in the item loop
/// ([`super::items`]).
fn update_weapons(world: &mut World) {
    let armed: Vec<Entity> = {
        let order = world.resource::<EntityOrder>();
        super::having::having::<Weapon>(world, &order.items).collect()
    };
    for e in armed {
        // Most of them lie in cabinets or hang on a wall.
        if world.get::<Weapon>(e).is_none() || at_rest(world, e) {
            continue;
        }
        hold::sync_holder(world, e);
        hold::sync_active(world, e);
        hold::update(world, e);
        ranged::update(world, e);
        melee::update(world, e);
        throwable::update(world, e);
        // Rope and projectile in their activation order (`ropes.md` §1):
        // a rope activated first sees the previous tick's sticking.
        if super::ropes::rope_first(world, e) {
            super::ropes::update(world, e);
            projectile::update(world, e);
        } else {
            projectile::update(world, e);
            super::ropes::update(world, e);
        }
        turret::update(world, e);
    }
}

/// Something holdable that no character has and that does nothing:
/// every step of [`update_weapons`] would leave it as it is.
fn at_rest(world: &World, e: Entity) -> bool {
    let Some(w) = world.get::<Weapon>(e) else {
        return false;
    };
    let defs = &w.defs.defs;
    let still = w.turret.is_none()
        && defs.turret.is_none()
        && w.body.is_none()
        && w.hold.holder.is_none()
        && !w.hold.active
        && w.hold.pose.is_none()
        && w.melee.as_ref().is_none_or(|m| !m.swinging)
        && w.throwable.as_ref().is_none_or(|t| !t.in_flight)
        && w.projectile
            .as_ref()
            .is_none_or(|p| !p.active && p.impacts.is_empty())
        && w.ranged.as_ref().is_none_or(|r| {
            let charge = defs.ranged.as_ref().map_or(0.0, |d| d.max_charge_time);
            r.at_rest(charge)
        });
    still
        && gid(world, e).is_some_and(|id| {
            world
                .get_resource::<crate::sim::inventory::Inventories>()
                .is_some_and(|s| {
                    // Outside every inventory it would let go of the rope of
                    // its last shot (`ropes.md` §7.2).
                    s.container_of(id).is_some()
                        || (s.parent(id).is_none()
                            && w.ranged.is_none_or(|r| r.last_projectile.is_none()))
                })
        })
        && world.get::<super::ropes::Rope>(e).is_none_or(|r| !r.active)
}

/// `TickSet::SpawnQueue`: due removals, then queued spawns.
fn process_spawn_queue(world: &mut World) {
    let (due, spawns) = {
        let Some(mut q) = world.get_resource_mut::<SpawnQueue>() else {
            return;
        };
        let mut due = Vec::new();
        q.removals.retain_mut(|(e, t)| {
            *t -= DT;
            if *t <= 0.0 {
                due.push(*e);
                false
            } else {
                true
            }
        });
        (due, std::mem::take(&mut q.spawns))
    };
    for e in due {
        spawn::remove_item(world, e);
    }
    for s in spawns {
        spawn::spawn_requested(world, &s);
    }
    // Characters come and go after the items.
    super::spawner::process(world);
}

/// Queues an item for removal after `delay` seconds (0 = this tick's spawn
/// queue stage).
pub(crate) fn queue_removal(world: &mut World, e: Entity, delay: f32) {
    if let Some(mut q) = world.get_resource_mut::<SpawnQueue>()
        && !q.removals.iter().any(|(x, _)| *x == e)
    {
        q.removals.push((e, delay));
    }
}

/// The effect actions weapons carry out (`status-effects.md` §11.1, §11.3,
/// §11.4, §10.1), called right after the hook was recorded.
pub(crate) fn effect_hook(world: &mut World, hook: &EffectHook) {
    if !world.contains_resource::<WeaponLibrary>() {
        return;
    }
    match &hook.kind {
        HookKind::Explosion(n) => {
            explosion::from_effect(world, hook, *n);
        }
        HookKind::Use {
            items,
            use_target,
            dt,
        } => {
            for t in items {
                if let super::effects::Target::Item(item) = *t {
                    item_use::use_by_effect(world, item, *use_target, *dt, &hook.effect);
                }
            }
        }
        HookKind::SeverLimbs(t) => {
            super::characters::sever::from_effect(world, *t, &hook.effect, hook.user);
        }
        HookKind::RemoveItem(super::effects::Target::Item(item)) => {
            queue_removal(world, *item, 0.0);
        }
        HookKind::SpawnItem {
            entry,
            count,
            target,
        } => {
            spawn::queue_effect_spawn(world, hook, *entry, *count, *target);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Spaces and positions
// ---------------------------------------------------------------------------

/// The hidden → world offset of a space in px (0 for world space).
pub fn space_offset(world: &World, space: Option<usize>) -> [f32; 2] {
    let Some(s) = space else {
        return [0.0; 2];
    };
    let physics = world.get_resource::<Physics>();
    let w = physics
        .and_then(|p| p.0.submarine_world_position(s))
        .or_else(|| {
            world
                .get_resource::<super::SubFrames>()
                .and_then(|f| f.world.get(s).copied())
        })
        .unwrap_or([0.0; 2]);
    let h = physics
        .and_then(|p| p.0.hidden_position(s))
        .or_else(|| {
            world
                .get_resource::<super::SubFrames>()
                .and_then(|f| f.hidden.get(s).copied())
        })
        .unwrap_or([0.0; 2]);
    [w[0] - h[0], w[1] - h[1]]
}

/// A sim-unit point in `space` → world px.
pub fn to_world(world: &World, space: Option<usize>, p: Vec2) -> [f32; 2] {
    let o = space_offset(world, space);
    [p.x * SIM_TO_DISPLAY + o[0], p.y * SIM_TO_DISPLAY + o[1]]
}

/// A world px point → sim units in `space`.
pub fn to_space(world: &World, space: Option<usize>, p: [f32; 2]) -> Vec2 {
    let o = space_offset(world, space);
    Vec2::new(
        (p[0] - o[0]) * DISPLAY_TO_SIM,
        (p[1] - o[1]) * DISPLAY_TO_SIM,
    )
}

/// The world position of an item (its own body, its holder's pose, its
/// physics-scene body, its contained pose or its rect).
pub fn item_world_position(world: &World, e: Entity) -> [f32; 2] {
    if let Some(w) = world.get::<Weapon>(e)
        && let Some(b) = w.body
        && let Some(p) = world
            .get_resource::<Physics>()
            .and_then(|p| p.0.solver().body(b.handle).map(|b| b.position()))
    {
        return to_world(world, b.space, p);
    }
    if let Some(w) = world.get::<Weapon>(e)
        && let Some(pose) = w.hold.pose
    {
        return to_world(world, pose.space, pose.position);
    }
    super::effects::item_world_position(world, e)
}

/// The pose of an item that flies, or sticks in something, with a body of
/// its own (not a swinging melee weapon, which its holder places): position
/// in the frame of the item's submarine (px) and body angle.
pub(crate) fn own_body_pose(world: &World, e: Entity) -> Option<([f32; 2], f32)> {
    let w = world.get::<Weapon>(e)?;
    let b = w.body.filter(|_| w.melee.is_none())?;
    let physics = &world.get_resource::<Physics>()?.0;
    let body = physics.solver().body(b.handle)?;
    let p = body.position();
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let origin = if sub == b.space {
        match sub {
            Some(s) => physics.hidden_position(s)?,
            None => [0.0; 2],
        }
    } else {
        let (to, from) = (
            sub.map_or([0.0; 2], |s| sub_origin(world, s)),
            space_offset(world, b.space),
        );
        [to[0] - from[0], to[1] - from[1]]
    };
    Some((
        [
            p.x * SIM_TO_DISPLAY - origin[0],
            p.y * SIM_TO_DISPLAY - origin[1],
        ],
        body.angle(),
    ))
}

/// World position of a submarine's local origin (px): its body, else its
/// load position.
pub fn sub_origin(world: &World, sub: usize) -> [f32; 2] {
    world
        .get_resource::<Physics>()
        .and_then(|p| p.0.submarine_world_position(sub))
        .or_else(|| {
            world
                .get_resource::<super::SubFrames>()
                .and_then(|f| f.world.get(sub).copied())
        })
        .unwrap_or([0.0; 2])
}

/// An item's scale: its placement, else its prefab's.
pub fn item_scale(world: &World, e: Entity) -> f32 {
    let placed = gid(world, e).and_then(|id| {
        world
            .get_resource::<crate::sim::inventory::Placements>()?
            .0
            .get(&id)
            .map(|p| p.scale)
    });
    placed
        .or_else(|| {
            let prefab = world.get::<ItemRef>(e)?.prefab;
            world
                .get_resource::<WeaponLibrary>()?
                .facts
                .get(prefab)
                .map(|f| f.scale)
        })
        .unwrap_or(1.0)
}

/// Lookups for status effects compiled at runtime (attack and explosion
/// effects): item prefabs from the library; affliction names are resolved
/// when applied.
pub(crate) struct LibraryContext<'a>(pub &'a WeaponLibrary);

impl abyssal_content::status_effects::EffectLoadContext for LibraryContext<'_> {
    fn affliction(&self, identifier: &str) -> Option<String> {
        Some(identifier.to_lowercase())
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        Some(name.to_lowercase())
    }
    fn affliction_key_known(&self, _: &str) -> bool {
        true
    }
    fn item_prefab(&self, identifier: &str) -> bool {
        self.0
            .by_identifier
            .contains_key(&identifier.to_lowercase())
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        let n = name.to_lowercase();
        self.0
            .facts
            .iter()
            .find(|f| f.identifier.eq_ignore_ascii_case(&n) || f.tags.contains(&n))
            .map(|f| f.identifier.to_lowercase())
    }
}

/// Unit vector of an angle.
pub fn dir(angle: f32) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}

/// `v` × `k`.
pub fn scale(v: Vec2, k: f32) -> Vec2 {
    Vec2::new(v.x * k, v.y * k)
}

/// `v` rotated by `angle`.
pub fn rotate(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// The game id of an entity.
pub(crate) fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world
        .get::<GameId>(e)
        .map(|g| g.0)
        .or_else(|| world.get::<super::characters::Character>(e).map(|c| c.id))
}

/// The entity of a game id.
pub(crate) fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// Degree of success (`turrets.md` §5.1): mean over the component's
/// required skills of (skill − level), then (mean + 100) ÷ 200, not
/// clamped; 1 without required skills. Skills are read from the repair
/// character's effective skill levels (`character-info.md` §4.5).
pub fn degree_of_success(
    world: &World,
    item: Entity,
    component: usize,
    user: Option<Entity>,
) -> f32 {
    let skills = world
        .get::<super::interaction::ItemInteract>(item)
        .and_then(|ii| ii.components.get(component))
        .map(|c| c.skills.clone())
        .unwrap_or_default();
    if skills.is_empty() {
        return 1.0;
    }
    let level = |id: &str| user.map_or(0.0, |u| super::info::skill_level(world, u, id));
    let sum: f32 = skills.iter().map(|s| level(&s.identifier) - s.level).sum();
    let mean = sum / skills.len() as f32;
    (mean + 100.0) / 200.0
}

impl Simulation {
    /// The weapon events since the last call (client: particles, sounds).
    pub fn take_weapon_events(&mut self) -> Vec<WeaponEvent> {
        self.world_mut()
            .get_resource_mut::<WeaponEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// The index of an item prefab by identifier (case-insensitive).
    pub fn prefab_index(&self, identifier: &str) -> Option<usize> {
        self.world()
            .get_resource::<WeaponLibrary>()?
            .by_identifier
            .get(&identifier.to_lowercase())
            .copied()
    }

    /// Creates an item of `identifier` in the `index`-th container of an
    /// item (rounds into a gun, ammo into a loader).
    pub fn spawn_item_in_container(
        &mut self,
        container: EntityId,
        index: usize,
        identifier: &str,
    ) -> Option<EntityId> {
        let prefab = self.prefab_index(identifier)?;
        let e = spawn::spawn_item(
            self.world_mut(),
            prefab,
            spawn::Place::Container(container, index),
        )?;
        gid(self.world(), e)
    }

    /// Creates a loose item of `identifier` at a world point (in submarine
    /// `sub`'s frame); no physics body (see `spawn`).
    pub fn spawn_item_at(
        &mut self,
        identifier: &str,
        position: [f32; 2],
        sub: Option<usize>,
    ) -> Option<EntityId> {
        let prefab = self.prefab_index(identifier)?;
        let e = spawn::spawn_item(
            self.world_mut(),
            prefab,
            spawn::Place::World { position, sub },
        )?;
        gid(self.world(), e)
    }

    /// Removes an item from the game (its contents are dropped).
    pub fn remove_item(&mut self, item: EntityId) -> bool {
        let Some(e) = entity_of(self.world(), item) else {
            return false;
        };
        spawn::remove_item(self.world_mut(), e);
        true
    }

    /// A turret's barrel rotation and target (rad), reload and charge.
    pub fn turret_state(&self, item: EntityId) -> Option<turret::TurretState> {
        let e = entity_of(self.world(), item)?;
        self.world().get::<Weapon>(e)?.turret.clone()
    }

    /// The aim of a held ranged weapon: barrel, rotation, spread and
    /// reload (the crosshair, `character-hud.md` §13.3).
    pub fn ranged_aim(&self, item: EntityId) -> Option<ranged::RangedAim> {
        let e = entity_of(self.world(), item)?;
        ranged::aim(self.world(), e)
    }

    /// The reload timer of a held ranged weapon (s).
    pub fn ranged_reload(&self, item: EntityId) -> Option<f32> {
        let e = entity_of(self.world(), item)?;
        self.world()
            .get::<Weapon>(e)?
            .ranged
            .map(|r| r.reload_timer)
    }

    /// Flying and stuck projectiles with a body: item id, prefab, world
    /// position (px) and angle (rad), for drawing.
    pub fn projectiles(&self) -> Vec<(EntityId, usize, [f32; 2], f32)> {
        let world = self.world();
        let Some(physics) = world.get_resource::<Physics>() else {
            return Vec::new();
        };
        let order = world.resource::<EntityOrder>();
        crate::sim::having::having::<Weapon>(world, &order.items)
            .filter_map(|e| {
                let w = world.get::<Weapon>(e)?;
                let b = w.body?;
                let body = physics.0.solver().body(b.handle)?;
                if !body.is_enabled() || w.melee.is_some() {
                    return None;
                }
                Some((
                    gid(world, e)?,
                    w.prefab,
                    to_world(world, b.space, body.position()),
                    body.angle(),
                ))
            })
            .collect()
    }

    /// Detonates an explosion element (XML `<Explosion …>`) at a world
    /// point (tests and debug tools); content errors are logged.
    pub fn explode_at(
        &mut self,
        xml: &str,
        position: [f32; 2],
        attacker: Option<EntityId>,
    ) -> bool {
        let Ok(doc) = abyssal_xml::Document::parse(xml) else {
            return false;
        };
        let mut errors = Vec::new();
        let def = abyssal_content::prefabs::weapons::ExplosionDef::parse(&doc.root, &mut errors);
        for e in errors {
            tracing::warn!("explosion: {e}");
        }
        let attacker = attacker.and_then(|a| entity_of(self.world(), a));
        explosion::explode(
            self.world_mut(),
            &explosion::Explosion {
                def: &def,
                effects: &[],
                position,
                source: None,
                attacker,
                ignored_cover: None,
                ignored_subs: &[],
                ignored_character: None,
            },
        );
        true
    }
}
