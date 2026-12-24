// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The collision handler of limb and collider bodies, run inside the
//! physics step.
//!
//! Rules: docs/specs/ragdoll.md §8.1 (handlers, locked world), §8.2
//! (vetoes and queueing), §8.4 (normal direction: taken literally from the
//! contact, fixture A → B), §12.2 (contacts on the limbs skipped for one
//! step after a teleport).
//!
//! The submarine body's own handler for the same contacts (physics.md
//! §6.7.2) runs here too, through [`super::sub_contact`].
//!
//! The handler cannot touch the ECS world: it works on a copy of what it
//! needs, taken right before the step, and its results (queued impacts,
//! stairs) are written back right after.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_physics::{
    BodyHandle, BodyType, ContactHandle, ContactListener, FixtureHandle, Manifold, Vec2,
    World as Solver,
};

use crate::EntityId;

use super::env::{CharacterStatics, Outside, StructureKind};
use super::ragdoll::{Part, QueuedImpact};
use super::sub_contact::{Check, CheckInput, character_check};

/// What the handler knows about one character during the step.
#[derive(Debug, Clone)]
pub(crate) struct ContactChar {
    /// Submarine the character is in (`None`: outside).
    pub sub: Option<usize>,
    /// It has a current hull.
    pub has_hull: bool,
    /// Ragdoll `canentersubmarine` is `Partial`.
    pub partial: bool,
    /// Ragdoll `canentersubmarine`.
    pub can_enter: abyssal_content::characters::CanEnterSubmarine,
    /// Limb `canentersubmarine` by limb id.
    pub limb_can_enter: Vec<bool>,
    /// Collider velocity at the start of the step.
    pub collider_velocity: Vec2,
    /// Collider bottom (§6.4) at the start of the step.
    pub collider_bottom: f32,
    /// Collider centre y.
    pub collider_y: f32,
    /// Ignore platforms.
    pub ignore_platforms: bool,
    /// Raw target movement y (no network override).
    pub raw_target_y: f32,
    /// In water.
    pub in_water: bool,
    /// Current stairs; the handler updates it.
    pub stairs: Option<EntityId>,
    /// The slot of the character dragging this one.
    pub dragger: Option<usize>,
    /// Impacts queued during the step.
    pub impacts: Vec<QueuedImpact>,
}

/// The contact listener for one physics step.
pub(crate) struct CharacterContacts<'a> {
    /// Which character body is which (character slot, part).
    pub parts: HashMap<BodyHandle, (usize, Part)>,
    /// Character data by slot.
    pub chars: Vec<ContactChar>,
    /// Submarine bodies and their index.
    pub sub_bodies: HashMap<BodyHandle, usize>,
    /// Submarine body velocities by index.
    pub sub_velocities: Vec<Vec2>,
    /// Structures and hulls.
    pub statics: &'a CharacterStatics,
    /// Bodies whose contacts are disabled for this step.
    pub skip: HashSet<BodyHandle>,
    /// Hulls and gaps for the submarine handler; `None` when every
    /// character is inside a submarine (the check then always vetoes).
    pub outside: Option<&'a Outside<'a>>,
    /// Deferred entries found during the step: character slot, hull index.
    pub entries: Vec<(usize, usize)>,
    /// Limb impacts the submarines queued: sub, slot, limb id, velocity,
    /// point, record number.
    pub limb_hits: Vec<(usize, usize, usize, Vec2, Vec2, u64)>,
    /// Held shields and the slots of their holders.
    pub pushers: HashMap<BodyHandle, Option<usize>>,
    /// Barriers and which characters (by slot) they let through.
    pub fences: HashMap<BodyHandle, Vec<bool>>,
    /// The record counter shared with the level-impact layer, so limb and
    /// level records keep their event order (physics.md §6.8.6).
    pub seq: &'a std::cell::Cell<u64>,
}

