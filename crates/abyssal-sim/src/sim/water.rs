// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Water, oxygen and pressure in hulls and gaps.
//! Rules: `docs/specs/hull-water.md` (order: `docs/specs/game-loop.md` §3).
//!
//! Hull and gap values live in their own sub-local frames (Y up). Values
//! of hulls on different submarines are compared in world space through
//! [`SubFrames`]; within one submarine this is the same as the original's
//! hidden-space comparison (§1, §7.1).
//!
//! Fires (§3 step 4) live in [`super::fire`] and run from the hull update.

use abyssal_core::collections::HashSet;

use abyssal_core::random;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Query, Res, ResMut, Resource};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::system::SystemState;

use super::fire::FireParams;
use super::{EntityOrder, TickSet, Unsynced};
use crate::entities::{Gap, Hull};
use crate::{EntityId, Rect};

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: constants of hull-water.md §1.1.
const OXYGEN_DISTRIBUTION: f32 = 30_000.0;
const OXYGEN_DETERIORATION: f32 = 0.3;
/// Spacing of wave points.
pub const WAVE_SPACING: i32 = 32;
const WAVE_STIFFNESS: f32 = 0.01;
const WAVE_SPREAD: f32 = 0.02;
const WAVE_DAMPING: f32 = 0.02;
/// Water may reach this multiple of the volume.
pub const MAX_COMPRESS: f32 = 1.05;
const PRESSURE_BUILD_UP: f32 = 15.0;
const DAMAGE_DEPTH_BUILD_UP: f32 = 100.0;
const PRESSURE_DROP: f32 = 10.0;
const MAX_GAP_FORCE: f32 = 500.0;
const ROOM_HORIZONTAL: f32 = 300.0;
const ROOM_UP: f32 = 8000.0;
const ROOM_DOWN: f32 = 25_000.0;
const OUTSIDE_INFLOW: f32 = 500.0;
const OVERPRESSURE_RISE: f32 = 100.0;
const PROPAGATION_DECAY: f32 = 0.95;
const FORCE_SMOOTHING: f32 = 5.0;
const SURFACE_EASING: f32 = 10.0;
const OPENED_TIME: f32 = 1.0;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// World offsets of every submarine (index = load order). Positions only
/// matter for gaps between submarines (docking, §7.1).
#[derive(Resource, Debug, Clone, Default)]
pub struct SubFrames {
    /// World position of each submarine's local origin.
    pub world: Vec<[f32; 2]>,
    /// Hidden position of each submarine (hull lookup space, §4.3).
    pub hidden: Vec<[f32; 2]>,
}

impl SubFrames {
    fn world_y(&self, sub: usize) -> f32 {
        self.world.get(sub).map_or(0.0, |p| p[1])
    }

    fn hidden(&self, sub: usize) -> [f32; 2] {
        self.hidden.get(sub).copied().unwrap_or([0.0; 2])
    }
}

/// Simulated state of a hull (§2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct HullState {
    /// Rectangle (sub-local).
    pub rect: Rect,
    /// Submarine index.
    pub sub: usize,
    /// Water volume (px²).
    pub water: f32,
    /// Oxygen volume (px²).
    pub oxygen: f32,
    /// Pressure: the height the water pushes to (§2.3).
    pub pressure: f32,
    /// Lethal pressure 0…100 (§2.4).
    pub lethal: f32,
    /// Simulated surface height (§2.5).
    pub surface: f32,
    /// Drawn surface height (§2.5).
    pub draw_surface: f32,
    /// Update flag (§2.6).
    pub update: bool,
    /// Wave height offsets per column (§2.7).
    pub heights: Vec<f32>,
    /// Wave velocities.
    pub velocities: Vec<f32>,
    left_delta: Vec<f32>,
    right_delta: Vec<f32>,
    /// Connected (registered) gaps in registration order.
    pub gaps: Vec<Entity>,
    /// Hulls this hull links to (editor links forming one room, §8.4).
    pub linked: Vec<Entity>,
    /// Wet room (no effect on the simulation, §2.10).
    pub is_wet_room: bool,
    /// Idle crew does not stop here: wet rooms and docking tunnels.
    pub avoid_staying: bool,
    /// Nor for this long yet (s): something nests here.
    pub keep_out: f32,
}

impl HullState {
    /// Nobody should stop here (`AvoidStaying`): marked so, or a wet room.
    pub fn is_passage(&self) -> bool {
        self.avoid_staying || self.is_wet_room || self.keep_out > 0.0
    }

    /// State at load time (§2.9): water through the setter, then the
    /// load-time move puts surface, draw surface and pressure at the level.
    pub fn from_record(h: &Hull, rect: &Rect, sub: usize) -> Self {
        let n = if rect.w <= 0 {
            1
        } else {
            (rect.w as f32 / WAVE_SPACING as f32).ceil() as usize + 1
        };
        let bottom = rect.bottom() as f32;
        let mut state = Self {
            rect: *rect,
            sub,
            water: 0.0,
            oxygen: 0.0,
            pressure: bottom,
            lethal: 0.0,
            surface: bottom,
            draw_surface: bottom,
            update: false,
            heights: vec![0.0; n],
            velocities: vec![0.0; n],
            left_delta: vec![0.0; n],
            right_delta: vec![0.0; n],
            gaps: Vec::new(),
            linked: Vec::new(),
            is_wet_room: h.is_wet_room,
            avoid_staying: h.is_wet_room,
            keep_out: 0.0,
        };
        state.set_oxygen(h.oxygen);
        state.set_water(h.water);
        let level = state.level();
        state.surface = level;
        state.draw_surface = level;
        state.pressure = level;
        state
    }

    /// Volume (W × H).
    pub fn volume(&self) -> f32 {
        self.rect.w as f32 * self.rect.h as f32
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.rect.bottom() as f32
    }

    /// Top edge.
    pub fn top(&self) -> f32 {
        self.rect.y as f32
    }

    /// Flat water level `bottom + water / W` (no threshold, no clamp).
    pub fn level(&self) -> f32 {
        self.bottom() + self.water / self.rect.w as f32
    }

    /// Water percentage (NaN for a zero-area hull, §2.1).
    pub fn water_percentage(&self) -> f32 {
        self.water / self.volume() * 100.0
    }

    /// Water setter (§2.2).
    pub fn set_water(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        let volume = self.volume();
        let value = value.clamp(0.0, (volume * MAX_COMPRESS).max(0.0));
        self.water = value;
        if value <= volume {
            self.pressure = self.level();
        }
        if value > 0.0 {
            self.update = true;
        }
    }

    /// Oxygen setter (§2.8).
    pub fn set_oxygen(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        self.oxygen = value.clamp(0.0, self.volume().max(0.0));
    }

    /// Lethal pressure setter: clamps to 0…100; NaN passes (§2.4).
    pub fn set_lethal(&mut self, value: f32) {
        self.lethal = if value.is_nan() {
            value
        } else {
            value.clamp(0.0, 100.0)
        };
    }

