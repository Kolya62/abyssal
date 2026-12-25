// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where characters are, for the network: reading a character's place, moving it to where the server
//! has it, and the keys a player holds.
//!
//! Rules: `docs/specs/net-character-control.md` §7.

use abyssal_physics::Vec2;

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::characters::ragdoll::Ragdoll;
use crate::sim::characters::update::Cx;
use crate::sim::characters::{Character, MovementInput, SIM_TO_DISPLAY};
use crate::sim::interaction::{InteractionInput, Interactor};

/// Squared distance (m²) from which a character is put where the server has it instead of being
/// pushed there.
const TELEPORT: f32 = 10.0;

/// How far below the lowest room of any submarine a place still counts as aboard (px).
const BELOW_ROOMS: f32 = 500.0;

/// Where a character's collider is: metres, in the frame of the space it is in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetPose {
    /// Position.
    pub position: [f32; 2],
    /// Angle (rad).
    pub rotation: f32,
    /// Velocity (m/s).
    pub velocity: [f32; 2],
    /// Angular velocity (rad/s).
    pub spin: f32,
    /// The submarine it is in.
    pub sub: Option<usize>,
}

/// What a player's keys say this tick.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetKeys {
    /// Moving.
    pub movement: MovementInput,
    /// Everything else.
    pub actions: InteractionInput,
    /// The cursor (world px).
    pub cursor: Option<[f32; 2]>,
    /// What the cursor is on.
    pub focus: Option<EntityId>,
}

/// Puts a character into the space the server's place belongs to. A place aboard is told in the
/// submarine's own space, high above the level, so the number alone says which submarine it is.
///
/// Without this a character that appears here before the submarine it is in has arrived would stay
/// outside for good.
fn enter_space(cx: &Cx<'_>, ch: &mut Character, rd: &mut Ragdoll, place: Vec2) {
    let (x, y) = (place.x * SIM_TO_DISPLAY, place.y * SIM_TO_DISPLAY);
    let rooms = || (0..cx.env.hulls.len()).map(|i| (i, cx.env.hull_hidden_rect(i)));
    let room = rooms().find(|(_, r)| x >= r[0] && x <= r[2] && y <= r[1] && y >= r[3]);
    if let Some((i, _)) = room {
        let hull = &cx.env.hulls[i];
        (rd.hull, rd.sub) = (Some(hull.entity), Some(hull.sub));
    } else if rooms().all(|(_, r)| y < r[3] - BELOW_ROOMS) {
        (rd.hull, rd.sub) = (None, None);
    }
    ch.hull = rd.hull;
}

impl Simulation {
    /// Where a character is.
    #[must_use]
    pub fn net_pose(&self, id: EntityId) -> Option<NetPose> {
        let (_, rd) = self.character(id)?;
        let body = self.physics().solver().body(rd.collider()?.body)?;
        Some(NetPose {
            position: [body.position().x, body.position().y],
            rotation: body.angle(),
            velocity: [body.linear_velocity().x, body.linear_velocity().y],
            spin: body.angular_velocity(),
            sub: rd.sub,
        })
    }

    /// Moves a character by `delta` metres: a small way by moving its collider, whose limbs follow;
    /// a long way at once, limbs and all.
    pub fn net_shift(&mut self, id: EntityId, delta: [f32; 2]) {
        let Some(pose) = self.net_pose(id) else {
            return;
        };
        let target = Vec2::new(pose.position[0] + delta[0], pose.position[1] + delta[1]);
        if !target.x.is_finite() || !target.y.is_finite() {
            return;
        }
        let far = delta[0] * delta[0] + delta[1] * delta[1] > TELEPORT;
        self.with_character(id, |cx, ch, rd| {
            if far {
                enter_space(cx, ch, rd, target);
                rd.place(cx.solver, target, true, false);
            } else if let Some(c) = rd.collider() {
                let _known = cx.solver.set_transform(c.body, target, pose.rotation);
            }
        });
    }

    /// Puts a character somewhere (metres, in the frame the server uses) and looks which room it is
    /// in now.
    pub fn net_place(&mut self, id: EntityId, position: [f32; 2]) {
        let target = Vec2::new(position[0], position[1]);
        if !target.x.is_finite() || !target.y.is_finite() {
            return;
        }
        self.with_character(id, |cx, ch, rd| {
            enter_space(cx, ch, rd, target);
            rd.place(cx.solver, target, true, false);
            crate::sim::characters::update::find_hull(cx, ch, rd, None, true);
            ch.hull = rd.hull;
        });
    }

    /// The bodies, for the network layer to move.
    pub fn net_solver(&mut self) -> &mut abyssal_physics::World {
        self.world_mut()
            .resource_mut::<crate::sim::Physics>()
            .into_inner()
            .0
            .solver_mut()
    }

    /// Gives a character's collider a velocity.
    pub fn net_set_velocity(&mut self, id: EntityId, velocity: [f32; 2], spin: Option<f32>) {
        if !velocity.iter().all(|v| v.is_finite()) {
            return;
        }
        self.with_character(id, |cx, _, rd| {
            let Some(body) = rd.collider().map(|c| c.body) else {
                return;
            };
            let v = Vec2::new(velocity[0], velocity[1]);
            let _known = cx.solver.set_linear_velocity(body, v);
            if let Some(spin) = spin.filter(|s| s.is_finite()) {
                let _known = cx.solver.set_angular_velocity(body, spin);
            }
        });
    }

    /// The keys the player of a character holds.
    #[must_use]
    pub fn net_keys(&self, id: EntityId) -> Option<NetKeys> {
        let (ch, _) = self.character(id)?;
        let view = self.interaction(id);
        let e = self.world().resource::<crate::sim::EntityIndex>().get(id)?;
        let input = self
            .world()
            .get::<Interactor>(e)
            .map(|i| i.input)
            .unwrap_or_default();
        Some(NetKeys {
            movement: ch.input.unwrap_or_default(),
            actions: input,
            cursor: ch.cursor,
            focus: view.and_then(|v| v.focused_item.or(v.focused_character)),
        })
    }

    /// Lets somebody control a character: these are their keys, and this is what they point at.
    pub fn net_set_keys(&mut self, id: EntityId, keys: &NetKeys) {
        self.set_character_input(id, Some(keys.movement));
        self.set_character_cursor(id, keys.cursor);
        self.set_interaction_input(id, keys.actions);
        let world = self.world_mut();
        let index = world.resource::<crate::sim::EntityIndex>();
        let (Some(e), focus) = (index.get(id), keys.focus.and_then(|f| index.get(f))) else {
            return;
        };
        let is_item = focus.is_some_and(|f| world.get::<crate::sim::ItemRef>(f).is_some());
        if let Some(mut i) = world.get_mut::<Interactor>(e) {
            i.told_focus = Some(crate::sim::interaction::ToldFocus {
                item: focus.filter(|_| is_item),
                character: focus.filter(|_| !is_item),
            });
        }
    }
}
