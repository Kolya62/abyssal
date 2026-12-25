// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items and characters that appear and disappear during a multiplayer round: describing them for
//! the clients, and creating them there with the server's ids.
//!
//! Rules: `docs/specs/net-client-simulation.md` §2.

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::{CharacterInfo, Team};
use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::ai::theft::Illegitimate;
use crate::sim::characters::SpawnError;
use crate::sim::components::{ItemRef, Physics, SubIndex};
use crate::sim::fabricators::run::ItemQuality;
use crate::sim::info::idcard::IdCard;
use crate::sim::inventory::{Placements, PutOptions};
use crate::sim::items::RuntimePrefabs;
use crate::sim::walls::Ids;
use crate::sim::weapons::spawn::{create_item, lay_down, remove_item};
use crate::sim::weapons::{entity_of, item_world_position, own_body_pose, sub_origin};
use crate::sim::{Simulation, creatures};

/// Where a new item is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NetPlace {
    /// Loose: the position (px, in the submarine's frame if there is one), the angle (rad) and the
    /// submarine.
    World {
        /// Where.
        position: [f32; 2],
        /// Its angle.
        rotation: f32,
        /// The submarine's index.
        sub: Option<usize>,
    },
    /// In an inventory.
    Inventory {
        /// The item or character it belongs to.
        owner: EntityId,
        /// The container component of an item.
        component: usize,
        /// The slot.
        slot: Option<usize>,
    },
}

/// An item as both sides must know it when it appears.
#[derive(Debug, Clone)]
pub struct NetItem {
    /// The entity id.
    pub id: EntityId,
    /// The prefab.
    pub prefab: usize,
    /// Where it is.
    pub place: NetPlace,
    /// Its quality, 0 to 3.
    pub quality: i32,
    /// Taking it is not theft.
    pub allow_stealing: bool,
    /// Its tags, if they are not the prefab's.
    pub tags: Option<Vec<String>>,
    /// Whose card it is.
    pub card: Option<IdCard>,
}

/// A character as both sides must know it when it appears.
#[derive(Debug, Clone)]
pub struct NetCharacter {
    /// The entity id.
    pub id: EntityId,
    /// The species.
    pub species: String,
    /// The seed its variant is drawn with.
    pub seed: String,
    /// Where (world px).
    pub position: [f32; 2],
    /// Its team.
    pub team: Team,
    /// The person, if it is one.
    pub info: Option<CharacterInfo>,
}

fn prefab_tags(world: &World, prefab: usize) -> Vec<String> {
    world
        .get_resource::<RuntimePrefabs>()
        .and_then(|p| p.0.get(prefab))
        .map(|p| p.tags.clone())
        .unwrap_or_default()
}

/// Which of an item's containers the component `component` is.
pub(super) fn container_number(world: &World, item: EntityId, component: usize) -> Option<usize> {
    let e = entity_of(world, item)?;
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    let components = &prefabs.0.get(prefab)?.components;
    let is_container = |i: usize| components[i].name.eq_ignore_ascii_case("itemcontainer");
    (component < components.len() && is_container(component))
        .then(|| (0..component).filter(|&i| is_container(i)).count())
}

/// The component that is an item's container number `number`.
pub(super) fn container_component(world: &World, item: EntityId, number: usize) -> Option<usize> {
    let e = entity_of(world, item)?;
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    prefabs
        .0
        .get(prefab)?
        .components
        .iter()
        .enumerate()
        .filter(|(_, c)| c.name.eq_ignore_ascii_case("itemcontainer"))
        .nth(number)
        .map(|(i, _)| i)
}

fn same_tags(a: &[String], b: &[String]) -> bool {
    let within = |x: &[String], y: &[String]| {
        x.iter()
            .all(|t| y.iter().any(|u| u.eq_ignore_ascii_case(t)))
    };
    within(a, b) && within(b, a)
}

impl Simulation {
    /// Describes an item for the clients; `None` if there is none with this id.
    #[must_use]
    pub fn net_item(&self, id: EntityId) -> Option<NetItem> {
        let world = self.world();
        let e = entity_of(world, id)?;
        let prefab = world.get::<ItemRef>(e)?.prefab;
        let store = self.inventories()?;
        let inside = store.parent(id).and_then(|inv| {
            let inventory = store.get(inv)?;
            let owner = inventory
                .owner_item()
                .or_else(|| inventory.owner_character())?;
            let component = inventory
                .container()
                .map_or(Some(0), |c| container_component(world, owner, c.index))?;
            Some(NetPlace::Inventory {
                owner,
                component,
                slot: inventory.find(id),
            })
        });
        let place = inside.unwrap_or_else(|| {
            let sub = world.get::<SubIndex>(e).map(|s| s.0);
            let origin = sub.map_or([0.0; 2], |s| sub_origin(world, s));
            let at = item_world_position(world, e);
            NetPlace::World {
                position: [at[0] - origin[0], at[1] - origin[1]],
                rotation: own_body_pose(world, e).map_or(0.0, |(_, angle)| angle),
                sub,
            }
        });
        let tags = world
            .get_resource::<Placements>()
            .and_then(|p| p.0.get(&id))
            .map(|p| p.tags.clone())
            .filter(|tags| !same_tags(tags, &prefab_tags(world, prefab)));
        Some(NetItem {
            id,
            prefab,
            place,
            quality: world.get::<ItemQuality>(e).map_or(0, |q| q.0),
            allow_stealing: !self.item_illegitimate(id),
            tags,
            card: world.get::<IdCard>(e).cloned(),
        })
    }

