// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character health: afflictions, vitality, oxygen, pressure, stun and
//! death, wired into the character update.
//!
//! Rules: `docs/specs/character-health.md` (the container, §7.1 order
//! inside the character update, §13 burns from fire) and
//! `docs/specs/afflictions.md` (instances and special classes).
//!
//! Design: every character with a health container has an entry in the
//! [`Healths`] resource (keyed by game id), so the character pass can reach
//! it while it holds the character and ragdoll components. The pure logic
//! lives in [`CharacterHealth`] (no ECS, no physics); this module builds a
//! [`BodyView`] from the ragdoll, calls it and applies the [`HealthOut`]
//! (kill, stun, impulses) to the character and its body.
//!
//! Where health runs:
//! - `TickSet::Characters`, inside each character's update between the
//!   body steps (pressure, oxygen available, health update; `ragdoll.md`
//!   §13 steps 14–17). Hull oxygen used by character N is seen by N + 1.
//! - `TickSet::Animation`, after the ragdoll pass: this tick's impact
//!   damage events become `blunttrauma` hits at the closest limb.
//! - `TickSet::Structures` (right after the hulls): this tick's fire damage
//!   areas burn characters (`fire.md` §9.1).
//!
//! Status effects (affliction effects, periodic effects, OnDamaged,
//! OnDeath, OnFire) are hooks: timers run, nothing is applied.

pub mod container;
pub mod instance;
pub mod saved;
pub mod tick;
pub mod told;
pub mod treatment;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_core::random::MtRandom;
use abyssal_physics::{Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::world::World;

use crate::EntityId;
use crate::sim::components::{EntityIndex, EntityOrder, TickCount};
use crate::sim::fire::{FireReach, Fires};
use crate::sim::schedule::TickSet;
use crate::sim::water::HullState;
use crate::sim::{STEP, Simulation};

pub use container::{
    AfflictionEffectRequest, AttackAffliction, AttackResult, BodyView, CauseOfDeath,
    CauseOfDeathType, CharacterHealth, HealthEffect, HealthOut, HitLook, LastDamage, LimbHit,
    LimbModifiers, LimbSound, LimbView, MissingAffliction, RECENT_ATTACKS, RecentAttack,
};
pub(crate) use container::{HeldHit, RolledHit};
pub use instance::{Affliction, HuskStage};
pub use tick::{DEPTH_WITHOUT_LEVEL, HullAir};

use super::env::Env;
use super::math::mul;
use super::ragdoll::{Ragdoll, apply_impulse, pose, velocity, warn_err};
use super::{Character, CharacterEvent, CharacterEvents, SIM_TO_DISPLAY, control};

/// Health containers by character id.
#[derive(Resource, Debug, Default)]
pub struct Healths(pub HashMap<EntityId, CharacterHealth>);

/// The affliction registry characters were spawned with.
#[derive(Resource, Debug, Clone)]
pub struct AfflictionRegistry(pub Arc<AfflictionPrefabs>);

/// Something health did that the client, AI or game session reacts to.
#[derive(Debug, Clone, PartialEq)]
pub enum HealthEvent {
    /// A character died.
    Died {
        /// The character.
        character: EntityId,
        /// Why.
        cause: CauseOfDeathType,
        /// The cause affliction's identifier.
        affliction: Option<String>,
        /// The killer.
        killer: Option<EntityId>,
    },
    /// A character imploded (pressure).
    Imploded {
        /// The character.
        character: EntityId,
    },
    /// A husk appendage should be attached or removed (ragdoll hook).
    HuskAppendage {
        /// The character.
        character: EntityId,
        /// The husk affliction.
        affliction: String,
        /// Attach or remove.
        attach: bool,
    },
    /// A character should turn into a husk (character spawning hook).
    HuskTransformation {
        /// The character.
        character: EntityId,
        /// The husk affliction.
        affliction: String,
    },
    /// A hit did damage; consumed by the status-effect system
    /// (`status-effects.md` §3.2 `OnDamaged`).
    Damaged {
        /// The character.
        character: EntityId,
        /// What it suffered.
        damage: Box<LastDamage>,
    },
    /// A husk infection has reached a stage the character notices
    /// (`afflictions.md` §7.2 "Messages").
    HuskMessage {
        /// The character.
        character: EntityId,
        /// The stage.
        stage: HuskStage,
    },
    /// An affliction has reached the strength that weighs on whoever gave it
    /// (`character-health.md` §7.4).
    Weighs {
        /// Who has it.
        character: EntityId,
        /// Who gave it.
        source: EntityId,
        /// The flat karma change.
        change: f32,
    },
    /// An affliction that Steam has an achievement for has come or gone; never
    /// in the outbox (`achievements.md` §3.1).
    Achievement {
        /// Who has or had it.
        character: EntityId,
        /// The achievement.
        name: &'static str,
    },
    /// A hit that wounds or bleeds, for the client's particles
    /// (`character-health.md` §5.5 step 4); also bites into a dead body,
    /// which change no health (`animation.md` §16.8).
    LimbHit {
        /// The character hit.
        character: EntityId,
        /// How it looks.
        look: HitLook,
    },
    /// Affliction status effects are due; consumed by the status-effect
    /// system in the same tick (`afflictions.md` §5.4).
    AfflictionEffects {
        /// The character.
        character: EntityId,
        /// What to apply.
        request: AfflictionEffectRequest,
    },
}

/// Outbox of [`HealthEvent`]s, drained by [`Simulation::take_health_events`].
#[derive(Resource, Debug, Default)]
pub struct HealthEvents(pub Vec<HealthEvent>);

/// Length of the character event outbox before this tick's ragdoll pass.
#[derive(Resource, Debug, Default)]
struct ImpactMark(usize);

/// One affliction for drawing and the HUD.
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionSnapshot {
    /// Identifier.
    pub identifier: String,
    /// Strength.
    pub strength: f32,
    /// Limb health index (`None` = whole body).
    pub limb_health: Option<usize>,
}

/// Health of one character for the client.
#[derive(Debug, Clone, PartialEq)]
pub struct HealthSnapshot {
    /// Vitality (min vitality while dead).
    pub vitality: f32,
    /// Max vitality.
    pub max_vitality: f32,
    /// Oxygen amount −100…100.
    pub oxygen: f32,
    /// Oxygen available 0…100.
    pub oxygen_available: f32,
    /// Alive.
    pub alive: bool,
    /// Unconscious.
    pub unconscious: bool,
    /// Afflictions with strength > 0, in map order.
    pub afflictions: Vec<AfflictionSnapshot>,
}

/// Registers the health systems.
pub(crate) fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(
        mark_impacts
            .in_set(TickSet::Animation)
            .before(super::controllers),
    );
    schedule.add_systems(
        apply_impacts
            .in_set(TickSet::Animation)
            .after(super::ragdolls),
    );
    schedule.add_systems(apply_fire.in_set(TickSet::Structures));
    schedule.add_systems(
        apply_crew_hits
            .in_set(TickSet::Physics)
            .after(crate::sim::sub_level::submarine_level_update)
            .before(super::step_physics),
    );
}

