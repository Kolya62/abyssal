// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Per-item interaction data built at load, the ladder list and the
//! runtime state of controllers.
//! Rules: `docs/specs/interaction.md` §1.2, §1.3, §8.1, §9.1.

use abyssal_core::collections::HashSet;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::interaction::{ComponentInteraction, ComponentRole, InteractionDef};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::sim::EntityIndex;
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::{EntityId, EntityKind};

/// Whether a character fits into machines (`iscontainable`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Containable(pub bool);

/// Runtime state of one `Controller` component (§9.1 "Runtime").
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerUse {
    /// Component index.
    pub component: usize,
    /// Index of its signal part in the item's [`LogicParts`].
    pub logic: Option<usize>,
    /// The user.
    pub user: Option<Entity>,
    /// The user stands where the controller wants it.
    pub user_in_position: bool,
    /// Target rotation (rad), sent on `position_out` one call later.
    pub target_rotation: f32,
    /// Game time of the last use (s).
    pub last_use: Option<f64>,
    /// Re-check timer of the user's reach (§9.4 step 4).
    pub recheck: f32,
    /// The focus target of the last secondary use.
    pub focus_target: Option<Entity>,
    /// Where a user that sticks to the item came from (world px), and how
    /// far it is on its way in (0…1; §9.4 step 6).
    pub way_in: ([f32; 2], f32),
    /// The user's selection becomes this item at the next update (§9.4
    /// step 3).
    pub select_again: bool,
    /// The item made for the user in the first container (§9.4 step 5).
    pub spawned: Option<EntityId>,
}

/// Interaction data of an item (prefab data with the instance's
/// overrides).
#[derive(Component, Debug, Clone)]
pub struct ItemInteract {
    /// Prefab index.
    pub prefab: usize,
    /// The prefab's item-level data.
    pub def: Arc<InteractionDef>,
    /// Component data with the instance's overrides, in component order.
    pub components: Vec<ComponentInteraction>,
    /// Instance scale.
    pub scale: f32,
    /// Instance flips.
    pub flipped: [bool; 2],
    /// Hidden in game.
    pub hidden: bool,
    /// `NonInteractable` (and the controller's flip rule, §9.1).
    pub non_interactable: bool,
    /// `NonPlayerTeamInteractable`.
    pub non_player_team_interactable: bool,
    /// `DisplaySideBySideWhenLinked`.
    pub display_side_by_side: bool,
    /// Linked entities.
    pub links: Vec<Entity>,
    /// An attachable holdable attached to a wall.
    pub attached: bool,
    /// Controllers' runtime state.
    pub controllers: Vec<ControllerUse>,
    /// A turret's barrel pivot (`barrelpos`, unscaled px from the rect's
    /// top-left; camera and aiming of controllers, §9.5).
    pub barrel: Option<[f32; 2]>,
}

impl ItemInteract {
    /// A ladder.
    pub fn is_ladder(&self) -> bool {
        self.def.is_ladder()
    }

    /// A secondary item (§1.1).
    pub fn is_secondary(&self) -> bool {
        self.def.is_secondary_item()
    }

    /// Runtime state of the controller component `k`.
    pub fn controller(&self, k: usize) -> Option<&ControllerUse> {
        self.controllers.iter().find(|c| c.component == k)
    }

    /// Mutable runtime state of the controller component `k`.
    pub fn controller_mut(&mut self, k: usize) -> Option<&mut ControllerUse> {
        self.controllers.iter_mut().find(|c| c.component == k)
    }

    /// The first controller component's index.
    pub fn first_controller(&self) -> Option<usize> {
        self.components
            .iter()
            .position(|c| c.role == ComponentRole::Controller)
    }
}

/// Ladders in creation order (§8.1: the global ladder list).
#[derive(Resource, Debug, Default, Clone)]
pub struct Ladders(pub Vec<Entity>);

/// The runtime state of an item's controllers, none of them in use.
fn controllers(
    components: &[ComponentInteraction],
    logic: Option<&LogicParts>,
) -> Vec<ControllerUse> {
    components
        .iter()
        .enumerate()
        .filter(|(_, c)| c.role == ComponentRole::Controller)
        .map(|(k, _)| ControllerUse {
            component: k,
            logic: logic.and_then(|p| {
                p.0.iter()
                    .position(|s| s.component == k && matches!(s.kind, Logic::Controller(_)))
            }),
            user: None,
            user_in_position: false,
            target_rotation: 0.0,
            last_use: None,
            recheck: 0.0,
            focus_target: None,
            way_in: ([0.0; 2], 0.0),
            select_again: false,
            spawned: None,
        })
        .collect()
}

/// Makes the controllers of an item created during the round usable, once
/// its item-loop parts exist.
pub(crate) fn item_created(world: &mut World, e: Entity) {
    let Some(list) = world
        .get::<ItemInteract>(e)
        .map(|ii| controllers(&ii.components, world.get::<LogicParts>(e)))
    else {
        return;
    };
    if let Some(mut ii) = world.get_mut::<ItemInteract>(e) {
        ii.controllers = list;
    }
}

/// Builds [`ItemInteract`] for every loaded item and the ladder list.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let defs: Vec<Arc<InteractionDef>> = prefabs
        .items
        .iter()
        .map(|p| Arc::new(p.interaction.clone()))
        .collect();
    let mut reported = HashSet::default();
    let mut ladders = Vec::new();
    for sub in &records.submarines {
        for e in &sub.entities {
            let EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(entity) = world.resource::<EntityIndex>().get(e.id) else {
                continue;
            };
            let Some(def) = defs.get(item.prefab) else {
                continue;
            };
            if !def.errors.is_empty() && reported.insert(item.prefab) {
                let name = &prefabs.items[item.prefab].identifier;
                for err in &def.errors {
                    tracing::warn!("item \"{name}\": {err}");
                }
            }
            let mut errors = Vec::new();
            let mut components = def.components.clone();
            for (k, c) in components.iter_mut().enumerate() {
                if let Some(Some(saved)) = item.components.get(k) {
                    c.apply_saved(saved, &mut errors);
                }
            }
            for err in &errors {
                tracing::warn!("item {}: {err}", e.id.0);
            }
            let controllers = controllers(&components, world.get::<LogicParts>(entity));
            // §9.1: a flipped controller item may become non-interactable.
            let flip_rule = def.first_controller().is_some_and(|c| {
                (c.non_interactable_when_flipped[0] && item.flipped[0])
                    || (c.non_interactable_when_flipped[1] && item.flipped[1])
            });
            let links = {
                let index = world.resource::<EntityIndex>();
                e.links.iter().filter_map(|id| index.get(*id)).collect()
            };
            if def.is_ladder() {
                ladders.push(entity);
            }
            world.entity_mut(entity).insert(ItemInteract {
                prefab: item.prefab,
                def: Arc::clone(def),
                components,
                scale: e.scale,
                flipped: item.flipped,
                hidden: e.hidden_in_game,
                non_interactable: item.non_interactable || flip_rule,
                non_player_team_interactable: item.non_player_team_interactable,
                display_side_by_side: item.display_side_by_side,
                links,
                attached: item.attached,
                controllers,
                barrel: prefabs.items[item.prefab]
                    .turret
                    .as_ref()
                    .map(|t| t.barrel_pos),
            });
        }
    }
    world.insert_resource(InteractionDefs(defs));
    world.insert_resource(Ladders(ladders));
}

/// Interaction data of every item prefab, by prefab index (items created
/// at runtime take theirs from here).
#[derive(Resource, Debug, Default, Clone)]
pub struct InteractionDefs(pub Vec<Arc<InteractionDef>>);
