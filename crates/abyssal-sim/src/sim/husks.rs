// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Husk infections beyond the health container: the appendage that grows
//! out of an infected body, and the husk that takes a dead one's place.
//!
//! Rules: `docs/specs/afflictions.md` §7.2 (on death), §7.2.1 (appendages).

use abyssal_content::characters::LimbType;
use abyssal_content::jobs::{CharacterInfo, Team};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::enemy::{EnemyAis, EnemyEvent, EnemyEvents};
use super::ai::items::{entity_of, id_of, world_pos};
use super::characters::health::{AfflictionRegistry, Healths};
use super::characters::ragdoll::{set_pose, warn_err};
use super::characters::{Character, Ragdoll, for_characters, limbs, sever};
use super::info::{Info, info_of};
use super::spawner;
use super::{STEP, creatures};

// Matches original behaviour (`afflictions.md` §7.2).
/// Stun of a new husk, and the time until it is heard (s).
const RISING: f32 = 5.0;
/// Monsters leave its bearer alone.
const IGNORED: &str = "ignoredbyenemyai";

/// New husks that are about to be heard: seconds left.
#[derive(Resource, Debug, Default)]
pub(crate) struct Rising(Vec<(Entity, f32)>);

/// An infection gives a character its appendage, or takes it away
/// (§7.2 steps 4–5).
pub(crate) fn appendage(world: &mut World, e: Entity, affliction: &str, attach: bool) {
    if !attach {
        limbs::detach(world, e, affliction);
        super::effects::limbs::compile(world, e);
        return;
    }
    let (Some(prefabs), Some(species)) = (
        spawner::content(world),
        world.get::<Character>(e).map(|c| c.species.clone()),
    ) else {
        return;
    };
    match prefabs.husk_appendage(&species, affliction) {
        Some((a, at)) => {
            limbs::attach(world, e, a, at);
            super::effects::limbs::compile(world, e);
        }
        None => super::effects::report(
            world,
            format!("{species}: no husk appendage for \"{affliction}\""),
        ),
    }
}

/// A severed joint that no living body can lose: the dead one stays dead.
fn torn_apart(rd: &Ragdoll) -> bool {
    rd.joints.iter().enumerate().any(|(i, j)| {
        j.as_ref().is_some_and(|j| {
            let alive = rd
                .params
                .joints
                .get(i)
                .is_none_or(|p| p.can_be_severed_alive);
            j.severed && (!alive || !sever::can_sever_alive(rd, j.limb_b, false))
        })
    })
}

/// The info of the husk: that of the dead one, its skin tinted by the
/// infection, on nobody's side.
fn husk_info(world: &World, e: Entity, affliction: &str) -> Option<CharacterInfo> {
    let mut info = info_of(world, e)?.clone();
    info.team = Team::None;
    let tint = super::presentation::body_tint_of(world, e, affliction).unwrap_or([0; 4]);
    if let Some(head) = &mut info.head {
        let strength = f32::from(tint[3]) / 255.0;
        for (c, t) in head
            .choice
            .skin_color
            .iter_mut()
            .zip([tint[0], tint[1], tint[2], 255])
        {
            let v = f32::from(*c) + (f32::from(t) - f32::from(*c)) * strength;
            *c = v as u8;
        }
    }
    Some(info)
}

/// A dead character rises as a husk (§7.2 "On death").
pub(crate) fn transform(world: &mut World, e: Entity, affliction: &str) {
    if spawner::is_leaving(world, e) || world.get::<Character>(e).is_none_or(|c| c.removed) {
        return;
    }
    if world.get::<Ragdoll>(e).is_none_or(torn_apart) {
        return;
    }
    let Some(prefabs) = spawner::content(world) else {
        super::effects::report(world, "husk infection: no character prefabs".to_owned());
        return;
    };
    let husk = world
        .get_resource::<AfflictionRegistry>()
        .and_then(|r| r.0.get(affliction)?.husk.clone());
    let (Some(husk), Some(old)) = (husk, world.get::<Character>(e).cloned()) else {
        return;
    };
    super::characters::disable_characters(world, &[e]);
    spawner::queue_removal(world, e);
    let name = prefabs.husked_species(&old.species, &husk.husked_species_name);
    if prefabs.get(&name).is_none() {
        tracing::error!(
            "{} cannot turn into a husk: no species \"{name}\"",
            old.species
        );
        return;
    }
    let position = world_pos(world, e).unwrap_or_default();
    let info = husk_info(world, e, affliction);
    let seed = spawner::random_seed(world);
    let made = match &info {
        // With an info it carries only what the dead one did.
        Some(_) => creatures::spawn_bare(world, &prefabs, &name, position, &seed),
        None => creatures::spawn(world, &prefabs, &name, position, &seed),
    };
    let new = match made {
        Ok(id) => id,
        Err(err) => {
            tracing::error!("{name}: {err}");
            return;
        }
    };
    let Some(h) = entity_of(world, new) else {
        return;
    };
    if let Some(info) = info {
        world.entity_mut(h).insert(Info(info));
    }
    // It never plays dead: people do not.
    let plays_dead = world
        .get_resource::<EnemyAis>()
        .and_then(|a| a.0.get(&e))
        .is_some_and(|en| en.can_play_dead);
    if let Some(en) = world
        .get_resource_mut::<EnemyAis>()
        .as_mut()
        .and_then(|a| a.0.get_mut(&h))
    {
        en.can_play_dead = plays_dead;
    }
    // Whom monsters leave alone they leave alone as a husk too.
    if super::characters::drag::ability_flag(world, e, IGNORED)
        && let Some(health) = world
            .get_resource_mut::<Healths>()
            .and_then(|h| h.into_inner().0.get_mut(&new))
    {
        health.flags.push(IGNORED.to_owned());
    }
    lose_the_same_limbs(world, e, h);
    if husk.control_husk {
        spawner::transfer_control(world, e, h);
    }
    take_the_pose(world, e, h);
    if husk.transfer_buffs {
        let buffs = spawner::afflictions(world, e)
            .into_iter()
            .filter(|a| a.buff);
        spawner::apply_all(world, h, buffs, 1.0);
    }
    spawner::move_slots(world, old.id, new, true);
    spawner::stun(world, h, RISING);
    world
        .get_resource_or_insert_with(Rising::default)
        .0
        .push((h, RISING));
    tracing::info!(
        "{} (id {}) turned into {name} (id {})",
        old.species,
        old.id.0,
        new.0
    );
}

