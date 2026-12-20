// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The [`Simulation`] side of interaction: inputs of the controlled
//! character, a read-only view for the client, and entry points for AI,
//! tests and debug tools.

use std::sync::Arc;

use bevy_ecs::prelude::Entity;

use super::act::{self, Force};
use super::data::{InteractionDefs, ItemInteract};
use super::geometry::WRect;
use super::reach::{self, Spaces};
use super::{InteractionEvent, InteractionEvents, InteractionInput, Interactor, ladders};
use crate::sim::characters::{Character, LadderGrip};
use crate::sim::inventory::{InventoryDefs, Placement, Placements};
use crate::sim::walls::Ids;
use crate::sim::{
    EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, LocalRect, Simulation, SubIndex,
};
use crate::{EntityId, Rect};

/// What the client needs to know about a character's interaction state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InteractionView {
    /// The item under the cursor (highlight).
    pub focused_item: Option<EntityId>,
    /// Its rect (world px: left, top, width, height).
    pub focused_rect: Option<[f32; 4]>,
    /// The character under the cursor.
    pub focused_character: Option<EntityId>,
    /// The selected item (its interface is a hook, §14).
    pub selected: Option<EntityId>,
    /// The selected secondary item.
    pub secondary: Option<EntityId>,
    /// The selected character.
    pub selected_character: Option<EntityId>,
    /// The ladder found by the auto-grab scan (highlight).
    pub ladder_candidate: Option<EntityId>,
    /// The timed pick: item and progress 0…1 (progress bar hook).
    pub picking: Option<(EntityId, f32)>,
    /// The entity the camera follows (a controller's focus target).
    pub view_target: Option<EntityId>,
    /// Camera hook: target position (world px) and offset amount (px).
    pub camera: Option<([f32; 2], f32)>,
}

