// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine and the level: impacts against level walls, the depth
//! kill below the level's maximum entity depth, damage depth, and the
//! depth damage to walls below crush depth, with their sounds.
//!
//! Rules: `docs/specs/physics.md` §6.3 (level branch of the impact queue),
//! §6.4.1 (order inside the sub update, depth kill), §6.7.5 (queued
//! record), §6.7.7 step 6 (ranged structure damage of `ApplyImpact`),
//! §6.7.8 (the first-10-seconds rule); `docs/specs/wall-damage.md` §4.5
//! (submarine impact, destructible level wall touched, depth damage rows),
//! §14.7, §14.8; `docs/specs/hull-water.md` §8.5 (damage depth);
//! `docs/specs/world-audio.md` §9 (collision and depth sounds);
//! `docs/specs/level-generation.md` §24–§25.
//!
//! The begin events are recorded inside the physics step by
//! [`LevelContacts`] (a layer around the character listener) and processed
//! at the start of the next tick's physics stage, where the original's
//! submarine update sits (`game-loop.md` §5.1 step 4), after the limb
//! impacts of the same queue (Abyssal keeps two queues, so a limb impact
//! and a level impact of the same step are not interleaved in event
//! order).

use std::collections::HashMap;

use abyssal_core::random::{range_f32, vector};
use abyssal_physics::{
    BodyHandle, ContactHandle, ContactImpulse, ContactListener, FixtureHandle, JointHandle,
    Manifold, Vec2, World as Solver,
};
use bevy_ecs::prelude::{Mut, Resource, World};

use super::components::{Physics, Unsynced};
use super::level::{LevelState, MAX_ENTITY_DEPTH, RoundRules};
use super::walls::{RangedDamage, WallState, ranged_damage};
use super::{EntityOrder, STEP};
use crate::EntityId;
use crate::level_bodies::{LEVEL_CELL_TAG, LEVEL_WALL_TAG, TAG_MASK};
use crate::physics::SIM_TO_DISPLAY;

// Matches original behaviour: level impacts below 3 m/s closing speed are
// ignored, then multiplied by 3 (physics.md §6.3, wall-damage.md §14.7).
const LEVEL_IMPACT_MIN: f32 = 3.0;
const LEVEL_IMPACT_FACTOR: f32 = 3.0;
// Matches original behaviour: no level impacts in the first 10 s of a
// session's round (physics.md §6.7.8).
const LEVEL_IMPACT_GRACE: f32 = 10.0;
// Matches original behaviour: ApplyImpact's structure damage, range
// impact × 50, damage impact × 3 (physics.md §6.7.7 step 6).
const IMPACT_RANGE_FACTOR: f32 = 50.0;
const IMPACT_DAMAGE_FACTOR: f32 = 3.0;
// Matches original behaviour: a destructible level wall touched damages
// the walls in range 500 by its damage on touch (wall-damage.md §4.5).
const TOUCH_DAMAGE_RANGE: f32 = 500.0;
// Matches original behaviour: depth damage (wall-damage.md §4.5, §14.8).
const DEPTH_DAMAGE_GRACE: f32 = 60.0;
const DEPTH_INTERVAL: (f32, f32) = (5.0, 10.0);
const DEPTH_RATIO_SPAN: f32 = 500.0;
const DEPTH_CHANCE: (f32, f32) = (0.1, 1.0);
const DEPTH_DAMAGE: (f32, f32) = (50.0, 500.0);
const DEPTH_DAMAGE_RANGE: f32 = 100.0;
// Matches original behaviour: world-audio.md §9 sound values.
const COLLISION_SOUND_FACTOR: f32 = 10.0;
const COLLISION_RANGE: (f32, f32) = (2000.0, 10_000.0);
const PRESSURE_SOUND_RANGE: f32 = 20_000.0;
const WALL_SOUND_RANGE: f32 = 2000.0;
const WALL_SOUND_DAMAGE: f32 = 100.0;
// Matches original behaviour: camera.md §11 shakes.
const BOUNDS_SHAKE_FACTOR: f32 = 0.0001;
const BOUNDS_SHAKE_MAX: f32 = 5.0;
const DEPTH_SHAKE: (f32, f32) = (10.0, 50.0);

