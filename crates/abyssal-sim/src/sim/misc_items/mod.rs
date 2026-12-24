// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Placed item components without a machine of their own: the electrical
//! discharger, trigger components (and the pipe weak points built from
//! them), inherit-condition-from-linked-wall, propulsion and the item
//! label's simulation side.
//!
//! Rules: `docs/specs/misc-item-components.md` (§1.3 child components,
//! §2 discharger, §3 trigger, §4 weak points, §5 propulsion, §6 label,
//! §10 order within the tick, §13 things that keep appearing).
//!
//! Every item with one of these components gets a [`MiscParts`] list; the
//! item loop (`sim/items.rs`) runs each part at its component's place and
//! delivers signals to it. What the client shows (arcs, particles, the
//! label text) and the would-be network events go out as [`MiscEvent`]s.

pub mod area_spawner;
pub mod discharger;
pub mod fence;
pub mod furnishing;
pub mod gun_panel;
pub mod inherit;
pub mod label;
pub mod link_tool;
pub mod nest;
pub mod propulsion;
pub mod singularity;
pub mod trigger;

#[cfg(test)]
mod tests;

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use super::signals::Signal;
use super::signals::generic::GenericInput;
use super::{EntityIndex, GameId, ItemCondition, Simulation, TickCount, TickSet};
use crate::EntityId;

/// One tick in seconds.
pub(crate) const STEP: f32 = super::clock::STEP as f32;

/// The state of one modelled component.
#[derive(Debug, Clone)]
pub enum MiscKind {
    /// `ElectricalDischarger` (§2).
    Discharger(Box<discharger::Discharger>),
    /// `TriggerComponent` (§3).
    Trigger(Box<trigger::Trigger>),
    /// `Propulsion` (§5).
    Propulsion(propulsion::Propulsion),
    /// `ItemLabel` (§6).
    Label(label::Label),
    /// `InheritConditionFromLinkedWall` (§4.4).
    Inherit(inherit::Inherit),
    /// `EntitySpawnerComponent` (§13).
    Spawner(Box<area_spawner::AreaSpawner>),
    /// `TurretControlPanel` (`home-harbor/08-devices.md` §5).
    GunPanel(Box<gun_panel::GunPanel>),
    /// `InfestableVentComponent` (`home-harbor/08-devices.md` §7).
    Nest(Box<nest::Nest>),
    /// `SelectiveColliderComponent` (§16).
    Fence(Box<fence::Fence>),
    /// `SingularityComponent` (`home-harbor/10-singularity.md` §2).
    Singularity(Box<singularity::Singularity>),
    /// `PositionalDistortionComponent` (§4).
    Distortion(singularity::Distortion),
    /// `ItemCatalog` (`home-harbor/11-catalogs.md` §1).
    Catalog(furnishing::Catalog),
}

/// One component of an item.
#[derive(Debug, Clone)]
pub struct MiscSlot {
    /// Index among the prefab's components.
    pub component: usize,
    /// `UpdateWhenBroken`.
    pub update_when_broken: bool,
    /// The parent component this child follows (§1.3), when it inherits
    /// the parent's active state.
    pub parent: Option<usize>,
    /// State.
    pub kind: MiscKind,
}

/// The modelled components of an item, in component order.
#[derive(Component, Debug, Clone, Default)]
pub struct MiscParts(pub Vec<MiscSlot>);

/// A node of a discharge arc tree (§2.8), world px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArcNode {
    /// World position.
    pub position: [f32; 2],
    /// Parent node index.
    pub parent: Option<usize>,
    /// Drawn length (§2.8.8).
    pub length: f32,
    /// Direction angle of parent − node (rad).
    pub angle: f32,
}

