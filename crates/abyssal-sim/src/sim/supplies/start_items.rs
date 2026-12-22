// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pass 1 of the round start: the start item set, each item put into the
//! first primary container of the sub, else into a cargo crate.
//!
//! Rules: docs/specs/initial-supplies.md §5.2 (algorithm), §5.3 (cargo
//! crates).

use abyssal_content::crew::find_start_item_set;
use abyssal_core::random::{range_f32, range_i32};
use bevy_ecs::prelude::{Entity, Resource, World};

use super::placement::{create, item_loaded, item_world_position, make_loose};
use super::{RoundStart, SupplyLibrary, entity, gid};
use crate::EntityId;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{
    EcsFacts, Facts, InvId, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition, ItemRef, LocalRect, SubIndex, Unsynced};

/// Waypoints of spawn type `Cargo`: (submarine, sub-local position), in
/// global waypoint order.
#[derive(Resource, Debug, Clone, Default)]
pub struct CargoPoints(pub Vec<(usize, [f32; 2])>);

impl CargoPoints {
    /// Collects the cargo waypoints of the loaded submarines.
    pub fn build(records: &crate::World) -> Self {
        let mut out = Vec::new();
        for (sub, s) in records.submarines.iter().enumerate() {
            for e in &s.entities {
                if let crate::EntityKind::WayPoint(w) = &e.kind {
                    let mut parts = w.spawn.split(',').map(str::trim).filter(|p| !p.is_empty());
                    let cargo = parts
                        .next()
                        .is_some_and(|p| p.eq_ignore_ascii_case("cargo"))
                        && parts.all(|p| p.eq_ignore_ascii_case("cargo"));
                    if cargo {
                        out.push((sub, [e.rect.x as f32 + 8.0, e.rect.y as f32 - 8.0]));
                    }
                }
            }
        }
        Self(out)
    }
}

/// Where the start items appear (§5.2 step 2).
#[derive(Debug, Clone, Copy)]
pub(super) enum SpawnPoint {
    /// A cargo waypoint inside a hull (world position).
    WayPoint([f32; 2]),
    /// A hull (entity, world centre).
    Hull(Entity, [f32; 2]),
}

impl SpawnPoint {
    fn position(self) -> [f32; 2] {
        match self {
            Self::WayPoint(p) | Self::Hull(_, p) => p,
        }
    }
}

fn origin(world: &World, sub: usize) -> [f32; 2] {
    crate::sim::weapons::sub_origin(world, sub)
}

/// Picks the spawn point on the unsynced stream.
fn spawn_point(world: &mut World, sub: usize) -> Option<SpawnPoint> {
    let points: Vec<[f32; 2]> = world
        .get_resource::<CargoPoints>()
        .map(|c| {
            c.0.iter()
                .filter(|(s, _)| *s == sub)
                .map(|(_, p)| *p)
                .collect()
        })
        .unwrap_or_default();
    if !points.is_empty() {
        let k = range_i32(
            &mut world.resource_mut::<Unsynced>().0,
            0,
            points.len() as i32,
        );
        let local = points[(k.max(0) as usize).min(points.len() - 1)];
        let o = origin(world, sub);
        let p = [o[0] + local[0], o[1] + local[1]];
        if crate::sim::effects::target::hull_at(world, p).is_some() {
            return Some(SpawnPoint::WayPoint(p));
        }
    }
    let hulls: Vec<Entity> = world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .copied()
        .filter(|&h| {
            world
                .get::<HullState>(h)
                .is_some_and(|s| s.sub == sub && !s.is_wet_room)
        })
        .collect();
    if hulls.is_empty() {
        return None;
    }
    let k = range_i32(
        &mut world.resource_mut::<Unsynced>().0,
        0,
        hulls.len() as i32,
    );
    let h = hulls[(k.max(0) as usize).min(hulls.len() - 1)];
    let rect = world.get::<HullState>(h)?.rect;
    let o = origin(world, sub);
    let c = rect.center();
    Some(SpawnPoint::Hull(h, [o[0] + c[0], o[1] + c[1]]))
}

