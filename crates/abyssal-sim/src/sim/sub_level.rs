// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine update's level and impact part: the depth kill below the
//! level's maximum entity depth, the one record-ordered impact queue
//! (level and limb records), the outside-bounds camera shake and the depth
//! damage to walls below crush depth, with their sounds and ice particles.
//!
//! Rules: `docs/specs/physics.md` §6.8 (§6.8.1 level impact, §6.8.4 depth
//! kill, §6.8.5 depth damage, §6.8.6 one impact queue, §6.8.7 client
//! effects), §6.4.1 (order inside the sub update), §6.7.5–§6.7.8;
//! `docs/specs/wall-damage.md` §4.5; `docs/specs/world-audio.md` §9;
//! `docs/specs/camera.md` §11; `docs/specs/game-loop.md` §5.1 step 4;
//! `docs/specs/character-health.md` §7.1; `docs/specs/random.md` §8.
//!
//! The begin events are recorded inside the physics step by
//! [`LevelContacts`] (a layer around the character listener, which records
//! the limb records) with one shared record counter, and processed in
//! record order at the start of the next tick's physics stage, where the
//! original's submarine update sits (`game-loop.md` §5.1 step 4). The
//! forces of §6.4.1 steps 3–8 run right after, in the physics scene.

use abyssal_core::collections::HashMap;
use std::cell::Cell;

use abyssal_core::random::{range_f32, vector};
use abyssal_physics::{
    BodyHandle, ContactHandle, ContactImpulse, ContactListener, FixtureHandle, JointHandle,
    Manifold, Vec2, World as Solver,
};
use bevy_ecs::prelude::{Entity, Mut, Resource, World};

use super::characters::health::{CauseOfDeath, CauseOfDeathType, with_healths};
use super::characters::sub_contact::{
    CrewHit, LimbHit, SubmarineImpacts, apply_impact, limb_impact,
};
use super::characters::{Ragdoll, disable_characters};
use super::components::{Physics, Unsynced};
use super::level::{LevelInfo, LevelState, MAX_ENTITY_DEPTH, MovingWall, RoundRules};
use super::walls::{RangedDamage, WallState, ranged_damage};
use super::{EntityOrder, STEP};
use crate::EntityId;
use crate::level_bodies::{LEVEL_CELL_TAG, LEVEL_WALL_TAG, TAG_MASK};
use crate::physics::SIM_TO_DISPLAY;

// Matches original behaviour: level impacts below 3 m/s closing speed are
// ignored, then multiplied by 3 (physics.md §6.8.1, wall-damage.md §14.7).
const LEVEL_IMPACT_MIN: f32 = 3.0;
const LEVEL_IMPACT_FACTOR: f32 = 3.0;
// Matches original behaviour: no level impacts in the first 10 s of a
// session's round (physics.md §6.7.8).
const LEVEL_IMPACT_GRACE: f32 = 10.0;
// Matches original behaviour: ApplyImpact's structure damage, range
// impact × 50, damage impact × 3 (physics.md §6.7.7 step 6); calls below
// impact 3 do nothing.
const IMPACT_RANGE_FACTOR: f32 = 50.0;
const IMPACT_DAMAGE_FACTOR: f32 = 3.0;
const APPLY_IMPACT_MIN: f32 = 3.0;
// Matches original behaviour: a destructible level wall touched damages
// the walls in range 500 by its damage on touch (wall-damage.md §4.5).
const TOUCH_DAMAGE_RANGE: f32 = 500.0;
// Matches original behaviour: depth damage (physics.md §6.8.5,
// wall-damage.md §4.5, §14.8): both timers start at 10 s.
const DEPTH_TIMER_START: f32 = 10.0;
const DEPTH_DAMAGE_GRACE: f32 = 60.0;
const DEPTH_INTERVAL: (f32, f32) = (5.0, 10.0);
const DEPTH_RATIO_SPAN: f32 = 500.0;
const DEPTH_CHANCE: (f32, f32) = (0.1, 1.0);
const DEPTH_DAMAGE: (f32, f32) = (50.0, 500.0);
const DEPTH_DAMAGE_RANGE: f32 = 100.0;
// Matches original behaviour: a limb between the sub and a wall slows the
// sub above the first closing speed (m/s) and is hurt above the second
// (physics.md §6.7.6 step 5).
const PINNED_MIN: f32 = 0.001;
const CRUSH_MIN: f32 = 0.1;
// Matches original behaviour: world-audio.md §9 sound values.
const COLLISION_SOUND_FACTOR: f32 = 10.0;
const COLLISION_RANGE: (f32, f32) = (2000.0, 10_000.0);
const PRESSURE_SOUND_RANGE: f32 = 20_000.0;
const PRESSURE_SOUND_DAMAGE: f32 = 100.0;
const WALL_SOUND_RANGE: f32 = 2000.0;
const WALL_SOUND_DAMAGE: f32 = 100.0;
// Matches original behaviour: camera.md §11 depth shake.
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
    /// Record order among every impact the step queued (§6.8.6).
    pub seq: u64,
}

/// Level impacts waiting for the next submarine update.
#[derive(Resource, Debug, Default)]
pub struct LevelImpacts(pub Vec<LevelImpact>);

/// One begin contact between two submarine bodies, as `sub` sees it
/// (§6.7.10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubmarineHit {
    /// Submarine index.
    pub sub: usize,
    /// The submarine it touched.
    pub other: usize,
    /// Own body velocity − the other's at the touch (m/s).
    pub velocity: Vec2,
    /// First world-manifold point (world, sim).
    pub point: Vec2,
    /// Contact normal turned to point toward the other submarine.
    pub normal: Vec2,
    /// Record order among every impact the step queued (§6.8.6).
    pub seq: u64,
}

