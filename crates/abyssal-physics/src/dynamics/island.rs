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

//! Island building and solving (Box2D `b2World::Solve` and `b2Island`).
//!
//! Rules: docs/specs/physics.md §1.5 (step and island order), §4.2 D5 (proxy
//! sync in body creation order), §4.4 D17 (clamped linear damping), D18
//! (island building as Box2D 2.3.1: seeds newest first, contacts then joints,
//! newest first), §4.6 D27 (ignore gravity), §4.7 D30 (disabled joints link
//! islands but are not solved), D31 (breakable joints).

use super::arena::{BodyHandle, ContactHandle, JointHandle};
use super::body::{Body, BodyType};
use super::contact_solver::ContactSolver;
use super::joints::SolverBody;
use super::listener::ContactListener;
use super::time_step::{Position, SolverData, TimeStep, Velocity};
use super::world::World;
use crate::math::{Rot, Transform, abs, clamp, dot, min};
use crate::settings::{
    ANGULAR_SLEEP_TOLERANCE, LINEAR_SLEEP_TOLERANCE, MAX_ROTATION, MAX_ROTATION_SQUARED,
    MAX_TRANSLATION, MAX_TRANSLATION_SQUARED, TIME_TO_SLEEP,
};

/// The bodies, contacts and joints of one island, in the order they were reached.
#[derive(Debug, Default)]
pub(crate) struct Island {
    pub bodies: Vec<BodyHandle>,
    pub contacts: Vec<ContactHandle>,
    pub joints: Vec<JointHandle>,
}

impl Island {
    fn clear(&mut self) {
        self.bodies.clear();
        self.contacts.clear();
        self.joints.clear();
    }
}

fn solver_body(b: &Body) -> SolverBody {
    SolverBody {
        index: b.island_index,
        local_center: b.sweep.local_center,
        inv_mass: b.inv_mass,
        inv_i: b.inv_i,
        mass: b.mass,
    }
}

impl World {
    /// Builds and solves every awake island, then moves the broad-phase
    /// proxies of the bodies that were solved and looks for new pairs.
    pub(crate) fn solve<L: ContactListener + ?Sized>(&mut self, step: &TimeStep, listener: &mut L) {
        // Clear all the island flags.
        for &b in &self.body_list {
            self.bodies[b].island_flag = false;
        }
        let mut cursor = self.contact_list;
        while let Some(id) = cursor {
            let c = &mut self.contacts[id];
            c.island_flag = false;
            cursor = c.next;
        }
        for &j in &self.joint_list {
            self.joints[j].island_flag = false;
        }

        let mut island = Island::default();
        let mut stack: Vec<BodyHandle> = Vec::with_capacity(self.body_list.len());

        // Seeds: newest body first.
        for si in (0..self.body_list.len()).rev() {
            let seed = self.body_list[si];
            {
                let s = &self.bodies[seed];
                if s.island_flag || !s.awake || !s.enabled {
                    continue;
                }
                // The seed can be dynamic or kinematic.
                if s.body_type == BodyType::Static {
                    continue;
                }
            }

            island.clear();
            stack.clear();
            stack.push(seed);
            self.bodies[seed].island_flag = true;

            // Depth-first search on the constraint graph.
            while let Some(b) = stack.pop() {
                let body = &mut self.bodies[b];
                body.island_index = island.bodies.len();
                island.bodies.push(b);

                // Make sure the body is awake.
                body.set_awake_flag(true);

                // Islands do not propagate across static bodies.
                if body.body_type == BodyType::Static {
                    continue;
                }

                // Contacts, newest first.
                let n = self.bodies[b].contact_edges.len();
                for k in (0..n).rev() {
                    let cid = self.bodies[b].contact_edges[k];
                    let contact = &self.contacts[cid];

                    if contact.island_flag {
                        continue;
                    }
                    // Only enabled, touching, solid contacts.
                    if !contact.enabled || !contact.touching {
                        continue;
                    }
                    if self.fixtures[contact.fixture_a].is_sensor
                        || self.fixtures[contact.fixture_b].is_sensor
                    {
                        continue;
                    }

                    let other = if contact.body_a == b {
                        contact.body_b
                    } else {
                        contact.body_a
                    };
                    island.contacts.push(cid);
                    self.contacts[cid].island_flag = true;

                    if self.bodies[other].island_flag {
                        continue;
                    }
                    stack.push(other);
                    self.bodies[other].island_flag = true;
                }

                // Joints, newest first. Disabled joints still link (D30).
                let n = self.bodies[b].joint_edges.len();
                for k in (0..n).rev() {
                    let jid = self.bodies[b].joint_edges[k];
                    let joint = &self.joints[jid];
                    if joint.island_flag {
                        continue;
                    }
                    let other = joint.other_body(b);

                    // Don't simulate joints connected to disabled bodies.
                    if let Some(o) = other
                        && !self.bodies[o].enabled
                    {
                        continue;
                    }

                    island.joints.push(jid);
                    self.joints[jid].island_flag = true;

                    if let Some(o) = other
                        && !self.bodies[o].island_flag
                    {
                        stack.push(o);
                        self.bodies[o].island_flag = true;
                    }
                }
            }

            self.solve_island(&island, step, listener);

            // Allow static bodies to take part in other islands.
            for &b in &island.bodies {
                let body = &mut self.bodies[b];
                if body.body_type == BodyType::Static {
                    body.island_flag = false;
                }
            }
        }

        // Matches original behaviour (D5): synchronise the proxies of the
        // bodies that were solved in body creation order (oldest first).
        for i in 0..self.body_list.len() {
            let b = self.body_list[i];
            let body = &self.bodies[b];
            if !body.island_flag || body.body_type == BodyType::Static {
                continue;
            }
            self.synchronize_fixtures(b);
        }

        // Look for new contacts.
        self.find_new_contacts();
    }

