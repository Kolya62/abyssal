// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vents that vermin nests in (`InfestableVentComponent`, Home & Harbor):
//! the nest grows, holds back the air, sends out vermin, and burns away
//! under a cutter.
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §7.

use abyssal_core::random;
use abyssal_physics::{BodyDef, BodyHandle, BodyType, Filter, FixtureDef, PolygonShape};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, World};

use super::{MiscEvent, MiscKind, MiscParts, STEP, bool_attr, event, f32_attr, gid};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, category};
use crate::sim::ai::items;
use crate::sim::characters::Character;
use crate::sim::hud::{ProgressKey, ProgressRequest, request_progress};
use crate::sim::interaction::ItemInteract;
use crate::sim::items::RuntimePrefabs;
use crate::sim::water::HullState;
use crate::sim::{EntityIndex, EntityOrder, ItemRef, LocalRect, Physics, Simulation, Unsynced};

/// From here on vermin comes out (part of its full size).
const HATCHES: f32 = 0.95;
/// Creatures with this tag are the vermin.
const VERMIN: &str = "outpostpest";
/// Vents with this tag stay clean.
const NEVER: &str = "disallowinfesting";
/// How long bots keep away from its room after the last tick of it (s).
const KEEP_OUT: f32 = 1.0;

/// A nest, or the place for one.
#[derive(Debug, Clone, PartialEq)]
pub struct Nest {
    /// Something lives there.
    pub infested: bool,
    /// How far it has grown (0-1).
    pub progress: f32,
    /// How much fire takes from it.
    pub burns: f32,
    /// How long it takes to grow (s).
    pub grows: f32,
    /// Time between two creatures (s).
    pub hatches: f32,
    /// How many of its own may live at once, and of all nests.
    pub most: [usize; 2],
    timer: f32,
    /// What cutters hit.
    body: Option<BodyHandle>,
}

/// A creature that came out of the nest of this item.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct FromNest(pub Entity);

impl Nest {
    /// Instance attributes over the prefab's.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let f = |name: &str, d: f32| f32_attr(prefab, saved, name, d);
        Self {
            infested: bool_attr(prefab, saved, "isinfested", false),
            progress: f("infestationprogress", 0.0),
            burns: f("infestationdamagemultiplier", 0.01),
            grows: f("infestationdelay", 60.0),
            hatches: f("pestspawndelay", 30.0),
            most: [f("maxpests", 10.0), f("maxpestsglobal", 30.0)].map(|v| v.max(0.0) as usize),
            timer: 0.0,
            body: None,
        }
    }
}

fn find(world: &World, e: Entity) -> Option<(&Nest, usize)> {
    world
        .get::<MiscParts>(e)?
        .0
        .iter()
        .find_map(|s| match &s.kind {
            MiscKind::Nest(n) => Some((&**n, s.component)),
            _ => None,
        })
}

fn with<R>(world: &mut World, e: Entity, f: impl FnOnce(&mut Nest) -> R) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    parts
        .0
        .iter_mut()
        .find_map(|s| match &mut s.kind {
            MiscKind::Nest(n) => Some(n),
            _ => None,
        })
        .map(|n| f(n))
}

/// Reads a property for conditionals.
pub(crate) fn read(world: &World, e: Entity, name: &str) -> Option<Result<bool, f32>> {
    let (n, _) = find(world, e)?;
    match name {
        "isactive" | "isinfested" => Some(Ok(n.infested)),
        "infestationprogress" => Some(Err(n.progress)),
        _ => None,
    }
}

/// An effect (fire) changes how far the nest has grown.
pub(crate) fn set_progress(world: &mut World, e: Entity, to: f32) {
    with(world, e, |n| n.progress = to);
}

