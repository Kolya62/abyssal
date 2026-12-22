// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Throwables (grenades, flares): the throw states, the release impulse and
//! the flight until rest.
//!
//! Rules: `docs/specs/handheld-weapons.md` §5.3 (update), §5.4 (worked
//! example), §5.5 (the grenade fuse is data: status effects and `<Use/>`).
//! The thrown item gets this module's own body (see [`super::OwnBody`]); the
//! water acts on it in [`crate::sim::item_bodies`], blows in
//! [`crate::sim::item_impacts`]. The hand's angular velocity is not
//! modelled.

use std::f32::consts::{FRAC_PI_2, PI};

use abyssal_content::characters::LimbType;
use abyssal_content::status_effects::ActionType;
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::attack::capped_impulse;
use super::{DT, MAX_VELOCITY, Weapon, gid, to_space};
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::Physics;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::interaction::Interactor;
use crate::sim::inventory::with_world_inventories;

/// Throw state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Not throwing.
    #[default]
    None,
    /// Shoot pressed while aiming: winding up.
    Initiated,
    /// Swinging the arm forward.
    Throwing,
}

/// Runtime state of a `Throwable`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThrowState {
    /// Throw angle (rad).
    pub angle: f32,
    /// Phase.
    pub phase: Phase,
    /// In flight after a throw.
    pub in_flight: bool,
    /// The thrower.
    pub thrower: Option<Entity>,
    /// Bodies the flight ignores (the thrower's).
    pub ignored: Vec<BodyHandle>,
    /// The way the thrower faced at the last throw: the item stays flipped.
    pub dir: f32,
}

impl Default for ThrowState {
    fn default() -> Self {
        Self {
            angle: -FRAC_PI_2,
            phase: Phase::None,
            in_flight: false,
            thrower: None,
            ignored: Vec::new(),
            dir: 1.0,
        }
    }
}

/// Throw speed (m/s) of §5.3 step 3: `ThrowForce` × 3, × (1 − 0.7 d) when
/// aiming down (d = dot(down, direction) > 0), capped at 64.
pub fn throw_speed(force: f32, direction: Vec2) -> f32 {
    let d = -direction.y;
    let f = if d > 0.0 {
        force * (1.0 - 0.7 * d)
    } else {
        force
    };
    (f * 3.0).min(MAX_VELOCITY)
}

/// `TickSet::Items` (§5.3).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(w) = world.get::<Weapon>(e) else {
        return;
    };
    let Some(def) = w.defs.defs.throwable.clone() else {
        return;
    };
    let Some(st) = w.throwable.clone() else {
        return;
    };
    // In flight.
    if st.in_flight {
        let Some(b) = w.body else {
            return;
        };
        super::projectile::update_space(world, e);
        let speed = world
            .get_resource::<Physics>()
            .and_then(|p| {
                p.0.solver()
                    .body(b.handle)
                    .map(|x| x.linear_velocity().length())
            })
            .unwrap_or(0.0);
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            let s = physics.0.solver_mut();
            if speed < 5.0 {
                let _ = s.set_bullet(b.handle, false);
            }
            if speed < 0.1 {
                super::projectile::set_filter(
                    s,
                    b.handle,
                    category::ITEM,
                    category::WALL | category::LEVEL | category::PLATFORM,
                );
            }
        }
        if speed < 0.1
            && let Some(mut w) = world.get_mut::<Weapon>(e)
            && let Some(t) = w.throwable.as_mut()
        {
            t.in_flight = false;
            t.ignored.clear();
            // At rest: an ordinary item that can be picked up again.
            crate::sim::item_bodies::adopt_weapon_body(world, e);
        }
        return;
    }
    let Some(picker) = w.hold.holder else {
        return;
    };
    let (aim, shoot) = world
        .get::<Interactor>(picker)
        .map_or((false, false), |i| (i.input.aim.held, i.input.shoot.held));
    let alive = world
        .get::<Character>(picker)
        .is_some_and(|c| c.alive && c.input.is_some());
    let can_aim = world
        .get::<Character>(picker)
        .is_some_and(Character::input_allowed);
    let aiming = alive && aim && can_aim;
    let mut st = st;
    if alive {
        if aiming && shoot && st.phase == Phase::None {
            st.phase = Phase::Initiated;
        }
        if !aiming && st.phase == Phase::None {
            st.angle = -FRAC_PI_2;
        }
    } else {
        st.phase = Phase::None;
    }
    let mut release = false;
    match st.phase {
        Phase::Throwing => {
            let mut a = st.angle - 15.0 * DT;
            while a <= -PI {
                a += 2.0 * PI;
            }
            st.angle = a;
            if st.angle < 0.0 {
                release = true;
            }
        }
        _ if aiming || st.phase == Phase::Initiated => {
            st.angle = (st.angle + 8.0 * DT).min(FRAC_PI_2);
            if st.angle >= FRAC_PI_2 && st.phase == Phase::Initiated {
                st.phase = Phase::Throwing;
            }
        }
        _ => st.angle = -FRAC_PI_2,
    }
    let winding = st.phase != Phase::None || aiming;
    if let Some(mut w) = world.get_mut::<Weapon>(e) {
        w.throwable = Some(st.clone());
    }
    // `holdable.md` §5.6: the aim position with the throw angle while
    // winding up or throwing, else the hold pose (unscaled handles, no
    // relative angle).
    if let Some(h) = super::hold::holdable_def(world, e) {
        let px = |v: [f32; 2]| Vec2::new(v[0] * DISPLAY_TO_SIM, v[1] * DISPLAY_TO_SIM);
        let (position, hold_angle) = if winding {
            (px(h.aim_pos), st.angle)
        } else {
            (px(h.hold_pos), h.hold_angle.to_radians())
        };
        let req = super::hold::HoldRequest {
            dt: DT,
            handles: super::hold::hold_handles(world, e, picker, false),
            position,
            aim: false,
            hold_angle,
            relative_angle: 0.0,
            melee_aim: false,
            target: None,
        };
        super::hold::queue(world, picker, e, req);
    }
    if release {
        throw(world, e, picker, def.throw_force, def.component);
    }
}

