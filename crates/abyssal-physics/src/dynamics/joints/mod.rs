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

//! Joints (Box2D `b2Joint` and the joint types the game uses).
//!
//! Rules: docs/specs/physics.md §3.7, §3.9, §4.7: D30 (disabled joints still
//! link islands and block collision, but are not solved), D31 (breakable
//! joints), D32 (weld with infinite-mass body B), D33 (single-body mouse
//! joint). Revolute, prismatic, distance and rope joints are Box2D 2.3.1's.

mod distance;
mod mouse;
mod prismatic;
mod revolute;
mod rope;
mod weld;

pub use distance::{DistanceJoint, DistanceJointDef};
pub use mouse::{MouseJoint, MouseJointDef};
pub use prismatic::{PrismaticJoint, PrismaticJointDef};
pub use revolute::{RevoluteJoint, RevoluteJointDef};
pub use rope::{RopeJoint, RopeJointDef};
pub use weld::{WeldJoint, WeldJointDef};

use super::arena::BodyHandle;
use super::time_step::SolverData;
use crate::math::Vec2;

/// State of a joint limit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LimitState {
    /// The limit is not active.
    #[default]
    Inactive,
    /// At the lower limit.
    AtLower,
    /// At the upper limit.
    AtUpper,
    /// Lower and upper limits are (almost) equal.
    Equal,
}

/// The body data a joint copies when its constraints are prepared.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SolverBody {
    pub index: usize,
    pub local_center: Vec2,
    pub inv_mass: f32,
    pub inv_i: f32,
    pub mass: f32,
}

/// The type-specific part of a joint definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointKindDef {
    /// Revolute joint.
    Revolute(RevoluteJointDef),
    /// Weld joint.
    Weld(WeldJointDef),
    /// Prismatic joint.
    Prismatic(PrismaticJointDef),
    /// Distance joint.
    Distance(DistanceJointDef),
    /// Rope joint.
    Rope(RopeJointDef),
    /// Single-body mouse joint (D33); `body_b` must be `None`.
    Mouse(MouseJointDef),
}

/// Everything needed to create a joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointDef {
    /// First body (the dragged body for a mouse joint).
    pub body_a: BodyHandle,
    /// Second body; `None` only for the single-body mouse joint.
    pub body_b: Option<BodyHandle>,
    /// May the two bodies collide with each other?
    pub collide_connected: bool,
    /// Initially enabled (D30)?
    pub enabled: bool,
    /// Reaction force above which the joint breaks (D31); `f32::MAX` never breaks.
    pub breakpoint: f32,
    /// Free user value.
    pub user_data: u64,
    /// Type-specific settings.
    pub kind: JointKindDef,
}

impl JointDef {
    /// A two-body joint definition with default common settings.
    pub fn new(body_a: BodyHandle, body_b: BodyHandle, kind: JointKindDef) -> Self {
        JointDef {
            body_a,
            body_b: Some(body_b),
            collide_connected: false,
            enabled: true,
            breakpoint: f32::MAX,
            user_data: 0,
            kind,
        }
    }

    /// A single-body mouse joint definition (D33).
    pub fn mouse(body: BodyHandle, def: MouseJointDef) -> Self {
        JointDef {
            body_a: body,
            body_b: None,
            collide_connected: false,
            enabled: true,
            breakpoint: f32::MAX,
            user_data: 0,
            kind: JointKindDef::Mouse(def),
        }
    }
}

/// The type-specific runtime part of a joint.
#[derive(Clone, Debug)]
pub enum JointKind {
    /// Revolute joint.
    Revolute(RevoluteJoint),
    /// Weld joint.
    Weld(WeldJoint),
    /// Prismatic joint.
    Prismatic(PrismaticJoint),
    /// Distance joint.
    Distance(DistanceJoint),
    /// Rope joint.
    Rope(RopeJoint),
    /// Single-body mouse joint.
    Mouse(MouseJoint),
}

/// A joint.
#[derive(Clone, Debug)]
pub struct Joint {
    pub(crate) body_a: BodyHandle,
    pub(crate) body_b: Option<BodyHandle>,
    pub(crate) collide_connected: bool,
    pub(crate) enabled: bool,
    pub(crate) breakpoint: f32,
    pub(crate) breakpoint_squared: f32,
    pub(crate) island_flag: bool,
    /// Linked into the world (false while a deferred add is pending, D35).
    pub(crate) linked: bool,
    pub(crate) kind: JointKind,
    /// Free user value.
    pub user_data: u64,
}

