// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event actions that change the campaign. The simulation does not know the
//! campaign: the actions leave as [`CampaignRequest`]s in the campaign event
//! list (`crate::sim::campaign`), which the campaign layer answers after the
//! tick, before the event's next action runs.
//!
//! The checks of the campaign (`CheckMoneyAction`, `CheckMissionAction`,
//! `CheckDifficultyAction`) read [`CampaignFacts`], and the metadata is a
//! mirror of the campaign's; the campaign layer keeps both up to date.
//!
//! Rules: `docs/specs/event-actions.md` §8.2 (the generator of a
//! `MissionAction`), §9.4–§9.7, §9.11, §9.12, §10.11, §10.12, §10.19,
//! §10.24, §10.27; `docs/specs/missions.md` §6.4 (trigger events), §6.6
//! (result actions, the completion check).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::events::actions::{
    Check, Group, MissionActionDef, MissionStateDef, ModifyLocationDef, PriceOperation,
    ReputationTarget,
};
use abyssal_content::events::prefab::{EventKind, EventPrefab, ScriptedDef};
use abyssal_content::home_harbor::events::{Deed, Move, Question, Service};
use abyssal_core::random::{MtRandom, string_to_int};

use super::runner::{Cx, EvCtx, Node};
use super::{EventError, EventManager, MetaValue, Shared};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::campaign::{CampaignEvent, push_event};
use crate::sim::npcs::{FactionReputation, NpcState};

/// Who gets the money of a [`CampaignRequest::Money`], or pays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payee {
    /// The bank.
    Bank,
    /// A player of a multiplayer campaign.
    Player(EntityId),
    /// Somebody who took hold of a body.
    Looter {
        /// Who.
        who: EntityId,
        /// The body.
        body: EntityId,
    },
}

/// What an event action asks of the campaign.
#[derive(Debug, Clone, PartialEq)]
pub enum CampaignRequest {
    /// `NPCChangeTeamAction` (§10.13): somebody joined or left the crew.
    Crew {
        /// Who.
        who: EntityId,
        /// They joined.
        joined: bool,
    },
    /// `MissionAction` (§8): find a location and unlock a mission.
    Mission(Box<MissionRequest>),
    /// `ReputationAction` (§10.19).
    Reputation {
        /// Whose reputation.
        target: ReputationTarget,
        /// The faction (for [`ReputationTarget::Faction`]).
        faction: String,
        /// The change.
        increase: f32,
        /// The value is set to the nearest of these when it ends up outside.
        range: [f32; 2],
        /// The event (error messages).
        event: String,
    },
    /// `MoneyAction` (§10.11), or the money of a body.
    Money {
        /// The amount (may be negative).
        amount: i32,
        /// Whose it is now.
        payee: Payee,
    },
    /// `UnlockPathAction` (§10.24).
    UnlockPath,
    /// `UnhideSubmarineEncounterAction` (§10.23): the hidden submarines of
    /// the round's encounters appear.
    UnhideEncounter,
    /// `SetDataAction` (§9.5): the value stored under a key now. The
    /// simulation's mirror already has it.
    Metadata {
        /// The key.
        key: String,
        /// The value.
        value: MetaValue,
    },
    /// `MissionStateAction` (§10.27).
    MissionState {
        /// The action.
        def: MissionStateDef,
        /// The mission that triggered the event (its place in the round's
        /// list).
        mission: Option<usize>,
    },
    /// `SetPriceMultiplierAction` (§10.20): of the current location.
    PriceMultiplier {
        /// The value.
        multiplier: f32,
        /// What to do with it.
        operation: PriceOperation,
        /// The multiplier of repairs and shuttles, not of the clinic.
        mechanical: bool,
    },
    /// An action of the Home & Harbor DLC.
    HomeHarbor {
        /// The action.
        deed: Box<Deed>,
        /// The mission that triggered the event (its place in the round's
        /// list).
        mission: Option<usize>,
    },
    /// Something happens to people of the player's outpost.
    Residents {
        /// What.
        what: Move,
        /// To whom.
        who: Vec<EntityId>,
    },
    /// Somebody of the outpost does something for the player;
    /// [`Simulation::answer_event_talk`] with what they say.
    Service {
        /// The action instance.
        action: u32,
        /// What.
        what: Box<Service>,
    },
    /// A question of the DLC's; [`Simulation::answer_event_question`].
    Question {
        /// The action instance.
        action: u32,
        /// The question.
        question: Box<Question>,
        /// As above.
        mission: Option<usize>,
    },
    /// `ModifyLocationAction` (§10.12).
    ModifyLocation {
        /// The action.
        def: ModifyLocationDef,
        /// The event (error messages).
        event: String,
    },
}