/// §5.2: spawns the start item set into `sub`. Returns the created items
/// and crates in creation order.
pub(super) fn spawn_start_items(
    world: &mut World,
    sub: usize,
    start: &RoundStart,
) -> Vec<EntityId> {
    let sets = &start.start_item_sets;
    let set = match &start.start_item_set {
        Some(wanted) => find_start_item_set(sets, wanted).or_else(|| {
            tracing::warn!(
                "start item set \"{wanted}\" not found; using \"{}\"",
                start.default_start_item_set
            );
            find_start_item_set(sets, &start.default_start_item_set)
        }),
        None => find_start_item_set(sets, &start.default_start_item_set),
    };
    let Some(set) = set.cloned() else {
        tracing::error!(
            "default start item set \"{}\" not found; no start items",
            start.default_start_item_set
        );
        return Vec::new();
    };
    let Some(point) = spawn_point(world, sub) else {
        tracing::warn!("no cargo waypoint or dry hull in submarine {sub}; no start items");
        return Vec::new();
    };
    let position = point.position();
    let mut created: Vec<EntityId> = Vec::new();
    for entry in &set.entries {
        let Some(prefab) = world.resource::<SupplyLibrary>().find(&entry.identifier) else {
            tracing::warn!(
                "start item set \"{}\": item prefab \"{}\" not found",
                set.identifier,
                entry.identifier
            );
            continue;
        };
        if entry.multiplayer_only && start.mode.single_player {
            continue;
        }
        for _ in 0..super::placement::capped(entry.amount, &entry.identifier) {
            if let Some(e) = create(world, prefab, Some(sub), position)
                && let Some(id) = gid(world, e)
            {
                // Wi-Fi team = the sub's team: hook.
                created.push(id);
            }
        }
    }
    let mut crates: Vec<EntityId> = Vec::new();
    let mut out = created.clone();
    for &id in &created {
        // Server: entity spawn event (hook).
        item_loaded(world, id);
        let target = match primary_container(world, id, sub) {
            Some(inv) => Some(inv),
            None => cargo_crate(world, id, sub, point, &mut crates, &mut out),
        };
        let put = target.is_some_and(|inv| {
            with_world_inventories(world, |s, f| {
                s.put_auto(f, id, inv, None, None, PutOptions::default())
            })
            .unwrap_or(false)
        });
        if !put {
            make_loose(world, id);
        }
    }
    out
}

/// §5.2 step 4.3: the first container in item list order that the item's
/// preferences call primary.
fn primary_container(world: &World, item: EntityId, sub: usize) -> Option<InvId> {
    let store = world.resource::<Inventories>();
    let f = EcsFacts::new(world)?;
    let ie = entity(world, item)?;
    let prefab = world.get::<ItemRef>(ie)?.prefab;
    let preferred = world
        .resource::<SupplyLibrary>()
        .prefabs
        .get(prefab)?
        .preferred
        .clone();
    if preferred.is_empty() {
        return None;
    }
    let percent = {
        let c = world.get::<ItemCondition>(ie)?;
        if c.max > 0.0 {
            c.value / c.max * 100.0
        } else {
            0.0
        }
    };
    for &e in &world.resource::<EntityOrder>().items {
        if e == ie || world.get::<SubIndex>(e).map(|s| s.0) != Some(sub) {
            continue;
        }
        if world
            .get::<ItemInteract>(e)
            .is_some_and(|i| i.non_interactable || i.hidden)
        {
            continue;
        }
        if !world.get::<ItemCondition>(e).is_some_and(|c| c.value > 0.0) {
            continue;
        }
        let Some(id) = gid(world, e) else { continue };
        let Some(&inv) = store.owned_by(id).first() else {
            continue;
        };
        if store.parent(id).is_some() || !store.is_container(inv) {
            continue;
        }
        if store.container_find_slot(&f, item, inv).is_none()
            || !store.should_be_contained(&f, item, inv)
        {
            continue;
        }
        let Some(def) = f.def(id) else { continue };
        let primary = preferred.iter().any(|p| {
            p.condition_in_range(percent) && p.primary_matches(&def.identifier, f.tags(id))
        });
        if primary {
            return Some(inv);
        }
    }
    None
}

