// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The scripted-event runner and the action protocol: finished? /
//! update / reset / set go-to target, sub-action groups, binary options,
//! labels and jumps.
//!
//! Rules: `docs/specs/events.md` §9.1–§9.5; `docs/specs/event-actions.md`
//! §2 (protocol), §3 (flow actions), §4 (frame timing).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::events::actions::{ActionDef, ActionKind, EventState, Group};
use abyssal_content::events::{EventPrefab, ScriptedDef};
use bevy_ecs::prelude::Entity;

use super::conversation::Conv;
use super::targets::{Target, Targets};
use super::{ActiveEvent, Shared};
use crate::sim::Simulation;

/// Everything an action may touch.
pub(crate) struct Cx<'a> {
    pub sim: &'a mut Simulation,
    pub sh: &'a mut Shared,
    pub ev: &'a mut EvCtx,
    pub dt: f32,
}

impl Cx<'_> {
    /// `GetTargets(tag)`.
    pub fn targets(&mut self, tag: &str) -> Vec<Target> {
        self.ev.targets.get(self.sim.world(), tag)
    }

    /// The players an action with this target tag speaks to.
    pub fn audience(&mut self, tag: &str) -> super::news::Audience {
        let targets = if tag.is_empty() {
            Vec::new()
        } else {
            self.targets(tag)
        };
        super::news::audience(tag, &targets, self.sim.world())
    }

    /// Adds a target.
    pub fn tag(&mut self, tag: &str, t: Target) {
        if !tag.is_empty() {
            self.ev.targets.add(tag, t);
        }
    }

    /// The unsynced stream.
    pub fn rng(&mut self) -> bevy_ecs::world::Mut<'_, crate::sim::Unsynced> {
        self.sim.world_mut().resource_mut::<crate::sim::Unsynced>()
    }
}

/// The per-event state actions share.
pub(crate) struct EvCtx {
    /// Instance id.
    pub uid: u64,
    /// The prefab.
    pub prefab: Arc<EventPrefab>,
    /// Targets.
    pub targets: Targets,
    /// Scripted state.
    pub state: EventState,
    /// Finished.
    pub finished: bool,
    /// Go-to objectives this event gave to bots (uid per bot), for
    /// `NPCWaitAction` (§10.16).
    pub gotos: HashMap<Entity, Vec<u64>>,
    /// The mission that triggered the event (its place in the round's
    /// list).
    pub mission: Option<usize>,
    /// What the texts of a traitor event know.
    pub plot: Option<super::traitors::Plot>,
}

/// A sub-action group (§2.3).
pub(crate) struct Grp {
    pub nodes: Vec<Node>,
    pub cursor: usize,
}

impl Grp {
    pub fn new(defs: &Group, sh: &mut Shared) -> Self {
        Self {
            nodes: defs.iter().map(|d| Node::new(d, sh)).collect(),
            cursor: 0,
        }
    }

    pub fn finished(&mut self, cx: &mut Cx<'_>) -> (bool, Option<String>) {
        if let Some(n) = self.nodes.get_mut(self.cursor) {
            let (done, label) = n.finished(cx);
            if done {
                if label.is_some() {
                    return (true, label);
                }
                self.cursor += 1;
            }
        }
        (self.cursor >= self.nodes.len(), None)
    }

    pub fn update(&mut self, cx: &mut Cx<'_>) {
        if let Some(n) = self.nodes.get_mut(self.cursor) {
            n.update(cx);
        }
    }

    pub fn reset(&mut self, end_conversations: bool, cx: &mut Cx<'_>) {
        for n in &mut self.nodes {
            n.reset(end_conversations, cx);
        }
        self.cursor = 0;
    }

    pub fn set_goto(&mut self, label: &str) -> bool {
        self.cursor = 0;
        for (i, n) in self.nodes.iter_mut().enumerate() {
            if n.set_goto(label) {
                self.cursor = i;
                return true;
            }
        }
        false
    }

    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Node)) {
        for n in &mut self.nodes {
            n.walk_mut(f);
        }
    }
}