/// Impacts between submarines waiting for the next submarine update.
#[derive(Resource, Debug, Default)]
pub struct SubmarineHits(pub Vec<SubmarineHit>);

/// The next record number of the impact queue (§6.8.6): limb and level
/// records share it, so they are processed in event order.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct ImpactRecordCounter(pub u64);

/// Per submarine: the crush depth (smallest `CrushDepth` of its walls
/// with a body that are not indestructible; +∞ without such walls,
/// `level-ruins-wrecks.md` §2.2) and the two depth timers of §6.8.5.
#[derive(Resource, Debug, Clone, Default)]
pub struct SubDepths {
    /// Crush depth per submarine (m).
    pub crush: Vec<f32>,
    /// Seconds until the next pressure sound (τs, starts at 10).
    pub sound_timers: Vec<f32>,
    /// Seconds until the next wall pass (τd, starts at 10).
    pub damage_timers: Vec<f32>,
    /// Own border size per submarine (display units): the pressure
    /// sound's random offset reaches min(width, height).
    pub sizes: Vec<[f32; 2]>,
}

/// A sound the submarine–level rules ask the client to play
/// (`world-audio.md` §9). Positions in world display units.
#[derive(Debug, Clone, PartialEq)]
pub enum LevelSound {
    /// Collision after an `ApplyImpact` ranged-damage call
    /// (`StructureBlunt`) or after the touch damage of a damaging level
    /// wall (`StructureSlash`); damage value impact × 10; the tags of the
    /// structure chosen from that call's result (§6.8.7).
    Collision {
        /// Impact point.
        position: [f32; 2],
        /// Damage value for the sound choice.
        damage: f32,
        /// Range (unclamped lerp).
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

/// A level impact that was not dropped, for the client's ice particles
/// (§6.8.7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IceImpact {
    /// Impact point (world display units).
    pub position: [f32; 2],
    /// Contact normal from the level toward the sub (unit, sim).
    pub normal: [f32; 2],
    /// Closing speed w₀ = v · (−n) before the × 3 (m/s).
    pub speed: f32,
}

/// Ice impacts of the ticks since the client last took them.
#[derive(Resource, Debug, Default)]
pub struct LevelIceImpacts(pub Vec<IceImpact>);

/// Inserts the resources (crush depths from the loaded walls, border
/// sizes from the physics scene).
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
    let sizes = (0..subs)
        .map(|i| {
            world
                .get_resource::<Physics>()
                .and_then(|p| p.0.submarine_borders(i))
                .map_or([0.0; 2], |b| [b.w as f32, b.h as f32])
        })
        .collect();
    world.insert_resource(SubDepths {
        crush,
        sound_timers: vec![DEPTH_TIMER_START; subs],
        damage_timers: vec![DEPTH_TIMER_START; subs],
        sizes,
    });
    world.insert_resource(LevelImpacts::default());
    world.insert_resource(SubmarineHits::default());
    world.insert_resource(ImpactRecordCounter::default());
    world.insert_resource(LevelSounds::default());
    world.insert_resource(LevelCameraShakes::default());
    world.insert_resource(LevelIceImpacts::default());
}

/// What a step queued besides the limb records.
#[derive(Debug, Default)]
pub(crate) struct Queued {
    level: Vec<LevelImpact>,
    subs: Vec<SubmarineHit>,
}

/// The contact listener layer that queues the submarine bodies' impacts on
/// the level and on each other (§6.7.5) around another listener.
pub(crate) struct LevelContacts<'a, L: ContactListener + ?Sized> {
    inner: &'a mut L,
    subs: &'a HashMap<BodyHandle, usize>,
    out: &'a mut Queued,
    seq: &'a Cell<u64>,
}

