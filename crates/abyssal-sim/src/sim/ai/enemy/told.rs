// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Creatures in a multiplayer round: what a server tells of their attacks and of what they hang on
//! to, and how a client, on which they do not think, shows it.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Characters").

use bevy_ecs::prelude::{Entity, World};

use super::attack::{aim_ranged, limb_attack, strike};
use super::perception::{game_id, world_pos};
use super::walls::limb_world;
use super::{AiAttacked, Body, Creature, Enemy, EnemyAis, EnemyEvent, EnemyEvents};
use super::{latch, limb_attacks, origin};
use crate::EntityId;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::crew::CrewState;
use crate::sim::interaction::reach::Spaces;
use crate::sim::net::{NetAction, actions};
use crate::sim::walls::WallState;
use crate::sim::{EntityIndex, EntityOrder, Physics, Simulation};

/// An attack with a limb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetAttack {
    /// Who attacks.
    pub character: EntityId,
    /// With which of its limbs.
    pub limb: usize,
    /// Whom or what.
    pub target: Option<EntityId>,
    /// Which limb of the target.
    pub target_limb: Option<usize>,
    /// Where the attack goes, or when it begins where the attacker is (m, in the frame of the
    /// attacker).
    pub position: [f32; 2],
    /// It hits now; else it begins.
    pub hits: bool,
}

/// What a creature hangs on to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetLatch {
    /// Where the creature is (m, in its frame).
    pub position: [f32; 2],
    /// The direction away from the surface.
    pub normal: [f32; 2],
    /// Where it holds on (m, in its frame).
    pub point: [f32; 2],
    /// The character or the wall; `None`: a wall of the level.
    pub target: Option<EntityId>,
}

/// An attack a client shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shown {
    /// The index into the creature's attacks.
    attack: usize,
    target: Entity,
    target_limb: Option<usize>,
}

fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

fn collider_place(world: &World, e: Entity) -> Option<[f32; 2]> {
    let body = world.get::<Ragdoll>(e)?.collider()?.body;
    let at = world.get_resource::<Physics>()?.0.solver().body(body)?;
    Some([at.position().x, at.position().y])
}

/// Works on a creature's controller; `None` if it has none.
fn with_enemy<R>(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut World, &mut Enemy) -> R,
) -> Option<R> {
    let mut en = world.get_resource_mut::<EnemyAis>()?.0.remove(&e)?;
    let result = f(world, &mut en);
    world.get_resource_mut::<EnemyAis>()?.0.insert(e, en);
    Some(result)
}

/// Notes an attack for the clients. It goes `to` a place (world px) if it hits.
pub(super) fn note_attack(
    world: &mut World,
    e: Entity,
    limb: usize,
    target: Option<Entity>,
    target_limb: Option<usize>,
    to: Option<[f32; 2]>,
) {
    if !actions::tells(world) {
        return;
    }
    let position = match to {
        Some(to) => {
            let sub = world.get::<Ragdoll>(e).and_then(|rd| rd.sub);
            let to = Spaces::capture(world).to_solver(to, sub);
            Some([to.x, to.y])
        }
        None => collider_place(world, e),
    };
    let (Some(character), Some(position)) = (game_id(world, e), position) else {
        return;
    };
    let attack = NetAttack {
        character,
        limb,
        target: target.and_then(|t| game_id(world, t)),
        target_limb,
        position,
        hits: to.is_some(),
    };
    actions::note(world, NetAction::Attack(attack));
}

/// An attack begins: the limb strikes out at the target until the attack's time is over.
fn begin(world: &mut World, e: Entity, limb: usize, target: Entity, target_limb: Option<usize>) {
    let begun = with_enemy(world, e, |_, en| {
        let attack = en.limbs.iter().position(|l| l.limb == limb)?;
        for l in &mut en.limbs {
            (l.running, l.timer, l.cooldown) = (false, 0.0, 0.0);
        }
        en.shown = Some(Shown {
            attack,
            target,
            target_limb,
        });
        Some(())
    });
    if begun.flatten().is_some()
        && let Some(character) = game_id(world, e)
        && let Some(mut events) = world.get_resource_mut::<EnemyEvents>()
    {
        events.0.push(EnemyEvent::AttackSound { character });
    }
}

/// An attack hits: its damage, sound and particles.
fn hit(world: &mut World, e: Entity, limb: usize, target: Entity, target_limb: Option<usize>) {
    let own = world.get_resource::<EnemyAis>().and_then(|a| a.0.get(&e));
    let attack = match own {
        Some(en) => en.limbs.iter().find(|l| l.limb == limb).cloned(),
        // Somebody who turns into a husk strikes too.
        None => { world.get::<Ragdoll>(e) }
            .and_then(|rd| limb_attacks(world, rd).into_iter().find(|l| l.limb == limb)),
    };
    let (Some(attack), Some(from)) = (attack, limb_world(world, e, limb)) else {
        tracing::debug!("a told attack with the limb {limb}, which has none");
        return;
    };
    strike(world, e, &attack, target, target_limb, from);
    with_enemy(world, e, |_, en| {
        en.shown = None;
        for l in &mut en.limbs {
            (l.running, l.timer) = (false, 0.0);
        }
    });
}

