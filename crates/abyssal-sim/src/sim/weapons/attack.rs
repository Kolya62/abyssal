// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Applying an attack to a limb, a character, an item or a structure, and
//! the status effects of an attack.
//!
//! Rules: `docs/specs/attacks-and-explosions.md` §3 (multipliers, per-dt
//! damage), §5 (applying), §6.1–§6.3 (targets). Level walls take their
//! damage in [`super::projectile`] and [`super::explosion`]. Not modelled
//! yet (hooks): karma, attack logs.

use abyssal_content::characters::LimbType;
use abyssal_content::status_effects::{ActionType, TargetFlags};
use abyssal_core::random::vector;
use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::{CompiledAttack, Weapon, WeaponLibrary, gid, to_space, to_world};
use crate::EntityId;
use crate::physics::DISPLAY_TO_SIM;
use crate::sim::characters::health::{AttackAffliction, Blow, LimbHit, LimbSound, deal_with};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, EffectRef, StateKey, Target, apply_effect_list};
use crate::sim::walls::{WallAttack, WallState};
use crate::sim::{ItemCondition, ItemRef, Physics, Unsynced};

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
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    /// Damage (afflictions' vitality decrease, or condition/section damage).
    pub damage: f32,
    /// A damage modifier applied by the attack deflects projectiles
    /// (`projectiles.md` §8.4 step 10).
    pub deflected: bool,
    /// Character hits: the limb damage sound (`world-audio.md` §8.5).
    pub limb_sound: Option<LimbSound>,
}

/// Per-dt amount (§3.3): the value when the duration is exactly 0, else
/// value × dt.
pub fn per_dt(value: f32, duration: f32, dt: f32) -> f32 {
    if duration == 0.0 { value } else { value * dt }
}

/// Largest angular speed (rad/s) after an impulse at a point.
// Matches original behaviour: max angular velocity of physics bodies.
const MAX_ANGULAR_VELOCITY: f32 = 16.0;

/// Applies an impulse at a point so that the resulting speed stays within
/// `cap` (`physics.md` §6.6): what the cap takes away from the impulse
/// turns the body less too, and the spin is capped.
pub fn capped_impulse(solver: &mut Solver, body: BodyHandle, impulse: Vec2, point: Vec2, cap: f32) {
    let Some((v, m)) = solver.body(body).map(|b| (b.linear_velocity(), b.mass())) else {
        return;
    };
    if m <= 0.0 || !impulse.is_valid() || !point.is_valid() {
        return;
    }
    let mut to = v + super::scale(impulse, 1.0 / m);
    let speed = to.length();
    if speed > cap {
        to = super::scale(to, cap / speed);
    }
    let admitted = super::scale(to - v, m);
    if solver.apply_linear_impulse(body, admitted, point).is_err() {
        return;
    }
    if let Some(w) = solver.body(body).map(|b| b.angular_velocity())
        && w.abs() > MAX_ANGULAR_VELOCITY
    {
        let _ =
            solver.set_angular_velocity(body, w.clamp(-MAX_ANGULAR_VELOCITY, MAX_ANGULAR_VELOCITY));
    }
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
    attack_limb_with(world, hit, character, limb, at, penetration, true)
}

