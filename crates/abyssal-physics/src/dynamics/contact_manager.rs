// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception
//
// Ported from Box2D 2.3.1 (https://box2d.org), which carries this notice:
//
// Copyright (c) 2006-2013 Erin Catto http://www.gphysics.com
//
// This software is provided 'as-is', without any express or implied
// warranty.  In no event will the authors be held liable for any damages
// arising from the use of this software.
//
// Permission is granted to anyone to use this software for any purpose,
// including commercial applications, and to alter it and redistribute it
// freely, subject to the following restrictions:
//
// 1. The origin of this software must not be misrepresented; you must not
// claim that you wrote the original software. If you use this software
// in a product, an acknowledgment in the product documentation would be
// appreciated but is not required.
// 2. Altered source versions must be plainly marked as such, and must not be
// misrepresented as being the original software.
// 3. This notice may not be removed or altered from any source distribution.
//
// Altered: ported to Rust and changed as described in docs/specs/physics.md §4 (Abyssal).

//! Contact management (Box2D `b2ContactManager` and `b2Contact::Update`):
//! new pairs from the broad phase, the collide pass, contact destruction and
//! the collision events.
//!
//! Rules: docs/specs/physics.md §1.5 step 4 (collide order and checks), §2.2
//! (filter rule), §4.2 D3/D8 (pair order, body-level pre-filter), §4.5 D23
//! (begin events can veto), D24 (separation events), D25 (re-enable,
//! pre-solve on every non-sensor update), D26 (fixture order), §5 (new
//! contacts at the head of the lists).

use super::arena::{BodyHandle, ContactHandle};
use super::body::BodyType;
use super::contact::{Contact, evaluate, mix_friction, mix_restitution, pair_order};
use super::listener::ContactListener;
use super::world::{ProxyData, World};
use crate::collision::{Manifold, test_overlap};

impl World {
    /// Runs a new-pair search: every buffered proxy is queried and new
    /// contacts are created in discovery order (D3).
    pub(crate) fn find_new_contacts(&mut self) {
        let bodies = &self.bodies;
        let pairs = self
            .broad_phase
            .update_pairs(|query: ProxyData, leaf: ProxyData| {
                // Matches original behaviour (D8): body-level mask pre-filter using
                // the bodies' cached categories and masks.
                let (Some(bq), Some(bl)) = (bodies.get(query.body), bodies.get(leaf.body)) else {
                    return true;
                };
                !(bl.mask_uniform
                    && bq.categories_uniform
                    && ((bl.cached_mask & bq.cached_categories) == 0
                        || (bq.cached_mask & bl.cached_categories) == 0))
            });
        for (a, b) in pairs {
            self.add_pair(a, b);
        }
    }

    fn add_pair(&mut self, proxy_a: ProxyData, proxy_b: ProxyData) {
        let (mut fixture_a, mut index_a, mut body_a) =
            (proxy_a.fixture, proxy_a.child_index, proxy_a.body);
        let (mut fixture_b, mut index_b, mut body_b) =
            (proxy_b.fixture, proxy_b.child_index, proxy_b.body);

        // Fixtures on the same body never collide.
        if body_a == body_b {
            return;
        }

        // Does a contact already exist?
        for &cid in &self.bodies[body_b].contact_edges {
            let c = &self.contacts[cid];
            let other = if c.body_a == body_b {
                c.body_b
            } else {
                c.body_a
            };
            if other != body_a {
                continue;
            }
            let (f_a, f_b, i_a, i_b) = (c.fixture_a, c.fixture_b, c.index_a, c.index_b);
            if f_a == fixture_a && f_b == fixture_b && i_a == index_a && i_b == index_b {
                return;
            }
            if f_a == fixture_b && f_b == fixture_a && i_a == index_b && i_b == index_a {
                return;
            }
        }

        // Does a joint override collision? Is at least one body dynamic?
        if !self.should_collide_bodies(body_b, body_a) {
            return;
        }

        // Fixture filter (groups, categories and masks).
        if !self.fixtures[fixture_a]
            .filter
            .should_collide(&self.fixtures[fixture_b].filter)
        {
            return;
        }

        // Contact creation may swap the fixtures (D26).
        let type_a = self.fixtures[fixture_a].shape.shape_type();
        let type_b = self.fixtures[fixture_b].shape.shape_type();
        let Some(swap) = pair_order(type_a, type_b) else {
            return;
        };
        if swap {
            std::mem::swap(&mut fixture_a, &mut fixture_b);
            std::mem::swap(&mut index_a, &mut index_b);
            std::mem::swap(&mut body_a, &mut body_b);
        }

        let fa = &self.fixtures[fixture_a];
        let fb = &self.fixtures[fixture_b];
        let sensor = fa.is_sensor || fb.is_sensor;
        let contact = Contact {
            fixture_a,
            fixture_b,
            index_a,
            index_b,
            body_a,
            body_b,
            manifold: Manifold::default(),
            island_flag: false,
            touching: false,
            enabled: true,
            filter_flag: false,
            friction: mix_friction(fa.friction, fb.friction),
            restitution: mix_restitution(fa.restitution, fb.restitution),
            tangent_speed: 0.0,
            prev: None,
            next: self.contact_list,
        };
        let id = self.contacts.insert(contact);

        // Insert at the head of the world list.
        if let Some(head) = self.contact_list {
            self.contacts[head].prev = Some(id);
        }
        self.contact_list = Some(id);

        // Connect to the island graph (newest edge first when walked).
        self.bodies[body_a].contact_edges.push(id);
        self.bodies[body_b].contact_edges.push(id);

        // Wake up the bodies.
        if !sensor {
            self.bodies[body_a].set_awake_flag(true);
            self.bodies[body_b].set_awake_flag(true);
        }

        self.contact_count += 1;
    }

