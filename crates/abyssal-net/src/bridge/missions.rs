// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Missions between the wire and the round: a server describes what its missions brought, a client
//! creates it.
//!
//! Rules: `docs/specs/net-missions.md` §4, §5.

use std::sync::Arc;

use abyssal_content::missions::{MissionClass, MissionPrefab};
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::missions::combat::{Party, Standing, Tally};
use abyssal_world::missions::told::{self, Brought, Grown, Progress, Salvaged};
use abyssal_world::missions::{RoundMission, RoundMissions};
use abyssal_world::round::{BuiltRound, RoundContent, mission_mode};

use super::spawns::{SubIds, character_spawn, item_spawn, spawn_character, spawn_item};
use crate::codec::Var;
use crate::entity_spawner::{CharacterSpawn, ItemPlacement, ItemSpawn};
use crate::error::{NetError, NetResult};
use crate::mission_messages::{
    BotTally, ClientTally, CombatState, Escortee, ExecutedEffect, GrownMinerals, MissionData,
    MissionDetail, MissionShape, MissionStart, MissionUpdate, OutpostPerson, Passenger,
    RelevantMinerals, SalvageItem, SalvageTarget, ScanSpot,
};

/// The number of "no cave".
const NO_CAVE: u8 = u8::MAX;

/// What reading the data of these missions takes.
pub fn shapes(
    content: &RoundContent,
    prefabs: &[Arc<MissionPrefab>],
) -> NetResult<Vec<MissionShape>> {
    let counts = mission_mode::target_counts(content, prefabs)
        .map_err(|e| NetError::Malformed(e.to_string()))?;
    Ok(shapes_with(prefabs.iter(), counts))
}

/// The same with the number of targets that is known already.
#[must_use]
pub fn shapes_with<'a>(
    prefabs: impl Iterator<Item = &'a Arc<MissionPrefab>>,
    counts: Vec<usize>,
) -> Vec<MissionShape> {
    { prefabs.zip(counts) }
        .map(|(p, count)| MissionShape {
            class: p.class,
            count,
        })
        .collect()
}

/// The number of limb healths of every species of the content.
pub fn limb_healths(content: &RoundContent) -> impl Fn(&str, &str) -> i32 {
    let characters = Arc::clone(&content.characters);
    move |species: &str, seed: &str| {
        let limbs = characters
            .get(species)
            .map(|p| p.health_config(seed).limbs.len());
        limbs.and_then(|n| i32::try_from(n).ok()).unwrap_or(1)
    }
}

// ---- the server ----

struct Describe<'a> {
    sim: &'a Simulation,
    content: &'a RoundContent,
    subs: &'a SubIds,
}

