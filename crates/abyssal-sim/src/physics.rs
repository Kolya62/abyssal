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
//! through gaps, impacts on the sub), the out-of-bounds
//! forces of §6.4.

use abyssal_core::collections::HashMap;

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

// Matches original behaviour: docking joints (`docking-port.md` §5.1).
const DOCK_WELD_FREQUENCY: f32 = 1.0;
const DOCK_DISTANCE_JOINT: (f32, f32, f32) = (0.01, 1.0, 0.8);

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
/// Seconds under a helpless enemy submarine until it is lifted in full,
/// and the buoyancy it then has.
const LIFT_DELAY: f32 = 30.0;
const LIFT_BUOYANCY: f32 = 0.1;
const DRAG_X: f32 = 0.01;
const DRAG_Y: f32 = 0.05;
const DRAG_MAX: f32 = 0.1;
const ATTACHED_MASS_DIVISOR: f32 = 5000.0;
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

/// Where a submarine put at `position` is: a whole number can end up just below itself.
#[must_use]
pub fn placed_at(position: [f32; 2]) -> [f32; 2] {
    to_display(to_sim(position))
}

/// Where a point of a submarine (px from its origin) is in the level.
///
/// Matches original behaviour: the submarine's position comes from the physics world, and its things
/// are in its `hidden` space, so what is added up is not exact. Where the result is cut off to whole
/// pixels, one pixel can be lost (`outpost-generation.md` §16.6).
#[must_use]
pub fn point_in_level(position: [f32; 2], hidden: [f32; 2], local: [f32; 2]) -> [f32; 2] {
    let at = placed_at(position);
    [0, 1].map(|k| (at[k] - hidden[k]) + (hidden[k] + local[k]))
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
    /// The submarine entity's id (for networked lookup by id, not just load index).
    id: EntityId,
    body: Option<BodyHandle>,
    /// Hidden position H in display units.
    hidden: [f32; 2],
    is_static: bool,
    /// Sum of hull areas and of hull water (display units²).
    volume: f32,
    water: f32,
    /// Own borders (`outpost-generation.md` §16.5.1), computed when the
    /// body is built: the outside-bounds rule (§6.8.2) and the pressure
    /// sound offset (§6.8.5).
    borders: crate::outpost::dock::Borders,
    /// Seconds of a lift by a submarine below that is held down (§6.4).
    lifted: f32,
}

/// Whose a submarine is, for the rule that nobody stays pinned under a dead
/// enemy (`physics.md` §6.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubSide {
    /// Its team.
    pub team: abyssal_content::jobs::Team,
    /// Nobody of that team in it can act.
    pub helpless: bool,
}

