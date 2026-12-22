// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player strikes with a limb of the character it controls: the
//! appendage of a husk infection, or the body of a creature.
//!
//! Rules: `docs/specs/afflictions.md` §7.2.2.

use bevy_ecs::prelude::{Component, Entity, World};

use super::attack::{context_fits, limb_attack};
use super::perception::{Kind, attack_conditionals_pass, kind_of};
use super::walls::{cast, limb_world};
use super::{Body, LimbAttack};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::crew::CrewState;
use crate::sim::interaction::Interactor;
use crate::sim::interaction::reach::Spaces;
use crate::sim::{EntityIndex, Physics, STEP};
use crate::{EntityId, physics::category};

// Matches original behaviour: pause after an attack (s).
const PAUSE: f32 = 1.0;

/// The attacks of a character while a player controls it.
#[derive(Component, Debug, Default)]
pub(crate) struct Striker {
    /// Number of limbs it was made for: one that grows brings its attack.
    limbs: usize,
    attacks: Vec<LimbAttack>,
    pause: f32,
}

/// What the player strikes at.
#[derive(Debug, Clone, Copy)]
struct Aim {
    target: Option<Entity>,
    at: [f32; 2],
}

/// The nearest limb of another character on the line, with the fraction of
/// the line.
fn character_on_line(
    world: &World,
    me: Entity,
    from: [f32; 2],
    to: [f32; 2],
    sub: Option<usize>,
) -> Option<(Entity, [f32; 2], f32)> {
    let solver = world.get_resource::<Physics>()?.0.solver();
    let spaces = Spaces::capture(world);
    let (a, b) = (spaces.to_solver(from, sub), spaces.to_solver(to, sub));
    if (a - b).length_squared() < 1e-6 {
        return None;
    }
    let own: Vec<_> = {
        let rd = world.get::<Ragdoll>(me)?;
        let limbs = rd.limbs.iter().map(|l| l.body);
        limbs.chain(rd.collider().map(|c| c.body)).collect()
    };
    let mut best = None;
    solver.ray_cast_filtered(a, b, category::CHARACTER, |fixture, point, _, fraction| {
        let Some(body) = solver.fixture(fixture).map(|f| f.body()) else {
            return -1.0;
        };
        if own.contains(&body) {
            return -1.0;
        }
        best = Some((body, point, fraction));
        fraction
    });
    let (body, point, fraction) = best?;
    let hit = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .iter()
        .copied()
        .find(|&c| {
            world.get::<Ragdoll>(c).is_some_and(|rd| {
                rd.limbs.iter().any(|l| l.body == body)
                    || rd.collider().is_some_and(|c| c.body == body)
            })
        })?;
    Some((hit, spaces.to_world(point, sub), fraction))
}

/// The first character, wall or item between the character and its cursor.
fn aim(world: &World, me: Entity, body: &Body, cursor: [f32; 2]) -> Aim {
    let subs = world
        .get_resource::<Physics>()
        .map_or(0, |p| p.0.submarine_count());
    // From outside, the walls of a submarine are felt in its own frame.
    let frames: Vec<Option<usize>> = match body.sub {
        Some(s) => vec![Some(s)],
        None => std::iter::once(None).chain((0..subs).map(Some)).collect(),
    };
    let mut wall: Option<(Option<Entity>, [f32; 2], f32)> = None;
    for frame in frames {
        let Some(hit) = cast(world, body.world, cursor, frame, false) else {
            continue;
        };
        if wall.is_none_or(|w| hit.fraction < w.2) {
            let owner = world
                .get_resource::<Physics>()
                .and_then(|p| p.0.solver().body(hit.body))
                .and_then(|b| u16::try_from(b.user_data).ok())
                .filter(|&id| id != 0)
                .and_then(|id| world.get_resource::<EntityIndex>()?.get(EntityId(id)));
            wall = Some((owner, hit.point, hit.fraction));
        }
    }
    let someone = character_on_line(world, me, body.world, cursor, body.sub);
    match (someone, wall) {
        (Some((c, at, f)), w) if w.is_none_or(|w| f <= w.2) => Aim {
            target: Some(c),
            at,
        },
        (_, Some((target, at, _))) => Aim { target, at },
        _ => Aim {
            target: None,
            at: cursor,
        },
    }
}

