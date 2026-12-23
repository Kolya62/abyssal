// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ranged weapons: reload with skill, charge, spread, the round lookup and
//! the shot through the projectile.
//!
//! Rules: `docs/specs/handheld-weapons.md` §3.2 (equip and update), §3.3
//! (use), §3.4 (spread), §3.5 (finding a round). Item quality and
//! stat values are not modelled yet (their terms are 0); the held weapon
//! has no body while held, so the recoil impulse on the weapon body is a
//! hook (the torque on the round is applied).

use abyssal_content::prefabs::weapons::RangedWeaponDef;
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::program::Trigger;
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, World};

use super::projectile::{Launch, character_bodies};
use super::turret::Charging;
use super::{DT, Weapon, gid};
use crate::sim::characters::Character;
use crate::sim::effects::{ApplyArgs, apply_component_effects, apply_item_effects};
use crate::sim::inventory::Inventories;
use crate::sim::talents::{AbilityObject, raise};
use crate::sim::{ItemCondition, Physics, Unsynced};

/// Runtime state of a `RangedWeapon`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RangedState {
    /// Seconds until the next shot.
    pub reload_timer: f32,
    /// Charge (s).
    pub charge: f32,
    /// Winding up or down (§3.2).
    pub charging: Charging,
    /// A use was attempted this tick.
    pub trying: bool,
    /// Component active.
    pub active: bool,
    /// The last round launched.
    pub last_projectile: Option<Entity>,
}

impl RangedState {
    /// Another update would change nothing.
    pub(crate) fn at_rest(&self, max_charge: f32) -> bool {
        self.reload_timer == 0.0
            && self.charge == 0.0
            && self.charging == Charging::Inactive
            && !self.trying
            && (max_charge > 0.0 || !self.active)
    }
}

/// Reload time before stats (§3.3 step 2): the skill-scaled reload, then
/// the dual-wield penalty (the penalty-reduction stat is 0).
pub fn base_reload(def: &RangedWeaponDef, weapons_skill: f32, by: Handling) -> f32 {
    let mut base = def.reload;
    if def.reload_skill_requirement > 0.0
        && def.reload_no_skill > def.reload
        && weapons_skill < def.reload_skill_requirement
    {
        let failure = (1.0 - weapons_skill / def.reload_skill_requirement).clamp(0.0, 1.0);
        base = def.reload + (def.reload_no_skill - def.reload) * failure;
    }
    if by.dual_penalty > 0.0 {
        let p = def.dual_wield_reload_penalty;
        base *= (p + (1.0 - p) * (1.0 - by.dual_penalty)).max(1.0);
    }
    base / (1.0 + by.speed)
}

/// Spread in degrees (§3.4) for a degree of success.
pub fn spread_degrees(def: &RangedWeaponDef, degree_of_success: f32, by: Handling) -> f32 {
    let failure = (1.0 - degree_of_success).clamp(0.0, 1.0).powi(2);
    let mut s = def.spread + (def.unskilled_spread - def.spread) * failure;
    s /= 1.0 + by.spread_reduction;
    if by.dual_penalty > 0.0 {
        s += (def.dual_wield_accuracy_penalty * by.dual_penalty).max(0.0);
    }
    s
}

/// `TickSet::Items` (§3.2): reload countdown and charge.
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(mut w) = world.get_mut::<Weapon>(e) else {
        return;
    };
    let max_charge = w
        .defs
        .defs
        .ranged
        .as_ref()
        .map_or(0.0, |d| d.max_charge_time);
    let Some(st) = w.ranged.as_mut() else {
        return;
    };
    st.reload_timer -= DT;
    if st.reload_timer < 0.0 {
        st.reload_timer = 0.0;
        if max_charge <= 0.0 {
            st.active = false;
        }
    }
    let before = st.charge;
    if st.trying && st.reload_timer <= 0.0 {
        st.charge += DT;
    } else {
        st.charge -= DT;
    }
    st.charge = st.charge.clamp(0.0, max_charge.max(0.0));
    st.trying = false;
    st.charging = if st.charge <= 0.0 {
        Charging::Inactive
    } else if st.charge < before {
        Charging::WindingDown
    } else {
        Charging::WindingUp
    };
}

