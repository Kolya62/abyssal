// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ballast flora as the network layer sees it: what a server tells of it, and how a client's flora
//! follows.
//!
//! Rules: `docs/specs/ballast-flora.md` §19.
//!
//! A client's flora shows itself and drains power, but it neither grows, withers nor takes hold of
//! anything until the server says so.

use bevy_ecs::prelude::World;

use super::{Branch, Flora, Floras, Foliage, GRID, damage, entity, gid, growth, origin, rng};
use super::{infect, targets, with_flora};
use crate::EntityId;
use crate::sim::Simulation;

/// Cells farther from the root than this are nonsense.
const FARTHEST_CELL: i32 = 4096;

/// A branch.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetBranch {
    /// Tells apart the branches that have had the same id.
    pub serial: usize,
    /// Its id.
    pub id: i32,
    /// The branch it grew from, if that is still there.
    pub parent: Option<i32>,
    /// It is the root.
    pub is_root: bool,
    /// It grew around the root.
    pub root_growth: bool,
    /// Its shape.
    pub tile: u8,
    /// The connected sides.
    pub connected: u8,
    /// Its flower.
    pub flower: Foliage,
    /// Its leaf.
    pub leaf: Foliage,
    /// Maximum health.
    pub max_health: f32,
    /// Health.
    pub health: f32,
    /// The cell it is in, from the origin.
    pub cell: [i32; 2],
}

/// A flora.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetFlora {
    /// The room it grows from.
    pub hull: EntityId,
    /// Tells apart the floras that have grown from the same room.
    pub serial: u32,
    /// The prefab.
    pub prefab: String,
    /// Where it started, from the middle of the room.
    pub offset: [f32; 2],
    /// It is dead.
    pub dead: bool,
    /// Its branches, in the order in which they have grown.
    pub branches: Vec<NetBranch>,
    /// The items it has taken hold of, and the branches that did.
    pub claims: Vec<(EntityId, Option<i32>)>,
}

/// Something that happens to a flora.
#[derive(Debug, Clone, PartialEq)]
pub enum NetFloraChange {
    /// It appears: its root.
    Appears {
        /// The prefab.
        prefab: String,
        /// Where it starts, from the middle of the room.
        offset: [f32; 2],
    },
    /// It dies.
    Dies,
    /// A branch grows.
    Grows(NetBranch),
    /// A branch is gone.
    Loses(i32),
    /// A branch has this health now.
    Hurt {
        /// The branch.
        id: i32,
        /// Its health.
        health: f32,
    },
    /// It takes hold of an item.
    Claims {
        /// The item.
        item: EntityId,
        /// The branch that does.
        branch: Option<i32>,
    },
    /// It lets go of an item.
    Releases(EntityId),
    /// Nothing is left of it.
    Vanishes,
}

fn net_branch(f: &Flora, serial: usize) -> NetBranch {
    let b = f.branch(serial);
    let parent = b.parent.map(|p| f.branch(p)).filter(|p| !p.removed);
    NetBranch {
        serial,
        id: b.id,
        parent: parent.map(|p| p.id),
        is_root: b.is_root,
        root_growth: b.is_root_growth,
        tile: b.tile,
        connected: b.connected,
        flower: b.flower,
        leaf: b.leaf,
        max_health: b.max_health,
        health: b.health(),
        // Matches original behaviour: what grows around the root loses its place within the cell.
        cell: b.position.map(|p| (p / GRID) as i32),
    }
}

fn appears(world: &mut World, hull: EntityId, prefab: &str, offset: [f32; 2]) -> bool {
    let Some(hull) = entity(world, hull) else {
        return false;
    };
    with_flora(world, hull, damage::remove_flora);
    let known = world.get_resource::<Floras>();
    let Some(index) = known.and_then(|f| f.prefabs.index(prefab)) else {
        tracing::warn!("the server's ballast flora \"{prefab}\" is unknown");
        return false;
    };
    let offset = offset.map(|v| if v.is_finite() { v } else { 0.0 });
    let Some(mut f) = infect::create(world, index, hull, offset) else {
        return false;
    };
    growth::create_root(world, &mut f);
    world.resource_mut::<Floras>().list.push(f);
    true
}

