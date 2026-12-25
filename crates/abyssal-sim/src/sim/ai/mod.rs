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

pub mod arms;
pub mod body;
pub mod brain;
pub mod conduct;
pub mod controller;
pub(crate) mod docking;
pub mod enemy;
pub mod exit;
pub mod gear;
pub mod graph;
pub mod hulls;
pub mod items;
pub mod manager;
pub mod mind;
pub mod nav;
pub mod objective;
pub mod objectives;
pub mod outside;
pub mod pathfinder;
pub mod rays;
pub mod reactions;
pub mod spotting;
pub mod steering;
pub mod summary;
pub mod targets;
#[cfg(test)]
mod tests;
pub mod theft;
pub mod unequip;
pub(crate) mod vandalism;

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::structure::StairDirection;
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

/// The container each item was last taken out of by a bot (item →
/// container). Abyssal: bots return diving gear there (`ai-human.md` §7.4
/// "Abyssal deviation", [`objectives::safety::AiTweaks::return_diving_gear`]).
#[derive(Resource, Debug, Default)]
pub struct GearOrigins(pub HashMap<Entity, Entity>);

/// Attacks on characters for the human AI (`ai-human.md` §6.4), queued by
/// the attack code.
#[derive(Resource, Debug, Default)]
pub struct HumanAttacked(pub Vec<(Entity, Option<Entity>, f32)>);

/// Queues an attack on a character for the human AI.
pub fn report_human_attack(
    world: &mut World,
    victim: Entity,
    attacker: Option<Entity>,
    damage: f32,
) {
    if let Some(mut q) = world.get_resource_mut::<HumanAttacked>() {
        q.0.push((victim, attacker, damage));
    }
}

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
    /// What counts as "the same line" for the minimum interval.
    pub key: String,
    /// Text identifier for languages without the first one.
    pub fallback: Option<&'static str>,
    /// `[name]` replacements; values starting with `@` are text keys.
    pub args: Vec<(String, String)>,
    /// Delay (s).
    pub delay: f32,
    /// Minimum interval between repeats (s).
    pub min_interval: f32,
    /// Order channel (reports, order replies).
    pub order: bool,
    /// The hull whose room name fills `[roomname]` (and `[name]` args with
    /// the value `#room`); `None` = the speaker's hull.
    pub hull: Option<EntityId>,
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
    say_at(world, speaker, identifier, args, None, delay, min_interval);
}

/// Queues a speech line about a hull (`[roomname]`).
pub fn say_at(
    world: &mut World,
    speaker: EntityId,
    identifier: &str,
    args: &[(&str, String)],
    hull: Option<Entity>,
    delay: f32,
    min_interval: f32,
) {
    let hull = hull.and_then(|h| items::id_of(world, h));
    let line = Line {
        identifier,
        key: identifier,
        fallback: None,
        args,
        delay,
        interval: min_interval,
    };
    say_line(world, speaker, &line, hull);
}

/// A speech line with everything that can vary.
#[derive(Debug, Clone, Copy)]
pub struct Line<'a> {
    /// Text identifier.
    pub identifier: &'a str,
    /// What counts as "the same line" for the interval.
    pub key: &'a str,
    /// Text identifier for languages without the first one.
    pub fallback: Option<&'static str>,
    /// Replacements.
    pub args: &'a [(&'a str, String)],
    /// Delay (s).
    pub delay: f32,
    /// Minimum interval between repeats (s).
    pub interval: f32,
}

/// Queues a speech line.
pub fn say_line(world: &mut World, speaker: EntityId, line: &Line<'_>, hull: Option<EntityId>) {
    let identifier = line.identifier;
    let order = identifier.starts_with("OrderDialog")
        || identifier.starts_with("Dialog") && identifier.contains("ffirmative");
    if let Some(mut lines) = world.get_resource_mut::<AiLines>() {
        lines.0.push(AiLine {
            speaker,
            identifier: identifier.to_owned(),
            key: line.key.to_owned(),
            fallback: line.fallback,
            args: line
                .args
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect(),
            delay: line.delay,
            min_interval: line.interval,
            order,
            hull,
        });
    }
}