impl CharacterContacts<'_> {
    /// The submarine body's handler (physics.md §6.7.1): the character
    /// check for colliders and limbs, and the limb impact queue.
    fn submarine_side(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        sub: usize,
        sub_body: BodyHandle,
        other: FixtureHandle,
    ) -> bool {
        let Some(other_body) = world.fixture(other).map(|f| f.body()) else {
            return true;
        };
        // Items, projectiles, level and other subs: §6.2 (not handled here).
        let Some(&(slot, part)) = self.parts.get(&other_body) else {
            return true;
        };
        let Some(c) = self.chars.get(slot) else {
            return true;
        };
        let wm = world.world_manifold(contact).unwrap_or_default();
        let check = if c.sub.is_some() {
            Check::Pass
        } else {
            let Some(outside) = self.outside else {
                return true;
            };
            let Some(ct) = world.contact(contact) else {
                return true;
            };
            let (fa, fb) = (ct.fixture_a(), ct.fixture_b());
            let b_part = world
                .fixture(fb)
                .and_then(|f| self.parts.get(&f.body()))
                .filter(|(s, _)| *s == slot)
                .map(|&(_, p)| p);
            let a_all_holes = world.fixture(fa).is_some_and(|f| {
                self.sub_bodies.contains_key(&f.body())
                    && outside.all_holes(EntityId(f.user_data as u16))
            });
            let input = CheckInput {
                inside: false,
                can_enter: c.can_enter,
                b_is_collider: matches!(b_part, Some(Part::Collider(_))),
                b_is_blocked_limb: matches!(b_part, Some(Part::Limb(i))
                    if !c.limb_can_enter.get(i).copied().unwrap_or(true)),
                a_all_holes,
                normal: wm.normal,
                point: wm.points[0],
                collider_velocity: c.collider_velocity,
            };
            character_check(outside.env(), sub, &input)
        };
        let collide = match check {
            Check::Collide => true,
            Check::Pass => false,
            Check::Enter(hull) => {
                self.entries.push((slot, hull));
                false
            }
        };
        if collide && let Part::Limb(limb) = part {
            let v = |b: BodyHandle| world.body(b).map_or(Vec2::ZERO, |b| b.linear_velocity());
            let velocity = v(sub_body) - v(other_body);
            let seq = self.seq.get();
            self.seq.set(seq + 1);
            self.limb_hits
                .push((sub, slot, limb, velocity, wm.points[0], seq));
        }
        collide
    }

    /// §8.2 for one side of a contact.
    fn handle(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        slot: usize,
        own: Part,
        own_body: BodyHandle,
        other: FixtureHandle,
    ) -> bool {
        let Some(other_fixture) = world.fixture(other) else {
            return true;
        };
        let other_body = other_fixture.body();
        // A shield does not block who holds it.
        if let Some(holder) = self.pushers.get(&other_body) {
            return *holder != Some(slot);
        }
        // A barrier stops whom it does not know.
        let known = self.fences.get(&other_body);
        if known.is_some_and(|p| p.get(slot).copied().unwrap_or(false)) {
            return false;
        }
        let other_sub = self.sub_bodies.get(&other_body).copied();
        let Some(c) = self.chars.get(slot) else {
            return true;
        };
        // 1. The character's own submarine body.
        if other_sub.is_some() && other_sub == c.sub {
            return false;
        }
        // 2. Hull fixtures.
        let other_id = EntityId(other_fixture.user_data as u16);
        if other_sub.is_some() && self.statics.hulls.contains(&other_id) {
            if c.sub.is_some() {
                return false;
            }
            if c.partial {
                let enters = match own {
                    Part::Collider(_) => false,
                    Part::Limb(i) => c.limb_can_enter.get(i).copied().unwrap_or(true),
                };
                if enters {
                    return false;
                }
            }
        }
        // 3. The collider's velocity, relative to a submarine hit from outside.
        let mut velocity = c.collider_velocity;
        if c.sub.is_none()
            && let Some(s) = other_sub
        {
            velocity -= self.sub_velocities.get(s).copied().unwrap_or(Vec2::ZERO);
        }
        let body = world.body(other_body);
        let structure = if other_sub.is_none() && !self.parts.contains_key(&other_body) {
            body.and_then(|b| {
                self.statics
                    .structures
                    .get(&EntityId(b.user_data as u16))
                    .filter(|_| b.body_type() == BodyType::Static)
            })
        } else {
            None
        };
        let other_dynamic_item = other_sub.is_none()
            && structure.is_none()
            && !self.parts.contains_key(&other_body)
            && body.is_some_and(|b| b.body_type() != BodyType::Static);
        let Some(contact_ref) = world.contact(contact) else {
            return true;
        };
        let manifold = *contact_ref.manifold();
        let wm = world.world_manifold(contact).unwrap_or_default();
        let impact = QueuedImpact {
            own,
            other,
            other_dynamic_item,
            local_normal: manifold.local_normal,
            normal: wm.normal,
            point: wm.points[0],
            velocity,
        };
        // 4. Not a structure.
        let Some(st) = structure.copied() else {
            if !other_fixture.is_sensor()
                && let Some(c) = self.chars.get_mut(slot)
            {
                c.impacts.push(impact);
            }
            return true;
        };
        // 5. A structure of another submarine while inside one.
        if let Some(s) = c.sub
            && s != st.sub
        {
            return false;
        }
        match st.kind {
            // 6. Platforms.
            StructureKind::Platform => {
                let own_y = world.body(own_body).map_or(0.0, |b| b.world_center().y);
                let margin = 0.05;
                if c.ignore_platforms
                    || !c.has_hull
                    || c.collider_bottom < st.top - margin
                    || own_y < st.top - margin
                {
                    return false;
                }
            }
            // 7. Stairs; a dragged body takes them from who drags it.
            StructureKind::Stairs(_) => {
                let id = EntityId(body.map_or(0, |b| b.user_data as u16));
                let dragger = c.dragger.and_then(|d| self.chars.get(d));
                let mut now = c.clone();
                if let Some(d) = dragger {
                    now.stairs = d.stairs;
                }
                let below = dragger
                    .is_some_and(|d| d.collider_bottom < st.bottom + 0.10 && d.raw_target_y < 0.5);
                let decision = if below {
                    Stairs::No
                } else {
                    stair_decision(&now, st.top, st.bottom, &manifold, wm.points[0], id)
                };
                let taken = now.stairs;
                let Some(c) = self.chars.get_mut(slot) else {
                    return true;
                };
                c.stairs = taken;
                match decision {
                    Stairs::Climb => c.stairs = Some(id),
                    Stairs::No => {
                        c.stairs = None;
                        return false;
                    }
                    Stairs::ClimbWithoutContact => return false,
                }
            }
            StructureKind::Wall => {}
        }
        // 8. Queue an impact and collide.
        if let Some(c) = self.chars.get_mut(slot) {
            c.impacts.push(impact);
        }
        true
    }
}

