// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora: the plant that infects a ballast pump and grows through
//! the submarine on a 32-px grid, claims junction boxes, batteries, pumps
//! and doors, drains power, defends itself and dies with its root.
//!
//! Rules: `docs/specs/ballast-flora.md` (§2 state, §5 the per-tick update
//! inside the root hull's update, `game-loop.md` §3.1 step 1; the other
//! sections in the submodules). Every random draw uses the unsynced stream
//! in the order of §21.
//!
//! Storage: the floras live in the [`Floras`] resource in creation order
//! (the global list). Branches live in an arena per flora so that removed
//! branches stay addressable (stale connections, snapshot iteration,
//! parents that were removed); the branch list holds arena indices.
//! The client-side parts of §5 steps 2–3 (visual growth, pulse, health
//! colour, shake, damage particles, HUD bar) run here too, as in single
//! player; particles and sounds leave as [`FloraEvent`]s.

mod damage;
mod growth;
mod infect;
pub(crate) use infect::attempt as attempt_infection;
pub mod net;
mod save;
mod state;
mod targets;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::ballast_flora::{
    BallastFloraPrefab, BallastFloraPrefabs, FloraProperties,
};
use abyssal_core::random::MtRandom;
use abyssal_physics::BodyHandle;
use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

pub use damage::AttackType;
pub(crate) use damage::{explosion, tool_hit};
pub use growth::decode_body;
pub use infect::InfectError;
pub(crate) use targets::{claimed_by_flora, hull_has_flora, hull_needs_report};

use super::water::{HullState, SubFrames};
use super::{EntityIndex, GameId, TickSet, Unsynced};
use crate::EntityId;

/// One tick in seconds.
const DT: f32 = super::clock::STEP as f32;

// Matches original behaviour: sides as bit flags (§0, `growables.md` §7.5).
/// Top side.
pub const TOP: u8 = 1;
/// Left side.
pub const LEFT: u8 = 2;
/// Bottom side.
pub const BOTTOM: u8 = 4;
/// Right side.
pub const RIGHT: u8 = 8;
/// Every side, in the order free sides are listed (§6.2 step 3).
pub const SIDES: [u8; 4] = [TOP, LEFT, BOTTOM, RIGHT];
/// Grid spacing of normal branches (px).
pub const GRID: f32 = 32.0;
/// Tile type `CrossJunction` (new branches).
pub const CROSS_JUNCTION: u8 = 15;
/// Tile type `Stem`.
pub const STEM: u8 = 0;

/// Body user data of a branch body: `FLORA_TAG | hull id << 24 | arena
/// index` (the level tags use the same high byte, `level_bodies`).
pub const FLORA_TAG: u64 = 5 << 40;
/// Mask of the tag bits.
pub const TAG_MASK: u64 = crate::level_bodies::TAG_MASK;

/// The side opposite to `s`.
pub fn opposite(s: u8) -> u8 {
    match s {
        TOP => BOTTOM,
        BOTTOM => TOP,
        LEFT => RIGHT,
        RIGHT => LEFT,
        _ => 0,
    }
}

/// Offset of the neighbouring cell on side `s` (Y up).
pub fn side_offset(s: u8) -> [f32; 2] {
    match s {
        TOP => [0.0, GRID],
        BOTTOM => [0.0, -GRID],
        LEFT => [-GRID, 0.0],
        RIGHT => [GRID, 0.0],
        _ => [0.0, 0.0],
    }
}

/// A flower or leaf configuration (`growables.md` §7.6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Foliage {
    /// Variant (−1 = none).
    pub variant: i32,
    /// Rotation in degrees.
    pub rotation: f32,
    /// Scale.
    pub scale: f32,
}

impl Default for Foliage {
    fn default() -> Self {
        Self {
            variant: -1,
            rotation: 0.0,
            scale: 1.0,
        }
    }
}