/// Submarine impact damage to the crew (`physics.md` §6.7.7 step 4): one
/// impact-damage (`blunttrauma`) hit of the given strength at the limb
/// closest to the point, with the stun through the never-lowering setter.
fn apply_crew_hits(world: &mut World) {
    let hits = match world.get_resource_mut::<super::sub_contact::CrewHits>() {
        Some(mut h) if !h.0.is_empty() => std::mem::take(&mut h.0),
        _ => return,
    };
    let Some(index) = world.get_resource::<EntityIndex>() else {
        return;
    };
    let targets: Vec<_> = hits
        .iter()
        .filter_map(|h| index.get(h.character).map(|e| (e, *h)))
        .collect();
    for (e, hit) in targets {
        let mut heard = None;
        with_healths(world, &[e], |hc, _, _, _, _| {
            let Some(blunt) = hc.health.known.blunttrauma else {
                return;
            };
            let Some(limb) = CharacterHealth::closest_limb(hc.body, hit.point) else {
                return;
            };
            let t = AttackAffliction::new(blunt, hit.amount);
            let at = LimbHit {
                point: Some(hit.point),
                ..LimbHit::default()
            };
            let result = hc.health.damage_limb_hit(
                hc.reg,
                hc.rng,
                hc.body,
                hc.out,
                limb,
                &[t],
                hit.stun,
                1.0,
                None,
                true,
                &at,
            );
            heard = hc
                .health
                .heard(hc.reg, &result)
                .zip(hc.body.limbs.get(limb).map(|l| l.position));
        });
        if let Some((sound, position)) = heard {
            crate::sim::weapons::event(
                world,
                crate::sim::weapons::WeaponEvent::LimbSound { position, sound },
            );
        }
    }
}

/// Inserts the health resources.
pub(crate) fn insert_resources(world: &mut World) {
    world.insert_resource(Healths::default());
    world.insert_resource(HealthEvents::default());
    world.insert_resource(ImpactMark::default());
}

fn game_time(world: &World) -> f64 {
    world
        .get_resource::<TickCount>()
        .map_or(0.0, |t| t.0 as f64 * STEP)
}

/// Creates the health container of a new character (`character-health.md`
/// §2–§3), when the prefabs carry the four irremovable afflictions.
pub(crate) fn on_spawn(
    world: &mut World,
    prefabs: &CharacterPrefabs,
    prefab: &CharacterPrefab,
    id: EntityId,
) -> Option<f32> {
    if prefabs.afflictions.prefabs.is_empty() {
        return None;
    }
    let same = world
        .get_resource::<AfflictionRegistry>()
        .is_some_and(|r| Arc::ptr_eq(&r.0, &prefabs.afflictions));
    if !same {
        world.insert_resource(AfflictionRegistry(prefabs.afflictions.clone()));
    }
    let reg = prefabs.afflictions.clone();
    let config = prefab.health_config("");
    let health =
        world.resource_scope(|_, mut rng: bevy_ecs::prelude::Mut<crate::sim::Unsynced>| {
            CharacterHealth::new(
                &reg,
                &config,
                &prefab.identifier,
                prefab.params.needs_air,
                prefab.params.needs_water,
                prefab.params.is_machine,
                &mut rng.0,
            )
        });
    match health {
        Ok(mut h) => {
            h.uses_husk_appendage = prefab.params.use_husk_appendage;
            if prefab.identifier.eq_ignore_ascii_case("human") {
                h.stun_resist = crate::sim::pvp::duel(world).map_or(0.0, |d| d.stun_resist);
            }
            let m = h.max_vitality;
            world.resource_mut::<Healths>().0.insert(id, h);
            Some(m)
        }
        Err(e) => {
            tracing::error!("{}: no health: {e}", prefab.identifier);
            None
        }
    }
}

/// The body as health sees it.
pub(crate) fn body_view(
    solver: &Solver,
    env: &Env,
    ch: &Character,
    rd: &Ragdoll,
    limb_healths: usize,
) -> BodyView {
    let offset = env.sub_position(rd.sub);
    let limbs = rd
        .limbs
        .iter()
        .map(|l| {
            let health_index = rd
                .params
                .limbs
                .iter()
                .find(|p| p.id >= 0 && p.id as usize == l.id)
                .map(|p| p.health_index)
                .filter(|&i| i >= 0 && (i as usize) < limb_healths)
                .map(|i| i as usize);
            let p = pose(solver, l.body).position;
            LimbView {
                limb_type: l.limb_type,
                health_index,
                severed: l.severed,
                hidden: l.hidden,
                ignore_collisions: l.ignore_collisions,
                mass: l.mass,
                position: [
                    p.x * SIM_TO_DISPLAY + offset[0],
                    p.y * SIM_TO_DISPLAY + offset[1],
                ],
                sim_position: [p.x, p.y],
                dir: if l.mirrors { l.dir } else { 1.0 },
                angle: pose(solver, l.body).angle,
            }
        })
        .collect();
    BodyView {
        limbs,
        main_limb: rd.main_limb(),
        in_water: rd.in_water,
        head_in_water: rd.head_in_water,
        ragdolled: ch.ragdolled,
        modifiers: ch.armour.clone(),
        time: 0.0,
    }
}

