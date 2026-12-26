// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Traitor events in a round: which could happen here, starting one for somebody, and what its
//! actions ask of the server.
//!
//! Rules: `docs/specs/net-traitors.md` §1, §3, §4. Who is chosen, and when, is the server's part.

use std::sync::Arc;

use abyssal_content::events::actions::EventState;
use abyssal_content::events::traitor::LevelNeed;
use abyssal_content::events::{EventPrefab, TraitorDef};
use abyssal_content::jobs::Team;
use abyssal_content::status_effects::LogicOp;
use abyssal_content::status_effects::conditional::item_matches_all;
use bevy_ecs::prelude::{Entity, World};

use super::round_start::{self, RoundEventInput};
use super::targets::{Predicate, Target, Targets};
use super::{EventError, EventManager, world as w};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::effects::{self, Value, WorldEnv, props};
use crate::sim::info;
use crate::sim::repair::RepairStats;

/// The one with the task.
pub const TRAITOR: &str = "traitor";
/// Those who help; with a number behind it, one of them.
const HELPER: &str = "secondarytraitor";
/// All of them.
pub const ANY_TRAITOR: &str = "anytraitor";
/// Players and bots of the crew who are none.
const LOYAL: &str = "nontraitor";
/// Players who are none.
const LOYAL_PLAYER: &str = "nontraitorplayer";

/// What the texts of a traitor event know.
#[derive(Debug, Clone, Default)]
pub(crate) struct Plot {
    /// The player's name.
    pub name: String,
    /// The word by which they know each other, drawn when it is first needed.
    pub code_word: Option<String>,
}

/// What an event may ask of the round's missions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissionTraits {
    /// The prefab.
    pub identifier: String,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its type.
    pub kind: String,
}

/// A traitor event that is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraitorEventState {
    /// The prefab.
    pub event: String,
    /// How it stands.
    pub state: EventState,
}

/// Whether a character is a traitor.
#[must_use]
pub fn is_traitor(world: &World, who: Entity) -> bool {
    world.get::<RepairStats>(who).is_some_and(|s| s.traitor)
}

fn mark(world: &mut World, who: Entity, traitor: bool) {
    if let Some(mut stats) = world.get_mut::<RepairStats>(who) {
        stats.traitor = traitor;
    } else {
        let stats = RepairStats {
            traitor,
            ..RepairStats::default()
        };
        world.entity_mut(who).insert(stats);
    }
    // Conditions of effects read it as a property.
    let target = effects::Target::Character(who);
    if let Err(e) = props::write(world, target, "istraitor", Value::Bool(traitor)) {
        tracing::debug!("istraitor: {e}");
    }
}

fn level_fits(world: &World, need: &LevelNeed, input: &RoundEventInput) -> bool {
    let Some(level) = &input.level else {
        return false;
    };
    let least = if input.campaign {
        need.min_difficulty_in_campaign
    } else {
        need.min_difficulty
    };
    let place = input.location.as_ref().map(|l| l.location_type.as_str());
    let types = &need.location_types;
    need.outpost.is_none_or(|o| o == level.outpost)
        && level.difficulty >= least
        && (types.is_empty()
            || place.is_some_and(|p| types.iter().any(|t| t.eq_ignore_ascii_case(p))))
        && (need.item.is_empty() || {
            let env = WorldEnv { world };
            w::items(world)
                .into_iter()
                .any(|i| item_matches_all(&env, effects::Target::Item(i), &need.item, LogicOp::And))
        })
}

/// §1: what the event itself asks for.
fn fits(
    world: &World,
    def: &TraitorDef,
    input: &RoundEventInput,
    missions: &[MissionTraits],
    reputation: &dyn Fn(&str) -> Option<f32>,
) -> bool {
    let level = match def.levels.as_slice() {
        // Without a word about it such events are for the way between locations.
        [] => input.level.as_ref().is_some_and(|l| !l.outpost),
        needs => needs.iter().all(|n| level_fits(world, n, input)),
    };
    let liked = |n: &abyssal_content::events::traitor::ReputationNeed| {
        // Matches original behaviour: another faction is compared with the first one itself.
        reputation(&n.faction).is_some_and(|now| n.op.numbers(now, n.value.unwrap_or(now)))
    };
    level
        && (!input.campaign || def.reputations.iter().all(liked))
        && def
            .missions
            .iter()
            .all(|n| { missions.iter() }.any(|m| n.matches(&m.identifier, &m.tags, &m.kind)))
}

