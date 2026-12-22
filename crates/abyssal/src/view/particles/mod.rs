// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client's particle system: pool, creation, per-tick update and
//! collision with hulls (ADR 0014: simulated on the CPU, drawn as instanced
//! quads).
//!
//! Rules: `docs/specs/particles.md` §4 (pool), §5 (initialisation), §6
//! (update), §7 (collision), §8.1 (interpolation). Emitters are in
//! [`emitter`], gap flow particles in [`gaps`], draw lists in [`draw`].
//!
//! Coordinates follow the original: a particle in a hull stores its
//! position in the submarine's **hidden** frame (`hull-water.md` §1), an
//! outside one in world coordinates; the coordinate quirks of §6.10, §6.11,
//! §7.2–§7.4 depend on that.

pub mod attach;
pub mod draw;
pub mod emitter;
pub mod fire;
pub mod gaps;

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::prefabs::particles::{DrawOrder, ParticlePrefab, ParticlePrefabs};
use abyssal_core::random::{self, MtRandom};
use abyssal_sim::sim::FlowView;

pub use attach::{AnchorPose, Attachment};
pub use emitter::EmitterState;

// Matches original behaviour: constants of particles.md §1.1.
const CULL_MARGIN: f32 = 500.0;
const MIN_LIMIT: i32 = 4;
const DRAG_FACTOR: f32 = 0.01;
const DRAG_MIN_SPEED: f32 = 0.01;
const GAP_PASS_OPEN: f32 = 0.9;

/// `MathHelper.Clamp`: the lower bound wins when the bounds cross; NaN
/// passes through (never panics, unlike `f32::clamp`).
pub(crate) fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    let x = if x > hi { hi } else { x };
    if x < lo { lo } else { x }
}

/// `Math.Sign` of a float: −1, 0 or 1 (0 for NaN as well).
pub(crate) fn sign(x: f32) -> i32 {
    if x > 0.0 {
        1
    } else if x < 0.0 {
        -1
    } else {
        0
    }
}

/// A hull in the original's hidden frame.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvHull {
    /// x, top, width, height (hidden, integers like the original's rects).
    pub rect: [i32; 4],
    /// Submarine index.
    pub sub: usize,
    /// Simulated surface (hidden).
    pub surface: f32,
    /// Water volume.
    pub water: f32,
    /// Connected gaps (indices into [`Env::gaps`]) in registration order.
    pub gaps: Vec<usize>,
    /// Editor-linked hulls (indices into [`Env::hulls`]).
    pub linked: Vec<usize>,
}

impl EnvHull {
    /// Volume W × H.
    pub fn volume(&self) -> f32 {
        self.rect[2] as f32 * self.rect[3] as f32
    }

    fn contains(&self, p: [f32; 2], offset: [f32; 2]) -> bool {
        let [x, y, w, h] = self.rect.map(|v| v as f32);
        let (x, y) = (x + offset[0], y + offset[1]);
        x <= p[0] && p[0] <= x + w && y - h <= p[1] && p[1] <= y
    }
}

/// A gap in the original's hidden frame with its flow state.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvGap {
    /// Game id.
    pub id: abyssal_sim::EntityId,
    /// Creation index: unique per gap (keys the per-gap particle timer;
    /// runtime gaps can share a freed id).
    pub creation: u32,
    /// x, top, width, height (hidden).
    pub rect: [i32; 4],
    /// Submarine index.
    pub sub: usize,
    /// Opening in a vertical wall.
    pub horizontal: bool,
    /// Open amount.
    pub open: f32,
    /// Linked hulls (indices into [`Env::hulls`]).
    pub links: Vec<usize>,
    /// Flow target hull.
    pub target: Option<usize>,
    /// This run's flow force.
    pub force: [f32; 2],
    /// Smoothed flow force.
    pub smoothed: [f32; 2],
    /// Opened timer.
    pub opened: f32,
    /// Higher surface (hidden).
    pub higher: f32,
    /// Lower surface (hidden).
    pub lower: f32,
    /// Run dt and order when the gap's update reached its end this tick.
    pub emission: Option<(f32, u32)>,
}

impl EnvGap {
    /// Room-to-room: exactly two links.
    pub fn is_room_to_room(&self) -> bool {
        self.links.len() == 2
    }

    /// Opening size: height for horizontal gaps, width for vertical ones.
    pub fn size(&self) -> f32 {
        if self.horizontal {
            self.rect[3] as f32
        } else {
            self.rect[2] as f32
        }
    }
}

