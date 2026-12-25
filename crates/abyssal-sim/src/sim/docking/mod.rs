// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Docking ports: the `DockingPort` item component, docking two submarines
//! (the soft distance joint, the nudge, the lock with its weld joint), the
//! two docking hulls with their gap, edges, door bodies and outside blocker,
//! the power bridge through the port's own wire, undocking, the signals,
//! the connected (docked) submarine sets, and linked subs that start
//! docked.
//!
//! Rules: `docs/specs/docking-port.md` (§2–§11, §14 lights, §16 order);
//! the pure rules are in [`rules`], the load-time placement of linked subs
//! in [`placement`]. Implementation status: the spec's last section.
//!
//! Design: every port item gets a [`DockingPort`] component and an
//! [`ItemParts`](super::items::ItemParts) slot ([`Part::Docking`]), so the
//! item loop updates it in component order and delivers its signals. The
//! joint owner (the port whose dock ran) holds the joint and everything
//! the lock creates ([`Created`]); the partner holds only its door body.
//! Docking hulls and gaps are ordinary [`HullState`] / [`GapState`]
//! entities whose game id was taken and freed at once (`docking-port.md`
//! §8.1 step 7, §12): they carry the number but stay out of the id index,
//! so they never occupy an id.

pub mod placement;
pub mod rules;

use abyssal_core::collections::HashSet;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::ActionType;
use abyssal_physics::{BodyHandle, FixtureHandle, JointHandle, Vec2};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::effects::{ApplyArgs, apply_component_effects};
use super::items::{ItemParts, Part};
use super::machines::ItemLinks;
use super::net::{NetAction, actions};
use super::power::PowerNet;
use super::signals::{self, Signal};
use super::water::{GapState, HullState};
use super::{DoorState, EntityIndex, EntityOrder, GameId, LocalRect, Physics, SubIndex};
use crate::entities::{EntityKind, Gap, Hull};
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::{EntityId, Rect};

use rules::{DirInput, DockingDef, ScanHull};

/// One tick (s).
const DT: f32 = super::clock::STEP as f32;

/// Which joint a port holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockJoint {
    /// The soft phase (§5.1 distance joint).
    Distance(JointHandle),
    /// Locked (§5.1 weld joint).
    Weld(JointHandle),
}

impl DockJoint {
    fn handle(self) -> JointHandle {
        match self {
            Self::Distance(j) | Self::Weld(j) => j,
        }
    }
}

/// What a lock created (§8), owned by the locking port.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Created {
    /// The two docking hulls: index 0 = left (horizontal) / lower
    /// (vertical), with their submarines.
    pub hulls: Vec<Entity>,
    /// The docking gap.
    pub gap: Option<Entity>,
    /// Static edge bodies along the hulls.
    pub edges: Vec<BodyHandle>,
    /// The outside blocker fixture and the submarine whose body holds it.
    pub blocker: Option<(usize, FixtureHandle)>,
    /// Door gaps whose links the lock changed (re-checks disabled).
    pub door_gaps: Vec<Entity>,
}

/// Runtime state of a docking port (§1.2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct DockingPort {
    /// The data (§1.1).
    pub def: DockingDef,
    /// Component index.
    pub component: usize,
    /// Item scale.
    pub scale: f32,
    /// Prefab sprite size × prefab scale (door search, §2.2).
    pub size: [f32; 2],
    /// The partner port.
    pub partner: Option<Entity>,
    /// The `docked` flag (soft and locked phases).
    pub docked: bool,
    /// Docking state `s` (0…1, visual).
    pub state: f32,
    /// Docking direction (−1, 0, +1).
    pub dir: i32,
    /// The joint, when this port owns it.
    pub joint: Option<DockJoint>,
    /// What the lock created, when this port locked.
    pub created: Option<Created>,
    /// This port's copy of the partner's door (§8.4).
    pub door_body: Option<BodyHandle>,
    /// Signals are ignored while > 0 (s).
    pub cooldown: f32,
    /// Soft phase time (s).
    pub force_lock: f32,
    /// The port's door (§2.2), once searched.
    pub door: Option<Entity>,
    /// Links initialised (§2.2).
    pub links_initialised: bool,
    /// Obstructed waypoints handled (§6 step 6, AI hook).
    pub waypoints_done: bool,
    /// `WasDocked`.
    pub was_docked: bool,
    /// The item is hidden (in game or by its layer).
    pub hidden: bool,
}

impl DockingPort {
    /// True while this port holds the weld joint.
    pub fn welded(&self) -> bool {
        matches!(self.joint, Some(DockJoint::Weld(_)))
    }
}

/// The ports in creation order (§1).
#[derive(Resource, Debug, Default, Clone)]
pub struct DockingPorts(pub Vec<Entity>);

/// The level's end outpost: the submarine index that `AtEndExit` tests
/// against (`tutorial-runtime.md` §3.3). Absent or `None` without a level
/// (the test mode): no port is at the end exit.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EndOutpost(pub Option<usize>);

/// `AtEndExit` of port `p`: its submarine is docked to the level's end
/// outpost (some port of `p`'s submarine is docked to a port of that
/// outpost).
pub(crate) fn at_end_exit(world: &World, p: Entity) -> bool {
    let Some(end) = world.get_resource::<EndOutpost>().and_then(|e| e.0) else {
        return false;
    };
    let Some(sub) = sub_of(world, p) else {
        return false;
    };
    let Some(ports) = world.get_resource::<DockingPorts>() else {
        return false;
    };
    ports.0.iter().any(|&q| {
        sub_of(world, q) == Some(sub)
            && world
                .get::<DockingPort>(q)
                .is_some_and(|d| d.docked && d.partner.and_then(|o| sub_of(world, o)) == Some(end))
    })
}

/// Per submarine: the submarines it is docked to and its own port docked
/// to each, in insertion order (`ConnectedDockingPorts`, §11).
#[derive(Resource, Debug, Default, Clone)]
pub struct DockedSubs(pub Vec<Vec<(usize, Entity)>>);

impl DockedSubs {
    /// `DockedTo(sub)`.
    pub fn docked_to(&self, sub: usize) -> Vec<usize> {
        self.0
            .get(sub)
            .map(|l| l.iter().map(|(s, _)| *s).collect())
            .unwrap_or_default()
    }

    /// The connected set of `sub` (itself first, then depth-first).
    pub fn connected(&self, sub: usize) -> Vec<usize> {
        let mut out = vec![sub];
        let mut i = 0;
        while i < out.len() {
            for d in self.docked_to(out[i]) {
                if !out.contains(&d) {
                    out.push(d);
                }
            }
            i += 1;
        }
        out
    }

    fn insert(&mut self, sub: usize, other: usize, port: Entity) {
        if self.0.len() <= sub {
            self.0.resize(sub + 1, Vec::new());
        }
        if !self.0[sub].iter().any(|(s, _)| *s == other) {
            self.0[sub].push((other, port));
        }
    }

    fn remove(&mut self, sub: usize, other: usize) {
        if let Some(l) = self.0.get_mut(sub) {
            l.retain(|(s, _)| *s != other);
        }
    }
}

/// Gaps whose hull links docking manages ("disable hull rechecks",
/// `hull-water.md` §4.4–§4.5).
#[derive(Resource, Debug, Default, Clone)]
pub struct NoRecheckGaps(pub HashSet<Entity>);

/// Errors and notices reported by docking (hull creation failures, docking
/// to the own sub), for the console.
#[derive(Resource, Debug, Default, Clone)]
pub struct DockingMessages(pub Vec<String>);

fn message(world: &mut World, text: String) {
    tracing::warn!("docking: {text}");
    if let Some(mut m) = world.get_resource_mut::<DockingMessages>() {
        m.0.push(text);
        if m.0.len() > 64 {
            m.0.remove(0);
        }
    }
}

// ---------------------------------------------------------------------------
// Build and post-load (§2)
// ---------------------------------------------------------------------------

