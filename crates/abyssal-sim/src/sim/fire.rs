// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fire sources in hulls: creation, growth, oxygen use, extinguishing,
//! merging and spreading.
//! Rules: `docs/specs/fire.md` (place in the tick: `docs/specs/hull-water.md`
//! §3 step 4, `docs/specs/game-loop.md` §3.1).
//!
//! Fires live in a per-hull [`HullFires`] component and are updated from the
//! hull update (`water::update_hulls`) between oxygen deterioration and the
//! water part, hull by hull, so a fire that spreads into a hull later in the
//! hull list burns in the same tick (§4.1). What a fire does to characters
//! and items is published as [`FireDamageArea`]s, and the renderer reads
//! fires from the snapshot. Burn decals go through a
//! [`super::decals::BurnSink`] (`decals.md` §7.3).

use abyssal_core::random::{self, GameRng};
use bevy_ecs::prelude::{
    Component, Entity, IntoScheduleConfigs, Query, Res, ResMut, Resource, World,
};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::system::SystemParam;

use super::decals::{BurnSink, DecalRegistry, FireDecal, HullBurns, HullDecals, HullGeometry};
use super::water::{GapState, HullState, SubFrames};
use super::{EntityOrder, GameId, PowerNet, TickSet, Unsynced};
use crate::{EntityId, Rect};

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: constants of fire.md §1.1.
/// Real fires a hull accepts; further creations are refused (§3.3).
pub const MAX_FIRES_PER_HULL: usize = 16;
const INITIAL_SIZE: f32 = 10.0;
const CREATION_OFFSET: [f32; 2] = [5.0, -5.0];
const GROW_SPEED: f32 = 20.0;
const MIN_HEIGHT: f32 = 10.0;
const MAX_HEIGHT: f32 = 50.0;
const SETTLE_WIDTH: f32 = 50.0;
const OXYGEN_PER_WIDTH: f32 = 50.0;
const REMOVE_WIDTH: f32 = 1.0;
const SPREAD_INTERVAL: f32 = 5.0;
const SPREAD_PROBABILITY: f32 = 0.15;
const SPREAD_OFFSET: f32 = 20.0;
const MAX_DAMAGE_RANGE: f32 = 250.0;
const FAKE_DAMAGE_RANGE: f32 = 5.0;
const MAX_BURN_WIDTH: f32 = 500.0;
const MIN_FLAME_HEIGHT: f32 = 50.0;
const MAX_FLAME_HEIGHT: f32 = 400.0;
/// Margin of the positional extinguish box (§6.3).
pub const EXTINGUISH_MARGIN: f32 = 100.0;
const DECAL_WIDTH: f32 = 256.0;
/// Maximum size of psychosis fake fires (§11).
pub const PSYCHOSIS_MAX_SIZE: [f32; 2] = [500.0, 500.0];

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// What makes a fire fake (§11).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FakeFire {
    /// Size cap applied after the hull limit.
    pub max_size: [f32; 2],
    /// Created by psychosis: removed when the controlled character's
    /// psychosis ends (§4.1 step 1).
    pub psychosis: bool,
}

/// One fire source (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct FireSource {
    /// Abyssal's own identity (stable while the fire lives; the original
    /// matches fires by list index only).
    pub id: u64,
    /// Top-left corner in the hull's sub-local space (Y up).
    pub position: [f32; 2],
    /// Width ("the size of the fire") and visual height.
    pub size: [f32; 2],
    /// Seconds until the next spread check.
    pub spread_timer: f32,
    /// Character blamed for the damage.
    pub source: Option<EntityId>,
    /// Burns characters in range.
    pub damages_characters: bool,
    /// Runs the `OnFire` effects of items in range.
    pub damages_items: bool,
    /// Set for fake fires.
    pub fake: Option<FakeFire>,
    /// Burn decals this fire keeps alive (they may be gone from the hull,
    /// `decals.md` §5.2), sorted by X.
    pub decals: Vec<FireDecal>,
}

impl FireSource {
    /// A new fire at a sub-local top-left corner with the initial size.
    /// Fake fires damage nothing (psychosis turns damage off, §11).
    pub(crate) fn new(
        id: u64,
        position: [f32; 2],
        fake: Option<FakeFire>,
        source: Option<EntityId>,
    ) -> Self {
        Self {
            id,
            position,
            size: [INITIAL_SIZE; 2],
            spread_timer: 0.0,
            source,
            damages_characters: fake.is_none(),
            damages_items: fake.is_none(),
            fake,
            decals: Vec::new(),
        }
    }

    /// Left edge.
    pub fn left(&self) -> f32 {
        self.position[0]
    }

    /// Right edge.
    pub fn right(&self) -> f32 {
        self.position[0] + self.size[0]
    }

    /// Top of the fire.
    pub fn top(&self) -> f32 {
        self.position[1]
    }

    /// Bottom of the flames.
    pub fn base(&self) -> f32 {
        self.position[1] - self.size[1]
    }

    /// Vertical reach above the top: clamp(3 w, 50, 400).
    pub fn flame_height(&self) -> f32 {
        (3.0 * self.size[0]).clamp(MIN_FLAME_HEIGHT, MAX_FLAME_HEIGHT)
    }

    /// Horizontal damage margin: min(10 √w, 250), 5 for fake fires.
    pub fn damage_range(&self) -> f32 {
        if self.fake.is_some() {
            FAKE_DAMAGE_RANGE
        } else {
            (10.0 * self.size[0].sqrt()).min(MAX_DAMAGE_RANGE)
        }
    }

    /// Position setter: ignores NaN and infinities (§2).
    pub fn set_position(&mut self, position: [f32; 2]) {
        if position.iter().all(|v| v.is_finite()) {
            self.position = position;
        }
    }

    /// Size setter (§2): keeps the fire centred horizontally, then applies
    /// the size limit of the hull rect.
    pub fn set_size(&mut self, size: [f32; 2], hull: &Rect) {
        if size == self.size {
            return;
        }
        self.position[0] -= (size[0] - self.size[0]) / 2.0;
        self.size = size;
        self.limit(hull);
    }

    /// §4.3 in the hull's local rect. No lower bound on the width.
    fn limit(&mut self, r: &Rect) {
        let (x0, y0, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        self.position[0] = self.position[0].max(x0);
        self.position[1] = self.position[1].min(y0);
        self.size[0] = self.size[0].min(w - (self.position[0] - x0));
        self.size[1] = self.size[1].min(h - (y0 - self.position[1]));
        if let Some(fake) = self.fake {
            self.size[0] = self.size[0].min(fake.max_size[0]);
            self.size[1] = self.size[1].min(fake.max_size[1]);
        }
    }

    /// The range box of §6.3 / §9.1 in local space, edges inclusive.
    pub fn in_range_box(&self, p: [f32; 2], margin: f32, hull_top: f32) -> bool {
        p[0] >= self.left() - margin
            && p[0] <= self.right() + margin
            && p[1] >= self.base()
            && p[1] <= hull_top.max(self.top() + self.flame_height())
    }

    /// §6 common rule; `amount` is already multiplied by dt. Returns true
    /// when the fire is now under 1 px wide (removal needs authority).
    fn extinguish(&mut self, amount: f32, hull: &mut HullState) -> bool {
        let a = amount.min(self.size[0]);
        self.position[0] += a / 2.0;
        self.size[0] -= a;
        // The amount is a length subtracted from an area: the original's
        // unit mismatch, kept (§6).
        let water = hull.water - a;
        hull.set_water(water);
        self.size[0] < REMOVE_WIDTH
    }
}

/// The fires of one hull (§3.3).
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct HullFires {
    /// Real fires in creation order (at most 16).
    pub real: Vec<FireSource>,
    /// Fake (psychosis) fires in creation order.
    pub fake: Vec<FireSource>,
}

/// Steam events kept for a client that does not take them.
const STEAM_LIMIT: usize = 256;

/// A fire that water or a tool puts out gives off steam (§14.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireSteam {
    /// Left edge and top of the fire (world px for water, see `by_tool`).
    pub position: [f32; 2],
    /// Its width and height before this tick's loss.
    pub size: [f32; 2],
    /// The hull it burns in.
    pub hull: Entity,
    /// Upper bound of the number of puffs.
    pub count: f32,
    /// A tool or an effect puts it out, not water: the puffs come from
    /// anywhere in the fire. `position` is then in the submarine's frame
    /// but shown as a world position.
    // Matches original behaviour: the quirk of §14.2.
    pub by_tool: bool,
}

