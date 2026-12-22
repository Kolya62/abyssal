// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `InheritConditionFromLinkedWall`: the wall pipe weak point takes its
//! condition from the most damaged section of its linked walls.
//!
//! Rules: `docs/specs/misc-item-components.md` §4.4.

use abyssal_core::collections::HashMap;

use bevy_ecs::prelude::{Entity, Resource, World};

use super::{MiscKind, MiscParts};
use crate::sim::walls::WallState;
use crate::sim::{EntityIndex, ItemCondition};
use crate::{EntityId, EntityKind};

/// The remembered walls of one item.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inherit {
    /// Linked structures with a body, in link order (duplicates kept).
    pub walls: Vec<Entity>,
}

/// Which items listen to each wall's health changes.
#[derive(Resource, Debug, Default)]
pub struct WallListeners(pub HashMap<Entity, Vec<Entity>>);

/// After the map has loaded (§4.4): every inherit component remembers its
/// linked walls with a body (links in both directions) and listens to
/// them. Without any, a warning is logged.
pub(crate) fn subscribe_all(world: &mut World, records: &crate::World) {
    let mut listeners: HashMap<Entity, Vec<Entity>> = HashMap::default();
    // Links as saved, and the reverse direction of structure links.
    let mut linked: HashMap<EntityId, Vec<EntityId>> = HashMap::default();
    for sub in &records.submarines {
        for e in &sub.entities {
            linked
                .entry(e.id)
                .or_default()
                .extend(e.links.iter().copied());
            if matches!(e.kind, EntityKind::Structure(_)) {
                for l in &e.links {
                    linked.entry(*l).or_default().push(e.id);
                }
            }
        }
    }
    let items = world.resource::<crate::sim::EntityOrder>().items.clone();
    for item in items {
        let has = world
            .get::<MiscParts>(item)
            .is_some_and(|p| p.0.iter().any(|s| matches!(s.kind, MiscKind::Inherit(_))));
        if !has {
            continue;
        }
        let Some(id) = super::gid(world, item) else {
            continue;
        };
        let walls: Vec<Entity> = linked
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|l| world.resource::<EntityIndex>().get(*l))
            .filter(|&w| world.get::<WallState>(w).is_some_and(|s| s.has_body))
            .collect();
        if walls.is_empty() {
            tracing::warn!(
                "item {}: InheritConditionFromLinkedWall has no linked wall",
                id.0
            );
        }
        for &w in &walls {
            let list = listeners.entry(w).or_default();
            if !list.contains(&item) {
                list.push(item);
            }
        }
        if let Some(mut parts) = world.get_mut::<MiscParts>(item) {
            for s in &mut parts.0 {
                if let MiscKind::Inherit(i) = &mut s.kind {
                    i.walls.clone_from(&walls);
                }
            }
        }
    }
    world.insert_resource(WallListeners(listeners));
}

/// The lowest health fraction over the walls and their sections, capped
/// at 1 (§4.4).
pub fn lowest_fraction(walls: &[&WallState]) -> f32 {
    let mut lowest = 1.0f32;
    for w in walls {
        for s in &w.sections {
            let f = if w.max_health > 0.0 {
                1.0 - s.damage / w.max_health
            } else {
                1.0
            };
            lowest = lowest.min(f);
        }
    }
    lowest
}

/// A wall's section damage changed (`wall-damage.md` §5 step 9): every
/// listening item's condition := max condition × the lowest fraction,
/// through the condition setter.
pub(crate) fn wall_health_changed(world: &mut World, wall: Entity) {
    let Some(items) = world
        .get_resource::<WallListeners>()
        .and_then(|l| l.0.get(&wall).cloned())
    else {
        return;
    };
    for item in items {
        let walls: Vec<Entity> = world.get::<MiscParts>(item).map_or_else(Vec::new, |p| {
            p.0.iter()
                .filter_map(|s| match &s.kind {
                    MiscKind::Inherit(i) => Some(i.walls.clone()),
                    _ => None,
                })
                .flatten()
                .collect()
        });
        let states: Vec<&WallState> = walls
            .iter()
            .filter_map(|&w| world.get::<WallState>(w))
            .collect();
        let lowest = lowest_fraction(&states);
        let Some(max) = world.get::<ItemCondition>(item).map(|c| c.max) else {
            continue;
        };
        crate::sim::repair::set_condition(world, item, max * lowest);
    }
}
