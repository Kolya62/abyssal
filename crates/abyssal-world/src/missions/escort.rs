// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Escort missions: passengers who must arrive alive, some of whom may be
//! terrorists.
//!
//! Rules: `docs/specs/missions.md` §7.8, §6.3.1.

use std::sync::Arc;

use abyssal_content::jobs::{InfoIdCounter, Team};
use abyssal_content::missions::MissionPrefab;
use abyssal_content::outposts::npcs::{HumanPrefab, NpcItem, parse_item};
use abyssal_content::status_effects::{AcceptAll, StatusEffectDef, parse_status_effect};
use abyssal_core::random::{MtRandom, random_index, range_f32};
use abyssal_sim::sim::components::Unsynced;
use abyssal_sim::sim::info::{SpawnPoint, SyncedRng};
use abyssal_sim::sim::missions::MissionHuman;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;

use super::elements::{float, int, text};
use crate::round::RoundContent;

/// A passenger died (final).
pub const FAILED: i32 = 1;
/// The terrorists are dead.
pub const TERRORISTS_DEAD: i32 = 2;
/// The team change of a terrorist who shows its face.
const TEAM_CHANGE: &str = "terrorist";

/// An escort mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Escort {
    /// Every escortee in spawn order.
    pub characters: Vec<EntityId>,
    /// The first ones of them, when there are any.
    pub terrorists: Vec<EntityId>,
    /// The one that matters most.
    pub vip: Option<EntityId>,
    /// What each escortee came with.
    items: Vec<(EntityId, Vec<EntityId>)>,
    /// They act when the submarine is this close to the level's end
    /// (squared).
    trigger_distance: f32,
    acting: bool,
    terrorist_items: Vec<Element>,
    announce: String,
}

/// How many of each kind come along (§7.8 "Count per element").
pub fn count(prefab: &MissionPrefab, crew_size: Option<[i32; 2]>) -> i32 {
    let Some([min, max]) = crew_size else {
        return 1;
    };
    let base = int(&prefab.element, "baseescortedcharacters", 1) as f32;
    let scaling = float(&prefab.element, "scalingescortedcharacters", 0.0);
    // Matches original behaviour: ties go to the even number.
    f64::from(base + scaling * (min + max) as f32 / 2.0).round_ties_even() as i32
}

/// What the escort needs to know about the round.
pub struct Setting<'a> {
    /// Content.
    pub content: &'a RoundContent,
    /// The main submarine.
    pub main_sub: usize,
    /// Its recommended crew.
    pub crew_size: Option<[i32; 2]>,
    /// The level's start and end.
    pub route: Option<[[f32; 2]; 2]>,
}

/// One passenger to create.
struct Passenger {
    prefab: Arc<HumanPrefab>,
    effects: Vec<Arc<StatusEffectDef>>,
}

fn unsynced_index(sim: &mut Simulation, len: usize) -> Option<usize> {
    random_index(&mut sim.world_mut().resource_mut::<Unsynced>().0, len)
}

fn unsynced_range(sim: &mut Simulation, a: f32, b: f32) -> f32 {
    range_f32(&mut sim.world_mut().resource_mut::<Unsynced>().0, a, b)
}

/// A random human spawn point of a submarine, for a job when given.
pub fn spawn_point(sim: &mut Simulation, sub: usize, job: Option<&str>) -> Option<SpawnPoint> {
    let points: Vec<SpawnPoint> = sim
        .waypoints()
        .iter()
        .filter(|p| p.sub == sub && p.human)
        .filter(|p| job.is_none_or(|j| p.job.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(j))))
        .cloned()
        .collect();
    unsynced_index(sim, points.len()).map(|i| points[i].clone())
}

fn passengers(prefab: &MissionPrefab, characters: &Element, s: &Setting<'_>) -> Vec<Passenger> {
    let n = count(prefab, s.crew_size);
    let mut out = Vec::new();
    for el in &characters.children {
        let (id, from) = (text(el, "identifier"), text(el, "from"));
        let Some(human) = s.content.outposts.npc_sets.find(from, id) else {
            tracing::error!(
                "escort mission \"{}\": no character \"{id}\" in the NPC set \"{from}\"",
                prefab.identifier
            );
            continue;
        };
        for _ in 0..n {
            out.push(Passenger {
                prefab: Arc::clone(human),
                effects: effects(el),
            });
        }
    }
    out
}

/// The status effects of a mission element.
pub fn effects(el: &Element) -> Vec<Arc<StatusEffectDef>> {
    el.children_named("statuseffect")
        .map(|c| {
            let (def, problems) = parse_status_effect(c, &AcceptAll, false);
            for e in problems.errors {
                tracing::error!("mission status effect on line {}: {e}", c.line);
            }
            Arc::new(def)
        })
        .collect()
}