/// Applies what health asked for to the character and its body, and
/// mirrors the health state the body reads (stun, incapacitated, max
/// vitality).
#[allow(clippy::too_many_arguments)]
fn apply_out(
    solver: &mut Solver,
    dt: f32,
    reg: &AfflictionPrefabs,
    h: &CharacterHealth,
    ch: &mut Character,
    rd: &mut Ragdoll,
    out: HealthOut,
    events: &mut Vec<HealthEvent>,
) {
    ch.stun = h.stun();
    ch.max_vitality = h.max_vitality;
    ch.incapacitated = h.incapacitated(reg);
    if out.reset_pull_joints {
        rd.reset_pull_joints(solver);
    }
    for effect in out.effects {
        match effect {
            HealthEffect::Impulse { limb, impulse, cap } => {
                let Some(l) = rd.limbs.get(limb) else {
                    continue;
                };
                let body = l.body;
                let at = pose(solver, body).position;
                apply_impulse(solver, body, Vec2::new(impulse[0], impulse[1]), at);
                if let Some(cap) = cap {
                    let v = velocity(solver, body);
                    let speed = v.length();
                    if speed > cap && speed > 0.0 {
                        warn_err(
                            "velocity",
                            solver.set_linear_velocity(body, mul(v, cap / speed)),
                        );
                    }
                }
            }
            HealthEffect::Implode => {
                let com = rd.center_of_mass(solver);
                for l in rd.limbs.iter().filter(|l| !l.severed) {
                    let at = pose(solver, l.body).position;
                    apply_impulse(solver, l.body, mul(com - at, 50.0), at);
                }
                events.push(HealthEvent::Imploded { character: ch.id });
            }
            HealthEffect::HuskAppendage { affliction, attach } => {
                events.push(HealthEvent::HuskAppendage {
                    character: ch.id,
                    affliction: reg.prefabs[affliction].identifier.clone(),
                    attach,
                });
            }
            HealthEffect::HuskTransformation { affliction } => {
                events.push(HealthEvent::HuskTransformation {
                    character: ch.id,
                    affliction: reg.prefabs[affliction].identifier.clone(),
                });
            }
            HealthEffect::Damaged(damage) => events.push(HealthEvent::Damaged {
                character: ch.id,
                damage,
            }),
            HealthEffect::Achievement(name) => events.push(HealthEvent::Achievement {
                character: ch.id,
                name,
            }),
            HealthEffect::Weighs { source, change } => events.push(HealthEvent::Weighs {
                character: ch.id,
                source,
                change,
            }),
            HealthEffect::HuskMessage(stage) => events.push(HealthEvent::HuskMessage {
                character: ch.id,
                stage,
            }),
            HealthEffect::StatusEffects(request) => {
                events.push(HealthEvent::AfflictionEffects {
                    character: ch.id,
                    request,
                });
            }
        }
    }
    if let Some(cause) = out.killed {
        if ch.alive {
            ch.alive = false;
            ch.incapacitated = true;
            rd.on_death(solver, dt);
        }
        events.push(HealthEvent::Died {
            character: ch.id,
            cause: cause.kind,
            affliction: cause.affliction.map(|i| reg.prefabs[i].identifier.clone()),
            killer: cause.killer,
        });
    }
}

/// Health state of the character pass (`TickSet::Characters`): containers
/// and hull air taken out of the world for the pass and put back after it.
pub(crate) struct Pass {
    healths: HashMap<EntityId, CharacterHealth>,
    reg: Option<Arc<AfflictionPrefabs>>,
    air: HashMap<Entity, HullAir>,
    used: Vec<Entity>,
    events: Vec<HealthEvent>,
    time: f64,
    /// Blood decals of this pass's bleeding hits (`decals.md` §7).
    blood: Vec<crate::sim::decals::BloodSplat>,
    /// The loaded level (real-world depth, maximum entity depth).
    level: Option<crate::sim::level::LevelInfo>,
    /// Mods want a say in hits, and the hits that wait for it.
    watched: bool,
    held: Vec<(EntityId, HeldHit)>,
    /// Bleeding wounds mods were asked about, and those they take care of.
    wounds: Vec<crate::sim::scripting::Wound>,
    resting: Vec<(EntityId, u64)>,
}

/// Reports the hits a container noted (§5.5 step 4).
fn report_hits(h: &mut CharacterHealth, id: EntityId, out: &mut Vec<HealthEvent>) {
    out.extend(h.take_hits().into_iter().map(|look| HealthEvent::LimbHit {
        character: id,
        look,
    }));
}

/// The blood decals of a container's noted bleeding hits (§5.5 step 4):
/// only for a character in a hull, at the limb's world position unless
/// the hit gave a point, scale clamp(B / 5, 0.5, 1).
fn blood_splats(
    h: &mut CharacterHealth,
    solver: &Solver,
    env: &Env,
    ch: &Character,
    rd: &Ragdoll,
    out: &mut Vec<crate::sim::decals::BloodSplat>,
) {
    let hits = h.take_blood();
    let Some(hull) = ch.hull else {
        return;
    };
    for (limb, bleeding, point) in hits {
        let point = point.or_else(|| {
            let l = rd.limbs.get(limb)?;
            let p = pose(solver, l.body).position;
            let o = env.sub_position(rd.sub);
            Some([p.x * SIM_TO_DISPLAY + o[0], p.y * SIM_TO_DISPLAY + o[1]])
        });
        if let Some(point) = point {
            out.push(crate::sim::decals::BloodSplat {
                character: ch.id,
                hull,
                point,
                scale: crate::sim::decals::blood_scale(bleeding),
            });
        }
    }
}

fn push_blood(world: &mut World, blood: Vec<crate::sim::decals::BloodSplat>) {
    if !blood.is_empty()
        && let Some(mut r) = world.get_resource_mut::<crate::sim::decals::DecalRequests>()
    {
        r.blood.extend(blood);
    }
}

