// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Running ability groups: when a trigger is raised, when a talent becomes
//! active, and by time.
//! Rules: docs/specs/talents/03-abilities.md §2.3–§2.5, §3.

use std::sync::Arc;

use abyssal_content::talents::TalentPrefab;
use abyssal_content::talents::program::{
    Ability, AbilityKind, Group, GroupStart, TalentProgram, Trigger,
};
use bevy_ecs::prelude::{Entity, World};

use super::hooks::{AbilityHooks, AbilityObject};
use super::{AbilityKey, GroupState, TalentBody, abilities, conditions};
use crate::sim::EntityOrder;
use crate::sim::characters::Character;

/// An instance whose groups run, without borrowing the world.
struct Running {
    prefab: Arc<TalentPrefab>,
    program: Arc<TalentProgram>,
    serial: u32,
}

fn instance(world: &World, who: Entity, i: usize) -> Option<Running> {
    let x = world.get::<TalentBody>(who)?.instances.get(i)?;
    Some(Running {
        prefab: Arc::clone(&x.prefab),
        program: Arc::clone(&x.program),
        serial: x.serial,
    })
}

fn count(world: &World, who: Entity) -> usize {
    world
        .get::<TalentBody>(who)
        .map_or(0, |b| b.instances.len())
}

fn with_group<R>(
    world: &mut World,
    who: Entity,
    serial: u32,
    group: usize,
    f: impl FnOnce(&mut GroupState) -> R,
) -> Option<R> {
    let mut body = world.get_mut::<TalentBody>(who)?;
    let x = body.instances.iter_mut().find(|x| x.serial == serial)?;
    Some(f(x.groups.get_mut(group)?))
}

/// The owner is fit for an ability (§3.1).
fn viable(world: &World, who: Entity, ability: &Ability) -> bool {
    !ability.requires_alive || world.get::<Character>(who).is_some_and(|c| c.alive)
}

/// What an ability needs to know of its place.
pub(super) struct Cx<'a> {
    pub key: AbilityKey,
    pub owner: Entity,
    pub talent: &'a TalentPrefab,
    pub ability: &'a Ability,
    /// The time its status effects run for (§3.4).
    pub dt: f32,
}

fn each<'a>(
    r: &'a Running,
    who: Entity,
    group: usize,
    list: &'a [Ability],
    fallback: bool,
    dt: f32,
) -> impl Iterator<Item = Cx<'a>> {
    list.iter().enumerate().map(move |(i, ability)| Cx {
        key: AbilityKey {
            owner: who,
            serial: r.serial,
            group: group as u16,
            fallback,
            index: i as u16,
        },
        owner: who,
        talent: &r.prefab,
        ability,
        dt,
    })
}

/// The abilities a group runs: those for matched conditions or the others.
fn chosen(group: &Group, matched: bool) -> (&[Ability], bool) {
    if matched {
        (&group.main, false)
    } else {
        (&group.fallback, true)
    }
}

/// Runs the groups of a character that wait for a trigger (§2.4).
pub(super) fn trigger(
    world: &mut World,
    who: Entity,
    trigger: Trigger,
    mut object: Option<&mut AbilityObject>,
) {
    // Talents given meanwhile start with the next trigger.
    for i in 0..count(world, who) {
        if let Some(r) = instance(world, who, i) {
            trigger_one(world, who, &r, trigger, object.as_deref_mut());
        }
    }
}

/// Changes the object's value as the groups would, and nothing else (§2.4
/// "preview").
pub(super) fn preview(world: &World, who: Entity, trigger: Trigger, object: &mut AbilityObject) {
    let Some(body) = world.get::<TalentBody>(who) else {
        return;
    };
    for x in &body.instances {
        for (group, state) in x.program.groups.iter().zip(&x.groups) {
            if group.start != GroupStart::Trigger(trigger) || state.triggered >= group.max_triggers
            {
                continue;
            }
            let matched = group
                .conditions
                .iter()
                .all(|c| conditions::holds(world, who, c, object));
            for a in chosen(group, matched).0 {
                if let (AbilityKind::ModifyValue { added, multiply }, Some(v)) =
                    (&a.kind, &mut object.value)
                    && viable(world, who, a)
                {
                    *v = (*v + added) * multiply;
                }
            }
        }
    }
}

/// The crew variant: a talent that does not stack acts once.
pub(super) fn trigger_crew(
    world: &mut World,
    crew: &[Entity],
    trigger: Trigger,
    object: &mut AbilityObject,
) {
    let mut done: Vec<Arc<TalentPrefab>> = Vec::new();
    for &who in crew {
        for i in 0..count(world, who) {
            let Some(r) = instance(world, who, i) else {
                continue;
            };
            if !r.prefab.stacks {
                if done.iter().any(|d| Arc::ptr_eq(d, &r.prefab)) {
                    continue;
                }
                done.push(Arc::clone(&r.prefab));
            }
            trigger_one(world, who, &r, trigger, Some(object));
        }
    }
}