/// An integer rectangle (Y up, `y` = top edge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl IRect {
    /// The 32 × 32 cell around a branch position (§0): built from the
    /// position truncated toward zero.
    pub fn cell(p: [f32; 2]) -> Self {
        let (x, y) = (p[0] as i32, p[1] as i32);
        Self {
            x: x - 16,
            y: y + 16,
            w: 32,
            h: 32,
        }
    }

    /// `other` lies entirely inside (edges included).
    pub fn contains(&self, other: &IRect) -> bool {
        other.x >= self.x
            && other.x + other.w <= self.x + self.w
            && other.y <= self.y
            && other.y - other.h >= self.y - self.h
    }

    /// Strict overlap (touching edges do not count).
    pub fn intersects(&self, other: &IRect) -> bool {
        other.x < self.x + self.w
            && self.x < other.x + other.w
            && other.y > self.y - self.h
            && self.y > other.y - other.h
    }

    /// Moved by an integer offset.
    pub fn moved(&self, d: [i32; 2]) -> Self {
        Self {
            x: self.x + d[0],
            y: self.y + d[1],
            ..*self
        }
    }
}

/// One branch (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// Id (§7.7).
    pub id: i32,
    /// Position relative to the flora's origin (px, Y up).
    pub position: [f32; 2],
    /// The 32 × 32 cell.
    pub rect: IRect,
    /// Tile type value.
    pub tile: u8,
    /// Connected sides.
    pub connected: u8,
    /// Blocked sides.
    pub blocked: u8,
    /// Side → neighbour (arena index); the first entry per side wins.
    pub connections: Vec<(u8, usize)>,
    /// Flower configuration.
    pub flower: Foliage,
    /// Leaf configuration.
    pub leaf: Foliage,
    /// Maximum health.
    pub max_health: f32,
    health: f32,
    /// Failed growth attempts (not saved).
    pub failed: i32,
    /// Parent branch (arena index).
    pub parent: Option<usize>,
    /// Distance from the root in branches.
    pub depth: i32,
    /// The root.
    pub is_root: bool,
    /// A root growth.
    pub is_root_growth: bool,
    /// Removed from the list.
    pub removed: bool,
    /// Disconnected from the root.
    pub disconnected: bool,
    /// Current hull.
    pub hull: Option<Entity>,
    /// The claimed item.
    pub claimed: Option<Entity>,
    /// Claimed item id while loading (§18.3).
    pending_claim: Option<EntityId>,
    /// Seconds left at zero health before removal (§10.5).
    pub remove_timer: f32,
    /// A toxin item is queued for it (§12).
    pub spawning: bool,
    /// Its toxin item.
    pub attack_item: Option<Entity>,
    /// Visual growth step 0…2 (§16.4).
    pub growth_step: f32,
    /// Vine step (scale factor of the branch sprite).
    pub vine_step: f32,
    /// Flower step (scale factor of flowers and leaves).
    pub flower_step: f32,
    /// Growth offset of the branch sprite (world axes, Y up).
    pub growth_offset: [f32; 2],
    /// Flower pulse scale (§16.5).
    pub pulse: f32,
    inflating: bool,
    pulse_delay: f32,
    /// Damage accumulated for particles and the HUD (§10.1, §17.1).
    pub accumulated: f32,
    /// Shake timer (§16.6).
    pub shake_timer: f32,
    /// Current shake offset (world axes, Y up).
    pub shake: [f32; 2],
    /// Health colour (§16.3), RGBA 0–1.
    pub health_color: [f32; 4],
    /// Its physics body.
    pub body: Option<BodyHandle>,
}

impl Branch {
    /// A new branch: the pulse delay is drawn first (§2.2).
    fn new(rng: &mut MtRandom, position: [f32; 2], tile: u8) -> Self {
        let pulse_delay = abyssal_core::random::range_f32(rng, 0.0, 3.0);
        Self {
            id: 0,
            position,
            rect: IRect::cell(position),
            tile,
            connected: 0,
            blocked: 0,
            connections: Vec::new(),
            flower: Foliage::default(),
            leaf: Foliage::default(),
            max_health: 100.0,
            health: 100.0,
            failed: 0,
            parent: None,
            depth: 0,
            is_root: false,
            is_root_growth: false,
            removed: false,
            disconnected: false,
            hull: None,
            claimed: None,
            pending_claim: None,
            // Matches original behaviour: dead branches go after 60 s.
            remove_timer: 60.0,
            spawning: false,
            attack_item: None,
            growth_step: 0.0,
            vine_step: 0.0,
            flower_step: 0.0,
            growth_offset: [0.0; 2],
            pulse: 1.0,
            inflating: false,
            pulse_delay,
            accumulated: 0.0,
            shake_timer: 0.0,
            shake: [0.0; 2],
            health_color: [0.0; 4],
            body: None,
        }
    }

