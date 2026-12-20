// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Holding weapons: who holds an item, equip events, and the pose of a
//! held weapon (where its barrel is when aiming).
//!
//! Rules: `docs/specs/handheld-weapons.md` §2 (hold and aim positions,
//! aim requirement), §3.2 and §4.2 (equip), `docs/specs/animation.md`
//! §12.2 (aim source: collider position + up × shoulder height).
//!
//! Abyssal approximation (the full `HoldItem` placement of `animation.md`
//! §12.2 with handles, smoothing and hand IK is not implemented yet): a
//! held item's centre is placed at the aim source plus its `aimpos`
//! (aiming) or `holdpos` (px, forward and up in the character's facing
//! frame), and its body angle points from the aim source at the cursor
//! while aiming. The hand holding it is pulled toward that point with the
//! animation's hand IK while aiming, and the animation is told the
//! character aims (no torso steering). Positions are unscaled px.

use std::f32::consts::FRAC_PI_2;

use abyssal_content::characters::LimbType;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::{Weapon, entity_of, gid, rotate, scale, to_space, to_world};
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::interaction::Interactor;
use crate::sim::inventory::Inventories;
use crate::sim::{LocalRect, Physics, SubIndex};

/// A held item's pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldPose {
    /// Space of the holder.
    pub space: Option<usize>,
    /// Item centre (sim).
    pub position: Vec2,
    /// Body angle (rad); pointing at the cursor while aiming.
    pub angle: f32,
    /// The holder's aim source (sim).
    pub aim_source: Vec2,
    /// The holder's facing (+1 right, −1 left).
    pub dir: f32,
    /// Aiming this tick.
    pub aiming: bool,
}

impl HeldPose {
    /// The aim angle (rad, the direction the item points): the body angle,
    /// plus π when facing left.
    pub fn aim_angle(&self) -> f32 {
        if self.dir < 0.0 {
            self.angle + std::f32::consts::PI
        } else {
            self.angle
        }
    }

    /// An offset from the item centre in item px (x forward in sprite
    /// space, mirrored when facing left) → sim point (`handheld-weapons.md`
    /// §3.3: barrel offset rotated by the body angle, x mirrored when the
    /// body direction is negative, × scale).
    pub fn point(&self, offset_px: [f32; 2], item_scale: f32) -> Vec2 {
        let x = if self.dir < 0.0 {
            -offset_px[0]
        } else {
            offset_px[0]
        };
        let local = Vec2::new(
            x * item_scale * DISPLAY_TO_SIM,
            offset_px[1] * item_scale * DISPLAY_TO_SIM,
        );
        self.position + rotate(local, self.angle)
    }
}

/// Holding state of an item.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HoldState {
    /// The character holding it in a hand.
    pub holder: Option<Entity>,
    /// Seconds since it was equipped (equip rotation, §2).
    pub equip_time: f32,
    /// The pose of the last placement.
    pub pose: Option<HeldPose>,
}

/// The character holding an item in a hand slot, if any.
pub fn holder_of(world: &World, item: Entity) -> Option<Entity> {
    let id = gid(world, item)?;
    let store = world.get_resource::<Inventories>()?;
    let inv = store.parent(id)?;
    let owner = store.get(inv)?.owner_character()?;
    store
        .held_items(owner)
        .contains(&id)
        .then(|| entity_of(world, owner))
        .flatten()
}

/// Updates who holds the item; equipping clamps the reload timers
/// (§3.2, §4.2) and unequipping ends a melee hit.
pub(crate) fn sync_holder(world: &mut World, e: Entity) {
    let now = holder_of(world, e);
    let before = world.get::<Weapon>(e).and_then(|w| w.hold.holder);
    if now == before {
        return;
    }
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.hold.holder = now;
        w.hold.equip_time = 0.0;
        if now.is_none() {
            w.hold.pose = None;
        }
        let defs = w.defs.clone();
        if now.is_some() {
            if let (Some(st), Some(def)) = (w.ranged.as_mut(), defs.defs.ranged.as_ref()) {
                st.reload_timer = def.reload.min(1.0).max(st.reload_timer);
                st.active = true;
            }
            if let (Some(st), Some(def)) = (w.melee.as_mut(), defs.defs.melee.as_ref()) {
                st.reload_timer = def.reload.min(1.0).max(st.reload_timer);
            }
        }
    }
    if now.is_none() {
        super::melee::end_hit(world, e);
        // A held melee body goes away with the hand.
        if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body)
            && world.get::<Weapon>(e).is_some_and(|w| w.melee.is_some())
        {
            super::spawn::destroy_body(world, b.handle);
            if let Some(mut w) = world.get_mut::<Weapon>(e) {
                w.body = None;
            }
        }
    }
}

/// Does the holder aim (aim input held, input allowed, the holdable is
/// aimable)?
pub fn is_aiming(world: &World, holder: Entity, item: Entity) -> bool {
    let input = world
        .get::<Interactor>(holder)
        .is_some_and(|i| i.input.aim.held);
    let allowed = world
        .get::<Character>(holder)
        .is_some_and(Character::input_allowed);
    let aimable = world
        .get::<Weapon>(item)
        .and_then(|w| w.defs.defs.aim_holdable().map(|h| h.aimable))
        .unwrap_or(true);
    input && allowed && aimable
}

