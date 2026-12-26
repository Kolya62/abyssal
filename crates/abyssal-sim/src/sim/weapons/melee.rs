// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Melee weapons: wind-up, swing, contacts and the next-tick impact.
//!
//! Rules: `docs/specs/handheld-weapons.md` §4.2–§4.7. The contact rules of
//! §4.5 run in the physics step ([`super::contacts`]).
//!
//! The wind-up, idle and swing poses are hold requests
//! (`docs/specs/holdable.md` §5.6); the weapon's own body exists only during
//! the swing (category Projectile, colliding with Character, Wall and
//! ItemBlocking) and follows the placed item ([`super::hold`]).

use std::f32::consts::{FRAC_PI_4, PI};

use crate::sim::info::stat_value;
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::range_f32;
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::attack::{self, Hit, is_leg};
use super::hold::HoldRequest;
use super::projectile::Contacted;
use super::{DT, Weapon, gid, to_world};
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, Target, apply_component_effects};
use crate::sim::{ItemCondition, Physics, Unsynced};

/// A melee contact queued during the step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeleeImpact {
    /// The other body.
    pub body: BodyHandle,
    /// What it is.
    pub target: Contacted,
    /// Contact point (sim, the weapon's space).
    pub point: Vec2,
    /// The weapon's velocity at contact.
    pub velocity: Vec2,
}

/// Runtime state of a `MeleeWeapon`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeleeState {
    /// Seconds until the next swing.
    pub reload_timer: f32,
    /// Wind-up angle (rad).
    pub wind_up: f32,
    /// Swinging.
    pub swinging: bool,
    /// The user of the current swing.
    pub user: Option<Entity>,
    /// Characters hit this swing.
    pub hit_characters: Vec<Entity>,
    /// Walls hit this swing.
    pub hit_structures: Vec<Entity>,
    /// Items hit this swing.
    pub hit_items: Vec<Entity>,
    /// Contacts to handle.
    pub impacts: Vec<MeleeImpact>,
}

/// Wind-up per tick at 60 Hz (§4.4): + 3·dt, capped at π/4, wrapped.
pub fn wind_up_step(w: f32) -> f32 {
    wrap_pi((w + 3.0 * DT).min(FRAC_PI_4))
}

fn wrap_pi(a: f32) -> f32 {
    let mut x = a;
    while x > PI {
        x -= 2.0 * PI;
    }
    while x <= -PI {
        x += 2.0 * PI;
    }
    x
}