/// Gives every port item its [`DockingPort`], runs the post-load hooks
/// (§2.3) and docks the linked subs placed at load (§2.4). Runs after the
/// item parts, the power net, the effects and the wiring exist.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    world.insert_resource(DockingPorts::default());
    world.insert_resource(DockedSubs(vec![Vec::new(); records.submarines.len()]));
    world.insert_resource(NoRecheckGaps::default());
    world.insert_resource(DockingMessages::default());
    world.insert_resource(SubTypes(
        records
            .submarines
            .iter()
            .map(|s| s.sub_type.clone())
            .collect(),
    ));
    let mut list = Vec::new();
    for sub in &records.submarines {
        for e in &sub.entities {
            let Some((k, def)) = placement::port_def(e, prefabs) else {
                continue;
            };
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            let size = prefabs
                .items
                .get(item.prefab)
                .map_or([0.0; 2], |p| [p.size[0] * p.scale, p.size[1] * p.scale]);
            world.entity_mut(entity).insert(DockingPort {
                def,
                component: k,
                scale: e.scale,
                size,
                partner: None,
                docked: false,
                state: 0.0,
                dir: 0,
                joint: None,
                created: None,
                door_body: None,
                cooldown: 0.0,
                force_lock: 0.0,
                door: None,
                links_initialised: false,
                waypoints_done: false,
                was_docked: def.was_docked,
                hidden: e.hidden_in_game || e.disabled,
            });
            list.push((e.id, entity, k));
        }
    }
    // Item-list order is creation order.
    let order = world.resource::<EntityOrder>().items.clone();
    let mut ports: Vec<Entity> = list.iter().map(|(_, e, _)| *e).collect();
    ports.sort_by_key(|e| order.iter().position(|x| x == e));
    world.resource_mut::<DockingPorts>().0 = ports.clone();
    for (_, entity, k) in &list {
        add_part(world, *entity, *k);
    }
    // §2.3 post-load hooks, in item order.
    for &p in &ports {
        init_links(world, p);
        hide_wire(world, p);
        let linked: Vec<Entity> = world
            .get_resource::<ItemLinks>()
            .map(|l| l.of(p).to_vec())
            .unwrap_or_default();
        for q in linked {
            if world.get::<DockingPort>(q).is_some() {
                dock(world, p, q);
            }
        }
    }
    // §2.4: linked subs placed at their port dock and lock at once.
    let pairs: Vec<(EntityId, EntityId)> = records
        .submarines
        .iter()
        .filter_map(|s| s.docked_at_load)
        .collect();
    for (parent, own) in pairs {
        let index = world.resource::<EntityIndex>();
        let (Some(parent), Some(own)) = (index.get(parent), index.get(own)) else {
            continue;
        };
        if world.get::<DockingPort>(own).is_some_and(|p| p.docked) {
            undock(world, own, false);
        }
        if let Some(mut p) = world.get_mut::<DockingPort>(own) {
            p.dir = 0;
        }
        dock(world, own, parent);
        lock(world, own, false, true);
    }
    sync_connected(world);
}

/// Adds the docking slot to the item's parts at its component index.
fn add_part(world: &mut World, e: Entity, component: usize) {
    let slot = super::items::Slot {
        component,
        part: Part::Docking,
        ignore_signals: false,
        generic: signals::generic::GenericInputs::for_component("dockingport"),
    };
    let power = world
        .get::<GameId>(e)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0));
    match world.get_mut::<ItemParts>(e) {
        Some(mut parts) => {
            if parts.slots.iter().any(|s| s.part == Part::Docking) {
                return;
            }
            let at = parts
                .slots
                .iter()
                .position(|s| s.component > component)
                .unwrap_or(parts.slots.len());
            parts.slots.insert(at, slot);
        }
        None => {
            world.entity_mut(e).insert(ItemParts {
                power,
                slots: vec![slot],
            });
        }
    }
}

/// The port's own wire is locked and hidden; with a free end it is
/// dropped (§2.3 step 2).
fn hide_wire(world: &mut World, p: Entity) {
    let Some(id) = world.get::<GameId>(p).map(|g| g.0) else {
        return;
    };
    if let Some(mut w) = world.get_mut::<super::wiring::WireState>(p) {
        w.hidden = true;
        w.locked = true;
    }
    let ends = world.resource::<PowerNet>().wire_ends(id);
    if let Some(ends) = ends
        && ends.iter().any(Option::is_none)
    {
        drop_wire(world, id);
    }
}

/// Clears both ends of the port's wire.
fn drop_wire(world: &mut World, id: EntityId) {
    let mut net = world.resource_mut::<PowerNet>();
    if !net.is_wire(id) {
        return;
    }
    for end in 0..2 {
        if let Err(e) = net.disconnect_wire(id, end) {
            tracing::debug!("docking wire: {e}");
        }
    }
}

/// §2.2: door search, then the discarding of linked hulls and gaps.
fn init_links(world: &mut World, p: Entity) {
    if world
        .get::<DockingPort>(p)
        .is_none_or(|x| x.links_initialised)
    {
        return;
    }
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    let (Some(sub), Some(rect)) = (
        world.get::<SubIndex>(p).map(|s| s.0),
        world.get::<LocalRect>(p).map(|r| r.0),
    ) else {
        return;
    };
    let links: Vec<Entity> = world
        .get_resource::<ItemLinks>()
        .map(|l| l.of(p).to_vec())
        .unwrap_or_default();
    let mut doors = Vec::new();
    let mut candidates = Vec::new();
    for &e in &world.resource::<EntityOrder>().items {
        let Some(d) = world.get::<DoorState>(e) else {
            continue;
        };
        if world.get::<SubIndex>(e).map(|s| s.0) != Some(sub) {
            continue;
        }
        let Some(r) = world.get::<LocalRect>(e).map(|r| r.0) else {
            continue;
        };
        doors.push(e);
        candidates.push(rules::DoorCandidate {
            position: r.center(),
            hatch: d.horizontal,
            linked: links.contains(&e),
        });
    }
    let door = rules::find_door(rect.center(), port.def.horizontal, port.size, &candidates)
        .map(|k| doors[k]);
    // Linked hulls go away; linked gaps go away but stay in the links.
    let mut removed_hulls = Vec::new();
    for &l in &links {
        if world.get::<HullState>(l).is_some() {
            removed_hulls.push(l);
        } else if world.get::<GapState>(l).is_some() {
            super::water::remove_gap(world, l);
        }
    }
    for h in removed_hulls {
        remove_hull(world, h);
        if let Some(mut links) = world.get_resource_mut::<ItemLinks>()
            && let Some(l) = links.0.get_mut(&p)
        {
            l.retain(|&x| x != h);
        }
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.door = door;
        x.links_initialised = true;
    }
}

// ---------------------------------------------------------------------------
// Positions and directions
// ---------------------------------------------------------------------------

fn sub_of(world: &World, e: Entity) -> Option<usize> {
    world.get::<SubIndex>(e).map(|s| s.0)
}

fn sub_world(world: &World, sub: usize) -> [f32; 2] {
    super::weapons::sub_origin(world, sub)
}

/// World centre of an item.
fn world_center(world: &World, e: Entity) -> [f32; 2] {
    let (Some(sub), Some(r)) = (sub_of(world, e), world.get::<LocalRect>(e)) else {
        return [0.0; 2];
    };
    let o = sub_world(world, sub);
    let c = r.0.center();
    [o[0] + c[0], o[1] + c[1]]
}

/// World rect of an item (integer, truncated like the original's
/// `WorldRect`).
fn world_rect(world: &World, e: Entity) -> Option<Rect> {
    let sub = sub_of(world, e)?;
    let r = world.get::<LocalRect>(e)?.0;
    let o = sub_world(world, sub);
    Some(Rect {
        x: (r.x as f32 + o[0]) as i32,
        y: (r.y as f32 + o[1]) as i32,
        w: r.w,
        h: r.h,
    })
}

/// §4.1 rule 4 for a port: sign(door − largest hull of its door gap).
fn door_sign(world: &World, p: Entity) -> Option<i32> {
    let port = world.get::<DockingPort>(p)?;
    let door = port.door?;
    let gap = world.get::<DoorState>(door)?.gap?;
    let links = world.get::<GapState>(gap)?.links.clone();
    let mut best: Option<(f32, Entity)> = None;
    for h in links {
        let Some(hs) = world.get::<HullState>(h) else {
            continue;
        };
        let v = hs.volume();
        if best.is_none_or(|(b, _)| v > b) {
            best = Some((v, h));
        }
    }
    let (_, hull) = best?;
    let hs = world.get::<HullState>(hull)?;
    let c = hs.rect.center();
    let o = sub_world(world, hs.sub);
    let hull_world = [o[0] + c[0], o[1] + c[1]];
    let d = world_center(world, door);
    Some(rules::sign(rules::axis(
        port.def.horizontal,
        [d[0] - hull_world[0], d[1] - hull_world[1]],
    )))
}

fn dir_input(world: &World, p: Entity) -> DirInput {
    let port = world.get::<DockingPort>(p);
    DirInput {
        force: port.map(|x| x.def.force).unwrap_or_default(),
        dir: port.map_or(0, |x| x.dir),
        door_sign: door_sign(world, p),
        position: world_center(world, p),
        sub_position: sub_of(world, p).map(|s| sub_world(world, s)),
    }
}

/// `dir(P, Q)` (§4.1).
fn direction(world: &World, p: Entity, q: Option<Entity>) -> i32 {
    let horizontal = world.get::<DockingPort>(p).is_none_or(|x| x.def.horizontal);
    let pi = dir_input(world, p);
    let qi = q.map(|q| dir_input(world, q));
    rules::direction(&pi, qi.as_ref(), horizontal)
}

/// `offsetFrom(P)` with P's stored direction (§4.2).
fn offset_from(world: &World, p: Entity) -> [f32; 2] {
    world.get::<DockingPort>(p).map_or([0.0; 2], |x| {
        rules::offset_from(x.def.horizontal, x.dir, x.def.docked_distance, x.scale)
    })
}