/// Matches original behaviour: at most this many puffs per tick from water.
const WATER_STEAM: f32 = 10.0;

/// What a [`FireDamageArea`] reaches.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FireReach {
    /// Characters with a hull, not dead, inside the box and within
    /// `path_limit` path distance (§9.4) of the fire's world position get
    /// `burn_per_second × dt` burn split over their visible limbs, and their
    /// `OnFire` effects run with dt (§9.1).
    Characters {
        /// Maximum path distance: w + R + flame height.
        path_limit: f32,
        /// Total burn per second: √min(w, 500).
        burn_per_second: f32,
    },
    /// Items whose hull is the fire's, not fire-proof (nor a container up
    /// the chain), with condition > 0, inside the box, run their `OnFire`
    /// effects with dt (§9.2).
    Items,
}

/// One fire's reach during one tick, for the character and item systems
/// that do not exist yet (§9.1, §9.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireDamageArea {
    /// The fire.
    pub fire: u64,
    /// The fire's hull.
    pub hull: Entity,
    /// Box minimum (sub-local x, y), inclusive.
    pub min: [f32; 2],
    /// Box maximum (sub-local x, y), inclusive.
    pub max: [f32; 2],
    /// The fire's world top-left corner (path distance start).
    pub origin: [f32; 2],
    /// dt to apply.
    pub dt: f32,
    /// Character blamed for the damage.
    pub source: Option<EntityId>,
    /// What is reached.
    pub reach: FireReach,
}

/// Fire settings and per-tick output shared by the fire code.
#[derive(Resource, Debug)]
pub struct Fires {
    /// This machine has authority (single player or server): only then do
    /// fires go out under 1 px, items burn and new fires start without a
    /// network message.
    pub authority: bool,
    /// Psychosis strength of the locally controlled character (0 without
    /// one); fake psychosis fires are removed while it is ≤ 0 (§4.1).
    pub local_psychosis: f32,
    /// Damage areas published in this tick's hull update.
    pub damage: Vec<FireDamageArea>,
    /// Steam for the client (§14.2), oldest first.
    pub steam: Vec<FireSteam>,
    next_id: u64,
}

impl Default for Fires {
    fn default() -> Self {
        Self {
            authority: true,
            local_psychosis: 0.0,
            damage: Vec::new(),
            steam: Vec::new(),
            next_id: 1,
        }
    }
}

impl Fires {
    fn steam(&mut self, s: FireSteam) {
        if self.steam.len() >= STEAM_LIMIT {
            self.steam.remove(0);
        }
        self.steam.push(s);
    }

    /// Steam of a fire that a tool or an effect shrinks by `amount` per
    /// second (§14.2).
    fn tool_steam(&mut self, f: &FireSource, hull: Entity, amount: f32) {
        self.steam(FireSteam {
            position: f.position,
            size: f.size,
            hull,
            count: amount.max(0.0).sqrt(),
            by_tool: true,
        });
    }

    pub(crate) fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
}

/// A request to start a fire (§3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireStart {
    /// World point.
    pub point: [f32; 2],
    /// Hull tried first.
    pub hint: Option<Entity>,
    /// Size applied with the size setter after creation (status effects:
    /// (S, 10); scripted events: (S, S)).
    pub size: Option<[f32; 2]>,
    /// Character blamed for the damage.
    pub source: Option<EntityId>,
    /// Makes the fire fake.
    pub fake: Option<FakeFire>,
    /// Comes from the network (or counts as such): allowed without
    /// authority.
    pub from_network: bool,
}

impl FireStart {
    /// A plain real fire at a world point.
    pub fn at(point: [f32; 2]) -> Self {
        Self {
            point,
            hint: None,
            size: None,
            source: None,
            fake: None,
            from_network: false,
        }
    }
}

/// Read-only state of one fire after a tick.
#[derive(Debug, Clone, PartialEq)]
pub struct FireSnapshot {
    /// Fire identity.
    pub id: u64,
    /// Game id of its hull.
    pub hull: EntityId,
    /// World top-left corner (Y up).
    pub position: [f32; 2],
    /// Width and height.
    pub size: [f32; 2],
    /// Fake (psychosis) fire; drawn like a real one.
    pub fake: bool,
}

/// A hull as fire creation sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HullGeom {
    entity: Entity,
    rect: Rect,
    /// World offset of the hull's submarine.
    origin: [f32; 2],
    /// Simulated surface (sub-local).
    surface: f32,
}

impl HullGeom {
    fn of(entity: Entity, h: &HullState, frames: &SubFrames) -> Self {
        Self {
            entity,
            rect: h.rect,
            origin: origin(frames, h.sub),
            surface: h.surface,
        }
    }

    /// World rect contains the point, edges included.
    fn contains(&self, p: [f32; 2]) -> bool {
        let x = self.rect.x as f32 + self.origin[0];
        let y = self.rect.y as f32 + self.origin[1];
        x <= p[0] && p[0] <= x + self.rect.w as f32 && y - self.rect.h as f32 <= p[1] && p[1] <= y
    }

    fn world_surface(&self) -> f32 {
        self.surface + self.origin[1]
    }

    fn world_left(&self) -> f32 {
        self.rect.x as f32 + self.origin[0]
    }

    fn world_right(&self) -> f32 {
        self.world_left() + self.rect.w as f32
    }

    fn world_top(&self) -> f32 {
        self.rect.y as f32 + self.origin[1]
    }

    fn world_bottom(&self) -> f32 {
        self.world_top() - self.rect.h as f32
    }

    fn world_centre(&self) -> [f32; 2] {
        [
            self.world_left() + self.rect.w as f32 / 2.0,
            self.world_top() - self.rect.h as f32 / 2.0,
        ]
    }

    fn local(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0] - self.origin[0], p[1] - self.origin[1]]
    }
}

fn origin(frames: &SubFrames, sub: usize) -> [f32; 2] {
    frames.world.get(sub).copied().unwrap_or([0.0; 2])
}

/// §3.1 step 1 hull lookup: the hint first, then the first hull in list
/// order whose world rect contains the point.
///
/// The original's general lookup walks entity grids, whose cell order only
/// matters for overlapping hulls (UNVERIFIED there); hull-list order is
/// used instead, as for items (`pumps-vents-oxygen.md` §2.1).
fn locate(table: &[HullGeom], hint: Option<Entity>, p: [f32; 2]) -> Option<HullGeom> {
    if let Some(h) = hint.and_then(|h| table.iter().find(|g| g.entity == h))
        && h.contains(p)
    {
        return Some(*h);
    }
    table.iter().find(|g| g.contains(p)).copied()
}

/// §3.3: fake fires always, real fires up to 16.
fn admit(lists: &mut HullFires, fire: FireSource) -> bool {
    if fire.fake.is_some() {
        lists.fake.push(fire);
        true
    } else if lists.real.len() >= MAX_FIRES_PER_HULL {
        false
    } else {
        lists.real.push(fire);
        true
    }
}