/// Outcome of the stairs rule (§8.2 step 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stairs {
    /// Climb: collide, Stairs = this.
    Climb,
    /// Do not climb: no contact, Stairs = none.
    No,
    /// No contact, Stairs unchanged.
    ClimbWithoutContact,
}

/// §8.2 step 7 a–f.
pub(crate) fn stair_decision(
    c: &ContactChar,
    top: f32,
    bottom: f32,
    manifold: &Manifold,
    first_point: Vec2,
    id: EntityId,
) -> Stairs {
    if c.collider_bottom < bottom + 0.10 && c.raw_target_y < 0.5 {
        return Stairs::No;
    }
    if c.raw_target_y >= 0.0 && c.collider_bottom >= top - 0.80 {
        return Stairs::No;
    }
    if manifold.local_normal.y < 0.0 {
        return if c.stairs == Some(id) {
            Stairs::ClimbWithoutContact
        } else {
            Stairs::No
        };
    }
    if first_point.y > c.collider_y {
        return Stairs::No;
    }
    if c.in_water && c.raw_target_y < 0.5 {
        return Stairs::No;
    }
    Stairs::Climb
}

impl ContactListener for CharacterContacts<'_> {
    fn body_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        _fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        if let Some(&sub) = self.sub_bodies.get(&body) {
            return self.submarine_side(world, contact, sub, body, other);
        }
        let Some(&(slot, part)) = self.parts.get(&body) else {
            return true;
        };
        self.handle(world, contact, slot, part, body, other)
    }

    fn pre_solve(&mut self, world: &Solver, contact: ContactHandle, _old: &Manifold) -> bool {
        if self.skip.is_empty() {
            return true;
        }
        let Some(c) = world.contact(contact) else {
            return true;
        };
        !(self.skip.contains(&c.body_a()) || self.skip.contains(&c.body_b()))
    }
}