/// What the particles read of the world in one tick: hulls and gaps in the
/// hidden frame, submarine offsets and velocities, and the camera's view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Env {
    /// Hulls in list order.
    pub hulls: Vec<EnvHull>,
    /// Gaps in list order.
    pub gaps: Vec<EnvGap>,
    /// The original's submarine `Position` (world = hidden + this).
    pub sub_offset: Vec<[f32; 2]>,
    /// Submarine velocity (sim units/s).
    pub sub_velocity: Vec<[f32; 2]>,
    /// The camera's world view: left, top, width, height (Y up).
    pub view: [f32; 4],
}

impl Env {
    /// Builds the environment from the simulation's flow view.
    pub fn from_flow(flow: &FlowView, sub_velocity: Vec<[f32; 2]>, view: [f32; 4]) -> Self {
        let hidden = |sub: usize| flow.sub_hidden.get(sub).copied().unwrap_or([0.0; 2]);
        let to_hidden = |r: &abyssal_sim::Rect, sub: usize| {
            let h = hidden(sub);
            [
                (r.x as f32 + h[0]) as i32,
                (r.y as f32 + h[1]) as i32,
                r.w,
                r.h,
            ]
        };
        let hulls = flow
            .hulls
            .iter()
            .map(|h| EnvHull {
                rect: to_hidden(&h.rect, h.sub),
                sub: h.sub,
                surface: h.surface + hidden(h.sub)[1],
                water: h.water,
                gaps: h.gaps.clone(),
                linked: h.linked.clone(),
            })
            .collect();
        let gaps = flow
            .gaps
            .iter()
            .map(|g| EnvGap {
                id: g.id,
                creation: g.creation,
                rect: to_hidden(&g.rect, g.sub),
                sub: g.sub,
                horizontal: g.horizontal,
                open: g.open,
                links: g.links.clone(),
                target: g.flow_target,
                force: g.flow_force,
                smoothed: g.smoothed_force,
                opened: g.opened_timer,
                higher: g.higher_surface + hidden(g.sub)[1],
                lower: g.lower_surface + hidden(g.sub)[1],
                emission: g.emission,
            })
            .collect();
        let sub_offset = flow
            .sub_world
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let h = hidden(i);
                [w[0] - h[0], w[1] - h[1]]
            })
            .collect();
        Self {
            hulls,
            gaps,
            sub_offset,
            sub_velocity,
            view,
        }
    }

    /// The original's `Position` of submarine `sub`.
    pub fn offset(&self, sub: usize) -> [f32; 2] {
        self.sub_offset.get(sub).copied().unwrap_or([0.0; 2])
    }

    /// `FindHull` with a world point: the guess first (world rect,
    /// inclusive), then the hulls of each submarine in list order
    /// (`hull-water.md` §4.3 last paragraph; grid cell order UNVERIFIED).
    pub fn find_hull_world(&self, p: [f32; 2], guess: Option<usize>) -> Option<usize> {
        let world = |i: usize| self.hulls.get(i).map(|h| (h, self.offset(h.sub)));
        if let Some(g) = guess
            && let Some((h, off)) = world(g)
            && h.contains(p, off)
        {
            return Some(g);
        }
        (0..self.hulls.len()).find(|&i| world(i).is_some_and(|(h, off)| h.contains(p, off)))
    }

    /// `FindHull` with a point already in the hidden ("local") frame.
    pub fn find_hull_local(&self, p: [f32; 2], guess: Option<usize>) -> Option<usize> {
        if let Some(g) = guess
            && self.hulls.get(g).is_some_and(|h| h.contains(p, [0.0; 2]))
        {
            return Some(g);
        }
        self.hulls.iter().position(|h| h.contains(p, [0.0; 2]))
    }
}