impl Simulation {
    fn char_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        self.world().get::<Character>(e).is_some().then_some(e)
    }

    fn item_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        self.world().get::<ItemInteract>(e).is_some().then_some(e)
    }

    fn game_id(&self, e: Entity) -> Option<EntityId> {
        self.world().get::<GameId>(e).map(|g| g.0)
    }

    /// Sets the controlled character's interaction inputs for the next
    /// tick (`interaction.md` §2). Hits count for one tick; the character
    /// must also have a movement input (it is the controlled one) for the
    /// interaction update to run.
    pub fn set_interaction_input(&mut self, id: EntityId, input: InteractionInput) -> bool {
        let Some(e) = self.char_entity(id) else {
            return false;
        };
        let Some(mut st) = self.world_mut().get_mut::<Interactor>(e) else {
            return false;
        };
        st.input = input;
        true
    }

    /// The interaction state of a character.
    pub fn interaction(&self, id: EntityId) -> Option<InteractionView> {
        let e = self.char_entity(id)?;
        let st = self.world().get::<Interactor>(e)?;
        let gid = |e: Option<Entity>| e.and_then(|e| self.game_id(e));
        let spaces = Spaces::capture(self.world());
        let focused_rect = st
            .focused_item
            .and_then(|i| reach::item_geo(self.world(), i, &spaces))
            .map(|g| [g.rect.left, g.rect.top, g.rect.width, g.rect.height]);
        Some(InteractionView {
            focused_item: gid(st.focused_item),
            focused_rect,
            focused_character: gid(st.focused_character),
            selected: gid(st.selected),
            secondary: gid(st.secondary),
            selected_character: gid(st.selected_character),
            ladder_candidate: gid(st.ladder_candidate),
            picking: st
                .picking
                .and_then(|p| Some((self.game_id(p.item)?, p.progress()))),
            view_target: gid(st.view_target),
            camera: st.camera.map(|c| (c.position, c.offset)),
        })
    }

    /// `TryInteract` for AI, network corrections and tests (§6): with
    /// `force` the select or use key counts as hit.
    pub fn try_interact(&mut self, character: EntityId, item: EntityId, force: Force) -> bool {
        let (Some(c), Some(i)) = (self.char_entity(character), self.item_entity(item)) else {
            return false;
        };
        act::try_interact(self.world_mut(), c, i, force)
    }

    /// Sets (or clears) the selected item directly (debug and AI).
    pub fn select_item(&mut self, character: EntityId, item: Option<EntityId>) -> bool {
        let Some(c) = self.char_entity(character) else {
            return false;
        };
        let i = match item {
            Some(id) => match self.item_entity(id) {
                Some(i) => Some(i),
                None => return false,
            },
            None => None,
        };
        act::set_selected(self.world_mut(), c, i);
        true
    }

    /// Can the character interact with the item (§3.4)? The distance when
    /// it can.
    pub fn can_interact_with(&self, character: EntityId, item: EntityId) -> Option<f32> {
        let c = self.char_entity(character)?;
        let i = self.item_entity(item)?;
        let spaces = Spaces::capture(self.world());
        let who = reach::who(self.world(), c, &spaces)?;
        reach::can_interact_with(self.world(), &who, i, &spaces, true)
    }

    /// The ladder grip a character would climb on `ladder` (§8.4).
    pub fn ladder_grip(&self, character: EntityId, ladder: EntityId) -> Option<LadderGrip> {
        let c = self.char_entity(character)?;
        let l = self.item_entity(ladder)?;
        let spaces = Spaces::capture(self.world());
        let who = reach::who(self.world(), c, &spaces)?;
        ladders::grip(self.world(), &who, l, &spaces)
    }

    /// An item's rect and transformed triggers in world px (left, top,
    /// width, height).
    pub fn item_interaction_rects(&self, item: EntityId) -> Option<([f32; 4], Vec<[f32; 4]>)> {
        let i = self.item_entity(item)?;
        let spaces = Spaces::capture(self.world());
        let g = reach::item_geo(self.world(), i, &spaces)?;
        let r = |w: &WRect| [w.left, w.top, w.width, w.height];
        Some((r(&g.rect), g.triggers.iter().map(r).collect()))
    }

    /// The interaction events not yet taken.
    pub fn take_interaction_events(&mut self) -> Vec<InteractionEvent> {
        self.world_mut()
            .get_resource_mut::<InteractionEvents>()
            .map(|mut e| std::mem::take(&mut e.pending))
            .unwrap_or_default()
    }

    /// Creates an item of the prefab `identifier` directly in a character's
    /// inventory (equipment, tests, debug tools): an entity with condition,
    /// inventory and interaction data, no body and no component state yet
    /// (full entity spawning belongs to the entity spawner). `None` when the
    /// prefab is unknown or the inventory cannot take it.
    pub fn spawn_item_in_inventory(
        &mut self,
        character: EntityId,
        identifier: &str,
    ) -> Option<EntityId> {
        let c = self.char_entity(character)?;
        let (prefab, max, tags) = {
            let defs = self.world().get_resource::<InventoryDefs>()?;
            let (p, d) = defs
                .0
                .iter()
                .enumerate()
                .find(|(_, d)| d.identifier.eq_ignore_ascii_case(identifier))?;
            (p, d.max_condition, d.tags.clone())
        };
        let def = self
            .world()
            .get_resource::<InteractionDefs>()?
            .0
            .get(prefab)
            .cloned()?;
        let sub = self
            .world()
            .get::<crate::sim::characters::Ragdoll>(c)
            .and_then(|r| r.sub);
        let id = self
            .world_mut()
            .resource_mut::<Ids>()
            .0
            .take_first_free(1)
            .ok()?;
        let world = self.world_mut();
        let mut spawned = world.spawn((
            GameId(id),
            LocalRect(Rect {
                x: 0,
                y: 0,
                w: 1,
                h: 1,
            }),
            ItemRef { prefab },
            ItemCondition { value: max, max },
            ItemInteract {
                prefab,
                components: def.components.clone(),
                def: Arc::clone(&def),
                scale: 1.0,
                flipped: [false; 2],
                hidden: false,
                non_interactable: false,
                non_player_team_interactable: false,
                display_side_by_side: false,
                links: Vec::new(),
                attached: false,
                controllers: Vec::new(),
                barrel: None,
            },
        ));
        if let Some(s) = sub {
            spawned.insert(SubIndex(s));
        }
        let e = spawned.id();
        world.resource_mut::<EntityOrder>().items.push(e);
        world.resource_mut::<EntityIndex>().0.insert(id, e);
        world.resource_mut::<Placements>().0.insert(
            id,
            Placement {
                scale: 1.0,
                flipped: [false; 2],
                rotation: 0.0,
                tags,
            },
        );
        if self.put_in_character(character, id, None, None) {
            return Some(id);
        }
        tracing::warn!(
            "item \"{identifier}\" did not fit into character {}",
            character.0
        );
        let world = self.world_mut();
        world
            .resource_mut::<EntityOrder>()
            .items
            .retain(|&x| x != e);
        world.resource_mut::<EntityIndex>().0.remove(&id);
        world.resource_mut::<Placements>().0.remove(&id);
        world.resource_mut::<Ids>().0.free(id);
        world.despawn(e);
        None
    }
}