/// One begin contact between a submarine body and a level cell (§6.7.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelImpact {
    /// Submarine index.
    pub sub: usize,
    /// Sub body velocity − level body velocity at the touch (m/s).
    pub velocity: Vec2,
    /// First world-manifold point (world, sim).
    pub point: Vec2,
    /// Contact normal turned to point from the level toward the sub.
    pub normal: Vec2,
    /// The level cell (fixture user data without the tag).
    pub cell: usize,
    /// The extra wall the cell belongs to (`None`: a wall batch).
    pub wall: Option<usize>,
}

/// Level impacts waiting for the next submarine update.
#[derive(Resource, Debug, Default)]
pub struct LevelImpacts(pub Vec<LevelImpact>);

/// Per submarine: the crush depth (smallest `CrushDepth` of its walls
/// with a body that are not indestructible; +∞ without such walls,
/// `level-ruins-wrecks.md` §2.2) and the depth damage timer.
#[derive(Resource, Debug, Clone, Default)]
pub struct SubDepths {
    /// Crush depth per submarine (m).
    pub crush: Vec<f32>,
    /// Seconds until the next depth damage check.
    pub timers: Vec<f32>,
    /// Border size per submarine (display units): the pressure sound's
    /// random offset reaches min(width, height).
    pub sizes: Vec<[f32; 2]>,
}

/// A sound the submarine–level rules ask the client to play
/// (`world-audio.md` §9). Positions in world display units.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelSound {
    /// Collision with the level: `StructureBlunt`, or `StructureSlash`
    /// when the touched wall damages on touch; damage value impact × 10;
    /// the tags of the most damaged structure.
    Collision {
        /// Impact point.
        position: [f32; 2],
        /// Damage value for the sound choice.
        damage: f32,
        /// Range.
        range: f32,
        /// `StructureSlash` instead of `StructureBlunt`.
        slash: bool,
        /// The structure whose tags select the sound.
        structure: Option<EntityId>,
    },
    /// Approaching crush depth: `Pressure`, gain 1 + 2c.
    Pressure {
        /// Sub centre + a random offset.
        position: [f32; 2],
        /// lerp(0, 100, c).
        damage: f32,
        /// Gain.
        gain: f32,
        /// Range (20 000).
        range: f32,
    },
    /// A destructible level wall broke: the generic `icebreak` sound
    /// (`level-generation.md` §24.2).
    LevelWallBroken {
        /// The wall's world position.
        position: [f32; 2],
    },
    /// A wall past its crush depth: `StructureBlunt` at the wall.
    WallStrain {
        /// The wall.
        structure: EntityId,
        /// Its world position.
        position: [f32; 2],
        /// uniform(0, 100).
        damage: f32,
        /// Range (2000).
        range: f32,
    },
}

/// Sounds of the ticks since the client last took them.
#[derive(Resource, Debug, Default)]
pub struct LevelSounds(pub Vec<LevelSound>);

/// Camera shakes for the crew of a submarine (`camera.md` §11: level side
/// bounds push, crush-depth wall damage): (sub, shake); the client applies
/// `s ← max(s, shake)` when the controlled character is in that sub.
#[derive(Resource, Debug, Default)]
pub struct LevelCameraShakes(pub Vec<(usize, f32)>);

