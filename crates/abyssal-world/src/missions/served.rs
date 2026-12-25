// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a server does for the missions of a lobby round beside playing them: it answers the events
//! of the round, and it ends the round when a mission is decided, because nobody has to get
//! anywhere afterwards.
//!
//! Rules: `docs/specs/net-missions.md` §5.3, §8; for a campaign `docs/specs/net-campaign.md`
//! §13.5.

use abyssal_content::missions::prefab::ResultCondition;
use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_sim::{EntityId, Simulation};

use super::{Runtime, encounter, monster, outpost};
use crate::campaign::round_state::{self, RoundNotice, drain_events, exit_input};
use crate::campaign::{SessionSignal, TransitionKind};
use crate::round::{RoundContent, RoundView};

/// Seconds from the decision to the end of the round.
const END_DELAY: f32 = 5.0;

/// Why an outpost is lost (`OutpostDestroyedState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutpostLoss {
    /// It is not.
    #[default]
    None = 0,
    /// Its reactor is destroyed.
    Reactor = 1,
    /// Too few of its people are left.
    People = 2,
    /// It is full of water.
    Water = 3,
}

/// Watches whether the missions of a lobby round are decided.
#[derive(Debug, Clone, Default)]
pub struct Judge {
    /// Seconds since a mission was decided.
    decided_for: f32,
    /// The submarine was docked to the start outpost when the round began.
    docked: Option<bool>,
    /// The start outpost's reactor, and how many lived there.
    outpost: Option<(Option<EntityId>, usize)>,
    /// Why the outpost is lost.
    pub loss: OutpostLoss,
}

/// How a mission ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    /// It succeeded.
    pub completed: bool,
    /// It failed.
    pub failed: bool,
    /// Why the outpost was lost.
    pub loss: OutpostLoss,
}

/// One tick of the server's missions. True when the round is over because of them.
pub fn update(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    judge: &mut Judge,
    dt: f32,
) -> bool {
    round.campaign.duration += dt;
    round.campaign.ticks += 1;
    drain_events(round, content, None);
    super::update(round, content, dt);
    super::result::run_outcomes(round, content);
    // Nobody looks at this machine: what a player would read goes to the log.
    log_notices(round);
    judge.decided(round, dt)
}

/// One tick of a server's campaign round: what a player who plays alone sees
/// happen, except that nobody looks at this machine.
pub fn campaign(round: &mut RoundView<'_>, content: &RoundContent, dt: f32) -> SessionSignal {
    let signal = round_state::update(round, content, dt);
    log_notices(round);
    signal
}

fn log_notices(round: &mut RoundView<'_>) {
    for notice in round.campaign.take_notices() {
        if let RoundNotice::Box(b) = notice {
            tracing::info!("mission message: {} - {}", b.header, b.text);
        }
    }
}

/// How the missions of a round that has ended stand.
#[must_use]
pub fn outcomes(missions: &super::RoundMissions, loss: OutpostLoss) -> Vec<Outcome> {
    { missions.list.iter() }
        .map(|m| Outcome {
            completed: m.mission.completed,
            failed: m.mission.failed,
            loss,
        })
        .collect()
}

/// Ends the missions of the round; how each ended.
pub fn end(round: &mut RoundView<'_>, content: &RoundContent, judge: &Judge) -> Vec<Outcome> {
    round.sim.run_round_end_actions();
    super::end(round, content, TransitionKind::None);
    round.campaign.take_notices();
    outcomes(&round.campaign.missions, judge.loss)
}

impl Judge {
    fn decided(&mut self, round: &RoundView<'_>, dt: f32) -> bool {
        let main = round.info.main_sub;
        let start = round.level.start_outpost;
        let docked = start.is_some_and(|o| round.sim.docked_to(main).contains(&o));
        let was_docked = *self.docked.get_or_insert(docked);
        if self.outpost.is_none()
            && let Some(o) = start
        {
            let mut reactors = round.sim.items_with_tag("reactor");
            reactors.retain(|&r| round.sim.submarine_of_item(r) == Some(o));
            self.outpost = Some((reactors.first().copied(), round.sim.outpost_dwellers()));
        }
        let outpost_level = round.campaign.level.data.as_ref();
        let outpost_level =
            outpost_level.is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
        let mut decided = false;
        for m in &round.campaign.missions.list {
            let (state, prefab) = (m.mission.state, &m.mission.prefab);
            match &m.runtime {
                Runtime::Combat(_) => decided |= state > 0,
                Runtime::Outpost(_) if state == outpost::HOSTAGES_KILLED => decided = true,
                Runtime::Outpost(_) if state == outpost::DONE => {
                    // The crew may still look around until it casts off.
                    let here = exit_input(round).at_start_exit(main);
                    if !here || (was_docked && !docked) {
                        return true;
                    }
                }
                Runtime::Monster(_) => {
                    let lost = self.lost(round.sim, start, prefab);
                    decided |= lost || (state >= monster::DONE && outpost_level);
                }
                Runtime::Encounter(_) => {
                    let lost = self.lost(round.sim, start, prefab);
                    decided |= lost || state >= encounter::DONE;
                }
                _ => {}
            }
        }
        if decided {
            self.decided_for += dt;
        }
        self.decided_for > END_DELAY
    }

    /// The mission fails because the start outpost is lost.
    fn lost(&mut self, sim: &Simulation, sub: Option<usize>, prefab: &MissionPrefab) -> bool {
        if prefab.failure_condition != ResultCondition::OutpostDestroyed {
            return false;
        }
        let (Some(sub), Some((reactor, people))) = (sub, self.outpost) else {
            return false;
        };
        let [left, water] = prefab.outpost_destroyed_thresholds;
        let broken = |r| sim.mission_item(r).is_none_or(|i| i.condition <= 0.0);
        let loss = if reactor.is_some_and(broken) {
            OutpostLoss::Reactor
        } else if people > 0 && (sim.outpost_dwellers() as f32 / people as f32) < left {
            OutpostLoss::People
        } else if sim.flooded_share(sub) > water {
            OutpostLoss::Water
        } else {
            return false;
        };
        self.loss = loss;
        true
    }
}

/// Players may come back during a round with this mission.
#[must_use]
pub fn allows_respawning(prefab: &MissionPrefab) -> bool {
    let combat = super::combat::Rules::of(prefab);
    prefab.class != Some(MissionClass::AbandonedOutpost) && combat.is_none_or(|c| c.respawning)
}