    fn solve_island<L: ContactListener + ?Sized>(
        &mut self,
        island: &Island,
        step: &TimeStep,
        listener: &mut L,
    ) {
        let h = step.dt;
        let gravity = self.gravity;

        let mut positions: Vec<Position> = Vec::with_capacity(island.bodies.len());
        let mut velocities: Vec<Velocity> = Vec::with_capacity(island.bodies.len());

        // Integrate velocities and apply damping; initialise the body state.
        for &bh in &island.bodies {
            let b = &mut self.bodies[bh];
            let c = b.sweep.c;
            let a = b.sweep.a;
            let mut v = b.linear_velocity;
            let mut w = b.angular_velocity;

            // Store positions for the swept AABBs.
            b.sweep.c0 = b.sweep.c;
            b.sweep.a0 = b.sweep.a;

            if b.body_type == BodyType::Dynamic {
                // Integrate velocities (D27: gravity skipped when ignored).
                if b.ignore_gravity {
                    v += h * (b.inv_mass * b.force);
                } else {
                    v += h * (b.gravity_scale * gravity + b.inv_mass * b.force);
                }
                w += h * b.inv_i * b.torque;

                // Matches original behaviour (D17): clamped linear damping
                // factor instead of Box2D 2.3's 1 / (1 + dt·c).
                v *= clamp(1.0 - h * b.linear_damping, 0.0, 1.0);
                w *= clamp(1.0 - h * b.angular_damping, 0.0, 1.0);
            }

            positions.push(Position { c, a });
            velocities.push(Velocity { v, w });
        }

        // Contact constraints.
        let mut contact_solver = ContactSolver::new(
            *step,
            &island.contacts,
            &self.contacts,
            &self.fixtures,
            &self.bodies,
        );
        contact_solver.initialize_velocity_constraints(
            &island.contacts,
            &self.contacts,
            &positions,
            &velocities,
        );

        if step.warm_starting {
            contact_solver.warm_start(&mut velocities);
        }

        // Joint constraints (enabled joints only, D30).
        for &jh in &island.joints {
            let joint = &self.joints[jh];
            if !joint.enabled {
                continue;
            }
            let a = solver_body(&self.bodies[joint.body_a]);
            let b = joint
                .body_b
                .map(|b| solver_body(&self.bodies[b]))
                .unwrap_or_default();
            let mut data = SolverData {
                step: *step,
                positions: &mut positions,
                velocities: &mut velocities,
            };
            self.joints[jh].init_velocity_constraints(&a, &b, &mut data);
        }

        // Velocity iterations: joints (which may break, D31), then contacts.
        let mut broken: Vec<(JointHandle, f32)> = Vec::new();
        for _ in 0..step.velocity_iterations {
            for &jh in &island.joints {
                let joint = &mut self.joints[jh];
                if !joint.enabled {
                    continue;
                }
                let mut data = SolverData {
                    step: *step,
                    positions: &mut positions,
                    velocities: &mut velocities,
                };
                joint.solve_velocity_constraints(&mut data);

                // Matches original behaviour (D31): the default break point
                // squares to infinity and never breaks.
                if joint.breakpoint_squared.is_finite() {
                    let force_squared = joint.reaction_force(step.inv_dt).length_squared();
                    if force_squared > joint.breakpoint_squared {
                        joint.enabled = false;
                        broken.push((jh, force_squared.sqrt()));
                    }
                }
            }
            contact_solver.solve_velocity_constraints(&mut velocities);
        }

        // Store impulses for warm starting.
        contact_solver.store_impulses(&island.contacts, &mut self.contacts);

        // Integrate positions.
        for i in 0..island.bodies.len() {
            let mut c = positions[i].c;
            let mut a = positions[i].a;
            let mut v = velocities[i].v;
            let mut w = velocities[i].w;

            // Clamp large velocities; the clamped values are kept.
            let translation = h * v;
            if dot(translation, translation) > MAX_TRANSLATION_SQUARED {
                let ratio = MAX_TRANSLATION / translation.length();
                v *= ratio;
            }

            let rotation = h * w;
            if rotation * rotation > MAX_ROTATION_SQUARED {
                let ratio = MAX_ROTATION / abs(rotation);
                w *= ratio;
            }

            // Integrate.
            c += h * v;
            a += h * w;

            positions[i].c = c;
            positions[i].a = a;
            velocities[i].v = v;
            velocities[i].w = w;
        }

        // Position iterations: contacts, then enabled joints.
        let mut position_solved = false;
        for _ in 0..step.position_iterations {
            let contacts_okay = contact_solver.solve_position_constraints(&mut positions);

            let mut joints_okay = true;
            for &jh in &island.joints {
                let joint = &mut self.joints[jh];
                if !joint.enabled {
                    continue;
                }
                let mut data = SolverData {
                    step: *step,
                    positions: &mut positions,
                    velocities: &mut velocities,
                };
                let joint_okay = joint.solve_position_constraints(&mut data);
                joints_okay = joints_okay && joint_okay;
            }

            if contacts_okay && joints_okay {
                // Exit early if the position errors are small.
                position_solved = true;
                break;
            }
        }

        // Copy the state back to the bodies.
        for (i, &bh) in island.bodies.iter().enumerate() {
            let body = &mut self.bodies[bh];
            body.sweep.c = positions[i].c;
            body.sweep.a = positions[i].a;
            body.linear_velocity = velocities[i].v;
            body.angular_velocity = velocities[i].w;
            body.synchronize_transform();
        }

        // Events. Broken joints are reported once the island is solved (the
        // world is read-only for the listener either way).
        for (jh, force) in broken {
            listener.joint_broke(self, jh, force);
        }
        for (i, &ch) in island.contacts.iter().enumerate() {
            let impulse = contact_solver.velocity_constraints[i].impulses();
            listener.post_solve(self, ch, &impulse);
        }

        if self.allow_sleep {
            let mut min_sleep_time = f32::MAX;

            let lin_tol_sqr = LINEAR_SLEEP_TOLERANCE * LINEAR_SLEEP_TOLERANCE;
            let ang_tol_sqr = ANGULAR_SLEEP_TOLERANCE * ANGULAR_SLEEP_TOLERANCE;

            for &bh in &island.bodies {
                let b = &mut self.bodies[bh];
                if b.body_type == BodyType::Static {
                    continue;
                }
                if !b.auto_sleep
                    || b.angular_velocity * b.angular_velocity > ang_tol_sqr
                    || dot(b.linear_velocity, b.linear_velocity) > lin_tol_sqr
                {
                    b.sleep_time = 0.0;
                    min_sleep_time = 0.0;
                } else {
                    b.sleep_time += h;
                    min_sleep_time = min(min_sleep_time, b.sleep_time);
                }
            }

            if min_sleep_time >= TIME_TO_SLEEP && position_solved {
                for &bh in &island.bodies {
                    self.bodies[bh].set_awake_flag(false);
                }
            }
        }
    }

    /// Moves a body's proxies to cover its motion over the step (fixtures in
    /// creation order, D5).
    pub(crate) fn synchronize_fixtures(&mut self, b: BodyHandle) {
        let body = &self.bodies[b];
        let q1 = Rot::new(body.sweep.a0);
        let xf1 = Transform::new(body.sweep.c0 - q1.mul_vec(body.sweep.local_center), q1);
        let xf2 = body.xf;
        let n = body.fixtures.len();
        for k in 0..n {
            let fh = self.bodies[b].fixtures[k];
            self.synchronize_fixture(fh, &xf1, &xf2);
        }
    }
}