/// Gives an event its people.
fn cast(targets: &mut Targets, team: Team, traitor: Entity, helpers: &[Entity]) {
    targets.add(TRAITOR, Target::Character(traitor));
    targets.add(ANY_TRAITOR, Target::Character(traitor));
    for (i, &helper) in helpers.iter().enumerate() {
        let helper = Target::Character(helper);
        targets.add(HELPER, helper);
        targets.add(&format!("{HELPER}{i}"), helper);
        targets.add(ANY_TRAITOR, helper);
    }
    targets.add_predicate(LOYAL, Predicate::Loyal { team: Some(team) });
    targets.add_predicate(LOYAL_PLAYER, Predicate::Loyal { team: None });
}

/// §1 of the predicates: no traitor, able to act, and of the team, or (`None`) a player of a
/// player team.
pub(super) fn loyal(world: &World, e: Entity, team: Option<Team>) -> bool {
    let theirs = info::team_of(world, e);
    let who = match team {
        Some(team) => (w::is_player(world, e) || w::is_bot(world, e)) && theirs == team,
        None => w::is_player(world, e) && matches!(theirs, Team::Team1 | Team::Team2),
    };
    who && !is_traitor(world, e) && !w::incapacitated(world, e)
}

/// An event as the players' log shows it (`events.md` §12.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedEvent {
    /// The prefab.
    pub event: String,
    /// How it stands.
    pub state: EventState,
    /// Its entries, and whether they stay after the round.
    pub entries: Vec<(String, bool)>,
}

impl Simulation {
    /// What the events have written into the log.
    #[must_use]
    pub fn event_log(&self) -> Vec<LoggedEvent> {
        let mgr = self.world().get_resource::<EventManager>();
        let records = mgr.into_iter().flat_map(|m| &m.shared.log);
        records
            .map(|(event, state, entries)| LoggedEvent {
                event: event.clone(),
                state: *state,
                entries: { entries.iter() }
                    .map(|(_, text, stays)| (text.clone(), *stays))
                    .collect(),
            })
            .collect()
    }

    /// Whether a character is a traitor.
    #[must_use]
    pub fn is_traitor(&self, character: EntityId) -> bool {
        crate::sim::ai::items::entity_of(self.world(), character)
            .is_some_and(|e| is_traitor(self.world(), e))
    }

    /// Whether a character cannot act: dead, unconscious, or gone.
    #[must_use]
    pub fn is_incapacitated(&self, character: EntityId) -> bool {
        crate::sim::ai::items::entity_of(self.world(), character)
            .is_none_or(|e| w::incapacitated(self.world(), e))
    }

    /// Makes a character a traitor, or lets it be one no longer.
    pub fn set_traitor(&mut self, character: EntityId, traitor: bool) {
        if let Some(e) = crate::sim::ai::items::entity_of(self.world(), character) {
            mark(self.world_mut(), e, traitor);
        }
    }

    /// The traitor events that suit this round, whoever plays in it. `missions` are the round's,
    /// `reputation` tells a faction's in a campaign.
    #[must_use]
    pub fn suitable_traitor_events(
        &self,
        missions: &[MissionTraits],
        reputation: &dyn Fn(&str) -> Option<f32>,
    ) -> Vec<Arc<EventPrefab>> {
        let world = self.world();
        let Some(mgr) = world.get_resource::<EventManager>() else {
            return Vec::new();
        };
        let input = &mgr.round.input;
        let all = mgr.shared.content.all_prefabs().iter();
        all.filter(|p| {
            p.traitor().is_some_and(|def| {
                round_start::level_suitable(p, input)
                    && fits(world, def, input, missions, reputation)
            })
        })
        .cloned()
        .collect()
    }

