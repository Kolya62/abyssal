// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What loose items ran into during a tick, for the client's sounds and
//! particles: blows against something solid and dives into a room's water.
//!
//! Rules: `docs/specs/world-audio.md` §6.8, `docs/specs/particles.md` §9.2.
//! The items' motion itself is in [`super::item_bodies`].

use abyssal_core::collections::HashMap;

use abyssal_physics::{
    BodyHandle, ContactHandle, ContactImpulse, ContactListener, FixtureHandle, JointHandle,
    Manifold, Vec2, World as Solver,
};
use bevy_ecs::prelude::{Resource, World};

use super::characters::Ragdoll;
use super::components::{EntityIndex, EntityOrder, GameId};
use super::item_impacts::ItemImpacts;
use super::weapons::{Weapon, WeaponBodies};
use super::{Simulation, TickCount};
use crate::EntityId;
use crate::physics::category;

// Matches original behaviour: the smallest blow that is heard (m/s).
const MIN_IMPACT: f32 = 1.0;
// The same for walls: speed × mass × 0.1 above 10, limbs only from 100 kg.
const WALL_BLOW_FACTOR: f32 = 0.1;
const MIN_WALL_BLOW: f32 = 10.0;
const MIN_LIMB_MASS: f32 = 100.0;
/// Items settle in this many ticks after the round's start without a sound.
const SETTLE_TICKS: u64 = 60;

/// One thing that happened to a loose item.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemContact {
    /// It hit something faster than 1 m/s.
    Impact {
        /// The item.
        item: EntityId,
        /// Its speed toward what it hit (m/s).
        impact: f32,
    },
    /// It fell through the surface of a hull's water.
    Splash {
        /// The item.
        item: EntityId,
        /// The hull.
        hull: EntityId,
        /// Where it crossed the surface (world px).
        at: [f32; 2],
        /// Its velocity before the water slowed it (m/s).
        velocity: [f32; 2],
        /// Its mass.
        mass: f32,
    },
}

/// The contacts of the last tick.
#[derive(Resource, Debug, Default)]
pub struct ItemContacts(pub Vec<ItemContact>);

/// Forgets the contacts of the tick before (nobody may be listening).
pub(crate) fn begin(world: &mut World) {
    match world.get_resource_mut::<ItemContacts>() {
        Some(mut c) => c.0.clear(),
        None => world.insert_resource(ItemContacts::default()),
    }
}

pub(crate) fn push(world: &mut World, contact: ItemContact) {
    if let Some(mut c) = world.get_resource_mut::<ItemContacts>() {
        c.0.push(contact);
    }
}

/// The bodies of loose, flying and swung items by handle; whether the item
/// is a shot.
pub(crate) fn watched(world: &World, scene: &crate::PhysicsScene) -> HashMap<BodyHandle, Watched> {
    if world
        .get_resource::<TickCount>()
        .is_none_or(|t| t.0 < SETTLE_TICKS)
    {
        return HashMap::default();
    }
    let mut out: HashMap<BodyHandle, Watched> = scene
        .dynamic_items()
        .filter_map(|id| Some((scene.body(id)?, Watched { id, shot: false })))
        .collect();
    let own = world.get_resource::<WeaponBodies>();
    for (&body, &e) in own.iter().flat_map(|b| &b.0) {
        if let (Some(id), Some(w)) = (world.get::<GameId>(e), world.get::<Weapon>(e)) {
            let shot = w.projectile.is_some();
            out.insert(body, Watched { id: id.0, shot });
        }
    }
    out
}

/// An item body the listener reports.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Watched {
    id: EntityId,
    shot: bool,
}

/// What a step noted.
#[derive(Debug, Default)]
pub(crate) struct Noted {
    items: Vec<ItemContact>,
    /// Every blow of an item, in event order (`physics.md` §6.9.4).
    blows: Vec<(EntityId, f32)>,
    walls: Vec<WallBlow>,
}

/// A heavy body that ran into another one, maybe a wall.
#[derive(Debug, Clone, Copy)]
struct WallBlow {
    /// The body and where it was (solver space).
    body: BodyHandle,
    at: Vec2,
    mass: f32,
    /// Id of what it hit.
    hit: EntityId,
    impact: f32,
}

/// The listener layer that notes the items' blows around another listener.
pub(crate) struct Blows<'a, L: ContactListener + ?Sized> {
    pub inner: &'a mut L,
    pub items: &'a HashMap<BodyHandle, Watched>,
    pub out: &'a mut Noted,
}