fn trigger_one(
    world: &mut World,
    who: Entity,
    r: &Running,
    trigger: Trigger,
    mut object: Option<&mut AbilityObject>,
) {
    for (g, group) in r.program.groups.iter().enumerate() {
        if group.start != GroupStart::Trigger(trigger) {
            continue;
        }
        let spent = with_group(world, who, r.serial, g, |s| {
            s.triggered >= group.max_triggers
        });
        if spent != Some(false) {
            continue;
        }
        let matched = group
            .conditions
            .iter()
            .all(|c| conditions::matches(world, who, c, object.as_deref(), true));
        let (list, fallback) = chosen(group, matched);
        for cx in each(r, who, g, list, fallback, 1.0) {
            if viable(world, who, cx.ability) {
                abilities::apply(world, &cx, object.as_deref_mut());
            }
        }
        if !list.is_empty() {
            with_group(world, who, r.serial, g, |s| {
                s.triggered = s.triggered.saturating_add(1);
            });
        }
    }
}

/// Activates a new instance (§2.3): `first` = the talent was unlocked now,
/// not brought back with a new body.
pub(super) fn activate(world: &mut World, who: Entity, serial: u32, first: bool) {
    let at = world
        .get::<TalentBody>(who)
        .and_then(|b| b.instances.iter().position(|x| x.serial == serial));
    let Some(r) = at.and_then(|i| instance(world, who, i)) else {
        return;
    };
    for (g, group) in r.program.groups.iter().enumerate() {
        let GroupStart::Trigger(t) = group.start else {
            continue;
        };
        if t == Trigger::None
            && !group
                .conditions
                .iter()
                .all(|c| conditions::matches(world, who, c, None, false))
        {
            continue;
        }
        for (list, fallback) in [(&group.main, false), (&group.fallback, true)] {
            for cx in each(&r, who, g, list, fallback, 1.0) {
                abilities::activate(world, &cx, first);
            }
        }
    }
}

/// `OnRagdoll`: a body let itself fall since the last tick.
fn watch_ragdolls(world: &mut World) {
    if !super::hooks::wanted(world, Trigger::OnRagdoll) {
        return;
    }
    for e in world.resource::<EntityOrder>().characters.clone() {
        let Some(now) = world.get::<Character>(e).map(|c| c.ragdolled) else {
            continue;
        };
        let Some(mut body) = world.get_mut::<TalentBody>(e) else {
            continue;
        };
        let before = std::mem::replace(&mut body.ragdolled, now);
        let hangs = world
            .get::<crate::sim::ropes::RopeFlags>(e)
            .is_some_and(|f| f.hanging);
        if now && !before && !hangs {
            super::hooks::raise_plain(world, e, Trigger::OnRagdoll);
        }
    }
}

/// The groups that run by time (§2.5), for every enabled character in list
/// order, dead ones too.
pub(crate) fn update_intervals(world: &mut World) {
    watch_ragdolls(world);
    if !world
        .get_resource::<AbilityHooks>()
        .is_some_and(|h| h.intervals)
    {
        return;
    }
    let who: Vec<Entity> = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .filter(|&e| {
            world.get::<TalentBody>(e).is_some_and(|b| b.intervals)
                && world
                    .get::<Character>(e)
                    .is_some_and(|c| c.enabled && !c.removed)
        })
        .collect();
    let dt = crate::sim::STEP as f32;
    for e in who {
        let mut i = 0;
        // Instances added meanwhile run too.
        while i < count(world, e) {
            if let Some(r) = instance(world, e, i) {
                update_instance(world, e, &r, dt);
            }
            i += 1;
        }
    }
}

fn update_instance(world: &mut World, who: Entity, r: &Running, dt: f32) {
    for (g, group) in r.program.groups.iter().enumerate() {
        let GroupStart::Interval { interval, delay } = group.start else {
            continue;
        };
        let state = with_group(world, who, r.serial, g, |s| {
            s.timer += dt;
            (s.timer, s.triggered)
        });
        let Some((elapsed, triggered)) = state else {
            return;
        };
        if elapsed < interval {
            continue;
        }
        let holds = triggered < group.max_triggers
            && group
                .conditions
                .iter()
                .all(|c| conditions::matches(world, who, c, None, false));
        let mut matched = with_group(world, who, r.serial, g, |s| {
            s.delay = if holds { s.delay + elapsed } else { 0.0 };
            holds && s.delay >= delay
        })
        .unwrap_or(false);
        let has_fallback = !group.fallback.is_empty();
        let (list, fallback) = chosen(group, matched || !has_fallback);
        matched |= has_fallback;
        for cx in each(r, who, g, list, fallback, elapsed) {
            if viable(world, who, cx.ability) {
                abilities::update(world, &cx, matched);
            }
        }
        with_group(world, who, r.serial, g, |s| {
            if matched {
                s.triggered = s.triggered.saturating_add(1);
            }
            s.timer = 0.0;
        });
    }
}
