// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Picks the entities of a list that have a component. A level has thousands
//! of items and many steps of a tick concern a few of them. Asking the world
//! for the component of each looks its type up every time; entities of one
//! make share an archetype, which knows its components, so here the type is
//! looked up once and each entity costs a comparison.
//!
//! For the kinds of items that many steps ask for, [`ItemKinds`] keeps the
//! answers from the start of a tick; they hold while the list of items does.

use bevy_ecs::archetype::ArchetypeId;
use bevy_ecs::change_detection::Tick;
use bevy_ecs::component::ComponentId;
use bevy_ecs::prelude::{Component, DetectChanges, Entity, Resource, World};

use super::EntityOrder;

/// Items by component, for the components an item has from its first moment
/// to its last ([`refresh`] names them).
#[derive(Resource, Debug, Default)]
pub struct ItemKinds {
    version: Option<Version>,
    lists: Vec<(ComponentId, Vec<Entity>)>,
}

/// The list of items at one moment: when it changed, its length and its
/// newest item (between two ticks the tick of a change stands still).
type Version = (Tick, usize, Option<Entity>);

fn version(world: &World) -> Option<Version> {
    let order = world.get_resource_ref::<EntityOrder>()?;
    Some((
        order.last_changed(),
        order.items.len(),
        order.items.last().copied(),
    ))
}

/// Sorts the items again if there are others than at the last call.
pub(crate) fn refresh(world: &mut World) {
    let now = version(world);
    if now.is_none()
        || world
            .get_resource::<ItemKinds>()
            .is_some_and(|k| k.version == now)
    {
        return;
    }
    let kinds = [
        world.component_id::<super::doors::DoorState>(),
        world.component_id::<super::weapons::Weapon>(),
        world.component_id::<super::weapons::guide::HasLine>(),
        world.component_id::<super::weapons::guide::TurretOrCharged>(),
        world.component_id::<super::repair::ItemRepair>(),
        world.component_id::<super::wiring::WireState>(),
        world.component_id::<super::wiring::PanelState>(),
        world.component_id::<super::misc_items::MiscParts>(),
        world.component_id::<super::ropes::Rope>(),
        world.component_id::<super::lights::ItemLights>(),
        world.component_id::<super::interaction::ItemInteract>(),
        world.component_id::<super::machines::PumpState>(),
        world.component_id::<super::machines::ReactorState>(),
        world.component_id::<super::machines::EngineState>(),
        world.component_id::<super::machines::SteeringState>(),
        world.component_id::<super::machines::OxygenGeneratorState>(),
        world.component_id::<super::gardening::Planter>(),
    ];
    let mut lists: Vec<(ComponentId, Vec<Entity>)> = kinds
        .into_iter()
        .flatten()
        .map(|c| (c, Vec::new()))
        .collect();
    let mut last: Option<(ArchetypeId, u32)> = None;
    for &e in &world.resource::<EntityOrder>().items {
        let Ok(entity) = world.get_entity(e) else {
            continue;
        };
        let archetype = entity.archetype();
        let has = match last {
            Some((id, has)) if id == archetype.id() => has,
            _ => lists.iter().enumerate().fold(0, |has, (k, (c, _))| {
                has | u32::from(archetype.contains(*c)) << k
            }),
        };
        last = Some((archetype.id(), has));
        let mut left = has;
        while left != 0 {
            lists[left.trailing_zeros() as usize].1.push(e);
            left &= left - 1;
        }
    }
    world.insert_resource(ItemKinds {
        version: now,
        lists,
    });
}

/// The kept answer for `component`, if `list` is the list of items and is as
/// it was.
fn kept<'w>(world: &'w World, list: &[Entity], component: ComponentId) -> Option<&'w [Entity]> {
    let kinds = world.get_resource::<ItemKinds>()?;
    let (_, found) = kinds.lists.iter().find(|(c, _)| *c == component)?;
    let items = &world.get_resource::<EntityOrder>()?.items;
    let same = std::ptr::eq(items.as_slice(), list) && kinds.version == version(world);
    same.then_some(found)
}

