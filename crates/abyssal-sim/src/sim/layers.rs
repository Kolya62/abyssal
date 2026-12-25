// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Editor layers switched during a round: nests, ambushes and props of
//! beacon stations and outposts that events show or hide.
//!
//! Rules: `docs/specs/event-actions.md` §10.10. Not done: bodies of
//! structures (no vanilla layer has any that matter), shaking and moving
//! layers (never used by vanilla).

use bevy_ecs::prelude::{Component, Entity, World};

use super::components::{Disabled, ItemRef, SubIndex};
use super::events::world::Requirements;
use super::net::{NetAction, actions};
use super::water::GapState;
use super::{EntityIndex, EntityOrder, GameId, Simulation};
use crate::EntityId;

/// The layer an entity was put on in the editor, in lower case.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct EditorLayer(pub Box<str>);

/// Shows or hides every entity of a layer in the submarines whose type fits
/// `sub_types` (flags, 0 = any). Returns whether any submarine fits. A server
/// tells its clients.
pub fn set_layer(world: &mut World, layer: &str, on: bool, sub_types: u8) -> bool {
    let types = Requirements {
        sub_type: sub_types,
        ..Requirements::default()
    };
    let subs: Vec<bool> = (0..super::events::world::submarine_count(world))
        .map(|s| types.sub_ok(world, Some(s)))
        .collect();
    switch_layer(world, layer, on, &subs);
    if actions::tells(world) {
        let fits = subs.iter().enumerate().filter(|(_, fits)| **fits);
        for (submarine, _) in fits {
            let switched = NetAction::LayerSwitched {
                submarine,
                layer: layer.trim().to_owned(),
                on,
            };
            actions::note(world, switched);
        }
    }
    subs.contains(&true)
}

/// Shows or hides every entity of a layer in the marked submarines.
fn switch_layer(world: &mut World, layer: &str, on: bool, subs: &[bool]) {
    let layer = layer.trim().to_lowercase();
    let mine: Vec<Entity> = {
        let order = world.resource::<EntityOrder>();
        let all = [&order.items, &order.structures, &order.gaps, &order.hulls];
        all.into_iter()
            .flatten()
            .copied()
            .filter(|&e| {
                world.get::<EditorLayer>(e).is_some_and(|l| *l.0 == *layer)
                    && world
                        .get::<SubIndex>(e)
                        .is_some_and(|s| subs.get(s.0) == Some(&true))
            })
            .collect()
    };
    for &e in &mine {
        switch(world, e, on);
    }
    if !mine.is_empty() {
        tracing::info!("layer {layer}: {} things, shown: {on}", mine.len());
    }
}

fn switch(world: &mut World, e: Entity, on: bool) {
    if world.get::<Disabled>(e).is_none() == on {
        return;
    }
    if let Some(mut g) = world.get_mut::<GapState>(e) {
        g.disabled = !on;
    }
    if !on {
        world.entity_mut(e).insert(Disabled);
        return;
    }
    world.entity_mut(e).remove::<Disabled>();
    // A loose thing was loaded without a body.
    let loose = world.get::<ItemRef>(e).is_some()
        && !world
            .get::<super::interaction::ItemInteract>(e)
            .is_some_and(|i| i.attached)
        && !super::ai::items::in_container(world, e);
    if let Some(id) = world.get::<GameId>(e).map(|g| g.0).filter(|_| loose) {
        super::item_bodies::ensure_body(world, id, None, 0.0);
    }
}

impl Simulation {
    /// An entity that a layer hides now.
    pub fn hidden_by_layer(&self, id: EntityId) -> bool {
        let world = self.world();
        world
            .resource::<EntityIndex>()
            .get(id)
            .is_some_and(|e| world.get::<Disabled>(e).is_some())
    }

    /// Shows or hides a layer everywhere (`LayerAction`).
    pub fn set_layer(&mut self, layer: &str, on: bool) -> bool {
        set_layer(self.world_mut(), layer, on, 0)
    }

    /// The server has shown or hidden a layer of a submarine.
    pub fn net_switch_layer(&mut self, submarine: usize, layer: &str, on: bool) {
        let mut subs = vec![false; submarine + 1];
        subs[submarine] = true;
        switch_layer(self.world_mut(), layer, on, &subs);
    }
}