    /// Column index for an x position (§2.7).
    pub fn column(&self, x: f32) -> usize {
        let i = (x - self.rect.x as f32) as i32 / WAVE_SPACING;
        i.clamp(0, self.heights.len() as i32 - 1) as usize
    }

    fn last(&self) -> usize {
        self.heights.len() - 1
    }

    /// Hull update up to the gap coupling (§3 steps 2–10.1, without the
    /// fires of step 4); false when it stops early.
    #[cfg(test)]
    fn update_before_coupling(&mut self, dt: f32) -> bool {
        self.update_air(dt);
        self.update_water(dt)
    }

    /// §3 steps 2–3: draw surface easing and oxygen deterioration.
    fn update_air(&mut self, dt: f32) {
        // Step 2, client build: the draw surface eases every tick.
        let bottom = self.bottom();
        self.draw_surface = lerp(self.draw_surface, self.level(), SURFACE_EASING * dt).max(bottom);
        // Step 3.
        self.set_oxygen(self.oxygen - OXYGEN_DETERIORATION * dt);
    }

    /// §3 steps 7–10.1; false when the update stops early.
    fn update_water(&mut self, dt: f32) -> bool {
        let bottom = self.bottom();
        // Step 7.
        if !self.update {
            self.lethal = 0.0;
            return false;
        }
        // Step 8: a film under 1 px does not count.
        let mut depth = self.water / self.rect.w as f32;
        if depth < 1.0 {
            depth = 0.0;
        }
        self.surface = lerp(self.surface, bottom + depth, SURFACE_EASING * dt).max(bottom);
        // Step 9, per tick.
        let top = self.top();
        for i in 0..self.heights.len() {
            self.heights[i] += self.velocities[i];
            let y = self.surface + self.heights[i];
            if y > top {
                self.heights[i] -= y - top;
                self.velocities[i] *= -0.5;
            } else if y < bottom {
                self.heights[i] += bottom - y;
                self.velocities[i] *= -0.5;
            }
            self.velocities[i] +=
                -WAVE_STIFFNESS * self.heights[i] - WAVE_DAMPING * self.velocities[i];
        }
        // Step 10.1: heights are unchanged, so both passes add the same
        // deltas.
        let n = self.heights.len();
        for _ in 0..2 {
            for i in 1..n.saturating_sub(1) {
                self.left_delta[i] = WAVE_SPREAD * (self.heights[i] - self.heights[i - 1]);
                self.velocities[i - 1] += self.left_delta[i];
                self.right_delta[i] = WAVE_SPREAD * (self.heights[i] - self.heights[i + 1]);
                self.velocities[i + 1] += self.right_delta[i];
            }
        }
        true
    }

    /// Hull update after the coupling (§3 steps 10.3–11).
    fn update_after_coupling(&mut self, dt: f32) {
        let n = self.heights.len();
        for _ in 0..2 {
            for i in 1..n.saturating_sub(1) {
                self.heights[i - 1] += self.left_delta[i];
                self.heights[i + 1] += self.right_delta[i];
            }
        }
        let volume = self.volume();
        if self.water < volume {
            let factor = ((100.0 - self.water_percentage()) / 10.0).max(1.0);
            self.set_lethal(self.lethal - PRESSURE_DROP * factor * dt);
            if self.water <= 0.0 {
                if self.draw_surface > self.bottom() + 1.0 {
                    return;
                }
                if (1..n.saturating_sub(1)).any(|i| self.heights[i] > 0.1) {
                    return;
                }
                self.update = false;
            }
        }
    }
}

/// Simulated state of a gap (§4.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct GapState {
    /// Rectangle (sub-local).
    pub rect: Rect,
    /// Submarine index.
    pub sub: usize,
    /// Opening in a vertical wall (flow is horizontal).
    pub horizontal: bool,
    /// Open amount 0…1 (raw; reads 0 when disabled).
    pub open: f32,
    /// `IsDisabled`.
    pub disabled: bool,
    /// Linked hulls (0, 1 or 2; first = left/upper).
    pub links: Vec<Entity>,
    /// Flow target hull.
    pub flow_target: Option<Entity>,
    /// Flow force of the last run (per-tick amount).
    pub flow_force: [f32; 2],
    /// Smoothed flow force.
    pub smoothed_force: [f32; 2],
    /// Opened timer (§5.3).
    pub opened_timer: f32,
    /// Seconds until the opening is looked out of again (§5.4).
    pub barrier_timer: f32,
    /// Ticks since the last run (§5.1).
    pub counter: u32,
    /// Water moved through this gap this tick.
    pub water_moved: f32,
    /// Overlap reduction 0…1 (§4.7).
    pub overlap: f32,
    overlap_dirty: bool,
    /// The gaps that reduced this one's flow at the last look (§4.7).
    overlapping: Vec<Entity>,
    /// `open` changed: the gaps in `overlapping` have to look again (§4.6).
    open_changed: bool,
    /// Global creation index (ties in §4.7).
    pub creation: u32,
    /// "Higher surface" for the client's flow particles, gap-local
    /// (`gap-particles.md` §2.1); kept when not written.
    pub higher_surface: f32,
    /// "Lower surface" for the client's flow particles, gap-local
    /// (`gap-particles.md` §2.1); kept when not written.
    pub lower_surface: f32,
    /// Set when this tick's run reached its last step, where the client
    /// emits flow particles (`gap-particles.md` §1): the run's dt and the
    /// run's position among this tick's emitting runs (shuffled order).
    pub emission: Option<(f32, u32)>,
    /// Glow phase 0…1: one unsynced draw when the gap is constructed
    /// (§11); the client's gap glow (`world-rendering.md` §8.3) reads it.
    pub glow_phase: f32,
}

impl GapState {
    /// State at load time.
    pub fn from_record(g: &Gap, rect: &Rect, sub: usize, disabled: bool, creation: u32) -> Self {
        Self {
            rect: *rect,
            sub,
            horizontal: g.horizontal,
            open: g.open.clamp(0.0, 1.0),
            disabled,
            links: Vec::new(),
            flow_target: None,
            flow_force: [0.0; 2],
            smoothed_force: [0.0; 2],
            opened_timer: OPENED_TIME,
            barrier_timer: 0.0,
            counter: 0,
            water_moved: 0.0,
            overlap: 0.0,
            overlap_dirty: true,
            overlapping: Vec::new(),
            open_changed: false,
            creation,
            higher_surface: 0.0,
            lower_surface: 0.0,
            emission: None,
            glow_phase: 0.0,
        }
    }

    /// Opening size: height for horizontal gaps, width for vertical ones.
    pub fn size(&self) -> f32 {
        if self.horizontal {
            self.rect.h as f32
        } else {
            self.rect.w as f32
        }
    }

    /// `Open` as others read it (0 when disabled).
    pub fn open_value(&self) -> f32 {
        if self.disabled { 0.0 } else { self.open }
    }

