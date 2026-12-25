// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions in a multiplayer round. The server plays them like a single-player round and says what
//! they brought; a client creates nothing itself, but takes what the server has created and shows
//! how the missions stand.
//!
//! Rules: `docs/specs/net-missions.md` §4, §5.
//!
//! The network layer turns [`Brought`] into bytes and back. Both directions go through the same
//! type, so a client's mission knows the same things as the server's.

use abyssal_content::missions::MissionClass;
use abyssal_sim::sim::level_items::LevelItemRecord;
use abyssal_sim::{EntityId, Simulation};

use super::{
    Facts, RoundMission, RoundMissions, Runtime, class_message, encounter, encounter_journey,
    escort_setting, monster, notice_state, outpost, salvage, salvage_message, start_message,
    unhide,
};
use crate::level::math::Vec2;
use crate::map::missions::Mission;
use crate::missions::monster::Monster;
use crate::round::{RoundContent, RoundView};

/// What a mission has brought into the round and what counts for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Brought {
    /// Nothing of its own.
    #[default]
    Nothing,
    /// Crates and their contents.
    Cargo(Vec<EntityId>),
    /// The things and people of an abandoned outpost.
    Outpost {
        /// Items the mission created.
        items: Vec<EntityId>,
        /// Everybody.
        people: Vec<EntityId>,
        /// Those to beat.
        kill: Vec<EntityId>,
        /// Those to save.
        rescue: Vec<EntityId>,
    },
    /// A place to clear.
    Eliminate {
        /// Targets that were there.
        existing: Vec<EntityId>,
        /// Creatures the mission added.
        spawned: Vec<EntityId>,
    },
    /// The last boss.
    End {
        /// The boss.
        boss: Option<EntityId>,
        /// Its companions.
        minions: Vec<EntityId>,
    },
    /// Passengers.
    Escort {
        /// Everybody.
        people: Vec<EntityId>,
        /// Those with plans of their own.
        terrorists: Vec<EntityId>,
    },
    /// Minerals.
    Mineral {
        /// The caves with some of them.
        caves: Vec<usize>,
        /// Per wanted kind what has grown.
        grown: Vec<Vec<EntityId>>,
        /// Per wanted kind everything of it in the level.
        relevant: Vec<(String, Vec<EntityId>)>,
    },
    /// Monsters.
    Monster(Vec<EntityId>),
    /// A nest.
    Nest {
        /// Its cave.
        cave: Option<usize>,
        /// Where it is.
        position: [f32; 2],
        /// The eggs.
        items: Vec<EntityId>,
    },
    /// Items to find.
    Salvage {
        /// People and creatures beside them.
        people: Vec<EntityId>,
        /// The targets in their order; `None`: there is no item.
        targets: Vec<Option<Salvaged>>,
    },
    /// A ruin to scan.
    Scan {
        /// The scanners and what they came in.
        items: Vec<EntityId>,
        /// Waypoints to scan, and whether that is done.
        spots: Vec<(EntityId, bool)>,
    },
    /// The crew of a submarine; nobody if another mission has the submarine.
    Encounter(Vec<EntityId>),
}

/// An item to salvage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Salvaged {
    /// The item.
    pub item: EntityId,
    /// It was in the level already.
    pub existing: bool,
    /// The target it is in.
    pub parent: Option<EntityId>,
    /// The status effects that ran at the start: which list, which of it.
    pub effects: Vec<(u8, u8)>,
}

/// What a server tells of a mission's progress beside its state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Progress {
    /// Nothing.
    #[default]
    None,
    /// How far every item is ([`salvage::Retrieval`]).
    Salvage(Vec<u8>),
    /// The places to scan.
    Scan(Vec<(EntityId, bool)>),
    /// How a fight stands.
    Combat(super::combat::Standing),
}