impl Joint {
    /// First body.
    pub fn body_a(&self) -> BodyHandle {
        self.body_a
    }

    /// Second body (`None` for the single-body mouse joint).
    pub fn body_b(&self) -> Option<BodyHandle> {
        self.body_b
    }

    /// The other body of the joint as seen from `body`.
    pub fn other_body(&self, body: BodyHandle) -> Option<BodyHandle> {
        if self.body_a == body {
            self.body_b
        } else {
            Some(self.body_a)
        }
    }

    /// May the connected bodies collide?
    pub fn collide_connected(&self) -> bool {
        self.collide_connected
    }

    /// Enabled (solved)? A disabled joint still links islands and blocks
    /// collision (D30).
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Break point (D31).
    pub fn breakpoint(&self) -> f32 {
        self.breakpoint
    }

    /// The type-specific part.
    pub fn kind(&self) -> &JointKind {
        &self.kind
    }

    /// Mutable access to the type-specific part. Setters here do not wake
    /// the bodies; use the world's joint setters for the original's wake rules.
    pub fn kind_mut(&mut self) -> &mut JointKind {
        &mut self.kind
    }

    /// Reaction force on body B at the joint anchor.
    pub fn reaction_force(&self, inv_dt: f32) -> Vec2 {
        match &self.kind {
            JointKind::Revolute(j) => j.reaction_force(inv_dt),
            JointKind::Weld(j) => j.reaction_force(inv_dt),
            JointKind::Prismatic(j) => j.reaction_force(inv_dt),
            JointKind::Distance(j) => j.reaction_force(inv_dt),
            JointKind::Rope(j) => j.reaction_force(inv_dt),
            JointKind::Mouse(j) => j.reaction_force(inv_dt),
        }
    }

    /// Reaction torque on body B.
    pub fn reaction_torque(&self, inv_dt: f32) -> f32 {
        match &self.kind {
            JointKind::Revolute(j) => j.reaction_torque(inv_dt),
            JointKind::Weld(j) => j.reaction_torque(inv_dt),
            JointKind::Prismatic(j) => j.reaction_torque(inv_dt),
            JointKind::Distance(_) | JointKind::Rope(_) | JointKind::Mouse(_) => 0.0,
        }
    }

    pub(crate) fn init_velocity_constraints(
        &mut self,
        a: &SolverBody,
        b: &SolverBody,
        data: &mut SolverData<'_>,
    ) {
        match &mut self.kind {
            JointKind::Revolute(j) => j.init_velocity_constraints(a, b, data),
            JointKind::Weld(j) => j.init_velocity_constraints(a, b, data),
            JointKind::Prismatic(j) => j.init_velocity_constraints(a, b, data),
            JointKind::Distance(j) => j.init_velocity_constraints(a, b, data),
            JointKind::Rope(j) => j.init_velocity_constraints(a, b, data),
            JointKind::Mouse(j) => j.init_velocity_constraints(a, data),
        }
    }

    pub(crate) fn solve_velocity_constraints(&mut self, data: &mut SolverData<'_>) {
        match &mut self.kind {
            JointKind::Revolute(j) => j.solve_velocity_constraints(data),
            JointKind::Weld(j) => j.solve_velocity_constraints(data),
            JointKind::Prismatic(j) => j.solve_velocity_constraints(data),
            JointKind::Distance(j) => j.solve_velocity_constraints(data),
            JointKind::Rope(j) => j.solve_velocity_constraints(data),
            JointKind::Mouse(j) => j.solve_velocity_constraints(data),
        }
    }

    pub(crate) fn solve_position_constraints(&mut self, data: &mut SolverData<'_>) -> bool {
        match &mut self.kind {
            JointKind::Revolute(j) => j.solve_position_constraints(data),
            JointKind::Weld(j) => j.solve_position_constraints(data),
            JointKind::Prismatic(j) => j.solve_position_constraints(data),
            JointKind::Distance(j) => j.solve_position_constraints(data),
            JointKind::Rope(j) => j.solve_position_constraints(data),
            JointKind::Mouse(_) => true,
        }
    }
}