    /// Open setter (§4.6).
    pub fn set_open(&mut self, value: f32) {
        if value.is_nan() {
            return;
        }
        if value > self.open {
            self.opened_timer = OPENED_TIME;
        }
        let value = value.clamp(0.0, 1.0);
        if (value - self.open).abs() > 1e-4 * value.abs().max(self.open.abs()).max(1.0) {
            self.overlap_dirty = true;
            self.open_changed = true;
        }
        self.open = value;
    }

    /// True with exactly two links.
    pub fn is_room_to_room(&self) -> bool {
        self.links.len() == 2
    }

    /// Pressure distribution speed (§4.1).
    fn pressure_speed(&self) -> f32 {
        self.size() / 100.0 * self.open
    }

    /// Unlimited outside inflow per run (§8.1).
    fn outside_amount(&self, dt: f32) -> f32 {
        OUTSIDE_INFLOW * self.size() * self.open * self.open * (1.0 - self.overlap) * dt
    }

    /// The hull on the other side from `from`.
    fn other_side(&self, from: Entity) -> Option<Entity> {
        match self.links.as_slice() {
            [a, b] if *a == from => Some(*b),
            [a, b] if *b == from => Some(*a),
            _ => None,
        }
    }
}

/// Hull lookup in hidden space (§4.3): the first hull in list order whose
/// rect contains the point, edges included.
fn find_hull(hulls: &[(Entity, Rect, [f32; 2])], p: [f32; 2]) -> Option<Entity> {
    hulls.iter().find_map(|(e, r, h)| {
        let x = r.x as f32 + h[0];
        let y = r.y as f32 + h[1];
        (x <= p[0] && p[0] <= x + r.w as f32 && y - r.h as f32 <= p[1] && p[1] <= y).then_some(*e)
    })
}

/// Hulls in list order with their rects and hidden offsets (§4.3 lookup).
fn hull_lookup(
    world: &bevy_ecs::world::World,
    frames: &SubFrames,
) -> Vec<(Entity, Rect, [f32; 2])> {
    world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&e| {
            let h = world.get::<HullState>(e)?;
            Some((e, h.rect, frames.hidden(h.sub)))
        })
        .collect()
}

/// Links every gap to its hulls (§4.3), in gap-list order, as the
/// original's end-of-load re-link does (§4.4).
pub fn link_gaps(world: &mut bevy_ecs::world::World) {
    let gap_list = world.resource::<EntityOrder>().gaps.clone();
    let frames = world.resource::<SubFrames>().clone();
    let hulls = hull_lookup(world, &frames);
    for g in gap_list {
        link_one(world, &hulls, &frames, g);
    }
}

/// Links one gap (§4.3) without re-linking the others, as a newly
/// constructed gap does (§4.4; wall breach gaps, `wall-damage.md` §6.4).
pub fn link_gap(world: &mut bevy_ecs::world::World, g: Entity) {
    let frames = world.resource::<SubFrames>().clone();
    let hulls = hull_lookup(world, &frames);
    link_one(world, &hulls, &frames, g);
}

/// Removes a gap (§14 gap removal): out of the gap list and out of every
/// hull's connected-gap list, then despawned. The gaps of the hulls it was
/// linked to are marked overlap-dirty, as its open amount dropping to 0
/// would mark the gaps it overlapped.
pub fn remove_gap(world: &mut bevy_ecs::world::World, g: Entity) {
    let links = world
        .get::<GapState>(g)
        .map(|gap| gap.links.clone())
        .unwrap_or_default();
    world.resource_mut::<EntityOrder>().gaps.retain(|&x| x != g);
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    for h in hulls {
        if let Some(mut hull) = world.get_mut::<HullState>(h) {
            hull.gaps.retain(|&x| x != g);
        }
    }
    for h in links {
        let list = world
            .get::<HullState>(h)
            .map(|x| x.gaps.clone())
            .unwrap_or_default();
        for other in list {
            if let Some(mut o) = world.get_mut::<GapState>(other) {
                o.overlap_dirty = true;
            }
        }
    }
    world.despawn(g);
}

/// §4.3 for one gap against the given hull list.
fn link_one(
    world: &mut bevy_ecs::world::World,
    hulls: &[(Entity, Rect, [f32; 2])],
    frames: &SubFrames,
    g: Entity,
) {
    let Some(gap) = world.get::<GapState>(g) else {
        return;
    };
    let (r, sub, horizontal, disabled) = (gap.rect, gap.sub, gap.horizontal, gap.disabled);
    let old: Vec<Entity> = gap.links.clone();
    for h in old {
        if let Some(mut hull) = world.get_mut::<HullState>(h) {
            hull.gaps.retain(|&x| x != g);
        }
    }
    let hid = frames.hidden(sub);
    // Integer halves (§4.3 step 2).
    let (a, b) = if horizontal {
        let y = (r.y - r.h / 2) as f32;
        ([(r.x - 1) as f32, y], [(r.x + r.w + 1) as f32, y])
    } else {
        let x = (r.x + r.w / 2) as f32;
        ([x, (r.y + 1) as f32], [x, (r.y - r.h - 1) as f32])
    };
    let at = |p: [f32; 2]| find_hull(hulls, [p[0] + hid[0], p[1] + hid[1]]);
    let found: Vec<Entity> = match (at(a), at(b)) {
        (Some(x), Some(y)) => vec![x, y],
        (Some(x), None) | (None, Some(x)) => vec![x],
        (None, None) => Vec::new(),
    };
    if let Some(mut gap) = world.get_mut::<GapState>(g) {
        if let Some(&first) = found.first() {
            gap.flow_target = Some(first);
        }
        gap.links = found.clone();
    }
    if !disabled {
        for &h in &found {
            if let Some(mut hull) = world.get_mut::<HullState>(h)
                && !hull.gaps.contains(&g)
            {
                hull.gaps.push(g);
            }
        }
    }
    for &h in &found {
        let list = world
            .get::<HullState>(h)
            .map(|x| x.gaps.clone())
            .unwrap_or_default();
        for other in list {
            if let Some(mut o) = world.get_mut::<GapState>(other) {
                o.overlap_dirty = true;
            }
        }
    }
}

/// Adds the hull and gap systems to the tick schedule.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update_hulls.in_set(TickSet::Hulls));
    schedule.add_systems(update_gaps.in_set(TickSet::Gaps));
}

/// The system parameters of one hull's update.
type HullParams = (
    Res<'static, EntityOrder>,
    Query<'static, 'static, &'static mut HullState>,
    Query<'static, 'static, &'static GapState>,
    FireParams<'static, 'static>,
);

