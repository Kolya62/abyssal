// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Explosions: an attack over a radius with falloff and cover, structure
//! damage, EMP, item damage and forces.
//!
//! Rules: `docs/specs/attacks-and-explosions.md` §7 (data), §8 (sources),
//! §9 (exploding), §10 (client hooks, reported as [`ExplosionEvent`]).
//! Not modelled (no system yet): quality and talent multipliers (§9.2:
//! the factors are 1), tinnitus. The hull decal follows `decals.md` §7.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::weapons::ExplosionDef;
use abyssal_content::status_effects::{ActionType, StatusEffectDef};
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::vector;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::attack::{capped_impulse, shape_extent, templates};
use super::{CompiledAttack, Weapon, WeaponLibrary, gid, to_space, to_world};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY, category};
use crate::sim::characters::health::{Blow, LimbHit, deal_with};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::doors::DoorState;
use crate::sim::effects::{EffectHook, EffectRef, StateKey, Target, apply_effect_list};
use crate::sim::walls::{RangedDamage, WallState};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition, ItemRef, Physics, TickCount, Unsynced};

/// Force impulses of explosions are capped at 0.2 × 64 m/s (§9.3, §9.4).
// Matches original behaviour: explosion impulse cap.
pub const FORCE_CAP: f32 = 0.2 * super::MAX_VELOCITY;
/// Nested explosions deeper than this are dropped (guards against effect
/// loops; the original has no limit).
const MAX_DEPTH: u32 = 16;

/// An explosion to run.
#[derive(Debug, Clone, Copy)]
pub struct Explosion<'a> {
    /// The data.
    pub def: &'a ExplosionDef,
    /// Status effects of its attack.
    pub effects: &'a [Arc<StatusEffectDef>],
    /// Centre (world px).
    pub position: [f32; 2],
    /// The damage source (the effect's entity).
    pub source: Option<Entity>,
    /// The attacker.
    pub attacker: Option<Entity>,
    /// A wall that gives no cover (breach explosions).
    pub ignored_cover: Option<EntityId>,
    /// Submarines whose walls the explosion does not damage (`reactor.md`
    /// §8.2: a meltdown with `ExplosionDamagesOtherSubs` false).
    pub ignored_subs: &'a [usize],
    /// A character the explosion does not touch (the monster that made a
    /// breach).
    pub ignored_character: Option<Entity>,
}

/// The client side of an explosion (§10).
#[derive(Debug, Clone, PartialEq)]
pub struct ExplosionEvent {
    /// Centre (world px).
    pub position: [f32; 2],
    /// Plain range (particles, default flash).
    pub range: f32,
    /// The centre is under water.
    pub underwater: bool,
    /// Flash: range, colour, duration (None without flash).
    pub flash: Option<(f32, [u8; 4], f32)>,
    /// Camera shake and its range.
    pub camera_shake: (f32, f32),
    /// Particle flags: sparks, shockwave, flames, underwater bubble, smoke,
    /// debris.
    pub particles: [bool; 6],
    /// The whole screen lights up: colour, range (px), duration (s).
    pub screen: Option<([u8; 4], f32, f32)>,
}

/// Nesting depth of explosions being processed.
#[derive(Resource, Debug, Default)]
pub struct ExplosionDepth(pub u32);

/// Explosion data compiled from status effects, by (effect address, index).
#[derive(Resource, Debug, Default)]
pub struct ExplosionCache(pub HashMap<(usize, usize), Arc<(ExplosionDef, CompiledAttack)>>);

/// The ignored-submarines lists of effect explosions, by (executing item,
/// effect address). The original keeps the list on each item's own effect
/// object, so it persists for that item only (`reactor.md` §8.2 step 1).
#[derive(Resource, Debug, Default)]
pub struct ExplosionIgnoredSubs(pub HashMap<(Entity, usize), Vec<usize>>);

/// `reactor.md` §8.2 step 1: every explosion inside every OnBroken effect
/// of component `k` of `item` ignores every loaded submarine other than the
/// item's own from now on.
pub(crate) fn ignore_other_subs(world: &mut World, item: Entity, k: usize) {
    let Some(fx) = world
        .get::<crate::sim::effects::ItemFx>(item)
        .map(|f| f.effects.clone())
    else {
        return;
    };
    let Some(comp) = fx.components.get(k) else {
        return;
    };
    let own = world.get::<crate::sim::SubIndex>(item).map(|s| s.0);
    let subs = world
        .get_resource::<crate::sim::SubFrames>()
        .map_or(0, |f| f.world.len());
    let others: Vec<usize> = (0..subs).filter(|&s| Some(s) != own).collect();
    let keys: Vec<usize> = comp
        .effects
        .iter()
        .map(|&i| &fx.effects[i as usize])
        .filter(|d| d.action == ActionType::OnBroken && !d.explosions.is_empty())
        .map(|d| Arc::as_ptr(d) as usize)
        .collect();
    let mut map = world.get_resource_or_insert_with(ExplosionIgnoredSubs::default);
    for key in keys {
        let list = map.0.entry((item, key)).or_default();
        for &s in &others {
            if !list.contains(&s) {
                list.push(s);
            }
        }
    }
}