/// The body of the hand that holds an item, the right one first.
fn holding_hand(world: &World, thrower: Entity, e: Entity) -> Option<BodyHandle> {
    let (right, left) = super::hold::hand_slots(world, thrower, e);
    let side = if right {
        LimbType::RightHand
    } else if left {
        LimbType::LeftHand
    } else {
        return None;
    };
    let rd = world.get::<Ragdoll>(thrower)?;
    Some(rd.limbs[rd.limb_of_type(side)?].body)
}

/// The release (§5.3 steps 1–6).
fn throw(world: &mut World, e: Entity, thrower: Entity, force: f32, component: usize) {
    let Some(pose) = super::hold::pose(world, thrower, e) else {
        return;
    };
    // 1. Direction from the picker's centre to the cursor (straight up if
    // none).
    let cursor = world
        .get::<Character>(thrower)
        .and_then(|c| c.cursor)
        .map(|c| to_space(world, pose.space, c));
    let centre = crate::sim::effects::target::character_world_position(world, thrower)
        .map_or(pose.aim_source, |p| to_space(world, pose.space, p));
    let mut direction = cursor.map_or(Vec2::new(0.0, 1.0), |c| c - centre);
    if direction.length_squared() < 1e-8 || !direction.is_valid() {
        direction = Vec2::new(0.0, 1.0);
    }
    direction.normalize();
    let ignored = super::projectile::character_bodies(world, thrower);
    // OnImpact and OnBroken effects get the thrower as user (§5.3 step 1).
    if let Some(tid) = gid(world, thrower) {
        crate::sim::effects::set_item_user(world, e, tid);
    }
    let hand = holding_hand(world, thrower, e);
    // 2. Drop.
    let thrower_id = gid(world, thrower);
    if let Some(id) = gid(world, e) {
        with_world_inventories(world, |s, f| s.drop_item(f, id, thrower_id, false, true));
    }
    let Some(body) =
        super::projectile::ensure_body(world, e, pose.space, pose.position, pose.angle)
    else {
        return;
    };
    // 3–4. Impulse (mass × speed) and the flight mask.
    let speed = throw_speed(force, direction);
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let s = physics.0.solver_mut();
        let _ = s.set_linear_velocity(body.handle, Vec2::ZERO);
        // It keeps the turn of the hand that threw it.
        let spin = hand
            .and_then(|h| s.body(h))
            .map_or(0.0, |b| b.angular_velocity());
        let _ = s.set_angular_velocity(body.handle, spin);
        let _ = s.set_linear_velocity(body.handle, super::scale(direction, speed));
        super::projectile::set_filter(
            s,
            body.handle,
            category::ITEM,
            category::WALL | category::LEVEL,
        );
        let _ = s.set_bullet(body.handle, true);
        let _ = s.set_awake(body.handle, true);
    }
    if let Some(mut w) = world.get_mut::<Weapon>(e)
        && let Some(t) = w.throwable.as_mut()
    {
        t.in_flight = true;
        t.thrower = Some(thrower);
        t.ignored = ignored;
        t.dir = pose.dir;
        t.angle = -FRAC_PI_2;
        t.phase = Phase::None;
    }
    // 5. The thrower's head and torso.
    if let Some(rd) = world.get::<Ragdoll>(thrower).cloned()
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        let s = physics.0.solver_mut();
        for t in [LimbType::Head, LimbType::Torso] {
            if let Some(i) = rd.limb_of_type(t) {
                let b = rd.limbs[i].body;
                if let Some(p) = s.body(b).map(|x| x.position()) {
                    capped_impulse(s, b, super::scale(direction, 10.0), p, MAX_VELOCITY);
                }
            }
        }
    }
    if let (Some(i), Some(t)) = (gid(world, e), gid(world, thrower)) {
        super::event(
            world,
            super::WeaponEvent::Thrown {
                item: i,
                thrower: t,
            },
        );
    }
    // 6. OnSecondaryUse with the thrower (the grenade arms its fuse).
    let args = ApplyArgs {
        character: Some(thrower),
        user: gid(world, thrower),
        ..ApplyArgs::new(DT)
    };
    apply_component_effects(world, e, component, ActionType::OnSecondaryUse, &args);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frag_grenade_speeds() {
        // handheld-weapons.md §5.4: throw force 3.5.
        assert!((throw_speed(3.5, Vec2::new(1.0, 0.0)) - 10.5).abs() < 1e-5);
        assert!((throw_speed(3.5, Vec2::new(0.0, -1.0)) - 3.15).abs() < 1e-5);
        let d = Vec2::new(
            std::f32::consts::FRAC_1_SQRT_2,
            -std::f32::consts::FRAC_1_SQRT_2,
        );
        assert!((throw_speed(3.5, d) - 5.30).abs() < 0.01);
    }

    #[test]
    fn throw_timings() {
        // §5.3: the wind-up from −π/2 to π/2 takes 24 ticks; the release
        // follows 7 ticks after (π/2 ÷ 0.25).
        let mut a = -FRAC_PI_2;
        let mut n = 0;
        while a < FRAC_PI_2 {
            a = (a + 8.0 * DT).min(FRAC_PI_2);
            n += 1;
        }
        assert_eq!(n, 24);
        let mut m = 0;
        while a >= 0.0 {
            a -= 15.0 * DT;
            m += 1;
        }
        assert_eq!(m, 7);
    }
}