/// What the first part of a fire's update decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Put out by water (§4.2 step 4); nothing else runs.
    Removed,
    /// Still burning; `spread` when the spread check is due.
    Alive { spread: bool },
}

/// Where a fire burns.
#[derive(Debug, Clone, Copy)]
struct Site {
    hull: Entity,
    origin: [f32; 2],
}

/// §4.2 steps 1–10 (the spread itself is done by the caller).
fn update_first(
    f: &mut FireSource,
    hull: &mut HullState,
    site: Site,
    dt: f32,
    control: &mut Fires,
) -> Phase {
    // Step 1.
    let volume = hull.volume();
    let oxygen = if volume <= 0.0 {
        100.0
    } else {
        hull.oxygen / volume * 100.0
    };
    let g = (oxygen / 10.0 - 1.0).min(1.0);
    let w = f.size[0];
    // Steps 2–3.
    if f.damages_characters && w > 0.0 {
        let r = f.damage_range();
        let flame = f.flame_height();
        control.damage.push(FireDamageArea {
            fire: f.id,
            hull: site.hull,
            min: [f.left() - r, f.base()],
            max: [f.right() + r, hull.top().max(f.top() + flame)],
            origin: [f.left() + site.origin[0], f.top() + site.origin[1]],
            dt,
            source: f.source,
            reach: FireReach::Characters {
                path_limit: w + r + flame,
                burn_per_second: w.min(MAX_BURN_WIDTH).sqrt(),
            },
        });
    }
    if f.damages_items && w > 0.0 && control.authority {
        let r = 10.0 * w.sqrt();
        control.damage.push(FireDamageArea {
            fire: f.id,
            hull: site.hull,
            min: [f.left() - r, f.base()],
            max: [f.right() + r, hull.top()],
            origin: [f.left() + site.origin[0], f.top() + site.origin[1]],
            dt,
            source: f.source,
            reach: FireReach::Items,
        });
    }
    // Step 4 (§6.1), with the simulated surface of the previous tick.
    if hull.water > 0.0 {
        let a = (hull.surface - f.base()) * dt;
        if a >= 0.0 {
            let origin = site.origin;
            control.steam(FireSteam {
                position: [f.position[0] + origin[0], f.position[1] + origin[1]],
                size: f.size,
                hull: site.hull,
                count: (a * 100.0).min(WATER_STEAM),
                by_tool: false,
            });
            if f.extinguish(a, hull) && control.authority {
                return Phase::Removed;
            }
        }
    }
    let real = f.fake.is_none();
    // Step 5 (§5).
    if real {
        let o = hull.oxygen - f.size[0] * OXYGEN_PER_WIDTH * dt;
        hull.set_oxygen(o);
    }
    // Step 6: real fires stay centred while they grow.
    if real {
        f.position[0] -= GROW_SPEED * g * 0.5 * dt;
    }
    // Step 7.
    f.size[0] += GROW_SPEED * g * dt;
    f.size[1] = (f.size[1] + GROW_SPEED * g * dt).clamp(MIN_HEIGHT, MAX_HEIGHT);
    // Step 8.
    if f.size[0] > SETTLE_WIDTH {
        f.position[1] = lerp(f.position[1], hull.bottom() + f.size[1], dt);
    }
    // Step 9.
    f.limit(&hull.rect);
    // Step 10: fake fires have spread probability 0 and skip it entirely.
    let mut spread = false;
    if real {
        f.spread_timer -= dt;
        if f.spread_timer <= 0.0 {
            spread = true;
            f.spread_timer = SPREAD_INTERVAL;
        }
    }
    Phase::Alive { spread }
}

/// §4.2 steps 11–13; true when the fire goes out. A fire that goes out
/// stops the fade-in of its burn decals (`decals.md` §7.3).
fn update_last(f: &mut FireSource, decals: &mut dyn BurnSink, authority: bool) -> bool {
    if f.fake.is_none() {
        // Step 11: a client's decal creation returns nothing.
        if authority {
            burn_decal(f, decals);
        }
        // Every decal of the fire keeps fading in, then stays.
        for d in &f.decals {
            decals.refresh(d.id);
        }
    }
    // Step 13.
    let out = f.size[0] < REMOVE_WIDTH && authority;
    if out {
        for d in &f.decals {
            decals.stop_fade_in(d.id);
        }
    }
    out
}

/// §10: at most one decal per tick; nothing when the hull is full.
fn burn_decal(f: &mut FireSource, decals: &mut dyn BurnSink) {
    if f.size[0] <= DECAL_WIDTH {
        return;
    }
    let (front, at) = match (f.decals.first(), f.decals.last()) {
        // Y up: top + h/2 lies above the fire's top (as in the original).
        (None, _) | (_, None) => (
            false,
            [f.left() + f.size[0] / 2.0, f.top() + f.size[1] / 2.0],
        ),
        (Some(first), _) if f.left() < first.x - DECAL_WIDTH => (true, [f.left(), f.top()]),
        (_, Some(last)) if f.right() > last.x + DECAL_WIDTH => (false, [f.right(), f.top()]),
        _ => return,
    };
    let Some(d) = decals.burn(at) else {
        return;
    };
    if front {
        f.decals.insert(0, d);
    } else {
        f.decals.push(d);
    }
}

/// §7: overlapping fires of one list merge; the older (lower index) fire
/// survives. The index arithmetic is reproduced exactly because it decides
/// the survivor and the list order sent to clients. Returns the burn
/// decals of the absorbed fires (their fade-in stops, `decals.md` §7.3).
fn merge(list: &mut Vec<FireSource>) -> Vec<u64> {
    let mut absorbed_decals = Vec::new();
    let mut i = list.len() as isize - 1;
    while i >= 0 {
        let mut j = i - 1;
        while j >= 0 {
            i = i.min(list.len() as isize - 1);
            j = j.min(i - 1);
            if j < 0 {
                break;
            }
            let (a, b) = (&list[i as usize], &list[j as usize]);
            if !(a.left() > b.right() || a.right() < b.left()) {
                let absorbed = list.remove(i as usize);
                let keep = &mut list[j as usize];
                let left = keep.left().min(absorbed.left());
                let right = keep.right().max(absorbed.right());
                keep.position[0] = left;
                keep.size[0] = right - left;
                if keep.fake.is_none() {
                    absorbed_decals.extend(absorbed.decals.iter().map(|d| d.id));
                    keep.decals.extend(absorbed.decals);
                    keep.decals.sort_by(|p, q| p.x.total_cmp(&q.x));
                }
            }
            j -= 1;
        }
        i -= 1;
    }
    absorbed_decals
}

/// A gap as spreading sees it.
#[derive(Debug, Clone, PartialEq)]
struct GapView {
    rect: Rect,
    /// World offset of the gap's submarine.
    origin: [f32; 2],
    horizontal: bool,
    /// `Open` as others read it (0 when disabled).
    open: f32,
    links: Vec<Entity>,
}

/// XNA-style clamp (upper bound first): never panics when the bounds are
/// reversed, unlike `f32::clamp`.
fn clamp_loose(v: f32, lo: f32, hi: f32) -> f32 {
    let v = if v > hi { hi } else { v };
    if v < lo { lo } else { v }
}