/// The entities of `list` that have `T`, in the order of the list.
pub fn having<'w, T: Component>(
    world: &'w World,
    list: &'w [Entity],
) -> impl Iterator<Item = Entity> + 'w {
    let component = world.component_id::<T>();
    let kept = component.and_then(|c| kept(world, list, c));
    debug_assert!(
        kept.is_none_or(|k| k.iter().copied().eq(look::<T>(world, list))),
        "the kept items with {} differ",
        std::any::type_name::<T>()
    );
    // Despawned ones may still be on the list.
    let kept = kept.map(|k| k.iter().copied().filter(|&e| world.get_entity(e).is_ok()));
    let looked = kept.is_none().then(|| look::<T>(world, list));
    kept.into_iter()
        .flatten()
        .chain(looked.into_iter().flatten())
}

/// Asks every entity of `list`.
fn look<'w, T: Component>(
    world: &'w World,
    list: &'w [Entity],
) -> impl Iterator<Item = Entity> + 'w {
    let component = world.component_id::<T>();
    let mut last: Option<(ArchetypeId, bool)> = None;
    list.iter().copied().filter(move |&e| {
        let (Some(component), Ok(entity)) = (component, world.get_entity(e)) else {
            return false;
        };
        let archetype = entity.archetype();
        match last {
            Some((id, has)) if id == archetype.id() => has,
            _ => {
                let has = archetype.contains(component);
                last = Some((archetype.id(), has));
                has
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component)]
    struct A;
    #[derive(Component)]
    struct B;
    #[derive(Component)]
    struct Never;

    /// Doors found by the kept list, also after items came and went.
    #[test]
    fn kept_items_are_those_with_the_component() {
        use crate::sim::repair::ItemRepair;
        let mut w = World::new();
        let repair = || ItemRepair { units: Vec::new() };
        let items = vec![
            w.spawn(repair()).id(),
            w.spawn(A).id(),
            w.spawn((A, repair())).id(),
        ];
        let expect = [items[0], items[2]];
        w.insert_resource(EntityOrder {
            items,
            ..Default::default()
        });
        let found = |w: &World| -> Vec<Entity> {
            having::<ItemRepair>(w, &w.resource::<EntityOrder>().items).collect()
        };
        assert_eq!(found(&w), expect, "without a kept list");
        refresh(&mut w);
        let id = w.component_id::<ItemRepair>().unwrap();
        let is_kept = |w: &World| kept(w, &w.resource::<EntityOrder>().items, id).is_some();
        assert!(is_kept(&w));
        assert_eq!(found(&w), expect);
        // Another one comes: the kept list no longer counts.
        let late = w.spawn(repair()).id();
        w.resource_mut::<EntityOrder>().items.push(late);
        assert!(!is_kept(&w));
        assert_eq!(found(&w), [expect[0], expect[1], late]);
        refresh(&mut w);
        assert!(is_kept(&w));
        assert_eq!(found(&w), [expect[0], expect[1], late]);
        // Another list of the same items is asked one by one.
        let copy = w.resource::<EntityOrder>().items.clone();
        assert!(kept(&w, &copy, id).is_none());
    }

    #[test]
    fn the_list_keeps_its_order() {
        let mut w = World::new();
        let a = w.spawn(A).id();
        let both = w.spawn((A, B)).id();
        let b = w.spawn(B).id();
        let late = w.spawn(B).id();
        w.entity_mut(late).insert(A);
        let gone = w.spawn(A).id();
        w.despawn(gone);
        let list = [late, b, gone, both, a, a];
        let picked: Vec<Entity> = having::<A>(&w, &list).collect();
        assert_eq!(picked, [late, both, a, a]);
        assert_eq!(having::<Never>(&w, &list).count(), 0);
    }
}