/// Inserts the resources (crush depths from the loaded walls).
pub(crate) fn build(world: &mut World, records: &crate::World) {
    let subs = records.submarines.len();
    let mut crush = vec![f32::INFINITY; subs];
    if let Some(order) = world.get_resource::<EntityOrder>() {
        for &e in &order.structures {
            if let Some(w) = world.get::<WallState>(e)
                && w.has_body
                && !w.indestructible
                && let Some(c) = crush.get_mut(w.sub)
            {
                *c = c.min(w.crush_depth);
            }
        }
    }
    let sizes = records
        .submarines
        .iter()
        .map(|s| crate::physics::hull_bounds(s).map_or([0.0; 2], |r| [r.w as f32, r.h as f32]))
        .collect();
    world.insert_resource(SubDepths {
        crush,
        timers: vec![0.0; subs],
        sizes,
    });
    world.insert_resource(LevelImpacts::default());
    world.insert_resource(LevelSounds::default());
    world.insert_resource(LevelCameraShakes::default());
}

/// The contact listener layer that queues the submarine bodies' level
/// impacts (§6.7.5) around another listener.
pub(crate) struct LevelContacts<'a, L: ContactListener + ?Sized> {
    inner: &'a mut L,
    subs: &'a HashMap<BodyHandle, usize>,
    out: &'a mut Vec<LevelImpact>,
}

impl<'a, L: ContactListener + ?Sized> LevelContacts<'a, L> {
    /// Wraps `inner`; `subs` maps submarine bodies to their index.
    pub(crate) fn new(
        inner: &'a mut L,
        subs: &'a HashMap<BodyHandle, usize>,
        out: &'a mut Vec<LevelImpact>,
    ) -> Self {
        Self { inner, subs, out }
    }

    fn record(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        other: FixtureHandle,
    ) {
        let Some(&sub) = self.subs.get(&body) else {
            return;
        };
        let Some(fixture) = world.fixture(other) else {
            return;
        };
        if fixture.user_data & TAG_MASK != LEVEL_CELL_TAG {
            return;
        }
        let other_body = fixture.body();
        let wall = world
            .body(other_body)
            .filter(|b| b.user_data & TAG_MASK == LEVEL_WALL_TAG)
            .map(|b| (b.user_data & !TAG_MASK) as usize);
        let v = |b: BodyHandle| world.body(b).map_or(Vec2::ZERO, |b| b.linear_velocity());
        let Some(c) = world.contact(contact) else {
            return;
        };
        let wm = world.world_manifold(contact).unwrap_or_default();
        // The manifold normal points from fixture A to fixture B; turned to
        // point from the level toward the sub.
        let normal = if c.body_a() == body {
            -wm.normal
        } else {
            wm.normal
        };
        self.out.push(LevelImpact {
            sub,
            velocity: v(body) - v(other_body),
            point: wm.points[0],
            normal,
            cell: (fixture.user_data & !TAG_MASK) as usize,
            wall,
        });
    }
}

impl<L: ContactListener + ?Sized> ContactListener for LevelContacts<'_, L> {
    fn fixture_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        self.inner.fixture_collision(world, contact, fixture, other)
    }

    fn body_collision(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) -> bool {
        let collide = self
            .inner
            .body_collision(world, contact, body, fixture, other);
        if collide {
            self.record(world, contact, body, other);
        }
        collide
    }

    fn fixture_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.inner
            .fixture_separation(world, contact, fixture, other);
    }

    fn body_separation(
        &mut self,
        world: &Solver,
        contact: ContactHandle,
        body: BodyHandle,
        fixture: FixtureHandle,
        other: FixtureHandle,
    ) {
        self.inner
            .body_separation(world, contact, body, fixture, other);
    }

    fn pre_solve(&mut self, world: &Solver, contact: ContactHandle, old: &Manifold) -> bool {
        self.inner.pre_solve(world, contact, old)
    }

    fn post_solve(&mut self, world: &Solver, contact: ContactHandle, impulse: &ContactImpulse) {
        self.inner.post_solve(world, contact, impulse);
    }

    fn joint_broke(&mut self, world: &Solver, joint: JointHandle, force: f32) {
        self.inner.joint_broke(world, joint, force);
    }
}