/// The runtime state of one action.
pub(crate) enum St {
    /// One-shot: done flag.
    Once(bool),
    /// `WaitAction`: time left.
    Wait(f32),
    /// How often what is waited for has happened.
    Count(i32),
    /// `Label`.
    Label,
    /// `GoTo`: jumps made (never reset).
    GoTo(i32),
    /// A binary option.
    Binary {
        result: Option<bool>,
        success: Option<Grp>,
        failure: Option<Grp>,
    },
    /// `OnRoundEndAction`.
    RoundEnd(Grp),
    /// `ConversationAction`.
    Conv(Box<Conv>),
    /// `SpawnAction`: spawned, spawned entity known.
    Spawn { spawned: bool, entity: bool },
    /// `TagAction`.
    Tag {
        done: bool,
        not_found: bool,
        recheck: bool,
    },
    /// `TriggerAction`.
    Trigger(Box<super::actions::Trig>),
    /// A talk of the Home & Harbor DLC: its box, and how it stands.
    Talk(u16, super::residents::Stage),
    /// `MissionAction`: done, its generator (kept across resets).
    Mission(bool, Box<abyssal_core::random::MtRandom>),
    /// NPC actions: done, affected NPCs, chosen targets, random pool.
    Npc {
        done: bool,
        affected: Vec<Entity>,
        chosen: Vec<Target>,
        pool: Vec<Target>,
    },
}

/// One action with its state.
pub(crate) struct Node {
    pub def: Arc<ActionDef>,
    pub st: St,
    /// Unique key (interaction owners).
    pub key: u32,
}

impl Node {
    pub fn new(def: &Arc<ActionDef>, sh: &mut Shared) -> Self {
        let st = match &def.kind {
            ActionKind::Wait { time } => St::Wait(*time),
            ActionKind::WaitFabricated(_) | ActionKind::WaitUsed(_) => St::Count(0),
            ActionKind::Label { .. } => St::Label,
            ActionKind::GoTo { .. } => St::GoTo(0),
            ActionKind::Binary {
                success, failure, ..
            } => St::Binary {
                result: None,
                success: success.as_ref().map(|g| Grp::new(g, sh)),
                failure: failure.as_ref().map(|g| Grp::new(g, sh)),
            },
            ActionKind::OnRoundEnd { group } => St::RoundEnd(Grp::new(group, sh)),
            ActionKind::Conversation(c) => St::Conv(Box::new(Conv::new(c, sh))),
            ActionKind::Spawn(_) => St::Spawn {
                spawned: false,
                entity: false,
            },
            ActionKind::Tag(_) => St::Tag {
                done: false,
                not_found: false,
                recheck: false,
            },
            ActionKind::Trigger(_) => St::Trigger(Box::default()),
            ActionKind::Service(_) => St::Talk(sh.conversation_id(), Default::default()),
            ActionKind::Mission(_) => St::Mission(
                false,
                Box::new(
                    sh.mission_generator
                        .clone()
                        .unwrap_or_else(|| abyssal_core::random::MtRandom::from_u32(0)),
                ),
            ),
            ActionKind::NpcWait { .. }
            | ActionKind::NpcFollow { .. }
            | ActionKind::NpcOperateItem { .. } => St::Npc {
                done: false,
                affected: Vec::new(),
                chosen: Vec::new(),
                pool: Vec::new(),
            },
            _ => St::Once(false),
        };
        Self {
            def: Arc::clone(def),
            st,
            key: sh.key(),
        }
    }

    /// Finished? (with an optional go-to label).
    pub fn finished(&mut self, cx: &mut Cx<'_>) -> (bool, Option<String>) {
        let def = Arc::clone(&self.def);
        match (&def.kind, &mut self.st) {
            (_, St::Wait(t)) => (*t <= 0.0, None),
            (_, St::Label) => (true, None),
            (
                ActionKind::GoTo {
                    name, max_times, ..
                },
                St::GoTo(n),
            ) => {
                if *n < *max_times || *max_times <= 0 {
                    *n += 1;
                    (true, Some(name.clone()))
                } else {
                    (true, None)
                }
            }
            (
                _,
                St::Binary {
                    result,
                    success,
                    failure,
                },
            ) => match result {
                None => (false, None),
                Some(r) => {
                    let g = if *r { success } else { failure };
                    match g {
                        None => (true, None),
                        Some(g) => g.finished(cx),
                    }
                }
            },
            (_, St::RoundEnd(_)) => (false, None),
            (ActionKind::Conversation(c), St::Conv(s)) => s.finished(c, self.key, cx),
            _ => super::actions::finished(&def, &mut self.st, cx),
        }
    }

    /// Update(dt).
    pub fn update(&mut self, cx: &mut Cx<'_>) {
        let def = Arc::clone(&self.def);
        match (&def.kind, &mut self.st) {
            (_, St::Wait(t)) => *t = (*t - cx.dt).max(0.0),
            (_, St::Label | St::GoTo(_)) => {}
            (
                ActionKind::Binary { check, .. },
                St::Binary {
                    result,
                    success,
                    failure,
                },
            ) => {
                if result.is_none() {
                    *result = super::actions::evaluate(&def, check, self.key, cx);
                }
                if let Some(r) = *result {
                    let g = if r { success } else { failure };
                    if let Some(g) = g {
                        g.update(cx);
                    }
                }
            }
            (_, St::RoundEnd(g)) => round_end_group(g, cx),
            (ActionKind::Conversation(c), St::Conv(s)) => s.update(c, self.key, cx),
            _ => super::actions::update(&def, &mut self.st, self.key, cx),
        }
    }