impl RoundMission {
    /// What the mission has brought.
    #[must_use]
    pub fn brought(&self) -> Brought {
        match &self.runtime {
            Runtime::Cargo(x) => Brought::Cargo(x.items.clone()),
            Runtime::Monster(x) => Brought::Monster(x.monsters.clone()),
            Runtime::Escort(x) => Brought::Escort {
                people: x.characters.clone(),
                terrorists: x.terrorists.clone(),
            },
            Runtime::Salvage(x) => x.brought(),
            Runtime::Nest(x) => Brought::Nest {
                cave: x.cave,
                position: x.position,
                items: x.items(),
            },
            Runtime::Mineral(x) => x.brought(&self.mission.prefab),
            Runtime::Outpost(x) => Brought::Outpost {
                items: x.spawned.clone(),
                people: x.people.all.clone(),
                kill: x.people.kill.clone(),
                rescue: x.people.rescue.clone(),
            },
            Runtime::Scan(x) => Brought::Scan {
                items: x.items.clone(),
                spots: x.told_spots(),
            },
            Runtime::Eliminate(x) => x.brought(),
            Runtime::End(x) => Brought::End {
                boss: x.boss,
                minions: x.minions.clone(),
            },
            Runtime::Encounter(x) => Brought::Encounter(x.crew.clone()),
            Runtime::Beacon(_)
            | Runtime::GoTo
            | Runtime::Custom
            | Runtime::Combat(_)
            | Runtime::Later => Brought::Nothing,
        }
    }

    /// What clients hear of its progress.
    #[must_use]
    pub fn progress(&self) -> Progress {
        match &self.runtime {
            Runtime::Salvage(x) => Progress::Salvage(x.told_states()),
            Runtime::Scan(x) => Progress::Scan(x.told_spots()),
            Runtime::Combat(x) => Progress::Combat(x.standing.clone()),
            _ => Progress::None,
        }
    }
}

impl Brought {
    /// The entities the mission has created, without what the characters carry.
    fn created(&self) -> Vec<EntityId> {
        match self {
            Self::Nothing => Vec::new(),
            Self::Cargo(all) | Self::Monster(all) | Self::Encounter(all) => all.clone(),
            Self::Outpost { items, people, .. } => [items.as_slice(), people].concat(),
            Self::Eliminate { spawned, .. } => spawned.clone(),
            Self::End { boss, minions } => boss.iter().chain(minions).copied().collect(),
            Self::Escort { people, .. } => people.clone(),
            Self::Mineral { grown, .. } => grown.concat(),
            Self::Nest { items, .. } | Self::Scan { items, .. } => items.clone(),
            Self::Salvage { people, targets } => {
                let made = { targets.iter().flatten() }.filter(|t| !t.existing);
                { people.iter().copied() }
                    .chain(made.map(|t| t.item))
                    .collect()
            }
        }
    }
}

/// The largest id of what the missions have created, with what everybody carries: the respawn
/// shuttle's ids follow it (§3.2).
#[must_use]
pub fn last_id(sim: &Simulation, missions: &RoundMissions) -> Option<EntityId> {
    { missions.list.iter() }
        .flat_map(|m| m.brought().created())
        .flat_map(|id| std::iter::once(id).chain(sim.carried_items(id)))
        .max()
}

/// A mineral the server's mission has grown on a wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grown {
    /// Its id.
    pub id: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// Where its middle is (px).
    pub position: [f32; 2],
    /// How it is turned (rad).
    pub rotation: f32,
}

/// Hangs the server's minerals on the walls of a client's level.
pub fn grow(round: &mut RoundView<'_>, content: &RoundContent, minerals: &[Grown]) {
    let record = |m: &Grown| {
        let prefab = content.prefabs.items.get(m.prefab)?;
        let [w, h] = prefab.size.map(|s| (s * prefab.scale) as i32);
        let rect = abyssal_sim::Rect {
            x: (m.position[0] - w as f32 / 2.0) as i32,
            y: (m.position[1] + h as f32 / 2.0) as i32,
            w,
            h,
        };
        let at = Vec2::new(m.position[0], m.position[1]);
        let level = round.level.level.as_deref();
        Some(LevelItemRecord {
            id: m.id,
            prefab: m.prefab,
            rect,
            rotation: m.rotation,
            attached: prefab.attachable,
            body_angle: 0.0,
            host_wall: level.and_then(|l| l.host_wall(at)),
        })
    };
    let records: Vec<_> = minerals.iter().filter_map(record).collect();
    round.sim.grow_told_resources(records);
}