    /// Health.
    pub fn health(&self) -> f32 {
        self.health
    }

    /// Health setter: clamped to [0, max health] with the max of this
    /// moment (§2.2).
    pub fn set_health(&mut self, v: f32) {
        self.health = v.clamp(0.0, self.max_health.max(0.0));
    }

    /// Occupied sides (connected or blocked).
    pub fn occupied(&self) -> u8 {
        self.connected | self.blocked
    }

    /// Fewer than four sides occupied.
    pub fn can_grow_more(&self) -> bool {
        self.occupied().count_ones() < 4
    }

    /// The neighbour recorded on a side.
    fn connection(&self, side: u8) -> Option<usize> {
        self.connections
            .iter()
            .find(|(s, _)| *s == side)
            .map(|(_, n)| *n)
    }
}

/// A queued toxin spawn (§12 step 1.2).
#[derive(Debug, Clone, PartialEq)]
struct ToxinSpawn {
    hull: Entity,
    branch: usize,
    prefab: usize,
    position: [f32; 2],
    sub: usize,
}

/// One infestation (§2.1).
#[derive(Debug)]
pub struct Flora {
    /// Prefab index in [`BallastFloraPrefabs::prefabs`].
    pub prefab_index: usize,
    /// The prefab.
    pub prefab: Arc<BallastFloraPrefab>,
    /// Properties (§1.2).
    pub props: FloraProperties,
    /// Offset of the origin from the root hull's centre.
    pub offset: [f32; 2],
    /// The root hull.
    pub hull: Entity,
    /// Its game id.
    pub hull_id: EntityId,
    /// The root hull's submarine.
    pub sub: usize,
    /// Every branch ever created (removed ones stay addressable).
    pub arena: Vec<Branch>,
    /// The branch list (arena indices, creation order).
    pub list: Vec<usize>,
    /// The root (arena index).
    pub root: Option<usize>,
    /// Claimed items in insertion order.
    pub claimed: Vec<Entity>,
    /// Claimed junction boxes: (item id, component) of power transfers.
    claimed_boxes: Vec<(EntityId, usize)>,
    /// Claimed batteries: (item id, component) of power containers.
    claimed_batteries: Vec<(EntityId, usize)>,
    /// Ignored items and their remaining growth steps.
    pub ignore: Vec<(Entity, i32)>,
    /// Drain cycle timer (`PowerConsumptionTimer`).
    pub drain_timer: f32,
    defence_cooldown: f32,
    toxins_cooldown: f32,
    fire_cooldown: f32,
    self_damage_timer: f32,
    /// Seconds of the current toxin window.
    pub toxins_timer: f32,
    toxins_spawn_timer: f32,
    fire_branches: Vec<usize>,
    /// Killed (§13.3).
    pub dead: bool,
    current: Option<state::State>,
    last: Option<state::State>,
    /// Growth warps (console).
    pub growth_warps: i32,
    /// Removed from the game (§13.4).
    gone: bool,
    /// Tells apart the floras that have grown from the same hull.
    serial: u32,
    /// Saved claimed targets waiting for the map (§18.3).
    pending_targets: Vec<(EntityId, i32)>,
    /// Unknown attributes and children of the saved elements (§18.5).
    extra: save::Extra,
}

impl Flora {
    /// The branch at an arena index.
    pub fn branch(&self, i: usize) -> &Branch {
        &self.arena[i]
    }

    /// Branches in list order.
    pub fn branches(&self) -> impl Iterator<Item = &Branch> {
        self.list.iter().map(|&i| &self.arena[i])
    }

    /// The list position of a branch id (first match).
    fn by_id(&self, id: i32) -> Option<usize> {
        self.list.iter().copied().find(|&i| self.arena[i].id == id)
    }

    /// Number of root growths in the list.
    fn root_growths(&self) -> usize {
        self.branches().filter(|b| b.is_root_growth).count()
    }

    /// Desired root growths (§7.6).
    fn desired_root_growths(&self) -> usize {
        let alive = self
            .branches()
            .filter(|b| !b.is_root_growth && b.health > 0.0)
            .count();
        (alive / 20).clamp(3, 30)
    }