impl<'a, L: ContactListener + ?Sized> LevelContacts<'a, L> {
    /// Wraps `inner`; `subs` maps submarine bodies to their index; `seq`
    /// is the record counter shared with the limb records (§6.8.6).
    pub(crate) fn new(
        inner: &'a mut L,
        subs: &'a HashMap<BodyHandle, usize>,
        out: &'a mut Queued,
        seq: &'a Cell<u64>,
    ) -> Self {
        Self {
            inner,
            subs,
            out,
            seq,
        }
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
        let other_body = fixture.body();
        let other_sub = self.subs.get(&other_body).copied();
        if other_sub.is_none() && fixture.user_data & TAG_MASK != LEVEL_CELL_TAG {
            return;
        }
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
        // point from what was hit toward the sub.
        let normal = if c.body_a() == body {
            -wm.normal
        } else {
            wm.normal
        };
        let seq = self.seq.get();
        self.seq.set(seq + 1);
        if let Some(other) = other_sub {
            self.out.subs.push(SubmarineHit {
                sub,
                other,
                velocity: v(body) - v(other_body),
                point: wm.points[0],
                normal: -normal,
                seq,
            });
            return;
        }
        self.out.level.push(LevelImpact {
            sub,
            velocity: v(body) - v(other_body),
            point: wm.points[0],
            normal,
            cell: (fixture.user_data & !TAG_MASK) as usize,
            wall,
            seq,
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

/// Submarine bodies by handle (for [`LevelContacts`]).
pub(crate) fn submarine_bodies(world: &World) -> HashMap<BodyHandle, usize> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return HashMap::default();
    };
    (0..physics.0.submarine_count())
        .filter_map(|i| physics.0.submarine_body(i).map(|b| (b, i)))
        .collect()
}

/// The first record number of the next step (§6.8.6).
pub(crate) fn next_record(world: &World) -> u64 {
    world
        .get_resource::<ImpactRecordCounter>()
        .map_or(0, |c| c.0)
}

/// Stores the impacts a step recorded and the next record number.
pub(crate) fn queue(world: &mut World, impacts: Queued, next: u64) {
    if let Some(mut c) = world.get_resource_mut::<ImpactRecordCounter>() {
        c.0 = next;
    }
    if !impacts.level.is_empty()
        && let Some(mut q) = world.get_resource_mut::<LevelImpacts>()
    {
        q.0.extend(impacts.level);
    }
    if !impacts.subs.is_empty()
        && let Some(mut q) = world.get_resource_mut::<SubmarineHits>()
    {
        q.0.extend(impacts.subs);
    }
}

/// The level impact value (§6.8.1 step 2): closing speed v · (−n) along
/// the normal `normal` (from the level toward the sub), ignored below 3,
/// then × 3. `None` when ignored.
pub fn level_impact(velocity: Vec2, normal: Vec2) -> Option<f32> {
    let closing = -(velocity.x * normal.x + velocity.y * normal.y);
    (closing >= LEVEL_IMPACT_MIN).then_some(closing * LEVEL_IMPACT_FACTOR)
}

/// The collision sound's range (§6.8.7): lerp(2000, 10 000, (impact − 3)
/// ÷ 2), **unclamped** (impact 12 → 38 000).
pub fn collision_sound_range(impact: f32) -> f32 {
    lerp(
        COLLISION_RANGE.0,
        COLLISION_RANGE.1,
        (impact - LEVEL_IMPACT_MIN) / 2.0,
    )
}

/// The structure whose tags pick a collision sound (§6.8.7): the first
/// entry of a ranged-damage result (wall-list order), replaced only by a
/// later entry with a strictly larger total; 0-damage entries count.
/// `None` for an empty result (then no sound plays).
pub fn sound_structure(totals: &[(EntityId, f32)]) -> Option<EntityId> {
    let (&first, rest) = totals.split_first()?;
    let best = rest
        .iter()
        .fold(first, |best, &e| if e.1 > best.1 { e } else { best });
    Some(best.0)
}

/// The depth damage of one wall (§6.8.5 step 4, wall-damage.md §14.8): the
/// chance threshold lerp(0.1, 1, ratio) and, when the wall is past its
/// crush depth, the damage lerp(50, 500, ratio). `depth` and `crush` in
/// metres.
pub fn depth_damage(depth: f32, crush: f32) -> (f32, Option<f32>) {
    let past = depth - crush;
    let ratio = depth_ratio(depth, crush);
    let chance = lerp(DEPTH_CHANCE.0, DEPTH_CHANCE.1, ratio);
    let damage = (past > 0.0).then(|| lerp(DEPTH_DAMAGE.0, DEPTH_DAMAGE.1, ratio));
    (chance, damage)
}

fn depth_ratio(depth: f32, crush: f32) -> f32 {
    ((depth - crush) / DEPTH_RATIO_SPAN).clamp(0.0, 1.0)
}

/// `MathHelper.Lerp`: unclamped.
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn to_display(p: Vec2) -> [f32; 2] {
    [p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY]
}

/// One queued impact record of a submarine (§6.8.6).
#[derive(Debug, Clone, Copy)]
enum Record {
    Limb(LimbHit),
    Level(LevelImpact),
    Sub(SubmarineHit),
}

impl Record {
    fn sub(&self) -> usize {
        match self {
            Record::Limb(h) => h.sub,
            Record::Level(h) => h.sub,
            Record::Sub(h) => h.sub,
        }
    }

    fn seq(&self) -> u64 {
        match self {
            Record::Limb(h) => h.seq,
            Record::Level(h) => h.seq,
            Record::Sub(h) => h.seq,
        }
    }
}

/// What the submarine updates of one tick hand to health and the client.
#[derive(Default)]
struct Out {
    hits: Vec<CrewHit>,
    sounds: Vec<LevelSound>,
    shakes: Vec<(usize, f32)>,
    ice: Vec<IceImpact>,
}

/// The read-only inputs of one tick's submarine updates.
struct Inputs {
    level: Option<LevelInfo>,
    rules: RoundRules,
    round_time: f32,
    order: Vec<Entity>,
    docked: super::docking::DockedSubs,
}

impl Inputs {
    /// The sub, then each sub in its docked list (list order).
    fn targets(&self, sub: usize) -> Vec<usize> {
        let mut targets = vec![sub];
        for d in self.docked.docked_to(sub) {
            if !targets.contains(&d) {
                targets.push(d);
            }
        }
        targets
    }
}

/// Per submarine, in list order, before the physics step: the depth kill
/// (§6.8.4), the impact queue in record order (§6.8.6), the outside-bounds
/// camera shake (§6.8.2 step 6) and the depth damage (§6.8.5). The forces
/// of §6.4.1 steps 3–8 follow in the physics scene.
pub(crate) fn submarine_level_update(world: &mut World) {
    let mut records: Vec<Record> = world
        .get_resource_mut::<SubmarineImpacts>()
        .map(|mut q| std::mem::take(&mut q.0))
        .unwrap_or_default()
        .into_iter()
        .map(Record::Limb)
        .chain(
            world
                .get_resource_mut::<LevelImpacts>()
                .map(|mut q| std::mem::take(&mut q.0))
                .unwrap_or_default()
                .into_iter()
                .map(Record::Level),
        )
        .chain(
            world
                .get_resource_mut::<SubmarineHits>()
                .map(|mut q| std::mem::take(&mut q.0))
                .unwrap_or_default()
                .into_iter()
                .map(Record::Sub),
        )
        .collect();
    records.sort_by_key(Record::seq);
    let input = Inputs {
        level: world.get_resource::<LevelState>().map(|l| l.info),
        rules: world
            .get_resource::<RoundRules>()
            .copied()
            .unwrap_or_default(),
        round_time: world
            .get_resource::<super::misc_items::RoundTime>()
            .map_or(0.0, |t| t.0),
        order: super::characters::control::order(world),
        docked: world
            .get_resource::<super::docking::DockedSubs>()
            .cloned()
            .unwrap_or_default(),
    };
    let mut out = Out::default();
    let mut kept = Vec::new();
    let subs = world
        .get_resource::<Physics>()
        .map_or(0, |p| p.0.submarine_count());
    for sub in 0..subs {
        let (mine, rest): (Vec<Record>, Vec<Record>) = std::mem::take(&mut records)
            .into_iter()
            .partition(|r| r.sub() == sub);
        records = rest;
        let (body, position, dynamic, enabled) = {
            let p = &world.resource::<Physics>().0;
            let body = p.submarine_body(sub);
            (
                body,
                p.submarine_world_position(sub),
                p.submarine_dynamic(sub),
                body.and_then(|b| p.solver().body(b))
                    .is_some_and(|b| b.is_enabled()),
            )
        };
        let (Some(body), Some(position)) = (body, position) else {
            continue;
        };
        // §6.8.4: the depth kill ends this sub's update for the tick; its
        // records wait for the next one.
        if input.level.is_some()
            && enabled
            && position[1] < MAX_ENTITY_DEPTH
            && !respawn_shuttle(world, sub)
        {
            depth_kill(world, sub, body, &input.order);
            kept.extend(mine);
            continue;
        }
        // Step 1: the whole queue, in record order.
        for r in &mine {
            match r {
                Record::Limb(hit) => limb_record(world, &input, hit, &mut out),
                Record::Level(hit) => level_record(world, &input, hit, &mut out),
                Record::Sub(hit) => submarine_record(world, &input, hit, &mut out),
            }
        }
        // Step 2: static bodies stop here.
        if !dynamic {
            continue;
        }
        let Some(info) = input.level else {
            continue;
        };
        // §6.8.2 step 6: the side current shakes the crew's camera.
        {
            let p = &world.resource::<Physics>().0;
            let velocity = p
                .solver()
                .body(body)
                .map_or(Vec2::ZERO, |b| b.linear_velocity());
            let borders = p.submarine_borders(sub).unwrap_or_default();
            let shake =
                crate::level_forces::outside_bounds(&info, borders, position, velocity).shake();
            if shake > 0.0 {
                out.shakes.push((sub, shake));
            }
        }
        // Step 9: depth damage (also on a body disabled by the depth kill).
        depth_damage_update(world, sub, &info, &input, position, &mut out);
    }
    for r in kept {
        match r {
            Record::Limb(h) => {
                if let Some(mut q) = world.get_resource_mut::<SubmarineImpacts>() {
                    q.0.push(h);
                }
            }
            Record::Level(h) => {
                if let Some(mut q) = world.get_resource_mut::<LevelImpacts>() {
                    q.0.push(h);
                }
            }
            Record::Sub(h) => {
                if let Some(mut q) = world.get_resource_mut::<SubmarineHits>() {
                    q.0.push(h);
                }
            }
        }
    }
    flush(world, out);
}

fn flush(world: &mut World, out: Out) {
    if !out.hits.is_empty()
        && let Some(mut r) = world.get_resource_mut::<super::characters::sub_contact::CrewHits>()
    {
        r.0.extend(out.hits);
    }
    if !out.sounds.is_empty()
        && let Some(mut r) = world.get_resource_mut::<LevelSounds>()
    {
        r.0.extend(out.sounds);
    }
    if !out.shakes.is_empty()
        && let Some(mut r) = world.get_resource_mut::<LevelCameraShakes>()
    {
        r.0.extend(out.shakes);
    }
    if !out.ice.is_empty()
        && let Some(mut r) = world.get_resource_mut::<LevelIceImpacts>()
    {
        r.0.extend(out.ice);
    }
}

/// The respawn shuttle exception of §6.8.4 (multiplayer only).
fn respawn_shuttle(world: &World, sub: usize) -> bool {
    world
        .get_resource::<super::info::SubAccess>()
        .and_then(|a| a.0.get(sub))
        .is_some_and(|s| s.respawn_shuttle)
}

/// §6.8.4 effect: reset the body's dynamics, disable it, then kill
/// (Pressure) and disable every character whose submarine is this sub.
fn depth_kill(world: &mut World, sub: usize, body: BodyHandle, order: &[Entity]) {
    {
        let mut physics = world.resource_mut::<Physics>();
        let solver = physics.0.solver_mut();
        // ResetDynamics: velocities, accumulated force and torque to 0
        // (x + (−x) is exactly 0).
        let (force, torque) = solver
            .body(body)
            .map_or((Vec2::ZERO, 0.0), |b| (b.force(), b.torque()));
        let results = [
            solver.set_linear_velocity(body, Vec2::ZERO),
            solver.set_angular_velocity(body, 0.0),
            solver.apply_force_at_origin(body, -force),
            solver.apply_torque(body, -torque),
        ];
        for r in results {
            if let Err(e) = r {
                tracing::warn!("submarine {sub} reset: {e}");
            }
        }
        physics.0.set_body_enabled(body, false);
    }
    tracing::info!("submarine {sub} fell below the level's maximum entity depth");
    let crew: Vec<Entity> = order
        .iter()
        .copied()
        .filter(|&e| {
            world
                .get::<Ragdoll>(e)
                .is_some_and(|rd| rd.sub == Some(sub))
        })
        .collect();
    with_healths(world, &crew, |hc, ch, _, _, _| {
        if !ch.removed {
            hc.health.kill(
                hc.reg,
                CauseOfDeath {
                    kind: CauseOfDeathType::Pressure,
                    affliction: None,
                    killer: None,
                },
                hc.out,
            );
        }
    });
    disable_characters(world, &crew);
}

/// §6.7.6 steps 1–2 for a limb record, then `ApplyImpact` (no structure
/// damage) on the sub and each docked sub.
fn limb_record(world: &mut World, input: &Inputs, hit: &LimbHit, out: &mut Out) {
    let found = world.resource_scope(|world, physics: Mut<Physics>| {
        let body = physics.0.submarine_body(hit.sub)?;
        limb_impact(world, physics.0.solver(), body, hit)
    });
    if let Some((impact, dir)) = found {
        for t in input.targets(hit.sub) {
            apply_impact_call(world, input, t, impact, dir, hit.point, false, out);
        }
    }
    pinned_limb(world, input, hit, out);
}

/// Level contacts of a body with their normals turned away from the cells
/// (§6.7.6 step 4, §6.7.10 step 4).
fn away_from_level(world: &World, body: BodyHandle) -> Vec<Vec2> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let Some(at) = physics.0.solver().body(body).map(|b| b.position()) else {
        return Vec::new();
    };
    let at = to_display(at);
    let runtime = world
        .get_resource::<LevelState>()
        .and_then(|l| l.runtime.as_ref());
    physics
        .0
        .level_contacts(body)
        .into_iter()
        .map(|c| {
            let toward_body = match runtime.and_then(|r| r.cell_centre(c.cell)) {
                Some(centre) => {
                    c.normal.x * (at[0] - centre[0]) + c.normal.y * (at[1] - centre[1]) >= 0.0
                }
                None => c.from_level,
            };
            if toward_body { c.normal } else { -c.normal }
        })
        .collect()
}

/// §6.7.6 steps 3–5: a limb between the submarine and the level slows the
/// submarine down and is crushed.
fn pinned_limb(world: &mut World, input: &Inputs, hit: &LimbHit, out: &mut Out) {
    let Some((limb_body, character_mass)) = world.get::<Ragdoll>(hit.character).and_then(|rd| {
        let l = rd.limbs.iter().find(|l| l.id == hit.limb)?;
        Some((l.body, rd.mass))
    }) else {
        return;
    };
    let normals = away_from_level(world, limb_body);
    if normals.is_empty() {
        return;
    }
    let count = normals.len() as f32;
    let mut sum = Vec2::ZERO;
    for n in normals {
        sum += n;
        let impact = -dot(hit.velocity, n) / 2.0 / count;
        apply_impact_call(world, input, hit.sub, impact, n, hit.point, false, out);
    }
    let average = (1.0 / count) * sum;
    let Some((body, velocity, mass)) = body_state(world, hit.sub) else {
        return;
    };
    let into_wall = -dot(velocity, average);
    if into_wall <= PINNED_MIN {
        return;
    }
    let slower = velocity - (into_wall / velocity.length()) * velocity;
    if !slower.is_valid() {
        return;
    }
    set_velocity(world, body, slower);
    if into_wall <= CRUSH_MIN || character_mass <= 0.0 {
        return;
    }
    crush(
        world,
        hit.character,
        hit.limb,
        into_wall * mass / character_mass,
        to_display(hit.point),
    );
}

/// The damage of a limb crushed between a submarine and the level; the limbs
/// of whoever dies of it come off there.
fn crush(world: &mut World, character: Entity, limb: usize, amount: f32, at: [f32; 2]) {
    use super::characters::health::{AttackAffliction, Blow, LimbHit as At, deal_with};
    let blunt = {
        let mut blunt = None;
        with_healths(world, &[character], |hc, _, _, _, _| {
            blunt = hc.health.known.blunttrauma;
        });
        blunt
    };
    let Some(blunt) = blunt else {
        return;
    };
    let templates = [AttackAffliction::new(blunt, amount)];
    let blow = Blow {
        limb,
        templates: &templates,
        multiplier: 1.0,
        attacker: None,
        recalc: true,
        hit: At {
            point: Some(at),
            ..At::default()
        },
    };
    let mut heard = None;
    let mut dead = false;
    deal_with(world, character, &blow, 0.0, |hc, r, _| {
        heard = hc.health.heard(hc.reg, r);
        dead = hc.health.dead;
    });
    if let Some(sound) = heard {
        super::weapons::event(
            world,
            super::weapons::WeaponEvent::LimbSound {
                position: at,
                sound,
            },
        );
    }
    if !dead {
        return;
    }
    let joints: Vec<usize> = world
        .get::<Ragdoll>(character)
        .map(|rd| {
            let touches = |j: &super::characters::ragdoll::LimbJoint| {
                !j.severed && (j.limb_a == limb || j.limb_b == limb)
            };
            (0..rd.joints.len())
                .filter(|&i| rd.joints[i].as_ref().is_some_and(touches))
                .collect()
        })
        .unwrap_or_default();
    for j in joints {
        super::characters::sever::break_joint(world, character, j);
    }
}

/// The body of a submarine with its velocity and mass.
fn body_state(world: &World, sub: usize) -> Option<(BodyHandle, Vec2, f32)> {
    let p = &world.get_resource::<Physics>()?.0;
    let body = p.submarine_body(sub)?;
    let b = p.solver().body(body)?;
    Some((body, b.linear_velocity(), b.mass()))
}

fn set_velocity(world: &mut World, body: BodyHandle, velocity: Vec2) {
    if let Some(mut p) = world.get_resource_mut::<Physics>()
        && let Err(e) = p.0.solver_mut().set_linear_velocity(body, velocity)
    {
        tracing::warn!("submarine velocity rejected: {e}");
    }
}

/// §6.7.10 for a record of another submarine.
fn submarine_record(world: &mut World, input: &Inputs, hit: &SubmarineHit, out: &mut Out) {
    // Step 1: out of the level above its top.
    let above = |world: &World| {
        let top = input.level.as_ref().map(|l| l.height)?;
        let y = world
            .get_resource::<Physics>()?
            .0
            .submarine_world_position(hit.sub)?[1];
        Some(y > top)
    };
    if above(world) == Some(true) {
        return;
    }
    // Step 2: what is docked counts.
    let total = |sub: usize| -> f32 {
        input
            .targets(sub)
            .into_iter()
            .filter_map(|s| Some(body_state(world, s)?.2))
            .sum()
    };
    let (own, others) = (total(hit.sub), total(hit.other));
    if own + others <= 0.0 {
        return;
    }
    let ratio = others / (own + others);
    let n = hit.normal;
    // Step 3.
    let impact = dot(hit.velocity, n) / 2.0 * ratio;
    for t in input.targets(hit.sub) {
        apply_impact_call(world, input, t, impact, n, hit.point, true, out);
    }
    // Step 4: crushed between the other submarine and the level.
    let Some((body, _, _)) = body_state(world, hit.sub) else {
        return;
    };
    let walls = away_from_level(world, body);
    if walls.is_empty() {
        return;
    }
    let count = walls.len() as f32;
    let mut sum = Vec2::ZERO;
    for c in walls {
        sum += c;
        let impact = dot(hit.velocity, c) / 2.0 * ratio / count;
        apply_impact_call(world, input, hit.sub, impact, c, hit.point, true, out);
    }
    // Step 5: the other one is stopped by it.
    let average = (1.0 / count) * sum;
    let Some((other, velocity, _)) = body_state(world, hit.other) else {
        return;
    };
    let pressing = -dot(velocity, average);
    if pressing <= 0.0 {
        return;
    }
    let mut velocity = velocity;
    if velocity.length_squared() > 0.0001 {
        velocity -= (pressing / velocity.length()) * velocity;
        set_velocity(world, other, velocity);
    }
    let impact = dot(velocity, n);
    for t in input.targets(hit.other) {
        apply_impact_call(world, input, t, impact, n, hit.point, true, out);
    }
}

fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// §6.8.1 steps 1–7 for a level record.
fn level_record(world: &mut World, input: &Inputs, hit: &LevelImpact, out: &mut Out) {
    // Step 1: the first 10 s of a session's round.
    if input.rules.session && input.round_time < LEVEL_IMPACT_GRACE {
        return;
    }
    // Step 2.
    let Some(impact) = level_impact(hit.velocity, hit.normal) else {
        return;
    };
    let closing = -(hit.velocity.x * hit.normal.x + hit.velocity.y * hit.normal.y);
    // Steps 3–5: dir = −n, from the sub into the level.
    let dir = -hit.normal;
    for t in input.targets(hit.sub) {
        apply_impact_call(world, input, t, impact, dir, hit.point, true, out);
    }
    // Step 6: a destructible wall's damage on touch, once per impact.
    let touch = hit.wall.map_or(0.0, |w| {
        world
            .get_resource::<LevelState>()
            .and_then(|l| l.runtime.as_ref())
            .map_or(0.0, |r| r.damage_on_touch(w))
    });
    let point = to_display(hit.point);
    if touch > 0.0 && impact > 0.0 {
        let totals = ranged_damage(world, &RangedDamage::new(point, TOUCH_DAMAGE_RANGE, touch));
        if let Some(s) = collision_sound(point, impact, &totals, true) {
            out.sounds.push(s);
        }
    }
    // Step 7: the client's ice particles.
    out.ice.push(IceImpact {
        position: point,
        normal: [hit.normal.x, hit.normal.y],
        speed: closing,
    });
}

/// One `ApplyImpact` call (§6.7.7) on submarine `sub`: the crew (steps
/// 1–4), its items (step 5), then its own ranged structure damage at the point (step 6,
/// applied at once) and its collision sound (§6.8.7).
#[allow(clippy::too_many_arguments)]
fn apply_impact_call(
    world: &mut World,
    input: &Inputs,
    sub: usize,
    impact: f32,
    dir: Vec2,
    point: Vec2,
    structure_damage: bool,
    out: &mut Out,
) {
    if impact < APPLY_IMPACT_MIN {
        return;
    }
    let applied = world.resource_scope(|world, mut physics: Mut<Physics>| {
        let centre = physics
            .0
            .submarine_body(sub)
            .and_then(|b| physics.0.solver().body(b))
            .map(|b| b.position())?;
        apply_impact(
            world,
            physics.0.solver_mut(),
            &input.order,
            (sub, centre),
            impact,
            dir,
            point,
            &mut out.hits,
        )
    });
    let Some(impulse) = applied else {
        return;
    };
    // Step 5: what lies about and what hangs on the walls.
    super::item_impacts::submarine_impact(world, sub, impact, impulse);
    let at = to_display(point);
    let range = impact * IMPACT_RANGE_FACTOR;
    let damage = if structure_damage {
        impact * IMPACT_DAMAGE_FACTOR
    } else {
        0.0
    };
    let totals = ranged_damage(world, &RangedDamage::new(at, range, damage));
    if damage != 0.0 && input.level.is_some() {
        for position in damage_level_walls(world, at, range, damage) {
            out.sounds.push(LevelSound::LevelWallBroken { position });
        }
    }
    if let Some(s) = collision_sound(at, impact, &totals, false) {
        out.sounds.push(s);
    }
}

/// The collision sound of one ranged-damage result (§6.8.7): nothing
/// below impact 3 or for an empty result.
fn collision_sound(
    position: [f32; 2],
    impact: f32,
    totals: &[(EntityId, f32)],
    slash: bool,
) -> Option<LevelSound> {
    if impact < APPLY_IMPACT_MIN {
        return None;
    }
    let structure = sound_structure(totals)?;
    Some(LevelSound::Collision {
        position,
        damage: impact * COLLISION_SOUND_FACTOR,
        range: collision_sound_range(impact),
        slash,
        structure: Some(structure),
    })
}

/// §6.8.5: the pressure sound timer and the wall pass of one sub.
fn depth_damage_update(
    world: &mut World,
    sub: usize,
    info: &LevelInfo,
    input: &Inputs,
    position: [f32; 2],
    out: &mut Out,
) {
    // Step 1.
    if input.rules.test_mode {
        return;
    }
    let Some((crush, size)) = world
        .get_resource::<SubDepths>()
        .and_then(|d| Some((*d.crush.get(sub)?, d.sizes.get(sub).copied()?)))
    else {
        return;
    };
    // Step 2: both timers frozen above the cosmetic depth.
    if !info.at_cosmetic_damage_depth(position[1], crush) {
        return;
    }
    let depth = info.real_world_depth(position[1]);
    let dt = STEP as f32;
    // Step 3: the pressure sound.
    if tick_timer(world, sub, dt, |d| &mut d.sound_timers) {
        let c = ((depth - (crush - DEPTH_RATIO_SPAN)) / DEPTH_RATIO_SPAN).clamp(0.0, 1.0);
        let mut rng = world.resource_mut::<Unsynced>();
        let len = range_f32(&mut rng.0, 0.0, size[0].min(size[1]));
        let offset = vector(&mut rng.0, len);
        out.sounds.push(LevelSound::Pressure {
            position: [position[0] + offset[0], position[1] + offset[1]],
            damage: lerp(0.0, PRESSURE_SOUND_DAMAGE, c),
            gain: 1.0 + 2.0 * c,
            range: PRESSURE_SOUND_RANGE,
        });
        let next = range_f32(&mut rng.0, DEPTH_INTERVAL.0, DEPTH_INTERVAL.1);
        set_timer(world, sub, next, |d| &mut d.sound_timers);
    }
    // Step 4: the wall pass, gated by the session's first 60 s (the timer
    // keeps falling while gated).
    if !tick_timer(world, sub, dt, |d| &mut d.damage_timers)
        || input.rules.session && input.round_time <= DEPTH_DAMAGE_GRACE
    {
        return;
    }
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
    for (id, wall_crush, at) in walls {
        let (chance, damage) = depth_damage(depth, wall_crush);
        let u = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 1.0);
        if u > chance {
            continue;
        }
        if let Some(damage) = damage {
            ranged_damage(world, &RangedDamage::new(at, DEPTH_DAMAGE_RANGE, damage));
            let d = range_f32(
                &mut world.resource_mut::<Unsynced>().0,
                0.0,
                WALL_SOUND_DAMAGE,
            );
            out.sounds.push(LevelSound::WallStrain {
                structure: id,
                position: at,
                damage: d,
                range: WALL_SOUND_RANGE,
            });
        }
        let ratio = depth_ratio(depth, wall_crush);
        out.shakes
            .push((sub, lerp(DEPTH_SHAKE.0, DEPTH_SHAKE.1, ratio)));
    }
    let next = range_f32(
        &mut world.resource_mut::<Unsynced>().0,
        DEPTH_INTERVAL.0,
        DEPTH_INTERVAL.1,
    );
    set_timer(world, sub, next, |d| &mut d.damage_timers);
}