/// Prepares the missions of a client's round for what the server is going to tell of them: what
/// follows from the content and the seeds alone.
pub fn prepare(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    encounters: &[Option<encounter::Loaded>],
    crew_size: [i32; 2],
) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    missions.crew_size = Some(crew_size);
    let facts = Facts::of(round, missions.crew_size);
    let mut plans: Vec<super::cargo::Plan> = Vec::new();
    for (i, m) in missions.list.iter_mut().enumerate() {
        let prefab = std::sync::Arc::clone(&m.mission.prefab);
        unhide(round, content, &prefab);
        m.runtime = match prefab.class {
            Some(MissionClass::Cargo) => {
                let prior: Vec<_> = plans.iter().collect();
                let cargo =
                    super::cargo::Cargo::expected(&prefab, round.sim, facts.main_sub, &prior);
                plans.push(cargo.plan.clone());
                Runtime::Cargo(cargo)
            }
            Some(MissionClass::Monster) => Runtime::Monster(Box::new(Monster::expected(&prefab))),
            Some(MissionClass::Escort) => Runtime::Escort(Box::default()),
            Some(MissionClass::Salvage) => {
                let seed = super::salvage_seed(round, &m.mission);
                Runtime::Salvage(Box::new(salvage::Salvage::expected(&prefab, &seed)))
            }
            Some(MissionClass::AbandonedOutpost) => Runtime::Outpost(Box::default()),
            Some(MissionClass::Beacon) => {
                Runtime::Beacon(Box::new(super::beacon::Beacon::start(&prefab)))
            }
            Some(MissionClass::Nest) => {
                Runtime::Nest(Box::new(super::nest::Nest::expected(&prefab)))
            }
            Some(MissionClass::Mineral) => Runtime::Mineral(Box::new(
                super::mineral::Mineral::expected(&prefab, content),
            )),
            Some(MissionClass::Scan) => Runtime::Scan(Box::default()),
            Some(MissionClass::EliminateTargets) => Runtime::Eliminate(Box::default()),
            Some(MissionClass::End) => Runtime::End(Box::default()),
            Some(MissionClass::SubmarineEncounter) => {
                let place = facts.place(content, round.records, round.level);
                let loaded = encounters.get(i).and_then(Option::as_ref);
                let journey = encounter_journey(&m.mission, Some(1));
                Runtime::Encounter(Box::new(encounter::Encounter::expected(
                    &prefab, loaded, journey, round.sim, &place,
                )))
            }
            Some(MissionClass::GoTo) => Runtime::GoTo,
            Some(MissionClass::Custom) => Runtime::Custom,
            Some(MissionClass::Combat) => {
                let place = facts.place(content, round.records, round.level);
                super::start_combat(&prefab, round.sim, &place)
            }
            None => Runtime::Later,
        };
    }
    round.campaign.missions = missions;
}

/// The server has said what mission `index` brought: its things exist now.
pub fn receive(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    index: usize,
    state: i32,
    brought: Brought,
) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    let facts = Facts::of(round, missions.crew_size);
    if let Some(m) = missions.list.get_mut(index) {
        m.mission.state = state;
        take(round, content, m, &facts, brought);
    }
    round.campaign.missions = missions;
}

fn take(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    m: &mut RoundMission,
    facts: &Facts,
    brought: Brought,
) {
    let RoundMission {
        runtime,
        mission: Mission { prefab, .. },
        ..
    } = m;
    let place = facts.place(content, round.records, round.level);
    let sim = &mut *round.sim;
    match (runtime, brought) {
        (Runtime::Cargo(x), Brought::Cargo(items)) => x.items = items,
        (
            Runtime::Outpost(x),
            Brought::Outpost {
                items,
                people,
                kill,
                rescue,
            },
        ) => x.receive(prefab, sim, &place, items, [people, kill, rescue]),
        (Runtime::Eliminate(x), Brought::Eliminate { existing, spawned }) => {
            x.receive(sim, &existing, spawned);
        }
        (Runtime::End(x), Brought::End { boss, minions }) => x.receive(prefab, sim, boss, minions),
        (Runtime::Escort(x), Brought::Escort { people, terrorists }) => {
            x.receive(
                prefab,
                sim,
                &escort_setting(content, facts),
                people,
                terrorists,
            );
        }
        (
            Runtime::Mineral(x),
            Brought::Mineral {
                caves,
                grown,
                relevant,
            },
        ) => x.receive(sim, caves, grown, relevant),
        (Runtime::Monster(x), Brought::Monster(monsters)) => {
            x.receive(sim, facts.outpost_level, monsters);
        }
        (
            Runtime::Nest(x),
            Brought::Nest {
                cave,
                position,
                items,
            },
        ) => x.receive(prefab, sim, &place, (cave, position), &items),
        (Runtime::Salvage(x), Brought::Salvage { people, targets }) => {
            x.receive(prefab, sim, people, targets);
        }
        (Runtime::Scan(x), Brought::Scan { items, spots }) => {
            x.items = items;
            x.told(sim, &spots);
        }
        (Runtime::Encounter(x), Brought::Encounter(crew)) => x.crew = crew,
        (_, Brought::Nothing) => {}
        (_, other) => tracing::warn!("mission {}: {other:?} is not of it", prefab.identifier),
    }
}