impl Escort {
    /// Brings the passengers on board (§7.8 "Start").
    pub fn start(
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Setting<'_>,
    ) -> Self {
        let el = &prefab.element;
        let Some(config) = el.child("characters") else {
            tracing::error!("escort mission \"{}\": no Characters", prefab.identifier);
            return Self::default();
        };
        let mut out = Self {
            announce: [
                text(el, "dialogterroristannounce"),
                text(el, "terroristannouncedialogtag"),
            ]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default()
            .to_owned(),
            terrorist_items: el
                .child("terroristitems")
                .map(|t| t.children.clone())
                .unwrap_or_default(),
            ..Self::default()
        };
        // Step 1.
        let mut stay = spawn_point(sim, s.main_sub, None);
        // Step 2.
        let list = passengers(prefab, config, s);
        // Step 3: a spawn point for the job of the first who has one.
        for p in &list {
            let job = p.prefab.job.trim();
            if job.is_empty() || job.eq_ignore_ascii_case("any") {
                continue;
            }
            let known = s.content.crew.jobs.get(job).map(|j| j.identifier.clone());
            if let Some(point) = known.and_then(|j| spawn_point(sim, s.main_sub, Some(&j))) {
                stay = Some(point);
                break;
            }
        }
        // Step 4.
        let fallback = sim
            .physics()
            .submarine_world_position(s.main_sub)
            .unwrap_or([0.0; 2]);
        for (n, p) in list.iter().enumerate() {
            let mut issues = Vec::new();
            let mut rng = synced(sim);
            let info =
                crate::round::npcs::npc_info(s.content, &p.prefab, ids, &mut rng, &mut issues);
            sim.world_mut().resource_mut::<SyncedRng>().0 = rng;
            for i in issues {
                tracing::warn!("escort mission \"{}\": {i}", prefab.identifier);
            }
            let point = stay
                .clone()
                .map(|p| (p.clone(), sim.spawn_point_position(&p)));
            let human = MissionHuman {
                prefab: Arc::clone(&p.prefab),
                info,
                team: Team::FriendlyNpc,
                point,
                fallback,
            };
            let id = match sim.spawn_mission_human(&s.content.characters, human) {
                Ok(id) => id,
                Err(e) => {
                    tracing::error!(
                        "escort mission \"{}\": {}: {e}",
                        prefab.identifier,
                        p.prefab.identifier
                    );
                    continue;
                }
            };
            out.items.push((id, sim.carried_items(id)));
            out.characters.push(id);
            for (k, e) in p.effects.iter().enumerate() {
                let key = (u64::from(prefab.numeric_id) << 16) | ((n as u64) << 8) | k as u64;
                sim.apply_mission_effect(id, e, key);
            }
        }
        out.pick_terrorists(prefab, sim, s);
        out.mark(prefab, config, count(prefab, s.crew_size), sim);
        out
    }

    /// The server's passengers are here.
    pub(super) fn receive(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        s: &Setting<'_>,
        people: Vec<EntityId>,
        terrorists: Vec<EntityId>,
    ) {
        (self.characters, self.terrorists) = (people, terrorists);
        if let Some(config) = prefab.element.child("characters") {
            self.mark(prefab, config, count(prefab, s.crew_size), sim);
        }
    }