/// One tick of the attacks a client shows.
pub(crate) fn follow(world: &mut World) {
    // The reactions to attacks are the server's.
    if let Some(mut reports) = world.get_resource_mut::<AiAttacked>() {
        reports.0.clear();
    }
    let Some(ais) = world.get_resource::<EnemyAis>() else {
        return;
    };
    let shows = |e: &Entity| ais.0.get(e).is_some_and(|en| en.shown.is_some());
    let order = &world.resource::<EntityOrder>().characters;
    let striking: Vec<Entity> = order.iter().copied().filter(shows).collect();
    for e in striking {
        with_enemy(world, e, |world, en| show(world, e, en));
    }
}

fn show(world: &mut World, e: Entity, en: &mut Enemy) {
    let Some(shown) = en.shown else {
        return;
    };
    let able = world
        .get::<Character>(e)
        .is_some_and(|c| c.enabled && !c.removed && c.alive && !c.incapacitated && c.stun <= 0.0);
    let limb = shown.target_limb;
    let at = limb.and_then(|l| limb_world(world, shown.target, l));
    let at = at.or_else(|| world_pos(world, shown.target));
    let (true, Some(body), Some(at)) = (able, Body::read(world, e), at) else {
        en.shown = None;
        return;
    };
    let attack = &mut en.limbs[shown.attack];
    if attack.ai.ranged {
        aim_ranged(world, e, attack, at);
    }
    let mut after = 0.0;
    // Without a target it hits nothing: the server says what it hits.
    limb_attack(world, e, &body, attack, &mut after, None, None, at, 0.0);
    if !attack.running {
        attack.cooldown = 0.0;
        en.shown = None;
    }
}

/// Lets a creature hang on to what the server says.
fn hang_on(world: &mut World, e: Entity, en: &mut Enemy, told: &NetLatch) {
    latch::detach(world, e, en, None, true);
    let sub = world.get::<Ragdoll>(e).and_then(|rd| rd.sub);
    let [x, y] = told.point;
    let point = Spaces::capture(world).to_world(abyssal_physics::Vec2::new(x, y), sub);
    let target = told.target.and_then(|t| entity(world, t));
    let wall = target
        .and_then(|t| world.get::<WallState>(t))
        .map(|w| w.sub);
    match (target, wall) {
        (Some(wall), Some(sub)) => {
            let o = origin(world, Some(sub));
            let point = [point[0] - o[0], point[1] - o[1]];
            latch::set_wall_target(world, en, wall, sub, point, told.normal);
        }
        (Some(character), None) => latch::set_character_target(world, en, character),
        (None, _) => latch::set_rock_target(world, en, point, told.normal),
    }
    en.latch.normal = told.normal;
    en.latch.cooldown = 0.0;
    latch::attach(world, e, en);
}

impl Simulation {
    /// The server tells of an attack of a creature that is not this player's.
    pub fn net_attack(&mut self, told: &NetAttack) {
        let world = self.world_mut();
        let own = world.get_resource::<CrewState>().and_then(|c| c.controlled);
        let (Some(e), Some(target)) = (
            entity(world, told.character),
            told.target.and_then(|t| entity(world, t)),
        ) else {
            return;
        };
        let limbs = |e: Entity| world.get::<Ragdoll>(e).map_or(0, |rd| rd.limbs.len());
        // Limbs that have grown on the server only.
        let unknown = told.limb >= limbs(e) || told.target_limb.is_some_and(|l| l >= limbs(target));
        if own == Some(told.character) || unknown {
            return;
        }
        if told.hits {
            hit(world, e, told.limb, target, told.target_limb);
        } else {
            begin(world, e, told.limb, target, told.target_limb);
        }
    }

    /// What a creature hangs on to.
    #[must_use]
    pub fn net_latch(&self, character: EntityId) -> Option<NetLatch> {
        let world = self.world();
        let e = entity(world, character)?;
        let en = world.get_resource::<EnemyAis>()?.0.get(&e)?;
        if !en.latch.attached {
            return None;
        }
        let sub = world.get::<Ragdoll>(e)?.sub;
        let point = Spaces::capture(world).to_solver(latch::attach_world(world, en)?, sub);
        let target = en.latch.character.or(en.latch.wall);
        Some(NetLatch {
            position: collider_place(world, e)?,
            normal: en.latch.normal,
            point: [point.x, point.y],
            target: target.and_then(|t| game_id(world, t)),
        })
    }

    /// The server tells what a creature hangs on to; `None`: nothing any more.
    pub fn net_set_latch(&mut self, character: EntityId, told: Option<&NetLatch>) {
        if let Some(told) = told {
            let numbers = [told.position, told.normal, told.point];
            if !numbers.iter().flatten().all(|v| v.is_finite()) {
                return;
            }
            self.net_place(character, told.position);
        }
        let world = self.world_mut();
        let Some(e) = entity(world, character) else {
            return;
        };
        let latched = with_enemy(world, e, |world, en| {
            match told {
                Some(told) => hang_on(world, e, en, told),
                None => latch::detach(world, e, en, None, true),
            }
            en.latch.attached
        });
        if let (Some(latched), Some(mut c)) = (latched, world.get_mut::<Creature>(e)) {
            c.latched = latched;
        }
    }
}
