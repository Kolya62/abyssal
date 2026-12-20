// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game layer on top of the solver: the bodies of loaded submarines in
//! one physics world, stepped once per fixed tick.
//!
//! Rules: docs/specs/physics.md §1.1 (units), §1.2–§1.4 (world, settings,
//! step), §2 (categories and masks), §3.1–§3.5 and §3.11 (bodies of a loaded
//! sub), §6.1 (order), §6.4 (forces on the sub), §6.5 (world and hidden
//! spaces); docs/specs/submarine-format.md §5 step 3 and §7.1 (hidden
//! position); docs/specs/random.md §6.3 (item density draw);
//! docs/specs/wall-damage.md §2, §3.5, §7.2 and §7.4 (no body with
//! `DisableCollision`; every wall body, damaged or not, and the wall's
//! submarine-body fixture come from `sim::walls::WallGeometry`).
//!
//! Every submarine has one body in **world** space at its world position
//! (walls, hulls, doors and static item bodies as fixtures). Its interior
//! (structures, doors, free items) lives as ordinary bodies in its **hidden**
//! space at H + local coordinates, far away from the level, so the two never
//! touch. The query API converts back to sub-local display units.
//!
//! Character bodies are built and owned by `sim::characters` in this
//! scene's solver; [`PhysicsScene::step_with`] runs their collision
//! handler. Not done yet: level bodies, item water forces and sub
//! transitions, the submarine body's own collision handler (character entry
//! through gaps, impacts on the sub), docking joints, the out-of-bounds
//! forces of §6.4.

use std::collections::HashMap;

use abyssal_content::prefabs::{
    BodyDef as ItemBodySpec, DoorDef, ItemBodyType, ItemPrefab, MapPrefabs, StairDirection,
    StructurePrefab,
};
use abyssal_core::random::{GameRng, NetRandom};
use abyssal_physics::settings::GAME_STEP;
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, CircleShape, ContactListener, Filter, FixtureDef, FixtureHandle,
    NoListener, PhysicsError, PolygonShape, Shape, Vec2, World as Solver, WorldDef,
};

use crate::entities::{EntityKind, Item, MapEntity, Rect, Structure};
use crate::sim::walls::{self, WallGeometry};
use crate::{EntityId, Submarine, World};

/// Collision categories and the masks the game uses (physics.md §2.1, §2.3).
pub mod category {
    /// No category.
    pub const NONE: u32 = 0;
    /// Interior walls, doors, submarine body fixtures (`wall`, `structure`).
    pub const WALL: u32 = 0x001;
    /// Characters and damageable items (`character`).
    pub const CHARACTER: u32 = 0x002;
    /// Platforms (`platform`).
    pub const PLATFORM: u32 = 0x004;
    /// Stairs (`stairs`).
    pub const STAIRS: u32 = 0x008;
    /// Ordinary items (`item`).
    pub const ITEM: u32 = 0x010;
    /// Items that block projectiles (`itemblocking`).
    pub const ITEM_BLOCKING: u32 = 0x020;
    /// Projectiles and swinging melee weapons (`projectile`).
    pub const PROJECTILE: u32 = 0x040;
    /// Level geometry (`level`).
    pub const LEVEL: u32 = 0x080;
    /// Sensor over damaged walls (`repair`).
    pub const REPAIRABLE_WALL: u32 = 0x100;
    /// Server-only limb copies.
    pub const LAG_COMPENSATION: u32 = 0x200;
    /// Every usable bit (`all`).
    pub const ALL: u32 = 0x7FFF_FFFF;

    /// What an ordinary item collides with.
    pub const DEFAULT_ITEM_COLLIDES_WITH: u32 = WALL | LEVEL | PLATFORM | REPAIRABLE_WALL;
    /// What the submarine body collides with.
    pub const SUBMARINE_COLLIDES_WITH: u32 = ITEM | LEVEL | CHARACTER | PROJECTILE | WALL;
    /// What an interior door body collides with.
    pub const DOOR_COLLIDES_WITH: u32 = CHARACTER | ITEM | ITEM_BLOCKING | PROJECTILE;

    /// The category of an XML name (case-insensitive); `None` for unknown
    /// names (§2.1).
    pub fn from_name(name: &str) -> Option<u32> {
        let n = name.trim().to_ascii_lowercase();
        Some(match n.as_str() {
            "wall" | "structure" => WALL,
            "character" => CHARACTER,
            "platform" => PLATFORM,
            "stairs" => STAIRS,
            "item" => ITEM,
            "itemblocking" => ITEM_BLOCKING,
            "projectile" => PROJECTILE,
            "level" => LEVEL,
            "repair" => REPAIRABLE_WALL,
            "all" => ALL,
            _ => return None,
        })
    }
}

/// Display → sim: multiply by the single-precision 1/100 (§1.1).
pub const DISPLAY_TO_SIM: f32 = 0.01;
/// Sim → display.
pub const SIM_TO_DISPLAY: f32 = 100.0;
/// Density of water-neutral bodies, the default body density.
pub const NEUTRAL_DENSITY: f32 = 10.0;
/// Smallest item body density.
pub const MIN_DENSITY: f32 = 0.01;

const SUB_WALL_DENSITY: f32 = 50.0;
const SUB_HULL_DENSITY: f32 = 100.0;
const SUB_DOOR_DENSITY: f32 = 5.0;
const SUB_STATIC_ITEM_DENSITY: f32 = 5.0;
const SUB_FRICTION: f32 = 0.2;
const STRUCTURE_DENSITY: f32 = 1.5;
const WALL_FRICTION: f32 = 0.5;
const STAIR_FRICTION: f32 = 0.8;
const STAIR_THICKNESS: f32 = 10.0;
const MAX_STAIR_ANGLE: f32 = 75.0;
const DOOR_DENSITY: f32 = 1.5;
/// Matches original behaviour: interior door body friction (doors.md §1.2).
const DOOR_FRICTION: f32 = 0.5;
// Matches original behaviour: neutral ballast fraction and drag factors (§6.4).
const NEUTRAL_BALLAST: f32 = 0.07;
const DRAG_X: f32 = 0.01;
const DRAG_Y: f32 = 0.05;
const DRAG_MAX: f32 = 0.1;
// Matches original behaviour: force helper limits (§6.6).
const MAX_FORCE: f32 = 1e10;
const DEFAULT_SPEED_CAP: f32 = 64.0;

/// Converts a display-unit point to sim units.
pub fn to_sim(p: [f32; 2]) -> Vec2 {
    Vec2::new(p[0] * DISPLAY_TO_SIM, p[1] * DISPLAY_TO_SIM)
}

/// Converts a sim-unit point to display units.
pub fn to_display(p: Vec2) -> [f32; 2] {
    [p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY]
}