impl Pass {
    /// Takes the containers and the hulls' air out of the world.
    pub(crate) fn begin(world: &mut World) -> Self {
        let (wounds, resting) = crate::sim::scripting::wounds(world);
        let mut healths = world
            .get_resource_mut::<Healths>()
            .map(|mut h| std::mem::take(&mut h.0))
            .unwrap_or_default();
        if let Some(index) = world.get_resource::<EntityIndex>() {
            healths.retain(|id, _| {
                index
                    .get(*id)
                    .is_some_and(|e| world.get::<Character>(e).is_some())
            });
        }
        let mut air = HashMap::default();
        if !healths.is_empty()
            && let Some(order) = world.get_resource::<EntityOrder>()
        {
            for &e in &order.hulls {
                if let Some(h) = world.get::<HullState>(e) {
                    air.insert(
                        e,
                        HullAir {
                            oxygen: h.oxygen,
                            volume: h.volume(),
                            water_percentage: h.water_percentage(),
                            lethal: h.lethal,
                        },
                    );
                }
            }
        }
        Self {
            healths,
            reg: world
                .get_resource::<AfflictionRegistry>()
                .map(|r| r.0.clone()),
            air,
            used: Vec::new(),
            events: Vec::new(),
            time: game_time(world),
            blood: Vec::new(),
            level: world
                .get_resource::<crate::sim::level::LevelState>()
                .map(|l| l.info),
            watched: crate::sim::scripting::watches_damage(world),
            held: Vec::new(),
            wounds,
            resting,
        }
    }

    /// `ragdoll.md` §13 steps 14–17 for one character: pressure, oxygen
    /// available, health multiplier and the health update. Returns false
    /// when the character has no health container (the body then decays
    /// the stun itself).
    pub(crate) fn update(
        &mut self,
        solver: &mut Solver,
        env: &Env,
        rng: &mut MtRandom,
        dt: f32,
        ch: &mut Character,
        rd: &mut Ragdoll,
    ) -> bool {
        let Some(reg) = self.reg.clone() else {
            return false;
        };
        let Some(h) = self.healths.get_mut(&ch.id) else {
            return false;
        };
        let mut body = body_view(solver, env, ch, rd, h.limbs.len());
        body.time = self.time;
        let mut out = HealthOut::default();
        h.set_stun_strength(&reg, ch.stun);
        // The character's world y (collider, else first limb): the
        // real-world depth of §12.1 and the maximum entity depth of §7.1.
        let world_y = rd
            .collider()
            .map(|c| c.body)
            .or_else(|| rd.limbs.first().map(|l| l.body))
            .and_then(|b| solver.body(b))
            .map(|b| b.position().y * SIM_TO_DISPLAY + env.sub_position(rd.sub)[1]);
        let depth = match (self.level, world_y) {
            (Some(l), Some(y)) => l.real_world_depth(y),
            _ => DEPTH_WITHOUT_LEVEL,
        };
        // §7.1 step 1: the character's own world y or its submarine's
        // below the level's maximum entity depth → disable, then kill
        // (cause Pressure), stop (`physics.md` §6.8.4).
        let below = |y: f32| y < crate::sim::level::MAX_ENTITY_DEPTH;
        if self.level.is_some()
            && (world_y.is_some_and(below)
                || rd.sub.is_some_and(|_| below(env.sub_position(rd.sub)[1])))
        {
            super::set_enabled(solver, ch, rd, false);
            h.kill(
                &reg,
                CauseOfDeath {
                    kind: CauseOfDeathType::Pressure,
                    affliction: None,
                    killer: None,
                },
                &mut out,
            );
            apply_out(solver, dt, &reg, h, ch, rd, out, &mut self.events);
            return true;
        }
        let hull = ch.hull.and_then(|e| self.air.get(&e).copied());
        h.update_pressure(&reg, rng, &body, hull.as_ref(), depth, dt, &mut out);
        if !h.dead {
            if h.needs_oxygen(body.in_water) {
                let air = ch.hull.and_then(|e| self.air.get_mut(&e).map(|a| (e, a)));
                let air = match air {
                    Some((e, a)) => {
                        self.used.push(e);
                        Some(a)
                    }
                    None => None,
                };
                h.update_oxygen_available(air, &body, dt, self.time);
            }
            h.apply_stacked_health_multiplier();
            h.watched = self.watched;
            let own = self.resting.iter().filter(|(id, _)| *id == ch.id);
            h.resting.clear();
            h.resting.extend(own.map(|(_, a)| *a));
            h.update(&reg, rng, &body, dt, &mut out);
            self.held.extend(h.held.drain(..).map(|hit| (ch.id, hit)));
            rd.anim.speed_multiplier = h.speed_multiplier(rd.anim.speed_stack);
            rd.anim.penalties = super::slowdown::Penalties::of(h, &reg, &body, ch.humanoid);
            rd.anim.inverted = h
                .afflictions()
                .any(|(a, _)| reg.prefabs[a.prefab].is_type("invertcontrols"));
        }
        blood_splats(h, solver, env, ch, rd, &mut self.blood);
        report_hits(h, ch.id, &mut self.events);
        apply_out(solver, dt, &reg, h, ch, rd, out, &mut self.events);
        true
    }

    /// Puts the containers back, writes the hulls' oxygen and the events.
    pub(crate) fn finish(self, world: &mut World) {
        if let Some(mut h) = world.get_resource_mut::<Healths>() {
            h.0.extend(self.healths);
        }
        for e in self.used {
            if let (Some(a), Some(mut h)) = (self.air.get(&e), world.get_mut::<HullState>(e)) {
                h.set_oxygen(a.oxygen);
            }
        }
        push_blood(world, self.blood);
        push_events(world, self.events);
        settle(world, self.held);
        crate::sim::scripting::wounds_updated(world, &self.wounds);
    }
}