/// A mission as `CheckMissionAction` (§9.11) sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MissionFact {
    /// Prefab identifier.
    pub identifier: String,
    /// Prefab tags.
    pub tags: Vec<String>,
    /// State.
    pub state: i32,
}

/// A purchased or sold item as `CheckPurchasedItemsAction` (§9.15) sees it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TradeFact {
    /// Prefab identifier.
    pub identifier: String,
    /// Prefab tags.
    pub tags: Vec<String>,
    /// How many.
    pub quantity: i32,
}

/// What event checks read from the campaign. `None` lists: there is no
/// campaign (§9.11 "the set is null").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CampaignFacts {
    /// The bank's balance (`None` = no campaign).
    pub balance: Option<i32>,
    /// The loaded level's difficulty.
    pub difficulty: Option<f32>,
    /// The round's missions.
    pub current: Option<Vec<MissionFact>>,
    /// The missions selected for the round.
    pub selected: Option<Vec<MissionFact>>,
    /// The missions the current location offers.
    pub available: Option<Vec<MissionFact>>,
    /// What was bought this round, by store.
    pub purchased: Vec<Vec<TradeFact>>,
    /// What was sold this round, by store.
    pub sold: Vec<Vec<TradeFact>>,
}

impl CampaignFacts {
    /// `CheckPurchasedItemsAction` (§9.15): by identifier, else by tag.
    pub(super) fn check_trade(&self, sold: bool, identifier: &str, tag: &str, count: i32) -> bool {
        if identifier.is_empty() && tag.is_empty() {
            return false;
        }
        let stores = if sold { &self.sold } else { &self.purchased };
        let mut total = 0i64;
        stores.iter().any(|lines| {
            let named = lines
                .iter()
                .filter(|l| l.identifier.eq_ignore_ascii_case(identifier));
            total += if identifier.is_empty() {
                lines
                    .iter()
                    .filter(|l| l.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
                    .map(|l| i64::from(l.quantity))
                    .sum::<i64>()
            } else {
                // Matches original behaviour: only the first purchased line
                // of a store counts, but every sold item.
                named
                    .take(if sold { usize::MAX } else { 1 })
                    .map(|l| i64::from(l.quantity))
                    .sum()
            };
            total >= i64::from(count)
        })
    }

    /// `CheckMissionAction` (§9.11); `kind` 0 Current, 1 Selected,
    /// 2 Available.
    pub(super) fn check_mission(
        &self,
        kind: u8,
        identifier: &str,
        tag: &str,
        count: i32,
        state: i32,
    ) -> bool {
        let list = match kind {
            0 => &self.current,
            1 => &self.selected,
            _ => &self.available,
        };
        let Some(list) = list else {
            return identifier.is_empty() && tag.is_empty() && count == 0;
        };
        let mut of_state = list.iter().filter(|m| state == -1 || m.state == state);
        if !identifier.is_empty() {
            return of_state.any(|m| m.identifier.eq_ignore_ascii_case(identifier));
        }
        let n = of_state
            .filter(|m| tag.is_empty() || m.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
            .count();
        n as i64 >= i64::from(count)
    }
}

/// A mission to unlock.
#[derive(Debug, Clone)]
pub struct MissionRequest {
    /// The action instance ([`Simulation::return_mission_generator`]).
    pub action: u32,
    /// The event prefab that asks (messages).
    pub event: String,
    /// The action.
    pub def: MissionActionDef,
    /// The action's generator as it stands now. Whoever draws from it gives
    /// it back: it lives as long as the action (§8.2).
    pub generator: MtRandom,
}

impl PartialEq for MissionRequest {
    fn eq(&self, o: &Self) -> bool {
        (self.action, &self.event, &self.def) == (o.action, &o.event, &o.def)
    }
}

/// The generator of the `MissionAction`s below one top-level action of an
/// event (§8.2): event seed + the hash of the event's identifier + the
/// number of top-level actions built before it.
pub(super) fn mission_generator(event_seed: i32, event: &str, built: usize) -> MtRandom {
    let seed = event_seed
        .wrapping_add(string_to_int(event))
        .wrapping_add(built as i32);
    // `int.MinValue` cannot seed the original's generator (it throws).
    MtRandom::new(seed).unwrap_or_else(|_| MtRandom::from_u32(0))
}

/// The run of a `MissionAction` (§8.3): the campaign does the rest.
pub(super) fn request_mission(
    sim: &mut Simulation,
    sh: &mut Shared,
    key: u32,
    ev: &EvCtx,
    def: &MissionActionDef,
    generator: &mut MtRandom,
) {
    if let Some(i) = sh.generators.iter().position(|(k, _)| *k == key) {
        *generator = sh.generators.swap_remove(i).1;
    }
    if !sh.campaign {
        return;
    }
    request(
        sim,
        CampaignRequest::Mission(Box::new(MissionRequest {
            action: key,
            event: ev.prefab.identifier.clone(),
            def: def.clone(),
            generator: generator.clone(),
        })),
    );
}

/// Asks the campaign and waits for its answer, which comes before the next
/// tick.
pub(super) fn ask(cx: &mut Cx<'_>, action: u32, question: &Question) -> Option<bool> {
    if !cx.sh.campaign {
        return Some(false);
    }
    let asked = &mut cx.sh.questions;
    if let Some(i) = asked.iter().position(|(k, _)| *k == action) {
        let answer = asked[i].1?;
        asked.swap_remove(i);
        return Some(answer).filter(|yes| *yes || !question.waits());
    }
    asked.push((action, None));
    let request = CampaignRequest::Question {
        action,
        question: Box::new(question.clone()),
        mission: cx.ev.mission,
    };
    self::request(cx.sim, request);
    None
}

/// Sends a request to the campaign layer.
pub(super) fn request(sim: &mut Simulation, r: CampaignRequest) {
    push_event(sim.world_mut(), CampaignEvent::Request(r));
}

/// The reputation a `CheckReputationAction` compares (§9.6 "Float read").
pub(super) fn reputation(sim: &Simulation, target: ReputationTarget, faction: &str) -> f32 {
    let Some(s) = sim.world().get_resource::<NpcState>() else {
        return 0.0;
    };
    let id = match target {
        ReputationTarget::Faction => Some(faction),
        ReputationTarget::Location => s.outpost_faction.as_deref(),
        ReputationTarget::None => {
            tracing::error!("CheckReputationAction requires a TargetType");
            None
        }
    };
    id.and_then(|id| {
        s.factions
            .iter()
            .find(|f| f.identifier.eq_ignore_ascii_case(id))
    })
    .map_or(0.0, |f| f.value)
}

// Matches original behaviour: the actions of a mission's result share this
// many updates of one second (`missions.md` §6.6).
const RESULT_ACTION_BUDGET: u32 = 100;

/// The event that stands for a mission running its own actions.
fn action_owner(mission: &str) -> Arc<EventPrefab> {
    Arc::new(EventPrefab {
        identifier: mission.to_owned(),
        name: String::new(),
        tags: Vec::new(),
        biome: String::new(),
        faction: String::new(),
        commonness: 0.0,
        probability: 1.0,
        trigger_cooldown: false,
        required_layer: String::new(),
        required_spawn_point_tag: String::new(),
        unlock_path_event: false,
        unlock_path_tooltip: String::new(),
        unlock_path_reputation: 0,
        difficulty_icon_count: 0,
        has_icon: false,
        icon: None,
        icon_color: [255; 4],
        standalone: false,
        element_name: String::new(),
        kind: EventKind::Scripted(Arc::new(ScriptedDef {
            actions: Vec::new(),
            on_round_end: None,
            before_round_end: 0,
            required_destination_types: Vec::new(),
            require_beacon_station: false,
            required_destination_faction: String::new(),
        })),
    })
}

/// The actions of a mission's result while they run.
pub struct ResultActions {
    ev: EvCtx,
    nodes: Vec<Node>,
    /// The action that runs.
    at: usize,
    budget: u32,
}

impl Simulation {
    /// Tells the event checks how the campaign stands.
    pub fn set_campaign_facts(&mut self, facts: CampaignFacts) {
        if let Some(mut m) = self.events_mut() {
            m.shared.facts = facts;
        }
    }

    /// Replaces the mirror of the campaign metadata.
    pub fn set_campaign_metadata(&mut self, entries: Vec<(String, MetaValue)>) {
        if let Some(mut m) = self.events_mut() {
            m.shared.metadata = entries;
        }
    }

    /// Activates the event a mission triggers (`missions.md` §6.4 "Trigger
    /// now"): by identifier, else a weighted pick by tag. `mission` = the
    /// triggering mission's place in the round's list.
    pub fn start_mission_event(
        &mut self,
        identifier: &str,
        tag: &str,
        mission: usize,
    ) -> Result<(), EventError> {
        self.start_found_event(identifier, tag, Some(mission))
    }

    /// Activates an event by identifier, else a weighted pick by tag.
    pub fn trigger_event(&mut self, identifier: &str, tag: &str) -> Result<(), EventError> {
        self.start_found_event(identifier, tag, None)
    }

    fn start_found_event(
        &mut self,
        identifier: &str,
        tag: &str,
        mission: Option<usize>,
    ) -> Result<(), EventError> {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return Err(EventError::NoContent);
        };
        let result = match mgr.find_prefab(self, identifier, tag) {
            None => Err(EventError::NotFound(if identifier.is_empty() {
                tag.to_owned()
            } else {
                identifier.to_owned()
            })),
            Some(p) => mgr.new_instance(&p).map(|mut e| {
                e.init(self, &mgr.shared, None);
                if let Some(s) = e.scripted_mut() {
                    s.ctx.mission = mission;
                }
                mgr.active.push(e);
            }),
        };
        let result = match result {
            // It has no place to go to: the mission goes on without it.
            Err(e @ EventError::NoDestination(_)) => {
                e.report("event of a mission");
                Ok(())
            }
            r => r,
        };
        self.world_mut().insert_resource(mgr);
        result
    }

    /// Prepares the actions of a mission's result (`missions.md` §6.6
    /// "Running actions"); [`Self::run_mission_actions`] runs them.
    pub fn mission_actions(&mut self, identifier: &str, actions: &Group) -> Option<ResultActions> {
        if actions.is_empty() {
            return None;
        }
        // Without an event the generator of a `MissionAction` has a random
        // seed (`event-actions.md` §8.2).
        self.events()?;
        let mut unsynced = self.world_mut().resource_mut::<crate::sim::Unsynced>();
        let seed = unsynced.0.next_int();
        let mut mgr = self.events_mut()?;
        let sh = &mut mgr.shared;
        sh.mission_generator = Some(MtRandom::from_u32(seed as u32));
        Some(ResultActions {
            ev: EvCtx {
                uid: 0,
                prefab: action_owner(identifier),
                targets: Default::default(),
                state: abyssal_content::events::actions::EventState::Incomplete,
                finished: false,
                gotos: HashMap::default(),
                mission: None,
                plot: None,
            },
            nodes: actions.iter().map(|d| Node::new(d, sh)).collect(),
            at: 0,
            budget: RESULT_ACTION_BUDGET,
        })
    }

    /// Runs the actions of a mission's result. What they ask of the campaign
    /// is in the campaign events afterwards; true = one of them waits for an
    /// answer, and they go on with the next call.
    pub fn run_mission_actions(&mut self, run: &mut ResultActions) -> bool {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return false;
        };
        let mut waits = false;
        while let Some(n) = run.nodes.get_mut(run.at) {
            let mut cx = Cx {
                sim: self,
                sh: &mut mgr.shared,
                ev: &mut run.ev,
                dt: 1.0,
            };
            if run.budget == 0 || n.finished(&mut cx).0 {
                run.at += 1;
                continue;
            }
            n.update(&mut cx);
            run.budget -= 1;
            waits = mgr.shared.questions.iter().any(|(_, a)| a.is_none())
                || mgr.shared.talks.iter().any(|(_, a)| a.is_none());
            if waits {
                // The answer takes no time.
                run.budget += 1;
                break;
            }
        }
        // Events they trigger start with the next update.
        super::apply_requests(self, &mut mgr, &mut []);
        self.world_mut().insert_resource(mgr);
        waits
    }