/// §8: the spawn points (world) and hint hulls of one spread check, in gap
/// order. One unsynced draw per open room-to-room gap, before the other
/// checks.
fn spread_points(
    f: &FireSource,
    this: &HullGeom,
    gaps: &[GapView],
    hull_of: &dyn Fn(Entity) -> Option<HullGeom>,
    rng: &mut impl GameRng,
) -> Vec<([f32; 2], Entity)> {
    let mut out = Vec::new();
    let o = this.origin;
    let (left, right) = (f.left() + o[0], f.right() + o[0]);
    let (top, base) = (f.top() + o[1], f.base() + o[1]);
    let flame = f.flame_height();
    for gap in gaps {
        // Step 1.
        if gap.links.len() != 2 || gap.open <= 0.0 {
            continue;
        }
        // Step 2.
        if random::range_f32(rng, 0.0, 1.0) > SPREAD_PROBABILITY {
            continue;
        }
        // Step 3.
        let Some(&other_e) = gap.links.iter().find(|&&h| h != this.entity) else {
            continue;
        };
        let Some(other) = hull_of(other_e) else {
            continue;
        };
        // Step 4, in world space (the same as local within one submarine).
        let gx0 = gap.rect.x as f32 + gap.origin[0];
        let gx1 = gx0 + gap.rect.w as f32;
        let gtop = gap.rect.y as f32 + gap.origin[1];
        let gbottom = gtop - gap.rect.h as f32;
        if left > gx1 || right < gx0 || top + flame < gbottom || base > gtop {
            continue;
        }
        // Step 5.
        let centre = [
            gx0 + gap.rect.w as f32 / 2.0,
            gtop - gap.rect.h as f32 / 2.0,
        ];
        let (oc, tc) = (other.world_centre(), this.world_centre());
        let point = if gap.horizontal {
            let x = if oc[0] < tc[0] {
                other.world_right() - SPREAD_OFFSET
            } else if oc[0] > tc[0] {
                other.world_left() + SPREAD_OFFSET
            } else {
                centre[0]
            };
            [x, centre[1]]
        } else {
            // Matches original behaviour: the gap's world X is clamped to
            // the fire's local span (§8 step 5).
            let x = clamp_loose(centre[0], f.left(), f.right());
            let y = if oc[1] > tc[1] {
                other.world_bottom() + SPREAD_OFFSET
            } else if oc[1] < tc[1] {
                other.world_top() - SPREAD_OFFSET
            } else {
                centre[1]
            };
            [x, y]
        };
        out.push((point, other_e));
    }
    out
}

/// The fire part of the hull update, borrowed by `water::update_hulls`.
#[derive(SystemParam)]
pub struct FireParams<'w, 's> {
    frames: Res<'w, SubFrames>,
    rng: ResMut<'w, Unsynced>,
    fires: Query<'w, 's, &'static mut HullFires>,
    control: ResMut<'w, Fires>,
    decals: Query<'w, 's, &'static mut HullDecals>,
    registry: Option<Res<'w, DecalRegistry>>,
}

/// A sink for hulls without decals: nothing is created or changed.
struct NoDecals;

impl BurnSink for NoDecals {
    fn burn(&mut self, _: [f32; 2]) -> Option<FireDecal> {
        None
    }
    fn refresh(&mut self, _: u64) {}
    fn stop_fade_in(&mut self, _: u64) {}
}

impl FireParams<'_, '_> {
    /// Runs `f` with the burn decal sink of a hull (`decals.md` §7.3).
    fn with_decals<R>(
        &mut self,
        site: Site,
        rect: Rect,
        f: impl FnOnce(&mut dyn BurnSink) -> R,
    ) -> R {
        match (self.registry.as_deref(), self.decals.get_mut(site.hull)) {
            (Some(reg), Ok(mut decals)) => {
                let mut sink = HullBurns {
                    decals: &mut decals,
                    prefabs: &reg.prefabs,
                    hull: HullGeometry {
                        rect,
                        origin: site.origin,
                    },
                    rng: &mut self.rng.0,
                };
                f(&mut sink)
            }
            _ => f(&mut NoDecals),
        }
    }

    /// Clears last tick's damage areas.
    pub(crate) fn begin_tick(&mut self) {
        self.control.damage.clear();
    }

    /// §4.1 for one hull: fake fires (purge, update, merge), then real
    /// fires (update, merge).
    pub(crate) fn update_hull(
        &mut self,
        e: Entity,
        dt: f32,
        order: &EntityOrder,
        hulls: &mut Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) {
        // Taken out while the hull burns; a fire spreading back into this
        // hull lands in `lists`.
        let mut lists = match self.fires.get_mut(e) {
            Ok(mut f) if !f.real.is_empty() || !f.fake.is_empty() => std::mem::take(&mut *f),
            _ => return,
        };
        let Ok(sub) = hulls.get(e).map(|h| h.sub) else {
            if let Ok(mut f) = self.fires.get_mut(e) {
                *f = lists;
            }
            return;
        };
        let site = Site {
            hull: e,
            origin: origin(&self.frames, sub),
        };
        if !lists.fake.is_empty() {
            if self.control.local_psychosis <= 0.0 {
                lists.fake.retain(|f| !f.fake.is_some_and(|k| k.psychosis));
            }
            self.update_list(&mut lists, true, site, dt, order, hulls, gaps);
            merge(&mut lists.fake);
        }
        self.update_list(&mut lists, false, site, dt, order, hulls, gaps);
        let absorbed = merge(&mut lists.real);
        if !absorbed.is_empty() {
            let rect = hulls.get(e).map(|h| h.rect).unwrap_or_default();
            self.with_decals(site, rect, |sink| {
                for id in absorbed {
                    sink.stop_fade_in(id);
                }
            });
        }
        if let Ok(mut f) = self.fires.get_mut(e) {
            // Fires spread into this hull by itself were pushed to `lists`.
            *f = lists;
        }
    }

    /// §4.2 for one list, from the last index to the first.
    #[allow(clippy::too_many_arguments)]
    fn update_list(
        &mut self,
        lists: &mut HullFires,
        fake: bool,
        site: Site,
        dt: f32,
        order: &EntityOrder,
        hulls: &mut Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) {
        let mut i = if fake {
            lists.fake.len()
        } else {
            lists.real.len()
        };
        while i > 0 {
            i -= 1;
            let phase = {
                let Ok(mut hull) = hulls.get_mut(site.hull) else {
                    return;
                };
                let list = if fake {
                    &mut lists.fake
                } else {
                    &mut lists.real
                };
                update_first(&mut list[i], &mut hull, site, dt, &mut self.control)
            };
            let rect = hulls.get(site.hull).map(|h| h.rect).unwrap_or_default();
            match phase {
                Phase::Removed => {
                    let list = if fake {
                        &mut lists.fake
                    } else {
                        &mut lists.real
                    };
                    let gone = list.remove(i);
                    self.with_decals(site, rect, |sink| {
                        for d in &gone.decals {
                            sink.stop_fade_in(d.id);
                        }
                    });
                    continue;
                }
                Phase::Alive { spread: true } => {
                    let fire = if fake { &lists.fake[i] } else { &lists.real[i] }.clone();
                    self.spread(&fire, site, lists, order, hulls, gaps);
                }
                Phase::Alive { spread: false } => {}
            }
            let list = if fake {
                &mut lists.fake
            } else {
                &mut lists.real
            };
            let authority = self.control.authority;
            if self.with_decals(site, rect, |sink| {
                update_last(&mut list[i], sink, authority)
            }) {
                list.remove(i);
            }
        }
    }