/// What happened this tick that the client or the network would see.
#[derive(Debug, Clone, PartialEq)]
pub enum MiscEvent {
    /// A discharge (§2.7 step 7, §2.13): smoke at every node, sparks along
    /// every segment and from every hit character to its node.
    Discharged {
        /// The discharger item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// The prefab of the turret's ammunition: it colours the arcs.
        ammo: Option<usize>,
        /// The arc tree.
        nodes: Vec<ArcNode>,
        /// Hit characters: world position, node index.
        hits: Vec<([f32; 2], usize)>,
    },
    /// A nest in a vent was hurt, or is gone.
    NestHurt {
        /// The vent.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// Where it is (world px).
        position: [f32; 2],
        /// Nothing is left of it.
        gone: bool,
    },
    /// **[server]** a discharger use (§2.12): the user's id, 0 for none.
    DischargerUsed {
        /// The discharger item.
        item: EntityId,
        /// The user's id (0 = none).
        user: u16,
    },
    /// A propulsion particle (§5.2 step 10).
    PropulsionParticle {
        /// The item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// World position of the item.
        position: [f32; 2],
        /// Emission angle (rad).
        angle: f32,
    },
    /// **[server]** a trigger's force fluctuation changed (§3.7): the
    /// 8-bit value.
    TriggerFluctuation {
        /// The item.
        item: EntityId,
        /// Component index.
        component: usize,
        /// The fluctuation quantised to 8 bits over [0, 1].
        value: u8,
    },
    /// What somebody uses a catalog on cannot be taken back with it.
    CannotTakeBack {
        /// Who.
        user: EntityId,
    },
    /// **[server]** a label's text after the 0.1 s quiet time (§6.6).
    LabelText {
        /// The item.
        item: EntityId,
        /// The text.
        text: String,
    },
}

/// This tick's events (replaced at the next tick unless taken).
#[derive(Resource, Debug, Default)]
pub struct MiscEvents {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events in order.
    pub events: Vec<MiscEvent>,
}

/// The round duration as the single-precision sum of the steps
/// (`game-loop.md` §2.1), read by the force fluctuation (§3.6).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct RoundTime(pub f32);

/// Pushes an event for this tick.
pub(crate) fn event(world: &mut World, e: MiscEvent) {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    if let Some(mut out) = world.get_resource_mut::<MiscEvents>() {
        if out.tick != tick && out.events.len() > 4096 {
            out.events.clear();
        }
        out.tick = tick;
        out.events.push(e);
    }
}

/// Inserts the resources and links the wall-condition components to their
/// walls (after the map has loaded, §4.4).
pub fn build(world: &mut World, records: &crate::World, _prefabs: &MapPrefabs) {
    world.insert_resource(MiscEvents::default());
    world.insert_resource(RoundTime::default());
    world.insert_resource(discharger::SubBorders(
        records
            .submarines
            .iter()
            .map(crate::physics::hull_bounds)
            .collect(),
    ));
    inherit::subscribe_all(world, records);
    furnishing::build(world, records);
    let items = world.resource::<super::EntityOrder>().items.clone();
    for e in items {
        trigger::build_bodies(world, e);
    }
}

/// Registers the round clock.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(advance_round_time.in_set(TickSet::Session));
}

fn advance_round_time(mut time: bevy_ecs::prelude::ResMut<RoundTime>) {
    time.0 += STEP;
}

/// Attribute `name` of the saved element, else of the prefab element.
pub(crate) fn attr<'a>(
    prefab: &'a Element,
    saved: Option<&'a Element>,
    name: &str,
) -> Option<&'a str> {
    saved
        .and_then(|s| s.attr(name))
        .or_else(|| prefab.attr(name))
}

/// A serialized float property (`xml-reading.md` §4.3); `default` when
/// absent or unparsable.
pub(crate) fn f32_attr(prefab: &Element, saved: Option<&Element>, name: &str, default: f32) -> f32 {
    attr(prefab, saved, name)
        .and_then(super::power::math::parse_serialized_f32)
        .unwrap_or(default)
}

/// A serialized bool property.
pub(crate) fn bool_attr(
    prefab: &Element,
    saved: Option<&Element>,
    name: &str,
    default: bool,
) -> bool {
    attr(prefab, saved, name).map_or(default, abyssal_xml::values::parse_serialized_bool)
}