    /// Step 5.
    fn pick_terrorists(&mut self, prefab: &MissionPrefab, sim: &mut Simulation, s: &Setting<'_>) {
        let chance = float(&prefab.element, "terroristchance", 0.0);
        if chance <= 0.0 || self.characters.is_empty() {
            return;
        }
        let total = self.characters.len();
        let n = (chance * unsynced_range(sim, 0.8, 1.2) * total as f32).ceil() as usize;
        self.terrorists = self.characters[..n.clamp(1, total)].to_vec();
        for &t in &self.terrorists {
            sim.set_hostile_escortee(t);
        }
        let length = s
            .route
            .map_or(0.0, |[a, b]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2));
        self.trigger_distance = length * unsynced_range(sim, 0.35, 0.65);
    }

    /// Step 6, with its quirk: character k + i, not i × count + k.
    fn mark(&mut self, prefab: &MissionPrefab, config: &Element, n: i32, sim: &mut Simulation) {
        let n = n.max(0) as usize;
        if n * config.children.len() != self.characters.len() {
            tracing::warn!(
                "escort mission \"{}\": {} characters instead of {}",
                prefab.identifier,
                self.characters.len(),
                n * config.children.len()
            );
            return;
        }
        for (i, el) in config.children.iter().enumerate() {
            for k in 0..n {
                let c = self.characters[k + i];
                sim.set_escorted(c);
                if text(el, "escortidentifier") == "vip" {
                    self.vip = Some(c);
                }
                // Matches original behaviour: light green without a colour.
                let color = el.attr("color").map_or(
                    [144, 238, 144, 255],
                    abyssal_xml::color::parse_color_or_white,
                );
                sim.set_name_color(c, Some(color));
            }
        }
    }

    /// One update; the new state.
    pub fn update(
        &mut self,
        sim: &mut Simulation,
        state: i32,
        s: &Setting<'_>,
        difficulty: f32,
    ) -> i32 {
        self.trigger_terrorists(sim, s, difficulty);
        let alive = |c: &EntityId| sim.character_alive(*c);
        let passengers_alive = self
            .characters
            .iter()
            .all(|c| self.terrorists.contains(c) || alive(c));
        let terrorists_dead = !self.terrorists.is_empty() && !self.terrorists.iter().any(alive);
        next_state(state, passengers_alive, terrorists_dead)
    }

    fn trigger_terrorists(&mut self, sim: &mut Simulation, s: &Setting<'_>, difficulty: f32) {
        if self.terrorists.is_empty() {
            return;
        }
        if !self.acting {
            let here = sim.physics().submarine_world_position(s.main_sub);
            if let (Some(p), Some([_, end])) = (here, s.route)
                && (p[0] - end[0]).powi(2) + (p[1] - end[1]).powi(2) < self.trigger_distance
            {
                for &t in &self.terrorists {
                    sim.start_escaping(t);
                }
                self.acting = true;
            }
            return;
        }
        for t in self.terrorists.clone() {
            if sim.has_team_change(t, TEAM_CHANGE) {
                continue;
            }
            let able = sim
                .character_brief(t)
                .is_some_and(|b| b.alive && !b.removed && !b.incapacitated);
            if !able || sim.hands_locked(t) {
                continue;
            }
            sim.change_team(t, TEAM_CHANGE, Team::None, true);
            if !self.announce.is_empty() {
                let line = s
                    .content
                    .texts
                    .lookup(&self.announce)
                    .unwrap_or_else(|| self.announce.clone());
                let delay = unsynced_range(sim, 0.5, 3.0);
                sim.speak(t, &line, None, delay, None, 0.0);
            }
            for item in self.weapons(sim, difficulty) {
                sim.give_npc_item(t, &item);
            }
        }
    }

    /// The items one terrorist gets.
    fn weapons(&self, sim: &mut Simulation, difficulty: f32) -> Vec<NpcItem> {
        let fits = |e: &Element| float(e, "mindifficulty", 0.0) <= difficulty;
        let mut out = Vec::new();
        for el in &self.terrorist_items {
            let picked = if el.is("chooserandom") {
                let list: Vec<&Element> = el.children.iter().filter(|e| fits(e)).collect();
                unsynced_index(sim, list.len()).map(|i| list[i])
            } else {
                Some(el)
            };
            out.extend(picked.filter(|e| fits(e)).map(parse_item));
        }
        out
    }

    /// The character arrived: alive and on the main submarine or one docked
    /// to it.
    fn survived(sim: &Simulation, main_sub: usize, c: EntityId) -> bool {
        sim.character_brief(c).is_some_and(|b| {
            b.alive
                && !b.removed
                && b.hull.is_some()
                && b.sub
                    .is_some_and(|x| x == main_sub || sim.docked_to(main_sub).contains(&x))
        })
    }

    /// Everybody who should arrive did (without the exit test).
    pub fn arrived(&self, sim: &Simulation, main_sub: usize) -> bool {
        self.characters
            .iter()
            .filter(|c| !self.terrorists.contains(c))
            .chain(&self.vip)
            .all(|c| Self::survived(sim, main_sub, *c))
    }

    /// The passengers leave with what they brought (§7.8 "End").
    pub fn end(&mut self, sim: &mut Simulation, main_sub: usize, completed: bool) {
        let brought: Vec<EntityId> = self.items.iter().flat_map(|(_, i)| i.clone()).collect();
        for &c in &self.characters {
            for item in sim.held_and_worn_items(c) {
                if !brought.contains(&item) {
                    sim.drop_item(item, Some(c));
                }
            }
        }
        for (c, items) in self.items.drain(..) {
            if !completed || Self::survived(sim, main_sub, c) {
                for i in items {
                    sim.remove_mission_item(i);
                }
            }
        }
        for c in self.characters.drain(..) {
            sim.set_name_color(c, None);
        }
        self.terrorists.clear();
        self.vip = None;
    }
}

/// A copy of the synced stream; the caller puts it back.
fn synced(sim: &Simulation) -> MtRandom {
    sim.world().resource::<SyncedRng>().0.clone()
}

/// The state machine (§7.8 "Update" step 2): dead terrorists win over a
/// dead passenger in the same update.
fn next_state(state: i32, passengers_alive: bool, terrorists_dead: bool) -> i32 {
    match state {
        0 if terrorists_dead => TERRORISTS_DEAD,
        0 | TERRORISTS_DEAD if !passengers_alive => FAILED,
        s => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states() {
        assert_eq!(next_state(0, true, false), 0);
        assert_eq!(next_state(0, false, false), FAILED);
        assert_eq!(next_state(0, false, true), TERRORISTS_DEAD, "quirk");
        assert_eq!(next_state(TERRORISTS_DEAD, false, true), FAILED);
        assert_eq!(next_state(FAILED, true, true), FAILED, "final");
    }
}