/// Builds the AI resources (after physics, doors and gaps exist).
pub(crate) fn build(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    graph::build(world, records);
    targets::build(world, prefabs);
    arms::build(world, prefabs);
    enemy::insert_resources(world);
    enemy::build_subs(world, records);
    let mut tags = HashMap::default();
    let mut stairs = HashMap::default();
    {
        let index = world.resource::<crate::sim::EntityIndex>();
        for s in &records.submarines {
            for e in &s.entities {
                if let crate::EntityKind::Structure(st) = &e.kind
                    && let Some(ent) = index.get(e.id)
                    && let Some(p) = prefabs.structures.get(st.prefab)
                {
                    tags.insert(ent, p.tags.clone());
                    if p.is_stairs() {
                        let right = matches!(p.stair_direction, StairDirection::Right);
                        stairs.insert(
                            e.id,
                            graph::Stairs {
                                right: right ^ st.flipped[0] ^ st.flipped[1],
                                y: e.rect.center()[1],
                            },
                        );
                    }
                }
            }
        }
    }
    world.insert_resource(graph::StairsIndex(stairs));
    world.insert_resource(enemy::perception::WallTags(tags));
    let mut names = HashMap::default();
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
    world.insert_resource(hulls::DangerousRooms::new(prefabs));
    hulls::find_airlocks(world);
    world.insert_resource(HumanAis::default());
    world.insert_resource(Reported::default());
    world.insert_resource(GearOrigins::default());
    world.insert_resource(objectives::safety::AiTweaks::default());
    world.insert_resource(HumanAttacked::default());
    world.insert_resource(conduct::Conduct::default());
    world.insert_resource(theft::Stolen::default());
    world.insert_resource(theft::TakenQueue::default());
    world.insert_resource(vandalism::Vandalism::default());
    if !world.contains_resource::<theft::Illegitimate>() {
        world.insert_resource(theft::Illegitimate::default());
    }
    world.insert_resource(objectives::gunnery::Encounters::default());
    world.insert_resource(objectives::watch::Searched::default());
    world.insert_resource(AiLines::default());
    world.insert_resource(AiSettings::default());
}

/// An `invertcontrols` affliction turns the steering round
/// (`ai-pathfinding.md` §6.2).
pub(crate) fn steering_inverted(world: &World, e: Entity) -> bool {
    world
        .get::<crate::sim::characters::Ragdoll>(e)
        .is_some_and(|rd| rd.anim.inverted)
}

/// The AI of a multiplayer round thinks on the server only.
fn decides(role: Option<bevy_ecs::prelude::Res<crate::sim::net::NetRole>>) -> bool {
    role.is_none_or(|r| *r != crate::sim::net::NetRole::Client)
}

/// Registers the AI stage: after the character update's interaction
/// stage, in the character set.
pub(crate) fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(
        (
            hulls::find_dangerous_rooms,
            controller::decisions,
            enemy::decisions,
            enemy::player::strike,
        )
            .chain()
            .in_set(TickSet::Characters)
            .after(crate::sim::interaction::after_characters)
            .run_if(decides),
    );
    schedule.add_systems(
        enemy::told::follow
            .in_set(TickSet::Characters)
            .after(crate::sim::interaction::after_characters)
            .run_if(bevy_ecs::prelude::not(decides)),
    );
    schedule.add_systems(targets::update_hulls.in_set(TickSet::Hulls));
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

/// The enemy a bot is fighting right now ([`Simulation::ai_fights`]).
pub(crate) fn fights(world: &World, bot: Entity) -> Option<Entity> {
    let c = world.get_resource::<HumanAis>()?.0.get(&bot)?;
    match &c.manager.current_objective()?.kind {
        objective::Kind::Combat(k) => Some(k.enemy),
        _ => None,
    }
}