/// The husk lacks the limbs its body had lost.
fn lose_the_same_limbs(world: &mut World, old: Entity, new: Entity) {
    let ends = |world: &World, e: Entity| -> Vec<Option<(LimbType, LimbType, bool)>> {
        world.get::<Ragdoll>(e).map_or_else(Vec::new, |rd| {
            let of = |l: usize| rd.limbs.get(l).map(|l| l.limb_type);
            rd.joints
                .iter()
                .map(|j| {
                    let j = j.as_ref()?;
                    Some((of(j.limb_a)?, of(j.limb_b)?, j.severed))
                })
                .collect()
        })
    };
    let husk = ends(world, new);
    let lost: Vec<usize> = ends(world, old)
        .into_iter()
        .flatten()
        .filter(|(_, _, severed)| *severed)
        .filter_map(|(a, b, _)| {
            husk.iter()
                .position(|j| j.is_some_and(|(x, y, _)| x == a && y == b))
        })
        .collect();
    for_characters(world, &[new], |cx, _, rd| {
        for &j in &lost {
            if rd.joints[j].as_ref().is_some_and(|j| !j.severed) {
                rd.sever(cx.solver, j, cx.rng);
            }
        }
    });
}

/// The husk lies exactly as the body did.
fn take_the_pose(world: &mut World, old: Entity, new: Entity) {
    struct Pose {
        kind: LimbType,
        position: abyssal_physics::Vec2,
        angle: f32,
        velocity: abyssal_physics::Vec2,
        spin: f32,
    }
    let mut poses: Vec<Pose> = Vec::new();
    let mut centre = None;
    for_characters(world, &[old], |cx, _, rd| {
        centre = rd.collider_pose(cx.solver).map(|p| p.position);
        for l in &rd.limbs {
            if let Some(b) = cx.solver.body(l.body) {
                poses.push(Pose {
                    kind: l.limb_type,
                    position: b.position(),
                    angle: b.angle(),
                    velocity: b.linear_velocity(),
                    spin: b.angular_velocity(),
                });
            }
        }
    });
    let same_space = {
        let sub = |e: Entity| world.get::<Ragdoll>(e).map(|r| r.sub);
        sub(old) == sub(new)
    };
    let Some(centre) = centre.filter(|_| same_space) else {
        return;
    };
    for_characters(world, &[new], |cx, _, rd| {
        for l in &mut rd.limbs {
            if l.limb_type == LimbType::None {
                set_pose(cx.solver, l.body, &mut l.prev, centre, 0.0);
                continue;
            }
            let Some(p) = poses.iter().find(|p| p.kind == l.limb_type) else {
                continue;
            };
            set_pose(cx.solver, l.body, &mut l.prev, p.position, p.angle);
            warn_err(
                "velocity",
                cx.solver.set_linear_velocity(l.body, p.velocity),
            );
            warn_err(
                "angular velocity",
                cx.solver.set_angular_velocity(l.body, p.spin),
            );
        }
    });
}

/// One tick: new husks make themselves heard when their stun ends.
pub(crate) fn update(world: &mut World) {
    let Some(mut rising) = world
        .get_resource_mut::<Rising>()
        .filter(|r| !r.0.is_empty())
    else {
        return;
    };
    let mut heard = Vec::new();
    rising.0.retain_mut(|(e, t)| {
        *t -= STEP as f32;
        if *t <= 0.0 {
            heard.push(*e);
        }
        *t > 0.0
    });
    for e in heard {
        if let Some(character) = id_of(world, e)
            && let Some(mut events) = world.get_resource_mut::<EnemyEvents>()
        {
            events.0.push(EnemyEvent::IdleSound { character });
        }
    }
}
