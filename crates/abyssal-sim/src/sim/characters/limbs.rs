// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Limbs that come, go and hide while a character lives: husk appendages
//! and the hiding of limbs by status effects.
//!
//! Rules: `docs/specs/afflictions.md` §7.2.1 (appendages),
//! `docs/specs/status-effects.md` §11.5 (hiding), `docs/specs/ragdoll.md`
//! §2.1, §2.9 (what a limb is made of).

use std::sync::Arc;

use abyssal_content::afflictions::AttachLimb;
use abyssal_content::characters::{CharacterPrefab, HuskAppendage, LimbType};
use abyssal_physics::{NoListener, World as Solver};
use bevy_ecs::prelude::{Component, Entity, World};

use super::build::{create_joint, create_limb, limb_filter};
use super::ragdoll::{Limb, Ragdoll, pose, set_pose, warn_err};
use super::{Character, for_characters};

/// Largest limb id (`ragdoll.md` §2.2).
const MAX_LIMBS: usize = 256;

/// One appendage on a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    /// The husk affliction it belongs to.
    pub affliction: String,
    /// Its first limb.
    pub first: usize,
    /// Number of its limbs.
    pub limbs: usize,
    /// Its first joint.
    pub first_joint: usize,
    /// Number of its joints.
    pub joints: usize,
}

/// The appendages of a character, in the order they grew.
#[derive(Component, Debug, Clone, Default, PartialEq, Eq)]
pub struct Appendages(pub Vec<Attached>);

/// A limb that is hidden for a while (§11.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Concealed {
    /// Seconds left; `None` until something shows it again.
    pub timer: Option<f32>,
    /// Its own `ignorecollisions`.
    pub ignored_collisions: bool,
}

fn set_filter(solver: &mut Solver, l: &Limb, ignore: bool, mask: u32) {
    let mut f = limb_filter(ignore);
    if !ignore && mask != 0 {
        f.mask = mask;
    }
    warn_err(
        "limb categories",
        solver.set_collision_categories(l.body, f.categories),
    );
    warn_err("limb mask", solver.set_collides_with(l.body, f.mask));
}

/// Hides a limb and switches it off; `duration` 0 = for good.
pub(super) fn conceal(solver: &mut Solver, l: &mut Limb, duration: f32) {
    if l.hidden || l.concealed.is_some() {
        return;
    }
    l.concealed = Some(Concealed {
        timer: (duration > 0.0).then_some(duration),
        ignored_collisions: l.ignore_collisions,
    });
    l.hidden = true;
    l.ignore_collisions = true;
    set_filter(solver, l, true, 0);
}

/// Shows a concealed limb again.
fn reveal(solver: &mut Solver, l: &mut Limb, mask: u32) {
    let Some(c) = l.concealed.take() else {
        return;
    };
    l.hidden = false;
    l.ignore_collisions = c.ignored_collisions;
    set_filter(solver, l, c.ignored_collisions, mask);
}

/// One tick of a limb of a living body: its hiding runs out.
pub(super) fn tick(solver: &mut Solver, l: &mut Limb, mask: u32, dt: f32) {
    let Some(Concealed { timer: Some(t), .. }) = &mut l.concealed else {
        return;
    };
    if *t > 0.0 {
        *t -= dt;
    } else {
        reveal(solver, l, mask);
    }
}

/// `<HideLimb>` on limb `limb` of a character.
pub(crate) fn hide(world: &mut World, e: Entity, limb: usize, duration: f32) {
    for_characters(world, &[e], |cx, _, rd| {
        if let Some(l) = rd.limbs.get_mut(limb) {
            conceal(cx.solver, l, duration);
        }
    });
}