/// Where an item body is, for drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemTransform {
    /// Body origin in sub-local display units, Y up (the space of the
    /// entity rects).
    pub position: [f32; 2],
    /// Body angle in radians, counter-clockwise with Y up.
    pub rotation: f32,
}

/// Choices that the specs leave to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SceneOptions {
    /// Apply buoyancy, drag and device forces to the submarine bodies
    /// (§6.4). The original always does, also without a level (§6.4.1);
    /// the viewer turns it on and neutralises the ballast like the sub
    /// editor's test mode. Off by default so tests and tools that do not
    /// simulate ballast keep the sub body at rest. Interior bodies are
    /// unaffected either way.
    pub submarine_forces: bool,
    /// Height of the loaded level in display units (0 without a level);
    /// moves the hidden positions up (submarine-format.md §5 step 3).
    pub level_height: f32,
}

#[derive(Debug, Clone)]
struct SubState {
    body: Option<BodyHandle>,
    /// Hidden position H in display units.
    hidden: [f32; 2],
    is_static: bool,
    /// Sum of hull areas and of hull water (display units²).
    volume: f32,
    water: f32,
}

#[derive(Debug, Clone, Copy)]
struct ItemState {
    sub: usize,
    body: BodyHandle,
    /// Body position at creation (sim units, hidden space).
    start: Vec2,
    /// Transform at creation: the rect centre, angle 0.
    rest: ItemTransform,
}

impl ItemState {
    /// Sub-local transform from the body's displacement since creation, so
    /// the large hidden offset does not cost precision (a body at rest
    /// reports exactly its rect centre).
    fn transform(&self, solver: &Solver) -> Option<ItemTransform> {
        let b = solver.body(self.body)?;
        let p = b.position();
        Some(ItemTransform {
            position: [
                self.rest.position[0] + (p.x - self.start.x) * SIM_TO_DISPLAY,
                self.rest.position[1] + (p.y - self.start.y) * SIM_TO_DISPLAY,
            ],
            rotation: b.angle(),
        })
    }
}

/// The solver world with the bodies of every loaded submarine.
pub struct PhysicsScene {
    solver: Solver,
    subs: Vec<SubState>,
    items: HashMap<EntityId, ItemState>,
    dynamic: Vec<EntityId>,
    bodies: HashMap<EntityId, BodyHandle>,
    /// Doors' outside fixtures on the sub body and the filter when solid.
    door_outside: HashMap<EntityId, (FixtureHandle, Filter)>,
    /// Every interior body of a wall or platform, in creation order
    /// (several after holes, `wall-damage.md` §7.2).
    wall_bodies: HashMap<EntityId, Vec<BodyHandle>>,
    options: SceneOptions,
    ticks: u64,
    issues: Vec<String>,
}

impl std::fmt::Debug for PhysicsScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhysicsScene")
            .field("bodies", &self.solver.body_count())
            .field("submarines", &self.subs.len())
            .field("dynamic_items", &self.dynamic.len())
            .field("ticks", &self.ticks)
            .finish_non_exhaustive()
    }
}

/// A rotated rectangle in display units (sub-local centre, half sizes,
/// counter-clockwise angle).
#[derive(Debug, Clone, Copy, PartialEq)]
struct BoxGeom {
    center: [f32; 2],
    half: [f32; 2],
    angle: f32,
}

/// The hidden position of every loaded sub, in load order
/// (submarine-format.md §5 step 3, physics.md §3.11).
pub fn hidden_positions(world: &World, level_height: f32) -> Vec<[f32; 2]> {
    let borders: Vec<f32> = world.submarines.iter().map(border_height).collect();
    (0..world.submarines.len())
        .map(|i| {
            let mut x = -50_000.0f32;
            let mut y = 10_000.0f32 + level_height;
            for (j, height) in borders.iter().enumerate().take(i + 1) {
                x = -x;
                // This sub's own borders are still empty while H is chosen.
                y += if j < i { *height } else { 0.0 } + 5_000.0;
            }
            [x, y]
        })
        .collect()
}

/// Height of the hulls' bounding box (0 without hulls).
fn border_height(sub: &Submarine) -> f32 {
    hull_bounds(sub).map_or(0.0, |r| r.h as f32)
}

/// Bounding box of the sub's hulls in sub-local display units.
pub fn hull_bounds(sub: &Submarine) -> Option<Rect> {
    let mut hulls = sub
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .map(|e| e.rect);
    let first = hulls.next()?;
    let (mut left, mut right, mut top, mut bottom) =
        (first.x, first.x + first.w, first.y, first.bottom());
    for r in hulls {
        left = left.min(r.x);
        right = right.max(r.x + r.w);
        top = top.max(r.y);
        bottom = bottom.min(r.bottom());
    }
    Some(Rect {
        x: left,
        y: top,
        w: right - left,
        h: top - bottom,
    })
}

/// Shapes for a width/height/radius triple in sim units, centred on
/// `center` in body coordinates (§3.1): radius only → circle; radius and
/// width > height → horizontal capsule; radius otherwise → vertical
/// capsule; else a rectangle.
pub(crate) fn body_shapes(w: f32, h: f32, r: f32, center: Vec2) -> Result<Vec<Shape>, String> {
    let invalid = || format!("invalid body size (width {w}, height {h}, radius {r})");
    let rect = |hw: f32, hh: f32| {
        PolygonShape::new_oriented_box(hw, hh, center, 0.0)
            .map(Shape::from)
            .map_err(|_| invalid())
    };
    let circle = |offset: Vec2| {
        CircleShape::new(r, center + offset)
            .map(Shape::from)
            .map_err(|_| invalid())
    };
    if r > 0.0 {
        if w <= 0.0 && h <= 0.0 {
            return Ok(vec![circle(Vec2::ZERO)?]);
        }
        // UNVERIFIED: the order of the two circles (mass summation order).
        if w > h {
            return Ok(vec![
                rect(w / 2.0, r)?,
                circle(Vec2::new(w / 2.0, 0.0))?,
                circle(Vec2::new(-w / 2.0, 0.0))?,
            ]);
        }
        return Ok(vec![
            rect(r, h / 2.0)?,
            circle(Vec2::new(0.0, h / 2.0))?,
            circle(Vec2::new(0.0, -h / 2.0))?,
        ]);
    }
    if w > 0.0 && h > 0.0 {
        return Ok(vec![rect(w / 2.0, h / 2.0)?]);
    }
    Err(invalid())
}

