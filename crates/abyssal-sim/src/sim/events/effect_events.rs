// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Events that status effects start, and targets they give to running ones;
//! the announcement of an outpost that turns on the crew.
//!
//! Rules: `docs/specs/status-effects.md` §11.8, §10.2 (inherited tags),
//! `docs/specs/ai-human.md` §6.8 (announcement).
//!
//! Effects run while the event manager may be taken out of the world (an
//! event's own action can cause them), so they leave requests that the
//! manager's next update takes up.

use std::sync::Arc;

use abyssal_content::events::{ActionKind, EventPrefab, Issues};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::runner::{Cx, St};
use super::targets::Target;
use super::{ActiveEvent, EventManager};
use crate::sim::Simulation;
use crate::sim::effects::Target as EffectTarget;

/// A scripted event an effect wants to start.
#[derive(Debug, Clone)]
pub(crate) struct EventCall {
    /// The prefab; empty with inline events only.
    pub identifier: String,
    /// Events written inside the effect.
    pub inline: Vec<abyssal_xml::Element>,
    /// Its first targets.
    pub tags: Vec<(String, EffectTarget)>,
}

/// What effects have asked for.
#[derive(Resource, Debug, Default)]
pub(crate) struct EffectRequests {
    calls: Vec<EventCall>,
    /// Event, tag, target.
    targets: Vec<(String, String, EffectTarget)>,
    /// Old entity → new entity.
    heirs: Vec<(Entity, Entity)>,
    /// An outpost has turned on the crew.
    hostile: bool,
    /// Items used, one after another.
    uses: Vec<ItemUse>,
    /// Items made in a fabricator, and by whom.
    made: Vec<(Entity, Option<Entity>)>,
}

/// A component of an item was used successfully.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ItemUse {
    /// The item.
    pub item: Entity,
    /// The component's name.
    pub component: String,
    /// By whom.
    pub user: Option<Entity>,
}

/// An item was used (`WaitForItemUsedAction`).
pub(crate) fn item_used(world: &mut World, item: Entity, component: &str, user: Option<Entity>) {
    let component = component.to_owned();
    requests(world).uses.push(ItemUse {
        item,
        component,
        user,
    });
}

/// An item was made in a fabricator (`WaitForItemFabricatedAction`).
pub(crate) fn item_made(world: &mut World, item: Entity, user: Option<Entity>) {
    requests(world).made.push((item, user));
}

/// Tells the actions that wait for an item to be made, wherever their events stand.
fn count_made(sim: &mut Simulation, mgr: &mut EventManager, made: &[(Entity, Option<Entity>)]) {
    let mut active = std::mem::take(&mut mgr.active);
    for ev in active.iter_mut().filter_map(ActiveEvent::scripted_mut) {
        let mut cx = Cx {
            sim: &mut *sim,
            sh: &mut mgr.shared,
            ev: &mut ev.ctx,
            dt: 0.0,
        };
        for node in &mut ev.nodes {
            node.walk_mut(&mut |node| {
                if let (ActionKind::WaitFabricated(d), St::Count(n)) =
                    (&node.def.kind, &mut node.st)
                {
                    for &item in made {
                        super::actions::count_made(d, n, item, &mut cx);
                    }
                }
            });
        }
    }
    mgr.active = active;
}

/// Tag of the events in which the outpost tells of a hostile crew.
const HOSTILE_ANNOUNCEMENT: &str = "crewhostileannouncement";

/// The people of a friendly outpost turn on the crew: once per round the
/// outpost announces it.
pub(crate) fn announce_hostility(world: &mut World) {
    requests(world).hostile = true;
}

fn announce(sim: &mut Simulation, mgr: &mut EventManager) {
    let told = {
        let tagged = |p: &EventPrefab| {
            p.tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case(HOSTILE_ANNOUNCEMENT))
        };
        let content = &mgr.shared.content;
        mgr.active
            .iter()
            .chain(&mgr.queued)
            .any(|e| tagged(&e.prefab))
            || mgr
                .finished
                .iter()
                .any(|(id, _)| content.prefab(id).is_some_and(|p| tagged(p)))
    };
    if told {
        return;
    }
    if let Some(p) = mgr.find_prefab(sim, "", HOSTILE_ANNOUNCEMENT) {
        match mgr.new_instance(&p) {
            Ok(e) => mgr.queued.push_back(e),
            Err(e) => e.report("hostile outpost"),
        }
    }
}