/// §5.3: the cargo crate for an item, reused or created. Created crates are
/// appended to `out`.
pub(super) fn cargo_crate(
    world: &mut World,
    item: EntityId,
    sub: usize,
    point: SpawnPoint,
    crates: &mut Vec<EntityId>,
    out: &mut Vec<EntityId>,
) -> Option<InvId> {
    let ie = entity(world, item)?;
    let prefab = world.get::<ItemRef>(ie)?.prefab;
    let cargo = world
        .resource::<SupplyLibrary>()
        .prefabs
        .get(prefab)?
        .cargo_container
        .clone();
    if cargo.is_empty() {
        return None;
    }
    let def = world.resource::<InventoryDefs>().0.get(prefab)?.clone();
    // 1. Reuse a crate of this pass.
    for &c in crates.iter() {
        let Some(ce) = entity(world, c) else { continue };
        let named = world
            .get::<ItemRef>(ce)
            .and_then(|r| world.resource::<SupplyLibrary>().prefabs.get(r.prefab))
            .is_some_and(|p| {
                p.identifier.eq_ignore_ascii_case(&cargo)
                    || p.tags.iter().any(|t| t.eq_ignore_ascii_case(&cargo))
            });
        if !named {
            continue;
        }
        let store = world.resource::<Inventories>();
        let Some(&inv) = store.owned_by(c).first() else {
            continue;
        };
        let fits = EcsFacts::new(world).is_some_and(|f| store.prefab_fits(&f, &def, inv));
        if fits {
            return Some(inv);
        }
    }
    // 2. The crate prefab: identifier, else tag, in prefab order.
    let crate_prefab = world
        .resource::<SupplyLibrary>()
        .prefabs
        .iter()
        .position(|p| {
            p.identifier.eq_ignore_ascii_case(&cargo)
                || p.tags.iter().any(|t| t.eq_ignore_ascii_case(&cargo))
        });
    let Some(crate_prefab) = crate_prefab else {
        tracing::warn!("cargo container \"{cargo}\" not found");
        return None;
    };
    // 3. Create it at the cargo position of the hull, else the waypoint.
    let position = match point {
        SpawnPoint::WayPoint(p) => p,
        SpawnPoint::Hull(h, _) => cargo_position(world, h, crate_prefab, sub)?,
    };
    let ce = create(world, crate_prefab, Some(sub), position)?;
    let c = gid(world, ce)?;
    out.push(c);
    item_loaded(world, c);
    // 4. A crate without a container stays as it is; one that cannot hold
    // the prefab is removed.
    let Some(inv) = world.resource::<Inventories>().owned_by(c).first().copied() else {
        make_loose(world, c);
        return None;
    };
    if !world
        .resource::<Inventories>()
        .prefab_can_be_contained(&def, inv)
    {
        out.retain(|&x| x != c);
        crate::sim::weapons::spawn::remove_item(world, ce);
        return None;
    }
    crates.push(c);
    // 5. In a hull: onto the first cargo shelf there that takes it.
    let shelved = match point {
        SpawnPoint::Hull(h, _) => shelve(world, c, h),
        SpawnPoint::WayPoint(_) => false,
    };
    if !shelved {
        make_loose(world, c);
    }
    Some(inv)
}

/// The cargo position of a hull (§5.3 step 3): a random X 20 units inside
/// the walls (unsynced), on the floor, raised by half the crate's height.
pub(super) fn cargo_position(
    world: &mut World,
    hull: Entity,
    crate_prefab: usize,
    sub: usize,
) -> Option<[f32; 2]> {
    let rect = world.get::<HullState>(hull)?.rect;
    let left = rect.x as f32;
    let right = (rect.x + rect.w) as f32;
    let x = if rect.w > 40 {
        range_f32(
            &mut world.resource_mut::<Unsynced>().0,
            left + 20.0,
            right - 20.0,
        )
    } else {
        rect.center()[0]
    };
    let half = world
        .resource::<SupplyLibrary>()
        .prefabs
        .get(crate_prefab)?
        .sprite_height
        / 2.0;
    let o = origin(world, sub);
    // Where a floor structure is higher than the hull's bottom, the item
    // stands on that.
    let bottom = rect.bottom() as f32;
    let middle = rect.y as f32 - (rect.h / 2) as f32;
    let floor = {
        let spaces = crate::sim::interaction::reach::Spaces::capture(world);
        let point = |y: f32| spaces.to_solver([o[0] + x, o[1] + y], Some(sub));
        crate::sim::interaction::reach::ray(world, point(middle), point(bottom))
            .map_or(bottom, |hit| middle + (bottom - middle) * hit.fraction)
    };
    Some([o[0] + x, o[1] + floor.max(bottom) + half])
}

/// Puts a crate on the first item in the hull tagged `cargocontainer` (not
/// `disallowcargo`, interactable, visible) whose container takes it.
fn shelve(world: &mut World, crate_item: EntityId, hull: Entity) -> bool {
    let candidates: Vec<InvId> = {
        let Some(f) = EcsFacts::new(world) else {
            return false;
        };
        let store = world.resource::<Inventories>();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter(|&&e| {
                !world
                    .get::<ItemInteract>(e)
                    .is_some_and(|i| i.non_interactable || i.hidden)
                    && world.get::<LocalRect>(e).is_some()
                    && crate::sim::effects::target::hull_at(world, item_world_position(world, e))
                        == Some(hull)
            })
            .filter_map(|&e| {
                let id = gid(world, e)?;
                let tags = f.tags(id);
                let tagged = tags
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case("cargocontainer"))
                    && !tags.iter().any(|t| t.eq_ignore_ascii_case("disallowcargo"));
                if !tagged || id == crate_item {
                    return None;
                }
                store.owned_by(id).first().copied()
            })
            .collect()
    };
    candidates.into_iter().any(|inv| {
        with_world_inventories(world, |s, f| {
            s.put_auto(f, crate_item, inv, None, None, PutOptions::default())
        })
        .unwrap_or(false)
    })
}