/// §3 for port `p`.
pub(crate) fn adjacent(world: &World, p: Entity) -> Option<Entity> {
    let ports = world.get_resource::<DockingPorts>()?.0.clone();
    let me = ports.iter().position(|&x| x == p)?;
    let candidates: Vec<rules::PortCandidate> = ports
        .iter()
        .map(|&e| rules::PortCandidate {
            position: world_center(world, e),
            sub: sub_of(world, e),
            horizontal: world.get::<DockingPort>(e).is_none_or(|x| x.def.horizontal),
            interactable: !world
                .get::<super::interaction::ItemInteract>(e)
                .is_some_and(|ii| ii.non_interactable),
        })
        .collect();
    let tolerance = world.get::<DockingPort>(p)?.def.tolerance;
    rules::adjacent(&candidates, me, tolerance).map(|i| ports[i])
}

// ---------------------------------------------------------------------------
// Dock, lock, undock (§5, §7, §9)
// ---------------------------------------------------------------------------

/// `dock(P, Q)` (§5).
pub(crate) fn dock(world: &mut World, p: Entity, q: Entity) {
    if crate::sim::net::must_wait(world) {
        return;
    }
    let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) else {
        return;
    };
    if world.resource::<DockedSubs>().docked_to(sp).contains(&sq) {
        return;
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.force_lock = 0.0;
        x.cooldown = rules::COOLDOWN;
    }
    if world
        .get::<DockingPort>(p)
        .is_some_and(|x| x.partner.is_some())
    {
        undock(world, p, true);
    }
    if sp == sq {
        message(world, "tried to dock a submarine to itself".to_owned());
        if let Some(mut x) = world.get_mut::<DockingPort>(p) {
            x.partner = None;
        }
        return;
    }
    init_links(world, q);
    if let Some(mut links) = world.get_resource_mut::<ItemLinks>() {
        let lp = links.0.entry(p).or_default();
        if !lp.contains(&q) {
            lp.push(q);
        }
        let lq = links.0.entry(q).or_default();
        if !lq.contains(&p) {
            lq.push(p);
        }
    }
    {
        let mut docked = world.resource_mut::<DockedSubs>();
        if !docked.docked_to(sq).contains(&sp) {
            docked.insert(sq, sp, q);
        }
        docked.insert(sp, sq, p);
    }
    sync_connected(world);
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.partner = Some(q);
        x.docked = true;
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(q) {
        x.partner = Some(p);
        x.docked = true;
    }
    shake_at_contact(world, sp, sq);
    let dir = direction(world, p, Some(q));
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.dir = dir;
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(q) {
        x.dir = -dir;
    }
    create_joint(world, p, false);
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.was_docked = true;
    }
}

/// The meeting of two submarines shakes the camera of those aboard either
/// by the difference of their speeds (m/s).
fn shake_at_contact(world: &mut World, a: usize, b: usize) {
    let speed = {
        let physics = &world.resource::<Physics>().0;
        let d = physics.submarine_velocity(a) - physics.submarine_velocity(b);
        d.length()
    };
    if speed > 0.0
        && let Some(mut shakes) = world.get_resource_mut::<super::sub_level::LevelCameraShakes>()
    {
        shakes.0.extend([(a, speed), (b, speed)]);
    }
}

/// Creates P's joint (§5.1), replacing any previous one.
fn create_joint(world: &mut World, p: Entity, weld: bool) {
    let Some(q) = world.get::<DockingPort>(p).and_then(|x| x.partner) else {
        return;
    };
    let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) else {
        return;
    };
    let off = offset_from(world, p);
    let pp = world_center(world, p);
    let qp = world_center(world, q);
    let a = [pp[0] + off[0] / 2.0, pp[1] + off[1] / 2.0];
    let b = [qp[0] - off[0] / 2.0, qp[1] - off[1] / 2.0];
    let old = world.get::<DockingPort>(p).and_then(|x| x.joint);
    let joint = {
        let mut physics = world.resource_mut::<Physics>();
        if let Some(j) = old {
            physics.0.destroy_joint(j.handle());
        }
        physics.0.create_docking_joint(sp, sq, a, b, weld)
    };
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.joint = joint.map(|j| {
            if weld {
                DockJoint::Weld(j)
            } else {
                DockJoint::Distance(j)
            }
        });
    }
}

/// Joint anchor difference B − A of P's joint, in px.
fn anchor_difference(world: &World, p: Entity) -> Option<[f32; 2]> {
    let j = world.get::<DockingPort>(p)?.joint?;
    let (a, b) = world.resource::<Physics>().0.joint_anchors(j.handle())?;
    Some([b[0] - a[0], b[1] - a[1]])
}

/// The submarine is a player's and docked to nothing but players'
/// submarines (`camera.md` §11: only such a one tilts the view when hit).
pub(crate) fn tilts_when_hit(world: &World, sub: usize) -> bool {
    use super::supplies::SubType;
    let types = world.get_resource::<SubTypes>();
    let is_player = |s: usize| {
        types
            .and_then(|t| t.0.get(s))
            .is_none_or(|t| SubType::parse(t) == SubType::Player)
    };
    let docked = world.get_resource::<DockedSubs>();
    is_player(sub) && docked.is_none_or(|d| d.docked_to(sub).into_iter().all(is_player))
}

fn is_outpost(world: &World, sub: usize) -> bool {
    world
        .get_resource::<SubTypes>()
        .and_then(|t| t.0.get(sub))
        .is_some_and(|t| t.eq_ignore_ascii_case("outpost"))
}

/// Submarine types by index (outpost checks, §7 step 2.3).
#[derive(Resource, Debug, Default, Clone)]
pub struct SubTypes(pub Vec<String>);

/// `lock(P, isNetworkMessage, applyEffects, moveSubs)` (§7); single
/// player and server only, so the network flag is not needed.
pub(crate) fn lock(world: &mut World, p: Entity, apply_effects: bool, move_subs: bool) {
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    let Some(q) = port.partner else {
        message(world, "lock without a partner".to_owned());
        return;
    };
    let Some(joint) = port.joint else {
        return;
    };
    let entered = matches!(joint, DockJoint::Distance(_));
    if entered {
        let dir = direction(world, p, Some(q));
        if let Some(mut x) = world.get_mut::<DockingPort>(p) {
            x.dir = dir;
        }
        if let Some(mut x) = world.get_mut::<DockingPort>(q) {
            x.dir = -dir;
        }
        if apply_effects && port.def.apply_effects {
            apply_component_effects(
                world,
                p,
                port.component,
                ActionType::OnUse,
                &ApplyArgs::new(1.0),
            );
        }
        if move_subs
            && let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q))
            && let Some(d) = anchor_difference(world, p)
        {
            let (mp, mq) = {
                let ph = &world.resource::<Physics>().0;
                (ph.submarine_mass(sp), ph.submarine_mass(sq))
            };
            let (op, oq) = (is_outpost(world, sp), is_outpost(world, sq));
            {
                let mut physics = world.resource_mut::<Physics>();
                if mp < mq || oq {
                    physics.0.move_submarine(sp, d);
                } else if mq < mp || op {
                    physics.0.move_submarine(sq, [-d[0], -d[1]]);
                }
            }
            super::water::follow_submarine_bodies(world);
        }
        connect_wire(world, p, q);
        create_joint(world, p, true);
    }
    // Step 4: hulls once per docking.
    let has_hulls =
        |w: &World, e: Entity| w.get::<DockingPort>(e).is_some_and(|x| x.created.is_some());
    if !has_hulls(world, p) && !has_hulls(world, q) {
        create_hulls(world, p, q);
    }
    link_doors(world, p, q, true);
    if entered {
        send(world, p, "on_dock", "1");
        send(world, q, "on_dock", "1");
    }
}

/// The path through the two doors (`ai-pathfinding.md` §2.8).
fn link_doors(world: &mut World, p: Entity, q: Entity, link: bool) {
    let door = |e: Entity| world.get::<DockingPort>(e).and_then(|x| x.door);
    let (a, b) = (door(p), door(q));
    super::ai::docking::link_doors(world, a, b, link);
}

/// §7.1: the port's own wire links the two power connections.
fn connect_wire(world: &mut World, p: Entity, q: Entity) {
    let (Some(pid), Some(qid)) = (
        world.get::<GameId>(p).map(|g| g.0),
        world.get::<GameId>(q).map(|g| g.0),
    ) else {
        return;
    };
    if !world.resource::<PowerNet>().is_wire(pid) {
        return;
    }
    if let Some(mut w) = world.get_mut::<super::wiring::WireState>(p) {
        w.hidden = true;
        w.locked = true;
    }
    let first_power = |net: &PowerNet, id: EntityId| {
        (0..64usize).find(|&i| {
            net.connection_id(id, i)
                .and_then(|c| net.connections().get(c.0 as usize))
                .is_some_and(|c| c.is_power)
        })
    };
    let mut net = world.resource_mut::<PowerNet>();
    let (Some(a), Some(b)) = (first_power(&net, pid), first_power(&net, qid)) else {
        return;
    };
    for end in 0..2 {
        let _ = net.disconnect_wire(pid, end);
    }
    if let Err(e) = net.connect_wire(pid, 0, pid, a) {
        tracing::warn!("docking wire: {e}");
    }
    if let Err(e) = net.connect_wire(pid, 1, qid, b) {
        tracing::warn!("docking wire: {e}");
    }
}

