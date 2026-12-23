// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Picks the entities of a list that have a component. A level has thousands
//! of items and many steps of a tick concern a few of them. Asking the world
//! for the component of each looks its type up every time; entities of one
//! make share an archetype, which knows its components, so here the type is
//! looked up once and each entity costs a comparison.

use bevy_ecs::archetype::ArchetypeId;
use bevy_ecs::prelude::{Component, Entity, World};

/// The entities of `list` that have `T`, in the order of the list.
pub fn having<'w, T: Component>(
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