/// Everything a health call outside the character pass gets.
pub struct HealthCx<'a> {
    /// The container.
    pub health: &'a mut CharacterHealth,
    /// The affliction registry.
    pub reg: &'a AfflictionPrefabs,
    /// The unsynced stream.
    pub rng: &'a mut MtRandom,
    /// The body.
    pub body: &'a BodyView,
    /// What the body must do afterwards.
    pub out: &'a mut HealthOut,
}

/// Runs `f` on characters' health containers with a full context and
/// applies the results. `f` gets each character's context in list order.
pub(crate) fn with_healths(
    world: &mut World,
    entities: &[Entity],
    mut f: impl FnMut(&mut HealthCx<'_>, &Character, &Ragdoll, &Env, &Solver),
) {
    let Some(reg) = world
        .get_resource::<AfflictionRegistry>()
        .map(|r| r.0.clone())
    else {
        return;
    };
    let Some(mut healths) = world
        .get_resource_mut::<Healths>()
        .map(|mut h| std::mem::take(&mut h.0))
    else {
        return;
    };
    let mut events = Vec::new();
    let mut blood = Vec::new();
    let watched = crate::sim::scripting::watches_damage(world);
    let mut held = Vec::new();
    let time = game_time(world);
    super::for_characters(world, entities, |cx, ch, rd| {
        let Some(h) = healths.get_mut(&ch.id) else {
            return;
        };
        let mut body = body_view(cx.solver, cx.env, ch, rd, h.limbs.len());
        body.time = time;
        let mut out = HealthOut::default();
        h.set_stun_strength(&reg, ch.stun);
        h.watched = watched;
        {
            let mut hc = HealthCx {
                health: h,
                reg: &reg,
                rng: cx.rng,
                body: &body,
                out: &mut out,
            };
            f(&mut hc, ch, rd, cx.env, cx.solver);
        }
        blood_splats(h, cx.solver, cx.env, ch, rd, &mut blood);
        report_hits(h, ch.id, &mut events);
        held.extend(h.held.drain(..).map(|hit| (ch.id, hit)));
        apply_out(cx.solver, cx.dt, &reg, h, ch, rd, out, &mut events);
    });
    push_blood(world, blood);
    if let Some(mut h) = world.get_resource_mut::<Healths>() {
        h.0.extend(healths);
    }
    push_events(world, events);
    settle(world, held);
}

/// Brings a character back to life (`character-health.md` §11.4): health and alive flag; severed limbs are not
/// restored yet. Whether it was done.
pub(crate) fn revive(world: &mut World, e: Entity, remove_injuries: bool) -> bool {
    use crate::sim::scripting::{Arg, REVIVE, Target, around};
    let this = |_: &World| {
        let args = vec![
            ("removeAllInjuries", Arg::Bool(remove_injuries)),
            ("createNetworkEvent", Arg::Bool(false)),
        ];
        (Arg::Thing(Target::Character(e)), args)
    };
    let done = around(world, REVIVE, this, |world, args| {
        let wanted = match args.first() {
            Some((_, Arg::Bool(all))) => *all,
            _ => remove_injuries,
        };
        let mut had = false;
        with_healths(world, &[e], |hc, _, _, _, _| {
            hc.health.revive(hc.reg, wanted, hc.body, hc.out);
            had = true;
        });
        if had && let Some(mut character) = world.get_mut::<Character>(e) {
            character.alive = true;
            character.incapacitated = false;
        }
        had
    });
    done == Some(true)
}

/// Asks mods about the hits that wait for them, and lets land what they leave.
fn settle(world: &mut World, held: Vec<(EntityId, HeldHit)>) {
    for (id, hit) in held {
        let Some(e) = world.get_resource::<EntityIndex>().and_then(|i| i.get(id)) else {
            continue;
        };
        if let Some((hit, counts)) = crate::sim::scripting::ask_hit(world, e, hit) {
            let told = hit.clone();
            with_healths(world, &[e], |hc, _, _, _, _| {
                let hit = hit.clone();
                { &mut *hc.health }.harm(hc.reg, hc.rng, hc.body, hc.out, hit, counts);
            });
            crate::sim::scripting::hit_landed(world, e, &told, counts);
        }
    }
}

/// Rolls a hit anew: mods have changed what it is to do.
pub(crate) fn roll_again(world: &mut World, target: Entity, held: &mut HeldHit) {
    with_healths(world, &[target], |hc, _, _, _, _| {
        let (h, body) = (&hc.health, hc.body);
        let (templates, k) = (held.rolled.templates.clone(), held.rolled.multiplier);
        held.rolled = h.roll_hit(hc.reg, hc.rng, body, held.limb, &templates, k, &held.hit);
    });
}

/// Reports health events; talents answer a death at once
/// (`talents/03-abilities.md` §5).
fn push_events(world: &mut World, mut events: Vec<HealthEvent>) {
    events.retain(|e| match e {
        HealthEvent::Achievement { character, name } => {
            crate::sim::feats::afflicted_or_cured(world, *character, name);
            false
        }
        _ => true,
    });
    if events.is_empty() {
        return;
    }
    let deaths: Vec<(EntityId, Option<EntityId>, CauseOfDeathType)> = events
        .iter()
        .filter_map(|e| match e {
            HealthEvent::Died {
                character,
                cause,
                killer,
                ..
            } => Some((*character, *killer, *cause)),
            _ => None,
        })
        .collect();
    let weighs: Vec<(EntityId, EntityId, f32)> = events
        .iter()
        .filter_map(|e| match e {
            HealthEvent::Weighs {
                character,
                source,
                change,
            } => Some((*character, *source, *change)),
            _ => None,
        })
        .collect();
    if let Some(mut ev) = world.get_resource_mut::<HealthEvents>() {
        ev.0.extend(events);
    }
    for (character, source, change) in weighs {
        if let Some(e) = world.resource::<EntityIndex>().get(character) {
            crate::sim::net::deeds::grown(world, e, source, change);
        }
    }
    for (victim, killer, cause) in deaths {
        let index = world.resource::<EntityIndex>();
        let (victim, killer) = (index.get(victim), killer.and_then(|k| index.get(k)));
        if let Some(victim) = victim {
            let left = cause == CauseOfDeathType::Disconnected;
            crate::sim::talents::character_died(world, victim, killer, left);
            crate::sim::feats::died(world, victim, killer, cause);
        }
    }
}

/// A hit on one limb (`DamageLimb`, `character-health.md` §5.5) that lets
/// the attacker's talents change the afflictions before they do harm.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Blow<'a> {
    /// The limb.
    pub limb: usize,
    /// The affliction templates.
    pub templates: &'a [AttackAffliction],
    /// Damage multiplier.
    pub multiplier: f32,
    /// Who deals it.
    pub attacker: Option<EntityId>,
    /// Recalculate the vitality at once.
    pub recalc: bool,
    /// Penetration, hit point and source.
    pub hit: LimbHit,
}