/// Melee use: the start of a swing (§4.3). Returns false: the item's OnUse
/// effects run at impact, not here.
pub(crate) fn use_weapon(world: &mut World, user: Entity, item: Entity) -> bool {
    let Some(w) = world.get::<Weapon>(item) else {
        return false;
    };
    let Some(def) = w.defs.defs.melee.clone() else {
        return false;
    };
    let Some(st) = w.melee.clone() else {
        return false;
    };
    let aim = world
        .get::<crate::sim::interaction::Interactor>(user)
        .is_some_and(|i| i.input.aim.held);
    let require_aim = world
        .get::<crate::sim::interaction::ItemInteract>(item)
        .is_none_or(|ii| ii.def.require_aim_to_use);
    if st.reload_timer > 0.0 || (require_aim && (!aim || st.swinging)) {
        return false;
    }
    if require_aim && st.wind_up < FRAC_PI_4 - 1e-4 {
        return false;
    }
    // Another held melee weapon swinging.
    if let Some(id) = gid(world, user)
        && let Some(store) = world.get_resource::<crate::sim::inventory::Inventories>()
        && store.held_items(id).into_iter().any(|h| {
            super::entity_of(world, h)
                .filter(|&x| x != item)
                .and_then(|x| world.get::<Weapon>(x))
                .and_then(|w| w.melee.as_ref())
                .is_some_and(|m| m.swinging)
        })
    {
        return false;
    }
    // 2. Reload (stats and quality are 0).
    // 3. The body: category Projectile, Character|Wall|ItemBlocking.
    let Some(pose) = super::hold::pose(world, user, item) else {
        return false;
    };
    let Some(body) =
        super::projectile::ensure_body(world, item, pose.space, pose.position, pose.angle)
    else {
        return false;
    };
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let s = physics.0.solver_mut();
        super::projectile::set_filter(
            s,
            body.handle,
            category::PROJECTILE,
            category::CHARACTER | category::WALL | category::ITEM_BLOCKING,
        );
        let _ = s.set_bullet(body.handle, true);
        let _ = s.set_ignore_gravity(body.handle, true);
    }
    // 4. Swing impulses on the limbs (not in water; legs none).
    if def.swing
        && let Some(rd) = world.get::<Ragdoll>(user).cloned()
        && !rd.in_water
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        let s = physics.0.solver_mut();
        for l in rd
            .limbs
            .iter()
            .filter(|l| !l.severed && !is_leg(l.limb_type))
        {
            let k = if l.limb_type == abyssal_content::characters::LimbType::Torso {
                2.0
            } else {
                1.0
            };
            let imp = Vec2::new(
                rd.dir * def.swing_force[0] * l.mass * k,
                def.swing_force[1] * l.mass * k,
            );
            if let Some(p) = s.body(l.body).map(|b| b.position()) {
                let _ = s.apply_linear_impulse(l.body, imp, p);
            }
        }
    }
    let faster = (1.0 + stat_value(world, user, StatType::MeleeAttackSpeed.key()))
        * (1.0 + super::quality_modifier(world, item, "strikingspeedmultiplier"));
    if let Some(mut w) = world.get_mut::<Weapon>(item)
        && let Some(m) = w.melee.as_mut()
    {
        m.user = Some(user);
        m.reload_timer = def.reload / faster;
        m.swinging = true;
        m.hit_characters.clear();
        m.hit_structures.clear();
        m.hit_items.clear();
        m.impacts.clear();
    }
    crate::sim::ai::targets::raise_to_max(world, item, true);
    if let (Some(i), Some(u)) = (gid(world, item), gid(world, user)) {
        super::event(world, super::WeaponEvent::Swing { item: i, user: u });
    }
    false
}

/// §4.7: restore collision, stop swinging.
pub(crate) fn end_hit(world: &mut World, e: Entity) {
    let Some(mut w) = world.get_mut::<Weapon>(e) else {
        return;
    };
    let body = w.body;
    let Some(m) = w.melee.as_mut() else {
        return;
    };
    m.impacts.clear();
    m.swinging = false;
    m.hit_characters.clear();
    m.hit_structures.clear();
    m.hit_items.clear();
    m.wind_up = 0.0;
    if let Some(b) = body
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        let s = physics.0.solver_mut();
        super::projectile::set_filter(
            s,
            b.handle,
            category::ITEM,
            category::DEFAULT_ITEM_COLLIDES_WITH,
        );
        let _ = s.set_bullet(b.handle, false);
        let _ = s.set_enabled(b.handle, false, &mut abyssal_physics::NoListener);
    }
}