/// §3: every hull in list order. A hull that is the root of a ballast
/// flora runs the flora first (§3 step 1, `ballast-flora.md` §5), which
/// needs the whole world, so the hull steps go through a cached system
/// state.
fn update_hulls(world: &mut bevy_ecs::world::World, state: &mut SystemState<HullParams>) {
    let dt = STEP;
    let roots = super::ballast_flora::root_hulls(world);
    if roots.is_empty() {
        let Ok((order, mut hulls, gaps, mut fires)) = state.get_mut(world) else {
            return;
        };
        fires.begin_tick();
        for &e in &order.hulls {
            update_hull(e, dt, &order, &mut hulls, &gaps, &mut fires);
        }
        return;
    }
    if let Ok((_, _, _, mut fires)) = state.get_mut(world) {
        fires.begin_tick();
    }
    let list = world.resource::<EntityOrder>().hulls.clone();
    for e in list {
        if roots.contains(&e) {
            super::ballast_flora::update_hull(world, e);
        }
        let Ok((order, mut hulls, gaps, mut fires)) = state.get_mut(world) else {
            continue;
        };
        update_hull(e, dt, &order, &mut hulls, &gaps, &mut fires);
    }
}

/// §3 for one hull (after the ballast flora).
fn update_hull(
    e: Entity,
    dt: f32,
    order: &EntityOrder,
    hulls: &mut Query<&mut HullState>,
    gaps: &Query<&GapState>,
    fires: &mut FireParams,
) {
    match hulls.get_mut(e) {
        Ok(mut h) => h.update_air(dt),
        Err(_) => return,
    }
    // Step 4: fake, then real fires (`fire.md` §4.1).
    fires.update_hull(e, dt, order, hulls, gaps);
    let (go_on, list) = match hulls.get_mut(e) {
        Ok(mut h) => (h.update_water(dt), h.gaps.clone()),
        Err(_) => return,
    };
    if !go_on {
        return;
    }
    for g in list {
        let Ok(gap) = gaps.get(g) else { continue };
        if !gap.is_room_to_room() || gap.links[0] != e || !gap.horizontal {
            continue;
        }
        let open = gap.open_value();
        if open <= 0.0 {
            continue;
        }
        let (low, high) = (gap.rect.bottom() as f32, gap.rect.y as f32);
        let other = gap.links[1];
        if other == e {
            if let Ok(mut h) = hulls.get_mut(e) {
                let s = h.surface;
                if (low..=high).contains(&s) {
                    couple_self(&mut h);
                }
            }
            continue;
        }
        let Ok([mut a, mut b]) = hulls.get_many_mut([e, other]) else {
            continue;
        };
        let (s1, s2) = (a.surface, b.surface);
        if !(low..=high).contains(&s1) || !(low..=high).contains(&s2) {
            continue;
        }
        couple(&mut a, &mut b, (s1 - s2) * open);
    }
    if let Ok(mut h) = hulls.get_mut(e) {
        h.update_after_coupling(dt);
    }
}

/// §3 step 10.2 between this hull's last column and the other's first.
fn couple(a: &mut HullState, b: &mut HullState, d: f32) {
    let last = a.last();
    for _ in 0..2 {
        let r = WAVE_SPREAD * (b.heights[0] - a.heights[last] - d) * 0.5;
        a.velocities[last] += r;
        a.heights[last] += r;
        a.right_delta[last] = r;
        let l = WAVE_SPREAD * (a.heights[last] - b.heights[0] + d) * 0.5;
        b.velocities[0] += l;
        b.heights[0] += l;
        b.left_delta[0] = l;
    }
    if d < 32.0 {
        b.heights[0] = d / 2.0;
        a.heights[last] = -d / 2.0;
    }
}

/// Coupling of a gap whose both links are this hull (§14): d = 0.
fn couple_self(a: &mut HullState) {
    let last = a.last();
    for _ in 0..2 {
        let r = WAVE_SPREAD * (a.heights[0] - a.heights[last]) * 0.5;
        a.velocities[last] += r;
        a.heights[last] += r;
        a.right_delta[last] = r;
        let l = WAVE_SPREAD * (a.heights[last] - a.heights[0]) * 0.5;
        a.velocities[0] += l;
        a.heights[0] += l;
        a.left_delta[0] = l;
    }
    a.heights[0] = 0.0;
    a.heights[last] = 0.0;
}

/// §5 and `game-loop.md` §3 item 3: reset, shuffle (unsynced), run.
fn update_gaps(
    order: Res<EntityOrder>,
    frames: Res<SubFrames>,
    mut rng: ResMut<Unsynced>,
    depth: Option<Res<super::level::DamageDepth>>,
    mut hulls: Query<&mut HullState>,
    mut gaps: Query<&mut GapState>,
) {
    let depth: &[bool] = depth.as_deref().map_or(&[], |d| d.0.as_slice());
    let mut look_again: Vec<Entity> = Vec::new();
    for mut g in &mut gaps {
        g.water_moved = 0.0;
        g.emission = None;
        if std::mem::take(&mut g.open_changed) {
            look_again.extend_from_slice(&g.overlapping);
        }
    }
    for e in look_again {
        if let Ok(mut g) = gaps.get_mut(e) {
            g.overlap_dirty = true;
        }
    }
    let mut shuffled = order.gaps.clone();
    random::shuffle(&mut rng.0, &mut shuffled);
    let mut emitting = 0;
    for e in shuffled {
        update_gap(e, &frames, depth, &mut hulls, &mut gaps, &mut emitting);
    }
}

fn len2(v: [f32; 2]) -> f32 {
    v[0] * v[0] + v[1] * v[1]
}

/// One gap's tick (§5.1 throttle, §5.2 steps).
fn update_gap(
    e: Entity,
    frames: &SubFrames,
    depth: &[bool],
    hulls: &mut Query<&mut HullState>,
    gaps: &mut Query<&mut GapState>,
    emitting: &mut u32,
) {
    let Ok(gap) = gaps.get(e) else { return };
    if gap.disabled {
        return;
    }
    // §5.1: the interval from lethal pressure and the last flow force.
    let lethal = |h: Entity| hulls.get(h).map(|x| x.lethal > 0.0).unwrap_or(false);
    let force2 = len2(gap.flow_force);
    let interval = if gap.is_room_to_room() && lethal(gap.links[0]) != lethal(gap.links[1]) {
        1
    } else if force2 < 1.0 {
        8
    } else if gap.is_room_to_room() && force2 > 10.0 {
        1
    } else {
        4
    };
    let overlap_dirty = gap.overlap_dirty;
    let reduction = overlap_dirty.then(|| overlap_reduction(e, gaps, hulls));
    let Ok(mut gap) = gaps.get_mut(e) else { return };
    gap.counter += 1;
    if gap.counter < interval {
        // The overlap stays dirty until the gap really runs.
        return;
    }
    let dt = STEP * gap.counter as f32;
    gap.counter = 0;
    // Step 1.
    if let Some((r, by)) = reduction {
        gap.overlap = r;
        gap.overlapping = by;
        gap.overlap_dirty = false;
    }
    // Step 2 (step 3: `sim::gap_barriers`).
    gap.flow_force = [0.0; 2];
    gap.barrier_timer -= dt;
    // Step 4.
    if gap.open == 0.0 || gap.links.is_empty() {
        gap.smoothed_force = [0.0; 2];
        return;
    }
    // Step 5.
    if gap.links.len() == 2 && gap.links[0] == gap.links[1] {
        return;
    }
    let mut gap = gap.clone();
    // Steps 6–7.
    if gap.is_room_to_room() {
        equalize_oxygen(&gap, frames, hulls, dt);
        room_to_room(&mut gap, frames, hulls, dt);
    } else {
        let at_depth = depth.get(gap.sub).copied().unwrap_or(false);
        room_to_outside(e, &mut gap, frames, at_depth, hulls, gaps, dt);
    }
    // Step 8.
    gap.flow_force = gap
        .flow_force
        .map(|v| v.clamp(-MAX_GAP_FORCE, MAX_GAP_FORCE));
    // Step 9 (§5.3).
    if gap.opened_timer > 0.0 && len2(gap.flow_force) > len2(gap.smoothed_force) {
        gap.smoothed_force = gap.flow_force;
    } else {
        let t = FORCE_SMOOTHING * dt;
        gap.smoothed_force = [
            lerp(gap.smoothed_force[0], gap.flow_force[0], t),
            lerp(gap.smoothed_force[1], gap.flow_force[1], t),
        ];
    }
    gap.opened_timer -= dt;
    // Step 10 runs on the client: flow particles (`gap-particles.md` §1).
    gap.emission = Some((dt, *emitting));
    *emitting += 1;
    if let Ok(mut stored) = gaps.get_mut(e) {
        // Propagation may have added to this gap's water moved meanwhile.
        let moved = stored.water_moved.max(gap.water_moved);
        *stored = gap;
        stored.water_moved = moved;
    }
}