/// Submarine bodies by handle (for [`LevelContacts`]); empty without a
/// level.
pub(crate) fn submarine_bodies(world: &World) -> HashMap<BodyHandle, usize> {
    if world.get_resource::<LevelState>().is_none() {
        return HashMap::new();
    }
    let Some(physics) = world.get_resource::<Physics>() else {
        return HashMap::new();
    };
    (0..physics.0.submarine_count())
        .filter_map(|i| physics.0.submarine_body(i).map(|b| (b, i)))
        .collect()
}

/// Stores the impacts a step recorded.
pub(crate) fn queue(world: &mut World, impacts: Vec<LevelImpact>) {
    if !impacts.is_empty()
        && let Some(mut q) = world.get_resource_mut::<LevelImpacts>()
    {
        q.0.extend(impacts);
    }
}

/// The level impact value (§6.3): closing speed along the normal, ignored
/// below 3, then × 3. `None` when ignored.
pub fn level_impact(velocity: Vec2, normal: Vec2) -> Option<f32> {
    let closing = -(velocity.x * normal.x + velocity.y * normal.y);
    (closing >= LEVEL_IMPACT_MIN).then_some(closing * LEVEL_IMPACT_FACTOR)
}

/// The collision sound's range (`world-audio.md` §9): lerp(2000, 10 000,
/// (impact − 3) ÷ 2), the factor clamped to [0, 1] (Abyssal reading: a
/// lerp factor outside [0, 1] is not used by the spec's examples).
pub fn collision_sound_range(impact: f32) -> f32 {
    let t = ((impact - LEVEL_IMPACT_MIN) / 2.0).clamp(0.0, 1.0);
    COLLISION_RANGE.0 + (COLLISION_RANGE.1 - COLLISION_RANGE.0) * t
}

