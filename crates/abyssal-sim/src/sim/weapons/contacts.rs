// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The contact filters of weapon bodies inside the physics step:
//! projectiles (§8.1–§8.2 of `projectiles.md`), swinging melee weapons
//! (§4.5 of `handheld-weapons.md`) and thrown items (§5.3: the thrower's
//! bodies are ignored).
//!
//! The filter runs with read access to the ECS world (the physics resource
//! is taken out of it for the step) and its own copy of every weapon
//! body's hit state; what it decides is written back after the step
//! ([`apply`]): queued impacts, grown hit sets, collisions to switch off,
//! dynamics to reset, severed limbs to push.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::weapons::ProjectileDef;
use abyssal_physics::{
    BodyHandle, ContactHandle, ContactImpulse, ContactListener, FixtureHandle, JointHandle,
    Manifold, Vec2, World as Solver,
};
use bevy_ecs::prelude::{Entity, World};

use super::melee::MeleeImpact;
use super::projectile::{Contacted, Impact, classify_in};
use super::{Weapon, WeaponBodies};
use crate::physics::category;
use crate::sim::ai::HumanAis;
use crate::sim::ai::hulls::friendly;
use crate::sim::ai::objective::Kind;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{Target, Value, props};
use crate::sim::info::team_of;
use crate::sim::interaction::ItemInteract;
use crate::sim::{ItemCondition, ItemRef, SubIndex};

/// Per-body state the filters read and grow during the step.
#[derive(Debug, Clone)]
enum Watched {
    Projectile {
        def: Box<ProjectileDef>,
        prefab: usize,
        hits: Vec<BodyHandle>,
        characters: i32,
        structures: i32,
        ignored: Vec<BodyHandle>,
        user: Option<Entity>,
        /// The submarine the launcher is in.
        launcher_sub: Option<usize>,
        launch: Option<([f32; 2], Option<usize>)>,
        space: Option<usize>,
        active_category: bool,
        original_none: bool,
    },
    Melee {
        user: Option<Entity>,
        allow_multiple: bool,
        only_characters: bool,
        characters: Vec<Entity>,
        structures: Vec<Entity>,
        items: Vec<Entity>,
        aim_source: Option<Vec2>,
        /// A fighting bot's enemy: it hits no team mate on the way.
        enemy: Option<Entity>,
    },
    Thrown {
        ignored: Vec<BodyHandle>,
    },
}

/// The weapons' side of one physics step.
pub(crate) struct WeaponContacts<'w> {
    world: &'w World,
    /// Submarine bodies (the physics resource is out of the world during
    /// the step).
    sub_bodies: HashMap<BodyHandle, usize>,
    /// Hidden → world offsets (px) by submarine.
    offsets: Vec<[f32; 2]>,
    watched: HashMap<BodyHandle, (Entity, Watched)>,
    /// Impacts per projectile.
    impacts: Vec<(Entity, Impact)>,
    /// Melee impacts.
    melee: Vec<(Entity, MeleeImpact)>,
    /// Projectiles whose collisions go off after the step.
    disable: Vec<Entity>,
    /// Projectiles whose dynamics are reset (remove on hit).
    reset: Vec<Entity>,
    /// Severed limbs to push: body, impulse, point.
    pushes: Vec<(BodyHandle, Vec2, Vec2)>,
    /// Users that were removed (cleared).
    clear_user: Vec<Entity>,
}