/// §4.7: reduction from more open gaps covering the same opening, and which
/// ones they are.
fn overlap_reduction(
    e: Entity,
    gaps: &Query<&mut GapState>,
    hulls: &Query<&mut HullState>,
) -> (f32, Vec<Entity>) {
    let mut by = Vec::new();
    let Ok(me) = gaps.get(e) else {
        return (0.0, by);
    };
    let mut reduction = 0.0f32;
    for &h in &me.links {
        let Ok(hull) = hulls.get(h) else { continue };
        for &o in &hull.gaps {
            if o == e {
                continue;
            }
            let Ok(other) = gaps.get(o) else { continue };
            if other.disabled || other.is_room_to_room() != me.is_room_to_room() {
                continue;
            }
            let more_open =
                other.open > me.open || (other.open == me.open && other.creation < me.creation);
            if more_open {
                let (a, b) = (me.rect, other.rect);
                let x0 = a.x.max(b.x);
                let x1 = (a.x + a.w).min(b.x + b.w);
                let y1 = a.y.min(b.y);
                let y0 = a.bottom().max(b.bottom());
                let (w, hgt) = (x1 - x0, y1 - y0);
                if w > 0 && hgt > 0 {
                    let fraction = if me.horizontal {
                        hgt as f32 / a.h as f32
                    } else {
                        w as f32 / a.w as f32
                    };
                    reduction += fraction * other.open;
                    by.push(o);
                }
            }
            if reduction >= 1.0 {
                reduction = 1.0;
                break;
            }
        }
    }
    (reduction, by)
}

/// World y of a sub-local height.
fn world(frames: &SubFrames, sub: usize, y: f32) -> f32 {
    y + frames.world_y(sub)
}

/// §6: only between two hulls.
fn equalize_oxygen(gap: &GapState, frames: &SubFrames, hulls: &mut Query<&mut HullState>, dt: f32) {
    let Ok([mut a, mut b]) = hulls.get_many_mut([gap.links[0], gap.links[1]]) else {
        return;
    };
    if gap.horizontal {
        let s1 = world(frames, a.sub, a.surface + a.heights[a.last()]);
        let s2 = world(frames, b.sub, b.surface + b.heights[0]);
        if s1.max(s2) > world(frames, gap.sub, gap.rect.y as f32) {
            return;
        }
    }
    let (v1, v2) = (a.volume(), b.volume());
    if v1 + v2 <= 0.0 {
        return;
    }
    let share = (a.oxygen + b.oxygen) * v1 / (v1 + v2);
    let limit = OXYGEN_DISTRIBUTION * dt;
    let delta = (share - a.oxygen).clamp(-limit, limit);
    let (o1, o2) = (a.oxygen + delta, b.oxygen - delta);
    a.set_oxygen(o1);
    b.set_oxygen(o2);
}