    /// The name of the current state (debugging).
    pub fn state_name(&self) -> &'static str {
        self.current.as_ref().map_or("none", state::State::name)
    }
}

/// What the client shows of the flora (particles and sounds, §17).
#[derive(Debug, Clone, PartialEq)]
pub enum FloraEvent {
    /// `Range(16, 32)` shrapnel particles at a world point (§17.1).
    Shrapnel {
        /// World position (px).
        position: [f32; 2],
    },
    /// The burst sound (§17.2): damage-sound type and damage value.
    Burst {
        /// World position (px).
        position: [f32; 2],
        /// Damage-sound type (`BurstSound`).
        sound: String,
        /// Damage value for the sound selection.
        damage: f32,
    },
    /// Damage particles: each damage emitter emits with `amount` as the
    /// time step (§17.1).
    Damage {
        /// Prefab index.
        prefab: usize,
        /// World position (px).
        position: [f32; 2],
        /// The accumulated damage.
        amount: f32,
    },
    /// Death particles: each death emitter emits once with time step 1.
    Death {
        /// Prefab index.
        prefab: usize,
        /// World position (px).
        position: [f32; 2],
    },
}

/// Every flora and the shared state (§2.1 global list, §3.2 timers).
#[derive(Resource, Debug, Default)]
pub struct Floras {
    /// The prefabs.
    pub prefabs: Arc<BallastFloraPrefabs>,
    /// Floras in creation order.
    pub list: Vec<Flora>,
    /// Item → (root hull, branch arena index) of the claiming branch
    /// (`Infector`); `None` branch while loading without one.
    pub infectors: HashMap<Entity, (Entity, Option<usize>)>,
    /// Client events since the last take.
    pub events: Vec<FloraEvent>,
    toxins: Vec<ToxinSpawn>,
    /// Per submarine: infection attempt timer (§3.2 step 2).
    infection_timers: Vec<f32>,
    /// Per submarine: immune to infection (§3.2 step 1).
    pub immune: Vec<bool>,
    /// Per submarine: its type (`Player`, `Outpost`, …).
    sub_types: Vec<String>,
    /// Draw infected item sprites before breakthrough
    /// (`showballastflorasprite`).
    pub show_infected_sprites: bool,
    /// How many floras there have been.
    serials: u32,
}

/// The unsynced stream.
fn rng(world: &mut World) -> &mut MtRandom {
    &mut world.resource_mut::<Unsynced>().into_inner().0
}

/// Queues a client event.
fn event(world: &mut World, e: FloraEvent) {
    if let Some(mut f) = world.get_resource_mut::<Floras>() {
        f.events.push(e);
        if f.events.len() > 4096 {
            f.events.drain(..2048);
        }
    }
}

/// Where a flora's origin is.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Origin {
    /// Sub-local.
    local: [f32; 2],
    /// World.
    world: [f32; 2],
    /// Hidden space (physics).
    hidden: [f32; 2],
}

impl Origin {
    fn world_of(&self, p: [f32; 2]) -> [f32; 2] {
        [self.world[0] + p[0], self.world[1] + p[1]]
    }

    fn hidden_of(&self, p: [f32; 2]) -> [f32; 2] {
        [self.hidden[0] + p[0], self.hidden[1] + p[1]]
    }

    fn local_of(&self, p: [f32; 2]) -> [f32; 2] {
        [self.local[0] + p[0], self.local[1] + p[1]]
    }
}

/// The hull's centre (sub-local).
fn hull_center(world: &World, hull: Entity) -> [f32; 2] {
    world
        .get::<HullState>(hull)
        .map_or([0.0; 2], |h| h.rect.center())
}

/// The hidden position of a submarine's frame.
fn hidden_of_sub(world: &World, sub: usize) -> [f32; 2] {
    world
        .get_resource::<super::Physics>()
        .and_then(|p| p.0.hidden_position(sub))
        .or_else(|| world.get_resource::<SubFrames>()?.hidden.get(sub).copied())
        .unwrap_or([0.0; 2])
}