/// Also there before the event manager is: items start events when they
/// are loaded.
fn requests(world: &mut World) -> bevy_ecs::world::Mut<'_, EffectRequests> {
    world.get_resource_or_insert_with(EffectRequests::default)
}

/// Starts an event (§11.8).
pub(crate) fn call(world: &mut World, call: EventCall) {
    requests(world).calls.push(call);
}

/// Adds a target to the first active event with an identifier.
pub(crate) fn add_target(world: &mut World, event: &str, tag: &str, t: EffectTarget) {
    requests(world)
        .targets
        .push((event.to_owned(), tag.to_owned(), t));
}

/// Everything that targets `from` targets `to` as well.
pub(crate) fn inherit_tags(world: &mut World, from: Entity, to: Entity) {
    requests(world).heirs.push((from, to));
}

fn convert(t: EffectTarget) -> Target {
    match t {
        EffectTarget::Character(e) | EffectTarget::Limb(e, _) => Target::Character(e),
        EffectTarget::Item(e) | EffectTarget::Component(e, _) => Target::Item(e),
        EffectTarget::Hull(e) => Target::Hull(e),
        EffectTarget::Structure(e) => Target::Structure(e),
    }
}

/// Takes the requests up (at the start of the manager's update).
pub(super) fn take_up(sim: &mut Simulation, mgr: &mut EventManager) {
    let Some(asked) = sim
        .world_mut()
        .get_resource_mut::<EffectRequests>()
        .map(|mut r| std::mem::take(&mut *r))
    else {
        return;
    };
    if asked.hostile {
        announce(sim, mgr);
    }
    mgr.shared.uses = asked.uses;
    if !asked.made.is_empty() {
        count_made(sim, mgr, &asked.made);
    }
    for (event, tag, t) in asked.targets {
        let found = mgr
            .active
            .iter_mut()
            .filter(|e| e.prefab.identifier.eq_ignore_ascii_case(&event))
            .find_map(ActiveEvent::scripted_mut);
        if let Some(ev) = found {
            ev.ctx.targets.add(&tag, convert(t));
        }
    }
    let character = |sim: &Simulation, e: Entity| {
        if sim.world().get::<crate::sim::Character>(e).is_some() {
            Target::Character(e)
        } else {
            Target::Item(e)
        }
    };
    for (from, to) in asked.heirs {
        let heir = character(sim, to);
        for ev in mgr.active.iter_mut().filter_map(ActiveEvent::scripted_mut) {
            ev.ctx.targets.inherit(from, heir);
        }
    }
    if mgr.shared.content.all_prefabs().is_empty() {
        // No events here (a submarine on its own).
        return;
    }
    for call in asked.calls {
        let mut prefabs: Vec<Arc<EventPrefab>> = Vec::new();
        if !call.identifier.trim().is_empty() {
            match mgr.shared.content.prefab(call.identifier.trim()) {
                Some(p) => prefabs.push(Arc::clone(p)),
                None => tracing::error!(
                    "a status effect starts the unknown event \"{}\"",
                    call.identifier
                ),
            }
        }
        for el in &call.inline {
            let mut issues = Issues::default();
            let id = el.attr("identifier").unwrap_or("").trim();
            prefabs.push(Arc::new(EventPrefab::parse(el, id, false, &mut issues)));
            for (_, e) in issues.errors {
                tracing::error!("event of a status effect: {e}");
            }
        }
        for p in prefabs {
            match mgr.new_instance(&p) {
                Ok(mut e) => {
                    if let Some(ev) = e.scripted_mut() {
                        for (tag, t) in &call.tags {
                            ev.ctx.targets.add(tag, convert(*t));
                        }
                    }
                    mgr.queued.push_back(e);
                }
                Err(e) => e.report("event of a status effect"),
            }
        }
    }
}