/// One live (or reusable) particle (`particles.md` §5).
#[derive(Debug, Clone, PartialEq)]
pub struct Particle {
    /// Creation serial: newer particles have larger serials (draw order).
    pub serial: u64,
    /// Prefab index.
    pub prefab: usize,
    /// Chosen sprite.
    pub sprite: usize,
    /// Position (hidden in a hull, world outside).
    pub position: [f32; 2],
    /// Position before this tick's motion.
    pub prev_position: [f32; 2],
    /// Interpolated position for drawing.
    pub draw_position: [f32; 2],
    /// Velocity (px/s).
    pub velocity: [f32; 2],
    /// Rotation (rad, screen space).
    pub rotation: f32,
    /// Rotation before this tick.
    pub prev_rotation: f32,
    /// Interpolated rotation.
    pub draw_rotation: f32,
    /// Spin (rad/s).
    pub angular_velocity: f32,
    /// Size scale per axis.
    pub size: [f32; 2],
    /// Growth per second.
    pub size_change: [f32; 2],
    /// `size_change` is not nearly zero.
    pub changes_size: bool,
    /// Collider half extents.
    pub collider: [f32; 2],
    /// Colour bytes.
    pub color: [u8; 4],
    /// Start and end colours differ.
    pub changes_color: bool,
    /// Start → middle → end.
    pub use_middle_color: bool,
    /// Lifetime left (s).
    pub lifetime_left: f32,
    /// Total lifetime (s).
    pub lifetime_total: f32,
    /// Start delay left (s).
    pub start_delay: f32,
    /// Acceleration in air (display units/s²).
    pub accel_air: [f32; 2],
    /// Acceleration in water.
    pub accel_water: [f32; 2],
    /// Acceleration multiplier (hook, 1).
    pub accel_multiplier: f32,
    /// Colour multiplier.
    pub color_multiplier: [f32; 4],
    /// Current hull.
    pub hull: Option<usize>,
    /// Hull whose connected-gap list the particle shares.
    pub gap_hull: Option<usize>,
    /// Running sub-emitters.
    pub emitters: Vec<EmitterState>,
    /// Animation time (s).
    pub anim_time: f32,
    /// Animation frame.
    pub frame: usize,
    /// Low-quality collision schedule (not reset by reuse).
    pub collision_timer: f32,
    /// Collision ignore time left.
    pub collision_ignore: f32,
    /// Collide every update.
    pub high_quality: bool,
    /// Draw order (the creation argument).
    pub draw_order: DrawOrder,
    /// Moving frame the particle is drawn in (Abyssal, [`attach`]).
    pub attach: Option<Attachment>,
}

impl Particle {
    fn blank() -> Self {
        Self {
            serial: 0,
            prefab: 0,
            sprite: 0,
            position: [0.0; 2],
            prev_position: [0.0; 2],
            draw_position: [0.0; 2],
            velocity: [0.0; 2],
            rotation: 0.0,
            prev_rotation: 0.0,
            draw_rotation: 0.0,
            angular_velocity: 0.0,
            size: [1.0; 2],
            size_change: [0.0; 2],
            changes_size: false,
            collider: [0.0; 2],
            color: [255; 4],
            changes_color: false,
            use_middle_color: false,
            lifetime_left: 0.0,
            lifetime_total: 0.0,
            start_delay: 0.0,
            accel_air: [0.0; 2],
            accel_water: [0.0; 2],
            accel_multiplier: 1.0,
            color_multiplier: [1.0; 4],
            hull: None,
            gap_hull: None,
            emitters: Vec::new(),
            anim_time: 0.0,
            frame: 0,
            collision_timer: 0.0,
            collision_ignore: 0.0,
            high_quality: false,
            draw_order: DrawOrder::Default,
            attach: None,
        }
    }

    /// Collider refresh (§5 step 6).
    fn refresh_collider(&mut self, prefab: &ParticlePrefab) {
        if !prefab.use_collision {
            return;
        }
        let r = prefab.collision_radius;
        self.collider = if prefab.invariant_collision_size {
            [r, r]
        } else {
            [r * self.size[0], r * self.size[1]]
        };
    }
}

/// Arguments of a particle creation (`particles.md` §4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spawn {
    /// Prefab index.
    pub prefab: usize,
    /// World position.
    pub position: [f32; 2],
    /// Velocity (px/s).
    pub velocity: [f32; 2],
    /// Rotation (rad).
    pub rotation: f32,
    /// Hull tried first.
    pub hull_guess: Option<usize>,
    /// Draw order (direct creation passes `Default`).
    pub draw_order: DrawOrder,
    /// Collision ignore time.
    pub collision_ignore: f32,
    /// Lifetime multiplier.
    pub lifetime_multiplier: f32,
    /// Hitscan tracer points.
    pub tracer: Option<[[f32; 2]; 2]>,
    /// Moving frame to draw the particle in (origin in world coordinates).
    pub attach: Option<Attachment>,
}

impl Spawn {
    /// A direct creation with the defaults of the original's call.
    pub fn at(prefab: usize, position: [f32; 2], velocity: [f32; 2]) -> Self {
        Self {
            prefab,
            position,
            velocity,
            rotation: 0.0,
            hull_guess: None,
            draw_order: DrawOrder::Default,
            collision_ignore: 0.0,
            lifetime_multiplier: 1.0,
            tracer: None,
            attach: None,
        }
    }
}