fn origin(world: &World, f: &Flora) -> Origin {
    let c = hull_center(world, f.hull);
    let local = [c[0] + f.offset[0], c[1] + f.offset[1]];
    let w = super::weapons::sub_origin(world, f.sub);
    let h = hidden_of_sub(world, f.sub);
    Origin {
        local,
        world: [w[0] + local[0], w[1] + local[1]],
        hidden: [h[0] + local[0], h[1] + local[1]],
    }
}

/// Builds the resource: prefabs, per-sub tables, and the floras saved in
/// the loaded hulls (§18.3–§18.4).
pub fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    let n = records.submarines.len();
    world.insert_resource(Floras {
        prefabs: Arc::new(prefabs.ballast_flora.clone()),
        infection_timers: vec![0.0; n],
        immune: vec![false; n],
        sub_types: records
            .submarines
            .iter()
            .map(|s| s.sub_type.clone())
            .collect(),
        ..Floras::default()
    });
    save::load_all(world, records);
}

/// Adds the flora systems: the update runs from the hull stage
/// ([`update_hull`]); toxins spawn in the spawn queue stage.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(damage::spawn_toxins.in_set(TickSet::SpawnQueue));
}

/// Hulls that are the root of a flora.
pub fn root_hulls(world: &World) -> Vec<Entity> {
    world
        .get_resource::<Floras>()
        .map(|f| f.list.iter().map(|x| x.hull).collect())
        .unwrap_or_default()
}

/// Runs `f` on the flora rooted in `hull`, taken out of the list for the
/// call. A flora removed during the call (§13.4) is not put back.
fn with_flora<R>(
    world: &mut World,
    hull: Entity,
    f: impl FnOnce(&mut World, &mut Flora) -> R,
) -> Option<R> {
    let (index, mut flora) = {
        let mut floras = world.get_resource_mut::<Floras>()?;
        let i = floras.list.iter().position(|x| x.hull == hull)?;
        (i, floras.list.remove(i))
    };
    let r = f(world, &mut flora);
    if !flora.gone
        && let Some(mut floras) = world.get_resource_mut::<Floras>()
    {
        let i = index.min(floras.list.len());
        floras.list.insert(i, flora);
    }
    Some(r)
}

/// §5: the flora rooted in `hull`, as the first step of its hull update.
pub(crate) fn update_hull(world: &mut World, hull: Entity) {
    with_flora(world, hull, update);
}

fn update(world: &mut World, f: &mut Flora) {
    // 1. What becomes of a client's flora the server says.
    let client = super::net::is_client(world);
    if f.list.is_empty() && !client {
        damage::remove_flora(world, f);
        return;
    }
    let o = origin(world, f);
    // 2. Visual growth, pulse, health colour.
    let time = world.resource::<super::TickCount>().0 as f32 * DT;
    for &i in &f.list {
        visual_tick(&mut f.arena[i], &f.props, time);
    }
    // 3. Damage particles and the root's HUD bar (§17.1, §15).
    client_damage(world, f, &o);
    // 4.
    damage::drain_power(world, f);
    // 5.
    if client {
        return;
    }
    // 6.
    damage::regenerate(f);
    // 7.
    state::update_machine(world, f);
    // 8.
    if f.props.has_broken_through {
        damage::fire_check(world, f);
    }
    // 9.
    damage::self_damage(world, f);
    damage::wither(world, f);
    f.self_damage_timer -= DT;
    // 10.
    if f.props.anger() > 1.0 {
        let a = f.props.anger() - DT;
        f.props.set_anger(a);
    }
    // 11.
    damage::toxins(world, f);
    // 12.
    if f.defence_cooldown >= 0.0 {
        f.defence_cooldown -= DT;
    }
    if f.toxins_cooldown >= 0.0 {
        f.toxins_cooldown -= DT;
    }
}

