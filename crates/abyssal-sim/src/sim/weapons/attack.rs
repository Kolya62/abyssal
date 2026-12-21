// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Applying an attack to a limb, a character, an item or a structure, and
//! the status effects of an attack.
//!
//! Rules: `docs/specs/attacks-and-explosions.md` §3 (multipliers, per-dt
//! damage), §5 (applying), §6.1–§6.3 (targets). Not modelled yet (hooks):
//! armour and damage modifiers (so penetration and deflection have no
//! effect; `character-health.md` reads no modifiers), talents, the
//! severance attempt of §6.1 (the spec's limb minimum severance damage and
//! joint modifiers are not read), karma, attack logs, level walls and level
//! objects (no levels).

use abyssal_content::characters::LimbType;
use abyssal_content::status_effects::{ActionType, TargetFlags};
use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::{CompiledAttack, Weapon, WeaponLibrary, gid, to_space, to_world};
use crate::EntityId;
use crate::sim::characters::health::{AttackAffliction, LimbHit, with_healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, EffectRef, StateKey, Target, apply_effect_list};
use crate::sim::walls::{WallAttack, WallState};
use crate::sim::{ItemCondition, ItemRef, Physics};

/// What an attack hit (client events, results).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitKind {
    /// A limb of a character.
    Limb {
        /// The character.
        character: EntityId,
        /// Limb index.
        limb: usize,
    },
    /// An item.
    Item(EntityId),
    /// A wall.
    Structure(EntityId),
    /// Nothing that takes damage (level, a submarine's outer body).
    Other,
}

/// An attack being applied.
#[derive(Debug, Clone, Copy)]
pub struct Hit<'a> {
    /// The attack.
    pub attack: &'a CompiledAttack,
    /// Damage multiplier (§3.1).
    pub multiplier: f32,
    /// The attacker.
    pub attacker: Option<Entity>,
    /// The projectile or melee weapon dealing it.
    pub source: Option<Entity>,
    /// Extra penetration from the launcher (§5.2 step 3).
    pub penetration: f32,
    /// Delta time of the application (weapons: 1, §3.3).
    pub dt: f32,
}

/// What a hit did.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Outcome {
    /// Damage (afflictions' vitality decrease, or condition/section damage).
    pub damage: f32,
    /// A damage modifier applied by the attack deflects projectiles
    /// (`projectiles.md` §8.4 step 10).
    pub deflected: bool,
    /// Character hits: vitality decrease of the applied damage-type and
    /// bleeding-type afflictions (the limb damage sound, `world-audio.md`
    /// §8.5).
    pub limb_sound: Option<(f32, f32)>,
}

/// Per-dt amount (§3.3): the value when the duration is exactly 0, else
/// value × dt.
pub fn per_dt(value: f32, duration: f32, dt: f32) -> f32 {
    if duration == 0.0 { value } else { value * dt }
}

/// Applies an impulse at a point and clamps the resulting speed to `cap`
/// (`physics.md` §6.6: impulses with a cap clamp the resulting velocity).
pub fn capped_impulse(solver: &mut Solver, body: BodyHandle, impulse: Vec2, point: Vec2, cap: f32) {
    let Some(b) = solver.body(body) else {
        return;
    };
    if b.mass() <= 0.0 || !impulse.is_valid() || !point.is_valid() {
        return;
    }
    if solver.apply_linear_impulse(body, impulse, point).is_err() {
        return;
    }
    clamp_speed(solver, body, cap);
}

/// Clamps a body's linear speed to `cap`.
pub fn clamp_speed(solver: &mut Solver, body: BodyHandle, cap: f32) {
    let Some(b) = solver.body(body) else {
        return;
    };
    let v = b.linear_velocity();
    let s = v.length();
    if s > cap && s > 0.0 {
        let _ = solver.set_linear_velocity(body, super::scale(v, cap / s));
    }
}

/// Max extent of a body shape in metres: circle → radius; capsule → height
/// ÷ 2 + radius; rectangle → half the diagonal (`projectiles.md` §3).
pub fn shape_extent(width: f32, height: f32, radius: f32) -> f32 {
    if radius > 0.0 {
        if height > 0.0 || width > 0.0 {
            height.max(width) / 2.0 + radius
        } else {
            radius
        }
    } else {
        ((width / 2.0).powi(2) + (height / 2.0).powi(2)).sqrt()
    }
}