/// Deals a blow with the attack's stun; `then` sees the result and whether
/// the character was dead before.
pub(crate) fn deal_with(
    world: &mut World,
    target: Entity,
    blow: &Blow<'_>,
    stun: f32,
    mut then: impl FnMut(&mut HealthCx<'_>, &AttackResult, bool),
) {
    let mut rolled = None;
    let asks = crate::sim::scripting::watches_damage(world);
    let changes = crate::sim::talents::change_damage_of(world, blow.attacker);
    if asks || changes {
        with_healths(world, &[target], |hc, _, _, _, _| {
            hc.health.set_stun(hc.reg, stun, false, hc.body, hc.out);
            let (h, b) = (&hc.health, blow);
            rolled = Some(h.roll_hit(
                hc.reg,
                hc.rng,
                hc.body,
                b.limb,
                b.templates,
                b.multiplier,
                &b.hit,
            ));
        });
        if let Some(r) = &mut rolled
            && changes
        {
            crate::sim::talents::change_damage(world, blow.attacker, target, r);
        }
    }
    if asks && let Some(rolled) = rolled {
        let held = HeldHit {
            limb: blow.limb,
            rolled,
            attacker: blow.attacker,
            recalc: blow.recalc,
            hit: blow.hit,
        };
        let left = crate::sim::scripting::ask_hit(world, target, held);
        with_healths(world, &[target], |hc, _, _, _, _| {
            let was_dead = hc.health.dead;
            let result = left
                .clone()
                .map_or_else(AttackResult::default, |(hit, counts)| {
                    { &mut *hc.health }.harm(hc.reg, hc.rng, hc.body, hc.out, hit, counts)
                });
            then(hc, &result, was_dead);
        });
        if let Some((hit, counts)) = left {
            crate::sim::scripting::hit_landed(world, target, &hit, counts);
        }
        return;
    }
    with_healths(world, &[target], |hc, _, _, _, _| {
        let was_dead = hc.health.dead;
        let (h, b) = (&mut *hc.health, blow);
        let (reg, rng, body) = (hc.reg, &mut *hc.rng, hc.body);
        let r = match rolled.take() {
            Some(r) => r,
            None => {
                h.set_stun(reg, stun, false, body, hc.out);
                h.roll_hit(reg, rng, body, b.limb, b.templates, b.multiplier, &b.hit)
            }
        };
        let r = h.land_hit(
            reg, rng, body, hc.out, b.limb, r, b.attacker, b.recalc, &b.hit,
        );
        then(hc, &r, was_dead);
    });
}

fn mark_impacts(world: &mut World) {
    let n = world
        .get_resource::<CharacterEvents>()
        .map_or(0, |e| e.0.len());
    world.insert_resource(ImpactMark(n));
}

/// Impact damage (`ragdoll.md` §8.3 step 4): a `blunttrauma` hit of the
/// impact's strength at the closest limb to the contact point, no stun.
fn apply_impacts(world: &mut World) {
    let start = world.get_resource::<ImpactMark>().map_or(0, |m| m.0);
    let Some(events) = world.get_resource::<CharacterEvents>() else {
        return;
    };
    let hits: Vec<(EntityId, f32, [f32; 2], [f32; 2])> = events
        .0
        .iter()
        .skip(start)
        .filter_map(|e| match e {
            CharacterEvent::ImpactDamage {
                character,
                amount,
                point,
                velocity,
                ..
            } => Some((*character, *amount, *point, *velocity)),
            _ => None,
        })
        .collect();
    if hits.is_empty() {
        return;
    }
    let targets: Vec<(Entity, f32, [f32; 2], [f32; 2])> = match world.get_resource::<EntityIndex>()
    {
        Some(index) => hits
            .iter()
            .filter_map(|(id, a, p, v)| index.get(*id).map(|e| (e, *a, *p, *v)))
            .collect(),
        None => return,
    };
    for (e, amount, point, velocity) in targets {
        let amount = crate::sim::scripting::fall_damage(world, e, amount, point, velocity);
        crate::sim::feats::harmed(world, e, None);
        with_healths(world, &[e], |hc, _, _, _, _| {
            if amount <= 0.0 {
                return;
            }
            let Some(blunt) = hc.health.known.blunttrauma else {
                return;
            };
            let Some(limb) = CharacterHealth::closest_limb(hc.body, point) else {
                return;
            };
            let t = AttackAffliction::new(blunt, amount);
            let hit = LimbHit {
                point: Some(point),
                ..LimbHit::default()
            };
            hc.health.damage_limb_hit(
                hc.reg,
                hc.rng,
                hc.body,
                hc.out,
                limb,
                &[t],
                0.0,
                1.0,
                None,
                true,
                &hit,
            );
            // §8.3 step 4: an impact clears the last damage source.
            hc.health.clear_last_damage_source();
        });
        // §8.3 step 4: the character's OnImpact effects, delta time 1, right
        // after the damage.
        crate::sim::effects::triggers::character_action(
            world,
            e,
            abyssal_content::status_effects::ActionType::OnImpact,
            1.0,
        );
    }
}

/// Burns from this tick's fires (`fire.md` §9.1, `character-health.md` §13).
fn apply_fire(world: &mut World) {
    let areas: Vec<_> = match world.get_resource::<Fires>() {
        Some(f) => f
            .damage
            .iter()
            .filter(|a| matches!(a.reach, FireReach::Characters { .. }))
            .copied()
            .collect(),
        None => return,
    };
    if areas.is_empty() || world.get_resource::<AfflictionRegistry>().is_none() {
        return;
    }
    let entities = control::order(world);
    with_healths(world, &entities, |hc, ch, rd, env, solver| {
        let Some(burn) = hc.health.known.burn else {
            return;
        };
        if !ch.alive || hc.health.dead {
            return;
        }
        let Some(own_hull) = ch.hull.and_then(|h| env.hull(h)) else {
            return;
        };
        let Some(cp) = rd.collider_pose(solver) else {
            return;
        };
        let offset = env.sub_position(rd.sub);
        let world_pos = [
            cp.position.x * SIM_TO_DISPLAY + offset[0],
            cp.position.y * SIM_TO_DISPLAY + offset[1],
        ];
        for area in &areas {
            let FireReach::Characters {
                path_limit,
                burn_per_second,
            } = area.reach
            else {
                continue;
            };
            let Some(fire_hull) = env.hull(area.hull) else {
                continue;
            };
            let origin = env.sub(env.hulls[fire_hull].sub).world;
            let local = [world_pos[0] - origin[0], world_pos[1] - origin[1]];
            if local[0] < area.min[0]
                || local[0] > area.max[0]
                || local[1] < area.min[1]
                || local[1] > area.max[1]
            {
                continue;
            }
            if path_distance(env, fire_hull, area.origin, own_hull, world_pos) > path_limit {
                continue;
            }
            let visible = hc
                .body
                .limbs
                .iter()
                .filter(|l| !l.severed && !l.hidden)
                .count();
            if visible == 0 {
                continue;
            }
            let d = fire_burn_per_limb(burn_per_second, area.dt, visible);
            for limb in 0..hc.body.limbs.len() {
                if hc.body.limbs[limb].severed {
                    continue;
                }
                let t = AttackAffliction {
                    source: area.source,
                    ..AttackAffliction::new(burn, d)
                };
                hc.health.damage_limb(
                    hc.reg,
                    hc.rng,
                    hc.body,
                    hc.out,
                    limb,
                    &[t],
                    0.0,
                    1.0,
                    area.source,
                    true,
                );
            }
            // OnFire status effects: hook.
        }
    });
}

/// A fire's burn on one limb in one update (`fire.md` §9.1 step 3): the
/// burn per second × dt, then ÷ the visible limb count, in that f32 order.
pub(crate) fn fire_burn_per_limb(burn_per_second: f32, dt: f32, visible: usize) -> f32 {
    burn_per_second * dt / visible as f32
}

/// Shortest path length between two hulls through passable gaps
/// (`fire.md` §9.4): limit 10 000, doors pass at open ≥ 0.1, other gaps at
/// open ≥ 0.75; crossing a gap costs the distance to the closest point on
/// its centre line. Unreachable → +∞.
pub fn path_distance(env: &Env, from: usize, start: [f32; 2], to: usize, end: [f32; 2]) -> f32 {
    const LIMIT: f32 = 10_000.0;
    let dist2 = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    if from == to {
        return dist2(start, end);
    }
    let n = env.hulls.len();
    let mut best = vec![f32::INFINITY; n];
    let mut entry = vec![start; n];
    let mut done = vec![false; n];
    if from >= n || to >= n {
        return f32::INFINITY;
    }
    best[from] = 0.0;
    loop {
        let Some(u) = (0..n)
            .filter(|&i| !done[i] && best[i].is_finite())
            .min_by(|&a, &b| best[a].total_cmp(&best[b]))
        else {
            return f32::INFINITY;
        };
        done[u] = true;
        if best[u] > LIMIT {
            return f32::INFINITY;
        }
        if u == to {
            return best[u] + dist2(entry[u], end);
        }
        for &g in &env.hulls[u].gaps {
            let gap = &env.gaps[g];
            let passable = if gap.has_door {
                gap.open >= 0.1
            } else {
                gap.open >= 0.75
            };
            if !passable {
                continue;
            }
            let r = env.gap_world_rect(g);
            let p = entry[u];
            let point = if gap.horizontal {
                [
                    (r[0] + r[2]) / 2.0,
                    p[1].clamp(r[3].min(r[1]), r[1].max(r[3])),
                ]
            } else {
                [
                    p[0].clamp(r[0].min(r[2]), r[2].max(r[0])),
                    (r[1] + r[3]) / 2.0,
                ]
            };
            let cost = dist2(p, point);
            for &v in gap.links.iter().take(2) {
                if v == u || v >= n || done[v] {
                    continue;
                }
                if best[u] + cost < best[v] {
                    best[v] = best[u] + cost;
                    entry[v] = point;
                }
            }
        }
    }
}

/// Health of every character for the snapshot.
pub(crate) fn snapshot_of(world: &World, ch: &Character, rd: &Ragdoll) -> Option<HealthSnapshot> {
    let h = world.get_resource::<Healths>()?.0.get(&ch.id)?;
    let reg = &world.get_resource::<AfflictionRegistry>()?.0;
    Some(HealthSnapshot {
        vitality: h.vitality_read(),
        max_vitality: h.max_vitality,
        oxygen: h.oxygen(rd.in_water),
        oxygen_available: h.oxygen_available,
        alive: ch.alive && !h.dead,
        unconscious: h.unconscious(reg),
        afflictions: h
            .afflictions()
            .filter(|(a, _)| a.strength > 0.0)
            .map(|(a, limb)| AfflictionSnapshot {
                identifier: reg.prefabs[a.prefab].identifier.clone(),
                strength: a.strength,
                limb_health: limb,
            })
            .collect(),
    })
}

impl Simulation {
    /// A character's health container.
    pub fn character_health(&self, id: EntityId) -> Option<&CharacterHealth> {
        self.world.get_resource::<Healths>()?.0.get(&id)
    }

    /// A character's health container, for settings that have no API yet
    /// (job, stats, god mode) and tests. Changes take effect next tick.
    pub fn character_health_mut(&mut self, id: EntityId) -> Option<&mut CharacterHealth> {
        self.world
            .get_resource_mut::<Healths>()
            .map(bevy_ecs::prelude::Mut::into_inner)?
            .0
            .get_mut(&id)
    }

    /// The affliction registry characters use.
    pub fn affliction_prefabs(&self) -> Option<&AfflictionPrefabs> {
        self.world
            .get_resource::<AfflictionRegistry>()
            .map(|r| &*r.0)
    }

    pub(crate) fn health_call<R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut HealthCx<'_>, &Character, &Ragdoll) -> R,
    ) -> Option<R> {
        let e = self.character_entity(id)?;
        let mut f = Some(f);
        let mut result = None;
        with_healths(&mut self.world, &[e], |hc, ch, rd, _, _| {
            if let Some(f) = f.take() {
                result = Some(f(hc, ch, rd));
            }
        });
        result
    }

    /// `ApplyAffliction` (`character-health.md` §5.1): `identifier` of
    /// `strength` on limb `limb` (limb-specific afflictions without a limb
    /// go on every limb health). False for unknown characters or
    /// afflictions.
    pub fn apply_affliction(
        &mut self,
        id: EntityId,
        identifier: &str,
        strength: f32,
        limb: Option<usize>,
        allow_stacking: bool,
    ) -> bool {
        self.health_call(id, |hc, _, _| {
            let Some(prefab) = hc.reg.index(identifier) else {
                return false;
            };
            let t = AttackAffliction::new(prefab, strength);
            hc.health
                .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, limb, &t, allow_stacking);
            true
        })
        .unwrap_or(false)
    }

    /// The end of the campaign heals everybody on a player team
    /// (`round-flow.md` §15 step 1; `character-health.md` §11.5).
    pub fn heal_player_team(&mut self) {
        use abyssal_content::jobs::Team;
        for c in self.character_briefs() {
            if matches!(c.team, Team::Team1 | Team::Team2) {
                self.health_call(c.id, |hc, _, _| hc.health.remove_negative(hc.reg, hc.out));
            }
        }
    }

    /// Kills a character of a given cause (§11.2).
    pub(crate) fn kill_with_cause(&mut self, id: EntityId, cause: CauseOfDeath) {
        self.health_call(id, |hc, _, _| hc.health.kill(hc.reg, cause, hc.out));
    }

    /// The player gives in: the character dies of what it suffers from most
    /// (`character-health.md` §11.1).
    pub fn give_in(&mut self, id: EntityId) {
        if crate::sim::net::actions::asks(self.world()) {
            let asked = crate::sim::net::NetAction::GiveIn { character: id };
            crate::sim::net::actions::note(self.world_mut(), asked);
            return;
        }
        self.health_call(id, |hc, _, _| {
            let cause = hc.health.cause_of_death(hc.reg, hc.rng);
            hc.health.kill(hc.reg, cause, hc.out);
        });
    }

    /// An attack's afflictions hit a character (`DamageLimb`,
    /// `character-health.md` §5.5): at `limb`, or at the limb closest to
    /// the world point `at`; `stun` is the legacy attack stun. Returns the
    /// attack result.
    pub fn damage_character(
        &mut self,
        id: EntityId,
        target: DamageTarget,
        afflictions: &[AttackAffliction],
        stun: f32,
        damage_multiplier: f32,
        attacker: Option<EntityId>,
    ) -> Option<AttackResult> {
        self.health_call(id, |hc, _, _| {
            let limb = match target {
                DamageTarget::Limb(l) => Some(l),
                DamageTarget::Point(p) => CharacterHealth::closest_limb(hc.body, p),
            }?;
            Some(hc.health.damage_limb(
                hc.reg,
                hc.rng,
                hc.body,
                hc.out,
                limb,
                afflictions,
                stun,
                damage_multiplier,
                attacker,
                true,
            ))
        })
        .flatten()
    }

    /// `ReduceAffliction` (`character-health.md` §7.5) on all limbs.
    pub fn reduce_affliction(
        &mut self,
        id: EntityId,
        identifier: Option<&str>,
        amount: f32,
    ) -> bool {
        self.health_call(id, |hc, _, _| {
            hc.health.reduce(hc.reg, amount, identifier, None, hc.out);
        })
        .is_some()
    }

    /// Sets the oxygen amount (−100…100) through its setter.
    pub fn set_character_oxygen(&mut self, id: EntityId, oxygen: f32) -> bool {
        self.health_call(id, |hc, _, rd| {
            hc.health.set_oxygen(hc.reg, oxygen, rd.in_water);
        })
        .is_some()
    }

    /// Pressure protection from equipment (metres), to be set every tick
    /// (`character-health.md` §12.1).
    pub fn set_pressure_protection(&mut self, id: EntityId, metres: f32) -> bool {
        let time = game_time(&self.world);
        match self.character_health_mut(id) {
            Some(h) => {
                h.set_pressure_protection(metres, time);
                true
            }
            None => false,
        }
    }

    /// `Character.Revive` (`character-health.md` §11.4), health and
    /// alive flag; severed limbs are not restored yet.
    pub fn revive_character(&mut self, id: EntityId, remove_injuries: bool) -> bool {
        let Some(e) = self.world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        revive(&mut self.world, e, remove_injuries)
    }

    /// Drains the attack results a character received since the last
    /// call (at most [`RECENT_ATTACKS`], oldest first); empty for unknown
    /// characters. The client's damage reactions read them
    /// (`character-hud.md` §6.4).
    pub fn take_character_attacks(&mut self, id: EntityId) -> Vec<RecentAttack> {
        self.character_health_mut(id)
            .map(CharacterHealth::take_recent_attacks)
            .unwrap_or_default()
    }

    /// Drains the health event outbox (deaths, implosions, husk hooks).
    pub fn take_health_events(&mut self) -> Vec<HealthEvent> {
        self.world
            .get_resource_mut::<HealthEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }
}

/// Where an attack hits a character.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DamageTarget {
    /// A limb index.
    Limb(usize),
    /// The limb closest to a world point (px).
    Point([f32; 2]),
}

#[cfg(test)]
mod tests;