/// [`attack_limb`] with the penetration given (0 without a target limb,
/// `character-health.md` §5.5 step 1); `targeted`: the limb was aimed at
/// (§5.2), not looked up from the hit position (§5.1).
fn attack_limb_with(
    world: &mut World,
    hit: &Hit<'_>,
    character: Entity,
    limb: usize,
    at: [f32; 2],
    penetration: f32,
    targeted: bool,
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
    let Some((space, limb_pos, limb_body, main_body)) =
        world.get::<Ragdoll>(character).and_then(|rd| {
            let l = rd.limbs.get(limb)?;
            let physics = world.get_resource::<Physics>()?;
            let p = physics.0.solver().body(l.body)?.position();
            let main = rd.main_limb().map(|m| rd.limbs[m].body);
            Some((rd.sub, p, l.body, main))
        })
    else {
        return Outcome::default();
    };
    let limb_world = to_world(world, space, limb_pos);
    let direction = impulse_direction(world, hit, limb_world, at);
    if hit.source.is_some() {
        crate::sim::feats::harmed(world, character, hit.source);
    }
    let attacker_id = hit.attacker.and_then(|a| gid(world, a));
    // The talents and stats of both sides, then the afflictions
    // (character-health.md §5.5).
    let data =
        crate::sim::talents::begin_attack(world, hit.attack, hit.source, hit.attacker, character);
    let mut list = data.afflictions;
    list.extend(templates(world, hit.attack, 1.0, None, attacker_id));
    // Matches original behaviour: a hit without an aimed limb does not
    // penetrate, whatever the talents add.
    let penetration = if targeted {
        penetration + data.penetration
    } else {
        penetration
    };
    let mut damage = 0.0;
    let mut sound = None;
    let stun = def.stun;
    let multiplier = hit.multiplier * data.multiplier;
    let limb_hit = LimbHit {
        penetration,
        point: Some(at),
        source: hit.source.and_then(|s| gid(world, s)),
    };
    let mut deflected = false;
    let mut sever_damage = 0.0f32;
    let mut admitted = Vec::new();
    let mut landed = Vec::new();
    let blow = Blow {
        limb,
        templates: &list,
        multiplier,
        attacker: attacker_id,
        recalc: true,
        hit: limb_hit,
    };
    let implode = targeted && data.implode;
    deal_with(world, character, &blow, stun, |hc, r, was_dead| {
        if implode {
            hc.health.implode(hc.reg, hc.rng, hc.body, hc.out);
        }
        landed.clone_from(&r.afflictions);
        damage = r.damage;
        if !was_dead {
            admitted.clone_from(&r.afflictions);
        }
        deflected = r.applied_modifiers.iter().any(|m| m.deflect_projectiles);
        if r.damage > 0.0 {
            let lt = hc.body.limbs.get(limb).map(|l| l.limb_type);
            sever_damage = hc.health.damage_after_resistances(hc.reg, r, lt);
        }
        sound = hc.health.heard(hc.reg, r);
    });
    crate::sim::talents::end_attack(world, hit.attacker, character, &landed);
    if let Some(a) = hit.attacker.filter(|a| *a != character) {
        crate::sim::info::skills::hostile_damage_gain(world, a, character, &admitted);
        if damage > 0.0 {
            crate::sim::ai::objectives::gunnery::fought(world, a, character);
        }
    }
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
    // The push acts at the hit point mirrored through the limb's centre
    // (`character-health.md` §5.5 step 2): on the hit limb, and in full on
    // the main limb too.
    let mut away = [limb_world[0] - at[0], limb_world[1] - at[1]];
    if magnitude != 0.0
        && away == [0.0; 2]
        && let Some(mut rng) = world.get_resource_mut::<Unsynced>()
    {
        away = vector(&mut rng.0, 1.0);
    }
    let push_point = limb_pos + Vec2::new(away[0] * DISPLAY_TO_SIM, away[1] * DISPLAY_TO_SIM);
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        if magnitude != 0.0 {
            let d = if direction.length_squared() == 0.0 {
                Vec2::new(1.0, 0.0)
            } else {
                direction
            };
            let push = super::scale(d, magnitude);
            capped_impulse(solver, limb_body, push, push_point, super::MAX_IMPACT_SPEED);
            if let Some(m) = main_body.filter(|m| *m != limb_body) {
                capped_impulse(solver, m, push, push_point, super::MAX_VELOCITY);
            }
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
    effects_on(
        world,
        hit,
        &Victim {
            entity: Some(Target::Character(character)),
            limb: Some((character, limb)),
            position: (!targeted).then_some(at),
        },
        damage,
        at,
        ActionType::OnUse,
    );
    // Every bite and claw sounds (`world-audio.md` §8.5); weapons report
    // theirs with their impact.
    if hit.source.is_none()
        && hit.attacker.is_some()
        && let Some(sound) = sound.clone()
    {
        super::event(
            world,
            super::WeaponEvent::LimbSound {
                position: limb_world,
                sound,
            },
        );
    }
    // `OnAttacked` of the victim's AI (`ai-enemy.md` §10) and the damage
    // sound (`world-audio.md` §8.3).
    crate::sim::ai::enemy::report_attack(world, character, hit.attacker, damage);
    crate::sim::net::deeds::hurt(world, character, hit.attacker, damage, stun, &landed);
    Outcome {
        damage,
        deflected,
        limb_sound: sound,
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
        Some(limb) => attack_limb_with(world, hit, character, limb, at, 0.0, false),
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
    let victim = Victim {
        entity: Some(Target::Item(item)),
        limb: None,
        position: Some(at),
    };
    effects_on(world, hit, &victim, amount, at, ActionType::OnUse);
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
    if damage > 0.0 {
        let kind = match def.structure_sound_type.as_str() {
            "" => "StructureBlunt",
            kind => kind,
        };
        crate::sim::walls::attack_sound(world, wall, kind, damage, at);
        if let Some(a) = hit.attacker {
            crate::sim::talents::submarine_attacked(world, wall, a);
        }
    }
    let victim = Victim {
        entity: Some(Target::Structure(wall)),
        limb: None,
        position: Some(at),
    };
    effects_on(world, hit, &victim, damage, at, ActionType::OnUse);
    Outcome {
        damage,
        ..Outcome::default()
    }
}

/// What an attack's status effects act on.
struct Victim {
    /// The entity hit.
    entity: Option<Target>,
    /// The limb hit.
    limb: Option<(Entity, usize)>,
    /// The position given to the effects; `None`: each one happens at its
    /// executing entity (hits on a chosen limb, §5.2 step 6).
    position: Option<[f32; 2]>,
}

/// The status effects of an attack on a character (§5.1 steps 6–7).
pub(crate) fn attack_effects(
    world: &mut World,
    hit: &Hit<'_>,
    limb: Option<(Entity, usize)>,
    damage: f32,
    at: [f32; 2],
    additional: ActionType,
) {
    let victim = Victim {
        entity: limb.map(|(c, _)| Target::Character(c)),
        limb,
        position: Some(at),
    };
    effects_on(world, hit, &victim, damage, at, additional);
}

/// Remembers the attacking limb of an attack: what its effects spawn takes
/// its place and direction from it (`status-effects.md` §10.1).
pub(crate) fn set_source_limb(world: &mut World, attack: &CompiledAttack, limb: Option<Target>) {
    for i in 0..attack.effects.len() {
        let key = StateKey::External(attack.key_base + i as u64);
        crate::sim::effects::with_state(world, key, |s| s.source_limb = limb);
    }
}

/// The status effects of an attack (§5.1 steps 6–7, §5.2 step 6): the
/// conditional type (OnSuccess when the hit did damage, else OnFailure) and
/// the additional type, per declared target, each group with its executing
/// entity: the attacker, or the victim.
fn effects_on(
    world: &mut World,
    hit: &Hit<'_>,
    victim: &Victim,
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
        let key = StateKey::External(hit.attack.key_base + i as u64);
        let source_limb = crate::sim::effects::with_state(world, key, |s| {
            s.user = user;
            s.source_limb
        });
        let eff = EffectRef {
            def: def.clone(),
            key,
        };
        let f = def.targets;
        // Executing entity, targets, position.
        let mut groups: Vec<(Entity, Vec<Target>, Option<[f32; 2]>)> = Vec::new();
        if let Some(a) = hit.attacker {
            if f.any(TargetFlags::THIS) || f.any(TargetFlags::CHARACTER) {
                let t = source_limb.unwrap_or(Target::Character(a));
                groups.push((a, vec![t], victim.position));
            }
            if f.any(TargetFlags::PARENT) {
                groups.push((a, vec![Target::Character(a)], None));
            }
        }
        if let Some((ch, l)) = victim.limb {
            if f.any(TargetFlags::LIMB) {
                groups.push((ch, vec![Target::Limb(ch, l as u16)], None));
            }
            if f.any(TargetFlags::ALL_LIMBS)
                && let Some(rd) = world.get::<Ragdoll>(ch)
            {
                let all = (0..rd.limbs.len()).map(|k| Target::Limb(ch, k as u16));
                groups.push((ch, all.collect(), None));
            }
        }
        if let Some(t) = victim.entity {
            if f.nearby() {
                let mut near = Vec::new();
                crate::sim::effects::target::nearby(world, def, at, &mut near);
                groups.push((t.entity(), near, None));
            }
            if f.any(TargetFlags::USE_TARGET) {
                groups.push((t.entity(), vec![t], victim.position));
            }
        }
        if f.any(TargetFlags::CONTAINED)
            && let Some(a) = hit.attacker
        {
            let items = crate::sim::effects::character_items(world, a);
            groups.push((a, items.into_iter().map(Target::Item).collect(), None));
        }
        for (entity, targets, position) in groups {
            apply_effect_list(
                world,
                &eff,
                def.action,
                1.0,
                Some(entity),
                targets,
                position,
            );
        }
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