/// An effect's `<Explosion>` child `n` at the hook's position (§8): the
/// effect's entity is the damage source, its user the attacker.
pub(crate) fn from_effect(world: &mut World, hook: &EffectHook, n: usize) {
    let key = (Arc::as_ptr(&hook.effect) as usize, n);
    let cached = world
        .get_resource::<ExplosionCache>()
        .and_then(|c| c.0.get(&key).cloned());
    let data = match cached {
        Some(d) => d,
        None => {
            let Some(el) = hook.effect.explosions.get(n) else {
                return;
            };
            let mut errors = Vec::new();
            let def = ExplosionDef::parse(el, &mut errors);
            for e in errors {
                crate::sim::effects::report(
                    world,
                    format!("explosion (line {}): {e}", hook.effect.line),
                );
            }
            let compiled = compile_attack(world, &def, key.0 as u64 ^ (n as u64) << 48);
            let d = Arc::new((def, compiled));
            world
                .get_resource_or_insert_with(ExplosionCache::default)
                .0
                .insert(key, d.clone());
            d
        }
    };
    let attacker = hook.user.and_then(|u| super::entity_of(world, u));
    let ignored = hook
        .entity
        .and_then(|e| {
            world
                .get_resource::<ExplosionIgnoredSubs>()?
                .0
                .get(&(e, Arc::as_ptr(&hook.effect) as usize))
                .cloned()
        })
        .unwrap_or_default();
    explode(
        world,
        &Explosion {
            def: &data.0,
            effects: &data.1.effects,
            position: hook.position,
            source: hook.entity,
            attacker,
            ignored_cover: None,
            ignored_subs: &ignored,
            ignored_character: None,
        },
    );
}

fn compile_attack(world: &World, def: &ExplosionDef, key_base: u64) -> CompiledAttack {
    let effects = match world.get_resource::<WeaponLibrary>() {
        Some(lib) => {
            let ctx = super::LibraryContext(lib);
            def.attack
                .status_effects
                .iter()
                .map(|el| {
                    Arc::new(
                        abyssal_content::status_effects::parse_status_effect(el, &ctx, false).0,
                    )
                })
                .collect()
        }
        None => Vec::new(),
    };
    CompiledAttack {
        def: def.attack.clone(),
        effects,
        key_base,
    }
}

/// Runs an explosion (§9.1).
pub fn explode(world: &mut World, x: &Explosion<'_>) {
    let depth = world.get_resource::<ExplosionDepth>().map_or(0, |d| d.0);
    if depth >= MAX_DEPTH {
        tracing::warn!("explosion nested {depth} deep: dropped");
        return;
    }
    if let Some(mut d) = world.get_resource_mut::<ExplosionDepth>() {
        d.0 += 1;
    }
    run(world, x);
    if let Some(mut d) = world.get_resource_mut::<ExplosionDepth>() {
        d.0 = d.0.saturating_sub(1);
    }
}