impl Describe<'_> {
    /// Items that are still there.
    fn items(&self, ids: &[EntityId]) -> Vec<ItemSpawn> {
        ids.iter()
            .filter_map(|i| item_spawn(self.sim, self.content, self.subs, i.0))
            .collect()
    }

    fn characters(&self, ids: &[EntityId]) -> Vec<CharacterSpawn> {
        ids.iter()
            .filter_map(|c| character_spawn(self.sim, c.0, None))
            .collect()
    }

    fn passenger(&self, id: EntityId) -> Option<Passenger> {
        Some(Passenger {
            character: character_spawn(self.sim, id.0, None)?,
            items: self.items(&self.sim.carried_items(id)),
        })
    }

    fn passengers(&self, ids: &[EntityId]) -> Vec<Passenger> {
        ids.iter().filter_map(|&c| self.passenger(c)).collect()
    }

    fn salvage_target(&self, t: &Salvaged) -> Option<SalvageTarget> {
        let item = if t.existing {
            self.sim.net_item(t.item)?;
            SalvageItem::Existing(t.item.0)
        } else {
            let item = item_spawn(self.sim, self.content, self.subs, t.item.0)?;
            SalvageItem::Made {
                item: Box::new(item),
                parent: t.parent.map_or(0, |p| p.0),
            }
        };
        let effects = { t.effects.iter() }
            .map(|&(list, effect)| ExecutedEffect { list, effect })
            .collect();
        Some(SalvageTarget { item, effects })
    }

    fn data(&self, brought: &Brought) -> MissionData {
        match brought {
            Brought::Nothing => MissionData::Nothing,
            Brought::Cargo(items) => MissionData::Cargo(self.items(items)),
            Brought::Outpost {
                items,
                people,
                kill,
                rescue,
            } => {
                let person = |&c: &EntityId| {
                    Some(OutpostPerson {
                        who: self.passenger(c)?,
                        kill: kill.contains(&c),
                        rescue: rescue.contains(&c),
                    })
                };
                MissionData::Outpost {
                    items: self.items(items),
                    people: people.iter().filter_map(person).collect(),
                }
            }
            Brought::Eliminate { existing, spawned } => MissionData::Eliminate {
                existing: existing.iter().map(|e| e.0).collect(),
                spawned: self.characters(spawned),
            },
            Brought::End { boss, minions } => MissionData::End {
                boss: Box::new(
                    { boss.and_then(|b| character_spawn(self.sim, b.0, None)) }.unwrap_or_default(),
                ),
                minions: self.characters(minions),
            },
            Brought::Escort { people, terrorists } => {
                let escortee = |&c: &EntityId| {
                    Some(Escortee {
                        who: self.passenger(c)?,
                        terrorist: terrorists.contains(&c),
                    })
                };
                MissionData::Escort(people.iter().filter_map(escortee).collect())
            }
            Brought::Mineral {
                caves,
                grown,
                relevant,
            } => MissionData::Mineral {
                caves: { caves.iter() }
                    .map(|&c| u8::try_from(c).unwrap_or(NO_CAVE))
                    .collect(),
                grown: { grown.iter() }
                    .map(|items| GrownMinerals {
                        rotation: { items.first() }
                            .and_then(|&i| self.sim.level_item_rotation(i))
                            .unwrap_or(0.0),
                        items: self.items(items),
                    })
                    .collect(),
                relevant: { relevant.iter() }
                    .map(|(identifier, items)| RelevantMinerals {
                        identifier: identifier.clone(),
                        items: items.iter().map(|i| i.0).collect(),
                    })
                    .collect(),
            },
            Brought::Monster(all) => MissionData::Monster(self.characters(all)),
            Brought::Nest {
                cave,
                position,
                items,
            } => MissionData::Nest {
                cave: { cave.and_then(|c| u8::try_from(c).ok()) }.unwrap_or(NO_CAVE),
                position: *position,
                items: self.items(items),
            },
            Brought::Salvage { people, targets } => MissionData::Salvage {
                people: self.passengers(people),
                targets: { targets.iter() }
                    .map(|t| t.as_ref().and_then(|t| self.salvage_target(t)))
                    .collect(),
            },
            Brought::Scan { items, spots } => MissionData::Scan {
                items: self.items(items),
                spots: spots.iter().map(spot).collect(),
            },
            Brought::Encounter(crew) => MissionData::Encounter(self.passengers(crew)),
        }
    }
}

fn spot(&(waypoint, scanned): &(EntityId, bool)) -> ScanSpot {
    ScanSpot {
        waypoint: waypoint.0,
        scanned,
    }
}

/// The shape of a mission of a running round.
fn shape_of(m: &RoundMission, brought: &Brought) -> MissionShape {
    MissionShape {
        class: m.mission.prefab.class,
        count: match brought {
            Brought::Salvage { targets, .. } => targets.len(),
            Brought::Mineral { grown, .. } => grown.len(),
            _ => 0,
        },
    }
}

/// What the missions of a server's round brought, as things are now, and how to write it.
#[must_use]
pub fn starts(
    sim: &Simulation,
    content: &RoundContent,
    subs: &SubIds,
    missions: &RoundMissions,
) -> Vec<(MissionShape, MissionStart)> {
    let describe = Describe { sim, content, subs };
    { missions.list.iter() }
        .map(|m| {
            let brought = m.brought();
            let start = MissionStart {
                state: m.mission.state,
                data: describe.data(&brought),
            };
            (shape_of(m, &brought), start)
        })
        .collect()
}

/// How a mission of a server's round stands, for a `Mission` message.
#[must_use]
pub fn mission_update(index: usize, m: &RoundMission) -> MissionUpdate {
    MissionUpdate {
        index: u8::try_from(index).unwrap_or(u8::MAX),
        state: m.mission.state,
        detail: match m.progress() {
            Progress::None => MissionDetail::None,
            Progress::Salvage(states) => MissionDetail::Salvage(states),
            Progress::Scan(spots) => MissionDetail::Scan(spots.iter().map(spot).collect()),
            Progress::Combat(standing) => MissionDetail::Combat(combat_state(&standing)),
        },
    }
}