    /// §8 for one fire: draws, then creates the new fires in gap order.
    fn spread(
        &mut self,
        fire: &FireSource,
        site: Site,
        lists: &mut HullFires,
        order: &EntityOrder,
        hulls: &Query<&mut HullState>,
        gaps: &Query<&GapState>,
    ) {
        let Ok(hull) = hulls.get(site.hull) else {
            return;
        };
        let this = HullGeom::of(site.hull, hull, &self.frames);
        let views: Vec<GapView> = hull
            .gaps
            .iter()
            .filter_map(|&g| gaps.get(g).ok())
            .map(|g| GapView {
                rect: g.rect,
                origin: origin(&self.frames, g.sub),
                horizontal: g.horizontal,
                open: g.open_value(),
                links: g.links.clone(),
            })
            .collect();
        let frames = &self.frames;
        let hull_of = |h: Entity| hulls.get(h).ok().map(|s| HullGeom::of(h, s, frames));
        let points = spread_points(fire, &this, &views, &hull_of, &mut self.rng.0);
        if points.is_empty() {
            return;
        }
        // §3.1 step 2: without authority a non-network creation does
        // nothing (the draws above are still made).
        if !self.control.authority {
            return;
        }
        for (point, hint) in points {
            let table: Vec<HullGeom> = order
                .hulls
                .iter()
                .filter_map(|&h| hulls.get(h).ok().map(|s| HullGeom::of(h, s, frames)))
                .collect();
            let Some(geom) = locate(&table, Some(hint), point) else {
                continue;
            };
            if point[1] < geom.world_surface() {
                continue;
            }
            let local = geom.local([point[0] + CREATION_OFFSET[0], point[1] + CREATION_OFFSET[1]]);
            let new = FireSource::new(self.control.next_id(), local, None, None);
            if geom.entity == site.hull {
                admit(lists, new);
            } else if let Ok(mut target) = self.fires.get_mut(geom.entity) {
                admit(&mut target, new);
            }
        }
    }
}

/// Hulls in list order as fire creation sees them.
fn world_table(world: &World) -> Vec<HullGeom> {
    let (Some(order), Some(frames)) = (
        world.get_resource::<EntityOrder>(),
        world.get_resource::<SubFrames>(),
    ) else {
        return Vec::new();
    };
    order
        .hulls
        .iter()
        .filter_map(|&e| {
            world
                .get::<HullState>(e)
                .map(|h| HullGeom::of(e, h, frames))
        })
        .collect()
}

/// §3.1: starts a fire at a world point; returns its id, or `None` when no
/// hull is there, the point is under water, this machine may not start it,
/// or the hull refused it (cap of 16).
pub fn start_fire(world: &mut World, start: &FireStart) -> Option<u64> {
    let table = world_table(world);
    let geom = locate(&table, start.hint, start.point)?;
    if start.point[1] < geom.world_surface() {
        return None;
    }
    let mut control = world.get_resource_mut::<Fires>()?;
    if !control.authority && !start.from_network {
        return None;
    }
    let id = control.next_id();
    let p = start.point;
    let local = geom.local([p[0] + CREATION_OFFSET[0], p[1] + CREATION_OFFSET[1]]);
    let mut fire = FireSource::new(id, local, start.fake, start.source);
    if let Some(size) = start.size {
        fire.set_size(size, &geom.rect);
    }
    let mut lists = world.get_mut::<HullFires>(geom.entity)?;
    admit(&mut lists, fire).then_some(id)
}

/// §6.2 tool extinguishing: every real and fake fire whose range box
/// (margin 100) contains one of the world sample points is extinguished
/// once with `amount_per_second × dt`. The sample points come from the
/// tool's ray (repair tool spec). Returns how many fires were hit.
pub fn extinguish_at(
    world: &mut World,
    points: &[[f32; 2]],
    hint: Option<Entity>,
    amount_per_second: f32,
) -> usize {
    extinguish_real_at(world, points, hint, amount_per_second).0
}

/// [`extinguish_at`], also telling how many of the fires were real.
pub fn extinguish_real_at(
    world: &mut World,
    points: &[[f32; 2]],
    hint: Option<Entity>,
    amount_per_second: f32,
) -> (usize, usize) {
    let table = world_table(world);
    let mut hits: Vec<(Entity, u64)> = Vec::new();
    for &p in points {
        let Some(g) = locate(&table, hint, p) else {
            continue;
        };
        let Some(lists) = world.get::<HullFires>(g.entity) else {
            continue;
        };
        let local = g.local(p);
        let top = g.rect.y as f32;
        for f in lists.real.iter().chain(&lists.fake) {
            if f.in_range_box(local, EXTINGUISH_MARGIN, top) && !hits.contains(&(g.entity, f.id)) {
                hits.push((g.entity, f.id));
            }
        }
    }
    let authority = world.get_resource::<Fires>().is_none_or(|c| c.authority);
    let amount = amount_per_second * STEP;
    let mut query = world.query::<(&mut HullState, &mut HullFires)>();
    let mut gone: Vec<(Entity, Vec<u64>)> = Vec::new();
    let mut steaming: Vec<(Entity, FireSource)> = Vec::new();
    let mut real = 0;
    for &(e, id) in &hits {
        let Ok((mut hull, mut lists)) = query.get_mut(world, e) else {
            continue;
        };
        let lists = &mut *lists;
        for (fake, list) in [&mut lists.real, &mut lists.fake].into_iter().enumerate() {
            let Some(i) = list.iter().position(|f| f.id == id) else {
                continue;
            };
            real += usize::from(fake == 0);
            steaming.push((e, list[i].clone()));
            if list[i].extinguish(amount, &mut hull) && authority {
                let f = list.remove(i);
                gone.push((e, f.decals.iter().map(|d| d.id).collect()));
            }
        }
    }
    if let Some(mut fires) = world.get_resource_mut::<Fires>() {
        for (e, f) in &steaming {
            fires.tool_steam(f, *e, amount_per_second);
        }
    }
    // A removed fire stops the fade-in of its burn decals (`decals.md` §7.3).
    for (e, ids) in gone {
        super::decals::stop_fade_in(world, e, &ids);
    }
    (hits.len(), real)
}

/// §6.2 psychosis fake floods: every fake fire of every hull is
/// extinguished with `amount_per_second × dt`.
pub fn extinguish_fake_fires(world: &mut World, amount_per_second: f32) {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return;
    };
    let hulls = order.hulls.clone();
    let authority = world.get_resource::<Fires>().is_none_or(|c| c.authority);
    let amount = amount_per_second * STEP;
    let mut steaming: Vec<(Entity, FireSource)> = Vec::new();
    let mut query = world.query::<(&mut HullState, &mut HullFires)>();
    for e in hulls {
        let Ok((mut hull, mut lists)) = query.get_mut(world, e) else {
            continue;
        };
        let mut i = lists.fake.len();
        while i > 0 {
            i -= 1;
            steaming.push((e, lists.fake[i].clone()));
            if lists.fake[i].extinguish(amount, &mut hull) && authority {
                lists.fake.remove(i);
            }
        }
    }
    if let Some(mut fires) = world.get_resource_mut::<Fires>() {
        for (e, f) in &steaming {
            fires.tool_steam(f, *e, amount_per_second);
        }
    }
}

/// Fires in hull-list order, real then fake per hull, in world space.
pub fn snapshot(world: &World) -> Vec<FireSnapshot> {
    let (Some(order), Some(frames)) = (
        world.get_resource::<EntityOrder>(),
        world.get_resource::<SubFrames>(),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &e in &order.hulls {
        let (Some(lists), Some(hull), Some(id)) = (
            world.get::<HullFires>(e),
            world.get::<HullState>(e),
            world.get::<GameId>(e),
        ) else {
            continue;
        };
        let o = origin(frames, hull.sub);
        for f in lists.real.iter().chain(&lists.fake) {
            out.push(FireSnapshot {
                id: f.id,
                hull: id.0,
                position: [f.position[0] + o[0], f.position[1] + o[1]],
                size: f.size,
                fake: f.fake.is_some(),
            });
        }
    }
    out
}

/// Adds the fire component to every hull and the [`Fires`] resource.
pub fn build(world: &mut World) {
    world.insert_resource(Fires::default());
    let hulls = world
        .get_resource::<EntityOrder>()
        .map(|o| o.hulls.clone())
        .unwrap_or_default();
    for e in hulls {
        if let Ok(mut entity) = world.get_entity_mut(e) {
            entity.insert(HullFires::default());
        }
    }
}

/// Adds the fire systems that run outside the hull update.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(start_requested_fires.in_set(TickSet::SpawnQueue));
}