fn run(world: &mut World, x: &Explosion<'_>) {
    let def = x.def;
    let attack = &def.attack;
    // 1. The hull decal (`decals.md` §7: authority, in the hull at the
    // point).
    crate::sim::decals::explosion_decal(world, x.position, &def.decal, def.decal_size);
    // 1–2. Client effects use the plain range.
    let range = attack.range;
    let underwater = underwater_at(world, x.position);
    super::event(
        world,
        super::WeaponEvent::Exploded(ExplosionEvent {
            position: x.position,
            range,
            underwater,
            flash: def
                .flash
                .then(|| (def.flash_range(), def.flash_color, def.flash_duration)),
            camera_shake: (def.camera_shake, def.camera_shake_range),
            particles: [
                def.sparks,
                def.shockwave,
                def.flames,
                def.underwater_bubble,
                def.smoke,
                def.debris,
            ],
            screen: (def.screen_color != [0; 4]).then_some((
                def.screen_color,
                def.screen_color_range,
                def.screen_color_duration,
            )),
        }),
    );
    // The client sonars' disruption blips (`sonar-level-content.md` §7).
    super::super::sonar_view::record_explosion(
        world,
        x.position,
        range,
        def.attack.structure_damage > 0.0 || def.attack.item_damage > 0.0,
        def.emp_strength,
    );
    let attacker = x.attacker.or_else(|| {
        let w = world.get::<Weapon>(x.source?)?;
        w.projectile
            .as_ref()
            .and_then(|p| p.user)
            .or(w.melee.as_ref().and_then(|m| m.user))
    });
    let attacker_id = attacker.and_then(|a| gid(world, a));
    // The attacker's stats (§9.2); effects and sonar keep the plain range.
    let stat =
        |s: StatType| attacker.map_or(0.0, |a| crate::sim::info::stat_value(world, a, s.key()));
    // The quality of what explodes and of what fired it.
    let launcher = x
        .source
        .and_then(|s| world.get::<Weapon>(s)?.projectile.as_ref()?.launcher);
    let quality = |stat: &str| -> f32 {
        let items = x.source.into_iter().chain(launcher);
        items.map(|i| super::quality_modifier(world, i, stat)).sum()
    };
    let range = range
        * (1.0 + quality("explosionradius"))
        * (1.0 + stat(StatType::ExplosionRadiusMultiplier));
    let multiplier =
        (1.0 + quality("explosiondamage")) * (1.0 + stat(StatType::ExplosionDamageMultiplier));
    // 3.
    if range < 0.1 {
        return;
    }
    // 4. Structures, level objects and level walls (§9.5).
    let level_damage = attack.level_wall_damage() * multiplier;
    if attack.structure_damage > 0.0 || level_damage != 0.0 {
        let r = RangedDamage {
            position: x.position,
            range,
            damage: attack.structure_damage * multiplier,
            attacker: attacker_id,
            ignored_subs: x.ignored_subs.to_vec(),
            distance_falloff: def.distance_falloff,
            create_projectiles: attack.create_wall_damage_projectiles,
            emit_particles: attack.emit_structure_damage_particles,
        };
        if attack.structure_damage > 0.0 {
            crate::sim::walls::ranged_damage(world, &r);
        }
        crate::sim::level_triggers::explode(world, x.position, range, level_damage);
        if level_damage != 0.0 {
            crate::sim::sub_level::blast_level_walls(world, x.position, range, level_damage);
        }
    }
    // 5. Ballast flora (§9.7, `ballast-flora.md` §10.2).
    if def.ballast_flora_damage > 0.0 {
        crate::sim::ballast_flora::explosion(
            world,
            x.position,
            range,
            def.ballast_flora_damage,
            def.distance_falloff,
            attacker,
        );
    }
    // 6. EMP, 7. item repair.
    if def.emp_strength > 0.0 {
        emp(
            world,
            x.position,
            range,
            def.emp_strength,
            def.distance_falloff,
        );
    }
    if def.item_repair_strength > 0.0 {
        repair(world, x.position, range, def.item_repair_strength);
    }
    // 8.
    if attack.afflictions.is_empty()
        && def.force.abs() <= 0.01
        && attack.stun <= 0.0
        && attack.item_damage <= 0.0
        && attack.structure_damage <= 0.0
    {
        return;
    }
    let compiled = CompiledAttack {
        def: attack.clone(),
        effects: x.effects.to_vec(),
        key_base: 0,
    };
    characters(world, x, &compiled, (range, multiplier), attacker);
    items(world, x, range, multiplier);
}

/// Is a world point under water (no hull, or below the hull's surface)?
fn underwater_at(world: &World, p: [f32; 2]) -> bool {
    let Some(h) = crate::sim::effects::hull_at(world, p) else {
        return true;
    };
    let Some(hull) = world.get::<HullState>(h) else {
        return true;
    };
    let o = super::sub_origin(world, hull.sub);
    p[1] - o[1] < hull.surface
}

/// §9.3: limbs in range take the attack (falloff, cover, division by the
/// number of limbs hit) and the force.
fn characters(
    world: &mut World,
    x: &Explosion<'_>,
    attack: &CompiledAttack,
    force: (f32, f32),
    attacker: Option<Entity>,
) {
    let mut before = None;
    hurt_characters(world, x, attack, force, attacker, &mut before);
    if let Some(before) = before {
        crate::sim::characters::release_env(world, before);
    }
}