/// §16.3–§16.6 for one branch.
fn visual_tick(b: &mut Branch, props: &FloraProperties, time: f32) {
    // Visual growth (`growables.md` §14.3, interval 1 s, no decay).
    if b.growth_step < 2.0 {
        b.growth_step += DT;
        b.vine_step = (b.growth_step * b.growth_step).min(1.0);
        if b.growth_step > 1.0 {
            let g = b.growth_step - 1.0;
            b.flower_step = (g * g).min(1.0);
        }
        b.growth_offset = growth_offset(b.tile, b.growth_step, b.vine_step);
    }
    // Pulse, connected branches only.
    if !b.disconnected {
        if b.pulse_delay > 0.0 {
            b.pulse_delay -= DT;
        } else if b.inflating {
            b.pulse += props.pulse_inflate_speed * DT;
            if b.pulse > 1.25 {
                b.inflating = false;
            }
        } else {
            b.pulse -= props.pulse_deflate_speed * DT;
            if b.pulse < 1.0 {
                b.inflating = true;
                b.pulse_delay = props.pulse_delay;
            }
        }
    }
    // Health colour.
    if b.health < b.max_health {
        let k = 1.0 - b.health / b.max_health;
        for c in &mut b.health_color {
            *c += (k - *c) * 0.05;
        }
    }
    // Shake.
    if b.shake_timer > 0.0 {
        b.shake_timer -= DT;
        let map = abyssal_core::perlin::noise_map();
        let t1 = time * 0.2 + b.position[0] / 100.0;
        let t2 = time * 0.5 + b.position[1] / 100.0;
        b.shake = [
            (map.sample(t1, t2) - 0.5) * 10.0 * b.shake_timer,
            (map.sample(t2, t1) - 0.5) * 10.0 * b.shake_timer,
        ];
    }
}

/// The growth offset (`growables.md` §14.3) in world axes (Y up): the
/// vine appears to extend out of the side it grew from.
fn growth_offset(tile: u8, g: f32, vine_step: f32) -> [f32; 2] {
    if g >= 1.0 {
        return [0.0; 2];
    }
    let r = 16.0;
    let e = r * vine_step - r;
    match tile {
        LEFT => [e, 0.0],
        RIGHT => [-e, 0.0],
        // Screen Y down in the rule; world Y is up.
        TOP => [0.0, -e],
        STEM | BOTTOM => [0.0, e],
        _ => [0.0; 2],
    }
}

/// §5 step 3 (client side): the root's HUD bar, then damage particles.
fn client_damage(world: &mut World, f: &mut Flora, o: &Origin) {
    if let Some(r) = f.root
        && !f.dead
    {
        let b = &f.arena[r];
        if b.accumulated > 0.0 || b.accumulated < -0.1 {
            hud_bar(world, f, o);
        }
    }
    for &i in &f.list {
        let b = &mut f.arena[i];
        if f.dead && b.is_root {
            continue;
        }
        if b.accumulated > 0.0 {
            let amount = b.accumulated;
            let position = o.world_of(b.position);
            event(
                world,
                FloraEvent::Damage {
                    prefab: f.prefab_index,
                    position,
                    amount,
                },
            );
        }
        b.accumulated = 0.0;
    }
}

/// The root's health bar on the controlled character's HUD (§15).
fn hud_bar(world: &mut World, f: &Flora, o: &Origin) {
    let Some(r) = f.root else { return };
    let Some(controlled) = world
        .get_resource::<super::crew::CrewState>()
        .and_then(|c| c.controlled)
    else {
        return;
    };
    let character_hull = world
        .get_resource::<EntityIndex>()
        .and_then(|i| i.get(controlled))
        .and_then(|e| world.get::<super::characters::Ragdoll>(e))
        .and_then(|rd| rd.hull);
    let root = &f.arena[r];
    if character_hull.is_none() || character_hull != root.hull {
        return;
    }
    let mut request = super::hud::ProgressRequest::new(
        controlled,
        super::hud::ProgressKey::Entity(f.hull_id),
        o.world_of(root.position),
        if root.max_health > 0.0 {
            root.health / root.max_health
        } else {
            0.0
        },
    );
    request.colors = super::hud::ProgressColors::Health;
    request.text = Some(f.prefab.name_key().to_owned());
    super::hud::request_progress(world, request);
}

/// The game id of an entity.
fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The entity of a game id.
fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// Read-only state of one branch for drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchView {
    /// Position relative to the origin plus the shake (px, Y up).
    pub position: [f32; 2],
    /// Tile type value.
    pub tile: u8,
    /// Root or root growth (drawn with the root colour).
    pub root_colored: bool,
    /// Root growth (depth 0.2).
    pub root_growth: bool,
    /// Health and maximum.
    pub health: (f32, f32),
    /// Flower configuration.
    pub flower: Foliage,
    /// Leaf configuration.
    pub leaf: Foliage,
    /// Vine and flower steps.
    pub steps: (f32, f32),
    /// Growth offset (Y up).
    pub growth_offset: [f32; 2],
    /// Pulse.
    pub pulse: f32,
    /// Health colour (0–1).
    pub health_color: [f32; 4],
}