/// A body so heavy or fast that a wall it hits sounds (`wall-damage.md`
/// §12).
fn wall_blow(
    world: &Solver,
    contact: ContactHandle,
    body: BodyHandle,
    other: FixtureHandle,
) -> Option<WallBlow> {
    let b = world.body(body)?;
    let (v, mass) = (b.linear_velocity(), b.mass());
    if v.length() * mass * WALL_BLOW_FACTOR <= MIN_WALL_BLOW {
        return None;
    }
    let wall = world.fixture(other)?;
    if wall.filter().categories != category::WALL {
        return None;
    }
    let hit = u16::try_from(world.body(wall.body())?.user_data).ok()?;
    // Matches original behaviour: the reference face's own normal decides,
    // so a blow seen from the other face is silent.
    let normal = world.contact(contact)?.manifold().local_normal;
    let impact = -abyssal_physics::math::dot(v, normal) * mass * WALL_BLOW_FACTOR;
    (impact > MIN_WALL_BLOW).then(|| WallBlow {
        body,
        at: b.position(),
        mass,
        hit: EntityId(hit),
        impact,
    })
}

/// Turns the noted blows on walls into their sounds.
fn store_wall_blows(world: &mut World, blows: &[WallBlow]) {
    for b in blows {
        if b.mass < MIN_LIMB_MASS && is_limb(world, b.body) {
            continue;
        }
        let struck = world
            .get_resource::<EntityIndex>()
            .and_then(|i| i.get(b.hit))
            .and_then(|e| super::walls::blow_position(world, e, b.at));
        if let Some(position) = struck {
            super::walls::thud(world, b.hit, b.impact, position);
        }
    }
}

fn is_limb(world: &World, body: BodyHandle) -> bool {
    let characters = &world.resource::<EntityOrder>().characters;
    characters
        .iter()
        .filter_map(|&e| world.get::<Ragdoll>(e))
        .any(|rd| rd.limbs.iter().any(|l| l.body == body))
}

/// Stores the blows of a step, for each item its hardest one (the sound
/// repeats after 0.2 s at the earliest, `world-audio.md` §6.8).
pub(crate) fn store(world: &mut World, noted: Noted) {
    store_wall_blows(world, &noted.walls);
    if !noted.blows.is_empty() {
        let mut queue = world.get_resource_or_init::<ItemImpacts>();
        for &(item, strength) in &noted.blows {
            queue.note(item, strength);
        }
    }
    let mut hardest: Vec<ItemContact> = Vec::new();
    for b in noted.items {
        let ItemContact::Impact { item, impact } = &b else {
            continue;
        };
        let known = hardest.iter_mut().find_map(|h| match h {
            ItemContact::Impact { item: i, impact } if i == item => Some(impact),
            _ => None,
        });
        match known {
            Some(old) => *old = old.max(*impact),
            None => hardest.push(b),
        }
    }
    for h in hardest {
        push(world, h);
    }
}

impl<L: ContactListener + ?Sized> ContactListener for Blows<'_, L> {
    fn fixture_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        let collide = self.inner.fixture_collision(world, contact, fixture, other);
        // Item bodies raise the events of their fixtures only.
        let Some(body) = world.fixture(fixture).map(|f| f.body()) else {
            return collide;
        };
        if collide && let Some(blow) = wall_blow(world, contact, body, other) {
            self.out.walls.push(blow);
        }
        let item = self.items.get(&body).filter(|w| {
            // Shots only sound on walls and doors.
            !w.shot
                || world
                    .fixture(other)
                    .is_none_or(|f| f.filter().categories != category::CHARACTER)
        });
        if collide
            && let Some(w) = item
            && let Some(c) = world.contact(contact)
        {
            // From the item toward what it hit.
            let normal = world.world_manifold(contact).unwrap_or_default().normal;
            let toward = if c.body_a() == body { normal } else { -normal };
            let v = world.body(body).map_or(Vec2::ZERO, |b| b.linear_velocity());
            let impact = abyssal_physics::math::dot(v, toward);
            self.out.blows.push((w.id, impact));
            if impact > MIN_IMPACT {
                self.out
                    .items
                    .push(ItemContact::Impact { item: w.id, impact });
            }
        }
        collide
    }

    fn body_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        self.inner
            .body_collision(world, contact, body, fixture, other)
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

impl Simulation {
    /// What loose items ran into in the last tick.
    pub fn take_item_contacts(&mut self) -> Vec<ItemContact> {
        self.world_mut()
            .get_resource_mut::<ItemContacts>()
            .map(|mut c| std::mem::take(&mut c.0))
            .unwrap_or_default()
    }
}