/// `kept_env`: set when somebody was in range and the surroundings were
/// kept.
fn hurt_characters(
    world: &mut World,
    x: &Explosion<'_>,
    attack: &CompiledAttack,
    (range, multiplier): (f32, f32),
    attacker: Option<Entity>,
    kept_env: &mut Option<Option<crate::sim::characters::KeptSurroundings>>,
) {
    let def = x.def;
    let chars = world.resource::<EntityOrder>().characters.clone();
    let attacker_id = attacker.and_then(|a| gid(world, a));
    for e in chars {
        let Some(ch) = world.get::<Character>(e).cloned() else {
            continue;
        };
        if ch.removed || !ch.enabled {
            continue;
        }
        if attack.def.only_humans && !ch.species.eq_ignore_ascii_case("human") {
            continue;
        }
        if (def.ignore_user && attacker == Some(e)) || x.ignored_character == Some(e) {
            continue;
        }
        let Some(rd) = world.get::<Ragdoll>(e).cloned() else {
            continue;
        };
        if (def.only_inside && rd.sub.is_none()) || (def.only_outside && rd.sub.is_some()) {
            continue;
        }
        let centre = to_space(world, rd.sub, x.position);
        let Some((cp, kept)) = ({
            let Some(physics) = world.get_resource::<Physics>() else {
                return;
            };
            let solver = physics.0.solver();
            let Some(c) = rd
                .collider()
                .and_then(|c| solver.body(c.body))
                .map(|b| b.position())
            else {
                continue;
            };
            let far = (range * 10.0).max(10_000.0) * DISPLAY_TO_SIM;
            if (c.x - centre.x).abs() > far || (c.y - centre.y).abs() > far {
                continue;
            }
            let mut kept: Vec<(usize, f32, Vec2)> = Vec::new();
            for (i, l) in rd.limbs.iter().enumerate() {
                if l.severed || l.ignore_collisions {
                    continue;
                }
                let Some(b) = solver.body(l.body) else {
                    continue;
                };
                if !rd.simple_physics && !b.is_enabled() {
                    continue;
                }
                let p = b.position();
                let extent = shape_extent(l.width, l.height, l.radius);
                let dist = (((p - centre).length() - extent) * SIM_TO_DISPLAY).max(0.0);
                if dist > range {
                    continue;
                }
                let mut factor = if def.distance_falloff {
                    1.0 - dist / range
                } else {
                    1.0
                };
                if !def.ignore_cover {
                    factor *= obstacle_multiplier(world, rd.sub, p, centre, x.ignored_cover);
                }
                if factor > 0.0 {
                    kept.push((i, factor, p));
                }
            }
            Some((c, kept))
        }) else {
            continue;
        };
        let _ = cp;
        if kept.is_empty() {
            continue;
        }
        if kept_env.is_none() {
            *kept_env = Some(crate::sim::characters::keep_env(world));
        }
        let count = kept.len();
        // Only the limb hit hardest sounds (§9.3 step 4).
        let loudest = kept
            .iter()
            .fold(None, |best: Option<(usize, f32)>, &(limb, f, _)| {
                if best.is_none_or(|(_, b)| f > b) {
                    Some((limb, f))
                } else {
                    best
                }
            })
            .map(|(limb, _)| limb)
            .filter(|_| def.play_damage_sounds);
        crate::sim::feats::harmed(world, e, x.source);
        let mut sound = None;
        let underwater = underwater_at(world, x.position);
        // Per limb: its damage after resistances (step 6).
        let mut results: Vec<(usize, f32, f32)> = Vec::new();
        for &(limb, factor, p) in &kept {
            if attack.def.hits_characters() {
                // Talents answer every limb that is hit (§9.3).
                let data = crate::sim::talents::begin_attack(world, attack, x.source, attacker, e);
                let mut list = templates(world, attack, factor, Some((count, true)), attacker_id);
                list.extend(data.afflictions);
                let stun = attack.def.stun * factor;
                // §9.3 step 4: the hit point is 0.01 px from the limb
                // towards the centre, in f32 world px (armour sectors
                // then face the explosion).
                let at = crate::sim::effects::target::limb_world_position(world, e, limb as u16);
                let point = at.map(|l| {
                    let rng = &mut world.resource_mut::<Unsynced>().0;
                    explosion_hit_point(l, x.position, rng)
                });
                let blow = Blow {
                    limb,
                    templates: &list,
                    multiplier: multiplier * data.multiplier,
                    attacker: attacker_id,
                    recalc: true,
                    hit: LimbHit {
                        point,
                        ..Default::default()
                    },
                };
                deal_with(world, e, &blow, stun, |hc, r, _| {
                    if loudest == Some(limb)
                        && let Some(at) = hc.body.limbs.get(limb).map(|l| l.position)
                    {
                        sound = hc.health.heard(hc.reg, r).map(|s| (at, s));
                    }
                    if r.damage > 0.0 {
                        let lt = hc.body.limbs.get(limb).map(|l| l.limb_type);
                        let d = hc.health.damage_after_resistances(hc.reg, r, lt);
                        results.push((limb, factor, d));
                    }
                });
            }
            // Attack status effects (§9.3 step 4).
            for (i, eff) in attack.effects.iter().enumerate() {
                let wanted = [
                    ActionType::OnUse,
                    ActionType::Always,
                    if underwater {
                        ActionType::InWater
                    } else {
                        ActionType::NotInWater
                    },
                ];
                if !wanted.contains(&eff.action) {
                    continue;
                }
                let mut targets = Vec::new();
                if eff
                    .targets
                    .any(abyssal_content::status_effects::TargetFlags::CHARACTER)
                {
                    targets.push(Target::Character(e));
                }
                if eff
                    .targets
                    .any(abyssal_content::status_effects::TargetFlags::LIMB)
                {
                    targets.push(Target::Limb(e, limb as u16));
                }
                let key = StateKey::External(attack.key_base + i as u64);
                crate::sim::effects::set_state_user(world, key, attacker_id);
                let r = EffectRef {
                    def: eff.clone(),
                    key,
                };
                apply_effect_list(
                    world,
                    &r,
                    eff.action,
                    1.0,
                    x.source,
                    targets,
                    Some(x.position),
                );
            }
            // Force.
            if def.force != 0.0 {
                let mut d = p - centre;
                if d.length_squared() <= 0.0 || !d.is_valid() {
                    let v = {
                        let mut rng = world.resource_mut::<Unsynced>();
                        vector(&mut rng.0, 1.0)
                    };
                    d = Vec2::new(v[0], v[1]);
                }
                d.normalize();
                let body = rd.limbs[limb].body;
                let extent = shape_extent(
                    rd.limbs[limb].width,
                    rd.limbs[limb].height,
                    rd.limbs[limb].radius,
                );
                let point = p - super::scale(d, extent);
                if let Some(mut physics) = world.get_resource_mut::<Physics>() {
                    capped_impulse(
                        physics.0.solver_mut(),
                        body,
                        super::scale(d, factor * def.force),
                        point,
                        FORCE_CAP,
                    );
                }
            }
        }
        if let Some((position, sound)) = sound {
            super::event(world, super::WeaponEvent::LimbSound { position, sound });
        }
        // A blow to the head makes the ears ring.
        let head = rd.limb_of_type(LimbType::Head);
        if def.play_tinnitus
            && let Some(&(_, factor, _)) = results
                .iter()
                .find(|(l, _, d)| Some(*l) == head && *d > 0.0)
            && let Some(character) = gid(world, e)
        {
            let volume = factor;
            super::event(world, super::WeaponEvent::Tinnitus { character, volume });
        }
        // §9.3 step 6: severance, limb by limb.
        if attack.def.sever_limbs_probability > 0.0 {
            sever_limbs(
                world,
                e,
                &results,
                attack.def.sever_limbs_probability,
                attacker,
            );
        }
    }
}