impl<'w> WeaponContacts<'w> {
    /// Copies the state of every enabled weapon body.
    pub(crate) fn new(world: &'w World, scene: &crate::PhysicsScene) -> Self {
        let mut watched = HashMap::default();
        let sub_bodies: HashMap<BodyHandle, usize> = (0..scene.submarine_count())
            .filter_map(|i| scene.submarine_body(i).map(|b| (b, i)))
            .collect();
        let offsets: Vec<[f32; 2]> = (0..scene.submarine_count())
            .map(|i| {
                let w = scene.submarine_world_position(i).unwrap_or([0.0; 2]);
                let h = scene.hidden_position(i).unwrap_or([0.0; 2]);
                [w[0] - h[0], w[1] - h[1]]
            })
            .collect();
        if let Some(bodies) = world.get_resource::<WeaponBodies>() {
            for (&handle, &e) in &bodies.0 {
                let Some(w) = world.get::<Weapon>(e) else {
                    continue;
                };
                let entry = if let (Some(p), Some(def)) =
                    (w.projectile.as_ref(), w.defs.defs.projectile.as_ref())
                {
                    if !p.active && !p.collisions {
                        continue;
                    }
                    Watched::Projectile {
                        def: Box::new(def.clone()),
                        prefab: w.prefab,
                        hits: p.hits.clone(),
                        characters: p.characters_hit,
                        structures: p.structures_hit,
                        ignored: p.ignored.clone(),
                        user: p.user,
                        launcher_sub: p
                            .launcher
                            .and_then(|l| world.get::<SubIndex>(l))
                            .map(|s| s.0),
                        launch: p.launch,
                        space: w.body.and_then(|b| b.space),
                        active_category: p.collisions,
                        original_none: w.defs.defs.projectile.is_some()
                            && world
                                .get_resource::<super::WeaponLibrary>()
                                .and_then(|l| l.facts.get(w.prefab))
                                .and_then(|f| f.body.as_ref())
                                .is_some_and(|b| b.ignore_collision),
                    }
                } else if let Some(m) = w.melee.as_ref().filter(|m| m.swinging) {
                    let def = w.defs.defs.melee.as_ref();
                    Watched::Melee {
                        user: m.user,
                        allow_multiple: def.is_some_and(|d| d.allow_hit_multiple),
                        only_characters: def.is_some_and(|d| d.hit_only_characters),
                        characters: m.hit_characters.clone(),
                        structures: m.hit_structures.clone(),
                        items: m.hit_items.clone(),
                        aim_source: m
                            .user
                            .and_then(|u| world.get::<Ragdoll>(u))
                            .and_then(|rd| super::hold::aim_source_in(rd, scene.solver()))
                            .map(|a| a.1),
                        enemy: m.user.and_then(|u| combat_enemy(world, u)),
                    }
                } else if let Some(t) = w.throwable.as_ref().filter(|t| t.in_flight) {
                    Watched::Thrown {
                        ignored: t.ignored.clone(),
                    }
                } else {
                    continue;
                };
                watched.insert(handle, (e, entry));
            }
        }
        Self {
            world,
            sub_bodies,
            offsets,
            watched,
            impacts: Vec::new(),
            melee: Vec::new(),
            disable: Vec::new(),
            reset: Vec::new(),
            pushes: Vec::new(),
            clear_user: Vec::new(),
        }
    }

