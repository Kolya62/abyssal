// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Clearing a place: ruins of their guardians and pods, a wreck of its
//! Thalamus.
//!
//! Rules: `docs/specs/missions.md` §7.11.

use abyssal_content::missions::MissionPrefab;
use abyssal_core::random::random_index;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::values;

use super::elements::{int, text};
use super::place::{Place, put_back, random_seed, synced, unsynced_index};
use super::told::Brought;

/// Everything is eliminated.
pub const DONE: i32 = 1;

/// An elimination mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Eliminate {
    /// Items to destroy.
    pub items: Vec<EntityId>,
    /// Creatures to kill.
    pub enemies: Vec<EntityId>,
    /// Those of them the mission added.
    spawned: Vec<EntityId>,
    /// It has targets (a mission that could not start never ends well).
    running: bool,
}

fn list(prefab: &MissionPrefab, name: &str) -> Vec<String> {
    values::identifier_list(text(&prefab.element, name))
        .map(str::to_owned)
        .collect()
}

fn has(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(id))
}

impl Eliminate {
    /// §7.11 "Start".
    pub fn start(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Self {
        let mission = &prefab.identifier;
        let (ids, species) = (list(prefab, "targetitems"), list(prefab, "targetenemies"));
        let Some(sub) = target_sub(prefab, sim, s) else {
            tracing::error!("mission \"{mission}\": the level has no place for it");
            return Self::default();
        };
        if ids.is_empty() && species.is_empty() {
            tracing::error!("mission \"{mission}\": nothing to eliminate");
            return Self::default();
        }
        let mut out = Self {
            items: sim
                .items_in(sub)
                .into_iter()
                .filter(|(_, i)| has(&ids, i))
                .map(|(i, _)| i)
                .collect(),
            enemies: sim
                .characters_in(sub)
                .into_iter()
                .filter(|(_, x)| has(&species, x))
                .map(|(c, _)| c)
                .collect(),
            spawned: Vec::new(),
            running: true,
        };
        let missing = int(&prefab.element, "minenemycount", 0) - out.enemies.len() as i32;
        let known: Vec<&String> = species
            .iter()
            .filter(|x| {
                let known = s.content.characters.get(x).is_some();
                if !known {
                    tracing::error!("mission \"{mission}\": no species \"{x}\"");
                }
                known
            })
            .collect();
        for _ in 0..missing.max(0) {
            let Some(i) = unsynced_index(sim, known.len()) else {
                break;
            };
            let points: Vec<[f32; 2]> = sim
                .all_waypoints(sub)
                .into_iter()
                .map(|(_, p)| p)
                .filter(|&p| sim.room_at(p).is_some())
                .collect();
            let Some(k) = unsynced_index(sim, points.len()) else {
                tracing::error!("mission \"{mission}\": no waypoint for a creature");
                break;
            };
            let seed = random_seed(sim);
            match sim.spawn_creature(&s.content.characters, known[i], points[k], &seed) {
                Ok(c) => {
                    out.enemies.push(c);
                    out.spawned.push(c);
                }
                Err(e) => tracing::error!("mission \"{mission}\": {}: {e}", known[i]),
            }
        }
        out
    }

    /// What clients are told: what was there and what was added.
    pub(super) fn brought(&self) -> Brought {
        let there = { self.enemies.iter() }.filter(|c| !self.spawned.contains(c));
        Brought::Eliminate {
            existing: self.items.iter().chain(there).copied().collect(),
            spawned: self.spawned.clone(),
        }
    }

    /// The server has named the targets.
    pub(super) fn receive(
        &mut self,
        sim: &Simulation,
        existing: &[EntityId],
        spawned: Vec<EntityId>,
    ) {
        for &id in existing {
            if sim.mission_item(id).is_some() {
                self.items.push(id);
            } else if sim.character_brief(id).is_some() {
                self.enemies.push(id);
            }
        }
        self.enemies.extend(&spawned);
        self.spawned = spawned;
        self.running = true;
    }

    /// One update; the new state.
    pub fn update(&self, sim: &Simulation, state: i32) -> i32 {
        if state == 0 && self.running && self.targets(sim).is_empty() {
            DONE
        } else {
            state
        }
    }

    /// Where the remaining targets are.
    pub fn targets(&self, sim: &Simulation) -> Vec<[f32; 2]> {
        let items = self
            .items
            .iter()
            .filter_map(|&i| sim.mission_item(i))
            .filter(|i| i.condition > 0.0)
            .map(|i| i.position);
        let enemies = self
            .enemies
            .iter()
            .filter_map(|&c| sim.character_brief(c))
            .filter(|b| b.alive && !b.removed)
            .map(|b| b.position);
        items.chain(enemies).collect()
    }
}

/// The submarine to clear.
fn target_sub(prefab: &MissionPrefab, sim: &mut Simulation, s: &Place<'_>) -> Option<usize> {
    let level = s.level?;
    let subs: Vec<usize> = match text(&prefab.element, "targetsub").to_lowercase().as_str() {
        "beaconstation" => return level.contents.beacon.as_ref().map(|b| b.submarine),
        "wreck" => {
            let all = &level.contents.wrecks;
            let living: Vec<usize> = all
                .iter()
                .filter(|w| w.thalamus.as_ref().is_some_and(|t| t.brain.is_some()))
                .map(|w| w.submarine)
                .collect();
            if prefab.level.require_thalamus_wreck && !living.is_empty() {
                living
            } else {
                all.iter().map(|w| w.submarine).collect()
            }
        }
        "" | "ruin" => level.ruins.iter().filter_map(|r| r.submarine).collect(),
        _ => return None,
    };
    let mut rng = synced(sim);
    let i = random_index(&mut rng, subs.len());
    put_back(sim, rng);
    i.map(|i| subs[i])
}