/// §7: water between two hulls.
fn room_to_room(
    gap: &mut GapState,
    frames: &SubFrames,
    hulls: &mut Query<&mut HullState>,
    dt: f32,
) {
    let (e1, e2) = (gap.links[0], gap.links[1]);
    let Ok([mut a, mut b]) = hulls.get_many_mut([e1, e2]) else {
        return;
    };
    if a.water <= 0.0 && b.water <= 0.0 {
        return;
    }
    // §7.1 in world space: hull 2's values are moved into hull 1's frame.
    let off = frames.world_y(b.sub) - frames.world_y(a.sub);
    let size_mod = gap.size() / 100.0 * gap.open * (1.0 - gap.overlap);
    let ratio = STEP / dt;
    if gap.horizontal {
        let gap_off = frames.world_y(gap.sub) - frames.world_y(a.sub);
        // Particle input (`gap-particles.md` §2.1), in the gap's frame.
        gap.higher_surface = a.surface.max(b.surface + off) - gap_off;
        let top1 = a.surface + a.heights[a.last()];
        let top2 = b.surface + off + b.heights[0];
        let contact = top1.max(top2) > gap.rect.y as f32 - gap.size() + gap_off;
        if contact {
            let forward = a.pressure > b.pressure + off;
            let (src, dst) = if forward {
                (&mut a, &mut b)
            } else {
                (&mut b, &mut a)
            };
            if src.water <= 0.0 {
                return;
            }
            // Particle inputs (`gap-particles.md` §2.1, §13.4): the target
            // is the destination; its surface minus its *last* wave height,
            // in the gap's frame.
            let dst_entity = if forward { e2 } else { e1 };
            gap.flow_target = Some(dst_entity);
            gap.lower_surface = dst.surface - dst.heights[dst.last()]
                + (frames.world_y(dst.sub) - frames.world_y(gap.sub));
            let dp = if forward {
                src.pressure - (dst.pressure + off)
            } else {
                src.pressure + off - dst.pressure
            }
            .max(0.0);
            let mut delta = (dp * ROOM_HORIZONTAL * size_mod * dt).min(src.water.min(src.volume()));
            delta = delta.min(MAX_COMPRESS * dst.volume() - dst.water).max(0.0);
            let (d_new, s_new) = (dst.water + delta, src.water - delta);
            dst.set_water(d_new);
            src.set_water(s_new);
            gap.water_moved += delta;
            if dst.water > dst.volume() {
                // Average in the destination's frame.
                let avg = if forward {
                    (src.pressure - off + dst.pressure) / 2.0
                } else {
                    (src.pressure + off + dst.pressure) / 2.0
                };
                dst.pressure = dst.pressure.max(avg);
            }
            let sign = if forward { 1.0 } else { -1.0 };
            gap.flow_force = [sign * delta * ratio, 0.0];
            // §7.2 step 8.
            if delta > 1.5 && off == 0.0 {
                let avg = (a.surface + b.surface) / 2.0;
                let top = gap.rect.y as f32;
                let last = a.last();
                if a.water < a.volume() / MAX_COMPRESS && a.surface + a.heights[last] < top {
                    let v = (avg - (a.surface + a.heights[last])) * 0.1;
                    a.velocities[last] = v;
                    if last >= 1 {
                        a.velocities[last - 1] = v;
                    }
                }
                if b.water < b.volume() / MAX_COMPRESS && b.surface + b.heights[0] < top {
                    let v = (avg - (b.surface + b.heights[0])) * 0.1;
                    b.velocities[0] = v;
                    if b.velocities.len() > 1 {
                        b.velocities[1] = v;
                    }
                }
            }
        }
    } else if b.pressure + off > a.pressure && b.water > 0.0 {
        // §7.3 up.
        let mut delta = (b.water + 0.05 * b.volume()).min(ROOM_UP * size_mod * dt);
        delta = delta.min(MAX_COMPRESS * a.volume() - a.water).max(0.0);
        let (w1, w2) = (a.water + delta, b.water - delta);
        a.set_water(w1);
        b.set_water(w2);
        gap.water_moved += delta;
        gap.flow_force = [
            0.0,
            (b.pressure + off - a.pressure)
                .min(200.0)
                .min(delta * ratio),
        ];
        gap.flow_target = Some(e1);
        if a.water > a.volume() {
            a.pressure = a.pressure.max((a.pressure + b.pressure + off) / 2.0);
        }
    } else if a.water > 0.0 {
        // §7.3 down: regardless of the lower room's level.
        gap.flow_target = Some(e2);
        let mut delta = a.water.min(ROOM_DOWN * size_mod * dt);
        delta = delta.min(MAX_COMPRESS * b.volume() - b.water).max(0.0);
        let (w1, w2) = (a.water - delta, b.water + delta);
        a.set_water(w1);
        b.set_water(w2);
        gap.water_moved += delta;
        let left = a.column(gap.rect.x as f32);
        let right = a.column((gap.rect.x + gap.rect.w) as f32);
        gap.flow_force = [
            a.heights[left] - a.heights[right],
            (-delta * ratio).clamp(-200.0, 0.0),
        ];
        if b.water > b.volume() {
            b.pressure = b.pressure.max((a.pressure - off + b.pressure) / 2.0);
        }
    }
    // §7.4.
    if gap.open > 0.0 {
        let speed = gap.pressure_speed() * dt;
        if a.water > a.volume() / MAX_COMPRESS && b.water > b.volume() / MAX_COMPRESS {
            let avg = (a.lethal + b.lethal) / 2.0;
            let step = PRESSURE_BUILD_UP * speed;
            let l1 = a.lethal + (avg - a.lethal).clamp(-step, step);
            let l2 = b.lethal + (avg - b.lethal).clamp(-step, step);
            a.set_lethal(l1);
            b.set_lethal(l2);
        } else {
            let (l1, l2) = (
                a.lethal - PRESSURE_DROP * speed,
                b.lethal - PRESSURE_DROP * speed,
            );
            a.set_lethal(l1);
            b.set_lethal(l2);
        }
    }
}

/// §8: water in from outside, then propagation.
fn room_to_outside(
    e: Entity,
    gap: &mut GapState,
    frames: &SubFrames,
    at_damage_depth: bool,
    hulls: &mut Query<&mut HullState>,
    gaps: &mut Query<&mut GapState>,
    dt: f32,
) {
    let origin = gap.links[0];
    let max_flow = gap.outside_amount(dt);
    let ratio = STEP / dt;
    // §8.5: 100 instead of 15 while the gap's submarine is at damage depth
    // (never without a level).
    let build_up = if at_damage_depth {
        DAMAGE_DEPTH_BUILD_UP
    } else {
        PRESSURE_BUILD_UP
    };
    let lethal = {
        let Ok(mut h) = hulls.get_mut(origin) else {
            return;
        };
        let delta = max_flow.min(MAX_COMPRESS * h.volume() - h.water).max(0.0);
        let w = h.water + delta;
        h.set_water(w);
        if h.water > h.volume() {
            h.pressure += OVERPRESSURE_RISE * dt;
        }
        gap.flow_target = Some(origin);
        let gap_off = frames.world_y(gap.sub) - frames.world_y(h.sub);
        let speed = gap.pressure_speed() * dt;
        if gap.horizontal {
            // Particle inputs (`gap-particles.md` §2.1), in the gap's frame.
            gap.higher_surface = h.surface - gap_off;
            gap.lower_surface = gap.rect.y as f32;
            let centre = h.rect.x as f32 + h.rect.w as f32 / 2.0;
            let right = gap.rect.x as f32 > centre;
            gap.flow_force[0] = if right { -delta * ratio } else { delta * ratio };
            let top = gap.rect.y as f32 + gap_off;
            if h.water < h.volume() / MAX_COMPRESS && h.surface < top {
                // §8.3 leak waves.
                let edge = if right { h.last() } else { 0 };
                let middle = (gap.rect.y - gap.rect.h / 2) as f32 + gap_off;
                let v = (middle - (h.surface + h.heights[edge]))
                    * (gap.flow_force[0].abs() / 200.0).min(1.0);
                if v > 0.0 {
                    let other = if right {
                        edge.saturating_sub(1)
                    } else {
                        (edge + 1).min(h.last())
                    };
                    h.velocities[edge] += v * dt;
                    if other != edge {
                        h.velocities[other] += v * dt;
                    }
                }
            } else {
                let l = h.lethal + build_up * speed;
                h.set_lethal(l);
            }
        } else {
            let centre = h.rect.y as f32 - h.rect.h as f32 / 2.0;
            gap.flow_force[1] = if gap.rect.y as f32 + gap_off > centre {
                -delta * ratio
            } else {
                delta * ratio
            };
            if h.water >= h.volume() / MAX_COMPRESS {
                let l = h.lethal + build_up * speed;
                h.set_lethal(l);
            }
        }
        h.lethal
    };
    if lethal > 0.0 {
        propagate(e, origin, max_flow, dt, hulls, gaps);
    }
}