/// Hides every limb of a type until [`show_hidden`]; they still collide.
pub(crate) fn hide_type(world: &mut World, e: Entity, t: LimbType) {
    for_characters(world, &[e], |_, _, rd| {
        for l in rd.limbs.iter_mut().filter(|l| l.limb_type == t) {
            if !l.hidden && l.concealed.is_none() {
                l.concealed = Some(Concealed {
                    timer: None,
                    ignored_collisions: l.ignore_collisions,
                });
                l.hidden = true;
            }
        }
    });
}

/// Shows every limb again that is hidden for a while.
pub(crate) fn show_hidden(world: &mut World, e: Entity) {
    for_characters(world, &[e], |cx, _, rd| {
        let mask = rd.categories;
        for l in &mut rd.limbs {
            reveal(cx.solver, l, mask);
        }
    });
}

/// Puts an appendage on a character; false when no limb holds it.
pub(crate) fn attach(
    world: &mut World,
    e: Entity,
    appendage: &HuskAppendage,
    at: Option<&AttachLimb>,
) -> bool {
    let mut attached = None;
    for_characters(world, &[e], |cx, ch, rd| {
        attached = grow(cx.solver, ch, rd, appendage, at);
    });
    let Some(attached) = attached else {
        return false;
    };
    let mut list = world.get::<Appendages>(e).cloned().unwrap_or_default();
    list.0.push(attached);
    // The armour of the new limbs is read with the next refresh.
    world
        .entity_mut(e)
        .insert(list)
        .remove::<super::armour::OwnModifiers>();
    true
}

fn grow(
    solver: &mut Solver,
    ch: &Character,
    rd: &mut Ragdoll,
    appendage: &HuskAppendage,
    at: Option<&AttachLimb>,
) -> Option<Attached> {
    let severed: Vec<bool> = rd.limbs.iter().map(|l| l.severed).collect();
    // Limbs that could not be set up have no place in the numbering.
    Arc::make_mut(&mut rd.params).limbs.truncate(rd.limbs.len());
    let fitted = appendage.fit(&rd.params.limbs, at, &|i| {
        severed.get(i).copied().unwrap_or(true)
    });
    if fitted.limbs.is_empty() || rd.limbs.len() + fitted.limbs.len() > MAX_LIMBS {
        return None;
    }
    let left = rd.dir < 0.0;
    if left {
        rd.flip(solver);
    }
    let mut attached = Attached {
        affliction: appendage.affliction.clone(),
        first: rd.limbs.len(),
        limbs: 0,
        first_joint: rd.joints.len(),
        joints: 0,
    };
    let mut issues = Vec::new();
    for (p, start) in fitted.limbs {
        match create_limb(
            solver,
            &p,
            rd.params.limb_scale,
            u64::from(ch.id.0),
            &mut issues,
        ) {
            Ok(mut l) => {
                let at = pose(solver, rd.limbs[start].body);
                set_pose(solver, l.body, &mut l.prev, at.position, at.angle);
                if !ch.enabled || rd.simple_physics {
                    warn_err("limb", solver.set_enabled(l.body, false, &mut NoListener));
                }
                rd.mass += l.mass;
                rd.limbs.push(l);
                Arc::make_mut(&mut rd.params).limbs.push(p);
                attached.limbs += 1;
            }
            Err(e) => {
                tracing::error!("{}: husk appendage: {e}", ch.species);
                break;
            }
        }
    }
    for issue in issues {
        tracing::warn!("{}: husk appendage: {issue}", ch.species);
    }
    for j in fitted.joints {
        if j.limb1.max(j.limb2) as usize >= rd.limbs.len() {
            continue;
        }
        match create_joint(solver, &j, &rd.limbs, rd.params.joint_scale) {
            Ok(joint) => {
                if rd.simple_physics {
                    warn_err("joint", solver.set_joint_enabled(joint.handle, false));
                }
                rd.joints.push(Some(joint));
                Arc::make_mut(&mut rd.params).joints.push(j);
                attached.joints += 1;
            }
            Err(e) => tracing::error!("{}: husk appendage: {e}", ch.species),
        }
    }
    if left {
        rd.flip(solver);
    }
    rd.anim.disabled.resize(rd.limbs.len(), false);
    (attached.limbs > 0).then_some(attached)
}