    /// Wraps another listener (the character handler).
    pub(crate) fn with<'a, L: ContactListener + ?Sized>(
        &'a mut self,
        inner: &'a mut L,
    ) -> Both<'a, 'w, L> {
        Both {
            weapons: self,
            inner,
        }
    }

    /// What the filters decided.
    pub(crate) fn finish(self) -> Results {
        let mut hits = Vec::new();
        let mut swings = Vec::new();
        for (e, w) in self.watched.into_values() {
            if let Watched::Projectile {
                hits: h,
                characters,
                structures,
                ..
            } = w
            {
                hits.push((e, h, characters, structures));
            } else if let Watched::Melee {
                characters,
                structures,
                items,
                ..
            } = w
            {
                swings.push(SwingHits {
                    weapon: e,
                    characters,
                    structures,
                    items,
                });
            }
        }
        Results {
            impacts: self.impacts,
            melee: self.melee,
            disable: self.disable,
            reset: self.reset,
            pushes: self.pushes,
            clear_user: self.clear_user,
            projectile_hits: hits,
            swings,
        }
    }

    fn projectile(
        &mut self,
        solver: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        other: FixtureHandle,
    ) -> bool {
        let world = self.world;
        let Some((e, Watched::Projectile { .. })) = self.watched.get(&body) else {
            return true;
        };
        let e = *e;
        let Some(of) = solver.fixture(other) else {
            return true;
        };
        let other_body = of.body();
        let velocity = solver
            .body(body)
            .map_or(Vec2::ZERO, |b| b.linear_velocity());
        let position = solver.body(body).map_or(Vec2::ZERO, |b| b.position());
        let mass = solver.body(body).map_or(0.0, |b| b.mass());
        let Some((
            _,
            Watched::Projectile {
                def,
                prefab,
                hits,
                characters,
                structures,
                ignored,
                user,
                launcher_sub,
                launch,
                space,
                active_category,
                original_none,
            },
        )) = self.watched.get_mut(&body)
        else {
            return true;
        };
        // 1.
        if let Some(u) = *user
            && world.get::<Character>(u).is_none_or(|c| c.removed)
        {
            *user = None;
            self.clear_user.push(e);
            return false;
        }
        // 2–3.
        if ignored.contains(&other_body) || *original_none {
            return false;
        }
        let (mut target_body, mut target) = classify_in(world, solver, other, &self.sub_bodies);
        // 4.
        if let Contacted::Collider(c) = target
            && !world.get::<Ragdoll>(c).is_some_and(|r| r.simple_physics)
        {
            return false;
        }
        // 5.
        if def.go_through_light_targets {
            let threshold = if def.light_target_mass_threshold < 0.0 {
                mass * 0.5
            } else {
                def.light_target_mass_threshold
            };
            if solver
                .body(other_body)
                .is_some_and(|b| b.mass() < threshold)
            {
                return false;
            }
        }
        // 6.
        if of.is_sensor() || hits.contains(&other_body) {
            return false;
        }
        // 7. A submarine's outer body (§8.2). A device mounted outside on
        // another submarine than the launcher's is hit itself, whatever it
        // is; anything else stands for the wall behind it.
        let outer = self.sub_bodies.get(&other_body).copied();
        if outer.is_some() && !*active_category {
            return true;
        }
        let foreign_device = matches!(target, Contacted::Item(_)) && outer != *launcher_sub;
        if let Some(sub) = outer.filter(|_| !foreign_device) {
            let offset_of = |space: Option<usize>| {
                space
                    .and_then(|s| self.offsets.get(s).copied())
                    .unwrap_or([0.0; 2])
            };
            let physics_offset = offset_of(Some(sub));
            let mut d = velocity;
            if d.length() < 1e-4 {
                d = solver
                    .world_manifold(contact)
                    .map_or(Vec2::new(1.0, 0.0), |m| m.normal);
            }
            d.normalize();
            // The projectile in the sub's hidden space.
            let o = offset_of(*space);
            let here = [position.x * 100.0 + o[0], position.y * 100.0 + o[1]];
            let p = Vec2::new(
                (here[0] - physics_offset[0]) * crate::physics::DISPLAY_TO_SIM,
                (here[1] - physics_offset[1]) * crate::physics::DISPLAY_TO_SIM,
            );
            let mut found: Option<(FixtureHandle, Vec2)> = None;
            solver.ray_cast_filtered(p - d, p + d, category::WALL, |fx, point, _, fraction| {
                let Some(f) = solver.fixture(fx) else {
                    return -1.0;
                };
                if ignored.contains(&f.body()) {
                    return -1.0;
                }
                found = Some((fx, point));
                fraction
            });
            let Some((fx, _)) = found else {
                return false;
            };
            let ahead = launch.is_none_or(|(lp, _)| {
                let ahead_point = [here[0] + d.x * 100.0, here[1] + d.y * 100.0];
                (ahead_point[0] - lp[0]) * d.x + (ahead_point[1] - lp[1]) * d.y > 0.0
            });
            if !ahead {
                return false;
            }
            let (b, t) = classify_in(world, solver, fx, &self.sub_bodies);
            if !matches!(t, Contacted::Structure(_) | Contacted::Item(_)) || hits.contains(&b) {
                return false;
            }
            target_body = b;
            target = t;
        }
        // 8. Limbs.
        if let Contacted::Limb(ch, limb) = target {
            let severed = world
                .get::<Ragdoll>(ch)
                .and_then(|r| r.limbs.get(limb))
                .is_none_or(|l| l.severed);
            if severed {
                self.pushes
                    .push((other_body, super::scale(velocity, mass * 0.1), position));
                return false;
            }
            if spared(world, e, def, *user, ch) {
                return false;
            }
        }
        // 9. Items (what a submarine's outer body stood for was settled in
        // step 7).
        if let Contacted::Item(item) = target
            && outer.is_none()
        {
            let same = world
                .get::<ItemRef>(item)
                .is_some_and(|r| r.prefab == *prefab);
            if same && def.ignore_same_type_while_active {
                return false;
            }
            if world
                .get::<ItemCondition>(item)
                .is_some_and(|c| c.value <= 0.0)
            {
                return false;
            }
            let ok = world
                .get::<ItemRef>(item)
                .and_then(|r| {
                    world
                        .get_resource::<super::WeaponLibrary>()?
                        .facts
                        .get(r.prefab)
                        .cloned()
                })
                .is_some_and(|f| f.durability.damaged_by_projectiles || f.door);
            if !ok {
                return false;
            }
        }
        // 11. Accept.
        hits.push(target_body);
        if matches!(target, Contacted::Limb(..) | Contacted::Collider(_)) {
            *characters += 1;
        }
        if is_structure(world, target) {
            *structures += 1;
        }
        self.impacts.push((
            e,
            Impact {
                body: target_body,
                fixture: Some(other),
                target,
                velocity,
                position,
            },
        ));
        if def.remove_on_hit {
            self.reset.push(e);
        }
        let reached = (def.max_characters_to_hit > 0 && *characters >= def.max_characters_to_hit)
            || (def.max_structures_to_hit > 0 && *structures >= def.max_structures_to_hit)
            || hits.len() as i32 >= def.max_targets_to_hit;
        // Nothing pierces a level wall.
        if reached || matches!(target, Contacted::Level(_)) {
            *active_category = false;
            self.disable.push(e);
            true
        } else {
            false
        }
    }

    fn melee(
        &mut self,
        solver: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        other: FixtureHandle,
    ) -> bool {
        let world = self.world;
        let Some((e, Watched::Melee { .. })) = self.watched.get(&body) else {
            return true;
        };
        let e = *e;
        let Some(of) = solver.fixture(other) else {
            return true;
        };
        // 1.
        if of.is_sensor() {
            return true;
        }
        let point = solver.world_manifold(contact).map_or_else(
            || solver.body(body).map_or(Vec2::ZERO, |b| b.position()),
            |m| m.points[0],
        );
        let velocity = solver
            .body(body)
            .map_or(Vec2::ZERO, |b| b.linear_velocity());
        let (target_body, target) = classify_in(world, solver, other, &self.sub_bodies);
        let Some((
            _,
            Watched::Melee {
                user,
                allow_multiple,
                only_characters,
                characters,
                structures,
                items,
                aim_source,
                enemy,
            },
        )) = self.watched.get_mut(&body)
        else {
            return true;
        };
        let impact = MeleeImpact {
            body: target_body,
            target,
            point,
            velocity,
        };
        // 2.
        let Some(u) = *user else {
            self.melee.push((e, impact));
            return true;
        };
        if world.get::<Character>(u).is_none_or(|c| c.removed) {
            self.melee.push((e, impact));
            return true;
        }
        // 3. A wall between the user and the contact.
        if let Some(src) = *aim_source {
            let mut blocked = false;
            let cats = category::WALL | category::LEVEL | category::ITEM_BLOCKING;
            solver.ray_cast_filtered(src, point, cats, |fx, _, _, _| {
                let Some(f) = solver.fixture(fx) else {
                    return -1.0;
                };
                if f.body() == target_body || f.is_sensor() || f.filter().mask & category::ITEM == 0
                {
                    return -1.0;
                }
                blocked = true;
                0.0
            });
            if blocked {
                return false;
            }
        }
        match target {
            // 4.
            Contacted::Limb(ch, limb) => {
                if ch == u {
                    return false;
                }
                let severed = world
                    .get::<Ragdoll>(ch)
                    .and_then(|r| r.limbs.get(limb))
                    .is_none_or(|l| l.severed);
                if severed || ignores_melee(world, ch) {
                    return false;
                }
                if enemy.is_some_and(|x| x != ch && team_mate(world, u, ch)) {
                    return false;
                }
                if !*allow_multiple && !characters.is_empty() {
                    return false;
                }
                if *allow_multiple && characters.contains(&ch) {
                    return false;
                }
                characters.push(ch);
            }
            // 5.
            Contacted::Collider(ch) => {
                let simple = world.get::<Ragdoll>(ch).is_some_and(|r| r.simple_physics);
                if !simple || ch == u {
                    return false;
                }
            }
            // 6.
            Contacted::Structure(s) if !*only_characters => {
                if structures.contains(&s) || (!*allow_multiple && !structures.is_empty()) {
                    return true;
                }
                structures.push(s);
            }
            Contacted::Item(i) if !*only_characters => {
                if items.contains(&i) || (!*allow_multiple && !items.is_empty()) {
                    return true;
                }
                items.push(i);
            }
            // 7.
            _ if *only_characters => return false,
            _ => {}
        }
        // 8.
        self.melee.push((e, impact));
        true
    }
}