/// The explosion's hit point on a limb (§9.3 step 4): limb + 0.01 × the
/// unit vector towards the centre (a random unit vector from the unsynced
/// stream when the squared distance is ≤ 0.001 px²), in f32 world px.
pub(crate) fn explosion_hit_point(
    limb: [f32; 2],
    centre: [f32; 2],
    rng: &mut abyssal_core::random::MtRandom,
) -> [f32; 2] {
    let d = [centre[0] - limb[0], centre[1] - limb[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let n = if len2 <= 0.001 {
        vector(rng, 1.0)
    } else {
        let l = len2.sqrt();
        [d[0] / l, d[1] / l]
    };
    [limb[0] + 0.01 * n[0], limb[1] + 0.01 * n[1]]
}

/// §9.3 step 6 for one character: each limb with a result, in limb order,
/// skipping severed limbs and (alive) limbs that cannot be severed alive.
fn sever_limbs(
    world: &mut World,
    e: Entity,
    results: &[(usize, f32, f32)],
    probability: f32,
    attacker: Option<Entity>,
) {
    use crate::sim::characters::sever;
    let mut order: Vec<(usize, f32, f32)> = results.to_vec();
    order.sort_by_key(|r| r.0);
    for (limb, factor, damage) in order {
        let alive = world.get::<Character>(e).is_some_and(|c| c.alive);
        let legs = world
            .get::<Character>(e)
            .and_then(|c| {
                world
                    .get_resource::<crate::sim::characters::health::Healths>()?
                    .0
                    .get(&c.id)
                    .map(|h| h.params.allow_severing_legs)
            })
            .unwrap_or(false);
        let skip = world.get::<Ragdoll>(e).is_none_or(|rd| {
            rd.limbs.get(limb).is_none_or(|l| l.severed)
                || (alive && !sever::can_sever_alive(rd, limb, legs))
        });
        if skip || damage <= 0.0 {
            continue;
        }
        sever::attempt(
            world,
            e,
            &sever::Attempt {
                limb,
                probability: probability * factor,
                damage,
                allow_beheading: true,
                by_damage: true,
                attacker,
            },
        );
    }
}

/// Where the items were when the first explosion of a tick looked at them:
/// a hull that is crushed breaks in many places at once, and every breach is
/// an explosion.
#[derive(Resource, Debug, Default)]
struct ItemPlaces {
    tick: u64,
    /// In item list order.
    places: Vec<(Entity, [f32; 2])>,
}

/// Items this much farther away than the range (px) are left out without a
/// closer look. An explosion moves nothing before the next physics step, so
/// this only has to cover the items' own size.
const PLACES_MARGIN: f32 = 1000.0;

/// The items that may be in range, in list order.
fn items_near(world: &mut World, centre: [f32; 2], range: f32) -> Vec<Entity> {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    let known = world
        .remove_resource::<ItemPlaces>()
        .filter(|p| p.tick == tick);
    let order = &world.resource::<EntityOrder>().items;
    let cache = known.unwrap_or_else(|| ItemPlaces {
        tick,
        places: order
            .iter()
            .map(|&e| (e, super::item_world_position(world, e)))
            .collect(),
    });
    let far = range + PLACES_MARGIN;
    let near = order
        .iter()
        .enumerate()
        .filter(|&(i, e)| {
            // Whatever came or went since then is looked at.
            cache.places.get(i).is_none_or(|(known, p)| {
                known != e || (p[0] - centre[0]).hypot(p[1] - centre[1]) <= far
            })
        })
        .map(|(_, e)| *e)
        .collect();
    world.insert_resource(cache);
    near
}

/// §9.4 (authority): OnFire within half the range, item damage, forces.
fn items(world: &mut World, x: &Explosion<'_>, range: f32, multiplier: f32) {
    let def = x.def;
    let attack = &def.attack;
    for e in items_near(world, x.position, range) {
        let Some(condition) = world.get::<ItemCondition>(e).map(|c| c.value) else {
            continue;
        };
        if condition <= 0.0 {
            continue;
        }
        let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
            continue;
        };
        let Some(facts) = world
            .get_resource::<WeaponLibrary>()
            .and_then(|l| l.facts.get(prefab).cloned())
        else {
            continue;
        };
        let held = in_inventory(world, e);
        let pos = super::item_world_position(world, e);
        // §9.4 step 1: a held or contained item keeps its (disabled) body,
        // so its extent is subtracted too.
        let extent = facts.body.as_ref().map_or(0.0, |b| {
            shape_extent(b.width, b.height, b.radius) * facts.scale
        });
        let d = ((pos[0] - x.position[0]).hypot(pos[1] - x.position[1]) - extent).max(0.0);
        if d > range {
            continue;
        }
        if d < range / 2.0
            && def.apply_fire_effects
            && !facts.fireproof
            && !facts
                .tags
                .iter()
                .any(|t| def.ignore_fire_effects_for_tags.contains(t))
            && !fireproof_container(world, e)
        {
            crate::sim::effects::apply_item_effects(
                world,
                e,
                ActionType::OnFire,
                &crate::sim::effects::ApplyArgs::new(1.0),
            );
        }
        if facts.durability.indestructible {
            continue;
        }
        let factor = if def.distance_falloff {
            1.0 - d / range
        } else {
            1.0
        };
        let directly_inside = x
            .source
            .is_some_and(|s| crate::sim::effects::container_item(world, s) == Some(e));
        if facts.durability.damaged_by_explosions
            || (facts.damaged_by_contained_explosions && directly_inside)
        {
            let space = item_space(world, e);
            let cover = obstacle_multiplier(
                world,
                space,
                to_space(world, space, pos),
                to_space(world, space, x.position),
                x.ignored_cover,
            );
            let amount =
                super::attack::per_dt(attack.item_damage * multiplier, attack.duration, 1.0)
                    * facts.durability.explosion_damage_multiplier
                    * cover
                    * factor;
            if amount != 0.0 {
                let now = world.get::<ItemCondition>(e).map_or(0.0, |c| c.value);
                crate::sim::repair::set_condition(world, e, now - amount);
            }
        }
        // Forces: not on active projectiles, only on enabled bodies.
        if def.force == 0.0 || held {
            continue;
        }
        if world
            .get::<Weapon>(e)
            .and_then(|w| w.projectile.as_ref())
            .is_some_and(|p| p.active)
        {
            continue;
        }
        let body = world
            .get::<Weapon>(e)
            .and_then(|w| w.body)
            .map(|b| (b.handle, b.space))
            .or_else(|| {
                let id = gid(world, e)?;
                let physics = world.get_resource::<Physics>()?;
                Some((physics.0.body(id)?, physics.0.item_submarine(id)))
            });
        let Some((handle, space)) = body else {
            continue;
        };
        let centre = to_space(world, space, x.position);
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            let solver = physics.0.solver_mut();
            let Some(b) = solver.body(handle) else {
                continue;
            };
            if !b.is_enabled() || b.body_type() != abyssal_physics::BodyType::Dynamic {
                continue;
            }
            let p = b.position();
            let mut dvec = p - centre;
            if dvec.length_squared() <= 0.0 {
                continue;
            }
            dvec.normalize();
            let point = p - super::scale(dvec, extent * DISPLAY_TO_SIM);
            capped_impulse(
                solver,
                handle,
                super::scale(dvec, factor * def.force),
                point,
                FORCE_CAP,
            );
        }
    }
}