/// What a particle's update decided.
enum Outcome {
    Keep,
    Delete,
    /// Removed during its own update (replaced by a sub-emitted particle).
    Gone,
}

/// The particle pool (`particles.md` §4).
#[derive(Debug)]
pub struct ParticleSystem {
    prefabs: ParticlePrefabs,
    /// Slot objects; `0..count` are live. Objects past `count` are reused.
    slots: Vec<Option<Particle>>,
    count: usize,
    limit: usize,
    next_serial: u64,
    /// The unsynced random stream (`random.md` §3.1; any generator).
    pub rng: MtRandom,
    /// Unknown names already reported (log rate limit, §2.6).
    reported: HashSet<String>,
    /// Current poses of the frames particles are attached to ([`attach`]).
    anchors: HashMap<abyssal_sim::EntityId, AnchorPose>,
}

impl ParticleSystem {
    /// A pool for `prefabs` with the `particlelimit` setting.
    pub fn new(prefabs: ParticlePrefabs, limit: i32, seed: u32) -> Self {
        let mut system = Self {
            prefabs,
            slots: Vec::new(),
            count: 0,
            limit: 0,
            next_serial: 0,
            rng: MtRandom::from_u32(seed),
            reported: HashSet::default(),
            anchors: HashMap::default(),
        };
        system.set_limit(limit);
        system
    }

    /// The prefabs.
    pub fn prefabs(&self) -> &ParticlePrefabs {
        &self.prefabs
    }

    /// Live particles.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Current limit.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// The live particle in slot `i`.
    pub fn particle(&self, i: usize) -> Option<&Particle> {
        if i < self.count {
            self.slots.get(i)?.as_ref()
        } else {
            None
        }
    }

    /// The live particle in slot `i`, mutable (callers change sizes).
    pub fn particle_mut(&mut self, i: usize) -> Option<&mut Particle> {
        if i < self.count {
            self.slots.get_mut(i)?.as_mut()
        } else {
            None
        }
    }

    /// Live particles in slot order.
    pub fn live(&self) -> impl Iterator<Item = &Particle> {
        self.slots[..self.count].iter().flatten()
    }

    /// Prefab index by name; an unknown name is reported once (§2.6).
    pub fn prefab_index(&mut self, name: &str) -> Option<usize> {
        let found = self.prefabs.index(name);
        if found.is_none() && self.reported.insert(name.to_ascii_lowercase()) {
            tracing::error!("particle prefab \"{name}\" not found");
        }
        found
    }

    /// Limit change (§4.1): ignored when equal or below 4; keeps the
    /// lowest slots.
    pub fn set_limit(&mut self, limit: i32) {
        if limit < MIN_LIMIT {
            return;
        }
        let n = limit as usize;
        if n == self.limit {
            return;
        }
        self.slots.resize_with(n, || None);
        self.count = self.count.min(n);
        self.limit = n;
    }

    /// Removes slot `i` (§4.2): the last live particle moves into `i`, the
    /// removed object to the first free slot.
    pub fn remove(&mut self, i: usize) {
        if i >= self.count {
            return;
        }
        self.count -= 1;
        self.slots.swap(i, self.count);
    }

    /// Creates a particle (§4.3); returns its slot.
    pub fn create(&mut self, env: &Env, spawn: Spawn) -> Option<usize> {
        let prefab = self.prefabs.prefabs.get(spawn.prefab)?;
        if prefab.sprites.is_empty() {
            return None;
        }
        let (priority, always) = (prefab.priority, prefab.draw_always);
        let cull = !always && culled(prefab, &spawn, env.view);
        if self.count >= self.limit {
            if priority == 0 && !always {
                return None;
            }
            let victim = (0..self.count).find(|&i| {
                self.slots[i]
                    .as_ref()
                    .and_then(|p| self.prefabs.prefabs.get(p.prefab))
                    .is_some_and(|q| q.priority < priority || (!q.draw_always && always))
            });
            if let Some(i) = victim {
                self.remove(i);
            }
            if self.count >= self.limit {
                return None;
            }
        }
        if cull {
            return None;
        }
        let slot = self.count;
        let mut p = self.slots[slot].take().unwrap_or_else(Particle::blank);
        self.next_serial += 1;
        p.serial = self.next_serial;
        init(
            &mut p,
            &self.prefabs.prefabs[spawn.prefab],
            env,
            &spawn,
            &mut self.rng,
        );
        self.slots[slot] = Some(p);
        self.count += 1;
        Some(slot)
    }