/// What a step decided.
pub(crate) struct Results {
    impacts: Vec<(Entity, Impact)>,
    melee: Vec<(Entity, MeleeImpact)>,
    disable: Vec<Entity>,
    reset: Vec<Entity>,
    pushes: Vec<(BodyHandle, Vec2, Vec2)>,
    clear_user: Vec<Entity>,
    /// Per projectile: bodies, characters and structures hit.
    projectile_hits: Vec<(Entity, Vec<BodyHandle>, i32, i32)>,
    swings: Vec<SwingHits>,
}

/// What a swinging weapon has hit so far.
struct SwingHits {
    weapon: Entity,
    characters: Vec<Entity>,
    structures: Vec<Entity>,
    items: Vec<Entity>,
}

/// The enemy of a bot that is fighting (its current objective).
fn combat_enemy(world: &World, bot: Entity) -> Option<Entity> {
    let c = world.get_resource::<HumanAis>()?.0.get(&bot)?;
    if world.get::<Character>(bot)?.input.is_some() {
        return None;
    }
    match &c.manager.current_objective()?.kind {
        Kind::Combat(k) => Some(k.enemy),
        _ => None,
    }
}

fn team_mate(world: &World, a: Entity, b: Entity) -> bool {
    team_of(world, a) == team_of(world, b) && friendly(world, a, b)
}

