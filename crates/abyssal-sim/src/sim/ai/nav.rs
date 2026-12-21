// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Navigation in the world: the character's path search environment
//! (frames, penalties, visibility), planning and re-planning, following a
//! path on foot, on ladders, on stairs and swimming, door handling with
//! buttons, and wandering inside a room.
//!
//! Rules: docs/specs/ai-pathfinding.md §4.5 (validity rays), §4.8
//! (character penalties), §7.1 (planning), §7.2 (following), §7.3 (doors),
//! §7.6 (indoor wander).
//!
//! Not implemented (no data yet): obstructed connections by docked subs
//! (§2.8), blocked cave nodes (§3.3), the swimming skip-ahead outside
//! (§7.1 step 3.1) and floor-gap traversability (§2.2).

use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::body::{Body, origin};
use super::pathfinder::{self, Graph, Node, Request, SearchEnv, SteeringPath};
use super::steering::Steering;
use crate::physics::category;
use crate::sim::characters::{Character, CharacterStatics, Ragdoll, anim};
use crate::sim::doors::DoorState;
use crate::sim::fire::HullFires;
use crate::sim::interaction::reach::{self, Spaces};
use crate::sim::interaction::{Force, ItemInteract, act};
use crate::sim::water::{GapState, HullState};
use crate::sim::{Physics, Unsynced};

// Matches original behaviour: constants of ai-pathfinding.md §11.
const GAP_PENALTY: f32 = 100.0;
const FIRE_PENALTY: f32 = 10.0;
const DEEP_WATER_PENALTY: f32 = 500.0;
const OVERFULL_PENALTY: f32 = 1000.0;
const VERTICAL_PENALTY: f32 = 10.0;
const CLIMB_RISE: f32 = 0.6;
const MIN_HEIGHT: f32 = 161.25;
const MIN_REACH: f32 = 16.125;
const STACKED_LADDER_X: f32 = 5.0;
const TARGET_MOVED: f32 = 1.0;
const OUTSIDE_PENALTY: f32 = 100.0;

/// What a seek passes to the path finder.
#[derive(Default)]
pub struct SeekOptions<'f> {
    /// Start-node filter.
    pub start: Option<&'f dyn Fn(&Node) -> bool>,
    /// End-node filter.
    pub end: Option<&'f dyn Fn(&Node) -> bool>,
    /// Node filter.
    pub node: Option<&'f dyn Fn(&Node) -> bool>,
    /// Visibility check for end nodes.
    pub check_visibility: bool,
    /// Extra penalty per step from an outdoor node.
    pub outside_penalty: f32,
}

/// The world-backed search environment of one character (§4).
pub struct CharEnv<'a, 'f> {
    /// The world.
    pub world: &'a World,
    /// The character.
    pub body: &'a Body,
    /// Sub origins.
    pub spaces: Spaces,
    /// Filters.
    pub opts: &'a SeekOptions<'f>,
    /// The character has a diving suit (penalties).
    pub has_suit: bool,
}

impl<'a, 'f> CharEnv<'a, 'f> {
    /// A new environment.
    pub fn new(world: &'a World, body: &'a Body, opts: &'a SeekOptions<'f>) -> Self {
        Self {
            world,
            body,
            spaces: Spaces::capture(world),
            opts,
            has_suit: super::items::has_diving_suit(world, body.e),
        }
    }

    fn node_world(&self, n: &Node) -> [f32; 2] {
        let o = n.sub.map_or([0.0; 2], |s| self.spaces.origin(s));
        [n.pos[0] + o[0], n.pos[1] + o[1]]
    }

    fn host_origin(&self) -> [f32; 2] {
        self.body.sub.map_or([0.0; 2], |s| self.spaces.origin(s))
    }

    /// A host-frame point (m) in the solver space of the host.
    fn solver(&self, p: Vec2) -> Vec2 {
        let o = self.host_origin();
        self.spaces
            .to_solver([p.x * 100.0 + o[0], p.y * 100.0 + o[1]], self.body.sub)
    }

    fn in_water(&self, n: &Node) -> bool {
        node_in_water(self.world, n)
    }
}

/// A node is in water: outside any hull, or the hull's surface is above
/// it (§2.2).
pub fn node_in_water(world: &World, n: &Node) -> bool {
    match n.hull.and_then(|h| world.get::<HullState>(h)) {
        None => true,
        Some(h) => h.surface > n.pos[1],
    }
}

