// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Moving into another submarine: every item goes where its kind belongs,
//! else into a crate in the cargo room.
//!
//! Rules: docs/specs/campaign-ui/03-upgrades-shipyard.md §8.9.

use bevy_ecs::prelude::{Entity, World};

use super::placement::make_loose;
use super::start_items::{CargoPoints, SpawnPoint, cargo_crate, cargo_position};
use super::{SupplyLibrary, gid};
use crate::EntityId;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{
    EcsFacts, InvId, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::item_bodies::center_rect;
use crate::sim::{
    EntityIndex, EntityOrder, HullState, ItemCondition, ItemRef, Simulation, SubIndex,
};

/// The hull things are brought into: that of the first cargo waypoint,
/// else the first one.
fn cargo_hull(world: &World, subs: &[usize]) -> Option<(Entity, usize, [f32; 2])> {
    let points = world.get_resource::<CargoPoints>();
    for (s, p) in points.iter().flat_map(|c| &c.0) {
        if subs.contains(s) {
            let o = crate::sim::weapons::sub_origin(world, *s);
            let at = [o[0] + p[0], o[1] + p[1]];
            if let Some(h) = crate::sim::effects::target::hull_at(world, at) {
                return Some((h, *s, at));
            }
        }
    }
    world.resource::<EntityOrder>().hulls.iter().find_map(|&h| {
        let s = world.get::<SubIndex>(h)?.0;
        let r = world.get::<HullState>(h)?.rect;
        let o = crate::sim::weapons::sub_origin(world, s);
        let at = [
            o[0] + r.x as f32 + r.w as f32 / 2.0,
            o[1] + r.y as f32 - r.h as f32 / 2.0,
        ];
        subs.contains(&s).then_some((h, s, at))
    })
}

/// The container an item is meant for (primary preferences only).
pub(super) fn home(world: &World, item: EntityId, subs: &[usize]) -> Option<InvId> {
    let ie = world.resource::<EntityIndex>().get(item)?;
    let prefab = world.get::<ItemRef>(ie)?.prefab;
    let lib = world.resource::<SupplyLibrary>();
    let own = lib.prefabs.get(prefab)?;
    let percent = world.get::<ItemCondition>(ie).map_or(100.0, |c| {
        if c.max > 0.0 {
            c.value / c.max * 100.0
        } else {
            0.0
        }
    });
    let def = world.resource::<InventoryDefs>().0.get(prefab)?;
    let store = world.resource::<Inventories>();
    let facts = EcsFacts::new(world)?;
    for &c in &world.resource::<EntityOrder>().items {
        let Some(id) = gid(world, c).filter(|id| *id != item) else {
            continue;
        };
        let here = world
            .get::<SubIndex>(c)
            .is_some_and(|s| subs.contains(&s.0));
        let usable = !world
            .get::<ItemInteract>(c)
            .is_some_and(|i| i.non_interactable || i.hidden);
        let whole = world.get::<ItemCondition>(c).is_none_or(|c| c.value > 0.0);
        if !here || !usable || !whole || store.parent(id).is_some() {
            continue;
        }
        let (Some(&inv), Some(r)) = (store.owned_by(id).first(), world.get::<ItemRef>(c)) else {
            continue;
        };
        let Some(target) = lib.prefabs.get(r.prefab) else {
            continue;
        };
        let wanted = own.preferred.iter().any(|p| {
            let one = p.transfer_only_one_per_container
                && store.get(inv).is_some_and(|i| {
                    i.all_items().iter().any(|o| {
                        world
                            .resource::<EntityIndex>()
                            .get(*o)
                            .and_then(|e| world.get::<ItemRef>(e))
                            .is_some_and(|r| r.prefab == prefab)
                    })
                });
            p.allow_transfers_here
                && !one
                && p.condition_in_range(percent)
                && p.primary_matches(&target.identifier, &target.tags)
        });
        if wanted && store.prefab_fits(&facts, def, inv) {
            return Some(inv);
        }
    }
    None
}

pub(super) fn put(world: &mut World, item: EntityId, inv: InvId) -> bool {
    with_world_inventories(world, |s, f| {
        s.put_auto(f, item, inv, None, None, PutOptions::default())
    })
    .unwrap_or(false)
}

impl Simulation {
    /// Stows loose items of a submarine that came from another one: crates
    /// into the cargo room, everything else where it belongs or into
    /// crates. False when the submarine has no room at all.
    pub fn stow_items(&mut self, sub: usize, items: &[EntityId]) -> bool {
        let mut subs = self.docked_to(sub);
        let players = self.player_subs();
        subs.retain(|s| players.contains(s));
        subs.push(sub);
        let world = self.world_mut();
        let Some((hull, hull_sub, at)) = cargo_hull(world, &subs) else {
            tracing::warn!("nowhere to put the items in the new submarine");
            return false;
        };
        let is_crate = |world: &World, id: EntityId| {
            world
                .resource::<EntityIndex>()
                .get(id)
                .is_some_and(|e| crate::sim::ai::items::has_tag(world, e, "crate"))
        };
        let (mut crates, rest): (Vec<EntityId>, Vec<EntityId>) =
            items.iter().partition(|id| is_crate(world, **id));
        for &c in &crates {
            let prefab = world
                .resource::<EntityIndex>()
                .get(c)
                .and_then(|e| world.get::<ItemRef>(e))
                .map(|r| r.prefab);
            if let Some(p) = prefab.and_then(|p| cargo_position(world, hull, p, hull_sub))
                && let Some(e) = world.resource::<EntityIndex>().get(c)
            {
                let o = crate::sim::weapons::sub_origin(world, hull_sub);
                center_rect(world, e, [p[0] - o[0], p[1] - o[1]]);
            }
            make_loose(world, c);
        }
        for id in rest {
            if home(world, id, &subs).is_some_and(|inv| put(world, id, inv)) {
                continue;
            }
            let point = SpawnPoint::Hull(hull, at);
            let mut created = Vec::new();
            let target = cargo_crate(world, id, hull_sub, point, &mut crates, &mut created);
            if !target.is_some_and(|inv| put(world, id, inv)) {
                make_loose(world, id);
            }
        }
        true
    }
}