    /// At least one body dynamic, and no joint between them with collide
    /// connected off — disabled joints included (D30).
    pub(crate) fn should_collide_bodies(&self, body: BodyHandle, other: BodyHandle) -> bool {
        let b = &self.bodies[body];
        let o = &self.bodies[other];
        if b.body_type != BodyType::Dynamic && o.body_type != BodyType::Dynamic {
            return false;
        }
        for &jid in &b.joint_edges {
            let joint = &self.joints[jid];
            if joint.other_body(body) == Some(other) && !joint.collide_connected {
                return false;
            }
        }
        true
    }

    /// The collide pass over the world contact list, head (newest) first.
    pub(crate) fn collide<L: ContactListener + ?Sized>(&mut self, listener: &mut L) {
        let mut cursor = self.contact_list;
        while let Some(id) = cursor {
            let c = &self.contacts[id];
            let next = c.next;
            let (fixture_a, fixture_b) = (c.fixture_a, c.fixture_b);
            let (index_a, index_b) = (c.index_a, c.index_b);
            let (body_a, body_b) = (c.body_a, c.body_b);
            let filter_flag = c.filter_flag;

            // Skip contacts of disabled bodies.
            if !self.bodies[body_a].enabled || !self.bodies[body_b].enabled {
                cursor = next;
                continue;
            }

            // Is this contact flagged for filtering?
            if filter_flag {
                if !self.should_collide_bodies(body_b, body_a)
                    || !self.fixtures[fixture_a]
                        .filter
                        .should_collide(&self.fixtures[fixture_b].filter)
                {
                    self.destroy_contact(id, listener);
                    cursor = next;
                    continue;
                }
                self.contacts[id].filter_flag = false;
            }

            let ba = &self.bodies[body_a];
            let bb = &self.bodies[body_b];
            let active_a = ba.awake && ba.body_type != BodyType::Static;
            let active_b = bb.awake && bb.body_type != BodyType::Static;

            // At least one body must be awake and dynamic or kinematic.
            if !active_a && !active_b {
                cursor = next;
                continue;
            }

            let proxy_a = self.fixtures[fixture_a]
                .proxies
                .get(index_a)
                .map(|p| p.proxy_id);
            let proxy_b = self.fixtures[fixture_b]
                .proxies
                .get(index_b)
                .map(|p| p.proxy_id);
            let overlap = match (proxy_a, proxy_b) {
                (Some(a), Some(b)) => self.broad_phase.test_overlap(a, b),
                _ => false,
            };

            // Destroy contacts that stopped overlapping in the broad phase.
            if !overlap {
                self.destroy_contact(id, listener);
                cursor = next;
                continue;
            }

            // The contact persists.
            self.update_contact(id, listener);
            cursor = next;
        }
    }