fn in_inventory(world: &World, e: Entity) -> bool {
    let Some(id) = gid(world, e) else {
        return false;
    };
    world
        .get_resource::<crate::sim::inventory::Inventories>()
        .is_some_and(|s| s.parent(id).is_some())
}

fn fireproof_container(world: &World, e: Entity) -> bool {
    let mut cur = e;
    for _ in 0..16 {
        let Some(c) = crate::sim::effects::container_item(world, cur) else {
            return false;
        };
        let fireproof = world
            .get::<ItemRef>(c)
            .and_then(|r| {
                world
                    .get_resource::<WeaponLibrary>()?
                    .facts
                    .get(r.prefab)
                    .map(|f| f.fireproof)
            })
            .unwrap_or(false);
        if fireproof {
            return true;
        }
        cur = c;
    }
    false
}

/// The space an item's position is measured in for cover tests: its own
/// body's, else its submarine's hidden space.
fn item_space(world: &World, e: Entity) -> Option<usize> {
    if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) {
        return b.space;
    }
    world.get::<crate::sim::SubIndex>(e).map(|s| s.0)
}

/// The obstacle (cover) multiplier of §9.8 between a target and the
/// explosion, both in `space` (sim units).
pub fn obstacle_multiplier(
    world: &World,
    space: Option<usize>,
    target: Vec2,
    centre: Vec2,
    ignored: Option<EntityId>,
) -> f32 {
    let Some(physics) = world.get_resource::<Physics>() else {
        return 1.0;
    };
    let solver = physics.0.solver();
    if (target - centre).length_squared() < 1e-12 {
        return 1.0;
    }
    let index = world.get_resource::<crate::sim::EntityIndex>();
    let mut multiplier = 1.0f32;
    let categories = category::ITEM | category::ITEM_BLOCKING | category::WALL;
    solver.ray_cast_filtered(target, centre, categories, |fixture, _, _, _| {
        let Some(f) = solver.fixture(fixture) else {
            return 1.0;
        };
        if f.is_sensor() {
            return 1.0;
        }
        let body = f.body();
        let factor = if physics.0.submarine_of_body(body).is_some() {
            // A submarine's outer body is "any other body".
            0.1
        } else {
            let id = EntityId(solver.body(body).map_or(0, |b| b.user_data as u16));
            let e = index.and_then(|i| i.get(id));
            match e {
                Some(e) if world.get::<DoorState>(e).is_some() => {
                    let d = world.get::<DoorState>(e);
                    if d.is_some_and(|d| !d.broken && d.amount <= 0.0 && !d.open) {
                        0.01
                    } else {
                        1.0
                    }
                }
                Some(e) if world.get::<ItemRef>(e).is_some() => 1.0,
                Some(e) => match world.get::<WallState>(e) {
                    Some(_) if ignored == Some(id) => 1.0,
                    Some(w) => {
                        let o = space_point_to_local(world, space, w.sub, centre);
                        let p = w.geometry.unrotate_point(o);
                        let sections: Vec<crate::Rect> =
                            w.sections.iter().map(|s| s.rect).collect();
                        match w.geometry.find_section(&sections, p, true) {
                            Some(i) if w.is_hole(i) => 1.0,
                            Some(i) if w.is_leaking(i) => 0.1,
                            _ => 0.01,
                        }
                    }
                    None => 0.1,
                },
                None => 0.1,
            }
        };
        multiplier *= factor;
        1.0
    });
    multiplier
}