#[derive(Debug, Clone, Copy)]
struct ItemState {
    /// Whose hidden space the body is in; `None` = world space.
    sub: Option<usize>,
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
    /// Items that move without being pushed (kinematic bodies).
    kinematic: Vec<EntityId>,
    bodies: HashMap<EntityId, BodyHandle>,
    /// Doors' outside fixtures on the sub body and the filter when solid.
    door_outside: HashMap<EntityId, (FixtureHandle, Filter)>,
    /// Every interior body of a wall or platform, in creation order
    /// (several after holes, `wall-damage.md` §7.2).
    wall_bodies: HashMap<EntityId, Vec<BodyHandle>>,
    options: SceneOptions,
    ticks: u64,
    issues: Vec<String>,
    /// The connected (docked) set of each submarine, itself included
    /// (`docking-port.md` §11); empty = only itself.
    connected: Vec<Vec<usize>>,
    /// Whose each submarine is; empty = nobody's (no lifting).
    sides: Vec<SubSide>,
    /// Character mass (kg) by limb body, refreshed every tick by the
    /// character stage: the "attached-character mass" of the sub drag
    /// (§6.4) counts joints on a sub body whose other body is a limb.
    limb_masses: HashMap<BodyHandle, f32>,
    /// The loaded level's size (outside-bounds forces and the dislodge
    /// check, §6.4.1 steps 4 and 8); `None` without a level.
    level: Option<crate::sim::level::LevelInfo>,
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
/// (submarine-format.md §5 step 3, physics.md §3.11). A server tells places aboard in this space:
/// it has to be the same everywhere.
pub fn hidden_positions(world: &World, prefabs: &MapPrefabs, level_height: f32) -> Vec<[f32; 2]> {
    let height = |sub: &Submarine| crate::outpost::dock::own_borders(sub, prefabs).h as f32;
    let borders: Vec<f32> = world.submarines.iter().map(height).collect();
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
    ["outpost", "outpostmodule", "ruin", "wreck", "beaconstation"]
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

/// The game's capped force helper (§6.6, exact): `None` = the force is
/// dropped (not finite, |F|² < 0.01, no mass, invalid cap, or out of range
/// after clamping). When the new speed |v + Δv| would exceed `cap`, Δv is
/// clamped to max(cap − |v|, 0) for a force along the motion, to cap + |v|
/// for one that turns or reverses it; a pure slowing force passes.
pub(crate) fn limit_force(force: Vec2, velocity: Vec2, mass: f32, cap: f32) -> Option<Vec2> {
    // Matches original behaviour: forces this small are dropped.
    const MIN_FORCE_SQUARED: f32 = 0.01;
    if !force.is_valid() || !cap.is_finite() || mass <= 0.0 {
        return None;
    }
    if force.length_squared() < MIN_FORCE_SQUARED {
        return None;
    }
    let dv = Vec2::new(force.x / mass * GAME_STEP, force.y / mass * GAME_STEP);
    let next = velocity + dv;
    let mut f = force;
    if next.length_squared() > cap * cap {
        let speed = velocity.length();
        let along = velocity.x * force.x + velocity.y * force.y;
        let turns = next.x * force.x + next.y * force.y;
        let limit = if along > 0.0 {
            Some((cap - speed).max(0.0))
        } else if turns > 0.0 {
            Some(cap + speed)
        } else {
            None
        };
        if let Some(limit) = limit {
            let added = dv.length();
            if added > limit && added > 0.0 {
                let k = limit / added;
                f = Vec2::new(dv.x * k * mass / GAME_STEP, dv.y * k * mass / GAME_STEP);
            }
        }
    }
    if !f.is_valid() || f.x.abs() > MAX_FORCE || f.y.abs() > MAX_FORCE {
        return None;
    }
    Some(f)
}

/// A body's contact with a level cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelContact {
    /// The raw world-manifold normal (fixture A → fixture B).
    pub normal: Vec2,
    /// The cell.
    pub cell: usize,
    /// The normal points from the level toward the body.
    pub from_level: bool,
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
            items: HashMap::default(),
            dynamic: Vec::new(),
            kinematic: Vec::new(),
            bodies: HashMap::default(),
            door_outside: HashMap::default(),
            wall_bodies: HashMap::default(),
            options,
            ticks: 0,
            issues: Vec::new(),
            connected: Vec::new(),
            sides: Vec::new(),
            limb_masses: HashMap::default(),
            level: None,
        };
        let hidden = hidden_positions(world, prefabs, options.level_height);
        for (index, sub) in world.submarines.iter().enumerate() {
            let h = hidden.get(index).copied().unwrap_or([0.0; 2]);
            scene.build_submarine(index, sub, h, prefabs);
        }
        scene
    }

    /// Builds the bodies of every submarine of `world` interleaved with
    /// the level bodies in the original's creation order
    /// (`level-generation.md` §3.1, §3.2, §26; [`crate::level_bodies::body_order`]):
    /// submarines loaded before the level first, then each level body,
    /// with the submarines generation loaded (ruins, outposts) right
    /// after the level bodies that existed when they were loaded. Returns
    /// the scene and the level body handles in level order (`None`:
    /// disabled or failed; failures are also in the issue list).
    pub fn with_level(
        world: &World,
        prefabs: &MapPrefabs,
        options: SceneOptions,
        level: &[crate::level_bodies::LevelBodySpec],
        slots: &[(usize, usize)],
    ) -> (Self, Vec<Option<BodyHandle>>) {
        use crate::level_bodies::BodyStep;
        let mut scene = Self::with_options(&World::default(), prefabs, options);
        let hidden = hidden_positions(world, prefabs, options.level_height);
        let mut handles = vec![None; level.len()];
        let order = crate::level_bodies::body_order(world.submarines.len(), level.len(), slots);
        for step in order {
            match step {
                BodyStep::Submarine(index) => {
                    let Some(sub) = world.submarines.get(index) else {
                        continue;
                    };
                    let h = hidden.get(index).copied().unwrap_or([0.0; 2]);
                    scene.build_submarine(index, sub, h, prefabs);
                }
                BodyStep::Level(i) => {
                    let spec = &level[i];
                    if !spec.enabled {
                        continue;
                    }
                    match scene.add_level_body(spec) {
                        Ok(b) => handles[i] = Some(b),
                        Err(e) => {
                            let m = format!("level body {i}: {e}");
                            tracing::warn!("{m}");
                            scene.issues.push(m);
                        }
                    }
                }
            }
        }
        (scene, handles)
    }

    fn issue(&mut self, sub: &Submarine, id: EntityId, message: impl std::fmt::Display) {
        let text = format!("{}: entity {}: {message}", sub.name, id.0);
        tracing::warn!("{text}");
        self.issues.push(text);
    }

    /// Builds one submarine's bodies at hidden position `h` (load order).
    pub(crate) fn build_submarine_at(
        &mut self,
        index: usize,
        sub: &Submarine,
        h: [f32; 2],
        prefabs: &MapPrefabs,
    ) {
        self.build_submarine(index, sub, h, prefabs);
    }

    /// Level height the hidden positions were computed with.
    pub fn level_height(&self) -> f32 {
        self.options.level_height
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
        let borders = crate::outpost::dock::own_borders(sub, prefabs);
        self.subs.push(SubState {
            id: sub.id,
            body,
            hidden: h,
            is_static,
            volume,
            water,
            borders,
            lifted: 0.0,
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
                sub: Some(sub),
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
                    && !s.disable_collision
                {
                    let shape = rotated(submarine_wall_box(e, s, p)).map_err(|e| e.to_string());
                    shapes.push((shape, SUB_WALL_DENSITY, filter, e.id));
                }
            }
            for e in &sub.entities {
                if matches!(e.kind, EntityKind::Hull(_)) {
                    let r = &e.rect;
                    let mut geom = rect_box(r);
                    // Matches original behaviour: halves of a pixel are cut off.
                    geom.center = [(r.x + r.w / 2) as f32, (r.y - r.h / 2) as f32];
                    let shape = rotated(geom).map_err(|e| e.to_string());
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

    /// Sets the loaded level (§6.4.1 steps 4 and 8 run only with one).
    pub fn set_level_bounds(&mut self, level: Option<crate::sim::level::LevelInfo>) {
        self.level = level;
    }

    /// The raw world-manifold normals (fixture A → fixture B, not turned
    /// toward the sub) of the sub body's enabled, touching contacts whose
    /// other **body** is a level cell body (cave wall batches and extra
    /// level walls; not the barriers), in contact-list order
    /// (`physics.md` §6.8.3 step 2).
    pub fn level_contact_normals(&self, index: usize) -> Vec<Vec2> {
        self.subs
            .get(index)
            .and_then(|s| s.body)
            .map(|b| self.level_contacts(b))
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.normal)
            .collect()
    }

    /// The enabled, touching contacts of a body with level cells, as
    /// [`Self::level_contact_normals`] lists them.
    pub fn level_contacts(&self, handle: BodyHandle) -> Vec<LevelContact> {
        use crate::level_bodies::{LEVEL_CELL_TAG, LEVEL_WALL_TAG, TAG_MASK};
        let Some(body) = self.solver.body(handle) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for c in body.contacts() {
            let Some(contact) = self.solver.contact(c) else {
                continue;
            };
            if !contact.is_touching() || !contact.is_enabled() {
                continue;
            }
            let other = if contact.body_a() == handle {
                contact.body_b()
            } else {
                contact.body_a()
            };
            let level_cell = self.solver.body(other).is_some_and(|b| {
                let tag = b.user_data & TAG_MASK;
                tag == LEVEL_CELL_TAG || tag == LEVEL_WALL_TAG
            });
            if !level_cell {
                continue;
            }
            if let Some(wm) = self.solver.world_manifold(c) {
                // The cell of fixture B when it is one, else of A.
                let cell = [contact.fixture_b(), contact.fixture_a()]
                    .into_iter()
                    .filter_map(|f| Some(self.solver.fixture(f)?.user_data))
                    .find(|d| d & TAG_MASK == LEVEL_CELL_TAG)
                    .map_or(0, |d| (d & !TAG_MASK) as usize);
                out.push(LevelContact {
                    normal: wm.normal,
                    cell,
                    from_level: contact.body_b() == handle,
                });
            }
        }
        out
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

    /// Sets the character mass of every limb body (the attached-character
    /// term of the sub drag, §6.4).
    pub fn set_limb_masses(&mut self, masses: HashMap<BodyHandle, f32>) {
        self.limb_masses = masses;
    }

    /// The attached-character mass of a sub body (§6.4): over every joint
    /// on it whose other body is a limb, that limb's character mass, once
    /// per joint.
    pub fn attached_character_mass(&self, index: usize) -> f32 {
        let Some(handle) = self.subs.get(index).and_then(|s| s.body) else {
            return 0.0;
        };
        let Some(body) = self.solver.body(handle) else {
            return 0.0;
        };
        body.joints()
            .filter_map(|j| {
                let joint = self.solver.joint(j)?;
                let (a, b) = (joint.body_a(), joint.body_b());
                let other = if a == handle { b? } else { a };
                self.limb_masses.get(&other).copied()
            })
            .sum()
    }

    /// The water drag coefficients (horizontal, vertical) of a sub body
    /// (§6.4): 0.01 and 0.05, each + attached-character mass ÷ 5000,
    /// capped at 0.1.
    pub fn submarine_drag(&self, index: usize) -> (f32, f32) {
        let extra = self.attached_character_mass(index) / ATTACHED_MASS_DIVISOR;
        (
            (DRAG_X + extra).min(DRAG_MAX),
            (DRAG_Y + extra).min(DRAG_MAX),
        )
    }

    /// §6.4.1 steps 3–8: buoyancy, the outside-bounds current (§6.8.2),
    /// drag and the dislodge check (§6.8.3).
    fn apply_submarine_forces(&mut self, index: usize) {
        let (kx, ky) = self.submarine_drag(index);
        let Some(state) = self.subs.get(index) else {
            return;
        };
        let borders = state.borders;
        let Some(handle) = state.body.filter(|_| !state.is_static) else {
            return;
        };
        let Some(body) = self.solver.body(handle) else {
            return;
        };
        let mass = body.mass();
        let velocity = body.linear_velocity();
        // Buoyancy over the hulls of the connected dynamic subs (§6.4,
        // `docking-port.md` §11); the force on this body is its share.
        let (mut water, mut volume) = (state.water, state.volume);
        if let Some(set) = self.connected.get(index) {
            for &other in set.iter().filter(|&&o| o != index) {
                if let Some(o) = self.subs.get(other).filter(|o| !o.is_static) {
                    water += o.water;
                    volume += o.volume;
                }
            }
        }
        let fraction = if volume > 0.0 { water / volume } else { 0.0 };
        let mut buoyancy = NEUTRAL_BALLAST - fraction;
        if buoyancy > 0.0 {
            buoyancy *= 2.0;
        } else {
            buoyancy = buoyancy.max(-0.5);
        }
        let lifted = state.lifted / LIFT_DELAY;
        if lifted > 0.0 {
            buoyancy += (LIFT_BUOYANCY - buoyancy) * lifted;
        }
        // The force is b × total × 10 × (mass ÷ total), i.e. this body's
        // share; the total cancels.
        let total = mass;
        let mut force = Vec2::new(0.0, buoyancy * total * 10.0 * (mass / total));
        let mut velocity = velocity;
        // Step 4: outside the level's bounds (level only, §6.8.2).
        if let Some(level) = &self.level {
            let p = body.position();
            let o = crate::level_forces::outside_bounds(
                level,
                borders,
                [p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY],
                velocity,
            );
            force += o.force;
            if let Some(v) = o.velocity {
                velocity = v;
                if let Err(e) = self.solver.set_linear_velocity(handle, v) {
                    tracing::warn!("submarine velocity rejected: {e}");
                }
            }
        }
        if force.y > 0.0 {
            self.lift_what_lies_on(index);
        }
        if let Some(state) = self.subs.get_mut(index) {
            state.lifted = (state.lifted - GAME_STEP * 0.1).clamp(0.0, LIFT_DELAY);
        }
        if velocity.length_squared() > 0.0001 {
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
        // Step 8: the dislodge check (level only, §6.8.3): the uncapped
        // total force × 100 once more, with the same current velocity.
        if self.level.is_some()
            && velocity.length_squared() < crate::level_forces::DISLODGE_SPEED_SQUARED
            && crate::level_forces::wedged(&self.level_contact_normals(index))
            && let Some(f) = limit_force(
                Vec2::new(
                    force.x * crate::level_forces::DISLODGE_FACTOR,
                    force.y * crate::level_forces::DISLODGE_FACTOR,
                ),
                velocity,
                mass,
                DEFAULT_SPEED_CAP,
            )
            && let Err(e) = self.solver.apply_force_at_origin(handle, f)
        {
            tracing::warn!("submarine dislodge force rejected: {e}");
        }
    }

    /// Creates the free body of an item that had none: an item spawned at
    /// runtime, or dropped after it was loaded inside a container or
    /// attached to a wall (physics.md §3.2 applied at runtime). `centre` is
    /// the sub-local position (display units); the body is created in sub
    /// `sub`'s hidden space (`None`: world space, `centre` is a world
    /// position) with angle `angle`. Replaces an existing body.
    #[allow(clippy::too_many_arguments)]
    pub fn add_item_body(
        &mut self,
        id: EntityId,
        sub: Option<usize>,
        spec: &ItemBodySpec,
        scale: f32,
        filter: Filter,
        centre: [f32; 2],
        angle: f32,
    ) -> Result<BodyHandle, String> {
        self.remove_item_body(id);
        let h = self
            .space_origin(sub)
            .ok_or_else(|| format!("no submarine {sub:?}"))?;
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
        if body_type == BodyType::Kinematic && !self.kinematic.contains(&id) {
            self.kinematic.push(id);
        }
        Ok(body)
    }

    /// Where a space's local origin lies in the solver (display units):
    /// the hidden position of a submarine, 0 for world space.
    fn space_origin(&self, space: Option<usize>) -> Option<[f32; 2]> {
        match space {
            Some(s) => self.subs.get(s).map(|s| s.hidden),
            None => Some([0.0; 2]),
        }
    }

    /// Moves an item's free body to another space (§6.5 "Items"): the same
    /// world place, velocity unchanged, no contact search.
    pub fn set_item_space(&mut self, id: EntityId, space: Option<usize>) {
        let Some(state) = self.items.get(&id).copied() else {
            return;
        };
        let (Some(from), Some(to), Some((p, angle))) = (
            self.space_offset(state.sub),
            self.space_offset(space),
            self.solver
                .body(state.body)
                .map(|b| (b.position(), b.angle())),
        ) else {
            return;
        };
        if state.sub == space {
            return;
        }
        let at = p + to_sim([from[0] - to[0], from[1] - to[1]]);
        if let Err(e) = self
            .solver
            .set_transform_ignore_contacts(state.body, at, angle)
        {
            tracing::warn!("item {}: space change failed: {e}", id.0);
            return;
        }
        let Some(origin) = self.space_origin(space) else {
            return;
        };
        let now = to_display(at);
        self.items.insert(
            id,
            ItemState {
                sub: space,
                body: state.body,
                start: at,
                rest: ItemTransform {
                    position: [now[0] - origin[0], now[1] - origin[1]],
                    rotation: angle,
                },
            },
        );
    }

    /// World position minus solver position of a space (display units).
    fn space_offset(&self, space: Option<usize>) -> Option<[f32; 2]> {
        let Some(s) = space else {
            return Some([0.0; 2]);
        };
        let h = self.space_origin(space)?;
        let w = self.submarine_world_position(s)?;
        Some([w[0] - h[0], w[1] - h[1]])
    }

    /// The item has a free body.
    pub fn has_item_body(&self, id: EntityId) -> bool {
        self.items.contains_key(&id)
    }

    /// A static sensor in the shape of an item's body that only rays of
    /// tools hit (`level-resources.md` §9.1); its owner is the item. `at` is
    /// a solver position in display units.
    pub fn create_tool_trigger(
        &mut self,
        id: EntityId,
        spec: &ItemBodySpec,
        scale: f32,
        at: [f32; 2],
    ) -> Result<BodyHandle, String> {
        let shapes = body_shapes(
            spec.width * scale * DISPLAY_TO_SIM,
            spec.height * scale * DISPLAY_TO_SIM,
            spec.radius * scale * DISPLAY_TO_SIM,
            Vec2::ZERO,
        )?;
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                position: to_sim(at),
                user_data: u64::from(id.0),
                find_new_contacts: false,
                ..BodyDef::default()
            })
            .map_err(|e| e.to_string())?;
        for shape in shapes {
            let def = FixtureDef::new(shape).sensor(true).filter(Filter {
                categories: category::WALL,
                mask: 0,
                group: 0,
            });
            if let Err(e) = self.solver.create_fixture(body, def) {
                let _ = self.solver.destroy_body(body, &mut NoListener);
                return Err(e.to_string());
            }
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
        self.kinematic.retain(|&d| d != id);
        let _ = self.solver.destroy_body(state.body, &mut NoListener);
        true
    }

    /// Items created in the round that have a kinematic body, in creation
    /// order.
    pub fn kinematic_items(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.kinematic.iter().copied()
    }

    /// Puts an item's free body to a place in its space (display units), its
    /// velocity unchanged.
    pub fn place_item(&mut self, id: EntityId, at: [f32; 2]) {
        let Some(state) = self.items.get(&id).copied() else {
            return;
        };
        let (Some(origin), Some(angle)) = (
            self.space_origin(state.sub),
            self.solver.body(state.body).map(|b| b.angle()),
        ) else {
            return;
        };
        let p = to_sim([origin[0] + at[0], origin[1] + at[1]]);
        if let Err(e) = self
            .solver
            .set_transform_ignore_contacts(state.body, p, angle)
        {
            tracing::warn!("item {}: cannot be placed: {e}", id.0);
            return;
        }
        if let Some(s) = self.items.get_mut(&id) {
            s.start = p;
            s.rest = ItemTransform {
                position: at,
                rotation: angle,
            };
        }
    }

    /// Items with a dynamic body, in creation order.
    pub fn dynamic_items(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.dynamic.iter().copied()
    }

    /// The entity ids of the loaded submarines, in load order (for networked position enumeration).
    pub fn submarine_ids(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.subs.iter().map(|s| s.id)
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

    /// Index of the submarine an item body is in (`None`: no free body, or
    /// one in world space, see [`Self::has_item_body`]).
    pub fn item_submarine(&self, id: EntityId) -> Option<usize> {
        self.items.get(&id).and_then(|s| s.sub)
    }

    /// The interior body of a structure, door or item.
    pub fn body(&self, id: EntityId) -> Option<BodyHandle> {
        self.bodies.get(&id).copied()
    }

    /// The body of the submarine with this load index.
    pub fn submarine_body(&self, index: usize) -> Option<BodyHandle> {
        self.subs.get(index)?.body
    }

    /// The body of the submarine with this entity id, for networked position lookup by id
    /// (submarines are not in the item-body map; they are keyed by load index internally).
    pub fn submarine_body_by_id(&self, id: EntityId) -> Option<BodyHandle> {
        self.subs.iter().find(|s| s.id == id)?.body
    }

    /// Hidden position H of a submarine in display units.
    pub fn hidden_position(&self, index: usize) -> Option<[f32; 2]> {
        self.subs.get(index).map(|s| s.hidden)
    }

    /// Own borders of a submarine (`outpost-generation.md` §16.5.1:
    /// sub-local, y = top), as computed when its body was built.
    pub fn submarine_borders(&self, index: usize) -> Option<crate::outpost::dock::Borders> {
        self.subs.get(index).map(|s| s.borders)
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

    // -----------------------------------------------------------------------
    // Docking (`docking-port.md` §5.1, §7, §8; physics.md §3.3)
    // -----------------------------------------------------------------------

    /// Sets whose each submarine is.
    pub fn set_sub_sides(&mut self, sides: Vec<SubSide>) {
        self.sides = sides;
    }

    /// Submarines that can move.
    pub fn dynamic_submarines(&self) -> usize {
        let moves = |s: &&SubState| s.body.is_some() && !s.is_static;
        self.subs.iter().filter(moves).count()
    }

    /// A rising submarine that touches a helpless enemy above it lifts that
    /// enemy, and what is docked to it, a little more every tick.
    fn lift_what_lies_on(&mut self, index: usize) {
        let Some(side) = self.sides.get(index).copied() else {
            return;
        };
        let Some(handle) = self.subs.get(index).and_then(|s| s.body) else {
            return;
        };
        let Some(body) = self.solver.body(handle) else {
            return;
        };
        let height = body.position().y;
        let pinning = body.contacts().find_map(|c| {
            let contact = self.solver.contact(c)?;
            if !contact.is_touching() || !contact.is_enabled() {
                return None;
            }
            let other = if contact.body_a() == handle {
                contact.body_b()
            } else {
                contact.body_a()
            };
            let above = self.subs.iter().position(|s| s.body == Some(other))?;
            let enemy = self.sides.get(above)?;
            let point = self.solver.world_manifold(c)?.points[0];
            (enemy.team != side.team && enemy.helpless && point.y > height).then_some(above)
        });
        let Some(above) = pinning else { return };
        let set = self.connected.get(above).cloned();
        for s in set.filter(|s| !s.is_empty()).unwrap_or(vec![above]) {
            if let Some(state) = self.subs.get_mut(s) {
                state.lifted += GAME_STEP;
            }
        }
    }

    /// The submarines docked to one, directly or over others, itself included.
    pub fn connected_set(&self, index: usize) -> Vec<usize> {
        { self.connected.get(index) }
            .filter(|set| !set.is_empty())
            .cloned()
            .unwrap_or_else(|| vec![index])
    }

    /// Sets the connected (docked) set of every submarine, itself included
    /// (`docking-port.md` §11); buoyancy sums water and volume over it.
    pub fn set_connected_sets(&mut self, sets: Vec<Vec<usize>>) {
        self.connected = sets;
    }

    /// A docking joint between two submarine bodies (`docking-port.md`
    /// §5.1): anchors in world px; a weld (frequency 1 Hz, collide-connected
    /// off) or the soft distance joint (length 0.01 m, 1 Hz, damping 0.8,
    /// collide-connected on).
    pub fn create_docking_joint(
        &mut self,
        a: usize,
        b: usize,
        anchor_a: [f32; 2],
        anchor_b: [f32; 2],
        weld: bool,
    ) -> Option<abyssal_physics::JointHandle> {
        let (ha, hb) = (self.submarine_body(a)?, self.submarine_body(b)?);
        let (ba, bb) = (self.solver.body(ha)?, self.solver.body(hb)?);
        let local_a = ba.local_point(to_sim(anchor_a));
        let local_b = bb.local_point(to_sim(anchor_b));
        let reference = bb.angle() - ba.angle();
        let kind = if weld {
            abyssal_physics::JointKindDef::Weld(abyssal_physics::WeldJointDef {
                local_anchor_a: local_a,
                local_anchor_b: local_b,
                reference_angle: reference,
                frequency_hz: DOCK_WELD_FREQUENCY,
                damping_ratio: 0.0,
                body_b_infinite_mass: false,
            })
        } else {
            abyssal_physics::JointKindDef::Distance(abyssal_physics::DistanceJointDef {
                local_anchor_a: local_a,
                local_anchor_b: local_b,
                length: DOCK_DISTANCE_JOINT.0,
                frequency_hz: DOCK_DISTANCE_JOINT.1,
                damping_ratio: DOCK_DISTANCE_JOINT.2,
            })
        };
        let mut def = abyssal_physics::JointDef::new(ha, hb, kind);
        def.collide_connected = !weld;
        match self.solver.create_joint(&def) {
            Ok(j) => Some(j),
            Err(e) => {
                tracing::warn!("docking joint failed: {e}");
                None
            }
        }
    }

    /// Removes a joint (no-op when it is gone already).
    pub fn destroy_joint(&mut self, joint: abyssal_physics::JointHandle) {
        if self.solver.joint(joint).is_some()
            && let Err(e) = self.solver.destroy_joint(joint)
        {
            tracing::warn!("joint removal failed: {e}");
        }
    }

    /// The world anchors of a joint in px (A, B).
    pub fn joint_anchors(
        &self,
        joint: abyssal_physics::JointHandle,
    ) -> Option<([f32; 2], [f32; 2])> {
        Some((
            to_display(self.solver.joint_anchor_a(joint)?),
            to_display(self.solver.joint_anchor_b(joint)?),
        ))
    }

    /// Mass of a submarine body (0 without one).
    pub fn submarine_mass(&self, index: usize) -> f32 {
        self.submarine_body(index)
            .and_then(|b| self.solver.body(b))
            .map_or(0.0, |b| b.mass())
    }

    /// True when the submarine body exists and is dynamic.
    pub fn submarine_dynamic(&self, index: usize) -> bool {
        self.submarine_body(index)
            .and_then(|b| self.solver.body(b))
            .is_some_and(|b| b.body_type() == BodyType::Dynamic)
    }

    /// Writes a submarine body's linear velocity (sim units); invalid
    /// values are ignored.
    pub fn set_submarine_velocity(&mut self, index: usize, velocity: Vec2) {
        if !velocity.is_valid() {
            return;
        }
        if let Some(b) = self.submarine_body(index)
            && let Err(e) = self.solver.set_linear_velocity(b, velocity)
        {
            tracing::warn!("submarine velocity: {e}");
        }
    }

    /// Moves a submarine body by `delta` world px (its interior stays in
    /// hidden space).
    pub fn move_submarine(&mut self, index: usize, delta: [f32; 2]) {
        let Some(b) = self.submarine_body(index) else {
            return;
        };
        let Some(p) = self.solver.body(b).map(|x| to_display(x.position())) else {
            return;
        };
        if let Err(e) =
            self.solver
                .set_transform(b, to_sim([p[0] + delta[0], p[1] + delta[1]]), 0.0)
        {
            tracing::warn!("submarine move: {e}");
        }
    }

    /// Puts a submarine's body at exactly this place.
    pub fn place_submarine(&mut self, index: usize, position: [f32; 2]) {
        if let Some(b) = self.submarine_body(index)
            && let Err(e) = self.solver.set_transform(b, to_sim(position), 0.0)
        {
            tracing::warn!("submarine move: {e}");
        }
    }

    /// Adds a rectangle fixture to a submarine body (sub-local px centre
    /// and size), e.g. the docking outside blocker (`docking-port.md` §8.5).
    pub fn add_submarine_box(
        &mut self,
        index: usize,
        center: [f32; 2],
        size: [f32; 2],
        density: f32,
        filter: Filter,
        user_data: u64,
    ) -> Option<FixtureHandle> {
        let body = self.submarine_body(index)?;
        let shape = PolygonShape::new_oriented_box(
            size[0] / 2.0 * DISPLAY_TO_SIM,
            size[1] / 2.0 * DISPLAY_TO_SIM,
            to_sim(center),
            0.0,
        )
        .ok()?;
        let mut def = FixtureDef::new(shape).density(density).filter(filter);
        def.user_data = user_data;
        match self.solver.create_fixture(body, def) {
            Ok(f) => Some(f),
            Err(e) => {
                tracing::warn!("submarine fixture: {e}");
                None
            }
        }
    }

    /// Removes a fixture (no-op when it is gone).
    pub fn remove_fixture(&mut self, fixture: FixtureHandle) {
        if self.solver.fixture(fixture).is_some()
            && let Err(e) = self.solver.destroy_fixture(fixture, &mut NoListener)
        {
            tracing::warn!("fixture removal: {e}");
        }
    }

    /// A static edge body in submarine `index`'s hidden space between two
    /// sub-local points (px), category Wall, friction `friction`.
    pub fn create_static_edge(
        &mut self,
        index: usize,
        a: [f32; 2],
        b: [f32; 2],
        friction: f32,
    ) -> Option<BodyHandle> {
        let h = self.hidden_position(index)?;
        let shape = abyssal_physics::EdgeShape::new(
            to_sim([h[0] + a[0], h[1] + a[1]]),
            to_sim([h[0] + b[0], h[1] + b[1]]),
        )
        .ok()?;
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                ..BodyDef::default()
            })
            .ok()?;
        if let Err(e) = self
            .solver
            .create_fixture(body, FixtureDef::new(shape).friction(friction))
        {
            tracing::warn!("edge body: {e}");
        }
        Some(body)
    }

    /// A static edge along its own x axis, `half` metres to each side, that
    /// only characters collide with, disabled (`hull-water.md` §5.4).
    pub fn create_barrier(&mut self, half: f32) -> Option<BodyHandle> {
        let shape =
            abyssal_physics::EdgeShape::new(Vec2::new(-half, 0.0), Vec2::new(half, 0.0)).ok()?;
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                find_new_contacts: false,
                enabled: false,
                ..BodyDef::default()
            })
            .ok()?;
        let filter = Filter {
            categories: category::WALL,
            mask: category::CHARACTER,
            group: 0,
        };
        let fixture = FixtureDef::new(shape).filter(filter);
        if let Err(e) = self.solver.create_fixture(body, fixture) {
            tracing::warn!("barrier: {e}");
        }
        Some(body)
    }

    /// A static rectangle body in submarine `index`'s hidden space (sub-local
    /// px centre, half size), category Wall, density 1.
    pub fn create_static_box(
        &mut self,
        index: usize,
        center: [f32; 2],
        half: [f32; 2],
        user_data: u64,
    ) -> Option<BodyHandle> {
        let h = self.hidden_position(index)?;
        let shape =
            PolygonShape::new_box(half[0] * DISPLAY_TO_SIM, half[1] * DISPLAY_TO_SIM).ok()?;
        let body = self
            .solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                position: to_sim([h[0] + center[0], h[1] + center[1]]),
                user_data,
                ..BodyDef::default()
            })
            .ok()?;
        let filter = Filter {
            categories: category::WALL,
            mask: category::ALL,
            group: 0,
        };
        if let Err(e) = self
            .solver
            .create_fixture(body, FixtureDef::new(shape).density(1.0).filter(filter))
        {
            tracing::warn!("static box: {e}");
        }
        Some(body)
    }

    /// Destroys a body this scene's callers created (no-op when gone).
    pub fn destroy_body(&mut self, body: BodyHandle) {
        if self.solver.body(body).is_some()
            && let Err(e) = self.solver.destroy_body(body, &mut NoListener)
        {
            tracing::warn!("body removal: {e}");
        }
    }

    /// Half size (px) of the first polygon fixture of an entity's interior
    /// body (a door's body size, `docking-port.md` §8.4).
    pub fn body_half_size(&self, id: EntityId) -> Option<[f32; 2]> {
        let body = self.solver.body(*self.bodies.get(&id)?)?;
        let fixture = self.solver.fixture(*body.fixtures().first()?)?;
        let Shape::Polygon(p) = fixture.shape() else {
            return None;
        };
        let (mut hx, mut hy) = (0.0f32, 0.0f32);
        for v in p.vertices() {
            hx = hx.max(v.x.abs());
            hy = hy.max(v.y.abs());
        }
        Some([hx * SIM_TO_DISPLAY, hy * SIM_TO_DISPLAY])
    }

    /// True when the first fixture of an entity's interior body is a sensor.
    pub fn body_is_sensor(&self, id: EntityId) -> bool {
        self.bodies
            .get(&id)
            .and_then(|b| self.solver.body(*b))
            .and_then(|b| b.fixtures().first().copied())
            .and_then(|f| self.solver.fixture(f))
            .is_some_and(|f| f.is_sensor())
    }

    /// Enables or disables a body (door bodies of docked ports).
    pub fn set_body_enabled(&mut self, body: BodyHandle, on: bool) {
        if self.solver.body(body).is_some_and(|b| b.is_enabled() != on)
            && let Err(e) = self.solver.set_enabled(body, on, &mut NoListener)
        {
            tracing::warn!("body enable: {e}");
        }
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

    /// `outpost-generation.md` §16.6: 200.02 is not a single precision number, so a submarine put at
    /// 20 002 is a hair to the left of it, unless the way through its hidden space rounds that away.
    #[test]
    fn a_whole_number_can_lose_a_pixel() {
        assert!(placed_at([20_002.0, 0.0])[0] < 20_002.0);
        assert_eq!(placed_at([20_000.0, 0.0]), [20_000.0, 0.0]);
        let gap = |hidden: f32| point_in_level([20_002.0, 0.0], [hidden, 0.0], [128.0, 0.0])[0];
        assert_eq!(gap(50_000.0) as i32, 20_129);
        assert_eq!(gap(-50_000.0) as i32, 20_130);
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
            water_drag: 5.0,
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
        let step = GAME_STEP;
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        let f = Vec2::new(0.0, 6000.0);
        // Below the cap: unchanged.
        assert_eq!(limit_force(f, Vec2::ZERO, 100.0, 64.0), Some(f));
        // At the cap: nothing more in that direction.
        let capped = limit_force(f, Vec2::new(0.0, 64.0), 100.0, 64.0).expect("force");
        assert_eq!(capped.y, 0.0);
        // A pure slowing force passes.
        assert_eq!(limit_force(f, Vec2::new(0.0, -80.0), 100.0, 64.0), Some(f));
        // Tiny forces are dropped; no mass or an invalid cap drops too.
        assert_eq!(
            limit_force(Vec2::new(0.05, 0.05), Vec2::ZERO, 1.0, 64.0),
            None
        );
        assert_eq!(limit_force(f, Vec2::ZERO, 0.0, 64.0), None);
        assert_eq!(limit_force(f, Vec2::ZERO, 1.0, f32::NAN), None);
        // The trigger is the total new speed: a force perpendicular to a
        // fast motion is clamped to cap + |v| of added velocity.
        let side =
            limit_force(Vec2::new(0.0, 10_000.0), Vec2::new(63.0, 0.0), 1.0, 64.0).expect("force");
        assert!(close(side.y * step, 64.0 + 63.0), "{side:?}");
        // Along the motion near the cap: the rest up to the cap (total |v|).
        let along =
            limit_force(Vec2::new(600.0, 0.0), Vec2::new(15.0, 0.0), 1.0, 16.0).expect("force");
        assert!(close(along.x * step, 1.0), "{along:?}");
        // Reversing past the cap: cap + |v|.
        let rev =
            limit_force(Vec2::new(-6000.0, 0.0), Vec2::new(15.0, 0.0), 1.0, 16.0).expect("force");
        assert!(close(rev.x * step, -31.0), "{rev:?}");
        // The range check comes after clamping.
        let huge = limit_force(Vec2::new(2e10, 0.0), Vec2::ZERO, 1.0, 64.0).expect("force");
        assert!(close(huge.x * step, 64.0));
        assert_eq!(
            limit_force(Vec2::new(2e10, 0.0), Vec2::ZERO, 1e9, 64.0),
            None
        );
    }
}