impl SearchEnv for CharEnv<'_, '_> {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        let w = self.node_world(n);
        let o = self.host_origin();
        Vec2::new((w[0] - o[0]) * 0.01, (w[1] - o[1]) * 0.01)
    }

    fn node_filter(&self, n: &Node) -> bool {
        self.opts.node.is_none_or(|f| f(n))
    }

    fn start_filter(&self, n: &Node) -> bool {
        self.opts.start.is_none_or(|f| f(n))
    }

    fn end_filter(&self, n: &Node) -> bool {
        self.opts.end.is_none_or(|f| f(n))
    }

    fn node_penalty(&self, n: &Node) -> Option<f32> {
        if n.disabled {
            return None;
        }
        let Some(gap) = n.gap.and_then(|g| self.world.get::<GapState>(g)) else {
            return Some(0.0);
        };
        if gap.open >= 0.9 {
            return Some(0.0);
        }
        match n.door {
            None => Some(GAP_PENALTY),
            Some(d) => can_access_door(self.world, self.body, d).then_some(0.0),
        }
    }

    fn step_penalty(&self, a: &Node, b: &Node) -> Option<f32> {
        let mut penalty = self.node_penalty(b)?;
        let pa = self.temp_pos(a);
        let pb = self.temp_pos(b);
        let rise = pb.y - pa.y;
        let b_above_water = b
            .hull
            .and_then(|h| self.world.get::<HullState>(h))
            .is_some_and(|h| h.surface < b.pos[1]);
        // Climb test (§4.8 step 3).
        if rise > CLIMB_RISE
            && rise > (pb.x - pa.x).abs()
            && a.stairs.is_none()
            && b.stairs.is_none()
            && b_above_water
            && !self.in_water(a)
        {
            let ladder = b.ladder.or(a.ladder)?;
            if !self.body.can_climb || !interactable(self.world, self.body.e, ladder) {
                return None;
            }
        }
        // The hull of a (§4.8 step 4).
        if let Some(h) = a.hull {
            if let Some(f) = self.world.get::<HullFires>(h) {
                penalty += f.real.iter().map(|s| FIRE_PENALTY * s.size[0]).sum::<f32>();
            }
            if let Some(hs) = self.world.get::<HullState>(h) {
                let width = hs.rect.w as f32;
                if width > 0.0 && hs.water / width > 100.0 && !self.has_suit {
                    penalty += DEEP_WATER_PENALTY;
                }
                if hs.water > hs.volume() && !self.has_suit {
                    penalty += OVERFULL_PENALTY;
                }
            }
            if b_above_water
                && a.ladder.is_none()
                && b.ladder.is_none()
                && a.stairs.is_none()
                && b.stairs.is_none()
            {
                penalty += VERTICAL_PENALTY * rise.abs();
            }
        }
        Some(penalty)
    }

    fn gap_fits(&self, n: &Node) -> bool {
        n.gap
            .and_then(|g| self.world.get::<GapState>(g))
            .is_none_or(|g| g.size() > self.body.min_gap())
    }

    fn visible(&self, from: Vec2, n: &Node, start: bool) -> bool {
        let to = self.temp_pos(n);
        let on_stairs = start && self.body.stairs.is_some();
        !blocked(self.world, self.solver(from), self.solver(to), on_stairs)
    }

    fn inside_sub(&self, n: &Node) -> bool {
        n.sub.is_some() && (self.body.sub.is_some() || n.hull.is_some())
    }

    fn other_sub(&self, n: &Node) -> bool {
        n.sub != self.body.sub && (self.body.sub.is_some() || n.hull.is_some())
    }
}

/// The visibility ray of §4.5 between two solver points: walls, level and
/// stairs (platforms ignored); a stairs hit blocks only when the character
/// stands on stairs.
pub fn blocked(world: &World, from: Vec2, to: Vec2, on_stairs: bool) -> bool {
    if (from - to).length_squared() < 0.0001 {
        return false;
    }
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let statics = world.get_resource::<CharacterStatics>();
    let solver = physics.0.solver();
    let mut best: Option<(f32, bool)> = None;
    solver.ray_cast_filtered(
        from,
        to,
        category::WALL | category::LEVEL | category::STAIRS,
        |fh, _, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let hull = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&crate::EntityId(u)))
            });
            if f.is_sensor() || hull {
                return -1.0;
            }
            let stairs = f.filter().categories & category::STAIRS != 0;
            if best.is_none_or(|(b, _)| fraction < b) {
                best = Some((fraction, stairs));
            }
            fraction
        },
    );
    match best {
        None => false,
        Some((_, true)) => on_stairs,
        Some((_, false)) => true,
    }
}

/// The first wall or item-blocking body hit by a 10 m horizontal ray from
/// the character (`ai-pathfinding.md` §7.6); `None` when nothing is hit.
/// Sensors and hull fixtures are ignored.
pub fn wall_body(world: &World, body: &Body, dir: f32) -> Option<BodyHandle> {
    const RAY: f32 = 10.0;
    let physics = world.get_resource::<Physics>()?;
    let statics = world.get_resource::<CharacterStatics>();
    let spaces = Spaces::capture(world);
    let from = spaces.to_solver(body.world, body.sub);
    let to = Vec2::new(from.x + dir * RAY, from.y);
    let solver = physics.0.solver();
    let mut best: Option<(f32, BodyHandle)> = None;
    solver.ray_cast_filtered(
        from,
        to,
        category::WALL | category::ITEM_BLOCKING,
        |fh, _, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let hull = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&crate::EntityId(u)))
            });
            if f.is_sensor() || hull {
                return -1.0;
            }
            if best.is_none_or(|(b, _)| fraction < b) {
                best = Some((fraction, f.body()));
            }
            fraction
        },
    );
    best.map(|(_, b)| b)
}

/// Signed horizontal distance (px) from the character to a body's origin
/// (positive when the body is to the right); `None` once the body is gone.
/// The wander measures to the body's position, not to the ray's hit point
/// (`ai-pathfinding.md` §7.6).
pub fn body_dx(world: &World, body: &Body, handle: BodyHandle) -> Option<f32> {
    let physics = world.get_resource::<Physics>()?;
    let b = physics.0.solver().body(handle)?;
    let from = Spaces::capture(world).to_solver(body.world, body.sub);
    Some((b.position().x - from.x) * 100.0)
}