    /// Updates the manifold and touching state of a contact and fires the
    /// begin/separation/pre-solve events.
    fn update_contact<L: ContactListener + ?Sized>(&mut self, id: ContactHandle, listener: &mut L) {
        let c = &mut self.contacts[id];
        let old_manifold = c.manifold;

        // Re-enable this contact (D25).
        c.enabled = true;

        let was_touching = c.touching;
        let (fixture_a, fixture_b) = (c.fixture_a, c.fixture_b);
        let (index_a, index_b) = (c.index_a, c.index_b);
        let (body_a, body_b) = (c.body_a, c.body_b);

        let fa = &self.fixtures[fixture_a];
        let fb = &self.fixtures[fixture_b];
        let sensor = fa.is_sensor || fb.is_sensor;

        let xf_a = self.bodies[body_a].xf;
        let xf_b = self.bodies[body_b].xf;

        let touching;
        if sensor {
            touching = test_overlap(&fa.shape, index_a, &fb.shape, index_b, &xf_a, &xf_b);
            // Sensors don't generate manifolds.
            self.contacts[id].manifold.point_count = 0;
        } else {
            let mut manifold = evaluate(&fa.shape, index_a, &xf_a, &fb.shape, &xf_b);
            touching = manifold.point_count > 0;

            // Match old contact ids to new ones and copy the stored impulses
            // to warm start the solver.
            for mp2 in &mut manifold.points[..manifold.point_count] {
                mp2.normal_impulse = 0.0;
                mp2.tangent_impulse = 0.0;
                let id2 = mp2.id.key();
                if let Some(mp1) = old_manifold.points[..old_manifold.point_count]
                    .iter()
                    .find(|mp1| mp1.id.key() == id2)
                {
                    mp2.normal_impulse = mp1.normal_impulse;
                    mp2.tangent_impulse = mp1.tangent_impulse;
                }
            }
            self.contacts[id].manifold = manifold;

            if touching != was_touching {
                self.bodies[body_a].set_awake_flag(true);
                self.bodies[body_b].set_awake_flag(true);
            }
        }

        self.contacts[id].touching = touching;

        if !was_touching && touching {
            // Matches original behaviour (D23): every handler runs; any false
            // disables the contact for this step and keeps it "not touching".
            if !self.fire_begin(id, listener) {
                let c = &mut self.contacts[id];
                c.enabled = false;
                c.touching = false;
            }
        }

        if was_touching && !touching {
            self.fire_separation(id, listener);
        }

        if !sensor && !listener.pre_solve(self, id, &old_manifold) {
            self.contacts[id].enabled = false;
        }
    }

    /// Begin handlers in the original's order: fixture A (A, B), fixture B
    /// (B, A), body A, body B. Returns false when any handler vetoed.
    fn fire_begin<L: ContactListener + ?Sized>(
        &mut self,
        id: ContactHandle,
        listener: &mut L,
    ) -> bool {
        let c = &self.contacts[id];
        let (fixture_a, fixture_b, body_a, body_b) = (c.fixture_a, c.fixture_b, c.body_a, c.body_b);
        let mut collide = true;
        if self.fixtures[fixture_a].events {
            collide &= listener.fixture_collision(self, id, fixture_a, fixture_b);
        }
        if self.fixtures[fixture_b].events {
            collide &= listener.fixture_collision(self, id, fixture_b, fixture_a);
        }
        if self.bodies[body_a].events {
            collide &= listener.body_collision(self, id, body_a, fixture_a, fixture_b);
        }
        if self.bodies[body_b].events {
            collide &= listener.body_collision(self, id, body_b, fixture_b, fixture_a);
        }
        collide
    }

    /// Separation handlers: fixture A, fixture B, body A, body B (D24).
    fn fire_separation<L: ContactListener + ?Sized>(
        &mut self,
        id: ContactHandle,
        listener: &mut L,
    ) {
        let c = &self.contacts[id];
        let (fixture_a, fixture_b, body_a, body_b) = (c.fixture_a, c.fixture_b, c.body_a, c.body_b);
        if self.fixtures[fixture_a].events {
            listener.fixture_separation(self, id, fixture_a, fixture_b);
        }
        if self.fixtures[fixture_b].events {
            listener.fixture_separation(self, id, fixture_b, fixture_a);
        }
        if self.bodies[body_a].events {
            listener.body_separation(self, id, body_a, fixture_a, fixture_b);
        }
        if self.bodies[body_b].events {
            listener.body_separation(self, id, body_b, fixture_b, fixture_a);
        }
    }

    /// Destroys a contact; a touching contact first gets its separation
    /// events (D24).
    pub(crate) fn destroy_contact<L: ContactListener + ?Sized>(
        &mut self,
        id: ContactHandle,
        listener: &mut L,
    ) {
        if self.contacts.get(id).is_some_and(|c| c.touching) {
            self.fire_separation(id, listener);
        }
        let Some(c) = self.contacts.remove(id) else {
            return;
        };

        // Remove from the world list.
        if let Some(prev) = c.prev {
            self.contacts[prev].next = c.next;
        }
        if let Some(next) = c.next {
            self.contacts[next].prev = c.prev;
        }
        if self.contact_list == Some(id) {
            self.contact_list = c.next;
        }

        // Remove from the bodies' edge lists.
        remove_edge(&mut self.bodies[c.body_a].contact_edges, id);
        remove_edge(&mut self.bodies[c.body_b].contact_edges, id);

        let sensor = self.fixtures.get(c.fixture_a).is_some_and(|f| f.is_sensor)
            || self.fixtures.get(c.fixture_b).is_some_and(|f| f.is_sensor);
        if c.manifold.point_count > 0 && !sensor {
            self.bodies[c.body_a].set_awake_flag(true);
            self.bodies[c.body_b].set_awake_flag(true);
        }

        self.contact_count -= 1;
    }
}

/// Removes `id` from an edge list, keeping the order of the others.
pub(crate) fn remove_edge<T: PartialEq + Copy>(edges: &mut Vec<T>, id: T) {
    if let Some(pos) = edges.iter().rposition(|&e| e == id) {
        edges.remove(pos);
    }
}