/// Held items of a character that have a ranged weapon.
fn held_ranged(world: &World, user: Entity) -> usize {
    let Some(id) = gid(world, user) else {
        return 0;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return 0;
    };
    store
        .held_items(id)
        .into_iter()
        .filter_map(|i| super::entity_of(world, i))
        .filter(|&i| world.get::<Weapon>(i).is_some_and(|w| w.ranged.is_some()))
        .count()
}

/// How a character handles its ranged weapon.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Handling {
    /// How much of the penalty for two weapons it feels: 0 with one.
    pub dual_penalty: f32,
    /// `RangedSpreadReduction`.
    pub spread_reduction: f32,
    /// `RangedAttackSpeed`.
    pub speed: f32,
}

fn handling(world: &World, user: Entity) -> Handling {
    let dual_penalty = if held_ranged(world, user) > 1 {
        1.0 - stat(world, user, StatType::DualWieldingPenaltyReduction).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Handling {
        dual_penalty,
        spread_reduction: stat(world, user, StatType::RangedSpreadReduction),
        speed: stat(world, user, StatType::RangedAttackSpeed),
    }
}

fn stat(world: &World, user: Entity, stat: StatType) -> f32 {
    crate::sim::info::stat_value(world, user, stat.key())
}

/// The effective weapons skill of a character (`character-info.md` §4.5).
pub(crate) fn weapons_skill(world: &World, user: Entity) -> f32 {
    crate::sim::info::skill_level(world, user, "weapons")
}

/// The first suitable round of a weapon without side effects (the
/// crosshair's spread, `character-hud.md` §13.3).
pub(crate) fn peek_round(world: &World, weapon: Entity, def: &RangedWeaponDef) -> Option<Entity> {
    let id = gid(world, weapon)?;
    let store = world.get_resource::<Inventories>()?;
    for &inv in store.owned_by(id) {
        for item_id in store.get(inv)?.all_items() {
            let item = super::entity_of(world, item_id)?;
            if suitable(world, item, def) {
                return Some(item);
            }
            for &inner in store.owned_by(item_id) {
                for sub_id in store.get(inner).map(|i| i.all_items()).unwrap_or_default() {
                    if let Some(sub) = super::entity_of(world, sub_id)
                        && suitable(world, sub, def)
                    {
                        return Some(sub);
                    }
                }
            }
        }
    }
    None
}

/// Where a held ranged weapon points, for the crosshair
/// (`character-hud.md` §13.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangedAim {
    /// Barrel position (world px).
    pub barrel: [f32; 2],
    /// The body's aim rotation (rad, counter-clockwise, y up).
    pub rotation: f32,
    /// Spread without the random factor (rad): the weapon's skill spread
    /// (§3.4) plus the round's `spread`.
    pub spread: f32,
    /// Reload timer (s).
    pub reload: f32,
}

/// The aim state of a held ranged weapon (`None` when not held).
pub(crate) fn aim(world: &World, item: Entity) -> Option<RangedAim> {
    let w = world.get::<Weapon>(item)?;
    let def = w.defs.defs.ranged.clone()?;
    let reload = w.ranged.map_or(0.0, |r| r.reload_timer);
    let holder = w.hold.holder?;
    let pose = super::hold::pose(world, holder, item)?;
    let degree = super::degree_of_success(world, item, def.component, Some(holder));
    let round_spread = peek_round(world, item, &def)
        .and_then(|r| world.get::<Weapon>(r))
        .and_then(|r| r.defs.defs.projectile.as_ref().map(|p| p.spread))
        .unwrap_or(0.0);
    let scale = super::item_scale(world, item);
    let barrel = pose.point(def.barrel_pos, scale);
    Some(RangedAim {
        barrel: super::to_world(world, pose.space, barrel),
        rotation: pose.aim_angle(),
        spread: spread_degrees(&def, degree, handling(world, holder)).to_radians()
            + round_spread.to_radians(),
        reload,
    })
}