/// Read-only state of one flora for drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct FloraView {
    /// Prefab index.
    pub prefab: usize,
    /// Root hull id.
    pub hull: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Origin in the submarine's frame (sub-local px).
    pub origin: [f32; 2],
    /// Broken through.
    pub broken_through: bool,
    /// Properties that drawing reads.
    pub props: FloraProperties,
    /// Branches in list order.
    pub branches: Vec<BranchView>,
}

/// A claimed item for the infected sprites (§9.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InfectedItem {
    /// The item.
    pub item: EntityId,
    /// The claiming flora has broken through.
    pub broken_through: bool,
    /// The infector branch's health colour (0–1).
    pub health_color: [f32; 4],
}

/// Read-only summary of one flora for tools and tests.
#[derive(Debug, Clone, PartialEq)]
pub struct FloraSummary {
    /// Root hull.
    pub hull: EntityId,
    /// Prefab identifier.
    pub prefab: String,
    /// Branches in the list (all kinds).
    pub branches: usize,
    /// Root growths among them.
    pub root_growths: usize,
    /// Broken through.
    pub broken_through: bool,
    /// Killed.
    pub dead: bool,
    /// Anger.
    pub anger: f32,
    /// Stored power.
    pub available_power: f32,
    /// Claimed items.
    pub claimed: Vec<EntityId>,
    /// Current state name.
    pub state: &'static str,
    /// Root health and maximum, when the root lives in the list.
    pub root_health: Option<(f32, f32)>,
}

impl super::Simulation {
    /// Infects a random ballast pump of the main submarine (the first
    /// player submarine, else submarine 0) and the subs docked to it of the
    /// same type (`ballastflora infect`, §3.4). Returns (pump id, prefab
    /// identifier, hull id).
    pub fn ballast_flora_infect(
        &mut self,
        identifier: Option<&str>,
    ) -> Result<(EntityId, String, EntityId), InfectError> {
        let sub = self
            .world()
            .get_resource::<Floras>()
            .and_then(|f| {
                f.sub_types
                    .iter()
                    .position(|t| t.eq_ignore_ascii_case("player"))
            })
            .unwrap_or(0);
        infect::console_infect(self.world_mut(), sub, identifier)
    }

    /// One spore trigger contact of submarine `sub` this tick (§3.2): the
    /// level trigger hook.
    pub fn attempt_ballast_flora_infection(&mut self, sub: usize, identifier: &str, chance: f32) {
        infect::attempt(self.world_mut(), sub, identifier, chance);
    }

    /// Marks a submarine immune to infection (§3.2 step 1).
    pub fn set_immune_to_ballast_flora(&mut self, sub: usize, immune: bool) {
        if let Some(mut f) = self.world_mut().get_resource_mut::<Floras>() {
            if f.immune.len() <= sub {
                f.immune.resize(sub + 1, false);
            }
            f.immune[sub] = immune;
        }
    }

    /// `ballastflora growthwarp <n>`: every flora's growth warps := n.
    pub fn ballast_flora_growth_warp(&mut self, n: i32) {
        if let Some(mut f) = self.world_mut().get_resource_mut::<Floras>() {
            for flora in &mut f.list {
                flora.growth_warps = n;
            }
        }
    }

    /// `killmonsters` for the flora: every flora is killed (§13.3).
    pub fn kill_ballast_flora(&mut self) {
        let hulls = root_hulls(self.world());
        for h in hulls {
            with_flora(self.world_mut(), h, damage::kill);
        }
    }

    /// `showballastflorasprite`: toggles infected sprites before
    /// breakthrough; returns the new value.
    pub fn toggle_infected_sprites(&mut self) -> bool {
        let Some(mut f) = self.world_mut().get_resource_mut::<Floras>() else {
            return false;
        };
        f.show_infected_sprites = !f.show_infected_sprites;
        f.show_infected_sprites
    }