/// `undock(P, applyEffects)` (§9).
pub(crate) fn undock(world: &mut World, p: Entity, apply_effects: bool) {
    if crate::sim::net::must_wait(world) {
        return;
    }
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    let Some(q) = port.partner else {
        return;
    };
    if !port.docked {
        return;
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.force_lock = 0.0;
        x.cooldown = rules::COOLDOWN;
    }
    if apply_effects {
        apply_component_effects(
            world,
            p,
            port.component,
            ActionType::OnSecondaryUse,
            &ApplyArgs::new(1.0),
        );
    }
    if let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) {
        let mut docked = world.resource_mut::<DockedSubs>();
        docked.remove(sp, sq);
        docked.remove(sq, sp);
    }
    sync_connected(world);
    link_doors(world, p, q, false);
    if let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) {
        super::ai::docking::clear(world, sp, sq);
        // What bots left on the other side comes along.
        match super::events::actions::main_sub(world) {
            Some(m) if m == sp => super::relocation::bring_back(world, Some(sq)),
            Some(m) if m == sq => super::relocation::bring_back(world, Some(sp)),
            _ => 0,
        };
    }
    // Step 5: editor links cleared (partner port, docking hulls and gap).
    if let Some(mut links) = world.get_resource_mut::<ItemLinks>() {
        if let Some(l) = links.0.get_mut(&p) {
            l.clear();
        }
        if let Some(l) = links.0.get_mut(&q) {
            l.retain(|&x| x != p);
        }
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.docked = false;
        x.waypoints_done = false;
        x.was_docked = false;
    }
    send(world, p, "on_undock", "1");
    if let Some(mut x) = world.get_mut::<DockingPort>(q) {
        x.was_docked = false;
    }
    // Step 9: the partner undocks itself, always with effects.
    undock(world, q, true);
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.partner = None;
    }
    // Steps 11–13.
    if let Some(id) = world.get::<GameId>(p).map(|g| g.0) {
        drop_wire(world, id);
    }
    let (joint, created, door_body) = match world.get_mut::<DockingPort>(p) {
        Some(mut x) => (x.joint.take(), x.created.take(), x.door_body.take()),
        None => (None, None, None),
    };
    {
        let mut physics = world.resource_mut::<Physics>();
        if let Some(b) = door_body {
            physics.0.destroy_body(b);
        }
        if let Some(j) = joint {
            physics.0.destroy_joint(j.handle());
        }
    }
    if let Some(c) = created {
        remove_created(world, c);
    }
}

/// Removes everything a lock created (§9 step 13).
fn remove_created(world: &mut World, c: Created) {
    for h in &c.hulls {
        remove_hull(world, *h);
    }
    if let Some(g) = c.gap {
        world.resource_mut::<NoRecheckGaps>().0.remove(&g);
        super::water::remove_gap(world, g);
    }
    {
        let mut physics = world.resource_mut::<Physics>();
        for b in &c.edges {
            physics.0.destroy_body(*b);
        }
        if let Some((_, f)) = c.blocker {
            physics.0.remove_fixture(f);
        }
    }
    relink_after_hull_change(world);
}

/// Removes a hull: out of the hull list, every gap's links and the hull
/// rects, then despawned.
fn remove_hull(world: &mut World, h: Entity) {
    world
        .resource_mut::<EntityOrder>()
        .hulls
        .retain(|&x| x != h);
    let gaps = world.resource::<EntityOrder>().gaps.clone();
    for g in gaps {
        if let Some(mut gap) = world.get_mut::<GapState>(g)
            && gap.links.contains(&h)
        {
            gap.links.retain(|&x| x != h);
            if gap.flow_target == Some(h) {
                gap.flow_target = gap.links.first().copied();
            }
        }
    }
    if let Some(mut rects) = world.get_resource_mut::<super::effects::target::HullRects>() {
        rects.0.retain(|r| r.entity != h);
    }
    super::ai::docking::hull_removed(world, h);
    if world.get_entity(h).is_ok() {
        world.despawn(h);
    }
}

/// The global re-link of gaps after a hull change (`hull-water.md` §4.4),
/// skipping gaps with re-checks disabled.
fn relink_after_hull_change(world: &mut World) {
    let skip = world.resource::<NoRecheckGaps>().0.clone();
    let gaps = world.resource::<EntityOrder>().gaps.clone();
    for g in gaps {
        if !skip.contains(&g) {
            super::water::link_gap(world, g);
        }
    }
}

// ---------------------------------------------------------------------------
// Docking hulls (§8)
// ---------------------------------------------------------------------------

/// An id for a docking hull: taken and freed at once (§8.1 step 7,
/// `submarine-format.md` §4.4). `None` when the id space is full.
fn freed_id(world: &mut World) -> Option<EntityId> {
    let mut ids = world.resource_mut::<super::walls::Ids>();
    match ids.0.take_first_free(1) {
        Ok(id) => {
            ids.0.free(id);
            Some(id)
        }
        Err(e) => {
            tracing::warn!("docking hull: {e}");
            None
        }
    }
}

fn spawn_hull(world: &mut World, sub: usize, rect: Rect, wet: bool) -> Entity {
    let id = freed_id(world);
    let volume = rect.w as f32 * rect.h as f32;
    let record = Hull {
        water: 0.0,
        oxygen: volume,
        is_wet_room: wet,
        room_name: String::new(),
        ambient_light: [0; 4],
        ballast_flora: None,
        paint: String::new(),
    };
    let mut spawned = world.spawn((
        HullState::from_record(&record, &rect, sub),
        SubIndex(sub),
        LocalRect(rect),
    ));
    // The hull lookup reports characters' hulls by game id (the HUD's
    // pressure warning, sound muffling): a docking hull needs one.
    if let Some(id) = id {
        spawned.insert(GameId(id));
    }
    let e = spawned.id();
    world.resource_mut::<EntityOrder>().hulls.push(e);
    if let Some(mut rects) = world.get_resource_mut::<super::effects::target::HullRects>() {
        rects.0.push(super::machines::hulls::HullRect {
            entity: e,
            sub,
            rect,
        });
    }
    e
}

fn local(world: &World, sub: usize, r: Rect) -> Rect {
    let o = sub_world(world, sub);
    Rect {
        x: r.x - o[0] as i32,
        y: r.y - o[1] as i32,
        w: r.w,
        h: r.h,
    }
}