/// Lowers one of the sub's depth timers by `dt`; true when it is ≤ 0.
fn tick_timer(
    world: &mut World,
    sub: usize,
    dt: f32,
    timers: impl FnOnce(&mut SubDepths) -> &mut Vec<f32>,
) -> bool {
    let Some(mut d) = world.get_resource_mut::<SubDepths>() else {
        return false;
    };
    let Some(t) = timers(&mut d).get_mut(sub) else {
        return false;
    };
    *t -= dt;
    *t <= 0.0
}

fn set_timer(
    world: &mut World,
    sub: usize,
    value: f32,
    timers: impl FnOnce(&mut SubDepths) -> &mut Vec<f32>,
) {
    if let Some(mut d) = world.get_resource_mut::<SubDepths>()
        && let Some(t) = timers(&mut d).get_mut(sub)
    {
        *t = value;
    }
}

/// Level wall damage of weapons and explosions
/// (`attacks-and-explosions.md` §6.4, §9.5): every destructible level wall
/// within `range` takes the full `amount`; a broken one is heard.
pub(crate) fn blast_level_walls(world: &mut World, position: [f32; 2], range: f32, amount: f32) {
    let broken = damage_level_walls(world, position, range, amount);
    walls_broke(world, broken);
}

/// One wall takes `amount` at a point (a shot, a tool).
pub(crate) fn hit_level_wall(world: &mut World, wall: usize, position: [f32; 2], amount: f32) {
    let decides = !crate::sim::net::must_wait(world);
    let broken = with_runtime(world, |runtime, scene, bodies, rng| {
        runtime.set_decides(decides);
        runtime.damage_wall(scene, bodies, wall, position, amount, rng)
    });
    walls_broke(world, broken.flatten().into_iter().collect());
}