/// A serialized `Vector2` property.
pub(crate) fn vec2_attr(
    prefab: &Element,
    saved: Option<&Element>,
    name: &str,
    default: [f32; 2],
) -> [f32; 2] {
    attr(prefab, saved, name)
        .and_then(|v| {
            let parts: Vec<f32> = v
                .split(',')
                .map(|c| super::power::math::parse_serialized_f32(c).unwrap_or(0.0))
                .collect();
            match parts.as_slice() {
                [x, y] => Some([*x, *y]),
                _ => None,
            }
        })
        .unwrap_or(default)
}

/// Facts for building one component.
pub(crate) struct BuildCx<'a> {
    /// Item prefab.
    pub prefab: &'a ItemPrefab,
    /// Item record.
    pub item: &'a crate::entities::Item,
}

/// The parent of each prefab component that is nested in another (§1.3):
/// children are listed before their parent, depth first.
pub(crate) fn component_parents(prefab: &ItemPrefab) -> Vec<Option<usize>> {
    let list = &prefab.components;
    let mut parents = vec![None; list.len()];
    for p in 0..list.len() {
        // The nested components are copies of child elements, listed right
        // before their parent with their own subtrees before them.
        let mut at = p;
        for c in list[p].element.children.iter().rev() {
            if let Some(j) = (0..at).rev().find(|&j| list[j].element == *c) {
                parents[j] = Some(p);
                at = j;
            }
        }
    }
    parents
}

/// Builds the part for component `k` (lower-case `name`), or `None` when
/// this module does not model it.
pub(crate) fn build_slot(
    world: &mut World,
    name: &str,
    k: usize,
    parent: Option<usize>,
    cx: &BuildCx<'_>,
) -> Option<MiscSlot> {
    let def = cx.prefab.components.get(k)?;
    let saved = cx.item.components.get(k).and_then(Option::as_ref);
    let prefab = &def.element;
    let kind = match name {
        "electricaldischarger" => MiscKind::Discharger(Box::new(discharger::Discharger::load(
            world, prefab, saved, cx,
        ))),
        "triggercomponent" => MiscKind::Trigger(Box::new(trigger::Trigger::load(
            world, prefab, saved, cx, k,
        ))),
        "propulsion" => MiscKind::Propulsion(propulsion::Propulsion::load(prefab, saved)),
        "itemlabel" => MiscKind::Label(label::Label::load(prefab, saved)),
        "inheritconditionfromlinkedwall" => MiscKind::Inherit(inherit::Inherit::default()),
        "entityspawnercomponent" => {
            MiscKind::Spawner(Box::new(area_spawner::AreaSpawner::load(prefab, saved)))
        }
        "turretcontrolpanel" => {
            MiscKind::GunPanel(Box::new(gun_panel::GunPanel::load(prefab, saved)))
        }
        "selectivecollidercomponent" => {
            MiscKind::Fence(Box::new(fence::Fence::load(prefab, saved)))
        }
        "infestableventcomponent" => MiscKind::Nest(Box::new(nest::Nest::load(prefab, saved))),
        "itemcatalog" => MiscKind::Catalog(furnishing::Catalog::load(prefab, saved)),
        "positionaldistortioncomponent" => {
            MiscKind::Distortion(singularity::Distortion::load(prefab, saved))
        }
        "singularitycomponent" => {
            MiscKind::Singularity(Box::new(singularity::Singularity::load(prefab, saved)))
        }
        _ => return None,
    };
    let inherits = bool_attr(prefab, saved, "inheritparentisactive", true);
    Some(MiscSlot {
        component: k,
        update_when_broken: bool_attr(prefab, saved, "updatewhenbroken", false),
        parent: parent.filter(|_| inherits),
        kind,
    })
}

/// The item is broken (condition ≤ 0).
pub(crate) fn broken(world: &World, e: Entity) -> bool {
    world
        .get::<ItemCondition>(e)
        .is_some_and(|c| c.value <= 0.0)
}