    /// The per-tick update (§6): limit re-read, then every live particle;
    /// a removal skips the particle swapped into its slot this tick.
    pub fn update(&mut self, env: &Env, dt: f32, limit: i32) {
        self.set_limit(limit);
        let mut i = 0;
        while i < self.count {
            match self.update_one(i, env, dt) {
                Outcome::Keep | Outcome::Gone => {}
                Outcome::Delete => self.remove(i),
            }
            i += 1;
        }
    }

    /// Draw transforms (§8.1): linear interpolation by the accumulator
    /// fraction, no angle wrap.
    pub fn interpolate(&mut self, alpha: f32) {
        for p in self.slots[..self.count].iter_mut().flatten() {
            p.draw_position = [
                p.prev_position[0] + (p.position[0] - p.prev_position[0]) * alpha,
                p.prev_position[1] + (p.position[1] - p.prev_position[1]) * alpha,
            ];
            p.draw_rotation = p.prev_rotation + (p.rotation - p.prev_rotation) * alpha;
        }
    }

    fn update_one(&mut self, i: usize, env: &Env, dt: f32) -> Outcome {
        let Some(p) = self.slots.get_mut(i).and_then(Option::as_mut) else {
            return Outcome::Delete;
        };
        let Some(prefab) = self.prefabs.prefabs.get(p.prefab) else {
            return Outcome::Delete;
        };
        if !motion(p, prefab, env, dt) {
            return Outcome::Delete;
        }
        // §6.10: sub-emitters, from the stored position.
        if !p.emitters.is_empty() {
            let serial = p.serial;
            let mut emitters = std::mem::take(&mut p.emitters);
            let (position, hull, rotation, size, attach) =
                (p.position, p.hull, p.rotation, p.size, p.attach);
            let parent = p.prefab;
            for (k, state) in emitters.iter_mut().enumerate() {
                let Some(em) = self.prefabs.prefabs[parent].sub_emitters.get(k).cloned() else {
                    continue;
                };
                let size_multiplier = if em.copy_parent_particle_scale {
                    size[0].max(size[1])
                } else {
                    1.0
                };
                let call = emitter::EmitCall {
                    size_multiplier,
                    particle_rotation: rotation,
                    hull_guess: hull,
                    // Abyssal: children share the parent's frame; its
                    // stored origin goes through creation like the
                    // stored position does.
                    attach,
                    ..emitter::EmitCall::new(dt, position)
                };
                emitter::emit(self, env, &em, state, &call);
            }
            // A sub-emitted particle may have replaced this one.
            match (0..self.slots.len())
                .find(|&j| self.slots[j].as_ref().is_some_and(|q| q.serial == serial))
            {
                Some(j) if j < self.count => {
                    if let Some(q) = self.slots[j].as_mut() {
                        q.emitters = emitters;
                    }
                    if j != i {
                        return Outcome::Gone;
                    }
                }
                _ => return Outcome::Gone,
            }
        }
        let Some(p) = self.slots.get_mut(i).and_then(Option::as_mut) else {
            return Outcome::Delete;
        };
        let prefab = &self.prefabs.prefabs[p.prefab];
        // §6.11.
        if p.collision_ignore > 0.0 {
            p.collision_ignore -= dt;
            if p.collision_ignore <= 0.0 && p.hull.is_none() {
                // Matches original behaviour: the hidden-frame lookup with
                // the unconverted world position.
                p.hull = env.find_hull_local(p.position, None);
            }
            return Outcome::Keep;
        }
        // §6.12.
        if !prefab.use_collision {
            return Outcome::Keep;
        }
        let collide_now = if p.high_quality {
            true
        } else {
            p.collision_timer -= dt;
            if p.collision_timer <= 0.0 {
                let speed = p.velocity[0].abs() + p.velocity[1].abs();
                p.collision_timer = 0.5 - (speed * 0.01).min(0.45);
                true
            } else {
                false
            }
        };
        if collide_now && !collide(p, prefab, env) {
            return Outcome::Delete;
        }
        Outcome::Keep
    }
}