fn walls_broke(world: &mut World, broken: Vec<[f32; 2]>) {
    if broken.is_empty() {
        return;
    }
    world
        .get_resource_or_insert_with(LevelSounds::default)
        .0
        .extend(
            broken
                .into_iter()
                .map(|position| LevelSound::LevelWallBroken { position }),
        );
}

/// Level wall damage of ranged structure damage (§4.4) through the level
/// runtime.
fn damage_level_walls(
    world: &mut World,
    position: [f32; 2],
    range: f32,
    amount: f32,
) -> Vec<[f32; 2]> {
    let decides = !crate::sim::net::must_wait(world);
    with_runtime(world, |runtime, scene, bodies, rng| {
        runtime.set_decides(decides);
        runtime.damage_walls_in_range(scene, bodies, position, range, amount, rng)
    })
    .unwrap_or_default()
}

impl crate::sim::Simulation {
    /// The server says how damaged an extra wall of the level is.
    pub fn net_damage_level_wall(&mut self, wall: usize, damage: u8) {
        let world = self.world_mut();
        let broken = with_runtime(world, |runtime, scene, bodies, rng| {
            runtime.tell_wall_damage(scene, bodies, wall, damage, rng)
        });
        walls_broke(world, broken.flatten().into_iter().collect());
    }