/// The limb that strikes: of those that can, the closest to the cursor.
fn choose(
    world: &World,
    me: Entity,
    body: &Body,
    attacks: &[LimbAttack],
    aim: Aim,
    cursor: [f32; 2],
) -> Option<usize> {
    let rd = world.get::<Ragdoll>(me)?;
    let plain = attacks.iter().any(|a| !a.ai.root_motion());
    let kind = aim.target.and_then(|t| kind_of(world, t));
    let mut best: Option<(usize, f32)> = None;
    for (i, a) in attacks.iter().enumerate() {
        let gone = rd.limbs.get(a.limb).is_none_or(|l| l.severed);
        if gone
            || a.cooling()
            || (plain && a.ai.root_motion())
            || !context_fits(a.ai.context, body.in_water, body.hull.is_some())
        {
            continue;
        }
        let tt = a.ai.target_type;
        let accepts = match kind {
            _ if tt.any => true,
            None => true,
            Some(Kind::Character) => tt.character,
            Some(Kind::Wall | Kind::Hull) => tt.structure,
            Some(Kind::Item) => tt.structure || tt.item,
        };
        let only_self = kind != Some(Kind::Character);
        let other = aim.target.unwrap_or(me);
        if !accepts || !attack_conditionals_pass(world, &a.ai.conditionals, me, other, only_self) {
            continue;
        }
        let Some(p) = limb_world(world, me, a.limb) else {
            continue;
        };
        let d = (p[0] - cursor[0]).hypot(p[1] - cursor[1]);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// Distance from a limb to the nearest limb of a character, at most that to
/// the point aimed at, and that limb.
// Matches original behaviour: other targets have no distance (−1), which is
// within every range.
fn distance(world: &World, limb: [f32; 2], aim: Aim) -> (f32, Option<usize>) {
    let Some(rd) = aim.target.and_then(|t| world.get::<Ragdoll>(t)) else {
        return (-1.0, None);
    };
    let far = |p: [f32; 2]| (p[0] - limb[0]).hypot(p[1] - limb[1]);
    let mut best = (far(aim.at), None);
    for (i, _) in rd.limbs.iter().enumerate().filter(|(_, l)| !l.severed) {
        let at = aim.target.and_then(|t| limb_world(world, t, i));
        if let Some(d) = at.map(far).filter(|d| *d < best.0) {
            best = (d, Some(i));
        }
    }
    best
}

/// One tick of the player's strikes.
pub(crate) fn strike(world: &mut World) {
    let Some(me) = world
        .get_resource::<CrewState>()
        .and_then(|c| c.controlled)
        .and_then(|id| world.get_resource::<EntityIndex>()?.get(id))
    else {
        return;
    };
    let able = world
        .get::<Character>(me)
        .is_some_and(|c| c.alive && c.enabled && !c.removed && !c.incapacitated && c.stun <= 0.0);
    let Some(count) = world.get::<Ragdoll>(me).map(|rd| rd.limbs.len()) else {
        return;
    };
    let mut s = match world.get_mut::<Striker>(me) {
        Some(mut s) => std::mem::take(&mut *s),
        None => Striker::default(),
    };
    if s.limbs != count {
        s.limbs = count;
        s.attacks = world
            .get::<Ragdoll>(me)
            .map(|rd| super::limb_attacks(world, rd))
            .unwrap_or_default();
    }
    let dt = STEP as f32;
    for a in &mut s.attacks {
        a.cooldown = (a.cooldown - dt).max(0.0);
        a.secondary = (a.secondary - dt).max(0.0);
    }
    let pressed = world
        .get::<Interactor>(me)
        .is_some_and(|i| i.input.attack.held);
    if s.pause > 0.0 {
        s.pause -= dt;
    } else if pressed
        && able
        && !s.attacks.is_empty()
        && !crate::sim::interaction::act::attached_to_controller(world, me)
    {
        attack(world, me, &mut s);
    }
    world.entity_mut(me).insert(s);
}

fn attack(world: &mut World, me: Entity, s: &mut Striker) -> Option<()> {
    let body = Body::read(world, me)?;
    let cursor = world.get::<Character>(me)?.cursor?;
    let aim = aim(world, me, &body, cursor);
    let i = choose(world, me, &body, &s.attacks, aim, cursor)?;
    let limb = limb_world(world, me, s.attacks[i].limb).unwrap_or(body.world);
    let (d, target_limb) = distance(world, limb, aim);
    let mut after = 0.0;
    limb_attack(
        world,
        me,
        &body,
        &mut s.attacks[i],
        &mut after,
        aim.target,
        target_limb,
        aim.at,
        d,
    );
    if !s.attacks[i].running {
        s.pause = PAUSE;
    }
    Some(())
}