/// Creation culling (§4.4); true when the particle is not created.
fn culled(prefab: &ParticlePrefab, spawn: &Spawn, view: [f32; 4]) -> bool {
    let end = prefab.end_position(spawn.position, spawn.velocity);
    let mut min = [spawn.position[0].min(end[0]), spawn.position[1].min(end[1])];
    let mut max = [spawn.position[0].max(end[0]), spawn.position[1].max(end[1])];
    if let Some(points) = spawn.tracer {
        for p in points {
            min = [min[0].min(p[0]), min[1].min(p[1])];
            max = [max[0].max(p[0]), max[1].max(p[1])];
        }
    }
    let [x, y, w, h] = view;
    let (left, top) = (x - CULL_MARGIN, y + CULL_MARGIN);
    let (width, height) = (w + 2.0 * CULL_MARGIN, h + 2.0 * CULL_MARGIN);
    min[0] > left + width || max[0] < left || min[1] > top || max[1] < top - height
}

/// Initialisation (§5), in the original's order of random draws.
fn init(p: &mut Particle, prefab: &ParticlePrefab, env: &Env, s: &Spawn, rng: &mut MtRandom) {
    p.prefab = s.prefab;
    // 1–2.
    p.sprite = random::range_i32(rng, 0, prefab.sprites.len() as i32).max(0) as usize;
    p.anim_time = 0.0;
    p.frame = 0;
    // 3.
    p.hull = if prefab.can_enter_subs {
        env.find_hull_world(s.position, s.hull_guess)
    } else {
        None
    };
    // 4.
    let f = random::value(rng);
    let [lo, hi] = prefab.start_size;
    p.size = [lo[0] + (hi[0] - lo[0]) * f, lo[1] + (hi[1] - lo[1]) * f];
    // 5.
    let mut position = s.position;
    if let Some([a, b]) = s.tracer {
        p.size[0] = (b[0] - a[0]).hypot(b[1] - a[1]);
        position = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    }
    // 6.
    p.refresh_collider(prefab);
    // 7.
    let f = random::value(rng);
    let [lo, hi] = prefab.size_change;
    p.size_change = [lo[0] + (hi[0] - lo[0]) * f, lo[1] + (hi[1] - lo[1]) * f];
    p.changes_size = p.size_change[0].abs() > 1e-4 || p.size_change[1].abs() > 1e-4;
    // 8. An attachment's origin is stored in the same frame (Abyssal).
    p.attach = s.attach;
    if let Some(h) = p.hull.and_then(|h| env.hulls.get(h)) {
        let off = env.offset(h.sub);
        position = [position[0] - off[0], position[1] - off[1]];
        if let Some(a) = &mut p.attach {
            a.origin = [a.origin[0] - off[0], a.origin[1] - off[1]];
        }
    }
    // 9.
    p.position = position;
    p.prev_position = position;
    p.draw_position = position;
    p.velocity = if s.velocity.iter().all(|v| v.is_finite()) {
        s.velocity
    } else {
        [0.0; 2]
    };
    // 10–11.
    let [r0, r1] = prefab.start_rotation;
    p.rotation = s.rotation + random::range_f32(rng, r0, r1);
    p.prev_rotation = p.rotation;
    p.draw_rotation = p.rotation;
    let [w0, w1] = prefab.angular_velocity;
    p.angular_velocity = random::range_f32(rng, w0, w1);
    // 12. Matches original behaviour: with a minimum, the multiplier is
    // applied twice to the remaining time.
    if prefab.lifetime_min <= 0.0 {
        p.lifetime_total = prefab.lifetime * s.lifetime_multiplier;
        p.lifetime_left = p.lifetime_total;
    } else {
        p.lifetime_total =
            random::range_f32(rng, prefab.lifetime_min, prefab.lifetime) * s.lifetime_multiplier;
        p.lifetime_left = p.lifetime_total * s.lifetime_multiplier;
    }
    // 13.
    p.start_delay = random::range_f32(rng, prefab.start_delay[0], prefab.start_delay[1]);
    // 14.
    p.color = prefab.start_color;
    p.use_middle_color = prefab.use_middle_color;
    p.changes_color = prefab.start_color != prefab.end_color;
    p.color_multiplier = [1.0; 4];
    // 15.
    p.accel_air = prefab.velocity_change;
    p.accel_water = prefab.velocity_change_water;
    p.accel_multiplier = 1.0;
    p.high_quality = false;
    // 16.
    p.emitters = prefab
        .sub_emitters
        .iter()
        .map(|_| EmitterState::default())
        .collect();
    // 17.
    if prefab.use_collision {
        p.gap_hull = p.hull;
    }
    // 18.
    if prefab.rotate_to_direction {
        p.rotation = (-p.velocity[1]).atan2(p.velocity[0]);
        p.prev_rotation = s.rotation;
    }
    // 19.
    p.draw_order = s.draw_order;
    p.collision_ignore = s.collision_ignore;
}