/// One tick of a nest.
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some((n, k)) = find(world, e).filter(|(n, _)| n.infested) else {
        return;
    };
    let (progress, grows, body, most) = (n.progress, n.grows, n.body, n.most);
    let hull = crate::sim::effects::target::item_hull(world, e);
    if let Some(mut h) = hull.and_then(|h| world.get_mut::<HullState>(h)) {
        h.keep_out = KEEP_OUT;
    }
    if progress < 0.0 {
        clear(world, e, k);
        return;
    }
    let progress = (progress + STEP / grows.max(0.001)).min(1.0);
    with(world, e, |n| n.progress = progress);
    if body.is_none() {
        let made = make_body(world, e);
        with(world, e, |n| n.body = made);
    }
    if progress <= HATCHES {
        return;
    }
    let kinds = vermin(world);
    let characters = &world.resource::<EntityOrder>().characters;
    let alive = characters.iter().copied().filter(|&c| {
        let c = world.get::<Character>(c);
        c.is_some_and(|c| c.alive && !c.removed)
    });
    let (mut own, mut all) = (0, 0);
    for c in alive {
        own += usize::from(world.get::<FromNest>(c).is_some_and(|n| n.0 == e));
        let kind = world.get::<Character>(c).map_or("", |c| &c.species);
        all += usize::from(kinds.iter().any(|k| k.eq_ignore_ascii_case(kind)));
    }
    if own >= most[0] || all >= most[1] {
        return;
    }
    let due = with(world, e, |n| {
        n.timer -= STEP;
        let due = n.timer <= 0.0;
        if due {
            n.timer = n.hatches;
        }
        due
    });
    if due != Some(true) {
        return;
    }
    let pick = random::random_index(&mut world.resource_mut::<Unsynced>().0, kinds.len());
    if let (Some(i), Some(at)) = (pick, items::world_pos(world, e)) {
        crate::sim::spawner::queue_vermin(world, &kinds[i], at, e);
    }
}

/// The species that nests send out.
fn vermin(world: &World) -> Vec<String> {
    crate::sim::spawner::species_tagged(world, VERMIN)
}

/// The box over a vent that cutters hit; nothing else runs into it.
fn make_body(world: &mut World, e: Entity) -> Option<BodyHandle> {
    let (rect, id) = (world.get::<LocalRect>(e)?.0, gid(world, e)?);
    let sub = world.get::<crate::sim::SubIndex>(e).map(|s| s.0);
    let at = items::world_pos(world, e)?;
    let position = crate::sim::weapons::to_space(world, sub, at);
    let half = [rect.w, rect.h].map(|v| (v as f32 / 2.0 * DISPLAY_TO_SIM).max(0.01));
    let shape = PolygonShape::new_box(half[0], half[1]).ok()?;
    let mut physics = world.get_resource_mut::<Physics>()?;
    let solver = physics.0.solver_mut();
    let body = solver.create_body(&BodyDef {
        body_type: BodyType::Kinematic,
        position,
        user_data: u64::from(id.0),
        ..BodyDef::default()
    });
    let body = body.ok()?;
    let filter = Filter {
        categories: category::WALL,
        mask: category::NONE,
        group: 0,
    };
    let fixture = FixtureDef::new(shape).density(1.0).filter(filter);
    if let Err(e) = solver.create_fixture(body, fixture) {
        tracing::warn!("nest in a vent: {e}");
    }
    Some(body)
}

/// What cutters hit is gone.
pub(crate) fn remove_body(world: &mut World, e: Entity) {
    let body = with(world, e, |n| n.body.take()).flatten();
    if let (Some(b), Some(mut p)) = (body, world.get_resource_mut::<Physics>()) {
        let _ = p.0.solver_mut().destroy_body_deferred(b);
    }
}

fn clear(world: &mut World, e: Entity, k: usize) {
    with(world, e, |n| {
        (n.infested, n.progress, n.timer) = (false, 0.0, 0.0);
    });
    remove_body(world, e);
    tell(world, e, k, true);
}

/// A nest as a server tells it.
pub(crate) fn told(world: &mut World, e: Entity, infested: bool, progress: f32) {
    let Some((n, k)) = find(world, e) else {
        return;
    };
    match (n.infested, infested) {
        (true, false) => clear(world, e, k),
        (false, true) => {
            with(world, e, |n| n.infested = true);
        }
        _ => {}
    }
    set_progress(world, e, progress);
}

/// The client hears that a nest was hurt or is gone.
fn tell(world: &mut World, e: Entity, component: usize, gone: bool) {
    let at = items::world_pos(world, e);
    if let (Some(item), Some(position)) = (gid(world, e), at) {
        let prefab = world.get::<ItemRef>(e).map_or(0, |r| r.prefab);
        event(
            world,
            MiscEvent::NestHurt {
                item,
                prefab,
                component,
                position,
                gone,
            },
        );
    }
}