/// Ranged weapon use (§3.3). Returns true when the shot happened (the
/// item's OnUse effects then apply).
pub(crate) fn use_weapon(world: &mut World, user: Entity, item: Entity) -> bool {
    let Some(w) = world.get::<Weapon>(item) else {
        return false;
    };
    let Some(def) = w.defs.defs.ranged.clone() else {
        return false;
    };
    // Equipping first: it may impose a reload (§3.2).
    super::hold::sync_holder(world, item);
    if let Some(mut w) = world.get_mut::<Weapon>(item)
        && let Some(st) = w.ranged.as_mut()
    {
        st.trying = true;
    }
    // 1. Refusals.
    let alive = world
        .get::<Character>(user)
        .is_some_and(|c| c.alive && !c.removed);
    let st = world
        .get::<Weapon>(item)
        .and_then(|w| w.ranged)
        .unwrap_or_default();
    if !alive || st.reload_timer > 0.0 || st.charge < def.max_charge_time {
        return false;
    }
    let Some(pose) = world
        .get::<Weapon>(item)
        .and_then(|w| w.hold.holder)
        .and_then(|h| super::hold::pose(world, h, item))
    else {
        return false;
    };
    // 2. Reload.
    let by = handling(world, user);
    let skill = weapons_skill(world, user);
    let reload = base_reload(&def, skill, by)
        / (1.0 + super::quality_modifier(world, item, "firingratemultiplier"));
    if let Some(mut w) = world.get_mut::<Weapon>(item)
        && let Some(st) = w.ranged.as_mut()
    {
        st.active = true;
        st.reload_timer = reload;
        st.charge = 0.0;
    }
    let mut about = AbilityObject::item(item);
    raise(world, user, Trigger::OnUseRangedWeapon, &mut about);
    // AI target sight and sound to their maxima (`ai-core.md` §4.7.3).
    crate::sim::ai::targets::raise_to_max(world, item, true);
    // 3. Failure roll.
    let degree = super::degree_of_success(world, item, def.component, Some(user));
    let roll = {
        let mut rng = world.resource_mut::<Unsynced>();
        range_f32(&mut rng.0, 0.0, 0.5)
    };
    let user_id = gid(world, user);
    if roll >= degree {
        let args = ApplyArgs {
            character: Some(user),
            user: user_id,
            ..ApplyArgs::new(1.0)
        };
        apply_component_effects(world, item, def.component, ActionType::OnFailure, &args);
    }
    // 4. Rounds.
    let scale = super::item_scale(world, item);
    let barrel = pose.point(def.barrel_pos, scale);
    let rotation = pose.aim_angle();
    let spread_rad = spread_degrees(&def, degree, by).to_radians();
    let multiplier = (1.0
        + super::quality_modifier(world, item, "firepowermultiplier")
        + stat(world, user, StatType::RangedAttackMultiplier))
        * def.weapon_damage_modifier;
    let mut ignored = character_bodies(world, user);
    for h in held_bodies(world, user) {
        ignored.push(h);
    }
    let mut first = true;
    for _ in 0..def.projectile_count.max(0) {
        let Some(round) = find_round(world, item, &def, true) else {
            continue;
        };
        let damage_user = world
            .get::<Weapon>(round)
            .and_then(|w| w.defs.defs.projectile.as_ref().map(|p| p.damage_user))
            .unwrap_or(false);
        let index = world
            .get::<Weapon>(round)
            .and_then(|w| w.projectile.as_ref().map(|p| p.spread_index))
            .unwrap_or(0);
        let v = world.resource::<super::WeaponLibrary>().spread(index);
        let launch = Launch {
            user: Some(user),
            launcher: Some(item),
            space: pose.space,
            position: barrel,
            rotation: rotation + spread_rad * v,
            ignored: if damage_user {
                Vec::new()
            } else {
                ignored.clone()
            },
            damage_multiplier: multiplier,
            extra_impulse: def.launch_impulse,
        };
        // A different round snaps the last one's rope (`ropes.md` §4.3).
        let last = world
            .get::<Weapon>(item)
            .and_then(|w| w.ranged)
            .and_then(|r| r.last_projectile);
        if let Some(last) = last.filter(|&l| l != round) {
            crate::sim::ropes::snap(world, last);
        }
        super::projectile::shoot(world, round, pose.aim_source, launch);
        if crate::sim::ropes::has_rope(world, round) {
            crate::sim::ropes::attach(world, round, crate::sim::ropes::RopeSource::Item(item));
        }
        // Recoil: the torque on the round (the weapon body is a hook).
        if first && let Some(b) = world.get::<Weapon>(round).and_then(|w| w.body) {
            let advanced = world
                .get::<Weapon>(round)
                .and_then(|w| w.projectile.as_ref().map(|p| p.spread_index))
                .unwrap_or(0);
            let pv = world.resource::<super::WeaponLibrary>().spread(advanced);
            let failure = (1.0 - degree).clamp(0.0, 1.0);
            if let Some(mut physics) = world.get_resource_mut::<Physics>() {
                let solver = physics.0.solver_mut();
                let mass = solver.body(b.handle).map_or(0.0, |x| x.mass());
                let _ = solver.apply_torque(b.handle, mass * failure * failure * 20.0 * pv);
            }
        }
        first = false;
        if let Some(mut w) = world.get_mut::<Weapon>(item)
            && let Some(st) = w.ranged.as_mut()
        {
            st.last_projectile = Some(round);
        }
    }
    // 5. Client hook.
    let world_barrel = super::to_world(world, pose.space, barrel);
    if let (Some(id), Some(prefab)) = (
        gid(world, item),
        world.get::<Weapon>(item).map(|w| w.prefab),
    ) {
        super::event(
            world,
            super::WeaponEvent::Fired {
                item: id,
                prefab,
                component: def.component,
                position: world_barrel,
                angle: rotation,
            },
        );
    }
    true
}