/// The depth damage of one wall (§4.5, §14.8): the chance threshold
/// lerp(0.1, 1, ratio) and, when the wall is past its crush depth, the
/// damage lerp(50, 500, ratio). `depth` and `crush` in metres.
pub fn depth_damage(depth: f32, crush: f32) -> (f32, Option<f32>) {
    let past = depth - crush;
    let ratio = (past / DEPTH_RATIO_SPAN).clamp(0.0, 1.0);
    let chance = lerp(DEPTH_CHANCE.0, DEPTH_CHANCE.1, ratio);
    let damage = (past > 0.0).then(|| lerp(DEPTH_DAMAGE.0, DEPTH_DAMAGE.1, ratio));
    (chance, damage)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Ranged damage waiting for the walls (outside the physics scope).
struct PendingDamage {
    position: [f32; 2],
    range: f32,
    damage: f32,
    level_damage: f32,
    sound: Option<CollisionSound>,
}

struct CollisionSound {
    impact: f32,
    slash: bool,
}

/// Per submarine, in list order, before the physics step: the depth kill,
/// the queued level impacts, the depth damage (§6.4.1 order: impacts
/// first; depth damage last). Without a level the queue is dropped and
/// nothing else runs.
pub(crate) fn submarine_level_update(world: &mut World) {
    let impacts = world
        .get_resource_mut::<LevelImpacts>()
        .map(|mut q| std::mem::take(&mut q.0))
        .unwrap_or_default();
    let Some(info) = world.get_resource::<LevelState>().map(|l| l.info) else {
        return;
    };
    let rules = world
        .get_resource::<RoundRules>()
        .copied()
        .unwrap_or_default();
    let round_time = world
        .get_resource::<super::misc_items::RoundTime>()
        .map_or(0.0, |t| t.0);
    let order = super::characters::control::order(world);
    let docked = world
        .get_resource::<super::docking::DockedSubs>()
        .cloned()
        .unwrap_or_default();
    let mut pending: Vec<PendingDamage> = Vec::new();
    let mut hits = Vec::new();
    let mut sounds = Vec::new();
    let mut shakes = Vec::new();
    let dt = STEP as f32;
    let subs = world
        .get_resource::<Physics>()
        .map_or(0, |p| p.0.submarine_count());
    for sub in 0..subs {
        // Depth kill (§6.4.1): below the maximum entity depth the body is
        // stopped and disabled; the characters there die in their own
        // update (`character-health.md` §7.1 step 1).
        let (body, position, dynamic) = {
            let p = &world.resource::<Physics>().0;
            (
                p.submarine_body(sub),
                p.submarine_world_position(sub),
                p.submarine_dynamic(sub),
            )
        };
        let (Some(body), Some(position)) = (body, position) else {
            continue;
        };
        {
            let mut p = world.resource_mut::<Physics>();
            let enabled = p.0.solver().body(body).is_some_and(|b| b.is_enabled());
            if !enabled {
                continue;
            }
            if position[1] < MAX_ENTITY_DEPTH {
                let _ = p.0.solver_mut().set_linear_velocity(body, Vec2::ZERO);
                p.0.set_body_enabled(body, false);
                tracing::info!("submarine {sub} fell below the level's maximum entity depth");
                continue;
            }
        }
        // Step 1: the level branch of the impact queue.
        let grace = rules.session && round_time < LEVEL_IMPACT_GRACE;
        for hit in impacts.iter().filter(|h| h.sub == sub) {
            if grace {
                continue;
            }
            let Some(impact) = level_impact(hit.velocity, hit.normal) else {
                continue;
            };
            let touch = hit.wall.map_or(0.0, |w| {
                world
                    .get_resource::<LevelState>()
                    .and_then(|l| l.runtime.as_ref())
                    .map_or(0.0, |r| r.damage_on_touch(w))
            });
            let mut targets = vec![sub];
            for d in docked.docked_to(sub) {
                if !targets.contains(&d) {
                    targets.push(d);
                }
            }
            world.resource_scope(|world, mut physics: Mut<Physics>| {
                for &t in &targets {
                    let Some(centre) = physics
                        .0
                        .submarine_body(t)
                        .and_then(|b| physics.0.solver().body(b))
                        .map(|b| b.position())
                    else {
                        continue;
                    };
                    super::characters::sub_contact::apply_impact(
                        world,
                        physics.0.solver_mut(),
                        &order,
                        (t, centre),
                        impact,
                        hit.normal,
                        hit.point,
                        &mut hits,
                    );
                }
            });
            let point = [hit.point.x * SIM_TO_DISPLAY, hit.point.y * SIM_TO_DISPLAY];
            // §6.7.7 step 6 once per ApplyImpact call (this sub and each
            // docked one), with the level wall damage of the same amount.
            for _ in &targets {
                pending.push(PendingDamage {
                    position: point,
                    range: impact * IMPACT_RANGE_FACTOR,
                    damage: impact * IMPACT_DAMAGE_FACTOR,
                    level_damage: impact * IMPACT_DAMAGE_FACTOR,
                    sound: Some(CollisionSound {
                        impact,
                        slash: touch > 0.0,
                    }),
                });
            }
            if touch > 0.0 {
                pending.push(PendingDamage {
                    position: point,
                    range: TOUCH_DAMAGE_RANGE,
                    damage: touch,
                    level_damage: 0.0,
                    sound: None,
                });
            }
        }
        // Step 2: static bodies stop here.
        if !dynamic {
            continue;
        }
        // The side bounds push shakes the crew's camera (`camera.md` §11:
        // min(force × 0.0001, 5)).
        {
            let p = &world.resource::<Physics>().0;
            let (velocity, mass) = p
                .solver()
                .body(body)
                .map_or((Vec2::ZERO, 0.0), |b| (b.linear_velocity(), b.mass()));
            let push = crate::level_forces::outside_bounds(&info, position, velocity, mass);
            let force = push.force.length();
            if force > 0.0 {
                shakes.push((sub, (force * BOUNDS_SHAKE_FACTOR).min(BOUNDS_SHAKE_MAX)));
            }
        }
        // Step 9: depth damage.
        if rules.test_mode || rules.session && round_time <= DEPTH_DAMAGE_GRACE {
            continue;
        }
        let Some((crush, size)) = world
            .get_resource::<SubDepths>()
            .and_then(|d| Some((*d.crush.get(sub)?, d.sizes.get(sub).copied()?)))
        else {
            continue;
        };
        if !info.at_cosmetic_damage_depth(position[1], crush) {
            continue;
        }
        let due = {
            let mut d = world.resource_mut::<SubDepths>();
            let Some(timer) = d.timers.get_mut(sub) else {
                continue;
            };
            *timer -= dt;
            *timer <= 0.0
        };
        if !due {
            continue;
        }
        let depth = info.real_world_depth(position[1]);
        let walls: Vec<(EntityId, f32, [f32; 2])> = {
            let frames = world.resource::<super::SubFrames>();
            let origin = frames.world.get(sub).copied().unwrap_or(position);
            let order = world.resource::<EntityOrder>();
            order
                .structures
                .iter()
                .filter_map(|&e| world.get::<WallState>(e))
                .filter(|w| w.sub == sub)
                .map(|w| {
                    let p = w.geometry.position();
                    (w.id, w.crush_depth, [p[0] + origin[0], p[1] + origin[1]])
                })
                .collect()
        };
        let next = world.resource_scope(|_, mut rng: Mut<Unsynced>| {
            let rng = &mut rng.0;
            let next = range_f32(rng, DEPTH_INTERVAL.0, DEPTH_INTERVAL.1);
            let c = ((depth - (crush - DEPTH_RATIO_SPAN)) / DEPTH_RATIO_SPAN).clamp(0.0, 1.0);
            let offset_len = range_f32(rng, 0.0, size[0].min(size[1]));
            let offset = vector(rng, offset_len);
            sounds.push(LevelSound::Pressure {
                position: [position[0] + offset[0], position[1] + offset[1]],
                damage: lerp(0.0, 100.0, c),
                gain: 1.0 + 2.0 * c,
                range: PRESSURE_SOUND_RANGE,
            });
            for &(id, wall_crush, at) in &walls {
                let (chance, damage) = depth_damage(depth, wall_crush);
                if range_f32(rng, 0.0, 1.0) > chance {
                    continue;
                }
                let Some(damage) = damage else {
                    continue;
                };
                let ratio = ((depth - wall_crush) / DEPTH_RATIO_SPAN).clamp(0.0, 1.0);
                shakes.push((sub, lerp(DEPTH_SHAKE.0, DEPTH_SHAKE.1, ratio)));
                pending.push(PendingDamage {
                    position: at,
                    range: DEPTH_DAMAGE_RANGE,
                    damage,
                    level_damage: 0.0,
                    sound: None,
                });
                sounds.push(LevelSound::WallStrain {
                    structure: id,
                    position: at,
                    damage: range_f32(rng, 0.0, WALL_SOUND_DAMAGE),
                    range: WALL_SOUND_RANGE,
                });
            }
            next
        });
        if let Some(t) = world.resource_mut::<SubDepths>().timers.get_mut(sub) {
            *t = next;
        }
    }
    if !hits.is_empty()
        && let Some(mut out) = world.get_resource_mut::<super::characters::sub_contact::CrewHits>()
    {
        out.0.extend(hits);
    }
    for p in pending {
        let totals = ranged_damage(world, &RangedDamage::new(p.position, p.range, p.damage));
        if p.level_damage != 0.0 {
            for position in damage_level_walls(world, p.position, p.range, p.level_damage) {
                sounds.push(LevelSound::LevelWallBroken { position });
            }
        }
        if let Some(s) = p.sound {
            let structure = totals
                .iter()
                .filter(|(_, d)| *d > 0.0)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| *id);
            sounds.push(LevelSound::Collision {
                position: p.position,
                damage: s.impact * COLLISION_SOUND_FACTOR,
                range: collision_sound_range(s.impact),
                slash: s.slash,
                structure,
            });
        }
    }
    if !sounds.is_empty()
        && let Some(mut out) = world.get_resource_mut::<LevelSounds>()
    {
        out.0.extend(sounds);
    }
    if !shakes.is_empty()
        && let Some(mut out) = world.get_resource_mut::<LevelCameraShakes>()
    {
        out.0.extend(shakes);
    }
}