/// §8: hulls, gap, edges, door bodies and the outside blocker, created by
/// the locking port P.
fn create_hulls(world: &mut World, p: Entity, q: Entity) {
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) else {
        return;
    };
    // Door bodies first (§8 intro).
    let p_door = port.door;
    let q_door = world.get::<DockingPort>(q).and_then(|x| x.door);
    if let Some(d) = q_door {
        make_door_body(world, p, d);
    }
    if let Some(d) = p_door {
        make_door_body(world, q, d);
    }
    let (Some(rp), Some(rq)) = (world_rect(world, p), world_rect(world, q)) else {
        return;
    };
    let hulls: Vec<ScanHull> = world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&h| {
            let hs = world.get::<HullState>(h)?;
            let o = sub_world(world, hs.sub);
            Some(ScanHull {
                rect: Rect {
                    x: hs.rect.x + o[0] as i32,
                    y: hs.rect.y + o[1] as i32,
                    w: hs.rect.w,
                    h: hs.rect.h,
                },
                sub: hs.sub,
            })
        })
        .collect();
    let sd = (port.def.docked_distance / 2.0 * port.scale) as i32;
    let horizontal = port.def.horizontal;
    let geometry = match rules::hull_geometry(horizontal, [rp, rq], [sp, sq], sd, &hulls) {
        Ok(g) => g,
        Err(e) => {
            message(
                world,
                format!("creating hulls between docking ports failed ({e:?})"),
            );
            return;
        }
    };
    let mut created = Created::default();
    let local_rects = [
        local(world, geometry.subs[0], geometry.rects[0]),
        local(world, geometry.subs[1], geometry.rects[1]),
    ];
    for i in 0..2 {
        let h = spawn_hull(world, geometry.subs[i], local_rects[i], horizontal);
        if let Some(mut hull) = world.get_mut::<HullState>(h) {
            hull.avoid_staying = true;
        }
        if let Some(mut names) = world.get_resource_mut::<super::minimap::MiniMapLibrary>() {
            let name = if horizontal {
                "entityname.dockingport"
            } else {
                "entityname.dockinghatch"
            };
            names.room_names.insert(h, name.to_owned());
        }
        created.hulls.push(h);
    }
    // Edge bodies along the hulls (top/bottom, or left/right).
    {
        let mut physics = world.resource_mut::<Physics>();
        for i in 0..2 {
            let r = local_rects[i];
            let (l, t, rr, b) = (
                r.x as f32,
                r.y as f32,
                (r.x + r.w) as f32,
                r.bottom() as f32,
            );
            let pairs = if horizontal {
                [([l, t], [rr, t]), ([l, b], [rr, b])]
            } else {
                [([l, t], [l, b]), ([rr, t], [rr, b])]
            };
            for (a, bb) in pairs {
                if let Some(body) =
                    physics
                        .0
                        .create_static_edge(geometry.subs[i], a, bb, rules::EDGE_FRICTION)
                {
                    created.edges.push(body);
                }
            }
        }
    }
    // The outside blocker on S0's body (§8.5): only characters reach the
    // pair handlers, every other pair is vetoed, so its mask is characters.
    if let Some((center, size)) = geometry.blocker {
        let s0 = geometry.subs[0];
        let o = sub_world(world, s0);
        let filter = abyssal_physics::Filter {
            categories: category::WALL,
            mask: category::CHARACTER,
            group: 0,
        };
        let user = world.get::<GameId>(p).map_or(0, |g| u64::from(g.0.0));
        let fixture = world.resource_mut::<Physics>().0.add_submarine_box(
            s0,
            [center[0] - o[0], center[1] - o[1]],
            size,
            0.0,
            filter,
            user,
        );
        created.blocker = fixture.map(|f| (s0, f));
    }
    // The gap in S0, linked by construction, then given exactly the two
    // docking hulls (§8.3).
    let gap_rect = local(world, geometry.subs[0], geometry.gap);
    let creation = {
        let mut next = world.resource_mut::<super::walls::NextCreation>();
        let c = next.0;
        next.0 += 1;
        c
    };
    // Id taken and freed, glow phase drawn (`hull-water.md` §11).
    let (gap_id, glow_phase) = crate::sim::water::runtime_gap_identity(world);
    let mut gap_state = GapState::from_record(
        &Gap {
            horizontal,
            open: 1.0,
        },
        &gap_rect,
        geometry.subs[0],
        false,
        creation,
    );
    gap_state.glow_phase = glow_phase;
    let mut spawned = world.spawn((gap_state, SubIndex(geometry.subs[0]), LocalRect(gap_rect)));
    if let Some(id) = gap_id {
        spawned.insert(GameId(id));
    }
    let gap = spawned.id();
    world.resource_mut::<EntityOrder>().gaps.push(gap);
    // Hull creation re-runs the gap linking of every gap that re-checks.
    relink_after_hull_change(world);
    let order = rules::gap_link_order(horizontal, &geometry.rects);
    if let Some(mut g) = world.get_mut::<GapState>(gap) {
        g.links = vec![created.hulls[order[0]], created.hulls[order[1]]];
    }
    world.resource_mut::<NoRecheckGaps>().0.insert(gap);
    created.gap = Some(gap);
    // Door gaps: P's (i = 0) and Q's (i = 1).
    let docking_center = geometry.gap.center();
    for door in [p_door, q_door].into_iter().flatten() {
        let Some(g) = world.get::<DoorState>(door).and_then(|d| d.gap) else {
            continue;
        };
        world.resource_mut::<NoRecheckGaps>().0.insert(g);
        created.door_gaps.push(g);
        let Some(gs) = world.get::<GapState>(g).cloned() else {
            continue;
        };
        if gs.links.len() >= 2 {
            continue;
        }
        let o = sub_world(world, gs.sub);
        let c = gs.rect.center();
        let side = rules::door_gap_side(
            horizontal,
            [o[0] + c[0], o[1] + c[1]],
            docking_center,
            order,
        );
        let hull = created.hulls[side];
        let mut links = gs.links.clone();
        if !links.contains(&hull) {
            links.push(hull);
        }
        // Left-first / upper-first by world rect.
        let key = |w: &World, h: Entity| -> f32 {
            w.get::<HullState>(h).map_or(0.0, |hs| {
                let o = sub_world(w, hs.sub);
                if horizontal {
                    hs.rect.x as f32 + o[0]
                } else {
                    -(hs.rect.y as f32 + o[1])
                }
            })
        };
        links.sort_by(|a, b| key(world, *a).total_cmp(&key(world, *b)));
        if let Some(mut gm) = world.get_mut::<GapState>(g) {
            gm.links = links.clone();
        }
        for h in links {
            if let Some(mut hs) = world.get_mut::<HullState>(h)
                && !hs.gaps.contains(&g)
            {
                hs.gaps.push(g);
            }
        }
    }
    if let Some(mut links) = world.get_resource_mut::<ItemLinks>() {
        let l = links.0.entry(p).or_default();
        l.extend(created.hulls.iter().copied());
        l.push(gap);
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.created = Some(created);
    }
}

/// §8.4: `owner`'s copy of the partner's door body, in the owner's hidden
/// space.
fn make_door_body(world: &mut World, owner: Entity, door: Entity) {
    let (Some(sub), Some(door_id)) = (sub_of(world, owner), world.get::<GameId>(door).map(|g| g.0))
    else {
        return;
    };
    let Some(half) = world.resource::<Physics>().0.body_half_size(door_id) else {
        return;
    };
    let rect = world.get::<LocalRect>(owner).map(|r| r.0);
    let Some(rect) = rect else {
        return;
    };
    let pw = world_center(world, owner);
    let dw = world_center(world, door);
    let c = rect.center();
    let center = [c[0] + dw[0] - pw[0], c[1] + dw[1] - pw[1]];
    let body = world.resource_mut::<Physics>().0.create_static_box(
        sub,
        center,
        half,
        u64::from(door_id.0),
    );
    let old = world.get_mut::<DockingPort>(owner).and_then(|mut x| {
        let old = x.door_body.take();
        x.door_body = body;
        old
    });
    if let Some(b) = old {
        world.resource_mut::<Physics>().0.destroy_body(b);
    }
}

// ---------------------------------------------------------------------------
// Connected sets
// ---------------------------------------------------------------------------

/// Hands every submarine's connected set to the physics scene (buoyancy).
fn sync_connected(world: &mut World) {
    let docked = world.resource::<DockedSubs>().clone();
    let count = world.resource::<Physics>().0.submarine_count();
    let sets = (0..count).map(|s| docked.connected(s)).collect();
    world.resource_mut::<Physics>().0.set_connected_sets(sets);
}

// ---------------------------------------------------------------------------
// Update and signals (§6, §10)
// ---------------------------------------------------------------------------

fn send(world: &mut World, p: Entity, connection: &str, value: &str) {
    let Some(item) = world
        .get::<GameId>(p)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0))
    else {
        return;
    };
    signals::send_named(world, item, connection, Signal::new(value));
}

/// One port update in the item stage (§6).
pub(crate) fn update(world: &mut World, p: Entity) {
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    if !port.docked && port.was_docked {
        send(world, p, "on_undock", "1");
        if let Some(mut x) = world.get_mut::<DockingPort>(p) {
            x.was_docked = false;
        }
    }
    if let Some(mut x) = world.get_mut::<DockingPort>(p) {
        x.cooldown -= DT;
    }
    match port.partner {
        None => {
            if let Some(mut x) = world.get_mut::<DockingPort>(p) {
                x.state = rules::lerp(x.state, 0.0, rules::STATE_RATE * DT);
                if x.state < rules::STATE_UNDOCKED {
                    x.docked = false;
                }
            }
            send(world, p, "state_out", "0");
            let near = adjacent(world, p).is_some();
            send(world, p, "proximity_sensor", if near { "1" } else { "0" });
        }
        Some(q) => {
            if !port.docked {
                dock(world, p, q);
                if world
                    .get::<DockingPort>(p)
                    .is_none_or(|x| x.partner.is_none())
                {
                    return;
                }
            }
            let joint = world.get::<DockingPort>(p).and_then(|x| x.joint);
            if let Some(DockJoint::Distance(_)) = joint {
                let force_lock = match world.get_mut::<DockingPort>(p) {
                    Some(mut x) => {
                        x.state = rules::lerp(x.state, 0.5, rules::STATE_RATE * DT);
                        x.force_lock += DT;
                        x.force_lock
                    }
                    None => return,
                };
                let d = anchor_difference(world, p).unwrap_or([0.0; 2]);
                let dm = [d[0] * DISPLAY_TO_SIM, d[1] * DISPLAY_TO_SIM];
                if dm[0] * dm[0] + dm[1] * dm[1] > rules::LOCK_DISTANCE_SQUARED
                    && force_lock < rules::FORCE_LOCK_TIME
                {
                    nudge(world, p, q, dm);
                } else if !crate::sim::net::is_client(world) {
                    lock(world, p, true, true);
                }
            } else {
                sync_door_body(world, p, q);
                if let Some(mut x) = world.get_mut::<DockingPort>(p) {
                    x.state = rules::lerp(x.state, 1.0, rules::STATE_RATE * DT);
                }
            }
            let locked = world.get::<DockingPort>(p).is_some_and(DockingPort::welded)
                || world.get::<DockingPort>(q).is_some_and(DockingPort::welded);
            send(world, p, "state_out", if locked { "1" } else { "0" });
        }
    }
    // Step 6: waypoints the docked subs obstruct.
    let due = world.get_mut::<DockingPort>(p).is_some_and(|mut x| {
        let due = !x.waypoints_done && x.state >= rules::STATE_WAYPOINTS;
        x.waypoints_done |= due;
        due
    });
    if due && let Some(sub) = sub_of(world, p) {
        let others = world.resource::<DockedSubs>().connected(sub);
        super::ai::docking::obstruct(world, sub, &others);
    }
}

