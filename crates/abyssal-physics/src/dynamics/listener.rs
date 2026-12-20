// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Collision events: the caller's hooks into the step.
//!
//! Rules: docs/specs/physics.md §4.5 D23 (begin handlers may veto), D24
//! (separation handlers), D25 (pre-solve on every non-sensor update), §4.7
//! D31 (joint broke event).
//!
//! The original attaches handler lists to fixtures and bodies. Here a fixture
//! or body opts in with its `events` flag and the world calls the matching
//! method of one [`ContactListener`] the caller passes in, in the original's
//! order: fixture A, fixture B, body A, body B. Handlers get read access to the
//! world; they cannot change it (the original's world is locked during the
//! step too), so game reactions are queued by the caller.

use super::arena::{BodyHandle, ContactHandle, FixtureHandle, JointHandle};
use super::contact_solver::ContactImpulse;
use super::world::World;
use crate::collision::Manifold;

/// Receives collision events. Every method has a default that does nothing
/// (and lets contacts collide).
pub trait ContactListener {
    /// Fixture-level begin handler, called when a contact starts touching and
    /// `fixture` has events enabled. Return false to veto: the contact is
    /// disabled for this step and stays "not touching", so the handlers run
    /// again next step while the shapes overlap (D23).
    fn fixture_collision(
        &mut self,
        world: &World,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        let _ = (world, contact, fixture, other);
        true
    }

    /// Body-level begin handler (after both fixture handlers), called when
    /// `body` has events enabled. `fixture` belongs to `body`.
    fn body_collision(
        &mut self,
        world: &World,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        let _ = (world, contact, body, fixture, other);
        true
    }

    /// Fixture-level separation handler: a touching contact stopped touching
    /// or is being destroyed (D24). Not called for vetoed contacts.
    fn fixture_separation(
        &mut self,
        world: &World,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        let _ = (world, contact, fixture, other);
    }

    /// Body-level separation handler.
    fn body_separation(
        &mut self,
        world: &World,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        let _ = (world, contact, body, fixture, other);
    }

    /// Called after every update of a non-sensor contact, touching or not
    /// (D25). Return false to disable the contact for this step.
    fn pre_solve(
        &mut self,
        world: &World,
        contact: ContactHandle,
        old_manifold: &Manifold,
    ) -> bool {
        let _ = (world, contact, old_manifold);
        true
    }

    /// Called for every solved contact of an island with the impulses applied.
    fn post_solve(&mut self, world: &World, contact: ContactHandle, impulse: &ContactImpulse) {
        let _ = (world, contact, impulse);
    }

    /// A breakable joint exceeded its break point and was disabled (D31).
    /// `force` is the reaction force magnitude that broke it.
    fn joint_broke(&mut self, world: &World, joint: JointHandle, force: f32) {
        let _ = (world, joint, force);
    }
}

/// A listener that ignores every event.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoListener;

impl ContactListener for NoListener {}