/// Junction box and relay overvoltage fires (`power.md` §7.3 step 6,
/// `fire.md` §3.2): size 10 at the item, no hint. The original starts them
/// inside the item's update; nothing later in the item stage reads hull
/// fires yet, so starting them right after the stage is the same.
fn start_requested_fires(world: &mut World) {
    let requests = match world.get_resource_mut::<PowerNet>() {
        Some(mut net) if !net.fires.is_empty() => std::mem::take(&mut net.fires),
        _ => return,
    };
    let frames = world
        .get_resource::<SubFrames>()
        .cloned()
        .unwrap_or_default();
    for r in requests {
        let o = origin(&frames, r.sub);
        let point = [r.position[0] + o[0], r.position[1] + o[1]];
        if start_fire(world, &FireStart::at(point)).is_none() {
            tracing::debug!(
                item = r.item.0,
                "overvoltage fire not started (no hull, under water or full)"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::Hull;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn hull(r: Rect, water: f32) -> HullState {
        HullState::from_record(
            &Hull {
                water,
                oxygen: r.w as f32 * r.h as f32,
                is_wet_room: false,
                room_name: String::new(),
                ambient_light: [0; 4],
                ballast_flora: None,
                paint: String::new(),
            },
            &r,
            0,
        )
    }

    /// A test sink: decals are their creation points (at most 10).
    impl BurnSink for Vec<[f32; 2]> {
        fn burn(&mut self, at: [f32; 2]) -> Option<FireDecal> {
            if self.len() >= crate::sim::decals::MAX_DECALS_PER_HULL {
                return None;
            }
            self.push(at);
            Some(FireDecal {
                id: self.len() as u64,
                x: at[0],
            })
        }
        fn refresh(&mut self, _: u64) {}
        fn stop_fade_in(&mut self, _: u64) {}
    }

    fn xs(f: &FireSource) -> Vec<f32> {
        f.decals.iter().map(|d| d.x).collect()
    }

    fn site() -> Site {
        let mut w = World::new();
        Site {
            hull: w.spawn_empty().id(),
            origin: [0.0; 2],
        }
    }

    fn fire(x: f32, y: f32, w: f32, h: f32) -> FireSource {
        let mut f = FireSource::new(1, [x, y], None, None);
        f.size = [w, h];
        f
    }

    /// One tick of one fire alone (no spreading targets, no deterioration).
    fn tick(
        f: &mut FireSource,
        h: &mut HullState,
        decals: &mut Vec<[f32; 2]>,
        c: &mut Fires,
    ) -> bool {
        match update_first(f, h, site(), STEP, c) {
            Phase::Removed => true,
            Phase::Alive { .. } => update_last(f, decals, c.authority),
        }
    }

    fn close(a: f32, b: f32, eps: f32) -> bool {
        (a - b).abs() <= eps
    }

    #[test]
    fn growth_until_the_oxygen_runs_out() {
        // §18.1.
        let mut h = hull(rect(0, 200, 1000, 200), 0.0);
        let mut c = Fires::default();
        let mut decals = Vec::new();
        let mut f = FireSource::new(1, [505.0, 95.0], None, None);
        let pct = |h: &HullState| h.oxygen / h.volume() * 100.0;
        assert!(!tick(&mut f, &mut h, &mut decals, &mut c));
        assert!(close(h.oxygen, 200_000.0 - 8.333, 1e-2));
        assert!(close(f.position[0], 504.833, 1e-3));
        assert!(close(f.size[0], 10.333, 1e-3) && close(f.size[1], 10.333, 1e-3));
        assert_eq!(f.spread_timer, 5.0, "first check on the first update");
        let rows: [(u32, f32, f32, f32, f32, f32); 6] = [
            (60, 495.00, 95.00, 30.00, 30.00, 99.52),
            (120, 485.00, 95.00, 50.00, 50.00, 98.53),
            (180, 475.00, 66.42, 70.00, 50.0, 97.04),
            (600, 405.01, 50.01, 210.0, 50.0, 72.63),
            (900, 355.01, 50.00, 310.0, 50.0, 40.19),
            (1200, 334.88, 42.74, 350.3, 31.0, 0.0),
        ];
        let (mut below20, mut below10, mut gone) = (None, None, None);
        let mut first_decal = None;
        let mut row = 0;
        for t in 2..=3000u32 {
            // The table's oxygen is what this tick's growth modifier reads:
            // the value before this tick's consumption.
            let before = pct(&h);
            let removed = tick(&mut f, &mut h, &mut decals, &mut c);
            if below20.is_none() && before < 20.0 {
                below20 = Some(t);
            }
            if below10.is_none() && before < 10.0 {
                below10 = Some(t);
            }
            if first_decal.is_none() && !decals.is_empty() {
                first_decal = Some(t);
            }
            if removed {
                gone = Some(t);
                break;
            }
            if row < rows.len() && rows[row].0 == t {
                let (_, x, y, w, hh, o) = rows[row];
                assert!(close(f.position[0], x, 0.02), "t{t} x {}", f.position[0]);
                assert!(close(f.position[1], y, 0.02), "t{t} y {}", f.position[1]);
                assert!(close(f.size[0], w, 0.1), "t{t} w {}", f.size[0]);
                assert!(close(f.size[1], hh, 0.1), "t{t} h {}", f.size[1]);
                assert!(close(before, o, 0.01), "t{t} oxygen {before}");
                let centre = f.left() + f.size[0] / 2.0;
                assert!(close(centre, 510.0, 0.05), "t{t} centre {centre}");
                row += 1;
            }
        }
        assert_eq!(row, rows.len());
        assert_eq!(below20, Some(1046));
        assert_eq!(below10, Some(1111));
        assert_eq!(gone, Some(2248));
        assert_eq!(decals.len(), 1, "no second decal");
        let t = first_decal.unwrap_or_default() as f32 / 60.0;
        assert!(close(t, 12.3, 0.05), "{t}");
    }

    #[test]
    fn water_puts_a_settled_fire_out() {
        // §18.2: surface 50, base 0.
        let mut h = hull(rect(0, 200, 1000, 200), 50_000.0);
        assert_eq!(h.surface, 50.0);
        let mut c = Fires::default();
        let mut decals = Vec::new();
        let mut f = fire(400.0, 50.0, 200.0, 50.0);
        // Less water under the same surface keeps the f32 sum exact enough
        // to compare with the spec's 398 × 0.8333.
        h.set_water(1000.0);
        let water = h.water;
        let mut gone = None;
        for t in 1..=500u32 {
            let oxygen = h.oxygen;
            if tick(&mut f, &mut h, &mut decals, &mut c) {
                assert_eq!(
                    h.oxygen, oxygen,
                    "removal in the water step skips oxygen use"
                );
                gone = Some(t);
                break;
            }
            assert!(
                close(f.size[0], 200.0 - 0.5 * t as f32, 1e-2),
                "{t}: {}",
                f.size[0]
            );
        }
        assert_eq!(gone, Some(398));
        assert!(close(water - h.water, 331.7, 0.1), "{}", water - h.water);
    }

    #[test]
    fn water_depth_balances_growth() {
        let mut c = Fires::default();
        let mut decals = Vec::new();
        // Depth 20 above the base: constant width.
        let mut h = hull(rect(0, 200, 1000, 200), 20_000.0);
        let mut f = fire(400.0, 50.0, 200.0, 50.0);
        f.position[1] = h.bottom() + 50.0;
        for _ in 0..60 {
            tick(&mut f, &mut h, &mut decals, &mut c);
        }
        assert!(close(f.size[0], 200.0, 1e-2), "{}", f.size[0]);
        // Depth 10: grows 10 px/s.
        let mut h = hull(rect(0, 200, 1000, 200), 10_000.0);
        let mut f = fire(400.0, 50.0, 200.0, 50.0);
        for _ in 0..60 {
            tick(&mut f, &mut h, &mut decals, &mut c);
        }
        assert!(close(f.size[0], 210.0, 1e-2), "{}", f.size[0]);
        // Base above the surface: water does nothing.
        let mut h = hull(rect(0, 200, 1000, 200), 10_000.0);
        let mut f = fire(400.0, 150.0, 20.0, 10.0);
        let water = h.water;
        tick(&mut f, &mut h, &mut decals, &mut c);
        assert_eq!(h.water, water);
        assert!(close(f.size[0], 20.333, 1e-3));
    }

    #[test]
    fn extinguisher_takes_ten_seconds_on_a_molotov() {
        // §18.3: net 40 px/s with g = 1.
        let mut h = hull(rect(0, 200, 2000, 200), 0.0);
        let mut c = Fires::default();
        let mut decals = Vec::new();
        let mut f = fire(800.0, 50.0, 400.0, 50.0);
        for t in 1..=300 {
            h.set_oxygen(h.volume());
            assert!(!tick(&mut f, &mut h, &mut decals, &mut c), "{t}");
            f.extinguish(60.0 * STEP, &mut h);
        }
        assert!(close(f.size[0], 200.0, 0.05), "{}", f.size[0]);
        assert!(close(f.left() + f.size[0] / 2.0, 1000.0, 1e-2));
        // Without authority the fire shrinks below 1 px and stays.
        c.authority = false;
        let mut f = fire(800.0, 50.0, 0.5, 50.0);
        h.set_water(100.0);
        assert!(f.extinguish(60.0 * STEP, &mut h));
        assert_eq!(h.water, 99.5, "a = min(a, w)");
        assert!(!update_last(&mut f, &mut decals, c.authority));
    }

    #[test]
    fn water_gives_off_steam() {
        // The surface 60 px above the base takes 1 px a tick: ten puffs.
        let mut h = hull(rect(0, 200, 2000, 200), 0.0);
        h.set_water(120_000.0);
        h.surface = 60.0;
        let mut c = Fires::default();
        let mut decals = Vec::new();
        let mut f = fire(800.0, 50.0, 400.0, 50.0);
        tick(&mut f, &mut h, &mut decals, &mut c);
        let [s] = c.steam[..] else {
            panic!("{:?}", c.steam);
        };
        assert_eq!((s.count, s.by_tool), (WATER_STEAM, false));
        assert_eq!(s.size, [400.0, 50.0], "as it was before");
        // A tool of strength 60: up to its square root.
        c.steam.clear();
        c.tool_steam(&f, s.hull, 60.0);
        assert!(close(c.steam[0].count, 7.746, 1e-3) && c.steam[0].by_tool);
        // Nobody takes them: the list stays short.
        for _ in 0..2 * STEAM_LIMIT {
            c.tool_steam(&f, s.hull, 60.0);
        }
        assert_eq!(c.steam.len(), STEAM_LIMIT);
    }

    #[test]
    fn size_limit() {
        let r = rect(0, 200, 100, 200);
        let mut h = hull(r, 0.0);
        let mut c = Fires::default();
        let mut decals = Vec::new();
        // Against the left wall: grows to the right only.
        let mut f = fire(0.0, 100.0, 10.0, 10.0);
        tick(&mut f, &mut h, &mut decals, &mut c);
        assert_eq!(f.left(), 0.0);
        assert!(close(f.size[0], 10.333, 1e-3));
        // Capped at the room width.
        for _ in 0..600 {
            h.set_oxygen(h.volume());
            tick(&mut f, &mut h, &mut decals, &mut c);
        }
        assert_eq!((f.left(), f.size[0]), (0.0, 100.0));
        // The base never goes below the floor.
        let mut f = fire(10.0, 15.0, 10.0, 40.0);
        f.limit(&r);
        assert_eq!(f.size[1], 15.0);
        // Fake fires: capped at their maximum size too.
        let mut f = FireSource::new(
            2,
            [0.0, 100.0],
            Some(FakeFire {
                max_size: [30.0, 20.0],
                psychosis: true,
            }),
            None,
        );
        f.size = [40.0, 40.0];
        f.limit(&r);
        assert_eq!(f.size, [30.0, 20.0]);
        // Size setter: centred, then limited.
        let mut f = fire(50.0, 100.0, 10.0, 10.0);
        f.set_size([400.0, 10.0], &r);
        assert_eq!((f.left(), f.size[0]), (0.0, 100.0));
    }

    #[test]
    fn fake_fires_differ() {
        let mut h = hull(rect(0, 200, 1000, 200), 0.0);
        let mut c = Fires::default();
        let mut decals = Vec::new();
        let fake = FakeFire {
            max_size: PSYCHOSIS_MAX_SIZE,
            psychosis: true,
        };
        let mut f = FireSource::new(1, [100.0, 100.0], Some(fake), None);
        f.size = [300.0, 50.0];
        let oxygen = h.oxygen;
        let phase = update_first(&mut f, &mut h, site(), STEP, &mut c);
        assert_eq!(phase, Phase::Alive { spread: false });
        assert_eq!(f.spread_timer, 0.0, "no timer change");
        assert_eq!(h.oxygen, oxygen, "no oxygen use");
        assert_eq!(f.left(), 100.0, "no drift");
        assert!(c.damage.is_empty(), "psychosis fires damage nothing");
        assert!(!update_last(&mut f, &mut decals, true));
        assert!(decals.is_empty() && f.decals.is_empty(), "no decals");
        // Fake fires evaporate real water.
        let mut h = hull(rect(0, 200, 1000, 200), 30_000.0);
        f.position[1] = 50.0;
        let water = h.water;
        update_first(&mut f, &mut h, site(), STEP, &mut c);
        assert!(h.water < water);
    }

    #[test]
    fn merge_example_keeps_the_oldest() {
        // §7: F0 = [0, 50], F1 = [200, 210], F2 = [40, 205].
        let mut list = vec![
            fire(0.0, 50.0, 50.0, 10.0),
            fire(200.0, 50.0, 10.0, 10.0),
            fire(40.0, 50.0, 165.0, 10.0),
        ];
        for (i, f) in list.iter_mut().enumerate() {
            f.id = i as u64;
        }
        let d = |id, x| FireDecal { id, x };
        list[1].decals = vec![d(11, 300.0)];
        list[0].decals = vec![d(10, 100.0)];
        list[2].decals = vec![d(12, 50.0)];
        let mut absorbed = merge(&mut list);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, 0);
        assert_eq!((list[0].left(), list[0].right()), (0.0, 210.0));
        assert_eq!(xs(&list[0]), vec![50.0, 100.0, 300.0]);
        absorbed.sort_unstable();
        // F2 merges into F1, then F1 (holding F2's decal too) into F0:
        // every removed fire stops its whole list.
        assert_eq!(absorbed, vec![11, 12, 12], "absorbed decals stop fading in");
        // Touching edges merge; a gap of any size does not.
        let mut list = vec![fire(0.0, 50.0, 10.0, 10.0), fire(10.0, 50.0, 10.0, 10.0)];
        merge(&mut list);
        assert_eq!(list.len(), 1);
        let mut list = vec![fire(0.0, 50.0, 10.0, 10.0), fire(10.5, 50.0, 10.0, 10.0)];
        merge(&mut list);
        assert_eq!(list.len(), 2);
    }

    /// Hands out fixed doubles and counts the draws.
    struct Fixed(f64, u32);

    impl GameRng for Fixed {
        fn next_double(&mut self) -> f64 {
            self.1 += 1;
            self.0
        }
        fn next_below(&mut self, max: i32) -> i32 {
            self.1 += 1;
            (self.0 * f64::from(max)) as i32
        }
    }

    #[test]
    fn spreading_example() {
        // §18.4.
        let mut w = World::new();
        let (a, b) = (w.spawn_empty().id(), w.spawn_empty().id());
        let geom = |entity, x| HullGeom {
            entity,
            rect: rect(x, 200, 400, 200),
            origin: [0.0; 2],
            surface: 0.0,
        };
        let (ga, gb) = (geom(a, 0), geom(b, 410));
        let hull_of = move |h: Entity| [ga, gb].into_iter().find(|g| g.entity == h);
        let door = GapView {
            rect: rect(400, 150, 10, 150),
            origin: [0.0; 2],
            horizontal: true,
            open: 1.0,
            links: vec![a, b],
        };
        let f = fire(300.0, 50.0, 100.0, 50.0);
        assert_eq!(f.flame_height(), 300.0);
        let mut rng = Fixed(0.1, 0);
        let points = spread_points(&f, &ga, std::slice::from_ref(&door), &hull_of, &mut rng);
        assert_eq!(points, vec![([430.0, 75.0], b)]);
        let mut rng = Fixed(0.2, 0);
        assert!(spread_points(&f, &ga, std::slice::from_ref(&door), &hull_of, &mut rng).is_empty());
        assert_eq!(rng.1, 1);
        // Closed door: no draw.
        let closed = GapView {
            open: 0.0,
            ..door.clone()
        };
        let mut rng = Fixed(0.1, 0);
        assert!(spread_points(&f, &ga, &[closed], &hull_of, &mut rng).is_empty());
        assert_eq!(rng.1, 0);
        // Open but not touching: the draw is still made.
        let far = fire(100.0, 50.0, 100.0, 50.0);
        let mut rng = Fixed(0.1, 0);
        assert!(
            spread_points(&far, &ga, std::slice::from_ref(&door), &hull_of, &mut rng).is_empty()
        );
        assert_eq!(rng.1, 1);
        // From B back to A: X = A's right edge − 20.
        let fb = fire(410.0, 50.0, 100.0, 50.0);
        let mut rng = Fixed(0.0, 0);
        let points = spread_points(&fb, &gb, std::slice::from_ref(&door), &hull_of, &mut rng);
        assert_eq!(points, vec![([380.0, 75.0], a)]);
    }

    #[test]
    fn spreading_through_vertical_gaps() {
        let mut w = World::new();
        let (up, down) = (w.spawn_empty().id(), w.spawn_empty().id());
        let upper = HullGeom {
            entity: up,
            rect: rect(0, 400, 400, 200),
            origin: [0.0; 2],
            surface: 200.0,
        };
        let lower = HullGeom {
            entity: down,
            rect: rect(0, 200, 400, 200),
            origin: [0.0; 2],
            surface: 0.0,
        };
        let hull_of = move |h: Entity| [upper, lower].into_iter().find(|g| g.entity == h);
        let hatch = GapView {
            rect: rect(150, 205, 100, 10),
            origin: [0.0; 2],
            horizontal: false,
            open: 1.0,
            links: vec![up, down],
        };
        // A fire on the lower floor reaches the hatch 195 px above its top
        // only once its flames are tall enough: flame height 3 w.
        let small = fire(100.0, 10.0, 10.0, 10.0);
        let mut rng = Fixed(0.0, 0);
        assert!(
            spread_points(
                &small,
                &lower,
                std::slice::from_ref(&hatch),
                &hull_of,
                &mut rng
            )
            .is_empty()
        );
        let big = fire(100.0, 10.0, 70.0, 10.0);
        let points = spread_points(
            &big,
            &lower,
            std::slice::from_ref(&hatch),
            &hull_of,
            &mut rng,
        );
        // X = gap centre 200 clamped to [100, 170]; Y = upper bottom + 20.
        assert_eq!(points, vec![([170.0, 220.0], up)]);
        // From above: Y = lower top − 20.
        let above = fire(180.0, 230.0, 40.0, 30.0);
        let points = spread_points(
            &above,
            &upper,
            std::slice::from_ref(&hatch),
            &hull_of,
            &mut rng,
        );
        assert_eq!(points, vec![([200.0, 180.0], down)]);
    }

    #[test]
    fn character_reach_example() {
        // §18.5: w = 100 → R = 100, flame height 300, 10 burn per second.
        let mut h = hull(rect(0, 200, 1000, 200), 0.0);
        let mut c = Fires::default();
        let mut f = fire(300.0, 50.0, 100.0, 50.0);
        update_first(&mut f, &mut h, site(), STEP, &mut c);
        let chars = c
            .damage
            .iter()
            .find(|d| matches!(d.reach, FireReach::Characters { .. }))
            .copied()
            .expect("character area");
        assert_eq!(chars.min, [200.0, 0.0]);
        assert_eq!(chars.max, [500.0, 350.0], "max(hull top, top + flame)");
        assert_eq!(
            chars.reach,
            FireReach::Characters {
                path_limit: 500.0,
                burn_per_second: 10.0
            }
        );
        let items = c
            .damage
            .iter()
            .find(|d| d.reach == FireReach::Items)
            .copied()
            .expect("item area");
        assert_eq!(items.min, [200.0, 0.0]);
        assert_eq!(items.max, [500.0, 200.0], "up to the hull top");
        assert_eq!(fire(0.0, 0.0, 625.0, 10.0).damage_range(), 250.0);
        assert!(close(
            fire(0.0, 0.0, 900.0, 10.0).size[0].min(500.0).sqrt(),
            22.36,
            0.01
        ));
        // No item area without authority.
        let mut c = Fires {
            authority: false,
            ..Fires::default()
        };
        update_first(&mut f, &mut h, site(), STEP, &mut c);
        assert_eq!(c.damage.len(), 1);
    }

    #[test]
    fn decals_follow_the_edges() {
        let mut f = fire(0.0, 50.0, 300.0, 50.0);
        let mut hull_decals = Vec::new();
        burn_decal(&mut f, &mut hull_decals);
        assert_eq!(hull_decals, vec![[150.0, 75.0]]);
        burn_decal(&mut f, &mut hull_decals);
        assert_eq!(f.decals.len(), 1, "edges within 256 of the decal");
        f.size[0] = 500.0;
        burn_decal(&mut f, &mut hull_decals);
        assert_eq!(hull_decals, vec![[150.0, 75.0], [500.0, 50.0]]);
        assert_eq!(xs(&f), vec![150.0, 500.0]);
        f.position[0] = -200.0;
        burn_decal(&mut f, &mut hull_decals);
        assert_eq!(hull_decals[2], [-200.0, 50.0]);
        assert_eq!(xs(&f)[0], -200.0);
        assert_eq!(hull_decals.len(), 3);
        // A full hull adds nothing.
        let mut g = fire(0.0, 50.0, 300.0, 50.0);
        let mut full = vec![[0.0; 2]; 10];
        burn_decal(&mut g, &mut full);
        assert!(g.decals.is_empty());
    }
}