/// `TickSet::Items` (§4.4).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(w) = world.get::<Weapon>(e) else {
        return;
    };
    let Some(def) = w.defs.defs.melee.clone() else {
        return;
    };
    let holder = w.hold.holder;
    let Some(holder) = holder else {
        if world
            .get::<Weapon>(e)
            .and_then(|w| w.melee.as_ref())
            .is_some_and(|m| m.swinging)
        {
            end_hit(world, e);
        }
        return;
    };
    // Queued impacts.
    let impacts = world
        .get_mut::<Weapon>(e)
        .and_then(|mut w| w.melee.as_mut().map(|m| std::mem::take(&mut m.impacts)))
        .unwrap_or_default();
    for imp in impacts {
        handle_impact(world, e, &imp);
        if world.get_entity(e).is_err() {
            return;
        }
        if world.get::<Character>(holder).is_none_or(|c| c.removed) {
            return;
        }
    }
    let aim = super::hold::is_aiming(world, holder, e)
        && world
            .get::<Character>(holder)
            .is_some_and(Character::input_allowed);
    let Some(hdef) = super::hold::holdable_def(world, e) else {
        return;
    };
    let offset = super::hold::swing(world, e, holder, &hdef);
    let e_off = super::hold::advance_equip(world, e, &hdef);
    let Some(mut w) = world.get_mut::<Weapon>(e) else {
        return;
    };
    let Some(m) = w.melee.as_mut() else {
        return;
    };
    m.reload_timer = (m.reload_timer - DT).max(0.0);
    if !aim && !m.swinging {
        m.wind_up = 0.0;
    }
    let hold_angle = hdef.hold_angle.to_radians();
    let handles = super::hold::hold_handles(world, e, holder, false);
    let px = |v: [f32; 2]| Vec2::new(v[0] * DISPLAY_TO_SIM, v[1] * DISPLAY_TO_SIM);
    let idle = HoldRequest {
        dt: DT,
        handles,
        position: px(hdef.hold_pos),
        aim: false,
        hold_angle,
        relative_angle: e_off,
        melee_aim: false,
        target: None,
    };
    let Some(mut w) = world.get_mut::<Weapon>(e) else {
        return;
    };
    let Some(m) = w.melee.as_mut() else {
        return;
    };
    // `holdable.md` §5.6: wind-up, idle and swing requests (unscaled
    // handles).
    let req = if !m.swinging {
        if aim && m.reload_timer <= 0.0 {
            m.wind_up = wind_up_step(m.wind_up);
            let w = m.wind_up;
            HoldRequest {
                position: px(hdef.aim_pos) + offset,
                hold_angle: w,
                relative_angle: hold_angle + w + hdef.aim_angle.to_radians() + e_off,
                melee_aim: true,
                ..idle
            }
        } else {
            m.wind_up = 0.0;
            idle
        }
    } else {
        m.wind_up -= 15.0 * DT;
        if m.wind_up < -PI {
            end_hit(world, e);
            super::hold::queue(world, holder, e, idle);
            return;
        }
        if def.swing {
            // UNVERIFIED: `SwingPos` is used as written (sim units).
            HoldRequest {
                position: Vec2::new(def.swing_pos[0], def.swing_pos[1]),
                hold_angle: m.wind_up,
                relative_angle: hold_angle + e_off,
                ..idle
            }
        } else {
            idle
        }
    };
    super::hold::queue(world, holder, e, req);
}