/// §6 step 5: the door body follows the partner's door body.
fn sync_door_body(world: &mut World, p: Entity, q: Entity) {
    let Some(body) = world.get::<DockingPort>(p).and_then(|x| x.door_body) else {
        return;
    };
    let Some(door) = world.get::<DockingPort>(q).and_then(|x| x.door) else {
        return;
    };
    let Some(id) = world.get::<GameId>(door).map(|g| g.0) else {
        return;
    };
    let mut physics = world.resource_mut::<Physics>();
    let on = physics.0.door_body_enabled(id).unwrap_or(false) && !physics.0.body_is_sensor(id);
    physics.0.set_body_enabled(body, on);
}

/// §6.1 nudge.
fn nudge(world: &mut World, p: Entity, q: Entity, d: [f32; 2]) {
    let (Some(sp), Some(sq)) = (sub_of(world, p), sub_of(world, q)) else {
        return;
    };
    let body = |i: usize| {
        let ph = &world.resource::<Physics>().0;
        let v = ph.submarine_velocity(i);
        rules::NudgeBody {
            velocity: [v.x, v.y],
            mass: ph.submarine_mass(i),
            dynamic: ph.submarine_dynamic(i),
        }
    };
    let (bp, bq) = (body(sp), body(sq));
    let (vp, vq) = rules::nudge(bp, bq, d);
    let mut physics = world.resource_mut::<Physics>();
    physics
        .0
        .set_submarine_velocity(sp, Vec2::new(vp[0], vp[1]));
    physics
        .0
        .set_submarine_velocity(sq, Vec2::new(vq[0], vq[1]));
}

/// A signal into a port's connection (§10). `sender` is the character
/// responsible.
pub(crate) fn signal(world: &mut World, p: Entity, connection: &str, value: &str) {
    let Some(port) = world.get::<DockingPort>(p).cloned() else {
        return;
    };
    // The server docks and undocks (`net-client-simulation.md`).
    if crate::sim::net::is_client(world) {
        return;
    }
    let want = match connection {
        "toggle" => {
            if value == "0" {
                return;
            }
            !port.docked
        }
        "set_state" | "set_active" => value != "0",
        _ => return,
    };
    if port.cooldown > 0.0 || want == port.docked {
        return;
    }
    set_docked(world, p, want);
}

/// The `Docked` setter as signals use it (§10 step 3).
fn set_docked(world: &mut World, p: Entity, want: bool) {
    if want {
        if world
            .get::<DockingPort>(p)
            .is_some_and(|x| x.partner.is_none())
            && let Some(q) = adjacent(world, p)
        {
            dock(world, p, q);
        }
    } else {
        undock(world, p, true);
    }
}

// ---------------------------------------------------------------------------
// Docking assist (`engine-steering.md` §11, client HUD)
// ---------------------------------------------------------------------------

/// What the nav terminal's docking box shows (`machine-interfaces.md` §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DockingAssist {
    /// Docking mode: a free source port of the controlled sub near a free
    /// target port of another sub.
    pub mode: bool,
    /// A port reachable from `toggle_docking` is docked (undock text).
    pub docked: bool,
    /// In docking mode, the target is within the source's tolerance.
    pub ready: bool,
    /// In docking mode, the target port's submarine.
    pub target_sub: Option<usize>,
    /// In docking mode, the source and the target port.
    pub ports: Option<(Entity, Entity)>,
}

/// The two ports of docking mode for the sonar's indicator
/// (`machine-interfaces.md` §7.7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockingApproach {
    /// World centre of the source port (px).
    pub source: [f32; 2],
    /// World centre of the target port (px).
    pub target: [f32; 2],
    /// The target port's distance tolerance (px).
    pub tolerance: [f32; 2],
    /// `DockingAssistThreshold` (px).
    pub threshold: f32,
}

/// A docking port on a sonar display (`machine-interfaces.md` §7.7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarPort {
    /// World centre (px).
    pub position: [f32; 2],
    /// Item size (px).
    pub size: [f32; 2],
    /// `IsHorizontal`: docks sideways, so its hatch stands upright.
    pub horizontal: bool,
}

/// What a submarine is to the sonar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SonarSubKind {
    Wreck,
    Outpost,
    Beacon,
    /// Shows no marker (ruins, subs that came with a wreck or beacon).
    Unmarked,
    Marked,
}

/// A submarine as the sonar's port and marker rules see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SonarSub {
    kind: SonarSubKind,
    team: abyssal_content::jobs::Team,
    respawn_shuttle: bool,
    above_level: bool,
}

/// Whether the sonar of submarine `own` shows a docking port of `sub`
/// (§7.7): `same` = the port is in the sonar's own submarine, `inner` = it
/// is docked to another part of the same outpost.
fn port_shown(own: &SonarSub, sub: &SonarSub, same: bool, inner: bool) -> bool {
    use SonarSubKind::{Beacon, Marked, Outpost, Wreck};
    let station = matches!(sub.kind, Outpost | Beacon);
    if sub.above_level || sub.kind == Wreck || !(sub.kind == Marked || same || station) {
        return false;
    }
    let neutral = station || own.respawn_shuttle || sub.respawn_shuttle;
    let friendly = sub.team == own.team || sub.team == abyssal_content::jobs::Team::FriendlyNpc;
    (neutral || friendly) && !inner
}

fn sonar_sub(world: &World, sub: usize) -> SonarSub {
    let types = world.get_resource::<SubTypes>();
    let access = world.get_resource::<super::info::SubAccess>();
    let info = access.and_then(|a| a.0.get(sub));
    let is = |s: usize, name: &str| {
        types
            .and_then(|t| t.0.get(s))
            .is_some_and(|t| t.eq_ignore_ascii_case(name))
    };
    let kind = if is(sub, "wreck") {
        SonarSubKind::Wreck
    } else if is(sub, "outpost") || is(sub, "outpostmodule") {
        SonarSubKind::Outpost
    } else if is(sub, "beaconstation") {
        SonarSubKind::Beacon
    } else if is(sub, "ruin")
        || info
            .and_then(|i| i.parent)
            .is_some_and(|p| is(p, "wreck") || is(p, "beaconstation"))
    {
        SonarSubKind::Unmarked
    } else {
        SonarSubKind::Marked
    };
    SonarSub {
        kind,
        team: info.map_or(abyssal_content::jobs::Team::None, |i| i.team),
        respawn_shuttle: info.is_some_and(|i| i.respawn_shuttle),
        above_level: world
            .get_resource::<super::level::LevelState>()
            .is_some_and(|l| l.info.above(sub_world(world, sub)[1])),
    }
}

/// The docking ports a sonar of submarine `own` shows, in port order.
fn sonar_ports(world: &World, own: usize) -> Vec<SonarPort> {
    let Some(ports) = world.get_resource::<DockingPorts>() else {
        return Vec::new();
    };
    let me = sonar_sub(world, own);
    ports
        .0
        .iter()
        .filter_map(|&p| {
            let port = world.get::<DockingPort>(p).filter(|p| !p.hidden)?;
            let s = sub_of(world, p)?;
            let sub = sonar_sub(world, s);
            let inner = port.docked
                && sub.kind == SonarSubKind::Outpost
                && port
                    .partner
                    .and_then(|q| sub_of(world, q))
                    .is_some_and(|o| sonar_sub(world, o).kind == SonarSubKind::Outpost);
            let r = world.get::<LocalRect>(p)?.0;
            port_shown(&me, &sub, s == own, inner).then(|| SonarPort {
                position: world_center(world, p),
                size: [r.w as f32, r.h as f32],
                horizontal: port.def.horizontal,
            })
        })
        .collect()
}

/// The submarines a sonar of submarine `own` marks (§7.8): shown on sonars,
/// not connected to it, inside the level and not of the opposing team.
fn sonar_marked_subs(world: &World, own: Option<usize>, connected: &[usize]) -> Vec<usize> {
    use abyssal_content::jobs::Team;
    // Neither the sonar's submarine nor who looks at it may be an enemy's.
    let viewer = world
        .get_resource::<super::crew::CrewState>()
        .and_then(|c| world.resource::<EntityIndex>().get(c.controlled?))
        .map(|e| super::info::team_of(world, e));
    let mine = own.map(|s| sonar_sub(world, s).team);
    let count = world.get_resource::<SubTypes>().map_or(0, |t| t.0.len());
    (0..count)
        .filter(|s| !connected.contains(s))
        .filter(|&s| {
            let sub = sonar_sub(world, s);
            let opposing = [viewer, mine].into_iter().flatten().any(|team| {
                matches!(
                    (team, sub.team),
                    (Team::Team1, Team::Team2) | (Team::Team2, Team::Team1)
                )
            });
            sub.kind == SonarSubKind::Marked && !sub.above_level && !opposing
        })
        .collect()
}

/// The docking ports a nav terminal's AI pilot undocks with
/// (`engine-steering.md` §11): linked ports, then the ports reachable from
/// `toggle_docking` whose sub is not an outpost.
pub(crate) fn docking_sources(world: &World, terminal: Entity) -> Vec<Entity> {
    let is_port = |e: &Entity| world.get::<DockingPort>(*e).is_some();
    let mut out: Vec<Entity> = world
        .get_resource::<ItemLinks>()
        .map(|l| l.of(terminal).iter().copied().filter(is_port).collect())
        .unwrap_or_default();
    let item = world
        .get::<GameId>(terminal)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0));
    if let Some(item) = item {
        let types = world.get_resource::<SubTypes>();
        let outpost = |e: Entity| {
            sub_of(world, e).is_none_or(|s| {
                types
                    .and_then(|t| t.0.get(s))
                    .is_some_and(|t| t.eq_ignore_ascii_case("outpost"))
            })
        };
        out.extend(
            reachable_ports(world, item, "toggle_docking")
                .into_iter()
                .filter(|&p| !outpost(p)),
        );
    }
    out
}