/// The body rectangle of an undamaged wall or platform in sub-local
/// display units: centre, size and counter-clockwise angle in radians
/// (`wall-damage.md` §3.5, §7.2; physics.md §3.11). Light and sight
/// shadows of structures use the same rectangle (`world-rendering.md` §4.7).
pub fn structure_body_rect(
    e: &MapEntity,
    s: &Structure,
    p: &StructurePrefab,
) -> ([f32; 2], [f32; 2], f32) {
    let b = wall_geometry(e, s, p).whole_body();
    (b.center, [b.size[0] as f32, b.size[1] as f32], b.angle)
}

fn wall_geometry(e: &MapEntity, s: &Structure, p: &StructurePrefab) -> WallGeometry {
    WallGeometry::new(e.rect, p, s.flipped, s.rotation, e.scale)
}

/// The wall's fixture rectangle on the submarine body: exact float body
/// size, centre and angle of `wall-damage.md` §3.5 (physics.md §3.3).
fn submarine_wall_box(e: &MapEntity, s: &Structure, p: &StructurePrefab) -> BoxGeom {
    let (center, size, angle) = wall_geometry(e, s, p).submarine_fixture();
    BoxGeom {
        center,
        half: [size[0] / 2.0, size[1] / 2.0],
        angle,
    }
}

/// Filter of a wall or platform body; the full-rect body of a damaged wall
/// is a RepairableWall (`wall-damage.md` §7.2 step 4).
fn wall_filter(platform: bool, repairable: bool) -> Filter {
    Filter {
        categories: if repairable {
            category::REPAIRABLE_WALL
        } else if platform {
            category::PLATFORM
        } else {
            category::WALL
        },
        mask: category::ALL,
        group: 0,
    }
}

/// The slope rectangle of a staircase (physics.md §3.4.1): anchored to the
/// rect bottom (the rect top when flipped in Y), the full rect width long.
/// The original's leaked extra stair bodies (§3.4.1 quirk) are not built.
fn stair_box(e: &MapEntity, s: &Structure, p: &StructurePrefab) -> BoxGeom {
    let a = p.stair_angle.min(MAX_STAIR_ANGLE).to_radians();
    let [flip_x, flip_y] = s.flipped;
    // Each flip toggles the direction.
    let mut left = matches!(p.stair_direction, StairDirection::Left);
    if flip_x {
        left = !left;
    }
    if flip_y {
        left = !left;
    }
    let big_r = walls::rotation_from_degrees(s.rotation);
    let r = if flip_x != flip_y { -big_r } else { big_r };
    let (x, y, w, h) = (
        e.rect.x as f32,
        e.rect.y as f32,
        e.rect.w as f32,
        e.rect.h as f32,
    );
    let length = (f64::from(w) / f64::from(a).cos()) as f32;
    let rise = w * a.tan();
    let rotate = |v: [f32; 2], angle: f32| {
        let (sn, cs) = angle.sin_cos();
        [v[0] * cs - v[1] * sn, v[0] * sn + v[1] * cs]
    };
    let mut d = rotate([0.0, rise / 2.0 - h / 2.0], -r);
    if flip_y {
        d = [-d[0], -d[1]];
    }
    let mut o = p.body_offset;
    if big_r != 0.0 {
        o = rotate(o, -big_r);
    }
    if flip_x {
        o[0] = -o[0];
    }
    if flip_y {
        o[1] = -o[1];
    }
    let center = [
        x + w / 2.0 + d[0] + o[0] * e.scale,
        y - h / 2.0 + d[1] + o[1] * e.scale,
    ];
    BoxGeom {
        center,
        half: [length / 2.0, STAIR_THICKNESS / 2.0],
        angle: if left { -a } else { a } - r,
    }
}

/// The door body rectangle: the leaf sprite × instance scale, centred on
/// the item rect with integer truncation (doors.md §3.1). Without a leaf
/// sprite the item rect is used.
fn door_geom(rect: &Rect, door: &DoorDef, scale: f32) -> BoxGeom {
    let Some([sw, sh]) = door.sprite.as_ref().map(|s| s.source_size()) else {
        return rect_box(rect);
    };
    let dw = (sw * scale) as i32;
    let dh = (sh * scale) as i32;
    let dx = rect.x + rect.w / 2 - (sw / 2.0 * scale) as i32;
    let dy = rect.y - rect.h / 2 + (sh / 2.0 * scale) as i32;
    BoxGeom {
        center: [(dx + dw / 2) as f32, (dy - dh / 2) as f32],
        half: [dw.max(1) as f32 / 2.0, dh.max(1) as f32 / 2.0],
        angle: 0.0,
    }
}

fn rect_box(rect: &Rect) -> BoxGeom {
    BoxGeom {
        center: rect.center(),
        half: [rect.w as f32 / 2.0, rect.h as f32 / 2.0],
        angle: 0.0,
    }
}

/// True for the sub types whose body is static (§3.3).
fn is_static_sub(sub: &Submarine) -> bool {
    ["outpost", "outpostmodule", "ruin"]
        .iter()
        .any(|t| sub.sub_type.eq_ignore_ascii_case(t))
}

/// Does a loaded item get a free body (physics.md §3.11)?
fn has_free_body(e: &MapEntity, item: &Item, prefab: &ItemPrefab) -> bool {
    let connected_wire = prefab.wire.is_some() && item.wire_links > 0;
    !(e.disabled || item.attached || item.container.is_some() || connected_wire)
}

/// Categories and mask of an item body (physics.md §2.3, §3.2).
fn item_filter(spec: &ItemBodySpec, prefab: &ItemPrefab, item: &Item) -> Filter {
    let damageable = prefab.damaged_by_projectiles
        || prefab.damaged_by_melee_weapons
        || prefab.damaged_by_repair_tools;
    item_body_filter(spec, damageable, item.condition)
}

/// Categories and mask of an item body from its `<Body>`, whether the item
/// can be damaged by projectiles, melee weapons or repair tools, and its
/// condition (physics.md §2.3, §3.2).
pub fn item_body_filter(spec: &ItemBodySpec, damageable: bool, condition: f32) -> Filter {
    use category::*;
    if spec.ignore_collision {
        return Filter {
            categories: NONE,
            mask: NONE,
            group: 0,
        };
    }
    let mut categories = ITEM;
    let mut mask = DEFAULT_ITEM_COLLIDES_WITH;
    match spec.collision_category.as_deref() {
        Some(name) => {
            if let Some(c) = from_name(name) {
                categories = c;
            }
        }
        None if damageable && condition > 0.0 => {
            categories = CHARACTER;
            mask |= PROJECTILE;
        }
        None => {}
    }
    if let Some(list) = &spec.collides_with {
        mask = list
            .iter()
            .filter_map(|n| from_name(n))
            .fold(NONE, |a, b| a | b);
    }
    if spec.collision_category.is_some() && categories & CHARACTER != 0 {
        mask |= PROJECTILE;
    }
    Filter {
        categories,
        mask,
        group: 0,
    }
}