    /// Reset(end conversations).
    pub fn reset(&mut self, end_conversations: bool, cx: &mut Cx<'_>) {
        let def = Arc::clone(&self.def);
        match (&def.kind, &mut self.st) {
            (ActionKind::Wait { time }, St::Wait(t)) => *t = *time,
            (_, St::Label | St::GoTo(_) | St::RoundEnd(_)) => {}
            (
                _,
                St::Binary {
                    result,
                    success,
                    failure,
                },
            ) => {
                if let Some(g) = success {
                    g.reset(end_conversations, cx);
                }
                if let Some(g) = failure {
                    g.reset(end_conversations, cx);
                }
                *result = None;
            }
            (ActionKind::Conversation(c), St::Conv(s)) => {
                s.reset(c, end_conversations, self.key, cx);
            }
            _ => super::actions::reset(&def, &mut self.st, self.key, cx),
        }
    }

    /// Set go-to target(label).
    pub fn set_goto(&mut self, label: &str) -> bool {
        match (&self.def.kind, &mut self.st) {
            (ActionKind::Label { name }, _) => name.eq_ignore_ascii_case(label),
            (
                _,
                St::Binary {
                    result,
                    success,
                    failure,
                },
            ) => {
                if success.as_mut().is_some_and(|g| g.set_goto(label)) {
                    *result = Some(true);
                    true
                } else if failure.as_mut().is_some_and(|g| g.set_goto(label)) {
                    *result = Some(false);
                    true
                } else {
                    false
                }
            }
            (_, St::Conv(s)) => s.set_goto(label),
            _ => false,
        }
    }

    /// Visits this node and its tree children (§2.6).
    pub fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Node)) {
        f(self);
        match &mut self.st {
            St::Binary {
                success, failure, ..
            } => {
                if let Some(g) = success {
                    g.walk_mut(f);
                }
                if let Some(g) = failure {
                    g.walk_mut(f);
                }
            }
            St::Conv(c) => {
                for g in &mut c.options {
                    g.walk_mut(f);
                }
            }
            _ => {}
        }
    }
}

/// `OnRoundEndAction` update (§10.31): up to 100 steps of the group with
/// dt 1.0; a label ends the loop.
fn round_end_group(g: &mut Grp, cx: &mut Cx<'_>) {
    for _ in 0..100 {
        let (done, label) = g.finished(cx);
        if done || label.is_some() {
            return;
        }
        g.update(cx);
    }
}

/// A running scripted event (§9.2–§9.5).
pub(crate) struct ScriptedEvent {
    pub ctx: EvCtx,
    pub nodes: Vec<Node>,
    pub index: i32,
    def: Arc<ScriptedDef>,
    round_end: Option<Node>,
}

impl ScriptedEvent {
    pub fn new(prefab: Arc<EventPrefab>, def: Arc<ScriptedDef>, uid: u64, sh: &mut Shared) -> Self {
        let mut node = |d: &Arc<ActionDef>, built: usize| {
            sh.mission_generator = Some(super::campaign::mission_generator(
                sh.event_seed,
                &prefab.identifier,
                built,
            ));
            Node::new(d, sh)
        };
        let nodes = def
            .actions
            .iter()
            .enumerate()
            .map(|(i, d)| node(d, i))
            .collect();
        let round_end = def
            .on_round_end
            .as_ref()
            .map(|d| node(d, def.before_round_end));
        Self {
            ctx: EvCtx {
                uid,
                prefab,
                targets: Targets::default(),
                state: EventState::Incomplete,
                finished: false,
                gotos: HashMap::default(),
                mission: None,
                plot: None,
            },
            nodes,
            index: 0,
            def,
            round_end,
        }
    }

    /// One update (§9.5).
    pub fn update(&mut self, sim: &mut Simulation, sh: &mut Shared, dt: f32) {
        self.ctx.targets.check_cache(sim.world());
        if self.nodes.is_empty() {
            self.finish(sim);
            return;
        }
        let Some(i) = usize::try_from(self.index)
            .ok()
            .filter(|&i| i < self.nodes.len())
        else {
            self.finish(sim);
            return;
        };
        let def = Arc::clone(&self.def);
        let mut cx = Cx {
            sim,
            sh,
            ev: &mut self.ctx,
            dt,
        };
        let (done, label) = self.nodes[i].finished(&mut cx);
        if !done {
            if !cx.ev.finished {
                self.nodes[i].update(&mut cx);
            }
            return;
        }
        match label {
            None => self.index += 1,
            Some(label) => {
                let end_conversations = first_goto_end_conversation(&def, &label);
                self.index = -1;
                for n in &mut self.nodes {
                    n.reset(end_conversations, &mut cx);
                }
                if let Some(j) = self.nodes.iter_mut().position(|n| n.set_goto(&label)) {
                    self.index = j as i32;
                } else {
                    tracing::warn!(
                        "event {}: could not find the label \"{label}\"; the event will finish",
                        cx.ev.prefab.identifier
                    );
                }
            }
        }
        if self.index < 0 || self.index as usize >= self.nodes.len() {
            self.ctx.finished = true;
        }
    }