    /// Where the level's walls that can move are.
    #[must_use]
    pub fn net_moving_walls(&self) -> Vec<MovingWall> {
        let level = self.world().get_resource::<LevelState>();
        let Some((level, runtime)) = level.and_then(|l| Some((l, l.runtime.as_ref()?))) else {
            return Vec::new();
        };
        runtime.moving_walls(self.physics(), &level.bodies)
    }

    /// The server says where they are.
    pub fn net_place_moving_walls(&mut self, told: &[MovingWall]) {
        with_runtime(self.world_mut(), |runtime, scene, bodies, _| {
            runtime.tell_moving_walls(scene, bodies, told);
        });
    }
}

/// Works on the level's walls; `None` without them.
fn with_runtime<R>(
    world: &mut World,
    f: impl FnOnce(
        &mut dyn crate::sim::level::LevelRuntime,
        &mut crate::PhysicsScene,
        &[Option<BodyHandle>],
        &mut abyssal_core::random::MtRandom,
    ) -> R,
) -> Option<R> {
    world.get_resource::<LevelState>()?;
    world.resource_scope(|world, mut level: Mut<LevelState>| {
        let LevelState {
            bodies, runtime, ..
        } = &mut *level;
        let runtime = runtime.as_mut()?;
        world.resource_scope(|world, mut physics: Mut<Physics>| {
            let mut rng = world.resource_mut::<Unsynced>();
            Some(f(runtime.as_mut(), &mut physics.0, bodies, &mut rng.0))
        })
    })
}