/// Input and output of an item that belong together when a signal's way is
/// searched (`engine-steering.md` §11).
const PAIRS: [(&str, &str); 8] = [
    ("power_in", "power_out"),
    ("signal_in1", "signal_out1"),
    ("signal_in2", "signal_out2"),
    ("signal_in3", "signal_out3"),
    ("signal_in4", "signal_out4"),
    ("signal_in", "signal_out"),
    ("signal_in1", "signal_out"),
    ("signal_in2", "signal_out"),
];

/// Ports reachable from a connection: along the wires, into and out of
/// circuit boxes, between wifi components in range, and through items from
/// an input to the output that belongs to it, never backwards.
fn reachable_ports(world: &World, item: usize, connection: &str) -> Vec<Entity> {
    use super::power::ConnId;
    use super::wiring::circuit_box::{BoxLink, BoxLinks, Feed};
    let net = world.resource::<PowerNet>();
    let boxes = world.get_resource::<BoxLinks>();
    let Some(start) = net.item_connection_named(item, connection) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen: HashSet<ConnId> = HashSet::default();
    let mut queue = vec![start];
    while let Some(c) = queue.pop() {
        if !seen.insert(c) {
            continue;
        }
        let links = boxes.and_then(|b| b.links.get(&c)).into_iter().flatten();
        let inside = links.map(|l| match *l {
            BoxLink::Send { outer, .. } => outer,
            BoxLink::Pin { input } => input,
        });
        let next: Vec<ConnId> = net
            .far_ends(c)
            .into_iter()
            .map(|(far, _)| far)
            .chain(inside)
            .collect();
        for n in next {
            let owner = net.connection_owner(n).and_then(|o| net.items().get(o));
            if let Some(port) = owner.map(|o| o.entity)
                && world.get::<DockingPort>(port).is_some()
                && !out.contains(&port)
            {
                out.push(port);
            }
            // An input of a circuit box: on from what it feeds inside.
            let feeds = boxes.and_then(|b| b.feeds.get(&n)).into_iter().flatten();
            let mut reached: Vec<ConnId> = feeds
                .map(|f| match *f {
                    Feed::Send { outer, .. } => outer,
                    Feed::Deliver { conn, .. } => conn,
                })
                .collect();
            reached.push(n);
            for &r in &reached {
                let Some(at) = net.connections().get(r.0 as usize) else {
                    continue;
                };
                // Out of a wifi component's input: the outputs of the others.
                for other in signals::wifi::partners(world, at.item) {
                    let ends = net.items().get(other).map(|i| i.connections.as_slice());
                    queue.extend(ends.into_iter().flatten().copied().filter(|x| {
                        net.connections()
                            .get(x.0 as usize)
                            .is_some_and(|x| x.is_output != at.is_output)
                    }));
                }
            }
            queue.extend(reached);
        }
        let Some(from) = net.connections().get(c.0 as usize) else {
            continue;
        };
        let paired = PAIRS
            .iter()
            .filter(|(input, _)| *input == from.name)
            .filter_map(|(_, output)| net.item_connection_named(from.item, output));
        queue.extend(paired);
    }
    out
}

/// The docking assist state of a nav terminal (`engine-steering.md` §11).
pub fn assist(world: &World, terminal: Entity, threshold: f32) -> DockingAssist {
    let Some(item) = world
        .get::<GameId>(terminal)
        .and_then(|g| world.resource::<PowerNet>().item_index(g.0))
    else {
        return DockingAssist::default();
    };
    let sources = reachable_ports(world, item, "toggle_docking");
    let mut out = DockingAssist {
        docked: sources
            .iter()
            .any(|&s| world.get::<DockingPort>(s).is_some_and(|x| x.docked)),
        ..DockingAssist::default()
    };
    let Some(own_sub) = sub_of(world, terminal) else {
        return out;
    };
    let Some(ports) = world.get_resource::<DockingPorts>() else {
        return out;
    };
    let docked = world.resource::<DockedSubs>();
    let mut best: Option<(f32, Entity, Entity)> = None;
    for &s in &sources {
        let Some(sp) = world.get::<DockingPort>(s) else {
            continue;
        };
        if sp.docked || sub_of(world, s) != Some(own_sub) {
            continue;
        }
        let sd = direction(world, s, None);
        let spos = world_center(world, s);
        for &t in &ports.0 {
            let Some(tp) = world.get::<DockingPort>(t) else {
                continue;
            };
            let Some(ts) = sub_of(world, t) else {
                continue;
            };
            if tp.docked
                || ts == own_sub
                || tp.def.horizontal != sp.def.horizontal
                || docked.docked_to(own_sub).contains(&ts)
            {
                continue;
            }
            if direction(world, t, None) != -sd {
                continue;
            }
            let tpos = world_center(world, t);
            let dist = (tpos[0] - spos[0]).hypot(tpos[1] - spos[1]);
            if dist <= threshold && best.is_none_or(|(b, _, _)| dist < b) {
                best = Some((dist, s, t));
            }
        }
    }
    if let Some((_, s, t)) = best {
        out.mode = true;
        out.target_sub = sub_of(world, t);
        out.ports = Some((s, t));
        let sp = world_center(world, s);
        let tp = world_center(world, t);
        let tol = world
            .get::<DockingPort>(s)
            .map_or([0.0; 2], |x| x.def.tolerance);
        out.ready = (tp[0] - sp[0]).abs() <= tol[0] && (tp[1] - sp[1]).abs() <= tol[1];
    }
    out
}

// ---------------------------------------------------------------------------
// Read-only views and the simulation API
// ---------------------------------------------------------------------------

/// A docking port as tests and the client see it.
#[derive(Debug, Clone, PartialEq)]
pub struct DockingPortView {
    /// Item id.
    pub id: EntityId,
    /// Submarine index.
    pub sub: Option<usize>,
    /// `docked`.
    pub docked: bool,
    /// Either port of the pair holds the weld joint.
    pub locked: bool,
    /// This port holds the joint.
    pub owner: bool,
    /// The partner's item id.
    pub partner: Option<EntityId>,
    /// Docking state `s`.
    pub state: f32,
    /// Direction.
    pub dir: i32,
    /// `IsHorizontal`.
    pub horizontal: bool,
    /// The docking hull rects (sub-local) and their subs, when this port
    /// created them.
    pub hulls: Vec<(usize, Rect)>,
    /// The docking gap's rect (sub-local of `hulls[0]`'s sub).
    pub gap: Option<Rect>,
    /// The docking gap's two hull links are the two docking hulls.
    pub gap_linked: bool,
    /// The port's door.
    pub door: Option<EntityId>,
}

fn view(world: &World, e: Entity) -> Option<DockingPortView> {
    let p = world.get::<DockingPort>(e)?;
    let gid = |x: Entity| world.get::<GameId>(x).map(|g| g.0);
    let created = p.created.as_ref();
    let hulls = created
        .map(|c| {
            c.hulls
                .iter()
                .filter_map(|&h| world.get::<HullState>(h).map(|s| (s.sub, s.rect)))
                .collect()
        })
        .unwrap_or_default();
    let gap_state = created
        .and_then(|c| c.gap)
        .and_then(|g| world.get::<GapState>(g));
    let locked = p.welded()
        || p.partner
            .and_then(|q| world.get::<DockingPort>(q))
            .is_some_and(DockingPort::welded);
    Some(DockingPortView {
        id: gid(e)?,
        sub: sub_of(world, e),
        docked: p.docked,
        locked,
        owner: p.joint.is_some(),
        partner: p.partner.and_then(gid),
        state: p.state,
        dir: p.dir,
        horizontal: p.def.horizontal,
        hulls,
        gap: gap_state.map(|g| g.rect),
        gap_linked: gap_state.is_some_and(|g| {
            created
                .is_some_and(|c| g.links.len() == 2 && g.links.iter().all(|h| c.hulls.contains(h)))
        }),
        door: p.door.and_then(gid),
    })
}

/// A docking hull as the client draws it (light-map fill, water, LOS):
/// sub-local rect (x left, y top, Y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockingHullView {
    /// Its (freed) game id, as hull snapshots report it.
    pub id: Option<EntityId>,
    /// Submarine.
    pub sub: usize,
    /// Rect (sub-local).
    pub rect: Rect,
}

/// A client convex hull of a lock (§8.1 step 9, §8.2 step 10): a zero-width
/// segment from the locking port to its partner along one edge, sub-local
/// in the locking port's submarine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockingOccluderView {
    /// Submarine of the locking port.
    pub sub: usize,
    /// Start (sub-local).
    pub a: [f32; 2],
    /// End (sub-local).
    pub b: [f32; 2],
}

