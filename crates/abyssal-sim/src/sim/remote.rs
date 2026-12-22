// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Handheld remote controls (`RemoteController`): the engineer's reactor
//! PDA works the reactor from anywhere aboard.
//!
//! Rules: `docs/specs/misc-item-components.md` §14.

use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::{Entity, World};

use super::ai::{conduct, items};
use super::interaction::{Interactor, ItemInteract};
use super::inventory::Inventories;
use super::items::RuntimePrefabs;
use super::misc_items::{attr, bool_attr, f32_attr};
use super::{EntityIndex, EntityOrder, ItemRef, Simulation, info};
use crate::EntityId;

/// What a remote control is made for.
struct Remote {
    /// Tag or identifier of what it works.
    target: String,
    own_sub: bool,
    range: f32,
}

fn remote(world: &World, item: Entity) -> Option<Remote> {
    let r = world.get::<ItemRef>(item)?;
    let prefab = world.get_resource::<RuntimePrefabs>()?.0.get(r.prefab)?;
    let def = prefab
        .components
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("remotecontroller"))?;
    Some(Remote {
        target: attr(&def.element, None, "target")?.trim().to_owned(),
        own_sub: bool_attr(&def.element, None, "onlyinownsub", false),
        range: f32_attr(&def.element, None, "range", 10_000.0),
    })
}

/// The closest item the remote control `item` works for `user` (§14.2).
pub(crate) fn target_of(world: &World, item: Entity, user: Entity) -> Option<Entity> {
    let r = remote(world, item)?;
    let sub = conduct::sub_of(world, user);
    if r.own_sub && sub.is_none_or(|s| conduct::sub_team(world, s) != info::team_of(world, user)) {
        return None;
    }
    let from = items::world_pos(world, item)?;
    let mut best: Option<(f32, Entity)> = None;
    for &e in &world.resource::<EntityOrder>().items {
        let usable = world
            .get::<ItemInteract>(e)
            .is_some_and(|i| !i.hidden && !i.non_interactable && !i.non_player_team_interactable);
        if !usable
            || (r.own_sub && conduct::sub_of(world, e) != sub)
            || !items::matches(world, e, &r.target)
        {
            continue;
        }
        let Some(p) = items::world_pos(world, e) else {
            continue;
        };
        let d = (p[0] - from[0]).hypot(p[1] - from[1]);
        if d <= r.range && best.is_none_or(|(b, _)| d <= b) {
            best = Some((d, e));
        }
    }
    best.map(|(_, e)| e)
}

/// Everything a character works through the remote controls it holds or has
/// selected (§14.3).
pub(crate) fn targets(world: &World, user: Entity) -> Vec<Entity> {
    let held = || {
        let store = world.get_resource::<Inventories>()?;
        let inv = store.get(store.character_inventory(items::id_of(world, user)?)?)?;
        let hands = inv.slots.iter().enumerate().filter(|(k, _)| {
            inv.slot_type(*k)
                .is_some_and(|t| t == slot::RIGHT_HAND || t == slot::LEFT_HAND)
        });
        Some(
            hands
                .filter_map(|(_, s)| items::entity_of(world, *s.first()?))
                .collect::<Vec<_>>(),
        )
    };
    let selected = world.get::<Interactor>(user).and_then(|i| i.selected);
    let mut out = Vec::new();
    for item in held().unwrap_or_default().into_iter().chain(selected) {
        if let Some(t) = target_of(world, item, user)
            && !out.contains(&t)
        {
            out.push(t);
        }
    }
    out
}

impl Simulation {
    /// What the remote control `item` works for a character: its interface
    /// shows while the control is equipped.
    pub fn remote_target(&self, item: EntityId, user: EntityId) -> Option<EntityId> {
        let world = self.world();
        let index = world.resource::<EntityIndex>();
        let target = target_of(world, index.get(item)?, index.get(user)?)?;
        items::id_of(world, target)
    }
}