/// Tells the physics whose each submarine is (`physics.md` §6.4: a rising
/// submarine lifts a helpless enemy off itself).
pub(crate) fn note_sub_sides(world: &mut World) {
    use super::ai::conduct::sub_team;
    use super::characters::{Character, Ragdoll};
    let count = {
        let physics = &world.resource::<Physics>().0;
        if physics.dynamic_submarines() < 2 {
            return;
        }
        physics.submarine_count()
    };
    let mut able = vec![Vec::new(); count];
    for &e in &world.resource::<EntityOrder>().characters {
        if let (Some(ch), Some(rd)) = (world.get::<Character>(e), world.get::<Ragdoll>(e))
            && ch.alive
            && !ch.incapacitated
            && let Some(list) = rd.sub.and_then(|s| able.get_mut(s))
        {
            list.push(super::info::team_of(world, e));
        }
    }
    let sides = able
        .iter()
        .enumerate()
        .map(|(i, able)| {
            let team = sub_team(world, i);
            crate::physics::SubSide {
                team,
                helpless: !able.contains(&team),
            }
        })
        .collect();
    world.resource_mut::<Physics>().0.set_sub_sides(sides);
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

    /// Takes the level impacts for ice particles queued since the last
    /// call (§6.8.7).
    pub fn take_level_ice_impacts(&mut self) -> Vec<IceImpact> {
        self.world_mut()
            .get_resource_mut::<LevelIceImpacts>()
            .map(|mut s| std::mem::take(&mut s.0))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §6.8.1 example: v (3, −4) into a floor (n = (0, 1)): closing 4 →
    /// impact 12, range 600, damage 36; 2.9 → none.
    #[test]
    fn level_impact_threshold_and_factor() {
        let n = Vec2::new(0.0, 1.0);
        assert_eq!(level_impact(Vec2::new(3.0, -4.0), n), Some(12.0));
        assert_eq!(level_impact(Vec2::new(0.0, -2.9), n), None);
        assert_eq!(level_impact(Vec2::new(0.0, -3.0), n), Some(9.0));
        // Moving away or along the wall: nothing.
        assert_eq!(level_impact(Vec2::new(5.0, 1.0), n), None);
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
        // §6.8.5: a wall 350 m above its crush depth passes at u ≤ 0.1
        // and shakes 10.
        assert_eq!(depth_damage(3250.0, 3600.0), (0.1, None));
        assert_eq!(
            lerp(DEPTH_SHAKE.0, DEPTH_SHAKE.1, depth_ratio(3250.0, 3600.0)),
            10.0
        );
    }

    /// §6.8.7: lerp(2000, 10 000, (impact − 3) / 2) unclamped.
    #[test]
    fn collision_sound_range_is_unclamped() {
        assert_eq!(collision_sound_range(3.0), 2000.0);
        assert_eq!(collision_sound_range(4.0), 6000.0);
        assert_eq!(collision_sound_range(5.0), 10_000.0);
        assert_eq!(collision_sound_range(9.0), 26_000.0);
        assert_eq!(collision_sound_range(12.0), 38_000.0);
    }

    /// §6.8.7: first entry, replaced only by a strictly larger total;
    /// 0-damage entries count; empty → no sound.
    #[test]
    fn sound_structure_choice() {
        let (a, b, c) = (EntityId(1), EntityId(2), EntityId(3));
        assert_eq!(sound_structure(&[]), None);
        assert_eq!(sound_structure(&[(a, 0.0), (b, 0.0)]), Some(a));
        assert_eq!(sound_structure(&[(a, 5.0), (b, 5.0), (c, 4.0)]), Some(a));
        assert_eq!(sound_structure(&[(a, 5.0), (b, 6.0), (c, 6.0)]), Some(b));
        assert!(collision_sound([0.0; 2], 12.0, &[], false).is_none());
        assert!(collision_sound([0.0; 2], 2.9, &[(a, 1.0)], false).is_none());
        let s = collision_sound([1.0, 2.0], 12.0, &[(a, 0.0)], false);
        assert_eq!(
            s,
            Some(LevelSound::Collision {
                position: [1.0, 2.0],
                damage: 120.0,
                range: 38_000.0,
                slash: false,
                structure: Some(a),
            })
        );
    }
}