/// The active flag of component `k` of an item, whatever owns it: one of
/// this module's parts, a signal component or a powered component.
pub(crate) fn component_active(world: &World, e: Entity, k: usize) -> Option<bool> {
    if let Some(parts) = world.get::<MiscParts>(e)
        && let Some(s) = parts.0.iter().find(|s| s.component == k)
    {
        return Some(s.is_active());
    }
    if let Some(parts) = world.get::<super::signals::logic::LogicParts>(e)
        && let Some(s) = parts.0.iter().find(|s| s.component == k)
    {
        return Some(s.active);
    }
    if let Some(on) = super::weapons::hold::component_active(world, e, k) {
        return Some(on);
    }
    let id = world.get::<GameId>(e)?.0;
    world
        .get_resource::<super::power::PowerNet>()?
        .device_of(id, k)
        .map(|d| d.is_active())
}

impl MiscSlot {
    /// The component's active flag.
    pub fn is_active(&self) -> bool {
        match &self.kind {
            MiscKind::Discharger(d) => d.active,
            MiscKind::Trigger(t) => t.active,
            MiscKind::Propulsion(p) => p.active,
            MiscKind::Spawner(_)
            | MiscKind::GunPanel(_)
            | MiscKind::Fence(_)
            | MiscKind::Singularity(_)
            | MiscKind::Catalog(_) => true,
            MiscKind::Nest(n) => n.infested,
            MiscKind::Distortion(d) => d.active,
            MiscKind::Label(_) | MiscKind::Inherit(_) => false,
        }
    }
}

/// Sets the active flag of component `k` (activity conditionals, generic
/// signals, a parent's change). Triggers clear or re-collect their
/// triggerers (§3.3); a discharger turned off loses its arcs (§2.3).
pub(crate) fn set_active(world: &mut World, e: Entity, k: usize, on: bool) {
    let Some(index) = world
        .get::<MiscParts>(e)
        .and_then(|p| p.0.iter().position(|s| s.component == k))
    else {
        return;
    };
    let mut changed = false;
    if let Some(mut parts) = world.get_mut::<MiscParts>(e)
        && let Some(slot) = parts.0.get_mut(index)
    {
        changed = slot.is_active() != on;
        match &mut slot.kind {
            MiscKind::Discharger(d) => d.set_active(on),
            MiscKind::Trigger(t) => t.set_active(on),
            MiscKind::Propulsion(p) => p.active = on,
            MiscKind::Distortion(d) => d.active = on,
            MiscKind::Label(_)
            | MiscKind::Inherit(_)
            | MiscKind::Spawner(_)
            | MiscKind::GunPanel(_)
            | MiscKind::Nest(_)
            | MiscKind::Singularity(_)
            | MiscKind::Catalog(_)
            | MiscKind::Fence(_) => {}
        }
    }
    if changed {
        sync_device(world, e, k, on);
        follow_parent(world, e, k, on);
    }
}

/// Mirrors a part's active flag into its powered component (sounds read
/// it there, `world-audio.md` §6.2).
fn sync_device(world: &mut World, e: Entity, k: usize, on: bool) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    if let Some(mut net) = world.get_resource_mut::<super::power::PowerNet>()
        && let Some(d) = net.device_of_mut(id, k)
    {
        d.set_active(on);
    }
}

/// Children of component `k` owned by this module take its new active
/// flag (a parent modelled elsewhere, e.g. a holdable, changed).
pub(crate) fn children_follow(world: &mut World, e: Entity, k: usize, on: bool) {
    follow_parent(world, e, k, on);
}

/// Children that inherit component `k`'s active state follow it (§1.3).
fn follow_parent(world: &mut World, e: Entity, k: usize, on: bool) {
    let children: Vec<usize> = world.get::<MiscParts>(e).map_or_else(Vec::new, |p| {
        p.0.iter()
            .filter(|s| s.parent == Some(k))
            .map(|s| s.component)
            .collect()
    });
    for c in children {
        set_active(world, e, c, on);
    }
}

/// Takes the children's active flags from their parents at the end of the
/// item's load (§1.3).
pub(crate) fn finish_load(world: &mut World, e: Entity) {
    let pairs: Vec<(usize, usize)> = world.get::<MiscParts>(e).map_or_else(Vec::new, |p| {
        p.0.iter()
            .filter_map(|s| s.parent.map(|parent| (s.component, parent)))
            .collect()
    });
    for (child, parent) in pairs {
        if let Some(on) = component_active(world, e, parent) {
            set_active(world, e, child, on);
        }
    }
}