/// The character's `IgnoreMeleeWeapons` is on.
fn ignores_melee(world: &World, ch: Entity) -> bool {
    matches!(
        props::read(world, Target::Character(ch), "ignoremeleeweapons"),
        Some(Value::Bool(true))
    )
}

/// A wall or a door (`MaxStructuresToHit`, §8.3).
pub(super) fn is_structure(world: &World, t: Contacted) -> bool {
    match t {
        Contacted::Structure(_) => true,
        Contacted::Item(i) => world.get::<crate::sim::doors::DoorState>(i).is_some(),
        _ => false,
    }
}

/// Characters a projectile passes (§8.1 step 8): its own passenger, and
/// friends of its user without friendly fire.
pub(super) fn spared(
    world: &World,
    projectile: Entity,
    def: &ProjectileDef,
    user: Option<Entity>,
    ch: Entity,
) -> bool {
    let passenger = world.get::<ItemInteract>(projectile).is_some_and(|ii| {
        ii.components.iter().enumerate().any(|(k, c)| {
            c.controller
                .as_ref()
                .is_some_and(|d| d.force_user_to_stay_attached)
                && ii.controller(k).is_some_and(|u| u.user == Some(ch))
        })
    });
    passenger || (!def.friendly_fire && user.is_some_and(|u| friendly(world, ch, u)))
}