    /// Creates an item the server has announced. Whatever has its id here goes first: the server
    /// has given the id away again.
    pub fn net_spawn_item(&mut self, item: &NetItem) -> bool {
        self.as_told(|sim| sim.spawn_told_item(item))
    }

    fn spawn_told_item(&mut self, item: &NetItem) -> bool {
        self.clear_id(item.id);
        let world = self.world_mut();
        let (sub, position) = match item.place {
            NetPlace::World { position, sub, .. } => {
                let origin = sub.map_or([0.0; 2], |s| sub_origin(world, s));
                (sub, [position[0] + origin[0], position[1] + origin[1]])
            }
            NetPlace::Inventory { .. } => (None, [0.0; 2]),
        };
        world.resource_mut::<Ids>().0.give(Some(item.id));
        let made = create_item(world, item.prefab, sub, position);
        world.resource_mut::<Ids>().0.give(None);
        let Some(e) = made else {
            tracing::warn!("the server's item {} cannot be created", item.id.0);
            return false;
        };
        if item.quality > 0 {
            crate::sim::supplies::placement::set_quality(world, e, item.prefab, item.quality);
        }
        if !item.allow_stealing
            && let Some(mut list) = world.get_resource_mut::<Illegitimate>()
        {
            list.0.insert(item.id);
        }
        if let Some(tags) = &item.tags
            && let Some(mut placements) = world.get_resource_mut::<Placements>()
            && let Some(p) = placements.0.get_mut(&item.id)
        {
            p.tags.clone_from(tags);
        }
        if let Some(card) = &item.card
            && let Some(mut own) = world.get_mut::<IdCard>(e)
        {
            let description = std::mem::take(&mut own.description);
            *own = card.clone();
            own.description = description;
        }
        match item.place {
            NetPlace::World { rotation, .. } => {
                lay_down(world, e, item.id, position, sub);
                let mut physics = world.resource_mut::<Physics>();
                if let Some(body) = physics.0.body(item.id) {
                    let solver = physics.0.solver_mut();
                    if let Some(at) = solver.body(body).map(|b| b.position()) {
                        let _known = solver.set_transform(body, at, rotation);
                    }
                }
                true
            }
            NetPlace::Inventory {
                owner,
                component,
                slot,
            } => {
                let put = self.put_told(item.id, owner, component, slot);
                if !put {
                    // The contents of the inventory follow on their own.
                    tracing::debug!(
                        "the server's item {} does not fit into {} yet",
                        item.id.0,
                        owner.0
                    );
                }
                put
            }
        }
    }

    fn put_told(
        &mut self,
        item: EntityId,
        owner: EntityId,
        component: usize,
        slot: Option<usize>,
    ) -> bool {
        let Some(inv) = self.net_inventory(owner, component) else {
            return false;
        };
        let options = PutOptions {
            ignore_condition: true,
            allow_replace_limb: true,
            ..PutOptions::plain(None)
        };
        match slot {
            Some(slot) => {
                self.put_item_at(inv, slot, item, options) || self.net_force_slot(inv, slot, item)
            }
            None => self
                .with_inventories(|s, f| s.put_auto(f, item, inv, None, None, options))
                .unwrap_or(false),
        }
    }

    /// Describes a character for the clients.
    #[must_use]
    pub fn net_character(&self, id: EntityId) -> Option<NetCharacter> {
        let e = entity_of(self.world(), id)?;
        let (ch, _) = self.character(id)?;
        let position = self.npc_position(id)?;
        Some(NetCharacter {
            id,
            species: ch.species.clone(),
            seed: self.creature_seed(id).unwrap_or_default(),
            position,
            team: crate::sim::info::team_of(self.world(), e),
            info: self.character_info(id).cloned(),
        })
    }

    /// Creates a character the server has announced. Its belongings come on their own.
    pub fn net_spawn_character(
        &mut self,
        prefabs: &Arc<CharacterPrefabs>,
        character: &NetCharacter,
    ) -> Result<(), SpawnError> {
        self.as_told(|sim| {
            sim.clear_id(character.id);
            let world = sim.world_mut();
            world.resource_mut::<Ids>().0.give(Some(character.id));
            let made = creatures::spawn_bare(
                world,
                prefabs,
                &character.species,
                character.position,
                &character.seed,
            );
            world.resource_mut::<Ids>().0.give(None);
            made?;
            if let Some(info) = &character.info {
                sim.set_character_info(character.id, info.clone());
            }
            sim.set_character_team(character.id, character.team);
            Ok(())
        })
    }

    /// Removes an entity because the server has.
    pub fn net_remove(&mut self, id: EntityId) -> bool {
        self.as_told(|sim| sim.clear_id(id))
    }

    /// Makes an id free: whatever has it is removed.
    fn clear_id(&mut self, id: EntityId) -> bool {
        self.net_set_objective(id, None);
        let world = self.world_mut();
        let Some(e): Option<Entity> = entity_of(world, id) else {
            return false;
        };
        if world.get::<ItemRef>(e).is_some() {
            remove_item(world, e);
            return true;
        }
        self.remove_character(id)
    }
}