fn combat_state(standing: &Standing) -> CombatState {
    let mut state = CombatState {
        scores: standing
            .scores
            .map(|s| s.clamp(0, i32::from(u16::MAX)) as u16),
        ..CombatState::default()
    };
    for t in &standing.tallies {
        let (deaths, kills) = (Var(t.deaths), Var(t.kills));
        match t.who {
            Party::Client(client) => state.clients.push(ClientTally {
                client,
                deaths,
                kills,
            }),
            Party::Bot(info) => state.bots.push(BotTally {
                info,
                deaths,
                kills,
            }),
        }
    }
    state
}

fn standing(state: &CombatState) -> Standing {
    let clients = { state.clients.iter() }.map(|t| (Party::Client(t.client), t.deaths, t.kills));
    let bots = { state.bots.iter() }.map(|t| (Party::Bot(t.info), t.deaths, t.kills));
    Standing {
        scores: state.scores.map(i32::from),
        tallies: clients
            .chain(bots)
            .map(|(who, deaths, kills)| Tally {
                who,
                deaths: deaths.0,
                kills: kills.0,
            })
            .collect(),
    }
}

// ---- the client ----

struct Create<'a> {
    sim: &'a mut Simulation,
    content: &'a RoundContent,
    subs: &'a SubIds,
}

impl Create<'_> {
    fn items(&mut self, items: &[ItemSpawn]) -> Vec<EntityId> {
        for item in items {
            spawn_item(self.sim, self.content, self.subs, item);
        }
        items.iter().map(|i| EntityId(i.entity_id)).collect()
    }

    fn character(&mut self, c: &CharacterSpawn) -> EntityId {
        spawn_character(self.sim, self.content, c);
        EntityId(c.entity_id)
    }

    fn passenger(&mut self, p: &Passenger) -> EntityId {
        let id = self.character(&p.character);
        self.items(&p.items);
        id
    }

    fn salvage_target(&mut self, t: &SalvageTarget) -> Salvaged {
        let (item, existing, parent) = match &t.item {
            SalvageItem::Existing(id) => (EntityId(*id), true, 0),
            SalvageItem::Made { item, parent } => {
                self.items(std::slice::from_ref(&**item));
                (EntityId(item.entity_id), false, *parent)
            }
        };
        Salvaged {
            item,
            existing,
            parent: (parent != 0).then_some(EntityId(parent)),
            effects: t.effects.iter().map(|e| (e.list, e.effect)).collect(),
        }
    }

    /// Creates everything but minerals, which hang on the walls.
    fn data(&mut self, data: &MissionData) -> Brought {
        let ids = |list: &[u16]| list.iter().copied().map(EntityId).collect::<Vec<_>>();
        match data {
            MissionData::Nothing => Brought::Nothing,
            MissionData::Cargo(items) => Brought::Cargo(self.items(items)),
            MissionData::Outpost { items, people } => {
                let items = self.items(items);
                let (mut all, mut kill, mut rescue) = (Vec::new(), Vec::new(), Vec::new());
                for p in people {
                    let id = self.passenger(&p.who);
                    all.push(id);
                    if p.kill {
                        kill.push(id);
                    }
                    if p.rescue {
                        rescue.push(id);
                    }
                }
                Brought::Outpost {
                    items,
                    people: all,
                    kill,
                    rescue,
                }
            }
            MissionData::Eliminate { existing, spawned } => Brought::Eliminate {
                existing: { ids(existing).into_iter() }
                    .filter(|e| !e.is_null())
                    .collect(),
                spawned: spawned.iter().map(|c| self.character(c)).collect(),
            },
            MissionData::End { boss, minions } => Brought::End {
                boss: Some(self.character(boss)),
                minions: minions.iter().map(|c| self.character(c)).collect(),
            },
            MissionData::Escort(people) => {
                let all: Vec<EntityId> = people.iter().map(|p| self.passenger(&p.who)).collect();
                let terrorists = { all.iter().zip(people) }
                    .filter(|(_, p)| p.terrorist)
                    .map(|(id, _)| *id)
                    .collect();
                Brought::Escort {
                    people: all,
                    terrorists,
                }
            }
            MissionData::Mineral {
                caves,
                grown,
                relevant,
            } => Brought::Mineral {
                caves: { caves.iter() }
                    .filter(|c| **c != NO_CAVE)
                    .map(|&c| usize::from(c))
                    .collect(),
                grown: { grown.iter() }
                    .map(|g| g.items.iter().map(|i| EntityId(i.entity_id)).collect())
                    .collect(),
                relevant: { relevant.iter() }
                    .map(|r| (r.identifier.clone(), ids(&r.items)))
                    .collect(),
            },
            MissionData::Monster(all) => {
                Brought::Monster(all.iter().map(|c| self.character(c)).collect())
            }
            MissionData::Nest {
                cave,
                position,
                items,
            } => Brought::Nest {
                cave: (*cave != NO_CAVE).then_some(usize::from(*cave)),
                position: *position,
                items: self.items(items),
            },
            MissionData::Salvage { people, targets } => {
                let people = people.iter().map(|p| self.passenger(p)).collect();
                let targets = { targets.iter() }
                    .map(|t| t.as_ref().map(|t| self.salvage_target(t)))
                    .collect();
                Brought::Salvage { people, targets }
            }
            MissionData::Scan { items, spots } => Brought::Scan {
                items: self.items(items),
                spots: { spots.iter() }
                    .map(|s| (EntityId(s.waypoint), s.scanned))
                    .collect(),
            },
            MissionData::Encounter(crew) => {
                Brought::Encounter(crew.iter().map(|p| self.passenger(p)).collect())
            }
        }
    }
}