/// One part's update in the item loop (§10).
pub(crate) fn update(world: &mut World, e: Entity, power: Option<usize>, index: usize) {
    let Some(slot) = world.get::<MiscParts>(e).and_then(|p| p.0.get(index)) else {
        return;
    };
    let k = slot.component;
    let when_broken = slot.update_when_broken;
    let broken = broken(world, e);
    match &slot.kind {
        MiscKind::Discharger(_) => {
            if broken && !when_broken {
                discharger::broken_update(world, e, index);
            } else {
                discharger::update(world, e, power, index, k);
            }
        }
        MiscKind::Trigger(t) => {
            if t.active && (!broken || when_broken) {
                trigger::update(world, e, power, index, k);
            }
        }
        MiscKind::Propulsion(p) => {
            if p.active && (!broken || when_broken) {
                propulsion::update(world, e, index);
            }
        }
        MiscKind::Spawner(_) => {
            if !broken || when_broken {
                area_spawner::update(world, e, power, index);
            }
        }
        MiscKind::GunPanel(_) => {
            if !broken || when_broken {
                gun_panel::update(world, e, index);
            }
        }
        MiscKind::Fence(_) => fence::update(world, e),
        MiscKind::Singularity(_) => singularity::update(world, e),
        MiscKind::Catalog(_) => furnishing::update(world, e, index),
        MiscKind::Nest(n) => {
            if n.infested && (!broken || when_broken) {
                nest::update(world, e);
            }
        }
        MiscKind::Label(_) => label::update(world, e, index),
        MiscKind::Inherit(_) | MiscKind::Distortion(_) => {}
    }
}

/// A signal into one part (after the generic part, `signals.md` §7.1).
pub(crate) fn signal(world: &mut World, e: Entity, index: usize, name: &str, signal: &Signal) {
    let Some(slot) = world.get::<MiscParts>(e).and_then(|p| p.0.get(index)) else {
        return;
    };
    match &slot.kind {
        MiscKind::Discharger(_) => discharger::signal(world, e, name, &signal.value),
        MiscKind::Trigger(_) => trigger::signal(world, e, index, name, &signal.value),
        MiscKind::Label(_) => label::signal(world, e, index, name, &signal.value),
        MiscKind::Spawner(_) => area_spawner::signal(world, e, index, name, &signal.value),
        MiscKind::Propulsion(_)
        | MiscKind::Inherit(_)
        | MiscKind::GunPanel(_)
        | MiscKind::Nest(_)
        | MiscKind::Singularity(_)
        | MiscKind::Distortion(_)
        | MiscKind::Catalog(_)
        | MiscKind::Fence(_) => {}
    }
}

/// The generic inputs of a part that keeps the default handler (trigger,
/// propulsion; `signals.md` §7.1): toggle and set_active on its flag, use
/// of the item with the signal's sender.
pub(crate) fn generic(
    world: &mut World,
    e: Entity,
    index: usize,
    input: GenericInput,
    sender: Option<Entity>,
) {
    let Some(slot) = world.get::<MiscParts>(e).and_then(|p| p.0.get(index)) else {
        return;
    };
    let (k, active) = (slot.component, slot.is_active());
    match input {
        GenericInput::Use => match sender {
            Some(c) if world.get::<super::characters::Character>(c).is_some() => {
                super::interaction::usage::use_item(world, c, e);
            }
            _ => {
                super::weapons::item_use::use_without_character(world, e, None, 1.0, None);
            }
        },
        other => {
            if let Some(on) = other.active_after(active) {
                set_active(world, e, k, on);
            }
        }
    }
}

/// The use of component `k` by `user` (`None` = no character: a signal or
/// a status effect), for the components whose use this module decides.
/// `None` when component `k` is not one of them.
pub(crate) fn component_use(
    world: &mut World,
    item: Entity,
    k: usize,
    user: Option<Entity>,
) -> Option<bool> {
    let index = world
        .get::<MiscParts>(item)?
        .0
        .iter()
        .position(|s| s.component == k)?;
    let kind = match &world.get::<MiscParts>(item)?.0[index].kind {
        MiscKind::Discharger(_) => 0,
        MiscKind::Propulsion(_) => 1,
        MiscKind::Catalog(_) => {
            furnishing::use_catalog(world, item, index, user);
            return Some(false);
        }
        _ => return None,
    };
    Some(match kind {
        0 => discharger::use_discharger(world, item, index, user),
        _ => propulsion::use_propulsion(world, item, index, k, user),
    })
}