/// Bodies of the held items of a character (pushers of holdables).
fn held_bodies(world: &World, user: Entity) -> Vec<abyssal_physics::BodyHandle> {
    let Some(id) = gid(world, user) else {
        return Vec::new();
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    store
        .held_items(id)
        .into_iter()
        .filter_map(|i| super::entity_of(world, i))
        .filter_map(|i| {
            world
                .get::<Weapon>(i)
                .and_then(|w| w.body)
                .map(|b| b.handle)
        })
        .chain(super::hold::pusher::held_by(world, user))
        .collect()
}

/// Is `round` a suitable projectile for the weapon (§3.5)?
fn suitable(world: &World, round: Entity, def: &RangedWeaponDef) -> bool {
    let Some(w) = world.get::<Weapon>(round) else {
        return false;
    };
    if w.defs.defs.projectile.is_none() {
        return false;
    }
    if def.suitable_projectiles.is_empty() {
        return true;
    }
    let Some(f) = world
        .get_resource::<super::WeaponLibrary>()
        .and_then(|l| l.facts.get(w.prefab))
    else {
        return false;
    };
    def.suitable_projectiles
        .iter()
        .any(|s| f.identifier.eq_ignore_ascii_case(s) || f.tags.iter().any(|t| t == s))
}

/// Finds a round (§3.5): a suitable projectile directly in a container of
/// the weapon, else inside a contained item (one level), applying the OnUse
/// effects of every intact round looked at that is itself a container.
pub(crate) fn find_round(
    world: &mut World,
    weapon: Entity,
    def: &RangedWeaponDef,
    apply_on_use: bool,
) -> Option<Entity> {
    let id = gid(world, weapon)?;
    let containers: Vec<_> = world.get_resource::<Inventories>()?.owned_by(id).to_vec();
    for inv in containers {
        let contained = world.resource::<Inventories>().get(inv)?.all_items();
        for item_id in contained {
            let Some(item) = super::entity_of(world, item_id) else {
                continue;
            };
            if suitable(world, item, def) {
                return Some(item);
            }
            let inner: Vec<_> = {
                let store = world.resource::<Inventories>();
                store
                    .owned_by(item_id)
                    .iter()
                    .filter_map(|&i| store.get(i))
                    .flat_map(|i| i.all_items())
                    .collect()
            };
            for sub_id in inner {
                let Some(sub) = super::entity_of(world, sub_id) else {
                    continue;
                };
                // Matches original behaviour: only a round that is itself a
                // container reacts here; the magazine reacts to the shot,
                // through the weapon's own effect.
                if apply_on_use
                    && !world.resource::<Inventories>().owned_by(sub_id).is_empty()
                    && world
                        .get::<ItemCondition>(sub)
                        .is_some_and(|c| c.value > 0.0)
                {
                    apply_item_effects(world, sub, ActionType::OnUse, &ApplyArgs::new(1.0));
                }
                if world.get_entity(sub).is_ok() && suitable(world, sub, def) {
                    return Some(sub);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: Handling = Handling {
        dual_penalty: 1.0,
        spread_reduction: 0.0,
        speed: 0.0,
    };

    fn revolver() -> RangedWeaponDef {
        RangedWeaponDef {
            component: 1,
            barrel_pos: [29.0, 11.0],
            reload: 0.5,
            reload_skill_requirement: 0.0,
            reload_no_skill: 1.0,
            spread: 0.1,
            unskilled_spread: 6.0,
            launch_impulse: 0.0,
            penetration: 0.0,
            weapon_damage_modifier: 1.0,
            projectile_count: 1,
            max_charge_time: 0.0,
            dual_wield_reload_penalty: 1.75,
            dual_wield_accuracy_penalty: 8.0,
            suitable_projectiles: Vec::new(),
            hold_trigger: false,
        }
    }

    #[test]
    fn revolver_spread_examples() {
        // handheld-weapons.md §3.7: requires weapons 40.
        let d = revolver();
        let at = |skill: f32| (skill - 40.0 + 100.0) / 200.0;
        assert!((spread_degrees(&d, at(40.0), Handling::default()) - 1.575).abs() < 1e-4);
        assert!((spread_degrees(&d, at(0.0), Handling::default()) - 2.991).abs() < 1e-4);
        assert!((spread_degrees(&d, at(100.0), Handling::default()) - 0.336).abs() < 1e-4);
        assert!((spread_degrees(&d, at(40.0), TWO) - 9.575).abs() < 1e-4);
        assert!((base_reload(&d, 40.0, TWO) - 0.875).abs() < 1e-6);
    }

    #[test]
    fn rifle_reload_with_skill() {
        // §3.7: reload 2, no-skill 5, requirement 40.
        let d = RangedWeaponDef {
            reload: 2.0,
            reload_no_skill: 5.0,
            reload_skill_requirement: 40.0,
            ..revolver()
        };
        assert!((base_reload(&d, 20.0, Handling::default()) - 3.5).abs() < 1e-6);
        assert_eq!(base_reload(&d, 40.0, Handling::default()), 2.0);
        assert_eq!(base_reload(&d, 90.0, Handling::default()), 2.0);
        assert_eq!(base_reload(&d, 0.0, Handling::default()), 5.0);
    }

    #[test]
    fn harpoon_reload_ticks() {
        // §3.7: 1.75 s counted down by the single-precision step takes 106
        // ticks (about 1e-6 s remains after 105).
        let mut t = 1.75f32;
        let mut ticks = 0;
        while t > 0.0 {
            t -= DT;
            ticks += 1;
        }
        assert_eq!(ticks, 106);
    }
}