/// §19.2: a branch the server tells of.
fn grows(world: &mut World, f: &mut Flora, told: &NetBranch) {
    let parent = told.parent.and_then(|id| f.by_id(id));
    if parent.is_none() {
        tracing::debug!("the branch {} has grown from an unknown one", told.id);
    }
    let cell = told
        .cell
        .map(|c| c.clamp(-FARTHEST_CELL, FARTHEST_CELL) as f32);
    let position = cell.map(|c| c * GRID);
    let mut b = Branch::new(rng(world), position, told.tile);
    // A variant this content does not have cannot be drawn.
    let known = |foliage: Foliage, variants: i32| {
        if foliage.variant < variants {
            foliage
        } else {
            Foliage::default()
        }
    };
    b.flower = known(told.flower, f.prefab.flower_variants);
    b.leaf = known(told.leaf, f.prefab.leaf_variants);
    b.id = told.id;
    b.connected = told.connected;
    b.is_root_growth = told.root_growth;
    b.max_health = told.max_health;
    b.set_health(told.health);
    b.parent = parent;
    b.depth = parent.map_or(0, |p| f.branch(p).depth + 1);
    let at = origin(world, f).world_of(position);
    b.hull = crate::sim::repair_tool::ray::hull_at_world(world, at, Some(f.hull));
    let i = f.arena.len();
    f.arena.push(b);
    growth::link(f, i, parent);
    f.list.push(i);
    growth::success_hooks(world, f, i);
}

fn change(world: &mut World, f: &mut Flora, change: &NetFloraChange) {
    match change {
        NetFloraChange::Appears { .. } => {}
        NetFloraChange::Dies => damage::kill(world, f),
        NetFloraChange::Vanishes => damage::remove_flora(world, f),
        NetFloraChange::Grows(branch) => grows(world, f, branch),
        NetFloraChange::Loses(id) => match f.by_id(*id) {
            Some(i) => damage::remove_branch(world, f, i),
            None => tracing::debug!("an unknown branch is gone: {id}"),
        },
        NetFloraChange::Hurt { id, health } => match f.by_id(*id) {
            Some(i) if health.is_finite() => f.arena[i].set_health(*health),
            _ => tracing::debug!("an unknown branch is hurt: {id}"),
        },
        NetFloraChange::Claims { item, branch } => {
            let Some(item) = entity(world, *item) else {
                tracing::debug!("ballast flora takes hold of the unknown item {}", item.0);
                return;
            };
            let branch = branch.and_then(|id| f.by_id(id));
            targets::claim(world, f, item, branch);
        }
        NetFloraChange::Releases(item) => {
            if let Some(item) = entity(world, *item) {
                targets::release(world, f, item);
            }
        }
    }
}

impl Simulation {
    /// Every ballast flora, in the order in which they have appeared.
    #[must_use]
    pub fn net_floras(&self) -> Vec<NetFlora> {
        let world = self.world();
        let Some(floras) = world.get_resource::<Floras>() else {
            return Vec::new();
        };
        let claim = |f: &Flora, item| {
            let infector = floras.infectors.get(&item).and_then(|(_, b)| *b);
            let branch = infector.and_then(|b| f.arena.get(b));
            Some((gid(world, item)?, branch.map(|b| b.id)))
        };
        let flora = |f: &Flora| NetFlora {
            hull: f.hull_id,
            serial: f.serial,
            prefab: f.prefab.identifier.clone(),
            offset: f.offset,
            dead: f.dead,
            branches: f.list.iter().map(|&i| net_branch(f, i)).collect(),
            claims: f.claimed.iter().filter_map(|&e| claim(f, e)).collect(),
        };
        floras.list.iter().map(flora).collect()
    }

    /// The id and the health of a branch, unless it is gone.
    #[must_use]
    pub fn net_flora_health(
        &self,
        hull: EntityId,
        flora: u32,
        branch: usize,
    ) -> Option<(i32, f32)> {
        let floras = self.world().get_resource::<Floras>()?;
        let here = |f: &&Flora| f.hull_id == hull && f.serial == flora;
        let b = floras.list.iter().find(here)?.arena.get(branch)?;
        (!b.removed).then(|| (b.id, b.health()))
    }

    /// How far the flora of a room is in its cycle of power use (s).
    #[must_use]
    pub fn net_flora_timer(&self, hull: EntityId) -> Option<f32> {
        let floras = self.world().get_resource::<Floras>()?;
        let mut here = floras.list.iter().filter(|f| f.hull_id == hull);
        here.next().map(|f| f.drain_timer)
    }

    /// Carries out what the server has told of the flora of a room; `timer` is how far it is in
    /// its cycle of power use (s). False if there is no such flora.
    pub fn net_change_flora(&mut self, hull: EntityId, told: &NetFloraChange, timer: f32) -> bool {
        let world = self.world_mut();
        if let NetFloraChange::Appears { prefab, offset } = told
            && !appears(world, hull, prefab, *offset)
        {
            return false;
        }
        let Some(hull) = entity(world, hull) else {
            return false;
        };
        let done = with_flora(world, hull, |world, f| {
            change(world, f, told);
            if timer.is_finite() {
                f.drain_timer = timer;
            }
        });
        done.is_some()
    }
}