/// Applies the activity conditionals' result to a part (`conditionals.md`
/// §8.1); a child whose parent is inactive is not evaluated (§1.3).
pub(crate) fn apply_conditional(world: &mut World, e: Entity, k: usize, on: bool) {
    let parent = world
        .get::<MiscParts>(e)
        .and_then(|p| p.0.iter().find(|s| s.component == k))
        .map(|s| s.parent);
    let Some(parent) = parent else {
        return;
    };
    if let Some(p) = parent
        && component_active(world, e, p) == Some(false)
    {
        return;
    }
    set_active(world, e, k, on);
}

/// An item is about to be gone: so are the bodies its parts have made.
pub(crate) fn forget(world: &mut World, e: Entity) {
    if world.get::<MiscParts>(e).is_some() {
        fence::remove(world, e);
        nest::remove_body(world, e);
    }
}

/// The item's game id.
pub(crate) fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The entity of a game id.
pub(crate) fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// A label's state as the client draws it (§6.2).
#[derive(Debug, Clone, PartialEq)]
pub struct LabelSnapshot {
    /// The stored text (a text tag or a literal).
    pub text: String,
    /// Text colour (RGBA).
    pub color: [u8; 4],
    /// Changes whenever the text or colour changes.
    pub version: u64,
}

/// A discharger's arcs while they are drawn (§2.13).
#[derive(Debug, Clone, PartialEq)]
pub struct ArcSnapshot {
    /// The item.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// Component index.
    pub component: usize,
    /// The prefab of the turret's ammunition: it colours the arcs.
    pub ammo: Option<usize>,
    /// The nodes.
    pub nodes: Vec<ArcNode>,
}

impl Simulation {
    /// Takes this tick's misc component events (discharges, propulsion
    /// particles, would-be network events).
    pub fn take_misc_events(&mut self) -> Vec<MiscEvent> {
        self.world_mut()
            .get_resource_mut::<MiscEvents>()
            .map(|mut e| std::mem::take(&mut e.events))
            .unwrap_or_default()
    }

    /// The text and colour of an item's label (`None` without one).
    pub fn item_label(&self, id: EntityId) -> Option<LabelSnapshot> {
        let e = entity_of(self.world(), id)?;
        self.world()
            .get::<MiscParts>(e)?
            .0
            .iter()
            .find_map(|s| match &s.kind {
                MiscKind::Label(l) => Some(LabelSnapshot {
                    text: l.text.clone(),
                    color: l.color,
                    version: l.version,
                }),
                _ => None,
            })
    }

    /// Dischargers whose arcs are visible now (discharge timer > 0).
    pub fn discharge_arcs(&self) -> Vec<ArcSnapshot> {
        let world = self.world();
        let order = world.resource::<super::EntityOrder>();
        let mut out = Vec::new();
        for e in crate::sim::having::having::<MiscParts>(world, &order.items) {
            let Some(parts) = world.get::<MiscParts>(e) else {
                continue;
            };
            for s in &parts.0 {
                if let MiscKind::Discharger(d) = &s.kind
                    && d.discharge_timer > 0.0
                    && !d.nodes.is_empty()
                    && let (Some(id), Some(prefab)) = (
                        gid(world, e),
                        world.get::<super::ItemRef>(e).map(|r| r.prefab),
                    )
                {
                    out.push(ArcSnapshot {
                        item: id,
                        prefab,
                        component: s.component,
                        ammo: d.ammo,
                        nodes: d.nodes.clone(),
                    });
                }
            }
        }
        out
    }

    /// The misc parts of an item (tests and debugging).
    pub fn misc_parts(&self, id: EntityId) -> Option<&MiscParts> {
        let e = entity_of(self.world(), id)?;
        self.world().get::<MiscParts>(e)
    }
}