/// The affliction templates of an attack, × `factor` (÷ the divisor for
/// those that divide by limb count, `divisor` = 0 for none).
pub(crate) fn templates(
    world: &World,
    attack: &CompiledAttack,
    factor: f32,
    divisor: Option<(usize, bool)>,
    attacker: Option<EntityId>,
) -> Vec<AttackAffliction> {
    let Some(reg) = world
        .get_resource::<crate::sim::characters::health::AfflictionRegistry>()
        .map(|r| r.0.clone())
    else {
        return Vec::new();
    };
    attack
        .def
        .afflictions
        .iter()
        .filter_map(|a| {
            let index = if a.identifier.is_empty() {
                let name = a.legacy_name.as_deref()?;
                reg.prefabs
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(name))
            } else {
                reg.index(&a.identifier)
            };
            let Some(index) = index else {
                tracing::debug!("attack: unknown affliction \"{}\"", a.identifier);
                return None;
            };
            let mut n = None;
            if let Some((count, cap)) = divisor
                && a.divide_by_limb_count
                && count > 0
            {
                // §9.3 step 4: the count is capped at 15 for limb-specific
                // afflictions of the damage type.
                let p = &reg.prefabs[index];
                n = Some(if cap && p.limb_specific && p.is_type("damage") {
                    count.min(15)
                } else {
                    count
                });
            }
            let strength = scaled_strength(a.strength, factor, n);
            Some(AttackAffliction {
                prefab: index,
                strength,
                probability: a.probability,
                multiply_by_max_vitality: a.multiply_by_max_vitality,
                source: attacker,
            })
        })
        .collect()
}

/// A template affliction's strength (§9.3 step 4): the multiplier is the
/// factor, divided by the limb count first when the affliction divides,
/// then multiplied into the strength. The f32 order matters: 150 × (0.6 ÷
/// 10) = 9.0 but 0.42000002 for 7.
pub(crate) fn scaled_strength(strength: f32, factor: f32, divisor: Option<usize>) -> f32 {
    let multiplier = match divisor {
        Some(n) => factor / n as f32,
        None => factor,
    };
    strength * multiplier
}

/// The impulse direction (§5.1 step 4): target − hit position, replaced by
/// the source item's velocity when it has an enabled moving body, else by
/// a projectile's rotation; normalised when longer than 0.01.
fn impulse_direction(world: &World, hit: &Hit<'_>, target: [f32; 2], at: [f32; 2]) -> Vec2 {
    let mut d = Vec2::new(target[0] - at[0], target[1] - at[1]);
    if let Some(src) = hit.source
        && let Some(w) = world.get::<Weapon>(src)
    {
        let body = w.body.and_then(|b| {
            world
                .get_resource::<Physics>()?
                .0
                .solver()
                .body(b.handle)
                .map(|b| (b.is_enabled(), b.linear_velocity(), b.angle()))
        });
        match body {
            Some((true, v, _)) if v.length_squared() > 0.0 => d = v,
            Some((_, _, angle)) if w.projectile.is_some() => d = super::dir(angle),
            None if w.projectile.is_some() => {
                if let Some(p) = &w.projectile {
                    d = super::dir(p.rotation);
                }
            }
            _ => {}
        }
    }
    if d.length() > 0.01 {
        d.normalize();
    }
    d
}

/// Attacks one limb of a character (§5.2, §6.1): a targeted limb, with the
/// attack's and the launcher's penetration.
pub fn attack_limb(
    world: &mut World,
    hit: &Hit<'_>,
    character: Entity,
    limb: usize,
    at: [f32; 2],
) -> Outcome {
    let penetration = hit.attack.def.penetration + hit.penetration;
    attack_limb_with(world, hit, character, limb, at, penetration)
}