/// Density of an item body: the `mindensity`/`maxdensity` draw seeded with
/// the entity id when min < max (random.md §6.3), clamped to ≥ 0.01.
pub fn item_density(spec: &ItemBodySpec, id: EntityId) -> f32 {
    let mut density = spec.density;
    if let (Some(min), Some(max)) = (spec.min_density, spec.max_density)
        && min < max
    {
        let mut rng = NetRandom::new(i32::from(id.0));
        let t = rng.next_double() as f32;
        density = min + (max - min) * t;
    }
    density.max(MIN_DENSITY)
}

/// Limits a force like the game's force helper (§6.6): rejects absurd
/// values, and reduces a speeding-up force so the speed along it stays at
/// most `cap` after one step; slowing forces pass unchanged. UNVERIFIED in
/// detail (physics.md §6.6 summarises the helper).
pub(crate) fn limit_force(force: Vec2, velocity: Vec2, mass: f32, cap: f32) -> Option<Vec2> {
    if !force.is_valid() || force.x.abs() > MAX_FORCE || force.y.abs() > MAX_FORCE {
        return None;
    }
    let length = force.length();
    if length <= 0.0 || mass <= 0.0 {
        return Some(force);
    }
    let dir = Vec2::new(force.x / length, force.y / length);
    let along = velocity.x * dir.x + velocity.y * dir.y;
    if along < 0.0 {
        return Some(force);
    }
    let next = along + length / mass * GAME_STEP;
    if next <= cap {
        return Some(force);
    }
    let allowed = (cap - along).max(0.0) * mass / GAME_STEP;
    Some(Vec2::new(dir.x * allowed, dir.y * allowed))
}

impl PhysicsScene {
    /// Builds the bodies of every submarine of `world` with the default
    /// options.
    pub fn new(world: &World, prefabs: &MapPrefabs) -> Self {
        Self::with_options(world, prefabs, SceneOptions::default())
    }

    /// Builds the bodies of every submarine of `world`.
    pub fn with_options(world: &World, prefabs: &MapPrefabs, options: SceneOptions) -> Self {
        let mut scene = Self {
            // The game's settings: gravity (0, −9.82), 1/1 iterations, no
            // continuous collision, sleeping allowed (§1.2, §1.3).
            solver: Solver::new(WorldDef::default()),
            subs: Vec::new(),
            items: HashMap::new(),
            dynamic: Vec::new(),
            bodies: HashMap::new(),
            door_outside: HashMap::new(),
            wall_bodies: HashMap::new(),
            options,
            ticks: 0,
            issues: Vec::new(),
        };
        let hidden = hidden_positions(world, options.level_height);
        for (index, sub) in world.submarines.iter().enumerate() {
            let h = hidden.get(index).copied().unwrap_or([0.0; 2]);
            scene.build_submarine(index, sub, h, prefabs);
        }
        scene
    }

    fn issue(&mut self, sub: &Submarine, id: EntityId, message: impl std::fmt::Display) {
        let text = format!("{}: entity {}: {message}", sub.name, id.0);
        tracing::warn!("{text}");
        self.issues.push(text);
    }

    fn build_submarine(
        &mut self,
        index: usize,
        sub: &Submarine,
        h: [f32; 2],
        prefabs: &MapPrefabs,
    ) {
        let (mut volume, mut water) = (0.0f32, 0.0f32);
        for e in &sub.entities {
            if let EntityKind::Hull(hull) = &e.kind {
                volume += e.rect.w as f32 * e.rect.h as f32;
                water += hull.water;
            }
        }
        // Interior bodies are created as the entities are (load step 5),
        // the submarine body after them (step 8).
        for e in &sub.entities {
            let result = match &e.kind {
                EntityKind::Structure(s) => match prefabs.structures.get(s.prefab) {
                    Some(p) if !e.disabled => self.structure_body(e, s, p, h),
                    _ => Ok(()),
                },
                EntityKind::Item(item) => match prefabs.items.get(item.prefab) {
                    Some(p) if !e.disabled => self.item_bodies(index, e, item, p, h),
                    _ => Ok(()),
                },
                _ => Ok(()),
            };
            if let Err(message) = result {
                self.issue(sub, e.id, message);
            }
        }
        let is_static = is_static_sub(sub) || hull_bounds(sub).is_none();
        let body = match self.build_submarine_body(sub, h, is_static, prefabs) {
            Ok(b) => Some(b),
            Err(message) => {
                self.issue(sub, sub.id, message);
                None
            }
        };
        self.subs.push(SubState {
            body,
            hidden: h,
            is_static,
            volume,
            water,
        });
    }