/// A point in `space` (sim) → submarine `sub`'s local frame (px).
fn space_point_to_local(world: &World, space: Option<usize>, sub: usize, p: Vec2) -> [f32; 2] {
    let w = to_world(world, space, p);
    let o = super::sub_origin(world, sub);
    [w[0] - o[0], w[1] - o[1]]
}

/// §9.6: powered, repairable items lose condition; batteries lose charge.
fn emp(world: &mut World, centre: [f32; 2], range: f32, strength: f32, falloff: bool) {
    let list = world.resource::<EntityOrder>().items.clone();
    for e in list {
        let p = super::item_world_position(world, e);
        let d = (p[0] - centre[0]).hypot(p[1] - centre[1]);
        if d > range {
            continue;
        }
        let factor = if falloff { 1.0 - d / range } else { 1.0 };
        let Some(id) = gid(world, e) else {
            continue;
        };
        // Only the first powered component (component order) decides
        // (§9.6): not vulnerable → the item gets nothing at all.
        let (first, battery) = {
            let Some(net) = world.get_resource::<crate::sim::power::PowerNet>() else {
                continue;
            };
            let Some(i) = net.item_index(id) else {
                continue;
            };
            let mut devices: Vec<usize> = net.items()[i].devices.clone();
            devices.sort_by_key(|&d| net.devices().get(d).map_or(usize::MAX, |x| x.component));
            let Some(first) = devices
                .first()
                .and_then(|&d| net.devices().get(d))
                .map(|d| d.vulnerable_to_emp)
            else {
                continue;
            };
            let battery = devices.into_iter().find(|&d| {
                net.devices()
                    .get(d)
                    .is_some_and(|x| matches!(x.role, crate::sim::power::Role::Battery(_)))
            });
            (first, battery)
        };
        if !first {
            continue;
        }
        let repairable = world
            .get::<crate::sim::interaction::ItemInteract>(e)
            .is_some_and(|ii| {
                ii.components.iter().any(|c| {
                    c.role == abyssal_content::prefabs::interaction::ComponentRole::Repairable
                })
            });
        if repairable && let Some(c) = world.get::<ItemCondition>(e).copied() {
            crate::sim::repair::set_condition(world, e, c.value - c.max * strength * factor);
        }
        // The first light's flicker (`light-component.md` §12).
        crate::sim::lights::emp(world, e, strength * factor);
        // Only the first power container is drained.
        if let Some(d) = battery
            && let Some(mut net) = world.get_resource_mut::<crate::sim::power::PowerNet>()
            && let Some(dev) = net.devices_mut().get_mut(d)
            && let crate::sim::power::Role::Battery(b) = &mut dev.role
        {
            let c = b.charge() - b.effective_capacity() * strength * factor;
            b.set_charge(c);
        }
    }
}