/// [`attack_limb`] with the penetration given (0 without a target limb,
/// `character-health.md` §5.5 step 1).
fn attack_limb_with(
    world: &mut World,
    hit: &Hit<'_>,
    character: Entity,
    limb: usize,
    at: [f32; 2],
    penetration: f32,
) -> Outcome {
    let Some(ch) = world.get::<Character>(character).cloned() else {
        return Outcome::default();
    };
    if ch.removed {
        tracing::warn!("attack on a removed character {}", ch.id.0);
        return Outcome::default();
    }
    let def = &hit.attack.def;
    if def.only_humans && !ch.species.eq_ignore_ascii_case("human") {
        return Outcome::default();
    }
    let Some((space, limb_pos, limb_body, main_body, facing)) =
        world.get::<Ragdoll>(character).and_then(|rd| {
            let l = rd.limbs.get(limb)?;
            let physics = world.get_resource::<Physics>()?;
            let p = physics.0.solver().body(l.body)?.position();
            let main = rd.main_limb().map(|m| rd.limbs[m].body);
            Some((rd.sub, p, l.body, main, rd.dir))
        })
    else {
        return Outcome::default();
    };
    let limb_world = to_world(world, space, limb_pos);
    let direction = impulse_direction(world, hit, limb_world, at);
    let attacker_id = hit.attacker.and_then(|a| gid(world, a));
    // Afflictions (character-health.md §5.5).
    let list = templates(world, hit.attack, 1.0, None, attacker_id);
    let mut damage = 0.0;
    let mut sound = (0.0f32, 0.0f32);
    let stun = def.stun;
    let multiplier = hit.multiplier;
    let limb_hit = LimbHit {
        penetration,
        point: Some(at),
        source: hit.source.and_then(|s| gid(world, s)),
    };
    let mut deflected = false;
    let mut sever_damage = 0.0f32;
    with_healths(world, &[character], |hc, _, _, _, _| {
        let r = hc.health.damage_limb_hit(
            hc.reg,
            hc.rng,
            hc.body,
            hc.out,
            limb,
            &list,
            stun,
            multiplier,
            attacker_id,
            true,
            &limb_hit,
        );
        damage = r.damage;
        deflected = r.applied_modifiers.iter().any(|m| m.deflect_projectiles);
        if r.damage > 0.0 {
            let lt = hc.body.limbs.get(limb).map(|l| l.limb_type);
            sever_damage = hc.health.damage_after_resistances(hc.reg, &r, lt);
        }
        for &(index, strength) in &r.afflictions {
            let p = &hc.reg.prefabs[index];
            if p.is_type("bleeding") {
                sound.1 += p.nominal_decrease(strength);
            } else if p.is_type("damage") {
                sound.0 += p.nominal_decrease(strength);
            }
        }
    });
    // Impulses (§6.1).
    let magnitude = (def.target_impulse + def.target_force) * hit.dt;
    let attacker_dir = hit
        .attacker
        .and_then(|a| world.get::<Ragdoll>(a))
        .map_or(1.0, |r| r.dir);
    let world_impulse = Vec2::new(
        (def.target_impulse_world[0] + def.target_force_world[0]) * attacker_dir * hit.dt,
        (def.target_impulse_world[1] + def.target_force_world[1]) * hit.dt,
    );
    let _ = facing;
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        if magnitude != 0.0 {
            let d = if direction.length_squared() == 0.0 {
                Vec2::new(1.0, 0.0)
            } else {
                direction
            };
            capped_impulse(
                solver,
                limb_body,
                super::scale(d, magnitude),
                limb_pos,
                super::MAX_VELOCITY,
            );
        }
        if world_impulse.length_squared() > 0.0 {
            capped_impulse(
                solver,
                limb_body,
                world_impulse,
                limb_pos,
                super::MAX_VELOCITY,
            );
            if let Some(m) = main_body.filter(|m| *m != limb_body)
                && let Some(p) = solver.body(m).map(|b| b.position())
            {
                capped_impulse(solver, m, world_impulse, p, super::MAX_VELOCITY);
            }
        }
    }
    // Severance attempt (§6.1; `prosthetics.md` §2.1–§2.2 attack route):
    // only with damage left after resistances.
    if sever_damage > 0.0 {
        let beheading = hit.attacker.is_none_or(|a| {
            world
                .get::<Character>(a)
                .is_none_or(|c| c.species.eq_ignore_ascii_case("human") || c.input.is_some())
        });
        crate::sim::characters::sever::attempt(
            world,
            character,
            &crate::sim::characters::sever::Attempt {
                limb,
                probability: def.sever_limbs_probability,
                damage: sever_damage,
                allow_beheading: beheading,
                by_damage: true,
                attacker: hit.attacker,
            },
        );
    }
    attack_effects(
        world,
        hit,
        Some((character, limb)),
        damage,
        at,
        ActionType::OnUse,
    );
    // `OnAttacked` of the victim's AI (`ai-enemy.md` §10) and the damage
    // sound (`world-audio.md` §8.3).
    crate::sim::ai::enemy::report_attack(world, character, hit.attacker, damage);
    Outcome {
        damage,
        deflected,
        limb_sound: Some(sound),
    }
}