/// Level wall damage of ranged structure damage (§4.4) through the level
/// runtime.
fn damage_level_walls(
    world: &mut World,
    position: [f32; 2],
    range: f32,
    amount: f32,
) -> Vec<[f32; 2]> {
    if world.get_resource::<LevelState>().is_none() {
        return Vec::new();
    }
    world.resource_scope(|world, mut level: Mut<LevelState>| {
        let LevelState {
            bodies, runtime, ..
        } = &mut *level;
        let Some(runtime) = runtime.as_mut() else {
            return Vec::new();
        };
        world.resource_scope(|world, mut physics: Mut<Physics>| {
            let mut rng = world.resource_mut::<Unsynced>();
            runtime.damage_walls_in_range(
                &mut physics.0,
                bodies,
                position,
                range,
                amount,
                &mut rng.0,
            )
        })
    })
}

impl super::Simulation {
    /// Takes the level camera shakes queued since the last call.
    pub fn take_level_camera_shakes(&mut self) -> Vec<(usize, f32)> {
        self.world_mut()
            .get_resource_mut::<LevelCameraShakes>()
            .map(|mut s| std::mem::take(&mut s.0))
            .unwrap_or_default()
    }

    /// Takes the submarine–level sounds queued since the last call.
    pub fn drain_level_sounds(&mut self) -> Vec<LevelSound> {
        self.world_mut()
            .get_resource_mut::<LevelSounds>()
            .map(|mut s| std::mem::take(&mut s.0))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// wall-damage.md §14.7: closing speed 4 m/s → impact 12; 2.9 → none.
    #[test]
    fn level_impact_threshold_and_factor() {
        let n = Vec2::new(0.0, 1.0);
        assert_eq!(level_impact(Vec2::new(0.0, -4.0), n), Some(12.0));
        assert_eq!(level_impact(Vec2::new(0.0, -2.9), n), None);
        assert_eq!(level_impact(Vec2::new(0.0, -3.0), n), Some(9.0));
        // Moving away or along the wall: nothing.
        assert_eq!(level_impact(Vec2::new(5.0, 1.0), n), None);
        // Impact 12: range 600, damage 36 (§14.7).
        assert_eq!(12.0 * IMPACT_RANGE_FACTOR, 600.0);
        assert_eq!(12.0 * IMPACT_DAMAGE_FACTOR, 36.0);
    }

    /// wall-damage.md §14.8: 250 m past crush depth → chance 0.55,
    /// damage 275; not past → chance 0.1, no damage; 500+ m → 1 and 500.
    #[test]
    fn depth_damage_ratio() {
        let (chance, damage) = depth_damage(3250.0, 3000.0);
        assert!((chance - 0.55).abs() < 1e-6);
        assert_eq!(damage, Some(275.0));
        assert_eq!(depth_damage(2900.0, 3000.0), (0.1, None));
        assert_eq!(depth_damage(3000.0, 3000.0), (0.1, None));
        assert_eq!(depth_damage(4000.0, 3000.0), (1.0, Some(500.0)));
    }

    #[test]
    fn collision_sound_range_grows_from_2000_to_10000() {
        assert_eq!(collision_sound_range(3.0), 2000.0);
        assert_eq!(collision_sound_range(4.0), 6000.0);
        assert_eq!(collision_sound_range(12.0), 10_000.0);
    }
}