/// §9.1 step 7: repairable items in range get condition back.
fn repair(world: &mut World, centre: [f32; 2], range: f32, strength: f32) {
    let list = world.resource::<EntityOrder>().items.clone();
    for e in list {
        let p = super::item_world_position(world, e);
        if (p[0] - centre[0]).hypot(p[1] - centre[1]) > range {
            continue;
        }
        let repairable = world
            .get::<crate::sim::interaction::ItemInteract>(e)
            .is_some_and(|ii| {
                ii.components.iter().any(|c| {
                    c.role == abyssal_content::prefabs::interaction::ComponentRole::Repairable
                })
            });
        if repairable && let Some(c) = world.get::<ItemCondition>(e).copied() {
            crate::sim::repair::set_condition(world, e, c.value + strength);
        }
    }
}

/// Explosion falloff factor at a distance (§9.3): 1 − d ÷ range, or 1
/// without falloff (0 outside the range).
pub fn falloff(distance: f32, range: f32, enabled: bool) -> f32 {
    if distance > range {
        0.0
    } else if enabled {
        1.0 - distance / range
    } else {
        1.0
    }
}

/// The world position of a character's limb (for tests and tools).
pub fn limb_world(world: &World, e: Entity, limb: usize) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(e)?;
    let p = world
        .get_resource::<Physics>()?
        .0
        .solver()
        .body(rd.limbs.get(limb)?.body)?
        .position();
    Some(to_world(world, rd.sub, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frag_grenade_example() {
        // attacks-and-explosions.md §11 example 2: limb at 300 px of 750 →
        // factor 0.6; explosiondamage 150 ÷ 10 limbs = 9.
        let f = falloff(300.0, 750.0, true);
        assert!((f - 0.6).abs() < 1e-6);
        assert!((150.0 * f / 10.0 - 9.0).abs() < 1e-4);
        assert!((100.0 * f / 10.0 - 6.0).abs() < 1e-4);
        assert!((7.0 * f / 10.0 - 0.42).abs() < 1e-4);
        // Wall section 200 px away: 20 × (1 − 200 ÷ 750) = 14.67.
        assert!((20.0 * falloff(200.0, 750.0, true) - 14.666_667).abs() < 1e-4);
        // Behind an intact wall: factor 0.006 → 0.09.
        assert!((150.0 * f * 0.01 / 10.0 - 0.09).abs() < 1e-4);
        assert_eq!(falloff(800.0, 750.0, true), 0.0);
        assert_eq!(falloff(300.0, 750.0, false), 1.0);
        // §11 example 3: coilgun loader, multiplier 0.2: 500 × 0.2 × 0.6.
        assert!((500.0 * 0.2 * f - 60.0).abs() < 1e-3);
        // §11 example 5: railgun shell, section 75 px of 150 → 200.
        assert!((400.0 * falloff(75.0, 150.0, true) - 200.0).abs() < 1e-4);
    }
}