/// Everything the missions brought is there: the player hears of them.
pub fn announce(round: &mut RoundView<'_>, content: &RoundContent) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    let mut order: Vec<usize> = (0..missions.list.len()).collect();
    order.sort_by_key(|&i| missions.list[i].mission.prefab.side_objective);
    for i in order {
        start_message(round, content, &mut missions.list[i]);
    }
    round.campaign.missions = missions;
}

/// The server says how mission `index` stands.
pub fn progress(
    round: &mut RoundView<'_>,
    content: &RoundContent,
    index: usize,
    state: i32,
    progress: &Progress,
) {
    let mut missions = std::mem::take(&mut round.campaign.missions);
    if let Some(m) = missions.list.get_mut(index) {
        let before = std::mem::replace(&mut m.mission.state, state);
        if before != state {
            tracing::info!(
                "mission {}: state {before} → {state}",
                m.mission.prefab.identifier
            );
            start_message(round, content, m);
            notice_state(round, content, m);
            if state == outpost::HOSTAGES_KILLED && matches!(m.runtime, Runtime::Outpost(_)) {
                class_message(round, content, &m.mission, "hostageskilledmessage");
            }
            if let Runtime::End(x) = &mut m.runtime {
                x.changed(state);
            }
        }
        match (&mut m.runtime, progress) {
            (Runtime::Salvage(x), Progress::Salvage(states)) => {
                for message in x.told(round.sim, states) {
                    salvage_message(round, content, &m.mission, message);
                }
            }
            (Runtime::Scan(x), Progress::Scan(spots)) => x.told(round.sim, spots),
            (Runtime::Combat(x), Progress::Combat(standing)) => x.standing.clone_from(standing),
            _ => {}
        }
    }
    round.campaign.missions = missions;
}

/// What a client itself does for the missions in a tick: only what it shows.
pub fn update(round: &mut RoundView<'_>, content: &RoundContent, dt: f32) {
    round.campaign.duration += dt;
    round.campaign.ticks += 1;
    if round.campaign.missions.list.is_empty() {
        return;
    }
    let mut missions = std::mem::take(&mut round.campaign.missions);
    let facts = Facts::of(round, missions.crew_size);
    for m in &mut missions.list {
        if let Runtime::Monster(x) = &mut m.runtime {
            let near = monster::reference(round.sim, facts.main_sub);
            x.show(round.sim, m.mission.state, near, dt);
        }
        if let Runtime::Combat(x) = &mut m.runtime {
            x.look_for_enemy(round.sim, dt);
        }
    }
    round.campaign.missions = missions;
    if round.campaign.ticks % 15 == 1 {
        let markers = super::markers(round, content);
        round.sim.set_mission_markers(markers);
        super::show_in_hud(round);
    }
}

/// Which team has won, as the server says with the end of the round.
pub fn winner(missions: &mut RoundMissions, team: Option<abyssal_content::jobs::Team>) {
    for m in &mut missions.list {
        if let Runtime::Combat(x) = &mut m.runtime {
            x.winner = team;
        }
    }
}

/// How a mission ended, as the server says with the end of the round.
pub fn result(missions: &mut RoundMissions, index: usize, completed: bool, failed: bool) {
    if let Some(m) = missions.list.get_mut(index) {
        (m.mission.completed, m.mission.failed) = (completed, failed);
    }
}