/// A cutter burns the nest of an item: `heat` is its fire in this tick.
pub(crate) fn burn(world: &mut World, e: Entity, heat: f32, user: Option<Entity>) {
    let Some((n, k)) = find(world, e).filter(|(n, _)| n.infested) else {
        return;
    };
    let left = n.progress - heat * n.burns;
    with(world, e, |n| n.progress = left);
    tell(world, e, k, false);
    let ids = user.and_then(|u| gid(world, u)).zip(gid(world, e));
    if let (Some((user, item)), Some(at)) = (ids, items::world_pos(world, e)) {
        let mut bar = ProgressRequest::new(user, ProgressKey::Entity(item), at, left);
        bar.text = Some("infestedvent".to_owned());
        request_progress(world, bar);
    }
}

/// Nobody nests in wet rooms, in things out of reach, or where the map
/// forbids it.
fn suits(world: &World, e: Entity) -> bool {
    let hull = crate::sim::effects::target::item_hull(world, e);
    let wet = hull.and_then(|h| world.get::<HullState>(h));
    let wet = wet.is_some_and(|h| h.is_wet_room);
    let out_of_reach = world
        .get::<ItemInteract>(e)
        .is_some_and(|i| i.non_interactable);
    !wet && !items::has_tag(world, e, NEVER) && !out_of_reach
}

/// What is drawn of a nest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NestView {
    /// The vent.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// The component.
    pub component: usize,
    /// Where it is (world px).
    pub position: [f32; 2],
    /// How far it has grown (0-1).
    pub progress: f32,
}

/// A vent that vermin could nest in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VentPlace {
    /// The vent.
    pub item: EntityId,
    /// Its submarine.
    pub sub: usize,
    /// Its room.
    pub hull: EntityId,
    /// Something nests there.
    pub infested: bool,
    /// The room is a wet one.
    pub wet: bool,
    /// Something can nest there.
    pub suits: bool,
    /// People use the room: it has furniture or a workstation.
    pub lived_in: bool,
}

impl Simulation {
    /// The nests there are.
    pub fn nests(&self) -> Vec<NestView> {
        let world = self.world();
        let items = &world.resource::<EntityOrder>().items;
        crate::sim::having::having::<MiscParts>(world, items)
            .filter_map(|e| {
                let (n, component) = find(world, e).filter(|(n, _)| n.infested)?;
                Some(NestView {
                    item: gid(world, e)?,
                    prefab: world.get::<ItemRef>(e)?.prefab,
                    component,
                    position: items::world_pos(world, e)?,
                    progress: n.progress.max(0.0),
                })
            })
            .collect()
    }

    /// The vents that vermin could nest in, in item order.
    pub fn vent_places(&self) -> Vec<VentPlace> {
        let world = self.world();
        let items = &world.resource::<EntityOrder>().items;
        let prefabs = world.get_resource::<RuntimePrefabs>();
        let used = |e: Entity| {
            let prefab = world
                .get::<ItemRef>(e)
                .and_then(|r| prefabs?.0.get(r.prefab));
            let works = prefab.is_some_and(|p| {
                let mut all = p.components.iter();
                all.any(|c| c.name.eq_ignore_ascii_case("workstationcomponent"))
            });
            works || items::has_tag(world, e, "furniture")
        };
        let used = items.iter().copied().filter(|&e| used(e));
        let rooms = used.filter_map(|e| crate::sim::effects::target::item_hull(world, e));
        let rooms: abyssal_core::collections::HashSet<Entity> = rooms.collect();
        crate::sim::having::having::<MiscParts>(world, items)
            .filter_map(|e| {
                let (n, _) = find(world, e)?;
                let hull = crate::sim::effects::target::item_hull(world, e)?;
                Some(VentPlace {
                    item: gid(world, e)?,
                    sub: world.get::<crate::sim::SubIndex>(e)?.0,
                    hull: gid(world, hull)?,
                    infested: n.infested,
                    wet: world.get::<HullState>(hull)?.is_wet_room,
                    suits: suits(world, e),
                    lived_in: rooms.contains(&hull),
                })
            })
            .collect()
    }

    /// Vermin nests in a vent, or a nest is gone.
    pub fn infest(&mut self, item: EntityId, on: bool) -> bool {
        let Some(e) = self.world().resource::<EntityIndex>().get(item) else {
            return false;
        };
        let world = self.world_mut();
        let Some((n, k)) = find(world, e) else {
            return false;
        };
        match (n.infested, on) {
            (true, false) => clear(world, e, k),
            (false, true) if suits(world, e) => {
                with(world, e, |n| n.infested = true);
            }
            _ => return false,
        }
        true
    }
}