/// §4.6: one queued contact.
fn handle_impact(world: &mut World, e: Entity, imp: &MeleeImpact) {
    let (user, attack, component) = {
        let Some(w) = world.get::<Weapon>(e) else {
            return;
        };
        let Some(m) = w.melee.as_ref() else {
            return;
        };
        (
            m.user,
            w.defs.melee_attack.clone(),
            w.defs.defs.melee.as_ref().map_or(0, |d| d.component),
        )
    };
    let Some(user) = user else {
        end_hit(world, e);
        return;
    };
    let struck = match imp.target {
        Contacted::Limb(ch, limb) => u16::try_from(limb).ok().map(|l| Target::Limb(ch, l)),
        Contacted::Collider(ch) => Some(Target::Character(ch)),
        Contacted::Structure(s) => Some(Target::Structure(s)),
        Contacted::Item(i) => Some(Target::Item(i)),
        _ => None,
    };
    if crate::sim::scripting::blow_stopped(world, e, component, struck) {
        end_hit(world, e);
        return;
    }
    let space = world
        .get::<Weapon>(e)
        .and_then(|w| w.body.and_then(|b| b.space));
    let at = to_world(world, space, imp.point);
    let mut damage = 0.0;
    let mut limb_sound = None;
    if let Some(a) = attack.as_ref() {
        let hit = Hit {
            attack: a,
            multiplier: (1.0 + stat_value(world, user, StatType::MeleeAttackMultiplier.key()))
                * (1.0 + super::quality_modifier(world, e, "strikingpowermultiplier")),
            attacker: Some(user),
            source: Some(e),
            penetration: 0.0,
            dt: 1.0,
        };
        let o = match imp.target {
            Contacted::Limb(ch, limb) => attack::attack_limb(world, &hit, ch, limb, at),
            Contacted::Collider(ch) => attack::attack_character(world, &hit, ch, at),
            Contacted::Structure(s) => attack::attack_structure(world, &hit, s, at),
            Contacted::Item(i) => {
                let ok = world
                    .get::<crate::sim::ItemRef>(i)
                    .and_then(|r| {
                        world
                            .get_resource::<super::WeaponLibrary>()?
                            .facts
                            .get(r.prefab)
                            .cloned()
                    })
                    .is_some_and(|f| f.durability.damaged_by_melee_weapons)
                    && world.get::<ItemCondition>(i).is_some_and(|c| c.value > 0.0);
                if ok {
                    attack::attack_item(world, &hit, i, at)
                } else {
                    attack::Outcome::default()
                }
            }
            _ => return,
        };
        damage = o.damage;
        limb_sound = o.limb_sound;
    }
    if let (Some(item), Some(prefab)) = (gid(world, e), world.get::<Weapon>(e).map(|w| w.prefab)) {
        let target = match imp.target {
            Contacted::Limb(c, l) => attack::HitKind::Limb {
                character: gid(world, c).unwrap_or_default(),
                limb: l,
            },
            Contacted::Item(i) => attack::HitKind::Item(gid(world, i).unwrap_or_default()),
            Contacted::Structure(s) => {
                attack::HitKind::Structure(gid(world, s).unwrap_or_default())
            }
            _ => attack::HitKind::Other,
        };
        super::event(
            world,
            super::WeaponEvent::Impact {
                item,
                prefab,
                position: at,
                target,
                damage,
                limb_sound,
                user: gid(world, user),
            },
        );
    }
    // 4. Skill roll, 5. effects with the target.
    let degree = super::degree_of_success(world, e, component, Some(user));
    let roll = {
        let mut rng = world.resource_mut::<Unsynced>();
        range_f32(&mut rng.0, 0.0, 0.5)
    };
    let conditional = if roll > degree {
        ActionType::OnFailure
    } else {
        ActionType::OnSuccess
    };
    let user_id = gid(world, user);
    let (character, limb, use_target) = match imp.target {
        Contacted::Limb(c, l) => (
            Some(c),
            Some(Target::Limb(c, l as u16)),
            Some(Target::Character(c)),
        ),
        Contacted::Collider(c) => (Some(c), None, Some(Target::Character(c))),
        Contacted::Item(i) => (None, None, Some(Target::Item(i))),
        Contacted::Structure(s) => (None, None, Some(Target::Structure(s))),
        _ => (None, None, None),
    };
    let args = ApplyArgs {
        character: character.or(Some(user)),
        user: user_id,
        limb,
        use_target,
        position: Some(at),
        ..ApplyArgs::new(1.0)
    };
    apply_component_effects(world, e, component, conditional, &args);
    apply_component_effects(world, e, component, ActionType::OnUse, &args);
    let _ = world.get::<Ragdoll>(user);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wind_up_and_swing_timings() {
        // §4.4: π/4 after 16 ticks of + 3·dt; a swing from π/4 ends after
        // 16 ticks of − 15·dt.
        let mut w = 0.0f32;
        let mut n = 0;
        while w < FRAC_PI_4 {
            w = wind_up_step(w);
            n += 1;
        }
        assert_eq!(n, 16);
        let mut s = FRAC_PI_4;
        let mut m = 0;
        while s >= -PI {
            s -= 15.0 * DT;
            m += 1;
        }
        assert_eq!(m, 16);
    }
}