/// Takes the appendage of an affliction off a character.
pub(crate) fn detach(world: &mut World, e: Entity, affliction: &str) {
    let Some(mut list) = world.get::<Appendages>(e).cloned() else {
        return;
    };
    let Some(k) = list
        .0
        .iter()
        .position(|a| a.affliction.eq_ignore_ascii_case(affliction))
    else {
        return;
    };
    let gone = list.0.remove(k);
    for later in &mut list.0[k..] {
        later.first -= gone.limbs;
        later.first_joint -= gone.joints;
    }
    for_characters(world, &[e], |cx, _, rd| shrink(cx.solver, rd, &gone));
    world
        .entity_mut(e)
        .insert(list)
        .remove::<super::armour::OwnModifiers>();
}

fn shrink(solver: &mut Solver, rd: &mut Ragdoll, gone: &Attached) {
    let joints = gone.first_joint..(gone.first_joint + gone.joints).min(rd.joints.len());
    for j in rd.joints.drain(joints.clone()).flatten() {
        warn_err("joint", solver.destroy_joint(j.handle));
    }
    Arc::make_mut(&mut rd.params).joints.drain(joints);
    let limbs = gone.first..(gone.first + gone.limbs).min(rd.limbs.len());
    for l in rd.limbs.drain(limbs.clone()) {
        rd.mass -= l.mass;
        if let Some(j) = l.pull_joint {
            warn_err("pull joint", solver.destroy_joint(j));
        }
        warn_err("limb", solver.destroy_body(l.body, &mut NoListener));
    }
    Arc::make_mut(&mut rd.params).limbs.drain(limbs);
    rd.anim.disabled.resize(rd.limbs.len(), false);
    // Later limbs move down.
    for (i, l) in rd.limbs.iter_mut().enumerate().skip(gone.first) {
        l.id = i;
    }
    for (i, p) in Arc::make_mut(&mut rd.params)
        .limbs
        .iter_mut()
        .enumerate()
        .skip(gone.first)
    {
        p.id = i as i32;
    }
    let moved = |i: &mut usize| {
        if *i >= gone.first {
            *i -= gone.limbs;
        }
    };
    for j in rd.joints.iter_mut().flatten() {
        moved(&mut j.limb_a);
        moved(&mut j.limb_b);
    }
    for j in &mut Arc::make_mut(&mut rd.params).joints {
        for l in [&mut j.limb1, &mut j.limb2] {
            if *l >= gone.first as i32 {
                *l -= gone.limbs as i32;
            }
        }
    }
}

impl crate::sim::Simulation {
    /// The character has a husk appendage.
    pub fn has_appendage(&self, id: crate::EntityId) -> bool {
        crate::sim::ai::items::entity_of(self.world(), id)
            .and_then(|e| self.world().get::<Appendages>(e))
            .is_some_and(|a| !a.0.is_empty())
    }
}

/// The appendages a husk is born with.
pub(super) fn grow_natural(world: &mut World, e: Entity, prefab: &CharacterPrefab) {
    if !prefab.params.husk || !prefab.params.use_husk_appendage {
        return;
    }
    let reg = world
        .get_resource::<super::health::AfflictionRegistry>()
        .map(|r| r.0.clone());
    for a in prefab
        .husk_appendages
        .iter()
        .filter(|a| !a.only_from_afflictions)
    {
        let husk = reg
            .as_ref()
            .and_then(|r| r.get(&a.affliction))
            .and_then(|p| p.husk.as_ref());
        match husk {
            Some(h) => {
                attach(world, e, a, h.attach_limb.as_ref());
            }
            None => tracing::error!(
                "{}: no husk affliction \"{}\" for its appendage",
                prefab.identifier,
                a.affliction
            ),
        }
    }
}
