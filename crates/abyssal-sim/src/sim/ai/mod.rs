// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character AI: the shared AI core, navigation (waypoint graph, path
//! finder, steering managers) and the human AI with its objectives.
//!
//! Rules: docs/specs/ai-core.md (which characters have an AI, update
//! placement, steering host, path queries), docs/specs/ai-pathfinding.md
//! (graph, search, steering, following, doors), docs/specs/ai-human.md
//! (controller, objective framework, manager, orders, idle, find safety,
//! go-to), docs/specs/ai-objectives.md (task objectives).
//!
//! Design: the AI lives inside `abyssal-sim` rather than a separate
//! `abyssal-ai` crate. It runs inside the character stage of the tick and
//! drives crate-private machinery (interaction `TryInteract`, ladder and
//! selection setters, inventory operations, repair and repair-tool entry
//! points) that a separate crate could only reach by making large parts
//! of the simulation public. The enemy AI (`ai-enemy.md`) will share
//! [`steering`], [`nav`], [`pathfinder`] and [`body`].
//!
//! Every human character (species `human`) gets a controller the first
//! time the AI stage sees it ([`HumanAis`], keyed by entity). The decision
//! runs after the interaction stage of the character update
//! (`TickSet::Characters`), for every AI character in list order that is
//! not the controlled one ([`crate::sim::crew::CrewState::controlled`],
//! or a character with player input). Key inputs it sets are read by the
//! next tick's control step; movement takes effect in this tick's
//! animation (`ai-core.md` §2.5). The original interleaves the decision
//! with each character's update; here all decisions run after all
//! updates, which only differs when characters react to each other within
//! one tick.
//!
//! Speech: lines are queued as [`AiLine`]s; the client composes the text
//! from the game texts and speaks it through [`Simulation::speak`].

pub mod body;
pub mod brain;
pub mod controller;
pub mod graph;
pub mod hulls;
pub mod items;
pub mod manager;
pub mod nav;
pub mod objective;
pub mod objectives;
pub mod pathfinder;
pub mod steering;
pub mod summary;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource, Schedule, World};

use crate::EntityId;
use crate::sim::{Simulation, TickSet};

/// The vector type of steering and path positions (metres).
pub use abyssal_physics::Vec2;
pub use controller::Controller;
pub use graph::WaypointGraph;
pub use objectives::loops::LoopTag;

/// Every human AI controller, by character entity.
#[derive(Resource, Debug, Default)]
pub struct HumanAis(pub HashMap<Entity, Controller>);

/// Reported targets per (bot, loop type) (`ai-human.md` §5.3).
#[derive(Resource, Debug, Default)]
pub struct Reported(pub HashMap<(Entity, LoopTag), Vec<Entity>>);

/// Room name text keys of hulls (`roomname.*`).
#[derive(Resource, Debug, Default)]
pub struct HullNames(pub HashMap<Entity, String>);

/// A line a bot wants to say (`chat.md` §4.2): the client resolves the
/// text identifier (and `@`-prefixed argument values) from the game texts
/// and calls [`Simulation::speak`].
#[derive(Debug, Clone, PartialEq)]
pub struct AiLine {
    /// Speaker.
    pub speaker: EntityId,
    /// Text identifier.
    pub identifier: String,
    /// `[name]` replacements; values starting with `@` are text keys.
    pub args: Vec<(String, String)>,
    /// Delay (s).
    pub delay: f32,
    /// Minimum interval between repeats (s).
    pub min_interval: f32,
    /// Order channel (reports, order replies).
    pub order: bool,
}

/// The outbox of [`AiLine`]s.
#[derive(Resource, Debug, Default)]
pub struct AiLines(pub Vec<AiLine>);

/// Debug switch: no crew AI (`ai-core.md` §2.3).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct AiSettings {
    /// Crew AI disabled.
    pub disable_crew_ai: bool,
}