/// Attacks a character without a limb: the limb closest to the hit
/// position (§6.1).
pub fn attack_character(
    world: &mut World,
    hit: &Hit<'_>,
    character: Entity,
    at: [f32; 2],
) -> Outcome {
    // `character-health.md` §5.5 step 1: every limb counts (severed and
    // hidden too); penetration is 0.
    let closest = world.get::<Ragdoll>(character).and_then(|rd| {
        let physics = world.get_resource::<Physics>()?;
        let p = to_space(world, rd.sub, at);
        rd.limbs
            .iter()
            .enumerate()
            .filter_map(|(i, l)| {
                let b = physics.0.solver().body(l.body)?.position();
                Some((i, (b - p).length_squared()))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    match closest {
        Some(limb) => attack_limb_with(world, hit, character, limb, at, 0.0),
        None => Outcome::default(),
    }
}

/// Attacks an item (§6.2): condition loss × `ItemDamageMultiplier`, OnDamaged
/// past the threshold. Indestructible items take nothing.
pub fn attack_item(world: &mut World, hit: &Hit<'_>, item: Entity, at: [f32; 2]) -> Outcome {
    let Some(prefab) = world.get::<ItemRef>(item).map(|r| r.prefab) else {
        return Outcome::default();
    };
    let Some(d) = world
        .get_resource::<WeaponLibrary>()
        .and_then(|l| l.facts.get(prefab))
        .map(|f| f.durability)
    else {
        return Outcome::default();
    };
    if d.indestructible {
        return Outcome::default();
    }
    let def = &hit.attack.def;
    let amount =
        per_dt(def.item_damage * hit.multiplier, def.duration, hit.dt) * d.item_damage_multiplier;
    let Some(current) = world.get::<ItemCondition>(item).map(|c| c.value) else {
        return Outcome::default();
    };
    crate::sim::repair::set_condition(world, item, current - amount);
    if amount >= d.on_damaged_threshold && amount > 0.0 {
        crate::sim::effects::apply_item_effects(
            world,
            item,
            ActionType::OnDamaged,
            &ApplyArgs::new(1.0),
        );
    }
    attack_effects(world, hit, None, amount, at, ActionType::OnUse);
    Outcome {
        damage: amount,
        ..Outcome::default()
    }
}

/// Attacks a wall (§6.3): every section intersecting the damage-range
/// circle takes the structure damage.
pub fn attack_structure(world: &mut World, hit: &Hit<'_>, wall: Entity, at: [f32; 2]) -> Outcome {
    if world.get::<WallState>(wall).is_none() {
        return Outcome::default();
    }
    let def = &hit.attack.def;
    let attack = WallAttack {
        structure_damage: per_dt(def.structure_damage * hit.multiplier, def.duration, hit.dt),
        damage_range: def.damage_range,
        create_wall_damage_projectiles: def.create_wall_damage_projectiles,
    };
    let attacker = hit.attacker.and_then(|a| gid(world, a));
    let damage = crate::sim::walls::attack(world, wall, at, &attack, attacker);
    attack_effects(world, hit, None, damage, at, ActionType::OnUse);
    Outcome {
        damage,
        ..Outcome::default()
    }
}

/// The status effects of an attack (§5.1 steps 6–7, §5.2 step 6): the
/// conditional type (OnSuccess when the hit did damage, else OnFailure) and
/// the additional type, per declared target.
pub(crate) fn attack_effects(
    world: &mut World,
    hit: &Hit<'_>,
    limb: Option<(Entity, usize)>,
    damage: f32,
    at: [f32; 2],
    additional: ActionType,
) {
    if hit.attack.effects.is_empty() {
        return;
    }
    let conditional = if damage > 0.0 {
        ActionType::OnSuccess
    } else {
        ActionType::OnFailure
    };
    let user = hit.attacker.and_then(|a| gid(world, a));
    for (i, def) in hit.attack.effects.iter().enumerate() {
        if def.action != conditional && def.action != additional {
            continue;
        }
        let f = def.targets;
        let mut targets = Vec::new();
        if (f.any(TargetFlags::THIS) || f.any(TargetFlags::CHARACTER) || f.any(TargetFlags::PARENT))
            && let Some(a) = hit.attacker
        {
            targets.push(Target::Character(a));
        }
        if let Some((ch, l)) = limb {
            if f.any(TargetFlags::LIMB) {
                targets.push(Target::Limb(ch, l as u16));
            }
            if f.any(TargetFlags::ALL_LIMBS)
                && let Some(rd) = world.get::<Ragdoll>(ch)
            {
                for k in 0..rd.limbs.len() {
                    targets.push(Target::Limb(ch, k as u16));
                }
            }
            if f.any(TargetFlags::USE_TARGET) {
                targets.push(Target::Character(ch));
            }
        }
        if f.any(TargetFlags::CONTAINED)
            && let Some(a) = hit.attacker
        {
            for item in crate::sim::effects::character_items(world, a) {
                targets.push(Target::Item(item));
            }
        }
        let key = StateKey::External(hit.attack.key_base + i as u64);
        crate::sim::effects::set_state_user(world, key, user);
        let eff = EffectRef {
            def: def.clone(),
            key,
        };
        apply_effect_list(world, &eff, def.action, 1.0, hit.source, targets, Some(at));
    }
}

/// Is the limb a hand, arm or the like (used by melee swing impulses)?
pub(crate) fn is_leg(t: LimbType) -> bool {
    matches!(
        t,
        LimbType::LeftLeg
            | LimbType::RightLeg
            | LimbType::LeftFoot
            | LimbType::RightFoot
            | LimbType::LeftThigh
            | LimbType::RightThigh
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `attacks-and-explosions.md` §11 examples 2 and 6 in f32: the
    /// factor is divided by the limb count before it scales the strength.
    #[test]
    fn explosion_strengths_in_f32_order() {
        // Frag grenade, limb 300 px into a 750 px range, 10 kept limbs.
        let factor = 1.0f32 - 300.0 / 750.0;
        assert_eq!(scaled_strength(150.0, factor, Some(10)), 9.0);
        assert_eq!(scaled_strength(100.0, factor, Some(10)) * 0.75, 4.5);
        assert_eq!(scaled_strength(50.0, factor, None) * 0.75, 22.500_002);
        assert_eq!(scaled_strength(7.0, factor, Some(10)), 0.420_000_02);
        // Behind an intact wall (cover 0.01).
        let covered = factor * 0.01;
        assert!((scaled_strength(150.0, covered, Some(10)) - 0.09).abs() < 1e-7);
        // Depth charge: factor 0.5, 15 limbs.
        assert_eq!(scaled_strength(150.0, 0.5, Some(15)), 5.000_000_5);
        // Without a divisor: strength × factor.
        assert_eq!(scaled_strength(20.0, 0.5, None), 10.0);
    }

    #[test]
    fn per_dt_rule() {
        assert_eq!(per_dt(10.0, 0.0, 1.0 / 60.0), 10.0);
        assert_eq!(per_dt(10.0, 0.25, 1.0), 10.0);
        assert!((per_dt(10.0, 0.25, 1.0 / 60.0) - 10.0 / 60.0).abs() < 1e-6);
    }

    #[test]
    fn extents() {
        // projectiles.md §8.5: coilgun bolt 0.85 × 0.05 m → 42.57 px.
        let r = shape_extent(0.85, 0.05, 0.0) * 100.0;
        assert!((r - 42.57).abs() < 0.01, "{r}");
        assert_eq!(shape_extent(0.0, 0.0, 0.3), 0.3);
        assert!((shape_extent(0.0, 0.4, 0.1) - 0.3).abs() < 1e-6);
        // handheld-weapons.md §4.8: crowbar 0.6 × 0.1 m → 30.41 px.
        let c = shape_extent(0.6, 0.1, 0.0) * 100.0;
        assert!((c - 30.41).abs() < 0.01, "{c}");
    }
}