/// §8.4: outside water reaching connected rooms of a hull under lethal
/// pressure.
fn propagate(
    outside_gap: Entity,
    origin: Entity,
    max_flow: f32,
    dt: f32,
    hulls: &mut Query<&mut HullState>,
    gaps: &mut Query<&mut GapState>,
) {
    let Ok(o) = hulls.get(origin) else { return };
    let origin_lethal = o.lethal;
    let list = o.gaps.clone();
    let mut visited = HashSet::from_iter([origin]);
    for g in list {
        if g == outside_gap {
            continue;
        }
        let Ok(gap) = gaps.get(g) else { continue };
        if !gap.is_room_to_room() || gap.open <= 0.0 {
            continue;
        }
        let Some(target) = gap.other_side(origin) else {
            continue;
        };
        visit(
            target,
            g,
            origin,
            max_flow,
            origin_lethal,
            dt,
            &mut visited,
            hulls,
            gaps,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn visit(
    target: Entity,
    through: Entity,
    from: Entity,
    max_flow: f32,
    origin_lethal: f32,
    dt: f32,
    visited: &mut HashSet<Entity>,
    hulls: &mut Query<&mut HullState>,
    gaps: &mut Query<&mut GapState>,
) {
    let Ok(gap) = gaps.get(through) else { return };
    let mut flow = max_flow.min(gap.outside_amount(dt)) * PROPAGATION_DECAY;
    let linked = hulls
        .get(from)
        .map(|h| h.linked.contains(&target))
        .unwrap_or(false);
    if !linked {
        flow *= 0.5;
    }
    flow -= gap.water_moved;
    if flow <= 0.001 {
        return;
    }
    visited.insert(target);
    if let Ok(mut gap) = gaps.get_mut(through) {
        gap.water_moved += flow;
    }
    let next = {
        let Ok(mut h) = hulls.get_mut(target) else {
            return;
        };
        let w = h.water + flow;
        h.set_water(w);
        if h.water > h.volume() {
            let l = h.lethal.max(lerp(h.lethal, origin_lethal, 0.1));
            h.set_lethal(l);
        }
        if h.lethal <= 0.0 || h.water < h.volume() {
            return;
        }
        h.gaps.clone()
    };
    for g in next {
        if g == through {
            continue;
        }
        let Ok(gap) = gaps.get(g) else { continue };
        if !gap.is_room_to_room() || gap.open <= 0.0 {
            continue;
        }
        let Some(hull) = gap.other_side(target) else {
            continue;
        };
        if visited.contains(&hull) {
            continue;
        }
        visit(
            hull,
            g,
            target,
            flow,
            origin_lethal,
            dt,
            visited,
            hulls,
            gaps,
        );
    }
}

/// A hull as the client's particles see it (`particles.md` §5–§7,
/// `gap-particles.md` §2).
#[derive(Debug, Clone, PartialEq)]
pub struct FlowHull {
    /// Game id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Rectangle (sub-local).
    pub rect: Rect,
    /// Simulated surface (sub-local, §2.5).
    pub surface: f32,
    /// Water volume.
    pub water: f32,
    /// Connected gaps in registration order, as indices into
    /// [`FlowView::gaps`].
    pub gaps: Vec<usize>,
    /// Editor-linked hulls, as indices into [`FlowView::hulls`].
    pub linked: Vec<usize>,
}

/// A gap's state after the last tick, for the client's flow particles
/// (`gap-particles.md` §2).
#[derive(Debug, Clone, PartialEq)]
pub struct GapSnapshot {
    /// Game id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: usize,
    /// Rectangle (sub-local).
    pub rect: Rect,
    /// Opening in a vertical wall (flow is horizontal).
    pub horizontal: bool,
    /// `Open` as others read it (0 when disabled).
    pub open: f32,
    /// Linked hulls (0, 1 or 2), as indices into [`FlowView::hulls`].
    pub links: Vec<usize>,
    /// Flow target hull, as an index into [`FlowView::hulls`].
    pub flow_target: Option<usize>,
    /// Flow force of the last run.
    pub flow_force: [f32; 2],
    /// Smoothed flow force.
    pub smoothed_force: [f32; 2],
    /// Opened timer.
    pub opened_timer: f32,
    /// Higher surface (gap-local).
    pub higher_surface: f32,
    /// Lower surface (gap-local).
    pub lower_surface: f32,
    /// This tick's emission point: run dt and position among this tick's
    /// emitting runs.
    pub emission: Option<(f32, u32)>,
    /// Global creation index: unique per gap, unlike the id (runtime gaps
    /// free their ids at once, so two of them can share one).
    pub creation: u32,
    /// Glow phase (§11).
    pub glow_phase: f32,
}

impl GapSnapshot {
    /// True with exactly two links.
    pub fn is_room_to_room(&self) -> bool {
        self.links.len() == 2
    }
}

/// Hulls and gaps after the last tick, in list order, with the submarine
/// frames: what the client's particle system reads each tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlowView {
    /// Hulls in hull-list order.
    pub hulls: Vec<FlowHull>,
    /// Gaps in gap-list order.
    pub gaps: Vec<GapSnapshot>,
    /// World position of each submarine's local origin.
    pub sub_world: Vec<[f32; 2]>,
    /// Hidden position of each submarine (`hull-water.md` §1).
    pub sub_hidden: Vec<[f32; 2]>,
}

/// One unsynced draw: a gap's glow phase at construction (§11).
pub(crate) fn draw_glow_phase(world: &mut bevy_ecs::world::World) -> f32 {
    world
        .get_resource_mut::<Unsynced>()
        .map_or(0.0, |mut rng| random::value(&mut rng.0))
}

/// The glow phases of the loaded gaps, in gap-list (construction) order,
/// right after the unsynced stream exists (§11).
pub(crate) fn draw_loaded_glow_phases(world: &mut bevy_ecs::world::World) {
    let gaps = world.resource::<EntityOrder>().gaps.clone();
    for e in gaps {
        let phase = draw_glow_phase(world);
        if let Some(mut g) = world.get_mut::<GapState>(e) {
            g.glow_phase = phase;
        }
    }
}

/// Identity of a gap constructed at run time (wall breaches, docking): its
/// entity id is taken and freed at once (`submarine-format.md` §4.4; it
/// keeps the number as its id but stays out of the id index), then it
/// draws its glow phase (§11). `None` when the id space is full.
pub(crate) fn runtime_gap_identity(world: &mut bevy_ecs::world::World) -> (Option<EntityId>, f32) {
    let id = {
        let mut ids = world.resource_mut::<super::walls::Ids>();
        match ids.0.take_first_free(1) {
            Ok(id) => {
                ids.0.free(id);
                Some(id)
            }
            Err(e) => {
                tracing::warn!("runtime gap: {e}");
                None
            }
        }
    };
    (id, draw_glow_phase(world))
}

/// Extracts the [`FlowView`] of the world.
pub fn flow_view(world: &bevy_ecs::world::World) -> FlowView {
    let order = world.resource::<EntityOrder>();
    let frames = world.resource::<SubFrames>();
    let id_of = |e: Entity| world.get::<super::GameId>(e).map(|g| g.0);
    let hull_index: abyssal_core::collections::HashMap<Entity, usize> = order
        .hulls
        .iter()
        .filter(|&&e| world.get::<HullState>(e).is_some())
        .enumerate()
        .map(|(i, &e)| (e, i))
        .collect();
    let gap_index: abyssal_core::collections::HashMap<Entity, usize> = order
        .gaps
        .iter()
        .filter(|&&e| world.get::<GapState>(e).is_some())
        .enumerate()
        .map(|(i, &e)| (e, i))
        .collect();
    let hulls = order
        .hulls
        .iter()
        .filter_map(|&e| {
            let h = world.get::<HullState>(e)?;
            Some(FlowHull {
                id: id_of(e)?,
                sub: h.sub,
                rect: h.rect,
                surface: h.surface,
                water: h.water,
                gaps: h
                    .gaps
                    .iter()
                    .filter_map(|g| gap_index.get(g).copied())
                    .collect(),
                linked: h
                    .linked
                    .iter()
                    .filter_map(|l| hull_index.get(l).copied())
                    .collect(),
            })
        })
        .collect();
    let gaps = order
        .gaps
        .iter()
        .filter_map(|&e| {
            let g = world.get::<GapState>(e)?;
            Some(GapSnapshot {
                id: id_of(e)?,
                sub: g.sub,
                rect: g.rect,
                horizontal: g.horizontal,
                open: g.open_value(),
                links: g
                    .links
                    .iter()
                    .filter_map(|l| hull_index.get(l).copied())
                    .collect(),
                flow_target: g.flow_target.and_then(|t| hull_index.get(&t).copied()),
                flow_force: g.flow_force,
                smoothed_force: g.smoothed_force,
                opened_timer: g.opened_timer,
                higher_surface: g.higher_surface,
                lower_surface: g.lower_surface,
                emission: g.emission,
                creation: g.creation,
                glow_phase: g.glow_phase,
            })
        })
        .collect();
    FlowView {
        hulls,
        gaps,
        sub_world: frames.world.clone(),
        sub_hidden: frames.hidden.clone(),
    }
}

/// Moves each submarine's world frame to where its body is after the
/// physics step (`physics.md` §6.5: a sub's world position is its body's
/// position), so world-space readers (sensors, fires, walls, flow) follow a
/// moving sub. Subs without a body keep their loaded position.
pub(crate) fn follow_submarine_bodies(world: &mut bevy_ecs::world::World) {
    let positions: Vec<Option<[f32; 2]>> = match world.get_resource::<super::components::Physics>()
    {
        Some(p) => (0..p.0.submarine_count())
            .map(|i| p.0.submarine_world_position(i))
            .collect(),
        None => return,
    };
    if let Some(mut frames) = world.get_resource_mut::<SubFrames>() {
        for (i, p) in positions.into_iter().enumerate() {
            if let (Some(p), Some(slot)) = (p, frames.world.get_mut(i))
                && *slot != p
            {
                *slot = p;
            }
        }
    }
}

/// Feeds each submarine body's buoyancy with its hulls' current water
/// (`physics.md` §6.4.1: the water as the water simulation leaves it). Runs
/// right before the submarine update of the physics stage.
pub(crate) fn sync_submarine_water(world: &mut bevy_ecs::world::World) {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return;
    };
    let mut sums: Vec<f32> = Vec::new();
    for &e in &order.hulls {
        if let Some(h) = world.get::<HullState>(e) {
            if sums.len() <= h.sub {
                sums.resize(h.sub + 1, 0.0);
            }
            sums[h.sub] += h.water;
        }
    }
    if let Some(mut physics) = world.get_resource_mut::<super::components::Physics>() {
        for (i, w) in sums.into_iter().enumerate() {
            physics.0.set_submarine_water(i, w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hull(rect: Rect, water: f32) -> HullState {
        HullState::from_record(
            &Hull {
                water,
                oxygen: rect.w as f32 * rect.h as f32,
                is_wet_room: false,
                room_name: String::new(),
                ambient_light: [0; 4],
                ballast_flora: None,
                paint: String::new(),
            },
            &rect,
            0,
        )
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn water_setter_rules() {
        let mut h = hull(rect(0, 100, 200, 100), 0.0);
        assert!(!h.update);
        h.set_water(-5.0);
        assert_eq!(h.water, 0.0);
        h.set_water(f32::NAN);
        assert_eq!(h.water, 0.0);
        h.set_water(10_000.0);
        assert_eq!(h.pressure, 50.0);
        assert!(h.update);
        h.set_water(30_000.0);
        assert_eq!(h.water, 21_000.0);
        assert_eq!(h.pressure, 50.0, "not touched above the volume");
        assert_eq!(h.heights.len(), 8, "ceil(200/32) + 1");
    }

    #[test]
    fn loaded_water_starts_at_its_level() {
        let h = hull(rect(0, 100, 200, 100), 10_000.0);
        assert_eq!(h.surface, 50.0);
        assert_eq!(h.draw_surface, 50.0);
        assert_eq!(h.pressure, 50.0);
        assert!(h.update);
    }

    #[test]
    fn wave_column_example() {
        // §3.1: W = 64, surface 50, heights [0, 10, 0].
        let mut h = hull(rect(0, 100, 64, 100), 3200.0);
        assert_eq!(h.surface, 50.0);
        h.heights = vec![0.0, 10.0, 0.0];
        // Easing keeps the surface at 50 (target 50).
        assert!(h.update_before_coupling(STEP));
        assert!((h.velocities[0] - 0.4).abs() < 1e-6);
        assert!((h.velocities[1] + 0.1).abs() < 1e-6);
        assert!((h.velocities[2] - 0.4).abs() < 1e-6);
        h.update_after_coupling(STEP);
        assert!((h.heights[0] - 0.4).abs() < 1e-6);
        assert_eq!(h.heights[1], 10.0);
        assert!((h.heights[2] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn waves_bounce_at_the_top() {
        let mut h = hull(rect(0, 100, 64, 100), 3200.0);
        h.velocities = vec![0.0, 60.0, 0.0];
        h.update_before_coupling(STEP);
        assert_eq!(h.surface + h.heights[1], 100.0);
        // −0.5 × 60 = −30, then the spring and damping terms.
        let expected = -30.0 - 0.01 * 50.0 - 0.02 * -30.0;
        assert!((h.velocities[1] - expected).abs() < 1e-4);
    }

    #[test]
    fn dry_settled_hull_sleeps_and_drops_lethal() {
        let mut h = hull(rect(0, 100, 64, 100), 100.0);
        h.set_water(0.0);
        assert!(h.update);
        h.lethal = 50.0;
        // Draw surface still above bottom + 1 → stays awake a while.
        for _ in 0..600 {
            if h.update_before_coupling(STEP) {
                h.update_after_coupling(STEP);
            }
        }
        assert!(!h.update);
        assert_eq!(h.lethal, 0.0);
    }

    #[test]
    fn hull_lookup_takes_the_first_hull_edges_included() {
        let mut w = bevy_ecs::world::World::new();
        let a = w.spawn_empty().id();
        let b = w.spawn_empty().id();
        let hulls = vec![
            (a, rect(0, 100, 200, 100), [0.0, 0.0]),
            (b, rect(200, 100, 200, 100), [0.0, 0.0]),
        ];
        assert_eq!(find_hull(&hulls, [200.0, 50.0]), Some(a));
        assert_eq!(find_hull(&hulls, [400.0, 0.0]), Some(b));
        assert_eq!(find_hull(&hulls, [401.0, 0.0]), None);
    }
}