    /// Damages a branch (tests and tools), as §10.1 with no attacker.
    /// `branch` is the index in the branch list.
    pub fn damage_ballast_flora_branch(
        &mut self,
        hull: EntityId,
        branch: usize,
        amount: f32,
        kind: AttackType,
    ) -> bool {
        let Some(h) = entity(self.world(), hull) else {
            return false;
        };
        with_flora(self.world_mut(), h, |world, f| {
            let Some(&i) = f.list.get(branch) else {
                return false;
            };
            damage::damage(world, f, i, amount, kind, None);
            true
        })
        .unwrap_or(false)
    }

    /// The floras, in creation order.
    pub fn ballast_floras(&self) -> Vec<FloraSummary> {
        let Some(floras) = self.world().get_resource::<Floras>() else {
            return Vec::new();
        };
        floras
            .list
            .iter()
            .map(|f| FloraSummary {
                hull: f.hull_id,
                prefab: f.prefab.identifier.clone(),
                branches: f.list.len(),
                root_growths: f.root_growths(),
                broken_through: f.props.has_broken_through,
                dead: f.dead,
                anger: f.props.anger(),
                available_power: f.props.available_power(),
                claimed: f
                    .claimed
                    .iter()
                    .filter_map(|&e| gid(self.world(), e))
                    .collect(),
                state: f.state_name(),
                root_health: f
                    .root
                    .filter(|&r| !f.arena[r].removed)
                    .map(|r| (f.arena[r].health, f.arena[r].max_health)),
            })
            .collect()
    }

    /// Branches of the flora rooted in `hull` (list order), for tests.
    pub fn ballast_flora_branches(&self, hull: EntityId) -> Vec<Branch> {
        let Some(floras) = self.world().get_resource::<Floras>() else {
            return Vec::new();
        };
        floras
            .list
            .iter()
            .find(|f| f.hull_id == hull)
            .map(|f| f.branches().cloned().collect())
            .unwrap_or_default()
    }

    /// What the client draws of every flora.
    pub fn ballast_flora_views(&self) -> Vec<FloraView> {
        let world = self.world();
        let Some(floras) = world.get_resource::<Floras>() else {
            return Vec::new();
        };
        floras
            .list
            .iter()
            .map(|f| {
                let o = origin(world, f);
                FloraView {
                    prefab: f.prefab_index,
                    hull: f.hull_id,
                    sub: f.sub,
                    origin: o.local,
                    broken_through: f.props.has_broken_through,
                    props: f.props.clone(),
                    branches: f
                        .branches()
                        .map(|b| BranchView {
                            position: [b.position[0] + b.shake[0], b.position[1] + b.shake[1]],
                            tile: b.tile,
                            root_colored: b.is_root || b.is_root_growth,
                            root_growth: b.is_root_growth,
                            health: (b.health, b.max_health),
                            flower: b.flower,
                            leaf: b.leaf,
                            steps: (b.vine_step, b.flower_step),
                            growth_offset: b.growth_offset,
                            pulse: b.pulse,
                            health_color: b.health_color,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// Items claimed by a flora (§9.2 infected sprites).
    pub fn ballast_flora_infected_items(&self) -> Vec<InfectedItem> {
        let world = self.world();
        let Some(floras) = world.get_resource::<Floras>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for f in &floras.list {
            for &item in &f.claimed {
                let Some(id) = gid(world, item) else { continue };
                let color = floras
                    .infectors
                    .get(&item)
                    .and_then(|(_, b)| *b)
                    .map_or([0.0; 4], |b| f.arena[b].health_color);
                out.push(InfectedItem {
                    item: id,
                    broken_through: f.props.has_broken_through || floras.show_infected_sprites,
                    health_color: color,
                });
            }
        }
        out
    }

    /// Drains the flora's client events.
    pub fn take_ballast_flora_events(&mut self) -> Vec<FloraEvent> {
        self.world_mut()
            .get_resource_mut::<Floras>()
            .map(|mut f| std::mem::take(&mut f.events))
            .unwrap_or_default()
    }

    /// The saved `<BallastFloraBehavior>` element of a hull's flora
    /// (§18.2), or the kept element of an unknown prefab (§18.3).
    pub fn save_ballast_flora(&self, hull: EntityId) -> Option<abyssal_xml::Element> {
        save::save_hull(self.world(), hull)
    }
}