/// The minerals of a mission as they hang on the walls.
fn minerals(content: &RoundContent, grown: &[GrownMinerals]) -> Vec<Grown> {
    let mineral = |rotation: f32, item: &ItemSpawn| {
        let ItemPlacement::World { pos_x, pos_y, .. } = item.placement else {
            return None;
        };
        let (id, name) = (&item.prefab_identifier, &item.prefab_original_name);
        Some(Grown {
            id: EntityId(item.entity_id),
            prefab: content.prefabs.find_item_for_sub(id, name)?,
            position: [pos_x, pos_y],
            rotation,
        })
    };
    { grown.iter() }
        .flat_map(|g| g.items.iter().filter_map(move |i| mineral(g.rotation, i)))
        .collect()
}

/// Creates what the server's missions brought, in the server's order, and tells the player of the
/// missions.
pub fn receive_missions(content: &RoundContent, round: &mut BuiltRound, starts: &[MissionStart]) {
    let subs = SubIds(
        { round.records.submarines.iter() }
            .map(|s| s.id.0)
            .collect(),
    );
    for (index, start) in starts.iter().enumerate() {
        if let MissionData::Mineral { grown, .. } = &start.data {
            told::grow(&mut round.view(), content, &minerals(content, grown));
        }
        let brought = Create {
            sim: &mut round.sim,
            content,
            subs: &subs,
        }
        .data(&start.data);
        told::receive(&mut round.view(), content, index, start.state, brought);
    }
    told::announce(&mut round.view(), content);
    let objects = abyssal_world::missions::take_level_objects(&mut round.campaign.missions);
    round.level.keep_objects(objects);
}

/// The class of a mission by its place in the round.
#[must_use]
pub fn class_of(missions: &RoundMissions, index: u8) -> Option<MissionClass> {
    missions.list.get(usize::from(index))?.mission.prefab.class
}

/// A server's word on a mission of a client's round.
pub fn take_update(
    round: &mut abyssal_world::round::RoundView<'_>,
    content: &RoundContent,
    update: &MissionUpdate,
) {
    let progress = match &update.detail {
        MissionDetail::None => Progress::None,
        MissionDetail::Salvage(states) => Progress::Salvage(states.clone()),
        MissionDetail::Scan(spots) => Progress::Scan(
            { spots.iter() }
                .map(|s| (EntityId(s.waypoint), s.scanned))
                .collect(),
        ),
        MissionDetail::Combat(state) => Progress::Combat(standing(state)),
    };
    let index = usize::from(update.index);
    told::progress(round, content, index, update.state, &progress);
}