/// The ladder or button item is interactable by the character.
pub fn interactable(world: &World, e: Entity, item: Entity) -> bool {
    let spaces = Spaces::capture(world);
    reach::who(world, e, &spaces).is_some_and(|who| reach::interactable(world, &who, item))
}

/// The character can interact with the item from where it stands
/// (`interaction.md` §3.4, linked items not counted).
pub fn can_reach(world: &World, e: Entity, item: Entity) -> bool {
    let spaces = Spaces::capture(world);
    reach::who(world, e, &spaces)
        .is_some_and(|who| reach::can_interact_with(world, &who, item, &spaces, false).is_some())
}

/// A door can be traversed (open or broken, not impassable).
pub fn door_traversable(world: &World, door: Entity) -> bool {
    world
        .get::<DoorState>(door)
        .is_none_or(|d| !d.impassable && (d.broken || (d.open && d.amount > 0.0)))
}

fn integrated_buttons(world: &World, door: Entity) -> bool {
    world
        .get::<ItemInteract>(door)
        .is_some_and(|i| i.components.iter().any(|c| c.integrated_buttons))
}

/// The buttons that open a door (§7.3 step 4): controllers wired to it,
/// else controllers of items linked to it.
pub fn door_buttons(world: &World, door: Entity) -> Vec<Entity> {
    let wired: Vec<Entity> = act::connected_controllers(world, door)
        .into_iter()
        .map(|(e, _)| e)
        .collect();
    if !wired.is_empty() {
        return wired;
    }
    world
        .get::<ItemInteract>(door)
        .map(|i| {
            i.links
                .iter()
                .copied()
                .filter(|&l| {
                    world
                        .get::<ItemInteract>(l)
                        .and_then(ItemInteract::first_controller)
                        .is_some()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `HasAccess` of a component of an item: interactable, and the
/// component's `Picked` rules (`reach::has_access`).
fn component_access(world: &World, character: Entity, item: Entity, k: usize) -> bool {
    interactable(world, character, item)
        && world
            .get::<ItemInteract>(item)
            .and_then(|ii| ii.components.get(k))
            .is_some_and(|c| reach::has_access(world, character, item, c))
}

/// `Door.HasAccess` (`doors.md` §5): interactable, the door component's
/// `Picked` rules (an ID card), then: integrated buttons → yes; else no
/// buttons at all, or any button the character has access to.
pub fn door_has_access(world: &World, character: Entity, door: Entity) -> bool {
    let Some(k) = world.get::<ItemInteract>(door).and_then(|ii| {
        ii.components
            .iter()
            .position(|c| c.integrated_buttons || c.name.eq_ignore_ascii_case("door"))
    }) else {
        return interactable(world, character, door);
    };
    if !component_access(world, character, door, k) {
        return false;
    }
    if integrated_buttons(world, door) {
        return true;
    }
    let buttons = door_buttons(world, door);
    buttons.is_empty() || buttons.iter().any(|&b| button_access(world, character, b))
}

/// `Controller.HasAccess`: interactable and the controller's `Picked`
/// rules.
fn button_access(world: &World, character: Entity, button: Entity) -> bool {
    let Some(k) = world.get::<ItemInteract>(button).and_then(|ii| {
        ii.components.iter().position(|c| {
            c.role == abyssal_content::prefabs::interaction::ComponentRole::Controller
        })
    }) else {
        return false;
    };
    component_access(world, character, button, k)
}

/// The door is one the character should break (`ai-pathfinding.md` §7.3
/// step 2): monsters breaking doors of subs that are not their team's.
fn should_break(world: &World, body: &Body, door: Entity) -> bool {
    body.break_doors
        && world
            .get::<crate::sim::ItemCondition>(door)
            .is_none_or(|c| c.value > 0.0)
}

/// Access to a door (§7.3 `CanAccessDoor`) without a button filter.
pub fn can_access_door(world: &World, body: &Body, door: Entity) -> bool {
    access_door(world, body, door, None).0
}

/// `CanAccessDoor` with an optional button filter: the access and the
/// buttons that passed (with the filter).
fn access_door(
    world: &World,
    body: &Body,
    door: Entity,
    filter: Option<&dyn Fn(Entity) -> bool>,
) -> (bool, Vec<Entity>) {
    let Some(d) = world.get::<DoorState>(door) else {
        return (true, Vec::new());
    };
    let traversable = !d.impassable && (d.broken || d.open);
    if traversable && (filter.is_none() || d.broken) {
        return (true, Vec::new());
    }
    let breaking = should_break(world, body, door);
    if !d.open {
        if !interactable(world, body.e, door) {
            return (false, Vec::new());
        }
        if !breaking && (d.is_stuck || d.jammed || !body.can_interact || body.hands_disabled) {
            return (false, Vec::new());
        }
    }
    if integrated_buttons(world, door) {
        return (
            d.open || door_has_access(world, body.e, door) || breaking,
            Vec::new(),
        );
    }
    // Wired controllers first, then controllers of linked items.
    let wired: Vec<Entity> = act::connected_controllers(world, door)
        .into_iter()
        .map(|(e, _)| e)
        .collect();
    let mut found = !wired.is_empty();
    let pass = |b: Entity| button_access(world, body.e, b) && filter.is_none_or(|f| f(b));
    let mut passed: Vec<Entity> = wired.iter().copied().filter(|&b| pass(b)).collect();
    if passed.is_empty() {
        let linked: Vec<Entity> = world
            .get::<ItemInteract>(door)
            .map(|i| {
                i.links
                    .iter()
                    .copied()
                    .filter(|&l| {
                        world
                            .get::<ItemInteract>(l)
                            .and_then(ItemInteract::first_controller)
                            .is_some()
                    })
                    .collect()
            })
            .unwrap_or_default();
        found |= !linked.is_empty();
        passed = linked.into_iter().filter(|&b| pass(b)).collect();
    }
    if d.open || breaking {
        return (true, passed);
    }
    let ok = if found {
        !passed.is_empty()
    } else {
        door_has_access(world, body.e, door)
    };
    (ok, passed)
}

/// An unsynced U(a, b) draw.
pub fn rand(world: &mut World, a: f32, b: f32) -> f32 {
    let mut rng = world.resource_mut::<Unsynced>();
    abyssal_core::random::range_f32(&mut rng.0, a, b)
}

/// Navigation context of one decision.
pub struct Nav<'w> {
    /// The world.
    pub world: &'w mut World,
    /// The character.
    pub body: &'w Body,
    /// Its steering.
    pub steering: &'w mut Steering,
    /// The graph.
    pub graph: &'w Graph,
    /// Visible hulls (door closing).
    pub visible: &'w [Entity],
    /// `pathfinderpriority` (1 for humans).
    pub priority: f32,
}

impl Nav<'_> {
    /// Host position (m).
    pub fn host(&self) -> Vec2 {
        Vec2::new(self.body.pos[0] * 0.01, self.body.pos[1] * 0.01)
    }

    fn node_world(&self, n: usize) -> [f32; 2] {
        let node = &self.graph.nodes[n];
        let o = origin(self.world, node.sub);
        [node.pos[0] + o[0], node.pos[1] + o[1]]
    }

    fn node_host(&self, n: usize) -> [f32; 2] {
        let w = self.node_world(n);
        let o = origin(self.world, self.body.sub);
        [w[0] - o[0], w[1] - o[1]]
    }

    /// Finds a path to `target` (host frame, m) without installing it.
    pub fn find(&self, target: Vec2, opts: &SeekOptions<'_>) -> SteeringPath {
        let env = CharEnv::new(self.world, self.body, opts);
        let inside = self.body.sub.is_some();
        let penalize = inside && !env.has_suit;
        let req = Request {
            start: self.host(),
            end: target,
            inside_submarine: inside,
            penalize_outdoor: penalize,
            check_end_visibility: opts.check_visibility,
            check_start_visibility: true,
            outside_penalty: opts.outside_penalty + if penalize { OUTSIDE_PENALTY } else { 0.0 },
            current: self.steering.path.as_ref(),
            start_hull: self.body.hull,
        };
        pathfinder::find_path(self.graph, &env, &req, None)
    }

    /// Indoor seek (§7 "Indoor seek"): plans if needed (§7.1), then adds
    /// `weight` × the unit direction of the path (§7.2).
    pub fn seek(&mut self, target: Vec2, weight: f32, opts: &SeekOptions<'_>) {
        self.plan(target, opts);
        let mut d = self.diff_and_advance();
        if d.length_squared() > 0.0 {
            d.normalize();
            self.steering.acc += weight * d;
        }
    }

    /// §7.1 planning and re-planning.
    fn plan(&mut self, target: Vec2, opts: &SeekOptions<'_>) {
        let s = &*self.steering;
        let mut needs_new = match &s.path {
            None => true,
            Some(p) => p.unreachable || p.finished() || p.at_end() || p.current().is_none(),
        };
        if !needs_new
            && self.body.sub.is_some()
            && self.priority > 0.5
            && s.target
                .is_none_or(|t| (t - target).length() > TARGET_MOVED)
        {
            needs_new = true;
        }
        if !(needs_new || s.path_timer < -1.0) {
            return;
        }
        self.steering.dirty = true;
        if !needs_new && let Some(c) = self.steering.path.as_ref().and_then(SteeringPath::current) {
            let node = &self.graph.nodes[c];
            if self.body.sub.is_some() {
                let tm = self
                    .world
                    .get::<Ragdoll>(self.body.e)
                    .map_or(Vec2::ZERO, |r| r.target_movement);
                // Quirk: "not moving" sums the components.
                if node.ladder.is_none() && node.door.is_none() && tm.x + tm.y == 0.0 {
                    needs_new = true;
                }
            } else if node.hull.is_some() {
                let p = self.node_host(c);
                if (p[0] - self.body.pos[0]).hypot(p[1] - self.body.pos[1]) > 200.0 {
                    needs_new = true;
                }
            }
        }
        if self.steering.path_timer >= 0.0 {
            return;
        }
        self.steering.target = Some(target);
        let new = self.find(target, opts);
        let accept = needs_new || self.accept(&new);
        if accept {
            if self.steering.path.is_some() {
                self.check_doors();
            }
            self.steering.path = Some(new);
        }
        let t = rand(self.world, 1.0, 1.2);
        self.steering.path_timer = lerp(3.0, 1.0, self.priority) * t;
        self.steering.dirty = false;
    }

    /// §7.1 step 3.4 acceptance of a new path while the old one is valid.
    fn accept(&self, new: &SteeringPath) -> bool {
        let Some(old) = &self.steering.path else {
            return true;
        };
        let Some(cur) = old.current() else {
            return true;
        };
        if new.nodes.is_empty() || new.unreachable {
            return false;
        }
        let same_len = old.nodes.len() == new.nodes.len();
        let identical = same_len
            && old
                .nodes
                .iter()
                .zip(&new.nodes)
                .take(new.nodes.len().saturating_sub(1))
                .all(|(a, b)| a == b);
        if identical {
            return false;
        }
        if !self.body.climbing {
            let t = old.index as f32 / (old.nodes.len().saturating_sub(1)).max(1) as f32;
            if new.cost < old.cost * lerp(0.95, 0.0, t) {
                return true;
            }
            if self.body.sub.is_some()
                && let Some(&first) = new.nodes.first()
            {
                let d_old = dist(self.node_host(cur), self.body.pos);
                let d_new = dist(self.node_host(first), self.body.pos);
                if d_old > 3.0 * d_new {
                    return true;
                }
            }
        }
        // Keeping the old path, but its current node is not visible.
        let spaces = Spaces::capture(self.world);
        let to = self.node_world(cur);
        let from = self.body.world;
        let f = spaces.to_solver(from, self.body.sub);
        let t = spaces.to_solver(to, self.body.sub);
        blocked(self.world, f, t, self.body.stairs.is_some())
    }

    /// §7.2 `GetDiffAndAdvance`: the vector toward the current node after
    /// possibly advancing.
    fn diff_and_advance(&mut self) -> Vec2 {
        let Some(path) = self.steering.path.clone() else {
            return Vec2::ZERO;
        };
        if path.unreachable {
            return Vec2::ZERO;
        }
        if path.finished() {
            let t = self.steering.target.unwrap_or(self.host());
            return t - self.host();
        }
        let Some(cur) = path.current() else {
            return Vec2::ZERO;
        };
        // Door check timing (step 3).
        let fast = self.body.velocity.length() > self.body.speeds[0] * 1.1;
        let check_time = if self.steering.acc.length_squared() > 0.0 {
            if fast { 0.1 } else { 0.3 }
        } else {
            f32::INFINITY
        };
        self.steering.door_timer = self.steering.door_timer.min(check_time);
        let mut ran = false;
        if !self.body.hands_disabled && self.steering.door_timer <= 0.0 {
            self.check_doors();
            ran = true;
        }
        // Waiting for a door (step 4).
        if self.steering.button_timer > 0.0
            && let Some((door, true)) = self.steering.last_door
            && self
                .world
                .get::<DoorState>(door)
                .is_some_and(|d| d.amount < 1.0)
        {
            self.steering.reset();
            return Vec2::ZERO;
        }
        // Path may have changed through the door check.
        let Some(path) = self.steering.path.clone() else {
            return Vec2::ZERO;
        };
        if path.unreachable || path.current() != Some(cur) {
            return Vec2::ZERO;
        }
        let next = path.next();
        let cn = self.graph.nodes[cur].clone();
        let nn = next.map(|n| self.graph.nodes[n].clone());
        let np = self.node_host(cur);
        let mut diff = [np[0] - self.body.pos[0], np[1] - self.body.pos[1]];
        let hd = diff[0].abs();
        let vd = diff[1].abs();
        let diving = self.body.in_water && self.body.head_in_water;
        let lad = |n: &Node| {
            n.ladder
                .filter(|&l| interactable(self.world, self.body.e, l))
        };
        let cur_ladder = lad(&cn);
        let next_ladder = nn.as_ref().and_then(lad);
        let ladders = cur_ladder.or(next_ladder);
        let [width, height] = self.body.size;
        // Step 6.
        let mut use_ladders = self.body.can_climb && ladders.is_some();
        if use_ladders {
            if self.body.climbing && hd - width > vd {
                use_ladders = false;
            } else if !self.body.climbing
                && let Some(n) = next
                && self.graph.nodes[n].ladder.is_none()
            {
                let p = self.node_host(n);
                if (p[0] - self.body.pos[0]).abs() > (p[1] - self.body.pos[1]).abs() {
                    use_ladders = false;
                }
            } else if diving && self.steering.acc.y < 1.0 {
                use_ladders = false;
            }
        }
        // Step 7.
        if self.body.climbing && !use_ladders && !(path.at_end() && ladders.is_some()) {
            stop_climbing(self.world, self.body.e);
        }
        // Step 8.
        let mut climbing = self.body.climbing;
        if use_ladders
            && let Some(l) = ladders
            && self.body.secondary != Some(l)
        {
            if can_reach(self.world, self.body.e, l) {
                if grab_ladder(self.world, self.body.e, l) {
                    climbing = true;
                }
            } else if let Some(p) = path.previous()
                && let Some(pl) = self.graph.nodes[p].ladder
                && pl != l
                && self.body.secondary != Some(pl)
                && interactable(self.world, self.body.e, pl)
                && self.ladder_dx(pl, l) <= STACKED_LADDER_X
                && grab_ladder(self.world, self.body.e, pl)
            {
                climbing = true;
            }
        }
        let secondary = self
            .world
            .get::<crate::sim::interaction::Interactor>(self.body.e)
            .and_then(|s| s.secondary);
        let mut advance = false;
        if climbing && use_ladders {
            // Step 9.
            if cur_ladder.is_none() && next_ladder.is_some() && secondary == next_ladder {
                advance = true;
            } else {
                let margin = width;
                let both = cn.ladder.is_some() && nn.as_ref().is_some_and(|n| n.ladder.is_some());
                if both {
                    diff[0] = 0.0;
                }
                if vd < 1.25 * height / 2.0 {
                    let other = nn
                        .as_ref()
                        .and_then(|n| n.ladder)
                        .filter(|&l| Some(l) != cn.ladder && can_reach(self.world, self.body.e, l));
                    if let Some(l) = other {
                        if grab_ladder(self.world, self.body.e, l) {
                            advance = true;
                        }
                    } else {
                        let going_down = diff[1] < 0.0;
                        let above_floor = if going_down {
                            self.body.pos[1] > self.body.floor
                        } else {
                            (self.body.bottom - self.body.floor) / 100.0 > -0.1
                        };
                        if above_floor {
                            if vd < margin {
                                advance = true;
                            } else if !path.at_end() {
                                let far = match nn.as_ref() {
                                    None => true,
                                    Some(n) => match n.ladder {
                                        None => true,
                                        Some(_) => {
                                            let p = self.node_host(next.unwrap_or(cur));
                                            (p[0] - self.body.pos[0]).abs() > margin
                                        }
                                    },
                                };
                                if far {
                                    stop_climbing(self.world, self.body.e);
                                }
                            }
                        }
                    }
                } else if cur_ladder.is_some()
                    && let Some(n) = next
                {
                    let p = self.node_host(n);
                    let below_cur = np[1] < self.body.pos[1];
                    let below_next = p[1] < self.body.pos[1];
                    if below_cur != below_next
                        || (cn.ladder.is_some()
                            && cn.ladder == self.graph.nodes[n].ladder
                            && below_cur
                            && p[1] > np[1])
                    {
                        advance = true;
                    }
                }
            }
        } else if self.body.in_water {
            // Step 10: swimming.
            if cn.door.is_none_or(|d| door_traversable(self.world, d)) {
                let speed = self.body.velocity.length();
                let target = (self.body.longest() / 2.0
                    * lerp(1.0, 5.0, (speed / 10.0).clamp(0.0, 1.0)))
                .max(0.5);
                let other_hull = cn.hull != self.body.hull;
                let d = hd + if other_hull { 2.0 * vd } else { vd };
                if d < target {
                    advance = true;
                }
            }
        } else {
            // Step 11: walking.
            let bottom = self.body.bottom;
            let char_height = (height + self.body.height_from_floor).max(MIN_HEIGHT);
            let too_high = np[1] > bottom + char_height;
            let mut too_low = np[1] < bottom;
            let mut speed_factor = lerp(
                1.0,
                10.0,
                (self.body.velocity.x.abs() / 5.0).clamp(0.0, 1.0),
            );
            if cn.stairs.is_none() {
                let check = next.unwrap_or(cur);
                let cy = self.node_host(check)[1];
                let below_enough = cy < self.body.pos[1] - height / 2.0;
                if below_enough && !self.body.can_climb {
                    let hatch = [Some(cur), next].into_iter().flatten().any(|n| {
                        self.graph.nodes[n].door.is_some_and(|d| {
                            door_traversable(self.world, d)
                                && self.world.get::<DoorState>(d).is_some_and(|s| s.horizontal)
                                && self.node_host(n)[1] < self.body.pos[1]
                        })
                    });
                    if hatch || (cur_ladder.is_some() && !too_low && cn.door.is_none()) {
                        advance = true;
                    }
                } else if vd < height / 2.0 {
                    diff[1] = 0.0;
                }
            } else if nn.as_ref().is_none_or(|n| n.stairs != cn.stairs) {
                speed_factor = 1.0;
                too_low = too_low || np[1] < bottom + 0.25 * self.body.height_from_floor;
            }
            let target = (width / 2.0 * speed_factor).max(MIN_REACH);
            let door_ok = cn.door.is_none_or(|d| door_traversable(self.world, d));
            let ladder_chain =
                cn.ladder.is_some() && nn.as_ref().is_some_and(|n| n.ladder.is_some());
            if !too_high && !too_low && hd < target && door_ok && !ladder_chain {
                advance = true;
            }
        }
        let diff_v = Vec2::new(diff[0] * 0.01, diff[1] * 0.01);
        if advance {
            if !ran {
                self.check_doors();
            }
            if let Some(p) = self.steering.path.as_mut() {
                p.skip_to_next();
                if p.finished() {
                    return Vec2::ZERO;
                }
            }
            return diff_v;
        }
        diff_v
    }

    fn ladder_dx(&self, a: Entity, b: Entity) -> f32 {
        let spaces = Spaces::capture(self.world);
        let x = |e| reach::item_geo(self.world, e, &spaces).map(|g| g.rect.center()[0]);
        match (x(a), x(b)) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => f32::INFINITY,
        }
    }

    /// The door check (§7.3 `CheckDoorsInPath`).
    pub fn check_doors(&mut self) {
        self.steering.door_timer = 0.3;
        if !self.body.can_interact {
            return;
        }
        let Some(path) = self.steering.path.clone() else {
            return;
        };
        let Some(cur) = path.current() else {
            return;
        };
        for i in 0..5usize {
            // The door of this transition and whether it should be open.
            let next_door = path.next().and_then(|n| self.graph.nodes[n].door);
            let (door, should_open, first, second) = if path.nodes.len() == 1 || next_door.is_some()
            {
                if i > 0 {
                    break;
                }
                let n = path.next().unwrap_or(cur);
                let Some(d) = self.graph.nodes[n].door else {
                    break;
                };
                (d, true, n, None)
            } else {
                let (a, b) = if i == 0 {
                    (Some(cur), path.next())
                } else {
                    let Some(k) = path.index.checked_sub(i) else {
                        break;
                    };
                    (path.nodes.get(k).copied(), Some(cur))
                };
                let Some(a) = a else {
                    break;
                };
                let Some(d) = self.graph.nodes[a].door else {
                    continue;
                };
                let open = match b {
                    None => {
                        let n = &self.graph.nodes[a];
                        n.sub.is_none() || self.door_leads_out(d)
                    }
                    Some(b) => self.keep_open(d, b),
                };
                (d, open, a, b)
            };
            let _ = first;
            let Some(state) = self.world.get::<DoorState>(door).cloned() else {
                break;
            };
            let is_open = state.open || state.broken;
            if is_open == should_open {
                continue;
            }
            if !should_open && !self.may_close(door) {
                continue;
            }
            // Access first (with the button filter), then press
            // (`ai-pathfinding.md` §7.3 door check).
            let next_pos = second.map(|b| self.node_world(b));
            let (access, buttons) = self.door_access_for(door, next_pos);
            if !access {
                if should_open && let Some(p) = self.steering.path.as_mut() {
                    p.unreachable = true;
                }
                return;
            }
            let fresh = self.steering.button_timer <= 0.0
                || self.steering.last_door != Some((door, should_open));
            let pressed = if integrated_buttons(self.world, door) {
                if fresh && can_reach(self.world, self.body.e, door) {
                    Some(act::try_interact(
                        self.world,
                        self.body.e,
                        door,
                        Force::Select,
                    ))
                } else {
                    None
                }
            } else if let Some(&b) = buttons.first() {
                if fresh {
                    Some(
                        act::try_interact(self.world, self.body.e, b, Force::Select)
                            || act::try_interact(self.world, self.body.e, b, Force::Use),
                    )
                } else {
                    None
                }
            } else {
                // No usable button (a door opened by other means): look
                // further back along the path.
                continue;
            };
            match pressed {
                Some(true) => {
                    self.steering.last_door = Some((door, should_open));
                    self.steering.button_timer = if should_open { 1.0 } else { 0.0 };
                }
                Some(false) => self.steering.button_timer = 0.0,
                None => {}
            }
            break;
        }
    }

    fn door_leads_out(&self, door: Entity) -> bool {
        let Some(gap) = self.world.get::<DoorState>(door).and_then(|d| d.gap) else {
            return false;
        };
        self.world.get::<GapState>(gap).is_some_and(|g| {
            !g.is_room_to_room()
                || g.links.iter().all(|&h| {
                    self.world
                        .get::<HullState>(h)
                        .is_some_and(|s| !s.is_wet_room)
                })
        })
    }

    /// While passing a door: keep it open until the character is a body
    /// length past it (§7.3).
    fn keep_open(&self, door: Entity, second: usize) -> bool {
        let Some(d) = self.world.get::<DoorState>(door) else {
            return true;
        };
        let spaces = Spaces::capture(self.world);
        let Some(geo) = reach::item_geo(self.world, door, &spaces) else {
            return true;
        };
        let c = geo.rect.center();
        let o = origin(self.world, self.body.sub);
        let door_host = [c[0] - o[0], c[1] - o[1]];
        let sp = self.node_host(second);
        let axis = usize::from(d.horizontal);
        let dir = (sp[axis] - door_host[axis]).signum();
        let size = if d.horizontal || self.body.in_water {
            self.body.longest()
        } else {
            self.body.size[0]
        };
        (door_host[axis] - self.body.pos[axis]) * dir > -size
    }

    /// Closing: bots close doors in friendly subs, not into a friend's face
    /// outside airlocks (§7.3).
    fn may_close(&self, door: Entity) -> bool {
        let wet = |h: Option<Entity>| {
            h.and_then(|h| self.world.get::<HullState>(h))
                .is_some_and(|s| s.is_wet_room)
        };
        let door_hull = {
            let spaces = Spaces::capture(self.world);
            reach::item_geo(self.world, door, &spaces).and_then(|g| {
                let o = g.sub.map_or([0.0; 2], |s| spaces.origin(s));
                let c = g.rect.center();
                let hulls = self
                    .world
                    .resource::<crate::sim::EntityOrder>()
                    .hulls
                    .clone();
                g.sub.and_then(|s| {
                    super::graph::hull_at(self.world, &hulls, s, [c[0] - o[0], c[1] - o[1]])
                })
            })
        };
        if wet(door_hull) || wet(self.body.hull) {
            return true;
        }
        // A friendly, conscious character in a visible hull.
        let team = crate::sim::info::team_of(self.world, self.body.e);
        let chars = self
            .world
            .resource::<crate::sim::EntityOrder>()
            .characters
            .clone();
        !chars.iter().any(|&c| {
            c != self.body.e
                && self.world.get::<Character>(c).is_some_and(|ch| {
                    ch.alive
                        && !ch.incapacitated
                        && ch.hull.is_some_and(|h| self.visible.contains(&h))
                })
                && crate::sim::info::team_of(self.world, c) == team
        })
    }

    /// `CanAccessDoor` with the door check's button filter: a button on
    /// the far side relative to the next node is refused; it must be
    /// within reach and visible (the interaction reach test); the closest
    /// (distance² × 0.1 for buttons linked to the door) comes first.
    fn door_access_for(&self, door: Entity, next: Option<[f32; 2]>) -> (bool, Vec<Entity>) {
        let spaces = Spaces::capture(self.world);
        let door_pos = reach::item_geo(self.world, door, &spaces).map(|g| g.rect.center());
        let horizontal = self
            .world
            .get::<DoorState>(door)
            .and_then(|d| d.gap)
            .and_then(|g| self.world.get::<GapState>(g))
            .is_none_or(|g| g.horizontal);
        let me = self.body.e;
        let world = &*self.world;
        let filter = |b: Entity| {
            let Some(bp) = reach::item_geo(world, b, &spaces).map(|g| g.rect.center()) else {
                return false;
            };
            if let (Some(n), Some(dp)) = (next, door_pos) {
                let axis = usize::from(!horizontal);
                let dir = (n[axis] - dp[axis]).signum();
                if bp[axis] * dir > dp[axis] * dir {
                    return false;
                }
            }
            can_reach(world, me, b)
        };
        let (ok, mut buttons) = access_door(world, self.body, door, Some(&filter));
        let linked: Vec<Entity> = world
            .get::<ItemInteract>(door)
            .map(|i| i.links.clone())
            .unwrap_or_default();
        let d2 = |b: Entity| {
            let c = reach::item_geo(world, b, &spaces).map_or([f32::MAX; 2], |g| g.rect.center());
            let d = (c[0] - self.body.world[0]).powi(2) + (c[1] - self.body.world[1]).powi(2);
            if linked.contains(&b) { d * 0.1 } else { d }
        };
        buttons.sort_by(|a, b| d2(*a).total_cmp(&d2(*b)));
        (ok, buttons)
    }

    /// Wander inside a room (§7.6).
    pub fn wander_indoor(&mut self, avoid: f32, stay_still: bool) {
        let host = self
            .world
            .get::<Ragdoll>(self.body.e)
            .map_or(Vec2::ZERO, |r| r.target_movement);
        let hull = self
            .body
            .hull
            .and_then(|h| self.world.get::<HullState>(h))
            .cloned();
        match hull {
            Some(h) if !self.body.in_water => {
                let width = h.rect.w as f32;
                if width < (3.0 * avoid).max(400.0) && stay_still {
                    self.steering.reset();
                } else {
                    // The bodies are found every 1 s; the distances are
                    // measured every update, so the step away from a wall
                    // stops as soon as the bot is clear (§7.6).
                    if self.steering.wander_timer <= 0.0 || self.steering.wander_bodies.is_none() {
                        self.steering.wander_bodies = Some([
                            wall_body(self.world, self.body, -1.0),
                            wall_body(self.world, self.body, 1.0),
                        ]);
                        self.steering.wander_timer = 1.0;
                    }
                    let [left_body, right_body] = self.steering.wander_bodies.unwrap_or([None; 2]);
                    let mut left = self.body.pos[0] - h.rect.x as f32;
                    let mut right = (h.rect.x + h.rect.w) as f32 - self.body.pos[0];
                    if let Some(dx) = left_body.and_then(|b| body_dx(self.world, self.body, b)) {
                        left = -dx;
                    }
                    if let Some(dx) = right_body.and_then(|b| body_dx(self.world, self.body, b)) {
                        right = dx;
                    }
                    if left < avoid && right < avoid {
                        if (left - right).abs() > avoid / 2.0 {
                            let dir = if left > right { -1.0 } else { 1.0 };
                            self.steering.manual(Vec2::new(dir, 0.0));
                        } else if stay_still {
                            self.steering.reset();
                        }
                    } else if left < avoid {
                        let f = ((avoid - left) / avoid).clamp(0.25, 1.0);
                        self.steering.wander_angle = 0.0;
                        self.steering.manual(Vec2::new(f, 0.0));
                    } else if right < avoid {
                        let f = ((avoid - right) / avoid).clamp(0.25, 1.0);
                        self.steering.wander_angle = std::f32::consts::PI;
                        self.steering.manual(Vec2::new(-f, 0.0));
                    } else {
                        let draw = rand(self.world, 0.0, 1.0);
                        self.steering.wander(host, 1.0, draw);
                    }
                }
                self.steering.acc.y = 0.0;
            }
            _ => {
                let draw = rand(self.world, 0.0, 1.0);
                self.steering.wander(host, 1.0, draw);
            }
        }
    }
}

/// Grabs a ladder with a forced-select `TryInteract` (§7.2 step 8).
pub fn grab_ladder(world: &mut World, e: Entity, ladder: Entity) -> bool {
    act::try_interact(world, e, ladder, Force::Select)
        || crate::sim::interaction::ladders::select(world, e, ladder) && {
            act::set_secondary(world, e, Some(ladder));
            true
        }
}

/// Lets go of the ladder.
pub fn stop_climbing(world: &mut World, e: Entity) {
    let secondary = world
        .get::<crate::sim::interaction::Interactor>(e)
        .and_then(|s| s.secondary);
    if secondary.is_some() {
        act::set_secondary(world, e, None);
    }
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e)
        && rd.anim.state.climbing()
    {
        anim::stop_climbing(&mut rd.anim);
        rd.ignore_platforms = false;
    }
}

/// Linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