/// The aim source of a character (`animation.md` §12.2): collider
/// position + up(collider angle) × shoulder height (collider height ÷ 2,
/// + 0.4 in water, − 0.15 crouching).
pub fn aim_source(world: &World, ch: Entity) -> Option<(Option<usize>, Vec2, f32)> {
    let rd = world.get::<Ragdoll>(ch)?;
    let physics = world.get_resource::<Physics>()?;
    aim_source_in(rd, physics.0.solver())
}

/// [`aim_source`] with the solver given.
pub fn aim_source_in(
    rd: &Ragdoll,
    solver: &abyssal_physics::World,
) -> Option<(Option<usize>, Vec2, f32)> {
    let c = rd.collider()?;
    let b = solver.body(c.body)?;
    let mut h = c.height / 2.0;
    if rd.in_water {
        h += 0.4;
    }
    if rd.anim.crouching {
        h -= 0.15;
    }
    let a = b.angle();
    let up = Vec2::new(-a.sin(), a.cos());
    Some((rd.sub, b.position() + scale(up, h), a))
}

/// The pose of `item` held by `holder` this tick.
pub fn pose(world: &World, holder: Entity, item: Entity) -> Option<HeldPose> {
    let (space, src, collider_angle) = aim_source(world, holder)?;
    let rd = world.get::<Ragdoll>(holder)?;
    let dir = rd.dir;
    let w = world.get::<Weapon>(item)?;
    let h = w.defs.defs.aim_holdable();
    let aiming = is_aiming(world, holder, item);
    let cursor = world
        .get::<Character>(holder)
        .and_then(|c| c.cursor)
        .map(|c| to_space(world, space, c));
    let (forward, offset) = match (aiming, cursor) {
        (true, Some(c)) if (c - src).length_squared() > 1e-8 => {
            let d = c - src;
            let theta = d.y.atan2(d.x);
            (theta, h.map_or([0.0; 2], |h| h.aim_pos))
        }
        _ => {
            let theta = if dir < 0.0 {
                collider_angle + std::f32::consts::PI
            } else {
                collider_angle
            };
            (theta, h.map_or([0.0; 2], |h| h.hold_pos))
        }
    };
    let f = super::dir(forward);
    let perp = rotate(f, dir * FRAC_PI_2);
    let position =
        src + scale(f, offset[0] * DISPLAY_TO_SIM) + scale(perp, offset[1] * DISPLAY_TO_SIM);
    let angle = if dir < 0.0 {
        forward - std::f32::consts::PI
    } else {
        forward
    };
    Some(HeldPose {
        space,
        position,
        angle,
        aim_source: src,
        dir,
        aiming: aiming && cursor.is_some(),
    })
}

/// `TickSet::PostPhysics`: places every held weapon (pose, rect for the
/// effects' positions), pulls the holding hand toward it while aiming and
/// tells the animation the character aims.
pub(crate) fn place_held_items(world: &mut World) {
    let items = world.resource::<crate::sim::EntityOrder>().items.clone();
    for e in items {
        let Some(holder) = world.get::<Weapon>(e).and_then(|w| w.hold.holder) else {
            continue;
        };
        let Some(p) = pose(world, holder, e) else {
            continue;
        };
        if let Some(mut w) = world.get_mut::<Weapon>(e) {
            w.hold.pose = Some(p);
            w.hold.equip_time += super::DT;
        }
        // The rect follows, so effects at "This" happen at the item.
        let wp = to_world(world, p.space, p.position);
        let sub = p.space.unwrap_or(0);
        let o = super::sub_origin(world, sub);
        if let Some(mut r) = world.get_mut::<LocalRect>(e) {
            let c = r.0.center();
            let dx = (wp[0] - o[0] - c[0]).round() as i32;
            let dy = (wp[1] - o[1] - c[1]).round() as i32;
            r.0.x += dx;
            r.0.y += dy;
        }
        world.entity_mut(e).insert(SubIndex(sub));
        if !p.aiming {
            continue;
        }
        let swinging = world
            .get::<Weapon>(e)
            .and_then(|w| w.melee.as_ref())
            .is_some_and(|m| m.swinging);
        world.resource_scope(|world, mut physics: bevy_ecs::world::Mut<Physics>| {
            let Some(mut rd) = world.get_mut::<Ragdoll>(holder) else {
                return;
            };
            rd.anim.aiming = true;
            if swinging {
                return;
            }
            let Some(hand) = rd.limb_of_type(LimbType::RightHand) else {
                return;
            };
            let rd = rd.clone();
            crate::sim::characters::anim::hand_ik(
                physics.0.solver_mut(),
                &rd,
                &rd.anim,
                hand,
                p.position,
                1.0,
                1.0,
                15.0,
            );
        });
    }
}