    /// Begins a traitor event for the player `name` with this character, and with helpers.
    pub fn start_traitor_event(
        &mut self,
        event: &str,
        (traitor, name): (EntityId, &str),
        helpers: &[EntityId],
    ) -> Result<(), EventError> {
        let entity = |sim: &Self, id| crate::sim::ai::items::entity_of(sim.world(), id);
        let missing = || EventError::Invalid(event.to_owned(), "its traitor is nobody");
        let main = entity(self, traitor).ok_or_else(missing)?;
        let others: Vec<Entity> = helpers.iter().filter_map(|&h| entity(self, h)).collect();
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return Err(EventError::NoContent);
        };
        let made = match mgr.shared.content.prefab(event).cloned() {
            Some(p) if p.traitor().is_some() => mgr.new_instance(&p),
            Some(_) => Err(EventError::Invalid(
                event.to_owned(),
                "it is no traitor event",
            )),
            None => Err(EventError::NotFound(event.to_owned())),
        };
        let started = made.map(|mut e| {
            for &who in others.iter().chain([&main]) {
                mark(self.world_mut(), who, true);
            }
            crate::sim::feats::plots(self.world_mut(), traitor);
            let team = info::team_of(self.world(), main);
            if let Some(ev) = e.scripted_mut() {
                ev.ctx.plot = Some(Plot {
                    name: name.to_owned(),
                    code_word: None,
                });
                cast(&mut ev.ctx.targets, team, main, &others);
            }
            e.init(self, &mgr.shared, None);
            mgr.active.push(e);
        });
        self.world_mut().insert_resource(mgr);
        started
    }

    /// How the traitor events of this round stand.
    #[must_use]
    pub fn traitor_events(&self) -> Vec<TraitorEventState> {
        let Some(mgr) = self.world().get_resource::<EventManager>() else {
            return Vec::new();
        };
        { mgr.active.iter() }
            .filter(|e| e.prefab.traitor().is_some())
            .filter_map(|e| {
                Some(TraitorEventState {
                    event: e.prefab.identifier.clone(),
                    state: e.scripted()?.ctx.state,
                })
            })
            .collect()
    }

    /// Who steals the crew's experience, and how much of it in percent: the traitors who have done
    /// their task (`net-traitors.md` §6).
    #[must_use]
    pub fn experience_thieves(&mut self) -> Vec<(EntityId, f32)> {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return Vec::new();
        };
        let mut thieves: Vec<(EntityId, f32)> = Vec::new();
        for e in &mut mgr.active {
            let Some(share) = e.prefab.traitor().map(|d| d.steals_experience.max(0.0)) else {
                continue;
            };
            let Some(ev) = e.scripted_mut() else {
                continue;
            };
            if ev.ctx.state != EventState::Completed || share <= 0.0 {
                continue;
            }
            for t in ev.ctx.targets.get(self.world(), ANY_TRAITOR) {
                let id =
                    { t.character() }.and_then(|c| crate::sim::ai::items::id_of(self.world(), c));
                match (id, thieves.iter_mut().find(|(t, _)| Some(*t) == id)) {
                    (Some(_), Some((_, sum))) => *sum += share,
                    (Some(id), None) => thieves.push((id, share)),
                    (None, _) => {}
                }
            }
        }
        self.world_mut().insert_resource(mgr);
        let sum: f32 = thieves.iter().map(|(_, s)| s).sum();
        if sum > 100.0 {
            // Matches original behaviour: the shares are then parts of 1, not of 100, so that
            // hardly anything reaches the thieves.
            thieves.iter_mut().for_each(|(_, s)| *s /= sum);
        }
        thieves
    }

    /// Whom the players accuse now, for the events that ask.
    pub fn set_accused(&mut self, character: Option<EntityId>) {
        let accused = character.and_then(|c| crate::sim::ai::items::entity_of(self.world(), c));
        if let Some(mut mgr) = self.world_mut().get_resource_mut::<EventManager>()
            && mgr.shared.accused != accused
        {
            mgr.shared.accused = accused;
        }
    }

    /// Lines the events have for the server's log.
    pub fn take_event_log_lines(&mut self) -> Vec<String> {
        self.world_mut()
            .get_resource_mut::<EventManager>()
            .map(|mut m| std::mem::take(&mut m.shared.server_log))
            .unwrap_or_default()
    }
}