    fn static_box(
        &mut self,
        geom: BoxGeom,
        h: [f32; 2],
        fixture: impl FnOnce(FixtureDef) -> FixtureDef,
        id: EntityId,
        enabled: bool,
    ) -> Result<BodyHandle, String> {
        let shape =
            PolygonShape::new_box(geom.half[0] * DISPLAY_TO_SIM, geom.half[1] * DISPLAY_TO_SIM)
                .map_err(|e| format!("invalid body rectangle: {e}"))?;
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                position: to_sim([h[0] + geom.center[0], h[1] + geom.center[1]]),
                angle: geom.angle,
                enabled,
                user_data: u64::from(id.0),
                find_new_contacts: false,
                ..BodyDef::default()
            })
            .map_err(|e| e.to_string())?;
        self.solver
            .create_fixture(body, fixture(FixtureDef::new(shape)))
            .map_err(|e| e.to_string())?;
        self.bodies.insert(id, body);
        Ok(body)
    }

    /// Makes every fixture of a body a sensor or not.
    fn set_body_sensor(&mut self, body: BodyHandle, sensor: bool) {
        let fixtures: Vec<FixtureHandle> = self
            .solver
            .body(body)
            .map(|b| b.fixtures().to_vec())
            .unwrap_or_default();
        for fh in fixtures {
            if let Err(e) = self.solver.set_sensor(fh, sensor) {
                tracing::warn!("sensor change failed: {e}");
            }
        }
    }

    /// Interior wall, platform or stair body (§3.4).
    fn structure_body(
        &mut self,
        e: &MapEntity,
        s: &Structure,
        p: &StructurePrefab,
        h: [f32; 2],
    ) -> Result<(), String> {
        if p.is_stairs() {
            let filter = Filter {
                categories: category::STAIRS,
                mask: category::ALL,
                group: 0,
            };
            self.static_box(
                stair_box(e, s, p),
                h,
                |f| {
                    f.density(STRUCTURE_DENSITY)
                        .friction(STAIR_FRICTION)
                        .filter(filter)
                },
                e.id,
                true,
            )?;
        } else if p.body && !s.disable_collision {
            // wall-damage.md §2: `DisableCollision` walls own no body.
            // §7.2 builds every wall body, damaged or not; loaded damage
            // leaves holes from the start (§10.1 step 4).
            for b in &walls::loaded_bodies(e, s, p) {
                self.wall_body(e.id, b, p.platform, h)?;
            }
        }
        Ok(())
    }

    /// One body of a wall built from its sections (`wall-damage.md` §7.2
    /// step 3–4): static, density 1.5, friction 0.5, wall events, no new
    /// contact search. The first body is the wall's [`Self::body`].
    fn wall_body(
        &mut self,
        id: EntityId,
        b: &walls::WallBody,
        platform: bool,
        h: [f32; 2],
    ) -> Result<BodyHandle, String> {
        let geom = BoxGeom {
            center: b.center,
            half: [b.size[0] as f32 / 2.0, b.size[1] as f32 / 2.0],
            angle: b.angle,
        };
        let body = self.static_box(
            geom,
            h,
            |f| {
                f.density(STRUCTURE_DENSITY)
                    .friction(WALL_FRICTION)
                    .filter(wall_filter(platform, b.repairable))
            },
            id,
            true,
        )?;
        self.solver
            .set_body_events(body, true)
            .map_err(|e| e.to_string())?;
        let list = self.wall_bodies.entry(id).or_default();
        if let Some(&first) = list.first() {
            self.bodies.insert(id, first);
        }
        list.push(body);
        Ok(body)
    }

    /// Replaces every interior body of a wall with the given bodies
    /// (`wall-damage.md` §7.2 steps 1–4), positioned in submarine `sub`'s
    /// hidden space. Invalid sizes are reported and skipped.
    pub fn rebuild_wall_bodies(
        &mut self,
        id: EntityId,
        sub: usize,
        platform: bool,
        bodies: &[walls::WallBody],
    ) {
        let Some(h) = self.hidden_position(sub) else {
            return;
        };
        for old in self.wall_bodies.remove(&id).unwrap_or_default() {
            if let Err(e) = self.solver.destroy_body(old, &mut NoListener) {
                tracing::warn!("wall {}: {e}", id.0);
            }
        }
        self.bodies.remove(&id);
        for b in bodies {
            if let Err(message) = self.wall_body(id, b, platform, h) {
                let text = format!("wall {}: {message}", id.0);
                tracing::warn!("{text}");
                self.issues.push(text);
            }
        }
    }

    /// Every interior body of a wall or platform, in creation order.
    pub fn wall_bodies(&self, id: EntityId) -> &[BodyHandle] {
        self.wall_bodies.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Door body (§3.5) and the `<Body>` of an item (§3.2).
    fn item_bodies(
        &mut self,
        sub: usize,
        e: &MapEntity,
        item: &Item,
        p: &ItemPrefab,
        h: [f32; 2],
    ) -> Result<(), String> {
        if let Some(door) = &p.door {
            // doors.md §3.4 step 5, §7.2, §4.5: a broken door is closed and a
            // sensor; otherwise the body is off only while fully open.
            let broken = item.condition <= 0.0;
            let enabled = door.impassable || broken || !item.door_open;
            let filter = Filter {
                categories: category::WALL,
                mask: category::DOOR_COLLIDES_WITH,
                group: 0,
            };
            let body = self.static_box(
                door_geom(&e.rect, door, e.scale),
                h,
                |f| {
                    f.density(DOOR_DENSITY)
                        .friction(DOOR_FRICTION)
                        .filter(filter)
                },
                e.id,
                enabled,
            )?;
            if broken && !door.impassable {
                self.set_body_sensor(body, true);
            }
        }
        let Some(spec) = &p.body else {
            return Ok(());
        };
        if !has_free_body(e, item, p) {
            return Ok(());
        }
        let scale = e.scale;
        let shapes = body_shapes(
            spec.width * scale * DISPLAY_TO_SIM,
            spec.height * scale * DISPLAY_TO_SIM,
            spec.radius * scale * DISPLAY_TO_SIM,
            Vec2::ZERO,
        )?;
        let density = item_density(spec, e.id);
        if !density.is_finite() {
            return Err("body density is not finite".to_owned());
        }
        let body_type = match spec.body_type {
            ItemBodyType::Static => BodyType::Static,
            ItemBodyType::Kinematic => BodyType::Kinematic,
            ItemBodyType::Dynamic => BodyType::Dynamic,
        };
        let c = e.rect.center();
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type,
                position: to_sim([h[0] + c[0], h[1] + c[1]]),
                angle: 0.0,
                linear_damping: spec.linear_damping,
                angular_damping: spec.angular_damping,
                // The library ignores a non-finite gravity scale (§3.2).
                gravity_scale: if spec.gravity_scale.is_finite() {
                    spec.gravity_scale
                } else {
                    1.0
                },
                user_data: u64::from(e.id.0),
                find_new_contacts: false,
                ..BodyDef::default()
            })
            .map_err(|e| e.to_string())?;
        let filter = item_filter(spec, p, item);
        for shape in shapes {
            self.solver
                .create_fixture(
                    body,
                    FixtureDef::new(shape)
                        .density(density)
                        .friction(spec.friction)
                        .restitution(spec.restitution)
                        .filter(filter)
                        .events(true),
                )
                .map_err(|e| e.to_string())?;
        }
        let start = self
            .solver
            .body(body)
            .map(|b| b.position())
            .ok_or_else(|| "body vanished".to_owned())?;
        let rest = ItemTransform {
            position: c,
            rotation: 0.0,
        };
        self.items.insert(
            e.id,
            ItemState {
                sub,
                body,
                start,
                rest,
            },
        );
        self.bodies.insert(e.id, body);
        if body_type == BodyType::Dynamic {
            self.dynamic.push(e.id);
        }
        Ok(())
    }

    /// The submarine body (§3.3), placed at H and then at the sub's world
    /// position.
    fn build_submarine_body(
        &mut self,
        sub: &Submarine,
        h: [f32; 2],
        is_static: bool,
        prefabs: &MapPrefabs,
    ) -> Result<BodyHandle, PhysicsError> {
        let body = self.solver.create_body(&BodyDef {
            body_type: if is_static {
                BodyType::Static
            } else {
                BodyType::Dynamic
            },
            position: to_sim(h),
            enabled: false,
            user_data: u64::from(sub.id.0),
            find_new_contacts: false,
            ..BodyDef::default()
        })?;
        self.solver.set_collision_categories(body, category::WALL)?;
        self.solver
            .set_collides_with(body, category::SUBMARINE_COLLIDES_WITH)?;
        let filter = Filter {
            categories: category::WALL,
            mask: category::SUBMARINE_COLLIDES_WITH,
            group: 0,
        };
        // The fixture's user value is the entity it stands for, so collision
        // handlers can tell hull fixtures apart (ragdoll.md §8.2).
        let fixture = |shape: Shape, density: f32, filter: Filter, id: EntityId| {
            let mut def = FixtureDef::new(shape)
                .density(density)
                .friction(SUB_FRICTION)
                .restitution(0.0)
                .filter(filter)
                .events(true);
            def.user_data = u64::from(id.0);
            def
        };
        let rotated = |g: BoxGeom| {
            PolygonShape::new_oriented_box(
                g.half[0] * DISPLAY_TO_SIM,
                g.half[1] * DISPLAY_TO_SIM,
                to_sim(g.center),
                g.angle,
            )
            .map(Shape::from)
        };
        let mut shapes: Vec<(Result<Shape, String>, f32, Filter, EntityId)> = Vec::new();
        // Doors' outside fixtures and their solid filter (doors.md §3.3).
        let mut door_filters: Vec<(EntityId, Filter)> = Vec::new();
        if hull_bounds(sub).is_none() {
            let unit = PolygonShape::new_box(0.5 * DISPLAY_TO_SIM, 0.5 * DISPLAY_TO_SIM)
                .map(Shape::from)
                .map_err(|e| e.to_string());
            shapes.push((unit, 1.0, filter, sub.id));
        } else {
            for e in &sub.entities {
                if let EntityKind::Structure(s) = &e.kind
                    && let Some(p) = prefabs.structures.get(s.prefab)
                    && p.body
                    && !p.platform
                    && !p.is_stairs()
                {
                    let shape = rotated(submarine_wall_box(e, s, p)).map_err(|e| e.to_string());
                    shapes.push((shape, SUB_WALL_DENSITY, filter, e.id));
                }
            }
            for e in &sub.entities {
                if matches!(e.kind, EntityKind::Hull(_)) {
                    let shape = rotated(rect_box(&e.rect)).map_err(|e| e.to_string());
                    shapes.push((shape, SUB_HULL_DENSITY, filter, e.id));
                }
            }
            for e in &sub.entities {
                if let EntityKind::Item(item) = &e.kind
                    && prefabs
                        .items
                        .get(item.prefab)
                        .is_some_and(|p| p.door.is_some())
                {
                    let Some(door) = prefabs.items.get(item.prefab).and_then(|p| p.door.as_ref())
                    else {
                        continue;
                    };
                    // doors.md §3.3: the interior body's size at the item centre.
                    let open = item.door_open || item.condition <= 0.0;
                    let solid = door.impassable && item.condition > 0.0;
                    let door_filter = Filter {
                        mask: if open && !solid {
                            category::NONE
                        } else {
                            filter.mask
                        },
                        ..filter
                    };
                    let mut geom = door_geom(&e.rect, door, e.scale);
                    geom.center = e.rect.center();
                    let shape = rotated(geom).map_err(|e| e.to_string());
                    door_filters.push((e.id, filter));
                    shapes.push((shape, SUB_DOOR_DENSITY, door_filter, e.id));
                }
            }
            for e in &sub.entities {
                if let EntityKind::Item(item) = &e.kind
                    && let Some(sb) = prefabs.items.get(item.prefab).and_then(|p| p.static_body)
                {
                    let k = e.scale * DISPLAY_TO_SIM;
                    match body_shapes(
                        sb.width * k,
                        sb.height * k,
                        sb.radius * k,
                        to_sim(e.rect.center()),
                    ) {
                        Ok(list) => {
                            for shape in list {
                                shapes.push((Ok(shape), SUB_STATIC_ITEM_DENSITY, filter, e.id));
                            }
                        }
                        Err(message) => shapes.push((Err(message), 0.0, filter, e.id)),
                    }
                }
            }
        }
        let mut failed = Vec::new();
        for (shape, density, filter, id) in shapes {
            match shape {
                Ok(shape) => {
                    let fh = self
                        .solver
                        .create_fixture(body, fixture(shape, density, filter, id))?;
                    if let Some((_, solid)) = door_filters.iter().find(|(d, _)| *d == id) {
                        self.door_outside.insert(id, (fh, *solid));
                    }
                }
                Err(message) => failed.push((id, message)),
            }
        }
        for (id, message) in failed {
            self.issue(sub, id, format!("submarine body fixture: {message}"));
        }
        self.solver.set_enabled(body, true, &mut NoListener)?;
        self.solver.set_fixed_rotation(body, true)?;
        self.solver.set_awake(body, true)?;
        self.solver.set_sleeping_allowed(body, false)?;
        self.solver.set_ignore_gravity(body, true)?;
        self.solver.set_body_events(body, true)?;
        // Positioning the sub sets the body transform with rotation 0 and
        // runs a pair search (D28).
        self.solver.set_transform(body, to_sim(sub.position), 0.0)?;
        Ok(body)
    }

    /// One fixed tick of the physics part of the tick order (ADR 0011,
    /// physics.md §6.1): submarine bodies (forces, if enabled), then one
    /// world step of 1/60 s.
    pub fn step(&mut self) {
        self.step_with(&mut NoListener);
    }

    /// [`Self::step`] with a contact listener for the collision handlers of
    /// the step (physics.md §6.2; characters, ragdoll.md §8).
    pub fn step_with<L: ContactListener + ?Sized>(&mut self, listener: &mut L) {
        if self.options.submarine_forces {
            for i in 0..self.subs.len() {
                self.apply_submarine_forces(i);
            }
        }
        self.solver.step(GAME_STEP, listener);
        self.ticks += 1;
    }

    /// Sets the summed hull water of submarine `index` (display units²),
    /// the input of its buoyancy (§6.4).
    pub fn set_submarine_water(&mut self, index: usize, water: f32) {
        if let Some(state) = self.subs.get_mut(index)
            && water.is_finite()
        {
            state.water = water;
        }
    }

    /// A device force on submarine `index` (engines, `engine-steering.md`
    /// §4.4) through the force helper of §6.6: ignored on static bodies and
    /// when |force|² < 0.01, reduced so the speed along it stays ≤ 64 m/s.
    /// Gated by [`SceneOptions::submarine_forces`] like buoyancy and drag,
    /// so a level-less view does not drift. Returns true when applied.
    pub fn apply_submarine_force(&mut self, index: usize, force: Vec2) -> bool {
        // Matches original behaviour: forces this small are skipped.
        const MIN_FORCE_SQUARED: f32 = 0.01;
        if !self.options.submarine_forces || force.length_squared() < MIN_FORCE_SQUARED {
            return false;
        }
        let Some(state) = self.subs.get(index) else {
            return false;
        };
        let Some(handle) = state.body.filter(|_| !state.is_static) else {
            return false;
        };
        let Some(body) = self.solver.body(handle) else {
            return false;
        };
        if body.body_type() != BodyType::Dynamic {
            return false;
        }
        let Some(f) = limit_force(
            force,
            body.linear_velocity(),
            body.mass(),
            DEFAULT_SPEED_CAP,
        ) else {
            tracing::warn!("device force on submarine {index} rejected (invalid value)");
            return false;
        };
        match self.solver.apply_force_at_origin(handle, f) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("device force rejected: {e}");
                false
            }
        }
    }

    /// Buoyancy and drag of §6.4 (no docked subs, no level bounds, no
    /// "force upwards" timer, no attached characters yet).
    fn apply_submarine_forces(&mut self, index: usize) {
        let Some(state) = self.subs.get(index) else {
            return;
        };
        let Some(handle) = state.body.filter(|_| !state.is_static) else {
            return;
        };
        let Some(body) = self.solver.body(handle) else {
            return;
        };
        let mass = body.mass();
        let velocity = body.linear_velocity();
        let fraction = if state.volume > 0.0 {
            state.water / state.volume
        } else {
            0.0
        };
        let mut buoyancy = NEUTRAL_BALLAST - fraction;
        if buoyancy > 0.0 {
            buoyancy *= 2.0;
        } else {
            buoyancy = buoyancy.max(-0.5);
        }
        // Only this sub is "connected": total mass = own mass.
        let total = mass;
        let mut force = Vec2::new(0.0, buoyancy * total * 10.0 * (mass / total));
        if velocity.length_squared() > 0.0001 {
            let kx = DRAG_X.min(DRAG_MAX);
            let ky = DRAG_Y.min(DRAG_MAX);
            let drag = Vec2::new(
                -velocity.x.signum() * velocity.x * velocity.x * kx * mass,
                -velocity.y.signum() * velocity.y * velocity.y * ky * mass,
            );
            force += drag;
        }
        if let Some(f) = limit_force(force, velocity, mass, DEFAULT_SPEED_CAP)
            && let Err(e) = self.solver.apply_force_at_origin(handle, f)
        {
            tracing::warn!("submarine force rejected: {e}");
        }
    }

    /// Creates the free body of an item that had none: an item spawned at
    /// runtime, or dropped after it was loaded inside a container or
    /// attached to a wall (physics.md §3.2 applied at runtime). `centre` is
    /// the sub-local position (display units); the body is created in sub
    /// `sub`'s hidden space with angle `angle`. Replaces an existing body.
    #[allow(clippy::too_many_arguments)]
    pub fn add_item_body(
        &mut self,
        id: EntityId,
        sub: usize,
        spec: &ItemBodySpec,
        scale: f32,
        filter: Filter,
        centre: [f32; 2],
        angle: f32,
    ) -> Result<BodyHandle, String> {
        self.remove_item_body(id);
        let h = self
            .subs
            .get(sub)
            .map(|s| s.hidden)
            .ok_or_else(|| format!("no submarine {sub}"))?;
        let shapes = body_shapes(
            spec.width * scale * DISPLAY_TO_SIM,
            spec.height * scale * DISPLAY_TO_SIM,
            spec.radius * scale * DISPLAY_TO_SIM,
            Vec2::ZERO,
        )?;
        let density = item_density(spec, id);
        if !density.is_finite() {
            return Err("body density is not finite".to_owned());
        }
        let body_type = match spec.body_type {
            ItemBodyType::Static => BodyType::Static,
            ItemBodyType::Kinematic => BodyType::Kinematic,
            ItemBodyType::Dynamic => BodyType::Dynamic,
        };
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type,
                position: to_sim([h[0] + centre[0], h[1] + centre[1]]),
                angle,
                linear_damping: spec.linear_damping,
                angular_damping: spec.angular_damping,
                gravity_scale: if spec.gravity_scale.is_finite() {
                    spec.gravity_scale
                } else {
                    1.0
                },
                user_data: u64::from(id.0),
                ..BodyDef::default()
            })
            .map_err(|e| e.to_string())?;
        for shape in shapes {
            if let Err(e) = self.solver.create_fixture(
                body,
                FixtureDef::new(shape)
                    .density(density)
                    .friction(spec.friction)
                    .restitution(spec.restitution)
                    .filter(filter)
                    .events(true),
            ) {
                let _ = self.solver.destroy_body(body, &mut NoListener);
                return Err(e.to_string());
            }
        }
        let start = self
            .solver
            .body(body)
            .map(|b| b.position())
            .ok_or_else(|| "body vanished".to_owned())?;
        self.items.insert(
            id,
            ItemState {
                sub,
                body,
                start,
                rest: ItemTransform {
                    position: centre,
                    rotation: angle,
                },
            },
        );
        self.bodies.insert(id, body);
        if body_type == BodyType::Dynamic && !self.dynamic.contains(&id) {
            self.dynamic.push(id);
        }
        Ok(body)
    }

    /// Destroys an item's free body (attached to a wall, removed from the
    /// game, or handed to a weapon's own body). False when it had none.
    pub fn remove_item_body(&mut self, id: EntityId) -> bool {
        let Some(state) = self.items.remove(&id) else {
            return false;
        };
        self.bodies.remove(&id);
        self.dynamic.retain(|&d| d != id);
        let _ = self.solver.destroy_body(state.body, &mut NoListener);
        true
    }

    /// Items with a dynamic body, in creation order.
    pub fn dynamic_items(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.dynamic.iter().copied()
    }

    /// Current transform of an item body (dynamic, kinematic or static) in
    /// its sub's local display units; `None` for items without a body.
    pub fn item_transform(&self, id: EntityId) -> Option<ItemTransform> {
        self.items.get(&id)?.transform(&self.solver)
    }

    /// The transform the item body had when the scene was built.
    pub fn rest_transform(&self, id: EntityId) -> Option<ItemTransform> {
        self.items.get(&id).map(|s| s.rest)
    }

    /// Index of the submarine an item body belongs to.
    pub fn item_submarine(&self, id: EntityId) -> Option<usize> {
        self.items.get(&id).map(|s| s.sub)
    }

    /// The interior body of a structure, door or item.
    pub fn body(&self, id: EntityId) -> Option<BodyHandle> {
        self.bodies.get(&id).copied()
    }

    /// The body of the submarine with this load index.
    pub fn submarine_body(&self, index: usize) -> Option<BodyHandle> {
        self.subs.get(index)?.body
    }

    /// Hidden position H of a submarine in display units.
    pub fn hidden_position(&self, index: usize) -> Option<[f32; 2]> {
        self.subs.get(index).map(|s| s.hidden)
    }

    /// World position of a submarine (its body position) in display units.
    pub fn submarine_world_position(&self, index: usize) -> Option<[f32; 2]> {
        let body = self.solver.body(self.subs.get(index)?.body?)?;
        Some(to_display(body.position()))
    }

    /// Applies a door's physics state (doors.md §4.5, §7.2, §7.3): the
    /// interior body on or off, a sensor while broken, and the outside
    /// fixture solid or not.
    pub fn set_door_physics(
        &mut self,
        id: EntityId,
        body_enabled: bool,
        sensor: bool,
        outside_solid: bool,
    ) {
        if let Some(&body) = self.bodies.get(&id) {
            if let Err(e) = self.solver.set_enabled(body, body_enabled, &mut NoListener) {
                tracing::warn!("door {}: {e}", id.0);
            }
            self.set_body_sensor(body, sensor);
        }
        if let Some(&(fh, solid)) = self.door_outside.get(&id) {
            let filter = if outside_solid {
                solid
            } else {
                Filter {
                    mask: category::NONE,
                    ..solid
                }
            };
            let current = self.solver.fixture(fh).map(|f| *f.filter());
            if current != Some(filter)
                && let Err(e) = self.solver.set_filter(fh, filter)
            {
                tracing::warn!("door {}: {e}", id.0);
            }
        }
    }

    /// True if the door's interior body is enabled (tests, debugging).
    pub fn door_body_enabled(&self, id: EntityId) -> Option<bool> {
        let body = self.bodies.get(&id)?;
        self.solver.body(*body).map(|b| b.is_enabled())
    }

    /// The solver world (read-only).
    pub fn solver(&self) -> &Solver {
        &self.solver
    }

    /// The solver world, for game systems that own bodies of their own
    /// (character ragdolls, `ragdoll.md` §2).
    pub fn solver_mut(&mut self) -> &mut Solver {
        &mut self.solver
    }

    /// Index of the submarine whose body this is.
    pub fn submarine_of_body(&self, body: BodyHandle) -> Option<usize> {
        self.subs.iter().position(|s| s.body == Some(body))
    }

    /// Number of submarines in the scene.
    pub fn submarine_count(&self) -> usize {
        self.subs.len()
    }

    /// Linear velocity of a submarine body in sim units (zero for static or
    /// missing bodies).
    pub fn submarine_velocity(&self, index: usize) -> Vec2 {
        self.subs
            .get(index)
            .and_then(|s| s.body)
            .and_then(|b| self.solver.body(b))
            .map_or(Vec2::ZERO, |b| b.linear_velocity())
    }

    /// Ticks stepped so far.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Problems found while building (invalid body sizes and the like).
    pub fn issues(&self) -> &[String] {
        &self.issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_names() {
        assert_eq!(category::from_name("Wall"), Some(category::WALL));
        assert_eq!(category::from_name("structure"), Some(category::WALL));
        assert_eq!(
            category::from_name(" REPAIR "),
            Some(category::REPAIRABLE_WALL)
        );
        assert_eq!(category::from_name("all"), Some(category::ALL));
        assert_eq!(category::from_name("lagcompensation"), None);
        assert_eq!(category::DEFAULT_ITEM_COLLIDES_WITH, 0x185);
    }

    #[test]
    fn units_multiply() {
        assert_eq!(DISPLAY_TO_SIM.to_bits(), 0x3C23_D70A);
        assert_eq!(
            to_sim([150.0, -50.0]),
            Vec2::new(150.0 * 0.01, -50.0 * 0.01)
        );
        assert_eq!(to_display(Vec2::new(1.5, -0.5)), [150.0, -50.0]);
    }

    #[test]
    fn shape_choice() {
        let kinds = |w, h, r| {
            body_shapes(w, h, r, Vec2::ZERO).map(|v| {
                v.iter()
                    .map(|s| match s {
                        Shape::Circle(_) => 'c',
                        _ => 'p',
                    })
                    .collect::<String>()
            })
        };
        assert_eq!(kinds(0.0, 0.0, 0.2).as_deref(), Ok("c"));
        assert_eq!(kinds(0.6, 0.0, 0.14).as_deref(), Ok("pcc"));
        assert_eq!(kinds(0.0, 0.5, 0.1).as_deref(), Ok("pcc"));
        assert_eq!(kinds(0.2, 0.3, 0.0).as_deref(), Ok("p"));
        assert!(kinds(0.2, 0.0, 0.0).is_err());
        // A horizontal capsule: circles at ±w/2.
        let shapes = body_shapes(0.6, 0.0, 0.14, Vec2::new(1.0, 0.0)).unwrap();
        let Shape::Circle(c) = &shapes[1] else {
            panic!()
        };
        assert_eq!(c.position, Vec2::new(1.3, 0.0));
    }

    #[test]
    fn density_draw_is_seeded_with_the_entity_id() {
        let spec = ItemBodySpec {
            width: 0.0,
            height: 0.0,
            radius: 20.0,
            density: 10.0,
            min_density: Some(9.0),
            max_density: Some(11.0),
            body_type: ItemBodyType::Dynamic,
            friction: 0.5,
            restitution: 0.05,
            gravity_scale: 1.0,
            angular_damping: 0.2,
            linear_damping: 0.1,
            ignore_collision: false,
            collision_category: None,
            collides_with: None,
        };
        let mut rng = NetRandom::new(42);
        let t = rng.next_double() as f32;
        assert_eq!(item_density(&spec, EntityId(42)), 9.0 + 2.0 * t);
        assert_ne!(
            item_density(&spec, EntityId(42)),
            item_density(&spec, EntityId(43))
        );
        let fixed = ItemBodySpec {
            min_density: Some(5.0),
            max_density: Some(5.0),
            density: 0.0,
            ..spec
        };
        assert_eq!(item_density(&fixed, EntityId(1)), MIN_DENSITY);
    }

    #[test]
    fn force_limit() {
        let f = Vec2::new(0.0, 6000.0);
        // Below the cap: unchanged.
        assert_eq!(limit_force(f, Vec2::ZERO, 100.0, 64.0), Some(f));
        // At the cap: nothing more in that direction.
        let capped = limit_force(f, Vec2::new(0.0, 64.0), 100.0, 64.0).unwrap();
        assert_eq!(capped.y, 0.0);
        // Slowing forces pass.
        assert_eq!(limit_force(f, Vec2::new(0.0, -80.0), 100.0, 64.0), Some(f));
        assert_eq!(
            limit_force(Vec2::new(2e10, 0.0), Vec2::ZERO, 1.0, 64.0),
            None
        );
    }
}