/// Colour lerp with a clamped amount and truncation per byte (§6.7).
fn lerp_color(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let t = clamp(t, 0.0, 1.0);
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(a[i]), f32::from(b[i]));
        (a + (b - a) * t) as u8
    })
}

/// Quadratic drag (§6.5).
fn apply_drag(v: &mut [f32; 2], coefficient: f32, dt: f32) {
    let speed = v[0].hypot(v[1]);
    if speed < DRAG_MIN_SPEED {
        return;
    }
    let d = speed * speed * coefficient * DRAG_FACTOR * dt;
    if d > speed {
        *v = [0.0; 2];
    } else {
        let k = (speed - d) / speed;
        *v = [v[0] * k, v[1] * k];
    }
}

/// §6.1–§6.9; false when the particle is deleted.
fn motion(p: &mut Particle, prefab: &ParticlePrefab, env: &Env, dt: f32) -> bool {
    // 6.1.
    if p.start_delay > 0.0 {
        p.start_delay -= dt;
        return true;
    }
    // 6.2.
    p.prev_position = p.position;
    p.prev_rotation = p.rotation;
    p.position = [
        p.position[0] + p.velocity[0] * dt,
        p.position[1] + p.velocity[1] * dt,
    ];
    let hull = p.hull.and_then(|h| env.hulls.get(h));
    // 6.3.
    if prefab.rotate_to_direction {
        if p.accel_air != [0.0; 2] || p.angular_velocity != 0.0 {
            let sub_v = hull
                .and_then(|h| env.sub_velocity.get(h.sub))
                .copied()
                .unwrap_or([0.0; 2]);
            let rel = [
                p.velocity[0] - sub_v[0] * 100.0,
                p.velocity[1] - sub_v[1] * 100.0,
            ];
            p.rotation = (-rel[1]).atan2(rel[0]);
        }
    } else {
        p.rotation += p.angular_velocity * dt;
    }
    // 6.4–6.5.
    let in_water = hull.is_none_or(|h| p.position[1] < h.surface);
    let (accel, drag) = if in_water {
        (p.accel_water, prefab.water_drag)
    } else {
        (p.accel_air, prefab.drag)
    };
    p.velocity = [
        p.velocity[0] + accel[0] * p.accel_multiplier * dt,
        p.velocity[1] + accel[1] * p.accel_multiplier * dt,
    ];
    if drag > 0.0 {
        apply_drag(&mut p.velocity, drag, dt);
    }
    // 6.6.
    if p.changes_size {
        p.size = [
            p.size[0] + p.size_change[0] * dt,
            p.size[1] + p.size_change[1] * dt,
        ];
        p.refresh_collider(prefab);
    }
    // 6.7.
    let t = p.lifetime_left / p.lifetime_total;
    if p.use_middle_color {
        p.color = if p.lifetime_left > p.lifetime_total * 0.5 {
            lerp_color(prefab.middle_color, prefab.start_color, (t - 0.5) * 2.0)
        } else {
            lerp_color(prefab.end_color, prefab.middle_color, t * 2.0)
        };
    } else if p.changes_color {
        p.color = lerp_color(prefab.end_color, prefab.start_color, t);
    }
    // 6.8.
    if let Some(sheet) = prefab.sprites.get(p.sprite).and_then(|s| s.sheet) {
        p.anim_time += dt;
        let n = sheet.frame_count();
        if n > 0 {
            let k = (p.anim_time / prefab.anim_duration * n as f32).floor() as i64;
            p.frame = if prefab.loop_anim {
                k.rem_euclid(i64::from(n)) as usize
            } else {
                k.clamp(0, i64::from(n) - 1) as usize
            };
        }
    }
    // 6.9.
    p.lifetime_left -= dt;
    !(p.lifetime_left <= 0.0 || p.color[3] == 0 || p.size[0] <= 0.0 || p.size[1] <= 0.0)
}

