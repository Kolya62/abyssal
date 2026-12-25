// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abandoned outposts: people and creatures to eliminate, hostages to
//! bring aboard, a reactor to destroy.
//!
//! Rules: `docs/specs/missions.md` §7.7.

use abyssal_content::jobs::InfoIdCounter;
use abyssal_content::missions::MissionPrefab;
use abyssal_sim::{EntityId, Simulation};

use super::elements::{flag, item_prefab, text};
use super::people::{ENEMY, HUMAN, People, Rules, query};
use super::place::{Place, unsynced_amount};

/// The objectives are done.
pub const DONE: i32 = 1;
/// A hostage died.
pub const HOSTAGES_KILLED: i32 = 5;

// Matches original behaviour: where an item lies around its spawn point
// (§7.7 step 3), px.
const ITEM_RANGE: i32 = 200;
const ROOM_MARGIN: f32 = 50.0;
const FLOOR: f32 = 16.0;

/// An abandoned outpost mission during a round.
#[derive(Debug, Clone, Default)]
pub struct Outpost {
    /// Its characters.
    pub people: People,
    /// The items to destroy.
    pub items: Vec<EntityId>,
    /// Those of them the mission brought.
    pub spawned: Vec<EntityId>,
    /// It has items to destroy.
    has_items: bool,
}

fn gone(sim: &Simulation, c: EntityId) -> bool {
    !sim.character_alive(c)
}

impl Outpost {
    /// The server's people and things are here: everybody, those to beat and
    /// those to save.
    pub(super) fn receive(
        &mut self,
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        s: &Place<'_>,
        items: Vec<EntityId>,
        [all, kill, rescue]: [Vec<EntityId>; 3],
    ) {
        let el = &prefab.element;
        let tag = text(el, "targetitem");
        self.items = Self::tagged(sim, s, tag);
        self.items.extend(&items);
        self.has_items = !self.items.is_empty() || !tag.is_empty();
        self.spawned = items;
        if flag(el, "alloworderingrescuees", true) {
            for &c in &rescue {
                sim.add_to_crew(c);
            }
        }
        self.people = People { all, kill, rescue };
    }

    /// The level's own items with the tag of what is to be destroyed.
    fn tagged(sim: &Simulation, s: &Place<'_>, tag: &str) -> Vec<EntityId> {
        if tag.is_empty() {
            return Vec::new();
        }
        sim.items_with_tag(tag)
            .into_iter()
            .filter(|&i| {
                let at = sim.mission_item(i).and_then(|i| i.sub);
                !at.is_some_and(|x| s.player_subs.contains(&x))
            })
            .collect()
    }

    /// §7.7 "Start".
    pub fn start(
        prefab: &MissionPrefab,
        sim: &mut Simulation,
        ids: &mut InfoIdCounter,
        s: &Place<'_>,
        tried_before: bool,
    ) -> Self {
        let el = &prefab.element;
        let ty = match text(el, "submarinetype") {
            "" => "Outpost",
            t => t,
        };
        let sub = s.first_of(ty).unwrap_or(s.main_sub);
        let tag = text(el, "targetitem");
        let mut out = Self {
            has_items: !tag.is_empty(),
            ..Self::default()
        };
        if out.has_items {
            out.items = Self::tagged(sim, s, tag);
            if out.items.is_empty() {
                tracing::error!(
                    "mission \"{}\": no item with the tag \"{tag}\"",
                    prefab.identifier
                );
            }
        }
        for item in el.child("items").map_or(&[][..], |c| &c.children) {
            let Some(kind) = item_prefab(sim, item, &prefab.identifier) else {
                continue;
            };
            let mut q = query(item, sub, HUMAN | ENEMY, s);
            q.far_from_airlock = flag(item, "asfaraspossible", false);
            let at = match sim.find_spawn_point(&q) {
                Some((_, p)) => on_the_floor(sim, p),
                None => sim.random_room(sub).unwrap_or_default(),
            };
            // They are to be destroyed like the ones with the tag.
            if let Some(id) = sim.spawn_level_item(kind, at) {
                out.items.push(id);
                out.spawned.push(id);
                out.has_items = true;
            }
        }
        if let Some(c) = el.child("characters") {
            out.people = People::create(
                prefab,
                c,
                sub,
                sim,
                ids,
                s,
                Rules {
                    outpost: true,
                    allow_orders: flag(el, "alloworderingrescuees", true),
                    tried_before,
                },
            );
        }
        out
    }

    /// One update; the new state.
    pub fn update(&self, sim: &Simulation, state: i32, s: &Place<'_>) -> i32 {
        if state == HOSTAGES_KILLED {
            return state;
        }
        if self.people.rescue.iter().any(|&c| gone(sim, c)) {
            return HOSTAGES_KILLED;
        }
        if state != 0 {
            return state;
        }
        let broken = |i: &EntityId| sim.mission_item(*i).is_none_or(|i| i.condition <= 0.0);
        let place = |c: EntityId| sim.character_brief(c).and_then(|b| b.sub);
        let beaten =
            |c: &EntityId| gone(sim, *c) || (sim.hands_locked(*c) && place(*c) == Some(s.main_sub));
        let aboard = |c: &EntityId| place(*c).is_some_and(|x| s.player_subs.contains(&x));
        let done = self.items.iter().all(broken)
            && self.people.kill.iter().all(beaten)
            && self.people.rescue.iter().all(aboard);
        if done { DONE } else { state }
    }

    /// The end (§7.7): true = failed.
    pub fn end(&self, sim: &Simulation, completed: bool) -> bool {
        !completed && self.people.rescue.iter().any(|&c| gone(sim, c))
    }

    /// The marked places (§7.7 "Sonar"); only while state 0.
    pub fn targets(&self, sim: &Simulation) -> Vec<[f32; 2]> {
        let at = |c: &EntityId| {
            sim.character_brief(*c)
                .filter(|b| !b.removed)
                .map(|b| (b.alive, b.position))
        };
        let items = self
            .items
            .iter()
            .filter_map(|&i| sim.mission_item(i))
            .filter(|i| i.condition > 0.0)
            .map(|i| i.position);
        let kill = self
            .people
            .kill
            .iter()
            .filter_map(at)
            .filter(|(alive, _)| *alive || !self.has_items)
            .map(|(_, p)| p);
        let rescue = self.people.rescue.iter().filter_map(at).map(|(_, p)| p);
        items.chain(kill).chain(rescue).collect()
    }

    /// What the lists show mid-round.
    pub fn display(&self, state: i32) -> Option<bool> {
        match state {
            HOSTAGES_KILLED => Some(false),
            s if s > 0 && self.people.rescue.is_empty() => Some(true),
            _ => None,
        }
    }
}

/// A place on the floor near a spawn point in a room wide enough.
fn on_the_floor(sim: &mut Simulation, p: [f32; 2]) -> [f32; 2] {
    let Some([left, right, floor]) = sim.room_at(p) else {
        return p;
    };
    if right - left <= 2.0 * ROOM_MARGIN {
        return p;
    }
    let x = p[0] + (unsynced_amount(sim, [0, 2 * ITEM_RANGE]) - ITEM_RANGE) as f32;
    [
        x.clamp(left + ROOM_MARGIN, right - ROOM_MARGIN),
        floor + FLOOR,
    ]
}