    /// Finish (§9.5): explicitly tagged characters lose their unique name
    /// colour (not modelled).
    pub fn finish(&mut self, _sim: &mut Simulation) {
        self.ctx.finished = true;
    }

    /// `CancelEventAction` on this event (§10.28).
    pub fn cancel(&mut self, sim: &mut Simulation, sh: &mut Shared) {
        let mut cx = Cx {
            sim,
            sh,
            ev: &mut self.ctx,
            dt: 0.0,
        };
        for n in &mut self.nodes {
            n.walk_mut(&mut |node| {
                if matches!(
                    node.def.kind,
                    ActionKind::Conversation(_) | ActionKind::Trigger(_)
                ) {
                    node.reset(true, &mut cx);
                }
            });
        }
        self.ctx.finished = true;
    }

    /// The round-end action (§9.3).
    pub fn round_end(&mut self, sim: &mut Simulation, sh: &mut Shared) {
        let Some(n) = &mut self.round_end else {
            return;
        };
        let mut cx = Cx {
            sim,
            sh,
            ev: &mut self.ctx,
            dt: 1.0,
        };
        n.update(&mut cx);
    }

    /// Debug line.
    pub fn describe(&self) -> String {
        let current = usize::try_from(self.index)
            .ok()
            .and_then(|i| self.nodes.get(i))
            .map_or("-".to_owned(), |n| {
                format!("{} (line {})", n.def.name, n.def.line)
            });
        format!(
            "{} [{}{}] {}",
            self.ctx.prefab.identifier,
            self.index,
            if self.ctx.finished { ", finished" } else { "" },
            current
        )
    }
}

/// The `EndConversation` flag of the first `GoTo` with that name in the
/// action tree (true when there is none).
fn first_goto_end_conversation(def: &ScriptedDef, label: &str) -> bool {
    let mut all = Vec::new();
    for a in &def.actions {
        a.walk(1, &mut all);
    }
    all.iter()
        .find_map(|(a, _)| match &a.kind {
            ActionKind::GoTo {
                name,
                end_conversation,
                ..
            } if name == label => Some(*end_conversation),
            _ => None,
        })
        .unwrap_or(true)
}

/// Routes player interactions and conversation responses to the actions
/// that own them.
pub(crate) fn dispatch_inputs(sim: &mut Simulation, sh: &mut Shared, active: &mut [ActiveEvent]) {
    let interacted = std::mem::take(&mut sh.interacted);
    let responses = std::mem::take(&mut sh.responses);
    let answers = std::mem::take(&mut sh.answers);
    if interacted.is_empty() && responses.is_empty() && answers.is_empty() {
        return;
    }
    for e in active.iter_mut() {
        let Some(ScriptedEvent { ctx, nodes, .. }) = e.scripted_mut() else {
            continue;
        };
        let mut cx = Cx {
            sim: &mut *sim,
            sh: &mut *sh,
            ev: ctx,
            dt: 0.0,
        };
        for n in nodes.iter_mut() {
            n.walk_mut(&mut |node| {
                for &(npc, who) in &interacted {
                    let owns = cx
                        .sh
                        .interactions
                        .iter()
                        .any(|i| i.npc == npc && i.owner == node.key);
                    if owns {
                        let key = node.key;
                        match (&node.def.kind, &mut node.st) {
                            (ActionKind::Conversation(c), St::Conv(s)) => {
                                s.on_interact(c, key, npc, who, &mut cx);
                            }
                            (ActionKind::Trigger(t), St::Trigger(s)) => {
                                super::actions::trigger_interacted(t, s, npc, who, &mut cx);
                            }
                            _ => {}
                        }
                    }
                }
                if let (ActionKind::Conversation(c), St::Conv(s)) = (&node.def.kind, &mut node.st) {
                    for &(id, option) in &responses {
                        if s.id == id {
                            s.on_response(c, option, &mut cx);
                        }
                    }
                    for &(who, answer) in &answers {
                        if s.id == answer.id {
                            s.on_answer(c, who, answer.option, node.key, &mut cx);
                        }
                    }
                }
            });
        }
    }
}