/// Writes the step's results back.
pub(crate) fn apply(world: &mut World, r: Results) {
    for h in r.swings {
        if let Some(mut w) = world.get_mut::<Weapon>(h.weapon)
            && let Some(m) = w.melee.as_mut()
        {
            m.hit_characters = h.characters;
            m.hit_structures = h.structures;
            m.hit_items = h.items;
        }
    }
    for (e, hits, ch, st) in r.projectile_hits {
        if let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(p) = w.projectile.as_mut()
        {
            p.hits = hits;
            p.characters_hit = ch;
            p.structures_hit = st;
        }
    }
    for e in r.clear_user {
        if let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(p) = w.projectile.as_mut()
        {
            p.user = None;
        }
    }
    for (e, imp) in r.impacts {
        if let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(p) = w.projectile.as_mut()
        {
            p.impacts.push(imp);
            p.active = true;
        }
    }
    for (e, imp) in r.melee {
        if let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(m) = w.melee.as_mut()
        {
            m.impacts.push(imp);
        }
    }
    for e in r.reset {
        if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body)
            && let Some(mut physics) = world.get_resource_mut::<crate::sim::Physics>()
        {
            let s = physics.0.solver_mut();
            let _ = s.set_linear_velocity(b.handle, Vec2::ZERO);
            let _ = s.set_angular_velocity(b.handle, 0.0);
        }
    }
    for e in r.disable {
        super::projectile::set_projectile_collisions(world, e, false);
    }
    if let Some(mut physics) = world.get_resource_mut::<crate::sim::Physics>() {
        for (b, impulse, point) in r.pushes {
            let _ = physics
                .0
                .solver_mut()
                .apply_linear_impulse(b, impulse, point);
        }
    }
}

/// The weapons' filter next to another listener: every handler of the
/// inner listener runs; weapon bodies' begin handlers are AND-ed in.
pub(crate) struct Both<'a, 'w, L: ContactListener + ?Sized> {
    weapons: &'a mut WeaponContacts<'w>,
    inner: &'a mut L,
}

impl<L: ContactListener + ?Sized> ContactListener for Both<'_, '_, L> {
    fn fixture_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        self.inner.fixture_collision(world, contact, fixture, other)
    }

    fn body_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        let inner = self
            .inner
            .body_collision(world, contact, body, fixture, other);
        let own = match self.weapons.watched.get(&body).map(|(_, w)| w) {
            Some(Watched::Projectile { .. }) => {
                self.weapons.projectile(world, contact, body, other)
            }
            Some(Watched::Melee { .. }) => self.weapons.melee(world, contact, body, other),
            Some(Watched::Thrown { ignored }) => {
                let ob = world.fixture(other).map(|f| f.body());
                !ob.is_some_and(|b| ignored.contains(&b))
            }
            None => true,
        };
        inner && own
    }

    fn fixture_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.inner
            .fixture_separation(world, contact, fixture, other);
    }

    fn body_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.inner
            .body_separation(world, contact, body, fixture, other);
    }

    fn pre_solve(&mut self, world: &Solver, contact: ContactHandle, old: &Manifold) -> bool {
        self.inner.pre_solve(world, contact, old)
    }

    fn post_solve(&mut self, world: &Solver, contact: ContactHandle, impulse: &ContactImpulse) {
        self.inner.post_solve(world, contact, impulse);
    }

    fn joint_broke(&mut self, world: &Solver, joint: JointHandle, force: f32) {
        self.inner.joint_broke(world, joint, force);
    }
}