/// A passable gap of the particle's gap list (§7.2).
fn passable_gap(p: &Particle, env: &Env, vertical: bool, hull: &EnvHull) -> Option<usize> {
    let list = p.gap_hull.and_then(|h| env.hulls.get(h))?;
    let [hx, hy, hw, hh] = hull.rect;
    let (cx, cy) = (hx + hw / 2, hy - hh / 2);
    let [x, y] = p.position;
    list.gaps.iter().copied().find(|&g| {
        let Some(gap) = env.gaps.get(g) else {
            return false;
        };
        if gap.open <= GAP_PASS_OPEN {
            return false;
        }
        let [gx, gy, gw, gh] = gap.rect;
        if vertical {
            if gap.horizontal || !(gx as f32 <= x && x <= (gx + gw) as f32) {
                return false;
            }
            let dir = (gy - cy).signum();
            sign(p.velocity[1]) == dir && sign(y - cy as f32) == dir
        } else {
            if !gap.horizontal {
                return false;
            }
            // Matches original behaviour: the gap's world top mixed with
            // the hidden-frame position.
            let world_top = gy as f32 + env.offset(gap.sub)[1];
            if !(gy as f32 >= y && world_top - gh as f32 <= y) {
                return false;
            }
            let dir = ((gx + gw / 2) - cx).signum();
            sign(p.velocity[0]) == dir && sign(x - cx as f32) == dir
        }
    })
}

/// Collision (§7); false when the particle is deleted.
fn collide(p: &mut Particle, prefab: &ParticlePrefab, env: &Env) -> bool {
    let (friction, restitution) = (prefab.friction, prefab.restitution);
    let r = p.collider;
    let Some(hull) = p.hull.and_then(|h| env.hulls.get(h)).cloned() else {
        // §7.4: outside.
        let Some(h) = env.find_hull_world(p.position, None) else {
            return true;
        };
        if prefab.delete_on_collision {
            return false;
        }
        // Matches original behaviour: pushed out with the hull's hidden
        // rect against the world position.
        let [x, y, w, hh] = env.hulls[h].rect;
        let (cx, cy) = ((x + w / 2) as f32, (y - hh / 2) as f32);
        let (left, top, right, bottom) = (x as f32, y as f32, (x + w) as f32, (y - hh) as f32);
        if p.position[1] < cy {
            p.position[1] = bottom - r[1];
            p.velocity = [
                p.velocity[0] * (1.0 - friction),
                -p.velocity[1] * restitution,
            ];
        } else if p.position[1] > cy {
            p.position[1] = top + r[1];
            p.velocity = [
                p.velocity[0] * (1.0 - friction),
                -p.velocity[1] * restitution,
            ];
        }
        if p.position[0] < cx {
            p.position[0] = left - r[0];
            p.velocity = [
                -p.velocity[0] * restitution,
                p.velocity[1] * (1.0 - friction),
            ];
        } else if p.position[0] > cx {
            p.position[0] = right + r[0];
            p.velocity = [
                -p.velocity[0] * restitution,
                p.velocity[1] * (1.0 - friction),
            ];
        }
        p.velocity = [p.velocity[0] * restitution, p.velocity[1] * restitution];
        return true;
    };
    // §7.1: inside a hull.
    let [x, y, w, hh] = hull.rect;
    let (left, top, right, bottom) = (x as f32, y as f32, (x + w) as f32, (y - hh) as f32);
    for vertical in [true, false] {
        let normal = if vertical {
            if p.velocity[1] < 0.0 && p.position[1] - r[1] < bottom {
                Some(1.0)
            } else if p.velocity[1] > 0.0 && p.position[1] + r[1] > top {
                Some(-1.0)
            } else {
                None
            }
        } else if p.velocity[0] < 0.0 && p.position[0] - r[0] < left {
            Some(1.0)
        } else if p.velocity[0] > 0.0 && p.position[0] + r[0] > right {
            Some(-1.0)
        } else {
            None
        };
        let Some(n) = normal else { continue };
        match passable_gap(p, env, vertical, &hull) {
            Some(_) => {
                // §7.3: into the gap; a new hull when the point is in one.
                let current = p.hull;
                let found = env.find_hull_local(p.position, current);
                if found != current {
                    p.hull = found;
                    p.gap_hull = found;
                }
            }
            None if prefab.delete_on_collision => return false,
            None => {
                if vertical {
                    p.position[1] = if n > 0.0 {
                        p.position[1].max(bottom + r[1])
                    } else {
                        p.position[1].min(top - r[1])
                    };
                    p.velocity = [
                        p.velocity[0] * (1.0 - friction),
                        n * p.velocity[1].abs() * restitution,
                    ];
                } else {
                    p.position[0] = if n > 0.0 {
                        p.position[0].max(left + r[0])
                    } else {
                        p.position[0].min(right - r[0])
                    };
                    p.velocity = [
                        n * p.velocity[0].abs() * restitution,
                        p.velocity[1] * (1.0 - friction),
                    ];
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests;