impl Simulation {
    /// The current objective of a bot (`None` without AI or objective).
    pub fn ai_objective(&self, id: EntityId) -> Option<ObjectiveView> {
        let world = self.world();
        if crate::sim::net::is_client(world) {
            return crate::sim::net::crew::told_objective(world, id);
        }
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

    /// The hulls a bot sees (last computed, `ai-human.md` §4.1; debug and
    /// tests).
    pub fn ai_visible_hulls(&self, id: EntityId) -> Vec<EntityId> {
        let world = self.world();
        let Some(e) = items::entity_of(world, id) else {
            return Vec::new();
        };
        world
            .get_resource::<HumanAis>()
            .and_then(|a| a.0.get(&e))
            .map(|c| {
                c.brain
                    .visible
                    .iter()
                    .filter_map(|&h| items::id_of(world, h))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A bot's combat objective (enemy, mode), also while its addition is
    /// delayed (`ai-human.md` §6.3).
    pub fn ai_combat(&self, id: EntityId) -> Option<(EntityId, objectives::combat::Mode)> {
        let world = self.world();
        let e = items::entity_of(world, id)?;
        let c = world.get_resource::<HumanAis>()?.0.get(&e)?;
        c.manager
            .objectives
            .iter()
            .chain(c.manager.delayed.iter().map(|(_, o)| o))
            .find_map(|o| match &o.kind {
                objective::Kind::Combat(k) => Some((items::id_of(world, k.enemy)?, k.mode)),
                _ => None,
            })
    }

    /// The enemy a bot is fighting right now: its current objective is
    /// combat.
    pub fn ai_fights(&self, id: EntityId) -> Option<EntityId> {
        let world = self.world();
        items::id_of(world, fights(world, items::entity_of(world, id)?)?)
    }

    /// An event made this character begin a fight (`events.md` §10.3).
    pub fn is_instigator(&self, id: EntityId) -> bool {
        let world = self.world();
        items::entity_of(world, id).is_some_and(|e| conduct::is_instigator(world, e))
    }

    /// Abyssal deviation switch: an idle bot in a room idle avoids, with no
    /// path, picks a new room within about a second (on by default; off =
    /// the original's 40–60 s target timer, `ai-human.md` §13.2).
    pub fn set_leave_forbidden_rooms(&mut self, on: bool) {
        if let Some(mut t) = self
            .world_mut()
            .get_resource_mut::<objectives::safety::AiTweaks>()
        {
            t.leave_forbidden_rooms = on;
        }
    }

    /// `AiTweaks::dwellers_leave_players_items`; off = the original's rule.
    pub fn set_dwellers_leave_players_items(&mut self, on: bool) {
        if let Some(mut t) = self
            .world_mut()
            .get_resource_mut::<objectives::safety::AiTweaks>()
        {
            t.dwellers_leave_players_items = on;
        }
    }

    /// Abyssal deviation switch: bots return diving gear they take off to
    /// the container they took it from and never drop it while busy (on by
    /// default; off = the original's rules, `ai-human.md` §7.4).
    pub fn set_return_diving_gear(&mut self, on: bool) {
        if let Some(mut t) = self
            .world_mut()
            .get_resource_mut::<objectives::safety::AiTweaks>()
        {
            t.return_diving_gear = on;
        }
    }

    /// A debug line: the active objective chain and the path state.
    pub fn ai_debug(&self, id: EntityId) -> String {
        let world = self.world();
        let Some(e) = items::entity_of(world, id) else {
            return String::new();
        };
        let Some(c) = world.get_resource::<HumanAis>().and_then(|a| a.0.get(&e)) else {
            return String::new();
        };
        let mut chain = Vec::new();
        let mut at = c.manager.current_objective();
        while let Some(o) = at {
            let item = match &o.kind {
                objective::Kind::Operate(op) => items::id_of(world, op.item).map(|i| i.0),
                objective::Kind::RepairItem(r) => items::id_of(world, r.item).map(|i| i.0),
                objective::Kind::GoTo(g) => match g.target {
                    objectives::goto::GoToTarget::Entity(t) => items::id_of(world, t).map(|i| i.0),
                    objectives::goto::GoToTarget::World(_) => None,
                },
                _ => None,
            };
            chain.push(format!(
                "{}({:.0}){}",
                o.identifier,
                o.priority,
                item.map(|i| format!("#{i}")).unwrap_or_default()
            ));
            at = o.subs.first();
        }
        let s = &c.brain.steering;
        let graph = world.get_resource::<WaypointGraph>().map(|g| g.0.clone());
        let path = s.path.as_ref().map(|p| {
            let ids: Vec<u16> = graph.as_ref().map_or(Vec::new(), |g| {
                p.nodes
                    .iter()
                    .filter_map(|&n| g.nodes.get(n).map(|x| x.id.0))
                    .collect()
            });
            format!(
                "nodes {ids:?} {} index {} unreachable {} finished {}",
                p.nodes.len(),
                p.index,
                p.unreachable,
                p.finished()
            )
        });
        format!(
            "{} | indoor {} dirty {} path {path:?} wait {:.1}",
            chain.join(" > "),
            s.indoor,
            s.dirty,
            c.manager.wait
        )
    }

    /// Reports an attack result on a character to the AI, as the attack
    /// code does (debug and tests; `ai-human.md` §6.4).
    pub fn ai_report_attack(&mut self, victim: EntityId, attacker: Option<EntityId>, damage: f32) {
        let world = self.world_mut();
        let (Some(v), a) = (
            items::entity_of(world, victim),
            attacker.and_then(|a| items::entity_of(world, a)),
        ) else {
            return;
        };
        report_human_attack(world, v, a, damage);
    }

    /// The item a bot's get-item search (`ai-objectives.md` §11.2) would
    /// pick for a tag or identifier, without starting the objective
    /// (debug and tests).
    pub fn ai_find_item(&mut self, id: EntityId, tag: &str) -> Option<EntityId> {
        let world = self.world_mut();
        let e = items::entity_of(world, id)?;
        let graph = world.get_resource::<WaypointGraph>()?.0.clone();
        let mut c = world.resource_mut::<HumanAis>().0.remove(&e)?;
        let search = objectives::get_item::GetItem::tags(&[tag], false);
        let found =
            controller::with_cx(world, e, &mut c, &graph, &[], |_, cx| search.search(cx)).flatten();
        world.resource_mut::<HumanAis>().0.insert(e, c);
        found.and_then(|f| items::id_of(world, f))
    }

    /// Turns the crew AI on or off (debug).
    pub fn set_crew_ai_enabled(&mut self, enabled: bool) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<AiSettings>() {
            s.disable_crew_ai = !enabled;
        }
    }
}