impl super::Simulation {
    /// The docking hulls and the client convex hulls of every lock
    /// (`docking-port.md` §8, §14).
    pub fn docking_drawing(&self) -> (Vec<DockingHullView>, Vec<DockingOccluderView>) {
        let world = self.world();
        let mut hulls = Vec::new();
        let mut occluders = Vec::new();
        let Some(ports) = world.get_resource::<DockingPorts>() else {
            return (hulls, occluders);
        };
        for &p in &ports.0 {
            let Some(port) = world.get::<DockingPort>(p) else {
                continue;
            };
            let Some(created) = &port.created else {
                continue;
            };
            for &h in &created.hulls {
                if let (Some(sub), Some(state)) = (sub_of(world, h), world.get::<HullState>(h)) {
                    hulls.push(DockingHullView {
                        id: world.get::<GameId>(h).map(|g| g.0),
                        sub,
                        rect: state.rect,
                    });
                }
            }
            let (Some(q), Some(sp), Some(r)) =
                (port.partner, sub_of(world, p), world.get::<LocalRect>(p))
            else {
                continue;
            };
            let r = r.0;
            let (pw, qw) = (world_center(world, p), world_center(world, q));
            let c = r.center();
            for i in 0..2 {
                let (a, d) = if port.def.horizontal {
                    ([c[0], (r.y - r.h * i) as f32], [qw[0] - pw[0], 0.0])
                } else {
                    ([(r.x + r.w * i) as f32, c[1]], [0.0, qw[1] - pw[1]])
                };
                occluders.push(DockingOccluderView {
                    sub: sp,
                    a,
                    b: [a[0] + d[0], a[1] + d[1]],
                });
            }
        }
        (hulls, occluders)
    }

    /// Every docking port in creation order.
    pub fn docking_ports(&self) -> Vec<DockingPortView> {
        let world = self.world();
        world
            .get_resource::<DockingPorts>()
            .map(|p| p.0.iter().filter_map(|&e| view(world, e)).collect())
            .unwrap_or_default()
    }

    /// One docking port.
    pub fn docking_port(&self, id: EntityId) -> Option<DockingPortView> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        view(self.world(), e)
    }

    /// The submarines `sub` is docked to (`DockedTo`, §11).
    pub fn docked_to(&self, sub: usize) -> Vec<usize> {
        self.world()
            .get_resource::<DockedSubs>()
            .map(|d| d.docked_to(sub))
            .unwrap_or_default()
    }

    /// Docks port `a` to port `b` (soft phase, §5), as a script or debug
    /// command would. Returns false for unknown ports.
    pub fn dock_ports(&mut self, a: EntityId, b: EntityId) -> bool {
        let index = self.world().resource::<EntityIndex>();
        let (Some(a), Some(b)) = (index.get(a), index.get(b)) else {
            return false;
        };
        if self.world().get::<DockingPort>(a).is_none()
            || self.world().get::<DockingPort>(b).is_none()
        {
            return false;
        }
        dock(self.world_mut(), a, b);
        true
    }

    /// Undocks a port (§9) with its effects.
    pub fn undock_port(&mut self, id: EntityId) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(id) else {
            return false;
        };
        if self.world().get::<DockingPort>(e).is_none() {
            return false;
        }
        undock(self.world_mut(), e, true);
        true
    }

    /// The docking assist of a nav terminal (`engine-steering.md` §11).
    pub fn docking_assist(&self, terminal: EntityId) -> DockingAssist {
        let Some(e) = self.world().resource::<EntityIndex>().get(terminal) else {
            return DockingAssist::default();
        };
        let threshold = self
            .world()
            .get::<super::SteeringState>(e)
            .map_or(1000.0, |s| s.docking_assist_threshold);
        assist(self.world(), e, threshold)
    }

    /// The submarine whose free port is nearest to a free one the terminal
    /// controls, within `range` px (`hints.md` §3).
    pub fn port_ahead(&self, terminal: EntityId, range: f32) -> Option<usize> {
        let e = self.world().resource::<EntityIndex>().get(terminal)?;
        self.world().get::<super::SteeringState>(e)?;
        assist(self.world(), e, range).target_sub
    }

    /// The submarine an item belongs to.
    pub fn submarine_of_item(&self, item: EntityId) -> Option<usize> {
        let e = self.world().resource::<EntityIndex>().get(item)?;
        sub_of(self.world(), e)
    }

    /// The submarines docked at the ports a nav terminal controls
    /// (`machine-interfaces.md` §6.5).
    pub fn docked_at_terminal(&self, terminal: EntityId) -> Vec<usize> {
        let world = self.world();
        let Some(item) = world.resource::<PowerNet>().item_index(terminal) else {
            return Vec::new();
        };
        reachable_ports(world, item, "toggle_docking")
            .into_iter()
            .filter_map(|p| world.get::<DockingPort>(p))
            .filter(|p| p.docked)
            .filter_map(|p| sub_of(world, p.partner?))
            .collect()
    }

    /// The two ports of a nav terminal in docking mode
    /// (`machine-interfaces.md` §7.7).
    pub fn docking_approach(&self, terminal: EntityId) -> Option<DockingApproach> {
        let (s, t) = self.docking_assist(terminal).ports?;
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(terminal)?;
        Some(DockingApproach {
            source: world_center(world, s),
            target: world_center(world, t),
            tolerance: world.get::<DockingPort>(t)?.def.tolerance,
            threshold: world
                .get::<super::SteeringState>(e)
                .map_or(1000.0, |s| s.docking_assist_threshold),
        })
    }

    /// The docking ports a sonar in submarine `sub` shows
    /// (`machine-interfaces.md` §7.7).
    pub fn sonar_ports(&self, sub: usize) -> Vec<SonarPort> {
        sonar_ports(self.world(), sub)
    }

    /// The other submarines a sonar in submarine `sub` marks
    /// (`machine-interfaces.md` §7.8).
    pub fn sonar_marked_subs(&self, own: Option<usize>, group: &[usize]) -> Vec<usize> {
        sonar_marked_subs(self.world(), own, group)
    }

    /// The nav terminal's docking button (`engine-steering.md` §14): `1` on
    /// `toggle_docking` with the pressing character as sender. Returns
    /// false when the item has no such output.
    pub fn press_docking_button(&mut self, terminal: EntityId, user: Option<EntityId>) -> bool {
        let Some(item) = self.world().resource::<PowerNet>().item_index(terminal) else {
            return false;
        };
        if self
            .world()
            .resource::<PowerNet>()
            .item_connection_named(item, "toggle_docking")
            .is_none()
        {
            return false;
        }
        let pressed = |sim: &Self| {
            let e = sim.world().resource::<EntityIndex>().get(terminal)?;
            Some(NetAction::DockingButton {
                item: terminal,
                component: sim.world().get::<super::SteeringState>(e)?.component,
                user,
            })
        };
        let asks = actions::asks(self.world());
        if (asks || actions::tells(self.world()))
            && let Some(action) = pressed(self)
        {
            actions::note(self.world_mut(), action);
        }
        if asks {
            return true;
        }
        let sender = user.and_then(|u| self.world().resource::<EntityIndex>().get(u));
        signals::send_named(
            self.world_mut(),
            item,
            "toggle_docking",
            Signal::from_sender("1", sender),
        );
        true
    }

    /// Docking notices since the start (hull creation failures).
    pub fn docking_messages(&self) -> Vec<String> {
        self.world()
            .get_resource::<DockingMessages>()
            .map(|m| m.0.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod sonar_tests {
    use super::*;
    use abyssal_content::jobs::Team;

    /// `machine-interfaces.md` §7.7: which ports a Team 1 sub's sonar shows.
    #[test]
    fn shown_docking_ports() {
        use SonarSubKind::{Beacon, Marked, Outpost, Unmarked, Wreck};
        let sub = |kind, team| SonarSub {
            kind,
            team,
            respawn_shuttle: false,
            above_level: false,
        };
        let own = sub(Marked, Team::Team1);
        let shown = |s: SonarSub| port_shown(&own, &s, false, false);
        assert!(port_shown(&own, &own, true, false), "the own sub");
        assert!(shown(sub(Marked, Team::Team1)));
        assert!(shown(sub(Marked, Team::FriendlyNpc)));
        assert!(!shown(sub(Marked, Team::Team2)), "opposing team");
        // Stations of any team, but never wrecks or ruins.
        assert!(shown(sub(Outpost, Team::None)));
        assert!(shown(sub(Beacon, Team::None)));
        assert!(!shown(sub(Wreck, Team::Team1)));
        assert!(!shown(sub(Unmarked, Team::Team1)));
        // An own sub without a marker still shows its ports.
        let odd = sub(Unmarked, Team::Team1);
        assert!(port_shown(&odd, &odd, true, false));
        let shuttle = SonarSub {
            respawn_shuttle: true,
            ..sub(Marked, Team::Team2)
        };
        assert!(shown(shuttle));
        let above = SonarSub {
            above_level: true,
            ..sub(Outpost, Team::None)
        };
        assert!(!shown(above));
        // A port between two parts of an outpost.
        assert!(!port_shown(&own, &sub(Outpost, Team::None), false, true));
    }
}