/// Queues a speech line.
pub fn say(
    world: &mut World,
    speaker: EntityId,
    identifier: &str,
    args: &[(&str, String)],
    delay: f32,
    min_interval: f32,
) {
    let order = identifier.starts_with("OrderDialog")
        || identifier.starts_with("Dialog") && identifier.contains("ffirmative");
    if let Some(mut lines) = world.get_resource_mut::<AiLines>() {
        lines.0.push(AiLine {
            speaker,
            identifier: identifier.to_owned(),
            args: args
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
            delay,
            min_interval,
            order,
        });
    }
}

/// Builds the AI resources (after physics, doors and gaps exist).
pub(crate) fn build(world: &mut World, records: &crate::World) {
    graph::build(world, records);
    let mut names = HashMap::new();
    let index = world.resource::<crate::sim::EntityIndex>();
    for s in &records.submarines {
        for e in &s.entities {
            if let crate::EntityKind::Hull(h) = &e.kind
                && !h.room_name.is_empty()
                && let Some(ent) = index.get(e.id)
            {
                names.insert(ent, h.room_name.clone());
            }
        }
    }
    world.insert_resource(HullNames(names));
    world.insert_resource(HumanAis::default());
    world.insert_resource(Reported::default());
    world.insert_resource(AiLines::default());
    world.insert_resource(AiSettings::default());
}

/// Registers the AI stage: after the character update's interaction
/// stage, in the character set.
pub(crate) fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(
        controller::decisions
            .in_set(TickSet::Characters)
            .after(crate::sim::interaction::after_characters),
    );
}

/// What the crew list shows of a bot's current objective
/// (`crew-and-orders.md` §4.4, `ai-human.md` §20.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectiveView {
    /// Identifier (order identifier for order objectives).
    pub identifier: String,
    /// Option.
    pub option: String,
    /// The current objective is one of the bot's orders.
    pub is_order: bool,
    /// The operated item (operate objectives).
    pub item: Option<EntityId>,
    /// Current priority.
    pub priority: f32,
}

impl Simulation {
    /// The current objective of a bot (`None` without AI or objective).
    pub fn ai_objective(&self, id: EntityId) -> Option<ObjectiveView> {
        let world = self.world();
        let e = items::entity_of(world, id)?;
        let c = world.get_resource::<HumanAis>()?.0.get(&e)?;
        let cur = c.manager.current_objective()?;
        let item = match &cur.kind {
            objective::Kind::Operate(op) => items::id_of(world, op.item),
            _ => None,
        };
        Some(ObjectiveView {
            identifier: cur.identifier.clone(),
            option: cur.option.clone(),
            is_order: cur.is_order,
            item,
            priority: c.manager.current_priority(),
        })
    }

    /// Drains the queued bot lines.
    pub fn take_ai_lines(&mut self) -> Vec<AiLine> {
        self.world_mut()
            .get_resource_mut::<AiLines>()
            .map(|mut l| std::mem::take(&mut l.0))
            .unwrap_or_default()
    }

    /// The waypoint graph.
    pub fn waypoint_graph(&self) -> Option<std::sync::Arc<pathfinder::Graph>> {
        self.world()
            .get_resource::<WaypointGraph>()
            .map(|g| g.0.clone())
    }

    /// The current path of a bot as world points (debug drawing).
    pub fn ai_path(&self, id: EntityId) -> Vec<[f32; 2]> {
        let world = self.world();
        let Some(e) = items::entity_of(world, id) else {
            return Vec::new();
        };
        let (Some(ais), Some(g)) = (
            world.get_resource::<HumanAis>(),
            world.get_resource::<WaypointGraph>(),
        ) else {
            return Vec::new();
        };
        let Some(c) = ais.0.get(&e) else {
            return Vec::new();
        };
        let Some(path) = &c.brain.steering.path else {
            return Vec::new();
        };
        path.nodes
            .iter()
            .skip(path.index)
            .filter_map(|&n| g.0.nodes.get(n))
            .map(|n| {
                let o = body::origin(world, n.sub);
                [n.pos[0] + o[0], n.pos[1] + o[1]]
            })
            .collect()
    }

    /// Turns the crew AI on or off (debug).
    pub fn set_crew_ai_enabled(&mut self, enabled: bool) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<AiSettings>() {
            s.disable_crew_ai = !enabled;
        }
    }
}
