// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the crew's bots leave behind in an outpost or another submarine
//! comes back to the player's submarine when the two part.
//!
//! Rules: docs/specs/ai-human.md §7.6.

use abyssal_core::collections::HashSet;

use abyssal_content::jobs::Team;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::{conduct, items};
use super::characters::Character;
use super::events::actions::main_sub;
use super::inventory::{PutOptions, with_world_inventories};
use super::supplies::start_items::CargoPoints;
use super::{ItemRef, Simulation, SubIndex, item_bodies};
use crate::EntityId;

/// The items to bring back, in the order they were left.
#[derive(Resource, Debug, Default)]
pub(crate) struct Relocation(Vec<Entity>);

/// Items that came with outposts and other people's submarines: they stay.
#[derive(Resource, Debug, Default)]
pub(crate) struct Foreign(HashSet<EntityId>);

/// A bot of the crew has left `item` somewhere: it comes back unless that is
/// the crew's own submarine (`own_outpost`: an outpost of theirs does not
/// count as such).
pub(crate) fn mark(world: &mut World, bot: Entity, item: Entity, own_outpost: bool) {
    let team = super::info::team_of(world, bot);
    if !matches!(team, Team::Team1 | Team::Team2) {
        return;
    }
    let foreign = items::id_of(world, item).is_none_or(|id| {
        world
            .get_resource::<Foreign>()
            .is_some_and(|f| f.0.contains(&id))
    });
    if foreign {
        return;
    }
    let Some(sub) = conduct::sub_of(world, item) else {
        return;
    };
    if super::pvp::home_of(world, team).is_none_or(|m| m == sub) {
        return;
    }
    let outpost = world
        .get_resource::<super::info::SubAccess>()
        .and_then(|a| a.0.get(sub))
        .is_some_and(|s| s.outpost);
    if conduct::sub_team(world, sub) == team && !(own_outpost && outpost) {
        return;
    }
    let mut list = world.get_resource_or_insert_with(Relocation::default);
    if !list.0.contains(&item) {
        list.0.push(item);
    }
}

/// What a bot takes apart in an outpost, and what comes out, belongs to the
/// crew.
pub(crate) fn mark_output(world: &mut World, user: Option<Entity>, machine: Entity, item: Entity) {
    let Some(bot) = user.filter(|&u| super::events::world::is_bot(world, u)) else {
        return;
    };
    let outpost = conduct::sub_of(world, machine).is_some_and(|s| {
        world
            .get_resource::<super::info::SubAccess>()
            .and_then(|a| a.0.get(s))
            .is_some_and(|x| x.outpost)
    });
    if outpost {
        mark(world, bot, item, false);
    }
}

/// Somebody of a crew carries it, or it is in the submarine already.
fn safe(world: &World, item: Entity, main: usize) -> bool {
    let root = items::root_of(world, item);
    if world.get::<Character>(root).is_some() {
        return matches!(super::info::team_of(world, root), Team::Team1 | Team::Team2);
    }
    conduct::sub_of(world, root) == Some(main)
}

/// Brings one item to submarine `main`: into a container that suits it,
/// else to a cargo point.
fn bring(world: &mut World, item: Entity, main: usize) {
    let (Some(id), Some(prefab)) = (
        items::id_of(world, item),
        world.get::<ItemRef>(item).map(|r| r.prefab),
    ) else {
        return;
    };
    if items::root_of(world, item) != item {
        with_world_inventories(world, |s, f| s.drop_item(f, id, None, false, false));
    }
    item_bodies::change_space(world, item, id, Some(main));
    let suitable = super::supplies::suitable::containers(world, prefab, &[main], &None, &None);
    let stowed = with_world_inventories(world, |s, f| {
        suitable
            .into_iter()
            .any(|inv| s.put_auto(f, id, inv, None, None, PutOptions::default()))
    });
    if stowed == Some(true) {
        return;
    }
    let points: Vec<[f32; 2]> = world
        .get_resource::<CargoPoints>()
        .map(|p| p.0.iter().filter(|p| p.0 == main).map(|p| p.1).collect())
        .unwrap_or_default();
    let points = if points.is_empty() {
        path_points(world, main)
    } else {
        points
    };
    if points.is_empty() {
        tracing::warn!("item {} left behind: no place for it aboard", id.0);
        return;
    }
    let k = super::ai::nav::rand(world, 0.0, points.len() as f32) as usize;
    let at = points[k.min(points.len() - 1)];
    item_bodies::remove_body(world, id);
    item_bodies::center_rect(world, item, at);
    item_bodies::ensure_body(world, id, Some(at), 0.0);
}

fn path_points(world: &World, sub: usize) -> Vec<[f32; 2]> {
    world
        .get_resource::<super::ai::WaypointGraph>()
        .map(|g| {
            let nodes = g.0.nodes.iter();
            nodes
                .filter(|n| n.sub == Some(sub) && n.hull.is_some())
                .map(|n| n.pos)
                .collect()
        })
        .unwrap_or_default()
}

/// Brings everything back that lies in submarine `from` (`None`: anywhere).
/// Returns how many moved.
pub(crate) fn bring_back(world: &mut World, from: Option<usize>) -> usize {
    let Some(main) = main_sub(world) else {
        return 0;
    };
    let list = world
        .get_resource_mut::<Relocation>()
        .map(|mut r| std::mem::take(&mut r.0))
        .unwrap_or_default();
    let mut moved = 0;
    let mut later = Vec::new();
    for item in list {
        if items::id_of(world, item).is_none() {
            continue;
        }
        if from.is_some() && conduct::sub_of(world, item) != from {
            later.push(item);
        } else if world.get::<SubIndex>(item).is_some() && !safe(world, item, main) {
            bring(world, item, main);
            moved += 1;
        }
    }
    if let Some(mut r) = world.get_resource_mut::<Relocation>() {
        r.0 = later;
    }
    moved
}

impl Simulation {
    /// Brings what the crew's bots left in the outpost to their submarine
    /// before the round is saved. Returns how many moved.
    pub fn bring_back_items(&mut self) -> usize {
        bring_back(self.world_mut(), None)
    }

    /// The items that came with the outposts of the round.
    pub fn set_foreign_items(&mut self, ids: impl IntoIterator<Item = EntityId>) {
        let set = ids.into_iter().collect();
        self.world_mut().insert_resource(Foreign(set));
    }

    /// Items wait to be brought back.
    pub fn items_left_behind(&self) -> usize {
        self.world()
            .get_resource::<Relocation>()
            .map_or(0, |r| r.0.len())
    }
}