    /// Evaluates the `CompleteCheckDataAction` of a mission.
    pub fn mission_data_check(&self, check: &Check) -> bool {
        let Check::Data {
            identifier,
            condition,
            force_string,
            against_metadata,
            ..
        } = check
        else {
            return false;
        };
        self.events().is_some_and(|m| {
            super::actions::check_data(
                identifier,
                condition,
                *force_string,
                *against_metadata,
                None,
                &m.shared,
            )
        })
    }

    /// Gives a `MissionAction` its generator back after the campaign drew
    /// from it.
    pub fn return_mission_generator(&mut self, action: u32, generator: MtRandom) {
        if let Some(mut m) = self.events_mut() {
            m.shared.generators.retain(|(k, _)| *k != action);
            m.shared.generators.push((action, generator));
        }
    }

    /// Ends the events about opening the way to the next biome (nobody has to
    /// be asked any more); true when there was one.
    pub fn finish_path_events(&mut self) -> bool {
        let Some(mut mgr) = self.world_mut().remove_resource::<EventManager>() else {
            return false;
        };
        let mut found = false;
        for e in &mut mgr.active {
            if e.prefab.unlock_path_event
                && let Some(s) = e.scripted_mut()
                && !s.ctx.finished
            {
                s.ctx.finished = true;
                found = true;
            }
        }
        self.world_mut().insert_resource(mgr);
        found
    }

    /// Answers a question an event asked the campaign.
    pub fn answer_event_question(&mut self, action: u32, answer: bool) {
        if let Some(mut m) = self.events_mut() {
            let asked = m.shared.questions.iter_mut();
            for (_, a) in asked.filter(|(k, _)| *k == action) {
                *a = Some(answer);
            }
        }
    }

    /// The factions' standing changed during the round.
    pub fn set_faction_reputations(&mut self, factions: Vec<FactionReputation>) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<NpcState>() {
            s.factions = factions;
        }
    }
}
